# The hub's look before the cards

It was built from `deskkit/mockup/free/filled.html` (open it in a browser; fake data, drawn at 1920x1080). How the code draws it:
`deskkit/ui/docs/hub.md`, `monitor.md`, `tasks.md`, `glyph.md`. This file says what the design is after, so a change does
not undo it.

## Aim

Calm, elegant and modern, readable before quiet, and never sweet.

## Decided, with the user

- Three columns, equally wide and all filled: the machine, the applications as a list, the processes.
- Black, greys, no accent and no blue; colour comes only from the app icons.
- Figtree, not heavy. Square corners, no boxes or cards around things. The one plate is behind the highlight of the focused
  list, which is also how the focus shows.
- Sections are parted by room and by faint rules that fade out towards their ends. No full lines.
- Glyphs instead of words where a glyph reads at once. At most one line of text under a thing.
- Compact graphics, not bars across the column. No rings or other round gauges, no switches.
- One figure, the processors' tray. The other readings are numbers, short bars and two small graphs.
- No per processor percentages, load average or swap. No CPU graph over time.
- Cpu and memory read the same size. The battery sits with the time, as time left.
- A machine with one partition shows it on the line of the disks' I/O.
- The columns fill the height of the screen and grow with it.
- The search field is deskkit's usual one.

## Not drawn

The draft shows a 1920x1080 screen with everything present. What the code does elsewhere is its own choice and open to
redrawing: things missing or off, more devices than fit, a narrow or low screen (the machine is left out first, then the
processes), other counts of processors, the keybinds list, a process's actions and errors in the processes' head. With no
Bluetooth device connected it says "none connected".

## Where the build differs

- The search field is deskkit's usual one, its text smaller than the draft's rows; the draft draws a larger glass.
- Digits have their own widths: the draft asks for tabular figures, which egui cannot switch on.

## Earlier drafts

`design-a5.md`, `design-quiet.md`, `design-compact.md`, `design-levels.md` and `design-list.md` are the steps that led here, kept for their
reasoning. None is current.
