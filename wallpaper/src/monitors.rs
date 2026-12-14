//! Asking the compositor how large the monitors are.

use smithay_client_toolkit::{output::OutputState, registry::RegistryState};
use wayland_client::{Connection, globals::registry_queue_init};

/// The sizes of the monitors, once each: logical ones, or with `scaled` those of buffers at the monitor's scale.
pub(crate) fn sizes(scaled: bool) -> Option<Vec<(u32, u32)>> {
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
        .filter_map(|info| {
            let (w, h) = info.logical_size?;
            let scale = if scaled { info.scale_factor.max(1) } else { 1 };
            Some((u32::try_from(w.checked_mul(scale)?).ok()?, u32::try_from(h.checked_mul(scale)?).ok()?))
        })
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

wlkit::outputs!(Outputs);
wlkit::registry!(Outputs: OutputState);
