"""Connect Claude Code and Codex with stand-in programs, in the real app: python3 tests/agents.py [firefox webkit]

Every state of S55 is reached the way a person reaches it. setup_clients.py does the setup with the two
real programs.
"""

import json
import sqlite3
import subprocess
import sys
import time
from contextlib import closing, contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import expect, sync_playwright

from audit import audit
from fake_agents import EMAIL, SECRET, calls, change, install, order
from fixture import BINARY, app, chromium, tab

MINE = {"command": str(BINARY), "args": ["mcp"]}
CHECKED = [["--version"], ["auth", "status"], ["mcp", "get", "needhound"], ["--version"], ["login", "status"],
           ["mcp", "get", "needhound", "--json"]]
FOREIGN = {
    "claude": [{"command": "/usr/bin/other", "args": ["mcp"]}, {"command": "/opt/needhound", "args": ["serve"]},
               {"http": "https://mcp.example/needhound"},
               {**MINE, "scope": "Local config (private to you in this project)"}],
    "codex": [{"command": "npx", "args": ["-y", "needhound"]}, {"command": "/opt/needhound", "args": ["mcp", "3"]},
              {"http": "https://mcp.example/needhound"}],
}
NAMES = {"claude": "Claude Code", "codex": "Codex"}
STEPS = ["Installed", "Signed in", "Added to its settings", "Connected to NeedHound"]


class Desk:
    """The Agents page, with the words that a check needs."""

    def __init__(self, page, url, home):
        self.page, self.url, self.home = page, url, home

    def open(self, query=""):
        self.page.goto(f"{self.url}/settings/agents{query}")
        expect(self.page.get_by_role("heading", level=1, name="Agents")).to_be_visible()

    def card(self, name):
        return self.page.get_by_role("region", name=NAMES[name], exact=True)

    def check(self):
        self.page.get_by_role("button", name="Check this computer").click()
        expect(self.page.get_by_role("button", name="Check this computer")).to_be_visible(timeout=30000)

    def press(self, card, name):
        # The app drops a second press in the same place within 500 ms.
        self.page.wait_for_timeout(520)
        self.card(card).get_by_role("button", name=name).click()

    def stages(self, name):
        steps = self.card(name).get_by_role("list", name=f"{NAMES[name]} setup").get_by_role("listitem").all_text_contents()
        return [text.removeprefix(step) for text, step in zip(steps, STEPS, strict=True)]

    def look(self, name):
        """One numbered state of the design is open. Nobody may be left out of it."""
        audit(self.page)

    def api(self, method, path, body=None):
        return self.page.evaluate("""async ([method, path, body]) => {
            const { api } = await import('/assets/js/api.js')
            try { return [200, await api(method, path, body ?? undefined)] } catch (error) { return [error.status, error.code, error.message] }
        }""", [method, path, body])

    def facts(self, name):
        return next(one for one in self.api("GET", "/agents")[1] if one["agent"] == name)


def changes(desk):
    """The calls that change the settings of a program."""
    return [one for one in calls(desk.home) if one[1][:2] in (["mcp", "add"], ["mcp", "remove"])]


def nothing_starts_without_a_click(desk):
    """S55.1 and S55.12, then S55.3 when no program is there."""
    desk.open()
    expect(desk.page.locator("main")).to_contain_text("Not checked yet.")
    for name in NAMES:
        assert desk.stages(name) == ["Not checked"] * 3 + ["Not yet"], desk.stages(name)
    desk.look("S55.1")
    desk.page.get_by_text("Show it as settings text").click()
    settings = json.loads(desk.page.get_by_text("mcpServers").inner_text())
    assert settings == {"mcpServers": {"needhound": MINE}}
    desk.look("S55.12")
    desk.page.reload()
    desk.open("?check=1")
    desk.page.wait_for_timeout(500)
    assert not calls(desk.home), "Opening the page started a program"
    names = desk.home / "agents-hidden"
    (desk.home / "bin").rename(names)
    desk.check()
    for name in NAMES:
        assert desk.stages(name)[0] == "Not found by NeedHound"
        expect(desk.card(name)).to_contain_text("NeedHound looks only where the terminal that started it looks.")
        expect(desk.card(name).get_by_role("link", name=f"Install {NAMES[name]}")).to_be_visible()
        assert not desk.card(name).get_by_role("button").count(), "It offers a program that is not there"
    desk.look("S55.3")
    names.rename(desk.home / "bin")


def check_and_sign_in(desk):
    """S55.2, S55.4, S55.11 and the other answers about an account."""
    for name in NAMES:
        change(desk.home, name, signed=None, slow={"version": 2})
    desk.page.get_by_role("button", name="Check this computer").click()
    expect(desk.page.get_by_text("Checking this computer")).to_be_visible()
    assert desk.api("POST", "/agents/check", {})[:2] == [423, "busy"], "Two checks ran at once"
    expect(desk.card("claude")).to_contain_text("Signed out")
    ran = calls(desk.home)
    assert sorted(args for _, args, _ in ran) == sorted(CHECKED), ran
    assert {folder for _, _, folder in ran} == {"/"}, "A program ran inside a folder of the person"
    for name in NAMES:
        change(desk.home, name, slow={})
        expect(desk.card(name)).to_contain_text(f"Run {name} in a terminal, then check again. NeedHound never sees your account.")
        assert desk.stages(name)[1:3] == ["Signed out", "Not yet"]
    desk.look("S55.4")
    for signed, stage, text in [
        ("api_key", "With an API key", "This agent uses an API key. Runs may be billed separately."),
        ("provider", "Through a cloud provider", "This agent uses a cloud provider. Runs may be billed there."),
        ("broken", "Unknown", "calls no model"), ("plan", "With an account", "calls no model"),
    ]:
        for name in NAMES:
            change(desk.home, name, signed=signed)
        desk.check()
        for name in NAMES:
            assert desk.stages(name)[1] == stage
            expect(desk.card(name)).to_contain_text(text)
        if signed != "plan":
            desk.look({"api_key": "S55.11", "provider": "S55.x4"}.get(signed, "S55-unknown"))
        kept = json.dumps(desk.api("GET", "/agents")) + desk.page.content()
        for file in (desk.home / ".needhound").iterdir():
            if file.is_file():
                kept += file.read_bytes().decode("latin-1")
        for private in (EMAIL, SECRET, "Private Example", "max\""):
            assert private not in kept, f"NeedHound kept {private}"


def add_and_remove(desk):
    """S55.5, S55.9 and S55.7, then the removal."""
    desk.look("S55.5")
    for name, title in NAMES.items():
        shown = desk.card(name).get_by_role("code").inner_text()
        change(desk.home, name, fail={"add": "\x1b[31merror:\x1b[0m the settings file is read-only"})
        desk.press(name, f"Add to {title}")
        alert = desk.card(name)
        expect(alert).to_contain_text(f"The command failed. Nothing was added. {title} said:")
        expect(alert).to_contain_text("error: the settings file is read-only")
        expect(alert.locator(":focus")).to_contain_text("The command failed.")
        assert order(desk.home, name)["entry"] is None
        if name == "claude":
            desk.look("S55.9")
        change(desk.home, name, fail={}, slow={"add": 1})
        calls(desk.home)
        desk.page.wait_for_timeout(520)
        desk.card(name).get_by_role("button", name=f"Add to {title}").dblclick()
        expect(desk.page.get_by_role("region", name="Messages")).to_contain_text(f"{title} knows NeedHound now.")
        expect(desk.page.locator(".side-agent")).to_contain_text("Connected, not seen yet")
        added = [args for _, args, _ in changes(desk)]
        assert [" ".join([name, *args]) for args in added] == [shown], added
        assert order(desk.home, name)["entry"] == MINE
        assert desk.stages(name)[2:] == ["Yes", "At the first run"]
        change(desk.home, name, slow={})
    desk.look("S55.7")
    for name, title in NAMES.items():
        change(desk.home, name, fail={"remove": "error: busy"})
        desk.press(name, f"Remove from {title}")
        expect(desk.card(name)).to_contain_text(f"Nothing was removed. {title} said:")
        assert order(desk.home, name)["entry"] == MINE
        change(desk.home, name, fail={})
        desk.press(name, f"Remove from {title}")
        expect(desk.page.get_by_role("region", name="Messages")).to_contain_text(f"NeedHound was removed from {title}.")
        assert order(desk.home, name)["entry"] is None
    expect(desk.page.locator(".side-agent")).to_contain_text("No agent connected")


def repair(desk):
    """S55.6, a repair that stops half way, and an entry that the person turned off."""
    old = {"command": "/old/place/needhound", "args": ["mcp"]}
    for name in NAMES:
        change(desk.home, name, entry=old)
    # The page still offers Add. Codex would replace the old entry without a question.
    commands = {name: desk.facts(name)["commands"] for name in NAMES}
    for name, title in NAMES.items():
        status, code, message = desk.api("POST", f"/agents/{name}/add", {"command": commands[name]["add"]})
        assert (status, code) == (409, "stale") and "Repair it instead" in message
        assert order(desk.home, name)["entry"] == old
    desk.check()
    for name, title in NAMES.items():
        assert desk.stages(name)[2] == "With an old path"
        expect(desk.card(name)).to_contain_text(f"NeedHound moved since you added it, so {title} cannot start it.")
    desk.look("S55.6")
    calls(desk.home)
    change(desk.home, "codex", fail={"add": "error: the disk is full"})
    desk.press("codex", "Repair Codex")
    expect(desk.card("codex")).to_contain_text(
        "The old entry is gone, and the new one was not added. Codex said:")
    expect(desk.card("codex").get_by_role("button", name="Add to Codex")).to_be_visible()
    desk.look("S55.x5")
    change(desk.home, "codex", fail={})
    desk.press("codex", "Add to Codex")
    desk.press("claude", "Repair Claude Code")
    for name in NAMES:
        expect(desk.card(name).get_by_role("button", name=f"Remove from {NAMES[name]}")).to_be_visible()
        assert order(desk.home, name)["entry"] == MINE
    # A link to this program is not an old path.
    link = desk.home / "needhound"
    link.symlink_to(BINARY)
    change(desk.home, "claude", entry={"command": str(link), "args": ["mcp"]})
    change(desk.home, "codex", entry={**MINE, "off": True})
    desk.check()
    assert desk.stages("claude")[2] == "Yes"
    assert desk.stages("codex")[2] == "Turned off there"
    desk.look("S55.x3")
    for name in NAMES:
        change(desk.home, name, entry=None)


def never_touch_another_server(desk):
    """S55.10. The entry of someone else survives every press, also one that comes before the page knows."""
    for name, title in NAMES.items():
        commands = desk.facts(name)["commands"]
        for foreign in FOREIGN[name]:
            change(desk.home, name, entry=None)
            desk.check()
            calls(desk.home)
            change(desk.home, name, entry=foreign)
            desk.press(name, f"Add to {title}")
            alert = desk.card(name)
            expect(alert).to_contain_text(f"Another server in {title} already uses the name needhound.")
            for verb in ("add", "remove"):
                assert desk.api("POST", f"/agents/{name}/{verb}", {"command": commands[verb]})[:2] == [409, "stale"]
            assert not changes(desk), f"NeedHound changed the entry {foreign}"
            assert order(desk.home, name)["entry"] == foreign
            desk.check()
            assert desk.stages(name)[2] == "The name is taken"
            assert not desk.card(name).get_by_role("button").count()
    desk.look("S55.10")
    # A command that is not the one on the screen does nothing.
    for name in NAMES:
        change(desk.home, name, entry=None)
        for verb in ("add", "remove"):
            assert desk.api("POST", f"/agents/{name}/{verb}", {"command": f"{name} mcp list"})[:2] == [409, "stale"]
    assert desk.api("POST", "/agents/other/add", {"command": "true"})[:2] == [404, "not_found"]
    assert not changes(desk)


def slow_and_broken(desk):
    """A program that hangs, one that fails, and a page that closes while a program works."""
    change(desk.home, "claude", fail={"get": "Configuration error in ~/.claude.json: Expected '}'"})
    change(desk.home, "codex", slow={"version": 60})
    started = time.monotonic()
    desk.check()
    assert time.monotonic() - started < 14, "The limit of 10 seconds did not work"
    expect(desk.card("claude")).to_contain_text("The check of Claude Code did not finish. Claude Code said:")
    expect(desk.card("codex")).to_contain_text("Codex did not answer within 10 seconds, so NeedHound stopped it.")
    running = subprocess.run(["pgrep", "-f", str(desk.home / "bin/codex")], capture_output=True, text=True).stdout
    assert not running, "The program that hung is still running"
    for name in NAMES:
        assert not desk.card(name).get_by_role("button", name="Add to").count(), "It offers to add blindly"
    desk.look("S55.x2")
    for name in NAMES:
        change(desk.home, name, fail={}, slow={})
    desk.check()
    change(desk.home, "claude", slow={"add": 1.5})
    desk.press("claude", "Add to Claude Code")
    desk.page.wait_for_timeout(500)
    desk.page.goto("about:blank")
    time.sleep(2.5)
    change(desk.home, "claude", slow={})
    assert order(desk.home, "claude")["entry"] == MINE, "The page closed and took the command with it"
    desk.open()
    assert desk.stages("claude")[2] == "Yes"


def unknown_result(desk):
    """The command worked, but NeedHound cannot read or save what it did. It never says that nothing changed."""
    for case in ("read", "save"):
        change(desk.home, "codex", entry=None)
        desk.check()
        change(desk.home, "codex", slow={"add": 1})
        desk.press("codex", "Add to Codex")
        desk.page.wait_for_timeout(500)
        with closing(sqlite3.connect(desk.home / ".needhound/needhound.sqlite3", isolation_level=None)) as db:
            if case == "read":
                change(desk.home, "codex", fail={"get": "error: busy"})
            else:
                db.execute("BEGIN IMMEDIATE")
            alert = desk.card("codex")
            expect(alert).to_contain_text("NeedHound does not know whether Codex changed its settings.", timeout=15000)
            expect(alert).not_to_contain_text("Nothing was added")
        if case == "read":
            assert desk.stages("codex")[2] == "Unknown"
        change(desk.home, "codex", fail={}, slow={})
        assert order(desk.home, "codex")["entry"] == MINE
        desk.check()
        assert desk.stages("codex")[2] == "Yes"
    change(desk.home, "codex", entry=None)
    desk.check()


def seen(desk):
    """S55.8, after a client connected."""
    known = json.dumps({"at": int(time.time()), "name": "claude-code", "version": "2.1.354"})
    with closing(sqlite3.connect(desk.home / ".needhound/needhound.sqlite3")) as db, db:
        db.execute("INSERT OR REPLACE INTO settings VALUES ('seen_claude', ?)", (known,))
    desk.open()
    assert desk.stages("claude")[3].startswith("Last today, ")
    expect(desk.card("claude")).to_contain_text("It named itself claude-code 2.1.354.")
    desk.look("S55.8")


@contextmanager
def desk(browser, home, **options):
    with app(home, path=home / "bin") as url, tab(browser, url, reduced_motion="reduce", **options) as page:
        page.set_default_timeout(15000)
        yield Desk(page, url, home)


def verify(browser):
    with TemporaryDirectory() as directory:
        home = Path(directory).resolve() / "Dana’s файлы"
        home.mkdir()
        install(home)
        with desk(browser, home) as one:
            for step in (nothing_starts_without_a_click, check_and_sign_in, add_and_remove, repair,
                         never_touch_another_server, slow_and_broken, unknown_result, seen):
                step(one)
        calls(home)
        with desk(browser, home) as one:
            one.open()
            assert one.stages("claude")[2] == "Yes" and one.stages("codex")[2] == "Not yet", "A restart lost the facts"
            expect(one.page.locator("main")).to_contain_text("Last checked today, ")
            assert not calls(home), "A restart started a program"
            with tab(browser, one.url) as other:
                second = Desk(other, one.url, home)
                second.open()
                second.press("codex", "Add to Codex")
                expect(second.card("codex").get_by_role("button", name="Remove from Codex")).to_be_visible()
            one.page.evaluate("import('/assets/js/state.js').then(m => m.check())")
            expect(one.card("codex").get_by_role("button", name="Remove from Codex")).to_be_visible()


if __name__ == "__main__":
    with sync_playwright() as playwright:
        for engine in sys.argv[1:] or ["chromium"]:
            browser = chromium(playwright) if engine == "chromium" else getattr(playwright, engine).launch()
            verify(browser)
            browser.close()
            print(f"Agents: every setup state and no foreign entry touched, in {engine}")
