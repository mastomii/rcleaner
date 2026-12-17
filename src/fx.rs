//! The effects that give Rusty Cleaner its "machine at work" feel: glyph rain made of the hex
//! digits a disk is full of, a ticked core ring that reads like an instrument, text that
//! decodes out of noise, block progress bars and a sector map swept by a scan beam.
//!
//! Everything is painted from plain shapes and cached glyphs each frame. The rain steps at a
//! capped frame rate, so an idle window stays cheap.

use egui::{pos2, vec2, Align2, Color32, FontId, Id, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui};
use std::f32::consts::{PI, TAU};

use crate::icons::{self, Icon};
use crate::motion::{self, mix};
use crate::theme::{self, Palette};

/// Cheap stable hash → [0, 1).
pub fn hash2(a: i32, b: i32, c: i32) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x8da6_b343) ^ (b as u32).wrapping_mul(0xd816_3841) ^ (c as u32).wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0x00ff_ffff) as f32 / 16_777_216.0
}

fn wrap_angle(a: f32) -> f32 {
    let mut a = a % TAU;
    if a > PI {
        a -= TAU;
    }
    if a < -PI {
        a += TAU;
    }
    a
}

fn mix_f(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Colour of an unlit cell (progress blocks, ticks, map sectors).
pub fn cell_off(p: &Palette) -> Color32 {
    if p.dark {
        mix(p.border_hi, p.elevated, 0.3)
    } else {
        mix(p.border_hi, p.border, 0.3)
    }
}

/// What the machine is doing; the rain and the core ring both follow it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Idle,
    Scan,
    Clean,
    Done,
}

// --- gradients -------------------------------------------------------------------------

fn gradient(rect: Rect, tl: Color32, tr: Color32, bl: Color32, br: Color32) -> Shape {
    let mut m = egui::Mesh::default();
    m.colored_vertex(rect.left_top(), tl);
    m.colored_vertex(rect.right_top(), tr);
    m.colored_vertex(rect.left_bottom(), bl);
    m.colored_vertex(rect.right_bottom(), br);
    m.add_triangle(0, 1, 2);
    m.add_triangle(2, 1, 3);
    Shape::mesh(m)
}

/// A rectangle that fades from `top` to `bottom`.
pub fn gradient_v(rect: Rect, top: Color32, bottom: Color32) -> Shape {
    gradient(rect, top, top, bottom, bottom)
}

/// A rectangle that fades from `left` to `right`.
pub fn gradient_h(rect: Rect, left: Color32, right: Color32) -> Shape {
    gradient(rect, left, right, left, right)
}

/// Four corner ticks that frame a viewport.
pub fn brackets(p: &Painter, rect: Rect, len: f32, stroke: Stroke) {
    let r = rect.shrink(0.5);
    for (c, sx, sy) in [(r.left_top(), 1.0, 1.0), (r.right_top(), -1.0, 1.0), (r.left_bottom(), 1.0, -1.0), (r.right_bottom(), -1.0, -1.0)] {
        p.line_segment([c, c + vec2(len * sx, 0.0)], stroke);
        p.line_segment([c, c + vec2(0.0, len * sy)], stroke);
    }
}

/// What the core ring shows in its centre.
pub struct Core<'a> {
    pub mode: Mode,
    /// Gauge fill 0..1; `None` shows a travelling sweep while busy and an empty ring otherwise.
    pub frac: Option<f32>,
    /// The big readout ("92", "64%"). Empty shows `icon`, or a loader while busy.
    pub big: &'a str,
    pub label: &'a str,
    pub icon: Option<Icon>,
    /// Gauge colour; `None` uses the green → cyan gradient.
    pub tint: Option<Color32>,
}

/// An instrument ring: ticks around a quiet disc with one readout in the middle.
pub fn core(ui: &Ui, pal: &Palette, id: Id, c: Pos2, r: f32, core: &Core) {
    let ctx = ui.ctx();
    let p = ui.painter();
    let busy = matches!(core.mode, Mode::Scan | Mode::Clean);
    let w_busy = motion::toggle(ctx, id.with("busy"), busy, 0.8);
    let w_done = motion::toggle(ctx, id.with("done"), core.mode == Mode::Done, 0.6);
    // whole pixels, so nothing shimmers while it turns
    let c = pos2(c.x.round(), c.y.round());

    // A ring of light. Colour flows round it, a bright glint travels along the rim, and the
    // band itself breathes: thicker here, thinner there, never quite a perfect circle. It is one
    // fine mesh with the falloff written into the vertex colours, so the glow is smooth without
    // any blur pass.
    let dt = ctx.input(|i| i.stable_dt).min(0.05);
    let turn = if core.mode == Mode::Clean { -1.0 } else { 1.0 };
    let mut phase: f32 = ctx.data(|d| d.get_temp(id.with("phase"))).unwrap_or(0.0);
    phase = (phase + dt * turn * (0.55 + 1.7 * w_busy)) % (TAU * 1000.0);
    ctx.data_mut(|d| d.insert_temp(id.with("phase"), phase));

    let hue = mix(core.tint.unwrap_or(pal.accent), pal.green, w_done);
    let c1 = hue;
    let c2 = mix(theme::rgb(if pal.dark { 0xFFC56E } else { 0xF6A52B }), pal.green, w_done * 0.8);
    let c3 = mix(theme::rgb(if pal.dark { 0xD2401F } else { 0xC9421C }), pal.green, w_done * 0.8);
    // on a light panel a white glint reads as a gap between the ring and its shadow, so it
    // stays a brighter shade of the ring itself
    let glint = theme::rgb(if pal.dark { 0xFFF3E2 } else { 0xFFC24A });
    // in the dark the light adds to what is behind it; on a light panel it has to cover
    let cover = if pal.dark { 0.55 } else { 1.0 };
    // outside the rim: a glow of its own colour in the dark, a soft neutral shadow in the light
    let (halo_col, halo_a) = if pal.dark { (None, 0.30) } else { (Some(Color32::BLACK), 0.10) };

    const N: usize = 240;
    // (offset in band widths, extra offset in points, kind) from the inner fade out to the halo.
    // kind: 0 = band, 1 = rim, 2 = halo
    const S: [(f32, f32, u8); 13] = [
        (-1.0, 0.0, 0), (-0.8, 0.0, 0), (-0.6, 0.0, 0), (-0.42, 0.0, 0), (-0.27, 0.0, 0), (-0.15, 0.0, 0),
        (-0.07, 0.0, 1), (0.0, -1.0, 1), (0.0, 0.0, 1),
        (0.0, 1.2, 2), (0.22, 1.2, 2), (0.5, 1.2, 2), (0.9, 1.2, 2),
    ];
    let m = S.len();
    let rim_r = (r * 0.80).round();
    let mut mesh = egui::Mesh::default();
    for i in 0..N {
        let th = i as f32 / N as f32 * TAU;
        let dir = vec2(th.cos(), th.sin());
        // the rim is a true circle; only the depth of the band behind it breathes
        let width = r * (0.20 + 0.03 * w_busy) * (1.0 + 0.24 * (2.0 * th + phase * 0.7).sin());
        let flow = 0.5 + 0.5 * (th - phase + 0.6 * (2.0 * th + phase * 0.5).sin()).sin();
        let deep = (th + phase * 0.6 + 1.0).cos().max(0.0).powi(3);
        let shine = (th - phase * 1.7).cos().max(0.0).powi(5);
        let band = mix(mix(c1, c2, flow), c3, 0.6 * deep);
        for (j, (u, px, kind)) in S.iter().enumerate() {
            let pos = c + dir * (rim_r + u * width + px);
            let (col, a, solid): (Color32, f32, f32) = match kind {
                0 => (band, (1.0 + u).powf(1.7), 0.0),
                1 => (mix(band, glint, (0.22 + 0.78 * shine) * if *u < 0.0 { 0.45 } else { 1.0 }), 1.0, 1.0),
                _ => {
                    let f = (1.0 - u / 0.9).max(0.0).powi(2);
                    (halo_col.unwrap_or(band), halo_a * f * if j == m - 1 { 0.0 } else { 1.0 }, 0.0)
                }
            };
            let k = a.clamp(0.0, 1.0);
            let alpha = if *kind == 2 && halo_col.is_none() { 0.0 } else { mix_f(cover, 1.0, solid.max(k * k)) };
            mesh.colored_vertex(
                pos,
                Color32::from_rgba_premultiplied(
                    (col.r() as f32 * k) as u8,
                    (col.g() as f32 * k) as u8,
                    (col.b() as f32 * k) as u8,
                    (255.0 * k * alpha) as u8,
                ),
            );
        }
    }
    for i in 0..N {
        let i2 = (i + 1) % N;
        for j in 0..m - 1 {
            let (a0, a1) = ((i * m + j) as u32, (i * m + j + 1) as u32);
            let (b0, b1) = ((i2 * m + j) as u32, (i2 * m + j + 1) as u32);
            mesh.add_triangle(a0, a1, b0);
            mesh.add_triangle(b0, a1, b1);
        }
    }
    p.add(Shape::mesh(mesh));

    // centre: fixed, whole-pixel type sizes; a long value steps down until it fits
    let fit = r * 0.78;
    if !core.big.is_empty() {
        let mut size = 28.0;
        let mut g = p.layout_no_wrap(core.big.to_string(), theme::display(size), pal.text);
        while g.size().x > fit && size > 16.0 {
            size -= 2.0;
            g = p.layout_no_wrap(core.big.to_string(), theme::display(size), pal.text);
        }
        let at = pos2((c.x - g.size().x / 2.0).round(), (c.y - 7.0 - g.size().y / 2.0).round());
        p.galley(at, g, pal.text);
        if !core.label.is_empty() {
            p.text(pos2(c.x, c.y + 19.0), Align2::CENTER_CENTER, core.label, FontId::proportional(12.0), pal.dim);
        }
    } else if let Some(ic) = core.icon {
        let pop = if core.mode == Mode::Done { motion::ease_back(w_done) } else { 1.0 };
        let s = (26.0 * pop).round();
        icons::paint(p, Rect::from_center_size(c - vec2(0.0, 9.0), vec2(s, s)), ic, hue);
        if !core.label.is_empty() {
            p.text(pos2(c.x, c.y + 19.0), Align2::CENTER_CENTER, core.label, FontId::proportional(12.0), pal.dim);
        }
    } else if !core.label.is_empty() {
        p.text(c, Align2::CENTER_CENTER, core.label, FontId::proportional(13.0), pal.text);
    }
    if busy || w_busy > 0.0 || ctx.input(|i| i.focused) {
        ctx.request_repaint();
    }
}

// --- text ------------------------------------------------------------------------------

/// Titles used to scramble in from noise; they now simply appear.
pub fn decode(text: &str, _since: f32, _dur: f32) -> String {
    text.to_string()
}

/// A big number with its unit. Mono digits, so a live counter holds still while it runs.
pub fn readout(ui: &mut Ui, pal: &Palette, number: &str, unit: &str, size: f32, color: Color32) -> egui::Response {
    let p = ui.painter();
    let big = p.layout_no_wrap(number.to_string(), theme::display(size), color);
    let small = p.layout_no_wrap(unit.to_string(), theme::display((size * 0.42).max(11.0)), pal.dim);
    let gap = if unit.is_empty() { 0.0 } else { size * 0.2 };
    let (rect, resp) = ui.allocate_exact_size(vec2(big.size().x + gap + small.size().x, big.size().y), Sense::hover());
    let p = ui.painter();
    // sit the unit on the number's baseline
    let unit_y = rect.top() + 0.8 * (big.size().y - small.size().y);
    p.galley(pos2(rect.left() + big.size().x + gap, unit_y), small, pal.dim);
    p.galley(rect.min, big, color);
    resp
}

/// A shimmering text label: a bright band sweeps along the text (used for "Analyzing…").
pub fn shimmer(ui: &mut Ui, text: &str, font: FontId, base: Color32, hi: Color32) -> egui::Response {
    let t = ui.input(|i| i.time) as f32;
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len().max(1) as f32;
    let band = (t * 0.9).fract() * (n + 8.0) - 4.0;
    let mut job = egui::text::LayoutJob::default();
    for (i, ch) in chars.iter().enumerate() {
        let d = (i as f32 - band).abs();
        let k = (-(d / 2.6).powi(2)).exp();
        job.append(&ch.to_string(), 0.0, egui::TextFormat { font_id: font.clone(), color: mix(base, hi, k), ..Default::default() });
    }
    ui.ctx().request_repaint();
    ui.label(job)
}

// --- loaders, bars, maps ---------------------------------------------------------------

/// A 3×3 matrix loader: a diagonal wave runs through the cells.
pub fn matrix_loader(p: &Painter, rect: Rect, t: f64, on: Color32, off: Color32) {
    let s = rect.width().min(rect.height()) / 3.0;
    let t = t as f32;
    for j in 0..3 {
        for i in 0..3 {
            let phase = (i + j) as f32 * 0.7;
            let v = (0.5 + 0.5 * (t * 7.0 - phase).sin()).powf(2.0);
            let c = rect.min + vec2((i as f32 + 0.5) * s, (j as f32 + 0.5) * s);
            let k = s * (0.42 + 0.26 * v);
            p.rect_filled(Rect::from_center_size(c, vec2(k, k)), 1.0, mix(off, on, v));
        }
    }
}

pub fn loader(ui: &mut Ui, pal: &Palette, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let t = ui.input(|i| i.time);
    matrix_loader(ui.painter(), rect, t, pal.accent, cell_off(pal));
    ui.ctx().request_repaint();
}

/// A progress bar made of blocks. `frac < 0` means indeterminate (a comet travels across).
pub fn seg_progress(p: &Painter, pal: &Palette, rect: Rect, frac: f32, t: f64) {
    let (bw, gap) = (4.0, 2.0);
    let n = (((rect.width() + gap) / (bw + gap)).floor() as usize).max(2);
    let h = rect.height().min(10.0);
    let top = rect.center().y - h / 2.0;
    let t = t as f32;
    let off = cell_off(pal);
    for i in 0..n {
        let u = i as f32 / (n - 1) as f32;
        let v = if frac < 0.0 {
            let head = (t * 0.6).fract() * 1.4 - 0.2;
            let dlt = head - u;
            if (0.0..0.25).contains(&dlt) {
                (1.0 - dlt / 0.25).powi(2)
            } else {
                0.0
            }
        } else if u <= frac {
            let edge = (-((frac - u) * 16.0)).exp();
            0.7 + 0.3 * edge + 0.12 * (0.5 + 0.5 * (t * 6.0 - u * 18.0).sin()) * (1.0 - edge)
        } else {
            0.0
        };
        let lit = if frac >= 0.0 && (frac - u).abs() < 1.0 / n as f32 { pal.spark() } else { pal.glow(u) };
        let x = rect.left() + i as f32 * (bw + gap);
        p.rect_filled(Rect::from_min_size(pos2(x, top), vec2(bw, h)), 1.0, mix(off, lit, v.min(1.0)));
    }
}

/// A sector map swept by a scanning beam (registry and disk scans). Sectors the beam has
/// passed glow faintly; a few flag in `flag` colour once `found` > 0.
pub fn scan_grid(p: &Painter, pal: &Palette, rect: Rect, t: f64, found: u64, flag: Color32) {
    let pitch = 9.0;
    let cols = (rect.width() / pitch) as i32;
    let rows = (rect.height() / pitch) as i32;
    let t = t as f32;
    let beam = (t * 0.45).fract();
    let off = cell_off(pal);
    let density = ((found as f32).sqrt() * 0.004).min(0.05);
    let x0 = rect.left() + (rect.width() - cols as f32 * pitch) / 2.0;
    let y0 = rect.top() + (rect.height() - rows as f32 * pitch) / 2.0;
    for j in 0..rows {
        for i in 0..cols {
            let u = i as f32 / cols.max(1) as f32;
            let q = pos2(x0 + (i as f32 + 0.5) * pitch, y0 + (j as f32 + 0.5) * pitch);
            let behind = beam - u;
            let near = if (0.0..0.12).contains(&behind) { (1.0 - behind / 0.12).powi(2) } else { 0.0 };
            let h = hash2(i, j, 3);
            let flagged = h < density && behind > 0.0;
            let flicker = 0.5 + 0.5 * (t * 3.0 + h * 20.0).sin();
            let (col, v) = if flagged {
                (flag, 0.7 + 0.3 * flicker)
            } else {
                (if near > 0.6 { pal.spark() } else { pal.glow(u) }, near * 0.95 + if behind > 0.0 { 0.16 + 0.1 * h } else { 0.0 })
            };
            p.rect_filled(Rect::from_center_size(q, vec2(pitch - 3.0, pitch - 3.0)), 1.0, mix(off.gamma_multiply(0.7), col, v.min(1.0)));
        }
    }
}

/// A bar chart of stacked blocks: each value is a column, revealed with a stagger.
pub fn bar_chart(p: &Painter, pal: &Palette, rect: Rect, values: &[f64], since: f32, highlight: Option<usize>) {
    if values.is_empty() {
        return;
    }
    let max = values.iter().cloned().fold(0.0, f64::max).max(1.0);
    let (bh, gap) = (3.0, 2.0);
    let rows = ((rect.height() + gap) / (bh + gap)).floor() as usize;
    let colw = rect.width() / values.len() as f32;
    let bw = (colw - 4.0).clamp(3.0, 16.0);
    let off = cell_off(pal);
    for (k, v) in values.iter().enumerate() {
        let reveal = motion::ease_out((since - k as f32 * 0.04) / 0.5);
        let lit_rows = ((v / max) as f32 * rows as f32 * reveal).round() as usize;
        let lit_rows = if *v > 0.0 { lit_rows.max(1) } else { 0 };
        let x = rect.left() + colw * (k as f32 + 0.5) - bw / 2.0;
        for r in 0..rows {
            let y = rect.bottom() - bh - r as f32 * (bh + gap);
            let on = r < lit_rows;
            let col = if on {
                let hc = pal.glow(r as f32 / rows as f32);
                if highlight == Some(k) {
                    if r + 1 == lit_rows {
                        pal.spark()
                    } else {
                        hc
                    }
                } else {
                    hc.gamma_multiply(0.6)
                }
            } else {
                off.gamma_multiply(0.5)
            };
            p.rect_filled(Rect::from_min_size(pos2(x, y), vec2(bw, bh)), 1.0, col);
        }
    }
}

/// The brand mark: three short columns of rain.
pub fn paint_mark(p: &Painter, pal: &Palette, rect: Rect, _t: f64) {
    let k = rect.width().min(rect.height()) / 100.0;
    let o = rect.center() - vec2(50.0, 50.0) * k;
    for (x, y, r, part) in crate::theme::MARK {
        let c = match part {
            0 => crate::theme::MARK_TAIL,
            1 => pal.text,
            _ => crate::theme::MARK_CORE,
        };
        p.circle_filled(o + vec2(x, y) * k, r * k, c);
    }
}
