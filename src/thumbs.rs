//! Previews for the UI: decoded image thumbnails (decoded on a background thread) and
//! Windows shell icons (cached per type, or per file for executables and shortcuts).

use crate::shell;
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

/// Longest side of a decoded image, in pixels. Large enough for the preview pane.
const THUMB_PX: u32 = 512;

enum Slot {
    Loading,
    Ready(TextureHandle),
    Failed,
}

pub struct Thumbs {
    ctx: Context,
    images: HashMap<PathBuf, Slot>,
    icons: HashMap<String, Option<TextureHandle>>,
    /// Icon lookups that found nothing, with when to try again (the shell can fail once, then work).
    icon_retry: HashMap<String, Instant>,
    /// Paths to decode, sent to the worker thread.
    requests: Sender<PathBuf>,
    /// Decoded images coming back from the worker thread.
    done: Receiver<(PathBuf, Option<ColorImage>)>,
}

impl Thumbs {
    pub fn new(ctx: Context) -> Self {
        let (requests, todo) = mpsc::channel::<PathBuf>();
        let (reply, done) = mpsc::channel();
        let worker_ctx = ctx.clone();
        std::thread::spawn(move || {
            for path in todo {
                let decoded = decode(&path);
                if reply.send((path, decoded)).is_err() {
                    break;
                }
                worker_ctx.request_repaint();
            }
        });
        Self { ctx, images: HashMap::new(), icons: HashMap::new(), icon_retry: HashMap::new(), requests, done }
    }

    fn drain(&mut self) {
        while let Ok((path, decoded)) = self.done.try_recv() {
            let slot = match decoded {
                Some(img) => {
                    let name = format!("thumb:{}", path.display());
                    Slot::Ready(self.ctx.load_texture(name, img, TextureOptions::LINEAR))
                }
                None => Slot::Failed,
            };
            self.images.insert(path, slot);
        }
    }

    /// Thumbnail texture for an image file. None while it is still decoding, or if it cannot be decoded.
    pub fn image(&mut self, path: &Path) -> Option<&TextureHandle> {
        self.drain();
        if !self.images.contains_key(path) {
            self.images.insert(path.to_path_buf(), Slot::Loading);
            let _ = self.requests.send(path.to_path_buf());
        }
        match self.images.get(path) {
            Some(Slot::Ready(t)) => Some(t),
            _ => None,
        }
    }

    /// True while the thumbnail for `path` is still being decoded.
    pub fn is_loading(&self, path: &Path) -> bool {
        matches!(self.images.get(path), Some(Slot::Loading))
    }

    /// The shell icon for `path`. Folders share one icon; executables and shortcuts have their
    /// own; everything else shares one icon per extension.
    pub fn icon(&mut self, path: &Path, is_dir: bool) -> Option<&TextureHandle> {
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let key = if is_dir && path.parent().is_none() {
            // A drive has its own icon; it must not stand in for ordinary folders.
            format!("drive:{}", path.display())
        } else if is_dir {
            "folder".to_string()
        } else if matches!(ext.as_str(), "exe" | "lnk" | "ico" | "scr" | "msi" | "url") {
            format!("file:{}", path.display())
        } else {
            format!("ext:{ext}")
        };
        if !self.icons.contains_key(&key) {
            if self.icon_retry.get(&key).is_some_and(|&at| Instant::now() < at) {
                return None;
            }
            match shell::icon_rgba(path) {
                Some((w, h, rgba)) => {
                    let tex = self.ctx.load_texture(
                        key.clone(),
                        ColorImage::from_rgba_unmultiplied([w, h], &rgba),
                        TextureOptions::LINEAR,
                    );
                    self.icon_retry.remove(&key);
                    self.icons.insert(key.clone(), Some(tex));
                }
                None => {
                    self.icon_retry.insert(key.clone(), Instant::now() + Duration::from_secs(2));
                    return None;
                }
            }
        }
        self.icons.get(&key).and_then(|t| t.as_ref())
    }
}

/// Decodes and shrinks an image. None if the file is not a readable image.
fn decode(path: &Path) -> Option<ColorImage> {
    let img = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let small = img.thumbnail(THUMB_PX, THUMB_PX).to_rgba8();
    let size = [small.width() as usize, small.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, small.as_raw()))
}
