import json, re, subprocess, sys, time, threading
from http.client import HTTPConnection
from pathlib import Path
from tempfile import mkdtemp
shots = Path(sys.argv[1]); shots.mkdir(parents=True, exist_ok=True)
h = str(shots.parent / "helper"); ax = str(shots.parent / "ax")
subprocess.check_call(["/usr/bin/swiftc", "tests/macos_desktop.swift", "-o", h])
subprocess.check_call(["/usr/bin/swiftc", "tests/ax.swift", "-o", ax])
def sh(*a):
    try: return subprocess.run(a, capture_output=True, text=True, timeout=25).stdout.strip()
    except subprocess.TimeoutExpired: return "TIMEOUT"
def state(): return "front " + sh(h, "front") + " " + str([r for r in json.loads(sh(h, "windows")) if r[2] == "Choose a Folder"])
app = str(Path("target/debug/needhound").resolve())
home = Path(mkdtemp()).resolve()
def trial(name, opened, delay, act):
    env = {"HOME": str(home), "PATH": "/usr/bin:/bin"}
    out = sh("/usr/bin/env", "-i", *[f"{k}={v}" for k, v in env.items()], app, *([] if opened else ["start", "--no-open"]))
    port = int(re.search(r"127\.0\.0\.1:(\d+)/", out).group(1))
    if opened: time.sleep(10)
    def call(method, path, body=None, headers={}):
        c = HTTPConnection("127.0.0.1", port, timeout=60); c.request(method, path, body, headers)
        r = c.getresponse(); return r.status, r.read().decode()
    token = re.search(r'name="needhound-session" content="([^"]+)"', call("GET", "/")[1]).group(1)
    H = {"Origin": f"http://127.0.0.1:{port}", "Content-Type": "application/json", "X-NeedHound-Session": token}
    got = []
    t = threading.Thread(target=lambda: got.append(call("PUT", "/api/folder", "{}", H))); t.start()
    begin = time.monotonic()
    while "Choose a Folder" not in state(): time.sleep(.1)
    seen = time.monotonic() - begin
    pid = sh("/usr/bin/pgrep", "-x", "osascript")
    while "front " + pid not in state() and time.monotonic() - begin < 15: time.sleep(.1)
    print(name, "window", round(seen, 1), "front", round(time.monotonic() - begin, 1), state(), flush=True)
    time.sleep(delay)
    for i in range(5):
        act(pid); t.join(2)
        if got: break
    print("  acts", i + 1, "got", got, flush=True)
    if not got:
        print(sh(ax, pid)[:1500]); print(sh("/usr/bin/sample", pid, "1")[:3000])
        subprocess.run(["/usr/sbin/screencapture", "-x", str(shots / (name + ".png"))]); sh("/usr/bin/pkill", "-x", "osascript"); t.join()
esc = lambda pid: sh(h, "escape")
trial("headless-now", False, 0, esc)
trial("headless-5s", False, 5, esc)
trial("safari-now", True, 0, esc)
trial("safari-1s", False, 1, esc)
trial("safari-3s", False, 3, esc)
trial("safari-6s", False, 6, esc)
trial("ax", False, 3, lambda pid: print(sh(ax, pid)[:600]))
sh(app, "stop")
