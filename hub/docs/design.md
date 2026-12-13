# The hub's look

Built from `deskkit/mockup/free/focus-box.html` (open it in a browser; fake data, drawn at 1920x1080). How the code draws it:
`deskkit/ui/docs/hub.md`, `monitor.md`, `tasks.md`, `glyph.md`. This file says what the design is after, so a change does
not undo it.

## Aim

A classic, modern dark desktop, asked for as such: the earlier design's rules (square, no boxes, its own font) were set
aside on purpose. The keys stayed.

## Decided, with the user

- Three columns: the machine, the applications as a list, the processes. The middle one is the widest.
- Monochrome, in the colours of the OLED Firefox theme: pure black, thin grey borders. The app icons keep their colours.
- One box only (the user's choice, among drafts with other ways to part the columns): around the list that has the keys.
  Titles and spacing part the rest.
- The keys at a list's foot are the ones that work now; the other list shows only the key that leads to it.
- The processors are the tray of slabs from the earlier design, not rings.
- No CPU / memory switch over the processes: the columns' names order them.
- Sliders for brightness, volume and microphone; search boxes; sort chips.
- The apps are sorted by most used (the default), name or newest. No random order. The processes are listed by memory.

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
