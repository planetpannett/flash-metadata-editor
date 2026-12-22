//! Colours, fonts and egui styles for the light and dark themes.

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Margin, Rounding, Shadow, Stroke, Style,
    TextStyle, Theme, Vec2, Visuals,
};

/// Semantic colours used by the custom-drawn parts of the UI.
#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub chrome: Color32,
    pub surface: Color32,
    pub surface_alt: Color32,
    pub hover: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_faint: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub accent_text: Color32,
    pub on_accent: Color32,
    pub danger: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub input_bg: Color32,
}

pub const LIGHT: Palette = Palette {
    dark: false,
    bg: Color32::from_rgb(0xF4, 0xF5, 0xF9),
    chrome: Color32::from_rgb(0xEA, 0xEC, 0xF3),
    surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    surface_alt: Color32::from_rgb(0xF1, 0xF3, 0xF8),
    hover: Color32::from_rgb(0xE3, 0xE6, 0xEF),
    border: Color32::from_rgb(0xDF, 0xE2, 0xEA),
    border_strong: Color32::from_rgb(0xC6, 0xCB, 0xD7),
    text: Color32::from_rgb(0x1A, 0x1D, 0x27),
    text_dim: Color32::from_rgb(0x5E, 0x65, 0x76),
    text_faint: Color32::from_rgb(0x8F, 0x95, 0xA3),
    accent: Color32::from_rgb(0x3B, 0x5B, 0xDB),
    accent_hover: Color32::from_rgb(0x33, 0x4F, 0xC2),
    accent_soft: Color32::from_rgb(0xE4, 0xE9, 0xFB),
    accent_text: Color32::from_rgb(0x2F, 0x4A, 0xB8),
    on_accent: Color32::WHITE,
    danger: Color32::from_rgb(0xD6, 0x33, 0x3F),
    success: Color32::from_rgb(0x1E, 0x9E, 0x5A),
    warning: Color32::from_rgb(0xC7, 0x7C, 0x02),
    input_bg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
};

pub const DARK: Palette = Palette {
    dark: true,
    bg: Color32::from_rgb(0x14, 0x16, 0x1D),
    chrome: Color32::from_rgb(0x0F, 0x11, 0x16),
    surface: Color32::from_rgb(0x1D, 0x20, 0x29),
    surface_alt: Color32::from_rgb(0x24, 0x28, 0x33),
    hover: Color32::from_rgb(0x2B, 0x30, 0x3D),
    border: Color32::from_rgb(0x2C, 0x30, 0x3C),
    border_strong: Color32::from_rgb(0x3D, 0x43, 0x52),
    text: Color32::from_rgb(0xE8, 0xEA, 0xF1),
    text_dim: Color32::from_rgb(0xA0, 0xA6, 0xB5),
    text_faint: Color32::from_rgb(0x6E, 0x74, 0x84),
    accent: Color32::from_rgb(0x5C, 0x7C, 0xFA),
    accent_hover: Color32::from_rgb(0x74, 0x8F, 0xFC),
    accent_soft: Color32::from_rgb(0x25, 0x2E, 0x52),
    accent_text: Color32::from_rgb(0x91, 0xA7, 0xFF),
    on_accent: Color32::WHITE,
    danger: Color32::from_rgb(0xF0, 0x71, 0x7A),
    success: Color32::from_rgb(0x4C, 0xC3, 0x84),
    warning: Color32::from_rgb(0xF2, 0xB2, 0x4A),
    input_bg: Color32::from_rgb(0x17, 0x1A, 0x22),
};

pub fn palette(ctx: &egui::Context) -> Palette {
    match ctx.theme() {
        Theme::Dark => DARK,
        Theme::Light => LIGHT,
    }
}

/// Title / heading font (semibold if available).
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn font_semibold(size: f32) -> FontId {
    FontId::new(size, semibold())
}

/// Use Windows' Segoe UI (and Consolas for logs) when available, keeping egui's
/// built-in fonts as a fallback for any missing characters.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback_prop = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let fallback_mono = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();

    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let load = |file: &str| std::fs::read(std::path::Path::new(&windir).join("Fonts").join(file)).ok();

    let mut prop = Vec::new();
    let mut semi = Vec::new();
    let mut mono = Vec::new();
    if let Some(b) = load("segoeui.ttf") {
        fonts.font_data.insert("segoe".into(), FontData::from_owned(b));
        prop.push("segoe".to_string());
    }
    if let Some(b) = load("seguisb.ttf") {
        fonts.font_data.insert("segoe-semibold".into(), FontData::from_owned(b));
        semi.push("segoe-semibold".to_string());
    }
    if let Some(b) = load("consola.ttf") {
        fonts.font_data.insert("consolas".into(), FontData::from_owned(b));
        mono.push("consolas".to_string());
    }
    // semibold falls back to regular Segoe, then egui's defaults
    semi.extend(prop.iter().cloned());
    semi.extend(fallback_prop.iter().cloned());
    prop.extend(fallback_prop);
    mono.extend(fallback_mono);

    fonts.families.insert(FontFamily::Proportional, prop);
    fonts.families.insert(FontFamily::Monospace, mono);
    fonts.families.insert(semibold(), semi);
    ctx.set_fonts(fonts);
}

fn visuals(p: &Palette) -> Visuals {
    let mut v = if p.dark { Visuals::dark() } else { Visuals::light() };
    let r = Rounding::same(6.0);

    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_rounding = Rounding::same(10.0);
    v.menu_rounding = Rounding::same(8.0);
    v.window_shadow = Shadow {
        offset: Vec2::new(0.0, 6.0),
        blur: 24.0,
        spread: 0.0,
        color: Color32::from_black_alpha(if p.dark { 110 } else { 40 }),
    };
    v.popup_shadow = Shadow {
        offset: Vec2::new(0.0, 4.0),
        blur: 16.0,
        spread: 0.0,
        color: Color32::from_black_alpha(if p.dark { 100 } else { 36 }),
    };
    v.extreme_bg_color = p.input_bg;
    v.faint_bg_color = p.surface_alt;
    v.code_bg_color = p.surface_alt;
    v.hyperlink_color = p.accent_text;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.danger;
    v.selection.bg_fill = if p.dark { Color32::from_rgb(0x34, 0x42, 0x7A) } else { Color32::from_rgb(0xC9, 0xD4, 0xFA) };
    v.selection.stroke = Stroke::new(1.0_f32, p.accent);
    v.striped = false;
    v.indent_has_left_vline = false;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.weak_bg_fill = p.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.noninteractive.rounding = r;

    w.inactive.bg_fill = p.surface_alt;
    w.inactive.weak_bg_fill = p.surface_alt;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.inactive.rounding = r;
    w.inactive.expansion = 0.0;

    w.hovered.bg_fill = p.hover;
    w.hovered.weak_bg_fill = p.hover;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    w.hovered.fg_stroke = Stroke::new(1.5_f32, p.text);
    w.hovered.rounding = r;
    w.hovered.expansion = 0.0;

    w.active.bg_fill = p.accent_soft;
    w.active.weak_bg_fill = p.accent_soft;
    w.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    w.active.fg_stroke = Stroke::new(1.5_f32, p.text);
    w.active.rounding = r;
    w.active.expansion = 0.0;

    w.open.bg_fill = p.surface_alt;
    w.open.weak_bg_fill = p.surface_alt;
    w.open.bg_stroke = Stroke::new(1.0_f32, p.accent);
    w.open.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.open.rounding = r;
    v
}

fn style(p: &Palette) -> Style {
    let mut s = Style::default();
    s.visuals = visuals(p);
    s.spacing.item_spacing = Vec2::new(8.0, 8.0);
    s.spacing.button_padding = Vec2::new(12.0, 6.0);
    s.spacing.interact_size = Vec2::new(40.0, 30.0);
    s.spacing.window_margin = Margin::same(14.0);
    s.spacing.icon_width = 18.0;
    s.spacing.icon_width_inner = 10.0;
    s.spacing.icon_spacing = 8.0;
    s.spacing.scroll.bar_width = 8.0;
    s.spacing.scroll.floating = true;
    s.text_styles = [
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Heading, FontId::new(22.0, semibold())),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    s.interaction.tooltip_delay = 0.35;
    s
}

pub fn install_styles(ctx: &egui::Context) {
    ctx.set_style_of(Theme::Light, style(&LIGHT));
    ctx.set_style_of(Theme::Dark, style(&DARK));
}
