//! The machine at a glance, in the hub's first column, a card for each thing: the time with the battery; the processors
//! as a figure with their use and the memory's beside it; the network and the Bluetooth devices; the screen's brightness
//! and the sound, as sliders; the disks. Ported from `deskkit/mockup/free/classic.html`.
//!
//! What the machine does not have is left out. This module asks ([`Set`]); the app changes the machine.

use std::collections::VecDeque;

use egui::{Color32, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use fastframe_fonts::Weight;

use crate::{
    glyph::Glyph,
    hub::{At, Pen},
    system::{self, DeviceKind, History, Reading, Status, Volume},
    theme::oled,
};

/// The room between two cards.
const BETWEEN: f32 = 12.0;
/// The most Bluetooth devices listed.
const DEVICES: usize = 4;
/// The least traffic that fills the network graphs, in bytes a second.
const NET_FLOOR: u64 = 16 * 1024;

/// What the time and the date read.
pub struct Time<'a> {
    pub time: &'a str,
    pub date: &'a str,
}

/// Everything the column shows.
#[derive(Clone, Copy)]
pub struct Shown<'a> {
    pub reading: &'a Reading,
    pub history: &'a History,
    pub status: &'a Status,
}

/// A change to the machine asked for with a slider or its button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Set {
    /// The screen's, 0 to 1.
    Brightness(f32),
    /// The sound's level, 0 to 1.
    Output(f32),
    /// The microphone's.
    Input(f32),
    /// Mute the sound, or stop muting it.
    MuteOutput,
    MuteInput,
}

/// One slider's line.
#[derive(Clone, Copy)]
struct Slider {
    glyph: Glyph,
    level: f32,
    muted: bool,
    set: fn(f32) -> Set,
    mute: Option<Set>,
}

fn sliders(status: &Status) -> Vec<Slider> {
    let sound = |v: Volume, on: Glyph, off: Glyph, set: fn(f32) -> Set, mute| Slider {
        glyph: if v.muted { off } else { on },
        level: v.level,
        muted: v.muted,
        set,
        mute: Some(mute),
    };
    [
        status.brightness.map(|level| Slider {
            glyph: Glyph::Sun,
            level,
            muted: false,
            set: Set::Brightness,
            mute: None,
        }),
        status.output.map(|v| sound(v, Glyph::Volume, Glyph::Muted, Set::Output, Set::MuteOutput)),
        status.input.map(|v| sound(v, Glyph::Mic, Glyph::MicOff, Set::Input, Set::MuteInput)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Card {
    Clock,
    System,
    Network,
    Levels,
    Storage,
}

/// The height of a card at the draft's scale; 0 for one with nothing to show.
fn height(card: Card, shown: Shown<'_>) -> f32 {
    let status = shown.status;
    match card {
        Card::Clock => 136.0,
        Card::System => 276.0,
        Card::Network => {
            let wifi = if status.wifi.is_some() { 50.0 } else { 0.0 };
            let devices = status.bluetooth.as_ref().map_or(0, |b| b.devices.len().clamp(1, DEVICES));
            let list = if devices > 0 { 20.0 + devices as f32 * 30.0 } else { 0.0 };
            150.0 + wifi + list
        }
        Card::Levels => match sliders(status).len() {
            0 => 0.0,
            n => 23.0 + n as f32 * 43.0,
        },
        Card::Storage => 46.0 + shown.reading.disks.len() as f32 * 28.0,
    }
}

/// The cards in a column `rect`, where the draft's unit is `unit`; those that do not fit are left out from the foot up,
/// and the last one reaches the foot.
fn cards(rect: Rect, unit: f32, shown: Shown<'_>) -> Vec<(Card, Rect)> {
    let mut top = rect.top();
    let mut placed = Vec::new();
    for card in [Card::Clock, Card::System, Card::Network, Card::Levels, Card::Storage] {
        let high = height(card, shown) * unit;
        if high == 0.0 {
            continue;
        }
        if top + high > rect.bottom() + 0.5 {
            break;
        }
        placed.push((card, Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), high))));
        top += high + BETWEEN * unit;
    }
    if let Some((Card::Storage, last)) = placed.last_mut() {
        last.max.y = rect.bottom();
    }
    placed
}

/// Draws the column in `rect`, where the draft's unit is `unit`. Returns what a slider or its button asks for.
pub fn show(ui: &mut Ui, rect: Rect, unit: f32, time: Time<'_>, shown: Shown<'_>) -> Option<Set> {
    let pen = Pen::new(ui, unit);
    let mut set = None;
    for (card, rect) in cards(rect, unit, shown) {
        pen.card(rect, false);
        match card {
            Card::Clock => clock(&pen, rect, &time, shown.reading),
            Card::System => processors(&pen, rect, shown.reading),
            Card::Network => network(&pen, rect, shown),
            Card::Levels => set = levels(ui, &pen, rect, shown.status),
            Card::Storage => disks(&pen, rect, shown.reading),
        }
    }
    set
}

/// A point of a card: the draft's units from its top left corner.
fn at(pen: &Pen, card: Rect, x: f32, y: f32) -> Pos2 {
    card.min + vec2(x, y) * pen.unit
}

/// A point of a card, its `x` from the right edge.
fn from_right(pen: &Pen, card: Rect, x: f32, y: f32) -> Pos2 {
    pos2(card.right() - x * pen.unit, card.top() + y * pen.unit)
}

fn clock(pen: &Pen, card: Rect, time: &Time<'_>, r: &Reading) {
    let (u, room) = (pen.unit, card.width());
    pen.text(at(pen, card, 23.0, 54.0), At::Left, time.time, 68.0, Weight::SemiBold, oled::INK, room);
    pen.text(at(pen, card, 25.0, 106.0), At::Left, time.date, 16.0, Weight::Regular, oled::DIM, room);
    let Some(battery) = r.battery else { return };
    let reads = match r.seconds_left {
        Some(secs) => format!("{}% · {} left", battery.percent, duration(secs)),
        None if battery.plugged => format!("{}% · plugged in", battery.percent),
        None => format!("{}%", battery.percent),
    };
    let font = pen.font(13.0, Weight::Regular);
    let width = pen.painter.layout_no_wrap(reads.clone(), font, oled::INK).size().x + 48.0 * u;
    let right = from_right(pen, card, 25.0, 68.0);
    let pill = Rect::from_min_max(right - vec2(width, 16.0 * u), right + vec2(0.0, 16.0 * u));
    pen.plate(pill, 16.0, oled::RAISE);
    pen.border(pill, 16.0, oled::LINE);
    pen.glyph(Glyph::Battery(battery.percent), pos2(pill.left() + 21.0 * u, right.y), 18.0, oled::INK);
    pen.text(pos2(pill.left() + 36.0 * u, right.y), At::Left, &reads, 13.0, Weight::Regular, oled::INK, width);
}

fn processors(pen: &Pen, card: Rect, r: &Reading) {
    let mut beside = Vec::new();
    if let Some(degrees) = r.temperature {
        beside.push(format!("{degrees:.0} °C"));
    }
    if let Some(mhz) = r.frequency {
        beside.push(format!("{:.2} GHz", mhz as f32 / 1000.0));
    }
    pen.title(card, "System", &beside.join(" · "));
    // The draft's figure is 338 wide for the 346 of its own units.
    cradle(&pen.painter, at(pen, card, 25.0, 30.0), 0.977 * pen.unit, &r.cores);
    let values =
        [(Glyph::Cpu, format!("{:.0}%", r.cpu * 100.0), 129.0), (Glyph::Memory, system::human(r.ram_used), 173.0)];
    for (glyph, value, y) in values {
        pen.glyph(glyph, from_right(pen, card, 125.0, y), 18.0, oled::DIM);
        let right = from_right(pen, card, 21.0, y);
        pen.text(right, At::Right, &value, 22.0, Weight::SemiBold, oled::INK, card.width());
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
        painter.add(Shape::convex_polygon(points.to_vec(), fill, Stroke::new(scale, edge)));
    };
    // A box: its corner, its sizes, and the colours of its top, its two sides and its edges.
    let prism = |[x, y, z]: [f32; 3], [w, d, h]: [f32; 3], [top, front, side, edge]: [Color32; 4]| {
        let t = z + h;
        face([at(x, y + d, z), at(x + w, y + d, z), at(x + w, y + d, t), at(x, y + d, t)], front, edge);
        face([at(x + w, y, z), at(x + w, y + d, z), at(x + w, y + d, t), at(x + w, y, t)], side, edge);
        face([at(x, y, t), at(x + w, y, t), at(x + w, y + d, t), at(x, y + d, t)], top, edge);
    };
    let empty = [oled::GROUND, oled::GROUND, oled::GROUND, oled::EDGE];
    let full = [oled::INK, oled::ACCENT, Color32::from_rgb(0x57, 0x55, 0x5a), oled::GROUND];
    prism([-10.0, -8.0, -12.0], [WIDE + 10.0, LONG + 16.0, 8.0], empty);
    let wide = step * 26.0 / 34.0;
    for (i, load) in cores.iter().enumerate() {
        let x = i as f32 * step;
        let filled = load.clamp(0.03, 1.0);
        prism([x, 0.0, 0.0], [wide, LONG, 22.0], empty);
        prism([x, LONG * (1.0 - filled), 0.0], [wide, LONG * filled, 22.0], full);
    }
}

/// The network with what goes through it, and under it the Bluetooth devices.
fn network(pen: &Pen, card: Rect, shown: Shown<'_>) {
    let u = pen.unit;
    let room = card.width() - 42.0 * u;
    let mut beside = Vec::new();
    if let Some(wifi) = shown.status.wifi.as_ref().filter(|w| w.on && w.network.is_some()) {
        if let Some(signal) = wifi.signal {
            beside.push(format!("−{} dBm", signal.unsigned_abs()));
        }
        if let Some(mhz) = wifi.frequency {
            beside.push(format!("{:.1} GHz", mhz as f32 / 1000.0));
        }
    }
    pen.title(card, "Network", &beside.join(" · "));
    let mut top = 41.0;
    if let Some(wifi) = &shown.status.wifi {
        let joined = wifi.on && wifi.network.is_some();
        let centre = at(pen, card, 38.0, 61.0);
        pen.painter.circle_filled(centre, 17.0 * u, if joined { oled::INK } else { oled::RAISE });
        pen.glyph(Glyph::Wifi, centre, 18.0, if joined { oled::GROUND } else { oled::DIM });
        let name = wifi.network.as_deref().filter(|_| wifi.on).unwrap_or("Wi-Fi");
        let state = match &wifi.network {
            _ if !wifi.on => "Off",
            None => "Not connected",
            Some(_) => "Connected",
        };
        pen.text(at(pen, card, 67.0, 53.0), At::Left, name, 15.0, Weight::Medium, oled::INK, room - 46.0 * u);
        pen.text(at(pen, card, 67.0, 71.0), At::Left, state, 12.5, Weight::Regular, oled::DIM, room);
        top += 50.0;
    }
    let wide = (card.width() - 52.0 * u) / 2.0;
    let traffic = [
        (Glyph::Down, "Download", shown.reading.net_down, &shown.history.down),
        (Glyph::Up, "Upload", shown.reading.net_up, &shown.history.up),
    ];
    for (i, (glyph, name, now, past)) in traffic.into_iter().enumerate() {
        let min = at(pen, card, 21.0, top) + vec2(i as f32 * (wide + 10.0 * u), 0.0);
        let tile = Rect::from_min_size(min, vec2(wide, 107.0 * u));
        pen.plate(tile, 12.0, oled::RAISE);
        let inner = |x: f32, y: f32| tile.min + vec2(x, y) * u;
        pen.glyph(glyph, inner(22.0, 21.0), 16.0, oled::DIM);
        pen.text(inner(38.0, 20.0), At::Left, name, 14.0, Weight::Regular, oled::DIM, wide);
        let (value, scale) = rate(now);
        let width = pen.text(inner(14.0, 49.0), At::Left, &value, 22.0, Weight::SemiBold, oled::INK, wide);
        let after = inner(20.0, 52.0) + vec2(width, 0.0);
        pen.text(after, At::Left, scale, 13.0, Weight::Medium, oled::DIM, wide);
        let graph_room = Rect::from_min_size(inner(14.0, 70.0), vec2(wide - 28.0 * u, 26.0 * u));
        graph(&pen.painter, graph_room, past, u);
    }
    let Some(bluetooth) = &shown.status.bluetooth else { return };
    top += 117.0;
    pen.line(at(pen, card, 21.0, top), from_right(pen, card, 21.0, top));
    let row = |i: usize| top + 18.0 + i as f32 * 30.0;
    if !bluetooth.on || bluetooth.devices.is_empty() {
        pen.glyph(Glyph::Bluetooth, at(pen, card, 30.0, row(0)), 17.0, oled::DIM);
        let says = if bluetooth.on { "No Bluetooth device connected" } else { "Bluetooth is off" };
        pen.text(at(pen, card, 51.0, row(0)), At::Left, says, 14.0, Weight::Regular, oled::DIM, room);
        return;
    }
    let more = bluetooth.devices.len().saturating_sub(DEVICES);
    for (i, device) in bluetooth.devices.iter().take(DEVICES).enumerate() {
        let y = row(i);
        let glyph = match device.kind {
            DeviceKind::Headphones => Glyph::Headphones,
            DeviceKind::Mouse => Glyph::Mouse,
            DeviceKind::Keyboard => Glyph::Keyboard,
            DeviceKind::Other => Glyph::Bluetooth,
        };
        pen.glyph(glyph, at(pen, card, 30.0, y), 17.0, oled::DIM);
        let right = from_right(pen, card, 21.0, y);
        let taken = match device.battery {
            Some(charge) => {
                let reads = format!("{charge}%");
                pen.text(right, At::Right, &reads, 14.0, Weight::Regular, oled::INK, room);
                let end = from_right(pen, card, 71.0, y);
                let bar = Rect::from_min_max(end - vec2(64.0, 3.0) * u, end + vec2(0.0, 3.0 * u));
                pen.bar(bar, f32::from(charge) / 100.0);
                150.0 * u
            }
            None => pen.text(right, At::Right, "Connected", 14.0, Weight::Regular, oled::DIM, room) + 16.0 * u,
        };
        let name =
            if more > 0 && i + 1 == DEVICES { format!("{} and {more} more", device.name) } else { device.name.clone() };
        let room = room - 30.0 * u - taken;
        pen.text(at(pen, card, 51.0, y), At::Left, &name, 14.0, Weight::Regular, oled::INK, room);
    }
}

/// The screen's brightness, the sound and the microphone, each a slider; the button of the sound and the microphone
/// mutes.
fn levels(ui: &mut Ui, pen: &Pen, card: Rect, status: &Status) -> Option<Set> {
    let u = pen.unit;
    let mut set = None;
    for (i, slider) in sliders(status).into_iter().enumerate() {
        let y = 33.0 + i as f32 * 43.0;
        let id = ui.scope_id().with(("level", i));
        let centre = at(pen, card, 38.0, y);
        let button = Rect::from_center_size(centre, vec2(34.0, 34.0) * u);
        let on = !slider.muted;
        pen.painter.circle_filled(centre, 17.0 * u, if on { oled::INK } else { oled::RAISE });
        pen.glyph(slider.glyph, centre, 18.0, if on { oled::GROUND } else { oled::DIM });
        if let Some(mute) = slider.mute {
            let response = ui.interact(button, id.with("mute"), Sense::click());
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                set = Some(mute);
            }
        }
        let track = Rect::from_min_max(at(pen, card, 71.0, y - 4.0), from_right(pen, card, 83.0, y + 4.0));
        let response = ui.interact(track.expand2(vec2(0.0, 10.0 * u)), id, Sense::click_and_drag());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let mut level = slider.level.clamp(0.0, 1.0);
        if (response.clicked() || response.dragged())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            level = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
            set = Some((slider.set)(level));
        }
        pen.bar(track, level);
        let knob = pos2(track.left() + track.width() * level, track.center().y);
        pen.painter.circle_filled(knob, 11.0 * u, oled::GROUND);
        pen.painter.circle_filled(knob, 8.0 * u, if on { oled::INK } else { oled::ACCENT });
        let reads = if slider.muted { "Muted".into() } else { format!("{:.0}%", slider.level * 100.0) };
        let color = if on { oled::INK } else { oled::DIM };
        pen.text(from_right(pen, card, 21.0, y), At::Right, &reads, 14.0, Weight::Regular, color, card.width());
    }
    set
}

/// How full the disks are, and what they read and write.
fn disks(pen: &Pen, card: Rect, r: &Reading) {
    let u = pen.unit;
    let moved = |bytes| {
        let (value, scale) = rate(bytes);
        format!("{value} {scale}")
    };
    pen.title(card, "Storage", "");
    let beside = from_right(pen, card, 21.0, 23.0);
    pen.traffic(beside, &moved(r.disk_read), &moved(r.disk_write), 12.0, oled::DIM);
    for (i, disk) in r.disks.iter().enumerate() {
        let y = 50.0 + i as f32 * 28.0;
        let fraction = if disk.total == 0 { 0.0 } else { disk.used as f32 / disk.total as f32 };
        let reads = format!("{} / {} GB", gigabytes(disk.used), gigabytes(disk.total));
        let right = from_right(pen, card, 21.0, y);
        let width = pen.text(right, At::Right, &reads, 14.0, Weight::Regular, oled::DIM, card.width());
        pen.text(at(pen, card, 21.0, y), At::Left, &disk.mount, 14.0, Weight::Regular, oled::INK, 56.0 * u);
        let bar = Rect::from_min_max(
            at(pen, card, 85.0, y - 3.0),
            pos2(right.x - width.max(92.0 * u) - 12.0 * u, card.top() + (y + 3.0) * u),
        );
        pen.bar(bar, fraction);
    }
}

/// The past as a line, the newest at the right, scaled to its own largest.
fn graph(painter: &Painter, rect: Rect, past: &VecDeque<u64>, unit: f32) {
    let top = past.iter().copied().max().unwrap_or(0).max(NET_FLOOR) as f32;
    let step = rect.width() / (system::HISTORY - 1) as f32;
    let empty = system::HISTORY.saturating_sub(past.len());
    let points = past
        .iter()
        .enumerate()
        .map(|(i, &v)| pos2(rect.left() + (empty + i) as f32 * step, rect.bottom() - rect.height() * v as f32 / top));
    painter.add(Shape::line(points.collect(), Stroke::new(1.6 * unit, oled::INK)));
}

/// Bytes a second, as ("1.2", "MB/s") or ("38", "KB/s").
fn rate(bytes: u64) -> (String, &'static str) {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1.0 { (format!("{mb:.1}"), "MB/s") } else { (format!("{}", bytes / 1024), "KB/s") }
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

    fn status() -> Status {
        Status {
            output: Some(Volume { level: 0.5, muted: false }),
            input: Some(Volume { level: 0.5, muted: true }),
            brightness: Some(0.5),
            ..Default::default()
        }
    }

    #[test]
    fn the_cards_follow_each_other_and_the_last_reaches_the_foot() {
        let disk = Disk { mount: "/".into(), used: 1, total: 2 };
        let reading = Reading { disks: vec![disk], ..Default::default() };
        let (history, status) = (History::default(), status());
        let shown = Shown { reading: &reading, history: &history, status: &status };
        let column = Rect::from_min_size(pos2(24.0, 24.0), vec2(556.0, 1032.0));
        let placed = cards(column, 1.0, shown);
        assert_eq!(placed.len(), 5);
        assert_eq!(placed[1].1.top(), placed[0].1.bottom() + BETWEEN);
        assert_eq!(placed[4].1.bottom(), column.bottom());
        // Nothing to set: no card for it. A low column loses the last ones.
        let bare = Status::default();
        let shown = Shown { status: &bare, ..shown };
        assert!(cards(column, 1.0, shown).iter().all(|c| c.0 != Card::Levels));
        let low = Rect::from_min_size(Pos2::ZERO, vec2(556.0, 450.0));
        assert_eq!(cards(low, 1.0, shown).len(), 2);
    }

    /// What a click at `at` asks for.
    fn click(status: &Status, at: Pos2) -> Option<Set> {
        let ctx = egui::Context::default();
        let (reading, history) = (Reading::default(), History::default());
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 1100.0)));
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let mut set = None;
        for events in [vec![], vec![egui::Event::PointerMoved(at)], vec![button(true)], vec![button(false)]] {
            let input = egui::RawInput { screen_rect, events, ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| {
                let shown = Shown { reading: &reading, history: &history, status };
                let column = Rect::from_min_size(Pos2::ZERO, vec2(556.0, 1032.0));
                set = set.or(show(ui, column, 1.0, Time { time: "", date: "" }, shown));
            });
            output.textures_delta.clear();
        }
        set
    }

    #[test]
    fn a_click_on_a_slider_sets_it_and_on_its_button_mutes() {
        let status = status();
        let shown = Shown { reading: &Reading::default(), history: &History::default(), status: &status };
        let column = Rect::from_min_size(Pos2::ZERO, vec2(556.0, 1032.0));
        let card = cards(column, 1.0, shown).into_iter().find(|c| c.0 == Card::Levels).unwrap().1;
        // The middle of each track, then the sound's button.
        let middle = (card.left() + 71.0 + card.right() - 83.0) / 2.0;
        let line = |i: f32| card.top() + 33.0 + i * 43.0;
        assert_eq!(click(&status, pos2(middle, line(0.0))), Some(Set::Brightness(0.5)));
        assert_eq!(click(&status, pos2(middle, line(1.0))), Some(Set::Output(0.5)));
        assert_eq!(click(&status, pos2(card.left() + 38.0, line(1.0))), Some(Set::MuteOutput));
        assert_eq!(click(&status, pos2(card.left() + 38.0, line(0.0))), None);
    }

    #[test]
    fn durations_and_rates_read_naturally() {
        assert_eq!([duration(90), duration(15_000), duration(273_600)], ["1 m", "4 h 10 m", "3 d 4 h"]);
        assert_eq!(rate(2_500_000), ("2.4".into(), "MB/s"));
        assert_eq!(rate(39_000), ("38".into(), "KB/s"));
    }
}
