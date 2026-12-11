//! A player in memory: a library of made-up albums, a queue and a status that does not move. For tests and for
//! measuring a UI without a real MPD. It records the commands it is given.

use super::{Result, Source};
use crate::{
    library::{self, Album},
    player::{Cmd, Playback, Status, Track},
};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The songs of every made-up album.
const SONGS: usize = 10;

/// A library of `albums` albums of ten songs each; the queue is the first album, playing its first song.
pub struct Fake {
    albums: usize,
    /// Every command run, as its debug text.
    pub ran: Arc<Mutex<Vec<String>>>,
}

impl Fake {
    /// A player with `albums` albums.
    pub fn new(albums: usize) -> Self {
        Self { albums, ran: Default::default() }
    }

    /// The `n`th song of album `a`.
    fn track(a: usize, n: usize) -> Track {
        Track {
            id: (a * SONGS + n) as u32,
            file: format!("artist {}/album {a}/{:02} song.flac", a % 50, n + 1),
            title: Some(format!("Song {} of album {a}", n + 1)),
            artist: Some(format!("Artist {}", a % 50)),
            tags: vec![("Album".into(), format!("Album {a}")), ("Date".into(), format!("{}", 1970 + a % 50))],
            duration: Some(Duration::from_secs(200)),
            modified: format!("2020-01-{:02}T00:00:00Z", 1 + a % 28),
        }
    }
}

impl Source for Fake {
    fn library(&mut self) -> Result<Vec<Album>> {
        Ok((0..self.albums)
            .map(|a| {
                let files: Vec<String> = (0..SONGS).map(|n| Self::track(a, n).file).collect();
                let dir = files[0].rsplit_once('/').map_or("", |(d, _)| d).to_string();
                library::album(dir, files, &Self::track(a, 0), 200.0 * SONGS as f64, "/nonexistent".as_ref())
            })
            .collect())
    }

    fn playlists(&mut self) -> Result<Vec<String>> {
        Ok(vec!["mix".into()])
    }

    fn status(&mut self) -> Result<Status> {
        let duration = Duration::from_secs(200);
        Ok(Status {
            playback: Playback::Paused,
            song: Some(0),
            elapsed: Duration::from_secs(10),
            duration,
            queue_version: 1,
        })
    }

    fn queue(&mut self) -> Result<Vec<Track>> {
        Ok((0..SONGS).map(|n| Self::track(0, n)).collect())
    }

    fn run(&mut self, cmd: Cmd) -> Result<()> {
        self.ran.lock().unwrap().push(format!("{cmd:?}"));
        Ok(())
    }
}
