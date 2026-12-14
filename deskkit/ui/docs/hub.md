# `deskkit/ui/src/hub.rs`

The hub's look and layout, ported from `deskkit/mockup/free/focus-box.html`: three columns on black, the machine
(`monitor.md`), the applications and the processes (`tasks.md`). There are no boxes: a thin line parts the columns
(`separators`), and the list that has the keys is told by its highlight. A list's card has no title: it starts with its
search box. The colours are `theme::oled`, the font the desktop's.

- `look(ui, wallpaper)`: the colours, and the ground: black, or the picture covering the screen (lists then do not fade
  out at their ends, which would be a dark band over it).
- `columns(screen, processes) -> Columns { scale, machine, apps, tasks }`: the columns' rectangles, 556, 720 and 556 wide, 20 apart
  and 24 from the edges on the draft's 1920x1080, `scale` times that on another screen; a wider screen keeps the three in
  its middle. Where they would be drawn under 0.6 of the draft, the machine is left out, then the processes. Without
  `processes` (the hub's default; its config turns it on) there is no third column and the apps stay where they are; where only the apps and the
  processes fitted, the apps take the middle.
- `Pen`: what the cards are drawn with: text at a weight, plates and borders with round corners, a card and its title,
  bars, glyphs, key pills. Sizes are the draft's, grown by its `unit`.
- `foot(keymap, Doing) -> Vec<Hint>`: the hints at a list's foot: find, sort and help while browsing, none while its
  search is typed, another column has the keys or an order is being picked. `Doing::of(prompt, focused, help)` says which.
  A key is hinted in one place, and only while pressing it does something: the foot is the place for find, sort and
  help; a choice with a name of its own on screen (a sort chip, a column's name, a process's action) carries its key
  itself, underlined, while it is asked for. The search box carries none.
- `hints(ui, pen, card, hints)`: the bar of key pills at a card's foot, in as many lines as they take; with none, no
  line. A click on a pill does what its key does: `clicked(ctx)` gives the app that press once, to handle with the
  frame's keys.
- `chip(...)`: a choice with a name, filled while in use; its key is underlined in it when the caller gives one, which is
  only while that key would do something (not on the order in use, unless that undoes its inversion).
- `search_frame(pen, card, typed)`: the box around a search; the field in it is `Prompt::search_box`.
- `search_hint(count, one, many)`: what an empty search box says, "Search 45 applications…". How many there are is told
  there and nowhere else; a state that matters more goes there too (a network card with Wi-Fi off).
- `apps_card(...)`: the apps' card around its list: the search, in whose place the sort chips are while an order is being
  picked (a click sorts), and the hints. Returns the list's room and the chip clicked.
- `list_ui(ui, room, salt)`: a list's `Ui`, with an id of its own so that two lists do not share a scroll position.
- `card(...)`: a card in the apps' place for a list with no orders (actions, networks, outputs): search, an optional
  head line (`head_line`), the foot without "Sort" and with the list's own hints. `unsorted_event` is its keys: `routing::list_event` without the sort.
- `action_row(ui, unit, lit, name, about, glyph)`: one of the hub's actions as an app's row, a line drawing for its icon.
- `app_row(ui, unit, lit, name, about, icon)`: the icon (`ICON`, 36 units) or the name's first letter, the name and what
  it is. The highlighted row has a plate. The whole row is clicked.
- `command_row(ui, unit, lit, command)`: a typed command as a row among the apps.
- `keys(ui, rect, scale, keymap, sorts, processes)`: the keybinds list in the machine's place, those between the columns
  and on a process included where there is a processes' column.

`unit` is the scale with the UI zoom: the cards stay, what is listed follows Ctrl +/-. The hub binary (`hub/`) uses all of
it; the gallery's `hub`, `hub processes`, `hub command`, `hub wallpaper`, `hub keys` and `hub tasks …`, `hub actions …`, `hub networks …`, `hub outputs …` specimens are the same on fake data.
