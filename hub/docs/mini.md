# The mini hub

A second way to use the hub: a card the size of a large launcher over the windows, on the launchers' layer (`Top`), from
the same process. Its look is `deskkit::mini` (`deskkit/ui/docs/mini.md`): the clock and the machine in brief (in the machine's
place, what the tool shown says about itself, `Tool::header`; some tools have no header) over what would have the apps'
place in the hub.

## Using it

    hub mini [apps|menu|top|net|blu|aud|clp|wrk|pic|mus]

The desktop's compositor shows it on a Super tap over windows (and has `ToggleCard` to bind to a key), and sends the hub the same message itself (`protocol::card_message`),
which saves starting `hub mini`; it runs the command only if nothing took the message. It shows the card (on the pane named, else the applications), and put
again puts it away; with another pane it switches to it. Any other compositor can bind the same command. The screenshot,
the lock and the power cannot be asked for this way; they are in its Space menu as in the hub.

`q` goes from a tool back to the applications at once, where the tool has nothing open and no search or sort is in
progress (as in the hub).

Esc unwinds a step at a time (what is typed, the search, a pane back to the applications) and then puts the card away. So
do a click outside it, launching something, a tool that is done with the visit (`Tool::done`), and losing the keyboard
(the lock, another launcher's exclusive surface). `screen` puts the card away first and takes the picture 0.2 s later.

## Drawn first, read afterwards

A summoned card is drawn with what the hub already has; the applications, the network and the machine are read after
that frame and drawn in the next (`Hub::summoned`, `Hub::refresh`). So for a moment its figures are those of the last
time, and a newly installed application is not listed yet. The processes are read only while they are listed
(`Sampler::read_with`).

The card's figures (not the processes) are also read every 2 s while it is away, so they are current as it comes up.
Not while the session is locked: the hub has this desktop's compositor tell it of that (`mini::watch_lock`); under
another compositor it reads on. It costs about 3 ms of one core each time (the hub wakes every second
as it is, so no wake-up is added); its cost in power is estimated at under 10 mW, not measured. `background_stats = false`
in `~/.config/desk/hub.toml` turns it off; a change of the key takes effect the next time the card is shown.

## How it works

| File | Role |
|---|---|
| `src/mini.rs` | the command (a datagram to `$XDG_RUNTIME_DIR/hub-<display>.sock`, mode 0600), the focused monitor (the compositor's `monitors`), the network in use |
| `src/wl/mini.rs` | the surfaces |
| `src/ui.rs` | `Hub::mini`, `show_card`: the same logic as the hub, one card; both call `Hub::middle`, so the lists are the same code and look |

- Two surfaces, both mapped from the start: the card (`hub-mini`), and under it a sheet over the whole output
  (`hub-mini-outside`, a 1x1 buffer stretched with `wp_viewporter`) that dims the output (`deskkit::mini::DIM`) and
  that a click outside the card lands on. Put away, both are one transparent pixel with an empty input region and no keyboard. Without `wp_viewporter` there is
  no sheet: nothing is dimmed and a click outside goes where it would.
- Brought up, the card takes its size and the keyboard (`Exclusive`). On this desktop's compositor it moves to the
  focused monitor; elsewhere, with more than one monitor, the surfaces are made again so that the compositor picks.
- The command passes on `XDG_ACTIVATION_TOKEN` and the card is activated with it, so that what is typed right after the key,
  before the card has the keyboard, reaches it (`Action::Open`).
- State is its own: a second `Hub` with its own egui context, so what is typed or open in the hub stays there. When the
  card gives the keyboard back to the hub, the hub is as it was. Shared: the launch counts (the file is read again before
  a launch is counted), the zoom, and the clipboard's tool, whose watcher runs once: the one showing it takes it
  (`Hub::borrow_clipboard`). The other tools' backends run only while shown, so each view has its own.
- A tool that needs a backend running all the time must be lent the same way (`Panes::go_live`), or it runs twice.

## Checking it

In a headless sway or a nested compositor (`compositor/docs/testing.md`, "The hub"), with a private `XDG_RUNTIME_DIR`:
`hub mini` there finds that display's hub.

## One view at a time

The compositor decides what Super brings up (`Hub::view` over windows, `Hub::empty_view` on an empty workspace, in its
`config.rs`; by default the card and the full hub). `hub mini [pane]` while the full hub has the keyboard opens no card:
the pane is shown in the full hub, with the activation token shown by its surface.
