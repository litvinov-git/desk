# The clipboard's history (`clp`)

`hub/src/clips.rs` watches and keeps, `hub/src/tools/clp.rs` joins it to the card (`deskkit/ui/docs/clips.md`: what is
shown, the keys, the search).

## Watching

From the moment the hub runs (`go_live`) a thread with a Wayland connection of its own binds the first seat's data
control: `ext-data-control-v1`, or `wlr-data-control-unstable-v1` where that is all there is (the desk compositor, sway,
Hyprland and niri have them; a compositor with neither gets "Not recording" on the card). The primary selection (what is
merely marked with the mouse) is not kept.

Of each new selection one type is read: UTF-8 or other plain text; else `image/png` or `image/jpeg`; else
`text/uri-list`. So rich text comes back as plain text, a file manager's "copy" as the list of addresses, and a picture
offered only in another format is not kept. Reading and writing go through non-blocking pipes in one `poll` loop: an
owner has 3 s to hand over, a paster is let go after 10 s without taking more.

## What is never recorded

- A selection that offers `x-kde-passwordManagerHint` (KeePassXC, KWallet, Bitwarden's desktop app, `wl-copy
  --sensitive`): it is not even read. A password manager that does not mark its copies is recorded like anything else:
  delete the entry, or clear.
- The hub's own selection (marked `application/x-desk-hub-clip`).

## Bounds

200 entries; a text up to 1 MiB; a picture's file up to 8 MiB and 36 million pixels; 16 MiB for everything with the
thumbnails (320x240 at most), or what `clipboard_size` in `hub.toml` says, in MiB (looked at when the hub starts, when
`clp` is opened and before each write). The oldest go first; what is too large is not kept. Each content is kept once: copied
again, it moves to the top.

## Taking and dropping

Taking an entry makes the hub the clipboard's owner, until another program copies (or the hub ends: then the clipboard
is empty, as when any owner ends). Deleting or clearing also takes from the clipboard what the hub itself put there;
what another program owns is left there.

## On disk

By default nothing: the history is in memory and ends with the hub. With

    clipboard_save = true    # ~/.config/desk/hub.toml

it is written to `$XDG_STATE_HOME/desk/clipboard` (`~/.local/state/desk/clipboard`), mode 0600, in a directory created
0700, two seconds after a change and at once after a delete or clear, and read back when the hub starts. It is **not
encrypted**: whatever runs as the user can read it, as it can read the clipboard. Without the key, or with `false`, the
file is removed (the config is looked at when the hub starts, when `clp` is opened and before each write).

## Trying it

The ignored test `against_a_throwaway_compositor` copies and pastes with `wl-copy` and `wl-paste`, so it overwrites that
compositor's clipboard: run it only in a headless one of its own, never in a session in use.

    export XDG_RUNTIME_DIR=$(mktemp -d /tmp/clip-rt.XXXXXX) HOME=$(mktemp -d /tmp/clip-home.XXXXXX)
    WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman sway -c /dev/null &
    DESK_CLIPBOARD_TEST=1 WAYLAND_DISPLAY=wayland-1 <the hub test binary> against_a_throwaway --ignored --nocapture
