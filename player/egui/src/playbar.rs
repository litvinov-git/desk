//! Bottom bar shown on every page: `deskkit::playbar` fed from the player's status, its clicks turned into commands.
//! Clicking the song name switches the focus to the other page (`UI.md` §7).

use crate::{
    backend::Backend,
    player::{Cmd, Playback, Status, Track},
};
use deskkit::playbar::{Data, State as Bar};
use egui::Ui;

/// The playbar's own state.
#[derive(Default)]
pub struct State {
    bar: Bar,
}

/// Returns true when the song name was clicked.
pub fn show(ui: &mut Ui, st: &mut State, status: &Status, song: &Track, backend: &Backend) -> bool {
    let data = Data {
        playing: status.playback == Playback::Playing,
        elapsed: status.elapsed.as_secs_f32(),
        total: status.duration.as_secs_f32(),
        name: &song_name(song),
    };
    let out = deskkit::playbar::panel(ui, &mut st.bar, &data);
    for (clicked, cmd) in [(out.prev, Cmd::Prev), (out.toggle, Cmd::Toggle), (out.next, Cmd::Next)] {
        if clicked {
            backend.send(cmd);
        }
    }
    if let Some(secs) = out.seek {
        backend.send(Cmd::Seek(secs as f64));
    }
    out.name
}

/// "Title — Artist", or just the title (the file name without a title tag).
fn song_name(s: &Track) -> String {
    match &s.artist {
        Some(a) => format!("{} — {a}", s.name()),
        None => s.name().to_string(),
    }
}
