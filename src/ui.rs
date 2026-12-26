//! egui front end. It only draws `Explorer` state and turns user input into `Action`s.

use crate::explorer::{self, fmt_size, squarify, Action, Explorer, Rect2, SortKey, ViewMode, Visibility};
use crate::about::{self, AboutEvent};
use crate::dnd::{self, Mode, Payload};
use crate::icons::{self, Icon, draw_icon, draw_nav_icon};
use crate::help::Help;
use crate::theme;
use crate::thumbs::Thumbs;
use kit_shell::radial::{self, Outcome};
use kit_shell::titlebar::{command_for, WindowAction};
use crate::navs::{Nav, NavStore};
use std::path::{Path, PathBuf};
use eframe::egui::{self, Align2, Key, Modifiers, RichText};
use egui_extras::{Column, TableBuilder};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

const ROW_H: f32 = 22.0;
/// Rows moved by PageUp / PageDown.
const PAGE_ROWS: isize = 20;

enum Prompt {
    None,
    /// Ctrl+N: pick folder or file and a name.
    NewItem { is_dir: bool, name: String },
    Rename(PathBuf, String),
    /// Asks before deleting one file from the ring of files: its path and size.
    Remove(PathBuf, u64),
}

/// Somewhere a drag can be dropped. Each is recorded with its rectangle as it is drawn.
#[derive(Clone, PartialEq)]
enum Zone {
    /// A folder: a row or tile, a quick nav, a drive, or the folder the list is showing.
    Dir(PathBuf),
    Tab(usize),
}

/// A drag that began on a row of this window.
struct Drag {
    paths: Vec<PathBuf>,
    /// Dragged with the right button: ask move or copy at the drop.
    right: bool,
}

/// The choice put up when a right-button drag is dropped.
struct DropMenu {
    at: egui::Pos2,
    paths: Vec<PathBuf>,
    dest: PathBuf,
}

/// A row reports the start of a drag through the context's memory, with this.
#[derive(Clone)]
#[derive(Default)]
struct DragStart(PathBuf, bool);

fn zones_id() -> egui::Id {
    egui::Id::unique("dirtle drop zones")
}

fn drag_start_id() -> egui::Id {
    egui::Id::unique("dirtle drag start")
}

/// Records a place a drag can be dropped. Later calls lie on top of earlier ones.
fn drop_zone(ctx: &egui::Context, rect: egui::Rect, zone: Zone) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Vec<(egui::Rect, Zone)>>(zones_id()).push((rect, zone)));
}

/// Call for a row or tile that can be dragged: notes a drag starting on it, with either button.
fn drag_source(resp: &egui::Response, path: &Path) {
    for (button, right) in [(egui::PointerButton::Primary, false), (egui::PointerButton::Secondary, true)] {
        if resp.drag_started_by(button) {
            resp.ctx.data_mut(|d| d.insert_temp(drag_start_id(), DragStart(path.to_path_buf(), right)));
        }
    }
}

/// The pictures the by-type view can draw.
/// The three ways of looking at every file below a folder.
#[derive(Clone, Copy, PartialEq)]
enum Space {
    Type,
    Size,
    Date,
}

#[derive(Clone, Copy, PartialEq)]
enum TypesLook {
    /// Single files on a turning ring, whatever their type.
    Files,
    Sunburst,
    Bubbles,
    City,
}

/// How long ago, in words.
fn age_text(secs: u64) -> String {
    match secs {
        0..90 => "just now".into(),
        90..5400 => format!("{} minutes ago", (secs + 30) / 60),
        5400..129_600 => format!("{} hours ago", (secs + 1800) / 3600),
        _ => format!("{} days ago", (secs + 43_200) / 86_400),
    }
}

/// The last part of a path, for messages.
fn short_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

fn count_label(paths: &[PathBuf]) -> String {
    match paths {
        [one] => short_name(one),
        many => format!("{} items", many.len()),
    }
}

pub struct Gui {
    ex: Arc<Mutex<Explorer>>,
    /// Drag and drop with other programs; set once the window exists.
    hub: Option<dnd::Hub>,
    hub_tries: u8,
    drag: Option<Drag>,
    /// The drop zone under a drag, and since when: holding there opens it.
    spring: Option<(Zone, Instant)>,
    drop_menu: Option<DropMenu>,
    prompt: Prompt,
    filter_edit: String,
    /// The tab and folder last shown, to notice navigation; and whether the filter text is
    /// waiting to be selected because of it.
    last_place: Option<(usize, Option<PathBuf>)>,
    select_filter: bool,
    /// Set by keyboard moves so the table scrolls the focused row into view.
    scroll_to_focus: bool,
    /// The "Share to" picker.
    share: crate::share::Sharing,
    /// Where the right-click dial is open (screen position), if it is.
    radial: Option<egui::Pos2>,
    /// What the dial offers, read again each time it opens.
    menu_config: crate::menu::Config,
    /// The window's handle, once known.
    hwnd: isize,
    #[cfg(windows)]
    native: Option<Native>,
    /// Each tab's rectangle as last drawn, for hover.
    tab_rects: Vec<egui::Rect>,
    /// The app logo, for the title bar and the About box.
    logo: egui::TextureHandle,
    about: bool,
    /// The About box's pictures, loaded when it first opens.
    about_art: Option<about::Art>,
    help: Help,
    /// Folder and focused row as last drawn; a change scrolls the focused row into view.
    last_focus: Option<(Option<PathBuf>, Option<usize>)>,
    toast: Option<(String, bool, Instant)>,
    /// The large preview pane beside the list.
    preview: bool,
    navs: NavStore,
    /// The quick-navs panel on the left.
    navs_open: bool,
    nav_filter: String,
    /// Index into the visible (filtered) nav list.
    nav_focus: Option<usize>,
    /// True when the nav filter has focus (Tab switches between the two filters).
    nav_focused: bool,
    nav_scroll: bool,
    thumbs: Thumbs,
    /// Columns in the large-icon grid as last drawn (Up/Down step by this much there).
    icon_cols: usize,
    blocks: crate::blocks::State,
    /// The by-type view: its city, and the files chosen in its list.
    types_city: crate::blocks::State,
    cone: crate::cone::State,
    types_was_scanning: bool,
    /// Which picture the by-type view draws.
    types_look: TypesLook,
    types_round: crate::sunburst::State,
    /// The extension the keyboard is on in Files by type.
    types_cursor: Option<String>,
    /// The ring of single files: its order, the files in that order, and what they were made from.
    files_rank: crate::types::Rank,
    files: Vec<std::sync::Arc<crate::types::TypeFile>>,
    files_from: Option<(u64, crate::types::Rank)>,
    ring: crate::carousel::State,
    /// Test switch: put up the delete question for the first file.
    ring_ask_test: bool,
    /// The by-type picture last used, to come back to.
    types_last: TypesLook,
    type_sel: std::collections::BTreeSet<PathBuf>,
    type_anchor: Option<usize>,
}

/// Opens the window. `ex` may also be driven by the MCP server on another thread.
/// The app icon, decoded from dirtle.ico (the same file the executable embeds).
fn app_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(include_bytes!("../dirtle.ico")).ok()?.to_rgba8();
    Some(egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() })
}

pub fn run(ex: Arc<Mutex<Explorer>>) -> eframe::Result {
    let icon = app_icon();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1100.0, 700.0])
        .with_title("Dirtle")
        .with_decorations(false);
    if let Some(icon) = icon.clone() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        "Dirtle",
        options,
        Box::new(move |cc| {
            // Lets `file://` image URIs load and decode (thumbnails in the preview pane).
            egui_extras::install_image_loaders(&cc.egui_ctx);
            theme::apply(&cc.egui_ctx);
            // Testing aid: DIRTLE_OPEN=about starts with the About box showing.
            let start_overlay = std::env::var("DIRTLE_OPEN").unwrap_or_default();
            // The logo for the title bar and the About box.
            let logo = match &icon {
                Some(i) => cc.egui_ctx.load_texture(
                    "dirtle-logo",
                    egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba),
                    egui::TextureOptions::LINEAR,
                ),
                None => cc.egui_ctx.load_texture("dirtle-logo", egui::ColorImage::example(), Default::default()),
            };
            Ok(Box::new(Gui {
                ex,
                // Testing aid: DIRTLE_OPEN=new starts with the New dialog showing.
                prompt: if start_overlay == "new" { Prompt::NewItem { is_dir: true, name: "New folder".into() } } else { Prompt::None },
                filter_edit: String::new(),
                last_place: None,
                select_filter: false,
                scroll_to_focus: false,
                last_focus: None,
                share: Default::default(),
                radial: None,
                menu_config: crate::menu::load().0,
                hwnd: 0,
                #[cfg(windows)]
                native: None,
                tab_rects: Vec::new(),
                logo,
                hub: None,
                hub_tries: 0,
                drag: None,
                spring: None,
                drop_menu: None,
                about: start_overlay == "about",
                about_art: None,
                help: {
                    // Testing aid: DIRTLE_OPEN=help or help:<topic> starts with Help showing.
                    let mut help = Help::new();
                    if let Some(topic) = start_overlay.strip_prefix("help") {
                        help.open_at(topic.trim_start_matches(':'));
                    }
                    help
                },
                toast: None,
                preview: true,
                navs: NavStore::load(),
                navs_open: true,
                nav_filter: String::new(),
                nav_focus: Some(0),
                nav_focused: false,
                nav_scroll: false,
                thumbs: Thumbs::new(cc.egui_ctx.clone()),
                icon_cols: 1,
                blocks: Default::default(),
                types_city: Default::default(),
                cone: Default::default(),
                types_was_scanning: false,
                types_look: match start_overlay.as_str() {
                    "types:city" => TypesLook::City,
                    "types:files" | "types:newest" | "types:ask" => TypesLook::Files,
                    "types:bubbles" => TypesLook::Bubbles,
                    _ => TypesLook::Sunburst,
                },
                types_round: Default::default(),
                types_cursor: None,
                files_rank: if start_overlay == "types:newest" { crate::types::Rank::Newest } else { crate::types::Rank::Biggest },
                ring_ask_test: start_overlay == "types:ask",
                types_last: TypesLook::Sunburst,
                files: Vec::new(),
                files_from: None,
                ring: Default::default(),
                type_sel: Default::default(),
                type_anchor: None,
            }))
        }),
    )
}

fn filter_id() -> egui::Id {
    egui::Id::unique("filter-box")
}

fn nav_filter_id() -> egui::Id {
    egui::Id::unique("nav-filter-box")
}

/// Puts the caret at the end of a text box. Focusing a box otherwise selects all of its text,
/// so the next keystroke would replace the whole filter.
fn select_all_text(ctx: &egui::Context, id: egui::Id, len: usize) {
    if let Some(mut state) = egui::TextEdit::load_state(ctx, id) {
        let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(len));
        state.cursor.set_char_range(Some(all));
        state.store(ctx, id);
    }
}

/// Whether the filter text is meant as a path: it has a separator or a drive.
fn looks_like_path(text: &str) -> bool {
    text.contains('\\') || text.contains('/') || text.contains(':')
}

/// A path typed as `C:\...` or starting with a separator.
fn is_absolute(text: &str) -> bool {
    text.len() >= 2 && text.as_bytes()[1] == b':' || text.starts_with('\\') || text.starts_with('/')
}

/// Walks a typed path from `base` one folder at a time. Returns the deepest folder that exists
/// and the part that did not match (empty when all of it did). `..` goes up, `.` stays.
fn resolve_typed_path(base: &Path, text: &str) -> (PathBuf, String) {
    let norm = text.replace('/', "\\");
    let mut segs: Vec<&str> = norm.split('\\').filter(|s| !s.is_empty()).collect();
    let mut cur: PathBuf = if text.len() >= 2 && text.as_bytes()[1] == b':' {
        let drive = segs.remove(0);
        PathBuf::from(format!("{drive}\\"))
    } else if is_absolute(text) {
        base.ancestors().last().map(Path::to_path_buf).unwrap_or_else(|| base.to_path_buf())
    } else {
        base.to_path_buf()
    };
    let mut i = 0;
    while i < segs.len() {
        let next = match segs[i] {
            "." => cur.clone(),
            ".." => cur.parent().map(Path::to_path_buf).unwrap_or_else(|| cur.clone()),
            s => cur.join(s),
        };
        if !matches!(segs[i], "." | "..") && !next.is_dir() {
            break;
        }
        cur = next;
        i += 1;
    }
    (cur, segs[i..].join("\\"))
}

fn fmt_time(t: Option<SystemTime>) -> String {
    t.map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

fn type_label(e: &explorer::Entry) -> String {
    if e.is_parent {
        String::new()
    } else if e.is_dir {
        "Folder".into()
    } else if e.ext.is_empty() {
        "File".into()
    } else {
        format!("{} file", e.ext.to_uppercase())
    }
}

/// Stable pastel-ish colour per name, so the same item keeps its colour.
fn tile_color(name: &str, is_dir: bool) -> egui::Color32 {
    let h = name.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    let hue = (h % 360) as f32 / 360.0;
    hsv(hue, 0.45, if is_dir { 0.50 } else { 0.38 })
}

fn hsv(h: f32, s: f32, v: f32) -> egui::Color32 {
    let i = (h * 6.0).floor();
    let f = h * 6.0 - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    let (r, g, b) = match (i as i32) % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    egui::Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

/// A window control, drawn as Windows draws its own: `rect` is the whole button, flush with the
/// window's edge, and Close turns red under the pointer.
fn window_button(ui: &mut egui::Ui, rect: egui::Rect, icon: Icon, tip: &str, danger: bool) -> egui::Response {
    let resp = ui.interact(rect, ui.scope_id().with(("window button", tip)), egui::Sense::click());
    let visuals = ui.visuals();
    let mut color = visuals.text_color();
    // The title bar's own clip stops short of the window's edge; these buttons reach it.
    let p = ui.painter().with_clip_rect(rect);
    if resp.is_pointer_button_down_on() || resp.hovered() {
        if danger {
            let red = if resp.is_pointer_button_down_on() { egui::Color32::from_rgb(148, 20, 28) } else { egui::Color32::from_rgb(196, 43, 28) };
            p.rect_filled(rect, 0.0, red);
            color = egui::Color32::WHITE;
        } else {
            p.rect_filled(rect, 0.0, egui::Color32::from_white_alpha(if resp.is_pointer_button_down_on() { 14 } else { 22 }));
        }
    }
    icons::window_glyph(&p, egui::Rect::from_center_size(rect.center(), egui::vec2(10.0, 10.0)), icon, color);
    resp.on_hover_text(tip)
}

/// A drawn icon button with a rich tooltip: the name in bold and its shortcut underneath.
/// Disabled buttons stay hoverable so the tooltip still explains them.
fn icon_button(ui: &mut egui::Ui, icon: Icon, tip: &str, keys: &str, enabled: bool, active: bool) -> egui::Response {
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(30.0, 28.0), sense);
    if ui.is_rect_visible(rect) {
        let visuals = ui.visuals();
        let p = ui.painter();
        if active {
            p.rect_filled(rect, 6.0, visuals.selection.bg_fill);
            p.rect_stroke(rect, 6.0, egui::Stroke::new(1.0, theme::ACCENT.gamma_multiply(0.6)), egui::StrokeKind::Inside);
        } else if enabled && resp.hovered() {
            p.rect_filled(rect, 6.0, visuals.widgets.hovered.weak_bg_fill);
        }
        let color = if enabled { visuals.text_color() } else { visuals.weak_text_color().gamma_multiply(0.9) };
        // The art lifts a little under the pointer.
        let size = if enabled && resp.hovered() && !resp.is_pointer_button_down_on() { 21.0 } else { 20.0 };
        draw_icon(p, egui::Rect::from_center_size(rect.center(), egui::vec2(size, size)), icon, color, enabled);
    }
    resp.on_hover_ui(|ui| {
        ui.strong(tip);
        if !keys.is_empty() {
            ui.weak(format!("Shortcut: {keys}"));
        }
    })
}

/// Target index for a list movement key (arrows, Home/End, PageUp/PageDown), or None.
/// Shift is accepted too, so callers can extend a selection with the same keys.
fn list_move(ctx: &egui::Context, base: isize, len: usize, cols: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let last = len as isize - 1;
    // In a grid, Up/Down step a whole row and Left/Right step one tile.
    let cols = cols.max(1) as isize;
    ctx.input_mut(|i| {
        let mut key = |k: Key| i.consume_key(Modifiers::NONE, k) || i.consume_key(Modifiers::SHIFT, k);
        let target = if key(Key::Home) {
            0
        } else if key(Key::End) {
            last
        } else if key(Key::ArrowDown) {
            (base + cols).min(last)
        } else if key(Key::ArrowUp) {
            (base - cols).max(0)
        } else if cols > 1 && key(Key::ArrowRight) {
            (base + 1).min(last)
        } else if cols > 1 && key(Key::ArrowLeft) {
            (base - 1).max(0)
        } else if key(Key::PageDown) {
            (base + PAGE_ROWS).min(last)
        } else if key(Key::PageUp) {
            (base - PAGE_ROWS).max(0)
        } else {
            return None;
        };
        Some(target as usize)
    })
}

/// One quick-nav row: icon, then name. Highlighted when it has the focus.
fn nav_row(ui: &mut egui::Ui, nav: &Nav, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let visuals = ui.visuals();
        let p = ui.painter();
        if selected {
            p.rect_filled(rect, 4.0, visuals.selection.bg_fill);
        } else if resp.hovered() {
            p.rect_filled(rect, 4.0, visuals.widgets.hovered.weak_bg_fill);
        }
        let color = visuals.text_color();
        let icon = egui::Rect::from_center_size(egui::pos2(rect.left() + 13.0, rect.center().y), egui::vec2(18.0, 18.0));
        draw_nav_icon(p, icon, nav.icon, color);
        p.text(
            egui::pos2(rect.left() + 30.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            &nav.name,
            egui::FontId::proportional(14.0),
            color,
        );
    }
    resp
}

/// Indices into `all` whose names contain `query` (case ignored).
fn visible_navs(all: &[Nav], query: &str) -> Vec<usize> {
    let q = query.to_lowercase();
    (0..all.len()).filter(|&i| q.is_empty() || all[i].name.to_lowercase().contains(&q)).collect()
}

const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "bmp", "webp"];

/// Colour family for an extension, used for the file-type icon.
fn category(e: &explorer::Entry) -> (&'static str, egui::Color32) {
    if e.is_dir {
        return ("Folder", egui::Color32::from_rgb(230, 178, 60));
    }
    let x = e.ext.as_str();
    let c = |r, g, b| egui::Color32::from_rgb(r, g, b);
    match x {
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "ico" | "tif" | "tiff" | "svg" => ("IMG", c(70, 150, 220)),
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" => ("VID", c(150, 90, 200)),
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" => ("AUD", c(200, 90, 150)),
        "zip" | "7z" | "rar" | "tar" | "gz" => ("ZIP", c(140, 110, 70)),
        "rs" | "py" | "js" | "ts" | "c" | "h" | "cpp" | "cs" | "java" | "go" | "html" | "css" | "json" | "toml" | "md" | "txt" => {
            ("TXT", c(90, 150, 110))
        }
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" => ("DOC", c(200, 70, 60)),
        _ => ("FILE", c(120, 130, 145)),
    }
}

/// Big icon for a folder or file: a folder shape, or a page with an extension band.
fn draw_big_icon(p: &egui::Painter, r: egui::Rect, e: &explorer::Entry) {
    let (label, color) = category(e);
    let pt = |x: f32, y: f32| r.min + egui::vec2(x * r.width(), y * r.height());
    if e.is_dir {
        p.rect_filled(egui::Rect::from_min_max(pt(0.12, 0.22), pt(0.46, 0.36)), 4.0, color);
        p.rect_filled(egui::Rect::from_min_max(pt(0.12, 0.28), pt(0.88, 0.8)), 4.0, color);
        return;
    }
    let page = egui::Rect::from_min_max(pt(0.24, 0.06), pt(0.76, 0.94));
    p.rect_filled(page, 3.0, egui::Color32::from_gray(245));
    p.rect_stroke(page, 3.0, egui::Stroke::new(1.5, color), egui::StrokeKind::Inside);
    let band = egui::Rect::from_min_max(pt(0.24, 0.62), pt(0.76, 0.84));
    p.rect_filled(band, 0.0, color);
    let text = if e.ext.is_empty() { label.to_string() } else { e.ext.to_uppercase() };
    p.text(
        band.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional((r.width() * 0.12).clamp(9.0, 22.0)),
        egui::Color32::WHITE,
    );
}

/// The preview pane: a thumbnail for images, the file's own icon otherwise, then the details.
fn draw_preview(ui: &mut egui::Ui, ex: &Explorer, thumbs: &mut Thumbs) {
    let t = ex.active_tab();
    let Some(e) = t.focus.and_then(|vi| t.view.get(vi)).map(|&ei| &t.entries[ei]) else {
        ui.label("Nothing selected.");
        return;
    };
    let width = ui.available_width();
    let area_h = (width * 0.9).clamp(160.0, 360.0);
    let is_image = !e.is_dir && IMAGE_EXTS.contains(&e.ext.as_str());
    let picture = if is_image { thumbs.image(&e.path).cloned() } else { None };
    let loading = is_image && picture.is_none() && thumbs.is_loading(&e.path);
    let (area, _) = ui.allocate_exact_size(egui::vec2(width, area_h), egui::Sense::hover());
    let painter = ui.painter_at(area);
    if let Some(tex) = picture {
        let s = tex.resolution_vec2();
        let f = (width / s.x).min(area_h / s.y);
        painter.image(tex.id(), egui::Rect::from_center_size(area.center(), s * f), full_uv(), egui::Color32::WHITE);
    } else {
        // Other files, and images still decoding, show the file's own shell icon.
        let side = width.min(area_h) * 0.7;
        let r = egui::Rect::from_center_size(area.center(), egui::vec2(side, side));
        match thumbs.icon(&e.path, e.is_dir).cloned() {
            Some(tex) => {
                painter.image(tex.id(), r, full_uv(), egui::Color32::WHITE);
            }
            None => draw_big_icon(&painter, r, e),
        }
        if loading {
            painter.text(
                area.center_bottom() - egui::vec2(0.0, 12.0),
                egui::Align2::CENTER_CENTER,
                "Loading preview…",
                egui::FontId::proportional(13.0),
                egui::Color32::GRAY,
            );
        }
    }

    ui.add_space(8.0);
    if e.is_parent {
        ui.strong("Parent folder");
        return;
    }
    ui.add(egui::Label::new(RichText::new(&e.name).strong().size(15.0)).wrap().selectable(false));
    ui.label(type_label(e));
    let sizes = ex.sizes.lock().unwrap();
    let size = match (e.is_dir, sizes.get(&e.path)) {
        (false, _) => fmt_size(e.size),
        (true, Some(&s)) => fmt_size(s),
        (true, None) => "measuring…".into(),
    };
    drop(sizes);
    ui.label(format!("Size: {size}"));
    ui.label(format!("Modified: {}", fmt_time(e.modified)));
    ui.add_space(4.0);
    ui.add(egui::Label::new(RichText::new(e.path.display().to_string()).weak().small()).wrap().selectable(false));
}

/// UV rectangle covering a whole texture.
fn full_uv() -> egui::Rect {
    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0))
}

/// Colour of a drive's usage bar: green when mostly empty, red when nearly full.
fn usage_color(used: f32) -> egui::Color32 {
    if used < 0.5 {
        egui::Color32::from_rgb(70, 170, 90)
    } else if used < 0.75 {
        egui::Color32::from_rgb(60, 130, 220)
    } else if used < 0.9 {
        egui::Color32::from_rgb(230, 190, 50)
    } else {
        egui::Color32::from_rgb(220, 60, 60)
    }
}

/// The window has no frame of its own, so its edges and corners are made draggable here:
/// a thin band along each side, and a larger square at each corner.
fn resize_edges(ctx: &egui::Context) {
    use egui::{CursorIcon as C, ResizeDirection as D};
    let (maximised, fullscreen) = ctx.input(|i| (i.viewport().maximized.unwrap_or(false), i.viewport().fullscreen.unwrap_or(false)));
    if maximised || fullscreen {
        return;
    }
    const EDGE: f32 = 5.0;
    const CORNER: f32 = 14.0;
    let r = ctx.content_rect();
    let (x0, x1, x2, x3) = (r.left(), r.left() + CORNER, r.right() - CORNER, r.right());
    let (y0, y1, y2, y3) = (r.top(), r.top() + CORNER, r.bottom() - CORNER, r.bottom());
    let band = |ax: f32, ay: f32, bx: f32, by: f32| egui::Rect::from_min_max(egui::pos2(ax, ay), egui::pos2(bx, by));
    // Corners last, so they lie over the ends of the sides.
    let grips = [
        ("n", band(x1, y0, x2, y0 + EDGE), D::North, C::ResizeVertical),
        ("s", band(x1, y3 - EDGE, x2, y3), D::South, C::ResizeVertical),
        ("w", band(x0, y1, x0 + EDGE, y2), D::West, C::ResizeHorizontal),
        ("e", band(x3 - EDGE, y1, x3, y2), D::East, C::ResizeHorizontal),
        ("nw", band(x0, y0, x1, y0 + EDGE), D::NorthWest, C::ResizeNwSe),
        ("nw2", band(x0, y0, x0 + EDGE, y1), D::NorthWest, C::ResizeNwSe),
        ("ne", band(x2, y0, x3, y0 + EDGE), D::NorthEast, C::ResizeNeSw),
        ("ne2", band(x3 - EDGE, y0, x3, y1), D::NorthEast, C::ResizeNeSw),
        ("sw", band(x0, y3 - EDGE, x1, y3), D::SouthWest, C::ResizeNeSw),
        ("sw2", band(x0, y2, x0 + EDGE, y3), D::SouthWest, C::ResizeNeSw),
        ("se", band(x2, y2, x3, y3), D::SouthEast, C::ResizeNwSe),
    ];
    for (name, rect, direction, cursor) in grips {
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            continue;
        }
        egui::Area::new(egui::Id::unique(("dirtle resize", name))).fixed_pos(rect.min).order(egui::Order::Foreground).show(ctx, |ui| {
            let (_, resp) = ui.allocate_exact_size(rect.size(), egui::Sense::drag());
            if resp.hovered() || resp.dragged() {
                ctx.set_cursor_icon(cursor);
            }
            if resp.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
            }
        });
    }
}

/// A drive's space, asked for at most every two seconds. The drive list is drawn on every
/// frame, and the question can take a long time on a drive that is not answering.
fn drive_space(root: &Path) -> Option<explorer::DriveSpace> {
    type Seen = std::collections::HashMap<PathBuf, (Instant, Option<explorer::DriveSpace>)>;
    static SEEN: std::sync::LazyLock<Mutex<Seen>> = std::sync::LazyLock::new(Default::default);
    let mut seen = SEEN.lock().unwrap();
    match seen.get(root) {
        Some((at, space)) if at.elapsed() < Duration::from_secs(2) => *space,
        _ => {
            let space = explorer::drive_space(root);
            seen.insert(root.to_path_buf(), (Instant::now(), space));
            space
        }
    }
}

/// This PC: one card per drive, with a bar for how full it is and its size and free space.
fn draw_drives(ui: &mut egui::Ui, t: &explorer::Tab, out: &mut Vec<Action>, mods: Modifiers) {
    if t.view.is_empty() {
        ui.label("No drives found.");
        return;
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for (vi, &ei) in t.view.iter().enumerate() {
            let e = &t.entries[ei];
            let space = drive_space(&e.path);
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 64.0), egui::Sense::click());
            drop_zone(ui.ctx(), rect, Zone::Dir(e.path.clone()));
            if ui.is_rect_visible(rect) {
                let (sel_bg, hover_bg, text, track) = {
                    let v = ui.visuals();
                    (v.selection.bg_fill, v.widgets.hovered.weak_bg_fill, v.text_color(), v.extreme_bg_color)
                };
                let selected = t.selected.contains(&e.path);
                let p = ui.painter();
                if selected {
                    p.rect_filled(rect, 6.0, sel_bg);
                } else if resp.hovered() {
                    p.rect_filled(rect, 6.0, hover_bg);
                }
                p.text(
                    rect.left_top() + egui::vec2(12.0, 8.0),
                    Align2::LEFT_TOP,
                    &e.name,
                    egui::FontId::proportional(15.0),
                    text,
                );
                let bar = egui::Rect::from_min_size(
                    rect.left_top() + egui::vec2(12.0, 34.0),
                    egui::vec2(rect.width() - 24.0, 14.0),
                );
                p.rect_filled(bar, 3.0, track);
                match space {
                    Some(s) if s.total > 0 => {
                        let used = 1.0 - s.free as f32 / s.total as f32;
                        let fill = egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * used, bar.height()));
                        p.rect_filled(fill, 3.0, usage_color(used));
                        p.text(
                            rect.right_top() + egui::vec2(-12.0, 8.0),
                            Align2::RIGHT_TOP,
                            format!("{} free of {}", fmt_size(s.free), fmt_size(s.total)),
                            egui::FontId::proportional(13.0),
                            text,
                        );
                    }
                    _ => {
                        p.text(
                            rect.right_top() + egui::vec2(-12.0, 8.0),
                            Align2::RIGHT_TOP,
                            "Not ready",
                            egui::FontId::proportional(13.0),
                            text,
                        );
                    }
                }
            }
            if resp.double_clicked() {
                out.push(Action::Open(e.path.clone()));
            } else if resp.clicked() {
                out.push(Action::SelectRow { index: vi, ctrl: mods.ctrl, shift: mods.shift });
            }
        }
    });
}

/// Width of the quick-navs column; the two filter boxes share it.
const NAV_WIDTH: f32 = 200.0;

/// What a right-click dial pick does.
#[derive(Debug, Clone, Copy, PartialEq)]
enum DialCmd {
    Open,
    OpenWith,
    OpenExternal,
    Share,
    RunAsAdmin,
    Cut,
    Copy,
    Paste,
    CopyPath,
    Shortcut,
    Compress,
    Rename,
    Delete,
    New,
    Properties,
    More,
    Customize,
    /// The user's own entry, by its place in the menu file.
    Custom(usize),
}

/// How a dial entry is drawn: one of ours, or the icon of the program it runs.
#[derive(Debug, Clone)]
enum DialIcon {
    Built(Icon),
    Program(egui::TextureId),
}

/// Something Windows does in a window of its own, run once the frame has let go of the explorer.
#[cfg(windows)]
enum Native {
    OpenWith(PathBuf),
    RunAsAdmin(PathBuf),
    Properties(Vec<PathBuf>),
    More(Vec<PathBuf>),
}

/// An icon named in the menu file.
fn named_icon(name: &str) -> Option<Icon> {
    Some(match name.to_lowercase().as_str() {
        "open" => Icon::Forward,
        "launch" => Icon::Launch,
        "file" => Icon::File,
        "folder" => Icon::Folder,
        "edit" => Icon::Rename,
        "copy" => Icon::Copy,
        "link" => Icon::Link,
        "info" => Icon::Info,
        "admin" => Icon::Admin,
        "zip" => Icon::Zip,
        "eye" => Icon::Eye,
        "plus" => Icon::Plus,
        "more" => Icon::More,
        "settings" => Icon::Customize,
        _ => return None,
    })
}

/// Where a program named without its folder is found, to show its icon.
fn find_program(program: &str) -> PathBuf {
    let p = PathBuf::from(program);
    if p.is_absolute() {
        return p;
    }
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|v| std::env::split_paths(&v).collect::<Vec<_>>())
        .map(|d| d.join(&p))
        .find(|f| f.is_file())
        .unwrap_or(p)
}

/// A list row's icon: the thumbnail for an image, otherwise the file's shell icon. Both load
/// in the background, so a row shows its shell icon until its thumbnail is ready.
fn row_icon(ui: &mut egui::Ui, e: &explorer::Entry, thumbs: &mut Thumbs) {
    const SIDE: f32 = 18.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(SIDE, SIDE), egui::Sense::hover());
    if e.is_parent {
        draw_icon(ui.painter(), rect.shrink(1.0), Icon::Up, theme::ACCENT_LIGHT, true);
        return;
    }
    let is_image = !e.is_dir && IMAGE_EXTS.contains(&e.ext.as_str());
    let picture = if is_image { thumbs.image(&e.path).cloned() } else { None };
    match picture.or_else(|| thumbs.icon(&e.path, e.is_dir).cloned()) {
        Some(tex) => {
            let s = tex.resolution_vec2();
            let f = SIDE / s.x.max(s.y);
            ui.painter().image(
                tex.id(),
                egui::Rect::from_center_size(rect.center(), s * f),
                full_uv(),
                egui::Color32::WHITE,
            );
        }
        None => draw_big_icon(ui.painter(), rect, e),
    }
}

const TILE_W: f32 = 120.0;
const TILE_H: f32 = 124.0;
const TILE_THUMB: f32 = 96.0;

/// Large icons: a grid of tiles. Images show their thumbnail, everything else its shell icon.
/// Returns the number of columns drawn, for Up/Down movement.
fn icons_view(
    ui: &mut egui::Ui,
    t: &explorer::Tab,
    thumbs: &mut Thumbs,
    out: &mut Vec<Action>,
    scroll: bool,
    mods: egui::Modifiers,
) -> usize {
    let cols = ((ui.available_width() + 4.0) / (TILE_W + 4.0)).floor().max(1.0) as usize;
    let n = t.view.len();
    let rows = n.div_ceil(cols);
    let focus = t.focus;
    if scroll
        && let Some(fi) = focus
    {
        // Scroll target for the focused tile's row; the area below moves just enough to show it.
        let origin = ui.cursor().min;
        let row = (fi / cols) as f32;
        let rect = egui::Rect::from_min_size(
            egui::pos2(origin.x, origin.y + row * TILE_H),
            egui::vec2(TILE_W, TILE_H),
        );
        ui.scroll_to_rect(rect, None);
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, TILE_H, rows, |ui, range| {
        for r in range {
            ui.horizontal(|ui| {
                for c in 0..cols {
                    let vi = r * cols + c;
                    if vi >= n {
                        break;
                    }
                    let e = &t.entries[t.view[vi]];
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(TILE_W, TILE_H), egui::Sense::click_and_drag());
                    if !e.is_parent {
                        drag_source(&resp, &e.path);
                    }
                    if e.is_dir {
                        drop_zone(ui.ctx(), rect, Zone::Dir(e.path.clone()));
                    }
                    if ui.is_rect_visible(rect) {
                        let selected = t.selected.contains(&e.path);
                        let (sel_bg, hover_bg, text) = {
                            let v = ui.visuals();
                            (v.selection.bg_fill, v.widgets.hovered.weak_bg_fill, v.text_color())
                        };
                        let p = ui.painter();
                        if selected {
                            p.rect_filled(rect, 6.0, sel_bg);
                        } else if resp.hovered() {
                            p.rect_filled(rect, 6.0, hover_bg);
                        }
                        let thumb = egui::Rect::from_min_size(
                            egui::pos2(rect.center().x - TILE_THUMB / 2.0, rect.top() + 4.0),
                            egui::vec2(TILE_THUMB, TILE_THUMB),
                        );
                        let is_image = !e.is_dir && IMAGE_EXTS.contains(&e.ext.as_str());
                        let picture = if is_image { thumbs.image(&e.path).cloned() } else { None };
                        match picture {
                            Some(tex) => {
                                let s = tex.resolution_vec2();
                                let f = TILE_THUMB / s.x.max(s.y);
                                let r = egui::Rect::from_center_size(thumb.center(), s * f);
                                p.image(tex.id(), r, full_uv(), egui::Color32::WHITE);
                            }
                            None => match thumbs.icon(&e.path, e.is_dir).cloned() {
                                Some(tex) => {
                                    let side = TILE_THUMB * 0.75;
                                    let r = egui::Rect::from_center_size(thumb.center(), egui::vec2(side, side));
                                    p.image(tex.id(), r, full_uv(), egui::Color32::WHITE);
                                }
                                None => draw_big_icon(p, thumb.shrink(10.0), e),
                            },
                        }
                        let label = if e.name.chars().count() > 16 {
                            format!("{}…", e.name.chars().take(15).collect::<String>())
                        } else {
                            e.name.clone()
                        };
                        p.text(
                            egui::pos2(rect.center().x, rect.bottom() - 10.0),
                            egui::Align2::CENTER_CENTER,
                            label,
                            egui::FontId::proportional(12.0),
                            text,
                        );
                    }
                    if resp.secondary_clicked() && !t.selected.contains(&e.path) {
                        out.push(Action::SelectRow { index: vi, ctrl: false, shift: false });
                    }
                    if resp.double_clicked() {
                        out.push(Action::Open(e.path.clone()));
                    } else if resp.clicked() {
                        out.push(Action::SelectRow { index: vi, ctrl: mods.ctrl, shift: mods.shift });
                    }
                }
            });
        }
    });
    cols
}

/// Draws the treemap for the active view. Clicks become actions.
fn draw_treemap(ui: &mut egui::Ui, ex: &Explorer, out: &mut Vec<Action>) {
    let entries = ex.treemap_entries();
    let items = ex.treemap_items();
    if items.is_empty() {
        ui.label("Nothing to show yet. Folder sizes are measured in the background; files need a non-zero size.");
        return;
    }
    let vals: Vec<f64> = items.iter().map(|x| x.1 as f64).collect();
    let (rect, mut resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click());
    let b = rect.shrink(1.0);
    let tiles = squarify(&vals, Rect2 { x: b.left() as f64, y: b.top() as f64, w: b.width() as f64, h: b.height() as f64 });
    let painter = ui.painter_at(rect);
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let mods = ui.input(|i| i.modifiers);
    let selected = &ex.active_tab().selected;

    // The keyboard's tile: the biggest to begin with. Arrows move it; Enter goes in.
    let cursor_id = egui::Id::unique("dirtle treemap cursor");
    let cursor: Option<PathBuf> = ui.data(|d| d.get_temp(cursor_id));
    let mut at = cursor.as_ref().and_then(|c| items.iter().position(|&(i, _)| entries[i].path == *c)).unwrap_or(0);
    let keys = crate::blocks::take_keys(ui.ctx());
    if let Some(dir) = keys.arrow() {
        let points: Vec<(usize, egui::Pos2)> = tiles.iter().enumerate().map(|(k, t)| (k, egui::pos2((t.x + t.w / 2.0) as f32, (t.y + t.h / 2.0) as f32))).collect();
        at = crate::blocks::step_toward(&points, at, dir).unwrap_or(at);
    }
    let on = &entries[items[at].0];
    if cursor.as_ref() != Some(&on.path) {
        ui.data_mut(|d| d.insert_temp(cursor_id, on.path.clone()));
        // At the top level the tab's selection follows, so the preview pane does too.
        if ex.active_tab().entries.iter().any(|e| e.path == on.path) && !selected.contains(&on.path) {
            out.push(Action::Select { paths: vec![on.path.clone()], toggle: false });
        }
    }
    if keys.enter {
        out.push(if on.is_dir { Action::DrillDown(on.path.clone()) } else { Action::Open(on.path.clone()) });
    }

    let mut hovered: Option<(usize, u64)> = None;
    for (&(i, size), t) in items.iter().zip(tiles.iter()) {
        let e = &entries[i];
        let r = egui::Rect::from_min_size(egui::pos2(t.x as f32, t.y as f32), egui::vec2(t.w as f32, t.h as f32));
        painter.rect_filled(r, 0.0, tile_color(&e.name, e.is_dir));
        let stroke = if selected.contains(&e.path) {
            egui::Stroke::new(2.0, egui::Color32::WHITE)
        } else {
            egui::Stroke::new(1.0, egui::Color32::from_black_alpha(140))
        };
        painter.rect_stroke(r, 0.0, stroke, egui::StrokeKind::Inside);
        if r.width() > 60.0 && r.height() > 18.0 {
            let label = if r.height() > 34.0 { format!("{}\n{}", e.name, fmt_size(size)) } else { e.name.clone() };
            painter.with_clip_rect(r).text(
                r.left_top() + egui::vec2(4.0, 3.0),
                egui::Align2::LEFT_TOP,
                label,
                egui::FontId::proportional(12.0),
                egui::Color32::WHITE,
            );
        }
        if pointer.is_some_and(|p| r.contains(p)) {
            hovered = Some((i, size));
        }
    }

    {
        let t = &tiles[at];
        let r = egui::Rect::from_min_size(egui::pos2(t.x as f32, t.y as f32), egui::vec2(t.w as f32, t.h as f32));
        painter.rect_stroke(r, 0.0, egui::Stroke::new(3.0, egui::Color32::WHITE), egui::StrokeKind::Inside);
        painter.rect_stroke(r.shrink(3.0), 0.0, egui::Stroke::new(1.5, theme::ACCENT), egui::StrokeKind::Inside);
    }
    if let Some((i, size)) = hovered {
        let e = &entries[i];
        if resp.clicked() {
            ui.data_mut(|d| d.insert_temp(cursor_id, e.path.clone()));
        }
        resp = resp.on_hover_text(format!("{}\n{}", e.name, fmt_size(size)));
        if resp.double_clicked() {
            // Folders drill down into the treemap; files open normally.
            out.push(if e.is_dir { Action::DrillDown(e.path.clone()) } else { Action::Open(e.path.clone()) });
        } else if resp.clicked() {
            out.push(Action::Select { paths: vec![e.path.clone()], toggle: mods.ctrl });
        }
    }
}

/// Dialogs for Ctrl+N (folder or file, with a name), and rename. Returns the action when confirmed.
fn prompt_name_id() -> egui::Id {
    egui::Id::unique("dirtle prompt name")
}

/// Switches the New dialog between folder and file. The suggested name follows, unless the
/// user has typed their own, and the name is selected again ready to be replaced.
fn set_new_kind(ctx: &egui::Context, is_dir: &mut bool, name: &mut String, to_dir: bool) {
    if *is_dir != to_dir {
        *is_dir = to_dir;
        if name == "New folder" || name == "New file.txt" {
            *name = if to_dir { "New folder".into() } else { "New file.txt".into() };
        }
    }
    select_all_text(ctx, prompt_name_id(), name.chars().count());
}

/// The Folder / File switch in the New dialog: one control with two halves.
fn kind_switch(ui: &mut egui::Ui, is_dir: bool) -> Option<bool> {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 10.0, theme::WELL);
    ui.painter().rect_stroke(rect, 10.0, egui::Stroke::new(1.0, theme::LINE), egui::StrokeKind::Inside);
    let mut picked = None;
    let half = rect.width() / 2.0;
    for (n, (icon, label, dir)) in [(Icon::Folder, "Folder", true), (Icon::File, "File", false)].into_iter().enumerate() {
        let cell = egui::Rect::from_min_size(rect.min + egui::vec2(half * n as f32, 0.0), egui::vec2(half, rect.height())).shrink(3.0);
        let resp = ui.interact(cell, ui.scope_id().with(("new kind", label)), egui::Sense::click());
        let on = dir == is_dir;
        let p = ui.painter();
        if on {
            p.rect_filled(cell, 8.0, theme::SELECT);
            p.rect_stroke(cell, 8.0, egui::Stroke::new(1.0, theme::ACCENT), egui::StrokeKind::Inside);
        } else if resp.hovered() {
            p.rect_filled(cell, 8.0, egui::Color32::from_white_alpha(10));
        }
        let text = p.layout_no_wrap(label.to_owned(), egui::FontId::proportional(14.0), if on { theme::TEXT_STRONG } else { theme::TEXT_WEAK });
        let left = cell.center().x - (20.0 + 8.0 + text.size().x) / 2.0;
        draw_icon(p, egui::Rect::from_min_size(egui::pos2(left, cell.center().y - 10.0), egui::vec2(20.0, 20.0)), icon, theme::TEXT, on || resp.hovered());
        p.galley(egui::pos2(left + 28.0, cell.center().y - text.size().y / 2.0), text, theme::TEXT);
        if resp.clicked() {
            picked = Some(dir);
        }
        resp.on_hover_ui(|ui| {
            ui.strong(format!("New {}", label.to_lowercase()));
            ui.weak("Shortcut: Ctrl+F switches between folder and file");
        });
    }
    picked
}

/// A key name drawn as a key cap, for a hint.
fn key_cap(ui: &mut egui::Ui, key: &str) {
    egui::Frame::new()
        .fill(theme::BG)
        .stroke(egui::Stroke::new(1.0, theme::LINE))
        .corner_radius(5)
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| ui.label(RichText::new(key).small().color(theme::TEXT)));
}

/// A dialog's picture button with a rich tooltip. The main one is filled; the other is outlined.
fn symbol_button(ui: &mut egui::Ui, icon: Icon, tip: &str, keys: &str, primary: bool, enabled: bool) -> egui::Response {
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(if primary { 76.0 } else { 52.0 }, 38.0), sense);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let lit = enabled && resp.hovered();
        if primary && enabled {
            let fill = if resp.is_pointer_button_down_on() { theme::SELECT } else if lit { egui::Color32::from_rgb(34, 112, 112) } else { egui::Color32::from_rgb(28, 96, 98) };
            p.rect_filled(rect, 10.0, fill);
            p.rect_stroke(rect, 10.0, egui::Stroke::new(1.0, theme::ACCENT), egui::StrokeKind::Inside);
        } else {
            p.rect_filled(rect, 10.0, if lit { ui.visuals().widgets.hovered.weak_bg_fill } else { theme::BG });
            p.rect_stroke(rect, 10.0, egui::Stroke::new(1.0, theme::LINE), egui::StrokeKind::Inside);
        }
        let side = if lit && !resp.is_pointer_button_down_on() { 25.0 } else { 23.0 };
        draw_icon(p, egui::Rect::from_center_size(rect.center(), egui::vec2(side, side)), icon, theme::TEXT_WEAK, enabled);
    }
    resp.on_hover_ui(|ui| {
        ui.strong(tip);
        ui.weak(format!("Shortcut: {keys}"));
    })
}

/// The New and Rename dialogs. `here` is the folder the list shows, for the heading and for
/// checking the name as it is typed.
/// Asks whether to delete one file. Enter deletes it; Esc keeps it.
fn draw_remove(ctx: &egui::Context, prompt: &mut Prompt) -> Option<Action> {
    let Prompt::Remove(path, size) = prompt else { return None };
    let mut ok = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    let mut cancel = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    let frame = egui::Frame::new()
        .fill(theme::RAISED)
        .corner_radius(14)
        .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(44, 60, 84)))
        .shadow(egui::Shadow { offset: [0, 14], blur: 40, spread: 0, color: egui::Color32::from_black_alpha(170) });
    let modal = egui::Modal::new(egui::Id::unique("dirtle remove")).frame(frame).show(ctx, |ui| {
        ui.set_width(460.0);
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 20, bottom: 18 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                let (slot, _) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
                ui.painter().rect_filled(slot, 12.0, theme::HERO);
                ui.painter().rect_stroke(slot, 12.0, egui::Stroke::new(1.0, theme::LINE), egui::StrokeKind::Inside);
                draw_icon(ui.painter(), slot.shrink(9.0), Icon::Trash, theme::TEXT, true);
                ui.add_space(14.0);
                ui.vertical(|ui| {
                    ui.add_space(1.0);
                    ui.label(RichText::new("Delete this file?").size(19.0).color(theme::TEXT_STRONG));
                    ui.add_space(3.0);
                    ui.label(RichText::new("It goes to the Recycle Bin, so you can get it back.").small().color(theme::TEXT_WEAK));
                });
            });
            ui.add_space(16.0);
            ui.add(egui::Label::new(RichText::new(short_name(path)).size(15.0).color(theme::TEXT_STRONG)).truncate());
            ui.add_space(4.0);
            ui.label(RichText::new(fmt_size(*size)).color(theme::ACCENT_LIGHT));
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(path.display().to_string()).small().monospace().color(theme::TEXT_WEAK)).wrap());
        });
        let (rule, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
        ui.painter().rect_filled(rule, 0.0, theme::LINE);
        egui::Frame::new().fill(theme::BG).corner_radius(egui::CornerRadius { nw: 0, ne: 0, sw: 14, se: 14 }).inner_margin(egui::Margin::symmetric(22, 14)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                key_cap(ui, "Enter");
                ui.label(RichText::new("to delete").small().color(theme::TEXT_WEAK));
                ui.add_space(8.0);
                key_cap(ui, "Esc");
                ui.label(RichText::new("to keep it").small().color(theme::TEXT_WEAK));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if symbol_button(ui, Icon::Accept, "Delete the file", "Enter", true, true).clicked() {
                        ok = true;
                    }
                    if symbol_button(ui, Icon::Cancel, "Keep the file", "Esc", false, true).clicked() {
                        cancel = true;
                    }
                });
            });
        });
    });
    cancel |= modal.should_close();
    if !(ok || cancel) {
        return None;
    }
    match std::mem::replace(prompt, Prompt::None) {
        Prompt::Remove(path, _) if ok && !cancel => Some(Action::Delete(vec![path])),
        _ => None,
    }
}

fn draw_prompt(ctx: &egui::Context, prompt: &mut Prompt, here: Option<&Path>) -> Option<Action> {
    if matches!(prompt, Prompt::Remove(..)) {
        return draw_remove(ctx, prompt);
    }
    let (title, accept, icon, about) = match prompt {
        Prompt::None => return None,
        Prompt::NewItem { is_dir: true, .. } => ("New folder", "Create the folder", Icon::Folder, here.map(|d| format!("in {}", d.display()))),
        Prompt::NewItem { .. } => ("New file", "Create the file", Icon::File, here.map(|d| format!("in {}", d.display()))),
        Prompt::Rename(old, _) => ("Rename", "Rename", Icon::Rename, Some(short_name(old))),
        Prompt::Remove(..) => return None,
    };
    // What is wrong with the name as typed, if anything. Nothing is created until it is right.
    let problem = {
        let (name, old) = match prompt {
            Prompt::NewItem { name, .. } => (name.trim(), None),
            Prompt::Rename(old, name) => (name.trim(), Some(old.as_path())),
            Prompt::None | Prompt::Remove(..) => return None,
        };
        let folder = old.and_then(Path::parent).or(here);
        if name.is_empty() {
            Some("Type a name.")
        } else if !explorer::valid_name(name) {
            Some("A name cannot contain  \\  /  :  *  ?  \"  <  >  |")
        } else if folder.is_some_and(|d| d.join(name).exists() && old != Some(d.join(name).as_path())) {
            Some("That name is already used in this folder.")
        } else {
            None
        }
    };
    let mut ok = false;
    let mut cancel = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    let frame = egui::Frame::new()
        .fill(theme::RAISED)
        .corner_radius(14)
        .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(44, 60, 84)))
        .shadow(egui::Shadow { offset: [0, 14], blur: 40, spread: 0, color: egui::Color32::from_black_alpha(170) });
    let modal = egui::Modal::new(egui::Id::unique("dirtle prompt")).frame(frame).show(ctx, |ui| {
        ui.set_width(430.0);
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);

        // Heading: what this is, and where.
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 20, bottom: 16 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                let (slot, _) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
                ui.painter().rect_filled(slot, 12.0, theme::HERO);
                ui.painter().rect_stroke(slot, 12.0, egui::Stroke::new(1.0, theme::LINE), egui::StrokeKind::Inside);
                draw_icon(ui.painter(), slot.shrink(9.0), icon, theme::TEXT, true);
                ui.add_space(14.0);
                ui.vertical(|ui| {
                    ui.add_space(1.0);
                    ui.label(RichText::new(title).size(19.0).color(theme::TEXT_STRONG));
                    ui.add_space(3.0);
                    if let Some(about) = &about {
                        ui.add(egui::Label::new(RichText::new(about).small().color(theme::TEXT_WEAK)).truncate());
                    }
                });
            });
        });

        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 0, bottom: 18 }).show(ui, |ui| {
            let field = |ui: &mut egui::Ui, text: &str| ui.label(RichText::new(text).small().strong().color(theme::TEXT_WEAK));
            if let Prompt::NewItem { is_dir, name } = prompt {
                ui.horizontal(|ui| {
                    field(ui, "TYPE");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(RichText::new("switches").small().color(theme::TEXT_WEAK));
                        key_cap(ui, "Ctrl+F");
                    });
                });
                ui.add_space(6.0);
                if let Some(to_dir) = kind_switch(ui, *is_dir) {
                    set_new_kind(ui.ctx(), is_dir, name, to_dir);
                }
                ui.add_space(16.0);
            }
            let name = match prompt {
                Prompt::NewItem { name, .. } | Prompt::Rename(_, name) => name,
                Prompt::None | Prompt::Remove(..) => return,
            };
            field(ui, "NAME");
            ui.add_space(6.0);
            let resp = ui.add(
                egui::TextEdit::singleline(name)
                    .id(prompt_name_id())
                    .desired_width(f32::INFINITY)
                    .font(egui::FontId::proportional(15.0))
                    .margin(egui::Margin::symmetric(12, 9)),
            );
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                ok = true;
            }
            if !resp.has_focus() {
                // The name always has the keyboard, with its text selected ready to be replaced.
                resp.request_focus();
                select_all_text(ui.ctx(), prompt_name_id(), name.chars().count());
            }
            ui.add_space(6.0);
            // The line is always there, so the dialog does not jump as the name changes.
            let note = problem.unwrap_or(" ");
            ui.label(RichText::new(note).small().color(egui::Color32::from_rgb(250, 132, 118)));
        });

        // Footer: the keys on the left, the buttons on the right.
        let (rule, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
        ui.painter().rect_filled(rule, 0.0, theme::LINE);
        egui::Frame::new()
            .fill(theme::BG)
            .corner_radius(egui::CornerRadius { nw: 0, ne: 0, sw: 14, se: 14 })
            .inner_margin(egui::Margin::symmetric(22, 14))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    key_cap(ui, "Enter");
                    ui.label(RichText::new("to confirm").small().color(theme::TEXT_WEAK));
                    ui.add_space(8.0);
                    key_cap(ui, "Esc");
                    ui.label(RichText::new("to cancel").small().color(theme::TEXT_WEAK));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        if symbol_button(ui, Icon::Accept, accept, "Enter", true, problem.is_none()).clicked() {
                            ok = true;
                        }
                        if symbol_button(ui, Icon::Cancel, "Cancel", "Esc", false, true).clicked() {
                            cancel = true;
                        }
                    });
                });
            });
    });
    cancel |= modal.should_close();
    // A name that will not do keeps the dialog open.
    ok &= problem.is_none();
    if !(ok || cancel) {
        return None;
    }
    let taken = std::mem::replace(prompt, Prompt::None);
    if !ok {
        return None;
    }
    match taken {
        Prompt::NewItem { is_dir: true, name } => Some(Action::NewFolder(name)),
        Prompt::NewItem { is_dir: false, name } => Some(Action::NewFile(name)),
        Prompt::Rename(path, name) => Some(Action::Rename { path, name }),
        Prompt::None | Prompt::Remove(..) => None,
    }
}

/// Keyboard handling for the folder list. Global shortcuts always apply; list keys apply
/// only when `dir_keys` is set (the quick-navs list takes them otherwise).
fn keys(
    ctx: &egui::Context,
    ex: &Explorer,
    prompt: &mut Prompt,
    filter_edit: &mut String,
    scroll: &mut bool,
    dir_keys: bool,
    cols: usize,
) -> Vec<Action> {
    let mut out = Vec::new();
    let dialog_open = !matches!(prompt, Prompt::None);

    let (ctrl_n, ctrl_t, ctrl_w, ctrl_tab, ctrl_f, ctrl_h, f4) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::CTRL, Key::N),
            i.consume_key(Modifiers::CTRL, Key::T),
            i.consume_key(Modifiers::CTRL, Key::W),
            i.consume_key(Modifiers::CTRL, Key::Tab),
            i.consume_key(Modifiers::CTRL, Key::F),
            i.consume_key(Modifiers::CTRL, Key::H),
            i.consume_key(Modifiers::NONE, Key::F4),
        )
    });
    if ctrl_n && !dialog_open {
        *prompt = Prompt::NewItem { is_dir: true, name: "New folder".into() };
    }
    if ctrl_t {
        out.push(Action::NewTab);
    }
    let ctrl_f4 = ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::F4));
    if ctrl_w || ctrl_f4 {
        out.push(Action::CloseTab(ex.active));
    }
    if ctrl_tab && !ex.tabs.is_empty() {
        out.push(Action::SwitchTab((ex.active + 1) % ex.tabs.len()));
    }
    if ctrl_f {
        match prompt {
            // In the New dialog, Ctrl+F switches between folder and file.
            Prompt::NewItem { is_dir, name } => set_new_kind(ctx, is_dir, name, !*is_dir),
            _ => ctx.memory_mut(|m| m.request_focus(filter_id())),
        }
    }
    if ctrl_h {
        out.push(Action::SetVisibility(Visibility { hidden: !ex.vis.hidden }));
    }
    if f4 {
        out.push(Action::CycleView);
    }
    if dialog_open {
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            *prompt = Prompt::None;
        }
        return out;
    }

    let (alt_left, alt_right, alt_up, f5) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::ALT, Key::ArrowLeft),
            i.consume_key(Modifiers::ALT, Key::ArrowRight),
            i.consume_key(Modifiers::ALT, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::F5),
        )
    });
    if alt_left {
        out.push(Action::Back);
    }
    if alt_right {
        out.push(Action::Forward);
    }
    if alt_up {
        out.push(Action::Up);
    }
    if f5 {
        out.push(Action::Refresh);
    }
    if !dir_keys {
        return out;
    }

    let mods = ctx.input(|i| i.modifiers);
    let filter_empty = filter_edit.is_empty();
    let t = ex.active_tab();

    if !filter_empty && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        filter_edit.clear();
        out.push(Action::SetFilter(String::new()));
    }

    let (enter, f2) = ctx.input_mut(|i| {
        (i.consume_key(Modifiers::NONE, Key::Enter), i.consume_key(Modifiers::NONE, Key::F2))
    });
    // A typed path (with \\ or a drive) in the filter: Enter goes to the deepest folder that exists,
    // and whatever did not match stays in the filter so the user can see what is wrong.
    let base = t.cur().clone();
    if enter && dir_keys && looks_like_path(filter_edit) && (base.is_some() || is_absolute(filter_edit)) {
        let (dest, rest) = resolve_typed_path(base.as_deref().unwrap_or(Path::new("")), filter_edit);
        out.push(Action::SetFilter(String::new()));
        if Some(&dest) != base.as_ref() {
            out.push(Action::Navigate(Some(dest)));
        }
        out.push(Action::SetFilter(rest.clone()));
        *filter_edit = rest;
        return out;
    }

    // The pictures take the arrow keys themselves: where "right" leads depends on what is drawn.
    // The treemap and Files by type take Enter too, to drill in.
    let enter = if matches!(ex.view, ViewMode::Blocks | ViewMode::Treemap | ViewMode::Types) {
        let (l, r, u, d) = ctx.input_mut(|i| {
            let mut key = |k: Key| i.consume_key(Modifiers::NONE, k);
            (key(Key::ArrowLeft), key(Key::ArrowRight), key(Key::ArrowUp), key(Key::ArrowDown))
        });
        let theirs = enter && ex.view != ViewMode::Blocks;
        crate::blocks::put_keys(ctx, crate::blocks::Keys { dx: r as i8 - l as i8, dy: d as i8 - u as i8, enter: theirs });
        enter && !theirs
    } else {
        enter
    };
    // Blocks: something is always selected, so Enter has somewhere to go.
    if ex.view == ViewMode::Blocks && t.focus.and_then(|f| t.view.get(f)).is_none_or(|&ei| t.entries[ei].is_parent)
        && let Some(first) = (0..t.view.len()).find(|&vi| !t.entries[t.view[vi]].is_parent)
    {
        out.push(Action::SelectRow { index: first, ctrl: false, shift: false });
    }

    // The cone tree: Up and Down turn the cone a card at a time, round and round. The card at
    // the front is the focused item, so Enter goes into it.
    if ex.view == ViewMode::Cone {
        let rim: Vec<usize> = (0..t.view.len()).filter(|&vi| !t.entries[t.view[vi]].is_parent).take(crate::cone::MAX_KIDS).collect();
        let at = t.focus.and_then(|f| rim.iter().position(|&vi| vi == f));
        let step = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown) as isize - i.consume_key(Modifiers::NONE, Key::ArrowUp) as isize);
        // With nothing on the rim focused (just arrived, say), the front card is.
        let to = if step != 0 || at.is_none() { crate::cone::step_card(at, step, rim.len()) } else { None };
        if let Some(i) = to {
            out.push(Action::SelectRow { index: rim[i], ctrl: false, shift: false });
        }
    }

    // A row is always focused when the list has rows, so movement has a base.
    let base = t.focus.map(|f| f as isize).unwrap_or(0);
    if let Some(index) = list_move(ctx, base, t.view.len(), cols) {
        out.push(Action::SelectRow { index, ctrl: false, shift: mods.shift });
        *scroll = true;
    }

    let focused = t.focus.and_then(|vi| t.view.get(vi)).map(|&ei| &t.entries[ei]);
    if enter
        && let Some(e) = focused {
            out.push(Action::Open(e.path.clone()));
        }
    if f2
        && let Some(e) = focused.filter(|e| !e.is_parent) {
            *prompt = Prompt::Rename(e.path.clone(), e.name.clone());
        }

    // Ctrl+Delete deletes the selection; plain Delete edits the filter text.
    if dir_keys && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Delete)) {
        out.push(Action::Delete(ex.targets()));
    }
    // Editing keys belong to the filter box while it has text.
    if filter_empty {
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Backspace)) {
            out.push(Action::Up);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::A)) {
            out.push(Action::SelectAll);
        }
    }
    // Ctrl+C and Ctrl+X arrive as copy and cut events rather than key presses, and Ctrl+V is
    // watched for on the window. With an empty filter they act on files. A paste is a file paste
    // when the clipboard holds files; any other text goes into the filter (a pasted path).
    #[cfg(windows)]
    let paste_keys = crate::winshell::take_paste();
    #[cfg(not(windows))]
    let paste_keys = false;
    if filter_empty && dir_keys {
        let files = ex.clipboard.is_some();
        if files && paste_keys {
            out.push(Action::Paste);
        }
        let (mut copy, mut cut) = (false, false);
        ctx.input_mut(|i| {
            i.events.retain(|e| match e {
                egui::Event::Copy => {
                    copy = true;
                    false
                }
                egui::Event::Cut => {
                    cut = true;
                    false
                }
                // The paths that go with copied files are not text for the filter.
                egui::Event::Paste(_) if files => false,
                _ => true,
            });
        });
        if copy {
            out.push(Action::Copy(ex.targets()));
        }
        if cut {
            out.push(Action::Cut(ex.targets()));
        }
    }
    out
}

impl Gui {
    /// Draws the right-click dial and does what is picked from it.
    fn dial(&mut self, ctx: &egui::Context, at: egui::Pos2, ex: &explorer::Explorer, menu: &mut Vec<Action>) {
        // In the by-type view the files are those chosen there, not the folder's selection.
        let targets: Vec<PathBuf> = if ex.view != ViewMode::Types {
            ex.targets()
        } else if self.types_look == TypesLook::Files {
            self.files.get(self.ring.at).map(|f| f.path.clone()).into_iter().collect()
        } else {
            self.type_sel.iter().cloned().collect()
        };
        let here = ex.active_tab().cur().clone();
        let none = targets.is_empty().then(|| "Select something first".to_string());
        let one = match targets.as_slice() {
            [p] if p.is_file() => None,
            _ => Some("Select one file".to_string()),
        };
        let runnable = one.clone().or_else(|| {
            let ext = targets.first().and_then(|p| p.extension()).map(|e| e.to_string_lossy().to_lowercase());
            let ok = matches!(ext.as_deref(), Some("exe" | "com" | "bat" | "cmd" | "msi" | "lnk"));
            (!ok).then(|| "Only programs can be run".to_string())
        });
        // Properties of the folder itself when nothing is selected.
        let subject: Vec<PathBuf> = if targets.is_empty() { here.iter().cloned().collect() } else { targets.clone() };

        let mut items = Vec::new();
        for id in &self.menu_config.entries {
            let built = |icon, name: &str, cmd, why: &Option<String>| radial::Item::new(DialIcon::Built(icon), name, cmd).disabled(why.clone());
            let item = match id.as_str() {
                "open" => built(Icon::Forward, "Open", DialCmd::Open, &none),
                "open_with" => built(Icon::OpenWith, "Open with", DialCmd::OpenWith, &one),
                "open_external" => built(Icon::Launch, "Open in Explorer", DialCmd::OpenExternal, &none),
                "share" => {
                    let why = one.clone().or_else(|| {
                        targets.first().and_then(|p| crate::share::kind_of(p)).is_none().then(|| "No app takes this kind of file".to_string())
                    });
                    built(Icon::Link, "Share to...", DialCmd::Share, &why)
                }
                "run_as_admin" => built(Icon::Admin, "Run as administrator", DialCmd::RunAsAdmin, &runnable),
                "cut" => built(Icon::Cut, "Cut", DialCmd::Cut, &none),
                "copy" => built(Icon::Copy, "Copy", DialCmd::Copy, &none),
                "paste" => built(Icon::Paste, "Paste", DialCmd::Paste, &ex.clipboard.is_none().then(|| "Nothing to paste".to_string())),
                "copy_path" => built(Icon::CopyPath, "Copy as path", DialCmd::CopyPath, &none),
                "shortcut" => built(Icon::Shortcut, "Create shortcut", DialCmd::Shortcut, &none),
                "compress" => built(Icon::Zip, "Compress to zip", DialCmd::Compress, &none),
                "rename" => built(Icon::Rename, "Rename", DialCmd::Rename, &none),
                "delete" => built(Icon::Trash, "Delete", DialCmd::Delete, &none),
                "new" => built(Icon::NewItem, "New folder or file", DialCmd::New, &None),
                "properties" => built(Icon::Properties, "Properties", DialCmd::Properties, &subject.is_empty().then(|| "Select something first".to_string())),
                "more" => built(Icon::More, "More (Windows menu)", DialCmd::More, &none),
                crate::menu::CUSTOMIZE => built(Icon::Customize, "Customize this menu", DialCmd::Customize, &None),
                other => {
                    let Some(i) = self.menu_config.custom.iter().position(|c| c.id == other) else { continue };
                    let c = &self.menu_config.custom[i];
                    if !c.suits(&targets) {
                        continue;
                    }
                    let icon = match c.icon.as_deref().and_then(named_icon) {
                        Some(icon) => DialIcon::Built(icon),
                        None => self.thumbs.icon(&find_program(&c.program), false).map_or(DialIcon::Built(Icon::Launch), |t| DialIcon::Program(t.id())),
                    };
                    let why = if c.needs_target() { none.clone() } else { None };
                    radial::Item::new(icon, c.name.clone(), DialCmd::Custom(i)).disabled(why)
                }
            };
            items.push(item);
        }

        let picked = radial::show(ctx, at, None, items, Vec::new(), Vec::new(), |p, icon, r, c| {
            // The dial hands a dim colour to a choice that cannot be used now.
            let usable = c.r() as u16 + c.g() as u16 + c.b() as u16 > 560;
            match icon {
                DialIcon::Built(icon) => draw_icon(p, r, *icon, c, usable),
                DialIcon::Program(tex) => {
                    p.image(*tex, r.shrink(1.0), full_uv(), if usable { egui::Color32::WHITE } else { egui::Color32::from_white_alpha(70) });
                }
            }
        });
        let cmd = match picked {
            Some(Outcome::Picked(cmd)) => cmd,
            Some(Outcome::Close) => {
                self.radial = None;
                return;
            }
            None => return,
        };
        self.radial = None;
        let first = targets.first().cloned();
        match cmd {
            DialCmd::Open => menu.extend(first.map(Action::Open)),
            DialCmd::OpenExternal => menu.extend(first.map(Action::OpenExternal)),
            DialCmd::Share => {
                if let Some(path) = first {
                    self.share.open(path);
                }
            }
            DialCmd::Cut => menu.push(Action::Cut(targets)),
            DialCmd::Copy => menu.push(Action::Copy(targets)),
            DialCmd::Paste => menu.push(Action::Paste),
            DialCmd::Delete => menu.push(Action::Delete(targets)),
            DialCmd::Shortcut => menu.push(Action::CreateShortcut(targets)),
            DialCmd::Compress => menu.push(Action::Compress(targets)),
            DialCmd::CopyPath => {
                // Quoted, as Explorer gives them.
                let text: Vec<String> = targets.iter().map(|p| format!("\"{}\"", p.display())).collect();
                ctx.copy_text(text.join("\r\n"));
            }
            DialCmd::Rename => {
                let t = ex.active_tab();
                if let Some(e) = t.focus.and_then(|vi| t.view.get(vi)).map(|&ei| &t.entries[ei])
                    && !e.is_parent
                {
                    self.prompt = Prompt::Rename(e.path.clone(), e.name.clone());
                }
            }
            DialCmd::New => self.prompt = Prompt::NewItem { is_dir: true, name: "New folder".into() },
            #[cfg(windows)]
            DialCmd::OpenWith => self.native = first.map(Native::OpenWith),
            #[cfg(windows)]
            DialCmd::RunAsAdmin => self.native = first.map(Native::RunAsAdmin),
            #[cfg(windows)]
            DialCmd::Properties => self.native = Some(Native::Properties(subject)),
            #[cfg(windows)]
            DialCmd::More => self.native = Some(Native::More(targets)),
            #[cfg(not(windows))]
            DialCmd::OpenWith | DialCmd::RunAsAdmin | DialCmd::Properties | DialCmd::More => {}
            DialCmd::Customize => {
                let opened = crate::menu::ensure_file().and_then(|f| std::process::Command::new("notepad").arg(f).spawn().map_err(|e| e.to_string()));
                if let Err(e) = opened {
                    self.toast = Some((e, true, Instant::now()));
                }
            }
            DialCmd::Custom(i) => {
                let Some(c) = self.menu_config.custom.get(i) else { return };
                let dir = here.or_else(|| first.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf)).unwrap_or_default();
                let mut run = std::process::Command::new(&c.program);
                run.args(c.expand(&targets, &dir));
                if dir.is_dir() {
                    run.current_dir(&dir);
                }
                if let Err(e) = run.spawn() {
                    self.toast = Some((format!("{}: {e}", c.name), true, Instant::now()));
                }
            }
        }
    }

    /// What MCP asks of the window: the dial opened, and pictures of the window.
    fn serve_mcp(&mut self, ctx: &egui::Context) {
        let shared = self.ex.clone();
        let mut ex = shared.lock().unwrap();
        ex.has_window = true;
        if std::mem::take(&mut ex.want_dial) {
            let (config, problem) = crate::menu::load();
            self.menu_config = config;
            self.toast = problem.map(|p| (p, true, Instant::now()));
            self.radial = Some(ctx.content_rect().center());
            ctx.request_repaint();
        }
        let Some(file) = ex.want_shot.take() else { return };
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |image| {
            let [w, h] = image.resolution();
            let bytes: Vec<u8> = image.pixels().iter().flat_map(|p| p.to_array()).collect();
            // Written aside and renamed, so a file that is there is complete.
            let part = file.with_extension("part.png");
            if image::save_buffer(&part, &bytes, w as u32, h as u32, image::ColorType::Rgba8).is_ok() {
                let _ = std::fs::rename(&part, &file);
            }
        })));
        ctx.request_repaint();
    }

    #[cfg(windows)]
    fn run_native(&mut self, what: Native) {
        use crate::winshell;
        let result = match what {
            Native::OpenWith(p) => winshell::open_with(self.hwnd, &p),
            Native::RunAsAdmin(p) => winshell::run_as_admin(self.hwnd, &p),
            Native::Properties(p) => winshell::properties(self.hwnd, &p),
            Native::More(p) => winshell::native_menu(self.hwnd, &p).map(|picked| {
                // Whatever was picked may have changed the folder.
                if picked {
                    let _ = self.ex.lock().unwrap().apply(Action::Refresh);
                }
            }),
        };
        if let Err(e) = result {
            self.toast = Some((e, true, Instant::now()));
        }
    }

    /// The by-type view: a city with one tower per extension, and under it the files of the
    /// extension picked, which can be chosen and deleted.
    /// Which of the three whole-folder views the settings amount to.
    fn space(&self) -> Space {
        match (self.types_look, self.files_rank) {
            (TypesLook::Files, crate::types::Rank::Biggest) => Space::Size,
            (TypesLook::Files, _) => Space::Date,
            _ => Space::Type,
        }
    }

    /// A press of one of the three buttons or keys. `showing` is whether one of the three is on
    /// screen now. Returns whether the view must be switched on or off: pressing the one that
    /// is showing turns it off.
    fn go_space(&mut self, want: Space, showing: bool) -> bool {
        if showing && self.space() == want {
            return true;
        }
        match want {
            Space::Type => self.types_look = self.types_last,
            Space::Size => (self.types_look, self.files_rank) = (TypesLook::Files, crate::types::Rank::Biggest),
            Space::Date => (self.types_look, self.files_rank) = (TypesLook::Files, crate::types::Rank::Newest),
        }
        self.ring.restart();
        self.types_city.rebuild();
        self.types_round.rebuild();
        !showing
    }

    fn types_view(&mut self, ui: &mut egui::Ui, ex: &Explorer, out: &mut Vec<Action>) {
        use crate::blocks::{self, Tile};
        if self.types_look != TypesLook::Files {
            self.types_last = self.types_look;
        }
        let space = self.space();
        let ty = &ex.types;
        let files: usize = ty.groups.iter().map(|g| g.files.len()).sum();
        let bytes: u64 = ty.groups.iter().map(|g| g.bytes).sum();
        ui.horizontal(|ui| {
            let heading = match space {
                Space::Type => "Files by type",
                Space::Size => "Files by size",
                Space::Date => "Files by date",
            };
            ui.strong(format!("{heading}: {}", ty.root.as_deref().map(short_name).unwrap_or_default()));
            if !ty.scanning {
                let drive = ty.root.as_ref().map(|r| ty.store.root_of(r).display().to_string()).unwrap_or_default();
                let age = ty.built.map(|b| age_text(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(b).saturating_sub(b))).unwrap_or_default();
                if icon_button(ui, Icon::Refresh, &format!("Scan all of {drive} again. The list of its files was made {age} and is kept between runs."), "", true, false).clicked() {
                    out.push(Action::TypesRescan);
                }
                // The switch between the three pictures by type.
                if space == Space::Type {
                egui::Frame::new().fill(theme::WELL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(8).inner_margin(egui::Margin::same(2)).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (look, label, tip) in [
                        (TypesLook::Sunburst, "Sunburst", "A sphere cut in half: kinds in the inner ring, extensions in the outer ring, each slice as wide as its share of the space"),
                        (TypesLook::Bubbles, "Bubbles", "A sphere for each extension, gathered by kind. A bubble's area is its share of the space"),
                        (TypesLook::City, "Blocks", "A tower for each extension, however small. Heights are compressed, so every type can be seen"),
                    ] {
                        let on = self.types_look == look;
                        let text = RichText::new(label).small().color(if on { theme::TEXT_STRONG } else { theme::TEXT_WEAK });
                        let button = egui::Button::new(text).fill(if on { theme::SELECT } else { egui::Color32::TRANSPARENT }).stroke(egui::Stroke::NONE).corner_radius(6);
                        if ui.add(button).on_hover_text(tip).clicked() && !on {
                            self.types_look = look;
                            self.types_city.rebuild();
                            self.types_round.rebuild();
                        }
                    }
                });
                }
let narrowed = if ty.filter.trim().is_empty() { String::new() } else { format!("matching \u{201c}{}\u{201d} · ", ty.filter.trim()) };
                let note = format!("{narrowed}{} types · {files} files · {} · file list from {age}", ty.groups.len(), fmt_size(bytes));
                ui.add(egui::Label::new(RichText::new(note).weak()).truncate());
            }
        });
        // A finished scan is a new city: let it rise.
        self.types_city.enter(&ty.root);
        if self.types_was_scanning && !ty.scanning {
            self.types_city.rebuild();
            self.types_round.rebuild();
        }
        self.types_was_scanning = ty.scanning;

        let picked = ty.picked();
        // Chosen files that are gone (deleted, or another type picked) are no longer chosen.
        if let Some(g) = picked {
            if !self.type_sel.is_empty() && !g.files.iter().any(|f| self.type_sel.contains(&f.path)) {
                self.type_sel.clear();
            }
        } else {
            self.type_sel.clear();
            self.type_anchor = None;
        }

        let tiles: Vec<Tile> = ty
            .groups
            .iter()
            .map(|g| Tile { name: g.label(), district: blocks::district(false, &g.ext), size: g.bytes, selected: ty.pick.as_ref() == Some(&g.ext), focused: self.types_cursor.as_ref() == Some(&g.ext) })
            .collect();
        let full = ui.available_size();
        let city_h = if picked.is_some() { (full.y * 0.44).max(170.0) } else { full.y };
        let empty = if ty.scanning {
            "Scanning…"
        } else if ty.filter.trim().is_empty() {
            "No files in this folder or below it."
        } else {
            "No files here match the filter."
        };
        if ty.scanning {
            // Waiting for the drive's list of files: being read from disk, or made by a scan.
            match ty.scan() {
                Some(scan) if !scan.loading => {
                    let used = drive_space(&scan.drive).map(|s| s.total.saturating_sub(s.free)).filter(|u| *u > 0);
                    let part = used.map(|u| (scan.bytes as f32 / u as f32).min(0.99));
                    blocks::spinner(ui, part, &format!("Listing every file on {}", scan.drive.display()), &format!("{} files · {} so far. This is done once; after that every folder is instant.", scan.files, fmt_size(scan.bytes)));
                }
                _ => blocks::spinner(ui, None, "Reading the saved list of files", ""),
            }
            return;
        }
        if self.types_look == TypesLook::Files {
            // The order is worked out again only when the files or the order change.
            let from = (ty.version, self.files_rank);
            if self.files_from != Some(from) {
                self.files_from = Some(from);
                self.files = crate::types::ranked(&ty.groups, self.files_rank, crate::carousel::MOST);
            }
            ui.horizontal(|ui| {
                use crate::types::Rank;
                // Which files come first on the ring.
                if space == Space::Date {
                egui::Frame::new().fill(theme::WELL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(8).inner_margin(egui::Margin::same(2)).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (rank, label, tip) in [(Rank::Newest, "Newest", "The most recently created file first, then older and older"), (Rank::Oldest, "Oldest", "The file created longest ago first, then newer and newer")] {
                        let on = self.files_rank == rank;
                        let text = RichText::new(label).small().color(if on { theme::TEXT_STRONG } else { theme::TEXT_WEAK });
                        let button = egui::Button::new(text).fill(if on { theme::SELECT } else { egui::Color32::TRANSPARENT }).stroke(egui::Stroke::NONE).corner_radius(6);
                        if ui.add(button).on_hover_text(tip).clicked() && !on {
                            self.files_rank = rank;
                            self.ring.restart();
                        }
                    }
                });
                }
                let front = self.files.get(self.ring.at).map(|f| (f.path.clone(), f.size));
                if icon_button(ui, Icon::Trash, "Delete the file at the front (asks first, then moves it to the Recycle Bin)", "Ctrl+Delete", front.is_some(), false).clicked()
                    && let Some((path, size)) = front
                {
                    self.prompt = Prompt::Remove(path, size);
                }
                if let Some(f) = self.files.get(self.ring.at) {
                    ui.add(egui::Label::new(RichText::new(format!("Left and Right turn the ring · {}", short_name(&f.path))).weak()).truncate());
                }
            });
            if std::mem::take(&mut self.ring_ask_test) && let Some(f) = self.files.first() {
                self.prompt = Prompt::Remove(f.path.clone(), f.size);
            }
            let keys = blocks::take_keys(ui.ctx());
            let by = if keys.dx != 0 { keys.dx } else { keys.dy } as isize;
            let (home, end, pgup, pgdn) = ui.input_mut(|i| {
                let mut key = |k: Key| i.consume_key(Modifiers::NONE, k);
                (key(Key::Home), key(Key::End), key(Key::PageUp), key(Key::PageDown))
            });
            let len = self.files.len();
            self.ring.step(by + if pgdn { 10 } else { 0 } - if pgup { 10 } else { 0 }, len);
            if home {
                self.ring.at = 0;
            }
            if end {
                self.ring.at = len.saturating_sub(1);
            }
            let when = |secs: u64| if secs == 0 { String::new() } else { fmt_time(Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))) };
            crate::carousel::show(ui, &self.files, self.files_rank, &mut self.ring, &when, empty);
            return;
        }
        let pick_at = ty.pick.as_ref().and_then(|p| ty.groups.iter().position(|g| &g.ext == p));
        let look = self.types_look;
        // The keyboard's extension. Arrows move it; Enter lists its files, as a click does.
        let keys = blocks::take_keys(ui.ctx());
        let cursor_at = self.types_cursor.as_ref().and_then(|c| ty.groups.iter().position(|g| &g.ext == c));
        self.types_round.cursor = cursor_at;
        let along = |order: Vec<usize>| -> Option<usize> {
            let step = if keys.dx != 0 { keys.dx } else { keys.dy } as isize;
            if step == 0 || order.is_empty() {
                return None;
            }
            Some(match cursor_at.and_then(|c| order.iter().position(|&i| i == c)) {
                Some(p) => order[(p as isize + step).rem_euclid(order.len() as isize) as usize],
                None => order[0],
            })
        };
        let (hovered, resp, tips, next) = ui
            .allocate_ui(egui::vec2(full.x, city_h), |ui| {
                if look == TypesLook::City {
                    let got = blocks::city(ui, &tiles, &mut self.types_city, empty);
                    let next = keys.arrow().and_then(|dir| match cursor_at {
                        Some(at) => {
                            let points: Vec<(usize, egui::Pos2)> = got.bounds.iter().map(|(i, r)| (*i, r.center_bottom())).collect();
                            blocks::step_toward(&points, at, dir)
                        }
                        None => (!tiles.is_empty()).then_some(0),
                    });
                    return (got.hovered, got.resp, true, next);
                }
                use crate::sunburst::{self, Seg};
                let segs: Vec<Seg> = ty.groups.iter().map(|g| Seg { label: g.label(), kind: blocks::district(false, &g.ext), bytes: g.bytes, files: g.files.len() }).collect();
                let (got, order) = if look == TypesLook::Sunburst {
                    (sunburst::sunburst(ui, &segs, pick_at, &mut self.types_round, empty), self.types_round.order(&segs))
                } else {
                    (sunburst::bubbles(ui, &segs, pick_at, &mut self.types_round, empty), (0..segs.len().min(sunburst::MOST)).collect())
                };
                (got.hovered, got.resp, false, along(order))
            })
            .inner;
        struct Got {
            hovered: Option<usize>,
            resp: egui::Response,
        }
        let got = Got { hovered, resp };
        if let Some(n) = next {
            self.types_cursor = Some(ty.groups[n].ext.clone());
            ui.ctx().request_repaint();
        }
        if keys.enter && let Some(i) = cursor_at {
            let g = &ty.groups[i];
            let again = ty.pick.as_ref() == Some(&g.ext);
            out.push(Action::TypesPick(if again { None } else { Some(g.ext.clone()) }));
            self.type_sel.clear();
            self.type_anchor = None;
        }
        if let Some(i) = got.hovered {
            let g = &ty.groups[i];
            if got.resp.clicked() {
                let again = ty.pick.as_ref() == Some(&g.ext);
                out.push(Action::TypesPick(if again { None } else { Some(g.ext.clone()) }));
                self.type_sel.clear();
                self.type_anchor = None;
            }
            if tips {
                got.resp.on_hover_ui_at_pointer(|ui| {
                    ui.strong(g.label());
                    ui.weak(format!("{} · {} files · {}", blocks::DISTRICTS[blocks::district(false, &g.ext)], g.files.len(), fmt_size(g.bytes)));
                    ui.weak("Click to list the files");
                });
            }
        }

        let Some(g) = picked else { return };
        ui.add_space(4.0);
        let chosen_bytes: u64 = if self.type_sel.is_empty() { 0 } else { g.files.iter().filter(|f| self.type_sel.contains(&f.path)).map(|f| f.size).sum() };
        ui.horizontal(|ui| {
            ui.label(RichText::new(g.label()).size(16.0).strong().color(theme::TEXT_STRONG));
            ui.weak(format!("{} files · {}", g.files.len(), fmt_size(g.bytes)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, Icon::Close, "Close this list", "Esc", true, false).clicked() {
                    out.push(Action::TypesPick(None));
                }
                let any = !self.type_sel.is_empty();
                if icon_button(ui, Icon::Trash, "Delete the chosen files (moves them to the Recycle Bin)", "Ctrl+Delete", any, false).clicked() {
                    out.push(Action::Delete(Vec::new()));
                }
                if any {
                    ui.label(format!("{} chosen · {}", self.type_sel.len(), fmt_size(chosen_bytes)));
                    if ui.button("Choose none").clicked() {
                        self.type_sel.clear();
                    }
                }
                if self.type_sel.len() < g.files.len() && ui.button("Choose all").on_hover_text("Shortcut: Ctrl+A").clicked() {
                    self.type_sel = g.files.iter().map(|f| f.path.clone()).collect();
                }
            });
        });
        let mods = ui.input(|i| i.modifiers);
        TableBuilder::new(ui)
            .id_salt("dirtle type files")
            .striped(true)
            .sense(egui::Sense::click())
            .column(Column::remainder().at_least(200.0).clip(true))
            .column(Column::initial(90.0).at_least(60.0))
            .max_scroll_height(f32::INFINITY)
            .auto_shrink([false, false])
            .header(22.0, |mut h| {
                h.col(|ui| {
                    ui.strong("Full path");
                });
                h.col(|ui| {
                    ui.strong("Size");
                });
            })
            .body(|body| {
                body.rows(ROW_H, g.files.len(), |mut row| {
                    let i = row.index();
                    let f = &g.files[i];
                    row.set_selected(self.type_sel.contains(&f.path));
                    row.col(|ui| {
                        ui.add(egui::Label::new(f.path.display().to_string()).truncate().selectable(false));
                    });
                    row.col(|ui| {
                        ui.add(egui::Label::new(fmt_size(f.size)).selectable(false));
                    });
                    let resp = row.response().on_hover_text(f.path.display().to_string());
                    if resp.double_clicked() {
                        out.push(Action::OpenExternal(f.path.clone()));
                    } else if resp.clicked() {
                        if mods.shift && let Some(a) = self.type_anchor {
                            for other in &g.files[a.min(i)..=a.max(i)] {
                                self.type_sel.insert(other.path.clone());
                            }
                        } else if mods.ctrl {
                            if !self.type_sel.remove(&f.path) {
                                self.type_sel.insert(f.path.clone());
                            }
                            self.type_anchor = Some(i);
                        } else {
                            self.type_sel = std::iter::once(f.path.clone()).collect();
                            self.type_anchor = Some(i);
                        }
                    }
                });
            });
    }

    /// Everything a drag needs once the frame is drawn and the drop zones are known: showing
    /// where it would land, opening what it is held over, and carrying out a drop.
    fn drags_and_drops(&mut self, ctx: &egui::Context, ex: &Explorer, out: &mut Vec<Action>) {
        let zones: Vec<(egui::Rect, Zone)> = ctx.data_mut(|d| d.remove_temp(zones_id())).unwrap_or_default();
        let t = ex.active_tab();
        let ppp = ctx.pixels_per_point();
        let to_points = |px: (i32, i32)| egui::pos2(px.0 as f32 / ppp, px.1 as f32 / ppp);
        let dir_of = |zone: &Zone| match zone {
            Zone::Dir(d) => Some(d.clone()),
            Zone::Tab(i) => ex.tabs.get(*i).and_then(|tab| tab.cur().clone()),
        };
        // The topmost zone at a point that could take `paths`: not one of the dragged folders.
        let zone_at = |pos: egui::Pos2, paths: &[PathBuf]| {
            zones.iter().rev().find(|(r, z)| r.contains(pos) && !matches!(z, Zone::Dir(d) if paths.contains(d))).cloned()
        };

        // A drag starts on a row. A row outside the selection is dragged alone.
        if let Some(DragStart(path, right)) = ctx.data_mut(|d| d.remove_temp::<DragStart>(drag_start_id()))
            && self.drag.is_none()
        {
            let paths = if t.selected.contains(&path) { ex.targets() } else { vec![path.clone()] };
            if !t.selected.contains(&path) {
                out.push(Action::Select { paths: vec![path], toggle: false });
            }
            self.drag = Some(Drag { paths, right });
            self.drop_menu = None;
        }

        // Drops from other programs, and from a drag of ours that left the window and came back.
        let dropped = self.hub.as_ref().map(|h| h.take_drops()).unwrap_or_default();
        for d in dropped {
            let pos = to_points(d.px);
            let files = match &d.payload {
                Payload::Files(f) => f.clone(),
                Payload::Url { .. } => Vec::new(),
            };
            if let Some(dest) = zone_at(pos, &files).and_then(|(_, z)| dir_of(&z)) {
                self.land(d.payload, dest, d.mode, pos, out);
            }
        }

        // What is being dragged now, where, and how it would land.
        let external = self.hub.as_ref().and_then(|h| h.hover());
        let (pos, payload, mode) = if let Some(drag) = &self.drag {
            // No pointer position means the pointer has left the window: just outside it will do.
            let pos = ctx.input(|i| i.pointer.latest_pos()).unwrap_or(egui::pos2(-10.0, -10.0));
            let mods = ctx.input(|i| i.modifiers);
            let target = zone_at(pos, &drag.paths).and_then(|(_, z)| dir_of(&z));
            let mode = if drag.right {
                Mode::Ask
            } else if mods.ctrl {
                Mode::Copy
            } else if mods.shift || target.as_ref().is_some_and(|d| drag.paths.first().is_some_and(|p| dnd::same_drive(p, d))) {
                Mode::Move
            } else {
                Mode::Copy
            };
            (pos, Payload::Files(drag.paths.clone()), mode)
        } else if let Some(h) = external {
            (to_points(h.px), h.payload, h.mode)
        } else {
            self.spring = None;
            return;
        };
        ctx.request_repaint();
        let files: &[PathBuf] = match &payload {
            Payload::Files(f) => f,
            Payload::Url { .. } => &[],
        };
        let hot = zone_at(pos, files);
        let dest = hot.as_ref().and_then(|(_, z)| dir_of(z));
        if let Some(hub) = &self.hub {
            hub.set_target_dir(dest.clone());
        }

        // Our own drag ends when its button comes up, or carries on outside when it leaves the window.
        if let Some(drag) = &self.drag {
            let button = if drag.right { egui::PointerButton::Secondary } else { egui::PointerButton::Primary };
            if !ctx.input(|i| i.pointer.button_down(button)) {
                let drag = self.drag.take().expect("checked above");
                self.spring = None;
                // Dropped where it came from: nothing to do.
                let same_place = dest.as_ref().is_some_and(|d| drag.paths.iter().all(|p| p.parent() == Some(d.as_path())));
                if let Some(dest) = dest
                    && !(same_place && mode == Mode::Move)
                {
                    self.land(Payload::Files(drag.paths), dest, mode, pos, out);
                }
                return;
            }
            if !ctx.content_rect().contains(pos)
                && let Some(hub) = self.hub.clone()
            {
                let drag = self.drag.take().expect("checked above");
                self.spring = None;
                if let Err(e) = hub.drag_out(&drag.paths) {
                    self.toast = Some((e, true, Instant::now()));
                }
                // Windows ran that drag itself, so the button coming up never reached this window.
                ctx.input_mut(|i| i.pointer = Default::default());
                out.push(Action::Refresh);
                return;
            }
            ctx.set_cursor_icon(match (&dest, mode) {
                (None, _) => egui::CursorIcon::NoDrop,
                (_, Mode::Copy) => egui::CursorIcon::Copy,
                _ => egui::CursorIcon::Grabbing,
            });
        }

        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("dirtle drag")));
        if let Some((rect, zone)) = &hot {
            painter.rect_filled(*rect, 6.0, theme::ACCENT.gamma_multiply(0.14));
            painter.rect_stroke(*rect, 6.0, egui::Stroke::new(2.0, theme::ACCENT_LIGHT), egui::StrokeKind::Inside);

            // Holding a drag over a folder or a tab opens it, so the drop can go deeper.
            let opens = match zone {
                Zone::Dir(d) => t.cur().as_ref() != Some(d),
                Zone::Tab(i) => *i != ex.active,
            };
            if !opens {
                self.spring = None;
            } else if self.spring.as_ref().is_none_or(|(z, _)| z != zone) {
                self.spring = Some((zone.clone(), Instant::now()));
            } else if let Some((_, since)) = &self.spring {
                const HOLD: f32 = 0.9;
                let held = since.elapsed().as_secs_f32();
                if held >= HOLD {
                    out.push(match zone {
                        Zone::Dir(d) => Action::Navigate(Some(d.clone())),
                        Zone::Tab(i) => Action::SwitchTab(*i),
                    });
                    self.spring = None;
                } else if held > 0.25 {
                    // A ring by the pointer fills as the hold counts down.
                    let centre = pos + egui::vec2(-16.0, 16.0);
                    let sweep = (held - 0.25) / (HOLD - 0.25) * std::f32::consts::TAU;
                    let arc: Vec<egui::Pos2> = (0..=24)
                        .map(|k| k as f32 / 24.0 * sweep - std::f32::consts::FRAC_PI_2)
                        .map(|a| centre + egui::vec2(a.cos(), a.sin()) * 7.0)
                        .collect();
                    painter.circle_filled(centre, 10.0, theme::CHROME.gamma_multiply(0.85));
                    painter.add(egui::Shape::line(arc, egui::Stroke::new(2.5, theme::AMBER)));
                }
            }
        } else {
            self.spring = None;
        }

        // A label by the pointer says what would happen.
        let (icon, text) = match (&payload, &dest) {
            (_, None) => (Icon::Cancel, "Cannot drop here".to_string()),
            (Payload::Url { .. }, Some(d)) => (Icon::Link, format!("Create shortcut in {}", short_name(d))),
            (Payload::Files(f), Some(d)) => {
                let (icon, verb) = match mode {
                    Mode::Move => (Icon::MoveHere, "Move"),
                    Mode::Copy => (Icon::Copy, "Copy"),
                    Mode::Ask => (Icon::MoveHere, "Move or copy"),
                };
                (icon, format!("{verb} {} to {}", count_label(f), short_name(d)))
            }
        };
        let galley = painter.layout_no_wrap(text, egui::FontId::proportional(13.0), theme::TEXT_STRONG);
        let size = galley.size() + egui::vec2(44.0, 12.0);
        let mut badge = egui::Rect::from_min_size(pos + egui::vec2(18.0, 20.0), size);
        let screen = ctx.content_rect();
        badge = badge.translate(egui::vec2((screen.right() - 6.0 - badge.right()).min(0.0), (screen.bottom() - 6.0 - badge.bottom()).min(0.0)));
        painter.rect_filled(badge, 8.0, theme::RAISED);
        painter.rect_stroke(badge, 8.0, egui::Stroke::new(1.0, theme::ACCENT.gamma_multiply(0.7)), egui::StrokeKind::Inside);
        draw_icon(&painter, egui::Rect::from_min_size(badge.min + egui::vec2(8.0, (size.y - 20.0) / 2.0), egui::vec2(20.0, 20.0)), icon, theme::TEXT, true);
        painter.galley(badge.min + egui::vec2(36.0, 6.0), galley, theme::TEXT_STRONG);
    }

    /// Carries out a drop into `dest`, or asks first when it was dragged with the right button.
    fn land(&mut self, payload: Payload, dest: PathBuf, mode: Mode, at: egui::Pos2, out: &mut Vec<Action>) {
        match payload {
            Payload::Url { url, title } => {
                self.toast = Some((format!("Shortcut created in {}", short_name(&dest)), false, Instant::now()));
                out.push(Action::NewShortcut { dir: dest, name: title, url });
            }
            Payload::Files(paths) if mode == Mode::Ask => self.drop_menu = Some(DropMenu { at, paths, dest }),
            Payload::Files(paths) => {
                let done = if mode == Mode::Move { "Moved" } else { "Copied" };
                self.toast = Some((format!("{done} {} to {}", count_label(&paths), short_name(&dest)), false, Instant::now()));
                out.push(Action::Transfer { paths, dest, mv: mode == Mode::Move });
            }
        }
    }

    /// The choice a right-button drag ends with: move, copy, or neither.
    fn show_drop_menu(&mut self, ctx: &egui::Context, out: &mut Vec<Action>) {
        let Some(menu) = &self.drop_menu else { return };
        let what = count_label(&menu.paths);
        let mut choice: Option<Option<Mode>> = None;
        let area = egui::Area::new(egui::Id::unique("dirtle drop menu")).order(egui::Order::Foreground).fixed_pos(menu.at).constrain(true).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(format!("{what} to {}", short_name(&menu.dest))).small().color(theme::TEXT_WEAK));
                for (icon, label, pick) in [
                    (Icon::MoveHere, "Move here", Some(Mode::Move)),
                    (Icon::Copy, "Copy here", Some(Mode::Copy)),
                    (Icon::Cancel, "Cancel", None),
                ] {
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(170.0, 30.0), egui::Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(rect, 6.0, ui.visuals().widgets.hovered.weak_bg_fill);
                    }
                    draw_icon(ui.painter(), egui::Rect::from_min_size(rect.min + egui::vec2(6.0, 5.0), egui::vec2(20.0, 20.0)), icon, theme::TEXT, true);
                    ui.painter().text(rect.left_center() + egui::vec2(36.0, 0.0), Align2::LEFT_CENTER, label, egui::FontId::proportional(14.0), theme::TEXT_STRONG);
                    if resp.clicked() {
                        choice = Some(pick);
                    }
                }
            });
        });
        if choice.is_none() && area.response.clicked_elsewhere() {
            choice = Some(None);
        }
        if let Some(pick) = choice {
            let menu = self.drop_menu.take().expect("checked above");
            if let Some(mode) = pick {
                self.land(Payload::Files(menu.paths), menu.dest, mode, menu.at, out);
            }
        }
    }

    /// Gives the keyboard to the folder filter. The focus itself must move now: the quick-nav
    /// filter still holding it next frame would be read as the user choosing that box again.
    fn focus_folder_filter(&mut self, ctx: &egui::Context) {
        self.nav_focused = false;
        ctx.memory_mut(|m| m.request_focus(filter_id()));
        select_all_text(ctx, filter_id(), self.filter_edit.chars().count());
    }

    /// Keys for the quick-navs list (when its filter has focus): movement, Enter to go, Ctrl+Delete to remove.
    fn nav_keys(&mut self, ctx: &egui::Context, all: &[Nav], visible: &[usize], menu: &mut Vec<Action>) {
        if !self.nav_filter.is_empty() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.nav_filter.clear();
            self.nav_focus = Some(0);
        }
        let base = self.nav_focus.unwrap_or(0) as isize;
        if let Some(vi) = list_move(ctx, base, visible.len(), 1) {
            self.nav_focus = Some(vi);
            self.nav_scroll = true;
        }
        let focused = self.nav_focus.and_then(|vi| visible.get(vi)).copied();
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
            && let Some(ai) = focused {
                menu.push(Action::Navigate(all[ai].path.clone()));
                // Enter hands the keyboard to the folder filter.
                self.focus_folder_filter(ctx);
            }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Delete))
            && let Some(ai) = focused {
                self.remove_nav(ai);
            }
    }

    /// Removes the user nav at `index` into the combined list. Built-in navs are not removable.
    fn remove_nav(&mut self, index: usize) {
        let builtin = self.navs.builtin.len();
        if index < builtin {
            self.toast = Some(("Built-in locations cannot be removed".into(), true, Instant::now()));
            return;
        }
        let name = self.navs.user.get(index - builtin).map(|n| n.name.clone()).unwrap_or_default();
        match self.navs.remove_user(index - builtin) {
            Ok(()) => self.toast = Some((format!("Removed {name}"), false, Instant::now())),
            Err(e) => self.toast = Some((e, true, Instant::now())),
        }
    }

    /// The quick-navs panel: a filter, then the navs. Clicking a nav goes there.
    fn nav_panel(&mut self, ui: &mut egui::Ui, all: &[Nav], menu: &mut Vec<Action>, current: Option<PathBuf>) {
        ui.horizontal(|ui| {
            ui.strong("Quick navs");
            if icon_button(ui, Icon::Plus, "Add current folder to quick navs", "Ctrl+D", current.is_some(), false).clicked()
                && let Some(p) = current {
                    let shown = p.display().to_string();
                    match self.navs.add_user(p) {
                        Ok(()) => self.toast = Some((format!("Added {shown}"), false, Instant::now())),
                        Err(e) => self.toast = Some((e, true, Instant::now())),
                    }
                }
        });
        let visible = visible_navs(all, &self.nav_filter);
        let focus = self.nav_focus.filter(|&f| f < visible.len()).or(if visible.is_empty() { None } else { Some(0) });
        self.nav_focus = focus;

        let mut remove: Option<usize> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (vi, &ai) in visible.iter().enumerate() {
                let nav = &all[ai];
                let resp = nav_row(ui, nav, focus == Some(vi));
                if focus == Some(vi) && std::mem::take(&mut self.nav_scroll) {
                    resp.scroll_to_me(None);
                }
                if resp.clicked() {
                    self.nav_focus = Some(vi);
                    // Navigating hands the keyboard to the folder filter.
                    self.focus_folder_filter(ui.ctx());
                    menu.push(Action::Navigate(nav.path.clone()));
                }
                if let Some(dir) = &nav.path {
                    drop_zone(ui.ctx(), resp.rect, Zone::Dir(dir.clone()));
                }
                if nav.user {
                    resp.context_menu(|ui| {
                        if ui.button("Remove").clicked() {
                            remove = Some(ai);
                            ui.close();
                        }
                    });
                }
            }
        });
        if let Some(ai) = remove {
            self.remove_nav(ai);
        }
    }
}

impl eframe::App for Gui {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Drag and drop with other programs needs the window's handle, which exists by now.
        if self.hub.is_none() && self.hub_tries < 20 {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            self.hub_tries += 1;
            if let Ok(handle) = frame.window_handle()
                && let RawWindowHandle::Win32(w) = handle.as_raw()
            {
                self.hub = dnd::register(w.hwnd.get(), ctx.clone()).ok();
                self.hwnd = w.hwnd.get();
                #[cfg(windows)]
                crate::winshell::watch_paste(self.hwnd);
            }
        }
        ctx.data_mut(|d| d.remove_temp::<Vec<(egui::Rect, Zone)>>(zones_id()));
        // Esc drops a drag, or the question a right-button drag asked.
        if (self.drag.is_some() || self.drop_menu.is_some()) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.drag = None;
            self.drop_menu = None;
        }
        let shared = self.ex.clone();
        let mut guard = shared.lock().unwrap();
        guard.poll();

        // The filter box mirrors the tab's filter. Navigation clears the tab's filter, so the box clears too.
        if self.filter_edit != guard.active_tab().filter {
            self.filter_edit = guard.active_tab().filter.clone();
        }
        // Arriving somewhere, in any view, selects whatever filter text that place has, so
        // typing replaces it.
        let place = (guard.active, guard.active_tab().cur().clone());
        if self.last_place.as_ref() != Some(&place) {
            self.last_place = Some(place);
            self.select_filter = true;
        }

        // Help (F1) and About sit over the window. While one is open it owns the keyboard:
        // list keys are off and the filters do not pull focus back.
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1)) {
            self.help.toggle();
        }
        if (self.help.open || self.about) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if self.about {
                self.about = false;
            } else {
                self.help.open = false;
            }
        }
        let overlay = self.help.open || self.about || self.share.is_open();
        if self.about {
            // Nothing in the About box takes text, so typing must not reach the filter behind it.
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }

        // Global toggles.
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::B)) {
            self.navs_open = !self.navs_open;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::P)) {
            self.preview = !self.preview;
        }
        let current = guard.active_tab().cur().clone();
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::D))
            && let Some(p) = current.clone() {
                let shown = p.display().to_string();
                match self.navs.add_user(p) {
                    Ok(()) => self.toast = Some((format!("Added {shown}"), false, Instant::now())),
                    Err(e) => self.toast = Some((e, true, Instant::now())),
                }
            }

        // Tab / Shift+Tab switch between the quick-navs filter and the folder filter.
        let tab_key = !overlay
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab) || i.consume_key(Modifiers::SHIFT, Key::Tab));
        if tab_key && matches!(self.prompt, Prompt::None) {
            self.nav_focused = !self.nav_focused;
            if self.nav_focused {
                self.navs_open = true;
            }
        }
        // Whichever filter the user clicked owns the keyboard.
        let focused = ctx.memory(|m| m.focused());
        if !tab_key {
            if focused == Some(nav_filter_id()) {
                self.nav_focused = true;
            } else if focused == Some(filter_id()) {
                self.nav_focused = false;
            }
        }
        if !self.navs_open {
            self.nav_focused = false;
        }
        // One of the two filters always has focus; Tab moves it between them.
        // Only the two filter boxes take the keyboard: any other widget that gains focus (Tab
        // moves focus through buttons by default) hands it straight back to the right filter.
        if matches!(self.prompt, Prompt::None) && !overlay {
            let want = if self.nav_focused { nav_filter_id() } else { filter_id() };
            if focused != Some(want) {
                ctx.memory_mut(|m| m.request_focus(want));
                let len = if want == filter_id() { self.filter_edit.chars().count() } else { self.nav_filter.chars().count() };
                select_all_text(&ctx, want, len);
            }
        }

        let all = self.navs.all();
        let visible = visible_navs(&all, &self.nav_filter);
        let mut scroll = std::mem::take(&mut self.scroll_to_focus);
        let grid_cols = if guard.view == ViewMode::Icons { self.icon_cols } else { 1 };
        // Esc closes the by-type file list, before anything else gets the key.
        let close_type_list = !overlay
            && matches!(self.prompt, Prompt::None)
            && self.drag.is_none()
            && guard.view == ViewMode::Types
            && guard.types.pick.is_some()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let mut actions: Vec<Action> = if overlay {
            Vec::new()
        } else {
            keys(&ctx, &guard, &mut self.prompt, &mut self.filter_edit, &mut scroll, !self.nav_focused, grid_cols)
        };
        self.scroll_to_focus = scroll;
        // In the cone tree, where there is no ".." row, Esc goes up to the folder above. Anything
        // else that wants the key (a dialog, the dial, a drag, a filter with text) has it first.
        if !overlay
            && matches!(self.prompt, Prompt::None)
            && self.radial.is_none()
            && self.drag.is_none()
            && self.drop_menu.is_none()
            && !self.nav_focused
            && guard.view == ViewMode::Cone
            && self.filter_edit.is_empty()
            && guard.active_tab().cur().is_some()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            actions.push(Action::Up);
        }
        let mut menu: Vec<Action> = Vec::new();
        // F6, F7 and F8: every file below the folder, by type, by size and by date.
        if !overlay && matches!(self.prompt, Prompt::None) {
            for (key, want) in [(Key::F6, Space::Type), (Key::F7, Space::Size), (Key::F8, Space::Date)] {
                if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key)) && self.go_space(want, guard.view == ViewMode::Types) {
                    menu.push(Action::ToggleTypes);
                }
            }
        }
        if close_type_list {
            menu.push(Action::TypesPick(None));
        }
        if self.nav_focused && self.navs_open && matches!(self.prompt, Prompt::None) && !overlay {
            self.nav_keys(&ctx, &all, &visible, &mut menu);
        }
        let ex: &Explorer = &guard;

        kit_shell::titlebar::resize_grip(ui.ctx());
        resize_edges(ui.ctx());

        // --- Title bar: the commands, then the window controls. The empty middle drags the window.
        egui::Panel::top("titlebar").frame(theme::chrome_frame()).show(ui, |ui| {
            let maximised = ui.ctx().input(|i| i.viewport().maximized).unwrap_or(false);
            ui.horizontal(|ui| {
                ui.add(egui::Image::new(&self.logo).fit_to_exact_size(egui::vec2(18.0, 18.0)));
                ui.label(RichText::new("Dirtle").strong().size(15.0).color(theme::TEXT_STRONG));
                ui.separator();
                let t = ex.active_tab();
                if icon_button(ui, Icon::Sidebar, "Quick navs panel", "Ctrl+B", true, self.navs_open).clicked() {
                    self.navs_open = !self.navs_open;
                }
                if icon_button(ui, Icon::Back, "Back", "Alt+Left", t.index > 0, false).clicked() {
                    menu.push(Action::Back);
                }
                if icon_button(ui, Icon::Forward, "Forward", "Alt+Right", t.index + 1 < t.history.len(), false).clicked() {
                    menu.push(Action::Forward);
                }
                if icon_button(ui, Icon::Up, "Up one folder", "Backspace (filter empty) or Alt+Up", t.cur().is_some(), false).clicked() {
                    menu.push(Action::Up);
                }
                if icon_button(ui, Icon::Refresh, "Refresh", "F5", true, false).clicked() {
                    menu.push(Action::Refresh);
                }
                ui.separator();
                if icon_button(ui, Icon::NewItem, "New folder or file", "Ctrl+N", true, false).clicked() {
                    self.prompt = Prompt::NewItem { is_dir: true, name: "New folder".into() };
                }
                if icon_button(ui, Icon::Cut, "Cut", "Ctrl+X", true, false).clicked() {
                    menu.push(Action::Cut(ex.targets()));
                }
                if icon_button(ui, Icon::Copy, "Copy", "Ctrl+C", true, false).clicked() {
                    menu.push(Action::Copy(ex.targets()));
                }
                if icon_button(ui, Icon::Paste, "Paste", "Ctrl+V", ex.clipboard.is_some(), false).clicked() {
                    menu.push(Action::Paste);
                }
                if icon_button(ui, Icon::Rename, "Rename", "F2", true, false).clicked()
                    && let Some(e) = t.focus.and_then(|vi| t.view.get(vi)).map(|&ei| &t.entries[ei])
                    && !e.is_parent
                {
                    self.prompt = Prompt::Rename(e.path.clone(), e.name.clone());
                }
                if icon_button(ui, Icon::Trash, "Delete (moves to Recycle Bin)", "Ctrl+Delete", true, false).clicked() {
                    menu.push(Action::Delete(ex.targets()));
                }
                ui.separator();
                if icon_button(ui, Icon::Eye, "Show hidden files and folders (also dot-folders and .gitignore'd items)", "Ctrl+H", true, ex.vis.hidden).clicked() {
                    menu.push(Action::SetVisibility(Visibility { hidden: !ex.vis.hidden }));
                }
                ui.separator();
                if icon_button(ui, Icon::Preview, "Preview pane", "Ctrl+P", true, self.preview).clicked() {
                    self.preview = !self.preview;
                }
                ui.separator();
                if icon_button(ui, Icon::Help, "Help: reference topics and tutorials", "F1", true, self.help.open).clicked() {
                    self.help.toggle();
                }
                if icon_button(ui, Icon::Info, "About Dirtle", "", true, self.about).clicked() {
                    self.about = !self.about;
                }
                // The window buttons reach the window's top and right edges, past the bar's margin.
                const BUTTON_W: f32 = 46.0;
                let right = ui.max_rect().right() + 8.0;
                let top = ui.max_rect().top() - 5.0;
                let reserve = 3.0 * BUTTON_W - 8.0;
                let drag_w = (ui.available_width() - reserve - ui.spacing().item_spacing.x).max(0.0);
                let (_, drag) = ui.allocate_exact_size(egui::vec2(drag_w, 28.0), egui::Sense::click_and_drag());
                if drag.drag_started_by(egui::PointerButton::Primary) {
                    ui.ctx().send_viewport_cmd(command_for(WindowAction::StartDrag, maximised));
                }
                if drag.double_clicked() {
                    ui.ctx().send_viewport_cmd(command_for(WindowAction::Toggle, maximised));
                }
                ui.allocate_exact_size(egui::vec2(reserve, 28.0), egui::Sense::hover());
                let slot = |n: f32| {
                    egui::Rect::from_min_size(egui::pos2(right - n * BUTTON_W, top), egui::vec2(BUTTON_W, 28.0 + 10.0))
                };
                if window_button(ui, slot(3.0), Icon::Minimise, "Minimise", false).clicked() {
                    ui.ctx().send_viewport_cmd(command_for(WindowAction::Minimise, maximised));
                }
                let (max_icon, max_tip) = if maximised { (Icon::Restore, "Restore") } else { (Icon::Maximise, "Maximise") };
                if window_button(ui, slot(2.0), max_icon, max_tip, false).clicked() {
                    ui.ctx().send_viewport_cmd(command_for(WindowAction::Toggle, maximised));
                }
                if window_button(ui, slot(1.0), Icon::Close, "Close", true).clicked() {
                    ui.ctx().send_viewport_cmd(command_for(WindowAction::Close, maximised));
                }
            });
        });

        // --- Tab strip
        egui::Panel::top("tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                let pointer = ui.input(|i| i.pointer.hover_pos());
                let mut rects = Vec::new();
                for (i, t) in ex.tabs.iter().enumerate() {
                    // Hover is taken from the tab's rectangle as last drawn.
                    let hovered = pointer.is_some_and(|p| self.tab_rects.get(i).is_some_and(|r| r.contains(p)));
                    let row = ui.horizontal(|ui| {
                        let mut label = RichText::new(t.title());
                        if i == ex.active {
                            label = label.strong();
                        }
                        if ui.selectable_label(i == ex.active, label).clicked() {
                            menu.push(Action::SwitchTab(i));
                        }
                        if ex.tabs.len() > 1
                            && hovered
                            && icon_button(ui, Icon::Close, "Close tab", "Ctrl+W or Ctrl+F4", true, false).clicked()
                        {
                            menu.push(Action::CloseTab(i));
                        }
                    });
                    rects.push(row.response.rect);
                    ui.separator();
                }
                for (i, r) in rects.iter().enumerate() {
                    drop_zone(ui.ctx(), *r, Zone::Tab(i));
                }
                self.tab_rects = rects;
                if icon_button(ui, Icon::Plus, "New tab", "Ctrl+T", true, false).clicked() {
                    menu.push(Action::NewTab);
                }
                ui.add_space(12.0);
                // The path is plain text: clicking it copies it to the clipboard.
                let t = ex.active_tab();
                let path = t.cur().as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "This PC".into());
                let label = egui::Label::new(RichText::new(&path).monospace().color(theme::TEXT_WEAK))
                    .selectable(false)
                    .sense(egui::Sense::click());
                if ui.add(label).on_hover_text("Click to copy the path").clicked() {
                    ui.ctx().copy_text(path.clone());
                    self.toast = Some((format!("Copied {path}"), false, Instant::now()));
                }
                // The views and the three whole-folder views sit at the right of this line.
                // Right-to-left layout adds from the right, so the list is reversed to read Type, Size, Date.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let showing = ex.view == ViewMode::Types;
                    for (icon, tip, key, want) in [
                        (Icon::ByDate, "Files by date: every file in this folder and below it, the most recently created first", "F8", Space::Date),
                        (Icon::BySize, "Files by size: every file in this folder and below it, the biggest first", "F7", Space::Size),
                        (Icon::Types, "Files by type: what each kind of file takes up, in this folder and everything below it", "F6", Space::Type),
                    ] {
                        if icon_button(ui, icon, tip, key, true, showing && self.space() == want).clicked() && self.go_space(want, showing) {
                            menu.push(Action::ToggleTypes);
                        }
                    }
                    ui.separator();
                    // F4 cycles list -> large icons -> treemap -> blocks -> cone tree; each button also switches directly.
                    for (icon, tip, mode) in [
                        (Icon::List, "List view", ViewMode::List),
                        (Icon::Grid, "Large icons view", ViewMode::Icons),
                        (Icon::Treemap, "Treemap view", ViewMode::Treemap),
                        (Icon::Blocks, "Blocks view: a city where bigger items stand taller", ViewMode::Blocks),
                        (Icon::Cone, "Cone tree view: the folder and the folders inside it as a turning 3D tree", ViewMode::Cone),
                    ] {
                        if icon_button(ui, icon, tip, "F4 cycles views", true, ex.view == mode).clicked() {
                            menu.push(Action::SetView(mode));
                        }
                    }
                });
            });
        });

        // --- Filters: the quick-navs filter over the left column, the folder filter over the list.
        egui::Panel::top("filters").show(ui, |ui| {
            ui.horizontal(|ui| {
                if self.navs_open {
                    let nav_edit = ui.add(
                        egui::TextEdit::singleline(&mut self.nav_filter)
                            .id(nav_filter_id())
                            .desired_width(NAV_WIDTH)
                            .hint_text("Filter navs"),
                    );
                    if nav_edit.gained_focus() {
                        select_all_text(ui.ctx(), nav_filter_id(), self.nav_filter.chars().count());
                    }
                    if nav_edit.changed() {
                        // A new filter starts on the first nav, as the folder list does.
                        self.nav_focus = Some(0);
                    }
                }
                let folder = ui.add(
                    egui::TextEdit::singleline(&mut self.filter_edit)
                        .id(filter_id())
                        .desired_width(f32::INFINITY)
                        .hint_text("Filter files and folders"),
                );
                if folder.gained_focus() || std::mem::take(&mut self.select_filter) {
                    select_all_text(ui.ctx(), filter_id(), self.filter_edit.chars().count());
                }
                if folder.changed() {
                    menu.push(Action::SetFilter(self.filter_edit.clone()));
                }
            });
        });

        // --- Status bar
        egui::Panel::bottom("status").frame(theme::chrome_frame()).show(ui, |ui| {
            ui.horizontal(|ui| {
                let t = ex.active_tab();
                let sizes = ex.sizes.lock().unwrap();
                let (mut sel_count, mut sel_size) = (0usize, 0u64);
                for e in &t.entries {
                    if t.selected.contains(&e.path) && !e.is_parent {
                        sel_count += 1;
                        sel_size += explorer::entry_size(e, &sizes);
                    }
                }
                drop(sizes);
                let parent_rows = usize::from(t.view.first().is_some_and(|&i| t.entries[i].is_parent));
                let mut text = format!("{} items", t.view.len() - parent_rows);
                if sel_count > 0 {
                    text += &format!(" · {sel_count} selected ({})", fmt_size(sel_size));
                }
                if let Some((cut, _)) = &ex.clipboard {
                    text += &format!(" · clipboard: {}", if *cut { "cut" } else { "copy" });
                }
                if !t.ignores.is_empty() && !ex.vis.hidden {
                    text += " · .gitignore applied";
                }
                let pending = ex.analyzing();
                if pending > 0 {
                    text += &format!(" · sizing {pending} folder(s)…");
                }
                if t.loading {
                    text += " · loading…";
                }
                ui.label(RichText::new(text).color(theme::TEXT_WEAK));
                if let Some((msg, err, at)) = &self.toast
                    && at.elapsed().as_secs() < 6
                {
                    let rt = RichText::new(msg);
                    ui.label(if *err { rt.color(egui::Color32::LIGHT_RED) } else { rt.color(theme::ACCENT_LIGHT) });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new("F1 Help").small().color(theme::TEXT_WEAK));
                });
            });
        });

        // --- Quick navs (left, collapsible)
        if self.navs_open {
            let current = ex.active_tab().cur().clone();
            egui::Panel::left("navs")
                .resizable(false)
                .default_size(NAV_WIDTH)
                .min_size(NAV_WIDTH)
                .show(ui, |ui| {
                    self.nav_panel(ui, &all, &mut menu, current);
                });
        }

        // --- Large preview of the selected item, beside the list
        if self.preview {
            egui::Panel::right("preview")
                .resizable(true)
                .default_size(300.0)
                .min_size(200.0)
                .show(ui, |ui| {
                    draw_preview(ui, ex, &mut self.thumbs);
                });
        }

        // --- Main area: treemap or virtual list
        egui::CentralPanel::default().show(ui, |ui| {
            let t = ex.active_tab();
            // Anything dropped on the list itself goes into the folder it shows.
            if let Some(dir) = t.cur() {
                drop_zone(ui.ctx(), ui.max_rect(), Zone::Dir(dir.clone()));
            }
            // Right-click anywhere on the list opens the dial at the pointer.
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos())
                && ui.input(|i| i.pointer.secondary_clicked())
                && ui.max_rect().contains(pos)
            {
                self.radial = Some(pos);
                let (config, problem) = crate::menu::load();
                self.menu_config = config;
                if let Some(p) = problem {
                    self.toast = Some((p, true, Instant::now()));
                }
            }
            if let Some(err) = &t.error {
                ui.colored_label(egui::Color32::LIGHT_RED, err);
                return;
            }
            // Moving the focus (keys, clicks, navigation) keeps the focused row on screen.
            let here = (t.cur().clone(), t.focus);
            if self.last_focus.as_ref() != Some(&here) {
                self.last_focus = Some(here);
                self.scroll_to_focus = true;
            }
            if t.cur().is_none() {
                draw_drives(ui, t, &mut menu, ui.input(|i| i.modifiers));
                return;
            }
            if ex.view == ViewMode::Treemap {
                ui.horizontal(|ui| {
                    match &ex.tm_root {
                        None => {
                            let here = t.cur().as_ref().map(|p| p.display().to_string());
                            ui.strong(format!("Treemap: {}", here.unwrap_or_else(|| "This PC".into())));
                        }
                        Some(root) => {
                            ui.strong(format!("Treemap: {}", root.display()));
                            if icon_button(ui, Icon::Up, "Treemap parent folder", "", true, false).clicked() {
                                menu.push(Action::TmUp);
                            }
                            if icon_button(ui, Icon::Close, "Reset treemap to the tab's folder", "", true, false).clicked() {
                                menu.push(Action::TmReset);
                            }
                        }
                    }
                    ui.label("(arrows move, Enter or double-click drills in)");
                });
                draw_treemap(ui, ex, &mut menu);
                return;
            }
            if ex.view == ViewMode::Cone {
                ui.horizontal(|ui| {
                    ui.strong("Cone tree");
                    // How long the tree may go on turning after the last move. Here to be tuned by feel.
                    ui.add(egui::DragValue::new(&mut self.cone.settle).range(0.0..=2.0).speed(0.01).fixed_decimals(2).suffix(" s"))
                        .on_hover_text("Turning time: how long the tree takes to catch up after the mouse stops. Drag to change it.");
                    ui.add(egui::Label::new(RichText::new("The wheel, Up and Down turn the tree, and so does dragging it. Enter goes in, Esc goes up. Ctrl+wheel zooms.").weak()).truncate());
                });
                let sizes = ex.sizes.lock().unwrap();
                let thumbs = &mut self.thumbs;
                let mut icon = |path: &Path, is_dir: bool| thumbs.icon(path, is_dir).map(|t| t.id());
                let shown: Vec<&Path> = t.view.iter().map(|&i| &t.entries[i]).filter(|e| !e.is_parent).map(|e| e.path.as_path()).collect();
                let front = t.focus.and_then(|vi| t.view.get(vi)).map(|&ei| &t.entries[ei]).filter(|e| !e.is_parent).map(|e| e.path.as_path());
                crate::cone::show(ui, &ex.cone, &sizes, &mut self.cone, &shown, front, &mut icon, &mut menu);
                return;
            }
            if ex.view == ViewMode::Types {
                self.types_view(ui, ex, &mut menu);
                return;
            }
            if ex.view == ViewMode::Blocks {
                ui.horizontal(|ui| {
                    ui.strong(format!("Blocks: {}", t.cur().as_ref().map(|p| p.display().to_string()).unwrap_or_default()));
                    ui.weak("Taller means bigger. Arrows move, Enter opens. Scroll to zoom, drag the ground to move.");
                });
                let sizes = ex.sizes.lock().unwrap();
                let got = crate::blocks::show(ui, t, &sizes, &mut self.blocks, &mut menu);
                for (rect, dir) in got.zones {
                    drop_zone(ui.ctx(), rect, Zone::Dir(dir));
                }
                if let Some((path, right)) = got.drag {
                    ui.ctx().data_mut(|d| d.insert_temp(drag_start_id(), DragStart(path, right)));
                }
                if got.measure {
                    // Setting the view again measures the folders now in it.
                    menu.push(Action::SetView(ViewMode::Blocks));
                }
                return;
            }
            if ex.view == ViewMode::Icons {
                let scroll = std::mem::take(&mut self.scroll_to_focus);
                self.icon_cols = icons_view(ui, t, &mut self.thumbs, &mut menu, scroll, ui.input(|i| i.modifiers));
                return;
            }

            let sizes = ex.sizes.lock().unwrap();
            let analyzing = ex.analyzing() > 0;
            let thumbs = &mut self.thumbs;
            let mods = ui.input(|i| i.modifiers);
            let (header_sort, header_asc) = (t.sort, t.ascending);
            let mut builder = TableBuilder::new(ui)
                .striped(true)
                .resizable(true)
                .sense(egui::Sense::click_and_drag())
                .column(Column::remainder().at_least(200.0).clip(true))
                .column(Column::initial(150.0).at_least(110.0))
                .column(Column::initial(120.0).at_least(80.0))
                .column(Column::initial(90.0).at_least(60.0))
                .max_scroll_height(f32::INFINITY)
                .auto_shrink([false, false]);
            if std::mem::take(&mut self.scroll_to_focus)
                && let Some(fi) = t.focus
            {
                // Minimal scroll: the list moves only as far as needed to show the row.
                builder = builder.scroll_to_row(fi, None);
            }

            builder
                .header(22.0, |mut header| {
                    // The whole heading cell is the click target, not just the text.
                    let mut sort_btn = |ui: &mut egui::Ui, key: SortKey, label: &str| {
                        let rect = ui.max_rect();
                        let resp = ui.interact(rect, ui.scope_id().with(label), egui::Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(rect, 2.0, ui.visuals().widgets.hovered.weak_bg_fill);
                        }
                        let active = header_sort == key;
                        let arrow = match (active, header_asc) {
                            (true, true) => " ▲",
                            (true, false) => " ▼",
                            _ => "",
                        };
                        let mut text = RichText::new(format!("{label}{arrow}"));
                        if active {
                            text = text.strong();
                        }
                        ui.add(egui::Label::new(text).selectable(false));
                        if resp.clicked() {
                            menu.push(Action::Sort(key));
                        }
                    };
                    header.col(|ui| sort_btn(ui, SortKey::Name, "Name"));
                    header.col(|ui| sort_btn(ui, SortKey::Modified, "Modified"));
                    header.col(|ui| sort_btn(ui, SortKey::Type, "Type"));
                    header.col(|ui| sort_btn(ui, SortKey::Size, "Size"));
                })
                .body(|body| {
                    // Virtual: only the visible rows are built.
                    body.rows(ROW_H, t.view.len(), |mut row| {
                        let vi = row.index();
                        let e = &t.entries[t.view[vi]];
                        row.set_selected(t.selected.contains(&e.path));
                        row.col(|ui| {
                            ui.horizontal(|ui| {
                                row_icon(ui, e, thumbs);
                                // Non-selectable text: clicks go to the row, not a text cursor.
                                ui.add(egui::Label::new(&e.name).selectable(false).truncate());
                            });
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(fmt_time(e.modified)).selectable(false));
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(type_label(e)).selectable(false));
                        });
                        row.col(|ui| {
                            let size = if e.is_parent {
                                String::new()
                            } else if e.is_dir {
                                match sizes.get(&e.path) {
                                    Some(&s) => fmt_size(s),
                                    None if analyzing => "…".into(),
                                    None => String::new(),
                                }
                            } else {
                                fmt_size(e.size)
                            };
                            ui.add(egui::Label::new(size).selectable(false));
                        });
                        let resp = row.response();
                        if !e.is_parent {
                            drag_source(&resp, &e.path);
                        }
                        if e.is_dir {
                            drop_zone(&resp.ctx, resp.rect, Zone::Dir(e.path.clone()));
                        }
                        if resp.double_clicked() {
                            menu.push(Action::Open(e.path.clone()));
                        } else if resp.clicked() {
                            menu.push(Action::SelectRow { index: vi, ctrl: mods.ctrl, shift: mods.shift });
                        }

                        if resp.secondary_clicked() && !t.selected.contains(&e.path) {
                            menu.push(Action::SelectRow { index: vi, ctrl: false, shift: false });
                        }
                    });
                });
        });

        self.drags_and_drops(&ctx, ex, &mut menu);
        self.show_drop_menu(&ctx, &mut menu);

        // About and Help sit over the window.
        if self.about {
            let art = self.about_art.get_or_insert_with(|| about::Art::load(&ctx));
            match about::show(&ctx, &self.logo, art) {
                Some(AboutEvent::Close) => self.about = false,
                Some(AboutEvent::Help(slug)) => {
                    self.about = false;
                    self.help.open_at(slug);
                }
                Some(AboutEvent::Copied(msg)) => self.toast = Some((msg, false, Instant::now())),
                None => {}
            }
        }
        self.help.show(&ctx);
        if let Some((message, is_error)) = self.share.show(&ctx) {
            self.toast = Some((message, is_error, Instant::now()));
        }

        // The right-click dial.
        if let Some(at) = self.radial {
            self.dial(&ctx, at, ex, &mut menu);
        }

        // Dialogs and actions run after drawing, while the lock is still held.
        let here = guard.active_tab().cur().clone();
        // A delete that the "Delete this file?" dialog has just agreed to.
        let mut agreed: Option<Vec<PathBuf>> = None;
        if let Some(a) = draw_prompt(&ctx, &mut self.prompt, here.as_deref()) {
            if let (Action::Delete(paths), ViewMode::Types) = (&a, guard.view) {
                agreed = Some(paths.clone());
            }
            actions.push(a);
        }
        actions.extend(menu);
        if guard.view == ViewMode::Types {
            // In the by-type view, Delete means the files chosen in its list, never the hidden folder
            // selection. On the ring of files it means the file at the front, and asks first.
            let on_ring = self.types_look == TypesLook::Files;
            // The chosen files are copied out only when something is about to delete them.
            let deleting = actions.iter().any(|a| matches!(a, Action::Delete(_)));
            let chosen: Vec<PathBuf> = if on_ring {
                agreed.clone().unwrap_or_default()
            } else if deleting {
                self.type_sel.iter().cloned().collect()
            } else {
                Vec::new()
            };
            let mut ask = false;
            actions.retain_mut(|a| match a {
                Action::Delete(paths) if on_ring => {
                    let go = agreed.as_ref() == Some(paths);
                    ask |= !go;
                    go
                }
                Action::Delete(paths) => {
                    *paths = chosen.clone();
                    !paths.is_empty()
                }
                Action::Cut(_) | Action::Rename { .. } => false,
                Action::SelectAll => {
                    if let Some(g) = guard.types.picked() {
                        self.type_sel = g.files.iter().map(|f| f.path.clone()).collect();
                    }
                    false
                }
                _ => true,
            });
            if ask && let Some(f) = self.files.get(self.ring.at) {
                self.prompt = Prompt::Remove(f.path.clone(), f.size);
            }
            if actions.iter().any(|a| matches!(a, Action::Delete(_))) {
                self.toast = Some((format!("Moved {} to the Recycle Bin", count_label(&chosen)), false, Instant::now()));
                self.type_sel.clear();
                self.type_anchor = None;
            }
        }
        for a in actions {
            if let Err(e) = guard.apply(a) {
                self.toast = Some((e, true, Instant::now()));
            }
        }
        if let Some(e) = guard.job_error.take() {
            self.toast = Some((e, true, Instant::now()));
        }
        // Asked after the actions have run, so what they started is seen at once: a folder
        // being read is looked at every frame, sizes being measured ten times a second.
        let (loading, measuring) = (guard.loads_busy(), guard.analyzing() > 0);
        drop(guard);

        self.serve_mcp(&ctx);

        #[cfg(windows)]
        if let Some(n) = self.native.take() {
            self.run_native(n);
        }

        ctx.request_repaint_after(Duration::from_millis(if loading { 16 } else if measuring { 100 } else { 400 }));
    }
}

#[cfg(all(test, windows))]
mod path_entry_tests {
    use super::resolve_typed_path;
    use std::path::{Path, PathBuf};

    #[test]
    fn typed_paths_go_as_far_as_they_exist() {
        let base = Path::new(r"C:\Windows\System32");
        // Up one, then into a folder that exists.
        assert_eq!(resolve_typed_path(base, r"..\Boot"), (PathBuf::from(r"C:\Windows\Boot"), String::new()));
        // A missing folder stops the walk and is left as the filter text.
        assert_eq!(
            resolve_typed_path(base, r"..\nope\deeper"),
            (PathBuf::from(r"C:\Windows"), r"nope\deeper".to_string())
        );
        // Drive-absolute paths start at the drive root.
        assert_eq!(resolve_typed_path(base, r"C:\Windows\Boot"), (PathBuf::from(r"C:\Windows\Boot"), String::new()));
    }
}
