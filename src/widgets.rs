//! Reusable pieces of the interface: window chrome, buttons, fields, switches, checkboxes,
//! badges, panels, modals and toasts. Every colour comes from the `Palette`.
//!
//! Shapes are crisp: small radii, hairline borders, no drop shadows on anything that sits on
//! the page. Only primary buttons glow, and only things that float cast a shadow.

use egui::{pos2, vec2, Align2, Color32, FontId, Id, Pos2, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui};

use crate::icons::{self, Icon};
use crate::motion;
use crate::theme::{self, Palette, R_CONTROL, R_PANEL, R_SMALL};

pub const CONTROL_H: f32 = 32.0;
pub const WINDOW_ROUNDING: f32 = 10.0;
pub const BADGE_H: f32 = 20.0;

// --- window chrome ---------------------------------------------------------------------

pub fn is_maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false))
}

pub fn window_rounding(ctx: &egui::Context) -> f32 {
    if is_maximized(ctx) {
        0.0
    } else {
        WINDOW_ROUNDING
    }
}

/// Empty title-bar space: drag to move the window, double-click to maximize.
pub fn title_drag(ui: &mut Ui, rect: Rect, id: &str) {
    let r = ui.interact(rect, ui.id().with(id), Sense::click_and_drag());
    if r.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    if r.double_clicked() {
        let max = is_maximized(ui.ctx());
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
    }
}

/// Minimize, maximize/restore and close. Lay out right to left.
pub fn window_buttons(ui: &mut Ui, pal: &Palette) {
    let ctx = ui.ctx().clone();
    let max = is_maximized(&ctx);
    ui.spacing_mut().item_spacing.x = 2.0;
    let button = |ui: &mut Ui, danger: bool| {
        let (rect, r) = ui.allocate_exact_size(vec2(40.0, 28.0), Sense::click());
        let t = motion::hover(ui, &r);
        ui.painter().rect_filled(rect, R_CONTROL, (if danger { pal.red } else { pal.hover }).gamma_multiply(t));
        (rect, r, t)
    };
    let (rect, r, t) = button(ui, true);
    let c = rect.center();
    let st = Stroke::new(1.2, motion::mix(pal.dim, if pal.dark { pal.window } else { Color32::WHITE }, t));
    ui.painter().line_segment([c + vec2(-4.5, -4.5), c + vec2(4.5, 4.5)], st);
    ui.painter().line_segment([c + vec2(-4.5, 4.5), c + vec2(4.5, -4.5)], st);
    if r.on_hover_text("Close").clicked() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
    let (rect, r, t) = button(ui, false);
    let c = rect.center();
    let st = Stroke::new(1.2, motion::mix(pal.dim, pal.text, t));
    if max {
        ui.painter().rect_stroke(Rect::from_center_size(c + vec2(-1.5, 1.5), vec2(8.0, 8.0)), 1.0, st, StrokeKind::Middle);
        ui.painter().line_segment([c + vec2(-1.5, -4.5), c + vec2(4.5, -4.5)], st);
        ui.painter().line_segment([c + vec2(4.5, -4.5), c + vec2(4.5, 1.5)], st);
    } else {
        ui.painter().rect_stroke(Rect::from_center_size(c, vec2(9.0, 9.0)), 1.0, st, StrokeKind::Middle);
    }
    if r.on_hover_text(if max { "Restore" } else { "Maximize" }).clicked() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
    }
    let (rect, r, t) = button(ui, false);
    let c = rect.center();
    let st = Stroke::new(1.2, motion::mix(pal.dim, pal.text, t));
    ui.painter().line_segment([c + vec2(-4.5, 0.0), c + vec2(4.5, 0.0)], st);
    if r.on_hover_text("Minimize").clicked() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
    }
}

/// Without a system frame the window needs its own resize edges.
pub fn resize_edges(ctx: &egui::Context) {
    use egui::viewport::ResizeDirection as D;
    use egui::CursorIcon as C;
    if is_maximized(ctx) {
        return;
    }
    let r = ctx.content_rect();
    let (e, k) = (5.0, 12.0);
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
    let edges = [
        (rect(r.left() + k, r.top(), r.right() - k, r.top() + e), D::North, C::ResizeNorth),
        (rect(r.left() + k, r.bottom() - e, r.right() - k, r.bottom()), D::South, C::ResizeSouth),
        (rect(r.left(), r.top() + k, r.left() + e, r.bottom() - k), D::West, C::ResizeWest),
        (rect(r.right() - e, r.top() + k, r.right(), r.bottom() - k), D::East, C::ResizeEast),
        (rect(r.left(), r.top(), r.left() + k, r.top() + k), D::NorthWest, C::ResizeNorthWest),
        (rect(r.right() - k, r.top(), r.right(), r.top() + k), D::NorthEast, C::ResizeNorthEast),
        (rect(r.left(), r.bottom() - k, r.left() + k, r.bottom()), D::SouthWest, C::ResizeSouthWest),
        (rect(r.right() - k, r.bottom() - k, r.right(), r.bottom()), D::SouthEast, C::ResizeSouthEast),
    ];
    egui::Area::new(Id::new("resize-edges")).order(egui::Order::Foreground).fixed_pos(r.min).show(ctx, |ui| {
        for (i, (rect, dir, cursor)) in edges.into_iter().enumerate() {
            let resp = ui.interact(rect, Id::new(("edge", i)), Sense::drag()).on_hover_cursor(cursor);
            if resp.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
            }
        }
    });
}

/// Hand cursor over anything clickable that did not choose its own cursor.
pub fn pointer_hand(ctx: &egui::Context) {
    if ctx.output(|o| o.cursor_icon) != egui::CursorIcon::Default {
        return;
    }
    let screen = ctx.content_rect().area();
    let hovered: Vec<Id> = ctx.interaction_snapshot(|i| i.hovered.iter().copied().collect());
    let hand = hovered.into_iter().filter_map(|id| ctx.read_response(id)).any(|r| r.sense.senses_click() && !r.sense.senses_drag() && r.enabled() && r.rect.area() < screen * 0.25);
    if hand {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

// --- buttons ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

pub fn button(ui: &mut Ui, pal: &Palette, kind: Kind, icon: Option<Icon>, label: &str) -> Response {
    button_sized(ui, pal, kind, icon, label, CONTROL_H)
}

/// A text button with an optional leading icon. Primary buttons are solid phosphor with a
/// glow that grows under the pointer; the others are outlines that pick up the accent on hover.
pub fn button_sized(ui: &mut Ui, pal: &Palette, kind: Kind, icon: Option<Icon>, label: &str, h: f32) -> Response {
    let font = if kind == Kind::Primary { theme::semibold(13.0) } else { FontId::proportional(13.0) };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, Color32::PLACEHOLDER);
    let icon_w = if icon.is_some() { if label.is_empty() { 16.0 } else { 23.0 } } else { 0.0 };
    let pad = if label.is_empty() { (h - 16.0) / 2.0 } else { (h * 0.42).clamp(13.0, 18.0) };
    let w = (galley.size().x + icon_w + pad * 2.0).max(h);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let enabled = ui.is_enabled();
    let hot = if enabled { motion::hover(ui, &resp) } else { 0.0 };
    let down = motion::toggle(ui.ctx(), resp.id.with("down"), resp.is_pointer_button_down_on(), 0.08);
    let (fill, hot_fill, stroke, fg) = match kind {
        Kind::Primary => (pal.accent, motion::mix(pal.accent, if pal.dark { Color32::WHITE } else { Color32::BLACK }, 0.12), Stroke::NONE, pal.on_accent),
        Kind::Secondary => (pal.control, pal.hover, Stroke::new(1.0, motion::mix(pal.border_hi, pal.accent, 0.55 * hot)), pal.text),
        Kind::Ghost => (Color32::TRANSPARENT, pal.hover, Stroke::NONE, motion::mix(pal.dim, pal.text, hot)),
        Kind::Danger => (pal.red.gamma_multiply(0.10), pal.red.gamma_multiply(0.2), Stroke::new(1.0, pal.red.gamma_multiply(0.4 + 0.3 * hot)), pal.red),
    };
    let col = motion::mix(fill, hot_fill, hot);
    let p = ui.painter();
    let face = rect.translate(vec2(0.0, down));
    if kind == Kind::Primary && enabled {
        p.add(egui::epaint::Shadow { offset: [0, 0], blur: (10.0 + 10.0 * hot) as u8, spread: 0, color: pal.accent.gamma_multiply(if pal.dark { 0.20 + 0.18 * hot } else { 0.16 + 0.12 * hot }) }.as_shape(face, R_CONTROL));
    }
    let (col, stroke) = if enabled { (col, stroke) } else { (motion::mix(col, pal.control, 0.75), if kind == Kind::Primary { Stroke::new(1.0, pal.border) } else { stroke }) };
    p.rect(face, R_CONTROL, col, stroke, StrokeKind::Inside);
    let fg = if enabled { fg } else { pal.faint };
    let mut x = face.left() + pad;
    if let Some(ic) = icon {
        let ir = Rect::from_center_size(pos2(x + 8.0, face.center().y), vec2(16.0, 16.0));
        icons::paint(p, ir, ic, fg);
        x += icon_w;
    }
    if !label.is_empty() {
        p.galley(pos2(x, face.center().y - galley.size().y / 2.0), galley, fg);
    }
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

pub fn primary(ui: &mut Ui, pal: &Palette, icon: Option<Icon>, label: &str) -> Response {
    button(ui, pal, Kind::Primary, icon, label)
}

pub fn secondary(ui: &mut Ui, pal: &Palette, icon: Option<Icon>, label: &str) -> Response {
    button(ui, pal, Kind::Secondary, icon, label)
}

pub fn ghost(ui: &mut Ui, pal: &Palette, icon: Option<Icon>, label: &str) -> Response {
    button(ui, pal, Kind::Ghost, icon, label)
}

pub fn danger(ui: &mut Ui, pal: &Palette, icon: Option<Icon>, label: &str) -> Response {
    button(ui, pal, Kind::Danger, icon, label)
}

/// A square outlined button with one icon.
pub fn icon_button(ui: &mut Ui, pal: &Palette, icon: Icon, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(CONTROL_H, CONTROL_H), Sense::click());
    let enabled = ui.is_enabled();
    let t = if enabled { motion::hover(ui, &resp) } else { 0.0 };
    ui.painter().rect(rect, R_CONTROL, motion::mix(pal.control, pal.hover, t), Stroke::new(1.0, motion::mix(pal.border_hi, pal.accent, 0.55 * t)), StrokeKind::Inside);
    let col = if enabled { motion::mix(pal.dim, pal.text, t) } else { pal.faint };
    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), icon, col);
    let r = if tip.is_empty() { resp } else { resp.on_hover_text(tip) };
    if enabled {
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        r
    }
}

/// A borderless icon button (toolbars, rows).
pub fn small_icon(ui: &mut Ui, pal: &Palette, icon: Icon, tip: &str) -> Response {
    small_icon_sized(ui, pal, icon, tip, 28.0)
}

pub fn small_icon_sized(ui: &mut Ui, pal: &Palette, icon: Icon, tip: &str, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let enabled = ui.is_enabled();
    let t = if enabled { motion::hover(ui, &resp) } else { 0.0 };
    ui.painter().rect_filled(rect, R_CONTROL, pal.hover.gamma_multiply(t));
    let col = if enabled { motion::mix(pal.dim, pal.accent, t) } else { pal.faint.gamma_multiply(0.6) };
    let is = (size * 0.55).round();
    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(is, is)), icon, col);
    let r = if tip.is_empty() { resp } else { resp.on_hover_text(tip) };
    if enabled {
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        r
    }
}

/// Text-only action in the accent colour.
pub fn link(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    let r = ui.add(egui::Label::new(RichText::new(label).color(pal.accent).size(13.0)).sense(Sense::click()));
    if r.hovered() {
        let rect = r.rect;
        ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, pal.accent.gamma_multiply(0.6)));
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

// --- fields ----------------------------------------------------------------------------

pub fn field<'t>(text: &'t mut String) -> egui::TextEdit<'t> {
    egui::TextEdit::singleline(text).margin(egui::Margin::symmetric(10, 7))
}

pub fn text_field(ui: &mut Ui, text: &mut String, hint: &str) -> Response {
    ui.add(field(text).hint_text(hint).desired_width(ui.available_width()))
}

/// A search box: magnifier inside the field on the left, a clear cross when filled.
pub fn search_field(ui: &mut Ui, pal: &Palette, text: &mut String, hint: &str, width: f32, id: &str) -> Response {
    let r = ui.add(
        egui::TextEdit::singleline(text)
            .id(Id::new(("search", id)))
            .hint_text(hint)
            .margin(egui::Margin { left: 32, right: 28, top: 7, bottom: 7 })
            .desired_width(width),
    );
    let ir = Rect::from_center_size(pos2(r.rect.left() + 17.0, r.rect.center().y), vec2(14.0, 14.0));
    icons::paint(ui.painter(), ir, Icon::Search, if r.has_focus() { pal.accent } else { pal.faint });
    if !text.is_empty() {
        let cr = Rect::from_center_size(pos2(r.rect.right() - 15.0, r.rect.center().y), vec2(18.0, 18.0));
        let c = ui.interact(cr, Id::new(("search-clear", id)), Sense::click());
        ui.painter().rect_filled(cr, R_SMALL, pal.hover.gamma_multiply(motion::hover(ui, &c)));
        icons::paint(ui.painter(), cr.shrink(4.0), Icon::Close, pal.dim);
        if c.clicked() {
            text.clear();
        }
    }
    r
}

pub fn form_label(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.add_space(2.0);
    ui.label(RichText::new(text).size(12.0).color(pal.dim));
    ui.add_space(-2.0);
}

pub fn hint(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(pal.faint));
}

/// A styled drop-down: `options` are (value, label) pairs. Returns true when changed.
pub fn select<T: PartialEq + Clone>(ui: &mut Ui, id: &str, value: &mut T, options: &[(T, String)], width: f32) -> bool {
    let current = options.iter().find(|(v, _)| v == value).map(|(_, l)| l.clone()).unwrap_or_default();
    let mut changed = false;
    egui::ComboBox::from_id_salt(id).selected_text(current).width(width).height(320.0).show_ui(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for (v, label) in options {
            if ui.selectable_label(v == value, label.as_str()).clicked() && v != value {
                *value = v.clone();
                changed = true;
            }
        }
    });
    changed
}

// --- toggles ---------------------------------------------------------------------------

/// A switch: a squared track with a block that slides across and lights up. `on` flips when
/// clicked.
pub fn switch(ui: &mut Ui, pal: &Palette, on: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = motion::toggle(ui.ctx(), resp.id, *on, motion::MEDIUM);
    let hot = motion::hover(ui, &resp);
    let p = ui.painter();
    let track = motion::mix(pal.control, pal.accent_soft, t);
    let edge = motion::mix(motion::mix(pal.border_hi, pal.dim, 0.5 * hot), pal.accent, t);
    p.rect(rect, R_CONTROL, track, Stroke::new(1.0, edge), StrokeKind::Inside);
    let x = egui::lerp((rect.left() + 10.0)..=(rect.right() - 10.0), t);
    let knob = Rect::from_center_size(pos2(x, rect.center().y), vec2(14.0, 12.0));
    if t > 0.05 {
        p.add(egui::epaint::Shadow { offset: [0, 0], blur: 8, spread: 0, color: pal.accent.gamma_multiply(0.35 * t) }.as_shape(knob, R_SMALL));
    }
    p.rect_filled(knob, R_SMALL, motion::mix(pal.dim, pal.accent, t));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Title and description on the left, a switch on the right.
pub fn switch_row(ui: &mut Ui, pal: &Palette, title: &str, desc: &str, on: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(title).size(13.5).color(pal.text));
            if !desc.is_empty() {
                ui.label(RichText::new(desc).size(12.0).color(pal.faint));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if switch(ui, pal, on).clicked() {
                changed = true;
            }
        });
    });
    changed
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tri {
    Off,
    Some,
    On,
}

/// Paint a checkbox box with an animated tick. `t` is the eased on-amount, `mixed` draws a dash.
pub fn paint_check(p: &egui::Painter, pal: &Palette, rect: Rect, t: f32, mixed: bool, hot: f32, enabled: bool) {
    let accent = if enabled { pal.accent } else { pal.faint };
    let border = motion::mix(pal.border_hi, accent, hot * 0.7);
    p.rect(rect, R_SMALL, motion::mix(pal.control, accent, t), Stroke::new(1.2, motion::mix(border, accent, t)), StrokeKind::Inside);
    if t > 0.01 {
        let c = rect.center();
        let s = rect.width() / 18.0;
        if mixed {
            p.line_segment([c + vec2(-4.5 * s, 0.0), c + vec2(4.5 * s, 0.0)], Stroke::new(2.0, pal.on_accent.gamma_multiply(t)));
        } else {
            // draw the tick progressively: short leg then long leg
            let a = c + vec2(-4.8 * s, 0.2 * s);
            let b = c + vec2(-1.6 * s, 3.4 * s);
            let d = c + vec2(5.0 * s, -3.8 * s);
            let st = Stroke::new(2.0, pal.on_accent);
            let k1 = (t / 0.4).min(1.0);
            p.line_segment([a, a + (b - a) * k1], st);
            if t > 0.4 {
                let k2 = ((t - 0.4) / 0.6).min(1.0);
                p.line_segment([b, b + (d - b) * k2], st);
            }
        }
    }
}

/// An animated checkbox with a label. Returns the response of the whole row.
pub fn checkbox(ui: &mut Ui, pal: &Palette, on: &mut bool, label: &str) -> Response {
    let g = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(13.0), pal.text);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(18.0 + if label.is_empty() { 0.0 } else { 9.0 + g.size().x }, 22.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = motion::toggle(ui.ctx(), resp.id.with("chk"), *on, 0.18);
    let hot = motion::hover(ui, &resp);
    let bx = Rect::from_min_size(pos2(rect.left(), rect.center().y - 9.0), vec2(18.0, 18.0));
    paint_check(ui.painter(), pal, bx, t, false, hot, ui.is_enabled());
    if !label.is_empty() {
        ui.painter().galley(pos2(bx.right() + 9.0, rect.center().y - g.size().y / 2.0), g, pal.text);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A tri-state box (for a group header). Returns true when clicked.
pub fn tri_check(ui: &mut Ui, pal: &Palette, state: Tri) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
    let t = motion::toggle(ui.ctx(), resp.id.with("tri"), state != Tri::Off, 0.18);
    let hot = motion::hover(ui, &resp);
    paint_check(ui.painter(), pal, rect, t, state == Tri::Some, hot, ui.is_enabled());
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A segmented control: one track, the chosen segment tinted with the accent and gliding.
pub fn segmented(ui: &mut Ui, pal: &Palette, id: &str, labels: &[&str], selected: usize) -> Option<usize> {
    let font = FontId::proportional(12.5);
    let galleys: Vec<_> = labels.iter().map(|l| ui.painter().layout_no_wrap(l.to_string(), font.clone(), Color32::PLACEHOLDER)).collect();
    let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + 24.0).collect();
    let pad = 3.0;
    let total = widths.iter().sum::<f32>() + pad * 2.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total, CONTROL_H), Sense::hover());
    ui.painter().rect(rect, R_CONTROL, pal.control, Stroke::new(1.0, pal.border_hi), StrokeKind::Inside);
    let mut x = rect.left() + pad;
    let segs: Vec<Rect> = widths
        .iter()
        .map(|w| {
            let seg = Rect::from_min_size(pos2(x, rect.top() + pad), vec2(*w, CONTROL_H - pad * 2.0));
            x += w;
            seg
        })
        .collect();
    let gid = ui.id().with(("segmented", id));
    if let Some(sel) = segs.get(selected) {
        let l = motion::glide(ui.ctx(), gid.with("l"), sel.left());
        let r = motion::glide(ui.ctx(), gid.with("r"), sel.right());
        let thumb = Rect::from_x_y_ranges(l..=r, sel.y_range());
        ui.painter().rect(thumb, R_SMALL, pal.accent_soft, Stroke::new(1.0, pal.accent.gamma_multiply(0.45)), StrokeKind::Inside);
    }
    let mut clicked = None;
    for (i, (g, seg)) in galleys.into_iter().zip(segs).enumerate() {
        let r = ui.interact(seg, gid.with(i), Sense::click());
        let on = i == selected;
        let hot = if on { 0.0 } else { motion::hover(ui, &r) };
        let color = if on { pal.accent } else { motion::mix(pal.dim, pal.text, hot) };
        ui.painter().galley(seg.center() - g.size() / 2.0, g, color);
        if r.clicked() && !on {
            clicked = Some(i);
        }
    }
    clicked
}

// --- badges ----------------------------------------------------------------------------

fn badge_font() -> FontId {
    theme::mono(10.5)
}

pub fn badge_width(p: &egui::Painter, text: &str, dot: bool) -> f32 {
    let w = p.layout_no_wrap(text.to_string(), badge_font(), Color32::WHITE).size().x;
    (w + 14.0 + if dot { 11.0 } else { 0.0 }).max(BADGE_H)
}

/// A tag: squared corners and mono text, so counts and sizes line up.
#[allow(clippy::too_many_arguments)]
pub fn paint_badge(p: &egui::Painter, left: f32, cy: f32, text: &str, fg: Color32, fill: Color32, border: Option<Color32>, dot: Option<Color32>) -> Rect {
    let w = badge_width(p, text, dot.is_some());
    let rect = Rect::from_min_size(pos2(left, cy - BADGE_H / 2.0), vec2(w, BADGE_H));
    p.rect(rect, R_SMALL, fill, border.map(|c| Stroke::new(1.0, c)).unwrap_or(Stroke::NONE), StrokeKind::Inside);
    let mut x = rect.left() + 7.0;
    if let Some(d) = dot {
        p.rect_filled(Rect::from_center_size(pos2(x + 3.0, rect.center().y), vec2(5.0, 5.0)), 1.0, d);
        x += 11.0;
    }
    let g = p.layout_no_wrap(text.to_string(), badge_font(), fg);
    p.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, fg);
    rect
}

pub fn badge(ui: &mut Ui, text: &str, fg: Color32, fill: Color32, border: Option<Color32>, dot: Option<Color32>) -> Response {
    let w = badge_width(ui.painter(), text, dot.is_some());
    let (rect, r) = ui.allocate_exact_size(vec2(w, BADGE_H), Sense::hover());
    paint_badge(ui.painter(), rect.left(), rect.center().y, text, fg, fill, border, dot);
    r
}

pub fn count_badge(ui: &mut Ui, pal: &Palette, n: usize) {
    badge(ui, &n.to_string(), pal.dim, pal.hover, None, None);
}

/// A state: tinted fill, faint border in the same hue, a small square lamp.
pub fn status_pill(ui: &mut Ui, text: &str, color: Color32) -> Response {
    badge(ui, text, color, color.gamma_multiply(0.10), Some(color.gamma_multiply(0.32)), Some(color))
}

pub fn kbd(ui: &mut Ui, pal: &Palette, text: &str) {
    let g = ui.painter().layout_no_wrap(text.to_string(), theme::mono(10.5), pal.dim);
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 10.0, 18.0), Sense::hover());
    ui.painter().rect(rect, R_SMALL, pal.control, Stroke::new(1.0, pal.border_hi), StrokeKind::Inside);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, pal.dim);
}

// --- containers ------------------------------------------------------------------------

/// A section heading: the title, then a rule that runs to the edge.
pub fn section(ui: &mut Ui, pal: &Palette, title: &str) {
    ui.add_space(6.0);
    let g = ui.painter().layout_no_wrap(title.to_string(), theme::mono(11.5), pal.dim);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let p = ui.painter();
    let cy = rect.center().y;
    let end = rect.left() + g.size().x + 12.0;
    p.galley(pos2(rect.left(), cy - g.size().y / 2.0), g, pal.dim);
    if end < rect.right() {
        p.hline(end..=rect.right(), cy, Stroke::new(1.0, pal.border));
    }
    ui.add_space(2.0);
}

/// Page title with a subtitle beneath. The title decodes out of noise when the page opens.
pub fn page_title(ui: &mut Ui, pal: &Palette, title: &str, subtitle: &str) {
    let since = motion::since_shown(ui.ctx(), Id::new(("page-title", title)));
    ui.label(RichText::new(crate::fx::decode(title, since, 0.45)).font(theme::display(22.0)).color(pal.text));
    let _ = subtitle;
}

/// A panel: raised fill and a hairline border. Flat, no shadow.
pub fn card<R>(ui: &mut Ui, pal: &Palette, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    card_with(ui, pal, egui::Margin::same(18), add)
}

pub fn card_with<R>(ui: &mut Ui, pal: &Palette, margin: egui::Margin, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    egui::Frame::new().fill(pal.elevated).corner_radius(R_PANEL).stroke(Stroke::new(1.0, pal.border)).inner_margin(margin).show(ui, add)
}

/// An icon in a tinted square tile.
pub fn icon_tile(ui: &mut Ui, icon: Icon, size: f32, color: Color32) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    paint_icon_tile(ui.painter(), rect, icon, color);
    r
}

pub fn paint_icon_tile(p: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    p.rect_filled(rect, (rect.width() * 0.2).min(7.0), color);
    icons::paint(p, rect.shrink(rect.width() * 0.26), icon, theme::on(color));
}

/// An empty state: icon tile, title, a line of text and an optional action.
pub fn empty_state(ui: &mut Ui, pal: &Palette, icon: Icon, title: &str, text: &str, action: Option<(&str, Icon)>) -> bool {
    let mut clicked = false;
    ui.vertical_centered(|ui| {
        ui.add_space(40.0);
        icon_tile(ui, icon, 52.0, pal.accent);
        ui.add_space(12.0);
        ui.label(RichText::new(title).font(theme::display(15.0)).color(pal.text));
        if !text.is_empty() {
            ui.add_space(2.0);
            ui.label(RichText::new(text).size(13.0).color(pal.dim));
        }
        if let Some((label, ic)) = action {
            ui.add_space(12.0);
            if primary(ui, pal, Some(ic), label).clicked() {
                clicked = true;
            }
        }
    });
    clicked
}

/// A thin progress bar with an eased fill.
pub fn progress(ui: &mut Ui, pal: &Palette, id: Id, frac: f32, width: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 4.0), Sense::hover());
    let f = motion::glide(ui.ctx(), id, frac.clamp(0.0, 1.0));
    paint_bar(ui.painter(), pal, rect, f, color);
}

/// The bar used for shares and fills: a dim track with a solid run and a bright tip.
pub fn paint_bar(p: &egui::Painter, pal: &Palette, rect: Rect, frac: f32, color: Color32) {
    p.rect_filled(rect, 1.0, pal.active.gamma_multiply(0.8));
    if frac > 0.0 {
        let w = (rect.width() * frac.clamp(0.0, 1.0)).max(3.0);
        p.rect_filled(Rect::from_min_size(rect.min, vec2(w, rect.height())), 1.0, color);
        p.rect_filled(Rect::from_min_size(pos2(rect.left() + w - 2.0, rect.top()), vec2(2.0, rect.height())), 1.0, motion::mix(color, if pal.dark { Color32::WHITE } else { pal.text }, 0.55));
    }
}

// --- overlays --------------------------------------------------------------------------

/// A centred modal over a dimmed backdrop. Returns (content result, backdrop clicked).
pub fn modal<R>(ctx: &egui::Context, pal: &Palette, id: &str, width: f32, add: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    let t = motion::ease_out(motion::since_shown(ctx, Id::new(("modal", id))) / motion::SLOW);
    let backdrop = egui::Area::new(Id::new(("modal-backdrop", id)))
        .order(egui::Order::Middle)
        .fixed_pos(Pos2::ZERO)
        .show(ctx, |ui| {
            let rect = ctx.content_rect();
            let r = ui.allocate_rect(rect, Sense::click());
            let veil = if pal.dark { Color32::from_rgba_unmultiplied(0x03, 0x06, 0x05, (190.0 * t) as u8) } else { Color32::from_rgba_unmultiplied(0x14, 0x21, 0x1C, (80.0 * t) as u8) };
            ui.painter().rect_filled(rect, window_rounding(ctx), veil);
            r.clicked()
        })
        .inner;
    let inner = egui::Area::new(Id::new(("modal", id)))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, [0.0, (1.0 - t) * 12.0])
        .show(ctx, |ui| {
            ui.set_opacity(t);
            let res = egui::Frame::new()
                .fill(pal.elevated)
                .corner_radius(R_PANEL + 2.0)
                .stroke(Stroke::new(1.0, pal.border_hi))
                .shadow(egui::epaint::Shadow { offset: [0, 18], blur: 48, spread: 0, color: theme::shadow(pal, 1.6 * t) })
                .inner_margin(24)
                .show(ui, |ui| {
                    ui.set_width(width);
                    add(ui)
                });
            // a lit edge along the top marks the dialog as the thing in focus
            let r = res.response.rect;
            let line = Rect::from_min_max(pos2(r.left() + 14.0, r.top()), pos2(r.right() - 14.0, r.top() + 1.0));
            let (mid, clear) = (pal.accent.gamma_multiply(0.9), pal.accent.gamma_multiply(0.0));
            let (l, rr) = line.split_left_right_at_fraction(0.5);
            ui.painter().add(crate::fx::gradient_h(l, clear, mid));
            ui.painter().add(crate::fx::gradient_h(rr, mid, clear));
            res.inner
        })
        .inner;
    (inner, backdrop)
}

/// The header of a modal: title, subtitle and a close button. Returns true on close.
pub fn dialog_header(ui: &mut Ui, pal: &Palette, title: &str, subtitle: &str) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.label(RichText::new(title).font(theme::display(16.0)).color(pal.text));
            if !subtitle.is_empty() {
                ui.label(RichText::new(subtitle).size(12.5).color(pal.dim));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            if small_icon(ui, pal, Icon::Close, "Close (Esc)").clicked() {
                close = true;
            }
        });
    });
    close
}

// --- toasts ----------------------------------------------------------------------------

#[derive(Clone)]
pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub born: f64,
}

#[derive(Clone, Copy, PartialEq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

/// Toasts stacked above the status line on the right; expired ones are dropped.
pub fn toasts(ctx: &egui::Context, pal: &Palette, list: &mut Vec<Toast>) {
    let now = ctx.input(|i| i.time);
    list.retain(|t| now - t.born < 4.5);
    if list.is_empty() {
        return;
    }
    let screen = ctx.content_rect();
    let mut y = screen.bottom() - theme::STATUS_H - 14.0;
    for (i, t) in list.iter().enumerate().rev() {
        let age = (now - t.born) as f32;
        let a_in = motion::ease_out(age / 0.25);
        let a_out = motion::ease_out((4.5 - age) / 0.35);
        let alpha = a_in.min(a_out);
        let (icon, col) = match t.kind {
            ToastKind::Info => (Icon::Info, pal.accent2),
            ToastKind::Success => (Icon::Check, pal.green),
            ToastKind::Error => (Icon::Alert, pal.red),
        };
        let g = ctx.fonts_mut(|f| f.layout(t.text.clone(), FontId::proportional(13.0), pal.text, 360.0));
        let h = g.size().y + 24.0;
        let w = g.size().x + 60.0;
        let rect = Rect::from_min_size(pos2(screen.right() - 18.0 - w + (1.0 - a_in) * 24.0, y - h), vec2(w, h));
        y -= h + 8.0;
        egui::Area::new(Id::new(("toast", i))).order(egui::Order::Tooltip).fixed_pos(rect.min).interactable(false).show(ctx, |ui| {
            ui.set_opacity(alpha);
            let p = ui.painter();
            p.add(egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: theme::shadow(pal, 1.0) }.as_shape(rect, R_PANEL));
            p.rect(rect, R_PANEL, pal.elevated, Stroke::new(1.0, pal.border_hi), StrokeKind::Inside);
            let ic = Rect::from_center_size(pos2(rect.left() + 24.0, rect.top() + 12.0 + 9.0), vec2(16.0, 16.0));
            icons::paint(p, ic, icon, col);
            p.galley(pos2(rect.left() + 42.0, rect.top() + 12.0), g, pal.text);
        });
    }
    ctx.request_repaint();
}

// --- formatting ------------------------------------------------------------------------

/// Human-readable byte counts in 1024 steps.
pub fn fmt_bytes(n: u64) -> String {
    const K: f64 = 1024.0;
    let f = n as f64;
    if f < K {
        format!("{} B", n)
    } else if f < K * K {
        format!("{:.1} KB", f / K)
    } else if f < K * K * K {
        format!("{:.1} MB", f / K / K)
    } else if f < K * K * K * K {
        format!("{:.2} GB", f / K / K / K)
    } else {
        format!("{:.2} TB", f / K / K / K / K)
    }
}

/// Bytes split into a number and a unit, for big displays.
pub fn bytes_parts(n: u64) -> (String, &'static str) {
    const K: f64 = 1024.0;
    let f = n as f64;
    if f < K {
        (format!("{}", n), "B")
    } else if f < K * K {
        (format!("{:.1}", f / K), "KB")
    } else if f < K * K * K {
        (format!("{:.1}", f / K / K), "MB")
    } else if f < K * K * K * K {
        (format!("{:.2}", f / K / K / K), "GB")
    } else {
        (format!("{:.2}", f / K / K / K / K), "TB")
    }
}

/// 12,345 style counts.
pub fn fmt_count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// "just now", "5 min ago", "3 h ago", "2 days ago".
pub fn ago(ms: i64) -> String {
    let d = (now_ms() - ms).max(0) / 1000;
    if d < 60 {
        "just now".into()
    } else if d < 3600 {
        format!("{} min ago", d / 60)
    } else if d < 86400 {
        format!("{} h ago", d / 3600)
    } else if d < 86400 * 2 {
        "yesterday".into()
    } else {
        format!("{} days ago", d / 86400)
    }
}

/// Calendar date (UTC-free local approximation via days since epoch) as "14 Mar 2026, 09:12".
pub fn fmt_date(ms: i64) -> String {
    let offset = crate::store::local_offset_secs();
    let secs = ms / 1000 + offset;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (y, m, d) = civil(days);
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{} {} {}, {:02}:{:02}", d, M[(m - 1) as usize], y, rem / 3600, (rem % 3600) / 60)
}

/// Days since 1970-01-01 → (year, month, day). Howard Hinnant's algorithm.
pub fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Trim `text` with a middle ellipsis so it fits `max_w` in `font`.
pub fn elide(p: &egui::Painter, text: &str, font: &FontId, max_w: f32) -> String {
    let width = |s: &str| p.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x;
    if width(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let keep = mid;
        let head = keep * 2 / 5;
        let tail = keep - head;
        let s: String = chars[..head].iter().collect::<String>() + "…" + &chars[chars.len() - tail..].iter().collect::<String>();
        if width(&s) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let head = lo * 2 / 5;
    let tail = lo - head;
    chars[..head].iter().collect::<String>() + "…" + &chars[chars.len() - tail..].iter().collect::<String>()
}

pub fn fmt_secs(ms: u64) -> String {
    if ms < 1000 {
        format!("{} ms", ms)
    } else if ms < 60_000 {
        format!("{:.1} s", ms as f64 / 1000.0)
    } else {
        format!("{} min {} s", ms / 60_000, (ms % 60_000) / 1000)
    }
}
