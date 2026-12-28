"""Go through every state of Discover, S30 to S37, against the real server and fake sources.

  uv run --with playwright==1.66.0 tests/discover.py app
  SCREENS=folder ... tests/discover.py app      also keep a picture of each state in both themes and three sizes

Build the program first (cargo +stable build --locked). A scripted agent uses its `needhound mcp`.

Each state is audited where a person meets it. stage.py explains the other options.
"""

import json
import os
import re
import signal
import sqlite3
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from pathlib import Path
from urllib.parse import quote, urlsplit

from playwright.sync_api import expect

from agent import Agent
from audit import audit
from fixture import fixture
from stage import check as stage_check, main

HOOKS = "/discover/webhook%20retries"
GITHUB, ASK = "search/issues", "api/v1/search"
SCREENS = os.environ.get("SCREENS")
LOOKS = [(size, theme) for size in ((1440, 900), (1024, 768), (720, 900)) for theme in ("light", "dark")]
CANDIDATE = {
    "kind": "candidate", "title": "Show every header of a retry", "audience": "Small teams that receive webhooks",
    "need": "Two teams cannot tell which attempt they look at.", "need_line": "Two teams cannot see the attempt number",
    "proposal": "Keep the headers of each attempt next to its body.", "alternative": "Parcelkit dashboard",
    "existing_capability": "It shows the body and status of each delivery.",
    "gap": "It hides the headers, so the attempt number is lost.", "gap_line": "Headers of each attempt are hidden",
    "reports": [{"id": "hn:41830022", "quote": "we still miss the header that says which attempt it is"},
                {"id": "github:parcelkit/parcelkit#80", "quote": "We need the attempt number"}],
    "comparison": {"id": "github:parcelkit/parcelkit#80", "quote": "The dashboard shows the body but not the headers."},
}
WEAK = {"kind": "insufficient_evidence", "reason": "The two reports do not describe the same need."}


def check(title, at="/discover", **options):
    """These checks need the real server. design.py audits the same states in the mock."""
    def add(body):
        def run(s):
            if s.real:
                body(s)
        return stage_check(title, at, **options)(run)
    return add


def state(s, *names):
    """This is the numbered state on the screen: nothing overlaps, and everything can be read."""
    page, looks = s.page, LOOKS if SCREENS else [LOOKS[0], LOOKS[-1]]
    for (width, height), theme in looks:
        page.set_viewport_size({"width": width, "height": height})
        page.emulate_media(color_scheme=theme, reduced_motion="reduce")
        audit(page)
        for name in names if SCREENS else ():
            Path(SCREENS).mkdir(parents=True, exist_ok=True)
            page.screenshot(path=f"{SCREENS}/{name}-{width}-{theme}.png")
    page.set_viewport_size({"width": 1440, "height": 900})
    page.emulate_media(color_scheme="light")


def requests(s):
    log = s.home / "requests"
    return log.read_text().splitlines() if log.exists() else []


def mode(s, name):
    (s.home / "mode").write_text(name)


def hold(s, part):
    """Requests with this part in their address wait for an answer. Without a part, nothing waits."""
    file = s.home / "hold"
    if part:
        file.with_suffix(".new").write_text(part)
        file.with_suffix(".new").replace(file)
    else:
        file.unlink(missing_ok=True)


def database(s):
    return closing(sqlite3.connect(s.home / ".needhound/needhound.sqlite3"))


def review(s, topic):
    s.open("/discover")
    s.type("Topic", topic)
    s.press("Review the search")
    s.see("This is everything that would leave your computer")
    s.see("The 10 open public issues that match these words best.")
    s.see("Up to 20 Ask HN posts that match these words best.")
    s.see("these words go to Algolia")
    s.see("hn.algolia.com")


def elsewhere(s, topic="webhook retries"):
    """Another tab searches. This tab only learns that something changed."""
    s.page.evaluate("""async topic => {
        const { prepare, approve } = await import('/assets/js/api.js')
        await approve('/public/discover', await prepare('/public/discover', { topic }))
    }""", topic)
    s.page.evaluate("import('/assets/js/state.js').then(m => m.check())")


def report(s, title):
    """The button that opens one report."""
    return s.page.get_by_role("button", name=title, exact=True)


def boxes(s, title="", **state):
    """The boxes that choose a report."""
    return s.page.get_by_role("checkbox", name=re.compile("^Choose: " + re.escape(title)), **state)


def pick(s, *titles):
    for title in titles:
        boxes(s, title).click(force=True)
        s.rest()


def share(s, question):
    """Share two reports of the seeded search with Claude Code and allow one result, through the routes."""
    topic = s.get("/public/discover/webhook%20retries")
    target = {"kind": "discover", "topic": topic["topic"], "revision": topic["revision"],
              "ids": [one["id"] for one in CANDIDATE["reports"]]}
    return s.page.evaluate("""async wanted => {
        const { prepare, approve } = await import('/assets/js/api.js'), { nonce } = await prepare('/runs', wanted)
        const run = await approve('/runs', { nonce, agent: 'claude', allow_result: true })
        await (await import('/assets/js/state.js')).refresh('state')
        return run.id
    }""", {"target": target, "question": question})


def returned(s, reply=CANDIDATE, question=None):
    """An agent reads the two reports and returns this. The answer is the address of its result."""
    with Agent(s.home) as agent:
        run = share(s, question)
        _, review = agent.read()
        answer, accepted = agent.submit(review, reply)
        assert accepted, answer
        topic = s.get("/public/discover/webhook%20retries")
    assert s.get(f"/runs/{run}")["ended"]
    return f"{HOOKS}/{topic['analyses'][0]['reference']}"


def ask(s, agent, reply, question=None):
    """From the chosen reports to a result, as a person does it with a program that NeedHound does not know."""
    s.see("Ask an agent about these reports")
    if question:
        s.page.get_by_label("Your question").fill("")
        s.type("Your question", question)
    s.press("Review the exact text", "Other", "Allow one result")
    shown = s.page.get_by_label("Exact text to share").text_content()
    with ThreadPoolExecutor(1) as pool:
        s.press("Share and copy the prompt")
        s.see("Start your agent")
        reading = pool.submit(agent.read)
        s.see("A program wants to read this")
        assert not reading.done(), "It read the text before the person allowed it"
        s.rest(800)
        s.press("Let it read")
        text, review = reading.result(timeout=10)
    assert text.endswith(shown.removeprefix("{")), "The agent read another text"
    answer, accepted = agent.submit(review, reply)
    assert accepted, answer


def confirm(s):
    s.press("The gap is real", "The reports come from", "They describe", "The existing solution still")


def describe(s):
    s.type("What did you check", "Parcelkit documentation, version 8.4")
    s.type("What did you find", "The page for deliveries shows no headers.")


@check("No topics, a refused topic and one from search", empty=True)
def topics_empty(s):
    s.see("Your topics stay here after the first search")
    state(s, "S30.1")
    s.type("Topic", "вебхуки & повторы")
    s.press("Review the search")
    s.see("Use English letters, digits, spaces and hyphens only")
    state(s, "S30.3")
    s.open("/discover?topic=invoice%20reminders")
    assert s.page.get_by_label("Topic", exact=True).input_value() == "invoice reminders"
    state(s, "S30.4")
    s.open("/discover/invoice%20reminders")
    s.see("This topic is not in your library")
    assert not requests(s)


@check("Topics with their history")
def topics(s):
    s.see("Your topics")
    s.see("5 reports")
    s.see("One report is not enough for an idea")
    state(s, "S30.2")
    s.press("webhook retries")
    s.see("Which describe the same need?")


@check("Cancel, expiry and a repeat leave the network alone")
def reviews(s):
    review(s, "invoice reminders")
    s.see('"invoice reminders" is:issue is:open is:public in:title,body')
    s.calm()
    state(s, "S31.1")
    s.press("Cancel")
    assert s.page.get_by_label("Topic", exact=True).input_value() == "invoice reminders", "Cancel lost the topic"
    s.press("Review the search")
    s.see("is:issue is:open")
    s.later(3600)
    s.press("Search once")
    s.see("This review expired. Nothing was sent.")
    state(s, "S31.4")
    s.press("Prepare it again")
    s.absent("This review expired")
    s.open("/discover")
    review(s, "Webhook  Retries")
    s.see("Search again for “webhook retries”")
    state(s, "S31.2")
    assert not requests(s), requests(s)


@check("A local proposal is not an idea until the person checks the gap", empty=True)
def local_proposal(s):
    reviewed = "2026-12-12T12:00:00Z"
    def source(key, title, excerpt, url):
        return {"checked": reviewed, "error": None, "reports": [
            dict(id=key, title=title, excerpt=excerpt, url=url, published=reviewed, digest=key)]}
    pages = {
        "github": source("github:90", "Duplicate webhook delivery", "The event identifier stays the same after a duplicate.",
                         "https://github.com/parcelkit/parcelkit/issues/90"),
        "ask": source("hn:48", "Webhook retries arrive twice", "Our webhook ran twice after a timeout.",
                      "https://news.ycombinator.com/item?id=48"),
    }
    with database(s) as db:
        db.execute("INSERT INTO discover VALUES (?, 1, NULL, ?, 0)", ("webhook retries", json.dumps(pages)))
        db.commit()
    s.open("/")
    s.see("1 proposal to check")
    s.press("webhook retries")
    s.see("Duplicate guard for webhooks")
    state(s, "local-proposal")
    s.press("Review proposal")
    s.see("Proposal, not an agent result")
    s.absent("Agent’s claim")
    assert s.page.locator(".proof mark").count() == 2
    assert not s.get("/library")["ideas"]
    state(s, "local-check")
    confirm(s)
    s.type("What did you check", "Parcelkit documentation")
    s.type("What did you find", "It retries but does not prevent duplicates.")
    s.press("Save my check")
    s.see("This is now an idea on Home")
    s.page.get_by_role("button", name="Save", exact=True).click()
    s.see("Remove from Saved")
    s.open(HOOKS)
    s.see("No new local proposal")
    s.absent("Review proposal")
    s.press("Refine topic")
    s.see("Review the search")
    assert s.page.get_by_label("Topic", exact=True).input_value() == "webhook retries"
    s.open("/library/saved")
    s.see("Duplicate guard for webhooks")
    assert not requests(s)


@check("Separate feature requests supply a shared task and two exact constraints", empty=True)
def repeated_request(s):
    date = "2026-12-12T12:00:00Z"
    detail = "Sorting specimens should keep the selected filters."
    reports = [
        dict(id="github:91", url="https://github.com/sample/atlas/issues/91", title="Sort specimens by location",
             excerpt=f"A related PR should include tests and documentation. {detail}", published=date, digest="a"),
        dict(id="github:92", url="https://github.com/sample/museum/issues/92", title="Sort specimens by date",
             excerpt="We need a separate control for date order.", published=date, digest="b"),
    ]
    pages = {"github": {"checked": date, "reports": reports}, "ask": {"checked": date, "reports": []}}
    with database(s) as db:
        db.execute("INSERT INTO discover VALUES (?, 1, NULL, ?, 0)", ("museum inventory", json.dumps(pages)))
        db.commit()
    s.open("/discover/museum%20inventory")
    s.see("Sort specimens by location or date")
    s.see(detail)
    s.absent("A related PR", ".suggestion")
    s.press("Review proposal")
    s.see("Both passages describe the same action")
    assert s.page.locator(".proof mark").all_text_contents() == [detail, reports[1]["title"]]
    assert not s.get("/library")["ideas"]
    assert not requests(s)


@check("A scheduled result comes first", HOOKS)
def scheduled(s):
    s.page.evaluate("""async () => {
        const { get, prepare, approve } = await import('/assets/js/api.js'), kind = 'discover', target = 'webhook retries'
        const { nonce } = await prepare('/public/schedule/review', { kind, target, version: 0, hours: 6 })
        await approve('/public/schedule/review', { kind, target, nonce })
        await prepare('/public/schedule/runner', { active: true })
    }""")
    s.later(6 * 3600 + 5)
    s.open(HOOKS)
    s.see("1 read to review", 30)
    before = len(requests(s))
    s.press("Search again")
    s.see("Keep in Discover")
    state(s, "S31.5")
    s.open("/discover")
    s.type("Topic", "WEBHOOK retries")
    s.press("Review the search")
    s.see("Keep in Discover")
    assert len(requests(s)) == before


@check("Watch a search, leave it, come back and stop it", HOOKS)
def stop(s):
    hold(s, GITHUB)
    s.press("Search again", "Search once")
    s.see("Searching for “webhook retries”")
    s.see("Checking now")
    state(s, "S32.1")
    hold(s, ASK)
    s.see("Done, 4 reports")
    state(s, "S32.2")
    s.press("Discover")
    s.see("Searching now")
    s.press("webhook retries")
    s.see("Done, 4 reports")
    state(s, "S32.3")
    s.press("Stop")
    s.see("You stopped a newer search. GitHub had finished and is kept.")
    s.see("Finish the search first")
    assert not boxes(s).count(), "Reports of an unfinished search can be chosen"
    state(s, "S32.4")
    hold(s, None)
    s.rest(300)
    assert len(requests(s)) == 2, f"A request left after Stop: {requests(s)}"
    s.press("Show the newer reports")
    s.see("Ask HN was not finished")
    s.see("4 separate reports")
    s.press("Continue the search")
    s.see("Search only Ask HN")
    s.see("Not contacted")
    s.calm()
    state(s, "S31.3")
    s.press("Try again once")
    s.see("Which describe the same need?", 15)
    s.see("5 separate reports")
    assert sum(GITHUB in one for one in requests(s)) == 1, "GitHub was asked again"
    assert sum(ASK in one for one in requests(s)) == 2, "Ask HN was asked more than once in a search"
    s.open("/activity")
    s.see("to hn.algolia.com")
    s.see("to GitHub and hn.algolia.com")


@check("Stop the first search of a topic", empty=True)
def stop_first(s):
    hold(s, GITHUB)
    review(s, "webhook retries")
    s.press("Search once")
    s.see("Checking now")
    s.press("Stop")
    s.see("Nothing was collected")
    hold(s, ASK)
    s.press("Review the search", "Search once")
    s.see("Done, 4 reports")
    s.press("Stop")
    s.see("GitHub had finished, and its reports are kept. Search again to add Ask HN.")
    state(s, "S32.4b")
    s.press("Show 4 reports from GitHub")
    s.see("Finish the search first")
    s.open("/discover")
    s.see("The search is not complete yet")


@check("NeedHound is killed during a search", HOOKS)
def killed(s):
    hold(s, ASK)
    s.press("Search again", "Search once")
    s.see("Done, 4 reports")
    os.kill(int((s.home / "pid").read_text()), signal.SIGKILL)
    s.see("NeedHound is not running")
    hold(s, None)
    with fixture(s.home, urlsplit(s.url).port):
        before = len(requests(s))
        s.open(HOOKS)
        s.see("NeedHound restarted during a newer search. GitHub had finished and is kept.")
        state(s, "S32.5")
        assert len(requests(s)) == before, "A search went on by itself"
        s.press("Continue the search")
        s.see("Search only Ask HN")
        s.press("Try again once")
        s.see("Which describe the same need?", 15)
        assert sum(GITHUB in one for one in requests(s)) == 1


@check("Reports, one report and no reports", HOOKS)
def reports(s):
    s.see("5 separate reports")
    state(s, "S33.1", "S35.1")
    s.open("/discover/csv%20exports")
    s.see("Not enough for an idea")
    assert not boxes(s).count()
    state(s, "S33.7")
    review(s, "unrelated words")
    s.press("Search once")
    s.see("This does not mean nobody has the problem", 15)
    state(s, "S33.2")


@check("One source fails in the first search", empty=True)
def one_failed(s):
    mode(s, "limited")
    review(s, "webhook retries")
    s.press("Search once")
    s.see("GitHub refused more requests for now.", 15)
    s.see("Wait a few minutes before you try again")
    state(s, "S33.3")
    mode(s, "complete")
    s.press("Try GitHub again")
    s.see("Try the failed source again")
    s.press("Try again once")
    s.see("Which describe the same need?", 15)
    s.press("Search again", "Search once")
    s.see("Same reports as last time", 15)
    state(s, "S33.6")


@check("A newer search fails beside a complete one", HOOKS)
def newer_failed(s):
    mode(s, "offline")
    s.press("Search again", "Search once")
    s.see("Ask HN failed, so this search is not complete", 15)
    s.see("Finish the search first")
    state(s, "S33.5")
    s.press("Show the complete search")
    s.see("5 separate reports")
    s.see("This is the last complete search")
    assert not boxes(s).count()
    mode(s, "down")
    s.press("Search again", "Search once")
    s.see("Neither source answered", 15)
    s.see("GitHub did not answer.")
    state(s, "S33.4")
    s.open("/discover")
    s.see("GitHub and Ask HN failed")


@check("Ask HN refuses, or answers with something else", HOOKS)
def ask_failed(s):
    for name, words in (("ask_limited", "Ask HN refused more requests for now."),
                        ("ask_text", "Ask HN gave an answer that NeedHound cannot use.")):
        mode(s, name)
        s.open(HOOKS)
        s.press("Search again", "Search once")
        s.see(words, 15)
        s.see("4 separate reports")
    mode(s, "complete")
    s.press("Try Ask HN again")
    s.see("Not contacted")
    s.see("hn.algolia.com")
    s.press("Try again once")
    s.see("Which describe the same need?", 15)
    assert sum(ASK in one for one in requests(s)) == 3


@check("A schedule for the old search of Ask HN asks again", HOOKS)
def old_schedule(s):
    s.page.evaluate("""async () => {
        const { prepare, approve } = await import('/assets/js/api.js'), kind = 'discover', target = 'webhook retries'
        const { nonce } = await prepare('/public/schedule/review', { kind, target, version: 0, hours: 6 })
        await approve('/public/schedule/review', { kind, target, nonce })
    }""")
    with database(s) as db, db:
        db.execute("""UPDATE schedules SET scope=json_remove(json_set(scope, '$.ask',
            'hacker-news.firebaseio.com · /v0/askstories.json and up to 12 /v0/item/{id}.json posts'), '$.words')""")
    s.open("/schedule")
    s.see("What it may read has changed")
    s.press("Set up")
    s.see("webhook retries to hn.algolia.com")
    s.press("Replace the schedule")
    s.see("The schedule is set")
    assert not requests(s)


@check("Read each kind of report with the keyboard", HOOKS)
def lead(s):
    report(s, "Preview the retry schedule").focus()
    s.key("Enter")
    link = s.page.get_by_role("link", name="Open the original")
    assert link.get_attribute("href") == "https://github.example/relaybin/relaybin/issues/67"
    assert link.get_attribute("rel") == "noopener noreferrer"
    state(s, "S34.1")
    s.press("Next report")
    s.see("The excerpt is cut here")
    state(s, "S34.3")
    report(s, "Show the headers of each attempt").focus()
    s.key("ArrowUp")
    assert s.focused() == "Preview the retry schedule"
    report(s, "Signature check fails when an event is replayed").focus()
    s.key("Enter")
    s.see("Grouped because the reports link to each other")
    assert s.page.get_by_role("link", name="Open the original").count() == 2
    state(s, "S34.2")


@check("Choose reports, up to three", HOOKS)
def choose(s):
    pick(s, "Signature check fails")
    s.control("Continue").click(force=True)
    s.see("One report is not enough")
    assert s.path() == HOOKS
    state(s, "S35.2")
    pick(s, "Ask HN: How do you test", "Show the headers")
    s.absent("One report is not enough")
    state(s, "S35.3")
    pick(s, "Retries arrive out of order")
    s.see("Three reports at most")
    assert boxes(s, checked=True).count() == 3
    state(s, "S35.4")
    s.press("Remove Signature check fails", "Remove Show the headers")
    pick(s, "Preview the retry schedule")
    s.see("You already have a result for exactly these reports")
    state(s, "S35.5")
    s.press("Continue")
    s.see("Ask an agent about these reports")
    s.page.go_back()
    s.see("Which describe the same need?")
    assert boxes(s, checked=True).count() == 2, "The choice is lost"
    elsewhere(s)
    s.see("The search changed, so your choice was cleared", 15)
    assert not boxes(s, checked=True).count()
    state(s, "S35.6")


@check("A candidate stays a candidate until the person checks it", HOOKS)
def candidate(s):
    ideas = len(s.get("/library")["ideas"])
    address = returned(s)
    s.open(HOOKS)
    s.page.set_viewport_size({"width": 720, "height": 900})
    expect(s.page.get_by_role("link", name="Show every header")).to_be_visible()
    state(s, "S33.1-candidate")
    s.see("Candidate, waiting for your check")
    s.press("Show every header")
    s.see("Check it yourself")
    assert s.page.locator("mark").count() == 3, "A quote is not shown in its report"
    s.see("Agent’s claim, not checked")
    state(s, "S36.1")
    assert s.copied()["reference"] == address.rpartition("/")[2]
    assert len(s.get("/library")["ideas"]) == ideas, "A candidate became an idea by itself"
    s.press("The gap is real")
    state(s, "S37.1")
    s.press("Save my check")
    s.see("Confirm all three, or choose another answer.")
    s.press("The reports come from", "They describe", "The existing solution still")
    s.absent("Confirm all three")
    s.press("Save my check")
    s.see("Name the page or document you checked.")
    s.page.keyboard.type("R")
    s.absent("Name the page or document you checked.")
    s.key("Backspace")
    s.press("Save my check")
    s.see("Name the page or document you checked.")
    state(s, "S37.2")
    s.press("Not enough evidence")
    s.type("Why is it", "д" * 600)
    s.press("Save my check")
    s.see("Shorten this to 1,024 bytes. It has 1,200.")
    state(s, "S37.3")
    s.press("The gap is real")
    describe(s)
    s.press("Save my check")
    s.see("This looks like an idea you already have")
    assert s.path().startswith("/updates/"), s.path()
    assert len(s.get("/library")["ideas"]) == ideas
    state(s, "S37.6")
    s.open(address)
    s.see("You confirmed this gap")


@check("From reports to an idea with an agent, and another question about the same reports", HOOKS)
def first_idea(s):
    with database(s) as db, db:
        db.execute("DELETE FROM discover_analyses")
    s.open(HOOKS)
    ideas = len(s.get("/library")["ideas"])
    pick(s, "Ask HN: How do you", "Show the headers")
    s.press("Continue")
    with Agent(s.home, "my-agent", "1.4.0") as agent:
        ask(s, agent, CANDIDATE, "Which attempt do they look at?")
        s.see("One candidate to check")
        assert len(s.get("/library")["ideas"]) == ideas, "A candidate became an idea by itself"
        s.press("webhook retries")
        s.see("You already have a result for exactly these reports")
        s.press("Continue", "Review the exact text")
        s.see("You already have a result for exactly this text")
        s.press("Change the text")
        ask(s, agent, WEAK, "Is this one team?")
        s.see("Not enough evidence")
    s.press("Open webhook retries")
    s.see("You already have 2 results for exactly these reports")
    s.see("You asked: Is this one team?")
    s.see("You asked: Which attempt do they look at?")
    state(s, "S35.5-two")
    s.press("Open the newest")
    s.see("The agent found too little evidence")
    s.see("You asked: Is this one team?")
    s.press("webhook retries", "Show every header")
    s.see("You asked: Which attempt do they look at?")
    confirm(s)
    describe(s)
    s.press("Save my check")
    s.see("Your check is saved. This is now an idea on Home.")
    assert s.path().startswith("/ideas/")
    state(s, "S37.4")
    s.open(HOOKS)
    s.see("Your idea")
    idea = next(one for one in s.get("/public/discover/webhook%20retries")["analyses"] if one["idea_id"])
    s.open(f"{HOOKS}/{idea['reference']}")
    s.see("Open the idea")
    state(s, "S36.5")


@check("A new search ends the run that reads its reports", HOOKS)
def search_ends_run(s):
    with Agent(s.home) as agent:
        run = share(s, None)
        _, review = agent.read()
        s.press("Search again")
        s.see("A new search ends that run")
        s.calm()
        state(s, "S31.2-run")
        assert s.get(f"/runs/{run}")["state"] == "working", "Only looking at the search ended the run"
        s.press("Search once")
        s.see("Which describe the same need?", 15)
        assert not agent.submit(review, CANDIDATE)[1], "A result about the old reports came in"
    assert s.get(f"/runs/{run}")["refused"] == "The topic was searched again."
    assert len(s.get("/public/discover/webhook%20retries")["analyses"]) == 1


@check("Checks that give no idea", HOOKS)
def no_idea(s):
    s.open(returned(s, WEAK))
    s.see("The agent found too little evidence")
    state(s, "S36.2")
    address = returned(s, question="Is it solved in a newer version?")
    s.open(address)
    s.press("It is already solved")
    s.type("What solves it", "Parcelkit 9.0 release notes")
    s.type("What did you find", "Version 9.0 shows the headers.")
    s.press("Save my check")
    s.see("You found that this is already solved")
    state(s, "S37.5")
    s.open(address)
    state(s, "S36.4")


@check("Another window is first, and the typed text stays", HOOKS)
def overtaken(s):
    text = "Обе заявки прислала одна команда"
    s.open(returned(s))
    s.press("Not enough evidence")
    s.type("Why is it", text)
    # The same reports with a new number: the check is refused once, then saved.
    with database(s) as db, db:
        db.execute("UPDATE discover SET revision=revision+1 WHERE topic='webhook retries'")
    s.press("Save my check")
    s.see("This topic changed in another window. Your text is still here.")
    assert s.page.get_by_label("Why is it not enough?").input_value() == text
    state(s, "S37.7")
    s.press("Save my check")
    s.see("You found too little evidence")
    s.see(text)

    s.open(returned(s, question=text))
    s.press("Not enough evidence")
    s.type("Why is it", text)
    elsewhere(s)
    s.see("Newer reports exist", 15)
    s.see("What you typed was not saved")
    s.see(text)
    state(s, "S36.3")


@check("Another window removes the topic", HOOKS)
def removed(s):
    s.see("Which describe the same need?")
    with database(s) as db, db:
        db.execute("DELETE FROM discover WHERE topic='webhook retries'")
    s.page.evaluate("import('/assets/js/state.js').then(m => m.check())")
    s.see("This topic is not in your library")


@check("Long text and Uzbek text fit", HOOKS)
def long_text(s):
    words = "Mijozlar o‘zgarishlarni qo‘lda tekshirishadi, chunki hisobot ularni ko‘rsatmaydi. "
    whole = "Клиенты проверяют изменения вручную. "
    reply = CANDIDATE | {"title": (words * 2)[:150].strip(), "need": (words * 12)[:900].strip(), "gap": (whole * 14)[:500].strip(),
                         "proposal": (whole * 14)[:500].strip(), "alternative": "Kuzatuvchi" * 12, "audience": words.strip()}
    del reply["need_line"], reply["gap_line"]
    address = returned(s, reply, (words * 12)[:900])
    s.open(address)
    s.see("Check it yourself")
    state(s, "S36.1-long")
    s.open(HOOKS)
    state(s, "S33.1-long")
    topic = "a-" * 32
    review(s, topic)
    state(s, "S31.1-long")


@check("300 topics", empty=True)
def many(s):
    page = json.dumps({"ask": {"checked": "2026-12-12T12:00:00Z", "error": None, "reports": []},
                       "github": {"checked": "2026-12-12T12:00:00Z", "error": None, "reports": []}})
    with database(s) as db, db:
        db.executemany("INSERT INTO discover VALUES (?, 1, NULL, ?, 0)", [(f"topic {n}", page) for n in range(300)])
    s.open("/discover")
    expect(s.page.get_by_role("link", name=re.compile("^topic "))).to_have_count(300)
    s.press("Review the search")
    s.see("Type a topic first.")


@check("The disk is full", HOOKS)
def full(s):
    with database(s) as db:
        db.execute("CREATE TRIGGER full BEFORE UPDATE ON discover BEGIN SELECT RAISE(ABORT, 'full'); END")
        s.press("Search again", "Search once")
        s.see("Nothing was sent. NeedHound could not read or write its library.")
        assert not requests(s), "A search that cannot be saved contacted a service"
        db.execute("DROP TRIGGER full")
        s.press("Prepare it again")
        hold(s, GITHUB)
        s.press("Search once")
        s.see("Checking now")
        db.execute("CREATE TRIGGER full BEFORE INSERT ON discover BEGIN SELECT RAISE(ABORT, 'full'); END")
        hold(s, None)
        s.see("A newer search was not saved", 15)
        s.see("5 separate reports")
        db.execute("DROP TRIGGER full")
    assert len(requests(s)) == 1


@check("A search ends while the person reads another screen", HOOKS)
def background(s):
    hold(s, ASK)
    s.press("Search again", "Search once")
    s.see("Done, 4 reports")
    s.go("/settings")
    s.see("Theme")
    hold(s, None)
    s.see("The search for “webhook retries” is finished.", 15)
    assert s.path() == "/settings", "The screen moved by itself"
    s.press("Show")
    s.see("Which describe the same need?")


@check("Double clicks and slow answers send one search", HOOKS)
def double(s):
    s.network(delay=700)
    s.control("Search again").dblclick()
    s.see("Search again for")
    s.rest(900)
    assert not requests(s), "The second click of a double click approved the search"
    s.control("Search once").dblclick()
    s.see("Which describe the same need?", 20)
    s.see("today")
    assert sum(GITHUB in one for one in requests(s)) == 1


if __name__ == "__main__":
    main("discover")
