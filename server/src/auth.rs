use axum::{
    extract::{FromRequestParts, Query, State},
    http::request::Parts,
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
    Json, Router,
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use rand::RngExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    config::Lang,
    db,
    error::{AppError, AppResult},
    AppState,
};

const SESSION_COOKIE: &str = "sid";
const STATE_COOKIE: &str = "oauth_state";
const SESSION_DAYS: i64 = 90;

#[derive(Clone, Debug, Serialize)]
pub struct CurrentUser {
    pub id: i64,
    pub email: String,
    pub name: String,
    pub picture: Option<String>,
    pub learning: Lang,
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let jar = CookieJar::from_headers(&parts.headers);
        let token = jar.get(SESSION_COOKIE).ok_or(AppError::Unauthorized)?.value();
        let conn = state.db.conn();
        let user = conn.query_row(
            "SELECT u.id, u.email, u.name, u.picture, u.learning
             FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = ?1 AND s.expires_at > ?2",
            (hash_token(token), db::now()),
            |r| {
                Ok(CurrentUser {
                    id: r.get(0)?,
                    email: r.get(1)?,
                    name: r.get(2)?,
                    picture: r.get(3)?,
                    learning: Lang::parse(&r.get::<_, String>(4)?).unwrap_or(Lang::De),
                })
            },
        );
        match user {
            Ok(u) => Ok(u),
            Err(rusqlite::Error::QueryReturnedNoRows) => Err(AppError::Unauthorized),
            Err(e) => Err(e.into()),
        }
    }
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/auth/login", get(login))
        .route("/auth/callback", get(callback))
        .route("/auth/logout", post(logout))
        .route("/auth/dev", get(dev_login))
}

fn random_token() -> String {
    let bytes: [u8; 32] = rand::rng().random();
    hex::encode(bytes)
}

fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

fn redirect_uri(state: &AppState) -> String {
    format!("{}/auth/callback", state.cfg.public_url)
}

async fn login(State(state): State<AppState>, jar: CookieJar) -> AppResult<Response> {
    if state.cfg.google_client_id.is_empty() {
        return Err(AppError::BadRequest("Google login is not configured (GOOGLE_CLIENT_ID).".into()));
    }
    let csrf = random_token();
    let url = url_with_query(
        "https://accounts.google.com/o/oauth2/v2/auth",
        &[
            ("client_id", state.cfg.google_client_id.as_str()),
            ("redirect_uri", &redirect_uri(&state)),
            ("response_type", "code"),
            ("scope", "openid email profile"),
            ("state", &csrf),
            ("prompt", "select_account"),
        ],
    );
    let cookie = Cookie::build((STATE_COOKIE, csrf))
        .path("/auth")
        .http_only(true)
        .secure(state.cfg.secure_cookies())
        .same_site(SameSite::Lax)
        .max_age(time_minutes(10))
        .build();
    Ok((jar.add(cookie), Redirect::to(&url)).into_response())
}

#[derive(Deserialize)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
}

#[derive(Deserialize)]
struct UserInfo {
    email: String,
    #[serde(default)]
    email_verified: bool,
    name: Option<String>,
    picture: Option<String>,
}

async fn callback(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(q): Query<CallbackQuery>,
) -> AppResult<Response> {
    let expected_state = jar.get(STATE_COOKIE).map(|c| c.value().to_string());
    let jar = jar.remove(Cookie::build(STATE_COOKIE).path("/auth"));
    if q.error.is_some() {
        return Ok((jar, Redirect::to("/login?error=cancelled")).into_response());
    }
    let (Some(code), Some(got_state)) = (q.code, q.state) else {
        return Err(AppError::BadRequest("missing code or state".into()));
    };
    if expected_state.as_deref() != Some(got_state.as_str()) {
        return Ok((jar, Redirect::to("/login?error=state")).into_response());
    }

    let token: TokenResponse = state
        .http
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("code", code.as_str()),
            ("client_id", &state.cfg.google_client_id),
            ("client_secret", &state.cfg.google_client_secret),
            ("redirect_uri", &redirect_uri(&state)),
            ("grant_type", "authorization_code"),
        ])
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| AppError::Internal(anyhow::anyhow!("token exchange failed: {e}")))?
        .json()
        .await
        .map_err(|e| AppError::Internal(e.into()))?;

    let info: UserInfo = state
        .http
        .get("https://openidconnect.googleapis.com/v1/userinfo")
        .bearer_auth(&token.access_token)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| AppError::Internal(anyhow::anyhow!("userinfo failed: {e}")))?
        .json()
        .await
        .map_err(|e| AppError::Internal(e.into()))?;

    if !info.email_verified || state.cfg.allowed_user(&info.email).is_none() {
        tracing::warn!("login denied for {}", info.email);
        return Ok((jar, Redirect::to("/login?error=denied")).into_response());
    }
    let jar = start_session(&state, jar, &info.email, info.name, info.picture)?;
    Ok((jar, Redirect::to("/")).into_response())
}

#[derive(Deserialize)]
struct DevQuery {
    email: String,
}

/// Local development only: log in as an allowed user without Google.
async fn dev_login(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(q): Query<DevQuery>,
) -> AppResult<Response> {
    if !state.cfg.dev_login {
        return Err(AppError::NotFound("not found"));
    }
    if state.cfg.allowed_user(&q.email).is_none() {
        return Err(AppError::BadRequest("email not in ALLOWED_USERS".into()));
    }
    let jar = start_session(&state, jar, &q.email, None, None)?;
    Ok((jar, Redirect::to("/")).into_response())
}

fn start_session(
    state: &AppState,
    jar: CookieJar,
    email: &str,
    google_name: Option<String>,
    picture: Option<String>,
) -> AppResult<CookieJar> {
    let allowed = state
        .cfg
        .allowed_user(email)
        .ok_or_else(|| AppError::BadRequest("not allowed".into()))?;
    let name = if allowed.name.is_empty() {
        google_name.unwrap_or_else(|| allowed.email.clone())
    } else {
        allowed.name.clone()
    };
    let token = random_token();
    let expires = db::now() + SESSION_DAYS * 86_400;
    {
        let conn = state.db.conn();
        conn.execute(
            "INSERT INTO users (email, name, picture, learning) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(email) DO UPDATE SET name = excluded.name,
                picture = COALESCE(excluded.picture, users.picture), learning = excluded.learning",
            (&allowed.email, &name, &picture, allowed.learning.code()),
        )?;
        let user_id: i64 =
            conn.query_row("SELECT id FROM users WHERE email = ?1", [&allowed.email], |r| r.get(0))?;
        conn.execute("DELETE FROM sessions WHERE expires_at < ?1", [db::now()])?;
        conn.execute(
            "INSERT INTO sessions (token_hash, user_id, expires_at) VALUES (?1, ?2, ?3)",
            (hash_token(&token), user_id, expires),
        )?;
    }
    let cookie = Cookie::build((SESSION_COOKIE, token))
        .path("/")
        .http_only(true)
        .secure(state.cfg.secure_cookies())
        .same_site(SameSite::Lax)
        .max_age(time_minutes(SESSION_DAYS * 24 * 60))
        .build();
    Ok(jar.add(cookie))
}

async fn logout(State(state): State<AppState>, jar: CookieJar) -> AppResult<impl IntoResponse> {
    if let Some(c) = jar.get(SESSION_COOKIE) {
        state
            .db
            .conn()
            .execute("DELETE FROM sessions WHERE token_hash = ?1", [hash_token(c.value())])?;
    }
    Ok((jar.remove(Cookie::build(SESSION_COOKIE).path("/")), Json(serde_json::json!({ "ok": true }))))
}

fn time_minutes(m: i64) -> time::Duration {
    time::Duration::minutes(m)
}

fn url_with_query(base: &str, params: &[(&str, &str)]) -> String {
    let query: Vec<String> = params
        .iter()
        .map(|(k, v)| format!("{}={}", k, urlencode(v)))
        .collect();
    format!("{base}?{}", query.join("&"))
}

pub fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
