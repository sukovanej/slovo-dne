use super::*;

fn ai(vars: &[(&str, &str)]) -> Result<AiBackend> {
    AiBackend::from_vars(|name| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string()))
}

#[test]
fn parses_a_fallback_chain() {
    let keys = [("GEMINI_API_KEY", "g"), ("GROQ_API_KEY", "q")];
    let AiBackend::Llm(chain) = ai(&[[("AI_BACKEND", "gemini, groq")].as_slice(), &keys].concat()).unwrap() else {
        panic!("not an LLM chain")
    };
    assert_eq!(chain.len(), 2);
    assert_eq!((chain[0].provider, chain[0].model.as_str()), (AdapterKind::Gemini, "gemini-3.5-flash-lite"));
    assert_eq!((chain[1].provider, chain[1].key.as_str()), (AdapterKind::Groq, "q"));

    let vars = [[("AI_BACKEND", "gemini,groq"), ("AI_MODEL", "gemini-3.8-flash"), ("AI_REASONING", "high")].as_slice(), &keys].concat();
    let AiBackend::Llm(chain) = ai(&vars).unwrap() else { panic!("not an LLM chain") };
    assert_eq!((chain[0].model.as_str(), chain[0].reasoning.to_string()), ("gemini-3.8-flash", "high".into()));
    let second = (chain[1].model.as_str(), chain[1].reasoning.to_string());
    assert_eq!(second, ("openai/gpt-oss-120b", "low".into()), "overrides apply to the first only");
    assert!(format!("{:?}", AiBackend::Llm(chain)).ends_with("falling back to Groq (openai/gpt-oss-120b, reasoning low)"));
}

#[test]
fn every_backend_in_the_chain_needs_its_key() {
    let err = ai(&[("AI_BACKEND", "gemini,groq"), ("GEMINI_API_KEY", "g")]).unwrap_err();
    assert!(err.to_string().contains("GROQ_API_KEY"), "{err}");
    assert!(ai(&[("AI_BACKEND", "gemini,claude"), ("GEMINI_API_KEY", "g")]).is_err());
    assert!(matches!(ai(&[("AI_BACKEND", "mock")]).unwrap(), AiBackend::Mock));
}

#[test]
fn parses_allowed_users() {
    let users = parse_allowed("A@x.cz:de:Bob, b@y.cz:es:Alice").unwrap();
    assert_eq!(users.len(), 2);
    assert_eq!(users[0].email, "a@x.cz");
    assert_eq!(users[1].learning, Lang::Es);
    assert!(parse_allowed("a@x.cz:fr:X").is_err());
}
