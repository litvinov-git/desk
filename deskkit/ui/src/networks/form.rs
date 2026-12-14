//! A connection's settings as inline fields (`fields`): which rows there are follows from what is chosen in them.

use super::model::{Field, Ip, IpField, Kind, Profile};
use crate::fields::{Change, Fields, Row, Value};

/// A choice's values, each with what it is called.
type Choices = &'static [(&'static str, &'static str)];

const SECURITY: Choices = &[
    ("", "None"),
    ("owe", "Enhanced open"),
    ("wep", "WEP"),
    ("wpa-psk", "WPA2/WPA3 personal"),
    ("sae", "WPA3 personal"),
    ("wpa-eap", "WPA2/WPA3 enterprise"),
    ("wpa-eap-suite-b-192", "WPA3 enterprise 192-bit"),
];
const METERED: Choices = &[("0", "Guessed"), ("1", "Yes"), ("2", "No")];
const BAND: Choices = &[("", "Any"), ("a", "5 GHz"), ("bg", "2.4 GHz")];
const POWERSAVE: Choices = &[("0", "Default"), ("2", "Off"), ("3", "On")];
const PMF: Choices = &[("0", "Default"), ("1", "Off"), ("2", "Optional"), ("3", "Required")];
const EAP: Choices = &[("peap", "PEAP"), ("ttls", "TTLS"), ("tls", "TLS"), ("pwd", "PWD"), ("fast", "FAST")];
const PHASE2: Choices =
    &[("mschapv2", "MSCHAPv2"), ("mschap", "MSCHAP"), ("chap", "CHAP"), ("pap", "PAP"), ("gtc", "GTC"), ("md5", "MD5")];
const IP4: Choices = &[
    ("auto", "Automatic"),
    ("manual", "Manual"),
    ("link-local", "Link-local"),
    ("shared", "Shared"),
    ("disabled", "Disabled"),
];
const IP6: Choices = &[
    ("auto", "Automatic"),
    ("dhcp", "DHCP only"),
    ("manual", "Manual"),
    ("link-local", "Link-local"),
    ("shared", "Shared"),
    ("ignore", "Ignored"),
    ("disabled", "Disabled"),
];
const PRIVACY: Choices = &[("-1", "Default"), ("0", "Off"), ("1", "Prefer public"), ("2", "Prefer temporary")];
/// The hardware address shown to the network; `custom` stands for one typed in the row below.
const MAC: Choices = &[
    ("", "Default"),
    ("preserve", "Preserve"),
    ("permanent", "Hardware's"),
    ("random", "Random"),
    ("stable", "Stable"),
    (CUSTOM, "Custom"),
];
const CUSTOM: &str = "custom";

/// What a new connection can be: a kind, or settings from a file (`None`).
const NEW: [(Option<Kind>, &str); 4] = [
    (Some(Kind::Wifi), "Wi-Fi"),
    (Some(Kind::Wired), "Ethernet"),
    (Some(Kind::WireGuard), "WireGuard"),
    (None, "Import a file"),
];

/// What a row stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Slot {
    Heading,
    Info,
    Field(Field),
    /// The address typed for a custom `Field::Mac`.
    Address,
    /// What kind of connection to make.
    New,
    Path,
    Import,
}

/// What a key or a click in the form asks of its owner.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Ask {
    Import(String),
}

/// The settings being edited.
pub(super) struct Form {
    pub profile: Profile,
    pub fields: Fields,
    /// Made with "Add": its kind can be chosen.
    free: bool,
    /// The file to import from, when that was chosen.
    path: Option<String>,
    /// The setting that would not do.
    pub wrong: Option<Field>,
    /// Esc was pressed with changes: once more drops them.
    pub discard: bool,
    /// Whether to forget the connection is being asked.
    pub forgetting: bool,
}

impl Form {
    pub fn new(profile: Profile) -> Self {
        Self {
            profile,
            fields: Fields::default(),
            free: false,
            path: None,
            wrong: None,
            discard: false,
            forgetting: false,
        }
    }

    /// An empty connection of the user's choosing; a Wi-Fi one that does not announce itself to begin with.
    pub fn add() -> Self {
        Self { free: true, ..Self::new(blank(Kind::Wifi)) }
    }

    /// Marks the setting that will not do, and puts the highlight on it.
    pub fn refuse(&mut self, field: Field) {
        self.wrong = Some(field);
        if let Some(at) = self.rows().iter().position(|r| r.wrong) {
            (self.fields.prompt.selected, self.fields.prompt.item, self.fields.prompt.reveal) = (at, true, true);
        }
    }

    pub fn importing(&self) -> bool {
        self.path.is_some()
    }

    pub fn rows(&self) -> Vec<Row> {
        self.slots().into_iter().map(|(_, row)| row).collect()
    }

    pub fn apply(&mut self, change: Change) -> Option<Ask> {
        let slots = self.slots();
        let at = match change {
            Change::Text(at, _)
            | Change::Secret(at, _)
            | Change::Choice(at, _)
            | Change::Switch(at, _)
            | Change::Press(at) => at,
        };
        let (slot, row) = slots.get(at)?.clone();
        self.wrong = None;
        match (slot, change) {
            (Slot::New, Change::Choice(_, to)) => self.make(to),
            (Slot::Path, Change::Text(_, path)) => self.path = Some(path),
            (Slot::Import, _) => return self.path.clone().filter(|p| !p.is_empty()).map(Ask::Import),
            (Slot::Address, Change::Text(_, text)) => {
                let text = text.trim();
                self.profile.set(Field::Mac, if text.is_empty() { CUSTOM } else { text });
            }
            (Slot::Field(field), Change::Text(_, text)) => {
                // Spaces around a name can be meant.
                let text = match field {
                    Field::Name | Field::Ssid | Field::Identity | Field::AnonymousIdentity => text,
                    _ => text.trim().to_string(),
                };
                self.profile.set(field, text);
            }
            (Slot::Field(field), Change::Secret(_, secret)) => self.profile.set_secret(field, secret),
            (Slot::Field(field), Change::Switch(_, on)) => self.profile.set(field, if on { "yes" } else { "no" }),
            (Slot::Field(field), Change::Choice(_, to)) => {
                let Value::Choice { options, .. } = row.value else { return None };
                let chosen = options.get(to)?;
                let choices = choices(&field)?;
                let value = choices.iter().find(|c| c.1 == chosen).map_or(chosen.as_str(), |c| c.0);
                self.profile.set(field, value);
            }
            _ => {}
        }
        None
    }

    /// Starts over as the `to`th of `NEW`, keeping the name.
    fn make(&mut self, to: usize) {
        let Some(&(kind, _)) = NEW.get(to) else { return };
        let name = self.profile.get(&Field::Name).to_string();
        match kind {
            Some(kind) => {
                self.path = None;
                self.profile = blank(kind);
                if !name.is_empty() {
                    self.profile.set(Field::Name, name);
                }
            }
            None => self.path = Some(String::new()),
        }
    }

    fn slots(&self) -> Vec<(Slot, Row)> {
        let mut out = Rows { form: self, out: Vec::new() };
        let p = &self.profile;
        if self.free {
            let at =
                if self.importing() { 3 } else { NEW.iter().position(|n| n.0 == Some(p.kind)).unwrap_or_default() };
            let options = NEW.iter().map(|n| n.1.to_string()).collect();
            out.push(Slot::New, "Type", Value::Choice { options, at });
        }
        if let Some(path) = &self.path {
            out.push(Slot::Path, "File", Value::Text { text: path.clone(), hint: "/path/to/vpn.ovpn or .conf" });
            out.push(Slot::Import, "Import", Value::Button("OpenVPN (.ovpn) or WireGuard (.conf)".into()));
            return out.out;
        }
        out.text("Name", Field::Name, if p.kind == Kind::Wifi { "the network's" } else { "" });
        out.switch("Connect by itself", Field::Autoconnect);
        out.text("Priority", Field::Priority, "0");
        out.choice("Metered", Field::Metered);
        match p.kind {
            Kind::Wifi => out.wifi(),
            Kind::Wired => {
                out.heading("Ethernet");
                out.text("Interface", Field::Interface, "any");
                out.mac();
                out.text("MTU", Field::Mtu, "automatic");
                if p.stored.contains(&Field::EapPassword) || !p.get(&Field::Identity).is_empty() {
                    out.heading("802.1X");
                    out.enterprise();
                }
            }
            Kind::Vpn => out.vpn(),
            Kind::WireGuard => out.wireguard(),
            Kind::Other => out.text("Interface", Field::Interface, "any"),
        }
        out.ip(Ip::V4);
        out.ip(Ip::V6);
        if !p.details.is_empty() {
            out.heading("Now");
            for (name, value) in &p.details {
                out.push(Slot::Info, name, Value::Info(value.clone()));
            }
        }
        out.out
    }
}

/// A connection of `kind` with nothing set yet.
fn blank(kind: Kind) -> Profile {
    let mut p = Profile::new(kind);
    match kind {
        Kind::Wifi => {
            p.set(Field::Hidden, "yes");
            p.set(Field::KeyMgmt, "wpa-psk");
        }
        Kind::Wired => p.set(Field::Name, "Wired"),
        Kind::WireGuard => {
            p.set(Field::Name, "wg0");
            p.set(Field::Interface, "wg0");
            p.set(Field::Ip(Ip::V4, IpField::Method), "manual");
            p.set(Field::Ip(Ip::V6, IpField::Method), "disabled");
        }
        Kind::Vpn | Kind::Other => {}
    }
    p
}

fn choices(field: &Field) -> Option<Choices> {
    Some(match field {
        Field::KeyMgmt => SECURITY,
        Field::Metered => METERED,
        Field::Band => BAND,
        Field::Powersave => POWERSAVE,
        Field::Pmf => PMF,
        Field::EapMethod => EAP,
        Field::Phase2 => PHASE2,
        Field::Mac => MAC,
        Field::Ip(Ip::V4, IpField::Method) => IP4,
        Field::Ip(Ip::V6, IpField::Method) => IP6,
        Field::Ip(_, IpField::Privacy) => PRIVACY,
        _ => return None,
    })
}

/// The rows as they are put together.
struct Rows<'a> {
    form: &'a Form,
    out: Vec<(Slot, Row)>,
}

impl Rows<'_> {
    fn push(&mut self, slot: Slot, name: &str, value: Value) {
        let mut row = Row::new(name, value);
        row.wrong = matches!(&slot, Slot::Field(f) if self.form.wrong.as_ref() == Some(f));
        self.out.push((slot, row));
    }

    fn heading(&mut self, name: &str) {
        self.push(Slot::Heading, name, Value::Heading);
    }

    fn text(&mut self, name: &str, field: Field, hint: &'static str) {
        let value = self.form.profile.get(&field);
        // A number left at its default says so in the hint's grey.
        let text = if field == Field::Priority && value == "0" { "" } else { value };
        let value = Value::Text { text: text.to_string(), hint };
        self.push(Slot::Field(field), name, value);
    }

    fn secret(&mut self, name: &str, field: Field, hint: &'static str) {
        let p = &self.form.profile;
        let typed = p.secrets.get(&field).map_or(0, |s| s.expose().chars().count());
        let value = Value::Secret { typed, saved: p.stored.contains(&field), hint };
        self.push(Slot::Field(field), name, value);
    }

    fn switch(&mut self, name: &str, field: Field) {
        let on = self.form.profile.get(&field) == "yes";
        self.push(Slot::Field(field), name, Value::Switch(on));
    }

    fn choice(&mut self, name: &str, field: Field) {
        let current = self.form.profile.get(&field);
        let Some(choices) = choices(&field) else { return };
        let mut options: Vec<String> = choices.iter().map(|c| c.1.to_string()).collect();
        // What is not offered is still shown, and kept unless another is chosen.
        let at = choices.iter().position(|c| c.0 == current).unwrap_or_else(|| {
            options.push(current.to_string());
            options.len() - 1
        });
        self.push(Slot::Field(field), name, Value::Choice { options, at });
    }

    fn mac(&mut self) {
        let current = self.form.profile.get(&Field::Mac);
        let named = MAC.iter().position(|c| c.0 == current);
        let custom = named.is_none_or(|at| MAC[at].0 == CUSTOM);
        let options = MAC.iter().map(|c| c.1.to_string()).collect();
        let at = named.unwrap_or(MAC.len() - 1);
        self.push(Slot::Field(Field::Mac), "MAC address", Value::Choice { options, at });
        if custom {
            let text = if current == CUSTOM { String::new() } else { current.to_string() };
            self.push(Slot::Address, "Address", Value::Text { text, hint: "aa:bb:cc:dd:ee:ff" });
        }
    }

    fn wifi(&mut self) {
        self.heading("Wi-Fi");
        self.text("Network", Field::Ssid, "its name (SSID)");
        self.switch("Hidden", Field::Hidden);
        self.choice("Security", Field::KeyMgmt);
        match self.form.profile.get(&Field::KeyMgmt) {
            "" | "owe" => {}
            "wpa-psk" | "sae" => {
                self.secret("Password", Field::Password, "not set");
                self.choice("Protected frames", Field::Pmf);
            }
            "wep" => self.secret("Key", Field::Password, "not set"),
            "wpa-eap" | "wpa-eap-suite-b-192" => {
                self.enterprise();
                self.choice("Protected frames", Field::Pmf);
            }
            _ => {}
        }
        self.choice("Band", Field::Band);
        self.text("Access point", Field::Bssid, "any");
        self.mac();
        self.text("MTU", Field::Mtu, "automatic");
        self.choice("Power saving", Field::Powersave);
    }

    fn enterprise(&mut self) {
        self.choice("Method", Field::EapMethod);
        let method = self.form.profile.get(&Field::EapMethod).to_string();
        self.text("Identity", Field::Identity, "user name");
        if matches!(method.as_str(), "peap" | "ttls" | "fast") {
            self.text("Anonymous", Field::AnonymousIdentity, "optional");
            self.choice("Inner method", Field::Phase2);
        }
        if method == "tls" {
            self.text("Certificate", Field::ClientCert, "/path/to/client.pem");
            self.text("Private key", Field::PrivateKey, "/path/to/client.key");
            self.secret("Key password", Field::KeyPassword, "not set");
        } else {
            self.secret("Password", Field::EapPassword, "not set");
        }
        if method != "pwd" {
            self.text("CA certificate", Field::CaCert, "/path/to/ca.pem");
            self.switch("System CAs", Field::SystemCa);
            self.text("Server domain", Field::Domain, "checked against its certificate");
        }
    }

    fn vpn(&mut self) {
        self.heading("VPN");
        let service = self.form.profile.get(&Field::VpnService);
        let service = service.rsplit('.').next().unwrap_or(service).to_string();
        self.push(Slot::Info, "Plugin", Value::Info(service));
        let keys: Vec<String> = self
            .form
            .profile
            .values
            .keys()
            .filter_map(|f| match f {
                Field::VpnData(key) => Some(key.clone()),
                _ => None,
            })
            .collect();
        for key in keys {
            let name = key.clone();
            self.text(&name, Field::VpnData(key), "");
        }
        self.secret("Password", Field::VpnPassword, "not stored");
    }

    fn wireguard(&mut self) {
        self.heading("WireGuard");
        self.text("Interface", Field::Interface, "wg0");
        self.secret("Private key", Field::WgPrivateKey, "not set");
        self.text("Listen port", Field::WgPort, "automatic");
        self.text("MTU", Field::Mtu, "automatic");
        self.heading("Peer");
        self.text("Public key", Field::PeerKey, "");
        self.text("Endpoint", Field::PeerEndpoint, "host:port");
        self.text("Allowed IPs", Field::PeerAllowed, "like 0.0.0.0/0, ::/0");
        self.secret("Preshared key", Field::PeerPreshared, "none");
        self.text("Keepalive", Field::PeerKeepalive, "off, in seconds");
    }

    fn ip(&mut self, ip: Ip) {
        let (title, example, server) = match ip {
            Ip::V4 => ("IPv4", "like 192.168.1.10/24", "like 192.168.1.1"),
            Ip::V6 => ("IPv6", "like 2001:db8::10/64", "like 2001:db8::1"),
        };
        let field = |f| Field::Ip(ip, f);
        self.heading(title);
        self.choice("Method", field(IpField::Method));
        let method = self.form.profile.get(&field(IpField::Method)).to_string();
        if matches!(method.as_str(), "disabled" | "ignore") {
            return;
        }
        let auto = matches!(method.as_str(), "auto" | "dhcp");
        // Addresses can be added to the automatic ones, so ones that are there are shown.
        if method == "manual" || !self.form.profile.get(&field(IpField::Addresses)).is_empty() {
            self.text("Addresses", field(IpField::Addresses), example);
            self.text("Gateway", field(IpField::Gateway), server);
        }
        self.text("DNS servers", field(IpField::Dns), if auto { "none added" } else { server });
        self.text("Search domains", field(IpField::Search), "none");
        if auto {
            self.switch("Automatic DNS", field(IpField::AutoDns));
            self.switch("Automatic routes", field(IpField::AutoRoutes));
            self.text("DHCP hostname", field(IpField::Hostname), "the machine's");
        }
        self.text("Routes", field(IpField::Routes), "network/prefix gateway metric");
        self.text("Route metric", field(IpField::Metric), "automatic");
        self.switch("Default route", field(IpField::DefaultRoute));
        if ip == Ip::V6 && auto {
            self.choice("Temporary address", field(IpField::Privacy));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(form: &Form, name: &str) -> usize {
        form.rows().iter().position(|r| r.name == name).unwrap_or_else(|| panic!("no row {name}"))
    }

    fn has(form: &Form, name: &str) -> bool {
        form.rows().iter().any(|r| r.name == name)
    }

    fn choose(form: &mut Form, name: &str, chosen: &str) {
        let at = at(form, name);
        let Value::Choice { options, .. } = &form.rows()[at].value else { panic!("{name} is no choice") };
        let to = options.iter().position(|o| o == chosen).unwrap();
        form.apply(Change::Choice(at, to));
    }

    #[test]
    fn the_rows_follow_what_is_chosen() {
        let mut form = Form::add();
        assert!(has(&form, "Password") && !has(&form, "Identity") && !has(&form, "Addresses"));
        choose(&mut form, "Security", "WPA2/WPA3 enterprise");
        assert!(has(&form, "Identity") && has(&form, "Inner method"));
        choose(&mut form, "Method", "TLS");
        assert!(has(&form, "Private key") && !has(&form, "Inner method"));
        choose(&mut form, "Security", "None");
        assert!(!has(&form, "Identity") && !has(&form, "Password"));
        choose(&mut form, "Method", "Manual");
        assert!(has(&form, "Addresses"));
        assert_eq!(form.profile.get(&Field::Ip(Ip::V4, IpField::Method)), "manual");
        choose(&mut form, "Type", "WireGuard");
        assert!(has(&form, "Private key") && !has(&form, "Security"));
        choose(&mut form, "Type", "Import a file");
        assert_eq!(form.rows().len(), 3);
        let path = at(&form, "File");
        assert_eq!(form.apply(Change::Press(at(&form, "Import"))), None, "no file named");
        form.apply(Change::Text(path, "/tmp/a.ovpn".into()));
        assert_eq!(form.apply(Change::Press(at(&form, "Import"))), Some(Ask::Import("/tmp/a.ovpn".into())));
    }

    #[test]
    fn a_custom_address_is_typed_below() {
        let mut form = Form::add();
        assert!(!has(&form, "Address"));
        choose(&mut form, "MAC address", "Custom");
        let at = at(&form, "Address");
        form.apply(Change::Text(at, " aa:bb:cc:dd:ee:ff ".into()));
        assert_eq!(form.profile.get(&Field::Mac), "aa:bb:cc:dd:ee:ff");
        choose(&mut form, "MAC address", "Random");
        assert!(!has(&form, "Address"));
    }

    #[test]
    fn only_what_was_changed_is_marked() {
        let mut p = Profile::new(Kind::Wifi);
        p.load(Field::Name, "home");
        p.load(Field::Metered, "7");
        let mut form = Form::new(p);
        assert!(!form.profile.dirty());
        let at_metered = at(&form, "Metered");
        assert!(matches!(&form.rows()[at_metered].value, Value::Choice { options, at: 3 } if options[3] == "7"));
        let name = at(&form, "Name");
        form.apply(Change::Text(name, "house".into()));
        assert_eq!(form.profile.changed.iter().collect::<Vec<_>>(), [&Field::Name]);
    }
}
