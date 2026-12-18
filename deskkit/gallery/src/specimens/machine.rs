//! The machine's column and the processes.

use super::*;

/// A machine for the hub's panel, with a long process name and a busy past.
pub(super) fn fake_machine() -> (Reading, History) {
    let mut history = History::default();
    for i in 0..60 {
        let t = i as f32;
        let spike = if (39..46).contains(&i) { 0.45 } else { 0.0 };
        let cpu = 0.14 + 0.1 * (t / 3.0).sin() + 0.08 * (t / 1.3).sin() + spike;
        let down = if (21..34).contains(&i) { 0.8 } else { 0.06 } + 0.1 * t.sin().abs();
        let up = 0.05 + 0.3 * (t / 5.0).sin().abs();
        let bytes = |share: f32| (share * 3_000_000.0) as u64;
        history.push(&Reading {
            cpu: cpu.clamp(0.0, 1.0),
            net_down: bytes(down),
            net_up: bytes(up),
            ..Default::default()
        });
    }
    let gib = 1024 * 1024;
    let disk = |mount: &str, used, total| Disk { mount: mount.into(), used: used * gib, total: total * gib };
    let names = [
        "firefox",
        "rio",
        "compositor",
        "a-process-with-a-name-that-does-not-fit-in-a-narrow-panel",
        "mpd",
        "Telegram",
        "mpdgrid",
        "hub",
        "pipewire",
        "Xwayland",
        "iwd",
        "dbus-broker",
        "systemd",
        "wireplumber",
    ];
    let processes = names
        .iter()
        .enumerate()
        .map(|(i, name)| Process {
            pid: 1200 + 7 * i as u32,
            started: 0,
            name: (*name).into(),
            cpu: 0.08 / (i + 1) as f32,
            memory: 1_400_000 / (i as u64 * 5 % 12 + 1),
        })
        .collect();
    let reading = Reading {
        cpu: 0.12,
        cores: vec![0.34, 0.08, 0.61, 0.05, 0.12, 0.22, 0.03, 1.0],
        frequency: Some(3200),
        temperature: Some(54.0),
        load: 0.42,
        ram_used: 5 * gib,
        ram_total: 16 * gib,
        swap_used: 164 * 1024,
        swap_total: 8 * gib,
        disks: vec![disk("/", 290, 476), disk("/home", 750, 916)],
        disk_read: 1_258_000,
        disk_write: 86_000,
        net_down: 2_500_000,
        net_up: 39_000,
        battery: Some(Battery { percent: 82, plugged: false }),
        watts: Some(7.2),
        seconds_left: Some(15_000),
        processes,
        tasks: 412,
        uptime: 273_600,
    };
    (reading, history)
}

pub(super) const FAKE_TIME: monitor::Time<'static> = monitor::Time { time: "14:07", date: "Sat, 12 December" };

pub(super) fn device(name: &str, battery: Option<u8>, kind: DeviceKind) -> Device {
    Device { name: name.into(), battery, kind }
}

/// The links and levels of the fake machine, everything there and on.
pub(super) fn fake_status() -> Status {
    Status {
        wifi: Some(Wifi { on: true, network: Some("Homelab 5G".into()), signal: Some(-52), frequency: Some(5180) }),
        bluetooth: Some(Bluetooth {
            on: true,
            devices: vec![
                device("WH-1000XM4", Some(80), DeviceKind::Headphones),
                device("MX Master 3", Some(55), DeviceKind::Mouse),
                device("K380 Keyboard", None, DeviceKind::Keyboard),
            ],
        }),
        output: Some(Volume { level: 0.74, muted: false }),
        input: Some(Volume { level: 0.4, muted: true }),
        brightness: Some(0.6),
    }
}

/// The machine's cards on the fake machine with these links.
pub(super) fn fake_panel(ui: &mut Ui, reading: &Reading, history: &History, status: &Status) {
    let rect = lone_column(ui);
    monitor::show(ui, rect, FAKE_TIME, monitor::Shown { reading, history, status });
}

/// One column of the hub, alone at the left of the specimen.
pub(super) fn lone_column(ui: &mut Ui) -> egui::Rect {
    hub::look(ui, None);
    let room = ui.available_rect_before_wrap();
    let size = egui::vec2(556.0_f32.min(room.width() - 48.0), room.height().min(1032.0));
    egui::Rect::from_min_size(room.min + egui::vec2(24.0, 0.0), size)
}

/// The hub's panel alone: the clock and the machine.
pub(super) fn system_stats(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let (reading, history) = fake_machine();
    fake_panel(ui, &reading, &history, &fake_status());
}

/// The panel where much is off or missing: radios off, sound muted, several devices with long names, no battery, swap or
/// backlight.
pub(super) fn system_stats_bare(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let (mut reading, history) = fake_machine();
    (reading.battery, reading.watts, reading.seconds_left, reading.swap_total) = (None, None, None, 0);
    reading.disks.truncate(1);
    let headset = "A headset with a very long name of its own".to_string();
    let status = Status {
        wifi: Some(Wifi::default()),
        bluetooth: Some(Bluetooth {
            on: true,
            devices: vec![device(&headset, None, DeviceKind::Headphones), device("Mouse", Some(5), DeviceKind::Mouse)],
        }),
        output: Some(Volume { level: 0.3, muted: true }),
        input: None,
        brightness: None,
    };
    fake_panel(ui, &reading, &history, &status);
}

/// The panel on a low screen: its parts say less, and what is only looked at goes first.
pub(super) fn system_stats_low(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let (reading, history) = fake_machine();
    let status = fake_status();
    let mut rect = lone_column(ui);
    rect.set_height(rect.height().min(720.0));
    monitor::show(ui, rect, FAKE_TIME, monitor::Shown { reading: &reading, history: &history, status: &status });
}

/// The panel with nothing connected over Bluetooth and a single disk.
pub(super) fn system_stats_idle(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let (mut reading, history) = fake_machine();
    reading.disks.truncate(1);
    let status = Status { bluetooth: Some(Bluetooth { on: true, devices: Vec::new() }), ..fake_status() };
    fake_panel(ui, &reading, &history, &status);
}

/// The processes' column in each of its states: the one that works (its search hidden), a search typed, one just opened, the sort guide, the actions of a process
/// a signal that was refused, the libraries apart and, before they are read, waiting for them.
pub(super) fn fake_tasks() -> [Tasks; 8] {
    let mut all: [Tasks; 8] = Default::default();
    (all[5].split, all[6].split) = (true, true);
    let library = |name: &str, memory, users| Library { name: name.into(), memory, users };
    all[5].got(Split {
        apart: true,
        libraries: vec![
            library("libxul.so", 129_000, 13),
            library("libLLVM.so.23.1", 89_000, 8),
            library("libgallium-26.3.1-arch1.3.so", 50_000, 1),
            library("a-library-with-a-very-long-name-of-its-own.so.6.12.1", 30_000, 27),
            library("small libraries (412)", 61_000, 0),
        ],
        own: Default::default(),
    });
    all[1].prompt.open_search();
    all[1].prompt.query = "mpd".into();
    // Typing, with nothing typed yet: the field is shown, with its hint.
    all[7].prompt.open_search();
    all[2].prompt.mode = Mode::Sort;
    all[2].order = ProcessOrder::Cpu;
    let (reading, _) = fake_machine();
    all[3].ask(&reading.processes[3]);
    all[4].fail("systemd: Operation not permitted (os error 1)".into());
    all
}

pub(super) fn lone_tasks(ui: &mut Ui, st: &mut State, cx: &Ctx, state: usize) {
    let (reading, _) = fake_machine();
    let rect = lone_column(ui);
    // With the keys, or its states would all show the hints of a column that is looked at from the other.
    st.tasks[state].show(
        ui,
        Place { rect, keys: &Default::default(), focused: true, pointed: cx.pointed, help: false },
        &reading,
    );
}

pub(super) fn hub_tasks(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    lone_tasks(ui, st, cx, 0);
}

pub(super) fn hub_tasks_search(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    lone_tasks(ui, st, cx, 1);
}

pub(super) fn hub_tasks_typing(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    lone_tasks(ui, st, cx, 7);
}

pub(super) fn hub_tasks_sort(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    lone_tasks(ui, st, cx, 2);
}

pub(super) fn hub_tasks_actions(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    lone_tasks(ui, st, cx, 3);
}

pub(super) fn hub_tasks_failed(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    lone_tasks(ui, st, cx, 4);
}

pub(super) fn hub_tasks_libraries(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    lone_tasks(ui, st, cx, 5);
}

pub(super) fn hub_tasks_libraries_reading(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    lone_tasks(ui, st, cx, 6);
}
