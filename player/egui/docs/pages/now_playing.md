# `player/egui/src/pages/now_playing.rs`

The cover and the queue. A wide pane puts the cover on the left and the songs on the right; a tall one puts the cover on top.

## State
`State { prompt, random, inverted }` (the same prompts as the grid; the last two are the sort the guide underlines). `focus_playing(position)` puts the highlight on the playing song when the
page gets a highlight it did not have. `handle` passes events to the prompt; a sort letter reorders the queue.
The guide underlines the last sort used (and Invert, if inverted since); before any, number. Playing an album from the grid resets it to number.

## Drawing (`show`, `tracks`)
- The album name and artist as a centred heading (`deskkit::page::list_heading`), then the search field or the sort list (only while open), then the rows.
- The artist and the rows use `text_size`: the same size as the text under the albums' covers (times `now_playing_scale`).
  The album title is bigger.
- The rows are `items::list` (`deskkit/ui/docs/items.md`; FastFrame `VirtualList`, fixed row height, only the rows in view are drawn), which gives back the song that was picked (Enter or a click: play it, close a search). `numbered_row` draws one: number, title,
  monospace duration, its own fill for the playing song and the hover fill for the highlight.
- A search shows the fuzzy matches (title, artist, album), best first, with their queue numbers. Enter plays the highlighted
  one (`Cmd::PlayPos`) and closes the search.

## Sorting the queue (`reorder`)
Letters `n` (number: disc, track, file), `r` (random: the playing song first, the rest shuffled) and `i` (invert) compute the
new order as song ids and send `Cmd::Order`; the playing song keeps playing. This changes MPD's real queue.
