use super::*;
use crate::fields::Value;

fn network(ssid: &str, saved: bool, active: bool) -> Network {
    Network { ssid: ssid.into(), signal: 70, secured: true, saved, active }
}

fn listed() -> Networks {
    let mut networks = Networks::default();
    let all = vec![network("home", true, true), network("cafe", false, false), network("work", true, false)];
    networks.got(Event::Listed { networks: all, scanning: false });
    networks
}

fn overview() -> Overview {
    let saved = |uuid: &str, name: &str, kind, active| Saved {
        uuid: uuid.into(),
        name: name.into(),
        kind,
        active,
        autoconnect: true,
    };
    let device = Device {
        name: "enp1s0".into(),
        kind: Kind::Wired,
        state: "disconnected".into(),
        connection: None,
        connected: false,
        address: None,
    };
    Overview {
        saved: vec![saved("u1", "home", Kind::Wifi, true), saved("u2", "office vpn", Kind::Vpn, false)],
        devices: vec![device],
        ..Overview::default()
    }
}

fn press(networks: &mut Networks, key: Key) -> Option<Act> {
    let modifiers = Default::default();
    let event = Input::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers };
    networks.event(&event, &Keymap::default()).0
}

fn text(networks: &mut Networks, text: &str) {
    assert_eq!(networks.event(&Input::Text(text.into()), &Keymap::default()).0, None);
}

fn pick(n: &mut Networks, at: usize) -> Option<Act> {
    let item = n.listed()[at].clone();
    n.pick(item)
}

#[test]
fn the_one_in_use_is_asked_about_and_another_joined_at_once() {
    let mut n = listed();
    assert_eq!(pick(&mut n, 0), None);
    assert_eq!(press(&mut n, Key::C), None, "it is joined already");
    assert_eq!(press(&mut n, Key::D), Some(Act::Disconnect("home".into())));
    // Nothing else is begun while that is being done.
    assert_eq!(pick(&mut n, 1), None);
    n.got(Event::Done("home".into()));
    assert_eq!(pick(&mut n, 1), Some(Act::Connect { ssid: "cafe".into(), password: None }));
    n.got(Event::Done("cafe".into()));
    n.ask("work");
    // Forgetting takes a second press; Esc takes it back.
    assert_eq!(press(&mut n, Key::X), None);
    press(&mut n, Key::Escape);
    n.ask("work");
    assert_eq!(press(&mut n, Key::X), None);
    assert_eq!(press(&mut n, Key::X), Some(Act::Forget("work".into())));
    n.got(Event::Done("work".into()));
    // A network that is not saved can be set up before it is joined.
    n.ask("cafe");
    assert_eq!(press(&mut n, Key::X), None);
    assert_eq!(press(&mut n, Key::E), Some(Act::Edit(Target::Network("cafe".into()))));
}

#[test]
fn a_password_takes_every_key_and_is_not_shown_in_what_is_printed() {
    let mut n = listed();
    n.got(Event::Password { ssid: "cafe".into(), rejected: false });
    for typed in ["r", "J", " ", "x", "y"] {
        text(&mut n, typed);
    }
    press(&mut n, Key::Backspace);
    let act = press(&mut n, Key::Enter).unwrap();
    assert_eq!(act, Act::Connect { ssid: "cafe".into(), password: Some("rJ x".into()) });
    assert!(!format!("{act:?}").contains("rJ x"));
    assert!(n.at_rest());
    // Rejected: asked again, empty; Enter with nothing typed does nothing and Esc drops it.
    n.got(Event::Password { ssid: "cafe".into(), rejected: true });
    assert_eq!(press(&mut n, Key::Enter), None);
    press(&mut n, Key::Escape);
    assert!(n.at_rest() && n.prompt.takes_text());
}

#[test]
fn what_is_being_joined_can_be_given_up() {
    let mut n = listed();
    pick(&mut n, 1);
    press(&mut n, Key::Escape);
    assert_eq!(press(&mut n, Key::C), Some(Act::Cancel));
    assert_eq!(press(&mut n, Key::C), None);
}

#[test]
fn a_network_that_fails_can_be_tried_again_waited_for_or_forgotten() {
    for (key, act) in [
        (Key::R, Act::Connect { ssid: "cafe".into(), password: None }),
        (Key::W, Act::Wait("cafe".into())),
        (Key::X, Act::Forget("cafe".into())),
        (Key::E, Act::Edit(Target::Network("cafe".into()))),
    ] {
        let mut n = listed();
        n.got(Event::Refused { ssid: "cafe".into(), error: "no address".into() });
        assert!(!n.at_rest());
        if key == Key::X {
            assert_eq!(press(&mut n, key), None);
        }
        assert_eq!(press(&mut n, key), Some(act));
    }
}

#[test]
fn rescan_is_a_letter_once_the_search_is_left() {
    let mut n = listed();
    press(&mut n, Key::F);
    assert_eq!(press(&mut n, Key::R), None, "typed");
    press(&mut n, Key::Escape);
    assert_eq!(press(&mut n, Key::R), Some(Act::Rescan));
    assert_eq!(press(&mut n, Key::R), None, "one scan at a time");
    press(&mut n, Key::S);
    assert!(n.prompt.mode != crate::prompt::Mode::Sort);
    n.got(Event::Failed("NetworkManager is not running".into()));
    assert!(!n.scanning);
}

#[test]
fn the_lists_follow_one_another_and_esc_goes_back_to_the_first() {
    let mut n = listed();
    n.got(Event::Overview(overview()));
    press(&mut n, Key::Escape);
    press(&mut n, Key::V);
    assert_eq!((n.view, n.at_rest(), n.prompt.takes_text()), (View::Saved, false, false));
    // A saved connection is asked about.
    assert_eq!(pick(&mut n, 1), None);
    assert_eq!(press(&mut n, Key::C), Some(Act::Up("u2".into())));
    n.got(Event::Done("u2".into()));
    press(&mut n, Key::V);
    assert_eq!(n.view, View::Links);
    // The switches, the VPNs, then the devices.
    assert_eq!(pick(&mut n, 0), Some(Act::Radio(false)));
    assert_eq!(pick(&mut n, 1), Some(Act::Networking(false)));
    assert_eq!(pick(&mut n, 2), Some(Act::Up("u2".into())));
    n.got(Event::Done("u2".into()));
    assert_eq!(pick(&mut n, 3), Some(Act::Device { name: "enp1s0".into(), up: true }));
    press(&mut n, Key::Escape);
    assert_eq!(n.view, View::Wifi);
    assert!(n.at_rest());
}

#[test]
fn settings_are_edited_and_only_then_saved() {
    let mut n = listed();
    let mut profile = Profile::new(Kind::Wifi);
    profile.uuid = Some("u1".into());
    profile.load(Field::Name, "home");
    profile.stored.insert(Field::Password);
    n.got(Event::Edit(Box::new(profile)));
    assert!(!n.at_rest() && !n.typing());
    assert_eq!(press(&mut n, Key::S), None, "nothing to save");
    // The name is the first row.
    press(&mut n, Key::Enter);
    assert!(n.typing());
    text(&mut n, "s2");
    press(&mut n, Key::Enter);
    let Some(Act::Save { profile, connect: false }) = press(&mut n, Key::S) else { panic!("not saved") };
    assert_eq!((profile.get(&Field::Name), profile.changed.len()), ("homes2", 1));
    n.got(Event::Invalid { field: Field::Name, error: "no".into() });
    assert!(n.form.as_ref().is_some_and(|f| f.rows()[0].wrong));
    // Changes are dropped only when Esc is pressed again.
    press(&mut n, Key::Escape);
    assert!(n.form.is_some());
    press(&mut n, Key::Escape);
    assert!(n.form.is_none() && n.at_rest());
}

#[test]
fn a_new_connection_is_saved_and_connected() {
    let mut n = listed();
    press(&mut n, Key::Escape);
    press(&mut n, Key::A);
    let rows = n.form.as_ref().unwrap().rows();
    assert!(matches!(&rows[0].value, Value::Choice { .. }));
    let Some(Act::Save { profile, connect: true }) = press(&mut n, Key::C) else { panic!("not saved") };
    assert_eq!(profile.uuid, None);
    n.got(Event::Saved);
    assert!(n.form.is_none());
    // Then it is being connected.
    assert!(n.busy.as_ref().is_some_and(|b| b.cancel));
}

#[test]
fn what_is_told_at_a_glance() {
    let mut n = listed();
    let mut o = overview();
    o.devices.push(Device {
        name: "wlan0".into(),
        kind: Kind::Wifi,
        state: "connected".into(),
        connection: Some(("home".into(), "u1".into())),
        connected: true,
        address: Some("192.168.1.5/24".into()),
    });
    n.got(Event::Overview(o));
    let pairs: Vec<_> = n.info().into_iter().map(|p| p.1).collect();
    assert_eq!(pairs, ["home", "70%", "192.168.1.5/24"]);
}
