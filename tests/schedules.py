"""Set schedules in the app, let the runner read synthetic sources and folders, then review the results."""

import re
import sqlite3
import sys
import time
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import expect, sync_playwright

from fixture import SIZES, chromium, fits, fixture, tab

TOPIC = "webhook retries"


class App:
    """The steps that both checks repeat, on one page."""

    def __init__(self, page, url, home, output, width):
        self.page, self.url, self.home, self.output, self.width = page, url, home, output, width
        self.main = page.locator("main")

    def button(self, name):
        return self.page.get_by_role("button", name=name, exact=True)

    def title(self, name):
        return self.page.get_by_role("heading", level=1, name=name)

    def plan(self, name):
        return self.page.locator(".plan:not(.plan-head)").filter(has=self.page.get_by_role("link", name=name, exact=True))

    def shot(self, name):
        fits(self.page)
        self.page.screenshot(path=self.output / f"{name}-{self.width}.png")

    def open(self, address):
        self.page.goto(self.url + address)

    def read_folder(self, project):
        self.open("/add/folder")
        self.page.get_by_label("Or type its full path").fill(str(project))
        self.button("Use this path").click()
        self.page.get_by_label("README.md").check()
        self.page.get_by_role("button", name=re.compile("^(Link and read|Read)$")).click()
        expect(self.title("found in")).to_be_visible()

    def search(self):
        self.open("/discover")
        self.page.get_by_label("Topic").fill(TOPIC)
        self.button("Review the search").click()
        self.button("Search once").click()
        expect(self.page.locator(".tip")).to_have_count(5)

    def read_repository(self):
        self.open("/add/github")
        self.page.get_by_label("Public repository", exact=True).fill("example/tide")
        self.button("Continue").click()
        self.button("Check repository").click()
        self.page.get_by_label("README.md").check()
        self.button("Link and read").click()
        expect(self.title("found in")).to_be_visible()

    def schedule(self, name, *scope):
        """Set every 6 hours, after the exact scope is on screen. A read offers the schedule itself."""
        offered = self.page.get_by_role("link", name="Set a schedule", exact=True)
        if name == TOPIC or not offered.count():
            self.open("/schedule")
            offered = self.plan(name).get_by_role("link", name="Set up", exact=True)
        offered.click()
        self.page.get_by_role("radio", name="Every 6 hours").click()
        expect(self.page.get_by_role("radio", name="Every 6 hours")).to_be_checked()
        for text in (*scope, "First read: "):
            expect(self.main).to_contain_text(text)
        self.shot(f"set-{'topic' if name == TOPIC else 'project'}")
        self.button("Set the schedule").click()
        expect(self.title("The schedule is set")).to_be_visible()

    def switch(self, on):
        runner = self.page.get_by_role("switch")
        expect(runner).to_be_checked(checked=not on)
        runner.click()
        # The box changes at once. The text changes when NeedHound has answered.
        answered = expect(self.page.locator(".runner"))
        (answered.not_to_contain_text if on else answered.to_contain_text)("Schedules are off")
        expect(runner).to_be_checked(checked=on)

    def advance(self):
        with closing(sqlite3.connect(self.home / ".needhound" / "needhound.sqlite3")) as db:
            due = [row[0] for row in db.execute("SELECT due FROM schedules WHERE hours IS NOT NULL")]
        (self.home / "offset").write_text(str(max(due) - int(time.time()) + 1))

    def wait(self, name, text):
        """The page asks again by itself while schedules run, so nothing is reloaded here."""
        expect(self.plan(name)).to_contain_text(text, timeout=30000)


def folders(browser, output, size):
    with TemporaryDirectory() as directory:
        home = Path(directory).resolve()
        project = home / "Demo project"
        project.mkdir()
        (project / "README.md").write_text("Testing private-marker")
        (project / "package.json").write_text("{}")
        (project / ".gitignore").write_text("Cargo.toml\n")
        scope = str(project), "README.md", ".gitignore", "No service is contacted"

        with fixture(home) as url, tab(browser, url, size) as page:
            app = App(page, url, home, output, size[0])
            app.read_folder(project)
            app.schedule("Demo project", *scope)
            app.open("/schedule")
            app.switch(True)
            (project / "README.md").write_text("Deployment private-marker")
            app.advance()
            app.wait("Demo project", "Ready to review")
            app.plan("Demo project").get_by_role("link", name="Review", exact=True).click()
            expect(app.title("Demo project has new text to review")).to_be_visible()
            expect(app.main).to_contain_text(str(project))
            expect(app.main).not_to_contain_text("private-marker")
            app.shot("review-folder")
            app.button("Discard").click()
            expect(app.title("The scheduled read was discarded")).to_be_visible()

            (project / ".gitignore").write_text("package.json\n")
            app.open("/schedule")
            app.advance()
            app.wait("Demo project", "The folder, approved files or ignore rules changed")
            app.shot("paused")
            (home / "offset").unlink()
            app.read_folder(project)
            app.schedule("Demo project", *scope)
            assert "private-marker" not in page.content()
        with fixture(home) as url, tab(browser, url, size) as page:
            app = App(page, url, home, output, size[0])
            app.open("/schedule")
            expect(page.get_by_role("switch")).not_to_be_checked()
            app.plan("Demo project").get_by_role("link", name="Change", exact=True).click()
            expect(app.title("Read Demo project once first")).to_be_visible()
            expect(page.get_by_role("button", name="Set the schedule")).to_have_count(0)
        assert not (home / "requests").exists()
    print(f"{size[0]}x{size[1]}: folder schedule, discard, pause on changed rules and restart passed")


def sources(browser, output, size):
    with TemporaryDirectory() as directory:
        home = Path(directory).resolve()
        log = home / "requests"

        def calls():
            return len(log.read_text().splitlines()) if log.exists() else 0

        with fixture(home) as url, tab(browser, url, size) as page:
            app = App(page, url, home, output, size[0])
            app.open("/schedule")
            expect(app.main).to_contain_text("Nothing to schedule yet")
            expect(page.get_by_role("switch")).not_to_be_checked()
            app.search()
            app.read_repository()
            assert calls() == 17
            app.schedule(TOPIC, '"webhook retries" is:issue is:open', "never receives the topic")
            app.schedule("Example/tide", "README.md", "GitHub")
            app.open("/schedule")
            expect(app.main).to_contain_text("2 schedules are set, but nothing will run until you turn this on")
            app.shot("schedule")
            assert calls() == 17

            app.switch(True)
            (home / "mode").write_text("updated")
            (home / "commit").write_text("changed")
            app.advance()
            for name in (TOPIC, "Example/tide"):
                app.wait(name, "Ready to review")
            assert calls() == 34, calls()
            app.switch(False)
            app.shot("ready")

            with tab(browser, url, size) as second:
                other = App(second, url, home, output, size[0])
                for one in (app, other):
                    one.open(f"/schedule/discover/{TOPIC}")
                    expect(one.title("New reports for")).to_be_visible()
                    expect(one.main).to_contain_text("still fail")
                app.button("Keep in Discover").click()
                expect(page.get_by_text("result changed in another window")).to_be_visible()
                other.button("Keep in Discover").click()
                expect(second.locator(".tip")).to_have_count(5)
                expect(other.main).to_contain_text("still fail")
            app.open("/schedule")
            expect(app.plan(TOPIC)).not_to_contain_text("Ready to review")
            app.plan("Example/tide").get_by_role("link", name="Review", exact=True).click()
            expect(app.main).to_contain_text("3" * 7)
            app.shot("review-repository")
            app.button("Read and review").click()
            expect(page).to_have_url(re.compile("/projects/"))
            app.open("/schedule")
            expect(app.plan("Example/tide")).not_to_contain_text("Ready to review")
            page.get_by_role("button", name=f"Turn off the schedule for {TOPIC}").click()
            expect(app.plan(TOPIC)).to_contain_text("Only when you ask")
            assert calls() == 34
        with fixture(home) as url, tab(browser, url, size) as page:
            app = App(page, url, home, output, size[0])
            app.open("/schedule")
            expect(page.get_by_role("switch")).not_to_be_checked()
            expect(app.plan("Example/tide")).to_contain_text("Every 6 hours")
            time.sleep(1)
            assert calls() == 34
    print(f"{size[0]}x{size[1]}: scopes, runner switch, pending reviews, second window and restart passed")


if __name__ == "__main__":
    output = Path(sys.argv[1])
    output.mkdir(parents=True, exist_ok=True)
    with sync_playwright() as playwright:
        browser = chromium(playwright)
        for size in SIZES[1:]:
            folders(browser, output, size)
            sources(browser, output, size)
        browser.close()
