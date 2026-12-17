"""Exercise the personal web router with synthetic source responses only."""

import json
import os
import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import expect, sync_playwright

from browser import app


def verify(browser, fixture, output, width, height):
    with TemporaryDirectory() as home:
        log = Path(home) / "requests"

        def calls():
            return log.read_text().splitlines() if log.exists() else []

        def launch(mode):
            return app(browser, home, width, height, fixture=fixture, discover=mode, personal=True)

        def shot(name):
            assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
            page.screenshot(path=output / f"{name}-{width}.png")

        with launch("complete") as (page, url):
            unexpected = []
            page.on("request", lambda r: unexpected.append(r.method)
                    if any(s in r.url for s in ("/agent", "/share", "/schedule", "/project")) else None)
            page.goto(url)
            expect(page.locator("#start")).to_be_visible()
            shot("home")
            page.locator("#public-github").click()
            expect(page.locator("#repositories")).to_contain_text("Example/tide")
            page.get_by_role("button", name="Saved results (1)").click()
            expect(page.locator("#trigger")).to_contain_text("No measurements")
            expect(page.locator("#export")).to_have_count(0)
            page.locator("#history button").click()
            page.locator("#public-github").click()
            page.locator("#name").fill("https://github.com/example/tide?token=x")
            page.locator("#choose-repository .primary").click()
            expect(page.locator("#status")).to_contain_text("without extra paths")
            page.locator("#name").fill("https://github.com/example/tide")
            page.locator("#choose-repository .primary").click()
            expect(page.locator("#selection")).to_contain_text("example/tide")
            page.locator("#cancel").click()
            page.get_by_role("button", name="Review again").click()
            expect(page.locator("#approve")).to_have_text("Check repository")
            assert not calls()
            page.locator("#approve").click()
            expect(page.locator("#revision")).to_contain_text("1" * 40)
            expect(page.locator("#approve")).to_be_disabled()
            expect(page.locator('input[value="package.json"]')).to_be_disabled()
            page.locator('input[value="README.md"]').check()
            shot("github")
            assert len(calls()) == 3
            page.locator("#approve").click()
            expect(page.locator("#facts")).to_contain_text("CI, cache")
            expect(page.locator("#skipped")).to_contain_text("Cargo.toml: not selected")
            expect(page.locator("#draft")).not_to_be_editable()
            expect(page.locator("#open-record")).to_be_visible()
            expect(page.locator("#codex, #settings")).to_have_count(0)
            shot("summary")
            page.locator("#open-record").click()
            expect(page.locator("#provenance")).to_contain_text("a" * 40)
            expect(page.locator("#trigger")).to_contain_text("No measurements")
            assert len(calls()) == 4 and "/git/blobs/" in calls()[-1]
            page.locator("#public-discover").click()
            expect(page.locator("#topic")).to_be_enabled()
            page.locator("#topic").fill("webhook retries")
            page.locator("form button").click()
            expect(page.locator("#query")).to_contain_text('"webhook retries" is:issue is:open is:public')
            page.locator("#cancel").click()
            page.locator("form button").click()
            expect(page.locator("#review")).to_be_visible()
            shot("scope")
            assert len(calls()) == 4
            page.locator("#approve").click()
            expect(page.locator(".lead")).to_have_count(5)
            expect(page.locator("#analyze")).not_to_be_visible()
            expect(page.locator("#schedules, #settings, img")).to_have_count(0)
            shot("discover")
            assert len(calls()) == 17
            page.locator("#return-home").click()
            expect(page).to_have_url(url)
            page.locator("#activity").click()
            expect(page.locator("#activity-list")).to_contain_text("Read complete")
            expect(page.locator("#activity-list")).to_contain_text("webhook retries")
            assert not unexpected
        with launch("offline") as (page, url):
            page.goto(url + "discover")
            expect(page.locator(".lead")).to_have_count(5)
            assert len(calls()) == 17
            page.locator("#topic").fill("webhook retries")
            page.locator("form button").click()
            page.locator("#approve").click()
            expect(page.locator("#failure")).to_contain_text("Ask HN: Unavailable")
            page.locator("#switch").click()
            expect(page.locator(".lead")).to_have_count(5)
        with launch("complete") as (page, url):
            before = len(calls())
            page.goto(url + "discover")
            page.locator("#retry").click()
            expect(page.locator("#github")).to_be_hidden()
            expect(page.locator("#ask")).to_be_visible()
            assert len(calls()) == before
            page.locator("#approve").click()
            expect(page.locator("#freshness")).to_contain_text("Evidence unchanged")
            assert len(calls()) == before + 12
            assert all(path.startswith("/v0/") for path in calls()[before:])
            page.locator("#return-home").click()
            expect(page.locator("#start")).to_be_visible()
        print(f"{width}x{height}: offline history, pinned read, exact result, collection and retry passed")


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
