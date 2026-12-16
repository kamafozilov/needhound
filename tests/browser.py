"""Run each workflow in a disposable home with only loopback requests allowed."""

import json
import os
import re
import select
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
            fetch(url + 'api/share'),
            fetch(url + 'api/share', { method: 'PUT', body: '{}' }),
            fetch(url + 'api/share', { method: 'DELETE' }),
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


@contextmanager
def recipient(page, command, home):
    channel = re.search(r"\d+", page.locator("#command").text_content()).group()
    proc = subprocess.Popen(
        [Path("target/debug/needhound").resolve(), command, channel],
        cwd=home, env={"HOME": home}, text=True,
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    )
    try:
        expect(page.locator("#connection")).to_contain_text(f"PID {proc.pid}")
        assert not select.select([proc.stdout], [], [], 0)[0]
        yield proc
    finally:
        proc.terminate()
        proc.wait(timeout=5)


def verify_release(page, output, home, project, width):
    field = page.locator("#draft")
    release = page.locator("#release")
    field.fill(" ")
    page.locator("#codex").click()
    expect(page.locator("#invalid")).to_be_visible()
    field.fill("Unapproved draft")
    page.locator("#codex").click()
    expect(release).to_be_disabled()
    page.locator("#back").click()
    draft = "CI cache misses slow down public builds.\nCompare the existing tools and identify one gap."
    context = {"project_id": project, "draft": draft}
    field.fill(draft)
    with page.expect_response("**/api/share") as response:
        page.locator("#codex").click()
    assert response.value.ok
    expect(field).to_have_value(draft)
    expect(field).not_to_be_editable()
    expect(page.locator("#project-id")).to_contain_text(project)
    expect(page.locator("#privacy")).to_contain_text("charges are unknown")
    with recipient(page, "mcp", home) as proc:
        def rpc(idx, method, **params):
            body = {"jsonrpc": "2.0", "method": method, "params": params}
            if idx:
                body["id"] = idx
            print(json.dumps(body), file=proc.stdin, flush=True)
            if idx:
                assert select.select([proc.stdout], [], [], 5)[0]
                reply = json.loads(proc.stdout.readline())
                assert reply["jsonrpc"] == "2.0" and reply["id"] == idx
                return reply

        def read(idx, **args):
            return rpc(idx, "tools/call", name="read_context", arguments=args)

        info = rpc(1, "initialize", protocolVersion="2025-11-25", capabilities={},
                   clientInfo={"name": "synthetic-test", "version": "1"})
        assert "tools" in info["result"]["capabilities"]
        rpc(None, "notifications/initialized")
        [tool] = rpc(2, "tools/list")["result"]["tools"]
        assert tool["name"] == "read_context" and tool["inputSchema"]["additionalProperties"] is False
        assert read(3)["result"]["isError"]
        for region in ["main", "article"]:
            assert page.locator(region).evaluate("el => el.scrollHeight <= el.clientHeight")
        page.screenshot(path=output / f"release-{width}.png")
        release.click()
        expect(page.locator("#back")).to_have_text("Revoke access")
        assert "error" in read(4, project_id=project)
        assert "error" in read(5, path="README.md")
        assert "error" in rpc(6, "tools/call", name="close", arguments={})
        for idx in [7, 8]:
            result = read(idx)["result"]
            assert not result["isError"]
            [block] = result["content"]
            assert json.loads(block["text"]) == context
        page.locator("#back").click()
        expect(field).to_be_editable()
        assert read(9)["result"]["isError"]
        page.locator("#cli").click()
        expect(page.locator("#recipient")).to_have_text("NeedHound CLI")
        with recipient(page, "context", home) as cli:
            assert read(10)["result"]["isError"]
            release.click()
            assert cli.wait(timeout=5) == 0
            assert json.load(cli.stdout) == context
        assert read(11)["result"]["isError"]
    print(f"{width}px: scripted stdio MCP, consent, exact edits, revocation and CLI parity passed")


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
                if launch == 1:
                    shutil.rmtree(root)
                    verify_release(page, output, home, project, width)
        with sqlite3.connect(db) as library:
            assert library.execute("SELECT id, scope FROM projects").fetchall() == [(project, "personal")]
            assert library.execute("SELECT files FROM local_links").fetchone()[0] == '["README.md","package.json"]'
        assert b"PrivateLabel" not in db.read_bytes()
        assert b"public builds" not in db.read_bytes()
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
