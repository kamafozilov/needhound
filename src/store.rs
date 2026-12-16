use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};

use crate::scan::{Idea, Page, Record};

pub fn initialize(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE reports (id TEXT PRIMARY KEY, text TEXT NOT NULL, url TEXT NOT NULL);
         CREATE TABLE checkpoints (source TEXT PRIMARY KEY, cursor TEXT NOT NULL);
         CREATE TABLE ideas (topic TEXT PRIMARY KEY, fingerprint BLOB NOT NULL, snapshot TEXT NOT NULL);",
    )?;
    Ok(())
}

pub fn checkpoint(db: &Connection) -> Result<Option<String>> {
    Ok(db
        .query_row(
            "SELECT cursor FROM checkpoints WHERE source = 'demo-issues'",
            [],
            |row| row.get(0),
        )
        .optional()?)
}

pub fn collect(db: &mut Connection, page: Page) -> Result<(usize, usize)> {
    let tx = db.transaction()?;
    let (mut new, mut updated) = (0, 0);
    for record in page.reports {
        let values = params![record.id, record.text, record.url];
        let inserted = tx.execute(
            "INSERT INTO reports VALUES (?1, ?2, ?3) ON CONFLICT(id) DO NOTHING",
            values,
        )?;
        new += inserted;
        if inserted == 0 {
            updated += tx.execute(
                "UPDATE reports SET text = ?2, url = ?3
                 WHERE id = ?1 AND (text != ?2 OR url != ?3)",
                values,
            )?;
        }
    }
    tx.execute(
        "INSERT OR REPLACE INTO checkpoints VALUES ('demo-issues', ?1)",
        [page.checkpoint],
    )?;
    tx.commit()?;
    Ok((new, updated))
}

pub fn reports(db: &Connection) -> Result<Vec<Record>> {
    let mut statement = db.prepare("SELECT id, text, url FROM reports ORDER BY id")?;
    let rows = statement.query_map([], |row| {
        Ok(Record {
            id: row.get(0)?,
            text: row.get(1)?,
            url: row.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn fingerprint(db: &Connection) -> Result<Option<Vec<u8>>> {
    Ok(db
        .query_row(
            "SELECT fingerprint FROM ideas WHERE topic = 'demo'",
            [],
            |row| row.get(0),
        )
        .optional()?)
}

pub fn save(db: &Connection, fingerprint: &[u8], idea: &Idea) -> Result<()> {
    db.execute(
        "INSERT INTO ideas VALUES ('demo', ?1, ?2)
         ON CONFLICT(topic) DO UPDATE SET fingerprint = excluded.fingerprint, snapshot = excluded.snapshot",
        params![fingerprint, serde_json::to_string(idea)?],
    )?;
    Ok(())
}

pub fn ideas(db: &Connection) -> Result<Vec<Idea>> {
    let mut statement = db.prepare("SELECT snapshot FROM ideas ORDER BY topic")?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
}
