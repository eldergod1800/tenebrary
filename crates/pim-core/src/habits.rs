//! Habits: goals, schedules, check-ins, streaks and stats.
//!
//! A habit is something you mean to do regularly: a yes/no ("stretch"), a
//! count ("8 glasses of water") or minutes ("read 20 minutes"). Its schedule
//! says which days it's expected on: every day, chosen weekdays, every N
//! days, or N times a week/month on whichever days you like.
//!
//! The check-in log holds one entry per local calendar day ("2026-12-21"),
//! like the to-do dates. Streaks and stats are worked out from the log, never
//! stored, so a corrected check-in fixes them everywhere.
//!
//! A **skipped** day (sick, travelling) neither keeps nor breaks a streak.
//! Today never breaks a streak: until midnight it can still be done.

use jiff::civil::{Date, Time};
use jiff::ToSpan;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Hard stop for day-by-day walks (≈ 30 years), so a bad start date can't hang the UI.
const MAX_DAYS: i32 = 11_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Goal {
    /// Done or not.
    #[default]
    Check,
    /// A number a day ("8 glasses").
    Count,
    /// Minutes a day ("20 minutes").
    Minutes,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Schedule {
    #[default]
    Daily,
    /// On these weekdays (1 = Monday … 7 = Sunday).
    Weekdays { days: Vec<u8> },
    /// Every N days, counted from the start date.
    EveryNDays { n: u32 },
    /// N days a week (Monday–Sunday), any days.
    PerWeek { times: u32 },
    /// N days a month, any days.
    PerMonth { times: u32 },
}

impl Schedule {
    /// Measured per week/month instead of per day.
    pub fn is_period(&self) -> bool {
        matches!(self, Schedule::PerWeek { .. } | Schedule::PerMonth { .. })
    }

    pub fn describe(&self) -> String {
        const NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
        let times = |n: u32| if n == 1 { "once".to_string() } else if n == 2 { "twice".to_string() } else { format!("{n} times") };
        match self {
            Schedule::Daily => "every day".into(),
            Schedule::Weekdays { days } => {
                let mut d: Vec<u8> = days.iter().copied().filter(|d| (1..=7).contains(d)).collect();
                d.sort();
                d.dedup();
                match d.as_slice() {
                    [] | [1, 2, 3, 4, 5, 6, 7] => "every day".into(),
                    [1, 2, 3, 4, 5] => "weekdays".into(),
                    [6, 7] => "weekends".into(),
                    _ => d.iter().map(|x| NAMES[*x as usize - 1]).collect::<Vec<_>>().join(", "),
                }
            }
            Schedule::EveryNDays { n } if *n <= 1 => "every day".into(),
            Schedule::EveryNDays { n } => format!("every {n} days"),
            Schedule::PerWeek { times: n } => format!("{} a week", times(*n)),
            Schedule::PerMonth { times: n } => format!("{} a month", times(*n)),
        }
    }

    /// From a to-do style repeat rule ("every day", "every 2 days",
    /// "every monday, thursday"), as OpenTodo stores a habit's rhythm.
    pub fn from_rule(text: &str) -> Option<Schedule> {
        use crate::tasks::{parse_rule, Freq};
        let r = parse_rule(text)?;
        Some(match r.freq {
            Freq::Daily if r.interval <= 1 => Schedule::Daily,
            Freq::Daily => Schedule::EveryNDays { n: r.interval },
            Freq::Weekly if r.interval <= 1 && !r.weekdays.is_empty() => Schedule::Weekdays { days: r.weekdays },
            Freq::Weekly if r.interval <= 1 => Schedule::PerWeek { times: 1 },
            Freq::Weekly => Schedule::EveryNDays { n: r.interval * 7 },
            Freq::Monthly if r.interval <= 1 => Schedule::PerMonth { times: r.month_days.len().max(1) as u32 },
            _ => return None,
        })
    }
}

/// One day's check-in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    /// 1 for a yes/no habit; the count or minutes otherwise.
    #[serde(skip_serializing_if = "is_zero")]
    pub value: f64,
    /// Excused: neither keeps nor breaks a streak.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub skipped: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HabitFields {
    pub goal: Goal,
    /// Count/minutes needed for a day to count (ignored for yes/no).
    pub target: f64,
    /// What one tap of "+" adds (count/minutes).
    pub step: f64,
    /// "glasses", "pages"… (minutes habits show "min").
    #[serde(skip_serializing_if = "String::is_empty")]
    pub unit: String,
    pub schedule: Schedule,
    /// Times of day ("HH:MM") to remind on days it's still to do.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reminders: Vec<String>,
    /// "YYYY-MM-DD"; days before it don't count.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    /// "YYYY-MM-DD"; days after it don't count.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
    pub archived: bool,
    /// Palette name or "#rrggbb"; None = automatic.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Manual order (smaller first).
    pub order: f64,
    /// Check-ins by local date "YYYY-MM-DD".
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub log: BTreeMap<String, Entry>,
}

impl Default for HabitFields {
    fn default() -> Self {
        HabitFields {
            goal: Goal::Check,
            target: 1.0,
            step: 1.0,
            unit: String::new(),
            schedule: Schedule::Daily,
            reminders: Vec::new(),
            start: None,
            end: None,
            archived: false,
            color: None,
            order: 0.0,
            log: BTreeMap::new(),
        }
    }
}

/// How a day looks in the week strip / history grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DayState {
    /// Goal reached.
    Done,
    /// Some progress, short of the goal (count/minutes).
    Partial,
    Skipped,
    /// Expected and not done (a past day).
    Missed,
    /// Expected today and not done yet.
    Pending,
    /// Not expected that day (and nothing logged).
    Off,
    /// After today, or outside the start/end dates.
    Out,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StreakUnit {
    #[default]
    Days,
    Weeks,
    Months,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Stats {
    pub current: u32,
    pub best: u32,
    pub unit: StreakUnit,
    /// Share of expected check-ins done in the last 30 days (0–1).
    pub rate_30: f64,
    /// Days the goal was reached, all time.
    pub total: u32,
    /// Period habits: days done this week/month, and how many are needed.
    pub period_done: u32,
    pub period_target: u32,
}

fn parse_date(s: &Option<String>) -> Option<Date> {
    s.as_deref().and_then(|d| d.parse().ok())
}

fn monday_of(d: Date) -> Date {
    let back = d.weekday().to_monday_one_offset() as i64 - 1;
    d.checked_sub(back.days()).unwrap_or(d)
}

impl HabitFields {
    pub fn new(goal: Goal, schedule: Schedule, start: Date) -> HabitFields {
        let (target, step) = match goal {
            Goal::Check => (1.0, 1.0),
            Goal::Count => (1.0, 1.0),
            Goal::Minutes => (10.0, 5.0),
        };
        HabitFields { goal, target, step, schedule, start: Some(start.to_string()), ..Default::default() }
    }

    /// What a day needs to count as done.
    pub fn day_target(&self) -> f64 {
        match self.goal {
            Goal::Check => 1.0,
            _ if self.target > 0.0 => self.target,
            _ => 1.0,
        }
    }

    pub fn unit_label(&self) -> String {
        match self.goal {
            Goal::Check => String::new(),
            Goal::Minutes => "min".into(),
            Goal::Count => self.unit.clone(),
        }
    }

    pub fn start_date(&self) -> Option<Date> {
        parse_date(&self.start)
    }

    pub fn end_date(&self) -> Option<Date> {
        parse_date(&self.end)
    }

    /// Where stats start counting: the start date, else the first check-in.
    fn first_day(&self, today: Date) -> Date {
        let first_log = self.log.keys().next().and_then(|k| k.parse::<Date>().ok());
        match (self.start_date(), first_log) {
            (Some(s), _) => s,
            (None, Some(f)) => f.min(today),
            (None, None) => today,
        }
    }

    pub fn entry(&self, d: Date) -> Option<&Entry> {
        self.log.get(&d.to_string())
    }

    pub fn value(&self, d: Date) -> f64 {
        self.entry(d).map(|e| e.value).unwrap_or(0.0)
    }

    pub fn done_on(&self, d: Date) -> bool {
        self.value(d) + 1e-9 >= self.day_target()
    }

    pub fn skipped_on(&self, d: Date) -> bool {
        self.entry(d).is_some_and(|e| e.skipped)
    }

    pub fn active_on(&self, d: Date) -> bool {
        self.start_date().is_none_or(|s| d >= s) && self.end_date().is_none_or(|e| d <= e)
    }

    /// Expected that day (period habits: any active day).
    pub fn scheduled_on(&self, d: Date) -> bool {
        if !self.active_on(d) {
            return false;
        }
        match &self.schedule {
            Schedule::Daily | Schedule::PerWeek { .. } | Schedule::PerMonth { .. } => true,
            Schedule::Weekdays { days } => days.is_empty() || days.contains(&(d.weekday().to_monday_one_offset() as u8)),
            Schedule::EveryNDays { n } => {
                let n = (*n).max(1) as i64;
                let anchor = self.start_date().unwrap_or(d);
                ((d - anchor).get_days() as i64).rem_euclid(n) == 0
            }
        }
    }

    /// Whether it still belongs in the list on `today`: not over, not archived.
    /// It can be a day off, or start later.
    pub fn current_on(&self, today: Date) -> bool {
        !self.archived && self.end_date().is_none_or(|e| today <= e)
    }

    /// The next expected day after `today`.
    pub fn next_after(&self, today: Date) -> Option<Date> {
        let tomorrow = today.tomorrow().ok()?;
        let from = self.start_date().map_or(tomorrow, |s| s.max(tomorrow));
        let gap = match &self.schedule {
            Schedule::EveryNDays { n } => (*n).clamp(7, 3660),
            _ => 7,
        };
        from.series(jiff::Span::new().days(1)).take(gap as usize).find(|d| self.scheduled_on(*d))
    }

    /// First and last day of the week/month holding `d` (period habits);
    /// just `d` for the others.
    pub fn period_of(&self, d: Date) -> (Date, Date) {
        match self.schedule {
            Schedule::PerWeek { .. } => {
                let m = monday_of(d);
                (m, m.checked_add(6.days()).unwrap_or(m))
            }
            Schedule::PerMonth { .. } => (d.first_of_month(), d.last_of_month()),
            _ => (d, d),
        }
    }

    fn period_times(&self) -> u32 {
        match self.schedule {
            Schedule::PerWeek { times } | Schedule::PerMonth { times } => times.max(1),
            _ => 1,
        }
    }

    /// Days counted in `d`'s week/month up to `upto`: done or skipped.
    fn period_count(&self, d: Date, upto: Date) -> (u32, u32) {
        let (from, to) = self.period_of(d);
        let to = to.min(upto);
        let (mut done, mut skipped) = (0, 0);
        for (k, e) in self.log.range(from.to_string()..=to.to_string()) {
            let Ok(day) = k.parse::<Date>() else { continue };
            if !self.active_on(day) {
                continue;
            }
            if e.value + 1e-9 >= self.day_target() {
                done += 1;
            } else if e.skipped {
                skipped += 1;
            }
        }
        (done, skipped)
    }

    pub fn state_on(&self, d: Date, today: Date) -> DayState {
        if d > today || !self.active_on(d) || (d < self.first_day(today) && self.entry(d).is_none()) {
            return DayState::Out;
        }
        if self.done_on(d) {
            return DayState::Done;
        }
        if self.skipped_on(d) {
            return DayState::Skipped;
        }
        if self.value(d) > 0.0 {
            return DayState::Partial;
        }
        if self.schedule.is_period() {
            // A period habit is "missed" only once its week/month is over short.
            let (_, end) = self.period_of(d);
            let (done, skipped) = self.period_count(d, end);
            return if done + skipped >= self.period_times() || end >= today {
                if d == today { DayState::Pending } else { DayState::Off }
            } else {
                DayState::Missed
            };
        }
        if !self.scheduled_on(d) {
            DayState::Off
        } else if d == today {
            DayState::Pending
        } else {
            DayState::Missed
        }
    }

    /// Still to do today (shown first, gets reminders).
    pub fn due_on(&self, today: Date) -> bool {
        if self.archived || !self.active_on(today) || self.done_on(today) || self.skipped_on(today) {
            return false;
        }
        if self.schedule.is_period() {
            let (done, skipped) = self.period_count(today, today);
            done + skipped < self.period_times()
        } else {
            self.scheduled_on(today)
        }
    }

    pub fn stats(&self, today: Date) -> Stats {
        let first = self.first_day(today);
        let total = self
            .log
            .iter()
            .filter(|(k, e)| e.value + 1e-9 >= self.day_target() && k.parse::<Date>().is_ok_and(|d| self.active_on(d) && d <= today))
            .count() as u32;
        let mut s = Stats { total, ..Default::default() };

        if self.schedule.is_period() {
            s.unit = if matches!(self.schedule, Schedule::PerWeek { .. }) { StreakUnit::Weeks } else { StreakUnit::Months };
            let times = self.period_times();
            let (cur_from, _) = self.period_of(today);
            let (mut p, mut run, mut guard) = (self.period_of(first).0, 0u32, 0);
            while p <= cur_from && guard < MAX_DAYS {
                guard += 1;
                let (done, skipped) = self.period_count(p, today);
                if done + skipped >= times {
                    run += 1;
                    s.best = s.best.max(run);
                } else if p < cur_from {
                    run = 0;
                }
                let (_, end) = self.period_of(p);
                p = match end.tomorrow() {
                    Ok(n) => n,
                    Err(_) => break,
                };
            }
            s.current = run;
            let (done, _) = self.period_count(today, today);
            s.period_done = done;
            s.period_target = times;
            // Expected in 30 days ≈ times a week × 30/7, or times a month.
            let from = today.checked_sub(29.days()).unwrap_or(today).max(first);
            let done_30 = self
                .log
                .range(from.to_string()..=today.to_string())
                .filter(|(k, e)| e.value + 1e-9 >= self.day_target() && k.parse::<Date>().is_ok_and(|d| self.active_on(d)))
                .count() as f64;
            let days = ((today - from).get_days() + 1) as f64;
            let expected = match self.schedule {
                Schedule::PerWeek { .. } => times as f64 * days / 7.0,
                _ => times as f64 * days / 30.0,
            };
            s.rate_30 = if expected > 0.0 { (done_30 / expected).min(1.0) } else { 0.0 };
            return s;
        }

        let (mut run, mut d, mut guard) = (0u32, first, 0);
        let window = today.checked_sub(29.days()).unwrap_or(today);
        let (mut expected, mut done_30) = (0u32, 0u32);
        while d <= today && guard < MAX_DAYS {
            guard += 1;
            if self.scheduled_on(d) {
                let done = self.done_on(d);
                if done {
                    run += 1;
                    s.best = s.best.max(run);
                } else if !self.skipped_on(d) && d < today {
                    run = 0;
                }
                if d >= window && !self.skipped_on(d) && (d < today || done) {
                    expected += 1;
                    done_30 += done as u32;
                }
            }
            d = match d.tomorrow() {
                Ok(n) => n,
                Err(_) => break,
            };
        }
        s.current = run;
        s.rate_30 = if expected > 0 { done_30 as f64 / expected as f64 } else { 0.0 };
        s
    }

    fn put(&mut self, d: Date, e: Entry) {
        // Checking off a day before the start means it started then.
        if e.value > 0.0 && self.start_date().is_some_and(|s| d < s) {
            self.start = Some(d.to_string());
        }
        if e.value <= 0.0 && !e.skipped && e.note.is_empty() {
            self.log.remove(&d.to_string());
        } else {
            self.log.insert(d.to_string(), e);
        }
    }

    /// Yes/no: done ↔ not done (clears a skip). Count/minutes: goal reached ↔ 0.
    pub fn toggle(&mut self, d: Date) {
        let mut e = self.entry(d).cloned().unwrap_or_default();
        e.value = if self.done_on(d) { 0.0 } else { self.day_target() };
        e.skipped = false;
        self.put(d, e);
    }

    /// Adds `delta` (negative to take away), never below 0.
    pub fn add(&mut self, d: Date, delta: f64) {
        let mut e = self.entry(d).cloned().unwrap_or_default();
        e.value = (e.value + delta).max(0.0);
        if e.value > 0.0 {
            e.skipped = false;
        }
        self.put(d, e);
    }

    pub fn set_value(&mut self, d: Date, value: f64) {
        let mut e = self.entry(d).cloned().unwrap_or_default();
        e.value = value.max(0.0);
        if e.value > 0.0 {
            e.skipped = false;
        }
        self.put(d, e);
    }

    /// Marks a day skipped (clears its value) or un-skips it.
    pub fn set_skipped(&mut self, d: Date, skipped: bool) {
        let mut e = self.entry(d).cloned().unwrap_or_default();
        e.skipped = skipped;
        if skipped {
            e.value = 0.0;
        }
        self.put(d, e);
    }

    pub fn set_note(&mut self, d: Date, note: &str) {
        let mut e = self.entry(d).cloned().unwrap_or_default();
        e.note = note.trim().to_string();
        self.put(d, e);
    }

    /// Reminder times (Unix ms, local time zone) on `day`, if it's still to do then.
    pub fn reminder_times(&self, day: Date) -> Vec<i64> {
        if self.reminders.is_empty() || !self.due_on(day) {
            return Vec::new();
        }
        self.reminders
            .iter()
            .filter_map(|t| {
                let (h, m) = t.split_once(':')?;
                let time = Time::new(h.trim().parse().ok()?, m.trim().parse().ok()?, 0, 0).ok()?;
                let at = day.to_datetime(time).to_zoned_datetime(jiff::tz::TimeZone::system()).ok()?;
                Some(at.timestamp().as_millisecond())
            })
            .collect()
    }

    /// "3 / 8 glasses", "20 / 30 min", "2 / 3 this week" — or "" for a plain yes/no day.
    pub fn progress_text(&self, today: Date) -> String {
        if let Schedule::PerWeek { times } | Schedule::PerMonth { times } = self.schedule {
            let (done, _) = self.period_count(today, today);
            let when = if matches!(self.schedule, Schedule::PerWeek { .. }) { "this week" } else { "this month" };
            if self.goal == Goal::Check {
                return format!("{done} / {} {when}", times.max(1));
            }
        }
        if self.goal == Goal::Check {
            return String::new();
        }
        let n = |v: f64| if v.fract().abs() < 1e-9 { format!("{}", v as i64) } else { format!("{v:.1}") };
        let unit = self.unit_label();
        let unit = if unit.is_empty() { String::new() } else { format!(" {unit}") };
        format!("{} / {}{unit}", n(self.value(today)), n(self.day_target()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i16, m: i8, d: i8) -> Date {
        Date::new(y, m, d).unwrap()
    }

    // Monday 2026-12-21.
    fn today() -> Date {
        date(2026, 12, 21)
    }

    fn daily_from(start: Date) -> HabitFields {
        HabitFields::new(Goal::Check, Schedule::Daily, start)
    }

    #[test]
    fn daily_streaks_and_today_grace() {
        let mut h = daily_from(date(2026, 12, 10));
        for d in 14..=20 {
            h.toggle(date(2026, 12, d));
        }
        // 14–20 done, 21 (today) not yet: today doesn't break it.
        let s = h.stats(today());
        assert_eq!((s.current, s.best), (7, 7));
        assert_eq!(h.state_on(today(), today()), DayState::Pending);
        assert_eq!(h.state_on(date(2026, 12, 13), today()), DayState::Missed);
        h.toggle(today());
        assert_eq!(h.stats(today()).current, 8);
        // A miss on the 17th splits it; a skip on the 17th doesn't.
        h.toggle(date(2026, 12, 17));
        let s = h.stats(today());
        assert_eq!((s.current, s.best), (4, 4));
        h.set_skipped(date(2026, 12, 17), true);
        let s = h.stats(today());
        assert_eq!((s.current, s.best), (7, 7));
        assert_eq!(s.total, 7);
        assert_eq!(h.state_on(date(2026, 12, 17), today()), DayState::Skipped);
        // Toggling a skipped day makes it done.
        h.toggle(date(2026, 12, 17));
        assert_eq!(h.stats(today()).current, 8);
    }

    #[test]
    fn weekdays_and_every_n() {
        // Mon/Wed/Fri from Mon 2026-12-07.
        let mut h = HabitFields::new(Goal::Check, Schedule::Weekdays { days: vec![1, 3, 5] }, date(2026, 12, 7));
        for d in [7, 9, 11, 14, 16, 18] {
            h.toggle(date(2026, 12, d));
        }
        assert!(!h.scheduled_on(date(2026, 12, 8)));
        assert_eq!(h.state_on(date(2026, 12, 8), today()), DayState::Off);
        assert_eq!(h.stats(today()).current, 6, "Tue/Thu/weekends don't break it");
        assert!(h.due_on(today()));
        assert_eq!(h.schedule.describe(), "Mon, Wed, Fri");

        let mut e = HabitFields::new(Goal::Check, Schedule::EveryNDays { n: 3 }, date(2026, 12, 12));
        assert!(e.scheduled_on(date(2026, 12, 15)) && e.scheduled_on(date(2026, 12, 21)) && !e.scheduled_on(date(2026, 12, 20)));
        e.toggle(date(2026, 12, 12));
        e.toggle(date(2026, 12, 18));
        let s = e.stats(today());
        assert_eq!((s.current, s.best), (1, 1), "the 15th was missed");
        assert!(e.due_on(today()));
        assert!(!e.due_on(date(2026, 12, 20)));
    }

    #[test]
    fn next_day_after_a_day_off() {
        let h = HabitFields::new(Goal::Check, Schedule::EveryNDays { n: 2 }, date(2026, 12, 27));
        assert!(!h.scheduled_on(date(2026, 12, 30)) && h.current_on(date(2026, 12, 30)));
        assert_eq!(h.next_after(date(2026, 12, 30)), Some(date(2026, 12, 31)));
        assert_eq!(h.next_after(date(2026, 12, 31)), Some(date(2027, 1, 2)));
        let mut w = HabitFields::new(Goal::Check, Schedule::Weekdays { days: vec![1] }, date(2026, 12, 7));
        assert_eq!(w.next_after(date(2026, 12, 28)), Some(date(2027, 1, 4)));
        // over: gone from the list, and no next day past the end
        w.end = Some("2026-12-30".into());
        assert!(w.current_on(date(2026, 12, 30)) && !w.current_on(date(2026, 12, 31)));
        assert_eq!(w.next_after(date(2026, 12, 28)), None);
        // starts later: listed, with its first day
        let later = HabitFields::new(Goal::Check, Schedule::EveryNDays { n: 30 }, date(2027, 3, 1));
        assert!(later.current_on(date(2026, 12, 30)));
        assert_eq!(later.next_after(date(2026, 12, 30)), Some(date(2027, 3, 1)));
        assert_eq!(later.next_after(date(2027, 3, 1)), Some(date(2027, 3, 31)));
    }

    #[test]
    fn counts_partial_and_progress() {
        let mut h = HabitFields::new(Goal::Count, Schedule::Daily, date(2026, 12, 20));
        h.target = 8.0;
        h.unit = "glasses".into();
        h.add(date(2026, 12, 20), 8.0);
        h.add(today(), 1.0);
        h.add(today(), 2.0);
        assert_eq!(h.progress_text(today()), "3 / 8 glasses");
        assert_eq!(h.state_on(today(), today()), DayState::Partial);
        assert!(h.due_on(today()));
        h.add(today(), -10.0);
        assert!(h.entry(today()).is_none(), "zero with no note leaves no entry");
        h.set_value(today(), 9.0);
        assert!(h.done_on(today()) && !h.due_on(today()));
        assert_eq!(h.stats(today()).current, 2);

        let mut m = HabitFields::new(Goal::Minutes, Schedule::Daily, today());
        m.add(today(), m.step);
        assert_eq!(m.progress_text(today()), "5 / 10 min");
    }

    #[test]
    fn per_week() {
        // 3 times a week; week of Dec 7 had 3, week of Dec 14 had 2, this week 1 so far.
        let mut h = HabitFields::new(Goal::Check, Schedule::PerWeek { times: 3 }, date(2026, 12, 7));
        for d in [7, 8, 10, 15, 19, 21] {
            h.toggle(date(2026, 12, d));
        }
        let s = h.stats(today());
        assert_eq!(s.unit, StreakUnit::Weeks);
        assert_eq!((s.current, s.best), (0, 1));
        assert_eq!((s.period_done, s.period_target), (1, 3));
        assert_eq!(h.progress_text(today()), "1 / 3 this week");
        assert_eq!(h.state_on(date(2026, 12, 16), today()), DayState::Missed, "last week fell short");
        assert_eq!(h.state_on(date(2026, 12, 9), today()), DayState::Off, "that week was met");
        // Done today already: not due again today even though the week isn't met.
        assert!(!h.due_on(today()));
        assert!(h.due_on(date(2026, 12, 22)), "tomorrow: week still short");
        // Make last week count with a skipped day: streak runs 2 (this week not over).
        h.set_skipped(date(2026, 12, 16), true);
        assert_eq!(h.stats(today()).current, 2);
        assert_eq!(h.schedule.describe(), "3 times a week");
    }

    #[test]
    fn start_end_and_archive() {
        let mut h = daily_from(date(2026, 12, 18));
        // a check-in before the start moves the start back; a skip doesn't
        h.set_skipped(date(2026, 12, 15), true);
        assert_eq!(h.start.as_deref(), Some("2026-12-18"));
        h.toggle(date(2026, 12, 17));
        assert_eq!(h.start.as_deref(), Some("2026-12-17"));
        h.toggle(date(2026, 12, 17));
        h.start = Some("2026-12-18".into());
        h.end = Some("2026-12-20".into());
        assert!(!h.due_on(today()), "past its end");
        assert_eq!(h.state_on(date(2026, 12, 17), today()), DayState::Out);
        h.end = None;
        h.archived = true;
        assert!(!h.due_on(today()));
    }

    #[test]
    fn no_start_date_counts_from_first_check_in() {
        // e.g. imported with no creation date: days before it existed aren't "missed"
        let mut h = HabitFields { start: None, ..Default::default() };
        assert_eq!(h.state_on(date(2026, 12, 20), today()), DayState::Out);
        assert_eq!(h.state_on(today(), today()), DayState::Pending);
        h.toggle(date(2026, 12, 18));
        assert_eq!(h.state_on(date(2026, 12, 18), today()), DayState::Done);
        assert_eq!(h.state_on(date(2026, 12, 17), today()), DayState::Out);
        assert_eq!(h.state_on(date(2026, 12, 19), today()), DayState::Missed);
        assert_eq!(h.stats(today()).current, 0);
    }

    #[test]
    fn reminders_only_when_due() {
        let mut h = daily_from(date(2026, 12, 1));
        h.reminders = vec!["08:00".into(), "20:30".into(), "junk".into()];
        let at = |hh: i8, mm: i8| {
            today().to_datetime(Time::new(hh, mm, 0, 0).unwrap()).to_zoned_datetime(jiff::tz::TimeZone::system()).unwrap().timestamp().as_millisecond()
        };
        assert_eq!(h.reminder_times(today()), [at(8, 0), at(20, 30)]);
        h.toggle(today());
        assert!(h.reminder_times(today()).is_empty());
    }

    #[test]
    fn schedule_from_rule() {
        assert_eq!(Schedule::from_rule("every day"), Some(Schedule::Daily));
        assert_eq!(Schedule::from_rule("every 2 days"), Some(Schedule::EveryNDays { n: 2 }));
        assert_eq!(Schedule::from_rule("every monday, thursday"), Some(Schedule::Weekdays { days: vec![1, 4] }));
        assert_eq!(Schedule::Weekdays { days: vec![5, 1, 2, 3, 4] }.describe(), "weekdays");
        assert_eq!(Schedule::PerMonth { times: 1 }.describe(), "once a month");
    }

    #[test]
    fn serde_round_trip_is_compact() {
        let mut h = HabitFields::new(Goal::Count, Schedule::PerWeek { times: 2 }, today());
        h.add(today(), 2.0);
        h.set_note(today(), "felt good");
        let j = serde_json::to_value(&h).unwrap();
        assert_eq!(j["schedule"], serde_json::json!({"kind": "per_week", "times": 2}));
        assert_eq!(j["log"]["2026-12-21"], serde_json::json!({"value": 2.0, "note": "felt good"}));
        let back: HabitFields = serde_json::from_value(j).unwrap();
        assert_eq!(back, h);
        // An empty object (old placeholder habits) reads as defaults.
        let empty: HabitFields = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(empty, HabitFields::default());
    }
}
