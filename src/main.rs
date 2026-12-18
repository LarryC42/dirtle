//! A fast, multi-tab file explorer built with egui, with an MCP server for automation.
//!
//! Modes:
//! - `filemanager`            open the window
//! - `filemanager --mcp`      MCP server on stdin/stdout, no window
//! - `filemanager --mcp --show`  MCP server, and the window mirrors its state
//!
//! Speed notes:
//! - Directory listings run on background threads, so the UI never blocks.
//! - Listings use `DirEntry::metadata()`, which on Windows comes from the
//!   directory enumeration itself (no extra syscall per file).
//! - The table is virtualized by egui_extras, so very large folders scroll smoothly.
//! - "Analyze sizes" computes folder sizes in parallel worker threads.

mod explorer;
mod mcp;
mod scan;
mod ui;

use explorer::Explorer;
use std::sync::{Arc, Mutex};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mcp_mode = args.iter().any(|a| a == "--mcp");
    let show = args.iter().any(|a| a == "--show");

    let ex = Arc::new(Mutex::new(Explorer::new()));
    if mcp_mode && !show {
        // Headless: the MCP client owns stdin/stdout.
        mcp::serve(ex);
        return;
    }
    if mcp_mode {
        let server_state = ex.clone();
        std::thread::spawn(move || mcp::serve(server_state));
    }
    if let Err(e) = ui::run(ex) {
        eprintln!("window error: {e}");
    }
}
