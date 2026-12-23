//! The Blocks view: the folder as a small city of glass blocks, seen from above at an angle.
//! Each item is a block, as tall as it is big. Blocks of a kind stand together in a district.

use crate::explorer::{fmt_size, Action, Tab};
use crate::theme;
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Stroke, Vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

/// The districts, in the order they are laid out.
pub const DISTRICTS: [&str; 8] = ["Folders", "Pictures", "Documents", "Code", "Media", "Archives", "Programs", "Other"];

pub const COLOURS: [Color32; 8] = [
    Color32::from_rgb(255, 190, 84),
    Color32::from_rgb(176, 148, 255),
    Color32::from_rgb(96, 208, 255),
    Color32::from_rgb(98, 232, 186),
    Color32::from_rgb(255, 128, 168),
    Color32::from_rgb(255, 150, 92),
    Color32::from_rgb(122, 156, 255),
    Color32::from_rgb(150, 172, 204),
];

/// Tallest block, in cells.
const MAX_H: f32 = 4.0;
/// Height of an empty item: a slab.
const MIN_H: f32 = 0.22;

/// Which district an item belongs to.
pub fn district(is_dir: bool, ext: &str) -> usize {
    if is_dir {
        return 0;
    }
    // Lower-cased on the stack: this is asked for every item on every frame. No extension
    // listed below is longer than the buffer, so a longer one is "Other" at once.
    let ext = ext.trim_start_matches('.').as_bytes();
    let mut buf = [0u8; 8];
    if ext.len() > buf.len() {
        return 7;
    }
    let low = &mut buf[..ext.len()];
    low.copy_from_slice(ext);
    low.make_ascii_lowercase();
    match std::str::from_utf8(low).unwrap_or("") {
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "ico" | "tif" | "tiff" | "heic" | "psd" | "raw" => 1,
        "txt" | "md" | "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "rtf" | "odt" | "csv" | "epub" | "log" => 2,
        "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "h" | "cpp" | "hpp" | "cs" | "java" | "go" | "rb" | "php" | "html" | "css" | "json" | "toml"
        | "yaml" | "yml" | "xml" | "sh" | "ps1" | "sql" | "lua" | "kt" | "swift" | "ini" | "cfg" | "lock" => 3,
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "wma" | "mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "m4v" => 4,
        "zip" | "7z" | "rar" | "tar" | "gz" | "bz2" | "xz" | "zst" | "iso" | "cab" => 5,
        "exe" | "dll" | "msi" | "bat" | "cmd" | "com" | "sys" | "lnk" | "url" | "appx" | "msix" => 6,
        _ => 7,
    }
}

/// One item going into the city.
pub struct Item {
    pub district: usize,
    pub size: u64,
}

/// The ground a district stands on, in cells.
#[derive(Debug, Clone, PartialEq)]
pub struct Plot {
    pub district: usize,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub d: u32,
    pub count: usize,
}

/// One block: which item, the cell it stands on, and how tall it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub item: usize,
    pub district: usize,
    pub x: u32,
    pub y: u32,
    pub h: f32,
}

#[derive(Debug, Default)]
pub struct City {
    pub plots: Vec<Plot>,
    pub blocks: Vec<Block>,
    pub w: u32,
    pub d: u32,
}

/// Lays the items out. Each district is a near-square plot with its biggest items at the
/// back; plots sit in rows with a street between them.
pub fn layout(items: &[Item]) -> City {
    let mut groups: Vec<Vec<usize>> = vec![Vec::new(); DISTRICTS.len()];
    for (i, it) in items.iter().enumerate() {
        groups[it.district].push(i);
    }
    let biggest = items.iter().map(|i| i.size).max().unwrap_or(0);
    let scale = ((biggest + 1) as f32).ln().max(1.0);
    let dims = |n: usize| {
        let cols = (n as f32).sqrt().ceil() as u32;
        (cols, (n as u32).div_ceil(cols))
    };
    let area: u32 = groups.iter().filter(|g| !g.is_empty()).map(|g| dims(g.len())).map(|(w, d)| (w + 1) * (d + 1)).sum();
    let widest = groups.iter().filter(|g| !g.is_empty()).map(|g| dims(g.len()).0).max().unwrap_or(0);
    let limit = widest.max(((area as f32).sqrt() * 1.25).ceil() as u32);

    let mut city = City::default();
    let (mut x, mut y, mut shelf) = (0u32, 0u32, 0u32);
    for (di, group) in groups.iter_mut().enumerate() {
        if group.is_empty() {
            continue;
        }
        group.sort_by(|a, b| items[*b].size.cmp(&items[*a].size).then(a.cmp(b)));
        let (w, d) = dims(group.len());
        if x > 0 && x + w > limit {
            x = 0;
            y += shelf + 1;
            shelf = 0;
        }
        city.plots.push(Plot { district: di, x, y, w, d, count: group.len() });
        for (k, &item) in group.iter().enumerate() {
            let t = ((items[item].size + 1) as f32).ln() / scale;
            let h = if items[item].size == 0 { MIN_H } else { MIN_H + (MAX_H - MIN_H) * t.powi(3) };
            city.blocks.push(Block { item, district: di, x: x + k as u32 % w, y: y + k as u32 / w, h });
        }
        city.w = city.w.max(x + w);
        city.d = city.d.max(y + d);
        shelf = shelf.max(d);
        x += w + 1;
    }
    // Back to front, so nearer blocks are drawn over farther ones.
    city.blocks.sort_by_key(|b| (b.x + b.y, b.x));
    city
}

/// What the view remembers between frames.
pub struct State {
    key: Option<PathBuf>,
    count: usize,
    since: Instant,
    pan: Vec2,
    zoom: f32,
    panning: bool,
}

impl Default for State {
    fn default() -> Self {
        Self { key: None, count: 0, since: Instant::now(), pan: Vec2::ZERO, zoom: 1.0, panning: false }
    }
}

impl State {
    /// Call each frame with the folder shown. A new folder starts a new city.
    pub fn enter(&mut self, key: &Option<PathBuf>) {
        if self.key != *key {
            self.key = key.clone();
            self.rebuild();
        }
    }

    /// Lets the blocks rise again, from a fresh camera.
    pub fn rebuild(&mut self) {
        self.since = Instant::now();
        self.pan = Vec2::ZERO;
        self.zoom = 1.0;
        self.count = usize::MAX;
    }
}

/// What the caller must act on.
#[derive(Default)]
pub struct Out {
    /// A drag began on this item; true when with the right button.
    pub drag: Option<(PathBuf, bool)>,
    /// Folders on screen, as places to drop.
    pub zones: Vec<(Rect, PathBuf)>,
    /// The folder shown changed, or more of it arrived: its folders want measuring.
    pub measure: bool,
}

/// One block to draw.
pub struct Tile {
    pub name: String,
    pub district: usize,
    pub size: u64,
    pub selected: bool,
    pub focused: bool,
}

/// What happened in a drawn city. Indices are into the tiles given.
pub struct CityOut {
    pub resp: egui::Response,
    pub hovered: Option<usize>,
    /// A drag began on this tile; true when with the right button.
    pub drag: Option<(usize, bool)>,
    /// Where each drawn tile is on screen.
    pub bounds: Vec<(usize, Rect)>,
}

/// Arrow keys and Enter, taken from the keyboard before the filter box sees them and left
/// here for the picture that is showing.
#[derive(Clone, Copy, Default)]
pub struct Keys {
    pub dx: i8,
    pub dy: i8,
    pub enter: bool,
}

impl Keys {
    pub fn arrow(&self) -> Option<Vec2> {
        ((self.dx, self.dy) != (0, 0)).then(|| egui::vec2(self.dx as f32, self.dy as f32))
    }
}

fn keys_id() -> egui::Id {
    egui::Id::unique("dirtle picture keys")
}

pub fn put_keys(ctx: &egui::Context, keys: Keys) {
    ctx.data_mut(|d| d.insert_temp(keys_id(), keys));
}

pub fn take_keys(ctx: &egui::Context) -> Keys {
    ctx.data_mut(|d| d.remove_temp::<Keys>(keys_id())).unwrap_or_default()
}

/// The thing an arrow key moves to: of those lying the way `dir` points from `from`, the
/// nearest, counting sideways distance as costlier than distance ahead.
pub fn step_toward(points: &[(usize, Pos2)], from: usize, dir: Vec2) -> Option<usize> {
    let here = points.iter().find(|p| p.0 == from)?.1;
    points
        .iter()
        .filter(|p| p.0 != from)
        .filter_map(|&(i, p)| {
            let v = p - here;
            let ahead = v.x * dir.x + v.y * dir.y;
            let aside = (v.x * dir.y - v.y * dir.x).abs();
            (ahead > 1.0 && aside < ahead * 2.5).then_some((i, ahead + aside * 2.5))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|p| p.0)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

pub fn glass(c: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (alpha.min(1.0) * 255.0) as u8)
}

fn inside(quad: &[Pos2; 4], p: Pos2) -> bool {
    let mut sign = 0.0f32;
    for i in 0..4 {
        let (a, b) = (quad[i], quad[(i + 1) % 4]);
        let cross = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
        if cross.abs() > f32::EPSILON {
            if sign != 0.0 && cross.signum() != sign {
                return false;
            }
            sign = cross.signum();
        }
    }
    true
}

/// The three faces of a block that can be seen: top, left, right.
fn faces(p: &impl Fn(f32, f32, f32) -> Pos2, b: &Block, h: f32, lift: f32) -> [[Pos2; 4]; 3] {
    const M: f32 = 0.13;
    box_faces(p, (b.x as f32 + M, b.y as f32 + M, b.x as f32 + 1.0 - M, b.y as f32 + 1.0 - M), lift, lift + h)
}

/// The same three faces for any upright box: its footprint, and where it starts and ends in height.
fn box_faces(p: &impl Fn(f32, f32, f32) -> Pos2, (x0, y0, x1, y1): (f32, f32, f32, f32), lo: f32, hi: f32) -> [[Pos2; 4]; 3] {
    [
        [p(x0, y0, hi), p(x1, y0, hi), p(x1, y1, hi), p(x0, y1, hi)],
        [p(x0, y1, hi), p(x1, y1, hi), p(x1, y1, lo), p(x0, y1, lo)],
        [p(x1, y0, hi), p(x1, y1, hi), p(x1, y1, lo), p(x1, y0, lo)],
    ]
}

/// Shown while a drive is being scanned: a ring of glass blocks turning in space, each rising
/// and falling in a wave. With a known `progress` (0 to 1) the ring lights up block by block.
pub fn spinner(ui: &mut egui::Ui, progress: Option<f32>, title: &str, detail: &str) {
    let (rect, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme::WELL);
    for k in 0..28 {
        let r = rect.width().min(rect.height() * 1.6) * (0.72 - k as f32 * 0.024);
        painter.circle_filled(rect.center(), r, Color32::from_rgba_unmultiplied(70, 160, 200, 1));
    }
    let t = ui.input(|i| i.time) as f32;
    let u = (rect.height() / 11.0).min(rect.width() / 14.0).clamp(14.0, 46.0);
    let origin = rect.center() - egui::vec2(0.0, u * 0.9);
    let p = |x: f32, y: f32, z: f32| origin + egui::vec2((x - y) * u, (x + y) * u * 0.5 - z * u * 0.92);
    const N: usize = 12;
    let lit = progress.map(|f| (f.clamp(0.0, 1.0) * N as f32).ceil() as usize);
    let mut ring: Vec<(f32, f32, f32, usize)> = (0..N)
        .map(|k| {
            let a = k as f32 / N as f32 * std::f32::consts::TAU + t * 0.6;
            let wave = 0.5 + 0.5 * (t * 3.2 - k as f32 * 0.9).sin();
            (2.6 * a.cos(), 2.6 * a.sin(), 0.35 + 1.9 * wave * wave, k)
        })
        .collect();
    // Back to front.
    ring.sort_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)));
    for (x, y, h, k) in ring {
        let on = lit.is_none_or(|n| k < n);
        let c = if on { COLOURS[k % 6] } else { COLOURS[7] };
        let strength = if on { 1.0 } else { 0.35 };
        let foot = box_faces(&p, (x - 0.42, y - 0.42, x + 0.42, y + 0.42), 0.0, 0.0)[0];
        painter.add(egui::Shape::convex_polygon(foot.to_vec(), glass(c, 0.16 * strength), Stroke::NONE));
        let quads = box_faces(&p, (x - 0.36, y - 0.36, x + 0.36, y + 0.36), 0.0, h);
        let edge = Stroke::new(1.0, glass(mix(c, Color32::WHITE, 0.45), 0.85 * strength));
        let fills = [glass(mix(c, Color32::WHITE, 0.30), 0.66 * strength), glass(c, 0.40 * strength), glass(mix(c, Color32::BLACK, 0.35), 0.52 * strength)];
        for (quad, fill) in quads.iter().zip(fills).rev() {
            painter.add(egui::Shape::convex_polygon(quad.to_vec(), fill, edge));
        }
    }
    let mut y = origin.y + u * 3.6;
    if let Some(f) = progress {
        painter.text(egui::pos2(rect.center().x, y), Align2::CENTER_CENTER, format!("{:.0}%", f.clamp(0.0, 1.0) * 100.0), egui::FontId::proportional(26.0), theme::TEXT_STRONG);
        y += 30.0;
    }
    painter.text(egui::pos2(rect.center().x, y), Align2::CENTER_CENTER, title, egui::FontId::proportional(15.0), theme::TEXT_STRONG);
    painter.text(egui::pos2(rect.center().x, y + 22.0), Align2::CENTER_CENTER, detail, egui::FontId::proportional(12.5), theme::TEXT_WEAK);
    ui.ctx().request_repaint();
}

/// Draws a city of `tiles` in the space left, with zooming, panning and hovering.
pub fn city(ui: &mut egui::Ui, tiles: &[Tile], st: &mut State, empty: &str) -> CityOut {
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme::WELL);
    // Many faint discs add up to a soft pool of light with no visible edge.
    for k in 0..28 {
        let r = rect.width().min(rect.height() * 1.6) * (0.72 - k as f32 * 0.024);
        painter.circle_filled(rect.center() + egui::vec2(0.0, rect.height() * 0.08), r, Color32::from_rgba_unmultiplied(70, 160, 200, 1));
    }
    let mut ret = CityOut { resp, hovered: None, drag: None, bounds: Vec::new() };
    if tiles.is_empty() {
        painter.text(rect.center(), Align2::CENTER_CENTER, empty, egui::FontId::proportional(15.0), theme::TEXT_WEAK);
        return ret;
    }
    let resp = &ret.resp;
    let items: Vec<Item> = tiles.iter().map(|t| Item { district: t.district, size: t.size }).collect();
    let city = layout(&items);

    // Zoom with the wheel, keeping the middle of the view where it is.
    if resp.hovered() {
        let wheel = ui.input(|i| i.smooth_scroll_delta.y);
        let pinch = ui.input(|i| i.zoom_delta());
        let to = (st.zoom * (wheel * 0.0025).exp() * pinch).clamp(0.6, 8.0);
        st.pan *= to / st.zoom;
        st.zoom = to;
    }

    // Projection: cells to the screen.
    let (w, d) = (city.w as f32, city.d as f32);
    const RISE: f32 = 0.92;
    let fit = (rect.width() / (w + d + 1.5)).min(rect.height() / ((w + d) * 0.5 + MAX_H * RISE + 2.2)).min(44.0);
    let u = fit * st.zoom;
    let mid = egui::vec2((w - d) * 0.5 * u, ((w + d) * 0.25 - MAX_H * RISE * 0.4) * u);
    let origin = rect.center() - mid + st.pan;
    let p = |x: f32, y: f32, z: f32| origin + egui::vec2((x - y) * u, (x + y) * u * 0.5 - z * u * RISE);

    // Blocks rise out of the ground when a city is new, the back rows first.
    let age = st.since.elapsed().as_secs_f32();
    let rise = |b: &Block| {
        let k = ((age - (b.x + b.y) as f32 * 0.02) / 0.5).clamp(0.0, 1.0) - 1.0;
        1.0 + 2.2 * k * k * k + 1.2 * k * k
    };
    if age < (city.w + city.d) as f32 * 0.02 + 0.6 {
        ui.ctx().request_repaint();
    }

    // Which block is under the pointer: the nearest one drawn there.
    let hit = |pos: Pos2| city.blocks.iter().rev().find(|b| faces(&p, b, b.h * rise(b), 0.0).iter().any(|q| inside(q, pos))).map(|b| b.item);
    let hovered = resp.hover_pos().and_then(hit);

    // The ground: one lit plot for each district.
    for plot in &city.plots {
        let c = COLOURS[plot.district];
        let (x0, y0, x1, y1) = (plot.x as f32 - 0.22, plot.y as f32 - 0.22, (plot.x + plot.w) as f32 + 0.22, (plot.y + plot.d) as f32 + 0.22);
        let quad = vec![p(x0, y0, 0.0), p(x1, y0, 0.0), p(x1, y1, 0.0), p(x0, y1, 0.0)];
        painter.add(egui::Shape::convex_polygon(quad, glass(c, 0.07), Stroke::new(1.0, glass(c, 0.45))));
        for k in 1..plot.w {
            let x = (plot.x + k) as f32;
            painter.line_segment([p(x, y0, 0.0), p(x, y1, 0.0)], Stroke::new(1.0, glass(c, 0.10)));
        }
        for k in 1..plot.d {
            let y = (plot.y + k) as f32;
            painter.line_segment([p(x0, y, 0.0), p(x1, y, 0.0)], Stroke::new(1.0, glass(c, 0.10)));
        }
    }

    for b in &city.blocks {
        let tile = &tiles[b.item];
        let hot = hovered == Some(b.item);
        let lift = ui.ctx().animate_bool_with_time(resp.id.with(("lift", b.item)), hot, 0.14) * 0.4;
        let quads = faces(&p, b, b.h * rise(b), lift);
        let bounds = Rect::from_points(&quads.concat());
        if !rect.intersects(bounds) {
            continue;
        }
        ret.bounds.push((b.item, bounds.intersect(rect)));
        let selected = tile.selected;
        let c = COLOURS[b.district];
        let boost = if selected { 0.28 } else { lift * 0.5 };
        if lift > 0.0 {
            // The glow a lifted block leaves on the ground.
            let g = faces(&p, b, 0.0, 0.0)[0];
            painter.add(egui::Shape::convex_polygon(g.to_vec(), glass(c, 0.10 + lift * 0.5), Stroke::NONE));
        }
        let edge = if selected { Stroke::new(1.8, Color32::WHITE) } else { Stroke::new(1.0, glass(mix(c, Color32::WHITE, 0.45), 0.85)) };
        let fills = [glass(mix(c, Color32::WHITE, 0.30), 0.62 + boost), glass(c, 0.36 + boost), glass(mix(c, Color32::BLACK, 0.35), 0.48 + boost)];
        for (quad, fill) in quads.iter().zip(fills).rev() {
            painter.add(egui::Shape::convex_polygon(quad.to_vec(), fill, edge));
        }
        // A streak of light across the top, as on glass.
        let top = quads[0];
        painter.line_segment([top[0] + (top[3] - top[0]) * 0.22, top[1] + (top[2] - top[1]) * 0.22], Stroke::new(1.0, Color32::from_white_alpha(70)));
        if tile.focused {
            painter.add(egui::Shape::closed_line(top.to_vec(), Stroke::new(2.0, theme::ACCENT_LIGHT)));
        }
        // The name sits on the roof when there is room for it.
        if u >= 26.0 || hot || selected {
            let room = if hot || selected { 40 } else { (u * 1.5 / 6.2) as usize };
            let name: String = if tile.name.chars().count() > room { tile.name.chars().take(room.saturating_sub(1)).chain(['…']).collect() } else { tile.name.clone() };
            let centre = top[0] + (top[2] - top[0]) * 0.5;
            let font = egui::FontId::proportional(if hot || selected { 12.5 } else { 10.5 });
            let galley = painter.layout_no_wrap(name, font, Color32::WHITE);
            let at = centre - galley.size() * 0.5;
            if hot || selected {
                painter.rect_filled(Rect::from_min_size(at, galley.size()).expand2(egui::vec2(5.0, 2.0)), 5.0, Color32::from_black_alpha(190));
            }
            painter.galley(at + egui::vec2(0.0, 1.0), galley.clone(), Color32::from_black_alpha(200));
            painter.galley(at, galley, Color32::WHITE);
        }
    }

    // District names go on last, at each plot's near-left corner, so no block hides them.
    for plot in &city.plots {
        let c = COLOURS[plot.district];
        let label = format!("{}  {}", DISTRICTS[plot.district].to_uppercase(), plot.count);
        let galley = painter.layout_no_wrap(label, egui::FontId::proportional((u * 0.34).clamp(10.0, 12.5)), mix(c, Color32::WHITE, 0.25));
        let corner = p(plot.x as f32 - 0.22, (plot.y + plot.d) as f32 + 0.22, 0.0);
        let mut at = corner + egui::vec2(-galley.size().x - 10.0, -galley.size().y * 0.5);
        at.x = at.x.max(rect.left() + 8.0);
        painter.rect_filled(Rect::from_min_size(at, galley.size()).expand2(egui::vec2(6.0, 2.0)), 6.0, Color32::from_black_alpha(150));
        painter.galley(at, galley, Color32::WHITE);
    }

    // A drag that starts on a block carries it; one that starts on the ground pans.
    let pressed_on = ui.input(|i| i.pointer.press_origin()).and_then(hit);
    for (button, right) in [(egui::PointerButton::Primary, false), (egui::PointerButton::Secondary, true)] {
        if resp.drag_started_by(button) {
            match pressed_on {
                Some(i) => ret.drag = Some((i, right)),
                None => st.panning = !right,
            }
        }
    }
    if st.panning {
        st.pan += resp.drag_delta();
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if !resp.dragged() {
            st.panning = false;
        }
    }
    ret.hovered = hovered;
    ret
}

/// Draws the city for the tab's folder and turns clicks into actions.
pub fn show(ui: &mut egui::Ui, t: &Tab, sizes: &HashMap<PathBuf, u64>, st: &mut State, out: &mut Vec<Action>) -> Out {
    let mut ret = Out::default();
    let entries: Vec<&crate::explorer::Entry> = t.view.iter().map(|&i| &t.entries[i]).filter(|e| !e.is_parent).collect();
    let size_of = |e: &crate::explorer::Entry| if e.is_dir { sizes.get(&e.path).copied().unwrap_or(0) } else { e.size };
    st.enter(t.cur());
    if st.count != entries.len() && !t.loading {
        st.count = entries.len();
        ret.measure = true;
    }
    let focus = t.focus.and_then(|f| t.view.get(f)).map(|&i| &t.entries[i].path);
    let tiles: Vec<Tile> = entries
        .iter()
        .map(|e| Tile { name: e.name.clone(), district: district(e.is_dir, &e.ext), size: size_of(e), selected: t.selected.contains(&e.path), focused: focus == Some(&e.path) })
        .collect();
    let got = city(ui, &tiles, st, "Nothing here to build with.");
    // The arrow keys move the selection to the next tower that way on screen.
    if let Some(dir) = take_keys(ui.ctx()).arrow()
        && let Some(at) = entries.iter().position(|e| focus == Some(&e.path))
    {
        let points: Vec<(usize, Pos2)> = got.bounds.iter().map(|(i, r)| (*i, r.center_bottom())).collect();
        if let Some(to) = step_toward(&points, at, dir) {
            out.push(Action::Select { paths: vec![entries[to].path.clone()], toggle: false });
        }
    }
    for (i, rect) in &got.bounds {
        if entries[*i].is_dir {
            ret.zones.push((*rect, entries[*i].path.clone()));
        }
    }
    ret.drag = got.drag.map(|(i, right)| (entries[i].path.clone(), right));
    if let Some(i) = got.hovered {
        let e = entries[i];
        let mods = ui.input(|i| i.modifiers);
        if got.resp.double_clicked() {
            out.push(Action::Open(e.path.clone()));
        } else if got.resp.clicked() {
            out.push(Action::Select { paths: vec![e.path.clone()], toggle: mods.ctrl });
        } else if got.resp.secondary_clicked() && !t.selected.contains(&e.path) {
            out.push(Action::Select { paths: vec![e.path.clone()], toggle: false });
        }
        let size = size_of(e);
        got.resp.on_hover_ui_at_pointer(|ui| {
            ui.strong(&e.name);
            let kind = DISTRICTS[district(e.is_dir, &e.ext)];
            ui.weak(if e.is_dir && size == 0 { format!("{kind} · size not measured yet") } else { format!("{kind} · {}", fmt_size(size)) });
            ui.weak(if e.is_dir { "Double-click to go in" } else { "Double-click to open" });
        });
    }
    ret
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_go_to_the_nearest_thing_that_way() {
        let p = |i, x: f32, y: f32| (i, egui::pos2(x, y));
        // 0 in the middle; 1 right, 2 far right, 3 below, 4 up and a little right.
        let points = [p(0, 0.0, 0.0), p(1, 10.0, 1.0), p(2, 30.0, 0.0), p(3, 2.0, 12.0), p(4, 3.0, -9.0)];
        assert_eq!(step_toward(&points, 0, egui::vec2(1.0, 0.0)), Some(1));
        assert_eq!(step_toward(&points, 0, egui::vec2(0.0, 1.0)), Some(3));
        assert_eq!(step_toward(&points, 0, egui::vec2(0.0, -1.0)), Some(4));
        assert_eq!(step_toward(&points, 0, egui::vec2(-1.0, 0.0)), None, "nothing lies to the left");
        assert_eq!(step_toward(&points, 1, egui::vec2(1.0, 0.0)), Some(2));
    }

    fn item(is_dir: bool, ext: &str, size: u64) -> Item {
        Item { district: district(is_dir, ext), size }
    }

    #[test]
    fn every_item_gets_its_own_cell_inside_its_district() {
        let mut items = vec![item(true, "", 0), item(true, "", 5000)];
        for k in 0..23 {
            items.push(item(false, ["png", "rs", "txt", "zip", "weird"][k % 5], k as u64 * 1000));
        }
        let city = layout(&items);
        assert_eq!(city.blocks.len(), items.len());
        let mut cells: Vec<(u32, u32)> = city.blocks.iter().map(|b| (b.x, b.y)).collect();
        cells.sort();
        cells.dedup();
        assert_eq!(cells.len(), items.len());
        for b in &city.blocks {
            let plot = city.plots.iter().find(|p| p.district == b.district).unwrap();
            assert!(b.x >= plot.x && b.x < plot.x + plot.w && b.y >= plot.y && b.y < plot.y + plot.d);
            assert!(b.h >= MIN_H && b.h <= MAX_H + 0.001);
        }
        // Plots do not touch.
        for (i, a) in city.plots.iter().enumerate() {
            for b in &city.plots[i + 1..] {
                assert!(a.x + a.w < b.x || b.x + b.w < a.x || a.y + a.d < b.y || b.y + b.d < a.y, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn bigger_items_are_taller_and_empty_ones_are_slabs() {
        let city = layout(&[item(false, "bin", 0), item(false, "bin", 10), item(false, "bin", 1 << 30)]);
        let h = |i: usize| city.blocks.iter().find(|b| b.item == i).unwrap().h;
        assert_eq!(h(0), MIN_H);
        assert!(h(1) < h(2));
        assert!((h(2) - MAX_H).abs() < 0.001);
    }

    #[test]
    fn kinds_go_to_their_districts() {
        assert_eq!(district(true, "png"), 0);
        assert_eq!(district(false, "PNG"), 1);
        assert_eq!(district(false, ".rs"), 3);
        assert_eq!(district(false, ""), 7);
    }
}
