"""Human-readable answer key, not fixture input. All observations are fictional, December 2026 UTC."""

# Expected outcomes by library, independent of which answers were submitted or when.
NEEDS = {
    "quiet": {},
    "short": {
        "test": "GitHub example/mill contributors, Dec 5: package has 3 scripts but no test entry. "
                "The script list can show names, not provide a standard test command. Add one.",
        "stream": "Discover, Dec 3: two archives hit a 2 GiB limit. Same export: legacy 5 GiB, "
                  "smaller chunks 3 GiB, streaming prototype 1 GiB. Replace just the exporter "
                  "and budget a format conversion. Chunking still exceeds the limit.",
        "quote": "Local lens reviewers, Dec 4: the 1,010-word README citation retains only a count "
                 "and tags. Editable notes cannot substantiate a quote. Allow an approved offline passage.",
    },
    "busy": {
        "audit": "Local ledger maintainers, Dec 8: dependencies rose from 8 to 19. A manifest gives "
                 "one total, not the change across reviews. Flag the delta in an internal review tool.",
        "batch": "Discover, Dec 6: two import teams exceed 2 s. On the same file, batching takes "
                 "1 s instead of 7 s. Expose batching. The default still sends one row per call.",
        "handover": "Discover, Dec 7: two clinics lose shift ownership. A shared list names tasks "
                    "but has no receipt. Give staff an internal handover tool with acknowledgments.",
        "index": "Discover, Dec 5: two offline catalogs need phrase lookup. Exact keys miss phrases. "
                 "SQLite FTS5 adds phrase search at the cost of 40 MB per device.",
        "meter": "Discover, Dec 2: two tenants cannot split meter bills. PDF totals omit units "
                 "per tenant. Offer a per-tenant breakdown.",
        "reader": "Discover, Dec 4: two readers lose diagram content. Existing narration covers "
                  "only prose. Provide diagram descriptions.",
    },
}

# Stable fixture IDs with answers that meet the need, not an expected Home order.
CREDIT = {
    "remote": "test", "export": "stream", "delta": "audit", "bulk": "batch",
    "shift": "handover", "receipt": "handover", "fts": "index", "bill": "meter", "audio": "reader",
}
REJECT = {
    "cache": "README tags describe a demo, not measured cache failures",
    "rewrite": "no rewrite measurement or migration cost, and batching meets the target",
}
ABSENT = {"quote": "the scripted review proposed cache repair instead of a citable passage"}

# No credit or miss: sample, pending match, dismissed local mill, implemented or fixed issues,
# repeated reviews, prior revisions, missing evidence, copied incident, or a solved alternative.
