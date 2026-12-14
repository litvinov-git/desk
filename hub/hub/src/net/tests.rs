//! The thread against the stand-in NetworkManager (`mock`).

use deskkit::fields::Secret;

use super::{
    mock::{Mock, RIGHT},
    settings::{EAP, text},
    *,
};

struct Rig {
    picker: Picker,
    mock: Mock,
}

fn rig() -> Rig {
    let mock = Mock::start();
    let address = mock.address.clone();
    let pace = Pace {
        tick: Duration::from_millis(10),
        wait: Duration::from_millis(600),
        long_wait: Duration::from_millis(900),
        grace: Duration::from_millis(50),
        scan: Duration::from_millis(300),
        refresh: Duration::from_secs(600),
    };
    let connect = move || {
        let bus = zbus::blocking::connection::Builder::address(address.as_str())?.build()?;
        Ok(Nm::new(bus))
    };
    Rig { picker: Picker::start(connect, pace, || {}), mock }
}

impl Rig {
    /// The events up to and including the first that `last` takes, and the list after it.
    fn until(&self, last: impl Fn(&Event) -> bool) -> (Event, Vec<Network>, Option<Overview>) {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut found = None;
        let mut overview = None;
        let mut seen = Vec::new();
        while Instant::now() < deadline {
            let left = deadline.saturating_duration_since(Instant::now());
            let Ok(event) = self.picker.got.recv_timeout(left) else { break };
            seen.push(format!("{event:?}"));
            match event {
                Event::Overview(o) => overview = Some(o),
                Event::Listed { networks, scanning } => {
                    let event = Event::Listed { networks: networks.clone(), scanning };
                    if let Some(found) = found {
                        return (found, networks, overview);
                    }
                    if last(&event) {
                        return (event, networks, overview);
                    }
                }
                event if last(&event) => found = Some(event),
                Event::Failed(error) => panic!("failed: {error}"),
                _ => {}
            }
        }
        panic!("not told: {seen:#?}");
    }

    /// Asks and waits for what comes of it.
    fn ask(&self, act: Act) -> (Event, Vec<Network>) {
        self.picker.ask(act);
        let (event, networks, _) =
            self.until(|e| !matches!(e, Event::Listed { .. } | Event::Overview(_) | Event::Saved));
        (event, networks)
    }

    fn connect(&self, ssid: &str, password: Option<&str>) -> (Event, Vec<Network>) {
        self.ask(Act::Connect { ssid: ssid.into(), password: password.map(str::to_string) })
    }

    fn profile(&self, target: Target) -> Profile {
        let (Event::Edit(profile), _) = self.ask(Act::Edit(target)) else { panic!("no settings") };
        *profile
    }
}

fn state<'a>(networks: &'a [Network], ssid: &str) -> &'a Network {
    networks.iter().find(|n| n.ssid == ssid).unwrap_or_else(|| panic!("no {ssid}"))
}

#[test]
fn what_is_known_is_listed_and_then_scanned() {
    let rig = rig();
    rig.picker.ask(Act::Rescan);
    let (first, ..) = rig.until(|e| matches!(e, Event::Listed { .. }));
    assert!(matches!(first, Event::Listed { scanning: true, .. }));
    let (_, networks, _) = rig.until(|e| matches!(e, Event::Listed { scanning: false, .. }));
    let names: Vec<_> = networks.iter().map(|n| (n.ssid.as_str(), n.secured, n.saved)).collect();
    assert_eq!(
        names,
        [
            ("home", true, true),
            ("cafe", false, false),
            ("lab", true, false),
            ("uni", true, false),
            ("slow", false, false),
            ("quick", true, false)
        ]
    );
}

#[test]
fn a_saved_network_is_joined_left_and_forgotten() {
    let rig = rig();
    let (event, networks) = rig.connect("home", None);
    assert_eq!(event, Event::Done("home".into()));
    assert!(state(&networks, "home").active);
    let (event, networks) = rig.ask(Act::Disconnect("home".into()));
    assert_eq!(event, Event::Done("home".into()));
    assert!(!state(&networks, "home").active);
    let (_, networks) = rig.ask(Act::Forget("home".into()));
    assert!(!state(&networks, "home").saved);
    assert_eq!(rig.mock.world.lock().unwrap().saved().count(), 0);
}

#[test]
fn a_new_network_asks_for_its_password_and_a_wrong_one_is_not_kept() {
    let rig = rig();
    let (event, _) = rig.connect("lab", None);
    assert_eq!(event, Event::Password { ssid: "lab".into(), rejected: false });
    let (event, networks) = rig.connect("lab", Some("wrongwrong"));
    assert_eq!(event, Event::Password { ssid: "lab".into(), rejected: true });
    assert!(!state(&networks, "lab").saved);
    // Too short to be one: asked again without touching anything.
    assert_eq!(rig.connect("lab", Some("x")).0, Event::Password { ssid: "lab".into(), rejected: true });
    let (event, networks) = rig.connect("lab", Some(RIGHT));
    assert_eq!(event, Event::Done("lab".into()));
    assert!(state(&networks, "lab").active && state(&networks, "lab").saved);
    let (event, networks) = rig.connect("cafe", None);
    assert_eq!(event, Event::Done("cafe".into()));
    assert!(state(&networks, "cafe").active);
}

#[test]
fn a_password_refused_at_once_is_asked_for_again() {
    let rig = rig();
    let (event, networks) = rig.connect("quick", Some("wrongwrong"));
    assert_eq!(event, Event::Password { ssid: "quick".into(), rejected: true });
    assert!(!state(&networks, "quick").saved);
}

#[test]
fn a_new_password_takes_the_place_of_a_saved_one() {
    let rig = rig();
    let psk = |rig: &Rig| {
        let world = rig.mock.world.lock().unwrap();
        text(&world.find("home").unwrap().secrets, SECURITY, "psk")
    };
    assert_eq!(rig.connect("home", Some("wrongwrong")).0, Event::Password { ssid: "home".into(), rejected: true });
    assert_eq!(psk(&rig).as_deref(), Some("wrongwrong"), "a saved connection stays");
    assert_eq!(rig.connect("home", Some(RIGHT)).0, Event::Done("home".into()));
    assert_eq!(psk(&rig).as_deref(), Some(RIGHT));
}

#[test]
fn an_enterprise_network_is_set_up_before_it_is_joined() {
    let rig = rig();
    let (Event::Edit(profile), _) = rig.connect("uni", None) else { panic!("no form") };
    assert_eq!((profile.uuid.clone(), profile.get(&Field::KeyMgmt)), (None, "wpa-eap"));
    let mut profile = profile;
    profile.set(Field::Identity, "me");
    profile.set_secret(Field::EapPassword, Secret::new(RIGHT.into()));
    let act = Act::Save { profile, connect: true };
    assert!(!format!("{act:?}").contains(RIGHT));
    let (event, networks) = rig.ask(act);
    assert!(matches!(event, Event::Done(_)), "{event:?}");
    assert!(state(&networks, "uni").active);
    let world = rig.mock.world.lock().unwrap();
    let saved = world.find("uni").unwrap();
    assert_eq!(text(&saved.secrets, EAP, "password").as_deref(), Some(RIGHT));
    assert_eq!(text(&saved.settings, EAP, "phase2-auth").as_deref(), Some("mschapv2"));
}

#[test]
fn saving_settings_keeps_the_password_and_what_it_does_not_know() {
    let rig = rig();
    let mut profile = rig.profile(Target::Network("home".into()));
    assert!(profile.stored.contains(&Field::Password));
    assert!(profile.secrets.is_empty());
    profile.set(Field::Priority, "3");
    profile.set(Field::Ip(Ip::V4, IpField::Dns), "9.9.9.9");
    profile.set(Field::Mac, "stable");
    let (event, _) = rig.ask(Act::Save { profile: Box::new(profile), connect: false });
    assert!(matches!(event, Event::Done(_)), "{event:?}");
    let world = rig.mock.world.lock().unwrap();
    let saved = world.find("home").unwrap();
    assert_eq!(text(&saved.secrets, SECURITY, "psk").as_deref(), Some(RIGHT));
    assert_eq!(settings::texts(&saved.settings, "connection", "permissions"), ["user:me:"]);
    assert_eq!(settings::texts(&saved.settings, "ipv4", "dns-data"), ["9.9.9.9"]);
    let read = settings::profile(&saved.settings);
    assert_eq!((read.get(&Field::Priority), read.get(&Field::Mac)), ("3", "stable"));
}

#[test]
fn a_setting_that_will_not_do_saves_nothing() {
    let rig = rig();
    let mut profile = rig.profile(Target::Network("home".into()));
    profile.set(Field::Priority, "first");
    profile.set(Field::Name, "house");
    let (event, _) = rig.ask(Act::Save { profile: Box::new(profile), connect: false });
    assert!(matches!(event, Event::Invalid { field: Field::Priority, .. }), "{event:?}");
    assert!(rig.mock.world.lock().unwrap().find("home").is_some());
}

#[test]
fn what_takes_too_long_is_refused_or_given_up() {
    let rig = rig();
    let (event, networks) = rig.connect("slow", None);
    assert_eq!(event, Event::Refused { ssid: "slow".into(), error: "it took too long".into() });
    // Kept, to be tried again or forgotten.
    assert!(state(&networks, "slow").saved);
    assert_eq!(
        rig.ask(Act::Wait("slow".into())).0,
        Event::Refused { ssid: "slow".into(), error: "it took too long".into() }
    );
    rig.ask(Act::Forget("slow".into()));
    rig.picker.ask(Act::Connect { ssid: "slow".into(), password: None });
    let (event, networks) = rig.ask(Act::Cancel);
    assert_eq!(event, Event::Done("slow".into()));
    assert!(!state(&networks, "slow").saved);
}

#[test]
fn the_overview_has_the_saved_and_the_devices_and_the_radio_is_switched() {
    let rig = rig();
    rig.connect("home", None);
    rig.picker.ask(Act::Radio(true));
    let (_, _, overview) = rig.until(|e| matches!(e, Event::Done(_)));
    let overview = overview.unwrap();
    assert_eq!(overview.saved.iter().map(|s| (s.name.as_str(), s.active)).collect::<Vec<_>>(), [("home", true)]);
    let wifi = overview.devices.iter().find(|d| d.name == "wlan0").unwrap();
    assert_eq!((wifi.connected, wifi.address.as_deref()), (true, Some("192.168.1.23/24")));
    assert_eq!(wifi.connection.as_ref().map(|c| c.0.as_str()), Some("home"));
    let profile = rig.profile(Target::Network("home".into()));
    let detail = |name: &str| profile.details.iter().find(|d| d.0 == name).map(|d| d.1.clone());
    assert_eq!(detail("IPv4 gateway").as_deref(), Some("192.168.1.1"));
    assert_eq!(detail("Frequency").as_deref(), Some("5 GHz, channel 36"));
    let (_, networks) = rig.ask(Act::Radio(false));
    assert!(networks.is_empty() && !rig.mock.world.lock().unwrap().wireless());
}
