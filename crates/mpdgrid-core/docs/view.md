# `crates/core/src/view.rs`

Small types for the layout and the keys:

- `View`: `Split` (Now playing and the albums together; which side is which is `layout.md`) or `Single` (one page). Saved in the state.
- `Focus`: `Albums` or `NowPlaying`, the page the keys act on (and the page shown in the single view).
- `Direction` and `Nav` live in `deskkit_core::nav` (`docs/deskkit-core/lib.md`): up, left, down,
  right (the order of the keymap's `motion` list), its `step()` on a list and whether it `is_backward()` (towards the first
  page); `Nav` is a `Move(Direction)` or `Enter`.
- `toggled()` on `View` and `Focus`. Test: they flip back.
