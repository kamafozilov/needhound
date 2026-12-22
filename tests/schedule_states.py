"""Walk through every state of the Schedule and Activity screens on the real server: S40 to S43 and S70.

  python3 tests/schedule_states.py OUTPUT                    in Chromium
  python3 tests/schedule_states.py OUTPUT firefox webkit     in other browsers

Each state is audited at three sizes in both themes. In Chromium and Firefox, a picture of each one goes to OUTPUT.
"""

import fcntl
import hashlib
import re
import sqlite3
import sys
import time
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import expect, sync_playwright

from agent import Agent, App
from audit import audit
from fixture import SIZES, chromium, fixture, tab

TOPIC = "webhook retries"
TIDE = "Example/tide"
FOLDER = "Buyurtmalarni oʻz vaqtida yetkazib berish va mijozlarga xabar yuborish xizmati. Учёт заказов и доставки по всем складам"
HOUR = 3600


class Walk:
    def __init__(self, page, url, home, output):
        self.page, self.url, self.home, self.output = page, url, home, output
        self.main = page.locator("main")
        self.library = home / ".needhound/needhound.sqlite3"

    # Pressing and reading

    def open(self, address):
        self.page.goto(self.url + address)
        self.page.locator("#main[data-ready]").wait_for()

    def press(self, name):
        self.page.get_by_role("button", name=name, exact=True).click()

    def see(self, *texts):
        for text in texts:
            expect(self.main).to_contain_text(text, timeout=20000)

    def title(self, name):
        expect(self.page.get_by_role("heading", level=1, name=name)).to_be_visible(timeout=20000)

    def plan(self, name):
        return self.page.locator(".plan:not(.plan-head)").filter(has=self.page.get_by_role("link", name=name, exact=True))

    def switch(self, on):
        runner = self.page.get_by_role("switch")
        expect(runner).to_be_checked(checked=not on)
        runner.click()
        expect(self.page.locator(".top .live")).to_have_count(1 if on else 0)
        expect(runner).to_be_checked(checked=on)

    def state(self, name, *texts):
        """Check one numbered state at every size and in both themes."""
        self.see(*texts)
        for width, height in SIZES[1:]:
            self.page.set_viewport_size({"width": width, "height": height})
            for theme in ("light", "dark"):
                self.page.emulate_media(color_scheme=theme, reduced_motion="reduce")
                # In WebKit, Playwright adds a style for each picture, and the page policy refuses it.
                if self.page.context.browser.browser_type.name != "webkit":
                    self.page.screenshot(path=self.output / f"{name}-{width}-{theme}.png", full_page=width == 720)
                audit(self.page)
        self.page.set_viewport_size({"width": 1440, "height": 900})
        self.page.emulate_media(color_scheme="light")

    # The world outside

    def write(self, name, text):
        (self.home / name).write_text(text)

    def sql(self, text, *values):
        with closing(sqlite3.connect(self.library, timeout=10)) as db, db:
            return db.execute(text, values).fetchall()

    def ahead(self):
        offset = self.home / "offset"
        return int(offset.read_text()) if offset.exists() else 0

    def later(self, seconds):
        self.write("offset", str(self.ahead() + seconds))
        time.sleep(0.2)

    def slot(self, late=1):
        """Move the clock to the next planned read of every schedule."""
        self.sql("UPDATE schedules SET due=? WHERE hours IS NOT NULL", int(time.time()) + self.ahead() + HOUR)
        self.later(HOUR + late)

    # The steps before a schedule

    def search(self):
        self.open("/discover")
        self.page.get_by_label("Topic").fill(TOPIC)
        self.press("Review the search")
        self.press("Search once")
        expect(self.page.locator(".tip")).to_have_count(5, timeout=20000)

    def read_folder(self, *files):
        self.open("/add/folder")
        self.page.get_by_label("Or type its full path").fill(str(self.home / FOLDER))
        self.press("Use this path")
        for file in files:
            self.page.get_by_label(file).check()
        self.page.get_by_role("button", name=re.compile("^(Link and read|Read)$")).click()
        self.title("found in")

    def read_repository(self):
        self.open("/add/github")
        self.page.get_by_label("Public repository", exact=True).fill("example/tide")
        self.press("Continue")
        self.press("Check repository")
        self.page.get_by_label("README.md").check()
        self.page.get_by_role("button", name=re.compile("^(Link and read|Read)$")).click()
        self.title("found in")

    def set_up(self, name, link="Set up"):
        self.open("/schedule")
        self.plan(name).get_by_role("link", name=link, exact=True).click()
        self.see("First read")
        expect(self.main).not_to_contain_text("Preparing")

    def set(self):
        self.press("Set the schedule")
        self.title("The schedule is set")

    def requests(self):
        log = self.home / "requests"
        return len(log.read_text().splitlines()) if log.exists() else 0


def first_day(walk):
    """An empty library, the first schedules, a slot with nothing new and one with news."""
    page = walk.page
    walk.open("/activity")
    walk.state("S70.2", "No activity yet")
    walk.open("/schedule")
    walk.state("S40.1", "Nothing to schedule yet", "Schedules are off")

    walk.read_folder("README.md", "package.json")
    walk.search()
    walk.read_repository()
    walk.open("/schedule")
    walk.state("S40.2", "No project or topic has a schedule", "Only when you ask", "No schedule")
    walk.switch(True)
    walk.state("S40.5", "Schedules are on, but none is set", "Nothing is read until then")
    walk.switch(False)

    sent = walk.requests()
    walk.set_up(TOPIC)
    walk.state("S41.1c", "is:issue is:open", "It never receives the topic", "Both services see it", "First read: ")
    walk.later(301)
    walk.press("Set the schedule")
    walk.state("S41.4", "This review expired. Nothing was turned on.")
    walk.press("Prepare it again")
    walk.see("First read: ")
    expect(walk.main).not_to_contain_text("preparing")
    walk.set()
    walk.state("S41.5", "It starts when schedules are on", "Turn schedules on")
    walk.set_up(TIDE)
    walk.state("S41.1b", "42, main", "README.md", "It sees your IP address and the repository name")
    walk.set()
    walk.set_up(FOLDER)
    walk.state("S41.1a", str(walk.home / FOLDER), "README.md, package.json", ".gitignore",
               "with edits that are not in Git yet", "No service is contacted", "Nothing is shared with an agent")
    walk.page.get_by_role("radio", name="Every 7 days").click()
    walk.set()
    walk.see("Every 7 days")
    walk.set_up(FOLDER, "Change")
    walk.state("S41.2", "This replaces the schedule you have now", "Now: every 7 days")
    walk.page.get_by_role("radio", name="Every 6 hours").click()
    expect(walk.main).not_to_contain_text("preparing")
    walk.press("Replace the schedule")
    walk.title("The schedule is set")
    walk.open("/schedule")
    walk.state("S40.3", "3 schedules are set, but nothing will run until you turn this on", "when schedules run")
    assert walk.requests() == sent, "A schedule contacted a service before it was turned on"

    walk.switch(True)
    walk.state("S40.4", "Schedules are running", "Not run yet")
    walk.slot()
    for name in (TOPIC, TIDE, FOLDER):
        expect(walk.plan(name)).to_contain_text("Nothing new", timeout=30000)
    walk.state("S40.10")

    # The rows keep their places while results arrive, so a press never lands on another row.
    names = page.locator(".plan-link").all_inner_texts()
    walk.write("mode", "updated")
    walk.write("commit", "changed")
    (walk.home / FOLDER / "README.md").write_text("Deployment and Docker. Yetkazib berish kechikdi. Доставка опоздала.")
    walk.slot()
    for name in (TOPIC, TIDE, FOLDER):
        expect(walk.plan(name)).to_contain_text("Ready to review", timeout=30000)
    assert page.locator(".plan-link").all_inner_texts() == names
    walk.switch(False)
    walk.open("/schedule")
    walk.state("S40.12", "Ready to review", "next after you review it")


def decisions(walk, second):
    """What the schedule found, kept or discarded, also from two windows and after it is off."""
    page, project = walk.page, walk.plan(FOLDER)
    walk.open(f"/schedule/discover/{TOPIC}")
    walk.title("New reports for")
    walk.state("S42.1", "still fail", "You have 6 of them already", "Nothing is shared")
    second.open("/schedule")
    second.press(f"Turn off the schedule for {TOPIC}")
    walk.press("Keep in Discover")
    walk.state("S42.4", "This result changed in another window. Nothing was kept or discarded.")
    walk.press("Look again")
    walk.state("S42.5", "This schedule is off now. The result it left still waits for you.")
    walk.press("Discard")
    walk.state("S42.3", "The same reports will not come back.")
    expect(walk.main).not_to_contain_text("The schedule goes on")

    walk.open("/schedule")
    walk.plan(TIDE).get_by_role("link", name="Review", exact=True).click()
    walk.state("S43.2", "1 item is new or changed", "3" * 7, TIDE)
    walk.sql("UPDATE schedules SET pending=json_remove(pending,'$.items','$.changed') WHERE target IN "
             "(SELECT id FROM projects WHERE name=?)", TIDE)
    walk.open("/schedule")
    walk.plan(TIDE).get_by_role("link", name="Review", exact=True).click()
    walk.state("S43.6", "It stored these facts, not the text", "README.md: word count")
    walk.press("Discard")
    walk.state("S43.5", "The scheduled read was discarded", "The schedule goes on")

    walk.open("/schedule")
    project.get_by_role("link", name="Review", exact=True).click()
    walk.state("S43.1", "1 item is new or changed", str(walk.home / FOLDER), "never the text")
    expect(walk.main).not_to_contain_text("Docker")
    walk.press("Read and review")
    expect(page).to_have_url(re.compile("/projects/"))
    walk.read_folder()

    walk.set_up(TOPIC)
    walk.set()
    walk.sql("UPDATE schedules SET dismissed='[]'")
    walk.press("Turn schedules on")
    walk.see("Schedules are running")
    walk.slot()
    walk.open("/schedule")
    expect(walk.plan(TOPIC)).to_contain_text("Ready to review", timeout=30000)
    walk.plan(TOPIC).get_by_role("link", name="Review", exact=True).click()
    walk.press("Keep in Discover")
    expect(page.locator("#notices")).to_contain_text("in this topic now")
    walk.state("S42.2", "still fail")


def trouble(walk):
    """Missed, busy, paused, failed and running, and the page that lists them all."""
    walk.open("/schedule")
    walk.slot(late=90)
    for name in (TOPIC, FOLDER):
        expect(walk.plan(name)).to_contain_text("Missed, not repeated", timeout=30000)
    [[project]] = walk.sql("SELECT id FROM projects WHERE name=?", FOLDER)
    with open(walk.home / f".needhound/project-{hashlib.sha256(project.encode()).hexdigest()}.lock", "a") as held:
        fcntl.flock(held, fcntl.LOCK_EX)
        walk.slot()
        expect(walk.plan(FOLDER)).to_contain_text("Skipped, it was busy", timeout=30000)
    walk.slot(late=90)
    expect(walk.plan(TOPIC)).to_contain_text("Missed, not repeated", timeout=30000)
    walk.state("S40.9", "Missed, not repeated")

    (walk.home / FOLDER / ".gitignore").write_text("package.json\n")
    walk.write("mode", "offline")
    walk.slot()
    expect(walk.plan(FOLDER)).to_contain_text("The folder, approved files or ignore rules changed", timeout=30000)
    expect(walk.plan(TOPIC)).to_contain_text("Ask HN could not be reached", timeout=30000)
    expect(walk.plan(FOLDER).get_by_role("link", name="Read again", exact=True)).to_be_visible()
    walk.state("S40.8", "Paused", "Off until you set it up again")
    walk.open(f"/activity?target={TOPIC}")
    walk.state("S70.5", "Failed.", "Ask HN could not be reached. The schedule is paused", "Open Schedule")

    # The known gap: one new read is enough to set the schedule again.
    (walk.home / FOLDER / ".gitignore").write_text("Cargo.toml\n")
    walk.read_folder()
    walk.open("/schedule")
    expect(walk.plan(FOLDER).get_by_role("link", name="Set up", exact=True)).to_be_visible()
    walk.state("S40.8b", "Paused")
    walk.set_up(FOLDER)
    walk.set()

    walk.open("/schedule")
    walk.sql("CREATE TRIGGER broken BEFORE UPDATE OF pending ON schedules BEGIN SELECT raise(ABORT, 'broken'); END")
    walk.slot()
    walk.state("S40.6", "Schedules stopped", "NeedHound could not read or write its library")
    expect(walk.page.get_by_role("switch")).not_to_be_checked()
    walk.sql("DROP TRIGGER broken")

    walk.write("mode", "interrupt")
    walk.set_up(TOPIC)
    walk.set()
    walk.open("/schedule")
    walk.switch(True)
    walk.slot()
    expect(walk.plan(TOPIC)).to_contain_text("Reading now", timeout=30000)
    walk.state("S40.11", "Reading now")
    walk.open("/activity")
    walk.state("S70.6", "Checking GitHub and Ask HN", "Scheduled search")


def after_restart(walk):
    sent = walk.requests()
    walk.write("mode", "updated")
    walk.open("/schedule")
    expect(walk.page.get_by_role("switch")).not_to_be_checked()
    expect(walk.plan(TOPIC)).to_contain_text("Did not finish")
    walk.sql("UPDATE schedules SET hours=NULL, due=NULL, scope=NULL, status=NULL, updated=NULL WHERE kind='project'")
    walk.open("/schedule")
    walk.state("S40.7", "Read it once first", "Read once")
    walk.plan(FOLDER).get_by_role("link", name="Read once", exact=True).click()
    [[project]] = walk.sql("SELECT id FROM projects WHERE name=?", FOLDER)
    walk.open(f"/schedule/project/{project}?set=1")
    walk.state("S41.3", "once first", "There is no such read for this project yet")
    walk.open("/activity")
    walk.state("S70.4", "Interrupted.", "NeedHound stopped before this finished", "Your check", "Read files")
    walk.state("S70.1")
    walk.open(f"/activity?target={project}")
    walk.state("S70.3b", "Last attempt", "Last complete result")
    expect(walk.main).not_to_contain_text("Scheduled search")
    walk.slot(late=5)
    time.sleep(1)
    assert walk.requests() == sent, "A schedule ran again after a restart"

    an_agent(walk, project)
    many(walk, project)
    walk.open("/activity?target=many5")
    walk.state("S70.3", "None yet", "NeedHound has no record for", "Show everything")
    walk.open("/activity?target=removed")
    walk.see("The project or topic was removed")


def an_agent(walk, project):
    """A real run shows in Activity while it works and after its result."""
    app = App(walk.home)
    app.url = walk.url
    app.session = walk.page.locator("meta[name=needhound-session]").get_attribute("content")
    offer = app.prepare(app.read(walk.home / FOLDER))
    with Agent(walk.home) as agent:
        app.share(offer)
        _, review = agent.read()
        walk.open("/activity")
        walk.state("S70.6b", "Claude Code is working", "bytes to Claude Code")
        answer = agent.submit(review, {"kind": "insufficient_evidence", "reason": "The files are short."})
        assert answer == ('{"accepted":true}', True), answer
    walk.open(f"/activity?target={project}")
    walk.state("S70.1b", "Agent run", "Not enough evidence", "bytes to Claude Code")


def many(walk, project):
    """300 lines and 40 projects. New lines wait for a press, and older ones follow where the list ended."""
    page, now = walk.page, int(time.time())
    for index in range(38):
        walk.sql("INSERT INTO projects VALUES (?, 'personal', ?)", f"many{index}", f"{index} {FOLDER[:index * 3]}")
    with closing(sqlite3.connect(walk.library, timeout=10)) as db, db:
        db.executemany("INSERT INTO events (kind, target_kind, target, started, ended, outcome, text) "
                       "VALUES ('read', 'project', ?, ?, ?, 'done', ?)",
                       [(project, now - index * 7000, now - index * 7000, f"Read number {index}") for index in range(300)])
    walk.open(f"/activity?target={project}")
    lines = page.locator(".activity .entry")
    expect(lines).to_have_count(30)
    walk.state("S70.many")
    while page.get_by_role("button", name="Show older activity").count():
        before = lines.count()
        walk.press("Show older activity")
        expect(lines).not_to_have_count(before)
    texts = [text for text in page.locator(".activity .entry-name").all_inner_texts() if "Read number" in text]
    assert len(texts) == len(set(texts)) == 300, len(texts)

    first = lines.first.inner_text()
    walk.sql("INSERT INTO events (kind, target_kind, target, started) VALUES ('read', 'project', ?, ?)",
             project, now + 10 * 86400)
    page.evaluate("dispatchEvent(new Event('focus'))")
    expect(page.get_by_role("button", name="Show new activity")).to_be_visible()
    assert lines.first.inner_text() == first, "A new line moved the others"
    walk.press("Show new activity")
    expect(lines.first).to_contain_text("Reading the files you chose")


def walk_all(browser, output):
    output.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory() as directory:
        home = Path(directory).resolve()
        project = home / FOLDER
        project.mkdir()
        (project / "README.md").write_text("Testing the CI cache")
        (project / "package.json").write_text('{"scripts": {"test": "vitest"}}')
        (project / ".gitignore").write_text("Cargo.toml\n")
        with fixture(home) as url, tab(browser, url) as page, tab(browser, url) as other:
            walk = Walk(page, url, home, output)
            first_day(walk)
            decisions(walk, Walk(other, url, home, output))
            trouble(walk)
        with fixture(home) as url, tab(browser, url) as page:
            after_restart(Walk(page, url, home, output))


if __name__ == "__main__":
    output, engines = Path(sys.argv[1]), sys.argv[2:] or ["chromium"]
    with sync_playwright() as playwright:
        for engine in engines:
            browser = chromium(playwright) if engine == "chromium" else getattr(playwright, engine).launch()
            walk_all(browser, output / engine)
            browser.close()
            print(f"{engine}: S40 to S43 and S70 passed at three sizes in both themes")
