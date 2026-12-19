//! The machine at a glance, in the hub's first column, a part for each thing, with no boxes around them: the time with
//! the battery; the processors' load, with the use of all of them and the memory's beside it; the network and the
//! Bluetooth devices; the screen's brightness and the sound, as sliders; the disks, at the column's foot. Ported from
//! `deskkit/mockup/free/focus-box.html`.
//!
//! What the machine does not have is left out. This module asks ([`Set`]); the app changes the machine.

use egui::{Align, Align2, Layout, Rect, Ui, UiBuilder, pos2, vec2};
use fastframe_fonts::Weight;

use crate::{
    card::{self, Level},
    glyph::Glyph,
    outputs::Change,
    system::{self, History, Reading, Status, Volume},
    text, widgets,
};

/// The room between two cards.
const BETWEEN: f32 = 12.0;
/// The room at a card's sides.
const SIDE: f32 = 21.0;
/// The most Bluetooth devices listed.
const DEVICES: usize = 4;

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
    let sound = |v: Volume, input, set: fn(f32) -> Set, mute| Slider {
        glyph: card::sound_glyph(input, v.muted),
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
        status.output.map(|v| sound(v, false, Set::Output, Set::MuteOutput)),
        status.input.map(|v| sound(v, true, Set::Input, Set::MuteInput)),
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

/// The cards, from the top of the column down.
const CARDS: [Card; 5] = [Card::Clock, Card::System, Card::Network, Card::Levels, Card::Storage];
/// The same, the ones kept first: where not all fit, the sliders are worth more than what is only looked at.
const KEPT: [Card; 5] = [Card::Clock, Card::Levels, Card::System, Card::Network, Card::Storage];

/// How much of a card is said, by the room the column has: all of it, or no list of devices.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Room {
    Full,
    Tight,
}

/// The height of a processors' row: a line of the figure beside its bar, which is as high.
const ROW: f32 = 28.0;
/// The space between the two rows.
const ROWS: f32 = 8.0;

/// The most that fits in a column `rect`: the first of the [`Room`]s that holds every card.
fn room(rect: Rect, shown: Shown<'_>) -> Room {
    let fits = |room| {
        let high = CARDS.map(|card| height(card, shown, room));
        let gaps = high.iter().filter(|&&h| h > 0.0).count().saturating_sub(1);
        high.iter().sum::<f32>() + gaps as f32 * BETWEEN <= rect.height() + 0.5
    };
    [Room::Full].into_iter().find(|&room| fits(room)).unwrap_or(Room::Tight)
}

/// The height of a card; 0 for one with nothing to show. With less `room` a card says less.
fn height(card: Card, shown: Shown<'_>, room: Room) -> f32 {
    let status = shown.status;
    match card {
        Card::Clock => 129.0,
        Card::System => 50.0 + 2.0 * ROW + ROWS,
        Card::Network => {
            let wifi = if status.wifi.is_some() { 50.0 } else { 0.0 };
            let devices = status.bluetooth.as_ref().map_or(0, |b| b.devices.len().clamp(1, DEVICES));
            let list = if devices > 0 && room < Room::Tight { 20.0 + devices as f32 * 30.0 } else { 0.0 };
            50.0 + wifi + list
        }
        Card::Levels => match sliders(status).len() {
            0 => 0.0,
            n => 23.0 + n as f32 * 43.0,
        },
        Card::Storage => 46.0 + shown.reading.disks.len() as f32 * 28.0,
    }
}

/// The cards in a column `rect`, the disks at its foot. A column too short for all of them makes them less ([`Room`]), then
/// leaves out what [`KEPT`] has last.
fn cards(rect: Rect, shown: Shown<'_>) -> Vec<(Card, Rect)> {
    let room = room(rect, shown);
    let mut left = rect.height() + BETWEEN + 0.5;
    let kept: Vec<Card> = KEPT
        .into_iter()
        .filter(|&card| {
            let high = height(card, shown, room);
            let fits = high > 0.0 && high + BETWEEN <= left;
            if fits {
                left -= high + BETWEEN;
            }
            fits
        })
        .collect();
    let mut top = rect.top();
    let mut placed = Vec::new();
    for card in CARDS.into_iter().filter(|c| kept.contains(c)) {
        let high = height(card, shown, room);
        placed.push((card, Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), high))));
        top += high + BETWEEN;
    }
    if let Some((Card::Storage, last)) = placed.last_mut() {
        *last = last.translate(vec2(0.0, rect.bottom() - last.bottom()));
    }
    placed
}

/// Draws the column in `rect`. Returns what a slider or its button asks for.
pub fn show(ui: &mut Ui, rect: Rect, time: Time<'_>, shown: Shown<'_>) -> Option<Set> {
    let mut set = None;
    let room = room(rect, shown);
    for (card, rect) in cards(rect, shown) {
        // Where the card's first line begins.
        let top = match card {
            Card::Clock => 0.0,
            Card::Levels => 19.0,
            _ => 13.0,
        };
        let inner = Rect::from_min_max(rect.min + vec2(SIDE, top), rect.max - vec2(SIDE, 0.0));
        let builder = UiBuilder::new().id_salt(("machine", card as u8)).max_rect(inner);
        let mut part = ui.new_child(builder.layout(Layout::top_down(Align::Min)));
        part.spacing_mut().item_spacing = vec2(8.0, 0.0);
        match card {
            Card::Clock => clock(&mut part, rect, &time, shown.reading),
            Card::System => processors(&mut part, shown.reading),
            Card::Network => network(&mut part, shown, room),
            Card::Levels => set = levels(&mut part, shown.status),
            Card::Storage => disks(&mut part, shown.reading),
        }
    }
    set
}

/// The time, large, the date under it and the battery at its right: beside the date in a column too narrow for it beside
/// the time.
fn clock(ui: &mut Ui, card: Rect, time: &Time<'_>, r: &Reading) {
    let (ink, dim, room) = (widgets::ink(ui), widgets::dim(ui), card.width());
    let at = |x: f32, y: f32| card.min + vec2(x, y);
    let painter = ui.painter();
    widgets::text(painter, at(20.0, 44.0), Align2::LEFT_CENTER, time.time, 68.0, Weight::SemiBold, ink, room);
    widgets::text(painter, at(21.0, 96.0), Align2::LEFT_CENTER, time.date, 16.0, Weight::Regular, dim, room);
    let Some(battery) = r.battery else { return };
    let color = card::battery_color(battery.low(), ink);
    let top = if room < 440.0 { 86.0 } else { 34.0 };
    let line = Rect::from_min_max(at(SIDE, top), pos2(card.right() - SIDE, card.top() + top + 20.0));
    let mut beside = ui.new_child(UiBuilder::new().max_rect(line).layout(Layout::right_to_left(Align::Center)));
    widgets::label(&mut beside, battery.says(r.seconds_left), 13.0, Weight::Regular, color);
    widgets::icon(&mut beside, Glyph::Battery(battery.percent), 18.0, color);
}

fn processors(ui: &mut Ui, r: &Reading) {
    let mut said = Vec::new();
    if let Some(degrees) = r.temperature {
        said.push(format!("{degrees:.0} °C"));
    }
    if let Some(mhz) = r.frequency {
        said.push(text::ghz(mhz));
    }
    if r.uptime > 0 {
        said.push(format!("up {}", text::duration(r.uptime)));
    }
    widgets::heading(ui, "System", |ui| beside(ui, &said.join(" · ")));
    ui.add_space(8.0);
    let (ink, dim) = (widgets::ink(ui), widgets::dim(ui));
    let width = ui.available_width();
    let rows: [(Glyph, String, Option<f32>); 2] = [
        (Glyph::Cpu, format!("{:.0}%", r.cpu * 100.0), None),
        (
            Glyph::Memory,
            text::size(r.ram_used * 1024),
            (r.ram_total > 0).then(|| r.ram_used as f32 / r.ram_total as f32),
        ),
    ];
    for (i, (glyph, value, share)) in rows.into_iter().enumerate() {
        if i > 0 {
            ui.add_space(ROWS);
        }
        ui.allocate_ui_with_layout(vec2(width, ROW), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_size(vec2(width, ROW));
            widgets::icon(ui, glyph, 18.0, dim);
            // The bars are as high as the line of the figure at their right.
            let bars = vec2((width - 18.0 - 90.0 - 3.0 * 8.0).max(0.0), ROW);
            match share {
                Some(share) => widgets::bar_high(ui, bars, share, ink),
                None => widgets::cores(ui, &r.cores, bars),
            }
            let line = vec2(ui.available_width(), ROW);
            ui.allocate_ui_with_layout(line, Layout::right_to_left(Align::Center), |ui| {
                widgets::label(ui, value, 22.0, Weight::SemiBold, ink);
            });
        });
    }
}

/// The words at the right of a heading.
fn beside(ui: &mut Ui, says: &str) {
    let dim = widgets::dim(ui);
    widgets::label(ui, says, 12.0, Weight::Medium, dim);
}

/// The network with what goes through it, and under it the Bluetooth devices.
fn network(ui: &mut Ui, shown: Shown<'_>, room: Room) {
    let mut said = Vec::new();
    if let Some(wifi) = shown.status.wifi.as_ref().filter(|w| w.on && w.network.is_some()) {
        if let Some(signal) = wifi.signal {
            said.push(format!("−{} dBm", signal.unsigned_abs()));
        }
        if let Some(mhz) = wifi.frequency {
            said.push(text::ghz(mhz));
        }
    }
    let (r, wifi_said) = (shown.reading, said.join(" · "));
    widgets::heading(ui, "Network", |ui| rates(ui, [(Glyph::Up, r.net_up), (Glyph::Down, r.net_down)]));
    ui.add_space(8.0);
    let (ink, dim) = (widgets::ink(ui), widgets::dim(ui));
    if let Some(wifi) = &shown.status.wifi {
        let joined = wifi.on && wifi.network.is_some();
        let name = wifi.network.as_deref().filter(|_| wifi.on).unwrap_or("Wi-Fi");
        let state = match &wifi.network {
            _ if !wifi.on => "Off".into(),
            None => "Not connected".into(),
            Some(_) if wifi_said.is_empty() => "Connected".into(),
            Some(_) => format!("Connected · {wifi_said}"),
        };
        line(ui, 42.0, |ui| {
            widgets::round(ui, None, Glyph::Wifi, joined);
            ui.add_space(4.0);
            widgets::named(ui, name, &state);
        });
        ui.add_space(8.0);
    }
    let Some(bluetooth) = shown.status.bluetooth.as_ref().filter(|_| room < Room::Tight) else { return };
    ui.add_space(8.0);
    ui.add(egui::Separator::default().spacing(8.0));
    if !bluetooth.on || bluetooth.devices.is_empty() {
        let says = if bluetooth.on { "No Bluetooth device connected" } else { "Bluetooth is off" };
        line(ui, 30.0, |ui| {
            widgets::icon(ui, Glyph::Bluetooth, 17.0, dim);
            widgets::label(ui, says, 14.0, Weight::Regular, dim);
        });
        return;
    }
    let more = bluetooth.devices.len().saturating_sub(DEVICES);
    for (i, device) in bluetooth.devices.iter().take(DEVICES).enumerate() {
        let size = vec2(ui.available_width(), 30.0);
        ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
            ui.set_min_size(size);
            match device.battery {
                Some(charge) => {
                    let color = card::battery_color(charge <= system::LOW, ink);
                    widgets::column(ui, 40.0, |ui| {
                        widgets::label(ui, format!("{charge}%"), 14.0, Weight::Regular, color);
                    });
                    widgets::bar(ui, 62.0, f32::from(charge) / 100.0, color);
                }
                None => {
                    widgets::label(ui, "Connected", 14.0, Weight::Regular, dim);
                }
            }
            widgets::leading(ui, |ui| {
                widgets::icon(ui, device.kind.glyph(), 17.0, dim);
                ui.add_space(4.0);
                let name = if more > 0 && i + 1 == DEVICES {
                    format!("{} and {more} more", device.name)
                } else {
                    device.name.clone()
                };
                widgets::label(ui, name, 14.0, Weight::Regular, ink);
            });
        });
    }
}

/// What goes through, in the words at the right of a heading: each rate with its arrow.
fn rates(ui: &mut Ui, rates: [(Glyph, u64); 2]) {
    let dim = widgets::dim(ui);
    for (mark, bytes) in rates {
        widgets::label(ui, text::rate(bytes), 12.0, Weight::Medium, dim);
        widgets::icon(ui, mark, 12.0, dim);
    }
}

/// A line of a card, `height` high, filled from its left.
fn line(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui)) {
    let size = vec2(ui.available_width(), height);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_size(size);
        add(ui);
    });
}

/// The screen's brightness, the sound and the microphone, each a slider; the button of the sound and the microphone
/// mutes.
fn levels(ui: &mut Ui, status: &Status) -> Option<Set> {
    let mut set = None;
    ui.spacing_mut().item_spacing.y = 15.0;
    for (i, slider) in sliders(status).into_iter().enumerate() {
        let id = ui.scope_id().with(("level", i));
        let control =
            Level { glyph: slider.glyph, level: Some(slider.level), muted: slider.muted, mutes: slider.mute.is_some() };
        match control.show(ui, id, ui.available_width()) {
            Some(Change::Mute) => set = slider.mute,
            Some(Change::Level(level)) => set = Some((slider.set)(level)),
            None => {}
        }
    }
    set
}

/// How full the disks are, and what they read and write.
fn disks(ui: &mut Ui, r: &Reading) {
    let (ink, dim) = (widgets::ink(ui), widgets::dim(ui));
    widgets::heading(ui, "Storage", |ui| rates(ui, [(Glyph::Up, r.disk_write), (Glyph::Down, r.disk_read)]));
    ui.add_space(3.0);
    for disk in &r.disks {
        let size = vec2(ui.available_width(), 28.0);
        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_size(size);
            let fraction = if disk.total == 0 { 0.0 } else { disk.used as f32 / disk.total as f32 };
            line_column(ui, 56.0, |ui| {
                widgets::label(ui, &disk.mount, 14.0, Weight::Regular, ink);
            });
            widgets::bar(ui, (size.x - 56.0 - 100.0 - 16.0).max(0.0), fraction, ink);
            let reads = format!("{} / {} GB", gigabytes(disk.used), gigabytes(disk.total));
            widgets::column(ui, ui.available_width(), |ui| {
                widgets::label(ui, reads, 14.0, Weight::Regular, dim);
            });
        });
    }
}

/// A column of a line filled from its left: `width` wide, what is in it at its left.
fn line_column(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui)) {
    let size = vec2(width, ui.available_height());
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_size(size);
        add(ui);
    });
}

/// A size in kibibytes as gigabytes, without the unit.
fn gigabytes(kib: u64) -> String {
    let gb = kib as f64 / (1024.0 * 1024.0);
    if gb >= 10.0 { format!("{gb:.0}") } else { format!("{gb:.1}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::Disk;
    use egui::Pos2;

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
        let placed = cards(column, shown);
        assert_eq!(placed.len(), 5);
        assert_eq!(placed[1].1.top(), placed[0].1.bottom() + BETWEEN);
        assert_eq!(placed[4].1.bottom(), column.bottom());
        // Nothing to set: no card for it.
        let bare = Status::default();
        let without = Shown { status: &bare, ..shown };
        assert!(cards(column, without).iter().all(|c| c.0 != Card::Levels));
        // A low column leaves out cards, and keeps the sliders before what is only looked at.
        let lower = Rect::from_min_size(Pos2::ZERO, vec2(556.0, 450.0));
        let kept: Vec<_> = cards(lower, shown).iter().map(|c| c.0).collect();
        assert_eq!(kept, [Card::Clock, Card::System, Card::Levels]);
    }

    #[test]
    fn the_devices_are_listed_while_the_column_has_room_for_them() {
        let status = Status { bluetooth: Some(crate::system::Bluetooth { on: true, devices: Vec::new() }), ..status() };
        let reading = Reading { disks: vec![], ..Default::default() };
        let history = History::default();
        let shown = Shown { reading: &reading, history: &history, status: &status };
        let tall = |room| height(Card::Network, shown, room);
        assert!(tall(Room::Full) > tall(Room::Tight));
        let need = |room| CARDS.map(|c| height(c, shown, room)).iter().sum::<f32>() + 4.0 * BETWEEN;
        let column = |high: f32| Rect::from_min_size(Pos2::ZERO, vec2(556.0, high));
        assert!(room(column(need(Room::Full)), shown) == Room::Full);
        assert!(room(column(need(Room::Full) - 5.0), shown) == Room::Tight);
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
                set = set.or(show(ui, column, Time { time: "", date: "" }, shown));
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
        let card = cards(column, shown).into_iter().find(|c| c.0 == Card::Levels).unwrap().1;
        // The middle of each track (after the button, before the figure), then the sound's button.
        let middle = (card.left() + 59.0 + card.right() - 89.0) / 2.0;
        let line = |i: f32| card.top() + 33.0 + i * 43.0;
        assert_eq!(click(&status, pos2(middle, line(0.0))), Some(Set::Brightness(0.5)));
        assert_eq!(click(&status, pos2(middle, line(1.0))), Some(Set::Output(0.5)));
        assert_eq!(click(&status, pos2(card.left() + 35.0, line(1.0))), Some(Set::MuteOutput));
        assert_eq!(click(&status, pos2(card.left() + 35.0, line(0.0))), None);
    }
}
