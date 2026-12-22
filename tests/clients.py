"""Connect the real Claude Code and Codex, signed out, in an empty home folder: python3 tests/clients.py [FOLDER]

npm installs both programs in a temporary folder, or in FOLDER to keep them for the next run. Nobody signs in, so no
account is used and no model can run. The versions are fixed, because the output of these programs changes.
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

from agents import MINE, NAMES, Desk
from fixture import app, chromium, tab

VERSIONS = {"claude": ("@anthropic-ai/claude-code", "2.1.354"), "codex": ("@openai/codex", "0.179.0")}
SETTINGS = {"claude": ".claude.json", "codex": ".codex/config.toml"}
ADD = {"claude": ["mcp", "add", "--scope", "user", "needhound", "--"], "codex": ["mcp", "add", "needhound", "--"]}


def install(folder):
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "package.json").write_text('{"private": true}')
    subprocess.check_call(["npm", "install", "--no-audit", "--no-fund", "--loglevel=error",
                           *(f"{package}@{version}" for package, version in VERSIONS.values())], cwd=folder)


def entry(home, name):
    """What the program itself wrote in its settings."""
    path = home / SETTINGS[name]
    if not path.exists():
        return None
    known = json.loads(path.read_text()).get("mcpServers") if name == "claude" else tomllib.loads(path.read_text()).get("mcp_servers")
    found = (known or {}).get("needhound")
    return found and {"command": found["command"], "args": found["args"]}


def verify(browser, home, path):
    def run(name, *args):
        subprocess.run([name, *args], cwd="/", env={"HOME": str(home), "PATH": path}, check=True, capture_output=True,
                       timeout=60)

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
            assert desk.stages(name) == [f"Version {VERSIONS[name][1]}", "Signed out", "Not yet", "Not yet"], desk.stages(name)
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
        for name, title in NAMES.items():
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
    with TemporaryDirectory() as directory, sync_playwright() as playwright:
        folder = Path(directory).resolve()
        clients = Path(sys.argv[1]).resolve() if sys.argv[1:] else folder / "clients"
        install(clients)
        home = folder / "Dana’s home"
        home.mkdir()
        node = Path(shutil.which("node")).parent
        browser = chromium(playwright)
        verify(browser, home, os.pathsep.join([str(clients / "node_modules/.bin"), str(node), "/usr/bin", "/bin"]))
        browser.close()
        print("Real Claude Code and Codex, signed out: check, add, repair, remove, and another server kept")
