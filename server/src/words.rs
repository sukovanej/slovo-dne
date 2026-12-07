use axum::{
    extract::{Path, State},
    routing::{get, post},
    Json, Router,
};
use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{
    ai::Example,
    auth::CurrentUser,
    db,
    error::{AppError, AppResult},
    images, jobs, today, AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/words", get(list).post(create))
        .route("/api/words/{id}", get(detail).put(update).delete(remove))
        .route("/api/words/{id}/regenerate", post(regenerate))
        .route("/api/words/{id}/image/next", post(next_image))
        .route("/api/suggest", post(suggest))
        .route("/api/today", get(today_word))
}

#[derive(Serialize)]
pub struct WordSummary {
    id: i64,
    date: String,
    cs: String,
    de: String,
    es: String,
    image_url: Option<String>,
    image_status: String,
}

#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Distractors {
    #[serde(default)]
    pub cs: Vec<String>,
    #[serde(default)]
    pub de: Vec<String>,
    #[serde(default)]
    pub es: Vec<String>,
}

#[derive(Serialize)]
pub struct WordDetail {
    id: i64,
    date: String,
    cs: String,
    de: String,
    es: String,
    examples_de: Vec<Example>,
    examples_es: Vec<Example>,
    /// pending | done | failed
    examples_status: String,
    image_url: Option<String>,
    /// none | pending | done | failed
    image_status: String,
    /// What to draw. Empty means a scene built from the word itself.
    image_prompt: String,
    /// The extra wishes the last drawing was asked with.
    image_instructions: String,
    created_by: Option<String>,
}

fn image_url(file: Option<String>) -> Option<String> {
    file.map(|f| format!("/images/{f}"))
}

const SUMMARY_COLUMNS: &str = "id, date, cs, de, es, image_file, image_status";

fn summary(r: &rusqlite::Row) -> rusqlite::Result<WordSummary> {
    Ok(WordSummary {
        id: r.get(0)?,
        date: r.get(1)?,
        cs: r.get(2)?,
        de: r.get(3)?,
        es: r.get(4)?,
        image_url: image_url(r.get(5)?),
        image_status: r.get(6)?,
    })
}

pub fn load(conn: &Connection, id: i64) -> AppResult<WordDetail> {
    let row = conn
        .query_row(
            "SELECT w.id, w.date, w.cs, w.de, w.es, w.examples_de, w.examples_es, w.examples_status,
                    w.image_file, w.image_status, u.name, w.image_prompt, w.image_instructions
             FROM words w LEFT JOIN users u ON u.id = w.created_by WHERE w.id = ?1",
            [id],
            |r| {
                Ok((
                    WordDetail {
                        id: r.get(0)?,
                        date: r.get(1)?,
                        cs: r.get(2)?,
                        de: r.get(3)?,
                        es: r.get(4)?,
                        examples_de: vec![],
                        examples_es: vec![],
                        examples_status: r.get(7)?,
                        image_url: image_url(r.get(8)?),
                        image_status: r.get(9)?,
                        image_prompt: r.get(11)?,
                        image_instructions: r.get(12)?,
                        created_by: r.get(10)?,
                    },
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                ))
            },
        )
        .optional()?;
    let (mut w, ex_de, ex_es) = row.ok_or(AppError::NotFound("Slovo nenalezeno."))?;
    w.examples_de = serde_json::from_str(&ex_de)?;
    w.examples_es = serde_json::from_str(&ex_es)?;
    Ok(w)
}

async fn list(_user: CurrentUser, State(state): State<AppState>) -> AppResult<Json<Vec<WordSummary>>> {
    let conn = state.db.conn();
    let mut stmt = conn.prepare(&format!("SELECT {SUMMARY_COLUMNS} FROM words ORDER BY date DESC"))?;
    let rows = stmt.query_map([], summary)?.collect::<Result<Vec<_>, _>>()?;
    Ok(Json(rows))
}

#[derive(Serialize)]
struct TodayResponse {
    date: String,
    word: Option<WordSummary>,
}

async fn today_word(_user: CurrentUser, State(state): State<AppState>) -> AppResult<Json<TodayResponse>> {
    let date = today().to_string();
    let conn = state.db.conn();
    let word = conn
        .query_row(&format!("SELECT {SUMMARY_COLUMNS} FROM words WHERE date = ?1"), [&date], summary)
        .optional()?;
    Ok(Json(TodayResponse { date, word }))
}

async fn detail(
    _user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<Json<WordDetail>> {
    Ok(Json(load(&state.db.conn(), id)?))
}

#[derive(Deserialize)]
struct SuggestRequest {
    cs: String,
    hint: Option<String>,
}

async fn suggest(
    _user: CurrentUser,
    State(state): State<AppState>,
    Json(req): Json<SuggestRequest>,
) -> AppResult<Json<crate::ai::Suggestions>> {
    let cs = req.cs.trim();
    if cs.is_empty() || cs.chars().count() > 80 {
        return Err(AppError::BadRequest("Zadej české slovo (max 80 znaků).".into()));
    }
    let s = state.ai.suggest(cs, req.hint.as_deref()).await.map_err(|e| {
        tracing::error!("suggest failed: {e:#}");
        AppError::BadRequest("AI teď nefunguje. Napiš překlady ručně, nebo to zkus znovu.".into())
    })?;
    Ok(Json(s))
}

#[derive(Deserialize)]
struct CreateRequest {
    date: String,
    cs: String,
    de: String,
    es: String,
    /// From the suggestion step: the illustrator's brief.
    #[serde(default)]
    image_prompt: Option<String>,
}

fn clean(s: &str, field: &str) -> AppResult<String> {
    let t = s.trim();
    if t.is_empty() || t.chars().count() > 120 {
        return Err(AppError::BadRequest(format!("Pole {field} musí mít 1 až 120 znaků.")));
    }
    Ok(t.to_string())
}

const IMAGE_TEXT_MAX: usize = 600;

fn image_text(s: &str, field: &str) -> AppResult<String> {
    let t = s.trim();
    if t.chars().count() > IMAGE_TEXT_MAX {
        return Err(AppError::BadRequest(format!("{field} může mít nejvýš {IMAGE_TEXT_MAX} znaků.")));
    }
    Ok(t.to_string())
}

fn parse_date(s: &str) -> AppResult<NaiveDate> {
    let d = NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map_err(|_| AppError::BadRequest("Neplatné datum.".into()))?;
    if d > today() {
        return Err(AppError::BadRequest("Slovo nejde přidat do budoucnosti.".into()));
    }
    Ok(d)
}

fn date_conflict(e: rusqlite::Error) -> AppError {
    match e {
        rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::ConstraintViolation => {
            AppError::Conflict("Pro tento den už slovo existuje.".into())
        }
        other => other.into(),
    }
}

/// Saves the word right away; examples and the illustration are generated in the background.
async fn create(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(req): Json<CreateRequest>,
) -> AppResult<Json<WordDetail>> {
    let date = parse_date(&req.date)?.to_string();
    let (cs, de, es) = (clean(&req.cs, "čeština")?, clean(&req.de, "němčina")?, clean(&req.es, "španělština")?);
    let prompt = image_text(req.image_prompt.as_deref().unwrap_or_default(), "Popis obrázku")?;
    let id = {
        let conn = state.db.conn();
        let now = db::now();
        conn.execute(
            "INSERT INTO words (date, cs, de, es, image_prompt, created_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            (&date, &cs, &de, &es, &prompt, user.id, now),
        )
        .map_err(date_conflict)?;
        conn.last_insert_rowid()
    };
    jobs::start_new_word(&state, id)?;
    Ok(Json(load(&state.db.conn(), id)?))
}

#[derive(Deserialize)]
struct UpdateRequest {
    date: String,
    cs: String,
    de: String,
    es: String,
    /// Sent only when the user edited the sentences; absent means "leave them as they are".
    #[serde(default)]
    examples_de: Option<Vec<Example>>,
    #[serde(default)]
    examples_es: Option<Vec<Example>>,
}

/// Saves an edit. Examples are written only when the client sent them and the word itself
/// didn't change; a changed word gets fresh examples and quiz distractors in the background.
async fn update(
    _user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<UpdateRequest>,
) -> AppResult<Json<WordDetail>> {
    let date = parse_date(&req.date)?.to_string();
    let (cs, de, es) = (clean(&req.cs, "čeština")?, clean(&req.de, "němčina")?, clean(&req.es, "španělština")?);
    let tidy = |v: Vec<Example>| -> Vec<Example> {
        v.into_iter()
            .map(|e| Example { text: e.text.trim().into(), cs: e.cs.trim().into() })
            .filter(|e| !e.text.is_empty())
            .collect()
    };
    let word_changed = {
        let conn = state.db.conn();
        let (old_cs, old_de, old_es, examples_status): (String, String, String, String) = conn
            .query_row(
                "SELECT cs, de, es, examples_status FROM words WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?
            .ok_or(AppError::NotFound("Slovo nenalezeno."))?;
        let word_changed = (old_cs.as_str(), old_de.as_str(), old_es.as_str()) != (&cs, &de, &es);
        conn.execute(
            "UPDATE words SET date = ?2, cs = ?3, de = ?4, es = ?5, updated_at = ?6 WHERE id = ?1",
            (id, &date, &cs, &de, &es, db::now()),
        )
        .map_err(date_conflict)?;
        // A running job would overwrite hand edits a moment later, so only write them when idle.
        if !word_changed && examples_status != "pending" {
            if let Some(v) = req.examples_de {
                conn.execute("UPDATE words SET examples_de = ?2 WHERE id = ?1", (id, serde_json::to_string(&tidy(v))?))?;
            }
            if let Some(v) = req.examples_es {
                conn.execute("UPDATE words SET examples_es = ?2 WHERE id = ?1", (id, serde_json::to_string(&tidy(v))?))?;
            }
        }
        word_changed
    };
    if word_changed {
        jobs::start_examples(&state, id)?;
    }
    Ok(Json(load(&state.db.conn(), id)?))
}

async fn remove(
    _user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<Json<serde_json::Value>> {
    let file: Option<String> = {
        let conn = state.db.conn();
        let file = conn
            .query_row("SELECT image_file FROM words WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or(AppError::NotFound("Slovo nenalezeno."))?;
        conn.execute("DELETE FROM words WHERE id = ?1", [id])?;
        conn.execute("DELETE FROM quiz_answers WHERE word_id = ?1", [id])?;
        file
    };
    if let Some(f) = file {
        images::remove(&state.cfg.data_dir, &f).await;
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn regenerate(
    _user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<Json<WordDetail>> {
    load(&state.db.conn(), id)?;
    jobs::start_examples(&state, id)?;
    Ok(Json(load(&state.db.conn(), id)?))
}

#[derive(Deserialize, Default)]
struct NextImageRequest {
    /// Replaces the stored description of what to draw; absent leaves it as it is.
    #[serde(default)]
    prompt: Option<String>,
    /// Extra wishes for this drawing; absent or empty means none.
    #[serde(default)]
    instructions: Option<String>,
}

async fn next_image(
    _user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<NextImageRequest>,
) -> AppResult<Json<WordDetail>> {
    let instructions = image_text(req.instructions.as_deref().unwrap_or_default(), "Pokyny")?;
    let prompt = req.prompt.as_deref().map(|p| image_text(p, "Popis obrázku")).transpose()?;
    {
        let conn = state.db.conn();
        load(&conn, id)?;
        // A drawing in progress already read its texts; changing them now would mislabel it.
        conn.execute(
            "UPDATE words SET image_instructions = ?2, image_prompt = COALESCE(?3, image_prompt)
             WHERE id = ?1 AND image_status != 'pending'",
            (id, &instructions, &prompt),
        )?;
    }
    jobs::start_image(&state, id)?;
    Ok(Json(load(&state.db.conn(), id)?))
}
