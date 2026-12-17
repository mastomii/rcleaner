//! Startup apps and installed programs.
//!
//! Both pages share one composition: a title row, a one-panel summary strip of the figures that
//! matter, and a single panel of dense rows divided by hairlines. Names are Inter, everything
//! measured (commands, versions, sizes, dates) is mono.

use egui::{pos2, vec2, Align2, Color32, FontId, Id, Rect, RichText, Sense, Stroke, Ui};

use crate::app::{App, ProgSort};
use crate::fx;
use crate::icons::Icon;
use crate::motion;
use crate::theme::{self, Palette, R_CONTROL, R_SMALL};
use crate::widgets::{self as w, ToastKind};

/// Placeholder rows with a soft shimmer while a list loads.
pub fn skeleton(ui: &mut Ui, pal: &Palette, rows: usize) {
    let t = ui.input(|i| i.time) as f32;
    for k in 0..rows {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
        let p = ui.painter();
        let pulse = 0.5 + 0.5 * (t * 3.0 - k as f32 * 0.5).sin();
        let c = motion::mix(pal.hover, pal.active, pulse);
        p.rect_filled(Rect::from_center_size(pos2(rect.left() + 26.0, rect.center().y), vec2(32.0, 32.0)), R_CONTROL, c);
        p.rect_filled(Rect::from_min_size(pos2(rect.left() + 54.0, rect.center().y - 12.0), vec2(180.0 + (k * 37 % 90) as f32, 10.0)), R_SMALL, c);
        p.rect_filled(Rect::from_min_size(pos2(rect.left() + 54.0, rect.center().y + 4.0), vec2(280.0 - (k * 53 % 110) as f32, 8.0)), R_SMALL, c.gamma_multiply(0.7));
    }
    ui.ctx().request_repaint();
}

/// The app's own icon when its file has one; otherwise a quiet tile with its first letter.
fn app_tile(ui: &Ui, pal: &Palette, rect: Rect, name: &str, icon: Option<&str>) {
    if let Some(tex) = icon.and_then(|p| crate::appicon::get(ui.ctx(), p)) {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(tex.id(), rect.shrink(2.0), uv, egui::Color32::WHITE);
        return;
    }
    let ch = name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
    ui.painter().rect(rect, R_CONTROL, pal.control, Stroke::new(1.0, pal.border), egui::StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, ch, theme::semibold(14.0), pal.dim);
}

/// The hairline under a row, inset from the panel edge.
fn row_rule(ui: &Ui, pal: &Palette, rect: Rect) {
    ui.painter().hline((rect.left() + 10.0)..=(rect.right() - 10.0), rect.bottom(), Stroke::new(1.0, pal.border));
}

/// A summary strip of big mono figures: `(label, number, unit, colour)` per column.
fn figures(ui: &mut Ui, pal: &Palette, cells: &[(&str, String, &str, Color32)]) {
    crate::pages::strip(ui, pal, cells.len(), 76.0, |ui, i| {
        let (label, number, unit, color) = &cells[i];
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(RichText::new(*label).size(11.5).color(pal.faint));
        fx::readout(ui, pal, number, unit, 22.0, *color);
    });
}

fn program_matches(p: &crate::programs::Program, q: &str) -> bool {
    q.is_empty() || p.name.to_lowercase().contains(q) || p.publisher.to_lowercase().contains(q)
}

impl App {
    pub fn page_startup(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        if self.startup.items.is_none() && self.startup.loading.is_none() {
            self.reload_startup();
        }
        crate::pages::body(ui, "startup", |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| w::page_title(ui, &pal, "Autostart", "Everything that starts on its own: apps at sign-in, scheduled tasks and background services. Fewer means a faster start."));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if w::icon_button(ui, &pal, Icon::Refresh, "Reload").clicked() {
                        self.reload_startup();
                    }
                });
            });
            ui.add_space(14.0);
            let show_win = self.startup.show_windows;
            let q = self.startup.filter.trim().to_lowercase();
            let n_apps = self.startup.items.as_ref().map(|v| v.len());
            let n_tasks = self.startup.tasks.as_ref().map(|v| v.iter().filter(|t| show_win || !t.windows).count());
            let n_svc = self.startup.services.as_ref().map(|v| v.iter().filter(|s| show_win || !s.windows).count());
            let label = |name: &str, n: Option<usize>| match n {
                Some(n) => format!("{name}  {n}"),
                None => name.to_string(),
            };
            let tabs = [label("Apps", n_apps), label("Scheduled tasks", n_tasks), label("Services", n_svc)];
            ui.horizontal(|ui| {
                let refs: Vec<&str> = tabs.iter().map(|s| s.as_str()).collect();
                if let Some(t) = w::segmented(ui, &pal, "autostart-tab", &refs, self.startup.tab) {
                    self.startup.tab = t;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.startup.tab > 0 {
                        let mut v = self.startup.show_windows;
                        if w::switch(ui, &pal, &mut v).clicked() {
                            self.startup.show_windows = v;
                        }
                        ui.label(RichText::new("Show Windows items").size(12.5).color(pal.dim));
                        ui.add_space(12.0);
                    }
                    w::search_field(ui, &pal, &mut self.startup.filter, "Filter", 220.0, "autostart-filter");
                });
            });
            ui.add_space(12.0);
            match self.startup.tab {
                1 => self.startup_tasks(ui, &q),
                2 => self.startup_services(ui, &q),
                _ => self.startup_apps(ui, &q),
            }
        });
    }

    fn startup_apps(&mut self, ui: &mut Ui, q: &str) {
        let pal = self.pal;
        let Some(items) = self.startup.items.clone() else {
            skeleton(ui, &pal, 6);
            return;
        };
        if items.is_empty() {
            w::empty_state(ui, &pal, Icon::Rocket, "Nothing starts with Windows", "Your sign-in is as light as it gets.", None);
            return;
        }
        let on = items.iter().filter(|i| i.enabled).count();
        let broken = items.iter().filter(|i| !i.target_exists).count();
        figures(
            ui,
            &pal,
            &[
                ("On", on.to_string(), "", pal.accent),
                ("Off", (items.len() - on).to_string(), "", pal.dim),
                ("Broken", broken.to_string(), "", if broken > 0 { pal.red } else { pal.faint }),
            ],
        );
        ui.add_space(12.0);
        let shown: Vec<usize> = (0..items.len()).filter(|&k| q.is_empty() || items[k].name.to_lowercase().contains(q) || items[k].command.to_lowercase().contains(q)).collect();
        if shown.is_empty() {
            w::empty_state(ui, &pal, Icon::Search, "No matches", "Try another name.", None);
            return;
        }
        let since = motion::since_shown(ui.ctx(), Id::new("startup-list")).min(self.startup.since as f32 + 99.0);
        let mut toggle: Option<(usize, bool)> = None;
        let mut reveal: Option<usize> = None;
        let mut delete: Option<usize> = None;
        w::card_with(ui, &pal, egui::Margin::symmetric(6, 4), |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            for (row, &k) in shown.iter().enumerate() {
                let it = &items[k];
                let a = motion::stagger(since, row);
                ui.scope(|ui| {
                    ui.set_opacity(a);
                    let (rect, _) = crate::pages::row_frame(ui, &pal, 54.0);
                    if row + 1 < shown.len() {
                        row_rule(ui, &pal, rect);
                    }
                    let icon = it.target.as_ref().filter(|_| it.target_exists).map(|t| t.to_string_lossy().to_string());
                    app_tile(ui, &pal, Rect::from_center_size(pos2(rect.left() + 26.0, rect.center().y), vec2(32.0, 32.0)), &it.name, icon.as_deref());
                    let p = ui.painter();
                    let x = rect.left() + 52.0;
                    let wdt = rect.width() - 400.0;
                    let name_col = if it.enabled { pal.text } else { pal.dim };
                    p.text(pos2(x, rect.center().y - 9.0), Align2::LEFT_CENTER, w::elide(p, &it.name, &theme::semibold(13.5), wdt), theme::semibold(13.5), name_col);
                    p.text(pos2(x, rect.center().y + 10.0), Align2::LEFT_CENTER, w::elide(p, &it.command, &theme::mono(11.0), wdt), theme::mono(11.0), pal.faint);
                    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(rect.right() - 360.0, rect.top()), pos2(rect.right() - 10.0, rect.bottom()))).layout(egui::Layout::right_to_left(egui::Align::Center)));
                    let locked = it.location.needs_admin() && !self.admin;
                    cui.add_enabled_ui(!locked, |ui| {
                        if it.location.can_toggle() {
                            let mut v = it.enabled;
                            let r = w::switch(ui, &pal, &mut v);
                            if r.clicked() {
                                toggle = Some((k, v));
                            }
                            if locked {
                                r.on_disabled_hover_text("Machine-wide entry: needs administrator rights.");
                            }
                        } else {
                            ui.add_space(36.0);
                        }
                        ui.add_space(6.0);
                        if w::small_icon(ui, &pal, Icon::Trash, "Remove from autostart").clicked() {
                            delete = Some(k);
                        }
                    });
                    if it.target.is_some() && w::small_icon(&mut cui, &pal, Icon::Folder, "Show in File Explorer").clicked() {
                        reveal = Some(k);
                    }
                    cui.add_space(6.0);
                    if !it.target_exists {
                        w::status_pill(&mut cui, "File missing", pal.red);
                    }
                    w::badge(&mut cui, it.location.label(), pal.dim, pal.hover, Some(pal.border), None);
                });
            }
        });
        if let Some((k, v)) = toggle {
            match crate::startup::set_enabled(&items[k], v) {
                Ok(()) => {
                    if let Some(list) = self.startup.items.as_mut() {
                        list[k].enabled = v;
                    }
                    let ctx = ui.ctx().clone();
                    self.toast(&ctx, ToastKind::Success, format!("{} will {}start with Windows.", items[k].name, if v { "" } else { "no longer " }));
                }
                Err(e) => {
                    let ctx = ui.ctx().clone();
                    self.toast(&ctx, ToastKind::Error, e);
                }
            }
        }
        if let Some(k) = reveal {
            if let Some(t) = &items[k].target {
                crate::sys::reveal_in_explorer(t);
            }
        }
        if let Some(k) = delete {
            self.startup.confirm_delete = Some(k);
        }
    }

    fn startup_tasks(&mut self, ui: &mut Ui, q: &str) {
        let pal = self.pal;
        let Some(all) = self.startup.tasks.clone() else {
            skeleton(ui, &pal, 6);
            return;
        };
        let show_win = self.startup.show_windows;
        let list: Vec<usize> = (0..all.len()).filter(|&k| show_win || !all[k].windows).collect();
        let on = list.iter().filter(|&&k| all[k].enabled).count();
        let at_start = list.iter().filter(|&&k| all[k].enabled && all[k].at_start()).count();
        let broken = list.iter().filter(|&&k| !all[k].target_exists).count();
        figures(
            ui,
            &pal,
            &[
                ("On", on.to_string(), "", pal.accent),
                ("At sign-in or start-up", at_start.to_string(), "", pal.text),
                ("Off", (list.len() - on).to_string(), "", pal.dim),
                ("Broken", broken.to_string(), "", if broken > 0 { pal.red } else { pal.faint }),
            ],
        );
        ui.add_space(12.0);
        let shown: Vec<usize> = list
            .into_iter()
            .filter(|&k| q.is_empty() || all[k].path.to_lowercase().contains(q) || all[k].command.to_lowercase().contains(q) || all[k].author.to_lowercase().contains(q))
            .collect();
        if shown.is_empty() {
            let (title, sub) = if q.is_empty() { ("No scheduled tasks", "Turn on Show Windows items to see the ones Windows uses.") } else { ("No matches", "Try another name.") };
            w::empty_state(ui, &pal, Icon::Clock, title, sub, None);
            return;
        }
        let since = motion::since_shown(ui.ctx(), Id::new(("tasks-list", show_win)));
        let mut toggle: Option<(usize, bool)> = None;
        let mut reveal: Option<usize> = None;
        let mut delete: Option<usize> = None;
        w::card_with(ui, &pal, egui::Margin::symmetric(6, 4), |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            for (row, &k) in shown.iter().enumerate() {
                let it = &all[k];
                ui.scope(|ui| {
                    ui.set_opacity(motion::stagger(since, row));
                    let (rect, _) = crate::pages::row_frame(ui, &pal, 54.0);
                    if row + 1 < shown.len() {
                        row_rule(ui, &pal, rect);
                    }
                    let icon = it.target.as_ref().filter(|_| it.target_exists).map(|t| t.to_string_lossy().to_string());
                    app_tile(ui, &pal, Rect::from_center_size(pos2(rect.left() + 26.0, rect.center().y), vec2(32.0, 32.0)), &it.name, icon.as_deref());
                    let p = ui.painter();
                    let x = rect.left() + 52.0;
                    let wdt = rect.width() - 460.0;
                    let title = if it.folder.is_empty() { it.name.clone() } else { format!("{}  ·  {}", it.name, it.folder) };
                    let sub = if it.command.is_empty() { it.author.clone() } else { it.command.clone() };
                    p.text(pos2(x, rect.center().y - 9.0), Align2::LEFT_CENTER, w::elide(p, &title, &theme::semibold(13.5), wdt), theme::semibold(13.5), if it.enabled { pal.text } else { pal.dim });
                    p.text(pos2(x, rect.center().y + 10.0), Align2::LEFT_CENTER, w::elide(p, &sub, &theme::mono(11.0), wdt), theme::mono(11.0), pal.faint);
                    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(rect.right() - 420.0, rect.top()), pos2(rect.right() - 10.0, rect.bottom()))).layout(egui::Layout::right_to_left(egui::Align::Center)));
                    let locked = !it.mine && !self.admin;
                    cui.add_enabled_ui(!locked, |ui| {
                        let mut v = it.enabled;
                        let r = w::switch(ui, &pal, &mut v);
                        if r.clicked() {
                            toggle = Some((k, v));
                        }
                        if locked {
                            r.on_disabled_hover_text("Runs as another account or as Windows: needs administrator rights.");
                        }
                        ui.add_space(6.0);
                        if w::small_icon(ui, &pal, Icon::Trash, "Delete this task").clicked() {
                            delete = Some(k);
                        }
                    });
                    if it.target.is_some() && w::small_icon(&mut cui, &pal, Icon::Folder, "Show in File Explorer").clicked() {
                        reveal = Some(k);
                    }
                    cui.add_space(6.0);
                    if !it.target_exists {
                        w::status_pill(&mut cui, "File missing", pal.red);
                    }
                    let trig = it.trigger_text();
                    if it.at_start() {
                        w::badge(&mut cui, &trig, pal.accent, pal.accent_soft, None, None);
                    } else {
                        w::badge(&mut cui, &trig, pal.dim, pal.hover, Some(pal.border), None);
                    }
                    if it.windows {
                        cui.add_space(4.0);
                        w::badge(&mut cui, "Windows", pal.faint, pal.hover, None, None);
                    }
                })
                .response
                .on_hover_text(if it.description.is_empty() { it.path.clone() } else { format!("{}\n{}", it.path, it.description) });
            }
        });
        if let Some((k, v)) = toggle {
            let ctx = ui.ctx().clone();
            match crate::tasks::set_enabled(&all[k], v) {
                Ok(()) => {
                    if let Some(list) = self.startup.tasks.as_mut() {
                        list[k].enabled = v;
                    }
                    self.toast(&ctx, ToastKind::Success, format!("{} is {}.", all[k].name, if v { "on" } else { "off" }));
                }
                Err(e) => self.toast(&ctx, ToastKind::Error, e),
            }
        }
        if let Some(k) = reveal {
            if let Some(t) = &all[k].target {
                crate::sys::reveal_in_explorer(t);
            }
        }
        if let Some(k) = delete {
            self.startup.confirm_task = Some(all[k].path.clone());
        }
    }

    fn startup_services(&mut self, ui: &mut Ui, q: &str) {
        let pal = self.pal;
        let Some(all) = self.startup.services.clone() else {
            skeleton(ui, &pal, 6);
            return;
        };
        let show_win = self.startup.show_windows;
        let list: Vec<usize> = (0..all.len()).filter(|&k| show_win || !all[k].windows).collect();
        let auto = list.iter().filter(|&&k| all[k].mode.starts_with_windows()).count();
        let running = list.iter().filter(|&&k| all[k].running).count();
        let disabled = list.iter().filter(|&&k| all[k].mode == crate::services::StartMode::Disabled).count();
        figures(
            ui,
            &pal,
            &[
                ("Start with Windows", auto.to_string(), "", pal.accent),
                ("Running now", running.to_string(), "", pal.text),
                ("Disabled", disabled.to_string(), "", pal.dim),
            ],
        );
        ui.add_space(12.0);
        if !self.admin {
            crate::pages::cleaner::note(ui, &pal, Icon::Shield, pal.amber, "Changing how a service starts needs administrator rights. Use Settings → Restart as administrator.");
            ui.add_space(10.0);
        }
        let shown: Vec<usize> = list
            .into_iter()
            .filter(|&k| q.is_empty() || all[k].display.to_lowercase().contains(q) || all[k].name.to_lowercase().contains(q) || all[k].command.to_lowercase().contains(q))
            .collect();
        if shown.is_empty() {
            w::empty_state(ui, &pal, Icon::Cpu, if q.is_empty() { "No services" } else { "No matches" }, "", None);
            return;
        }
        let since = motion::since_shown(ui.ctx(), Id::new(("services-list", show_win)));
        let mut change: Option<(usize, crate::services::StartMode)> = None;
        let mut reveal: Option<usize> = None;
        let options: Vec<(crate::services::StartMode, String)> = crate::services::StartMode::CHOICES.iter().map(|m| (*m, m.label().to_string())).collect();
        w::card_with(ui, &pal, egui::Margin::symmetric(6, 4), |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            for (row, &k) in shown.iter().enumerate() {
                let it = &all[k];
                ui.scope(|ui| {
                    ui.set_opacity(motion::stagger(since, row));
                    let (rect, _) = crate::pages::row_frame(ui, &pal, 54.0);
                    if row + 1 < shown.len() {
                        row_rule(ui, &pal, rect);
                    }
                    let icon = it.target.as_ref().filter(|_| it.target_exists).map(|t| t.to_string_lossy().to_string());
                    app_tile(ui, &pal, Rect::from_center_size(pos2(rect.left() + 26.0, rect.center().y), vec2(32.0, 32.0)), &it.display, icon.as_deref());
                    let p = ui.painter();
                    let x = rect.left() + 52.0;
                    let wdt = rect.width() - 470.0;
                    let off = it.mode == crate::services::StartMode::Disabled;
                    p.text(pos2(x, rect.center().y - 9.0), Align2::LEFT_CENTER, w::elide(p, &it.display, &theme::semibold(13.5), wdt), theme::semibold(13.5), if off { pal.dim } else { pal.text });
                    p.text(pos2(x, rect.center().y + 10.0), Align2::LEFT_CENTER, w::elide(p, &format!("{}  ·  {}", it.name, it.command), &theme::mono(11.0), wdt), theme::mono(11.0), pal.faint);
                    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(rect.right() - 430.0, rect.top()), pos2(rect.right() - 10.0, rect.bottom()))).layout(egui::Layout::right_to_left(egui::Align::Center)));
                    let locked = !self.admin || it.mode == crate::services::StartMode::Early;
                    cui.add_enabled_ui(!locked, |ui| {
                        let mut m = it.mode;
                        if it.mode == crate::services::StartMode::Early {
                            w::badge(ui, it.mode.label(), pal.dim, pal.hover, Some(pal.border), None);
                        } else if w::select(ui, &format!("svc-mode-{}", it.name), &mut m, &options, 170.0) && m != it.mode {
                            change = Some((k, m));
                        }
                    });
                    if it.target.is_some() && w::small_icon(&mut cui, &pal, Icon::Folder, "Show in File Explorer").clicked() {
                        reveal = Some(k);
                    }
                    cui.add_space(6.0);
                    if !it.target_exists {
                        w::status_pill(&mut cui, "File missing", pal.red);
                    }
                    if it.running {
                        w::status_pill(&mut cui, "Running", pal.green);
                    } else {
                        w::badge(&mut cui, "Stopped", pal.faint, pal.hover, None, None);
                    }
                    if it.windows {
                        cui.add_space(4.0);
                        w::badge(&mut cui, "Windows", pal.faint, pal.hover, None, None);
                    }
                })
                .response
                .on_hover_text(if it.description.is_empty() { it.name.clone() } else { it.description.clone() });
            }
        });
        if let Some((k, m)) = change {
            let ctx = ui.ctx().clone();
            match crate::services::set_mode(&all[k], m) {
                Ok(()) => {
                    if let Some(list) = self.startup.services.as_mut() {
                        list[k].mode = m;
                    }
                    self.toast(&ctx, ToastKind::Success, format!("{} now starts: {}.", all[k].display, m.label().to_lowercase()));
                }
                Err(e) => self.toast(&ctx, ToastKind::Error, e),
            }
        }
        if let Some(k) = reveal {
            if let Some(t) = &all[k].target {
                crate::sys::reveal_in_explorer(t);
            }
        }
    }

    pub fn startup_confirm(&mut self, ctx: &egui::Context) {
        self.startup_task_confirm(ctx);
        let pal = self.pal;
        let Some(k) = self.startup.confirm_delete else { return };
        let Some(item) = self.startup.items.as_ref().and_then(|v| v.get(k)).cloned() else {
            self.startup.confirm_delete = None;
            return;
        };
        let mut close = false;
        let mut go = false;
        let (_, bd) = w::modal(ctx, &pal, "startup-del", 420.0, |ui| {
            if w::dialog_header(ui, &pal, &format!("Remove {}?", item.name), "It will no longer be listed or start with Windows. The app itself stays installed.") {
                close = true;
            }
            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w::danger(ui, &pal, Some(Icon::Trash), "Remove").clicked() {
                    go = true;
                }
                if w::secondary(ui, &pal, None, "Cancel").clicked() {
                    close = true;
                }
            });
        });
        if go {
            match crate::startup::delete(&item) {
                Ok(()) => {
                    if let Some(v) = self.startup.items.as_mut() {
                        v.remove(k);
                    }
                    self.toast(ctx, ToastKind::Success, format!("{} removed from autostart.", item.name));
                }
                Err(e) => self.toast(ctx, ToastKind::Error, e),
            }
            self.startup.confirm_delete = None;
        } else if close || bd {
            self.startup.confirm_delete = None;
        }
    }

    fn startup_task_confirm(&mut self, ctx: &egui::Context) {
        let pal = self.pal;
        let Some(path) = self.startup.confirm_task.clone() else { return };
        let Some(task) = self.startup.tasks.as_ref().and_then(|v| v.iter().find(|t| t.path == path)).cloned() else {
            self.startup.confirm_task = None;
            return;
        };
        let mut close = false;
        let mut go = false;
        let (_, bd) = w::modal(ctx, &pal, "task-del", 440.0, |ui| {
            let sub = if task.windows {
                "This task belongs to Windows. Turning it off is safer than deleting it, and a deleted task cannot be brought back here."
            } else {
                "The task is removed from the Task Scheduler and cannot be brought back here. Turning it off keeps it, just in case."
            };
            if w::dialog_header(ui, &pal, &format!("Delete {}?", task.name), sub) {
                close = true;
            }
            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w::danger(ui, &pal, Some(Icon::Trash), "Delete task").clicked() {
                    go = true;
                }
                if w::secondary(ui, &pal, None, "Cancel").clicked() {
                    close = true;
                }
            });
        });
        if go {
            match crate::tasks::delete(&task) {
                Ok(()) => {
                    if let Some(v) = self.startup.tasks.as_mut() {
                        v.retain(|t| t.path != path);
                    }
                    self.toast(ctx, ToastKind::Success, format!("{} deleted.", task.name));
                }
                Err(e) => self.toast(ctx, ToastKind::Error, e),
            }
            self.startup.confirm_task = None;
        } else if close || bd {
            self.startup.confirm_task = None;
        }
    }

    pub fn page_programs(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        if self.programs.items.is_none() && self.programs.loading.is_none() {
            self.programs.loading = Some(crate::app::load_async(crate::programs::list));
        }
        crate::pages::body(ui, "programs", |ui| {
            w::page_title(ui, &pal, "Apps", "Everything installed on this PC. Uninstall what you no longer use.");
            ui.add_space(14.0);
            let Some(items) = self.programs.items.clone() else {
                skeleton(ui, &pal, 8);
                return;
            };
            let total: u64 = items.iter().map(|p| p.size).sum();
            let (total_n, total_u) = w::bytes_parts(total);
            let shown = {
                let q = self.programs.search.to_lowercase();
                items.iter().filter(|p| program_matches(p, &q)).count()
            };
            figures(
                ui,
                &pal,
                &[
                    ("Installed", items.len().to_string(), "", pal.text),
                    ("Disk used", total_n, total_u, pal.text),
                    ("Shown", shown.to_string(), "", if shown == items.len() { pal.dim } else { pal.accent }),
                ],
            );
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let mut s = std::mem::take(&mut self.programs.search);
                w::search_field(ui, &pal, &mut s, "Search apps or publishers", 320.0, "prog");
                self.programs.search = s;
                ui.add_space(8.0);
                let sel = match self.programs.sort {
                    ProgSort::Name => 0,
                    ProgSort::Size => 1,
                    ProgSort::Date => 2,
                };
                if let Some(i) = w::segmented(ui, &pal, "prog-sort", &["Name", "Size", "Installed"], sel) {
                    self.programs.sort = [ProgSort::Name, ProgSort::Size, ProgSort::Date][i];
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if w::icon_button(ui, &pal, Icon::Refresh, "Reload").clicked() {
                        self.programs.items = None;
                        self.programs.loading = Some(crate::app::load_async(crate::programs::list));
                    }
                });
            });
            ui.add_space(10.0);
            let q = self.programs.search.to_lowercase();
            let mut list: Vec<(usize, &crate::programs::Program)> = items.iter().enumerate().filter(|(_, p)| program_matches(p, &q)).collect();
            match self.programs.sort {
                ProgSort::Name => {}
                ProgSort::Size => list.sort_by(|a, b| b.1.size.cmp(&a.1.size)),
                ProgSort::Date => list.sort_by(|a, b| b.1.install_date.cmp(&a.1.install_date)),
            }
            if list.is_empty() {
                w::empty_state(ui, &pal, Icon::Search, "No matches", "Try another name or publisher.", None);
                return;
            }
            let max = list.iter().map(|(_, p)| p.size).max().unwrap_or(1).max(1);
            let since = motion::since_shown(ui.ctx(), Id::new(("prog-list", self.programs.sort as u8)));
            let mut uninstall: Option<usize> = None;
            let count = list.len();
            w::card_with(ui, &pal, egui::Margin::symmetric(6, 4), |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                for (k, (idx, p)) in list.iter().enumerate() {
                    let a = motion::stagger(since, k);
                    ui.scope(|ui| {
                        ui.set_opacity(a);
                        let (rect, _) = crate::pages::row_frame(ui, &pal, 52.0);
                        if k + 1 < count {
                            row_rule(ui, &pal, rect);
                        }
                        app_tile(ui, &pal, Rect::from_center_size(pos2(rect.left() + 26.0, rect.center().y), vec2(32.0, 32.0)), &p.name, p.icon.as_deref());
                        let pa = ui.painter();
                        let x = rect.left() + 52.0;
                        let wdt = rect.width() - 420.0;
                        pa.text(pos2(x, rect.center().y - 9.0), Align2::LEFT_CENTER, w::elide(pa, &p.name, &theme::semibold(13.5), wdt), theme::semibold(13.5), pal.text);
                        // publisher in Inter, version in mono right after it
                        let ver = pa.layout_no_wrap(p.version.clone(), theme::mono(11.0), pal.faint);
                        let ver_w = if p.version.is_empty() { 0.0 } else { ver.size().x + 12.0 };
                        let pub_txt = w::elide(pa, &p.publisher, &FontId::proportional(12.0), (wdt - ver_w).max(40.0));
                        let pub_w = if pub_txt.is_empty() { 0.0 } else { pa.layout_no_wrap(pub_txt.clone(), FontId::proportional(12.0), pal.faint).size().x };
                        let sub_y = rect.center().y + 9.0;
                        pa.text(pos2(x, sub_y), Align2::LEFT_CENTER, pub_txt, FontId::proportional(12.0), pal.faint);
                        if !p.version.is_empty() {
                            let vx = x + pub_w + if pub_w > 0.0 { 12.0 } else { 0.0 };
                            pa.galley(pos2(vx, sub_y - ver.size().y / 2.0), ver, pal.faint);
                        }
                        let sx = rect.right() - 250.0;
                        if p.size > 0 {
                            pa.text(pos2(sx, rect.center().y - 8.0), Align2::RIGHT_CENTER, w::fmt_bytes(p.size), theme::mono(12.0), pal.text);
                            let bar = Rect::from_min_size(pos2(sx - 80.0, rect.center().y + 7.0), vec2(80.0, 3.0));
                            w::paint_bar(pa, &pal, bar, p.size as f32 / max as f32, pal.accent2);
                        }
                        pa.text(pos2(sx + 90.0, rect.center().y), Align2::RIGHT_CENTER, if p.install_date.is_empty() { "—".to_string() } else { p.install_date.clone() }, theme::mono(11.5), pal.faint);
                        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(rect.right() - 140.0, rect.top()), pos2(rect.right() - 10.0, rect.bottom()))).layout(egui::Layout::right_to_left(egui::Align::Center)));
                        if w::button_sized(&mut cui, &pal, w::Kind::Secondary, None, "Uninstall", 28.0).clicked() {
                            uninstall = Some(*idx);
                        }
                        if let Some(loc) = &p.location {
                            if !loc.is_empty() && w::small_icon(&mut cui, &pal, Icon::Folder, "Open install folder").clicked() {
                                crate::sys::open_path(std::path::Path::new(loc));
                            }
                        }
                    });
                }
            });
            if let Some(i) = uninstall {
                self.programs.confirm = Some(i);
            }
        });
    }

    pub fn programs_confirm(&mut self, ctx: &egui::Context) {
        let pal = self.pal;
        let Some(i) = self.programs.confirm else { return };
        let Some(p) = self.programs.items.as_ref().and_then(|v| v.get(i)).cloned() else {
            self.programs.confirm = None;
            return;
        };
        let mut close = false;
        let mut go = false;
        let (_, bd) = w::modal(ctx, &pal, "prog-un", 420.0, |ui| {
            if w::dialog_header(ui, &pal, &format!("Uninstall {}?", p.name), "Its own uninstaller opens. When it closes, the search for what it left behind starts.") {
                close = true;
            }
            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w::danger(ui, &pal, Some(Icon::Trash), "Uninstall").clicked() {
                    go = true;
                }
                if w::secondary(ui, &pal, None, "Cancel").clicked() {
                    close = true;
                }
            });
        });
        if go {
            let others = self.programs.items.clone().unwrap_or_default();
            let job = crate::deepclean::start(p.clone(), others);
            self.programs.deep = Some(crate::app::DeepState { program: p, job, traces: None, picked: Vec::new(), removing: None });
            self.programs.confirm = None;
        } else if close || bd {
            self.programs.confirm = None;
        }
    }

    fn reload_programs(&mut self) {
        self.programs.items = None;
        self.programs.loading = Some(crate::app::load_async(crate::programs::list));
    }

    /// The deep uninstall in flight: waiting on the uninstaller, then the leftovers to pick from.
    pub fn programs_deep(&mut self, ctx: &egui::Context) {
        use crate::deepclean as dc;
        use std::sync::atomic::Ordering::SeqCst;
        let pal = self.pal;
        let Some(mut d) = self.programs.deep.take() else { return };
        let name = d.program.name.clone();

        if let Some(rep) = d.removing.as_ref().and_then(|s| s.lock().unwrap().take()) {
            let failed = rep.failed.len();
            if rep.removed > 0 {
                self.add_event(crate::store::Event {
                    at_ms: w::now_ms(),
                    kind: crate::store::EventKind::Files,
                    bytes: rep.bytes,
                    items: rep.removed,
                    failed: failed as u64,
                    ms: 0,
                    details: vec![(name.clone(), rep.bytes)],
                });
            }
            if failed == 0 {
                self.toast(ctx, ToastKind::Success, format!("Removed {} leftover{} of {name}.", rep.removed, if rep.removed == 1 { "" } else { "s" }));
            } else {
                let hint = if self.admin { "they may be in use" } else { "restart as administrator to remove those" };
                self.toast(ctx, ToastKind::Error, format!("Removed {} leftovers of {name}; {failed} stayed, {hint}.", rep.removed));
            }
            self.reload_programs();
            return;
        }

        let stage = d.job.stage.load(SeqCst);
        if stage == dc::FAILED {
            let e = d.job.error.lock().unwrap().take().unwrap_or_default();
            self.toast(ctx, ToastKind::Error, format!("Could not start the uninstaller: {e}"));
            return;
        }
        if stage == dc::DONE && d.traces.is_none() {
            let found = d.job.result.lock().unwrap().take().unwrap_or_default();
            self.reload_programs();
            if found.is_empty() {
                self.toast(ctx, ToastKind::Success, format!("{name} left nothing behind."));
                return;
            }
            d.picked = found.iter().map(|t| t.sure).collect();
            if self.launch.action.starts_with("deepall:") {
                let chosen: Vec<dc::Trace> = found.iter().filter(|t| t.sure).cloned().collect();
                let dir = crate::store::backup_dir();
                d.removing = Some(crate::app::load_async(move || dc::remove(&chosen, &dir)));
            }
            d.traces = Some(found);
        }

        let mut close = false;
        if d.removing.is_some() {
            w::modal(ctx, &pal, "prog-deep-rm", 360.0, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(16.0).color(pal.accent));
                    ui.label(RichText::new("Removing").size(13.5).color(pal.text));
                });
            });
        } else if let Some(traces) = &d.traces {
            let mut remove = false;
            let picked = &mut d.picked;
            w::modal(ctx, &pal, "prog-deep-res", 620.0, |ui| {
                if w::dialog_header(ui, &pal, &format!("Left behind by {name}"), "Ticked items are certain. Files go to the Recycle Bin, registry entries are backed up first.") {
                    close = true;
                }
                ui.add_space(12.0);
                egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (i, t) in traces.iter().enumerate() {
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
                        if i > 0 {
                            ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, pal.border));
                        }
                        let full = match &t.value {
                            Some(v) => format!("{}  \u{2192}  {}", t.path, v),
                            None => t.path.clone(),
                        };
                        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(rect.left() + 2.0, rect.top()), pos2(rect.left() + 26.0, rect.bottom()))).layout(egui::Layout::left_to_right(egui::Align::Center)));
                        w::checkbox(&mut cui, &pal, &mut picked[i], "");
                        let pa = ui.painter();
                        pa.text(pos2(rect.left() + 34.0, rect.center().y), Align2::LEFT_CENTER, t.kind.label(), FontId::proportional(11.5), pal.faint);
                        let size_w = if t.size > 0 { 78.0 } else { 0.0 };
                        let font = FontId::proportional(12.5);
                        let room = rect.width() - 134.0 - size_w - 8.0;
                        pa.text(pos2(rect.left() + 134.0, rect.center().y), Align2::LEFT_CENTER, w::elide(pa, &full, &font, room), font, if picked[i] { pal.text } else { pal.dim });
                        if t.size > 0 {
                            pa.text(pos2(rect.right() - 6.0, rect.center().y), Align2::RIGHT_CENTER, w::fmt_bytes(t.size), theme::mono(12.0), pal.dim);
                        }
                        resp.on_hover_text(full);
                    }
                });
                ui.add_space(14.0);
                let n = picked.iter().filter(|p| **p).count();
                let bytes: u64 = traces.iter().zip(picked.iter()).filter(|(_, p)| **p).map(|(t, _)| t.size).sum();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{n} of {} selected, {}", traces.len(), w::fmt_bytes(bytes))).size(12.5).color(pal.dim));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if w::danger(ui, &pal, Some(Icon::Trash), "Remove selected").clicked() && n > 0 {
                            remove = true;
                        }
                        if w::secondary(ui, &pal, None, "Keep all").clicked() {
                            close = true;
                        }
                    });
                });
            });
            if remove {
                let chosen: Vec<dc::Trace> = traces.iter().zip(d.picked.iter()).filter(|(_, p)| **p).map(|(t, _)| t.clone()).collect();
                let dir = crate::store::backup_dir();
                d.removing = Some(crate::app::load_async(move || dc::remove(&chosen, &dir)));
            }
        } else {
            let (mut look, mut stop) = (false, false);
            let note = match stage {
                dc::STILL_THERE => "Its uninstaller closed, but the app still looks installed.",
                dc::SCANNING | dc::DONE => "Looking for what it left behind.",
                _ => "Finish the steps in its uninstaller. The search for leftovers starts when it closes.",
            };
            w::modal(ctx, &pal, "prog-deep-wait", 440.0, |ui| {
                if w::dialog_header(ui, &pal, &format!("Uninstalling {name}"), note) && stage < dc::SCANNING {
                    stop = true;
                }
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if stage != dc::STILL_THERE {
                        ui.add(egui::Spinner::new().size(16.0).color(pal.accent));
                    }
                    if stage < dc::SCANNING {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if w::secondary(ui, &pal, Some(Icon::Search), if stage == dc::STILL_THERE { "Look anyway" } else { "Look now" }).clicked() {
                                look = true;
                            }
                            if w::ghost(ui, &pal, None, if stage == dc::STILL_THERE { "Close" } else { "Stop waiting" }).clicked() {
                                stop = true;
                            }
                        });
                    }
                });
            });
            if look {
                d.job.look_now.store(true, SeqCst);
            }
            if stop {
                d.job.cancel.store(true, SeqCst);
                close = true;
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(150));
        if !close {
            self.programs.deep = Some(d);
        }
    }
}
