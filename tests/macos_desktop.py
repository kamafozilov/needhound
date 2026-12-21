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
    try:
        result = subprocess.run(args, capture_output=True, text=True, timeout=20, **options)
        print("$", " ".join(map(str, args))[-200:], "->", result.returncode, result.stdout.strip()[:6000], result.stderr.strip()[:1500], flush=True)
        return result
    except subprocess.TimeoutExpired:
        print("$", " ".join(map(str, args))[-200:], "TIMED OUT", flush=True)


def script(text):
    return run("/usr/bin/osascript", "-e", text)




def main(home, shots):
    env = {"HOME": str(home), "PATH": "/usr/bin:/bin"}
    probe = os.environ["PROBE"]
    windows = lambda: run(probe, "windows")
    run(probe, "access")
    windows()
    started = run(BINARY, cwd=home, env=env)
    url = re.search(r"http://127\.0\.0\.1:(\d+)/", started.stdout)
    port = int(url.group(1))
    for i in range(2):
        time.sleep(3)
        run("/usr/sbin/lsof", "-nP", f"-iTCP@127.0.0.1:{port}")
    run("/bin/ps", "-axo", "pid,ppid,command")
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
        for i in range(3):
            time.sleep(3)
            windows()
        pid = run("/usr/bin/pgrep", "-x", "osascript").stdout.split()[-1]
        run(probe, "tree", pid)
        run("/usr/sbin/screencapture", "-x", str(shots / "dialog.png"))
        print("second", call("PUT", "/api/folder", "{}", headers))
        for act in [lambda: run(probe, "escape"), lambda: script('tell application "System Events" to key code 53')]:
            act()
            time.sleep(3)
            print("done", answer.done(), answer.result() if answer.done() else "")
            windows()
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
