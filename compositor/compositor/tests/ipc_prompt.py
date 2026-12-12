"""Drives the grant prompt of a nested compositor with a stand-in for `desk-prompt`, so that no password is involved:
what grants, what refuses and what takes the prompt down. Start the compositor first, naming a file in a directory of
your own that this script will write:

    COMPOSITOR_DEV_PROMPT=$dir/prompt target/debug/compositor --winit

then run `COMPOSITOR_DEV_PROMPT=$dir/prompt python3 -I compositor/compositor/tests/ipc_prompt.py`. It locks the
session at the end, so use a new compositor each time.
"""
import glob, json, os, socket, subprocess, sys, time

runtime = os.environ["XDG_RUNTIME_DIR"]
paths = glob.glob(runtime + "/compositor-wayland-*.sock")
assert len(paths) == 1, "start exactly one nested compositor: %s" % paths
STUB = os.environ["COMPOSITOR_DEV_PROMPT"]
HERE = os.path.dirname(STUB)
failed = False

with open(STUB, "w") as f:
    f.write("""#!/bin/sh
d=$(/usr/bin/dirname "$0")
echo $$ > "$d/pid"
printf '%s' "$1" > "$d/request"
/usr/bin/env > "$d/environment"
case $(/usr/bin/cat "$d/mode") in
  grant) echo granted ;;
  wrong) echo yes ;;
  crash) exit 1 ;;
  hang) exec /usr/bin/sleep 60 ;;
esac
""")
os.chmod(STUB, 0o700)

def check(name, cond, extra=""):
    global failed
    print(("PASS " if cond else "FAIL ") + name, extra if not cond else "")
    failed = failed or not cond

def mode(word):
    with open(HERE + "/mode", "w") as f:
        f.write(word)

def helper_runs():
    pid = int(open(HERE + "/pid").read())
    return os.path.exists("/proc/%d" % pid)

class C:
    def __init__(self):
        self.s = socket.socket(socket.AF_UNIX)
        self.s.connect(paths[0])
        self.s.settimeout(5)
        self.buf = b""
        self.n = 0
    def send(self, cmd, **kw):
        self.n += 1
        self.s.sendall((json.dumps({"id": self.n, "cmd": cmd, **kw}) + "\n").encode())
    def reply(self):
        while b"\n" not in self.buf:
            self.buf += self.s.recv(65536)
        line, self.buf = self.buf.split(b"\n", 1)
        return json.loads(line)
    def call(self, cmd, **kw):
        self.send(cmd, **kw)
        return self.reply()
    def waits(self):
        self.s.settimeout(0.5)
        try:
            self.reply()
            return False
        except socket.timeout:
            return True
        finally:
            self.s.settimeout(5)

def ask(c, **kw):
    c.send("grant", **{"scopes": ["inspect"], "pid": os.getpid(), **kw})

def msg(r):
    return r.get("err", {}).get("msg", "")

def cool():
    time.sleep(3.2)

c, other = C(), C()

mode("grant")
ask(c, command=["/usr/bin/claude", "x"]); r = c.reply()
check("granted", "ok" in r, r)
check("the grant works", "ok" in c.call("windows"))
request = json.load(open(HERE + "/request"))
check("the helper is told who asks", request["asker"]["pid"] == os.getpid() and "python" in request["asker"]["exe"], request)
check("and what is claimed", request["command"] == ["/usr/bin/claude", "x"], request)
environment = open(HERE + "/environment").read()
check("the helper gets a private connection", "WAYLAND_SOCKET=" in environment)
check("and not the session's sockets", "WAYLAND_DISPLAY=" not in environment and "COMPOSITOR_SOCKET=" not in environment)
c.call("revoke")

for word in ["wrong", "crash"]:
    mode(word)
    ask(c); r = c.reply()
    check("no grant when the helper says " + word, r.get("err", {}).get("code") == "denied", r)
    check("nothing granted", c.call("grants")["ok"] == [])
    ask(c); r = c.reply()
    check("a refusal is followed by a pause", "just refused" in msg(r), r)
    cool()

mode("hang")
ask(c)
check("the reply waits for the answer", c.waits())
check("others are served meanwhile", "ok" in other.call("locked"))
ask(other); r = other.reply()
check("one prompt at a time", "another prompt" in msg(r), r)
c.s.close(); time.sleep(0.5)
check("the helper ends with its requester", not helper_runs())
check("and nothing was granted", other.call("grants")["ok"] == [])
cool()

c = C()
child = subprocess.Popen(["sleep", "60"])
ask(c, pid=child.pid)
check("waiting for a child's grant", c.waits())
child.kill(); child.wait()
r = c.reply()
check("the prompt ends with the process", "has exited" in msg(r), r)
check("and its helper", not helper_runs())
cool()

# Keys from tools are refused while the prompt is up.
mode("grant")
ask(c, scopes=["input"]); check("granted input", "ok" in c.reply())
mode("hang")
ask(other)
check("a second prompt is up", other.waits())
r = c.call("key", keys=[30])
check("keys refused during the prompt", "password prompt" in msg(r), r)
c.call("lock")
r = other.reply()
check("locking takes the prompt down", "locked" in msg(r), r)
check("and its helper", not helper_runs())
sys.exit(1 if failed else 0)
