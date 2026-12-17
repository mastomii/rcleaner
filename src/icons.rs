//! Line icons drawn with the painter on a 24-unit grid (Lucide-like), crisp at any size and in
//! any colour. No font glyphs, no image files.

use egui::{epaint::PathStroke, pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Gauge,
    Sparkles,
    Registry,
    Rocket,
    Package,
    PieChart,
    Copy,
    History,
    Settings,
    Sun,
    Moon,
    Close,
    Check,
    Alert,
    Info,
    Trash,
    Folder,
    File,
    Search,
    Refresh,
    Play,
    Stop,
    ChevronRight,
    ChevronDown,
    Shield,
    Globe,
    Monitor,
    Window,
    Code,
    HardDrive,
    Bolt,
    External,
    Power,
    Filter,
    Clock,
    Broom,
    Cpu,
    Plus,
    Minus,
    Archive,
    Image,
    Film,
    Music,
    Doc,
    Gamepad,
    Chat,
    ShieldCheck,
}

/// Paint `icon` centred in `rect` with strokes of `color`.
pub fn paint(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let side = rect.width().min(rect.height());
    let s = side / 24.0;
    let o = rect.center() - vec2(12.0 * s, 12.0 * s);
    let at = |x: f32, y: f32| -> Pos2 { pos2(o.x + x * s, o.y + y * s) };
    let w = (1.75 * s).clamp(1.1, 2.4);
    let st = Stroke::new(w, color);
    let line = |pts: &[(f32, f32)]| {
        let v: Vec<Pos2> = pts.iter().map(|(x, y)| at(*x, *y)).collect();
        p.add(Shape::line(v, PathStroke::new(w, color)));
    };
    let closed = |pts: &[(f32, f32)]| {
        let v: Vec<Pos2> = pts.iter().map(|(x, y)| at(*x, *y)).collect();
        p.add(Shape::closed_line(v, PathStroke::new(w, color)));
    };
    let rrect = |x: f32, y: f32, ww: f32, hh: f32, r: f32| {
        p.rect_stroke(Rect::from_min_size(at(x, y), vec2(ww * s, hh * s)), r * s, st, StrokeKind::Middle);
    };
    let circle = |x: f32, y: f32, r: f32| {
        p.circle_stroke(at(x, y), r * s, st);
    };
    let dot = |x: f32, y: f32, r: f32| {
        p.circle_filled(at(x, y), r * s, color);
    };
    let arc = |cx: f32, cy: f32, r: f32, from: f32, to: f32| {
        let n = 20;
        let v: Vec<Pos2> = (0..=n)
            .map(|i| {
                let a = (from + (to - from) * i as f32 / n as f32).to_radians();
                at(cx + r * a.cos(), cy + r * a.sin())
            })
            .collect();
        p.add(Shape::line(v, PathStroke::new(w, color)));
    };
    match icon {
        Icon::Gauge => {
            arc(12.0, 14.0, 9.0, 160.0, 380.0);
            line(&[(12.0, 14.0), (16.0, 9.5)]);
            dot(12.0, 14.0, 1.6);
        }
        Icon::Sparkles => {
            closed(&[(10.0, 3.0), (11.6, 8.4), (17.0, 10.0), (11.6, 11.6), (10.0, 17.0), (8.4, 11.6), (3.0, 10.0), (8.4, 8.4)]);
            line(&[(18.0, 14.5), (18.0, 20.5)]);
            line(&[(15.0, 17.5), (21.0, 17.5)]);
            dot(19.0, 4.5, 1.2);
        }
        Icon::Registry => {
            closed(&[(12.0, 2.5), (20.5, 7.0), (20.5, 17.0), (12.0, 21.5), (3.5, 17.0), (3.5, 7.0)]);
            line(&[(3.5, 7.0), (12.0, 11.5), (20.5, 7.0)]);
            line(&[(12.0, 11.5), (12.0, 21.5)]);
        }
        Icon::Rocket => {
            closed(&[(12.0, 2.5), (15.5, 6.5), (15.5, 15.0), (8.5, 15.0), (8.5, 6.5)]);
            circle(12.0, 9.0, 1.6);
            line(&[(8.5, 11.5), (5.5, 14.5), (5.5, 17.5), (8.5, 15.0)]);
            line(&[(15.5, 11.5), (18.5, 14.5), (18.5, 17.5), (15.5, 15.0)]);
            line(&[(10.5, 18.0), (10.5, 21.0)]);
            line(&[(13.5, 18.0), (13.5, 21.0)]);
        }
        Icon::Package => {
            closed(&[(12.0, 2.5), (20.5, 7.0), (20.5, 17.0), (12.0, 21.5), (3.5, 17.0), (3.5, 7.0)]);
            line(&[(3.5, 7.0), (12.0, 11.5), (20.5, 7.0)]);
            line(&[(12.0, 11.5), (12.0, 21.5)]);
            line(&[(7.75, 4.75), (16.25, 9.25)]);
        }
        Icon::PieChart => {
            arc(12.0, 12.0, 9.0, -90.0, 270.0);
            line(&[(12.0, 3.0), (12.0, 12.0), (20.5, 15.0)]);
        }
        Icon::Copy => {
            rrect(8.0, 8.0, 13.0, 13.0, 2.0);
            line(&[(5.0, 16.0), (4.0, 16.0), (3.0, 15.0), (3.0, 4.0), (4.0, 3.0), (15.0, 3.0), (16.0, 4.0), (16.0, 5.0)]);
        }
        Icon::History => {
            arc(12.0, 12.0, 9.0, 200.0, 520.0);
            line(&[(2.6, 7.0), (3.6, 11.0), (7.4, 9.8)]);
            line(&[(12.0, 7.0), (12.0, 12.0), (15.5, 14.0)]);
        }
        Icon::Settings => {
            circle(12.0, 12.0, 3.0);
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                let (c, sn) = (a.cos(), a.sin());
                line(&[(12.0 + c * 6.2, 12.0 + sn * 6.2), (12.0 + c * 9.0, 12.0 + sn * 9.0)]);
            }
            circle(12.0, 12.0, 6.2);
        }
        Icon::Sun => {
            circle(12.0, 12.0, 4.0);
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                let (c, sn) = (a.cos(), a.sin());
                line(&[(12.0 + c * 7.0, 12.0 + sn * 7.0), (12.0 + c * 9.5, 12.0 + sn * 9.5)]);
            }
        }
        Icon::Moon => {
            arc(12.0, 12.0, 8.5, 70.0, 340.0);
            arc(15.5, 8.5, 6.0, 115.0, 300.0);
        }
        Icon::Close => {
            line(&[(6.0, 6.0), (18.0, 18.0)]);
            line(&[(18.0, 6.0), (6.0, 18.0)]);
        }
        Icon::Check => line(&[(4.5, 12.5), (9.5, 17.5), (19.5, 6.5)]),
        Icon::Alert => {
            closed(&[(12.0, 3.0), (21.5, 20.0), (2.5, 20.0)]);
            line(&[(12.0, 9.5), (12.0, 14.0)]);
            dot(12.0, 17.0, 1.1);
        }
        Icon::Info => {
            circle(12.0, 12.0, 9.0);
            line(&[(12.0, 11.0), (12.0, 16.5)]);
            dot(12.0, 7.8, 1.1);
        }
        Icon::Trash => {
            line(&[(3.5, 6.5), (20.5, 6.5)]);
            line(&[(9.0, 6.5), (9.0, 4.0), (15.0, 4.0), (15.0, 6.5)]);
            closed(&[(5.5, 6.5), (6.5, 20.5), (17.5, 20.5), (18.5, 6.5)]);
            line(&[(10.0, 10.5), (10.0, 16.5)]);
            line(&[(14.0, 10.5), (14.0, 16.5)]);
        }
        Icon::Folder => closed(&[(3.0, 6.0), (3.0, 19.0), (21.0, 19.0), (21.0, 8.0), (11.5, 8.0), (9.5, 5.0), (4.0, 5.0)]),
        Icon::File => {
            closed(&[(5.0, 3.0), (14.0, 3.0), (19.0, 8.0), (19.0, 21.0), (5.0, 21.0)]);
            line(&[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)]);
        }
        Icon::Search => {
            circle(10.5, 10.5, 6.5);
            line(&[(15.5, 15.5), (20.5, 20.5)]);
        }
        Icon::Refresh => {
            arc(12.0, 12.0, 8.0, 200.0, 470.0);
            line(&[(3.8, 4.5), (4.6, 9.3), (9.2, 8.3)]);
        }
        Icon::Play => closed(&[(7.0, 4.5), (19.0, 12.0), (7.0, 19.5)]),
        Icon::Stop => rrect(5.5, 5.5, 13.0, 13.0, 2.5),
        Icon::ChevronRight => line(&[(9.0, 5.5), (15.5, 12.0), (9.0, 18.5)]),
        Icon::ChevronDown => line(&[(5.5, 9.0), (12.0, 15.5), (18.5, 9.0)]),
        Icon::Shield => closed(&[(12.0, 2.5), (20.0, 5.5), (20.0, 11.5), (17.5, 17.0), (12.0, 21.5), (6.5, 17.0), (4.0, 11.5), (4.0, 5.5)]),
        Icon::ShieldCheck => {
            closed(&[(12.0, 2.5), (20.0, 5.5), (20.0, 11.5), (17.5, 17.0), (12.0, 21.5), (6.5, 17.0), (4.0, 11.5), (4.0, 5.5)]);
            line(&[(8.5, 12.0), (11.0, 14.5), (15.5, 9.5)]);
        }
        Icon::Globe => {
            circle(12.0, 12.0, 9.0);
            line(&[(3.0, 12.0), (21.0, 12.0)]);
            let v: Vec<Pos2> = (0..=20)
                .map(|i| {
                    let a = (-90.0 + 180.0 * i as f32 / 20.0f32).to_radians();
                    at(12.0 + 4.0 * a.cos(), 12.0 + 9.0 * a.sin())
                })
                .collect();
            p.add(Shape::line(v.clone(), PathStroke::new(w, color)));
            let v2: Vec<Pos2> = v.iter().map(|q| pos2(2.0 * at(12.0, 12.0).x - q.x, q.y)).collect();
            p.add(Shape::line(v2, PathStroke::new(w, color)));
        }
        Icon::Monitor => {
            rrect(2.5, 4.0, 19.0, 12.5, 2.0);
            line(&[(8.0, 20.5), (16.0, 20.5)]);
            line(&[(12.0, 16.5), (12.0, 20.5)]);
        }
        Icon::Window => {
            rrect(3.0, 4.0, 18.0, 16.0, 2.5);
            line(&[(3.0, 9.0), (21.0, 9.0)]);
            dot(6.0, 6.5, 0.9);
            dot(8.8, 6.5, 0.9);
        }
        Icon::Code => {
            line(&[(8.0, 6.5), (2.5, 12.0), (8.0, 17.5)]);
            line(&[(16.0, 6.5), (21.5, 12.0), (16.0, 17.5)]);
            line(&[(13.5, 4.5), (10.5, 19.5)]);
        }
        Icon::HardDrive => {
            rrect(2.5, 12.0, 19.0, 8.0, 2.0);
            line(&[(2.5, 14.0), (6.0, 4.5), (18.0, 4.5), (21.5, 14.0)]);
            dot(6.5, 16.0, 1.1);
            dot(10.0, 16.0, 1.1);
        }
        Icon::Bolt => closed(&[(13.0, 2.5), (4.5, 13.5), (11.5, 13.5), (10.5, 21.5), (19.5, 10.5), (12.5, 10.5)]),
        Icon::External => {
            line(&[(14.0, 3.5), (20.5, 3.5), (20.5, 10.0)]);
            line(&[(20.5, 3.5), (11.0, 13.0)]);
            line(&[(17.5, 14.0), (17.5, 20.5), (3.5, 20.5), (3.5, 6.5), (10.0, 6.5)]);
        }
        Icon::Power => {
            arc(12.0, 13.0, 8.0, -55.0, 235.0);
            line(&[(12.0, 2.5), (12.0, 11.0)]);
        }
        Icon::Filter => closed(&[(3.0, 4.5), (21.0, 4.5), (14.0, 12.5), (14.0, 19.5), (10.0, 17.5), (10.0, 12.5)]),
        Icon::Clock => {
            circle(12.0, 12.0, 9.0);
            line(&[(12.0, 7.0), (12.0, 12.0), (15.5, 14.0)]);
        }
        Icon::Broom => {
            line(&[(19.5, 2.5), (12.5, 11.5)]);
            closed(&[(10.0, 10.0), (15.5, 14.0), (13.0, 21.5), (3.0, 21.5), (4.5, 15.0)]);
            line(&[(7.0, 21.5), (8.5, 17.0)]);
            line(&[(10.5, 21.5), (11.5, 17.5)]);
        }
        Icon::Cpu => {
            rrect(5.5, 5.5, 13.0, 13.0, 2.0);
            rrect(9.0, 9.0, 6.0, 6.0, 1.0);
            for k in [9.5, 14.5] {
                line(&[(k, 2.5), (k, 5.5)]);
                line(&[(k, 18.5), (k, 21.5)]);
                line(&[(2.5, k), (5.5, k)]);
                line(&[(18.5, k), (21.5, k)]);
            }
        }
        Icon::Plus => {
            line(&[(12.0, 5.0), (12.0, 19.0)]);
            line(&[(5.0, 12.0), (19.0, 12.0)]);
        }
        Icon::Minus => line(&[(5.0, 12.0), (19.0, 12.0)]),
        Icon::Archive => {
            rrect(2.5, 3.5, 19.0, 5.0, 1.5);
            closed(&[(4.0, 8.5), (4.0, 20.5), (20.0, 20.5), (20.0, 8.5)]);
            line(&[(10.0, 12.5), (14.0, 12.5)]);
        }
        Icon::Image => {
            rrect(3.0, 3.0, 18.0, 18.0, 2.5);
            circle(9.0, 9.0, 1.8);
            line(&[(3.5, 17.5), (9.5, 12.5), (13.5, 16.0), (16.0, 13.5), (20.5, 17.5)]);
        }
        Icon::Film => {
            rrect(3.0, 3.0, 18.0, 18.0, 2.5);
            line(&[(7.5, 3.0), (7.5, 21.0)]);
            line(&[(16.5, 3.0), (16.5, 21.0)]);
            line(&[(3.0, 12.0), (21.0, 12.0)]);
        }
        Icon::Music => {
            line(&[(9.0, 18.0), (9.0, 5.0), (20.0, 3.0), (20.0, 16.0)]);
            circle(6.5, 18.0, 2.5);
            circle(17.5, 16.0, 2.5);
        }
        Icon::Doc => {
            closed(&[(5.0, 3.0), (14.0, 3.0), (19.0, 8.0), (19.0, 21.0), (5.0, 21.0)]);
            line(&[(8.5, 12.0), (15.5, 12.0)]);
            line(&[(8.5, 16.0), (15.5, 16.0)]);
        }
        Icon::Gamepad => {
            rrect(2.5, 7.0, 19.0, 11.0, 5.0);
            line(&[(7.5, 10.5), (7.5, 14.5)]);
            line(&[(5.5, 12.5), (9.5, 12.5)]);
            dot(15.5, 11.5, 1.1);
            dot(17.5, 13.8, 1.1);
        }
        Icon::Chat => closed(&[(4.0, 4.0), (20.0, 4.0), (20.0, 16.0), (10.0, 16.0), (5.5, 20.0), (5.5, 16.0), (4.0, 16.0)]),
    }
}

/// Allocate a square of `size` and paint the icon in it.
pub fn show(ui: &mut egui::Ui, icon: Icon, size: f32, color: Color32) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
    paint(ui.painter(), rect, icon, color);
    r
}
