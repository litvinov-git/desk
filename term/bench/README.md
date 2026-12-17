# Terminal benchmarks

How fast `desk-term` starts a window and answers a key, against foot (1.28, default config) on the same machine and
compositor. Run `./run_all.sh` (about 30 minutes; needs `cctl` grants `inspect`, `windows` and `input`, and no
keyboard use meanwhile: windows open and close on the live desktop, and `keys.py` types into its own test window).
Raw data of the run below is in `results/`.

- `startup.py`: a plain window, as a launcher key makes it. Rounds are interleaved with the three cases shuffled each
  round: foot (`footclient`), `desk-term --client` with the server's environment and the home directory (its spare shell
  is used), `desk-term --client` from another directory (a fresh shell). Measures when the compositor lists the window
  (`cctl windows` polled, resolution about 3 ms), when the window's shell waits for input (`/proc/PID/wchan` is
  `wait_woken`; 0 means it already did when the client started), and with `--debug` when the first buffer was committed
  (`WAYLAND_DEBUG` log of the server, wall clock to the microsecond).
- `keys.py`: key to frame. `cctl key a` goes through the compositor to a window running `cat` (the tty echoes, no shell
  plugin is in the way); the log gives when the terminal's client library dispatched `wl_keyboard.key` and when it next
  committed a new buffer. Checked before every key that the focus is the test window.
- Both servers are the harness's own, on private sockets (desk-term's through a symlinked `WAYLAND_DISPLAY`), stopped by pid.

## Results (2026-12-17, one machine, warm servers)

Startup, 100 rounds, ms after the client started (median, p95; difference foot minus desk-term (spare) per round, median
with its bootstrap 95% interval):

| | foot | desk-term (spare) | desk-term (fresh shell) | difference |
|---|---|---|---|---|
| window listed | 22.7, 24.0 | 6.8, 8.1 | 7.2, 8.3 | 15.8 [15.5, 16.0] |
| first buffer committed (debug run) | 22.6, 24.1 | 7.2, 7.7 | 7.0, 8.5 | 15.5 [15.3, 15.6] |
| shell waits for input | 53.2, 62.0 | 0 (spare used 100/100) | 45.5, 60.4 | 53.2 [52.6, 53.7] |

Key to frame, 400 presses each, ms (median, p95):

| | delivery | terminal | total |
|---|---|---|---|
| foot | 0.8, 0.9 | 0.8, 0.9 | 1.6, 1.7 |
| desk-term | 0.8, 0.9 | 0.6, 0.7 | 1.4, 1.6 |

## What it supports, and what it does not
- A key-launched plain window of `desk-term` is listed and drawing about 15 ms before foot's, and its shell is ready at
  once because of the spare; foot's takes about 53 ms. Without the spare (another directory) the shell is about as slow
  as foot's, so the spare is the whole of that gain, and the window itself is a client-path gain.
- Key to frame is about the same, a fraction of a millisecond apart. Far below the display's frame time, which neither
  side is measured to. This is not a claim of lower input latency.
- Foot ran with its defaults, on a server of its own; its client binary may start slower for reasons that have nothing to
  do with the design. foot has no spare shell, which could be added to any terminal.
- The first-buffer time is when the client committed, not when pixels reached the screen; the compositor's repaint and
  the display come after, equal for both here but not measured. `--debug` logging costs both servers a little: compare a
  debug run only with itself.
- The key test's confidence interval pairs presses by their order, not truly; the block order was shuffled. `delivery`
  includes `cctl`'s own start, equal for both. The log stamps when the client dispatched the event, so time the client
  spent not yet reading the socket is not in it.
- One machine, one compositor (the user's own), one day, warm servers. Cold start and throughput (`cat` of a big file)
  are not measured.

## Prior art for the spare shell
Searched 2026-12-17 (documentation and search results, not source code). The multiplexer psmux keeps a hidden warm server
and a warm pane for new sessions and windows ([warm-sessions.md](https://docs.rs/crate/psmux/3.3.2/source/docs/warm-sessions.md),
[pane.rs](https://docs.rs/crate/psmux/3.3.2/source/src/pane.rs)). Alacritty's single instance shares a process and its
rendering context between windows, as `desk-term --server` does ([note](https://dzx.fr/blog/alacritty-single-instance)).
No terminal emulator that pre-starts a shell was found (WezTerm, kitty, iTerm2, Ghostty, Windows Terminal, GNOME
Terminal, Zed, Warp, Fleet); that is absence in what was searched, not proof. Pre-started workers in general are old
(Android's Zygote, Chrome's zygote, prefork servers).

## Things that went wrong while making these (so they are not repeated)
- Detecting a new window by comparing the whole `cctl windows` text fires on a title change (the user's own window's
  title carries an animated indicator). Count window ids instead.
- foot has a short-lived helper child before the shell. The window's shell is the child that is alive just before the
  window is closed and gone after.
- `WAYLAND_DEBUG` stamps are UTC wall clock, to the microsecond, not local time.
- desk-term names its socket after `WAYLAND_DISPLAY`: a symlink with another name in the runtime directory gives a
  private server without touching the user's.
- A shell's readiness cannot be probed by typing: a typed command ran about 110 ms after the keys were in, because
  zsh-autosuggestions and zsh-syntax-highlighting work on every character. A single Ctrl-D sent at window time is lost
  (the shell is not reading yet); repeating it risks a stray Ctrl-D in the user's own window. `/proc/PID/wchan` being
  `wait_woken` is the probe used; it agreed with a `zle-line-init` hook (about 55 ms against 58 ms for foot).
- A launch from another directory or with another environment does not match the spare: measure the spare with the
  server's environment and the home directory, as `startup.py` does.
