"""Exercise Review first schedules in the personal browser session with synthetic sources and folders."""

import json
import os
import re
import shutil
import sqlite3
import subprocess
import sys
import time
from contextlib import closing, contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import expect, sync_playwright

TOPIC = "webhook retries"


@contextmanager
def launch(browser, fixture, home, width, height):
    server = subprocess.Popen(
        [fixture, "--ignored", "--exact", "web::tests::background::serve_fixture", "--nocapture"],
        env={"HOME": str(home), "NEEDHOUND_BROWSER_FIXTURE": "schedules"},
        cwd=home, stdout=subprocess.PIPE, text=True,
    )
    pages = []
    errors = []
    try:
        for line in server.stdout:
            if match := re.search(r"http://127\.0\.0\.1:\d+/", line):
                break
        else:
            raise RuntimeError("The service did not start")
        url = match.group()

        def page():
            tab = browser.new_page(viewport={"width": width, "height": height})
            tab.route("**/*", lambda route: route.continue_() if route.request.url.startswith(url)
                      else (errors.append("Unexpected network request"), route.abort()))
            tab.on("pageerror", errors.append)
            pages.append(tab)
            return tab

        yield page, url
        assert not errors, errors
    finally:
        for tab in pages:
            tab.close()
        server.terminate()
        server.wait(timeout=5)


def folders(browser, fixture, output, width, height):
    with TemporaryDirectory() as directory:
        home = Path(directory).resolve()
        project = home / "Demo project"
        project.mkdir()
        (project / "README.md").write_text("Testing private-marker")
        (project / "package.json").write_text("{}")
        (project / ".gitignore").write_text("Cargo.toml\n")

        def shot(page, name):
            assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
            page.screenshot(path=output / f"{name}-{width}.png")

        def advance():
            with closing(sqlite3.connect(home / ".needhound" / "needhound.sqlite3")) as db:
                [(due,)] = db.execute("SELECT due FROM schedules WHERE hours IS NOT NULL")
            (home / "offset").write_text(str(due - int(time.time()) + 1))

        def wait(page, text):
            for _ in range(40):
                page.locator("#refresh").click()
                expect(page.locator("#refresh")).to_be_enabled()
                if text in page.locator("main").inner_text():
                    return
                time.sleep(0.5)
            raise AssertionError(f"Timed out waiting for {text}")

        def read(page):
            page.goto(page.url.split("/schedule")[0] + "/folder")
            page.locator("#pick-folder").click()
            page.locator('input[value="README.md"]').check()
            page.locator("#approve").click()
            page.locator("#project-schedule").click()
            expect(page.locator("#schedule-title")).to_have_text("Folder schedule")

        def enable(page):
            page.locator("#hours").select_option("6")
            page.locator("#schedule-next").click()
            expect(page.locator("#review-sources")).to_contain_text(str(project))
            expect(page.locator("#review-sources")).to_contain_text("Files: README.md")
            expect(page.locator("#review-sources")).to_contain_text("ignore rules in .gitignore")
            expect(page.locator("#review-network")).to_be_hidden()

        with launch(browser, fixture, home, width, height) as (tab, url):
            page = tab()
            page.goto(url + "schedule")
            read(page)
            enable(page)
            shot(page, "folder-schedule-review")
            page.locator("#schedule-next").click()
            expect(page.locator("#schedule-state")).to_contain_text("Review first · Every 6 hours · Next slot")
            page.locator("#exit-schedule").click()
            expect(page.locator("#runner-state")).to_have_text("Runner off")
            page.locator("#runner-switch").click()
            expect(page.locator("#runner-state")).to_contain_text("Runner on since")
            (project / "README.md").write_text("Deployment private-marker")
            advance()
            wait(page, "Ready to review (1)")
            page.locator("#ready-list button").click()
            expect(page.locator("#draft-count")).to_contain_text(str(project))
            expect(page.locator("#draft-reports")).to_contain_text("Deployment")
            page.locator("#schedule-next").click()
            expect(page.locator("#summary-facts")).to_contain_text("Deployment")
            page.locator("#schedule-back").click()
            (project / ".gitignore").write_text("package.json\n")
            advance()
            wait(page, "Paused. The folder, approved files or ignore rules changed. Review the folder again")
            shot(page, "folder-paused")
            page.locator("#targets button").click()
            expect(page.locator("#schedule-help")).to_contain_text("Choose it again in Local folder")
            expect(page.locator("#schedule-next")).to_be_hidden()
            page.locator("#exit-schedule").click()
            (home / "offset").unlink()
            read(page)
            enable(page)
            page.locator("#schedule-next").click()
            expect(page.locator("#schedule-state")).to_contain_text("Review first · Every 6 hours")
            assert "private-marker" not in page.content()
        with launch(browser, fixture, home, width, height) as (tab, url):
            page = tab()
            page.goto(url + "schedule")
            expect(page.locator("#runner-state")).to_have_text("Runner off")
            page.locator("#targets button").click()
            expect(page.locator("#schedule-help")).to_contain_text("Choose it again in Local folder")
            expect(page.locator("#schedule-next")).to_be_hidden()
        assert not (home / "requests").exists()
    print(f"{width}x{height}: folder approval, scheduled read, pause on changed rules and restart passed")


def verify(browser, fixture, output, width, height):
    with TemporaryDirectory() as directory:
        home = Path(directory).resolve()
        log = home / "requests"

        def calls():
            return log.read_text().splitlines() if log.exists() else []

        def shot(page, name):
            assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
            page.screenshot(path=output / f"{name}-{width}.png")

        def due():
            with closing(sqlite3.connect(home / ".needhound" / "needhound.sqlite3")) as db:
                return [row[0] for row in db.execute("SELECT due FROM schedules WHERE hours IS NOT NULL")]

        with launch(browser, fixture, home, width, height) as (tab, url):
            page = tab()
            page.goto(url + "schedule")
            expect(page.locator("#runner-state")).to_have_text("Runner off")
            expect(page.locator("#runner-switch")).to_have_text("Start runner")
            expect(page.locator("#targets")).to_contain_text("No targets yet")
            page.locator("#public-discover").click()
            page.locator("#topic").fill(TOPIC)
            page.locator("form button").click()
            page.locator("#approve").click()
            expect(page.locator(".lead")).to_have_count(5)
            assert len(calls()) == 13
            expect(page.locator("#topic-schedule")).to_have_text("Manual")
            page.locator("#topic-schedule").click()
            expect(page.locator("#schedule-title")).to_have_text("Discover schedule")
            expect(page.locator("#schedule-state")).to_have_text("Manual · No recurring collection")
            page.locator("#hours").select_option("6")
            page.locator("#schedule-next").click()
            expect(page.locator("#first-run")).to_contain_text("Every 6 hours · First slot")
            expect(page.locator("#review-sources code")).to_contain_text('"webhook retries" is:issue is:open')
            shot(page, "schedule-review")
            page.locator("#schedule-next").click()
            expect(page.locator("#schedule-state")).to_contain_text("Review first · Every 6 hours · Next slot")
            page.locator("#schedule-back").click()
            page.locator("#public-github").click()
            page.locator("#name").fill("example/tide")
            page.locator("#choose-repository .primary").click()
            page.locator("#approve").click()
            page.locator('input[value="README.md"]').check()
            page.locator("#approve").click()
            expect(page.locator("#facts")).to_contain_text("CI, cache")
            assert len(calls()) == 17
            expect(page.locator("#project-schedule")).to_have_text("Set up Review first")
            page.locator("#project-schedule").click()
            expect(page.locator("#schedule-title")).to_have_text("Repository schedule")
            page.locator("#hours").select_option("6")
            page.locator("#schedule-next").click()
            expect(page.locator("#review-sources")).to_contain_text("Example/tide")
            expect(page.locator("#review-sources")).to_contain_text("Files: README.md")
            page.locator("#schedule-next").click()
            expect(page.locator("#schedule-state")).to_contain_text("Review first · Every 6 hours")
            page.locator("#exit-schedule").click()
            expect(page.locator("#targets .target")).to_have_count(2)
            expect(page.locator("#targets .mode")).to_have_text(["Review first · Every 6 hours"] * 2)
            assert len(calls()) == 17
            shot(page, "schedule")

            page.locator("#runner-switch").click()
            expect(page.locator("#runner-state")).to_contain_text("Runner on since")
            (home / "scheduled").write_text("")
            (home / "offset").write_text(str(max(due()) - int(time.time()) + 1))
            for _ in range(40):
                page.locator("#refresh").click()
                if page.locator("#ready-list .target").count() == 2:
                    break
                time.sleep(0.5)
            expect(page.locator("#ready-title")).to_have_text("Ready to review (2)")
            assert len(calls()) == 34, len(calls())
            page.locator("#runner-switch").click()
            expect(page.locator("#runner-state")).to_have_text("Runner off")
            shot(page, "ready")

            other = tab()
            other.goto(url + "schedule")
            discover = '#ready-list [data-target="discover:webhook retries"] button'
            page.locator(discover).click()
            expect(page.locator("#draft-reports")).to_contain_text("still fail")
            other.locator(discover).click()
            expect(other.locator("#schedule-next")).to_have_text("Keep in Discover")
            page.locator("#schedule-next").click()
            expect(page.locator("#schedule-error")).to_contain_text("changed in another tab")
            page.locator("#schedule-back").click()
            other.locator("#schedule-next").click()
            expect(other.locator("#status")).to_have_text("Kept in Discover as the new complete search.")
            other.close()
            pages_left = page.locator("#ready-list .target")
            page.locator("#refresh").click()
            expect(pages_left).to_have_count(1)
            page.locator("#ready-list .target button").click()
            expect(page.locator("#draft-reports")).to_contain_text("Deployment")
            shot(page, "inspect")
            page.locator("#schedule-next").click()
            expect(page.locator("#summary-state")).to_contain_text("Read at commit " + "3" * 40)
            expect(page.locator("#summary-facts")).to_contain_text("Deployment")
            shot(page, "summary")
            page.locator("#schedule-back").click()
            expect(page.locator("#ready")).to_be_hidden()
            page.locator('#targets [data-target="discover:webhook retries"] button').click()
            page.locator("#stop-schedule").click()
            expect(page.locator("#schedule-state")).to_have_text("Manual · No recurring collection")
            page.locator("#exit-schedule").click()
            assert len(calls()) == 34
        with launch(browser, fixture, home, width, height) as (tab, url):
            page = tab()
            page.goto(url + "schedule")
            expect(page.locator("#runner-state")).to_have_text("Runner off")
            repository = page.locator('#targets .target:has-text("Example/tide")')
            expect(repository.locator(".mode")).to_have_text("Review first · Every 6 hours")
            repository.locator("button").click()
            expect(page.locator("#schedule-help")).to_contain_text("Read it in GitHub in this launch")
            expect(page.locator("#schedule-next")).to_be_hidden()
            page.locator("#stop-schedule").click()
            expect(page.locator("#schedule-state")).to_have_text("Manual · No recurring collection")
            page.locator("#exit-schedule").click()
            page.locator("#return-home").click()
            expect(page).to_have_url(url)
            time.sleep(1)
            assert len(calls()) == 34
    print(f"{width}x{height}: offers, runner switch, pending reviews, stale tab and restart passed")


if __name__ == "__main__":
    output = Path(sys.argv[1])
    output.mkdir(parents=True, exist_ok=True)
    artifacts = subprocess.check_output(
        ["cargo", "+stable", "test", "--locked", "--bin", "needhound", "--no-run", "--message-format=json"],
        text=True,
    )
    [fixture] = [a["executable"] for a in map(json.loads, artifacts.splitlines()) if a.get("executable")]
    with sync_playwright() as playwright:
        chromium = os.environ.get("NEEDHOUND_TEST_CHROMIUM") or shutil.which("chromium")
        browser = playwright.chromium.launch(executable_path=chromium)
        for size in [(1440, 900), (1024, 768)]:
            verify(browser, fixture, output, *size)
            folders(browser, fixture, output, *size)
        browser.close()
