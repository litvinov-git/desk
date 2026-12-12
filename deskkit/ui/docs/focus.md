# `deskkit/ui/src/focus.rs`

Which region has the focus. `Regions<R>` and `Area` are plain rectangles (which region is under a point, which is nearest in a direction; tests); the rest is egui glue.

- `area(rect)`: an egui `Rect` as an `Area`.
- `under_pointer(ui, pointed, &regions)`: the region the pointer moved into this frame (only when `pointed`: the pointer
  moved or clicked, config `mouse_focus`), so a focus change by key is not undone by a pointer at rest.
- `moved(event, keys, from, &regions)`: where the focus goes on a Shift + motion key: the neighbour of `from` that way.
- An app records its regions each frame (`Regions::clear`, `add`) and keeps the focus itself (the player's `Focus`, the
  gallery's `Region`).

`pointed(ui)`: the pointer moved or clicked this frame. `follow_pointer` moves the focus to the region under it, not
while a search is typed.
