//! The Cone tree view, after the cone trees of Xerox PARC's Information Visualizer (1991):
//! the folder at the top of a cone, its contents around the rim, and each folder among them
//! at the top of a cone of its own. The tree turns to bring what you pick to the front.

use crate::blocks::{district, DISTRICTS};
use crate::explorer::{fmt_size, Action};
use crate::scan::read_dir_fast;
use crate::theme;
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Stroke};
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

/// Most items shown around one cone. The rest are counted, not drawn.
pub const MAX_KIDS: usize = 40;

pub struct Node {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    /// A file's size. Folders are looked up in the measured sizes when drawn.
    pub size: u64,
    pub kids: Vec<Node>,
    /// Items left out because the cone was full.
    pub more: usize,
}

/// Reads `dir` into a node, `depth` levels down, keeping at most `cap` of its items (the
/// levels below keep `MAX_KIDS`). Folders come first, then names in order.
pub fn read(dir: &Path, depth: usize, hidden: bool, cap: usize) -> Node {
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| dir.display().to_string());
    let mut node = Node { name, path: dir.to_path_buf(), is_dir: true, size: 0, kids: Vec::new(), more: 0 };
    if depth == 0 {
        return node;
    }
    let mut found: Vec<(String, bool, bool, u64)> = Vec::new();
    let _ = read_dir_fast(dir, &mut |e| {
        if hidden || !(e.hidden || e.name.starts_with('.')) {
            found.push((e.name, e.is_dir, e.is_reparse, e.size));
        }
        true
    });
    found.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| crate::explorer::cmp_ignore_case(&a.0, &b.0)));
    node.more = found.len().saturating_sub(cap);
    for (name, is_dir, link, size) in found.into_iter().take(cap) {
        let path = dir.join(&name);
        node.kids.push(if is_dir && !link {
            read(&path, depth - 1, hidden, MAX_KIDS)
        } else {
            Node { name, path, is_dir, size, kids: Vec::new(), more: 0 }
        });
    }
    node
}

/// The tree for one folder, read in the background.
#[derive(Default)]
pub struct Cone {
    pub root: Option<PathBuf>,
    pub hidden: bool,
    pub tree: Option<Node>,
    pub loading: bool,
    rx: Option<Receiver<Node>>,
}

impl Cone {
    pub fn start(&mut self, root: Option<PathBuf>, hidden: bool) {
        self.tree = None;
        self.rx = None;
        self.hidden = hidden;
        self.loading = root.is_some();
        self.root = root.clone();
        if let Some(root) = root {
            let (tx, rx) = mpsc::channel();
            self.rx = Some(rx);
            std::thread::spawn(move || {
                // Everything in the folder itself is kept: the view picks what to show, by the filter.
                let _ = tx.send(read(&root, 2, hidden, usize::MAX));
            });
        }
    }

    pub fn poll(&mut self) {
        match self.rx.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(tree)) => {
                self.tree = Some(tree);
                self.rx = None;
                self.loading = false;
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.rx = None;
                self.loading = false;
            }
            _ => {}
        }
    }

    /// Makes the next poll of the owner read the folder again.
    pub fn stale(&mut self) {
        self.root = None;
    }
}

/// What the view remembers between frames.
pub struct State {
    key: Option<PathBuf>,
    /// Where the main cone is turning to, and each inner cone, by its place on the rim.
    spin: f32,
    sub: HashMap<usize, f32>,
    zoom: f32,
    turning: bool,
    /// The node last clicked: (rim place, inner place).
    picked: Option<(usize, Option<usize>)>,
    /// How many cards the main rim had, to notice the filter changing it.
    rim: usize,
    /// The tab's focused item the tree last turned to face.
    front: Option<PathBuf>,
    /// Wheel movement not yet enough for a whole step.
    wheel: f32,
    /// Where the main cone is drawn now, on its way to `spin`.
    shown: f32,
    /// The `spin` the cone was last sent towards, and when it is due there.
    aim: f32,
    due: f64,
    /// How long after the last move the tree may still be turning, in seconds. However far
    /// behind it is, it arrives in this time, so it turns faster the further it has to go.
    pub settle: f32,
}

/// The turning time the tree starts with.
pub const SETTLE: f32 = 0.25;

/// One frame of a turn that must be over in `left` seconds: how much of the way still to go
/// is covered in `dt` seconds. Quick at first, gentle at the end, and all of it by the time.
pub fn catch_up(dt: f32, left: f32) -> f32 {
    if left <= dt || left <= 0.0 {
        return 1.0;
    }
    let f = dt / left;
    1.0 - (1.0 - f) * (1.0 - f)
}

impl Default for State {
    fn default() -> Self {
        Self { key: None, spin: 0.0, sub: HashMap::new(), zoom: 1.0, turning: false, picked: None, rim: 0, front: None, wheel: 0.0, shown: 0.0, aim: 0.0, due: 0.0, settle: SETTLE }
    }
}

/// Which of `n` rim cards is nearest the front when the cone has turned by `spin`.
pub fn front_card(spin: f32, n: usize) -> usize {
    let n = n.max(1);
    ((-spin / (TAU / n as f32)).round() as i64).rem_euclid(n as i64) as usize
}

/// The rim card that Up (`step` -1) or Down (+1) moves to from `at`, going round the rim.
pub fn step_card(at: Option<usize>, step: isize, n: usize) -> Option<usize> {
    if n == 0 {
        return None;
    }
    Some(match at {
        Some(i) => (i as isize + step).rem_euclid(n as isize) as usize,
        None => 0,
    })
}

/// The nearest angle to `from` that points the same way as `to`, so a turn takes the short way.
pub fn nearest_turn(from: f32, to: f32) -> f32 {
    from + (to - from + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0
}

/// Radius of the main cone's rim, and the distance from one level to the next.
const R1: f32 = 1.0;
const STEP: f32 = 1.7;
/// How far the rims are turned towards the viewer, and how far the near side drops.
const YAW: f32 = 0.5;
const PITCH: f32 = 0.10;
const EYE: f32 = 4.2;

/// The tree lies on its side, as PARC drew its directory trees: the folder on the left and
/// each level a step to the right. A rim is a circle standing upright, seen nearly edge on,
/// so its cards form a column with the near ones in front.
struct View {
    origin: Pos2,
    unit: f32,
}

impl View {
    /// `level` along the tree, `up` down the screen, `away` into it. Also the scale at that depth.
    fn at(&self, level: f32, up: f32, away: f32) -> (Pos2, f32) {
        let s = EYE / (EYE + away);
        (self.origin + egui::vec2(level * STEP + away * YAW * s, up * s - away * PITCH) * self.unit, s)
    }
}

fn hull(mut pts: Vec<Pos2>) -> Vec<Pos2> {
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let cross = |o: Pos2, a: Pos2, b: Pos2| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
    let mut out: Vec<Pos2> = Vec::new();
    for pass in 0..2 {
        let start = out.len();
        let iter: Box<dyn Iterator<Item = &Pos2>> = if pass == 0 { Box::new(pts.iter()) } else { Box::new(pts.iter().rev()) };
        for &p in iter {
            while out.len() >= start + 2 && cross(out[out.len() - 2], out[out.len() - 1], p) <= 0.0 {
                out.pop();
            }
            out.push(p);
        }
        out.pop();
    }
    out
}

fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// The colour that marks each kind of item, as a stripe on its card.
const KIND: [Color32; 8] = [
    Color32::from_rgb(236, 160, 40),
    Color32::from_rgb(140, 104, 236),
    Color32::from_rgb(40, 150, 220),
    Color32::from_rgb(30, 170, 130),
    Color32::from_rgb(226, 84, 130),
    Color32::from_rgb(226, 112, 50),
    Color32::from_rgb(76, 110, 226),
    Color32::from_rgb(112, 132, 164),
];

const SKY_TOP: Color32 = Color32::from_rgb(8, 22, 58);
const SKY_LOW: Color32 = Color32::from_rgb(46, 104, 170);
const FLOOR_FAR: Color32 = Color32::from_rgb(128, 166, 210);
const FLOOR_NEAR: Color32 = Color32::from_rgb(196, 216, 238);
const PAPER: Color32 = Color32::from_rgb(236, 241, 250);
const INK: Color32 = Color32::from_rgb(20, 30, 52);

/// Something to draw, with how far away it is.
/// A card's place in the tree: its position on the main rim, and on an inner rim if it is there.
type Place = (usize, Option<usize>);

enum Piece<'a> {
    Cone { apex: (f32, f32, f32), radius: f32 },
    Card { node: &'a Node, at: (f32, f32, f32), from: (f32, f32, f32), level: u8, place: (usize, Option<usize>), biggest: u64 },
}

fn shade(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// Draws the tree and turns clicks into actions.
/// `shown` is what the folder's list shows, in its order: the filter, hidden items and sorting
/// all apply to the main rim. `icon` gives the picture for a path, once it has been fetched.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut egui::Ui,
    cone: &Cone,
    sizes: &HashMap<PathBuf, u64>,
    st: &mut State,
    shown: &[&Path],
    front: Option<&Path>,
    icon: &mut dyn FnMut(&Path, bool) -> Option<egui::TextureId>,
    out: &mut Vec<Action>,
) {
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    // A blue room with a pale floor.
    let floor = Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - rect.height() * 0.24), rect.max);
    shade(&painter, Rect::from_min_max(rect.min, floor.right_top()), SKY_TOP, SKY_LOW);
    shade(&painter, floor, FLOOR_FAR, FLOOR_NEAR);
    let loading = cone.loading;
    let Some(tree) = cone.tree.as_ref() else {
        painter.text(rect.center(), Align2::CENTER_CENTER, if loading { "Reading the folders…" } else { "Open a folder to see its tree." }, egui::FontId::proportional(15.0), Color32::WHITE);
        return;
    };
    let id = resp.id;
    let ctx = ui.ctx().clone();
    if st.key.as_deref() != Some(tree.path.as_path()) {
        // A new tree swings into place, a little more slowly than it turns.
        let due = ui.input(|i| i.time) + 0.7;
        *st = State { key: Some(tree.path.clone()), settle: st.settle, shown: 1.4, due, ..Default::default() };
    }
    if resp.hovered() {
        // Ctrl and the wheel (or a pinch) zoom. The wheel alone turns the tree, further down.
        st.zoom = (st.zoom * ui.input(|i| i.zoom_delta())).clamp(0.5, 5.0);
    }
    // The main rim holds what the list holds, as far as there is room.
    let by_path: HashMap<&Path, &Node> = tree.kids.iter().map(|k| (k.path.as_path(), k)).collect();
    let matching: Vec<&Node> = shown.iter().filter_map(|p| by_path.get(p).copied()).collect();
    let rim_more = matching.len().saturating_sub(MAX_KIDS);
    let kids: Vec<&Node> = matching.into_iter().take(MAX_KIDS).collect();
    if st.rim != kids.len() {
        // A different set of cards: forget which was picked and where the tree had turned to.
        st.rim = kids.len();
        st.picked = None;
        st.spin = 0.0;
        st.sub.clear();
        st.front = None;
    }
    let n = kids.len().max(1);
    // The tab's focused item is the selection: the tree turns to bring it to the front.
    if st.front.as_deref() != front {
        st.front = front.map(Path::to_path_buf);
        if let Some(i) = front.and_then(|f| kids.iter().position(|k| k.path == f)) {
            st.picked = Some((i, None));
            if !st.turning {
                st.spin = nearest_turn(st.spin, -(i as f32) * TAU / n as f32);
            }
        }
    }
    // Where the tree is drawn: on its way to where it was last sent. Each new move gives it
    // the settling time again from wherever it has got to, so it never falls further behind.
    let (time, dt) = ui.input(|i| (i.time, i.stable_dt.min(0.1)));
    if st.spin != st.aim {
        st.aim = st.spin;
        st.due = time + st.settle.max(0.0) as f64;
    }
    if st.turning {
        st.shown = st.spin;
    } else if st.shown != st.spin {
        let part = catch_up(dt, (st.due - time) as f32);
        st.shown = if part >= 1.0 { st.spin } else { st.shown + (st.spin - st.shown) * part };
        ctx.request_repaint();
    }
    let spin = st.shown;
    // The wheel turns the tree a card for each notch: up for the card above, down for the one below.
    if resp.hovered() && !kids.is_empty() {
        const NOTCH: f32 = 36.0;
        let (roll, zooming) = ui.input(|i| (i.smooth_scroll_delta.y, i.modifiers.ctrl || i.modifiers.command));
        if !zooming {
            st.wheel += roll;
        }
        let steps = (st.wheel / NOTCH).trunc();
        if steps != 0.0 {
            st.wheel -= steps * NOTCH;
            let at = front.and_then(|f| kids.iter().position(|k| k.path == f));
            if let Some(i) = step_card(at, -(steps as isize), kids.len()) {
                out.push(Action::Select { paths: vec![kids[i].path.clone()], toggle: false });
            }
        }
    } else {
        st.wheel = 0.0;
    }
    // Inner cones are as wide as their neighbours on the rim allow.
    let r2 = (R1 * (TAU / 2.0 / n as f32).sin() * 1.5).clamp(0.22, 0.6);
    let room = Rect::from_min_max(rect.min, floor.right_top());
    let unit = (rect.width() / (2.0 * STEP + 2.3)).min(room.height() / (2.0 * (R1 + r2) + 0.5)) * st.zoom;
    let view = View { origin: egui::pos2(rect.center().x - STEP * unit, room.center().y), unit };
    let size_of = |node: &Node| if node.is_dir { sizes.get(&node.path).copied().unwrap_or(0) } else { node.size };
    let reach = R1 + r2;

    // Lay everything out in space.
    let mut pieces: Vec<(f32, Piece)> = Vec::new();
    let root_at = (0.0, 0.0, 0.0);
    pieces.push((9.0, Piece::Cone { apex: root_at, radius: R1 }));
    pieces.push((-9.0, Piece::Card { node: tree, at: root_at, from: root_at, level: 0, place: (usize::MAX, None), biggest: 0 }));
    let biggest = kids.iter().map(|k| size_of(k)).max().unwrap_or(0);
    for (i, kid) in kids.iter().copied().enumerate() {
        let a = spin + i as f32 * TAU / n as f32;
        let at = (1.0, R1 * a.sin(), -R1 * a.cos());
        pieces.push((at.2, Piece::Card { node: kid, at, from: root_at, level: 1, place: (i, None), biggest }));
        if kid.kids.is_empty() {
            continue;
        }
        pieces.push((at.2 + 0.03, Piece::Cone { apex: at, radius: r2 }));
        let m = kid.kids.len();
        let turn = ctx.animate_value_with_time(id.with(("sub", i)), *st.sub.get(&i).unwrap_or(&0.0), st.settle.max(0.0));
        let inner_biggest = kid.kids.iter().map(size_of).max().unwrap_or(0);
        for (j, leaf) in kid.kids.iter().enumerate() {
            let b = turn + j as f32 * TAU / m as f32;
            let p = (2.0, at.1 + r2 * b.sin(), at.2 - r2 * b.cos());
            pieces.push((p.2 + 0.01, Piece::Card { node: leaf, at: p, from: at, level: 2, place: (i, Some(j)), biggest: inner_biggest }));
        }
    }
    // Far things first, so near ones are drawn over them.
    pieces.sort_by(|a, b| b.0.total_cmp(&a.0));

    let ring = |apex: &(f32, f32, f32), r: f32| -> Vec<Pos2> { (0..40).map(|k| k as f32 / 40.0 * TAU).map(|t| view.at(apex.0 + 1.0, apex.1 + r * t.sin(), apex.2 - r * t.cos()).0).collect() };
    // Where something at this depth falls on the floor.
    let floor_y = |away: f32| floor.top() + floor.height() * (0.5 - away / (2.6 * reach)).clamp(0.04, 0.96);
    let card_size = |level: u8, s: f32| {
        let (w, h, font) = match level {
            0 => (164.0, 28.0, 14.0),
            1 => (136.0, 22.0, 11.5),
            _ => (114.0, 18.0, 10.0),
        };
        let k = s * (unit / 150.0).clamp(0.7, 1.5);
        (egui::vec2(w, h) * k, font * k, k)
    };
    // Shadows first, so everything stands over them.
    for (_, piece) in &pieces {
        if let Piece::Card { at, level, .. } = piece {
            let (pos, s) = view.at(at.0, at.1, at.2);
            let size = card_size(*level, s).0;
            let shadow = Rect::from_center_size(egui::pos2(pos.x, floor_y(at.2)), egui::vec2(size.x, size.y * 0.42));
            painter.rect_filled(shadow, 3.0, Color32::from_rgba_unmultiplied(20, 40, 80, 34));
        }
    }

    let pointer = resp.hover_pos();
    let mut cards: Vec<(Rect, &Node, Place)> = Vec::new();
    // The folder's own card, at the left: double-clicking it goes up to the folder above.
    let mut root_card: Option<Rect> = None;
    for (_, piece) in &pieces {
        match piece {
            Piece::Cone { apex, radius } => {
                let top = view.at(apex.0, apex.1, apex.2).0;
                let base = ring(apex, *radius);
                let mut all = base.clone();
                all.push(top);
                painter.add(egui::Shape::convex_polygon(hull(all), Color32::from_rgba_unmultiplied(170, 214, 255, 16), Stroke::NONE));
                painter.add(egui::Shape::closed_line(base, Stroke::new(1.0, Color32::from_rgba_unmultiplied(190, 224, 255, 60))));
            }
            Piece::Card { node, at, from, level, place, biggest } => {
                let (pos, s) = view.at(at.0, at.1, at.2);
                // Things farther away are smaller and fade into the room.
                let near = if *level == 0 { 1.0 } else { (0.5 - at.2 / (2.0 * reach)).clamp(0.0, 1.0) };
                let haze = 0.55 * (1.0 - near);
                let picked = st.picked == Some(*place);
                let (size, font, k) = card_size(*level, s);
                let card = Rect::from_center_size(pos, size);
                if *level > 0 {
                    let start = view.at(from.0, from.1, from.2).0;
                    painter.line_segment([start, card.left_center()], Stroke::new(1.0, Color32::from_rgba_unmultiplied(200, 228, 255, (40.0 + 70.0 * near) as u8)));
                }
                if !rect.intersects(card) {
                    continue;
                }
                let kind = KIND[district(node.is_dir, &crate::types::ext_of(&node.name))];
                let hot = pointer.is_some_and(|p| card.contains(p));
                let paper = if node.is_dir { Color32::from_rgb(255, 240, 206) } else { PAPER };
                let (body, ink) = if picked { (Color32::from_rgb(24, 52, 150), Color32::WHITE) } else { (blend(paper, SKY_LOW, haze), blend(INK, SKY_LOW, haze * 0.8)) };
                painter.rect_filled(card.translate(egui::vec2(1.5, 2.0) * k), 3.0 * k, Color32::from_black_alpha(50));
                painter.rect_filled(card, 3.0 * k, body);
                // A stripe down the left edge says what kind of thing it is.
                let stripe = Rect::from_min_max(card.min, egui::pos2(card.left() + 4.0 * k, card.bottom()));
                painter.rect_filled(stripe, egui::CornerRadius { nw: (3.0 * k) as u8, sw: (3.0 * k) as u8, ne: 0, se: 0 }, blend(kind, SKY_LOW, haze));
                if hot || picked {
                    painter.rect_stroke(card, 3.0 * k, Stroke::new(2.0, if picked { Color32::WHITE } else { theme::AMBER }), egui::StrokeKind::Outside);
                }
                // A bar along the foot of the card: this item's size beside its biggest sibling.
                let size_here = size_of(node);
                if *biggest > 0 && size_here > 0 {
                    let part = (size_here as f32 / *biggest as f32).sqrt().max(0.04);
                    let left = card.left() + 7.0 * k;
                    let bar = Rect::from_min_max(egui::pos2(left, card.bottom() - 3.6 * k), egui::pos2(left + (card.right() - 3.0 * k - left) * part, card.bottom() - 1.6 * k));
                    painter.rect_filled(bar, 1.0, blend(kind, body, 0.15));
                }
                // The item's own icon, as the list shows it.
                let side = (card.height() - 5.0 * k).min(22.0 * k);
                let mut text_left = 8.0 * k;
                if side >= 9.0 {
                    let slot = Rect::from_center_size(egui::pos2(card.left() + 7.0 * k + side / 2.0, card.center().y - 0.8 * k), egui::vec2(side, side));
                    if let Some(tex) = icon(&node.path, node.is_dir) {
                        let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                        painter.image(tex, slot, uv, blend(Color32::WHITE, SKY_LOW, haze * 0.8));
                    }
                    text_left = 10.0 * k + side;
                }
                if font >= 6.5 {
                    let room = ((card.width() - text_left - 4.0 * k) / (font * 0.55)) as usize;
                    let name: String = if node.name.chars().count() > room { node.name.chars().take(room.saturating_sub(1)).chain(['…']).collect() } else { node.name.clone() };
                    painter.text(card.left_center() + egui::vec2(text_left, -1.2 * k), Align2::LEFT_CENTER, name, egui::FontId::proportional(font), ink);
                }
                if *level > 0 {
                    cards.push((card, node, *place));
                } else {
                    root_card = Some(card);
                    if hot {
                        painter.rect_stroke(card, 3.0 * k, Stroke::new(2.0, theme::AMBER), egui::StrokeKind::Outside);
                    }
                }
            }
        }
    }
    let hidden: usize = rim_more + kids.iter().map(|k| k.more).sum::<usize>();
    if hidden > 0 {
        painter.text(rect.left_top() + egui::vec2(10.0, 8.0), Align2::LEFT_TOP, format!("Each cone shows its first {MAX_KIDS} items. {hidden} more are not drawn."), egui::FontId::proportional(12.0), Color32::from_white_alpha(170));
    }
    if kids.is_empty() {
        let why = if tree.kids.is_empty() { "This folder is empty." } else { "Nothing here matches the filter." };
        painter.text(room.center() + egui::vec2(0.0, 40.0), Align2::CENTER_CENTER, why, egui::FontId::proportional(15.0), Color32::WHITE);
    }

    // The nearest card under the pointer is the last one drawn there.
    let hovered = pointer.and_then(|p| cards.iter().rev().find(|(r, _, _)| r.contains(p)));
    // A drag turns the tree wherever it starts, on a card or between them: the cards cover
    // most of the tree, and a click on one is still a click.
    if resp.drag_started_by(egui::PointerButton::Primary) {
        st.turning = true;
        st.spin = spin;
    }
    if st.turning {
        st.spin += resp.drag_delta().y * 0.008;
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        if !resp.dragged() {
            st.turning = false;
            // Let go: the card nearest the front settles there and becomes the selection.
            if !kids.is_empty() {
                let i = front_card(st.spin, kids.len());
                st.spin = nearest_turn(st.spin, -(i as f32) * TAU / n as f32);
                st.picked = Some((i, None));
                out.push(Action::Select { paths: vec![kids[i].path.clone()], toggle: false });
            }
        }
    }
    if hovered.is_none() && pointer.is_some_and(|p| root_card.is_some_and(|r| r.contains(p))) {
        if resp.double_clicked() {
            out.push(Action::Up);
        }
        resp.on_hover_ui_at_pointer(|ui| {
            ui.strong(&tree.name);
            ui.weak("The folder shown · double-click or Esc to go up");
        });
        return;
    }
    if let Some((_, node, place)) = hovered {
        if resp.double_clicked() {
            out.push(if node.is_dir { Action::Navigate(Some(node.path.clone())) } else { Action::Open(node.path.clone()) });
        } else if resp.clicked() {
            // Turn the tree so the card comes to the front.
            st.picked = Some(*place);
            st.spin = nearest_turn(spin, -(place.0 as f32) * TAU / n as f32);
            if let Some(j) = place.1 {
                let m = kids[place.0].kids.len().max(1);
                let now = *st.sub.get(&place.0).unwrap_or(&0.0);
                st.sub.insert(place.0, nearest_turn(now, -(j as f32) * TAU / m as f32));
            } else {
                out.push(Action::Select { paths: vec![node.path.clone()], toggle: false });
            }
        }
        let size = size_of(node);
        resp.on_hover_ui_at_pointer(|ui| {
            ui.strong(&node.name);
            let kind = DISTRICTS[district(node.is_dir, &crate::types::ext_of(&node.name))];
            ui.weak(if node.is_dir && size == 0 { kind.to_string() } else { format!("{kind} · {}", fmt_size(size)) });
            if node.is_dir && !node.kids.is_empty() {
                ui.weak(format!("{} items", node.kids.len() + node.more));
            }
            ui.weak(if node.is_dir { "Click to bring to the front · double-click to go in" } else { "Click to bring to the front · double-click to open" });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_take_the_short_way_round() {
        assert!((nearest_turn(0.0, TAU - 0.1) + 0.1).abs() < 1e-4);
        assert!((nearest_turn(TAU * 3.0, 0.2) - (TAU * 3.0 + 0.2)).abs() < 1e-3);
        assert!((nearest_turn(1.0, 1.0) - 1.0).abs() < 1e-5);

        // Eight cards: each is an eighth of a turn from the next.
        assert_eq!(front_card(0.0, 8), 0);
        assert_eq!(front_card(-TAU / 8.0 * 3.1, 8), 3);
        assert_eq!(front_card(TAU / 8.0, 8), 7);
        assert_eq!(front_card(-TAU * 2.0, 8), 0);
        // Up and Down go round the rim, and start at the front card.
        assert_eq!(step_card(Some(7), 1, 8), Some(0));
        assert_eq!(step_card(Some(0), -1, 8), Some(7));
        assert_eq!(step_card(None, 1, 8), Some(0));
        assert_eq!(step_card(None, 1, 0), None);

        // A turn is over by its time however it is cut into frames, and never goes back.
        let mut left_to_go = 1.0f32;
        let (dt, mut left) = (0.016f32, SETTLE);
        while left > 0.0 {
            let part = catch_up(dt, left);
            assert!((0.0..=1.0).contains(&part));
            left_to_go *= 1.0 - part;
            left -= dt;
        }
        assert_eq!(left_to_go, 0.0, "it has arrived");
        assert_eq!(catch_up(0.016, 0.0), 1.0);
    }

    #[test]
    fn reads_two_levels_folders_first_and_caps_a_full_cone() {
        let dir = std::env::temp_dir().join(format!("dirtle-cone-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("zeta/deep")).unwrap();
        std::fs::write(dir.join("alpha.txt"), "12345").unwrap();
        std::fs::write(dir.join(".secret"), "x").unwrap();
        std::fs::write(dir.join("zeta/inner.rs"), "fn").unwrap();
        std::fs::write(dir.join("zeta/deep/too-far.txt"), "x").unwrap();
        let tree = read(&dir, 2, false, MAX_KIDS);
        let names: Vec<&str> = tree.kids.iter().map(|k| k.name.as_str()).collect();
        assert_eq!(names, ["zeta", "alpha.txt"]);
        assert_eq!(tree.kids[1].size, 5);
        let inner: Vec<&str> = tree.kids[0].kids.iter().map(|k| k.name.as_str()).collect();
        assert_eq!(inner, ["deep", "inner.rs"]);
        assert!(tree.kids[0].kids[0].kids.is_empty(), "only two levels are read");
        assert_eq!(read(&dir, 2, true, MAX_KIDS).kids.len(), 3);

        for k in 0..MAX_KIDS + 5 {
            std::fs::write(dir.join(format!("zeta/f{k:03}.bin")), "").unwrap();
        }
        let full = read(&dir, 2, false, MAX_KIDS);
        assert_eq!(full.kids[0].kids.len(), MAX_KIDS);
        assert_eq!(full.kids[0].more, 7);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
