# The popup seam

The daemon decides what is on screen; a popup surface draws it. The seam is `desk_notify::popup` (`notif/src/popup.rs`).
`desk_notify::run(options, |feedback| Box::new(MyPresenter::new(feedback)))` starts the daemon with a presenter; the
binary's `main.rs` passes the popups (`ui::start`, below) and falls back to `LogPresenter` (prints the list on stderr)
with `--log` or, with a message, when there is no Wayland display or the compositor has no layer shell. The popup code
is a module of this crate (`ui.rs`, `view.rs`); it is not a second process (the daemon would have to relay everything).

## `Presenter`

    pub trait Presenter: Send {
        fn present(&mut self, visible: &Visible);
    }

- Called on the daemon's main thread, **whole list every time**: the shown notifications in order from the first
  (top) card, and `waiting` (how many more would be shown with more room: show "+N" if wanted).
- Called once at the start with an empty list, then only when the list changed. A change is: a notification arrives
  and gets room, is replaced (its `rev` changes), closes or expires, the modes or the config change what is
  invisible, `max-visible` or `group-by` change. Equal lists are not repeated.
- It must return at once. The daemon's loop also serves D-Bus and the socket, and a slow `present` delays the next
  expiry. Hand the list to the UI's own thread or event loop and wake it (a channel plus a Wayland event, an
  eventfd...). `Visible` and what is in it is `Clone`; the notification is behind an `Arc`.
- Diffing is the UI's job: `Shown::notification.id` is the identity and `Shown::rev` changes whenever the content
  does, so a card with the same id and rev needs no redraw.

`Visible::now` is the daemon's clock (`Now::mono`) when the list was handed over, and `Shown::timeout`
(`Timeout { total, deadline }` on that clock, `None` if it stays) is what a line that runs out is drawn from:
`Timeout::left(now)` is 1 at the arrival and 0 at the expiry. The presenter adds the time it took to get the list to
its own thread. `Shown` carries: `notification` (`id`, `time`, `notice`: `app_name`, `app_icon`, `summary`, `body`, `actions`,
`hints`: urgency, category, `value` (progress), `image` (RGBA, at most 256 on a side), `image_path`, `resident`...),
`group` (opaque string, `Some` with `group-by`), `group_index` and `group_size` (its place among the group's
members, to stack them), `markup` (true: `markup::parse(body)`; false: `markup::literal(body)`) and `actions`
(false: show no buttons, `default` never has one).

What an image is: draw `hints.image` if present, else `hints.image_path` (a path or a `file://` URI, else an icon
name), else `app_icon` (a name to look up in the icon theme, or a path). That order is the specification's.

## `Feedback`

`Feedback` is `Clone + Send`; give a clone to the UI thread. Its calls never block and may be made from any
thread. Each is handled by the daemon as if the user had run the matching `notifctl` command: signals go out to the
application, subscribers (the center) hear of it, and the next `present` follows.

| call | meaning | result |
|---|---|---|
| `clicked(id)` | the user clicked the card | invokes `default` if the notification has it (the application is told, then it closes, reason 2), else dismisses |
| `dismissed(id)` | the close button, a key, a swipe | `NotificationClosed` reason 2, kept in the history, read |
| `dismissed_group(id)` | close all of the group of `id` | the same for each |
| `action(id, key)` | an action's button | `ActionInvoked(id, key)`, then reason 2 unless resident |

A call about an id that is gone, or an action the notification does not have, is ignored (logged on stderr): the
popup was a moment behind. The expiry is not the popup's business: it does not close a card by its own timer, it
waits for the next `present`.

## The system's UI cards

`Presenter::ui(&Ui)` (default: nothing) is called for the `ui` command of the control socket (`docs/protocol.md`): a
card of the system's own UI shown for a moment above the popups. Today the only card is a level (`Ui::Level`: the
volume, the microphone or the brightness, as a percent and whether muted); a device or a network coming up would be
another. It is not a notification, so it bypasses the `Center` (nothing is queued, kept, signalled or sent to
subscribers), and the presenter owns its timer.

The popups draw it as deskkit's `notification::SystemCard` (a level is `LevelCard`, specimen `notification level`): a
card at the top of the stack, the popups below it, with nothing to grab. It takes no focus and no input (it is not in
the input region), is replaced by the next card and goes after `stays(ui)` (1.2 s for a level), when the surface closes
up or goes if nothing else is shown. A new kind is: a variant of `wire::Ui`, a card in deskkit with its
`SystemCard` variant (its `height`, its drawing), `system_card` and `stays` in `ui.rs`, a `notifctl ui` word, and a
specimen. The compositor's volume, mute and brightness keys run `notifctl level …`
(`compositor/compositor/src/config.rs`), which changes the level, shows this card and starts the daemon if needed.

## What the popup does not do

No state of its own about what exists (everything comes in the list), no timers, no D-Bus, no history. It has no key
hints (the decision for the popups; the `?` list is the center's). Its look is deskkit's with a specimen in the
gallery; `Config::look` (`[look]` of `notif.toml`) is what it may read for its placement, over `theme.toml`.
Hover pausing is a to-do (`../TODO.md`).

## The popups (`ui.rs`, `view.rs`)

`ui::start(feedback)` connects to the compositor, starts a thread that owns the connection and returns a presenter
whose `present` clones the `Visible` and sends it down a channel (calloop's, which wakes the thread). It reports an
error, and the binary logs instead, when it cannot connect or there is no `zwlr_layer_shell_v1`.

- **The surface** is a wlr-layer-shell surface on the `overlay` layer, anchored to the top edge only (so centred),
  320 x `stack_height` points (the card is 300 wide; 10 either side keep its edge uncut), exclusive zone 0, keyboard
  interactivity `none` (a popup never takes the keyboard), no output named, so the compositor puts it on the focused
  output. The **input region** is exactly the cards (`Layout::region`, from `deskkit::notification::stack_rects`): a
  click beside or between them goes to the window below.
- **Only while something is shown.** The first non-empty list makes the surface; the empty list destroys it (surface,
  buffer pool, pictures) and the allocator is asked to give the memory back (`malloc_trim`). The egui context with its
  fonts is kept for 20 s after that, so a burst of notifications does not read the fonts again, and then dropped. The
  thread sleeps in `poll` with nothing scheduled otherwise.
- **Drawing** is deskkit's `notification::stack` painted by deskkit's CPU rasteriser (`Raster::draw_argb`) into an
  `Argb8888` shared-memory buffer, exactly the code of the gallery's `notification stack`; the whole picture is drawn
  again only when it differs (`Signature`: ids, revisions, the length of each expiry line in pixels, the words of the
  times, the size, the scale). It is drawn on a list, on a configure and on a scale change, and while a popup with a
  timeout is shown when its line moves one pixel (never oftener than 10 times a second; a 5 s popup is about 15 pixels
  a second at scale 1) or a "time" turns ("now" to "1 m"). There is no frame loop.
- **The pointer.** Left button on a card is `Feedback::clicked(id)` (its `default` action, else it is dismissed);
  right button is `Feedback::dismissed(id)` (as mako's `on-button-right`); the middle button does nothing, as in mako.
  A click is a press and a release on the same card. The cursor is the pointing hand over a card. The wheel is not
  used. Hover does not pause the timers yet (`../TODO.md`).
- **Outputs and scale.** The compositor picks the output (focused); the buffer scale is the integer scale the compositor
  reports for the output the surface is on (`wl_surface.enter`), first guessed as the largest of the outputs so that
  the first picture is not blurred. A surface moved to another output is drawn again at its scale. There is no
  `wp_fractional_scale` (as in the hub): a fractional output scale gets the integer one the compositor reports.
  Not tried on a scaled output (the rig's is 1).
- **Pictures** are what the daemon holds (`hints.image`, RGBA, at most 256 a side), else the file of `image-path`
  or `app-icon` (a path, a `file://` URI, or an icon name looked up as a PNG in `hicolor` and the pixmaps; a JPEG or
  PNG up to 8 MiB, shrunk to 256). SVG icons and the other themes are not looked up yet. They are made on the popup
  thread, once for a notification and its revision, so that the daemon's loop never waits for a file.
- A body is shown as plain text: the markup's tags are read and dropped (`markup::plain`).
- If the compositor takes the surface away (`closed`: no output), the next list makes it again.

### Why the CPU, and what it costs

The popups need a few rectangles, text and one small picture, and appear rarely: the same as the lock and the grant
prompt, which are drawn by `deskkit::raster` for that reason. The alternative, egui on EGL/glow as the hub does, would load
the GL driver into the daemon, which is up all the time. Measured with the nested rig below (`PSS` of `desk-notify`,
in kB, the popups of the rig showing a plain card, then five with a picture and a progress bar):

| state | PSS |
|---|---|
| at rest (connected, no surface) | 5.3 MB |
| one popup shown | 12.0 MB |
| five popups shown, a picture, "+ 2 more" | 13.2 MB |
| nothing shown, within the 20 s | 12.5 MB |
| 20 s after the last popup went | 9.9 MB |

For comparison `just mem` on the running desktop: the hub, which draws with GL, is 182 MiB (96.6 RAM + 85.6 graphics
buffers), the lock, on the CPU, 36 MiB. About 4.5 MB of what the fonts cost stays after the context is dropped (caches
of the font discovery, not returned by the allocator); that is the floor to improve, e.g. by reading the fonts
without the system fallbacks. The first popup after a quiet time pays for installing the fonts (some 100 ms).

### Testing

`cargo test -p desk-notify` covers `view.rs` (hit testing, the input region, the buttons, the times, when the picture
next changes) and the daemon on a private bus. The popups themselves are tried in a compositor of their own:

    just notif::nested /abs/out      # screenshots and run.log

`notif/tests/nested.sh` starts a headless sway (no window on your screen) in a pid namespace, which hosts the
repository's compositor in a fullscreen window, a private session bus (`dbus-daemon`, its own runtime and config
directories) and the daemon; `steps.sh` runs under `cctl allow` (the nested compositor approves the grant itself:
`COMPOSITOR_DEV_GRANTS`) and sends notifications with `notify-send` (plain, critical, a picture by `-i`, a progress
replaced in place with the synchronous hint, a long one, seven so that two wait), takes screenshots with `grim` of the
nested compositor, clicks with `cctl click` (left, right, beside the cards), lets a 3 s notification expire, and reads
the daemon's Wayland log (`WAYLAND_DEBUG`) for the surfaces made and destroyed. Read the PNGs and `run.log`. It
never touches the session's bus, compositor or notifications.

What it showed: the cards are those of the gallery's `notification stack` specimen (outlined, the picture at the
right, the progress bar, "+ 2 more", the critical dot); a replacement of the volume card stays one card; a left
click dismissed the top card, a right click the next, a click beside the cards changed nothing; the expiry line
shortened from the second to the third second and the surface was destroyed after the expiry.
