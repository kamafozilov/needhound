"""Go through every numbered state of adding and reading a project (S15 to S20) on the real server.

python3 tests/reading.py OUTPUT [chromium, firefox or webkit]. Each state is looked at in three sizes and both
themes: the words are there, nothing is cut or out of reach, and OUTPUT gets a screenshot of each,
except in WebKit."""

import fcntl
import hashlib
import shutil
import sqlite3
import sys
import time
from contextlib import closing, contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import expect, sync_playwright

from audit import audit
from fixture import SIZES, chromium, fixture, tab

README = """# Kite

Kite publishes release archives from a tag.

## Known problems

Run 8421 missed the cache after the Node upgrade.

## Release

1. Tag the commit.
2. Wait for the archive.
"""
WHOLE = {"README.md": README, "package.json": '{"name":"kite","scripts":{"build":"make"}}'}


class Walk:
    def __init__(self, page, url, home, output):
        self.page, self.url, self.home, self.output = page, url, home, output
        self.main, self.seen = page.locator("#main"), []

    # What the person does

    def open(self, address):
        self.page.goto(self.url + address)
        self.page.locator("#main[data-ready]").wait_for()

    def button(self, name):
        return self.page.get_by_role("button", name=name, exact=True)

    def press(self, *names):
        for name in names:
            self.button(name).click()

    def tick(self, *names):
        for name in names:
            self.page.get_by_label(name).check()

    def again(self):
        self.press("Look again")
        expect(self.button("Look again")).to_have_count(0)

    def path(self, path):
        self.open("/add/folder")
        self.page.get_by_label("Or type its full path").fill(str(path))
        self.press("Use this path")

    def repository(self, name="example/tide"):
        self.open("/add/github")
        self.page.get_by_label("Public repository", exact=True).fill(name)
        self.press("Continue")

    def files(self, name="example/tide"):
        self.repository(name)
        self.press("Check repository")

    # What happens around the page

    def folder(self, name, files):
        root = self.home / "code" / name
        root.mkdir(parents=True, exist_ok=True)
        for file, text in files.items():
            (root / file).write_text(text)
        return root

    @contextmanager
    def order(self, name, text=""):
        (self.home / name).write_text(str(text))
        time.sleep(0.2)
        try:
            yield
        finally:
            (self.home / name).unlink()
            time.sleep(0.2)

    @contextmanager
    def held(self, method, path):
        """The request does not leave the page until the end of this block."""
        requests = []

        def hold(route):
            requests.append(route) if route.request.method == method else route.fallback()

        self.page.route("**/api" + path, hold)
        yield
        self.page.unroute("**/api" + path)
        for route in requests:
            route.continue_()

    @contextmanager
    def answer(self, status, code, message, **more):
        """The folder route gives this prepared answer."""
        self.page.route("**/api/folder", lambda route: route.fulfill(
            status=status, json={"error": {"code": code, "message": message, **more}}))
        yield
        self.page.unroute("**/api/folder")

    def change(self, sql, *values):
        with closing(sqlite3.connect(self.home / ".needhound/needhound.sqlite3")) as db, db:
            db.execute(sql, values)

    def change_count(self):
        with closing(sqlite3.connect(self.home / ".needhound/needhound.sqlite3")) as db:
            return db.execute("SELECT count(*) FROM events").fetchone()

    def project(self, name):
        return self.page.evaluate(
            "name => import('/assets/js/api.js').then(m => m.get('/projects')).then(all => all.find(one => one.name === name))", name)

    @contextmanager
    def reading(self, project):
        """Another program reads this project."""
        name = hashlib.sha256(project.encode()).hexdigest()
        with open(self.home / f".needhound/project-{name}.lock", "a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            yield

    def requests(self):
        log = self.home / "requests"
        return len(log.read_text().splitlines()) if log.exists() else 0

    # What the person sees

    def see(self, state, *words, absent=()):
        for text in words:
            expect(self.main).to_contain_text(text)
        for text in absent:
            expect(self.main).not_to_contain_text(text)
        assert self.page.locator("h1").count() == 1, state
        for width, height in SIZES[1:]:
            self.page.set_viewport_size({"width": width, "height": height})
            for theme in ("light", "dark"):
                self.page.emulate_media(color_scheme=theme, reduced_motion="reduce")
                try:
                    audit(self.page)
                except AssertionError as error:
                    raise AssertionError(f"{state} at {width}, {theme}: {error}") from None
                # In WebKit, Playwright adds its own style to the page for a picture, and our policy refuses it.
                if self.page.context.browser.browser_type.name != "webkit":
                    self.page.screenshot(path=self.output / f"{state}-{width}-{theme}.png")
        self.page.set_viewport_size({"width": 1440, "height": 900})
        self.seen.append(state)


def dialog(walk, browser):
    kite = walk.folder("kite", WHOLE)
    walk.open("/add")
    walk.see("S15.1", "Add a project", "Nothing is read when you choose.")
    with walk.order("hold"):
        walk.press("Choose a folder")
        walk.see("S16.1", "The folder window is open. It may be behind this window")
        with tab(browser, walk.url) as other:
            second = Walk(other, walk.url, walk.home, walk.output)
            second.open("/add/folder")
            second.press("Choose a folder")
            second.see("S16.4", "Another folder window is open", "Finish there first")
    walk.see("S16.2", "You closed the folder window. Nothing was read.")
    # Five minutes are too long for this check. folder.rs proves the real limit.
    with walk.answer(408, "dialog_timeout", "It was open for five minutes."):
        walk.press("Choose a folder")
        walk.see("S16.3", "The folder window timed out", "Nothing was read")
    with walk.order("broken"):
        walk.press("Choose a folder")
        walk.see("S16.5", "No folder window on this computer", "Type the path instead")
    assert walk.page.evaluate("document.activeElement.matches('input')")
    walk.page.keyboard.type(str(kite))
    walk.see("S16.6", "Use this path")


def refusals(walk):
    code = walk.home / "code"
    for name in ("kite/node_modules/one", "outer/inner", "rules"):
        (code / name).mkdir(parents=True)
    (code / "outer/.gitignore").write_text("")
    (code / "rules/.gitignore").symlink_to(code / "kite/README.md")
    (code / "link").symlink_to(code / "kite")
    for letter, path, words in [
        ("a", "code/kite", "Type the full path. It starts with a slash."),
        ("b", code / "missing", "There is no folder at this path."),
        ("c", code / "link", "This path goes through a link."),
        ("d", code / "outer/inner", "inside another Git repository or ignored folder"),
        ("e", code / "kite/node_modules/one", "This is a dependency or data folder."),
        ("f", walk.home / ".needhound", "This is a dependency or data folder."),
        ("f2", walk.home, "NeedHound keeps its own library in this folder."),
        ("g", code / "rules", "could not read the ignore rules here"),
    ]:
        walk.path(path)
        walk.see(f"S16.7{letter}", words, "Add a project")
        expect(walk.page.get_by_label("Or type its full path")).to_have_value(str(path))
    # A test cannot keep a real file busy at every moment on a slow computer. local/tests.rs proves the real limit.
    with walk.answer(422, "folder_changing", "Files in this folder kept changing for three seconds. "
                     "Wait until the work there stops, then try again.", field="path"):
        walk.path(code / "busy")
        walk.see("S16.7h", "Wait until the work there stops")
    with walk.held("PUT", "/folder"):
        walk.path(code / "kite")
        walk.see("S16.8", "Checking the folder")
    expect(walk.main).to_contain_text("What may NeedHound read in kite?")


def scope(walk):
    kite, code = walk.home / "code/kite", walk.home / "code"
    walk.path(kite)
    walk.see("S17.4a", "What may NeedHound read in kite?", "Nothing has been read yet.", str(kite), "Not in this folder")
    walk.button("Link and read").click(force=True)
    walk.see("S17.4", "Select at least one file.")
    walk.tick("README.md")
    walk.see("S17.1", "README.md. NeedHound also links the project")

    odd = walk.folder("odd", {"README.md": "# Odd\n\nText."})
    (odd / "Cargo.toml").symlink_to(kite / "package.json")
    (odd / "package.json").write_text(" " * 65537)
    (odd / "pyproject.toml").write_text("")
    (odd / "pyproject.toml").chmod(0)
    walk.path(odd)
    walk.see("S17.2", "A link to another file", "Larger than 64 KB", "You have no permission to read it")
    (odd / "README.md").unlink()
    walk.press("Cancel")
    walk.press("Use this path")
    walk.see("S17.3b", "Nothing to read in odd", "none of them that it can use", "Larger than 64 KB")
    walk.path(walk.folder("empty", {}))
    walk.see("S17.3", "Nothing to read in empty", "This folder has none of them.")

    walk.path(kite)
    walk.tick("README.md")
    (kite / "README.md").write_text(README + "\nOne more line.\n")
    walk.press("Link and read")
    walk.see("S17.6", "The files changed", "Nothing was read.")
    walk.again()
    walk.tick("README.md")
    with walk.order("offset", 400):
        walk.press("Link and read")
        walk.see("S17.7", "This review expired", "Nothing was read.")
    walk.again()
    walk.tick("README.md")
    kite.rename(code / "away")
    walk.press("Link and read")
    walk.see("S17.6b", "Nothing was read", "There is no folder at this path.")
    walk.button("Look again").click()
    expect(walk.main).to_contain_text("Add a project")
    expect(walk.main).to_contain_text("There is no folder at this path.")
    (code / "away").rename(kite)
    assert walk.project("kite") is None
    walk.press("Use this path")
    walk.tick("README.md", "package.json")
    with walk.held("POST", "/folder"):
        walk.press("Link and read")
        walk.see("S17.5", "Reading")
    walk.see("S20.1", "items found in kite", "Nothing was shared.", "Known problems", "Choose the text",
             absent=["Not used"])


def linked(walk, browser):
    kite = walk.home / "code/kite"
    project = walk.project("kite")["id"]
    walk.path(kite)
    walk.see("S17.8", "Read kite again", "This folder is linked", "This read replaces the last one.")
    walk.see("S15.2", "Open kite")
    for name in ("README.md", "package.json"):
        expect(walk.page.get_by_label(name)).to_be_checked()
    with tab(browser, walk.url) as page:
        other = Walk(page, walk.url, walk.home, walk.output)
        other.path(kite)
        expect(other.main).to_contain_text("Read kite again")
        walk.press("Read")
        walk.see("S17.6c", "This page is out of date", "Nothing was read now.")
        other.press("Read")
        expect(other.main).to_contain_text("items found in kite")
    walk.again()
    with walk.reading(project):
        walk.press("Read")
        walk.see("S17.9a", "This project is being read", "Wait until that read ends")
    walk.again()
    walk.change("INSERT INTO schedules (kind,target,version,pending) VALUES ('project',?,1,'{}')", project)
    walk.press("Read")
    walk.see("S17.9b", "A scheduled read is waiting", "Review it")
    walk.change("DELETE FROM schedules")

    walk.path(kite)
    walk.page.get_by_label("package.json").uncheck()
    walk.press("Read")
    walk.see("S20.2", "Not used", "package.json: not selected", "You allowed one read")
    walk.change("INSERT INTO local_results (project_id,fingerprint,reason) VALUES (?,x'01','No problem is named.')", project)
    walk.path(kite)
    walk.press("Read")
    walk.see("S20.4", "You have a result for this text", "Nothing changed since your agent last looked at it.")
    walk.page.get_by_role("link", name="Open that result").click()
    expect(walk.main).to_contain_text("No problem is named.")
    (kite / "README.md").write_text(README + "\nRun 8460 missed it too.\n")
    walk.path(kite)
    walk.press("Read")
    expect(walk.main).to_contain_text("items found in kite")
    expect(walk.main).not_to_contain_text("You have a result")
    walk.see("S20.5", "No agent is connected yet. You can choose the text now")
    walk.page.get_by_role("link", name="Choose the text").click()
    expect(walk.main).to_contain_text("Run 8460 missed it too.")
    walk.open(f"/runs/new?project={project}")
    walk.see("S20.6", "Read the files again first", "never writes it down")

    (kite / "README.md").write_text("![Logo](logo.png)\n")
    walk.path(kite)
    walk.page.get_by_label("package.json").uncheck()
    walk.press("Read")
    walk.see("S20.3b", "No file could be used", "kite stays as it was.", "README.md: no text to choose from")
    walk.path(walk.folder("picture", {"README.md": "![Logo](logo.png)\n"}))
    walk.tick("README.md")
    walk.press("Link and read")
    walk.see("S20.3", "No file could be used", "picture was not linked, and nothing was saved.")
    assert walk.project("picture") is None

    walk.change("CREATE TRIGGER full BEFORE INSERT ON project_state BEGIN SELECT RAISE(ABORT, 'full'); END")
    walk.path(walk.folder("full", WHOLE))
    walk.tick("README.md")
    walk.press("Link and read")
    walk.see("not-saved", "The read was not saved")
    walk.change("DROP TRIGGER full")
    assert walk.project("full") is None
    walk.again()
    walk.tick("README.md")
    walk.press("Link and read")
    expect(walk.main).to_contain_text("items found in full")


def long(walk):
    """Text that is much longer than in the drawings, and in the languages of the person."""
    name = "Oʻquv markazi uchun dars jadvali va toʻlovlarni hisobga olish tizimi"
    deep = "учёт-смен-и-отпусков-двух-клиник-с-очень-длинным-названием/" * 3
    sections = "".join(f"## {n}-boʻlim. Учёт смен и отпусков\n\nDarslar soat {n % 24} da boshlanadi. Смена {n}.\n\n" for n in range(300))
    root = walk.folder(deep + name, {"README.md": f"# {name}\n\n{sections}API_TOKEN=k3j2h1k3j2h1\n"})
    walk.path(root)
    walk.tick("README.md")
    walk.see("long-scope", f"What may NeedHound read in {name}?")
    walk.press("Link and read")
    walk.see("long-found", f"301 items found in {name}", "more headings", "1 item cannot be chosen",
             absent=["k3j2h1"])


def repository(walk):
    walk.open("/add/github")
    walk.see("S18.1", "Public repository", "GitHub is not contacted yet.")
    walk.press("Continue")
    expect(walk.main).to_contain_text("Type owner/name first.")
    walk.repository("harborlight tide")
    walk.see("S18.2", "Use owner/repo or a link")
    for link in ("https://github.com/example/tide.git", "github.com/example/tide/", " example/tide "):
        walk.repository(link)
        expect(walk.main).to_contain_text("Check example/tide")
    walk.see("S18.3", "api.github.com", "Your IP address and the repository name", "Not downloaded in this step")
    assert not walk.requests(), "GitHub was contacted too early"
    for state, word, title in [
        ("S18.5", "private", "Not found on GitHub"),
        ("S18.6", "limited", "GitHub’s hourly limit is reached"),
        ("S18.7", "offline", "GitHub cannot be reached"),
        ("S18.8", "odd", "NeedHound cannot use this repository"),
    ]:
        with walk.order("github", word):
            walk.files()
            walk.see(state, title, "Try again", "Change the name")
    walk.press("Try again")
    # The new review must be here before the clock moves.
    expect(walk.button("Try again")).to_have_count(0)
    with walk.order("offset", 400):
        walk.press("Check repository")
        walk.see("S18.9", "This review expired", "Nothing was sent.")
    walk.press("Try again")
    with walk.order("hold"):
        walk.press("Check repository")
        walk.see("S18.4", "Checking")
    walk.see("S19.2", "What may NeedHound read in tide?", "main, 1111111", "A link to another file", "Larger than 64 KB")
    walk.button("Link and read").click(force=True)
    walk.see("S19.4", "Select at least one file.")
    walk.press("Select all")
    walk.see("S19.1", "README.md and Cargo.toml.")
    with walk.order("github", "bare"):
        walk.files("example/bare")
        walk.see("S19.3", "Nothing to read in bare", "This repository has none of them.")
    walk.files()
    walk.tick("README.md")
    with tab(walk.page.context.browser, walk.url) as page:
        other = Walk(page, walk.url, walk.home, walk.output)
        other.files()
        expect(other.main).to_contain_text("What may NeedHound read in tide?")
        walk.press("Link and read")
        walk.see("S19.6", "This page is out of date", "Nothing was read now.")
    walk.files()
    walk.tick("README.md")
    with walk.order("offset", 400):
        walk.press("Link and read")
        walk.see("S19.7", "This review expired", "Nothing was read.")
    with walk.order("github", "broken"):
        walk.files()
        walk.tick("README.md")
        walk.press("Link and read")
        walk.see("S19.10", "The download failed", "The repository was not linked.")
    assert walk.project("Example/tide") is None
    walk.path(walk.folder("tide", WHOLE))
    walk.tick("README.md")
    walk.press("Link and read")
    expect(walk.main).to_contain_text("items found in tide")
    walk.files()
    walk.see("S15.3", "Same name, different place", "You already linked tide as a folder.")
    walk.tick("README.md")
    with walk.order("hold"):
        walk.press("Link and read")
        walk.see("S19.5", "Downloading")
    walk.see("S20.1g", "1 item found in tide", "README.md", "package.json: a link to another file")
    walk.files()
    walk.see("S19.8", "Read Example/tide again", "This read replaces the last one.", "Open Example/tide")
    expect(walk.page.get_by_label("README.md")).to_be_checked()
    with walk.reading(walk.project("Example/tide")["id"]):
        walk.press("Read")
        walk.see("S19.9", "This project is being read")
    with walk.order("github", "offline"):
        walk.files()
        walk.see("S18.7b", "This repository is linked", "GitHub cannot be reached")
    with closing(sqlite3.connect(walk.home / ".needhound/needhound.sqlite3")) as db:
        [last] = db.execute("SELECT outcome, text, out FROM events ORDER BY id DESC LIMIT 1")
    assert last == ("failed", "GitHub did not answer. Check your internet connection, then try again.",
                    '{"left":"GitHub","what":"The repository name"}'), last
    walk.files("example/harbor-tables")
    walk.see("S19.11", "This repository has a new name", "It was called Example/tide when you linked it.")


def restart(browser, home, output):
    """NeedHound stops while a review is open, and comes back at the same address."""
    kite = home / "code/kite"
    (kite / "README.md").write_text(README)
    with fixture(home) as url:
        port = int(url.rsplit(":", 1)[1])
        page = browser.new_page()
        walk = Walk(page, url, home, output)
        walk.path(kite)
        expect(walk.button("Read")).to_be_visible()
    walk.press("Read")
    expect(page.locator("body")).to_contain_text("NeedHound is not running")
    with fixture(home, port):
        walk.press("Try again")
        expect(page.locator("body")).to_contain_text("NeedHound restarted")
        before = walk.change_count()
        walk.open("/add/folder")
        expect(walk.main).to_contain_text("Nothing is read when you choose.")
        assert walk.change_count() == before, "A review from before the restart was used"
    page.close()


def verify(browser, output):
    with TemporaryDirectory() as directory:
        home = Path(directory).resolve()
        with fixture(home) as url, tab(browser, url, timezone_id="Asia/Samarkand") as page:
            walk = Walk(page, url, home, output)
            dialog(walk, browser)
            refusals(walk)
            scope(walk)
            linked(walk, browser)
            long(walk)
            repository(walk)
        restart(browser, home, output)
        for file in filter(Path.is_file, (home / ".needhound").iterdir()):
            data = file.read_bytes()
            for text in (b"Run 8421", b"publishes release", b"k3j2h1"):
                assert text not in data, f"{file.name} holds text that nobody shared"
    print(f"{browser.browser_type.name}: {len(walk.seen)} states of adding and reading a project passed")


if __name__ == "__main__":
    output = Path(sys.argv[1])
    shutil.rmtree(output, ignore_errors=True)
    output.mkdir(parents=True)
    with sync_playwright() as playwright:
        for engine in sys.argv[2:] or ["chromium"]:
            browser = chromium(playwright) if engine == "chromium" else getattr(playwright, engine).launch()
            verify(browser, output)
            browser.close()
