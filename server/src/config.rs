use std::{env, path::PathBuf};

use anyhow::{bail, Context, Result};
use genai::{adapter::AdapterKind, chat::ReasoningEffort};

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

#[derive(Clone)]
pub enum AiBackend {
    /// LLM APIs through genai, tried in order: each later one is the fallback for the ones before.
    Llm(Vec<Llm>),
    /// Canned data for local development.
    Mock,
}

/// One LLM API: Groq, OpenRouter, Gemini or Anthropic.
#[derive(Clone)]
pub struct Llm {
    pub provider: AdapterKind,
    /// The provider's own model id.
    pub model: String,
    pub key: String,
    pub reasoning: ReasoningEffort,
}

impl AiBackend {
    pub fn from_env() -> Result<Self> {
        Self::from_vars(|name| env::var(name).ok().filter(|v| !v.is_empty()))
    }

    /// AI_BACKEND names the providers in order, e.g. "gemini,groq" or "mock". AI_MODEL and
    /// AI_REASONING (none, low, medium, high) override the first provider's default model and
    /// effort, how hard the model thinks before answering.
    fn from_vars(var: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let names = var("AI_BACKEND").unwrap_or_else(|| "gemini,groq".into());
        if names == "mock" {
            return Ok(AiBackend::Mock);
        }
        let reasoning = match var("AI_REASONING").as_deref() {
            None => None,
            Some("none") => Some(ReasoningEffort::Zero),
            Some("low") => Some(ReasoningEffort::Low),
            Some("medium") => Some(ReasoningEffort::Medium),
            Some("high") => Some(ReasoningEffort::High),
            Some(other) => bail!("unknown AI_REASONING {other:?} (expected none, low, medium or high)"),
        };
        let mut chain = Vec::new();
        for (i, name) in names.split(',').map(str::trim).enumerate() {
            let (provider, key_var, model, default_reasoning) = match name {
                "groq" => (AdapterKind::Groq, "GROQ_API_KEY", "openai/gpt-oss-120b", ReasoningEffort::Low),
                // Free. Even at low effort it reasons past the token budget, and without reasoning
                // its answers were better than gpt-oss's.
                "openrouter" => (
                    AdapterKind::OpenRouter,
                    "OPENROUTER_API_KEY",
                    "nvidia/nemotron-3.5-super-vl:free",
                    ReasoningEffort::Zero,
                ),
                // Free tier, but Google may use free-tier prompts to improve its products. Flash-Lite
                // because gemini-3.8-flash was answering 503 "high demand" or hanging.
                "gemini" => (AdapterKind::Gemini, "GEMINI_API_KEY", "gemini-3.5-flash-lite", ReasoningEffort::Low),
                "anthropic" => (AdapterKind::Anthropic, "ANTHROPIC_API_KEY", "claude-haiku-5-5", ReasoningEffort::Low),
                other => bail!("unknown AI_BACKEND entry {other:?} (expected groq, openrouter, gemini or anthropic, or just mock)"),
            };
            let first = i == 0;
            chain.push(Llm {
                provider,
                model: var("AI_MODEL").filter(|_| first).unwrap_or_else(|| model.into()),
                key: var(key_var).with_context(|| format!("AI_BACKEND {name} needs {key_var}"))?,
                reasoning: reasoning.clone().filter(|_| first).unwrap_or(default_reasoning),
            });
        }
        Ok(AiBackend::Llm(chain))
    }
}

/// Leaves the API keys out of logs.
impl std::fmt::Debug for Llm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({}, reasoning {})", self.provider, self.model, self.reasoning)
    }
}

impl std::fmt::Debug for AiBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AiBackend::Llm(chain) => {
                let names: Vec<String> = chain.iter().map(|l| format!("{l:?}")).collect();
                write!(f, "{}", names.join(", falling back to "))
            }
            AiBackend::Mock => write!(f, "mock"),
        }
    }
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
        let ai = AiBackend::from_env()?;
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
#[path = "tests/config.rs"]
mod tests;
