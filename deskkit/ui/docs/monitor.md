# `deskkit/ui/src/monitor.rs`

The machine at a glance, as `btop` shows it but quiet: the hub's side panel. Ported from the draft `system-stats`
(`HUB.panel` in `deskkit/mockup/drafts/hub-parts.js`); the gallery's specimen is `system stats`.

`show(ui, Time { time, date }, &Reading, &History)` fills the room left in `ui`:

- the clock (`hub::clock`), sized by the panel;
- CPU: total, frequency, temperature, load; a graph of the last `system::HISTORY` readings; each processor;
- memory and swap; up to three disks and what is read and written; network down and up with a graph each, scaled to its
  own largest; the battery with its power and the time left;
- processes by CPU (memory where equal): as many rows as the room below has, none under three.

A section that does not fit is left out. A wide, low room (a tall window's top panel) holds two columns. The graphs are
columns on a base line, filled with `widgets.active.bg_fill` under a 1 pt cap in the weak colour; meters are 3 pt bars.
No new theme tokens. Section names strong, numbers monospace and weak, all at 11 pt.
