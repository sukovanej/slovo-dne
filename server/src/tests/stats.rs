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
