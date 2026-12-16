"""Measure Home's first five rendered rows, not a sort of the reference set."""

import json
import shutil
import sqlite3
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import expect, sync_playwright

import home_records
from browser import app
from home_reference import ABSENT, CREDIT, NEEDS, REJECT


def home(browser, directory, db):
    with app(browser, directory, 1440, 900, "--library") as (page, url):
        with page.expect_response(url + "api/library") as response:
            page.goto(url)
        data = response.value.json()
        expect(page.locator("#tabs")).to_contain_text("All ideas")
        rows = page.locator("#ideas .idea").evaluate_all(
            "rows => rows.map(r => [r.dataset.id, r.querySelector('strong').textContent])"
        )
        ideas = {i["id"]: i for i in data["ideas"]}
        for key, title in rows:
            idea = ideas[key]
            if "analysis" in idea:
                analysis = idea["analysis"]
                assert analysis["current"] and title == analysis["reply"]["title"]
                record = db.execute("SELECT reviewed, reply, assessment FROM discover_analyses WHERE idea_id=?",
                                    (key,)).fetchone()
                assert [analysis[k] for k in ("reviewed", "reply", "assessment")] == list(map(json.loads, record))
            else:
                snapshot = "current" if key == "delta" else key
                project, record = db.execute("SELECT project_id, snapshot FROM ideas WHERE id=?", (snapshot,)).fetchone()
                assert idea["project_id"] == project and idea["recommendation"] == json.loads(record)
                assert title == idea["recommendation"]["summary"]["title"]
        return [key for key, _ in rows], data


def score(case, rows):
    expected = NEEDS[case]
    hits = set()
    print(f"{case}: {len(rows)} eligible")
    for rank, key in enumerate(rows[:5], 1):
        if key in REJECT:
            reason = REJECT[key]
        else:
            need = CREDIT[key]
            assert need in expected
            reason = f"duplicate of {need}" if need in hits else f"hit: {need}"
            hits.add(need)
        print(f"  {rank}. {key}: {reason}")
    for need in sorted(expected.keys() - hits):
        position = next((i for i, key in enumerate(rows, 1) if CREDIT.get(key) == need), None)
        why = f"below cutoff at {position} (older update)" if position else f"absent: {ABSENT.get(need, 'unexpected')}"
        print(f"  missed {need}: {why}")
    shown = len(rows[:5])
    print(f"  hits/shown {len(hits)}/{shown}, hits/needs {len(hits)}/{len(expected)}, "
          f"misses {len(expected) - len(hits)}")
    return hits


def check(browser, seed, order, expected_hits):
    with TemporaryDirectory() as directory:
        with app(browser, directory, 1440, 900, "--sample") as (page, url):
            page.goto(url)
            expect(page.locator(".idea")).to_have_count(1)
        path = Path(directory) / ".needhound" / "needhound.sqlite3"
        with closing(sqlite3.connect(path)) as db, db:
            db.execute("PRAGMA foreign_keys=ON")
            seed(db)
        with closing(sqlite3.connect(path)) as db:
            rows, data = home(browser, directory, db)
            assert home(browser, directory, db) == (rows, data), "Home changed after restart"
        hits = score(seed.__name__, rows)
        assert rows == order, rows
        if seed is home_records.busy:
            assert [i["snapshot"] for i in data["pending"]] == ["pending"]
            delta = next(i for i in data["ideas"] if i["id"] == "delta")
            assert delta["revision"] == 2 and delta["recorded_at"] == home_records.date(8)
            assert delta["updates"][0]["changes"][0]["before"].endswith("8.")
            assert delta["recommendation"]["reports"][0]["text"].endswith("19.")
        assert hits == expected_hits, hits
        return len(hits), len(rows[:5]), len(NEEDS[seed.__name__])


if __name__ == "__main__":
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(executable_path=shutil.which("chromium"))
        results = [
            check(browser, home_records.quiet, [], set()),
            check(browser, home_records.short, ["remote", "cache", "export"], {"test", "stream"}),
            check(browser, home_records.busy,
                  ["rewrite", "receipt", "delta", "shift", "bulk", "fts", "audio", "bill"],
                  {"handover", "audit", "batch"}),
        ]
        browser.close()
    hits, shown, needs = map(sum, zip(*results))
    print(f"Total: {hits}/{shown} shown, {hits}/{needs} needs, {needs - hits} misses. "
          "Empty ratios are undefined. All three libraries unchanged after restart.")
