use std::collections::{HashMap, HashSet};

use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use chrono::NaiveDate;
use rand::{seq::SliceRandom, Rng, RngExt};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use crate::{
    auth::CurrentUser,
    config::Lang,
    db,
    error::{AppError, AppResult},
    grammar::{
        self, Agreement, Category, Comparison, Conjugation, Degree, Forms, Gender, GenderNumber, GermanCase,
        GermanGender, Grammar, Person, Tense, WordOrder,
    },
    today,
    words::Distractors,
    AppState,
};

pub const QUIZ_LEN: usize = 10;
const OPTIONS: usize = 5;
/// A question with fewer options than this is too easy to count; it is skipped. Questions with
/// fixed options are the exception: German has exactly three articles.
const MIN_OPTIONS: usize = 4;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/quiz", get(state_today))
        .route("/api/quiz/start", post(start))
        .route("/api/quiz/answer", post(answer))
}

/// What a question asks. Stored with each attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Kind {
    /// Czech prompt, answer in the learned language.
    ToTarget,
    /// Learned-language prompt, answer in Czech.
    ToCs,
    /// A German noun without its article; pick der, die or das.
    Article,
    /// A pronoun and an infinitive; pick the verb form in this tense.
    Conjugation { tense: Tense },
    /// A German adjective; pick its comparative or superlative.
    Comparison { degree: Degree },
    /// A Spanish noun phrase and an adjective; pick the form that agrees.
    Agreement,
    /// A German preposition; pick the case it takes.
    Case,
    /// A German conjunction; pick the clause with the right word order.
    WordOrder,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Translation {
    ToTarget,
    ToCs,
}

impl From<Translation> for Kind {
    fn from(t: Translation) -> Kind {
        match t {
            Translation::ToTarget => Kind::ToTarget,
            Translation::ToCs => Kind::ToCs,
        }
    }
}

/// A question a word could get, before it is built.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pick {
    Translation(Translation),
    Grammar,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Question {
    pub word_id: i64,
    #[serde(flatten)]
    pub kind: Kind,
    pub prompt: String,
    pub options: Vec<String>,
    pub answer: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Answer {
    choice: usize,
    correct: bool,
}

/// A word as the quiz of one learned language sees it.
#[derive(Clone, Debug)]
pub struct QuizWord {
    pub id: i64,
    pub date: NaiveDate,
    pub cs: String,
    pub learning: Lang,
    /// In the learned language as stored: a noun of known gender without its article.
    pub word: String,
    pub distractors_cs: Vec<String>,
    pub distractors_target: Vec<String>,
    /// None until the word is classified.
    pub grammar: Option<Grammar>,
}

impl QuizWord {
    /// In the learned language as shown: a noun with its article.
    fn target(&self) -> String {
        grammar::display(self.grammar.as_ref(), self.learning, &self.word)
    }

    fn category(&self) -> Option<Category> {
        self.grammar.as_ref().map(Grammar::category)
    }

    /// The grammar question this word can get in the learned language, if any.
    fn drill(&self) -> Option<Drill<'_>> {
        match (self.grammar.as_ref()?, self.learning) {
            // Spanish el or la would be a coin toss, and a plural-only noun is always "die".
            (Grammar::Noun(n), Lang::De) => n.de.filter(|g| *g != GermanGender::Plural).map(Drill::Article),
            (g @ Grammar::Verb(_), lang) => g.conjugation(lang).map(Drill::Conjugation),
            (Grammar::Adjective(a), Lang::De) => a.de.as_ref().map(Drill::Comparison),
            (Grammar::Adjective(a), Lang::Es) => a.es.as_ref().map(Drill::Agreement),
            (Grammar::Preposition(p), Lang::De) => p.de.map(Drill::Case),
            (Grammar::Conjunction(c), Lang::De) => c.de.map(Drill::WordOrder),
            _ => None,
        }
    }
}

/// What a grammar question asks about, with what it needs to know.
enum Drill<'a> {
    Article(GermanGender),
    Conjugation(&'a Conjugation),
    Comparison(&'a Comparison),
    Agreement(&'a Agreement),
    Case(GermanCase),
    WordOrder(WordOrder),
}

/// Per-word history of one user: (misses, hits).
pub type History = HashMap<i64, (u32, u32)>;

fn norm(s: &str) -> String {
    s.trim().to_lowercase()
}

/// Picks up to QUIZ_LEN questions, weighted toward new and missed words, no repeats. Every word
/// can be asked in both directions; a word with grammar to ask about (see `QuizWord::drill`)
/// can also get a grammar question, so it comes up a little more often. A grammar question is
/// the only question about its word in that quiz, because a translation of the same word would
/// give its answer away. For the same reason a noun asked for its article is never a wrong
/// option elsewhere.
pub fn build_questions(words: &[QuizWord], history: &History, today: NaiveDate, rng: &mut impl Rng) -> Vec<Question> {
    let mut keyed: Vec<(f64, &QuizWord, Pick)> = Vec::new();
    for w in words {
        let age = (today - w.date).num_days().max(0) as f64;
        let (misses, hits) = history.get(&w.id).copied().unwrap_or((0, 0));
        let recency = if age <= 3.0 { 3.0 } else if age <= 14.0 { 1.0 } else { 0.0 };
        let weight = 1.0 + recency + 3.0 * misses as f64 / (1.0 + hits as f64);
        let mut picks = vec![Pick::Translation(Translation::ToTarget), Pick::Translation(Translation::ToCs)];
        if w.drill().is_some() {
            picks.push(Pick::Grammar);
        }
        for pick in picks {
            // Efraimidis-Spirakis: key = u^(1/w); the largest keys win.
            let u: f64 = rng.random_range(f64::EPSILON..1.0);
            keyed.push((u.powf(1.0 / weight), w, pick));
        }
    }
    keyed.sort_by(|a, b| b.0.total_cmp(&a.0));

    // First pass: grammar questions are built at once, translations only get a slot, because
    // their wrong options depend on which nouns end up asked for their article.
    // Word id -> whether its question so far is a grammar one.
    let mut asked: HashMap<i64, bool> = HashMap::new();
    let mut slots: Vec<Result<Question, (&QuizWord, Translation)>> = Vec::new();
    for (_, w, pick) in keyed {
        if slots.len() == QUIZ_LEN {
            break;
        }
        let grammar = pick == Pick::Grammar;
        if asked.get(&w.id).is_some_and(|&before| before || grammar) {
            continue;
        }
        let slot = match pick {
            Pick::Translation(t) => Some(Err((w, t))),
            Pick::Grammar => grammar_question(w, rng).map(Ok),
        };
        if let Some(slot) = slot {
            asked.insert(w.id, grammar);
            slots.push(slot);
        }
    }
    let asked_for_article: HashSet<i64> = slots
        .iter()
        .filter_map(|s| s.as_ref().ok().filter(|q| q.kind == Kind::Article).map(|q| q.word_id))
        .collect();
    let pool: Vec<&QuizWord> = words.iter().filter(|o| !asked_for_article.contains(&o.id)).collect();
    slots
        .into_iter()
        .filter_map(|slot| match slot {
            Ok(q) => Some(q),
            Err((w, t)) => translation_question(w, t, &pool, rng),
        })
        .collect()
}

/// Wrong options come from other words of the same class first, then the AI's distractors,
/// then any other word.
fn translation_question(w: &QuizWord, t: Translation, words: &[&QuizWord], rng: &mut impl Rng) -> Option<Question> {
    let side = |o: &QuizWord| -> String {
        match t {
            Translation::ToCs => o.cs.clone(),
            Translation::ToTarget => o.target(),
        }
    };
    let (prompt, correct, fallback) = match t {
        Translation::ToCs => (w.target(), w.cs.clone(), &w.distractors_cs),
        Translation::ToTarget => (w.cs.clone(), w.target(), &w.distractors_target),
    };
    let (mut alike, mut unlike): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    for o in words.iter().filter(|o| o.id != w.id) {
        if w.category().is_none() || o.category() == w.category() {
            alike.push(side(o));
        } else {
            unlike.push(side(o));
        }
    }
    let mut fallback = fallback.clone();
    alike.shuffle(rng);
    fallback.shuffle(rng);
    unlike.shuffle(rng);
    let wrong = alike.into_iter().chain(fallback).chain(unlike);
    with_options(w.id, t.into(), prompt, &correct, wrong, rng)
}

fn grammar_question(w: &QuizWord, rng: &mut impl Rng) -> Option<Question> {
    match w.drill()? {
        Drill::Article(gender) => {
            let articles = ["der", "die", "das"];
            let options = articles.iter().map(|a| format!("{a} {}", w.word)).collect();
            fixed(w.id, Kind::Article, w.word.clone(), options, articles.iter().position(|a| *a == gender.article())?)
        }
        Drill::Conjugation(c) => conjugation_question(w, c, rng),
        Drill::Comparison(c) => comparison_question(w, c, rng),
        Drill::Agreement(a) => agreement_question(w, a, rng),
        Drill::Case(case) => {
            let options = GermanCase::ALL.iter().map(|c| case_name(*c).to_string()).collect();
            fixed(w.id, Kind::Case, w.word.clone(), options, GermanCase::ALL.iter().position(|c| *c == case)?)
        }
        Drill::WordOrder(order) => {
            // The same clause after the conjunction in each order; the verb first is always wrong.
            let options = vec![
                format!("…, {} ich bin heute müde", w.word),
                format!("…, {} ich heute müde bin", w.word),
                format!("…, {} bin ich heute müde", w.word),
            ];
            let answer = match order {
                WordOrder::Unchanged => 0,
                WordOrder::VerbLast => 1,
            };
            fixed(w.id, Kind::WordOrder, w.word.clone(), options, answer)
        }
    }
}

/// A question with its options in a fixed order, the same for every word ("der, die, das").
fn fixed(word_id: i64, kind: Kind, prompt: String, options: Vec<String>, answer: usize) -> Option<Question> {
    Some(Question { word_id, kind, prompt, options, answer })
}

/// What German calls the case, as an option.
fn case_name(case: GermanCase) -> &'static str {
    match case {
        GermanCase::Accusative => "Akkusativ",
        GermanCase::Dative => "Dativ",
        GermanCase::Genitive => "Genitiv",
        GermanCase::AccusativeOrDative => "Akkusativ oder Dativ",
    }
}

/// "wir … (gehen)", answered with "gehen". The present is asked twice as often as each other
/// tense. Wrong options: for a German perfect, first the same person with the other auxiliary
/// ("habe gegangen" for "bin gegangen"), then the other persons' forms, then other tenses.
fn conjugation_question(w: &QuizWord, c: &Conjugation, rng: &mut impl Rng) -> Option<Question> {
    let tickets: Vec<(Tense, &Forms)> = c
        .tenses()
        .flat_map(|(t, f)| std::iter::repeat_n((t, f), if t == Tense::Present { 2 } else { 1 }))
        .collect();
    let (tense, forms) = tickets[rng.random_range(0..tickets.len())];
    let person = Person::ALL[rng.random_range(0..Person::ALL.len())];
    let correct = forms.get(person);

    let swapped = (tense == Tense::Perfect && w.learning == Lang::De).then(|| swap_auxiliary(correct, person)).flatten();
    let mut same: Vec<String> = forms.all().filter(|(p, _)| *p != person).map(|(_, f)| f.to_string()).collect();
    let mut rest: Vec<String> =
        c.tenses().filter(|(t, _)| *t != tense).flat_map(|(_, f)| f.all().map(|(_, x)| x.to_string())).collect();
    same.shuffle(rng);
    rest.shuffle(rng);
    let wrong = swapped.into_iter().chain(same).chain(rest);
    let prompt = format!("{} … ({})", pronoun(w.learning, person), w.word);
    with_options(w.id, Kind::Conjugation { tense }, prompt, correct, wrong, rng)
}

/// "müde", answered with "müder" or "am müdesten". The wrong options are the other degrees and
/// the forms an English speaker would build: "mehr müde", "am meisten müde".
fn comparison_question(w: &QuizWord, c: &Comparison, rng: &mut impl Rng) -> Option<Question> {
    let degree = if rng.random_bool(0.5) { Degree::Comparative } else { Degree::Superlative };
    let other = match degree {
        Degree::Comparative => Degree::Superlative,
        Degree::Superlative => Degree::Comparative,
    };
    let wrong = [c.get(other).to_string(), w.word.clone(), format!("mehr {}", w.word), format!("am meisten {}", w.word)];
    with_options(w.id, Kind::Comparison { degree }, w.word.clone(), c.get(degree), wrong.into_iter(), rng)
}

/// "unas chicas … (cansado)", answered with "cansadas". Skipped for an adjective with fewer
/// than four different forms ("feliz", "felices"), where it would be too easy.
fn agreement_question(w: &QuizWord, a: &Agreement, rng: &mut impl Rng) -> Option<Question> {
    let g = GenderNumber::ALL[rng.random_range(0..GenderNumber::ALL.len())];
    let noun = match g {
        GenderNumber::MasculineSingular => "un chico",
        GenderNumber::FeminineSingular => "una chica",
        GenderNumber::MasculinePlural => "unos chicos",
        GenderNumber::FemininePlural => "unas chicas",
    };
    let wrong = GenderNumber::ALL.into_iter().filter(|o| *o != g).map(|o| a.get(o).to_string());
    with_options(w.id, Kind::Agreement, format!("{noun} … ({})", w.word), a.get(g), wrong, rng)
}

/// "bin gegangen" -> "habe gegangen" and back, for the same person. None when the form doesn't
/// start with that person's form of haben or sein.
fn swap_auxiliary(form: &str, person: Person) -> Option<String> {
    let (haben, sein) = match person {
        Person::FirstSingular => ("habe", "bin"),
        Person::SecondSingular => ("hast", "bist"),
        Person::ThirdSingular => ("hat", "ist"),
        Person::FirstPlural | Person::ThirdPlural => ("haben", "sind"),
        Person::SecondPlural => ("habt", "seid"),
    };
    let (aux, rest) = form.split_once(' ')?;
    let other = if aux == haben {
        sein
    } else if aux == sein {
        haben
    } else {
        return None;
    };
    Some(format!("{other} {rest}"))
}

/// The subject pronoun shown in a conjugation question. German "sie" is glossed, because
/// alone it could also mean "she".
fn pronoun(lang: Lang, person: Person) -> &'static str {
    match (lang, person) {
        (Lang::De, Person::FirstSingular) => "ich",
        (Lang::De, Person::SecondSingular) => "du",
        (Lang::De, Person::ThirdSingular) => "er",
        (Lang::De, Person::FirstPlural) => "wir",
        (Lang::De, Person::SecondPlural) => "ihr",
        (Lang::De, Person::ThirdPlural) => "sie (oni)",
        (Lang::Es, Person::FirstSingular) => "yo",
        (Lang::Es, Person::SecondSingular) => "tú",
        (Lang::Es, Person::ThirdSingular) => "él",
        (Lang::Es, Person::FirstPlural) => "nosotros",
        (Lang::Es, Person::SecondPlural) => "vosotros",
        (Lang::Es, Person::ThirdPlural) => "ellos",
    }
}

/// Takes distinct wrong options in order until there are enough, then puts the correct one at
/// a random place. None when the question would have too few options to count.
fn with_options(
    word_id: i64,
    kind: Kind,
    prompt: String,
    correct: &str,
    wrong: impl Iterator<Item = String>,
    rng: &mut impl Rng,
) -> Option<Question> {
    let mut seen: HashSet<String> = HashSet::from([norm(correct)]);
    let mut options: Vec<String> = Vec::new();
    for cand in wrong {
        if options.len() == OPTIONS - 1 {
            break;
        }
        if !cand.trim().is_empty() && seen.insert(norm(&cand)) {
            options.push(cand.trim().to_string());
        }
    }
    if options.len() + 1 < MIN_OPTIONS {
        return None;
    }
    let answer = rng.random_range(0..=options.len());
    options.insert(answer, correct.to_string());
    Some(Question { word_id, kind, prompt, options, answer })
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Empty,
    Ready,
    InProgress,
    Done,
}

#[derive(Serialize)]
struct CurrentQuestion {
    #[serde(flatten)]
    kind: Kind,
    prompt: String,
    options: Vec<String>,
}

#[derive(Serialize)]
struct ReviewItem {
    word_id: i64,
    #[serde(flatten)]
    kind: Kind,
    prompt: String,
    options: Vec<String>,
    answer: usize,
    choice: Option<usize>,
}

#[derive(Serialize)]
struct PartnerResult {
    name: String,
    learning: Lang,
    score: Option<i64>,
    total: Option<i64>,
    finished: bool,
}

#[derive(Serialize)]
struct QuizState {
    /// The attempt this state describes; answers are sent against it, so a quiz started
    /// before midnight can still be finished after.
    attempt_id: Option<i64>,
    date: String,
    status: Status,
    learning: Lang,
    index: usize,
    total: usize,
    score: i64,
    /// Correctness of each answered question, in order.
    results: Vec<bool>,
    question: Option<CurrentQuestion>,
    review: Vec<ReviewItem>,
    partners: Vec<PartnerResult>,
}

struct Attempt {
    id: i64,
    date: String,
    questions: Vec<Question>,
    answers: Vec<Answer>,
    score: i64,
}

fn query_attempt(
    conn: &rusqlite::Connection,
    filter: &str,
    params: impl rusqlite::Params,
) -> AppResult<Option<Attempt>> {
    let row = conn
        .query_row(
            &format!("SELECT id, date, questions, answers, score FROM quiz_attempts WHERE {filter}"),
            params,
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            },
        )
        .optional()?;
    row.map(|(id, date, q, a, score)| {
        Ok(Attempt { id, date, questions: serde_json::from_str(&q)?, answers: serde_json::from_str(&a)?, score })
    })
    .transpose()
}

fn load_attempt(conn: &rusqlite::Connection, user_id: i64, date: &str) -> AppResult<Option<Attempt>> {
    query_attempt(conn, "user_id = ?1 AND date = ?2", (user_id, date))
}

fn load_attempt_by_id(conn: &rusqlite::Connection, user_id: i64, id: i64) -> AppResult<Option<Attempt>> {
    query_attempt(conn, "user_id = ?1 AND id = ?2", (user_id, id))
}

fn word_count(conn: &rusqlite::Connection) -> AppResult<i64> {
    Ok(conn.query_row("SELECT COUNT(*) FROM words", [], |r| r.get(0))?)
}

fn build_state(state: &AppState, user: &CurrentUser, date: &str) -> AppResult<QuizState> {
    let date = date.to_string();
    let conn = state.db.conn();
    let attempt = load_attempt(&conn, user.id, &date)?;

    let mut partners = Vec::new();
    let mut stmt = conn.prepare(
        "SELECT u.name, u.learning, a.score, a.total, a.finished_at IS NOT NULL
         FROM users u LEFT JOIN quiz_attempts a ON a.user_id = u.id AND a.date = ?2
         WHERE u.id != ?1 ORDER BY u.name",
    )?;
    let rows = stmt.query_map((user.id, &date), |r| {
        Ok(PartnerResult {
            name: r.get(0)?,
            learning: Lang::parse(&r.get::<_, String>(1)?).unwrap_or(Lang::De),
            score: r.get(2)?,
            total: r.get(3)?,
            finished: r.get::<_, Option<bool>>(4)?.unwrap_or(false),
        })
    })?;
    for p in rows {
        partners.push(p?);
    }

    let mut st = QuizState {
        attempt_id: attempt.as_ref().map(|a| a.id),
        date,
        status: Status::Ready,
        learning: user.learning,
        index: 0,
        total: 0,
        score: 0,
        results: vec![],
        question: None,
        review: vec![],
        partners,
    };
    match attempt {
        None => {
            if word_count(&conn)? == 0 {
                st.status = Status::Empty;
            }
        }
        Some(a) => {
            st.index = a.answers.len();
            st.total = a.questions.len();
            st.score = a.score;
            st.results = a.answers.iter().map(|x| x.correct).collect();
            if let Some(q) = a.questions.get(a.answers.len()) {
                st.status = Status::InProgress;
                st.question =
                    Some(CurrentQuestion { kind: q.kind, prompt: q.prompt.clone(), options: q.options.clone() });
            } else {
                st.status = Status::Done;
                st.review = a
                    .questions
                    .iter()
                    .enumerate()
                    .map(|(i, q)| ReviewItem {
                        word_id: q.word_id,
                        kind: q.kind,
                        prompt: q.prompt.clone(),
                        options: q.options.clone(),
                        answer: q.answer,
                        choice: a.answers.get(i).map(|x| x.choice),
                    })
                    .collect();
            }
        }
    }
    Ok(st)
}

async fn state_today(user: CurrentUser, State(state): State<AppState>) -> AppResult<Json<QuizState>> {
    Ok(Json(build_state(&state, &user, &today().to_string())?))
}

fn load_quiz_words(conn: &rusqlite::Connection, learning: Lang) -> AppResult<Vec<QuizWord>> {
    let col = match learning {
        Lang::De => "de",
        Lang::Es => "es",
    };
    let mut stmt = conn.prepare(&format!("SELECT id, date, cs, {col}, distractors, grammar FROM words"))?;
    let rows = stmt.query_map([], |r| {
        let d: Distractors = serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default();
        Ok(QuizWord {
            id: r.get(0)?,
            date: NaiveDate::parse_from_str(&r.get::<_, String>(1)?, "%Y-%m-%d").unwrap_or_else(|_| today()),
            cs: r.get(2)?,
            learning,
            word: r.get(3)?,
            distractors_cs: d.cs,
            distractors_target: match learning {
                Lang::De => d.de,
                Lang::Es => d.es,
            },
            grammar: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn load_history(conn: &rusqlite::Connection, user_id: i64) -> AppResult<History> {
    let mut stmt = conn.prepare(
        "SELECT word_id, SUM(correct = 0), SUM(correct = 1) FROM quiz_answers
         WHERE user_id = ?1 AND answered_at > ?2 GROUP BY word_id",
    )?;
    let since = db::now() - 60 * 86_400;
    let rows = stmt.query_map((user_id, since), |r| Ok((r.get::<_, i64>(0)?, (r.get::<_, u32>(1)?, r.get::<_, u32>(2)?))))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

async fn start(user: CurrentUser, State(state): State<AppState>) -> AppResult<Json<QuizState>> {
    let date = today().to_string();
    {
        let conn = state.db.conn();
        if load_attempt(&conn, user.id, &date)?.is_none() {
            let words = load_quiz_words(&conn, user.learning)?;
            if words.is_empty() {
                return Err(AppError::BadRequest("Zatím nemáte žádná slova.".into()));
            }
            let history = load_history(&conn, user.id)?;
            let questions = build_questions(&words, &history, today(), &mut rand::rng());
            if questions.is_empty() {
                return Err(AppError::BadRequest(
                    "Kvíz se ještě chystá. Počkejte, až AI dopíše příklady, nebo přidejte další slovo.".into(),
                ));
            }
            conn.execute(
                "INSERT INTO quiz_attempts (user_id, date, questions, total, started_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                (user.id, &date, serde_json::to_string(&questions)?, questions.len() as i64, db::now()),
            )?;
        }
    }
    Ok(Json(build_state(&state, &user, &date)?))
}

#[derive(Deserialize)]
struct AnswerRequest {
    /// Older clients omit it; then today's attempt is used.
    #[serde(default)]
    attempt_id: Option<i64>,
    index: usize,
    choice: usize,
}

#[derive(Serialize)]
struct AnswerResponse {
    correct: bool,
    answer: usize,
    state: QuizState,
}

async fn answer(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(req): Json<AnswerRequest>,
) -> AppResult<Json<AnswerResponse>> {
    let (correct, answer, date) = {
        let conn = state.db.conn();
        let found = match req.attempt_id {
            Some(id) => load_attempt_by_id(&conn, user.id, id)?,
            None => load_attempt(&conn, user.id, &today().to_string())?,
        };
        let mut a = found.ok_or_else(|| AppError::BadRequest("Kvíz ještě nezačal.".into()))?;
        let date = a.date.clone();
        let q = a
            .questions
            .get(req.index)
            .cloned()
            .ok_or_else(|| AppError::BadRequest("Neplatná otázka.".into()))?;
        if req.index < a.answers.len() {
            // Already answered (double tap or retry): report the stored result.
            let prev = &a.answers[req.index];
            (prev.correct, q.answer, date)
        } else if req.index > a.answers.len() {
            return Err(AppError::BadRequest("Otázky jdou popořadě.".into()));
        } else {
            if req.choice >= q.options.len() {
                return Err(AppError::BadRequest("Neplatná odpověď.".into()));
            }
            let correct = req.choice == q.answer;
            a.answers.push(Answer { choice: req.choice, correct });
            if correct {
                a.score += 1;
            }
            let finished = a.answers.len() == a.questions.len();
            let now = db::now();
            conn.execute(
                "UPDATE quiz_attempts SET answers = ?2, score = ?3,
                    finished_at = CASE WHEN ?4 THEN ?5 ELSE NULL END WHERE id = ?1",
                (a.id, serde_json::to_string(&a.answers)?, a.score, finished, now),
            )?;
            conn.execute(
                "INSERT INTO quiz_answers (attempt_id, user_id, word_id, correct, answered_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                (a.id, user.id, q.word_id, correct, now),
            )?;
            (correct, q.answer, date)
        }
    };
    Ok(Json(AnswerResponse { correct, answer, state: build_state(&state, &user, &date)? }))
}

#[cfg(test)]
mod tests {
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
}
