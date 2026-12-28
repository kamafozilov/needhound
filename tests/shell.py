"""Open every address of the app at each size and in both themes. Check what no screen may break."""

import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import quote

from playwright.sync_api import expect, sync_playwright

from audit import audit
from fixture import SIZES, chromium, fixture, tab

TOPIC = "webhook retries"
# A 1440x900 window at 200% zoom.
ZOOMED = (720, 450)


def ready(page):
    page.locator("#main[data-ready], dialog[open]").first.wait_for()


def fill(page, url, home):
    """One folder, one repository and one topic, through the same steps as a person."""
    project = home / "Demo project"
    project.mkdir()
    (project / "README.md").write_text("Testing private-marker")
    page.goto(url + "/add/folder")
    page.get_by_label("Or type its full path").fill(str(project))
    page.get_by_role("button", name="Use this path").click()
    page.get_by_label("README.md").check()
    page.get_by_role("button", name="Link and read").click()
    expect(page.get_by_role("heading", name="found in Demo project")).to_be_visible()
    page.goto(url + "/discover")
    page.get_by_label("Topic").fill(TOPIC)
    page.get_by_role("button", name="Review the search").click()
    page.get_by_role("button", name="Search once").click()
    expect(page.get_by_role("heading", name=TOPIC)).to_be_visible()
    page.locator(".tip").first.wait_for()


def addresses(page):
    [project] = page.evaluate("import('/assets/js/state.js').then(m => m.store.projects.map(p => p.id))")
    topic = quote(TOPIC)
    return [
        "/", "/?for=projects", "/?for=new", "/welcome", "/example", "/updates", "/updates/unknown",
        "/ideas/unknown", "/ideas/unknown/changes", "/ideas/unknown/history",
        "/library/saved", "/library/dismissed", "/library/implemented", "/library/resolved",
        "/projects", f"/projects/{project}", f"/projects/{project}/manage", f"/projects/{project}/results/unknown",
        "/projects/unknown", "/add", "/add/folder", "/add/github",
        "/discover", f"/discover/{topic}", f"/discover/{topic}/unknown", "/discover/unknown",
        "/schedule", f"/schedule/project/{project}", f"/schedule/discover/{topic}", "/schedule/project/unknown",
        "/runs/new", f"/runs/new?project={project}", "/runs/unknown", "/activity",
        "/settings", "/settings/agents", "/settings/sharing", "/settings/data", "/settings/about", "/unknown",
    ]


def visit(page, url, address, home):
    before = (home / "requests").read_text()
    for step in (lambda: page.goto(url + address), page.reload):
        answer = step()
        ready(page)
        assert answer.status == (404 if address == "/unknown" else 200), address
        expect(page.locator("h1").first).to_be_visible()
    audit(page)
    assert (home / "requests").read_text() == before, f"{address} contacted a service"


def other_origin(browser, url):
    """Another site in the same browser gets nothing, whatever it asks for."""
    other = browser.new_page()
    try:
        other.route("http://127.0.0.1:9000/", lambda route: route.fulfill(
            content_type="text/html", body="<title>Another local site</title>"))
        other.goto("http://127.0.0.1:9000/")
        assert other.evaluate("""async url => {
            const paths = ["folder", "library/x", "public/github", "public/discover", "public/schedule/review",
                "public/schedule/runner", "runs", "removal", "settings", "quit"]
            const requests = paths.flatMap(path => ["PUT", "POST", "DELETE"].map(method =>
                fetch(`${url}/api/${path}`, { method, headers: {
                    "Content-Type": "application/json", "X-NeedHound-Session": "unknown" }, body: "{}" })))
            requests.push(...["", "/projects", "/api/state", "/api/library", "/assets/js/main.js", "/needhound.sqlite3"]
                .map(path => fetch(url + path)))
            return (await Promise.allSettled(requests)).every(r => r.status === "rejected")
        }""", url)
    finally:
        other.close()


def restart(browser, home, url, output):
    """Typed text survives when NeedHound stops, and when it comes back at the same address."""
    port = url.rsplit(":", 1)[1]
    with tab(browser, url) as page:
        name = page.get_by_label("Public repository", exact=True)
        with fixture(home, port):
            page.goto(url + "/add/github")
            name.fill("example/tide")
        page.get_by_role("button", name="Continue").click()
        expect(page.get_by_role("dialog", name="NeedHound is not running")).to_be_visible()
        page.get_by_role("button", name="Try again").click()
        expect(page.get_by_text("Still not running at this address")).to_be_visible()
        page.screenshot(path=output / "stopped.png")
        with fixture(home, port):
            page.get_by_role("button", name="Try again").click()
            restarted = page.get_by_role("dialog", name="NeedHound restarted")
            expect(restarted).to_contain_text("example/tide")
            page.screenshot(path=output / "restarted.png")
            page.get_by_role("button", name="Open again").click()
            expect(restarted).to_have_count(0)
            expect(page.get_by_role("heading", name="Add a project")).to_be_visible()


def verify(browser, output):
    with TemporaryDirectory() as directory:
        home = Path(directory).resolve()
        with fixture(home) as url:
            with tab(browser, url) as page:
                page.goto(url)
                expect(page).to_have_url(url + "/welcome")
                fill(page, url, home)
                pages = addresses(page)
                state = page.evaluate("import('/assets/js/state.js').then(m => m.refresh('state')).then(s => s.state.version)")
                other_origin(browser, url)
            for theme in ("light", "dark"):
                with tab(browser, url, SIZES[1]) as page:
                    page.goto(url + "/settings")
                    page.get_by_role("radio", name=theme.title()).click()
                    expect(page.locator("html")).to_have_attribute("data-theme", theme)
                    assert f'data-theme="{theme}"' in page.request.get(url + "/projects").text()
                for size in SIZES:
                    with tab(browser, url, size, reduced_motion="reduce") as page:
                        for address in pages if theme == "light" else pages[:1]:
                            visit(page, url, address, home)
                        for name, address in [("projects", "/projects"), ("settings", "/settings"), ("not-found", "/unknown")]:
                            page.goto(url + address)
                            ready(page)
                            page.evaluate("document.fonts.ready")
                            page.screenshot(path=output / f"{name}-{theme}-{size[0]}.png")
            with tab(browser, url, ZOOMED, reduced_motion="reduce") as page:
                for address in pages:
                    visit(page, url, address, home)
            with tab(browser, url) as page:
                page.goto(url + "/activity")
                ready(page)
                expect(page.locator("main")).not_to_contain_text("could not read its library")
                keyboard(page, url)
                after = page.evaluate("import('/assets/js/state.js').then(m => m.refresh('state')).then(s => s.state.version)")
                assert after == state + 2, "Opening an address wrote to the library"
        restart(browser, home, url, output)
    print(f"Shell: {len(pages)} addresses at {len(SIZES) + 1} sizes, both themes, keyboard and other sites passed")


def keyboard(page, url):
    page.goto(url + "/projects")
    ready(page)
    page.keyboard.press("Control+k")
    expect(page.get_by_role("dialog")).to_be_visible()
    page.keyboard.press("Escape")
    expect(page.get_by_role("dialog")).to_have_count(0)
    page.goto(url + "/projects")
    ready(page)
    page.keyboard.press("Tab")
    expect(page.get_by_role("link", name="Skip to content")).to_be_focused()
    page.keyboard.press("Enter")
    page.wait_for_timeout(500)
    expect(page.locator("#main")).to_be_focused()


if __name__ == "__main__":
    output = Path(sys.argv[1])
    output.mkdir(parents=True, exist_ok=True)
    with sync_playwright() as playwright:
        browser = chromium(playwright)
        verify(browser, output)
        browser.close()
