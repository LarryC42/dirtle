//! Core file-explorer state and operations. No GUI code here: the egui window
//! and the MCP server both drive this same `Explorer`.

use serde_json::{json, Value};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrd};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// `None` means "This PC" (the drive list).
pub type Loc = Option<PathBuf>;
pub type Sizes = Arc<Mutex<HashMap<PathBuf, u64>>>;

const MAX_HISTORY: usize = 100;
/// Cap on items included in a state snapshot (the full list is still available).
const STATE_ITEM_CAP: usize = 2000;

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub ext: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SortKey {
    Name,
    Modified,
    Type,
    Size,
}

impl SortKey {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "name" => Some(Self::Name),
            "modified" | "date" => Some(Self::Modified),
            "type" => Some(Self::Type),
            "size" => Some(Self::Size),
            _ => None,
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Modified => "modified",
            Self::Type => "type",
            Self::Size => "size",
        }
    }
}

/// Every state change goes through `Explorer::apply`, so the UI and MCP share one code path.
#[derive(Clone, Debug)]
pub enum Action {
    Navigate(Loc),
    Back,
    Forward,
    Up,
    Refresh,
    NewTab,
    CloseTab(usize),
    SwitchTab(usize),
    Open(PathBuf),
    OpenExternal(PathBuf),
    /// Click / keyboard selection of a row by its view index.
    SelectRow { index: usize, ctrl: bool, shift: bool },
    /// Select (or, with `toggle`, flip) the given paths.
    Select { paths: Vec<PathBuf>, toggle: bool },
    SelectAll,
    /// Clicking a header toggles direction if the key is already active.
    Sort(SortKey),
    SetSort { key: SortKey, ascending: bool },
    SetFilter(String),
    /// `true` = treemap view, `false` = list view.
    SetView(bool),
    Analyze,
    DrillDown(PathBuf),
    TmUp,
    TmReset,
    Cut(Vec<PathBuf>),
    Copy(Vec<PathBuf>),
    Paste,
    /// Moves to the Recycle Bin (recoverable).
    Delete(Vec<PathBuf>),
    NewFolder(String),
    NewFile(String),
    Rename { path: PathBuf, name: String },
}

pub struct Tab {
    pub history: Vec<Loc>,
    pub index: usize,
    pub entries: Vec<Entry>,
    /// Indices into `entries`, filtered and sorted. This is what the list shows.
    pub view: Vec<usize>,
    pub selected: BTreeSet<PathBuf>,
    pub focus: Option<usize>,
    pub anchor: Option<usize>,
    pub sort: SortKey,
    pub ascending: bool,
    pub filter: String,
    pub error: Option<String>,
    pub loading: bool,
    rx: Option<mpsc::Receiver<Result<Vec<Entry>, String>>>,
    pub pending_select: Option<PathBuf>,
}

impl Tab {
    pub fn new(loc: Loc) -> Self {
        Self {
            history: vec![loc],
            index: 0,
            entries: Vec::new(),
            view: Vec::new(),
            selected: BTreeSet::new(),
            focus: None,
            anchor: None,
            sort: SortKey::Name,
            ascending: true,
            filter: String::new(),
            error: None,
            loading: false,
            rx: None,
            pending_select: None,
        }
    }

    pub fn cur(&self) -> &Loc {
        &self.history[self.index]
    }

    pub fn title(&self) -> String {
        match self.cur() {
            None => "This PC".into(),
            Some(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.display().to_string()),
        }
    }

    fn push(&mut self, loc: Loc) {
        self.history.truncate(self.index + 1);
        self.history.push(loc);
        if self.history.len() > MAX_HISTORY {
            self.history.remove(0);
        }
        self.index = self.history.len() - 1;
        self.reset_location();
    }

    fn step(&mut self, delta: isize) -> bool {
        let next = self.index as isize + delta;
        if next < 0 || next >= self.history.len() as isize {
            return false;
        }
        self.index = next as usize;
        self.reset_location();
        true
    }

    fn reset_location(&mut self) {
        self.entries.clear();
        self.view.clear();
        self.selected.clear();
        self.focus = None;
        self.anchor = None;
        self.filter.clear();
        self.error = None;
    }

    /// Starts a background listing of the current location.
    fn request_load(&mut self) {
        let loc = self.cur().clone();
        let (tx, rx) = mpsc::channel();
        self.loading = true;
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let result = match &loc {
                None => Ok(list_drives()),
                Some(p) => list_dir(p),
            };
            let _ = tx.send(result);
        });
    }

    /// Picks up a finished listing. Returns true if the entries changed.
    fn poll(&mut self) -> bool {
        let Some(rx) = &self.rx else { return false };
        match rx.try_recv() {
            Ok(Ok(entries)) => {
                self.entries = entries;
                self.error = None;
                self.loading = false;
                self.rx = None;
                true
            }
            Ok(Err(e)) => {
                self.error = Some(e);
                self.entries.clear();
                self.loading = false;
                self.rx = None;
                true
            }
            Err(mpsc::TryRecvError::Empty) => false,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.loading = false;
                self.rx = None;
                false
            }
        }
    }

    pub fn rebuild_view(&mut self, sizes: &HashMap<PathBuf, u64>) {
        let q = self.filter.to_lowercase();
        let entries = &self.entries;
        let mut view: Vec<usize> = (0..entries.len())
            .filter(|&i| q.is_empty() || entries[i].name.to_lowercase().contains(&q))
            .collect();
        let (key, asc) = (self.sort, self.ascending);
        view.sort_by(|&a, &b| {
            let (x, y) = (&entries[a], &entries[b]);
            // Folders always come first, whatever the sort direction.
            if x.is_dir != y.is_dir {
                return if x.is_dir { Ordering::Less } else { Ordering::Greater };
            }
            let ord = match key {
                SortKey::Name => x.name.to_lowercase().cmp(&y.name.to_lowercase()),
                SortKey::Modified => x.modified.cmp(&y.modified),
                SortKey::Type => x.ext.cmp(&y.ext).then_with(|| x.name.cmp(&y.name)),
                SortKey::Size => entry_size(x, sizes).cmp(&entry_size(y, sizes)),
            };
            if asc { ord } else { ord.reverse() }
        });
        self.view = view;
    }
}

pub fn entry_size(e: &Entry, sizes: &HashMap<PathBuf, u64>) -> u64 {
    if e.is_dir {
        sizes.get(&e.path).copied().unwrap_or(0)
    } else {
        e.size
    }
}

pub fn list_drives() -> Vec<Entry> {
    ('A'..='Z')
        .filter_map(|c| {
            let root = PathBuf::from(format!("{c}:\\"));
            root.exists().then(|| Entry {
                name: format!("{c}:\\"),
                path: root,
                is_dir: true,
                size: 0,
                modified: None,
                ext: String::new(),
            })
        })
        .collect()
}

pub fn list_dir(p: &Path) -> Result<Vec<Entry>, String> {
    let rd = fs::read_dir(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let mut out = Vec::new();
    for ent in rd.flatten() {
        let Ok(md) = ent.metadata() else { continue };
        let path = ent.path();
        let mut is_dir = md.is_dir();
        if md.file_type().is_symlink() {
            is_dir = fs::metadata(&path).map(|m| m.is_dir()).unwrap_or(false);
        }
        let ext = if is_dir {
            String::new()
        } else {
            path.extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default()
        };
        out.push(Entry {
            name: ent.file_name().to_string_lossy().into_owned(),
            path,
            is_dir,
            size: if is_dir { 0 } else { md.len() },
            modified: md.modified().ok(),
            ext,
        });
    }
    Ok(out)
}

/// Total size of everything under `root`. Symlinks are skipped to avoid loops.
pub fn dir_size(root: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for ent in rd.flatten() {
            let Ok(md) = ent.metadata() else { continue };
            if md.file_type().is_symlink() {
                continue;
            }
            if md.is_dir() {
                stack.push(ent.path());
            } else {
                total += md.len();
            }
        }
    }
    total
}

fn copy_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        fs::create_dir(dst)?;
        for ent in fs::read_dir(src)? {
            let ent = ent?;
            copy_recursive(&ent.path(), &dst.join(ent.file_name()))?;
        }
        Ok(())
    } else {
        fs::copy(src, dst).map(|_| ())
    }
}

fn move_path(src: &Path, dst: &Path) -> std::io::Result<()> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        // Different volume: copy, then remove the original.
        Err(_) => {
            copy_recursive(src, dst)?;
            if src.is_dir() {
                fs::remove_dir_all(src)
            } else {
                fs::remove_file(src)
            }
        }
    }
}

/// `dir/name`, or `dir/name - Copy`, `name - Copy (2)`, ... if that already exists.
pub fn unique_dest(dir: &Path, name: &OsStr) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let p = Path::new(name);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = p
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let mut k = 1;
    loop {
        let suffix = if k == 1 { " - Copy".to_string() } else { format!(" - Copy ({k})") };
        let c = dir.join(format!("{stem}{suffix}{ext}"));
        if !c.exists() {
            return c;
        }
        k += 1;
    }
}

pub fn valid_name(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && t != "." && t != ".." && !t.contains(['/', '\\'])
}

pub fn open_external(p: &Path) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(p).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(p).spawn();
}

pub fn fmt_size(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

fn epoch_ms(t: Option<SystemTime>) -> Value {
    t.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| json!(d.as_millis() as u64))
        .unwrap_or(Value::Null)
}

fn loc_str(loc: &Loc) -> String {
    loc.as_ref().map(|p| p.display().to_string()).unwrap_or_default()
}

fn entry_json(index: usize, e: &Entry, sizes: &HashMap<PathBuf, u64>) -> Value {
    json!({
        "index": index,
        "name": e.name,
        "path": e.path.display().to_string(),
        "is_dir": e.is_dir,
        "size": entry_size(e, sizes),
        "modified_ms": epoch_ms(e.modified),
        "ext": e.ext,
    })
}

/// A rectangle in plain f64 coordinates (no GUI types in the core).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect2 {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Squarified treemap (Bruls et al.). `vals` must be sorted descending and all > 0.
/// Returns one rectangle per value, in the same order, tiling the bounds.
pub fn squarify(vals: &[f64], bounds: Rect2) -> Vec<Rect2> {
    let total: f64 = vals.iter().sum();
    if total <= 0.0 || vals.is_empty() {
        return Vec::new();
    }
    let scale = (bounds.w * bounds.h) / total;
    let areas: Vec<f64> = vals.iter().map(|v| v * scale).collect();
    let worst = |row: &[f64], side: f64| -> f64 {
        let sum: f64 = row.iter().sum();
        let max = row.iter().cloned().fold(0.0, f64::max);
        let min = row.iter().cloned().fold(f64::MAX, f64::min);
        let (s2, sum2) = (side * side, sum * sum);
        (s2 * max / sum2).max(sum2 / (s2 * min))
    };
    let mut out = Vec::with_capacity(vals.len());
    let mut r = bounds;
    let mut i = 0;
    while i < areas.len() {
        let side = r.w.min(r.h);
        // Grow the current row while it keeps the rectangles closer to square.
        let mut j = i + 1;
        let mut best = worst(&areas[i..j], side);
        while j < areas.len() {
            let w = worst(&areas[i..=j], side);
            if w > best {
                break;
            }
            best = w;
            j += 1;
        }
        let row_sum: f64 = areas[i..j].iter().sum();
        let thick = row_sum / side;
        if r.w >= r.h {
            // Row is a vertical strip on the left.
            let mut y = r.y;
            for &a in &areas[i..j] {
                let h = a / row_sum * r.h;
                out.push(Rect2 { x: r.x, y, w: thick, h });
                y += h;
            }
            r.x += thick;
            r.w -= thick;
        } else {
            // Row is a horizontal strip on top.
            let mut x = r.x;
            for &a in &areas[i..j] {
                let w = a / row_sum * r.w;
                out.push(Rect2 { x, y: r.y, w, h: thick });
                x += w;
            }
            r.y += thick;
            r.h -= thick;
        }
        i = j;
    }
    out
}

pub struct Explorer {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub clipboard: Option<(bool, Vec<PathBuf>)>,
    pub sizes: Sizes,
    pub analyzing: Arc<AtomicUsize>,
    pub treemap: bool,
    /// Drill-down root for the treemap; `None` shows the active tab's folder.
    pub tm_root: Option<PathBuf>,
    pub tm_entries: Vec<Entry>,
    tm_rx: Option<mpsc::Receiver<Result<Vec<Entry>, String>>>,
}

impl Default for Explorer {
    fn default() -> Self {
        Self::new()
    }
}

impl Explorer {
    pub fn new() -> Self {
        let mut ex = Self {
            tabs: vec![Tab::new(dirs::home_dir())],
            active: 0,
            clipboard: None,
            sizes: Arc::new(Mutex::new(HashMap::new())),
            analyzing: Arc::new(AtomicUsize::new(0)),
            treemap: false,
            tm_root: None,
            tm_entries: Vec::new(),
            tm_rx: None,
        };
        ex.load_active();
        ex
    }

    pub fn active_tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    fn active_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    fn sizes_map(&self) -> HashMap<PathBuf, u64> {
        self.sizes.lock().unwrap().clone()
    }

    fn load_active(&mut self) {
        self.active_mut().request_load();
    }

    fn reset_treemap(&mut self) {
        self.tm_root = None;
        self.tm_entries.clear();
        self.tm_rx = None;
    }

    /// The entries the treemap draws: the drill-down folder, or the tab's folder.
    pub fn treemap_entries(&self) -> &[Entry] {
        match &self.tm_root {
            None => &self.active_tab().entries,
            Some(_) => &self.tm_entries,
        }
    }

    /// Treemap tiles as (index into `treemap_entries`, size), largest first, zero sizes skipped.
    pub fn treemap_items(&self) -> Vec<(usize, u64)> {
        let sizes = self.sizes.lock().unwrap();
        let mut items: Vec<(usize, u64)> = self
            .treemap_entries()
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let s = entry_size(e, &sizes);
                (s > 0).then_some((i, s))
            })
            .collect();
        drop(sizes);
        items.sort_by_key(|&(_, size)| std::cmp::Reverse(size));
        items
    }

    /// True while anything is loading or being measured.
    pub fn is_busy(&self) -> bool {
        self.loads_busy() || self.analyzing.load(AtomicOrd::SeqCst) > 0
    }

    /// True while a folder listing (tab or drill-down) is still loading.
    pub fn loads_busy(&self) -> bool {
        self.tabs.iter().any(|t| t.loading) || self.tm_rx.is_some()
    }

    /// Applies finished background work. Call before reading state.
    pub fn poll(&mut self) {
        let sizes = self.sizes_map();
        for t in &mut self.tabs {
            if t.poll() {
                t.rebuild_view(&sizes);
                if let Some(p) = t.pending_select.take() {
                    t.selected = BTreeSet::from([p.clone()]);
                    t.focus = t.view.iter().position(|&ei| t.entries[ei].path == p);
                    t.anchor = t.focus;
                }
                let present: HashSet<&PathBuf> = t.entries.iter().map(|e| &e.path).collect();
                let kept: BTreeSet<PathBuf> =
                    t.selected.iter().filter(|p| present.contains(p)).cloned().collect();
                t.selected = kept;
            }
        }
        match self.tm_rx.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(Ok(entries))) => {
                self.measure_unknown(&entries);
                self.tm_entries = entries;
                self.tm_rx = None;
            }
            Some(Ok(Err(e))) => {
                // Drill target unreadable: fall back to the tab's folder and report it.
                self.tm_root = None;
                self.tm_rx = None;
                self.last_error_hint(e);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => self.tm_rx = None,
            _ => {}
        }
        // Keep the size column current while folders are being measured.
        if self.analyzing.load(AtomicOrd::SeqCst) > 0 {
            self.rebuild_active_view();
        }
    }

    fn last_error_hint(&mut self, e: String) {
        // Surface through the active tab's error so both UI and MCP can see it.
        self.active_mut().error = Some(e);
    }

    fn rebuild_active_view(&mut self) {
        let sizes = self.sizes_map();
        self.active_mut().rebuild_view(&sizes);
    }

    fn measure_unknown(&self, entries: &[Entry]) {
        let known = self.sizes.lock().unwrap();
        let children: Vec<PathBuf> = entries
            .iter()
            .filter(|e| e.is_dir && !known.contains_key(&e.path))
            .map(|e| e.path.clone())
            .collect();
        drop(known);
        self.analyze_paths(children);
    }

    /// Measures the given folders in parallel worker threads.
    fn analyze_paths(&self, children: Vec<PathBuf>) {
        let n = children.len();
        if n == 0 {
            return;
        }
        self.analyzing.fetch_add(n, AtomicOrd::SeqCst);
        let queue = Arc::new(Mutex::new(children));
        let workers = std::thread::available_parallelism()
            .map(|c| c.get())
            .unwrap_or(4)
            .min(n);
        for _ in 0..workers {
            let queue = queue.clone();
            let sizes = self.sizes.clone();
            let analyzing = self.analyzing.clone();
            std::thread::spawn(move || loop {
                let job = queue.lock().unwrap().pop();
                let Some(path) = job else { break };
                let total = dir_size(&path);
                sizes.lock().unwrap().insert(path, total);
                analyzing.fetch_sub(1, AtomicOrd::SeqCst);
            });
        }
    }

    /// Paths the file commands act on: the selection, else the focused row.
    pub fn targets(&self) -> Vec<PathBuf> {
        let t = self.active_tab();
        if !t.selected.is_empty() {
            return t.selected.iter().cloned().collect();
        }
        t.focus
            .and_then(|vi| t.view.get(vi))
            .map(|&ei| vec![t.entries[ei].path.clone()])
            .unwrap_or_default()
    }

    /// The folder the active tab shows, or an error when on the drive list.
    fn current_dir(&self) -> Result<PathBuf, String> {
        self.active_tab()
            .cur()
            .clone()
            .ok_or_else(|| "This PC has no folder; navigate into a folder first".to_string())
    }

    /// Applies one action. Errors describe what went wrong; state is left consistent.
    pub fn apply(&mut self, action: Action) -> Result<(), String> {
        match action {
            Action::Navigate(loc) => {
                self.reset_treemap();
                self.active_mut().push(loc);
                self.load_active();
            }
            Action::Back => {
                self.reset_treemap();
                if self.active_mut().step(-1) {
                    self.load_active();
                }
            }
            Action::Forward => {
                self.reset_treemap();
                if self.active_mut().step(1) {
                    self.load_active();
                }
            }
            Action::Up => {
                let target = match self.active_tab().cur().clone() {
                    None => return Ok(()),
                    Some(p) => match p.parent() {
                        Some(par) if !par.as_os_str().is_empty() => Some(par.to_path_buf()),
                        // Drive root: up means the drive list.
                        _ => None,
                    },
                };
                return self.apply(Action::Navigate(target));
            }
            Action::Refresh => {
                self.active_mut().request_load();
            }
            Action::NewTab => {
                let loc = self.active_tab().cur().clone();
                self.tabs.push(Tab::new(loc));
                self.active = self.tabs.len() - 1;
                self.load_active();
            }
            Action::CloseTab(i) => {
                if i >= self.tabs.len() {
                    return Err(format!("no tab at index {i}"));
                }
                if self.tabs.len() == 1 {
                    self.tabs[0] = Tab::new(dirs::home_dir());
                } else {
                    self.tabs.remove(i);
                    if self.active >= self.tabs.len() {
                        self.active = self.tabs.len() - 1;
                    } else if i < self.active {
                        self.active -= 1;
                    }
                }
                self.reset_treemap();
                self.load_active();
            }
            Action::SwitchTab(i) => {
                if i >= self.tabs.len() {
                    return Err(format!("no tab at index {i}"));
                }
                self.active = i;
                self.reset_treemap();
                self.load_active();
            }
            Action::Open(p) => {
                if p.is_dir() {
                    return self.apply(Action::Navigate(Some(p)));
                }
                if !p.exists() {
                    return Err(format!("{} does not exist", p.display()));
                }
                open_external(&p);
            }
            Action::OpenExternal(p) => open_external(&p),
            Action::SelectRow { index, ctrl, shift } => {
                let t = self.active_mut();
                let Some(&ei) = t.view.get(index) else {
                    return Err(format!("row {index} is out of range"));
                };
                let path = t.entries[ei].path.clone();
                if shift && t.anchor.is_some() {
                    let a = t.anchor.unwrap_or(index);
                    let (lo, hi) = (a.min(index), a.max(index));
                    t.selected = t.view[lo..=hi].iter().map(|&i| t.entries[i].path.clone()).collect();
                } else if ctrl {
                    if !t.selected.remove(&path) {
                        t.selected.insert(path);
                    }
                    t.anchor = Some(index);
                } else {
                    t.selected = BTreeSet::from([path]);
                    t.anchor = Some(index);
                }
                t.focus = Some(index);
            }
            Action::Select { paths, toggle } => {
                let t = self.active_mut();
                let known: HashSet<PathBuf> = t.entries.iter().map(|e| e.path.clone()).collect();
                if let Some(missing) = paths.iter().find(|p| !known.contains(*p)) {
                    return Err(format!("{} is not in this folder", missing.display()));
                }
                if toggle {
                    for p in &paths {
                        if !t.selected.remove(p) {
                            t.selected.insert(p.clone());
                        }
                    }
                } else {
                    t.selected = paths.iter().cloned().collect();
                }
                t.focus = paths
                    .last()
                    .and_then(|last| t.view.iter().position(|&ei| t.entries[ei].path == *last));
                t.anchor = t.focus;
            }
            Action::SelectAll => {
                let t = self.active_mut();
                let all: BTreeSet<PathBuf> = t.view.iter().map(|&i| t.entries[i].path.clone()).collect();
                t.selected = all;
            }
            Action::Sort(k) => {
                let t = self.active_mut();
                if t.sort == k {
                    t.ascending = !t.ascending;
                } else {
                    t.sort = k;
                    t.ascending = true;
                }
                self.rebuild_active_view();
            }
            Action::SetSort { key, ascending } => {
                let t = self.active_mut();
                t.sort = key;
                t.ascending = ascending;
                self.rebuild_active_view();
            }
            Action::SetFilter(text) => {
                let t = self.active_mut();
                t.filter = text;
                t.focus = None;
                self.rebuild_active_view();
            }
            Action::SetView(treemap) => {
                self.treemap = treemap;
                if treemap {
                    let entries = self.active_tab().entries.clone();
                    self.measure_unknown(&entries);
                }
            }
            Action::Analyze => {
                let t = self.active_tab();
                if t.cur().is_none() {
                    return Err("open a folder first".into());
                }
                let children: Vec<PathBuf> = t
                    .entries
                    .iter()
                    .filter(|e| e.is_dir)
                    .map(|e| e.path.clone())
                    .collect();
                self.analyze_paths(children);
            }
            Action::DrillDown(p) => {
                self.tm_root = Some(p.clone());
                self.tm_entries.clear();
                let (tx, rx) = mpsc::channel();
                self.tm_rx = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(list_dir(&p));
                });
            }
            Action::TmUp => {
                if let Some(root) = self.tm_root.clone() {
                    let tab_dir = self.active_tab().cur().clone();
                    let parent = root.parent().map(|p| p.to_path_buf());
                    let at_tab = parent.is_none() || tab_dir.as_ref() == parent.as_ref();
                    return match (at_tab, parent) {
                        (false, Some(p)) => self.apply(Action::DrillDown(p)),
                        _ => self.apply(Action::TmReset),
                    };
                }
            }
            Action::TmReset => self.reset_treemap(),
            Action::Cut(paths) => return self.set_clipboard(true, paths),
            Action::Copy(paths) => return self.set_clipboard(false, paths),
            Action::Paste => return self.paste(),
            Action::Delete(paths) => return self.delete(paths),
            Action::NewFolder(name) => {
                let dir = self.current_dir()?;
                if !valid_name(&name) {
                    return Err(format!("invalid name {name:?}"));
                }
                let p = dir.join(name.trim());
                fs::create_dir(&p).map_err(|e| e.to_string())?;
                self.active_mut().pending_select = Some(p);
                self.load_active();
            }
            Action::NewFile(name) => {
                let dir = self.current_dir()?;
                if !valid_name(&name) {
                    return Err(format!("invalid name {name:?}"));
                }
                let p = dir.join(name.trim());
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&p)
                    .map_err(|e| e.to_string())?;
                self.active_mut().pending_select = Some(p);
                self.load_active();
            }
            Action::Rename { path, name } => {
                if !valid_name(&name) {
                    return Err(format!("invalid name {name:?}"));
                }
                let new = path.with_file_name(name.trim());
                if new != path && new.exists() {
                    return Err(format!("{} already exists", new.display()));
                }
                fs::rename(&path, &new).map_err(|e| e.to_string())?;
                self.active_mut().pending_select = Some(new);
                self.load_active();
            }
        }
        Ok(())
    }

    fn set_clipboard(&mut self, is_cut: bool, paths: Vec<PathBuf>) -> Result<(), String> {
        if paths.is_empty() {
            return Err("nothing selected".into());
        }
        self.clipboard = Some((is_cut, paths));
        Ok(())
    }

    fn paste(&mut self) -> Result<(), String> {
        let Some((is_cut, paths)) = self.clipboard.clone() else {
            return Err("clipboard is empty".into());
        };
        let dest = self.current_dir()?;
        let mut errors = Vec::new();
        for src in &paths {
            let Some(name) = src.file_name() else { continue };
            if is_cut && src.parent() == Some(dest.as_path()) {
                continue;
            }
            if src.is_dir() && dest.starts_with(src) {
                errors.push(format!("{}: cannot place a folder inside itself", name.to_string_lossy()));
                continue;
            }
            let dst = unique_dest(&dest, name);
            let r = if is_cut { move_path(src, &dst) } else { copy_recursive(src, &dst) };
            if let Err(e) = r {
                errors.push(format!("{}: {e}", name.to_string_lossy()));
            }
        }
        if is_cut {
            self.clipboard = None;
        }
        self.load_active();
        join_errors(errors)
    }

    fn delete(&mut self, paths: Vec<PathBuf>) -> Result<(), String> {
        if paths.is_empty() {
            return Err("nothing to delete".into());
        }
        let mut errors = Vec::new();
        for p in &paths {
            if let Err(e) = trash::delete(p) {
                errors.push(format!("{}: {e}", p.display()));
            }
        }
        self.active_mut().selected.clear();
        self.load_active();
        join_errors(errors)
    }

    /// State snapshot for the UI tests and the MCP server.
    pub fn state_json(&self) -> Value {
        let sizes = self.sizes_map();
        let tabs: Vec<Value> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(i, t)| {
                json!({
                    "index": i,
                    "active": i == self.active,
                    "title": t.title(),
                    "path": loc_str(t.cur()),
                    "history_index": t.index,
                    "history_len": t.history.len(),
                    "loading": t.loading,
                    "error": t.error,
                    "sort": t.sort.as_str(),
                    "ascending": t.ascending,
                    "filter": t.filter,
                    "item_count": t.view.len(),
                    "selected_count": t.selected.len(),
                })
            })
            .collect();
        let t = self.active_tab();
        let items: Vec<Value> = t
            .view
            .iter()
            .take(STATE_ITEM_CAP)
            .enumerate()
            .map(|(vi, &ei)| entry_json(vi, &t.entries[ei], &sizes))
            .collect();
        let selected: Vec<String> = t.selected.iter().map(|p| p.display().to_string()).collect();
        json!({
            "active_tab": self.active,
            "tabs": tabs,
            "path": loc_str(t.cur()),
            "items": items,
            "items_total": t.view.len(),
            "items_truncated": t.view.len() > STATE_ITEM_CAP,
            "selected": selected,
            "focus": t.focus,
            "view": if self.treemap { "treemap" } else { "list" },
            "treemap_root": self.tm_root.as_ref().map(|p| p.display().to_string()),
            "clipboard": self.clipboard.as_ref().map(|(cut, paths)| json!({
                "mode": if *cut { "cut" } else { "copy" },
                "paths": paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
            })),
            "analyzing": self.analyzing.load(AtomicOrd::SeqCst),
            "busy": self.is_busy(),
        })
    }
}

fn join_errors(errors: Vec<String>) -> Result<(), String> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!("{} error(s): {}", errors.len(), errors.join("; ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squarify_tiles_fill_bounds() {
        let bounds = Rect2 { x: 0.0, y: 0.0, w: 640.0, h: 400.0 };
        let vals = [50.0, 30.0, 10.0, 5.0, 3.0, 1.0, 1.0];
        let rects = squarify(&vals, bounds);
        assert_eq!(rects.len(), vals.len());
        let area: f64 = rects.iter().map(|r| r.w * r.h).sum();
        assert!((area - 640.0 * 400.0).abs() < 1.0, "area was {area}");
        for r in &rects {
            assert!(r.x >= -0.01 && r.y >= -0.01);
            assert!(r.x + r.w <= 640.01 && r.y + r.h <= 400.01, "{r:?} outside bounds");
        }
    }
}
