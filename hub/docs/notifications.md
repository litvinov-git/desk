# The notification center in the hub

The hub's column of notifications: the third column, right of the apps. Its look and keys are `deskkit::notification`
(`deskkit/ui/docs/notification.md`); this is how the hub is given its data and what it asks back.

## The column

- `notifications = false` in `~/.config/desk/hub.toml` leaves it out; it is on by default, and followed while the hub runs.
- With `processes = true` too there are four columns: machine, apps, notifications, processes (`hub::columns_with`); a narrow
  screen leaves out the machine, then the processes, then the center. Without either the apps stay in the middle as before.
- It is one of the hub's regions: Shift + `j`/`l` moves the focus to it, the pointer too. Its keys are the center's (X dismiss,
  R read, C clear all, D do not disturb, Enter open, F search) and are in the `?` list.
- It has no pane name and is not in the Space menu or the mini hub: it is a column to see and clear, not a tool to visit.
  If it is wanted in the mini hub one day it is a `Tool` over the same `Center` and a pane `not` (the first letters of
  "notifications", as `net`, `blu`, `aud`, `clp` are of theirs).

## The seam: `src/notifs.rs`

    trait Source {
        fn go_live(&mut self, ctx: &Context) {}      // only on the running hub: remembers the context
        fn wanted(&mut self, on: bool) {}             // the column is on or off (the config, followed live)
        fn poll(&mut self) -> Option<Event>;          // once a frame, never waits: the whole list again, or Off(why)
        fn ask(&mut self, act: Act);                  // what the user did
    }

The types are deskkit's: `notification::Notification` (what a card shows), `Event::Listed { items, dnd }` (newest first, and
whether do-not-disturb is on) and `Event::Off(why)` (drops what was listed), and
`Act::{Open, Dismiss, Read, Clear, Invoke { id, action }, Dnd(on)}`.
The hub holds `notifs: Box<dyn Source>`; `Hub::use_notifications` puts one in (`wl.rs` puts the daemon's, on the big hub only:
the mini hub has no center). `Offline` (the default, and what a test has) says "No notification service" once; `Fake` (tests
only) keeps a list in memory and changes it as the daemon would. `Hub::follow_settings` calls `wanted` when `notifications`
changes, so `notifications = false` means no connection and no thread, and turning it on at runtime starts them.

## The source over the daemon: `src/notifs/daemon.rs`

`Daemon` speaks `notif_core`'s wire types (`notif/docs/protocol.md`) over `$XDG_RUNTIME_DIR/desk-notify-$WAYLAND_DISPLAY.sock`.
Nothing runs until the hub is live and the column wanted; then a session starts two threads:

- the **reader** (`notifs`) connects, `subscribe`s (the snapshot, then events), keeps the model (active and history,
  newest first by arrival, at most 100 listed) and, when an event changed what is listed, sets a flag and calls
  `ctx.request_repaint()`. Events that do not change the list (`shown`, `invoked`, `reloaded`) wake nothing. It blocks in
  `read` between events.
- the **actor** (`notifs-asked`) asks on a connection of its own (the subscribed one takes no requests): the acts, the pictures,
  and the history again after a `closed`. It sleeps on a channel; its connection is made when first needed and again after it
  broke (a request has a 5 s patience, so a hung daemon does not hang it).

`poll` takes the lock, and if the flag is set (or the minute changed) builds the `Listed` or `Off`; it never waits.

**What the center sees.**
- *Closed ones stay*, read, as the history, newest first by the time they came (the daemon keeps 50 by default, `max-history`);
  they have no actions. A `closed` moves the card to the history at once and the history asked for after it corrects it
  (a notification the rules did not keep is gone). The popups' grouping (`Info::group`) is not the center's, which lists by day.
- *Time and group are the hub's* (`notifs/said.rs`, over `base::local_time_at` and `base::local_day`): "now" under a minute,
  "3 m" under an hour, then the clock ("14:06"); the group is "Today", "Yesterday" or the date ("12 December"). `poll` builds
  the list again when the minute changes, which is when the hub redraws for its own clock, so ages move on with no timer of
  its own. deskkit shows the text as given.
- *Pictures* come after the list, lazily and bounded: only the first 24 listed are asked, one request each (`image` of the
  protocol for an `image-data` hint, or the file an `image-path` hint names: an absolute path or `file://`, at most 8 MiB and
  8192 px, PNG or JPEG; an icon name is not a picture), shrunk to at most 128 px on a side (mean of blocks, alpha weighted) and
  kept as one `Arc` per notification, so deskkit's texture is made once. A picture is dropped when its notification leaves the
  first 24 or the list, and the center drops the texture with it. A category beginning `im` (a message) makes the picture round.
- *Acts* are shown done at once in the model (so a list that comes before the daemon's confirmation does not bring a dismissed
  card back) and sent: `Read` is `mark-read`; `Open` is `invoke` of the default action (which also dismisses it, unless
  resident) and, if there is none or it is in the history, `mark-read`; `Invoke` is `invoke` with the key; `Dismiss` is
  `forget` (the protocol's one addition for the center: removes it from the history, closing it first if active, so that
  X really removes a card); `Clear` is `dismiss all` and `clear-history`; `Dnd` adds or removes the mode `do-not-disturb`.
  A refused or failed act marks the list changed, so the next list is the truth.

**Starting the daemon.** Nothing in the session starts `desk-notify`; it is D-Bus activated by the first notification. When the first connection fails and the socket file does not exist, the real source (`Daemon::new`, not `Daemon::at`, so tests never touch the bus) asks the session bus once to start `org.freedesktop.Notifications` (`dbus-send … StartServiceByName`, detached, errors ignored), and the watch below finds the socket when it appears.

**Connecting, and why it is idle-friendly.** There is no polling loop. While there is no daemon, the reader blocks in
`poll(2)` on an inotify watch of the runtime directory for the creation of the socket's name (and an eventfd that ends the
session), so a daemon that starts later is found at once and a missing one costs nothing. When the connection ends (the
daemon died, or dropped a slow client) the model is emptied (`Off`: "No notification service", nothing kept) and the
reader connects again at once, then waits for the file as above. Two timers exist, both bounded: a socket that is there but
refuses (a daemon between `bind` and `listen`, or the leftover of a dead one) is tried again after 50 ms, doubling, six times,
then waited for by inotify; and a connection that ends at once again and again is retried after 1 s doubling to 30 s. Without
inotify it falls back to such a timer (2 s doubling to 60 s). Turning the column off sets the stop flag, writes the eventfd and
shuts the connection down, which ends both threads (they are not joined); a session's state is its own, so a thread still
ending writes where nobody reads. The measured cost of an idle session in the nested test: no context switch of either
thread in five seconds.

Tests: `notifs/daemon/tests.rs` runs the source against a stand-in daemon on a socket (the list, the events, the acts,
pictures and their bounds, the file pictures, the daemon appearing, dying with its socket left behind and coming back, the
column turned off and on, the minute), `notifs/daemon/real.rs` against the real `desk-notify` on a private session bus
(notifications, pictures, read, an action, open, dismiss, do-not-disturb, clear, a killed and restarted daemon, the column
off and on). The real one needs `desk-notify` built beside the tests (`just hub::check` builds it; `HUB_TEST_DESK_NOTIFY`
names another) and `dbus-daemon`; without them it says so and passes. `notifs/said.rs` tests the times with a zone of its own.

The popups are not the hub's: the daemon (or its own surface) draws them with `deskkit::notification::stack`.

## Not done

- The center has no pane in the mini hub (above).
- A picture beyond the first 24 cards is not shown; an icon name (`app_icon`, an `image-path` that is a name) is not looked up.
- A notification's body markup is flattened (`notif_core::markup::plain`): links and emphasis are not drawn.
