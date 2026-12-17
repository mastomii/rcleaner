//! The cleaner: pick areas in the pane on the left, analyze, review and clean on the right.

use std::sync::atomic::Ordering::SeqCst;

use egui::{pos2, vec2, Align2, FontId, Id, Rect, RichText, Sense, Stroke, Ui};

use crate::app::{now, App, CleanPhase, Page};
use crate::fx::{self, Mode};
use crate::icons::{self, Icon};
use crate::motion;
use crate::pages::Hero;
use crate::rules::Group;
use crate::theme::{self, Palette, R_CONTROL};
use crate::widgets::{self as w, Tri};

/// A big byte count with its unit, in the accent colour.
pub fn big_bytes(ui: &mut Ui, pal: &Palette, bytes: f64, size: f32) {
    let (num, unit) = w::bytes_parts(bytes.max(0.0) as u64);
    fx::readout(ui, pal, &num, unit, size, pal.accent);
}

impl App {
    pub fn page_cleaner(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let full = ui.max_rect();
        let left_w = 316.0f32.min(full.width() * 0.4);
        let left = Rect::from_min_max(full.min, pos2(full.left() + left_w, full.bottom()));
        let right = Rect::from_min_max(pos2(left.right(), full.top()), full.max);
        // the picker is a docked pane, not a card: it shares the frame's ink and a hairline
        ui.painter().rect_filled(left, 0.0, pal.window.gamma_multiply(0.6));
        ui.painter().vline(left.right(), left.y_range(), Stroke::new(1.0, pal.border));
        let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(left.shrink2(vec2(14.0, 16.0))).layout(egui::Layout::top_down(egui::Align::Min)));
        self.rules_panel(&mut lui);
        let mut rui = ui.new_child(egui::UiBuilder::new().max_rect(right).layout(egui::Layout::top_down(egui::Align::Min)));
        crate::pages::body(&mut rui, "cleaner-main", |ui| self.cleaner_main(ui));
    }

    fn rules_panel(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let busy = self.cleaner.busy();
        let selected = self.cleaner.on.iter().zip(&self.cleaner.detected).filter(|(o, d)| **o && **d).count();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Areas").font(theme::display(14.0)).color(pal.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                w::badge(ui, &format!("{} selected", selected), pal.accent, pal.accent_soft, None, None);
            });
        });
        ui.add_space(6.0);
        let mut filter = std::mem::take(&mut self.cleaner.filter);
        w::search_field(ui, &pal, &mut filter, "Filter areas", ui.available_width(), "rules");
        self.cleaner.filter = filter;
        ui.add_space(6.0);
        let q = self.cleaner.filter.to_lowercase();
        let hide_missing = self.settings.hide_missing_apps;
        let since = motion::since_shown(ui.ctx(), Id::new("rules-list"));
        egui::ScrollArea::vertical().id_salt("rules").auto_shrink([false, false]).show(ui, |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                let mut row = 0usize;
                let mut hidden = 0usize;
                for g in Group::all() {
                    // collect apps in order
                    let mut apps: Vec<(String, Vec<usize>)> = Vec::new();
                    for (i, r) in self.cleaner.rules.iter().enumerate() {
                        if r.group != *g {
                            continue;
                        }
                        if !q.is_empty() && !r.name.to_lowercase().contains(&q) && !r.app.to_lowercase().contains(&q) {
                            continue;
                        }
                        if hide_missing && !self.cleaner.detected[i] {
                            if !apps.iter().any(|(a, _)| *a == r.app) {
                                hidden += 1;
                            }
                            continue;
                        }
                        match apps.iter_mut().find(|(a, _)| *a == r.app) {
                            Some((_, v)) => v.push(i),
                            None => apps.push((r.app.clone(), vec![i])),
                        }
                    }
                    if apps.is_empty() {
                        continue;
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        icons::paint(ui.painter(), Rect::from_center_size(ui.cursor().min + vec2(8.0, 9.0), vec2(13.0, 13.0)), g.icon(), pal.faint);
                        ui.add_space(20.0);
                        ui.label(RichText::new(g.label()).font(theme::mono(11.0)).color(pal.faint));
                    });
                    for (app, idxs) in apps {
                        let a = motion::stagger(since, row);
                        row += 1;
                        ui.scope(|ui| {
                            ui.set_opacity(a);
                            self.app_block(ui, &pal, &app, &idxs);
                        });
                    }
                }
                if hidden > 0 {
                    ui.add_space(8.0);
                    ui.label(RichText::new(format!("{} apps not installed are hidden", hidden)).size(11.5).color(pal.faint));
                }
            });
        });
    }

    fn app_block(&mut self, ui: &mut Ui, pal: &Palette, app: &str, idxs: &[usize]) {
        let on_count = idxs.iter().filter(|i| self.cleaner.on[**i]).count();
        let state = if on_count == 0 { Tri::Off } else if on_count == idxs.len() { Tri::On } else { Tri::Some };
        let collapsed = self.cleaner.collapsed.contains(app);
        let running = self.cleaner.rules[idxs[0]].process.as_ref().map(|p| self.cleaner.running.contains(&p.to_lowercase())).unwrap_or(false);
        let installed = self.cleaner.detected[idxs[0]];
        // header row
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
        let h = motion::hover(ui, &resp);
        ui.painter().rect_filled(rect, R_CONTROL, pal.hover.gamma_multiply(h * 0.9));
        let open = motion::toggle(ui.ctx(), Id::new(("app-open", app)), !collapsed, motion::MEDIUM);
        // chevron rotates
        let cc = pos2(rect.left() + 12.0, rect.center().y);
        let ang = (1.0 - open) * -std::f32::consts::FRAC_PI_2;
        let rot = |x: f32, y: f32| cc + vec2(x * ang.cos() - y * ang.sin(), x * ang.sin() + y * ang.cos());
        let st = Stroke::new(1.5, pal.faint);
        ui.painter().line_segment([rot(-3.5, -1.5), rot(0.0, 2.0)], st);
        ui.painter().line_segment([rot(0.0, 2.0), rot(3.5, -1.5)], st);
        let tick = Rect::from_min_size(pos2(rect.left() + 26.0, rect.center().y - 8.0), vec2(16.0, 16.0));
        let tr = ui.interact(tick.expand(3.0), Id::new(("app-tick", app)), Sense::click());
        let tt = motion::toggle(ui.ctx(), tr.id.with("t"), state != Tri::Off, 0.18);
        w::paint_check(ui.painter(), pal, tick, tt, state == Tri::Some, motion::hover(ui, &tr), ui.is_enabled());
        ui.painter().text(pos2(tick.right() + 10.0, rect.center().y), Align2::LEFT_CENTER, app, theme::semibold(13.0), if installed { pal.text } else { pal.faint });
        if running {
            let bw = w::badge_width(ui.painter(), "running", true);
            w::paint_badge(ui.painter(), rect.right() - 6.0 - bw, rect.center().y, "running", pal.amber, pal.amber.gamma_multiply(0.1), Some(pal.amber.gamma_multiply(0.3)), Some(pal.amber));
        }
        let tip = if running { format!("{app} is open. Close it to sweep everything; files in use are skipped.") } else { String::new() };
        if tr.clicked() {
            let v = state != Tri::On;
            for i in idxs {
                self.cleaner.on[*i] = v;
            }
            self.dirty_settings = true;
        } else if resp.clicked() {
            if collapsed {
                self.cleaner.collapsed.remove(app);
            } else {
                self.cleaner.collapsed.insert(app.to_string());
            }
        }
        if !tip.is_empty() {
            resp.on_hover_text(tip);
        }
        if open > 0.01 {
            let row_h = 27.0;
            let full_h = row_h * idxs.len() as f32;
            let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), full_h * open), Sense::hover());
            let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(area.min, vec2(area.width(), full_h))).layout(egui::Layout::top_down(egui::Align::Min)));
            cui.set_clip_rect(area.intersect(ui.clip_rect()));
            cui.set_opacity(open);
            cui.spacing_mut().item_spacing.y = 0.0;
            for i in idxs {
                let r = &self.cleaner.rules[*i];
                let (rr, resp) = cui.allocate_exact_size(vec2(area.width(), row_h), Sense::click());
                let hh = motion::hover(&cui, &resp);
                cui.painter().rect_filled(rr.shrink2(vec2(0.0, 1.0)), R_CONTROL, pal.hover.gamma_multiply(hh * 0.6));
                let bx = Rect::from_min_size(pos2(rr.left() + 50.0, rr.center().y - 7.0), vec2(14.0, 14.0));
                let on = self.cleaner.on[*i];
                let t = motion::toggle(cui.ctx(), resp.id.with("c"), on, 0.18);
                w::paint_check(cui.painter(), pal, bx, t, false, hh, cui.is_enabled());
                cui.painter().text(pos2(bx.right() + 9.0, rr.center().y), Align2::LEFT_CENTER, &r.name, FontId::proportional(12.5), motion::mix(pal.dim, pal.text, t.max(hh)));
                let mut x = rr.right() - 8.0;
                if r.admin && !self.admin {
                    icons::paint(cui.painter(), Rect::from_center_size(pos2(x - 7.0, rr.center().y), vec2(13.0, 13.0)), Icon::Shield, pal.faint);
                    x -= 20.0;
                }
                if r.caution.is_some() {
                    icons::paint(cui.painter(), Rect::from_center_size(pos2(x - 7.0, rr.center().y), vec2(13.0, 13.0)), Icon::Alert, pal.amber);
                }
                let mut tip = r.desc.clone();
                if let Some(c) = &r.caution {
                    tip.push_str("\n");
                    tip.push_str(c);
                }
                if r.admin && !self.admin {
                    tip.push_str("\nNeeds administrator rights to sweep everything.");
                }
                if resp.on_hover_text(tip).clicked() {
                    self.cleaner.on[*i] = !self.cleaner.on[*i];
                    self.dirty_settings = true;
                }
            }
        }
    }

    fn cleaner_main(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let ctx = ui.ctx().clone();
        let t = ctx.input(|i| i.time);
        match &self.cleaner.phase {
            CleanPhase::Idle => {
                let selected = self.cleaner.on.iter().zip(&self.cleaner.detected).filter(|(o, d)| **o && **d).count();
                let mut go = false;
                crate::pages::hero(ui, &pal, "cleaner", 230.0, Hero::idle(Icon::Search, "ready"), |ui| {
                    let pal = pal.block();
                    ui.add_space(22.0);
                    ui.label(RichText::new("Ready when you are").font(theme::display(22.0)).color(pal.text));
                    ui.add_space(4.0);
                    ui.label(RichText::new("Preview how much space you can get back.").size(13.5).color(pal.dim));
                    ui.add_space(20.0);
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(selected > 0, |ui| {
                            if w::button_sized(ui, &pal, w::Kind::Primary, Some(Icon::Search), "Preview", 40.0).clicked() {
                                go = true;
                            }
                        });
                        ui.add_space(6.0);
                        ui.label(RichText::new(format!("{} areas", selected)).font(theme::mono(11.5)).color(pal.faint));
                    });
                });
                if go {
                    self.start_scan();
                }
            }
            CleanPhase::Scanning { job, since } => {
                let job = job.clone();
                let since = *since;
                let bytes = motion::chase(&ctx, Id::new("scan-bytes"), job.bytes.load(SeqCst) as f64, 7.0);
                let files = job.files.load(SeqCst);
                let seen = job.seen.load(SeqCst);
                let done = job.rules_done.load(SeqCst);
                let total = job.total_rules.load(SeqCst).max(1);
                let cur = job.current.lock().map(|c| c.clone()).unwrap_or_default();
                let frac = done as f32 / total as f32;
                crate::pages::hero(ui, &pal, "cleaner", 230.0, Hero::busy(Mode::Scan, Some(frac), "checking"), |ui| {
                    let pal = pal.block();
                    fx::shimmer(ui, "Checking each area…", theme::display(14.0), pal.dim, pal.accent);
                    ui.add_space(6.0);
                    big_bytes(ui, &pal, bytes, 44.0);
                    ui.label(RichText::new("of clutter found so far").size(12.5).color(pal.faint));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        crate::pages::metric(ui, &pal, "Files found", &w::fmt_count(files));
                        ui.add_space(18.0);
                        crate::pages::metric(ui, &pal, "Files checked", &w::fmt_count(seen));
                        ui.add_space(18.0);
                        crate::pages::metric(ui, &pal, "Areas", &format!("{} / {}", done, total));
                    });
                    ui.add_space(10.0);
                    let (pr, _) = ui.allocate_exact_size(vec2(ui.available_width().min(440.0), 8.0), Sense::hover());
                    fx::seg_progress(ui.painter(), &pal, pr, motion::glide(&ctx, Id::new("scan-frac"), frac.max(0.02)), t);
                    ui.add_space(2.0);
                    let path = w::elide(ui.painter(), &cur, &theme::mono(11.0), ui.available_width().min(440.0));
                    ui.label(RichText::new(path).font(theme::mono(11.0)).color(pal.faint));
                    ui.add_space(8.0);
                    if w::secondary(ui, &pal, Some(Icon::Stop), "Stop").clicked() {
                        job.cancel.store(true, SeqCst);
                    }
                });
                ui.add_space(14.0);
                let results = job.results.lock().map(|r| r.clone()).unwrap_or_default();
                let cur_rule = job.current_rule.load(SeqCst);
                let order: Vec<usize> = self.cleaner.rules.iter().enumerate().filter(|(i, _)| self.cleaner.on[*i] && self.cleaner.detected[*i]).map(|(i, _)| i).collect();
                w::section(ui, &pal, "Progress");
                let st = now() - since;
                for (k, idx) in order.iter().enumerate() {
                    let res = results.iter().find(|r| r.rule == *idx);
                    let state = if res.is_some() { 2 } else if *idx == cur_rule { 1 } else { 0 };
                    self.live_row(ui, &pal, k, *idx, state, res.map(|r| (r.bytes, r.count())), st as f32);
                }
            }
            CleanPhase::Results => self.cleaner_results(ui),
            CleanPhase::Cleaning { job, .. } => {
                let job = job.clone();
                let freed = motion::chase(&ctx, Id::new("clean-bytes"), job.freed.load(SeqCst) as f64, 6.0);
                let total_b = job.total_bytes.load(SeqCst);
                let removed = job.removed.load(SeqCst);
                let failed = job.failed.load(SeqCst);
                let total_f = job.total_files.load(SeqCst).max(1);
                let frac = ((removed + failed) as f32 / total_f as f32).min(1.0);
                let cur = job.current.lock().map(|c| c.clone()).unwrap_or_default();
                crate::pages::hero(ui, &pal, "cleaner", 230.0, Hero::busy(Mode::Clean, Some(frac), "sweeping"), |ui| {
                    let pal = pal.block();
                    fx::shimmer(ui, "Sweeping…", theme::display(14.0), pal.dim, pal.accent);
                    ui.add_space(6.0);
                    big_bytes(ui, &pal, freed, 44.0);
                    ui.label(RichText::new(format!("freed of {}", w::fmt_bytes(total_b))).size(12.5).color(pal.faint));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        crate::pages::metric(ui, &pal, "Removed", &w::fmt_count(removed));
                        ui.add_space(18.0);
                        crate::pages::metric(ui, &pal, "Skipped", &w::fmt_count(failed));
                    });
                    ui.add_space(10.0);
                    let (pr, _) = ui.allocate_exact_size(vec2(ui.available_width().min(440.0), 8.0), Sense::hover());
                    fx::seg_progress(ui.painter(), &pal, pr, motion::glide(&ctx, Id::new("clean-frac"), frac.max(0.02)), t);
                    ui.add_space(2.0);
                    let path = w::elide(ui.painter(), &cur, &theme::mono(11.0), ui.available_width().min(440.0));
                    ui.label(RichText::new(path).font(theme::mono(11.0)).color(pal.faint));
                    ui.add_space(8.0);
                    if w::secondary(ui, &pal, Some(Icon::Stop), "Stop").clicked() {
                        job.cancel.store(true, SeqCst);
                    }
                });
                ui.add_space(14.0);
                let per = job.per_rule.lock().map(|v| v.clone()).unwrap_or_default();
                let cur_rule = job.current_rule.load(SeqCst);
                w::section(ui, &pal, "Progress");
                let results = self.cleaner.results.clone();
                for (k, rs) in results.iter().enumerate() {
                    let pr = per.iter().find(|p| p.rule == rs.rule);
                    let state = if pr.is_some() { 2 } else if rs.rule == cur_rule { 1 } else { 0 };
                    self.live_row(ui, &pal, k, rs.rule, state, Some(pr.map(|p| (p.freed, p.removed)).unwrap_or((rs.bytes, rs.count()))), 9.0);
                }
            }
            CleanPhase::Done(sum) => {
                let (freed, removed, failed, ms) = (sum.freed, sum.removed, sum.failed, sum.ms);
                let mut back = false;
                let mut hist = false;
                crate::pages::hero(ui, &pal, "cleaner", 230.0, Hero::done("swept"), |ui| {
                    let pal = pal.block();
                    ui.add_space(8.0);
                    ui.label(RichText::new("Swept").font(theme::display(14.0)).color(pal.green));
                    ui.add_space(6.0);
                    big_bytes(ui, &pal, freed as f64, 44.0);
                    ui.label(RichText::new(format!("freed in {}", w::fmt_secs(ms))).size(12.5).color(pal.faint));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        crate::pages::metric(ui, &pal, "Files removed", &w::fmt_count(removed));
                        ui.add_space(18.0);
                        crate::pages::metric(ui, &pal, "Skipped (in use)", &w::fmt_count(failed));
                    });
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if w::primary(ui, &pal, Some(Icon::Check), "Done").clicked() {
                            back = true;
                        }
                        if w::secondary(ui, &pal, Some(Icon::History), "Open log").clicked() {
                            hist = true;
                        }
                    });
                });
                if failed > 0 {
                    ui.add_space(14.0);
                    note(ui, &pal, Icon::Info, pal.blue, "Files in use were skipped. Close the apps using them and sweep again.");
                }
                if back {
                    self.cleaner.phase = CleanPhase::Idle;
                }
                if hist {
                    self.page = Page::History;
                }
            }
        }
    }

    /// One line of the live list: pending (faint cell), working (matrix loader), done (tick).
    #[allow(clippy::too_many_arguments)]
    fn live_row(&self, ui: &mut Ui, pal: &Palette, k: usize, idx: usize, state: u8, info: Option<(u64, u64)>, since: f32) {
        let r = &self.cleaner.rules[idx];
        let a = motion::stagger(since, k);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
        let p = ui.painter();
        let op = a * if state == 0 { 0.5 } else { 1.0 };
        let work = motion::toggle(ui.ctx(), Id::new(("live", idx)), state == 1, 0.25);
        if work > 0.01 {
            p.rect_filled(rect, R_CONTROL, pal.accent_soft.gamma_multiply(work));
        }
        let ic = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(14.0, 14.0));
        match state {
            1 => {
                fx::matrix_loader(p, ic.shrink(1.0), ui.input(|i| i.time), pal.accent, fx::cell_off(pal));
                ui.ctx().request_repaint();
            }
            2 => {
                let d = motion::toggle(ui.ctx(), Id::new(("live-done", idx)), true, 0.3);
                icons::paint(p, ic.shrink(1.0), Icon::Check, pal.green.gamma_multiply(d));
            }
            _ => {
                p.rect_filled(Rect::from_center_size(ic.center(), vec2(4.0, 4.0)), 1.0, fx::cell_off(pal));
            }
        }
        p.text(pos2(rect.left() + 38.0, rect.center().y), Align2::LEFT_CENTER, &r.app, theme::semibold(13.0), pal.text.gamma_multiply(op));
        let nx = rect.left() + 38.0 + p.layout_no_wrap(r.app.clone(), theme::semibold(13.0), pal.text).size().x + 10.0;
        p.text(pos2(nx, rect.center().y), Align2::LEFT_CENTER, &r.name, FontId::proportional(12.5), pal.dim.gamma_multiply(op));
        if let (2, Some((b, n))) = (state, info) {
            p.text(pos2(rect.right() - 10.0, rect.center().y), Align2::RIGHT_CENTER, w::fmt_bytes(b), theme::mono(12.0), if b > 0 { pal.text } else { pal.faint });
            p.text(pos2(rect.right() - 100.0, rect.center().y), Align2::RIGHT_CENTER, format!("{} items", w::fmt_count(n)), theme::mono(11.0), pal.faint);
        }
    }

    fn cleaner_results(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let total = self.cleaner.found_bytes();
        let items = self.cleaner.found_items();
        let areas = self.cleaner.results.len();
        let mut clean = false;
        let mut again = false;
        let hero = if total == 0 { Hero::done("spotless") } else { Hero::value(areas.to_string(), 1.0, "areas") };
        crate::pages::hero(ui, &pal, "cleaner", 210.0, hero, |ui| {
                    let pal = pal.block();
            ui.add_space(8.0);
            ui.label(RichText::new(if total == 0 { "Already spotless" } else { "Ready to sweep" }).font(theme::display(14.0)).color(if total == 0 { pal.green } else { pal.dim }));
            ui.add_space(6.0);
            big_bytes(ui, &pal, total as f64, 44.0);
            ui.label(RichText::new(format!("{} items, took {}", w::fmt_count(items), w::fmt_secs(self.cleaner.scan_ms))).font(theme::mono(11.5)).color(pal.faint));
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(total > 0 || items > 0, |ui| {
                    if w::button_sized(ui, &pal, w::Kind::Primary, Some(Icon::Sparkles), "Sweep now", 40.0).clicked() {
                        clean = true;
                    }
                });
                if w::button_sized(ui, &pal, w::Kind::Secondary, Some(Icon::Refresh), "Preview again", 40.0).clicked() {
                    again = true;
                }
            });
        });
        if clean {
            if self.settings.confirm_clean {
                self.cleaner.confirm = true;
            } else {
                self.start_clean();
            }
        }
        if again {
            self.start_scan();
            return;
        }
        ui.add_space(14.0);
        if self.cleaner.results.is_empty() {
            return;
        }
        w::section(ui, &pal, "What was found");
        let max = self.cleaner.results.iter().map(|r| r.bytes).max().unwrap_or(1).max(1);
        let since = motion::since_shown(ui.ctx(), Id::new("results-list"));
        let results = self.cleaner.results.clone();
        w::card_with(ui, &pal, egui::Margin::symmetric(6, 4), |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            for (k, rs) in results.iter().enumerate() {
                let r = self.cleaner.rules[rs.rule].clone();
                let a = motion::stagger(since, k);
                let open = self.cleaner.expanded.contains(&rs.rule);
                ui.scope(|ui| {
                    ui.set_opacity(a);
                    let (rect, resp) = crate::pages::row_frame(ui, &pal, 52.0);
                    let p = ui.painter();
                    if k > 0 {
                        p.hline((rect.left() + 10.0)..=(rect.right() - 10.0), rect.top(), Stroke::new(1.0, pal.border));
                    }
                    let tile = Rect::from_center_size(pos2(rect.left() + 26.0, rect.center().y), vec2(32.0, 32.0));
                    w::paint_icon_tile(p, tile, r.group.icon(), pal.accent);
                    p.text(pos2(tile.right() + 12.0, rect.center().y - 9.0), Align2::LEFT_CENTER, &r.app, theme::semibold(13.5), pal.text);
                    p.text(pos2(tile.right() + 12.0, rect.center().y + 9.0), Align2::LEFT_CENTER, &r.name, FontId::proportional(12.5), pal.dim);
                    if rect.width() > 520.0 {
                        let bar = Rect::from_min_size(pos2(rect.right() - 300.0, rect.center().y - 2.0), vec2(130.0, 4.0));
                        let f = motion::ease_out((since - k as f32 * 0.03) / 0.6) * (rs.bytes as f32 / max as f32);
                        w::paint_bar(p, &pal, bar, f, pal.accent);
                    }
                    p.text(pos2(rect.right() - 40.0, rect.center().y - 9.0), Align2::RIGHT_CENTER, w::fmt_bytes(rs.bytes), theme::display(13.0), pal.text);
                    p.text(pos2(rect.right() - 40.0, rect.center().y + 9.0), Align2::RIGHT_CENTER, format!("{} items", w::fmt_count(rs.count())), theme::mono(11.0), pal.faint);
                    let ot = motion::toggle(ui.ctx(), Id::new(("res-open", rs.rule)), open, motion::MEDIUM);
                    let cc = pos2(rect.right() - 18.0, rect.center().y);
                    let ang = (1.0 - ot) * -std::f32::consts::FRAC_PI_2;
                    let rot = |x: f32, y: f32| cc + vec2(x * ang.cos() - y * ang.sin(), x * ang.sin() + y * ang.cos());
                    if !rs.files.is_empty() {
                        p.line_segment([rot(-4.0, -2.0), rot(0.0, 2.0)], Stroke::new(1.5, pal.faint));
                        p.line_segment([rot(0.0, 2.0), rot(4.0, -2.0)], Stroke::new(1.5, pal.faint));
                    }
                    if resp.clicked() && !rs.files.is_empty() {
                        if open {
                            self.cleaner.expanded.remove(&rs.rule);
                        } else {
                            self.cleaner.expanded.insert(rs.rule);
                        }
                    }
                    if ot > 0.01 {
                        let show = rs.files.len().min(40);
                        let h = (show as f32 * 21.0 + if rs.files.len() > show { 24.0 } else { 8.0 }) * ot;
                        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
                        let p = ui.painter_at(area);
                        let font = theme::mono(11.0);
                        for (j, f) in rs.files.iter().take(show).enumerate() {
                            let y = area.top() + j as f32 * 21.0 + 10.0;
                            let path = w::elide(&p, &f.path.to_string_lossy(), &font, area.width() - 190.0);
                            p.text(pos2(area.left() + 58.0, y), Align2::LEFT_CENTER, path, font.clone(), pal.dim);
                            p.text(pos2(area.right() - 40.0, y), Align2::RIGHT_CENTER, w::fmt_bytes(f.size), font.clone(), pal.faint);
                        }
                        if rs.files.len() > show {
                            p.text(pos2(area.left() + 58.0, area.top() + show as f32 * 21.0 + 10.0), Align2::LEFT_CENTER, format!("and {} more", w::fmt_count((rs.files.len() - show) as u64)), font, pal.faint);
                        }
                    }
                });
            }
        });
    }

    /// The confirmation before cleaning.
    pub fn clean_confirm(&mut self, ctx: &egui::Context) {
        let pal = self.pal;
        let total = self.cleaner.found_bytes();
        let items = self.cleaner.found_items();
        let mut running: Vec<String> = Vec::new();
        let mut cautions: Vec<String> = Vec::new();
        for rs in &self.cleaner.results {
            let r = &self.cleaner.rules[rs.rule];
            if let Some(p) = &r.process {
                if self.cleaner.running.contains(&p.to_lowercase()) && !running.contains(&r.app) {
                    running.push(r.app.clone());
                }
            }
            if let Some(c) = &r.caution {
                cautions.push(format!("{} {}: {}", r.app, r.name.to_lowercase(), c));
            }
        }
        let mut close = false;
        let mut go = false;
        let mut dont_ask = !self.settings.confirm_clean;
        let (_, backdrop) = w::modal(ctx, &pal, "clean-confirm", 440.0, |ui| {
            if w::dialog_header(ui, &pal, "Sweep these files?", "They are deleted, not moved to the Recycle Bin.") {
                close = true;
            }
            ui.add_space(12.0);
            egui::Frame::new().fill(pal.control).stroke(Stroke::new(1.0, pal.border_hi)).corner_radius(R_CONTROL).inner_margin(14).show(ui, |ui| {
                ui.set_width(ui.available_width());
                big_bytes(ui, &pal, total as f64, 28.0);
                ui.label(RichText::new(format!("{} items in {} areas", w::fmt_count(items), self.cleaner.results.len())).font(theme::mono(11.5)).color(pal.dim));
            });
            if !running.is_empty() {
                ui.add_space(10.0);
                note(ui, &pal, Icon::Alert, pal.amber, &format!("{} {} open. Files in use will be skipped.", running.join(", "), if running.len() == 1 { "is" } else { "are" }));
            }
            for c in cautions.iter().take(4) {
                ui.add_space(6.0);
                note(ui, &pal, Icon::Info, pal.blue, c);
            }
            ui.add_space(12.0);
            w::checkbox(ui, &pal, &mut dont_ask, "Don't ask me again");
            ui.add_space(12.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w::primary(ui, &pal, Some(Icon::Sparkles), "Sweep now").clicked() {
                    go = true;
                }
                if w::secondary(ui, &pal, None, "Cancel").clicked() {
                    close = true;
                }
            });
        });
        if self.settings.confirm_clean == dont_ask {
            self.settings.confirm_clean = !dont_ask;
            self.dirty_settings = true;
        }
        if go {
            self.start_clean();
        } else if close || backdrop {
            self.cleaner.confirm = false;
        }
    }
}

/// A tinted note with an icon.
pub fn note(ui: &mut Ui, pal: &Palette, icon: Icon, color: egui::Color32, text: &str) {
    egui::Frame::new().fill(color.gamma_multiply(0.07)).stroke(Stroke::new(1.0, color.gamma_multiply(0.28))).corner_radius(R_CONTROL).inner_margin(egui::Margin::symmetric(12, 9)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            icons::show(ui, icon, 15.0, color);
            ui.add(egui::Label::new(RichText::new(text).size(12.5).color(pal.text)).wrap());
        });
    });
}
