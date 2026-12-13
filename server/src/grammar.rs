//! Word classes and the grammar stored with each word, in German and Spanish: the gender of
//! nouns, the conjugation of verbs, the forms of adjectives, the case a German preposition takes
//! and the word order after a German conjunction.
//!
//! A word's class and its grammar are one value, so a noun can't carry a conjugation, a verb
//! can't carry a gender and a Spanish noun can't be neuter. The `grammar` column holds it as
//! JSON; NULL means the word hasn't been classified yet:
//!
//! ```text
//! {"noun":{"de":"masculine","es":"feminine_with_el"}}
//! {"verb":{"de":{"present":{"first_singular":"gehe","second_singular":"gehst",…},"past":{…},"perfect":{…}},"es":{…}}}
//! {"adjective":{"de":{"comparative":"müder","superlative":"am müdesten"},"es":{"masculine_singular":"cansado",…}}}
//! {"preposition":{"de":"dative"}}
//! {"conjunction":{"de":"verb_last"}}
//! "adverb", "pronoun", "numeral", "particle", "interjection", "phrase"
//! ```
//!
//! A noun's gender comes from the article typed with it ("der Tisch"); the AI only tells apart
//! the genders that share an article ("die": feminine or plural-only, "el": masculine or
//! "el agua"). Once classified, the noun is stored without its article and `Term` puts it back
//! from the gender, so the two can't disagree. A noun typed without an article has no gender.
//!
//! The AI's forms come in through the lenient `Raw*` types; `build` keeps what is complete.

use std::fmt;

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use serde::{Deserialize, Serialize};

use crate::config::Lang;

/// The ten Czech word classes, plus `Phrase` for a multi-word expression ("Guten Appetit").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Noun,
    Verb,
    Adjective,
    Adverb,
    Pronoun,
    Numeral,
    Preposition,
    Conjunction,
    Particle,
    Interjection,
    Phrase,
}

impl Category {
    pub const ALL: [Category; 11] = [
        Category::Noun,
        Category::Verb,
        Category::Adjective,
        Category::Adverb,
        Category::Pronoun,
        Category::Numeral,
        Category::Preposition,
        Category::Conjunction,
        Category::Particle,
        Category::Interjection,
        Category::Phrase,
    ];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grammar {
    Noun(NounGrammar),
    // Boxed: three tables of six forms make this variant far larger than the others.
    Verb(Box<VerbGrammar>),
    Adjective(AdjectiveGrammar),
    Adverb,
    Pronoun,
    Numeral,
    Preposition(PrepositionGrammar),
    Conjunction(ConjunctionGrammar),
    Particle,
    Interjection,
    Phrase,
}

impl Grammar {
    pub fn category(&self) -> Category {
        match self {
            Grammar::Noun(_) => Category::Noun,
            Grammar::Verb(_) => Category::Verb,
            Grammar::Adjective(_) => Category::Adjective,
            Grammar::Adverb => Category::Adverb,
            Grammar::Pronoun => Category::Pronoun,
            Grammar::Numeral => Category::Numeral,
            Grammar::Preposition(_) => Category::Preposition,
            Grammar::Conjunction(_) => Category::Conjunction,
            Grammar::Particle => Category::Particle,
            Grammar::Interjection => Category::Interjection,
            Grammar::Phrase => Category::Phrase,
        }
    }

    /// A class with nothing known about it yet: what a person's pick stores until the AI
    /// fills in the rest.
    pub fn empty(category: Category) -> Self {
        match category {
            Category::Noun => Grammar::Noun(NounGrammar::default()),
            Category::Verb => Grammar::Verb(Box::default()),
            Category::Adjective => Grammar::Adjective(AdjectiveGrammar::default()),
            Category::Adverb => Grammar::Adverb,
            Category::Pronoun => Grammar::Pronoun,
            Category::Numeral => Grammar::Numeral,
            Category::Preposition => Grammar::Preposition(PrepositionGrammar::default()),
            Category::Conjunction => Grammar::Conjunction(ConjunctionGrammar::default()),
            Category::Particle => Grammar::Particle,
            Category::Interjection => Grammar::Interjection,
            Category::Phrase => Grammar::Phrase,
        }
    }

    pub fn german_gender(&self) -> Option<GermanGender> {
        match self {
            Grammar::Noun(n) => n.de,
            _ => None,
        }
    }

    pub fn spanish_gender(&self) -> Option<SpanishGender> {
        match self {
            Grammar::Noun(n) => n.es,
            _ => None,
        }
    }

    pub fn conjugation(&self, lang: Lang) -> Option<&Conjugation> {
        match (self, lang) {
            (Grammar::Verb(v), Lang::De) => v.de.as_ref(),
            (Grammar::Verb(v), Lang::Es) => v.es.as_ref(),
            _ => None,
        }
    }
}

/// Only `to_sql` writes the column, so a value that doesn't parse is a bug, not data to skip.
impl FromSql for Grammar {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        serde_json::from_str(value.as_str()?).map_err(|e| FromSqlError::Other(Box::new(e)))
    }
}

impl ToSql for Grammar {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        let json = serde_json::to_string(self).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        Ok(ToSqlOutput::from(json))
    }
}

/// A word's class and who picked it, read from the `grammar` and `category_chosen` columns.
#[derive(Clone, Debug, PartialEq)]
pub enum Classification {
    /// Not classified yet: a new word, or a changed one whose class the AI decides again.
    Unclassified,
    /// The AI picked the class; it is decided again when the word changes.
    ByAi(Grammar),
    /// A person picked the class; the AI only fills in its grammar.
    ByPerson(Grammar),
}

impl Classification {
    /// The schema's CHECK keeps `category_chosen` 0 while `grammar` is NULL.
    pub fn from_columns(grammar: Option<Grammar>, chosen: bool) -> Self {
        match (grammar, chosen) {
            (None, _) => Classification::Unclassified,
            (Some(g), false) => Classification::ByAi(g),
            (Some(g), true) => Classification::ByPerson(g),
        }
    }

    /// The values of the `grammar` and `category_chosen` columns.
    pub fn columns(&self) -> (Option<&Grammar>, bool) {
        match self {
            Classification::Unclassified => (None, false),
            Classification::ByAi(g) => (Some(g), false),
            Classification::ByPerson(g) => (Some(g), true),
        }
    }

    pub fn grammar(&self) -> Option<&Grammar> {
        self.columns().0
    }

    /// The class a person picked; None leaves it to the AI.
    pub fn chosen(&self) -> Option<Category> {
        match self {
            Classification::ByPerson(g) => Some(g.category()),
            _ => None,
        }
    }
}

/// A gender is missing for a noun used without an article ("Deutschland").
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NounGrammar {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub de: Option<GermanGender>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub es: Option<SpanishGender>,
}

/// The gender of a noun in one language, which decides its article.
pub trait Gender: Copy + Serialize {
    /// The article shown in front of the noun.
    fn article(self) -> &'static str;

    /// The gender a typed article gives. Where two genders share the article, the AI's guess
    /// picks between them.
    fn from_article(article: &str, guess: Option<Self>) -> Option<Self>;
}

/// `Plural` marks nouns used only in the plural ("die Leute").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GermanGender {
    Masculine,
    Feminine,
    Neuter,
    Plural,
}

impl GermanGender {
    pub const ALL: [GermanGender; 4] =
        [GermanGender::Masculine, GermanGender::Feminine, GermanGender::Neuter, GermanGender::Plural];
}

impl Gender for GermanGender {
    fn article(self) -> &'static str {
        match self {
            GermanGender::Masculine => "der",
            GermanGender::Feminine | GermanGender::Plural => "die",
            GermanGender::Neuter => "das",
        }
    }

    fn from_article(article: &str, guess: Option<Self>) -> Option<Self> {
        match article {
            "der" => Some(GermanGender::Masculine),
            "das" => Some(GermanGender::Neuter),
            "die" if guess == Some(GermanGender::Plural) => Some(GermanGender::Plural),
            "die" => Some(GermanGender::Feminine),
            _ => None,
        }
    }
}

/// `FeminineWithEl` is a feminine noun that takes "el" in the singular because it starts with a
/// stressed "a" ("el agua", "el águila"). The plural ones are nouns used only in the plural
/// ("los víveres", "las gafas").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpanishGender {
    Masculine,
    Feminine,
    FeminineWithEl,
    MasculinePlural,
    FemininePlural,
}

impl SpanishGender {
    pub const ALL: [SpanishGender; 5] = [
        SpanishGender::Masculine,
        SpanishGender::Feminine,
        SpanishGender::FeminineWithEl,
        SpanishGender::MasculinePlural,
        SpanishGender::FemininePlural,
    ];
}

impl Gender for SpanishGender {
    fn article(self) -> &'static str {
        match self {
            SpanishGender::Masculine | SpanishGender::FeminineWithEl => "el",
            SpanishGender::Feminine => "la",
            SpanishGender::MasculinePlural => "los",
            SpanishGender::FemininePlural => "las",
        }
    }

    fn from_article(article: &str, guess: Option<Self>) -> Option<Self> {
        let feminine = matches!(guess, Some(SpanishGender::Feminine | SpanishGender::FeminineWithEl));
        match article {
            "el" if feminine => Some(SpanishGender::FeminineWithEl),
            "el" => Some(SpanishGender::Masculine),
            "la" => Some(SpanishGender::Feminine),
            "los" => Some(SpanishGender::MasculinePlural),
            "las" => Some(SpanishGender::FemininePlural),
            _ => None,
        }
    }
}

/// A word as the API returns it, with a noun's article apart so pages can set it off.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Term<G: Gender> {
    /// Without the article for a noun of known gender; otherwise as typed.
    pub word: String,
    #[serde(flatten)]
    pub article: Option<Article<G>>,
}

/// The article together with the gender it comes from.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Article<G: Gender> {
    pub article: &'static str,
    pub gender: G,
}

impl<G: Gender> Term<G> {
    pub fn new(stored: &str, gender: Option<G>) -> Self {
        Term { word: stored.to_string(), article: gender.map(|gender| Article { article: gender.article(), gender }) }
    }
}

impl<G: Gender> fmt::Display for Term<G> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match &self.article {
            Some(a) => write!(f, "{} {}", a.article, self.word),
            None => f.write_str(&self.word),
        }
    }
}

/// The term as people see it, as one string: "der Tisch".
pub fn display(grammar: Option<&Grammar>, lang: Lang, stored: &str) -> String {
    match lang {
        Lang::De => Term::new(stored, grammar.and_then(Grammar::german_gender)).to_string(),
        Lang::Es => Term::new(stored, grammar.and_then(Grammar::spanish_gender)).to_string(),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VerbGrammar {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub de: Option<Conjugation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub es: Option<Conjugation>,
}

/// A verb has at least a present tense; the other tenses are missing when the AI got them wrong.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Conjugation {
    pub present: Forms,
    /// German Präteritum, Spanish pretérito indefinido.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub past: Option<Forms>,
    /// German Perfekt, Spanish pretérito perfecto, with the auxiliary: "bin gegangen", "he ido".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perfect: Option<Forms>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tense {
    Present,
    Past,
    Perfect,
}

impl Conjugation {
    pub fn tense(&self, tense: Tense) -> Option<&Forms> {
        match tense {
            Tense::Present => Some(&self.present),
            Tense::Past => self.past.as_ref(),
            Tense::Perfect => self.perfect.as_ref(),
        }
    }

    /// The tenses this verb has, with their forms.
    pub fn tenses(&self) -> impl Iterator<Item = (Tense, &Forms)> {
        [Tense::Present, Tense::Past, Tense::Perfect].into_iter().filter_map(|t| Some((t, self.tense(t)?)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Person {
    FirstSingular,
    SecondSingular,
    ThirdSingular,
    FirstPlural,
    SecondPlural,
    ThirdPlural,
}

impl Person {
    pub const ALL: [Person; 6] = [
        Person::FirstSingular,
        Person::SecondSingular,
        Person::ThirdSingular,
        Person::FirstPlural,
        Person::SecondPlural,
        Person::ThirdPlural,
    ];
}

/// One form per person, without the subject pronoun.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Forms {
    pub first_singular: Form,
    pub second_singular: Form,
    pub third_singular: Form,
    pub first_plural: Form,
    pub second_plural: Form,
    pub third_plural: Form,
}

impl Forms {
    /// From forms from first person singular to third person plural; None if any is empty.
    #[cfg(test)]
    pub fn new(forms: [&str; 6]) -> Option<Self> {
        RawForms::new(forms).complete()
    }

    pub fn get(&self, person: Person) -> &str {
        let form = match person {
            Person::FirstSingular => &self.first_singular,
            Person::SecondSingular => &self.second_singular,
            Person::ThirdSingular => &self.third_singular,
            Person::FirstPlural => &self.first_plural,
            Person::SecondPlural => &self.second_plural,
            Person::ThirdPlural => &self.third_plural,
        };
        &form.0
    }

    /// Every person's form, from first person singular to third person plural.
    pub fn all(&self) -> impl Iterator<Item = (Person, &str)> {
        Person::ALL.into_iter().map(|p| (p, self.get(p)))
    }
}

/// A word form: never empty, never padded with spaces.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Form(String);

impl TryFrom<String> for Form {
    type Error = &'static str;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        let t = s.trim();
        if t.is_empty() {
            return Err("a word form can't be empty");
        }
        Ok(Form(t.to_string()))
    }
}

impl From<Form> for String {
    fn from(f: Form) -> String {
        f.0
    }
}

/// Missing in a language where the AI gave no complete forms.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AdjectiveGrammar {
    /// Missing also for an adjective that can't be compared ("tot").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub de: Option<Comparison>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub es: Option<Agreement>,
}

/// German comparison; the stored word is the positive ("müde").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Comparison {
    /// "müder"
    pub comparative: Form,
    /// With "am": "am müdesten".
    pub superlative: Form,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Degree {
    Comparative,
    Superlative,
}

impl Comparison {
    pub fn get(&self, degree: Degree) -> &str {
        match degree {
            Degree::Comparative => &self.comparative.0,
            Degree::Superlative => &self.superlative.0,
        }
    }
}

/// The Spanish forms for each gender and number; the stored word is the masculine singular.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Agreement {
    pub masculine_singular: Form,
    pub feminine_singular: Form,
    pub masculine_plural: Form,
    pub feminine_plural: Form,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenderNumber {
    MasculineSingular,
    FeminineSingular,
    MasculinePlural,
    FemininePlural,
}

impl GenderNumber {
    pub const ALL: [GenderNumber; 4] = [
        GenderNumber::MasculineSingular,
        GenderNumber::FeminineSingular,
        GenderNumber::MasculinePlural,
        GenderNumber::FemininePlural,
    ];
}

impl Agreement {
    pub fn get(&self, g: GenderNumber) -> &str {
        let form = match g {
            GenderNumber::MasculineSingular => &self.masculine_singular,
            GenderNumber::FeminineSingular => &self.feminine_singular,
            GenderNumber::MasculinePlural => &self.masculine_plural,
            GenderNumber::FemininePlural => &self.feminine_plural,
        };
        &form.0
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PrepositionGrammar {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub de: Option<GermanCase>,
}

/// The case a German preposition takes. `AccusativeOrDative` is for "in", "auf" and the
/// others that take the accusative for where to and the dative for where.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GermanCase {
    Accusative,
    Dative,
    Genitive,
    AccusativeOrDative,
}

impl GermanCase {
    pub const ALL: [GermanCase; 4] =
        [GermanCase::Accusative, GermanCase::Dative, GermanCase::Genitive, GermanCase::AccusativeOrDative];
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConjunctionGrammar {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub de: Option<WordOrder>,
}

/// The word order after a German conjunction: "und ich bin müde" or "weil ich müde bin".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WordOrder {
    /// "und", "aber", "oder", "denn", "sondern": the clause keeps its usual order.
    Unchanged,
    /// "weil", "dass", "ob", "wenn", "obwohl": the verb goes to the end.
    VerbLast,
}

impl WordOrder {
    pub const ALL: [WordOrder; 2] = [WordOrder::Unchanged, WordOrder::VerbLast];
}

/// A conjugation as the AI sends it: any tense may be missing or incomplete.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RawConjugation {
    #[serde(default)]
    pub present: Option<RawForms>,
    #[serde(default)]
    pub past: Option<RawForms>,
    #[serde(default)]
    pub perfect: Option<RawForms>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RawForms {
    #[serde(default)]
    pub first_singular: String,
    #[serde(default)]
    pub second_singular: String,
    #[serde(default)]
    pub third_singular: String,
    #[serde(default)]
    pub first_plural: String,
    #[serde(default)]
    pub second_plural: String,
    #[serde(default)]
    pub third_plural: String,
}

impl RawForms {
    /// From forms from first person singular to third person plural.
    pub fn new(forms: [&str; 6]) -> Self {
        let [first_singular, second_singular, third_singular, first_plural, second_plural, third_plural] =
            forms.map(String::from);
        RawForms { first_singular, second_singular, third_singular, first_plural, second_plural, third_plural }
    }

    /// None unless every person has a form.
    fn complete(self) -> Option<Forms> {
        let f = |s: String| Form::try_from(s).ok();
        Some(Forms {
            first_singular: f(self.first_singular)?,
            second_singular: f(self.second_singular)?,
            third_singular: f(self.third_singular)?,
            first_plural: f(self.first_plural)?,
            second_plural: f(self.second_plural)?,
            third_plural: f(self.third_plural)?,
        })
    }
}

/// German comparison as the AI sends it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RawComparison {
    #[serde(default)]
    pub comparative: String,
    #[serde(default)]
    pub superlative: String,
}

impl RawComparison {
    fn complete(self) -> Option<Comparison> {
        Some(Comparison { comparative: self.comparative.try_into().ok()?, superlative: self.superlative.try_into().ok()? })
    }
}

/// Spanish adjective forms as the AI sends them.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RawAgreement {
    #[serde(default)]
    pub masculine_singular: String,
    #[serde(default)]
    pub feminine_singular: String,
    #[serde(default)]
    pub masculine_plural: String,
    #[serde(default)]
    pub feminine_plural: String,
}

impl RawAgreement {
    fn complete(self) -> Option<Agreement> {
        Some(Agreement {
            masculine_singular: self.masculine_singular.try_into().ok()?,
            feminine_singular: self.feminine_singular.try_into().ok()?,
            masculine_plural: self.masculine_plural.try_into().ok()?,
            feminine_plural: self.feminine_plural.try_into().ok()?,
        })
    }
}

impl RawConjugation {
    /// None without a complete present; an incomplete other tense is dropped.
    fn complete(self) -> Option<Conjugation> {
        Some(Conjugation {
            present: self.present?.complete()?,
            past: self.past.and_then(RawForms::complete),
            perfect: self.perfect.and_then(RawForms::complete),
        })
    }
}

/// The word class and its grammar as the AI returns them; `build` keeps what fits the class.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Answer {
    pub category: Category,
    /// The AI's guesses, only used to tell apart genders that share an article.
    pub gender_de: Option<GermanGender>,
    pub gender_es: Option<SpanishGender>,
    pub conjugation_de: Option<RawConjugation>,
    pub conjugation_es: Option<RawConjugation>,
    pub comparison_de: Option<RawComparison>,
    pub agreement_es: Option<RawAgreement>,
    pub case_de: Option<GermanCase>,
    pub word_order_de: Option<WordOrder>,
}

impl Answer {
    /// The class alone, with no grammar.
    pub fn bare(category: Category) -> Self {
        Answer {
            category,
            gender_de: None,
            gender_es: None,
            conjugation_de: None,
            conjugation_es: None,
            comparison_de: None,
            agreement_es: None,
            case_de: None,
            word_order_de: None,
        }
    }
}

/// A word's grammar and its terms as they are stored.
#[derive(Debug, PartialEq)]
pub struct Classified {
    pub grammar: Grammar,
    pub de: String,
    pub es: String,
}

/// Builds the grammar from the AI's answer, keeping only what fits the word class. `de` and
/// `es` are the terms as people see them; a noun's article comes off the term.
pub fn build(a: Answer, de: &str, es: &str) -> Classified {
    match a.category {
        Category::Noun => {
            let (gender_de, de) = noun(de, a.gender_de);
            let (gender_es, es) = noun(es, a.gender_es);
            Classified { grammar: Grammar::Noun(NounGrammar { de: gender_de, es: gender_es }), de, es }
        }
        Category::Verb => Classified {
            grammar: Grammar::Verb(Box::new(VerbGrammar {
                de: a.conjugation_de.and_then(RawConjugation::complete),
                es: a.conjugation_es.and_then(RawConjugation::complete),
            })),
            de: de.into(),
            es: es.into(),
        },
        category => {
            let grammar = match category {
                Category::Adjective => Grammar::Adjective(AdjectiveGrammar {
                    de: a.comparison_de.and_then(RawComparison::complete),
                    es: a.agreement_es.and_then(RawAgreement::complete),
                }),
                Category::Preposition => Grammar::Preposition(PrepositionGrammar { de: a.case_de }),
                Category::Conjunction => Grammar::Conjunction(ConjunctionGrammar { de: a.word_order_de }),
                other => Grammar::empty(other),
            };
            Classified { grammar, de: de.trim().into(), es: es.trim().into() }
        }
    }
}

/// The gender the typed article gives and the term without it. Without an article of this
/// language the noun has no gender and keeps the term as typed.
fn noun<G: Gender>(term: &str, guess: Option<G>) -> (Option<G>, String) {
    match split_article(term).and_then(|(article, rest)| Some((G::from_article(article, guess)?, rest))) {
        Some((gender, rest)) => (Some(gender), rest.into()),
        None => (None, term.trim().into()),
    }
}

/// Splits "der Tisch" into ("der", "Tisch"). None when the term doesn't start with a lowercase
/// article: a capital one belongs to a name ("La Habana", "Der Spiegel").
pub fn split_article(term: &str) -> Option<(&str, &str)> {
    const ARTICLES: &[&str] = &["der", "die", "das", "el", "la", "los", "las"];
    let (article, rest) = term.trim().split_once(' ')?;
    let rest = rest.trim();
    (ARTICLES.contains(&article) && !rest.is_empty()).then_some((article, rest))
}

#[cfg(test)]
mod tests {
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
}
