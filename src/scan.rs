//! Fast directory enumeration and tree sizing.
//!
//! On Windows, listings use `FindFirstFileExW` with `FindExInfoBasic` (skips the
//! 8.3 short-name lookup) and `FIND_FIRST_EX_LARGE_FETCH` (bigger kernel buffers,
//! fewer round trips). Size, attributes and times arrive with each name, so no
//! per-file stat call is made. Tree sizes are summed by a pool of worker threads
//! that share one queue of directories, so one huge folder still uses every core.

use crate::explorer::Sizes;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// One directory entry as the OS reports it.
pub struct RawEntry {
    pub name: String,
    pub is_dir: bool,
    /// Junction or symlink: listed, but never followed while sizing.
    pub is_reparse: bool,
    /// The Windows "hidden" attribute (always false off Windows).
    pub hidden: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub created: Option<SystemTime>,
}

/// Calls `emit` for each entry of `dir` (except "." and ".."). Stops early if `emit` returns false.
#[cfg(windows)]
pub fn read_dir_fast(dir: &Path, emit: &mut dyn FnMut(RawEntry) -> bool) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use std::iter::once;
    use windows_sys::Win32::Foundation::{ERROR_NO_MORE_FILES, GetLastError, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT, FIND_FIRST_EX_LARGE_FETCH,
        FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW, WIN32_FIND_DATAW,
    };

    /// Closes the search handle however the loop exits.
    struct FindHandle(HANDLE);
    impl Drop for FindHandle {
        fn drop(&mut self) {
            // SAFETY: the handle came from a successful FindFirstFileExW and is closed once.
            unsafe {
                FindClose(self.0);
            }
        }
    }

    // FILETIME counts 100 ns ticks from 1601-01-01; this is the offset to the Unix epoch.
    const FILETIME_UNIX_OFFSET: u64 = 116_444_736_000_000_000;

    let pattern: Vec<u16> = dir.join("*").as_os_str().encode_wide().chain(once(0)).collect();
    // SAFETY: WIN32_FIND_DATAW is plain old data; all-zero is a valid initial value.
    let mut data: WIN32_FIND_DATAW = unsafe { std::mem::zeroed() };
    // SAFETY: `pattern` is NUL-terminated and outlives the call; `data` is a valid out buffer.
    let raw = unsafe {
        FindFirstFileExW(
            pattern.as_ptr(),
            FindExInfoBasic,
            (&mut data as *mut WIN32_FIND_DATAW).cast(),
            FindExSearchNameMatch,
            std::ptr::null(),
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    if raw == INVALID_HANDLE_VALUE {
        // SAFETY: GetLastError has no preconditions.
        let code = unsafe { GetLastError() };
        return Err(std::io::Error::from_raw_os_error(code as i32));
    }
    let handle = FindHandle(raw);

    loop {
        let len = data.cFileName.iter().position(|&c| c == 0).unwrap_or(data.cFileName.len());
        let name = String::from_utf16_lossy(&data.cFileName[..len]);
        if name != "." && name != ".." {
            let attr = data.dwFileAttributes;
            let ft = ((data.ftLastWriteTime.dwHighDateTime as u64) << 32) | data.ftLastWriteTime.dwLowDateTime as u64;
            let modified = (ft >= FILETIME_UNIX_OFFSET)
                .then(|| UNIX_EPOCH + Duration::from_nanos((ft - FILETIME_UNIX_OFFSET) * 100));
            let made = ((data.ftCreationTime.dwHighDateTime as u64) << 32) | data.ftCreationTime.dwLowDateTime as u64;
            let created = (made >= FILETIME_UNIX_OFFSET).then(|| UNIX_EPOCH + Duration::from_nanos((made - FILETIME_UNIX_OFFSET) * 100));
            let entry = RawEntry {
                name,
                is_dir: attr & FILE_ATTRIBUTE_DIRECTORY != 0,
                is_reparse: attr & FILE_ATTRIBUTE_REPARSE_POINT != 0,
                hidden: attr & FILE_ATTRIBUTE_HIDDEN != 0,
                size: ((data.nFileSizeHigh as u64) << 32) | data.nFileSizeLow as u64,
                modified,
                created,
            };
            if !emit(entry) {
                return Ok(());
            }
        }
        // SAFETY: `handle` is a live search handle and `data` a valid out buffer.
        if unsafe { FindNextFileW(handle.0, &mut data) } == 0 {
            // SAFETY: GetLastError has no preconditions.
            let code = unsafe { GetLastError() };
            if code == ERROR_NO_MORE_FILES {
                return Ok(());
            }
            return Err(std::io::Error::from_raw_os_error(code as i32));
        }
    }
}

/// Portable fallback using std's directory iterator.
#[cfg(not(windows))]
pub fn read_dir_fast(dir: &Path, emit: &mut dyn FnMut(RawEntry) -> bool) -> std::io::Result<()> {
    for ent in std::fs::read_dir(dir)?.flatten() {
        let Ok(md) = ent.metadata() else { continue };
        let is_link = md.file_type().is_symlink();
        let is_dir = if is_link { std::fs::metadata(ent.path()).map(|m| m.is_dir()).unwrap_or(false) } else { md.is_dir() };
        let raw = RawEntry {
            name: ent.file_name().to_string_lossy().into_owned(),
            is_dir,
            is_reparse: is_link,
            hidden: false,
            size: md.len(),
            modified: md.modified().ok(),
            created: md.created().ok(),
        };
        if !emit(raw) {
            break;
        }
    }
    Ok(())
}

/// Serial recursive size using std only. Kept as a benchmark baseline.
pub fn dir_size_serial(root: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let _ = read_dir_fast(&dir, &mut |e| {
            if e.is_dir {
                if !e.is_reparse {
                    stack.push(dir.join(&e.name));
                }
            } else {
                total += e.size;
            }
            true
        });
    }
    total
}

/// One top-level folder being sized. Its subfolders are queued as separate jobs.
struct Root {
    path: PathBuf,
    total: AtomicU64,
    /// Jobs still queued or running for this root. The last one to finish publishes the size.
    outstanding: AtomicUsize,
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<(usize, PathBuf)>,
    /// Jobs queued or running across all roots. Workers stop when this reaches zero.
    open: usize,
}

/// A parallel sizing run over a set of folders. Results land in the shared `Sizes` map
/// as each folder completes. Dropping or cancelling a batch stops its workers.
pub struct Batch {
    cancel: AtomicBool,
    roots_left: AtomicUsize,
    queue: Mutex<Queue>,
    ready: Condvar,
    roots: Vec<Root>,
}

impl Batch {
    pub fn start(paths: Vec<PathBuf>, sizes: Sizes) -> Arc<Batch> {
        let n = paths.len();
        let roots: Vec<Root> = paths
            .iter()
            .map(|p| Root { path: p.clone(), total: AtomicU64::new(0), outstanding: AtomicUsize::new(1) })
            .collect();
        let jobs: VecDeque<(usize, PathBuf)> = paths.into_iter().enumerate().collect();
        let batch = Arc::new(Batch {
            cancel: AtomicBool::new(false),
            roots_left: AtomicUsize::new(n),
            queue: Mutex::new(Queue { jobs, open: n }),
            ready: Condvar::new(),
            roots,
        });
        if n > 0 {
            let workers = std::thread::available_parallelism().map(|c| c.get()).unwrap_or(4);
            for _ in 0..workers {
                let b = batch.clone();
                let s = sizes.clone();
                std::thread::spawn(move || b.work(&s));
            }
        }
        batch
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        // Taking the queue's lock first means no worker is between its check of the flag and
        // its wait, where it would miss this wake-up and sleep for good.
        let _queue = self.queue.lock().unwrap();
        self.ready.notify_all();
    }

    /// Folders in this batch whose size is not yet known.
    pub fn roots_left(&self) -> usize {
        self.roots_left.load(Ordering::SeqCst)
    }

    fn work(&self, sizes: &Sizes) {
        loop {
            let (root, dir) = {
                let mut q = self.queue.lock().unwrap();
                loop {
                    if self.cancel.load(Ordering::SeqCst) {
                        return;
                    }
                    if let Some(job) = q.jobs.pop_front() {
                        break job;
                    }
                    if q.open == 0 {
                        return;
                    }
                    q = self.ready.wait(q).unwrap();
                }
            };

            let mut children = Vec::new();
            let mut bytes = 0u64;
            let _ = read_dir_fast(&dir, &mut |e| {
                if e.is_dir {
                    if !e.is_reparse {
                        children.push(dir.join(&e.name));
                    }
                } else {
                    bytes += e.size;
                }
                true
            });

            let r = &self.roots[root];
            r.total.fetch_add(bytes, Ordering::SeqCst);
            let n = children.len();
            if n > 0 {
                // Count the children before this job finishes, so the root can't reach zero early.
                r.outstanding.fetch_add(n, Ordering::SeqCst);
            }
            {
                let mut q = self.queue.lock().unwrap();
                q.jobs.extend(children.into_iter().map(|c| (root, c)));
                q.open += n;
                q.open -= 1;
                if n > 0 || q.open == 0 {
                    self.ready.notify_all();
                }
            }
            if r.outstanding.fetch_sub(1, Ordering::SeqCst) == 1 {
                let total = r.total.load(Ordering::SeqCst);
                sizes.lock().unwrap().insert(r.path.clone(), total);
                self.roots_left.fetch_sub(1, Ordering::SeqCst);
            }
        }
    }
}

/// Times the listing and tree sizing methods on one folder. Used by the MCP `bench_scan` tool.
pub fn benchmark(path: &Path, sizes: Sizes) -> serde_json::Value {
    use serde_json::json;
    let t = std::time::Instant::now();
    let mut count = 0usize;
    let _ = read_dir_fast(path, &mut |_| {
        count += 1;
        true
    });
    let list_ms = t.elapsed().as_secs_f64() * 1000.0;

    let t = std::time::Instant::now();
    let serial = dir_size_serial(path);
    let serial_ms = t.elapsed().as_secs_f64() * 1000.0;

    let t = std::time::Instant::now();
    let batch = Batch::start(vec![path.to_path_buf()], sizes.clone());
    while batch.roots_left() > 0 {
        std::thread::sleep(Duration::from_millis(2));
    }
    let parallel_ms = t.elapsed().as_secs_f64() * 1000.0;
    let parallel = sizes.lock().unwrap().get(path).copied().unwrap_or(0);

    json!({
        "path": path.display().to_string(),
        "top_level_entries": count,
        "list_ms": list_ms,
        "tree_serial_ms": serial_ms,
        "tree_serial_bytes": serial,
        "tree_parallel_ms": parallel_ms,
        "tree_parallel_bytes": parallel,
        "workers": std::thread::available_parallelism().map(|c| c.get()).unwrap_or(4),
    })
}
