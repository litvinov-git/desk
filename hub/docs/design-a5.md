# Hub look "A5": chosen, not yet ported

**Superseded** by [quiet](design-quiet.md) later the same day; its porting notes still apply.

Chosen on 2026-12-12 after several rounds of mockups. The goal in the user's words: "modern and readable yet
minimalistic and quiet dark". References: TIDAL's mobile dark theme, Onkyo HF Player, the OLED Firefox theme.

- Draft, the source of the numbers: `deskkit/mockup/drafts/hub-a5.js` (`just deskkit::mockup`, or
  `index.html?only=look-a5&size=1920x1080`). It is hand-placed for 1920x1080 and has no `data-el` marks, so
  "Copy layout spec" and `just deskkit::compare` do not work for it as it is.
- Picture: `deskkit/mockup/ref/hub-a5.png` (fake data, this machine's icons).
- Font: `deskkit/mockup/fonts/Figtree.ttf` (variable, SIL OFL: `Figtree-LICENSE.txt` beside it).

## Look
| What | Value |
| --- | --- |
| Background | `#000000` |
| Text / secondary | `#ffffff` / `#a5a5ac` |
| Highlight plate (the only filled block) | `#26262a`, square |
| Bar track / fill | `#303035` / white; meters 10 px thick, core bars 46 px tall |
| Font | Figtree: 600 clock and headings, 500 names and values, 400 secondary. Tabular figures |
| Sizes | clock 104; date 22; heading 22; status value 17; app name, search 16; row 15; detail 14; note 13; core % 12 |
| Icons | 22 px outline, 1.5 px stroke, white, nothing around them |
| Corners, boxes, rules | square; no cards, no separators; the search field keeps a 2 px underline |

## Layout at 1920x1080
Left column 560 wide, gap 64, then 7 app columns of 160; the whole is centred (x0 = 88). Cells are 160x188, the
highlight 148x176, icons 96.

Left, top to bottom: clock and date; status (Wi-Fi | Bluetooth, one line per connected device with its battery at the
right; Volume | Brightness; Battery with a bar); **Storage** (memory, swap, disks in two columns, disk I/O in the
heading's note); **Processor** (frequency, temperature, load in the note; total and graph; one bar per core; network
rates and graph); **Processes** (tasks and uptime in the note).

## Porting
- All of it goes in deskkit (`monitor.rs`, `hub.rs`, `theme.rs`) with gallery specimens; see the `deskkit` skill.
- `theme::install` uses the desktop's UI font (`fastframe_fonts::FontSetup`). This look ships Figtree instead
  (`FontSetup::local_font` / `primary`). Check whether egui selects weights of a variable font; if not, ship static
  400/500/600 files as separate families. Keep the system fallbacks for other scripts.
- The palette, the black background and the font apply to every app: look at the player, lock and grant prompt, and
  update the skill's "Look" rules and `player/UI.md` where they disagree. The grant prompt's planned bundled font
  (`compositor/docs/control.md`, decision 7) can be this one.
- Larger screens (the user's is 2560x1440): more app columns and rows, not wider margins. Not drawn.
- The draft shows 4 processes; the panel may fill the height that is left, as it does now.
- States not drawn: Wi-Fi off or absent, no Bluetooth device, more devices than fit, muted volume, no battery, no
  brightness control, many cores or disks, long names, a short window, search typed, sort guide, help. Keep the
  current behaviour (`deskkit/ui/docs/monitor.md`, `hub.md`) in this style.

## State of the tree
The hub work of the same day (player-like grid, search and sort; the status panel with Wi-Fi, Bluetooth, volume and
brightness; zoom fix) is the base for this and was uncommitted when this was written.

The other drafts (`hub-looks.js`, `hub-solid.js`, `fonts-try/`, `free/blueprint.html`) are explorations, not part of
this design.
