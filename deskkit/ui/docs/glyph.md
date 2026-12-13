# `deskkit/ui/src/glyph.rs`

The line drawings that stand for words in the hub's panel. `paint(painter, glyph, centre, size, color)` draws a `Glyph`
on a 16 pt square grid scaled to `size`, with strokes of 1.375 pt. There is no icon font. The shapes are those of the
`GLYPH` table in `deskkit/mockup/free/narrow.html`, plus `Mic` and `Muted`.
`Search`, `Shift` and `Enter` were added for the hub's search boxes and key caps.
