# Launcher benchmarks

How long a launcher takes from the key press to being on screen, the hub against others. Measured 2026-12-14.

## Results

Milliseconds, median (min–max). "First" is the first showing in a fresh session, "repeat" every one after it.
5 sessions, each with 5 showings of each launcher: 5 first and 20 repeat samples.

| Launcher | Kind | First | Repeat |
|---|---|---|---|
| **hub, after the changes below** (Super tap) | resident daemon | 333 (305–373) | **16** (8–26) |
| Vicinae 0.31.0 | resident daemon | 377 (373–383) | **31** (22–37) |
| hub before them (mini card, Super+M) | resident daemon | 348 (330–361) | **45** (37–52) |
| tofi (tuned) | new process each time | **49** (46–52) | **49** (39–56) |
| fuzzel 1.15.0 | new process each time | 142 (137–146) | 138 (133–150) |
| tofi (default) | new process each time | 162 (157–172) | 144 (135–183) |

- The hub's first showing happens once per start of the hub, so usually once per login. The same goes for Vicinae's.
- The launchers do not draw the same things. The hub draws a card with the clock, the machine's figures and apps with
  icons; Vicinae a command list with icons; fuzzel a list with icons; tofi a text list over the screen.
- Asyar 0.1.2 was not timed: it needs `libxdo`, which was not installed. Its README also says its global hotkeys do
  not work on Wayland.

## How it was measured

- **Start:** the compositor gets the key. **End:** the compositor has submitted its first frame holding the launcher's
  layer surface. That frame's contents were not checked; screenshots about a second later showed each launcher with its
  list drawn.
- The hub was opened by a Super+M bind, which there was then. The others are started through the same function a bind uses (`State::open`).
- A release build of the compositor with temporary timestamps, nested in a headless sway at 1920x1080, in a sandbox
  with no network, an empty home and no user configuration. The timestamps are not in the repository.
- A window (`rio`) was open behind the launcher.
- The hub was the installed build (commit `af5aadc`).
- tofi was built from commit `1eb6137` (`meson --buildtype=release`), in `drun` mode. Vicinae and Asyar were their
  release downloads.
- "tofi (tuned)" is `--font /usr/share/fonts/noto/NotoSans-Regular.ttf --hint-font false --ascii-input true
  --late-keyboard-init`. The last one sets the keyboard up after the first frame, so keys pressed before that are lost.
- Machine: Intel i5-10210U (UHD Graphics), Linux 7.3.8, **on battery**, `powersave` governor.
- Load: the 1-minute average after each session was 0.14–0.58. One snapshot, after session 4, showed Firefox using a
  whole core for a moment.
- Vicinae's daemon ran in every session, and its first-run welcome window stayed open behind the other launchers.
- A real panel adds its own wait for the next refresh, and real input adds the keyboard's.

### Samples (ms)

| Launcher | First (5) | Repeat (20, five per session) |
|---|---|---|
| hub | 361 330 354 348 339 | 38 50 46 44 46 50 44 37 40 44 52 45 50 41 51 47 42 45 38 46 |
| Vicinae | 373 377 374 382 383 | 23 30 34 22 27 37 32 32 30 25 37 31 34 32 32 26 31 26 37 31 |
| tofi tuned | 46 46 52 49 52 | 42 49 48 53 54 55 46 51 50 39 45 49 48 54 52 45 45 49 53 56 |
| fuzzel | 137 146 137 145 142 | 148 134 134 135 146 133 135 138 136 135 135 138 144 146 148 147 143 146 136 150 |
| tofi default | 172 164 162 157 160 | 145 147 141 145 150 148 135 138 143 146 154 138 138 144 142 183 147 149 142 144 |

## Earlier runs the same day

The same way of measuring unless noted.

| Run | hub first | hub repeat | fuzzel first | fuzzel repeat |
|---|---|---|---|---|
| Hub alone (load not recorded) | 405–445 (5) | 54 median, 48–68 (23) | – | – |
| Hub and fuzzel (load 0.8–1.6) | 308 median, 289–326 (5) | 48 median, 37–55 (20) | 150 median, 140–190 (5) | 141 median, 131–223 (20) |
| fuzzel alone, **not comparable** | – | – | 110 | 163 median, 103–166 (15) |

The last one ran in plain sway, ended when fuzzel committed its first frame, and had a build and two busy-looping
processes beside it. The hub's first showing differed between runs (308 to 445 ms); why is not known.

## Where the hub's time goes

Medians in ms after the key, from the "hub and fuzzel" run.

| Step done | First | Repeat |
|---|---|---|
| The compositor has started `hub mini` | 9 | 9 |
| That process runs | 13 | 13 |
| The hub has its message | 13 | 14 |
| The hub has read apps, machine, settings and network | 28 | 29 |
| The card has its size | 30 | 30 |
| Drawing starts | 41 | 32 |
| The first pass over the UI is done | 290 | 33 |
| Painted and swapped | 303 | 35 |
| The compositor has the frame | 305 | 36 |
| On screen | 308 | 48 |

## After the changes

Built the same day, and measured the same way (5 sessions, 5 first and 20 repeat samples; load 1.2–2.4):

- the compositor sends the hub the message itself instead of starting `hub mini`;
- the card is drawn with what the hub has, and reads applications, network and machine after that frame;
- the processes are read only while they are listed, and the card's figures also while it is away
  (`background_stats`, on by default, paused while locked).

| | First | Repeat |
|---|---|---|
| Before (Super+M) | 348 (330–361) | 45 (37–52) |
| After (Super tap) | 333 (305–373) | 16 (8–26) |

Repeat samples after: 26 11 22 18 22 11 21 16 16 14 14 16 25 16 18 16 18 23 13 8. The other launchers were not run
again. Super+M is no longer bound, so the key is now the tap, counted from the instant it is complete.

Checked in the same setup: keys typed right after the tap reach the card, a second tap puts it away, Super + a letter
opens it with the letter typed, and an application installed while it was away is listed.

The hub's CPU time with the card never shown, per 2 s: 3.9 ms reading in the background, 0.9 ms with
`background_stats = false`, 1.0 ms locked.

Not done: the first showing is as it was. About 250 ms of it are the first pass over the UI, probably icons and fonts
(not profiled); doing that when the hub starts would remove most of it.

## Cost of reading the machine

What a reading costs, measured on the real session with temporary tests (low priority, `powersave`, on battery):

| Read | CPU or wall time |
|---|---|
| Whole reading without processes, one every 2 s | 2.1 ms CPU |
| of which the battery's power figures | 0.7 ms CPU |
| Process scan, 251 processes | 4.9 ms |
| Listing the applications | 7.6 ms |
| The network in use | 1.0 ms |

- Before the changes, the installed hub with nothing to show used 32 ms of CPU in 60 s (0.054% of a core) and woke
  about 10 times a second across its threads; the clock needs one of those. What the others are for is not known.
- Power was **estimated, not measured**: reading in the background about 10 mW, the clock about 1 mW, assuming a busy
  core adds about 3 W. That is under 1% of an idle laptop's draw.
- TLP has no interface for programs to ask. `tlp-pd` offers that of `power-profiles-daemon`; the hub uses neither.

## Published figures

- [tofi's README](https://github.com/philj56/tofi) reports, for version 0.1.0 with tuned settings and from program
  launch to sway reporting the window on screen: 7.9 ms fullscreen and 2.3 ms as a small bar on a Ryzen 7 3700X at
  1440p; 13.4 and 2.6 ms on a Ryzen 5 5600U laptop on power (21.8 and 3.6 on battery); 98 and 45 ms on a Raspberry Pi
  Zero 2 W. These have another start and end point and other hardware, so they do not compare with the tables above.
- No millisecond figures were found for Vicinae or Asyar, and no independent comparison of launchers.

## Memory, for context

The hub and compositor as installed before the changes (not measured again since), in a real session about 13 minutes old (`just mem`, MiB):

| Process | RAM (PSS) | Graphics buffers | Total |
|---|---|---|---|
| hub | 82.7 | 63.6 | 146.3 |
| compositor | 44.8 | 50.6 | 95.4 |

The other launchers' memory was not measured.
