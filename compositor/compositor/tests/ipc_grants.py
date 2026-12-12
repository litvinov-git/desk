"""Drives a nested compositor's grant tier. Start it first, with the debug-only
switch that approves runtime grants without a password prompt:

    COMPOSITOR_DEV_GRANTS=1 target/debug/compositor --winit

then run `python3 -I compositor/compositor/tests/ipc_grants.py` (needs target/debug/cctl
built and `wev`). Unlike ipc_live.py it does not lock the session, and can be repeated.
"""
import glob, json, re, os, socket, subprocess, sys, tempfile, time

runtime = os.environ["XDG_RUNTIME_DIR"]
paths = glob.glob(runtime + "/compositor-wayland-*.sock")
assert len(paths) == 1, "start exactly one nested compositor: %s" % paths
PATH = paths[0]
CCTL = os.path.abspath("target/debug/cctl")
failed = False

def check(name, cond, extra=""):
    global failed
    print(("PASS " if cond else "FAIL ") + name, extra if not cond else "")
    failed = failed or not cond

class C:
    def __init__(self):
        self.s = socket.socket(socket.AF_UNIX)
        self.s.connect(PATH)
        self.s.settimeout(5)
        self.buf = b""
        self.n = 0
    def call(self, cmd, **kw):
        self.n += 1
        self.s.sendall((json.dumps({"id": self.n, "cmd": cmd, **kw}) + "\n").encode())
        while b"\n" not in self.buf:
            self.buf += self.s.recv(65536)
        l, self.buf = self.buf.split(b"\n", 1)
        r = json.loads(l)
        assert r["id"] == self.n, r
        return r

def code(r):
    return r.get("err", {}).get("code")

def cctl(*args, env=None):
    e = dict(os.environ, COMPOSITOR_SOCKET=PATH)
    return subprocess.run([CCTL, *args], capture_output=True, text=True, env=e, timeout=20)

c = C()
check("grants is open and empty", c.call("grants")["ok"] == [])
for cmd, kw in [("windows", {}), ("can", {"scope": "inspect"}), ("spawn", {"argv": ["true"]}), ("key", {"keys": [30]}),
                ("focus-window", {"window": 1})]:
    check("denied without a grant: " + cmd, code(c.call(cmd, **kw)) == "denied")

# A grant for this process.
r = c.call("grant", scopes=["inspect", "spawn"], pid=os.getpid()); check("grant self", "ok" in r, r)
gid = r["ok"]
check("windows with inspect", c.call("windows")["ok"] == [])
check("can spawn", "ok" in c.call("can", scope="spawn"))
check("scope missing: input", code(c.call("key", keys=[30])) == "denied")
check("scope missing: windows", code(c.call("close-window", window=1)) == "denied")
check("bad keys refused before scope", code(c.call("grant", scopes=[], pid=os.getpid())) == "bad-arguments")
check("grants lists it", [g["id"] for g in c.call("grants")["ok"]] == [gid])

# Not for strangers' processes.
r = c.call("grant", scopes=["inspect"], pid=1); check("grant for init refused", code(r) == "denied", r)

# Delegation: a child gets a subset, not more.
child = subprocess.Popen(["sleep", "30"])
r = c.call("delegate", pid=child.pid, scopes=["inspect", "input"]); check("delegate more than held refused", code(r) == "denied", r)
r = c.call("delegate", pid=child.pid, scopes=["inspect"]); check("delegate subset", "ok" in r, r)
r = c.call("delegate", pid=1, scopes=["inspect"]); check("delegate to a non descendant refused", code(r) == "denied", r)
check("delegated grant has a parent", any(g["parent"] == gid for g in c.call("grants")["ok"]))
# Revoking the parent takes the child with it.
check("revoke the root", c.call("revoke", grant=gid)["ok"] == 2)
check("nothing left", c.call("grants")["ok"] == [])
check("denied again", code(c.call("windows")) == "denied")
child.kill(); child.wait()

# Time and process death end grants.
r = c.call("grant", scopes=["inspect"], pid=os.getpid(), ttl=2); check("grant for 2 s", "ok" in r)
check("works now", "ok" in c.call("windows"))
time.sleep(3.2)
check("ends with its time", code(c.call("windows")) == "denied")

# Descendants: a shell under a granted process.
r = c.call("grant", scopes=["inspect"], pid=os.getpid(), descendants=False); check("grant alone", "ok" in r)
out = cctl("windows"); check("child of a grant alone is not covered", out.returncode != 0, out)
c.call("grant", scopes=["inspect"], pid=os.getpid(), descendants=True)
out = cctl("windows"); check("child of a grant with descendants is covered", out.returncode == 0, out)
c.call("revoke")

# cctl allow: a command under a ring; windows, focus, keys, spawn, close.
tmp = tempfile.mkdtemp()
log = tmp + "/wev.log"
sh = lambda *a: subprocess.run([CCTL, *a], capture_output=True, text=True, timeout=30,
                               env=dict(os.environ, COMPOSITOR_SOCKET=PATH))
script = f'''
set -e
{CCTL} spawn sh -c 'wev > {log} 2>&1'
for i in 1 2 3 4 5 6 7 8 9 10; do
  {CCTL} --json windows | grep -q wev && break
  sleep 0.5
done
{CCTL} windows
{CCTL} key a
{CCTL} type Hi
sleep 1
{CCTL} windows
'''
r = subprocess.run([CCTL, "allow", "control:", "sh", "-c", script], capture_output=True, text=True,
                   env=dict(os.environ, COMPOSITOR_SOCKET=PATH), timeout=60)
print(r.stdout, r.stderr)
check("allow control ran the script", r.returncode == 0, r)
check("the window is listed", "wev" in r.stdout)
# Close it through the grant, then check nothing is left of the grant.
r = subprocess.run([CCTL, "allow", "interact", "30m:", "sh", "-c",
                    f'id=$({CCTL} --json windows | python3 -c "import json,sys; print([w for w in json.load(sys.stdin) if w[\'app_id\']==\'wev\'][0][\'id\'])"); {CCTL} close $id'],
                   capture_output=True, text=True, env=dict(os.environ, COMPOSITOR_SOCKET=PATH), timeout=30)
check("close the window", r.returncode == 0, r)
time.sleep(1.5)  # wev writes its log when it exits
text = open(log).read() if os.path.exists(log) else ""
check("keys reached the focused window", "key: " in text and (re.search(r"sym: a\s", text) and re.search(r"sym: H\s", text)), text[-300:])

time.sleep(1)
check("no windows left", c.call("grants")["ok"] == [])
sys.exit(1 if failed else 0)
