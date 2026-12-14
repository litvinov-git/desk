# `player/egui/src/app.rs`

The player as a view: it owns the player connection, the two pages and everything the keys and the layout depend on.
It is the library's `Player` (`lib.rs`): `frame` draws it into a `Ui`, in the window of `main.rs` (which implements
`eframe::App`, and keeps the zoom, the saved view and the scroll tuning) or inside the hub. What the keyboard and the pointer do is in
`input.rs` (`input.md`).

## State (`App`)
| Field | Meaning |
| --- | --- |
| `view` | `View::Split` (both pages) or `View::Single` (one page). Saved in `state.toml`. |
| `focus` | The page the keys act on, always one of the two; in the single view also the page shown. Whether it has a highlighted item is the page's own (`Prompt::item`). |
| `albums`, `np` | The two pages' state (`albums::State`, `now_playing::State`). |
| `options`, `help` | The pane open in Now playing's place, if any: the options, or the keybinds. |
| `keys`, `mouse_focus`, `sides`, `now_playing_scale` | From the config. |
| `spaced`, `wide` | Facts of the last frame that `input.rs` needs: a space was typed; the window is wider than tall. |
| `backend`, `covers`, `playbar` | The player connection, the cover loader, the seek drag. |

## One frame (`ui`)
1. (In `main.rs`, before it: scroll tuning and remembering the zoom; after it: saving the view.)
2. Snapshot of the player (`Backend::shared`): albums, queue, status, error, stored playlists. Build the `Env`.
3. Without a song there is only the album grid, so the focus is Albums.
4. `input` (`input.md`): routes this frame's key events, before anything is drawn.
5. The playbar (`deskkit::playbar::panel`: the bottom panel, its progress line its top edge).
6. `pages`: lays out the page(s) or the pane and returns what a click on an option chose.
7. Carry out a chosen option (`run_option`); if a page answered an options request, open the options pane.

## Layout (`pages`)
- Split view with a song: Now playing (or a pane) in a panel sized and placed by `deskkit::layout::side_panel` (`deskkit/ui/docs/layout.md`), the
  albums in the central panel. `App::regions` records where the two pages were drawn; `focus_under_pointer` focuses the page the pointer moves over (config `mouse_focus`).
- Otherwise one thing fills the window: the pane, Now playing (single view) or the albums.
