//! Dirtle's icons, drawn with the painter so they stay crisp at any scale and need no font or
//! image file. Each is a small picture on a 20-unit grid: gradient-filled shapes in the app's
//! palette, with a soft shadow under the line icons. A disabled icon is drawn in one tone.

use crate::navs::NavIcon;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke};

#[derive(Clone, Copy, Debug)]
pub enum Icon {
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
    Blocks,
    Types,
    BySize,
    ByDate,
    Cone,
    Preview,
    Sidebar,
    Grid,
    Minimise,
    Maximise,
    Restore,
    Launch,
    Info,
    Help,
    Folder,
    File,
    Accept,
    Cancel,
    MoveHere,
    Link,
    OpenWith,
    Admin,
    Properties,
    CopyPath,
    Shortcut,
    Zip,
    More,
    Customize,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

// The palette. Each colour comes as a light top and a deeper bottom for gradients.
const TEAL: (Color32, Color32) = (rgb(126, 232, 212), rgb(38, 152, 142));
const SKY: (Color32, Color32) = (rgb(138, 196, 255), rgb(64, 118, 214));
const AMBER: (Color32, Color32) = (rgb(255, 216, 112), rgb(238, 162, 50));
const AMBER_DEEP: (Color32, Color32) = (rgb(214, 150, 48), rgb(190, 124, 34));
const CORAL: (Color32, Color32) = (rgb(250, 132, 118), rgb(204, 72, 70));
const GREEN: (Color32, Color32) = (rgb(132, 226, 152), rgb(52, 160, 100));
const VIOLET: (Color32, Color32) = (rgb(186, 164, 255), rgb(112, 96, 216));
const PAPER: (Color32, Color32) = (rgb(252, 253, 255), rgb(208, 220, 238));
const STEEL: (Color32, Color32) = (rgb(228, 234, 244), rgb(146, 162, 188));
const SLATE: (Color32, Color32) = (rgb(84, 106, 140), rgb(52, 70, 100));
const WOOD: (Color32, Color32) = (rgb(222, 168, 96), rgb(170, 116, 56));
const INK_LINE: Color32 = rgb(112, 136, 176);
const DARK: Color32 = rgb(16, 26, 42);
const LINE_TEAL: Color32 = rgb(132, 226, 208);
const LINE_GREEN: Color32 = rgb(124, 220, 148);

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()), f(a.a(), b.a()))
}

/// The drawing surface for one icon: a 20 by 20 grid mapped onto `r`.
struct Art<'a> {
    p: &'a egui::Painter,
    r: Rect,
    /// The colour for one-tone drawing, and for the plain parts of a full-colour icon.
    ink: Color32,
    vivid: bool,
}

impl Art<'_> {
    fn s(&self) -> f32 {
        self.r.width() / 20.0
    }

    fn pt(&self, x: f32, y: f32) -> Pos2 {
        self.r.min + egui::vec2(x, y) * self.s()
    }

    /// A palette colour as drawn: itself, or for a disabled icon the ink at a matching strength.
    fn c(&self, colour: Color32) -> Color32 {
        if self.vivid {
            return colour;
        }
        let lum = (0.299 * colour.r() as f32 + 0.587 * colour.g() as f32 + 0.114 * colour.b() as f32) / 255.0;
        self.ink.gamma_multiply((0.3 + 0.7 * lum) * colour.a() as f32 / 255.0)
    }

    /// Fills a convex shape with a top-to-bottom gradient.
    fn fill(&self, pts: &[(f32, f32)], (top, bottom): (Color32, Color32)) {
        let (top, bottom) = (self.c(top), self.c(bottom));
        let pos: Vec<Pos2> = pts.iter().map(|&(x, y)| self.pt(x, y)).collect();
        let (y0, y1) = pos.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.y), hi.max(p.y)));
        let shade = |y: f32| mix(top, bottom, if y1 > y0 { (y - y0) / (y1 - y0) } else { 0.0 });
        let n = pos.len() as u32;
        let centre = (pos.iter().fold(egui::Vec2::ZERO, |a, p| a + p.to_vec2()) / n as f32).to_pos2();
        let mut mesh = egui::Mesh::default();
        for p in &pos {
            mesh.colored_vertex(*p, shade(p.y));
        }
        mesh.colored_vertex(centre, shade(centre.y));
        for i in 0..n {
            mesh.add_triangle(i, (i + 1) % n, n);
        }
        self.p.add(egui::Shape::mesh(mesh));
        // A mesh has hard edges; a hairline round it smooths them.
        self.p.add(egui::Shape::closed_line(pos, Stroke::new(0.8, mix(top, bottom, 0.5))));
    }

    /// The outline of a rounded rectangle, for [`Art::fill`].
    fn round(x0: f32, y0: f32, x1: f32, y1: f32, rad: f32) -> Vec<(f32, f32)> {
        let rad = rad.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0);
        let mut pts = Vec::with_capacity(20);
        for (cx, cy, start) in [(x1 - rad, y0 + rad, -90.0f32), (x1 - rad, y1 - rad, 0.0), (x0 + rad, y1 - rad, 90.0), (x0 + rad, y0 + rad, 180.0)] {
            for step in 0..=4 {
                let a = (start + 22.5 * step as f32).to_radians();
                pts.push((cx + rad * a.cos(), cy + rad * a.sin()));
            }
        }
        pts
    }

    fn rrect(&self, x0: f32, y0: f32, x1: f32, y1: f32, rad: f32, colours: (Color32, Color32)) {
        self.fill(&Self::round(x0, y0, x1, y1, rad), colours);
    }

    fn flat(&self, x0: f32, y0: f32, x1: f32, y1: f32, rad: f32, colour: Color32) {
        self.p.rect_filled(Rect::from_min_max(self.pt(x0, y0), self.pt(x1, y1)), rad * self.s(), self.c(colour));
    }

    fn disc(&self, cx: f32, cy: f32, rad: f32, colours: (Color32, Color32)) {
        let pts: Vec<(f32, f32)> = (0..24)
            .map(|i| {
                let a = i as f32 * std::f32::consts::TAU / 24.0;
                (cx + rad * a.cos(), cy + rad * a.sin())
            })
            .collect();
        self.fill(&pts, colours);
    }

    fn dot(&self, cx: f32, cy: f32, rad: f32, colour: Color32) {
        self.p.circle_filled(self.pt(cx, cy), rad * self.s(), self.c(colour));
    }

    fn ring(&self, cx: f32, cy: f32, rad: f32, width: f32, colour: Color32) {
        self.p.circle_stroke(self.pt(cx, cy), rad * self.s(), Stroke::new(width * self.s(), self.c(colour)));
    }

    /// A line through `pts` with rounded ends.
    fn path(&self, pts: &[(f32, f32)], width: f32, colour: Color32) {
        let pos: Vec<Pos2> = pts.iter().map(|&(x, y)| self.pt(x, y)).collect();
        let (w, colour) = (width * self.s(), self.c(colour));
        for end in [pos[0], pos[pos.len() - 1]] {
            self.p.circle_filled(end, w / 2.0, colour);
        }
        self.p.add(egui::Shape::line(pos, Stroke::new(w, colour)));
    }

    /// A line icon stroke: the path over its own soft shadow.
    fn stroke(&self, pts: &[(f32, f32)], width: f32, colour: Color32) {
        if self.vivid {
            let under: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| (x, y + 1.0)).collect();
            self.path(&under, width, Color32::from_black_alpha(110));
        }
        self.path(pts, width, colour);
    }

    fn folder(&self, x0: f32, y0: f32, x1: f32, y1: f32) {
        let (w, h) = (x1 - x0, y1 - y0);
        self.rrect(x0, y0, x0 + 0.46 * w, y0 + 0.4 * h, 1.2, AMBER_DEEP);
        self.rrect(x0, y0 + 0.16 * h, x1, y1, 1.6, AMBER_DEEP);
        self.rrect(x0, y0 + 0.32 * h, x1, y1, 1.6, AMBER);
        self.path(&[(x0 + 1.4, y0 + 0.32 * h + 1.0), (x1 - 1.4, y0 + 0.32 * h + 1.0)], 0.7, Color32::from_white_alpha(120));
    }

    /// A photograph: sky, sun and two hills in a white border.
    fn photo(&self, x0: f32, y0: f32, x1: f32, y1: f32) {
        self.rrect(x0, y0, x1, y1, 2.0, PAPER);
        let (a, b, c, d) = (x0 + 1.3, y0 + 1.3, x1 - 1.3, y1 - 1.3);
        self.rrect(a, b, c, d, 1.0, SKY);
        self.dot(c - 3.4, b + 3.0, 1.7, rgb(255, 228, 130));
        let w = c - a;
        self.fill(&[(a, d), (a + 0.34 * w, d - 5.6), (a + 0.68 * w, d)], (rgb(84, 190, 130), rgb(40, 130, 96)));
        self.fill(&[(a + 0.4 * w, d), (a + 0.72 * w, d - 4.2), (c, d - 0.6), (c, d)], (rgb(120, 214, 150), rgb(60, 156, 110)));
    }

    /// A sheet of paper with a folded corner.
    fn document(&self) {
        self.fill(&[(4.0, 1.8), (12.4, 1.8), (16.0, 5.4), (16.0, 18.2), (4.0, 18.2)], PAPER);
        self.fill(&[(12.4, 1.8), (16.0, 5.4), (12.4, 5.4)], (rgb(176, 192, 220), rgb(146, 164, 196)));
        for (y, end) in [(8.6, 13.6), (11.2, 13.6), (13.8, 11.0)] {
            self.path(&[(6.4, y), (end, y)], 1.1, SKY.1);
        }
    }

    /// A monitor on its stand; `screen` is the picture's gradient.
    fn monitor(&self, screen: (Color32, Color32)) {
        self.rrect(8.6, 13.5, 11.4, 16.4, 0.3, STEEL);
        self.rrect(5.5, 16.0, 14.5, 17.6, 0.8, STEEL);
        self.rrect(1.4, 2.6, 18.6, 14.2, 1.8, SLATE);
        self.rrect(2.7, 3.9, 17.3, 12.9, 0.9, screen);
        self.fill(&[(2.7, 3.9), (9.5, 3.9), (2.7, 10.0)], (Color32::from_white_alpha(56), Color32::from_white_alpha(8)));
    }
}

/// Draws a toolbar icon in `r`. `vivid` is false for a disabled button, which is drawn in `ink` alone.
pub fn draw_icon(p: &egui::Painter, r: Rect, icon: Icon, ink: Color32, vivid: bool) {
    // Keep the art square and centred whatever the slot's shape.
    let side = r.width().min(r.height());
    let a = Art { p, r: Rect::from_center_size(r.center(), egui::vec2(side, side)), ink, vivid };
    match icon {
        Icon::Back => {
            a.stroke(&[(15.5, 10.0), (5.0, 10.0)], 2.0, LINE_TEAL);
            a.stroke(&[(9.2, 5.3), (4.5, 10.0), (9.2, 14.7)], 2.0, LINE_TEAL);
        }
        Icon::Forward => {
            a.stroke(&[(4.5, 10.0), (15.0, 10.0)], 2.0, LINE_TEAL);
            a.stroke(&[(10.8, 5.3), (15.5, 10.0), (10.8, 14.7)], 2.0, LINE_TEAL);
        }
        Icon::Up => {
            a.stroke(&[(10.0, 15.5), (10.0, 5.0)], 2.0, LINE_TEAL);
            a.stroke(&[(5.3, 9.2), (10.0, 4.5), (14.7, 9.2)], 2.0, LINE_TEAL);
        }
        Icon::Refresh => {
            // Three quarters of a circle, ending in an arrowhead at the upper right.
            let at = |deg: f32, rad: f32| {
                let t = deg.to_radians();
                (10.0 + rad * t.cos(), 10.0 + rad * t.sin())
            };
            let arc: Vec<(f32, f32)> = (0..=26).map(|i| at(30.0 + i as f32 * 10.0, 6.0)).collect();
            a.stroke(&arc, 2.0, LINE_GREEN);
            let (ex, ey) = at(290.0, 6.0);
            let (tx, ty) = (-(290.0f32.to_radians()).sin(), (290.0f32.to_radians()).cos());
            a.fill(&[(ex + tx * 4.4, ey + ty * 4.4), (ex + ty * 3.2, ey - tx * 3.2), (ex - ty * 3.2, ey + tx * 3.2)], (LINE_GREEN, LINE_GREEN));
        }
        Icon::Plus => {
            a.stroke(&[(10.0, 4.5), (10.0, 15.5)], 2.0, LINE_TEAL);
            a.stroke(&[(4.5, 10.0), (15.5, 10.0)], 2.0, LINE_TEAL);
        }
        Icon::Close => {
            a.path(&[(6.0, 6.0), (14.0, 14.0)], 1.4, ink);
            a.path(&[(14.0, 6.0), (6.0, 14.0)], 1.4, ink);
        }
        Icon::NewItem => {
            a.folder(1.5, 3.5, 15.5, 15.0);
            a.dot(14.6, 14.4, 5.1, Color32::from_black_alpha(150));
            a.disc(14.6, 14.4, 4.3, GREEN);
            a.path(&[(14.6, 12.2), (14.6, 16.6)], 1.5, Color32::WHITE);
            a.path(&[(12.4, 14.4), (16.8, 14.4)], 1.5, Color32::WHITE);
        }
        Icon::Cut => {
            a.stroke(&[(6.9, 12.9), (14.6, 2.8)], 1.7, STEEL.0);
            a.stroke(&[(13.1, 12.9), (5.4, 2.8)], 1.7, STEEL.0);
            a.ring(5.4, 15.0, 2.5, 1.7, CORAL.0);
            a.ring(14.6, 15.0, 2.5, 1.7, CORAL.0);
            a.dot(10.0, 8.8, 0.9, SLATE.1);
        }
        Icon::Copy => {
            a.rrect(2.8, 2.2, 12.4, 13.8, 1.6, SKY);
            a.flat(6.6, 5.2, 17.6, 18.2, 2.0, Color32::from_black_alpha(120));
            a.rrect(7.4, 6.0, 17.2, 17.8, 1.6, PAPER);
            for y in [9.4, 11.9, 14.4] {
                a.path(&[(9.6, y), (15.0, y)], 1.0, INK_LINE);
            }
        }
        Icon::Paste => {
            a.rrect(3.2, 3.4, 16.8, 18.2, 2.0, WOOD);
            a.rrect(5.4, 6.4, 14.6, 16.2, 1.0, PAPER);
            a.rrect(6.8, 1.6, 13.2, 5.6, 1.4, STEEL);
            for y in [9.6, 12.2] {
                a.path(&[(7.4, y), (12.6, y)], 1.0, INK_LINE);
            }
        }
        Icon::Rename => {
            // A pencil from its point at the lower left to its eraser at the upper right.
            let d = std::f32::consts::FRAC_1_SQRT_2;
            let (u, n, hw) = ((d, -d), (d, d), 2.3f32);
            let on = |d: f32, side: f32| (3.4 + u.0 * d + n.0 * side, 16.6 + u.1 * d + n.1 * side);
            let band = |d0: f32, d1: f32, colours| a.fill(&[on(d0, -hw), on(d1, -hw), on(d1, hw), on(d0, hw)], colours);
            a.path(&[(9.5, 17.6), (17.0, 17.6)], 1.3, LINE_TEAL);
            a.fill(&[on(0.0, 0.0), on(4.0, -hw), on(4.0, hw)], (rgb(246, 220, 176), rgb(226, 190, 140)));
            a.fill(&[on(0.0, 0.0), on(1.7, -0.98), on(1.7, 0.98)], (DARK, DARK));
            band(4.0, 12.8, AMBER);
            band(12.8, 14.6, STEEL);
            band(14.6, 17.0, (rgb(255, 160, 170), rgb(232, 110, 128)));
        }
        Icon::Trash => {
            a.rrect(7.8, 2.2, 12.2, 5.0, 1.0, CORAL);
            a.rrect(3.2, 4.2, 16.8, 6.8, 1.0, (rgb(255, 160, 146), CORAL.0));
            a.fill(&[(4.8, 7.6), (15.2, 7.6), (14.2, 17.2), (13.4, 17.9), (6.6, 17.9), (5.8, 17.2)], CORAL);
            for x in [8.1, 10.0, 11.9] {
                a.path(&[(x, 10.0), (x, 15.4)], 1.0, Color32::from_rgba_unmultiplied(255, 226, 220, 190));
            }
        }
        Icon::Eye => {
            let upper = (0..=12).map(|i| i as f32 / 12.0).map(|t| (1.4 + 17.2 * t, 10.0 - 5.6 * (t * std::f32::consts::PI).sin()));
            let lower = (1..12).rev().map(|i| i as f32 / 12.0).map(|t| (1.4 + 17.2 * t, 10.0 + 5.6 * (t * std::f32::consts::PI).sin()));
            let almond: Vec<(f32, f32)> = upper.chain(lower).collect();
            a.fill(&almond, PAPER);
            a.disc(10.0, 10.0, 4.0, TEAL);
            a.dot(10.0, 10.0, 1.9, DARK);
            a.dot(8.7, 8.6, 0.9, Color32::WHITE);
        }
        Icon::List => {
            for (y, bullet, end) in [(5.0, TEAL, 17.5), (10.0, AMBER, 15.0), (15.0, SKY, 17.5)] {
                a.rrect(2.5, y - 1.6, 5.7, y + 1.6, 0.9, bullet);
                a.rrect(7.8, y - 1.1, end, y + 1.1, 1.1, STEEL);
            }
        }
        Icon::Grid => {
            a.rrect(2.4, 2.4, 9.2, 9.2, 1.6, SKY);
            a.rrect(10.8, 2.4, 17.6, 9.2, 1.6, AMBER);
            a.rrect(2.4, 10.8, 9.2, 17.6, 1.6, GREEN);
            a.rrect(10.8, 10.8, 17.6, 17.6, 1.6, CORAL);
        }
        Icon::Treemap => {
            a.rrect(2.0, 2.4, 10.6, 17.6, 1.4, TEAL);
            a.rrect(11.8, 2.4, 18.0, 9.6, 1.4, VIOLET);
            a.rrect(11.8, 10.8, 14.6, 17.6, 1.0, AMBER);
            a.rrect(15.6, 10.8, 18.0, 17.6, 1.0, CORAL);
        }
        Icon::Blocks => {
            // A tall block behind, a short one in front.
            for (cx, top, base, half, colours) in [(7.4, 2.0, 12.6, 5.2, [SKY, TEAL, VIOLET]), (12.4, 8.6, 15.0, 5.4, [AMBER, AMBER_DEEP, WOOD])] {
                let q = half / 2.0;
                a.fill(&[(cx - half, top + q), (cx, top + 2.0 * q), (cx, base + 2.0 * q), (cx - half, base + q)], colours[1]);
                a.fill(&[(cx, top + 2.0 * q), (cx + half, top + q), (cx + half, base + q), (cx, base + 2.0 * q)], colours[2]);
                a.fill(&[(cx, top), (cx + half, top + q), (cx, top + 2.0 * q), (cx - half, top + q)], colours[0]);
            }
        }
        Icon::Types => {
            // Three bars of different heights with a dot under each: sizes by kind.
            for (x, top, colours) in [(2.6, 9.0, VIOLET), (7.8, 3.0, AMBER), (13.0, 6.4, TEAL)] {
                a.rrect(x, top, x + 4.4, 14.2, 1.2, colours);
                a.dot(x + 2.2, 16.8, 1.1, colours.1);
            }
        }
        Icon::BySize => {
            // Blocks in order, biggest first.
            for (x, top, colours) in [(2.0, 3.0, AMBER), (7.6, 7.4, VIOLET), (13.2, 11.0, TEAL)] {
                a.rrect(x, top, x + 4.6, 15.4, 1.2, colours);
            }
            a.path(&[(2.0, 17.6), (17.8, 17.6)], 1.2, LINE_TEAL);
        }
        Icon::ByDate => {
            // A clock face.
            a.dot(10.0, 10.0, 7.8, rgb(34, 70, 92));
            a.ring(10.0, 10.0, 7.8, 1.6, LINE_TEAL);
            a.stroke(&[(10.0, 5.2), (10.0, 10.0), (13.6, 12.2)], 1.8, rgb(244, 176, 66));
        }
        Icon::Cone => {
            // A cone seen from the side: a point at the top, a ring of cards round the rim.
            a.fill(&[(10.0, 3.0), (17.6, 14.2), (10.0, 17.4), (2.4, 14.2)], (rgb(70, 132, 150), rgb(34, 70, 92)));
            a.path(&[(10.0, 3.0), (2.4, 14.2)], 1.0, LINE_TEAL);
            a.path(&[(10.0, 3.0), (17.6, 14.2)], 1.0, LINE_TEAL);
            a.rrect(7.6, 1.2, 12.4, 4.8, 1.2, AMBER);
            for (x, y, colours) in [(0.6, 12.4, SKY), (7.6, 15.2, VIOLET), (14.6, 12.4, TEAL)] {
                a.rrect(x, y, x + 4.8, y + 3.4, 1.0, colours);
            }
        }
        Icon::Preview => a.photo(1.6, 3.2, 18.4, 16.8),
        Icon::Sidebar => {
            a.rrect(1.8, 3.2, 18.2, 16.8, 2.0, SLATE);
            a.rrect(3.2, 4.6, 8.2, 15.4, 1.0, TEAL);
            for (y, end) in [(7.2, 16.2), (10.0, 14.6), (12.8, 16.2)] {
                a.path(&[(10.4, y), (end, y)], 1.1, rgb(196, 208, 228));
            }
        }
        Icon::Launch => {
            a.rrect(2.8, 6.0, 14.0, 17.2, 2.0, SLATE);
            a.stroke(&[(8.6, 11.4), (16.4, 3.6)], 2.0, LINE_TEAL);
            a.stroke(&[(11.4, 3.6), (16.4, 3.6), (16.4, 8.6)], 2.0, LINE_TEAL);
        }
        Icon::Help => {
            a.disc(10.0, 10.0, 8.2, VIOLET);
            p.text(a.pt(10.0, 10.2), egui::Align2::CENTER_CENTER, "?", egui::FontId::proportional(13.0 * a.s()), a.c(Color32::WHITE));
        }
        Icon::Info => {
            a.disc(10.0, 10.0, 8.2, TEAL);
            a.dot(10.0, 6.0, 1.3, Color32::WHITE);
            a.flat(9.0, 8.5, 11.0, 14.8, 0.9, Color32::WHITE);
        }
        Icon::Folder => a.folder(1.8, 3.4, 18.2, 16.8),
        Icon::File => a.document(),
        Icon::Accept => {
            a.disc(10.0, 10.0, 8.4, GREEN);
            a.path(&[(5.8, 10.4), (8.8, 13.4), (14.4, 7.0)], 2.0, Color32::WHITE);
        }
        Icon::Cancel => {
            a.disc(10.0, 10.0, 8.4, CORAL);
            a.path(&[(6.8, 6.8), (13.2, 13.2)], 2.0, Color32::WHITE);
            a.path(&[(13.2, 6.8), (6.8, 13.2)], 2.0, Color32::WHITE);
        }
        Icon::MoveHere => {
            a.folder(1.5, 5.5, 13.5, 16.0);
            a.stroke(&[(10.0, 3.6), (18.0, 3.6)], 1.8, LINE_TEAL);
            a.stroke(&[(15.0, 1.2), (18.0, 3.6), (15.0, 6.0)], 1.8, LINE_TEAL);
        }
        Icon::Link => {
            a.disc(10.0, 10.0, 8.2, SKY);
            a.ring(10.0, 10.0, 8.0, 0.9, Color32::from_white_alpha(170));
            a.p.add(egui::Shape::ellipse_stroke(a.pt(10.0, 10.0), egui::vec2(3.6, 8.0) * a.s(), Stroke::new(0.9 * a.s(), a.c(Color32::from_white_alpha(200)))));
            a.path(&[(2.4, 10.0), (17.6, 10.0)], 0.9, Color32::from_white_alpha(200));
        }
        Icon::OpenWith => {
            a.rrect(2.0, 2.0, 9.0, 9.0, 1.4, SKY);
            a.rrect(11.0, 2.0, 18.0, 9.0, 1.4, AMBER);
            a.rrect(2.0, 11.0, 9.0, 18.0, 1.4, VIOLET);
            a.stroke(&[(11.6, 14.5), (17.4, 14.5)], 1.8, LINE_TEAL);
            a.stroke(&[(14.5, 11.6), (14.5, 17.4)], 1.8, LINE_TEAL);
        }
        Icon::Admin => {
            // A shield in two colours.
            a.fill(&[(10.0, 1.8), (17.4, 4.2), (16.6, 11.6), (10.0, 18.4), (3.4, 11.6), (2.6, 4.2)], SKY);
            a.fill(&[(10.0, 1.8), (17.4, 4.2), (17.0, 9.6), (10.0, 9.6)], AMBER);
            a.fill(&[(3.0, 9.6), (10.0, 9.6), (10.0, 18.4), (3.4, 11.6)], AMBER);
        }
        Icon::Properties => {
            a.rrect(2.6, 2.4, 17.4, 17.6, 2.0, PAPER);
            for y in [6.2, 10.0, 13.8] {
                a.dot(6.0, y, 1.2, TEAL.1);
                a.path(&[(8.8, y), (14.6, y)], 1.2, INK_LINE);
            }
        }
        Icon::CopyPath => {
            a.rrect(1.6, 4.4, 18.4, 15.6, 2.4, SLATE);
            a.path(&[(7.4, 7.0), (4.8, 13.0)], 1.5, AMBER.0);
            for x in [9.6, 12.6, 15.6] {
                a.dot(x, 12.6, 1.0, Color32::WHITE);
            }
        }
        Icon::Shortcut => {
            a.document();
            a.rrect(1.6, 9.8, 10.2, 18.4, 1.6, PAPER);
            a.stroke(&[(3.6, 16.4), (7.8, 12.2)], 1.5, SKY.1);
            a.stroke(&[(4.4, 11.8), (8.2, 11.8), (8.2, 15.6)], 1.5, SKY.1);
        }
        Icon::Zip => {
            a.folder(1.8, 3.4, 18.2, 16.8);
            for i in 0..6 {
                let y = 4.4 + 2.0 * i as f32;
                let x = if i % 2 == 0 { 9.0 } else { 10.4 };
                a.flat(x, y, x + 1.6, y + 1.6, 0.2, DARK);
            }
        }
        Icon::More => {
            for x in [4.0, 10.0, 16.0] {
                a.disc(x, 10.0, 2.2, TEAL);
            }
        }
        Icon::Customize => {
            for (y, knob) in [(5.0, 13.0), (10.0, 7.0), (15.0, 11.0)] {
                a.path(&[(2.5, y), (17.5, y)], 1.4, STEEL.1);
                a.disc(knob, y, 2.3, AMBER);
            }
        }
        Icon::Minimise | Icon::Maximise | Icon::Restore => window_glyph(p, r, icon, ink),
    }
}

/// A window control glyph, as Windows draws them: hairlines on whole pixels, filling `r`.
pub fn window_glyph(p: &egui::Painter, r: Rect, icon: Icon, ink: Color32) {
    let px = 1.0 / p.ctx().pixels_per_point();
    // Snap to the pixel grid so one-pixel lines stay sharp.
    let snap = |v: f32| (v / px).round() * px;
    let r = Rect::from_min_size(egui::pos2(snap(r.left()), snap(r.top())), egui::vec2(snap(r.width()), snap(r.height())));
    let st = Stroke::new(px.max(1.0), ink);
    match icon {
        Icon::Minimise => {
            let y = snap(r.center().y) + px / 2.0;
            p.line_segment([egui::pos2(r.left(), y), egui::pos2(r.right(), y)], st);
        }
        Icon::Maximise => {
            p.rect_stroke(r, 1.5, st, egui::StrokeKind::Inside);
        }
        Icon::Restore => {
            let d = snap(r.width() * 0.22);
            let front = Rect::from_min_max(r.left_top() + egui::vec2(0.0, d), r.right_bottom() - egui::vec2(d, 0.0));
            p.rect_stroke(front, 1.5, st, egui::StrokeKind::Inside);
            let h = px / 2.0;
            p.add(egui::Shape::line(
                vec![
                    egui::pos2(r.left() + d, r.top() + d),
                    egui::pos2(r.left() + d, r.top() + h),
                    egui::pos2(r.right() - h, r.top() + h),
                    egui::pos2(r.right() - h, r.bottom() - d),
                    egui::pos2(r.right() - d, r.bottom() - d),
                ],
                st,
            ));
        }
        _ => {
            p.line_segment([r.left_top(), r.right_bottom()], st);
            p.line_segment([r.right_top(), r.left_bottom()], st);
        }
    }
}

/// Draws a quick-nav icon in `r`.
pub fn draw_nav_icon(p: &egui::Painter, r: Rect, kind: NavIcon, ink: Color32) {
    let a = Art { p, r, ink, vivid: true };
    match kind {
        NavIcon::Folder => a.folder(1.8, 3.4, 18.2, 16.8),
        NavIcon::Computer => {
            a.monitor(SKY);
            // Four panes on the screen.
            for (x, y) in [(7.9, 5.9), (10.4, 5.9), (7.9, 8.4), (10.4, 8.4)] {
                a.flat(x, y, x + 2.0, y + 2.0, 0.3, Color32::from_white_alpha(230));
            }
        }
        NavIcon::Desktop => {
            a.monitor((rgb(170, 140, 250), rgb(250, 150, 130)));
            a.flat(2.7, 11.1, 17.3, 12.9, 0.6, Color32::from_black_alpha(130));
            a.dot(4.4, 12.0, 0.6, LINE_TEAL);
        }
        NavIcon::Home => {
            a.rrect(13.4, 3.4, 15.6, 8.4, 0.4, (CORAL.1, CORAL.1));
            a.rrect(3.8, 9.0, 16.2, 17.8, 1.0, (rgb(252, 244, 228), rgb(220, 204, 178)));
            a.fill(&[(10.0, 2.0), (19.0, 10.2), (1.0, 10.2)], CORAL);
            a.rrect(8.4, 12.0, 11.6, 17.8, 0.6, (rgb(170, 112, 70), rgb(126, 78, 46)));
        }
        NavIcon::Documents => a.document(),
        NavIcon::Downloads => {
            a.stroke(&[(3.0, 13.2), (3.0, 17.0), (17.0, 17.0), (17.0, 13.2)], 1.8, STEEL.0);
            a.stroke(&[(10.0, 2.6), (10.0, 12.2)], 2.2, LINE_GREEN);
            a.stroke(&[(5.8, 8.2), (10.0, 12.6), (14.2, 8.2)], 2.2, LINE_GREEN);
        }
        NavIcon::Pictures => a.photo(1.6, 3.2, 18.4, 16.8),
        NavIcon::Music => {
            let note = (rgb(244, 150, 226), rgb(150, 120, 250));
            a.fill(&[(7.2, 3.9), (16.8, 2.0), (16.8, 5.2), (7.2, 7.1)], note);
            a.path(&[(8.0, 5.0), (8.0, 14.6)], 1.6, rgb(206, 138, 240));
            a.path(&[(16.0, 3.4), (16.0, 13.0)], 1.6, rgb(206, 138, 240));
            a.disc(5.8, 14.8, 2.7, note);
            a.disc(13.8, 13.2, 2.7, note);
        }
        NavIcon::Videos => {
            a.rrect(1.6, 3.8, 18.4, 16.2, 2.6, CORAL);
            a.fill(&[(8.0, 6.6), (14.2, 10.0), (8.0, 13.4)], (Color32::WHITE, rgb(236, 240, 248)));
        }
        NavIcon::Drive => {
            a.rrect(1.5, 6.0, 18.5, 14.6, 2.0, STEEL);
            a.rrect(1.5, 10.6, 18.5, 14.6, 2.0, (rgb(150, 164, 190), rgb(110, 124, 152)));
            a.path(&[(4.2, 12.6), (10.0, 12.6)], 1.0, SLATE.1);
            a.dot(15.4, 12.6, 1.1, rgb(96, 236, 130));
        }
    }
}
