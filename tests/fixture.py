"""Start NeedHound for a browser check, or by hand: python3 tests/fixture.py [FOLDER].

The fixture runs the real routes and pages. Only what lies outside NeedHound is fake: GitHub, Ask HN,
the folder window and the clock. Change it while it runs by writing files in its folder:

  mode      complete (default), offline, updated and the other modes in src/web/tests/sources.rs
  hold      while this file exists, GitHub, Ask HN and the folder window do not answer. It can name a part of an
            address, such as search/issues, to hold only those requests
  commit    "changed" gives example/tide a new commit
  offset    seconds to add to the clock. Approvals and text in memory get older too
  github    private, limited, offline or odd: GitHub gives no file list. broken: a download fails.
            bare: the repository has none of the four files
  folder    the path that the next folder window returns. Without this file the window is canceled
  broken    the folder window cannot open while this file exists
  bin       a folder for the programs claude and codex. fake_agents.py makes them. Without it, none is found

It writes one line to requests for each outside request and to dialogs for each folder window. The file pid
names its process, so that a check can kill it.
"""

import json
import os
import re
import shutil
import subprocess
import sys
from contextlib import contextmanager
from functools import cache
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BINARY = Path(os.environ.get("NEEDHOUND_TEST_BIN", ROOT / "target/debug/needhound")).resolve()
SIZES = [(1920, 1080), (1440, 900), (1024, 768), (720, 900)]


@cache
def fixture_binary():
    built = subprocess.check_output(
        ["cargo", "+stable", "test", "--locked", "--bin", "needhound", "--no-run", "--message-format=json"],
        cwd=ROOT, text=True,
    )
    [path] = [a["executable"] for a in map(json.loads, built.splitlines()) if a.get("executable")]
    return path


RUNNING = {}


def launch(home, port=0):
    server = RUNNING[home] = subprocess.Popen(
        [fixture_binary(), "--ignored", "--exact", "web::tests::fixture::serve", "--nocapture"],
        env={"HOME": str(home), "NEEDHOUND_FIXTURE": str(home), "NEEDHOUND_FIXTURE_PORT": str(port),
             "PATH": str(home / "bin")},
        cwd=home, stdout=subprocess.PIPE, text=True,
    )
    (home / "pid").write_text(str(server.pid))
    for line in server.stdout:
        if match := re.search(r"http://127\.0\.0\.1:\d+", line):
            return match.group()
    raise RuntimeError("The fixture did not start")


def crash(home, url):
    """Kill the server in the middle of its work and start it again at the same address."""
    RUNNING[home].kill()
    RUNNING[home].wait(timeout=5)
    assert launch(home, url.rpartition(":")[2]) == url


@contextmanager
def fixture(home, port=0):
    try:
        yield launch(home, port)
    finally:
        # A check can kill the server and start another one in the same folder.
        if server := RUNNING.pop(home, None):
            server.terminate()
            server.wait(timeout=5)


@contextmanager
def app(home, path=None):
    def cli(*args):
        return subprocess.check_output([BINARY, *args], cwd=home, timeout=30, text=True,
                                       env={"HOME": str(home), "PATH": str(path or home)})

    try:
        yield re.search(r"http://127\.0\.0\.1:\d+", cli("start", "--no-open")).group()
    finally:
        cli("stop")


def chromium(playwright):
    path = os.environ.get("NEEDHOUND_TEST_CHROMIUM") or shutil.which("chromium")
    return playwright.chromium.launch(executable_path=path)


@contextmanager
def tab(browser, url, size=(1440, 900), **options):
    """A page that may load only from NeedHound. A script error or another request fails the check."""
    width, height = size
    page = browser.new_page(viewport={"width": width, "height": height}, **options)
    errors = []

    def local(route):
        if route.request.url.startswith(url + "/"):
            return route.continue_()
        errors.append(f"Request to {route.request.url}")
        route.abort()

    page.route("**/*", local)
    page.on("pageerror", lambda error: errors.append(str(error)))
    # Firefox also reports a font that did not load because the page changed or NeedHound had stopped.
    quiet = re.compile("^Failed to load resource|downloadable font: download failed .* status=21523988(50|61) ")
    page.on("console", lambda message: errors.append(message.text)
            if message.type == "error" and not quiet.search(message.text) else None)
    try:
        yield page
        assert not errors, errors
    finally:
        page.close()


def fits(page):
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth"), f"{page.url} scrolls sideways"


if __name__ == "__main__":
    home = Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "target/fixture").resolve()
    home.mkdir(parents=True, exist_ok=True)
    with fixture(home, 4767) as address:
        print(f"{address}\nFolder: {home}\nPress Ctrl+C to stop.")
        try:
            while True:
                input()
        except (EOFError, KeyboardInterrupt):
            pass
