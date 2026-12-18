//! Sizes by file type: every file under a folder, grouped by extension.

use crate::scan::read_dir_fast;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

pub struct TypeFile {
    pub path: PathBuf,
    pub size: u64,
}

/// All the files with one extension.
pub struct TypeGroup {
    /// Lower case, without the dot. Empty for files with no extension.
    pub ext: String,
    pub bytes: u64,
    /// Largest first.
    pub files: Vec<TypeFile>,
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
pub fn group(files: impl IntoIterator<Item = (PathBuf, u64)>) -> Vec<TypeGroup> {
    let mut map: HashMap<String, TypeGroup> = HashMap::new();
    for (path, size) in files {
        let ext = ext_of(&path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default());
        let g = map.entry(ext.clone()).or_insert_with(|| TypeGroup { ext, bytes: 0, files: Vec::new() });
        g.bytes += size;
        g.files.push(TypeFile { path, size });
    }
    let mut groups: Vec<TypeGroup> = map.into_values().collect();
    for g in &mut groups {
        g.files.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    }
    groups.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.ext.cmp(&b.ext)));
    groups
}

/// Every file under `root`. Junctions and links are not followed.
fn walk(root: &Path, cancel: &AtomicBool, seen: &AtomicUsize) -> Vec<(PathBuf, u64)> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let _ = read_dir_fast(&dir, &mut |e| {
            if e.is_dir {
                if !e.is_reparse {
                    stack.push(dir.join(&e.name));
                }
            } else {
                files.push((dir.join(&e.name), e.size));
            }
            true
        });
        seen.store(files.len(), Ordering::Relaxed);
    }
    files
}

/// The by-type picture of one folder, filled in by a background scan.
#[derive(Default)]
pub struct Types {
    pub root: Option<PathBuf>,
    pub groups: Vec<TypeGroup>,
    /// The extension whose files are listed.
    pub pick: Option<String>,
    pub scanning: bool,
    rx: Option<Receiver<Vec<TypeGroup>>>,
    cancel: Arc<AtomicBool>,
    seen: Arc<AtomicUsize>,
}

impl Types {
    /// Starts over on `root`; `None` clears.
    pub fn start(&mut self, root: Option<PathBuf>) {
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::new(AtomicBool::new(false));
        self.seen = Arc::new(AtomicUsize::new(0));
        self.groups.clear();
        self.pick = None;
        self.rx = None;
        self.scanning = root.is_some();
        self.root = root.clone();
        if let Some(root) = root {
            let (tx, rx) = mpsc::channel();
            let (cancel, seen) = (self.cancel.clone(), self.seen.clone());
            self.rx = Some(rx);
            std::thread::spawn(move || {
                let files = walk(&root, &cancel, &seen);
                if !cancel.load(Ordering::Relaxed) {
                    let _ = tx.send(group(files));
                }
            });
        }
    }

    /// Takes in a finished scan.
    pub fn poll(&mut self) {
        match self.rx.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(groups)) => {
                self.groups = groups;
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

    /// Files found so far by a scan in progress.
    pub fn seen(&self) -> usize {
        self.seen.load(Ordering::Relaxed)
    }

    pub fn picked(&self) -> Option<&TypeGroup> {
        let ext = self.pick.as_ref()?;
        self.groups.iter().find(|g| &g.ext == ext)
    }

    /// Drops files that were deleted, so the picture stays true without another scan.
    pub fn forget(&mut self, deleted: &[PathBuf]) {
        for g in &mut self.groups {
            g.files.retain(|f| !(deleted.iter().any(|d| f.path.starts_with(d)) && !f.path.exists()));
            g.bytes = g.files.iter().map(|f| f.size).sum();
        }
        self.groups.retain(|g| !g.files.is_empty());
        self.groups.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.ext.cmp(&b.ext)));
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
        let mut t = Types::default();
        t.start(Some(dir.clone()));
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
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
