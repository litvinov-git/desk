//! The UI scale of Ctrl +/- and 0 (egui's zoom factor): kept between runs, as the player's, and applied to the input.

use std::{env, fs, path::PathBuf};

use egui::Event;

/// Where it is kept: `$XDG_STATE_HOME/hub/zoom`.
fn file() -> Option<PathBuf> {
    let state = env::var_os("XDG_STATE_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    let state = state.or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(state.join("hub/zoom"))
}

/// The saved zoom, or 1.
pub fn load() -> f32 {
    file().and_then(|f| fs::read_to_string(f).ok()).and_then(|t| parse(&t)).unwrap_or(1.0)
}

/// A zoom egui itself could have set.
fn parse(text: &str) -> Option<f32> {
    text.trim().parse().ok().filter(|z| (0.2..=5.0).contains(z))
}

pub fn save(zoom: f32) {
    let Some(file) = file() else { return };
    let dir = file.parent().map_or(Ok(()), fs::create_dir_all);
    if let Err(err) = dir.and_then(|()| fs::write(&file, format!("{zoom}\n"))) {
        eprintln!("hub: could not save the zoom: {err}");
    }
}

/// Turns the pointer's positions and distances from the surface's logical pixels into egui's points.
pub fn to_points(events: &mut [Event], zoom: f32) {
    for event in events {
        match event {
            Event::PointerMoved(pos) | Event::PointerButton { pos, .. } => *pos = (pos.to_vec2() / zoom).to_pos2(),
            Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, .. } => *delta /= zoom,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn only_a_zoom_egui_could_set_is_taken() {
        assert_eq!([parse("1.2\n"), parse("0"), parse("9"), parse("x")], [Some(1.2), None, None, None]);
    }

    #[test]
    fn the_pointer_is_where_the_zoomed_points_are() {
        let mut events = [Event::PointerMoved(pos2(300.0, 150.0))];
        to_points(&mut events, 1.5);
        assert_eq!(events, [Event::PointerMoved(pos2(200.0, 100.0))]);
    }
}
