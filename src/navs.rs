//! Quick navigation entries: Windows locations plus the user's own, which are saved
//! to `navs.json` in the app's config folder. No GUI code here.

use crate::explorer::{list_drives, Loc};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// Which icon a nav shows. The UI draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NavIcon {
    Computer,
    Home,
    Desktop,
    Documents,
    Downloads,
    Pictures,
    Music,
    Videos,
    Drive,
    Folder,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Nav {
    pub name: String,
    /// `None` is This PC.
    pub path: Loc,
    pub user: bool,
    pub icon: NavIcon,
}

pub struct NavStore {
    /// Windows locations and drives. Never saved.
    pub builtin: Vec<Nav>,
    /// User navs, in the order added. Saved to disk.
    pub user: Vec<Nav>,
    file: Option<PathBuf>,
}

impl NavStore {
    pub fn load() -> Self {
        let mut builtin = vec![Nav { name: "This PC".into(), path: None, user: false, icon: NavIcon::Computer }];
        let well_known: [(&str, Option<PathBuf>, NavIcon); 7] = [
            ("Home", dirs::home_dir(), NavIcon::Home),
            ("Desktop", dirs::desktop_dir(), NavIcon::Desktop),
            ("Documents", dirs::document_dir(), NavIcon::Documents),
            ("Downloads", dirs::download_dir(), NavIcon::Downloads),
            ("Pictures", dirs::picture_dir(), NavIcon::Pictures),
            ("Music", dirs::audio_dir(), NavIcon::Music),
            ("Videos", dirs::video_dir(), NavIcon::Videos),
        ];
        for (name, path, icon) in well_known {
            if let Some(path) = path {
                builtin.push(Nav { name: name.into(), path: Some(path), user: false, icon });
            }
        }
        for d in list_drives() {
            let letter = d.name.trim_end_matches('\\');
            builtin.push(Nav { name: format!("Drive {letter}"), path: Some(d.path), user: false, icon: NavIcon::Drive });
        }

        let file = dirs::config_dir().map(|c| c.join("filemanager").join("navs.json"));
        let user = file
            .as_ref()
            .and_then(|f| fs::read_to_string(f).ok())
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .map(|v| parse_user(&v))
            .unwrap_or_default();
        Self { builtin, user, file }
    }

    /// Every nav in display order: built-in first, then the user's.
    pub fn all(&self) -> Vec<Nav> {
        self.builtin.iter().chain(self.user.iter()).cloned().collect()
    }

    /// Adds a user nav for `path`. Fails if that folder already has one.
    pub fn add_user(&mut self, path: PathBuf) -> Result<(), String> {
        if self.all().iter().any(|n| n.path.as_deref() == Some(path.as_path())) {
            return Err(format!("{} is already in quick navs", path.display()));
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        self.user.push(Nav { name, path: Some(path), user: true, icon: NavIcon::Folder });
        self.save()
    }

    /// Removes the user nav at `index` (into `user`). Built-in navs cannot be removed.
    pub fn remove_user(&mut self, index: usize) -> Result<(), String> {
        if index < self.user.len() {
            self.user.remove(index);
        }
        self.save()
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(file) = &self.file else {
            return Err("no config folder available".into());
        };
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let v = Value::Array(
            self.user
                .iter()
                .map(|n| json!({ "name": n.name, "path": n.path.as_deref().map(Path::display).map(|d| d.to_string()) }))
                .collect(),
        );
        let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
        fs::write(file, text).map_err(|e| e.to_string())
    }
}

fn parse_user(v: &Value) -> Vec<Nav> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|o| {
            Some(Nav {
                name: o.get("name")?.as_str()?.to_string(),
                path: Some(PathBuf::from(o.get("path")?.as_str()?)),
                user: true,
                icon: NavIcon::Folder,
            })
        })
        .collect()
}
