//! Core file-explorer state and operations. No GUI code here: the egui window
//! and the MCP server both drive this same `Explorer`.

use crate::rules;
use crate::scan::{self, Batch, RawEntry};
use ignore::gitignore::Gitignore;
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// `None` means "This PC" (the drive list).
pub type Loc = Option<PathBuf>;
pub type Sizes = Arc<Mutex<HashMap<PathBuf, u64>>>;

const MAX_HISTORY: usize = 100;
/// Entries per streamed batch: small enough that the first rows appear at once.
const BATCH: usize = 256;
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
    /// Windows "hidden" attribute.
    pub hidden: bool,
    /// The synthetic ".." row that goes up one level.
    pub is_parent: bool,
    /// A `.gitignore` rule of the folder it was listed for ignores it. Worked out once, as
    /// the listing is read, because the views ask on every frame.
    pub ignored: bool,
}

impl Entry {
    /// Hidden means the Windows hidden attribute or a leading '.' (such as `.git`).
    /// These are one thing to the user: a "hidden" folder is a dot-folder, and vice versa.
    pub fn is_hidden(&self) -> bool {
        !self.is_parent && (self.hidden || self.name.starts_with('.'))
    }
}

/// Whether hidden items are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Visibility {
    pub hidden: bool,
}

impl Visibility {
    /// Hidden items show when `hidden` is set. Otherwise they and `.gitignore`d items are left out.
    fn shows(&self, e: &Entry, ignored: bool) -> bool {
        e.is_parent || self.hidden || (!e.is_hidden() && !ignored)
    }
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
    /// Reload the current folder (F5).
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
    SetVisibility(Visibility),
    SetView(ViewMode),
    /// Next view in the order list -> icons -> treemap -> blocks -> cone -> list (F4).
    CycleView,
    /// Space by type on or off (F6). Off returns to the view it was opened from.
    ToggleTypes,
    /// Measure the subfolders of the current folder.
    Analyze,
    DrillDown(PathBuf),
    TmUp,
    TmReset,
    /// By-type view: list the files with this extension (lower case, no dot), or none.
    TypesPick(Option<String>),
    /// By-type view: build the drive's index again.
    TypesRescan,
    Cut(Vec<PathBuf>),
    Copy(Vec<PathBuf>),
    Paste,
    /// Moves to the Recycle Bin (recoverable).
    Delete(Vec<PathBuf>),
    NewFolder(String),
    NewFile(String),
    Rename { path: PathBuf, name: String },
    /// Move (or copy) items into a folder: a drag and drop. Never overwrites.
    Transfer { paths: Vec<PathBuf>, dest: PathBuf, mv: bool },
    /// Write an internet shortcut (.url) for `url` into `dir`: a link dropped from a browser.
    NewShortcut { dir: PathBuf, name: String, url: String },
    /// A Windows shortcut (.lnk) beside each item.
    CreateShortcut(Vec<PathBuf>),
    /// Zip the items into a new archive beside the first.
    Compress(Vec<PathBuf>),
}

/// Messages from a listing thread.
enum LoadMsg {
    Batch(Vec<Entry>),
    Done(Result<(), String>),
}

fn make_entry(dir: &Path, r: RawEntry, ignores: &[Gitignore]) -> Entry {
    let ext = if r.is_dir {
        String::new()
    } else {
        Path::new(&r.name)
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    let path = dir.join(&r.name);
    Entry {
        ignored: !ignores.is_empty() && rules::is_ignored(ignores, &path, r.is_dir),
        path,
        name: r.name,
        is_dir: r.is_dir,
        size: if r.is_dir { 0 } else { r.size },
        modified: r.modified,
        ext,
        hidden: r.hidden,
        is_parent: false,
    }
}

/// The ".." row for `loc`, or None at a drive root and on the drive list.
fn parent_entry(loc: &Loc) -> Option<Entry> {
    let p = loc.as_ref()?.parent()?;
    if p.as_os_str().is_empty() {
        return None;
    }
    Some(Entry {
        name: "..".into(),
        path: p.to_path_buf(),
        is_dir: true,
        size: 0,
        modified: None,
        ext: String::new(),
        hidden: false,
        is_parent: true,
        ignored: false,
    })
}

/// Orders two names as their lower-case forms would be ordered, without building them.
pub fn cmp_ignore_case(a: &str, b: &str) -> Ordering {
    if a.is_ascii() && b.is_ascii() {
        return a.bytes().map(|c| c.to_ascii_lowercase()).cmp(b.bytes().map(|c| c.to_ascii_lowercase()));
    }
    a.chars().flat_map(char::to_lowercase).cmp(b.chars().flat_map(char::to_lowercase))
}

/// Whether `hay` holds `needle`, which must already be lower case, whatever the case of `hay`.
/// Nothing is copied for a plain ASCII name.
pub fn contains_lower(hay: &str, needle: &str) -> bool {
    if hay.is_ascii() { crate::types::holds(hay, needle) } else { hay.to_lowercase().contains(needle) }
}

/// Streams a folder listing to `tx` in batches, so rows appear while the rest is still being read.
fn spawn_listing(loc: Loc, ignores: Vec<Gitignore>, tx: Sender<LoadMsg>) {
    std::thread::spawn(move || {
        let Some(dir) = loc else {
            let _ = tx.send(LoadMsg::Batch(list_drives()));
            let _ = tx.send(LoadMsg::Done(Ok(())));
            return;
        };
        let mut batch = Vec::with_capacity(BATCH);
        let res = scan::read_dir_fast(&dir, &mut |raw| {
            batch.push(make_entry(&dir, raw, &ignores));
            if batch.len() >= BATCH {
                return tx.send(LoadMsg::Batch(std::mem::take(&mut batch))).is_ok();
            }
            true
        });
        if !batch.is_empty() {
            let _ = tx.send(LoadMsg::Batch(batch));
        }
        let done = res.map_err(|e| format!("{}: {e}", dir.display()));
        let _ = tx.send(LoadMsg::Done(done));
    });
}

pub struct Tab {
    pub history: Vec<Loc>,
    pub index: usize,
    /// Everything read so far, including the ".." row. Hidden items are kept here and
    /// filtered out of `view`, so toggling visibility needs no reload.
    pub entries: Vec<Entry>,
    /// Indices into `entries`, filtered and sorted. This is what the list shows.
    pub view: Vec<usize>,
    pub selected: BTreeSet<PathBuf>,
    pub focus: Option<usize>,
    pub anchor: Option<usize>,
    pub sort: SortKey,
    pub ascending: bool,
    pub filter: String,
    /// The filter each folder had when it was last left, restored when navigating back to it.
    pub folder_filters: HashMap<Loc, String>,
    pub error: Option<String>,
    pub loading: bool,
    rx: Option<Receiver<LoadMsg>>,
    /// Refresh collects into here and swaps at the end, so the list does not blank out.
    staging: Option<Vec<Entry>>,
    pub pending_select: Option<PathBuf>,
    /// The filter also matches the name of an item's kind ("d" keeps documents). Set for
    /// the views that group or colour by kind.
    pub by_kind: bool,
    /// `.gitignore` matchers for this folder; empty outside a git repository.
    pub ignores: Vec<Gitignore>,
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
            folder_filters: HashMap::new(),
            error: None,
            loading: false,
            rx: None,
            staging: None,
            pending_select: None,
            by_kind: false,
            ignores: Vec::new(),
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

    /// Keeps the current folder's filter for when the user comes back to it.
    fn remember_filter(&mut self) {
        let here = self.cur().clone();
        if self.filter.is_empty() {
            self.folder_filters.remove(&here);
        } else {
            self.folder_filters.insert(here, self.filter.clone());
        }
    }

    fn push(&mut self, loc: Loc) {
        self.remember_filter();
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
        self.remember_filter();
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
        self.filter = self.folder_filters.get(self.cur()).cloned().unwrap_or_default();
        self.error = None;
        self.pending_select = None;
    }

    /// Starts reading the current folder. `replace` keeps the old rows until the new
    /// listing completes (used by refresh); otherwise rows stream in as they are read.
    fn request_load(&mut self, replace: bool) {
        let loc = self.cur().clone();
        self.ignores = loc.as_deref().map(rules::for_dir).unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        let mut head = Vec::new();
        head.extend(parent_entry(&loc));
        if replace {
            self.staging = Some(head);
        } else {
            self.staging = None;
            self.entries = head;
            self.view.clear();
            self.error = None;
        }
        self.loading = true;
        self.rx = Some(rx);
        spawn_listing(loc, self.ignores.clone(), tx);
    }

    /// Applies streamed listing messages. Returns (changed, finished_ok).
    fn poll(&mut self) -> (bool, bool) {
        let Some(rx) = self.rx.take() else { return (false, false) };
        let mut changed = false;
        let mut finished = false;
        loop {
            match rx.try_recv() {
                Ok(LoadMsg::Batch(v)) => {
                    changed = true;
                    match &mut self.staging {
                        Some(s) => s.extend(v),
                        None => self.entries.extend(v),
                    }
                }
                Ok(LoadMsg::Done(res)) => {
                    changed = true;
                    self.loading = false;
                    match (res, self.staging.take()) {
                        (Ok(()), Some(s)) => {
                            // A refresh that worked also clears the error an earlier one left.
                            self.entries = s;
                            self.error = None;
                            finished = true;
                        }
                        (Ok(()), None) => finished = true,
                        (Err(e), _) => {
                            self.error = Some(e);
                            self.entries.clear();
                        }
                    }
                    break;
                }
                Err(TryRecvError::Empty) => {
                    self.rx = Some(rx);
                    break;
                }
                Err(TryRecvError::Disconnected) => {
                    self.loading = false;
                    self.staging = None;
                    break;
                }
            }
        }
        (changed, finished)
    }

    /// True when this folder's `.gitignore` rules ignore `e`.
    pub fn is_ignored(&self, e: &Entry) -> bool {
        e.ignored
    }

    /// Rebuilds `view` from `entries` using the filter, visibility and sort. `sizes` must
    /// already be locked by the caller, so no lock is taken here.
    pub fn rebuild_view(&mut self, sizes: &HashMap<PathBuf, u64>, vis: Visibility) {
        // Keep the focused item (by path) across rebuilds, so sorting and streaming don't move it.
        let prev = self.focus.and_then(|vi| self.view.get(vi)).map(|&ei| self.entries[ei].path.clone());
        let q = self.filter.to_lowercase();
        let by_kind = self.by_kind;
        let entries = &self.entries;
        let mut view: Vec<usize> = (0..entries.len())
            .filter(|&i| {
                let e = &entries[i];
                e.is_parent || (vis.shows(e, self.is_ignored(e)) && filter_keeps(e, &q, by_kind))
            })
            .collect();
        let (key, asc) = (self.sort, self.ascending);
        view.sort_by(|&a, &b| {
            let (x, y) = (&entries[a], &entries[b]);
            // The ".." row is always first; folders come before files in every order.
            if x.is_parent != y.is_parent {
                return if x.is_parent { Ordering::Less } else { Ordering::Greater };
            }
            if x.is_dir != y.is_dir {
                return if x.is_dir { Ordering::Less } else { Ordering::Greater };
            }
            let ord = match key {
                SortKey::Name => cmp_ignore_case(&x.name, &y.name),
                SortKey::Modified => x.modified.cmp(&y.modified),
                SortKey::Type => x.ext.cmp(&y.ext).then_with(|| x.name.cmp(&y.name)),
                SortKey::Size => entry_size(x, sizes).cmp(&entry_size(y, sizes)),
            };
            if asc { ord } else { ord.reverse() }
        });
        let found = prev.and_then(|p| view.iter().position(|&ei| entries[ei].path == p));
        self.view = view;
        // Something is always focused and selected when the list has rows.
        self.focus = match found {
            Some(vi) => Some(vi),
            None if self.view.is_empty() => None,
            None => {
                self.selected.clear();
                Some(0)
            }
        };
        if self.selected.is_empty()
            && let Some(vi) = self.focus {
                let p = self.entries[self.view[vi]].path.clone();
                self.selected.insert(p);
            }
    }
}

pub fn entry_size(e: &Entry, sizes: &HashMap<PathBuf, u64>) -> u64 {
    if e.is_dir {
        sizes.get(&e.path).copied().unwrap_or(0)
    } else {
        e.size
    }
}

/// Capacity of a volume, in bytes.
#[derive(Clone, Copy)]
pub struct DriveSpace {
    pub total: u64,
    /// Bytes free for this user.
    pub free: u64,
}

/// Total and free space of the volume at `root`, or None if the system does not report it.
#[cfg(windows)]
pub fn drive_space(root: &Path) -> Option<DriveSpace> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = root.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let (mut free, mut total, mut total_free) = (0u64, 0u64, 0u64);
    // SAFETY: the string is NUL-terminated and the out-pointers are valid for the call.
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            &mut total,
            &mut total_free,
        )
    };
    (ok != 0).then_some(DriveSpace { total, free })
}

#[cfg(not(windows))]
pub fn drive_space(_root: &Path) -> Option<DriveSpace> {
    None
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
                hidden: false,
                is_parent: false,
                ignored: false,
            })
        })
        .collect()
}

/// Whole-folder listing.
pub fn list_dir(p: &Path) -> Result<Vec<Entry>, String> {
    list_dir_with(p, &[])
}

/// Whole-folder listing that marks what `ignores` leaves out. Used by the treemap drill-down.
fn list_dir_with(p: &Path, ignores: &[Gitignore]) -> Result<Vec<Entry>, String> {
    let mut out = Vec::new();
    scan::read_dir_fast(p, &mut |raw| {
        out.push(make_entry(p, raw, ignores));
        true
    })
    .map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(out)
}

/// Whether two paths start with the same drive or share.
fn same_volume(a: &Path, b: &Path) -> bool {
    let root = |p: &Path| p.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase());
    root(a) == root(b)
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
        // Different volume: copy, then remove the original. Any other failure (a file in use,
        // no permission) is reported as it is: copying then would leave the item in both places.
        Err(e) if e.kind() != std::io::ErrorKind::CrossesDevices && same_volume(src, dst) => Err(e),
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
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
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

/// The file name for a shortcut to `url`: the page's title if there is one, otherwise the
/// site and the last part of the address, with characters Windows does not allow removed.
pub fn shortcut_file_name(title: &str, url: &str) -> String {
    let from_url = || {
        let rest = url.split_once("://").map_or(url, |(_, r)| r);
        let rest = rest.split(['?', '#']).next().unwrap_or(rest).trim_end_matches('/');
        let mut parts = rest.split('/');
        let host = parts.next().unwrap_or("").trim_start_matches("www.");
        match parts.next_back().filter(|s| !s.is_empty()) {
            Some(last) => format!("{host} - {last}"),
            None => host.to_string(),
        }
    };
    let title = title.trim().trim_end_matches(".url").trim_end_matches(".URL");
    let base = if title.is_empty() { from_url() } else { title.to_string() };
    let clean: String = base.chars().map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { ' ' } else { c }).collect();
    let clean: String = clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect();
    let clean = clean.trim_matches([' ', '.']).to_string();
    format!("{}.url", if clean.is_empty() { "Link".to_string() } else { clean })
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
    if i == 0 { format!("{n} B") } else { format!("{v:.1} {}", UNITS[i]) }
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
        "is_parent": e.is_parent,
        "hidden": e.hidden,
        "size": entry_size(e, sizes),
        "size_known": !e.is_dir || sizes.contains_key(&e.path),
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
    let mut out = Vec::with_capacity(vals.len());
    let mut r = bounds;
    let mut i = 0;
    while i < areas.len() {
        let side = r.w.min(r.h);
        let s2 = side * side;
        // How far from square the worst rectangle of a row is, from the row's sum and extremes.
        let worst = |sum: f64, max: f64, min: f64| -> f64 {
            let sum2 = sum * sum;
            (s2 * max / sum2).max(sum2 / (s2 * min))
        };
        // Grow the current row while it keeps the rectangles closer to square. The sum and the
        // extremes are carried along, so a long row costs no more per item than a short one.
        let (mut sum, mut max, mut min) = (areas[i], areas[i], areas[i]);
        let mut best = worst(sum, max, min);
        let mut j = i + 1;
        while j < areas.len() {
            let a = areas[j];
            let (sum_j, max_j, min_j) = (sum + a, max.max(a), min.min(a));
            let w = worst(sum_j, max_j, min_j);
            if w > best {
                break;
            }
            (sum, max, min, best) = (sum_j, max_j, min_j, w);
            j += 1;
        }
        let row_sum = sum;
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

/// Whether the filter text `q` (lower case) keeps `e`: it is in the item's name, or, when
/// `by_kind`, in the name of its kind: "d" keeps a folder called data and every document.
pub fn filter_keeps(e: &Entry, q: &str, by_kind: bool) -> bool {
    q.is_empty() || contains_lower(&e.name, q) || (by_kind && crate::types::holds(crate::blocks::DISTRICTS[crate::blocks::district(e.is_dir, &e.ext)], q))
}

/// How the folder's contents are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    List,
    Icons,
    Treemap,
    /// A city of blocks, each as tall as the item is big.
    Blocks,
    /// Every file under the folder, grouped by extension.
    Types,
    /// A turning 3D tree of the folder, two levels deep.
    Cone,
}

impl ViewMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "list" => Some(Self::List),
            "icons" => Some(Self::Icons),
            "treemap" => Some(Self::Treemap),
            "blocks" => Some(Self::Blocks),
            "types" => Some(Self::Types),
            "cone" => Some(Self::Cone),
            _ => None,
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Icons => "icons",
            Self::Treemap => "treemap",
            Self::Blocks => "blocks",
            Self::Types => "types",
            Self::Cone => "cone",
        }
    }
    pub fn next(&self) -> Self {
        match self {
            Self::List => Self::Icons,
            Self::Icons => Self::Treemap,
            Self::Treemap => Self::Blocks,
            Self::Blocks => Self::Cone,
            Self::Cone => Self::List,
            // Space by type is not one of the folder views: it has its own key, and F4 leaves it.
            Self::Types => Self::List,
        }
    }
}

pub struct Explorer {
    pub tabs: Vec<Tab>,
    pub active: usize,
    /// The files cut or copied, and whether they were cut.
    pub clipboard: Option<(bool, Vec<PathBuf>)>,
    /// Whether `clipboard` is Windows' own, shared with other programs. Off in tests.
    pub system_clipboard: bool,
    clipboard_seen: u32,
    /// Archives being written; each reports its file, or what went wrong.
    jobs: Vec<Receiver<Result<PathBuf, String>>>,
    /// A failure from background work, for the window to show.
    pub job_error: Option<String>,
    /// Set once a window is showing this state, so MCP can ask things of it.
    pub has_window: bool,
    /// MCP asks the window to open the right-click dial.
    pub want_dial: bool,
    /// MCP asks the window for a picture of itself in this file.
    pub want_shot: Option<PathBuf>,
    pub sizes: Sizes,
    pub vis: Visibility,
    pub view: ViewMode,
    /// Drill-down root for the treemap; `None` shows the active tab's folder.
    pub tm_root: Option<PathBuf>,
    pub tm_entries: Vec<Entry>,
    /// The by-type view's scan of the active tab's folder.
    pub types: crate::types::Types,
    /// The view Space by type was opened from, to go back to.
    before_types: ViewMode,
    /// The cone tree view's reading of the active tab's folder.
    pub cone: crate::cone::Cone,
    tm_rx: Option<Receiver<Result<Vec<Entry>, String>>>,
    /// The folder-size run in progress, if any.
    batch: Option<Arc<Batch>>,
    /// How many sizes were known, and how many folders were still being measured, when a list
    /// sorted by size was last put in order.
    sizes_seen: (usize, usize),
    /// F5 was pressed: once the folder has been read again, its folders are measured again.
    remeasure: bool,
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
            system_clipboard: false,
            clipboard_seen: 0,
            jobs: Vec::new(),
            job_error: None,
            has_window: false,
            want_dial: false,
            want_shot: None,
            sizes: Arc::new(Mutex::new(HashMap::new())),
            vis: Visibility::default(),
            view: ViewMode::List,
            tm_root: None,
            tm_entries: Vec::new(),
            types: Default::default(),
            before_types: ViewMode::List,
            cone: Default::default(),
            tm_rx: None,
            batch: None,
            sizes_seen: (0, 0),
            remeasure: false,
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

    fn load_active(&mut self) {
        self.active_mut().request_load(false);
    }

    fn refresh_active(&mut self) {
        self.cone.stale();
        self.active_mut().request_load(true);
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

    /// Treemap tiles as (index into `treemap_entries`, size), largest first. Hidden and
    /// ".." items are left out, as are zero sizes.
    pub fn treemap_items(&self) -> Vec<(usize, u64)> {
        // The filter narrows the treemap too, by name or by kind.
        let q = self.active_tab().filter.to_lowercase();
        let sizes = self.sizes.lock().unwrap();
        let mut items: Vec<(usize, u64)> = self
            .treemap_entries()
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.is_parent && self.vis.shows(e, self.active_tab().is_ignored(e)) && filter_keeps(e, &q, true))
            .filter_map(|(i, e)| {
                let s = entry_size(e, &sizes);
                (s > 0).then_some((i, s))
            })
            .collect();
        drop(sizes);
        items.sort_by_key(|&(_, size)| std::cmp::Reverse(size));
        items
    }

    /// Folders still being measured.
    pub fn analyzing(&self) -> usize {
        self.batch.as_ref().map(|b| b.roots_left()).unwrap_or(0)
    }

    /// True while anything is loading or being measured.
    pub fn is_busy(&self) -> bool {
        self.loads_busy() || self.analyzing() > 0
    }

    /// True while a folder listing (tab or drill-down) is still loading.
    pub fn loads_busy(&self) -> bool {
        self.tabs.iter().any(|t| t.loading) || self.tm_rx.is_some() || self.types.scanning || self.cone.loading || !self.jobs.is_empty()
    }

    /// Starts sizing the given folders, cancelling any run still in progress.
    /// Folders whose size is already known are skipped, unless `again` asks for them anyway;
    /// their old sizes then stay on show until the new ones arrive.
    fn measure(&mut self, paths: Vec<PathBuf>, again: bool) {
        let todo: Vec<PathBuf> = if again {
            paths
        } else {
            let known = self.sizes.lock().unwrap();
            paths.into_iter().filter(|p| !known.contains_key(p)).collect()
        };
        if let Some(old) = self.batch.take() {
            old.cancel();
        }
        if !todo.is_empty() {
            self.batch = Some(Batch::start(todo, self.sizes.clone()));
        }
    }

    /// Forgets the measured size of each path and of every folder above it, because what they
    /// hold has changed. They are measured again when next shown.
    fn invalidate(&mut self, paths: &[PathBuf]) {
        let mut sizes = self.sizes.lock().unwrap();
        if sizes.is_empty() {
            return;
        }
        for p in paths {
            for a in p.ancestors() {
                sizes.remove(a);
            }
        }
    }

    /// Child folders of the active tab, for sizing.
    fn child_dirs(&self) -> Vec<PathBuf> {
        self.active_tab()
            .entries
            .iter()
            .filter(|e| e.is_dir && !e.is_parent)
            .map(|e| e.path.clone())
            .collect()
    }

    /// Applies finished background work. Call before reading state.
    pub fn poll(&mut self) {
        self.sync_clipboard();
        self.poll_jobs();
        let mut auto_measure = None;
        let mut rebuild = Vec::new();
        for (i, t) in self.tabs.iter_mut().enumerate() {
            let (changed, finished) = t.poll();
            if changed {
                rebuild.push(i);
            }
            if finished && i == self.active {
                auto_measure = Some(());
            }
        }
        // In the views that show kinds, the filter matches kinds as well as names.
        let by_kind = matches!(self.view, ViewMode::Blocks | ViewMode::Treemap);
        let active = self.active;
        if self.tabs[active].by_kind != by_kind {
            self.tabs[active].by_kind = by_kind;
            if !rebuild.contains(&active) {
                rebuild.push(active);
            }
        }
        if !rebuild.is_empty() {
            let sizes = self.sizes.lock().unwrap();
            for i in rebuild {
                let t = &mut self.tabs[i];
                t.rebuild_view(&sizes, self.vis);
                // Wait until the wanted entry has streamed in; the listing may still be arriving.
                if let Some(p) = t.pending_select.clone()
                    && let Some(pos) = t.view.iter().position(|&ei| t.entries[ei].path == p)
                {
                    t.focus = Some(pos);
                    t.anchor = Some(pos);
                    t.selected = BTreeSet::from([p]);
                    t.pending_select = None;
                }
                // What is selected must still be there. A handful is looked up directly; for
                // more, one set of the folder's paths answers them all.
                if t.selected.len() <= 4 {
                    let entries = &t.entries;
                    t.selected.retain(|p| entries.iter().any(|e| &e.path == p));
                } else {
                    let present: HashSet<&PathBuf> = t.entries.iter().map(|e| &e.path).collect();
                    t.selected.retain(|p| present.contains(p));
                }
            }
        }
        if auto_measure.is_some() {
            // Size the folders of the folder just shown, so sizes fill in on their own. After
            // F5 they are all measured again. A treemap drilled into a folder below keeps the
            // run it started.
            let again = std::mem::take(&mut self.remeasure);
            if self.tm_root.is_none() {
                let children = self.child_dirs();
                self.measure(children, again);
            }
        }
        self.cone.poll();
        if self.view == ViewMode::Cone && (self.cone.root != *self.active_tab().cur() || self.cone.hidden != self.vis.hidden) {
            let root = self.active_tab().cur().clone();
            self.cone.start(root, self.vis.hidden);
        }
        // The by-type view follows the active tab's folder, and its filter.
        self.types.poll();
        if self.view == ViewMode::Types {
            let filter = self.active_tab().filter.clone();
            self.types.set_filter(&filter);
        }
        if self.view == ViewMode::Types && self.types.root != *self.active_tab().cur() {
            let root = self.active_tab().cur().clone();
            self.types.start(root, false);
        }
        match self.tm_rx.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(Ok(entries))) => {
                self.tm_entries = entries;
                self.tm_rx = None;
                let children: Vec<PathBuf> = self.tm_entries.iter().filter(|e| e.is_dir).map(|e| e.path.clone()).collect();
                self.measure(children, false);
            }
            Some(Ok(Err(e))) => {
                // Drill target unreadable: fall back to the tab's folder and report it.
                self.tm_root = None;
                self.tm_rx = None;
                self.active_mut().error = Some(e);
            }
            Some(Err(TryRecvError::Disconnected)) => self.tm_rx = None,
            _ => {}
        }
        if self.active_tab().sort == SortKey::Size {
            // Only size-sorted lists need re-sorting as sizes arrive, and only when some have:
            // the last of a run land after the run is over, and must still be sorted in.
            let left = self.analyzing();
            let sizes = self.sizes.lock().unwrap();
            let now = (sizes.len(), left);
            if now != self.sizes_seen {
                self.sizes_seen = now;
                let (vis, active) = (self.vis, self.active);
                self.tabs[active].rebuild_view(&sizes, vis);
            }
        }
    }

    /// Rebuilds every tab's view (after visibility changes).
    fn rebuild_all(&mut self) {
        let sizes = self.sizes.lock().unwrap();
        let vis = self.vis;
        for t in &mut self.tabs {
            t.rebuild_view(&sizes, vis);
        }
    }

    /// Paths the file commands act on: the selection, else the focused row.
    /// The ".." row is never a target.
    pub fn targets(&self) -> Vec<PathBuf> {
        let t = self.active_tab();
        let real = |ei: usize| !t.entries[ei].is_parent;
        if !t.selected.is_empty() {
            if t.selected.len() <= 8 {
                return t.selected.iter().filter(|p| t.entries.iter().any(|e| &e.path == *p && !e.is_parent)).cloned().collect();
            }
            // A big selection: one set of the folder's paths, not a search of the folder for each.
            let present: HashSet<&PathBuf> = t.entries.iter().filter(|e| !e.is_parent).map(|e| &e.path).collect();
            return t.selected.iter().filter(|p| present.contains(p)).cloned().collect();
        }
        t.focus
            .and_then(|vi| t.view.get(vi))
            .filter(|&&ei| real(ei))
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
                let left = self.active_tab().cur().clone();
                let Some(from) = left.clone() else { return Ok(()) };
                let target = match from.parent() {
                    Some(par) if !par.as_os_str().is_empty() => Some(par.to_path_buf()),
                    // Drive root: up means the drive list.
                    _ => None,
                };
                self.apply(Action::Navigate(target))?;
                // The folder we came from is selected once the parent has loaded.
                self.active_mut().pending_select = Some(from);
                return Ok(());
            }
            Action::Refresh => {
                // The sizes above this folder may be out of date; its own folders are measured
                // again once it has been read.
                let here: Vec<PathBuf> = self.active_tab().cur().iter().cloned().collect();
                self.invalidate(&here);
                self.remeasure = true;
                self.refresh_active();
            }
            Action::NewTab => {
                let loc = self.active_tab().cur().clone();
                self.tabs.push(Tab::new(loc));
                self.active = self.tabs.len() - 1;
                self.reset_treemap();
                self.load_active();
            }
            Action::CloseTab(i) => {
                if i >= self.tabs.len() {
                    return Err(format!("no tab at index {i}"));
                }
                // The last tab stays open.
                if self.tabs.len() == 1 {
                    return Ok(());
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
                if t.selected.is_empty() {
                    let p = t.entries[ei].path.clone();
                    t.selected.insert(p);
                }
                t.focus = Some(index);
            }
            Action::Select { paths, toggle } => {
                let t = self.active_mut();
                let missing = if paths.len() <= 4 {
                    paths.iter().find(|p| !t.entries.iter().any(|e| &e.path == *p))
                } else {
                    let known: HashSet<&PathBuf> = t.entries.iter().map(|e| &e.path).collect();
                    paths.iter().find(|p| !known.contains(*p))
                };
                if let Some(missing) = missing {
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
                let all: BTreeSet<PathBuf> = t
                    .view
                    .iter()
                    .filter(|&&i| !t.entries[i].is_parent)
                    .map(|&i| t.entries[i].path.clone())
                    .collect();
                t.selected = all;
            }
            Action::Sort(k) => {
                let t = self.active_mut();
                if t.sort == k {
                    t.ascending = !t.ascending;
                } else {
                    t.sort = k;
                    // Sizes and dates start with the largest and newest, which is what people look for.
                    t.ascending = !matches!(k, SortKey::Size | SortKey::Modified);
                }
                self.rebuild_active();
            }
            Action::SetSort { key, ascending } => {
                let t = self.active_mut();
                t.sort = key;
                t.ascending = ascending;
                self.rebuild_active();
            }
            Action::SetFilter(text) => {
                let t = self.active_mut();
                t.filter = text;
                // A new filter always starts on the first entry.
                t.focus = None;
                t.selected.clear();
                self.rebuild_active();
                self.select_first_real();
            }
            Action::SetVisibility(vis) => {
                self.vis = vis;
                self.rebuild_all();
            }
            Action::SetView(mode) => self.set_view(mode),
            Action::CycleView => self.set_view(self.view.next()),
            Action::ToggleTypes => {
                if self.view == ViewMode::Types {
                    self.set_view(self.before_types);
                } else {
                    self.before_types = self.view;
                    self.set_view(ViewMode::Types);
                }
            }
            Action::Analyze => {
                if self.active_tab().cur().is_none() {
                    return Err("open a folder first".into());
                }
                let children = self.child_dirs();
                self.measure(children, false);
            }
            Action::DrillDown(p) => {
                self.tm_root = Some(p.clone());
                self.tm_entries.clear();
                let (tx, rx) = mpsc::channel();
                self.tm_rx = Some(rx);
                let ignores = self.active_tab().ignores.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(list_dir_with(&p, &ignores));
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
            Action::TmReset => {
                self.reset_treemap();
                // Drilling in stopped the measuring of this folder; pick up what it left.
                let children = self.child_dirs();
                self.measure(children, false);
            }
            Action::TypesPick(ext) => {
                let ext = ext.map(|e| e.trim_start_matches('.').to_lowercase());
                if let Some(e) = &ext
                    && !self.types.groups.iter().any(|g| &g.ext == e)
                {
                    return Err(format!("no files with extension '{e}' were found"));
                }
                self.types.pick = ext;
            }
            Action::TypesRescan => {
                // Scans the whole drive again, not only this folder.
                let root = self.active_tab().cur().clone();
                self.types.start(root, true);
            }
            Action::Cut(paths) => return self.set_clipboard(true, paths),
            Action::Copy(paths) => return self.set_clipboard(false, paths),
            Action::Paste => return self.paste(),
            Action::Transfer { paths, dest, mv } => return self.transfer(paths, dest, mv),
            Action::NewShortcut { dir, name, url } => {
                let p = unique_dest(&dir, OsStr::new(&shortcut_file_name(&name, &url)));
                fs::write(&p, format!("[InternetShortcut]\r\nURL={url}\r\n")).map_err(|e| e.to_string())?;
                self.invalidate(std::slice::from_ref(&p));
                self.active_mut().pending_select = Some(p);
                self.refresh_active();
            }
            Action::Delete(paths) => return self.delete(paths),
            Action::CreateShortcut(paths) => return self.create_shortcuts(paths),
            Action::Compress(paths) => return self.compress(paths),
            Action::NewFolder(name) => {
                let dir = self.current_dir()?;
                if !valid_name(&name) {
                    return Err(format!("invalid name {name:?}"));
                }
                let p = dir.join(name.trim());
                fs::create_dir(&p).map_err(|e| e.to_string())?;
                self.active_mut().pending_select = Some(p);
                self.refresh_active();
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
                self.refresh_active();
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
                // A renamed folder keeps its size under its new name.
                let mut sizes = self.sizes.lock().unwrap();
                if let Some(size) = sizes.remove(&path) {
                    sizes.insert(new.clone(), size);
                }
                drop(sizes);
                self.active_mut().pending_select = Some(new);
                self.refresh_active();
            }
        }
        Ok(())
    }

    fn set_view(&mut self, mode: ViewMode) {
        self.view = mode;
        if matches!(mode, ViewMode::Treemap | ViewMode::Blocks) {
            let children = self.child_dirs();
            self.measure(children, false);
        }
    }

    /// After a filter change the first real entry (not "..") is selected, if there is one.
    fn select_first_real(&mut self) {
        let t = self.active_mut();
        if let Some(vi) = t.view.iter().position(|&ei| !t.entries[ei].is_parent) {
            let p = t.entries[t.view[vi]].path.clone();
            t.focus = Some(vi);
            t.anchor = Some(vi);
            t.selected = BTreeSet::from([p]);
        }
    }

    fn rebuild_active(&mut self) {
        let sizes = self.sizes.lock().unwrap();
        let vis = self.vis;
        self.tabs[self.active].rebuild_view(&sizes, vis);
    }

    fn set_clipboard(&mut self, is_cut: bool, paths: Vec<PathBuf>) -> Result<(), String> {
        if paths.is_empty() {
            return Err("nothing selected".into());
        }
        #[cfg(windows)]
        if self.system_clipboard {
            crate::winshell::write_files(&paths, is_cut)?;
            self.clipboard_seen = crate::winshell::clipboard_sequence();
        }
        self.clipboard = Some((is_cut, paths));
        Ok(())
    }

    /// Takes up what another program has since put on the clipboard.
    pub fn sync_clipboard(&mut self) {
        #[cfg(windows)]
        if self.system_clipboard {
            let now = crate::winshell::clipboard_sequence();
            if now != self.clipboard_seen {
                self.clipboard_seen = now;
                self.clipboard = crate::winshell::read_files();
            }
        }
    }

    fn create_shortcuts(&mut self, paths: Vec<PathBuf>) -> Result<(), String> {
        if paths.is_empty() {
            return Err("nothing selected".into());
        }
        let mut errors = Vec::new();
        for src in &paths {
            let (Some(dir), Some(name)) = (src.parent(), src.file_name()) else { continue };
            let mut file = name.to_os_string();
            file.push(" - Shortcut.lnk");
            let link = unique_dest(dir, &file);
            #[cfg(windows)]
            match crate::winshell::create_shortcut(src, &link) {
                Ok(()) => self.active_mut().pending_select = Some(link),
                Err(e) => errors.push(format!("{}: {e}", name.to_string_lossy())),
            }
        }
        self.invalidate(&paths);
        self.refresh_active();
        join_errors(errors)
    }

    /// Writes the archive on a thread of its own.
    fn compress(&mut self, paths: Vec<PathBuf>) -> Result<(), String> {
        let first = paths.first().ok_or("nothing selected")?;
        let dir = first.parent().ok_or("a drive cannot be compressed")?.to_path_buf();
        let mut name = first.file_stem().ok_or("a drive cannot be compressed")?.to_os_string();
        name.push(".zip");
        let out = unique_dest(&dir, &name);
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        std::thread::spawn(move || {
            let _ = tx.send(write_zip(&paths, &out).map(|()| out));
        });
        Ok(())
    }

    fn poll_jobs(&mut self) {
        let mut done = Vec::new();
        self.jobs.retain(|rx| match rx.try_recv() {
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => false,
            Ok(r) => {
                done.push(r);
                false
            }
        });
        for r in done {
            match r {
                Ok(file) => {
                    self.invalidate(std::slice::from_ref(&file));
                    if self.current_dir().ok().as_deref() == file.parent() {
                        self.active_mut().pending_select = Some(file);
                    }
                    self.refresh_active();
                }
                Err(e) => self.job_error = Some(e),
            }
        }
    }

    fn paste(&mut self) -> Result<(), String> {
        self.sync_clipboard();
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
            // What was cut has moved, so it is no longer there to paste.
            #[cfg(windows)]
            if self.system_clipboard {
                crate::winshell::clear_clipboard();
            }
            self.invalidate(&paths);
        }
        self.invalidate(std::slice::from_ref(&dest));
        self.refresh_active();
        join_errors(errors)
    }

    /// Moves or copies `paths` into `dest`. Items already there, and a folder dropped into
    /// itself, are left alone. A name that is taken gets " - Copy" added, as paste does.
    fn transfer(&mut self, paths: Vec<PathBuf>, dest: PathBuf, mv: bool) -> Result<(), String> {
        if !dest.is_dir() {
            return Err(format!("{} is not a folder", dest.display()));
        }
        let mut errors = Vec::new();
        let mut first = None;
        for src in &paths {
            let Some(name) = src.file_name() else { continue };
            if mv && src.parent() == Some(dest.as_path()) {
                continue;
            }
            if src.is_dir() && dest.starts_with(src) {
                errors.push(format!("{}: cannot place a folder inside itself", name.to_string_lossy()));
                continue;
            }
            let dst = unique_dest(&dest, name);
            match if mv { move_path(src, &dst) } else { copy_recursive(src, &dst) } {
                Ok(()) => first = first.or(Some(dst)),
                Err(e) => errors.push(format!("{}: {e}", name.to_string_lossy())),
            }
        }
        if self.current_dir().ok().as_deref() == Some(dest.as_path()) && first.is_some() {
            self.active_mut().pending_select = first;
        }
        if mv {
            self.invalidate(&paths);
        }
        self.invalidate(std::slice::from_ref(&dest));
        self.refresh_active();
        join_errors(errors)
    }

    fn delete(&mut self, paths: Vec<PathBuf>) -> Result<(), String> {
        if paths.is_empty() {
            return Err("nothing to delete".into());
        }
        let mut errors = Vec::new();
        // Several items go to the Recycle Bin as one operation, which is far quicker than one
        // each. If that fails, each is tried alone, so the error names the item at fault.
        let many = paths.len() > 1;
        let there: Vec<bool> = if many { paths.iter().map(|p| fs::symlink_metadata(p).is_ok()).collect() } else { Vec::new() };
        if !(many && trash::delete_all(&paths).is_ok()) {
            for (k, p) in paths.iter().enumerate() {
                // What the failed attempt did manage to remove needs no second try.
                if many && there[k] && fs::symlink_metadata(p).is_err() {
                    continue;
                }
                if let Err(e) = trash::delete(p) {
                    errors.push(format!("{}: {e}", p.display()));
                }
            }
        }
        self.active_mut().selected.clear();
        self.invalidate(&paths);
        self.types.forget(&paths);
        self.refresh_active();
        join_errors(errors)
    }

    /// State snapshot for the UI tests and the MCP server.
    pub fn state_json(&self) -> Value {
        let sizes = self.sizes.lock().unwrap();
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
        let clipboard = self.clipboard.as_ref().map(|(cut, paths)| {
            json!({
                "mode": if *cut { "cut" } else { "copy" },
                "paths": paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
            })
        });
        drop(sizes);
        json!({
            "active_tab": self.active,
            "tabs": tabs,
            "path": loc_str(t.cur()),
            "items": items,
            "items_total": t.view.len(),
            "items_truncated": t.view.len() > STATE_ITEM_CAP,
            "selected": selected,
            "focus": t.focus,
            "show_hidden": self.vis.hidden,
            "view": self.view.as_str(),
            "treemap_root": self.tm_root.as_ref().map(|p| p.display().to_string()),
            "clipboard": clipboard,
            "analyzing": self.analyzing(),
            "busy": self.is_busy(),
        })
    }
}

/// Zips `paths` into the new file `out`, each under its own name.
fn write_zip(paths: &[PathBuf], out: &Path) -> Result<(), String> {
    let file = fs::File::create_new(out).map_err(|e| format!("could not compress: {e}"))?;
    let mut zip = zip::ZipWriter::new(file);
    let mut result = Ok(());
    for p in paths {
        let Some(name) = p.file_name() else { continue };
        result = add_to_zip(&mut zip, p, &name.to_string_lossy());
        if result.is_err() {
            break;
        }
    }
    let result = result.and_then(|()| zip.finish().map(|_| ()).map_err(|e| e.to_string()));
    result.map_err(|e| {
        // A half-written archive is no use.
        let _ = fs::remove_file(out);
        format!("could not compress: {e}")
    })
}

/// Adds a file, or a folder and all in it, as `name`.
fn add_to_zip(zip: &mut zip::ZipWriter<fs::File>, path: &Path, name: &str) -> Result<(), String> {
    use chrono::{Datelike, Timelike};
    let at = |e: std::io::Error| format!("{}: {e}", path.display());
    let meta = fs::symlink_metadata(path).map_err(at)?;
    let mut options = zip::write::SimpleFileOptions::default().large_file(meta.len() >= u32::MAX as u64);
    if let Ok(t) = meta.modified() {
        let t: chrono::DateTime<chrono::Local> = t.into();
        let stamp = zip::DateTime::from_date_and_time(t.year() as u16, t.month() as u8, t.day() as u8, t.hour() as u8, t.minute() as u8, t.second() as u8);
        if let Ok(stamp) = stamp {
            options = options.last_modified_time(stamp);
        }
    }
    // A link to a folder is not followed: it may lead back up to itself.
    if meta.file_type().is_symlink() && path.is_dir() {
        return Ok(());
    }
    if meta.is_dir() {
        zip.add_directory(name, options).map_err(|e| e.to_string())?;
        for child in fs::read_dir(path).map_err(at)? {
            let child = child.map_err(at)?;
            add_to_zip(zip, &child.path(), &format!("{name}/{}", child.file_name().to_string_lossy()))?;
        }
    } else {
        let mut from = fs::File::open(path).map_err(at)?;
        zip.start_file(name, options).map_err(|e| e.to_string())?;
        std::io::copy(&mut from, zip).map_err(at)?;
    }
    Ok(())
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

    #[cfg(windows)]
    #[test]
    fn compress_and_shortcut() {
        let root = std::env::temp_dir().join(format!("dirtle-zip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("sub dir")).unwrap();
        for name in ["-dash.txt", "@at.txt", "caf\u{e9} \u{65e5}\u{672c}.txt"] {
            fs::write(root.join(name), name).unwrap();
        }
        fs::write(root.join("sub dir").join("in.txt"), "in").unwrap();
        let paths: Vec<PathBuf> = ["-dash.txt", "@at.txt", "caf\u{e9} \u{65e5}\u{672c}.txt", "sub dir"].iter().map(|n| root.join(n)).collect();
        let out = root.join("all.zip");
        write_zip(&paths, &out).unwrap();

        let back = root.join("back");
        zip::ZipArchive::new(fs::File::open(&out).unwrap()).unwrap().extract(&back).unwrap();
        for p in &paths {
            assert!(back.join(p.file_name().unwrap()).exists(), "{} is missing", p.display());
        }

        let link = root.join("x.lnk");
        crate::winshell::create_shortcut(&paths[0], &link).unwrap();
        assert!(link.exists());
        let _ = fs::remove_dir_all(&root);
    }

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

    #[test]
    fn visibility_hides_dotfiles_and_hidden_attr() {
        let mk = |name: &str, hidden: bool| Entry {
            name: name.into(),
            path: PathBuf::from(name),
            is_dir: true,
            size: 0,
            modified: None,
            ext: String::new(),
            hidden,
            is_parent: false,
            ignored: false,
        };
        let off = Visibility::default();
        assert!(!off.shows(&mk(".git", false), false));
        assert!(!off.shows(&mk("sys", true), false));
        assert!(Visibility { hidden: true }.shows(&mk(".git", false), false));
        assert!(Visibility { hidden: true }.shows(&mk("sys", true), false));
    }

    /// Drains background listings the way the UI does each frame.
    fn settle(ex: &mut Explorer) {
        for _ in 0..1000 {
            ex.poll();
            if !ex.loads_busy() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// True when the focused and only selected row is the ".." row at index 0.
    fn parent_row_selected(ex: &Explorer) -> bool {
        let t = ex.active_tab();
        t.focus == Some(0)
            && t.view.first().is_some_and(|&ei| t.entries[ei].is_parent)
            && t.selected.len() == 1
            && t.selected.contains(&t.entries[t.view[0]].path)
    }

    #[test]
    fn navigation_and_filter_select_parent_row() {
        let base = std::env::temp_dir().join(format!("fm-test-{}", std::process::id()));
        let child = base.join("child");
        std::fs::create_dir_all(child.join("sub")).unwrap();
        std::fs::write(base.join("file.txt"), b"x").unwrap();
        let mut ex = Explorer::new();
        ex.apply(Action::Navigate(Some(base.clone()))).unwrap();
        settle(&mut ex);
        assert!(parent_row_selected(&ex), "after navigating into a folder");
        ex.apply(Action::SetFilter("f".into())).unwrap();
        settle(&mut ex);
        // A filter change selects the first real entry, not "..".
        let t = ex.active_tab();
        let first_real = t.view.iter().position(|&ei| !t.entries[ei].is_parent);
        assert_eq!(t.focus, first_real, "after a filter change");
        assert_eq!(t.selected.len(), 1);
        ex.apply(Action::Navigate(Some(child.clone()))).unwrap();
        settle(&mut ex);
        assert!(parent_row_selected(&ex), "after navigating into a subfolder");
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod drop_tests {
    use super::*;

    #[test]
    fn shortcut_names_come_from_the_title_or_the_address() {
        assert_eq!(shortcut_file_name("", "https://www.example.com/docs/page?x=1"), "example.com - page.url");
        assert_eq!(shortcut_file_name("", "https://example.com/"), "example.com.url");
        assert_eq!(shortcut_file_name("A: Title / Here.url", "https://example.com/"), "A Title Here.url");
        assert_eq!(shortcut_file_name("  ", "notaurl"), "notaurl.url");
    }

    #[test]
    fn transfer_moves_copies_and_never_overwrites() {
        let root = std::env::temp_dir().join(format!("dirtle-transfer-{}", std::process::id()));
        let (a, b) = (root.join("a"), root.join("b"));
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        fs::write(a.join("one.txt"), "one").unwrap();
        fs::write(a.join("two.txt"), "two").unwrap();
        let mut ex = Explorer::new();
        ex.apply(Action::Transfer { paths: vec![a.join("one.txt")], dest: b.clone(), mv: true }).unwrap();
        assert!(!a.join("one.txt").exists() && b.join("one.txt").exists());
        ex.apply(Action::Transfer { paths: vec![a.join("two.txt")], dest: b.clone(), mv: false }).unwrap();
        ex.apply(Action::Transfer { paths: vec![a.join("two.txt")], dest: b.clone(), mv: false }).unwrap();
        assert!(a.join("two.txt").exists() && b.join("two.txt").exists() && b.join("two - Copy.txt").exists());
        // A folder cannot go inside itself.
        assert!(ex.apply(Action::Transfer { paths: vec![root.clone()], dest: b.clone(), mv: true }).is_err());
        fs::remove_dir_all(&root).unwrap();
    }
}

#[cfg(test)]
mod filter_tests {
    use super::*;

    fn entry(name: &str, is_dir: bool) -> Entry {
        Entry { name: name.into(), path: PathBuf::from(name), is_dir, size: 1, modified: None, ext: crate::types::ext_of(name), hidden: false, is_parent: false, ignored: false }
    }

    #[test]
    fn the_filter_matches_names_and_in_kind_views_kinds() {
        let (data, report, song) = (entry("data", true), entry("report.pdf", false), entry("song.mp3", false));
        // By name only: "d" finds the data folder and report.pdf (the d in pdf), not the song.
        assert!(filter_keeps(&data, "d", false) && filter_keeps(&report, "d", false) && !filter_keeps(&song, "d", false));
        // "doc" is in no name, but it is in "Documents".
        assert!(!filter_keeps(&report, "doc", false));
        assert!(filter_keeps(&report, "doc", true));
        // Kinds: "med" keeps media, "fold" keeps folders.
        assert!(filter_keeps(&song, "med", true) && !filter_keeps(&report, "med", true));
        assert!(filter_keeps(&data, "fold", true) && !filter_keeps(&song, "fold", true));
        assert!(filter_keeps(&song, "", false));
    }
}

#[cfg(test)]
mod view_tests {
    use super::*;

    #[test]
    fn f4_steps_through_the_folder_views_and_by_type_stands_apart() {
        let mut seen = vec![ViewMode::List];
        while seen.len() < 6 {
            seen.push(seen.last().unwrap().next());
        }
        assert_eq!(seen, [ViewMode::List, ViewMode::Icons, ViewMode::Treemap, ViewMode::Blocks, ViewMode::Cone, ViewMode::List]);
        assert_eq!(ViewMode::Types.next(), ViewMode::List);

        let mut ex = Explorer::new();
        ex.apply(Action::SetView(ViewMode::Blocks)).unwrap();
        ex.apply(Action::ToggleTypes).unwrap();
        assert_eq!(ex.view, ViewMode::Types);
        ex.apply(Action::ToggleTypes).unwrap();
        assert_eq!(ex.view, ViewMode::Blocks, "it goes back where it came from");
    }
}

/// Uses the real clipboard, so it is run by hand: `cargo test -- --ignored real_clipboard`.
#[cfg(all(test, windows))]
mod clipboard_tests {
    #[test]
    #[ignore]
    fn real_clipboard_round_trip() {
        let paths = vec![std::path::PathBuf::from(r"C:\Windows\win.ini"), std::path::PathBuf::from("C:\\caf\u{e9} \u{65e5}")];
        for cut in [true, false] {
            crate::winshell::write_files(&paths, cut).unwrap();
            assert_eq!(crate::winshell::read_files(), Some((cut, paths.clone())));
        }
        crate::winshell::write_files(&paths[..1], false).unwrap();
    }
}
