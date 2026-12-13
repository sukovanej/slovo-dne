//! Word suggestions and enrichment via Claude Haiku.
//!
//! Three backends: the Claude Code CLI (`claude -p`), the Messages API, or canned mock data.

use std::{path::PathBuf, time::Duration};

use anyhow::{anyhow, bail, Context, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::process::Command;

use crate::{
    config::AiBackend,
    grammar::{
        Answer as GrammarAnswer, Category, GermanCase, GermanGender, RawAgreement, RawComparison, RawConjugation,
        RawForms, SpanishGender, WordOrder,
    },
};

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
    /// The word class of the Czech term.
    pub category: Category,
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
    #[serde(flatten)]
    pub grammar: GrammarAnswer,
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
             two people shaking hands over a table). No text or letters in the scene. \
             Also give category, the word class of the Czech term: {CATEGORIES}"
        );
        let shape = r#"{"de":[{"term":"der Schnupfen","note":"běžně, lehká rýma"}],"es":[{"term":"el resfriado","note":"běžně"}],"image_prompt":"","category":"noun"}"#;
        let schema = json!({
            "type": "object",
            "properties": {
                "de": candidates_schema(),
                "es": candidates_schema(),
                "image_prompt": { "type": "string" },
                "category": enum_schema(&Category::ALL),
            },
            "required": ["de", "es", "image_prompt", "category"],
            "additionalProperties": false
        });
        let mut s: Suggestions = self.run(&prompt, shape, schema).await?;
        for c in s.de.iter_mut().chain(s.es.iter_mut()) {
            c.term = article_first(&c.term);
        }
        Ok(s)
    }

    /// Example sentences, quiz distractors and the word's grammar in one request.
    /// `category` is the word class the user chose; None lets the model decide.
    pub async fn enrich(&self, cs: &str, de: &str, es: &str, category: Option<Category>) -> Result<Enrichment> {
        if matches!(self.backend, AiBackend::Mock) {
            return Ok(mock_enrichment(cs, de, es, category));
        }
        let grammar = grammar_task(category);
        let prompt = format!(
            "Word of the day. Czech: \"{cs}\". German: \"{de}\". Spanish: \"{es}\".\n\n\
             Produce:\n\
             - examples_de: exactly 3 natural German example sentences using \"{de}\", simple A2-B1 level, \
               each with its Czech translation in `cs`.\n\
             - examples_es: exactly 3 natural Spanish example sentences using \"{es}\", same rules.\n\
             - distractors_cs, distractors_de, distractors_es: exactly 4 wrong answers each for a \
               multiple-choice quiz, in that language. They must be real words of the same word class, \
               plausible but clearly different in meaning (not synonyms). Nouns keep their article.\n\
             {grammar}"
        );
        let shape = serde_json::to_string(&example_enrichment()).expect("the example serializes");
        let mut e: Enrichment = self.run(&prompt, &shape, enrichment_schema()).await?;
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

/// A string that must be one of the variants' serialized names.
fn enum_schema<T: Serialize>(variants: &[T]) -> Value {
    json!({ "type": "string", "enum": variants })
}

fn nullable(schema: Value) -> Value {
    json!({ "anyOf": [schema, { "type": "null" }] })
}

/// An object with exactly these string fields.
fn strings_object(fields: &[&str]) -> Value {
    let properties: serde_json::Map<String, Value> =
        fields.iter().map(|f| (f.to_string(), json!({ "type": "string" }))).collect();
    json!({ "type": "object", "properties": properties, "required": fields, "additionalProperties": false })
}

/// How the prompts explain the word classes.
const CATEGORIES: &str = "\"noun\", \"verb\", \"adjective\", \"adverb\", \"pronoun\", \
    \"numeral\", \"preposition\", \"conjunction\", \"particle\", \"interjection\" (\"haló\", \"au\"), \
    or \"phrase\" for an expression of several words or a whole utterance (\"Platí!\", \
    \"dobrou chuť\"). A participle used as an adjective (\"připraven\", \"unavený\") is an adjective.";

/// The grammar part of a prompt, as a list item.
fn grammar_task(category: Option<Category>) -> String {
    let category = match category {
        Some(c) => format!("- category: the user chose the word class {}; return it unchanged.", json!(c)),
        None => format!("- category: the word class of the Czech term: {CATEGORIES}"),
    };
    format!(
        "{category}\n\
         - gender_de: for a noun, the gender of the German noun: \"masculine\", \"feminine\", \
           \"neuter\" or \"plural\" for nouns used only in the plural (\"die Leute\").\n\
         - gender_es: for a noun, the gender of the Spanish noun: \"masculine\", \"feminine\", \
           \"feminine_with_el\" for feminine nouns that take \"el\" in the singular because they start \
           with a stressed a (\"el agua\", \"el águila\"), or \"masculine_plural\" / \"feminine_plural\" \
           for nouns used only in the plural (\"los víveres\", \"las gafas\").\n\
         - For both genders: null for a noun used without an article, such as most names of \
           countries and cities, and for anything that is not a noun.\n\
         - conjugation_de, conjugation_es: for a verb, the conjugation of the German and of the Spanish verb. \
           Give three tenses: `present`, `past` (German Präteritum, Spanish pretérito indefinido) and \
           `perfect` (German Perfekt, Spanish pretérito perfecto, with the auxiliary that verb takes). \
           Each tense is an object with one form per person: first_singular, second_singular, \
           third_singular, first_plural, second_plural, third_plural, that is ich, du, er/sie/es, wir, \
           ihr, sie/Sie and yo, tú, él/ella/usted, nosotros, vosotros, ellos/ellas/ustedes. Leave out \
           the subject pronoun, but keep reflexive pronouns and separable prefixes where they belong \
           (\"freue mich\", \"stehe auf\", \"me levanto\", \"bin gegangen\", \"habe mich gefreut\", \"he ido\"). \
           null for anything that is not a verb.\n\
         - comparison_de: for an adjective, the German comparative and superlative, the superlative \
           with \"am\": {{\"comparative\": \"müder\", \"superlative\": \"am müdesten\"}}. null for an \
           adjective that can't be compared (\"tot\") and for anything that is not an adjective.\n\
         - agreement_es: for an adjective, the four Spanish forms: masculine_singular, \
           feminine_singular, masculine_plural, feminine_plural (\"cansado\", \"cansada\", \"cansados\", \
           \"cansadas\"; \"feliz\", \"feliz\", \"felices\", \"felices\"). null for anything that is not an \
           adjective.\n\
         - case_de: for a preposition, the case the German preposition takes: \"accusative\" (für), \
           \"dative\" (mit), \"genitive\" (wegen), or \"accusative_or_dative\" for the ones that take \
           either, depending on direction or place (in, auf, an). null for anything else.\n\
         - word_order_de: for a conjunction, the word order after the German conjunction: \
           \"unchanged\" (und, aber, denn) or \"verb_last\" when it sends the verb to the end of the \
           clause (weil, dass, ob). null for anything else."
    )
}

fn enrichment_schema() -> Value {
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
    let forms = strings_object(&[
        "first_singular", "second_singular", "third_singular", "first_plural", "second_plural", "third_plural",
    ]);
    let conjugation = nullable(json!({
        "type": "object",
        "properties": { "present": forms, "past": forms, "perfect": forms },
        "required": ["present", "past", "perfect"],
        "additionalProperties": false
    }));
    json!({
        "type": "object",
        "properties": {
            "examples_de": examples,
            "examples_es": examples,
            "distractors_cs": strings,
            "distractors_de": strings,
            "distractors_es": strings,
            "category": enum_schema(&Category::ALL),
            "gender_de": nullable(enum_schema(&GermanGender::ALL)),
            "gender_es": nullable(enum_schema(&SpanishGender::ALL)),
            "conjugation_de": conjugation,
            "conjugation_es": conjugation,
            "comparison_de": nullable(strings_object(&["comparative", "superlative"])),
            "agreement_es": nullable(strings_object(&[
                "masculine_singular", "feminine_singular", "masculine_plural", "feminine_plural"
            ])),
            "case_de": nullable(enum_schema(&GermanCase::ALL)),
            "word_order_de": nullable(enum_schema(&WordOrder::ALL))
        },
        "required": [
            "examples_de", "examples_es", "distractors_cs", "distractors_de", "distractors_es",
            "category", "gender_de", "gender_es", "conjugation_de", "conjugation_es",
            "comparison_de", "agreement_es", "case_de", "word_order_de"
        ],
        "additionalProperties": false
    })
}

/// The answer for a verb that the prompt shows as its example, so the example always matches
/// the types. The mock answers verbs with it too.
fn example_verb() -> GrammarAnswer {
    let forms = |v| Some(RawForms::new(v));
    GrammarAnswer {
        conjugation_de: Some(RawConjugation {
            present: forms(["mache", "machst", "macht", "machen", "macht", "machen"]),
            past: forms(["machte", "machtest", "machte", "machten", "machtet", "machten"]),
            perfect: forms(["habe gemacht", "hast gemacht", "hat gemacht", "haben gemacht", "habt gemacht", "haben gemacht"]),
        }),
        conjugation_es: Some(RawConjugation {
            present: forms(["hago", "haces", "hace", "hacemos", "hacéis", "hacen"]),
            past: forms(["hice", "hiciste", "hizo", "hicimos", "hicisteis", "hicieron"]),
            perfect: forms(["he hecho", "has hecho", "ha hecho", "hemos hecho", "habéis hecho", "han hecho"]),
        }),
        ..GrammarAnswer::bare(Category::Verb)
    }
}

/// The shape of the enrichment answer as the prompt shows it.
fn example_enrichment() -> Enrichment {
    let example = vec![Example { text: String::new(), cs: String::new() }];
    Enrichment {
        examples_de: example.clone(),
        examples_es: example,
        distractors_cs: vec![String::new()],
        distractors_de: vec![String::new()],
        distractors_es: vec![String::new()],
        grammar: example_verb(),
    }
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
        category: if cs.ends_with('t') { Category::Verb } else { Category::Noun },
    }
}

/// Guesses like a beginner would: an article means a noun, "-en" a German verb, a space a
/// phrase, anything else an adjective.
fn mock_grammar(de: &str, category: Option<Category>) -> GrammarAnswer {
    let category = category.unwrap_or(if crate::grammar::split_article(de).is_some() {
        Category::Noun
    } else if de.ends_with("en") {
        Category::Verb
    } else if de.trim().contains(' ') {
        Category::Phrase
    } else {
        Category::Adjective
    });
    match category {
        Category::Verb => example_verb(),
        Category::Adjective => GrammarAnswer {
            comparison_de: Some(RawComparison { comparative: format!("{de}er"), superlative: format!("am {de}sten") }),
            agreement_es: Some(RawAgreement {
                masculine_singular: "listo".into(),
                feminine_singular: "lista".into(),
                masculine_plural: "listos".into(),
                feminine_plural: "listas".into(),
            }),
            ..GrammarAnswer::bare(category)
        },
        Category::Preposition => GrammarAnswer { case_de: Some(GermanCase::Dative), ..GrammarAnswer::bare(category) },
        Category::Conjunction => GrammarAnswer { word_order_de: Some(WordOrder::VerbLast), ..GrammarAnswer::bare(category) },
        _ => GrammarAnswer::bare(category),
    }
}

fn mock_enrichment(cs: &str, de: &str, es: &str, category: Option<Category>) -> Enrichment {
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
        grammar: mock_grammar(de, category),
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
    fn an_unknown_category_fails_the_answer() {
        let s = serde_json::from_str::<Suggestions>(r#"{"de":[],"es":[],"image_prompt":"","category":"gerund"}"#);
        assert!(s.is_err(), "so the schema retry gets a chance");
    }

    #[test]
    fn the_example_answer_parses() {
        let shape = serde_json::to_string(&example_enrichment()).unwrap();
        assert!(shape.contains(r#""present":{"first_singular":"mache","second_singular":"machst""#), "{shape}");
        assert!(shape.contains(r#""gender_de":null"#), "{shape}");
        let e: Enrichment = serde_json::from_str(&shape).unwrap();
        assert_eq!(e.grammar.conjugation_es.unwrap().perfect.unwrap().third_singular, "ha hecho");
        let noun = |gender_de: Value| {
            serde_json::from_value::<Enrichment>(json!({
                "examples_de": [], "examples_es": [], "distractors_cs": [], "distractors_de": [],
                "distractors_es": [], "category": "noun", "gender_de": gender_de, "gender_es": "feminine_with_el",
                "conjugation_de": null, "conjugation_es": null
            }))
        };
        let n = noun(json!("plural")).unwrap();
        assert_eq!((n.grammar.gender_de, n.grammar.gender_es), (Some(GermanGender::Plural), Some(SpanishGender::FeminineWithEl)));
        assert!(noun(json!("")).is_err(), "no gender is null");
        let adjective: Enrichment = serde_json::from_value(json!({
            "examples_de": [], "examples_es": [], "distractors_cs": [], "distractors_de": [],
            "distractors_es": [], "category": "adjective", "gender_de": null, "gender_es": null,
            "conjugation_de": null, "conjugation_es": null,
            "comparison_de": { "comparative": "müder", "superlative": "am müdesten" },
            "agreement_es": { "masculine_singular": "cansado", "feminine_singular": "cansada",
                              "masculine_plural": "cansados", "feminine_plural": "cansadas" },
            "case_de": null, "word_order_de": null
        }))
        .unwrap();
        assert_eq!(adjective.grammar.comparison_de.unwrap().superlative, "am müdesten");
    }

    #[test]
    fn the_prompt_names_every_variant() {
        let task = grammar_task(None);
        let names = Category::ALL
            .iter()
            .map(|c| json!(c))
            .chain(GermanGender::ALL.iter().map(|g| json!(g)))
            .chain(SpanishGender::ALL.iter().map(|g| json!(g)))
            .chain(GermanCase::ALL.iter().map(|c| json!(c)))
            .chain(WordOrder::ALL.iter().map(|o| json!(o)));
        for name in names {
            assert!(task.contains(&name.to_string()), "{name} missing from the prompt");
        }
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
