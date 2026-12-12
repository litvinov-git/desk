# `deskkit/ui/src/playbar.rs`

The bar at the bottom: a progress line, three buttons, the song name and the time. It only draws: `Data { playing, elapsed,
total, name }` in, `Out { seek, prev, toggle, next, name }` out (what was clicked); the app sends the commands.

- `show(ui, state, &Data) -> Out`. mpdgrid's `player/egui/src/playbar.rs` feeds it the player's status and turns the `Out`
  into `Cmd`s; a click on the name toggles the focus.
- The **progress line** is FastFrame's `Slider` (thumb only on hover). The slider is taller than its bar, so it is placed in a
  child ui that starts above the playbar's top edge, on a foreground layer, and only the bar's height is reserved: the bar
  sits exactly on the edge and the buttons start right under it, with the hover thumb drawn over both sides. The child is
  clipped just below the thumb, so it takes only the top few points of the buttons' clicks. A seek is sent when the pointer is let go (`Slider::committed`); while dragging, the
  position shown is the dragged one (`State::drag`).
- The **buttons** (previous, play/pause, next) are drawn with shapes (`Icon`, `paint_icon`), because FastFrame's icon set has
  no skip icons.
- The **time** is monospace, so it does not jitter as the digits change.
- The time is measured each frame and the name gets the room that is left, so times with hours fit.
- Constant: `ROW_H` (row height).

`panel` puts the bar at the bottom of the window (no margin, no separator); `show` draws it where it is called.
