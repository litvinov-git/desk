use std::{path::PathBuf, process::ExitCode};

use desk_notify::{
    Options,
    popup::{Feedback, LogPresenter, Presenter},
    run, ui,
};

const USAGE: &str = "usage: desk-notify [--config FILE] [--log]\n\nThe notification daemon: org.freedesktop.Notifications on the session bus, controlled with notifctl.\nThe popups are drawn on a layer-shell surface; --log prints what would be shown on stderr instead (also the\nfallback when there is no Wayland display or layer shell).";

fn main() -> ExitCode {
    let mut options = Options::default();
    let mut log = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" | "-c" => match args.next() {
                Some(path) => options.config = Some(PathBuf::from(path)),
                None => return usage("--config needs a file"),
            },
            "--log" => log = true,
            "--help" | "-h" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--version" | "-v" => {
                println!("desk-notify {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            other => return usage(&format!("unknown argument {other}")),
        }
    }
    match run(options, move |feedback| presenter(feedback, log)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("desk-notify: {message}");
            ExitCode::FAILURE
        }
    }
}

fn usage(message: &str) -> ExitCode {
    eprintln!("desk-notify: {message}\n{USAGE}");
    ExitCode::from(2)
}

/// The popups, or the log of them where they cannot be drawn.
fn presenter(feedback: Feedback, log: bool) -> Box<dyn Presenter> {
    if log {
        return Box::new(LogPresenter);
    }
    match ui::start(feedback) {
        Ok(popups) => Box::new(popups),
        Err(why) => {
            eprintln!("desk-notify: no popups ({why}); the list of what would be shown is logged instead");
            Box::new(LogPresenter)
        }
    }
}
