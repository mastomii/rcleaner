//! Registry: find entries that point at files and folders that are gone, back them up and
//! remove them. A hero panel carries the state and the one primary action; below it the
//! detector switches or, after a scan, one hairline-divided list of issues with filter chips.

use std::sync::atomic::Ordering::SeqCst;

use egui::{pos2, vec2, Align2, FontId, Id, Rect, RichText, Sense, Stroke, Ui};

use crate::app::{App, RegPhase};
use crate::fx;
use crate::icons::{self, Icon};
use crate::motion;
use crate::registry::IssueKind;
use crate::theme;
use crate::widgets as w;

impl App {
    pub fn page_registry(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        crate::pages::body(ui, "registry", |ui| {
            let ctx = ui.ctx().clone();
            let t = ctx.input(|i| i.time);
            let scanning = matches!(self.reg.phase, RegPhase::Scanning { .. } | RegPhase::Fixing { .. });
            let mut act: Option<&str> = None;
            let n_issues = self.reg.issues.len();
            let sel = self.reg.selected.iter().filter(|s| **s).count();
            let hero = match &self.reg.phase {
                RegPhase::Idle => crate::pages::Hero::idle(Icon::Search, "ready"),
                RegPhase::Scanning { .. } => crate::pages::Hero::busy(fx::Mode::Scan, None, "looking"),
                RegPhase::Fixing { .. } => crate::pages::Hero::busy(fx::Mode::Clean, None, "removing"),
                RegPhase::Results if n_issues == 0 => crate::pages::Hero::done("tidy"),
                RegPhase::Results => crate::pages::Hero::value(sel.to_string(), sel as f32 / n_issues as f32, "selected"),
                RegPhase::Fixed { .. } => crate::pages::Hero::done("removed"),
            };
            if scanning {
                ctx.request_repaint();
            }
            crate::pages::hero(ui, &pal, "registry", 220.0, hero, |ui| {
                    let pal = pal.block();
                match &self.reg.phase {
                    RegPhase::Idle => {
                        ui.label(RichText::new("Registry leftovers").font(theme::display(20.0)).color(pal.text));
                        ui.add_space(4.0);
                        ui.label(RichText::new("Finds entries that point at files that no longer exist.").size(12.5).color(pal.dim));
                        ui.add_space(16.0);
                        if w::button_sized(ui, &pal, w::Kind::Primary, Some(Icon::Search), "Find leftovers", 40.0).clicked() {
                            act = Some("scan");
                        }
                    }
                    RegPhase::Scanning { job, .. } => {
                        fx::shimmer(ui, "Reading the registry…", theme::semibold(13.5), pal.dim, pal.accent);
                        ui.add_space(6.0);
                        let n = motion::chase(&ctx, Id::new("reg-found"), job.found.load(SeqCst) as f64, 8.0);
                        fx::readout(ui, &pal, &w::fmt_count(n.round() as u64), "leftovers found", 44.0, pal.amber);
                        ui.add_space(2.0);
                        ui.label(RichText::new(format!("{} entries checked", w::fmt_count(job.scanned.load(SeqCst)))).font(theme::mono(11.5)).color(pal.faint));
                        ui.add_space(6.0);
                        let cur = job.current.lock().map(|c| c.clone()).unwrap_or_default();
                        ui.label(RichText::new(w::elide(ui.painter(), &cur, &theme::mono(11.5), 400.0)).font(theme::mono(11.5)).color(pal.faint));
                        ui.add_space(10.0);
                        if w::secondary(ui, &pal, Some(Icon::Stop), "Stop").clicked() {
                            job.cancel.store(true, SeqCst);
                        }
                    }
                    RegPhase::Fixing { count, .. } => {
                        fx::shimmer(ui, "Backing up and removing…", theme::semibold(13.5), pal.dim, pal.accent);
                        ui.add_space(6.0);
                        fx::readout(ui, &pal, &w::fmt_count(*count as u64), "entries", 44.0, pal.text);
                        ui.add_space(12.0);
                        let (pr, _) = ui.allocate_exact_size(vec2(ui.available_width().min(360.0), 10.0), Sense::hover());
                        fx::seg_progress(ui.painter(), &pal, pr, -1.0, t);
                    }
                    RegPhase::Results => {
                        if n_issues == 0 {
                            ui.label(RichText::new("No leftovers").font(theme::display(20.0)).color(pal.green));
                        } else {
                            fx::readout(ui, &pal, &w::fmt_count(n_issues as u64), "leftovers", 44.0, pal.amber);
                        }
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            if n_issues > 0 {
                                ui.add_enabled_ui(sel > 0, |ui| {
                                    if w::button_sized(ui, &pal, w::Kind::Primary, Some(Icon::ShieldCheck), "Remove selected", 40.0).clicked() {
                                        act = Some("fix");
                                    }
                                });
                            }
                            let kind = if n_issues == 0 { w::Kind::Primary } else { w::Kind::Secondary };
                            if w::button_sized(ui, &pal, kind, Some(Icon::Refresh), "Look again", 40.0).clicked() {
                                act = Some("scan");
                            }
                        });
                    }
                    RegPhase::Fixed { fixed, failed, backup } => {
                        ui.label(RichText::new(format!("{} entries removed", fixed)).font(theme::display(20.0)).color(pal.green));
                        if !failed.is_empty() {
                            let admin = failed.iter().any(|(_, e)| e.contains("administrator"));
                            ui.add_space(4.0);
                            ui.label(RichText::new(format!("{} could not be changed{}", failed.len(), if admin { " (they need administrator rights)" } else { "" })).size(12.5).color(pal.amber));
                        }
                        match backup {
                            Some(Ok(p)) => {
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Backup saved.").size(12.5).color(pal.dim));
                                    if w::link(ui, &pal, "Show file").clicked() {
                                        crate::sys::reveal_in_explorer(p);
                                    }
                                });
                            }
                            Some(Err(e)) => {
                                ui.add_space(4.0);
                                ui.label(RichText::new(format!("Backup failed: {e}")).size(12.5).color(pal.red));
                            }
                            None => {}
                        }
                        ui.add_space(14.0);
                        if w::button_sized(ui, &pal, w::Kind::Secondary, Some(Icon::Refresh), "Look again", 40.0).clicked() {
                            act = Some("scan");
                        }
                    }
                }
            });
            match act {
                Some("scan") => self.start_reg_scan(),
                Some("fix") => self.reg.confirm = true,
                _ => {}
            }
            ui.add_space(18.0);
            self.reg_body(ui);
        });
    }

    fn reg_body(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let busy = matches!(self.reg.phase, RegPhase::Scanning { .. } | RegPhase::Fixing { .. });
        if !matches!(self.reg.phase, RegPhase::Results) || self.reg.issues.is_empty() {
            w::section(ui, &pal, "What to look for");
            ui.add_enabled_ui(!busy, |ui| {
                w::card_with(ui, &pal, egui::Margin::symmetric(18, 8), |ui| {
                    ui.set_width(ui.available_width());
                    let mut changed = false;
                    let n = self.reg.kinds_on.len();
                    for i in 0..n {
                        let (k, mut on) = self.reg.kinds_on[i];
                        if w::switch_row(ui, &pal, k.label(), k.description(), &mut on) {
                            changed = true;
                        }
                        self.reg.kinds_on[i].1 = on;
                        if i + 1 < n {
                            ui.add_space(4.0);
                            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                            ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, pal.border));
                            ui.add_space(4.0);
                        }
                    }
                    if changed {
                        self.dirty_settings = true;
                    }
                });
            });
            return;
        }
        // filter chips
        let mut counts: Vec<(IssueKind, usize)> = Vec::new();
        for i in &self.reg.issues {
            match counts.iter_mut().find(|(k, _)| *k == i.kind) {
                Some((_, n)) => *n += 1,
                None => counts.push((i.kind, 1)),
            }
        }
        ui.horizontal_wrapped(|ui| {
            let mut chip = |ui: &mut Ui, label: String, n: usize, on: bool| -> bool {
                let g = ui.painter().layout_no_wrap(label, FontId::proportional(12.5), pal.text);
                let gn = ui.painter().layout_no_wrap(n.to_string(), theme::mono(11.5), pal.text);
                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + gn.size().x + 30.0, 28.0), Sense::click());
                let h = motion::hover(ui, &resp);
                let a = motion::toggle(ui.ctx(), resp.id.with("on"), on, motion::MEDIUM);
                ui.painter().rect(r, theme::R_CONTROL, motion::mix(motion::mix(pal.control, pal.hover, h), pal.accent_soft, a), Stroke::new(1.0, motion::mix(pal.border, pal.accent.gamma_multiply(0.5), a)), egui::StrokeKind::Inside);
                let fg = motion::mix(pal.dim, pal.accent, a);
                ui.painter().galley(pos2(r.left() + 11.0, r.center().y - g.size().y / 2.0), g.clone(), fg);
                ui.painter().galley(pos2(r.left() + 11.0 + g.size().x + 8.0, r.center().y - gn.size().y / 2.0), gn, motion::mix(pal.faint, pal.accent, a));
                resp.clicked()
            };
            if chip(ui, "All".to_string(), self.reg.issues.len(), self.reg.filter.is_none()) {
                self.reg.filter = None;
            }
            for (k, n) in &counts {
                if chip(ui, k.label().to_string(), *n, self.reg.filter == Some(*k)) {
                    self.reg.filter = Some(*k);
                }
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let sel = self.reg.selected.iter().filter(|s| **s).count();
            ui.label(RichText::new(format!("{} of {} selected", sel, self.reg.issues.len())).font(theme::mono(11.5)).color(pal.dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w::ghost(ui, &pal, None, "Select none").clicked() {
                    for (i, s) in self.reg.selected.iter_mut().enumerate() {
                        if self.reg.filter.map(|f| self.reg.issues[i].kind == f).unwrap_or(true) {
                            *s = false;
                        }
                    }
                }
                if w::ghost(ui, &pal, None, "Select all").clicked() {
                    for (i, s) in self.reg.selected.iter_mut().enumerate() {
                        if self.reg.filter.map(|f| self.reg.issues[i].kind == f).unwrap_or(true) {
                            *s = true;
                        }
                    }
                }
            });
        });
        ui.add_space(8.0);
        let since = motion::since_shown(ui.ctx(), Id::new(("reg-list", self.reg.filter.map(|k| k as u8))));
        let visible: Vec<usize> = (0..self.reg.issues.len()).filter(|&i| self.reg.filter.map(|f| self.reg.issues[i].kind == f).unwrap_or(true)).collect();
        w::card_with(ui, &pal, egui::Margin::symmetric(4, 4), |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            for (k, &i) in visible.iter().enumerate() {
                let is = &self.reg.issues[i];
                let a = motion::stagger(since, k);
                let (rect, resp) = crate::pages::row_frame(ui, &pal, 50.0);
                let p = ui.painter();
                let op = a;
                let bx = Rect::from_min_size(pos2(rect.left() + 12.0, rect.center().y - 9.0), vec2(18.0, 18.0));
                let tt = motion::toggle(ui.ctx(), resp.id.with("t"), self.reg.selected[i], 0.18);
                w::paint_check(p, &pal, bx, tt, false, motion::hover(ui, &resp), true);
                let warn = if is.needs_admin && !self.admin { pal.faint } else { pal.amber };
                icons::paint(p, Rect::from_center_size(pos2(bx.right() + 20.0, rect.center().y), vec2(15.0, 15.0)), Icon::Alert, warn.gamma_multiply(op));
                let x = bx.right() + 38.0;
                let wdt = rect.right() - x - 150.0;
                let f1 = theme::semibold(13.5);
                let main = w::elide(p, &format!("{} · {}", is.problem, is.data), &f1, wdt);
                p.text(pos2(x, rect.center().y - 9.0), Align2::LEFT_CENTER, main, f1, pal.text.gamma_multiply(op));
                let key = match &is.value {
                    Some(v) => format!("{}  ›  {}", is.key, v),
                    None => is.key.clone(),
                };
                p.text(pos2(x, rect.center().y + 9.0), Align2::LEFT_CENTER, w::elide(p, &key, &theme::mono(11.0), wdt), theme::mono(11.0), pal.faint.gamma_multiply(op));
                let bw = w::badge_width(p, is.kind.label(), false);
                w::paint_badge(p, rect.right() - 12.0 - bw, rect.center().y, is.kind.label(), pal.dim, pal.hover, None, None);
                if is.needs_admin && !self.admin {
                    icons::paint(p, Rect::from_center_size(pos2(rect.right() - 24.0 - bw, rect.center().y), vec2(13.0, 13.0)), Icon::Shield, pal.faint);
                }
                if k + 1 < visible.len() {
                    p.hline((rect.left() + 12.0)..=(rect.right() - 12.0), rect.bottom(), Stroke::new(1.0, pal.border));
                }
                if resp.on_hover_text(if is.needs_admin && !self.admin { "Machine-wide entry: needs administrator rights to remove." } else { "" }).clicked() {
                    self.reg.selected[i] = !self.reg.selected[i];
                }
            }
        });
    }

    pub fn reg_confirm(&mut self, ctx: &egui::Context) {
        let pal = self.pal;
        let sel = self.reg.selected.iter().filter(|s| **s).count();
        let admin_needed = self.reg.issues.iter().zip(&self.reg.selected).filter(|(i, s)| **s && i.needs_admin).count();
        let mut close = false;
        let mut go = false;
        let mut backup = self.settings.reg_backup;
        let (_, bd) = w::modal(ctx, &pal, "reg-confirm", 440.0, |ui| {
            if w::dialog_header(ui, &pal, &format!("Remove {} entries?", sel), "They are removed from the registry.") {
                close = true;
            }
            ui.add_space(12.0);
            w::switch_row(ui, &pal, "Back up first", "", &mut backup);
            if admin_needed > 0 && !self.admin {
                ui.add_space(8.0);
                crate::pages::cleaner::note(ui, &pal, Icon::Shield, pal.amber, &format!("{} machine-wide entries need administrator rights and will be skipped.", admin_needed));
            }
            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w::primary(ui, &pal, Some(Icon::ShieldCheck), "Remove now").clicked() {
                    go = true;
                }
                if w::secondary(ui, &pal, None, "Cancel").clicked() {
                    close = true;
                }
            });
        });
        if backup != self.settings.reg_backup {
            self.settings.reg_backup = backup;
            self.dirty_settings = true;
        }
        if go {
            self.start_reg_fix();
        } else if close || bd {
            self.reg.confirm = false;
        }
    }
}
