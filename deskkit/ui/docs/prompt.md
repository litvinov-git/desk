# `deskkit/ui/src/prompt.rs`

The highlight model every list and grid shares: the search field, the sort list and the highlighted item. One highlight
serves the keys and the pointer, drawn as hover. mpdgrid's pages hold a `Prompt<Target>` (`player/egui/src/pages/prompt.rs` is
only the alias), the gallery's specimens a `Prompt<()>`.

## `Prompt<T>`
`T` is what the options are asked for (`ask_options` / `answer_options` / `take_target`). `Prompt::lit()` starts with the first item highlighted.
`mode` (`Idle`, `Search`, `Sort`), `query`, the highlight `selected`, and the moves, Enter and scroll flags waiting for the page.

- `handle(event, keys: &Keymap) -> Out`:
  - the search key opens the search, from nothing, from the sort list or from a search whose field was left;
  - the sort key opens the sort list (closing a search that was left) and, pressed again, closes it;
  - Esc leaves the search field if something is typed in it, otherwise closes the search or the sort list;
  - in the sort list any other letter comes back as `Out::Sort(char)` for the page to interpret.
- `bring_back()`: a move key first brings a lost highlight back (returns whether it had to). `go(nav)`: `nav` unless the sort list is open (`routing.md`).
- `nav(nav)`: records a move or Enter. `frame(len, cols) -> Frame` applies them: the new `selected`, `enter`, and `Frame::scroll`
  (to the top after a new search, to the highlight after a move).
- `field_shown()`: the search field is drawn only while it is in use: open and typed into, or holding a text (left with Esc,
  it stays while something is typed). Otherwise it is hidden and takes no room (the page's list starts where it would have). `open_search()` (the search key) shows it,
  empty, with its hint; `type_at_once()` makes the search take letters from the start without showing it: the first letter
  typed shows it (`search_box` sees the text coming, so the field and its first letter appear in one frame), and Esc with nothing
  typed closes it. Closing the search ends both.
- `controls(ui, salt, sorts) -> Option<char>`: the search field (FastFrame `Input::search`, no box; a change resets the
  highlight and the scroll) or the sort key guide (`widgets.md`), whichever is open. A clicked entry returns its letter, so
  the page handles a click and a key the same way. `INVERT` is the invert letter on both pages.
- `matches(items)`: the search's matches, `None` without a search text (`searching()`). `highlighted(focused)`: the item to
  mark.
- `typing`: the open search field has the keyboard. Esc takes it away (a second Esc closes); `controls` keeps it in step
  with the field's focus (`follow`, which asks egui's memory, so a window in the background does not redraw for ever).
- `point(pointed, response, i)`: the pointer moving over an item highlights it.
- `close_after_play()`: Enter played the highlighted item; a search closes. `done_sorting()` closes the sort list.
- `ask_options` / `answer_options` / `take_target`: the options request (see `options.rs`).
- `takes_text()` is true while the search field has the keyboard (Space types a space; the motion keys type letters).
- Test: the search and sort keys and the two Escapes, with the window in front and in the background.

## Notes
- Both pages hold a `Prompt`, so searching, sorting and moving behave identically on the grid and on the queue.
- The search text is cleared (and the list scrolled to the top) when the search closes.

`search_box(ui, salt, rect, font, hint, focused) -> bool` is the search for a page that draws its own box (the hub): it
draws the text with `hint` in it while empty, only while the field is shown, and returns whether it is, so the page paints
its plate (`hub::search_field`) and places the list. A search typed into at once keeps an unseen input (no caret) so that
its first letter arrives.
`leave_field` stops typing and keeps the search.
