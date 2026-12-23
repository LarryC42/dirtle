//! Previews for the UI: decoded image thumbnails (decoded on background threads) and
//! Windows shell icons (cached per type, or per file for executables and shortcuts).
//!
//! Both caches are bounded. A folder of thousands of photos or programs is scrolled through
//! with a few hundred pictures held, not all of them: the ones not drawn lately are dropped
//! and decoded again if they come back into view.

use crate::shell;
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Longest side of a decoded image, in pixels. Large enough for the preview pane.
const THUMB_PX: u32 = 512;
/// Decoded images kept. Past this, those not drawn in the last moment are dropped, oldest first.
const KEEP_IMAGES: usize = 256;
/// Icons kept for single files (programs, shortcuts), likewise. Icons by type are always kept.
const KEEP_FILE_ICONS: usize = 256;
/// Images waiting to be decoded. Past this the oldest request is forgotten: it was scrolled past.
const MAX_WAITING: usize = 512;
/// Anything drawn this recently is on screen, and is never dropped.
const IN_USE: Duration = Duration::from_secs(1);
/// Shell icons are fetched on the UI thread: this much time for them in each window, no more,
/// so a screen of programs fills in over a few frames and never stalls one.
const ICON_BUDGET: Duration = Duration::from_millis(10);
const ICON_WINDOW: Duration = Duration::from_millis(40);

enum Slot {
    Loading,
    /// The picture, and when it was last drawn.
    Ready(TextureHandle, Instant),
    Failed,
}

/// The images waiting to be decoded. The newest request is taken first: it is what the user
/// is looking at now.
#[derive(Default)]
struct Queue {
    waiting: Mutex<(VecDeque<PathBuf>, bool)>,
    wake: Condvar,
}

pub struct Thumbs {
    ctx: Context,
    images: HashMap<PathBuf, Slot>,
    /// Each icon, and when it was last drawn.
    icons: HashMap<String, (TextureHandle, Instant)>,
    /// Icon lookups that found nothing, with when to try again (the shell can fail once, then work).
    icon_retry: HashMap<String, Instant>,
    /// When the current window of icon fetching began, and the time spent fetching in it.
    icon_spent: (Instant, Duration),
    queue: Arc<Queue>,
    /// Decoded images coming back from the worker threads.
    done: Receiver<(PathBuf, Option<ColorImage>)>,
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        // Lets the workers go.
        self.queue.waiting.lock().unwrap().1 = true;
        self.queue.wake.notify_all();
    }
}

impl Thumbs {
    pub fn new(ctx: Context) -> Self {
        let queue = Arc::new(Queue::default());
        let (reply, done) = mpsc::channel();
        let workers = std::thread::available_parallelism().map(|c| c.get()).unwrap_or(2).clamp(1, 4);
        for _ in 0..workers {
            let (queue, reply, ctx) = (queue.clone(), reply.clone(), ctx.clone());
            std::thread::spawn(move || {
                loop {
                    let path = {
                        let mut q = queue.waiting.lock().unwrap();
                        loop {
                            if q.1 {
                                return;
                            }
                            if let Some(path) = q.0.pop_back() {
                                break path;
                            }
                            q = queue.wake.wait(q).unwrap();
                        }
                    };
                    let decoded = decode(&path);
                    if reply.send((path, decoded)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Self {
            ctx,
            images: HashMap::new(),
            icons: HashMap::new(),
            icon_retry: HashMap::new(),
            icon_spent: (Instant::now(), Duration::ZERO),
            queue,
            done,
        }
    }

    fn drain(&mut self) {
        let mut added = false;
        while let Ok((path, decoded)) = self.done.try_recv() {
            let slot = match decoded {
                Some(img) => {
                    let name = format!("thumb:{}", path.display());
                    added = true;
                    Slot::Ready(self.ctx.load_texture(name, img, TextureOptions::LINEAR), Instant::now())
                }
                None => Slot::Failed,
            };
            self.images.insert(path, slot);
        }
        if added {
            self.trim_images();
        }
    }

    /// Drops the pictures drawn longest ago, once there are more than are worth keeping.
    fn trim_images(&mut self) {
        let ready = self.images.values().filter(|s| matches!(s, Slot::Ready(..))).count();
        if ready <= KEEP_IMAGES {
            return;
        }
        let now = Instant::now();
        let mut idle: Vec<(Instant, PathBuf)> = self
            .images
            .iter()
            .filter_map(|(path, slot)| match slot {
                Slot::Ready(_, used) if now.duration_since(*used) > IN_USE => Some((*used, path.clone())),
                _ => None,
            })
            .collect();
        idle.sort();
        for (_, path) in idle.into_iter().take(ready - KEEP_IMAGES) {
            self.images.remove(&path);
        }
    }

    /// Thumbnail texture for an image file. None while it is still decoding, or if it cannot be decoded.
    pub fn image(&mut self, path: &Path) -> Option<&TextureHandle> {
        self.drain();
        match self.images.get_mut(path) {
            Some(Slot::Ready(_, used)) => *used = Instant::now(),
            Some(_) => {}
            None => {
                self.images.insert(path.to_path_buf(), Slot::Loading);
                let forgotten = {
                    let mut q = self.queue.waiting.lock().unwrap();
                    q.0.push_back(path.to_path_buf());
                    if q.0.len() > MAX_WAITING { q.0.pop_front() } else { None }
                };
                self.queue.wake.notify_one();
                // Asked for again if it is ever drawn again.
                if let Some(old) = forgotten {
                    self.images.remove(&old);
                }
            }
        }
        match self.images.get(path) {
            Some(Slot::Ready(t, _)) => Some(t),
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
        let now = Instant::now();
        if let Some((_, used)) = self.icons.get_mut(&key) {
            *used = now;
        } else {
            if self.icon_retry.get(&key).is_some_and(|&at| now < at) {
                return None;
            }
            if now.duration_since(self.icon_spent.0) > ICON_WINDOW {
                self.icon_spent = (now, Duration::ZERO);
            }
            if self.icon_spent.1 >= ICON_BUDGET {
                // Enough for this frame: the caller draws its stand-in, and the next frame goes on.
                self.ctx.request_repaint();
                return None;
            }
            let fetched = shell::icon_rgba(path);
            self.icon_spent.1 += now.elapsed();
            match fetched {
                Some((w, h, rgba)) => {
                    let tex = self.ctx.load_texture(
                        key.clone(),
                        ColorImage::from_rgba_unmultiplied([w, h], &rgba),
                        TextureOptions::LINEAR,
                    );
                    self.icon_retry.remove(&key);
                    self.icons.insert(key.clone(), (tex, now));
                    if key.starts_with("file:") {
                        self.trim_file_icons();
                    }
                }
                None => {
                    self.icon_retry.insert(key, now + Duration::from_secs(2));
                    return None;
                }
            }
        }
        self.icons.get(&key).map(|(tex, _)| tex)
    }

    /// Drops the single-file icons drawn longest ago, once there are more than are worth keeping.
    fn trim_file_icons(&mut self) {
        let held = self.icons.keys().filter(|k| k.starts_with("file:")).count();
        if held <= KEEP_FILE_ICONS {
            return;
        }
        let now = Instant::now();
        let mut idle: Vec<(Instant, String)> = self
            .icons
            .iter()
            .filter(|(key, (_, used))| key.starts_with("file:") && now.duration_since(*used) > IN_USE)
            .map(|(key, (_, used))| (*used, key.clone()))
            .collect();
        idle.sort();
        for (_, key) in idle.into_iter().take(held - KEEP_FILE_ICONS) {
            self.icons.remove(&key);
        }
    }
}

/// Decodes and shrinks an image, turned the way its camera says it was held. None if the file
/// is not a readable image.
fn decode(path: &Path) -> Option<ColorImage> {
    use image::ImageDecoder;
    let mut decoder = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let turn = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let img = image::DynamicImage::from_decoder(decoder).ok()?;
    // Shrunk first, then turned: turning the small picture is far less work.
    let mut small = img.thumbnail(THUMB_PX, THUMB_PX);
    small.apply_orientation(turn);
    let small = small.to_rgba8();
    let size = [small.width() as usize, small.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, small.as_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_an_image_and_refuses_what_is_not_one() {
        let dir = std::env::temp_dir().join(format!("dirtle-thumbs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wide = dir.join("wide.png");
        image::RgbaImage::from_pixel(1200, 300, image::Rgba([10, 20, 30, 255])).save(&wide).unwrap();
        let got = decode(&wide).expect("a png decodes");
        assert_eq!(got.resolution(), [THUMB_PX as usize, THUMB_PX as usize / 4], "shrunk to fit, keeping its shape");
        let junk = dir.join("junk.png");
        std::fs::write(&junk, b"not a picture").unwrap();
        assert!(decode(&junk).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
