//! Small line drawings that stand for words in the hub's panel, on a 16 point square. There is no icon font: each is a
//! few strokes.

use egui::{Color32, Painter, Pos2, Shape, Stroke, pos2, vec2};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glyph {
    Search,
    Lock,
    Wifi,
    Bluetooth,
    /// Filled to the charge, 0 to 100.
    Battery(u8),
    Volume,
    Muted,
    Mic,
    MicOff,
    Sun,
    Memory,
    Disk,
    Headphones,
    Mouse,
    Keyboard,
    Down,
    Up,
    Temperature,
    Frequency,
    Clock,
    Cpu,
    /// A screen, for a screenshot.
    Screen,
    Power,
    Restart,
    /// A door with an arrow out of it.
    Logout,
    /// A board with a clip, for the clipboard.
    Clipboard,
    /// A window with its title bar.
    Window,
    /// A framed picture, for the wallpaper.
    Picture,
    Phone,
    Gamepad,
    /// Two joined notes, for the music.
    Music,
}

/// Draws `glyph` centred on `centre`, `size` points square.
pub fn paint(painter: &Painter, glyph: Glyph, centre: Pos2, size: f32, color: Color32) {
    let scale = size / 16.0;
    let origin = centre - vec2(size, size) / 2.0;
    let at = |p: Pos2| origin + p.to_vec2() * scale;
    // The line grows with a glyph larger than the panel's at the draft's scale, 18 points.
    let stroke = Stroke::new(1.375 * (size / 17.0).max(1.0), color);
    let line = |points: &[(f32, f32)]| {
        let points = points.iter().map(|&(x, y)| at(pos2(x, y))).collect();
        painter.add(Shape::line(points, stroke));
    };
    let closed = |points: &[(f32, f32)]| {
        let points = points.iter().map(|&(x, y)| at(pos2(x, y))).collect();
        painter.add(Shape::closed_line(points, stroke));
    };
    let rect = |x: f32, y: f32, w: f32, h: f32| closed(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)]);
    // An arc of the circle at (x, y), from one angle to another in degrees, clockwise from three o'clock.
    let arc = |x: f32, y: f32, r: f32, from: f32, to: f32| {
        let steps = ((to - from).abs() / 15.0).ceil().max(2.0) as usize;
        let points = (0..=steps).map(|i| {
            let a = (from + (to - from) * i as f32 / steps as f32).to_radians();
            at(pos2(x + r * a.cos(), y + r * a.sin()))
        });
        painter.add(Shape::line(points.collect(), stroke));
    };
    let circle = |x: f32, y: f32, r: f32| arc(x, y, r, 0.0, 360.0);
    let speaker = || closed(&[(2.0, 6.0), (5.0, 6.0), (8.5, 3.0), (8.5, 13.0), (5.0, 10.0), (2.0, 10.0)]);
    let mic = || {
        arc(8.0, 4.0, 2.0, 180.0, 360.0);
        arc(8.0, 8.0, 2.0, 0.0, 180.0);
        line(&[(6.0, 4.0), (6.0, 8.0)]);
        line(&[(10.0, 4.0), (10.0, 8.0)]);
        arc(8.0, 8.0, 4.5, 0.0, 180.0);
        line(&[(8.0, 12.5), (8.0, 15.0)]);
    };
    match glyph {
        Glyph::Phone => {
            rect(4.5, 1.5, 7.0, 13.0);
            line(&[(7.0, 12.0), (9.0, 12.0)]);
        }
        Glyph::Gamepad => {
            closed(&[
                (4.5, 4.5),
                (11.5, 4.5),
                (14.0, 7.0),
                (15.0, 12.0),
                (12.5, 12.5),
                (10.5, 10.0),
                (5.5, 10.0),
                (3.5, 12.5),
                (1.0, 12.0),
                (2.0, 7.0),
            ]);
            line(&[(4.5, 7.5), (6.5, 7.5)]);
            line(&[(5.5, 6.5), (5.5, 8.5)]);
            line(&[(10.0, 7.5), (11.5, 7.5)]);
        }
        Glyph::Music => {
            circle(4.5, 12.0, 2.0);
            circle(11.5, 11.0, 2.0);
            line(&[(6.5, 12.0), (6.5, 4.0), (13.5, 3.0), (13.5, 11.0)]);
        }
        Glyph::Clipboard => {
            rect(3.5, 3.0, 9.0, 11.5);
            rect(6.0, 1.5, 4.0, 3.0);
        }
        Glyph::Window => {
            rect(2.0, 3.0, 12.0, 10.0);
            line(&[(2.0, 6.0), (14.0, 6.0)]);
        }
        Glyph::Picture => {
            rect(2.0, 3.0, 12.0, 10.0);
            line(&[(3.0, 11.5), (6.5, 8.0), (8.5, 10.0), (10.5, 8.5), (13.0, 11.0)]);
        }
        Glyph::Screen => {
            rect(1.5, 3.0, 13.0, 9.0);
            line(&[(5.5, 14.5), (10.5, 14.5)]);
        }
        Glyph::Power => {
            arc(8.0, 8.5, 5.5, 300.0, 600.0);
            line(&[(8.0, 1.5), (8.0, 8.0)]);
        }
        Glyph::Logout => {
            line(&[(8.0, 2.5), (2.5, 2.5), (2.5, 13.5), (8.0, 13.5)]);
            line(&[(6.0, 8.0), (14.0, 8.0)]);
            line(&[(11.0, 5.0), (14.0, 8.0), (11.0, 11.0)]);
        }
        Glyph::Restart => {
            arc(8.0, 8.0, 5.5, 0.0, 300.0);
            line(&[(10.5, 0.8), (10.75, 3.24), (8.3, 4.6)]);
        }
        Glyph::Lock => {
            rect(3.0, 7.0, 10.0, 7.0);
            arc(8.0, 5.0, 3.0, 180.0, 360.0);
            line(&[(5.0, 5.0), (5.0, 7.0)]);
            line(&[(11.0, 5.0), (11.0, 7.0)]);
        }
        Glyph::Search => {
            circle(7.0, 7.0, 4.8);
            line(&[(10.5, 10.5), (14.0, 14.0)]);
        }
        Glyph::Wifi => {
            arc(8.0, 12.9, 9.5, 227.0, 313.0);
            arc(8.0, 13.3, 6.0, 228.0, 312.0);
            arc(8.0, 13.6, 2.5, 236.0, 304.0);
        }
        Glyph::Bluetooth => {
            line(&[(4.5, 5.0), (11.5, 11.0), (8.0, 14.0), (8.0, 2.0), (11.5, 5.0), (4.5, 11.0)]);
        }
        Glyph::Battery(percent) => {
            rect(1.5, 5.0, 11.0, 6.0);
            line(&[(14.5, 7.0), (14.5, 9.0)]);
            let width = 8.0 * f32::from(percent.min(100)) / 100.0;
            let fill = egui::Rect::from_min_max(at(pos2(3.0, 6.5)), at(pos2(3.0 + width, 9.5)));
            painter.rect_filled(fill, 0.0, color);
        }
        Glyph::Volume => {
            speaker();
            arc(8.8, 8.0, 3.3, -50.0, 50.0);
        }
        Glyph::Muted => {
            speaker();
            line(&[(10.5, 6.0), (14.5, 10.0)]);
            line(&[(14.5, 6.0), (10.5, 10.0)]);
        }
        Glyph::Mic => mic(),
        Glyph::MicOff => {
            mic();
            line(&[(2.0, 2.0), (14.0, 14.0)]);
        }
        Glyph::Sun => {
            circle(8.0, 8.0, 2.8);
            for i in 0..8u8 {
                let a = (f32::from(i) * 45.0).to_radians();
                let (x, y) = (a.cos(), a.sin());
                line(&[(8.0 + 5.2 * x, 8.0 + 5.2 * y), (8.0 + 7.0 * x, 8.0 + 7.0 * y)]);
            }
        }
        Glyph::Memory => {
            rect(1.5, 3.0, 13.0, 8.5);
            for x in [4.0, 8.0, 12.0] {
                line(&[(x, 11.5), (x, 14.5)]);
            }
            for x in [4.5, 8.0, 11.5] {
                line(&[(x, 5.5), (x, 9.0)]);
            }
        }
        Glyph::Disk => {
            rect(2.0, 3.0, 12.0, 10.0);
            line(&[(2.0, 9.5), (14.0, 9.5)]);
            line(&[(11.0, 11.3), (12.0, 11.3)]);
        }
        Glyph::Headphones => {
            arc(8.0, 8.0, 5.5, 180.0, 360.0);
            line(&[(2.5, 8.0), (2.5, 11.0)]);
            line(&[(13.5, 8.0), (13.5, 11.0)]);
            rect(2.5, 9.5, 2.5, 4.0);
            rect(11.0, 9.5, 2.5, 4.0);
        }
        Glyph::Mouse => {
            arc(8.0, 6.0, 3.5, 180.0, 360.0);
            arc(8.0, 10.0, 3.5, 0.0, 180.0);
            line(&[(4.5, 6.0), (4.5, 10.0)]);
            line(&[(11.5, 6.0), (11.5, 10.0)]);
            line(&[(8.0, 2.5), (8.0, 7.0)]);
        }
        Glyph::Keyboard => {
            rect(1.5, 4.0, 13.0, 8.0);
            for x in [4.0, 7.5, 11.0] {
                line(&[(x, 6.5), (x + 1.0, 6.5)]);
            }
            line(&[(5.0, 9.5), (11.0, 9.5)]);
        }
        Glyph::Down => {
            line(&[(8.0, 2.0), (8.0, 13.0)]);
            line(&[(4.0, 9.0), (8.0, 13.0), (12.0, 9.0)]);
        }
        Glyph::Up => {
            line(&[(8.0, 14.0), (8.0, 3.0)]);
            line(&[(4.0, 7.0), (8.0, 3.0), (12.0, 7.0)]);
        }
        Glyph::Temperature => {
            arc(8.0, 3.5, 1.5, 180.0, 360.0);
            arc(8.0, 11.6, 3.0, -60.0, 240.0);
            line(&[(6.5, 3.5), (6.5, 9.0)]);
            line(&[(9.5, 3.5), (9.5, 9.0)]);
        }
        Glyph::Frequency => {
            line(&[(1.0, 8.0), (4.0, 8.0), (6.0, 3.0), (10.0, 13.0), (12.0, 8.0), (15.0, 8.0)]);
        }
        Glyph::Clock => {
            circle(8.0, 8.0, 6.0);
            line(&[(8.0, 4.5), (8.0, 8.0), (10.5, 9.5)]);
        }
        Glyph::Cpu => {
            rect(4.0, 4.0, 8.0, 8.0);
            for at in [6.5, 9.5] {
                line(&[(at, 1.5), (at, 4.0)]);
                line(&[(at, 12.0), (at, 14.5)]);
                line(&[(1.5, at), (4.0, at)]);
                line(&[(12.0, at), (14.5, at)]);
            }
        }
    }
}
