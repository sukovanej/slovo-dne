use super::*;
use GermanGender as De;
use SpanishGender as Es;

fn raw_forms(prefix: &str) -> RawForms {
    let forms: Vec<String> = (1..=6).map(|i| format!(" {prefix}{i} ")).collect();
    RawForms::new(std::array::from_fn(|i| forms[i].as_str()))
}

fn raw() -> RawConjugation {
    RawConjugation {
        present: Some(raw_forms("p")),
        past: Some(raw_forms("q")),
        perfect: Some(RawForms { third_plural: String::new(), ..raw_forms("r") }),
    }
}

/// An answer that fills in every kind of grammar, whatever the class.
fn answer(category: Category, gender_de: Option<De>, conjugation_de: Option<RawConjugation>) -> Answer {
    Answer {
        gender_de,
        conjugation_de,
        comparison_de: Some(RawComparison { comparative: " müder ".into(), superlative: "am müdesten".into() }),
        agreement_es: Some(RawAgreement {
            masculine_singular: "cansado".into(),
            feminine_singular: "cansada".into(),
            masculine_plural: "cansados".into(),
            feminine_plural: "cansadas".into(),
        }),
        case_de: Some(GermanCase::Dative),
        word_order_de: Some(WordOrder::VerbLast),
        ..Answer::bare(category)
    }
}

fn noun_answer(gender_de: Option<De>, gender_es: Option<Es>) -> Answer {
    Answer { gender_de, gender_es, ..Answer::bare(Category::Noun) }
}

fn noun(de: Option<De>, es: Option<Es>) -> Grammar {
    Grammar::Noun(NounGrammar { de, es })
}

#[test]
fn keeps_only_what_fits_the_category() {
    let c = build(answer(Category::Noun, Some(De::Neuter), Some(raw())), "der Tisch", "la mesa");
    assert_eq!(c.grammar, noun(Some(De::Masculine), Some(Es::Feminine)));

    let verb = build(answer(Category::Verb, Some(De::Neuter), Some(raw())), "x", "y").grammar;
    let de = verb.conjugation(Lang::De).unwrap();
    assert_eq!(de.present.all().map(|(_, f)| f).collect::<Vec<_>>(), ["p1", "p2", "p3", "p4", "p5", "p6"]);
    assert!(de.past.is_some());
    assert!(de.perfect.is_none(), "a tense missing a person is dropped");
    assert!(verb.conjugation(Lang::Es).is_none());

    let no_present = RawConjugation { present: None, ..raw() };
    let verb = build(answer(Category::Verb, None, Some(no_present)), "x", "y").grammar;
    assert!(verb.conjugation(Lang::De).is_none(), "a verb needs its present");

    let phrase = build(answer(Category::Phrase, Some(De::Neuter), Some(raw())), "der Tisch", "la mesa");
    assert_eq!(phrase, Classified { grammar: Grammar::Phrase, de: "der Tisch".into(), es: "la mesa".into() });

    let Grammar::Adjective(a) = build(answer(Category::Adjective, None, Some(raw())), "müde", "cansado").grammar else {
        panic!("an adjective")
    };
    assert_eq!(a.de.unwrap().get(Degree::Comparative), "müder");
    assert_eq!(a.es.unwrap().get(GenderNumber::FemininePlural), "cansadas");
    let incomplete = Answer { comparison_de: Some(RawComparison::default()), ..Answer::bare(Category::Adjective) };
    assert_eq!(build(incomplete, "tot", "muerto").grammar, Grammar::Adjective(AdjectiveGrammar::default()));

    let p = build(answer(Category::Preposition, None, None), "mit", "con").grammar;
    assert_eq!(p, Grammar::Preposition(PrepositionGrammar { de: Some(GermanCase::Dative) }));
    let c = build(answer(Category::Conjunction, None, None), "weil", "porque").grammar;
    assert_eq!(c, Grammar::Conjunction(ConjunctionGrammar { de: Some(WordOrder::VerbLast) }));
}

#[test]
fn every_class_round_trips() {
    for c in Category::ALL {
        let g = Grammar::empty(c);
        assert_eq!(g.category(), c);
        assert_eq!(serde_json::from_str::<Grammar>(&json(&g)).unwrap(), g);
    }
}

#[test]
fn spanish_has_no_neuter() {
    assert!(serde_json::from_str::<Grammar>(r#"{"noun":{"es":"neuter"}}"#).is_err());
}

#[test]
fn stores_nouns_without_their_article() {
    let c = build(noun_answer(None, None), "der Tisch", "la mesa");
    assert_eq!((c.de.as_str(), c.es.as_str()), ("Tisch", "mesa"));
    assert_eq!(display(Some(&c.grammar), Lang::De, &c.de), "der Tisch");
    assert_eq!(display(Some(&c.grammar), Lang::Es, &c.es), "la mesa");
    assert_eq!(display(None, Lang::De, "der Tisch"), "der Tisch", "unclassified terms show as typed");
}

#[test]
fn the_typed_article_decides_the_gender() {
    // "die See" is the sea, though the AI thought of "der See", the lake.
    let c = build(noun_answer(Some(De::Masculine), None), "die See", "mar");
    assert_eq!(c.grammar, noun(Some(De::Feminine), None));

    // Without an article there is no gender, whatever the AI guessed.
    let c = build(noun_answer(Some(De::Neuter), Some(Es::Feminine)), "Deutschland", "España");
    assert_eq!(c.grammar, noun(None, None));
    assert_eq!(display(Some(&c.grammar), Lang::De, &c.de), "Deutschland");

    // A capital article belongs to a name.
    let c = build(noun_answer(None, Some(Es::Feminine)), "Der Spiegel", "La Habana");
    assert_eq!((c.grammar, c.es.as_str()), (noun(None, None), "La Habana"));
}

#[test]
fn the_ai_tells_apart_genders_that_share_an_article() {
    let c = build(noun_answer(Some(De::Plural), Some(Es::FemininePlural)), "die Leute", "las gafas");
    assert_eq!(c.grammar, noun(Some(De::Plural), Some(Es::FemininePlural)));
    assert_eq!(display(Some(&c.grammar), Lang::De, &c.de), "die Leute");

    for guess in [Es::Feminine, Es::FeminineWithEl] {
        let c = build(noun_answer(None, Some(guess)), "das Wasser", "el agua");
        assert_eq!(c.grammar, noun(Some(De::Neuter), Some(Es::FeminineWithEl)));
        assert_eq!(display(Some(&c.grammar), Lang::Es, &c.es), "el agua");
    }
    let c = build(noun_answer(None, None), "", "el libro");
    assert_eq!(c.grammar, noun(None, Some(Es::Masculine)));
}

fn json(v: &impl Serialize) -> String {
    serde_json::to_string(v).unwrap()
}

#[test]
fn sends_the_article_apart() {
    assert_eq!(json(&Term::new("Leute", Some(De::Plural))), r#"{"word":"Leute","article":"die","gender":"plural"}"#);
    assert_eq!(
        json(&Term::new("agua", Some(Es::FeminineWithEl))),
        r#"{"word":"agua","article":"el","gender":"feminine_with_el"}"#
    );
    assert_eq!(json(&Term::<De>::new("gehen", None)), r#"{"word":"gehen"}"#);
}

#[test]
fn stores_readable_json() {
    assert_eq!(json(&Grammar::Phrase), r#""phrase""#);
    assert_eq!(json(&Grammar::Preposition(PrepositionGrammar { de: Some(GermanCase::AccusativeOrDative) })), r#"{"preposition":{"de":"accusative_or_dative"}}"#);
    assert_eq!(json(&Grammar::empty(Category::Verb)), r#"{"verb":{}}"#);
    assert_eq!(
        json(&noun(Some(De::Masculine), Some(Es::FeminineWithEl))),
        r#"{"noun":{"de":"masculine","es":"feminine_with_el"}}"#
    );
}

#[test]
fn rejects_invalid_stored_forms() {
    let five = r#"{"verb":{"de":{"present":{"first_singular":"a","second_singular":"b","third_singular":"c","first_plural":"d","second_plural":"e"}}}}"#;
    assert!(serde_json::from_str::<Grammar>(five).is_err());
    let empty = r#"{"verb":{"de":{"present":{"first_singular":"","second_singular":"b","third_singular":"c","first_plural":"d","second_plural":"e","third_plural":"x"}}}}"#;
    assert!(serde_json::from_str::<Grammar>(empty).is_err());
}

#[test]
fn round_trips_through_the_database() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    let g = noun(Some(De::Neuter), Some(Es::FeminineWithEl));
    let back: Grammar = conn.query_row("SELECT ?1", [&g], |r| r.get(0)).unwrap();
    assert_eq!(back, g);
    let broken: rusqlite::Result<Grammar> = conn.query_row(r#"SELECT '{"noun":1}'"#, [], |r| r.get(0));
    assert!(broken.is_err(), "a broken column is an error, not an unclassified word");
}

#[test]
fn a_class_without_grammar_is_never_chosen() {
    assert_eq!(Classification::from_columns(None, true), Classification::Unclassified);
    let c = Classification::from_columns(Some(Grammar::Phrase), true);
    assert_eq!((c.chosen(), c.columns()), (Some(Category::Phrase), (Some(&Grammar::Phrase), true)));
}
