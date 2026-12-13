use axum::{extract::State, routing::get, Json, Router};
use chrono::{Duration, NaiveDate};
use serde::Serialize;

use crate::{
    auth::CurrentUser,
    config::Lang,
    error::AppResult,
    grammar::{GermanGender, Grammar, SpanishGender, Term},
    words::terms,
    today, AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/stats", get(stats))
}

#[derive(Serialize)]
struct Day {
    date: String,
    score: i64,
    total: i64,
}

#[derive(Serialize)]
struct UserStats {
    id: i64,
    name: String,
    learning: Lang,
    is_me: bool,
    days: Vec<Day>,
    streak: u32,
    best_streak: u32,
    /// Average share of correct answers, 0 to 100.
    average: f64,
    correct_total: i64,
    perfect_days: i64,
    /// Words this person misses most (at least one miss), worst first.
    hardest: Vec<HardWord>,
}

#[derive(Serialize)]
struct HardWord {
    word_id: i64,
    cs: String,
    de: Term<GermanGender>,
    es: Term<SpanishGender>,
    misses: i64,
    attempts: i64,
}

#[derive(Serialize)]
struct StatsResponse {
    today: String,
    word_count: i64,
    users: Vec<UserStats>,
}

/// Consecutive played days ending today, or ending yesterday if today is not played yet.
pub fn current_streak(dates: &[NaiveDate], today: NaiveDate) -> u32 {
    let set: std::collections::HashSet<_> = dates.iter().collect();
    let mut day = if set.contains(&today) { today } else { today - Duration::days(1) };
    let mut n = 0;
    while set.contains(&day) {
        n += 1;
        day -= Duration::days(1);
    }
    n
}

pub fn best_streak(dates: &[NaiveDate]) -> u32 {
    let mut sorted = dates.to_vec();
    sorted.sort();
    sorted.dedup();
    let (mut best, mut run) = (0, 0);
    let mut prev: Option<NaiveDate> = None;
    for d in sorted {
        run = match prev {
            Some(p) if d - p == Duration::days(1) => run + 1,
            _ => 1,
        };
        best = best.max(run);
        prev = Some(d);
    }
    best
}

async fn stats(user: CurrentUser, State(state): State<AppState>) -> AppResult<Json<StatsResponse>> {
    let today = today();
    let conn = state.db.conn();
    let word_count: i64 = conn.query_row("SELECT COUNT(*) FROM words", [], |r| r.get(0))?;
    let mut users_stmt = conn.prepare("SELECT id, name, learning FROM users ORDER BY id")?;
    let users: Vec<(i64, String, String)> = users_stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    let mut days_stmt =
        // Only finished quizzes count; an abandoned attempt neither extends a streak nor lowers the average.
        conn.prepare(
            "SELECT date, score, total FROM quiz_attempts
             WHERE user_id = ?1 AND finished_at IS NOT NULL ORDER BY date",
        )?;
    let mut hard_stmt = conn.prepare(
        "SELECT w.id, w.cs, w.de, w.es, SUM(a.correct = 0) AS misses, COUNT(*) AS attempts, w.grammar
         FROM quiz_answers a JOIN words w ON w.id = a.word_id
         WHERE a.user_id = ?1
         GROUP BY w.id HAVING misses > 0
         ORDER BY misses DESC, CAST(misses AS REAL) / attempts DESC, w.date DESC
         LIMIT 3",
    )?;
    let mut out = Vec::new();
    for (id, name, learning) in users {
        let learning = Lang::parse(&learning).unwrap_or(Lang::De);
        let hardest: Vec<HardWord> = hard_stmt
            .query_map([id], |r| {
                let grammar: Option<Grammar> = r.get(6)?;
                let (de, es) = terms(grammar.as_ref(), &r.get::<_, String>(2)?, &r.get::<_, String>(3)?);
                Ok(HardWord {
                    word_id: r.get(0)?,
                    cs: r.get(1)?,
                    de,
                    es,
                    misses: r.get(4)?,
                    attempts: r.get(5)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        let days: Vec<Day> = days_stmt
            .query_map([id], |r| Ok(Day { date: r.get(0)?, score: r.get(1)?, total: r.get(2)? }))?
            .collect::<Result<_, _>>()?;
        let dates: Vec<NaiveDate> =
            days.iter().filter_map(|d| NaiveDate::parse_from_str(&d.date, "%Y-%m-%d").ok()).collect();
        let (sum, max): (i64, i64) = days.iter().fold((0, 0), |(s, m), d| (s + d.score, m + d.total));
        out.push(UserStats {
            id,
            name,
            learning,
            correct_total: sum,
            perfect_days: days.iter().filter(|d| d.total > 0 && d.score == d.total).count() as i64,
            hardest,
            is_me: id == user.id,
            streak: current_streak(&dates, today),
            best_streak: best_streak(&dates),
            average: if max > 0 { (sum as f64 * 1000.0 / max as f64).round() / 10.0 } else { 0.0 },
            days,
        });
    }
    Ok(Json(StatsResponse { today: today.to_string(), word_count, users: out }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, day).unwrap()
    }

    #[test]
    fn streaks() {
        let dates = vec![d(1), d(2), d(3), d(5), d(6), d(7), d(8), d(17)];
        assert_eq!(best_streak(&dates), 4);
        assert_eq!(current_streak(&dates, d(18)), 1, "today not played yet, yesterday counts");
        assert_eq!(current_streak(&dates, d(17)), 1);
        assert_eq!(current_streak(&dates, d(19)), 0, "a missed day resets");
        assert_eq!(current_streak(&[], d(19)), 0);
    }

    #[test]
    fn late_night_quiz_keeps_streak() {
        // A quiz at 00:28 counts for the day before (see `day_of`), so the streak carries into the next day.
        let dec = |x| NaiveDate::from_ymd_opt(2026, 12, x).unwrap();
        let dates: Vec<_> = (28..=30).map(d).chain((1..=5).map(dec)).collect();
        assert_eq!(current_streak(&dates, dec(6)), 8);
    }
}
