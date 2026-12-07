//! Word suggestions and enrichment via Claude Haiku.
//!
//! Three backends: the Claude Code CLI (`claude -p`), the Messages API, or canned mock data.

use std::{path::PathBuf, time::Duration};

use anyhow::{anyhow, bail, Context, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::process::Command;

use crate::config::AiBackend;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Candidate {
    pub term: String,
    pub note: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Suggestions {
    pub de: Vec<Candidate>,
    pub es: Vec<Candidate>,
    /// One English sentence describing a scene that shows the meaning; the illustrator's brief.
    pub image_prompt: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Example {
    pub text: String,
    pub cs: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Enrichment {
    pub examples_de: Vec<Example>,
    pub examples_es: Vec<Example>,
    pub distractors_cs: Vec<String>,
    pub distractors_de: Vec<String>,
    pub distractors_es: Vec<String>,
}

#[derive(Clone)]
pub struct Ai {
    backend: AiBackend,
    http: reqwest::Client,
    workdir: PathBuf,
    /// One `claude` process at a time: on a small server two at once each run several times slower.
    cli_slots: std::sync::Arc<tokio::sync::Semaphore>,
}

const SYSTEM: &str = "You are a careful lexicographer helping a Czech couple learn German and Spanish. \
One of them learns German, the other Spanish, and both speak Czech natively. \
Always write German nouns with their definite article (der/die/das) and Spanish nouns with el/la, \
article first, as in \"der Schnupfen\" or \"el resfriado\", never \"Schnupfen (der)\". \
Use standard spelling with correct diacritics (ä ö ü ß, á é í ó ú ñ ü, and Czech diacritics). \
Prefer common, everyday usage. Every note or explanation you write is in Czech, never in German \
or Spanish, because the reader is Czech. Answer only with the requested JSON.";

impl Ai {
    pub fn new(backend: AiBackend, http: reqwest::Client, workdir: PathBuf) -> Self {
        Ai { backend, http, workdir, cli_slots: std::sync::Arc::new(tokio::sync::Semaphore::new(1)) }
    }

    pub async fn suggest(&self, cs: &str, hint: Option<&str>) -> Result<Suggestions> {
        if matches!(self.backend, AiBackend::Mock) {
            return Ok(mock_suggestions(cs));
        }
        let hint = hint
            .filter(|h| !h.trim().is_empty())
            .map(|h| format!("\nContext from the user (in Czech): \"{}\"", h.trim()))
            .unwrap_or_default();
        let prompt = format!(
            "Czech term: \"{cs}\"{hint}\n\n\
             Give up to 3 German and up to 3 Spanish translations, best first. \
             Put the article before nouns (\"der Schnupfen\", \"el resfriado\"). For each, add a short note (max 8 words) \
             saying when that option fits, e.g. register, region or nuance. \
             Write every note in Czech, also for the German and Spanish options, \
             e.g. \"hovorově, hlavně v Latinské Americe\". \
             If the term is a phrase or interjection, give natural equivalent phrases. \
             Also give image_prompt: one English sentence describing a simple, concrete scene that \
             makes the meaning obvious to an illustrator, even for abstract words (e.g. for \"deal\": \
             two people shaking hands over a table). No text or letters in the scene."
        );
        let shape = r#"{"de":[{"term":"der Schnupfen","note":"běžně, lehká rýma"}],"es":[{"term":"el resfriado","note":"běžně"}],"image_prompt":""}"#;
        let schema = json!({
            "type": "object",
            "properties": {
                "de": candidates_schema(),
                "es": candidates_schema(),
                "image_prompt": { "type": "string" },
            },
            "required": ["de", "es", "image_prompt"],
            "additionalProperties": false
        });
        let mut s: Suggestions = self.run(&prompt, shape, schema).await?;
        for c in s.de.iter_mut().chain(s.es.iter_mut()) {
            c.term = article_first(&c.term);
        }
        Ok(s)
    }

    pub async fn enrich(&self, cs: &str, de: &str, es: &str) -> Result<Enrichment> {
        if matches!(self.backend, AiBackend::Mock) {
            return Ok(mock_enrichment(cs, de, es));
        }
        let prompt = format!(
            "Word of the day. Czech: \"{cs}\". German: \"{de}\". Spanish: \"{es}\".\n\n\
             Produce:\n\
             - examples_de: exactly 3 natural German example sentences using \"{de}\", simple A2-B1 level, \
               each with its Czech translation in `cs`.\n\
             - examples_es: exactly 3 natural Spanish example sentences using \"{es}\", same rules.\n\
             - distractors_cs, distractors_de, distractors_es: exactly 4 wrong answers each for a \
               multiple-choice quiz, in that language. They must be real words of the same word class, \
               plausible but clearly different in meaning (not synonyms). Nouns keep their article."
        );
        let shape = r#"{"examples_de":[{"text":"","cs":""}],"examples_es":[{"text":"","cs":""}],"distractors_cs":[""],"distractors_de":[""],"distractors_es":[""]}"#;
        let examples = json!({
            "type": "array",
            "items": {
                "type": "object",
                "properties": { "text": { "type": "string" }, "cs": { "type": "string" } },
                "required": ["text", "cs"],
                "additionalProperties": false
            }
        });
        let strings = json!({ "type": "array", "items": { "type": "string" } });
        let schema = json!({
            "type": "object",
            "properties": {
                "examples_de": examples,
                "examples_es": examples,
                "distractors_cs": strings,
                "distractors_de": strings,
                "distractors_es": strings
            },
            "required": ["examples_de", "examples_es", "distractors_cs",
                         "distractors_de", "distractors_es"],
            "additionalProperties": false
        });
        let mut e: Enrichment = self.run(&prompt, shape, schema).await?;
        for d in e.distractors_de.iter_mut().chain(e.distractors_es.iter_mut()) {
            *d = article_first(d);
        }
        Ok(e)
    }

    /// `shape` is a compact JSON example of the expected answer; `schema` is the strict version.
    async fn run<T: DeserializeOwned>(&self, prompt: &str, shape: &str, schema: Value) -> Result<T> {
        let decode = |value: Value| -> Result<T> {
            serde_json::from_value(value.clone())
                .with_context(|| format!("AI output did not match the schema: {value}"))
        };
        match &self.backend {
            AiBackend::Cli { bin, model, token } => {
                // Plain JSON first: one model request. `--json-schema` makes the CLI do a second
                // round trip, so it is only the fallback when the plain answer doesn't parse.
                let plain = format!("{prompt}\n\nReply with only a JSON object of this shape, no code fence: {shape}");
                let first = self.run_cli(bin, model, token.as_deref(), &plain, None).await.and_then(decode);
                match first {
                    Ok(v) => Ok(v),
                    Err(e) => {
                        tracing::warn!("plain JSON answer unusable, retrying with schema: {e:#}");
                        decode(self.run_cli(bin, model, token.as_deref(), prompt, Some(&schema)).await?)
                    }
                }
            }
            AiBackend::Api { key, model } => decode(self.run_api(key, model, prompt, &schema).await?),
            AiBackend::Mock => bail!("mock backend has no generic run"),
        }
    }

    async fn run_cli(
        &self,
        bin: &str,
        model: &str,
        token: Option<&str>,
        prompt: &str,
        schema: Option<&Value>,
    ) -> Result<Value> {
        let _slot = self.cli_slots.acquire().await?;
        tokio::fs::create_dir_all(&self.workdir).await.ok();
        let mut cmd = Command::new(bin);
        if let Some(t) = token {
            cmd.env("CLAUDE_CODE_OAUTH_TOKEN", t);
        }
        // Skip update checks, telemetry and other startup traffic: on a 1-vCPU server this
        // halves the time before the CLI even sends the request (about 20 s down to 10 s).
        cmd.env("DISABLE_AUTOUPDATER", "1")
            .env("DISABLE_TELEMETRY", "1")
            .env("DISABLE_ERROR_REPORTING", "1")
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
        if let Some(schema) = schema {
            cmd.args(["--json-schema", &schema.to_string()]);
        }
        let child = cmd
            .current_dir(&self.workdir)
            .arg("-p")
            .arg(prompt)
            .args(["--model", model])
            // Thinking roughly doubles latency here and adds nothing for short structured output.
            .args(["--effort", "low"])
            .args(["--output-format", "json"])
            // Our own short system prompt replaces Claude Code's; no tools, settings, CLAUDE.md
            // or dynamic sections (date, cwd, git status) are sent. About 650 input tokens per call.
            .args(["--system-prompt", SYSTEM])
            .args(["--tools", ""])
            .args(["--setting-sources", ""])
            .arg("--exclude-dynamic-system-prompt-sections")
            .arg("--no-session-persistence")
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output();
        let out = tokio::time::timeout(Duration::from_secs(120), child)
            .await
            .map_err(|_| anyhow!("claude CLI timed out"))?
            .with_context(|| format!("could not start {bin}"))?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let parsed: CliResult = serde_json::from_str(stdout.trim()).with_context(|| {
            format!(
                "unexpected claude CLI output (exit {}): {} {}",
                out.status,
                truncate(&stdout, 500),
                truncate(&String::from_utf8_lossy(&out.stderr), 500)
            )
        })?;
        if parsed.is_error {
            bail!("claude CLI error: {}", parsed.result.unwrap_or_default());
        }
        if let Some(v) = parsed.structured_output.filter(|v| !v.is_null()) {
            return Ok(v);
        }
        parse_json_text(parsed.result.as_deref().unwrap_or_default())
    }

    async fn run_api(&self, key: &str, model: &str, prompt: &str, schema: &Value) -> Result<Value> {
        let body = json!({
            "model": model,
            "max_tokens": 8000,
            "system": SYSTEM,
            "messages": [{ "role": "user", "content": prompt }],
            "output_config": {
                "effort": "low",
                "format": { "type": "json_schema", "schema": schema }
            }
        });
        let resp: Value = self
            .http
            .post("https://api.anthropic.com/v1/messages")
            .header("x-api-key", key)
            .header("anthropic-version", "2026-10-21")
            .json(&body)
            .timeout(Duration::from_secs(120))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        if resp["stop_reason"] == "refusal" {
            bail!("model refused the request");
        }
        let text: String = resp["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect();
        parse_json_text(&text)
    }
}

#[derive(Deserialize)]
struct CliResult {
    #[serde(default)]
    is_error: bool,
    result: Option<String>,
    structured_output: Option<Value>,
}

fn candidates_schema() -> Value {
    json!({
        "type": "array",
        "items": {
            "type": "object",
            "properties": {
                "term": { "type": "string" },
                "note": { "type": "string", "description": "Short note in Czech, never German or Spanish" }
            },
            "required": ["term", "note"],
            "additionalProperties": false
        }
    })
}

/// Moves a trailing article to the front: "Schnupfen (der)" -> "der Schnupfen".
fn article_first(term: &str) -> String {
    const ARTICLES: &[&str] = &["der", "die", "das", "el", "la", "los", "las"];
    let t = term.trim();
    if let Some((word, rest)) = t.rsplit_once(" (")
        && let Some(article) = rest.strip_suffix(')')
        && ARTICLES.contains(&article.trim())
    {
        return format!("{} {}", article.trim(), word.trim());
    }
    t.to_string()
}

/// Accepts plain JSON or JSON wrapped in a ```json fence.
fn parse_json_text(text: &str) -> Result<Value> {
    let t = text.trim();
    let t = t
        .strip_prefix("```json")
        .or_else(|| t.strip_prefix("```"))
        .map(|s| s.trim_end().trim_end_matches("```"))
        .unwrap_or(t);
    serde_json::from_str(t.trim()).with_context(|| format!("AI did not return JSON: {}", truncate(t, 300)))
}

fn truncate(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn mock_suggestions(cs: &str) -> Suggestions {
    Suggestions {
        de: vec![
            Candidate { term: format!("das {cs}-de"), note: "nejběžnější".into() },
            Candidate { term: format!("der {cs}-de2"), note: "hovorově".into() },
        ],
        es: vec![
            Candidate { term: format!("el {cs}-es"), note: "nejběžnější".into() },
            Candidate { term: format!("la {cs}-es2"), note: "v Latinské Americe".into() },
        ],
        image_prompt: "a breakfast table with coffee and a croissant".into(),
    }
}

fn mock_enrichment(cs: &str, de: &str, es: &str) -> Enrichment {
    let ex = |w: &str, lang: &str| {
        (1..=3)
            .map(|i| Example {
                text: format!("Beispiel {i} ({lang}) mit {w}."),
                cs: format!("Příklad {i} se slovem {cs}."),
            })
            .collect()
    };
    Enrichment {
        examples_de: ex(de, "de"),
        examples_es: ex(es, "es"),
        distractors_cs: vec!["stůl".into(), "okno".into(), "pes".into(), "voda".into()],
        distractors_de: vec!["der Tisch".into(), "das Fenster".into(), "der Hund".into(), "das Wasser".into()],
        distractors_es: vec!["la mesa".into(), "la ventana".into(), "el perro".into(), "el agua".into()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fenced_json() {
        let v = parse_json_text("```json\n{\"a\": 1}\n```").unwrap();
        assert_eq!(v["a"], 1);
        let v = parse_json_text(" {\"a\": 2} ").unwrap();
        assert_eq!(v["a"], 2);
    }

    #[test]
    fn moves_trailing_article_to_front() {
        assert_eq!(article_first("Schnupfen (der)"), "der Schnupfen");
        assert_eq!(article_first("resfriado (el)"), "el resfriado");
        assert_eq!(article_first("der Schnupfen"), "der Schnupfen");
        assert_eq!(article_first("Guten Tag (formell)"), "Guten Tag (formell)");
    }

    #[test]
    fn parses_cli_result_shape() {
        let r: CliResult = serde_json::from_str(
            r#"{"type":"result","is_error":false,"result":"","structured_output":{"de":[],"es":[]}}"#,
        )
        .unwrap();
        assert!(r.structured_output.is_some());
    }
}
