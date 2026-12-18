//! Single files on a turning ring, in order: the biggest (or newest, or oldest) stands at the
//! front, and turning the ring brings the next one round. Drawing only; the order comes from
//! `types::ranked`.

use crate::blocks::{district, glass, mix, DISTRICTS};
use crate::explorer::fmt_size;
use crate::sunburst::{backdrop, ext_colour, Seg};
use crate::theme;
use crate::types::{ext_of, Rank, TypeFile};
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Stroke};
use std::f32::consts::TAU;
use std::sync::Arc;

/// The most files the ring holds: the head of the order.
pub const MOST: usize = 1000;

/// How many places the ring has. One behind the centre is left open, where files come and go.
const PLACES: f32 = 12.0;
/// Files this far either side of the front are drawn.
const REACH: f32 = 4.4;

pub struct State {
    /// The file at the front, by its place in the order.
    pub at: usize,
    /// Where the ring has turned to so far, catching up with `at`.
    pos: f32,
    /// Wheel movement not yet enough for a whole step.
    wheel: f32,
}

impl Default for State {
    fn default() -> Self {
        Self { at: 0, pos: -1.5, wheel: 0.0 }
    }
}

impl State {
    /// Back to the first file, with the ring swinging in.
    pub fn restart(&mut self) {
        *self = Self::default();
    }

    /// Moves `by` files along, stopping at either end of `len`.
    pub fn step(&mut self, by: isize, len: usize) {
        self.at = step(self.at, by, len);
    }
}

/// The place `by` files along from `at` in a list of `len`, stopping at either end.
pub fn step(at: usize, by: isize, len: usize) -> usize {
    (at as isize + by).clamp(0, len.max(1) as isize - 1) as usize
}

/// Where the file `offset` places from the front stands: across (-1 to 1), and near (1 at the
/// front, -1 at the back). None when it is out of sight behind.
pub fn place(offset: f32) -> Option<(f32, f32)> {
    (offset.abs() <= REACH).then(|| {
        let a = offset * TAU / PLACES;
        (a.sin(), a.cos())
    })
}

pub struct Out {
    pub resp: egui::Response,
}

fn name_of(f: &TypeFile) -> String {
    f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn short(text: &str, room: usize) -> String {
    if text.chars().count() > room { text.chars().take(room.saturating_sub(1)).chain(['…']).collect() } else { text.to_owned() }
}

/// Draws the ring. `files` are in order; `when` writes a date.
pub fn show(ui: &mut egui::Ui, files: &[Arc<TypeFile>], rank: Rank, st: &mut State, when: &dyn Fn(u64) -> String, empty: &str) -> Out {
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click());
    let painter = ui.painter_at(rect);
    backdrop(&painter, rect);
    let out = Out { resp };
    if files.is_empty() {
        painter.text(rect.center(), Align2::CENTER_CENTER, empty, egui::FontId::proportional(15.0), theme::TEXT_WEAK);
        return out;
    }
    st.at = st.at.min(files.len() - 1);
    // The wheel turns the ring a file at a time.
    if out.resp.hovered() {
        st.wheel += ui.input(|i| i.smooth_scroll_delta.y);
        while st.wheel.abs() >= 36.0 {
            st.step(if st.wheel < 0.0 { 1 } else { -1 }, files.len());
            st.wheel -= 36.0 * st.wheel.signum();
        }
    }
    // The ring catches up with where it was told to go.
    let gap = st.at as f32 - st.pos;
    if gap.abs() > 0.002 {
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        st.pos += gap * (1.0 - (-dt * 11.0).exp());
        ui.ctx().request_repaint();
    } else {
        st.pos = st.at as f32;
    }

    let centre = egui::pos2(rect.center().x, rect.top() + rect.height() * 0.54);
    let rx = (rect.width() * 0.34).min(rect.height() * 0.62);
    let ry = rx * 0.4;
    let tall = (rect.height() * 0.34).min(rx * 0.75);
    // The platform: a dark ring with a lit rim.
    let oval = |r: f32, lift: f32| -> Vec<Pos2> { (0..72).map(|k| k as f32 / 72.0 * TAU).map(|a| centre + egui::vec2(a.sin() * rx * r, a.cos() * ry * r + lift)).collect() };
    painter.add(egui::Shape::convex_polygon(oval(1.3, 12.0), Color32::from_black_alpha(90), Stroke::NONE));
    painter.add(egui::Shape::convex_polygon(oval(1.3, 0.0), Color32::from_rgb(26, 36, 52), Stroke::new(1.5, glass(theme::ACCENT, 0.35))));
    painter.add(egui::Shape::convex_polygon(oval(0.62, 0.0), theme::WELL, Stroke::new(1.0, theme::LINE)));

    let first = (st.pos - REACH).floor().max(0.0) as usize;
    let last = ((st.pos + REACH).ceil() as usize).min(files.len() - 1);
    // By size, every file is measured against the biggest of all. By date the sizes are in no
    // order, so the files in sight are measured against each other.
    let measured = if rank == Rank::Biggest { &files[..1] } else { &files[first..=last] };
    let most = measured.iter().map(|f| f.size).max().unwrap_or(1).max(1) as f32;
    let mut seen: Vec<(usize, f32, f32)> = (first..=last).filter_map(|k| place(k as f32 - st.pos).map(|(x, near)| (k, x, near))).collect();
    seen.sort_by(|a, b| a.2.total_cmp(&b.2));
    // Ordered by date, the date that counts is when the file was created.
    let date = |f: &TypeFile| if rank == Rank::Biggest { f.modified } else { f.created };
    let pointer = out.resp.hover_pos();
    let mut hit: Option<usize> = None;
    for &(k, x, near) in &seen {
        let f = &files[k];
        let name = name_of(f);
        let ext = ext_of(&name);
        let kind = district(false, &ext);
        let front = k == st.at;
        let scale = 0.52 + 0.48 * (near + 1.0) / 2.0;
        // Files fade as they go round to the back, where they leave.
        let offset = (k as f32 - st.pos).abs();
        let fade = ((REACH - offset) / 1.2).clamp(0.0, 1.0) * (0.45 + 0.55 * (near + 1.0) / 2.0);
        let base = ext_colour(&Seg { label: format!(".{ext}"), kind, bytes: 0, files: 0 }, 0);
        let foot = centre + egui::vec2(x * rx, near * ry);
        let w = rx * 0.17 * scale;
        let h = (tall * (f.size as f32 / most).powf(0.4)).max(tall * 0.12) * scale;
        let (dx, dy) = (w * 0.34, w * 0.2);
        let face = Rect::from_min_max(egui::pos2(foot.x - w / 2.0, foot.y - h), egui::pos2(foot.x + w / 2.0, foot.y));
        let lit = if front { 0.16 } else { 0.0 };
        if front {
            // The front file stands in a pool of light.
            for (r, a) in [(1.25, 0.10), (0.95, 0.16), (0.7, 0.22)] {
                let pool: Vec<Pos2> = (0..40).map(|j| j as f32 / 40.0 * TAU).map(|a| foot + egui::vec2(a.sin() * w * r + dx / 2.0, a.cos() * w * r * 0.36 - dy / 2.0)).collect();
                painter.add(egui::Shape::convex_polygon(pool, glass(base, a), Stroke::NONE));
            }
        }
        let side = vec![face.right_top(), face.right_top() + egui::vec2(dx, -dy), face.right_bottom() + egui::vec2(dx, -dy), face.right_bottom()];
        let top = vec![face.left_top(), face.left_top() + egui::vec2(dx, -dy), face.right_top() + egui::vec2(dx, -dy), face.right_top()];
        painter.add(egui::Shape::convex_polygon(side, glass(mix(base, Color32::BLACK, 0.38 - lit), fade), Stroke::NONE));
        painter.rect_filled(face, 2.0, glass(mix(base, Color32::BLACK, 0.12 - lit * 0.5), fade));
        painter.add(egui::Shape::convex_polygon(top.clone(), glass(mix(base, Color32::WHITE, 0.3 + lit), fade), Stroke::NONE));
        // A sheen down the left of the face.
        painter.rect_filled(Rect::from_min_max(face.min, egui::pos2(face.left() + w * 0.16, face.bottom())), 2.0, Color32::from_white_alpha((26.0 * fade) as u8));
        if front {
            let outline = vec![face.left_bottom(), face.left_top(), top[1], top[2], face.right_bottom() + egui::vec2(dx, -dy), face.right_bottom()];
            painter.add(egui::Shape::closed_line(outline, Stroke::new(2.5, Color32::WHITE)));
        }
        let whole = face.expand2(egui::vec2(dx, dy));
        if pointer.is_some_and(|p| whole.contains(p)) {
            hit = Some(k);
        }
        // Above each: its place in the order, and what it is ordered by.
        let ink = glass(if front { Color32::WHITE } else { theme::TEXT }, fade);
        let above = egui::pos2(foot.x + dx / 2.0, face.top() - dy - 6.0);
        let figure = if rank == Rank::Biggest { fmt_size(f.size) } else { when(date(f)).chars().take(10).collect() };
        if front {
            // Its details go under the ring, clear of its neighbours' labels.
            painter.text(above - egui::vec2(0.0, 19.0), Align2::CENTER_BOTTOM, format!("#{}", k + 1), egui::FontId::proportional(13.0), mix(base, Color32::WHITE, 0.35));
            painter.text(above, Align2::CENTER_BOTTOM, short(&name, 26), egui::FontId::proportional(15.5), Color32::WHITE);
        } else if fade > 0.3 {
            painter.text(above - egui::vec2(0.0, 13.0), Align2::CENTER_BOTTOM, format!("#{}", k + 1), egui::FontId::proportional(11.0 * scale.max(0.8)), glass(mix(base, Color32::WHITE, 0.3), fade));
            painter.text(above, Align2::CENTER_BOTTOM, figure, egui::FontId::proportional(11.0 * scale.max(0.8)), ink);
        }
    }

    // Under the ring: which file this is, and where it lives.
    let f = &files[st.at];
    let kind = DISTRICTS[district(false, &ext_of(&name_of(f)))];
    let pill_at = egui::pos2(centre.x, centre.y + ry * 1.3 + 34.0);
    let text = painter.layout_no_wrap(format!("#{} of {} · {} · {} {} · {kind}", st.at + 1, files.len(), fmt_size(f.size), if rank == Rank::Biggest { "changed" } else { "created" }, when(date(f))), egui::FontId::proportional(13.0), theme::TEXT_STRONG);
    let pill = Rect::from_center_size(pill_at, text.size() + egui::vec2(26.0, 12.0));
    painter.rect_filled(pill, 9.0, theme::SELECT);
    painter.rect_stroke(pill, 9.0, Stroke::new(1.0, theme::ACCENT), egui::StrokeKind::Inside);
    painter.galley(pill.center() - text.size() / 2.0, text, theme::TEXT_STRONG);
    let room = (rect.width() / 7.2) as usize;
    let whole = f.path.display().to_string();
    // A long path keeps its end, where the file's own name is.
    let path = if whole.chars().count() > room { format!("…{}", whole.chars().skip(whole.chars().count() - room.saturating_sub(1)).collect::<String>()) } else { whole };
    painter.text(pill_at + egui::vec2(0.0, 24.0), Align2::CENTER_CENTER, path, egui::FontId::monospace(11.5), theme::TEXT_WEAK);

    // Along the bottom: how far through the order the front file is.
    let (lo, hi) = match rank {
        Rank::Biggest => ("◀  Bigger", "Smaller  ▶"),
        Rank::Newest => ("◀  Newer", "Older  ▶"),
        Rank::Oldest => ("◀  Older", "Newer  ▶"),
    };
    let y = rect.bottom() - 16.0;
    let (x0, x1) = (rect.left() + 96.0, rect.right() - 96.0);
    painter.text(egui::pos2(rect.left() + 12.0, y), Align2::LEFT_CENTER, lo, egui::FontId::proportional(11.5), theme::TEXT_WEAK);
    painter.text(egui::pos2(rect.right() - 12.0, y), Align2::RIGHT_CENTER, hi, egui::FontId::proportional(11.5), theme::TEXT_WEAK);
    painter.line_segment([egui::pos2(x0, y), egui::pos2(x1, y)], Stroke::new(3.0, theme::LINE));
    let part = if files.len() > 1 { st.pos.max(0.0) / (files.len() - 1) as f32 } else { 0.0 };
    painter.line_segment([egui::pos2(x0, y), egui::pos2(x0 + (x1 - x0) * part, y)], Stroke::new(3.0, glass(theme::ACCENT, 0.7)));
    painter.circle(egui::pos2(x0 + (x1 - x0) * part, y), 6.0, theme::ACCENT_LIGHT, Stroke::new(1.5, theme::WELL));

    // A click on a file brings it to the front; a click on the track goes there.
    if out.resp.clicked() {
        if let Some(k) = hit {
            st.at = k;
        } else if let Some(p) = pointer.filter(|p| (p.y - y).abs() < 10.0 && p.x >= x0 - 8.0 && p.x <= x1 + 8.0) {
            st.at = (((p.x - x0) / (x1 - x0)).clamp(0.0, 1.0) * (files.len() - 1) as f32).round() as usize;
        }
    }
    if hit.is_some_and(|k| k != st.at) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_steps_and_places_files() {
        assert_eq!(step(0, -1, 5), 0, "it stops at the first");
        assert_eq!(step(4, 1, 5), 4, "and at the last");
        assert_eq!(step(2, 1, 5), 3);
        assert_eq!(step(0, 1, 0), 0);

        // The front file is dead centre and nearest; the next is to its right and a little back.
        let (x, near) = place(0.0).unwrap();
        assert!(x.abs() < 1e-6 && (near - 1.0).abs() < 1e-6);
        let (x1, near1) = place(1.0).unwrap();
        assert!(x1 > 0.3 && near1 < near);
        assert!(place(-1.0).unwrap().0 < 0.0);
        // Far enough round and it is out of sight.
        assert!(place(5.0).is_none() && place(-5.0).is_none());
        // Neighbours never stand in the same spot.
        let spots: Vec<(f32, f32)> = (-4..=4).filter_map(|k| place(k as f32)).collect();
        assert!(spots.iter().enumerate().all(|(i, a)| spots.iter().skip(i + 1).all(|b| (a.0 - b.0).hypot(a.1 - b.1) > 0.4)));
    }
}
