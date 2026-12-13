# `deskkit/ui/src/monitor.rs`

The hub's first column: the machine, on black, parted by rules that fade out towards both ends. It is `WIDTH` (440)
units wide, drawn as wide as the column it is given. Ported from `deskkit/mockup/free/filled.html`. The gallery's
specimens are `system stats`, `system stats bare` (radios off, muted, one disk, long device names, things missing) and
`system stats idle` (nothing connected over Bluetooth).

`show(ui, Time { time, date }, Shown { reading, history, status })` fills the room left in `ui`. Top to bottom:

- the time, large; the battery (glyph filled to the charge; the time left, "Plugged in" or the percentage) over the date;
- the processors: temperature and frequency; a tray of slabs, one a processor, each filled from the front to its load
  (the tray keeps its size for any number); the total use and the memory's beside it;
- Wi-Fi (name, signal and band, "off" or "not connected") with the traffic both ways and a line each; beside it
  Bluetooth and up to four devices with a glyph by kind (`system::DeviceKind`), battery and a short bar ("+n" for more,
  "none connected" or "off" without any: paired devices are not listed);
- brightness, volume and microphone side by side; muted is an empty bar and "off";
- what the disks read and write, and a row for each. A single disk has no name and is on that one line.

**Size.** The sections are spread from the column's head to its foot (70 and 80 of the draft's 1080), the room between
them equal. Positions inside a section are the draft's; `Page` maps them to the screen. What the machine does not have is
left out, and in a low room the sections that do not fit are dropped from the foot up. There are no words for headings:
the glyphs are `glyph.rs`. Colours are `theme::quiet`, the text is the bundled Figtree (`theme::figtree`). The processes
are `tasks.md`.

The design has no swap, load average, per processor percentages or watts.
