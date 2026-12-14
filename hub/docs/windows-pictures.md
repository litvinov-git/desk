# `wrk` and `pic`

## wrk: the open windows (`src/toplevels.rs`, `src/tools/wrk.rs`)

Two ways to the list, tried in this order, on a thread of its own with its own connection:

1. **The desk compositor's socket** (`COMPOSITOR_SOCKET`): `windows` (scope `inspect`), `focus-window` and
   `close-window` (scope `windows`). The list is asked for every second while `wrk` is shown.
2. **`wlr-foreign-toplevel-management`** (sway, Hyprland, niri, …): events, no workspaces.

### Who gets the windows on the desk compositor

Titles and window control need a grant there (`compositor/docs/control.md`), because the socket is open to every
process of the user. The hub gets a **startup grant**: the compositor starts `/usr/bin/hub` itself (`Config::tools`),
checks that only root could have put that file there, keeps the process's pidfd and grants exactly `inspect` and
`windows`, to that process only (not to what it launches). It also starts it again when it dies, in place of the
`hub-session` loop.

Considered and not chosen:

- A `wlr-foreign-toplevel-management` global offered only to clients the compositor trusts: the same trust decision,
  with a protocol to implement in the compositor for it.
- Granting whatever `hub-session` starts, with `descendants`: every application the hub launches would get it too.
- The socket's safe tier: titles would be open to every process.

A hub that was started any other way (by hand, `hub-session`) sees a line saying so instead of the list.

What this trusts: that the hub does only what its user does with it. The one thing another process can ask of it is
to show or put away the mini card on a pane (`hub mini`, `mini.md`), which neither picks nor closes anything. A
same-user process cannot read its connection (the kernel's `ptrace_scope = 1`, on which grants rest anyway) and
cannot type into it without an `input` grant. It does read the user's files (desktop entries, icons, fonts, its
config, pictures' thumbnails), so a flaw in reading those would be worth more than before.

## pic: the wallpaper (`src/wallpapers.rs`, `src/tools/pic.rs`)

- The directory is `wallpapers = "…"` in `hub.toml`, `~/Pictures/Wallpapers` without it; jpg and png, also in its
  subdirectories (four deep, 1000 at most).
- Picking one sets the top-level `wallpaper` key of `theme.toml` and nothing else (`toml_edit`: comments, order and
  other keys stay; a link is written through; a file with a mistake is left as it is). Then `desk-lock wallpaper` and
  `compositor wallpaper` run, where installed; the hub sees the change itself within its 2 s tick and runs
  `hub wallpaper`. The compositor looks again when the hub is left or a workspace is shown.
- `hub.toml`, `lock.toml` or `compositor.toml` with a `wallpaper` of their own keep it; the card says which. They are
  never written.
- Small copies (320x200) are made by `hub thumbnails`, a process of its own at a low priority, so no picture is ever
  decoded in the hub; they are kept in `~/.cache/desk/hub-thumbnails` (named after path, size and time of change;
  those of pictures gone are removed). The hub reads those of the tiles in view and keeps 64 at most.
