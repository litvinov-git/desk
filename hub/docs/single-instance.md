# One hub process for the light tools (draft, not built)

The hub keeps its background layer surface and also opens ordinary `xdg_toplevel` windows for light tools: the player
first, then settings panels and the notification center. To the compositor each window is a normal app window that
tiles, moves and closes. The file manager, compositor, lock and grant prompt stay separate processes.

The only reason to do this is memory, so it is gated on a measurement (phase 1).

## Result of the experiment (2026-12-12): no-go

The one-window experiment (phase 1) saved about 39 MiB, under the 80 MiB threshold, so the rest of this plan is not to be
built unless something changes. Headless sway, 1920x1080, i915, the grid scrolled to its end, three runs each:

| | RAM | Graphics | Total (MiB) |
|---|---|---|---|
| A: hub and `mpdgrid` | ~137 | ~137 | 271–281 |
| B: hub with the player's window | ~90 | ~146 | 231–242 |
| C: B after closing the window | ~76 | ~135 | 209–214 |
| Plain hub | ~65 | ~55 | ~119 |

Only RAM was saved; graphics memory did not shrink. Closing the window gave little of it back within 6 s. The second
context loaded its own fonts. The experiment is kept as `target/experiment/one-window.patch` (not in git).

## Starting point

One snapshot, 2026-12-12, i915: PSS plus GPU buffers from `/proc/<pid>/fdinfo`.

| Process | PSS | GPU | Total |
|---|---|---|---|
| hub | ~55 MB | ~85 MB | ~140 MB |
| mpdgrid | ~55 MB | ~165 MB | ~220 MB |

PSS and `ps` do not show the GPU part. How much of the player's share is process overhead and how much is its data
(library, cover textures) is not known.

## What the code is like today

- `hub/hub/src/wl.rs`: smithay-client-toolkit (SCTK) 0.20, calloop, glutin EGL, `egui_glow` 0.38. One `egui::Context`,
  one `Painter`, one GL context made current on each output's surface. Swap interval 0. No frame callbacks: it draws
  when something changed, at most every 16 ms. Integer buffer scale. No clipboard, no accessibility.
- `player/egui`: eframe only appears in `main.rs` and in the `impl eframe::App` of `app.rs` (`ui` ignores its
  `_frame`; `raw_input_hook` only drops Tab). The pages take `egui::Ui`. The port is small.
- `player/core`: `Backend::spawn` starts a thread that never stops (it holds a sender of its own channel through the
  media controls) and registers MPRIS. The covers loader starts 4 workers that never stop either.
- The compositor has no text-input or input-method protocol and no fractional scale. It has xdg-activation, which only
  accepts tokens made from a recent input serial. It finds a workspace's app by `app_id` (`V` runs
  `$HOME/.local/bin/mpdgrid` and looks for `mpdgrid`).

## Structure after the change

| Where | What |
|---|---|
| `player/core` | As now, plus a way to stop `Backend` and the covers workers (only needed if closing frees them) |
| `player/ui` (new, package `mpdgrid-ui`) | `app`, `input`, `pages`, `playbar`, `covers`. A `Player` with `new(..)`, `raw_input(..)`, `ui(&mut egui::Ui)`. Depends on egui, deskkit and the core; not on eframe |
| `player/egui` (package `mpdgrid`) | `main.rs` and the `impl eframe::App` wrapper over `Player`. Same binary, still standalone and portable |
| `hub/hub` | A window host (`window.rs`), a control socket, the list of built-in tools. Depends on `mpdgrid-ui`, behind a `player` cargo feature so the hub builds without it |
| `deskkit` | Unchanged apart from a `theme::install` that accepts font definitions already loaded |

The window host stays in the hub: Wayland plumbing is not UI and only one app needs it (root `CLAUDE.md`). The lock,
screenshot tool and prompt keep their own code. No plugin trait at first: an `enum Tool` in the hub is enough until a
second tool shows what the contract is.

Packaging: both packages remain. The `hub` package builds more code; `mpdgrid` stays installable alone.

## Design

### One egui context per window, one GL context

Each window holds `{ SCTK Window, EGL surface, egui::Context, egui_glow::Painter, tool }`. All share the EGL display and
GL context, so driver state exists once. Font bytes are `Arc`s in `FontDefinitions`: load them once and hand clones to
each context (today `theme::install` probes and reads them per call).

Why not one context with egui viewports: in egui 0.38 a child viewport that the root does not declare
(`show_viewport_deferred`) during a root pass is dropped at the end of that pass. The hub would have to re-declare every
window each time it draws itself. Zoom factor and style are also context-wide, so the player's Ctrl +/- would zoom the
hub. Separate contexts avoid both and let a broken window be thrown away whole. The cost is a font atlas and a set of
shaders per window, expected to be a few MB; phase 1 should confirm it.

One painter per context is required: texture ids are numbered per context and would collide in a shared one.

### Event loop and pacing

One calloop loop, as now. Input is routed by `wl_surface` to the hub or to a window, each with its own event queue,
pointer position, focus and repaint time.

For windows: ask for `wl_surface.frame` before each swap and do not draw that window again until it arrives. A hidden
window gets no callback, stays dirty and costs nothing. Keep swap interval 0 for every surface. The background surface
keeps today's scheme. Each context's repaint callback pings the loop with its window's id (the player's backend and
covers threads wake it this way).

### Input

- **Clipboard:** not handled by the hub today. The player's search and playlist name fields need it. `smithay-clipboard`
  0.7 (already in `Cargo.lock` through eframe) or SCTK's `data_device_manager`: turn Ctrl+C/X/V into
  `Event::Copy/Cut/Paste` and apply `OutputCommand::CopyText`.
- **Text and IME:** typed text already arrives as `Event::Text`. No IME is lost on this compositor, which has none.
  Under another compositor the standalone binary keeps what eframe gives it.
- **Scrolling:** the player uses `fastframe_scroll`; the hub's `wheel()` sends every event as `TouchPhase::Move` with an
  unknown source. Check the touchpad feel in phase 1.
- **Cursor:** the hub maps three shapes; extend as tools need.

### Accessibility

The player enables eframe's `accesskit`; the hub has none. Adding it means `accesskit_unix` per window and action
routing. Proposal: leave it out of the hosted windows at first (the standalone binary keeps it). Needs your call.

### Windows

- `app_id` per window, the same as the standalone app's (`mpdgrid`), so workspace bindings and `launch_app` keep
  working. Title per tool.
- Request server-side decorations. A compositor that refuses leaves hosted windows bare; the standalone binary is the
  portable path.
- Handle configure (size, states), scale changes and close requests.

### Opening and focusing

The hub listens on `$XDG_RUNTIME_DIR/hub-<display>.sock`, next to its lock file. `hub open mpdgrid` sends the request
and exits; it fails with a message when no hub runs. Opening a tool that is open focuses it.

- From the hub's grid: the entry `mpdgrid` is opened internally. Focusing uses an xdg-activation token made from the
  serial of that key or click. To check: the compositor's `request_activation` calls `focus_window`, which may not undo
  `hub_monitor` (windows hidden behind the hub).
- From a key binding or a shell: there is no input serial, so the hub cannot raise a window that is open. The workspace
  key already covers this, since `launch_app` does nothing when the window exists.
- The workspace `V` command becomes `hub open mpdgrid` (a value in `config.rs`).

The socket only opens windows and carries no privilege.

### Closing and quitting

Closing a window destroys its EGL surface, painter (`destroy()`), context and tool state; the hub stays. Textures go with
the painter. Then `malloc_trim` and measure what actually comes back: Mesa and glibc may hold on to memory.

For the backend there are two choices:

1. Start it on first open and keep it. Media keys keep working with the window closed; library data stays in memory.
2. Stop it on close. Needs a shutdown path in the core for the backend, MPRIS and the covers workers.

Proposal: 1. In both, the covers cache is dropped on close. It also never evicts while open (`covers.rs`), worth fixing
whatever happens here.

Nothing in a tool may call `process::exit`: the host must not use `cli::config_or_exit`, and a bad player config has to
show in the window.

### Crashes and stalls

One process: the worst tool sets the reliability of the shell.

- `catch_unwind` around each window's pass and paint; on a panic drop that window, which its own context makes safe. A
  poisoned backend mutex means dropping the backend too. Segfaults, aborts and out-of-memory still take everything.
- The UI thread must never block: no disk scans or network on it. `state::save` writes from the UI thread today; small,
  but it is the pattern to watch.
- A hub restart (`hub-session`) closes all hosted windows. Music continues in `mpd`.
- The player decodes cover images from the library inside the shell process.

### IPC grants

Grants attach to a process. Anything granted to the hub is granted to every tool in it, and `/proc/<pid>/exe` cannot
tell them apart. The hub already has a startup grant (`inspect`, `windows`, for `wrk`: `windows-pictures.md`), so under
this plan every hosted window would hold it too. It should get no further scopes; a tool that needs more either stays a
separate binary or asks through one. Keep launches detached as `apps.rs` does now, so launched programs are not the
hub's descendants. The grant indicator and revoke key should not live in a process that runs arbitrary tools.

## Phases

0. **Baseline.** `just mem` (`deskmem/`): RAM and graphics buffers of the desktop, with snapshots to compare.
1. **Throwaway experiment** (a branch, not merged): the hub opens one xdg window showing the real player, through a
   temporary `lib.rs` in `player/egui`. No clipboard, socket or close handling. Compare, at the same window size and
   after scrolling the whole album grid:
   - A: today's hub and `mpdgrid`;
   - B: the experimental hub with its window;
   - C: B after closing the window.

   **Go only if A minus B is at least 80 MB.** Also note C against the plain hub, and how much a second context costs.
   Otherwise keep separate apps and cut the graphics memory of the player and hub instead.
2. **Split the player** into `player/ui` and the eframe shell. No behaviour change; useful on its own.
3. **Window host** in the hub: several windows, frame pacing, configure, scale, close, panic containment.
4. **Daily use:** clipboard, the socket and `hub open`, activation, the compositor's `V` command.
5. **Next tools:** settings panels, then the notification center. Define the tool contract when the second one arrives.

Test in a nested compositor with your own processes (`compositor/docs/testing.md`). The player talks to the real MPD:
follow the care notes in `player/CLAUDE.md`.

## Open questions

- Is a player bug taking down the hub (and later notifications) acceptable?
- Should the notification daemon be in this process at all, or only the center's UI?
- Keep MPRIS and the library after the window closes (proposal: yes)?
- Ship the hosted player without accessibility at first?
- Does `mpdgrid` from a launcher outside the hub stay standalone (proposal: yes, two copies may run)?
- Who supervises the hub (open item in `compositor/docs/status.md`)? It matters more once it holds windows.
