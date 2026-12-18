# What the check does once the compositor is up (sourced by check.sh, in the headless sway; the variables are its).
# Each screenshot is looked at by whoever runs this: the PNGs are the result, with run.log.
cd "$ROOT"
bin=$ROOT/target/debug
python3 -I "$ROOT/notif/tests/make-png.py" "$RT/picture.png"
log() { echo "[$(date +%T.%N | cut -c1-12)] $*" >> "$OUT/run.log"; }
shot() { grim "$OUT/$1.png"; log "screenshot $1"; }
pss() { awk '/^Pss:/ {print $2}' "/proc/$1/smaps_rollup" 2>/dev/null; }
list() { "$bin/notifctl" list 2>&1 | head -n 20; }
sleep 2

WAYLAND_DEBUG=1 "$ROOT/target/release/desk-notify" > "$OUT/daemon.log" 2>&1 & daemon=$!
sleep 1.5
log "at rest: pss $(pss $daemon) kB"
notifctl="$ROOT/target/release/notifctl"
list() { "$notifctl" list 2>&1 | head -n 20; }

# One notification, the plain one.
notify-send -a Backup -t 0 "Backup finished" "290 GB in 14 min, 0 errors."
sleep 1; shot 1-plain
log "one shown: pss $(pss $daemon) kB"

# Critical, with a picture, a progress that is replaced in place, and more than max-visible.
notify-send -a Power -u critical -t 0 "Battery low" "8% left, about 12 minutes."
notify-send -a Screenshot -t 0 -i "$RT/picture.png" "Screenshot saved" "Pictures/Screenshots/2026-12-18 14.07.png, copied"
notify-send -a Volume -t 0 -h int:value:30 -h string:x-canonical-private-synchronous:volume "Volume 30%"
sleep 0.5
notify-send -a Volume -t 0 -h int:value:74 -h string:x-canonical-private-synchronous:volume "Volume 74%"
notify-send -a Terminal -t 0 "Build of compositor, deskkit, hub and the lock failed: the linker could not find a library" "error: linking with cc failed: exit status: 1, and then a very long explanation that goes on and on until it has to be cut"
notify-send -a Late -t 0 "Sixth" "waits"
notify-send -a Later -t 0 "Seventh" "waits"
sleep 1; shot 2-stack
log "stack of five and more: pss $(pss $daemon) kB"
list >> "$OUT/run.log"

# A click on the top card (the newest, "Seventh" is waiting; the top is the Terminal's) opens it: dismissed here, it has no default action.
cctl_out=$("$bin/cctl" click 960 60 2>&1); log "cctl click: $cctl_out"
sleep 1; shot 3-after-left-click
list >> "$OUT/run.log"
# A right click on the top card dismisses.
cctl_out=$("$bin/cctl" click 960 60 right 2>&1); log "cctl right click: $cctl_out"
sleep 1; shot 4-after-right-click
list >> "$OUT/run.log"
# A click beside the card goes through (to the compositor's empty ground): nothing is dismissed.
"$bin/cctl" click 300 60 >/dev/null 2>&1; sleep 0.5
log "after a click beside the cards:"; list >> "$OUT/run.log"

# Close everything, and the surface goes.
"$notifctl" dismiss -a >/dev/null 2>&1
sleep 1; shot 5-empty
log "empty: pss $(pss $daemon) kB"

# A system UI card, a level (the volume keys), is no notification: a slider card alone, then above a popup; nothing is queued or kept.
"$notifctl" ui level volume 42; sleep 0.4; shot 5a-level
notify-send -a Backup -t 0 "Backup finished" "290 GB in 14 min, 0 errors."
"$notifctl" ui level brightness 80; sleep 0.4; shot 5b-level-over-popup
"$notifctl" ui level input 0 muted; sleep 0.4; shot 5c-level-muted
log "level: queue is $(list | wc -l) line(s), history $("$notifctl" history | wc -l)"
sleep 1.6; shot 5d-level-gone
"$notifctl" dismiss -a >/dev/null 2>&1; sleep 0.5

# Expiry: a notification of 3 s shows its line shrinking, and is gone after it.
notify-send -a Timer -t 3000 -i "$RT/picture.png" "Expires" "in three seconds"
sleep 1.2; shot 6-expiry-early
sleep 1.0; shot 7-expiry-late
sleep 2.5; shot 8-expired
log "after expiry: pss $(pss $daemon) kB"
sleep 22
log "after the keep time: pss $(pss $daemon) kB"
grep -c "zwlr_layer_surface_v1@[0-9]*.destroy" "$OUT/daemon.log" | sed 's/^/layer surfaces destroyed: /' >> "$OUT/run.log"
grep -c "zwlr_layer_shell_v1@[0-9]*.get_layer_surface" "$OUT/daemon.log" | sed 's/^/layer surfaces made: /' >> "$OUT/run.log"

kill "$daemon" 2>/dev/null
