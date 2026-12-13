# The hub's look

Built from `deskkit/mockup/free/classic.html` (open it in a browser; fake data, drawn at 1920x1080). How the code draws it:
`deskkit/ui/docs/hub.md`, `monitor.md`, `tasks.md`, `glyph.md`. This file says what the design is after, so a change does
not undo it.

## Aim

A classic, modern dark desktop, asked for as such: the earlier design's rules (square, no boxes, its own font) were set
aside on purpose. The keys stayed.

## Decided, with the user

- Three columns: the machine, the applications as a list, the processes. The middle one is the widest.
- Monochrome, in the colours of the OLED Firefox theme: pure black, thin grey borders. The app icons keep their colours.
- Cards with round corners and titles; the focused one has a lighter border.
- The processors are the tray of slabs from the earlier design, not rings.
- No CPU / memory switch over the processes: the columns' names order them.
- Sliders for brightness, volume and microphone; search boxes; sort chips; the keys written at the foot of each list.
- The apps are sorted by name, newest or most used. No random order.

## Not drawn

The draft shows a 1920x1080 screen with everything present. What the code does elsewhere is its own choice and open to
redrawing: things missing or off, a narrow or low screen (the machine is left out first, then the processes), other
counts of processors, the keys list, a sort being picked, a process's actions and errors.

## Where the build differs

- Shift and Enter on the key caps are line drawings, not characters.
- With `s` pressed, the chips and the columns' names show their keys.

## Earlier designs

`design-a5.md`, `design-quiet.md`, `design-compact.md`, `design-levels.md`, `design-list.md` and
`design-quiet-columns.md` are what led here, kept for their reasoning. None is current.
