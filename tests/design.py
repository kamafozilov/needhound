"""Open the pages with tests/mock as their server, in the browser: python3 tests/design.py [PORT].

Nothing here is part of the program. /gallery lists every state, and /?state=S07.3 opens one.
python3 tests/design.py check opens every state and fails on a script error or on what audit.py finds.
Add sizes and themes to check more: check 1440x900:light 720x900:dark. Without them it takes these two.
"""

import mimetypes
import os
import sys
import threading
from concurrent.futures import ProcessPoolExecutor
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from multiprocessing import get_context
from urllib.parse import urlsplit

from audit import audit, axe
from fixture import ROOT, chromium, tab

POLICY = ("default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self'; "
          "connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'")


def shell():
    page = (ROOT / "web/index.html").read_text()
    for old, new in [
        ("{{theme}}", "system"),
        ("{{session}}", "design"),
        ('<script type="module" src="/assets/js/main.js">',
         '<link rel="stylesheet" href="/mock/mock.css">\n<script type="module" src="/mock/start.js">'),
    ]:
        assert old in page, old
        page = page.replace(old, new)
    return page.encode()


class Files(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_GET(self):
        path = urlsplit(self.path).path
        folder = {"assets": ROOT / "web", "mock": ROOT / "tests/mock"}.get(path.split("/")[1])
        status, kind, body = 200, "text/html; charset=utf-8", b""
        if folder:
            file = (folder / path.split("/", 2)[2]).resolve()
            if file.is_file() and file.is_relative_to(folder):
                kind = mimetypes.guess_type(file.name)[0] or "application/octet-stream"
                body = file.read_bytes()
            else:
                status = 404
        else:
            body = shell()
        self.send_response(status)
        for name, value in [("Content-Type", kind), ("Content-Length", str(len(body))),
                            ("Content-Security-Policy", POLICY), ("Cache-Control", "no-store")]:
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


@contextmanager
def serve(port=0):
    server = ThreadingHTTPServer(("127.0.0.1", port), Files)
    # A page that closes early is not an error.
    server.handle_error = lambda *_: None
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        yield f"http://127.0.0.1:{server.server_port}"
    finally:
        server.shutdown()


def visit(url, jobs):
    from playwright.sync_api import sync_playwright

    wrong = []
    with sync_playwright() as playwright:
        browser = chromium(playwright)
        for name, look in jobs:
            size, theme = look.split(":")
            width, height = map(int, size.split("x"))
            try:
                with tab(browser, url, (width, height), color_scheme=theme, reduced_motion="reduce") as page:
                    page.goto(f"{url}/?state={name}")
                    page.locator("html[data-busy='no']").wait_for(timeout=20000)
                    audit(page)
            except Exception as error:
                wrong.append(f"{name} at {look}: {error}")
        browser.close()
    return wrong


def check(looks):
    from playwright.sync_api import sync_playwright

    axe()
    with serve() as url:
        with sync_playwright() as playwright:
            browser = chromium(playwright)
            with tab(browser, url) as page:
                page.goto(url)
                states = page.evaluate("import('/mock/states.js').then(m => m.states.map(s => [s.id, s.width]))")
            browser.close()
        jobs = [(name, f"{width}x{look.split('x')[1]}" if width else look) for look in looks for name, width in states]
        workers = os.cpu_count()
        with ProcessPoolExecutor(workers, get_context("spawn")) as pool:
            work = [pool.submit(visit, url, jobs[start::workers]) for start in range(workers)]
            wrong = [line for part in work for line in part.result()]
    if wrong:
        raise SystemExit("\n".join(wrong))
    print(f"Design: {len(states)} states passed at {', '.join(looks)}")


if __name__ == "__main__":
    if sys.argv[1:2] == ["check"]:
        check(sys.argv[2:] or ["1440x900:light", "720x900:dark"])
    else:
        with serve(int(sys.argv[1]) if len(sys.argv) > 1 else 4766) as address:
            print(f"{address}/gallery\nPress Ctrl+C to stop.")
            try:
                threading.Event().wait()
            except KeyboardInterrupt:
                pass
