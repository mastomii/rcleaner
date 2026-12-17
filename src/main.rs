//! Rusty Cleaner: a calm, fast system cleaner for Windows.
//!
//! `rusty-cleaner --screenshot out.png [--page overview|cleaner|registry|startup|programs|disk|
//! dupes|history|settings] [--action analyze|smart|registry|disk|dupes] [--frames N] [--light]`
//! draws the window for N frames (default 120) without taking focus, saves a PNG and exits.
//! Screenshots use the dark theme unless `--light` is given.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod appicon;
mod diskmap;
mod dupes;
mod engine;
mod fx;
mod icons;
mod motion;
mod pages;
mod deepclean;
mod programs;
mod registry;
mod rules;
mod services;
mod startup;
mod store;
mod sys;
mod tasks;
mod theme;
mod widgets;

use app::{App, Launch};

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        App::logic(self, ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame_ui(ui);
        widgets::pointer_hand(ui.ctx());
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_settings();
    }
}

/// The app icon: the brand mark's three columns of rain on an ink tile.
fn icon_rgba(px: u32) -> egui::IconData {
    let mut rgba = vec![0u8; (px * px * 4) as usize];
    let c = px as f32 / 2.0;
    // signed distance to a rounded square centred at (cx, cy)
    let sd = |x: f32, y: f32, cx: f32, cy: f32, half: f32, r: f32| {
        let dx = (x - cx).abs() - (half - r);
        let dy = (y - cy).abs() - (half - r);
        dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r
    };
    let mut blend = |x: u32, y: u32, col: egui::Color32, a: f32| {
        let i = ((y * px + x) * 4) as usize;
        let a = a.clamp(0.0, 1.0);
        for (o, v) in [col.r(), col.g(), col.b()].into_iter().enumerate() {
            rgba[i + o] = (rgba[i + o] as f32 * (1.0 - a) + v as f32 * a) as u8;
        }
        rgba[i + 3] = (rgba[i + 3] as f32).max(a * 255.0) as u8;
    };
    let tile = theme::MARK_INK;
    for y in 0..px {
        for x in 0..px {
            let d = sd(x as f32 + 0.5, y as f32 + 0.5, c, c, c, px as f32 * 0.22);
            blend(x, y, tile, 0.5 - d);
        }
    }
    // the sweep mark, inset from the tile's edge
    let k = px as f32 / 100.0 * 0.72;
    let inset = px as f32 * 0.14;
    for (mx, my, mr, part) in theme::MARK {
        let col = match part {
            0 => theme::MARK_TAIL,
            1 => theme::MARK_SWEEP,
            _ => theme::MARK_CORE,
        };
        let (cx, cy, r) = (inset + mx * k, inset + my * k, mr * k);
        let (xa, xb) = ((cx - r - 1.0).max(0.0) as u32, ((cx + r + 1.0) as u32).min(px - 1));
        let (ya, yb) = ((cy - r - 1.0).max(0.0) as u32, ((cy + r + 1.0) as u32).min(px - 1));
        for yy in ya..=yb {
            for xx in xa..=xb {
                let d = (xx as f32 + 0.5 - cx).hypot(yy as f32 + 0.5 - cy) - r;
                blend(xx, yy, col, 0.5 - d);
            }
        }
    }
    egui::IconData { rgba, width: px, height: px }
}

/// Writes the app icon as a multi-size .ico (PNG entries). Used to refresh `assets/rusty-cleaner.ico`.
fn write_icon(path: &str) -> std::io::Result<()> {
    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 128, 256];
    let mut images: Vec<Vec<u8>> = Vec::new();
    for &px in &sizes {
        let icon = icon_rgba(px);
        let mut buf = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut buf, px, px);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().map_err(std::io::Error::other)?;
            w.write_image_data(&icon.rgba).map_err(std::io::Error::other)?;
        }
        images.push(buf);
    }
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (px, img) in sizes.iter().zip(&images) {
        let b = if *px >= 256 { 0 } else { *px as u8 };
        out.extend_from_slice(&[b, b, 0, 0, 1, 0, 32, 0]);
        out.extend_from_slice(&(img.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in &images {
        out.extend_from_slice(img);
    }
    std::fs::write(path, out)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--write-icon") {
        let path = args.get(2).cloned().unwrap_or_else(|| "rusty-cleaner.ico".into());
        if let Err(e) = write_icon(&path) {
            eprintln!("could not write {path}: {e}");
            std::process::exit(1);
        }
        return;
    }
    let mut launch = Launch::default();
    let mut i = 1;
    while i < args.len() {
        let next = args.get(i + 1).cloned().unwrap_or_default();
        match args[i].as_str() {
            "--screenshot" => {
                launch.shot = Some(next);
                i += 1;
            }
            "--page" => {
                launch.page = next;
                i += 1;
            }
            "--action" => {
                launch.action = next;
                i += 1;
            }
            "--frames" => {
                launch.frames = next.parse().unwrap_or(120);
                i += 1;
            }
            "--dark" => launch.dark = true,
            "--light" => launch.light = true,
            _ => {}
        }
        i += 1;
    }
    let shot_mode = launch.shot.is_some();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Rusty Cleaner")
        .with_app_id("rusty-cleaner")
        .with_inner_size([1240.0, 800.0])
        .with_min_inner_size([980.0, 640.0])
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(true)
        .with_icon(std::sync::Arc::new(icon_rgba(64)));
    if shot_mode {
        viewport = viewport.with_active(false);
        #[cfg(windows)]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    let result = eframe::run_native("Rusty Cleaner", options, Box::new(move |cc| Ok(Box::new(App::new(cc, launch)) as Box<dyn eframe::App>)));
    if let Err(e) = result {
        eprintln!("Rusty Cleaner could not start: {e}");
        std::process::exit(1);
    }
}
