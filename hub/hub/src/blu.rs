//! The hub's Bluetooth tool behind the screen: BlueZ over D-Bus. It lists the adapter's devices, scans for new ones,
//! pairs, connects, trusts and forgets them, and is the pairing agent (`org.bluez.Agent1`) for the pairings it starts.
//!
//! It all runs on threads of its own, which end once the [`Backend`] is dropped and what was asked has been done. A scan
//! is BlueZ's per client, so it also stops if the hub dies.
//!
//! The agent is never made the system's default: BlueZ asks it only about pairings begun on this connection, and it
//! refuses anything that is not from BlueZ or not about the device being paired.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::PathBuf,
    process::Command,
    sync::{
        Arc, Mutex, MutexGuard,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    time::{Duration, Instant},
};

use zbus::{
    MatchRule,
    blocking::{Connection, MessageIterator, Proxy, connection, fdo::DBusProxy},
    message::{Header, Type},
    proxy::MethodFlags,
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value},
};

pub use auto::keep_connected;
pub use deskkit::bluetooth::{Act, Adapter, Asked, Device, Event, Kind, Question, Reply};

mod auto;
#[cfg(test)]
mod tests;

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const AGENT_PATH: &str = "/desk/hub/agent";
/// How long a method may take: pairing waits for the user.
const BUS_TIMEOUT: Duration = Duration::from_secs(120);
/// How long changes are gathered before the devices are read again.
const SETTLE: Duration = Duration::from_millis(150);
/// The longest name taken from a device.
const NAME: usize = 64;

type Objects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>;

/// Where the machine is, so that a test can give one of its own.
pub struct Machine {
    /// The bus BlueZ is on: the system's when `None`.
    pub bus: Option<String>,
    /// The kernel's radio switches.
    pub rfkill: PathBuf,
    /// The program that lifts a soft block.
    pub unblock: String,
    /// How long the scan made on opening lasts, and one that is asked for.
    pub glance: Duration,
    pub scan: Duration,
    /// How long others can find this machine once that is asked for.
    pub visible: Duration,
    /// Where the devices to connect by themselves are kept.
    pub auto: Option<PathBuf>,
}

impl Default for Machine {
    fn default() -> Self {
        Self {
            bus: None,
            rfkill: "/sys/class/rfkill".into(),
            unblock: "rfkill".into(),
            glance: Duration::from_secs(30),
            scan: Duration::from_secs(60),
            visible: Duration::from_secs(180),
            auto: base::state_home().map(|s| s.join("hub/bluetooth-auto")),
        }
    }
}

enum Msg {
    Act(Act),
    /// Something of BlueZ's changed.
    Changed,
    /// Something that was asked has ended.
    Done(Result<(), String>),
    Stop,
}

/// The threads, from the outside. Dropping it stops the scan and ends them.
pub struct Backend {
    ask: Sender<Msg>,
    got: Receiver<Event>,
}

impl Backend {
    /// Starts them, and the first listing. `wake` is called after each event.
    pub fn new(machine: Machine, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (ask, asked) = mpsc::channel();
        let (events, got) = mpsc::channel();
        let shared = Arc::new(Shared { events, wake: Box::new(wake), agent: Mutex::default() });
        let back = ask.clone();
        std::thread::spawn(move || work(machine, shared, back, asked));
        Self { ask, got }
    }

    pub fn ask(&self, act: Act) {
        let _ = self.ask.send(Msg::Act(act));
    }

    /// The events that have not been taken, oldest first.
    pub fn take(&self) -> Vec<Event> {
        self.got.try_iter().collect()
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        let _ = self.ask.send(Msg::Stop);
    }
}

/// What the worker and the agent both reach.
struct Shared {
    events: Sender<Event>,
    wake: Box<dyn Fn() + Send + Sync>,
    agent: Mutex<AgentState>,
}

impl Shared {
    fn emit(&self, event: Event) {
        if self.events.send(event).is_ok() {
            (self.wake)();
        }
    }

    fn agent(&self) -> MutexGuard<'_, AgentState> {
        self.agent.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[derive(Default)]
struct AgentState {
    /// BlueZ's name on the bus: nobody else may ask.
    bluez: Option<String>,
    /// The device being paired, as (path, name): only it is asked about.
    pairing: Option<(String, String)>,
    /// The user called the pairing off.
    called_off: bool,
    /// The question that is open, and where its answer goes if it waits for one.
    question: Option<u32>,
    answer: Option<async_channel::Sender<Reply>>,
    last: u32,
    /// Others were let find this machine from here: what they ask is put to the user.
    visible: bool,
    /// The device the open question is about.
    asking: Option<String>,
    /// The devices' names, for one that asks unbidden.
    names: HashMap<String, String>,
    /// Those whose own pairing the user agreed to: trusted once paired.
    accepted: HashSet<String>,
}

impl AgentState {
    /// Refuses whoever is not BlueZ and whatever is not about the device being paired, or, with none being paired, is
    /// asked while this machine is not to be found or while another device's question is open. Returns its name.
    fn check(&self, header: &Header<'_>, device: &str) -> Result<String, Refused> {
        let sender = header.sender().map(|s| s.as_str());
        let from_bluez = sender.is_some() && sender == self.bluez.as_deref();
        let open = self.question.and(self.asking.as_deref());
        let name = match &self.pairing {
            Some((path, name)) => (path == device && !self.called_off).then(|| name.clone()),
            None => open.map_or(self.visible, |asking| asking == device).then(|| {
                let address = || auto::key(device).trim_start_matches("dev_").replace('_', ":");
                self.names.get(device).cloned().unwrap_or_else(|| clean(&address()))
            }),
        };
        name.filter(|_| from_bluez).ok_or_else(|| Refused::Rejected("not asked for".into()))
    }

    fn next(&mut self) -> u32 {
        self.last += 1;
        self.last
    }
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum Refused {
    #[zbus(error)]
    ZBus(zbus::Error),
    Rejected(String),
    Canceled(String),
}

/// The pairing agent BlueZ calls.
struct Agent {
    shared: Arc<Shared>,
}

impl Agent {
    /// Puts a question on the screen and waits for its answer.
    async fn ask(&self, header: &Header<'_>, device: &str, asked: Asked) -> Result<Reply, Refused> {
        let answered = {
            let mut state = self.shared.agent();
            let name = state.check(header, device)?;
            let id = state.next();
            let (send, answered) = async_channel::bounded(1);
            (state.question, state.answer) = (Some(id), Some(send));
            state.asking = Some(device.to_string());
            self.shared.emit(Event::Ask(Question { id, device: device.to_string(), name, asked: asked.clone() }));
            answered
        };
        match answered.recv().await {
            Ok(Reply::No) => Err(Refused::Rejected("refused".into())),
            Ok(reply) => {
                let mut state = self.shared.agent();
                // Agreeing to one service is not agreeing to all.
                if state.pairing.is_none() && !matches!(asked, Asked::Service(_)) {
                    state.accepted.insert(device.to_string());
                }
                Ok(reply)
            }
            Err(_) => Err(Refused::Canceled("canceled".into())),
        }
    }

    /// Shows a code to be typed on the device; asked again as it is typed.
    fn show(&self, header: &Header<'_>, device: &str, code: String, typed: Option<u16>) -> Result<(), Refused> {
        let mut state = self.shared.agent();
        let name = state.check(header, device)?;
        let id = match state.question {
            Some(id) => id,
            None => state.next(),
        };
        (state.question, state.answer) = (Some(id), None);
        state.asking = Some(device.to_string());
        // A code of a pairing that the device began: typing it there is the user's agreement.
        if state.pairing.is_none() {
            state.accepted.insert(device.to_string());
        }
        let asked = Asked::Show { code, typed };
        self.shared.emit(Event::Ask(Question { id, device: device.to_string(), name, asked }));
        Ok(())
    }

    async fn agree(&self, header: &Header<'_>, device: &str, asked: Asked) -> Result<(), Refused> {
        match self.ask(header, device, asked).await? {
            Reply::Yes => Ok(()),
            _ => Err(Refused::Rejected("refused".into())),
        }
    }
}

#[zbus::interface(name = "org.bluez.Agent1")]
impl Agent {
    async fn request_pin_code(
        &self,
        device: ObjectPath<'_>,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<String, Refused> {
        match self.ask(&header, device.as_str(), Asked::Pin).await? {
            Reply::Pin(pin) => Ok(pin),
            _ => Err(Refused::Rejected("no PIN".into())),
        }
    }

    async fn display_pin_code(
        &self,
        device: ObjectPath<'_>,
        pincode: String,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), Refused> {
        self.show(&header, device.as_str(), clean(&pincode), None)
    }

    async fn request_passkey(
        &self,
        device: ObjectPath<'_>,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<u32, Refused> {
        match self.ask(&header, device.as_str(), Asked::Passkey).await? {
            Reply::Passkey(passkey) => Ok(passkey),
            _ => Err(Refused::Rejected("no passkey".into())),
        }
    }

    async fn display_passkey(
        &self,
        device: ObjectPath<'_>,
        passkey: u32,
        entered: u16,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), Refused> {
        self.show(&header, device.as_str(), format!("{passkey:06}"), Some(entered))
    }

    async fn request_confirmation(
        &self,
        device: ObjectPath<'_>,
        passkey: u32,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), Refused> {
        self.agree(&header, device.as_str(), Asked::Confirm(passkey)).await
    }

    async fn request_authorization(
        &self,
        device: ObjectPath<'_>,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), Refused> {
        self.agree(&header, device.as_str(), Asked::Allow).await
    }

    async fn authorize_service(
        &self,
        device: ObjectPath<'_>,
        uuid: String,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), Refused> {
        self.agree(&header, device.as_str(), Asked::Service(clean(&uuid))).await
    }

    fn cancel(&self, #[zbus(header)] header: Header<'_>) {
        let mut state = self.shared.agent();
        if header.sender().map(|s| s.as_str()) != state.bluez.as_deref() {
            return;
        }
        state.answer = None;
        if let Some(id) = state.question.take() {
            self.shared.emit(Event::Unask(id));
        }
    }

    fn release(&self) {}
}

/// What was read of the machine.
#[derive(Clone, PartialEq, Eq, Default)]
struct Seen {
    adapter: Adapter,
    /// The adapter's path.
    path: String,
    devices: Vec<Device>,
    discoverable: bool,
}

struct Worker {
    machine: Machine,
    shared: Arc<Shared>,
    bus: Connection,
    back: Sender<Msg>,
    seen: Seen,
    /// The last listing sent.
    sent: Option<Event>,
    /// When the scan of ours ends; `None` while there is none.
    until: Option<Instant>,
    /// When this machine is no longer to be found; `None` while it is not.
    shown: Option<Instant>,
    /// Scan once the adapter is found to be on.
    glance: bool,
    /// Things asked that have not ended.
    working: usize,
}

fn work(machine: Machine, shared: Arc<Shared>, back: Sender<Msg>, asked: Receiver<Msg>) {
    let bus = match connect(&machine, &back) {
        Ok(bus) => bus,
        Err(err) => {
            eprintln!("hub: bluetooth: {err}");
            shared.emit(Event::Listed { adapter: Adapter::NoService, scanning: false, devices: Vec::new() });
            return;
        }
    };
    let (seen, sent) = (Seen::default(), None);
    let mut worker =
        Worker { machine, shared, bus, back, seen, sent, until: None, shown: None, glance: true, working: 0 };
    worker.publish();
    // When what changed is to be read.
    let mut due: Option<Instant> = None;
    loop {
        let next = due.into_iter().chain(worker.until).chain(worker.shown).min();
        let message = match next {
            Some(at) => asked.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => asked.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match message {
            Ok(Msg::Act(act)) => worker.act(act),
            Ok(Msg::Changed) => {
                due.get_or_insert_with(|| Instant::now() + SETTLE);
            }
            Ok(Msg::Done(result)) => worker.done(result),
            Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if worker.until.is_some_and(|at| at <= Instant::now()) {
            worker.stop_scan();
            worker.publish();
        }
        if worker.shown.is_some_and(|at| at <= Instant::now()) {
            worker.hide();
        }
        if due.is_some_and(|at| at <= Instant::now()) {
            due = None;
            worker.publish();
        }
    }
    worker.wind_down(&asked);
}

/// The connection, and a thread that reports what BlueZ changes on it.
fn connect(machine: &Machine, back: &Sender<Msg>) -> zbus::Result<Connection> {
    let builder = match &machine.bus {
        Some(address) => connection::Builder::address(address.as_str())?,
        None => connection::Builder::system()?,
    };
    let bus = builder.method_timeout(BUS_TIMEOUT).build()?;
    let signals = MessageIterator::from(&bus);
    let dbus = DBusProxy::new(&bus)?;
    dbus.add_match_rule(MatchRule::builder().msg_type(Type::Signal).sender(BLUEZ)?.build())?;
    let owner = MatchRule::builder().msg_type(Type::Signal).member("NameOwnerChanged")?.arg(0, BLUEZ)?.build();
    dbus.add_match_rule(owner)?;
    let back = back.clone();
    std::thread::spawn(move || {
        for message in signals {
            let Ok(message) = message else { break };
            if message.message_type() == Type::Signal && back.send(Msg::Changed).is_err() {
                break;
            }
        }
    });
    Ok(bus)
}

impl Worker {
    /// Reads the machine and sends it on if it differs from what was sent; starts the scan owed on opening.
    fn publish(&mut self) {
        match self.read() {
            Ok(seen) => self.seen = seen,
            Err(err) => {
                self.shared.emit(Event::Failed(err));
                return;
            }
        }
        // BlueZ ends it itself too, and so does another program.
        if self.shown.is_some() && (self.seen.adapter != Adapter::On || !self.seen.discoverable) {
            self.hide();
        }
        self.welcome();
        if self.seen.adapter != Adapter::On {
            self.until = None;
        } else if std::mem::take(&mut self.glance) {
            // A scan breaks up the sound of what is playing: not unasked.
            if !self.seen.devices.iter().any(|d| d.connected && d.kind.is_sound()) {
                self.start_scan(self.machine.glance);
            }
        }
        let listing = Event::Listed {
            adapter: self.seen.adapter,
            scanning: self.until.is_some(),
            devices: self.seen.devices.clone(),
        };
        if self.sent.as_ref() != Some(&listing) {
            self.sent = Some(listing.clone());
            self.shared.emit(listing);
        }
    }

    /// Keeps the agent's names, and trusts those that paired of themselves with the user's agreement.
    fn welcome(&mut self) {
        let paired: Vec<String> = {
            let mut state = self.shared.agent();
            state.names = self.seen.devices.iter().map(|d| (d.id.clone(), d.name.clone())).collect();
            let paired: Vec<String> = self
                .seen
                .devices
                .iter()
                .filter(|d| d.paired && state.accepted.remove(&d.id))
                .map(|d| d.id.clone())
                .collect();
            // A code that was shown to be typed has been.
            if state.answer.is_none()
                && state.asking.as_ref().is_some_and(|p| paired.contains(p))
                && let Some(id) = state.question.take()
            {
                self.shared.emit(Event::Unask(id));
            }
            paired
        };
        for path in paired {
            if let Err(err) = set(&self.bus, &path, DEVICE, "Trusted", true.into()) {
                self.shared.emit(Event::Failed(explain(err)));
            }
        }
    }

    /// Lets others find this machine for a while, with the agent the system's default, so that their pairing is asked
    /// about here.
    fn reveal(&mut self) {
        let adapter = self.seen.path.clone();
        let revealed = register(&self.bus, &self.shared).and_then(|()| {
            let agent = ObjectPath::try_from(AGENT_PATH)?;
            let manager = Some("org.bluez.AgentManager1");
            self.bus.call_method(Some(BLUEZ), "/org/bluez", manager, "RequestDefaultAgent", &(agent,))?;
            set(&self.bus, &adapter, ADAPTER, "Pairable", true.into())?;
            self.shared.agent().visible = true;
            set(&self.bus, &adapter, ADAPTER, "Discoverable", true.into())
        });
        match revealed {
            Ok(()) => {
                self.shown = Some(Instant::now() + self.machine.visible);
                self.shared.emit(Event::Visible(true));
            }
            Err(err) => {
                self.shown = Some(Instant::now());
                self.hide();
                self.shared.emit(Event::Failed(explain(err)));
            }
        }
    }

    /// Takes back [`Self::reveal`]. A question that is open stays open, and the agent with it.
    fn hide(&mut self) {
        if self.shown.take().is_none() {
            return;
        }
        // Fails if the adapter has gone or is off, and then it is not to be found.
        let _ = set(&self.bus, &self.seen.path, ADAPTER, "Discoverable", false.into());
        let idle = {
            let mut state = self.shared.agent();
            state.visible = false;
            state.pairing.is_none() && state.question.is_none()
        };
        if idle {
            // Not left the default: what other devices ask goes to whoever served before.
            let path = ObjectPath::from_static_str_unchecked(AGENT_PATH);
            let manager = Some("org.bluez.AgentManager1");
            let _ = self.bus.call_method(Some(BLUEZ), "/org/bluez", manager, "UnregisterAgent", &(path,));
        }
        self.shared.emit(Event::Visible(false));
    }

    fn read(&self) -> Result<Seen, String> {
        let block = blocked(&self.machine);
        let blocked_or = |other| block.map_or(other, |hard| Adapter::Blocked { hard });
        let proxy = Proxy::new(&self.bus, BLUEZ, "/", "org.freedesktop.DBus.ObjectManager").map_err(explain)?;
        let objects: Objects = match proxy.call_with_flags("GetManagedObjects", MethodFlags::NoAutoStart.into(), &()) {
            Ok(objects) => objects.unwrap_or_default(),
            Err(err) if absent(&err) => return Ok(Seen { adapter: Adapter::NoService, ..Seen::default() }),
            Err(err) => return Err(explain(err)),
        };
        let objects: BTreeMap<String, _> = objects.into_iter().map(|(p, i)| (p.to_string(), i)).collect();
        let Some((path, adapter)) = objects.iter().find_map(|(p, i)| Some((p, i.get(ADAPTER)?))) else {
            return Ok(Seen { adapter: blocked_or(Adapter::Missing), ..Seen::default() });
        };
        let powered = flag(adapter, "Powered");
        let adapter = blocked_or(if powered { Adapter::On } else { Adapter::Off });
        let under = format!("{path}/");
        let discoverable = flag(objects[path].get(ADAPTER).unwrap_or(&HashMap::new()), "Discoverable");
        let chosen = auto::chosen(self.machine.auto.as_deref());
        let devices = objects
            .iter()
            .filter(|(p, _)| p.starts_with(&under))
            .filter_map(|(p, interfaces)| {
                let battery = interfaces.get("org.bluez.Battery1").and_then(|b| number::<u8>(b, "Percentage"));
                let mut device = device(p, interfaces.get(DEVICE)?, battery)?;
                device.auto = chosen.contains(auto::key(p));
                Some(device)
            })
            .collect();
        Ok(Seen { adapter, path: path.to_string(), devices, discoverable })
    }

    fn start_scan(&mut self, lasting: Duration) {
        if self.until.is_none() {
            match call(&self.bus, &self.seen.path, ADAPTER, "StartDiscovery") {
                Ok(()) => {}
                Err(err) if named(&err, "InProgress") => {}
                Err(err) => return self.shared.emit(Event::Failed(explain(err))),
            }
        }
        self.until = Some(Instant::now() + lasting);
    }

    fn stop_scan(&mut self) {
        if self.until.take().is_some() {
            // It may have ended by itself, as when the adapter goes off.
            let _ = call(&self.bus, &self.seen.path, ADAPTER, "StopDiscovery");
        }
    }

    /// Runs what takes a while on a thread of its own, so that the agent is answered meanwhile.
    fn run(&mut self, job: impl FnOnce(&Connection) -> Result<(), String> + Send + 'static) {
        self.working += 1;
        let (bus, back) = (self.bus.clone(), self.back.clone());
        std::thread::spawn(move || {
            let _ = back.send(Msg::Done(job(&bus)));
        });
    }

    fn done(&mut self, result: Result<(), String>) {
        self.working -= 1;
        // The list first: what was busy shows its result at once.
        self.sent = None;
        self.publish();
        self.shared.emit(match result {
            Ok(()) => Event::Done,
            Err(error) => Event::Failed(error),
        });
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Scan(on) => {
                if on {
                    self.start_scan(self.machine.scan);
                } else {
                    self.stop_scan();
                }
                // What the tool shows of the scan is put right.
                self.sent = None;
                self.publish();
            }
            Act::Power(on) => {
                if !on {
                    self.stop_scan();
                    self.hide();
                }
                self.glance = on;
                self.power(on);
            }
            Act::Pair(path) => self.pair(path),
            Act::CancelPairing(path) => self.call_off(&path),
            Act::Visible(on) => {
                if !on {
                    self.hide();
                } else if self.shown.is_none() {
                    self.reveal();
                }
            }
            Act::Auto(path, on) => {
                if let Err(err) = auto::choose(self.machine.auto.as_deref(), &path, on) {
                    self.shared.emit(Event::Failed(err));
                }
                auto::hold(&path, false);
                self.sent = None;
                self.publish();
            }
            Act::Connect(path) => {
                auto::hold(&path, false);
                // A scan slows a connection down and may break it.
                self.stop_scan();
                self.publish();
                self.run(move |bus| call(bus, &path, DEVICE, "Connect").map_err(explain));
            }
            Act::Disconnect(path) => {
                auto::hold(&path, true);
                self.run(move |bus| call(bus, &path, DEVICE, "Disconnect").map_err(explain));
            }
            Act::Trust(path, trusted) => {
                if let Err(err) = set(&self.bus, &path, DEVICE, "Trusted", trusted.into()) {
                    self.shared.emit(Event::Failed(explain(err)));
                }
                self.publish();
            }
            Act::Forget(path) => {
                if let Err(err) = auto::choose(self.machine.auto.as_deref(), &path, false) {
                    eprintln!("hub: bluetooth: {err}");
                }
                let adapter = self.seen.path.clone();
                self.run(move |bus| {
                    let device = ObjectPath::try_from(path.as_str()).map_err(|e| e.to_string())?;
                    bus.call_method(Some(BLUEZ), adapter.as_str(), Some(ADAPTER), "RemoveDevice", &(device,))
                        .map(drop)
                        .map_err(explain)
                });
            }
            Act::Answer { id, reply } => {
                let mut state = self.shared.agent();
                if state.question == Some(id)
                    && let Some(answer) = state.answer.take()
                {
                    state.called_off |= reply == Reply::No && state.pairing.is_some();
                    state.question = None;
                    let _ = answer.try_send(reply);
                }
            }
        }
    }

    fn power(&mut self, on: bool) {
        let adapter = self.seen.path.clone();
        let unblock =
            (on && self.seen.adapter == Adapter::Blocked { hard: false }).then(|| self.machine.unblock.clone());
        self.run(move |bus| {
            if let Some(program) = &unblock {
                unblocked(program)?;
            }
            // BlueZ takes a moment to notice that the block is gone.
            let mut tries = if unblock.is_some() { 20 } else { 1 };
            loop {
                // A blocked USB adapter may only now appear.
                let path = if adapter.is_empty() { "/org/bluez/hci0" } else { &adapter };
                match set(bus, path, ADAPTER, "Powered", on.into()) {
                    Ok(()) => return Ok(()),
                    Err(err) if tries <= 1 => return Err(explain(err)),
                    Err(_) => tries -= 1,
                }
                std::thread::sleep(Duration::from_millis(150));
            }
        });
    }

    fn pair(&mut self, path: String) {
        self.stop_scan();
        self.publish();
        let name = self.seen.devices.iter().find(|d| d.id == path).map_or("device".into(), |d| d.name.clone());
        {
            let mut state = self.shared.agent();
            (state.pairing, state.called_off) = (Some((path.clone(), name)), false);
        }
        let shared = self.shared.clone();
        self.run(move |bus| {
            let result = pair(bus, &shared, &path);
            let mut state = shared.agent();
            (state.pairing, state.question, state.answer) = (None, None, None);
            result
        });
    }

    /// Calls off the pairing with the device at `path`, ours or one it began.
    fn call_off(&mut self, path: &str) {
        let theirs = {
            let mut state = self.shared.agent();
            let theirs = match &state.pairing {
                Some((pairing, _)) if pairing == path => false,
                None if state.question.is_some() && state.asking.as_deref() == Some(path) => true,
                _ => return,
            };
            state.called_off |= !theirs;
            (state.question, state.answer) = (None, None);
            state.accepted.remove(path);
            theirs
        };
        // Fails if the pairing has just ended. One that the device began is ended by dropping it.
        let method = if theirs { "Disconnect" } else { "CancelPairing" };
        let _ = call(&self.bus, path, DEVICE, method);
    }

    /// The tool is put away: the scan stops and a pairing, which may have something to ask, is called off; the rest of
    /// what was asked is still done. The connection is kept until then, as BlueZ drops a client's requests with it.
    fn wind_down(mut self, asked: &Receiver<Msg>) {
        self.stop_scan();
        // What a device asked of itself and was not answered is refused.
        {
            let mut state = self.shared.agent();
            if state.pairing.is_none() {
                (state.question, state.answer) = (None, None);
            }
        }
        self.hide();
        let pairing = self.shared.agent().pairing.as_ref().map(|p| p.0.clone());
        if let Some(path) = pairing {
            self.call_off(&path);
        }
        while self.working > 0 {
            match asked.recv_timeout(BUS_TIMEOUT) {
                Ok(Msg::Done(result)) => {
                    self.working -= 1;
                    if let Err(err) = result {
                        eprintln!("hub: bluetooth: {err}");
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        // Closing also unregisters the agent.
        let _ = self.bus.close();
    }
}

/// Registers the agent, pairs, then trusts the device and connects it.
fn pair(bus: &Connection, shared: &Arc<Shared>, path: &str) -> Result<(), String> {
    register(bus, shared).map_err(|e| format!("No pairing agent: {}", explain(e)))?;
    let paired = call(bus, path, DEVICE, "Pair");
    // Called off: nothing more is done, and it is no failure.
    if shared.agent().called_off {
        return Ok(());
    }
    match paired {
        Ok(()) => {}
        Err(err) if named(&err, "AlreadyExists") => {}
        Err(err) => return Err(explain(err)),
    }
    set(bus, path, DEVICE, "Trusted", true.into()).map_err(explain)?;
    call(bus, path, DEVICE, "Connect").map_err(|e| format!("Paired, but not connected: {}", explain(e)))
}

fn register(bus: &Connection, shared: &Arc<Shared>) -> zbus::Result<()> {
    let owner = DBusProxy::new(bus)?.get_name_owner(BLUEZ.try_into()?)?;
    shared.agent().bluez = Some(owner.as_str().to_string());
    bus.object_server().at(AGENT_PATH, Agent { shared: shared.clone() })?;
    let path = ObjectPath::try_from(AGENT_PATH)?;
    let body = (path, "KeyboardDisplay");
    match bus.call_method(Some(BLUEZ), "/org/bluez", Some("org.bluez.AgentManager1"), "RegisterAgent", &body) {
        Ok(_) => Ok(()),
        Err(err) if named(&err, "AlreadyExists") => Ok(()),
        Err(err) => Err(err),
    }
}

fn call(bus: &Connection, path: &str, interface: &str, method: &str) -> zbus::Result<()> {
    bus.call_method(Some(BLUEZ), path, Some(interface), method, &()).map(drop)
}

fn set(bus: &Connection, path: &str, interface: &str, property: &str, value: Value<'_>) -> zbus::Result<()> {
    let body = (interface, property, value);
    bus.call_method(Some(BLUEZ), path, Some("org.freedesktop.DBus.Properties"), "Set", &body).map(drop)
}

/// Whether the error is the one of this name, whoever's it is.
fn named(err: &zbus::Error, name: &str) -> bool {
    matches!(err, zbus::Error::MethodError(full, ..) if full.as_str().rsplit('.').next() == Some(name))
}

/// Whether the error says that nothing answers for BlueZ.
fn absent(err: &zbus::Error) -> bool {
    let fdo = matches!(err, zbus::Error::FDO(e)
        if matches!(**e, zbus::fdo::Error::ServiceUnknown(_) | zbus::fdo::Error::NameHasNoOwner(_)));
    fdo || named(err, "ServiceUnknown") || named(err, "NameHasNoOwner")
}

/// One line for what went wrong.
fn explain(err: zbus::Error) -> String {
    let (name, said) = match &err {
        zbus::Error::MethodError(name, said, _) => (name.as_str(), said.as_deref().unwrap_or_default()),
        zbus::Error::InputOutput(io) if io.kind() == std::io::ErrorKind::TimedOut => return "No answer".into(),
        _ => return clean(&err.to_string()),
    };
    let text = match name.rsplit('.').next().unwrap_or(name) {
        "AuthenticationFailed" => "Pairing failed: wrong code, or the device refused",
        "AuthenticationRejected" => "The device refused to pair",
        "AuthenticationCanceled" => "Pairing was canceled",
        "AuthenticationTimeout" => "Pairing took too long",
        "ConnectionAttemptFailed" => "Could not reach the device: is it on and ready to pair?",
        "InProgress" => "Already being done",
        "NotReady" => "Bluetooth is not ready",
        "NotPermitted" | "NotAuthorized" | "AccessDenied" => "Not permitted",
        "UnknownObject" | "DoesNotExist" => "The device is gone: scan again",
        "NotAvailable" | "Failed" if said.contains("profile-unavailable") => {
            "Nothing serves this device: is the audio server's Bluetooth support running?"
        }
        "Failed" if said.contains("page-timeout") => "The device does not answer: is it on and near?",
        "Failed" if said.contains("Blocked") => "Blocked (rfkill)",
        _ if said.is_empty() => return clean(name),
        _ => return clean(said),
    };
    text.into()
}

/// Text a device or a service chose, made safe for one line: no control or direction characters, not endless.
fn clean(text: &str) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    text.chars().filter(|&c| !hidden(c)).take(NAME).collect::<String>().trim().to_string()
}

fn text(properties: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    properties.get(key)?.downcast_ref::<&str>().ok().map(str::to_string)
}

fn flag(properties: &HashMap<String, OwnedValue>, key: &str) -> bool {
    properties.get(key).is_some_and(|v| v.downcast_ref::<bool>().is_ok_and(|b| b))
}

fn number<T>(properties: &HashMap<String, OwnedValue>, key: &str) -> Option<T>
where
    T: for<'a> TryFrom<&'a Value<'a>>,
    for<'a> <T as TryFrom<&'a Value<'a>>>::Error: Into<zbus::zvariant::Error>,
{
    properties.get(key)?.downcast_ref::<T>().ok()
}

/// A device as listed; `None` for a stranger with no name, of which a scan finds many and none can be told apart.
fn device(path: &str, properties: &HashMap<String, OwnedValue>, battery: Option<u8>) -> Option<Device> {
    let address = text(properties, "Address").unwrap_or_default();
    let alias = text(properties, "Alias").map(|a| clean(&a)).unwrap_or_default();
    // Without a name, BlueZ's alias is the address with dashes.
    let named = text(properties, "Name").is_some() || alias != address.replace(':', "-");
    let (paired, trusted, connected) =
        (flag(properties, "Paired"), flag(properties, "Trusted"), flag(properties, "Connected"));
    if !(paired || trusted || connected) && (!named || alias.is_empty()) {
        return None;
    }
    Some(Device {
        id: path.to_string(),
        name: if alias.is_empty() { clean(&address) } else { alias },
        kind: Kind::from_icon(&text(properties, "Icon").unwrap_or_default()),
        paired,
        trusted,
        connected,
        auto: false,
        battery: battery.map(|b| b.min(100)),
        rssi: number::<i16>(properties, "RSSI"),
    })
}

/// Whether the Bluetooth radios are blocked, and if so whether by a switch that software cannot undo.
fn blocked(machine: &Machine) -> Option<bool> {
    let switches = fs::read_dir(&machine.rfkill).into_iter().flatten().flatten();
    let read = |dir: &std::path::Path, file: &str| fs::read_to_string(dir.join(file)).unwrap_or_default();
    let found: Vec<(bool, bool)> = switches
        .map(|s| s.path())
        .filter(|s| read(s, "type").trim() == "bluetooth")
        .map(|s| (read(&s, "soft").trim() == "1", read(&s, "hard").trim() == "1"))
        .collect();
    let all = !found.is_empty() && found.iter().all(|&(soft, hard)| soft || hard);
    all.then(|| found.iter().all(|&(_, hard)| hard))
}

/// Lifts the soft block.
fn unblocked(program: &str) -> Result<(), String> {
    match Command::new(program).args(["unblock", "bluetooth"]).output() {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => Err(format!("rfkill: {}", clean(&String::from_utf8_lossy(&out.stderr)))),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Err("rfkill is not installed".into()),
        Err(err) => Err(format!("rfkill: {err}")),
    }
}
