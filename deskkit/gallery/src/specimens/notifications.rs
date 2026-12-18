//! The notifications: the popup in each of its states, the stack at the top centre, and the center in the hub's column.

use deskkit::notification::{self, Action, Center, Event as NoteEvent, Image, Notification, Textures, Urgency};
use egui::{Color32, ColorImage, Rect, pos2, vec2};

use super::*;

/// A picture of `side` pixels, each pixel made by `shade(x, y)` in 0 to 1.
fn picture(side: usize, shade: impl Fn(f32, f32) -> Color32) -> Arc<ColorImage> {
    let pixels =
        (0..side * side).map(|i| shade((i % side) as f32 / side as f32, (i / side) as f32 / side as f32)).collect();
    Arc::new(ColorImage::new([side, side], pixels))
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> Color32 {
    let at = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t.clamp(0.0, 1.0)) as u8;
    Color32::from_rgb(at(0), at(1), at(2))
}

/// A screenshot of a terminal: lines of text on a dark ground.
fn screenshot() -> Image {
    let lines = [(0.18, 0.46), (0.34, 0.7), (0.48, 0.58), (0.62, 0.64), (0.76, 0.3)];
    let pixels = picture(112, |x, y| {
        let line = lines.iter().position(|&(top, width)| (y - top).abs() < 0.025 && x > 0.08 && x < 0.08 + width);
        match line {
            Some(4) => Color32::from_rgb(0x99, 0xd1, 0xe8),
            Some(0) => Color32::from_rgb(0x6b, 0x6a, 0x73),
            Some(_) => Color32::from_rgb(0x3a, 0x3a, 0x42),
            None => Color32::from_rgb(0x0d, 0x0d, 0x10),
        }
    });
    Image { pixels, round: false }
}

/// An album's cover: a turning gradient with a ring.
fn cover() -> Image {
    let pixels = picture(112, |x, y| {
        let angle = (y - 0.65).atan2(x - 0.35) / std::f32::consts::TAU + 0.5;
        let ring = (((x - 0.5).powi(2) + (y - 0.5).powi(2)).sqrt() - 0.28).abs() < 0.008;
        let base = if angle < 0.5 {
            mix([0x2b, 0x3a, 0x5c], [0x8a, 0x6f, 0xb0], angle * 2.0)
        } else {
            mix([0x8a, 0x6f, 0xb0], [0xe8, 0xa0, 0x7a], angle * 2.0 - 1.0)
        };
        if ring { base.blend(Color32::from_white_alpha(0x66)) } else { base }
    });
    Image { pixels, round: false }
}

/// A person: a head and shoulders on a gradient, round.
fn face(from: [u8; 3]) -> Image {
    let pixels = picture(112, |x, y| {
        let ground = mix(from, [0xe8, 0xd1, 0x99], (x + y) / 2.0);
        let head = (x - 0.5).powi(2) + (y - 0.4).powi(2) < 0.04;
        let shoulders = (x - 0.5).powi(2) / 0.2 + (y - 1.05).powi(2) / 0.14 < 1.0 && y > 0.62;
        if head || shoulders { ground.blend(Color32::from_black_alpha(0x90)) } else { ground }
    });
    Image { pixels, round: true }
}

/// A file's preview: a sheet with lines of text.
fn sheet() -> Image {
    let pixels = picture(112, |x, y| {
        let line = x > 0.2 && x < 0.8 && y > 0.14 && y < 0.86 && (y * 112.0) as usize % 7 < 2;
        let sheet = if x + y < 1.1 { Color32::from_rgb(0xd6, 0xd5, 0xda) } else { Color32::from_rgb(0x9a, 0x99, 0xa0) };
        if line { Color32::from_rgb(0x3a, 0x39, 0x3d) } else { sheet }
    });
    Image { pixels, round: false }
}

/// The textures of the specimen's pictures, kept from frame to frame as the app keeps its own.
fn kept_textures(ui: &Ui, salt: &str) -> Arc<Mutex<Textures>> {
    let id = egui::Id::unique("notification textures").with(salt);
    ui.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<Textures>>>(id).clone())
}

fn note(id: u64, app: &str, title: &str, body: &str, time: &str) -> Notification {
    let (app, title, body, time) = (app.into(), title.into(), body.into(), time.into());
    Notification { id, app, title, body, time, ..Default::default() }
}

fn actions(of: &[(&str, &str)]) -> Vec<Action> {
    of.iter().map(|(id, name)| Action { id: (*id).into(), name: (*name).into() }).collect()
}

/// The popups' states: plain, long, critical, with a picture, a face, a cover, a progress, a time left.
fn popups() -> Vec<Notification> {
    let long_title = "Build of compositor, deskkit, hub and the lock failed: the linker could not find a library";
    let long_body = "error: linking with `cc` failed: exit status: 1, and then a very long explanation that goes on and on until it has to be cut";
    vec![
        note(1, "Backup", "Backup finished", "290 GB in 14 min, 0 errors.", "now"),
        Notification { ..note(2, "Terminal", long_title, long_body, "2 m") },
        Notification {
            urgency: Urgency::Critical,
            ..note(3, "Power", "Battery low", "8% left, about 12 minutes.", "4 m")
        },
        Notification {
            image: Some(screenshot()),
            expiry: Some(0.9),
            ..note(4, "Screenshot", "Screenshot saved", "Pictures/Screenshots/2026-12-18 14.07.png, copied", "now")
        },
        Notification {
            image: Some(face([0xe8, 0x99, 0x99])),
            expiry: Some(0.7),
            ..note(5, "Telegram", "Anna", "Are we still on for tonight? I booked the table for eight.", "1 m")
        },
        Notification { image: Some(cover()), ..note(6, "mpdgrid", "Nils Frahm: Says", "Spaces, track 3 of 9", "3 m") },
        Notification { progress: Some(0.74), ..note(7, "Volume", "Volume 74%", "", "") },
        Notification {
            image: Some(sheet()),
            expiry: Some(0.05),
            ..note(8, "Downloads", "report-q4.pdf", "Finished, 2.4 MB", "12 m")
        },
    ]
}

/// The popup in each state, in columns on the ground.
pub(super) fn notification_popup(ui: &mut Ui, _: &mut State, _: &Ctx) {
    hub::look(ui, None);
    let all = popups();
    let room = ui.max_rect();
    let textures = kept_textures(ui, "popup");
    let mut textures = textures.lock().unwrap_or_else(PoisonError::into_inner);
    // Columns of four, [`notification::WIDTH`] wide and 24 apart, in the middle of the page.
    let (columns, gap) = (all.len().div_ceil(4), 24.0);
    let left = room.center().x - (columns as f32 * notification::WIDTH + (columns - 1) as f32 * gap) / 2.0;
    for (c, group) in all.chunks(4).enumerate() {
        let mut y = room.top() + 24.0;
        for n in group {
            let height = notification::popup_height(ui, n);
            let at = Rect::from_min_size(
                pos2(left + c as f32 * (notification::WIDTH + gap), y),
                vec2(notification::WIDTH, height),
            );
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(at));
            let texture = textures.get(ui.ctx(), n);
            notification::popup(&mut child, n, texture.as_ref());
            y += height + 14.0;
        }
    }
}

/// The popups of the top centre, with the line that counts the rest.
pub(super) fn notification_stack(ui: &mut Ui, _: &mut State, _: &Ctx) {
    hub::look(ui, None);
    let shown: Vec<_> = popups().into_iter().filter(|n| (3..=6).contains(&n.id)).collect();
    let textures = kept_textures(ui, "stack");
    let mut textures = textures.lock().unwrap_or_else(PoisonError::into_inner);
    notification::stack(ui, ui.max_rect(), &shown, 4, &mut textures);
}

/// A single popup.
pub(super) fn notification_stack_one(ui: &mut Ui, _: &mut State, _: &Ctx) {
    hub::look(ui, None);
    let shown = [popups().remove(0)];
    let textures = kept_textures(ui, "one");
    let mut textures = textures.lock().unwrap_or_else(PoisonError::into_inner);
    notification::stack(ui, ui.max_rect(), &shown, 0, &mut textures);
}

/// What the center lists: the day's, unread first, and yesterday's.
pub(super) fn fake_notifications() -> Vec<Notification> {
    let telegram = actions(&[("reply", "Reply"), ("mute", "Mute")]);
    let n = |id, app: &str, title: &str, body: &str, time: &str, group: &str, unread| Notification {
        unread,
        group: group.into(),
        ..note(id, app, title, body, time)
    };
    vec![
        Notification {
            image: Some(face([0xe8, 0x99, 0x99])),
            actions: telegram.clone(),
            ..n(
                1,
                "Telegram",
                "Anna",
                "Are we still on for tonight? I booked the table for eight.",
                "14:06",
                "Today",
                true,
            )
        },
        Notification {
            image: Some(screenshot()),
            actions: actions(&[("open", "Open"), ("delete", "Delete")]),
            ..n(
                2,
                "Screenshot",
                "Screenshot saved",
                "Pictures/Screenshots/2026-12-18 14.07.png, copied",
                "14:07",
                "Today",
                true,
            )
        },
        Notification {
            urgency: Urgency::Critical,
            actions: actions(&[("saver", "Saver")]),
            ..n(3, "Power", "Battery low", "8% left, about 12 minutes.", "13:52", "Today", true)
        },
        Notification {
            image: Some(cover()),
            ..n(4, "mpdgrid", "Nils Frahm: Says", "Spaces, track 3 of 9", "13:40", "Today", false)
        },
        Notification {
            image: Some(face([0xe8, 0x99, 0x99])),
            actions: telegram,
            ..n(5, "Telegram", "Anna", "Sent you a photo.", "11:20", "Today", false)
        },
        Notification {
            image: Some(sheet()),
            ..n(6, "Downloads", "report-q4.pdf", "Finished, 2.4 MB", "10:05", "Today", false)
        },
        n(7, "Backup", "Backup finished", "290 GB in 14 min, 0 errors.", "03:00", "Today", false),
        Notification {
            image: Some(face([0x99, 0xd1, 0xe8])),
            ..n(8, "Telegram", "Nils", "See you at the station.", "22:41", "Yesterday", false)
        },
        Notification {
            image: Some(cover()),
            ..n(9, "mpdgrid", "Brian Eno: An Ending", "Apollo, track 9 of 14", "21:10", "Yesterday", false)
        },
        Notification {
            image: Some(screenshot()),
            ..n(
                10,
                "Screenshot",
                "Screenshot saved",
                "Pictures/Screenshots/2026-12-17 18.30.png, copied",
                "18:30",
                "Yesterday",
                false,
            )
        },
    ]
}

fn listed(items: Vec<Notification>, dnd: bool) -> NoteEvent {
    NoteEvent::Listed { items, dnd }
}

/// The center, brought into a state by `then` once: it is kept, as the textures of its pictures are.
pub(super) fn show_center<F: FnOnce(&mut Center)>(ui: &mut Ui, cx: &Ctx, rect: Rect, events: Vec<NoteEvent>, then: F) {
    let id = egui::Id::unique(std::any::type_name::<F>());
    let kept = ui.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<Option<Center>>>>(id).clone());
    let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
    let center = kept.get_or_insert_with(|| {
        let mut center = Center::default();
        events.into_iter().for_each(|event| center.got(event));
        then(&mut center);
        center
    });
    center.show(ui, Place { rect, keys: &Default::default(), focused: true, pointed: cx.pointed, help: false });
}

fn lone_center(ui: &mut Ui, cx: &Ctx, events: Vec<NoteEvent>, then: impl FnOnce(&mut Center)) {
    let rect = lone_column(ui);
    show_center(ui, cx, rect, events, then);
}

pub(super) fn notification_center(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_center(ui, cx, vec![listed(fake_notifications(), false)], |_| {});
}

/// A card without actions highlighted: the actions are in the selected card only.
pub(super) fn notification_center_selected(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_center(ui, cx, vec![listed(fake_notifications(), false)], |c| c.prompt.selected = 3);
}

pub(super) fn notification_center_critical(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_center(ui, cx, vec![listed(fake_notifications(), false)], |c| c.prompt.selected = 2);
}

/// A column that has not the keys: no highlight, no actions.
pub(super) fn notification_center_away(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let rect = lone_column(ui);
    let mut center = Center::default();
    center.got(listed(fake_notifications(), false));
    center.show(ui, Place { rect, keys: &Default::default(), focused: false, pointed: cx.pointed, help: false });
}

/// Many more than a column holds, the highlight far down.
pub(super) fn notification_center_long(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let many = (0..6)
        .flat_map(|round| {
            fake_notifications().into_iter().map(move |n| Notification {
                id: round * 100 + n.id,
                group: if round < 3 {
                    "Today".into()
                } else if round < 5 {
                    "Yesterday".into()
                } else {
                    "Monday".into()
                },
                ..n
            })
        })
        .collect();
    lone_center(ui, cx, vec![listed(many, false)], |c| c.prompt.selected = 14);
}

pub(super) fn notification_center_dnd(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_center(ui, cx, vec![listed(fake_notifications(), true)], |_| {});
}

/// The search opened by its key: the field shown, empty.
pub(super) fn notification_center_search(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_center(ui, cx, vec![listed(fake_notifications(), false)], |c| c.prompt.open_search());
}

/// A search typed and left: the matches by how well they match, with no groups.
pub(super) fn notification_center_typed(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_center(ui, cx, vec![listed(fake_notifications(), false)], |c| {
        c.prompt.open_search();
        c.prompt.query = "screenshot".into();
        c.prompt.leave_field();
    });
}

pub(super) fn notification_center_nothing(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_center(ui, cx, vec![listed(fake_notifications(), false)], |c| c.prompt.query = "zzz".into());
}

pub(super) fn notification_center_clear(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_center(ui, cx, vec![listed(fake_notifications(), false)], Center::ask_clear);
}

pub(super) fn notification_center_empty(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_center(ui, cx, vec![listed(Vec::new(), false)], |_| {});
}

pub(super) fn notification_center_listing(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_center(ui, cx, Vec::new(), |_| {});
}

pub(super) fn notification_center_off(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let off = NoteEvent::Off("No notification service is running".into());
    lone_center(ui, cx, vec![off], |_| {});
}

/// The hub with the center as its third column, as it is by default.
pub(super) fn hub_notifications(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    hub_with_center(ui, st, cx, false);
}

/// The hub with the processes' column too: four columns, narrower.
pub(super) fn hub_notifications_processes(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    hub_with_center(ui, st, cx, true);
}

fn hub_with_center(ui: &mut Ui, st: &mut State, cx: &Ctx, processes: bool) {
    let (reading, history) = fake_machine();
    let status = fake_status();
    hub::look(ui, None);
    let columns = hub::columns_with(ui.available_rect_before_wrap(), processes, true);
    hub::separators(ui, &columns);
    if let Some(rect) = columns.machine {
        let shown = monitor::Shown { reading: &reading, history: &history, status: &status };
        monitor::show(ui, rect, FAKE_TIME, shown);
    }
    hub_apps(ui, st, cx, columns.apps);
    if let Some(rect) = columns.notifications {
        let events = vec![listed(fake_notifications(), false)];
        let place = Place { rect, keys: &Default::default(), focused: false, pointed: cx.pointed, help: false };
        let id = egui::Id::unique("hub notifications");
        let kept = ui.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<Option<Center>>>>(id).clone());
        let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
        let center = kept.get_or_insert_with(|| {
            let mut center = Center::default();
            events.into_iter().for_each(|event| center.got(event));
            center
        });
        center.show(ui, place);
    }
    if let Some(rect) = columns.tasks {
        let place = Place { rect, keys: &Default::default(), focused: false, pointed: cx.pointed, help: false };
        st.tasks[0].show(ui, place, &reading);
    }
}

/// A level (the volume, the brightness) above the popups, and alone, muted.
pub(super) fn notification_level(ui: &mut Ui, _: &mut State, _: &Ctx) {
    hub::look(ui, None);
    let room = ui.max_rect();
    let shown: Vec<_> = popups().into_iter().filter(|n| n.id == 3).collect();
    let textures = kept_textures(ui, "level");
    let mut textures = textures.lock().unwrap_or_else(PoisonError::into_inner);
    let card = |label: &str, level, muted| notification::LevelCard { label: label.into(), level, muted };
    notification::level(ui, room, &card("Volume", 0.42, false));
    let below = Rect::from_min_max(room.min + vec2(0.0, notification::LEVEL_SPACE), room.max);
    notification::stack(ui, below, &shown, 0, &mut textures);
    // Beside them, the other states.
    for (side, label, level, muted) in [(-1.0, "Brightness", 1.0, false), (1.0, "Microphone", 0.0, true)] {
        let area = room.translate(vec2(side * (notification::WIDTH + 24.0), 0.0));
        notification::level(ui, area, &card(label, level, muted));
    }
}
