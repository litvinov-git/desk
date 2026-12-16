//! `desk-term`: one window, one shell. `desk-term [command args…]`.

mod keys;
mod pty;
mod window;

use std::process::ExitCode;

use winit::event_loop::EventLoop;

fn main() -> ExitCode {
    let command: Vec<String> = std::env::args().skip(1).collect();
    let result = EventLoop::<window::Wake>::with_user_event().build().map_err(|e| e.to_string()).and_then(|events| {
        let mut app = window::App::new(command, events.create_proxy());
        events.run_app(&mut app).map_err(|e| e.to_string())?;
        app.error.map_or(Ok(()), Err)
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("desk-term: {error}");
            ExitCode::FAILURE
        }
    }
}
