//! The mini hub: a card the size of a large launcher, over the windows. A header of what is worth a glance (the time,
//! the battery, the processors, the memory, the connection; or what the tool shown says about itself) over the card
//! that takes the apps' place in the hub (`hub::apps_card`, `card::Card` and the tools'). Drafted in
//! `deskkit/mockup/free/mini.html`; sizes and positions are the ones there. It has no wallpaper.

use egui::{Align, Align2, Color32, Layout, Pos2, Rect, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use fastframe_fonts::Weight;

use crate::{
    card::{self, Level},
    hub,
    keys::Keymap,
    outputs::Change,
    system::Reading,
    text, widgets,
};

/// The card, in points.
pub const SIZE: Vec2 = vec2(760.0, 580.0);
/// The header's height; the rest is the list's card.
const HEAD: f32 = 150.0;
const RADIUS: f32 = 14.0;
/// What the screen around the card is covered with, so that the card stands out from the windows.
pub const DIM: Color32 = Color32::from_black_alpha(128);
/// Where the header's figures begin, right of the clock.
const BESIDE: f32 = 245.0;
/// From one of the brief's figures to the next, where the card has the room.
const STEP: f32 = 125.0;
/// The least the brief's last figure, the network's name, is left.
const NAME: f32 = 100.0;

/// Where the card and its two parts are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Areas {
    pub card: Rect,
    pub head: Rect,
    /// What a `card::Card` is drawn in.
    pub body: Rect,
}

/// The card in the middle of `rect`, smaller where `rect` is.
pub fn areas(rect: Rect) -> Areas {
    let card = Rect::from_center_size(rect.center(), SIZE.min(rect.size()));
    let split = card.top() + HEAD;
    let head = Rect::from_min_max(card.min, pos2(card.right(), split));
    let body = Rect::from_min_max(pos2(card.left(), split), card.max);
    Areas { card, head, body }
}

/// The compositor's default for the border of the focused window (`border.focused` in its `compositor.toml`).
pub const ACTIVE_BORDER: Color32 = Color32::from_rgb(0xee, 0xcd, 0x88);

/// The border of the focused window as `~/.config/desk/compositor.toml` sets it, `ACTIVE_BORDER` without it.
pub fn active_border() -> Color32 {
    let read = || -> Option<Color32> {
        let text = std::fs::read_to_string(base::config_home()?.join("desk/compositor.toml")).ok()?;
        let table: toml::Table = text.parse().ok()?;
        let digits = table.get("border")?.get("focused")?.as_str()?.strip_prefix('#')?;
        let value =
            u32::from_str_radix(digits.get(..6).filter(|_| digits.len() == 6 || digits.len() == 8)?, 16).ok()?;
        Some(Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8))
    };
    read().unwrap_or(ACTIVE_BORDER)
}

/// Paints the card: the ground's colour with round corners and a thin border in the compositor's colour for the
/// focused window, read again every few seconds. Around it nothing is painted.
pub fn frame(ui: &mut Ui, areas: &Areas) {
    let id = egui::Id::unique("mini-active-border");
    let now = std::time::Instant::now();
    let cached: Option<(std::time::Instant, Color32)> = ui.data(|data| data.get_temp(id));
    let color = match cached {
        Some((at, color)) if now.duration_since(at) < std::time::Duration::from_secs(3) => color,
        _ => {
            let color = active_border();
            ui.data_mut(|data| data.insert_temp(id, (now, color)));
            color
        }
    };
    frame_with(ui, areas, color);
}

/// `frame` with the border's colour given.
pub fn frame_with(ui: &mut Ui, areas: &Areas, border: Color32) {
    let line = Stroke::new(1.0, border);
    ui.painter().rect(areas.card, RADIUS, widgets::ground(ui), line, StrokeKind::Inside);
}

/// A line of text of the header, its middle at `at` from the header's corner.
#[allow(clippy::too_many_arguments)]
fn says(
    ui: &Ui,
    areas: &Areas,
    at: Pos2,
    side: Align2,
    text: &str,
    size: f32,
    weight: Weight,
    color: Color32,
    room: f32,
) {
    widgets::text(ui.painter(), areas.head.min + at.to_vec2(), side, text, size, weight, color, room);
}

/// The thin line under the header and the time and date at its left, whatever else it says.
fn clock(ui: &Ui, areas: &Areas, time: &str, date: &str) {
    let line = Stroke::new(1.0, widgets::outline(ui));
    ui.painter().hline(areas.card.shrink(hub::INSET).x_range(), areas.head.bottom() - 0.5, line);
    let (ink, dim, room) = (widgets::ink(ui), widgets::dim(ui), BESIDE - 35.0);
    says(ui, areas, pos2(19.0, 62.0), Align2::LEFT_CENTER, time, 50.0, Weight::SemiBold, ink, room);
    says(ui, areas, pos2(21.0, 104.0), Align2::LEFT_CENTER, date, 13.0, Weight::Regular, dim, room);
}

/// A name in small capitals and its figure under it, their middles at `lines` below `left` of the header.
fn figure(ui: &Ui, areas: &Areas, left: Pos2, room: f32, name: &str, (value, color): (&str, Color32), lines: [f32; 2]) {
    let at = |line: f32| pos2(left.x, left.y + line);
    let (name, dim) = (name.to_uppercase(), widgets::dim(ui));
    says(ui, areas, at(lines[0]), Align2::LEFT_CENTER, &name, 11.0, Weight::SemiBold, dim, room);
    says(ui, areas, at(lines[1]), Align2::LEFT_CENTER, value, 19.0, Weight::SemiBold, color, room);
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
    /// To be looked at: a low battery.
    low: bool,
}

/// The battery (where there is one), the processors, the memory and the connection.
fn stats(brief: &Brief<'_>) -> Vec<Stat> {
    let r = brief.reading;
    let mut stats = Vec::new();
    if let Some(battery) = r.battery {
        let under = battery.state(r.seconds_left).map_or_else(|| "On battery".into(), |s| text::capitalized(&s));
        let share = Some(f32::from(battery.percent) / 100.0);
        let value = format!("{}%", battery.percent);
        stats.push(Stat { name: "BATTERY", value, under, share, low: battery.low() });
    }
    let under = match r.temperature {
        Some(degrees) => format!("{degrees:.0} °C"),
        None if r.cores.is_empty() => String::new(),
        None => format!("{} threads", r.cores.len()),
    };
    stats.push(Stat { name: "CPU", value: format!("{:.0}%", r.cpu * 100.0), under, share: Some(r.cpu), low: false });
    let share = (r.ram_total > 0).then(|| r.ram_used as f32 / r.ram_total as f32);
    let under = format!("of {}", text::size(r.ram_total * 1024));
    stats.push(Stat { name: "MEMORY", value: text::size(r.ram_used * 1024), under, share, low: false });
    let Connection { name, detail } = brief.connection;
    let value = if name.is_empty() { "Offline".into() } else { name.clone() };
    stats.push(Stat { name: "NETWORK", value, under: detail.clone(), share: None, low: false });
    stats
}

/// From one of the brief's `count` figures to the next on a card `width` wide: closer together on a narrow one, so
/// that the last keeps its room.
fn step(width: f32, count: usize) -> f32 {
    let between = count.saturating_sub(1).max(1) as f32;
    ((width - 21.0 - BESIDE - NAME) / between).clamp(0.0, STEP)
}

/// The header with the time and the machine in brief.
pub fn brief(ui: &mut Ui, areas: &Areas, brief: Brief<'_>) {
    clock(ui, areas, brief.time, brief.date);
    let stats = stats(&brief);
    let last = stats.len() - 1;
    let step = step(areas.card.width(), stats.len());
    for (i, stat) in stats.iter().enumerate() {
        let x = BESIDE + i as f32 * step;
        // The last one, a name, has all the room that is left.
        let width = if i == last { areas.card.width() - 21.0 - x } else { (step - 21.0).max(0.0) };
        let color = card::battery_color(stat.low, widgets::ink(ui));
        figure(ui, areas, pos2(x, 0.0), width, stat.name, (&stat.value, color), [44.0, 68.0]);
        let dim = widgets::dim(ui);
        says(ui, areas, pos2(x, 95.0), Align2::LEFT_CENTER, &stat.under, 12.5, Weight::Regular, dim, width);
        if let Some(share) = stat.share {
            let rect = Rect::from_min_size(areas.head.min + vec2(x, 111.0), vec2(width, 6.0));
            let mut bar = ui.new_child(UiBuilder::new().max_rect(rect));
            widgets::bar(&mut bar, width, share, color);
        }
    }
}

/// The most figures [`info`] shows, in two rows.
const MOST: usize = 8;

/// The header with what a tool says about its subject beside the clock, as (name, value): up to three in a row, or four
/// where there are more than six; two rows at most.
pub fn info(ui: &mut Ui, areas: &Areas, time: &str, date: &str, pairs: &[(String, String)]) {
    clock(ui, areas, time, date);
    let pairs = &pairs[..pairs.len().min(MOST)];
    let across = match pairs.len() {
        0..=3 => pairs.len().max(1),
        4..=6 => 3,
        _ => 4,
    };
    let width = (areas.card.width() - 21.0 - BESIDE) / across as f32;
    let two = pairs.len() > across;
    for (i, (name, value)) in pairs.iter().enumerate() {
        let (row, column) = (i / across, i % across);
        let left = pos2(BESIDE + column as f32 * width, row as f32 * 58.0);
        let lines = if two { [32.0, 55.0] } else { [44.0, 68.0] };
        let ink = widgets::ink(ui);
        figure(ui, areas, left, width - 16.0, name, (value, ink), lines);
    }
}

/// The header of the processes: the time, and each processor's load as a bar.
pub fn cores(ui: &mut Ui, areas: &Areas, time: &str, date: &str, reading: &Reading) {
    clock(ui, areas, time, date);
    let right = areas.card.width() - 21.0;
    let dim = widgets::dim(ui);
    let name = format!("CPU {:.0}%", reading.cpu * 100.0);
    says(ui, areas, pos2(BESIDE, 30.0), Align2::LEFT_CENTER, &name, 11.0, Weight::SemiBold, dim, 160.0);
    let mut said = Vec::new();
    if let Some(mhz) = reading.frequency {
        said.push(text::ghz(mhz));
    }
    if let Some(degrees) = reading.temperature {
        said.push(format!("{degrees:.0} °C"));
    }
    said.push(format!("load {:.2}", reading.load));
    if reading.uptime > 0 {
        said.push(format!("up {}", text::duration(reading.uptime)));
    }
    let said = said.join(" · ");
    says(ui, areas, pos2(right, 30.0), Align2::RIGHT_CENTER, &said, 12.0, Weight::Regular, dim, 420.0);
    let size = vec2(right - BESIDE, 90.0);
    let room = Rect::from_min_size(areas.head.min + vec2(BESIDE, 46.0), size);
    let mut bars = ui.new_child(UiBuilder::new().max_rect(room));
    widgets::cores(&mut bars, &reading.cores, size);
}

/// A device in use: its name, its level (0 to 1, more where amplified) and whether it is silenced.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub name: String,
    pub level: Option<f32>,
    pub muted: bool,
}

/// The header of the sound: the time, and the output and the input in use, each with its mute button and its volume's
/// slider. Returns what one of them asks for, and whether of the input.
pub fn sound(
    ui: &mut Ui,
    areas: &Areas,
    time: &str,
    date: &str,
    output: Option<&Sound>,
    input: Option<&Sound>,
) -> Option<(bool, Change)> {
    clock(ui, areas, time, date);
    let width = areas.card.width() - 21.0 - BESIDE;
    let mut asked = None;
    for (is_input, device, top, none) in [(false, output, 38.0, "No output"), (true, input, 92.0, "No input")] {
        let id = ui.scope_id().with(("sound", is_input));
        let line = Rect::from_min_size(areas.head.min + vec2(BESIDE, top + 10.0), vec2(width, 28.0));
        let builder = UiBuilder::new().id_salt(id).max_rect(line).layout(Layout::left_to_right(Align::Center));
        let mut row = ui.new_child(builder);
        let Some(Sound { name, level, muted }) = device else {
            row.spacing_mut().item_spacing.x = 10.0;
            widgets::round(&mut row, None, card::sound_glyph(is_input, true), false);
            let dim = widgets::dim(&row);
            widgets::label(&mut row, none, 14.0, Weight::Regular, dim);
            continue;
        };
        let ink = widgets::ink(ui);
        let at = pos2(BESIDE + 38.0, top);
        says(ui, areas, at, Align2::LEFT_CENTER, name, 14.0, Weight::Medium, ink, width - 38.0);
        let control = Level { glyph: card::sound_glyph(is_input, *muted), level: *level, muted: *muted, mutes: true };
        if let Some(change) = control.show(&mut row, id, width) {
            asked = Some((is_input, change));
        }
    }
    asked
}

/// The keybinds list over the whole card, in two columns: `hub::keys`' list for a card that is wide and not tall.
pub fn keys(ui: &mut Ui, areas: &Areas, keys: &Keymap, sorts: &[(char, &str)], processes: bool) {
    let dim = widgets::dim(ui);
    let at = areas.card.min + vec2(21.0, 23.0);
    widgets::text(ui.painter(), at, Align2::LEFT_CENTER, "KEYS", 12.0, Weight::SemiBold, dim, areas.card.width());
    let pairs = hub::key_list(keys, sorts, hub::Extra { processes, notifications: false });
    let top = areas.card.top() + 49.0;
    let width = (areas.card.width() - 42.0 - 24.0) / 2.0;
    for (i, column) in pairs.chunks(pairs.len().div_ceil(2).max(1)).enumerate() {
        let left = areas.card.left() + 21.0 + i as f32 * (width + 24.0);
        let room = Rect::from_min_max(pos2(left, top), pos2(left + width, areas.card.bottom() - 17.0));
        hub::key_column(ui, room, if i == 0 { "keys" } else { "more keys" }, column, 13.0);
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
        assert_eq!(full.card.size(), SIZE);
        assert_eq!((full.head.bottom(), full.body.bottom()), (HEAD, SIZE.y));
        let small = room(380.0, 580.0);
        assert_eq!((small.card.size(), small.card.center()), (vec2(380.0, 580.0), pos2(190.0, 290.0)));
        // A larger screen does not make it larger.
        assert_eq!(room(1920.0, 1080.0).card.size(), SIZE);
        // About seven tenths of the card are the list's.
        assert!((full.body.height() / full.card.height() - 0.74).abs() < 0.05);
    }

    #[test]
    fn the_figures_close_up_on_a_narrow_card_and_leave_the_name_its_room() {
        assert_eq!(step(SIZE.x, 4), STEP);
        let narrow = step(633.0, 4);
        assert!(narrow < STEP);
        assert_eq!(633.0 - 21.0 - (BESIDE + 3.0 * narrow), NAME);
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
        assert_eq!(brief(&reading)[0].2, format!("{} left", text::duration(3700)));
    }
}
