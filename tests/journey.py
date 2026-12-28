"""The way of a new person, with the installed program: python3 tests/journey.py PROGRAM HOME [PICTURES]

PROGRAM is `needhound` where the install command put it. HOME is a home folder that NeedHound has never seen. Only
the browser and a scripted agent are used, from the first start to a saved project idea and a saved Discover idea.

The installed program cannot be pointed at false sources, and a check must not contact the real ones. So the search
runs in the fixture: the same code, library and address, with a false GitHub and Ask HN. The installed program does
everything else, before and after it.
"""

import json
import os
import sqlite3
import subprocess
import sys
from contextlib import closing
from pathlib import Path

from playwright.sync_api import sync_playwright

PROGRAM, HOME = Path(sys.argv[1]), Path(sys.argv[2]).resolve()
os.environ["NEEDHOUND_TEST_BIN"] = str(PROGRAM)
if len(sys.argv) > 3:
    os.environ["SCREENS"] = sys.argv[3]

from fake_agents import change, install, order  # noqa: E402
from fixture import chromium, fixture, fixture_binary, tab  # noqa: E402
from flows import project_idea, topic_idea  # noqa: E402
from stage import NETWORK, Stage  # noqa: E402

FOUND = "Preview a retry schedule before the first failure"


def prepare():
    """The programs that a developer has, and one project."""
    install(HOME)
    for name in ("open", "xdg-open"):
        opener = HOME / "bin" / name
        opener.write_text('#!/bin/sh\nprintf "%s\\n" "$@" >> "$HOME/opened"\n')
        opener.chmod(0o700)
    folder = HOME / "code/kite"
    folder.mkdir(parents=True)
    (folder / "README.md").write_text(
        "# kite\n\nSends one message to many places.\n\n## Releases\n\n"
        "Releases 1.4 and 1.6 failed because nobody saw that the signing key had expired.\n")
    (folder / "package.json").write_text(json.dumps({"name": "kite", "scripts": {"test": "jest"}}))


def terminal(*args):
    """Type `needhound` in a terminal that finds it by name."""
    path = os.pathsep.join(map(str, [PROGRAM.parent, HOME / "bin", "/usr/bin", "/bin"]))
    return subprocess.run(["needhound", *args], cwd=HOME, env={"HOME": str(HOME), "PATH": path}, timeout=30, text=True,
                          capture_output=True, check=True).stdout


def opened():
    return (HOME / "opened").read_text().splitlines()


def page(browser, url):
    return tab(browser, url, timezone_id="Asia/Samarkand", reduced_motion="reduce")


def stage(page, url):
    page.add_init_script(NETWORK)
    return Stage(page, url, HOME)


def saved(s):
    s.open("/library/saved")
    return sorted(s.titles())


def journey(browser):
    prepare()
    assert not (HOME / ".needhound").exists(), "This home folder already has a library"
    printed = terminal()
    [address] = opened()
    assert address in printed, printed
    url = address.rstrip("/")
    with page(browser, url) as first:
        s = stage(first, url)
        s.open("/")
        s.see("What is worth")
        s.shot("1-first-start", SIZE)
        s.press("Improve a project")
        project_idea(s)
        [mine] = saved(s)
        s.shot("2-project-idea", SIZE)
    added = order(HOME, "claude")["entry"]
    assert added["args"] == ["mcp"] and Path(added["command"]).samefile(PROGRAM), added
    assert "NeedHound has stopped" in terminal("stop")

    with fixture(HOME, address.rstrip("/").rpartition(":")[2]) as same, page(browser, same) as second:
        assert same == url
        s = stage(second, url)
        # The fixture is another program file, so Claude Code would have to start that one.
        change(HOME, "claude", entry={"command": fixture_binary(), "args": ["mcp"]})
        s.open("/settings/agents")
        s.press("Check this computer")
        s.see("Remove from Claude Code")
        s.open("/discover")
        topic_idea(s)
        s.see("This is now an idea on Home")
        s.open("/")
        s.line(FOUND).locator("[data-keep^='row-']").focus()
        s.key("s")
        s.line(FOUND).get_by_text("Saved", exact=True).wait_for()

    change(HOME, "claude", entry=added)
    assert terminal().startswith(f"NeedHound is running at\n{address}"), "The address changed"
    assert opened() == [address] * 2
    with page(browser, url) as third:
        s = stage(third, url)
        assert saved(s) == sorted([mine, FOUND]), saved(s)
        s.shot("3-saved-ideas", SIZE)
    assert "NeedHound has stopped" in terminal("stop")
    with closing(sqlite3.connect(HOME / ".needhound/needhound.sqlite3")) as db:
        assert db.execute("PRAGMA integrity_check").fetchall() == [("ok",)]
    print(f"From an empty home folder to a saved project idea and a saved Discover idea: {HOME}")


SIZE = ((1440, 900),)

if __name__ == "__main__":
    with sync_playwright() as playwright:
        browser = chromium(playwright)
        try:
            journey(browser)
        finally:
            subprocess.run([PROGRAM, "stop"], env={"HOME": str(HOME)}, capture_output=True)
        browser.close()
