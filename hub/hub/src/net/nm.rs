//! The calls to NetworkManager over D-Bus, and what it has, read at one go.

use std::{
    collections::HashMap,
    fmt,
    pin::Pin,
    task::{Context, Poll, Waker},
    time::Duration,
};

use zbus::{
    MatchRule, MessageStream,
    blocking::{Connection, connection},
    export::ordered_stream::{OrderedStream, PollResult},
    message,
    zvariant::{DynamicType, ObjectPath, OwnedObjectPath, OwnedValue, Type, Value},
};

use super::settings::{self, Dict};

pub const SERVICE: &str = "org.freedesktop.NetworkManager";
pub const ROOT: &str = "/org/freedesktop/NetworkManager";
pub const SETTINGS: &str = "/org/freedesktop/NetworkManager/Settings";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const CONNECTION: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const AP: &str = "org.freedesktop.NetworkManager.AccessPoint";

/// How long NetworkManager may take to answer.
const TIMEOUT: Duration = Duration::from_secs(25);

/// No object, as D-Bus says it.
pub const NONE: &str = "/";

pub mod device_type {
    pub const ETHERNET: u32 = 1;
    pub const WIFI: u32 = 2;
    pub const WIFI_P2P: u32 = 30;
    pub const LOOPBACK: u32 = 32;
    pub const WIREGUARD: u32 = 29;
}

pub mod device_state {
    pub const UNMANAGED: u32 = 10;
    pub const UNAVAILABLE: u32 = 20;
    pub const DISCONNECTED: u32 = 30;
    pub const NEED_AUTH: u32 = 60;
    pub const ACTIVATED: u32 = 100;
    pub const DEACTIVATING: u32 = 110;
    pub const FAILED: u32 = 120;
}

pub mod active_state {
    pub const ACTIVATED: u32 = 2;
    pub const DEACTIVATED: u32 = 4;
}

/// The access points' security flags.
pub mod security {
    pub const PRIVACY: u32 = 0x1;
    pub const PSK: u32 = 0x100;
    pub const EAP: u32 = 0x200;
    pub const SAE: u32 = 0x400;
    pub const OWE: u32 = 0x800;
    pub const OWE_TM: u32 = 0x1000;
    pub const EAP_192: u32 = 0x2000;
}

#[derive(Debug)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<zbus::Error> for Error {
    fn from(error: zbus::Error) -> Self {
        Self(match error {
            zbus::Error::MethodError(name, message, _) => {
                let name = name.as_str();
                if name.ends_with(".ServiceUnknown") || name.ends_with(".NameHasNoOwner") {
                    "NetworkManager is not running".into()
                } else if name.ends_with(".PermissionDenied") || name.ends_with(".NotAuthorized") {
                    "not permitted".into()
                } else {
                    message.unwrap_or_else(|| name.to_string())
                }
            }
            error => error.to_string(),
        })
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// The properties of one object's interface.
pub struct Props(HashMap<String, OwnedValue>);

impl Props {
    fn get<T: TryFrom<OwnedValue>>(&self, name: &str) -> Option<T> {
        T::try_from(self.0.get(name)?.try_clone().ok()?).ok()
    }

    pub fn number(&self, name: &str) -> u32 {
        self.get(name).unwrap_or_default()
    }

    pub fn number_i64(&self, name: &str) -> Option<i64> {
        self.get(name)
    }

    pub fn flag(&self, name: &str) -> bool {
        self.get(name).unwrap_or_default()
    }

    pub fn text(&self, name: &str) -> String {
        self.0.get(name).and_then(|v| v.downcast_ref::<&str>().ok()).unwrap_or_default().to_string()
    }

    /// An object, if there is one.
    pub fn path(&self, name: &str) -> Option<OwnedObjectPath> {
        self.get::<OwnedObjectPath>(name).filter(|p| p.as_str() != NONE)
    }

    pub fn paths(&self, name: &str) -> Vec<OwnedObjectPath> {
        self.get(name).unwrap_or_default()
    }

    pub fn bytes(&self, name: &str) -> Vec<u8> {
        self.get(name).unwrap_or_default()
    }

    pub fn byte(&self, name: &str) -> u8 {
        self.get(name).unwrap_or_default()
    }

    pub fn maps(&self, name: &str) -> Vec<HashMap<String, OwnedValue>> {
        self.get(name).unwrap_or_default()
    }

    /// Why a device is in its state: the second of `(state, reason)`.
    pub fn state_reason(&self) -> u32 {
        self.get::<OwnedValue>("StateReason")
            .and_then(|v| <(u32, u32)>::try_from(v).ok())
            .map_or(0, |(_, reason)| reason)
    }
}

/// A saved connection.
pub struct Stored {
    pub path: OwnedObjectPath,
    pub settings: Dict,
}

impl Stored {
    pub fn uuid(&self) -> String {
        settings::text(&self.settings, "connection", "uuid").unwrap_or_default()
    }

    pub fn id(&self) -> String {
        settings::text(&self.settings, "connection", "id").unwrap_or_default()
    }

    pub fn kind(&self) -> String {
        settings::text(&self.settings, "connection", "type").unwrap_or_default()
    }

    /// The Wi-Fi network it is for.
    pub fn ssid(&self) -> Option<Vec<u8>> {
        settings::bytes(&self.settings, settings::WIFI, "ssid")
    }

    pub fn last_used(&self) -> u64 {
        self.settings
            .get("connection")
            .and_then(|c| c.get("timestamp"))
            .and_then(|v| v.downcast_ref::<u64>().ok())
            .unwrap_or(0)
    }
}

/// The devices' changes of state from when this was made. The reason of one that passes quickly, as a refused password
/// does where no one can be asked for another, is gone from the property by the time it is read.
pub struct Changes(MessageStream);

impl Changes {
    /// What has come since the last time, as (device, why).
    pub fn take(&mut self) -> Vec<(String, u32)> {
        let mut context = Context::from_waker(Waker::noop());
        let mut changes = Vec::new();
        while let Poll::Ready(PollResult::Item { data, .. }) =
            Pin::new(&mut self.0).poll_next_before(&mut context, None)
        {
            let Ok(signal) = data else { break };
            let device = signal.header().path().map(ToString::to_string);
            let body = signal.body().deserialize::<(u32, u32, u32)>();
            if let (Some(device), Ok((_, _, why))) = (device, body) {
                changes.push((device, why));
            }
        }
        changes
    }
}

pub struct Nm {
    bus: Connection,
}

impl Nm {
    pub fn new(bus: Connection) -> Self {
        Self { bus }
    }

    pub fn system() -> Result<Self> {
        let bus = connection::Builder::system().and_then(|b| b.method_timeout(TIMEOUT).build());
        bus.map(Self::new).map_err(|err| Error(format!("cannot reach the system bus: {err}")))
    }

    /// Listens from now on. It is to be read while it lives: unread signals hold the connection up.
    pub fn changes(&self) -> Result<Changes> {
        let rule = MatchRule::builder()
            .msg_type(message::Type::Signal)
            .interface(DEVICE)
            .and_then(|r| r.member("StateChanged"))?
            .build();
        Ok(Changes(zbus::block_on(MessageStream::for_match_rule(rule, self.bus.inner(), Some(64)))?))
    }

    fn call<B, R>(&self, path: &str, interface: &str, method: &str, body: &B) -> Result<R>
    where
        B: zbus::export::serde::Serialize + DynamicType,
        R: for<'d> zbus::export::serde::Deserialize<'d> + Type,
    {
        let reply = self.bus.call_method(Some(SERVICE), path, Some(interface), method, body)?;
        Ok(reply.body().deserialize()?)
    }

    fn tell<B: zbus::export::serde::Serialize + DynamicType>(
        &self,
        path: &str,
        interface: &str,
        method: &str,
        body: &B,
    ) -> Result<()> {
        self.bus.call_method(Some(SERVICE), path, Some(interface), method, body)?;
        Ok(())
    }

    fn props(&self, path: &str, interface: &str) -> Result<Props> {
        self.call(path, "org.freedesktop.DBus.Properties", "GetAll", &(interface,)).map(Props)
    }

    pub fn manager(&self) -> Result<Props> {
        self.props(ROOT, SERVICE)
    }

    pub fn device(&self, path: &str) -> Result<Props> {
        self.props(path, DEVICE)
    }

    pub fn wireless(&self, path: &str) -> Result<Props> {
        self.props(path, WIRELESS)
    }

    pub fn active(&self, path: &str) -> Result<Props> {
        self.props(path, ACTIVE)
    }

    pub fn access_point(&self, path: &str) -> Result<Props> {
        self.props(path, AP)
    }

    pub fn ip(&self, path: &str, version: u8) -> Result<Props> {
        self.props(path, &format!("org.freedesktop.NetworkManager.IP{version}Config"))
    }

    pub fn devices(&self) -> Result<Vec<OwnedObjectPath>> {
        self.call(ROOT, SERVICE, "GetDevices", &())
    }

    pub fn access_points(&self, device: &str) -> Result<Vec<OwnedObjectPath>> {
        self.call(device, WIRELESS, "GetAllAccessPoints", &())
    }

    pub fn request_scan(&self, device: &str) -> Result<()> {
        self.tell(device, WIRELESS, "RequestScan", &(HashMap::<&str, Value>::new(),))
    }

    pub fn disconnect_device(&self, device: &str) -> Result<()> {
        self.tell(device, DEVICE, "Disconnect", &())
    }

    pub fn connections(&self) -> Result<Vec<Stored>> {
        let paths: Vec<OwnedObjectPath> =
            self.call(SETTINGS, &format!("{SERVICE}.Settings"), "ListConnections", &())?;
        // One may go away while they are read.
        let read = |path: OwnedObjectPath| {
            let settings = self.settings(&path).ok()?;
            Some(Stored { path, settings })
        };
        Ok(paths.into_iter().filter_map(read).collect())
    }

    pub fn settings(&self, path: &str) -> Result<Dict> {
        self.call(path, CONNECTION, "GetSettings", &())
    }

    /// The secrets of one setting; none where there are none to give.
    pub fn secrets(&self, path: &str, setting: &str) -> Result<Dict> {
        match self.bus.call_method(Some(SERVICE), path, Some(CONNECTION), "GetSecrets", &(setting,)) {
            Ok(reply) => Ok(reply.body().deserialize()?),
            Err(zbus::Error::MethodError(name, ..))
                if name.ends_with(".NoSecrets") || name.ends_with(".SettingNotFound") =>
            {
                Ok(Dict::new())
            }
            Err(error) => Err(error.into()),
        }
    }

    pub fn update(&self, path: &str, settings: &Dict) -> Result<()> {
        self.tell(path, CONNECTION, "Update", &(settings,))
    }

    pub fn delete(&self, path: &str) -> Result<()> {
        self.tell(path, CONNECTION, "Delete", &())
    }

    pub fn add(&self, settings: &Dict) -> Result<OwnedObjectPath> {
        self.call(SETTINGS, &format!("{SERVICE}.Settings"), "AddConnection", &(settings,))
    }

    /// Returns the active connection.
    pub fn activate(&self, connection: &str, device: &str, object: &str) -> Result<OwnedObjectPath> {
        let (connection, device, object) = (path(connection)?, path(device)?, path(object)?);
        self.call(ROOT, SERVICE, "ActivateConnection", &(connection, device, object))
    }

    /// Returns the new connection and the active one.
    pub fn add_and_activate(
        &self,
        settings: &Dict,
        device: &str,
        object: &str,
    ) -> Result<(OwnedObjectPath, OwnedObjectPath)> {
        let body = (settings, path(device)?, path(object)?);
        self.call(ROOT, SERVICE, "AddAndActivateConnection", &body)
    }

    pub fn deactivate(&self, active: &str) -> Result<()> {
        self.tell(ROOT, SERVICE, "DeactivateConnection", &(path(active)?,))
    }

    pub fn enable(&self, on: bool) -> Result<()> {
        self.tell(ROOT, SERVICE, "Enable", &(on,))
    }

    pub fn set_wireless(&self, on: bool) -> Result<()> {
        let body = (SERVICE, "WirelessEnabled", Value::from(on));
        self.tell(ROOT, "org.freedesktop.DBus.Properties", "Set", &body)
    }
}

fn path(text: &str) -> Result<ObjectPath<'_>> {
    ObjectPath::try_from(text).map_err(|err| Error(err.to_string()))
}
