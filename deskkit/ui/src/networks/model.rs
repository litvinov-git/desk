//! What the networks' list is told and what it asks: plain data between it and whoever talks to the machine.

use std::collections::{BTreeMap, BTreeSet};

use crate::fields::Secret;

/// A network in reach, all its access points as one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    pub ssid: String,
    /// 0 to 100.
    pub signal: u8,
    /// A password (or more) is needed to join it.
    pub secured: bool,
    /// There is a saved connection for it.
    pub saved: bool,
    /// The machine is on it.
    pub active: bool,
}

/// What a connection or a device is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Wifi,
    Wired,
    Vpn,
    WireGuard,
    /// Bridges, mobile and whatever else.
    Other,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Wifi => "Wi-Fi",
            Self::Wired => "Ethernet",
            Self::Vpn => "VPN",
            Self::WireGuard => "WireGuard",
            Self::Other => "Other",
        }
    }
}

/// A saved connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub uuid: String,
    pub name: String,
    pub kind: Kind,
    pub active: bool,
    pub autoconnect: bool,
}

/// A network device of the machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// The interface's name.
    pub name: String,
    pub kind: Kind,
    /// In a word or two.
    pub state: String,
    /// The saved connection in use on it, by name and uuid.
    pub connection: Option<(String, String)>,
    pub connected: bool,
    /// Its first address, with the prefix.
    pub address: Option<String>,
}

/// Whether the internet is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Connectivity {
    #[default]
    Unknown,
    Offline,
    /// A page asks to sign in first.
    Portal,
    Limited,
    Online,
}

/// Everything besides the networks in reach.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overview {
    /// The Wi-Fi radio is switched on.
    pub wifi: bool,
    /// A hardware switch keeps it off.
    pub blocked: bool,
    pub networking: bool,
    pub connectivity: Connectivity,
    pub saved: Vec<Saved>,
    pub devices: Vec<Device>,
}

impl Default for Overview {
    /// All on, nothing saved: until the machine tells otherwise.
    fn default() -> Self {
        Self {
            wifi: true,
            blocked: false,
            networking: true,
            connectivity: Connectivity::Unknown,
            saved: Vec::new(),
            devices: Vec::new(),
        }
    }
}

/// One of the two IP protocols.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ip {
    V4,
    V6,
}

/// A setting of one of the two.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum IpField {
    /// `auto`, `manual`, `disabled`, `shared`, `link-local`; for IPv6 also `dhcp` and `ignore`.
    Method,
    /// `address/prefix`, several with commas.
    Addresses,
    Gateway,
    Dns,
    Search,
    /// The servers the network announces are used.
    AutoDns,
    /// The routes the network announces are used.
    AutoRoutes,
    /// `address/prefix [gateway [metric]]`, several with commas.
    Routes,
    Metric,
    /// Traffic for everywhere may go this way.
    DefaultRoute,
    /// The name told to the DHCP server.
    Hostname,
    /// IPv6 temporary addresses: `-1` the default, `0` off, `1` preferring the public one, `2` the temporary one.
    Privacy,
}

/// A setting of a connection. Its value is text: `yes` or `no` for a switch, the number for a number, the stable word of
/// a choice.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Field {
    Name,
    Interface,
    Autoconnect,
    Priority,
    /// `0` guessed, `1` yes, `2` no.
    Metered,
    Ssid,
    Hidden,
    /// Empty for the default, `preserve`, `permanent`, `random`, `stable`, or an address.
    Mac,
    Bssid,
    /// Empty for both, `a` 5 GHz, `bg` 2.4 GHz.
    Band,
    Mtu,
    /// `0` the default, `2` off, `3` on.
    Powersave,
    /// Empty for an open network, `owe`, `wep`, `wpa-psk`, `sae`, `wpa-eap`, `wpa-eap-suite-b-192`.
    KeyMgmt,
    Password,
    /// Protected management frames: `0` default, `1` off, `2` optional, `3` required.
    Pmf,
    EapMethod,
    Identity,
    AnonymousIdentity,
    EapPassword,
    Phase2,
    CaCert,
    SystemCa,
    Domain,
    ClientCert,
    PrivateKey,
    KeyPassword,
    /// The VPN's plugin; only told.
    VpnService,
    /// One entry of the VPN plugin's own settings, by its key.
    VpnData(String),
    VpnPassword,
    WgPrivateKey,
    WgPort,
    /// The first peer's; others are kept as they are.
    PeerKey,
    PeerEndpoint,
    /// Several with commas.
    PeerAllowed,
    PeerPreshared,
    PeerKeepalive,
    Ip(Ip, IpField),
}

impl Field {
    /// Whether the value is a password or a key: held apart, and never read back from the machine.
    pub fn secret(&self) -> bool {
        matches!(
            self,
            Self::Password
                | Self::EapPassword
                | Self::KeyPassword
                | Self::VpnPassword
                | Self::WgPrivateKey
                | Self::PeerPreshared
        )
    }

    /// The value of a setting a connection does not have.
    pub fn default_value(&self) -> &'static str {
        match self {
            Self::Autoconnect => "yes",
            Self::Priority | Self::Metered | Self::Powersave | Self::Pmf => "0",
            Self::Hidden | Self::SystemCa => "no",
            Self::EapMethod => "peap",
            Self::Phase2 => "mschapv2",
            Self::Ip(_, IpField::Method) => "auto",
            Self::Ip(_, IpField::AutoDns | IpField::AutoRoutes | IpField::DefaultRoute) => "yes",
            Self::Ip(_, IpField::Privacy) => "-1",
            _ => "",
        }
    }
}

/// A saved connection, or one about to be made, as its settings are edited.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    /// Absent for one that is not saved yet.
    pub uuid: Option<String>,
    pub kind: Kind,
    /// Only what differs from [`Field::default_value`].
    pub values: BTreeMap<Field, String>,
    /// The secrets typed, to be saved.
    pub secrets: BTreeMap<Field, Secret>,
    /// The secrets the saved connection has.
    pub stored: BTreeSet<Field>,
    /// What was changed: only that is written, everything else stays as it is on the machine.
    pub changed: BTreeSet<Field>,
    /// How it is doing, as (name, value), only to be read.
    pub details: Vec<(String, String)>,
}

impl Profile {
    pub fn new(kind: Kind) -> Self {
        Self { kind, ..Self::default() }
    }

    pub fn get(&self, field: &Field) -> &str {
        self.values.get(field).map_or_else(|| field.default_value(), String::as_str)
    }

    /// Takes a value read from the machine.
    pub fn load(&mut self, field: Field, value: impl Into<String>) {
        self.values.insert(field, value.into());
    }

    /// Changes a value.
    pub fn set(&mut self, field: Field, value: impl Into<String>) {
        let value = value.into();
        if self.get(&field) != value {
            self.changed.insert(field.clone());
            self.values.insert(field, value);
        }
    }

    /// Takes a typed secret; an empty one leaves what is stored.
    pub fn set_secret(&mut self, field: Field, secret: Secret) {
        if secret.is_empty() {
            self.secrets.remove(&field);
            self.changed.remove(&field);
        } else {
            self.secrets.insert(field.clone(), secret);
            self.changed.insert(field);
        }
    }

    /// Something waits to be saved.
    pub fn dirty(&self) -> bool {
        !self.changed.is_empty()
    }

    /// What the connection is called.
    pub fn title(&self) -> &str {
        match self.get(&Field::Name) {
            "" => self.get(&Field::Ssid),
            name => name,
        }
    }
}

/// What the machine reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The networks, the one in use first and then the strongest. While `scanning`, a newer list follows.
    Listed { networks: Vec<Network>, scanning: bool },
    /// The saved connections, the devices and the switches.
    Overview(Overview),
    /// What was asked of this succeeded; a newer list follows.
    Done(String),
    /// Joining needs a password: `Act::Connect` again with one. `rejected` when one was tried and did not do.
    Password { ssid: String, rejected: bool },
    /// Joining this network failed: it can be tried again, waited for longer or forgotten.
    Refused { ssid: String, error: String },
    /// The settings asked for, or those a network needs before it can be joined.
    Edit(Box<Profile>),
    /// The settings were saved.
    Saved,
    /// The settings were not saved: this one will not do.
    Invalid { field: Field, error: String },
    /// What was asked failed: one line to show.
    Failed(String),
}

/// Whose settings are wanted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A saved connection, by uuid.
    Saved(String),
    /// A network in reach: its saved connection, or a new one for it.
    Network(String),
}

/// What is to be done.
#[derive(Clone, PartialEq, Eq)]
pub enum Act {
    Rescan,
    Connect {
        ssid: String,
        password: Option<String>,
    },
    /// Connect, waiting as long as it takes.
    Wait(String),
    Disconnect(String),
    Forget(String),
    /// Give up what is being connected.
    Cancel,
    /// Brings a saved connection up, down, or deletes it; by uuid.
    Up(String),
    Down(String),
    Delete(String),
    Edit(Target),
    /// Saves the settings, and then connects if asked to.
    Save {
        profile: Box<Profile>,
        connect: bool,
    },
    /// The Wi-Fi radio.
    Radio(bool),
    Networking(bool),
    /// Connects a device or disconnects it, by the interface's name.
    Device {
        name: String,
        up: bool,
    },
    /// Takes a VPN's or WireGuard's settings from a file.
    Import(String),
}

impl std::fmt::Debug for Act {
    /// Never a password.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rescan => write!(f, "Rescan"),
            Self::Connect { ssid, password } => write!(f, "Connect({ssid:?}, password: {})", password.is_some()),
            Self::Wait(ssid) => write!(f, "Wait({ssid:?})"),
            Self::Disconnect(ssid) => write!(f, "Disconnect({ssid:?})"),
            Self::Forget(ssid) => write!(f, "Forget({ssid:?})"),
            Self::Cancel => write!(f, "Cancel"),
            Self::Up(uuid) => write!(f, "Up({uuid:?})"),
            Self::Down(uuid) => write!(f, "Down({uuid:?})"),
            Self::Delete(uuid) => write!(f, "Delete({uuid:?})"),
            Self::Edit(target) => write!(f, "Edit({target:?})"),
            // A profile prints no secret.
            Self::Save { profile, connect } => write!(f, "Save({profile:?}, connect: {connect})"),
            Self::Radio(on) => write!(f, "Radio({on})"),
            Self::Networking(on) => write!(f, "Networking({on})"),
            Self::Device { name, up } => write!(f, "Device({name:?}, up: {up})"),
            Self::Import(path) => write!(f, "Import({path:?})"),
        }
    }
}
