//! Disk analyzer: what is taking up space on a drive or folder.
//!
//! Drives sit in one strip panel (usage bar and free/total in mono). A scan shows the hero with
//! a live byte readout plus a sector map. The report is a hero summary, one continuous stacked
//! bar of file kinds with a clickable legend (the kind filter), then dense hairline-separated
//! rows for the biggest folders and the largest files.

use std::path::PathBuf;
use std::sync::atomic::Ordering::SeqCst;

use egui::{pos2, vec2, Align2, FontId, Id, Rect, RichText, Sense, Stroke, StrokeKind, Ui};

use crate::app::App;
use crate::diskmap::FileKind;
use crate::fx;
use crate::icons::{self, Icon};
use crate::motion;
use crate::theme::{self, Palette, R_CONTROL, R_PANEL, R_SMALL};
use crate::widgets::{self as w, ToastKind};

pub fn kind_icon(k: FileKind) -> Icon {
    match k {
        FileKind::Images => Icon::Image,
        FileKind::Videos => Icon::Film,
        FileKind::Audio => Icon::Music,
        FileKind::Documents => Icon::Doc,
        FileKind::Archives => Icon::Archive,
        FileKind::Programs => Icon::Package,
        FileKind::Code => Icon::Code,
        FileKind::System => Icon::Cpu,
        FileKind::Other => Icon::File,
    }
}

pub fn kind_color(pal: &Palette, k: FileKind) -> egui::Color32 {
    match k {
        FileKind::Images => pal.accent,
        FileKind::Videos => pal.accent2,
        FileKind::Audio => motion::mix(pal.accent2, pal.blue, 0.55),
        FileKind::Documents => pal.blue,
        FileKind::Archives => pal.amber,
        FileKind::Programs => motion::mix(pal.amber, pal.accent, 0.5),
        FileKind::Code => motion::mix(pal.blue, pal.text, 0.35),
        FileKind::System => pal.dim,
        FileKind::Other => pal.faint,
    }
}

impl App {
    pub fn page_disk(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        crate::pages::body(ui, "disk", |ui| {
            let ctx = ui.ctx().clone();
            let t = ctx.input(|i| i.time);
            w::page_title(ui, &pal, "Space map", "See which folders and file types fill your drives.");
            ui.add_space(14.0);
            // drive picker: one strip panel per row of up to four drives
            let mut pick: Option<PathBuf> = None;
            let busy = self.disk.job.is_some();
            let drives = self.disk.drives.clone();
            let sel_root = self.disk.report.as_ref().map(|r| r.root.to_string_lossy().to_string());
            for (ci, chunk) in drives.chunks(4).enumerate() {
                if ci > 0 {
                    ui.add_space(8.0);
                }
                crate::pages::strip(ui, &pal, chunk.len(), 84.0, |ui, i| {
                    let d = &chunk[i];
                    let rect = ui.max_rect().expand2(vec2(18.0, 16.0));
                    let resp = ui.interact(rect, ui.id().with(("drive", ci, i)), if busy { Sense::hover() } else { Sense::click() });
                    let h = if busy { 0.0 } else { motion::hover(ui, &resp) };
                    let sel = sel_root.as_ref().map(|r| r.eq_ignore_ascii_case(&d.root)).unwrap_or(false);
                    let used = d.total.saturating_sub(d.free);
                    let frac = used as f32 / d.total.max(1) as f32;
                    let name = if d.label.is_empty() { d.root.trim_end_matches('\\').to_string() } else { format!("{} ({})", d.label, d.root.trim_end_matches('\\')) };
                    let fade = if busy { 0.55 } else { 1.0 };
                    let p = ui.painter();
                    let tile = rect.shrink(3.0);
                    if sel {
                        p.rect_filled(tile, R_CONTROL, pal.accent.gamma_multiply(0.07));
                        p.rect_filled(Rect::from_min_size(pos2(tile.left() + 8.0, tile.top()), vec2(tile.width() - 16.0, 2.0)), 1.0, pal.accent);
                    }
                    p.rect_filled(tile, R_CONTROL, pal.hover.gamma_multiply(h * 0.7));
                    let x = rect.left() + 18.0;
                    icons::paint(p, Rect::from_center_size(pos2(x + 8.0, rect.top() + 25.0), vec2(16.0, 16.0)), Icon::HardDrive, (if sel { pal.accent } else { pal.dim }).gamma_multiply(fade));
                    let font = theme::semibold(13.5);
                    p.text(pos2(x + 24.0, rect.top() + 25.0), Align2::LEFT_CENTER, w::elide(p, &name, &font, rect.width() - 36.0 - 24.0), font, pal.text.gamma_multiply(fade));
                    let bar = Rect::from_min_size(pos2(x, rect.top() + 46.0), vec2(rect.width() - 36.0, 4.0));
                    w::paint_bar(p, &pal, bar, frac, if frac > 0.9 { pal.red } else { pal.accent }.gamma_multiply(fade));
                    p.text(pos2(x, rect.top() + 63.0), Align2::LEFT_CENTER, format!("{} free of {}", w::fmt_bytes(d.free), w::fmt_bytes(d.total)), theme::mono(11.0), pal.faint.gamma_multiply(fade));
                    if resp.clicked() {
                        pick = Some(PathBuf::from(&d.root));
                    }
                });
            }
            ui.add_space(8.0);
            ui.add_enabled_ui(!busy, |ui| {
                if w::button_sized(ui, &pal, w::Kind::Secondary, Some(Icon::Folder), "Pick a folder…", 32.0).clicked() {
                    if let Some(f) = rfd::FileDialog::new().set_title("Choose a folder to map").pick_folder() {
                        pick = Some(f);
                    }
                }
            });
            if let Some(p) = pick {
                self.start_disk(p);
            }
            ui.add_space(16.0);
            if let Some((job, _)) = &self.disk.job {
                let job = job.clone();
                let bytes = motion::chase(&ctx, Id::new("disk-bytes"), job.bytes.load(SeqCst) as f64, 6.0);
                crate::pages::hero(ui, &pal, "disk-scan", 190.0, crate::pages::Hero::busy(fx::Mode::Scan, None, "mapping"), |ui| {
                    let pal = pal.block();
                    ui.add_space(2.0);
                    fx::shimmer(ui, "Mapping your files…", theme::semibold(15.0), pal.dim, pal.accent);
                    ui.add_space(8.0);
                    let (num, unit) = w::bytes_parts(bytes.max(0.0) as u64);
                    fx::readout(ui, &pal, &num, unit, 44.0, pal.text);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        crate::pages::metric(ui, &pal, "Files", &w::fmt_count(job.files.load(SeqCst)));
                        ui.add_space(18.0);
                        crate::pages::metric(ui, &pal, "Folders", &w::fmt_count(job.dirs.load(SeqCst)));
                    });
                    ui.add_space(8.0);
                    let cur = job.current.lock().map(|c| c.clone()).unwrap_or_default();
                    let max_w = ui.available_width().min(440.0);
                    ui.label(RichText::new(w::elide(ui.painter(), &cur, &theme::mono(11.5), max_w)).font(theme::mono(11.5)).color(pal.faint));
                    ui.add_space(8.0);
                    if w::secondary(ui, &pal, Some(Icon::Stop), "Stop").clicked() {
                        job.cancel.store(true, SeqCst);
                    }
                });
                // sector map under the hero
                ui.add_space(10.0);
                let (panel, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
                ui.painter().rect(panel, R_PANEL, pal.elevated, Stroke::new(1.0, pal.border), StrokeKind::Inside);
                fx::scan_grid(&ui.painter().with_clip_rect(panel.shrink(1.0)), &pal, panel.shrink2(vec2(14.0, 10.0)), t, job.files.load(SeqCst), pal.amber);
                ctx.request_repaint();
                return;
            }
            let Some(rep) = self.disk.report.clone() else {
                w::empty_state(ui, &pal, Icon::PieChart, "Pick a drive to start", "", None);
                return;
            };
            // summary
            let since = motion::since_shown(ui.ctx(), Id::new(("disk-rep", rep.root.to_string_lossy().to_string())));
            let hero_state = if rep.cancelled { crate::pages::Hero::idle(Icon::Stop, "stopped") } else { crate::pages::Hero::done("mapped") };
            crate::pages::hero(ui, &pal, "disk-report", 176.0, hero_state, |ui| {
                    let pal = pal.block();
                let max_w = ui.available_width();
                ui.label(RichText::new(w::elide(ui.painter(), &rep.root.to_string_lossy(), &theme::mono(12.5), max_w)).font(theme::mono(12.5)).color(pal.dim));
                ui.add_space(6.0);
                let (num, unit) = w::bytes_parts(rep.total_bytes);
                fx::readout(ui, &pal, &num, unit, 44.0, pal.text);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    crate::pages::metric(ui, &pal, "Files", &w::fmt_count(rep.total_files));
                    ui.add_space(18.0);
                    crate::pages::metric(ui, &pal, "Folders", &w::fmt_count(rep.total_dirs));
                    ui.add_space(18.0);
                    crate::pages::metric(ui, &pal, "Took", &w::fmt_secs(rep.elapsed_ms));
                });
                if rep.cancelled {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Stopped early").font(theme::mono(11.5)).color(pal.amber));
                }
            });
            ui.add_space(14.0);
            w::section(ui, &pal, "File types");
            w::card(ui, &pal, |ui| {
                ui.set_width(ui.available_width());
                // one continuous stacked bar of solid segments, 1px gaps
                let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
                let total = rep.total_bytes.max(1) as f64;
                let reveal = motion::ease_out(since / 0.8);
                let limit = bar.left() + bar.width() * reveal;
                ui.painter().rect_filled(bar, R_SMALL, fx::cell_off(&pal));
                let mut acc = 0.0f64;
                for ks in &rep.by_kind {
                    let x0 = bar.left() + bar.width() * acc as f32;
                    acc += ks.bytes as f64 / total;
                    let x1 = (bar.left() + bar.width() * acc as f32).min(limit);
                    if x1 - x0 < 0.5 {
                        continue;
                    }
                    let sel = self.disk.kind_filter.map(|f| f == ks.kind).unwrap_or(true);
                    let seg = Rect::from_min_max(pos2(x0, bar.top()), pos2((x1 - 1.0).max(x0 + 1.0), bar.bottom()));
                    ui.painter().rect_filled(seg, 1.0, kind_color(&pal, ks.kind).gamma_multiply(if sel { 1.0 } else { 0.3 }));
                }
                ui.add_space(12.0);
                // legend: swatch, name, mono size; click to filter the file list
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    for ks in &rep.by_kind {
                        let on = self.disk.kind_filter == Some(ks.kind);
                        let c = kind_color(&pal, ks.kind);
                        let name = ui.painter().layout_no_wrap(ks.kind.label().to_string(), FontId::proportional(12.5), pal.text);
                        let size = ui.painter().layout_no_wrap(w::fmt_bytes(ks.bytes), theme::mono(11.5), pal.dim);
                        let (r, resp) = ui.allocate_exact_size(vec2(12.0 + 8.0 + 8.0 + name.size().x + 10.0 + size.size().x + 12.0, 28.0), Sense::click());
                        let h = motion::hover(ui, &resp);
                        let p = ui.painter();
                        p.rect(r, R_CONTROL, if on { c.gamma_multiply(0.14) } else { pal.hover.gamma_multiply(h * 0.8) }, Stroke::new(1.0, if on { c.gamma_multiply(0.55) } else { motion::mix(pal.border, pal.border_hi, h) }), StrokeKind::Inside);
                        p.rect_filled(Rect::from_center_size(pos2(r.left() + 16.0, r.center().y), vec2(8.0, 8.0)), 1.0, c);
                        let x = r.left() + 28.0;
                        let nw = name.size().x;
                        p.galley(pos2(x, r.center().y - name.size().y / 2.0), name, pal.text);
                        p.galley(pos2(x + nw + 10.0, r.center().y - size.size().y / 2.0), size, pal.dim);
                        if resp.clicked() {
                            self.disk.kind_filter = if on { None } else { Some(ks.kind) };
                        }
                    }
                });
            });
            ui.add_space(14.0);
            let mut scan_into: Option<PathBuf> = None;
            let mut delete: Option<PathBuf> = None;
            ui.columns(2, |cols| {
                let ui = &mut cols[0];
                w::section(ui, &pal, "Biggest folders");
                let max = rep.top_dirs.first().map(|d| d.size).unwrap_or(1).max(1);
                w::card_with(ui, &pal, egui::Margin::symmetric(6, 6), |ui| {
                    ui.set_width(ui.available_width());
                    let n = rep.top_dirs.iter().take(18).count();
                    for (k, d) in rep.top_dirs.iter().take(18).enumerate() {
                        let a = motion::stagger(since, k);
                        let (rect, resp) = crate::pages::row_frame(ui, &pal, 46.0);
                        let p = ui.painter();
                        if k + 1 < n {
                            p.hline((rect.left() + 10.0)..=(rect.right() - 10.0), rect.bottom(), Stroke::new(1.0, pal.border.gamma_multiply(0.6)));
                        }
                        icons::paint(p, Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(16.0, 16.0)), Icon::Folder, pal.accent.gamma_multiply(a));
                        let name = if d.path == rep.root { "(files in this folder)".to_string() } else { d.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() };
                        let font = theme::semibold(13.5);
                        p.text(pos2(rect.left() + 40.0, rect.center().y - 8.0), Align2::LEFT_CENTER, w::elide(p, &name, &font, rect.width() - 150.0), font, pal.text.gamma_multiply(a));
                        let bar = Rect::from_min_size(pos2(rect.left() + 40.0, rect.center().y + 8.0), vec2(rect.width() - 150.0, 3.0));
                        let f = d.size as f32 / max as f32 * motion::ease_out((since - k as f32 * 0.03) / 0.6);
                        w::paint_bar(p, &pal, bar, f, pal.glow(f).gamma_multiply(a));
                        p.text(pos2(rect.right() - 12.0, rect.center().y), Align2::RIGHT_CENTER, w::fmt_bytes(d.size), theme::mono(12.0), pal.text.gamma_multiply(a));
                        if d.path != rep.root && resp.on_hover_text("Map this folder").clicked() {
                            scan_into = Some(d.path.clone());
                        }
                    }
                });
                let ui = &mut cols[1];
                w::section(ui, &pal, "Largest files");
                w::card_with(ui, &pal, egui::Margin::symmetric(6, 6), |ui| {
                    ui.set_width(ui.available_width());
                    let files: Vec<_> = rep.top_files.iter().filter(|f| self.disk.kind_filter.map(|k| f.kind == k).unwrap_or(true)).take(40).collect();
                    if files.is_empty() {
                        ui.label(RichText::new("No files of this type.").size(12.5).color(pal.faint));
                    }
                    let n = files.len();
                    for (k, f) in files.iter().enumerate() {
                        let a = motion::stagger(since, k);
                        let (rect, resp) = crate::pages::row_frame(ui, &pal, 46.0);
                        let p = ui.painter();
                        if k + 1 < n {
                            p.hline((rect.left() + 10.0)..=(rect.right() - 10.0), rect.bottom(), Stroke::new(1.0, pal.border.gamma_multiply(0.6)));
                        }
                        w::paint_icon_tile(p, Rect::from_center_size(pos2(rect.left() + 22.0, rect.center().y), vec2(26.0, 26.0)), kind_icon(f.kind), kind_color(&pal, f.kind).gamma_multiply(a));
                        let name = f.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        let parent = f.path.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                        let wdt = rect.width() - 200.0;
                        let font = theme::semibold(13.5);
                        p.text(pos2(rect.left() + 44.0, rect.center().y - 8.0), Align2::LEFT_CENTER, w::elide(p, &name, &font, wdt), font, pal.text.gamma_multiply(a));
                        p.text(pos2(rect.left() + 44.0, rect.center().y + 9.0), Align2::LEFT_CENTER, w::elide(p, &parent, &theme::mono(10.5), wdt), theme::mono(10.5), pal.faint.gamma_multiply(a));
                        p.text(pos2(rect.right() - 70.0, rect.center().y), Align2::RIGHT_CENTER, w::fmt_bytes(f.size), theme::mono(12.0), pal.text.gamma_multiply(a));
                        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(rect.right() - 64.0, rect.top()), pos2(rect.right() - 4.0, rect.bottom()))).layout(egui::Layout::right_to_left(egui::Align::Center)));
                        if resp.hovered() || cui.rect_contains_pointer(cui.max_rect()) {
                            if w::small_icon(&mut cui, &pal, Icon::Trash, "Move to Recycle Bin").clicked() {
                                delete = Some(f.path.clone());
                            }
                            if w::small_icon(&mut cui, &pal, Icon::Folder, "Show in File Explorer").clicked() {
                                crate::sys::reveal_in_explorer(&f.path);
                            }
                        }
                    }
                });
            });
            if let Some(p) = scan_into {
                self.start_disk(p);
            }
            if let Some(p) = delete {
                self.disk.confirm = Some(p);
            }
        });
    }

    pub fn disk_confirm(&mut self, ctx: &egui::Context) {
        let pal = self.pal;
        let Some(path) = self.disk.confirm.clone() else { return };
        let mut close = false;
        let mut go = false;
        let (_, bd) = w::modal(ctx, &pal, "disk-del", 440.0, |ui| {
            if w::dialog_header(ui, &pal, "Move to Recycle Bin?", "You can restore it from the Recycle Bin later.") {
                close = true;
            }
            ui.add_space(8.0);
            egui::Frame::new().fill(pal.control).stroke(Stroke::new(1.0, pal.border)).corner_radius(R_CONTROL).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(path.to_string_lossy()).font(theme::mono(11.5)).color(pal.dim)).wrap());
            });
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
            match crate::sys::move_to_recycle_bin(std::slice::from_ref(&path)) {
                Ok(()) => {
                    if let Some(r) = self.disk.report.as_mut() {
                        if let Some(pos) = r.top_files.iter().position(|f| f.path == path) {
                            let f = r.top_files.remove(pos);
                            r.total_bytes = r.total_bytes.saturating_sub(f.size);
                        }
                    }
                    self.toast(ctx, ToastKind::Success, "Moved to the Recycle Bin.");
                }
                Err(e) => self.toast(ctx, ToastKind::Error, e),
            }
            self.disk.confirm = None;
        } else if close || bd {
            self.disk.confirm = None;
        }
    }
}
