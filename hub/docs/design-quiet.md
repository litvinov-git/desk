# Hub look "quiet": saved, not yet ported

**Superseded** by [compact](design-compact.md); its look and porting notes still apply.

Saved on 2026-12-12 at the user's request ("very good"). It comes after [A5](design-a5.md) and replaces it as the
direction: A5's type and colours on a ruled drawing sheet with one isometric figure, after raycast.com.

- Draft, the source of the numbers: `deskkit/mockup/free/quiet.html` (open in a browser; 1920x1080). It is free-form
  SVG, not limited to what the mockup kit allows.
- Picture: `deskkit/mockup/ref/hub-quiet.png` (fake data, this machine's icons).
- Font: `deskkit/mockup/fonts/Figtree.ttf` (SIL OFL beside it).

## Look
| What | Value |
| --- | --- |
| Background | `#000000` |
| Text: value and heading / label and detail | `#dcdce0` / `#77777f`; the time is white |
| Rules (frame and between sections) | `#161619`, 1 px, running to the screen's edges |
| Meter fill / track | `#a9a9b1` / `#1d1d21`, 250x4 |
| Highlight plate | `#1b1b1f`, square |
| Sizes | time 104 (500); 12% 40 (600); date 17; heading 15 (600); row, app name 14-15 |
| Search | deskkit's existing field: glyph and text, no box, no line |

No colour but the app icons. Two widgets only, the meter row and the line graph, and one figure: a cradle with a cell
per core, filled along its length by the load (no per-core numbers). Temperature, CPU frequency and load are in the
processor heading. Rows share one column grid: name at x+24, middle at x+160, value at the right.

Layout: left column x 48..696 with sections time, processor, battery/volume/brightness, storage, connections,
processes; apps right of it, 6x5 cells, icons 80.

## Porting
As in [A5](design-a5.md#porting) (deskkit and gallery, the bundled font, the palette reaching every app, larger
screens, the states not drawn). In addition: the figure is filled polygons computed from the core loads, and needs a
layout for other core counts.
