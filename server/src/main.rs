mod ai;
mod auth;
mod config;
mod db;
mod error;
mod grammar;
mod images;
mod jobs;
mod quiz;
mod stats;
mod words;

use std::sync::Arc;

use anyhow::Context;
use axum::{
    body::Body,
    extract::{Request, State},
    http::{header, HeaderValue, Method, StatusCode, Uri},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use chrono::NaiveDate;
use rust_embed::RustEmbed;
use serde::Serialize;
use tower_http::{services::ServeDir, trace::TraceLayer};

use crate::{
    auth::CurrentUser,
    config::{Config, Lang},
    error::AppResult,
};

#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
    pub db: db::Db,
    pub http: reqwest::Client,
    pub ai: ai::Ai,
    /// Limits illustration jobs to one at a time.
    pub image_slots: Arc<tokio::sync::Semaphore>,
}

/// Hour (Prague wall clock) at which a new day starts. A quiz played before 2:00 still counts for the day before.
pub const DAY_START_HOUR: i64 = 2;

/// Today's date in Prague, where both users live. The day turns over at `DAY_START_HOUR`, not midnight.
pub fn today() -> NaiveDate {
    day_of(chrono::Utc::now().with_timezone(&chrono_tz::Europe::Prague).naive_local())
}

/// The day a Prague wall-clock time belongs to.
fn day_of(local: chrono::NaiveDateTime) -> NaiveDate {
    (local - chrono::Duration::hours(DAY_START_HOUR)).date()
}

#[derive(RustEmbed)]
#[folder = "../web/dist"]
struct Assets;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "slovo_dne=info,tower_http=info".into()),
        )
        .init();

    let cfg = Config::from_env()?;
    std::fs::create_dir_all(&cfg.data_dir)
        .with_context(|| format!("cannot create {}", cfg.data_dir.display()))?;
    let db = db::Db::open(&cfg.data_dir.join("slovo.db"))?;
    // Both users exist from the start, so stats and the partner's quiz status show before their first login.
    for u in &cfg.allowed {
        db.conn().execute(
            "INSERT INTO users (email, name, learning) VALUES (?1, ?2, ?3)
             ON CONFLICT(email) DO UPDATE SET name = excluded.name, learning = excluded.learning",
            (&u.email, &u.name, u.learning.code()),
        )?;
    }
    remove_stale_users(&db, &cfg)?;
    let http = reqwest::Client::builder()
        .user_agent("slovo-dne/1.0")
        .timeout(std::time::Duration::from_secs(30))
        .build()?;
    let ai = ai::Ai::new(cfg.ai.clone(), http.clone(), cfg.data_dir.join("ai-workdir"));
    tracing::info!("images: {:?}", cfg.images);
    tracing::info!("AI backend: {:?}", match &cfg.ai {
        config::AiBackend::Cli { model, token, .. } => {
            format!("cli ({model}, token {})", if token.is_some() { "set" } else { "from CLI login" })
        }
        config::AiBackend::Api { model, .. } => format!("api ({model})"),
        config::AiBackend::Mock => "mock".into(),
    });
    let images_dir = images::images_dir(&cfg.data_dir);
    std::fs::create_dir_all(&images_dir)?;
    let bind = cfg.bind.clone();
    let state = AppState {
        cfg: Arc::new(cfg),
        db,
        http,
        ai,
        image_slots: Arc::new(tokio::sync::Semaphore::new(1)),
    };
    jobs::resume_pending(&state)?;

    let api = Router::new()
        .route("/api/me", get(me))
        .merge(words::routes())
        .merge(quiz::routes())
        .merge(stats::routes())
        .route_layer(middleware::from_fn(require_json_for_writes));

    let app = Router::new()
        .merge(api)
        .merge(auth::routes())
        .nest_service("/images", ServeDir::new(images_dir))
        .route("/healthz", get(|| async { "ok" }))
        .fallback(static_file)
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(&bind).await?;
    tracing::info!("listening on {bind}");
    axum::serve(listener, app).with_graceful_shutdown(shutdown()).await?;
    Ok(())
}

/// After an email in ALLOWED_USERS changes, the old address would linger as a second user and
/// show up twice in stats. Drop such users when they have no data; keep (and warn about) any
/// that do, so nothing is ever lost silently.
fn remove_stale_users(db: &db::Db, cfg: &Config) -> anyhow::Result<()> {
    let allowed: Vec<String> = cfg.allowed.iter().map(|u| u.email.clone()).collect();
    let conn = db.conn();
    let mut stmt = conn.prepare(
        "SELECT id, name,
            EXISTS(SELECT 1 FROM quiz_attempts a WHERE a.user_id = users.id)
            OR EXISTS(SELECT 1 FROM words w WHERE w.created_by = users.id)
         FROM users WHERE email NOT IN (SELECT value FROM json_each(?1))",
    )?;
    let stale: Vec<(i64, String, bool)> = stmt
        .query_map([serde_json::to_string(&allowed)?], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (id, name, has_data) in stale {
        if has_data {
            tracing::warn!("user {name} (id {id}) is no longer in ALLOWED_USERS but has data; keeping it");
        } else {
            conn.execute("DELETE FROM users WHERE id = ?1", [id])?;
            tracing::info!("removed user {name} (id {id}): no longer in ALLOWED_USERS");
        }
    }
    Ok(())
}

async fn shutdown() {
    let _ = tokio::signal::ctrl_c().await;
}

/// CSRF guard: browsers can't send a cross-site `application/json` POST without a CORS preflight,
/// which we never allow. Combined with SameSite=Lax cookies this blocks forged writes.
async fn require_json_for_writes(req: Request, next: Next) -> Response {
    if req.method() != Method::GET && req.method() != Method::HEAD {
        let is_json = req
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("application/json"));
        if !is_json {
            return (StatusCode::UNSUPPORTED_MEDIA_TYPE, "expected application/json").into_response();
        }
    }
    next.run(req).await
}

#[derive(Serialize)]
struct Partner {
    name: String,
    learning: Lang,
}

#[derive(Serialize)]
struct Me {
    #[serde(flatten)]
    user: CurrentUser,
    partners: Vec<Partner>,
    start_date: Option<String>,
    today: String,
}

async fn me(user: CurrentUser, State(state): State<AppState>) -> AppResult<Json<Me>> {
    let partners = state
        .cfg
        .allowed
        .iter()
        .filter(|a| !a.email.eq_ignore_ascii_case(&user.email))
        .map(|a| Partner { name: a.name.clone(), learning: a.learning })
        .collect();
    Ok(Json(Me {
        user,
        partners,
        start_date: state.cfg.start_date.map(|d| d.to_string()),
        today: today().to_string(),
    }))
}

/// Serves the embedded SPA. Unknown paths get index.html so client-side routes work on reload.
async fn static_file(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") || path.starts_with("auth/") {
        return StatusCode::NOT_FOUND.into_response();
    }
    if let Some(file) = Assets::get(path).filter(|_| !path.is_empty()) {
        let mime = mime_guess::from_path(path).first_or_octet_stream();
        let cache = if path.starts_with("assets/") {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        };
        return Response::builder()
            .header(header::CONTENT_TYPE, HeaderValue::from_str(mime.as_ref()).unwrap())
            .header(header::CACHE_CONTROL, cache)
            .body(Body::from(file.data.into_owned()))
            .unwrap();
    }
    match Assets::get("index.html") {
        Some(index) => Response::builder()
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .header(header::CACHE_CONTROL, "no-cache")
            .body(Body::from(index.data.into_owned()))
            .unwrap(),
        None => (StatusCode::NOT_FOUND, "frontend not built (run `mise run build:web`)").into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: u32, h: u32, m: u32) -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap().and_hms_opt(h, m, 0).unwrap()
    }

    #[test]
    fn day_turns_over_at_two() {
        let d = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        assert_eq!(day_of(at(6, 0, 28)), d(5), "just after midnight still counts for yesterday");
        assert_eq!(day_of(at(6, 1, 59)), d(5));
        assert_eq!(day_of(at(6, 2, 0)), d(6));
        assert_eq!(day_of(at(5, 23, 59)), d(5));
        assert_eq!(day_of(at(6, 12, 0)), d(6));
    }
}
