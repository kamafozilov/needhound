"""First run, the example and Settings in the real app: python3 tests/settings.py [firefox webkit]

The states S04, S05, S60, S61 and S62, the way a person reaches them, with a restart in the middle.
"""

import json
import re
import sqlite3
import subprocess
import sys
import time
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import expect, sync_playwright

import home_records
from agent import App, Agent
from audit import audit
from fixture import BINARY, app, chromium, tab

LONG = ["Отчёт о повторных запусках сборки для всех команд склада и доставки 2026",
        "Oʻzbekiston boʻylab yetkazib berish jadvalini tekshirish uchun yordamchi dastur",
        "a-very-long-folder-name-without-any-space-that-has-to-break-somewhere-in-the-row-0123456789"]


def library(home):
    return closing(sqlite3.connect(home / ".needhound/needhound.sqlite3"))


def heading(page, name):
    expect(page.get_by_role("heading", level=1, name=name)).to_be_visible()


def fail_once(page, method, path):
    """The next request of this kind fails, as it does when the library cannot be written."""
    def answer(route):
        if route.request.method != method:
            return route.fallback()
        page.unroute(f"**/api{path}", answer)
        route.fulfill(status=500, content_type="application/json", body=json.dumps(
            {"error": {"code": "local", "message": "NeedHound could not read or write its library. Nothing was saved."}}))

    page.route(f"**/api{path}", answer)


def first_run(page, url, home):
    page.goto(url)
    heading(page, "What is worth building next?")
    expect(page.locator("main")).to_contain_text("Nothing has been read or sent")
    audit(page)  # S04.1
    # Home does not send the person back to the first page, also when NeedHound could not save that they left it.
    fail_once(page, "PUT", "/settings")
    page.get_by_role("link", name="See an example").click()
    heading(page, "Explain build cache misses between CI runs")
    page.get_by_role("link", name="Home", exact=True).last.click()
    expect(page.get_by_role("heading", name="Where should NeedHound look?")).to_be_visible()
    page.goto(url)
    page.get_by_role("link", name="See an example").click()
    heading(page, "Explain build cache misses between CI runs")
    main = page.locator("main")
    expect(main).to_contain_text("All names, reports and links are fictional.")
    for words in ("Full rebuild after a README edit", "Two teams compared cache runs by hand", "CI maintainers",
                  "cannot compare the inputs", "KeyWatch inspect", "From a public report"):
        expect(main).to_contain_text(words)
    assert not page.get_by_role("button", name=re.compile("Save|Dismiss|Implemented|Ask")).count()
    audit(page)  # S05.1
    fail_once(page, "GET", "/example")
    page.goto(url + "/example")
    heading(page, "This screen could not open")
    audit(page)  # S05.2
    page.wait_for_timeout(520)
    page.get_by_role("button", name="Try again").click()
    heading(page, "Explain build cache misses between CI runs")
    page.get_by_role("link", name="Home", exact=True).last.click()
    expect(page.get_by_role("heading", name="Where should NeedHound look?")).to_be_visible()
    page.reload()
    expect(page.get_by_role("heading", name="Where should NeedHound look?")).to_be_visible()
    audit(page)  # S04.3
    page.keyboard.press("Control+k")
    page.keyboard.type("cache misses")
    expect(page.get_by_role("dialog")).to_contain_text("Nothing")
    page.keyboard.press("Escape")
    with library(home) as db:
        assert db.execute("SELECT (SELECT count(*) FROM projects), (SELECT count(*) FROM ideas)").fetchone() == (0, 0)
    page.goto(url + "/settings/data")
    expect(page.get_by_text("There is nothing to delete yet.")).to_be_visible()
    expect(page.get_by_role("button", name="Delete all data")).to_be_disabled()
    audit(page)  # S62.2


def general(browser, page, url):
    page.goto(url + "/settings")
    heading(page, "General")
    theme = lambda one: one.evaluate("document.documentElement.dataset.theme")
    fail_once(page, "PUT", "/settings")
    page.get_by_role("radio", name="Dark").click()
    expect(page.locator("main")).to_contain_text("Your choice was not saved.")
    expect(page.get_by_role("radio", name="System")).to_be_checked()
    audit(page)  # S60.2
    page.wait_for_timeout(520)
    page.get_by_role("radio", name="System").press("ArrowRight")
    expect(page.get_by_role("radio", name="Light")).to_be_checked()
    page.get_by_role("radio", name="Light").press("ArrowRight")
    expect(page.locator("html[data-theme=dark]")).to_have_count(1)
    expect(page.get_by_role("radio", name="Dark")).to_be_focused()
    expect(page.locator("main")).not_to_contain_text("Your choice was not saved.")
    with tab(browser, url) as other:
        other.goto(url + "/settings")
        assert re.search('data-theme="dark"', other.request.get(url).text()), "The first paint has another theme"
        other.get_by_role("radio", name="System").click()
        expect(other.locator("html[data-theme=system]")).to_have_count(1)
    page.evaluate("dispatchEvent(new Event('focus'))")
    expect(page.locator("html[data-theme=system]")).to_have_count(1)
    audit(page)  # S60.1
    page.goto(url + "/settings/about")
    expect(page.locator("main")).to_contain_text(url.removeprefix("http://"))
    expect(page.locator("main")).to_contain_text(subprocess.check_output([BINARY, "--version"], text=True).split()[1])
    audit(page)  # S60-about
    licences = page.locator("main a[target=_blank]")
    texts = [page.request.get(url + licence.get_attribute("href")).text() for licence in licences.all()]
    assert len(texts) == 2 and "SIL OPEN FONT LICENSE" in texts[0] and "ISC License" in texts[1]


def fill(home):
    """Forty projects and topics with long names in three alphabets."""
    with library(home) as db, db:
        home_records.short(db)
        for index in range(35):
            name = f"{LONG[index % 3]} {index}"
            db.execute("INSERT INTO projects VALUES (?, 'personal', ?)", (f"long{index}", name))
            db.execute("INSERT INTO local_links VALUES (?, ?, ?, '[\"README.md\"]')", (f"long{index}", f"long{index}", f"/fixture/{name}"))
        page = json.dumps({"checked": "2026-12-20T09:00:00Z", "error": None, "reports": []})
        for topic in ("webhook retries " * 4, "x" * 64):
            db.execute("INSERT INTO discover VALUES (?, 1, NULL, ?, 0)", (topic.strip(), f'{{"ask":{page},"github":{page}}}'))


def data(page, url, home):
    page.goto(url + "/settings/data")
    with library(home) as db:
        expected = db.execute("""SELECT (SELECT count(*) FROM projects), (SELECT count(*) FROM discover),
            (SELECT count(*) FROM idea_versions WHERE is_current), 0""").fetchone()
    expect(page.locator("main").get_by_role("definition")).to_have_count(4)
    shown = page.locator("main").get_by_role("definition").all_inner_texts()
    assert tuple(map(int, shown)) == expected, (shown, expected)
    expect(page.locator("main")).to_contain_text(re.compile(r"~/\.needhound, \d+(\.\d)? [KM]B"))
    page.evaluate("""Object.defineProperty(navigator, 'clipboard',
        { configurable: true, value: { writeText: async text => { globalThis.copied = text } } })""")
    page.get_by_role("button", name="Copy the path").click()
    expect(page.get_by_text("Copied", exact=True).first).to_be_visible()
    assert page.evaluate("copied") == "~/.needhound"
    expect(page.get_by_role("button", name="Remove project")).to_have_count(expected[0])
    expect(page.get_by_role("button", name="Remove topic")).to_have_count(expected[1])
    audit(page)  # S62.1


def open_run(home, question):
    """Share a folder with a long name with Claude Code, as the page does. Answers the run and its size."""
    folder = home / "code" / LONG[0]
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "README.md").write_text("Releases wait for one person.")
    app = App(home)
    app.start()
    offer = app.prepare(app.read(folder), question)
    return app.share(offer), offer["bytes"]


def sharing(page, url, home, agent):
    page.goto(url + "/settings/sharing")
    switch = page.get_by_role("switch", name="Block all sharing")
    expect(page.get_by_text("No agent can read anything now.")).to_be_visible()
    audit(page)  # S61.1
    fail_once(page, "PUT", "/settings")
    switch.click()
    expect(page.locator("main")).to_contain_text("Not saved.")
    expect(switch).not_to_be_checked()
    _, size = open_run(home, "What holds releases back?")
    page.goto(url + "/settings/sharing")
    expect(page.get_by_text("Claude Code may read this text")).to_be_visible()
    agent.read()
    page.evaluate("dispatchEvent(new Event('focus'))")
    expect(page.get_by_text("Claude Code read this text")).to_be_visible()
    expect(page.locator("main")).to_contain_text(f"{size:,} bytes")
    page.get_by_text("Show the exact text").click()
    expect(page.get_by_text("Releases wait for one person.")).to_be_visible()
    audit(page)  # S61.2
    switch.click()
    expect(page.locator("main")).to_contain_text("A run is open, so sharing is not blocked yet.")
    expect(switch).not_to_be_checked()
    expect(page.get_by_role("button", name="Stop the run and block sharing")).to_be_visible()
    audit(page)  # S61.4
    page.goto(url + "/settings")
    page.get_by_role("button", name="Quit", exact=True).click()
    quit = page.get_by_role("dialog", name="Quit NeedHound?")
    expect(quit).to_contain_text(f"A run is open. Claude Code has read the text for {LONG[0]}.")
    audit(page)  # S60.3
    page.wait_for_timeout(520)
    fail_once(page, "POST", "/quit")
    quit.get_by_role("button", name="Quit").click()
    expect(page.get_by_role("region", name="Messages")).to_contain_text("NeedHound did not stop.")
    page.wait_for_timeout(520)
    quit.get_by_role("button", name="Quit").click()
    heading(page, "NeedHound has stopped")
    audit(page)  # S60.4


def stopped(home):
    """Quit answers the page first and stops a moment later."""
    end = time.monotonic() + 4
    while (said := subprocess.check_output([BINARY, "status"], env={"HOME": home, "PATH": home}, text=True)) != "NeedHound is not running.\n":
        assert time.monotonic() < end, said
        time.sleep(0.1)


def restarted(browser, page, url, home):
    """The address, the tabs that were open and every choice survive. The open run does not."""
    page.goto(url + "/settings/sharing")
    expect(page.get_by_text("No agent can read anything now.")).to_be_visible()
    with library(home) as db:
        assert db.execute("SELECT state FROM agent_runs").fetchall() == [("interrupted",)]
    switch = page.get_by_role("switch", name="Block all sharing")
    run, _ = open_run(home, "Who waits?")
    switch.click()
    expect(page.locator("main")).to_contain_text("A run is open, so sharing is not blocked yet.")
    page.wait_for_timeout(520)
    page.get_by_role("button", name="Stop the run and block sharing").click()
    expect(page.get_by_text("The block stays on after a restart.")).to_be_visible()
    expect(switch).to_be_checked()
    page.reload()
    for ending in ("You stopped it. Nothing was read", "NeedHound restarted after the text was read"):
        expect(page.locator("main")).to_contain_text(ending)
    with library(home) as db:
        assert db.execute("SELECT state, read_at FROM agent_runs WHERE id=?", (run["id"],)).fetchone() == ("stopped", None)
    audit(page)  # S61.3
    page.goto(url + "/settings/data")
    expect(page.locator("main").get_by_role("definition")).to_have_count(4)
    page.wait_for_load_state("networkidle")
    subprocess.check_call([BINARY, "stop"], env={"HOME": home, "PATH": home}, stdout=subprocess.DEVNULL)
    page.get_by_role("link", name="General").click()
    stopped = page.get_by_role("dialog", name="NeedHound is not running")
    expect(stopped).to_be_visible()
    page.wait_for_timeout(520)
    stopped.get_by_role("button", name="Try again").click()
    expect(stopped).to_contain_text("Still not running at this address.")


def verify(browser):
    with TemporaryDirectory() as directory:
        home = Path(directory).resolve()
        with app(home) as url:
            with tab(browser, url, reduced_motion="reduce") as page:
                first_run(page, url, home)
                general(browser, page, url)
                fill(home)
                data(page, url, home)
                with Agent(home) as agent:
                    sharing(page, url, home, agent)
                    stopped(home)
        with app(home) as second, tab(browser, second, reduced_motion="reduce") as page:
            assert second == url, "The address changed after a restart"
            restarted(browser, page, url, home)
            with app(home) as third:
                assert third == url
                page.wait_for_timeout(520)
                page.get_by_role("button", name="Try again").click()
                again = page.get_by_role("dialog", name="NeedHound restarted").get_by_role("button", name="Open again")
                expect(again).to_be_visible()
                page.wait_for_timeout(520)
                again.click()
                heading(page, "General")
                page.goto(url + "/settings/sharing")
                expect(page.get_by_role("switch", name="Block all sharing")).to_be_checked()
                audit(page)


if __name__ == "__main__":
    with sync_playwright() as playwright:
        for engine in sys.argv[1:] or ["chromium"]:
            browser = chromium(playwright) if engine == "chromium" else getattr(playwright, engine).launch()
            verify(browser)
            browser.close()
            print(f"Settings: first run, example, settings, sharing, data, quit and restart, in {engine}")
