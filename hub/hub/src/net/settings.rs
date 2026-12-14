//! NetworkManager's settings of a connection (`a{sa{sv}}`) as a `Profile` and back. Only what was changed in the
//! profile is written; every other key stays as NetworkManager gave it.

use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};

use deskkit::networks::{Field, Ip, IpField, Kind, Profile};
use zbus::zvariant::{OwnedValue, Value};

/// The settings of a connection, by setting and then key.
pub type Dict = HashMap<String, HashMap<String, OwnedValue>>;

pub const WIFI: &str = "802-11-wireless";
pub const SECURITY: &str = "802-11-wireless-security";
pub const EAP: &str = "802-1x";
const WIRED: &str = "802-3-ethernet";

/// The settings whose secrets `GetSecrets` hands out.
pub const WITH_SECRETS: [&str; 4] = [SECURITY, EAP, "vpn", "wireguard"];

/// A change that will not do, and why.
pub type Wrong = (Field, String);

pub fn owned(value: impl Into<Value<'static>>) -> OwnedValue {
    // Only file descriptors cannot be held.
    OwnedValue::try_from(value.into()).expect("a plain value")
}

fn value<'a>(dict: &'a Dict, setting: &str, key: &str) -> Option<&'a Value<'static>> {
    dict.get(setting)?.get(key).map(|v| &**v)
}

pub fn text(dict: &Dict, setting: &str, key: &str) -> Option<String> {
    value(dict, setting, key)?.downcast_ref::<&str>().ok().map(str::to_string)
}

fn number(dict: &Dict, setting: &str, key: &str) -> Option<i64> {
    match value(dict, setting, key)? {
        Value::I32(n) => Some((*n).into()),
        Value::U32(n) => Some((*n).into()),
        Value::I64(n) => Some(*n),
        Value::U64(n) => i64::try_from(*n).ok(),
        _ => None,
    }
}

fn flag(dict: &Dict, setting: &str, key: &str) -> Option<bool> {
    value(dict, setting, key)?.downcast_ref::<bool>().ok()
}

fn owned_value(dict: &Dict, setting: &str, key: &str) -> Option<OwnedValue> {
    dict.get(setting)?.get(key)?.try_clone().ok()
}

pub fn bytes(dict: &Dict, setting: &str, key: &str) -> Option<Vec<u8>> {
    Vec::<u8>::try_from(owned_value(dict, setting, key)?).ok()
}

pub fn texts(dict: &Dict, setting: &str, key: &str) -> Vec<String> {
    owned_value(dict, setting, key).and_then(|v| Vec::<String>::try_from(v).ok()).unwrap_or_default()
}

fn maps(dict: &Dict, setting: &str, key: &str) -> Vec<HashMap<String, OwnedValue>> {
    owned_value(dict, setting, key)
        .and_then(|v| Vec::<HashMap<String, OwnedValue>>::try_from(v).ok())
        .unwrap_or_default()
}

pub fn string_map(dict: &Dict, setting: &str, key: &str) -> HashMap<String, String> {
    owned_value(dict, setting, key).and_then(|v| HashMap::<String, String>::try_from(v).ok()).unwrap_or_default()
}

fn entry(map: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    map.get(key)?.downcast_ref::<&str>().ok().map(str::to_string)
}

fn entry_number(map: &HashMap<String, OwnedValue>, key: &str) -> Option<u32> {
    map.get(key)?.downcast_ref::<u32>().ok()
}

pub fn set(dict: &mut Dict, setting: &str, key: &str, value: impl Into<Value<'static>>) {
    dict.entry(setting.to_string()).or_default().insert(key.to_string(), owned(value));
}

fn remove(dict: &mut Dict, setting: &str, keys: &[&str]) {
    if let Some(setting) = dict.get_mut(setting) {
        for key in keys {
            setting.remove(*key);
        }
    }
}

pub fn kind(connection_type: &str) -> Kind {
    match connection_type {
        WIFI => Kind::Wifi,
        WIRED => Kind::Wired,
        "vpn" => Kind::Vpn,
        "wireguard" => Kind::WireGuard,
        _ => Kind::Other,
    }
}

fn connection_type(kind: Kind) -> &'static str {
    match kind {
        Kind::Wifi => WIFI,
        Kind::Wired => WIRED,
        Kind::Vpn => "vpn",
        Kind::WireGuard => "wireguard",
        Kind::Other => "generic",
    }
}

fn mac_text(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

fn mac_bytes(text: &str) -> Option<Vec<u8>> {
    let bytes: Option<Vec<u8>> =
        text.split(':').map(|part| (part.len() == 2).then(|| u8::from_str_radix(part, 16).ok()).flatten()).collect();
    bytes.filter(|b| b.len() == 6)
}

/// A certificate or key setting as a path; NetworkManager holds `file://path` and a NUL.
fn path_of(bytes: &[u8]) -> String {
    let bytes = bytes.strip_suffix(&[0]).unwrap_or(bytes);
    match std::str::from_utf8(bytes).ok().and_then(|s| s.strip_prefix("file://")) {
        Some(path) => path.to_string(),
        None if bytes.is_empty() => String::new(),
        None => "(held in the connection)".into(),
    }
}

fn file_bytes(path: &str) -> Vec<u8> {
    let mut bytes = format!("file://{path}").into_bytes();
    bytes.push(0);
    bytes
}

/// A secret the settings say is stored by NetworkManager itself (flags 0), which it does not hand out here.
fn stored(dict: &Dict, setting: &str, flags: &str) -> bool {
    dict.contains_key(setting) && number(dict, setting, flags).unwrap_or(0) == 0
}

/// What the settings say, as a profile. No secret is read.
pub fn profile(dict: &Dict) -> Profile {
    let kind = kind(&text(dict, "connection", "type").unwrap_or_default());
    let mut p = Profile::new(kind);
    p.uuid = text(dict, "connection", "uuid");
    let mut load = |field: Field, value: Option<String>| {
        if let Some(value) = value
            && value != field.default_value()
        {
            p.load(field, value);
        }
    };
    let yes = |on: bool| if on { "yes" } else { "no" }.to_string();
    let shown = |n: i64| n.to_string();
    let positive = |n: i64| (n > 0).then(|| n.to_string());

    load(Field::Name, text(dict, "connection", "id"));
    load(Field::Interface, text(dict, "connection", "interface-name"));
    load(Field::Autoconnect, flag(dict, "connection", "autoconnect").map(yes));
    load(Field::Priority, number(dict, "connection", "autoconnect-priority").map(shown));
    // -1 is how it is when nothing is set.
    load(Field::Metered, number(dict, "connection", "metered").map(|n| n.max(0).to_string()));

    let link = if kind == Kind::Wired { WIRED } else { WIFI };
    let assigned = text(dict, link, "assigned-mac-address");
    load(Field::Mac, assigned.or_else(|| bytes(dict, link, "cloned-mac-address").map(|b| mac_text(&b))));
    let mtu = if kind == Kind::WireGuard { "wireguard" } else { link };
    load(Field::Mtu, number(dict, mtu, "mtu").and_then(positive));

    load(Field::Ssid, bytes(dict, WIFI, "ssid").map(|b| String::from_utf8_lossy(&b).into_owned()));
    load(Field::Hidden, flag(dict, WIFI, "hidden").map(yes));
    load(Field::Bssid, bytes(dict, WIFI, "bssid").map(|b| mac_text(&b)));
    load(Field::Band, text(dict, WIFI, "band"));
    load(Field::Powersave, number(dict, WIFI, "powersave").map(shown));

    let key = text(dict, SECURITY, "key-mgmt");
    load(Field::KeyMgmt, key.map(|k| if k == "none" { "wep".into() } else { k }));
    load(Field::Pmf, number(dict, SECURITY, "pmf").map(shown));

    load(Field::EapMethod, texts(dict, EAP, "eap").into_iter().next());
    load(Field::Phase2, text(dict, EAP, "phase2-auth").or_else(|| text(dict, EAP, "phase2-autheap")));
    load(Field::Identity, text(dict, EAP, "identity"));
    load(Field::AnonymousIdentity, text(dict, EAP, "anonymous-identity"));
    load(Field::CaCert, bytes(dict, EAP, "ca-cert").map(|b| path_of(&b)));
    load(Field::ClientCert, bytes(dict, EAP, "client-cert").map(|b| path_of(&b)));
    load(Field::PrivateKey, bytes(dict, EAP, "private-key").map(|b| path_of(&b)));
    load(Field::SystemCa, flag(dict, EAP, "system-ca-certs").map(yes));
    load(Field::Domain, text(dict, EAP, "domain-suffix-match"));

    load(Field::VpnService, text(dict, "vpn", "service-type"));
    let data = string_map(dict, "vpn", "data");
    for (key, value) in &data {
        // Where the password is kept is not for the user to type.
        if !key.ends_with("-flags") {
            load(Field::VpnData(key.clone()), Some(value.clone()));
        }
    }

    load(Field::WgPort, number(dict, "wireguard", "listen-port").and_then(positive));
    let peer = maps(dict, "wireguard", "peers").into_iter().next();
    if let Some(peer) = &peer {
        load(Field::PeerKey, entry(peer, "public-key"));
        load(Field::PeerEndpoint, entry(peer, "endpoint"));
        let allowed = peer.get("allowed-ips").and_then(|v| v.try_clone().ok());
        load(Field::PeerAllowed, allowed.and_then(|v| Vec::<String>::try_from(v).ok()).map(|a| a.join(", ")));
        load(Field::PeerKeepalive, entry_number(peer, "persistent-keepalive").map(|n| n.to_string()));
    }

    for (ip, setting) in [(Ip::V4, "ipv4"), (Ip::V6, "ipv6")] {
        let field = |f| Field::Ip(ip, f);
        load(field(IpField::Method), text(dict, setting, "method"));
        let addresses: Vec<String> = maps(dict, setting, "address-data")
            .iter()
            .filter_map(|a| Some(format!("{}/{}", entry(a, "address")?, entry_number(a, "prefix")?)))
            .collect();
        load(field(IpField::Addresses), Some(addresses.join(", ")));
        load(field(IpField::Gateway), text(dict, setting, "gateway"));
        let mut dns = texts(dict, setting, "dns-data");
        if dns.is_empty() {
            dns = old_dns(dict, setting);
        }
        load(field(IpField::Dns), Some(dns.join(", ")));
        load(field(IpField::Search), Some(texts(dict, setting, "dns-search").join(", ")));
        load(field(IpField::AutoDns), flag(dict, setting, "ignore-auto-dns").map(|on| yes(!on)));
        load(field(IpField::AutoRoutes), flag(dict, setting, "ignore-auto-routes").map(|on| yes(!on)));
        load(field(IpField::DefaultRoute), flag(dict, setting, "never-default").map(|on| yes(!on)));
        let routes: Vec<String> = maps(dict, setting, "route-data")
            .iter()
            .filter_map(|r| {
                let mut route = format!("{}/{}", entry(r, "dest")?, entry_number(r, "prefix")?);
                let via = entry(r, "next-hop");
                let metric = entry_number(r, "metric");
                if via.is_some() || metric.is_some() {
                    let unset = if ip == Ip::V4 { "0.0.0.0" } else { "::" };
                    route = format!("{route} {}", via.as_deref().unwrap_or(unset));
                }
                if let Some(metric) = metric {
                    route = format!("{route} {metric}");
                }
                Some(route)
            })
            .collect();
        load(field(IpField::Routes), Some(routes.join(", ")));
        load(field(IpField::Metric), number(dict, setting, "route-metric").filter(|&n| n >= 0).map(shown));
        load(field(IpField::Hostname), text(dict, setting, "dhcp-hostname"));
        load(field(IpField::Privacy), number(dict, setting, "ip6-privacy").map(shown));
    }

    // Which secrets there are, by their flags.
    let mut have = |there: bool, field: Field| {
        if there {
            p.stored.insert(field);
        }
    };
    match text(dict, SECURITY, "key-mgmt").as_deref() {
        Some("wpa-psk" | "sae") => have(stored(dict, SECURITY, "psk-flags"), Field::Password),
        Some("none") => have(stored(dict, SECURITY, "wep-key-flags"), Field::Password),
        _ => {}
    }
    let method = texts(dict, EAP, "eap").into_iter().next();
    match method.as_deref() {
        Some("tls") => have(stored(dict, EAP, "private-key-password-flags"), Field::KeyPassword),
        Some(_) => have(stored(dict, EAP, "password-flags"), Field::EapPassword),
        None => {}
    }
    have(stored(dict, "wireguard", "private-key-flags"), Field::WgPrivateKey);
    have(data.get("password-flags").is_some_and(|f| f == "0"), Field::VpnPassword);
    have(
        peer.is_some_and(|p| {
            entry_number(&p, "preshared-key-flags") == Some(0) && p.contains_key("preshared-key-flags")
        }),
        Field::PeerPreshared,
    );
    p
}

/// The DNS servers as older NetworkManager gives them.
fn old_dns(dict: &Dict, setting: &str) -> Vec<String> {
    let Some(value) = owned_value(dict, setting, "dns") else { return Vec::new() };
    if setting == "ipv4" {
        // Addresses in network order, as numbers.
        let all = Vec::<u32>::try_from(value).unwrap_or_default();
        all.into_iter().map(|n| Ipv4Addr::from(n.to_ne_bytes()).to_string()).collect()
    } else {
        let all = Vec::<Vec<u8>>::try_from(value).unwrap_or_default();
        let address = |b: Vec<u8>| Some(Ipv6Addr::from(<[u8; 16]>::try_from(b).ok()?).to_string());
        all.into_iter().filter_map(address).collect()
    }
}

fn list(text: &str) -> Vec<String> {
    text.split([',', ';']).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect()
}

/// An address of the protocol `ip`.
fn address(ip: Ip, text: &str) -> Option<IpAddr> {
    let address: IpAddr = text.parse().ok()?;
    (address.is_ipv4() == (ip == Ip::V4)).then_some(address)
}

fn prefixed(ip: Ip, text: &str) -> Option<(String, u32)> {
    let (host, prefix) = text.split_once('/')?;
    let prefix: u32 = prefix.parse().ok()?;
    let most = if ip == Ip::V4 { 32 } else { 128 };
    address(ip, host).filter(|_| prefix <= most).map(|a| (a.to_string(), prefix))
}

/// Writes a number's text to the key, or removes it when empty.
fn put_number<T: std::str::FromStr + Into<Value<'static>>>(
    dict: &mut Dict,
    setting: &str,
    key: &str,
    field: &Field,
    text: &str,
) -> Result<(), Wrong> {
    if text.is_empty() {
        remove(dict, setting, &[key]);
        return Ok(());
    }
    let number: T = text.parse().map_err(|_| (field.clone(), format!("{text} is not a number that will do")))?;
    set(dict, setting, key, number);
    Ok(())
}

fn put_text(dict: &mut Dict, setting: &str, key: &str, text: &str) {
    if text.is_empty() {
        remove(dict, setting, &[key]);
    } else {
        set(dict, setting, key, text.to_string());
    }
}

/// Writes what was changed in `profile` into `dict`: the settings as NetworkManager has them, with their secrets, or
/// nothing for a new connection.
pub fn apply(dict: &mut Dict, profile: &Profile) -> Result<(), Wrong> {
    let new = profile.uuid.is_none();
    if new {
        set(dict, "connection", "type", connection_type(profile.kind).to_string());
        let name = match profile.title() {
            "" => profile.kind.name(),
            name => name,
        };
        set(dict, "connection", "id", name.to_string());
        match profile.kind {
            Kind::Wifi if profile.get(&Field::Ssid).is_empty() => {
                return Err((Field::Ssid, "the network needs its name".into()));
            }
            Kind::Wifi => set(dict, WIFI, "mode", "infrastructure".to_string()),
            Kind::Wired => {
                dict.entry(WIRED.to_string()).or_default();
            }
            Kind::WireGuard if profile.get(&Field::Interface).is_empty() => {
                return Err((Field::Interface, "WireGuard needs an interface name".into()));
            }
            _ => {}
        }
    }

    // Everything set in a new one is written; in a saved one only what was changed.
    let mut fields: Vec<Field> = if new {
        profile.values.keys().chain(profile.secrets.keys()).cloned().collect()
    } else {
        profile.changed.iter().cloned().collect()
    };
    // What there is to write the rest into comes first.
    fields.sort_by_key(|f| match f {
        Field::KeyMgmt => 0,
        Field::Ip(_, IpField::Method) => 1,
        _ => 2,
    });
    for field in &fields {
        apply_one(dict, profile, field)?;
    }
    finish(dict, profile)
}

/// What a connection cannot be without, once all changes are in.
fn finish(dict: &mut Dict, profile: &Profile) -> Result<(), Wrong> {
    let key = text(dict, SECURITY, "key-mgmt");
    let enterprise = key.as_deref().is_some_and(|k| k.starts_with("wpa-eap"));
    let changed = profile.uuid.is_none() || profile.changed.contains(&Field::KeyMgmt);
    if enterprise && changed {
        if texts(dict, EAP, "eap").is_empty() {
            apply_one(dict, profile, &Field::EapMethod)?;
        }
        if text(dict, EAP, "identity").is_none() {
            return Err((Field::Identity, "the identity is missing".into()));
        }
    }
    let personal = matches!(key.as_deref(), Some("wpa-psk" | "sae" | "none"));
    if personal && changed && profile.uuid.is_none() && !profile.secrets.contains_key(&Field::Password) {
        return Err((Field::Password, "the password is missing".into()));
    }
    Ok(())
}

fn apply_one(dict: &mut Dict, profile: &Profile, field: &Field) -> Result<(), Wrong> {
    let text_of = profile.get(field);
    let on = text_of == "yes";
    let secret = profile.secrets.get(field).map(|s| s.expose().to_string());
    if field.secret() && secret.is_none() {
        return Ok(());
    }
    let secret = secret.unwrap_or_default();
    let wrong = |why: &str| (field.clone(), why.to_string());
    let link = if profile.kind == Kind::Wired { WIRED } else { WIFI };
    let secured = dict.contains_key(SECURITY);
    let eap = dict.contains_key(EAP) || profile.kind == Kind::Wired;
    match field {
        Field::Name if text_of.is_empty() => return Err(wrong("a connection needs a name")),
        Field::Name => set(dict, "connection", "id", text_of.to_string()),
        Field::Interface => put_text(dict, "connection", "interface-name", text_of),
        Field::Autoconnect => set(dict, "connection", "autoconnect", on),
        Field::Priority => {
            let text = if text_of.is_empty() { "0" } else { text_of };
            put_number::<i32>(dict, "connection", "autoconnect-priority", field, text)?;
        }
        Field::Metered => put_number::<i32>(dict, "connection", "metered", field, text_of)?,
        Field::Ssid => {
            if text_of.is_empty() || text_of.len() > 32 {
                return Err(wrong("a network's name is 1 to 32 bytes"));
            }
            set(dict, WIFI, "ssid", text_of.as_bytes().to_vec());
        }
        Field::Hidden => set(dict, WIFI, "hidden", on),
        Field::Mac => {
            remove(dict, link, &["assigned-mac-address", "cloned-mac-address", "mac-address-randomization"]);
            if !text_of.is_empty() {
                if !matches!(text_of, "preserve" | "permanent" | "random" | "stable") && mac_bytes(text_of).is_none() {
                    return Err(wrong("a MAC address is six pairs like aa:bb:cc:dd:ee:ff"));
                }
                set(dict, link, "assigned-mac-address", text_of.to_string());
            }
        }
        Field::Bssid if text_of.is_empty() => remove(dict, WIFI, &["bssid"]),
        Field::Bssid => {
            let bytes =
                mac_bytes(text_of).ok_or_else(|| wrong("an access point is six pairs like aa:bb:cc:dd:ee:ff"))?;
            set(dict, WIFI, "bssid", bytes);
        }
        Field::Band => put_text(dict, WIFI, "band", text_of),
        Field::Mtu => {
            let setting = if profile.kind == Kind::WireGuard { "wireguard" } else { link };
            put_number::<u32>(dict, setting, "mtu", field, text_of)?;
        }
        Field::Powersave => put_number::<u32>(dict, WIFI, "powersave", field, text_of)?,
        Field::KeyMgmt => {
            if text_of.is_empty() {
                dict.remove(SECURITY);
                dict.remove(EAP);
                return Ok(());
            }
            let key = if text_of == "wep" { "none" } else { text_of };
            set(dict, SECURITY, "key-mgmt", key.to_string());
            if key.starts_with("wpa-eap") {
                // For the settings that follow to go into.
                dict.entry(EAP.to_string()).or_default();
            } else if key != "ieee8021x" {
                dict.remove(EAP);
            }
            if !matches!(key, "wpa-psk" | "sae") {
                remove(dict, SECURITY, &["psk", "psk-flags"]);
            }
            if key != "none" {
                remove(dict, SECURITY, &["wep-key0", "wep-key-flags", "wep-key-type"]);
            }
        }
        Field::Password => match text(dict, SECURITY, "key-mgmt").as_deref() {
            Some("none") => {
                set(dict, SECURITY, "wep-key0", secret);
                set(dict, SECURITY, "wep-key-flags", 0u32);
            }
            Some("wpa-psk" | "sae") => {
                let sae = text(dict, SECURITY, "key-mgmt").as_deref() == Some("sae");
                let raw = secret.len() == 64 && secret.bytes().all(|b| b.is_ascii_hexdigit());
                if !sae && !raw && !(8..=63).contains(&secret.len()) {
                    return Err(wrong("a WPA password is 8 to 63 characters"));
                }
                set(dict, SECURITY, "psk", secret);
                set(dict, SECURITY, "psk-flags", 0u32);
            }
            _ => {}
        },
        Field::Pmf if secured => put_number::<i32>(dict, SECURITY, "pmf", field, text_of)?,
        Field::EapMethod if eap => {
            set(dict, EAP, "eap", vec![text_of.to_string()]);
            if matches!(text_of, "peap" | "ttls" | "fast") {
                if text(dict, EAP, "phase2-auth").is_none() && text(dict, EAP, "phase2-autheap").is_none() {
                    set(dict, EAP, "phase2-auth", profile.get(&Field::Phase2).to_string());
                }
            } else {
                remove(dict, EAP, &["phase2-auth", "phase2-autheap"]);
            }
        }
        Field::Phase2 if eap && matches!(profile.get(&Field::EapMethod), "peap" | "ttls" | "fast") => {
            remove(dict, EAP, &["phase2-autheap"]);
            set(dict, EAP, "phase2-auth", text_of.to_string());
        }
        Field::Identity if eap => put_text(dict, EAP, "identity", text_of),
        Field::AnonymousIdentity if eap => put_text(dict, EAP, "anonymous-identity", text_of),
        Field::EapPassword if eap => {
            set(dict, EAP, "password", secret);
            set(dict, EAP, "password-flags", 0u32);
        }
        Field::CaCert | Field::ClientCert | Field::PrivateKey if eap => {
            let key = match field {
                Field::CaCert => "ca-cert",
                Field::ClientCert => "client-cert",
                _ => "private-key",
            };
            if text_of.is_empty() {
                remove(dict, EAP, &[key]);
            } else if text_of.starts_with('/') {
                set(dict, EAP, key, file_bytes(text_of));
            } else {
                return Err(wrong("give the file's full path"));
            }
        }
        Field::KeyPassword if eap => {
            set(dict, EAP, "private-key-password", secret);
            set(dict, EAP, "private-key-password-flags", 0u32);
        }
        Field::SystemCa if eap => set(dict, EAP, "system-ca-certs", on),
        Field::Domain if eap => put_text(dict, EAP, "domain-suffix-match", text_of),
        Field::VpnData(key) => {
            let mut data = string_map(dict, "vpn", "data");
            if text_of.is_empty() {
                data.remove(key);
            } else {
                data.insert(key.clone(), text_of.to_string());
            }
            set(dict, "vpn", "data", data);
        }
        Field::VpnPassword => {
            let mut secrets = string_map(dict, "vpn", "secrets");
            secrets.insert("password".into(), secret);
            set(dict, "vpn", "secrets", secrets);
            let mut data = string_map(dict, "vpn", "data");
            data.insert("password-flags".into(), "0".into());
            set(dict, "vpn", "data", data);
        }
        Field::WgPrivateKey => {
            set(dict, "wireguard", "private-key", secret);
            set(dict, "wireguard", "private-key-flags", 0u32);
        }
        Field::WgPort => put_number::<u32>(dict, "wireguard", "listen-port", field, text_of)?,
        Field::PeerKey | Field::PeerEndpoint | Field::PeerAllowed | Field::PeerKeepalive | Field::PeerPreshared => {
            let mut peers = maps(dict, "wireguard", "peers");
            if peers.is_empty() {
                peers.push(HashMap::new());
            }
            let peer = &mut peers[0];
            let mut put = |key: &str, value: Option<OwnedValue>| match value {
                Some(value) => {
                    peer.insert(key.to_string(), value);
                }
                None => {
                    peer.remove(key);
                }
            };
            let some = |text: &str| (!text.is_empty()).then(|| owned(text.to_string()));
            match field {
                Field::PeerKey => put("public-key", some(text_of)),
                Field::PeerEndpoint => put("endpoint", some(text_of)),
                Field::PeerAllowed => {
                    let all = list(text_of);
                    put("allowed-ips", (!all.is_empty()).then(|| owned(all)));
                }
                Field::PeerKeepalive => {
                    let n: Option<u32> = match text_of {
                        "" => None,
                        text => Some(text.parse().map_err(|_| wrong("seconds, as a number"))?),
                    };
                    put("persistent-keepalive", n.map(owned));
                }
                _ => {
                    put("preshared-key", some(&secret));
                    put("preshared-key-flags", Some(owned(0u32)));
                }
            }
            set_maps(dict, "wireguard", "peers", peers);
        }
        Field::Ip(ip, f) => apply_ip(dict, *ip, *f, field, text_of)?,
        // Only told, or of a setting the connection does not have.
        _ => {}
    }
    Ok(())
}

/// An array of dictionaries (`aa{sv}`).
fn set_maps(dict: &mut Dict, setting: &str, key: &str, maps: Vec<HashMap<String, OwnedValue>>) {
    let maps: Vec<HashMap<String, Value<'static>>> =
        maps.into_iter().map(|map| map.into_iter().map(|(k, v)| (k, Value::from(v))).collect()).collect();
    set(dict, setting, key, Value::new(maps));
}

fn apply_ip(dict: &mut Dict, ip: Ip, f: IpField, field: &Field, text_of: &str) -> Result<(), Wrong> {
    let setting = if ip == Ip::V4 { "ipv4" } else { "ipv6" };
    let wrong = |why: String| (field.clone(), why);
    let none = matches!(text(dict, setting, "method").as_deref(), Some("disabled" | "ignore"));
    match f {
        IpField::Method => {
            set(dict, setting, "method", text_of.to_string());
            // NetworkManager refuses addresses and servers on a protocol that is off.
            if matches!(text_of, "disabled" | "ignore" | "link-local") {
                remove(dict, setting, &["addresses", "address-data", "gateway", "dns", "dns-data", "dns-search"]);
                remove(dict, setting, &["routes", "route-data"]);
            }
        }
        // The other settings of a protocol that is off were removed with it.
        _ if none => {}
        IpField::Addresses => {
            let mut all = Vec::new();
            for one in list(text_of) {
                let (host, prefix) =
                    prefixed(ip, &one).ok_or_else(|| wrong(format!("{one}: give an address/prefix")))?;
                let map = [("address".to_string(), owned(host)), ("prefix".to_string(), owned(prefix))];
                all.push(HashMap::from(map));
            }
            remove(dict, setting, &["addresses"]);
            set_maps(dict, setting, "address-data", all);
        }
        IpField::Gateway => {
            if !text_of.is_empty() && address(ip, text_of).is_none() {
                return Err(wrong(format!("{text_of} is not a gateway's address")));
            }
            // The old form holds a gateway too.
            remove(dict, setting, &["addresses"]);
            put_text(dict, setting, "gateway", text_of);
        }
        IpField::Dns => {
            let all = list(text_of);
            if let Some(one) = all.iter().find(|one| address(ip, one).is_none()) {
                return Err(wrong(format!("{one} is not a server's address")));
            }
            remove(dict, setting, &["dns"]);
            set(dict, setting, "dns-data", all);
        }
        IpField::Search => set(dict, setting, "dns-search", list(text_of)),
        IpField::AutoDns => set(dict, setting, "ignore-auto-dns", text_of != "yes"),
        IpField::AutoRoutes => set(dict, setting, "ignore-auto-routes", text_of != "yes"),
        IpField::DefaultRoute => set(dict, setting, "never-default", text_of != "yes"),
        IpField::Routes => {
            let mut all = Vec::new();
            for one in list(text_of) {
                let bad = || wrong(format!("{one}: give network/prefix [gateway [metric]]"));
                let mut parts = one.split_whitespace();
                let (dest, prefix) = parts.next().and_then(|d| prefixed(ip, d)).ok_or_else(bad)?;
                let mut map = HashMap::from([("dest".to_string(), owned(dest)), ("prefix".to_string(), owned(prefix))]);
                if let Some(via) = parts.next() {
                    let via = address(ip, via).ok_or_else(bad)?;
                    if !via.is_unspecified() {
                        map.insert("next-hop".into(), owned(via.to_string()));
                    }
                }
                if let Some(metric) = parts.next() {
                    map.insert("metric".into(), owned(metric.parse::<u32>().map_err(|_| bad())?));
                }
                if parts.next().is_some() {
                    return Err(bad());
                }
                all.push(map);
            }
            remove(dict, setting, &["routes"]);
            set_maps(dict, setting, "route-data", all);
        }
        IpField::Metric => put_number::<i64>(dict, setting, "route-metric", field, text_of)?,
        IpField::Hostname => put_text(dict, setting, "dhcp-hostname", text_of),
        IpField::Privacy => put_number::<i32>(dict, setting, "ip6-privacy", field, text_of)?,
    }
    Ok(())
}

/// Puts the secrets `GetSecrets` gave for one setting back among its keys, so that saving keeps them.
pub fn merge_secrets(dict: &mut Dict, setting: &str, secrets: Dict) {
    let Some(mut found) = secrets.into_iter().find(|(name, _)| name == setting).map(|s| s.1) else { return };
    // Peers come as a list of their own, each with its public key and preshared key.
    if let Some(theirs) = found.remove("peers") {
        let theirs = Vec::<HashMap<String, OwnedValue>>::try_from(theirs).unwrap_or_default();
        let mut peers = maps(dict, setting, "peers");
        for peer in &mut peers {
            let key = entry(peer, "public-key");
            for found in theirs.iter().filter(|t| entry(t, "public-key") == key) {
                if let Some(Ok(preshared)) = found.get("preshared-key").map(|v| v.try_clone()) {
                    peer.insert("preshared-key".into(), preshared);
                }
            }
        }
        if !peers.is_empty() {
            set_maps(dict, setting, "peers", peers);
        }
    }
    dict.entry(setting.to_string()).or_default().extend(found);
}

#[cfg(test)]
mod tests {
    use deskkit::fields::Secret;

    use super::*;

    fn saved() -> Dict {
        let mut d = Dict::new();
        set(&mut d, "connection", "id", "home".to_string());
        set(&mut d, "connection", "uuid", "u1".to_string());
        set(&mut d, "connection", "type", WIFI.to_string());
        set(&mut d, "connection", "permissions", vec!["user:me:".to_string()]);
        set(&mut d, WIFI, "ssid", b"Home".to_vec());
        set(&mut d, WIFI, "mac-address", vec![1u8, 2, 3, 4, 5, 6]);
        set(&mut d, SECURITY, "key-mgmt", "wpa-psk".to_string());
        set(&mut d, "ipv4", "method", "auto".to_string());
        set(&mut d, "ipv6", "method", "auto".to_string());
        d
    }

    #[test]
    fn settings_are_read_without_secrets() {
        let mut d = saved();
        set(&mut d, "connection", "autoconnect", false);
        set(&mut d, "connection", "autoconnect-priority", 5i32);
        set(&mut d, "connection", "metered", -1i32);
        set(&mut d, "ipv4", "dns", vec![u32::from_ne_bytes([1, 1, 1, 1])]);
        set(&mut d, "ipv4", "ignore-auto-dns", true);
        let p = profile(&d);
        let get = |f: Field| p.get(&f).to_string();
        assert_eq!(p.kind, Kind::Wifi);
        assert_eq!(get(Field::Ssid), "Home");
        assert_eq!(
            (get(Field::Autoconnect), get(Field::Priority), get(Field::Metered)),
            ("no".into(), "5".into(), "0".into())
        );
        assert_eq!(get(Field::Ip(Ip::V4, IpField::Dns)), "1.1.1.1");
        assert_eq!(get(Field::Ip(Ip::V4, IpField::AutoDns)), "no");
        assert!(p.stored.contains(&Field::Password) && p.secrets.is_empty() && !p.dirty());
    }

    #[test]
    fn only_what_was_changed_is_written() {
        let mut d = saved();
        let before = profile(&d);
        let mut p = before.clone();
        p.set(Field::Priority, "7");
        p.set(Field::Ip(Ip::V4, IpField::Method), "manual");
        p.set(Field::Ip(Ip::V4, IpField::Addresses), "10.0.0.2/24");
        p.set(Field::Ip(Ip::V4, IpField::Gateway), "10.0.0.1");
        p.set(Field::Ip(Ip::V4, IpField::Dns), "1.1.1.1, 9.9.9.9");
        p.set(Field::Ip(Ip::V4, IpField::Routes), "10.1.0.0/16 10.0.0.1 5, 10.2.0.0/16");
        p.set(Field::Mac, "random");
        p.set_secret(Field::Password, Secret::new("hunter2222".into()));
        apply(&mut d, &p).unwrap();
        // Untouched keys, known or not, stay.
        assert_eq!(texts(&d, "connection", "permissions"), ["user:me:"]);
        assert_eq!(bytes(&d, WIFI, "mac-address"), Some(vec![1, 2, 3, 4, 5, 6]));
        assert_eq!(text(&d, SECURITY, "psk").as_deref(), Some("hunter2222"));
        let after = profile(&d);
        for field in p.changed.iter().filter(|f| !f.secret()) {
            assert_eq!(after.get(field), p.get(field), "{field:?}");
        }
        // Back to automatic, then off: what the protocol cannot have goes.
        let mut p = after;
        p.set(Field::Ip(Ip::V4, IpField::Method), "disabled");
        apply(&mut d, &p).unwrap();
        assert!(value(&d, "ipv4", "address-data").is_none() && text(&d, "ipv4", "gateway").is_none());
    }

    #[test]
    fn what_will_not_do_is_said_with_its_setting() {
        for (field, typed) in [
            (Field::Ip(Ip::V4, IpField::Addresses), "10.0.0.2"),
            (Field::Ip(Ip::V4, IpField::Gateway), "::1"),
            (Field::Ip(Ip::V4, IpField::Dns), "dns.example"),
            (Field::Ip(Ip::V6, IpField::Routes), "::/0 ::1 x"),
            (Field::Priority, "high"),
            (Field::Mac, "aa:bb"),
            (Field::Name, ""),
        ] {
            let mut d = saved();
            let mut p = profile(&d);
            p.values.insert(field.clone(), typed.into());
            p.changed.insert(field.clone());
            assert_eq!(apply(&mut d, &p).unwrap_err().0, field, "{typed}");
        }
        let mut d = saved();
        let mut p = profile(&d);
        p.set_secret(Field::Password, Secret::new("short".into()));
        let (field, why) = apply(&mut d, &p).unwrap_err();
        assert_eq!(field, Field::Password);
        assert!(!why.contains("short\u{0}"));
    }

    #[test]
    fn a_new_enterprise_connection_is_whole() {
        let mut p = Profile::new(Kind::Wifi);
        p.set(Field::Ssid, "eduroam");
        p.set(Field::KeyMgmt, "wpa-eap");
        let mut d = Dict::new();
        assert_eq!(apply(&mut d, &p).unwrap_err().0, Field::Identity);
        p.set(Field::Identity, "me@uni");
        p.set(Field::CaCert, "/etc/ca.pem");
        p.set_secret(Field::EapPassword, Secret::new("hunter22".into()));
        let mut d = Dict::new();
        apply(&mut d, &p).unwrap();
        assert_eq!(text(&d, "connection", "id").as_deref(), Some("eduroam"));
        assert_eq!(texts(&d, EAP, "eap"), ["peap"]);
        assert_eq!(text(&d, EAP, "phase2-auth").as_deref(), Some("mschapv2"));
        assert_eq!(bytes(&d, EAP, "ca-cert").unwrap(), b"file:///etc/ca.pem\0");
        assert_eq!(profile(&d).get(&Field::CaCert), "/etc/ca.pem");
    }

    #[test]
    fn secrets_are_merged_back_peer_by_peer() {
        let mut d = Dict::new();
        let peer = |key: &str| HashMap::from([("public-key".to_string(), owned(key.to_string()))]);
        set_maps(&mut d, "wireguard", "peers", vec![peer("a"), peer("b")]);
        let mut secrets = Dict::new();
        let mut b = peer("b");
        b.insert("preshared-key".into(), owned("psk-of-b".to_string()));
        set_maps(&mut secrets, "wireguard", "peers", vec![b]);
        set(&mut secrets, "wireguard", "private-key", "mine".to_string());
        merge_secrets(&mut d, "wireguard", secrets);
        let peers = maps(&d, "wireguard", "peers");
        assert_eq!((peers.len(), entry(&peers[0], "preshared-key")), (2, None));
        assert_eq!(entry(&peers[1], "preshared-key").as_deref(), Some("psk-of-b"));
        assert_eq!(text(&d, "wireguard", "private-key").as_deref(), Some("mine"));
    }
}
