//! Runs on the hardware: libseat session, libinput and DRM/KMS. Only the
//! primary GPU is driven.

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use smithay::{
    backend::{
        allocator::{
            Fourcc,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
        },
        drm::{
            DrmDevice, DrmDeviceFd, DrmDeviceNotifier, DrmEvent, DrmNode, NodeType,
            compositor::FrameFlags,
            exporter::gbm::GbmFramebufferExporter,
            output::{DrmOutput, DrmOutputManager, DrmOutputRenderElements},
        },
        egl::{EGLContext, EGLDisplay},
        input::{Event as BackendEvent, InputEvent, KeyState, KeyboardKeyEvent},
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::gles::GlesRenderer,
        session::{Event as SessionEvent, Session, libseat::LibSeatSession},
        udev::{UdevBackend, UdevEvent, primary_gpu},
    },
    input::keyboard::LedState,
    output::{Mode, Output},
    reexports::{
        calloop::{
            LoopHandle,
            timer::{TimeoutAction, Timer},
        },
        drm::control::{ModeTypeFlags, connector, crtc},
        input::{Device as InputDevice, DeviceCapability, Libinput, event::switch::Switch},
        rustix::fs::OFlags,
        wayland_server::backend::GlobalId,
    },
    utils::{Clock, DeviceFd, Monotonic, Transform},
    wayland::drm_syncobj::{DrmSyncobjState, supports_syncobj_eventfd},
};
use smithay_drm_extras::drm_scanner::{DrmScanEvent, DrmScanner};

/// The evdev code of the A key.
const KEY_A: u32 = 30;

use crate::{
    backend::{Backend, new_output},
    input::devices::device_config,
    render::Element,
    settings::Config,
    state::State,
};

const FORMATS: [Fourcc; 2] = [Fourcc::Argb8888, Fourcc::Abgr8888];

type OutputManager = DrmOutputManager<
    GbmAllocator<DrmDeviceFd>,
    GbmFramebufferExporter<DrmDeviceFd>,
    (),
    DrmDeviceFd,
>;

struct Surface {
    output: Output,
    global: GlobalId,
    drm: DrmOutput<GbmAllocator<DrmDeviceFd>, GbmFramebufferExporter<DrmDeviceFd>, (), DrmDeviceFd>,
    /// Something changed since the last render.
    dirty: bool,
    /// Waiting for a vblank (or a stand-in timer) before rendering again.
    busy: bool,
}

pub struct Udev {
    pub session: LibSeatSession,
    pub renderer: GlesRenderer,
    node: DrmNode,
    manager: OutputManager,
    scanner: DrmScanner,
    /// Every monitor that is plugged in; those not disabled have a surface.
    connectors: HashMap<crtc::Handle, connector::Info>,
    disabled: HashSet<String>,
    surfaces: HashMap<crtc::Handle, Surface>,
    keyboards: Vec<InputDevice>,
}

impl Udev {
    /// The plugged in monitors, and whether each is enabled.
    pub fn connected(&self) -> Vec<(String, bool)> {
        self.connectors
            .iter()
            .map(|(crtc, c)| (connector_name(c), self.surfaces.contains_key(crtc)))
            .collect()
    }

    pub fn set_leds(&mut self, leds: LedState) {
        for keyboard in &mut self.keyboards {
            keyboard.led_update(leds.into());
        }
    }

    /// Prepares an input device, and remembers keyboards for their LEDs.
    fn device_added(&mut self, device: &mut InputDevice, config: &Config) {
        let name = InputDevice::name(device);
        tracing::info!(name = &*name, "input device");
        if let Some(sensitivity) = device_config(config, &name).and_then(|d| d.sensitivity) {
            let _ = device.config_accel_set_speed(sensitivity);
        }
        if device.has_capability(DeviceCapability::Keyboard) {
            self.keyboards.push(device.clone());
        }
        // Only touchpads can tap.
        if device.config_tap_finger_count() > 0 {
            let _ = device.config_tap_set_enabled(config.touchpad.tap);
            let _ = device.config_scroll_set_natural_scroll_enabled(config.touchpad.natural_scroll);
        }
    }
}

pub struct Sources {
    session: smithay::backend::session::libseat::LibSeatSessionNotifier,
    drm: DrmDeviceNotifier,
}

pub fn init() -> Result<(Udev, Sources), Box<dyn std::error::Error>> {
    let (mut session, session_notifier) = LibSeatSession::new()?;
    let path = primary_gpu(session.seat())?.ok_or("no GPU found")?;
    let node = DrmNode::from_path(&path)?;
    let fd = session.open(
        &path,
        OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK,
    )?;
    let fd = DrmDeviceFd::new(DeviceFd::from(fd));
    let (drm, drm_notifier) = DrmDevice::new(fd.clone(), true)?;
    let gbm = GbmDevice::new(fd)?;

    // Safety: the display and context are only used by this renderer.
    let display = unsafe { EGLDisplay::new(gbm.clone())? };
    let context = EGLContext::new(&display)?;
    let renderer = unsafe { GlesRenderer::new(context)? };

    let render_formats = renderer.egl_context().dmabuf_render_formats().clone();
    let manager = DrmOutputManager::new(
        drm,
        GbmAllocator::new(
            gbm.clone(),
            GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
        ),
        GbmFramebufferExporter::new(gbm.clone(), node.into()),
        Some(gbm),
        FORMATS,
        render_formats,
    );

    Ok((
        Udev {
            session,
            renderer,
            node,
            manager,
            scanner: DrmScanner::new(),
            connectors: HashMap::new(),
            disabled: HashSet::new(),
            surfaces: HashMap::new(),
            keyboards: Vec::new(),
        },
        Sources {
            session: session_notifier,
            drm: drm_notifier,
        },
    ))
}

pub fn start(
    state: &mut State,
    handle: &LoopHandle<'static, State>,
    sources: Sources,
) -> Result<(), Box<dyn std::error::Error>> {
    let Some(Backend::Udev(udev)) = &state.backend else {
        return Err("not the hardware backend".into());
    };
    let seat = udev.session.seat();
    let node = udev.node;
    let import_device = udev.manager.device().device_fd().clone();
    let session = udev.session.clone();
    let render_node = node
        .node_with_type(NodeType::Render)
        .and_then(Result::ok)
        .unwrap_or(node);
    state.with_backend(|state, backend| {
        state.advertise_formats(backend.renderer(), Some(render_node.dev_id()));
    });
    if supports_syncobj_eventfd(&import_device) {
        let syncobj = DrmSyncobjState::new::<State>(&state.display_handle, import_device);
        state.protocols.drm_syncobj = Some(syncobj);
    }

    let mut libinput =
        Libinput::new_with_udev::<LibinputSessionInterface<LibSeatSession>>(session.into());
    libinput
        .udev_assign_seat(&seat)
        .map_err(|()| "failed to assign the libinput seat")?;
    // By now libinput has queued a report for a lid that is already closed.
    let started = Duration::from(Clock::<Monotonic>::new().now()).as_micros();
    handle.insert_source(
        LibinputInputBackend::new(libinput.clone()),
        move |mut event, _, state| {
            // A lid found closed at startup was not just closed: the hooks, which lock on that, don't hear of it.
            if let InputEvent::SwitchToggle { event } = &event
                && event.switch() == Some(Switch::Lid)
                && u128::from(BackendEvent::time(event).micros()) <= started
            {
                tracing::info!("the lid was closed at startup");
                return;
            }
            if let Some(Backend::Udev(udev)) = &mut state.backend {
                match &mut event {
                    InputEvent::DeviceAdded { device } => udev.device_added(device, state.config),
                    InputEvent::DeviceRemoved { device } => udev.keyboards.retain(|k| k != device),
                    _ => {}
                }
            }
            // Buttons and hotkeys without letters don't choose the keymap.
            if let InputEvent::Keyboard { event } = &event
                && event.state() == KeyState::Pressed
            {
                let device = BackendEvent::device(event);
                if device.keyboard_has_key(KEY_A).unwrap_or(false) {
                    state.use_keymap_of(&InputDevice::name(&device));
                }
            }
            state.handle_input(event);
        },
    )?;

    handle.insert_source(sources.session, move |event, _, state| match event {
        SessionEvent::PauseSession => {
            // We won't see the releases of keys held right now.
            state.release_all_keys();
            libinput.suspend();
            if let Some(Backend::Udev(udev)) = &mut state.backend {
                udev.manager.pause();
            }
        }
        SessionEvent::ActivateSession => {
            if libinput.resume().is_err() {
                tracing::error!("failed to resume libinput");
            }
            if let Some(Backend::Udev(udev)) = &mut state.backend {
                if let Err(err) = udev.manager.lock().activate(false) {
                    tracing::error!(?err, "failed to resume DRM");
                }
                for surface in udev.surfaces.values_mut() {
                    surface.busy = false;
                }
            }
            // Monitors may have changed while we were away.
            scan(state);
            state.needs_redraw = true;
        }
    })?;

    handle.insert_source(sources.drm, |event, _, state| match event {
        DrmEvent::VBlank(crtc) => {
            if let Some(Backend::Udev(udev)) = &mut state.backend
                && let Some(surface) = udev.surfaces.get_mut(&crtc)
            {
                if let Err(err) = surface.drm.frame_submitted() {
                    tracing::warn!(?err, "failed to finish frame");
                }
                surface.busy = false;
            }
        }
        DrmEvent::Error(err) => tracing::error!(?err, "DRM error"),
    })?;

    handle.insert_source(UdevBackend::new(&seat)?, move |event, _, state| {
        if let UdevEvent::Changed { device_id } = event
            && device_id == node.dev_id()
        {
            scan(state);
        }
    })?;

    scan(state);
    Ok(())
}

/// Reacts to connected and disconnected monitors.
fn scan(state: &mut State) {
    let Some(Backend::Udev(udev)) = &mut state.backend else {
        return;
    };
    let events: Vec<_> = match udev.scanner.scan_connectors(udev.manager.device()) {
        Ok(result) => result.into_iter().collect(),
        Err(err) => {
            tracing::warn!(?err, "failed to scan connectors");
            return;
        }
    };
    for event in events {
        match event {
            DrmScanEvent::Connected {
                connector,
                crtc: Some(crtc),
            } => plug(state, connector, crtc),
            DrmScanEvent::Disconnected {
                crtc: Some(crtc), ..
            } => unplug(state, crtc),
            // The mode list changed under a connected monitor, as happens with
            // docks that report it before reading the EDID.
            DrmScanEvent::Changed {
                connector,
                crtc: Some(crtc),
            } => {
                unplug(state, crtc);
                plug(state, connector, crtc);
            }
            _ => {}
        }
    }
}

fn connector_name(connector: &connector::Info) -> String {
    format!(
        "{}-{}",
        connector.interface().as_str(),
        connector.interface_id()
    )
}

fn plug(state: &mut State, connector: connector::Info, crtc: crtc::Handle) {
    let Some(Backend::Udev(udev)) = &mut state.backend else {
        return;
    };
    udev.connectors.insert(crtc, connector.clone());
    if !udev.disabled.contains(&connector_name(&connector)) {
        connect(state, connector, crtc);
    }
}

fn unplug(state: &mut State, crtc: crtc::Handle) {
    if let Some(Backend::Udev(udev)) = &mut state.backend {
        udev.connectors.remove(&crtc);
    }
    disconnect(state, crtc);
}

/// Turns a plugged in monitor off or back on.
pub fn set_enabled(state: &mut State, name: &str, enabled: bool) {
    let Some(Backend::Udev(udev)) = &mut state.backend else {
        return;
    };
    let found = udev
        .connectors
        .iter()
        .find(|(_, c)| connector_name(c) == name)
        .map(|(&crtc, c)| (crtc, c.clone()));
    let Some((crtc, connector)) = found else {
        return;
    };
    if !enabled {
        udev.disabled.insert(name.to_string());
        disconnect(state, crtc);
    } else {
        udev.disabled.remove(name);
        if !udev.surfaces.contains_key(&crtc) {
            connect(state, connector, crtc);
        }
    }
}

fn connect(state: &mut State, connector: connector::Info, crtc: crtc::Handle) {
    let Some(Backend::Udev(udev)) = &mut state.backend else {
        return;
    };
    let name = connector_name(&connector);
    let Some(&drm_mode) = connector
        .modes()
        .iter()
        .find(|mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED))
        .or_else(|| connector.modes().first())
    else {
        tracing::warn!(name, "monitor has no modes");
        return;
    };
    let (width, height) = connector.size().unwrap_or_default();
    let output = new_output(
        name,
        (width as i32, height as i32),
        connector.subpixel().into(),
        Mode::from(drm_mode),
        Transform::Normal,
    );

    let drm = udev.manager.lock().initialize_output::<_, Element>(
        crtc,
        drm_mode,
        &[connector.handle()],
        &output,
        None,
        &mut udev.renderer,
        &DrmOutputRenderElements::default(),
    );
    match drm {
        Ok(drm) => {
            let global = output.create_global::<State>(&state.display_handle);
            let surface = Surface {
                output: output.clone(),
                global,
                drm,
                dirty: true,
                busy: false,
            };
            udev.surfaces.insert(crtc, surface);
            state.add_output(output);
        }
        Err(err) => tracing::error!(?err, "failed to set up monitor"),
    }
}

fn disconnect(state: &mut State, crtc: crtc::Handle) {
    let Some(Backend::Udev(udev)) = &mut state.backend else {
        return;
    };
    let Some(surface) = udev.surfaces.remove(&crtc) else {
        return;
    };
    retire_global(state, surface.global.clone());
    state.remove_output(&surface.output);
}

/// Removes a monitor's global in two steps, so that a client binding it right
/// now doesn't get a protocol error (as niri does).
fn retire_global(state: &mut State, global: GlobalId) {
    state.display_handle.disable_global::<State>(global.clone());
    let timer = Timer::from_duration(Duration::from_secs(10));
    let removal = state.loop_handle.insert_source(timer, move |_, _, state| {
        state.display_handle.remove_global::<State>(global.clone());
        TimeoutAction::Drop
    });
    if let Err(err) = removal {
        tracing::warn!(?err, "failed to schedule global removal");
    }
}

/// Renders every monitor that has something new and is ready for it.
pub fn render(state: &mut State) {
    state.with_backend(|state, backend| {
        let Backend::Udev(udev) = backend else {
            return;
        };
        let changed = std::mem::take(&mut state.needs_redraw);
        let active = udev.session.is_active();
        for (&crtc, surface) in &mut udev.surfaces {
            surface.dirty |= changed;
            if active && !surface.busy && surface.dirty {
                render_surface(state, &mut udev.renderer, crtc, surface);
            }
        }
    });
}

fn render_surface(
    state: &mut State,
    renderer: &mut GlesRenderer,
    crtc: crtc::Handle,
    surface: &mut Surface,
) {
    surface.dirty = false;
    let output = surface.output.clone();
    state.finish_captures(renderer, &output);
    let elements = state.elements(renderer, &output, true);
    let queued = surface
        .drm
        .render_frame(renderer, &elements, state.background(), FrameFlags::DEFAULT)
        .map_err(|err| err.to_string())
        .and_then(|frame| {
            if frame.is_empty {
                return Ok(false);
            }
            surface
                .drm
                .queue_frame(())
                .map(|()| true)
                .map_err(|err| err.to_string())
        });

    surface.busy = true;
    match queued {
        Ok(true) => {
            state.lock.rendered(&output);
            state.send_frames(&output);
        }
        // Nothing changed on screen, so no vblank will come.
        Ok(false) => {
            state.lock.rendered(&output);
            wait_a_frame(state, crtc, surface, false);
        }
        // Often transient (e.g. right after resume): try again.
        Err(err) => {
            tracing::warn!(err, "failed to render");
            wait_a_frame(state, crtc, surface, true);
        }
    }
}

/// Stands in for a vblank: after about a frame the monitor is ready again.
fn wait_a_frame(state: &mut State, crtc: crtc::Handle, surface: &mut Surface, retry: bool) {
    let refresh = surface
        .output
        .current_mode()
        .map_or(60_000, |mode| mode.refresh.max(1));
    let timer = Timer::from_duration(Duration::from_secs_f64(1000.0 / refresh as f64));
    let inserted = state.loop_handle.insert_source(timer, move |_, _, state| {
        if let Some(Backend::Udev(udev)) = &mut state.backend
            && let Some(surface) = udev.surfaces.get_mut(&crtc)
        {
            surface.busy = false;
            surface.dirty |= retry;
            let output = surface.output.clone();
            state.send_frames(&output);
        }
        TimeoutAction::Drop
    });
    if inserted.is_err() {
        surface.busy = false;
    }
}
