//! MPD as a `Source`: the only code that knows the `mpd` crate and MPD's protocol.

use super::{Result, Source};
use crate::{
    config::Config,
    covers::Art,
    library::{self, Album},
    player::{Cmd, Playback, Status, Track},
};
use ::mpd::{Client, Id, Song, State};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// A connection to MPD.
pub struct Mpd {
    client: Client,
    music_dir: PathBuf,
}

impl Mpd {
    /// Connects to the MPD at `mpd_addr`.
    pub fn connect(cfg: &Config) -> Result<Self> {
        Ok(Self { client: Client::connect(cfg.mpd_addr.as_str())?, music_dir: cfg.music_dir.clone() })
    }
}

impl Source for Mpd {
    /// Reads the whole database: group files by directory, read tags from each directory's first file.
    fn library(&mut self) -> Result<Vec<Album>> {
        let mut dirs: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for song in self.client.listall()? {
            let dir = Path::new(&song.file).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            dirs.entry(dir).or_default().push(song.file);
        }
        let mut albums = Vec::with_capacity(dirs.len());
        for (dir, files) in dirs {
            // The folder's own songs, with their lengths; one call per folder.
            let mut songs = self.client.lsinfo(at(&dir)).unwrap_or_default();
            if songs.is_empty() {
                songs = self.client.lsinfo(at(&files[0]))?;
            }
            let length = songs.iter().filter_map(|s| s.duration).map(|d| d.as_secs_f64()).sum();
            let first = track(songs.into_iter().next().unwrap_or_default());
            albums.push(library::album(dir, files, &first, length, &self.music_dir));
        }
        Ok(albums)
    }

    fn playlists(&mut self) -> Result<Vec<String>> {
        let mut names: Vec<String> = self.client.playlists()?.into_iter().map(|p| p.name).collect();
        names.sort_by_key(|n| n.to_lowercase());
        Ok(names)
    }

    fn status(&mut self) -> Result<Status> {
        let s = self.client.status()?;
        Ok(Status {
            playback: match s.state {
                State::Play => Playback::Playing,
                State::Pause => Playback::Paused,
                State::Stop => Playback::Stopped,
            },
            song: s.song.map(|p| p.pos as usize),
            elapsed: s.elapsed.unwrap_or_default(),
            duration: s.duration.unwrap_or_default(),
            queue_version: s.queue_version,
        })
    }

    fn queue(&mut self) -> Result<Vec<Track>> {
        Ok(self.client.queue()?.into_iter().map(track).collect())
    }

    fn run(&mut self, cmd: Cmd) -> Result<()> {
        let c = &mut self.client;
        match cmd {
            Cmd::PlayAlbum(files) => {
                c.clear()?;
                for f in &files {
                    c.push(at(f))?;
                }
                c.play()?;
            }
            Cmd::PlayPos(pos) => c.switch(pos)?,
            // A paused song is resumed, not started over.
            Cmd::Play => match c.status()?.state {
                State::Pause => c.pause(false)?,
                State::Stop => c.play()?,
                State::Play => {}
            },
            Cmd::Pause => c.pause(true)?,
            Cmd::Toggle => match c.status()?.state {
                State::Stop => c.play()?,
                _ => c.toggle_pause()?,
            },
            Cmd::Stop => c.stop()?,
            Cmd::Next => c.next()?,
            Cmd::Prev => c.prev()?,
            Cmd::Seek(secs) => c.rewind(secs)?,
            Cmd::Queue(files) => {
                for f in &files {
                    c.push(at(f))?;
                }
            }
            // A refused name (one MPD does not accept) is not a reason to lose the connection.
            Cmd::Playlist(name, files) => {
                for f in &files {
                    let _ = c.pl_push(name.as_str(), at(f));
                }
            }
            // MPD has no "set the order": move the songs one by one, keeping our own copy of the order in step so
            // that only the ones out of place are moved.
            Cmd::Order(ids) => {
                let mut current: Vec<u32> = c.queue()?.iter().filter_map(|s| s.place.map(|p| p.id.0)).collect();
                for (to, id) in ids.iter().enumerate() {
                    if let Some(from) = current.iter().position(|c| c == id).filter(|from| *from != to) {
                        c.shift(Id(*id), to)?;
                        let moved = current.remove(from);
                        current.insert(to, moved);
                    }
                }
            }
            Cmd::Wake => {}
        }
        Ok(())
    }
}

/// The mpd crate only accepts a `Song` as a path argument.
fn at(file: &str) -> Song {
    Song { file: file.to_string(), ..Default::default() }
}

/// An MPD song in the app's own terms.
fn track(s: Song) -> Track {
    Track {
        id: s.place.map_or(0, |p| p.id.0),
        file: s.file,
        title: s.title,
        artist: s.artist,
        tags: s.tags,
        duration: s.duration,
        modified: s.last_mod.unwrap_or_default(),
    }
}

/// The picture embedded in a track, else the one MPD finds next to it.
pub fn art(addr: String) -> Art {
    Arc::new(move |file| binary(&addr, "readpicture", file).or_else(|| binary(&addr, "albumart", file)))
}

/// MPD binary-response command (`readpicture` / `albumart`); the `mpd` crate lacks `readpicture`.
/// Reply per chunk: `size: N`, `type: ..`, `binary: M`, M raw bytes, newline, `OK`. A bare `OK` means no picture.
fn binary(addr: &str, cmd: &str, track: &str) -> Option<Vec<u8>> {
    let mut sock = TcpStream::connect(addr).ok()?;
    sock.set_nodelay(true).ok()?; // otherwise Nagle + delayed ACK stall every small request
    sock.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut r = BufReader::new(sock.try_clone().ok()?);
    let mut line = String::new();
    r.read_line(&mut line).ok()?; // greeting
    // MPD sends binary data in 8 KiB chunks by default; one round trip per chunk is slow.
    sock.write_all(b"binarylimit 1048576\n").ok()?;
    line.clear();
    r.read_line(&mut line).ok()?; // OK (older MPD answers ACK; the default limit then still works)
    let path = track.replace('\\', "\\\\").replace('"', "\\\"");
    let mut buf = Vec::new();
    loop {
        // One write per request: several small writes are what triggers the stall.
        sock.write_all(format!("{cmd} \"{path}\" {}\n", buf.len()).as_bytes()).ok()?;
        let (mut total, mut got) = (None, 0usize);
        loop {
            line.clear();
            r.read_line(&mut line).ok()?;
            let l = line.trim_end();
            if l == "OK" {
                break;
            } else if l.starts_with("ACK") || l.is_empty() {
                return None;
            } else if let Some(v) = l.strip_prefix("size: ") {
                total = v.parse::<usize>().ok();
            } else if let Some(v) = l.strip_prefix("binary: ") {
                got = v.parse().ok()?;
                let mut chunk = vec![0; got];
                r.read_exact(&mut chunk).ok()?;
                buf.extend(chunk);
                r.read_exact(&mut [0u8; 1]).ok()?; // trailing newline
            }
        }
        match total {
            Some(t) if buf.len() < t && got > 0 => continue,
            Some(_) => return Some(buf),
            None => return None,
        }
    }
}
