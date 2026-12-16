"""Run each workflow in a disposable home with only loopback requests allowed."""

import os
import re
import shutil
import sqlite3
import subprocess
import sys
from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import expect, sync_playwright


@contextmanager
def app(browser, home, width, height, *args):
    server = subprocess.Popen(
        [Path("target/debug/needhound").resolve(), "serve", *args],
        env={**os.environ, "HOME": home},
        cwd=home,
        stdout=subprocess.PIPE,
        text=True,
    )
    page = browser.new_page(viewport={"width": width, "height": height})
    errors = []
    try:
        for line in server.stdout:
            if match := re.search(r"http://127\.0\.0\.1:\d+/", line):
                break
        else:
            raise RuntimeError("The service did not start")
        url = match.group()

        def local_only(route):
            if route.request.url.startswith(url):
                route.continue_()
            else:
                errors.append("Unexpected network request")
                route.abort()

        page.route("**/*", local_only)
        page.on("pageerror", errors.append)
        yield page, url
        assert not errors, errors
    finally:
        page.close()
        server.terminate()
        server.wait(timeout=5)


@contextmanager
def sample(browser, home, width, height):
    with app(browser, home, width, height, "--sample") as (page, url):
        with page.expect_response(url + "api/ideas") as response:
            page.goto(url)
        [idea] = response.value.json()
        assert idea["project"]["scope"] == "sample"
        expect(page.locator(".idea")).to_have_attribute("data-id", idea["id"])
        page.evaluate("document.fonts.ready")
        yield page, idea


def check_other_origin(browser, url, idea_id):
    other = browser.new_page()
    other.route("http://127.0.0.1:9000/", lambda route: route.fulfill(
        content_type="text/html", body="<title>Other site</title>"
    ))
    other.goto("http://127.0.0.1:9000/")
    assert url != other.url
    blocked = other.evaluate("""async ([url, id]) => {
        const requests = [
            fetch(url),
            fetch(url + 'api/ideas'),
            fetch(url + 'api/project'),
            fetch(url + 'api/project', { method: 'POST', body: '{"files":["README.md"]}' }),
            fetch(url + 'api/project', { method: 'DELETE' }),
            fetch(url + 'needhound.sqlite3'),
            fetch(`${url}api/ideas/${id}/saved`, { method: 'PUT', body: '{}' }),
        ];
        return (await Promise.allSettled(requests)).every(r => r.status === 'rejected');
    }""", [url, idea_id])
    other.close()
    assert blocked


def verify(browser, output, width, height):
    wide = width == 1440
    with TemporaryDirectory() as home:
        with sample(browser, home, width, height) as (page, original):
            assert not original["saved"]
            check_other_origin(browser, page.url, original["id"])
            panel = page.get_by_role("dialog")
            row = page.locator(".idea")
            assert panel.is_visible() == wide
            page.screenshot(path=output / f"home-{width}.png")
            if wide:
                page.get_by_label("Close details").click()
            row.click()
            expect(panel).to_be_visible()
            assert panel.evaluate("el => el.matches(':modal')") != wide
            recommendation = original["recommendation"]
            for record in [*recommendation["reports"], recommendation["alternative"]]:
                expect(panel).to_contain_text(record["id"])
                expect(panel).to_contain_text(record["text"])
            expect(panel).to_contain_text(recommendation["summary"]["gap"])
            assert page.locator("article").evaluate("el => el.scrollHeight <= el.clientHeight")
            page.get_by_text("Save idea", exact=True).click()
            expect(page.locator("#save")).to_have_text("Saved · Unsave")
            if not wide:
                page.screenshot(path=output / "saved-overlay.png")
                page.keyboard.press("Escape")
                expect(row).to_be_focused()
            else:
                page.get_by_label("Close details").click()
            row.click()
            expect(page.locator("#save")).to_have_text("Saved · Unsave")

        with sample(browser, home, width, height) as (page, saved):
            assert saved == {**original, "saved": True}
            page.get_by_role("button", name="Saved", exact=True).click()
            expect(page.locator(".idea")).to_have_attribute("data-id", original["id"])
            if not wide:
                page.locator(".idea").click()
            expect(page.locator("#save")).to_have_text("Saved · Unsave")
            page.locator("#save").click()
            expect(page.get_by_role("status")).to_contain_text("No saved ideas")
            page.get_by_role("button", name="Home").click()
            expect(page.locator(".idea")).to_be_visible()
            expect(page.locator(".idea").get_by_text("Saved")).to_be_hidden()

        with sample(browser, home, width, height) as (_, unsaved):
            assert unsaved == original
        print(f"{width}x{height}: evidence, save, reopen, restart and unsave passed")


def verify_project(browser, output, width, height):
    with TemporaryDirectory() as home:
        root = Path(home) / "tide"
        root.mkdir()
        db = Path(home) / ".needhound" / "needhound.sqlite3"
        (root / "README.md").write_text("# PrivateLabel\n## Setup\n## Usage\n## Testing\n")
        (root / "package.json").write_text(
            '{"name":"PrivateLabel","scripts":{"test":"touch should-not-run"},'
            '"dependencies":{"PrivateLabel":"1","other":"1"}}'
        )
        (root / "Cargo.toml").write_text("[package]\nname='PrivateLabel'")
        (root / "pyproject.toml").write_text("[tool.PrivateLabel]")
        (root / ".gitignore").write_text("Cargo.toml\n")
        (root / ".env").write_text("PrivateLabel")
        args = browser, home, width, height, "--project", root
        with app(*args) as (page, url):
            page.goto(url)
            expect(page.locator("#root")).to_have_text(str(root))
            check_other_origin(browser, url, "unknown")
            page.get_by_text("Cancel", exact=True).click()
            expect(page.get_by_role("status")).to_contain_text("Canceled")
            assert not db.exists()
        with app(*args) as (page, url):
            page.goto(url)
            expect(page.locator("#root")).to_have_text(str(root))
            (root / "README.md").write_text("# PrivateLabel\n## Usage\nTrack CI cache misses in the CLI.\n## Testing")
            page.locator("#approve").click()
            expect(page.get_by_role("status")).to_contain_text("folder changed")
            assert not db.exists()
        for launch in range(2):
            with app(*args) as (page, url):
                page.goto(url)
                expect(page.locator("#root")).to_have_text(str(root))
                expect(page.get_by_label("README.md")).to_be_checked()
                for name in ["package.json", "Cargo.toml", "pyproject.toml"]:
                    expect(page.get_by_label(name)).not_to_be_checked()
                page.get_by_label("README.md").uncheck()
                expect(page.locator("#approve")).to_be_disabled()
                page.get_by_label("README.md").check()
                page.get_by_label("package.json").check()
                page.get_by_label("Cargo.toml").check()
                page.evaluate("document.fonts.ready")
                if launch == 0:
                    page.screenshot(path=output / f"scope-{width}.png")
                with page.expect_response(url + "api/project") as response:
                    page.locator("#approve").click()
                preview = response.value.json()
                assert "PrivateLabel" not in str(preview)
                assert preview["snapshot"]["used"] == ["README.md", "package.json"]
                expect(page.locator("#skipped")).to_contain_text("Cargo.toml: ignored")
                expect(page.locator("#skipped")).to_contain_text("pyproject.toml: not selected")
                draft = preview["snapshot"]["draft"]
                assert "Usage" in draft and "test script" in draft and "CLI, CI, cache" in draft and home not in draft
                field = page.locator("#draft")
                assert field.input_value() == draft
                assert page.locator("article").evaluate("el => el.scrollHeight <= el.clientHeight")
                if launch == 0:
                    project = preview["project_id"]
                    page.screenshot(path=output / f"preview-{width}.png")
                else:
                    assert preview["project_id"] == project
                requests = []
                page.on("request", lambda request: requests.append(request.url))
                field.fill("An edited draft")
                page.locator("#reset").click()
                assert field.input_value() == draft and not requests
                assert not (root / "should-not-run").exists()
        with sqlite3.connect(db) as library:
            assert library.execute("SELECT id, scope FROM projects").fetchall() == [(project, "personal")]
            assert library.execute("SELECT files FROM local_links").fetchone()[0] == '["README.md","package.json"]'
        assert b"PrivateLabel" not in db.read_bytes()
        print(f"{width}x{height}: cancel, changed file, scope, offline draft and stable link passed")


if __name__ == "__main__":
    output = Path(sys.argv[1])
    output.mkdir(parents=True, exist_ok=True)
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(executable_path=shutil.which("chromium"))
        verify(browser, output, 1440, 900)
        verify(browser, output, 1024, 768)
        verify_project(browser, output, 1440, 900)
        verify_project(browser, output, 1024, 768)
        browser.close()
