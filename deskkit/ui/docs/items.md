# `deskkit/ui/src/items.rs`

A list or a grid of items with the highlight model built in. The page gives the item count and draws one item; it gets back
the position of the item that was picked (Enter on the highlight, or a click). The highlight, the moves, the scrolling to the
highlight and the pointer taking it are `Prompt`'s (`deskkit/ui/docs/prompt.md`), so every list and grid of every app behaves
the same. A pick asks for another frame (the page usually closes a search after it: `Prompt::close_after_play`).

- `list(ui, prompt, focused, pointed, len, size, row) -> Option<usize>`: rows of text `size`; `row(ui, i, lit)` draws row
  `i` (`lit`: it has the highlight) and returns its response (`widgets::row`, `numbered_row`).
- `list_measured(ui, prompt, focused, pointed, len, estimate, row)`: the same for rows as high as what they hold (a row not drawn
  yet counts as `estimate` points); the notification center's cards.
- `grid(ui, prompt, focused, pointed, len, opts, tile) -> Option<usize>`: tiles sized by `grid::Opts`; `tile(ui, i, fit, lit)`
  draws tile `i` (`grid::cell`) and returns its response.
- The caller keeps what is its own: which items are shown and in what order (search matches, sort), what a pick does, and the
  options request (`Prompt::answer_options`, after the call: `prompt.selected` is the highlight).
- Used by the player's albums (`grid`) and queue (`list`) and by the gallery's specimens and sidebar.
