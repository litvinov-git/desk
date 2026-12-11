//! Album grid: click an album to play it. Search, sort and the options of an album open in place.

use super::Env;
use super::prompt::{INVERT, Out, Prompt};
use crate::{
    backend::Backend,
    config::Keys,
    covers::Covers,
    library::{self, Album, Sort},
    player::Cmd,
};
use deskkit::{grid, items, widgets::entry};
use egui::{Event, Ui};
use mpdgrid_core::options::Target;
use std::path::Path;

/// The album grid's state: the prompts and the highlight (in `prompt`), and the sort order.
pub struct State {
    pub prompt: Prompt,
    /// The order of the grid while nothing is searched for.
    sort: Sort,
    /// That order is inverted.
    reverse: bool,
    /// Picks the order of the random sort.
    seed: u64,
    /// An album was just played, replacing the queue: taken by the app.
    pub played: bool,
}

impl Default for State {
    /// Starts sorted by artist, nothing inverted.
    fn default() -> Self {
        // The albums start with their first cover highlighted.
        let mut prompt = Prompt::default();
        prompt.item = true;
        Self { prompt, sort: Sort::Artist, reverse: false, seed: 0, played: false }
    }
}

impl State {
    /// Feeds one input event: the keys that open the prompts, and the letters of the sort list.
    pub fn handle(&mut self, event: &Event, keys: &Keys) {
        if let Out::Sort(c) = self.prompt.handle(event, keys) {
            self.sort(c);
        }
    }

    /// A sort letter: inverts the order, or sorts anew, not inverted (a random order is shuffled again each time). Closes the
    /// sort list.
    fn sort(&mut self, letter: char) {
        if letter == INVERT {
            self.reverse = !self.reverse;
        } else if let Some(sort) = Sort::from_key(letter) {
            (self.sort, self.reverse, self.seed) = (sort, false, library::seed());
        } else {
            return;
        }
        self.prompt.done_sorting();
    }
}

/// `focused`: the albums have the keyboard, so the highlighted cover is marked.
pub fn show(ui: &mut Ui, st: &mut State, focused: bool, env: &Env, covers: &mut Covers, backend: &Backend) {
    let albums = env.albums;
    // The folder of the song that is playing: where the options go when no album is highlighted.
    let playing = env.current().and_then(|s| Path::new(&s.file).parent().map(|p| p.to_string_lossy().into_owned()));
    // The search field and the sort list are there only while open, above the grid.
    let sorts = Sort::ALL.iter().map(|s| entry(&s.key().to_string(), s.label(), *s == st.sort));
    let entries: Vec<_> = sorts.chain([entry(&INVERT.to_string(), "invert", st.reverse)]).collect();
    if let Some(letter) = st.prompt.controls(ui, "albums", &entries, focused) {
        st.sort(letter);
    }
    let list: Vec<&Album> = match st.prompt.matches(albums.iter().map(|a| a.search.as_str())) {
        Some(found) => found.into_iter().map(|i| &albums[i]).collect(),
        None => {
            let mut all: Vec<&Album> = albums.iter().collect();
            st.sort.apply(&mut all, st.reverse, st.seed);
            all
        }
    };

    // The tiles grow from a minimum so the columns fill the width; Enter or a click on one plays that album (and closes
    // the search).
    let picked =
        items::grid(ui, &mut st.prompt, focused, env.pointed, list.len(), &grid::Opts::default(), |ui, i, fit, lit| {
            cell(ui, fit, list[i], lit, covers)
        });
    if let Some(album) = picked.and_then(|i| list.get(i)) {
        backend.send(Cmd::PlayAlbum(album.files.clone()));
        st.played = true;
        st.prompt.close_after_play();
    }
    let selected = st.prompt.selected;
    st.prompt.answer_options(
        focused,
        || list.get(selected).map(|a| Target::Album(a.dir.clone())),
        || playing.map(Target::Album),
    );
}

/// A cover with the album name and the artist under it, filling the cell the grid gives it.
fn cell(ui: &mut Ui, fit: &grid::Fit, a: &Album, highlighted: bool, covers: &mut Covers) -> egui::Response {
    let sub = if a.year.is_empty() { a.artist.clone() } else { format!("{} · {}", a.artist, a.year) };
    let texture = covers.get(ui.ctx(), &a.cover, grid::thumb_px(ui, fit.side));
    grid::cell(ui, fit, highlighted, texture.as_ref().into(), &a.name, &sub)
}
