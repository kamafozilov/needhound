"""Scripted post-review records for disposable libraries. No answer key or ranking here."""

import json
from hashlib import sha256


def date(day):
    return f"2026-12-{day:02} 12:00:00"


def project(db, key, day, name, fact, title, alternative, capability, gap):
    file, text = fact.split(": ", 1)
    db.execute("INSERT OR IGNORE INTO projects VALUES (?, 'personal', ?)", (name, name))
    github = None
    if name == "example/mill":
        github = json.dumps(dict(repository_id=7, repository=name, commit="a" * 40))
        db.execute("INSERT INTO github_links VALUES (7, ?, ?, ?)", (name, github, json.dumps([file])))
    else:
        db.execute("INSERT OR IGNORE INTO local_links VALUES (?, ?, ?, ?)",
                   (name, name, "/fixture/" + name, json.dumps([file])))
    snapshot = dict(summary=dict(title=title, observation=text, proposal=title, gap=gap),
                    reports=[dict(id=file, text=text, url="")],
                    alternative=dict(id=alternative, text=capability, url=""))
    db.execute("INSERT INTO ideas VALUES (?, ?, 1, ?)", (key, name, json.dumps(snapshot)))
    db.execute("INSERT INTO local_results VALUES (?, ?, ?, ?, ?, NULL, ?)",
               (name, key.encode(), key, date(day), key, github))


def discover(db, key, day, topic, accounts, proposal, alternative, capability, gap,
             finding="supported", published=None):
    checked = date(day).replace(" ", "T") + "Z"
    reports = []
    for source, quote in zip(("github", "hn"), accounts, strict=True):
        excerpt = quote + (" " + capability if source == "github" else "")
        digest = sha256(excerpt.encode()).hexdigest()
        rid = f"{source}:{digest[:8]}"
        reports.append(dict(id=rid, title=topic, url=f"https://example.invalid/{rid}",
                            published=date(published or day)[:10], digest=digest, excerpt=excerpt))
    pages = {service: dict(checked=checked, reports=[report])
             for service, report in zip(("github", "ask"), reports)}
    db.execute("INSERT INTO discover VALUES (?, 1, NULL, ?, 0)", (topic, json.dumps(pages)))
    selection = dict(topic=topic, revision=1, ids=[r["id"] for r in reports])
    reviewed = dict(selection=selection, ask_checked=checked, github_checked=checked, reports=reports)
    reply = dict(kind="candidate", title=proposal, need=topic, proposal=proposal, alternative=alternative,
                 reports=[dict(id=r["id"], quote=q) for r, q in zip(reports, accounts)],
                 comparison=dict(id=reports[0]["id"], quote=capability), existing_capability=capability, gap=gap)
    check = dict(kind=finding, source=alternative, observation=gap)
    if finding == "supported":
        check.update(independent=True, same_need=True, gap_confirmed=True)
    elif finding == "insufficient_evidence":
        check = dict(kind=finding, reason="Both accounts describe incident C17.")
    else:
        check["observation"] = "Portal 2 now includes this exact export."
    db.execute("INSERT INTO discover_analyses VALUES (?, ?, ?, ?, ?, ?, NULL, NULL, NULL)",
               (key, topic, key.encode(), json.dumps(reviewed), json.dumps(reply), date(day)))
    db.execute("UPDATE discover_analyses SET assessment=?, assessed=?, idea_id=? WHERE reference=?",
               (json.dumps(check), date(day), key if finding == "supported" else None, key))


def quiet(db):
    db.execute("INSERT INTO projects VALUES ('blank', 'personal', 'blank')")
    db.execute("INSERT INTO local_links VALUES ('blank', 'blank', '/fixture/blank', '[\"package.json\"]')")
    db.execute("INSERT INTO local_results VALUES ('blank', x'01', 'blank', ?, NULL, ?, NULL)",
               (date(1), "Insufficient evidence: only a package count."))
    discover(db, "portal", 2, "Export grades", ("School A retypes marks.", "School B copies grades by hand."),
             "Export grades to CSV", "Portal 1", "Shows a table.", "No CSV.", finding="solved")
    discover(db, "copy", 3, "Delivery alerts", ("Incident C17 lost my order.", "Reposting the C17 loss."),
             "Alert on lost orders", "Track", "Shows order IDs.", "No alerts.", finding="insufficient_evidence")


def short(db):
    test = ("package.json: dependencies: 5. Scripts: 3.", "Give contributors a standard test command",
            "Script list", "Shows script names.", "No test entry.")
    project(db, "remote", 5, "example/mill", *test)
    project(db, "checkout", 10, "mill", *test)
    project(db, "cache", 4, "lens", "README.md: word count 1010. Mentions: Usage, CLI, CI, cache.",
            "Fix frequent CI cache misses", "Build logs", "Show durations.", "No miss warnings.")
    discover(db, "export", 3, "Fit archive exports in 2 GiB",
             ("West archive: legacy export uses 5 GiB. Streaming the same file takes 1 GiB.",
              "East archive: the same export still exceeds our 2 GiB cap with smaller chunks."),
             "Replace the exporter with streaming and budget a format conversion",
             "Smaller chunks", "Reduce that export to 3 GiB.", "Still above the 2 GiB cap.")
    for key, state in [("checkout", "dismissed"), ("remote", "saved")]:
        db.execute("INSERT INTO decisions VALUES (?, 1, ?, ?)", (key, state, date(12)))


def candidate(db):
    """The only Discover result, as an agent returned it. Nobody has checked it yet."""
    db.execute("DELETE FROM discover_analyses")
    discover(db, "replay", 6, "Replay test", ("Team A sends live events by mistake.", "Team B cannot see a replay first."),
             "Preview a replay", "Relay", "Shows headers.", "No preview.")
    db.execute("UPDATE discover_analyses SET assessment=NULL, assessed=NULL, idea_id=NULL WHERE reference='replay'")


def busy(db):
    for key, day, count, title in [
        ("delta", 1, 8, "Track dependency totals"),
        ("current", 8, 19, "Flag growth from 8 to 19 in internal reviews"),
        ("repeat", 11, 19, "Highlight dependency growth"),
        ("pending", 12, 21, "Review another change"),
    ]:
        project(db, key, day, "ledger", f"Cargo.toml: Rust package. Top-level dependencies: {count}.",
                title, "Manifest", "Shows the current total.", "No delta across reviews.")
    db.execute("INSERT INTO idea_links VALUES ('current','delta',2), ('repeat','delta',NULL), ('pending',NULL,NULL)")
    for key, state in [("fixed", "saved"), ("done", "implemented")]:
        project(db, key, 13, key, "package.json: dependencies: 6. Scripts: 0.",
                "Add a test command", "Script list", "Lists scripts.", "No commands.")
        db.execute("INSERT INTO decisions VALUES (?, 1, ?, ?)", (key, state, date(14)))
    db.execute("INSERT INTO gap_checks VALUES ('fixed', 1, 1, ?, 'Release 2 adds the command')", (date(15),))
    clinics = ("North clinic: nobody accepted my shift tasks.", "South clinic: no proof the next shift took over.")
    for key, day, topic in [("shift", 7, "Clinic handover"), ("receipt", 9, "Shift receipts")]:
        discover(db, key, day, topic, clinics, "Give clinic shifts an internal handover receipt",
                 "Shared list", "Names tasks.", "No acknowledgment.", published=7)
    imports = ("Team A: row calls take 7 s against a 2 s limit.", "Team B: our import misses the same 2 s target.")
    for key, day, topic, proposal in [
        ("bulk", 6, "Faster imports", "Expose batching to import teams"),
        ("rewrite", 10, "Import engine", "Rewrite the entire importer in Rust"),
    ]:
        discover(db, key, day, topic, imports, proposal, "Batch prototype",
                 "Batches import the same file in 1 s.", "Default still calls once per row.", published=6)
    discover(db, "fts", 5, "Offline catalog search", ("Shop A needs phrases.", "Shop B cannot search phrases offline."),
             "Use SQLite FTS5 for phrases at 40 MB extra per device", "Key lookup", "Finds exact keys.", "No phrases.")
    discover(db, "audio", 4, "Diagram access", ("I miss diagrams in class.", "Our manual skips figures when read aloud."),
             "Narrate diagrams", "Reader", "Speaks prose.", "Ignores diagrams.")
    discover(db, "bill", 2, "Split meter costs", ("Flat 1 cannot split bills.", "Unit 9 needs its own consumption."),
             "Break down bills by tenant", "PDF", "Shows totals.", "No units per tenant.")
    db.execute("INSERT INTO decisions VALUES ('bill', 1, 'saved', ?)", (date(15),))
    db.execute("INSERT INTO agent_notes VALUES ('bill', 1, 1, ?, 'Test', 'Passed')", (date(16),))
