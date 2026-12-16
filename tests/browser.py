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
def app(browser, home, width, height, *args, fixture=None, fail=False):
    command = [Path("target/debug/needhound").resolve(), "serve", *args]
    environment = {**os.environ, "HOME": home}
    if fixture:
        command = [fixture, "--ignored", "--exact", "web::tests::github::serve_fixture", "--nocapture"]
        environment = {"HOME": home, "NEEDHOUND_BROWSER_FIXTURE": "limited" if fail else "complete"}
    server = subprocess.Popen(
        command,
        env=environment,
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
            fetch(url + 'api/project', { method: 'PUT' }),
            fetch(url + 'api/project', { method: 'POST', body: '{"files":["README.md"]}' }),
            fetch(url + 'api/project', { method: 'DELETE' }),
            fetch(url + 'api/share'),
            fetch(url + 'api/share', { method: 'PUT', body: '{}' }),
            fetch(url + 'api/share', { method: 'DELETE' }),
            fetch(url + 'api/return', { method: 'PUT', body: '{}' }),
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
def recipient(page, command, home, *options):
    channel = re.search(r"\d+", page.locator("#command").text_content()).group()
    proc = subprocess.Popen(
        [Path("target/debug/needhound").resolve(), command, *options, channel],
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


def mcp(proc):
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

    info = rpc(1, "initialize", protocolVersion="2025-11-25", capabilities={},
               clientInfo={"name": "synthetic-test", "version": "1"})
    assert "tools" in info["result"]["capabilities"]
    rpc(None, "notifications/initialized")
    return rpc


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
        rpc = mcp(proc)
        def read(idx, **args):
            return rpc(idx, "tools/call", name="read_context", arguments=args)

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
        assert "error" in rpc(60, "tools/call", name="submit_result", arguments={})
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
                with page.expect_response(lambda r: r.url == url + "api/project" and r.request.method == "POST") as response:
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


def verify_return(browser, output, width, height):
    with TemporaryDirectory() as home:
        root = Path(home) / "tide"
        root.mkdir()
        (root / "README.md").write_text("CI cache")
        (root / "package.json").write_text('{"scripts":{"test":"private"}}')
        db = Path(home) / ".needhound" / "needhound.sqlite3"
        args = browser, home, width, height
        idea = dict(kind="recommendation", title="Compare <b>cache</b> inputs",
                    trigger="CI cache misses may be difficult to diagnose.",
                    proposal="Compare keys between runs.", alternative="Build logs",
                    existing_capability="Logs show a miss.", gap="입력값 비교가 없습니다.",
                    evidence_ids=["README.md"])
        missing = dict(kind="insufficient_evidence", reason="O‘lchovlar yetarli emas.")
        for launch in range(3):
            with app(*args, "--project", root) as (page, url):
                page.goto(url)
                page.get_by_label("package.json").check()
                with page.expect_response(lambda r: r.url == url + "api/project" and r.request.method == "POST") as res:
                    page.locator("#approve").click()
                preview = res.value.json()
                fact = preview["snapshot"]["facts"][0]
                project = preview["project_id"]
                draft = "Scripted fixture only.\n" + (fact if launch < 2 else fact + " Edited.")
                page.locator("#draft").fill(draft)
                page.locator("#report").click()
                expect(page.locator("#command")).to_contain_text("--report")
                if launch == 2:
                    shutil.rmtree(root)
                with recipient(page, "mcp", home, "--report") as proc:
                    rpc = mcp(proc)
                    tools = rpc(2, "tools/list")["result"]["tools"]
                    assert [t["name"] for t in tools] == ["read_context", "submit_result"]
                    assert not tools[1]["annotations"]["readOnlyHint"]

                    def read():
                        result = rpc(3, "tools/call", name="read_context", arguments={})["result"]
                        return json.loads(result["content"][0]["text"])

                    def send(key, reply, accepted=False):
                        body = dict(review_id=key, result=reply)
                        result = rpc(4, "tools/call", name="submit_result", arguments=body)["result"]
                        assert result["isError"] != accepted, reply
                        if accepted:
                            assert json.loads(result["content"][0]["text"]) == {"accepted": True}

                    send(project, idea)
                    page.locator("#release").click()
                    expect(page.locator("#allow-return")).to_be_visible()
                    assert read() == {"project_id": project, "draft": draft}
                    send(project, idea)
                    page.locator("#allow-return").click()
                    expect(page.locator("#return-title")).to_have_text("Waiting for one result")
                    grant = read()
                    key = grant["review_id"]
                    assert grant == dict(project_id=project, draft=draft, review_id=key,
                                         evidence_ids=["README.md"] if launch < 2 else [])
                    if launch:
                        send(previous, idea)
                    previous = key
                    for bad in [dict(idea, evidence_ids=ids) for ids in
                                [[], ["package.json"], ["README.md", "README.md"], ["unknown"]]]:
                        send(key, bad)
                    for bad in [dict(idea, gap=" "), dict(idea, gap="\u2800"), dict(missing, reason="\u3164"),
                                dict(idea, status="closed"), dict(idea, project_id=project),
                                dict(idea, title="a" * 161), dict(idea, alternative=""),
                                dict(missing, reason="\U000e0100"), dict(missing, reason="\x1b[1m"),
                                dict(missing, path="README.md"), {"kind": "insufficient_evidence"}]:
                        send(key, bad)
                    with sqlite3.connect(db) as con:
                        for table in ["local_results", "ideas"]:
                            assert con.execute(f"SELECT count(*) FROM {table}").fetchone() == (int(launch > 0),)
                    if launch == 1:
                        send(key, dict(idea, title="Replacement"))
                        expect(page.locator("#return-title")).to_have_text("Different result rejected")
                    if launch == 2:
                        send(key, idea)
                        send(key, missing, True)
                        expect(page.locator("#trigger")).to_have_text(missing["reason"])
                        expect(page.locator("#idea-id")).to_be_hidden()
                        page.screenshot(path=output / f"insufficient-{width}.png")
                    else:
                        send(key, idea, True)
                        send(key, idea, True)
                        send(key, missing)
                        expect(page.locator("#title")).to_have_text(idea["title"])
                        expect(page.locator("#remaining")).to_have_text(idea["gap"])
                        assert not page.locator("#title b").count()
                        expect(page.locator("#citations")).to_have_text(fact)
                        current = page.locator("#idea-id").text_content()
                        if launch:
                            assert current == saved
                        saved = current
                    page.locator("#back").click()
                    expect(page.locator("#draft")).to_be_editable()
                    send(key, idea)
        with sqlite3.connect(db) as con:
            assert con.execute("SELECT count(*) FROM local_results").fetchone() == (2,)
            assert con.execute("SELECT count(*) FROM ideas").fetchone() == (1,)
            assert not con.execute("SELECT * FROM decisions").fetchall()
        assert b"Scripted fixture" not in db.read_bytes()
        with app(*args, "--results", project) as (page, url):
            with page.expect_response(url + "api/project") as res:
                page.goto(url)
            records = res.value.json()["results"]
            assert records[0]["agent_claims"]["reason"] == missing["reason"]
            assert records[0]["idea_id"] is None
            assert records[1]["agent_claims"]["gap"] == idea["gap"]
            assert records[1]["idea_id"] == saved.split()[-1]
            page.locator("#export").click()
            expect(page.locator("#command")).to_contain_text("needhound result")
            page.reload()
            page.get_by_text("Revoke previous access").click()
            expect(page.locator("#export")).to_have_text("Review for CLI")
            for i, record in enumerate(records):
                page.locator("#history button").nth(i).click()
                page.locator("#export").click()
                expect(page.locator("#command")).to_be_visible()
                with recipient(page, "result", home) as cli:
                    page.locator("#release").click()
                    assert cli.wait(timeout=5) == 0
                    assert json.load(cli.stdout) == record
                page.locator("#back").click()
                expect(page.locator("#archive")).to_be_visible()
        print(f"{width}x{height}: return scope, evidence, retries across launches, missing evidence and offline CLI passed")


def verify_github(browser, output, width, height, fixture):
    with TemporaryDirectory() as home:
        args = browser, home, width, height
        db = Path(home) / ".needhound" / "needhound.sqlite3"
        for checked in [False, True]:
            with app(*args, fixture=fixture) as (page, url):
                page.goto(url)
                expect(page.locator("#root")).to_have_text("example/tide")
                check_other_origin(browser, url, "unknown")
                if checked:
                    page.get_by_text("Check repository", exact=True).click()
                    expect(page.locator("#revision")).to_contain_text("1" * 40)
                page.locator("#cancel").click()
                expect(page.get_by_role("status")).to_contain_text("Canceled")
                assert not db.exists()

        idea = dict(kind="recommendation", title="Compare cache inputs",
                    trigger="The README mentions CI and cache.", proposal="Compare cache keys.",
                    alternative="Build logs", existing_capability="Show misses.",
                    gap="No key comparison.", evidence_ids=["README.md"])
        for launch in range(4):
            with app(*args, fixture=fixture, fail=launch == 3) as (page, url):
                page.goto(url)
                page.get_by_text("Check repository", exact=True).click()
                expect(page.get_by_label("README.md")).to_be_checked()
                expect(page.get_by_label("package.json")).to_be_disabled()
                expect(page.get_by_label("pyproject.toml")).to_be_disabled()
                page.get_by_label("Cargo.toml").check()
                with page.expect_response(lambda r: r.url == url + "api/project" and r.request.method == "POST") as res:
                    page.locator("#approve").click()
                if launch == 3:
                    assert res.value.status == 429
                    expect(page.get_by_role("status")).to_contain_text("rate-limited")
                    expect(page.locator("#draft")).to_be_hidden()
                    continue
                preview = res.value.json()
                assert "private-marker" not in str(preview)
                draft = preview["snapshot"]["draft"]
                assert "CI, cache" in draft and "Rust package" in draft
                if not launch:
                    project = preview["project_id"]
                    assert "recorded" not in preview
                else:
                    assert preview["project_id"] == project
                    expect(page.locator("#unchanged")).to_be_visible()
                    matched = page.locator("#previous").text_content().split()[-1]
                    assert matched == f"{project}:{preview['recorded']}"
                    if launch == 2:
                        continue
                    draft = "Need measurements."
                    page.locator("#draft").fill(draft)
                page.locator("#report").click()
                expect(page.locator("#command")).to_contain_text("--report")
                with recipient(page, "mcp", home, "--report") as proc:
                    rpc = mcp(proc)
                    page.locator("#release").click()
                    expect(page.locator("#allow-return")).to_be_visible()
                    def read():
                        result = rpc(2, "tools/call", name="read_context", arguments={})["result"]
                        return json.loads(result["content"][0]["text"])
                    assert read() == dict(project_id=project, draft=draft)
                    page.locator("#allow-return").click()
                    expect(page.locator("#return-title")).to_have_text("Waiting for one result")
                    grant = read()
                    assert grant == dict(project_id=project, draft=draft, review_id=grant["review_id"],
                                         evidence_ids=[] if launch else ["README.md", "Cargo.toml"])
                    def submit(reply):
                        return rpc(3, "tools/call", name="submit_result",
                                   arguments=dict(review_id=grant["review_id"], result=reply))["result"]
                    assert submit(dict(idea, evidence_ids=["package.json"]))["isError"]
                    if launch:
                        assert submit(idea)["isError"]
                        assert not submit(dict(kind="insufficient_evidence", reason="No measurements."))["isError"]
                        expect(page.locator("#trigger")).to_have_text("No measurements.")
                    else:
                        assert not submit(idea)["isError"]
                        assert not submit(idea)["isError"]
                        expect(page.locator("#title")).to_have_text(idea["title"])
                        saved = page.locator("#idea-id").text_content().split()[-1]
                    expect(page.locator("#provenance")).to_contain_text("Example/tide")
        assert b"private-marker" not in db.read_bytes()
        with app(*args, "--results", project) as (page, url):
            page.goto(url)
            expect(page.locator("#history button")).to_have_count(2)
            expect(page.locator("#title")).to_have_text("Insufficient evidence")
        with app(*args, "--results", matched) as (page, url):
            page.goto(url)
            expect(page.locator("#history button")).to_have_count(1)
            expect(page.locator("#idea-id")).to_contain_text(saved)
            expect(page.locator("#provenance")).to_contain_text("1" * 40)
            page.screenshot(path=output / f"github-result-{width}.png")
            page.locator("#export").click()
            expect(page.locator("#command")).to_be_visible()
            with recipient(page, "result", home) as cli:
                page.locator("#release").click()
                assert cli.wait(timeout=5) == 0
                result = json.load(cli.stdout)
                assert result["idea_id"] == saved
                assert result["github"] == dict(repository_id=42, repository="Example/tide", commit="1" * 40)
        print(f"{width}x{height}: offline GitHub fixture, consent, exact retry, partial failure and provenance passed")


if __name__ == "__main__":
    output = Path(sys.argv[1])
    output.mkdir(parents=True, exist_ok=True)
    artifacts = subprocess.check_output(
        ["cargo", "+stable", "test", "--locked", "--bin", "needhound", "--no-run", "--message-format=json"],
        text=True,
    )
    [fixture] = [a["executable"] for a in map(json.loads, artifacts.splitlines()) if a.get("executable")]
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(executable_path=shutil.which("chromium"))
        verify(browser, output, 1440, 900)
        verify(browser, output, 1024, 768)
        verify_project(browser, output, 1440, 900)
        verify_project(browser, output, 1024, 768)
        verify_return(browser, output, 1440, 900)
        verify_return(browser, output, 1024, 768)
        verify_github(browser, output, 1440, 900, fixture)
        verify_github(browser, output, 1024, 768, fixture)
        browser.close()
