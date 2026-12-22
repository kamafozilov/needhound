"""Hand over to the real browser and use the real folder dialog. Only for a disposable CI desktop."""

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


def output(*args, **options):
    return subprocess.check_output(args, text=True, timeout=60, **options)


def until(check, message, seconds=60):
    deadline = time.monotonic() + seconds
    while not (value := check()):
        assert time.monotonic() < deadline, message
        time.sleep(0.2)
    return value


def verify(home, helper, shots):
    env = {"HOME": home, "PATH": "/usr/bin:/bin"}

    def desktop(*args):
        return output(helper, *args)

    def windows(title):
        return [(owner, pid) for owner, pid, name in json.loads(desktop("windows")) if name == title]

    def has(pid, name):
        return subprocess.run([helper, "has", str(pid), name]).returncode == 0

    def shot(name):
        output("/usr/sbin/screencapture", "-x", shots / f"{name}.png")

    first = "Welcome, NeedHound"
    assert not windows(first), "A browser already shows NeedHound"
    printed = output(BINARY, cwd=home, env=env)
    port = int(re.search(r"http://127\.0\.0\.1:(\d+)/", printed).group(1))
    try:
        [(browser, page)] = until(lambda: windows(first), "No browser window shows NeedHound")
        until(lambda: has(page, "Settings"), "The browser did not load the controls")
        shot("browser")
        print(f"Browser: open handed the address to {browser}, which loaded the app", flush=True)

        def call(method, path, body=None, headers={}):
            connection = HTTPConnection("127.0.0.1", port, timeout=90)
            connection.request(method, path, body, headers)
            response = connection.getresponse()
            return response.status, response.read().decode()

        token = re.search(r'name="needhound-session" content="([^"]+)"', call("GET", "/")[1]).group(1)
        headers = {"Origin": f"http://127.0.0.1:{port}", "Content-Type": "application/json",
                   "X-NeedHound-Session": token}
        project = home / "Demo project"
        project.mkdir()
        (project / "README.md").write_text("Testing")

        def dialog(answer):
            assert not windows("Choose a Folder")
            with ThreadPoolExecutor() as pool:
                reply = pool.submit(call, "PUT", "/api/folder", "{}", headers)
                try:
                    [(owner, pid)] = until(lambda: windows("Choose a Folder"), "No folder dialog appeared")
                    assert owner == "osascript"
                    until(lambda: desktop("front").strip() == str(pid), "The dialog has no keyboard focus")
                    until(lambda: has(pid, "CancelButton"), "Assistive tools cannot read the dialog")
                    assert call("PUT", "/api/folder", "{}", headers)[0] == 423
                    answer(str(pid))
                    result = until(lambda: reply.done() and reply.result(), "The dialog did not finish", 15)
                except BaseException:
                    shot("failure")
                    subprocess.run(["/usr/bin/pkill", "-x", "osascript"])
                    raise
            until(lambda: not windows("Choose a Folder"), "The dialog stayed open")
            return result

        def choose(pid):
            shot("dialog")
            desktop("go-to")
            time.sleep(2)
            desktop("type", str(project))
            time.sleep(2)
            desktop("return")
            time.sleep(2)
            shot("chosen")
            desktop("press", pid, "OKButton")

        def cancel(press):
            def answer(pid):
                # A panel that just opened can miss a press or a key. A person would press again.
                for presses in range(1, 5):
                    press(pid)
                    time.sleep(2)
                    if not windows("Choose a Folder"):
                        print(f"Folder dialog: closed after press {presses}", flush=True)
                        break
            return answer

        for press in [lambda pid: desktop("press", pid, "CancelButton"), lambda _: desktop("escape")]:
            assert dialog(cancel(press)) == (200, "null")
        status, body = dialog(choose)
        review = json.loads(body)
        assert (status, review["root"]) == (200, str(project)), body
        absent = "Not in this folder"
        assert {source["name"]: source["unavailable"] for source in review["sources"]} == {
            "README.md": False, "Cargo.toml": absent, "package.json": absent, "pyproject.toml": absent}, body
        print("Folder dialog: focus, accessibility, one at a time, Cancel, Escape and a chosen project passed")
    finally:
        output(BINARY, "stop", cwd=home, env=env)


if __name__ == "__main__":
    assert sys.platform == "darwin" and os.environ.get("CI"), "Run this only on a disposable macOS CI desktop"
    shots = Path(sys.argv[1])
    shots.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory() as directory:
        helper = Path(directory) / "desktop"
        output("/usr/bin/swiftc", Path(__file__).with_suffix(".swift"), "-o", helper)
        home = Path(directory).resolve() / "home"
        home.mkdir()
        verify(home, helper, shots)
