# The hub's look

Built from `deskkit/mockup/free/focus-box.html` (open it in a browser; fake data, drawn at 1920x1080). How the code draws it:
`deskkit/ui/docs/hub.md`, `monitor.md`, `tasks.md`, `glyph.md`. This file says what the design is after, so a change does
not undo it.

## Aim

A classic, modern dark desktop, asked for as such: the earlier design's rules (square, no boxes, its own font) were set
aside on purpose. The keys stayed.

## Decided, with the user

- Columns: the machine and the applications as a list, the processes if asked for. The middle one is the widest.
- Monochrome, in the colours of the OLED Firefox theme: pure black, thin grey lines. The app icons keep their colours.
- No boxes (the user's choice): a thin line parts the columns, and the list that has the keys is told by its highlight.
- A list's card has no title (the user's choice, for the room): how many it lists is said in its empty search box, which is shown only while a search is in use (the user's choice: hidden fields take no room; the list starts at the card's top and moves down when the field appears).
- The sort chips are there only while an order is being picked, in the search box's place (the user's choice).
- The keys at a list's foot are the ones that work now and that one cannot guess; the other list shows none. A key is
  shown once: what has a name on screen (a sort chip, a column's name, a process's action) carries its key itself, and
  the foot does not repeat it. The search boxes carry no key, and there is no separate "Sort" pill (the user's choice).
- The processes' column is off by default (`processes = true` brings it); the apps stay in the middle. The action `top`
  shows the processes in the apps' place either way.
- The processors are upright bars, the mini hub's, not rings (the user's choice; before, a tray of slabs).
- No CPU / memory switch over the processes: the columns' names order them.
- Sliders for brightness, volume and microphone; search boxes; sort chips.
- A wallpaper may replace the black (the user's choice), dimmed and blurred as `theme.toml` or `hub.toml` says; nothing else changes.
- The apps are sorted by most used (the default, "Often"), name or newest. No random order. The processes are listed by memory.

## Not drawn

The draft shows a 1920x1080 screen with everything present. What the code does elsewhere is its own choice and open to
redrawing: things missing or off, a narrow or low screen (the machine is left out first, then the processes), other
counts of processors, the keys list, a sort being picked, a process's actions and errors.

## Where the build differs

- Key hints are pills with the key underlined in the name; none for Enter, Esc, the arrows or the motion keys.
- With `s` pressed, the chips and the columns' names show their keys, and the foot is empty.
- The draft has a key cap in each search box; the build has none.

## Earlier designs

`design-a5.md`, `design-quiet.md`, `design-compact.md`, `design-levels.md`, `design-list.md` and
`design-quiet-columns.md` are what led here, kept for their reasoning. None is current.
