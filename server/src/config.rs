use std::{env, path::PathBuf};

use anyhow::{bail, Context, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    De,
    Es,
}

impl Lang {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "de" => Some(Lang::De),
            "es" => Some(Lang::Es),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::De => "de",
            Lang::Es => "es",
        }
    }
}

#[derive(Clone, Debug)]
pub struct AllowedUser {
    pub email: String,
    pub learning: Lang,
    pub name: String,
}

#[derive(Clone, Debug)]
pub enum AiBackend {
    /// Shells out to the Claude Code CLI (`claude -p`). The token (from `claude setup-token`) is passed
    /// only to that subprocess as CLAUDE_CODE_OAUTH_TOKEN.
    Cli { bin: String, model: String, token: Option<String> },
    /// Calls the Messages API with ANTHROPIC_API_KEY.
    Api { key: String, model: String },
    /// Canned data for local development.
    Mock,
}

#[derive(Clone, Debug)]
pub enum ImageBackend {
    /// `codex exec` with the built-in image generation tool, on the ChatGPT login stored in `home`.
    Codex { bin: String, home: PathBuf },
    /// Placeholder pictures for local development.
    Mock,
    None,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub bind: String,
    pub public_url: String,
    pub data_dir: PathBuf,
    pub allowed: Vec<AllowedUser>,
    pub google_client_id: String,
    pub google_client_secret: String,
    pub images: ImageBackend,
    pub ai: AiBackend,
    pub dev_login: bool,
    /// First day of the word-a-day habit; every day since should have a word.
    pub start_date: Option<chrono::NaiveDate>,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let allowed = parse_allowed(&env::var("ALLOWED_USERS").context("ALLOWED_USERS is required")?)?;
        let ai = match env::var("AI_BACKEND").unwrap_or_else(|_| "cli".into()).as_str() {
            "cli" => AiBackend::Cli {
                bin: env::var("CLAUDE_BIN").unwrap_or_else(|_| "claude".into()),
                model: env::var("CLAUDE_MODEL").unwrap_or_else(|_| "haiku".into()),
                token: env::var("CLAUDE_TOKEN")
                    .or_else(|_| env::var("CLAUDE_CODE_OAUTH_TOKEN"))
                    .ok()
                    .filter(|t| !t.is_empty()),
            },
            "api" => AiBackend::Api {
                key: env::var("ANTHROPIC_API_KEY").context("AI_BACKEND=api needs ANTHROPIC_API_KEY")?,
                model: env::var("CLAUDE_MODEL").unwrap_or_else(|_| "claude-haiku-5-5".into()),
            },
            "mock" => AiBackend::Mock,
            other => bail!("unknown AI_BACKEND {other:?} (expected cli, api or mock)"),
        };
        Ok(Config {
            bind: env::var("BIND").unwrap_or_else(|_| "127.0.0.1:3000".into()),
            public_url: env::var("PUBLIC_URL")
                .context("PUBLIC_URL is required")?
                .trim_end_matches('/')
                .to_string(),
            data_dir: env::var("DATA_DIR").unwrap_or_else(|_| "./data".into()).into(),
            allowed,
            google_client_id: env::var("GOOGLE_CLIENT_ID").unwrap_or_default(),
            google_client_secret: env::var("GOOGLE_CLIENT_SECRET").unwrap_or_default(),
            images: match env::var("IMAGE_BACKEND").unwrap_or_else(|_| "codex".into()).as_str() {
                "codex" => ImageBackend::Codex {
                    bin: env::var("CODEX_BIN").unwrap_or_else(|_| "codex".into()),
                    home: env::var("CODEX_HOME")
                        .map(PathBuf::from)
                        .or_else(|_| env::var("HOME").map(|h| PathBuf::from(h).join(".codex")))
                        .context("CODEX_HOME or HOME must be set for IMAGE_BACKEND=codex")?,
                },
                "mock" => ImageBackend::Mock,
                "none" => ImageBackend::None,
                other => bail!("unknown IMAGE_BACKEND {other:?} (expected codex, mock or none)"),
            },
            ai,
            dev_login: env::var("DEV_LOGIN").is_ok_and(|v| v == "1"),
            start_date: match env::var("START_DATE") {
                Ok(s) if !s.trim().is_empty() => Some(
                    chrono::NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d")
                        .with_context(|| format!("START_DATE {s:?} must be YYYY-MM-DD"))?,
                ),
                _ => None,
            },
        })
    }

    pub fn secure_cookies(&self) -> bool {
        self.public_url.starts_with("https://")
    }

    pub fn allowed_user(&self, email: &str) -> Option<&AllowedUser> {
        self.allowed.iter().find(|u| u.email.eq_ignore_ascii_case(email))
    }
}

/// Format: `email:lang:Name,email:lang:Name`
fn parse_allowed(raw: &str) -> Result<Vec<AllowedUser>> {
    let mut out = Vec::new();
    for entry in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let mut parts = entry.splitn(3, ':');
        let (Some(email), Some(lang), Some(name)) = (parts.next(), parts.next(), parts.next()) else {
            bail!("ALLOWED_USERS entry {entry:?} must look like email:de:Name");
        };
        let Some(learning) = Lang::parse(lang) else {
            bail!("ALLOWED_USERS entry {entry:?}: language must be de or es");
        };
        out.push(AllowedUser {
            email: email.to_lowercase(),
            learning,
            name: name.to_string(),
        });
    }
    if out.is_empty() {
        bail!("ALLOWED_USERS is empty");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_allowed_users() {
        let users = parse_allowed("A@x.cz:de:Bob, b@y.cz:es:Alice").unwrap();
        assert_eq!(users.len(), 2);
        assert_eq!(users[0].email, "a@x.cz");
        assert_eq!(users[1].learning, Lang::Es);
        assert!(parse_allowed("a@x.cz:fr:X").is_err());
    }
}
