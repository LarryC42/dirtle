//! What Windows itself does with files: the shared clipboard, shortcuts, "Open with",
//! "Run as administrator", Properties and Explorer's own right-click menu.

use std::cell::RefCell;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_INSERT, VK_SHIFT};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    CMF_EXPLORE, CMF_NORMAL, CMINVOKECOMMANDINFO, DROPFILES, DefSubclassProc, DragQueryFileW, HDROP, IContextMenu, IContextMenu2, IContextMenu3,
    IShellFolder, IShellLinkW, OAIF_EXEC, OPENASINFO, RemoveWindowSubclass, SEE_MASK_INVOKEIDLIST, SHBindToParent, SHELLEXECUTEINFOW,
    SHOpenWithDialog, SHParseDisplayName, SetWindowSubclass, ShellExecuteExW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, CreateWindowExW, DestroyMenu, DestroyWindow, GetCursorPos, HWND_MESSAGE, PostMessageW, SW_SHOWNORMAL, SetForegroundWindow,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, WINDOW_EX_STYLE, WINDOW_STYLE, WM_DRAWITEM, WM_INITMENUPOPUP, WM_KEYDOWN, WM_MEASUREITEM,
    WM_MENUCHAR, WM_NULL,
};
use windows::core::{HSTRING, Interface, PCSTR, PCWSTR, w};

const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const DROP_COPY: u32 = 1;
const DROP_MOVE: u32 = 2;

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn com() {
    // An already-initialised thread reports so, which is fine.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
}

// ---- clipboard

/// Changes every time anything is put on the clipboard.
pub fn clipboard_sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

fn drop_effect_format() -> u32 {
    unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) }
}

/// Opens the clipboard, which another program may be holding for a moment, and runs `f`.
fn with_clipboard<T>(owner: Option<HWND>, f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    for attempt in 0..10 {
        match unsafe { OpenClipboard(owner) } {
            Ok(()) => {
                let out = f();
                unsafe {
                    let _ = CloseClipboard();
                }
                return out;
            }
            Err(e) if attempt == 9 => return Err(format!("the clipboard is busy: {}", e.message())),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(10)),
        }
    }
    unreachable!()
}

unsafe fn put(format: u32, bytes: &[u8]) -> Result<(), String> {
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|e| e.message())?;
        let to = GlobalLock(mem) as *mut u8;
        if to.is_null() {
            let _ = GlobalFree(Some(mem));
            return Err("out of memory".into());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
        let _ = GlobalUnlock(mem);
        // On success the clipboard owns the memory.
        if let Err(e) = SetClipboardData(format, Some(HANDLE(mem.0))) {
            let _ = GlobalFree(Some(mem));
            return Err(e.message());
        }
        Ok(())
    }
}

/// Puts files on the clipboard as Explorer does, and their paths as text for other programs.
pub fn write_files(paths: &[PathBuf], cut: bool) -> Result<(), String> {
    let header = DROPFILES { pFiles: std::mem::size_of::<DROPFILES>() as u32, fWide: true.into(), ..Default::default() };
    // SAFETY: DROPFILES is plain data.
    let head = unsafe { std::slice::from_raw_parts((&raw const header).cast::<u8>(), std::mem::size_of::<DROPFILES>()) };
    let mut drop = head.to_vec();
    for p in paths {
        drop.extend(wide(p.as_os_str()).iter().flat_map(|u| u.to_le_bytes()));
    }
    drop.extend([0, 0]);
    let text: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
    let text: Vec<u8> = text.join("\r\n").encode_utf16().chain(std::iter::once(0)).flat_map(|u| u.to_le_bytes()).collect();
    let effect = if cut { DROP_MOVE } else { DROP_COPY };

    // EmptyClipboard needs an owning window; a message-only one does.
    let owner = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None) }
        .map_err(|e| e.message())?;
    let out = with_clipboard(Some(owner), || unsafe {
        EmptyClipboard().map_err(|e| e.message())?;
        put(CF_HDROP, &drop)?;
        put(drop_effect_format(), &effect.to_le_bytes())?;
        put(CF_UNICODETEXT, &text)
    });
    unsafe {
        let _ = DestroyWindow(owner);
    }
    out
}

/// The files on the clipboard and whether they were cut, if it holds files.
pub fn read_files() -> Option<(bool, Vec<PathBuf>)> {
    with_clipboard(None, || unsafe {
        let data = GetClipboardData(CF_HDROP).map_err(|e| e.message())?;
        let drop = HDROP(data.0);
        let mut paths = Vec::new();
        for i in 0..DragQueryFileW(drop, u32::MAX, None) {
            let len = DragQueryFileW(drop, i, None) as usize;
            let mut buf = vec![0u16; len + 1];
            DragQueryFileW(drop, i, Some(&mut buf));
            paths.push(PathBuf::from(String::from_utf16_lossy(&buf[..len])));
        }
        let mut cut = false;
        if let Ok(effect) = GetClipboardData(drop_effect_format()) {
            let mem = HGLOBAL(effect.0);
            let from = GlobalLock(mem) as *const u8;
            if !from.is_null() {
                if GlobalSize(mem) >= 4 {
                    cut = u32::from_le_bytes(*from.cast::<[u8; 4]>()) & DROP_MOVE != 0;
                }
                let _ = GlobalUnlock(mem);
            }
        }
        Ok((!paths.is_empty()).then_some((cut, paths)))
    })
    .ok()
    .flatten()
}

pub fn clear_clipboard() {
    let _ = with_clipboard(None, || unsafe { EmptyClipboard().map_err(|e| e.message()) });
}

// ---- the paste keys

static PASTE: AtomicBool = AtomicBool::new(false);

/// The window toolkit reports Ctrl+V only when the clipboard holds text, so files copied in
/// Explorer would go unnoticed. This watches the window's keys for them.
pub fn watch_paste(hwnd: isize) {
    unsafe {
        let _ = SetWindowSubclass(HWND(hwnd as _), Some(paste_proc), 1, 0);
    }
}

/// Whether Ctrl+V or Shift+Insert has been pressed since last asked.
pub fn take_paste() -> bool {
    PASTE.swap(false, Ordering::Relaxed)
}

unsafe extern "system" fn paste_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    unsafe {
        // Bit 30 is set on the repeats of a key held down.
        if msg == WM_KEYDOWN && lp.0 & (1 << 30) == 0 {
            let held = |k: u16| GetKeyState(k as i32) < 0;
            if (wp.0 == b'V' as usize && held(VK_CONTROL.0)) || (wp.0 == VK_INSERT.0 as usize && held(VK_SHIFT.0)) {
                PASTE.store(true, Ordering::Relaxed);
            }
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

// ---- verbs

/// Writes a shortcut to `target` in the file `link`.
pub fn create_shortcut(target: &Path, link: &Path) -> Result<(), String> {
    com();
    unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.message())?;
        shell.SetPath(&HSTRING::from(target.as_os_str())).map_err(|e| e.message())?;
        if let Some(dir) = target.parent() {
            let _ = shell.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()));
        }
        let file: IPersistFile = shell.cast().map_err(|e| e.message())?;
        file.Save(&HSTRING::from(link.as_os_str()), true).map_err(|e| e.message())
    }
}

/// Whether the user turned down the question, which is no failure.
fn cancelled(e: &windows::core::Error) -> bool {
    e.code().0 as u32 == 0x8007_04C7
}

/// Windows' "How do you want to open this file?".
pub fn open_with(hwnd: isize, path: &Path) -> Result<(), String> {
    com();
    let file = wide(path.as_os_str());
    let info = OPENASINFO { pcszFile: PCWSTR(file.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_EXEC };
    match unsafe { SHOpenWithDialog(Some(HWND(hwnd as _)), &info) } {
        Err(e) if !cancelled(&e) => Err(e.message()),
        _ => Ok(()),
    }
}

pub fn run_as_admin(hwnd: isize, path: &Path) -> Result<(), String> {
    com();
    let file = wide(path.as_os_str());
    let dir = wide(path.parent().unwrap_or(path).as_os_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST,
        hwnd: HWND(hwnd as _),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpDirectory: PCWSTR(dir.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    match unsafe { ShellExecuteExW(&mut info) } {
        Err(e) if !cancelled(&e) => Err(e.message()),
        _ => Ok(()),
    }
}

/// The shell's context menu object for `paths`. A menu covers one folder, so only those
/// beside the first are taken.
fn context_menu(hwnd: HWND, paths: &[PathBuf]) -> Result<IContextMenu, String> {
    com();
    let first = paths.first().ok_or("nothing selected")?;
    let mut full: Vec<*mut ITEMIDLIST> = Vec::new();
    let result = (|| unsafe {
        let mut folder: Option<IShellFolder> = None;
        let mut children: Vec<*const ITEMIDLIST> = Vec::new();
        for p in paths.iter().filter(|p| p.parent() == first.parent()) {
            let mut pidl = std::ptr::null_mut();
            SHParseDisplayName(&HSTRING::from(p.as_os_str()), None, &mut pidl, 0, None)?;
            full.push(pidl);
            let mut child = std::ptr::null_mut();
            let parent: IShellFolder = SHBindToParent(pidl, Some(&mut child))?;
            folder.get_or_insert(parent);
            children.push(child);
        }
        let folder = folder.ok_or_else(windows::core::Error::empty)?;
        folder.GetUIObjectOf::<IContextMenu>(hwnd, &children, None)
    })();
    for p in full {
        unsafe { CoTaskMemFree(Some(p.cast())) };
    }
    result.map_err(|e: windows::core::Error| e.message())
}

fn invoke(menu: &IContextMenu, hwnd: HWND, verb: PCSTR) -> Result<(), String> {
    let info = CMINVOKECOMMANDINFO {
        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
        hwnd,
        lpVerb: verb,
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    match unsafe { menu.InvokeCommand(&info) } {
        Err(e) if !cancelled(&e) => Err(e.message()),
        _ => Ok(()),
    }
}

/// The Properties sheet, for one item or several together.
pub fn properties(hwnd: isize, paths: &[PathBuf]) -> Result<(), String> {
    let hwnd = HWND(hwnd as _);
    let menu = context_menu(hwnd, paths)?;
    unsafe {
        // Some handlers only answer once the menu has been filled.
        let popup = CreatePopupMenu().map_err(|e| e.message())?;
        let _ = menu.QueryContextMenu(popup, 0, 1, 0x7FFF, CMF_NORMAL);
        let out = invoke(&menu, hwnd, PCSTR(c"properties".as_ptr().cast()));
        let _ = DestroyMenu(popup);
        out
    }
}

thread_local! {
    /// The menu now showing, so that its submenus ("Send to", "Open with") can fill and draw.
    static SHOWING: RefCell<Option<IContextMenu>> = const { RefCell::new(None) };
}

unsafe extern "system" fn menu_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if matches!(msg, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
        let menu = SHOWING.with(|m| m.borrow().clone());
        if let Some(menu) = menu {
            if let Ok(m3) = menu.cast::<IContextMenu3>() {
                let mut result = LRESULT(0);
                if unsafe { m3.HandleMenuMsg2(msg, wp, lp, Some(&mut result)) }.is_ok() {
                    return result;
                }
            } else if let Ok(m2) = menu.cast::<IContextMenu2>()
                && unsafe { m2.HandleMenuMsg(msg, wp, lp) }.is_ok()
            {
                return LRESULT(0);
            }
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

/// Explorer's own right-click menu for `paths`, at the pointer. Does not return until it
/// closes; true when something was picked from it.
pub fn native_menu(hwnd: isize, paths: &[PathBuf]) -> Result<bool, String> {
    let hwnd = HWND(hwnd as _);
    let menu = context_menu(hwnd, paths)?;
    unsafe {
        let popup = CreatePopupMenu().map_err(|e| e.message())?;
        let filled = menu.QueryContextMenu(popup, 0, 1, 0x7FFF, CMF_NORMAL | CMF_EXPLORE);
        if filled.is_err() {
            let _ = DestroyMenu(popup);
            return Err(filled.message());
        }
        SHOWING.with(|m| *m.borrow_mut() = Some(menu.clone()));
        let _ = SetWindowSubclass(hwnd, Some(menu_proc), 2, 0);
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let _ = SetForegroundWindow(hwnd);
        let picked = TrackPopupMenuEx(popup, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.x, at.y, hwnd, None).0;
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let out = if picked > 0 {
            // A command given by number is passed as a pointer-sized integer.
            invoke(&menu, hwnd, PCSTR((picked - 1) as usize as *const u8)).map(|()| true)
        } else {
            Ok(false)
        };
        let _ = RemoveWindowSubclass(hwnd, Some(menu_proc), 2);
        SHOWING.with(|m| *m.borrow_mut() = None);
        let _ = DestroyMenu(popup);
        out
    }
}
