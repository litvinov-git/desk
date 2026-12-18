# `deskkit/ui/src/hub.rs`

The hub's look and layout, ported from `deskkit/mockup/free/focus-box.html`: three columns on black, the machine
(`monitor.md`), the applications and the processes (`tasks.md`). There are no boxes: a thin line parts the columns
(`separators`), and the list that has the keys is told by its highlight. A list's card has no title: it starts with its
search box. Colours, corners and fonts are the theme's (`theme.md`), and every size is in points, so Ctrl +/- grows all
of it alike.

- `look(ui, wallpaper)`: the ground: the theme's, or the picture covering the screen (lists then do not fade out at
  their ends, which would be a dark band over it).
- `columns(screen, processes) -> Columns { machine, apps, tasks }`: the columns' rectangles, 556, 720 and 556 wide, 20
  apart and 24 from the edges; a wider screen keeps the three in its middle and a larger one does not make them larger. A
  narrower screen narrows them alike; where that would take them under 0.6 of their width, the machine is left out, then
  the processes. Without `processes` (the hub's default; its config turns it on) there is no third column and the apps
  stay where they are; where only the apps and the processes fitted, the apps take the middle.
- `columns_with(screen, processes, notifications) -> Columns { machine, apps, notifications, tasks }`: as `columns`, with the
  notification center (`notification.md`) as the third column, and the processes' as the fourth where both are asked (then
  there are four places, so each is narrower on a screen of 1920). A narrow screen leaves out the machine, then the processes,
  then the center. `separators` draws a line between all there are.
- `Extra { processes, notifications }`: which columns `keys` (the keybinds list) tells the keys of.
- `Mark`, `Entry`, `app_row`, `action_row`, `command_row`, `beside_row`: the rows of the apps, the actions, a typed
  command and the windows: a mark (an icon, a drawing or a letter), a name and a muted line.
- `foot(keymap, Doing) -> Vec<Hint>`: the hints at a list's foot: find, sort and help while browsing, none while its
  search is typed, another column has the keys or an order is being picked. `Doing::of(prompt, focused, help)` says which.
  A key is hinted in one place, and only while pressing it does something: the foot is the place for find, sort and
  help; a choice with a name of its own on screen (a sort chip, a column's name, a process's action) carries its key
  itself, underlined, while it is asked for. The search box carries none.
- `hints(ui, card, hints)`: the bar of key pills at a card's foot, in as many lines as they take; with none, no
  line. Enter, Esc and Space are written with no key (they need no guide). A click on a pill does what its key does: `clicked(ctx)` gives the app that press once, to handle with the
  frame's keys.
- The pills of the hints and of a choice are `widgets::pill`, as `card::chips` lays them out.
- `search_rect(card)`, `search_field(ui, rect, prompt, salt, hint, focused) -> bool`: a search's place and its box, with the glass,
  drawn only while the search is in use (`Prompt::field_shown`; hidden at first, the first letter or `f` shows it). Returns
  whether it is; if not, it took no room and what is under it starts `PROMPT` (56 pt) higher. Decision: the list moves in one
  frame, not animated (instant and idle); with a first letter it is refiltered at that moment anyway.
- `search_hint(count, one, many)`: what an empty search box says, "Search 45 applications…". How many there are is told
  there and nowhere else; a state that matters more goes there too (a network card with Wi-Fi off).
- `apps_card(...)`: the apps' card around its list (the one the big hub and the mini hub both draw, without a title over it): the search (while shown), in whose place the sort chips are while an order is being
  picked (a click sorts), and the hints. Returns the list's room and the chip clicked.
- `list_ui(ui, room, salt)`: a list's `Ui`. Its id is made of `salt` alone, not of what was drawn before it, so a row
  pressed while its column takes the keys (and grows hints) is still the same row when the button is released.
- `unsorted_event` is the keys of a list with no orders: `routing::list_event` without the sort.

The hub binary (`hub/`) uses all of
it; the gallery's `hub`, `hub processes`, `hub command`, `hub wallpaper`, `hub keys` and `hub tasks …`, `hub actions …`, `hub networks …`, `hub outputs …` specimens are the same on fake data.
