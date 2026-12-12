# `deskkit/ui/src/widgets.rs`

The pieces that look and behave alike wherever they appear. Use these rather than laying out another one.

- `guide(ui, entries, choice) -> Option<usize>`: a key guide on a centred line, with no heading and no keycaps: each
  name has its key underlined, its first letter (a key that is not, a playlist's digit, is written before the name).
  `Entry = (key, name, current)`; the current entry is underlined as a whole, and in a `choice` (the sorts, not the
  options' actions) the others are dimmed. Names are body size, like the search field's text. When one line
  is not enough, the entries are shared evenly between as few lines as they fit on, as a centred grid whose entries
  line up. Returns the clicked entry. `guide_height(ui, entries)` is the height it will take, for a bar that has to be
  made room for first.
- `entry(key, name, current)`: an entry with its name capitalized.
- `rows(ui, len, size)`, `row(ui, size, lead, text, trail_w, background)`, `soft(ui)`: the one row every list is made of: a
  muted lead column, the text, and room at the right. The queue, the details and the keybinds all use it.
- `numbered_row(ui, size, n, title, trail, marked, lit)`: a numbered row: number, title and a monospace text at the right (a
  duration, a count); a `marked` row (the one playing) has its own background and brighter title, the highlighted row the
  hover background.
- `list(ui, pairs, size, keys)`: pairs as rows: a name and its value or, with `keys`, the action and its key (muted) at
  the right. Used by the options pane's details and the keybinds pane.
- `field(ui, input, id, focus)`: a boxless text field that takes the keyboard once. Used by search and the new playlist.
- `capitalized(label)`: a capital first letter. `paint_text(ui, rect, text, size, color)`: one line, centred vertically,
  cut with "…".
- Sizes that were constants (the guide's line height and gap, a row's height as a multiple of its text) are the theme's
  `Metrics` (`deskkit/ui/docs/theme.md`), so they can be tuned live.

`note(ui, text)` is the muted centred line where there is nothing to show; `error(ui, text)` what went wrong, in the
error colour.
