//! The About box: an animated scene of turtles walking a small file system, then who Dirtle is
//! and the way into Help and the licenses.

use crate::theme;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2};

/// What the user did in the About box this frame.
pub enum AboutEvent {
    Close,
    /// Open Help at this topic.
    Help(&'static str),
    /// The version details were copied; the text is for the status bar.
    Copied(String),
}

const WIDTH: f32 = 640.0;
const SCENE_HEIGHT: f32 = 250.0;
const CORNER: u8 = 14;

/// The turtle photographs, loaded the first time the box opens.
pub struct Art {
    /// Each faces right. Lead walker first, then the two that stroll along the ground.
    turtles: [egui::TextureHandle; 3],
}

impl Art {
    pub fn load(ctx: &egui::Context) -> Self {
        let load = |name: &str, bytes: &[u8]| {
            let img = image::load_from_memory(bytes).expect("built-in picture").to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied(size, &img), egui::TextureOptions::LINEAR)
        };
        Self {
            turtles: [
                load("turtle box", include_bytes!("../assets/turtles/box.png")),
                load("turtle hatchling", include_bytes!("../assets/turtles/hatchling.png")),
                load("turtle slider", include_bytes!("../assets/turtles/slider.png")),
            ],
        }
    }
}

/// The version line used in the box and by "Copy details".
pub fn details() -> String {
    format!("Dirtle {} ({} {})", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH)
}

// ---------------------------------------------------------------------------------------------
// The scene. Everything is a function of the time, so there is no state to keep.

/// The little file system: three folders, each with two folders, each with two files.
type Subfolder = (&'static str, [&'static str; 2]);
const TREE: [(&str, [Subfolder; 2]); 3] = [
    ("Documents", [("Letters", ["plan.docx", "notes.txt"]), ("Taxes", ["2026.xlsx", "receipt.pdf"])]),
    ("Pictures", [("Reef", ["hatchling.jpg", "coral.png"]), ("Beach", ["sunrise.jpg", "shells.jpg"])]),
    ("Projects", [("dirtle", ["main.rs", "Cargo.toml"]), ("site", ["index.html", "style.css"])]),
];
/// The trips the lead turtle makes, as (folder, subfolder, file).
const TRIPS: [(usize, usize, usize); 6] = [(1, 0, 0), (2, 0, 0), (0, 1, 0), (1, 1, 1), (2, 1, 1), (0, 0, 1)];

const OUT: f64 = 7.0; // seconds to walk one level down
const STAY: f64 = 2.5; // looking at the file
const BACK: f64 = 6.0; // seconds per level on the way back
const REST: f64 = 1.5;
const TRIP: f64 = 3.0 * OUT + STAY + 3.0 * BACK + REST;

/// Where the lead turtle is on its trip.
struct Walk {
    trip: (usize, usize, usize),
    /// 0 at This PC, 1 at the folder, 2 at the subfolder, 3 at the file.
    depth: f32,
    returning: bool,
    /// Seconds spent at the file, while it is there.
    at_file: Option<f32>,
    moving: bool,
}

fn walk(t: f64) -> Walk {
    let trip = TRIPS[(t / TRIP) as usize % TRIPS.len()];
    let s = t % TRIP;
    // Mostly a steady plod, easing a little at each stop.
    let ease = |u: f64| (0.7 * u + 0.3 * u * u * (3.0 - 2.0 * u)) as f32;
    let (depth, returning, at_file, moving) = if s < 3.0 * OUT {
        let leg = (s / OUT).floor();
        (leg as f32 + ease(s / OUT - leg), false, None, true)
    } else if s < 3.0 * OUT + STAY {
        (3.0, false, Some((s - 3.0 * OUT) as f32), false)
    } else if s < 3.0 * OUT + STAY + 3.0 * BACK {
        let b = (s - 3.0 * OUT - STAY) / BACK;
        (3.0 - (b.floor() as f32 + ease(b - b.floor())), true, None, true)
    } else {
        (0.0, true, None, false)
    };
    Walk { trip, depth, returning, at_file, moving }
}

fn fade(c: Color32, alpha: f32) -> Color32 {
    c.gamma_multiply(alpha.clamp(0.0, 1.0))
}

/// A point on the S-curve from `a` to `b`, leaving and arriving level.
fn curve(a: Pos2, b: Pos2, u: f32) -> Pos2 {
    let (c1, c2) = (egui::pos2((a.x + b.x) / 2.0, a.y), egui::pos2((a.x + b.x) / 2.0, b.y));
    let v = 1.0 - u;
    let w = [v * v * v, 3.0 * v * v * u, 3.0 * v * u * u, u * u * u];
    egui::pos2(
        w[0] * a.x + w[1] * c1.x + w[2] * c2.x + w[3] * b.x,
        w[0] * a.y + w[1] * c1.y + w[2] * c2.y + w[3] * b.y,
    )
}

fn folder_glyph(p: &egui::Painter, c: Pos2, alpha: f32, open: bool) {
    let back = fade(Color32::from_rgb(206, 140, 40), alpha);
    let front = fade(if open { Color32::from_rgb(255, 208, 112) } else { theme::AMBER }, alpha);
    p.rect_filled(Rect::from_min_size(c + egui::vec2(-11.0, -9.0), egui::vec2(10.0, 5.0)), 2.0, back);
    p.rect_filled(Rect::from_min_size(c + egui::vec2(-11.0, -6.0), egui::vec2(22.0, 15.0)), 2.5, back);
    let lift = if open { 2.5 } else { 0.0 };
    p.rect_filled(Rect::from_min_size(c + egui::vec2(-11.0, -3.0 + lift), egui::vec2(22.0, 12.0 - lift)), 2.5, front);
}

fn file_glyph(p: &egui::Painter, c: Pos2, name: &str, alpha: f32) {
    let band = match name.rsplit('.').next().unwrap_or("") {
        "jpg" | "png" => Color32::from_rgb(92, 190, 120),
        "rs" | "toml" | "html" | "css" => Color32::from_rgb(110, 160, 240),
        "xlsx" => Color32::from_rgb(70, 170, 110),
        "pdf" => Color32::from_rgb(226, 96, 88),
        _ => Color32::from_rgb(150, 170, 200),
    };
    let page = Rect::from_center_size(c, egui::vec2(15.0, 19.0));
    p.rect_filled(page, 2.0, fade(Color32::from_rgb(232, 238, 246), alpha));
    p.rect_filled(Rect::from_min_max(egui::pos2(page.left(), page.bottom() - 6.0), page.max), 2.0, fade(band, alpha));
    for (i, w) in [9.0, 7.0].into_iter().enumerate() {
        let y = page.top() + 4.0 + 4.0 * i as f32;
        p.line_segment(
            [egui::pos2(page.left() + 3.0, y), egui::pos2(page.left() + 3.0 + w, y)],
            Stroke::new(1.0, fade(Color32::from_rgb(150, 164, 184), alpha)),
        );
    }
}

/// Draws a turtle standing on `feet`, `width` wide, walking with a bob and a rock.
fn turtle(p: &egui::Painter, tex: &egui::TextureHandle, feet: Pos2, width: f32, faces_left: bool, stride: f32, moving: bool) {
    let size = tex.resolution_vec2();
    let (w, h) = (width, width * size.y / size.x);
    let (bob, rock) = if moving { ((stride * 2.0).sin().abs() * 2.0, stride.sin() * 0.045) } else { (0.0, 0.0) };
    p.add(egui::Shape::ellipse_filled(feet + egui::vec2(0.0, -1.0), egui::vec2(w * 0.42, 3.5), Color32::from_black_alpha(70)));
    let centre = feet + egui::vec2(0.0, -h / 2.0 - bob);
    let (sin, cos) = rock.sin_cos();
    let corner = |dx: f32, dy: f32| centre + egui::vec2(dx * cos - dy * sin, dx * sin + dy * cos);
    let (u0, u1) = if faces_left { (1.0, 0.0) } else { (0.0, 1.0) };
    let mut mesh = egui::Mesh::with_texture(tex.id());
    for (dx, dy, u, v) in [(-w / 2.0, -h / 2.0, u0, 0.0), (w / 2.0, -h / 2.0, u1, 0.0), (w / 2.0, h / 2.0, u1, 1.0), (-w / 2.0, h / 2.0, u0, 1.0)] {
        mesh.vertices.push(egui::epaint::Vertex { pos: corner(dx, dy), uv: egui::pos2(u, v), color: Color32::WHITE });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(mesh));
}

fn scene(ui: &mut egui::Ui, art: &Art, t: f64) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(WIDTH, SCENE_HEIGHT), Sense::hover());
    let p = ui.painter_at(rect);
    let o = rect.min.to_vec2();
    p.rect_filled(rect, CornerRadius { nw: CORNER, ne: CORNER, sw: 0, se: 0 }, theme::HERO);
    // A soft light behind the tree, and the ground the strollers walk on.
    for (r, a) in [(200.0, 4), (120.0, 5)] {
        p.circle_filled(rect.center() + egui::vec2(0.0, -20.0), r, Color32::from_rgba_unmultiplied(62, 190, 170, a));
    }
    let ground = rect.bottom() - 12.0;
    p.rect_filled(Rect::from_min_max(egui::pos2(rect.left(), ground - 3.0), rect.max), 0.0, Color32::from_rgb(13, 26, 46));
    p.line_segment([egui::pos2(rect.left(), ground - 3.0), egui::pos2(rect.right(), ground - 3.0)], Stroke::new(1.0, Color32::from_rgb(40, 66, 100)));

    let w = walk(t);
    let (fi, si, li) = w.trip;
    let font = FontId::proportional(12.0);

    // Node positions: This PC, then a column each for folders, subfolders and files.
    let root = egui::pos2(86.0, 118.0) + o;
    let folder = |i: usize| egui::pos2(216.0, 62.0 + 56.0 * i as f32) + o;
    let sub = |j: usize| egui::pos2(366.0, 90.0 + 56.0 * j as f32) + o;
    let file = |k: usize| egui::pos2(506.0, 90.0 + 56.0 * k as f32) + o;
    let subs_alpha = (w.depth - 0.8) / 0.25;
    let files_alpha = (w.depth - 1.8) / 0.25;

    // Lines, drawn first. The ones on the turtle's route are teal.
    let line = |a: Pos2, b: Pos2, on: bool, alpha: f32| {
        let colour = if on { theme::ACCENT } else { Color32::from_rgb(52, 78, 112) };
        let pts: Vec<Pos2> = (0..=20).map(|i| curve(a, b, i as f32 / 20.0)).collect();
        p.add(egui::Shape::line(pts, Stroke::new(if on { 1.8 } else { 1.2 }, fade(colour, alpha))));
    };
    let label_w = |s: &str| p.layout_no_wrap(s.to_owned(), font.clone(), Color32::WHITE).size().x;
    let after = |at: Pos2, name: &str| at + egui::vec2(18.0 + label_w(name) + 6.0, 0.0);
    let before = |at: Pos2| at + egui::vec2(-16.0, 0.0);
    for i in 0..3 {
        line(after(root, "This PC"), before(folder(i)), i == fi && w.depth > 0.0, 1.0);
    }
    for j in 0..2 {
        line(after(folder(fi), TREE[fi].0), before(sub(j)), j == si && w.depth > 1.0, subs_alpha);
    }
    for k in 0..2 {
        line(after(sub(si), TREE[fi].1[si].0), before(file(k)), k == li && w.depth > 2.0, files_alpha);
    }

    // Nodes. The one the turtle has reached is selected, as a row is in Dirtle.
    let reached = w.depth.round() as usize;
    let node = |at: Pos2, name: &str, is_file: bool, selected: bool, open: bool, alpha: f32| {
        if alpha <= 0.0 {
            return;
        }
        if selected {
            let r = Rect::from_min_max(at + egui::vec2(-17.0, -15.0), at + egui::vec2(18.0 + label_w(name) + 7.0, 15.0));
            p.rect_filled(r, 6.0, fade(theme::SELECT, alpha));
            p.rect_stroke(r, 6.0, Stroke::new(1.0, fade(theme::ACCENT, alpha * 0.7)), egui::StrokeKind::Inside);
        }
        if is_file {
            file_glyph(&p, at, name, alpha);
        } else {
            folder_glyph(&p, at, alpha, open);
        }
        let colour = if selected { theme::TEXT_STRONG } else { theme::TEXT };
        p.text(at + egui::vec2(18.0, 0.0), Align2::LEFT_CENTER, name, font.clone(), fade(colour, alpha));
    };
    // This PC is a small monitor.
    {
        let sel = reached == 0;
        if sel {
            let r = Rect::from_min_max(root + egui::vec2(-17.0, -15.0), root + egui::vec2(18.0 + label_w("This PC") + 7.0, 15.0));
            p.rect_filled(r, 6.0, theme::SELECT);
        }
        let screen = Rect::from_center_size(root + egui::vec2(0.0, -2.0), egui::vec2(22.0, 15.0));
        p.rect_filled(screen, 2.5, Color32::from_rgb(120, 170, 230));
        p.rect_filled(screen.shrink(2.0), 1.5, Color32::from_rgb(26, 48, 84));
        p.rect_filled(Rect::from_center_size(root + egui::vec2(0.0, 8.5), egui::vec2(10.0, 2.0)), 1.0, Color32::from_rgb(120, 170, 230));
        p.text(root + egui::vec2(18.0, 0.0), Align2::LEFT_CENTER, "This PC", font.clone(), theme::TEXT_STRONG);
    }
    for (i, (name, _)) in TREE.iter().enumerate() {
        node(folder(i), name, false, i == fi && reached == 1, i == fi && w.depth > 0.9, 1.0);
    }
    for (j, (name, _)) in TREE[fi].1.iter().enumerate() {
        node(sub(j), name, false, j == si && reached == 2, j == si && w.depth > 1.9, subs_alpha);
    }
    for (k, name) in TREE[fi].1[si].1.iter().enumerate() {
        node(file(k), name, true, k == li && reached == 3, false, files_alpha);
    }
    // Opening the file: rings spread from it.
    if let Some(s) = w.at_file {
        for n in 0..2 {
            let u = ((s - 0.15 - 0.45 * n as f32) / 0.9).clamp(0.0, 1.0);
            if u > 0.0 && u < 1.0 {
                p.circle_stroke(file(li), 10.0 + 22.0 * u, Stroke::new(2.0, fade(theme::AMBER, 1.0 - u)));
            }
        }
    }

    // The path so far, as Dirtle shows it beside the tabs.
    let mut path = String::from("This PC");
    for (level, name) in [TREE[fi].0, TREE[fi].1[si].0, TREE[fi].1[si].1[li]].into_iter().enumerate() {
        if w.depth >= level as f32 + 0.9 {
            path.push('\\');
            path.push_str(name);
        }
    }
    let crumb = p.layout_no_wrap(path, FontId::monospace(12.5), theme::ACCENT_LIGHT);
    let pill = Rect::from_min_size(rect.min + egui::vec2(16.0, 12.0), crumb.size() + egui::vec2(20.0, 10.0));
    p.rect_filled(pill, 6.0, Color32::from_rgba_unmultiplied(8, 16, 30, 190));
    p.galley(pill.min + egui::vec2(10.0, 5.0), crumb, theme::ACCENT_LIGHT);
    let caption = match (w.at_file, w.returning) {
        (Some(_), _) => "Enter  opens it",
        (None, false) if w.moving => "Type, Enter  drills in",
        (None, true) if w.moving => "Backspace  goes back up",
        _ => "",
    };
    p.text(rect.right_top() + egui::vec2(-16.0, 22.0), Align2::RIGHT_CENTER, caption, FontId::proportional(12.0), theme::TEXT_WEAK);

    // The two strollers on the ground, one each way, wrapping round.
    let span = WIDTH as f64 + 160.0;
    let x1 = rect.left() - 80.0 + ((t * 9.0) % span) as f32;
    turtle(&p, &art.turtles[1], egui::pos2(x1, ground + 1.0), 44.0, false, (t * 4.0) as f32, true);
    let x2 = rect.right() + 80.0 - ((t * 5.5 + 300.0) % span) as f32;
    turtle(&p, &art.turtles[2], egui::pos2(x2, ground + 3.0), 58.0, true, (t * 2.6) as f32, true);

    // The lead turtle walks the route, standing just left of each node it reaches.
    let stops = [root, folder(fi), sub(si), file(li)].map(|n| n + egui::vec2(-46.0, 17.0));
    let leg = (w.depth.floor() as usize).min(2);
    let at = curve(stops[leg], stops[leg + 1], w.depth - leg as f32);
    turtle(&p, &art.turtles[0], at, 56.0, w.returning && w.moving, (t * 3.2) as f32, w.moving);

    p.rect_filled(Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - 2.0), rect.max), 0.0, theme::ACCENT);
}

/// One of the four feature cards.
fn card(ui: &mut egui::Ui, width: f32, title: &str, detail: &str) {
    egui::Frame::new()
        .fill(theme::BG)
        .stroke(Stroke::new(1.0, theme::LINE))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(width - 26.0);
            ui.set_min_height(46.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(title).strong().color(theme::ACCENT_LIGHT));
                ui.label(RichText::new(detail).small().color(theme::TEXT_WEAK));
            });
        });
}

/// Draws the box as a modal over the window. Esc or a click outside closes it.
pub fn show(ctx: &egui::Context, logo: &egui::TextureHandle, art: &Art) -> Option<AboutEvent> {
    let mut event = None;
    // The scene moves, so keep drawing while the box is open.
    ctx.request_repaint();
    let t = ctx.input(|i| i.time);
    let frame = egui::Frame::new()
        .fill(theme::RAISED)
        .corner_radius(CORNER)
        .stroke(Stroke::new(1.0, Color32::from_rgb(44, 60, 84)))
        .shadow(egui::Shadow { offset: [0, 14], blur: 40, spread: 0, color: Color32::from_black_alpha(170) });

    let modal = egui::Modal::new(egui::Id::unique("dirtle about")).frame(frame).show(ctx, |ui| {
        ui.set_width(WIDTH);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        scene(ui, art, t);

        egui::Frame::new().inner_margin(Margin::symmetric(24, 16)).show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            // Name, promise and version.
            ui.horizontal(|ui| {
                ui.add(egui::Image::new(logo).fit_to_exact_size(egui::vec2(60.0, 60.0)));
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Dirtle").size(30.0).color(theme::TEXT_STRONG));
                        ui.add_space(4.0);
                        egui::Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 20))
                            .corner_radius(10)
                            .inner_margin(Margin::symmetric(9, 2))
                            .show(ui, |ui| ui.label(RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).small()));
                    });
                    ui.label(RichText::new("Your files, carried with care.").size(15.0).color(theme::ACCENT_LIGHT));
                    ui.label(
                        RichText::new("A fast, keyboard-first file explorer for Windows. Slow and steady never felt this quick.")
                            .color(theme::TEXT_WEAK),
                    );
                });
            });
            ui.add_space(4.0);

            let card_w = (ui.available_width() - 8.0) / 2.0;
            for row in [
                [
                    ("Just type", "Filter as you type, or type a path and press Enter."),
                    ("See your space", "Folder sizes in the list and a treemap of where it went."),
                ],
                [
                    ("Hands on the keys", "Every command has a shortcut. Something is always selected."),
                    ("Scriptable", "An MCP server lets an assistant drive Dirtle for you."),
                ],
            ] {
                ui.horizontal(|ui| {
                    for (title, detail) in row {
                        card(ui, card_w, title, detail);
                    }
                });
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let primary = egui::Button::new(RichText::new("Open Help   F1").color(theme::CHROME).strong()).fill(theme::ACCENT);
                if ui.add(primary).clicked() {
                    event = Some(AboutEvent::Help("welcome"));
                }
                if ui.button("Tutorials").clicked() {
                    event = Some(AboutEvent::Help("t1-first-five-minutes"));
                }
                if ui.button("Shortcuts").clicked() {
                    event = Some(AboutEvent::Help("shortcuts"));
                }
                if ui.button("Licenses").on_hover_text("The open-source software inside Dirtle").clicked() {
                    event = Some(AboutEvent::Help("licenses"));
                }
                if ui.button("Copy details").on_hover_text("Copy the version details, for a problem report").clicked() {
                    let text = details();
                    ui.ctx().copy_text(text.clone());
                    event = Some(AboutEvent::Copied(format!("Copied {text}")));
                }
            });

            ui.separator();
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(RichText::new(details()).small().color(theme::TEXT_WEAK));
                    ui.label(RichText::new("Built with egui and kit  ·  © 2026 LarryC42").small().color(theme::TEXT_WEAK));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        event = Some(AboutEvent::Close);
                    }
                });
            });
        });
    });
    if modal.should_close() && event.is_none() {
        event = Some(AboutEvent::Close);
    }
    event
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_walk_goes_out_to_the_file_and_back() {
        assert_eq!(walk(0.0).depth, 0.0);
        let there = walk(3.0 * OUT + 0.1);
        assert_eq!(there.depth, 3.0);
        assert!(there.at_file.is_some() && !there.moving);
        let back = walk(3.0 * OUT + STAY + 1.5 * BACK);
        assert!(back.returning && back.depth > 1.0 && back.depth < 2.0);
        // The next trip is a different route.
        assert_ne!(walk(0.0).trip, walk(TRIP).trip);
    }
}
