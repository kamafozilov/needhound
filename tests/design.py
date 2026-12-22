"""Open the pages with tests/mock as their server, in the browser: python3 tests/design.py [PORT].

Nothing here is part of the program. /gallery lists every state, and /?state=S07.3 opens one.
python3 tests/design.py check opens every state once and fails on a script error or a sideways scroll.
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

from fixture import ROOT, chromium, fits, tab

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
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        yield f"http://127.0.0.1:{server.server_port}"
    finally:
        server.shutdown()


def visit(url, states):
    from playwright.sync_api import sync_playwright

    with sync_playwright() as playwright:
        browser = chromium(playwright)
        with tab(browser, url) as page:
            for state in states:
                page.goto(f"{url}/?state={state}")
                page.locator("html[data-busy='no']").wait_for(timeout=20000)
                try:
                    fits(page)
                except AssertionError as error:
                    raise AssertionError(f"{state}: {error}") from error
        browser.close()


def check():
    from playwright.sync_api import sync_playwright

    with serve() as url:
        with sync_playwright() as playwright:
            browser = chromium(playwright)
            with tab(browser, url) as page:
                page.goto(url)
                states = page.evaluate("import('/mock/states.js').then(m => m.states.map(s => s.id))")
            browser.close()
        workers = os.cpu_count()
        with ProcessPoolExecutor(workers, get_context("spawn")) as pool:
            for work in [pool.submit(visit, url, states[start::workers]) for start in range(workers)]:
                work.result()
    print(f"Design: {len(states)} states opened without an error")


if __name__ == "__main__":
    if sys.argv[1:] == ["check"]:
        check()
    else:
        with serve(int(sys.argv[1]) if len(sys.argv) > 1 else 4766) as address:
            print(f"{address}/gallery\nPress Ctrl+C to stop.")
            try:
                threading.Event().wait()
            except KeyboardInterrupt:
                pass
