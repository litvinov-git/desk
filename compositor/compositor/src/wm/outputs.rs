//! Monitors.

use smithay::{
    desktop::{LayerSurface, WindowSurfaceType, layer_map_for_output},
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Transform},
};

use super::api::rotation_transform;
use crate::{api::Event, backend::Backend, model::layout::Rect, state::State};

pub fn center(rect: Rect) -> Point<f64, Logical> {
    rect.loc.to_f64() + Point::from((rect.size.w as f64 / 2.0, rect.size.h as f64 / 2.0))
}

impl State {
    pub fn output_rect(&self, output: &Output) -> Rect {
        let size = output
            .current_mode()
            .map(|mode| output.current_transform().transform_size(mode.size))
            .unwrap_or_default()
            .to_f64()
            .to_logical(output.current_scale().fractional_scale())
            .to_i32_round();
        Rect::new(output.current_location(), size)
    }

    /// The part of a monitor not reserved by panels.
    pub fn usable_area(&self, output: &Output) -> Rect {
        let mut area = layer_map_for_output(output).non_exclusive_zone();
        area.loc += output.current_location();
        area
    }

    pub fn active_output(&self) -> Option<&Output> {
        self.outputs.get(self.workspaces.active)
    }

    pub fn monitor_at(&self, point: Point<f64, Logical>) -> Option<usize> {
        self.outputs
            .iter()
            .position(|o| self.output_rect(o).to_f64().contains(point))
    }

    /// The monitor and layer-shell surface a surface belongs to.
    pub fn layer_of(
        &self,
        surface: &WlSurface,
        kind: WindowSurfaceType,
    ) -> Option<(Output, LayerSurface)> {
        self.outputs.iter().find_map(|output| {
            let layer = layer_map_for_output(output)
                .layer_for_surface(surface, kind)?
                .clone();
            Some((output.clone(), layer))
        })
    }

    pub fn add_output(&mut self, output: Output) {
        let preferred = self.remembered_outputs.get(&output.name()).copied();
        self.outputs.push(output);
        self.workspaces.add_monitor(preferred);
        let output = &self.outputs[self.outputs.len() - 1];
        self.events.push(Event::MonitorAdded {
            name: output.name(),
        });
        self.apply_rotation(&output.clone());
        self.place_outputs();
    }

    /// Sets a monitor's transform from the one asked for.
    pub fn apply_rotation(&self, output: &Output) {
        // The nested backend's window is upside down to begin with.
        let base = match self.backend {
            Some(Backend::Udev(_)) => Transform::Normal,
            _ => Transform::Flipped180,
        };
        let transform = base + rotation_transform(self.rotation_of(&output.name()));
        output.change_current_state(None, Some(transform), None, None);
    }

    pub fn remove_output(&mut self, output: &Output) {
        let Some(i) = self.outputs.iter().position(|o| o == output) else {
            return;
        };
        if self.prompt_surface().is_some_and(|(on, _)| on == i) {
            self.cancel_prompt("its monitor went away");
        }
        for layer in layer_map_for_output(output).layers() {
            layer.layer_surface().send_close();
        }
        output.leave_all();
        self.outputs.remove(i);
        self.hub_monitor = None;
        let shown = self.workspaces.remove_monitor(i);
        self.remembered_outputs.insert(output.name(), shown);
        self.lock.output_removed(output);
        self.captures.output_removed(output);
        self.events.push(Event::MonitorRemoved {
            name: output.name(),
        });
        self.place_outputs();
    }

    /// Lines monitors up left to right and rearranges everything on them.
    pub fn place_outputs(&mut self) {
        let internal = self.config.internal_output_prefix;
        let mut order: Vec<_> = self.outputs.iter().collect();
        order.sort_by_key(|o| o.name().starts_with(internal));
        let mut x = 0;
        for output in order {
            output.change_current_state(None, None, None, Some((x, 0).into()));
            x += self.output_rect(output).size.w;
            layer_map_for_output(output).arrange();
        }
        self.lock.reconfigure(|output| self.output_rect(output));
        self.arrange();

        // Don't leave the pointer where there is no longer a screen.
        if self.monitor_at(self.pointer.current_location()).is_none()
            && let Some(output) = self.active_output()
        {
            let center = center(self.output_rect(output));
            self.move_pointer(center);
        }
    }
}
