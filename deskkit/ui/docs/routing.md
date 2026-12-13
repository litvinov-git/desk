# `deskkit/ui/src/routing.rs`

What a key event means to an app with a focused page that has a `Prompt`: the routing the player and the gallery share.

- `command(keys, event, prompt) -> Command` sorts an event. `prompt` is the focused page's (`None` for a page without one).
  In this order: a move (`input::movement`: Enter, the arrows, the motion letters), then, while the prompt takes letters
  (search typed, sort list open), `Other`; otherwise `View`, `Help`, `Options`, `Focus(direction)` (Shift + motion), `Leave`
  (Esc with no prompt open) and `Other` (the prompt's own keys and the app's).
- `closes_help(keys, event)`: the help key or Esc, for an open keybinds list.
- What each command does is the app's: the player opens the item's options, the gallery its tweak panel; the player's
  playback keys are tried by the app before `Other`/`Leave` act. `Prompt::bring_back` (a move key first brings a lost
  highlight back; Enter then does no more) and `Prompt::go` (record the move, not in the sort list) are the shared halves.

## A list, and a page that is one

`list_event(keys, event, prompt) -> Listed` is the keys of the focused list: moves and Enter, search, sort and Esc; it
returns a sort letter, or that the keybinds list or the item's options were asked for.

`single_list(ui, keys, prompt, help) -> Option<char>`, called before drawing, gives a page that is one list or grid the
desktop's keys (`list_event`, with the Left and Right arrows too, which such a page has no other use for, and the keybinds
list) and returns the sort letter picked. `take_used(ui, help)` takes the events the lists used out of the input.
`single_list_help(keys, sorts)` is that page's keybinds list, `closes_help` closes it.

The hub has two lists side by side: it asks `focus::moved` first (Shift + motion, also while a search is typed; the typed
capital is then dropped), then `list_event` or `Tasks::event` for the one with the focus.

Tests: keys are sorted into commands, a typed search leaves only moves and Esc to the prompt, a page without a prompt.
