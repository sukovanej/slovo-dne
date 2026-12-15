use super::*;

fn at(day: u32, h: u32, m: u32) -> chrono::NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, day).unwrap().and_hms_opt(h, m, 0).unwrap()
}

#[test]
fn day_turns_over_at_two() {
    let d = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
    assert_eq!(day_of(at(6, 0, 28)), d(5), "just after midnight still counts for yesterday");
    assert_eq!(day_of(at(6, 1, 59)), d(5));
    assert_eq!(day_of(at(6, 2, 0)), d(6));
    assert_eq!(day_of(at(5, 23, 59)), d(5));
    assert_eq!(day_of(at(6, 12, 0)), d(6));
}
