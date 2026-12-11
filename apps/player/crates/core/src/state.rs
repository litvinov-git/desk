//! Small state the app remembers between runs (`~/.local/state/mpdgrid/state.toml` on Linux).

use crate::view::View;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What the app remembers between runs.
#[derive(Default, Serialize, Deserialize)]
pub struct State {
    pub ui_scale: Option<f32>,
    /// The view (split or single) the app was in when it last ran.
    pub view: Option<View>,
}

/// Where the state is kept.
fn path() -> Option<PathBuf> {
    Some(crate::config::dirs()?.state.join("state.toml"))
}

/// Reads the saved state (empty if there is none or it is unreadable).
pub fn load() -> State {
    path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
}

/// Writes the state; failures are ignored (it is only a convenience).
pub fn save(state: &State) {
    let Some(p) = path() else { return };
    if let (Some(dir), Ok(text)) = (p.parent(), toml::to_string(state)) {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(p, text);
    }
}

#[cfg(test)]
mod tests {
    use super::State;
    use crate::view::View;

    #[test]
    fn round_trip() {
        let text = toml::to_string(&State { ui_scale: Some(1.25), view: Some(View::Split) }).unwrap();
        let back = toml::from_str::<State>(&text).unwrap();
        assert_eq!((back.ui_scale, back.view), (Some(1.25), Some(View::Split)));
        assert_eq!(toml::from_str::<State>("").unwrap().ui_scale, None);
    }
}
