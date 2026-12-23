//! Sizes by file type: every file under a folder, grouped by extension.

use crate::index::Store;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

pub struct TypeFile {
    pub path: PathBuf,
    pub size: u64,
    /// When it was last changed, in seconds since 1970; 0 when not known.
    pub modified: u64,
    /// When it was created, likewise.
    pub created: u64,
}

/// All the files with one extension.
pub struct TypeGroup {
    /// Lower case, without the dot. Empty for files with no extension.
    pub ext: String,
    pub bytes: u64,
    /// Largest first. Shared, so a filtered copy of a group costs little.
    pub files: Vec<Arc<TypeFile>>,
}

impl TypeGroup {
    /// The extension as shown: ".png", or "(none)".
    pub fn label(&self) -> String {
        if self.ext.is_empty() { "(none)".into() } else { format!(".{}", self.ext) }
    }
}

/// The extension of a file name, lower case. A leading dot alone (".gitignore") is not one.
pub fn ext_of(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => name[i + 1..].to_lowercase(),
        _ => String::new(),
    }
}

/// Groups files by extension: biggest group first, and biggest file first within each.
pub fn group(files: impl IntoIterator<Item = (PathBuf, u64, u64, u64)>) -> Vec<TypeGroup> {
    let mut map: HashMap<String, TypeGroup> = HashMap::new();
    for (path, size, modified, created) in files {
        let ext = ext_of(&path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default());
        // Nearly every file's extension has been seen already: only a new one is copied.
        if !map.contains_key(&ext) {
            map.insert(ext.clone(), TypeGroup { ext: ext.clone(), bytes: 0, files: Vec::new() });
        }
        let g = map.get_mut(&ext).expect("just put there");
        g.bytes += size;
        g.files.push(Arc::new(TypeFile { path, size, modified, created }));
    }
    let mut groups: Vec<TypeGroup> = map.into_values().collect();
    for g in &mut groups {
        g.files.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    }
    groups.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.ext.cmp(&b.ext)));
    groups
}

/// The order single files are ranked in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rank {
    Biggest,
    /// Most recently created first.
    Newest,
    /// Created longest ago first.
    Oldest,
}

/// The first `most` files of all the groups, in `rank` order. Files with no known date are
/// left out of the date orders.
pub fn ranked(groups: &[TypeGroup], rank: Rank, most: usize) -> Vec<Arc<TypeFile>> {
    let mut all: Vec<&Arc<TypeFile>> = groups.iter().flat_map(|g| g.files.iter()).filter(|f| rank == Rank::Biggest || f.created > 0).collect();
    let order = |a: &&Arc<TypeFile>, b: &&Arc<TypeFile>| {
        match rank {
            Rank::Biggest => b.size.cmp(&a.size),
            Rank::Newest => b.created.cmp(&a.created),
            Rank::Oldest => a.created.cmp(&b.created),
        }
        .then_with(|| a.path.cmp(&b.path))
    };
    // Only the head of the list is wanted, so only the head is sorted.
    if all.len() > most && most > 0 {
        all.select_nth_unstable_by(most - 1, order);
        all.truncate(most);
    }
    all.sort_by(order);
    all.into_iter().take(most).cloned().collect()
}

/// Whether `hay` contains `needle`, which must already be lower case. Letters match whatever
/// their case; nothing is copied, because this runs over every file on each keystroke.
pub fn holds(hay: &str, needle: &str) -> bool {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    n.is_empty() || (h.len() >= n.len() && h.windows(n.len()).any(|w| w.iter().zip(n).all(|(a, b)| a.to_ascii_lowercase() == *b)))
}

/// Narrows groups by what the user typed. A file stays if the text is in the name of its
/// kind ("p" keeps every program) or in its own name, extension included ("p" keeps
/// pond.txt, ".vhdx" keeps every virtual disk).
pub fn narrow(all: &[TypeGroup], filter: &str) -> Vec<TypeGroup> {
    let needle = filter.trim().to_lowercase();
    let mut out: Vec<TypeGroup> = all
        .iter()
        .filter_map(|g| {
            let kind = crate::blocks::DISTRICTS[crate::blocks::district(false, &g.ext)];
            let files: Vec<Arc<TypeFile>> = if holds(kind, &needle) {
                g.files.clone()
            } else {
                g.files.iter().filter(|f| f.path.file_name().and_then(|n| n.to_str()).is_some_and(|n| holds(n, &needle))).cloned().collect()
            };
            (!files.is_empty()).then(|| TypeGroup { ext: g.ext.clone(), bytes: files.iter().map(|f| f.size).sum(), files })
        })
        .collect();
    out.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.ext.cmp(&b.ext)));
    out
}

/// What a finished request brings back: the groups, and when the index behind them was built.
type Found = (Vec<TypeGroup>, u64);

/// The by-type picture of one folder, taken from the index of its drive.
#[derive(Default)]
pub struct Types {
    pub root: Option<PathBuf>,
    /// What is shown: everything found, narrowed by the filter.
    pub groups: Vec<TypeGroup>,
    /// Everything found, whatever the filter.
    all: Vec<TypeGroup>,
    /// The text the groups are narrowed by.
    pub filter: String,
    /// Goes up whenever what is shown changes.
    pub version: u64,
    /// The extension whose files are listed.
    pub pick: Option<String>,
    pub scanning: bool,
    /// When the index these groups came from was built, in seconds since 1970.
    pub built: Option<u64>,
    pub store: Store,
    rx: Option<Receiver<Found>>,
    cancel: Arc<AtomicBool>,
}

/// How far a drive scan has got.
pub struct Scan {
    pub drive: PathBuf,
    pub files: usize,
    pub bytes: u64,
    /// The saved index is being read; nothing is being scanned.
    pub loading: bool,
}

impl Types {
    /// Starts over on `root`; `None` clears. `fresh` scans the drive again and does not
    /// use the index already held or saved.
    pub fn start(&mut self, root: Option<PathBuf>, fresh: bool) {
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::new(AtomicBool::new(false));
        self.groups.clear();
        self.all.clear();
        self.pick = None;
        self.rx = None;
        self.scanning = root.is_some();
        self.root = root.clone();
        if let Some(root) = root {
            let (tx, rx) = mpsc::channel();
            let (cancel, store) = (self.cancel.clone(), self.store.clone());
            self.rx = Some(rx);
            std::thread::spawn(move || {
                let drive = store.root_of(&root);
                if let Some(index) = store.get(&drive, fresh, &cancel)
                    && !cancel.load(Ordering::Relaxed)
                {
                    let index = index.read().unwrap();
                    let _ = tx.send((group(index.under(&root)), index.built));
                }
            });
        }
    }

    /// Takes in a finished request.
    pub fn poll(&mut self) {
        match self.rx.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok((groups, built))) => {
                self.all = groups;
                self.refilter();
                self.built = Some(built);
                self.rx = None;
                self.scanning = false;
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.rx = None;
                self.scanning = false;
            }
            _ => {}
        }
    }

    /// The drive scan this view is waiting for, if one is running.
    pub fn scan(&self) -> Option<Scan> {
        let drive = self.store.root_of(self.root.as_ref()?);
        let p = self.store.progress(&drive)?;
        Some(Scan { drive, files: p.files.load(Ordering::Relaxed), bytes: p.bytes.load(Ordering::Relaxed), loading: p.loading.load(Ordering::Relaxed) })
    }

    pub fn picked(&self) -> Option<&TypeGroup> {
        let ext = self.pick.as_ref()?;
        self.groups.iter().find(|g| &g.ext == ext)
    }

    /// Drops files that were deleted, here and in the index, so neither needs another scan.
    pub fn forget(&mut self, deleted: &[PathBuf]) {
        let gone: Vec<PathBuf> = deleted.iter().filter(|p| !p.exists()).cloned().collect();
        if gone.is_empty() {
            return;
        }
        self.store.forget(&gone);
        // A file went if it, or a folder above it, is one of the deleted paths. Deleted items
        // nearly always share a folder, and then one cheap test rules out every file elsewhere.
        let set: std::collections::HashSet<&std::path::Path> = gone.iter().map(|p| p.as_path()).collect();
        let shared = gone[0].parent().filter(|par| gone.iter().all(|g| g.parent() == Some(*par)));
        let went = |p: &std::path::Path| shared.is_none_or(|par| p.starts_with(par)) && p.ancestors().any(|a| set.contains(a));
        for g in &mut self.all {
            let before = g.files.len();
            g.files.retain(|f| !went(&f.path));
            if g.files.len() != before {
                g.bytes = g.files.iter().map(|f| f.size).sum();
            }
        }
        self.all.retain(|g| !g.files.is_empty());
        self.all.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.ext.cmp(&b.ext)));
        self.refilter();
    }

    /// Narrows what is shown by `filter`. Costs nothing when the text has not changed.
    pub fn set_filter(&mut self, filter: &str) {
        if self.filter != filter {
            self.filter = filter.to_owned();
            self.refilter();
        }
    }

    fn refilter(&mut self) {
        self.groups = narrow(&self.all, &self.filter);
        self.version += 1;
        if self.picked().is_none() {
            self.pick = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_are_read_from_names() {
        assert_eq!(ext_of("Photo.PNG"), "png");
        assert_eq!(ext_of("archive.tar.gz"), "gz");
        assert_eq!(ext_of(".gitignore"), "");
        assert_eq!(ext_of("README"), "");
        assert_eq!(ext_of("odd."), "");
    }

    #[test]
    fn groups_are_biggest_first_and_forget_deleted_files() {
        let dir = std::env::temp_dir().join(format!("dirtle-types-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        for (name, len) in [("a.txt", 10), ("sub/b.TXT", 30), ("c.png", 25), ("noext", 1)] {
            std::fs::write(dir.join(name), vec![0u8; len]).unwrap();
        }
        let mut t = Types { store: Store::scoped(dir.clone(), None), ..Default::default() };
        t.start(Some(dir.clone()), false);
        while t.scanning {
            std::thread::sleep(std::time::Duration::from_millis(5));
            t.poll();
        }
        let seen: Vec<(String, u64, usize)> = t.groups.iter().map(|g| (g.label(), g.bytes, g.files.len())).collect();
        assert_eq!(seen, vec![(".txt".into(), 40, 2), (".png".into(), 25, 1), ("(none)".into(), 1, 1)]);
        assert!(t.groups[0].files[0].path.ends_with("b.TXT"));

        t.pick = Some("png".into());
        std::fs::remove_file(dir.join("c.png")).unwrap();
        t.forget(&[dir.join("c.png"), dir.join("a.txt")]);
        // a.txt still exists, so it stays; the png group is gone and so is the pick.
        assert_eq!(t.groups.iter().map(|g| g.files.len()).collect::<Vec<_>>(), vec![2, 1]);
        assert!(t.pick.is_none());

        // The filter: by kind, by extension, by file name.
        std::fs::write(dir.join("pond.rs"), "12").unwrap();
        std::fs::write(dir.join("app.exe"), "123").unwrap();
        t.start(Some(dir.clone()), true);
        while t.scanning {
            std::thread::sleep(std::time::Duration::from_millis(5));
            t.poll();
        }
        let shown = |t: &Types| t.groups.iter().map(|g| (g.label(), g.files.len(), g.bytes)).collect::<Vec<_>>();
        t.set_filter("P");
        // Every program, and pond.rs for its name; the .txt files and the nameless one are out.
        assert_eq!(shown(&t), vec![(".exe".to_string(), 1, 3), (".rs".into(), 1, 2)]);
        t.set_filter(".txt");
        assert_eq!(shown(&t), vec![(".txt".to_string(), 2, 40)]);
        t.set_filter("docu");
        assert_eq!(shown(&t), vec![(".txt".to_string(), 2, 40)], "txt is a document");
        t.set_filter("zzz");
        assert!(t.groups.is_empty());
        t.set_filter("");
        assert_eq!(t.groups.len(), 4);

        // Single files, whatever their type: biggest first, and by date.
        let names = |rank, most| ranked(&t.groups, rank, most).iter().map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!(names(Rank::Biggest, 3), ["b.TXT", "a.txt", "app.exe"]);
        assert_eq!(names(Rank::Biggest, 99).len(), 5);
        assert_eq!(names(Rank::Newest, 99).len(), 5, "every file has a date");
        let (new, old) = (names(Rank::Newest, 99), names(Rank::Oldest, 99));
        let when = |n: &str| t.groups.iter().flat_map(|g| g.files.iter()).find(|f| f.path.ends_with(n)).unwrap().created;
        assert!(new.windows(2).all(|w| when(&w[0]) >= when(&w[1])) && old.windows(2).all(|w| when(&w[0]) <= when(&w[1])));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
