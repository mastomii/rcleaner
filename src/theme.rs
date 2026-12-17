//! Colours, type and spacing for Rusty Cleaner.
//!
//! The look is called "Phosphor". It borrows from terminals and from the glyph rain the app
//! draws while it works: deep green-black ink for the surfaces, one phosphor green for focus
//! and primary actions, and a cool cyan that partners it in gradients. Nothing is pure black or
//! pure neon, so long sessions stay easy on the eyes. A light "paper" variant keeps the same
//! structure for bright rooms.
//!
//! Type has two voices: JetBrains Mono for titles, numbers and data (so counters never jitter),
//! Inter for everything you read as a sentence.

use egui::{Color32, Context, CornerRadius, FontFamily, FontId, Stroke, TextStyle};

/// Width of the icon rail on the left.
pub const RAIL_WIDTH: f32 = 76.0;
/// Height of the title bar.
pub const TOP_H: f32 = 44.0;
/// Height of the status line at the bottom.
pub const STATUS_H: f32 = 28.0;

/// Corner radius of panels and cards.
pub const R_PANEL: f32 = 8.0;
/// Corner radius of buttons, fields and rows.
pub const R_CONTROL: f32 = 5.0;
/// Corner radius of small marks: checkboxes, badges, keys.
pub const R_SMALL: f32 = 3.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Palette {
    /// Window frame: title bar, rail and status line.
    pub window: Color32,
    /// Page background.
    pub content: Color32,
    /// Panels, cards and dialogs.
    pub elevated: Color32,
    /// Fields and secondary buttons.
    pub control: Color32,
    pub hover: Color32,
    pub active: Color32,
    pub border: Color32,
    pub border_hi: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub faint: Color32,
    /// Phosphor green: focus, the active page, primary actions, the rain.
    pub accent: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    /// Cyan: the second hue of gradients and effects.
    pub accent2: Color32,
    pub selection: Color32,
    pub green: Color32,
    pub amber: Color32,
    pub red: Color32,
    pub blue: Color32,
    pub dark: bool,
}

impl Palette {
    pub fn blend(a: &Palette, b: &Palette, t: f32) -> Palette {
        let m = |x: Color32, y: Color32| crate::motion::mix(x, y, t);
        Palette {
            window: m(a.window, b.window),
            content: m(a.content, b.content),
            elevated: m(a.elevated, b.elevated),
            control: m(a.control, b.control),
            hover: m(a.hover, b.hover),
            active: m(a.active, b.active),
            border: m(a.border, b.border),
            border_hi: m(a.border_hi, b.border_hi),
            text: m(a.text, b.text),
            dim: m(a.dim, b.dim),
            faint: m(a.faint, b.faint),
            accent: m(a.accent, b.accent),
            accent_soft: m(a.accent_soft, b.accent_soft),
            on_accent: m(a.on_accent, b.on_accent),
            accent2: m(a.accent2, b.accent2),
            selection: m(a.selection, b.selection),
            green: m(a.green, b.green),
            amber: m(a.amber, b.amber),
            red: m(a.red, b.red),
            blue: m(a.blue, b.blue),
            dark: if t < 0.5 { a.dark } else { b.dark },
        }
    }

    /// Dark (default): the brand's warm ink, cream text, rust-orange accent.
    pub fn dark() -> Self {
        Palette {
            window: rgb(0x0B0C0D),
            content: rgb(0x101113),
            elevated: rgb(0x1A1C1F),
            control: rgb(0x22252A),
            hover: rgb(0x2A2D33),
            active: rgb(0x343840),
            border: rgb(0x2C2F35),
            border_hi: rgb(0x43474F),
            text: rgb(0xD6D9DE),
            dim: rgb(0x979CA5),
            faint: rgb(0x696E77),
            accent: rgb(0xF07A3A),
            accent_soft: rgb(0x3A2416),
            on_accent: rgb(0x16110E),
            accent2: rgb(0xFFC48A),
            selection: rgb(0x5A3420),
            green: rgb(0x6CC788),
            amber: rgb(0xF2B84B),
            red: rgb(0xF0625A),
            blue: rgb(0x6FB1EE),
            dark: true,
        }
    }

    /// Light: the same structure on the brand's warm paper.
    pub fn light() -> Self {
        Palette {
            window: rgb(0xF4F5F7),
            content: rgb(0xE9EBEE),
            elevated: rgb(0xF6F7F8),
            control: rgb(0xEEF0F2),
            hover: rgb(0xE3E6EA),
            active: rgb(0xD6DAE0),
            border: rgb(0xD5D9DF),
            border_hi: rgb(0xBCC2CB),
            text: rgb(0x33373E),
            dim: rgb(0x666C76),
            faint: rgb(0x8D939D),
            accent: rgb(0xD5632A),
            accent_soft: rgb(0xF6E1D5),
            on_accent: rgb(0xFFFFFF),
            accent2: rgb(0xE88A55),
            selection: rgb(0xF1CDB9),
            green: rgb(0x3A8A55),
            amber: rgb(0xA8700C),
            red: rgb(0xBF4640),
            blue: rgb(0x3A70B5),
            dark: false,
        }
    }

    /// The palette to use on top of a solid block of the accent colour: the hue becomes the
    /// ground and ink or cream (whichever reads) becomes text and accent.
    pub fn block(&self) -> Palette {
        let mut p = *self;
        if self.dark {
            p.content = self.elevated;
        } else {
            p.content = self.elevated;
        }
        p
    }

    /// The same palette with another hue in the accent seat. Every tool has its own.
    pub fn tinted(&self, hue: Color32) -> Palette {
        let mut p = *self;
        let lift = if self.dark { rgb(0xFFFFFF) } else { self.text };
        p.accent = hue;
        p.accent_soft = crate::motion::mix(self.content, hue, if self.dark { 0.17 } else { 0.14 });
        p.selection = crate::motion::mix(self.content, hue, 0.30);
        p.accent2 = crate::motion::mix(hue, lift, 0.38);
        p
    }

    /// Accent → cyan for position `t` along a gradient.
    pub fn glow(&self, t: f32) -> Color32 {
        crate::motion::mix(self.accent, self.accent2, t.clamp(0.0, 1.0))
    }

    /// The brightest point of an effect (the head of a rain stream, a scan line).
    pub fn spark(&self) -> Color32 {
        crate::motion::mix(self.accent, if self.dark { Color32::WHITE } else { self.text }, 0.7)
    }
}

pub fn apply(ctx: &Context, p: &Palette) {
    let mut v = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    v.dark_mode = p.dark;
    v.override_text_color = Some(p.text);
    v.panel_fill = p.content;
    v.window_fill = p.elevated;
    v.window_stroke = Stroke::new(1.0, p.border_hi);
    v.extreme_bg_color = p.control;
    v.text_edit_bg_color = Some(p.control);
    v.faint_bg_color = p.hover;
    v.code.bg_color = p.hover;
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.amber;
    v.error_fg_color = p.red;
    v.selection.bg_fill = p.selection;
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.window_corner_radius = CornerRadius::same(R_PANEL as u8);
    v.menu_corner_radius = CornerRadius::same(6);
    v.window_shadow = egui::epaint::Shadow { offset: [0, 12], blur: 36, spread: 0, color: shadow(p, 1.0) };
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: shadow(p, 0.9) };
    v.text_cursor.stroke = Stroke::new(2.0, p.accent);

    let r = CornerRadius::same(R_CONTROL as u8);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.elevated;
    w.noninteractive.weak_bg_fill = p.elevated;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.dim);
    w.noninteractive.corner_radius = r;
    w.inactive.bg_fill = p.control;
    w.inactive.weak_bg_fill = p.control;
    w.inactive.bg_stroke = Stroke::new(1.0, p.border_hi);
    w.inactive.fg_stroke = Stroke::new(1.0, p.text);
    w.inactive.corner_radius = r;
    w.inactive.expansion = 0.0;
    w.hovered.bg_fill = p.hover;
    w.hovered.weak_bg_fill = p.hover;
    w.hovered.bg_stroke = Stroke::new(1.0, crate::motion::mix(p.border_hi, p.accent, 0.5));
    w.hovered.fg_stroke = Stroke::new(1.0, p.text);
    w.hovered.corner_radius = r;
    w.hovered.expansion = 0.0;
    w.active.bg_fill = p.active;
    w.active.weak_bg_fill = p.active;
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
    w.active.fg_stroke = Stroke::new(1.0, p.text);
    w.active.corner_radius = r;
    w.active.expansion = 0.0;
    w.open.bg_fill = p.active;
    w.open.weak_bg_fill = p.active;
    w.open.bg_stroke = Stroke::new(1.0, p.accent);
    w.open.fg_stroke = Stroke::new(1.0, p.text);
    w.open.corner_radius = r;

    let mut style = egui::Style::default();
    style.visuals = v;
    style.text_styles = [
        (TextStyle::Small, FontId::proportional(11.5)),
        (TextStyle::Body, FontId::proportional(13.5)),
        (TextStyle::Button, FontId::proportional(13.0)),
        (TextStyle::Heading, display(20.0)),
        (TextStyle::Monospace, FontId::monospace(12.0)),
    ]
    .into();
    let s = &mut style.spacing;
    s.item_spacing = egui::vec2(8.0, 7.0);
    s.button_padding = egui::vec2(12.0, 6.0);
    s.window_margin = egui::Margin::same(14);
    s.menu_margin = egui::Margin::same(6);
    s.interact_size.y = 30.0;
    s.combo_width = 140.0;
    s.icon_width = 15.0;
    s.icon_width_inner = 8.0;
    s.icon_spacing = 7.0;
    s.scroll.bar_width = 6.0;
    s.scroll.floating = true;
    style.interaction.selectable_labels = false;
    style.animation_time = 0.14;
    ctx.set_theme(if p.dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
    ctx.all_styles_mut(|st| *st = style.clone());
}

/// Shadow colour for the few things that float (dialogs, menus, toasts). Panels sit flat.
pub fn shadow(p: &Palette, strength: f32) -> Color32 {
    if p.dark {
        Color32::from_black_alpha((150.0 * strength).min(255.0) as u8)
    } else {
        Color32::from_rgba_unmultiplied(0x14, 0x21, 0x1C, (30.0 * strength).min(255.0) as u8)
    }
}

pub const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Inter SemiBold: names of things inside lists and buttons.
pub fn semibold(size: f32) -> FontId {
    // small text stays regular weight: bold at body size on a dark ground glares
    if size < 15.0 {
        return FontId::proportional(size);
    }
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// Fixed-width glyphs, for the rain only.
pub fn code(size: f32) -> FontId {
    FontId::monospace(size)
}

/// JetBrains Mono Regular: paths, labels, data.
pub fn mono(size: f32) -> FontId {
    FontId::proportional(size)
}

/// JetBrains Mono SemiBold: titles and big numbers.
pub fn display(size: f32) -> FontId {
    if size < 16.0 {
        return FontId::proportional(size);
    }
    FontId::new(size, FontFamily::Name("display".into()))
}

fn fonts_dir() -> std::path::PathBuf {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    std::path::Path::new(&windir).join("Fonts")
}

/// Inter and JetBrains Mono ship inside the app; Segoe is a fallback for symbols.
pub fn install_fonts(ctx: &Context) {
    use egui::FontData;
    use std::sync::Arc;
    let mut fonts = egui::FontDefinitions::default();
    let put = |fonts: &mut egui::FontDefinitions, name: &str, data: FontData| {
        fonts.font_data.insert(name.to_string(), Arc::new(data));
    };
    put(&mut fonts, "inter", FontData::from_static(include_bytes!("../assets/fonts/Inter-Regular.ttf")));
    put(&mut fonts, "inter-semi", FontData::from_static(include_bytes!("../assets/fonts/Inter-SemiBold.ttf")));
    put(&mut fonts, "jbmono", FontData::from_static(include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf")));
    put(&mut fonts, "jbmono-semi", FontData::from_static(include_bytes!("../assets/fonts/JetBrainsMono-SemiBold.ttf")));
    let dir = fonts_dir();
    let load = |name: &str| std::fs::read(dir.join(name)).ok();
    let mut fallback: Vec<String> = Vec::new();
    if let Some(b) = load("segoeui.ttf") {
        put(&mut fonts, "segoe", FontData::from_owned(b));
        fallback.push("segoe".into());
    }
    if let Some(b) = load("seguisym.ttf") {
        put(&mut fonts, "symbols", FontData::from_owned(b));
        fallback.push("symbols".into());
    }
    let defaults = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mono_defaults = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    let chain = |first: &str, rest: &[String]| {
        let mut v = vec![first.to_string()];
        v.extend(fallback.iter().cloned());
        v.extend(rest.iter().cloned());
        v
    };
    // Segoe UI (the system's own reading face) leads; Inter stands in where it is missing
    let mut semi = chain("inter-semi", &defaults);
    if let Some(b) = load("seguisb.ttf") {
        put(&mut fonts, "segoe-semi", FontData::from_owned(b));
        semi.insert(0, "segoe-semi".into());
    }
    let mut body = chain("inter", &defaults);
    if fallback.iter().any(|f| f == "segoe") {
        body.insert(0, "segoe".into());
    }
    fonts.families.insert(FontFamily::Proportional, body);
    fonts.families.insert(FontFamily::Name("semibold".into()), semi.clone());
    fonts.families.insert(FontFamily::Monospace, chain("jbmono", &mono_defaults));
    fonts.families.insert(FontFamily::Name("display".into()), semi);
    // egui's default hinting squeezes letters at 100% scale; light hinting keeps shapes intact.
    for fd in fonts.font_data.values_mut() {
        let mut d = (**fd).clone();
        d.tweak.hinting_target = egui::epaint::text::HintingTarget::Smooth(egui::epaint::text::SmoothHinting { light: true, symmetric_rendering: false, preserve_linear_metrics: false });
        *fd = Arc::new(d);
    }
    ctx.set_fonts(fonts);
}

/// The logo: a sweep of dots around a rust core, on a 100 x 100 field.
/// (x, y, radius, part) where part 0 is the orange tail, 1 the sweep and 2 the core.
pub const MARK: [(f32, f32, f32, u8); 9] = [
    (75.46, 24.54, 3.6, 0),
    (54.03, 14.23, 5.6, 0),
    (30.85, 19.52, 7.4, 1),
    (16.02, 38.11, 8.6, 1),
    (16.02, 61.89, 9.0, 1),
    (30.85, 80.48, 9.0, 1),
    (54.03, 85.77, 9.0, 1),
    (75.46, 75.46, 9.0, 1),
    (50.0, 50.0, 12.0, 2),
];
pub const MARK_TAIL: Color32 = Color32::from_rgb(0xF0, 0x7A, 0x3A);
pub const MARK_CORE: Color32 = Color32::from_rgb(0xD2, 0x4E, 0x18);
pub const MARK_SWEEP: Color32 = Color32::from_rgb(0xF3, 0xEC, 0xE4);
pub const MARK_INK: Color32 = Color32::from_rgb(0x16, 0x11, 0x0E);

/// Ink or cream, whichever reads on a solid block of `c`.
pub fn on(c: Color32) -> Color32 {
    let lum = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    if lum > 138.0 { MARK_INK } else { MARK_SWEEP }
}

/// The brand's solid block colours, for tiles that only need to be told apart.
pub const BLOCKS: [Color32; 7] = [
    Color32::from_rgb(0xD2, 0x4E, 0x18),
    Color32::from_rgb(0xF0, 0x7A, 0x3A),
    Color32::from_rgb(0xFF, 0xC4, 0x8A),
    Color32::from_rgb(0xE0, 0xA2, 0x2B),
    Color32::from_rgb(0x5B, 0x86, 0xB8),
    Color32::from_rgb(0x93, 0xA5, 0x48),
    Color32::from_rgb(0xB0, 0x57, 0x7F),
];
pub fn pick(i: u32) -> Color32 {
    BLOCKS[i as usize % BLOCKS.len()]
}
