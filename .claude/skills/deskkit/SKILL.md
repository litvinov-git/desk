---
name: deskkit
description: The desk desktop's design and UX rules, and how to build UI with deskkit. Use whenever UI, keys or keybinds, a widget, a list or grid, search or sort, focus, a colour, font, spacing or look, a screen, or an app of this desktop (player, hub, lock, grant prompt, screenshot, gallery, any new tool or panel) is being designed, built, changed or reviewed, even if deskkit is not mentioned.
---

# Building UI for the desk desktop

deskkit (`deskkit/ui`, one doc per module in `deskkit/ui/docs/`) owns how things **look and behave**. An app owns what
they **mean**: its data, actions, which components go where, its own commands. Paths below are from the repository root.

Read before changing anything: the module's doc; `player/UI.md` (the fullest statement of the design; for the player it
is binding) and the app's `CLAUDE.md`. Behaviour that changed goes into the doc of the module, and into `UI.md` if it
is the player's.

## Two rules that always hold
1. **Everything that is UI in an app is in deskkit.** Whatever an app puts on screen (a screen, a component, a state
   line, spacing inside a component, behaviour of keys and pointer over it) is defined in `deskkit/ui`; the app only
   feeds it data and arranges it. This holds for one-off things and for apps drawn on the CPU (lock, grant prompt,
   screenshot) too.
2. **The gallery shows the whole of deskkit.** Everything that exists in an app has a specimen in the gallery, in each
   of its states (empty, filled, busy, failed, too long, every mode), drawn by the same code as the app. A change that
   adds a component or a state is not done until the specimen shows it. Before finishing, walk the apps (player, hub,
   lock, grant prompt, screenshot) and the list of specimens and look for anything missing.

## Principles (from `player/UI.md` section 1)
- Keyboard first, mouse equal: everything common has a key, everything shown can be clicked, a click does what the key does.
- Nothing floats: no pop-ups or dialogs. Search, sort, options and help appear in place.
- Same thing, same look, same code. Reuse before inventing.
- A search field is hidden until it is used (focused or holding a text) and then takes its room; hidden it takes none, and a search typed into at once (the hub) shows it with the first letter. deskkit does this (`Prompt`).
- No filler: no headings over guides, no search placeholder, no on/off hints, no menus, toolbars or tab labels.
- Instant and idle: repaint only when something changed; no frame loops.
- Add no feature or text that was not asked for.

## Where new UI goes
1. A deskkit component fits: use it.
2. Almost fits: split it into pieces the app composes, before adding a per-app flag or config.
3. Nothing fits: a FastFrame component if one does, else draw it, **in deskkit** (themed, with a gallery specimen), even
   if only one app uses it. Make it generic only when a second app needs it.
4. Stays in the app: data, actions, the app's own keys, arrangement of components, thin adapters
   (`player/egui/src/playbar.rs` is the model: data in, clicks out to commands).
5. Wayland-to-egui plumbing is not UI: in the app until a second one needs it (keys are shared: `input::key_event`).

An app should not need `painter()`, `Color32` literals, `FontId` sizes, `Frame` styling or reading Esc, arrows or motion
keys for list behaviour. If it does, that belongs in deskkit.

## Component by need
| Need | Use (`deskkit::`) |
| --- | --- |
| App startup look | `file::install_watched(ctx)` (live `~/.config/desk/theme.toml`); `theme::install` only for a screen that must not read it |
| A page that is one list: all the keys | `routing::single_list(ui, &keys, &mut prompt, &mut help)` before drawing; `routing::single_list_help` for `?` |
| Several regions | `routing::command` + `routing::closes_help`; follow `Gallery::on_event` (`deskkit/gallery/src/main.rs`) and `player/egui/src/input.rs` |
| Highlight, search, sort state | `prompt::Prompt<T>` (`Prompt::lit()`; `type_at_once` for a search typed into from the start, shown by its first letter; `field_shown`); `controls` draws the field (only while shown) or sort guide, `matches` filters; `bring_back`, `go`, `handle`, `close_after_play`, `done_sorting` |
| Scrolling list / grid of items | `items::list` / `items::grid` (highlight, Enter, click, pointer, scroll built in) |
| Tile (picture, name, muted line) | `grid::cell`, sized by `grid::Opts` |
| Rows | `widgets::row`, `widgets::numbered_row` |
| Name/value details, keybinds list | `widgets::list(ui, pairs, size, keys)` |
| Choices or actions picked by a letter | `widgets::guide` with `widgets::entry` |
| Text input | `widgets::field` with FastFrame `Input` (no box, underline only) |
| Picture / cover / picture with details | `image::show` (`image::Picture`), `page::cover`, `page::cover_page`, `page::heading`, `page::text_size` |
| Side panel, page margins | `layout::side_panel`, `layout::page`, `layout::grid` |
| Focus between regions | `focus::Regions`, `focus::under_pointer`, `focus::moved` |
| Fuzzy search, text | `search::fuzzy`; `text::fmt_time`, `text::capitalized`, `widgets::paint_text` (one line, cut with "…") |
| Media bar | `playbar::panel` (at the window's foot), `playbar::show` |
| Nothing to show, an error | `widgets::note`, `widgets::error` |
| Heading over a list, a detail pane | `page::list_heading`, `page::details` |
| Fuzzy search over several weighted texts | `search::weighted` |
| Pointer takes the focus, arrows the app used | `focus::pointed`, `focus::follow_pointer`, `input::plain_arrow` |
| Lock screen | `lock::draw` |
| Text, a pill, a row, a bar, a slider, a round button, core bars | `widgets::{label, pill, item, bar, slider, round, cores}`: the one set, no painting of your own |
| Hub layout | `hub::columns`, `hub::apps_card`, `hub::app_row`, `hub::keys` (the big hub and the mini hub draw the same lists: `apps_card` / `card::Card`, `hub::list_ui`, `items::list`; a search field's absence lifts them by `hub::PROMPT`) |
| Key hints at a card's foot, by what its list is doing | `hub::foot`, `hub::Doing`, `hub::hints` |
| Line drawings (the hub's only) | `glyph::paint` |
| Machine panel (time, CPU, memory, links, levels, disks) | `monitor::show` |
| Processes: list, search, sort, end one | `tasks::Tasks` |
| A notification: popup card, stack of popups, the hub's center (list, keys) | `notification::{popup, stack, Center}` (rows of different heights: `items::list_measured`) |
| A tool in the hub's apps' place | `card::Card`, then `card::Rows` (or `card::list`) of `widgets::item`; see `windows`, `actions` |
| Its head line: words, a choice, buttons | `card::Say`, `card::chips`, `card::ends` |
| Verbs of an item; asking before something is lost | `card::verbs`, `card::confirm`, `card::letter` |
| A volume or brightness control | `card::Level` |
| A size, a rate, a clock rate, a duration | `text::size`, `text::rate`, `text::ghz`, `text::duration` |
| Machine readings, battery | `system::Sampler`, `system::History`, `system::Status`, `system::battery` |
| A password, PIN or passkey being typed | `password::draw`, `password::under` (the lock's look, everywhere) |
| Grant screen, no-GPU drawing | `grant::draw`, `raster::Raster` |
| Overlay over a frozen screen (dim, frame, key guide bar) | `capture::draw`, `capture::entries`, `raster::shade` |
| Keys of a client that reads Wayland itself | `input::key_event` |

## Keys and names
- A key is mnemonic: as a rule **the first letter of the action's name** (`f` find, `s` sort, `t` terminate, `w`
  window, `r` region). Another letter only where that one is taken (Kill is `x`: `k` moves).
- An action or an object is named in **one word**, a verb or a noun ("Add", "Search", "Help"), not a phrase.
- **No key guide for Esc, Enter, Space, the arrows or the motion keys** (`i j k l`, also with Shift): not on hint bars,
  caps, rows or prompts. Guides are for the keys one cannot guess. The `?` list is the reference and has all of them.
- **A key hint is a pill** with the action's name and its key underlined in it (`widgets::guide`, `widgets::pill`); a
  key that is not the first letter is written before the name. No separate cap beside a label.

## Keyboard model
- Binds are `keys::Bind` in a `keys::Keymap`: search `f`, sort `s`, help `?`, view `v`, options `;`, motion `i j k l`
  (up, left, down, right). Never hard-code these letters: take the `Keymap`. An app with config embeds it with
  `#[serde(flatten)]`, adds its own binds and checks them with `Keymap::check` (see `player/core/src/config.rs`).
- Fixed: Enter (act on the highlight), Esc, arrows, Space (play/pause; in the player only if it also typed a space).
  Tab does nothing: call `input::drop_tab`.
- Up/Down and the motion keys move. Left/Right arrows move **only while typing a search**; otherwise they are the app's
  (the player seeks), and sideways movement in a grid is `j`/`l`. A page that is one list or grid
  (`routing::single_list`) has no other use for them, so they always move there.
- **Binds match egui key events, never typed text** (`deskkit/ui/src/input.rs`): the layout's Latin character, else the
  US position, so they work on Russian or Greek layouts. Modifiers must match exactly. Use `Bind::pressed`,
  `input::plain`, `input::typed`; do not compare `Event::Text` or a letter keysym. Super cannot be bound.
- While a text field has the keyboard no bind acts; letters and Space type.
- Search: fuzzy but strict (`search.rs`: a piece of the text or an abbreviation, never letters strewn over it), best match first and highlighted, the list is filtered, typing scrolls to the top. Sort: a key guide in
  the same place, letters only; `i` (`prompt::INVERT`) inverts; picking a sort turns invert off. A choice underlines the
  current entry; actions dim nothing.
- A screen whose keys are all on a visible key guide (the screenshot overlay) has no `?` list. There the motions move
  what is lit, Shift resizes and Ctrl is finer; Enter and Space take it.
- **Esc unwinds one step at a time**: leave the text field (if something is typed), close the search / sort / pane, then
  drop the highlight. A move key or search brings the highlight back; an Enter that only brought it back does not act.
- Help (`?`): the configured keys, action left, key right; closes on `?` or Esc. A new key goes into it.
- Focus: exactly one region always has it; each keeps its own highlight. Shift + motion moves it; a moving pointer takes
  it (not while typing; a resting pointer never steals). One highlight for keys and pointer, drawn as hover; pass
  `focused && prompt.item` to `items::*` so Esc visibly drops it.
- The compositor uses the same directions (`Super` + `i j k l`, `compositor/compositor/src/config.rs`): do not take `Super`.

## Look
- One look for every app: black ground and greys with no accent (`theme::oled`, the default `Palette`), round corners,
  chosen by the user (`hub/docs/design.md`). Every app draws it with egui, `widgets` and the theme, in points: nothing
  scales itself with the screen.
- Colours only from `theme::Palette`, `widgets::{ink, dim, soft, raise}` or `ui.visuals()`; sizes from `theme::Metrics`
  (`theme::metrics(ctx)`) and the body text style. A new token goes into `theme.rs` and the mockup (`kit.js` `DEFAULTS`,
  `kit.css`).
- **Corners**: `theme::radius(ctx)` (8) for controls and rows, a little more for covers (`theme::rounder`), 6 for key pills
  and caps, fully round for the playbar's buttons.
- **No boxes** around pages, lists or panels. Where two need parting, a thin line (`layout::separator`,
  `hub::separators`); what has the keys is told by its highlight and, where it has a name, the name brighter. No shadows
  or gradients. A text field sits on a plate.
- The desktop's UI font (set by `theme::install`) for everything, times and counts too. Body size 13, item spacing 8x3.
  Matching sizes within an element.
- Text: names strong (medium weight under a picture, semibold as a heading), secondary info weak, list rows
  `widgets::soft`; long text cut with "…", one line.
- Page margin 15 pt (`layout.rs`); covers and tiles stretch to fill the row; facing gaps match.
- No icon font: icons are shapes or images.
- Every layout must hold in small, wide and tall windows and at fractional scales.

## New or changed look: draft, then port
1. `just deskkit::mockup`. One file per element in `deskkit/mockup/drafts/` (copy `_template.js`, add the `<script>`
   line to `deskkit/mockup/index.html`); only rectangles, 1px strokes and text; `data-el` on parts; the draft `id` is the
   specimen name with dashes.
2. Tune with the sliders; "Export theme.toml" for the look, "Copy layout spec" for x, y, w, h, font and colour tokens.
3. Port into `deskkit/ui/src/` from the spec. Do not tune numbers by prose in egui: change the draft and re-port.
4. Specimen in `deskkit/gallery/src/specimens/` (listed in `ALL`, `specimens.rs`), on fake data, using the same code as the app, in the states
   that break layout (short, long, empty). With a list or grid give it `Keys` so the window's keys work on it.
5. Doc in `deskkit/ui/docs/`, and `lib.rs` / `lib.md` for a new module.

## Verify
- Names: `cargo run --release -p gallery -- --list`.
- `just deskkit::shot "item grid" /abs/out.png [scale] [WxH]`, then Read the PNG. Try narrow, wide, tall and scale 1.25.
  A specimen shot has no focus, so no highlight; a search shows only where the specimen opens it (`open_search`, or a query), so a list's specimen has the field hidden and, beside it, one with the search open (`hub search`, `hub windows search`); `window` shows the gallery with a highlight. Test key
  behaviour with egui events, as the tests in `routing.rs`, `prompt.rs` and `hub/hub/src/ui.rs` do.
- `just deskkit::compare "item list" /abs/out.png` (real vs draft vs difference; needs Chrome). Run after a port.
- A whole app or a Wayland surface: a nested compositor, per `compositor/docs/testing.md` (its window appears on the
  user's screen; signal only your own pids, never `pkill -x`). Never drive the user's session without being asked (the
  `desktop` skill). The player talks to the user's real MPD: see `player/CLAUDE.md` before pressing Enter.
- `just deskkit::check` plus the app's `check`; `just check` if deskkit's API or look changed. A deskkit change reaches
  every app: look at the player, hub, lock and grant prompt.

## Before calling UI work done
- [ ] No widget, colour, size or list-key handling defined in an app that deskkit has or should have.
- [ ] All keys from `Keymap`; work on a non-Latin layout; modifiers exact; nothing fires while typing.
- [ ] Everything has a key and is clickable; Esc unwinds step by step; help lists new keys.
- [ ] Palette colours, round corners, no boxes, thin lines only where parts need separating, pop-ups or filler text; key hints as
      pills, none for Esc, Enter, Space or the motions; long and empty content handled.
- [ ] Nothing on an app's screen is drawn outside deskkit, and every component and state has a specimen (the two
      rules at the top).
- [ ] Draft and specimen updated; shot looked at; compare run for a port.
- [ ] Checks pass; docs updated; no test hooks left; nothing installed (give the user the command).
- [ ] Say what could not be verified.

## Known gaps (do not copy; fix only if asked, and update this list)
- The specimens added for existing screens (password field, pictures, notes, the detail and grant
  states, hub keys, hub actions, networks and outputs, capture window) have no mockup draft, so `compare` does not work for them.
- Closing an empty search moves the highlight back to the first item (`Prompt::close_search`), though the list did not
  change.
- Multi-region command handling is written twice (player `input.rs`, `deskkit/gallery/src/main.rs`): which prompt has
  the keys, bringing the highlight back, moving the focus.
- Three keybinds lists: `routing::single_list_help`, `Keys::guide` (`player/core/src/config.rs`), the gallery's `page`.
- Compositor border and background colours are its own (`config.rs`), not the palette.
