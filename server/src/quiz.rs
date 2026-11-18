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
    today,
    words::Distractors,
    AppState,
};

pub const QUIZ_LEN: usize = 10;
const OPTIONS: usize = 5;
/// A question with fewer options than this is too easy to count; it is skipped.
const MIN_OPTIONS: usize = 4;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/quiz", get(state_today))
        .route("/api/quiz/start", post(start))
        .route("/api/quiz/answer", post(answer))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Czech prompt, answer in the learned language.
    ToTarget,
    /// Learned-language prompt, answer in Czech.
    ToCs,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Question {
    pub word_id: i64,
    pub direction: Direction,
    pub prompt: String,
    pub options: Vec<String>,
    pub answer: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Answer {
    choice: usize,
    correct: bool,
}

#[derive(Clone, Debug)]
pub struct QuizWord {
    pub id: i64,
    pub date: NaiveDate,
    pub cs: String,
    pub target: String,
    pub distractors_cs: Vec<String>,
    pub distractors_target: Vec<String>,
}

/// Per-word history of one user: (misses, hits).
pub type History = HashMap<i64, (u32, u32)>;

fn norm(s: &str) -> String {
    s.trim().to_lowercase()
}

/// Picks up to QUIZ_LEN (word, direction) pairs, weighted toward new and missed words, no repeats.
pub fn build_questions(
    words: &[QuizWord],
    history: &History,
    today: NaiveDate,
    rng: &mut impl Rng,
) -> Vec<Question> {
    let mut keyed: Vec<(f64, &QuizWord, Direction)> = Vec::new();
    for w in words {
        let age = (today - w.date).num_days().max(0) as f64;
        let (misses, hits) = history.get(&w.id).copied().unwrap_or((0, 0));
        let recency = if age <= 3.0 { 3.0 } else if age <= 14.0 { 1.0 } else { 0.0 };
        let weight = 1.0 + recency + 3.0 * misses as f64 / (1.0 + hits as f64);
        for dir in [Direction::ToTarget, Direction::ToCs] {
            // Efraimidis-Spirakis: key = u^(1/w); the largest keys win.
            let u: f64 = rng.random_range(f64::EPSILON..1.0);
            keyed.push((u.powf(1.0 / weight), w, dir));
        }
    }
    keyed.sort_by(|a, b| b.0.total_cmp(&a.0));
    keyed.truncate(QUIZ_LEN);

    keyed
        .into_iter()
        .filter_map(|(_, w, dir)| {
            let (prompt, correct, others, fallback): (&str, &str, Vec<&str>, &[String]) = match dir {
                Direction::ToTarget => (
                    &w.cs,
                    &w.target,
                    words.iter().filter(|o| o.id != w.id).map(|o| o.target.as_str()).collect(),
                    &w.distractors_target,
                ),
                Direction::ToCs => (
                    &w.target,
                    &w.cs,
                    words.iter().filter(|o| o.id != w.id).map(|o| o.cs.as_str()).collect(),
                    &w.distractors_cs,
                ),
            };
            let mut seen: HashSet<String> = HashSet::from([norm(correct)]);
            let mut options: Vec<String> = Vec::new();
            let mut collection: Vec<&str> = others;
            collection.shuffle(rng);
            let mut extra: Vec<&String> = fallback.iter().collect();
            extra.shuffle(rng);
            for cand in collection.into_iter().chain(extra.into_iter().map(String::as_str)) {
                if options.len() == OPTIONS - 1 {
                    break;
                }
                if !cand.trim().is_empty() && seen.insert(norm(cand)) {
                    options.push(cand.trim().to_string());
                }
            }
            if options.len() + 1 < MIN_OPTIONS {
                return None;
            }
            let answer = rng.random_range(0..=options.len());
            options.insert(answer, correct.to_string());
            Some(Question { word_id: w.id, direction: dir, prompt: prompt.to_string(), options, answer })
        })
        .collect()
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
    direction: Direction,
    from: &'static str,
    to: &'static str,
    prompt: String,
    options: Vec<String>,
}

#[derive(Serialize)]
struct ReviewItem {
    word_id: i64,
    direction: Direction,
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

    let (from, to) = (user.learning.code(), "cs");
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
                let (qf, qt) = match q.direction {
                    Direction::ToTarget => (to, from),
                    Direction::ToCs => (from, to),
                };
                st.question = Some(CurrentQuestion {
                    direction: q.direction,
                    from: qf,
                    to: qt,
                    prompt: q.prompt.clone(),
                    options: q.options.clone(),
                });
            } else {
                st.status = Status::Done;
                st.review = a
                    .questions
                    .iter()
                    .enumerate()
                    .map(|(i, q)| ReviewItem {
                        word_id: q.word_id,
                        direction: q.direction,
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
    let mut stmt = conn.prepare(&format!("SELECT id, date, cs, {col}, distractors FROM words"))?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, date, cs, target, distractors) = row?;
        let d: Distractors = serde_json::from_str(&distractors).unwrap_or_default();
        out.push(QuizWord {
            id,
            date: NaiveDate::parse_from_str(&date, "%Y-%m-%d").unwrap_or_else(|_| today()),
            cs,
            target,
            distractors_cs: d.cs,
            distractors_target: match learning {
                Lang::De => d.de,
                Lang::Es => d.es,
            },
        });
    }
    Ok(out)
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

    fn word(id: i64, day: u32, cs: &str, target: &str) -> QuizWord {
        QuizWord {
            id,
            date: NaiveDate::from_ymd_opt(2026, 11, day).unwrap(),
            cs: cs.into(),
            target: target.into(),
            distractors_cs: vec!["stůl".into(), "okno".into(), "pes".into(), "voda".into()],
            distractors_target: vec!["la mesa".into(), "la ventana".into(), "el perro".into(), "el agua".into()],
        }
    }

    #[test]
    fn few_words_give_two_questions_each_with_five_options() {
        let words = vec![
            word(1, 10, "jídlo", "la comida"),
            word(2, 11, "snídaně", "el desayuno"),
            word(3, 12, "pátek", "el viernes"),
            word(4, 13, "platí", "hecho"),
        ];
        let today = NaiveDate::from_ymd_opt(2026, 11, 18).unwrap();
        let qs = build_questions(&words, &History::new(), today, &mut rand::rng());
        assert_eq!(qs.len(), 8);
        let pairs: HashSet<(i64, Direction)> = qs.iter().map(|q| (q.word_id, q.direction)).collect();
        assert_eq!(pairs.len(), 8, "no repeated (word, direction)");
        for q in &qs {
            assert_eq!(q.options.len(), 5);
            let unique: HashSet<String> = q.options.iter().map(|o| norm(o)).collect();
            assert_eq!(unique.len(), 5, "options must be distinct: {:?}", q.options);
            let w = words.iter().find(|w| w.id == q.word_id).unwrap();
            let expected = match q.direction {
                Direction::ToTarget => &w.target,
                Direction::ToCs => &w.cs,
            };
            assert_eq!(&q.options[q.answer], expected);
        }
    }

    #[test]
    fn caps_at_ten_and_prefers_collection_words() {
        let words: Vec<QuizWord> =
            (1..=20).map(|i| word(i, 1 + (i as u32 % 17), &format!("cs{i}"), &format!("es{i}"))).collect();
        let today = NaiveDate::from_ymd_opt(2026, 11, 18).unwrap();
        let qs = build_questions(&words, &History::new(), today, &mut rand::rng());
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
        let today = NaiveDate::from_ymd_opt(2026, 11, 18).unwrap();
        let qs = build_questions(&[a, b], &History::new(), today, &mut rand::rng());
        assert!(qs.is_empty(), "two options per question is too few: {qs:?}");
    }

    #[test]
    fn single_word_falls_back_to_ai_distractors() {
        let words = vec![word(1, 18, "jídlo", "la comida")];
        let today = NaiveDate::from_ymd_opt(2026, 11, 18).unwrap();
        let qs = build_questions(&words, &History::new(), today, &mut rand::rng());
        assert_eq!(qs.len(), 2);
        assert!(qs.iter().all(|q| q.options.len() == 5));
    }
}
