//! One window at a time. A second launch hands its folder (if it was given one) to the
//! running window over a named pipe, brings that window forward, and exits.
//!
//! The first window holds a named mutex. A later launch finds the mutex taken, sends the
//! folder down the pipe, and returns. The running window opens the folder in a new tab.

use crate::explorer::{Action, Explorer};
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MUTEX_NAME: &str = "Local\\DirtleSingleInstance";
const PIPE_NAME: &str = r"\\.\pipe\DirtleSingleInstance";

/// Called first thing by a window launch. Returns true when another window is already
/// running; the folder (if any) has been passed to it, and the caller should exit.
/// Otherwise this process owns the mutex for its whole life and the caller should go on.
#[cfg(windows)]
pub fn hand_over(dir: Option<&Path>) -> bool {
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::ASFW_ANY;

    let wide: Vec<u16> = MUTEX_NAME.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: plain Win32 call with a valid, nul-terminated name. The handle is kept open
    // on purpose, so the mutex lives as long as this process.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
    // SAFETY: GetLastError only reads the calling thread's error value.
    let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if handle.is_null() || !existed {
        return false;
    }
    // The launching process was started by the user, so the window it brings forward may
    // take the foreground.
    // SAFETY: plain Win32 call.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    let text = dir.map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    for _ in 0..40 {
        if let Ok(mut pipe) = OpenOptions::new().write(true).open(PIPE_NAME) {
            let _ = pipe.write_all(text.as_bytes());
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // The first window did not answer; start a window of our own rather than drop the launch.
    false
}

#[cfg(not(windows))]
pub fn hand_over(_dir: Option<&Path>) -> bool {
    false
}

/// Called by the first window: accepts folders from later launches on a background thread.
#[cfg(windows)]
pub fn listen(ex: Arc<Mutex<Explorer>>) {
    std::thread::spawn(move || {
        loop {
            let Some(mut pipe) = create_pipe() else {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            };
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            drop(pipe);
            let text = String::from_utf8_lossy(&bytes).into_owned();
            if !text.is_empty() {
                let dir = PathBuf::from(&text);
                if dir.is_dir() {
                    let mut guard = ex.lock().unwrap();
                    let _ = guard.apply(Action::NewTab);
                    let _ = guard.apply(Action::Navigate(Some(dir)));
                }
            }
            bring_to_front();
        }
    });
}

#[cfg(not(windows))]
pub fn listen(_ex: Arc<Mutex<Explorer>>) {}

/// One pipe instance, as a file so it can be read and closed like one.
#[cfg(windows)]
fn create_pipe() -> Option<std::fs::File> {
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_INBOUND;
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
    };

    let wide: Vec<u16> = PIPE_NAME.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: plain Win32 calls with a valid, nul-terminated name and no security attributes.
    unsafe {
        let pipe = CreateNamedPipeW(
            wide.as_ptr(),
            PIPE_ACCESS_INBOUND,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
            255,
            0,
            4096,
            0,
            std::ptr::null(),
        );
        if pipe == INVALID_HANDLE_VALUE {
            return None;
        }
        // A client that connected before this call still counts as connected.
        ConnectNamedPipe(pipe, std::ptr::null_mut());
        Some(std::fs::File::from_raw_handle(pipe as _))
    }
}

/// Brings this process's main window to the front, restoring it if minimised.
#[cfg(windows)]
fn bring_to_front() {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::core::BOOL;
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GetWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        SW_RESTORE, SetForegroundWindow, ShowWindow,
    };

    unsafe extern "system" fn find(hwnd: HWND, found: LPARAM) -> BOOL {
        let mut pid = 0u32;
        // SAFETY: `hwnd` is a window handle EnumWindows gave us; `pid` is a valid out-pointer.
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        // SAFETY: plain queries on a window handle.
        let ours = pid == unsafe { GetCurrentProcessId() }
            && unsafe { IsWindowVisible(hwnd) } != 0
            && unsafe { GetWindow(hwnd, GW_OWNER) }.is_null();
        if ours {
            // SAFETY: `found` points at the HWND slot passed in below, live for the call.
            unsafe { *(found as *mut HWND) = hwnd };
            return 0; // stop
        }
        1
    }

    let mut hwnd: HWND = std::ptr::null_mut();
    // SAFETY: the callback only writes through `found`, which points at `hwnd` for the call.
    unsafe {
        EnumWindows(Some(find), &mut hwnd as *mut HWND as LPARAM);
        if hwnd.is_null() {
            return;
        }
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd);
    }
}
