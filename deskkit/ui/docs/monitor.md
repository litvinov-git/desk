# `deskkit/ui/src/monitor.rs`

The hub's first column: the machine, a part for each thing, with no boxes around them. Ported from
`deskkit/mockup/free/focus-box.html`. The gallery's
specimens are `system stats`, `system stats bare` (radios off, muted, one disk, long device names, things missing) and
`system stats idle` (nothing connected over Bluetooth).

`show(ui, rect, unit, Time { time, date }, Shown { reading, history, status }) -> Option<Set>` draws the column in `rect`.
Top to bottom:

- the time, large, and the date; beside them the battery: percentage and time left, "plugged in" or the
  percentage alone;
- **System**: temperature and frequency; a tray of slabs, one a processor, each filled from the front to its load (the
  tray keeps its size for any number); the total use and the memory's beside it;
- **Network**: signal and band; Wi-Fi (name; "Connected", "Not connected" or "Off"); each way the rate and a
  graph of the last readings; up to four Bluetooth devices with a glyph by kind (`system::DeviceKind`) and a battery bar
  or "Connected" ("and n more"), or a line saying there is none;
- brightness, volume and microphone, each a `card::Level`; muted is a dim button and "Muted";
- **Storage**: what the disks read and write, and a row for each.

A slider is dragged or clicked, and the button of the volume and the microphone mutes: `Set` asks for it, and the app
does it. There are no keys for these yet. The brightness has no mute.

What the machine does not have is left out, with its part if nothing is left in it. The disks stand at the column's
foot, level with the key hints beside; in a low column the parts that do not fit are dropped from the foot up. The processes are `tasks.md`.
