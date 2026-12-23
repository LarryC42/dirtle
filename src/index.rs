//! A list of every file on a drive, built once by a parallel scan and kept on disk.
//! Views that need "every file under this folder" ask the index and filter by place,
//! which takes a moment instead of a walk of the folder tree.

use crate::scan::read_dir_fast;
use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAGIC: &[u8; 8] = b"DIRTLEIX";
const VERSION: u32 = 3;
/// A file that has been deleted since the index was built.
const GONE: u32 = u32::MAX;

/// Every folder and file under `root`. Names live in one string; a folder's parent always
/// has a smaller number than the folder, so one pass in order can settle anything inherited.
#[derive(Default)]
pub struct Index {
    pub root: PathBuf,
    /// When the scan finished, in seconds since 1970.
    pub built: u64,
    dir_parent: Vec<u32>,
    dir_name: Vec<(u32, u16)>,
    file_dir: Vec<u32>,
    file_name: Vec<(u32, u16)>,
    file_size: Vec<u64>,
    /// When each file was last changed, in seconds since 1970; 0 when not known.
    file_time: Vec<u64>,
    /// When each file was created, likewise.
    file_made: Vec<u64>,
    names: String,
}

impl Index {
    fn new(root: &Path) -> Self {
        // Folder 0 is the root itself.
        Self { root: root.to_path_buf(), dir_parent: vec![0], dir_name: vec![(0, 0)], ..Default::default() }
    }

    fn name(&self, (at, len): (u32, u16)) -> &str {
        &self.names[at as usize..at as usize + len as usize]
    }

    fn intern(&mut self, name: &str) -> (u32, u16) {
        let at = self.names.len() as u32;
        // Windows names are at most 255 characters, so the length always fits.
        self.names.push_str(name);
        (at, name.len() as u16)
    }

    #[cfg(test)]
    pub fn file_count(&self) -> usize {
        self.file_dir.iter().filter(|&&d| d != GONE).count()
    }

    /// The number of the folder at `path`, which must be the root or under it.
    fn find_dir(&self, path: &Path) -> Option<u32> {
        let rest = path.strip_prefix(&self.root).ok()?;
        let mut at = 0u32;
        for part in rest.components() {
            // Windows folder names match whatever their case.
            let want = part.as_os_str().to_string_lossy().to_lowercase();
            at = (at as usize + 1..self.dir_parent.len()).find(|&i| self.dir_parent[i] == at && self.name(self.dir_name[i]).to_lowercase() == want)? as u32;
        }
        Some(at)
    }

    /// For each folder, whether it is `top` or somewhere under it.
    fn inside(&self, top: u32) -> Vec<bool> {
        let mut inside = vec![false; self.dir_parent.len()];
        inside[top as usize] = true;
        for i in top as usize + 1..inside.len() {
            inside[i] = inside[self.dir_parent[i] as usize];
        }
        inside
    }

    /// Every file in `folder` and below it: its full path, size, when it was last changed and
    /// when it was created.
    pub fn under(&self, folder: &Path) -> Vec<(PathBuf, u64, u64, u64)> {
        let Some(top) = self.find_dir(folder) else { return Vec::new() };
        let inside = self.inside(top);
        // Each folder's path is its parent's plus its name, so they are built in order.
        let mut paths: Vec<Option<PathBuf>> = vec![None; inside.len()];
        paths[top as usize] = Some(folder.to_path_buf());
        for i in top as usize + 1..inside.len() {
            if inside[i] {
                paths[i] = paths[self.dir_parent[i] as usize].as_ref().map(|p| p.join(self.name(self.dir_name[i])));
            }
        }
        let mut out = Vec::new();
        for (k, &dir) in self.file_dir.iter().enumerate() {
            if dir != GONE && inside[dir as usize]
                && let Some(base) = &paths[dir as usize]
            {
                out.push((base.join(self.name(self.file_name[k])), self.file_size[k], self.file_time[k], self.file_made[k]));
            }
        }
        out
    }

    /// Forgets files that were deleted: each path is a file, or a folder whose contents all went.
    pub fn remove(&mut self, deleted: &[PathBuf]) {
        // Everything deleted is gathered first, so the files are gone through once however
        // many were deleted.
        let mut gone_dirs = vec![false; self.dir_parent.len()];
        let mut any_dir = false;
        let mut gone_files: HashMap<u32, Vec<String>> = HashMap::new();
        for path in deleted {
            if let Some(dir) = self.find_dir(path) {
                gone_dirs[dir as usize] = true;
                any_dir = true;
            } else if let (Some(parent), Some(name)) = (path.parent().and_then(|p| self.find_dir(p)), path.file_name()) {
                gone_files.entry(parent).or_default().push(name.to_string_lossy().to_lowercase());
            }
        }
        if any_dir {
            // A parent's number is smaller than its folders', so one pass in order settles them all.
            for i in 1..gone_dirs.len() {
                gone_dirs[i] |= gone_dirs[self.dir_parent[i] as usize];
            }
        } else if gone_files.is_empty() {
            return;
        }
        for k in 0..self.file_dir.len() {
            let dir = self.file_dir[k];
            if dir == GONE {
                continue;
            }
            let gone = gone_dirs[dir as usize]
                || gone_files.get(&dir).is_some_and(|names| {
                    let name = self.name(self.file_name[k]).to_lowercase();
                    names.contains(&name)
                });
            if gone {
                self.file_dir[k] = GONE;
            }
        }
    }

    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Written beside the real file and moved into place, so a crash never leaves half a file.
        let part = file.with_extension("part");
        let mut w = std::io::BufWriter::new(std::fs::File::create(&part)?);
        let root = self.root.to_string_lossy();
        w.write_all(MAGIC)?;
        w.write_all(&VERSION.to_le_bytes())?;
        w.write_all(&(root.len() as u32).to_le_bytes())?;
        w.write_all(root.as_bytes())?;
        w.write_all(&self.built.to_le_bytes())?;
        w.write_all(&(self.dir_parent.len() as u32).to_le_bytes())?;
        w.write_all(&(self.file_dir.len() as u32).to_le_bytes())?;
        w.write_all(&(self.names.len() as u64).to_le_bytes())?;
        for (parent, (at, len)) in self.dir_parent.iter().zip(&self.dir_name) {
            w.write_all(&parent.to_le_bytes())?;
            w.write_all(&at.to_le_bytes())?;
            w.write_all(&len.to_le_bytes())?;
        }
        for k in 0..self.file_dir.len() {
            w.write_all(&self.file_dir[k].to_le_bytes())?;
            w.write_all(&self.file_name[k].0.to_le_bytes())?;
            w.write_all(&self.file_name[k].1.to_le_bytes())?;
            w.write_all(&self.file_size[k].to_le_bytes())?;
            w.write_all(&self.file_time[k].to_le_bytes())?;
            w.write_all(&self.file_made[k].to_le_bytes())?;
        }
        w.write_all(self.names.as_bytes())?;
        w.flush()?;
        drop(w);
        std::fs::rename(&part, file)
    }

    /// Reads a saved index. Anything that does not add up is refused, never trusted.
    pub fn load(file: &Path) -> Option<Index> {
        let data = std::fs::read(file).ok()?;
        let mut at = 0usize;
        let mut take = |n: usize| {
            let part = data.get(at..at.checked_add(n)?)?;
            at += n;
            Some(part)
        };
        if take(8)? != MAGIC || u32::from_le_bytes(take(4)?.try_into().ok()?) != VERSION {
            return None;
        }
        let root_len = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
        let root = PathBuf::from(std::str::from_utf8(take(root_len)?).ok()?);
        let built = u64::from_le_bytes(take(8)?.try_into().ok()?);
        let dirs = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
        let files = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
        let names_len = u64::from_le_bytes(take(8)?.try_into().ok()?) as usize;
        let mut ix = Index { root, built, ..Default::default() };
        let span_ok = |a: u32, l: u16| a as usize + l as usize <= names_len;
        for i in 0..dirs {
            let rec = take(10)?;
            let parent = u32::from_le_bytes(rec[0..4].try_into().ok()?);
            let name = (u32::from_le_bytes(rec[4..8].try_into().ok()?), u16::from_le_bytes(rec[8..10].try_into().ok()?));
            if (i > 0 && parent as usize >= i) || !span_ok(name.0, name.1) {
                return None;
            }
            ix.dir_parent.push(parent);
            ix.dir_name.push(name);
        }
        for _ in 0..files {
            let rec = take(34)?;
            let dir = u32::from_le_bytes(rec[0..4].try_into().ok()?);
            let name = (u32::from_le_bytes(rec[4..8].try_into().ok()?), u16::from_le_bytes(rec[8..10].try_into().ok()?));
            if (dir != GONE && dir as usize >= dirs) || !span_ok(name.0, name.1) {
                return None;
            }
            ix.file_dir.push(dir);
            ix.file_name.push(name);
            ix.file_size.push(u64::from_le_bytes(rec[10..18].try_into().ok()?));
            ix.file_time.push(u64::from_le_bytes(rec[18..26].try_into().ok()?));
            ix.file_made.push(u64::from_le_bytes(rec[26..34].try_into().ok()?));
        }
        ix.names = String::from_utf8(take(names_len)?.to_vec()).ok()?;
        // Every name must start and end on a character, or reading one would panic.
        let whole = |&(a, l): &(u32, u16)| ix.names.is_char_boundary(a as usize) && ix.names.is_char_boundary(a as usize + l as usize);
        (dirs > 0 && ix.dir_name.iter().all(whole) && ix.file_name.iter().all(whole)).then_some(ix)
    }
}

/// How a scan is getting on.
#[derive(Default)]
pub struct Progress {
    pub files: AtomicUsize,
    pub bytes: AtomicU64,
    /// Reading the saved index, not scanning.
    pub loading: AtomicBool,
    done: Mutex<bool>,
    wake: Condvar,
}

struct Work {
    queue: VecDeque<(u32, PathBuf)>,
    /// Folders queued or being read. The scan is over when this reaches zero.
    open: usize,
    index: Index,
}

/// Scans everything under `root`, with one reader for each processor.
pub fn build(root: &Path, progress: &Progress) -> Index {
    let work = Mutex::new(Work { queue: VecDeque::from([(0, root.to_path_buf())]), open: 1, index: Index::new(root) });
    let wake = Condvar::new();
    let readers = std::thread::available_parallelism().map(|c| c.get()).unwrap_or(4).clamp(2, 16);
    std::thread::scope(|scope| {
        for _ in 0..readers {
            scope.spawn(|| {
                loop {
                    let (id, dir) = {
                        let mut w = work.lock().unwrap();
                        loop {
                            if let Some(job) = w.queue.pop_front() {
                                break job;
                            }
                            if w.open == 0 {
                                return;
                            }
                            w = wake.wait(w).unwrap();
                        }
                    };
                    let mut dirs: Vec<String> = Vec::new();
                    let mut files: Vec<(String, u64, u64, u64)> = Vec::new();
                    let _ = read_dir_fast(&dir, &mut |e| {
                        if !e.is_dir {
                            let secs = |t: Option<std::time::SystemTime>| t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                            files.push((e.name, e.size, secs(e.modified), secs(e.created)));
                        } else if !e.is_reparse {
                            // Junctions and links are not followed: their contents live elsewhere.
                            dirs.push(e.name);
                        }
                        true
                    });
                    progress.files.fetch_add(files.len(), Ordering::Relaxed);
                    progress.bytes.fetch_add(files.iter().map(|f| f.1).sum(), Ordering::Relaxed);
                    let mut w = work.lock().unwrap();
                    for (name, size, when, made) in &files {
                        let span = w.index.intern(name);
                        w.index.file_dir.push(id);
                        w.index.file_name.push(span);
                        w.index.file_size.push(*size);
                        w.index.file_time.push(*when);
                        w.index.file_made.push(*made);
                    }
                    for name in &dirs {
                        let child = w.index.dir_parent.len() as u32;
                        let span = w.index.intern(name);
                        w.index.dir_parent.push(id);
                        w.index.dir_name.push(span);
                        w.queue.push_back((child, dir.join(name)));
                    }
                    w.open += dirs.len();
                    w.open -= 1;
                    drop(w);
                    wake.notify_all();
                }
            });
        }
    });
    let mut index = work.into_inner().unwrap().index;
    index.built = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    index
}

type Shared = Arc<RwLock<Index>>;

#[derive(Default)]
struct Inner {
    ready: HashMap<PathBuf, Shared>,
    building: HashMap<PathBuf, Arc<Progress>>,
}

/// The indexes in use, one for each drive. Cheap to clone; all clones share them.
#[derive(Clone)]
pub struct Store {
    inner: Arc<Mutex<Inner>>,
    /// Where indexes are saved; `None` keeps them in memory only.
    cache: Option<PathBuf>,
    /// Index this folder instead of whole drives. For tests.
    scope: Option<PathBuf>,
    /// Held while an index is written, so two saves never write the same file at once.
    saving: Arc<Mutex<()>>,
}

impl Default for Store {
    fn default() -> Self {
        Self { inner: Default::default(), cache: dirs::cache_dir().map(|c| c.join("dirtle")), scope: None, saving: Default::default() }
    }
}

impl Store {
    #[cfg(test)]
    pub fn scoped(scope: PathBuf, cache: Option<PathBuf>) -> Self {
        Self { inner: Default::default(), cache, scope: Some(scope), saving: Default::default() }
    }

    /// The top of the index that covers `path`: its drive, or its network share.
    pub fn root_of(&self, path: &Path) -> PathBuf {
        match &self.scope {
            Some(s) => s.clone(),
            None => path.ancestors().last().unwrap_or(path).to_path_buf(),
        }
    }

    fn cache_file(&self, root: &Path) -> Option<PathBuf> {
        let name: String = root.to_string_lossy().chars().filter(|c| c.is_alphanumeric()).collect();
        Some(self.cache.as_ref()?.join(format!("index-{name}.bin")))
    }

    /// The scan of `root` in progress, if there is one.
    pub fn progress(&self, root: &Path) -> Option<Arc<Progress>> {
        self.inner.lock().unwrap().building.get(root).cloned()
    }

    /// The index for `root`: the one in memory, else the saved one, else a fresh scan.
    /// `fresh` always scans. If another caller is already building it, this waits for that.
    /// Gives up with `None` when `cancel` is set while waiting.
    pub fn get(&self, root: &Path, fresh: bool, cancel: &AtomicBool) -> Option<Shared> {
        let mine = {
            let mut inner = self.inner.lock().unwrap();
            match inner.building.get(root).cloned() {
                Some(theirs) => Err(theirs),
                None => {
                    if !fresh && let Some(ix) = inner.ready.get(root) {
                        return Some(ix.clone());
                    }
                    let p = Arc::new(Progress::default());
                    inner.building.insert(root.to_path_buf(), p.clone());
                    Ok(p)
                }
            }
        };
        let progress = match mine {
            Err(theirs) => {
                let mut done = theirs.done.lock().unwrap();
                while !*done {
                    if cancel.load(Ordering::Relaxed) {
                        return None;
                    }
                    done = theirs.wake.wait_timeout(done, std::time::Duration::from_millis(60)).unwrap().0;
                }
                return self.inner.lock().unwrap().ready.get(root).cloned();
            }
            Ok(p) => p,
        };
        let file = self.cache_file(root);
        let mut index = None;
        if !fresh && let Some(f) = &file {
            progress.loading.store(true, Ordering::Relaxed);
            index = Index::load(f).filter(|ix| ix.root == root);
            progress.loading.store(false, Ordering::Relaxed);
        }
        let index = index.unwrap_or_else(|| {
            let ix = build(root, &progress);
            if let Some(f) = &file {
                let _saving = self.saving.lock().unwrap();
                let _ = ix.save(f);
            }
            ix
        });
        let shared = Arc::new(RwLock::new(index));
        let mut inner = self.inner.lock().unwrap();
        inner.ready.insert(root.to_path_buf(), shared.clone());
        inner.building.remove(root);
        drop(inner);
        *progress.done.lock().unwrap() = true;
        progress.wake.notify_all();
        Some(shared)
    }

    /// Takes deleted files out of the index that covers them, and saves it again.
    pub fn forget(&self, deleted: &[PathBuf]) {
        let Some(first) = deleted.first() else { return };
        let root = self.root_of(first);
        let Some(ix) = self.inner.lock().unwrap().ready.get(&root).cloned() else { return };
        ix.write().unwrap().remove(deleted);
        if let Some(file) = self.cache_file(&root) {
            let saving = self.saving.clone();
            std::thread::spawn(move || {
                let _saving = saving.lock().unwrap();
                let _ = ix.read().unwrap().save(&file);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dirtle-index-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("a/deep/er")).unwrap();
        std::fs::create_dir_all(dir.join("b")).unwrap();
        for (name, len) in [("top.txt", 1), ("a/one.png", 20), ("a/deep/two.PNG", 30), ("a/deep/er/three.rs", 40), ("b/four.txt", 50)] {
            std::fs::write(dir.join(name), vec![0u8; len]).unwrap();
        }
        dir
    }

    fn names(files: Vec<(PathBuf, u64, u64, u64)>, base: &Path) -> Vec<(String, u64)> {
        assert!(files.iter().all(|f| f.2 > 1_600_000_000 && f.3 > 1_600_000_000), "every file has its dates");
        let mut files: Vec<(PathBuf, u64)> = files.into_iter().map(|f| (f.0, f.1)).collect();
        files.sort();
        files.into_iter().map(|(p, s)| (p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/"), s)).collect()
    }

    #[test]
    fn finds_files_by_place_and_survives_saving() {
        let dir = tree("a");
        let ix = build(&dir, &Progress::default());
        assert_eq!(ix.file_count(), 5);
        assert_eq!(names(ix.under(&dir.join("a")), &dir), [("a/deep/er/three.rs".to_string(), 40), ("a/deep/two.PNG".into(), 30), ("a/one.png".into(), 20)]);
        assert_eq!(ix.under(&dir.join("A").join("DEEP")).len(), 2, "folder names match whatever their case");
        assert!(ix.under(&dir.join("nowhere")).is_empty());

        let file = dir.join("cache").join("saved.bin");
        ix.save(&file).unwrap();
        let mut back = Index::load(&file).expect("a saved index loads");
        assert_eq!(names(back.under(&dir), &dir), names(ix.under(&dir), &dir));
        assert_eq!(back.built, ix.built);

        back.remove(&[dir.join("b/four.txt"), dir.join("a/deep")]);
        assert_eq!(names(back.under(&dir), &dir), [("a/one.png".to_string(), 20), ("top.txt".into(), 1)]);

        // A damaged file is refused.
        let mut bytes = std::fs::read(&file).unwrap();
        bytes.truncate(bytes.len() - 3);
        std::fs::write(&file, &bytes).unwrap();
        assert!(Index::load(&file).is_none());
        std::fs::write(&file, b"not an index").unwrap();
        assert!(Index::load(&file).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_store_scans_once_then_uses_the_saved_index() {
        let dir = tree("b");
        let cache = std::env::temp_dir().join(format!("dirtle-index-cache-{}", std::process::id()));
        let never = AtomicBool::new(false);
        let store = Store::scoped(dir.clone(), Some(cache.clone()));
        let first = store.get(&dir, false, &never).unwrap();
        assert_eq!(first.read().unwrap().file_count(), 5);
        assert!(store.progress(&dir).is_none(), "nothing is building afterwards");

        // A file added later is not seen by a new store, because the saved index is used...
        std::fs::write(dir.join("late.txt"), "x").unwrap();
        let again = Store::scoped(dir.clone(), Some(cache.clone()));
        assert_eq!(again.get(&dir, false, &never).unwrap().read().unwrap().file_count(), 5);
        // ...until a fresh scan is asked for.
        assert_eq!(again.get(&dir, true, &never).unwrap().read().unwrap().file_count(), 6);
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&cache).unwrap();
    }
}
