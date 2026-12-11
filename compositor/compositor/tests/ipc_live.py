"""Drives a nested compositor over its ipc socket and checks the answers.

Start a fresh one first (it is locked by the end, so use a new one per run):

    target/debug/compositor --winit

then run this with `python3 -I compositor/compositor/tests/ipc_live.py`. It only selects
workspaces A, S and D, which have no application attached. It must not be run
against the real session: it locks the screen.
"""
import glob, json, os, socket, sys, tempfile, time

runtime = os.environ["XDG_RUNTIME_DIR"]
paths = glob.glob(runtime + "/compositor-wayland-*.sock")
assert len(paths) == 1, "start exactly one nested compositor: %s" % paths
PATH = paths[0]

class C:
    def __init__(self):
        self.s = socket.socket(socket.AF_UNIX)
        self.s.connect(PATH)
        self.s.settimeout(3)
        self.buf = b""
        self.n = 0
    def send_raw(self, b):
        self.s.sendall(b)
    def line(self, timeout=3):
        self.s.settimeout(timeout)
        while b"\n" not in self.buf:
            d = self.s.recv(65536)
            if not d:
                return None
            self.buf += d
        l, self.buf = self.buf.split(b"\n", 1)
        return json.loads(l)
    def call(self, cmd, **kw):
        self.n += 1
        self.send_raw((json.dumps({"id": self.n, "cmd": cmd, **kw}) + "\n").encode())
        r = self.line()
        assert r["id"] == self.n, r
        return r

def check(name, cond, extra=""):
    print(("PASS " if cond else "FAIL ") + name, extra if not cond else "")
    if not cond:
        global failed
        failed = True
failed = False

c = C()
r = c.call("hello", v=1); check("hello", r["ok"]["v"] == 1 and r["ok"]["name"] == "compositor", r)
r = c.call("hello", v=99); check("hello wrong version", r["err"]["code"] == "unsupported-version", r)
r = c.call("monitors"); print("monitors", r); check("monitors", len(r["ok"]) >= 1 and r["ok"][0]["workspace"], r)
r = c.call("workspaces"); print("workspaces", [(w["name"], w["monitor"], w["mode"]) for w in r["ok"]])
check("workspaces are the configured ones", [w["name"] for w in r["ok"]][:3] == ["A", "S", "D"], r)
r = c.call("focused"); check("focused is null without windows", r["ok"] is None, r)
r = c.call("locked"); check("not locked", r["ok"] is False, r)

# events
sub = C()
r = sub.call("subscribe", events=["workspace", "layout", "focus", "lock"]); check("subscribe", r["ok"] is None, r)
r = c.call("run", action={"show": "S"}); check("run show S", r["ok"] is None, r)
ev = sub.line(); print("event", ev)
check("workspace event", ev and ev["event"] == "workspace" and ev["to"] == "S", ev)
ev2 = sub.line()
check("focus event after the workspace", ev2 and ev2["event"] == "focus" and ev2["workspace"] == "S", ev2)
r = c.call("run", action="toggle-monocle"); check("run toggle-monocle", r["ok"] is None, r)
ev = sub.line(); print("event", ev)
check("layout event", ev and ev["event"] == "layout" and ev["workspace"] == "S" and ev["mode"] == "monocle", ev)
r = c.call("run", action={"show": "Q"}); check("unknown workspace", r["err"]["code"] == "not-found", r)
MARK = os.path.join(tempfile.gettempdir(), "ipc-live-test-%d" % os.getpid())
r = c.call("run", action={"spawn": "touch " + MARK}); check("spawn is refused", r["err"]["code"] == "bad-arguments", r)
r = c.call("unlock"); check("unlock does not exist", r["err"]["code"] == "unknown-command", r)
r = c.call("monitor-rotate", name="nope", rotation=1); check("unknown monitor", r["err"]["code"] == "not-found", r)
r = c.call("monitor-rotate", name="x", rotation=9); check("bad rotation", r["err"]["code"] == "bad-arguments", r)
check("nothing was spawned", not os.path.exists(MARK))
c.call("run", action="toggle-monocle")
sub.line()

# not subscribed kinds are not sent
other = C(); other.call("subscribe", events=["lock"])
c.call("run", action="toggle-monocle")
other.s.settimeout(0.5)
try:
    got = other.s.recv(100)
except socket.timeout:
    got = None
check("only subscribed kinds arrive", got is None, got)
c.call("run", action="toggle-monocle")

# bad input
b = C()
b.send_raw(b"not json\n"); r = b.line(); check("bad json answered", r["err"]["code"] == "bad-json" and r["id"] == 0, r)
b.send_raw(b'{"id":5,"cmd":"nope"}\n'); r = b.line(); check("unknown command answered with id", r["id"] == 5 and r["err"]["code"] == "unknown-command", r)
b.send_raw(b'{"id":6,"cmd":"locked"}\n{"id":7,"cmd":"locked"}\n'); r1 = b.line(); r2 = b.line(); check("two requests in one write", (r1["id"], r2["id"]) == (6, 7), (r1, r2))
b.send_raw(b'{"id":8,"cmd":"lo'); time.sleep(0.2); b.send_raw(b'cked"}\n'); r = b.line(); check("request split across writes", r["id"] == 8 and r["ok"] is False, r)

# too long line: error, then closed
t = C()
t.send_raw(b"x" * (70 * 1024))
r = t.line(); check("too long answered", r and r["err"]["code"] == "too-long", r)
time.sleep(0.2)
try:
    t.send_raw(b"x" * 10); more = t.s.recv(10)
except OSError:
    more = b""
check("too long connection closed", more == b"", more)

# half a line is dropped after the timeout
h = C(); h.send_raw(b'{"id":1,"cmd":"lock')
t0 = time.time()
h.s.settimeout(20)
try:
    d = h.s.recv(10)
except socket.timeout:
    d = None
check("half a line times out", d == b"" and 8 < time.time() - t0 < 16, (d, time.time() - t0))

# a client that never reads is dropped, not buffered forever
slow = C(); slow.call("subscribe", events=["layout"])
slow.s.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4096)
for i in range(12000):
    c.call("run", action="toggle-monocle")
# the slow client was dropped: draining it reaches EOF
slow.s.settimeout(5)
eof = False
total = 0
try:
    while True:
        d = slow.s.recv(1 << 20)
        if not d:
            eof = True
            break
        total += len(d)
except (socket.timeout, ConnectionResetError) as e:
    eof = isinstance(e, ConnectionResetError)
check("a client that does not read is dropped", eof, total)
r = c.call("locked"); check("compositor still answers", r["ok"] is False, r)

# connection limit
many = []
for i in range(40):
    try:
        k = C(); many.append(k)
    except OSError:
        pass
alive = 0
for k in many:
    try:
        k.send_raw(b'{"id":1,"cmd":"locked"}\n'); k.s.settimeout(1)
        if k.line(1): alive += 1
    except Exception:
        pass
print("alive of 40:", alive)
check("exactly 32 clients at once (3 of mine remain: sub was dropped for not reading)", alive == 29, alive)
for k in many: k.s.close()

# lock: commands that act on the session are refused while locked
r = c.call("lock"); check("lock", r["ok"] is None, r)
time.sleep(0.5)
ev = other.line(); print("event", ev)
check("lock event", ev and ev["event"] == "lock" and ev["locked"] is True, ev)
r = c.call("locked"); check("locked reports true", r["ok"] is True, r)
r = c.call("run", action={"show": "A"}); check("run refused while locked", r["err"]["code"] == "failed", r)
r = c.call("workspaces"); check("queries still work while locked", "ok" in r, r)
print("FAILED" if failed else "ALL PASSED")
sys.exit(1 if failed else 0)
