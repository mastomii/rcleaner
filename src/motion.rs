//! Motion: short, eased transitions for hover, selection and entrances. Everything is driven by
//! egui's per-id animation state: a widget says what it is now and the value glides there.

use egui::{Color32, Context, Id, Response, Ui};

/// Hover and press feedback.
pub const FAST: f32 = 0.12;
/// Selection pills, indicators and panels.
pub const MEDIUM: f32 = 0.2;
/// Dialogs and page entrances.
pub const SLOW: f32 = 0.28;

/// Cubic ease-out: quick start, soft landing.
pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Ease in-out (sine), for loops that should breathe.
pub fn ease_in_out(t: f32) -> f32 {
    0.5 - 0.5 * (std::f32::consts::PI * t.clamp(0.0, 1.0)).cos()
}

/// Back ease-out: a small overshoot for things that pop in.
pub fn ease_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

/// 0 → 1 while the pointer rests on `r`, eased both ways.
pub fn hover(ui: &Ui, r: &Response) -> f32 {
    ease_out(ui.ctx().animate_bool_with_time(r.id.with("motion-hover"), r.hovered(), FAST))
}

/// An eased 0/1 toggle for any state keyed by `id`.
pub fn toggle(ctx: &Context, id: Id, on: bool, secs: f32) -> f32 {
    ease_out(ctx.animate_bool_with_time(id.with("motion-toggle"), on, secs))
}

/// A number that glides to `target` (sliding indicators).
pub fn glide(ctx: &Context, id: Id, target: f32) -> f32 {
    ctx.animate_value_with_time(id.with("motion-glide"), target, MEDIUM)
}

/// A big number (bytes, counts) that chases its target exponentially, so fast-changing
/// counters roll smoothly instead of jumping. Returns the shown value.
pub fn chase(ctx: &Context, id: Id, target: f64, rate: f32) -> f64 {
    let key = id.with("motion-chase");
    let dt = ctx.input(|i| i.stable_dt).min(0.05) as f64;
    let cur = ctx.data_mut(|d| {
        let v = d.get_temp_mut_or_insert_with(key, || 0.0f64);
        let k = 1.0 - (-(rate as f64) * dt).exp();
        *v += (target - *v) * k;
        if (target - *v).abs() < 0.5 {
            *v = target;
        }
        *v
    });
    if cur != target {
        ctx.request_repaint();
    }
    cur
}

/// Jump a `chase` value straight to `v` (used when a counter is reset).
pub fn chase_set(ctx: &Context, id: Id, v: f64) {
    ctx.data_mut(|d| d.insert_temp(id.with("motion-chase"), v));
}

/// Seconds since whatever is drawn under `id` became visible: restarts when `id` was not drawn
/// on the previous frame, so a dialog replays its entrance each time it opens.
pub fn since_shown(ctx: &Context, id: Id) -> f32 {
    let (now, frame) = (ctx.input(|i| i.time), ctx.cumulative_pass_nr());
    let store = id.with("motion-shown");
    let start = ctx.data_mut(|d| {
        let entry = d.get_temp_mut_or_insert_with(store, || (frame, now));
        if entry.0 + 1 < frame {
            entry.1 = now;
        }
        entry.0 = frame;
        entry.1
    });
    let t = (now - start) as f32;
    if t < 1.2 {
        ctx.request_repaint();
    }
    t
}

/// Entrance progress of item `index` in a staggered list.
pub fn stagger(since: f32, index: usize) -> f32 {
    ease_out((since - index.min(24) as f32 * 0.025) / 0.3)
}

/// Mix two colours; `t` 0 gives `a`, 1 gives `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}
