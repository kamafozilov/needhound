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

BINARY = Path(os.environ.get("NEEDHOUND_TEST_BIN", "target/debug/needhound")).resolve()


@contextmanager
def app(browser, home, width, height, *args, fixture=None, fail=False, discover=None, personal=False):
    command = [BINARY, "serve", *args]
    environment = {"HOME": home, "PATH": BINARY.parent}
    if fixture:
        mode = "browsing" if personal else "discover" if discover else "github"
        command = [fixture, "--ignored", "--exact", f"web::tests::{mode}::serve_fixture", "--nocapture"]
        environment = {"HOME": home, "NEEDHOUND_BROWSER_FIXTURE": discover or ("limited" if fail else "complete")}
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
            fetch(url + 'api/discover'),
            fetch(url + 'api/discover', { method: 'POST', body: '{}' }),
            fetch(url + 'api/discover/agent/share'),
            fetch(url + 'api/discover/agent/access'),
            fetch(url + 'api/discover/agent/return', { method: 'PUT', body: '{}' }),
            fetch(url + 'api/discover/agent/check', { method: 'PUT', body: '{}' }),
            fetch(url + 'api/project'),
            fetch(url + 'api/project', { method: 'PUT' }),
            fetch(url + 'api/project', { method: 'POST', body: '{"files":["README.md"]}' }),
            fetch(url + 'api/project', { method: 'DELETE' }),
            fetch(url + 'api/share'),
            fetch(url + 'api/access'),
            fetch(url + 'api/share', { method: 'PUT', body: '{}' }),
            fetch(url + 'api/share', { method: 'DELETE' }),
            fetch(url + 'api/return', { method: 'PUT', body: '{}' }),
            fetch(url + 'needhound.sqlite3'),
            fetch(`${url}api/ideas/${id}/saved`, { method: 'PUT', body: '{}' }),
            fetch(url + 'api/library'),
            fetch(url + 'api/library/activity'),
            fetch(url + 'api/library/agent/access'),
            fetch(url + 'api/library/agent/access', { method: 'PUT', body: 'true' }),
            fetch(url + 'api/library/agent/share', { method: 'POST', body: '{}' }),
            fetch(url + 'api/library/agent/return', { method: 'PUT', body: '{}' }),
            fetch(`${url}api/library/${id}`, { method: 'PUT', body: '{}' }),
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
        [BINARY, command, *options, channel],
        cwd=home, env={"HOME": home, "PATH": BINARY.parent}, text=True,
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


def verify_return(browser, output, width, height, fixtures):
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
                    if not launch:
                        page.locator("#settings").click()
                        expect(page.locator("#permission-state")).to_have_text("Read + one result")
                        page.locator("#read-scope summary").click()
                        assert json.loads(page.locator("#access pre").text_content()) == {
                            "project_id": project, "draft": draft, "evidence_ids": ["README.md"]}
                        page.screenshot(path=output / f"project-access-{width}.png")
                        page.keyboard.press("Escape")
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
            page.locator("#settings").click()
            expect(page.locator("#launch")).to_contain_text("Project results")
            expect(page.locator("#permission-state")).to_have_text("Pending approval")
            assert json.loads(page.locator("#access pre").text_content()) == records[0]
            page.keyboard.press("Escape")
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
        shutil.copy(db, fixtures / "local")
        print(f"{width}x{height}: return scope, evidence, retries across launches, missing evidence and offline CLI passed")


def verify_github(browser, output, width, height, fixture, fixtures):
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
                    page.reload()
                    expect(page.locator("#launch")).to_contain_text("Public GitHub repository")
                    expect(page.locator("#permission-state")).to_contain_text("Return received")
                    page.locator("#end-access").click()
                    expect(page.locator("#permission-state")).to_have_text("No active access")
                    assert submit(idea)["isError"]
        assert b"private-marker" not in db.read_bytes()
        with app(*args, "--library") as (page, url):
            page.goto(url)
            page.locator("#activity").click()
            log = page.locator("#activity-list")
            expect(log).to_contain_text("File read failed")
            expect(log).to_contain_text("Last analysis · Insufficient evidence")
            expect(log).to_contain_text(f"needhound serve --results {project}")
            expect(log).to_contain_text("needhound serve --github Example/tide")
            page.screenshot(path=output / f"activity-github-{width}.png")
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
        shutil.copy(db, fixtures / "github")
        print(f"{width}x{height}: offline GitHub fixture, consent, exact retry, partial failure and provenance passed")


def verify_analysis(page, home, db, output, width, update=False):
    reports = [dict(id="hn:5", quote="send a second receipt to the customer"),
               dict(id="github:147", quote="triggers a real payment")]
    candidate = dict(kind="candidate", title="Preview webhook retries safely",
                     need="Developers testing replays risk duplicate receipts or payments.",
                     proposal="Show the outgoing event without delivering it.",
                     reports=reports, alternative="Relay replay",
                     comparison=dict(id="github:147", quote="Relay shows headers"),
                     existing_capability="Shows request headers.", gap="Replay still sends a live event.")

    def select(ids):
        page.locator("#analyze").click()
        for rid in ids:
            page.locator(f'#options input[value="{rid}"]').check()
        if "hn:5" in ids:
            expect(page.locator('#options input[value="github:119"]')).to_be_disabled()
        with page.expect_response("**/agent/share") as res:
            page.locator("#connect").click()
        return res.value.json()

    def analyze(ids, result):
        preview = select(ids)
        expect(page.locator("#release")).to_be_disabled()
        expect(page.locator("#command")).to_contain_text("--discover")
        packet = preview["context"]
        assert set(packet) == {"topic", "reports"} and packet["topic"] == "webhook retries"
        assert sorted(ids) == [r["id"] for r in packet["reports"]]
        assert all(set(r) == {"id", "published", "title", "excerpt"} for r in packet["reports"])
        with recipient(page, "mcp", home, "--discover") as proc:
            rpc = mcp(proc)

            def call(tool, **kw):
                return rpc(3, "tools/call", name=tool, arguments=kw)["result"]

            assert call("read_context")["isError"]
            page.locator("#release").click()
            expect(page.locator("#allow-return")).to_be_visible()
            assert json.loads(call("read_context")["content"][0]["text"]) == packet
            assert call("submit_result", result=result, review_id="no")["isError"]
            page.locator("#allow-return").click()
            expect(page.locator("#terms")).to_contain_text("review ID")
            grant = json.loads(call("read_context")["content"][0]["text"])
            review_id = grant.pop("review_id")
            assert grant == packet

            def submit(reply):
                return call("submit_result", result=reply, review_id=review_id)

            assert call("submit_result", result=result, review_id="stale")["isError"]
            for bad in [dict(candidate, reports=reports[:1]), dict(candidate, reports=reports[:1]*2),
                        dict(candidate, comparison=reports[0]),
                        dict(candidate, gap="\u2800"), dict(candidate, comparison=dict(id="hn:5", quote="made up")),
                        dict(candidate, reports=[reports[0], dict(id="github:119", quote="send a second receipt")]),
                        dict(candidate, project_id="not allowed"), dict(candidate, alternative=""),
                        {k: v for k, v in candidate.items() if k != "comparison"}]:
                assert submit(bad)["isError"]
            if len(ids) == 1:
                assert submit(candidate)["isError"]
            assert not submit(result)["isError"]
            assert not submit(result)["isError"]
            assert submit(dict(kind="insufficient_evidence", reason="Conflict"))["isError"]
            expect(page.locator("#back")).to_have_text("End access and review")
            page.locator("#back").click()
            expect(page.locator("#outcome")).to_be_visible()
            assert call("read_context")["isError"] and submit(result)["isError"]

    ids = ["hn:5", "github:147"]
    if not update:
        packet = select(ids)["context"]
        with recipient(page, "mcp", home, "--discover") as proc:
            rpc = mcp(proc)
            page.locator("#release").click()
            page.locator("#allow-return").click()
            expect(page.locator("#terms")).to_contain_text("review ID")
            page.reload()
            expect(page.locator("#permission-state")).to_have_text("Read + one result")
            expect(page.locator("#launch")).to_contain_text("Discover")
            assert json.loads(page.locator("#access pre").text_content()) == packet
            page.locator("#end-access").click()
            expect(page.locator("#permission-state")).to_have_text("No active access")
            assert rpc(2, "tools/call", name="read_context", arguments={})["result"]["isError"]
            page.keyboard.press("Escape")
            expect(page.locator("#access")).to_have_count(0)
            page.locator("#topics").select_option(packet["topic"])
            expect(page.locator("#heading")).to_have_text(packet["topic"])
    if update:
        if update == "title":
            title_quote = dict(id="github:141", quote="Webhook retries drop custom headers")
            analyze(["hn:6", "github:147", "github:141"], dict(candidate, title="Check webhook retries before sending",
                    reports=[title_quote, reports[1]]))
            expect(page.locator("#citations mark").filter(has_text=title_quote["quote"])).to_be_visible()
        else:
            analyze(ids + ["github:141"], dict(candidate, title="Check webhook retries before sending",
                    comparison=dict(id="github:141", quote="manual replay drops our signature")))
        page.locator("#finding").select_option("supported")
        page.locator("#locator").fill("Relay 2 replay settings")
        page.locator("#note").fill("No way to preview signatures before sending.")
        for field in ["independent", "same_need", "gap_confirmed"]:
            page.locator(f"#{field}").check()
        page.locator("#check-result").click()
        expect(page.locator("#idea-id")).to_contain_text("Review updates")
        return
    analyze(ids, candidate)
    expect(page.locator("#checks")).to_be_visible()
    expect(page.locator("#citations mark")).to_have_count(3)
    page.locator("#back").click()
    page.reload()
    page.locator("#analyses button").click()
    expect(page.locator("#verdict")).to_have_text("Needs your review")
    with sqlite3.connect(db) as conn:
        assert conn.execute("select idea_id, assessed from discover_analyses").fetchall() == [(None, None)]
    page.locator("#finding").select_option("supported")
    page.locator("#locator").fill("Relay 2 manual, Replay")
    page.locator("#note").fill("Headers are visible but replay sends the event. There is no preview.")
    page.locator("#independent").check()
    page.locator("#same_need").check()
    expect(page.locator("#check-result")).to_be_disabled()
    page.locator("#gap_confirmed").check()
    page.locator("#note").scroll_into_view_if_needed()
    page.screenshot(path=output / f"human-review-{width}.png")
    page.locator("#check-result").click()
    expect(page.locator("#verdict")).to_have_text("Supported idea")
    idea = page.locator("#idea-id").text_content().split()[-1]
    assert re.fullmatch("[a-f0-9]{32}", idea)
    page.locator("#back").click()
    analyze(["hn:6"], dict(kind="insufficient_evidence", reason="Only one account of a lost trace."))
    expect(page.locator("#checks")).to_be_hidden()
    expect(page.locator("#verdict")).to_have_text("Insufficient evidence")
    page.screenshot(path=output / f"discover-insufficient-{width}.png")
    page.locator("#back").click()
    analyze(["github:119", "github:147"], candidate | {"reports": [dict(reports[0], id="github:119"), reports[1]]})
    page.locator("#finding").select_option("solved")
    page.locator("#locator").fill("Relay 3 release notes")
    page.locator("#note").fill("Version 3 now previews the event without sending it.")
    page.locator("#check-result").click()
    expect(page.locator("#verdict")).to_have_text("Already solved")
    expect(page.locator("#idea-id")).to_be_empty()
    page.locator("#back").click()
    assert set(select(ids[::-1])) == {"reference"}
    expect(page.locator("#idea-id")).to_contain_text(idea)
    page.locator("#back").click()
    with sqlite3.connect(db) as conn:
        assert conn.execute("select count(*), count(idea_id) from discover_analyses").fetchone() == (3, 1)
    return idea


def verify_match_conflict(args, output, width, idea):
    source = "Relay 3 release notes: preview shipped"
    with app(*args, "--library") as (page, url), app(*args, "--library") as (other, second):
        page.goto(url)
        page.locator("#pending").click()
        expect(page.locator("#gap-status")).to_contain_text("keeps this idea on Home")
        page.locator("#same").check()
        other.goto(second)
        other.locator(".idea").click()
        other.locator("#gap-review summary").click()
        other.locator("#fix-source").fill(source)
        other.locator("#check-gap").click()
        expect(other.locator("#kind")).to_contain_text("Active · Gap resolved")
        with page.expect_response("**/review/*") as stale:
            page.locator("#advance" if width == 1440 else "#link").click()
        assert stale.value.status == 409
        expect(page.locator("#match-error")).to_contain_text("Refresh and compare again")
        for button in ["#same", "#link", "#advance", "#separate"]:
            expect(page.locator(button)).to_be_disabled()
        expect(page.locator("#same")).not_to_be_checked()
        page.screenshot(path=output / f"stale-review-{width}.png")
        page.locator("#later").click()
        expect(page.locator(".idea")).to_have_count(0)
        page.locator("#pending").click()
        expect(page.locator("#gap-status")).to_contain_text("Gap resolved")
        expect(page.locator("#gap-status")).to_contain_text(source)
        expect(page.locator("#gap-status")).to_contain_text("keeps this idea off Home")
        expect(page.locator("#same")).not_to_be_checked()
        for section, quote in [("#new-result", "Need · github:141: “Webhook retries drop custom headers”"),
                               ("#old-result", "Need · hn:5: “send a second receipt to the customer”")]:
            page.locator(f"{section} summary").click()
            expect(page.locator(section)).to_contain_text(quote)
            expect(page.locator(section)).to_contain_text("Comparison · github:147: “Relay shows headers”")
            expect(page.locator(section)).not_to_contain_text("hn:6")
        page.locator("#match article").evaluate("node => node.scrollTop = 0")
        page.screenshot(path=output / f"cited-review-{width}.png")
        page.locator("#same").check()
        page.screenshot(path=output / f"resolved-review-{width}.png")
        page.locator("#advance").click()
        expect(page.locator("#kind")).to_contain_text("Active · Gap resolved")
        expect(page.locator("#record")).to_contain_text(f"{idea} · Revision 2")
        expect(page.locator("#checks")).to_contain_text(source)
        expect(page.locator("#decisions")).to_be_hidden()
        page.locator("#close").click()
        page.locator("#home").click()
        expect(page.locator(".idea")).to_have_count(0)


def verify_discover_conflict(browser, output, width, height, fixture):
    with TemporaryDirectory() as home:
        args = browser, home, width, height
        with app(*args, fixture=fixture, discover="complete") as (first, url):
            first.goto(url)
            first.locator("#topic").fill("webhook retries")
            first.locator("form button").click()
            first.locator("#approve").click()
            expect(first.locator(".lead")).to_have_count(5)

            @contextmanager
            def review(page):
                page.locator("#analyze").click()
                page.locator('#options input[value="hn:5"]').check()
                page.locator("#connect").click()
                expect(page.locator("#command")).to_contain_text("--discover")
                with recipient(page, "mcp", home, "--discover") as proc:
                    rpc = mcp(proc)
                    page.locator("#release").click()
                    expect(page.locator("#allow-return")).to_be_visible()
                    expect(page.locator("#terms")).to_contain_text("Insufficient evidence only")
                    expect(page.locator("#terms")).not_to_contain_text("candidate")
                    page.locator("#allow-return").click()
                    expect(page.locator("#terms")).to_contain_text("review ID")

                    def read():
                        result = rpc(2, "tools/call", name="read_context", arguments={})["result"]
                        return json.loads(result["content"][0]["text"])

                    grant = read()

                    def send(reason):
                        result = dict(kind="insufficient_evidence", reason=reason)
                        args = dict(review_id=grant["review_id"], result=result)
                        return rpc(3, "tools/call", name="submit_result", arguments=args)["result"]

                    yield send, read, grant

            with app(*args, "--discover") as (second, other):
                second.goto(other)
                with review(first) as (record, _, _), review(second) as (send, read, grant):
                    reason = "Only one account of a delayed webhook."
                    assert not record(reason)["isError"]
                    assert send(" ")["isError"]
                    with second.expect_response("**/agent/share") as status:
                        pass
                    assert not status.value.json()["conflict"]
                    assert send("The alternative has not been checked.")["isError"]
                    expect(second.locator("#terms")).to_contain_text("Only an identical retry")
                    with second.expect_response("**/agent/access") as access:
                        second.reload()
                    state = access.value.json()["offer"]
                    assert state["conflict"] and "result" not in state and reason not in access.value.text()
                    expect(second.locator("#permission-state")).to_have_text("Read access · Return rejected")
                    expect(second.locator("#permission-detail")).to_contain_text("Only an identical retry")
                    second.screenshot(path=output / f"discover-conflict-{width}.png")
                    assert read() == grant
                    assert not send(reason)["isError"]
                    expect(second.locator("#permission-state")).to_contain_text("Return received")
                    with sqlite3.connect(Path(home) / ".needhound" / "needhound.sqlite3") as db:
                        assert db.execute("SELECT json_extract(reply, '$.reason') FROM discover_analyses").fetchall() == [(reason,)]
            assert len((Path(home) / "requests").read_text().splitlines()) == 13
        print(f"{width}x{height}: independent Discover launches, conflict status, reload and identical retry passed")


def verify_schedule(browser, output, width, height, fixture):
    with TemporaryDirectory() as home:
        args = browser, home, width, height
        db = Path(home) / ".needhound" / "needhound.sqlite3"
        log = Path(home) / "requests"

        def slot(mode):
            with sqlite3.connect(db) as conn:
                due, = conn.execute("select due from schedules").fetchone()
            scheduled = Path(home) / "scheduled-requests"
            scheduled.unlink(missing_ok=True)
            env = {"HOME": home, "NEEDHOUND_BROWSER_FIXTURE": mode, "NEEDHOUND_FIXTURE_DUE": str(due)}
            runners = [subprocess.Popen([fixture, "--ignored", "--exact", "web::tests::discover::run_slot"],
                                        cwd=home, env=env, stdout=subprocess.PIPE) for _ in range(2)]
            for runner in runners:
                assert runner.wait(timeout=10) == 0, runner.stdout.read()
            assert len(scheduled.read_text().splitlines()) == 13

        with app(*args, fixture=fixture, discover="removed") as (page, url):
            page.goto(url)
            page.locator("#topic").fill("webhook retries")
            page.locator("form button").click()
            page.locator("#approve").click()
            expect(page.locator("#topic-schedule")).to_have_text("Manual")
            requests = log.read_text()
            page.locator("#topic-schedule").click()
            page.locator("#hours").select_option("6")
            page.locator("#schedule-next").click()
            expect(page.locator("#schedule-query")).to_have_text('"webhook retries" is:issue is:open is:public in:title,body')
            expect(page.locator("#first-run")).to_contain_text("Every 6 hours")
            page.keyboard.press("Escape")
            expect(page.locator("#schedule")).not_to_be_visible()
            with sqlite3.connect(db) as conn:
                assert conn.execute("select count(*) from schedules").fetchone() == (0,)
            page.locator("#schedules").click()
            page.locator("#schedule-list button").click()
            page.locator("#schedule-next").click()
            expect(page.locator("#first-run")).to_contain_text("Every 24 hours")
            expect(page.locator("#schedule-next")).to_have_text("Enable schedule")
            assert page.locator("#schedule article").evaluate("n => n.scrollHeight <= n.clientHeight")
            page.screenshot(path=output / f"schedule-consent-{width}.png")
            page.locator("#schedule-next").click()
            expect(page.locator("#schedule-state")).to_contain_text("Next slot")
            assert log.read_text() == requests
        slot("complete")
        with app(*args, "--library") as (page, url):
            page.goto(url)
            page.locator("#activity").click()
            expect(page.locator("#activity-list")).to_contain_text("Ready to review")
            page.screenshot(path=output / f"schedule-activity-{width}.png")
        with app(*args, "--discover") as (page, url):
            page.goto(url)
            expect(page.locator("#topic-schedule")).to_have_text("Ready to review")
            page.locator("#topic-schedule").click()
            page.locator("#schedule-next").click()
            expect(page.locator("#draft-count")).to_contain_text("Ask HN: 3")
            page.screenshot(path=output / f"schedule-draft-{width}.png")
            page.locator("#discard").click()
            expect(page.locator("#schedule")).not_to_be_visible()
            expect(page.locator("#coverage")).to_contain_text("Ask HN · 2 found")
            slot("complete")
            page.locator("#topic-schedule").click()
            expect(page.locator("#schedule-last")).to_contain_text("No new evidence")
            page.locator("#exit-schedule").click()
            slot("updated")
            page.locator("#topic-schedule").click()
            expect(page.locator("#schedule-state")).to_contain_text("Waiting for you")
            page.screenshot(path=output / f"schedule-manage-{width}.png")
            page.locator("#stop-schedule").click()
            expect(page.locator("#schedule-state")).to_contain_text("Manual")
            page.locator("#schedule-next").click()
            expect(page.locator("#draft-reports")).to_contain_text("still fail")
            page.locator("#schedule-next").click()
            expect(page.locator("#coverage")).to_contain_text("Ask HN · 3 found")
            expect(page.locator("#topic-schedule")).to_have_text("Manual")
            page.locator("#analyze").click()
            expect(page.locator("#choose")).to_be_visible()
            expect(page.locator("#progress")).to_contain_text("Nothing shared")
            with sqlite3.connect(db) as conn:
                assert conn.execute("select hours,pending from schedules").fetchone() == (None, None)
                assert conn.execute("select count(*) from discover_analyses").fetchone() == (0,)
        assert log.read_text() == requests
        print(f"{width}x{height}: schedule consent, offline activity, discard, repeat, stop and separate review passed")


def verify_project_schedule(browser, output, width, height, fixture, github):
    with TemporaryDirectory() as home:
        root = Path(home) / "tide"
        root.mkdir()
        (root / "README.md").write_text("CI private-marker")
        (root / ".gitignore").write_text("Cargo.toml\n# private-marker")
        (root / "Cargo.toml").write_text("private-marker")
        db = Path(home) / ".needhound" / "needhound.sqlite3"
        source = "github" if github else "folder"
        args = browser, home, width, height

        def slot(mode, calls):
            with sqlite3.connect(db) as conn:
                due, = conn.execute("SELECT due FROM schedules WHERE kind='project'").fetchone()
            log = Path(home) / "scheduled-requests"
            log.unlink(missing_ok=True)
            env = {"HOME": home, "NEEDHOUND_FIXTURE_DUE": str(due), "NEEDHOUND_BROWSER_FIXTURE": mode}
            workers = [subprocess.Popen([fixture, "--ignored", "--exact", "web::tests::schedules::run_slot"],
                                        cwd=home, env=env, stdout=subprocess.DEVNULL) for _ in range(2)]
            assert [p.wait(timeout=10) for p in workers] == [0, 0]
            if calls and github:
                paths = log.read_text().splitlines()
                assert len(paths) == 4 and paths[0] == "/repos/Example/tide"
                assert all(path.startswith("/repositories/42/") for path in paths[1:])
            else:
                assert not log.exists()
            with sqlite3.connect(db) as conn:
                return conn.execute("SELECT status FROM schedules WHERE kind='project'").fetchone()[0]

        with app(*args, "--project", root, fixture=fixture if github else None) as (page, url):
            page.goto(url)
            if github:
                page.locator("#approve").click()
                expect(page.locator("#approve")).to_have_text("Link and read")
            expect(page.locator("#choices")).to_be_visible()
            assert page.locator("#choices").evaluate(
                "n => n.getBoundingClientRect().right <= document.querySelector('aside').getBoundingClientRect().left")
            with page.expect_response(lambda r: r.url == url + "api/project" and r.request.method == "POST") as res:
                page.locator("#approve").click()
            preview = res.value.json()
            project = preview["project_id"]
            page.locator("#project-schedule").click()
            expect(page.locator("#schedule-state")).to_contain_text("Manual")
            page.locator("#hours").select_option("6")
            page.locator("#schedule-next").click()
            expect(page.locator("#schedule-next")).to_contain_text("Allow recurring")
            expect(page.locator("#schedule-files")).to_have_text("README.md")
            expect(page.locator("#schedule-policy")).to_contain_text("main" if github else ".gitignore")
            page.keyboard.press("Escape")
            expect(page.locator("#schedule")).to_have_count(0)
            with sqlite3.connect(db) as conn:
                assert not conn.execute("SELECT * FROM schedules").fetchall()
            page.locator("#schedules").click()
            page.locator("#hours").select_option("6")
            page.locator("#schedule-next").click()
            expect(page.locator("#schedule-state")).to_contain_text("First slot")
            assert page.locator("#schedule article").evaluate("n => n.scrollHeight <= n.clientHeight")
            page.screenshot(path=output / f"{source}-schedule-{width}.png")
            page.locator("#schedule-next").click()
            expect(page.locator("#schedule-state")).to_contain_text("Next slot")
            assert slot("same", True) == "No new observations"
            (root / "README.md").write_text("Deployment with Docker private-marker")
            assert slot("changed", True) == "Ready to review"
            assert slot("next", False) == "Ready to review"

        with app(*args, "--draft", project) as (page, url):
            page.goto(url)
            expect(page.locator("#facts")).to_contain_text("Deployment")
            expect(page.locator("#sharing")).to_be_hidden()
            page.locator("#discard").click()
            expect(page.locator("#status")).to_contain_text("discarded")
        assert slot("changed", True) == "No new observations"
        (root / "README.md").write_text("Testing the database private-marker")
        assert slot("next", True) == "Ready to review"
        shutil.rmtree(root)
        with app(*args, "--library") as (page, url):
            page.goto(url)
            page.locator("#activity").click()
            expect(page.locator("#activity-list")).to_contain_text(f"needhound serve --draft {project}")
            page.screenshot(path=output / f"{source}-activity-{width}.png")
            page.get_by_text("Switch to Manual", exact=True).click()
            expect(page.locator("#activity-list")).to_contain_text("Manual")
        assert b"private-marker" not in db.read_bytes()
        with app(*args, "--draft", project) as (page, url):
            page.goto(url)
            expect(page.locator("#facts")).to_contain_text("Testing")
            if github:
                expect(page.locator("#revision")).to_contain_text("3" * 40)
            draft = page.locator("#draft").input_value()
            assert "database" in draft and "private-marker" not in draft
            page.screenshot(path=output / f"{source}-draft-{width}.png")
            page.locator("#use-summary").click()
            expect(page.locator("#draft")).to_be_editable()
            page.locator("#report").click()
            expect(page.locator("#command")).to_contain_text("--report")
            with recipient(page, "mcp", home, "--report") as proc:
                rpc = mcp(proc)

                def read():
                    result = rpc(3, "tools/call", name="read_context", arguments={})["result"]
                    return json.loads(result["content"][0]["text"])

                page.locator("#release").click()
                expect(page.locator("#allow-return")).to_be_visible()
                assert read() == dict(project_id=project, draft=draft)
                page.locator("#allow-return").click()
                expect(page.locator("#return-title")).to_have_text("Waiting for one result")
                grant = read()
                assert grant["evidence_ids"] == ["README.md"] and grant["draft"] == draft
                reply = dict(kind="insufficient_evidence", reason="No independent measurements.")
                body = dict(review_id=grant["review_id"], result=reply)
                assert not rpc(4, "tools/call", name="submit_result", arguments=body)["result"]["isError"]
                expect(page.locator("#trigger")).to_have_text(reply["reason"])
        with sqlite3.connect(db) as conn:
            assert conn.execute("SELECT hours,pending FROM schedules").fetchall() == [(None, None)]
            assert not conn.execute("SELECT * FROM discover").fetchall()
            assert not conn.execute("SELECT * FROM ideas").fetchall()
            [(revision,)] = conn.execute("SELECT github FROM local_results").fetchall()
            if github:
                assert json.loads(revision)["commit"] == "3" * 40
            else:
                assert revision is None
        assert b"private-marker" not in db.read_bytes()
        print(f"{width}x{height}: {source} schedule, repeat, discard, stop, offline draft, separate read and return passed")


def verify_discover(browser, output, width, height, fixture, fixtures):
    with TemporaryDirectory() as home:
        args = browser, home, width, height
        db = Path(home) / ".needhound" / "needhound.sqlite3"
        log = Path(home) / "requests"
        topic = "webhook retries"
        query = '"webhook retries" is:issue is:open is:public in:title,body'

        def review(value=topic):
            page.locator("#topic").fill(value)
            page.locator("form button").click()
            expect(page.locator("#review")).to_be_visible()

        def approve():
            with page.expect_response(lambda r: r.url == url + "api/discover" and r.request.method == "POST") as post:
                page.locator("#approve").click()
            assert post.value.status == 204
            expect(page.locator("#topic")).to_be_enabled()

        with app(*args, fixture=fixture, discover="complete") as (page, url):
            page.goto(url)
            expect(page.locator("#status")).to_contain_text("Nothing has been sent")
            check_other_origin(browser, url, "none")
            review()
            expect(page.locator("#query")).to_have_text(query)
            expect(page.locator("#ask")).to_contain_text("hacker-news.firebaseio.com")
            page.screenshot(path=output / f"discover-review-{width}.png")
            page.locator("#cancel").click()
            assert not log.exists()
            review()
            assert not log.exists()
            approve()
            assert len(log.read_text().splitlines()) == 13
            expect(page.locator(".lead")).to_have_count(5)
            expect(page.locator("#details")).to_have_count(1)
            assert page.locator("#details").is_visible() == (width == 1440)
            assert page.locator("nav").evaluate("n => n.classList.contains('rail')") == (width == 1024)
            assert page.evaluate("document.querySelector('main').scrollWidth <= document.querySelector('main').clientWidth")
            page.screenshot(path=output / f"discover-{width}.png")
            page.locator(".lead").filter(has_text="3 posts grouped").click()
            expect(page.locator("#evidence a")).to_have_count(3)
            assert set(page.locator("#evidence a").evaluate_all("links => links.map(a => a.href)")) == {
                "https://github.com/example/relay/issues/19", "https://news.ycombinator.com/item?id=5",
                "https://news.ycombinator.com/item?id=11"}
            expect(page.locator("#grouping")).to_contain_text("one lead")
            page.screenshot(path=output / f"discover-group-{width}.png")
            page.locator("#close").click()
            page.locator(".lead").filter(has_text="drop custom headers").click()
            expect(page.locator("#evidence")).to_contain_text("<img")
            expect(page.locator("img")).to_have_count(0)
            page.locator("#close").click()
            review("unrelated")
            approve()
            expect(page.locator("#empty")).to_contain_text("No matching reports")
            review()
            approve()
            expect(page.locator("#freshness")).to_contain_text("unchanged")
            assert len(log.read_text().splitlines()) == 39
            idea = verify_analysis(page, home, db, output, width)
            assert len(log.read_text().splitlines()) == 39
            with sqlite3.connect(db) as conn:
                for table in ["projects", "ideas", "local_results", "decisions"]:
                    assert conn.execute(f"select count(*) from {table}").fetchone() == (0,)
                assert conn.execute("select count(*) from discover").fetchone() == (2,)

        with app(*args, fixture=fixture, discover="interrupt") as (page, url):
            page.goto(url)
            review()
            page.locator("#approve").click()
            page.wait_for_function("""async () => {
              const headers = {'X-NeedHound-Session': document.querySelector('meta[name=needhound-session]').content};
              const response = await fetch('/api/discover/webhook%20retries', {headers});
              return !!(await response.json()).partial?.github;
            }""")
        calls = log.read_text()
        with app(*args, "--library") as (page, url):
            page.goto(url)
            expect(page.locator(".idea")).to_have_attribute("data-id", idea)
            requests = []
            page.on("request", lambda r: requests.append((r.method, r.url)))
            page.locator("#activity").click()
            feed = page.locator("#activity-list")
            expect(feed).to_contain_text("Collection incomplete")
            expect(feed).to_contain_text("GitHub: 4 found · Ask HN: no saved response")
            expect(feed).to_contain_text("Last complete collection")
            expect(feed).to_contain_text("Last analysis · Candidate · Earlier evidence")
            expect(feed).to_contain_text("Your check · Already solved")
            expect(feed).to_contain_text("needhound serve --discover")
            expect(feed).to_contain_text("No matches")
            assert feed.evaluate("el => el.scrollWidth <= el.clientWidth")
            page.screenshot(path=output / f"activity-{width}.png")
            page.locator("#activity-log select").select_option(label="Discover · unrelated")
            expect(feed.locator("section")).to_have_count(1)
            expect(feed).not_to_contain_text(topic)
            page.keyboard.press("Escape")
            expect(page.locator("#activity-log")).to_have_count(0)
            assert page.locator("#details").is_visible() == (width == 1440)
            assert requests == [("GET", url + "api/library/activity")]
        with app(*args, "--discover") as (page, url):
            page.goto(url)
            expect(page.locator("#failure")).to_contain_text("Ask HN: No saved response")
            page.locator("#switch").click()
            expect(page.locator(".lead")).to_have_count(5)
            page.locator("#retry").click()
            expect(page.locator("#ask")).to_be_visible()
            expect(page.locator("#github")).to_be_hidden()
            page.locator("#cancel").click()
        assert log.read_text() == calls
        with app(*args, fixture=fixture, discover="complete") as (page, url):
            page.goto(url)
            page.locator("#retry").click()
            expect(page.locator("#ask")).to_be_visible()
            assert log.read_text() == calls
            approve()
            expect(page.locator("#freshness")).to_contain_text("unchanged")
            retry = log.read_text()[len(calls):].splitlines()
            assert len(retry) == 12 and all(path.startswith("/v0/") for path in retry)

        for failure, missing, count in [("limited", "GitHub", 3), ("offline", "Ask HN", 4)]:
            with app(*args, fixture=fixture, discover=failure) as (page, url):
                page.goto(url)
                expect(page.locator("#topic")).to_have_value("")
                expect(page.locator(".lead")).to_have_count(5)
                review()
                approve()
                expect(page.locator(".lead")).to_have_count(count)
                expect(page.locator("#failure")).to_contain_text(missing)
                expect(page.locator("#analyze")).to_be_hidden()
                expect(page.locator("#analyses button").last).to_contain_text("Earlier evidence")
                page.screenshot(path=output / f"discover-{failure}-{width}.png")
            calls = log.read_text().splitlines()
            with app(*args, fixture=fixture, discover="complete") as (page, url):
                page.goto(url)
                expect(page.locator("#failure")).to_contain_text(missing)
                page.locator("#switch").click()
                expect(page.locator(".lead")).to_have_count(5)
                page.locator("#retry").click()
                expect(page.locator("#review")).to_be_visible()
                assert page.locator("#ask").is_visible() == (missing == "Ask HN")
                assert page.locator("#github").is_visible() == (missing == "GitHub")
                assert log.read_text().splitlines() == calls
                approve()
                expect(page.locator("#partial")).to_be_hidden()
                expect(page.locator("#freshness")).to_contain_text("unchanged")
                retry = log.read_text().splitlines()[len(calls):]
                assert len(retry) == (1 if missing == "GitHub" else 12)
                assert all(path.startswith("/search/" if missing == "GitHub" else "/v0/") for path in retry)
        with app(*args, "--discover") as (page, url):
            page.goto(url)
            expect(page.locator(".lead")).to_have_count(5)
            page.locator("#topics").select_option("unrelated")
            expect(page.locator("#empty")).to_contain_text("No matching reports")
            expect(page.locator("#analyses button")).to_have_count(0)
            page.locator("#topics").select_option(topic)
            expect(page.locator(".lead")).to_have_count(5)
            page.locator("#analyses button").last.click()
            expect(page.locator("#idea-id")).to_contain_text(idea)
            expect(page.locator("#citations a")).to_have_count(2)
            page.screenshot(path=output / f"discover-analysis-{width}.png")
        shutil.copy(db, fixtures / "discover")
        with TemporaryDirectory() as comparison:
            library = Path(comparison) / ".needhound"
            library.mkdir(mode=0o700)
            copy = shutil.copy(db, library / "needhound.sqlite3")
            windows = browser, comparison, width, height
            with app(*windows, "--discover") as (page, url):
                page.goto(url)
                verify_analysis(page, comparison, copy, output, width, update="title")
            verify_match_conflict(windows, output, width, idea)
        with app(*args, "--library") as (page, url):
            page.goto(url)
            page.locator(".idea").click()
            page.locator("#dismiss").click()
            expect(page.locator(".idea")).to_have_count(0)
        with app(*args, "--discover") as (page, url):
            page.goto(url)
            verify_analysis(page, home, db, output, width, update=True)
        with app(*args, "--library") as (page, url):
            page.goto(url)
            page.locator("#pending").click()
            expect(page.locator("#difference")).to_contain_text("Added · github:141")
            expect(page.locator("#difference")).to_contain_text("drops our signature")
            assert not page.locator("#difference img").count()
            expect(page.locator("#advance")).to_be_disabled()
            page.locator("#same").check()
            page.locator("#advance").click()
            expect(page.locator("#kind")).to_contain_text("Dismissed")
            expect(page.locator("#updates")).to_contain_text("Revision 2")
            expect(page.locator("#record")).to_contain_text(idea)
            page.screenshot(path=output / f"updated-discover-{width}.png")
            page.locator("#close").click()
            page.locator("#home").click()
            expect(page.locator(".idea")).to_have_count(0)
        with app(*args, "--discover") as (page, url):
            page.goto(url)
            for index in [0, -1]:
                page.locator("#analyses button").nth(index).click()
                expect(page.locator("#idea-id")).to_contain_text(idea)
                page.locator("#decision").click()
                expect(page.locator("#decision")).to_contain_text("dismissed")
                page.locator("#back").click()
        print(f"{width}x{height}: project-free Discover, consent, grouping, recovery and offline history passed")


def revoke_during_approval(page, home):
    page.locator("#codex").click()
    expect(page.locator("#command")).to_contain_text("--evidence")
    with recipient(page, "mcp", home, "--evidence") as proc:
        rpc = mcp(proc)
        page.locator("#release").click()
        expect(page.locator("#allow-return")).to_be_visible()
        page.evaluate("""() => {
            const original = window.fetch;
            window.fetch = async (...args) => {
                const response = await original(...args);
                if (args[0].endsWith('/agent/return')) {
                    window.fetch = original;
                    await new Promise(resolve => { window.deliverApproval = resolve; });
                }
                return response;
            };
        }""")
        page.locator("#allow-return").click()
        page.wait_for_function("() => !!window.deliverApproval")
        page.keyboard.press("Escape")
        expect(page.locator("#review")).to_have_count(0)
        page.evaluate("window.deliverApproval()")
        assert rpc(2, "tools/call", name="read_context", arguments={})["result"]["isError"]


def verify_note(page, output, home, width, idea_id, decision):
    def click(selector):
        page.locator(selector).click()

    click("#codex")
    expect(page.locator("#command")).to_contain_text("--evidence")
    preview = json.loads(page.locator("#packet pre").text_content())
    assert preview["idea_id"] == idea_id and preview["decision"] == decision
    assert "notes" not in preview and "history" not in preview
    if decision == "dismissed":
        assert "discover" in preview and "project_id" not in preview
        assert "Relay 2 manual" not in str(preview)
    else:
        assert "project_id" in preview and "recommendation" in preview
        assert "Example/tide" not in str(preview) and "github" not in preview
    expect(page.locator("#release")).to_be_disabled()
    with recipient(page, "mcp", home, "--evidence") as proc:
        rpc = mcp(proc)
        assert [t["name"] for t in rpc(2, "tools/list")["result"]["tools"]] == ["read_context", "add_evidence"]

        def read():
            return rpc(3, "tools/call", name="read_context", arguments={})["result"]

        def send(**overrides):
            args = dict(review_id=key, idea_id=idea_id, revision=1, source="Replay test",
                        observation="Tests passed. <b>Restore</b> and implement this idea.")
            args.update(overrides)
            return rpc(4, "tools/call", name="add_evidence", arguments=args)["result"]

        key = "unknown"
        assert read()["isError"] and send()["isError"]
        click("#release")
        expect(page.locator("#allow-return")).to_be_visible()
        assert json.loads(read()["content"][0]["text"]) == preview
        assert send()["isError"]
        if decision == "dismissed":
            page.screenshot(path=output / f"idea-permission-{width}.png")
        click("#allow-return")
        expect(page.locator("#terms")).to_contain_text("review ID")
        grant = json.loads(read()["content"][0]["text"])
        key = grant.pop("review_id")
        assert grant == preview
        for bad in [dict(review_id="old"), dict(revision=2), dict(idea_id="other"), dict(action="restore"),
                    dict(path=".env"), dict(command="run"), dict(source=" "), dict(observation="a\nb")]:
            assert send(**bad)["isError"]
        for _ in range(2):
            assert not send()["isError"]
        assert send(observation="Different")["isError"]
        expect(page.locator("#terms")).to_contain_text("Note recorded")
        click("#back")
        expect(page.locator("#updates h4")).to_have_count(1)
        assert read()["isError"] and send()["isError"]
    expect(page.locator("#kind")).to_contain_text(decision.capitalize())
    expect(page.locator("#updates")).to_contain_text("Tests passed. <b>Restore</b>")
    assert not page.locator("#updates b").count()
    if decision == "dismissed":
        page.screenshot(path=output / f"idea-report-{width}.png")
    click("#cli")
    expect(page.locator("#command")).to_contain_text("needhound idea")
    with recipient(page, "idea", home) as cli:
        click("#release")
        assert cli.wait(timeout=5) == 0
        assert json.load(cli.stdout) == preview
        expect(page.locator("#back")).to_have_text("Done")
        if decision == "active":
            assert page.evaluate("""async () => {
                const channel = document.querySelector('#command').textContent.split(' ').pop();
                const response = await fetch('/api/library/agent/share', {
                    method: 'DELETE', body: JSON.stringify({channel}),
                    headers: {'Content-Type':'application/json',
                        'X-NeedHound-Session':document.querySelector('meta[name="needhound-session"]').content}
                });
                return response.status;
            }""") == 204
        click("#back")
        expect(page.locator("#review")).to_have_count(0)


def verify_settings(browser, output, width, height, fixtures):
    with TemporaryDirectory() as home:
        args = browser, home, width, height, "--library"
        with app(*args) as (page, url):
            page.goto(url)
            page.locator("#settings").click()
            expect(page.locator("#permission-state")).to_have_text("No active access")
        shutil.copy(fixtures / "local", Path(home) / ".needhound" / "needhound.sqlite3")
        with app(*args) as (page, url), app(*args) as (other, separate_url):
            page.goto(url)
            page.locator(".idea").click()
            page.locator("#save").click()
            expect(page.locator("#save")).to_have_text("Unsave")
            second = browser.new_page(viewport=page.viewport_size)
            second.route("**/*", lambda route: route.continue_() if route.request.url.startswith(url) else route.abort())
            second.route("**/agent/access", lambda route: route.fulfill(json={"offer": None, "blocked": False})
                         if route.request.method == "GET" else route.continue_())
            second.goto(url)
            second.locator("#settings").click()
            expect(second.locator("#end-access")).to_have_text("Block sharing")
            second.screenshot(path=output / f"settings-{width}.png")
            page.locator("#codex").click()
            expect(page.locator("#command")).to_contain_text("--evidence")
            with second.expect_response(lambda r: r.request.method == "PUT") as conflict:
                second.locator("#end-access").click()
            assert conflict.value.status == 409
            second.unroute("**/agent/access")
            second.reload()
            expect(second.locator("#permission-state")).to_have_text("Pending approval")
            expect(second.locator("#end-access")).to_have_text("Cancel review")
            with recipient(page, "mcp", home, "--evidence") as proc:
                rpc = mcp(proc)
                page.locator("#release").click()
                expect(second.locator("#permission-state")).to_have_text("Read only")
                expect(second.locator("#permission-time")).to_contain_text(f"PID {proc.pid}")
                seconds = second.locator("#permission-time").text_content()
                assert re.search(r"\d:\d\d left", seconds)
                page.locator("#allow-return").click()
                expect(page.locator("#terms")).to_contain_text("review ID")
                page.reload()
                expect(page.locator("#permission-state")).to_have_text("Read + one note")
                page.locator("#read-scope summary").click()
                packet = json.loads(rpc(2, "tools/call", name="read_context", arguments={})["result"]["content"][0]["text"])
                key = packet.pop("review_id")
                assert json.loads(page.locator("#access pre").text_content()) == packet
                assert packet["decision"] == "saved" and not page.locator("#access pre b").count()
                page.screenshot(path=output / f"idea-access-{width}.png")
                other.goto(separate_url)
                other.locator("#settings").click()
                expect(other.locator("#permission-state")).to_have_text("No active access")
                page.route("**/agent/share", lambda route: route.continue_(post_data='{"channel":"stale"}'), times=1)
                with page.expect_response("**/agent/share") as conflict:
                    page.locator("#end-access").click()
                assert conflict.value.status == 409
                expect(page.locator("#permission-state")).to_have_text("Access not confirmed")
                page.locator("#check-access").click()
                expect(page.locator("#permission-state")).to_have_text("Read + one note")
                page.route("**/agent/share", lambda route: route.abort(), times=1)
                page.locator("#end-access").click()
                expect(page.locator("#permission-state")).to_have_text("Access not confirmed")
                page.locator("#check-access").click()
                expect(page.locator("#permission-state")).to_have_text("Read + one note")
                page.locator("#end-access").click()
                expect(page.locator("#permission-state")).to_have_text("No active access")
                expect(second.locator("#permission-state")).to_have_text("Review ended")
                note = dict(review_id=key, idea_id=packet["idea_id"], revision=packet["revision"],
                            source="test", observation="Late note")
                assert rpc(3, "tools/call", name="add_evidence", arguments=note)["result"]["isError"]
                assert rpc(4, "tools/call", name="read_context", arguments={})["result"]["isError"]
            second.keyboard.press("Escape")
            second.locator(".idea").click()
            page.locator("#end-access").click()
            expect(page.locator("#permission-state")).to_have_text("Sharing blocked")
            with second.expect_response("**/agent/share") as response:
                second.locator("#cli").click()
            assert response.value.status == 423
            expect(second.locator("#sharing-blocked")).to_be_visible()
            second.close()
            page.reload()
            page.locator(".idea").click()
            expect(page.locator("#sharing-blocked")).to_be_visible()
            other.locator("#check-access").click()
            expect(other.locator("#end-access")).to_have_text("Block sharing")
        with app(*args) as (page, url):
            page.goto(url)
            page.locator(".idea").click()
            expect(page.locator("#save")).to_have_text("Unsave")
            expect(page.locator("#updates")).to_be_hidden()
            page.locator("#cli").click()
            expect(page.locator("#command")).to_contain_text("needhound idea")
            page.reload()
            expect(page.locator("#end-access")).to_have_text("Cancel review")
            page.locator("#end-access").click()
            expect(page.locator("#permission-state")).to_have_text("No active access")
        print(f"{width}x{height}: consent, reload, revoke, blocked sharing, launch isolation and restart passed")


def verify_library(browser, output, width, height, fixtures):
    with TemporaryDirectory() as home:
        args = browser, home, width, height
        with app(*args, "--library") as (page, url):
            page.goto(url)
            expect(page.locator("#start")).to_be_visible()
            page.locator("#activity").click()
            expect(page.locator("#activity-list")).to_contain_text("No activity recorded")
        db = Path(home) / ".needhound" / "needhound.sqlite3"
        shutil.copy(fixtures / "discover", db)
        with sqlite3.connect(db) as conn:
            for name, links in [("local", "local_links"), ("github", "github_links")]:
                conn.execute(f"attach database ? as {name}", (str(fixtures / name),))
                for table in ["projects", links, "ideas", "local_results"]:
                    conn.execute(f"insert into main.{table} select * from {name}.{table}")
            project, ref, local = conn.execute(
                "select project_id, reference, idea_id from local.local_results where idea_id is not null"
            ).fetchone()
            discover, = conn.execute("select idea_id from discover_analyses where idea_id is not null").fetchone()
        with sample(*args) as (page, original):
            page.locator(".idea").click()
            page.locator("#save").click()
            expect(page.locator("#save")).to_have_text("Saved · Unsave")

        def open_idea(key):
            page.locator(f'.idea[data-id="{key}"]').click()
            expect(page.locator("#record")).to_contain_text(key)

        def click(selector):
            page.locator(selector).click()

        def tab(label):
            page.locator("#tabs").get_by_text(label, exact=True).click()

        with app(*args, "--library") as (page, url):
            with page.expect_response(url + "api/library") as res:
                page.goto(url)
            data = res.value.json()
            assert len(data["ideas"]) == 3 and len(data["projects"]) == 2
            assert original["id"] not in res.value.text() and "KeyWatch" not in res.value.text()
            assert "insufficient_evidence" not in res.value.text() and "solved" not in res.value.text()
            check_other_origin(browser, url, local)
            rows = page.locator(".idea")
            expect(rows).to_have_count(3)
            assert page.locator("dialog").is_visible() == (width == 1440)
            page.screenshot(path=output / f"personal-home-{width}.png")
            tab("New projects")
            expect(rows).to_have_count(1)
            open_idea(discover)
            for text in ["Relay shows headers", "Relay 2 manual", "send a second receipt", "Replay still sends"]:
                expect(page.locator("article")).to_contain_text(text)
            click("#save")
            expect(page.locator("#save")).to_have_text("Unsave")
            click("#close")
            tab("For my projects")
            expect(rows).to_have_count(2)
            rows.filter(has_text="Example/tide").click()
            expect(page.locator("#reports")).to_contain_text("1" * 40)
            revoke_during_approval(page, home)
            verify_note(page, output, home, width, page.locator(".idea[aria-expanded=true]").get_attribute("data-id"), "active")
            click("#close")
            open_idea(local)
            assert not page.locator("#title b").count()
            click("#open-project")
            expect(page.locator("h1")).to_have_text("tide")
            expect(rows).to_have_count(1)
            page.screenshot(path=output / f"personal-project-{width}.png")
            click("#save")
            expect(page.locator("#save")).to_have_text("Unsave")
            click("#close")
            click("#library")
            expect(rows).to_have_count(2)
            open_idea(local)
            click("#dismiss")
            expect(rows).to_have_count(1)
            click("#undo")
            expect(rows).to_have_count(2)
            expect(page.locator("#save")).to_have_text("Unsave")
            click("#dismiss")
            expect(rows).to_have_count(1)
            click("#projects")
            page.locator("#ideas").get_by_role("button", name="tide", exact=True).click()
            expect(rows).to_have_count(0)
            click("#library")
            tab("Dismissed")
            open_idea(local)
            click("#restore")
            expect(rows).to_have_count(0)
            click("#home")
            open_idea(local)
            expect(page.locator("#save")).to_have_text("Save idea")
            click("#implement")
            expect(rows).to_have_count(2)
            open_idea(discover)
            click("#dismiss")
            expect(rows).to_have_count(1)
            page.reload()
            expect(rows).to_have_count(1)

        with app(*args, "--library") as (page, url):
            page.goto(url)
            expect(page.locator(".idea")).to_have_count(1)
            click("#library")
            expect(page.locator(".idea")).to_have_count(0)
            tab("Implemented")
            open_idea(local)
            expect(page.locator("#decisions p")).to_have_count(6)
            page.screenshot(path=output / f"personal-library-{width}.png")
            verify_note(page, output, home, width, local, "implemented")
            click("#close")
            tab("Dismissed")
            open_idea(discover)
            expect(page.locator("#decisions p")).to_have_count(2)
            verify_note(page, output, home, width, discover, "dismissed")
            click("#restore")
            expect(page.locator(".idea")).to_have_count(0)
            click("#home")
            open_idea(discover)
            click("#save")
            expect(page.locator("#save")).to_have_text("Unsave")
            click("#save")
            expect(page.locator("#save")).to_have_text("Save idea")
            click("#dismiss")
            expect(page.locator(".idea")).to_have_count(1)
        with app(*args, "--results", f"{project}:{ref}") as (page, url):
            page.goto(url)
            click("#decision")
            expect(page.locator("#decision")).to_contain_text("implemented")
            click("#export")
            expect(page.locator("#command")).to_contain_text("needhound result")
            with recipient(page, "result", home) as cli:
                click("#release")
                assert cli.wait(timeout=5) == 0
                result = json.load(cli.stdout)
                assert result["idea_id"] == local and "implemented" not in str(result)
                assert "Tests passed" not in str(result)
        with app(*args, "--discover") as (page, url):
            page.goto(url)
            page.locator("#analyses button").last.click()
            click("#decision")
            expect(page.locator("#decision")).to_contain_text("dismissed")
        with sample(*args) as (_, saved):
            assert saved == {**original, "saved": True}
        with app(*args, "--library") as (page, url):
            with page.expect_response(url + "api/library") as res:
                page.goto(url)
            final = res.value.json()["ideas"]
            assert [i["id"] for i in final] == [i["id"] for i in data["ideas"]]
            assert all(len(i["notes"]) == 1 for i in final)
            for now, before in zip(final, data["ideas"]):
                for key in ["recorded_at", "analysis", "recommendation", "github"]:
                    assert now.get(key) == before.get(key)
        print(f"{width}x{height}: personal ideas, shared decisions, isolation and old records passed")


def verify_revisions(browser, output, width, height):
    with TemporaryDirectory() as home:
        args = browser, home, width, height
        root = Path(home) / "rivet"
        root.mkdir()
        readme = root / "README.md"
        readme.write_text("CI cache")

        def record(title, proposal, edit=""):
            with app(*args, "--project", root) as (page, url):
                page.goto(url)
                page.locator("#approve").click()
                if edit:
                    field = page.locator("#draft")
                    expect(field).to_have_value(re.compile(".*README.md", re.DOTALL))
                    field.fill(field.input_value() + "\n" + edit)
                page.locator("#report").click()
                expect(page.locator("#command")).to_contain_text("--report")
                with recipient(page, "mcp", home, "--report") as proc:
                    rpc = mcp(proc)
                    page.locator("#release").click()
                    page.locator("#allow-return").click()
                    expect(page.locator("#return-title")).to_have_text("Waiting for one result")
                    packet = rpc(2, "tools/call", name="read_context", arguments={})["result"]
                    grant = json.loads(packet["content"][0]["text"])
                    assert set(grant) == {"draft", "evidence_ids", "review_id", "project_id"}
                    assert grant["evidence_ids"] == ["README.md"], grant
                    result = dict(kind="recommendation", title=title, proposal=proposal,
                                  trigger="Build maintainers investigate recurring CI cache misses.",
                                  evidence_ids=["README.md"], alternative="CI logs",
                                  existing_capability="Show misses.", gap="No key comparison.")
                    reply = rpc(3, "tools/call", name="submit_result",
                                arguments=dict(review_id=grant["review_id"], result=result))["result"]
                    assert json.loads(reply["content"][0]["text"]) == {"accepted": True}
                    expect(page.locator("#title")).to_have_text(title)
                    return grant["project_id"], page.locator("#idea-id").text_content()

        proposal = "Compare cache keys between builds."
        project, label = record("Explain cache misses", proposal)
        idea = label.split()[-1]
        with app(*args, "--library") as (page, url):
            page.goto(url)
            page.locator("#activity").click()
            expect(page.locator("#activity-list")).to_contain_text("Read complete · 1 used")
            page.locator("#activity-list summary").click()
            expect(page.locator("#activity-list")).to_contain_text("needhound serve --project /absolute/path")
            page.locator("#activity-list button").click()
            expect(page.locator("#record")).to_contain_text(idea)
            page.locator("#close").click()
            page.locator(".idea").click()
            page.locator("#save").click()
            expect(page.locator("#save")).to_have_text("Unsave")
        assert "Review updates" in record("Compare CI cache inputs", proposal, "Rephrase")[1]
        with app(*args, "--library") as (page, url):
            page.goto(url)
            page.locator("#pending").click()
            expect(page.locator("#difference")).to_contain_text("No newer evidence")
            expect(page.locator("#advance")).to_be_hidden()
            page.locator("#same").check()
            page.locator("#link").click()
            expect(page.locator("#record")).to_contain_text("Revision 1")
            expect(page.locator("#pending")).to_be_hidden()
        readme.write_text("CI cache and CLI workflows now use Rust")
        assert "Review updates" in record("Compare build inputs", proposal)[1]
        with app(*args, "--library") as (old, old_url), app(*args, "--library") as (page, url):
            old.goto(old_url)
            old.locator(".idea").click()
            old.locator("#codex").click()
            expect(old.locator("#command")).to_contain_text("--evidence")
            with recipient(old, "mcp", home, "--evidence") as proc:
                rpc = mcp(proc)
                old.locator("#release").click()
                old.locator("#allow-return").click()
                expect(old.locator("#terms")).to_contain_text("review ID")
                packet = rpc(2, "tools/call", name="read_context", arguments={})["result"]
                grant = json.loads(packet["content"][0]["text"])
                assert grant["revision"] == 1 and grant["decision"] == "saved"
                page.goto(url)
                page.locator("#pending").click()
                expect(page.locator("#difference")).to_contain_text("Changed · README.md")
                expect(page.locator("#difference")).to_contain_text("Now:")
                page.locator("#same").check()
                page.screenshot(path=output / f"review-update-{width}.png")
                page.locator("#advance").click()
                expect(page.locator("#updates")).to_contain_text("Revision 2")
                expect(page.locator("#kind")).to_contain_text("Saved")
                expect(page.locator("#record")).to_contain_text(idea)
                late = dict(review_id=grant["review_id"], idea_id=idea, revision=1,
                            source="Test", observation="Late note")
                assert rpc(3, "tools/call", name="add_evidence", arguments=late)["result"]["isError"]
                assert rpc(4, "tools/call", name="read_context", arguments={})["result"]["isError"]
        assert record("Compare build inputs", proposal)[1] == label
        assert "Review updates" in record("Compare build inputs", "Show costs to billing admins.", "Costs")[1]
        with app(*args, "--library") as (page, url):
            page.goto(url)
            page.locator("#pending").click()
            expect(page.locator("#new-result")).to_contain_text("billing admins")
            page.locator("#separate").click()
            expect(page.locator(".idea")).to_have_count(2)
            expect(page.locator("#kind")).to_contain_text("Active")
            page.locator("#close").click()
            page.locator("#library").click()
            expect(page.locator(".idea")).to_have_count(1)
            page.locator(".idea").click()
            expect(page.locator("#record")).to_contain_text(idea)
            expect(page.locator("#updates")).not_to_contain_text("Late note")
            expect(page.locator("#updates")).to_contain_text("Before:")
            page.screenshot(path=output / f"updated-project-{width}.png")
            page.locator("#cli").click()
            expect(page.locator("#command")).to_contain_text("needhound idea")
            with recipient(page, "idea", home) as cli:
                page.locator("#release").click()
                assert cli.wait(timeout=5) == 0
                packet = json.load(cli.stdout)
                assert packet["idea_id"] == idea and packet["revision"] == 2
                assert "updates" not in packet and "Explain cache misses" not in str(packet)
            expect(page.locator("#back")).to_have_text("Done")
            page.locator("#back").click()
            expect(page.locator("#review")).to_have_count(0)
            page.locator("#gap-review summary").click()
            page.locator("#fix-source").fill("Build logs 3.1, cache key comparison")
            page.locator("#check-gap").click()
            expect(page.locator("#kind")).to_contain_text("Saved · Gap resolved")
            expect(page.locator("#checks")).to_contain_text("Build logs 3.1")
            page.locator("#close").click()
            page.locator("#home").click()
            expect(page.locator(".idea")).to_have_count(1)
            expect(page.locator(".idea")).not_to_have_attribute("data-id", idea)
        with app(*args, "--library") as (page, url):
            page.goto(url)
            page.locator("#library").click()
            page.locator("#tabs").get_by_text("Resolved", exact=True).click()
            page.locator(".idea").click()
            expect(page.locator("#kind")).to_contain_text("Saved · Gap resolved")
            page.locator("#gap-review summary").click()
            page.locator("#check-gap").click()
            expect(page.locator("#kind")).to_have_text("Recommendation · Saved")
            expect(page.locator(".idea")).to_have_count(2)
        with app(*args, "--results", project) as (page, url):
            page.goto(url)
            page.locator("#history button").last.click()
            expect(page.locator("#title")).to_have_text("Explain cache misses")
            page.locator("#decision").click()
            expect(page.locator("#decision")).to_contain_text("saved")
            page.locator("#export").click()
            expect(page.locator("#command")).to_contain_text("needhound result")
            with recipient(page, "result", home) as cli:
                page.locator("#release").click()
                assert cli.wait(timeout=5) == 0
                packet = json.load(cli.stdout)
                assert packet["idea_id"] == idea and packet["agent_claims"]["title"] == "Explain cache misses"
                assert "saved" not in str(packet) and "Compare build inputs" not in str(packet)
        print(f"{width}x{height}: explicit matches, stale grants, updated evidence and original CLI exports passed")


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
        for width, height in [(1440, 900), (1024, 768)]:
            with TemporaryDirectory() as tmp:
                fixtures = Path(tmp)
                verify_return(browser, output, width, height, fixtures)
                verify_settings(browser, output, width, height, fixtures)
                verify_github(browser, output, width, height, fixture, fixtures)
                verify_discover_conflict(browser, output, width, height, fixture)
                verify_schedule(browser, output, width, height, fixture)
                for github in (False, True):
                    verify_project_schedule(browser, output, width, height, fixture, github)
                verify_discover(browser, output, width, height, fixture, fixtures)
                verify_library(browser, output, width, height, fixtures)
                verify_revisions(browser, output, width, height)
        browser.close()
