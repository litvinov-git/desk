"""What the terminal benchmarks share: private servers, plain windows, readiness from /proc, protocol logs.

Everything here runs against the live desktop through `cctl` (scopes: inspect, windows, input).
Servers are started by the harness on a private socket and stopped by pid; nothing of the user's is touched.
"""

import glob
import json
import math
import os
import random
import re
import statistics
import subprocess
import tempfile
import time

RUNTIME = os.environ["XDG_RUNTIME_DIR"]
HOME = os.environ["HOME"]


def cctl(*args):
    return subprocess.run(["cctl", *args], capture_output=True, text=True)


def windows():
    result = cctl("--json", "windows")
    if result.returncode:
        raise SystemExit(f"cctl windows failed: {result.stdout}{result.stderr}")
    return json.loads(result.stdout)


class Servers:
    """A foot server and a desk-term server of our own, each logging its Wayland protocol when `debug`.

    desk-term names its socket after WAYLAND_DISPLAY, so a symlink to the real display gives ours a name of its own and
    the user's running desk-term server stays out of it.
    """

    def __init__(self, debug):
        self.debug = debug
        self.dir = tempfile.mkdtemp(prefix="termbench.")
        self.link = os.path.join(RUNTIME, "wayland-termbench")
        if os.path.lexists(self.link):
            os.remove(self.link)
        os.symlink(os.environ["WAYLAND_DISPLAY"], self.link)
        self.env = dict(os.environ, WAYLAND_DISPLAY="wayland-termbench")
        if debug:
            self.env["WAYLAND_DEBUG"] = "1"
        self.foot_sock = os.path.join(self.dir, "foot.sock")
        self.logs = {"foot": os.path.join(self.dir, "foot.log"), "desk-term": os.path.join(self.dir, "desk-term.log")}
        self.foot = self._start(["foot", f"--server={self.foot_sock}"], "foot")
        self.dt = self._start(["desk-term", "--server"], "desk-term")
        dt_sock = os.path.join(RUNTIME, "desk-term-wayland-termbench.sock")
        for _ in range(100):
            if os.path.exists(self.foot_sock) and os.path.exists(dt_sock):
                break
            time.sleep(0.1)
        else:
            raise SystemExit("the servers did not come up")

    def _start(self, argv, name):
        log = open(self.logs[name], "wb") if self.debug else subprocess.DEVNULL
        return subprocess.Popen(argv, env=self.env, stdout=subprocess.DEVNULL, stderr=log)

    def pid(self, name):
        return (self.foot if name == "foot" else self.dt).pid

    def client(self, name, command=(), cwd=HOME):
        """The launcher's side: the same environment as the server and the home directory, as a key bind gives."""
        if name == "foot":
            argv = ["footclient", "-s", self.foot_sock, *command]
        else:
            argv = ["desk-term", "--client", *command]
        return subprocess.Popen(argv, env=self.env, cwd=cwd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def log_size(self, name):
        return os.path.getsize(self.logs[name]) if self.debug else 0

    def log_since(self, name, offset):
        with open(self.logs[name], "rb") as f:
            f.seek(offset)
            return f.read().decode(errors="replace").splitlines()

    def stop(self):
        for p in (self.foot, self.dt):
            p.terminate()
        for p in (self.foot, self.dt):
            try:
                p.wait(5)
            except subprocess.TimeoutExpired:
                p.kill()
        for path in (self.link, os.path.join(RUNTIME, "desk-term-wayland-termbench.sock")):
            if os.path.lexists(path):
                os.remove(path)
        for f in glob.glob(os.path.join(self.dir, "*")):
            os.remove(f)
        os.rmdir(self.dir)


def children(pid):
    found = set()
    try:
        tasks = os.listdir(f"/proc/{pid}/task")
    except OSError:
        return found
    for task in tasks:
        try:
            with open(f"/proc/{pid}/task/{task}/children") as f:
                found.update(int(x) for x in f.read().split())
        except OSError:
            pass
    return found


def waiting(pid):
    """Whether the process sits in a read on its tty: a shell at its prompt."""
    try:
        with open(f"/proc/{pid}/wchan") as f:
            return f.read() == "wait_woken"
    except OSError:
        return False


def new_windows(base):
    return {w["id"] for w in windows()} - base


def plain_window(servers, name, cwd=HOME, timeout=0.45):
    """One plain window (no command): when it is listed by the compositor, and when its shell waits for input.

    The shell is told apart by closing the window afterwards: the server's child that goes is the window's shell.
    Times are seconds after the client was started; a shell that waited already (a spare) has prompt 0.
    """
    srv = servers.pid(name)
    base = {w["id"] for w in windows()}
    time.sleep(1.2)  # the server makes its next spare meanwhile
    before = children(srv)
    ready_before = {p for p in before if waiting(p)}
    seen, ready = set(before), {}
    offset = servers.log_size(name)
    t0 = time.time()
    servers.client(name, cwd=cwd)
    tw, new = None, set()
    while True:
        now = time.time()
        if tw is None:
            new = new_windows(base)
            if new:
                tw = now
        for p in children(srv):
            seen.add(p)
            if p not in ready and waiting(p):
                ready[p] = now
        if tw is not None and now - t0 > timeout:
            break
        if now - t0 > 3:
            break
    t_end = time.time()
    lines = servers.log_since(name, offset) if servers.debug else []
    alive = children(srv)
    for i in new:
        cctl("close", str(i))
    for _ in range(300):
        if not new_windows(base):
            break
        time.sleep(0.01)
    time.sleep(0.3)
    gone = alive - children(srv)
    shell = next(iter(gone), None)
    if tw is None or shell is None or len(gone) != 1:
        return None
    result = {
        "name": name,
        "spare": shell in before,
        "window": tw - t0,
        "prompt": 0.0 if shell in ready_before else ready.get(shell, math.nan) - t0,
    }
    if servers.debug:
        result["frame"] = first_frame(lines, t0) - t0
    return result


TIME = re.compile(r"^\[(\d+):(\d+):(\d+)\.(\d+)\]")


def stamp(line, midnight):
    m = TIME.match(line)
    if not m:
        return None
    h, mi, s, frac = m.groups()
    return midnight + int(h) * 3600 + int(mi) * 60 + int(s) + int(frac) / 10 ** len(frac)


def midnight_of(t):
    """The log's clock is UTC."""
    return t - t % 86400


def first_frame(lines, t0):
    """When the first buffer was committed to the toplevel's surface (wall clock, from WAYLAND_DEBUG)."""
    midnight = midnight_of(t0)
    xdg, top, attached = {}, set(), set()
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
                return stamp(line, midnight)
    return math.nan


def percentile(values, q):
    values = sorted(values)
    if not values:
        return math.nan
    k = (len(values) - 1) * q
    lo, hi = math.floor(k), math.ceil(k)
    return values[lo] + (values[hi] - values[lo]) * (k - lo)


def summary(values):
    values = [v for v in values if not math.isnan(v)]
    return {
        "n": len(values),
        "min": min(values, default=math.nan),
        "median": statistics.median(values) if values else math.nan,
        "p95": percentile(values, 0.95),
        "p99": percentile(values, 0.99),
        "max": max(values, default=math.nan),
    }


def paired_median_ci(a, b, resamples=5000, seed=1):
    """Median of the per-round differences a - b and its 95% bootstrap interval (a and b are paired lists)."""
    diffs = [x - y for x, y in zip(a, b) if not (math.isnan(x) or math.isnan(y))]
    if not diffs:
        return math.nan, math.nan, math.nan
    rng = random.Random(seed)
    meds = sorted(statistics.median(rng.choices(diffs, k=len(diffs))) for _ in range(resamples))
    return statistics.median(diffs), meds[int(0.025 * resamples)], meds[int(0.975 * resamples) - 1]


def ms(x):
    return f"{x * 1000:7.1f}"
