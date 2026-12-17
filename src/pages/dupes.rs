//! Duplicate finder: identical files (same content, not just the same name).
//!
//! One scope panel (folders, size floor, the primary action) sits on top. While a search runs a
//! hero shows the stage and progress. Results are a hero with the total that could be freed, an
//! action bar, and one panel of groups divided by hairlines, each with its copies as dense rows.

use std::path::PathBuf;
use std::sync::atomic::Ordering::SeqCst;

use egui::{pos2, vec2, Align2, Id, Rect, RichText, Sense, Stroke, Ui};

use crate::app::App;
use crate::dupes::Stage;
use crate::fx;
use crate::icons::{self, Icon};
use crate::motion;
use crate::store::{Event, EventKind};
use crate::theme;
use crate::widgets::{self as w, ToastKind};

/// A padded band inside a zero-margin panel.
fn band<R>(ui: &mut Ui, v: i8, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(14, v))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A full-width hairline between bands.
fn hairline(ui: &mut Ui, pal: &theme::Palette) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, pal.border));
}

impl App {
    pub fn page_dupes(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        crate::pages::body(ui, "dupes", |ui| {
            let ctx = ui.ctx().clone();
            let t = ctx.input(|i| i.time);
            w::page_title(ui, &pal, "Copies", "Find identical copies of files and keep just one.");
            ui.add_space(14.0);
            let busy = self.dupes.job.is_some();
            // where to look: one panel, folders on top, the size floor and the primary action below
            w::card_with(ui, &pal, egui::Margin::ZERO, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_enabled_ui(!busy, |ui| {
                    let mut remove: Option<usize> = None;
                    band(ui, 12, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Look in").font(theme::semibold(13.5)).color(pal.text));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if w::button_sized(ui, &pal, w::Kind::Ghost, Some(Icon::Plus), "Add folder", 28.0).clicked() {
                                    if let Some(f) = rfd::FileDialog::new().set_title("Add a folder to search").pick_folder() {
                                        if !self.dupes.roots.contains(&f) {
                                            self.dupes.roots.push(f);
                                        }
                                    }
                                }
                            });
                        });
                        ui.add_space(4.0);
                        if self.dupes.roots.is_empty() {
                            ui.label(RichText::new("No folders yet. Add one to search.").size(12.5).color(pal.faint));
                        }
                        for (i, r) in self.dupes.roots.iter().enumerate() {
                            let (rect, _) = crate::pages::row_frame(ui, &pal, 28.0);
                            let cy = rect.center().y;
                            let p = ui.painter();
                            icons::paint(p, Rect::from_center_size(pos2(rect.left() + 14.0, cy), vec2(14.0, 14.0)), Icon::Folder, pal.accent);
                            let label = w::elide(p, &r.to_string_lossy(), &theme::mono(12.0), rect.width() - 80.0);
                            p.text(pos2(rect.left() + 30.0, cy), Align2::LEFT_CENTER, label, theme::mono(12.0), pal.text);
                            let cr = Rect::from_center_size(pos2(rect.right() - 14.0, cy), vec2(20.0, 20.0));
                            let c = ui.interact(cr, Id::new(("root-x", i)), Sense::click());
                            let hot = motion::hover(ui, &c);
                            ui.painter().rect_filled(cr, theme::R_SMALL, pal.active.gamma_multiply(hot));
                            icons::paint(ui.painter(), cr.shrink(5.0), Icon::Close, pal.dim);
                            if c.clicked() {
                                remove = Some(i);
                            }
                        }
                    });
                    if let Some(i) = remove {
                        self.dupes.roots.remove(i);
                    }
                    hairline(ui, &pal);
                    band(ui, 12, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Ignore files smaller than").size(12.5).color(pal.dim));
                            let opts: Vec<(u64, String)> = [(1, "1 KB"), (100, "100 KB"), (512, "512 KB"), (1024, "1 MB"), (10240, "10 MB"), (102400, "100 MB")].iter().map(|(v, l)| (*v, l.to_string())).collect();
                            if w::select(ui, "dupe-min", &mut self.dupes.min_kb, &opts, 110.0) {
                                self.dirty_settings = true;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.add_enabled_ui(!self.dupes.roots.is_empty(), |ui| {
                                    if w::button_sized(ui, &pal, w::Kind::Primary, Some(Icon::Search), "Find copies", 36.0).clicked() {
                                        self.start_dupes();
                                    }
                                });
                            });
                        });
                    });
                });
            });
            ui.add_space(16.0);
            if let Some((job, _)) = &self.dupes.job {
                let job = job.clone();
                let stage = job.stage.lock().map(|s| *s).unwrap_or(Stage::Listing);
                let (label, ring, frac) = match stage {
                    Stage::Listing => ("Listing files…", "listing", -1.0),
                    Stage::Comparing => ("Comparing sizes and samples…", "comparing", job.hashed.load(SeqCst) as f32 / job.candidates.load(SeqCst).max(1) as f32),
                    Stage::Hashing => ("Checking contents…", "hashing", job.bytes_hashed.load(SeqCst) as f32 / job.bytes_to_hash.load(SeqCst).max(1) as f32),
                    Stage::Done => ("Finishing…", "finishing", 1.0),
                };
                let hero = crate::pages::Hero::busy(fx::Mode::Scan, if frac < 0.0 { None } else { Some(frac.clamp(0.0, 1.0)) }, ring);
                crate::pages::hero(ui, &pal, "dupes", 200.0, hero, |ui| {
                    let pal = pal.block();
                    fx::shimmer(ui, label, theme::semibold(15.0), pal.dim, pal.accent);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        for (i, (name, st)) in [("List", Stage::Listing), ("Compare", Stage::Comparing), ("Verify", Stage::Hashing)].iter().enumerate() {
                            let order = |s: Stage| match s {
                                Stage::Listing => 0,
                                Stage::Comparing => 1,
                                Stage::Hashing => 2,
                                Stage::Done => 3,
                            };
                            let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                            if order(stage) == order(*st) {
                                fx::matrix_loader(ui.painter(), r, t, pal.accent, fx::cell_off(&pal));
                            } else if order(stage) > order(*st) {
                                icons::paint(ui.painter(), r, Icon::Check, pal.green);
                            } else {
                                ui.painter().rect_filled(Rect::from_center_size(r.center(), vec2(5.0, 5.0)), 1.0, fx::cell_off(&pal));
                            }
                            ui.label(RichText::new(*name).font(theme::mono(12.0)).color(pal.dim));
                            if i < 2 {
                                ui.add_space(10.0);
                            }
                        }
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        crate::pages::metric(ui, &pal, "Files", &w::fmt_count(job.files.load(SeqCst)));
                        ui.add_space(18.0);
                        crate::pages::metric(ui, &pal, "Same size", &w::fmt_count(job.candidates.load(SeqCst)));
                    });
                    ui.add_space(8.0);
                    let (pr, _) = ui.allocate_exact_size(vec2(ui.available_width().min(440.0), 14.0), Sense::hover());
                    fx::seg_progress(ui.painter(), &pal, pr, if frac < 0.0 { -1.0 } else { motion::glide(&ctx, Id::new("dupe-frac"), frac) }, t);
                    let cur = job.current.lock().map(|c| c.clone()).unwrap_or_default();
                    let cw = ui.available_width().min(440.0);
                    ui.label(RichText::new(w::elide(ui.painter(), &cur, &theme::mono(11.5), cw)).font(theme::mono(11.5)).color(pal.faint));
                    ui.add_space(6.0);
                    if w::secondary(ui, &pal, Some(Icon::Stop), "Stop").clicked() {
                        job.cancel.store(true, SeqCst);
                    }
                });
                ctx.request_repaint();
                return;
            }
            let Some(rep) = self.dupes.report.clone() else {
                w::empty_state(ui, &pal, Icon::Copy, "Nothing searched yet", "", None);
                return;
            };
            if rep.groups.is_empty() {
                let mut detail = format!("Checked {} files.", w::fmt_count(rep.files_scanned));
                if rep.skipped_vm_files + rep.skipped_blank > 0 {
                    detail.push_str(&format!(" Left out {} virtual machine and empty-space files on purpose.", w::fmt_count(rep.skipped_vm_files + rep.skipped_blank)));
                }
                w::empty_state(ui, &pal, Icon::ShieldCheck, if rep.cancelled { "Search stopped" } else { "No copies" }, &detail, None);
                return;
            }
            let wasted: u64 = rep.groups.iter().map(|g| g.wasted()).sum();
            let marked_bytes: u64 = rep.groups.iter().map(|g| g.size * g.files.iter().filter(|f| self.dupes.marked.contains(&f.path)).count() as u64).sum();
            // the result: what could be freed, with the ring showing how much of it is selected
            let sel_frac = if wasted > 0 { (marked_bytes as f32 / wasted as f32).clamp(0.0, 1.0) } else { 0.0 };
            let hero = crate::pages::Hero::value(rep.groups.len().to_string(), sel_frac, "groups");
            crate::pages::hero(ui, &pal, "dupes-found", 170.0, hero, |ui| {
                    let pal = pal.block();
                ui.label(RichText::new("Could be freed").size(13.0).color(pal.dim));
                ui.add_space(4.0);
                crate::pages::cleaner::big_bytes(ui, &pal, wasted as f64, 44.0);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    crate::pages::metric(ui, &pal, "Files checked", &w::fmt_count(rep.files_scanned));
                    ui.add_space(18.0);
                    crate::pages::metric(ui, &pal, "Took", &w::fmt_secs(rep.elapsed_ms));
                    ui.add_space(18.0);
                    crate::pages::metric(ui, &pal, "Selected", &format!("{} · {}", self.dupes.marked.len(), w::fmt_bytes(marked_bytes)));
                });
            });
            ui.add_space(12.0);
            {
                let mut left_out = Vec::new();
                if rep.skipped_vm_files > 0 {
                    left_out.push(format!("{} virtual machine files", w::fmt_count(rep.skipped_vm_files)));
                }
                if rep.skipped_blank > 0 {
                    left_out.push(format!("{} files that hold only empty space", w::fmt_count(rep.skipped_blank)));
                }
                let numbered = rep.groups.iter().filter(|g| g.numbered_set).count();
                if !left_out.is_empty() {
                    crate::pages::cleaner::note(ui, &pal, Icon::ShieldCheck, pal.green, &format!("Left out {}: they can match byte for byte, yet each is a needed part of something larger.", left_out.join(" and ")));
                    ui.add_space(8.0);
                }
                if numbered > 0 {
                    crate::pages::cleaner::note(ui, &pal, Icon::Alert, pal.amber, &format!("{} {} numbered parts in one folder. They may be pieces of one file, so they are never selected for you. Check before removing.", numbered, if numbered == 1 { "group looks like" } else { "groups look like" }));
                    ui.add_space(8.0);
                }
            }
            // actions: helpers on the left, the one destructive step on the right
            ui.horizontal(|ui| {
                if w::secondary(ui, &pal, Some(Icon::Sparkles), "Keep newest, select the rest").clicked() {
                    self.dupes.marked.clear();
                    // Numbered sets are likely pieces of one whole: the person picks those by hand.
                    for g in rep.groups.iter().filter(|g| !g.numbered_set) {
                        for f in g.files.iter().skip(1) {
                            self.dupes.marked.insert(f.path.clone());
                        }
                    }
                }
                if w::ghost(ui, &pal, None, "Clear").clicked() {
                    self.dupes.marked.clear();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(!self.dupes.marked.is_empty(), |ui| {
                        if w::danger(ui, &pal, Some(Icon::Trash), &format!("Recycle {} ({})", self.dupes.marked.len(), w::fmt_bytes(marked_bytes))).clicked() {
                            self.dupes.confirm = true;
                        }
                    });
                });
            });
            ui.add_space(12.0);
            // the groups: one panel, hairline between groups, copies as dense rows
            let since = motion::since_shown(ui.ctx(), Id::new("dupe-list"));
            w::card_with(ui, &pal, egui::Margin::ZERO, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                for (k, g) in rep.groups.iter().take(200).enumerate() {
                    if k > 0 {
                        hairline(ui, &pal);
                    }
                    let a = motion::stagger(since, k);
                    ui.scope(|ui| {
                        ui.set_opacity(a);
                        egui::Frame::new().inner_margin(egui::Margin::symmetric(6, 6)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            // header: tile, name, copies and size, what this group frees
                            let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                            let cy = hr.center().y;
                            let name = g.files.first().and_then(|f| f.path.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                            let p = ui.painter();
                            w::paint_icon_tile(p, Rect::from_center_size(pos2(hr.left() + 18.0, cy), vec2(22.0, 22.0)), Icon::Copy, pal.accent2);
                            let gn = p.layout_no_wrap(name, theme::semibold(13.5), pal.text);
                            let nx = hr.left() + 36.0;
                            let nw = gn.size().x.min(hr.width() * 0.45);
                            p.galley(pos2(nx, cy - gn.size().y / 2.0), gn, pal.text);
                            let meta = p.layout_no_wrap(format!("{} copies · {} each", g.files.len(), w::fmt_bytes(g.size)), theme::mono(11.5), pal.faint);
                            let mx = nx + nw + 12.0;
                            let mw = meta.size().x;
                            p.galley(pos2(mx, cy - meta.size().y / 2.0), meta, pal.faint);
                            if g.numbered_set {
                                w::paint_badge(p, mx + mw + 10.0, cy, "numbered parts", pal.amber, pal.amber.gamma_multiply(0.14), None, None);
                            }
                            p.text(pos2(hr.right() - 10.0, cy), Align2::RIGHT_CENTER, format!("frees {}", w::fmt_bytes(g.wasted())), theme::mono(11.5), pal.accent);
                            for (j, f) in g.files.iter().enumerate() {
                                let (rect, resp) = crate::pages::row_frame(ui, &pal, 30.0);
                                let on = self.dupes.marked.contains(&f.path);
                                let bx = Rect::from_min_size(pos2(rect.left() + 12.0, rect.center().y - 8.0), vec2(16.0, 16.0));
                                let tt = motion::toggle(ui.ctx(), resp.id.with("t"), on, 0.18);
                                w::paint_check(ui.painter(), &pal, bx, tt, false, motion::hover(ui, &resp), true);
                                let p = ui.painter();
                                let cy = rect.center().y;
                                let path = f.path.to_string_lossy().to_string();
                                let gd = p.layout_no_wrap(w::fmt_date(f.modified_ms), theme::mono(11.5), pal.faint);
                                let dx = rect.right() - 10.0 - gd.size().x;
                                let mut room = dx - (bx.right() + 10.0) - 16.0;
                                p.galley(pos2(dx, cy - gd.size().y / 2.0), gd, pal.faint);
                                if j == 0 {
                                    let bw = w::badge_width(p, "newest", false);
                                    w::paint_badge(p, dx - 10.0 - bw, cy, "newest", pal.accent, pal.accent_soft, None, None);
                                    room -= bw + 10.0;
                                }
                                p.text(pos2(bx.right() + 10.0, cy), Align2::LEFT_CENTER, w::elide(p, &path, &theme::mono(11.5), room.max(60.0)), theme::mono(11.5), if on { pal.red } else { pal.dim });
                                if resp.clicked() {
                                    if on {
                                        self.dupes.marked.remove(&f.path);
                                    } else {
                                        self.dupes.marked.insert(f.path.clone());
                                    }
                                }
                            }
                        });
                    });
                }
            });
        });
    }

    pub fn dupes_confirm(&mut self, ctx: &egui::Context) {
        let pal = self.pal;
        let n = self.dupes.marked.len();
        let bytes: u64 = self.dupes.report.as_ref().map(|r| r.groups.iter().map(|g| g.size * g.files.iter().filter(|f| self.dupes.marked.contains(&f.path)).count() as u64).sum()).unwrap_or(0);
        // never let every copy of a file go
        let all_gone = self.dupes.report.as_ref().map(|r| r.groups.iter().any(|g| g.files.iter().all(|f| self.dupes.marked.contains(&f.path)))).unwrap_or(false);
        let parts = self.dupes.report.as_ref().map(|r| r.groups.iter().any(|g| g.numbered_set && g.files.iter().any(|f| self.dupes.marked.contains(&f.path)))).unwrap_or(false);
        let mut close = false;
        let mut go = false;
        let (_, bd) = w::modal(ctx, &pal, "dupe-del", 440.0, |ui| {
            if w::dialog_header(ui, &pal, &format!("Recycle {} files?", n), &format!("{} goes to the Recycle Bin; you can restore it from there.", w::fmt_bytes(bytes))) {
                close = true;
            }
            if all_gone {
                ui.add_space(8.0);
                crate::pages::cleaner::note(ui, &pal, Icon::Alert, pal.amber, "Every copy of at least one file is selected. Those groups keep their newest copy.");
            }
            if parts {
                ui.add_space(8.0);
                crate::pages::cleaner::note(ui, &pal, Icon::Alert, pal.amber, "Some selected files are numbered parts in one folder. If they belong together, removing one can break the rest.");
            }
            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w::danger(ui, &pal, Some(Icon::Trash), "Move to Recycle Bin").clicked() {
                    go = true;
                }
                if w::secondary(ui, &pal, None, "Cancel").clicked() {
                    close = true;
                }
            });
        });
        if go {
            let mut paths: Vec<PathBuf> = Vec::new();
            if let Some(r) = &self.dupes.report {
                for g in &r.groups {
                    let picked: Vec<&PathBuf> = g.files.iter().map(|f| &f.path).filter(|p| self.dupes.marked.contains(*p)).collect();
                    let keep_first = picked.len() == g.files.len();
                    for (i, p) in picked.into_iter().enumerate() {
                        if keep_first && i == 0 {
                            continue;
                        }
                        paths.push(p.clone());
                    }
                }
            }
            match crate::sys::move_to_recycle_bin(&paths) {
                Ok(()) => {
                    if let Some(r) = self.dupes.report.as_mut() {
                        for g in r.groups.iter_mut() {
                            g.files.retain(|f| !paths.contains(&f.path));
                        }
                        r.groups.retain(|g| g.files.len() > 1);
                    }
                    self.dupes.marked.clear();
                    self.add_event(Event { at_ms: w::now_ms(), kind: EventKind::Duplicates, bytes, items: paths.len() as u64, failed: 0, ms: 0, details: vec![] });
                    self.toast(ctx, ToastKind::Success, format!("{} files moved to the Recycle Bin.", paths.len()));
                }
                Err(e) => self.toast(ctx, ToastKind::Error, e),
            }
            self.dupes.confirm = false;
        } else if close || bd {
            self.dupes.confirm = false;
        }
    }
}
