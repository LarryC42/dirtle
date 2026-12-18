//! The About box: who Dirtle is, what it does well, and the way into Help.

use crate::theme;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Margin, RichText, Sense, Stroke};

/// What the user did in the About box this frame.
pub enum AboutEvent {
    Close,
    /// Open Help at this topic.
    Help(&'static str),
    /// The version details were copied; the text is for the status bar.
    Copied(String),
}

const WIDTH: f32 = 500.0;
const HERO_HEIGHT: f32 = 164.0;
const CORNER: u8 = 14;

/// The version line used in the box and by "Copy details".
pub fn details() -> String {
    format!(
        "Dirtle {} ({} {})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

/// One of the four feature cards.
fn card(ui: &mut egui::Ui, width: f32, title: &str, detail: &str) {
    egui::Frame::new()
        .fill(theme::BG)
        .stroke(Stroke::new(1.0, theme::LINE))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(width - 26.0);
            ui.set_min_height(58.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(RichText::new(title).strong().color(theme::ACCENT_LIGHT));
                ui.label(RichText::new(detail).small().color(theme::TEXT_WEAK));
            });
        });
}

/// Draws the box as a modal over the window. Esc or a click outside closes it.
pub fn show(ctx: &egui::Context, logo: &egui::TextureHandle) -> Option<AboutEvent> {
    let mut event = None;
    let frame = egui::Frame::new()
        .fill(theme::RAISED)
        .corner_radius(CORNER)
        .stroke(Stroke::new(1.0, Color32::from_rgb(44, 60, 84)))
        .shadow(egui::Shadow { offset: [0, 14], blur: 40, spread: 0, color: Color32::from_black_alpha(170) });

    let modal = egui::Modal::new(egui::Id::unique("dirtle about")).frame(frame).show(ctx, |ui| {
        ui.set_width(WIDTH);
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);

        // --- Hero: the icon's navy, the logo in a soft teal glow, the name and the promise.
        let (hero, _) = ui.allocate_exact_size(egui::vec2(WIDTH, HERO_HEIGHT), Sense::hover());
        let p = ui.painter_at(hero);
        p.rect_filled(hero, CornerRadius { nw: CORNER, ne: CORNER, sw: 0, se: 0 }, theme::HERO);
        let logo_at = egui::pos2(hero.left() + 92.0, hero.center().y);
        for (radius, alpha) in [(84.0, 8), (68.0, 12), (54.0, 18)] {
            p.circle_filled(logo_at, radius, Color32::from_rgba_unmultiplied(62, 190, 170, alpha));
        }
        p.image(
            logo.id(),
            egui::Rect::from_center_size(logo_at, egui::vec2(112.0, 112.0)),
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        let x = hero.left() + 178.0;
        p.text(egui::pos2(x, hero.top() + 34.0), Align2::LEFT_TOP, "Dirtle", FontId::proportional(40.0), theme::TEXT_STRONG);
        p.text(
            egui::pos2(x + 2.0, hero.top() + 84.0),
            Align2::LEFT_TOP,
            "Your files, carried with care.",
            FontId::proportional(15.0),
            theme::ACCENT_LIGHT,
        );
        let version = p.layout_no_wrap(
            format!("Version {}", env!("CARGO_PKG_VERSION")),
            FontId::proportional(12.0),
            theme::TEXT,
        );
        let pill = egui::Rect::from_min_size(egui::pos2(x + 2.0, hero.top() + 114.0), version.size() + egui::vec2(20.0, 8.0));
        p.rect_filled(pill, 11.0, Color32::from_rgba_unmultiplied(255, 255, 255, 22));
        p.galley(pill.min + egui::vec2(10.0, 4.0), version, theme::TEXT);
        // A teal rule closes the hero.
        p.rect_filled(
            egui::Rect::from_min_max(egui::pos2(hero.left(), hero.bottom() - 2.0), hero.right_bottom()),
            0.0,
            theme::ACCENT,
        );

        // --- Body
        egui::Frame::new().inner_margin(Margin::symmetric(24, 20)).show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            ui.label(
                RichText::new("A fast, keyboard-first file explorer for Windows.").size(16.0).color(theme::TEXT_STRONG),
            );
            ui.label(
                RichText::new("Folders list at once. Sizes, thumbnails and icons arrive as they are ready, so you never wait.")
                    .color(theme::TEXT_WEAK),
            );
            ui.add_space(6.0);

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

            ui.add_space(8.0);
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
                if ui.button("Copy details").on_hover_text("Copy the version details, for a problem report").clicked() {
                    let text = details();
                    ui.ctx().copy_text(text.clone());
                    event = Some(AboutEvent::Copied(format!("Copied {text}")));
                }
            });

            ui.add_space(6.0);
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
