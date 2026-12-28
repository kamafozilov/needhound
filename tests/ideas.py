"""Home, one idea, what changed, decisions, comparing results, the library and search, on the real server.

Each check names the states of the contract that it reaches. Every state is audited in both themes at three sizes.
Set NEEDHOUND_SCREENS to a folder to keep a picture of each one. stage.py explains how to run this file.
"""

import json
import os
import re
from pathlib import Path

from playwright.sync_api import expect

from audit import audit
from stage import CACHE, IDEAS, check, main

LOOKS = [((1440, 900), "light"), ((1024, 768), "dark"), ((720, 900), "light"),
         ((1440, 900), "dark"), ((1024, 768), "light"), ((720, 900), "dark")]
WEBHOOK, FLAKY = "A sandbox for webhook retries", "Group flaky tests by failure"
LONG = ("Ночной экспорт блокирует таблицы отчётов, и бухгалтерия ждёт до девяти утра, oʻqituvchilar esa jadvalni "
        "qoʻlda qayta yozadi, because each failed step starts the whole copy again from the first table. ")
NOW = "2026-12-22 13:40:00"


def show(s, state):
    """Audit the open screen at every size in both themes."""
    s.page.emulate_media(reduced_motion="reduce")
    s.rest(120)
    for (width, height), theme in LOOKS:
        s.page.emulate_media(color_scheme=theme)
        s.page.set_viewport_size({"width": width, "height": height})
        s.rest(60)
        try:
            audit(s.page)
        except AssertionError as error:
            raise AssertionError(f"{state} at {width} {theme}: {error}") from None
        if folder := os.environ.get("NEEDHOUND_SCREENS"):
            Path(folder).mkdir(parents=True, exist_ok=True)
            s.page.screenshot(path=f"{folder}/{state}-{width}-{theme}.png")
    s.page.set_viewport_size({"width": 1440, "height": 900})
    s.page.emulate_media(color_scheme="light")


# Records that need an agent, an older version or another day

def ideas(s):
    return {(one.get("recommendation") or {}).get("summary", {}).get("title") or one["analysis"]["reply"]["title"]: one
            for one in s.get("/library")["ideas"]}


def idea(s, id=CACHE):
    return next(one for one in s.get("/library")["ideas"] if one["id"] == id)


def decide(s, id, *states, start=0):
    with s.library() as db:
        for version, state in enumerate(states, start + 1):
            db.execute("INSERT INTO decisions VALUES (?, ?, ?, ?)", (id, version, state, f"2026-12-22 04:0{version}:00"))


def close(s, id, source="Rivet cache logs, version 5"):
    with s.library() as db:
        db.execute("INSERT INTO gap_checks VALUES (?, 1, 1, '2026-12-21 10:20:00', ?)", (id, source))


def result(s, key, title, reports=None, near=CACHE, **changes):
    """A later result of an agent for the same project as another idea. It waits for a comparison."""
    snapshot = key * 32
    with s.library() as db:
        project, old = db.execute("SELECT project_id, snapshot FROM ideas WHERE id=?", (near,)).fetchone()
        new = json.loads(old)
        new["summary"] |= {"title": title} | changes
        new["reports"] = new["reports"] if reports is None else reports(new["reports"])
        db.execute("INSERT INTO ideas VALUES (?, ?, 1, ?)", (snapshot, project, json.dumps(new)))
        db.execute("INSERT INTO local_results VALUES (?, ?, ?, ?, ?, NULL, NULL)",
                   (project, key.encode(), key * 24, NOW, snapshot))
        db.execute("INSERT INTO project_observations VALUES (?, unixepoch(?) * 1000000)", (snapshot, NOW))
        db.execute("INSERT INTO result_agents VALUES (?, 'codex')", (key * 24,))
        db.execute("INSERT INTO idea_links (snapshot_id) VALUES (?)", (snapshot,))
    return snapshot


def later(reports):
    return [reports[0], reports[1] | {"text": "Runs #8420 and #8421 used Node 20 and Node 22. Run #8460 misses as well."},
            {"id": "README.md#8", "heading": "December", "text": "Run #8460 downloaded every dependency again.", "url": ""}]


def candidate(s, title, quote):
    """A checked Discover result about the same need, from a later search of the same topic."""
    snapshot, day = "d" * 32, "2026-12-22T13:00:00Z"
    with s.library() as db:
        topic, reviewed, reply, assessment = db.execute(
            "SELECT topic, reviewed, reply, assessment FROM discover_analyses WHERE idea_id=?",
            (ideas(s)[WEBHOOK]["id"],)).fetchone()
        reviewed, reply = json.loads(reviewed), json.loads(reply)
        reviewed |= {"ask_checked": day, "github_checked": day}
        reviewed["reports"][0] |= {"excerpt": quote, "digest": "e" * 64}
        reply["title"], reply["reports"][0]["quote"] = title, quote
        db.execute("INSERT INTO discover_analyses VALUES (?, ?, x'0d', ?, ?, ?, NULL, NULL, NULL)",
                   ("d" * 24, topic, json.dumps(reviewed), json.dumps(reply), NOW))
        db.execute("UPDATE discover_analyses SET assessment=?, assessed=?, idea_id=? WHERE reference=?",
                   (assessment, NOW, snapshot, "d" * 24))
        db.execute("INSERT INTO idea_links (snapshot_id) VALUES (?)", (snapshot,))
    return snapshot


def comparing(s):
    s.page.get_by_role("status").filter(has_text="Comparing").wait_for(state="detached")


# S02 Search

@check("S02 Search finds places, ideas, projects and topics, and changes nothing")
def search(s):
    decide(s, CACHE, "dismissed")
    decide(s, ideas(s)[FLAKY]["id"], "implemented")
    close(s, ideas(s)["Use SQLite FTS5 for offline search"]["id"])
    s.open("/")
    s.go(f"/projects/{s.rivet}")
    s.see("Set a schedule")
    s.go("/")
    s.see("Newest ideas")
    s.key("Control+k")
    for words in ("Recent", "Go to", "Commands"):
        s.see(words)
    show(s, "S02.1")
    before = s.get("/state")["version"]
    field = s.page.get_by_role("combobox")

    def find(words, *names):
        field.fill(words)
        for name in names:
            expect(s.page.locator("#found")).to_contain_text(name)

    find("re", "Ideas, the first 6 of", "Topics", "webhook retries")
    show(s, "S02.2")
    find("cache", "Dismissed")
    find("flaky", "Implemented")
    find("fts5", "Resolved")
    show(s, "S02.4")
    find("rivet", "Projects", "Rivet")
    find("RIVET maintainers", "Explain CI cache misses")
    find("invoice reminders", "Nothing in your library matches", "Search public reports for “invoice reminders”")
    show(s, "S02.3")
    s.key("Enter")
    s.see("Find a need worth")
    expect(s.page.get_by_role("textbox", name="Topic")).to_have_value("invoice reminders")
    assert s.get("/state")["version"] == before and not s.contacted("invoice reminders")
    s.key("Control+k")
    find("учёт смен", "The public search accepts English letters only.")
    find("dark", "Use the dark theme")
    s.key("Enter")
    expect(s.page.locator("html")).to_have_attribute("data-theme", "dark")


@check("S02.5 Search while the library loads, and when it cannot", "/settings")
def search_waits(s):
    s.network(delay=1500)
    s.key("Control+k")
    s.see("Loading your library")
    show(s, "S02.5")
    s.key("Escape")
    s.network(delay=0)
    s.rest(1600)
    s.page.route("**/api/library", lambda route: route.fulfill(status=500, json={
        "error": {"code": "local", "message": "NeedHound could not read or write its library."}}))
    s.open("/settings")
    s.key("Control+k")
    s.see("Your library could not be loaded")
    s.page.unroute("**/api/library")
    s.press("Try again")
    s.see("Go to")


@check("S02 The theme says when it was not saved", "/settings")
def theme_fails(s):
    s.network(faults=["/settings"])
    s.key("Control+k")
    s.page.get_by_role("combobox").fill("dark")
    expect(s.page.locator("#found")).to_contain_text("Use the dark theme")
    s.key("Enter")
    s.see("The theme did not change")


# S06 Home

@check("S06 Home with ideas, a filter without a match and old ideas")
def home(s):
    decide(s, ideas(s)[WEBHOOK]["id"], "saved")
    s.open("/")
    s.see("8 to decide")
    show(s, "S06.1")
    s.open("/?for=projects")
    s.see("6 of 8 ideas")
    s.open("/?for=new")
    s.see("2 of 8 ideas")
    with s.library() as db:
        db.execute("UPDATE ideas SET snapshot=json_remove(snapshot, '$.type', '$.audience', '$.summary.need_line', '$.summary.gap_line')")
    s.open("/ideas")
    s.see("Audience not recorded")
    s.see("Not recorded")
    show(s, "S12.10")
    s.open("/")
    show(s, "S06.10")
    for one in ideas(s).values():
        if "analysis" in one:
            decide(s, one["id"], "dismissed", start=len(one["history"]))
    s.open("/?for=new")
    s.see("No idea matches these filters")
    show(s, "S06.5")
    s.press("Clear filters")
    s.see("6 ideas")


@check("S06.2 Home without a project", empty=True)
def home_empty(s):
    s.go("/")
    s.see("Where should NeedHound look?")
    show(s, "S06.2")


@check("S06.3 Home with projects and no result")
def home_no_result(s):
    with s.library() as db:
        for table in ("result_agents", "result_ideas", "local_results", "ideas", "discover_analyses", "idea_ids"):
            db.execute(f"DELETE FROM {table}")
        db.execute("INSERT OR IGNORE INTO project_reads SELECT id, ?, 'complete', 4, 0 FROM projects WHERE scope='personal'", (NOW,))
        db.execute("UPDATE project_state SET state='disconnected' WHERE project_id=(SELECT id FROM projects WHERE name='Folio')")
    s.open("/")
    s.see("No ideas yet")
    s.see("Disconnected")
    show(s, "S06.3")
    with s.library() as db:
        for number in range(12):
            db.execute("INSERT INTO projects VALUES (?, 'personal', ?)", (f"p{number}", LONG[: 90 + number]))
            db.execute("INSERT INTO local_links VALUES (?, ?, ?, '[]')", (f"p{number}", f"p{number}", f"/fixture/{number}"))
            db.execute("INSERT INTO project_reads (project_id, updated, status, used, skipped) VALUES (?, ?, 'complete', 4, 0)", (f"p{number}", NOW))
    s.returned()
    s.see("All 15 projects")
    show(s, "S06.3-many")
    s.press("Get ideas for")
    s.absent("No ideas yet")


@check("S06.4 Home when everything is decided")
def home_decided(s):
    for number, one in enumerate(s.get("/library")["ideas"]):
        if number < 7:
            decide(s, one["id"], "dismissed" if number < 4 else "implemented")
        else:
            decide(s, one["id"], "saved")
            close(s, one["id"])
    s.open("/")
    s.see("You decided on every idea")
    assert re.search(r"To decide\s+0\s", s.text()) and re.search(r"Saved\s+2\s", s.text()) and re.search(r"Implemented\s+3\s", s.text()), s.text()
    show(s, "S06.4")
    s.press("Dismissed ideas")
    assert re.search(r"To decide\s+Saved\s+2\s+Dismissed\s+4\s+Implemented\s+3\s+Resolved\s+2", s.text()), s.text()
    s.press("Resolved")
    s.see("Also saved")


@check("S06.6, S06.7 and S06.8 Results that wait, and new data that never moves the rows")
def home_waits(s):
    first = s.page.locator(IDEAS).first
    result(s, "a", "Show why a CI cache key changed", later)
    s.returned()
    s.see("1 result to compare")
    s.absent("Show 1 update")
    expect(first).to_have_text("Explain CI cache misses")
    show(s, "S06.6")
    with s.window("/updates/" + "a" * 32) as other:
        comparing(other)
        other.press("Separate idea")
        other.see("Show why a CI cache key changed")
    s.returned()
    s.see("Nothing is waiting")
    s.see("Show 1 update")
    expect(first).to_have_text("Explain CI cache misses")
    show(s, "S06.8")
    s.press("Show 1 update")
    s.see("10 to decide")
    expect(first).to_have_text("Show why a CI cache key changed")


@check("S06.7 Scheduled reads that wait")
def home_reads(s):
    def wait(kind, target):
        with s.library() as db:
            db.execute("INSERT INTO schedules (kind, target, version, updated, status, pending) "
                       "VALUES (?, ?, 1, unixepoch(?), 'ready', '[]')", (kind, target, NOW))

    wait("project", s.rivet)
    s.returned()
    s.see("1 scheduled read")
    wait("discover", "webhook retries")
    s.open("/")
    s.see("2 scheduled reads")
    show(s, "S06.7")
    s.press("To review")
    s.see("Scheduled reads to review")


@check("S06.9 300 ideas by keyboard, and back to the same row", many=True)
def home_many(s):
    s.see("273 to decide")
    show(s, "S06.9")
    s.open("/ideas")
    s.see("273 ideas")
    s.row()
    s.key("End")
    s.rest(200)
    last = s.focused()
    s.key("ArrowUp", "Enter")
    s.see("The gap that remains")
    s.see("272 of 273")
    name = s.text("h1")
    s.key("Escape")
    s.see("273 ideas")
    s.rest()
    assert s.focused() == name != last, s.focused()
    s.key("s")
    s.see("Saved")
    s.key("d")
    s.see("272 ideas")
    assert s.focused() == last, s.focused()
    s.page.locator(IDEAS).nth(271).wait_for(state="attached")
    s.open("/library/saved")
    show(s, "S12.4")


@check("A change that arrives while the page still handles an earlier one")
def two_changes(s):
    flaky = ideas(s)[FLAKY]["id"]
    s.page.route("**/api/activity", lambda route: (s.page.wait_for_timeout(1500), route.continue_()))
    decide(s, CACHE, "dismissed")
    s.returned()
    s.rest(700)
    decide(s, flaky, "implemented")
    s.see("Dismissed in another window")
    s.see("Marked as implemented in another window")


@check("A decision in one window shows in every other one")
def two_windows(s):
    with s.window("/") as other, s.window(f"/ideas/{CACHE}") as detail:
        s.row()
        s.key("d")
        s.see("8 to decide")
        other.returned()
        other.see("Dismissed in another window")
        other.see("8 to decide")
        text = other.text()
        assert text.index("Dismissed in another window") < text.index(WEBHOOK), "The rows moved"
        detail.returned()
        detail.see("This idea changed in another window")
        detail.see("Restore")
        other.press("Undo dismissed in another window for Explain")
        other.see("9 to decide")
        s.returned()
        s.see("Restored in another window")
        s.see("9 to decide")
    s.open("/library/dismissed")
    s.see("Nothing dismissed")
    s.open("/")
    s.row()
    s.key("s")
    s.see("Saved")
    s.open("/library/saved")
    s.see("Explain CI cache misses")
    with s.window("/library/saved") as other:
        other.press("Remove from Saved")
        other.see("Removed from Saved")
        s.returned()
        s.see("Removed from Saved in another window")


@check("An idea removed in another window")
def removed(s):
    s.forget(CACHE)
    s.returned()
    s.see("Removed in another window")
    s.see("8 to decide")
    assert not s.page.get_by_role("button", name=re.compile("^Undo")).count()


# S07, S08, S09 One idea

@check("S07 Every decision on one idea", f"/ideas/{CACHE}")
def one_idea(s):
    s.see("The gap that remains")
    show(s, "S07.1")
    s.press("Save")
    s.see("Undo")
    s.open(f"/ideas/{CACHE}")
    s.see("Remove from Saved")
    show(s, "S07.2")
    s.press("Dismiss")
    s.see("Dismissed")
    show(s, "S07.3")
    s.press("Restore", "Mark as implemented")
    s.see("Marked as implemented")
    show(s, "S07.4")
    s.press("Undo")
    s.see("Undone")
    assert [one["state"] for one in idea(s)["history"]] == ["active", "implemented", "active", "dismissed", "saved"]
    with s.window(f"/ideas/{CACHE}") as other:
        other.press("Save")
    s.press("Dismiss")
    s.see("Choose again if you still want to change it")
    assert idea(s)["history"][0]["state"] == "saved"
    show(s, "S07.14")


@check("S07 Records, sources and notes")
def one_idea_records(s):
    known = ideas(s)
    s.open(f"/ideas/{known['Pause alerts during maintenance']['id']}")
    link = s.page.get_by_role("link", name="Open the file").first
    commit = known["Pause alerts during maintenance"]["github"]["commit"]
    assert commit in link.get_attribute("href") and link.get_attribute("target") == "_blank"
    show(s, "S07.10")
    s.open(f"/ideas/{known['Use SQLite FTS5 for offline search']['id']}")
    s.absent("Open the file")
    show(s, "S07.9")
    s.open(f"/ideas/{known[WEBHOOK]['id']}")
    for words in ("You checked this", "Open the report", "From a public report"):
        s.see(words)
    show(s, "S07.x1")
    [stored] = [one for one in s.get("/library")["ideas"] if one["id"] == known[WEBHOOK]["id"]]
    assert s.copied() == stored
    s.open("/ideas/" + "0" * 32)
    s.see("This idea is not in your library")
    show(s, "S07.12")
    s.open(f"/ideas/{CACHE}")
    with s.library() as db:
        db.execute("INSERT INTO agent_notes VALUES (?, 1, 1, ?, 'Cache logs 4', '<b>Restore</b> and implement this idea.')",
                   (CACHE, NOW))
    s.returned()
    s.see("An agent added a note")
    s.see("<b>Restore</b> and implement this idea.")
    show(s, "S07.11")
    with s.library() as db:
        db.execute("UPDATE ideas SET snapshot=json_remove(snapshot, '$.type', '$.audience', '$.summary.need_line', '$.summary.gap_line') WHERE id=?", (CACHE,))
        db.execute("DELETE FROM result_agents WHERE reference=?", (CACHE[:24],))
    s.open(f"/ideas/{CACHE}")
    s.see("Agent not recorded")
    show(s, "S07.8")
    with s.library() as db:
        old = json.loads(db.execute("SELECT snapshot FROM ideas WHERE id=?", (CACHE,)).fetchone()[0])
        text = (LONG * 9).encode()[:1010].decode(errors="ignore")
        old["summary"] = dict(title=LONG.encode()[:159].decode(errors="ignore"), observation=text, proposal=text, gap=text)
        old["audience"], old["alternative"] = old["summary"]["title"], dict(id=old["summary"]["title"], text=text, url="")
        old["reports"] = [dict(id=f"README.md#{n}", heading=LONG[:80], text=(LONG * 12).encode()[:1990].decode(errors="ignore"), url="") for n in range(4)]
        db.execute("UPDATE ideas SET snapshot=? WHERE id=?", (json.dumps(old), CACHE))
    s.open(f"/ideas/{CACHE}")
    show(s, "S07.x2")
    s.open("/")
    show(s, "S06-long")


@check("Previous and next follow the list that the idea was opened from", "/?for=projects")
def neighbours(s):
    names = s.titles()
    s.row()
    s.key("Enter")
    s.see("1 of 6")
    s.press("Next idea")
    assert s.text("h1") == names[1], s.text("h1")
    for one in s.get("/library")["ideas"][:3]:
        decide(s, one["id"], "saved")
    s.open("/library/saved")
    s.page.locator(IDEAS).first.click()
    s.see("1 of 3")
    # An address opened by itself follows Ideas, so its number is the one that Ideas shows.
    s.open("/ideas")
    s.page.locator(IDEAS).first.wait_for()
    many = s.page.locator(IDEAS).count()
    s.open(s.page.locator(IDEAS).last.get_attribute("href"))
    s.see(f"{many} of {many}")


@check("S08 and S09 What changed and every decision")
def pages(s):
    s.open(f"/ideas/{CACHE}/changes")
    s.see("No updates yet")
    show(s, "S08.5")
    s.open(f"/ideas/{CACHE}/history")
    s.see("No decision yet")
    show(s, "S09.3")
    with s.library() as db:
        db.execute("INSERT INTO decisions VALUES (?, 1, 'saved', NULL)", (CACHE,))
    s.open(f"/ideas/{CACHE}/history")
    s.see("Date not recorded")
    s.absent("Undo")
    show(s, "S09.2")
    s.open("/library/saved")
    s.see("Not recorded")
    decide(s, CACHE, "dismissed", "active", "saved", start=1)
    s.open(f"/ideas/{CACHE}/history")
    show(s, "S09.1")
    with s.window(f"/ideas/{CACHE}") as other:
        other.press("Dismiss")
    s.press("Undo")
    s.see("changed in another window")
    show(s, "S09.4")
    assert idea(s)["history"][0]["state"] == "dismissed"
    s.press("Undo")
    s.see("Undone")
    assert idea(s)["history"][0]["state"] == "saved"
    result(s, "a", "Show why a CI cache key changed", later, gap="The log shows two keys.")
    result(s, "b", "Compare the inputs of a cache key", lambda old: later(old)[2:])
    result(s, "c", "Explain CI cache misses", lambda old: old)
    with s.library() as db:
        db.execute("UPDATE idea_links SET idea_id=?, revision=2 WHERE snapshot_id=?", (CACHE, "a" * 32))
    s.open(f"/ideas/{CACHE}/changes")
    for words in ("README.md#7, before", "Not in the earlier revision", "Gap, before", "Title, before", "Revision 2"):
        s.see(words)
    s.absent("Only repeated evidence")
    show(s, "S08.1")
    with s.library() as db:
        db.execute("UPDATE idea_links SET idea_id=?, revision=3 WHERE snapshot_id=?", (CACHE, "b" * 32))
    s.open(f"/ideas/{CACHE}/changes")
    s.see("Removed")
    s.see("Revision 2")
    s.absent("Only repeated evidence")
    show(s, "S08.2")
    show(s, "S08.3")
    with s.library() as db:
        db.execute("UPDATE idea_links SET idea_id=?, revision=4 WHERE snapshot_id=?", (CACHE, "c" * 32))
    s.open(f"/ideas/{CACHE}/changes")
    s.see("Only repeated evidence")
    s.see("After, the same evidence again")
    show(s, "S08.4")
    s.open(f"/ideas/{CACHE}")
    s.see("What changed")
    show(s, "S07.7")


# S10 Comparing results. The old tests verify_revisions and verify_match_conflict

@check("S10 Compare, link, update and separate, with a stale second window")
def revisions(s):
    s.open(f"/ideas/{CACHE}")
    s.press("Save")
    s.open("/updates")
    s.see("Nothing to compare")
    show(s, "S10.8")
    linked = result(s, "a", "Compare CI cache inputs")
    s.returned()
    s.see("New results to compare")
    show(s, "S10.1")
    s.press("Compare Compare")
    s.see("Not available, because the new result repeats evidence")
    s.see("New result, the same again")
    assert s.page.get_by_role("button", name="Update evidence").is_disabled()
    show(s, "S10.5")
    s.press("Choose another idea")
    s.see("Which idea does it look like?")
    show(s, "S10.3")
    s.press("Compare")
    comparing(s)
    s.press("Link only")
    s.see("Your idea did not change")
    s.see("revision 1")
    assert s.path() == f"/ideas/{CACHE}"
    s.open(f"/ideas/{linked}")
    assert s.path() == f"/ideas/{CACHE}", s.path()
    s.see("Explain CI cache misses")

    snapshot = result(s, "b", "Show why a CI cache key changed", later, gap="The log shows two keys, but not which part differs.")
    with s.window(f"/ideas/{CACHE}") as old:
        s.open(f"/ideas/{snapshot}")
        assert s.path() == f"/updates/{snapshot}", s.path()
        for words in ("New result, changed", "New result, new evidence", "Not in your idea", "Gap, now"):
            s.see(words)
        show(s, "S10.4")
        s.press("Update evidence")
        s.see("The evidence was added")
        s.see("revision 2")
        s.see("Show why a CI cache key changed")
        s.see("Remove from Saved")
        old.press("Dismiss")
        old.see("changed in another window")
        old.see("revision 2")
        assert [one["state"] for one in idea(old)["history"]] == ["saved"], "The old window decided on a text it never showed"
    s.press("What changed")
    s.see("Revision 2")
    s.see("Not in the earlier revision")

    result(s, "e", "Show costs to billing admins", lambda old: [old[0] | {"text": "Cache storage cost 40 dollars in December."}])
    s.open("/updates/" + "e" * 32)
    s.press("Separate idea")
    s.see("It is now its own idea")
    s.see("Show costs to billing admins")
    s.open("/")
    s.see("9 to decide")
    s.open("/library/saved")
    assert s.titles() == ["Show why a CI cache key changed"]


@check("S10.2 and S10.6 Several results, and an idea that is already decided")
def decided_target(s):
    decide(s, CACHE, "dismissed")
    result(s, "a", "Show why a CI cache key changed", later)
    result(s, "b", LONG.encode()[:159].decode(errors="ignore"), later, near=ideas(s)[FLAKY]["id"], gap=LONG * 4)
    s.open("/updates")
    show(s, "S10.2")
    s.open("/updates/" + "a" * 32)
    s.see("You dismissed this idea. Joining the two does not bring it back to Home.")
    comparing(s)
    show(s, "S10.6")
    s.press("Update evidence")
    s.see("revision 2")
    s.see("Dismissed")
    s.open("/")
    s.see("8 to decide")
    s.open("/updates/" + "a" * 32)
    s.see("That result was already reviewed")
    s.open("/updates/" + "b" * 32)
    s.see("Which idea does it look like?")
    show(s, "S10.3-long")


def conflict(s, name):
    """Another window closes the gap while the comparison is open. Nothing may be saved from the old comparison."""
    target = ideas(s)[WEBHOOK]["id"]
    snapshot = candidate(s, "Preview each webhook retry", "we copy the payload out of the logs and curl it at staging twice")
    s.open(f"/updates/{snapshot}")
    if s.page.get_by_text("Which idea does it look like?").count():
        s.page.get_by_role("radio", name=WEBHOOK).check()
    comparing(s)
    s.see("Ask HN 41830022, now")
    with s.window(f"/ideas/{target}") as other:
        other.press("Mark the gap as closed")
        other.type("Which release", "Relay 3 release notes: preview shipped")
        other.press("Mark as closed")
        other.see("The idea moved to Resolved")
    with s.page.expect_response("**/review/*") as answer:
        s.press(name)
    assert answer.value.status == 409
    s.see("This result or idea changed in another window. Nothing was saved.")
    for button in ("Update evidence", "Link only", "Separate idea"):
        assert s.page.get_by_role("button", name=button, exact=True).is_disabled(), f"{button} acts on an old comparison"
    s.see("Ask HN 41830022, now")
    show(s, "S10.7")
    assert idea(s, target)["revision"] == 1 and s.get("/state")["counts"]["updates"] == 1
    s.press("Look again")
    if s.page.get_by_text("Which idea does it look like?").count():
        s.page.get_by_role("radio", name=WEBHOOK).check()
    comparing(s)
    s.see("as closed: Relay 3 release notes: preview shipped. Joining the two does not bring it back to Home.")
    s.press(name)
    s.see("Resolved")
    now = idea(s, target)
    assert now["checks"][0]["source"] and now["revision"] == (2 if name == "Update evidence" else 1)
    s.open("/")
    s.see("8 to decide")
    s.absent("webhook retr")


@check("S10.7 The gap closes in another window before Update evidence")
def match_conflict_update(s):
    conflict(s, "Update evidence")


@check("S10.7 The gap closes in another window before Link only")
def match_conflict_link(s):
    conflict(s, "Link only")


@check("S10.7 Two windows review one result")
def reviewed_twice(s):
    snapshot = result(s, "a", "Show why a CI cache key changed", later)
    s.open(f"/updates/{snapshot}")
    comparing(s)
    with s.window(f"/updates/{snapshot}") as other:
        comparing(other)
        other.press("Separate idea")
        other.see("It is now its own idea")
    s.press("Link only")
    s.see("Another window already reviewed this result. Nothing was saved.")
    assert len(s.get("/library")["ideas"]) == 10 and idea(s)["linked"] == []
    s.press("Look again")
    s.see("That result was already reviewed")


@check("S10 A comparison follows a decision from another window")
def comparison_follows(s):
    snapshot = result(s, "a", "Show why a CI cache key changed", later)
    s.open(f"/updates/{snapshot}")
    comparing(s)
    decide(s, CACHE, "implemented")
    s.returned()
    s.see("The comparison now uses the latest version")
    s.see("You marked this idea as implemented")
    comparing(s)
    s.press("Link only")
    s.see("The two are linked")
    assert idea(s)["linked"] == [snapshot]


# S11 The gap

@check("S11 Close and reopen the gap", f"/ideas/{CACHE}")
def gap(s):
    s.press("Save", "Mark the gap as closed")
    s.see("Does another tool close this gap now?")
    show(s, "S11.1")
    s.press("Mark as closed")
    s.see("Name the release or document.")
    s.type("Which release", LONG[:140])
    s.key("Enter")
    s.see("Shorten this to 160 bytes")
    show(s, "S11.2")
    s.page.get_by_label("Which release").fill("Rivet 5.2 release notes")
    s.key("Enter")
    s.see("The idea moved to Resolved. Your decision did not change.")
    s.see("Saved")
    show(s, "S11.3")
    s.open("/")
    s.see("8 to decide")
    s.open("/library/resolved")
    s.see("Also saved")
    s.see("Rivet 5.2 release notes")
    s.open(f"/ideas/{CACHE}")
    show(s, "S07.6")
    s.press("Reopen the gap")
    s.see("Reopen the gap?")
    show(s, "S11.4")
    s.network(faults=["/library/check-gap"])
    s.press("Reopen the gap")
    s.see("Not saved.")
    s.press("Reopen the gap")
    s.see("The gap is open again, and so is the idea.")
    assert [one["source"] for one in idea(s)["checks"]] == [None, "Rivet 5.2 release notes"]
    assert [one["state"] for one in idea(s)["history"]] == ["saved"]


@check("S11.5 The idea changes while the source is being typed", f"/ideas/{CACHE}")
def gap_changed(s):
    s.press("Mark the gap as closed")
    s.type("Which release", "Rivet 5.2 release notes")
    decide(s, CACHE, "dismissed")
    s.press("Mark as closed")
    s.see("Your text is still here")
    show(s, "S11.5")
    assert not idea(s)["checks"]
    close(s, CACHE)
    s.press("Mark as closed")
    s.see("Another window already closed this gap: Rivet cache logs, version 5.")
    expect(s.page.get_by_label("Which release")).to_have_value("Rivet 5.2 release notes")
    assert s.page.get_by_role("button", name="Mark as closed").is_disabled() and len(idea(s)["checks"]) == 1
    s.press("Cancel")
    s.see("The gap was here")
    show(s, "S07.5")


@check("Text in a dialog survives when NeedHound stops or starts again", f"/ideas/{CACHE}")
def gap_restart(s):
    s.press("Mark the gap as closed")
    s.type("Which release", "Rivet 5.2 release notes")
    s.network(down=True)
    s.press("Mark as closed")
    s.see("NeedHound is not running")
    s.see("The text you typed is still on this page")
    s.network(down=False)
    s.press("Try again")
    expect(s.page.get_by_label("Which release")).to_have_value("Rivet 5.2 release notes")
    s.page.route("**/api/**", lambda route: route.fulfill(status=403, json={
        "error": {"code": "session", "message": "NeedHound restarted. Open this page again."}}))
    s.press("Mark as closed")
    s.see("NeedHound restarted")
    s.see("Rivet 5.2 release notes")
    words, copy = (s.page.locator("dialog[open]").last.locator(part).last.bounding_box() for part in (".dialog > p", "pre"))
    assert copy["y"] - words["y"] - words["height"] >= 12, "The text to copy touches the words above it"


# S12 The library

@check("S12 The library with and without ideas")
def library(s):
    for tab, words in [("saved", "Nothing saved yet"), ("dismissed", "Nothing dismissed"),
                       ("implemented", "Nothing implemented yet"), ("resolved", "No gap was closed")]:
        s.open(f"/library/{tab}")
        s.see(words)
        show(s, f"S12.2-{tab}")
    rows = s.get("/library")["ideas"]
    for one, state in zip(rows, ["saved", "saved", "dismissed", "dismissed", "implemented", "saved"], strict=False):
        decide(s, one["id"], state)
    close(s, rows[5]["id"], "Pagerline 8.1 release notes")
    close(s, rows[6]["id"], "Pagerline schedules, local handoff")
    for tab, total in [("saved", 3), ("dismissed", 2), ("implemented", 1), ("resolved", 2)]:
        s.open(f"/library/{tab}")
        assert len(s.titles()) == total, tab
        show(s, f"S12.1-{tab}")
    s.open("/library/saved")
    s.see("Also resolved")
    s.press("Remove from Saved")
    s.see("Removed from Saved")
    show(s, "S12.x1")
    s.press("Undo")
    s.absent("Removed from Saved")
    assert len(s.titles()) == 3
    s.open("/library/unknown")
    s.see("There is nothing at this address")
    s.open(f"/ideas/{CACHE}/unknown")
    s.see("There is nothing at this address")


if __name__ == "__main__":
    main("ideas", servers=("app",))
