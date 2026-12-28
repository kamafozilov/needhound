"""Share text with an agent and get a result, on the real server: every state of S50 to S54 and S71.

The agent is a scripted client on the real `needhound mcp`. No model is called. stage.py explains how to run
these checks. SCREENS=folder keeps a picture of every state in both themes at three sizes.
"""

import json
import threading
from contextlib import suppress

from playwright.sync_api import expect

from agent import candidate, ideas, until
from fake_agents import change, order
from stage import CACHE, check, main, send

TOPIC = "/discover/webhook%20retries"
LONG = "Нега бизнинг йиғиш жараёнимиз ҳар сафар кэшни йўқотади ва буни қандай тузатса бўлади? "


# Steps

def write(s, name, sections, manifest=None):
    folder = s.home / "code" / name
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "README.md").write_text(f"# {name}\n\n" + "\n\n".join(f"## {head}\n\n{text}" for head, text in sections))
    (folder / "package.json").write_text(json.dumps(manifest or {"name": name.lower(), "scripts": {"test": "jest"}}))
    return folder


NOTES = [("Releases", "Three releases went out without notes this autumn: 1.8.0, 1.8.2 and 1.9.1."),
         ("Undo", "Removing a bad release takes three manual steps, and mirrors keep the old file for a day.")]


def link(s, name="Harbor", sections=NOTES, manifest=None):
    """Link a folder and read it, through the screens. It ends where the text can be chosen."""
    first = not any(one["name"] == name for one in s.get("/projects"))
    folder = write(s, name, sections, manifest)
    s.open("/add/folder")
    s.type("Or type", str(folder))
    s.press("Use this path")
    s.see("What may" if first else f"Read {name} again")
    s.press(*(("Select all", "Link and read") if first else ("Read",)))
    s.see(f"found in {name}")
    s.press("Choose other items" if "You have a result for this text" in s.text() else "Choose the text")
    s.see("Choose what your agent may read")


def pick(s, *headings):
    for heading in headings:
        s.page.get_by_role("checkbox", name=heading).first.click()


def review(s, question=None):
    if question:
        s.type("Your question", question)
    s.press("Review the exact text")
    s.see("Read the exact text")
    s.calm()


def exact(s):
    return s.page.get_by_label("Exact text to share").text_content()


def known(s, name="claude-code", version="2.1.354"):
    """An agent that connected once, so NeedHound knows it."""
    agent = s.agent(name, version)
    text, worked = agent.call("read_context")
    assert not worked and "No review is open" in text, text
    return agent


def choose(s, agent):
    s.page.get_by_role("radio", name=agent).click()
    s.rest()


def share(s, allow=True, press=None):
    if allow:
        s.press("Allow one result")
    before = exact(s)
    s.press(press or ("Share and open Claude Code" if allow else "Share without a result"))
    s.page.wait_for_url("**/runs/*")
    s.see("Left to start the agent")
    s.calm()
    return before


def ready(s, question="What slows our releases down?", allow=True):
    """From a new folder to a waiting run. The answer is the agent and the text that the person saw."""
    agent = known(s)
    link(s)
    pick(s, "Releases", "Undo")
    review(s, question)
    return agent, share(s, allow)


NOTHING = {"kind": "insufficient_evidence", "reason": "The two passages name slow steps, but not what makes them slow."}


def returns(agent, review, result):
    answer = agent.submit(review, result)
    assert answer == ('{"accepted":true}', True), answer


def refuses(agent, review, result, words):
    text, worked = agent.submit(review, result)
    assert not worked and words in text, text


def record(s, ending, states=(), *words):
    """The finished run says the same after it is opened again, and it does not hold the text."""
    s.see(ending)
    for name in states:
        s.shot(name)
    address = s.path()
    s.open(address)
    s.see(ending)
    s.see("Record of this run")
    for text in words:
        s.see(text)
    assert not s.get("/state")["run"]
    assert "text" not in s.get("/runs/" + address.split("/")[-1])


# S50. Choose evidence

@check("Choose from a project", real_only=True)
def choose_project(s):
    link(s, "Harbor", [*NOTES, ("Local setup", "export HARBOR_TOKEN=password=example-not-real")])
    s.see("Nothing is selected yet")
    s.shot("S50.1")
    s.control("Review the exact text").click(force=True)
    s.see("Select at least one item")
    s.absent("Read the exact text")
    pick(s, "Script names")
    s.see("They rarely show a problem")
    s.shot("S50.9")
    pick(s, "Script names", "Releases", "Undo")
    s.type("Your question", "What slows our releases down?")
    s.see("2 of")
    s.shot("S50.2")
    secret = s.page.get_by_role("checkbox", name="Looks like a secret")
    expect(secret).to_be_disabled()
    s.absent("example-not-real")
    secret.scroll_into_view_if_needed()
    s.shot("S50.4")
    review(s)
    assert "example-not-real" not in exact(s)


@check("What an agent read before starts selected", real_only=True)
def shared_before(s):
    agent, _ = ready(s)
    agent.read()
    s.see("Claude Code is working")
    s.press("Stop this run")
    s.see("You stopped this run")
    link(s)
    s.see("Items you shared before start selected")
    s.see("Shared before, unchanged")
    s.see("2 of")
    s.shot("S50.3")


@check("Too much text", real_only=True)
def too_much(s):
    link(s, "Atlas", [(f"Week {week}", f"Run {week}. " + "The export stopped again. " * 40) for week in range(1, 31)])
    s.press("Select all")
    s.see("This is more than 16 KB")
    s.shot("S50.5")
    s.control("Review the exact text").click(force=True)
    s.rest()
    s.absent("Read the exact text")
    s.press("Clear")
    pick(s, "Week 2")
    s.type("Your question", LONG * 8)
    s.see("Shorten it to 1,000")
    s.control("Review the exact text").click(force=True)
    s.rest()
    s.absent("Read the exact text")


@check("300 items, long names and other alphabets", real_only=True)
def many_items(s):
    words = "Очень длинный заголовок раздела о том, почему выпуск ждёт проверку"
    link(s, "Oʻquv markazi hisobotlari", [(f"{words} {n}", f"Oʻqituvchi jadvalni {n}-marta qoʻlda yozdi.") for n in range(300)])
    s.shot("S50-300")
    pick(s, "299-marta")
    s.see("1 of 30")
    review(s, LONG.strip())
    assert "299-marta" in exact(s) and LONG.strip() in exact(s)
    s.shot("S51-long")


@check("The text is gone after 30 minutes or a reload", real_only=True)
def gone(s):
    link(s)
    pick(s, "Releases")
    address = s.path()
    s.later(1900)
    s.press("Review the exact text")
    s.see("Read the files again first")
    s.shot("S50.7")
    s.open(address)
    s.see("Read the files again first")
    s.see("A reload, another tab or a restart ends that sooner.")
    s.open("/runs/new?topic=webhook%20retries")
    s.see("Choose reports first")
    s.shot("S50.7b")


def reports(s, *leads):
    s.open(TOPIC)
    for lead in leads:
        s.page.get_by_role("checkbox").nth(lead).click(force=True)
        s.rest()
    s.press("Continue")
    s.see("Ask an agent about these reports")


@check("Choose reports and one idea", real_only=True)
def other_kinds(s):
    reports(s, 0, 1, 2)
    s.shot("S50.x1")
    s.open(f"/ideas/{CACHE}")
    s.press("Ask an agent to check this")
    s.see("Ask an agent to check this idea")
    s.shot("S50.6")
    shown = json.loads(s.page.get_by_label("The idea record").text_content())
    review(s)
    assert json.loads(exact(s))["idea"] == shown, "The record on the first screen is not the one in the text"


@check("The same text already has a result", real_only=True)
def same_text(s):
    agent, _ = ready(s)
    _, read = agent.read()
    returns(agent, read, NOTHING)
    s.see("Not enough evidence")
    link(s)
    review(s, "What slows our releases down?")
    s.see("You already have a result for exactly this text")
    s.shot("S50.8")
    s.press("Change the text")
    s.see("Choose what your agent may read")
    s.type("Your question", " And why?")
    review(s)
    s.absent("You already have a result")


# S51. Review and share

@check("Nothing can be read before the share button is pressed", real_only=True)
def nothing_before(s):
    agent = known(s)
    link(s)
    pick(s, "Releases")
    review(s, "Why?")
    assert "No review is open" in agent.call("read_context")[0]
    s.see("No idea can come back to NeedHound")
    s.see("NeedHound cannot see your limits or charges.")
    assert not s.page.locator("[data-keep='allow']").is_checked()
    s.shot("S51.1")
    s.press("Allow one result")
    s.see("It can save one result here")
    s.shot("S51.2")
    assert "No review is open" in agent.call("read_context")[0]
    assert not s.get("/state")["run"]
    seen = share(s, allow=False, press="Share and open Claude Code")
    text, _ = agent.read()
    assert text.endswith(seen.removeprefix("{")), "The agent read another text"


@check("Agents that NeedHound knows and does not know", real_only=True, empty=True)
def which_agent(s):
    link(s)
    pick(s, "Releases")
    review(s)
    s.see("Connect Claude Code first")
    s.absent("Share without a result")
    s.shot("S51.3")
    choose(s, "Other")
    s.see("Share this text once with your agent")
    s.shot("S51.8")
    choose(s, "Codex")
    s.see("Connect Codex first")
    known(s, "codex-mcp-client", "0.179.0")
    s.page.evaluate("import('/assets/js/state.js').then(m => m.check())")
    s.see("Share this text once with Codex")
    # The button came by itself. A press in the same moment was meant for something else.
    s.page.evaluate("document.querySelector(\"[data-keep='share']\").click()")
    s.rest(300)
    assert not s.get("/state")["run"], "A late click shared the text"
    s.rest(700)
    s.press("Share without a result")
    s.see("Start Codex")
    s.shot("S52.2")


@check("An agent that cannot start NeedHound is not offered", real_only=True)
def cannot_start(s):
    link(s)
    pick(s, "Releases")
    review(s)
    s.see("Share this text once with Claude Code")
    good = order(s.home, "claude")["entry"]
    for entry, words in [({**good, "command": "/old/needhound"}, "Connect Claude Code first"),
                         (good, "Share this text once with Claude Code"), (None, "Connect Claude Code first")]:
        change(s.home, "claude", entry=entry)
        s.page.evaluate("import('/assets/js/api.js').then(m => m.approve('/agents/check'))")
        s.page.evaluate("import('/assets/js/state.js').then(m => m.check())")
        s.see(words)
    s.absent("Share without a result")


@check("A signed-out agent can be configured but cannot start a review", real_only=True)
def sign_in_first(s):
    change(s.home, "claude", signed=None)
    s.page.evaluate("import('/assets/js/api.js').then(m => m.approve('/agents/check'))")
    link(s)
    pick(s, "Releases")
    review(s)
    s.see("Sign in to Claude Code first")
    s.absent("Share without a result")
    before = exact(s)
    s.press("Open Agents")
    change(s.home, "claude", signed="plan")
    s.press("Check this computer")
    s.see("Claude Code knows NeedHound now")
    s.press("Back to the text")
    s.see("Share this text once with Claude Code")
    assert exact(s) == before
    s.press("Allow one result")
    choose(s, "Other")
    assert not s.page.get_by_role("switch").is_checked()


@check("Read again offers fresh files even while the last read is in memory", real_only=True)
def read_again(s):
    link(s)
    path = s.home / "code/Harbor/README.md"
    path.write_text("A later edit before the review.")
    s.press("Read again")
    s.see("Read Harbor again")
    s.absent("A later edit")
    s.press("Read", "Choose the text")
    s.see("A later edit before the review.")
    s.absent("Removing a bad release")


@check("Another run is open", real_only=True)
def another_run(s):
    ready(s)
    reports(s, 0, 1)
    s.press("Review the exact text")
    s.see("Another run is open")
    s.absent("Share without a result")
    s.shot("S51.4")
    s.press("Stop that run")
    s.see("Share without a result")
    assert not s.get("/state")["run"]


@check("Sharing is blocked", real_only=True)
def blocked(s):
    known(s)
    link(s)
    pick(s, "Releases")
    set_blocked = "on => import('/assets/js/api.js').then(m => m.prepare('/settings', { sharing_blocked: on }))"
    s.page.evaluate(set_blocked, True)
    s.press("Review the exact text")
    s.see("Sharing is blocked")
    s.absent("Three releases went out", "#main")
    s.shot("S51.5")
    s.page.evaluate(set_blocked, False)
    s.page.evaluate("import('/assets/js/state.js').then(m => m.check())")
    s.see("Share without a result")
    # Blocked in another window after the text was on the screen.
    s.page.evaluate(set_blocked, True)
    s.press("Share without a result")
    s.see("Nothing was sent")
    s.page.evaluate("import('/assets/js/state.js').then(m => m.check())")
    s.see("Sharing is blocked")
    assert not s.get("/state")["run"]


@check("The review is too old", real_only=True)
def too_old(s):
    known(s)
    link(s)
    pick(s, "Releases")
    review(s)
    s.later(400)
    s.press("Share without a result")
    s.see("This review expired")
    s.shot("S51.6")
    assert not s.get("/state")["run"]
    s.press("Prepare it again")
    s.see("Nothing is shared yet")
    s.press("Share without a result")
    s.see("Press Enter in Claude Code")


@check("The idea changed after the text was shown", real_only=True)
def source_changed(s):
    known(s)
    s.open(f"/ideas/{CACHE}")
    s.press("Ask an agent to check this")
    s.type("Your question", "Is it solved?")
    review(s)
    s.page.evaluate("""id => import('/assets/js/api.js').then(async m => {
        const idea = (await m.get('/library')).ideas.find(one => one.id === id)
        await m.prepare('/library/' + id, { revision: idea.revision, version: idea.history[0]?.version ?? 0, action: 'save' })
    })""", CACHE)
    s.press("Share without a result")
    s.see("changed. Nothing was sent")
    s.shot("S51.7")
    assert not s.get("/state")["run"]
    s.press("Prepare it again")
    s.see("This is its record now")
    assert s.page.locator("[data-keep='question']").input_value() == "Is it solved?"
    review(s)
    assert json.loads(exact(s))["idea"]["decision"] == "saved"


# S52. Waiting

OPENED = """{ globalThis.opened = []
  globalThis.navigation?.addEventListener('navigate', event => { if (event.destination.url.startsWith('claude-cli:')) opened.push(event.destination.url) }) }"""


@check("A run waits for Claude Code", real_only=True, init=OPENED)
def waits(s):
    link(s)
    known(s).process.kill()
    pick(s, "Releases")
    s.go(s.path())
    review(s)
    share(s)
    s.rest(300)
    # Firefox does not say that a page opened a link to a program.
    if s.engine != "firefox":
        [url] = s.page.evaluate("opened")
        assert url.startswith("claude-cli://open?q=Use%20the%20needhound"), url
    s.see("Press Enter in Claude Code")
    s.see("If no terminal opened, copy this command")
    s.see("You allowed this text")
    s.absent("You shared")
    s.see("Waiting for Claude Code")
    s.shot("S52.1")
    command, again = s.page.get_by_text("claude 'Use the needhound tools.").inner_text(), s.page.get_by_role("link", name="Open Claude Code again")
    assert command.startswith("claude 'Use the needhound tools.")
    assert again.get_attribute("href").startswith("claude-cli://open?q=Use%20the%20needhound")
    s.agent().tools()
    s.see("Claude Code is connected")
    s.see("It has not read the text yet")
    s.shot("S52.3")
    s.later(500)
    s.see("Less than two minutes left")
    s.shot("S52.5")
    s.later(700)
    record(s, "The time ran out", ["S52.6", "S71.3"], "Nothing was read. The text was never shared.", "Nobody read it", "You allowed the text")
    s.absent("You shared")


@check("Stop before anybody reads", real_only=True)
def stop_early(s):
    agent, _ = ready(s)
    s.press("Stop this run")
    record(s, "You stopped this run", ["S52.7", "S71.5"], "Nothing was read. The text was never shared.")
    assert "No review is open" in agent.call("read_context")[0]


@check("A stop that fails does not say that it worked", real_only=True)
def failed_stop(s):
    agent, _ = ready(s)
    agent.read()
    s.see("Claude Code is working")
    s.network(faults=["/stop"])
    s.press("Stop this run")
    s.see("The library file could not be written.")
    s.absent("You stopped this run")
    assert s.get("/state")["run"]["state"] == "working"
    s.press("Stop this run")
    s.see("You stopped this run")
    assert not s.get("/state")["run"]


@check("Another program asks", real_only=True)
def stranger(s):
    ready(s)
    first, second = s.agent("strange-client", "1.0"), s.agent("a-very-long-client-name-" * 2, "2026.12.22-nightly")
    answers = []

    def asks(agent):
        thread = threading.Thread(target=lambda: answers.append(agent.call("read_context")), daemon=True)
        thread.start()
        return thread

    waiting = asks(first)
    allow = s.control("Let it read")
    allow.wait_for()
    allow.evaluate("button => button.click()")
    s.rest(200)
    assert s.get("/state")["run"]["state"] == "waiting", "A click in the same moment was an answer"
    s.calm()
    s.see("A program named “strange-client”, version 1.0, asked for this text. You chose Claude Code.")
    s.shot("S52.4")
    s.press("Refuse")
    waiting.join(10)
    assert not answers[0][1] and "did not allow" in answers[0][0], answers
    s.see("“strange-client” cannot read this text.")
    waiting = asks(second)
    allow.wait_for()
    s.rest(800)
    s.shot("S52.4-long")
    s.press("Let it read")
    waiting.join(10)
    assert answers[1][1], answers
    s.see("a-very-long-client-name")
    s.see("is working")
    s.absent("Claude Code is working")
    s.shot("S53.1-long")


def asks_in_vain(agent):
    with suppress(AssertionError):
        agent.call("read_context")


@check("A program that asked and left", real_only=True)
def left(s):
    ready(s)
    agent = s.agent("strange-client", "1.0")
    threading.Thread(target=asks_in_vain, args=[agent], daemon=True).start()
    allow = s.control("Let it read")
    allow.wait_for()
    s.rest(800)
    # The page still shows the question while NeedHound already knows that the program left.
    s.network(delay=4000)
    agent.process.kill()
    until("the program left", lambda: not send(s.url, "GET", "/state", {})["run"].get("asking"))
    s.network(delay=0)
    allow.click()
    s.see("does not ask any more")
    assert s.get("/state")["run"]["state"] == "waiting"


@check("My own agent, which has no known name", real_only=True)
def own_agent(s):
    link(s)
    pick(s, "Releases")
    review(s)
    choose(s, "Other")
    share(s, press="Share and copy the prompt")
    s.see("Start your agent")
    s.shot("S52-other")
    agent = s.agent("my-agent", "1.4.0")
    answers = []
    thread = threading.Thread(target=lambda: answers.append(agent.read()), daemon=True)
    thread.start()
    s.see("A program wants to read this")
    s.absent("You chose")
    s.shot("S52.4-other")
    s.rest(800)
    s.press("Let it read")
    thread.join(10)
    s.see("my-agent is working")
    returns(agent, answers[0][1], NOTHING)
    record(s, "Not enough evidence", (), "my-agent 1.4.0, as it named itself")


@check("An immediate result after Let it read shows the new idea", real_only=True)
def immediate(s):
    link(s)
    pick(s, "Releases")
    review(s)
    choose(s, "Other")
    share(s, press="Share and copy the prompt")
    s.see("only if result_allowed is true")
    agent = s.agent("fast-client")

    def answer():
        _, read = agent.read()
        returns(agent, read, ideas(read, "Check for missing release notes"))

    thread = threading.Thread(target=answer, daemon=True)
    thread.start()
    s.see("A program wants to read this")
    s.rest(800)
    s.network(delay=200)
    s.press("Let it read")
    thread.join(10)
    s.see("1 new idea for Harbor")
    s.see("Check for missing release notes")
    s.absent("The ideas were removed")


# S53. Working

@check("The agent works, a result is refused, and new ideas come", real_only=True)
def works(s):
    agent, seen = ready(s)
    text, read = agent.read()
    assert text.endswith(seen.removeprefix("{")), "The agent read another text"
    s.see("Claude Code is working")
    s.see("You shared this text")
    s.see("It named itself claude-code 2.1.354.")
    s.shot("S53.1")
    refuses(agent, read, ideas(read, "x" * 161), "The field title is wrong.")
    s.see("A result was refused")
    s.see("The field title is wrong.")
    s.shot("S53.3")
    first = ideas(read, "Stop a release that has no notes", "Undo a release with one command")
    returns(agent, read, first)
    s.see("2 new ideas for Harbor")
    s.absent("Not kept. NeedHound stores the text")
    refuses(agent, read, NOTHING, "A different result was already accepted")
    # Nothing is open, so the page looks again when the person comes back to it.
    s.page.evaluate("dispatchEvent(new Event('focus'))")
    s.see("A second, different result was refused. The first one is kept.")
    s.shot("S54.7")
    s.row()
    s.key("s")
    s.see("Saved")
    record(s, "2 new ideas for Harbor", (), "What slows our releases down?")
    s.open("/library/saved")
    s.see("Stop a release that has no notes")


@check("New ideas", real_only=True)
def new_ideas(s):
    agent, _ = ready(s)
    returns(agent, agent.read()[1], ideas(agent.read()[1], "Stop a release that has no notes", "Показывать, кто выпустил версию", "Oʻzgarishlar roʻyxatini tekshirish"))
    record(s, "3 new ideas for Harbor", ["S54.1", "S71.1"], "claude-code 2.1.354, as it named itself", "Yes, one")
    s.absent("refused")


@check("No result is allowed, then it is", real_only=True)
def no_result(s):
    agent, _ = ready(s, allow=False)
    s.see("No result may come back")
    _, read = agent.read()
    s.see("it cannot send a result back")
    s.shot("S53.2")
    refuses(agent, read, NOTHING, "did not allow a result")
    s.press("Allow one result")
    s.see("One result may come back")
    returns(agent, read, NOTHING)
    record(s, "Not enough evidence", ["S54.2", "S71.2"], "name slow steps")


@check("The agent closes when no result was allowed", real_only=True)
def closes_quietly(s):
    agent, _ = ready(s, allow=False)
    agent.read()
    s.see("Claude Code is working")
    agent.close()
    record(s, "The agent closed", ["S71-no-result"], "You did not allow a result, so its answer is only there.")


@check("Stop after reading", real_only=True)
def stop_late(s):
    agent, _ = ready(s)
    _, read = agent.read()
    s.see("Claude Code is working")
    s.press("Stop this run")
    record(s, "You stopped this run", ["S53.4", "S71.6"], "It cannot be taken back", "may count toward your plan")
    refuses(agent, read, NOTHING, "No review is open")


@check("The time runs out after reading", real_only=True)
def expires_late(s):
    agent, _ = ready(s)
    _, read = agent.read()
    s.see("Claude Code is working")
    refuses(agent, read, ideas(read, "x" * 161), "The field title is wrong.")
    s.later(1000)
    record(s, "The time ran out", ["S53.5", "S71.4"], "returned nothing in 15 minutes", "NeedHound refused its last result")
    refuses(agent, read, NOTHING, "No review is open")


@check("The agent closes", real_only=True)
def closes(s):
    agent, _ = ready(s)
    agent.read()
    s.see("Claude Code is working")
    agent.close()
    record(s, "The agent closed", ["S53.6", "S71.7"], "closed before it returned a result")


# S54. Finished

@check("Results for a project that has ideas wait for a comparison", real_only=True)
def compares(s):
    agent = known(s)
    s.open("/projects/" + s.rivet)
    link(s, "Rivet", NOTES)
    pick(s, "Releases")
    review(s)
    share(s)
    _, read = agent.read()
    returns(agent, read, ideas(read, "Show what a release is waiting for", "Compare two CI cache keys"))
    s.see("2 results to compare")
    address = s.path()
    s.shot("S54.3")
    s.go("/projects/" + s.rivet)
    s.see("Results to compare")
    s.press("Results")
    s.see("2 to compare")
    s.absent("Ideas removed")
    s.page.locator("main a[href*='/results/']").first.click()
    s.see("Results to compare")
    s.absent("The ideas in this result were removed")
    assert s.control("Compare Show what").get_attribute("href").startswith("/updates/")
    s.open(address)
    s.press("Compare Show what")
    s.see("What should happen?")
    s.press("Separate idea")
    s.see("It is now its own idea")
    s.open(address)
    s.see("1 new idea for Rivet")
    s.see("1 more result to compare")
    s.shot("S54.3-mixed")
    s.press("Compare Compare two")
    s.see("What should happen?")
    if "Which idea does it look like?" not in s.text():
        s.press("Choose another idea")
    s.page.get_by_role("radio", name="Explain CI cache misses").click(force=True)
    s.rest()
    if s.page.get_by_role("button", name="Compare", exact=True).count():
        s.press("Compare")
    s.press("Link only")
    s.see("The two are linked")
    s.open(address)
    s.see("2 ideas for Rivet")
    s.see("You joined 1 result to an idea you had.")


@check("One candidate for a topic, up to a saved idea", real_only=True)
def topic(s):
    agent = known(s)
    reports(s, 0, 1)
    review(s, "Is there a tool that already does this?")
    seen = share(s)
    text, read = agent.read()
    assert text.endswith(seen.removeprefix("{")), "The agent read another text"
    returns(agent, read, candidate(read))
    record(s, "One candidate to check", ["S54.4"])
    ran = s.path()
    s.press("Check the candidate")
    s.press("The gap is real", "The reports come from", "They describe", "The existing solution still")
    s.type("What did you check", "Relaybin docs, version 4")
    s.type("What did you find", "It only replays recorded events.")
    s.press("Save my check")
    s.see("Your check is saved")
    s.open(ran)
    s.see("You checked this candidate")
    s.absent("Check it yourself")
    s.press("Open your check")
    s.see("You confirmed this gap")


@check("One note on an idea", real_only=True)
def note(s):
    agent = known(s)
    s.open(f"/ideas/{CACHE}")
    s.press("Ask an agent to check this")
    review(s, "Is it solved?")
    seen = share(s)
    text, read = agent.read()
    assert text.endswith(seen.removeprefix("{")), "The agent read another text"
    returns(agent, read, {"kind": "note", "source": "CI logs, version 4", "observation": "The log prints the full key."})
    record(s, "One note on your idea", ["S54.5"], "The record of this idea")
    s.press("Read the note")
    s.see("The log prints the full key.")


@check("The same result again, and a different one", real_only=True)
def same_again(s):
    agent, _ = ready(s)
    _, read = agent.read()
    first = ideas(read, "Stop a release that has no notes")
    returns(agent, read, first)
    s.see("1 new idea for Harbor")
    for result, title, name in [(first, "The same result as before", "S54.6"), (NOTHING, "A different result was refused", "S54.6-late")]:
        link(s)
        review(s, "What slows our releases down?")
        s.see("You already have a result for exactly this text")
        share(s)
        _, read = agent.read()
        agent.submit(read, result)
        record(s, title, [name])
        s.press("Open that result")
        s.see("The gap that remains")


@check("The idea changes while the agent works", real_only=True)
def changes(s):
    agent = known(s)
    s.open(f"/ideas/{CACHE}")
    s.press("Ask an agent to check this")
    review(s)
    share(s)
    address = s.path()
    agent.read()
    s.see("Claude Code is working")
    s.go(f"/ideas/{CACHE}")
    s.press("Save")
    s.go(address)
    record(s, "This run ended early", ["S71-changed"], "The idea or your decision about it changed.", "The records changed")
    s.absent("You stopped")


@check("NeedHound restarts during a run", real_only=True)
def restarts(s):
    for name, reads, words in [("S71.8a", False, "Nothing was read"), ("S71.8b", True, "The text was already read")]:
        agent, _ = ready(s)
        address = s.path()
        if reads:
            agent.read()
            s.see("Claude Code is working")
        s.restart()
        s.open(address)
        record(s, "NeedHound restarted during this run", [name], words)


@check("A new search ends the run", real_only=True)
def searched(s):
    agent = known(s)
    reports(s, 0, 1)
    review(s)
    share(s)
    _, read = agent.read()
    s.see("Claude Code is working")
    with s.window(TOPIC) as other:
        other.press("Search again", "Search once")
        s.see("This run ended early", 20)
    record(s, "This run ended early", ["S71-searched"], "The topic was searched again.", "Claude Code had already read the text.", "The records changed")
    s.absent("You stopped")
    refuses(agent, read, NOTHING, "No review is open")


@check("The project is removed while the agent works", real_only=True)
def removed(s):
    agent, _ = ready(s)
    _, read = agent.read()
    s.see("Claude Code is working")
    [project] = [one["id"] for one in s.get("/projects") if one["name"] == "Harbor"]
    with s.window(f"/projects/{project}/manage") as other:
        other.press("Remove project", "Remove project")
        other.see("Harbor was removed")
    s.returned()
    s.see("Nothing was saved")
    s.see("The project was removed while the agent worked, so there is no place for the result.")
    s.shot("S54.8")
    refuses(agent, read, NOTHING, "No review is open")


@check("Block sharing while a run is open", real_only=True)
def block_sharing(s):
    agent, seen = ready(s)
    s.go("/settings/sharing")
    s.see("Claude Code may read this text")
    s.page.get_by_text("Show the exact text").click()
    assert seen in s.page.locator("pre").all_text_contents(), "Settings shows another text"
    s.page.locator("[data-keep='block']").click()
    s.see("A run is open, so sharing is not blocked yet")
    assert s.get("/state")["run"]
    s.press("Stop the run and block sharing")
    s.see("No text can leave NeedHound")
    state = s.get("/state")
    assert not state["run"] and state["settings"]["sharing_blocked"]
    assert "No review is open" in agent.call("read_context")[0]


@check("Leave, and the result is announced", real_only=True)
def leaves(s):
    agent, _ = ready(s)
    _, read = agent.read()
    s.see("Claude Code is working")
    s.go("/discover")
    s.see("Find a need worth")
    returns(agent, read, ideas(read, "Stop a release that has no notes"))
    s.see("Claude Code returned 1 idea for Harbor.")
    s.press("Show")
    s.see("1 new idea for Harbor")


@check("Slow answers never bring an old state back", real_only=True)
def slow(s):
    agent, _ = ready(s, allow=False)
    s.network(delay=900)
    agent.read()
    s.see("Claude Code is working")
    s.press("Allow one result")
    s.see("One result may come back")
    for _ in range(12):
        s.rest(250)
        s.absent("No result may come back")
    s.network(delay=0)
    s.press("Stop this run")
    s.see("You stopped this run")


@check("An answer from before a permission does not take it back", real_only=True)
def old_answer(s):
    agent, _ = ready(s, allow=False)
    agent.read()
    s.see("Claude Code is working")
    s.network(delay=2500)
    s.page.evaluate("import('/assets/js/state.js').then(m => { m.changes.dispatchEvent(new Event('expired')) })")
    s.network(delay=0)
    s.press("Allow one result")
    s.see("One result may come back")
    for _ in range(14):
        s.rest(250)
        s.absent("No result may come back")
    s.page.locator("[data-keep='Stop this run']").dblclick(delay=40)
    s.see("You stopped this run")


@check("A second tab stops the run", real_only=True)
def second_tab(s):
    ready(s)
    s.page.evaluate("id => import('/assets/js/api.js').then(m => m.approve(`/runs/${id}/stop`))", s.path().split("/")[-1])
    s.press("Stop this run")
    s.see("You stopped this run")
    s.see("This run already ended.")


if __name__ == "__main__":
    main("runs")
