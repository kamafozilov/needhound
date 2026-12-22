"""Link a repository and search a topic in the app, with synthetic GitHub and Ask HN answers only."""

import re
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import expect, sync_playwright

from fixture import SIZES, chromium, fits, fixture, tab

TOPIC = "webhook retries"
REPORT = re.compile("^Choose: ")


def verify(browser, output, size):
    with TemporaryDirectory() as directory:
        home = Path(directory).resolve()
        log = home / "requests"

        def calls():
            return log.read_text().splitlines() if log.exists() else []

        with fixture(home) as url, tab(browser, url, size) as page:
            main = page.locator("main")
            button = lambda name: page.get_by_role("button", name=name, exact=True)
            title = lambda name: page.get_by_role("heading", level=1, name=name)

            def shot(name):
                fits(page)
                page.screenshot(path=output / f"{name}-{size[0]}.png")

            page.goto(url + "/add/github")
            name = page.get_by_label("Public repository", exact=True)
            name.fill("https://github.com/example/tide?token=x")
            button("Continue").click()
            expect(page.get_by_text("Use owner/repo or a link such as")).to_be_visible()
            name.fill("https://github.com/example/tide")
            button("Continue").click()
            expect(title("Check example/tide")).to_be_visible()
            expect(main).to_contain_text("api.github.com")
            button("Cancel").click()
            expect(title("Add a project")).to_be_visible()
            button("Continue").click()
            shot("repository")
            assert not calls()
            button("Check repository").click()
            expect(title("What may NeedHound read in tide?")).to_be_visible()
            expect(main).to_contain_text("1" * 7)
            expect(page.get_by_label("package.json")).to_be_disabled()
            expect(page.get_by_label("README.md")).not_to_be_checked()
            page.get_by_label("README.md").check()
            shot("repository-files")
            assert len(calls()) == 3
            button("Link and read").click()
            expect(title("found in tide")).to_be_visible()
            shot("repository-found")
            assert len(calls()) == 4 and "/git/blobs/" in calls()[-1]

            page.goto(url + "/discover")
            page.get_by_label("Topic").fill("webhook & retries")
            button("Review the search").click()
            expect(page.get_by_text("Use English letters, digits, spaces and hyphens only.")).to_be_visible()
            page.get_by_label("Topic").fill(TOPIC)
            button("Review the search").click()
            expect(main).to_contain_text('"webhook retries" is:issue is:open is:public')
            expect(main).to_contain_text("these words go to Algolia")
            expect(main).to_contain_text("hn.algolia.com")
            button("Cancel").click()
            button("Review the search").click()
            shot("search")
            assert len(calls()) == 4
            button("Search once").click()
            expect(page.get_by_role("checkbox", name=REPORT)).to_have_count(5)
            expect(page.locator("main img")).to_have_count(0)
            assert len(calls()) == 6
            shot("reports")
            for tick in range(4):
                page.get_by_role("checkbox", name=REPORT).nth(tick).press("Space")
            expect(page.get_by_text("Three reports at most.")).to_be_visible()
        (home / "mode").write_text("offline")
        with fixture(home) as url, tab(browser, url, size) as page:
            page.goto(f"{url}/discover/{TOPIC}")
            expect(page.get_by_role("checkbox", name=REPORT)).to_have_count(5)
            assert len(calls()) == 6
            page.goto(f"{url}/discover/{TOPIC}?next=search")
            page.get_by_role("button", name="Search once", exact=True).click()
            expect(page.get_by_role("button", name="Try Ask HN again")).to_be_visible()
            before = len(calls())
            (home / "mode").unlink()
            page.get_by_role("button", name="Try Ask HN again").click()
            expect(page.get_by_role("heading", level=1, name="Try the failed source again")).to_be_visible()
            expect(page.locator("main")).to_contain_text("Not contacted")
            assert len(calls()) == before
            page.get_by_role("button", name="Try again once").click()
            expect(page.locator("main")).to_contain_text("Same reports as last time")
            assert len(calls()) == before + 1
            assert calls()[-1].startswith("/api/v1/search?query=webhook%20retries&")
    print(f"{size[0]}x{size[1]}: pinned read, one search, offline history and retry of one source passed")


if __name__ == "__main__":
    output = Path(sys.argv[1])
    output.mkdir(parents=True, exist_ok=True)
    with sync_playwright() as playwright:
        browser = chromium(playwright)
        for size in SIZES[1:]:
            verify(browser, output, size)
        browser.close()
