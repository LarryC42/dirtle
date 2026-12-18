//! egui front end. It only draws `Explorer` state and turns user input into `Action`s.

use crate::explorer::{self, fmt_size, squarify, Action, Explorer, Rect2, SortKey, ViewMode, Visibility};
use crate::about::{self, AboutEvent};
use crate::help::Help;
use crate::theme;
use crate::thumbs::Thumbs;
use kit_shell::radial::{self, Outcome};
use kit_shell::titlebar::{command_for, WindowAction};
use crate::navs::{Nav, NavIcon, NavStore};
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
}

pub struct Gui {
    ex: Arc<Mutex<Explorer>>,
    prompt: Prompt,
    filter_edit: String,
    /// Set by keyboard moves so the table scrolls the focused row into view.
    scroll_to_focus: bool,
    /// Where the right-click dial is open (screen position), if it is.
    radial: Option<egui::Pos2>,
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
                prompt: Prompt::None,
                filter_edit: String::new(),
                scroll_to_focus: false,
                last_focus: None,
                radial: None,
                tab_rects: Vec::new(),
                logo,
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

/// Files on the clipboard, as text: one path per line.
fn clipboard_text(paths: &[PathBuf]) -> String {
    paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n")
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

/// Icons drawn with the painter, so they stay crisp at any scale and need no font.
#[derive(Clone, Copy)]
enum Icon {
    Back,
    Forward,
    Up,
    Refresh,
    Plus,
    Close,
    NewItem,
    Cut,
    Copy,
    Paste,
    Rename,
    Trash,
    Eye,
    List,
    Treemap,
    Preview,
    Sidebar,
    Grid,
    Minimise,
    Maximise,
    Restore,
    Launch,
    Info,
    Help,
}

fn draw_icon(p: &egui::Painter, r: egui::Rect, icon: Icon, color: egui::Color32) {
    let pt = |x: f32, y: f32| r.min + egui::vec2(x * r.width(), y * r.height());
    let st = egui::Stroke::new(1.3, color);
    let line = |a: (f32, f32), b: (f32, f32)| p.line_segment([pt(a.0, a.1), pt(b.0, b.1)], st);
    let rect = |a: (f32, f32), b: (f32, f32)| {
        p.rect_stroke(egui::Rect::from_min_max(pt(a.0, a.1), pt(b.0, b.1)), 1.0, st, egui::StrokeKind::Inside)
    };
    match icon {
        Icon::Back => {
            line((0.85, 0.5), (0.15, 0.5));
            line((0.15, 0.5), (0.45, 0.2));
            line((0.15, 0.5), (0.45, 0.8));
        }
        Icon::Forward => {
            line((0.15, 0.5), (0.85, 0.5));
            line((0.85, 0.5), (0.55, 0.2));
            line((0.85, 0.5), (0.55, 0.8));
        }
        Icon::Up => {
            line((0.5, 0.85), (0.5, 0.15));
            line((0.5, 0.15), (0.2, 0.45));
            line((0.5, 0.15), (0.8, 0.45));
        }
        Icon::Refresh => {
            let n = 24;
            let pts: Vec<egui::Pos2> = (0..=n)
                .map(|i| {
                    let a = (-60.0 + 290.0 * i as f32 / n as f32).to_radians();
                    pt(0.5 + 0.34 * a.cos(), 0.5 + 0.34 * a.sin())
                })
                .collect();
            let tip = pts[n];
            let dir = (pts[n - 1] - tip).normalized();
            p.add(egui::Shape::line(pts, st));
            // Arrowhead: two short strokes rotated about +/-37 degrees from the tangent.
            let len = r.width() * 0.24;
            for s in [-1.0f32, 1.0] {
                let rot = egui::vec2(dir.x * 0.8 - s * dir.y * 0.6, dir.y * 0.8 + s * dir.x * 0.6);
                p.line_segment([tip, tip + rot * len], st);
            }
        }
        Icon::Plus => {
            line((0.5, 0.18), (0.5, 0.82));
            line((0.18, 0.5), (0.82, 0.5));
        }
        Icon::Close => {
            line((0.2, 0.2), (0.8, 0.8));
            line((0.8, 0.2), (0.2, 0.8));
        }
        Icon::NewItem => {
            p.circle_stroke(pt(0.5, 0.5), r.width() * 0.45, st);
            line((0.5, 0.28), (0.5, 0.72));
            line((0.28, 0.5), (0.72, 0.5));
        }
        Icon::Cut => {
            let rad = r.width() * 0.13;
            p.circle_stroke(pt(0.3, 0.72), rad, st);
            p.circle_stroke(pt(0.7, 0.72), rad, st);
            line((0.37, 0.62), (0.7, 0.18));
            line((0.63, 0.62), (0.3, 0.18));
        }
        Icon::Copy => {
            rect((0.15, 0.15), (0.62, 0.62));
            rect((0.38, 0.38), (0.85, 0.85));
        }
        Icon::Paste => {
            rect((0.2, 0.22), (0.8, 0.88));
            p.rect_filled(egui::Rect::from_min_max(pt(0.36, 0.1), pt(0.64, 0.28)), 1.0, color);
        }
        Icon::Rename => {
            let thick = egui::Stroke::new(2.2, color);
            p.line_segment([pt(0.2, 0.8), pt(0.7, 0.3)], thick);
            p.line_segment([pt(0.7, 0.3), pt(0.84, 0.16)], thick);
            line((0.14, 0.9), (0.3, 0.84));
        }
        Icon::Trash => {
            line((0.15, 0.26), (0.85, 0.26));
            line((0.4, 0.26), (0.4, 0.13));
            line((0.4, 0.13), (0.6, 0.13));
            line((0.6, 0.13), (0.6, 0.26));
            rect((0.25, 0.3), (0.75, 0.88));
            line((0.42, 0.42), (0.42, 0.76));
            line((0.58, 0.42), (0.58, 0.76));
        }
        Icon::Eye => {
            let curve = |sign: f32| -> Vec<egui::Pos2> {
                (0..=12)
                    .map(|i| {
                        let t = i as f32 / 12.0;
                        pt(0.1 + 0.8 * t, 0.5 - sign * 0.3 * (std::f32::consts::PI * t).sin())
                    })
                    .collect()
            };
            p.add(egui::Shape::line(curve(1.0), st));
            p.add(egui::Shape::line(curve(-1.0), st));
            p.circle_filled(pt(0.5, 0.5), r.width() * 0.13, color);
        }
        Icon::List => {
            for y in [0.25, 0.5, 0.75] {
                p.circle_filled(pt(0.16, y), r.width() * 0.06, color);
                line((0.34, y), (0.86, y));
            }
        }
        Icon::Preview => {
            rect((0.12, 0.18), (0.88, 0.82));
            p.add(egui::Shape::line(
                [(0.2, 0.72), (0.42, 0.45), (0.56, 0.6), (0.66, 0.5), (0.8, 0.72)].map(|(x, y)| pt(x, y)).to_vec(),
                st,
            ));
        }
        Icon::Minimise => {
            line((0.2, 0.5), (0.8, 0.5));
        }
        Icon::Maximise => {
            rect((0.2, 0.2), (0.8, 0.8));
        }
        Icon::Restore => {
            rect((0.3, 0.2), (0.8, 0.7));
            rect((0.2, 0.3), (0.7, 0.8));
        }
        Icon::Launch => {
            rect((0.14, 0.3), (0.7, 0.86));
            line((0.4, 0.6), (0.88, 0.12));
            line((0.5, 0.12), (0.88, 0.12));
            line((0.88, 0.12), (0.88, 0.5));
        }
        Icon::Help => {
            p.text(r.center(), Align2::CENTER_CENTER, "?", egui::FontId::proportional(r.height() * 1.05), color);
        }
        Icon::Info => {
            line((0.5, 0.42), (0.5, 0.84));
            p.circle_filled(r.min + egui::vec2(0.5 * r.width(), 0.2 * r.height()), 1.5, color);
        }
        Icon::Grid => {
            for (x, y) in [(0.12, 0.12), (0.56, 0.12), (0.12, 0.56), (0.56, 0.56)] {
                rect((x, y), (x + 0.32, y + 0.32));
            }
        }
        Icon::Sidebar => {
            rect((0.12, 0.18), (0.88, 0.82));
            line((0.38, 0.18), (0.38, 0.82));
        }
        Icon::Treemap => {
            rect((0.15, 0.15), (0.55, 0.55));
            rect((0.6, 0.15), (0.85, 0.5));
            rect((0.6, 0.55), (0.85, 0.85));
            rect((0.15, 0.6), (0.55, 0.85));
        }
    }
}

/// A drawn icon button with a rich tooltip: the name in bold and its shortcut underneath.
/// Disabled buttons stay hoverable so the tooltip still explains them.
/// A window control: 46 points wide. Close turns red on hover, as Windows' own does.
fn window_button(ui: &mut egui::Ui, icon: Icon, tip: &str, danger: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(46.0, 28.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let visuals = ui.visuals();
        let mut color = visuals.text_color();
        let p = ui.painter();
        if resp.hovered() {
            if danger {
                p.rect_filled(rect, 0.0, egui::Color32::from_rgb(196, 43, 28));
                color = egui::Color32::WHITE;
            } else {
                p.rect_filled(rect, 0.0, visuals.widgets.hovered.weak_bg_fill);
            }
        }
        draw_icon(p, egui::Rect::from_center_size(rect.center(), egui::vec2(10.0, 10.0)), icon, color);
    }
    resp.on_hover_text(tip)
}

fn icon_button(ui: &mut egui::Ui, icon: Icon, tip: &str, keys: &str, enabled: bool, active: bool) -> egui::Response {
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(28.0, 26.0), sense);
    if ui.is_rect_visible(rect) {
        let visuals = ui.visuals();
        let p = ui.painter();
        if active {
            p.rect_filled(rect, 4.0, visuals.selection.bg_fill);
        } else if enabled && resp.hovered() {
            p.rect_filled(rect, 4.0, visuals.widgets.hovered.weak_bg_fill);
        }
        let color = if enabled { visuals.text_color() } else { visuals.weak_text_color() };
        draw_icon(p, rect.shrink(5.0), icon, color);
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

/// Draws a quick-nav icon in `r`, in the same line-art style as the toolbar icons.
fn draw_nav_icon(p: &egui::Painter, r: egui::Rect, kind: NavIcon, color: egui::Color32) {
    let pt = |x: f32, y: f32| r.min + egui::vec2(x * r.width(), y * r.height());
    let st = egui::Stroke::new(1.3, color);
    let line = |a: (f32, f32), b: (f32, f32)| p.line_segment([pt(a.0, a.1), pt(b.0, b.1)], st);
    let rect = |a: (f32, f32), b: (f32, f32)| {
        p.rect_stroke(egui::Rect::from_min_max(pt(a.0, a.1), pt(b.0, b.1)), 1.0, st, egui::StrokeKind::Inside)
    };
    match kind {
        NavIcon::Folder => {
            p.rect_filled(egui::Rect::from_min_max(pt(0.05, 0.22), pt(0.42, 0.36)), 2.0, color);
            p.rect_filled(egui::Rect::from_min_max(pt(0.05, 0.3), pt(0.95, 0.85)), 2.0, color);
        }
        NavIcon::Computer => {
            rect((0.1, 0.15), (0.9, 0.7));
            line((0.5, 0.7), (0.5, 0.85));
            line((0.3, 0.88), (0.7, 0.88));
        }
        NavIcon::Desktop => {
            rect((0.08, 0.12), (0.92, 0.72));
            line((0.08, 0.56), (0.92, 0.56));
            line((0.3, 0.86), (0.7, 0.86));
        }
        NavIcon::Home => {
            line((0.08, 0.5), (0.5, 0.12));
            line((0.5, 0.12), (0.92, 0.5));
            rect((0.22, 0.5), (0.78, 0.9));
        }
        NavIcon::Documents => {
            rect((0.2, 0.08), (0.8, 0.92));
            line((0.33, 0.35), (0.67, 0.35));
            line((0.33, 0.5), (0.67, 0.5));
            line((0.33, 0.65), (0.67, 0.65));
        }
        NavIcon::Downloads => {
            line((0.5, 0.1), (0.5, 0.62));
            line((0.3, 0.45), (0.5, 0.65));
            line((0.7, 0.45), (0.5, 0.65));
            line((0.12, 0.7), (0.12, 0.9));
            line((0.88, 0.7), (0.88, 0.9));
            line((0.12, 0.9), (0.88, 0.9));
        }
        NavIcon::Pictures => {
            rect((0.08, 0.15), (0.92, 0.85));
            line((0.2, 0.72), (0.42, 0.45));
            line((0.42, 0.45), (0.56, 0.6));
            line((0.56, 0.6), (0.8, 0.4));
        }
        NavIcon::Music => {
            p.circle_filled(pt(0.3, 0.75), r.width() * 0.14, color);
            line((0.44, 0.75), (0.44, 0.15));
            line((0.44, 0.15), (0.78, 0.25));
        }
        NavIcon::Videos => {
            rect((0.08, 0.2), (0.92, 0.8));
            p.add(egui::Shape::convex_polygon(
                vec![pt(0.42, 0.35), pt(0.42, 0.65), pt(0.66, 0.5)],
                color,
                egui::Stroke::NONE,
            ));
        }
        NavIcon::Drive => {
            rect((0.08, 0.25), (0.92, 0.75));
            p.circle_filled(pt(0.75, 0.6), r.width() * 0.06, color);
            line((0.2, 0.6), (0.55, 0.6));
        }
    }
}

/// One quick-nav row: icon, then name. Highlighted when it has the focus.
fn nav_row(ui: &mut egui::Ui, nav: &Nav, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let visuals = ui.visuals();
        let p = ui.painter();
        if selected {
            p.rect_filled(rect, 4.0, visuals.selection.bg_fill);
        } else if resp.hovered() {
            p.rect_filled(rect, 4.0, visuals.widgets.hovered.weak_bg_fill);
        }
        let color = visuals.text_color();
        let icon = egui::Rect::from_center_size(egui::pos2(rect.left() + 12.0, rect.center().y), egui::vec2(16.0, 16.0));
        draw_nav_icon(p, icon, nav.icon, color);
        p.text(
            egui::pos2(rect.left() + 28.0, rect.center().y),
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

/// This PC: one card per drive, with a bar for how full it is and its size and free space.
fn draw_drives(ui: &mut egui::Ui, t: &explorer::Tab, out: &mut Vec<Action>, mods: Modifiers) {
    if t.view.is_empty() {
        ui.label("No drives found.");
        return;
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for (vi, &ei) in t.view.iter().enumerate() {
            let e = &t.entries[ei];
            let space = explorer::drive_space(&e.path);
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 64.0), egui::Sense::click());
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
    OpenExternal,
    Cut,
    Copy,
    Paste,
    Rename,
    Delete,
    New,
}

/// A list row's icon: the thumbnail for an image, otherwise the file's shell icon. Both load
/// in the background, so a row shows its shell icon until its thumbnail is ready.
fn row_icon(ui: &mut egui::Ui, e: &explorer::Entry, thumbs: &mut Thumbs) {
    const SIDE: f32 = 18.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(SIDE, SIDE), egui::Sense::hover());
    if e.is_parent {
        draw_icon(ui.painter(), rect.shrink(2.0), Icon::Up, theme::ACCENT_LIGHT);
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
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(TILE_W, TILE_H), egui::Sense::click());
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

    if let Some((i, size)) = hovered {
        let e = &entries[i];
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
fn draw_prompt(ctx: &egui::Context, prompt: &mut Prompt) -> Option<Action> {
    let title = match prompt {
        Prompt::None => return None,
        Prompt::NewItem { .. } => "New",
        Prompt::Rename(..) => "Rename",
    };
    let mut open = true;
    let mut ok = false;
    let mut cancel = false;
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .open(&mut open)
        .show(ctx, |ui| {
            if let Prompt::NewItem { is_dir, name } = prompt {
                let before = *is_dir;
                ui.horizontal(|ui| {
                    ui.radio_value(is_dir, true, "Folder");
                    ui.radio_value(is_dir, false, "File");
                });
                // Swap the default name when switching kinds, but keep anything the user typed.
                if *is_dir != before && (name == "New folder" || name == "New file.txt") {
                    *name = if *is_dir { "New folder".into() } else { "New file.txt".into() };
                }
            }
            let resp = match prompt {
                Prompt::NewItem { name, .. } | Prompt::Rename(_, name) => ui.text_edit_singleline(name),
                Prompt::None => return,
            };
            resp.request_focus();
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                ok = true;
            }
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    ok = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
    if !(ok || cancel || !open) {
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
        Prompt::None => None,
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
        ctx.memory_mut(|m| m.request_focus(filter_id()));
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
    // Ctrl+C, Ctrl+X and Ctrl+V arrive as copy, cut and paste events rather than key presses.
    // With an empty filter they act on files. A paste is a file paste only when the clipboard
    // still holds the paths Dirtle put there; any other text goes into the filter (a pasted path).
    if filter_empty && dir_keys {
        let ours = ex.clipboard.as_ref().map(|(_, paths)| clipboard_text(paths));
        let (mut copy, mut cut, mut paste) = (false, false, false);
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
                egui::Event::Paste(text) if ours.as_deref() == Some(text.trim()) => {
                    paste = true;
                    false
                }
                _ => true,
            });
        });
        if copy {
            out.push(Action::Copy(ex.targets()));
        }
        if cut {
            out.push(Action::Cut(ex.targets()));
        }
        if paste {
            out.push(Action::Paste);
        }
    }
    out
}

impl Gui {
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
                // Enter hands the keyboard back to the folder list.
                self.nav_focused = false;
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
                    self.nav_focused = false;
                    menu.push(Action::Navigate(nav.path.clone()));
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
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let shared = self.ex.clone();
        let mut guard = shared.lock().unwrap();
        guard.poll();

        // The filter box mirrors the tab's filter. Navigation clears the tab's filter, so the box clears too.
        if self.filter_edit != guard.active_tab().filter {
            self.filter_edit = guard.active_tab().filter.clone();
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
        let overlay = self.help.open || self.about;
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
        let mut actions: Vec<Action> = if overlay {
            Vec::new()
        } else {
            keys(&ctx, &guard, &mut self.prompt, &mut self.filter_edit, &mut scroll, !self.nav_focused, grid_cols)
        };
        self.scroll_to_focus = scroll;
        let mut menu: Vec<Action> = Vec::new();
        if self.nav_focused && self.navs_open && matches!(self.prompt, Prompt::None) && !overlay {
            self.nav_keys(&ctx, &all, &visible, &mut menu);
        }
        let ex: &Explorer = &guard;
        let busy = ex.is_busy();

        kit_shell::titlebar::resize_grip(ui.ctx());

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
                // F4 cycles list -> large icons -> treemap; each button also switches directly.
                for (icon, tip, mode) in [
                    (Icon::List, "List view", ViewMode::List),
                    (Icon::Grid, "Large icons view", ViewMode::Icons),
                    (Icon::Treemap, "Treemap view", ViewMode::Treemap),
                ] {
                    if icon_button(ui, icon, tip, "F4 cycles views", true, ex.view == mode).clicked() {
                        menu.push(Action::SetView(mode));
                    }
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
                let drag_w = (ui.available_width() - 3.0 * (46.0 + ui.spacing().item_spacing.x)).max(0.0);
                let (_, drag) = ui.allocate_exact_size(egui::vec2(drag_w, 28.0), egui::Sense::click_and_drag());
                if drag.drag_started_by(egui::PointerButton::Primary) {
                    ui.ctx().send_viewport_cmd(command_for(WindowAction::StartDrag, maximised));
                }
                if drag.double_clicked() {
                    ui.ctx().send_viewport_cmd(command_for(WindowAction::Toggle, maximised));
                }
                if window_button(ui, Icon::Minimise, "Minimise", false).clicked() {
                    ui.ctx().send_viewport_cmd(command_for(WindowAction::Minimise, maximised));
                }
                let (max_icon, max_tip) = if maximised { (Icon::Restore, "Restore") } else { (Icon::Maximise, "Maximise") };
                if window_button(ui, max_icon, max_tip, false).clicked() {
                    ui.ctx().send_viewport_cmd(command_for(WindowAction::Toggle, maximised));
                }
                if window_button(ui, Icon::Close, "Close window", true).clicked() {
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
                if folder.gained_focus() {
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
            // Right-click anywhere on the list opens the dial at the pointer.
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos())
                && ui.input(|i| i.pointer.secondary_clicked())
                && ui.max_rect().contains(pos)
            {
                self.radial = Some(pos);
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
                    ui.label("(double-click a folder to drill in)");
                });
                draw_treemap(ui, ex, &mut menu);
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
                .sense(egui::Sense::click())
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

        // The right-click dial. Its picks do what the matching toolbar button does.
        if let Some(at) = self.radial {
            let no_target = if ex.targets().is_empty() { Some("Select something first".to_string()) } else { None };
            let items = vec![
                radial::Item::new(Icon::Forward, "Open", DialCmd::Open).disabled(no_target.clone()),
                radial::Item::new(Icon::Launch, "Open in Explorer", DialCmd::OpenExternal).disabled(no_target.clone()),
                radial::Item::new(Icon::Cut, "Cut", DialCmd::Cut).disabled(no_target.clone()),
                radial::Item::new(Icon::Copy, "Copy", DialCmd::Copy).disabled(no_target.clone()),
                radial::Item::new(Icon::Paste, "Paste", DialCmd::Paste)
                    .disabled(ex.clipboard.is_none().then(|| "Nothing to paste".to_string())),
                radial::Item::new(Icon::Rename, "Rename", DialCmd::Rename).disabled(no_target.clone()),
                radial::Item::new(Icon::Trash, "Delete", DialCmd::Delete).disabled(no_target.clone()),
                radial::Item::new(Icon::NewItem, "New folder or file", DialCmd::New),
            ];
            match radial::show(&ctx, at, None, items, Vec::new(), Vec::new(), |p, icon, r, c| {
                draw_icon(p, r, *icon, c)
            }) {
                Some(Outcome::Picked(cmd)) => {
                    self.radial = None;
                    let t = ex.active_tab();
                    let first = ex.targets().into_iter().next();
                    match cmd {
                        DialCmd::Open => menu.extend(first.map(Action::Open)),
                        DialCmd::OpenExternal => menu.extend(first.map(Action::OpenExternal)),
                        DialCmd::Cut => menu.push(Action::Cut(ex.targets())),
                        DialCmd::Copy => menu.push(Action::Copy(ex.targets())),
                        DialCmd::Paste => menu.push(Action::Paste),
                        DialCmd::Delete => menu.push(Action::Delete(ex.targets())),
                        DialCmd::Rename => {
                            if let Some(e) = t.focus.and_then(|vi| t.view.get(vi)).map(|&ei| &t.entries[ei])
                                && !e.is_parent
                            {
                                self.prompt = Prompt::Rename(e.path.clone(), e.name.clone());
                            }
                        }
                        DialCmd::New => self.prompt = Prompt::NewItem { is_dir: true, name: "New folder".into() },
                    }
                }
                Some(Outcome::Close) => self.radial = None,
                None => {}
            }
        }

        // Dialogs and actions run after drawing, while the lock is still held.
        if let Some(a) = draw_prompt(&ctx, &mut self.prompt) {
            actions.push(a);
        }
        actions.extend(menu);
        for a in actions {
            // Copied and cut files also go to the Windows clipboard, as their paths. That text
            // is how a later Ctrl+V knows the clipboard still holds files.
            if let Action::Copy(paths) | Action::Cut(paths) = &a
                && !paths.is_empty()
            {
                ctx.copy_text(clipboard_text(paths));
            }
            if let Err(e) = guard.apply(a) {
                self.toast = Some((e, true, Instant::now()));
            }
        }
        drop(guard);

        ctx.request_repaint_after(Duration::from_millis(if busy { 100 } else { 400 }));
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
