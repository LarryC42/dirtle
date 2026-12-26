//! "Share to" for a file, on the shared `kit-handoff` contract: what the file
//! is follows from its extension, and the picker offers the apps that take it.
//! Dirtle only sends; it has nothing to receive.

use kit_shell::handoff::PayloadKind;
use kit_shell::handoff::registry::classify_extension;
use kit_shell::handoff::transport::{self, OutboundRequest};
use kit_shell::share::{ShareChoice, ShareModal, ShareOption};
use std::path::{Path, PathBuf};

const APP: &str = "dirtle";
/// The file is read on the window's thread, so very large ones are refused.
const LARGEST: u64 = 512 * 1024 * 1024;

#[derive(Default)]
pub struct Sharing {
    modal: ShareModal,
    path: PathBuf,
}

/// Pictures that are turned into PNG before they are sent.
fn converted(ext: &str) -> bool {
    matches!(ext, "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "ico")
}

/// What a file can be sent as. Only names that are what they say: a `.stl`
/// is not sent as OBJ, nor an `.mp3` as WAV.
pub fn kind_of(path: &Path) -> Option<(PayloadKind, &'static str)> {
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    let (kind, format) = classify_extension(&ext)?;
    let exact = match format {
        "png" => ext == "png" || converted(&ext),
        "markdown" => matches!(ext.as_str(), "md" | "markdown" | "mdown" | "mkd"),
        "html" => matches!(ext.as_str(), "html" | "htm"),
        "diff" => matches!(ext.as_str(), "diff" | "patch"),
        "dot" => matches!(ext.as_str(), "gv" | "dot"),
        "srt" => ext == "srt",
        "glb" => ext == "glb",
        "utf-8" => true,
        other => ext == other,
    };
    exact.then_some((kind, format))
}

fn read(path: &Path, format: &str) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > LARGEST {
        return Err("The file is too large to share.".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if format == "png" && converted(&ext) {
        let picture = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
        let mut png = std::io::Cursor::new(Vec::new());
        picture
            .write_to(&mut png, image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        return Ok(png.into_inner());
    }
    if format == "utf-8" && std::str::from_utf8(&bytes).is_err() {
        return Err("The file is not UTF-8 text.".into());
    }
    Ok(bytes)
}

impl Sharing {
    pub fn is_open(&self) -> bool {
        self.modal.open
    }

    /// Opens the picker for `path`.
    pub fn open(&mut self, path: PathBuf) {
        let Some((kind, format)) = kind_of(&path) else {
            return;
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.modal
            .open_with(name, vec![ShareOption::new(kind, format, None)]);
        self.path = path;
    }

    /// Draws the picker. Gives a message and whether it is an error.
    pub fn show(&mut self, ctx: &eframe::egui::Context) -> Option<(String, bool)> {
        let ShareChoice::SendTo {
            kind,
            format,
            receiver,
            ..
        } = self.modal.show(ctx, APP, None)?
        else {
            return None;
        };
        let title = self.modal.item_title.clone();
        let sent = read(&self.path, &format).and_then(|bytes| {
            let request = OutboundRequest {
                sender: APP.into(),
                receiver,
                payload_kind: kind,
                asset_name: transport::default_asset_name(kind, &format),
                payload_format: format,
                bytes,
                title: title.clone(),
                return_context: None,
            };
            transport::stage_and_deliver(&request, true)
        });
        Some(match sent {
            Ok(outcome) => (outcome.status_line(&title), false),
            Err(e) => (format!("Share failed: {e}"), true),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_that_are_what_they_say_are_offered() {
        let format = |name: &str| kind_of(Path::new(name)).map(|(_, f)| f);
        assert_eq!(format("a.JPG"), Some("png"));
        assert_eq!(format("a.md"), Some("markdown"));
        assert_eq!(format("a.rs"), Some("utf-8"));
        assert_eq!(format("a.mp3"), None);
        assert_eq!(format("a.stl"), None);
        assert_eq!(format("a.exe"), None);
    }
}
