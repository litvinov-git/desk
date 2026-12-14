//! Music: the player's own view (`mpdgrid::Player`) on the whole screen of the hub, or on the whole of the mini hub's
//! card. It has
//! its own keys, as in its window; Esc or `q` with nothing open in it leaves it. It connects while it is shown, and registers
//! no media controls: those are the player's own program's.

use deskkit::{hub, keys::Keymap, prompt::Prompt};
use egui::{Context, Event, Key, Ui, UiBuilder};
use mpdgrid::{Player, backend::Backend, config::Config};

use super::{Place, Tool};

/// Narrower than this, in points, the two pages take turns.
const BOTH: f32 = 1000.0;

#[derive(Default)]
pub struct Mus {
    live: Option<Context>,
    player: Option<Player>,
    /// Why there is no player.
    error: Option<String>,
    /// The view is still to be chosen for the room there is.
    arriving: bool,
    left: bool,
    /// The list the hub asks about; the player keeps its own.
    prompt: Prompt,
}

impl Mus {
    fn start(&mut self, ctx: &Context) -> Result<Player, String> {
        let cfg = Config::load(None)?;
        let wake = ctx.clone();
        let backend = Backend::quiet(cfg.clone(), move || wake.request_repaint());
        Ok(Player::new(backend, &cfg, None, ctx.clone()))
    }
}

impl Tool for Mus {
    fn go_live(&mut self, ctx: &Context) {
        self.live = Some(ctx.clone());
    }

    fn open(&mut self) {
        (self.arriving, self.left, self.error) = (true, false, None);
        if let Some(ctx) = self.live.clone() {
            match self.start(&ctx) {
                Ok(player) => self.player = Some(player),
                Err(error) => self.error = Some(error),
            }
        }
    }

    fn close(&mut self) {
        if self.player.take().is_some() {
            // The library and the covers were many small pieces: hand the room back, or it stays with the hub.
            #[cfg(target_env = "gnu")]
            // Safety: it only asks the allocator to return what is free.
            unsafe {
                libc::malloc_trim(0);
            }
        }
    }

    fn update(&mut self) {}

    fn prompt(&self) -> &Prompt {
        &self.prompt
    }

    /// Every key is the player's.
    fn captures(&self) -> bool {
        true
    }

    fn fills(&self) -> bool {
        true
    }

    fn event(&mut self, event: &Event, _keys: &Keymap) -> bool {
        // The player reads the keys as it is drawn; only leaving it is the hub's.
        let at_rest = self.player.as_ref().is_none_or(Player::at_rest);
        self.left |= at_rest && [Key::Escape, hub::QUIT].into_iter().any(|key| deskkit::input::plain(event, key));
        false
    }

    fn left(&mut self) -> bool {
        std::mem::take(&mut self.left)
    }

    fn show(&mut self, ui: &mut Ui, place: Place) {
        let mut room = ui.new_child(UiBuilder::new().max_rect(place.rect));
        room.set_clip_rect(place.rect);
        let Some(player) = &mut self.player else {
            if let Some(error) = &self.error {
                deskkit::widgets::error(&mut room, error);
            }
            return;
        };
        if std::mem::take(&mut self.arriving) && place.rect.width() < BOTH * ui.ctx().zoom_factor().recip() {
            player.show_single();
        }
        player.frame(&mut room);
    }
}

#[cfg(test)]
mod tests {
    use mpdgrid::backend::{Source, fake::Fake};

    use super::*;

    #[test]
    fn nothing_runs_before_the_hub_does_and_esc_leaves() {
        let mut mus = Mus::default();
        mus.open();
        assert!(mus.player.is_none() && mus.captures() && mus.fills());
        let ctx = Context::default();
        let connect = || Ok(Box::new(Fake::new(3)) as Box<dyn Source>);
        let backend = Backend::with_source("fake".into(), connect, |_| None, Box::new(|| {}));
        mus.player = Some(Player::new(backend, &Config::default(), None, ctx));
        let esc = Event::Key {
            key: Key::Escape,
            physical_key: Some(Key::Escape),
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        mus.event(&esc, &Keymap::default());
        assert!(mus.left() && !mus.left());
    }
}
