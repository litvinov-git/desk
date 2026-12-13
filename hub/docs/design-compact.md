# Hub look "compact": saved, not yet ported

**Superseded** by [levels](design-levels.md); its rules and porting notes still apply.

Saved on 2026-12-13 at the user's request ("very good"). It comes after [quiet](design-quiet.md) and replaces it as the
direction: the same sheet, colours, type, processor figure, search field and apps, with compact widgets and glyphs
instead of the long meters.

- Draft, the source of the numbers: `deskkit/mockup/free/compact.html` (open in a browser; 1920x1080, free-form SVG).
  Its `GLYPH` table has every glyph's path (16x16, 1.4 px stroke).
- Picture: `deskkit/mockup/ref/hub-compact.png` (fake data, this machine's icons).
- Font, colours, sizes: as in [quiet](design-quiet.md#look).

## The left column, top to bottom
| Section | Content |
| --- | --- |
| Time | time, date |
| Processor | CPU glyph; temperature and frequency at the right; the core cradle; total and graph |
| Gauges | one row of 5: battery (time left), speaker, microphone, brightness, memory (used) |
| Disks | disk glyph with read and write rates beside it (no graphs); a row per mount: used / total and a 130x8 bar |
| Connections | left: Wi-Fi name, signal and frequency; down and up rates with graphs. Right: Bluetooth glyph on top, a row per device: its type's glyph, name, battery % and a 30x8 bar |
| Processes | count, uptime, CPU and memory per process, glyphs as column heads |

A gauge is a three-quarter arc (radius 27, 4 px) round its glyph with **one** line under it, never two.

**One partition only:** no separate rows. The mount, its used / total and its bar go on the same line as the disk
glyph and the read and write rates (shown by `free/sound.html?disks=1`). The section is then one line high and what
follows moves up (the draft does not do that: it leaves the space empty).

## What the user asked to leave out
Load average; per-core numbers; the second line under gauges (so no labels, no power draw, no memory total).
Swap is not shown: its gauge was removed because the user took its two-arrow glyph for network data. They were told;
do not bring it back unasked.

## Porting
As in [quiet](design-quiet.md#porting). In addition, the device glyphs need BlueZ's `Icon` property in
`system::Bluetooth` (a plain Bluetooth glyph when a device has none).
