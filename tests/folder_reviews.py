"""Review synthetic folders through the personal router and a recording picker."""

import json
import os
import shutil
import sqlite3
import subprocess
import sys
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import expect, sync_playwright

from browser import app


def other_origin(browser, url):
    other = browser.new_page()
    try:
        other.route("http://127.0.0.1:9000/", lambda route: route.fulfill(
            content_type="text/html", body="<title>Another local site</title>"
        ))
        other.goto("http://127.0.0.1:9000/")
        assert other.evaluate("""async url => {
            const requests = ["PUT", "POST", "DELETE"].map(method =>
                fetch(url + "api/folder", { method, headers: {
                    "Content-Type": "application/json", "X-NeedHound-Session": "unknown"
                }, body: "{}" })
            );
            requests.push(fetch(url + "folder"));
            return (await Promise.allSettled(requests)).every(r => r.status === "rejected");
        }""", url)
    finally:
        other.close()


def verify(browser, fixture, output, width, height):
    with TemporaryDirectory() as home:
        base = Path(home).resolve()
        project = base / "Demo project"
        log = base / "dialogs"

        def launch():
            return app(browser, home, width, height, fixture=fixture, personal=True)

        def links():
            with closing(sqlite3.connect(base / ".needhound" / "needhound.sqlite3")) as db:
                return db.execute("SELECT root, files FROM local_links").fetchall()

        def shot(name):
            assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
            page.screenshot(path=output / f"{name}-{width}.png")

        with launch() as (page, url):
            unexpected = []
            page.on("request", lambda request: unexpected.append(request.method)
                    if any(s in request.url for s in ("/agent", "/share", "/schedule", "/api/public")) else None)
            page.goto(url)
            page.get_by_role("button", name="Review folder").click()
            expect(page.locator("#pick-folder")).to_be_visible()
            expect(page.locator('input:not([type="checkbox"]):visible')).to_have_count(0)
            other_origin(browser, url)
            assert not log.exists()
            shot("choose")
            page.locator("#pick-folder").click()
            expect(page.locator("#status")).to_contain_text("Canceled")
            assert log.read_text().splitlines() == ["opened"] and not links()
            project.mkdir()
            (project / "README.md").write_text("Testing private-marker")
            (project / "package.json").write_text('{"scripts":{"test":"touch ran"}}')
            (project / ".gitignore").write_text("package.json\n")
            (project / ".env").write_text("private-marker")
            (project / "Cargo.toml").symlink_to(project / ".env")
            page.locator("#pick-folder").click()
            expect(page.locator("#root")).to_have_text(str(project))
            expect(page.locator("#approve")).to_be_disabled()
            expect(page.locator('input[value="Cargo.toml"]')).to_be_disabled()
            expect(page.locator("#rule-names")).to_have_text(".gitignore")
            page.locator("#cancel").click()
            expect(page.locator("#pick-folder")).to_be_visible()
            assert not links()
            page.locator("#pick-folder").click()
            page.locator('input[value="README.md"]').check()
            (project / "README.md").write_text("Testing Usage private-marker")
            page.locator("#approve").click()
            expect(page.locator("#status")).to_contain_text("choose it again")
            assert not links()
            page.locator("#public-folder").click()
            page.locator("#pick-folder").click()
            for name in ("README.md", "package.json"):
                page.locator(f'input[value="{name}"]').check()
            shot("scope")
            page.locator("#approve").click()
            expect(page.locator("#facts")).to_contain_text("Usage, Testing")
            expect(page.locator("#skipped")).to_contain_text("package.json: ignored")
            expect(page.locator("#draft")).not_to_be_editable()
            expect(page.locator("#codex, #settings")).to_have_count(0)
            expect(page.locator("#project-schedule")).to_have_text("Set up Review first")
            assert "private-marker" not in page.locator("body").inner_text()
            assert not (project / "ran").exists() and not (base / "ran").exists()
            assert links() == [(str(project), '["README.md"]')]
            shot("summary")
            page.locator("#return-home").click()
            page.locator("#projects").click()
            expect(page.locator("#ideas")).to_contain_text("Demo project")
            assert not unexpected
        with launch() as (page, url):
            page.goto(url + "folder")
            expect(page.locator("#pick-folder")).to_be_visible()
            expect(page.locator("#workspace")).to_be_hidden()
            assert len(log.read_text().splitlines()) == 4 and not (base / "requests").exists()
        print(f"{width}x{height}: trusted selection, cancel, changed scope, summary and restart passed")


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
        browser.close()
