"""Run the background library with a recording opener and a temporary browser profile."""

import os
import re
import shutil
import sqlite3
import subprocess
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import expect, sync_playwright

import home_records
from browser import BINARY


def check(browser, home, width, height):
    for name in ("open", "xdg-open"):
        stub = home / name
        stub.write_text('#!/bin/sh\nprintf "%s\\n" "$@" >> "$HOME/opened"\n')
        stub.chmod(0o700)

    def cli(*args):
        return subprocess.check_output([BINARY, *args], cwd=home, timeout=15, text=True,
                                       env={"HOME": home, "PATH": home})

    def launch():
        printed = cli()
        url = (home / "opened").read_text().splitlines()[-1]
        assert re.fullmatch(r"http://127\.0\.0\.1:\d+/", url)
        assert url in printed and url in cli("status")
        return url

    page = browser.new_page(viewport={"width": width, "height": height})
    errors = []

    def local(route):
        if route.request.url.startswith(url) and "/agent/" not in route.request.url:
            route.continue_()
        else:
            errors.append("Unexpected source or agent request")
            route.abort()

    page.route("**/*", local)
    page.on("pageerror", errors.append)
    try:
        url = launch()
        page.goto(url)
        expect(page.locator("#start")).to_contain_text("Your offline library")
        page.locator("#public-github").click()
        expect(page.locator("#name")).to_be_visible()
        page.locator("#public-discover").click()
        expect(page.locator("#topic")).to_be_visible()
        page.locator("#return-home").click()
        expect(page.locator("#start")).to_be_visible()
        expect(page).to_have_url(url)
        assert launch() == url
        assert (home / "opened").read_text().splitlines() == [url, url]
        with closing(sqlite3.connect(home / ".needhound" / "needhound.sqlite3")) as db, db:
            home_records.short(db)
        page.locator("#refresh").click()
        expect(page.locator(".idea")).to_have_count(3)
        page.locator('[data-id="cache"]').click()
        expect(page.locator("#codex, #cli, #settings")).to_have_count(0)
        page.locator("#save").click()
        expect(page.locator("#save")).to_contain_text("Unsave")
        cli("stop")
        url = launch()
        page.goto(url)
        page.locator("#library").click()
        expect(page.locator(".idea")).to_have_count(2)
        expect(page.locator('.idea[data-id="cache"]')).to_be_visible()
        page.locator("#activity").click()
        expect(page.locator("#activity-list")).to_contain_text("Discover")
        expect(page.locator("#activity-list code")).to_have_count(0)
        assert not errors, errors
        print(f"{width}x{height}: background Home, save, restart, Library and Activity passed")
    finally:
        page.close()
        cli("stop")


if __name__ == "__main__":
    with sync_playwright() as playwright:
        chromium = os.environ.get("NEEDHOUND_TEST_CHROMIUM") or shutil.which("chromium")
        browser = playwright.chromium.launch(executable_path=chromium)
        for size in [(1440, 900), (1024, 768)]:
            with TemporaryDirectory() as directory:
                check(browser, Path(directory).resolve(), *size)
        browser.close()
