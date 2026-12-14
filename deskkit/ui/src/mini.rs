//! The mini hub: a card the size of a large launcher, over the windows. A header of what is worth a glance (the time,
//! the battery, the processors, the memory, the connection; or what the tool shown says about itself) over the card
//! that takes the apps' place in the hub (`hub::apps_card`, `hub::card` and the tools'). Drafted in
//! `deskkit/mockup/free/mini.html`; sizes and positions are the ones there. It has no wallpaper.

use egui::{Color32, Pos2, Rect, Ui, Vec2, pos2, vec2};
use fastframe_fonts::Weight;

use crate::{
    glyph::Glyph,
    hub,
    keys::Keymap,
    monitor,
    outputs::Change,
    pen::{At, Pen},
    system::{self, Reading},
    theme::oled,
    widgets,
};

/// The card, at a scale of one.
pub const SIZE: Vec2 = vec2(760.0, 580.0);
/// The header's height; the rest is the list's card.
const HEAD: f32 = 150.0;
const RADIUS: f32 = 14.0;
/// What the screen around the card is covered with, so that the card stands out from the windows.
pub const DIM: Color32 = Color32::from_black_alpha(128);
/// The list's rows are a little smaller than the hub's on a large screen.
const LIST: f32 = 0.9;
/// Where the header's figures begin, right of the clock.
const BESIDE: f32 = 245.0;

/// Where the card and its two parts are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Areas {
    /// The draft's unit here.
    pub scale: f32,
    pub card: Rect,
    pub head: Rect,
    /// What a `hub::card` is drawn in.
    pub body: Rect,
}

/// The card as large as `rect` lets it be at its proportions, in the middle.
pub fn areas(rect: Rect) -> Areas {
    let scale = (rect.width() / SIZE.x).min(rect.height() / SIZE.y);
    let card = Rect::from_center_size(rect.center(), SIZE * scale);
    let split = card.top() + HEAD * scale;
    let head = Rect::from_min_max(card.min, pos2(card.right(), split));
    let body = Rect::from_min_max(pos2(card.left(), split), card.max);
    Areas { scale, card, head, body }
}

/// The unit of what is listed in the body: that of the card, with the UI zoom.
pub fn list_unit(areas: &Areas, ctx: &egui::Context) -> f32 {
    areas.scale * ctx.zoom_factor() * LIST
}

/// Gives `ui` the hub's colours and paints the card: black with round corners and a thin border. Around it nothing is
/// painted.
pub fn frame(ui: &mut Ui, areas: &Areas) {
    hub::colours(ui);
    let pen = Pen::new(ui, areas.scale);
    pen.plate(areas.card, RADIUS, oled::GROUND);
    pen.border(areas.card, RADIUS, oled::LINE);
}

/// The thin line under the header.
fn split(pen: &Pen, areas: &Areas) {
    let y = areas.head.bottom() - 0.5;
    let inset = 17.0 * areas.scale;
    pen.line(pos2(areas.card.left() + inset, y), pos2(areas.card.right() - inset, y));
}

/// The network in use: its name, empty without one, and what kind it is ("Wi-Fi · -52 dBm", "Wired").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Connection {
    pub name: String,
    pub detail: String,
}

/// What the header shows when no tool has more to say.
#[derive(Clone, Copy)]
pub struct Brief<'a> {
    pub time: &'a str,
    pub date: &'a str,
    pub reading: &'a Reading,
    pub connection: &'a Connection,
}

/// One figure of the header: its name, the figure, a word under it and, for a share, a bar.
struct Stat {
    name: &'static str,
    value: String,
    under: String,
    share: Option<f32>,
}

/// The battery (where there is one), the processors, the memory and the connection.
fn stats(brief: &Brief<'_>) -> Vec<Stat> {
    let r = brief.reading;
    let mut stats = Vec::new();
    if let Some(battery) = r.battery {
        let under = match r.seconds_left {
            Some(secs) => format!("{} left", monitor::duration(secs)),
            None if battery.plugged => "Plugged in".into(),
            None => "On battery".into(),
        };
        let share = Some(f32::from(battery.percent) / 100.0);
        stats.push(Stat { name: "BATTERY", value: format!("{}%", battery.percent), under, share });
    }
    let under = match r.temperature {
        Some(degrees) => format!("{degrees:.0} °C"),
        None if r.cores.is_empty() => String::new(),
        None => format!("{} threads", r.cores.len()),
    };
    stats.push(Stat { name: "CPU", value: format!("{:.0}%", r.cpu * 100.0), under, share: Some(r.cpu) });
    let share = (r.ram_total > 0).then(|| r.ram_used as f32 / r.ram_total as f32);
    let under = format!("of {}", system::human(r.ram_total));
    stats.push(Stat { name: "MEMORY", value: system::human(r.ram_used), under, share });
    let Connection { name, detail } = brief.connection;
    let value = if name.is_empty() { "Offline".into() } else { name.clone() };
    stats.push(Stat { name: "NETWORK", value, under: detail.clone(), share: None });
    stats
}

/// The header with the time and the machine in brief.
pub fn brief(ui: &mut Ui, areas: &Areas, brief: Brief<'_>) {
    let pen = Pen::new(ui, areas.scale);
    split(&pen, areas);
    clock(&pen, areas, brief.time, brief.date);
    let at = |x: f32, y: f32| areas.head.min + vec2(x, y) * areas.scale;
    let u = areas.scale;
    let stats = stats(&brief);
    let last = stats.len() - 1;
    for (i, stat) in stats.iter().enumerate() {
        let x = BESIDE + i as f32 * 125.0;
        // The last one, a name, has all the room that is left.
        let width = if i == last { 739.0 - x } else { 104.0 };
        figure(&pen, at(x, 0.0), width * u, stat.name, &stat.value, [44.0, 68.0]);
        pen.text(at(x, 95.0), At::Left, &stat.under, 12.5, Weight::Regular, oled::DIM, width * u);
        if let Some(share) = stat.share {
            pen.bar(Rect::from_min_size(at(x, 112.0), vec2(width, 4.0) * u), share);
        }
    }
}

/// The time and date at the header's left, whatever else it says.
fn clock(pen: &Pen, areas: &Areas, time: &str, date: &str) {
    let at = |x: f32, y: f32| areas.head.min + vec2(x, y) * areas.scale;
    let room = (BESIDE - 35.0) * areas.scale;
    pen.text(at(19.0, 62.0), At::Left, time, 50.0, Weight::SemiBold, oled::INK, room);
    pen.text(at(21.0, 104.0), At::Left, date, 13.0, Weight::Regular, oled::DIM, room);
}

/// A name in small capitals and its figure under it, their middles at `lines` below `left`.
fn figure(pen: &Pen, left: Pos2, room: f32, name: &str, value: &str, lines: [f32; 2]) {
    let y = |line: f32| pos2(left.x, left.y + line * pen.unit);
    let name = name.to_uppercase();
    pen.text(y(lines[0]), At::Left, &name, 11.0, Weight::SemiBold, oled::DIM, room);
    let color: Color32 = oled::INK;
    pen.text(y(lines[1]), At::Left, value, 19.0, Weight::SemiBold, color, room);
}

/// The most figures [`info`] shows, in two rows.
const MOST: usize = 8;

/// The header with what a tool says about its subject beside the clock, as (name, value): up to three in a row, or four
/// where there are more than six; two rows at most.
pub fn info(ui: &mut Ui, areas: &Areas, time: &str, date: &str, pairs: &[(String, String)]) {
    let pen = Pen::new(ui, areas.scale);
    split(&pen, areas);
    clock(&pen, areas, time, date);
    let u = areas.scale;
    let pairs = &pairs[..pairs.len().min(MOST)];
    let across = match pairs.len() {
        0..=3 => pairs.len().max(1),
        4..=6 => 3,
        _ => 4,
    };
    let width = (SIZE.x - 21.0 - BESIDE) / across as f32;
    let two = pairs.len() > across;
    for (i, (name, value)) in pairs.iter().enumerate() {
        let (row, column) = (i / across, i % across);
        let left = areas.head.min + vec2(BESIDE + column as f32 * width, row as f32 * 58.0) * u;
        let lines = if two { [32.0, 55.0] } else { [44.0, 68.0] };
        figure(&pen, left, (width - 16.0) * u, name, value, lines);
    }
}

/// The most processors whose figures are written under their bars.
const NUMBERED: usize = 16;

/// The header of the processes: the time, and each processor's load as a bar.
pub fn cores(ui: &mut Ui, areas: &Areas, time: &str, date: &str, reading: &Reading) {
    let pen = Pen::new(ui, areas.scale);
    split(&pen, areas);
    clock(&pen, areas, time, date);
    let u = areas.scale;
    let at = |x: f32, y: f32| areas.head.min + vec2(x, y) * u;
    let right = SIZE.x - 21.0;
    let name = format!("CPU {:.0}%", reading.cpu * 100.0);
    pen.text(at(BESIDE, 30.0), At::Left, &name, 11.0, Weight::SemiBold, oled::DIM, 160.0 * u);
    let mut said = Vec::new();
    if let Some(mhz) = reading.frequency {
        said.push(format!("{:.1} GHz", mhz as f32 / 1000.0));
    }
    if let Some(degrees) = reading.temperature {
        said.push(format!("{degrees:.0} °C"));
    }
    said.push(format!("load {:.2}", reading.load));
    if reading.uptime > 0 {
        said.push(format!("up {}", monitor::duration(reading.uptime)));
    }
    pen.text(at(right, 30.0), At::Right, &said.join(" · "), 12.0, Weight::Regular, oled::DIM, 420.0 * u);
    let count = reading.cores.len();
    if count == 0 {
        return;
    }
    let gap = if count > 32 { 1.0 } else { 4.0 };
    let width = ((right - BESIDE - gap * (count - 1) as f32) / count as f32).min(80.0);
    let numbered = count <= NUMBERED;
    let (top, bottom) = (46.0, if numbered { 112.0 } else { 128.0 });
    for (i, &load) in reading.cores.iter().enumerate() {
        let x = BESIDE + i as f32 * (width + gap);
        let room = Rect::from_min_max(at(x, top), at(x + width, bottom));
        let round = (width / 3.0).min(3.0);
        pen.plate(room, round, oled::RAISE);
        let lit = room.height() * load.clamp(0.0, 1.0);
        if lit >= 1.0 {
            let bar = Rect::from_min_max(pos2(room.left(), room.bottom() - lit), room.max);
            pen.plate(bar, round.min(lit / 2.0), oled::INK);
        }
        if numbered {
            let number = format!("{:.0}", load * 100.0);
            let middle = at(x + width / 2.0, 127.0);
            pen.text(middle, At::Center, &number, 11.0, Weight::Regular, oled::DIM, (width + gap) * u);
        }
    }
}

/// A device in use: its name, its level (0 to 1, more where amplified) and whether it is silenced.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub name: String,
    pub level: Option<f32>,
    pub muted: bool,
}

/// The header of the sound: the time, and the output and the input in use, each with its mute button and its volume's
/// slider, level with the time and the date. Returns what one of them asks for, and whether of the input.
pub fn sound(
    ui: &mut Ui,
    areas: &Areas,
    time: &str,
    date: &str,
    output: Option<&Sound>,
    input: Option<&Sound>,
) -> Option<(bool, Change)> {
    let pen = Pen::new(ui, areas.scale);
    split(&pen, areas);
    clock(&pen, areas, time, date);
    let u = areas.scale;
    let at = |x: f32, y: f32| areas.head.min + vec2(x, y) * u;
    let right = SIZE.x - 21.0;
    let left = BESIDE + 40.0;
    let mut asked = None;
    let devices = [
        (false, output, 49.0, [Glyph::Volume, Glyph::Muted], "No output"),
        (true, input, 86.0, [Glyph::Mic, Glyph::MicOff], "No input"),
    ];
    for (is_input, device, top, [glyph, silent], none) in devices {
        let centre = at(BESIDE + 14.0, top + 9.5);
        let id = ui.scope_id().with(("sound", is_input));
        let Some(Sound { name, level, muted }) = device else {
            pen.round(centre, 14.0, silent, false);
            pen.text(at(left, top + 9.5), At::Left, none, 14.0, Weight::Regular, oled::DIM, (right - left) * u);
            continue;
        };
        if pen.toggle(ui, id.with("mute"), centre, 14.0, if *muted { silent } else { glyph }, !muted) {
            asked = Some((is_input, Change::Mute));
        }
        pen.text(at(left, top), At::Left, name, 14.0, Weight::Medium, oled::INK, (right - left) * u);
        let Some(level) = *level else { continue };
        let track = Rect::from_min_max(at(left, top + 16.0), at(right - 56.0, top + 22.0));
        if let Some(level) = pen.slider(ui, id, track, level, !muted, 7.0) {
            asked = Some((is_input, Change::Level(level)));
        }
        let figure = if *muted { "Muted".to_string() } else { format!("{:.0}%", level * 100.0) };
        let color = if *muted { oled::DIM } else { oled::INK };
        pen.text(at(right, top + 19.0), At::Right, &figure, 12.5, Weight::Regular, color, 48.0 * u);
    }
    asked
}

/// The keybinds list over the whole card, in two columns: `hub::keys`' list for a card that is wide and not tall.
pub fn keys(ui: &mut Ui, areas: &Areas, keys: &Keymap, sorts: &[(char, &str)], processes: bool) {
    let u = areas.scale;
    Pen::new(ui, u).title(areas.card, "Keys", "", false);
    let pairs = hub::key_list(keys, sorts, processes);
    let top = areas.card.top() + 49.0 * u;
    let width = (areas.card.width() - 42.0 * u - 24.0 * u) / 2.0;
    for (i, column) in pairs.chunks(pairs.len().div_ceil(2).max(1)).enumerate() {
        let left = areas.card.left() + 21.0 * u + i as f32 * (width + 24.0 * u);
        let room = Rect::from_min_max(pos2(left, top), pos2(left + width, areas.card.bottom() - 17.0 * u));
        let mut inner = hub::list_ui(ui, room, if i == 0 { "keys" } else { "more keys" });
        inner.style_mut().text_styles.values_mut().for_each(|f| f.size = 13.0 * u);
        widgets::list(&mut inner, column, 13.0 * u, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::Battery;

    #[test]
    fn the_card_keeps_its_shape_in_any_room() {
        let room = |w, h| areas(Rect::from_min_size(Pos2::ZERO, vec2(w, h)));
        let full = room(760.0, 580.0);
        assert_eq!((full.scale, full.card.size()), (1.0, SIZE));
        assert_eq!((full.head.bottom(), full.body.bottom()), (HEAD, SIZE.y));
        let small = room(380.0, 580.0);
        assert_eq!((small.scale, small.card.center()), (0.5, pos2(190.0, 290.0)));
        // About seven tenths of the card are the list's.
        assert!((full.body.height() / full.card.height() - 0.74).abs() < 0.05);
    }

    #[test]
    fn a_machine_without_a_battery_or_a_network_has_no_hole() {
        let connection = Connection::default();
        let mut reading = Reading { cores: vec![0.0; 4], ram_total: 2048, ..Default::default() };
        let brief = |reading: &Reading| {
            let stats = stats(&Brief { time: "", date: "", reading, connection: &connection });
            stats.into_iter().map(|s| (s.name, s.value, s.under)).collect::<Vec<_>>()
        };
        let got = brief(&reading);
        assert_eq!(got.iter().map(|s| s.0).collect::<Vec<_>>(), ["CPU", "MEMORY", "NETWORK"]);
        assert_eq!((got[0].2.as_str(), got[2].1.as_str()), ("4 threads", "Offline"));
        reading.battery = Some(Battery { percent: 82, plugged: false });
        reading.seconds_left = Some(3700);
        assert_eq!(brief(&reading)[0].2, format!("{} left", monitor::duration(3700)));
    }
}
