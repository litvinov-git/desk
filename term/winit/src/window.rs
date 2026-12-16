//! The window and its GL context, between the pty and the terminal.

use std::{ffi::CString, num::NonZeroU32};

use glow::HasContext;
use glutin::{
    config::ConfigTemplateBuilder,
    context::{ContextApi, ContextAttributesBuilder, PossiblyCurrentContext, Version},
    display::{Display, DisplayApiPreference},
    prelude::*,
    surface::{Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface},
};
use term_core::{Renderer, Term};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalSize},
    event::{MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoopProxy},
    keyboard::ModifiersState,
    platform::wayland::WindowAttributesExtWayland,
    raw_window_handle::{HasDisplayHandle, HasWindowHandle},
    window::{Window, WindowId},
};

use crate::{keys, pty};

/// In logical pixels.
const FONT_SIZE: f64 = 19.0;
/// Lines per notch of the wheel.
const WHEEL_LINES: f64 = 3.0;
/// Output taken between two looks at the window's own events.
const BURST: usize = 4 * 1024 * 1024;

/// From the pty's threads.
#[derive(Clone, Copy, Debug)]
pub enum Wake {
    Output,
    Ended,
}

struct State {
    // Dropped in this order: what draws, then what it draws on, then the window under it.
    renderer: Renderer,
    gl: glow::Context,
    context: PossiblyCurrentContext,
    surface: Surface<WindowSurface>,
    window: Window,
    term: Term,
    pty: pty::Pty,
    grid: (u16, u16),
    modifiers: ModifiersState,
    /// Scroll not yet amounting to a line.
    scrolled: f64,
}

pub struct App {
    command: Vec<String>,
    proxy: EventLoopProxy<Wake>,
    state: Option<State>,
    pub error: Option<String>,
}

fn non_zero(size: PhysicalSize<u32>) -> (NonZeroU32, NonZeroU32) {
    let side = |v| NonZeroU32::new(v).unwrap_or(NonZeroU32::MIN);
    (side(size.width), side(size.height))
}

fn grid(size: PhysicalSize<u32>, cell: (u32, u32)) -> (u16, u16) {
    let count = |length: u32, cell: u32| u16::try_from(length / cell).unwrap_or(u16::MAX).max(1);
    (count(size.width, cell.0), count(size.height, cell.1))
}

impl State {
    fn new(events: &ActiveEventLoop, command: &[String], proxy: EventLoopProxy<Wake>) -> Result<Self, String> {
        let text = |e: &dyn std::fmt::Display| e.to_string();
        let attributes = Window::default_attributes()
            .with_title("desk-term")
            .with_name("desk-term", "desk-term")
            .with_inner_size(LogicalSize::new(800.0, 500.0));
        let window = events.create_window(attributes).map_err(|e| text(&e))?;
        let display_handle = window.display_handle().map_err(|e| text(&e))?.as_raw();
        let window_handle = window.window_handle().map_err(|e| text(&e))?.as_raw();
        let (width, height) = non_zero(window.inner_size());

        // SAFETY: the handles are those of the window, which outlives everything made from them.
        let (surface, context, gl) = unsafe {
            let display = Display::new(display_handle, DisplayApiPreference::Egl).map_err(|e| text(&e))?;
            let template = ConfigTemplateBuilder::new().compatible_with_native_window(window_handle).build();
            let config = display.find_configs(template).map_err(|e| text(&e))?.next().ok_or("no GL config")?;
            let attributes = ContextAttributesBuilder::new()
                .with_context_api(ContextApi::Gles(Some(Version::new(3, 0))))
                .build(Some(window_handle));
            let context = display.create_context(&config, &attributes).map_err(|e| text(&e))?;
            let attributes = SurfaceAttributesBuilder::<WindowSurface>::new().build(window_handle, width, height);
            let surface = display.create_window_surface(&config, &attributes).map_err(|e| text(&e))?;
            let context = context.make_current(&surface).map_err(|e| text(&e))?;
            // Frames are paced by the compositor's callbacks; a swap must not wait for a hidden window.
            surface.set_swap_interval(&context, SwapInterval::DontWait).map_err(|e| text(&e))?;
            let gl = glow::Context::from_loader_function(|name| {
                CString::new(name).map_or(std::ptr::null(), |name| display.get_proc_address(&name))
            });
            (surface, context, gl)
        };

        let renderer = Renderer::new(&gl, (FONT_SIZE * window.scale_factor()) as f32)?;
        let (cols, rows) = grid(window.inner_size(), renderer.cell());
        let mut term = Term::new(cols, rows).map_err(|e| text(&e))?;
        term.resize(cols, rows, renderer.cell()).map_err(|e| text(&e))?;
        let pty = pty::Pty::spawn(command, cols, rows, move |ended| {
            let _ = proxy.send_event(if ended { Wake::Ended } else { Wake::Output });
        })
        .map_err(|e| format!("cannot start the program: {e}"))?;
        window.request_redraw();
        Ok(Self {
            renderer,
            gl,
            context,
            surface,
            window,
            term,
            pty,
            grid: (cols, rows),
            modifiers: ModifiersState::empty(),
            scrolled: 0.0,
        })
    }

    /// Fits the grid to the window and the cell, telling the terminal and the program.
    fn fit(&mut self) {
        let cell = self.renderer.cell();
        let (cols, rows) = grid(self.window.inner_size(), cell);
        if let Err(error) = self.term.resize(cols, rows, cell) {
            eprintln!("desk-term: resize: {error}");
        } else if self.grid != (cols, rows) {
            self.grid = (cols, rows);
            self.pty.resize(cols, rows);
        }
        self.window.request_redraw();
    }

    /// Takes the waiting output; whether some is left.
    fn read(&mut self) -> bool {
        let mut taken = 0;
        while taken < BURST {
            let Ok(bytes) = self.pty.output.try_recv() else { break };
            taken += bytes.len().max(pty::CHUNK / 16);
            let out = self.term.feed(&bytes);
            self.pty.write(out.reply);
            if let Some(title) = out.title {
                self.window.set_title(&title);
            }
        }
        if taken > 0 {
            self.window.request_redraw();
        }
        taken >= BURST
    }

    fn draw(&mut self) -> Result<(), String> {
        let size = self.window.inner_size();
        // SAFETY: the one context of this thread is current.
        unsafe { self.gl.viewport(0, 0, size.width as i32, size.height as i32) };
        self.renderer.draw(&self.gl, &mut self.term, (size.width, size.height)).map_err(|e| e.to_string())?;
        self.window.pre_present_notify();
        self.surface.swap_buffers(&self.context).map_err(|e| e.to_string())
    }
}

impl App {
    pub fn new(command: Vec<String>, proxy: EventLoopProxy<Wake>) -> Self {
        Self { command, proxy, state: None, error: None }
    }

    fn fail(&mut self, events: &ActiveEventLoop, error: String) {
        self.error = Some(error);
        events.exit();
    }
}

impl ApplicationHandler<Wake> for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.state.is_none() {
            match State::new(events, &self.command, self.proxy.clone()) {
                Ok(state) => self.state = Some(state),
                Err(error) => self.fail(events, error),
            }
        }
    }

    fn user_event(&mut self, events: &ActiveEventLoop, wake: Wake) {
        let Some(state) = &mut self.state else { return };
        let more = state.read();
        match wake {
            Wake::Ended => events.exit(),
            Wake::Output if more => {
                let _ = self.proxy.send_event(Wake::Output);
            }
            Wake::Output => {}
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(state) = &mut self.state else { return };
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Resized(size) => {
                let (width, height) = non_zero(size);
                state.surface.resize(&state.context, width, height);
                state.fit();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                state.renderer.set_font_size((FONT_SIZE * scale_factor) as f32);
                state.fit();
            }
            WindowEvent::ModifiersChanged(modifiers) => state.modifiers = modifiers.state(),
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => {
                if let Some(event) = keys::event(&event, state.modifiers) {
                    let bytes = state.term.key(&event);
                    if !bytes.is_empty() {
                        state.pty.write(bytes);
                        state.window.request_redraw();
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                state.scrolled += match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y) * WHEEL_LINES,
                    MouseScrollDelta::PixelDelta(p) => p.y / f64::from(state.renderer.cell().1),
                };
                let lines = state.scrolled.trunc();
                state.scrolled -= lines;
                if lines != 0.0 {
                    state.term.scroll(-lines as isize);
                    state.window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = state.draw() {
                    self.fail(events, error);
                }
            }
            _ => {}
        }
    }
}
