# `player/egui/src/pages/albums.rs`

The album grid.

## State
`State { prompt: Prompt, sort, reverse, seed, played }` (`played` tells the app the queue was replaced). `handle(event, keys)` passes an event to the prompt. `sort(letter)` applies a sort
letter, typed or clicked (`a`, `t`, `y`, `n`, `r`; `i` inverts), and closes the sort list; a new sort undoes the inversion, and
`Random` reshuffles.

## `show(ui, state, focused, env, covers, backend)`
1. The search field and the sort list, drawn above the grid only while open (`Prompt::controls`).
2. The list: every album in the sort order, or, with a search, the fuzzy matches best first.
3. `items::grid` (`deskkit/ui/docs/items.md`) with `grid::Opts::default()` (`deskkit/ui/docs/grid.md`: columns from 180 pt, the covers
   stretched to fill the row less `SPARE`) draws the tiles and gives back the album that was picked, by Enter on the highlight or
   a click. A pick plays it (`Cmd::PlayAlbum`) and closes a search.
4. The options request, if any, is answered here (after the grid): the highlighted album when the grid has the keyboard, else
   the album of the playing song.
5. `cell` fetches the cover's texture and draws it with `grid::cell`: the name, the artist and the hover-coloured outline on
   the highlighted one.

## Details
- The grid uses one gap for rows and columns, so the cell height is shortened by (gap - item spacing) to keep the row pitch
  the text height (`TEXT_H`) was tuned for.
- Thumbnails come in 128 px steps (`thumb_px`).
- The sort list's letters are fixed here; the search/sort/options keys come from `[keys]`.
