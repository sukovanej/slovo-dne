//! Background generation of example sentences (Haiku) and illustrations (Codex).
//!
//! Each job claims its word by flipping the status column to 'pending', so a double click or a
//! second user never starts the same job twice. Jobs left 'pending' by a restart are resumed.

use anyhow::Result;

use crate::{db, error::AppResult, images, words::Distractors, AppState};

/// Claims the word and starts generating examples. Returns false if a job is already running.
pub fn start_examples(state: &AppState, id: i64) -> AppResult<bool> {
    let claimed = state.db.conn().execute(
        "UPDATE words SET examples_status = 'pending' WHERE id = ?1 AND examples_status != 'pending'",
        [id],
    )? == 1;
    if claimed {
        tokio::spawn(run_examples(state.clone(), id));
    }
    Ok(claimed)
}

/// Claims the word and starts drawing a new illustration. Returns false if one is already running.
pub fn start_image(state: &AppState, id: i64) -> AppResult<bool> {
    let claimed = state.db.conn().execute(
        "UPDATE words SET image_status = 'pending' WHERE id = ?1 AND image_status != 'pending'",
        [id],
    )? == 1;
    if claimed {
        tokio::spawn(run_image(state.clone(), id));
    }
    Ok(claimed)
}

/// A freshly saved word: examples first, then the picture. Running both CLIs at once on a
/// small server makes each of them several times slower, so they take turns.
pub fn start_new_word(state: &AppState, id: i64) -> AppResult<()> {
    let claimed = state.db.conn().execute(
        "UPDATE words SET examples_status = 'pending', image_status = 'pending' WHERE id = ?1",
        [id],
    )?;
    if claimed == 1 {
        let state = state.clone();
        tokio::spawn(async move {
            run_examples(state.clone(), id).await;
            run_image(state, id).await;
        });
    }
    Ok(())
}

/// Restarts jobs that were interrupted by a shutdown.
pub fn resume_pending(state: &AppState) -> Result<()> {
    let conn = state.db.conn();
    let ids = |sql: &str| -> Result<Vec<i64>> {
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
        Ok(rows)
    };
    for id in ids("SELECT id FROM words WHERE examples_status = 'pending'")? {
        tracing::info!("resuming examples for word {id}");
        tokio::spawn(run_examples(state.clone(), id));
    }
    for id in ids("SELECT id FROM words WHERE image_status = 'pending'")? {
        tracing::info!("resuming image for word {id}");
        tokio::spawn(run_image(state.clone(), id));
    }
    Ok(())
}

fn word_texts(state: &AppState, id: i64) -> Option<(String, String, String, String, Option<String>)> {
    state
        .db
        .conn()
        .query_row(
            "SELECT cs, de, es, image_prompt, image_file FROM words WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .ok()
}

async fn run_examples(state: AppState, id: i64) {
    let Some((cs, de, es, _, _)) = word_texts(&state, id) else { return };
    let started = std::time::Instant::now();
    let result = state.ai.enrich(&cs, &de, &es).await;
    let saved = match result {
        Ok(e) => {
            let distractors = Distractors { cs: e.distractors_cs, de: e.distractors_de, es: e.distractors_es };
            (|| -> AppResult<()> {
                state.db.conn().execute(
                    "UPDATE words SET examples_de = ?2, examples_es = ?3, distractors = ?4,
                        examples_status = 'done', updated_at = ?5 WHERE id = ?1",
                    (
                        id,
                        serde_json::to_string(&e.examples_de)?,
                        serde_json::to_string(&e.examples_es)?,
                        serde_json::to_string(&distractors)?,
                        db::now(),
                    ),
                )?;
                Ok(())
            })()
            .map_err(|e| anyhow::anyhow!("{e}"))
        }
        Err(e) => Err(e),
    };
    match saved {
        Ok(()) => tracing::info!("examples for word {id} ready in {:.1}s", started.elapsed().as_secs_f32()),
        Err(e) => {
            tracing::error!("examples for word {id} failed: {e:#}");
            let _ = state
                .db
                .conn()
                .execute("UPDATE words SET examples_status = 'failed' WHERE id = ?1", [id]);
        }
    }
}

async fn run_image(state: AppState, id: i64) {
    // One drawing at a time: each is a heavy request on the subscription.
    let Ok(_permit) = state.image_slots.acquire().await else { return };
    let Some((cs, de, es, prompt, _)) = word_texts(&state, id) else { return };
    let started = std::time::Instant::now();
    let subject = images::subject(&prompt, &cs, &de, &es);
    match images::generate(&state.cfg.images, &state.cfg.data_dir, id, &subject).await {
        Ok(file) => {
            // Re-read the old file now: it may have changed while we were drawing.
            let old = word_texts(&state, id).and_then(|w| w.4);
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
                }
                // The word was deleted meanwhile.
                _ => images::remove(&state.cfg.data_dir, &file).await,
            }
        }
        Err(e) => {
            tracing::error!("image for word {id} failed: {e:#}");
            let _ = state
                .db
                .conn()
                .execute("UPDATE words SET image_status = 'failed' WHERE id = ?1", [id]);
        }
    }
}
