"""Go through every state of the project screens and every removal on the real server.

  python3 tests/projects.py [chromium|firefox|webkit] [--only words] [--pictures FOLDER]

After a removal, the raw library files are searched for what was removed. With --pictures, each numbered state is also
checked for layout and accessibility errors in both themes at three sizes. FOLDER then gets a picture of each one,
except in WebKit.
"""

import argparse
import os
import shutil
import sqlite3
import time
from concurrent.futures import ProcessPoolExecutor
from contextlib import closing, contextmanager
from multiprocessing import get_context
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import expect, sync_playwright

from agent import Agent, refused
from audit import audit
from fake_agents import change
from fixture import SIZES, chromium, fixture, fixture_binary, tab
from stage import NETWORK, Stage, fill, read, records

REASON = "The selected text describes how to install it. It does not name a problem that a user has."
TOPIC = "webhook retries"
LONG = "o‘quv-markazi-uchun-juda-uzun-nomli-loyiha-учёт-посещаемости-студентов-и-преподавателей-2026"
SCENES = []

# The page sets the saved theme again each time it asks for news. This keeps another one while pictures are taken.
THEME = """theme => {
  const root = document.documentElement
  const keep = () => { if (globalThis.picture && root.dataset.theme !== picture) root.dataset.theme = picture }
  globalThis.saved ??= root.dataset.theme
  if (!globalThis.watching) (globalThis.watching = new MutationObserver(keep)).observe(root, { attributeFilter: ['data-theme'] })
  globalThis.picture = theme
  root.dataset.theme = theme ?? saved
}"""


def scene(empty=False):
    def add(body):
        SCENES.append((body.__name__, body, empty))
        return body
    return add


class Projects(Stage):
    """The real server with the library of the design, and the ways to change what is around it."""

    output, pictures = None, True

    def shot(self, name):
        """The state as a person sees it, in both themes and at three sizes. It leaves the page as it was."""
        if not self.output:
            return
        for theme in ("light", "dark"):
            self.page.evaluate(THEME, theme)
            for width, height in SIZES[1:]:
                self.page.set_viewport_size({"width": width, "height": height})
                self.rest(60)
                try:
                    audit(self.page)
                except AssertionError as error:
                    raise AssertionError(f"{name} {theme} {width}: {error}") from None
                if self.pictures:
                    self.page.screenshot(path=self.output / f"{name}-{theme}-{width}.png")
        self.page.evaluate(THEME, None)
        self.page.set_viewport_size({"width": 1440, "height": 900})
        self.rest(100)

    @property
    def library(self):
        return self.home / ".needhound"

    def sql(self, text, *values):
        with closing(sqlite3.connect(self.library / "needhound.sqlite3", timeout=10)) as db, db:
            return db.execute(text, values).fetchall()

    def project(self, name):
        return next(one for one in self.get("/projects") if one["name"] == name)

    def link(self, *parts, files=("README.md",)):
        folder = self.home.joinpath("code", *parts)
        folder.mkdir(parents=True, exist_ok=True)
        (folder / "README.md").write_text(f"# {parts[-1]}\n\nUsage and tests of {parts[-1]}.\n")
        return read(self.url, folder, list(files))

    def tide(self):
        """Link the public repository, through the screens."""
        self.open("/add/github")
        self.type("Public repository", "example/tide")
        self.press("Continue", "Check repository", "README.md", "Link and read")
        self.see("found in tide")
        return self.project("Example/tide")["id"]

    def send(self, method, path, body):
        """Use a route as another window would."""
        return self.page.evaluate("""async ([method, path, body]) => {
            const session = document.querySelector('meta[name=needhound-session]').content
            const headers = { 'Content-Type': 'application/json', 'X-NeedHound-Session': session }
            const answer = await fetch('/api' + path, { method, headers, body: JSON.stringify(body) })
            if (!answer.ok) throw new Error(await answer.text())
            return answer.json()
        }""", [method, path, body])

    @contextmanager
    def run_open(self, target):
        """A scripted agent reads a review. At the end its run must be over, and it must not get anything more."""
        offer = self.send("PUT", "/runs", {"target": target})
        run = self.send("POST", "/runs", {"nonce": offer["nonce"], "agent": "claude", "allow_result": True})
        with Agent(self.home) as agent:
            text, review = agent.read()
            assert text.endswith(offer["text"].removeprefix("{"))
            yield run
            assert self.get("/state")["run"] is None
            refused(agent.call("read_context"), "No review is open.")
            refused(agent.submit(review, {"kind": "insufficient_evidence", "reason": "Too late"}), "No review is open.")

    def about_rivet(self):
        choice = self.send("PUT", "/folder", {"path": str(self.home / "code/Rivet")})
        preview = self.send("POST", "/folder", {"nonce": choice["nonce"], "files": ["README.md"]})
        return {"kind": "project", "read": preview["read"], "items": [preview["items"][0]["id"]]}

    def about_topic(self):
        found = self.get("/public/discover/webhook%20retries")
        ids = [lead[0]["id"] for lead in found["complete"]["leads"][:2]]
        return {"kind": "discover", "topic": TOPIC, "revision": found["revision"], "ids": ids}

    def nothing_found(self, project):
        self.sql("INSERT INTO local_results (project_id, fingerprint, reference, reason) VALUES (?, ?, ?, ?)",
                 project, os.urandom(32), "f" * 24, REASON)
        self.sql("INSERT INTO result_agents VALUES (?, 'claude')", "f" * 24)

    def left(self, *words):
        """Which of these words are in a raw file of the library, journals and lock files included."""
        return [f"{word} in {path.name}" for path in self.library.iterdir() for word in words
                if path.is_file() and word.encode() in path.read_bytes()]

    def gone(self, *words):
        end = time.monotonic() + 10
        while found := self.left(*words):
            assert time.monotonic() < end, found
            self.rest(100)

    def fails(self, table):
        self.sql(f"CREATE TRIGGER fails BEFORE DELETE ON {table} BEGIN SELECT RAISE(ABORT, 'no'); END")

    def works(self):
        self.sql("DROP TRIGGER fails")


@scene(empty=True)
def nothing_yet(s):
    s.open("/projects")
    s.see("No projects yet")
    s.shot("S13.2")


@scene()
def project_list(s):
    s.open("/projects")
    s.see("Rivet")
    s.see("harborlight/tide")
    s.shot("S13.1")
    s.link("kite")
    s.link("archive", "Rivet")
    s.open("/projects")
    s.see("No result yet")
    s.shot("S13.3")
    s.see(str(s.home / "code/Rivet"))
    s.see(str(s.home / "code/archive/Rivet"))
    s.shot("S13.7")
    tide = s.tide()
    (s.home / "github").write_text("offline")
    s.open(f"/projects/{tide}?next=read")
    s.press("Check repository")
    s.see("GitHub cannot be reached")
    folio = s.project("Folio")["id"]
    os.rename(s.home / "code/Folio", s.home / "code/moved")
    s.open(f"/projects/{folio}")
    s.press("Get ideas")
    s.see("The folder was not found")
    s.open("/projects")
    s.see("The folder was not found at the last read")
    assert s.project("Example/tide")["last_error"].rstrip(".") in s.text()
    s.shot("S13.5")
    (s.home / "github").write_text("private")
    s.open(f"/projects/{tide}?next=read")
    s.press("Check repository")
    s.see("Not found on GitHub")
    s.open("/projects")
    s.see("GitHub did not show it at the last read")
    s.shot("S13.5b")
    s.open(f"/projects/{tide}")
    s.see("GitHub did not show this repository")
    s.shot("S14.12")
    s.open(f"/projects/{tide}/manage")
    s.see("The repository was not found")
    s.absent("Locate folder")
    s.shot("S21.3")
    (s.home / "github").unlink()
    s.open(f"/projects/{tide}")
    s.press("Check again", "Check repository", "Read")
    s.see("found in tide")
    assert s.project("Example/tide")["state"] == "linked"


@scene()
def one_project(s):
    home = f"/projects/{s.rivet}"
    s.open(home)
    s.see("ideas")
    s.absent("No agent is connected yet")
    change(s.home, "claude", entry=None)
    s.send("POST", "/agents/check", {})
    s.open(home)
    s.see("No agent is connected yet")
    s.see("ideas")
    s.absent("Before NeedHound last started")
    s.shot("S14.1")
    s.shot("S14.10")
    kite = s.link("kite")
    s.open(f"/projects/{kite}")
    s.see("No result yet")
    s.shot("S14.2")
    s.nothing_found(kite)
    s.open(f"/projects/{kite}")
    s.see("The agent found too little evidence")
    s.see(REASON)
    s.shot("S14.3")
    s.press("Results", "Not enough evidence")
    s.see("What the agent said")
    s.shot("S14.9b")
    folio = f"/projects/{s.project('Folio')['id']}"
    s.open(folio)
    s.see("Before NeedHound last started")
    s.shot("S14.5")
    for idea in [one["id"] for one in s.get("/library")["ideas"] if f"/projects/{one.get('project_id')}" == folio]:
        s.page.locator(f"[data-keep='row-{idea}']").focus()
        s.key("d")
        s.see("Dismissed")
        s.open(folio)
    s.see("You decided on every idea")
    s.shot("S14.4")
    s.open(home + "?tab=results")
    s.page.locator("#main a[href*='/results/']").first.click()
    s.see("Result for Rivet")
    s.shot("S14.9")
    assert s.copied()["reference"] == s.path().rpartition("/")[2]
    with s.run_open(s.about_rivet()):
        s.open(home)
        s.see("A run is open")
        s.absent("Get ideas", "#main")
        s.shot("S14.8")
        s.open(home + "/manage")
        s.see("This project is busy")
        assert s.page.get_by_role("button", name="Locate folder").is_disabled()
        s.shot("S21.5")
        s.press("Disconnect")
        s.see("Everything stays")
        s.press("Disconnect")
        s.see("Its ideas stay")
    s.shot("S23.3")


@scene()
def a_scheduled_result_waits(s):
    s.open(f"/schedule/project/{s.rivet}?set=1")
    s.press("Every 6 hours", "Set the schedule")
    s.see("The schedule is set")
    s.open(f"/projects/{s.rivet}/manage")
    s.see("Every 6 hours")
    s.shot("S21.1")
    (s.home / "code/Rivet/README.md").write_text("# Rivet\n\nDeployment with containers, cache and tests.\n")
    s.open("/schedule")
    s.page.get_by_role("switch").click()
    s.see("Schedules are running")
    s.later(6 * 3600 + 5)
    end = time.monotonic() + 30
    while not s.project("Rivet")["schedule"]["pending"]:
        assert time.monotonic() < end, s.project("Rivet")
        s.rest(200)
    s.open("/projects")
    s.see("A scheduled read is waiting for you")
    s.shot("S13.6")
    s.open(f"/projects/{s.rivet}")
    s.see("A scheduled read is waiting")
    s.absent("Get ideas", "#main")
    s.shot("S14.7")
    s.open(f"/projects/{s.rivet}?next=read")
    s.page.wait_for_url("**/schedule/project/**")
    s.open(f"/projects/{s.rivet}/manage")
    s.press("Disconnect", "Disconnect")
    s.see("Its ideas stay")
    s.gone("containers")
    s.open("/projects")
    s.see("Disconnected. Its ideas and history stay")
    s.shot("S13.4")


@scene()
def disconnect_and_reconnect(s):
    home = f"/projects/{s.rivet}"
    ideas = s.project("Rivet")["ideas"]
    s.open(home + "/manage")
    s.press("Disconnect")
    s.see("A new read that you approve connects it again")
    s.calm()
    s.shot("S23.1")
    s.press("Disconnect")
    s.see("Its ideas stay")
    s.shot("S21.4")
    s.open(home)
    s.see("This project is disconnected")
    s.shot("S14.6")
    s.open(f"/projects/{s.rivet}")
    s.press("Reconnect")
    s.see("Reconnect Rivet")
    s.see("This read connects the project again")
    s.shot("S23.4")
    assert s.project("Rivet")["state"] == "disconnected"
    s.press("Read")
    s.see("found in Rivet")
    assert (s.project("Rivet")["state"], s.project("Rivet")["ideas"]) == ("linked", ideas)
    # What the page kept in memory is not used after a disconnect.
    s.go(home + "/manage")
    s.see("If you moved the folder, show the new place.")
    s.press("Disconnect", "Disconnect")
    s.see("Its ideas stay")
    s.go(home)
    s.see("This project is disconnected")
    s.press("Reconnect")
    s.see("Reconnect Rivet")
    tide = s.tide()
    s.open(f"/projects/{tide}?next=read")
    s.press("Check repository")
    s.see("Read Example/tide again")
    (s.home / "hold").touch()
    s.page.locator("[data-keep='read']").click()
    s.rest(300)
    with s.second() as other:
        other.open(f"/projects/{tide}/manage")
        other.see("This project is busy")
        other.see("NeedHound is reading it now")
        other.press("Disconnect", "Disconnect")
        other.see("Wait until it ends")
        other.shot("S23.2")
        (s.home / "hold").unlink()
        s.see("found in tide")
        other.press("Cancel")
        expect(other.page.locator("#main")).not_to_contain_text("This project is busy")


@scene()
def cloned_again(s):
    """The folder was deleted and cloned again, so another folder is at the same path."""
    code, home = s.home / "code", f"/projects/{s.rivet}"
    os.rename(code / "Rivet", code / "old")
    shutil.copytree(code / "old", code / "Rivet")
    s.open(home)
    s.press("Get ideas")
    s.see("replaced, for example by a new clone")
    s.press("Locate folder")
    s.type("Or type its full path", str(code / "Rivet"))
    s.press("Use this path", "Use this folder instead")
    s.see("Rivet has a new place")
    s.press("Read again", "Read")
    s.see("found in Rivet")


@scene()
def locate(s):
    home, before = f"/projects/{s.rivet}", s.project("Rivet")
    code = s.home / "code"
    os.rename(code / "Rivet", code / "o‘rmon")
    s.open(home)
    s.press("Get ideas")
    s.see("The folder was not found")
    s.shot("S14.11")
    s.open(home + "/manage")
    s.see("The folder was not found")
    s.shot("S21.2")
    s.press("Locate folder")
    s.see("Where is Rivet now?")
    s.press("Choose the folder")
    s.see("You closed the window. Nothing changed.")
    s.type("Or type", str(code / "missing"))
    s.press("Use this path")
    s.see("There is no folder at this path")
    s.shot("S22.4")

    def look(path):
        s.open(home + "/manage?next=locate")
        s.type("Or type", str(path))
        s.press("Use this path")

    look(code / "Folio")
    s.see("This folder belongs to Folio")
    s.shot("S22.3")
    (code / "copy").mkdir()
    (code / "copy/README.md").write_text("Usage of another project")
    look(code / "copy")
    s.see("This is a different folder")
    s.calm()
    s.shot("S22.2")
    s.press("Cancel")
    s.see("If you moved the folder, show the new place.")
    assert s.project("Rivet")["root"] == before["root"]
    look(code / "o‘rmon")
    s.see("The same folder, in a new place")
    s.shot("S22.1")
    s.later(400)
    s.press("Use the new place")
    s.see("This review expired. Nothing changed.")
    s.press("Choose the folder")
    s.see("You closed the window")
    s.page.get_by_label("Or type its full path").fill(str(code / "o‘rmon"))
    s.press("Use this path", "Use the new place")
    s.see("has a new place")
    s.shot("S22.5")
    [after] = [one for one in s.get("/projects") if one["id"] == before["id"]]
    assert (after["root"], after["ideas"], after["state"]) == (str(code / "o‘rmon"), before["ideas"], "linked"), after
    s.press("Read again")
    s.see("Read o‘rmon again")
    s.press("Read")
    s.see("found in o‘rmon")


@scene()
def remove_a_project(s):
    s.link("kite")
    page = f"/projects/{s.rivet}/manage"
    root = str(s.home / "code/Rivet")
    s.sql("INSERT INTO shared_items VALUES (?, x'01', 1)", s.rivet)
    ideas = [one["recommendation"]["summary"]["title"] for one in s.get("/library")["ideas"]
             if one.get("project_id") == s.rivet]
    assert ideas and len(s.left(s.rivet, root, *ideas)) == len(ideas) + 2, s.left(s.rivet, root, *ideas)
    s.open(page)
    s.press("Remove project")
    s.see("This cannot be undone")
    s.calm()
    s.shot("S24.1")
    s.press("Disconnect instead")
    s.see("Disconnect Rivet?")
    s.shot("S24.2")
    s.press("Cancel", "Remove project")
    s.see("This cannot be undone")
    s.nothing_found(s.rivet)
    s.press("Remove project")
    s.see("Check the new numbers")
    s.shot("S24.3")
    s.fails("projects")
    s.press("Remove project")
    s.see("Nothing was deleted. The library file could not be written.")
    s.absent("Something changed")
    s.shot("S24.6")
    s.works()
    assert s.project("Rivet")["ideas"] == len(ideas)
    s.network(delay=60_000)
    s.control("Remove project").dblclick(delay=20)
    s.see("Removing Rivet")
    s.shot("S24.4")
    s.gone(s.rivet, root, "Rivet", *ideas)
    s.open("/projects")
    s.absent("Rivet", "#main")
    s.open(page)
    s.see("This project is not in your library")
    kite = s.project("kite")["id"]
    s.open(f"/projects/{kite}/manage")
    s.press("Remove project", "Remove project")
    s.see("kite was removed. Your files were not touched.")
    s.shot("S24.5")
    s.gone(kite, "kite")
    assert (s.home / "code/kite/README.md").exists() and (s.home / "code/Rivet/README.md").exists()
    s.see("Folio")


@scene()
def two_windows(s):
    """A page that is behind never says that something is still there, or that nothing was deleted when it was."""
    home = f"/projects/{s.rivet}"
    s.open(home)
    with s.second() as other:
        other.open(home + "/manage")
        other.press("Remove project")
        other.see("This cannot be undone")
        s.open(home + "/manage")
        s.press("Remove project", "Remove project")
        s.see("Rivet was removed")
        other.press("Remove project")
        other.see("Rivet was removed")
        folio = other.project("Folio")["id"]
        other.open(f"/projects/{folio}")
        s.open(f"/projects/{folio}/manage")
        s.press("Disconnect", "Disconnect")
        s.see("Its ideas stay")
        other.page.evaluate("import('/assets/js/state.js').then(m => m.check())")
        other.see("This project is disconnected")
        s.press("Remove project", "Remove project")
        s.see("Folio was removed")
        other.page.evaluate("import('/assets/js/state.js').then(m => m.check())")
        other.see("This project is not in your library")


@scene()
def remove_a_topic(s):
    page = "/discover/webhook%20retries"
    kept = [one["analysis"]["reply"]["title"] for one in s.get("/library")["ideas"]
            if one.get("analysis", {}).get("reviewed", {}).get("selection", {}).get("topic") == TOPIC]
    assert kept
    s.open(page)
    s.press("Remove topic")
    s.see("Ideas from this topic stay")
    s.calm()
    s.shot("S38.1")
    s.sql("INSERT INTO events (kind, target_kind, target, started) VALUES ('search', 'topic', ?, 1)", TOPIC)
    with s.run_open(s.about_topic()):
        s.press("Remove topic")
        s.see("Check the new numbers")
        s.see("Stops first: the open run.")
        s.shot("S38.3")
        s.fails("discover")
        s.press("Remove topic")
        s.see("Nothing was deleted. The library file could not be written.")
        s.shot("S38.6")
        s.works()
        s.network(delay=60_000)
        s.press("Remove topic")
        s.see("Removing webhook retries")
        s.shot("S38.4")
        s.open("/discover")
        s.absent(TOPIC, "#main")
        s.shot("S38.5")
    s.open("/")
    s.see(kept[0])
    assert not s.sql("SELECT 1 FROM discover WHERE topic=?", TOPIC)


@scene()
def delete_everything(s):
    names = [s.rivet, "Rivet", "Folio", "harborlight", "webhook", "csv exports", str(s.home / "code")]
    assert len(s.left(*names)) >= len(names)
    s.open("/settings/data")
    s.press("Delete all data")
    s.see("This deletes every project")
    s.calm()
    s.shot("S63.1")
    s.type("Type delete", "Delete it")
    s.press("Delete all data")
    s.see("Type the word delete, in small letters.")
    s.shot("S63.2")
    s.press("Cancel")
    s.open(f"/schedule/project/{s.rivet}?set=1")
    s.press("Set the schedule")
    s.see("The schedule is set")
    s.open("/schedule")
    s.page.get_by_role("switch").click()
    s.see("Schedules are running")
    with s.run_open(s.about_rivet()):
        s.open("/settings/data")
        s.press("Delete all data")
        s.see("Stops first: the open run and all schedules.")
        s.shot("S63.3")
        s.fails("projects")
        s.type("Type delete", "delete")
        s.press("Delete all data")
        s.see("Nothing was deleted. The library file could not be written.")
        s.shot("S63.6")
        s.works()
        assert len(s.get("/projects")) == 3 and s.get("/state")["runner"]["active"]
        s.network(delay=4000)
        s.press("Delete all data")
        s.see("Deleting all data")
        s.network(delay=0)
        s.see("What is worth", 20)
        s.see("All data was deleted.")
        s.shot("S63.5")
    s.gone(*names)
    state = s.get("/state")
    assert state["welcome"] and not state["runner"]["active"] and not state["run"], state
    s.key("Control+k")
    s.page.get_by_role("dialog").wait_for()
    s.absent("Rivet")
    s.key("Escape")
    s.link("kite")
    s.open("/projects")
    s.see("kite")


@scene()
def deleting_takes_a_while(s):
    s.open("/settings/data")
    s.press("Delete all data")
    s.type("Type delete", "delete")
    s.network(delay=60_000)
    s.press("Delete all data")
    s.see("Deleting all data")
    s.shot("S63.4")


@scene()
def long_names(s):
    """Uzbek and Russian text, long names and 300 projects."""
    project = s.link(LONG)
    s.nothing_found(project)
    s.sql("UPDATE local_results SET reason=? WHERE project_id=?", "Матнда муаммо йўқ. " * 12, project)
    for page, name in [("/projects", "long-list"), (f"/projects/{project}", "long-project"),
                       (f"/projects/{project}/results/{'f' * 24}", "long-result"),
                       (f"/projects/{project}/manage", "long-manage")]:
        s.open(page)
        s.shot(name)
    for button, name in [("Remove project", "long-remove"), ("Disconnect", "long-disconnect")]:
        s.press(button)
        s.see("?")
        s.shot(name)
        s.press("Cancel")
    s.press("Locate folder")
    s.shot("long-locate")
    s.open(f"/projects/{project}?next=read")
    s.see("again")
    s.shot("long-read")
    s.press("Read")
    s.see("found in")
    s.shot("long-found")
    with closing(sqlite3.connect(s.library / "needhound.sqlite3")) as db, db:
        for number in range(300):
            db.execute("INSERT INTO projects VALUES (?, 'personal', ?)", (f"many{number}", f"Loyiha {number}"))
            db.execute("INSERT INTO local_links VALUES (?, ?, ?, '[\"README.md\"]')",
                       (f"identity{number}", f"many{number}", f"/uy/loyihalar/{number}"))
    s.open("/projects")
    expect(s.page.locator("#main").get_by_role("link", name="Loyiha 299", exact=True)).to_be_visible()
    assert s.page.locator("#main a[href^='/projects/many']").count() >= 300
    s.open("/projects/many299/manage")
    s.see("If you moved the folder, show the new place.")
    s.press("Remove project", "Remove project")
    s.see("Loyiha 299 was removed")


@scene()
def a_restart_in_the_middle(s):
    """A dialog from before a restart removes nothing."""
    s.open(f"/projects/{s.rivet}/manage")
    s.press("Remove project")
    s.see("This cannot be undone")
    s.restart()
    s.press("Remove project")
    s.see("NeedHound restarted")
    s.press("Open again")
    s.see("If you moved the folder, show the new place.")
    assert s.project("Rivet")


def perform(name, engine, output, data):
    [(_, body, empty)] = [one for one in SCENES if one[0] == name]
    with TemporaryDirectory() as directory, sync_playwright() as playwright:
        home = Path(directory).resolve()
        browser = chromium(playwright) if engine == "chromium" else getattr(playwright, engine).launch()
        try:
            if not empty:
                fill(home, data)
            play(body, browser, home, output, empty)
        except Exception as error:
            return f"FAILED {engine}: {name}\n    {error}"
        finally:
            browser.close()
    return None


def play(body, browser, home, output, empty):
    servers = []

    def start(port=0):
        server = fixture(home, port)
        url = server.__enter__()
        servers.append(server)
        return url

    url = start()
    try:
        if not empty:
            read(url, home / "code/Rivet", ["README.md", "package.json"])

        @contextmanager
        def page():
            with tab(browser, url, timezone_id="Asia/Samarkand", reduced_motion="reduce") as page:
                page.add_init_script(NETWORK)
                stage = Projects(page, url, home)
                stage.output = output
                # To take a picture, Playwright adds a style that WebKit refuses here, and that counts as an error.
                stage.pictures = browser.browser_type.name != "webkit"
                stage.second = page_again
                stage.restart = restart
                yield stage

        def page_again():
            return page()

        def restart():
            servers.pop().__exit__(None, None, None)
            start(url.rsplit(":", 1)[1])

        with page() as stage:
            stage.open("/settings")
            if not empty:
                assert stage.rivet
            body(stage)
    finally:
        while servers:
            servers.pop().__exit__(None, None, None)


if __name__ == "__main__":
    options = argparse.ArgumentParser()
    options.add_argument("engine", nargs="?", default="chromium")
    options.add_argument("--only", default="")
    options.add_argument("--pictures", type=Path)
    options = options.parse_args()
    if options.pictures:
        options.pictures.mkdir(parents=True, exist_ok=True)
    fixture_binary()
    names = [name for name, *_ in SCENES if options.only in name]
    data = records()
    with ProcessPoolExecutor(os.cpu_count(), get_context("spawn")) as pool:
        jobs = [pool.submit(perform, name, options.engine, options.pictures, data) for name in names]
        failed = [line for job in jobs if (line := job.result())]
    for line in failed:
        print(line)
    print(f"projects: {len(names) - len(failed)} of {len(names)} passed in {options.engine}")
    raise SystemExit(1 if failed else 0)
