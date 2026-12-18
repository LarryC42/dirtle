//! Dirtle's look: a deep navy with a turtle-teal accent, taken from the app icon.
//! The base visuals and the focus-ring rule come from kit-shell; this sets the palette,
//! rounding, spacing and type sizes on top.

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle};

/// The window behind everything.
pub const BG: Color32 = Color32::from_rgb(16, 23, 34);
/// The title bar and status bar, a shade deeper than the content.
pub const CHROME: Color32 = Color32::from_rgb(11, 17, 26);
/// Raised surfaces: dialogs, the About box, the Help window.
pub const RAISED: Color32 = Color32::from_rgb(22, 31, 45);
/// Wells: text boxes and bar tracks.
pub const WELL: Color32 = Color32::from_rgb(9, 14, 22);
/// The alternate row colour in the list.
pub const STRIPE: Color32 = Color32::from_rgb(20, 28, 41);
/// Hairlines between panels.
pub const LINE: Color32 = Color32::from_rgb(34, 46, 64);

pub const TEXT: Color32 = Color32::from_rgb(220, 228, 238);
pub const TEXT_STRONG: Color32 = Color32::from_rgb(244, 248, 252);
pub const TEXT_WEAK: Color32 = Color32::from_rgb(134, 150, 170);

/// The turtle's teal: the accent for selection, links and the brand.
pub const ACCENT: Color32 = Color32::from_rgb(62, 190, 170);
/// A lighter teal for text on dark and for the focus ring.
pub const ACCENT_LIGHT: Color32 = Color32::from_rgb(132, 226, 208);
/// The fill behind selected rows and active buttons.
pub const SELECT: Color32 = Color32::from_rgb(24, 82, 88);
/// The folders' amber, for highlights.
pub const AMBER: Color32 = Color32::from_rgb(244, 176, 66);
/// The hero band of the About box: the icon's own navy.
pub const HERO: Color32 = Color32::from_rgb(18, 34, 60);

/// Applies the theme. Call once at start-up.
pub fn apply(ctx: &egui::Context) {
    let mut v = kit_shell::theme::visuals_for(true, false);
    v.panel_fill = BG;
    v.window_fill = RAISED;
    v.extreme_bg_color = WELL;
    v.faint_bg_color = STRIPE;
    v.hyperlink_color = ACCENT_LIGHT;
    v.warn_fg_color = AMBER;

    let radius = CornerRadius::same(6);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = BG;
    w.noninteractive.weak_bg_fill = BG;
    w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    w.noninteractive.corner_radius = radius;

    w.inactive.bg_fill = Color32::from_rgb(30, 42, 60);
    w.inactive.weak_bg_fill = Color32::from_rgb(26, 37, 53);
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    w.inactive.corner_radius = radius;

    w.hovered.bg_fill = Color32::from_rgb(40, 56, 78);
    w.hovered.weak_bg_fill = Color32::from_rgb(34, 48, 68);
    w.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(52, 120, 116));
    w.hovered.fg_stroke = Stroke::new(1.5, TEXT_STRONG);
    w.hovered.corner_radius = radius;

    w.active.bg_fill = Color32::from_rgb(46, 66, 92);
    w.active.weak_bg_fill = Color32::from_rgb(40, 58, 82);
    w.active.bg_stroke = Stroke::new(1.0, ACCENT);
    w.active.fg_stroke = Stroke::new(1.5, TEXT_STRONG);
    w.active.corner_radius = radius;

    w.open.bg_fill = Color32::from_rgb(30, 42, 60);
    w.open.weak_bg_fill = Color32::from_rgb(30, 42, 60);
    w.open.bg_stroke = Stroke::new(1.0, LINE);
    w.open.fg_stroke = Stroke::new(1.0, TEXT_STRONG);
    w.open.corner_radius = radius;

    v.selection.bg_fill = SELECT;
    // The keyboard focus ring. Light teal on the navy background is well above the 3:1 contrast
    // that a focus indicator needs.
    v.selection.stroke = Stroke::new(1.5, ACCENT_LIGHT);

    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_stroke = Stroke::new(1.0, Color32::from_rgb(44, 60, 84));
    v.window_shadow = egui::Shadow { offset: [0, 10], blur: 32, spread: 0, color: Color32::from_black_alpha(140) };
    v.popup_shadow = egui::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(120) };
    // Dirtle is designed dark; it does not follow the system's light theme.
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, v);

    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.spacing.window_margin = egui::Margin::same(14);
        s.spacing.menu_margin = egui::Margin::same(8);
        s.spacing.interact_size.y = 26.0;
        s.spacing.scroll.bar_width = 10.0;
        s.text_styles = [
            (TextStyle::Small, FontId::new(11.5, FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Heading, FontId::new(21.0, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
        ]
        .into();
    });
}

/// The frame for the bars at the top and bottom of the window.
pub fn chrome_frame() -> egui::Frame {
    egui::Frame::new().fill(CHROME).inner_margin(egui::Margin::symmetric(8, 5))
}
