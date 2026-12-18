# UI specification

What mpdgrid's interface **should** be like, element by element. `docs/` says how the code does it; this file says what must
be true on screen. If the code and this file disagree, one of them is a bug: fix the code, or change this file because a new
request changed the design.

A rule is cited by its section: a test or a comment says `UI §7` (or `UI §5 grid`), so a rule can be found from the code
that keeps it, and the code from the rule. A new toolkit's port (`player/<toolkit>`) is judged against this file.

Sizes are in **points** (screen pixels = points x UI scale). "Body" is the theme's body text size.

## 1. Principles
1. **Two things only**: the albums and what is playing. No menus, toolbars, tab labels or persistent top bar.
2. **Keyboard first, mouse equal.** Everything common has a key; everything shown can be clicked.
3. **Nothing floats.** No pop-ups or dialogs. Search, sort, options and keybinds appear **in place**, inside a page.
4. **Same thing, same look.** Elements that act alike share one layout and one piece of code (key guide, list row, text
   field, cover page). A new element reuses one of these before inventing another.
5. **Flat and round.** Black and greys, slightly round corners, no boxes. Where a separator is needed (between the two
   panels), a thin line; none between sections.
6. **No filler text.** No headings over key guides, no "Keybinds" title, no search placeholder, no on/off hints.
7. **The window is used.** Covers stretch to fill their row; no leftover strip at an edge; gaps that face each other match.
8. **Instant.** What is already cached appears at once; nothing waits on the network; an idle app does not redraw.
9. **Ready-made components** (FastFrame) where they fit, over hand-drawn ones.

## 2. Window, theme and type

### Window
- Title `mpdgrid`, first size 1100 x 760.
- Content must appear on launch without the pointer being moved.

### Colours
| Role | Value |
| --- | --- |
| window and panel background | `#000000` |
| surface (the playing row, plates) / hover (the highlight) | `#1d1b1f` / `#2a282d` |
| outline (pills, caps) | `#312f33` |
| text | `#d6d5da` |
| secondary (muted) text | `#949297` |
| accent / accent hover | `#d6d5da` / `#ffffff` |

Dark only, the desktop's look (`deskkit/ui/docs/theme.md`). Corner radius 8 pt for rows and fields, 10 pt for covers; key pills and caps have 6 pt corners; playbar buttons are fully round.

### Fonts
- The **desktop's own UI font**, with installed fallbacks for other scripts, using the desktop's hinting and anti-aliasing.
- Durations and times are in the interface font, right-aligned. Every time reads `3:07`, or `1:12:30` from an
  hour on, wherever it is shown.
- Neighbouring elements use matching sizes; a mismatch of font sizes within one element is a bug.

### Scale
- Ctrl + / Ctrl - zoom the whole UI. The last scale is remembered unless the config sets `ui_scale` (0.5 to 4).
- `now_playing_scale` (config) scales Now playing's text relative to the albums page.
- Every layout rule here must hold at every scale, including fractional ones (no gap appearing at some sizes).

### Spacing
- **Page margin: 15 pt** around the pages (`MARGIN`). The same distance separates the two panels, both side by side and
  stacked. Measured on screen, the outer edges and the gap between the panels look equal.
- Gap between album covers: egui's item spacing (8 pt), smaller than the page margin on purpose.
- With a song playing the pages have **no bottom margin**: content scrolls right down to the progress line. The one
  exception is Now playing at the bottom of a tall window, which keeps the margin under its cover.
- The same margins apply in every view: the grid's right edge matches its left in split, single and without a song.

## 3. Layout

### Views
Two views, switched with `v` and **remembered** between runs.
- **Split**: Now playing and the albums together.
- **Single**: one page fills the window, the focused one.

### Split view
| Window | Now playing | Albums |
| --- | --- | --- |
| wider than tall | left (config `now_playing_right`: right), at most half the width | the rest |
| taller than wide | top (config `now_playing_bottom`: bottom), at most half the height | the rest |

The two settings are independent, and the sizes and gaps are the same on either side. At the bottom, Now playing keeps the
page margin between its content and the playbar.

- **Wide window, cover above the songs**: the panel is **no wider than its cover** (but at least 300 pt), so the space
  left and right of the cover equals the space above it, and the grid gets the rest. The keybinds pane keeps the half.
- **Tall window, cover beside the songs** (the top panel is wider than it is tall): the panel is **no taller than its
  cover**, so the space under the cover equals the space above it. No empty band between cover and grid.
- Tall and narrow window (cover above the songs): the panel keeps half the height.
- The panels cannot be resized. A **thin line** parts them, in the middle of the gap, ending a page margin short of the
  window's edges and the playbar. The single view has none.

### Single view
The focused page alone. Shift with a motion key switches the page.

### No song
Only the album grid (and the playbar is absent). The grid has the focus.

## 4. Focus and highlight
- **A page is always focused** (Albums or Now playing): never "nothing". The keys act on it.
- **Whether a page has a highlighted item is separate**, and each page remembers its own.
- There is **one highlight**, shared by keys and pointer, and it looks like hover.
- **Shift with a motion key** focuses the page that way: up or left the first, down or right the second. Tab does nothing.
- **Pointer** (config `mouse_focus`, default true):
  - moving over a panel focuses it (not while a search is being typed); moving between panels does **not** move that panel's highlight by itself;
  - moving over an item highlights it;
  - a pointer resting still does not steal the highlight from the keys (also when the list scrolls under it).
  - With `mouse_focus = false` the pointer changes nothing; clicks still work.
- **Esc** first closes what is open (sort, options, keybinds; a search in two steps, section 8), then drops the highlight.
- A move key or opening the search brings the highlight back. In Now playing it comes back **on the playing song**, and
  that first press does not move it. An Enter that only brought the highlight back does not play.
- At start the albums have the focus and their first cover is highlighted.

## 5. Album grid
- Every album (a folder of the library) as a **square cover** with two lines under it.
- Columns: as many as fit at 180 pt minimum; covers then **stretch to fill the row** exactly, with no gap at the right.
- Under the cover: 6 pt of air, the **album name** (strong, medium weight), the **artist · year** (muted; artist alone without a year).
  Both are one line, cut with "...". The two lines sit close together, clearly apart from the cover above and with enough
  air before the next row (the text block is 48 pt).
- Only rows in view are laid out; scrolling follows the platform's wheel and touchpad feel.
- **Highlighted cover**: a thin outline in the text colour, round with the cover, drawn inside it. Shown only while the grid is focused,
  has a highlight, and the sort list is closed.
- Pointer cursor over a cover.
- **Click or Enter** plays the album: the queue is **replaced** by its songs.
- A cover not yet loaded is a plain placeholder square (no animated skeleton). A cover keeps its aspect ratio. Cached
  covers appear at once, also while filtering.
- A connection error is a line in the error colour above the grid.

## 6. Now playing
Cover, then album title and artist, then the **queue** (not a stored playlist).

### Cover and arrangement ("cover page", shared with the options pane)
| Pane | Cover | The rest |
| --- | --- | --- |
| wider than tall | left, side = min(height, half the width) | to its right |
| taller than wide | top, centred, side = min(width, 55% of height, max(height - 240, 30% of height)) | below |

So in a small window the cover shrinks to keep about seven songs visible.

### Heading
- Album title (bigger, strong, semibold) and artist (muted), **centred**, one line each, cut with "...".
- Close to the cover (0.5x text size above), with clearly more air before the songs (1.15x).
- No lines above or below it.

### Text size
**The same as under the albums' covers**: body size for the artist and the songs, whatever the pane's width, times
`now_playing_scale`. The one exception is the **album title**: 1.2x body, growing with the pane's width (half of the
full growth, at most up to 1.8x body).

### Song rows
- One row per song, full width, height 2x its text size: **number** (muted), **title**, **duration** (muted,
  right-aligned). Titles are cut with "...".
- Titles are slightly dimmed (80%), not full strength.
- **Playing song**: its own background and a full-brightness title.
- **Highlighted row**: the hover background; on the playing song a slightly lighter one, so both states show. No frame.
- Pointer cursor; click or Enter plays that song.
- No lines between rows.

## 7. Playbar
At the bottom of the whole window, in every view, whenever there is a current song.

```
━━━━━━━━━━━━━━━━━●───────────────────────────────  <- progress line = top edge of the bar
 [|<] [||] [>|]   Title — Artist                        1:25 / 3:31
```

### Progress line
- **It is the top edge of the playbar**, across the full width: nothing above it belongs to the bar, no space is reserved
  below it, and the buttons start right under it.
- The thumb shows only on hover and is **not clipped**.
- Click or drag to seek. The time follows the drag; the seek is sent on release.

### Buttons
- Previous, play/pause, next: 28 pt round buttons with plain shapes. Previous and next are on the surface colour;
  **play/pause is filled** with the text colour, its icon in the background's.
- Hover: a lighter button, pointer cursor, tooltip (Previous / Play / Pause / Next).
- Play icon while paused or stopped, pause icon while playing.

### Song name
- `Title — Artist` (file name without a title tag), body size, **vertically centred** in the bar, cut with "...".
- Brightens on hover, with a pointer cursor.
- Its click area is **all the room between the buttons and the time**, not just the letters. A click there **switches the
  focus** (in the single view: switches the page).

### Time
`elapsed / total`, body size, muted, at the right edge. The name gets whatever room the time leaves.

## 8. Find (`f`)
- A field **above the list of the focused page**, on a round plate; no top bar, no placeholder, with the search icon of the
  component, typed in the body size. It takes the keyboard at once. **It is there only while the search is open** (and, once left, while it holds a text): hidden, it takes no room; opening it moves the list down by its height, in one frame, as the sort guide's row does.
- **Fuzzy** but strict (a piece of the text or an abbreviation: `deskkit/ui/src/search.rs`); best match first and highlighted. The grid and the queue are **filtered**, not just jumped through.
  - Albums match "artist title year". Songs match "title artist album" and keep their queue numbers.
- Typing resets the highlight to the best match and **scrolls to the top**.
- While typing, the arrows move among matches. Letters type (including the move letters), Space types a space.
- **Enter** or a click plays the match and closes the search.
- **Esc** first leaves the field (the search and its matches stay, and the keys act again: move, options, next song, ...);
  a second Esc closes and clears it. With nothing typed, one Esc closes it. A click elsewhere leaves the field too; the search key goes back into it, and the
  sort key closes the search and opens the sort list.
- While typing, the pointer does not move the focus. A page that loses it all the same (a click on the playbar) takes the
  keyboard back when it gets the focus again.

## 9. Key guide (shared by sort and options)
- One centred line of **pills**, one a name, with **no keycaps**: the key is the name's **first letter, underlined**.
  **No heading.**
- A key that is not the first letter (a playlist's digit) is written before the name, underlined: `1 Road`.
- Names are one word, body size, the same as the search field and the text under the covers; capitalized. 20 pt between
  entries. Line height 28 pt. The pill reaches 0.6 of the text size past its name on each side.
- The key is bright, the rest of the name muted. In a **choice** (the sorts) the current one is a **filled pill**, its
  name semibold in the background's colour. The options' actions are not a choice: none is filled.
- Too narrow for one line: entries are **split evenly** over as few lines as fit, as a centred grid whose entries align in
  columns. Never "as many as fit, then the remainder".
- Entries are clickable, with a pointer cursor. **A click does exactly what the key does.**
- Keys one cannot guess are the only ones shown: never Esc, Enter, Space, the arrows or the motion keys.

## 10. Sort (`s`)
- A key guide above the list, in the same place as the search field. The list takes **letters only** (no arrows, no
  highlight shown). Choosing closes it and goes back to the top; Esc or the sort key closes; the search key goes on to the search.

| Page | Entries |
| --- | --- |
| Albums | `A` Artist, `T` Title, `Y` Year, `N` New, `R` Random, `I` Invert |
| Queue | `N` Number, `R` Random, `I` Invert |

- Underlined: the **last sort used**, and Invert if the order is inverted. Albums start at Artist, the queue at Number.
- Picking a new sort **turns Invert off**.
- Albums: Artist (then year, title), New = newest first, Random reshuffles each time it is picked.
- Queue sorts **really reorder MPD's queue**; the playing song keeps playing. Random puts the playing song first. Playing
  an album resets the guide to Number.

## 11. Options (`;`)
- The pane **takes Now playing's place** (the whole window in the single view or with no song). Never drawn on the item,
  never a pop-up.
- **Which item**: the highlighted album or song of the focused page; with nothing highlighted, the playing song (queue
  focused) or the playing album (grid focused).
- Same "cover page" as Now playing: **cover and heading have exactly the same size and place**.
- Top to bottom: heading, the **action guide**, the **details list**. The actions sit above the details, with small even
  gaps (0.3x text size), centred on the same axis as the title.

### Actions
| Step | Shows | Keys |
| --- | --- | --- |
| menu | `A` Add, `Q` Queue, `N` New | the letter; Esc or `;` closes |
| add | `1`..`9` with the playlists' names as they are, or "No playlists yet" | the digit; Esc or `;` goes back |
| new | a centred text field on a plate, "New playlist name" | Enter creates (not when empty); Esc goes back |

An action done closes the pane.

### Details list
- The **same kind of list as the songs** (same rows and text size), not a table. A muted name column (8x text size), then
  the value. Empty values are left out; several values of one tag share a row.
- Album: artist, the album-level tags (genre, composer, date, audio format, label, ...), songs, length, added, **Path**.
- Song: every tag except title and artist (the heading), length, modified, place in the queue, **Path**.
- The folder or file is called **Path**. Dates carry no `00:00:00`.

## 12. Keybinds (`?`)
- A pane in Now playing's place, designed like the options list: rows in the same text size, **the action on the left, its
  key at the right**, on a cap. Actions are named in one word. No title, no cover.
- Shows the configured keys. `?` or Esc closes; meanwhile only the playback keys act (Space, next, previous, seek).

## 13. Keys
| Key | Does | Configurable |
| --- | --- | --- |
| `f` / `s` / `;` | find / sort / options | yes |
| `?` / `v` | keybinds / view | yes |
| `i` `j` `k` `l` | motion: up, left, down, right | yes, as one list |
| Shift + motion | focus the page that way | follows the motion keys |
| `n` / `p` | next / previous song | yes |
| Up / Down | move | no |
| Left / Right | seek 5 s back / forward (while typing a search: move) | no |
| Enter | play the highlighted | no |
| Space | play / pause (not while typing; holding it toggles once) | no |
| Esc | close, then drop the highlight | no |
| Ctrl + / - | zoom | no |

Letters inside the sort list and the options are fixed.

**Modifiers count**: a press with Ctrl, Alt or Shift that no bind asks for does nothing. Configurable keys may be combos
(`ctrl+f`).

Keys work on **any keyboard layout**: a Latin layout uses its own letters, any other the US positions. Text fields type
in the layout's alphabet.

Space, next, previous and seek work with the options or the keybinds open too, unless a name is being typed or the
options use that letter (`n` is New in their first step). They also work with the sort list open, except where the key
is a letter, which the sort list takes. The motion, view, keybinds and options keys do nothing while the sort list is
open or a search is being typed.

## 14. Settings that change the interface
| Config key | Default | Effect |
| --- | --- | --- |
| `now_playing_right` | false | split view, wide window: Now playing on the right |
| `now_playing_bottom` | false | split view, tall window: Now playing at the bottom |
| `now_playing_scale` | 1.0 | size of Now playing's text |
| `ui_scale` | unset | zoom; unset remembers the last Ctrl +/- |
| `mouse_focus` | true | the pointer focuses and highlights |
| `[keys]` | section 13 | the keys and combos |

The config is read at start.

## 15. Outside the window
- Media controls (`playerctl`, media keys, panels) work, also while the window is hidden.
- A desktop entry launches the app.

## 16. Checking a UI change
- Look at it: split wide and tall (also with the sides swapped, and both arrangements of the tall panel), single, a small
  window, and a second UI scale.
- Compare facing gaps and edges in pixels, not by eye alone.
- Check with no song playing, with a search that matches nothing, and with long titles.
- Say what was not checked.

## 17. Known weak spots (not decided)
- The highlight outline on an album is hard to see on a light cover.
- With a short queue the area under the songs is empty.
- In the narrow side panel long values in the options list are cut off.
- A search with no matches shows an empty page with no message.
- Only the first 9 playlists are reachable; a playlist name MPD refuses fails silently.
