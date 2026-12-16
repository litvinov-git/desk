//! What all the windows draw with: one GL context, and a renderer for each font size in use. It needs
//! no window, so a server has it ready before the first is asked for.

use std::ffi::CString;

use glutin::{
    api::egl::{config::Config, context::PossiblyCurrentContext, display::Display, surface::Surface},
    config::ConfigTemplateBuilder,
    context::{ContextApi, ContextAttributesBuilder, Version},
    prelude::*,
    surface::{SurfaceAttributesBuilder, SwapInterval, WindowSurface},
};
use term_core::{Renderer, Term};
use winit::raw_window_handle::{RawDisplayHandle, RawWindowHandle};

/// In logical pixels, as a window starts.
const FONT_SIZE: f64 = 19.0;
const SMALLEST: f64 = 6.0;
const LARGEST: f64 = 72.0;

/// The zoom, in logical pixels added to the font, after a step; 0 goes back to the start.
pub fn zoomed(zoom: i32, step: i32) -> i32 {
    let limit = |size: f64| (size - FONT_SIZE) as i32;
    if step == 0 { 0 } else { (zoom + step).clamp(limit(SMALLEST), limit(LARGEST)) }
}

/// The font's size in pixels.
pub fn font_size(scale: f64, zoom: i32) -> f32 {
    ((FONT_SIZE + f64::from(zoom)) * scale) as f32
}

struct Cached {
    /// In pixels.
    size: f32,
    /// Made for a zoomed window, so dropped when none is left at its size.
    zoomed: bool,
    renderer: Renderer,
}

pub struct Gpu {
    /// By the size in pixels: windows of one font size share their glyphs.
    renderers: Vec<Cached>,
    pub gl: glow::Context,
    context: PossiblyCurrentContext,
    config: Config,
    display: Display,
}

fn text(error: glutin::error::Error) -> String {
    error.to_string()
}

impl Gpu {
    /// # Safety
    /// The display must outlive this.
    pub unsafe fn new(display: RawDisplayHandle) -> Result<Self, String> {
        // SAFETY: the caller keeps the display, and no window's handle is used here.
        let (display, config, context) = unsafe {
            let display = Display::new(display).map_err(text)?;
            let template = ConfigTemplateBuilder::new().build();
            let config = display.find_configs(template).map_err(text)?.next().ok_or("no GL config")?;
            let attributes = ContextAttributesBuilder::new()
                .with_context_api(ContextApi::Gles(Some(Version::new(3, 0))))
                .build(None);
            let context = display.create_context(&config, &attributes).map_err(text)?;
            (display, config, context.make_current_surfaceless().map_err(text)?)
        };
        // SAFETY: the context is current on this thread, the only one that draws.
        let gl = unsafe {
            glow::Context::from_loader_function(|name| {
                CString::new(name).map_or(std::ptr::null(), |name| display.get_proc_address(&name))
            })
        };
        Ok(Self { renderers: Vec::new(), gl, context, config, display })
    }

    /// The renderer for a window of this scale and zoom, made if it is the first of its size.
    pub fn renderer(&mut self, scale: f64, zoom: i32) -> Result<&mut Renderer, String> {
        let at = self.at(scale, zoom)?;
        Ok(&mut self.renderers[at].renderer)
    }

    fn at(&mut self, scale: f64, zoom: i32) -> Result<usize, String> {
        let size = font_size(scale, zoom);
        if let Some(at) = self.renderers.iter().position(|r| r.size == size) {
            return Ok(at);
        }
        let renderer = Renderer::new(&self.gl, size)?;
        self.renderers.push(Cached { size, zoomed: zoom != 0, renderer });
        Ok(self.renderers.len() - 1)
    }

    /// Drops the renderers that zooming made and no window uses now.
    pub fn keep(&mut self, used: &[f32]) {
        let unused = |r: &mut Cached| r.zoomed && !used.contains(&r.size);
        for gone in self.renderers.extract_if(.., unused) {
            gone.renderer.delete(&self.gl);
        }
    }

    /// Draws a terminal on the current surface, which is `size` pixels.
    pub fn draw(&mut self, scale: f64, zoom: i32, term: &mut Term, size: (u32, u32)) -> Result<(), String> {
        let at = self.at(scale, zoom)?;
        self.renderers[at].renderer.draw(&self.gl, term, size).map_err(|e| e.to_string())
    }

    /// A surface on a window, current from here on.
    ///
    /// # Safety
    /// The window must outlive the surface.
    pub unsafe fn surface(
        &self,
        window: RawWindowHandle,
        width: std::num::NonZeroU32,
        height: std::num::NonZeroU32,
    ) -> Result<Surface<WindowSurface>, String> {
        let attributes = SurfaceAttributesBuilder::<WindowSurface>::new().build(window, width, height);
        // SAFETY: the caller keeps the window.
        let surface = unsafe { self.display.create_window_surface(&self.config, &attributes) }.map_err(text)?;
        self.draw_on(&surface)?;
        // Frames are paced by the compositor's callbacks; a swap must not wait for a hidden window.
        surface.set_swap_interval(&self.context, SwapInterval::DontWait).map_err(text)?;
        Ok(surface)
    }

    pub fn draw_on(&self, surface: &Surface<WindowSurface>) -> Result<(), String> {
        self.context.make_current(surface).map_err(text)
    }

    /// Lets go of the current surface, before its window is destroyed.
    pub fn release(&self) -> Result<(), String> {
        self.context.make_current_surfaceless().map_err(text)
    }

    pub fn resize(&self, surface: &Surface<WindowSurface>, width: std::num::NonZeroU32, height: std::num::NonZeroU32) {
        surface.resize(&self.context, width, height);
    }

    pub fn present(&self, surface: &Surface<WindowSurface>) -> Result<(), String> {
        surface.swap_buffers(&self.context).map_err(text)
    }
}
