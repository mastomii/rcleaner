//! The pages of the app and the helpers they share.

mod cleaner;
mod disk;
mod dupes;
mod history;
mod overview;
mod registry;
mod settings;
mod tools;

use egui::{pos2, vec2, Color32, Id, Rect, Sense, Shape, Stroke, StrokeKind, Ui};

use crate::fx::{self, Mode};
use crate::icons::Icon;
use crate::motion;
use crate::theme::{self, Palette, R_CONTROL, R_PANEL};

pub const PAD_X: f32 = 28.0;

/// The scrolling page body with standard padding.
pub fn body<R>(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin { left: PAD_X as i8, right: PAD_X as i8, top: 22, bottom: 28 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                add(ui)
            })
            .inner
        })
        .inner
}

/// What a hero panel's core ring shows, and the weather of the rain behind it.
pub struct Hero<'a> {
    pub mode: Mode,
    /// 0..1 progress of the work; the rain speeds up with it.
    pub level: f32,
    /// Gauge fill of the ring; `None` leaves it empty (or sweeping while busy).
    pub frac: Option<f32>,
    /// The readout in the middle of the ring. Empty shows `icon` instead.
    pub big: String,
    pub label: &'a str,
    pub icon: Option<Icon>,
    pub tint: Option<Color32>,
}

impl<'a> Hero<'a> {
    /// Nothing running: an icon and a word in the ring.
    pub fn idle(icon: Icon, label: &'a str) -> Self {
        Hero { mode: Mode::Idle, level: 0.0, frac: None, big: String::new(), label, icon: Some(icon), tint: None }
    }

    /// Work in progress. With `frac` the ring fills and shows a percentage; without it sweeps.
    pub fn busy(mode: Mode, frac: Option<f32>, label: &'a str) -> Self {
        Hero { mode, level: frac.unwrap_or(0.3), frac, big: frac.map(|f| format!("{:.0}%", f.clamp(0.0, 1.0) * 100.0)).unwrap_or_default(), label, icon: None, tint: None }
    }

    /// Finished: a tick in a full ring.
    pub fn done(label: &'a str) -> Self {
        Hero { mode: Mode::Done, level: 1.0, frac: Some(1.0), big: String::new(), label, icon: Some(Icon::Check), tint: None }
    }

    /// A number to read off the ring (a score, a count), filled to `frac`.
    pub fn value(big: impl Into<String>, frac: f32, label: &'a str) -> Self {
        Hero { mode: Mode::Idle, level: 0.0, frac: Some(frac), big: big.into(), label, icon: None, tint: None }
    }

    pub fn tint(mut self, c: Color32) -> Self {
        self.tint = Some(c);
        self
    }
}

/// The hero panel: content on the left, glyph rain thickening toward the right, and the core
/// ring reading out the state. The rain thins to nothing behind the text so it stays readable.
pub fn hero<R>(ui: &mut Ui, pal: &Palette, id: &str, min_h: f32, h: Hero, add: impl FnOnce(&mut Ui) -> R) -> R {
    let width = ui.available_width();
    let start = ui.cursor().min;
    let bg_idx = ui.painter().add(Shape::Noop);
    let pad = 26.0;
    let core_d = if width >= 470.0 { (width * 0.3).clamp(150.0, 212.0) } else { 0.0 };
    let text_w = width - pad * 2.0 - if core_d > 0.0 { core_d + 22.0 } else { 0.0 };
    let res = egui::Frame::new().inner_margin(egui::Margin::same(pad as i8)).show(ui, |ui| {
        ui.set_width(text_w);
        ui.set_min_height(min_h - pad * 2.0);
        add(ui)
    });
    let rect = Rect::from_min_size(start, vec2(width, res.response.rect.height()));
    let hid = Id::new(("hero", id));
    let busy = motion::toggle(ui.ctx(), hid.with("veil"), matches!(h.mode, Mode::Scan | Mode::Clean), 0.6);

    // background: panel, then the spiral winding out from the core
    let bp = pal.block();
    let mut shapes = vec![Shape::rect_filled(rect, R_PANEL, bp.content)];
    let _ = (busy, h.level);
    shapes.push(Shape::rect_stroke(rect, R_PANEL, Stroke::new(1.0, bp.border), StrokeKind::Inside));
    ui.painter().set(bg_idx, Shape::Vec(shapes));

    if core_d > 0.0 {
        let r = (core_d / 2.0).min(min_h / 2.0 - 10.0).round();
        let c = pos2(rect.right() - pad - core_d / 2.0, rect.center().y);
        fx::core(ui, &bp, hid.with("core"), c, r, &fx::Core { mode: h.mode, frac: h.frac, big: &h.big, label: h.label, icon: h.icon, tint: h.tint });
    }
    res.inner
}

/// One panel split into equal columns by hairlines: related figures read as one instrument
/// instead of a row of separate cards. `add` gets the column's ui and its index.
pub fn strip(ui: &mut Ui, pal: &Palette, n: usize, height: f32, mut add: impl FnMut(&mut Ui, usize)) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect(rect, R_PANEL, pal.elevated, Stroke::new(1.0, pal.border), StrokeKind::Inside);
    let cw = rect.width() / n.max(1) as f32;
    for i in 0..n {
        let col = Rect::from_min_size(pos2(rect.left() + cw * i as f32, rect.top()), vec2(cw, height));
        if i > 0 {
            ui.painter().vline(col.left(), (col.top() + 14.0)..=(col.bottom() - 14.0), Stroke::new(1.0, pal.border));
        }
        let mut cui = ui.new_child(egui::UiBuilder::new().id_salt(("strip", i)).max_rect(col.shrink2(vec2(18.0, 16.0))).layout(egui::Layout::top_down(egui::Align::Min)));
        cui.set_clip_rect(col.intersect(ui.clip_rect()));
        add(&mut cui, i);
    }
}

impl crate::app::App {
    /// Confirmation dialogs owned by the pages.
    pub fn dialogs(&mut self, ctx: &egui::Context) {
        if self.cleaner.confirm {
            self.clean_confirm(ctx);
        }
        if self.reg.confirm {
            self.reg_confirm(ctx);
        }
        if self.startup.confirm_delete.is_some() {
            self.startup_confirm(ctx);
        }
        if self.programs.confirm.is_some() {
            self.programs_confirm(ctx);
        }
        if self.programs.deep.is_some() {
            self.programs_deep(ctx);
        }
        if self.disk.confirm.is_some() {
            self.disk_confirm(ctx);
        }
        if self.dupes.confirm {
            self.dupes_confirm(ctx);
        }
    }
}

/// A small metric: label above, value below in mono so live numbers hold still.
pub fn metric(ui: &mut Ui, pal: &Palette, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.label(egui::RichText::new(label).size(11.5).color(pal.faint));
        ui.label(egui::RichText::new(value).font(theme::display(14.5)).color(pal.text));
    });
}

/// A row-style list item container with hover fill; returns its response.
pub fn row_frame(ui: &mut Ui, pal: &Palette, h: f32) -> (Rect, egui::Response) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let t = motion::hover(ui, &resp);
    ui.painter().rect_filled(rect, R_CONTROL + 1.0, pal.hover.gamma_multiply(t * 0.8));
    (rect, resp)
}
