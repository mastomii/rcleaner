//! Overview: a health check in one place. Smart scan looks for junk and registry issues at
//! once; the instrument strip below reads out disk, memory and what has been cleaned so far.

use std::sync::atomic::Ordering::SeqCst;

use egui::{vec2, Id, RichText, Sense, Ui};

use crate::app::{App, CleanPhase, Page, RegPhase};
use crate::fx::{self, Mode};
use crate::icons::{self, Icon};
use crate::motion;
use crate::pages::Hero;
use crate::store::EventKind;
use crate::theme::{self, Palette, R_CONTROL};
use crate::widgets as w;

impl App {
    /// 0..100: fewer junk bytes and registry issues → higher.
    pub fn health_score(&self) -> Option<u32> {
        let have_clean = matches!(self.cleaner.phase, CleanPhase::Results);
        let have_reg = matches!(self.reg.phase, RegPhase::Results);
        if !have_clean && !have_reg {
            return None;
        }
        let junk_mb = self.cleaner.found_bytes() as f64 / 1_048_576.0;
        let mut s = 100.0 - (junk_mb / 200.0).min(45.0);
        if have_reg {
            s -= (self.reg.issues.len() as f64 / 12.0).min(25.0);
        }
        Some(s.clamp(0.0, 100.0).round() as u32)
    }

    pub fn page_overview(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        crate::pages::body(ui, "overview", |ui| {
            let ctx = ui.ctx().clone();
            let t = ctx.input(|i| i.time);
            let scanning_clean = matches!(self.cleaner.phase, CleanPhase::Scanning { .. });
            let scanning_reg = matches!(self.reg.phase, RegPhase::Scanning { .. });
            let cleaning = matches!(self.cleaner.phase, CleanPhase::Cleaning { .. });
            let cleaned = matches!(self.cleaner.phase, CleanPhase::Done(_));
            let busy = scanning_clean || scanning_reg;
            let score = self.health_score();
            let last = self.history.iter().find(|e| e.kind == EventKind::Clean).map(|e| w::ago(e.at_ms));
            let hero = if busy {
                Hero::busy(Mode::Scan, None, "sweeping")
            } else if cleaning {
                Hero::busy(Mode::Clean, None, "sweeping")
            } else if cleaned {
                Hero::done("clean")
            } else if let Some(s) = score {
                let h = Hero::value(s.to_string(), s as f32 / 100.0, "health");
                if s >= 80 {
                    h
                } else {
                    h.tint(if s >= 55 { pal.amber } else { pal.red })
                }
            } else {
                Hero::idle(Icon::Bolt, "ready")
            };
            let mut action: Option<&str> = None;
            crate::pages::hero(ui, &pal, "overview", 268.0, hero, |ui| {
                    let pal = pal.block();
                ui.add_space(10.0);
                if busy {
                    fx::shimmer(ui, "Quick sweep running…", theme::display(14.0), pal.dim, pal.accent);
                    ui.add_space(8.0);
                    let (junk, files) = match &self.cleaner.phase {
                        CleanPhase::Scanning { job, .. } => (job.bytes.load(SeqCst), job.files.load(SeqCst)),
                        _ => (self.cleaner.found_bytes(), self.cleaner.found_items()),
                    };
                    let issues = match &self.reg.phase {
                        RegPhase::Scanning { job, .. } => job.found.load(SeqCst),
                        _ => self.reg.issues.len() as u64,
                    };
                    let shown = motion::chase(&ctx, Id::new("ov-junk"), junk as f64, 7.0);
                    crate::pages::cleaner::big_bytes(ui, &pal, shown, 46.0);
                    ui.label(RichText::new("of clutter found so far").size(12.5).color(pal.faint));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        step(ui, &pal, "Clutter", &format!("{} files", w::fmt_count(files)), scanning_clean, t);
                        ui.add_space(22.0);
                        step(ui, &pal, "Leftovers", &format!("{} found", w::fmt_count(issues)), scanning_reg, t);
                    });
                    ui.add_space(14.0);
                    let (pr, _) = ui.allocate_exact_size(vec2(ui.available_width().min(420.0), 8.0), Sense::hover());
                    fx::seg_progress(ui.painter(), &pal, pr, -1.0, t);
                } else if cleaning {
                    fx::shimmer(ui, "Sweeping…", theme::display(14.0), pal.dim, pal.accent);
                    ui.add_space(8.0);
                    headline(ui, &pal, "Clearing the clutter");
                    ui.add_space(4.0);
                    ui.add_space(16.0);
                    if w::button_sized(ui, &pal, w::Kind::Secondary, Some(Icon::Sparkles), "Watch progress", 38.0).clicked() {
                        action = Some("custom");
                    }
                } else if let Some(s) = score {
                    let verdict = if s >= 90 { "Looking great" } else if s >= 70 { "A sweep will help" } else { "Time for a sweep" };
                    ui.add_space(8.0);
                    headline(ui, &pal, verdict);
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        finding(ui, &pal, Icon::Sparkles, "Clutter", &w::fmt_bytes(self.cleaner.found_bytes()));
                        finding(ui, &pal, Icon::Registry, "Leftovers", &format!("{} found", self.reg.issues.len()));
                    });
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        let has_junk = !self.cleaner.results.is_empty();
                        ui.add_enabled_ui(has_junk, |ui| {
                            if w::button_sized(ui, &pal, w::Kind::Primary, Some(Icon::Sparkles), "Sweep clutter", 38.0).clicked() {
                                action = Some("clean");
                            }
                        });
                        ui.add_enabled_ui(!self.reg.issues.is_empty(), |ui| {
                            if w::button_sized(ui, &pal, w::Kind::Secondary, Some(Icon::Registry), "Review leftovers", 38.0).clicked() {
                                action = Some("reg");
                            }
                        });
                        if w::button_sized(ui, &pal, w::Kind::Ghost, Some(Icon::Refresh), "Sweep again", 38.0).clicked() {
                            action = Some("smart");
                        }
                    });
                } else {
                    ui.add_space(8.0);
                    headline(ui, &pal, if cleaned { "Nothing to sweep" } else { "Let's check your PC" });
                    ui.add_space(4.0);
                    ui.label(RichText::new("Checks for clutter and registry leftovers. Nothing is removed until you say so.").size(13.5).color(pal.dim));
                    ui.add_space(20.0);
                    ui.horizontal(|ui| {
                        if w::button_sized(ui, &pal, w::Kind::Primary, Some(Icon::Bolt), if cleaned { "Sweep again" } else { "Start quick sweep" }, 40.0).clicked() {
                            action = Some("smart");
                        }
                        if w::button_sized(ui, &pal, w::Kind::Secondary, Some(Icon::Sparkles), "Choose areas", 40.0).clicked() {
                            action = Some("custom");
                        }
                    });
                }
            });
            match action {
                Some("smart") => self.smart_scan(),
                Some("custom") => {
                    self.page = Page::Cleaner;
                    self.on_enter(Page::Cleaner);
                }
                Some("reg") => self.page = Page::Registry,
                Some("clean") => {
                    self.page = Page::Cleaner;
                    if self.settings.confirm_clean {
                        self.cleaner.confirm = true;
                    } else {
                        self.start_clean();
                    }
                }
                _ => {}
            }
            ui.add_space(14.0);
            self.overview_strip(ui, last);
            ui.add_space(14.0);
            self.overview_activity(ui);
        });
    }

    /// Disk, memory and cleaning totals as one instrument strip.
    fn overview_strip(&mut self, ui: &mut Ui, last: Option<String>) {
        let pal = self.pal;
        let sys_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).to_uppercase();
        let drive = self.disk.drives.iter().find(|d| d.root.to_uppercase().starts_with(&sys_drive)).cloned();
        let cleans = self.history.iter().filter(|e| e.kind == EventKind::Clean).count();
        let freed_all: u64 = self.history.iter().filter(|e| e.kind == EventKind::Clean).map(|e| e.bytes).sum();
        let (ram_total, ram_free) = self.ram;
        let mut go_disk = false;
        crate::pages::strip(ui, &pal, 4, 116.0, |ui, i| match i {
            0 => {
                let (used, total) = drive.as_ref().map(|d| (d.total.saturating_sub(d.free), d.total)).unwrap_or((0, 1));
                let frac = used as f32 / total.max(1) as f32;
                stat(ui, &pal, Icon::HardDrive, &format!("Drive {}", sys_drive), &format!("{:.0}%", frac * 100.0), Some(frac), &format!("{} free", w::fmt_bytes(drive.as_ref().map(|d| d.free).unwrap_or(0))));
                if ui.interact(ui.max_rect(), Id::new("disk-stat"), Sense::click()).on_hover_text("Open the space map").clicked() {
                    go_disk = true;
                }
            }
            1 => {
                let used = ram_total.saturating_sub(ram_free);
                let frac = used as f32 / ram_total.max(1) as f32;
                stat(ui, &pal, Icon::Cpu, "Memory in use", &format!("{:.0}%", frac * 100.0), Some(frac), &format!("{} of {}", w::fmt_bytes(used), w::fmt_bytes(ram_total)));
            }
            2 => stat(ui, &pal, Icon::Sparkles, "Freed so far", &w::fmt_bytes(freed_all), None, ""),
            _ => stat(ui, &pal, Icon::Clock, "Last sweep", last.as_deref().unwrap_or("Never"), None, &format!("{} {} so far", cleans, if cleans == 1 { "sweep" } else { "sweeps" })),
        });
        if go_disk {
            self.page = Page::Disk;
            self.on_enter(Page::Disk);
        }
    }

    fn overview_activity(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let cleans: Vec<_> = self.history.iter().filter(|e| e.kind == EventKind::Clean).take(24).collect();
        w::section(ui, &pal, "Recent activity");
        if self.history.is_empty() {
            w::card(ui, &pal, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    w::icon_tile(ui, Icon::History, 34.0, pal.faint);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new("Nothing yet").font(theme::semibold(13.5)).color(pal.text));
                        ui.label(RichText::new("What you sweep and remove shows up here.").size(12.5).color(pal.dim));
                    });
                });
            });
            return;
        }
        let since = motion::since_shown(ui.ctx(), Id::new("ov-act"));
        w::card(ui, &pal, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    let (chart, _) = ui.allocate_exact_size(vec2(280.0, 88.0), Sense::hover());
                    let vals: Vec<f64> = cleans.iter().rev().map(|e| e.bytes as f64).collect();
                    fx::bar_chart(ui.painter(), &pal, chart, &vals, since, vals.len().checked_sub(1));
                });
                ui.add_space(22.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for (k, e) in self.history.iter().take(4).enumerate() {
                        ui.horizontal(|ui| {
                            ui.set_opacity(motion::stagger(since, k));
                            let (r, _) = ui.allocate_exact_size(vec2(8.0, 22.0), Sense::hover());
                            ui.painter().rect_filled(egui::Rect::from_center_size(r.center(), vec2(5.0, 5.0)), 1.0, if k == 0 { pal.accent } else { pal.border_hi });
                            ui.label(RichText::new(e.kind.label()).size(13.0).color(pal.text));
                            ui.label(RichText::new(if e.bytes > 0 { w::fmt_bytes(e.bytes) } else { format!("{} items", e.items) }).font(theme::mono(12.0)).color(pal.accent));
                            ui.label(RichText::new(w::ago(e.at_ms)).font(theme::mono(11.0)).color(pal.faint));
                        });
                    }
                });
            });
        });
    }
}

/// The hero's headline.
fn headline(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.label(RichText::new(text).font(theme::display(24.0)).color(pal.text));
}

/// One part of the smart scan: a loader while it runs, a tick once it is through.
fn step(ui: &mut Ui, pal: &Palette, label: &str, value: &str, active: bool, t: f64) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
        if active {
            fx::matrix_loader(ui.painter(), r.shrink(1.0), t, pal.accent, fx::cell_off(pal));
        } else {
            icons::paint(ui.painter(), r, Icon::Check, pal.green);
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(RichText::new(label).size(11.5).color(pal.faint));
            ui.label(RichText::new(value).font(theme::display(13.0)).color(pal.text));
        });
    });
}

/// A finding from the last scan: what it is and how much.
fn finding(ui: &mut Ui, pal: &Palette, icon: Icon, label: &str, value: &str) {
    egui::Frame::new().fill(pal.control).stroke(egui::Stroke::new(1.0, pal.border_hi)).corner_radius(R_CONTROL).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.horizontal(|ui| {
            icons::show(ui, icon, 14.0, pal.accent);
            ui.label(RichText::new(label).size(12.5).color(pal.dim));
            ui.label(RichText::new(value).font(theme::display(12.5)).color(pal.text));
        });
    });
}

/// One column of the instrument strip: what it measures, the reading, an optional fill bar and
/// a line of detail.
fn stat(ui: &mut Ui, pal: &Palette, icon: Icon, label: &str, value: &str, frac: Option<f32>, sub: &str) {
    ui.spacing_mut().item_spacing.y = 5.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        w::icon_tile(ui, icon, 24.0, theme::pick(label.len() as u32));
        ui.label(RichText::new(label).size(12.0).color(pal.dim));
    });
    ui.label(RichText::new(value).font(theme::display(22.0)).color(pal.text));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
    if let Some(f) = frac {
        let shown = motion::glide(ui.ctx(), Id::new(("stat", label)), f);
        let col = if f > 0.9 { pal.red } else if f > 0.75 { pal.amber } else { pal.accent };
        w::paint_bar(ui.painter(), pal, r, shown, col);
    }
    if !sub.is_empty() {
        ui.label(RichText::new(sub).font(theme::mono(11.0)).color(pal.faint));
    }
}
