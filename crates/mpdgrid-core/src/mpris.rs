//! The desktop's media controls (MPRIS: `playerctl`, media keys, panels, lock screens), through
//! `fastframe-now-playing`. It runs on the backend's worker thread, so it works while the window is hidden.

use crate::{
    covers::{self, Art},
    library::{self, Album},
    player::{Cmd, Playback, Status, Track},
};
use fastframe_now_playing::{App, Command, NowPlaying, State};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Duration;

/// The controls, and the cover last worked out for them.
pub struct Media {
    controls: NowPlaying,
    art: Art,
    /// The file the cover below is for.
    covered: String,
    cover: Option<PathBuf>,
}

impl Media {
    /// Registers the player on the session bus; `wake` wakes the worker when a command arrives.
    pub fn start(wake: Sender<Cmd>, art: Art) -> Self {
        let mut app = App::new("mpdgrid", "mpdgrid");
        // Wayland does not let a window raise itself, and quitting is left to the window.
        (app.can_raise, app.can_quit) = (false, false);
        let controls = NowPlaying::start(app, move || {
            let _ = wake.send(Cmd::Wake);
        });
        Self { controls, art, covered: String::new(), cover: None }
    }

    /// Shows what the player is doing. Only changes are sent on.
    pub fn update(&mut self, status: &Status, queue: &[Track], albums: &[Album]) {
        let song = status.song.and_then(|p| queue.get(p));
        if let Some(song) = song.filter(|s| s.file != self.covered) {
            self.cover = covers::file(&library::cover_of(albums, song), &self.art);
            self.covered = song.file.clone();
        }
        let track = song.map(|s| fastframe_now_playing::Track {
            id: s.id.to_string(),
            title: s.name().to_string(),
            artists: s.artist.iter().cloned().collect(),
            album: s.tag("Album").unwrap_or("").to_string(),
            duration: s.duration,
            art_file: self.cover.clone(),
            genres: s.tag("Genre").map(str::to_string).into_iter().collect(),
            ..Default::default()
        });
        let playback = match status.playback {
            Playback::Playing => fastframe_now_playing::Playback::Playing,
            Playback::Paused => fastframe_now_playing::Playback::Paused,
            Playback::Stopped => fastframe_now_playing::Playback::Stopped,
        };
        self.controls.update(State { playback, track, position: status.elapsed, ..State::default() });
    }

    /// The connection to the player is lost: show nothing.
    pub fn gone(&mut self) {
        self.controls.update(State::default());
    }

    /// Playback was moved to `secs` into the song.
    pub fn seeked(&self, secs: f64) {
        self.controls.seeked(Duration::from_secs_f64(secs.max(0.0)));
    }

    /// What the media keys and panels asked for since the last call.
    pub fn commands(&self, status: &Status, queue: &[Track]) -> Vec<Cmd> {
        let current = status.song.and_then(|p| queue.get(p)).map(|s| s.id.to_string());
        let command = |c: Command| match c {
            Command::Play => Some(Cmd::Play),
            Command::Pause => Some(Cmd::Pause),
            Command::PlayPause => Some(Cmd::Toggle),
            Command::Stop => Some(Cmd::Stop),
            Command::Next => Some(Cmd::Next),
            Command::Previous => Some(Cmd::Prev),
            Command::SeekBy(ms) => Some(Cmd::Seek((status.elapsed.as_secs_f64() + ms as f64 / 1000.0).max(0.0))),
            // A request for a song that has since changed is out of date.
            Command::SetPosition { track_id, position } => {
                (current.as_ref() == Some(&track_id)).then_some(Cmd::Seek(position.as_secs_f64()))
            }
            _ => None,
        };
        self.controls.commands().into_iter().filter_map(command).collect()
    }
}
