"""Connect the real Claude Code and Codex, signed out, in an empty home folder: python3 tests/clients.py CLAUDE CODEX

Each argument is the path of an installed program. Nobody signs in and no model can answer. Each client must list
exactly the two NeedHound tools, and NeedHound must see it connect without giving it the text.
"""

import json
import os
import select
import sqlite3
import subprocess
import sys
import time
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory

from agent import TOOLS, App, until
from fixture import BINARY


def claude(run, home):
    run("mcp", "add", "--scope", "user", "needhound", "--", BINARY, "mcp")
    printed = run("-p", "/context", "--output-format", "stream-json", "--verbose")
    first = next(line for line in map(json.loads, printed.splitlines()) if line.get("subtype") == "init")
    return [tool.removeprefix("mcp__needhound__") for tool in first["tools"] if "needhound" in tool]


def codex(run, home):
    run("mcp", "add", "needhound", "--", BINARY, "mcp")
    server = run("app-server", start=True)
    try:
        def ask(number, method, **params):
            server.stdin.write(json.dumps({"id": number, "method": method, "params": params}) + "\n")
            server.stdin.flush()
            while select.select([server.stdout], [], [], 30)[0]:
                answer = json.loads(server.stdout.readline())
                if answer.get("id") == number:
                    return answer["result"]
            raise TimeoutError(method)

        ask(1, "initialize", clientInfo={"name": "needhound-check", "title": None, "version": "1"})
        end = time.monotonic() + 30
        while time.monotonic() < end:
            for one in ask(2, "mcpServerStatus/list")["data"]:
                if one["name"] == "needhound" and one["tools"]:
                    return list(one["tools"])
            time.sleep(0.5)
        raise TimeoutError("No tools")
    finally:
        server.terminate()
        server.wait(timeout=5)


def check(app, preview, program, agent, listed):
    home, folder = app.home, app.home / "empty"
    folder.mkdir(exist_ok=True)
    env = {"HOME": str(home), "PATH": os.environ["PATH"], "TERM": "dumb",
           "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1"}

    def run(*args, start=False):
        command = [program, *map(str, args)]
        if start:
            return subprocess.Popen(command, cwd=folder, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                    stderr=subprocess.DEVNULL, text=True)
        return subprocess.run(command, cwd=folder, env=env, stdin=subprocess.DEVNULL, capture_output=True,
                              text=True, timeout=90).stdout

    version = run("--version").strip()
    shared = app.share(app.prepare(preview, f"Does {agent} see it?"), agent)
    tools = listed(run, home)
    assert sorted(tools) == TOOLS, tools
    until("ended", lambda: app.run(shared)["client"] is None)
    ended = app.run(shared)
    assert ended["state"] == "waiting" and ended["read_at"] is None, ended
    with closing(sqlite3.connect(home / ".needhound/needhound.sqlite3")) as db:
        [(seen,)] = db.execute("SELECT value FROM settings WHERE key=?", (f"seen_{agent}",))
    assert json.loads(seen)["version"] in version, seen
    app.ask("POST", f"/runs/{shared['id']}/stop", {})
    print(f"{version}, as {json.loads(seen)['name']}: connected and listed {' and '.join(sorted(tools))}")


if __name__ == "__main__":
    claude_path, codex_path = sys.argv[1:]
    with TemporaryDirectory(dir=Path.home()) as directory:
        home = Path(directory).resolve()
        (home / "code").mkdir()
        (home / "code/README.md").write_text("A signed-out client never reads this")
        app = App(home)
        app.start()
        try:
            preview = app.read(home / "code")
            check(app, preview, claude_path, "claude", claude)
            check(app, preview, codex_path, "codex", codex)
        finally:
            app.cli("stop")
