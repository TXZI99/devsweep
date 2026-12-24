use devsweep_core::rules::Ecosystem;
use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Visuals};

pub const BG_CANVAS: Color32 = Color32::from_rgb(14, 16, 20);
pub const BG_PANEL: Color32 = Color32::from_rgb(20, 23, 30);
pub const BG_SURFACE: Color32 = Color32::from_rgb(27, 31, 41);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(39, 45, 58);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(230, 234, 242);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(138, 148, 168);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(94, 103, 122);

pub const ACCENT: Color32 = Color32::from_rgb(76, 141, 246);
pub const SUCCESS: Color32 = Color32::from_rgb(63, 185, 80);
pub const WARNING: Color32 = Color32::from_rgb(218, 165, 32);
pub const DANGER: Color32 = Color32::from_rgb(229, 83, 75);

pub fn apply_theme(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG_PANEL;
    visuals.window_fill = BG_SURFACE;
    visuals.extreme_bg_color = BG_CANVAS;
    visuals.faint_bg_color = Color32::from_rgb(18, 21, 27);
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.window_corner_radius = CornerRadius::same(6);

    visuals.widgets.noninteractive.bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.weak_bg_fill = BG_SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(4);

    visuals.widgets.inactive.bg_fill = BG_SURFACE;
    visuals.widgets.inactive.weak_bg_fill = BG_SURFACE;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(4);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(38, 44, 58);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(38, 44, 58);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(4);

    visuals.widgets.active.bg_fill = Color32::from_rgb(45, 58, 82);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(4);

    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(76, 141, 246, 70);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.window_margin = egui::Margin::same(14);
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(13.0, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(12.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(12.5, FontFamily::Monospace),
    );
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(15.5, FontFamily::Proportional),
    );
    ctx.set_style(style);
}

pub fn ecosystem_color(eco: Ecosystem) -> Color32 {
    match eco {
        Ecosystem::Rust => Color32::from_rgb(235, 118, 72),
        Ecosystem::Node => Color32::from_rgb(98, 196, 108),
        Ecosystem::Python => Color32::from_rgb(232, 198, 78),
        Ecosystem::Java => Color32::from_rgb(224, 96, 106),
        Ecosystem::DotNet => Color32::from_rgb(168, 124, 240),
        Ecosystem::Cpp => Color32::from_rgb(92, 156, 238),
        Ecosystem::Flutter => Color32::from_rgb(78, 198, 224),
        Ecosystem::Zig => Color32::from_rgb(242, 174, 72),
        Ecosystem::Elixir => Color32::from_rgb(196, 118, 218),
        Ecosystem::Swift => Color32::from_rgb(240, 108, 84),
        Ecosystem::Terraform => Color32::from_rgb(138, 118, 236),
        Ecosystem::Go => Color32::from_rgb(82, 204, 222),
    }
}

pub fn size_color(bytes: u64) -> Color32 {
    if bytes >= 1024 * 1024 * 1024 {
        DANGER
    } else if bytes >= 200 * 1024 * 1024 {
        WARNING
    } else {
        TEXT_PRIMARY
    }
}
