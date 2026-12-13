# The hub's look

Built from `deskkit/mockup/free/narrow.html` (open it in a browser; fake data, drawn at 1920x1080). How the code draws it:
`deskkit/ui/docs/hub.md`, `monitor.md`, `glyph.md`. This file says what the design is after, so a change does not undo it.

## Aim

Calm, elegant and modern, readable before quiet, and never sweet.

## Decided, with the user

- Black, greys, no accent and no blue; colour comes only from the app icons.
- Figtree, not heavy. Square corners, no boxes or cards around things. The one plate is behind the highlighted app.
- Sections are parted by room and by faint rules that fade out towards their ends. No full lines.
- Glyphs instead of words where a glyph reads at once. At most one line of text under a thing.
- Compact graphics, not bars across the column. No rings or other round gauges, no switches.
- One figure, the processors' tray. The other readings are numbers, short bars and two small graphs.
- No per processor percentages, load average or swap. No CPU graph over time.
- Cpu and memory read the same size. The battery sits with the time, as time left.
- A machine with one partition shows it on the line of the disks' I/O.
- The panel stretches the whole height of the screen: it grows with the screen instead of leaving its foot empty. The
  apps do not.
- The search field is deskkit's usual one.

## Not drawn

The draft shows a 1920x1080 screen with everything present. What the code does elsewhere is its own choice and open to
redrawing: things missing or off, more devices than fit, a low or zoomed window (processes go first, then sections from
the foot), a tall screen (the panel goes on top and loses much of itself), other counts of processors, the keybinds list (which
does not grow with the screen as the panel does). With no Bluetooth device connected it says "none connected".

## Where the build differs

- The search field has its line while it is typed in; the draft has none.
- Digits have their own widths: the draft asks for tabular figures, which egui cannot switch on.

## Earlier drafts

`design-a5.md`, `design-quiet.md`, `design-compact.md` and `design-levels.md` are the steps that led here, kept for their
reasoning. None is current.
