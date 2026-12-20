//! Background generation of example sentences and grammar (the LLM) and illustrations (Codex).
//!
//! Each job claims its word by flipping the status column to 'pending', so a double click or a
//! second user never starts the same job twice. Every way a job can end (success, error, panic,
//! database trouble) leaves the status 'done' or 'failed', never 'pending'. Jobs left 'pending'
//! by a restart are resumed on startup.

use std::{collections::HashSet, future::Future, time::Duration};

use anyhow::{bail, Context, Result};
use rusqlite::OptionalExtension;
use tracing::Instrument;

use crate::{
    ai,
    config::Lang,
    db,
    error::AppResult,
    grammar::{self, Classification, Classified},
    images,
    words::Distractors,
    AppState,
};

#[derive(Clone, Copy)]
enum Kind {
    Examples,
    Image,
}

impl Kind {
    fn column(self) -> &'static str {
        match self {
            Kind::Examples => "examples_status",
            Kind::Image => "image_status",
        }
    }

    /// The SQL that clears the job's last error when it starts again.
    fn clear_error(self) -> &'static str {
        match self {
            Kind::Examples => ", examples_error = NULL",
            Kind::Image => "",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Kind::Examples => "examples",
            Kind::Image => "image",
        }
    }
}

fn claim(state: &AppState, id: i64, kind: Kind) -> AppResult<bool> {
    let col = kind.column();
    Ok(state.db.conn().execute(
        &format!("UPDATE words SET {col} = 'pending'{} WHERE id = ?1 AND {col} != 'pending'", kind.clear_error()),
        [id],
    )? == 1)
}

/// Marks the job failed and, for the examples, stores why: the AI's own summary, or a generic
/// line for anything else, so internal errors never reach the page.
fn mark_failed(state: &AppState, id: i64, kind: Kind, error: &anyhow::Error) {
    let col = kind.column();
    let result = match kind {
        Kind::Examples => {
            let why = ai::AiFailed::summary(error).unwrap_or_else(|| "chyba na serveru".into());
            state.db.conn().execute(
                "UPDATE words SET examples_status = 'failed', examples_error = ?2 WHERE id = ?1 AND examples_status = 'pending'",
                (id, why),
            )
        }
        Kind::Image => state
            .db
            .conn()
            .execute(&format!("UPDATE words SET {col} = 'failed' WHERE id = ?1 AND {col} = 'pending'"), [id]),
    };
    if let Err(e) = result {
        tracing::error!("could not mark {} for word {id} as failed: {e}", kind.label());
    }
}

/// Runs one job and makes sure it ends 'done' or 'failed', even if it returns an error or panics.
async fn run_guarded<F>(state: AppState, id: i64, kind: Kind, job: F)
where
    F: Future<Output = Result<()>> + Send + 'static,
{
    match tokio::spawn(job).await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            tracing::error!("{} for word {id} failed: {e:#}", kind.label());
            mark_failed(&state, id, kind, &e);
        }
        Err(join) => {
            tracing::error!("{} for word {id} crashed: {join}", kind.label());
            mark_failed(&state, id, kind, &anyhow::anyhow!("{join}"));
        }
    }
}

/// Each job is a trace of its own, linked to the request that started it: a drawing outlasts
/// that request by a minute, and a job resumed on startup has no request at all.
fn job_span(kind: Kind, id: i64) -> tracing::Span {
    let label = kind.label();
    let span = tracing::info_span!(parent: None, "job", otel.name = format!("job {label}"), job.kind = label, word.id = id);
    span.follows_from(tracing::Span::current());
    span
}

fn spawn_examples(state: &AppState, id: i64) {
    let s = state.clone();
    let span = job_span(Kind::Examples, id);
    let job = run_examples(s.clone(), id).instrument(span.clone());
    tokio::spawn(run_guarded(s, id, Kind::Examples, job).instrument(span));
}

fn spawn_image(state: &AppState, id: i64) {
    let s = state.clone();
    let span = job_span(Kind::Image, id);
    let job = run_image(s.clone(), id).instrument(span.clone());
    tokio::spawn(run_guarded(s, id, Kind::Image, job).instrument(span));
}

/// Claims the word and starts generating examples. Returns false if a job is already running.
pub fn start_examples(state: &AppState, id: i64) -> AppResult<bool> {
    let claimed = claim(state, id, Kind::Examples)?;
    if claimed {
        spawn_examples(state, id);
    }
    Ok(claimed)
}

/// Claims the word and starts drawing a new illustration. Returns false if one is already running.
pub fn start_image(state: &AppState, id: i64) -> AppResult<bool> {
    let claimed = claim(state, id, Kind::Image)?;
    if claimed {
        spawn_image(state, id);
    }
    Ok(claimed)
}

/// A freshly saved word: examples and the picture at once. The examples are an API call, so
/// they don't compete with Codex for the server's CPU, and a rate-limited one doesn't hold
/// up the picture.
pub fn start_new_word(state: &AppState, id: i64) -> AppResult<()> {
    let claimed = state.db.conn().execute(
        "UPDATE words SET examples_status = 'pending', examples_error = NULL, image_status = 'pending' WHERE id = ?1",
        [id],
    )?;
    if claimed == 1 {
        spawn_examples(state, id);
        spawn_image(state, id);
    }
    Ok(())
}

/// Restarts jobs that were interrupted by a shutdown and removes leftover files.
pub fn resume_pending(state: &AppState) -> Result<()> {
    let (examples, pictures) = {
        let conn = state.db.conn();
        let ids = |sql: &str| -> Result<Vec<i64>> {
            let mut stmt = conn.prepare(sql)?;
            let rows = stmt.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
            Ok(rows)
        };
        (
            ids("SELECT id FROM words WHERE examples_status = 'pending'")?,
            ids("SELECT id FROM words WHERE image_status = 'pending'")?,
        )
    };
    for id in examples {
        tracing::info!("resuming examples for word {id}");
        spawn_examples(state, id);
    }
    for id in pictures {
        tracing::info!("resuming image for word {id}");
        spawn_image(state, id);
    }
    if let Err(e) = remove_orphan_images(state) {
        tracing::warn!("orphan image cleanup failed: {e:#}");
    }
    Ok(())
}

/// Matches the row only if the word, its grammar and who chose the class are as the job read
/// them (parameters ?3 to ?7), so a result for an older version of the word is never saved.
const UNCHANGED: &str = "cs = ?3 AND de = ?4 AND es = ?5 AND grammar IS ?6 AND category_chosen = ?7";

/// The grammar and terms to store. A class a person chose wins over the model's.
fn classify(w: &WordTexts, mut a: grammar::Answer) -> Classified {
    a.category = w.classification.chosen().unwrap_or(a.category);
    let (de, es) = w.shown();
    grammar::build(a, &de, &es)
}

/// Deletes stored pictures no word points to (left by a crash between writing the file and
/// saving the row). Recent files are kept in case a job is about to save them.
fn remove_orphan_images(state: &AppState) -> Result<()> {
    // The binding keeps `stmt` alive until the rows are collected.
    #[allow(clippy::let_and_return)]
    let referenced: HashSet<String> = {
        let conn = state.db.conn();
        let mut stmt = conn.prepare("SELECT image_file FROM words WHERE image_file IS NOT NULL")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<_, _>>()?;
        rows
    };
    let dir = images::images_dir(&state.cfg.data_dir);
    let Ok(entries) = std::fs::read_dir(&dir) else { return Ok(()) };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > Duration::from_secs(600));
        if old && !referenced.contains(&name) {
            tracing::info!("removing orphan image {name}");
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(())
}

struct WordTexts {
    classification: Classification,
    /// The `grammar` column exactly as read, so the job can tell whether it changed since.
    grammar_column: Option<String>,
    cs: String,
    /// As stored: nouns of known gender without their article.
    de: String,
    es: String,
    image_prompt: String,
    image_instructions: String,
    image_file: Option<String>,
}

impl WordTexts {
    /// The terms as people see them, with their articles.
    fn shown(&self) -> (String, String) {
        let g = self.classification.grammar();
        (grammar::display(g, Lang::De, &self.de), grammar::display(g, Lang::Es, &self.es))
    }

    /// The `grammar` and `category_chosen` columns as read, for `UNCHANGED`.
    fn read_as(&self) -> (&Option<String>, bool) {
        (&self.grammar_column, self.classification.columns().1)
    }
}

/// `Ok(None)` means the word was deleted; a database error is a real error.
fn word_texts(state: &AppState, id: i64) -> Result<Option<WordTexts>> {
    state
        .db
        .conn()
        .query_row(
            "SELECT cs, de, es, image_prompt, image_instructions, image_file, grammar, category_chosen
             FROM words WHERE id = ?1",
            [id],
            |r| {
                Ok(WordTexts {
                    classification: Classification::from_columns(r.get(6)?, r.get(7)?),
                    grammar_column: r.get(6)?,
                    cs: r.get(0)?,
                    de: r.get(1)?,
                    es: r.get(2)?,
                    image_prompt: r.get(3)?,
                    image_instructions: r.get(4)?,
                    image_file: r.get(5)?,
                })
            },
        )
        .optional()
        .context("loading the word")
}

/// An edit while the job runs can't start a second job, so the job itself starts over when the
/// word changed under it. After a few rounds it gives up and the word shows "failed".
async fn run_examples(state: AppState, id: i64) -> Result<()> {
    const ROUNDS: usize = 3;
    let started = std::time::Instant::now();
    for _ in 0..ROUNDS {
        let Some(w) = word_texts(&state, id)? else { return Ok(()) };
        let (de, es) = w.shown();
        let e = state.ai.enrich(&w.cs, &de, &es, w.classification.chosen()).await?;
        let distractors = Distractors { cs: e.distractors_cs, de: e.distractors_de, es: e.distractors_es };
        let c = classify(&w, e.grammar);
        let (grammar_column, chosen) = w.read_as();
        let saved = state.db.conn().execute(
            &format!(
                "UPDATE words SET grammar = ?2, examples_de = ?8, examples_es = ?9, distractors = ?10,
                    examples_status = 'done', updated_at = ?11, de = ?12, es = ?13
                 WHERE id = ?1 AND {UNCHANGED}"
            ),
            (
                id,
                &c.grammar,
                &w.cs,
                &w.de,
                &w.es,
                grammar_column,
                chosen,
                serde_json::to_string(&e.examples_de)?,
                serde_json::to_string(&e.examples_es)?,
                serde_json::to_string(&distractors)?,
                db::now(),
                &c.de,
                &c.es,
            ),
        )?;
        if saved == 1 {
            tracing::info!("examples for word {id} ready in {:.1}s", started.elapsed().as_secs_f32());
            return Ok(());
        }
        tracing::info!("word {id} changed while its examples were written; starting over");
    }
    bail!("the word kept changing during {ROUNDS} rounds")
}

async fn run_image(state: AppState, id: i64) -> Result<()> {
    // One drawing at a time: each is a heavy request on the subscription.
    let _permit = state.image_slots.acquire().await?;
    let Some(w) = word_texts(&state, id)? else { return Ok(()) };
    let started = std::time::Instant::now();
    let (de, es) = w.shown();
    let subject = images::subject(&w.image_prompt, &w.cs, &de, &es);
    let file = images::generate(&state.cfg.images, &state.cfg.data_dir, id, &subject, &w.image_instructions).await?;
    // Re-read the old file now: it may have changed while we were drawing.
    let old = match word_texts(&state, id) {
        Ok(Some(w)) => w.image_file,
        Ok(None) => {
            // The word was deleted meanwhile.
            images::remove(&state.cfg.data_dir, &file).await;
            return Ok(());
        }
        Err(e) => {
            images::remove(&state.cfg.data_dir, &file).await;
            return Err(e);
        }
    };
    let updated = state.db.conn().execute(
        "UPDATE words SET image_file = ?2, image_status = 'done', updated_at = ?3 WHERE id = ?1",
        (id, &file, db::now()),
    );
    match updated {
        Ok(1) => {
            if let Some(old) = old {
                images::remove(&state.cfg.data_dir, &old).await;
            }
            tracing::info!("image for word {id} ready in {:.0}s", started.elapsed().as_secs_f32());
            Ok(())
        }
        Ok(_) => {
            images::remove(&state.cfg.data_dir, &file).await;
            Ok(())
        }
        Err(e) => {
            images::remove(&state.cfg.data_dir, &file).await;
            Err(e.into())
        }
    }
}
