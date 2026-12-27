//! Important dates: birthdays, anniversaries, deaths and other days worth
//! keeping, with the time since they happened and the days until they come
//! (round again). The description is the item's body.

use jiff::civil::{Date, Time};
use jiff::{Span, ToSpan, Unit};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A birthday, or the day someone was born.
    Birthday,
    Anniversary,
    Death,
    /// Anything else. Also what a kind from a newer version reads as.
    #[default]
    #[serde(other)]
    Event,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Birthday, Kind::Anniversary, Kind::Death, Kind::Event];

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Birthday => "birthday",
            Kind::Anniversary => "anniversary",
            Kind::Death => "death",
            Kind::Event => "event",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// Comes round every year unless said otherwise.
    pub fn yearly(self) -> bool {
        self != Kind::Event
    }

    /// What a typed title sounds like.
    pub fn guess(title: &str) -> Kind {
        let t = title.to_lowercase();
        let has = |words: &[&str]| t.split(|c: char| !c.is_alphanumeric()).any(|w| words.contains(&w));
        if has(&["birthday", "bday", "born", "birth"]) {
            Kind::Birthday
        } else if has(&["died", "death", "passed", "funeral", "rip"]) {
            Kind::Death
        } else if has(&["anniversary", "wedding", "married", "engaged"]) {
            Kind::Anniversary
        } else {
            Kind::Event
        }
    }
}

/// Stands in for a year nobody knows: a leap year, so 29 February fits.
const NO_YEAR: i16 = 2000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DateFields {
    /// "YYYY-MM-DD". With `no_year` only month and day count.
    pub date: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_year: bool,
    pub kind: Kind,
    pub yearly: bool,
    /// Days ahead to remind; 0 = on the day itself.
    pub reminders: Vec<u16>,
    /// "HH:MM", local: when reminders come.
    pub time: String,
}

impl Default for DateFields {
    fn default() -> Self {
        DateFields { date: String::new(), no_year: false, kind: Kind::Event, yearly: false, reminders: vec![0, 7], time: "09:00".into() }
    }
}

/// A day as someone typed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Typed {
    pub date: Date,
    pub no_year: bool,
}

/// One reminder: goes off on `fire`, about the day `on`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Firing {
    pub fire: Date,
    pub on: Date,
}

/// That month and day in `year`; 29 February is the 28th in other years.
fn in_year(d: Date, year: i16) -> Option<Date> {
    Date::new(year, d.month(), d.day()).or_else(|_| Date::new(year, d.month(), d.day() - 1)).ok()
}

pub fn days_between(from: Date, to: Date) -> i64 {
    from.until((Unit::Day, to)).map(|s| s.get_days() as i64).unwrap_or(0)
}

impl DateFields {
    pub fn day(&self) -> Option<Date> {
        self.date.parse().ok()
    }

    /// Sets a typed day. Without a year: a birthday and the like keep it
    /// open, anything else means the next such day.
    pub fn set_day(&mut self, t: Typed, today: Date) {
        if t.no_year && self.kind.yearly() {
            self.date = in_year(t.date, NO_YEAR).unwrap_or(t.date).to_string();
            self.no_year = true;
            self.yearly = true;
        } else {
            let d = if t.no_year {
                [today.year(), today.year() + 1].into_iter().filter_map(|y| in_year(t.date, y)).find(|d| *d >= today).unwrap_or(t.date)
            } else {
                t.date
            };
            self.date = d.to_string();
            self.no_year = false;
        }
    }

    /// The day it happened, if that's known and has been.
    pub fn since(&self, today: Date) -> Option<Date> {
        self.day().filter(|d| !self.no_year && *d <= today)
    }

    /// The next time it comes: today counts. None: it's over.
    pub fn next(&self, today: Date) -> Option<Date> {
        let d = self.day()?;
        if !self.no_year && (d >= today || !self.yearly) {
            return (d >= today).then_some(d);
        }
        (today.year()..=today.year() + 1).filter_map(|y| in_year(d, y)).find(|x| *x >= today)
    }

    /// Which one `on` is: the 40th birthday, 12 years since. None for the
    /// day itself or an unknown year.
    pub fn years_on(&self, on: Date) -> Option<i16> {
        let d = self.day().filter(|_| !self.no_year)?;
        Some(on.year() - d.year()).filter(|n| *n > 0)
    }

    /// Reminders going off from `from` until `to`, soonest first.
    pub fn firings(&self, from: Date, to: Date) -> Vec<Firing> {
        let mut out = Vec::new();
        for &ahead in &self.reminders {
            let mut at = from.checked_add((ahead as i64).days()).ok();
            while let Some(on) = at.and_then(|a| self.next(a)) {
                let Ok(fire) = on.checked_sub((ahead as i64).days()) else { break };
                if fire > to {
                    break;
                }
                out.push(Firing { fire, on });
                at = on.tomorrow().ok();
            }
        }
        out.sort_by_key(|f| (f.fire, f.on));
        out.dedup();
        out
    }

    pub fn fires_at(&self, day: Date) -> Option<i64> {
        let time: Time = parse_time(&self.time).unwrap_or(Time::constant(9, 0, 0, 0));
        Some(day.to_datetime(time).to_zoned_datetime(jiff::tz::TimeZone::system()).ok()?.timestamp().as_millisecond())
    }
}

/// "21:15", "9:15 PM", "9pm".
pub fn parse_time(s: &str) -> Option<Time> {
    let s = s.trim().to_lowercase().replace('.', "");
    let (t, pm) = match (s.strip_suffix("am"), s.strip_suffix("pm")) {
        (Some(t), _) => (t, Some(false)),
        (_, Some(t)) => (t, Some(true)),
        _ => (s.as_str(), None),
    };
    let t = t.trim();
    let (h, m) = t.split_once(':').or(pm.map(|_| (t, "0")))?;
    let h: i8 = h.parse().ok()?;
    let h = match pm {
        None => h,
        Some(_) if !(1..=12).contains(&h) => return None,
        Some(pm) => h % 12 + if pm { 12 } else { 0 },
    };
    Time::new(h, m.parse().ok()?, 0, 0).ok()
}

/// 12345 → "12,345"
pub fn grouped(n: i64) -> String {
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

pub fn count(n: i64, one: &str) -> String {
    format!("{} {one}{}", grouped(n), if n == 1 { "" } else { "s" })
}

fn joined(parts: &[(i64, &str)]) -> String {
    let p: Vec<String> = parts.iter().filter(|(n, _)| *n > 0).map(|(n, w)| count(*n, w)).collect();
    if p.is_empty() { "0 days".into() } else { p.join(", ") }
}

/// From one day to a later one, in several ways.
pub struct Length {
    pub days: i64,
    /// "3 years, 2 months, 5 days"
    pub calendar: String,
    /// "38 months, 5 days"
    pub months: String,
    /// "165 weeks, 5 days"
    pub weeks: String,
}

pub fn length(from: Date, to: Date) -> Length {
    let days = days_between(from, to).max(0);
    let span = |u: Unit| from.until((u, to)).unwrap_or_default();
    let (y, m) = (span(Unit::Year), span(Unit::Month));
    Length {
        days,
        calendar: joined(&[(y.get_years() as i64, "year"), (y.get_months() as i64, "month"), (y.get_days() as i64, "day")]),
        months: joined(&[(m.get_months() as i64, "month"), (m.get_days() as i64, "day")]),
        weeks: joined(&[(days / 7, "week"), (days % 7, "day")]),
    }
}

/// "today", "3/14/1958", "3/14/58", "march 14 1958", "14 mar", "2027-06-01",
/// "in 3 weeks", "10 days ago". A two-digit year is the latest one that
/// isn't more than ten years ahead.
pub fn parse_day(text: &str, today: Date) -> Option<Typed> {
    let t = text.trim().to_lowercase().replace(',', " ");
    let w: Vec<&str> = t.split_whitespace().collect();
    let known = |date: Date| Some(Typed { date, no_year: false });
    let span = |n: &str, unit: &str| -> Option<Span> {
        let n: i64 = n.parse().ok().filter(|n| (0..=100_000).contains(n))?;
        match unit.trim_end_matches('s') {
            "day" => Some(n.days()),
            "week" => Some((n * 7).days()),
            "month" if n <= 1200 => Some(n.months()),
            "year" if n <= 1000 => Some(n.years()),
            _ => None,
        }
    };
    match w.as_slice() {
        ["today"] => return known(today),
        ["yesterday"] => return known(today.yesterday().ok()?),
        ["tomorrow"] => return known(today.tomorrow().ok()?),
        ["in", n, unit] => return known(today.checked_add(span(n, unit)?).ok()?),
        [n, unit, "ago"] => return known(today.checked_sub(span(n, unit)?).ok()?),
        [one] => {
            if let Ok(d) = one.parse::<Date>() {
                return known(d);
            }
        }
        _ => {}
    }
    let month = |s: &str| -> Option<i8> {
        const M: [&str; 12] =
            ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
        let s = s.trim_end_matches('.');
        M.iter().position(|x| s.len() >= 3 && (x.starts_with(s) || (s == "sept" && *x == "september"))).map(|i| i as i8 + 1)
    };
    let day = |s: &str| -> Option<i8> {
        let s = ["st", "nd", "rd", "th"].iter().find_map(|e| s.strip_suffix(e)).unwrap_or(s);
        s.parse().ok()
    };
    let year = |s: &str| -> Option<i16> {
        let y: i16 = s.parse().ok()?;
        match s.len() {
            2 => Some(if 2000 + y > today.year() + 10 { 1900 + y } else { 2000 + y }),
            4 => Some(y),
            _ => None,
        }
    };
    let make = |m: Option<i8>, d: Option<i8>, y: Option<&str>| match y {
        Some(y) => known(Date::new(year(y)?, m?, d?).ok()?),
        None => Some(Typed { date: Date::new(NO_YEAR, m?, d?).ok()?, no_year: true }),
    };
    match w.as_slice() {
        [one] if one.contains('/') => match one.split('/').collect::<Vec<_>>().as_slice() {
            [m, d] => make(m.parse().ok(), d.parse().ok(), None),
            [m, d, y] => make(m.parse().ok(), d.parse().ok(), Some(y)),
            _ => None,
        },
        [a, b] if month(a).is_some() => make(month(a), day(b), None),
        [a, b] => make(month(b), day(a), None),
        [a, b, y] if month(a).is_some() => make(month(a), day(b), Some(y)),
        [a, b, y] => make(month(b), day(a), Some(y)),
        _ => None,
    }
}

/// "Mom's birthday 3/14/1958" → ("Mom's birthday", that day). Without a day
/// at the end the whole line is the title.
pub fn parse_line(line: &str, today: Date) -> (String, Option<Typed>) {
    let words: Vec<&str> = line.split_whitespace().collect();
    for n in (1..=3.min(words.len().saturating_sub(1))).rev() {
        let (title, tail) = words.split_at(words.len() - n);
        if let Some(t) = parse_day(&tail.join(" "), today) {
            let mut title = title.to_vec();
            while title.len() > 1 && title.last().is_some_and(|w| ["on", "-", "–", "—", ":"].contains(&w.to_lowercase().as_str())) {
                title.pop();
            }
            return (title.join(" ").trim_end_matches([',', ':']).to_string(), Some(t));
        }
    }
    (words.join(" "), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }
    fn f(date: &str, kind: Kind) -> DateFields {
        DateFields { date: date.into(), kind, yearly: kind.yearly(), ..Default::default() }
    }

    #[test]
    fn counts_since_and_until() {
        let today = d("2026-12-25");
        let l = length(d("2023-10-20"), today);
        assert_eq!((l.days, l.calendar.as_str()), (1162, "3 years, 2 months, 5 days"));
        assert_eq!((l.months.as_str(), l.weeks.as_str()), ("38 months, 5 days", "166 weeks"));
        assert_eq!(length(today, today).calendar, "0 days");
        assert_eq!(length(d("2026-12-24"), today).calendar, "1 day");
        assert_eq!(length(d("1958-03-14"), today).weeks, "3,589 weeks");
        assert_eq!(grouped(1234567), "1,234,567");
        assert_eq!(grouped(999), "999");

        let b = f("1958-03-14", Kind::Birthday);
        assert_eq!(b.next(today), Some(d("2027-03-14")));
        assert_eq!(b.years_on(d("2027-03-14")), Some(69));
        assert_eq!(b.next(d("2027-03-14")), Some(d("2027-03-14")), "the day itself counts");
        assert_eq!(b.next(d("2027-03-15")), Some(d("2028-03-14")));
        assert_eq!(b.since(today), Some(d("1958-03-14")));

        let trip = f("2027-06-01", Kind::Event);
        assert_eq!((trip.next(today), trip.since(today), trip.years_on(d("2027-06-01"))), (Some(d("2027-06-01")), None, None));
        let past = f("2024-06-01", Kind::Event);
        assert_eq!((past.next(today), past.since(today)), (None, Some(d("2024-06-01"))));
        // a wedding that is still to come, then its anniversaries
        let w = f("2027-06-01", Kind::Anniversary);
        assert_eq!((w.next(today), w.years_on(d("2027-06-01"))), (Some(d("2027-06-01")), None));
        assert_eq!(w.next(d("2027-06-02")), Some(d("2028-06-01")));
        assert_eq!(DateFields::default().next(today), None, "no date yet");
    }

    #[test]
    fn leap_days_and_unknown_years() {
        let b = f("1992-02-29", Kind::Birthday);
        assert_eq!(b.next(d("2027-01-01")), Some(d("2027-02-28")));
        assert_eq!(b.next(d("2028-01-01")), Some(d("2028-02-29")));
        assert_eq!(b.next(d("2027-03-01")), Some(d("2028-02-29")));

        let today = d("2026-12-25");
        let mut m = f("", Kind::Birthday);
        m.set_day(parse_day("feb 29", today).unwrap(), today);
        assert!(m.no_year && m.yearly);
        assert_eq!((m.since(today), m.next(today), m.years_on(d("2027-02-28"))), (None, Some(d("2027-02-28")), None));
        m.set_day(parse_day("2/29/1992", today).unwrap(), today);
        assert!(!m.no_year);
        // something that isn't yearly means the next such day
        let mut e = f("", Kind::Event);
        e.set_day(parse_day("jul 4", today).unwrap(), today);
        assert_eq!((e.date.as_str(), e.no_year), ("2027-07-04", false));
        e.set_day(parse_day("12/25", today).unwrap(), today);
        assert_eq!(e.date, "2026-12-25", "today still counts");
    }

    #[test]
    fn reminders_go_off_ahead_and_on_the_day() {
        let b = f("1958-01-03", Kind::Birthday); // a week ahead is last year's December
        let fires = |a: &str, z: &str| b.firings(d(a), d(z)).iter().map(|x| format!("{}>{}", x.fire, x.on)).collect::<Vec<_>>();
        assert_eq!(fires("2026-12-25", "2027-01-31"), ["2026-12-27>2027-01-03", "2027-01-03>2027-01-03"]);
        assert_eq!(fires("2026-12-28", "2027-01-02"), Vec::<String>::new());
        assert_eq!(fires("2026-12-27", "2026-12-27").len(), 1);
        assert_eq!(fires("2027-01-01", "2028-12-31").len(), 4, "the day in 2027 and 2028, and a week before 2028's and 2029's");
        let over = f("2024-06-01", Kind::Event);
        assert!(over.firings(d("2026-12-25"), d("2030-01-01")).is_empty());
        // a reminder longer ahead than a year still ends
        let far = DateFields { reminders: vec![400], ..b.clone() };
        assert_eq!(far.firings(d("2026-12-25"), d("2027-12-25")).len(), 1);
        let none = DateFields { reminders: vec![], ..b };
        assert!(none.firings(d("2026-12-25"), d("2030-01-01")).is_empty());
    }

    #[test]
    fn typed_lines() {
        let today = d("2026-12-25");
        let p = |s: &str| {
            let (t, x) = parse_line(s, today);
            (t, x.map(|x| (x.date.to_string(), x.no_year)))
        };
        let got = |t: &str, date: &str, no_year: bool| (t.to_string(), Some((date.to_string(), no_year)));
        assert_eq!(p("Mom's birthday 3/14/1958"), got("Mom's birthday", "1958-03-14", false));
        assert_eq!(p("Mom's birthday 3/14/58"), got("Mom's birthday", "1958-03-14", false));
        assert_eq!(p("Mom's birthday on March 14th"), got("Mom's birthday", "2000-03-14", true));
        assert_eq!(p("Dad died Oct 20, 2023"), got("Dad died", "2023-10-20", false));
        assert_eq!(p("Dad died: 20 oct 2023"), got("Dad died", "2023-10-20", false));
        assert_eq!(p("Vacation in 3 weeks"), got("Vacation", "2027-01-15", false));
        assert_eq!(p("Quit smoking 10 days ago"), got("Quit smoking", "2026-12-15", false));
        assert_eq!(p("Moved in 2019-05-01"), got("Moved in", "2019-05-01", false));
        assert_eq!(p("Our wedding"), ("Our wedding".into(), None));
        assert_eq!(p("Route 66"), ("Route 66".into(), None));
        assert_eq!(p("today"), ("today".into(), None), "a date alone is no title");
        for bad in ["feb 30", "13/1", "2/30/2020", "", "in 9999999999 days", "in 5000 years", "ma 5"] {
            assert_eq!(parse_day(bad, today), None, "{bad}");
        }
        assert_eq!(Kind::guess("Mom's birthday"), Kind::Birthday);
        assert_eq!(Kind::guess("Dad passed away"), Kind::Death);
        assert_eq!(Kind::guess("Our wedding"), Kind::Anniversary);
        assert_eq!(Kind::guess("Trip to Maine"), Kind::Event);
    }

    #[test]
    fn reads_newer_and_older_versions() {
        let x: DateFields = serde_json::from_str(r#"{"date":"2020-01-02","kind":"graduation","mystery":1}"#).unwrap();
        assert_eq!((x.kind, x.date.as_str(), x.time.as_str()), (Kind::Event, "2020-01-02", "09:00"));
    }

    #[test]
    fn times_are_read_both_ways() {
        let t = |s: &str| parse_time(s).map(|t| t.strftime("%H:%M").to_string()).unwrap_or_default();
        for (text, want) in [
            ("21:15", "21:15"), ("9:15 PM", "21:15"), ("9:15pm", "21:15"), ("9 p.m.", "21:00"), ("8:05", "08:05"),
            ("12:30 AM", "00:30"), ("12 pm", "12:00"), ("0:10", "00:10"), ("13 pm", ""), ("25:00", ""), ("9", ""), ("", ""), ("pm", ""),
        ] {
            assert_eq!(t(text), want, "{text}");
        }
    }
}
