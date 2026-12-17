//! History: what has been cleaned and fixed, newest first.
//!
//! A hero with the lifetime total, a strip of per-kind totals, a chart of recent cleans, and the
//! events as a timeline: a thin rule with one square marker per event and mono timestamps.

use egui::{pos2, vec2, Align2, Id, Rect, RichText, Sense, Shape, Stroke, Ui};

use crate::app::App;
use crate::fx;
use crate::icons::{self, Icon};
use crate::motion;
use crate::store::EventKind;
use crate::theme;
use crate::widgets as w;

impl App {
    pub fn page_history(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        crate::pages::body(ui, "history", |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| w::page_title(ui, &pal, "Log", "Everything Rusty Cleaner has done on this PC."));
                if !self.history.is_empty() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if w::ghost(ui, &pal, Some(Icon::Trash), "Clear log").clicked() {
                            self.history.clear();
                            if self.launch.shot.is_none() {
                                crate::store::save_history(&self.history);
                            }
                        }
                    });
                }
            });
            ui.add_space(14.0);
            if self.history.is_empty() {
                w::empty_state(ui, &pal, Icon::History, "Nothing here yet", "", None);
                return;
            }
            let freed: u64 = self.history.iter().map(|e| e.bytes).sum();
            let cleans = self.history.iter().filter(|e| e.kind == EventKind::Clean).count();
            let fixes: u64 = self.history.iter().filter(|e| e.kind == EventKind::Registry).map(|e| e.items).sum();
            let dupe_bytes: u64 = self.history.iter().filter(|e| e.kind == EventKind::Duplicates).map(|e| e.bytes).sum();
            let since = motion::since_shown(ui.ctx(), Id::new("hist"));

            // lifetime total
            let hero = crate::pages::Hero::value(w::fmt_count(self.history.len() as u64), 1.0, "events");
            crate::pages::hero(ui, &pal, "history", 160.0, hero, |ui| {
                    let pal = pal.block();
                ui.label(RichText::new("Space freed in total").size(13.0).color(pal.dim));
                ui.add_space(4.0);
                crate::pages::cleaner::big_bytes(ui, &pal, freed as f64, 44.0);
                ui.add_space(10.0);
                if let Some(first) = self.history.last() {
                    ui.label(RichText::new(format!("since {}", w::fmt_date(first.at_ms))).font(theme::mono(11.5)).color(pal.faint));
                }
            });
            ui.add_space(12.0);

            // totals by kind, one instrument
            let (fx_num, fx_unit) = w::bytes_parts(dupe_bytes);
            crate::pages::strip(ui, &pal, 3, 78.0, |ui, i| {
                ui.spacing_mut().item_spacing.y = 2.0;
                match i {
                    0 => {
                        ui.label(RichText::new("Sweeps").size(11.5).color(pal.faint));
                        fx::readout(ui, &pal, &cleans.to_string(), "runs", 24.0, pal.text);
                    }
                    1 => {
                        ui.label(RichText::new("Leftovers removed").size(11.5).color(pal.faint));
                        fx::readout(ui, &pal, &w::fmt_count(fixes), "removed", 24.0, pal.text);
                    }
                    _ => {
                        ui.label(RichText::new("Copies recycled").size(11.5).color(pal.faint));
                        fx::readout(ui, &pal, &fx_num, fx_unit, 24.0, pal.text);
                    }
                }
            });

            // freed per clean, oldest to newest
            let vals: Vec<f64> = self.history.iter().filter(|e| e.kind == EventKind::Clean).take(24).map(|e| e.bytes as f64).collect::<Vec<_>>().into_iter().rev().collect();
            if !vals.is_empty() {
                ui.add_space(10.0);
                w::section(ui, &pal, "Freed per sweep");
                w::card_with(ui, &pal, egui::Margin::symmetric(16, 14), |ui| {
                    let (chart, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
                    fx::bar_chart(ui.painter(), &pal, chart, &vals, since, vals.len().checked_sub(1));
                });
            }

            // the timeline
            ui.add_space(10.0);
            w::section(ui, &pal, "Timeline");
            w::card_with(ui, &pal, egui::Margin::symmetric(8, 6), |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                let rule = ui.painter().add(Shape::Noop);
                let n = self.history.len().min(200);
                let mut span: Option<(f32, f32, f32)> = None;
                for (k, e) in self.history.iter().take(200).enumerate() {
                    let a = motion::stagger(since, k);
                    let (rect, _) = crate::pages::row_frame(ui, &pal, 54.0);
                    let cy = rect.center().y;
                    let p = ui.painter();
                    let (icon, tone) = match e.kind {
                        EventKind::Clean => (Icon::Sparkles, pal.accent),
                        EventKind::Registry => (Icon::Registry, pal.accent2),
                        EventKind::Duplicates => (Icon::Copy, pal.dim),
                        EventKind::Files => (Icon::Trash, pal.dim),
                    };
                    // marker on the rule
                    let mx = rect.left() + 16.0;
                    span = Some(match span {
                        Some((x, y0, _)) => (x, y0, cy),
                        None => (mx, cy, cy),
                    });
                    let marker = if e.failed > 0 { pal.amber } else { tone };
                    p.rect_filled(Rect::from_center_size(pos2(mx, cy), vec2(9.0, 9.0)), 1.0, pal.elevated);
                    p.rect_filled(Rect::from_center_size(pos2(mx, cy), vec2(7.0, 7.0)), 1.0, marker.gamma_multiply(a));
                    icons::paint(p, Rect::from_center_size(pos2(mx + 26.0, cy), vec2(16.0, 16.0)), icon, pal.dim.gamma_multiply(a));
                    let tx = mx + 48.0;
                    p.text(pos2(tx, cy - 9.0), Align2::LEFT_CENTER, e.kind.label(), theme::semibold(13.5), pal.text.gamma_multiply(a));
                    // mono timestamp, then what was touched
                    let gd = p.layout_no_wrap(w::fmt_date(e.at_ms), theme::mono(11.5), pal.faint.gamma_multiply(a));
                    let dw = gd.size().x;
                    p.galley(pos2(tx, cy + 9.0 - gd.size().y / 2.0), gd, pal.faint);
                    if !e.details.is_empty() {
                        let top: Vec<String> = e.details.iter().take(3).map(|(n, _)| n.clone()).collect();
                        let sub = top.join(", ");
                        let font = egui::FontId::proportional(12.0);
                        let room = rect.width() - 220.0 - dw - 60.0;
                        p.text(pos2(tx + dw + 12.0, cy + 9.0), Align2::LEFT_CENTER, w::elide(p, &sub, &font, room.max(40.0)), font, pal.faint.gamma_multiply(a));
                    }
                    // result on the right
                    let main = if e.bytes > 0 { w::fmt_bytes(e.bytes) } else { format!("{} removed", e.items) };
                    p.text(pos2(rect.right() - 14.0, cy - 9.0), Align2::RIGHT_CENTER, main, theme::display(13.5), pal.text.gamma_multiply(a));
                    let mut s2 = format!("{} items", w::fmt_count(e.items));
                    if e.failed > 0 {
                        s2.push_str(&format!(" · {} skipped", e.failed));
                    }
                    p.text(pos2(rect.right() - 14.0, cy + 9.0), Align2::RIGHT_CENTER, s2, theme::mono(11.5), if e.failed > 0 { pal.amber.gamma_multiply(a) } else { pal.faint.gamma_multiply(a) });
                    if k + 1 < n {
                        p.hline((tx)..=(rect.right() - 6.0), rect.bottom(), Stroke::new(1.0, pal.border));
                    }
                }
                if let Some((x, y0, y1)) = span {
                    ui.painter().set(rule, Shape::line_segment([pos2(x, y0), pos2(x, y1)], Stroke::new(1.0, pal.border_hi)));
                }
            });
        });
    }
}
