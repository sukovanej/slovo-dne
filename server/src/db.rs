use std::{
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
};

use anyhow::Result;
use rusqlite::Connection;

/// One SQLite connection behind a mutex. Two users, tiny queries: no pool needed.
/// Never hold the guard across an `.await`.
#[derive(Clone)]
pub struct Db(Arc<Mutex<Connection>>);

const MIGRATIONS: &[&str] = &[r#"
CREATE TABLE users (
    id INTEGER PRIMARY KEY,
    email TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    picture TEXT,
    learning TEXT NOT NULL
);

CREATE TABLE sessions (
    token_hash TEXT PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    expires_at INTEGER NOT NULL
);

CREATE TABLE words (
    id INTEGER PRIMARY KEY,
    date TEXT NOT NULL UNIQUE,
    cs TEXT NOT NULL,
    de TEXT NOT NULL,
    es TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    examples_de TEXT NOT NULL DEFAULT '[]',
    examples_es TEXT NOT NULL DEFAULT '[]',
    distractors TEXT NOT NULL DEFAULT '{"cs":[],"de":[],"es":[]}',
    image_query TEXT NOT NULL DEFAULT '',
    image_candidates TEXT NOT NULL DEFAULT '[]',
    image_index INTEGER NOT NULL DEFAULT 0,
    image_file TEXT,
    created_by INTEGER REFERENCES users(id),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE quiz_attempts (
    id INTEGER PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    date TEXT NOT NULL,
    questions TEXT NOT NULL,
    answers TEXT NOT NULL DEFAULT '[]',
    score INTEGER NOT NULL DEFAULT 0,
    total INTEGER NOT NULL,
    started_at INTEGER NOT NULL,
    finished_at INTEGER,
    UNIQUE (user_id, date)
);

CREATE TABLE quiz_answers (
    id INTEGER PRIMARY KEY,
    attempt_id INTEGER NOT NULL REFERENCES quiz_attempts(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL,
    word_id INTEGER NOT NULL,
    correct INTEGER NOT NULL,
    answered_at INTEGER NOT NULL
);
CREATE INDEX quiz_answers_user_word ON quiz_answers(user_id, word_id);
"#,
// Examples and images are generated in the background; each has its own status:
// 'pending' while a job runs, 'done', 'failed', or 'none' (image never requested).
r#"
ALTER TABLE words ADD COLUMN examples_status TEXT NOT NULL DEFAULT 'done';
ALTER TABLE words ADD COLUMN image_status TEXT NOT NULL DEFAULT 'none';
ALTER TABLE words ADD COLUMN image_prompt TEXT NOT NULL DEFAULT '';
UPDATE words SET image_status = 'done' WHERE image_file IS NOT NULL;
"#,
// Extra wishes for the next drawing ("make it winter"), kept so a retry or a restart reuses them.
r#"
ALTER TABLE words ADD COLUMN image_instructions TEXT NOT NULL DEFAULT '';
"#,
// The word class and its grammar as one JSON value, NULL until classified (see grammar.rs),
// and whether a person chose the class (1) or the AI did (0). Only a classified word can have
// a chosen class.
r#"
ALTER TABLE words ADD COLUMN grammar TEXT CHECK (grammar IS NULL OR json_valid(grammar));
ALTER TABLE words ADD COLUMN category_chosen INTEGER NOT NULL DEFAULT 0
    CHECK (category_chosen IN (0, 1) AND (category_chosen = 0 OR grammar IS NOT NULL));
"#,
// Why the last examples job failed, in Czech for the word page ("Gemini: přetížené (503)").
// NULL unless examples_status is 'failed'.
r#"
ALTER TABLE words ADD COLUMN examples_error TEXT;
"#];

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    #[cfg(test)]
    pub fn memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;",
        )?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
            tx.commit()?;
        }
        Ok(Db(Arc::new(Mutex::new(conn))))
    }

    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
