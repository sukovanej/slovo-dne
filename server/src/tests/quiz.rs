use super::*;
use crate::grammar::{AdjectiveGrammar, ConjunctionGrammar, NounGrammar, PrepositionGrammar, VerbGrammar};

fn word(id: i64, day: u32, cs: &str, target: &str) -> QuizWord {
    QuizWord {
        id,
        date: NaiveDate::from_ymd_opt(2026, 11, day).unwrap(),
        cs: cs.into(),
        learning: Lang::Es,
        word: target.into(),
        distractors_cs: vec!["stůl".into(), "okno".into(), "pes".into(), "voda".into()],
        distractors_target: vec!["la mesa".into(), "la ventana".into(), "el perro".into(), "el agua".into()],
        grammar: None,
    }
}

/// A German word with this grammar.
fn german(id: i64, cs: &str, word: &str, grammar: Grammar) -> QuizWord {
    QuizWord { learning: Lang::De, grammar: Some(grammar), ..self::word(id, 18, cs, word) }
}

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, 18).unwrap()
}

fn forms(v: [&str; 6]) -> Forms {
    Forms::new(v).unwrap()
}

fn form(s: &str) -> crate::grammar::Form {
    s.to_string().try_into().unwrap()
}

fn verb(id: i64, cs: &str, word: &str) -> QuizWord {
    let conjugation = Conjugation {
        present: forms(["mache", "machst", "macht", "machen", "macht", "machen"]),
        past: Some(forms(["machte", "machtest", "machte", "machten", "machtet", "machten"])),
        perfect: Some(forms(["bin gerannt", "bist gerannt", "ist gerannt", "sind gerannt", "seid gerannt", "sind gerannt"])),
    };
    german(id, cs, word, Grammar::Verb(Box::new(VerbGrammar { de: Some(conjugation), es: None })))
}

/// A German noun of this gender, stored without its article.
fn noun(id: i64, cs: &str, gender: GermanGender, word: &str) -> QuizWord {
    german(id, cs, word, Grammar::Noun(NounGrammar { de: Some(gender), es: None }))
}

fn the_question(w: &QuizWord) -> Question {
    grammar_question(w, &mut rand::rng()).unwrap()
}

#[test]
fn few_words_give_two_questions_each_with_five_options() {
    let words = vec![
        word(1, 10, "jídlo", "la comida"),
        word(2, 11, "snídaně", "el desayuno"),
        word(3, 12, "pátek", "el viernes"),
        word(4, 13, "platí", "hecho"),
    ];
    let qs = build_questions(&words, &History::new(), today(), &mut rand::rng());
    assert_eq!(qs.len(), 8);
    let mut pairs = HashSet::new();
    for q in &qs {
        assert_eq!(q.options.len(), 5);
        let unique: HashSet<String> = q.options.iter().map(|o| norm(o)).collect();
        assert_eq!(unique.len(), 5, "options must be distinct: {:?}", q.options);
        let w = words.iter().find(|w| w.id == q.word_id).unwrap();
        let expected = match q.kind {
            Kind::ToTarget => w.target(),
            Kind::ToCs => w.cs.clone(),
            other => panic!("these words have no grammar: {other:?}"),
        };
        assert_eq!(q.options[q.answer], expected);
        assert!(pairs.insert((q.word_id, q.kind == Kind::ToCs)), "no repeated (word, direction)");
    }
}

#[test]
fn caps_at_ten_and_prefers_collection_words() {
    let words: Vec<QuizWord> =
        (1..=20).map(|i| word(i, 1 + (i as u32 % 17), &format!("cs{i}"), &format!("es{i}"))).collect();
    let qs = build_questions(&words, &History::new(), today(), &mut rand::rng());
    assert_eq!(qs.len(), QUIZ_LEN);
    for q in &qs {
        assert!(q.options.iter().all(|o| o.starts_with("cs") || o.starts_with("es")));
    }
}

#[test]
fn skips_questions_without_enough_options() {
    let mut a = word(1, 17, "jídlo", "la comida");
    let mut b = word(2, 18, "snídaně", "el desayuno");
    a.distractors_cs.clear();
    a.distractors_target.clear();
    b.distractors_cs.clear();
    b.distractors_target.clear();
    let qs = build_questions(&[a, b], &History::new(), today(), &mut rand::rng());
    assert!(qs.is_empty(), "two options per question is too few: {qs:?}");
}

#[test]
fn single_word_falls_back_to_ai_distractors() {
    let words = vec![word(1, 18, "jídlo", "la comida")];
    let qs = build_questions(&words, &History::new(), today(), &mut rand::rng());
    assert_eq!(qs.len(), 2);
    assert!(qs.iter().all(|q| q.options.len() == 5));
}

#[test]
fn asks_german_nouns_for_their_article() {
    let q = the_question(&noun(1, "stůl", GermanGender::Masculine, "Tisch"));
    assert_eq!((q.kind, q.prompt.as_str()), (Kind::Article, "Tisch"));
    assert_eq!(q.options, ["der Tisch", "die Tisch", "das Tisch"]);
    assert_eq!(q.answer, 0);
}

#[test]
fn only_german_singular_nouns_get_an_article_question() {
    assert!(noun(1, "lidé", GermanGender::Plural, "Leute").drill().is_none(), "die Leute has no singular");
    let spanish = QuizWord { learning: Lang::Es, ..noun(2, "stůl", GermanGender::Masculine, "mesa") };
    assert!(spanish.drill().is_none(), "el or la is a coin toss");
}

#[test]
fn asks_verbs_for_a_form_of_the_same_verb() {
    let w = verb(1, "dělat", "machen");
    let c = w.grammar.as_ref().unwrap().conjugation(Lang::De).unwrap();
    let mut seen = HashSet::new();
    for _ in 0..200 {
        let q = the_question(&w);
        assert!(q.prompt.ends_with("… (machen)"), "{}", q.prompt);
        assert_eq!(q.options.len(), 5);
        let unique: HashSet<String> = q.options.iter().map(|o| norm(o)).collect();
        assert_eq!(unique.len(), 5, "{:?}", q.options);
        let person = *Person::ALL.iter().find(|p| q.prompt.starts_with(&format!("{} …", pronoun(Lang::De, **p)))).unwrap();
        let Kind::Conjugation { tense } = q.kind else { panic!("{:?}", q.kind) };
        assert_eq!(q.options[q.answer], c.tense(tense).unwrap().get(person));
        if tense == Tense::Perfect {
            let other = swap_auxiliary(c.perfect.as_ref().unwrap().get(person), person).unwrap();
            assert!(q.options.contains(&other), "{:?}", q.options);
        }
        seen.insert(format!("{tense:?}"));
    }
    assert_eq!(seen.len(), 3, "every tense gets asked: {seen:?}");
}

#[test]
fn asks_german_adjectives_for_a_degree() {
    let comparison = Comparison { comparative: form("müder"), superlative: form("am müdesten") };
    let w = german(1, "unavený", "müde", Grammar::Adjective(AdjectiveGrammar { de: Some(comparison), es: None }));
    let mut seen = HashSet::new();
    for _ in 0..50 {
        let q = the_question(&w);
        let Kind::Comparison { degree } = q.kind else { panic!("{:?}", q.kind) };
        let expected = match degree {
            Degree::Comparative => "müder",
            Degree::Superlative => "am müdesten",
        };
        assert_eq!((q.prompt.as_str(), q.options[q.answer].as_str()), ("müde", expected));
        assert_eq!(q.options.len(), 5);
        assert!(q.options.contains(&"mehr müde".to_string()), "{:?}", q.options);
        seen.insert(format!("{degree:?}"));
    }
    assert_eq!(seen.len(), 2);
}

#[test]
fn asks_spanish_adjectives_for_the_form_that_agrees() {
    let agreement = |f: [&str; 4]| Agreement {
        masculine_singular: form(f[0]),
        feminine_singular: form(f[1]),
        masculine_plural: form(f[2]),
        feminine_plural: form(f[3]),
    };
    let adjective = |f| QuizWord {
        grammar: Some(Grammar::Adjective(AdjectiveGrammar { de: None, es: Some(agreement(f)) })),
        ..word(1, 18, "unavený", f[0])
    };
    let w = adjective(["cansado", "cansada", "cansados", "cansadas"]);
    for _ in 0..30 {
        let q = the_question(&w);
        let expected = match q.prompt.split(' ').next().unwrap() {
            "un" => "cansado",
            "una" => "cansada",
            "unos" => "cansados",
            _ => "cansadas",
        };
        assert_eq!((q.kind, q.options[q.answer].as_str()), (Kind::Agreement, expected), "{}", q.prompt);
        assert!(q.prompt.ends_with("… (cansado)"));
        assert_eq!(q.options.len(), 4);
    }
    let w = adjective(["feliz", "feliz", "felices", "felices"]);
    assert!(grammar_question(&w, &mut rand::rng()).is_none(), "two forms make it a coin toss");
}

#[test]
fn asks_german_prepositions_for_their_case() {
    let w = german(1, "s", "mit", Grammar::Preposition(PrepositionGrammar { de: Some(GermanCase::Dative) }));
    let q = the_question(&w);
    assert_eq!((q.kind, q.prompt.as_str()), (Kind::Case, "mit"));
    assert_eq!(q.options, ["Akkusativ", "Dativ", "Genitiv", "Akkusativ oder Dativ"]);
    assert_eq!(q.answer, 1);
}

#[test]
fn asks_german_conjunctions_for_the_word_order() {
    let w = german(1, "protože", "weil", Grammar::Conjunction(ConjunctionGrammar { de: Some(WordOrder::VerbLast) }));
    let q = the_question(&w);
    assert_eq!(q.kind, Kind::WordOrder);
    assert_eq!(q.options[q.answer], "…, weil ich heute müde bin");
    let w = german(2, "a", "und", Grammar::Conjunction(ConjunctionGrammar { de: Some(WordOrder::Unchanged) }));
    let q = the_question(&w);
    assert_eq!(q.options[q.answer], "…, und ich bin heute müde");
    assert_eq!(q.options.len(), 3);
}

#[test]
fn swaps_haben_and_sein() {
    assert_eq!(swap_auxiliary("bin gegangen", Person::FirstSingular).as_deref(), Some("habe gegangen"));
    assert_eq!(swap_auxiliary("hat sich gefreut", Person::ThirdSingular).as_deref(), Some("ist sich gefreut"));
    assert_eq!(swap_auxiliary("gehe", Person::FirstSingular), None);
    assert_eq!(swap_auxiliary("hat gemacht", Person::FirstSingular), None, "wrong person");
}

#[test]
fn stores_the_question_kind_with_its_details() {
    let q = Question { word_id: 1, kind: Kind::Conjugation { tense: Tense::Past }, prompt: "p".into(), options: vec![], answer: 0 };
    let json = serde_json::to_string(&q).unwrap();
    assert!(json.contains(r#""kind":"conjugation","tense":"past""#), "{json}");
    let q = Question { kind: Kind::Comparison { degree: Degree::Superlative }, ..q };
    assert!(serde_json::to_string(&q).unwrap().contains(r#""kind":"comparison","degree":"superlative""#));
    let back: Question = serde_json::from_str(r#"{"word_id":1,"kind":"word_order","prompt":"p","options":[],"answer":0}"#).unwrap();
    assert_eq!(back.kind, Kind::WordOrder);
}

#[test]
fn a_grammar_question_is_the_only_one_about_its_word() {
    let words = vec![
        verb(1, "dělat", "machen"),
        noun(2, "stůl", GermanGender::Masculine, "Tisch"),
        noun(3, "okno", GermanGender::Neuter, "Fenster"),
    ];
    for _ in 0..50 {
        let qs = build_questions(&words, &History::new(), today(), &mut rand::rng());
        for w in &words {
            let mine: Vec<Kind> = qs.iter().filter(|q| q.word_id == w.id).map(|q| q.kind).collect();
            if mine.iter().any(|k| !matches!(k, Kind::ToTarget | Kind::ToCs)) {
                assert_eq!(mine.len(), 1, "word {}: {mine:?}", w.id);
            }
        }
    }
}

#[test]
fn a_noun_asked_for_its_article_is_no_wrong_option_elsewhere() {
    let words: Vec<QuizWord> =
        (1..=6).map(|i| noun(i, &format!("cs{i}"), GermanGender::Masculine, &format!("N{i}"))).collect();
    for _ in 0..50 {
        let qs = build_questions(&words, &History::new(), today(), &mut rand::rng());
        for g in qs.iter().filter(|q| q.kind == Kind::Article) {
            let w = words.iter().find(|w| w.id == g.word_id).unwrap();
            for q in qs.iter().filter(|q| q.word_id != g.word_id) {
                assert!(!q.options.contains(&w.target()), "{} leaks in {:?}", w.target(), q.options);
                assert!(!q.options.contains(&w.cs), "{} leaks in {:?}", w.cs, q.options);
            }
        }
    }
}

#[test]
fn wrong_options_prefer_the_same_word_class() {
    let mut words = vec![verb(1, "dělat", "machen"), verb(2, "jít", "gehen")];
    words.extend((3..=8).map(|i| noun(i, &format!("cs{i}"), GermanGender::Masculine, &format!("N{i}"))));
    let pool: Vec<&QuizWord> = words.iter().collect();
    let q = translation_question(&words[0], Translation::ToTarget, &pool, &mut rand::rng()).unwrap();
    assert!(q.options.contains(&"gehen".to_string()));
    // The other slots go to the AI's distractors before any noun from the collection.
    assert!(q.options.iter().all(|o| !o.starts_with("der N")), "{:?}", q.options);
}
