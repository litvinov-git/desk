# Looks for a solid dark ground: five drafts

Drafts only, nothing is built. The complaint: without a wallpaper most fullscreen hub designs look bad and depressing
on a solid dark colour. These leave the deskkit's look (black, grey, no accent, hairlines) on purpose; `design.md` is
still what the hub is built from.

Open `deskkit/mockup/free/solid-N-*.html` in a browser (fluid, fake data, offline, fonts from `deskkit/mockup/fonts/`).
Pictures at 1920x1080 are in `deskkit/mockup/ref/hub-solid-N.png`; each was also looked at in 2560x1440. The app icons
are original stand-ins: the hub shows the real ones, which vary more in shape and weight.

## Why the current look is depressing on a flat fill

- Pure black or near-black with neutral grey has no temperature: it reads as a screen that is off.
- Little hierarchy: apart from the clock nearly everything is 12-15 px grey on black.
- No mass. Everything is a hairline, a thin bar or small text, so the eye has nothing to rest on, and the empty space
  looks left over. The wallpaper used to supply mass, colour and depth.
- The only colour is in the app icons, which sit like stickers on a void.

Every draft therefore has a tinted ground (never `#000000`), one or two very large things, and something that fills the
role of the picture.

## The five

| | Instead of the wallpaper | Ground | Other colours | Type |
|---|---|---|---|---|
| 1 `clay` | Tonal sheets, two filled blocks | `#221d1c` | sheets `#2e2826` `#3b3431`, ink `#f3e9e1`, mute `#a2938a`, apricot `#eca57c`, sage `#b4c49a`, sky `#9db9cc` | Figtree 500-700, clock 132 |
| 2 `editorial` | Typography itself | `#162034` | ink `#f1e9d8`, mute `#98a1b6`, rules `#33405c`, ochre `#e8a46c` | Newsreader (light and italic), Figtree small capitals; clock ~300 |
| 3 `ridges` | The machine's history as a landscape | `#17172b` | iris `#a39cf0` on `#4a4592`, teal `#7cc7cf` on `#27607a`, rose `#f09aa8` on `#8a3f67`, sand `#efc48f` | Outfit 200-400, clock 184 |
| 4 `signal` | Huge numerals and dot matrices | `#1c1e1d` | keys `#272a28`, ink `#eeede6`, mute `#868a83`, one orange `#ff7a3d` | Geist and Geist Mono, clock ~220 |
| 5 `mosaic` | The applications' own colours | `#1f1b24` | bar `#2a2531`, ink `#f4f0f6`, mute `#978fa1`, tiles mixed from each icon | Figtree, clock 88 |

### 1. Clay
Depth from three steps of one warm hue and a soft shadow; the time and the battery are solid colour blocks, so the eye
has two places to start. Controls are thick filled pills. Closest to the columns the hub has now: the middle sheet can
hold the Space menu and the tools, the right one the processes. Risk: rounded and warm is near the "too sweet" the
user rejected once; less radius (28 to 16) and a greyer apricot would calm it.

### 2. Editorial
A very large serif clock, the machine written as two short paragraphs with the figures set bright and small graphs in
the line, applications as a book's index without icons. The calmest and the most particular. Weak points: finding by
icon is gone, a sentence is slower to scan than a row, and the sentences need wording for every state (nothing
connected, a full disk, no battery).

### 3. Ridges
Memory, network and processor are three filled curves across the foot of the screen, under an open sky that holds the
clock, a status cluster and a centred grid. It is a picture that is never the same twice and is also the graph. No
processes in this draft: they would take the grid's place (`top`), as the tools would.

### 4. Signal
An instrument panel: huge readings over dot meters, a keyboard of application keys with grey drawings, what is lit in
orange, a dot-matrix history at the foot. The strongest hierarchy, the most information, the least quiet. Needs greyscale
icons; with coloured ones the orange stops meaning anything.

### 5. Mosaic
Each application is a tile tinted by its icon, the most used larger; the machine is one quiet bar. The most colour and
the closest thing to a wallpaper, and it depends most on the icons: many are grey or multicoloured, which would give
muddy or same-looking tiles. Tile sizes that follow use also move applications about, which hurts muscle memory.

## Building them in egui

All need: the palette as tokens in `theme.rs` (and `kit.js` / `kit.css`), a ground that is not black, bundled font
files (the drafts' weights as separate instances if the egui in use cannot set a variable font's weight), new
components with docs and gallery specimens, and new words in the deskkit skill, whose rules (no accent, no shadows or
gradients, no boxes) 1, 3, 4 and 5 break. Very large glyphs cost glyph atlas memory: measure with `just mem`.

| | New in deskkit | Effort and doubts |
|---|---|---|
| 1 | sheet, filled slider, clock and battery blocks, core columns, tile sparkline, grid of applications | Low to middle. egui has rounded fills and blurred shadows |
| 2 | wrapped rich text with figures, index list, ruled meters, serif font | Middle. The graphs inside the text are the awkward part: space has to be left in the layout job and painted over after layout. Drop them if it fights |
| 3 | ridge mesh (vertex colours), antialiased crest line, status cluster, grid | Low. **The data is the catch**: the hub keeps 60 readings, 2 s apart, and reads nothing while covered. "The last hour" needs a longer, coarser history sampled while hidden too, or the label must say what it really shows |
| 4 | dot meter, dot history, segment bar, key tile; greyscale icons in `hub/src/icons.rs` | Low to middle. Over a thousand circles: cache the mesh. The history has the same catch as 3 ("five minutes" is more than is kept) |
| 5 | tile with gradient, mixed-size grid, its motion keys; an icon's mean colour in `icons.rs` | Middle to high. egui has no gradient on rounded rects (own mesh) and clips only to rectangles, so the big faint icon needs rounded clipping it does not have: leave it out. Moving the highlight over mixed sizes needs new rules |

Not drawn in any: the narrow or low screen, missing hardware, the `?` list, sort and search while typing, the tools'
lists, a wallpaper (1, 2 and 4 would need their own answer to one; 3 would drop the ridges or lay them over it).

## Recommendation

**3, ridges.** It answers the complaint directly: the screen gets a picture, made of what the hub already shows, while
the icons keep their place and colours and the rest stays quiet. It is also about the cheapest to build. Decide first
whether the hub may keep a longer history while covered; with two minutes only, the ridges work but say less.

If the columns and the processes beside the apps matter more, take **1, clay**, toned down as above. **2** is the one to
pick for character over speed. A mix worth a draft: 3's ridges with 2's serif clock.
