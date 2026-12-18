# `deskkit/ui/src/card.rs`

What the tools that take the apps' place are all made of. A new tool is a `Card`, a `Say` or chips on its head line and a
list kept by `Rows`; it does not draw a button, a confirmation, a row or a level of its own. Everything is laid out by
egui with the pieces of `widgets.md`, in points.

- `Card { salt, hint, taken, covered, head, more }`: the card: search, head line, key hints at the foot. `taken` while
  something over the list has the keys (no hints), `covered` while a password or a PIN is typed (no search). The search is drawn only while it is in use (`hub::search_field`); without it the head line and the list start `hub::PROMPT` higher. `show`
  returns `Parts { head, body, doing }`: the `Ui` of the head line (laid out from the left), the `Ui` under it for the
  list, and what the list is doing (`hub::Doing`).
- `Say` (`Quiet`, `Plain`, `Error`): the words on the head line, where there is nothing to pick.
- `Chip::new(what, name).key(..).on(..)`, `chips(ui, all)`, `chips_width(ui, all)`: pills with a name, its key
  underlined while it would do something, filled while in use (`widgets::pill`: the one look of a choice, a named button
  and a key hint). A group on the head line starts at its left (`chips`), a tool's buttons end it (`ends(ui, all, rest)`,
  where `rest` fills what is left of the line).
- `verbs(name, detail, chips)`: the head line of an item whose verbs are open.
- `confirm(question, yes, no)`: the head line that asks before something that cannot be taken back (forgetting a device
  or a network, clearing the clipboard). The answers are at the right end, away from what asked, `no` outermost.
- `letter(keys, event, prompt, picks) -> Letter`: what a key is to open verbs or a question: a letter picks (a held key
  does not), Esc closes, a move key closes and moves, anything else stays.
- `list(ui, prompt, place, len, height, row)`: the list with the desktop's highlight. Its rows are `widgets::item`.
- `Rows<K>`: the base of a list of things told apart by a `K` (a window's id, a device's address, a network): the
  highlight goes with its thing when a new list orders them differently. `key(keys, event, prompt)` takes the list's keys
  (the options key asks for the highlighted thing's verbs); `show(ui, place, prompt, what, height, empty, row)` draws the
  list or `empty` and returns `Picks`: what Enter or a click picked, whose verbs are wanted (also a right click), what was
  middle clicked and what the highlight is on. `choose` puts the highlight on a thing.
- `Level`: a volume or a brightness: the round button that mutes, the slider, the figure or "Muted", laid out in the
  width given (without room for a slider, the button and the figure). Used by the machine column, the mini hub and the sound tool; `sound_glyph` is their icon.
