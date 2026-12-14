# `deskkit/ui/src/card.rs`

What the tools that take the apps' place are all made of. A new tool is a `Card`, a `Say` or chips on its head line and a
`list` of `row`s; it does not draw a button, a confirmation or a level of its own.

- `Card { salt, hint, taken, covered, head, more }`: the card: search, head line, key hints at the foot. `taken` while
  something over the list has the keys (no hints), `covered` while a password or a PIN is typed (no search). `show`
  returns the list's room and what the list is doing (`hub::Doing`).
- `Say` (`Quiet`, `Plain`, `Error`): the words on the head line, where there is nothing to pick.
- `chip`, `chip_width`, `Chip`, `chips`, `chips_end`, `chips_width`: a pill with a name, its key underlined while it
  would do something, filled while in use. The one look of a choice, a named button and a key hint. A group on the head
  line starts at its left (`chips`, at `at`), a tool's buttons end it (`chips_end`).
- `verbs(name, detail, chips)`: the head line of an item whose verbs are open.
- `confirm(question, yes, no)`: the head line that asks before something that cannot be taken back (forgetting a device
  or a network, clearing the clipboard). The answers are at the right end, away from what asked, `no` outermost.
- `letter(keys, event, prompt, picks) -> Letter`: what a key is to open verbs or a question: a letter picks (a held key
  does not), Esc closes, a move key closes and moves, anything else stays.
- `list(..)`, `row(ui, unit, height, lit)`: the list with the desktop's highlight, and its row: a round plate while lit.
- `Level`: a volume or a brightness: the round button that mutes, the slider, the figure or "Muted". The caller places
  the three. Used by the machine column, the mini hub and the sound tool; `sound_glyph` is their icon.
