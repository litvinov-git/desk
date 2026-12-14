//! The Bluetooth card.

use super::*;

pub(super) fn fake_bluetooth() -> Vec<bluetooth::Device> {
    use bluetooth::Kind;
    let device = |name: &str, kind, paired, connected, battery, rssi| bluetooth::Device {
        id: name.into(),
        name: name.into(),
        kind,
        paired,
        trusted: paired,
        connected,
        auto: name == "WH-1000XM4",
        battery,
        rssi,
    };
    let long = "Living room soundbar with a name far too long to fit on one line of the list, second floor";
    vec![
        device("WH-1000XM4", Kind::Headphones, true, true, Some(72), None),
        device("MX Master 3S", Kind::Mouse, true, true, Some(9), None),
        device("Keychron K2", Kind::Keyboard, true, false, None, None),
        device(long, Kind::Speaker, true, false, None, None),
        device("Pixel 8", Kind::Phone, false, false, None, Some(-58)),
        device("Xbox Wireless Controller", Kind::Gamepad, false, false, None, Some(-74)),
        device("ThinkPad", Kind::Computer, false, false, None, Some(-86)),
        device("Tile", Kind::Other, false, false, None, Some(-90)),
    ]
}

pub(super) fn bluetooth_listed(adapter: Adapter, scanning: bool, devices: Vec<bluetooth::Device>) -> bluetooth::Event {
    bluetooth::Event::Listed { adapter, scanning, devices }
}

pub(super) fn bluetooth_on() -> bluetooth::Event {
    bluetooth_listed(Adapter::On, false, fake_bluetooth())
}

/// The devices' list in `rect`, brought into a state as the networks' is; its search left, so that the keys show.
pub(super) fn bluetooth_in(
    ui: &mut Ui,
    cx: &Ctx,
    rect: egui::Rect,
    events: Vec<bluetooth::Event>,
    then: impl FnOnce(&mut Devices),
) {
    let mut devices = Devices::default();
    devices.prompt.leave_field();
    for event in events {
        devices.got(event);
    }
    then(&mut devices);
    devices.show(ui, Place { rect, keys: &Default::default(), focused: true, pointed: cx.pointed, help: false });
}

pub(super) fn lone_bluetooth(ui: &mut Ui, cx: &Ctx, events: Vec<bluetooth::Event>, then: impl FnOnce(&mut Devices)) {
    let rect = lone_column(ui);
    bluetooth_in(ui, cx, rect, events, then);
}

/// A card as small as a mini view's.
pub(super) fn small_bluetooth(ui: &mut Ui, cx: &Ctx, events: Vec<bluetooth::Event>) {
    hub::look(ui, None);
    let min = ui.available_rect_before_wrap().min;
    let rect = egui::Rect::from_min_size(min, egui::vec2(700.0, 400.0));
    bluetooth_in(ui, cx, rect, events, |_| {});
}

pub(super) fn bluetooth_asked(asked: Asked) -> bluetooth::Event {
    let name = "Keychron K2 Wireless Mechanical Keyboard".to_string();
    bluetooth::Event::Ask(Question { id: 1, device: name.clone(), name, asked })
}

pub(super) fn hub_bluetooth(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on()], |_| {});
}

pub(super) fn hub_bluetooth_listing(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, Vec::new(), |_| {});
}

pub(super) fn hub_bluetooth_scanning(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_listed(Adapter::On, true, fake_bluetooth())], |_| {});
}

pub(super) fn hub_bluetooth_visible(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on(), bluetooth::Event::Visible(true)], |_| {});
}

pub(super) fn hub_bluetooth_empty(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_listed(Adapter::On, false, Vec::new())], |_| {});
}

/// The saved ones are still listed.
pub(super) fn bluetooth_saved() -> Vec<bluetooth::Device> {
    let mut devices = fake_bluetooth();
    devices.retain(|d| d.saved());
    for d in &mut devices {
        (d.connected, d.battery) = (false, None);
    }
    devices
}

pub(super) fn hub_bluetooth_off(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_listed(Adapter::Off, false, bluetooth_saved())], |_| {});
}

pub(super) fn hub_bluetooth_blocked(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let adapter = Adapter::Blocked { hard: false };
    lone_bluetooth(ui, cx, vec![bluetooth_listed(adapter, false, bluetooth_saved())], |_| {});
}

pub(super) fn hub_bluetooth_hard_blocked(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let adapter = Adapter::Blocked { hard: true };
    lone_bluetooth(ui, cx, vec![bluetooth_listed(adapter, false, Vec::new())], |_| {});
}

pub(super) fn hub_bluetooth_no_adapter(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_listed(Adapter::Missing, false, Vec::new())], |_| {});
}

pub(super) fn hub_bluetooth_no_service(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_listed(Adapter::NoService, false, Vec::new())], |_| {});
}

pub(super) fn hub_bluetooth_actions(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on()], |d| d.ask("WH-1000XM4"));
}

pub(super) fn hub_bluetooth_new_actions(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on()], |d| d.ask("Pixel 8"));
}

pub(super) fn hub_bluetooth_forget(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on()], |d| {
        let _ = d.carry(bluetooth::Verb::Forget, "Keychron K2".into());
    });
}

pub(super) fn hub_bluetooth_connecting(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on()], |d| {
        let _ = d.carry(bluetooth::Verb::Connect, "Keychron K2".into());
    });
}

pub(super) fn hub_bluetooth_pairing(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on()], |d| {
        let _ = d.carry(bluetooth::Verb::Pair, "Xbox Wireless Controller".into());
    });
}

pub(super) fn hub_bluetooth_failed(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let failed = bluetooth::Event::Failed("The device does not answer: is it on and near?".into());
    lone_bluetooth(ui, cx, vec![bluetooth_on(), failed], |_| {});
}

pub(super) fn hub_bluetooth_pin(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on(), bluetooth_asked(Asked::Pin)], |_| {});
}

pub(super) fn hub_bluetooth_passkey(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on(), bluetooth_asked(Asked::Passkey)], |d| {
        let typed = egui::Event::Text("4821".into());
        let _ = d.event(&typed, &Default::default());
    });
}

pub(super) fn hub_bluetooth_confirm(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on(), bluetooth_asked(Asked::Confirm(42_917))], |_| {});
}

pub(super) fn hub_bluetooth_show_code(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let shown = Asked::Show { code: "730164".into(), typed: Some(3) };
    lone_bluetooth(ui, cx, vec![bluetooth_on(), bluetooth_asked(shown)], |_| {});
}

pub(super) fn hub_bluetooth_allow(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let service = Asked::Service("0000110b-0000-1000-8000-00805f9b34fb".into());
    lone_bluetooth(ui, cx, vec![bluetooth_on(), bluetooth_asked(service)], |_| {});
}

pub(super) fn hub_bluetooth_small(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    small_bluetooth(ui, cx, vec![bluetooth_on()]);
}

pub(super) fn hub_bluetooth_small_confirm(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    small_bluetooth(ui, cx, vec![bluetooth_on(), bluetooth_asked(Asked::Confirm(123_456))]);
}
