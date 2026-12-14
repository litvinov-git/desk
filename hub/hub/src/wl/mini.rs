//! The mini hub's surfaces, on the layer of launchers (`Top`), mapped all the time: the card, and under it a sheet over
//! the whole output that dims what is there and that a click outside the card lands on. Put away, both are a transparent
//! pixel that takes no input. Brought up, the card is its full size and takes the keyboard for itself.

use std::{
    os::unix::net::UnixDatagram,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use deskkit::actions::Action;
use egui::{Color32, Event};
use glutin::{prelude::*, surface::SwapInterval};
use smithay_client_toolkit::{
    compositor::Region,
    reexports::{
        client::protocol::{wl_output, wl_shm, wl_surface},
        protocols::wp::viewporter::client::wp_viewport::WpViewport,
    },
    seat::pointer::{PointerEvent, PointerEventKind},
    shell::{
        WaylandSurface,
        wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerSurface},
    },
    shm::slot::{Buffer, SlotPool},
};

use super::{App, Frame, Surf, clear_to, pointer_event, resize};
use crate::{
    mini::{self, Ask},
    ui::{Hub, Start},
};

const NAMESPACE: &str = "hub-mini";
const CATCHER: &str = "hub-mini-outside";
/// How long after it is put away the keyboard coming to the hub counts as the mini hub giving it back.
const GIVEN_BACK: Duration = Duration::from_millis(500);
/// How long the screen is given to lose the card before it is pictured.
const BEFORE_SCREENSHOT: Duration = Duration::from_millis(200);
/// The room left around the card on a screen it does not fit.
const AROUND: f32 = 32.0;

pub(super) struct Mini {
    pub(super) hub: Hub,
    pub(super) ctx: egui::Context,
    pub(super) events: Vec<Event>,
    scrolling: fastframe_scroll::Scrolling,
    painter: Option<egui_glow::Painter>,
    card: Option<Surf>,
    catcher: Option<Catcher>,
    shown: bool,
    /// The keyboard is on the card.
    pub(super) focused: bool,
    /// Just brought up: its first pass takes no input, so that the search has the keyboard for what was typed.
    fresh: bool,
    /// The hub had the keyboard when it was brought up.
    took: bool,
    put_away: Option<Instant>,
}

/// The sheet under the card: a pixel stretched over the output, dark while the card is up and else transparent.
struct Catcher {
    viewport: WpViewport,
    layer: LayerSurface,
    /// Never drawn again, so each may be attached whether the compositor has given it back or not.
    clear: Buffer,
    dim: Buffer,
    /// Keeps the buffers' memory.
    _pool: SlotPool,
    size: Option<(u32, u32)>,
}

impl Drop for Catcher {
    fn drop(&mut self) {
        self.viewport.destroy();
    }
}

impl Mini {
    pub(super) fn new(ctx: egui::Context) -> Self {
        let mut hub = Hub::mini(&ctx);
        hub.go_live(&ctx);
        Self {
            hub,
            ctx,
            events: Vec::new(),
            scrolling: Default::default(),
            painter: None,
            card: None,
            catcher: None,
            shown: false,
            focused: false,
            fresh: false,
            took: false,
            put_away: None,
        }
    }

    pub(super) fn surface(&self) -> Option<&Surf> {
        self.card.as_ref()
    }

    pub(super) fn dirty(&mut self) {
        if let Some(card) = self.card.as_mut().filter(|_| self.shown) {
            card.dirty = true;
        }
    }

    /// Whether the keyboard now coming to the hub is the one the card took from it; asked once.
    pub(super) fn gives_back(&mut self) -> bool {
        std::mem::take(&mut self.took) && self.put_away.is_some_and(|at| at.elapsed() < GIVEN_BACK)
    }

    fn is_card(&self, surface: &wl_surface::WlSurface) -> bool {
        self.card.as_ref().is_some_and(|c| c.layer.wl_surface() == surface)
    }
}

/// A buffer of one pixel of `color`.
fn pixel(pool: &mut SlotPool, color: Color32) -> Option<Buffer> {
    let (buffer, canvas) = pool.create_buffer(1, 1, 4, wl_shm::Format::Argb8888).ok()?;
    // Argb8888 is premultiplied, as egui's colours are, and little-endian: blue first.
    let [r, g, b, a] = color.to_array();
    canvas[..4].copy_from_slice(&[b, g, r, a]);
    Some(buffer)
}

/// The card's size on an output of `room` logical pixels, at the UI's `zoom`: that of `deskkit::mini` in points,
/// each side cut to what fits.
fn card_size(room: Option<(i32, i32)>, zoom: f32) -> (u32, u32) {
    let size = deskkit::mini::SIZE * zoom;
    let size = room.map_or(size, |(w, h)| size.min(egui::vec2(w as f32, h as f32) - egui::Vec2::splat(AROUND)));
    (size.x.round().max(1.0) as u32, size.y.round().max(1.0) as u32)
}

impl App {
    /// The size the card is to be on `output`, or on whichever the compositor picks.
    fn mini_size(&self, output: Option<&wl_output::WlOutput>) -> (u32, u32) {
        let room = |o: &wl_output::WlOutput| self.output_state.info(o).and_then(|i| i.logical_size);
        let smallest = || self.output_state.outputs().filter_map(|o| room(&o)).min_by_key(|r| r.0.min(r.1));
        card_size(output.map_or_else(smallest, room), self.zoom)
    }

    /// Makes the surfaces on `output` (`None`: the compositor picks), brought up if `shown`.
    pub(super) fn create_mini(&mut self, output: Option<wl_output::WlOutput>, shown: bool) {
        self.mini.card = None;
        self.mini.catcher = None;
        let qh = self.queue_handle.clone();
        // The sheet first: of two surfaces on a layer the later is on top.
        if let Some(viewporter) = &self.viewporter
            && let Ok(mut pool) = SlotPool::new(8, &self.shm)
            && let Some(clear) = pixel(&mut pool, Color32::TRANSPARENT)
            && let Some(dim) = pixel(&mut pool, deskkit::mini::DIM)
        {
            let surface = self.compositor.create_surface(&qh);
            let viewport = viewporter.get_viewport(&surface, &qh, ());
            let layer = self.layer_shell.create_layer_surface(&qh, surface, Layer::Top, Some(CATCHER), output.as_ref());
            layer.set_anchor(Anchor::all());
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.set_size(0, 0);
            self.set_input(&layer, false);
            layer.commit();
            self.mini.catcher = Some(Catcher { viewport, layer, clear, dim, _pool: pool, size: None });
        }
        let surface = self.compositor.create_surface(&qh);
        let layer = self.layer_shell.create_layer_surface(&qh, surface, Layer::Top, Some(NAMESPACE), output.as_ref());
        self.mini.shown = shown;
        self.mini.card = Some(Surf { layer, output, size: (0, 0), scale: 1, egl: None, dirty: false, asked: false });
        self.set_card(shown);
    }

    /// The whole surface takes the pointer, or none of it.
    fn set_input(&self, layer: &LayerSurface, takes: bool) {
        if takes {
            layer.wl_surface().set_input_region(None);
        } else if let Ok(none) = Region::new(&self.compositor) {
            layer.wl_surface().set_input_region(Some(none.wl_region()));
        }
    }

    /// A new zoom: a card that is up takes its new size.
    pub(super) fn mini_zoomed(&mut self) {
        if self.mini.shown {
            self.set_card(true);
        }
    }

    /// Asks for the card's size, keyboard and input as it is brought up or put away, and commits.
    fn set_card(&mut self, shown: bool) {
        let Some(card) = &self.mini.card else { return };
        let (w, h) = if shown { self.mini_size(card.output.as_ref()) } else { (1, 1) };
        card.layer.set_size(w, h);
        let keyboard = if shown { KeyboardInteractivity::Exclusive } else { KeyboardInteractivity::None };
        card.layer.set_keyboard_interactivity(keyboard);
        self.set_input(&card.layer, shown);
        card.layer.commit();
        self.set_catcher(shown);
    }

    fn set_catcher(&mut self, shown: bool) {
        let Some(catcher) = &self.mini.catcher else { return };
        // Nothing may be attached before the first configure.
        let Some((w, h)) = catcher.size else { return };
        let (w, h) = if shown { (w, h) } else { (1, 1) };
        catcher.viewport.set_destination(w.max(1) as i32, h.max(1) as i32);
        self.set_input(&catcher.layer, shown);
        let surface = catcher.layer.wl_surface();
        let buffer = if shown { &catcher.dim } else { &catcher.clear };
        // Not `attach_to`: it refuses a buffer the compositor still holds, and the other one would stay up.
        surface.attach(Some(buffer.wl_buffer()), 0, 0);
        surface.damage_buffer(0, 0, 1, 1);
        surface.commit();
    }

    /// Reads what `hub mini` sent.
    pub(super) fn asked(&mut self, socket: &UnixDatagram) {
        let mut bytes = [0; mini::LONGEST];
        // Never more than a few at a time: a flood must not hold the loop.
        for _ in 0..16 {
            let Ok(n) = socket.recv(&mut bytes) else { break };
            if let Some(ask) = mini::parse(&bytes[..n]) {
                self.summon(ask);
            }
        }
    }

    fn summon(&mut self, ask: Ask) {
        let token = ask.token;
        let activate = |app: &Self| {
            if let (Some(activation), Some(token), Some(card)) = (&app.activation, &token, &app.mini.card) {
                activation.activate(token.clone(), card.layer.wl_surface());
            }
        };
        // One view at a time: with the full hub in use, what is asked for is shown in it.
        if !self.mini.shown && self.keyboard_focus {
            let full = self.surfaces.get(self.active);
            if let (Some(activation), Some(token), Some(full)) = (&self.activation, &token, full) {
                activation.activate(token.clone(), full.layer.wl_surface());
            }
            if let Some(pane) = ask.pane.filter(|&pane| pane != self.hub.pane()) {
                self.hub.switch(pane);
                self.dirty_all();
            }
            return;
        }
        if self.mini.shown {
            // The compositor holds what is typed until the token is shown.
            activate(self);
            match ask.pane {
                Some(pane) if pane != self.mini.hub.pane() => {
                    self.mini.hub.switch(pane);
                    self.mini.dirty();
                }
                _ => self.put_away(),
            }
            return;
        }
        self.mini.took = self.keyboard_focus;
        self.mini.fresh = true;
        self.mini.events.clear();
        self.mini.hub.summoned(ask.pane.unwrap_or_default());
        self.mini.shown = true;
        // On the monitor that has the focus: this compositor says which; another one picks for a new surface, which is
        // only needed where there is more than one.
        let named = mini::focused_monitor().and_then(|name| {
            self.output_state
                .outputs()
                .find(|o| self.output_state.info(o).is_some_and(|i| i.name.as_deref() == Some(&name)))
        });
        let card = self.mini.card.as_ref();
        let elsewhere = match &named {
            Some(output) => card.is_none_or(|c| c.output.as_ref() != Some(output)),
            None => card.is_none() || self.output_state.outputs().count() > 1,
        };
        if elsewhere {
            self.create_mini(named, true);
        } else {
            self.set_card(true);
        }
        // After the card has asked for the keyboard: the compositor types to whichever of ours has it.
        activate(self);
    }

    /// Closes the card: a transparent pixel that takes nothing, its tool closed.
    pub(super) fn put_away(&mut self) {
        if !self.mini.shown {
            return;
        }
        self.mini.shown = false;
        self.mini.focused = false;
        self.mini.put_away = Some(Instant::now());
        self.mini.events.clear();
        self.mini.hub.dismissed();
        if let Some(card) = self.mini.card.as_mut().filter(|c| c.egl.is_some()) {
            card.size = (1, 1);
            resize(&self.display, &self.config, self.gl.as_ref(), card);
        }
        // The new state goes with the transparent pixel's commit.
        let Some(card) = &self.mini.card else { return };
        card.layer.set_size(1, 1);
        card.layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        self.set_input(&card.layer, false);
        if card.egl.is_some() {
            self.draw_mini();
        } else {
            card.layer.commit();
        }
        self.set_catcher(false);
    }

    fn draw_mini(&mut self) {
        let Some(card) = self.mini.card.as_mut() else { return };
        card.dirty = false;
        let (size, scale) = (card.size, card.scale.max(1));
        if card.egl.is_none() || size.0 == 0 || size.1 == 0 {
            return;
        }
        if self.gl.is_none() && !self.init_gl_for(true, 0) {
            return;
        }
        let shown = self.mini.shown;
        let (Some(gl), Some(egl)) = (self.gl.as_mut(), self.mini.card.as_ref().and_then(|c| c.egl.as_ref())) else {
            return;
        };
        if gl.context.make_current(egl).is_err() {
            return;
        }
        let _ = egl.set_swap_interval(&gl.context, SwapInterval::DontWait);
        // Safety: the context is current on this thread.
        unsafe { clear_to(&gl.glow, [0.0; 4]) };
        if !shown {
            if let Err(err) = egl.swap_buffers(&gl.context) {
                eprintln!("hub: swap failed: {err}");
            }
            return;
        }
        if self.mini.painter.is_none() {
            match egui_glow::Painter::new(gl.glow.clone(), "", None, false) {
                Ok(painter) => self.mini.painter = Some(painter),
                Err(err) => return eprintln!("hub: painter: {err}"),
            }
        }
        let Some(painter) = self.mini.painter.as_mut() else { return };
        let fresh = std::mem::take(&mut self.mini.fresh);
        let frame = Frame {
            size,
            scale,
            events: if fresh { Vec::new() } else { std::mem::take(&mut self.mini.events) },
            focused: true,
            time: self.started.elapsed().as_secs_f64(),
            max_texture_side: painter.max_texture_side(),
        };
        let ctx = self.mini.ctx.clone();
        let zoom = ctx.zoom_factor();
        self.in_pass.store(true, Ordering::Relaxed);
        let mut output = frame.run(&ctx, &mut self.mini.hub, &mut self.mini.scrolling);
        self.in_pass.store(false, Ordering::Relaxed);
        let primitives = ctx.tessellate(std::mem::take(&mut output.shapes), output.pixels_per_point);
        let px = [size.0 * scale as u32, size.1 * scale as u32];
        painter.paint_and_update_textures(px, output.pixels_per_point, &primitives, &mut output.textures_delta);
        if let Err(err) = egl.swap_buffers(&gl.context) {
            eprintln!("hub: swap failed: {err}");
        }
        self.after_pass(&ctx, zoom, &output);
        self.cursor_of(&output);
        // The card is on its way to the screen: now what it was drawn without is read.
        if self.mini.hub.due() {
            let _ = self.conn.flush();
        }
        if self.mini.hub.refresh() || fresh {
            self.repaint_at = Some(Instant::now());
        }
    }

    /// Draws the card if it changed, and does what it asked for.
    pub(super) fn step_mini(&mut self, now: Instant) {
        self.share_clipboard();
        if self.mini.card.as_ref().is_some_and(|c| c.dirty) {
            self.draw_mini();
        }
        if let Some(start) = self.mini.hub.take_launch() {
            self.put_away();
            if matches!(start, Start::System(Action::Screen)) {
                self.delayed = Some((now + BEFORE_SCREENSHOT, start));
            } else {
                start.launch();
            }
            self.dirty_all();
        }
        if self.mini.hub.take_close() {
            self.put_away();
        }
        if self.delayed.as_ref().is_some_and(|d| now >= d.0)
            && let Some((_, start)) = self.delayed.take()
        {
            start.launch();
        }
        self.share_clipboard();
    }

    fn share_clipboard(&mut self) {
        let mini = self.mini.shown && self.mini.hub.borrow_clipboard(&mut self.hub);
        if mini || self.hub.borrow_clipboard(&mut self.mini.hub) {
            // Both are drawn anew with what they now have.
            self.repaint_at = Some(Instant::now());
        }
    }

    pub(super) fn tick_mini(&mut self) {
        if !self.mini.shown {
            return self.mini.hub.read_unseen();
        }
        if self.mini.hub.tick(false) {
            self.mini.dirty();
        }
        if !self.mini.hub.sample_due() {
            return;
        }
        let Some(card) = self.mini.card.as_mut().filter(|c| c.egl.is_some() && !c.asked) else { return };
        card.asked = true;
        let surface = card.layer.wl_surface();
        surface.frame(&self.queue_handle, surface.clone());
        surface.commit();
    }

    /// A frame callback; says whether it was the card's.
    pub(super) fn mini_frame(&mut self, surface: &wl_surface::WlSurface) -> bool {
        if !self.mini.is_card(surface) {
            return false;
        }
        if let Some(card) = &mut self.mini.card {
            card.asked = false;
        }
        if self.mini.shown && self.mini.hub.tick(true) {
            self.mini.dirty();
        }
        true
    }

    /// A configure; says whether it was for one of these surfaces.
    pub(super) fn mini_configure(&mut self, layer: &LayerSurface, size: (u32, u32)) -> bool {
        if let Some(catcher) = self.mini.catcher.as_mut().filter(|c| c.layer == *layer) {
            catcher.size = Some(size);
            self.set_catcher(self.mini.shown);
            return true;
        }
        let shown = self.mini.shown;
        let Some(card) = self.mini.card.as_mut().filter(|c| c.layer == *layer) else { return false };
        // One asked for while it was put away, overtaken since.
        if shown && size.0 <= 1 {
            return true;
        }
        card.size = if shown { size } else { (1, 1) };
        resize(&self.display, &self.config, self.gl.as_ref(), card);
        // Drawn even when put away: that is what maps it.
        card.dirty = true;
        true
    }

    pub(super) fn mini_scale(&mut self, surface: &wl_surface::WlSurface, factor: i32) {
        if !self.mini.is_card(surface) {
            return;
        }
        if let Some(card) = &mut self.mini.card {
            card.scale = factor.max(1);
            if card.size.0 > 0 {
                resize(&self.display, &self.config, self.gl.as_ref(), card);
            }
        }
    }

    pub(super) fn mini_enter(&mut self, surface: &wl_surface::WlSurface) -> bool {
        if !self.mini.is_card(surface) {
            return false;
        }
        self.mini.focused = true;
        self.mini.events.push(Event::WindowFocused(true));
        self.mini.dirty();
        true
    }

    pub(super) fn mini_leave(&mut self, surface: &wl_surface::WlSurface) -> bool {
        if !self.mini.is_card(surface) {
            return false;
        }
        // Taken from it (the lock, another launcher): it goes away. Not for the leave of its own putting away.
        if std::mem::take(&mut self.mini.focused) {
            self.put_away();
        }
        true
    }

    /// The pointer over one of these surfaces; says whether it was.
    pub(super) fn mini_pointer(&mut self, event: &PointerEvent) -> bool {
        let enter = matches!(event.kind, PointerEventKind::Enter { .. });
        if self.mini.catcher.as_ref().is_some_and(|c| c.layer.wl_surface() == &event.surface) {
            if enter {
                self.cursor = smithay_client_toolkit::seat::pointer::CursorIcon::Default;
                self.show_cursor();
            }
            if matches!(event.kind, PointerEventKind::Press { .. }) {
                self.put_away();
            }
            return true;
        }
        if !self.mini.is_card(&event.surface) {
            return false;
        }
        if enter {
            self.mini.hub.pointer_entered();
            self.show_cursor();
        }
        self.mini.events.extend(pointer_event(event, self.modifiers));
        self.mini.dirty();
        true
    }

    /// The monitor the surfaces were on is gone; they are made again when next asked for.
    pub(super) fn mini_output_gone(&mut self, output: &wl_output::WlOutput) {
        if self.mini.card.as_ref().is_some_and(|c| c.output.as_ref() == Some(output)) {
            self.drop_mini();
        }
    }

    pub(super) fn mini_closed(&mut self, layer: &LayerSurface) {
        let card = self.mini.card.as_ref().is_some_and(|c| c.layer == *layer);
        if card || self.mini.catcher.as_ref().is_some_and(|c| c.layer == *layer) {
            self.drop_mini();
        }
    }

    fn drop_mini(&mut self) {
        if self.mini.shown {
            self.mini.hub.dismissed();
        }
        self.mini.shown = false;
        self.mini.focused = false;
        self.mini.card = None;
        self.mini.catcher = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_fits_the_screen() {
        assert_eq!(card_size(None, 1.0), (760, 580));
        assert_eq!(card_size(Some((2560, 1440)), 1.0), (760, 580));
        assert_eq!(card_size(Some((412, 900)), 1.0), (380, 580));
        // Zoomed, it has the same room in points, until the screen ends.
        assert_eq!(card_size(Some((1920, 1080)), 1.2), (912, 696));
        assert_eq!(card_size(Some((1920, 1080)), 2.0), (1520, 1048));
    }
}
