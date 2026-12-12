//! The machine at a glance, as `btop` shows it but quiet: the clock, processors, memory, disks, network, battery and the
//! busiest processes, from a `system::Reading`. Ported from the draft `system-stats` (`HUB.panel` in
//! `deskkit/mockup/drafts/hub-parts.js`); the numbers are the ones there.
//!
//! The panel takes whatever room it is given: sections that do not fit are left out, the processes get as many rows as
//! are left, and a wide, low room holds two columns.

use std::collections::VecDeque;

use egui::{Align2, Color32, FontId, Rect, Sense, Ui, pos2, vec2};

use crate::{
    hub,
    system::{self, History, Reading},
    widgets::soft,
};

/// The space between sections and between the two columns.
const GAP: f32 = 14.0;
const COLUMN_GAP: f32 = 24.0;
/// A section's name line, a meter's line, a processor's and a process's.
const HEAD: f32 = 18.0;
const METER: f32 = 18.0;
const CORE: f32 = 14.0;
const PROCESS: f32 = 16.0;
/// The text of the panel.
const SMALL: f32 = 11.0;
/// The network graphs' height, and the least traffic that fills them, in bytes a second.
const NET: f32 = 32.0;
const NET_FLOOR: u64 = 16 * 1024;

/// What the time and the date read.
pub struct Time<'a> {
    pub time: &'a str,
    pub date: &'a str,
}

#[derive(Clone, Copy)]
enum Section {
    Clock,
    Cpu,
    Memory,
    Disks,
    Network,
    Battery,
}

/// The sizes that follow from the room.
#[derive(Clone, Copy)]
struct Fit {
    columns: usize,
    width: f32,
    time_size: f32,
    graph: f32,
    core_columns: usize,
}

fn fit(room: egui::Vec2) -> Fit {
    let two = room.x >= 640.0 && room.x > room.y * 1.2;
    let width = if two { ((room.x - COLUMN_GAP) / 2.0).floor() } else { room.x };
    Fit {
        columns: if two { 2 } else { 1 },
        width,
        time_size: (width * 0.2).min(room.y * if two { 0.17 } else { 0.11 }).round().clamp(40.0, 128.0),
        graph: (room.y * if two { 0.14 } else { 0.1 }).round().clamp(32.0, 160.0),
        core_columns: if width >= 420.0 { 4 } else { 2 },
    }
}

/// Draws the panel over the whole of the room that is left in `ui`.
pub fn show(ui: &mut Ui, time: Time<'_>, reading: &Reading, history: &History) {
    let (room, _) = ui.allocate_exact_size(ui.available_size().max(vec2(0.0, 0.0)), Sense::hover());
    let fit = fit(room.size());
    let column = |i: usize| {
        let left = room.left() + i as f32 * (fit.width + COLUMN_GAP);
        Rect::from_min_size(pos2(left, room.top()), vec2(fit.width, room.height()))
    };
    let first = [Section::Clock, Section::Cpu, Section::Memory];
    let second = [Section::Disks, Section::Network, Section::Battery];
    let all: Vec<Section> = first.iter().chain(&second).copied().collect();
    let columns: &[&[Section]] = if fit.columns == 2 { &[&first, &second] } else { &[&all] };
    for (i, sections) in columns.iter().enumerate() {
        let area = column(i);
        let mut y = area.top();
        for &section in *sections {
            let Some(height) = height(section, &fit, reading) else { continue };
            if y + height > area.bottom() + 0.5 {
                continue;
            }
            let rect = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), height));
            draw(ui, section, rect, &fit, &time, reading, history);
            y += height + GAP;
        }
        if i + 1 == columns.len() {
            processes(ui, Rect::from_min_max(pos2(area.left(), y), area.max), reading);
        }
    }
}

/// A section's height; `None` for what the machine does not have.
fn height(section: Section, fit: &Fit, r: &Reading) -> Option<f32> {
    let meters = |n: usize| HEAD + n as f32 * METER;
    Some(match section {
        Section::Clock => hub::clock_height(fit.time_size),
        Section::Cpu => HEAD + fit.graph + 4.0 + r.cores.len().div_ceil(fit.core_columns) as f32 * CORE,
        Section::Memory => meters(1 + usize::from(r.swap_total > 0)),
        Section::Disks => meters(r.disks.len()),
        Section::Network => HEAD + NET + CORE,
        Section::Battery => {
            r.battery?;
            METER
        }
    })
}

fn draw(ui: &mut Ui, section: Section, rect: Rect, fit: &Fit, time: &Time<'_>, r: &Reading, history: &History) {
    let below = |y: f32| Rect::from_min_max(pos2(rect.left(), rect.top() + y), rect.max);
    match section {
        Section::Clock => hub::place(ui, rect, |ui| hub::clock(ui, time.time, time.date, fit.time_size)),
        Section::Cpu => {
            let mut value = format!("{:.0}%", r.cpu * 100.0);
            if let Some(mhz) = r.frequency {
                value += &format!("  {:.2} GHz", mhz as f32 / 1000.0);
            }
            if let Some(degrees) = r.temperature {
                value += &format!("  {degrees:.0}°C");
            }
            value += &format!("  load {:.2}", r.load);
            head(ui, rect, "CPU", &value);
            let area = Rect::from_min_size(below(HEAD).min, vec2(rect.width(), fit.graph));
            graph(ui, area, history.cpu.iter().copied());
            cores(ui, below(HEAD + fit.graph + 4.0), fit.core_columns, &r.cores);
        }
        Section::Memory => {
            head(ui, rect, "Memory", "");
            let of = |used, total| format!("{} / {}", system::human(used), system::human(total));
            meter(ui, below(HEAD), "ram", share(r.ram_used, r.ram_total), &of(r.ram_used, r.ram_total));
            if r.swap_total > 0 {
                let value = of(r.swap_used, r.swap_total);
                meter(ui, below(HEAD + METER), "swap", share(r.swap_used, r.swap_total), &value);
            }
        }
        Section::Disks => {
            let value = format!("read {}  write {}", rate(r.disk_read), rate(r.disk_write));
            head(ui, rect, "Disks", &value);
            for (i, disk) in r.disks.iter().enumerate() {
                let value = format!("{} / {}", size(disk.used), size(disk.total));
                meter(ui, below(HEAD + i as f32 * METER), &disk.mount, share(disk.used, disk.total), &value);
            }
        }
        Section::Network => {
            head(ui, rect, "Network", "");
            let half = ((rect.width() - 8.0) / 2.0).floor();
            for (i, (name, now, past)) in
                [("down", r.net_down, &history.down), ("up", r.net_up, &history.up)].into_iter().enumerate()
            {
                let min = pos2(rect.left() + i as f32 * (half + 8.0), rect.top() + HEAD);
                traffic(ui, Rect::from_min_size(min, vec2(half, NET + CORE)), name, now, past);
            }
        }
        Section::Battery => {
            let Some(battery) = r.battery else { return };
            let mut value = format!("{}%", battery.percent);
            if let Some(watts) = r.watts {
                value += &format!("  {watts:.1} W");
            }
            if let Some(secs) = r.seconds_left {
                value += &format!("  {}", duration(secs));
            } else if battery.plugged {
                value += "  plugged";
            }
            meter(ui, rect, "battery", f32::from(battery.percent) / 100.0, &value);
        }
    }
}

fn share(used: u64, total: u64) -> f32 {
    if total == 0 { 0.0 } else { used as f32 / total as f32 }
}

/// Bytes a second, as "1.2 MB/s" or "38 KB/s".
fn rate(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1.0 { format!("{mb:.1} MB/s") } else { format!("{} KB/s", bytes / 1024) }
}

/// A disk's size: whole gigabytes once there are a hundred.
fn size(kib: u64) -> String {
    let gb = kib / (1024 * 1024);
    if gb >= 100 { format!("{gb} GB") } else { system::human(kib) }
}

/// "3 d 4 h", "4 h 10 m" or "12 m".
fn duration(secs: u64) -> String {
    let (d, h, m) = (secs / 86400, secs / 3600 % 24, secs / 60 % 60);
    match (d, h) {
        (0, 0) => format!("{m} m"),
        (0, _) => format!("{h} h {m} m"),
        _ => format!("{d} d {h} h"),
    }
}

/// Text at `at`, anchored by `align`.
fn text(ui: &Ui, at: egui::Pos2, align: Align2, s: &str, mono: bool, color: Color32) {
    let font = if mono { FontId::monospace(SMALL) } else { FontId::proportional(SMALL) };
    ui.painter().text(at, align, s, font, color);
}

/// One line of text cut with "…" to `rect`'s width, on its middle.
fn cut(ui: &Ui, rect: Rect, s: &str, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(s.to_string(), FontId::proportional(SMALL), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(pos2(rect.left(), rect.center().y - galley.size().y / 2.0), galley, color);
}

/// A section's name, and what it reads as a whole at the right.
fn head(ui: &Ui, rect: Rect, name: &str, value: &str) {
    let y = rect.top() + HEAD / 2.0;
    let visuals = ui.visuals();
    text(ui, pos2(rect.left(), y), Align2::LEFT_CENTER, name, false, visuals.strong_text_color());
    text(ui, pos2(rect.right(), y), Align2::RIGHT_CENTER, value, true, visuals.weak_text_color());
}

/// A thin bar across `rect`'s middle, filled to `fraction`.
fn bar(ui: &Ui, rect: Rect, fraction: f32) {
    if rect.width() <= 0.0 {
        return;
    }
    let track = Rect::from_min_size(pos2(rect.left(), rect.center().y - 1.5), vec2(rect.width(), 3.0));
    ui.painter().rect_filled(track, 0.0, ui.visuals().widgets.noninteractive.bg_stroke.color);
    let filled = Rect::from_min_size(track.min, vec2(track.width() * fraction.clamp(0.0, 1.0), 3.0));
    ui.painter().rect_filled(filled, 0.0, ui.visuals().weak_text_color());
}

/// A name, a bar and the value, on the line at `rect`'s top.
fn meter(ui: &Ui, rect: Rect, label: &str, fraction: f32, value: &str) {
    let line = Rect::from_min_size(rect.min, vec2(rect.width(), METER));
    // A narrow panel gives the bar up before the text.
    let (name, numbers) = (64.0_f32.min(line.width() * 0.2), 150.0_f32.min(line.width() * 0.55));
    cut(ui, Rect::from_min_size(line.min, vec2(name, METER)), label, soft(ui));
    let area = Rect::from_min_max(
        pos2(line.left() + name + 8.0, line.top()),
        pos2(line.right() - numbers - 8.0, line.bottom()),
    );
    bar(ui, area, fraction);
    let at = pos2(line.right(), line.center().y);
    text(ui, at, Align2::RIGHT_CENTER, value, true, ui.visuals().weak_text_color());
}

/// Columns of the past, the newest at the right, on a base line. Values are 0 to 1.
fn graph(ui: &Ui, rect: Rect, values: impl ExactSizeIterator<Item = f32>) {
    let painter = ui.painter();
    let base = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 1.0), rect.max);
    painter.rect_filled(base, 0.0, ui.visuals().widgets.noninteractive.bg_stroke.color);
    let step = rect.width() / system::HISTORY as f32;
    let empty = system::HISTORY.saturating_sub(values.len());
    let (fill, cap) = (ui.visuals().widgets.active.bg_fill, ui.visuals().weak_text_color());
    for (i, value) in values.enumerate() {
        let at = (empty + i) as f32;
        let (left, right) = (rect.left() + (at * step).round(), rect.left() + ((at + 1.0) * step).round() - 1.0);
        let height = (value.clamp(0.0, 1.0) * (rect.height() - 1.0)).round().max(1.0);
        let column = Rect::from_min_max(pos2(left, base.top() - height), pos2(right.max(left + 1.0), base.top()));
        painter.rect_filled(column, 0.0, fill);
        painter.rect_filled(Rect::from_min_size(column.min, vec2(column.width(), 1.0)), 0.0, cap);
    }
}

/// Every processor: its number, its load as a bar and as a number, filled column by column.
fn cores(ui: &Ui, rect: Rect, columns: usize, cores: &[f32]) {
    let rows = cores.len().div_ceil(columns);
    let width = ((rect.width() - 16.0 * (columns - 1) as f32) / columns as f32).floor();
    let weak = ui.visuals().weak_text_color();
    for (i, load) in cores.iter().enumerate() {
        let min = rect.min + vec2((i / rows) as f32 * (width + 16.0), (i % rows) as f32 * CORE);
        let line = Rect::from_min_size(min, vec2(width, CORE));
        let y = line.center().y;
        text(ui, pos2(line.left(), y), Align2::LEFT_CENTER, &i.to_string(), true, weak);
        let area = Rect::from_min_max(pos2(line.left() + 20.0, line.top()), pos2(line.right() - 36.0, line.bottom()));
        bar(ui, area, *load);
        let value = format!("{:.0}%", load * 100.0);
        text(ui, pos2(line.right(), y), Align2::RIGHT_CENTER, &value, true, weak);
    }
}

/// One direction of the network: its graph, scaled to its own largest, over its name and rate.
fn traffic(ui: &Ui, rect: Rect, name: &str, now: u64, past: &VecDeque<u64>) {
    let top = past.iter().copied().max().unwrap_or(0).max(NET_FLOOR) as f32;
    graph(ui, Rect::from_min_size(rect.min, vec2(rect.width(), NET)), past.iter().map(|&v| v as f32 / top));
    let y = rect.top() + NET + CORE / 2.0;
    let weak = ui.visuals().weak_text_color();
    text(ui, pos2(rect.left(), y), Align2::LEFT_CENTER, name, false, weak);
    text(ui, pos2(rect.right(), y), Align2::RIGHT_CENTER, &rate(now), true, weak);
}

/// The busiest processes, as many as fit; nothing where fewer than three would.
fn processes(ui: &Ui, rect: Rect, r: &Reading) {
    let rows = ((rect.height() - HEAD) / PROCESS).floor().max(0.0) as usize;
    let rows = rows.min(r.processes.len());
    if rows < 3 {
        return;
    }
    let value = format!("{} tasks  up {}", r.tasks, duration(r.uptime));
    head(ui, rect, "Processes", &value);
    let weak = ui.visuals().weak_text_color();
    for (i, p) in r.processes.iter().take(rows).enumerate() {
        let min = pos2(rect.left(), rect.top() + HEAD + i as f32 * PROCESS);
        let line = Rect::from_min_size(min, vec2(rect.width(), PROCESS));
        let y = line.center().y;
        cut(ui, Rect::from_min_max(line.min, pos2(line.right() - 128.0, line.bottom())), &p.name, soft(ui));
        let cpu = format!("{:.1}%", p.cpu * 100.0);
        text(ui, pos2(line.right() - 72.0, y), Align2::RIGHT_CENTER, &cpu, true, weak);
        text(ui, pos2(line.right(), y), Align2::RIGHT_CENTER, &system::human(p.memory), true, weak);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_low_room_holds_two_columns() {
        assert_eq!(fit(vec2(770.0, 1400.0)).columns, 1);
        assert_eq!(fit(vec2(1050.0, 525.0)).columns, 2);
        assert_eq!(fit(vec2(400.0, 700.0)).core_columns, 2);
    }

    #[test]
    fn durations_read_naturally() {
        assert_eq!([duration(90), duration(15_000), duration(273_600)], ["1 m", "4 h 10 m", "3 d 4 h"]);
    }
}
