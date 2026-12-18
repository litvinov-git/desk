# `deskkit/ui/src/lib.rs`

`deskkit`: the pieces the desktop apps share, on top of egui and FastFrame. Apps depend on it as `deskkit.workspace = true`.

- Look: `theme` (palette, shape, metrics), `file` (a theme file with live reload).
- Input and the highlight model: `keys` (`keys.md`: `Bind` and `Keymap`, the keybinds every app has: search, sort, help, view, options, motion), `nav` (`Direction`: up, left, down, right; `Nav`: a move or Enter), `input` (keys matched against egui events), `prompt` (search, sort and the highlighted item),
  `focus` (which region has the focus; `Regions<R>` is plain rectangles, the rest is egui glue), `search` (`fuzzy(items, query)`: the indices matching, best first: each word of the query a piece of the text, or an abbreviation that starts at a word and passes over at most 3 letters inside one; `weighted` the same over several texts per item, only the heaviest abbreviatable), `text` (`fmt_time`: `3:07`, `1:12:30`; `capitalized`; `size`, `rate`, `ghz`, `duration`: how a number of bytes, a clock rate and a time are written everywhere), `routing` (what a key event asks for, shared by the apps' `on_event`).
- Tools in the apps' place: `card` (`card.md`): their card, head line, chips, confirmation, list and level control.
- Components: `widgets` (the one widget set, `widgets.md`: text, pills, rows, bars, sliders, the key guide, the inline field), `fields` (name and value rows edited in place, `fields.md`), `items` (a list or a grid with the highlight built in), `grid`
  (its tiles), `image` (a picture: texture, loaded image or blank), `page` (a picture with details), `playbar`, `hub` (the hub's look, app rows and columns), `mini` (the mini hub's card and header), `monitor` (the hub's machine column), `tasks` (its processes), `actions`, `networks`, `outputs` (`menu.md`: what takes the apps' place), `bluetooth` (its devices, `bluetooth.md`), `clips` (the clipboard's history, `clips.md`), `notification` (popups and the center, `notification.md`), `windows` (`windows.md`), `pictures` (the wallpapers, `pictures.md`), `glyph` (its line drawings), `layout` (margins and
  the side panel).
- The machine: `system` (processor, memory, disk, network, battery and process readings).
- Screens drawn without a GPU: `password` (the field), `lock` (the lock screen), `grant` (the grant prompt), `capture`
  (the screenshot overlay), `raster` (egui painted on the CPU).

The player's `mpdgrid-core` uses `keys`, `nav`, `search` and `text` directly (no re-exports). The `gallery` crate (`deskkit/gallery/docs/overview.md`) shows all of them on fake data, in every state the apps have, and is navigated with the same keys.
