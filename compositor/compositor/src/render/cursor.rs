//! The pointer image and the drag-and-drop icon.

use std::{collections::HashMap, time::Instant};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            element::{
                Kind,
                memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
            },
            gles::GlesRenderer,
        },
    },
    input::pointer::{CursorIcon, CursorImageStatus, CursorImageSurfaceData},
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{IsAlive, Logical, Point, Transform},
    wayland::compositor::{SurfaceAttributes, with_states},
};

use super::{Element, surface_tree};
use crate::{model::layout::Rect, state::State};

type Themed = Option<(MemoryRenderBuffer, Point<i32, Logical>)>;

pub struct Cursor {
    pub status: CursorImageStatus,
    /// Out of the way until the mouse is used again.
    hidden: bool,
    last_used: Instant,
    idle_timer: bool,
    /// Icon following the pointer during drag-and-drop, with its offset.
    pub dnd_icon: Option<(WlSurface, Point<i32, Logical>)>,
    theme: xcursor::CursorTheme,
    size: u32,
    /// Named cursors, loaded on demand.
    loaded: HashMap<CursorIcon, Themed>,
}

impl Cursor {
    pub fn new(size: u32) -> Self {
        let theme = std::env::var("XCURSOR_THEME").unwrap_or_else(|_| "default".into());
        Self {
            status: CursorImageStatus::default_named(),
            hidden: false,
            last_used: Instant::now(),
            idle_timer: false,
            dnd_icon: None,
            theme: xcursor::CursorTheme::load(&theme),
            size,
            loaded: HashMap::new(),
        }
    }

    fn themed(&mut self, icon: CursorIcon) -> Themed {
        let (theme, size) = (&self.theme, self.size);
        self.loaded
            .entry(icon)
            .or_insert_with(|| load(theme, icon, size))
            .clone()
    }

    /// The surfaces drawn at the pointer.
    pub fn surfaces(&self) -> impl Iterator<Item = &WlSurface> {
        let cursor = match &self.status {
            CursorImageStatus::Surface(surface) => Some(surface),
            _ => None,
        };
        cursor
            .into_iter()
            .chain(self.dnd_icon.as_ref().map(|(surface, _)| surface))
    }

    /// Clients move their cursor and drag images through the buffer offset.
    pub fn commit(&mut self, surface: &WlSurface) {
        if !self.surfaces().any(|s| s == surface) {
            return;
        }
        let delta = with_states(surface, |states| {
            let delta = states
                .cached_state
                .get::<SurfaceAttributes>()
                .current()
                .buffer_delta
                .take()?;
            if let Some(data) = states.data_map.get::<CursorImageSurfaceData>()
                && let Ok(mut data) = data.lock()
            {
                data.hotspot -= delta;
            }
            Some(delta)
        });
        if let Some((icon, offset)) = &mut self.dnd_icon
            && icon == surface
        {
            *offset += delta.unwrap_or_default();
        }
    }
}

fn load(theme: &xcursor::CursorTheme, icon: CursorIcon, size: u32) -> Themed {
    let path = std::iter::once(icon.name())
        .chain(icon.alt_names().iter().copied())
        .chain(["default", "left_ptr"])
        .find_map(|name| theme.load_icon(name))?;
    let images = xcursor::parser::parse_xcursor(&std::fs::read(path).ok()?)?;
    // The first frame of the closest size; animations are not played.
    let image = images
        .iter()
        .min_by_key(|image| image.size.abs_diff(size))?;
    let buffer = MemoryRenderBuffer::from_slice(
        &image.pixels_rgba,
        Fourcc::Abgr8888,
        (image.width as i32, image.height as i32),
        1,
        Transform::Normal,
        None,
    );
    Some((buffer, (image.xhot as i32, image.yhot as i32).into()))
}

impl State {
    /// Shows the cursor and restarts its idle time.
    pub fn pointer_used(&mut self) {
        self.cursor.last_used = Instant::now();
        if std::mem::take(&mut self.cursor.hidden) {
            self.needs_redraw = true;
        }
        let Some(after) = self.config.cursor.hide_after else {
            return;
        };
        if self.cursor.idle_timer {
            return;
        }
        // One timer, which sleeps again if the mouse was used meanwhile.
        let timer = Timer::from_duration(after);
        let inserted = self.loop_handle.insert_source(timer, move |_, _, state| {
            match after.checked_sub(state.cursor.last_used.elapsed()) {
                Some(left) if !left.is_zero() => TimeoutAction::ToDuration(left),
                _ => {
                    state.cursor.idle_timer = false;
                    state.hide_cursor();
                    TimeoutAction::Drop
                }
            }
        });
        self.cursor.idle_timer = inserted.is_ok();
    }

    pub fn hide_cursor(&mut self) {
        if !std::mem::replace(&mut self.cursor.hidden, true) {
            self.needs_redraw = true;
        }
    }

    pub(super) fn cursor_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        screen: Rect,
        elements: &mut Vec<Element>,
    ) {
        let location = self.pointer.current_location();
        if !screen.to_f64().contains(location) {
            return;
        }
        let position = (location - screen.loc.to_f64()).to_i32_round::<i32>();

        if matches!(&self.cursor.status, CursorImageStatus::Surface(s) if !s.alive()) {
            self.cursor.status = CursorImageStatus::default_named();
        }
        let status = match self.cursor.hidden {
            true => CursorImageStatus::Hidden,
            false => self.cursor.status.clone(),
        };
        match status {
            CursorImageStatus::Hidden => {}
            CursorImageStatus::Surface(surface) => {
                let hotspot = with_states(&surface, |states| {
                    states
                        .data_map
                        .get::<CursorImageSurfaceData>()
                        .and_then(|data| data.lock().ok().map(|data| data.hotspot))
                        .unwrap_or_default()
                });
                elements.extend(surface_tree::<Element>(
                    renderer,
                    &surface,
                    position - hotspot,
                    Kind::Cursor,
                ));
            }
            CursorImageStatus::Named(icon) => {
                if let Some((buffer, hotspot)) = self.cursor.themed(icon) {
                    match MemoryRenderBufferRenderElement::from_buffer(
                        renderer,
                        (position - hotspot).to_f64().to_physical(1.0),
                        &buffer,
                        None,
                        None,
                        None,
                        Kind::Cursor,
                    ) {
                        Ok(element) => elements.push(Element::Memory(element)),
                        Err(err) => tracing::warn!(?err, "failed to draw cursor"),
                    }
                }
            }
        }

        if let Some((icon, offset)) = self.cursor.dnd_icon.as_ref().filter(|(s, _)| s.alive()) {
            elements.extend(surface_tree::<Element>(
                renderer,
                icon,
                position + *offset,
                Kind::Unspecified,
            ));
        }
    }
}
