//! To-dos: fields, repeating, smart lists and quick-add parsing.
//!
//! Dates are local calendar dates ("2026-12-24") with an optional local
//! time ("17:00"), like a paper planner: a task due "Friday 5 pm" stays at
//! 5 pm when you travel. Repeat rules are a subset of RFC 5545 RRULE.

use jiff::civil::{Date, Time, Weekday};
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
}

fn one() -> u32 {
    1
}

impl Repeat {
    pub fn every(freq: Freq, interval: u32) -> Repeat {
        Repeat { freq, interval: interval.max(1), weekdays: Vec::new(), from_completion: false, until: None }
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
                let step = if self.freq == Freq::Monthly { n } else { n * 12 };
                let mut k = 1i64;
                loop {
                    let months = (anchor.year() as i64) * 12 + anchor.month() as i64 - 1 + k * step;
                    let (y, m) = (months.div_euclid(12) as i16, (months.rem_euclid(12) + 1) as i8);
                    let first = Date::new(y, m, 1).ok()?;
                    let d = Date::new(y, m, anchor.day().min(first.days_in_month())).ok()?;
                    if d > after {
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
    /// instead, recording the completion. `today` is the local date.
    pub fn complete(&mut self, now_ms: u64, today: Date) -> Completed {
        if let (Some(rep), Some(due)) = (self.repeat.clone(), self.due.clone()) {
            if let Some(d) = due.date() {
                let (anchor, after) = if rep.from_completion { (today, today) } else { (d, d.max(today.yesterday().unwrap_or(today)).min(d.max(today))) };
                // From the due date: skip past occurrences only up to the
                // first one after the old due date (TickTick behavior: an
                // overdue daily task moves to the next day after its due
                // date, not to today).
                let after = if rep.from_completion { after } else { d };
                if let Some(next) = rep.next_after(anchor, after) {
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

    pub fn reopen(&mut self) {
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
/// → next Monday), and how many words it used.
type RepeatParse = ((Repeat, Option<Date>), usize);

fn parse_repeat(w: &[String], today: Date) -> Option<RepeatParse> {
    let a = w.first()?.as_str();
    let simple = |f| Some(((Repeat::every(f, 1), None), 1));
    match a {
        "daily" => return simple(Freq::Daily),
        "weekly" => return simple(Freq::Weekly),
        "monthly" => return simple(Freq::Monthly),
        "yearly" | "annually" => return simple(Freq::Yearly),
        "every" => {}
        _ => return None,
    }
    let b = w.get(1)?.as_str();
    let unit = |u: &str| -> Option<Freq> {
        Some(match u.trim_end_matches('s') {
            "day" => Freq::Daily,
            "week" => Freq::Weekly,
            "month" => Freq::Monthly,
            "year" => Freq::Yearly,
            _ => return None,
        })
    };
    if let Some(f) = unit(b) {
        return Some(((Repeat::every(f, 1), None), 2));
    }
    if b == "other" {
        let f = unit(w.get(2)?)?;
        return Some(((Repeat::every(f, 2), None), 3));
    }
    if let Ok(n) = b.parse::<u32>() {
        let f = unit(w.get(2)?)?;
        return Some(((Repeat::every(f, n), None), 3));
    }
    if b == "weekday" || b == "weekdays" {
        let mut r = Repeat::every(Freq::Weekly, 1);
        r.weekdays = vec![1, 2, 3, 4, 5];
        let first = (0..7).filter_map(|k| today.checked_add((k as i64).days()).ok()).find(|d| d.weekday().to_monday_one_offset() <= 5);
        return Some(((r, first), 2));
    }
    // every monday[, wednesday][ and friday]
    let mut days = Vec::new();
    let mut n = 1;
    while let Some(x) = w.get(n) {
        if let Some(wd) = weekday_word(x) {
            days.push(wd.to_monday_one_offset() as u8);
            n += 1;
        } else if x == "and" && w.get(n + 1).and_then(|y| weekday_word(y)).is_some() {
            n += 1;
        } else {
            break;
        }
    }
    if days.is_empty() {
        return None;
    }
    days.sort_unstable();
    days.dedup();
    let mut r = Repeat::every(Freq::Weekly, 1);
    let first = (0..7)
        .filter_map(|k| today.checked_add((k as i64).days()).ok())
        .find(|d| days.contains(&(d.weekday().to_monday_one_offset() as u8)));
    r.weekdays = days;
    Some(((r, first), n))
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

    #[test]
    fn completing() {
        // one-off
        let mut t = TaskFields::default();
        assert_eq!(t.complete(5, today()), Completed::Done);
        assert_eq!((t.status, t.done_ms), (Status::Done, Some(5)));
        // repeating from due date: overdue weekly task moves one step from its due date
        let mut t = TaskFields { due: Some(Due::on(date(2026, 12, 7))), repeat: Some(Repeat::every(Freq::Weekly, 1)), ..Default::default() };
        assert_eq!(t.complete(9, today()), Completed::Rescheduled(Due::on(date(2026, 12, 14))));
        assert!(t.is_open() && t.history == [9]);
        // repeating from completion
        let mut r = Repeat::every(Freq::Daily, 3);
        r.from_completion = true;
        let mut t = TaskFields { due: Some(Due::at(date(2026, 12, 1), Time::new(8, 0, 0, 0).unwrap())), repeat: Some(r), ..Default::default() };
        assert_eq!(t.complete(9, today()), Completed::Rescheduled(Due { date: "2026-12-23".into(), time: Some("08:00".into()) }));
        // until reached
        let mut r = Repeat::every(Freq::Daily, 1);
        r.until = Some("2026-12-20".into());
        let mut t = TaskFields { due: Some(Due::on(today())), repeat: Some(r), ..Default::default() };
        assert_eq!(t.complete(9, today()), Completed::Finished);
        assert_eq!(t.status, Status::Done);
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
}
