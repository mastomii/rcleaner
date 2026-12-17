//! Settings: appearance, cleaning behaviour, your own folders, registry backups and about.
//!
//! One panel of groups divided by hairlines. Each group is a two-column form row: a narrow left
//! column names the group and explains it in a line, the controls sit on the right.

use egui::{vec2, RichText, Sense, Stroke, Ui};

use crate::app::App;
use crate::icons::Icon;
use crate::store::{self, ThemeChoice};
use crate::theme;
use crate::widgets::{self as w, ToastKind};

/// Width of the left (name and explanation) column of a group.
const LABEL_W: f32 = 210.0;

/// A full-width hairline.
fn hairline(ui: &mut Ui, pal: &theme::Palette) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, pal.border));
}

/// A hairline between two controls inside the right column.
fn divider(ui: &mut Ui, pal: &theme::Palette) {
    ui.add_space(10.0);
    hairline(ui, pal);
    ui.add_space(10.0);
}

/// One form group: name and one-line explanation on the left, controls on the right.
fn group(ui: &mut Ui, pal: &theme::Palette, title: &str, desc: &str, last: bool, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(20, 18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(LABEL_W, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(LABEL_W);
                    ui.label(RichText::new(title).font(theme::semibold(13.5)).color(pal.text));
                    let _ = desc;
                });
                ui.add_space(28.0);
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    add(ui);
                });
            });
        });
    if !last {
        hairline(ui, pal);
    }
}

impl App {
    pub fn page_settings(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        crate::pages::body(ui, "settings", |ui| {
            let ctx = ui.ctx().clone();
            w::page_title(ui, &pal, "Settings", "Make Rusty Cleaner work the way you like.");
            ui.add_space(16.0);
            let width = ui.available_width().min(980.0);
            ui.set_max_width(width);

            let mut rebuild = false;
            w::card_with(ui, &pal, egui::Margin::ZERO, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;

                group(ui, &pal, "Appearance", "How the app looks.", false, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new("Theme").size(13.5).color(pal.text));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let sel = match self.settings.theme {
                                ThemeChoice::Light => 0,
                                ThemeChoice::Dark => 1,
                                ThemeChoice::System => 2,
                            };
                            if let Some(i) = w::segmented(ui, &pal, "theme", &["Light", "Dark", "System"], sel) {
                                self.settings.theme = [ThemeChoice::Light, ThemeChoice::Dark, ThemeChoice::System][i];
                                self.dirty_settings = true;
                            }
                        });
                    });
                });

                group(ui, &pal, "Sweeping", "What gets removed, and when you are asked.", false, |ui| {
                    let mut ch = false;
                    ch |= w::switch_row(ui, &pal, "Keep recent Windows temp files", "Only files older than 24 hours are removed.", &mut self.settings.temp_24h);
                    divider(ui, &pal);
                    ch |= w::switch_row(ui, &pal, "Ask before sweeping", "", &mut self.settings.confirm_clean);
                    divider(ui, &pal);
                    ch |= w::switch_row(ui, &pal, "Hide apps that aren't installed", "", &mut self.settings.hide_missing_apps);
                    if ch {
                        self.dirty_settings = true;
                    }
                });

                group(ui, &pal, "Your folders", "Add places to clean, and places to leave alone.", false, |ui| {
                    ui.label(RichText::new("Also sweep").size(13.5).color(pal.text));
                    ui.add_space(6.0);
                    rebuild |= folder_list(ui, &pal, &mut self.settings.include, "include", true);
                    divider(ui, &pal);
                    ui.label(RichText::new("Never touch").size(13.5).color(pal.text));
                    ui.add_space(6.0);
                    rebuild |= folder_list(ui, &pal, &mut self.settings.exclude, "exclude", false);
                });

                group(ui, &pal, "Leftovers", "Safety net for registry fixes.", false, |ui| {
                    if w::switch_row(ui, &pal, "Back up before removing", "Saved as a .reg file you can double-click to undo.", &mut self.settings.reg_backup) {
                        self.dirty_settings = true;
                    }
                    ui.add_space(10.0);
                    if w::secondary(ui, &pal, Some(Icon::Folder), "Open backups folder").clicked() {
                        let d = store::backup_dir();
                        let _ = std::fs::create_dir_all(&d);
                        crate::sys::open_path(&d);
                    }
                });

                group(ui, &pal, "Permissions", "What this session is allowed to touch.", false, |ui| {
                    ui.horizontal(|ui| {
                        w::icon_tile(ui, Icon::Shield, 34.0, if self.admin { pal.green } else { pal.amber });
                        ui.vertical(|ui| {
                            ui.label(RichText::new(if self.admin { "Running as administrator" } else { "Running as a standard user" }).size(13.5).color(pal.text));
                            ui.label(RichText::new(if self.admin { "Every area is within reach." } else { "Windows Temp, logs, update files and machine-wide registry entries are skipped." }).size(12.0).color(pal.faint));
                        });
                        if !self.admin {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if w::secondary(ui, &pal, Some(Icon::Shield), "Restart as administrator").clicked() {
                                    self.save_settings();
                                    if crate::sys::relaunch_as_admin() {
                                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                    } else {
                                        self.toast(&ctx, ToastKind::Error, "Windows did not allow the restart.");
                                    }
                                }
                            });
                        }
                    });
                });

                group(ui, &pal, "About", "Version and where your data lives.", true, |ui| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                        crate::fx::paint_mark(ui.painter(), &pal, r, ui.input(|i| i.time));
                        ui.vertical(|ui| {
                            ui.label(RichText::new(format!("Rusty Cleaner {}", env!("CARGO_PKG_VERSION"))).font(theme::semibold(14.0)).color(pal.text));
                            ui.label(RichText::new(format!("{} · data in {}", self.winver, store::data_dir().display())).font(theme::mono(11.5)).color(pal.faint));
                        });
                    });
                });
            });
            if rebuild {
                self.save_settings();
                self.rebuild_rules();
                self.toast(&ctx, ToastKind::Success, "Folder list updated.");
            }
        });
    }
}

/// An editable list of folders with add/remove. Returns true when it changed.
fn folder_list(ui: &mut Ui, pal: &theme::Palette, list: &mut Vec<String>, id: &str, guard_roots: bool) -> bool {
    let mut changed = false;
    let mut remove = None;
    for (i, f) in list.iter().enumerate() {
        ui.horizontal(|ui| {
            crate::icons::show(ui, Icon::Folder, 15.0, pal.accent);
            ui.label(RichText::new(f).font(theme::mono(12.0)).color(pal.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w::small_icon(ui, pal, Icon::Close, "Remove").clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        list.remove(i);
        changed = true;
    }
    if w::button_sized(ui, pal, w::Kind::Ghost, Some(Icon::Plus), "Add folder", 30.0).on_hover_text(format!("Add to {}", id)).clicked() {
        if let Some(p) = rfd::FileDialog::new().pick_folder() {
            let s = p.to_string_lossy().to_string();
            if guard_roots && !crate::rules::safe_root(&p) {
                // refuse drive roots and top-level folders: too easy to wipe something important
            } else if !list.contains(&s) {
                list.push(s);
                changed = true;
            }
        }
    }
    changed
}
