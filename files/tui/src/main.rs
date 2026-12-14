//! `desk-files`: the file manager in the terminal. It draws on `/dev/tty`, so its output can be captured.

mod app;
mod draw;
mod editor;

use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io::{self, BufWriter, IsTerminal, Write},
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Command, ExitCode, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use files_core::{
    config,
    listing::{SortKey, printable},
    session::{self, Effect, Exit, Program, Session},
};
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    crossterm::{
        cursor,
        event::{
            self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event, KeyCode,
            KeyModifiers, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
        },
        execute,
        style::Print,
        terminal::{
            Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
            supports_keyboard_enhancement,
        },
    },
};

use crate::app::App;

const USAGE: &str = "desk-files [options] [directory]

  --outcmd FILE      write what the shell is to do to FILE (the `fm` shell function uses this)
  --conf FILE        the config, instead of ~/.config/desk/files.toml
  --sort KEY         name, date, size or type
  --shell-function   print the `fm` shell function (bash, zsh): eval \"$(desk-files --shell-function)\"
  --help, --version

In it, `?` lists the keys and verbs.";

const SHELL_FUNCTION: &str = include_str!("../../resources/fm.sh");

struct Options {
    start: Option<PathBuf>,
    outcmd: Option<PathBuf>,
    conf: Option<PathBuf>,
    sort: Option<SortKey>,
}

/// The options, or the text to print and leave with.
fn options(args: impl Iterator<Item = OsString>) -> Result<Options, (ExitCode, String)> {
    let mut options = Options { start: None, outcmd: None, conf: None, sort: None };
    let mut args = args;
    let mut plain = false;
    let wrong = |message: String| (ExitCode::from(2), format!("desk-files: {message}"));
    while let Some(arg) = args.next() {
        let text = arg.to_str().filter(|a| !plain && a.starts_with('-') && a.len() > 1);
        let Some(text) = text else {
            if options.start.replace(arg.into()).is_some() {
                return Err(wrong("one directory".into()));
            }
            continue;
        };
        let (name, mut value) = match text.split_once('=') {
            Some((name, value)) => (name, Some(OsString::from(value))),
            None => (text, None),
        };
        let mut value = || value.take().or_else(|| args.next()).ok_or_else(|| wrong(format!("{name} takes a value")));
        match name {
            "--" => plain = true,
            "--outcmd" => options.outcmd = Some(value()?.into()),
            "--conf" => options.conf = Some(value()?.into()),
            "--sort" => {
                options.sort = Some(match value()?.to_str() {
                    Some("name") => SortKey::Name,
                    Some("date") => SortKey::Date,
                    Some("size") => SortKey::Size,
                    Some("type") => SortKey::Type,
                    _ => return Err(wrong("--sort is name, date, size or type".into())),
                });
            }
            "--shell-function" => return Err((ExitCode::SUCCESS, SHELL_FUNCTION.trim_end().into())),
            "--help" => return Err((ExitCode::SUCCESS, USAGE.into())),
            "--version" => return Err((ExitCode::SUCCESS, format!("desk-files {}", env!("CARGO_PKG_VERSION")))),
            _ => return Err(wrong(format!("unknown option {name}"))),
        }
    }
    Ok(options)
}

fn tty() -> io::Result<File> {
    OpenOptions::new().read(true).write(true).open("/dev/tty")
}

/// The terminal as we want it, given back when dropped.
struct Screen {
    terminal: Terminal<CrosstermBackend<BufWriter<File>>>,
    /// The terminal tells keys apart (the kitty protocol): Esc at once, ctrl-backspace, alt-enter.
    enhanced: bool,
    held: bool,
}

/// Give the terminal back; also what a panic does.
fn release(out: &mut impl Write, enhanced: bool) {
    if enhanced {
        let _ = execute!(out, PopKeyboardEnhancementFlags);
    }
    let _ = execute!(out, DisableMouseCapture, DisableBracketedPaste, LeaveAlternateScreen, cursor::Show);
    let _ = disable_raw_mode();
}

impl Screen {
    fn new() -> io::Result<Self> {
        let out = tty()?;
        enable_raw_mode()?;
        // The question goes out on standard output (crossterm 0.29), so not when that is captured: then the protocol
        // is asked for without knowing, which a terminal that lacks it ignores.
        let enhanced = !io::stdout().is_terminal() || supports_keyboard_enhancement().unwrap_or(false);
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            if let Ok(mut out) = tty() {
                release(&mut out, enhanced);
            }
            hook(panic);
        }));
        let terminal = Terminal::new(CrosstermBackend::new(BufWriter::new(out)))?;
        let mut screen = Self { terminal, enhanced, held: false };
        screen.hold()?;
        Ok(screen)
    }

    fn hold(&mut self) -> io::Result<()> {
        enable_raw_mode()?;
        self.held = true;
        let out = self.terminal.backend_mut();
        execute!(out, EnterAlternateScreen, EnableBracketedPaste, EnableMouseCapture)?;
        if self.enhanced {
            execute!(out, PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES))?;
        }
        self.repaint()
    }

    /// Clear the screen and forget what was drawn, so that the next frame is whole. (`Terminal::clear` asks where the
    /// cursor is on standard output, which may be captured.)
    fn repaint(&mut self) -> io::Result<()> {
        execute!(self.terminal.backend_mut(), Clear(ClearType::All))?;
        self.terminal.swap_buffers();
        Ok(())
    }

    fn give_back(&mut self) {
        if std::mem::take(&mut self.held) {
            release(self.terminal.backend_mut(), self.enhanced);
        }
    }

    fn draw(&mut self, app: &mut App) -> io::Result<()> {
        self.terminal.draw(|frame| draw::draw(app, frame)).map(drop)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.give_back();
    }
}

fn command(program: &Program) -> Option<Command> {
    let (name, args) = program.argv.split_first()?;
    let mut command = Command::new(name);
    command.args(args).current_dir(&program.dir).env("PWD", &program.dir);
    Some(command)
}

/// Run a program on the terminal and wait for it; say what went wrong.
fn run(program: &Program) -> Result<(), String> {
    let Some(mut command) = command(program) else { return Ok(()) };
    let name = printable(&program.argv[0]);
    let stdio = || tty().map(Stdio::from).unwrap_or_else(|_| Stdio::inherit());
    command.stdin(stdio()).stdout(stdio()).stderr(stdio());
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("{name}: {status}")),
        Err(e) => Err(format!("{name}: {e}")),
    }
}

/// Start a program that lives on its own.
fn start(program: &Program) -> io::Result<()> {
    let Some(mut command) = command(program) else { return Ok(()) };
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
    let mut child = command.spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Throw away what was typed before now.
fn drain() -> io::Result<()> {
    while event::poll(Duration::ZERO)? {
        event::read()?;
    }
    Ok(())
}

/// Wait for Enter, so that what a failed program wrote can be read.
fn pause(screen: &mut Screen, message: &str) -> io::Result<()> {
    let out = screen.terminal.backend_mut();
    write!(out, "\r\n{message} (Enter returns)")?;
    out.flush()?;
    enable_raw_mode()?;
    drain()?;
    loop {
        if let Event::Key(key) = event::read()?
            && matches!(key.code, KeyCode::Enter | KeyCode::Esc)
        {
            return Ok(());
        }
    }
}

/// Carry out what the session asks; the way out, if that was it.
fn carry_out(screen: &mut Screen, app: &mut App, mut effect: Effect) -> io::Result<Option<Exit>> {
    loop {
        effect = match effect {
            Effect::Quit(exit) => return Ok(Some(exit)),
            Effect::Open(programs) => {
                for program in &programs {
                    if let Err(e) = start(program) {
                        app.session.error(format!("{}: {e}", printable(&program.argv[0])));
                        break;
                    }
                }
                Effect::None
            }
            Effect::Run(programs) => {
                screen.give_back();
                let failed = programs.iter().try_for_each(run);
                if let Err(message) = &failed {
                    pause(screen, message)?;
                }
                screen.hold()?;
                app.session.refresh();
                if let Err(message) = failed {
                    app.session.error(message);
                }
                app.settle(&Effect::None);
                Effect::None
            }
            Effect::Work(op) => {
                let started = Instant::now();
                let mut cancelled = false;
                // A quick operation draws nothing in between.
                let mut shown = false;
                let line = screen.terminal.size()?.height.saturating_sub(2);
                let out = screen.terminal.backend_mut();
                let mut stop = || {
                    if !cancelled && started.elapsed() > Duration::from_millis(150) {
                        if !shown {
                            shown = true;
                            let clear = Clear(ClearType::CurrentLine);
                            let _ = execute!(out, cursor::MoveTo(0, line), clear, Print("working…  Esc cancels"));
                        }
                        while event::poll(Duration::ZERO).unwrap_or(false) {
                            if let Ok(Event::Key(key)) = event::read() {
                                cancelled |= key.code == KeyCode::Esc
                                    || key.code == KeyCode::Char('c') && key.modifiers == KeyModifiers::CONTROL;
                            }
                        }
                    }
                    cancelled
                };
                let effect = app.session.perform(op, &mut stop);
                if shown {
                    screen.repaint()?;
                }
                app.settle(&effect);
                effect
            }
            Effect::Confirm(_) => {
                // Nothing typed ahead answers it.
                drain()?;
                Effect::None
            }
            Effect::None | Effect::Line { .. } | Effect::Help => return Ok(None),
        };
    }
}

fn main_loop(screen: &mut Screen, app: &mut App) -> io::Result<Exit> {
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [signal_hook::consts::SIGTERM, signal_hook::consts::SIGHUP] {
        signal_hook::flag::register(signal, stop.clone())?;
    }
    // Ctrl-C meant for a program we run must not end us; the programs get the default again.
    for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGQUIT] {
        signal_hook::flag::register(signal, Arc::default())?;
    }
    screen.draw(app)?;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(Exit::default());
        }
        if !event::poll(Duration::from_secs(1))? {
            continue;
        }
        let effect = match event::read()? {
            Event::Key(key) => app.on_key(key),
            Event::Mouse(mouse) => app.on_mouse(mouse),
            Event::Paste(text) => {
                app.paste(&text);
                Effect::None
            }
            _ => Effect::None,
        };
        if let Some(exit) = carry_out(screen, app, effect)? {
            return Ok(exit);
        }
        screen.draw(app)?;
    }
}

/// What is done once the screen is given back.
fn leave(exit: Exit, outcmd: Option<&PathBuf>) -> Result<(), String> {
    if !exit.shell.is_empty()
        && let Some(path) = outcmd
    {
        OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)
            .and_then(|mut f| f.write_all(&exit.shell))
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    io::stdout().write_all(&exit.print).map_err(|e| e.to_string())?;
    for program in &exit.run {
        run(program)?;
    }
    Ok(())
}

fn start_up(options: Options) -> Result<(), String> {
    let mut config = config::load(options.conf.as_deref())?;
    if let Some(sort) = options.sort {
        config.sort = sort;
    }
    let here = std::env::current_dir()
        .map(|dir| session::logical_dir(dir, std::env::var_os("PWD")))
        .unwrap_or_else(|_| "/".into());
    let start = options.start.map_or_else(|| here.clone(), |s| here.join(s));
    let session = Session::new(&start, config, options.outcmd.is_some())
        .map_err(|e| format!("{}: {e}", printable(start.as_os_str())))?;
    let mut app = App::new(session);
    let mut screen = Screen::new().map_err(|e| format!("no terminal: {e}"))?;
    let exit = main_loop(&mut screen, &mut app);
    drop(screen);
    leave(exit.map_err(|e| e.to_string())?, options.outcmd.as_ref())
}

fn main() -> ExitCode {
    let options = match options(std::env::args_os().skip(1)) {
        Ok(options) => options,
        Err((code, text)) => {
            // A closed pipe (`| head`) is not worth a panic.
            let _ = writeln!(io::stdout(), "{text}");
            return code;
        }
    };
    match start_up(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("desk-files: {message}");
            ExitCode::FAILURE
        }
    }
}
