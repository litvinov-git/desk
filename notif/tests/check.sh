#!/bin/bash
# Runs inside the headless sway (see nested.sh): the compositor, the daemon, notifications, screenshots.
set -u
cd "$ROOT"
bin=$ROOT/target/debug
[ -x "$bin/compositor" ] || { echo "build the compositor first" >&2; swaymsg exit; exit 1; }
host=$WAYLAND_DISPLAY
export XDG_CONFIG_HOME=$RT/config XDG_DATA_HOME=$RT/data XDG_CACHE_HOME=$RT/cache
mkdir -p "$XDG_CONFIG_HOME/desk" "$XDG_DATA_HOME" "$XDG_CACHE_HOME"
log() { echo "[$(date +%T.%N | cut -c1-12)] $*" >> "$OUT/run.log"; }

cat > "$RT/bus.conf" <<CONF
<busconfig><type>session</type><listen>unix:path=$RT/bus</listen>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>
CONF
dbus-daemon --nofork --config-file="$RT/bus.conf" 2> "$OUT/bus.log" & bus=$!
export DBUS_SESSION_BUS_ADDRESS=unix:path=$RT/bus
for _ in $(seq 50); do [ -S "$RT/bus" ] && break; sleep 0.1; done

# The compositor, in a window of the sway; no user tools (hub...) are started.
COMPOSITOR_DEV_GRANTS=1 PATH=$bin:/usr/bin:/bin RUST_LOG=info "$bin/compositor" --winit > "$OUT/compositor.log" 2>&1 & comp=$!
for _ in $(seq 100); do grep -q listening "$OUT/compositor.log" && break; sleep 0.1; done
nested=$(cd "$RT" && for f in wayland-*; do case $f in *.lock|"$host") ;; *) echo "$f";; esac; done | head -1)
log "nested display: $nested"
export WAYLAND_DISPLAY=$nested
export COMPOSITOR_SOCKET=$(ls "$RT"/compositor-*.sock 2>/dev/null | head -1)
log "ctl socket: $COMPOSITOR_SOCKET"

# The steps run under a grant (the nested compositor approves it by itself: COMPOSITOR_DEV_GRANTS), for cctl's clicks.
export ROOT OUT RT
"$bin/cctl" allow control: bash "$ROOT/notif/tests/steps.sh" >> "$OUT/run.log" 2>&1

kill "$daemon" "$comp" "$bus" 2>/dev/null
sleep 0.5
swaymsg exit
