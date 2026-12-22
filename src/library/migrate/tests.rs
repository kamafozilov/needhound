use std::{collections::BTreeMap, fs, path::Path};

use rusqlite::{params, types::Value};
use serde_json::json;

use super::*;
use crate::{Library, demo};

type Rows = BTreeMap<String, Vec<Vec<Value>>>;

pub(in crate::library) fn downgrade_to_v12(db: &Connection) -> Result<()> {
    db.execute_batch(
        "DROP VIEW idea_versions; DROP TRIGGER project_mark; DROP TRIGGER first_result_idea;
         DROP TABLE settings; DROP TABLE project_state; DROP TABLE result_ideas;
         DROP TABLE result_agents; DROP TABLE shared_items; DROP TABLE agent_runs;
         DROP TABLE events; DROP TABLE searches; PRAGMA user_version=12",
    )?;
    db.execute_batch(identity::VERSIONS_V9)?;
    Ok(())
}

fn rows(db: &Connection) -> Result<Rows> {
    let tables = db
        .prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT GLOB 'sqlite_*'")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut all = Rows::new();
    for table in tables {
        let mut query = db.prepare(&format!("SELECT rowid, * FROM {table} ORDER BY rowid"))?;
        let width = query.column_count();
        let values = query
            .query_map([], |r| (0..width).map(|i| r.get(i)).collect())?
            .collect::<rusqlite::Result<_>>()?;
        all.insert(table, values);
    }
    Ok(all)
}

fn library(path: &Path, version: i32) -> Result<Connection> {
    let db = Connection::open(path.join("needhound.sqlite3"))?;
    db.pragma_update(None, "foreign_keys", true)?;
    for sql in schema(version) {
        db.execute_batch(sql)?;
    }
    db.pragma_update(None, "application_id", APPLICATION_ID)?;
    db.pragma_update(None, "user_version", version)?;
    let snapshot = serde_json::to_string(&demo::sample()?)?;
    db.execute_batch(
        "INSERT INTO projects VALUES ('s','sample','Rivet'), ('p1','personal','Tide'),
             ('p2','personal','example/tide'), ('p3','personal','Unread')",
    )?;
    for (id, project) in [("is", "s"), ("i1", "p1"), ("i2", "p2"), ("i3", "p1")] {
        db.execute(
            "INSERT INTO ideas VALUES (?1,?2,1,?3)",
            params![id, project, snapshot],
        )?;
    }
    if version < 7 {
        db.execute_batch("INSERT INTO decisions VALUES ('is',1), ('i1',1), ('i2',0)")?;
    }
    if version >= 2 {
        db.execute_batch(
            r#"INSERT INTO local_links VALUES ('1:2','p1','/work/tide','["README.md"]')"#,
        )?;
    }
    if version == 3 {
        db.execute_batch(
            "INSERT INTO local_results VALUES ('p1',x'02','2026-12-02 10:00:00',NULL,'No tests'),
                 ('p1',x'01','2026-12-01 10:00:00','i1',NULL)",
        )?;
    }
    if version >= 4 {
        db.execute_batch(
            r#"INSERT INTO github_links VALUES (42,'p2','c1','["README.md","Cargo.toml"]');
               INSERT INTO local_results VALUES
                 ('p1',x'02','r2','2026-12-02 10:00:00',NULL,'No tests',NULL),
                 ('p1',x'01','r1','2026-12-01 10:00:00','i1',NULL,NULL),
                 ('p1',x'04','r4','2026-12-04 10:00:00','i3',NULL,NULL),
                 ('p2',x'03','r3','2026-12-03 10:00:00','i2',NULL,
                  '{"repository_id":42,"repository":"example/tide","commit":"c1"}')"#,
        )?;
    }
    let report = |id: &str, text: &str| json!({"id":id, "url":"https://example.invalid", "published":"2026-12-01", "title":"Replay", "excerpt":text, "digest":text});
    let reports = json!([
        report("github:2", "Sends a receipt"),
        report("hn:1", "Bills again")
    ]);
    if version >= 5 {
        let page = |i: usize| json!({"checked":"2026-12-01T10:00:00Z", "error":null, "reports":[reports[i]]});
        db.execute(
            "INSERT INTO discover VALUES ('replay',2,NULL,?1,0), ('half',1,?2,NULL,0)",
            params![
                json!({"ask":page(1), "github":page(0)}).to_string(),
                json!({"ask":null, "github":page(0)}).to_string()
            ],
        )?;
    }
    if version >= 6 {
        let reviewed = json!({"selection":{"topic":"replay", "revision":2, "ids":["github:2", "hn:1"]},
            "ask_checked":"2026-12-01T10:00:00Z", "github_checked":"2026-12-01T10:00:00Z", "reports":reports});
        let reply = json!({"kind":"candidate", "title":"Preview replay", "need":"Avoid side effects",
            "proposal":"Preview", "reports":[{"id":"hn:1","quote":"Bills"},{"id":"github:2","quote":"Sends"}],
            "alternative":"Relay", "comparison":{"id":"github:2","quote":"receipt"},
            "existing_capability":"Shows headers", "gap":"Still sends"});
        db.execute(
            "INSERT INTO discover_analyses VALUES ('a1','replay',x'05',?1,?2,'2026-12-05 10:00:00',NULL,NULL,NULL)",
            [reviewed.to_string(), reply.to_string()],
        )?;
        db.execute(
            "UPDATE discover_analyses SET assessment=?1, assessed='2026-12-06 10:00:00', idea_id='d1'",
            [json!({"kind":"supported", "independent":true, "same_need":true, "gap_confirmed":true,
                "source":"Manual", "observation":"Still sends"}).to_string()],
        )?;
    }
    if version >= 7 {
        db.execute_batch(
            "INSERT INTO decisions VALUES ('i1',1,'saved',NULL), ('i1',2,'dismissed','2026-12-07 10:00:00'),
                 ('d1',1,'saved','2026-12-07 11:00:00')",
        )?;
    }
    if version >= 8 {
        db.execute_batch(
            "INSERT INTO agent_notes VALUES ('i1',1,14,'2026-12-08 10:00:00','Test run','Passed')",
        )?;
    }
    if version >= 9 {
        db.execute_batch(
            "INSERT INTO gap_checks VALUES ('i2',1,1,'2026-12-09 10:00:00','Release 2');
             INSERT INTO project_observations VALUES ('i1',1), ('i2',2), ('i3',3);
             INSERT INTO idea_links VALUES ('i3',NULL,NULL)",
        )?;
    }
    if version >= 10 {
        db.execute_batch(
            "INSERT INTO project_reads VALUES ('p1','2026-12-10 10:00:00','complete',1,0),
                 ('p2','2026-12-10 11:00:00','failed',NULL,NULL)",
        )?;
    }
    if version >= 11 {
        db.execute_batch(
            "INSERT INTO schedules VALUES ('discover','replay',3,NULL,NULL,NULL,1800000000,'Stopped',NULL,'[]')",
        )?;
    }
    if version >= 12 {
        db.execute_batch(r#"INSERT INTO project_reviews VALUES ('p1',4,'binding','["seen"]')"#)?;
    }
    Ok(db)
}

#[test]
fn every_earlier_version_opens_with_its_rows_unchanged() -> Result<()> {
    for version in 1..VERSION {
        let dir = tempfile::tempdir()?;
        let before = rows(&library(dir.path(), version)?)?;
        let db = Library::open(dir.path())?;
        let current: i32 = db
            .db
            .pragma_query_value(None, "user_version", |r| r.get(0))?;
        assert_eq!(current, VERSION);
        let after = rows(&db.db)?;
        for (table, old) in &before {
            let new = &after[table];
            match (version, table.as_str()) {
                (..7, "decisions") => {
                    assert_eq!(new.len(), old.len());
                    for (old, new) in old.iter().zip(new) {
                        let state = if old[2] == Value::Integer(1) {
                            "saved"
                        } else {
                            "active"
                        };
                        assert_eq!(new[1], old[1]);
                        assert_eq!(new[2..], [1.into(), state.to_owned().into(), Value::Null]);
                    }
                }
                (3, "local_results") => {
                    let kept = new
                        .iter()
                        .map(|r| [0, 1, 2, 4, 5, 6].map(|i: usize| r[i].clone()).to_vec());
                    assert!(kept.eq(old.iter().cloned()));
                }
                _ => assert_eq!(new, old, "version {version}, {table}"),
            }
        }
        let broken: i64 = db.db.query_row(
            "SELECT (SELECT count(*) FROM pragma_foreign_key_check)
                  + (SELECT count(*) FROM pragma_integrity_check WHERE integrity_check!='ok')",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(broken, 0);
        let marks = &after["project_state"];
        assert_eq!(marks.len(), 3);
        for (mark, row) in marks.iter().enumerate() {
            assert_eq!(row[1], format!("p{}", mark + 1).into());
            assert_eq!(
                row[2..4],
                [(mark as i64).into(), "linked".to_owned().into()]
            );
        }
        let expected = match version {
            ..3 => 0,
            3 => 1,
            _ => 3,
        };
        assert_eq!(after["result_ideas"].len(), expected);
        for table in [
            "settings",
            "agent_runs",
            "events",
            "searches",
            "shared_items",
        ] {
            assert!(after[table].is_empty());
        }

        let feed = db.personal()?;
        let pending = usize::from(version >= 9);
        assert_eq!(feed["pending"].as_array().unwrap().len(), pending);
        let ideas = feed["ideas"].as_array().unwrap();
        assert_eq!(ideas.len(), 3 - pending + usize::from(version >= 6));
        assert!(ideas.iter().all(|idea| idea["agent"].is_null()));
        assert_eq!(db.projects()?.len(), 3);
        assert!(!db.welcome()?);
        drop(db);
        assert_eq!(rows(&Library::open(dir.path())?.db)?, after);
    }
    Ok(())
}

#[test]
fn a_full_disk_during_an_upgrade_leaves_the_old_file_as_it_was() -> Result<()> {
    for version in 1..VERSION {
        let dir = tempfile::tempdir()?;
        let mut db = library(dir.path(), version)?;
        let path = dir.path().join("needhound.sqlite3");
        let before = (fs::read(&path)?, rows(&db)?);
        let pages: i64 = db.pragma_query_value(None, "page_count", |r| r.get(0))?;
        db.pragma_update_and_check(None, "max_page_count", pages, |_| Ok(()))?;
        let error = initialize(&mut db).unwrap_err();
        assert_eq!(
            error
                .downcast_ref::<rusqlite::Error>()
                .and_then(rusqlite::Error::sqlite_error_code),
            Some(rusqlite::ErrorCode::DiskFull)
        );
        drop(db);
        assert!(fs::read(&path)? == before.0, "version {version}");
        assert_eq!(rows(&Connection::open(&path)?)?, before.1);
        Library::open(dir.path())?;
    }
    Ok(())
}

#[test]
fn a_removed_project_frees_its_mark_and_others_keep_theirs() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = Library::open(dir.path())?;
    let mut link = |name: &str| db.link_folder(name, &dir.path().join(name), &["README.md"]);
    let (first, second) = (link("first")?, link("second")?);
    link("third")?;
    for table in ["local_links", "project_reviews", "project_state"] {
        db.db.execute(
            &format!("DELETE FROM {table} WHERE project_id=?1"),
            [&second],
        )?;
    }
    db.db
        .execute("DELETE FROM projects WHERE id=?1", [&second])?;
    let fourth = db.link_folder("fourth", &dir.path().join("fourth"), &["README.md"])?;
    db.link_folder("first", &dir.path().join("renamed"), &["README.md"])?;
    let mark = |id: &str| {
        db.projects()
            .unwrap()
            .into_iter()
            .find(|p| p["id"] == id)
            .unwrap()["mark"]
            .clone()
    };
    assert_eq!((mark(&first), mark(&fourth)), (json!(0), json!(1)));
    Ok(())
}
