"""Link folders in the app through a recording folder window. Prove what is asked, read and kept."""

import sqlite3
import sys
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import expect, sync_playwright

from fixture import SIZES, chromium, fits, fixture, tab


def verify(browser, output, size):
    with TemporaryDirectory() as directory:
        home = Path(directory).resolve()
        project = home / "Demo project"
        log = home / "dialogs"

        def links():
            with closing(sqlite3.connect(home / ".needhound" / "needhound.sqlite3")) as db:
                return db.execute("SELECT root, files FROM local_links").fetchall()

        with fixture(home) as url, tab(browser, url, size) as page:
            button = lambda name: page.get_by_role("button", name=name, exact=True)
            title = lambda name: page.get_by_role("heading", level=1, name=name)
            asked = []
            page.on("request", lambda r: asked.append(r.url)
                    if any(part in r.url for part in ("/api/runs", "/api/public/github", "/api/public/discover")) else None)

            def shot(name):
                fits(page)
                page.screenshot(path=output / f"{name}-{size[0]}.png")

            page.goto(url + "/add")
            expect(button("Choose a folder")).to_be_visible()
            assert not log.exists()
            button("Choose a folder").click()
            expect(page.get_by_text("You closed the folder window. Nothing was read.")).to_be_visible()
            assert log.read_text().splitlines() == ["opened"] and not links()

            project.mkdir()
            (project / "README.md").write_text("Testing private-marker")
            (project / "package.json").write_text('{"scripts":{"test":"touch ran"}}')
            (project / ".gitignore").write_text("package.json\n")
            (project / ".env").write_text("private-marker")
            (project / "Cargo.toml").symlink_to(project / ".env")
            (home / "folder").write_text(f"{project}\n")
            button("Choose a folder").click()
            expect(title("What may NeedHound read in Demo project?")).to_be_visible()
            expect(page.locator("main")).to_contain_text(str(project))
            expect(page.locator("main")).to_contain_text(".gitignore")
            expect(page.get_by_label("Cargo.toml")).to_be_disabled()
            for name in ("README.md", "package.json"):
                expect(page.get_by_label(name)).not_to_be_checked()
            # The button explains what is missing, so it takes a click although it is aria-disabled.
            button("Link and read").click(force=True)
            expect(page.get_by_text("Select at least one file.")).to_be_visible()
            button("Cancel").click()
            expect(title("Add a project")).to_be_visible()
            assert not links()

            button("Choose a folder").click()
            page.get_by_label("README.md").check()
            (project / "README.md").write_text("Testing Usage private-marker")
            button("Link and read").click()
            expect(page.get_by_text("The files changed")).to_be_visible()
            assert not links()
            button("Look again").click()
            expect(page.get_by_label("README.md")).not_to_be_checked()
            for name in ("README.md", "package.json"):
                page.get_by_label(name).check()
            shot("folder-scope")
            button("Link and read").click()
            expect(title("found in Demo project")).to_be_visible()
            expect(page.locator("main")).to_contain_text("package.json: ignored")
            assert "private-marker" not in page.locator("body").inner_text()
            assert not (project / "ran").exists() and not (home / "ran").exists()
            assert links() == [(str(project), '["README.md"]')]
            shot("folder-found")

            page.goto(url + "/add/folder")
            page.get_by_label("Or type its full path").fill(str(project / "missing"))
            button("Use this path").click()
            expect(page.get_by_text("There is no folder at this path.")).to_be_visible()
            page.get_by_label("Or type its full path").fill(str(project))
            button("Use this path").click()
            expect(title("Read Demo project again")).to_be_visible()
            expect(page.get_by_label("README.md")).to_be_checked()
            expect(page.get_by_label("package.json")).not_to_be_checked()
            page.goto(url + "/projects")
            expect(page.get_by_role("link", name="Demo project")).to_be_visible()
            assert not asked, asked
        with fixture(home) as url, tab(browser, url, size) as page:
            page.goto(url + "/projects")
            expect(page.get_by_role("link", name="Demo project")).to_be_visible()
            assert len(log.read_text().splitlines()) == 3 and not (home / "requests").exists()
    print(f"{size[0]}x{size[1]}: folder window, typed path, cancel, changed file, read and restart passed")


if __name__ == "__main__":
    output = Path(sys.argv[1])
    output.mkdir(parents=True, exist_ok=True)
    with sync_playwright() as playwright:
        browser = chromium(playwright)
        for size in SIZES[1:]:
            verify(browser, output, size)
        browser.close()
