# `deskkit/ui/src/hub.rs`

The hub's look and layout, ported from `deskkit/mockup/free/filled.html`. Its columns are the machine (`monitor.md`), the
applications and the processes (`tasks.md`).

The hub alone has its own look: a black ground and the greys of `theme::quiet`, no accent, and the bundled Figtree. The
other apps keep the theme's. The theme file does not change these colours.

- `look(ui)`: the colours and the font, and the black ground.
- `columns(screen) -> Columns { scale, machine, apps, tasks }`: 560 units each, 72 apart and 48 from the sides on the
  draft's 1920x1080, `scale` times that on another screen; a wider screen keeps the three in its middle. Where they would
  be drawn under 0.6 of the draft, the machine is left out, then the processes.
- `column(ui, rect, size)`: a child of `ui` for one column, its body text `size` points.
- `head(ui, rect, scale, controls)`: the band above the apps' list where the search field or the sort guide opens, so the
  list does not move when they close.
- `list(ui, rect, scale, size)` and `row_height(unit)`: the apps' list's `Ui` (with an id of its own, so it does not
  scroll with the processes') and how high a row is. `unit` is the scale
  with the UI zoom: the columns stay, what is listed follows Ctrl +/-.
- `app_row(ui, unit, lit, name, about, icon)`: the icon (`ICON`, 40 units) or the name's first letter, the name and what
  it is. The highlighted row has a plate and the mark of Enter. The whole row is clicked.
- `keys(ui, keymap, sorts)`: the keybinds list, those between the columns and on a process included.

The hub binary (`hub/`) uses all of it; the gallery's `hub`, `hub keys` and `hub tasks …` specimens are the same on fake
data.
