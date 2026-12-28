"""Try to break the app: held keys, double clicks, slow answers, late clicks, failed saves and wrong addresses.

The protections in main.js, ui.js, run.js and schedule.js are consent rules. These checks keep them.
stage.py explains how to run them. The checks of a run that need the mock have a twin for the real server in runs.py.
"""

from playwright.sync_api import expect

from stage import CACHE, check, main

MAC = "Object.defineProperty(navigator, 'platform', { get: () => 'MacIntel' })"
CLIPBOARD = """works => Object.defineProperty(navigator, 'clipboard',
    { configurable: true, value: { writeText: async () => { if (!works) throw new Error() } } })"""
SET = "/schedule/project/{rivet}?set=1"


def approve(s):
    return s.page.locator("[data-keep='turn-on']")


def history(s):
    """Every decision about one idea, newest first."""
    [idea] = [one for one in s.get("/library")["ideas"] if one["id"] == CACHE]
    return idea["history"]


@check("A held letter decides once")
def held_letter(s):
    s.row()
    s.hold("d", 12)
    s.rest(300)
    s.see("8 to decide")


@check("Fast letters while the first decision is still being saved")
def fast_letters(s):
    s.network(delay=250)
    s.row()
    s.key("d", "d", "s")
    s.rest(1200)
    s.absent("another window")
    s.see("8 to decide")


@check("Home, End and Z after the first row is gone")
def list_keys(s):
    names = s.titles()
    s.row()
    s.key("d")
    s.see("8 to decide")
    s.key("ArrowDown", "ArrowDown", "Home")
    assert s.focused() == names[1], s.focused()
    s.key("End")
    assert s.focused() == names[-1], s.focused()
    s.key("d")
    s.see("7 to decide")
    s.key("i")
    s.see("6 to decide")
    for left in (7, 8, 9):
        s.key("z")
        s.see(f"{left} to decide")


@check("Escape three times when NeedHound has stopped")
def stopped(s):
    s.network(down=True)
    s.page.evaluate("import('/assets/js/api.js').then(m => m.get('/state')).catch(() => {})")
    for _ in range(3):
        s.rest(150)
        s.key("Escape")
    s.see("NeedHound is not running")
    s.network(down=False)
    s.press("Try again")
    expect(s.page.locator("dialog[open]")).to_have_count(0)


@check("NeedHound stops while its answer is on the way")
def half_answer(s):
    s.page.evaluate("""async () => {
        globalThis.fetch = async () => new Response('{"version":')
        await import('/assets/js/api.js').then(m => m.get('/state')).catch(() => {})
    }""")
    s.see("NeedHound is not running")


@check("Search closes and opens again and again")
def search_again(s):
    for _ in range(3):
        s.key("Control+k")
        expect(s.page.locator("dialog[open]")).to_have_count(1)
        s.key("Escape")
        s.rest(120)
        s.key("Escape")
        expect(s.page.locator("dialog")).to_have_count(0)


@check("Double click on Quit", "/settings")
def quit_twice(s):
    s.control("Quit").dblclick(delay=20)
    s.rest()
    s.see("Quit NeedHound?")
    s.absent("has stopped")


@check("Double click on Set the schedule", SET)
def schedule_twice(s):
    expect(approve(s)).to_be_enabled()
    s.network(delay=200)
    s.control("Set the schedule").dblclick(delay=40)
    s.see("The schedule is set")
    s.rest(1000)
    s.absent("expired")
    assert not s.get("/state")["runner"]["active"], "A schedule started by itself"


@check("Set the schedule right after another interval", SET)
def schedule_early(s):
    expect(approve(s)).to_be_enabled()
    s.network(delay=500)
    s.page.get_by_role("radio", name="Every 7 days").click()
    assert approve(s).is_disabled(), "The old review can still be approved"
    approve(s).click()
    s.see("The schedule is set")
    s.see("Every 7 days")
    assert s.hours(s.rivet) == 168


@check("Two intervals answered in the wrong order", SET)
def schedule_order(s):
    expect(approve(s)).to_be_enabled()
    s.network(delay=700)
    s.page.get_by_role("radio", name="Every 6 hours").click()
    s.network(delay=20)
    s.page.get_by_role("radio", name="Every 7 days").click()
    s.rest(1100)
    s.press("Set the schedule")
    s.see("The schedule is set")
    assert s.hours(s.rivet) == 168


@check("The last press of the schedule switch counts", "/schedule")
def switch_twice(s):
    s.see("Schedules are off")
    s.network(delay=400)
    switch = s.page.get_by_role("switch")
    switch.click()
    switch.click()
    s.rest(3000)
    s.see("Schedules are off")
    expect(switch).not_to_be_checked()
    assert not s.get("/state")["runner"]["active"], "Schedules run after they were turned off"


@check("A double click never approves the next step", "/add/github")
def approve_twice(s):
    name = "example/tide"
    s.page.locator("[data-keep='repo']").fill(name)
    s.control("Continue").dblclick(delay=20)
    s.see("Contact GitHub once")
    assert not s.contacted(name), "GitHub was contacted"
    s.rest(600)
    s.control("Check repository").dblclick(delay=20)
    s.see("What may NeedHound read")
    s.rest(600)
    s.absent("found in tide")
    s.page.get_by_text("README.md", exact=True).first.click()
    s.control("Link and read").dblclick(delay=20)
    s.see("found in")
    s.rest(600)
    assert "found in" in s.text("h1"), s.text("h1")


@check("Enter that is held down never approves the next step", "/add")
def held_enter(s):
    path = s.page.locator("[data-keep='path']")
    path.fill(str(s.home / "code/kite") if s.real else "/home/dana/code/kite")
    path.focus()
    s.hold("Enter", 15)
    s.see("What may NeedHound read")
    s.absent("found in")
    assert not [one for one in s.get("/projects") if one["name"].lower() == "kite"], "The folder was linked"


@check("Enter that is held down presses a button once", f"/ideas/{CACHE}")
def held_enter_button(s):
    s.control("Save").focus()
    s.hold("Enter", 30)
    s.rest(300)
    assert [one["state"] for one in history(s)] == ["saved"], history(s)


@check("Double click while the first press is still being saved", f"/ideas/{CACHE}")
def save_twice(s):
    s.network(delay=300)
    s.control("Save").dblclick(delay=20)
    s.rest(1500)
    s.absent("another window")
    assert [one["state"] for one in history(s)] == ["saved"], history(s)


@check("A late click never lets another program read", mock_only=True)
def late_click(s):
    s.state("S52.1")
    s.mock("d => { d.run.asking = { name: 'strange-client', version: '1.0' }; d.version++ }")
    allow = s.control("Let it read")
    allow.wait_for()
    allow.evaluate("button => button.click()")
    s.rest(200)
    assert s.get("/state")["run"]["state"] == "waiting", "A click in the same moment was an answer"
    s.rest(800)
    s.press("Let it read")
    assert s.get("/state")["run"]["state"] == "working"
    s.see("strange-client is working")


@check("An agent that cannot start NeedHound is not offered", mock_only=True)
def agent_cannot_start(s):
    s.state("S51.1")
    s.see("Share without a result")
    check_now = "import('/assets/js/state.js').then(m => m.check())"
    for problem in ("off: true", "command_matches: false", "added: false"):
        s.mock(f"d => {{ d.good ??= {{ ...d.agents[0], off: false }}; Object.assign(d.agents[0], d.good, {{ {problem} }}); d.version++ }}")
        s.page.evaluate(check_now)
        s.see("Connect Claude Code first")
        s.absent("Share without a result")
        s.mock("d => { Object.assign(d.agents[0], d.good); d.version++ }")
        s.page.evaluate(check_now)
        s.see("Share without a result")


@check("Try again works wherever a decision failed", f"/ideas/{CACHE}")
def try_again(s):
    s.network(faults=[f"/library/{CACHE}"])
    s.press("Save")
    s.see("was not saved")
    s.press("Try again")
    s.see("Saved")
    assert history(s)[0]["state"] == "saved"
    s.open("/library/saved")
    s.row()
    s.network(faults=["/library/"])
    s.press("Remove from Saved")
    s.see("was not saved")
    s.press("Try again")
    s.see("Removed from Saved")


@check("An idea that was removed in another tab", f"/ideas/{CACHE}")
def removed(s):
    s.forget(CACHE)
    s.press("Dismiss")
    s.see("not in your library")
    assert not s.page.locator("#notices").get_by_text("Try again").count(), "It offers a second try that cannot work"


@check("The page says copied only if the text was copied")
def copied(s):
    s.open("/settings/agents")
    s.press("Add to Codex")
    s.see("Remove from Codex")
    for works in (True, False):
        s.page.evaluate(CLIPBOARD, works)
        s.go(f"/projects/{s.rivet}?next=read")
        if works:
            s.see("Read Rivet again")
            s.press("Read", "Choose the text", "Select all")
        s.see("Choose what your agent may read")
        s.rest()
        s.press("Review the exact text")
        s.see("Read the exact text")
        s.press("Codex")
        s.page.locator("[data-keep='allow']").click()
        if not s.real:
            s.mock("d => { d.auto = false }")
        s.rest()
        s.press("Share and copy")
        s.see("Start Codex")
        if works:
            s.see("The command is copied.")
        else:
            s.see("Copy the command below.")
            s.absent("is copied")
        s.press("Stop this run")


@check("Search finds what was reported")
def search_reports(s):
    s.key("Control+k")
    s.page.locator("dialog[open]").wait_for()
    s.page.keyboard.type("compare")
    expect(s.page.locator("#found")).to_contain_text("Explain CI cache misses")
    expect(s.page.locator("#found")).not_to_contain_text("Check for broken links")


@check("Search says when there is more", mock_only=True)
def search_more(s):
    s.state("S06.9")
    s.key("Control+k")
    s.page.locator("dialog[open]").wait_for()
    s.page.keyboard.type("a")
    s.see("the first 6 of")


@check("A click anywhere in a row opens the idea")
def row_click(s):
    name = s.titles()[2]
    s.page.get_by_text("History groups by test name only").first.click()
    s.see("The gap that remains")
    assert name in s.text("h1"), s.text("h1")
    s.rest()
    s.press("Save")
    s.open("/library/saved")
    s.page.get_by_text("History groups by test name only").first.click()
    s.see("Decisions")


@check("Broken addresses")
def broken_address(s):
    s.go("/ideas/%E0%A4%A")
    s.see("There is nothing at this address")


@check("Nothing read means nothing shared", mock_only=True)
def never_read(s):
    s.state("S71.3")
    s.see("The text was never shared")
    s.see("You allowed the text")
    s.absent("You shared")


@check("Nothing read yet", mock_only=True)
def not_read_yet(s):
    s.state("S52.1")
    s.see("You allowed this text")
    s.absent("You shared")


@check("Block sharing while a run is open", mock_only=True)
def block_sharing(s):
    s.state("S61.4")
    s.press("Stop the run and block sharing")
    s.see("No text can leave NeedHound")
    state = s.get("/state")
    assert not state["run"] and state["settings"]["sharing_blocked"]


@check("Back from a decided idea")
def back_to_list(s):
    name = s.titles()[4]
    s.row(3)
    s.key("Enter")
    s.see("The gap that remains")
    s.press("Dismiss")
    s.key("Escape")
    s.see("8 to decide")
    s.rest()
    assert s.focused() == name, s.focused()


@check("Keys on a Mac", "/settings", init=MAC)
def mac_keys(s):
    assert "⌘" in s.text(".finder")
    s.absent("Ctrl", "body")


@check("Copying by hand on a Mac", "/settings/data", init=MAC)
def mac_copy(s):
    s.page.evaluate(CLIPBOARD, False)
    s.press("Copy the path")
    s.see("Press Command+C")


@check("Result off is said at the switch", mock_only=True)
def result_off(s):
    s.state("S51.1")
    s.see("No idea can come back to NeedHound")
    s.see("Share without a result")
    assert not s.page.locator("[data-keep='allow']").is_checked()


if __name__ == "__main__":
    main("breaks")
