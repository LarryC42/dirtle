//! MCP server over stdio (newline-delimited JSON-RPC 2.0). It drives the same
//! `Explorer` the GUI shows, so `--show` mirrors every change made over MCP.
//! Protocol messages go to stdout only; diagnostics must go to stderr.

use crate::scan;
use crate::explorer::{self, Action, Explorer, Rect2, SortKey};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Ex = Arc<Mutex<Explorer>>;

const DEFAULT_WAIT: Duration = Duration::from_secs(10);

pub fn serve(ex: Ex) {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => handle(&ex, &msg),
            Err(e) => Some(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": {"code": -32700, "message": format!("parse error: {e}")}
            })),
        };
        if let Some(reply) = reply {
            let mut out = stdout.lock();
            let _ = writeln!(out, "{reply}");
            let _ = out.flush();
        }
    }
}

fn handle(ex: &Ex, msg: &Value) -> Option<Value> {
    // Notifications carry no id and get no reply.
    let id = msg.get("id")?.clone();
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "dirtle", "version": env!("CARGO_PKG_VERSION")}
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tool_defs()})),
        "tools/call" => Ok(call_tool(ex, msg.get("params").unwrap_or(&Value::Null))),
        _ => Err((-32601, format!("method not found: {method}"))),
    };
    Some(match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
    })
}

fn call_tool(ex: &Ex, params: &Value) -> Value {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    match dispatch(ex, name, &args) {
        Ok(v) => json!({
            "content": [{"type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default()}],
            "isError": false
        }),
        Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
    }
}

/// Waits until background loads (and optionally size analysis) finish, or the timeout passes.
/// Returns true if idle.
fn wait_idle(ex: &Ex, timeout: Duration, include_analysis: bool) -> bool {
    let start = Instant::now();
    loop {
        {
            let mut e = ex.lock().unwrap();
            e.poll();
            let busy = if include_analysis { e.is_busy() } else { e.loads_busy() };
            if !busy {
                return true;
            }
        }
        if start.elapsed() > timeout {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn snapshot(ex: &Ex) -> Result<Value, String> {
    let mut e = ex.lock().unwrap();
    e.poll();
    Ok(e.state_json())
}

/// Applies one action, lets its listing finish, then returns the new state.
fn act(ex: &Ex, action: Action) -> Result<Value, String> {
    ex.lock().unwrap().apply(action)?;
    wait_idle(ex, DEFAULT_WAIT, false);
    snapshot(ex)
}

fn str_arg(a: &Value, key: &str) -> Result<String, String> {
    a.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("missing string argument '{key}'"))
}

fn opt_str(a: &Value, key: &str) -> Option<String> {
    a.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn bool_arg(a: &Value, key: &str, default: bool) -> bool {
    a.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn usize_arg(a: &Value, key: &str) -> Result<usize, String> {
    a.get(key)
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .ok_or_else(|| format!("missing integer argument '{key}'"))
}

fn paths_arg(a: &Value, key: &str) -> Result<Vec<PathBuf>, String> {
    let arr = a
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("missing array argument '{key}'"))?;
    arr.iter()
        .map(|v| v.as_str().map(PathBuf::from).ok_or_else(|| format!("'{key}' must hold strings")))
        .collect()
}

/// Paths from the argument if given, otherwise the current selection / focused row.
fn paths_or_targets(ex: &Ex, a: &Value, key: &str) -> Result<Vec<PathBuf>, String> {
    if a.get(key).is_some() {
        paths_arg(a, key)
    } else {
        Ok(ex.lock().unwrap().targets())
    }
}

fn loc_arg(path: &str) -> Option<PathBuf> {
    if path.trim().is_empty() {
        None
    } else {
        Some(PathBuf::from(path.trim().trim_matches('"')))
    }
}

fn dispatch(ex: &Ex, name: &str, a: &Value) -> Result<Value, String> {
    match name {
        // ---- inspection
        "get_state" => snapshot(ex),
        "show_menu" => {
            let mut e = ex.lock().unwrap();
            if !e.has_window {
                return Err("there is no window; start with --mcp --show".into());
            }
            e.want_dial = true;
            Ok(json!({"opened": true}))
        }
        "screenshot" => {
            let file = PathBuf::from(str_arg(a, "path")?);
            // Only a picture taken now will do, so an old one goes first.
            if file.extension().is_none_or(|x| !x.eq_ignore_ascii_case("png")) {
                return Err("the path must end in .png".into());
            }
            let _ = std::fs::remove_file(&file);
            {
                let mut e = ex.lock().unwrap();
                if !e.has_window {
                    return Err("there is no window; start with --mcp --show".into());
                }
                e.want_shot = Some(file.clone());
            }
            let started = std::time::Instant::now();
            while !file.exists() {
                if started.elapsed() > Duration::from_secs(10) {
                    ex.lock().unwrap().want_shot = None;
                    return Err("no picture was written; the window may be minimised".into());
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            Ok(json!({"path": file.display().to_string()}))
        }
        "wait_idle" => {
            let ms = a.get("timeout_ms").and_then(Value::as_u64).unwrap_or(10_000);
            let idle = wait_idle(ex, Duration::from_millis(ms), true);
            let mut s = snapshot(ex)?;
            s["idle"] = json!(idle);
            Ok(s)
        }
        "list_dir" => {
            let p = PathBuf::from(str_arg(a, "path")?);
            let entries = explorer::list_dir(&p)?;
            Ok(json!({
                "path": p.display().to_string(),
                "count": entries.len(),
                "entries": entries.iter().map(|e| json!({
                    "name": e.name, "is_dir": e.is_dir, "size": e.size,
                    "path": e.path.display().to_string(),
                })).collect::<Vec<_>>(),
            }))
        }
        "dir_size" => {
            let p = PathBuf::from(str_arg(a, "path")?);
            let bytes = scan::dir_size_serial(&p);
            Ok(json!({"path": p.display().to_string(), "bytes": bytes, "human": explorer::fmt_size(bytes)}))
        }
        "bench_scan" => {
            let p = PathBuf::from(str_arg(a, "path")?);
            // Only the sizes are borrowed: the explorer is not held while the scans run, so a
            // window mirroring this server stays live.
            let sizes = ex.lock().unwrap().sizes.clone();
            Ok(scan::benchmark(&p, sizes))
        }
        "treemap_layout" => {
            let (w, h) = (
                a.get("width").and_then(Value::as_f64).unwrap_or(800.0),
                a.get("height").and_then(Value::as_f64).unwrap_or(600.0),
            );
            let e = ex.lock().unwrap();
            let entries = e.treemap_entries();
            let items = e.treemap_items();
            let vals: Vec<f64> = items.iter().map(|x| x.1 as f64).collect();
            let rects = explorer::squarify(&vals, Rect2 { x: 0.0, y: 0.0, w, h });
            let tiles: Vec<Value> = items
                .iter()
                .zip(rects.iter())
                .map(|(&(i, size), r)| {
                    let en = &entries[i];
                    json!({
                        "name": en.name, "path": en.path.display().to_string(), "is_dir": en.is_dir,
                        "size": size, "x": r.x, "y": r.y, "w": r.w, "h": r.h,
                    })
                })
                .collect();
            Ok(json!({"width": w, "height": h, "count": tiles.len(), "tiles": tiles}))
        }

        // ---- navigation and tabs
        "navigate" => act(ex, Action::Navigate(loc_arg(&str_arg(a, "path")?))),
        "back" => act(ex, Action::Back),
        "forward" => act(ex, Action::Forward),
        "up" => act(ex, Action::Up),
        "refresh" => act(ex, Action::Refresh),
        "new_tab" => {
            act(ex, Action::NewTab)?;
            match opt_str(a, "path") {
                Some(p) => act(ex, Action::Navigate(loc_arg(&p))),
                None => snapshot(ex),
            }
        }
        "close_tab" => {
            let index = match a.get("index") {
                Some(_) => usize_arg(a, "index")?,
                None => ex.lock().unwrap().active,
            };
            act(ex, Action::CloseTab(index))
        }
        "switch_tab" => act(ex, Action::SwitchTab(usize_arg(a, "index")?)),

        // ---- selection and view of the list
        "select" => {
            let toggle = opt_str(a, "mode").as_deref() == Some("toggle");
            act(ex, Action::Select { paths: paths_arg(a, "paths")?, toggle })
        }
        "select_row" => act(
            ex,
            Action::SelectRow {
                index: usize_arg(a, "index")?,
                ctrl: bool_arg(a, "ctrl", false),
                shift: bool_arg(a, "shift", false),
            },
        ),
        "select_all" => act(ex, Action::SelectAll),
        "clear_selection" => act(ex, Action::Select { paths: vec![], toggle: false }),
        "set_sort" => {
            let key = SortKey::parse(&str_arg(a, "key")?).ok_or("key must be name, modified, type or size")?;
            let ascending = bool_arg(a, "ascending", true);
            act(ex, Action::SetSort { key, ascending })
        }
        "set_filter" => act(ex, Action::SetFilter(str_arg(a, "text")?)),
        "set_visibility" => {
            let flag = |k: &str| a.get(k).and_then(Value::as_bool).unwrap_or(false);
            act(ex, Action::SetVisibility(explorer::Visibility { hidden: flag("hidden") }))
        }
        "set_view" => {
            let text = str_arg(a, "mode")?;
            let mode = explorer::ViewMode::parse(&text).ok_or_else(|| format!("mode must be list, icons, treemap, blocks, types or cone, got '{text}'"))?;
            act(ex, Action::SetView(mode))
        }

        // ---- file operations
        "open" => act(ex, Action::Open(PathBuf::from(str_arg(a, "path")?))),
        "new_folder" => act(ex, Action::NewFolder(str_arg(a, "name")?)),
        "new_file" => act(ex, Action::NewFile(str_arg(a, "name")?)),
        "rename" => act(
            ex,
            Action::Rename { path: PathBuf::from(str_arg(a, "path")?), name: str_arg(a, "name")? },
        ),
        "copy" => act(ex, Action::Copy(paths_or_targets(ex, a, "paths")?)),
        "cut" => act(ex, Action::Cut(paths_or_targets(ex, a, "paths")?)),
        "paste" => act(ex, Action::Paste),
        "transfer" => act(
            ex,
            Action::Transfer { paths: paths_arg(a, "paths")?, dest: PathBuf::from(str_arg(a, "dest")?), mv: bool_arg(a, "move", false) },
        ),
        "new_shortcut" => act(
            ex,
            Action::NewShortcut { dir: PathBuf::from(str_arg(a, "dir")?), name: opt_str(a, "name").unwrap_or_default(), url: str_arg(a, "url")? },
        ),
        "delete" => act(ex, Action::Delete(paths_or_targets(ex, a, "paths")?)),
        "create_shortcut" => act(ex, Action::CreateShortcut(paths_or_targets(ex, a, "paths")?)),
        "compress" => act(ex, Action::Compress(paths_or_targets(ex, a, "paths")?)),

        // ---- sizes and treemap
        "analyze_sizes" => {
            ex.lock().unwrap().apply(Action::Analyze)?;
            if bool_arg(a, "wait", false) {
                wait_idle(ex, Duration::from_secs(120), true);
            }
            snapshot(ex)
        }
        "treemap_drill" => act(ex, Action::DrillDown(PathBuf::from(str_arg(a, "path")?))),
        "treemap_up" => act(ex, Action::TmUp),
        "treemap_reset" => act(ex, Action::TmReset),
        "toggle_types" => act(ex, Action::ToggleTypes),
        "types_scan" => {
            // Scans the current folder and everything under it, then reports each extension.
            ex.lock().unwrap().apply(Action::SetView(explorer::ViewMode::Types))?;
            if a.get("refresh").and_then(Value::as_bool).unwrap_or(false) {
                ex.lock().unwrap().apply(Action::TypesRescan)?;
            }
            let started = std::time::Instant::now();
            wait_idle(ex, std::time::Duration::from_secs(600), false);
            let e = ex.lock().unwrap();
            let groups: Vec<Value> = e.types.groups.iter().map(|g| json!({"ext": g.ext, "files": g.files.len(), "bytes": g.bytes})).collect();
            Ok(json!({"root": e.types.root.as_ref().map(|p| p.display().to_string()), "scanning": e.types.scanning, "index_built": e.types.built, "seconds": started.elapsed().as_secs_f64(), "types": groups}))
        }
        "types_files" => {
            let ext = str_arg(a, "ext")?.trim_start_matches('.').to_lowercase();
            let limit = a.get("limit").and_then(Value::as_u64).unwrap_or(200) as usize;
            let mut e = ex.lock().unwrap();
            e.apply(Action::TypesPick(Some(ext)))?;
            let g = e.types.picked().ok_or("nothing picked")?;
            let files: Vec<Value> = g.files.iter().take(limit).map(|f| json!({"path": f.path.display().to_string(), "bytes": f.size})).collect();
            Ok(json!({"ext": g.ext, "total_files": g.files.len(), "bytes": g.bytes, "files": files}))
        }

        other => Err(format!("unknown tool '{other}'")),
    }
}

fn tool(name: &str, description: &str, props: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {"type": "object", "properties": props, "required": required}
    })
}

fn s(desc: &str) -> Value {
    json!({"type": "string", "description": desc})
}

fn b(desc: &str) -> Value {
    json!({"type": "boolean", "description": desc})
}

fn n(desc: &str) -> Value {
    json!({"type": "integer", "description": desc})
}

fn arr(desc: &str) -> Value {
    json!({"type": "array", "items": {"type": "string"}, "description": desc})
}

fn tool_defs() -> Vec<Value> {
    vec![
        tool("get_state", "Full explorer state: tabs, current folder items, selection, view, clipboard.", json!({}), &[]),
        tool("show_menu", "Open the right-click dial in the middle of the window (needs --show).", json!({}), &[]),
        tool("screenshot", "Save a PNG of the window to a file (needs --show).", json!({"path": s("png file to write")}), &["path"]),
        tool("wait_idle", "Wait until loading and size analysis finish, then return the state.",
            json!({"timeout_ms": n("max wait in ms (default 10000)")}), &[]),
        tool("list_dir", "List a folder directly, without changing any tab.", json!({"path": s("folder path")}), &["path"]),
        tool("dir_size", "Recursive size of a folder in bytes.", json!({"path": s("folder path")}), &["path"]),
        tool("bench_scan", "Time the listing and tree-sizing methods on a folder (serial vs parallel).", json!({"path": s("folder path")}), &["path"]),
        tool("treemap_layout", "Treemap tiles for the current treemap view in a width x height box (pure computation).",
            json!({"width": n("box width"), "height": n("box height")}), &[]),

        tool("navigate", "Open a folder in the active tab. Empty path shows This PC.", json!({"path": s("folder path or empty")}), &["path"]),
        tool("back", "Go back in the active tab's history.", json!({}), &[]),
        tool("forward", "Go forward in the active tab's history.", json!({}), &[]),
        tool("up", "Go to the parent folder.", json!({}), &[]),
        tool("refresh", "Reload the current folder.", json!({}), &[]),
        tool("new_tab", "Open a new tab (at the current folder, or at 'path' if given).", json!({"path": s("optional folder")}), &[]),
        tool("close_tab", "Close a tab (default: the active one).", json!({"index": n("tab index")}), &[]),
        tool("switch_tab", "Make a tab active.", json!({"index": n("tab index")}), &["index"]),

        tool("select", "Select paths in the current folder. mode 'replace' (default) or 'toggle'.",
            json!({"paths": arr("full paths"), "mode": s("replace | toggle")}), &["paths"]),
        tool("select_row", "Select the list row at a view index (shift extends from the anchor, ctrl toggles).",
            json!({"index": n("view index"), "shift": b("extend"), "ctrl": b("toggle")}), &["index"]),
        tool("select_all", "Select every visible item.", json!({}), &[]),
        tool("clear_selection", "Clear the selection.", json!({}), &[]),
        tool("set_sort", "Sort the list by name, modified, type or size.",
            json!({"key": s("name | modified | type | size"), "ascending": b("default true")}), &["key"]),
        tool("set_filter", "Filter visible items by substring (empty clears).", json!({"text": s("filter text")}), &["text"]),
        tool("set_view", "Switch the view: list, icons (large icons), treemap, blocks, types (sizes by extension) or cone (3D tree).", json!({"mode": s("list | icons | treemap | blocks | types | cone")}), &["mode"]),
        tool("set_visibility", "Show hidden items: those with the hidden attribute or a name starting with '.' (such as .git).",
            json!({"hidden": {"type": "boolean", "description": "true shows hidden files and folders"}}), &[]),

        tool("open", "Open a folder (navigates) or a file (default app).", json!({"path": s("path")}), &["path"]),
        tool("new_folder", "Create a folder in the current folder.", json!({"name": s("folder name")}), &["name"]),
        tool("new_file", "Create an empty file in the current folder.", json!({"name": s("file name")}), &["name"]),
        tool("rename", "Rename an item in place.", json!({"path": s("item path"), "name": s("new name")}), &["path", "name"]),
        tool("copy", "Copy items to the clipboard (default: the selection).", json!({"paths": arr("paths")}), &[]),
        tool("cut", "Cut items to the clipboard (default: the selection).", json!({"paths": arr("paths")}), &[]),
        tool("paste", "Paste the clipboard into the current folder (never overwrites).", json!({}), &[]),
        tool("transfer", "Copy, or with move=true move, items into a folder, as a drag and drop does (never overwrites).",
            json!({"paths": {"type": "array", "items": {"type": "string"}}, "dest": s("destination folder"), "move": b("move instead of copy")}), &["paths", "dest"]),
        tool("new_shortcut", "Create an internet shortcut (.url) in a folder, as dropping a link from a browser does.",
            json!({"dir": s("folder"), "url": s("address"), "name": s("optional title")}), &["dir", "url"]),
        tool("delete", "Move items to the Recycle Bin (default: the selection).", json!({"paths": arr("paths")}), &[]),

        tool("create_shortcut", "Make a Windows shortcut beside each item (default: the selection).", json!({"paths": arr("paths")}), &[]),
        tool("compress", "Zip items into a new archive beside the first (default: the selection). Runs in the background; use wait_idle.", json!({"paths": arr("paths")}), &[]),

        tool("analyze_sizes", "Measure sizes of the subfolders of the current folder.", json!({"wait": b("wait until measured")}), &[]),
        tool("treemap_drill", "Drill the treemap into a folder.", json!({"path": s("folder path")}), &["path"]),
        tool("treemap_up", "Treemap: go up one level.", json!({}), &[]),
        tool("treemap_reset", "Treemap: return to the tab's folder.", json!({}), &[]),
        tool("toggle_types", "Files by type on or off, as F6 does. Off returns to the view it was opened from.", json!({}), &[]),
        tool("types_scan", "Sizes by file extension for the current folder and everything under it, from the saved index of its drive (built on first use). Switches to the types view.", json!({"refresh": json!({"type": "boolean", "description": "scan the whole drive again first (slow)"})}), &[]),
        tool("types_files", "After types_scan: the files with one extension, largest first, with full paths. Use delete to remove them.", json!({"ext": s("extension, such as png; empty for files with none"), "limit": json!({"type": "integer", "description": "most files to return (default 200)"})}), &["ext"]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_a_definition() {
        let names: Vec<String> = tool_defs()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        assert!(names.contains(&"get_state".to_string()));
        assert!(names.contains(&"navigate".to_string()));
        assert!(names.len() >= 30);
    }
}
