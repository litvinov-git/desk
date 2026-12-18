# TODO

What is not done yet, across the whole desktop. What belongs to one project is in that project's file:

| Project | First in line |
|---|---|
| [hub](hub/TODO.md) | unify the tools' UX, launcher speed |
| [files](files/TODO.md) | a graphical one on `files-core` |
| [compositor](compositor/TODO.md) | grant indicator and revoke key, `screenshot` command |
| [player](player/TODO.md) | fonts and cosmetics, then playlists |
| [deskkit](deskkit/TODO.md) | type-scale roles, known gaps |
| [lock](lock/TODO.md) | fractional scale |
| [screenshot](screenshot/TODO.md) | window capture, annotation |
| [term](term/TODO.md) | the Rex client, scrollback search |
| [notif](notif/TODO.md) | what the popup UI and the daemon still lack (hover pause, sorting and placement keys, a history that survives restarts) |
| login | the login manager and its greeter, not started (notes: [`login/docs/login.md`](login/docs/login.md)) |

## Across the desktop, and tools not started

- the hub grown from its first draft into a launcher and a portal for quick access to all of the tools (it lives in the surface under the usual wayland clients, so it shows up on an empty workspace in full screen)
- one hub process that also draws the ordinary windows of the light tools (the player first, then settings panels and the notification center), to save memory; the file manager, compositor, lock and grant prompt stay separate. Not planned: the experiment saved about 39 MB of the 80 MB it had to (`hub/docs/single-instance.md`)
- the indicator and revoke key for the ipc grants (the password prompt exists)
- the password prompt drawn with a bundled font only: it uses the desktop's fonts, which the user's own processes can change to make its text mislead (`compositor/docs/control.md`, decision 7)
- sound settings panel
- full featured iwd or network manager frontend
- quick audio settings
- possibly a full pipewire jack frontend
- a gui file manager (the terminal one, `files/`, exists)
- **to think about (mine)**: how widgets scale and morph at extreme zooms and screen ratios (noted 2026-12-15, after the mini hub's header cut the network figure to `…` at 1.2 zoom)
- no dependency on systemd (where it is used or assumed, and the order: `docs/no-systemd.md`)
