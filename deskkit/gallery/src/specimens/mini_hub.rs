//! The mini hub.

use super::*;

/// The mini hub's card with its header drawn by `head`.
pub(super) fn mini_head(ui: &mut Ui, head: impl FnOnce(&mut Ui, &deskkit::mini::Areas)) {
    let areas = deskkit::mini::areas(ui.max_rect());
    deskkit::mini::frame(ui, &areas);
    head(ui, &areas);
}

pub(super) fn mini_cores(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let (reading, _) = fake_machine();
    mini_head(ui, |ui, areas| deskkit::mini::cores(ui, areas, "14:32", "Mon, 14 December", &reading));
}

pub(super) fn mini_cores_many(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let (mut reading, _) = fake_machine();
    reading.cores = (0..64).map(|i| (i * 37 % 101) as f32 / 100.0).collect();
    mini_head(ui, |ui, areas| deskkit::mini::cores(ui, areas, "14:32", "Mon, 14 December", &reading));
}

pub(super) fn mini_sound(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let sound = |name: &str, level, muted| deskkit::mini::Sound { name: name.into(), level, muted };
    let output =
        sound("HDMI / DisplayPort 3 of a graphics card with a very long name, Digital Stereo", Some(1.3), false);
    let input = sound("Internal Microphone", Some(0.8), true);
    mini_head(ui, |ui, areas| {
        deskkit::mini::sound(ui, areas, "14:32", "Mon, 14 December", Some(&output), Some(&input));
    });
}

pub(super) fn mini_sound_none(ui: &mut Ui, _: &mut State, _: &Ctx) {
    mini_head(ui, |ui, areas| {
        deskkit::mini::sound(ui, areas, "14:32", "Mon, 14 December", None, None);
    });
}

/// The mini hub's card in the middle of the specimen, over a ground that stands for the windows under it.
pub(super) fn mini_card(ui: &mut Ui) -> mini::Areas {
    let room = ui.available_rect_before_wrap();
    ui.painter().rect_filled(room, 0.0, egui::Color32::from_rgb(0x2a, 0x31, 0x40));
    ui.painter().rect_filled(room, 0.0, mini::DIM);
    let size = room.size().min(mini::SIZE + egui::Vec2::splat(32.0)) - egui::Vec2::splat(32.0);
    let areas = mini::areas(egui::Rect::from_center_size(room.center(), size));
    mini::frame(ui, &areas);
    areas
}

pub(super) fn mini_brief(ui: &mut Ui, areas: &mini::Areas, reading: &Reading, connection: &mini::Connection) {
    let (time, date) = (FAKE_TIME.time, FAKE_TIME.date);
    mini::brief(ui, areas, mini::Brief { time, date, reading, connection });
}

/// The mini hub as it opens: the machine in brief over the applications.
pub(super) fn hub_mini(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let areas = mini_card(ui);
    let (reading, _) = fake_machine();
    let connection = mini::Connection { name: "Homelab 5G".into(), detail: "Wi-Fi · -52 dBm".into() };
    mini_brief(ui, &areas, &reading, &connection);
    let unit = mini::list_unit(&areas, ui.ctx());
    hub_apps(ui, st, cx, areas.body, areas.scale, unit);
}

/// The mini hub on a machine without a battery and with no network, on its actions.
pub(super) fn hub_mini_bare(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let areas = mini_card(ui);
    let (mut reading, _) = fake_machine();
    (reading.battery, reading.seconds_left, reading.temperature) = (None, None, None);
    mini_brief(ui, &areas, &reading, &Default::default());
    let unit = mini::list_unit(&areas, ui.ctx());
    Menu::default().show(
        ui,
        Place {
            rect: areas.body,
            scale: areas.scale,
            unit,
            keys: &Default::default(),
            focused: true,
            pointed: cx.pointed,
            help: false,
        },
    );
}

/// The mini hub on a tool that says something about its subject.
pub(super) fn hub_mini_info(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let areas = mini_card(ui);
    let said = pairs(&[("Network", "Homelab 5G"), ("Signal", "-52 dBm"), ("Band", "5.2 GHz")]);
    mini::info(ui, &areas, FAKE_TIME.time, FAKE_TIME.date, &said);
    let unit = mini::list_unit(&areas, ui.ctx());
    let mut networks = Networks::default();
    networks.got(networks_listed());
    networks.prompt.leave_field();
    networks.show(
        ui,
        Place {
            rect: areas.body,
            scale: areas.scale,
            unit,
            keys: &Default::default(),
            focused: true,
            pointed: cx.pointed,
            help: false,
        },
    );
}

/// The same with more to say than a row holds, and longer than its room.
pub(super) fn hub_mini_info_long(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let areas = mini_card(ui);
    let said = pairs(&[
        ("Output", "HDMI / DisplayPort 3 of a graphics card with a very long name of its own"),
        ("Volume", "74%"),
        ("Input", "Built-in Audio Analog Stereo"),
        ("Level", "Muted"),
        ("Rate", "48 kHz"),
        ("Format", "s32le"),
    ]);
    mini::info(ui, &areas, FAKE_TIME.time, FAKE_TIME.date, &said);
    let unit = mini::list_unit(&areas, ui.ctx());
    let mut outputs = Outputs::default();
    outputs.got(OutputEvent::Listed(Vec::new()));
    outputs.show(
        ui,
        Place {
            rect: areas.body,
            scale: areas.scale,
            unit,
            keys: &Default::default(),
            focused: true,
            pointed: cx.pointed,
            help: false,
        },
    );
}

/// The mini hub with `?`: the keybinds over the whole card.
pub(super) fn hub_mini_keys(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let areas = mini_card(ui);
    let sorts = [('a', "name"), ('n', "new"), ('o', "often")];
    mini::keys(ui, &areas, &Default::default(), &sorts, false);
}
