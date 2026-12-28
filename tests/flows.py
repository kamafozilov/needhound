"""Go through the main paths from start to end, by mouse and by keyboard. stage.py explains how to run them."""

import re

from playwright.sync_api import expect

from agent import Agent, idea
from stage import CACHE, IDEAS, check, main

RIVET_FIRST = "Explain CI cache misses"


def empty(s):
    """Start with nothing. The mock gets there through the screen that deletes everything."""
    if not s.real:
        wipe(s)
    s.open("/")
    s.see("What is worth")
    s.absent("Rivet")


def wipe(s):
    s.open("/settings/data")
    s.press("Delete all data")
    s.see("Delete all data?")
    s.type("Type delete", "delete")
    s.press("Delete all data")
    s.see("What is worth")


def share(s, *steps):
    """From the text on the screen to an open run. Nothing is allowed until the person allows it."""
    s.see("Read the exact text")
    s.calm()
    if "Connect Claude Code first" in s.text():
        s.press("Connect Claude Code")
        s.see("waits while you connect Claude Code")
        s.press("Check this computer", "Add to Claude Code")
        s.see("Claude Code knows NeedHound now. Your text")
        s.press("Back to the text")
        s.see("Share this text once with Claude Code")
        s.calm()
    s.press("Allow one result", *steps)


def answer(s, name="Claude Code"):
    """The agent reads the text and returns a result. The mock does it by itself. For the real server, this plays it."""
    if not s.real:
        return s.see(f"{name} is working", 15)
    with Agent(s.home, {"Claude Code": "claude-code", "Codex": "codex-mcp-client"}[name]) as agent:
        text, review = agent.read()
        s.see(f"{name} is working", 15)
        if review["kind"] == "project":
            ids = [one["id"] for one in review["evidence"]]
            result = {"kind": "ideas", "ideas": [idea("Explain a failed release", ids[0]), idea("Add a first command", ids[-1])]}
        else:
            quote = lambda report, words: {"id": report["id"], "quote": " ".join(report["excerpt"].split()[words])}
            first, second = review["reports"][:2]
            result = {"kind": "candidate", "title": "Preview a retry schedule before the first failure",
                      "need": "Teams cannot see the next attempt.", "proposal": "Show the next attempts first.",
                      "reports": [quote(first, slice(5)), quote(second, slice(5))], "alternative": "Relaybin",
                      "comparison": quote(second, slice(5, 9)), "existing_capability": "It sends recorded events again.",
                      "gap": "Nobody can preview an attempt."}
        assert agent.submit(review, result) == ('{"accepted":true}', True), review


@check("Delete everything", "/settings/data")
def delete_everything(s):
    wipe(s)
    s.absent("Rivet")


def project_idea(s):
    """From "Add a project" to a saved idea for the folder kite, which NeedHound does not know yet."""
    s.see("Add a project")
    if s.real:
        s.type("Or type", str(s.home / "code/kite"))
        s.press("Use this path")
    else:
        s.press("Choose a folder")
    s.see("What may NeedHound read in kite?")
    s.calm()
    s.press("README.md", "package.json", "Link and read")
    s.see("found in kite")
    s.calm()
    s.press("Choose the text")
    s.see("Choose what your agent may read")
    s.see("Nothing is selected yet")
    s.press("Select all", "Review the exact text")
    share(s, "Share and open Claude Code")
    s.see("Press Enter in Claude Code")
    answer(s)
    s.see("for kite" if s.real else "for Kite", 15)
    s.press("Go to Home")
    s.see("2 ideas")
    s.row()
    s.key("s")
    s.see("Saved")
    s.open("/library/saved")
    s.see("kite" if s.real else "Kite")


def topic_idea(s):
    """From the first page of Discover to an idea that the person has checked."""
    s.see("Find a need worth")
    s.type("Topic", "webhook retries")
    s.press("Review the search")
    s.see("This is everything that would leave your computer")
    s.calm()
    s.press("Search once")
    s.see("5 separate reports", 15)
    for lead in (0, 1):
        s.page.locator(".lead-tick").nth(lead).click()
        s.rest()
    s.press("Continue")
    s.see("Ask an agent about these reports")
    s.press("Review the exact text")
    share(s, "Share and open Claude Code")
    answer(s)
    s.see("One candidate to check", 20)
    s.press("Check the candidate")
    s.see("Then choose what you found")
    s.press("The gap is real", "The reports come from", "They describe", "The existing solution still")
    s.type("What did you check", "Relaybin docs, version 4")
    s.type("What did you find", "It only replays recorded events.")
    s.press("Save my check")


@check("First launch to a project idea", empty=True)
def first_project(s):
    empty(s)
    s.press("Improve a project")
    project_idea(s)


@check("First launch to a saved Discover idea", empty=True)
def first_topic(s):
    empty(s)
    s.press("Find something new")
    topic_idea(s)
    s.open("/")
    s.see("1 to decide")
    s.see("Preview a retry schedule")


@check("Add a public repository", "/add/github")
def repository(s):
    assert s.page.evaluate("document.activeElement.matches('input')"), "Typing cannot start at once"
    s.page.keyboard.type("example/tide")
    s.key("Enter")
    s.see("Contact GitHub once")
    s.calm()
    s.press("Check repository")
    s.see("What may NeedHound read")
    s.press("README.md", "Link and read")
    s.see("found in")
    s.press("Choose the text")
    s.see("Choose what your agent may read")
    s.press("Select all", "Review the exact text")
    share(s, "Share and open Claude Code")
    answer(s)
    name = "Example/tide" if s.real else "example/tide"
    s.see(f"for {name}", 20)
    s.press("Go to Home")
    s.see(name)
    s.page.get_by_role("listitem").filter(has_text=name).get_by_role("link").first.focus()
    s.key("s")
    s.see("Saved")
    s.open("/library/saved")
    s.see(name)


@check("Set a schedule, start it and turn it off", "/schedule")
def schedule(s):
    s.see("Schedules are off")
    s.page.locator(".plan", has_text="webhook retries").get_by_role("link", name="Set up").click()
    s.see("Repeat it on a schedule")
    s.calm()
    s.press("Every 6 hours", "Set the schedule")
    s.see("The schedule is set")
    s.calm()
    s.open("/schedule")
    s.see("Every 6 hours")
    s.see("Schedules are off")
    s.page.locator(".switch").click()
    s.see("Schedules are running")
    s.press("Turn off the schedule for webhook retries")
    s.absent("Every 6 hours")


@check("NeedHound stops and comes back, and typed text survives", "/discover")
def comes_back(s):
    s.type("Topic", "my typed words")
    s.network(down=True)
    s.page.evaluate("import('/assets/js/api.js').then(m => m.get('/state')).catch(() => {})")
    s.see("NeedHound is not running")
    s.network(down=False)
    s.press("Try again")
    expect(s.page.get_by_role("textbox", name="Topic")).to_have_value("my typed words")
    s.absent("NeedHound is not running")


@check("An approval that is too old reads nothing", "/add")
def too_old(s):
    s.type("Or type", str(s.home / "code/kite") if s.real else "/home/dana/code/kite")
    s.key("Enter")
    s.see("What may NeedHound read")
    s.later(400)
    s.press("README.md", "Link and read")
    s.see("This review expired")
    s.see("Nothing was read")
    s.press("Look again")
    s.see("What may NeedHound read")


@check("Remove one project", "/projects")
def remove_project(s):
    s.press("Folio")
    s.see("Results")
    s.page.locator("#main").get_by_role("link", name="Settings").click()
    s.see("If you moved the folder, show the new place.")
    s.press("Remove project")
    s.see("This cannot be undone")
    s.calm()
    s.key("Escape")
    expect(s.page.locator("dialog")).to_have_count(0)
    assert s.focused().startswith("Remove project"), s.focused()
    s.press("Remove project", "Remove project")
    s.see("projects linked")
    s.absent("Folio", "#main")


@check("Home by keyboard only")
def keyboard(s):
    stops = []
    for _ in range(24):
        s.key("Tab")
        stops.append(s.focused())
    assert stops[0] == "Skip to content" and RIVET_FIRST in stops, stops
    s.row()
    s.key("ArrowDown")
    assert s.focused().startswith("A sandbox"), s.focused()
    s.key("d")
    s.see("Dismissed")
    s.see("8 to decide")
    assert s.focused().startswith("Group flaky"), s.focused()
    s.key("z")
    s.see("9 to decide")
    s.row()
    s.key("Enter")
    s.see("The gap that remains")
    assert s.focused() == RIVET_FIRST, s.focused()
    s.key("Escape")
    s.see("9 to decide")
    s.rest()
    assert s.path() == "/" and s.focused() == RIVET_FIRST, s.focused()
    s.key("Control+k")
    s.page.locator("dialog[open]").wait_for()
    s.page.keyboard.type("sqlite")
    expect(s.page.locator("#found [aria-selected=true]")).to_contain_text("Use SQLite FTS5")
    s.key("Enter")
    s.page.wait_for_url(re.compile("/ideas/"))
    s.see("Use SQLite FTS5")


@check("Letters do nothing outside a list")
def letters(s):
    s.page.get_by_role("link", name="Discover").first.focus()
    s.key("d")
    s.rest(200)
    s.see("9 to decide")
    s.open("/discover")
    s.type("Topic", "dismiss")
    expect(s.page.get_by_role("textbox", name="Topic")).to_have_value("dismiss")


@check("Every address opens and changes nothing", mock_only=True)
def addresses(s):
    """shell.py does the same with the real server."""
    before, events = s.get("/state")["version"], len(s.get("/activity")["events"])
    project, idea = f"/projects/{s.rivet}", f"/ideas/{CACHE}"
    for address in [
        "/", "/?for=projects", "/?for=new", "/welcome", "/example", "/updates", "/library/saved", "/library/dismissed",
        "/library/implemented", "/library/resolved", "/projects", project, project + "/manage", "/add", "/add/folder",
        "/add/github", "/folder", "/github", "/discover", "/discover/webhook%20retries", "/schedule",
        f"/schedule/project/{s.rivet}", f"/runs/new?project={s.rivet}", "/runs/old0", "/activity", "/settings",
        "/settings/agents", "/settings/sharing", "/settings/data", "/settings/about", idea, idea + "/changes",
        idea + "/history",
    ]:
        s.open(address)
        assert s.page.locator("h1").count() == 1, address
        s.absent("There is nothing at this address")
        state = s.get("/state")
        assert state["version"] == before and not state["run"], address
    assert len(s.get("/activity")["events"]) == events
    s.open("/nowhere")
    s.see("There is nothing at this address")


@check("300 ideas stay quick", many=True, alone=True)
def quick(s):
    """The first rows can be used at once. The rest of a long list may follow, but not much later."""
    limits = (200, 400) if s.engine == "chromium" else (300, 600)
    places = ["/", "/ideas"] if s.real else ["S06.9", "S12.4"]
    for place in places:
        s.open(place) if s.real else s.state(place)
        s.rest(1500)
        rows = s.page.locator(IDEAS).count()
        assert rows == 8 if place in ("/", "S06.9") else rows > 250, f"{place} shows {rows} ideas"
        first, whole = s.page.evaluate("""async ([titles, rows]) => {
            const { go } = await import('/assets/js/router.js'), here = location.pathname + location.search
            const rest = ms => new Promise(done => setTimeout(done, ms)), shown = () => document.querySelectorAll(titles).length
            const until = async wanted => { for (const end = performance.now() + 5000; shown() < wanted && performance.now() < end;) await rest(1) }
            go('/settings'); await rest(300)
            const start = performance.now(); go(here)
            await until(Math.min(15, rows))
            await new Promise(done => requestAnimationFrame(() => setTimeout(done)))
            const first = performance.now() - start
            await until(rows)
            return [first, performance.now() - start]
        }""", [IDEAS, rows])
        assert first < limits[0] and whole < limits[1], f"{place} took {first:.0f} ms, all rows {whole:.0f} ms"


@check("Connect Codex on the way to sharing, and come back to the same text", "/projects/{rivet}")
def connect_agent(s):
    s.press("Get ideas")
    s.see("Read Rivet again")
    s.page.locator("[data-keep='read']").click()
    s.see("found in Rivet")
    s.rest()
    s.press("Choose the text", "Select all", "Review the exact text")
    s.see("Read the exact text")
    s.press("Codex")
    s.see("Connect Codex first")
    s.press("Connect Codex")
    s.see("waits while you connect Codex")
    if s.real:
        s.press("Check this computer")
    s.press("Add to Codex")
    s.see("Codex knows NeedHound now. Your text")
    s.calm()
    s.press("Back to the text")
    s.see("Share this text once with Codex")
    s.calm()
    assert not s.page.locator("[data-keep='allow']").is_checked(), "The result was allowed by itself"
    share(s, "Share and copy the command")
    s.see("Start Codex")
    answer(s, "Codex")
    # Rivet has ideas already, so the real server asks the person to compare. The mock returns a finished result.
    s.see("2 results to compare" if s.real else "for Rivet", 15)


@check("Decide on five ideas with the mouse, undo one and find one later")
def by_mouse(s):
    names = s.titles()

    def act(row, name):
        line = s.line(names[row])
        line.hover(position={"x": 5, "y": 12})
        line.get_by_role("button", name=re.compile("^" + name)).click()

    for row, name in [(1, "Dismiss"), (2, "Dismiss"), (3, "Save"), (4, "Mark as implemented"), (5, "Dismiss")]:
        act(row, name)
    s.see("4 to decide")
    act(2, "Undo")
    s.see("5 to decide")
    s.open("/library/dismissed")
    s.see("A sandbox for webhook retries")
    s.absent("Group flaky tests by failure")
    s.press("Restore")
    s.see("Undo")
    s.open("/")
    s.see("6 to decide")


if __name__ == "__main__":
    main("flows")
