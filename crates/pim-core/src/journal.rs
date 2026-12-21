//! Journal: dated entries (one or more a day) with an optional time, mood,
//! location and weather, plus "on this day" and the writing streak.
//!
//! The entry's text is the item body (the full rich editor, pictures and
//! all). The date is the day the entry is *about*, which you can change
//! ("writing up yesterday"), so it's kept apart from the item's created time.

use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct JournalFields {
    /// "YYYY-MM-DD". Empty in entries from before Journal existed: then the
    /// day it was created counts.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub date: String,
    /// "HH:MM", local.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    /// 1 (awful) … 5 (great).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mood: Option<u8>,
    /// Typed by hand; pim never looks up where you are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weather: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub starred: bool,
}

pub const MOODS: [&str; 5] = ["Awful", "Bad", "Okay", "Good", "Great"];

pub fn mood_label(mood: u8) -> &'static str {
    MOODS.get((mood as usize).wrapping_sub(1)).copied().unwrap_or("")
}

impl JournalFields {
    pub fn on(date: Date) -> JournalFields {
        JournalFields { date: date.to_string(), ..Default::default() }
    }

    /// The entry's day; `created` (local date of the item's creation) when unset.
    pub fn day(&self, created: Date) -> Date {
        self.date.parse().unwrap_or(created)
    }

    pub fn set_mood(&mut self, mood: u8) {
        self.mood = (1..=5).contains(&mood).then_some(mood);
    }
}

/// Is `day` the same calendar day as `today` in an earlier year? A
/// 29 February entry shows on the 28th in years without one.
pub fn is_on_this_day(day: Date, today: Date) -> bool {
    if day.year() >= today.year() || day.month() != today.month() {
        return false;
    }
    if day.day() == today.day() {
        return true;
    }
    day.month() == 2 && day.day() == 29 && today.day() == 28 && !today.in_leap_year()
}

/// Days in a row with at least one entry, ending today (or yesterday: today
/// isn't over yet), and the longest such run.
pub fn writing_streak(days: &BTreeSet<Date>, today: Date) -> (u32, u32) {
    let (mut best, mut run, mut prev): (u32, u32, Option<Date>) = (0, 0, None);
    for &d in days.iter().filter(|d| **d <= today) {
        run = match prev {
            Some(p) if p.tomorrow().ok() == Some(d) => run + 1,
            _ => 1,
        };
        best = best.max(run);
        prev = Some(d);
    }
    let yesterday = today.yesterday().unwrap_or(today);
    let current = match prev {
        Some(p) if p == today || p == yesterday => run,
        _ => 0,
    };
    (current, best)
}

/// A typed day for an entry, looking *back* (a diary is about what was):
/// "today", "yesterday", "3 days ago", "monday" (the latest one, today
/// included), "dec 20" / "december 20 2025", "12/20" / "12/20/2025",
/// "2026-12-20". Dates without a year are the latest one not after today.
pub fn parse_day(text: &str, today: Date) -> Option<Date> {
    use jiff::ToSpan;
    let t = text.trim().to_lowercase().replace(',', " ");
    let w: Vec<&str> = t.split_whitespace().collect();
    if let Ok(d) = t.trim().parse::<Date>() {
        return Some(d);
    }
    match w.as_slice() {
        ["today"] | ["tonight"] | ["now"] => return Some(today),
        ["yesterday"] => return today.yesterday().ok(),
        [n, "day" | "days", "ago"] => return today.checked_sub(n.parse::<i64>().ok()?.days()).ok(),
        [n, "week" | "weeks", "ago"] => return today.checked_sub((n.parse::<i64>().ok()? * 7).days()).ok(),
        ["last", "week"] => return today.checked_sub(7.days()).ok(),
        _ => {}
    }
    let weekday = |s: &str| -> Option<i8> {
        const W: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
        let s = s.get(..3)?;
        W.iter().position(|x| *x == s).map(|i| i as i8 + 1)
    };
    if let ["last", d] | [d] = w.as_slice() {
        if d.len() >= 3 && d.chars().all(|c| c.is_ascii_alphabetic()) {
            if let Some(n) = weekday(d) {
                let back = (today.weekday().to_monday_one_offset() - n).rem_euclid(7) as i64;
                let back = if back == 0 && w.len() == 2 { 7 } else { back };
                return today.checked_sub(back.days()).ok();
            }
        }
    }
    let month = |s: &str| -> Option<i8> {
        const M: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
        let s = s.get(..3)?;
        M.iter().position(|x| *x == s).map(|i| i as i8 + 1)
    };
    let latest = |m: i8, d: i8, y: Option<i16>| -> Option<Date> {
        match y {
            Some(y) => Date::new(y, m, d).ok(),
            None => {
                let this = Date::new(today.year(), m, d).ok()?;
                if this <= today { Some(this) } else { Date::new(today.year() - 1, m, d).ok() }
            }
        }
    };
    let year = |s: &str| -> Option<i16> {
        let y: i16 = s.parse().ok()?;
        Some(if y < 100 { 2000 + y } else { y })
    };
    match w.as_slice() {
        [m, d] if month(m).is_some() => return latest(month(m)?, d.parse().ok()?, None),
        [m, d, y] if month(m).is_some() => return latest(month(m)?, d.parse().ok()?, Some(year(y)?)),
        [d, m] if month(m).is_some() => return latest(month(m)?, d.parse().ok()?, None),
        [d, m, y] if month(m).is_some() => return latest(month(m)?, d.parse().ok()?, Some(year(y)?)),
        [one] if one.contains('/') => {
            let p: Vec<&str> = one.split('/').collect();
            return match p.as_slice() {
                [m, d] => latest(m.parse().ok()?, d.parse().ok()?, None),
                [m, d, y] => latest(m.parse().ok()?, d.parse().ok()?, Some(year(y)?)),
                _ => None,
            };
        }
        _ => {}
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i16, m: i8, d: i8) -> Date {
        Date::new(y, m, d).unwrap()
    }

    #[test]
    fn on_this_day() {
        let today = date(2026, 12, 21);
        assert!(is_on_this_day(date(2025, 12, 21), today));
        assert!(is_on_this_day(date(2019, 12, 21), today));
        assert!(!is_on_this_day(date(2026, 12, 21), today), "this year's entry isn't a memory");
        assert!(!is_on_this_day(date(2025, 12, 20), today));
        assert!(is_on_this_day(date(2024, 2, 29), date(2026, 2, 28)), "leap day shows on the 28th");
        assert!(!is_on_this_day(date(2024, 2, 29), date(2028, 2, 28)), "…but not in a leap year");
        assert!(is_on_this_day(date(2024, 2, 29), date(2028, 2, 29)));
    }

    #[test]
    fn typed_days_look_back() {
        let today = date(2026, 12, 21); // a Monday
        let p = |s: &str| parse_day(s, today);
        assert_eq!(p("today"), Some(today));
        assert_eq!(p("Yesterday"), Some(date(2026, 12, 20)));
        assert_eq!(p("3 days ago"), Some(date(2026, 12, 18)));
        assert_eq!(p("2 weeks ago"), Some(date(2026, 12, 7)));
        assert_eq!(p("monday"), Some(today), "a weekday includes today");
        assert_eq!(p("last monday"), Some(date(2026, 12, 14)));
        assert_eq!(p("fri"), Some(date(2026, 12, 18)));
        assert_eq!(p("dec 20"), Some(date(2026, 12, 20)));
        assert_eq!(p("dec 25"), Some(date(2025, 12, 25)), "no future: last year's");
        assert_eq!(p("December 20, 2024"), Some(date(2024, 12, 20)));
        assert_eq!(p("20 dec"), Some(date(2026, 12, 20)));
        assert_eq!(p("12/20"), Some(date(2026, 12, 20)));
        assert_eq!(p("1/5/25"), Some(date(2025, 1, 5)));
        assert_eq!(p("2026-12-19"), Some(date(2026, 12, 19)));
        assert_eq!(p("someday"), None);
        assert_eq!(p("feb 30"), None);
    }

    #[test]
    fn streaks() {
        let today = date(2026, 12, 21);
        let set = |ds: &[(i8, i8)]| ds.iter().map(|(m, d)| date(2026, *m, *d)).collect::<BTreeSet<_>>();
        assert_eq!(writing_streak(&set(&[]), today), (0, 0));
        assert_eq!(writing_streak(&set(&[(12, 19), (12, 20), (12, 21)]), today), (3, 3));
        assert_eq!(writing_streak(&set(&[(12, 19), (12, 20)]), today), (2, 2), "today can still be written");
        assert_eq!(writing_streak(&set(&[(12, 1), (12, 2), (12, 3), (12, 4), (12, 19)]), today), (0, 4));
        assert_eq!(writing_streak(&set(&[(11, 30), (12, 1), (12, 21)]), today), (1, 2), "across a month end");
        assert_eq!(writing_streak(&set(&[(12, 25)]), today), (0, 0), "future days don't count");
    }

    #[test]
    fn moods_and_defaults() {
        let mut j = JournalFields::on(date(2026, 12, 21));
        j.set_mood(4);
        assert_eq!(j.mood, Some(4));
        assert_eq!(mood_label(4), "Good");
        j.set_mood(0);
        assert_eq!(j.mood, None);
        j.set_mood(9);
        assert_eq!(j.mood, None);
        assert_eq!(mood_label(0), "");
        // old placeholder entries ({}) read fine and fall back to the created day
        let old: JournalFields = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(old.day(date(2026, 1, 5)), date(2026, 1, 5));
        let j: JournalFields = serde_json::from_value(serde_json::json!({ "date": "2026-12-20", "mood": 5 })).unwrap();
        assert_eq!(j.day(date(2026, 1, 5)), date(2026, 12, 20));
        assert_eq!(serde_json::to_value(&j).unwrap(), serde_json::json!({ "date": "2026-12-20", "mood": 5 }));
    }
}
