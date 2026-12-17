#!/usr/bin/env python3
"""Key to frame: a key goes in through the compositor (`cctl key`), the terminal echoes it (`cat`, so the kernel's tty
does and no shell plugin is in the way) and draws it. From each server's WAYLAND_DEBUG log:

  delivery  harness starts `cctl key` -> the terminal's client library dispatches wl_keyboard.key (the same cctl and
            compositor path for both; only the terminal's wake-up differs)
  terminal  that event -> the next commit of a new buffer on the toplevel's surface (read, echo, parse, draw, swap)
  total     the two together

Not measured: the compositor's repaint after the commit, and the display. The window is the test's own and focused;
it is checked before every key and the block stops if the focus is anywhere else. Hands off the keyboard meanwhile.

usage: keys.py BLOCKS [PRESSES_PER_BLOCK] [--out FILE.json]
"""

import bisect
import json
import math
import random
import re
import sys
import time

from lib import Servers, cctl, midnight_of, ms, new_windows, paired_median_ci, stamp, summary, windows


def frames_and_keys(lines, midnight):
    xdg, top, attached = {}, set(), set()
    frames, keys = [], []
    for line in lines:
        if m := re.search(r"get_xdg_surface\(new id xdg_surface#(\d+), wl_surface#(\d+)\)", line):
            xdg[m[1]] = m[2]
        elif m := re.search(r"xdg_surface#(\d+)\.get_toplevel", line):
            if m[1] in xdg:
                top.add(xdg[m[1]])
        elif m := re.search(r"-> wl_surface#(\d+)\.attach\(wl_buffer#", line):
            if m[1] in top:
                attached.add(m[1])
        elif m := re.search(r"-> wl_surface#(\d+)\.commit\(\)", line):
            if m[1] in attached:
                attached.discard(m[1])
                frames.append(stamp(line, midnight))
        elif m := re.search(r"wl_keyboard#\d+\.key\(\d+, \d+, \d+, 1\)", line):
            if "->" not in line:
                keys.append(stamp(line, midnight))
    return frames, keys


def block(servers, name, presses):
    srv_base = {w["id"] for w in windows()}
    offset = servers.log_size(name)
    t_start = time.time()
    servers.client(name, command=("cat",))
    wid = None
    for _ in range(300):
        new = new_windows(srv_base)
        if new:
            wid = next(iter(new))
            if any(w["id"] == wid and w["focused"] for w in windows()):
                break
        time.sleep(0.01)
    else:
        print(f"{name}: no focused window", file=sys.stderr)
        return None
    time.sleep(1.0)  # whatever the window does when it starts is over
    injected = []
    for i in range(presses):
        time.sleep(0.12 + random.random() * 0.06)  # off the frame clock and any blink
        if not any(w["id"] == wid and w["focused"] for w in windows()):
            print(f"{name}: focus left the test window, stopping", file=sys.stderr)
            break
        injected.append(time.time())
        cctl("key", "a")
    time.sleep(0.3)
    lines = servers.log_since(name, offset)
    cctl("close", str(wid))
    for _ in range(300):
        if not new_windows(srv_base):
            break
        time.sleep(0.01)
    time.sleep(0.3)
    frames, keys = frames_and_keys(lines, midnight_of(t_start))
    rows, used = [], set()
    for t in injected:
        j = bisect.bisect_left(keys, t - 0.001)
        if j >= len(keys) or keys[j] in used or keys[j] - t > 0.1:
            rows.append((math.nan, math.nan))
            continue
        used.add(keys[j])
        f = bisect.bisect_right(frames, keys[j])
        rows.append((keys[j] - t, frames[f] - keys[j] if f < len(frames) and frames[f] - keys[j] < 0.1 else math.nan))
    stray = sum(1 for f in frames if not any(0 <= f - k < 0.1 for k in keys)) - 2  # the window's first frames
    return rows, max(stray, 0)


def main():
    args = sys.argv[1:]
    out = args[args.index("--out") + 1] if "--out" in args else None
    nums = [int(a) for a in args if a.isdigit()]
    blocks, presses = nums[0], nums[1] if len(nums) > 1 else 100
    if any(cctl("can", s).returncode for s in ("inspect", "windows", "input")):
        raise SystemExit("needs cctl grants: inspect, windows and input")
    servers = Servers(debug=True)
    names = ["foot", "desk-term"]
    data = {n: {"delivery": [], "terminal": [], "total": [], "stray": 0, "rounds": []} for n in names}
    try:
        for b in range(blocks):
            order = names[:]
            random.shuffle(order)
            for name in order:
                result = block(servers, name, presses)
                if result is None:
                    continue
                rows, stray = result
                d = data[name]
                d["stray"] += stray
                d["delivery"] += [r[0] for r in rows]
                d["terminal"] += [r[1] for r in rows]
                d["total"] += [r[0] + r[1] for r in rows]
                d["rounds"].append([r[1] for r in rows])
            print(f"block {b + 1}/{blocks}", file=sys.stderr, flush=True)
    finally:
        servers.stop()
    if out:
        with open(out, "w") as f:
            json.dump(data, f)
    for kind in ("delivery", "terminal", "total"):
        print(f"\n{kind} (ms)")
        print(f"{'':12}{'n':>5}{'min':>8}{'median':>8}{'p95':>8}{'p99':>8}{'max':>8}")
        for n in names:
            s = summary(data[n][kind])
            print(f"{n:12}{s['n']:5d}{ms(s['min'])}{ms(s['median'])}{ms(s['p95'])}{ms(s['p99'])}{ms(s['max'])}")
    print("\ncommits not following a key (blink, resize...):", {n: data[n]["stray"] for n in names})
    f, d = data["foot"]["terminal"], data["desk-term"]["terminal"]
    k = min(len(f), len(d))
    m, lo, hi = paired_median_ci(f[:k], d[:k])
    print(f"terminal, foot minus desk-term, median of paired presses and 95% interval: {ms(m)} [{ms(lo)}, {ms(hi)}]")


if __name__ == "__main__":
    main()
