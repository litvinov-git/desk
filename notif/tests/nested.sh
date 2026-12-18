#!/bin/bash
# End-to-end check of the popups in a compositor of their own, away from the session (see ../docs/popup.md, "Testing").
#
#   notif/tests/nested.sh OUTDIR     # from the repository root, after `cargo build -p desk-notify -p notifctl -p cctl
#                                    #   -p compositor`; leaves PNGs and a log in OUTDIR
#
# A headless sway (no window on your screen) hosts the repository's compositor in a window of 1920x1080, which hosts the
# daemon; a private session bus, runtime directory and config. Everything is started by this script and stopped by pid
# (the sway runs in a pid namespace of its own, so leaving it ends all). Nothing here touches the session's bus,
# compositor or notifications. The checks are in `check.sh`, which this starts inside.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
out=$(realpath -m "${1:?usage: nested.sh OUTDIR}")
mkdir -p "$out"
rt=$(mktemp -d /tmp/notif-nested.XXXXXX)
chmod 700 "$rt"
trap 'rm -rf "$rt"' EXIT
cat > "$rt/sway.conf" <<CONF
output HEADLESS-1 resolution 1920x1080
for_window [title=".*"] fullscreen enable
exec env OUT=$out ROOT=$root RT=$rt bash $here/check.sh
CONF
env -i PATH=/usr/bin:/bin HOME="$rt" XDG_RUNTIME_DIR="$rt" WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 \
    WLR_RENDERER=pixman \
    unshare --user --map-current-user --pid --fork --mount-proc --kill-child \
    sway -c "$rt/sway.conf" > "$out/sway.log" 2>&1 || true
echo "done; see $out"
