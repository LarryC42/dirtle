//! Drag and drop with other programs, through Windows' OLE.
//!
//! [`register`] makes the window a drop target that takes files and links and reports where the
//! pointer is while something is dragged over it. [`drag_out`] starts a drag of files that any
//! program can take: Explorer, the desktop, an e-mail.

use eframe::egui;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{HGLOBAL, HWND, POINT, POINTL, S_OK};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl, OleInitialize,
    RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{BHID_DataObject, DragQueryFileW, HDROP, ILCreateFromPathW, ILFree, SHCreateShellItemArrayFromIDLists, SHDoDragDrop};
use windows::core::{HSTRING, Ref, implement, w};

const CF_UNICODETEXT: u16 = 13;
const CF_HDROP: u16 = 15;
const MK_RBUTTON: u32 = 0x02;
const MK_SHIFT: u32 = 0x04;
const MK_CONTROL: u32 = 0x08;

/// What is being dragged over the window, or was dropped on it.
#[derive(Clone, Debug, PartialEq)]
pub enum Payload {
    Files(Vec<PathBuf>),
    /// A link: its address, and the page's title when the source gives one.
    Url { url: String, title: String },
}

/// How a drop should be carried out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Move,
    Copy,
    /// Dragged with the right button: ask.
    Ask,
}

/// A drag from another program that is over the window now.
#[derive(Clone, Debug)]
pub struct Hover {
    /// Where the pointer is, in the window's client pixels.
    pub px: (i32, i32),
    pub payload: Payload,
    pub mode: Mode,
}

#[derive(Clone, Debug)]
pub struct Dropped {
    pub px: (i32, i32),
    pub payload: Payload,
    pub mode: Mode,
}

#[derive(Default)]
struct Shared {
    hover: Option<Hover>,
    drops: Vec<Dropped>,
    /// The folder under the pointer, as the window last drew it. Decides move or copy.
    target_dir: Option<PathBuf>,
}

/// The window's end of drag and drop.
#[derive(Clone)]
pub struct Hub {
    shared: Arc<Mutex<Shared>>,
    hwnd: isize,
}

impl Hub {
    pub fn hover(&self) -> Option<Hover> {
        self.shared.lock().unwrap().hover.clone()
    }

    pub fn take_drops(&self) -> Vec<Dropped> {
        std::mem::take(&mut self.shared.lock().unwrap().drops)
    }

    /// Tells the drop target which folder is under the pointer.
    pub fn set_target_dir(&self, dir: Option<PathBuf>) {
        self.shared.lock().unwrap().target_dir = dir;
    }

    /// Drags `paths` out of the window until the user drops them or presses Esc. This does not
    /// return until then. The program they are dropped on does the copying or moving.
    pub fn drag_out(&self, paths: &[PathBuf]) -> Result<(), String> {
        unsafe {
            let pidls: Vec<*mut ITEMIDLIST> = paths.iter().map(|p| ILCreateFromPathW(&HSTRING::from(p.as_os_str()))).filter(|p| !p.is_null()).collect();
            if pidls.is_empty() {
                return Err("nothing to drag".into());
            }
            let consts: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| *p as *const ITEMIDLIST).collect();
            let result = SHCreateShellItemArrayFromIDLists(&consts)
                .and_then(|items| items.BindToHandler::<_, IDataObject>(None, &BHID_DataObject))
                .and_then(|data| SHDoDragDrop(Some(HWND(self.hwnd as _)), &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK));
            for p in pidls {
                ILFree(Some(p));
            }
            result.map(|_| ()).map_err(|e| e.message())
        }
    }
}

/// Makes the window `hwnd` a drop target. `ctx` is asked to repaint as a drag moves.
pub fn register(hwnd: isize, ctx: egui::Context) -> Result<Hub, String> {
    let shared = Arc::new(Mutex::new(Shared::default()));
    let target: IDropTarget = Target { hwnd, ctx, shared: shared.clone(), payload: RefCell::new(None), right: Cell::new(false) }.into();
    unsafe {
        // The window toolkit has already set up OLE and its own target, which takes only files
        // and does not say where the pointer is. This one replaces it.
        let _ = OleInitialize(None);
        let _ = RevokeDragDrop(HWND(hwnd as _));
        RegisterDragDrop(HWND(hwnd as _), &target).map_err(|e| e.message())?;
    }
    Ok(Hub { shared, hwnd })
}

#[implement(IDropTarget)]
struct Target {
    hwnd: isize,
    ctx: egui::Context,
    shared: Arc<Mutex<Shared>>,
    /// What the current drag carries, read once as it enters.
    payload: RefCell<Option<Payload>>,
    /// Whether the drag is with the right button. The button is up again by the time of the drop.
    right: Cell<bool>,
}

impl Target {
    fn client(&self, pt: &POINTL) -> (i32, i32) {
        let mut p = POINT { x: pt.x, y: pt.y };
        unsafe {
            let _ = ScreenToClient(HWND(self.hwnd as _), &mut p);
        }
        (p.x, p.y)
    }

    /// The mode for the keys held, and the effect to show the source for it.
    fn decide(&self, keys: MODIFIERKEYS_FLAGS, allowed: DROPEFFECT) -> (Mode, DROPEFFECT) {
        let payload = self.payload.borrow();
        let Some(payload) = payload.as_ref() else {
            return (Mode::Copy, DROPEFFECT_NONE);
        };
        let can = |e: DROPEFFECT| allowed.0 & e.0 != 0;
        if let Payload::Url { .. } = payload {
            let effect = if can(DROPEFFECT_LINK) { DROPEFFECT_LINK } else { DROPEFFECT_COPY };
            return (Mode::Copy, effect);
        }
        if keys.0 & MK_RBUTTON != 0 {
            self.right.set(true);
        }
        let wants_move = if keys.0 & MK_CONTROL != 0 {
            false
        } else if keys.0 & MK_SHIFT != 0 {
            true
        } else {
            // As Explorer does: move within a drive, copy to another.
            let target = self.shared.lock().unwrap().target_dir.clone();
            match (payload, target) {
                (Payload::Files(files), Some(dir)) => files.first().is_some_and(|f| same_drive(f, &dir)),
                _ => false,
            }
        };
        let mv = wants_move && can(DROPEFFECT_MOVE);
        let mode = if self.right.get() { Mode::Ask } else if mv { Mode::Move } else { Mode::Copy };
        (mode, if mv { DROPEFFECT_MOVE } else { DROPEFFECT_COPY })
    }

    fn over(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) {
        let allowed = unsafe { *effect };
        let (mode, shown) = self.decide(keys, allowed);
        unsafe { *effect = shown };
        if let Some(payload) = self.payload.borrow().clone() {
            self.shared.lock().unwrap().hover = Some(Hover { px: self.client(pt), payload, mode });
        }
        self.ctx.request_repaint();
    }
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        *self.payload.borrow_mut() = data.as_ref().and_then(read_payload);
        self.right.set(false);
        self.over(keys, pt, effect);
        Ok(())
    }

    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        self.over(keys, pt, effect);
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        *self.payload.borrow_mut() = None;
        self.shared.lock().unwrap().hover = None;
        self.ctx.request_repaint();
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let allowed = unsafe { *effect };
        let (mode, _) = self.decide(keys, allowed);
        let payload = data.as_ref().and_then(read_payload).or_else(|| self.payload.borrow().clone());
        *self.payload.borrow_mut() = None;
        // Dirtle moves the files itself, so the source is never told to delete anything.
        unsafe {
            *effect = match (&payload, mode) {
                (None, _) => DROPEFFECT_NONE,
                (Some(Payload::Url { .. }), _) => DROPEFFECT_LINK,
                (_, Mode::Copy) => DROPEFFECT_COPY,
                _ => DROPEFFECT_NONE,
            };
        }
        let mut shared = self.shared.lock().unwrap();
        shared.hover = None;
        if let Some(payload) = payload {
            shared.drops.push(Dropped { px: self.client(pt), payload, mode });
        }
        self.ctx.request_repaint();
        Ok(())
    }
}

/// Whether two paths are on the same drive (or share).
pub fn same_drive(a: &std::path::Path, b: &std::path::Path) -> bool {
    let root = |p: &std::path::Path| p.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase());
    root(a) == root(b)
}

fn format(cf: u16) -> FORMATETC {
    FORMATETC { cfFormat: cf, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

/// Reads one format of the dragged data as a block of memory and hands it to `read`.
fn with_global<T>(data: &IDataObject, cf: u16, read: impl FnOnce(HGLOBAL, &[u8]) -> Option<T>) -> Option<T> {
    unsafe {
        let fmt = format(cf);
        if data.QueryGetData(&fmt) != S_OK {
            return None;
        }
        let mut medium = data.GetData(&fmt).ok()?;
        let global = medium.u.hGlobal;
        let ptr = GlobalLock(global) as *const u8;
        let out = if ptr.is_null() { None } else { read(global, std::slice::from_raw_parts(ptr, GlobalSize(global))) };
        let _ = GlobalUnlock(global);
        ReleaseStgMedium(&mut medium);
        out
    }
}

/// The UTF-16 text at the start of `bytes`, up to its terminator.
fn wide_text(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&u| u != 0).collect();
    String::from_utf16_lossy(&units)
}

fn read_payload(data: &IDataObject) -> Option<Payload> {
    // Files first: a file dragged from Explorer is a file even if it also has a name as text.
    let files = with_global(data, CF_HDROP, |global, _| unsafe {
        let drop = HDROP(global.0);
        let count = DragQueryFileW(drop, u32::MAX, None);
        let mut out = Vec::new();
        for i in 0..count {
            let len = DragQueryFileW(drop, i, None) as usize;
            let mut buf = vec![0u16; len + 1];
            DragQueryFileW(drop, i, Some(&mut buf));
            out.push(PathBuf::from(String::from_utf16_lossy(&buf[..len])));
        }
        Some(out)
    });
    if let Some(files) = files.filter(|f| !f.is_empty()) {
        return Some(Payload::Files(files));
    }
    let (url_format, names_format) = unsafe { (RegisterClipboardFormatW(w!("UniformResourceLocatorW")) as u16, RegisterClipboardFormatW(w!("FileGroupDescriptorW")) as u16) };
    let is_url = |s: &String| s.starts_with("http://") || s.starts_with("https://");
    let url = with_global(data, url_format, |_, bytes| Some(wide_text(bytes)))
        .or_else(|| with_global(data, CF_UNICODETEXT, |_, bytes| Some(wide_text(bytes).trim().to_string())))
        .filter(is_url)?;
    // Browsers also offer the link as a ".url" file named after the page: that name is the title.
    // The name is the last field of the first file description, 76 bytes into the block.
    let title = with_global(data, names_format, |_, bytes| bytes.get(76..).map(wide_text)).unwrap_or_default();
    Some(Payload::Url { url, title })
}
