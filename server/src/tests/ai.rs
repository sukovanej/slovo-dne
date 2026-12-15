use super::*;

#[test]
fn parses_fenced_json() {
    let v = parse_json_text("```json\n{\"a\": 1}\n```").unwrap();
    assert_eq!(v["a"], 1);
    let v = parse_json_text(" {\"a\": 2} ").unwrap();
    assert_eq!(v["a"], 2);
}

/// Calls the real API with the configured backend: `cargo test live_ -- --ignored --nocapture`
/// with AI_BACKEND and its key set. Prints what the model answers for a few words of each kind,
/// to compare models by eye.
#[tokio::test]
#[ignore = "calls the real AI API"]
async fn live_suggest_and_enrich() {
    let _ = tracing_subscriber::fmt().with_env_filter("slovo_dne=info").try_init();
    let backend = AiBackend::from_env().unwrap();
    println!("backend: {backend:?}");
    let ai = Ai::new(backend).unwrap();
    let words = std::env::var("AI_WORDS").unwrap_or_else(|_| "rýma,jít,unavený,kvůli".into());
    for cs in words.split(',') {
        let s = ai.suggest(cs, None).await.unwrap();
        println!("\n== {cs}\n{}", serde_json::to_string_pretty(&s).unwrap());
        let e = ai.enrich(cs, &s.de[0].term, &s.es[0].term, Some(s.category)).await.unwrap();
        println!("{}", serde_json::to_string_pretty(&e).unwrap());
    }
}

#[test]
fn reads_retry_after() {
    let error = |value: &str| {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("retry-after", value.parse().unwrap());
        genai::Error::HttpError {
            status: reqwest::StatusCode::TOO_MANY_REQUESTS,
            canonical_reason: "Too Many Requests".into(),
            body: String::new(),
            headers: Box::new(headers),
        }
    };
    assert_eq!(retry_after(&error("7")), Some(Duration::from_secs(7)));
    assert_eq!(retry_after(&error("1.5")), Some(Duration::from_millis(1500)));
    assert_eq!(retry_after(&error("soon")), None);
}

#[test]
fn explains_failures_in_czech() {
    let error = |status: u16| genai::Error::HttpError {
        status: reqwest::StatusCode::from_u16(status).unwrap(),
        canonical_reason: String::new(),
        body: "{\"error\": \"secret details\"}".into(),
        headers: Box::default(),
    };
    assert_eq!(Reason::of(&error(429), Some(Duration::from_millis(19_200))), Reason::RateLimited(Some(Duration::from_millis(19_200))));
    assert_eq!(Reason::of(&error(503), None), Reason::Overloaded(503));
    assert_eq!(Reason::of(&error(502), None), Reason::ServerError(502));
    assert_eq!(Reason::of(&error(401), None), Reason::BadKey(401));
    assert_eq!(Reason::of(&error(404), None), Reason::Rejected(404));
    assert_eq!(Reason::of(&error(400), None), Reason::Rejected(400));
    let gemini_bad_key = genai::Error::HttpError {
        status: reqwest::StatusCode::BAD_REQUEST,
        canonical_reason: String::new(),
        body: r#"{"error":{"status":"INVALID_ARGUMENT","details":[{"reason":"API_KEY_INVALID"}]}}"#.into(),
        headers: Box::default(),
    };
    assert_eq!(Reason::of(&gemini_bad_key, None), Reason::BadKey(400));

    let failed = AiFailed(vec![
        (AdapterKind::Gemini, Reason::Overloaded(503)),
        (AdapterKind::Groq, Reason::RateLimited(Some(Duration::from_millis(19_200)))),
    ]);
    let error = anyhow::Error::new(failed).context("examples for word 7");
    assert_eq!(
        AiFailed::summary(&error).unwrap(),
        "Gemini: přetížené (503); Groq: vyčerpaný limit požadavků, znovu za 20 s"
    );
    assert_eq!(AiFailed::summary(&anyhow!("database is locked")), None);
}

#[test]
fn retries_only_transient_failures() {
    let error = |status: u16| genai::Error::HttpError {
        status: reqwest::StatusCode::from_u16(status).unwrap(),
        canonical_reason: String::new(),
        body: String::new(),
        headers: Box::default(),
    };
    for status in [429, 500, 503, 529] {
        assert!(retryable(&error(status)), "{status}");
    }
    for status in [400, 401, 404, 413] {
        assert!(!retryable(&error(status)), "{status}");
    }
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
    assert!(s.is_err());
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
