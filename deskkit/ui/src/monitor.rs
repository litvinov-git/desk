//! The machine at a glance, in the hub's first column: the time with the battery over the date, the processors as a
//! figure with their use and the memory's beside it, the network and the Bluetooth devices, the screen's brightness and
//! the sound, and the disks, parted by rules that fade out towards their ends. Glyphs stand for words. Ported from
//! `deskkit/mockup/free/filled.html`; the positions inside a section are the ones there. The processes are `tasks`.
//!
//! The column is 440 units wide whatever it is on the screen, and its sections are spread from its head to its foot. In a
//! low room the sections that do not fit are left out. What the machine does not have is left out.

use std::collections::VecDeque;

use egui::{Color32, FontId, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};

use crate::{
    glyph::{self, Glyph},
    system::{self, DeviceKind, History, Reading, Status, Volume},
    theme::{self, quiet},
};

/// The column's width in its own units.
pub const WIDTH: f32 = 440.0;
/// The room over the first section and under the last: the hub's, 70 and 80 of the 560 its column is wide at 1080.
const HEAD: f32 = 70.0 * WIDTH / 560.0;
const FOOT: f32 = 80.0 * WIDTH / 560.0;
/// The least room between two sections.
const APART: f32 = 24.0;

const LINK_ROW: f32 = 28.0;
/// The most Bluetooth devices listed.
const DEVICES: usize = 4;
/// The least traffic that fills the network graphs, in bytes a second.
const NET_FLOOR: u64 = 16 * 1024;

/// Text sizes.
const TEXT: f32 = 14.0;
const SMALL: f32 = 12.0;
const DATE: f32 = 15.0;
const VALUE: f32 = 20.0;
const TIME: f32 = 104.0;

/// What the time and the date read.
pub struct Time<'a> {
    pub time: &'a str,
    pub date: &'a str,
}

/// Everything the panel shows.
#[derive(Clone, Copy)]
pub struct Shown<'a> {
    pub reading: &'a Reading,
    pub history: &'a History,
    pub status: &'a Status,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Section {
    Clock,
    Processors,
    Links,
    Levels,
    Disks,
}

impl Section {
    const ALL: [Self; 5] = [Self::Clock, Self::Processors, Self::Links, Self::Levels, Self::Disks];

    /// Where what a section draws starts below its own top, and how high that is.
    fn extent(self, shown: Shown<'_>) -> (f32, f32) {
        match self {
            Self::Clock => (70.0, 80.0),
            Self::Processors => (27.0, 225.0),
            // The network's three lines, or more devices than that.
            Self::Links => {
                let devices = shown.status.bluetooth.as_ref().map_or(0, |b| b.devices.len().min(DEVICES));
                (29.0, (devices.max(3) - 3) as f32 * LINK_ROW + 106.0)
            }
            Self::Levels => (24.0, 18.0),
            // A single disk is on the head's line.
            Self::Disks if shown.reading.disks.len() < 2 => (24.0, 18.0),
            Self::Disks => (27.0, 26.0 + shown.reading.disks.len() as f32 * LINK_ROW),
        }
    }
}

/// The sections that fit a column `height` units high, from the top, each with where its own top is; and the room between
/// two of them.
fn sections(height: f32, shown: Shown<'_>) -> (Vec<(Section, f32)>, f32) {
    let room = height - HEAD - FOOT;
    let high = |all: &[Section]| all.iter().map(|s| s.extent(shown).1).sum::<f32>();
    let mut count = Section::ALL.len();
    while count > 0 && high(&Section::ALL[..count]) + APART * (count - 1) as f32 > room {
        count -= 1;
    }
    let all = &Section::ALL[..count];
    let gap = (room - high(all)) / (count.max(2) - 1) as f32;
    let mut at = HEAD;
    let placed = all.iter().map(|&section| {
        let (inset, high) = section.extent(shown);
        let top = at - inset;
        at += high + gap;
        (section, top)
    });
    (placed.collect(), gap)
}

/// What the column is drawn with. Positions and sizes are the draft's: from the column's top left corner, `scale` times
/// as large on the screen.
struct Page<'a> {
    painter: &'a Painter,
    regular: egui::FontFamily,
    medium: egui::FontFamily,
    origin: Pos2,
    scale: f32,
    /// The column's edges.
    left: f32,
    right: f32,
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Right,
}

impl Page<'_> {
    /// Where a point of the draft is on the screen.
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.scale
    }

    fn area(&self, x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::from_min_size(self.at(x, y), vec2(width, height) * self.scale)
    }

    /// One line of text standing on `baseline`, from or up to `x`, cut with "…" at `room`. Returns its width.
    fn line(&self, at: Pos2, align: Align, s: &str, mut font: FontId, color: Color32, room: f32) -> f32 {
        let spacing = if font.size >= TIME { -3.0 * self.scale } else { 0.0 };
        font.size *= self.scale;
        let at = self.at(at.x, at.y);
        let mut job = egui::text::LayoutJob::simple_singleline(s.to_string(), font, color);
        job.sections.iter_mut().for_each(|s| s.format.extra_letter_spacing = spacing);
        job.wrap = egui::text::TextWrapping::truncate_at_width((room * self.scale).max(0.0));
        let galley = self.painter.layout_job(job);
        let rise = galley.rows.first().and_then(|r| r.glyphs.first().map(|g| r.pos.y + g.pos.y)).unwrap_or(0.0);
        let width = galley.size().x;
        let left = match align {
            Align::Left => at.x,
            Align::Right => at.x - width,
        };
        self.painter.galley(pos2(left, at.y - rise), galley, color);
        width / self.scale
    }

    fn text(&self, x: f32, baseline: f32, align: Align, s: &str, size: f32, color: Color32) -> f32 {
        let font = FontId::new(size, self.regular.clone());
        self.line(pos2(x, baseline), align, s, font, color, f32::INFINITY)
    }

    /// A name or a value on the line whose glyph is centred on `y`, cut at `room`.
    fn name(&self, x: f32, y: f32, s: &str, room: f32) {
        let font = FontId::new(TEXT, self.regular.clone());
        self.line(pos2(x, y + 5.0), Align::Left, s, font, quiet::INK, room);
    }

    fn glyph(&self, glyph: Glyph, x: f32, y: f32, size: f32, color: Color32) {
        glyph::paint(self.painter, glyph, self.at(x, y), size * self.scale, color);
    }

    /// A short bar, `fraction` of it lit.
    fn bar(&self, x: f32, y: f32, width: f32, fraction: f32) {
        self.painter.rect_filled(self.area(x, y - 4.0, width, 8.0), 0.0, quiet::TRACK);
        let lit = (width * fraction.clamp(0.0, 1.0)).round();
        self.painter.rect_filled(self.area(x, y - 4.0, lit, 8.0), 0.0, quiet::FILL);
    }

    /// The rule between two sections: nothing at its ends, faint in the middle.
    fn rule(&self, y: f32) {
        let mut mesh = Mesh::default();
        let middle = (self.left + self.right) / 2.0;
        for (x, color) in [
            (self.left, Color32::TRANSPARENT),
            (middle, Color32::from_white_alpha(77)),
            (self.right, Color32::TRANSPARENT),
        ] {
            mesh.colored_vertex(self.at(x, y), color);
            mesh.colored_vertex(self.at(x, y) + vec2(0.0, 1.0), color);
        }
        for first in [0, 2] {
            mesh.add_triangle(first, first + 1, first + 2);
            mesh.add_triangle(first + 1, first + 3, first + 2);
        }
        self.painter.add(Shape::mesh(mesh));
    }
}

/// Draws the panel over the whole of the room that is left in `ui`.
pub fn show(ui: &mut Ui, time: Time<'_>, shown: Shown<'_>) {
    let (room, _) = ui.allocate_exact_size(ui.available_size().max(vec2(0.0, 0.0)), Sense::hover());
    let scale = room.width() / WIDTH;
    if scale <= 0.0 {
        return;
    }
    let page = Page {
        painter: &ui.painter().with_clip_rect(room.expand(8.0)),
        regular: theme::figtree(ui.ctx(), 400),
        medium: theme::figtree(ui.ctx(), 500),
        origin: room.min,
        scale,
        left: 0.0,
        right: WIDTH,
    };
    let (sections, gap) = sections(room.height() / scale, shown);
    for (i, &(section, top)) in sections.iter().enumerate() {
        if i > 0 {
            page.rule(top + section.extent(shown).0 - gap / 2.0);
        }
        match section {
            Section::Clock => clock(&page, top, &time, shown.reading),
            Section::Processors => processors(&page, top, shown.reading),
            Section::Links => links(&page, top, shown),
            Section::Levels => levels(&page, top + 33.0, shown.status),
            Section::Disks => disks(&page, top, shown.reading),
        }
    }
}

fn clock(page: &Page, top: f32, time: &Time<'_>, r: &Reading) {
    let font = FontId::new(TIME, page.medium.clone());
    page.line(pos2(page.left - 4.0, top + 143.0), Align::Left, time.time, font, quiet::BRIGHT, f32::INFINITY);
    if let Some(battery) = r.battery {
        let reads = match r.seconds_left {
            Some(secs) => duration(secs),
            None if battery.plugged => "Plugged in".into(),
            None => format!("{}%", battery.percent),
        };
        let width = page.text(page.right, top + 103.0, Align::Right, &reads, TEXT, quiet::INK);
        page.glyph(Glyph::Battery(battery.percent), page.right - width - 17.0, top + 98.0, 18.0, quiet::INK);
    }
    page.text(page.right, top + 141.0, Align::Right, time.date, DATE, quiet::DIM);
}

fn processors(page: &Page, top: f32, r: &Reading) {
    let (left, right) = (page.left, page.right);
    let head = top + 36.0;
    page.glyph(Glyph::Cpu, left + 8.0, head, 18.0, quiet::INK);
    let mut x = right;
    if let Some(mhz) = r.frequency {
        let reads = format!("{:.2} GHz", mhz as f32 / 1000.0);
        x -= page.text(x, head + 5.0, Align::Right, &reads, TEXT, quiet::DIM) + 13.0;
        page.glyph(Glyph::Frequency, x, head, 16.0, quiet::DIM);
        x -= 22.0;
    }
    if let Some(degrees) = r.temperature {
        x -= page.text(x, head + 5.0, Align::Right, &format!("{degrees:.0}°"), TEXT, quiet::DIM) + 13.0;
        page.glyph(Glyph::Temperature, x, head, 16.0, quiet::DIM);
    }

    cradle(page.painter, page.at(left, top + 38.0), 0.92 * page.scale, &r.cores);
    let values = [
        (Glyph::Cpu, format!("{:.0}%", r.cpu * 100.0), top + 112.0),
        (Glyph::Memory, system::human(r.ram_used), top + 148.0),
    ];
    for (glyph, value, y) in values {
        page.glyph(glyph, right - 82.0, y, 18.0, quiet::INK);
        let font = FontId::new(VALUE, page.medium.clone());
        page.line(pos2(right, y + 7.0), Align::Right, &value, font, quiet::INK, f32::INFINITY);
    }
}

/// The processors as slabs standing in a tray, seen from a corner, each filled from the front to its load. However many
/// there are, the tray keeps its size.
fn cradle(painter: &Painter, origin: Pos2, scale: f32, cores: &[f32]) {
    const LONG: f32 = 90.0;
    const WIDE: f32 = 8.0 * 34.0;
    let step = WIDE / cores.len().max(1) as f32;
    let cos = 30f32.to_radians().cos();
    let at = |x: f32, y: f32, z: f32| origin + vec2(93.0 + (x - y) * cos, 30.0 + (x + y) / 2.0 - z) * scale;
    let face = |points: [Pos2; 4], fill: Color32, edge: Color32| {
        painter.add(Shape::convex_polygon(points.to_vec(), fill, Stroke::new(scale / 0.92, edge)));
    };
    // A box: its corner, its sizes, and the colours of its top, its two sides and its edges.
    let prism = |[x, y, z]: [f32; 3], [w, d, h]: [f32; 3], [top, front, side, edge]: [Color32; 4]| {
        let t = z + h;
        face([at(x, y + d, z), at(x + w, y + d, z), at(x + w, y + d, t), at(x, y + d, t)], front, edge);
        face([at(x + w, y, z), at(x + w, y + d, z), at(x + w, y + d, t), at(x + w, y, t)], side, edge);
        face([at(x, y, t), at(x + w, y, t), at(x + w, y + d, t), at(x, y + d, t)], top, edge);
    };
    let empty = [quiet::GROUND, quiet::GROUND, quiet::GROUND, quiet::EDGE];
    let full = [quiet::FILL, Color32::from_rgb(0x69, 0x69, 0x71), Color32::from_rgb(0x48, 0x48, 0x4f), quiet::GROUND];
    prism([-10.0, -8.0, -12.0], [WIDE + 10.0, LONG + 16.0, 8.0], empty);
    let wide = step * 26.0 / 34.0;
    for (i, load) in cores.iter().enumerate() {
        let x = i as f32 * step;
        let filled = load.clamp(0.03, 1.0);
        prism([x, 0.0, 0.0], [wide, LONG, 22.0], empty);
        prism([x, LONG * (1.0 - filled), 0.0], [wide, LONG * filled, 22.0], full);
    }
}

/// The network with what goes through it, and beside it Bluetooth with its devices.
fn links(page: &Page, top: f32, shown: Shown<'_>) {
    let (left, right) = (page.left, page.right);
    let column = left + (right - left) * 230.0 / WIDTH;
    let head = top + 38.0;
    if let Some(wifi) = &shown.status.wifi {
        let color = if wifi.network.is_some() { quiet::INK } else { quiet::DIM };
        page.glyph(Glyph::Wifi, left + 8.0, head, 18.0, color);
        let name = wifi.network.as_deref().filter(|_| wifi.on).unwrap_or("Wi-Fi");
        page.name(left + 30.0, head, name, column - left - 40.0);
        let mut details = Vec::new();
        if let Some(signal) = wifi.signal {
            details.push(format!("−{} dBm", signal.unsigned_abs()));
        }
        if let Some(mhz) = wifi.frequency {
            details.push(format!("{:.1} GHz", mhz as f32 / 1000.0));
        }
        let under = match &wifi.network {
            _ if !wifi.on => "off".into(),
            None => "not connected".into(),
            Some(_) => details.join(" · "),
        };
        page.text(left + 30.0, head + 23.0, Align::Left, &under, SMALL, quiet::DIM);
    }
    let both = [
        (Glyph::Down, shown.reading.net_down, &shown.history.down, top + 94.0),
        (Glyph::Up, shown.reading.net_up, &shown.history.up, top + 126.0),
    ];
    for (glyph, now, past, y) in both {
        page.glyph(glyph, left + 8.0, y, 16.0, quiet::DIM);
        page.name(left + 30.0, y, &rate(now), 80.0);
        graph(page.painter, page.area(left + 112.0, y - 9.0, 86.0, 18.0), past);
    }

    let Some(bluetooth) = &shown.status.bluetooth else { return };
    let color = if bluetooth.on { quiet::INK } else { quiet::DIM };
    page.glyph(Glyph::Bluetooth, column + 9.0, head, 18.0, color);
    if !bluetooth.on || bluetooth.devices.is_empty() {
        let says = if bluetooth.on { "none connected" } else { "off" };
        page.text(column + 31.0, head + 5.0, Align::Left, says, TEXT, quiet::DIM);
    }
    let more = bluetooth.devices.len().saturating_sub(DEVICES);
    if more > 0 {
        page.text(column + 31.0, head + 5.0, Align::Left, &format!("+{more}"), TEXT, quiet::DIM);
    }
    for (i, device) in bluetooth.devices.iter().take(DEVICES).enumerate() {
        let y = top + 70.0 + i as f32 * LINK_ROW;
        let glyph = match device.kind {
            DeviceKind::Headphones => Glyph::Headphones,
            DeviceKind::Mouse => Glyph::Mouse,
            DeviceKind::Keyboard => Glyph::Keyboard,
            DeviceKind::Other => Glyph::Bluetooth,
        };
        page.glyph(glyph, column + 9.0, y, 18.0, quiet::DIM);
        let mut end = right;
        if let Some(charge) = device.battery {
            page.bar(right - 24.0, y, 24.0, f32::from(charge) / 100.0);
            end = right - 32.0;
            end -= page.text(end, y + 5.0, Align::Right, &format!("{charge}%"), TEXT, quiet::DIM) + 8.0;
        }
        page.name(column + 31.0, y, &device.name, end - column - 31.0);
    }
}

/// The screen's brightness, the sound and the microphone, side by side.
fn levels(page: &Page, y: f32, status: &Status) {
    let sound = |v: Volume, on: Glyph, off: Glyph| {
        if v.muted { (off, 0.0, "off".into()) } else { (on, v.level, format!("{:.0}%", v.level * 100.0)) }
    };
    let shown = [
        status.brightness.map(|level| (Glyph::Sun, level, format!("{:.0}%", level * 100.0))),
        status.output.map(|v| sound(v, Glyph::Volume, Glyph::Muted)),
        status.input.map(|v| sound(v, Glyph::Mic, Glyph::MicOff)),
    ];
    let step = ((page.right - page.left - 132.0) / 2.0).max(0.0);
    for (i, (glyph, level, reads)) in shown.into_iter().flatten().enumerate() {
        let x = page.left + 9.0 + i as f32 * step;
        page.glyph(glyph, x, y, 18.0, quiet::INK);
        page.bar(x + 20.0, y, 56.0, level);
        page.text(x + 122.0, y + 5.0, Align::Right, &reads, TEXT, quiet::INK);
    }
}

/// What the disks read and write, and how full they are. A single one is on that line.
fn disks(page: &Page, top: f32, r: &Reading) {
    let (left, right) = (page.left, page.right);
    let single = r.disks.len() < 2;
    let head = top + if single { 33.0 } else { 36.0 };
    page.glyph(Glyph::Disk, left + 8.0, head, 18.0, quiet::INK);
    let mut x = left + 30.0;
    for (glyph, bytes) in [(Glyph::Down, r.disk_read), (Glyph::Up, r.disk_write)] {
        page.glyph(glyph, x + 5.0, head, 14.0, quiet::DIM);
        x += 14.0 + page.text(x + 14.0, head + 5.0, Align::Left, &rate(bytes), TEXT, quiet::DIM) + 12.0;
    }
    for (i, disk) in r.disks.iter().enumerate() {
        let y = if single { head } else { top + 72.0 + i as f32 * LINK_ROW };
        let fraction = if disk.total == 0 { 0.0 } else { disk.used as f32 / disk.total as f32 };
        let reads = format!("{} / {} GB", gigabytes(disk.used), gigabytes(disk.total));
        let width = page.text(right - 102.0, y + 5.0, Align::Right, &reads, TEXT, quiet::DIM);
        page.bar(right - 90.0, y, 90.0, fraction);
        if !single {
            page.name(left + 30.0, y, &disk.mount, right - left - 140.0 - width);
        }
    }
}

/// The past as a line, the newest at the right, scaled to its own largest.
fn graph(painter: &Painter, rect: Rect, past: &VecDeque<u64>) {
    let top = past.iter().copied().max().unwrap_or(0).max(NET_FLOOR) as f32;
    let step = rect.width() / (system::HISTORY - 1) as f32;
    let empty = system::HISTORY.saturating_sub(past.len());
    let points = past
        .iter()
        .enumerate()
        .map(|(i, &v)| pos2(rect.left() + (empty + i) as f32 * step, rect.bottom() - rect.height() * v as f32 / top));
    painter.add(Shape::line(points.collect(), Stroke::new(rect.height() / 12.0, quiet::FILL)));
}

/// Bytes a second, as "1.2 MB/s" or "38 KB/s".
fn rate(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1.0 { format!("{mb:.1} MB/s") } else { format!("{} KB/s", bytes / 1024) }
}

/// A size in kibibytes as gigabytes, without the unit.
fn gigabytes(kib: u64) -> String {
    let gb = kib as f64 / (1024.0 * 1024.0);
    if gb >= 10.0 { format!("{gb:.0}") } else { format!("{gb:.1}") }
}

/// "3 d 4 h", "4 h 10 m" or "12 m".
pub(crate) fn duration(secs: u64) -> String {
    let (d, h, m) = (secs / 86400, secs / 3600 % 24, secs / 60 % 60);
    match (d, h) {
        (0, 0) => format!("{m} m"),
        (0, _) => format!("{h} h {m} m"),
        _ => format!("{d} d {h} h"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::Disk;

    #[test]
    fn the_sections_are_spread_from_head_to_foot_and_a_low_room_loses_the_last() {
        let disk = |mount: &str| Disk { mount: mount.into(), used: 1, total: 2 };
        let reading = Reading { disks: vec![disk("/"), disk("/home")], ..Default::default() };
        let (history, status) = (History::default(), Status::default());
        let shown = Shown { reading: &reading, history: &history, status: &status };
        let height = 1080.0 * WIDTH / 560.0;
        let (placed, gap) = sections(height, shown);
        assert_eq!(placed.len(), 5);
        assert!(gap > APART);
        let ((first, top), (last, bottom)) = (placed[0], placed[4]);
        assert!((top + first.extent(shown).0 - HEAD).abs() < 0.01);
        let (inset, high) = last.extent(shown);
        assert!((bottom + inset + high - (height - FOOT)).abs() < 0.01);
        assert_eq!(sections(600.0, shown).0.len(), 3);
        assert!(sections(100.0, shown).0.is_empty());
    }

    #[test]
    fn durations_read_naturally() {
        assert_eq!([duration(90), duration(15_000), duration(273_600)], ["1 m", "4 h 10 m", "3 d 4 h"]);
    }
}
