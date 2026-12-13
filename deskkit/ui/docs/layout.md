# `deskkit/ui/src/layout.rs`

Where the pages go: the margins and the side panel of the split view (Now playing in the player; the
hub splits its own page, `hub.md`). What it must look like is
in `UI.md` (section 3).

- `Sides { right, bottom }`: the sides the side panel takes in a wide / tall window (player config `now_playing_right`,
  `now_playing_bottom`). `side_first(wide, sides)`: whether it is the first page.
- `separator(ui, side, rest, sides)`: the thin line between the two pages of the split view, in the middle of the gap;
  call it after both pages. Test: `the_line_parts_the_two_pages`.
- `page(style, playbar)`: a page's frame, with `MARGIN` (15 pt) around it and none at the bottom above the playbar.
- `grid(style, playbar)`: the same for the album grid, less `grid::SPARE` on the right, in every view.
- `side_panel(style, avail, sides, full)`: the panel (side and size) and its frame. `full`: a list without a cover is shown in it (the keybinds) and keeps the half. The size is half the window, or
  less to fit the cover: in a wide window the width follows the height-limited cover (`MIN_SIDE_PANEL` at least; the
  keybinds keep the half), in a tall one the height follows the width-limited cover. Test: `the_panel_fits_its_cover`.
