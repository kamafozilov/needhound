"""Use the real macOS browser opener and folder dialog. Only for a disposable CI desktop."""

import json
import os
import re
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from http.client import HTTPConnection
from pathlib import Path
from tempfile import TemporaryDirectory

BINARY = Path(os.environ.get("NEEDHOUND_TEST_BIN", "target/debug/needhound")).resolve()


def run(*args, **options):
    result = subprocess.run(args, capture_output=True, text=True, timeout=60, **options)
    print("$", " ".join(map(str, args))[:300], "->", result.returncode, result.stdout.strip()[:3000], result.stderr.strip()[:1500], flush=True)
    return result


def script(text):
    return run("/usr/bin/osascript", "-e", text)


WINDOWS = """
import CoreGraphics
for w in CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]] {
    print(w["kCGWindowOwnerName"] ?? "", w["kCGWindowOwnerPID"] ?? "", w["kCGWindowLayer"] ?? "", w["kCGWindowName"] ?? "", w["kCGWindowBounds"] ?? "")
}
"""


def main(home, shots):
    env = {"HOME": str(home), "PATH": "/usr/bin:/bin"}
    (home / "w.swift").write_text(WINDOWS)
    run("/usr/bin/swiftc", str(home / "w.swift"), "-o", str(home / "w"))
    windows = lambda: run(str(home / "w"))
    windows()
    started = run(BINARY, cwd=home, env=env)
    url = re.search(r"http://127\.0\.0\.1:(\d+)/", started.stdout)
    port = int(url.group(1))
    for i in range(6):
        time.sleep(3)
        run("/usr/sbin/lsof", "-nP", f"-iTCP@127.0.0.1:{port}")
    script('tell application "Safari" to get {URL, name} of front document')
    windows()
    run("/usr/sbin/screencapture", "-x", str(shots / "browser.png"))

    def call(method, path, body=None, headers={}):
        c = HTTPConnection("127.0.0.1", port, timeout=120)
        c.request(method, path, body, headers)
        r = c.getresponse()
        return r.status, r.read().decode()

    token = re.search(r'name="needhound-session" content="([^"]+)"', call("GET", "/")[1]).group(1)
    headers = {"Origin": f"http://127.0.0.1:{port}", "Content-Type": "application/json",
               "X-NeedHound-Session": token}
    with ThreadPoolExecutor() as pool:
        answer = pool.submit(call, "PUT", "/api/folder", "{}", headers)
        for i in range(4):
            time.sleep(3)
            windows()
            script('tell application "System Events" to get {name, unix id, visible, count of windows} of every process whose background only is false')
        script('tell application "System Events" to tell (first process whose name is "osascript") to get {name, role, subrole, description, name of every button} of every window')
        run("/usr/sbin/screencapture", "-x", str(shots / "dialog.png"))
        print("second", call("PUT", "/api/folder", "{}", headers))
        script('tell application "System Events" to key code 53')
        time.sleep(3)
        print("done", answer.done(), answer.result() if answer.done() else "")
        run("/usr/bin/pkill", "-x", "osascript")
        time.sleep(1)
        print("done", answer.done(), answer.result() if answer.done() else "")
        windows()
        run("/usr/sbin/screencapture", "-x", str(shots / "after.png"))
    run(BINARY, "stop", cwd=home, env=env)


if __name__ == "__main__":
    shots = Path(sys.argv[1])
    shots.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory() as d:
        main(Path(d).resolve(), shots)
