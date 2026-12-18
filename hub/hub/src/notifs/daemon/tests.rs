//! The source against a stand-in daemon that speaks the control protocol over a socket (the types are the daemon's).
//! The real daemon is tried in `real.rs`.

use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::{UnixListener, UnixStream},
    sync::atomic::{AtomicI64, AtomicUsize},
    time::{Duration, Instant},
};

use notif_core::{
    CloseReason, Urgency,
    wire::{Event as Wire, Reply, Request},
};

use super::*;

pub(super) static COUNT: AtomicUsize = AtomicUsize::new(0);

/// A time of day in UTC that a test sets.
#[derive(Clone)]
pub(super) struct Clock(pub Arc<AtomicI64>);

impl Zone for Clock {
    fn now(&self) -> i64 {
        self.0.load(Ordering::Relaxed)
    }

    fn day(&self, unix: i64) -> i64 {
        unix.div_euclid(86_400)
    }

    fn format(&self, _: &std::ffi::CStr, unix: i64) -> String {
        let m = unix.rem_euclid(86_400) / 60;
        format!("{:02}:{:02}", m / 60, m % 60)
    }
}

pub(super) fn info(id: u32, summary: &str, time: u64) -> Info {
    Info {
        id,
        app_name: "app".into(),
        app_icon: String::new(),
        summary: summary.into(),
        body: "a <b>body</b>".into(),
        urgency: Urgency::Normal,
        category: None,
        desktop_entry: None,
        actions: Vec::new(),
        time,
        read: false,
        value: None,
        group: None,
        has_image: false,
        image_path: None,
        transient: false,
        resident: false,
        visible: true,
        reason: None,
    }
}

/// What the stand-in daemon has and has been asked.
#[derive(Default)]
struct Inner {
    snapshot: Option<Snapshot>,
    history: Vec<Info>,
    subscribers: Vec<UnixStream>,
    asked: Vec<Command>,
    connections: usize,
}

pub(super) struct Fake {
    pub path: PathBuf,
    inner: Arc<Mutex<Inner>>,
    listener: Option<UnixListener>,
}

impl Fake {
    /// A directory of its own, and no daemon in it yet.
    pub fn new() -> Fake {
        let n = COUNT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("hub-notifs-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let inner = Arc::new(Mutex::new(Inner {
            snapshot: Some(Snapshot { active: vec![], history: vec![], modes: vec![] }),
            ..Default::default()
        }));
        Fake { path: dir.join("desk-notify-test.sock"), inner, listener: None }
    }

    pub fn with(self, active: Vec<Info>, history: Vec<Info>) -> Self {
        {
            let mut inner = self.inner.lock().unwrap();
            inner.history = history.clone();
            inner.snapshot = Some(Snapshot { active, history, modes: vec!["default".into()] });
        }
        self
    }

    /// The daemon starts: the socket appears.
    pub fn start(&mut self) {
        let listener = UnixListener::bind(&self.path).unwrap();
        let accepting = listener.try_clone().unwrap();
        let inner = self.inner.clone();
        std::thread::spawn(move || {
            for stream in accepting.incoming() {
                let Ok(stream) = stream else { break };
                inner.lock().unwrap().connections += 1;
                let inner = inner.clone();
                std::thread::spawn(move || serve(stream, &inner));
            }
        });
        self.listener = Some(listener);
    }

    /// The daemon dies: its connections end and its socket is left behind or removed.
    pub fn stop(&mut self, remove: bool) {
        self.listener = None;
        // The accepting thread keeps its own handle of the listener: connecting to it once ends the loop is not needed,
        // for the file is removed and a new bind makes a new listener.
        for s in self.inner.lock().unwrap().subscribers.drain(..) {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
        if remove {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    pub fn send(&self, event: &Wire) {
        let mut line = serde_json::to_vec(event).unwrap();
        line.push(b'\n');
        for s in &mut self.inner.lock().unwrap().subscribers {
            let _ = s.write_all(&line);
        }
    }

    pub fn set_history(&self, history: Vec<Info>) {
        self.inner.lock().unwrap().history = history;
    }

    pub fn asked(&self) -> Vec<Command> {
        self.inner.lock().unwrap().asked.clone()
    }

    pub fn connections(&self) -> usize {
        self.inner.lock().unwrap().connections
    }

    pub fn subscribers(&self) -> usize {
        let mut inner = self.inner.lock().unwrap();
        // A connection the client has closed reads as the end of a file.
        inner.subscribers.retain(|s| {
            let _ = s.set_nonblocking(true);
            let mut byte = [0u8; 1];
            match std::io::Read::read(&mut &*s, &mut byte) {
                Ok(n) => n > 0,
                Err(e) => e.kind() == std::io::ErrorKind::WouldBlock,
            }
        });
        inner.subscribers.len()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.stop(true);
        let _ = std::fs::remove_dir_all(self.path.parent().unwrap());
    }
}

fn serve(stream: UnixStream, inner: &Mutex<Inner>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut out = stream;
    let mut line = String::new();
    loop {
        line.clear();
        let Ok(n) = reader.read_line(&mut line) else { return };
        if n == 0 {
            return;
        }
        let Ok(request) = serde_json::from_str::<Request>(&line) else { return };
        let id = request.id;
        let reply = {
            let mut inner = inner.lock().unwrap();
            if request.command == Command::Subscribe {
                let snapshot = inner.snapshot.clone().unwrap();
                let reply = Reply::ok(id, &snapshot);
                let mut text = serde_json::to_vec(&reply).unwrap();
                text.push(b'\n');
                out.write_all(&text).unwrap();
                inner.subscribers.push(out);
                return;
            }
            inner.asked.push(request.command.clone());
            match &request.command {
                Command::History => Reply::ok(id, &inner.history),
                Command::Image { notification } if *notification != 99 => Reply::ok(
                    id,
                    &ImageData { width: 256, height: 128, rgba: wire::base64(&[200, 10, 10, 255].repeat(256 * 128)) },
                ),
                Command::Image { .. } => Reply::err(id, wire::ErrorCode::NotFound, "no image"),
                // A notification without a default action.
                Command::Invoke { notification: Some(7), action: None } => {
                    Reply::err(id, wire::ErrorCode::BadArguments, "no default")
                }
                Command::Mode { .. } => Reply::ok(id, &vec!["default"]),
                _ => Reply::ok(id, &serde_json::Value::Null),
            }
        };
        let mut text = serde_json::to_vec(&reply).unwrap();
        text.push(b'\n');
        if out.write_all(&text).is_err() {
            return;
        }
    }
}

/// Polls until `done` takes the event it wants: only a test waits like this.
#[track_caller]
pub(super) fn until(daemon: &mut Daemon, mut done: impl FnMut(&Event) -> bool) -> Event {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(event) = daemon.poll()
            && done(&event)
        {
            return event;
        }
        assert!(Instant::now() < end, "timed out waiting for an event");
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn until_asked(fake: &Fake, mut done: impl FnMut(&[Command]) -> bool) -> Vec<Command> {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let asked = fake.asked();
        if done(&asked) {
            return asked;
        }
        assert!(Instant::now() < end, "timed out waiting for a request: {asked:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn live(path: &Path, now: &Arc<AtomicI64>) -> Daemon {
    let mut daemon = Daemon::at(Some(path.into()), Box::new(Clock(now.clone())));
    daemon.go_live(&Context::default());
    daemon.wanted(true);
    daemon
}

fn items(event: Event) -> (Vec<Notification>, bool) {
    match event {
        Event::Listed { items, dnd } => (items, dnd),
        Event::Off(why) => panic!("off: {why}"),
    }
}

fn listed(daemon: &mut Daemon) -> Vec<Notification> {
    items(until(daemon, |e| matches!(e, Event::Listed { .. }))).0
}

const NOON: i64 = 20_000 * 86_400 + 12 * 3600;

fn clock() -> Arc<AtomicI64> {
    Arc::new(AtomicI64::new(NOON))
}

#[test]
fn the_snapshot_is_listed_newest_first_with_what_a_card_shows() {
    let now = NOON as u64;
    let mut a = info(1, "older", now - 3 * 60);
    a.read = true;
    let mut b = info(2, "newer", now - 5);
    b.urgency = Urgency::Critical;
    b.value = Some(40);
    b.actions = vec![
        notif_core::Action { key: "default".into(), label: "Open".into() },
        notif_core::Action { key: "reply".into(), label: "Reply".into() },
    ];
    let mut kept = info(3, "yesterday's", now - 20 * 3600);
    kept.reason = Some(CloseReason::Expired);
    kept.actions = b.actions.clone();
    kept.visible = false;
    let mut fake = Fake::new().with(vec![a, b], vec![kept]);
    fake.start();
    let clock = clock();
    let mut daemon = live(&fake.path, &clock);
    // Before the socket answers, there is no service; then the list.
    let (items, dnd) = items(until(&mut daemon, |e| matches!(e, Event::Listed { .. })));
    assert!(!dnd);
    assert_eq!(items.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), ["newer", "older", "yesterday's"]);
    let [newer, older, past] = &items[..] else { panic!() };
    assert_eq!((newer.time.as_str(), newer.group.as_str(), newer.unread), ("now", "Today", true));
    assert_eq!(newer.urgency, card::Urgency::Critical);
    assert_eq!(newer.progress, Some(0.4));
    assert_eq!(newer.body, "a body");
    assert_eq!(newer.actions, [card::Action { id: "reply".into(), name: "Reply".into() }]);
    assert_eq!((older.time.as_str(), older.unread), ("3 m", false));
    // 16:00 yesterday: its clock and its day, and a closed one offers no actions.
    assert_eq!((past.time.as_str(), past.group.as_str()), ("16:00", "Yesterday"));
    assert!(past.actions.is_empty());
}

#[test]
fn events_change_the_list_and_nothing_else_does() {
    let now = NOON as u64;
    let mut fake = Fake::new().with(vec![info(1, "one", now)], vec![]);
    fake.start();
    let mut daemon = live(&fake.path, &clock());
    assert_eq!(listed(&mut daemon).len(), 1);
    assert!(daemon.poll().is_none(), "nothing changed, nothing is said");

    fake.send(&Wire::Added { notification: info(2, "two", now + 1) });
    let items = listed(&mut daemon);
    assert_eq!(items.iter().map(|n| n.id).collect::<Vec<_>>(), [2, 1]);

    fake.send(&Wire::Read { ids: vec![1], all: false });
    let items = listed(&mut daemon);
    assert_eq!((items[0].unread, items[1].unread), (true, false));

    // The same id with new content replaces it in place.
    fake.send(&Wire::Replaced { notification: info(2, "two again", now + 1) });
    assert_eq!(listed(&mut daemon)[0].title, "two again");

    // Closed: it stays in the list (the history), read, and has no actions.
    let mut kept = info(2, "two again", now + 1);
    kept.read = true;
    fake.set_history(vec![kept]);
    fake.send(&Wire::Closed { id: 2, reason: CloseReason::Dismissed });
    let items = listed(&mut daemon);
    assert_eq!(items.len(), 2);
    assert!(!items[0].unread);
    fake.send(&Wire::Forgotten { id: 2 });
    assert_eq!(listed(&mut daemon).iter().map(|n| n.id).collect::<Vec<_>>(), [1]);

    fake.send(&Wire::Mode { modes: vec!["default".into(), "do-not-disturb".into()] });
    let (_, dnd) = items_of(until(&mut daemon, |e| matches!(e, Event::Listed { dnd: true, .. })));
    assert!(dnd);
    fake.send(&Wire::HistoryCleared);
    // The ones that are not about the list do not wake it.
    fake.send(&Wire::Shown { ids: vec![1], waiting: 0 });
    fake.send(&Wire::Reloaded);
    fake.send(&Wire::Invoked { id: 1, action: "x".into() });
    std::thread::sleep(Duration::from_millis(100));
    assert!(matches!(daemon.poll(), Some(Event::Listed { .. })));
    assert!(daemon.poll().is_none());
}

fn items_of(event: Event) -> (Vec<Notification>, bool) {
    items(event)
}

#[test]
fn what_the_user_does_is_sent_and_shown_done_at_once() {
    let now = NOON as u64;
    let mut fake =
        Fake::new().with(vec![info(1, "one", now), info(7, "no default", now - 1)], vec![info(3, "old", now - 100)]);
    fake.start();
    let mut daemon = live(&fake.path, &clock());
    assert_eq!(listed(&mut daemon).len(), 3);

    daemon.ask(Act::Dnd(true));
    daemon.ask(Act::Read(1));
    daemon.ask(Act::Open(1));
    // It had no default action: it is read instead.
    daemon.ask(Act::Open(7));
    daemon.ask(Act::Invoke { id: 1, action: "reply".into() });
    daemon.ask(Act::Dismiss(3));
    daemon.ask(Act::Clear);
    let asked = until_asked(&fake, |a| a.len() >= 9);
    assert_eq!(
        asked,
        [
            Command::Mode { op: ModeOp::Add("do-not-disturb".into()) },
            Command::MarkRead { notification: Some(1) },
            Command::Invoke { notification: Some(1), action: None },
            Command::Invoke { notification: Some(7), action: None },
            Command::MarkRead { notification: Some(7) },
            Command::Invoke { notification: Some(1), action: Some("reply".into()) },
            Command::Forget { notification: 3 },
            Command::Dismiss { target: Target::All },
            Command::ClearHistory,
        ]
    );
    daemon.ask(Act::Dnd(false));
    until_asked(&fake, |a| a.last() == Some(&Command::Mode { op: ModeOp::Remove("do-not-disturb".into()) }));
}

#[test]
fn a_dismissed_one_does_not_come_back_before_the_daemon_has_said_so() {
    let now = NOON as u64;
    let mut fake = Fake::new().with(vec![info(1, "one", now), info(2, "two", now - 1)], vec![]);
    fake.start();
    let mut daemon = live(&fake.path, &clock());
    assert_eq!(listed(&mut daemon).len(), 2);
    daemon.ask(Act::Dismiss(1));
    // The daemon's `closed` for it arrives (the history is then asked for, and says it was not kept).
    fake.send(&Wire::Closed { id: 1, reason: CloseReason::Dismissed });
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end && !fake.asked().contains(&Command::History) {
        std::thread::sleep(Duration::from_millis(5));
    }
    // The stand-in's history is empty: the optimistic entry goes.
    let items = listed_until(&mut daemon, |items| items.len() == 1);
    assert_eq!(items[0].id, 2);
}

fn listed_until(daemon: &mut Daemon, mut ok: impl FnMut(&[Notification]) -> bool) -> Vec<Notification> {
    items(until(daemon, |e| matches!(e, Event::Listed { items, .. } if ok(items)))).0
}

#[test]
fn pictures_are_asked_for_lazily_few_and_small() {
    let now = NOON as u64;
    // Thirty with a picture, and one the daemon says it has none for.
    let mut active: Vec<Info> = (1..=30)
        .map(|id| {
            let mut i = info(id, "pic", now - u64::from(id));
            i.has_image = true;
            i
        })
        .collect();
    active[0].has_image = true;
    let mut missing = info(99, "gone", now + 5);
    missing.has_image = true;
    active.push(missing);
    let mut fake = Fake::new().with(active, vec![]);
    fake.start();
    let mut daemon = live(&fake.path, &clock());
    let items = listed(&mut daemon);
    assert_eq!(items.len(), 31);
    // The list is there at once, the pictures come after, in a list of their own.
    let items = listed_until(&mut daemon, |items| items.iter().filter(|n| n.image.is_some()).count() >= 23);
    let with: Vec<_> = items.iter().filter(|n| n.image.is_some()).collect();
    assert_eq!(with.len(), 23, "the first 24 are asked, one of them has none");
    let side = with[0].image.as_ref().unwrap().pixels.resolution();
    assert_eq!(side, [128, 64]);
    let asked = fake.asked();
    let pictures = asked.iter().filter(|c| matches!(c, Command::Image { .. })).count();
    assert_eq!(pictures, 24);
    assert!(!items.iter().any(|n| n.id > 24 && n.id != 99 && n.image.is_some()));

    // Dismissed, its picture goes with it.
    daemon.ask(Act::Dismiss(1));
    fake.send(&Wire::Forgotten { id: 1 });
    let items = listed_until(&mut daemon, |items| items.len() == 30);
    assert!(items.iter().all(|n| n.id != 1));
}

#[test]
fn the_picture_is_the_means_of_its_blocks_and_keeps_its_alpha() {
    let rgba: Vec<u8> = (0..4).flat_map(|i| [i * 10, 0, 0, 255]).chain([0, 0, 0, 0].repeat(12)).collect();
    // 4 x 4: the first row has red 0,10,20,30; the rest is transparent. At 128 it is not shrunk.
    let data = ImageData { width: 4, height: 4, rgba: wire::base64(&rgba) };
    let small = picture(&data).unwrap();
    assert_eq!(small.resolution(), [4, 4]);
    // 256 x 2: shrunk by 2 to 128 x 1; blocks of 0 and 100 average 50.
    let mut wide = vec![0u8; 256 * 2 * 4];
    for x in 0..256 {
        wide[x * 4] = if x % 2 == 0 { 0 } else { 100 };
        wide[x * 4 + 3] = 255;
        wide[(256 + x) * 4] = wide[x * 4];
        wide[(256 + x) * 4 + 3] = 255;
    }
    let data = ImageData { width: 256, height: 2, rgba: wire::base64(&wide) };
    let shrunk = picture(&data).unwrap();
    assert_eq!(shrunk.resolution(), [128, 1]);
    assert_eq!(shrunk.pixels()[0].r(), 50);
    assert!(picture(&ImageData { width: 2, height: 2, rgba: wire::base64(&[0; 8]) }).is_none());
    assert!(picture(&ImageData { width: 300, height: 1, rgba: String::new() }).is_none());
}

#[test]
fn it_says_no_service_until_the_daemon_appears_and_follows_it_dying_and_coming_back() {
    let now = NOON as u64;
    let mut fake = Fake::new().with(vec![info(1, "one", now)], vec![]);
    let mut daemon = live(&fake.path, &clock());
    assert!(matches!(until(&mut daemon, |_| true), Event::Off(_)));
    assert!(daemon.poll().is_none());
    std::thread::sleep(Duration::from_millis(300));
    assert!(daemon.poll().is_none(), "waiting makes no events");

    fake.start();
    assert_eq!(listed(&mut daemon).len(), 1);

    // It dies and leaves its socket file behind, as a killed daemon does.
    fake.stop(false);
    assert!(matches!(until(&mut daemon, |e| matches!(e, Event::Off(_))), Event::Off(_)));
    // And comes back: the stale file is replaced.
    std::fs::remove_file(&fake.path).unwrap();
    fake.with_new(vec![info(5, "after", now)]);
    fake.start();
    assert_eq!(listed(&mut daemon)[0].id, 5);
}

impl Fake {
    fn with_new(&mut self, active: Vec<Info>) {
        self.inner.lock().unwrap().snapshot = Some(Snapshot { active, history: vec![], modes: vec![] });
    }
}

#[test]
fn it_connects_only_while_the_column_is_wanted() {
    let mut fake = Fake::new().with(vec![info(1, "one", NOON as u64)], vec![]);
    fake.start();
    let mut daemon = Daemon::at(Some(fake.path.clone()), Box::new(Clock(clock())));
    // Not live (a test, the gallery): nothing connects.
    daemon.wanted(true);
    assert!(matches!(until(&mut daemon, |_| true), Event::Off(_)));
    daemon.go_live(&Context::default());
    assert_eq!(listed(&mut daemon).len(), 1);
    assert_eq!(fake.connections(), 1);

    daemon.wanted(false);
    let end = Instant::now() + Duration::from_secs(5);
    while fake.subscribers() > 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(fake.subscribers(), 0, "the subscription is closed");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(fake.connections(), 1, "and nothing reconnects");

    daemon.wanted(true);
    assert_eq!(listed(&mut daemon).len(), 1);
    assert_eq!(fake.connections(), 2);
}

#[test]
fn the_times_are_written_again_when_the_minute_changes_and_not_before() {
    let clock = clock();
    let mut fake = Fake::new().with(vec![info(1, "one", NOON as u64 - 30)], vec![]);
    fake.start();
    let mut daemon = live(&fake.path, &clock);
    assert_eq!(listed(&mut daemon)[0].time, "now");
    // Seconds later in the same minute: no list. The next minute: a list, with the age moved on.
    clock.store(NOON + 20, Ordering::Relaxed);
    assert!(daemon.poll().is_none());
    clock.store(NOON + 60, Ordering::Relaxed);
    assert_eq!(listed(&mut daemon)[0].time, "1 m");
    assert!(daemon.poll().is_none());
}

#[test]
fn a_hub_without_a_runtime_directory_says_no_service_and_starts_nothing() {
    let mut daemon = Daemon::at(None, Box::new(Clock(clock())));
    daemon.go_live(&Context::default());
    daemon.wanted(true);
    assert!(matches!(daemon.poll(), Some(Event::Off(_))));
    assert!(daemon.poll().is_none());
    daemon.ask(Act::Clear);
}

#[test]
fn an_image_path_is_a_file_read_small_and_an_icon_name_is_no_picture() {
    let dir = std::env::temp_dir().join(format!("hub-notifs-pic-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("cover.png");
    image::RgbaImage::from_pixel(300, 200, image::Rgba([10, 200, 30, 255])).save(&file).unwrap();
    let now = NOON as u64;
    let mut with_file = info(1, "file", now);
    with_file.image_path = Some(format!("file://{}", file.display()));
    let mut with_path = info(2, "path", now - 1);
    with_path.image_path = Some(file.display().to_string());
    let mut with_icon = info(3, "icon", now - 2);
    with_icon.image_path = Some("dialog-information".into());
    let mut missing = info(4, "missing", now - 3);
    missing.image_path = Some("/nonexistent/cover.png".into());
    let mut fake = Fake::new().with(vec![with_file, with_path, with_icon, missing], vec![]);
    fake.start();
    let mut daemon = live(&fake.path, &clock());
    let items = listed_until(&mut daemon, |items| items.iter().filter(|n| n.image.is_some()).count() == 2);
    let size = |id: u64| items.iter().find(|n| n.id == id).unwrap().image.as_ref().map(|i| i.pixels.resolution());
    // 300 x 200 is shrunk by 3 to 100 x 66.
    assert_eq!((size(1), size(2)), (Some([100, 66]), Some([100, 66])));
    assert_eq!((size(3), size(4)), (None, None));
    // The daemon was not asked for any of them.
    assert!(!fake.asked().iter().any(|c| matches!(c, Command::Image { .. })));
    let _ = std::fs::remove_dir_all(dir);
}
