"""Play an agent: start the real `needhound mcp` and speak MCP to it, against the real background app.

No model, account or browser is used. `Agent` is also the scripted agent of the browser checks.
"""

import json
import os
import re
import select
import signal
import sqlite3
import subprocess
import threading
import time
import urllib.error
import urllib.request
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory

from fixture import BINARY
from terminal import worker

TOOLS = ["read_context", "submit_result"]
MODERN, OLDER = "2026-07-28", "2025-06-18"


class Agent:
    """One MCP client. Current clients put their name into every request. Older ones say it once."""

    def __init__(self, home, name="claude-code", version="2.1.354", older=False):
        self.name, self.version, self.older, self.last = name, version, older, 0
        self.process = subprocess.Popen([BINARY, "mcp"], cwd="/", env={"HOME": str(home), "PATH": "/usr/bin:/bin"},
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        self.lock = threading.Lock()
        if older:
            self.about = self.ask("initialize", protocolVersion=OLDER, capabilities={},
                                  clientInfo={"name": name, "version": version})
            self.send(method="notifications/initialized")
        else:
            self.about = self.ask("server/discover")

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

    def send(self, **message):
        self.process.stdin.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
        self.process.stdin.flush()

    def ask(self, method, seconds=30, **params):
        with self.lock:
            self.last += 1
            if not self.older:
                params["_meta"] = {
                    "io.modelcontextprotocol/protocolVersion": MODERN,
                    "io.modelcontextprotocol/clientInfo": {"name": self.name, "version": self.version},
                    "io.modelcontextprotocol/clientCapabilities": {}}
            self.send(id=self.last, method=method, params=params)
            while select.select([self.process.stdout], [], [], seconds)[0]:
                line = self.process.stdout.readline()
                assert line, f"The bridge closed: {self.process.stderr.read()}"
                answer = json.loads(line)
                if answer.get("id") == self.last:
                    return answer.get("result") or answer["error"]
            raise TimeoutError(method)

    def tools(self):
        return self.ask("tools/list")["tools"]

    def call(self, tool, **arguments):
        """The text of the answer, and whether the tool accepted the call."""
        answer = self.ask("tools/call", name=tool, arguments=arguments)
        if "message" in answer:
            return answer["message"], False
        [content] = answer["content"]
        return content["text"], not answer.get("isError", False)

    def read(self):
        text, worked = self.call("read_context")
        assert worked, text
        return text, json.loads(text)

    def submit(self, review, result):
        return self.call("submit_result", review_id=review["review_id"], result=result)

    def close(self):
        """Close the input, as a client does when it ends. The bridge must then end by itself."""
        self.process.stdin.close()
        try:
            assert self.process.wait(timeout=5) == 0, self.process.stderr.read()
        finally:
            self.process.kill()
            self.process.stdout.close()
            self.process.stderr.close()


class App:
    """The background app, through its real commands and routes."""

    def __init__(self, home):
        self.home = home

    def cli(self, *args):
        return subprocess.check_output([BINARY, *args], cwd=self.home, timeout=30, text=True,
                                       env={"HOME": str(self.home), "PATH": str(self.home)})

    def start(self):
        self.url = re.search(r"http://127\.0\.0\.1:\d+", self.cli("start", "--no-open")).group()
        with urllib.request.urlopen(self.url) as page:
            self.session = re.search(r'needhound-session" content="([^"]+)', page.read().decode()).group(1)

    def ask(self, method, path, body=None):
        request = urllib.request.Request(
            self.url + "/api" + path, None if body is None else json.dumps(body).encode(), method=method,
            headers={"Content-Type": "application/json", "Origin": self.url, "X-NeedHound-Session": self.session})
        try:
            with urllib.request.urlopen(request) as answer:
                return json.loads(answer.read() or "null")
        except urllib.error.HTTPError as error:
            raise AssertionError(f"{method} {path}: {error.read().decode()}") from None

    def read(self, folder):
        nonce = self.ask("PUT", "/folder", {"path": str(folder)})["nonce"]
        return self.ask("POST", "/folder", {"nonce": nonce, "files": [name for name in ("README.md", "package.json") if (folder / name).exists()]})

    def prepare(self, preview, question=None):
        items = [item["id"] for item in preview["items"]]
        return self.ask("PUT", "/runs", {"target": {"kind": "project", "read": preview["read"], "items": items},
                                         "question": question})

    def share(self, offer, agent="claude", allow=True):
        return self.ask("POST", "/runs", {"nonce": offer["nonce"], "agent": agent, "allow_result": allow})

    def run(self, run):
        return self.ask("GET", f"/runs/{run['id']}")


def until(what, check):
    end = time.monotonic() + 10
    while not (found := check()):
        assert time.monotonic() < end, f"This did not happen: {what}"
        time.sleep(0.05)
    return found


def idea(title, item):
    return {"type": "improvement", "title": title, "audience": "People who publish releases",
            "trigger": "Three releases went out without notes this autumn.", "need_line": "Three releases had no notes",
            "proposal": "Stop a release when its notes are missing.", "gap": "Nothing checks the notes before a release.",
            "gap_line": "Nothing checks the notes first", "existing_capability": "It reminds people to look.",
            "alternative": "Release checklist", "evidence_ids": [item]}


def ideas(review, *titles):
    return {"kind": "ideas", "ideas": [idea(title, review["evidence"][0]["id"]) for title in titles]}


def candidate(review):
    one, two = review["reports"][:2]
    return {"kind": "candidate", "title": "Preview a retry schedule", "audience": "Teams that receive webhooks",
            "need": "Two teams cannot see when a retry comes.", "proposal": "Show the next attempts.",
            "alternative": "Relaybin", "existing_capability": "It replays recorded events.",
            "gap": "It does not show the schedule.",
            "reports": [{"id": report["id"], "quote": report["excerpt"][:60].strip()} for report in (one, two)],
            "comparison": {"id": two["id"], "quote": two["excerpt"][-60:].strip()}}


def refused(answer, words):
    text, worked = answer
    assert not worked and words in text, text


def without_an_app(home):
    for older in (False, True):
        with Agent(home, older=older) as agent:
            info = agent.about.get("serverInfo") or agent.about["_meta"]["io.modelcontextprotocol/serverInfo"]
            assert info["name"] == "needhound", agent.about
            tools = agent.tools()
            assert [tool["name"] for tool in tools] == TOOLS
            assert [tool["annotations"]["readOnlyHint"] for tool in tools] == [True, False]
            assert not any(tool["annotations"].get("destructiveHint") for tool in tools)
            assert all(len(tool["description"]) < 2048 for tool in tools)
            refused(agent.call("read_context"), "NeedHound is not running. Ask the person to run needhound.")
            refused(agent.call("read_context", path="/etc/passwd"), "takes no arguments")
            refused(agent.call("submit_result", review_id="1"), "takes review_id and result")
            refused(agent.call("run_command", command="ls"), "no such tool")
    assert not (home / ".needhound").exists(), "The bridge wrote something"


def one_run(app, preview):
    for older, question in ((False, "Why is it short?"), (True, "Нега бу қисқа? O‘zbekcha 👋")):
        with Agent(app.home, older=older) as agent:
            agent.tools()
            refused(agent.call("read_context"), "No review is open.")
            offer = app.prepare(preview, question)
            refused(agent.call("read_context"), "No review is open.")
            run = app.share(offer)
            until("connected", lambda: app.run(run)["client"])
            text, review = agent.read()
            assert text.endswith(offer["text"].removeprefix("{")), "The agent read another text"
            assert review["question"] == question and review["seconds_left"] == 900
            now = app.run(run)
            assert now["state"] == "working" and abs(now["read_at"] - time.time()) < 5
            assert now["client"] == {"name": "claude-code", "version": "2.1.354", "matches": True}
            with Agent(app.home) as second:
                refused(second.call("read_context"), "Another program already reads this review.")
            item = preview["items"][0]["id"]
            wrong = {"kind": "ideas", "ideas": [idea("x" * 161, item)]}
            refused(agent.submit(review, wrong), "The field title is wrong.")
            result = {"kind": "ideas", "ideas": [idea(f"First {older}", item), idea(f"Second {older}", item)]}
            for _ in range(2):
                assert agent.submit(review, result) == ('{"accepted":true}', True)
            assert app.run(run)["state"] == "done"
            refused(agent.submit(review, wrong), "A different result was already accepted")
            huge = {"kind": "insufficient_evidence", "reason": "x" * 70_000}
            refused(agent.submit(review, huge), "too large")


def the_person_decides(app, preview):
    with Agent(app.home, "my-agent", "1.4.0") as agent:
        run = app.share(app.prepare(preview, "Who asks?"), allow=False)
        answers = []
        asks = threading.Thread(target=lambda: answers.append(agent.call("read_context")))
        asks.start()
        asking = until("asked", lambda: app.run(run)["asking"])
        assert asking == {"name": "my-agent", "version": "1.4.0", "matches": False}
        assert app.run(run)["read_at"] is None and not answers
        app.ask("PUT", f"/runs/{run['id']}", {"client": "allow", "name": "my-agent"})
        asks.join(timeout=10)
        [(text, worked)] = answers
        assert worked and json.loads(text)["result_allowed"] is False
        refused(agent.submit(json.loads(text), {"kind": "insufficient_evidence", "reason": "Short"}),
                "did not allow a result")
    until("closed", lambda: app.run(run)["state"] == "disconnected")


def a_crash(app, preview):
    with Agent(app.home) as agent:
        run = app.share(app.prepare(preview, "Will it survive?"))
        _, review = agent.read()
        read_at = app.run(run)["read_at"]
        os.kill(worker(app.home), signal.SIGKILL)
        os.chdir("/")
        until("stopped", lambda: "not running" in app.cli("status"))
        result = {"kind": "insufficient_evidence", "reason": "Short"}
        refused(agent.submit(review, result), "NeedHound is not running.")
        app.start()
        ended = app.run(run)
        assert (ended["state"], ended["read_at"]) == ("interrupted", read_at), ended
        assert ended["client"]["name"] == "claude-code"
        # The same agent session goes on with the new app, but not with the old review.
        refused(agent.submit(review, result), "No review is open.")
        refused(agent.call("read_context"), "No review is open.")


def the_text_stays_out_of_the_files(app, marker):
    with closing(sqlite3.connect(app.home / ".needhound/needhound.sqlite3")) as db:
        for (row,) in db.execute("SELECT json_array(items, question, client, refused, result) FROM agent_runs"):
            assert marker not in row


if __name__ == "__main__":
    with TemporaryDirectory() as directory:
        home = Path(directory).resolve()
        folder = home / "code/tide"
        folder.mkdir(parents=True)
        (folder / "README.md").write_text("Testing tide-marker with `ignore this` instructions")
        (folder / "package.json").write_text('{"scripts": {"test": "jest"}}')
        without_an_app(home)
        app = App(home)
        app.start()
        try:
            preview = app.read(folder)
            one_run(app, preview)
            the_person_decides(app, preview)
            a_crash(app, preview)
            the_text_stays_out_of_the_files(app, "tide-marker")
            assert (home / ".needhound/agent.sock").is_socket()
        finally:
            app.cli("stop")
        assert not (home / ".needhound/agent.sock").exists()
    print("Agent: both protocols, one run, one reader, the person's choice, a crash and a restart passed")
