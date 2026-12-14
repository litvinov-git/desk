//! The hub's page, its actions and keys.

use deskkit::card::Chip;

use super::*;

/// The hub with `?`: the keybinds in the machine's place.
pub(super) fn hub_keys(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    hub_of(ui, st, cx, |ui, rect, scale| {
        let sorts = [('a', "name"), ('n', "new"), ('o', "often")];
        hub::keys(ui, rect, scale, &Default::default(), &sorts, true);
    });
}

/// The hub's menu (Space), with `query` searched for, built anew each frame.
pub(super) fn lone_actions(ui: &mut Ui, cx: &Ctx, query: &str) {
    let (rect, scale) = lone_column(ui);
    let mut menu = Menu::default();
    menu.prompt.query = query.into();
    menu.show(
        ui,
        Place { rect, scale, unit: scale, keys: &Default::default(), focused: true, pointed: cx.pointed, help: false },
    );
}

pub(super) fn hub_actions(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_actions(ui, cx, "");
}

pub(super) fn hub_actions_nothing(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_actions(ui, cx, "zzz");
}

/// The hub as it is by default: the machine and the apps, which stay in the middle. The apps repeat, to fill a large
/// screen and to scroll in a small one.
pub(super) fn hub_page(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let (reading, history) = fake_machine();
    let status = fake_status();
    hub::look(ui, None);
    let columns = hub::columns(ui.available_rect_before_wrap(), false);
    hub::separators(ui, &columns);
    let unit = columns.scale * ui.ctx().zoom_factor();
    if let Some(rect) = columns.machine {
        let shown = monitor::Shown { reading: &reading, history: &history, status: &status };
        monitor::show(ui, rect, columns.scale, FAKE_TIME, shown);
    }
    hub_apps(ui, st, cx, columns.apps, columns.scale, unit);
}

/// The hub with its config's `processes = true`: the processes beside the apps.
pub(super) fn hub_with_processes(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let (reading, history) = fake_machine();
    let status = fake_status();
    hub_of(ui, st, cx, |ui, rect, scale| {
        let shown = monitor::Shown { reading: &reading, history: &history, status: &status };
        monitor::show(ui, rect, scale, FAKE_TIME, shown);
    });
}

/// The apps' column with a typed command: its row, lit, over an application found with it.
pub(super) fn hub_command(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    hub::look(ui, None);
    let columns = hub::columns(ui.available_rect_before_wrap(), true);
    let unit = columns.scale * ui.ctx().zoom_factor();
    let keys = Default::default();
    let chips = [('a', "A–Z"), ('n', "New"), ('o', "Often")].map(|(key, name)| Chip::new(key, name).on(key == 'o'));
    let doing = hub::Doing::of(&st.apps, true, false);
    let mut typed: Prompt = Prompt::lit();
    typed.open_search();
    typed.query = "foot -e htop".into();
    let search = |ui: &mut Ui, room, font| {
        typed.search_box(ui, "command", room, font, &hub::search_hint(42, "application", "applications"), false);
    };
    let (room, _) = hub::apps_card(ui, columns.apps, columns.scale, doing, true, &chips, &keys, search);
    let _ = cx;
    let mut list = hub::list_ui(ui, room, "apps");
    hub::command_row(&mut list, unit, true, "foot -e htop --sort-key PERCENT_MEM --tree --user someone-with-a-name");
    let (name, about) = APPS[0];
    hub::app_row(&mut list, unit, false, name, about, None);
}

/// The hub over a wallpaper: stand-in shapes, dimmed as `hub wallpaper` dims a picture by default.
pub(super) fn hub_wallpaper(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let picture = st.wallpaper.get_or_insert_with(|| {
        let (w, h) = (320, 180);
        let shade = |x: i32, y: i32| {
            let inside = |cx: i32, cy: i32, r: i32| (x - cx).pow(2) + (y - cy).pow(2) < r * r;
            if inside(240, 144, 80) {
                egui::Color32::from_rgb(0x1e, 0x2a, 0x20)
            } else if inside(96, 63, 72) {
                egui::Color32::from_rgb(0x38, 0x30, 0x26)
            } else {
                egui::Color32::from_rgb(0x28, 0x31, 0x3c)
            }
        };
        let pixels = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| shade(x, y)).collect();
        let image = egui::ColorImage::new([w as usize, h as usize], pixels);
        ui.ctx().load_texture("wallpaper", image, egui::TextureOptions::LINEAR)
    });
    let picture = picture.clone();
    hub::look(ui, Some(&picture));
    let (reading, history) = fake_machine();
    let status = fake_status();
    let columns = hub::columns(ui.available_rect_before_wrap(), true);
    hub::separators(ui, &columns);
    let unit = columns.scale * ui.ctx().zoom_factor();
    if let Some(rect) = columns.machine {
        let shown = monitor::Shown { reading: &reading, history: &history, status: &status };
        monitor::show(ui, rect, columns.scale, FAKE_TIME, shown);
    }
    hub_apps(ui, st, cx, columns.apps, columns.scale, unit);
    if let Some(rect) = columns.tasks {
        st.tasks[0].show(
            ui,
            Place {
                rect,
                scale: columns.scale,
                unit,
                keys: &Default::default(),
                focused: false,
                pointed: cx.pointed,
                help: false,
            },
            &reading,
        );
    }
}

/// The hub's columns with `machine` in the first. The window's keys go to the apps; the processes take the pointer.
pub(super) fn hub_of(ui: &mut Ui, st: &mut State, cx: &Ctx, machine: impl FnOnce(&mut Ui, egui::Rect, f32)) {
    hub::look(ui, None);
    let columns = hub::columns(ui.available_rect_before_wrap(), true);
    hub::separators(ui, &columns);
    let unit = columns.scale * ui.ctx().zoom_factor();
    if let Some(rect) = columns.machine {
        machine(ui, rect, columns.scale);
    }
    hub_apps(ui, st, cx, columns.apps, columns.scale, unit);
    if let Some(rect) = columns.tasks {
        let (reading, _) = fake_machine();
        st.tasks[0].show(
            ui,
            Place {
                rect,
                scale: columns.scale,
                unit,
                keys: &Default::default(),
                focused: false,
                pointed: cx.pointed,
                help: false,
            },
            &reading,
        );
    }
}

pub(super) fn hub_apps(ui: &mut Ui, st: &mut State, cx: &Ctx, rect: egui::Rect, scale: f32, unit: f32) {
    let mut chips: Vec<_> =
        [('a', "A–Z"), ('n', "New"), ('o', "Often")].map(|(key, name)| Chip::new(key, name).on(key == 'o')).into();
    chips.push(Chip::new(INVERT, "Invert").on(st.apps_reverse));
    // The hub as it opens: the apps have the keys.
    let typed = st.apps.takes_text();
    let doing = hub::Doing::of(&st.apps, true, false);
    let prompt = &mut st.apps;
    let search = |ui: &mut Ui, room, font| {
        prompt.search_box(
            ui,
            "apps",
            room,
            font,
            &hub::search_hint(APPS.len() * 5, "application", "applications"),
            cx.focused,
        );
    };
    let keys = Default::default();
    let (room, picked) = hub::apps_card(ui, rect, scale, doing, typed, &chips, &keys, search);
    if let Some(letter) = picked {
        st.sort_apps(letter);
    }
    let apps: Vec<_> = APPS.iter().cycle().take(APPS.len() * 5).collect();
    let order = st.apps.matches(apps.iter().map(|(name, _)| name)).unwrap_or_else(|| {
        let mut order: Vec<usize> = (0..apps.len()).collect();
        if st.apps_reverse {
            order.reverse();
        }
        order
    });
    let size = hub::row_height(unit) / deskkit::theme::metrics(ui.ctx()).row;
    let mut list = hub::list_ui(ui, room, "apps");
    let picked = items::list(&mut list, &mut st.apps, cx.focused, cx.pointed, order.len(), size, |ui, i, lit| {
        let (name, about) = apps[order[i]];
        // The last app has no icon; the seeds are kept apart from the covers'.
        let index = order[i] % APPS.len();
        let icon = (index + 1 < APPS.len()).then(|| fake::icon(ui.ctx(), &mut st.covers, u64::MAX - index as u64));
        hub::app_row(ui, unit, lit, name, about, icon.as_ref())
    });
    if picked.is_some() {
        st.apps.close_after_play();
    }
}
