# lock: the desktop's lock screen

`desk-lock` is an ordinary Wayland client that locks the session through ext-session-lock-v1. It was the built in lock
screen of the compositor (`compositor/src/lockscreen/`, history kept) until it became its own program. One crate:
`lock/` (package and binary `desk-lock`). Paths in this file are relative to this directory; shell commands run from
the repository root.

Read `docs/design.md` before changing anything: a broken lock can lock the user out, and the failure modes are the
point of the design.

## Layout

| File | Role |
|---|---|
| `lock/src/main.rs` | the Wayland side: lock request, one lock surface per monitor, keyboard, PAM thread, one second timer |
| `lock/src/wallpaper.rs` | the wallpaper's pixels: prepared once, only read while locking |
| `lock/src/command.rs` | `desk-lock wallpaper`: prepares or takes away the wallpaper; locks nothing |
| `lock/src/config.rs` | `~/.config/desk/lock.toml`: the wallpaper, its blur and dimming |

The typing logic and the PAM check are `../authkit/` (shared with the compositor's grant prompt), the screen's look, the
password field and the CPU rasteriser are deskkit's (`lock`, `password`, `raster`).

## Checks

    just lock::check     # fmt, clippy, tests, rustdoc
    just lock::pkg       # builds pkg/PKGBUILD as you; just lock::install adds the sudo pacman call (the user's, never yours)

## Care

- Never unlock on any path except `Message::Checked(Ok)` from PAM. An error, a panic or a dropped connection must leave
  the session locked.
- Never leave test code (a stand-in PAM rule, forced battery values, an unlock-on-timer) in the tree, and never build a
  release with it. `docs/design.md` says how to test without risking the account.
- Do not test wrong passwords against the real PAM stack: three of them lock the account for 30 s, `sudo` included.
