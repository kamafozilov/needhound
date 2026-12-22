"""Run the same browser checks against the mock in tests/mock and against the real server.

flows.py, breaks.py and discover.py hold the checks. Run one of them by hand:

  python3 tests/breaks.py                      both servers, in Chromium
  python3 tests/breaks.py app                  only the real server
  python3 tests/breaks.py design webkit        only the mock, in WebKit
  python3 tests/breaks.py --only "held letter"

The real server is the fixture from fixture.py. Its library holds the ideas, topics and projects of tests/mock/data.js.

A check that needs an unfinished part carries waits="Slice N". It must stop at that part. When the part is
built, the check passes, and the run fails until you remove the mark.
"""

import argparse
import json
import os
import re
import shutil
import sqlite3
import sys
import time
import urllib.request
from concurrent.futures import ProcessPoolExecutor
from contextlib import closing, contextmanager
from functools import cached_property
from multiprocessing import get_context
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import expect, sync_playwright

import design
from agent import Agent
from audit import audit, axe
from fake_agents import change, install
from fixture import chromium, crash, fixture, fixture_binary, tab

# The app drops a second press in the same place within 500 ms. A person who means the second press waits longer.
MEANT = 520
WAIT = 10
SCREEN = "#top, #main, #notices, dialog[open]"
# The title of an idea in any list, which opens the idea.
IDEAS = "main [data-keep^='row-']"
CACHE = "3a7bcc4f8c2fa376c6b5291233a1d699"

# Slow, failed and missing answers, the same way for both servers. The browser's own question about opening Claude Code
# stays away, because the page gets no click before a person answers it.
NETWORK = """
{
  globalThis.navigation?.addEventListener('navigate', event => { if (event.destination.url.startsWith('claude-cli:') && event.cancelable) event.preventDefault() })
  const real = fetch.bind(globalThis)
  let server = real
  globalThis.network = { delay: 0, down: false, faults: [] }
  Object.defineProperty(globalThis, 'fetch', { configurable: true, set: next => { server = next }, get: () => async (url, options = {}) => {
    if (!String(url).startsWith('/api')) return real(url, options)
    const { delay } = network
    if (network.down) throw new TypeError('Failed to fetch')
    const fault = network.faults.findIndex(part => url.includes(part) && options.method !== 'GET')
    if (fault < 0) {
      const answer = await server(url, options)
      if (delay) await new Promise(done => setTimeout(done, delay))
      return answer
    }
    network.faults.splice(fault, 1)
    return new Response(JSON.stringify({ error: { code: 'local', message: 'The library file could not be written.' } }), { status: 500 })
  } })
}"""


class Unfinished(Exception):
    """The check reached a part that only the mock has."""


class Stage:
    """One page, with the words a check needs. It hides which server answers."""

    def __init__(self, page, url, home=None):
        self.page, self.url, self.home, self.real = page, url, home, home is not None
        self.unfinished = False
        self.agents = []
        page.set_default_timeout(WAIT * 1000)
        page.on("response", self.answered)

    def answered(self, response):
        self.unfinished |= response.status == 501

    # Moving

    @property
    def engine(self):
        return self.page.context.browser.browser_type.name

    def open(self, address):
        self.page.goto(self.url + address)
        self.page.locator("html:not([data-busy=yes]) #main[data-ready]").wait_for()
        if not self.real:
            # The last file that the mock loads. Firefox reports an error if the page leaves before that.
            self.page.locator(".design-bar").wait_for()

    def go(self, address):
        """Open an address in the same page, so that what the page keeps in memory stays. It ends when the new screen is there."""
        ready = "document.getElementById('main').dataset.ready"
        before = self.page.evaluate(ready)
        self.page.evaluate("to => import('/assets/js/router.js').then(m => m.go(to))", address)
        self.page.wait_for_function(f"before => {ready} !== before", arg=before)

    def state(self, name):
        """Open a drawn state. When its part is built, replace this with the steps that lead there."""
        self.mock(None)
        self.open(f"/?state={name}")

    @contextmanager
    def window(self, address):
        """A second window of the same person."""
        browser = self.page.context.browser
        with tab(browser, self.url, timezone_id="Asia/Samarkand") as page:
            page.add_init_script(NETWORK)
            other = Stage(page, self.url, self.home)
            other.open(address)
            yield other

    def returned(self):
        """The person looks at this window again. The app then asks what changed."""
        self.page.evaluate("dispatchEvent(new Event('focus'))")

    def rest(self, ms=MEANT):
        self.page.wait_for_timeout(ms)

    # Reading

    def text(self, where=SCREEN):
        return self.page.evaluate("at => [...document.querySelectorAll(at)].map(n => n.innerText).join('\\n')", where)

    def see(self, words, seconds=WAIT):
        end = time.monotonic() + seconds
        while words not in (text := self.text()):
            assert time.monotonic() < end, f"Does not show {words!r}. It shows: {text[:600]}"
            self.rest(50)

    def absent(self, words, where=SCREEN):
        assert words not in (text := self.text(where)), f"Shows {words!r}: {text[:300]}"

    def path(self):
        return self.page.evaluate("location.pathname + location.search")

    def focused(self):
        return self.page.evaluate(
            "() => { const n = document.activeElement; return (n.getAttribute('aria-label') ?? n.innerText ?? n.tagName).trim() }")

    def calm(self):
        """A consent button never has the focus by itself."""
        assert not self.page.evaluate("document.activeElement.matches('.btn, .box, .switch')"), self.focused()

    # Pressing

    def control(self, name, at=0):
        """A visible control whose name starts with these words, in the front dialog if one is open."""
        front = self.page.locator("dialog[open]")
        scope = front.last if front.count() else self.page.locator("body")
        kinds = [f"{kind}:visible:not(:disabled)" for kind in ("button", "a", "label")]
        named = scope.locator(", ".join(f"{kind}[aria-label^={json.dumps(name)}]" for kind in kinds))
        plain = scope.locator(", ".join(f"{kind}:not([aria-label])" for kind in kinds))
        return named.or_(plain.filter(has_text=re.compile(r"^\s*" + re.escape(name)))).nth(at)

    def press(self, *names):
        for name in names:
            self.control(name).click()
            self.rest()

    def type(self, label, words):
        self.page.get_by_label(re.compile("^" + re.escape(label))).locator("visible=true").first.click()
        self.page.keyboard.type(words)

    def key(self, *keys):
        for key in keys:
            self.page.keyboard.press(key)

    def hold(self, key, times):
        for _ in range(times):
            self.page.keyboard.down(key)
            self.rest(25)
        self.page.keyboard.up(key)

    def row(self, index=0):
        """Put the focus on one idea in the list."""
        self.page.locator(IDEAS).nth(index).focus()

    def line(self, title):
        """The entry of one idea in a list, by the title that it shows."""
        return self.page.locator("main").locator("li, tr").filter(has_text=title).first

    def titles(self):
        return self.page.locator(IDEAS).all_inner_texts()

    # The agent: the real bridge with a scripted client. The mock plays one by itself

    def agent(self, name="claude-code", version="2.1.354"):
        self.agents.append(Agent(self.home, name, version))
        return self.agents[-1]

    def restart(self):
        """The real server crashes and starts again. The open page belongs to the last start."""
        crash(self.home, self.url)

    # Pictures

    def shot(self, name, sizes=((1440, 900), (1024, 768), (720, 900))):
        """Look at the screen for mistakes in both themes. SCREENS names a folder that keeps a picture of each."""
        folder, engine = os.environ.get("SCREENS"), self.engine
        old = self.page.viewport_size
        for width, height in sizes if engine == "chromium" else sizes[:1]:
            self.page.set_viewport_size({"width": width, "height": height})
            for theme in ("light", "dark"):
                self.page.emulate_media(color_scheme=theme, reduced_motion="reduce")
                self.rest(60)
                audit(self.page)
                if folder and engine == "chromium":
                    Path(folder).mkdir(parents=True, exist_ok=True)
                    self.page.screenshot(path=f"{folder}/{name}-{width}-{theme}.png")
        self.page.emulate_media(color_scheme="light")
        self.page.set_viewport_size(old)

    # What NeedHound knows, from the routes that both servers have

    def get(self, path):
        return self.page.evaluate("path => import('/assets/js/api.js').then(m => m.get(path))", path)

    @cached_property
    def rivet(self):
        return next(project["id"] for project in self.get("/projects") if project["name"] == "Rivet")

    def hours(self, target):
        """The approved interval of one schedule, or None."""
        [schedule] = [one["schedule"] for one in self.get("/public/schedule")["targets"] if one["target"] == target]
        return schedule.get("hours")

    def contacted(self, repository):
        if self.real:
            return (self.home / "requests").exists()
        return any(one["target"]["name"] == repository for one in self.get("/activity")["events"])

    # What happens around the page

    def copied(self):
        """The record that Copy as JSON puts on the clipboard."""
        self.page.evaluate("""Object.defineProperty(navigator, 'clipboard',
            { configurable: true, value: { writeText: async text => { globalThis.copied = text } } })""")
        self.press("Copy as JSON")
        self.see("Copied")
        return json.loads(self.page.evaluate("copied"))

    def network(self, **change):
        self.page.evaluate("change => { Object.assign(network, change) }", change)

    def later(self, seconds):
        if self.real:
            (self.home / "offset").write_text(str(seconds))
            self.rest(200)
        else:
            self.mock("(d, seconds) => { d.skip = seconds }", seconds)

    def forget(self, idea):
        """Remove an idea behind the back of the page, as another tab would."""
        if not self.real:
            return self.mock("(d, id) => { d.ideas = d.ideas.filter(one => one.id !== id) }", idea)
        with self.library() as db:
            db.execute("DELETE FROM project_observations WHERE snapshot_id=?", (idea,))
            for table in ("result_ideas", "local_results"):
                db.execute(f"DELETE FROM {table} WHERE idea_id=?", (idea,))
            for table in ("ideas", "idea_ids"):
                db.execute(f"DELETE FROM {table} WHERE id=?", (idea,))

    @contextmanager
    def library(self):
        """The library file of the real server, for records that need an agent or an older version."""
        with closing(sqlite3.connect(self.home / ".needhound/needhound.sqlite3", timeout=10)) as db, db:
            yield db

    def mock(self, change, value=None):
        """Read or change the data of the mock directly. The real server has no such door."""
        if self.real:
            raise Unfinished("It needs the mock")
        if change:
            return self.page.evaluate(
                f"async value => ({change})((await import('/mock/server.js')).db, value)", value)


# The library of the real server

def records():
    with design.serve() as url, sync_playwright() as playwright:
        browser = chromium(playwright)
        page = browser.new_page()
        page.goto(url + "/gallery")
        text = page.evaluate("""import('/mock/data.js').then(m => JSON.stringify(
            { projects: m.projects(), ideas: m.ideas(), topics: Object.values(m.topics()), items: m.items,
              many: m.many(300, 12) }))""")
        browser.close()
    return json.loads(text.replace('"ask:', '"hn:'))


def folders(home, data):
    for name in ("Rivet", "Folio", "kite"):
        folder = home / "code" / name
        folder.mkdir(parents=True)
        items = [one for one in data["items"].get(name.lower(), []) if one["file"] == "README.md"]
        (folder / "README.md").write_text(f"# {name}\n\nUsage, tests and releases.\n\n" + "\n\n".join(
            f"## {one['heading']}\n\n{one['text']}" for one in items))
        (folder / "package.json").write_text(json.dumps({"name": name.lower(), "scripts": {"test": "jest"}}))


def programs(home, new=False):
    """Claude Code and Codex as the mock has them: only Claude Code knows NeedHound. For a new person, neither does."""
    install(home)
    if not new:
        change(home, "claude", entry={"command": fixture_binary(), "args": ["mcp"]})


def send(url, method, path, body):
    with urllib.request.urlopen(url) as page:
        session = re.search(r'needhound-session" content="([^"]+)', page.read().decode()).group(1)
    request = urllib.request.Request(url + "/api" + path, json.dumps(body).encode(), method=method, headers={
        "Content-Type": "application/json", "Origin": url, "X-NeedHound-Session": session})
    with urllib.request.urlopen(request) as answer:
        return json.load(answer)


def read(url, folder, files):
    """Link or read a folder through the routes, as the page does."""
    nonce = send(url, "PUT", "/folder", {"path": str(folder)})["nonce"]
    return send(url, "POST", "/folder", {"nonce": nonce, "files": files})["project_id"]


def fill(home, data):
    folders(home, data)
    programs(home)
    with fixture(home) as url:
        send(url, "POST", "/agents/check", {})
        known = {name: read(url, home / "code" / name, ["README.md", "package.json"]) for name in ("Rivet", "Folio")}
    tide = next(one for one in data["projects"] if one["source"] == "github")
    ids = {one["id"]: known.get(one["name"], one["id"]) for one in data["projects"]}
    with closing(sqlite3.connect(home / ".needhound/needhound.sqlite3")) as db, db:
        db.execute("PRAGMA foreign_keys=ON")
        db.execute("INSERT INTO projects VALUES (?, 'personal', ?)", (tide["id"], tide["name"]))
        db.execute("INSERT INTO github_links VALUES (?, ?, ?, ?)",
                   (tide["repository_id"], tide["id"], tide["commit"], json.dumps(tide["files"])))
        for topic in reversed(data["topics"]):
            pages = {name: {"checked": topic["complete"][name]["checked"], "error": None, "reports": [
                report for lead in topic["complete"]["leads"] for report in lead if report["id"].startswith(prefix)]}
                for name, prefix in (("ask", "hn:"), ("github", "github:"))}
            db.execute("INSERT INTO discover VALUES (?, ?, NULL, ?, 0)",
                       (topic["topic"], topic["revision"], json.dumps(pages)))
        add_ideas(db, data["ideas"], ids)
        # The drawings have a fixed day. A result from later today would look like one for the text that is read now.
        db.execute("UPDATE local_results SET recorded_at=min(recorded_at, datetime('now', '-1 hour'))")


def fill_many(home, data):
    """300 ideas from 12 projects."""
    with fixture(home):
        pass
    with closing(sqlite3.connect(home / ".needhound/needhound.sqlite3")) as db, db:
        db.execute("PRAGMA foreign_keys=ON")
        for one in data["many"]["projects"]:
            db.execute("INSERT INTO projects VALUES (?, 'personal', ?)", (one["id"], one["name"]))
            db.execute("INSERT INTO local_links VALUES (?, ?, ?, ?)",
                       (one["id"], one["id"], one["root"], json.dumps(one["files"])))
        add_ideas(db, data["many"]["ideas"], {one["id"]: one["id"] for one in data["many"]["projects"]})


def add_ideas(db, ideas, ids):
    for idea in reversed(ideas):
        if one := idea.get("analysis"):
            reference = one["reference"]
            one["reviewed"]["selection"]["ids"].sort()
            one["reviewed"]["reports"].sort(key=lambda report: report["id"])
            db.execute("INSERT INTO discover_analyses VALUES (?, ?, ?, ?, ?, ?, NULL, NULL, NULL)", (
                reference, one["reviewed"]["selection"]["topic"], reference.encode(), json.dumps(one["reviewed"]),
                json.dumps(one["reply"]), one["received"]))
            db.execute("UPDATE discover_analyses SET assessment=?, assessed=?, idea_id=? WHERE reference=?",
                       (json.dumps(one["assessment"]), one["assessed"], idea["id"], reference))
        else:
            reference, project = idea["id"][:24], ids[idea["project_id"]]
            db.execute("INSERT INTO ideas VALUES (?, ?, 1, ?)", (idea["id"], project, json.dumps(idea["recommendation"])))
            db.execute("INSERT INTO local_results VALUES (?, ?, ?, ?, ?, NULL, ?)", (
                project, reference.encode(), reference, idea["recorded_at"], idea["id"],
                idea["github"] and json.dumps(idea["github"])))
        db.execute("INSERT INTO result_agents VALUES (?, ?)", (reference, idea["agent"]))
        for one in reversed(idea["history"]):
            db.execute("INSERT INTO decisions VALUES (?, ?, ?, ?)",
                       (idea["id"], one["version"], one["state"], one["decided_at"]))


@contextmanager
def app(home, name):
    """The real server with a fresh copy of one library: "library", "many" or None for an empty one.

    Rivet is read once, so its schedule can be set."""
    library = home / ".needhound"
    shutil.rmtree(library, ignore_errors=True)
    for left in ("offset", "requests", "mode", "hold"):
        (home / left).unlink(missing_ok=True)
    if name:
        shutil.copytree(home / name, library, ignore=shutil.ignore_patterns("agent.sock"))
    programs(home, not name)
    with fixture(home) as url:
        if name == "library":
            read(url, home / "code/Rivet", ["README.md", "package.json"])
        yield url


# Checks

CHECKS = []


def check(title, at="/", *, waits=None, mock_only=False, real_only=False, empty=False, many=False, alone=False, init=None):
    """Add a check. {rivet} in the address becomes the ID of that project. many opens the library with 300 ideas."""
    def add(body):
        CHECKS.append(dict(title=title, at=at, waits=waits, mock_only=mock_only, real_only=real_only, empty=empty, many=many, alone=alone,
                           init=init, body=body))
        return body
    return add


def perform(one, browser, home):
    server = app(home, None if one["empty"] else "many" if one["many"] else "library") if home else design.serve()
    with server as url, tab(browser, url, timezone_id="Asia/Samarkand") as page:
        page.add_init_script(NETWORK)
        if one["init"]:
            page.add_init_script(one["init"])
        stage = Stage(page, url, home)
        try:
            if "{rivet}" in one["at"]:
                stage.open("/settings")
            stage.open(one["at"].replace("{rivet}", stage.rivet if "{rivet}" in one["at"] else ""))
            stage.rest(150)
            one["body"](stage)
        except Exception as error:
            if home and one["waits"] and (stage.unfinished or isinstance(error, Unfinished)):
                return one["waits"]
            raise
        finally:
            for agent in stage.agents:
                agent.process.kill()
    assert not (home and one["waits"]), f"This works now. Remove waits={one['waits']!r}"
    return None


def work(server, engine, checks, data):
    """Run some checks in one process. The answer has a line for each one."""
    lines = []
    with TemporaryDirectory() as directory, sync_playwright() as playwright:
        home = None
        if server == "app":
            home = Path(directory).resolve()
            fill(home, data)
            shutil.move(home / ".needhound", home / "library")
            if any(one["many"] for one in checks):
                fill_many(home, data)
                shutil.move(home / ".needhound", home / "many")
        browser = chromium(playwright) if engine == "chromium" else getattr(playwright, engine).launch()
        for one in checks:
            try:
                waits = perform(one, browser, home)
                lines.append((True, waits, f"{server} {engine}: {one['title']}"))
            except Exception as error:
                lines.append((False, None, f"{server} {engine}: {one['title']}\n    {error}"))
        browser.close()
    return lines


def share(server, engine, start, step, alone, only, data):
    checks = [one for one in CHECKS
              if one["alone"] == alone and only in one["title"] and not one["real_only" if server == "design" else "mock_only"]]
    return work(server, engine, checks[start::step], data)


def main(module, servers=("design", "app")):
    options = argparse.ArgumentParser()
    options.add_argument("where", nargs="*", help="design, app, chromium, firefox, webkit")
    options.add_argument("--only", default="", help="a part of the title")
    options = options.parse_args()
    servers = [one for one in servers if one in options.where] or list(servers)
    engines = [one for one in ("chromium", "firefox", "webkit") if one in options.where] or ["chromium"]
    servers = [server for server in servers if any(not one["real_only" if server == "design" else "mock_only"] for one in CHECKS)]
    data = None
    if "app" in servers:
        fixture_binary()
        axe()
        data = records()
    workers, lines = os.cpu_count(), []
    with ProcessPoolExecutor(workers, get_context("spawn")) as pool:
        def submit(server, engine, start, step, alone):
            return pool.submit(share, server, engine, start, step, alone, options.only, data)

        jobs = [submit(server, engine, start, workers, False)
                for server in servers for engine in engines for start in range(workers)]
        for job in jobs:
            lines += job.result()
        # Time limits are set for Linux. They are measured when nothing else runs.
        if sys.platform == "linux":
            for server in servers:
                for engine in engines:
                    lines += submit(server, engine, 0, 1, True).result()
    for passed, waits, text in lines:
        if waits or not passed:
            print(f"waits for {waits}, {text}" if waits else f"FAILED {text}")
    if not lines:
        raise SystemExit("No check has this title")
    failed, waiting = sum(not one[0] for one in lines), sum(bool(one[1]) for one in lines)
    print(f"{module}: {len(lines) - failed - waiting} of {len(lines)} checks passed, {waiting} wait for a later slice, {failed} failed")
    raise SystemExit(1 if failed else 0)
