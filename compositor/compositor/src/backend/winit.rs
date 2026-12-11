//! Runs inside another compositor, for development.

use smithay::{
    backend::{
        egl::EGLDevice,
        renderer::{damage::OutputDamageTracker, gles::GlesRenderer},
        winit::{self, WinitEvent, WinitGraphicsBackend},
    },
    output::{Mode, Output, Subpixel},
    reexports::calloop::LoopHandle,
    utils::Transform,
};

use crate::{
    backend::{Backend, new_output},
    state::State,
};

pub struct Winit {
    pub backend: WinitGraphicsBackend<GlesRenderer>,
    output: Output,
    damage: OutputDamageTracker,
}

fn mode(size: smithay::utils::Size<i32, smithay::utils::Physical>) -> Mode {
    Mode {
        size,
        refresh: 60_000,
    }
}

pub fn init() -> Result<(Winit, winit::WinitEventLoop), Box<dyn std::error::Error>> {
    let (backend, events) = winit::init::<GlesRenderer>()?;
    let output = new_output(
        "winit".into(),
        (0, 0),
        Subpixel::Unknown,
        mode(backend.window_size()),
        Transform::Flipped180,
    );
    let damage = OutputDamageTracker::from_output(&output);
    Ok((
        Winit {
            backend,
            output,
            damage,
        },
        events,
    ))
}

pub fn start(
    state: &mut State,
    handle: &LoopHandle<'static, State>,
    events: winit::WinitEventLoop,
) -> Result<(), Box<dyn std::error::Error>> {
    let output = state.with_backend(|state, backend| {
        let Backend::Winit(winit) = backend else {
            return None;
        };
        let renderer = winit.backend.renderer();
        let device = EGLDevice::device_for_display(renderer.egl_context().display())
            .ok()
            .and_then(|device| device.try_get_render_node().ok().flatten());
        state.advertise_formats(renderer, device.map(|node| node.dev_id()));
        Some(winit.output.clone())
    });
    let output = output.flatten().ok_or("not the nested backend")?;
    output.create_global::<State>(&state.display_handle);
    state.add_output(output);

    handle.insert_source(events, |event, _, state| match event {
        WinitEvent::Resized { size, .. } => {
            if let Some(Backend::Winit(winit)) = &state.backend {
                winit
                    .output
                    .change_current_state(Some(mode(size)), None, None, None);
                state.place_outputs();
            }
        }
        WinitEvent::Input(event) => state.handle_input(event),
        // The host takes the releases of keys held while focus leaves.
        WinitEvent::Focus(false) => state.release_all_keys(),
        WinitEvent::Redraw => redraw(state),
        WinitEvent::CloseRequested => state.loop_signal.stop(),
        _ => {}
    })?;
    Ok(())
}

/// Asks the host for a frame.
pub fn schedule(state: &mut State) {
    if let Some(Backend::Winit(winit)) = &state.backend {
        winit.backend.window().request_redraw();
    }
}

fn redraw(state: &mut State) {
    state.with_backend(|state, backend| {
        let Backend::Winit(winit) = backend else {
            return;
        };
        let output = winit.output.clone();
        match draw(state, winit, &output) {
            Ok(()) => state.lock.rendered(&output),
            Err(err) => tracing::warn!(%err, "failed to draw"),
        }
        state.send_frames(&output);
    });
}

fn draw(
    state: &mut State,
    winit: &mut Winit,
    output: &Output,
) -> Result<(), Box<dyn std::error::Error>> {
    {
        let renderer = winit.backend.renderer();
        state.finish_captures(renderer, output);
        let elements = state.elements(renderer, output, true);
        let (renderer, mut framebuffer) = winit.backend.bind()?;
        winit
            .damage
            .render_output(renderer, &mut framebuffer, 0, &elements, state.background())?;
    }
    winit.backend.submit(None)?;
    Ok(())
}
