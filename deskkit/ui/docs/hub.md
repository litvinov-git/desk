# `deskkit/ui/src/hub.rs`

The hub's pieces, ported from the drafts `app-results`, `clock`, `system-stats`, `hub-centred`, `hub-split`,
`hub-corner` (`deskkit/mockup/drafts/`, shared builders in `hub-parts.js`).

- `result_row(ui, &Result { name, description, icon }, lit)`: 44 pt row, a 28 pt icon (a flat square without one), the name
  (body, soft) and under it the description (0.85 body, weak). `lit` is the highlight.
- `clock(ui, time, date, align)`: the time at 96 pt, the date at 15 pt, weak; `Align::Center` or `Align::Min`.
- `stats(ui, &[Stat { label, value, fraction }], battery, align)`: label (small), value (body), both weak, and a
  48 x 2 pt bar, 20 pt high, 28 pt between stats; the battery, if any, follows as `battery.md`'s indicator.
- `slots(Arrangement, area) -> Slots` and `place(ui, rect, add)`: where the three parts go. `Arrangement::{Centred, Split,
  Corner}`; the numbers are measured from the drafts. A hub that wants another arrangement adds a draft first.
- The search field itself is `widgets::field` with `Input::search`, as everywhere.

The hub binary (`hub/`) uses all of it; the gallery shows each piece and each arrangement on fake data.
