//! `desk-term [command args…]`: one window, one shell. `desk-term --server` keeps a process that
//! opens windows on request, and `desk-term --client [command args…]` asks it for one, or does it
//! itself if there is no server.

mod clipboard;
mod daemon;
mod gpu;
mod helper;
mod keys;
mod pty;
mod session;
mod settings;
mod spare;
mod window;

use std::{ffi::OsString, process::ExitCode};

use winit::event_loop::EventLoop;

fn run(mut command: Vec<OsString>) -> Result<(), String> {
    let server = command.first().is_some_and(|a| a == "--server");
    if command.first().is_some_and(|a| a == "--client") {
        command.remove(0);
        if let Some(result) = daemon::request(&command) {
            return result;
        }
    }
    if server && command.len() > 1 {
        return Err("--server takes no command".into());
    }

    let events = EventLoop::<window::Wake>::with_user_event().build().map_err(|e| e.to_string())?;
    let proxy = events.create_proxy();
    let first = if server {
        let proxy = proxy.clone();
        daemon::listen(move |request| {
            let _ = proxy.send_event(window::Wake::Open(request));
        })
        .map_err(|e| e.to_string())?;
        None
    } else {
        Some(daemon::Launch { command, ..Default::default() })
    };
    let mut app = window::App::new(first, proxy);
    events.run_app(&mut app).map_err(|e| e.to_string())?;
    app.error.map_or(Ok(()), Err)
}

fn main() -> ExitCode {
    // The compositor runs the file it checked (`/proc/self/fd/N`), which would name the process after the number.
    // Safety: the name is a C string that outlives the call.
    unsafe { libc::prctl(libc::PR_SET_NAME, c"desk-term".as_ptr()) };
    match run(std::env::args_os().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("desk-term: {error}");
            ExitCode::FAILURE
        }
    }
}
