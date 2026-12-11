//! The compositor's side of `crate::api`.

use smithay::utils::Transform;

use crate::{
    api::{Api, Monitor},
    backend::{Backend, udev},
    settings::Action,
    state::State,
};

/// The transform that turns a monitor by `rotation` quarter turns.
pub fn rotation_transform(rotation: u8) -> Transform {
    match rotation % 4 {
        1 => Transform::_90,
        2 => Transform::_180,
        3 => Transform::_270,
        _ => Transform::Normal,
    }
}

impl State {
    pub fn rotation_of(&self, name: &str) -> u8 {
        self.rotations.get(name).copied().unwrap_or(0)
    }

    /// Hands queued events to the configuration. They are queued so that a hook
    /// may change monitors without interrupting whatever noticed the event.
    pub fn dispatch_events(&mut self) {
        while !self.events.is_empty() {
            for event in std::mem::take(&mut self.events) {
                self.ipc_event(&event);
                (self.config.on_event)(self, &event);
            }
        }
    }
}

impl Api for State {
    fn spawn(&mut self, command: &str) {
        State::spawn(self, command);
    }

    fn run(&mut self, action: Action) {
        State::run(self, action);
    }

    fn lock(&mut self) {
        self.lock_screen();
    }

    fn monitors(&self) -> Vec<Monitor> {
        let active = self.active_output().map(|o| o.name());
        let connected = match &self.backend {
            Some(Backend::Udev(udev)) => udev.connected(),
            _ => self.outputs.iter().map(|o| (o.name(), true)).collect(),
        };
        connected
            .into_iter()
            .map(|(name, enabled)| Monitor {
                active: active.as_ref() == Some(&name),
                rotation: self.rotation_of(&name),
                enabled,
                name,
            })
            .collect()
    }

    fn set_monitor_enabled(&mut self, name: &str, enabled: bool) {
        match self.backend {
            Some(Backend::Udev(_)) => udev::set_enabled(self, name, enabled),
            _ if self.outputs.iter().any(|o| o.name() == name) => {
                tracing::warn!(name, "monitors cannot be turned off when nested")
            }
            _ => {}
        }
    }

    fn set_monitor_rotation(&mut self, name: &str, rotation: u8) {
        self.rotations.insert(name.to_string(), rotation % 4);
        if let Some(output) = self.outputs.iter().find(|o| o.name() == name).cloned() {
            self.apply_rotation(&output);
            self.place_outputs();
        }
    }
}
