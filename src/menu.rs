//! What the right-click dial offers, read from `menu.json` in the app's config folder.
//! No GUI code here.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The built-in entries, in their default order.
pub const BUILTIN: [&str; 16] = [
    "open",
    "open_with",
    "open_external",
    "share",
    "run_as_admin",
    "cut",
    "copy",
    "paste",
    "copy_path",
    "shortcut",
    "compress",
    "rename",
    "delete",
    "new",
    "properties",
    "more",
];

/// The entry that opens this file. It is always on the dial, so it cannot be lost.
pub const CUSTOMIZE: &str = "customize";

/// An entry of the user's own: a program to run on the selection.
#[derive(Clone, Debug, PartialEq)]
pub struct Custom {
    pub id: String,
    pub name: String,
    /// The name of a built-in icon; without one the program's own icon is shown.
    pub icon: Option<String>,
    pub program: String,
    pub args: Vec<String>,
    /// Extensions, "file" or "folder"; empty means anything.
    pub kinds: Vec<String>,
}

impl Custom {
    pub fn suits(&self, targets: &[PathBuf]) -> bool {
        self.kinds.is_empty()
            || (!targets.is_empty()
                && targets.iter().all(|p| {
                    let dir = p.is_dir();
                    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                    self.kinds.iter().any(|k| match k.as_str() {
                        "folder" => dir,
                        "file" => !dir,
                        k => !dir && k == ext,
                    })
                }))
    }

    /// Whether it needs something selected.
    pub fn needs_target(&self) -> bool {
        self.args.iter().any(|a| a.contains("{path}") || a.contains("{paths}"))
    }

    /// The arguments with `{path}`, `{paths}` and `{dir}` filled in. An argument that is just
    /// `{paths}` becomes one argument for each item.
    pub fn expand(&self, targets: &[PathBuf], dir: &Path) -> Vec<String> {
        let first = targets.first().map(|p| p.display().to_string()).unwrap_or_default();
        let dir = dir.display().to_string();
        let mut out = Vec::new();
        for a in &self.args {
            if a == "{paths}" {
                out.extend(targets.iter().map(|p| p.display().to_string()));
            } else {
                // The folder first, so that a brace in a file's name is left alone.
                out.push(a.replace("{dir}", &dir).replace("{paths}", &first).replace("{path}", &first));
            }
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// Ids in the order shown: built-ins and custom ones.
    pub entries: Vec<String>,
    pub custom: Vec<Custom>,
}

pub fn file() -> Option<PathBuf> {
    dirs::config_dir().map(|c| c.join("filemanager").join("menu.json"))
}

fn default_json() -> Value {
    let mut entries: Vec<&str> = BUILTIN.to_vec();
    entries.insert(1, "notepad");
    json!({
        "_help": "entries: what the right-click dial shows, in order; remove a line to hide it. custom: your own entries, each with id, name, program, args ({path}, {paths}, {dir}), and optionally icon and for (extensions, \"file\" or \"folder\"). Right-click again to see changes.",
        "entries": entries,
        "custom": [{
            "id": "notepad",
            "name": "Edit in Notepad",
            "program": "notepad.exe",
            "args": ["{path}"],
            "for": ["txt", "md", "log", "ini", "json", "toml", "cmd", "bat", "ps1"]
        }]
    })
}

pub fn parse(text: &str) -> Result<Config, String> {
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let strings = |v: Option<&Value>| -> Vec<String> {
        v.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
    };
    let mut custom = Vec::new();
    for c in v.get("custom").and_then(Value::as_array).into_iter().flatten() {
        let field = |k: &str| c.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
        let (Some(id), Some(program)) = (field("id"), field("program")) else {
            return Err("every custom entry needs an id and a program".into());
        };
        custom.push(Custom {
            name: field("name").unwrap_or_else(|| id.clone()),
            icon: field("icon"),
            args: strings(c.get("args")),
            kinds: strings(c.get("for")).iter().map(|k| k.trim_start_matches('.').to_lowercase()).collect(),
            id,
            program,
        });
    }
    let mut entries = match v.get("entries") {
        Some(e) => strings(Some(e)),
        None => BUILTIN.iter().map(|s| s.to_string()).collect(),
    };
    // A custom entry that was not placed goes before "more".
    for c in &custom {
        if !entries.contains(&c.id) {
            let at = entries.iter().position(|e| e == "more").unwrap_or(entries.len());
            entries.insert(at, c.id.clone());
        }
    }
    entries.retain(|e| e != CUSTOMIZE);
    entries.push(CUSTOMIZE.to_string());
    Ok(Config { entries, custom })
}

fn default_config() -> Config {
    parse(&default_json().to_string()).expect("the default menu is valid")
}

/// The user's menu, or the default one. The text is what is wrong with their file, if anything.
pub fn load() -> (Config, Option<String>) {
    match file().and_then(|f| std::fs::read_to_string(f).ok()) {
        None => (default_config(), None),
        Some(text) => match parse(&text) {
            Ok(mut c) => {
                // A menu file written before "Share to" existed still gets it.
                if !c.entries.iter().any(|e| e == "share") {
                    c.entries.insert(c.entries.len() - 1, "share".to_string());
                }
                (c, None)
            }
            Err(e) => (default_config(), Some(format!("menu.json: {e}"))),
        },
    }
}

/// The file, written with the default menu if there is none yet.
pub fn ensure_file() -> Result<PathBuf, String> {
    let file = file().ok_or("no config folder available")?;
    if !file.exists() {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(&default_json()).map_err(|e| e.to_string())?;
        std::fs::write(&file, text).map_err(|e| e.to_string())?;
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_menu_has_everything_and_ends_with_customize() {
        let c = default_config();
        assert!(BUILTIN.iter().all(|b| c.entries.iter().any(|e| e == b)));
        assert_eq!(c.entries.last().map(String::as_str), Some(CUSTOMIZE));
    }

    #[test]
    fn unplaced_custom_entries_go_before_more() {
        let c = parse(r#"{"entries":["open","more"],"custom":[{"id":"x","program":"x.exe","for":[".TXT"]}]}"#).unwrap();
        assert_eq!(c.entries, ["open", "x", "more", "customize"]);
        assert!(c.custom[0].suits(&[PathBuf::from("a.txt")]));
        assert!(!c.custom[0].suits(&[PathBuf::from("a.rs")]));
        assert!(parse(r#"{"custom":[{"id":"x"}]}"#).is_err());
    }

    #[test]
    fn arguments_are_filled_in() {
        let c = parse(r#"{"custom":[{"id":"x","program":"x","args":["-d={dir}","{paths}","{path}"]}]}"#).unwrap();
        let got = c.custom[0].expand(&[PathBuf::from("a b"), PathBuf::from("c")], Path::new("d"));
        assert_eq!(got, ["-d=d", "a b", "c", "a b"]);
    }
}
