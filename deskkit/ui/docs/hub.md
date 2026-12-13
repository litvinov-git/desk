# `deskkit/ui/src/hub.rs`

The hub's look and layout, ported from `deskkit/mockup/free/focus-box.html`: three columns on black, the machine
(`monitor.md`), the applications and the processes (`tasks.md`). The one box is a round-cornered one around the list that
has the keys. Only the hub looks like this; the
colours are `theme::oled`, the font the desktop's.

- `look(ui)`: the colours, and the black ground.
- `columns(screen) -> Columns { scale, machine, apps, tasks }`: the columns' rectangles, 556, 720 and 556 wide, 20 apart
  and 24 from the edges on the draft's 1920x1080, `scale` times that on another screen; a wider screen keeps the three in
  its middle. Where they would be drawn under 0.6 of the draft, the machine is left out, then the processes.
- `Pen`: what the cards are drawn with: text at a weight, plates and borders with round corners, a card and its title,
  bars, glyphs, key caps. Sizes are the draft's, grown by its `unit`.
- `foot(keymap, Doing, &Foot) -> Vec<Hint>`: the keys that do something in a list as it is now: searching, picking an
  order, browsing, or, without the keys, only the one that brings them there. `Doing::of(prompt, focused, help)` says
  which; an app gives what Enter does, its orders and the two lists' names (`Foot`). The processes' open actions have
  hints of their own (`tasks.md`).
- `hints(pen, card, hints)`: the bar of keys at a card's foot, in as many lines as they take. `caps(bind)` writes a key
  as its caps; Shift and Enter are drawn (`glyph.rs`), as not every font has their marks.
- `chip(...)`: a choice with a name, filled while in use, with its key while the choices are asked for.
- `search_frame(pen, card, typed, key)`: the box around a search; the field in it is `Prompt::search_box`.
- `apps_card(...)`: the apps' card around its list: title, search, the sort chips (a click sorts), the hints. Returns the
  list's room and the chip clicked.
- `list_ui(ui, room, salt)`: a list's `Ui`, with an id of its own so that two lists do not share a scroll position.
- `app_row(ui, unit, lit, name, about, icon)`: the icon (`ICON`, 36 units) or the name's first letter, the name and what
  it is. The highlighted row has a plate and the mark of Enter. The whole row is clicked.
- `keys(ui, rect, scale, keymap, sorts)`: the keybinds list in the machine's place, those between the columns and on a process
  included.

`unit` is the scale with the UI zoom: the cards stay, what is listed follows Ctrl +/-. The hub binary (`hub/`) uses all of
it; the gallery's `hub`, `hub keys` and `hub tasks …` specimens are the same on fake data.
