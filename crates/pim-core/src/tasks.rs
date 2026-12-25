//! To-dos: fields, repeating, smart lists and quick-add parsing.
//!
//! Dates are local calendar dates ("2026-12-24") with an optional local
//! time ("17:00"), like a paper planner: a task due "Friday 5 pm" stays at
//! 5 pm when you travel. Repeat rules are a subset of RFC 5545 RRULE,
//! written and read as short English phrases ("every 2nd tuesday",
//! "every 3 days after completion until 2027-06-30"), the same grammar
//! OpenTodo stores, so its tasks import without losing their rhythm.

use jiff::civil::{Date, DateTime, Time, Weekday};
use jiff::ToSpan;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskFields {
    /// List (project) name; "" = Inbox.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub list: String,
    /// Parent task for subtasks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<Uuid>,
    /// 0 none, 1 low, 2 medium, 3 high.
    pub priority: u8,
    pub status: Status,
    /// When it was completed (or marked won't do).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<Due>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Repeat>,
    /// Minutes before the due time (all-day tasks: before 09:00 that day).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reminders: Vec<i64>,
    /// Manual order within a list (smaller first).
    pub order: f64,
    /// Completion times of a repeating task's earlier occurrences.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<u64>,
    /// A repeating task's latest tick, so it can be shown and taken back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticked: Option<Ticked>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ticked {
    pub at: u64,
    /// The date that was ticked off.
    pub due: Due,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    Open,
    Done,
    WontDo,
}

/// A due date, optionally with a time of day (local).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Due {
    /// "YYYY-MM-DD"
    pub date: String,
    /// "HH:MM", or absent for an all-day task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
}

impl Due {
    pub fn on(date: Date) -> Due {
        Due { date: date.to_string(), time: None }
    }
    pub fn at(date: Date, time: Time) -> Due {
        Due { date: date.to_string(), time: Some(format!("{:02}:{:02}", time.hour(), time.minute())) }
    }
    pub fn date(&self) -> Option<Date> {
        self.date.parse().ok()
    }
    pub fn time(&self) -> Option<Time> {
        let t = self.time.as_deref()?;
        let (h, m) = t.split_once(':')?;
        Time::new(h.parse().ok()?, m.parse().ok()?, 0, 0).ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Repeat {
    pub freq: Freq,
    /// Every N days/weeks/months/years (≥ 1).
    #[serde(default = "one")]
    pub interval: u32,
    /// Weekly only: which days (1 = Monday … 7 = Sunday). Empty = the due day.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weekdays: Vec<u8>,
    /// Next date counts from the day it was completed, not from the due date
    /// ("water plants 3 days after I last did").
    #[serde(default)]
    pub from_completion: bool,
    /// Last date it can repeat on, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    /// Monthly: days of the month (1–31; -1 = the last day). Empty = the due
    /// date's day. A day the month doesn't have becomes its last day.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub month_days: Vec<i8>,
    /// Monthly/yearly: which of the month's matching weekdays (`weekdays`,
    /// or the due date's weekday): 1–4, or -1 = the last ("every 2nd tuesday").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nth: Option<i8>,
    /// Yearly with `nth`: the month (1–12), "every 4th thursday of november".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month: Option<u8>,
    /// How many times in all ("for 10 times"), counting completed ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
}

fn one() -> u32 {
    1
}

impl Repeat {
    pub fn every(freq: Freq, interval: u32) -> Repeat {
        Repeat {
            freq,
            interval: interval.max(1),
            weekdays: Vec::new(),
            from_completion: false,
            until: None,
            month_days: Vec::new(),
            nth: None,
            month: None,
            count: None,
        }
    }

    /// Does the rule pick its own dates (weekdays, days of the month, …)
    /// rather than counting from the due date?
    pub fn has_pattern(&self) -> bool {
        !self.weekdays.is_empty() || !self.month_days.is_empty() || self.nth.is_some() || self.month.is_some()
    }

    /// The days this rule picks in one month, in order.
    fn dates_in_month(&self, y: i16, m: i8, anchor: Date) -> Vec<Date> {
        let Ok(first) = Date::new(y, m, 1) else { return Vec::new() };
        let len = first.days_in_month();
        if !self.month_days.is_empty() {
            let mut v: Vec<Date> = self
                .month_days
                .iter()
                .filter_map(|&d| Date::new(y, m, if d < 0 || d > len { len } else { d.max(1) }).ok())
                .collect();
            v.sort();
            v.dedup();
            return v;
        }
        if let Some(nth) = self.nth {
            let days: Vec<Weekday> = if self.weekdays.is_empty() {
                vec![anchor.weekday()]
            } else {
                self.weekdays.iter().filter_map(|d| Weekday::from_monday_one_offset(*d as i8).ok()).collect()
            };
            let matching: Vec<Date> =
                (1..=len).filter_map(|d| Date::new(y, m, d).ok()).filter(|d| days.contains(&d.weekday())).collect();
            let pick = if nth < 0 { matching.last() } else { matching.get(nth as usize - 1) };
            return pick.copied().into_iter().collect();
        }
        Date::new(y, m, anchor.day().min(len)).ok().into_iter().collect()
    }

    /// A short description, the same English phrase the rule is read from
    /// ("every 2nd tuesday", "every 3 days after completion").
    pub fn describe(&self) -> String {
        const DAY: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
        const MON: [&str; 12] =
            ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
        let ordinal = |n: i8| match n {
            -1 => "last".to_string(),
            1 => "1st".to_string(),
            2 => "2nd".to_string(),
            3 => "3rd".to_string(),
            n => format!("{n}th"),
        };
        let day_names = |w: &[u8]| -> String {
            if w == [1, 2, 3, 4, 5] {
                return "weekday".into();
            }
            let names: Vec<&str> = w.iter().filter_map(|d| DAY.get((*d as usize).wrapping_sub(1))).copied().collect();
            names.join(", ")
        };
        let n = self.interval.max(1);
        let unit = |one: &str, many: &str| if n == 1 { format!("every {one}") } else { format!("every {n} {many}") };
        let mut s = match self.freq {
            Freq::Daily => unit("day", "days"),
            Freq::Weekly if !self.weekdays.is_empty() => {
                if n == 1 { format!("every {}", day_names(&self.weekdays)) } else { format!("every {n} weeks on {}", day_names(&self.weekdays)) }
            }
            Freq::Weekly => unit("week", "weeks"),
            Freq::Monthly if !self.month_days.is_empty() => {
                let days: Vec<String> =
                    self.month_days.iter().map(|&d| if d < 0 { "last day".to_string() } else { ordinal(d) }).collect();
                let days = days.join(", ");
                if n == 1 { format!("every {days}") } else { format!("every {n} months on the {days}") }
            }
            Freq::Monthly if self.nth.is_some() => {
                let what = format!("{} {}", ordinal(self.nth.unwrap_or(1)), if self.weekdays.is_empty() { "day".into() } else { day_names(&self.weekdays) });
                if n == 1 { format!("every {what}") } else { format!("every {n} months on the {what}") }
            }
            Freq::Monthly => unit("month", "months"),
            Freq::Yearly if self.nth.is_some() && self.month.is_some() => format!(
                "every {} {} of {}",
                ordinal(self.nth.unwrap_or(1)),
                day_names(&self.weekdays),
                MON.get((self.month.unwrap_or(1) as usize).wrapping_sub(1)).copied().unwrap_or("")
            ),
            Freq::Yearly => unit("year", "years"),
        };
        if self.from_completion {
            s.push_str(" after completion");
        }
        if let Some(u) = &self.until {
            s.push_str(&format!(" until {u}"));
        } else if let Some(c) = self.count {
            s.push_str(&format!(" for {c} times"));
        }
        s
    }

    /// The first occurrence strictly after `after` (keeping the
    /// day-of-month of `anchor` for monthly/yearly rules, clamped to the
    /// month's length: Jan 31 → Feb 28 → Mar 31).
    pub fn next_after(&self, anchor: Date, after: Date) -> Option<Date> {
        let n = i64::from(self.interval.max(1));
        let next = match self.freq {
            Freq::Daily => {
                // smallest anchor + k·n > after
                let diff = (after - anchor).get_days() as i64;
                let k = if diff < 0 { 0 } else { diff / n + 1 };
                anchor.checked_add((k * n).days()).ok()?
            }
            Freq::Weekly => {
                let days: Vec<Weekday> = if self.weekdays.is_empty() {
                    vec![anchor.weekday()]
                } else {
                    self.weekdays.iter().filter_map(|d| Weekday::from_monday_one_offset(*d as i8).ok()).collect()
                };
                let week0 = anchor.checked_sub((anchor.weekday().to_monday_zero_offset() as i64).days()).ok()?;
                let mut d = after.checked_add(1.day()).ok()?;
                // at most n weeks + 7 days to look through
                let mut found = None;
                for _ in 0..(7 * n + 7) * 2 {
                    let weeks = ((d - week0).get_days() as i64).div_euclid(7);
                    if weeks >= 0 && weeks % n == 0 && days.contains(&d.weekday()) && d > anchor.min(after) {
                        found = Some(d);
                        break;
                    }
                    d = d.checked_add(1.day()).ok()?;
                }
                found?
            }
            Freq::Monthly | Freq::Yearly => {
                // Months are counted from the due date's month (or, for
                // "… of march", from that month in the due date's year).
                let step = if self.freq == Freq::Monthly { n } else { n * 12 };
                let base_month = match (self.freq, self.month) {
                    (Freq::Yearly, Some(m)) => i64::from(m.clamp(1, 12)),
                    _ => anchor.month() as i64,
                };
                let base = (anchor.year() as i64) * 12 + base_month - 1;
                let mut k = 0i64;
                loop {
                    let months = base + k * step;
                    let (y, m) = (months.div_euclid(12) as i16, (months.rem_euclid(12) + 1) as i8);
                    if let Some(d) = self.dates_in_month(y, m, anchor).into_iter().find(|d| *d > after) {
                        break d;
                    }
                    k += 1;
                    if k > 100_000 {
                        return None;
                    }
                }
            }
        };
        match self.until.as_deref().and_then(|u| u.parse::<Date>().ok()) {
            Some(until) if next > until => None,
            _ => Some(next),
        }
    }
}

/// Result of ticking a task off.
#[derive(Debug, PartialEq)]
pub enum Completed {
    /// A one-off task is now done.
    Done,
    /// A repeating task moved on to its next date (and stays open).
    Rescheduled(Due),
    /// A repeating task reached its `until` date: now done for good.
    Finished,
}

impl TaskFields {
    pub fn is_open(&self) -> bool {
        self.status == Status::Open
    }

    /// Marks the task done. Repeating tasks move to their next occurrence
    /// instead, recording the completion. `now` is the local time.
    pub fn complete(&mut self, now_ms: u64, now: DateTime) -> Completed {
        if let (Some(rep), Some(due)) = (self.repeat.clone(), self.due.clone()) {
            if let Some(d) = due.date() {
                // The next date from now: dates missed meanwhile are skipped.
                // Late, with today's time still to come: that one is next.
                let today = now.date();
                let still_today = d < today && due.time().is_some_and(|t| t > now.time());
                let (anchor, after) = if rep.from_completion {
                    (today, today)
                } else if still_today {
                    (d, today.yesterday().unwrap_or(today))
                } else {
                    (d, d.max(today))
                };
                self.ticked = Some(Ticked { at: now_ms, due: due.clone() });
                // "for N times": this completion was the last one
                let used_up = rep.count.is_some_and(|c| self.history.len() as u32 + 1 >= c);
                if let Some(next) = rep.next_after(anchor, after).filter(|_| !used_up) {
                    self.history.push(now_ms);
                    let new_due = Due { date: next.to_string(), time: due.time.clone() };
                    self.due = Some(new_due.clone());
                    return Completed::Rescheduled(new_due);
                }
                self.history.push(now_ms);
                self.status = Status::Done;
                self.done_ms = Some(now_ms);
                return Completed::Finished;
            }
        }
        self.status = Status::Done;
        self.done_ms = Some(now_ms);
        Completed::Done
    }

    /// When this task's reminders go off (Unix ms, this computer's time
    /// zone). All-day tasks remind relative to 09:00 on the due day.
    pub fn reminder_times(&self) -> Vec<i64> {
        if !self.is_open() || self.reminders.is_empty() {
            return Vec::new();
        }
        let Some(due) = &self.due else { return Vec::new() };
        let Some(date) = due.date() else { return Vec::new() };
        let time = due.time().unwrap_or(Time::new(9, 0, 0, 0).expect("valid time"));
        let Ok(at) = date.to_datetime(time).to_zoned_datetime(jiff::tz::TimeZone::system()) else { return Vec::new() };
        let base = at.timestamp().as_millisecond();
        self.reminders.iter().map(|m| base - m * 60_000).collect()
    }

    /// Whether this open repeating task was ticked on `day` (local date).
    pub fn ticked_on(&self, day: Date) -> bool {
        self.is_open()
            && self.ticked.as_ref().is_some_and(|k| {
                jiff::Timestamp::from_millisecond(k.at as i64).is_ok_and(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).date() == day)
            })
    }

    /// Reopens a done task. A repeating one gets the date back that was
    /// ticked last.
    pub fn reopen(&mut self) {
        if let Some(k) = self.ticked.take() {
            if self.is_open() || self.done_ms == Some(k.at) {
                self.due = Some(k.due);
                if self.history.last() == Some(&k.at) {
                    self.history.pop();
                }
            }
        }
        self.status = Status::Open;
        self.done_ms = None;
    }
}

// ───────────────────────────── smart lists ─────────────────────────────

/// Built-in views of the task list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// Open tasks with no list.
    Inbox,
    /// Open tasks due today or earlier.
    Today,
    /// Open tasks due in the next 7 days (today included), or overdue.
    Next7,
    /// Every open task.
    All,
    /// Done and won't-do tasks, newest first.
    Completed,
}

impl View {
    pub fn parse(s: &str) -> Option<View> {
        Some(match s {
            "inbox" => View::Inbox,
            "today" => View::Today,
            "next7" => View::Next7,
            "all" => View::All,
            "completed" => View::Completed,
            _ => return None,
        })
    }

    pub fn includes(&self, t: &TaskFields, today: Date) -> bool {
        let due = t.due.as_ref().and_then(Due::date);
        match self {
            View::Inbox => t.is_open() && t.list.is_empty(),
            View::Today => t.is_open() && due.is_some_and(|d| d <= today),
            View::Next7 => t.is_open() && due.is_some_and(|d| d <= today.checked_add(6.days()).unwrap_or(today)),
            View::All => t.is_open(),
            View::Completed => !t.is_open(),
        }
    }
}

/// Sort key for open tasks: overdue/dated first by date and time, then
/// undated; higher priority first; then manual order.
pub fn sort_key(t: &TaskFields) -> (bool, String, String, std::cmp::Reverse<u8>, i64) {
    let (has, date, time) = match &t.due {
        Some(d) => (true, d.date.clone(), d.time.clone().unwrap_or_else(|| "99:99".into())),
        None => (false, String::new(), String::new()),
    };
    (!has, date, time, std::cmp::Reverse(t.priority), (t.order * 1000.0) as i64)
}

// ───────────────────────────── quick add ─────────────────────────────

/// What quick-add understood from one line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuickAdd {
    pub title: String,
    pub due: Option<Due>,
    pub priority: u8,
    pub tags: Vec<String>,
    pub list: Option<String>,
    pub repeat: Option<Repeat>,
}

/// Parses a quick-add line, e.g.
/// `Pay rent tomorrow 5pm !high #home ~Bills every month`.
///
/// - dates: today, tomorrow, weekday names (next one), "next week",
///   "in 3 days/weeks", "dec 24", "12/24", "2026-12-24"
/// - times: 5pm, 5:30pm, 17:00, noon
/// - `!1`..`!3` or `!low/!med/!high` priority; `#tag`; `~List` (or
///   `~"Long name"`)
/// - repeats: daily, weekly, monthly, yearly, every day/week/month/year,
///   every N days/weeks/…, every monday[, wednesday], every weekday
pub fn parse_quick_add(line: &str, today: Date) -> QuickAdd {
    let mut q = QuickAdd::default();
    let mut words: Vec<String> = Vec::new();
    // handle ~"quoted list"
    let mut rest = line.trim().to_string();
    if let Some(i) = rest.find("~\"") {
        if let Some(j) = rest[i + 2..].find('"') {
            q.list = Some(rest[i + 2..i + 2 + j].trim().to_string());
            rest = format!("{}{}", &rest[..i], &rest[i + 3 + j..]);
        }
    }
    for w in rest.split_whitespace() {
        words.push(w.to_string());
    }
    let lower: Vec<String> = words.iter().map(|w| w.to_lowercase().trim_end_matches([',', '.']).to_string()).collect();
    let mut used = vec![false; words.len()];
    let mut date: Option<Date> = None;
    let mut time: Option<Time> = None;

    let mut i = 0;
    while i < words.len() {
        let w = lower[i].as_str();
        let next = lower.get(i + 1).map(String::as_str);
        let take = |n: usize, used: &mut Vec<bool>| {
            for u in used.iter_mut().skip(i).take(n) {
                *u = true;
            }
        };
        if let Some(p) = w.strip_prefix('!') {
            let p = match p {
                "1" | "low" => Some(1),
                "2" | "med" | "medium" => Some(2),
                "3" | "high" => Some(3),
                _ => None,
            };
            if let Some(p) = p {
                q.priority = p;
                take(1, &mut used);
            }
        } else if w.len() > 1 && w.starts_with('#') {
            q.tags.push(words[i][1..].trim_end_matches([',', '.']).to_string());
            take(1, &mut used);
        } else if w.len() > 1 && w.starts_with('~') && q.list.is_none() {
            q.list = Some(words[i][1..].to_string());
            take(1, &mut used);
        } else if let Some((rep, n)) = parse_repeat(&lower[i..], today) {
            q.repeat = Some(rep.0);
            if date.is_none() {
                date = rep.1;
            }
            take(n, &mut used);
            i += n;
            continue;
        } else if let Some((d, n)) = parse_date_words(&lower[i..], today) {
            date = Some(d);
            take(n, &mut used);
            i += n;
            continue;
        } else if let Some(t) = parse_time(w, next) {
            time = Some(t.0);
            take(t.1, &mut used);
            i += t.1;
            continue;
        }
        i += 1;
    }
    if q.repeat.is_some() && date.is_none() {
        date = Some(today);
    }
    if time.is_some() && date.is_none() {
        // "5pm": today, or tomorrow if that time has passed is the caller's
        // business; keep it simple and predictable: today.
        date = Some(today);
    }
    q.due = date.map(|d| match time {
        Some(t) => Due::at(d, t),
        None => Due::on(d),
    });
    // "at"/"on"/"by" left dangling before a parsed date/time are dropped
    let mut title: Vec<&str> = Vec::new();
    for (k, w) in words.iter().enumerate() {
        if used[k] {
            continue;
        }
        let dangling = matches!(lower[k].as_str(), "at" | "on" | "by" | "due")
            && used.get(k + 1).copied().unwrap_or(false);
        if !dangling {
            title.push(w);
        }
    }
    q.title = title.join(" ");
    q
}

fn weekday_word(w: &str) -> Option<Weekday> {
    let w = w.trim_end_matches([',', 's']);
    Some(match w {
        "mon" | "monday" => Weekday::Monday,
        "tue" | "tues" | "tuesday" => Weekday::Tuesday,
        "wed" | "wednesday" => Weekday::Wednesday,
        "thu" | "thur" | "thurs" | "thursday" => Weekday::Thursday,
        "fri" | "friday" => Weekday::Friday,
        "sat" | "saturday" => Weekday::Saturday,
        "sun" | "sunday" => Weekday::Sunday,
        _ => return None,
    })
}

fn month_word(w: &str) -> Option<i8> {
    const M: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    if w.len() < 3 {
        return None;
    }
    M.iter().position(|m| w.starts_with(m) && "january february march april may june july august september october november december".contains(w)).map(|i| i as i8 + 1)
}

fn next_weekday(today: Date, wd: Weekday) -> Date {
    let mut d = today.tomorrow().unwrap_or(today);
    while d.weekday() != wd {
        d = d.tomorrow().unwrap_or(d);
    }
    d
}

/// Next occurrence of month/day on or after today.
fn upcoming(today: Date, m: i8, d: i8) -> Option<Date> {
    let this = Date::new(today.year(), m, d).ok()?;
    if this >= today { Some(this) } else { Date::new(today.year() + 1, m, d).ok() }
}

fn parse_date_words(w: &[String], today: Date) -> Option<(Date, usize)> {
    let a = w.first()?.as_str();
    let b = w.get(1).map(String::as_str);
    let c = w.get(2).map(String::as_str);
    match a {
        "today" | "tonight" => return Some((today, 1)),
        "tomorrow" | "tmrw" | "tmr" => return Some((today.tomorrow().ok()?, 1)),
        _ => {}
    }
    if a == "next" && b == Some("week") {
        return Some((next_weekday(today, Weekday::Monday), 2));
    }
    if a == "next" {
        if let Some(wd) = b.and_then(weekday_word) {
            return Some((next_weekday(today, wd), 2));
        }
    }
    if a == "in" {
        if let (Some(n), Some(unit)) = (b.and_then(|x| x.parse::<i64>().ok()), c) {
            let d = match unit.trim_end_matches('s') {
                "day" => today.checked_add(n.days()).ok(),
                "week" => today.checked_add((n * 7).days()).ok(),
                "month" => today.checked_add(n.months()).ok(),
                "year" => today.checked_add(n.years()).ok(),
                _ => None,
            };
            if let Some(d) = d {
                return Some((d, 3));
            }
        }
    }
    if let Some(wd) = weekday_word(a) {
        // a bare weekday that isn't part of "every monday"
        if a.trim_end_matches(',').len() >= 3 {
            return Some((next_weekday(today, wd), 1));
        }
    }
    if let Some(m) = month_word(a) {
        if let Some(d) = b.and_then(|x| x.trim_end_matches([',', 's', 't', 'h', 'n', 'd', 'r']).parse::<i8>().ok()) {
            return upcoming(today, m, d).map(|x| (x, 2));
        }
    }
    // 2026-12-24
    if let Ok(d) = a.parse::<Date>() {
        return Some((d, 1));
    }
    // 12/24 or 12/24/2026 (US order)
    let parts: Vec<&str> = a.split('/').collect();
    if parts.len() >= 2 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())) {
        let m: i8 = parts[0].parse().ok()?;
        let d: i8 = parts[1].parse().ok()?;
        return match parts.get(2) {
            Some(y) => {
                let y: i16 = y.parse().ok()?;
                let y = if y < 100 { 2000 + y } else { y };
                Date::new(y, m, d).ok().map(|x| (x, 1))
            }
            None => upcoming(today, m, d).map(|x| (x, 1)),
        };
    }
    None
}

fn parse_time(w: &str, next: Option<&str>) -> Option<(Time, usize)> {
    if w == "noon" {
        return Some((Time::new(12, 0, 0, 0).ok()?, 1));
    }
    if w == "midnight" {
        return Some((Time::new(23, 59, 0, 0).ok()?, 1));
    }
    // "5 pm" as two words
    let (s, used) = match next {
        Some(n @ ("am" | "pm" | "a.m." | "p.m.")) if w.chars().all(|c| c.is_ascii_digit() || c == ':') => {
            (format!("{w}{}", n.replace('.', "")), 2)
        }
        _ => (w.replace('.', ""), 1),
    };
    let (num, mer) = if let Some(x) = s.strip_suffix("am") {
        (x, Some(false))
    } else if let Some(x) = s.strip_suffix("pm") {
        (x, Some(true))
    } else {
        (s.as_str(), None)
    };
    let (h, m) = match num.split_once(':') {
        Some((h, m)) => (h.parse::<i8>().ok()?, m.parse::<i8>().ok()?),
        None if mer.is_some() => (num.parse::<i8>().ok()?, 0),
        None => return None, // bare numbers aren't times
    };
    let h = match mer {
        Some(true) if h < 12 => h + 12,
        Some(false) if h == 12 => 0,
        Some(_) if h > 12 => return None,
        _ => h,
    };
    Some((Time::new(h, m, 0, 0).ok()?, used))
}

/// Returns the rule, an optional first date implied by it ("every monday"
/// → next Monday), and how many words it used. The longest run of words
/// that reads as a rule wins ("every 2nd tuesday until 2027-06-30").
type RepeatParse = ((Repeat, Option<Date>), usize);

fn parse_repeat(w: &[String], today: Date) -> Option<RepeatParse> {
    let first = w.first()?.as_str();
    if !matches!(first, "every" | "daily" | "weekly" | "monthly" | "yearly" | "annually") {
        return None;
    }
    for n in (1..=w.len().min(14)).rev() {
        if let Some(rule) = parse_rule(&w[..n].join(" ")) {
            let start = if rule.has_pattern() {
                today.yesterday().ok().and_then(|y| rule.next_after(today, y))
            } else {
                None
            };
            return Some(((rule, start), n));
        }
    }
    None
}

/// Reads a repeat rule written as an English phrase:
///
/// `every <pattern> [after completion] [until YYYY-MM-DD | for N times]`
///
/// Patterns: `day`, `3 days`, `week`, `2 weeks`, `2 weeks on sat`,
/// `weekday`, `monday`, `mon, wed and fri`, `month`, `6 months`, `1st`,
/// `1st, 15th`, `last day`, `2nd weekday`, `last weekday`, `2nd tuesday`,
/// `last friday`, `3 months on the 2nd tuesday`, `last sunday of march`,
/// `year`, `2 years`, `other week`. Also `daily`, `weekly`, `monthly`,
/// `yearly`. This is OpenTodo's grammar (its stored `recurrence` field).
pub fn parse_rule(text: &str) -> Option<Repeat> {
    let text = text.to_lowercase().replace(',', " , ");
    let mut w: Vec<&str> = text.split_whitespace().collect();
    if w.is_empty() {
        return None;
    }
    // modifiers at the end
    let mut until = None;
    let mut count = None;
    let mut from_completion = false;
    loop {
        let len = w.len();
        if len >= 2 && w[len - 2] == "until" {
            let d: Date = w[len - 1].parse().ok()?;
            until = Some(d.to_string());
            w.truncate(len - 2);
        } else if len >= 3 && w[len - 3] == "for" && matches!(w[len - 1], "times" | "time") {
            count = Some(w[len - 2].parse::<u32>().ok().filter(|c| *c >= 1)?);
            w.truncate(len - 3);
        } else if len >= 2 && w[len - 2] == "after" && matches!(w[len - 1], "completion" | "done" | "completed") {
            from_completion = true;
            w.truncate(len - 2);
        } else {
            break;
        }
    }
    let mut r = match w.as_slice() {
        ["daily"] => Repeat::every(Freq::Daily, 1),
        ["weekly"] => Repeat::every(Freq::Weekly, 1),
        ["monthly"] => Repeat::every(Freq::Monthly, 1),
        ["yearly"] | ["annually"] => Repeat::every(Freq::Yearly, 1),
        ["every", rest @ ..] => parse_pattern(rest)?,
        _ => return None,
    };
    r.until = until;
    r.count = count;
    r.from_completion = from_completion;
    Some(r)
}

fn unit_word(u: &str) -> Option<Freq> {
    Some(match u.strip_suffix('s').unwrap_or(u) {
        "day" => Freq::Daily,
        "week" => Freq::Weekly,
        "month" => Freq::Monthly,
        "year" => Freq::Yearly,
        _ => return None,
    })
}

/// "1st", "first", "2nd", …, "last" (`days`: also allow 5th–31st).
fn ordinal_word(w: &str, days: bool) -> Option<i8> {
    let n = match w {
        "first" => 1,
        "second" => 2,
        "third" => 3,
        "fourth" => 4,
        "last" => return Some(-1),
        _ => {
            let digits = w.strip_suffix("st").or_else(|| w.strip_suffix("nd")).or_else(|| w.strip_suffix("rd")).or_else(|| w.strip_suffix("th"))?;
            digits.parse::<i8>().ok()?
        }
    };
    let max = if days { 31 } else { 4 };
    (1..=max).contains(&n).then_some(n)
}

/// Weekday names separated by commas or "and"; all words must be used.
fn weekday_list(w: &[&str]) -> Option<Vec<u8>> {
    let mut days = Vec::new();
    for x in w {
        if matches!(*x, "," | "and") {
            continue;
        }
        days.push(weekday_word(x)?.to_monday_one_offset() as u8);
    }
    if days.is_empty() {
        return None;
    }
    days.sort_unstable();
    days.dedup();
    Some(days)
}

/// "2nd tuesday", "last weekday", "last day", "1st" (day): (nth, weekdays, month day)
fn ordinal_target(w: &[&str]) -> Option<(Option<i8>, Vec<u8>, Option<i8>)> {
    match w {
        ["last", "day"] => Some((None, Vec::new(), Some(-1))),
        [o, "weekday"] => Some((Some(ordinal_word(o, false)?), vec![1, 2, 3, 4, 5], None)),
        [o, "day"] => Some((None, Vec::new(), Some(ordinal_word(o, true)?))),
        [o, d] => Some((Some(ordinal_word(o, false)?), vec![weekday_word(d)?.to_monday_one_offset() as u8], None)),
        _ => None,
    }
}

fn parse_pattern(w: &[&str]) -> Option<Repeat> {
    // every day / week / month / year, every other week
    if let [u] = w {
        if let Some(f) = unit_word(u) {
            return Some(Repeat::every(f, 1));
        }
        if matches!(*u, "weekday" | "weekdays") {
            let mut r = Repeat::every(Freq::Weekly, 1);
            r.weekdays = vec![1, 2, 3, 4, 5];
            return Some(r);
        }
    }
    if let ["other", u] = w {
        return Some(Repeat::every(unit_word(u)?, 2));
    }
    // every N units [on …]
    if let Some(n) = w.first().and_then(|x| x.parse::<u32>().ok()) {
        if !(1..=999).contains(&n) {
            return None;
        }
        let f = unit_word(w.get(1)?)?;
        let mut r = Repeat::every(f, n);
        match &w[2..] {
            [] => {}
            ["on", rest @ ..] => {
                let rest = rest.strip_prefix(&["the"]).unwrap_or(rest);
                match f {
                    Freq::Weekly => r.weekdays = weekday_list(rest)?,
                    Freq::Monthly => {
                        let (nth, days, md) = ordinal_target(rest)?;
                        r.nth = nth;
                        r.weekdays = days;
                        r.month_days = md.into_iter().collect();
                    }
                    _ => return None,
                }
            }
            _ => return None,
        }
        return Some(r);
    }
    // every month on the 2nd tuesday
    if let ["month", "on", rest @ ..] = w {
        let rest = rest.strip_prefix(&["the"]).unwrap_or(rest);
        let (nth, days, md) = ordinal_target(rest)?;
        let mut r = Repeat::every(Freq::Monthly, 1);
        r.nth = nth;
        r.weekdays = days;
        r.month_days = md.into_iter().collect();
        return Some(r);
    }
    // every last sunday of march
    if let [o, d, "of" | "in", m] = w {
        let mut r = Repeat::every(Freq::Yearly, 1);
        r.nth = Some(ordinal_word(o, false)?);
        r.weekdays = vec![weekday_word(d)?.to_monday_one_offset() as u8];
        r.month = Some(month_word(m)? as u8);
        return Some(r);
    }
    // every 2nd tuesday, every last weekday, every last day, every 15th day
    if w.len() == 2 {
        if let Some((nth, days, md)) = ordinal_target(w) {
            let mut r = Repeat::every(Freq::Monthly, 1);
            r.nth = nth;
            r.weekdays = days;
            r.month_days = md.into_iter().collect();
            return Some(r);
        }
    }
    // every 1st, 15th / every 10th and 25th
    if w.first().is_some_and(|x| x.chars().next().is_some_and(|c| c.is_ascii_digit())) {
        let mut days = Vec::new();
        for x in w {
            if matches!(*x, "," | "and") {
                continue;
            }
            days.push(ordinal_word(x, true).filter(|d| *d > 0)?);
        }
        days.sort_unstable();
        days.dedup();
        let mut r = Repeat::every(Freq::Monthly, 1);
        r.month_days = days;
        return Some(r);
    }
    // every monday, every mon, wed and fri
    let days = weekday_list(w)?;
    let mut r = Repeat::every(Freq::Weekly, 1);
    r.weekdays = days;
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    // Sunday 2026-12-20
    fn today() -> Date {
        date(2026, 12, 20)
    }

    #[test]
    fn quick_add() {
        let q = parse_quick_add("Pay rent tomorrow 5pm !high #home ~Bills every month", today());
        assert_eq!(q.title, "Pay rent");
        assert_eq!(q.due, Some(Due { date: "2026-12-21".into(), time: Some("17:00".into()) }));
        assert_eq!(q.priority, 3);
        assert_eq!(q.tags, ["home"]);
        assert_eq!(q.list.as_deref(), Some("Bills"));
        assert_eq!(q.repeat, Some(Repeat::every(Freq::Monthly, 1)));

        let q = parse_quick_add("Call mom on friday at 6:30 pm", today());
        assert_eq!(q.title, "Call mom");
        assert_eq!(q.due, Some(Due { date: "2026-12-25".into(), time: Some("18:30".into()) }));

        let q = parse_quick_add("Trash out every monday and thursday", today());
        assert_eq!(q.title, "Trash out");
        assert_eq!(q.repeat.as_ref().unwrap().weekdays, [1, 4]);
        assert_eq!(q.due, Some(Due::on(date(2026, 12, 21))));

        let q = parse_quick_add("Dentist dec 29 noon ~\"Health stuff\"", today());
        assert_eq!(q.title, "Dentist");
        assert_eq!(q.due, Some(Due { date: "2026-12-29".into(), time: Some("12:00".into()) }));
        assert_eq!(q.list.as_deref(), Some("Health stuff"));

        let q = parse_quick_add("Renew tags 1/15 !2", today());
        assert_eq!(q.due, Some(Due::on(date(2027, 1, 15))));
        assert_eq!(q.priority, 2);

        let q = parse_quick_add("Water plants every 3 days", today());
        assert_eq!(q.repeat, Some(Repeat::every(Freq::Daily, 3)));
        assert_eq!(q.due, Some(Due::on(today())));

        let q = parse_quick_add("Read 20 pages in 2 weeks", today());
        assert_eq!(q.title, "Read 20 pages");
        assert_eq!(q.due, Some(Due::on(date(2027, 1, 3))));

        // plain words stay in the title
        let q = parse_quick_add("Buy 2 tickets for the may show", today());
        assert_eq!(q.title, "Buy 2 tickets for the may show");
        assert_eq!(q.due, None);
    }

    #[test]
    fn repeating() {
        let d = date(2026, 1, 31);
        let monthly = Repeat::every(Freq::Monthly, 1);
        assert_eq!(monthly.next_after(d, d), Some(date(2026, 2, 28)));
        assert_eq!(monthly.next_after(d, date(2026, 2, 28)), Some(date(2026, 3, 31)));
        assert_eq!(Repeat::every(Freq::Yearly, 1).next_after(date(2024, 2, 29), date(2024, 2, 29)), Some(date(2025, 2, 28)));
        assert_eq!(Repeat::every(Freq::Daily, 3).next_after(today(), today()), Some(date(2026, 12, 23)));
        let mut mw = Repeat::every(Freq::Weekly, 1);
        mw.weekdays = vec![1, 3];
        assert_eq!(mw.next_after(date(2026, 12, 21), date(2026, 12, 21)), Some(date(2026, 12, 23)));
        assert_eq!(mw.next_after(date(2026, 12, 21), date(2026, 12, 23)), Some(date(2026, 12, 28)));
        let mut biweekly = Repeat::every(Freq::Weekly, 2);
        biweekly.weekdays = vec![5];
        assert_eq!(biweekly.next_after(date(2026, 12, 25), date(2026, 12, 25)), Some(date(2027, 1, 8)));
        let mut until = Repeat::every(Freq::Daily, 1);
        until.until = Some("2026-12-21".into());
        assert_eq!(until.next_after(today(), today()), Some(date(2026, 12, 21)));
        assert_eq!(until.next_after(today(), date(2026, 12, 21)), None);
    }

    fn noon() -> DateTime {
        today().at(12, 0, 0, 0)
    }

    #[test]
    fn completing() {
        // one-off
        let mut t = TaskFields::default();
        assert_eq!(t.complete(5, noon()), Completed::Done);
        assert_eq!((t.status, t.done_ms), (Status::Done, Some(5)));
        // repeating from due date: an overdue one skips the dates it missed
        let mut t = TaskFields { due: Some(Due::on(date(2026, 12, 7))), repeat: Some(Repeat::every(Freq::Weekly, 1)), ..Default::default() };
        assert_eq!(t.complete(9, noon()), Completed::Rescheduled(Due::on(date(2026, 12, 21))));
        assert!(t.is_open() && t.history == [9]);
        // taken back
        t.reopen();
        assert!(t.is_open() && t.history.is_empty() && t.ticked.is_none() && t.due == Some(Due::on(date(2026, 12, 7))));
        // a late daily one: tomorrow, unless today's time is still to come
        let daily = |h: Option<i8>| {
            let d = date(2026, 12, 17);
            let due = h.map_or(Due::on(d), |h| Due::at(d, Time::new(h, 0, 0, 0).unwrap()));
            let mut t = TaskFields { due: Some(due), repeat: Some(Repeat::every(Freq::Daily, 1)), ..Default::default() };
            t.complete(9, noon());
            t.due.unwrap().date
        };
        assert_eq!((daily(None).as_str(), daily(Some(8)).as_str(), daily(Some(20)).as_str()), ("2026-12-21", "2026-12-21", "2026-12-20"));
        // ticked early: the one after
        let mut t = TaskFields { due: Some(Due::on(date(2026, 12, 25))), repeat: Some(Repeat::every(Freq::Weekly, 1)), ..Default::default() };
        assert_eq!(t.complete(9, noon()), Completed::Rescheduled(Due::on(date(2027, 1, 1))));
        // repeating from completion
        let mut r = Repeat::every(Freq::Daily, 3);
        r.from_completion = true;
        let mut t = TaskFields { due: Some(Due::at(date(2026, 12, 1), Time::new(8, 0, 0, 0).unwrap())), repeat: Some(r), ..Default::default() };
        assert_eq!(t.complete(9, noon()), Completed::Rescheduled(Due { date: "2026-12-23".into(), time: Some("08:00".into()) }));
        // until reached
        let mut r = Repeat::every(Freq::Daily, 1);
        r.until = Some("2026-12-20".into());
        let mut t = TaskFields { due: Some(Due::on(today())), repeat: Some(r), ..Default::default() };
        assert_eq!(t.complete(9, noon()), Completed::Finished);
        assert_eq!(t.status, Status::Done);
        t.reopen();
        assert!(t.is_open() && t.history.is_empty() && t.due == Some(Due::on(today())));
    }

    #[test]
    fn reminder_times() {
        let local = |d: Date, h: i8, m: i8| {
            d.to_datetime(Time::new(h, m, 0, 0).unwrap()).to_zoned_datetime(jiff::tz::TimeZone::system()).unwrap().timestamp().as_millisecond()
        };
        let mut t = TaskFields { due: Some(Due::at(today(), Time::new(17, 0, 0, 0).unwrap())), reminders: vec![0, 30], ..Default::default() };
        assert_eq!(t.reminder_times(), [local(today(), 17, 0), local(today(), 16, 30)]);
        t.due = Some(Due::on(today()));
        t.reminders = vec![1440];
        assert_eq!(t.reminder_times(), [local(date(2026, 12, 19), 9, 0)]);
        t.status = Status::Done;
        assert!(t.reminder_times().is_empty());
    }

    #[test]
    fn views() {
        let t = |due: Option<Date>, list: &str, status| TaskFields { due: due.map(Due::on), list: list.into(), status, ..Default::default() };
        let overdue = t(Some(date(2026, 12, 1)), "", Status::Open);
        let soon = t(Some(date(2026, 12, 26)), "Work", Status::Open);
        let later = t(Some(date(2027, 1, 30)), "Work", Status::Open);
        let done = t(None, "", Status::Done);
        assert!(View::Today.includes(&overdue, today()) && !View::Today.includes(&soon, today()));
        assert!(View::Next7.includes(&soon, today()) && !View::Next7.includes(&later, today()));
        assert!(View::Inbox.includes(&overdue, today()) && !View::Inbox.includes(&soon, today()));
        assert!(View::Completed.includes(&done, today()) && !View::All.includes(&done, today()));
    }

    #[test]
    fn rule_phrases() {
        let r = |t: &str| parse_rule(t).unwrap_or_else(|| panic!("didn't read {t:?}"));
        // reading and describing round-trip (OpenTodo's canonical forms)
        for t in [
            "every day",
            "every 3 days",
            "every week",
            "every 2 weeks",
            "every weekday",
            "every monday",
            "every monday, wednesday, friday",
            "every 2 weeks on saturday",
            "every month",
            "every 6 months",
            "every 1st",
            "every 1st, 15th",
            "every last day",
            "every 2nd weekday",
            "every last weekday",
            "every 2nd tuesday",
            "every last friday",
            "every 3 months on the 2nd tuesday",
            "every last sunday of march",
            "every year",
            "every 3 days after completion",
            "every day until 2026-12-31",
            "every weekday for 10 times",
        ] {
            assert_eq!(r(t).describe(), t, "round trip of {t:?}");
        }
        assert_eq!(r("every mon, wed and fri").weekdays, [1, 3, 5]);
        assert_eq!(r("every tuesday and thursday").weekdays, [2, 4]);
        assert_eq!(r("every first monday").nth, Some(1));
        assert_eq!(r("every 4th thursday in nov").month, Some(11));
        assert_eq!(r("every 10th and 25th").month_days, [10, 25]);
        assert_eq!(r("every month on the last day").month_days, [-1]);
        assert!(parse_rule("every 2nd").is_some_and(|x| x.month_days == [2]));
        for bad in ["every", "every fortnight", "every 5th tuesday", "every 0 days", "every day until someday", "sometimes"] {
            assert!(parse_rule(bad).is_none(), "{bad:?} should not read");
        }
    }

    #[test]
    fn rule_dates() {
        let r = |t: &str| parse_rule(t).unwrap();
        let next = |t: &str, anchor: Date, after: Date| r(t).next_after(anchor, after);
        // 1st Saturday: Jan 2 2027, then Feb 6
        assert_eq!(next("every 1st saturday", date(2026, 12, 5), date(2026, 12, 5)), Some(date(2027, 1, 2)));
        assert_eq!(next("every 1st saturday", date(2027, 1, 2), date(2027, 1, 2)), Some(date(2027, 2, 6)));
        // 1st of the month
        assert_eq!(next("every 1st", date(2026, 12, 1), date(2026, 12, 1)), Some(date(2027, 1, 1)));
        // several days, and the 31st in a short month
        assert_eq!(next("every 1st, 15th", date(2026, 12, 1), date(2026, 12, 1)), Some(date(2026, 12, 15)));
        assert_eq!(next("every 31st", date(2027, 1, 31), date(2027, 1, 31)), Some(date(2027, 2, 28)));
        assert_eq!(next("every last day", date(2027, 1, 31), date(2027, 1, 31)), Some(date(2027, 2, 28)));
        // last Friday of December 2026 is the 25th
        assert_eq!(next("every last friday", today(), today()), Some(date(2026, 12, 25)));
        // 2nd business day of March 2026 (starts on a Sunday): Tue 3 March
        assert_eq!(next("every 2nd weekday", date(2026, 2, 3), date(2026, 2, 28)), Some(date(2026, 3, 3)));
        // every 3 months on the 2nd tuesday, counted from the due month
        assert_eq!(next("every 3 months on the 2nd tuesday", date(2026, 12, 8), date(2026, 12, 8)), Some(date(2027, 3, 9)));
        // once a year: 4th Thursday of November
        assert_eq!(next("every 4th thursday of november", today(), today()), Some(date(2027, 11, 25)));
        assert_eq!(next("every 3 months", date(2026, 12, 13), date(2026, 12, 13)), Some(date(2027, 3, 13)));
    }

    #[test]
    fn rule_count_and_quick_add() {
        // "for 2 times": the second completion ends it
        let mut t = TaskFields { due: Some(Due::on(today())), repeat: parse_rule("every day for 2 times"), ..Default::default() };
        assert!(matches!(t.complete(1, noon()), Completed::Rescheduled(_)));
        assert_eq!(t.complete(2, noon()), Completed::Finished);
        assert_eq!(t.status, Status::Done);

        let q = parse_quick_add("Homelab updates every 1st saturday !2", today());
        assert_eq!(q.title, "Homelab updates");
        assert_eq!(q.repeat.as_ref().map(|r| r.describe()).as_deref(), Some("every 1st saturday"));
        assert_eq!(q.due, Some(Due::on(date(2027, 1, 2))));
        let q = parse_quick_add("Water plants every 3 days after completion", today());
        assert_eq!(q.title, "Water plants");
        assert!(q.repeat.as_ref().unwrap().from_completion);
    }
}
