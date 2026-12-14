//! The network card.

use super::*;

pub(super) fn fake_networks() -> Vec<Network> {
    let network =
        |ssid: &str, signal, secured, saved, active| Network { ssid: ssid.into(), signal, secured, saved, active };
    vec![
        network("Homelab 5G", 92, true, true, true),
        network("Homelab", 81, true, true, false),
        network("Cafe on the corner, with a name far too long to fit on one line of the list", 64, false, false, false),
        network("eduroam", 55, true, false, false),
        network("DIRECT-printer", 23, true, false, false),
    ]
}

/// The networks' list, brought into a state by what the machine reports and by `then`, built anew each frame.
pub(super) fn lone_networks(ui: &mut Ui, cx: &Ctx, events: Vec<NetworkEvent>, then: impl FnOnce(&mut Networks)) {
    let (rect, scale) = lone_column(ui);
    let mut networks = Networks::default();
    for event in events {
        networks.got(event);
    }
    then(&mut networks);
    networks.show(
        ui,
        Place { rect, scale, unit: scale, keys: &Default::default(), focused: true, pointed: cx.pointed, help: false },
    );
}

pub(super) fn networks_listed() -> NetworkEvent {
    NetworkEvent::Listed { networks: fake_networks(), scanning: false }
}

pub(super) fn hub_networks(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    // The search left, so the keys show.
    lone_networks(ui, cx, vec![networks_listed()], |n| n.prompt.leave_field());
}

pub(super) fn hub_networks_listing(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_networks(ui, cx, Vec::new(), |_| {});
}

pub(super) fn hub_networks_password(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let asked = NetworkEvent::Password { ssid: "eduroam".into(), rejected: false };
    lone_networks(ui, cx, vec![networks_listed(), asked], |_| {});
}

pub(super) fn hub_networks_rejected(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let asked = NetworkEvent::Password { ssid: "eduroam".into(), rejected: true };
    lone_networks(ui, cx, vec![networks_listed(), asked], |_| {});
}

pub(super) fn hub_networks_actions(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    // As Enter on the one in use.
    lone_networks(ui, cx, vec![networks_listed()], |n| n.ask("Homelab 5G"));
}

pub(super) fn hub_networks_forget(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_networks(ui, cx, vec![networks_listed()], |n| {
        let _ = n.carry(Verb::Forget, NetworkItem::Network("Homelab 5G".into()));
    });
}

pub(super) fn hub_networks_busy(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    // Nothing is carried out: only what the list shows of it.
    lone_networks(ui, cx, vec![networks_listed()], |n| {
        let _ = n.carry(Verb::Disconnect, NetworkItem::Network("Homelab 5G".into()));
    });
}

pub(super) fn hub_networks_failed(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let failed = NetworkEvent::Failed("NetworkManager is not running".into());
    lone_networks(ui, cx, vec![failed], |_| {});
}

pub(super) fn hub_networks_empty(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_networks(ui, cx, vec![NetworkEvent::Listed { networks: Vec::new(), scanning: false }], |_| {});
}

/// The lists and the switches beside the networks.
pub(super) fn fake_overview() -> Overview {
    let saved = |uuid: &str, name: &str, kind, active, autoconnect| Saved {
        uuid: uuid.into(),
        name: name.into(),
        kind,
        active,
        autoconnect,
    };
    let device = |name: &str, kind, state: &str, connection: Option<&str>, address: Option<&str>| NetDevice {
        name: name.into(),
        kind,
        state: state.into(),
        connection: connection.map(|c| (c.into(), "u1".into())),
        connected: connection.is_some(),
        address: address.map(Into::into),
    };
    Overview {
        connectivity: Connectivity::Online,
        saved: vec![
            saved("u1", "Homelab 5G", NetKind::Wifi, true, true),
            saved("u2", "Work tunnel to the office in the other city, the long way round", NetKind::Vpn, false, false),
            saved("u3", "wg0", NetKind::WireGuard, false, true),
            saved("u4", "Wired connection 1", NetKind::Wired, false, true),
            saved("u5", "eduroam", NetKind::Wifi, false, false),
        ],
        devices: vec![
            device("wlan0", NetKind::Wifi, "connected", Some("Homelab 5G"), Some("192.168.100.123/24")),
            device("enp0s31f6", NetKind::Wired, "unavailable", None, None),
            device("br0", NetKind::Other, "connecting", None, None),
        ],
        ..Overview::default()
    }
}

pub(super) fn overview_listed() -> Vec<NetworkEvent> {
    vec![NetworkEvent::Overview(fake_overview()), networks_listed()]
}

/// A key to the list, as the hub passes one.
pub(super) fn network_key(networks: &mut Networks, key: egui::Key) {
    let modifiers = Default::default();
    let event = egui::Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers };
    let _ = networks.event(&event, &Default::default());
}

pub(super) fn hub_networks_off(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let off = Overview { wifi: false, ..fake_overview() };
    let events = vec![NetworkEvent::Overview(off), NetworkEvent::Listed { networks: Vec::new(), scanning: false }];
    lone_networks(ui, cx, events, |n| n.prompt.leave_field());
}

pub(super) fn hub_networks_refused(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let refused = NetworkEvent::Refused { ssid: "Homelab".into(), error: "no address was given (DHCP)".into() };
    lone_networks(ui, cx, vec![networks_listed(), refused], |_| {});
}

pub(super) fn hub_networks_connecting(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_networks(ui, cx, vec![networks_listed()], |n| {
        let _ = n.carry(Verb::Connect, NetworkItem::Network("Homelab".into()));
        n.prompt.leave_field();
    });
}

/// The second list, the search left.
pub(super) fn to_saved(networks: &mut Networks) {
    network_key(networks, egui::Key::Escape);
    network_key(networks, egui::Key::V);
}

pub(super) fn hub_networks_saved(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_networks(ui, cx, overview_listed(), to_saved);
}

pub(super) fn hub_networks_links(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_networks(ui, cx, overview_listed(), |n| {
        to_saved(n);
        network_key(n, egui::Key::V);
    });
}

/// The networks' card in the body of the small hub.
pub(super) fn small_networks(ui: &mut Ui, cx: &Ctx, events: Vec<NetworkEvent>, then: impl FnOnce(&mut Networks)) {
    hub::look(ui, None);
    let room = ui.available_rect_before_wrap();
    let rect = egui::Rect::from_min_size(room.min, egui::vec2(760.0, 430.0).min(room.size()));
    let mut networks = Networks::default();
    for event in events {
        networks.got(event);
    }
    then(&mut networks);
    networks.show(
        ui,
        Place {
            rect,
            scale: 1.0,
            unit: 0.9,
            keys: &Default::default(),
            focused: true,
            pointed: cx.pointed,
            help: false,
        },
    );
}

pub(super) fn hub_networks_mini(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    small_networks(ui, cx, overview_listed(), |n| n.prompt.leave_field());
}

/// A saved Wi-Fi connection as its form shows it.
pub(super) fn fake_profile() -> Profile {
    let mut p = Profile::new(NetKind::Wifi);
    p.uuid = Some("u1".into());
    p.load(Field::Name, "Homelab 5G");
    p.load(Field::Ssid, "Homelab 5G");
    p.load(Field::KeyMgmt, "wpa-psk");
    p.stored.insert(Field::Password);
    p.details = [("Device", "wlan0, connected"), ("Signal", "92%"), ("IPv4 address", "192.168.100.123/24")]
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .into();
    p
}

pub(super) fn form(profile: Profile) -> Vec<NetworkEvent> {
    vec![NetworkEvent::Edit(Box::new(profile))]
}

pub(super) fn hub_connection(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_networks(ui, cx, form(fake_profile()), |_| {});
}

pub(super) fn hub_connection_changed(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let mut p = fake_profile();
    p.set(Field::Ip(Ip::V4, IpField::Method), "manual");
    p.set(Field::Ip(Ip::V4, IpField::Addresses), "192.168.100.5/24, 10.0.0.5/8, 172.16.254.100/16, 192.168.7.7/24");
    p.set(Field::Ip(Ip::V4, IpField::Gateway), "192.168.100.1");
    p.set_secret(Field::Password, deskkit::fields::Secret::new("twelve chars".into()));
    lone_networks(ui, cx, form(p), |n| {
        // Down to the address.
        for _ in 0..17 {
            network_key(n, egui::Key::ArrowDown);
        }
    });
}

pub(super) fn hub_connection_typing(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_networks(ui, cx, form(fake_profile()), |n| {
        network_key(n, egui::Key::Enter);
        let text = " in the room at the very end of the corridor, upstairs";
        let _ = n.event(&egui::Event::Text(text.into()), &Default::default());
    });
}

pub(super) fn hub_connection_invalid(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let mut p = fake_profile();
    p.set(Field::Priority, "first");
    let mut events = form(p);
    events.push(NetworkEvent::Invalid { field: Field::Priority, error: "first is not a number that will do".into() });
    lone_networks(ui, cx, events, |_| {});
}

pub(super) fn hub_connection_new(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let mut p = Profile::new(NetKind::Wifi);
    p.set(Field::Ssid, "eduroam");
    p.set(Field::KeyMgmt, "wpa-eap");
    lone_networks(ui, cx, form(p), |_| {});
}

pub(super) fn hub_connection_wireguard(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let mut p = Profile::new(NetKind::WireGuard);
    p.uuid = Some("u3".into());
    p.load(Field::Name, "wg0");
    p.load(Field::Interface, "wg0");
    p.load(Field::PeerKey, "xTIBA5rboUvnH4htodjb6e697QjLERt1NAB4mZqp8Dg=");
    p.load(Field::PeerEndpoint, "vpn.example.org:51820");
    p.load(Field::PeerAllowed, "0.0.0.0/0, ::/0");
    p.stored.insert(Field::WgPrivateKey);
    lone_networks(ui, cx, form(p), |_| {});
}

pub(super) fn hub_connection_vpn(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let mut p = Profile::new(NetKind::Vpn);
    p.uuid = Some("u2".into());
    p.load(Field::Name, "Work tunnel to the office in the other city, the long way round");
    p.load(Field::VpnService, "org.freedesktop.NetworkManager.openvpn");
    p.load(Field::VpnData("remote".into()), "vpn.example.org");
    p.load(Field::VpnData("connection-type".into()), "password");
    p.load(Field::VpnData("username".into()), "vladimir");
    lone_networks(ui, cx, form(p), |_| {});
}

pub(super) fn hub_connection_mini(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    small_networks(ui, cx, form(fake_profile()), |_| {});
}
