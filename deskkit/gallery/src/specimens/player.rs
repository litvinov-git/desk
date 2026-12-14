//! The pieces of the player and the shared kit.

use super::*;

/// The body text size of the current style.
pub(super) fn body(ui: &Ui) -> f32 {
    egui::TextStyle::Body.resolve(ui.style()).size
}

/// The item grid: search and sort above, tiles that fill the width, the highlight and Enter (here albums with covers; an
/// app launcher's icons would be the same).
pub(super) fn album_grid(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let sorts = ["artist", "title", "year"];
    let mut entries: Vec<Entry> = sorts.iter().enumerate().map(|(i, n)| entry(&n[..1], n, i == st.grid_sort)).collect();
    entries.push(entry("i", "invert", st.grid_reverse));
    if let Some(letter) = st.grid.controls(ui, "grid", &entries, cx.focused) {
        st.sort_grid(letter);
    }
    let order: Vec<usize> = match st.grid.matches(st.albums.iter().map(Album::search)) {
        Some(found) => found,
        None => st.grid_order(),
    };
    let opts = grid::Opts::default();
    let picked = items::grid(ui, &mut st.grid, cx.focused, cx.pointed, order.len(), &opts, |ui, i, fit, lit| {
        let album = order[i];
        let a = &st.albums[album];
        let texture = fake::cover(ui.ctx(), &mut st.covers, a.seed);
        grid::cell(ui, fit, lit, (&texture).into(), &a.name, &a.sub())
    });
    if let Some(&album) = picked.and_then(|i| order.get(i)) {
        st.played_album = album;
        st.grid.close_after_play();
    }
}

/// The queue under the cover: the heading, search and sort when open, the songs with the playing one marked.
pub(super) fn queue_rows(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let size = page::text_size(ui, 1.0);
    let album = st.played_album;
    page::list_heading(ui, 1.0, &st.albums[album].name, &st.albums[album].artist);
    let entries = [
        entry("n", "number", !st.queue_random && !st.queue_inverted),
        entry("r", "random", st.queue_random),
        entry("i", "invert", st.queue_inverted),
    ];
    if let Some(letter) = st.queue.controls(ui, "queue", &entries, cx.focused) {
        st.sort_queue(letter);
    }
    let visible = st
        .queue
        .matches(st.songs.iter().map(|s| s.title.as_str()))
        .unwrap_or_else(|| (0..st.songs.len()).collect::<Vec<_>>());
    let picked = items::list(ui, &mut st.queue, cx.focused, cx.pointed, visible.len(), size, |ui, i, lit| {
        let song = visible[i];
        let s = &st.songs[song];
        numbered_row(ui, size, song + 1, &s.title, &fmt_time(s.secs), st.playing == song, lit)
    });
    if let Some(&song) = picked.and_then(|i| visible.get(i)) {
        st.playing = song;
        st.queue.close_after_play();
    }
}

/// A cover page: the picture and a list with a heading, side by side in a wide pane, stacked in a tall one.
pub(super) fn now_playing(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let texture = st.cover(ui.ctx(), st.played_album);
    let image = |ui: &mut Ui, side| {
        page::cover(ui, Some(&texture), side, Sense::hover());
    };
    page::cover_page(ui, image, |ui| queue_rows(ui, st, cx));
}

/// The split view: Now playing in the side panel, the grid in the rest, as the player lays them out.
pub(super) fn split_layout(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let (panel, frame) = layout::side_panel(ui.style(), ui.available_size(), layout::Sides::default(), false);
    let side = panel.frame(frame).show(ui, |ui| now_playing(ui, st, &Ctx { focused: false, ..*cx }));
    let frame = layout::grid(ui.style(), false);
    let rest = egui::CentralPanel::default().frame(frame).show(ui, |ui| album_grid(ui, st, cx));
    layout::separator(ui, side.response.rect, rest.response.rect, layout::Sides::default());
}

/// A detail pane: the picture, then `page::details` with `actions` between the heading and the list.
pub(super) fn pane(ui: &mut Ui, st: &mut State, actions: impl FnOnce(&mut Ui)) {
    let texture = st.cover(ui.ctx(), st.played_album);
    let a = &st.albums[st.played_album];
    let (title, sub) = (a.name.clone(), a.artist.clone());
    let pairs = pairs(&[
        ("Artist", &sub),
        ("Year", &a.year),
        ("Length", "47:12"),
        ("Added", "2024-03-18"),
        ("Path", "Massive Attack/Mezzanine (1998) [FLAC 24-96 remaster, deluxe edition]"),
    ]);
    let image = |ui: &mut Ui, side| {
        page::cover(ui, Some(&texture), side, Sense::hover());
    };
    page::cover_page(ui, image, |ui| page::details(ui, 1.0, &title, &sub, actions, &pairs));
}

/// The options of an item as a key guide.
pub(super) fn options_pane(ui: &mut Ui, st: &mut State, _: &Ctx) {
    pane(ui, st, |ui| {
        guide(ui, &[entry("a", "add", false), entry("q", "queue", false), entry("n", "new", false)], false);
    });
}

/// Adding to a playlist when there is none.
pub(super) fn options_empty(ui: &mut Ui, st: &mut State, _: &Ctx) {
    pane(ui, st, |ui| note(ui, "No playlists yet"));
}

/// Naming a new playlist.
pub(super) fn options_name(ui: &mut Ui, st: &mut State, _: &Ctx) {
    let mut focus = !std::mem::replace(&mut st.focus, true);
    let mut query = std::mem::take(&mut st.query);
    pane(ui, st, |ui| {
        let name = Input::new(&mut query).placeholder("New playlist name").align(egui::Align::Center);
        field(ui, name, egui::Id::unique("gallery-playlist"), &mut focus);
    });
    st.query = query;
}

/// The playbar with a fake player behind it: play/pause, the seek line and the name all work.
pub(super) fn playbar_bar(ui: &mut Ui, st: &mut State, _: &Ctx) {
    let song = st.songs[st.playing].clone();
    let name = format!("{} — Massive Attack", song.title);
    let data = Data { playing: !st.paused, elapsed: st.elapsed, total: song.secs as f32, name: &name };
    let out = playbar::panel(ui, &mut st.bar, &data);
    if out.toggle {
        st.paused = !st.paused;
    }
    if let Some(secs) = out.seek {
        st.elapsed = secs;
    }
    if out.next {
        st.playing = (st.playing + 1) % st.songs.len();
    }
    if out.prev {
        st.playing = (st.playing + st.songs.len() - 1) % st.songs.len();
    }
}

/// The item list alone, in the body size.
pub(super) fn queue_only(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let size = body(ui);
    let entries = [entry("n", "number", true), entry("r", "random", false), entry("i", "invert", false)];
    if let Some(letter) = st.queue.controls(ui, "queue", &entries, cx.focused) {
        st.sort_queue(letter);
    }
    let picked = items::list(ui, &mut st.queue, cx.focused, cx.pointed, st.songs.len(), size, |ui, i, lit| {
        let s = &st.songs[i];
        numbered_row(ui, size, i + 1, &s.title, &fmt_time(s.secs), st.playing == i, lit)
    });
    if let Some(i) = picked {
        st.playing = i;
    }
}

/// The key guide in its three states: a choice (the current entry underlined, the rest dimmed), actions with a playlist
/// picked by digit, and enough entries to wrap onto several lines.
pub(super) fn key_guide(ui: &mut Ui, st: &mut State, _: &Ctx) {
    ui.weak("a choice");
    let names = ["artist", "title", "year", "new", "random", "invert"];
    let entries: Vec<Entry> = names.iter().enumerate().map(|(i, n)| entry(&n[..1], n, i == st.sort)).collect();
    if let Some(i) = guide(ui, &entries, true) {
        st.sort = i;
    }
    ui.add_space(12.0);
    ui.weak("actions");
    let mut entries = vec![entry("a", "add", false), entry("q", "queue", false), entry("n", "new", false)];
    entries.extend(
        ["Night drives", "Jazz", "Concentration"]
            .iter()
            .enumerate()
            .map(|(i, p)| ((i + 1).to_string(), p.to_string(), false)),
    );
    guide(ui, &entries, false);
    ui.add_space(12.0);
    ui.weak("many entries wrap");
    let names =
        ["artist", "title", "year", "new", "random", "invert", "length", "played", "added", "genre", "composer"];
    let entries: Vec<Entry> = names.iter().map(|n| entry(&n[..1], n, false)).collect();
    guide(ui, &entries, true);
}

/// The pair list: details (a name and its value, one very long, one empty) and keybinds (an action and its key at the
/// right).
pub(super) fn pair_list(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let size = body(ui);
    ui.weak("details");
    let details = pairs(&[
        ("title", "Teardrop"),
        ("artist", "Massive Attack"),
        ("year", "1998"),
        ("path", "Massive Attack/Mezzanine (1998) [FLAC 24-96 remaster, deluxe edition]/01 - Angel.flac"),
        ("comment", ""),
    ]);
    list(ui, &details, size, false);
    ui.add_space(12.0);
    ui.weak("keys");
    let keys =
        pairs(&[("Search", "f"), ("Sort", "s"), ("Options", ";"), ("Switch the view", "v"), ("Zoom in", "Ctrl +")]);
    list(ui, &keys, size, true);
}

/// The boxless search field.
pub(super) fn search(ui: &mut Ui, st: &mut State, _: &Ctx) {
    let first = !std::mem::replace(&mut st.focus, true);
    let mut focus = first;
    field(ui, Input::search(&mut st.query).clear_on_escape(false), egui::Id::unique("gallery-search"), &mut focus);
}

/// Owned pairs from literals.
pub(super) fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

/// Apps for the hub specimen: name and description, one too long for its tile, one without.
pub(super) const APPS: &[(&str, &str)] = &[
    ("Calculator", "Do the sums"),
    ("Files", "Browse the file system"),
    ("Firefox", "Web browser"),
    ("GNU Image Manipulation Program", "Create images and edit photographs"),
    ("mpdgrid", "Music player for mpd"),
    ("Settings", "Sound, network, display"),
    ("Telegram", "Messaging"),
    ("Terminal", "rio, a GPU terminal emulator"),
    ("Zed", ""),
];

/// A picture in a box: a cover, one that has not loaded, an icon, a missing icon.
pub(super) fn pictures(ui: &mut Ui, st: &mut State, _: &Ctx) {
    let cover = st.cover(ui.ctx(), 0);
    let icon = fake::icon(ui.ctx(), &mut st.covers, u64::MAX);
    let size = egui::Vec2::splat(160.0);
    ui.horizontal_wrapped(|ui| {
        for picture in [
            Picture::Texture(&cover),
            Picture::Blank,
            Picture::Icon(Some(&icon), hub::ICON),
            Picture::Icon(None, hub::ICON),
        ] {
            image::show(ui, picture, size, Sense::hover());
        }
    });
}

/// The lines for when there is nothing to show, or something went wrong.
pub(super) fn notes(ui: &mut Ui, _: &mut State, _: &Ctx) {
    note(ui, "No playlists yet");
    ui.add_space(12.0);
    error(ui, "Could not connect to MPD at 127.0.0.1:6600: Connection refused (os error 111). Retrying every second.");
}
