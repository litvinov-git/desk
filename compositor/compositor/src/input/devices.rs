//! Settings that differ from one input device to another.

use smithay::input::keyboard::XkbConfig;

use crate::{
    settings::{Config, Device, Keymap},
    state::State,
};

pub fn device_config<'a>(config: &'a Config, name: &str) -> Option<&'a Device> {
    config.devices.iter().find(|d| d.name == name)
}

pub fn xkb_config(keymap: &Keymap) -> XkbConfig<'static> {
    XkbConfig {
        layout: keymap.layout,
        options: Some(keymap.options.into()),
        ..Default::default()
    }
}

impl State {
    /// Switches to the keymap of the keyboard being typed on. The selected
    /// layout and the lock keys carry over.
    pub fn use_keymap_of(&mut self, device: &str) {
        let keymap = device_config(self.config, device)
            .and_then(|d| d.keymap)
            .unwrap_or(self.config.keyboard.keymap);
        let keyboard = self.keyboard.clone();
        // Not while a key is down: it would change meaning before its release.
        if keymap == self.input.keymap || !keyboard.pressed_keys().is_empty() {
            return;
        }
        let layout = keyboard.with_xkb_state(self, |context| {
            context.xkb().lock().unwrap().active_layout()
        });
        let locks = keyboard.modifier_state();
        if let Err(err) = keyboard.set_xkb_config(self, xkb_config(&keymap)) {
            tracing::warn!(?err, device, "failed to load the keymap");
            return;
        }
        self.input.keymap = keymap;
        let mut modifiers = keyboard.modifier_state();
        modifiers.caps_lock = locks.caps_lock;
        modifiers.num_lock = locks.num_lock;
        keyboard.set_modifier_state(modifiers);
        // After the locks: Smithay's `set_modifier_state` forgets the layout.
        keyboard.with_xkb_state(self, |mut context| context.set_layout(layout));
        keyboard.advertise_modifier_state(self);
    }
}
