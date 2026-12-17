#!/usr/bin/env python3
"""Plain-window startup: foot's server against desk-term's, interleaved in random order every round.

usage: startup.py ROUNDS [--debug] [--out FILE.json]

Per window: when the compositor lists it, when its shell waits for input (/proc), and with --debug when the first
buffer was committed (WAYLAND_DEBUG of the server; the logging costs both servers a little, so compare it with itself).
Cases: foot; desk-term with the launcher's environment and the home directory (its spare shell is used); desk-term from
another directory (a fresh shell, as for any launcher whose window is not plain).
"""

import json
import random
import sys

from lib import HOME, Servers, cctl, ms, paired_median_ci, plain_window, summary

CASES = [("foot", "foot"), ("desk-term (spare)", "desk-term"), ("desk-term (fresh shell)", "desk-term")]


def main():
    args = sys.argv[1:]
    debug = "--debug" in args
    out = args[args.index("--out") + 1] if "--out" in args else None
    rounds = int(next(a for a in args if a.isdigit()))
    if cctl("can", "inspect").returncode or cctl("can", "windows").returncode:
        raise SystemExit("needs cctl grants: inspect and windows")
    servers = Servers(debug)
    results = {label: [] for label, _ in CASES}
    bad = 0
    try:
        for i in range(rounds):
            order = CASES[:]
            random.shuffle(order)
            for label, name in order:
                r = plain_window(servers, name, cwd="/tmp" if "fresh" in label else HOME)
                if r is None:
                    bad += 1
                    r = {"window": float("nan"), "prompt": float("nan"), "spare": False, "frame": float("nan")}
                r["round"] = i
                results[label].append(r)
            if (i + 1) % 10 == 0:
                print(f"round {i + 1}/{rounds}", file=sys.stderr, flush=True)
    finally:
        servers.stop()
    if out:
        with open(out, "w") as f:
            json.dump(results, f)
    report(results, bad, debug)


def report(results, bad, debug):
    print(f"windows that could not be used: {bad}")
    kinds = ["window", "prompt"] + (["frame"] if debug else [])
    names = {"window": "listed by the compositor", "prompt": "shell waits for input", "frame": "first buffer committed"}
    for kind in kinds:
        print(f"\n{names[kind]} (ms after the client started)")
        print(f"{'':26}{'n':>5}{'min':>8}{'median':>8}{'p95':>8}{'p99':>8}{'max':>8}")
        for label, rows in results.items():
            s = summary([r[kind] for r in rows])
            spare = sum(r["spare"] for r in rows)
            print(f"{label:26}{s['n']:5d}{ms(s['min'])}{ms(s['median'])}{ms(s['p95'])}{ms(s['p99'])}{ms(s['max'])}"
                  + (f"   spare used {spare}/{len(rows)}" if "desk-term" in label else ""))
    print("\nper-round difference, foot minus desk-term (spare), median and 95% interval, ms")
    foot, dt = results["foot"], results["desk-term (spare)"]
    for kind in kinds:
        m, lo, hi = paired_median_ci([r[kind] for r in foot], [r[kind] for r in dt])
        print(f"  {names[kind]:28}{ms(m)}  [{ms(lo)}, {ms(hi)}]")


if __name__ == "__main__":
    main()
