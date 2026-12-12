# `player/egui/src/input.rs`

What the keyboard and the pointer do. The methods are `impl App` blocks, working on the fields `App` shares with the crate.
`deskkit::input` (`deskkit/ui/docs/input.md`) says which key was pressed; this says what it means given what is open and
focused.

- Tab is dropped by `deskkit::input::drop_tab` before egui turns it into keyboard-focus navigation between widgets; `movement` and `arrow` are `deskkit::input`'s too.
- `input(ui, env, two_pages)`: notes whether a space was typed (`spaced`) and gives every event to `on_event`; then the
  events that are ours are removed from egui's input (plain arrows, except while naming a playlist; every key but Esc
  while the keybinds or the options are open without a text field) so widgets behind do not react.
- `pointed(ui)`: the pointer did something this frame (`deskkit::focus::pointed`) and `mouse_focus` is on (goes into `Env`).
- `focus_under_pointer`: focuses the page the pointer moves over (`deskkit::focus::follow_pointer`), by `App::regions` (the pages' rectangles, recorded when the split view is drawn); nothing while a search is being typed.
- `move_focus` (the Shift + motion binds): in the split view the page that lies that way (`Regions::towards`; nothing if none does), in the single view the other page.
- `playback` (next, previous, seek, Space), `movement` (what counts as a move).

## Key routing (`on_event`)
`deskkit::routing::command` (`deskkit/ui/docs/routing.md`) says what a key asks for; the list below is what the player does with it. In this order, first match wins:
1. The keybinds pane is open: the help key and Esc close it; otherwise only `playback`.
2. Options are open: a playback key they have no use for (`Options::takes`) plays; anything else goes to
   `Options::handle`, and a chosen action runs. While a playlist is being named, everything goes to the options.
3. A move (`movement`: Enter and the up/down arrows, the left/right arrows while typing a search, the motion keys while
   no prompt takes letters). It goes to the focused page's `Prompt::nav`; a page without a highlight gets one first
   (`ensure_item`), and then Enter does no more, nor does a move in the queue. The sort list ignores moves.
4. The `view`, `help`, `options` and Shift + motion keys, while no prompt takes letters.
5. `playback`, unless the search field has the keyboard, or the sort list is open and the key is a letter or digit.
6. Esc with no prompt open: drop the focused page's highlight.
7. Anything else goes to the focused page (`page_handle`): search, sort, Esc inside a prompt, sort letters.

Test: the motion keys and the arrows move alike, and the left/right arrows only while typing.
