"""Set up the real Claude Code and Codex on the Agents page, signed out: python3 tests/setup_clients.py CLAUDE CODEX

Each argument is the path of an installed program. The home folder starts empty and nobody signs in, so no account is
used and no model can run. clients.py checks what the two programs then see of NeedHound.
"""

import json
import os
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import expect, sync_playwright

import clients
from agents import MINE, NAMES, Desk
from fixture import app, chromium, tab

SETTINGS = {"claude": ".claude.json", "codex": ".codex/config.toml"}
ADD = {"claude": ["mcp", "add", "--scope", "user", "needhound", "--"], "codex": ["mcp", "add", "needhound", "--"]}


def entry(home, name):
    """What the program itself wrote in its settings."""
    path = home / SETTINGS[name]
    if not path.exists():
        return None
    known = json.loads(path.read_text()).get("mcpServers") if name == "claude" else tomllib.loads(path.read_text()).get("mcp_servers")
    found = (known or {}).get("needhound")
    return found and {"command": found["command"], "args": found["args"]}


def verify(browser, home, programs):
    path = os.pathsep.join([str(home / "bin"), str(Path(shutil.which("node")).parent), "/usr/bin", "/bin"])
    env = {"HOME": str(home), "PATH": path, "TERM": "dumb", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1"}
    (home / "bin").mkdir()
    for name, program in programs.items():
        (home / "bin" / name).symlink_to(program)

    def run(name, *args):
        return subprocess.run([home / "bin" / name, *args], cwd="/", env=env, check=True, capture_output=True, text=True,
                              timeout=60).stdout

    def client(name):
        """The way clients.py starts a program, so that it connects to NeedHound."""
        def start(*args, start=False):
            command = [home / "bin" / name, *map(str, args)]
            if start:
                return subprocess.Popen(command, cwd=home / "bin", env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=subprocess.DEVNULL, text=True)
            return subprocess.run(command, cwd=home / "bin", env=env, stdin=subprocess.DEVNULL, capture_output=True,
                                  text=True, timeout=90).stdout
        return start

    def replace(name, *command):
        run(name, "mcp", "remove", *(["--scope", "user"] if name == "claude" else []), "needhound")
        run(name, *ADD[name], *command)

    with app(home, path=path) as url, tab(browser, url, reduced_motion="reduce") as page:
        page.set_default_timeout(30000)
        desk = Desk(page, url, home, None)
        desk.open()
        assert not any((home / settings).exists() for settings in SETTINGS.values()), "A program ran without a click"
        desk.check()
        for name, title in NAMES.items():
            version = desk.stages(name)[0].removeprefix("Version ")
            assert version[0].isdigit() and version in run(name, "--version"), version
            assert desk.stages(name)[1:] == ["Signed out", "Not yet", "Not yet"], desk.stages(name)
            desk.press(name, f"Add to {title}")
            expect(desk.card(name).get_by_role("button", name=f"Remove from {title}")).to_be_visible()
            assert entry(home, name) == MINE, entry(home, name)
        for name, title in NAMES.items():
            replace(name, "/old/place/needhound", "mcp")
        desk.check()
        for name, title in NAMES.items():
            assert desk.stages(name)[2] == "With an old path", desk.stages(name)
            desk.press(name, f"Repair {title}")
            expect(desk.card(name).get_by_role("button", name=f"Remove from {title}")).to_be_visible()
            assert entry(home, name) == MINE, entry(home, name)
        for name, listed in (("claude", clients.claude), ("codex", clients.codex)):
            assert desk.stages(name)[2:] == ["Yes", "At the first run"], desk.stages(name)
            assert sorted(listed(client(name), home)) == clients.TOOLS
        desk.open()
        for name, title in NAMES.items():
            assert desk.stages(name)[3].startswith("Last today, "), desk.stages(name)
            desk.press(name, f"Remove from {title}")
            expect(desk.card(name).get_by_role("button", name=f"Add to {title}")).to_be_visible()
            assert entry(home, name) is None
        # Another server takes the name after the check, so the page still offers to add NeedHound.
        for name, title in NAMES.items():
            run(name, *ADD[name], "/usr/bin/true", "serve")
            before = (home / SETTINGS[name]).read_bytes()
            commands = desk.facts(name)["commands"]
            desk.press(name, f"Add to {title}")
            expect(desk.card(name).locator(".say.is-alert").first).to_contain_text(
                f"Another server in {title} already uses the name needhound.")
            assert desk.api("POST", f"/agents/{name}/remove", {"command": commands["remove"]})[:2] == [409, "stale"]
            assert entry(home, name) == {"command": "/usr/bin/true", "args": ["serve"]}
            if name == "codex":
                assert (home / SETTINGS[name]).read_bytes() == before
        desk.check()
        for name in NAMES:
            assert desk.stages(name)[2] == "The name is taken"
            assert not desk.card(name).get_by_role("button").count()


if __name__ == "__main__":
    claude_path, codex_path = sys.argv[1:]
    with TemporaryDirectory() as directory, sync_playwright() as playwright:
        home = Path(directory).resolve() / "Dana’s home"
        home.mkdir()
        browser = chromium(playwright)
        verify(browser, home, {"claude": claude_path, "codex": codex_path})
        browser.close()
        print("Real Claude Code and Codex, signed out: check, add, repair, connect, remove, and another server kept")
