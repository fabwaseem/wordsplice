// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Projects in one SQLite file. Sound lives beside it as ordinary files.
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::core::dsp::chain::Profile;
use crate::core::edit::doc::{Doc, Material, Take, Word};
use crate::error::{AppError, Result};

const MIGRATIONS: &[&str] = &[include_str!("schema.sql")];

pub struct Db(Mutex<Connection>);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRow {
    pub id: String,
    pub name: String,
    pub created: i64,
    pub modified: i64,
    pub length_ms: i64,
    pub sample: bool,
    pub trashed: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub channels: u16,
    pub frames: i64,
    pub tone_from: i64,
    pub tone_len: i64,
    pub profile: Profile,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionRow {
    pub id: i64,
    pub at: i64,
    pub label: String,
    pub auto: bool,
    pub length_ms: i64,
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// Ids become folder and file names, so nothing else may pass as one.
pub fn check_id(id: &str) -> Result<()> {
    if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) { Ok(()) } else { Err(AppError::not_found("item")) }
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        Self::ready(Connection::open(path)?)
    }

    pub fn memory() -> Result<Self> {
        Self::ready(Connection::open_in_memory()?)
    }

    fn ready(mut c: Connection) -> Result<Self> {
        c.busy_timeout(Duration::from_secs(5))?;
        c.pragma_update(None, "journal_mode", "WAL")?;
        // Every autosave reaches the disk before it is called saved.
        c.pragma_update(None, "synchronous", "FULL")?;
        c.pragma_update(None, "foreign_keys", true)?;
        let at: usize = c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
        if at > MIGRATIONS.len() {
            return Err(AppError::new("newer", "These projects were saved by a newer version of Wordsplice.", "Install the latest version to open them."));
        }
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(at) {
            let t = c.transaction()?;
            t.execute_batch(sql)?;
            t.pragma_update(None, "user_version", i as i64 + 1)?;
            t.commit()?;
        }
        Ok(Self(Mutex::new(c)))
    }

    pub fn lock(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let v: Option<String> = self.lock().query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?;
        Ok(v.and_then(|v| serde_json::from_str(&v).ok()))
    }

    pub fn set_setting<T: Serialize + ?Sized>(&self, key: &str, value: &T) -> Result<()> {
        let v = serde_json::to_string(value)?;
        self.lock().execute("INSERT INTO settings VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2", params![key, v])?;
        Ok(())
    }

    pub fn create_project(&self, name: &str, sample: bool, doc: &Doc) -> Result<String> {
        let (id, t) = (new_id(), now());
        self.lock().execute(
            "INSERT INTO projects (id, name, created, modified, opened, sample, doc) VALUES (?1, ?2, ?3, ?3, ?3, ?4, ?5)",
            params![id, name, t, sample, serde_json::to_string(doc)?],
        )?;
        Ok(id)
    }

    pub fn projects(&self) -> Result<Vec<ProjectRow>> {
        let c = self.lock();
        let mut q = c.prepare("SELECT id, name, created, modified, length_ms, sample, trashed FROM projects ORDER BY opened DESC")?;
        let rows = q.query_map([], |r| {
            Ok(ProjectRow { id: r.get(0)?, name: r.get(1)?, created: r.get(2)?, modified: r.get(3)?, length_ms: r.get(4)?, sample: r.get(5)?, trashed: r.get(6)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn rename_project(&self, id: &str, name: &str) -> Result<()> {
        self.one("UPDATE projects SET name = ?2, modified = ?3 WHERE id = ?1", params![id, name, now()])
    }

    pub fn touch_project(&self, id: &str) -> Result<()> {
        self.one("UPDATE projects SET opened = ?2 WHERE id = ?1", params![id, now()])
    }

    pub fn trash_project(&self, id: &str, trashed: bool) -> Result<()> {
        self.one("UPDATE projects SET trashed = ?2 WHERE id = ?1", params![id, trashed.then(now)])
    }

    pub fn delete_project(&self, id: &str) -> Result<()> {
        self.one("DELETE FROM projects WHERE id = ?1", [id])
    }

    fn one(&self, sql: &str, p: impl rusqlite::Params) -> Result<()> {
        if self.lock().execute(sql, p)? == 0 { Err(AppError::not_found("project")) } else { Ok(()) }
    }

    pub fn name(&self, id: &str) -> Result<String> {
        Ok(self.lock().query_row("SELECT name FROM projects WHERE id = ?1", [id], |r| r.get(0))?)
    }

    pub fn doc(&self, id: &str) -> Result<Doc> {
        let s: String = self.lock().query_row("SELECT doc FROM projects WHERE id = ?1", [id], |r| r.get(0))?;
        Ok(serde_json::from_str(&s)?)
    }

    pub fn save_doc(&self, id: &str, doc: &Doc, length_ms: i64) -> Result<()> {
        self.one("UPDATE projects SET doc = ?2, length_ms = ?3, modified = ?4 WHERE id = ?1", params![id, serde_json::to_string(doc)?, length_ms, now()])
    }

    pub fn view(&self, id: &str) -> Result<serde_json::Value> {
        let s: String = self.lock().query_row("SELECT view FROM projects WHERE id = ?1", [id], |r| r.get(0))?;
        Ok(serde_json::from_str(&s).unwrap_or_default())
    }

    pub fn save_view(&self, id: &str, view: &serde_json::Value) -> Result<()> {
        self.one("UPDATE projects SET view = ?2 WHERE id = ?1", params![id, view.to_string()])
    }

    pub fn material(&self, id: &str) -> Result<Material> {
        let c = self.lock();
        let mut q = c.prepare("SELECT info, words FROM takes WHERE project = ?1 ORDER BY base")?;
        let rows = q.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut m = Material::default();
        for r in rows {
            let (info, words) = r?;
            let take: Take = serde_json::from_str(&info)?;
            let w: Vec<Word> = serde_json::from_str(&words)?;
            if take.base as usize != m.words.len() || take.count as usize != w.len() {
                return Err(AppError::new("damaged", "This project's word list is damaged.", "Restore an earlier version from History."));
            }
            m.takes.push(take);
            m.words.extend(w);
        }
        Ok(m)
    }

    /// Adds a take at the end of the word list, together with the edit that
    /// uses it, so the two can never disagree.
    pub fn add_take(&self, project: &str, take: &mut Take, words: &[Word], sources: &[Source], edit: impl FnOnce(&mut Doc, &Take)) -> Result<Doc> {
        let mut c = self.lock();
        let t = c.transaction()?;
        let base: i64 = t.query_row("SELECT COALESCE(MAX(base + json_extract(info, '$.count')), 0) FROM takes WHERE project = ?1", [project], |r| r.get(0))?;
        take.base = base as u32;
        take.count = words.len() as u32;
        for s in sources {
            insert_source(&t, project, s)?;
        }
        t.execute("INSERT INTO takes VALUES (?1, ?2, ?3, ?4, ?5)", params![take.id, project, base, serde_json::to_string(take)?, serde_json::to_string(words)?])?;
        let s: String = t.query_row("SELECT doc FROM projects WHERE id = ?1", [project], |r| r.get(0))?;
        let mut doc: Doc = serde_json::from_str(&s)?;
        edit(&mut doc, take);
        t.execute("UPDATE projects SET doc = ?2, modified = ?3 WHERE id = ?1", params![project, serde_json::to_string(&doc)?, now()])?;
        t.commit()?;
        Ok(doc)
    }

    pub fn add_source(&self, project: &str, s: &Source) -> Result<()> {
        insert_source(&self.lock(), project, s)
    }

    pub fn sources(&self, project: &str) -> Result<Vec<Source>> {
        let c = self.lock();
        let mut q = c.prepare("SELECT id, name, kind, channels, frames, tone_from, tone_len, profile FROM sources WHERE project = ?1")?;
        let rows = q.query_map([project], |r| {
            Ok(Source {
                id: r.get(0)?,
                name: r.get(1)?,
                kind: r.get(2)?,
                channels: r.get(3)?,
                frames: r.get(4)?,
                tone_from: r.get(5)?,
                tone_len: r.get(6)?,
                profile: serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Saves a version unless nothing changed since the last one.
    pub fn add_version(&self, project: &str, label: &str, auto: bool) -> Result<bool> {
        let c = self.lock();
        let (doc, len): (String, i64) = c.query_row("SELECT doc, length_ms FROM projects WHERE id = ?1", [project], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let last: Option<String> = c.query_row("SELECT doc FROM versions WHERE project = ?1 ORDER BY id DESC LIMIT 1", [project], |r| r.get(0)).optional()?;
        if auto && last.as_deref() == Some(&doc) {
            return Ok(false);
        }
        c.execute("INSERT INTO versions (project, at, label, auto, length_ms, doc) VALUES (?1, ?2, ?3, ?4, ?5, ?6)", params![project, now(), label, auto, len, doc])?;
        // The newest 60 automatic ones stay. Named ones stay for good.
        c.execute("DELETE FROM versions WHERE project = ?1 AND auto = 1 AND id NOT IN (SELECT id FROM versions WHERE project = ?1 AND auto = 1 ORDER BY id DESC LIMIT 60)", [project])?;
        Ok(true)
    }

    pub fn versions(&self, project: &str) -> Result<Vec<VersionRow>> {
        let c = self.lock();
        let mut q = c.prepare("SELECT id, at, label, auto, length_ms FROM versions WHERE project = ?1 ORDER BY id DESC")?;
        let rows = q.query_map([project], |r| Ok(VersionRow { id: r.get(0)?, at: r.get(1)?, label: r.get(2)?, auto: r.get(3)?, length_ms: r.get(4)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn version_doc(&self, project: &str, id: i64) -> Result<Doc> {
        let s: String = self.lock().query_row("SELECT doc FROM versions WHERE id = ?1 AND project = ?2", params![id, project], |r| r.get(0))?;
        Ok(serde_json::from_str(&s)?)
    }

    pub fn delete_version(&self, project: &str, id: i64) -> Result<()> {
        self.one("DELETE FROM versions WHERE id = ?1 AND project = ?2", params![id, project])
    }

    pub fn last_auto_version(&self, project: &str) -> Result<i64> {
        Ok(self.lock().query_row("SELECT COALESCE(MAX(at), 0) FROM versions WHERE project = ?1", [project], |r| r.get(0))?)
    }

    pub fn backup_to(&self, path: &Path) -> Result<()> {
        self.lock().backup("main", path, None::<fn(rusqlite::backup::Progress)>)?;
        Ok(())
    }
}

fn insert_source(c: &Connection, project: &str, s: &Source) -> Result<()> {
    c.execute(
        "INSERT INTO sources VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![s.id, project, s.name, s.kind, s.channels, s.frames, s.tone_from, s.tone_len, serde_json::to_string(&s.profile)?],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::edit::doc::Run;

    #[test]
    fn takes_append_and_versions_come_back() {
        let db = Db::memory().unwrap();
        let p = db.create_project("Pilot", false, &Doc::default()).unwrap();
        let w = |t: &str| Word { t: t.into(), s: 0, e: 100, p: 1.0, v: 0, d: [0.0; 2] };
        for n in 0..2 {
            let mut take = Take { id: new_id(), name: "t".into(), base: 0, count: 0, len_ms: 500, tracks: vec![], transcribed: true };
            db.add_take(&p, &mut take, &[w("a"), w("b")], &[], |d, t| d.tape.push(Run { a: t.base, b: t.base + t.count, cut: None })).unwrap();
            assert_eq!(take.base, n * 2);
        }
        let m = db.material(&p).unwrap();
        assert_eq!((m.words.len(), m.takes.len(), m.take_of(3)), (4, 2, Some(1)));
        assert!(db.add_version(&p, "First", false).unwrap());
        assert!(!db.add_version(&p, "Auto", true).unwrap(), "nothing changed");
        let mut d = db.doc(&p).unwrap();
        d.tape.pop();
        db.save_doc(&p, &d, 1234).unwrap();
        assert!(db.add_version(&p, "Auto", true).unwrap());
        let v = db.versions(&p).unwrap();
        assert_eq!(db.version_doc(&p, v[1].id).unwrap().tape.len(), 2);
        assert_eq!(db.projects().unwrap()[0].length_ms, 1234);
        db.delete_project(&p).unwrap();
        assert!(db.versions(&p).unwrap().is_empty() && db.doc(&p).is_err());
    }

    #[test]
    fn ids_cannot_be_paths() {
        assert!(check_id(&new_id()).is_ok());
        for bad in ["", "..", "../../x", "C:\\x", "0123456789abcdef0123456789abcdeg"] {
            assert!(check_id(bad).is_err());
        }
    }
}
