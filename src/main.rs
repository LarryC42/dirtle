//! A fast, multi-tab file explorer built with egui, with an MCP server for automation.
//!
//! Modes:
//! - `dirtle`            open the window
//! - `dirtle --mcp`      MCP server on stdin/stdout, no window
//! - `dirtle <folder>`    open the window at that folder
//! - `dirtle --mcp --show`  MCP server, and the window mirrors its state
//!
//! This is a GUI-subsystem program on Windows, so it never opens a console window.
//! `--mcp` still works: piped stdio is used as-is, and if the process was started
//! from a terminal with no piped handles, it attaches to that terminal's console.
//!
//! Speed notes:
//! - Directory listings run on background threads, so the UI never blocks.
//! - Listings use Win32 `FindFirstFileExW`, which returns size and attributes with each name.
//! - The table is virtualized by egui_extras, so very large folders scroll smoothly.
//! - Folder sizes are measured by parallel worker threads.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod about;
mod blocks;
mod carousel;
mod cone;
mod dnd;
mod explorer;
mod help;
mod icons;
mod index;
mod menu;
mod navs;
mod rules;
mod mcp;
mod scan;
mod share;
mod shell;
mod single;
mod sunburst;
mod theme;
mod thumbs;
mod types;
mod ui;
#[cfg(windows)]
mod winshell;

use explorer::Explorer;
use std::sync::{Arc, Mutex};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mcp_mode = args.iter().any(|a| a == "--mcp");
    let show = args.iter().any(|a| a == "--show");

    if mcp_mode {
        attach_stdio_if_needed();
    }
    // Made absolute here: a running window that is handed the folder has its own current
    // directory, and "." must mean the one this launch was started in.
    let folder = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .map(|a| std::path::absolute(a).unwrap_or_else(|_| std::path::PathBuf::from(a)));

    // One window: a later launch hands its folder to the running window and exits.
    if !mcp_mode && single::hand_over(folder.as_deref()) {
        return;
    }

    let ex = Arc::new(Mutex::new(Explorer::new()));
    ex.lock().unwrap().system_clipboard = true;
    // `dirtle <folder>` opens the window at that folder.
    if let Some(dir) = folder
        && dir.is_dir()
    {
        let _ = ex.lock().unwrap().apply(explorer::Action::Navigate(Some(dir)));
    }
    if mcp_mode && !show {
        // Headless: the MCP client owns stdin/stdout.
        mcp::serve(ex);
        return;
    }
    if mcp_mode {
        let server_state = ex.clone();
        std::thread::spawn(move || mcp::serve(server_state));
    } else {
        single::listen(ex.clone());
    }
    if let Err(e) = ui::run(ex) {
        eprintln!("window error: {e}");
    }
}

/// With the GUI subsystem, a process started from a terminal gets no standard handles.
/// Attach to the parent's console (without creating one) and point stdio at it.
/// A process whose stdio was piped by its parent is left alone.
#[cfg(windows)]
fn attach_stdio_if_needed() {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
        STD_OUTPUT_HANDLE, SetStdHandle,
    };

    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;

    fn missing(h: windows_sys::Win32::Foundation::HANDLE) -> bool {
        h.is_null() || h == INVALID_HANDLE_VALUE
    }

    // SAFETY: plain Win32 calls with valid arguments; handles are only replaced when missing.
    unsafe {
        if !missing(GetStdHandle(STD_OUTPUT_HANDLE)) {
            return; // piped by the parent: nothing to do
        }
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            return; // no parent console: stdio stays closed, the server just reads nothing
        }
        let open = |name: &str, access: u32| {
            let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            CreateFileW(
                wide.as_ptr(),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        let out = open("CONOUT$", GENERIC_READ | GENERIC_WRITE);
        if !missing(out) {
            SetStdHandle(STD_OUTPUT_HANDLE, out);
            SetStdHandle(STD_ERROR_HANDLE, out);
        }
        let input = open("CONIN$", GENERIC_READ | GENERIC_WRITE);
        if !missing(input) {
            SetStdHandle(STD_INPUT_HANDLE, input);
        }
    }
}

#[cfg(not(windows))]
fn attach_stdio_if_needed() {}
