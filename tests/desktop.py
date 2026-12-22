"""Use the background app as a person does: open it, decide, stop it and open it again."""

import re
import sqlite3
import subprocess
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import expect, sync_playwright

import home_records
from fixture import BINARY, SIZES, chromium, fits, tab


def check(browser, home, size):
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
        return url.rstrip("/")

    try:
        url = launch()
        with tab(browser, url, size) as page:
            page.goto(url)
            expect(page.get_by_role("heading", name="What is worth building next?")).to_be_visible()
            page.get_by_role("link", name="Improve a project").click()
            expect(page.get_by_role("heading", name="Add a project")).to_be_visible()
            page.get_by_role("link", name="NeedHound, Home").click()
            expect(page.get_by_role("heading", name="Where should NeedHound look?")).to_be_visible()
            assert launch() == url
            assert (home / "opened").read_text().splitlines() == [url + "/", url + "/"]
            with closing(sqlite3.connect(home / ".needhound" / "needhound.sqlite3")) as db, db:
                home_records.short(db)
            page.reload()
            expect(page.locator(".row[data-id]")).to_have_count(3)
            fits(page)
            row = page.locator('.row[data-id="cache"]')
            row.hover()
            row.get_by_role("button", name="Save", exact=True).click()
            expect(row.get_by_role("button", name="Undo saved")).to_be_visible()
        cli("stop")
        assert launch() == url, "The address changed after a restart"
        with tab(browser, url, size) as page:
            page.goto(url + "/library/saved")
            for title in ("Fix frequent CI cache misses", "Give contributors a standard test command"):
                expect(page.get_by_role("link", name=title)).to_be_visible()
            page.goto(url + "/settings")
            page.get_by_role("button", name="Quit", exact=True).click()
            page.get_by_role("dialog").get_by_role("button", name="Quit", exact=True).click()
            expect(page.get_by_role("heading", name="NeedHound has stopped")).to_be_visible()
            page.wait_for_timeout(1000)
        assert cli("status") == "NeedHound is not running.\n"
        print(f"{size[0]}x{size[1]}: first start, decision, restart, Library and Quit passed")
    finally:
        cli("stop")


if __name__ == "__main__":
    with sync_playwright() as playwright:
        browser = chromium(playwright)
        for size in SIZES[1:]:
            with TemporaryDirectory() as directory:
                check(browser, Path(directory).resolve(), size)
        browser.close()
