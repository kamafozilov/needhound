use std::fs;

use rusqlite::OptionalExtension;
use serde::de::DeserializeOwned;

use super::*;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Settings {
    pub theme: Theme,
    pub sharing_blocked: bool,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Counts {
    pub home: i64,
    pub updates: i64,
    pub pending: i64,
    pub projects: i64,
}

pub(super) const OPEN_IDEAS: &str = "SELECT v.idea_id, v.project_id FROM idea_versions v
     LEFT JOIN projects p ON p.id=v.project_id
     WHERE v.is_current AND (p.scope='personal' OR v.project_id IS NULL)
     AND coalesce((SELECT state FROM decisions d WHERE d.idea_id=v.idea_id
                   ORDER BY version DESC LIMIT 1), 'active') IN ('active','saved')
     AND (SELECT source FROM gap_checks g WHERE g.idea_id=v.idea_id
          ORDER BY version DESC LIMIT 1) IS NULL";

impl Library {
    pub fn setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let value: Option<String> = self
            .db
            .query_row("SELECT value FROM settings WHERE key=?1", [key], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(value.map(|v| serde_json::from_str(&v)).transpose()?)
    }

    pub fn set_setting(&self, key: &str, value: &impl Serialize) -> Result<()> {
        self.db.execute(
            "INSERT INTO settings VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, serde_json::to_string(value)?],
        )?;
        Ok(())
    }

    pub fn settings(&self) -> Result<Settings> {
        Ok(Settings {
            theme: self.setting("theme")?.unwrap_or_default(),
            sharing_blocked: self.setting("sharing_blocked")?.unwrap_or_default(),
        })
    }

    pub fn welcome(&self) -> Result<bool> {
        let empty: bool = self.db.query_row(
            "SELECT NOT EXISTS (SELECT 1 FROM projects WHERE scope='personal')
                AND NOT EXISTS (SELECT 1 FROM discover)
                AND NOT EXISTS (SELECT 1 FROM discover_analyses)",
            [],
            |r| r.get(0),
        )?;
        Ok(empty && self.setting("welcome")?.unwrap_or(true))
    }

    pub fn counts(&self) -> Result<Counts> {
        Ok(self.db.query_row(
            &format!(
                "SELECT (SELECT count(*) FROM ({OPEN_IDEAS})),
                        (SELECT count(*) FROM idea_links WHERE idea_id IS NULL),
                        (SELECT count(*) FROM schedules WHERE pending IS NOT NULL),
                        (SELECT count(*) FROM projects WHERE scope='personal')"
            ),
            [],
            |r| {
                Ok(Counts {
                    home: r.get(0)?,
                    updates: r.get(1)?,
                    pending: r.get(2)?,
                    projects: r.get(3)?,
                })
            },
        )?)
    }

    pub fn data(&self) -> Result<serde_json::Value> {
        let counts = self.db.query_row(
            "SELECT (SELECT count(*) FROM projects WHERE scope='personal'),
                    (SELECT count(*) FROM discover),
                    (SELECT count(*) FROM idea_versions v LEFT JOIN projects p ON p.id=v.project_id
                     WHERE v.is_current AND (p.scope='personal' OR v.project_id IS NULL)),
                    (SELECT count(*) FROM agent_runs)",
            [],
            |r| {
                Ok(serde_json::json!({
                    "projects":r.get::<_, i64>(0)?, "topics":r.get::<_, i64>(1)?,
                    "ideas":r.get::<_, i64>(2)?, "runs":r.get::<_, i64>(3)?
                }))
            },
        )?;
        let mut bytes = 0;
        for entry in fs::read_dir(&self.directory)? {
            let file = entry?.metadata()?;
            if file.is_file() {
                bytes += file.len();
            }
        }
        Ok(serde_json::json!({"path":self.directory, "bytes":bytes, "counts":counts}))
    }

    pub fn version(&self) -> Result<u64> {
        let others: i64 = self
            .db
            .pragma_query_value(None, "data_version", |r| r.get(0))?;
        Ok(self.db.total_changes() + u64::try_from(others)?)
    }
}
