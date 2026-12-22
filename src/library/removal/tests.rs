use std::{collections::BTreeMap, path::Path};

use rusqlite::types::ValueRef;

use super::*;

const TOPIC: &str = "kafel narxi";
const KEPT: &str = "webhook retries";

/// Everything that a person can have in one project, in every table that can hold it.
fn project(db: &Library, id: &str, github: Option<i64>) -> Result<()> {
    let texts = |sql: &str| -> Result<()> {
        db.db.execute_batch(
            &sql.replace("{id}", id)
                .replace("{name}", &format!("Учёт {id}"))
                .replace("{root}", &format!("/uy/{id}/oʻquv-markazi")),
        )?;
        Ok(())
    };
    texts("INSERT INTO projects VALUES ('{id}', 'personal', '{name}');")?;
    match github {
        Some(number) => db.db.execute(
            "INSERT INTO github_links VALUES (?1, ?2, 'commit', '[]')",
            params![number, id],
        )?,
        None => {
            texts("INSERT INTO local_links VALUES ('identity-{id}', '{id}', '{root}', '[]');")?;
            0
        }
    };
    for n in 1..=3 {
        texts(&format!(
            "INSERT INTO ideas VALUES ('{{id}}-{n}', '{{id}}', 1, json_object(
                'summary', json_object('title', 'Idea {n} of {{name}}', 'observation', 'o', 'proposal', 'p', 'gap', 'g'),
                'reports', json_array(json_object('id', 'README.md#{n}', 'text', 'Item {n} of {{id}}', 'url', '')),
                'alternative', json_object('id', 'a', 'text', 't', 'url', '')));
             INSERT INTO local_results (project_id, fingerprint, reference, idea_id) VALUES
                ('{{id}}', x'0{n}', 'ref-{{id}}-{n}', '{{id}}-{n}');
             INSERT INTO result_agents VALUES ('ref-{{id}}-{n}', 'claude');
             INSERT INTO project_observations VALUES ('{{id}}-{n}', {n});"
        ))?;
    }
    texts(
        "INSERT INTO local_results (project_id, fingerprint, reference, reason) VALUES
            ('{id}', x'09', 'ref-{id}-9', 'Too little about {name}');
         INSERT INTO idea_links VALUES ('{id}-2', '{id}-1', 2), ('{id}-3', NULL, NULL);
         INSERT INTO decisions VALUES ('{id}-1', 1, 'dismissed', NULL), ('{id}-1', 2, 'saved', NULL);
         INSERT INTO gap_checks VALUES ('{id}-1', 1, 1, '2026-12-20 10:00:00', 'Checked for {id}');
         INSERT INTO agent_notes VALUES ('{id}-1', 1, 14, '2026-12-20 10:00:00', 'Notes', 'Note on {id}');
         INSERT INTO shared_items VALUES ('{id}', x'01', 1);
         INSERT INTO project_reads (project_id, status) VALUES ('{id}', 'complete');
         INSERT INTO project_reviews VALUES ('{id}', 1, 'binding', '[]');
         INSERT INTO schedules (kind, target, version, hours, due, scope, pending) VALUES
            ('project', '{id}', 1, 6, 1, '{}', json_object('facts', 'Fact about {id}', 'root', '{root}'));
         INSERT INTO events (kind, target_kind, target, started, ended, outcome, text) VALUES
            ('read', 'project', '{id}', 1, 2, 'done', 'Read {name}');
         INSERT INTO agent_runs VALUES ('run-{id}', 'project', '{id}', '{id}', 'claude', 1, 'done', 1, 2, 1, 2, NULL,
            9, '[]', 'Why does {name} wait?', NULL, 0, NULL),
            ('run-idea-{id}', 'idea', '{id}-1', '{id}', 'codex', 1, 'done', 1, 2, 1, 2, NULL, 9, '[]', NULL, NULL, 0, NULL);",
    )
}

fn topic(db: &Library, topic: &str) -> Result<()> {
    let page = |id: &str| {
        json!({"checked":"2026-12-20T10:00:00Z", "error":null, "reports":[{"id":id, "url":"https://example.invalid",
            "published":"2026-12-19", "title":format!("Report about {topic}"), "excerpt":format!("Words of {topic}"),
            "digest":id}]})
    };
    let pages = json!({"github":page("github:1"), "ask":page("hn:2")}).to_string();
    let reviewed = json!({"selection":{"topic":topic, "revision":1, "ids":["github:1"]},
        "ask_checked":"2026-12-20T10:00:00Z", "github_checked":"2026-12-20T10:00:00Z",
        "reports":[page("github:1")["reports"][0]]});
    let reply = json!({"kind":"candidate", "title":format!("Idea from {topic}"), "need":"n", "proposal":"p",
        "reports":[{"id":"github:1", "quote":"q"}, {"id":"hn:2", "quote":"r"}], "alternative":"a",
        "comparison":{"id":"github:1", "quote":"s"}, "existing_capability":"c", "gap":"g"});
    db.db.execute(
        "INSERT INTO discover VALUES (?1, 1, NULL, ?2, 0)",
        params![topic, pages],
    )?;
    for (n, key) in ["idea", "open"].iter().enumerate() {
        db.db.execute(
            "INSERT INTO discover_analyses VALUES (?1, ?2, ?3, ?4, ?5, '2026-12-20 10:00:00', NULL, NULL, NULL)",
            params![
                format!("{key}-{topic}"),
                topic,
                [n as u8],
                reviewed.to_string(),
                reply.to_string().replace("Idea", if n == 0 { "Idea" } else { "Open" })
            ],
        )?;
        db.db.execute(
            "INSERT INTO result_agents VALUES (?1, 'codex')",
            [format!("{key}-{topic}")],
        )?;
    }
    db.db.execute(
        "UPDATE discover_analyses SET assessment='{\"kind\":\"supported\",\"independent\":true,\"same_need\":true,
         \"gap_confirmed\":true,\"source\":\"s\",\"observation\":\"o\"}',
         assessed='2026-12-20 11:00:00', idea_id='kept-' || topic WHERE reference='idea-' || ?1",
        [topic],
    )?;
    db.db.execute(
        "INSERT INTO schedules (kind, target, version, pending) VALUES ('discover', ?1, 1, ?2)",
        params![topic, pages],
    )?;
    db.db.execute(
        "INSERT INTO events (kind, target_kind, target, started) VALUES ('search', 'topic', ?1, 1)",
        [topic],
    )?;
    db.db.execute(
        "INSERT INTO searches VALUES (?1, 'stopped', 'done', 'waiting', 1)",
        [topic],
    )?;
    db.db.execute(
        "INSERT INTO agent_runs VALUES ('run-' || ?1, 'topic', ?1, NULL, 'claude', 1, 'done', 1, 2, 1, 2, NULL, 9,
         '[]', NULL, NULL, 0, NULL)",
        [topic],
    )?;
    Ok(())
}

/// A library with two folders, a repository and two topics. No table is empty.
fn full(dir: &Path) -> Result<Library> {
    let db = Library::open(dir)?;
    project(&db, "birinchi", None)?;
    project(&db, "ikkinchi", None)?;
    project(&db, "uchinchi", Some(42))?;
    topic(&db, TOPIC)?;
    topic(&db, KEPT)?;
    db.set_setting("theme", &Theme::Dark)?;
    for (table, rows) in dump(&db)? {
        assert!(
            !rows.is_empty(),
            "{table} is empty, so this test proves nothing about it"
        );
    }
    Ok(db)
}

/// Every row of every table as text.
fn dump(db: &Library) -> Result<BTreeMap<String, Vec<String>>> {
    let tables = db
        .db
        .prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT GLOB 'sqlite_*'")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut all = BTreeMap::new();
    for table in tables {
        let mut query = db.db.prepare(&format!("SELECT * FROM {table}"))?;
        let columns = query.column_count();
        let mut rows = query.query([])?;
        let mut lines = Vec::new();
        while let Some(row) = rows.next()? {
            let mut line = String::new();
            for column in 0..columns {
                line += &match row.get_ref(column)? {
                    ValueRef::Null => "null".into(),
                    ValueRef::Integer(n) => n.to_string(),
                    ValueRef::Real(n) => n.to_string(),
                    ValueRef::Text(text) => String::from_utf8_lossy(text).into_owned(),
                    ValueRef::Blob(bytes) => format!("{bytes:?}"),
                };
                line.push('|');
            }
            lines.push(line);
        }
        all.insert(table, lines);
    }
    Ok(all)
}

/// The raw bytes of every file of the library, journals included.
fn found(dir: &Path, words: &[&str]) -> Result<Vec<String>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let bytes = fs::read(&path)?;
        for word in words {
            if bytes
                .windows(word.len())
                .any(|part| part == word.as_bytes())
            {
                found.push(format!("{word} in {}", path.display()));
            }
        }
    }
    Ok(found)
}

#[test]
fn a_removed_project_is_in_no_table_and_not_in_the_raw_file() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = full(dir.path())?;
    let before = dump(&db)?;
    let what = Removal::Project("birinchi".into());
    let words = [
        "birinchi",
        "Учёт birinchi",
        "/uy/birinchi/oʻquv-markazi",
        "Item 2 of birinchi",
        "Fact about birinchi",
    ];
    assert_eq!(found(dir.path(), &words)?.len(), words.len());
    let (name, counts) = db.removal(&what)?.unwrap();
    assert_eq!(name, "Учёт birinchi");
    assert_eq!(
        counts,
        json!({"ideas":1, "saved":1, "dismissed":0, "implemented":0, "results":4, "runs":2})
    );
    db.remove(&what)?;

    assert_eq!(found(dir.path(), &words)?, Vec::<String>::new());
    let after = dump(&db)?;
    for (table, rows) in &before {
        let others: Vec<_> = rows
            .iter()
            .filter(|r| !r.contains("birinchi"))
            .cloned()
            .collect();
        assert_eq!(after[table], others, "{table}");
    }
    assert!(db.removal(&what)?.is_none());
    let again = db.remove(&what).unwrap_err();
    assert_eq!(again.downcast_ref::<Refusal>(), Some(&Refusal::NotFound));
    let target = (crate::packet::TargetKind::Project, "birinchi");
    assert!(db.begin_event("read", target, None, 1).is_err());
    assert_eq!(dump(&db)?, after);
    drop(db);
    assert_eq!(dump(&Library::open(dir.path())?)?, after);
    Ok(())
}

#[test]
fn a_removed_topic_keeps_the_ideas_it_led_to_with_their_reports() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = full(dir.path())?;
    let before = dump(&db)?;
    let what = Removal::Topic(TOPIC.into());
    let counts = db.removal(&what)?.unwrap().1;
    assert_eq!(
        (&counts["reports"], &counts["results"], &counts["runs"]),
        (&json!(2), &json!(1), &json!(1))
    );
    db.remove(&what)?;
    assert_eq!(found(dir.path(), &["Open from kafel narxi"])?.len(), 0);
    let after = dump(&db)?;
    for (table, rows) in &before {
        let others: Vec<_> = rows
            .iter()
            .filter(|r| !r.contains(TOPIC) || r.contains(&format!("idea-{TOPIC}")))
            .filter(|r| !(r.contains(TOPIC) && table == "agent_runs"))
            .cloned()
            .collect();
        let rest = |rows: &[String]| {
            let mut rows = rows.to_vec();
            rows.sort();
            rows
        };
        match table.as_str() {
            "idea_ids" => assert_eq!(after[table], *rows),
            _ => assert_eq!(rest(&after[table]), rest(&others), "{table}"),
        }
    }
    let ideas = db.personal()?["ideas"].to_string();
    assert!(ideas.contains("Idea from kafel narxi") && ideas.contains("Words of kafel narxi"));
    assert!(!db.topics()?.contains(&TOPIC.to_owned()));
    assert!(db.removal(&what)?.is_none());
    Ok(())
}

#[test]
fn everything_leaves_no_row_and_starts_again() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = full(dir.path())?;
    let counts = db.removal(&Removal::Everything)?.unwrap().1;
    assert_eq!(
        counts,
        json!({"ideas":5, "saved":3, "dismissed":0, "implemented":0, "results":16, "runs":8,
            "projects":3, "topics":2})
    );
    let old = Connection::open(dir.path().join("needhound.sqlite3"))?;
    old.execute_batch(
        "PRAGMA secure_delete=OFF;
         INSERT INTO settings VALUES ('old', json_quote('Left by an older version'));
         DELETE FROM settings WHERE key='old'",
    )?;
    assert_eq!(found(dir.path(), &["Left by an older"])?.len(), 1);
    old.execute(
        "INSERT INTO settings VALUES ('large', json_quote(?1))",
        ["words ".repeat(50_000)],
    )?;
    let size = || fs::metadata(dir.path().join("needhound.sqlite3")).map(|file| file.len());
    let before = size()?;
    db.remove(&Removal::Everything)?;
    assert_eq!(found(dir.path(), &["Left by an older"])?.len(), 0);
    assert!(size()? < before);
    assert_eq!(db.erased(), 1);
    for (table, rows) in dump(&db)? {
        assert_eq!(rows, Vec::<String>::new(), "{table}");
    }
    assert_eq!(
        found(
            dir.path(),
            &["birinchi", "uchinchi", "kafel", "webhook", "dark"]
        )?,
        Vec::<String>::new()
    );
    assert!(db.welcome()?);
    assert_eq!(db.settings()?, Settings::default());
    drop(db);
    let db = Library::open(dir.path())?;
    project(&db, "yangi", None)?;
    assert_eq!(db.projects()?[0]["mark"], 0);
    Ok(())
}

#[test]
fn a_removal_that_fails_deletes_nothing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = full(dir.path())?;
    let before = dump(&db)?;
    for (table, what) in [
        ("projects", Removal::Project("birinchi".into())),
        ("discover", Removal::Topic(TOPIC.into())),
        ("settings", Removal::Everything),
    ] {
        db.db.execute_batch(&format!(
            "CREATE TEMP TRIGGER fails BEFORE DELETE ON main.{table}
             BEGIN SELECT RAISE(ABORT, 'no'); END"
        ))?;
        assert!(db.remove(&what).is_err());
        db.db.execute_batch("DROP TRIGGER fails")?;
        assert_eq!(dump(&db)?, before);
    }
    assert_eq!(db.erased(), 0);
    Ok(())
}

#[test]
fn text_that_a_disconnect_drops_is_not_left_in_the_raw_file() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = full(dir.path())?;
    let before = dump(&db)?;
    assert_eq!(found(dir.path(), &["Fact about birinchi"])?.len(), 1);
    db.disconnect("birinchi")?;
    db.disconnect("birinchi")?;
    assert_eq!(found(dir.path(), &["Fact about birinchi"])?.len(), 0);
    let after = dump(&db)?;
    for (table, rows) in &before {
        if !["schedules", "project_state", "project_reviews"].contains(&table.as_str()) {
            assert_eq!(after[table], *rows, "{table}");
        }
    }
    let project = &db.projects()?[0];
    assert_eq!(project["state"], "disconnected");
    assert_eq!(
        (
            &project["schedule"]["mode"],
            &project["schedule"]["version"]
        ),
        (&json!("manual"), &json!(2))
    );
    assert_eq!(db.folder_version("identity-birinchi")?.unwrap().1, 2);
    Ok(())
}

#[test]
fn lock_files_go_with_their_target_when_nothing_holds_them() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = full(dir.path())?;
    let locks = || -> Result<usize> {
        Ok(fs::read_dir(dir.path())?
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|x| x == "lock")
            })
            .count())
    };
    fs::write(dir.path().join("desktop.lock"), "")?;
    let held = db.collection_lock(TOPIC)?.unwrap();
    drop(db.collection_lock(KEPT)?);
    assert_eq!(db.sweep_locks()?, 0);
    assert_eq!(locks()?, 3);
    db.remove(&Removal::Everything)?;
    assert_eq!(db.sweep_locks()?, 1);
    assert_eq!(locks()?, 2);
    drop(held);
    assert_eq!(db.sweep_locks()?, 0);
    assert_eq!(locks()?, 1);
    Ok(())
}
