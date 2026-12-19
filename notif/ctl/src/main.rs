//! `notifctl`: the command line client of `desk-notify`, in the manner of `makoctl`.

use std::{
    env,
    path::{Path, PathBuf},
    process::{Command as Process, ExitCode, Stdio},
    time::{Duration, Instant},
};

use notif_core::{
    client::{Client, ClientError},
    wire::{Command, Event, Info, Level, LevelKind, ModeOp, Target, Ui, socket_path},
};

mod level;

const USAGE: &str = "\
usage: notifctl COMMAND [ARGS]

  dismiss [-n ID | -a | -g [-n ID]]  close the top notification, one, all, or a whole group (default: the top one)
  invoke [-n ID] [ACTION]            run an action (default: the `default` one) of the top notification or of ID
  restore [-n ID]                    bring the newest of the history (or ID) back
  list                               what is active: id, shown or hidden (waiting or out of sight), urgency, app, summary
  history                            what was closed: id, read, reason, app, summary
  read [-n ID]                       mark all (or one) as read
  clear                              empty the history
  mode                               list the modes that are on
  mode -s MODE... | -a MODE | -r MODE | -t MODE   set, add, remove or toggle modes (do-not-disturb is one)
  ui level volume|input|brightness PERCENT [muted]
                                     show a card of the system's UI for a moment: a level as a slider (not a
                                     notification: nothing is queued or kept)
  reload                             read ~/.config/desk/notif.toml again
  watch                              print the events as JSON lines until the daemon goes

  level volume|input|brightness up|down|mute [STEP]
                                     change a level with the system's tool (wpctl or pactl, brightnessctl: by 2% for
                                     sound, 5% for the brightness unless STEP says), then show it as `ui level` does and
                                     tell the subscribers; starts the daemon if it is not running

exit status: 0 done, 1 the daemon refused or an error, 2 wrong usage, 3 no daemon is running";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(message)) => {
            eprintln!("notifctl: {message}\n\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Failure::Tool(message)) => {
            eprintln!("notifctl: {message}");
            ExitCode::FAILURE
        }
        Err(Failure::Daemon(ClientError::Io(e)))
            if e.kind() == std::io::ErrorKind::NotFound || e.kind() == std::io::ErrorKind::ConnectionRefused =>
        {
            eprintln!("notifctl: desk-notify is not running ({e})");
            ExitCode::from(3)
        }
        Err(Failure::Daemon(e)) => {
            eprintln!("notifctl: {e}");
            ExitCode::FAILURE
        }
    }
}

enum Failure {
    Usage(String),
    /// The system's tool failed.
    Tool(String),
    Daemon(ClientError),
}

impl From<ClientError> for Failure {
    fn from(e: ClientError) -> Self {
        Failure::Daemon(e)
    }
}

/// Asks the session bus to start the notification service (the daemon's service file names it), then waits for the
/// daemon's socket to take connections, a couple of seconds at most. Says whether it did.
fn start_service(path: &Path) -> bool {
    let started = Process::new("dbus-send")
        .args([
            "--session",
            "--dest=org.freedesktop.DBus",
            "--type=method_call",
            "--reply-timeout=5000",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus.StartServiceByName",
            "string:org.freedesktop.Notifications",
            "uint32:0",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if !started.is_ok_and(|s| s.success()) {
        return false;
    }
    let until = Instant::now() + Duration::from_secs(2);
    while Instant::now() < until {
        if Client::connect(path).is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}

fn usage<T>(message: impl Into<String>) -> Result<T, Failure> {
    Err(Failure::Usage(message.into()))
}

fn socket() -> Result<PathBuf, Failure> {
    let Some(dir) = env::var_os("XDG_RUNTIME_DIR") else { return usage("XDG_RUNTIME_DIR is not set") };
    Ok(socket_path(dir.as_ref(), &env::var_os("WAYLAND_DISPLAY").unwrap_or_default()))
}

/// `-n ID` out of the arguments, if present; the rest stay.
fn take_id(args: &mut Vec<String>) -> Result<Option<u32>, Failure> {
    let Some(at) = args.iter().position(|a| a == "-n" || a == "--id") else { return Ok(None) };
    let Some(value) = args.get(at + 1) else { return usage("-n needs an id") };
    let Ok(id) = value.parse() else { return usage(format!("\"{value}\" is not an id")) };
    args.drain(at..at + 2);
    Ok(Some(id))
}

fn take_flag(args: &mut Vec<String>, short: &str, long: &str) -> bool {
    let before = args.len();
    args.retain(|a| a != short && a != long);
    args.len() != before
}

fn no_more(args: &[String]) -> Result<(), Failure> {
    match args.first() {
        Some(extra) => usage(format!("unexpected \"{extra}\"")),
        None => Ok(()),
    }
}

fn run(args: &[String]) -> Result<(), Failure> {
    let Some((command, rest)) = args.split_first() else { return usage("no command") };
    let mut rest = rest.to_vec();
    if matches!(command.as_str(), "-h" | "--help" | "help") {
        println!("{USAGE}");
        return Ok(());
    }
    let command = match command.as_str() {
        "dismiss" => {
            let all = take_flag(&mut rest, "-a", "--all");
            let group = take_flag(&mut rest, "-g", "--group");
            let id = take_id(&mut rest)?;
            no_more(&rest)?;
            let target = match (all, group, id) {
                (true, false, None) => Target::All,
                (true, ..) => return usage("-a stands alone"),
                (false, true, Some(id)) => Target::Group(id),
                // 0 is no id: the top one's group, worked out once connected.
                (false, true, None) => Target::Group(0),
                (false, false, Some(id)) => Target::Id(id),
                (false, false, None) => Target::Latest,
            };
            Command::Dismiss { target }
        }
        "invoke" => {
            let id = take_id(&mut rest)?;
            if rest.len() > 1 {
                return usage("one action at most");
            }
            Command::Invoke { notification: id, action: rest.pop() }
        }
        "restore" => {
            let id = take_id(&mut rest)?;
            no_more(&rest)?;
            Command::Restore { notification: id }
        }
        "read" => {
            let id = take_id(&mut rest)?;
            no_more(&rest)?;
            Command::MarkRead { notification: id }
        }
        "list" | "history" | "clear" | "reload" | "watch" => {
            no_more(&rest)?;
            match command.as_str() {
                "list" => Command::List,
                "history" => Command::History,
                "clear" => Command::ClearHistory,
                "reload" => Command::Reload,
                _ => Command::Subscribe,
            }
        }
        "ui" => ui(&rest)?,
        "level" => {
            let (kind, change, step) = level::parse(&rest).map_err(Failure::Usage)?;
            // The change is made whether or not there is a daemon to show it.
            let level = level::apply(kind, change, step).map_err(Failure::Tool)?;
            Command::Ui(Ui::Level(level))
        }
        "mode" => Command::Mode { op: mode_op(&rest)? },
        other => return usage(format!("unknown command \"{other}\"")),
    };
    let path = socket()?;
    let mut client = match Client::connect(&path) {
        // Nothing starts the daemon with the session; the first notification does (D-Bus activation). A level is
        // shown at once, so ask the bus to start it and wait for its socket.
        Err(ClientError::Io(_)) if matches!(command, Command::Ui(_)) && start_service(&path) => Client::connect(&path)?,
        other => other?,
    };
    let command = match command {
        Command::Dismiss { target: Target::Group(0) } => {
            let shown = client.ask_as::<Vec<Info>>(Command::List)?.into_iter().find(|i| i.visible);
            match shown {
                Some(info) => Command::Dismiss { target: Target::Group(info.id) },
                None => return Ok(()),
            }
        }
        other => other,
    };
    match command {
        Command::Subscribe => watch(client),
        Command::List => {
            for info in client.ask_as::<Vec<Info>>(Command::List)? {
                let state = if info.visible { "shown" } else { "hidden" };
                println!(
                    "{}\t{state}\t{}\t{}\t{}",
                    info.id,
                    info.urgency.name(),
                    flat(&info.app_name),
                    flat(&info.summary)
                );
            }
            Ok(())
        }
        Command::History => {
            for info in client.ask_as::<Vec<Info>>(Command::History)? {
                let read = if info.read { "read" } else { "unread" };
                let reason = info.reason.map_or("-".to_string(), |r| format!("{r:?}").to_lowercase());
                println!("{}\t{read}\t{reason}\t{}\t{}", info.id, flat(&info.app_name), flat(&info.summary));
            }
            Ok(())
        }
        Command::Mode { .. } => {
            for mode in client.ask_as::<Vec<String>>(command)? {
                println!("{mode}");
            }
            Ok(())
        }
        other => {
            client.ask(other)?;
            Ok(())
        }
    }
}

/// `ui CARD ARGS`: the card is `level`.
fn ui(args: &[String]) -> Result<Command, Failure> {
    match args.split_first() {
        Some((card, rest)) if card == "level" => level(rest).map(|level| Command::Ui(Ui::Level(level))),
        Some((card, _)) => usage(format!("\"{card}\" is not a card of the UI (level)")),
        None => usage("ui needs a card: level"),
    }
}

/// `KIND PERCENT [muted]`.
fn level(args: &[String]) -> Result<Level, Failure> {
    let [kind, percent, rest @ ..] = args else { return usage("level needs a kind and a percent") };
    let kind = match kind.as_str() {
        "volume" => LevelKind::Volume,
        "input" => LevelKind::Input,
        "brightness" => LevelKind::Brightness,
        other => return usage(format!("\"{other}\" is not volume, input or brightness")),
    };
    let Ok(percent) = percent.trim_end_matches('%').parse::<u8>() else {
        return usage(format!("\"{percent}\" is not a percent from 0 to 255"));
    };
    let muted = match rest {
        [] => false,
        [word] if word == "muted" => true,
        _ => return usage("only `muted` may follow the percent"),
    };
    Ok(Level { kind, percent: percent.min(100), muted })
}

fn mode_op(args: &[String]) -> Result<ModeOp, Failure> {
    let Some((flag, names)) = args.split_first() else { return Ok(ModeOp::Get) };
    let one = |names: &[String]| match names {
        [name] => Ok(name.clone()),
        _ => usage(format!("{flag} takes one mode")),
    };
    match flag.as_str() {
        "-s" | "--set" => Ok(ModeOp::Set(names.to_vec())),
        "-a" | "--add" => Ok(ModeOp::Add(one(names)?)),
        "-r" | "--remove" => Ok(ModeOp::Remove(one(names)?)),
        "-t" | "--toggle" => Ok(ModeOp::Toggle(one(names)?)),
        other => usage(format!("unknown option \"{other}\"")),
    }
}

fn watch(client: Client) -> Result<(), Failure> {
    let (_, events) = client.subscribe()?;
    for event in events {
        let event: Event = event?;
        println!("{}", serde_json::to_string(&event).expect("wire types serialize"));
    }
    Ok(())
}

/// One line: tabs and newlines in what an application sent would break the columns.
fn flat(text: &str) -> String {
    text.replace(['\t', '\n', '\r'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn ids_are_taken_out_of_the_arguments() {
        let mut a = args(&["x", "-n", "7", "y"]);
        assert!(matches!(take_id(&mut a), Ok(Some(7))));
        assert_eq!(a, ["x", "y"]);
        assert!(take_id(&mut args(&["-n"])).is_err());
        assert!(take_id(&mut args(&["-n", "abc"])).is_err());
        assert!(matches!(take_id(&mut args(&[])), Ok(None)));
    }

    #[test]
    fn modes() {
        assert!(matches!(mode_op(&args(&[])), Ok(ModeOp::Get)));
        assert!(matches!(mode_op(&args(&["-t", "do-not-disturb"])), Ok(ModeOp::Toggle(m)) if m == "do-not-disturb"));
        assert!(matches!(mode_op(&args(&["-s", "a", "b"])), Ok(ModeOp::Set(m)) if m == ["a", "b"]));
        assert!(mode_op(&args(&["-a"])).is_err());
        assert!(mode_op(&args(&["-a", "x", "y"])).is_err());
        assert!(mode_op(&args(&["-q"])).is_err());
    }

    #[test]
    fn a_level_is_read() {
        let command = |words: &[&str]| ui(&args(words));
        let level = |kind, percent, muted| Command::Ui(Ui::Level(Level { kind, percent, muted }));
        assert!(matches!(command(&["level", "volume", "42%"]), Ok(c) if c == level(LevelKind::Volume, 42, false)));
        assert!(matches!(command(&["level", "input", "0", "muted"]), Ok(c) if c == level(LevelKind::Input, 0, true)));
        assert!(matches!(command(&["level", "brightness", "300"]), Err(Failure::Usage(_))));
        for bad in
            [&["level", "sound", "1"][..], &["level", "volume"], &["level", "volume", "1", "loud"], &["nope"], &[]]
        {
            assert!(matches!(command(bad), Err(Failure::Usage(_))), "{bad:?}");
        }
    }

    #[test]
    fn what_an_application_sent_is_one_line() {
        assert_eq!(flat("a\tb\nc"), "a b c");
    }

    #[test]
    fn usage_errors() {
        for bad in [&["nope"][..], &[], &["dismiss", "-a", "-n", "1"], &["list", "extra"], &["invoke", "a", "b"]] {
            assert!(matches!(run(&args(bad)), Err(Failure::Usage(_))), "{bad:?}");
        }
    }
}
