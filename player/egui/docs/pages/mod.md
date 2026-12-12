# `player/egui/src/pages/mod.rs`

Shared helpers for the pages, and the module list: `albums`, `help`, `now_playing`, `options`, `prompt` (the alias of
`deskkit::prompt::Prompt<Target>`).

- `Env`: what the pages draw from: the library (`albums`), the `queue`, the stored `playlists`, the queue position that is
  `playing`, whether the pointer did something (`pointed`) and the `np_scale`; `current()` is the playing song. Built once per frame by the app.
- `draw_cover(ui, cover, side, px, sense, covers)`: fetches the cover's texture and draws it with `deskkit::page::cover`.
- `cover_page(ui, cover, covers, details)`: `deskkit::page::cover_page` with the player's cover. Now playing and the options
  pane both use it, so the cover is the same size in both. `text_size` is `deskkit::page`'s, as are the headings (`deskkit/ui/docs/page.md`).
- `fmt_time` (`3:07`, `1:12:30` from an hour on; used for every time shown) is `deskkit::text::fmt_time`.
