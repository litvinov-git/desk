# `deskkit/ui/src/monitor.rs`

The hub's side panel: one column (`WIDTH`, 440 pt at the draft's scale) on black, parted by rules that fade out towards both ends. Ported from
`deskkit/mockup/free/narrow.html`, whose positions it keeps. The gallery's specimens are `system stats` and
`system stats bare` (radios off, muted, one disk, long device names, things missing) and `system stats idle` (nothing
connected over Bluetooth) and `system stats by memory`.

`show(ui, Time { time, date }, Shown { reading, history, status, order })` fills the room left in `ui`. It returns the
`system::ProcessOrder` picked by a click on the glyph at the head of the processes' CPU or memory column; the glyph of
the order in use is bright. Top to bottom:

- the time, large; the battery (glyph filled to the charge; the time left, "Plugged in" or the percentage) over the date;
- the processors: temperature and frequency; a tray of slabs, one a processor, each filled from the front to its load
  (the tray keeps its size for any number); the total use and the memory's beside it; tasks, uptime and up to five
  processes;
- Wi-Fi (name, signal and band, "off" or "not connected") with the traffic both ways and a line each; beside it
  Bluetooth and up to four devices with a glyph by kind (`system::DeviceKind`), battery and a short bar ("+n" for more, "none connected" or "off" without any: paired devices are not listed);
- brightness, volume and microphone side by side; muted is an empty bar and "off";
- what the disks read and write, and a row for each. A single disk has no name and is on that one line.

**Size.** The draft is for a screen 1080 pt high. `scale(room)` draws everything that much larger or smaller on another
height (no smaller than 0.75, no wider than half the window), and the space left is shared between the sections, so the
last one ends at the foot. Positions in the code are the draft's; `Page` maps them to the screen.

What the machine does not have is left out. In a low room the processes get fewer rows, then the sections that do not fit
are dropped from the foot up. There are no words for headings: the glyphs are `glyph.rs`. Colours are `theme::quiet`, the
text is the bundled Figtree (`theme::figtree`).

The design has no swap, load average, per processor percentages or watts.
