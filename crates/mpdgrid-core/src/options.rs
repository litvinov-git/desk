//! The options of an item (add to a playlist, queue, new playlist): the steps, what each step picks, and the facts a UI
//! shows about the item (its cover, a title, and labelled details).

use crate::{
    backend::Backend,
    covers::Cover,
    library::{self, Album},
    player::{Cmd, Track},
};
use deskkit_core::text::{capitalized, fmt_time};

/// What the options of an item can do with it.
pub enum Action {
    /// Add it to the end of the queue.
    Queue,
    /// Add it to a stored playlist.
    AddTo(String),
    /// Make a new stored playlist with it.
    New(String),
}

impl Action {
    /// Carries the action out for the files `target` stands for.
    pub fn run(self, target: &Target, albums: &[Album], backend: &Backend) {
        let files = target.files(albums);
        match self {
            Action::Queue => backend.send(Cmd::Queue(files)),
            Action::AddTo(name) | Action::New(name) => backend.send(Cmd::Playlist(name, files)),
        }
    }
}

/// Which step of the options is showing.
#[derive(Clone, Copy, PartialEq)]
pub enum Stage {
    /// Add to, queue or new.
    Menu,
    /// Which playlist to add to.
    Playlists,
    /// The name of the new playlist.
    Name,
}

/// The first step's entries: the key and what it does.
pub const MENU: [(&str, &str); 3] = [("a", "add to"), ("q", "queue"), ("n", "new")];

/// The album or song the options are for.
#[derive(Clone)]
pub enum Target {
    /// An album, by its folder in the library.
    Album(String),
    /// A song, by its file in the library.
    Song(String),
}

impl Target {
    /// The files of the album (in the library's order) or the one song.
    pub fn files(&self, albums: &[Album]) -> Vec<String> {
        match self {
            Target::Album(dir) => albums.iter().find(|a| &a.dir == dir).map(|a| a.files.clone()).unwrap_or_default(),
            Target::Song(file) => vec![file.clone()],
        }
    }
}

/// The options of an item: what to do with it, one step at a time.
pub struct Options {
    pub target: Target,
    pub stage: Stage,
    /// The new playlist's name, for a UI whose text field edits a `String`.
    pub name: String,
    /// The name field has just opened and takes the keyboard.
    pub focus: bool,
}

/// What an event did to the options.
pub enum Step {
    /// Stay open (perhaps at another step).
    Stay,
    /// Close without doing anything.
    Close,
    /// Carry this out, then close.
    Do(Action),
}

impl Options {
    /// Opens the options for `target`, at the first step.
    pub fn new(target: Target) -> Self {
        Self { target, stage: Stage::Menu, name: String::new(), focus: false }
    }

    /// Escape or the options key: close at the first step, else go back one step.
    pub fn back(&mut self) -> Step {
        match self.stage {
            Stage::Menu => Step::Close,
            Stage::Playlists => {
                self.stage = Stage::Menu;
                Step::Stay
            }
            Stage::Name => {
                self.stage = Stage::Menu;
                self.name.clear();
                Step::Stay
            }
        }
    }

    /// Enter in the name field: make the playlist, unless the name is empty.
    pub fn submit(&self) -> Step {
        match self.name.trim() {
            "" => Step::Stay,
            name => Step::Do(Action::New(name.to_string())),
        }
    }

    /// Picks the entry of the current step that `key` stands for: typed, or clicked in the guide.
    pub fn pick(&mut self, key: &str, playlists: &[String]) -> Step {
        match (self.stage, key) {
            (Stage::Menu, "a") => self.stage = Stage::Playlists,
            (Stage::Menu, "q") => return Step::Do(Action::Queue),
            (Stage::Menu, "n") => (self.stage, self.focus) = (Stage::Name, true),
            (Stage::Playlists, _) => {
                let index = key.parse::<usize>().ok().and_then(|d| d.checked_sub(1));
                if let Some(name) = index.and_then(|i| playlists.get(i)) {
                    return Step::Do(Action::AddTo(name.clone()));
                }
            }
            _ => {}
        }
        Step::Stay
    }
}

/// What the pane says about the item: its cover, a title and a subtitle, and labelled details.
pub struct Item {
    pub cover: Cover,
    pub title: String,
    pub subtitle: String,
    pub details: Vec<(String, String)>,
}

/// A tag's name as shown: `AlbumArtist` is "Album artist", `MUSICBRAINZ_ALBUMID` is "Musicbrainz albumid".
fn label(key: &str) -> String {
    match key.to_lowercase().as_str() {
        "albumartist" => "Album artist".into(),
        "originaldate" => "Original date".into(),
        "format" => "Audio format".into(),
        "realuri" => "Full path".into(),
        other => capitalized(&other.replace('_', " ")),
    }
}

/// Turns tags into rows: nicer names, dates without the empty time, and a tag with several values (several composers,
/// say) as one row. `skip` names the tags that are shown elsewhere (or are MPD's own bookkeeping).
fn rows<'a>(tags: impl Iterator<Item = &'a (String, String)>, skip: &[&str]) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = vec![];
    for (key, value) in tags.filter(|(k, _)| !skip.iter().any(|s| s.eq_ignore_ascii_case(k))) {
        let value = value.trim_end_matches(" 00:00:00");
        let value =
            if key.eq_ignore_ascii_case("added") { value.chars().take(10).collect() } else { value.to_string() };
        match rows.iter_mut().find(|(name, _)| *name == label(key)) {
            Some((_, joined)) => *joined = format!("{joined}, {value}"),
            None => rows.push((label(key), value)),
        }
    }
    rows
}

/// The details of `target`, from the library and the queue.
pub fn item(target: &Target, albums: &[Album], queue: &[Track]) -> Item {
    match target {
        Target::Album(dir) => match albums.iter().find(|a| &a.dir == dir) {
            Some(a) => {
                let mut details = vec![("Artist".to_string(), a.artist.clone())];
                // MPD's own fields (the length of one song, when it was added) are not about the album.
                details.extend(rows(a.tags.iter(), &["Duration", "Added"]));
                details.extend([
                    ("Songs".to_string(), a.files.len().to_string()),
                    ("Length".to_string(), fmt_time(a.length)),
                    ("Added".to_string(), a.added.chars().take(10).collect()),
                    ("Path".to_string(), a.dir.clone()),
                ]);
                Item { cover: a.cover.clone(), title: a.name.clone(), subtitle: a.artist.clone(), details }
            }
            None => Item {
                cover: Cover { file: None, track: String::new(), stamp: String::new() },
                title: dir.clone(),
                subtitle: String::new(),
                details: vec![],
            },
        },
        Target::Song(file) => {
            let song = queue.iter().enumerate().find(|(_, s)| &s.file == file);
            // A song that has left the queue is known by its file alone.
            let alone = Track { file: file.clone(), ..Default::default() };
            let known = song.map_or(&alone, |(_, s)| s);
            let cover = library::cover_of(albums, known);
            let title = known.name().to_string();
            let mut details = vec![];
            if let Some((position, s)) = song {
                // Every tag the file has (the title and the artist are the heading), then what MPD knows about it.
                details.extend(rows(s.tags.iter(), &["Title", "Duration", "Time"]));
                details.push(("Length".to_string(), s.duration.map_or(String::new(), |d| fmt_time(d.as_secs_f64()))));
                details.push(("Modified".to_string(), s.modified.chars().take(10).collect()));
                details.push(("In the queue".to_string(), format!("{} of {}", position + 1, queue.len())));
            }
            details.push(("Path".to_string(), file.clone()));
            Item { cover, title, subtitle: song.and_then(|(_, s)| s.artist.clone()).unwrap_or_default(), details }
        }
    }
}
