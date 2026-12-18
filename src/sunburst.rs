//! Two more pictures of space by file type, both drawn in 3D.
//!
//! The sunburst is a sphere cut in half, seen from above its cut face. On the face, the inner
//! ring is the kinds of file and the outer ring the extensions of each kind, every slice as
//! wide as its share of the space. Each slice's colour runs on down the round underside.
//! The bubbles are spheres, one for each extension, gathered into a cluster for each kind.

use crate::blocks::{glass, mix, COLOURS, DISTRICTS};
use crate::explorer::fmt_size;
use crate::theme;
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Stroke};
use std::f32::consts::TAU;
use std::time::Instant;

/// One extension, as the views need it.
pub struct Seg {
    pub label: String,
    pub kind: usize,
    pub bytes: u64,
    pub files: usize,
}

/// What a slice or bubble stands for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    Kind(usize),
    /// An extension: its place in the list given.
    Ext(usize),
    /// The extensions of a kind that are too small to draw one by one: how many.
    Rest(usize, usize),
}

/// A slice of the sunburst: what it is, its ring (0 inner, 1 outer), and its angles as
/// fractions of the whole turn.
#[derive(Clone, Debug)]
pub struct Slice {
    pub what: What,
    pub ring: u8,
    pub from: f32,
    pub to: f32,
    pub bytes: u64,
    pub files: usize,
}

/// Extensions narrower than this share of the whole are gathered into one slice for their kind.
const THIN: f32 = 0.004;

/// Lays out the two rings. Kinds go round in order of size; so do the extensions in each.
/// With `only`, that kind alone fills both rings, so its small extensions get room.
pub fn slices(segs: &[Seg], only: Option<usize>) -> Vec<Slice> {
    let total: u64 = segs.iter().filter(|s| only.is_none_or(|k| s.kind == k)).map(|s| s.bytes).sum();
    if total == 0 {
        return Vec::new();
    }
    let mut kinds: Vec<(usize, u64)> = (0..DISTRICTS.len()).filter(|k| only.is_none_or(|o| o == *k)).map(|k| (k, segs.iter().filter(|s| s.kind == k).map(|s| s.bytes).sum())).filter(|k| k.1 > 0).collect();
    kinds.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut out = Vec::new();
    let mut at = 0u64;
    let frac = |b: u64| b as f32 / total as f32;
    for (kind, bytes) in kinds {
        let mut members: Vec<usize> = (0..segs.len()).filter(|&i| segs[i].kind == kind && segs[i].bytes > 0).collect();
        members.sort_by(|a, b| segs[*b].bytes.cmp(&segs[*a].bytes).then(a.cmp(b)));
        out.push(Slice { what: What::Kind(kind), ring: 0, from: frac(at), to: frac(at + bytes), bytes, files: members.iter().map(|&i| segs[i].files).sum() });
        let mut inner = at;
        let (mut rest_n, mut rest_bytes, mut rest_files) = (0usize, 0u64, 0usize);
        for &i in &members {
            if frac(segs[i].bytes) < THIN {
                rest_n += 1;
                rest_bytes += segs[i].bytes;
                rest_files += segs[i].files;
                continue;
            }
            out.push(Slice { what: What::Ext(i), ring: 1, from: frac(inner), to: frac(inner + segs[i].bytes), bytes: segs[i].bytes, files: segs[i].files });
            inner += segs[i].bytes;
        }
        if rest_n > 0 {
            out.push(Slice { what: What::Rest(kind, rest_n), ring: 1, from: frac(inner), to: frac(inner + rest_bytes), bytes: rest_bytes, files: rest_files });
        }
        at += bytes;
    }
    out
}

/// Places circles of the given radii, biggest first, each as near the middle as it fits
/// without touching another. Returns the centres, in the order given.
pub fn pack(radii: &[f32], gap: f32) -> Vec<(f32, f32)> {
    let mut order: Vec<usize> = (0..radii.len()).collect();
    order.sort_by(|a, b| radii[*b].total_cmp(&radii[*a]).then(a.cmp(b)));
    let mut placed: Vec<(f32, f32, f32)> = Vec::new();
    let mut out = vec![(0.0, 0.0); radii.len()];
    for i in order {
        let r = radii[i];
        let mut spot = (0.0, 0.0);
        if !placed.is_empty() {
            let step = (r * 0.5).max(0.5 * gap.max(0.001));
            let mut k = 1.0f32;
            // Walk outwards along a spiral until there is room.
            loop {
                let dist = step * k.sqrt();
                let a = k * 2.399_963; // the golden angle
                let (x, y) = (dist * a.cos(), dist * a.sin());
                if placed.iter().all(|&(px, py, pr)| (px - x).hypot(py - y) >= pr + r + gap) {
                    spot = (x, y);
                    break;
                }
                k += 1.0;
            }
        }
        placed.push((spot.0, spot.1, r));
        out[i] = spot;
    }
    out
}

/// What the views remember between frames.
pub struct State {
    spin: f32,
    turning: bool,
    since: Instant,
    count: usize,
    /// The kind shown alone, after its slice in the inner ring was clicked.
    focus: Option<usize>,
    /// The extension the keyboard is on, set by the caller before drawing.
    pub cursor: Option<usize>,
}

impl Default for State {
    fn default() -> Self {
        Self { spin: 0.0, turning: false, since: Instant::now(), count: usize::MAX, focus: None, cursor: None }
    }
}

impl State {
    /// The extensions with a slice of their own, in the order they go round the outer ring.
    pub fn order(&self, segs: &[Seg]) -> Vec<usize> {
        slices(segs, self.focus).iter().filter_map(|s| if let What::Ext(i) = s.what { Some(i) } else { None }).collect()
    }

    /// Lets the picture build itself again.
    pub fn rebuild(&mut self) {
        self.since = Instant::now();
    }

    fn grow(&mut self, count: usize, ctx: &egui::Context) -> f32 {
        if self.count != count {
            self.count = count;
            self.since = Instant::now();
        }
        let t = (self.since.elapsed().as_secs_f32() / 0.8).min(1.0);
        if t < 1.0 {
            ctx.request_repaint();
        }
        1.0 - (1.0 - t).powi(3)
    }
}

pub struct Out {
    pub resp: egui::Response,
    /// The extension under the pointer: its place in the list given.
    pub hovered: Option<usize>,
}

pub fn backdrop(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, 0.0, theme::WELL);
    for k in 0..28 {
        let r = rect.width().min(rect.height() * 1.6) * (0.72 - k as f32 * 0.024);
        painter.circle_filled(rect.center() + egui::vec2(0.0, rect.height() * 0.06), r, Color32::from_rgba_unmultiplied(70, 160, 200, 1));
    }
}

fn describe(ui: &mut egui::Ui, what: What, bytes: u64, files: usize, total: u64, segs: &[Seg], kind_hint: &str) {
    let share = format!("{:.1}% of the space here", bytes as f64 / total.max(1) as f64 * 100.0);
    match what {
        What::Kind(k) => {
            ui.strong(DISTRICTS[k]);
            ui.weak(format!("{files} files · {} · {share}", fmt_size(bytes)));
            if !kind_hint.is_empty() {
                ui.weak(kind_hint);
            }
        }
        What::Ext(i) => {
            ui.strong(&segs[i].label);
            ui.weak(format!("{} · {files} files · {} · {share}", DISTRICTS[segs[i].kind], fmt_size(bytes)));
            ui.weak("Click to list the files");
        }
        What::Rest(k, n) => {
            ui.strong(format!("{n} small {} types", DISTRICTS[k].to_lowercase()));
            ui.weak(format!("{files} files · {} · {share}", fmt_size(bytes)));
            ui.weak("Each is too small to draw. The Blocks picture shows them all.");
        }
    }
}

/// The colour of an extension's slice or bubble. Extensions of a kind are lighter and darker
/// shades of its colour. The catch-all kind has no colour of its own, so each of its
/// extensions takes a hue from its name: the same extension is always the same colour.
pub fn ext_colour(seg: &Seg, place: usize) -> Color32 {
    if seg.kind != DISTRICTS.len() - 1 {
        let c = COLOURS[seg.kind];
        return if place.is_multiple_of(2) { mix(c, Color32::WHITE, 0.14) } else { mix(c, Color32::BLACK, 0.12) };
    }
    let hash = seg.label.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    let h = (hash % 360) as f32 / 60.0;
    let (c, m) = (0.42, 0.40);
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Color32::from_rgb(((r + m) * 255.0) as u8, ((g + m) * 255.0) as u8, ((b + m) * 255.0) as u8)
}

fn quad(mesh: &mut egui::Mesh, pts: [Pos2; 4], colours: [Color32; 4]) {
    let base = mesh.vertices.len() as u32;
    for (p, c) in pts.into_iter().zip(colours) {
        mesh.colored_vertex(p, c);
    }
    mesh.add_triangle(base, base + 1, base + 2);
    mesh.add_triangle(base, base + 2, base + 3);
}

/// One narrow piece of a slice, to be drawn in order of distance.
struct Piece {
    slice: usize,
    a0: f32,
    a1: f32,
    first: bool,
    last: bool,
    depth: f32,
}

/// Draws the sunburst. `picked` is the extension whose files are listed.
pub fn sunburst(ui: &mut egui::Ui, segs: &[Seg], picked: Option<usize>, st: &mut State, empty: &str) -> Out {
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    backdrop(&painter, rect);
    // A kind shown alone stays so only while it still has files.
    st.focus = st.focus.filter(|k| segs.iter().any(|s| s.kind == *k && s.bytes > 0));
    let focus = st.focus;
    let all = slices(segs, focus);
    let mut out = Out { resp, hovered: None };
    if all.is_empty() {
        painter.text(rect.center(), Align2::CENTER_CENTER, empty, egui::FontId::proportional(15.0), theme::TEXT_WEAK);
        return out;
    }
    // `whole` is everything in the folder; `total` is what this picture shows.
    let whole: u64 = segs.iter().map(|s| s.bytes).sum();
    let shown = || segs.iter().filter(|s| focus.is_none_or(|k| s.kind == k));
    let total: u64 = shown().map(|s| s.bytes).sum();
    let grow = st.grow(segs.len() * 16 + focus.map_or(0, |k| k + 1), ui.ctx());
    if out.resp.drag_started_by(egui::PointerButton::Primary) {
        st.turning = true;
    }
    if st.turning {
        st.spin += out.resp.drag_delta().x * 0.008;
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        st.turning = out.resp.dragged();
    }

    // The cut face is seen at a slant; the bowl under it hangs down by what the slant leaves.
    const TILT: f32 = 0.56;
    let drop = (1.0 - TILT * TILT).sqrt();
    // The bowl's lowest point, at the front, is a whole radius below the centre.
    let radius = (rect.width() * 0.47).min((rect.height() - 26.0) / (TILT + 1.0 + 0.10)).max(40.0);
    let tall = radius * 0.075;
    let top = rect.center().y - (TILT + 1.0 + 0.10) * radius * 0.5;
    let centre = egui::pos2(rect.center().x, top + radius * (TILT + 0.10));
    // A point on the cut face, raised by `z`.
    let p = |a: f32, r: f32, z: f32| centre + egui::vec2(r * radius * a.cos(), r * radius * a.sin() * TILT - z);
    // A point on the round underside: `down` is 0 at the rim and a quarter turn at the bottom.
    let bowl = |a: f32, down: f32| centre + egui::vec2(down.cos() * radius * a.cos(), down.cos() * radius * a.sin() * TILT + down.sin() * radius * drop);
    let start = st.spin - TAU / 4.0;
    let ring = |ring: u8| if ring == 0 { (0.27, 0.57) } else { (0.585, 1.0) };
    let biggest = all.iter().filter(|s| s.ring == 1).map(|s| s.bytes).max().unwrap_or(1) as f32;
    let colour_of = |s: &Slice| match s.what {
        What::Kind(k) => COLOURS[k],
        What::Ext(i) => ext_colour(&segs[i], i),
        What::Rest(k, _) => mix(COLOURS[k], Color32::from_rgb(70, 84, 104), 0.6),
    };
    // The face is in low relief: bigger slices stand a little prouder.
    let height_of = |s: &Slice| {
        let h = if s.ring == 0 { 0.8 + 0.2 * (s.bytes as f32 / total as f32) } else { 0.14 + 0.46 * (s.bytes as f32 / biggest).sqrt() };
        h * tall * grow
    };
    let angles = |s: &Slice| (start + s.from * TAU * grow, start + s.to * TAU * grow);

    // Which slice is under the pointer: the nearest one whose top holds the point.
    let hit = |pos: Pos2| {
        let on = |s: &Slice| {
            let d = pos - centre;
            let (x, y) = (d.x / radius, (d.y + height_of(s)) / (radius * TILT));
            let (r0, r1) = ring(s.ring);
            let (a0, a1) = angles(s);
            let r = x.hypot(y);
            r >= r0 && r <= r1 && (y.atan2(x) - a0).rem_euclid(TAU) <= a1 - a0
        };
        (0..all.len()).filter(|&i| all[i].ring == 1).chain((0..all.len()).filter(|&i| all[i].ring == 0)).find(|&i| on(&all[i]))
    };
    let hot = out.resp.hover_pos().and_then(hit);

    // Cut every slice into narrow pieces and draw them far to near.
    let mut pieces: Vec<Piece> = Vec::new();
    for (i, s) in all.iter().enumerate() {
        let (a0, a1) = angles(s);
        let n = ((a1 - a0) / 0.09).ceil().max(1.0) as usize;
        let (r0, r1) = ring(s.ring);
        for k in 0..n {
            let (b0, b1) = (a0 + (a1 - a0) * k as f32 / n as f32, a0 + (a1 - a0) * (k + 1) as f32 / n as f32);
            pieces.push(Piece { slice: i, a0: b0, a1: b1, first: k == 0, last: k + 1 == n, depth: ((b0 + b1) * 0.5).sin() * (r0 + r1) * 0.5 });
        }
    }
    pieces.sort_by(|a, b| a.depth.total_cmp(&b.depth));

    // The shadow the half sphere casts.
    let floor = centre.y + radius * drop * 1.02;
    painter.add(egui::Shape::ellipse_filled(egui::pos2(centre.x + radius * 0.05, floor), egui::vec2(radius * 0.62, radius * 0.07), Color32::from_black_alpha(70)));

    // The round underside. Only the near half can be seen; each outer slice colours its part.
    let mut under = egui::Mesh::default();
    const BANDS: usize = 10;
    for piece in pieces.iter().filter(|p| all[p.slice].ring == 1) {
        let c = colour_of(&all[piece.slice]);
        for band in 0..BANDS {
            let (d0, d1) = (band as f32 / BANDS as f32 * TAU / 4.0, (band + 1) as f32 / BANDS as f32 * TAU / 4.0);
            // Darker towards the bottom and towards the right, away from the light.
            let lit = |a: f32, d: f32| mix(c, Color32::BLACK, (0.30 + 0.42 * d.sin() + 0.16 * (a - 0.5).cos() * d.cos()).clamp(0.0, 0.9));
            let (a0, a1) = (piece.a0, piece.a1);
            if a0.sin().max(a1.sin()) <= 0.0 {
                continue;
            }
            quad(&mut under, [bowl(a0, d0), bowl(a1, d0), bowl(a1, d1), bowl(a0, d1)], [lit(a0, d0), lit(a1, d0), lit(a1, d1), lit(a0, d1)]);
        }
    }
    painter.add(egui::Shape::mesh(under));
    // The cuts between slices run on down the bowl, fading out before they meet at the bottom.
    for s in all.iter().filter(|s| s.ring == 1) {
        let a = angles(s).0;
        if a.sin() > 0.0 {
            let line: Vec<Pos2> = (0..=BANDS).map(|k| bowl(a, k as f32 / BANDS as f32 * 0.85)).collect();
            painter.add(egui::Shape::line(line, Stroke::new(1.0, Color32::from_black_alpha(70))));
        }
    }

    for piece in &pieces {
        let s = &all[piece.slice];
        let is_hot = hot == Some(piece.slice) || matches!(s.what, What::Ext(i) if st.cursor == Some(i));
        let chosen = matches!(s.what, What::Ext(i) if picked == Some(i));
        let lift = if is_hot || chosen { tall * 0.45 } else { 0.0 };
        let h = height_of(s) + lift;
        let (r0, r1) = ring(s.ring);
        let base = colour_of(s);
        let c = if is_hot || chosen { mix(base, Color32::WHITE, 0.25) } else { base };
        let mut mesh = egui::Mesh::default();
        let (a0, a1) = (piece.a0, piece.a1);
        // Walls are lit from the upper left; the ones facing right and down are darker.
        let wall = |a: f32| [mix(c, Color32::BLACK, 0.38 + 0.2 * (a - 0.6).cos()); 4];
        quad(&mut mesh, [p(a0, r0, 0.0), p(a1, r0, 0.0), p(a1, r0, h), p(a0, r0, h)], [mix(c, Color32::BLACK, 0.55); 4]);
        if piece.first {
            quad(&mut mesh, [p(a0, r0, 0.0), p(a0, r1, 0.0), p(a0, r1, h), p(a0, r0, h)], wall(a0 - TAU / 4.0));
        }
        if piece.last {
            quad(&mut mesh, [p(a1, r0, 0.0), p(a1, r1, 0.0), p(a1, r1, h), p(a1, r0, h)], wall(a1 + TAU / 4.0));
        }
        quad(&mut mesh, [p(a0, r1, 0.0), p(a1, r1, 0.0), p(a1, r1, h), p(a0, r1, h)], wall((a0 + a1) * 0.5));
        // The top is a little lighter towards the rim, like a lit glass plate.
        let (dark, light) = (mix(c, Color32::BLACK, 0.10), mix(c, Color32::WHITE, 0.12));
        quad(&mut mesh, [p(a0, r0, h), p(a1, r0, h), p(a1, r1, h), p(a0, r1, h)], [dark, dark, light, light]);
        painter.add(egui::Shape::mesh(mesh));
        let edge = if chosen { Stroke::new(2.0, Color32::WHITE) } else { Stroke::new(1.0, Color32::from_black_alpha(110)) };
        if piece.first {
            painter.line_segment([p(a0, r0, h), p(a0, r1, h)], edge);
        }
        if piece.last {
            painter.line_segment([p(a1, r0, h), p(a1, r1, h)], edge);
        }
        painter.line_segment([p(a0, r1, h), p(a1, r1, h)], if chosen { edge } else { Stroke::new(1.0, glass(mix(c, Color32::WHITE, 0.5), 0.7)) });
        if chosen {
            painter.line_segment([p(a0, r0, h), p(a1, r0, h)], edge);
        }
    }

    // The hollow in the middle, which will say what it all comes to.
    let well: Vec<Pos2> = (0..40).map(|k| p(k as f32 / 40.0 * TAU, 0.27, 0.0)).collect();
    painter.add(egui::Shape::convex_polygon(well, Color32::from_rgb(10, 18, 30), Stroke::NONE));

    // Names, on the slices wide enough to hold them.
    for s in &all {
        let (a0, a1) = angles(s);
        let (r0, r1) = ring(s.ring);
        let arc = (a1 - a0) * (r0 + r1) * 0.5 * radius;
        let pos = p((a0 + a1) * 0.5, (r0 + r1) * 0.5, height_of(s));
        let name = match s.what {
            What::Kind(k) => DISTRICTS[k].to_string(),
            What::Ext(i) => segs[i].label.clone(),
            What::Rest(_, n) => format!("+{n}"),
        };
        let font = if s.ring == 0 { 12.0 } else { 11.5 };
        if arc < name.len() as f32 * font * 0.5 + 6.0 {
            continue;
        }
        let two = arc > 62.0 && radius > 130.0;
        let at = pos - egui::vec2(0.0, if two { 6.0 } else { 0.0 });
        painter.text(at + egui::vec2(0.0, 1.0), Align2::CENTER_CENTER, &name, egui::FontId::proportional(font), Color32::from_black_alpha(150));
        painter.text(at, Align2::CENTER_CENTER, &name, egui::FontId::proportional(font), Color32::WHITE);
        if two {
            let sub = if s.ring == 0 { format!("{:.0}%", s.bytes as f64 / whole as f64 * 100.0) } else { fmt_size(s.bytes) };
            painter.text(pos + egui::vec2(0.0, 8.0), Align2::CENTER_CENTER, sub, egui::FontId::proportional(10.0), Color32::from_white_alpha(210));
        }
    }
    let hub = p(0.0, 0.0, 0.0);
    painter.text(hub - egui::vec2(0.0, 6.0), Align2::CENTER_CENTER, fmt_size(total), egui::FontId::proportional((radius * 0.075).clamp(11.0, 20.0)), theme::TEXT_STRONG);
    painter.text(hub + egui::vec2(0.0, 9.0), Align2::CENTER_CENTER, format!("{} files", shown().map(|s| s.files).sum::<usize>()), egui::FontId::proportional(10.5), theme::TEXT_WEAK);

    // With one kind shown alone, a way back: a button, the inner ring, or the middle.
    let mut back = false;
    if let Some(k) = focus {
        let galley = painter.layout_no_wrap(format!("←  All kinds   ·   showing only {}", DISTRICTS[k]), egui::FontId::proportional(12.5), theme::TEXT_STRONG);
        let button = Rect::from_min_size(rect.left_top() + egui::vec2(10.0, 10.0), galley.size() + egui::vec2(20.0, 10.0));
        let over = out.resp.hover_pos().is_some_and(|p| button.contains(p));
        painter.rect_filled(button, 8.0, if over { theme::SELECT } else { theme::RAISED });
        painter.rect_stroke(button, 8.0, Stroke::new(1.0, if over { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
        painter.galley(button.min + egui::vec2(10.0, 5.0), galley, theme::TEXT_STRONG);
        let in_hub = out.resp.hover_pos().is_some_and(|p| {
            let d = p - centre;
            (d.x / radius).hypot(d.y / (radius * TILT)) < 0.27
        });
        if over || in_hub {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            back = out.resp.clicked();
        }
    }
    if let Some(i) = hot {
        let s = &all[i];
        match s.what {
            What::Ext(g) => out.hovered = Some(g),
            // The inner ring opens a kind on its own, or goes back when one is open.
            What::Kind(k) if out.resp.clicked() => {
                st.focus = if focus.is_some() { None } else { Some(k) };
                st.spin = 0.0;
            }
            _ => {}
        }
        let hint = if focus.is_some() { "Click to go back to all kinds" } else { "Click to look at this kind on its own" };
        out.resp = out.resp.on_hover_ui_at_pointer(|ui| describe(ui, s.what, s.bytes, s.files, whole, segs, hint));
    }
    if back {
        st.focus = None;
        st.spin = 0.0;
    }
    out
}

/// A sphere: lit from the upper left, darker round the far edge, with a small bright glint.
fn sphere(painter: &egui::Painter, centre: Pos2, r: f32, c: Color32, alpha: f32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(centre + egui::vec2(-0.32, -0.36) * r, glass(mix(c, Color32::WHITE, 0.62), alpha));
    const N: u32 = 40;
    for k in 0..N {
        let a = k as f32 / N as f32 * TAU;
        // Darkest towards the lower right, away from the light.
        let dark = 0.30 + 0.34 * (0.5 + 0.5 * (a - TAU / 8.0).cos());
        mesh.colored_vertex(centre + egui::vec2(a.cos(), a.sin()) * r, glass(mix(c, Color32::BLACK, dark), alpha));
    }
    for k in 0..N {
        mesh.add_triangle(0, 1 + k, 1 + (k + 1) % N);
    }
    painter.add(egui::Shape::mesh(mesh));
    if r > 7.0 {
        painter.circle_filled(centre + egui::vec2(-0.38, -0.42) * r, r * 0.13, Color32::from_white_alpha((150.0 * alpha) as u8));
    }
}

/// The most extensions drawn as bubbles; the smallest beyond that are left out.
pub const MOST: usize = 220;

/// The bubbles of one kind, packed together.
struct Cluster {
    kind: usize,
    /// Each bubble: the extension, its radius, and where it sits from the cluster's middle.
    members: Vec<(usize, f32, (f32, f32))>,
    r: f32,
    bytes: u64,
    files: usize,
}

/// The box that holds circles at `spots` with radii `radii`: its low and high corners.
fn bounds(spots: &[(f32, f32)], radii: &[f32]) -> ((f32, f32), (f32, f32)) {
    let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    for (s, r) in spots.iter().zip(radii) {
        lo = (lo.0.min(s.0 - r), lo.1.min(s.1 - r));
        hi = (hi.0.max(s.0 + r), hi.1.max(s.1 + r));
    }
    (lo, hi)
}

/// Draws the bubbles. `picked` is the extension whose files are listed.
pub fn bubbles(ui: &mut egui::Ui, segs: &[Seg], picked: Option<usize>, st: &mut State, empty: &str) -> Out {
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click());
    let painter = ui.painter_at(rect);
    backdrop(&painter, rect);
    let mut out = Out { resp, hovered: None };
    let total: u64 = segs.iter().map(|s| s.bytes).sum();
    if total == 0 {
        painter.text(rect.center(), Align2::CENTER_CENTER, empty, egui::FontId::proportional(15.0), theme::TEXT_WEAK);
        return out;
    }
    let grow = st.grow(segs.len(), ui.ctx());
    // Biggest first; a bubble's area is its share of the space.
    let mut shown: Vec<usize> = (0..segs.len()).filter(|&i| segs[i].bytes > 0).collect();
    shown.sort_by(|a, b| segs[*b].bytes.cmp(&segs[*a].bytes).then(a.cmp(b)));
    let left_out = shown.len().saturating_sub(MOST);
    shown.truncate(MOST);
    let size = |bytes: u64| (bytes as f32 / total as f32).sqrt().max(0.012);

    // Pack each kind's bubbles into a cluster, then pack the clusters.
    let mut clusters: Vec<Cluster> = Vec::new();
    for kind in 0..DISTRICTS.len() {
        let ids: Vec<usize> = shown.iter().copied().filter(|&i| segs[i].kind == kind).collect();
        if ids.is_empty() {
            continue;
        }
        let radii: Vec<f32> = ids.iter().map(|&i| size(segs[i].bytes)).collect();
        let spots = pack(&radii, 0.006);
        let (lo, hi) = bounds(&spots, &radii);
        let mid = ((lo.0 + hi.0) * 0.5, (lo.1 + hi.1) * 0.5);
        let members: Vec<(usize, f32, (f32, f32))> = ids.iter().zip(&radii).zip(&spots).map(|((&i, &r), s)| (i, r, (s.0 - mid.0, s.1 - mid.1))).collect();
        let r = members.iter().map(|(_, r, s)| s.0.hypot(s.1) + r).fold(0.0, f32::max) + 0.02;
        let of_kind = || segs.iter().filter(|s| s.kind == kind);
        clusters.push(Cluster { kind, members, r, bytes: of_kind().map(|s| s.bytes).sum(), files: of_kind().map(|s| s.files).sum() });
    }
    let cluster_radii: Vec<f32> = clusters.iter().map(|c| c.r).collect();
    let spots = pack(&cluster_radii, 0.03);
    let (lo, hi) = bounds(&spots, &cluster_radii);
    let scale = ((rect.width() - 30.0) / (hi.0 - lo.0)).min((rect.height() - 46.0) / (hi.1 - lo.1));
    let origin = rect.center() - egui::vec2((lo.0 + hi.0) * 0.5, (lo.1 + hi.1) * 0.5) * scale - egui::vec2(0.0, 6.0);
    let time = ui.input(|i| i.time) as f32;
    let pointer = out.resp.hover_pos();

    let mut hot: Option<(What, u64, usize)> = None;
    for (spot, cluster) in spots.iter().zip(&clusters) {
        let c = COLOURS[cluster.kind];
        let centre = origin + egui::vec2(spot.0, spot.1) * scale;
        let r = cluster.r * scale * grow;
        // The kind is a great clear bubble holding the others: a shadow, a faint body, a bright rim.
        painter.add(egui::Shape::ellipse_filled(centre + egui::vec2(r * 0.06, r * 0.98), egui::vec2(r * 0.72, r * 0.10), Color32::from_black_alpha(46)));
        sphere(&painter, centre, r, c, 0.13);
        painter.circle_stroke(centre, r, Stroke::new(1.5, glass(mix(c, Color32::WHITE, 0.4), 0.55)));
        if pointer.is_some_and(|p| p.distance(centre) <= r) {
            hot = Some((What::Kind(cluster.kind), cluster.bytes, cluster.files));
        }
        for (k, &(i, mr, ms)) in cluster.members.iter().enumerate() {
            // Each bubble drifts a little, on its own beat.
            let drift = egui::vec2((time * 0.7 + k as f32 * 1.7).sin(), (time * 0.9 + k as f32 * 2.3).cos()) * (mr * scale * 0.05).min(2.5);
            let at = centre + egui::vec2(ms.0, ms.1) * scale * grow + drift;
            let br = mr * scale * grow;
            let over = pointer.is_some_and(|p| p.distance(at) <= br);
            let chosen = picked == Some(i) || st.cursor == Some(i);
            let shade = ext_colour(&segs[i], i);
            sphere(&painter, at, br * if over { 1.06 } else { 1.0 }, if over || chosen { mix(shade, Color32::WHITE, 0.22) } else { shade }, 0.96);
            if chosen {
                painter.circle_stroke(at, br + 2.0, Stroke::new(2.0, Color32::WHITE));
            }
            if over {
                hot = Some((What::Ext(i), segs[i].bytes, segs[i].files));
                out.hovered = Some(i);
            }
            let font = (br * 0.36).clamp(9.5, 17.0);
            if br * 1.7 > segs[i].label.len() as f32 * font * 0.52 {
                let two = br > 30.0;
                let pos = at - egui::vec2(0.0, if two { font * 0.4 } else { 0.0 });
                painter.text(pos + egui::vec2(0.0, 1.0), Align2::CENTER_CENTER, &segs[i].label, egui::FontId::proportional(font), Color32::from_black_alpha(140));
                painter.text(pos, Align2::CENTER_CENTER, &segs[i].label, egui::FontId::proportional(font), Color32::WHITE);
                if two {
                    painter.text(at + egui::vec2(0.0, font * 0.65), Align2::CENTER_CENTER, fmt_size(segs[i].bytes), egui::FontId::proportional(font * 0.72), Color32::from_white_alpha(215));
                }
            }
        }
        // The kind's name sits on the rim of its bubble.
        let label = format!("{}  {}", DISTRICTS[cluster.kind].to_uppercase(), fmt_size(cluster.bytes));
        let galley = painter.layout_no_wrap(label, egui::FontId::proportional(10.5), mix(c, Color32::WHITE, 0.3));
        if r > galley.size().x * 0.42 {
            let at = centre + egui::vec2(-galley.size().x * 0.5, -r - galley.size().y * 0.5);
            painter.rect_filled(Rect::from_min_size(at, galley.size()).expand2(egui::vec2(6.0, 2.0)), 6.0, Color32::from_black_alpha(170));
            painter.galley(at, galley, Color32::WHITE);
        }
    }
    if left_out > 0 {
        painter.text(rect.left_bottom() + egui::vec2(10.0, -8.0), Align2::LEFT_BOTTOM, format!("The {left_out} smallest types are not drawn."), egui::FontId::proportional(12.0), theme::TEXT_WEAK);
    }
    // The bubbles never quite hold still.
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    if let Some((what, bytes, files)) = hot {
        out.resp = out.resp.on_hover_ui_at_pointer(|ui| describe(ui, what, bytes, files, total, segs, ""));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(label: &str, kind: usize, bytes: u64) -> Seg {
        Seg { label: label.into(), kind, bytes, files: 1 }
    }

    #[test]
    fn slices_fill_both_rings_and_gather_the_small() {
        let mut segs = vec![seg(".mp4", 4, 600_000), seg(".png", 1, 250_000), seg(".jpg", 1, 100_000), seg(".rs", 3, 49_000)];
        for k in 0..10 {
            segs.push(seg(&format!(".x{k}"), 7, 100));
        }
        let all = slices(&segs, None);
        for ring in 0..2 {
            let mut ring_slices: Vec<&Slice> = all.iter().filter(|s| s.ring == ring).collect();
            ring_slices.sort_by(|a, b| a.from.total_cmp(&b.from));
            assert!(ring_slices[0].from.abs() < 1e-6);
            assert!((ring_slices.last().unwrap().to - 1.0).abs() < 1e-4);
            for pair in ring_slices.windows(2) {
                assert!((pair[0].to - pair[1].from).abs() < 1e-5, "no gaps or overlaps");
            }
        }
        // Biggest kind first; the ten tiny types become one slice.
        assert_eq!(all[0].what, What::Kind(4));
        assert_eq!(all.iter().filter(|s| matches!(s.what, What::Rest(7, 10))).count(), 1);
        assert!(!all.iter().any(|s| matches!(s.what, What::Ext(i) if i >= 4)));
        // Each extension lies inside its kind's slice.
        let pictures = all.iter().find(|s| s.what == What::Kind(1)).unwrap();
        for s in all.iter().filter(|s| matches!(s.what, What::Ext(1) | What::Ext(2))) {
            assert!(s.from >= pictures.from - 1e-6 && s.to <= pictures.to + 1e-6);
        }
        assert!(slices(&[], None).is_empty());

        // One kind alone: it fills the inner ring, and its extensions fill the outer one.
        let other = slices(&segs, Some(7));
        assert_eq!(other[0].what, What::Kind(7));
        assert!((other[0].to - other[0].from - 1.0).abs() < 1e-5);
        assert_eq!(other.iter().filter(|s| matches!(s.what, What::Ext(_))).count(), 10, "the small ones now have room");
        assert!(slices(&segs, Some(2)).is_empty(), "a kind with nothing in it shows nothing");
    }

    #[test]
    fn packed_circles_never_overlap() {
        let radii: Vec<f32> = (0..60).map(|k| 1.0 + (k * 7 % 13) as f32 * 0.4).collect();
        let spots = pack(&radii, 0.1);
        for i in 0..radii.len() {
            for j in i + 1..radii.len() {
                let d = (spots[i].0 - spots[j].0).hypot(spots[i].1 - spots[j].1);
                assert!(d >= radii[i] + radii[j] + 0.099, "{i} and {j} overlap");
            }
        }
        // The biggest is in the middle (the first of them, when several are as big).
        let most = radii.iter().copied().fold(0.0, f32::max);
        let big = radii.iter().position(|r| *r == most).unwrap();
        assert_eq!(spots[big], (0.0, 0.0));
    }
}
