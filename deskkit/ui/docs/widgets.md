# `deskkit/ui/src/widgets.rs`

The pieces that look and behave alike wherever they appear: the one widget set of every app. Use these rather than
laying out another one. All are plain egui, in points.

- Colours of the theme: `ink`, `dim`, `soft`, `raise`, `ground`, `outline`, `focus_line`.
- Text: `label` (one line, cut with "…"), `caps` and `heading(ui, title, beside)` (a part's name in small capitals),
  `text` (painted at a point, for a drawing), `rich`, `marked` (a letter underlined).
- `pill(ui, name, key, on)`, `pill_width`: a choice, a named button, a key hint.
- `item(ui, height, lit, add)`: a list's row, a round plate while lit. It is filled from the right: `column(ui, width,
  add)` for what ends at a place, then `leading(ui, add)` for the rest from the left.
- `named` (a name and a muted line), `icon`, `bar`, `slider`, `round` (a round button), `plate`.
- `cores(ui, loads, size)`: each processor's load as a bar, numbered up to 16.

- `guide(ui, entries, choice) -> Option<usize>`: a key guide on a centred line of pills, with no heading and no keycaps:
  each name has its key underlined, its first letter (a key that is not, a playlist's digit, is written before the
  name); the rest of the name is dimmed. `Entry = (key, name, current)`; in a `choice` (the sorts, not the options'
  actions) the current entry's pill is filled. The pills reach into the gaps, so they take no room. Names are body size,
  like the search field's text. When one line is not enough, the entries are shared evenly between as few lines as they
  fit on, as a centred grid whose entries line up. Returns the clicked entry. `guide_height(ui, entries)` is the height
  it will take, for a bar that has to be made room for first.
- `outline(ui)` is the colour of thin borders, `focus_line(ui)` of a field that has the keyboard.
- `entry(key, name, current)`: an entry with its name capitalized.
- `rows(ui, len, size)`, `row(ui, size, lead, text, trail_w, background)`, `soft(ui)`: the one row every list is made of: a
  muted lead column, the text, and room at the right. The queue, the details and the keybinds all use it.
- `numbered_row(ui, size, n, title, trail, marked, lit)`: a numbered row: number, title and a muted text at the right (a
  duration, a count); a `marked` row (the one playing) has its own background and brighter title, the highlighted row the
  hover background.
- `list(ui, pairs, size, keys)`: pairs as rows: a name and its value or, with `keys`, the action and its key, on a cap, at
  the right. Used by the options pane's details and the keybinds pane.
- `field(ui, input, id, focus)`: a text field on a round plate that takes the keyboard once. Used by search and the new playlist.
- `capitalized(label)`: a capital first letter. `paint_text(ui, rect, text, size, color)`: one line, centred vertically,
  cut with "…".
- Sizes that were constants (the guide's line height and gap, a row's height as a multiple of its text) are the theme's
  `Metrics` (`deskkit/ui/docs/theme.md`), so they can be tuned live.

`note(ui, text)` is the muted centred line where there is nothing to show; `error(ui, text)` what went wrong, in the
error colour.
