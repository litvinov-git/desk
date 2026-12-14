# Design and failure modes

## Who does what

The compositor (`compositor/compositor/src/handlers/lock.rs`) implements the server side of ext-session-lock-v1 and
nothing else about locking: it hides the session, shows only the lock surfaces, routes the keyboard to them, and
refuses input and IPC commands that would change the session. `Lock` (the key `Super+Ctrl+Escape`, the lid, `SIGUSR1`,
and `lock` over the IPC socket) all end in `State::lock_screen`, which starts `desk-lock` (configured as `lock_command`
in `config.rs`, found in `PATH`) with the compositor's environment. The client then does the whole job:

1. binds `ext_session_lock_manager_v1`, sends `lock`, and waits for `locked` or `finished`;
2. creates a lock surface for every monitor (also for monitors that appear later) and paints them with shared memory
   buffers (no GPU, no EGL);
3. takes the keyboard (key repeat included), feeds the keys to `authkit::Entry`, and on Return checks the password with PAM on a
   thread;
4. only when PAM says yes, sends `unlock_and_destroy`, does a roundtrip so the compositor has it, and exits 0.

## What happens when things go wrong

| Situation | Result |
|---|---|
| `desk-lock` is not installed or cannot be started when the lock is asked for | Nothing is locked; the compositor logs an error. Deliberate: the alternative locks the user out of a session nothing can unlock. Check `desk-lock` is in `PATH`. |
| The client starts but crashes before the compositor confirms the lock | Nothing is locked. |
| The client dies (crash, kill, panic) while the session is locked | The session stays locked, the monitors show nothing. The compositor starts the client again within 2 s (the watchdog in `handlers/lock.rs`); the new client takes over the dead lock. |
| The client hangs (alive but not answering) | The session stays locked and is not taken over. Switch to a text console (`Ctrl+Alt+F2`), log in and `pkill -x desk-lock`: the compositor then starts a fresh one. VT switching is never blocked by the lock. |
| A second client asks for the lock while one lives | The compositor refuses (`finished`) and that client exits 1, leaving the first alone. |
| PAM fails, is missing, or returns an error | The message is shown ("wrong password" or PAM's own text); the session stays locked. |
| The wallpaper is missing, cut short or not a plain file | The screen is black, as without one. |
| Drawing fails | The surface keeps its last picture (or stays blank); keys still work. |
| No keyboard seat | The lock stays up and waits for a keyboard to appear. |
| The compositor crashes | The session is gone with it, as always. |

The last resort when the lock cannot be got out of: a text console, then `pkill -x compositor` (which ends the whole
session) or log in again.

## Visual design

Built from `deskkit/mockup/free/lock-classic.html` (open it in a browser; keys 1 to 6 are its states), in the colours of
the hub. The picture is `deskkit::lock` (`deskkit/ui/docs/lock.md`); this program fills in what it shows.

Decided, with the user: the time, the date, the password field and, under it, pills for the keyboard layout, Caps Lock
and the battery, straight on black or on the wallpaper. No boxes around the clock or the password area, and no key hints at the foot. Nothing
is shown that the lock did not show before: no user name, media or notifications.

The font is deskkit's, set up on a thread because FastFrame asks the desktop portal. Until it is there (about 0.1 s) the
screen is plain black, so no other font flashes first; after 1 s the words are drawn in egui's own font, so that a
lookup that hangs does not leave the lock blank. Sizes grow with the monitor's height over 1080 px.

egui renders on the CPU (`deskkit::raster`): a few hundred triangles when the content changes (each minute, on a key, when
the battery or layout changes). The layout names are read from the keymap the compositor sends.

## Wallpaper

Decided, with the user: a picture may be behind the lock screen, blurred and dimmed, worked out once ever rather than at
every locking.

It is set in `~/.config/desk/theme.toml` (`$XDG_CONFIG_HOME`), for the whole desktop (top-level keys, before any
`[section]`), and `lock.toml` beside it overrides it for the lock key by key (`wallpaper = ""`: none). Every key is
optional:

    wallpaper = "~/Pictures/picture.jpg"   # jpeg or png; without it the screen is black
    blur = 24                              # radius in pixels on a monitor 1080 high; 0 keeps it sharp
    dim = 50                               # percent darker

The `wallpaper` crate (`../../wallpaper/`, shared with the hub) does the work. `desk-lock wallpaper` is an ordinary program that locks nothing. It asks the compositor for the monitors'
logical sizes, and for each turns the picture upright, crops it to cover, blurs and dims it, and writes raw `Xrgb8888`
pixels to `$XDG_DATA_HOME/desk/lock-wallpaper/WxH.xrgb` (`~/.local/share/...`), with a `stamp` of what they were made
from: the picture's path and time of change, the blur and the dimming.

When the lock finds the stamp out of date (or no whole picture), it runs that command as a process of its own and shows
the result when it is done; until then the previous one, or black. So a change in the config shows at the next locking,
a second or so late that once. Monitors are not in the stamp: after adding one, run `desk-lock wallpaper`. A config with
a mistake in it leaves what was prepared, and says so on stderr. Without `wallpaper` in the config the screen is black,
and the command removes what was prepared.

Locking only reads those bytes, on the thread that also gets the fonts, so the picture and the words
appear together. It reads the config and the stamp, and looks at the picture's time of change only after that. The process holding the session decodes nothing: a file is used only if it is a plain file exactly as
long as its name says, and otherwise the screen is black. A monitor nothing was prepared for gets the largest picture
scaled over it, once. The files are the user's, so the user's programs can change what is behind the lock's words; they
cannot change the words, which are drawn over it.

## Testing

`cargo test -p authkit` covers the typing logic; `-p deskkit` the battery readings, the layout name parsing and the
rasteriser. The rest is tried
in a nested compositor (`compositor/docs/testing.md`):

    target/release/compositor --winit &        # note its pid, signal only that one
    WAYLAND_DISPLAY=<the nested socket> target/release/desk-lock

or trigger it from inside with `kill -USR1 <the nested compositor's pid>`. With the real PAM stack only a correct
password may be typed. To test a wrong one, swap `pam_start` in `authkit/src/pam.rs` for `pam_start_confdir` (an extra argument before the handle pointer:
a directory with a `system-auth` file `auth required pam_exec.so quiet expose_authtok /abs/check.sh`, whose script reads
the password from stdin and exits 0 only for `secret`). That change must never be committed or released.

## Not done

- No fractional or per-monitor scale: the buffer is the size the compositor configures, at scale 1.
- No fingerprint or other PAM prompts than the hidden password prompt.
- No idle trigger: locking on idle is the compositor's or an idle daemon's job (a call to `desk-lock` or `lock` over IPC).
