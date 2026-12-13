//! `desk-lock wallpaper`: prepares the pictures the config asks for, for the monitors there are now, or takes away
//! those it no longer asks for. It runs as an ordinary program and locks nothing; the lock starts it, apart from
//! itself, when the config has changed.

use std::process::{Command, Stdio};

use smithay_client_toolkit::{
    delegate_output, delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
};
use wayland_client::{Connection, QueueHandle, globals::registry_queue_init, protocol::wl_output};

use crate::{config, wallpaper};

const USAGE: &str = "usage: desk-lock              lock the session
       desk-lock wallpaper    prepare the wallpaper now (the lock also does, when the config has changed)
The wallpaper, its blur and dimming are set in ~/.config/desk/lock.toml:
    wallpaper = \"~/Pictures/picture.jpg\"
    blur = 24
    dim = 50";
/// Without a compositor to ask.
const COMMON: (u32, u32) = (1920, 1080);

/// Prints how the program is called.
pub fn usage() {
    println!("{USAGE}");
}

/// Runs `desk-lock wallpaper`; returns the exit status.
pub fn wallpaper(arguments: &[String]) -> i32 {
    if !arguments.is_empty() {
        eprintln!("{USAGE}");
        return 2;
    }
    match apply() {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("desk-lock: {err}");
            1
        }
    }
}

/// Makes what is prepared match the config.
fn apply() -> Result<(), String> {
    let directory = wallpaper::directory().ok_or("no home directory")?;
    let Some(picture) = config::load()? else {
        return wallpaper::clear(&directory).map_err(|err| err.to_string());
    };
    let sizes = monitor_sizes().unwrap_or_else(|| {
        eprintln!("desk-lock: cannot ask for the monitors; preparing for {}x{}", COMMON.0, COMMON.1);
        vec![COMMON]
    });
    wallpaper::prepare(&picture, &sizes, &directory)
}

/// Runs `desk-lock wallpaper` as a process of its own and waits for it: the one holding the session decodes no picture.
pub fn prepare_apart() {
    let run = std::env::current_exe()
        .and_then(|program| Command::new(program).arg("wallpaper").stdin(Stdio::null()).status());
    if let Err(err) = run {
        eprintln!("desk-lock: cannot prepare the wallpaper: {err}");
    }
}

/// The sizes the lock's surfaces will have: each monitor's logical size, once each.
fn monitor_sizes() -> Option<Vec<(u32, u32)>> {
    let conn = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init(&conn).ok()?;
    let qh = queue.handle();
    let mut outputs =
        Outputs { registry_state: RegistryState::new(&globals), output_state: OutputState::new(&globals, &qh) };
    // One round for the outputs, one for what they say.
    queue.roundtrip(&mut outputs).ok()?;
    queue.roundtrip(&mut outputs).ok()?;
    let mut sizes: Vec<_> = outputs
        .output_state
        .outputs()
        .filter_map(|output| outputs.output_state.info(&output))
        .filter_map(|info| info.logical_size)
        .filter_map(|(w, h)| Some((u32::try_from(w).ok()?, u32::try_from(h).ok()?)))
        .filter(|&(w, h)| w > 0 && h > 0)
        .collect();
    sizes.sort_unstable();
    sizes.dedup();
    (!sizes.is_empty()).then_some(sizes)
}

/// What is needed to hear of the outputs.
struct Outputs {
    registry_state: RegistryState,
    output_state: OutputState,
}

impl OutputHandler for Outputs {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ProvidesRegistryState for Outputs {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState];
}

delegate_output!(Outputs);
delegate_registry!(Outputs);
