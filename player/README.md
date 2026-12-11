# mpdgrid
A gravely fast music player for people who listen in albums and prefer visually mute, keyboard-driven UX.

![mpdgrid showing the album grid next to the now playing page](screenshot.png)

### Layouts
Split view (above) or one page at a time (`v`); the layout follows the shape and size of the window.

| One page: the album grid | Options for an album (`;`) |
| --- | --- |
| ![The album grid filling the window](screenshots/grid.jpg) | ![An album's actions and details next to the grid](screenshots/options.jpg) |
| **Sorting (`s`)** | **Keybinds (`?`)** |
| ![The sort keys above the album grid](screenshots/sort.jpg) | ![The list of keybinds next to the grid](screenshots/keys.jpg) |

<p>
  <img src="screenshots/small-single.jpg" width="25%" alt="A small narrow window showing Now playing alone">
</p>

## Origin
Technically, this is an mpd frontend (so not an actual player) built on rust, egui and fastframe. It has a simple config and caches the album covers to launch instantly. It's a tool I wanted for my own use and practice of agentic development, shared in case it is useful to someone else. This app is also used as a testing ground to determine which framework would be best to use for a larger project: egui (`main`), Qt Quick (`qt`) and Slint (`slint`).
[BENCHMARKS.md](BENCHMARKS.md) compares them: startup time, memory, CPU and GPU use, large libraries, how much code each took, and how well each
would take new features.

## Usage
You need a running MPD with your music in its database, and a recent Rust toolchain (FastFrame needs Rust 1.98+).

```
cargo run --release
```

On the first run a config is created at `~/.config/mpdgrid/config.toml`. Set `music_dir` to the same directory as `music_directory` in your `mpd.conf`.

The window shows Now playing and the albums side by side (stacked in a tall window); `now_playing_right` and `now_playing_bottom` in the config swap which side is which. One of them has the focus (move the pointer over the other, or press `Shift` with a motion key), and the keys act on it.

### Keys
| Key | What it does |
| --- | --- |
| `n` / `p` | Next / previous song. |
| Left / Right arrow | Seek 5 seconds back / forward. |
| `v` | Switch between the side-by-side view and one page at a time. The choice is remembered. |
| `i` `j` `k` `l` | Move the highlight (up, left, down, right); the up and down arrows move too. |
| `Shift` + `i` `j` `k` `l` | Focus the page that way: up or left, down or right. Clicking the bar at the bottom switches too. |
| `Enter` | Play the highlighted album or song. |
| `Space` | Play or pause. |
| `f` | Search the focused page, the albums or the songs of the queue: a field opens and the list is fuzzy-filtered as you type. `Enter` plays the best match (or the one you moved to with the arrows). `Esc` leaves the field, a second `Esc` closes the search, and `s` then goes straight to sorting. |
| `s` | Sort the focused page by a single letter. Albums: `A` artist, `T` title, `Y` year, `N` new, `R` random, `I` inverts the order. The queue: `N` number (the album's order), `R` random, `I` invert. `f` goes from the sort list to the search. Sorting the queue reorders MPD's queue; the song that is playing keeps playing. |
| `;` | Options for the highlighted album or song (see below). |
| `?` | List the keybinds. |
| `Esc` | Close what is open, then clear the highlight. |
| `Ctrl` `+` / `-` | Zoom. The scale is remembered unless the config sets `ui_scale`. |

The keys `f`, `s`, `?`, `v`, `;` and the motion keys (`motion = ["i", "j", "k", "l"]`) can be changed in the `[keys]` section of the config, to single keys or combos such as `ctrl+f` or `alt+shift+s`. A key pressed with a modifier that no bind asks for does nothing.

The keys work on any keyboard layout: a Latin layout uses its own letters, others (Russian, Greek, ...) the US positions.

### Options
`;` replaces Now playing with a pane showing the cover and the highlighted album or song, or the one that is playing when nothing is highlighted (after `Esc`). The options are on top:
- `A` adds it to a stored playlist (pick one with `1` to `9`),
- `Q` adds it to the end of the queue,
- `N` starts a new stored playlist with it (type the name and press `Enter`).

Under them is a list of what is known about the item: every tag, the length, when it was added, the path. `Esc` goes back a step or closes the pane.
