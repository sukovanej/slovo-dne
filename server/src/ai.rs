//! Word suggestions and enrichment through an LLM API.
//!
//! Two backends: a model behind genai (Groq or Anthropic), or canned mock data.

use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use genai::{
    adapter::AdapterKind,
    chat::{ChatMessage, ChatOptions, ChatRequest, ChatResponse, JsonSpec, ReasoningEffort, StopReason},
    resolver::{AuthData, AuthResolver},
    ModelIden,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use tracing::{field::Empty, Instrument};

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
    /// Tried in order until one answers.
    providers: Vec<Provider>,
    /// One request at a time. Groq's free plan allows 8K tokens a minute and one enrichment
    /// takes most of that, so parallel calls would only trade places in the 429 queue.
    slots: std::sync::Arc<tokio::sync::Semaphore>,
}

#[derive(Clone)]
struct Provider {
    client: genai::Client,
    model: ModelIden,
    reasoning: ReasoningEffort,
}

/// What one kind of call may spend.
#[derive(Clone, Copy)]
struct Budget {
    /// Output tokens. Groq may count this allowance, not only what is used, against the free
    /// plan's 8K tokens a minute, so each call asks for what it needs and no more.
    max_tokens: u32,
    /// The longest one request may take.
    request_timeout: Duration,
    /// The call to one provider, queueing and retries included, ends by then.
    deadline: Duration,
}

/// The user is waiting, so each provider gets 20 s before the next one is asked. Answers
/// measured about 150 to 350 tokens in 1 to 6 s.
const SUGGEST: Budget =
    Budget { max_tokens: 1500, request_timeout: Duration::from_secs(15), deadline: Duration::from_secs(20) };
/// Runs in the background. A verb's two conjugation tables plus reasoning measured about 1100.
const ENRICH: Budget =
    Budget { max_tokens: 5000, request_timeout: Duration::from_secs(120), deadline: Duration::from_secs(180) };
const MAX_RETRIES: u32 = 4;

const SYSTEM: &str = "You are a careful lexicographer helping a Czech couple learn German and Spanish. \
One of them learns German, the other Spanish, and both speak Czech natively. \
Always write German nouns with their definite article (der/die/das) and Spanish nouns with el/la, \
article first, as in \"der Schnupfen\" or \"el resfriado\", never \"Schnupfen (der)\". \
Use standard spelling with correct diacritics (ä ö ü ß, á é í ó ú ñ ü, and Czech diacritics). \
Prefer common, everyday usage. Every note or explanation you write is in Czech, never in German \
or Spanish, because the reader is Czech. Answer only with the requested JSON.";

impl Ai {
    pub fn new(backend: AiBackend) -> Result<Self> {
        // Its own HTTP client: the shared one times out after 30 s, and a slow model writing a
        // full enrichment can take longer than that.
        let http = reqwest::Client::builder()
            .user_agent("slovo-dne/1.0")
            .timeout(Duration::from_secs(120))
            .build()?;
        let chain = match &backend {
            AiBackend::Llm(chain) => chain.as_slice(),
            AiBackend::Mock => &[],
        };
        let providers = chain
            .iter()
            .map(|llm| {
                let key = llm.key.clone();
                let client = genai::Client::builder()
                    .with_reqwest(http.clone())
                    .with_auth_resolver(AuthResolver::from_resolver_fn(move |_| Ok(Some(AuthData::from_single(key)))))
                    .build()?;
                let model = ModelIden::new(llm.provider, llm.model.as_str());
                anyhow::Ok(Provider { client, model, reasoning: llm.reasoning.clone() })
            })
            .collect::<Result<_>>()?;
        Ok(Ai { backend, providers, slots: std::sync::Arc::new(tokio::sync::Semaphore::new(1)) })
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
        let mut s: Suggestions = self.run("suggestions", &prompt, shape, schema, SUGGEST).await?;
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
        let class = category.map(|c| format!(" ({})", json!(c))).unwrap_or_default();
        let prompt = format!(
            "Word of the day. Czech: \"{cs}\". German: \"{de}\". Spanish: \"{es}\".\n\n\
             Produce:\n\
             - examples_de: exactly 3 natural German example sentences using \"{de}\", simple A2-B1 level, \
               each with its translation into natural, grammatical Czech in `cs`. Translate the whole \
               sentence, the word itself included: no German or Spanish words in `cs`. Czech has no \
               articles, so never add \"ten\" or \"ta\" where German or Spanish has one.\n\
             - examples_es: exactly 3 natural Spanish example sentences using \"{es}\", same rules.\n\
             - distractors_cs, distractors_de, distractors_es: exactly 4 wrong answers each for a \
               multiple-choice quiz, in that language. They must be real, common dictionary words of the \
               same word class as the word of the day{class}, plausible but clearly different in meaning \
               (not synonyms). German and Spanish nouns keep their article; other word classes take none.\n\
             {grammar}"
        );
        let shape = serde_json::to_string(&example_enrichment()).expect("the example serializes");
        let mut e: Enrichment = self.run("enrichment", &prompt, &shape, enrichment_schema(), ENRICH).await?;
        for d in e.distractors_de.iter_mut().chain(e.distractors_es.iter_mut()) {
            *d = article_first(d);
        }
        Ok(e)
    }

    /// Asks each provider in turn until one gives a usable answer. Any failure moves on to the
    /// next: an outage, a timeout, a cut-off or malformed answer. When all fail, the error is
    /// an [`AiFailed`] that says why each one did.
    async fn run<T: DeserializeOwned>(
        &self,
        name: &str,
        prompt: &str,
        shape: &str,
        schema: Value,
        budget: Budget,
    ) -> Result<T> {
        if self.providers.is_empty() {
            bail!("mock backend has no generic run");
        }
        let task = tracing::info_span!("ai", otel.name = format!("ai {name}"), ai.task = name, otel.status_code = Empty);
        async {
            let mut failures = Vec::new();
            for (i, provider) in self.providers.iter().enumerate() {
                let span = chat_span(provider, budget);
                let answer = self.run_on(provider, name, prompt, shape, schema.clone(), budget).instrument(span.clone()).await;
                match answer {
                    Ok(answer) => return Ok(answer),
                    Err(Failure { reason, detail }) => {
                        span.record("error.type", reason.code());
                        span.record("otel.status_description", truncate(&format!("{detail:#}"), 500));
                        let kind = provider.model.adapter_kind;
                        let next = self.providers.get(i + 1).map(|p| format!(", falling back to {}", p.model.adapter_kind));
                        tracing::warn!("{name} via {kind} failed ({reason}){}: {detail:#}", next.unwrap_or_default());
                        failures.push((kind, reason));
                    }
                }
            }
            tracing::Span::current().record("otel.status_code", "error");
            Err(AiFailed(failures).into())
        }
        .instrument(task)
        .await
    }

    /// `shape` is a compact JSON example of the expected answer; `schema` is the strict version.
    /// The provider enforces the schema; the example still helps the model fill it sensibly.
    async fn run_on<T: DeserializeOwned>(
        &self,
        llm: &Provider,
        name: &str,
        prompt: &str,
        shape: &str,
        schema: Value,
        budget: Budget,
    ) -> Result<T, Failure> {
        let request = ChatRequest::new(vec![ChatMessage::user(format!(
            "{prompt}\n\nReply with only a JSON object of this shape: {shape}"
        ))])
        .with_system(SYSTEM);
        let options = ChatOptions::default()
            .with_response_format(JsonSpec::new(name, schema))
            // Reasoning adds latency and tokens and little for short structured output.
            .with_reasoning_effort(llm.reasoning.clone())
            .with_max_tokens(budget.max_tokens);
        let response = self.chat(llm, request, &options, budget).await?;
        log_usage(name, &llm.model, &response);
        match &response.stop_reason {
            Some(StopReason::MaxTokens(_)) => {
                return Err(Failure::new(Reason::CutOff, anyhow!("cut off at {} tokens", budget.max_tokens)));
            }
            Some(StopReason::ContentFilter(why)) => {
                return Err(Failure::new(Reason::Refused, anyhow!("the model refused to answer ({why})")));
            }
            _ => {}
        }
        let bad_answer = |e| Failure::new(Reason::BadAnswer, e);
        let value = parse_json_text(response.first_text().unwrap_or_default()).map_err(bad_answer)?;
        serde_json::from_value(value.clone())
            .map_err(|e| bad_answer(anyhow!(e).context(format!("AI output did not match the schema: {value}"))))
    }

    /// One request, retried on rate limits, server errors and dropped connections until the
    /// budget's deadline. Time spent queueing behind another call counts too.
    async fn chat(&self, llm: &Provider, request: ChatRequest, options: &ChatOptions, budget: Budget) -> Result<ChatResponse, Failure> {
        let deadline = tokio::time::Instant::now() + budget.deadline;
        let mut attempt = 0;
        loop {
            let result = {
                let _slot = match tokio::time::timeout_at(deadline, self.slots.acquire()).await {
                    Ok(slot) => slot.map_err(|e| Failure::new(Reason::Other, e.into()))?,
                    Err(_) => {
                        let busy = anyhow!("waited {} s for another AI request", budget.deadline.as_secs());
                        return Err(Failure::new(Reason::Busy, busy));
                    }
                };
                let call = llm.client.exec_chat(llm.model.clone(), request.clone(), Some(options));
                tokio::time::timeout(budget.request_timeout, call).await.map_err(|_| {
                    let slow = anyhow!("no answer within {} s", budget.request_timeout.as_secs());
                    Failure::new(Reason::TimedOut, slow)
                })?
            };
            let error = match result {
                Ok(response) => return Ok(response),
                Err(e) => e,
            };
            let wait = retry_after(&error);
            if !retryable(&error) || attempt >= MAX_RETRIES {
                return Err(Failure::new(Reason::of(&error, wait), error.into()));
            }
            let wait = wait.unwrap_or(Duration::from_secs(2 << attempt));
            if tokio::time::Instant::now() + wait > deadline {
                return Err(Failure::new(Reason::of(&error, Some(wait)), error.into()));
            }
            tracing::warn!("{} failed ({}), retrying in {:.1} s", llm.model.adapter_kind, why(&error), wait.as_secs_f64());
            tokio::time::sleep(wait).await;
            attempt += 1;
        }
    }
}

/// One call to one provider, retries included, named and described as the OpenTelemetry GenAI
/// semantic conventions ask. `run_on` fills in the token counts and the finish reason.
fn chat_span(llm: &Provider, budget: Budget) -> tracing::Span {
    let model = llm.model.model_name.to_string();
    tracing::info_span!(
        "chat",
        otel.name = format!("chat {model}"),
        otel.kind = "client",
        otel.status_description = Empty,
        gen_ai.operation.name = "chat",
        gen_ai.provider.name = provider_name(llm.model.adapter_kind),
        gen_ai.request.model = model,
        gen_ai.request.max_tokens = budget.max_tokens,
        gen_ai.response.finish_reasons = Empty,
        gen_ai.usage.input_tokens = Empty,
        gen_ai.usage.output_tokens = Empty,
        gen_ai.usage.reasoning_tokens = Empty,
        error.type = Empty,
    )
}

/// The semantic conventions' name for the provider, where they have one.
fn provider_name(kind: AdapterKind) -> &'static str {
    match kind {
        AdapterKind::Gemini => "gcp.gemini",
        other => other.as_lower_str(),
    }
}

/// The semantic conventions' finish reason.
fn finish_reason(reason: &StopReason) -> &str {
    match reason {
        StopReason::Completed(_) | StopReason::StopSequence(_) => "stop",
        StopReason::MaxTokens(_) => "length",
        StopReason::ToolCall(_) => "tool_calls",
        StopReason::ContentFilter(_) => "content_filter",
        StopReason::Other(other) => other,
    }
}

/// Why a call to one provider failed, in words the person can act on. Shown on the page, so it
/// never carries response bodies or keys.
#[derive(Clone, Debug, PartialEq)]
pub enum Reason {
    /// 429, with how long the provider asked to wait.
    RateLimited(Option<Duration>),
    /// 503 or 529.
    Overloaded(u16),
    /// Any other 5xx.
    ServerError(u16),
    /// 401 or 403.
    BadKey(u16),
    /// Any other 4xx, such as an unknown model.
    Rejected(u16),
    /// The connection failed before an answer.
    Unreachable,
    TimedOut,
    /// Another AI request held the line until the deadline.
    Busy,
    Refused,
    CutOff,
    /// Not JSON, or JSON that doesn't fit the schema.
    BadAnswer,
    Other,
}

impl Reason {
    /// A short, stable name for the span's `error.type`.
    fn code(&self) -> &'static str {
        match self {
            Reason::RateLimited(_) => "rate_limited",
            Reason::Overloaded(_) => "overloaded",
            Reason::ServerError(_) => "server_error",
            Reason::BadKey(_) => "bad_key",
            Reason::Rejected(_) => "rejected",
            Reason::Unreachable => "unreachable",
            Reason::TimedOut => "timeout",
            Reason::Busy => "busy",
            Reason::Refused => "refused",
            Reason::CutOff => "cut_off",
            Reason::BadAnswer => "bad_answer",
            Reason::Other => "_OTHER",
        }
    }

    fn of(error: &genai::Error, wait: Option<Duration>) -> Self {
        match error.status().map(|s| s.as_u16()) {
            Some(429) => Reason::RateLimited(wait),
            Some(code @ (503 | 529)) => Reason::Overloaded(code),
            Some(code @ 500..=599) => Reason::ServerError(code),
            Some(code @ (401 | 403)) => Reason::BadKey(code),
            // Gemini answers a bad key with 400 INVALID_ARGUMENT.
            Some(400) if body(error).is_some_and(|b| b.contains("API_KEY_INVALID")) => Reason::BadKey(400),
            Some(code @ 400..=499) => Reason::Rejected(code),
            Some(_) => Reason::Other,
            None => match error {
                genai::Error::WebModelCall { webc_error: genai::webc::Error::Reqwest(e), .. }
                | genai::Error::WebAdapterCall { webc_error: genai::webc::Error::Reqwest(e), .. } => {
                    if e.is_timeout() { Reason::TimedOut } else { Reason::Unreachable }
                }
                _ => Reason::Other,
            },
        }
    }
}

impl std::fmt::Display for Reason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Reason::RateLimited(Some(wait)) => write!(f, "vyčerpaný limit požadavků, znovu za {} s", wait.as_secs_f64().ceil()),
            Reason::RateLimited(None) => write!(f, "vyčerpaný limit požadavků"),
            Reason::Overloaded(code) => write!(f, "přetížené ({code})"),
            Reason::ServerError(code) => write!(f, "chyba serveru ({code})"),
            Reason::BadKey(code) => write!(f, "neplatný klíč API ({code})"),
            Reason::Rejected(code) => write!(f, "odmítlo požadavek ({code})"),
            Reason::Unreachable => write!(f, "nedostupné"),
            Reason::TimedOut => write!(f, "neodpovědělo včas"),
            Reason::Busy => write!(f, "příliš dlouho čekalo na jiný požadavek"),
            Reason::Refused => write!(f, "model odmítl odpovědět"),
            Reason::CutOff => write!(f, "odpověď byla useknutá"),
            Reason::BadAnswer => write!(f, "odpověď neměla správný formát"),
            Reason::Other => write!(f, "neznámá chyba"),
        }
    }
}

/// The body of a failed HTTP response.
fn body(error: &genai::Error) -> Option<&str> {
    match error {
        genai::Error::HttpError { body, .. } => Some(body),
        genai::Error::WebModelCall { webc_error: genai::webc::Error::ResponseFailedStatus { body, .. }, .. }
        | genai::Error::WebAdapterCall { webc_error: genai::webc::Error::ResponseFailedStatus { body, .. }, .. } => {
            Some(body)
        }
        _ => None,
    }
}

/// Every provider failed. Displays as the summary for the page:
/// "Gemini: přetížené (503); Groq: vyčerpaný limit požadavků, znovu za 20 s".
#[derive(Debug)]
pub struct AiFailed(pub Vec<(AdapterKind, Reason)>);

impl AiFailed {
    /// The summary for the page, if `error` came from the AI.
    pub fn summary(error: &anyhow::Error) -> Option<String> {
        error.chain().find_map(|e| e.downcast_ref::<AiFailed>()).map(ToString::to_string)
    }
}

impl std::fmt::Display for AiFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let parts: Vec<String> = self.0.iter().map(|(kind, reason)| format!("{kind}: {reason}")).collect();
        write!(f, "{}", parts.join("; "))
    }
}

impl std::error::Error for AiFailed {}

/// One provider's failure: the reason for the page and the details for the log.
struct Failure {
    reason: Reason,
    detail: anyhow::Error,
}

impl Failure {
    fn new(reason: Reason, detail: anyhow::Error) -> Self {
        Failure { reason, detail }
    }
}

/// Rate limits, overloaded or failing servers, and connections that broke before an answer.
fn retryable(error: &genai::Error) -> bool {
    match error.status() {
        Some(status) => matches!(status.as_u16(), 429 | 500 | 502 | 503 | 504 | 529),
        None => match error {
            genai::Error::WebModelCall { webc_error: genai::webc::Error::Reqwest(e), .. }
            | genai::Error::WebAdapterCall { webc_error: genai::webc::Error::Reqwest(e), .. } => {
                e.is_connect() || e.is_timeout() || e.is_request() || e.is_body()
            }
            _ => false,
        },
    }
}

/// The HTTP status, or for a broken connection the underlying error.
fn why(error: &genai::Error) -> String {
    match (error.status(), error) {
        (Some(status), _) => status.to_string(),
        (None, genai::Error::WebModelCall { webc_error, .. } | genai::Error::WebAdapterCall { webc_error, .. }) => {
            truncate(&webc_error.to_string(), 200)
        }
        (None, other) => truncate(&other.to_string(), 200),
    }
}

/// The provider's `retry-after` header, in seconds.
fn retry_after(error: &genai::Error) -> Option<Duration> {
    let seconds: f64 = error.headers()?.get("retry-after")?.to_str().ok()?.trim().parse().ok()?;
    (seconds.is_finite() && seconds >= 0.0).then(|| Duration::from_secs_f64(seconds))
}

/// Token counts per call, to compare against the free plan's limits. Also recorded on the
/// current span, the call's.
fn log_usage(name: &str, model: &ModelIden, response: &ChatResponse) {
    let u = &response.usage;
    let reasoning = u.completion_tokens_details.as_ref().and_then(|d| d.reasoning_tokens);
    let span = tracing::Span::current();
    span.record("gen_ai.usage.input_tokens", u.prompt_tokens);
    span.record("gen_ai.usage.output_tokens", u.completion_tokens);
    span.record("gen_ai.usage.reasoning_tokens", reasoning);
    if let Some(reason) = &response.stop_reason {
        span.record("gen_ai.response.finish_reasons", finish_reason(reason));
    }
    tracing::info!(
        "{name} via {}: {} prompt + {} completion tokens ({} reasoning)",
        model.model_name,
        u.prompt_tokens.unwrap_or_default(),
        u.completion_tokens.unwrap_or_default(),
        reasoning.unwrap_or_default(),
    );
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
#[path = "tests/ai.rs"]
mod tests;
