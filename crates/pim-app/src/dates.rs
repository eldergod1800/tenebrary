//! Important dates: what both apps show and change.

use jiff::civil::Date;
use pim_core::dates::{count, days_between, length, parse_day, parse_line, parse_time, DateFields, Firing, Kind};
use pim_core::model::Fields;
use pim_core::{Block, Item, Section, Span};
use serde_json::{json, Value};

use crate::{err, parse_id, tags_of, today, App, Res};

fn fields(item: &Item) -> Option<&DateFields> {
    match &item.fields {
        Fields::Date(d) => Some(d),
        _ => None,
    }
}

/// "in 12 days", "tomorrow", "today"
fn until_text(days: i64) -> String {
    match days {
        0 => "today".into(),
        1 => "tomorrow".into(),
        n => format!("in {}", count(n, "day")),
    }
}

/// "turns 69", "12 years", "5 years ago"; "" when that says nothing.
fn years_text(d: &DateFields, on: Date) -> String {
    match (d.years_on(on), d.kind) {
        (None, _) => String::new(),
        (Some(n), Kind::Birthday) => format!("turns {n}"),
        (Some(n), Kind::Anniversary) => count(n as i64, "year"),
        (Some(n), _) => format!("{} since", count(n as i64, "year")),
    }
}

pub(crate) fn reminder_text(d: &DateFields, f: Firing) -> String {
    let when = match days_between(f.fire, f.on) {
        0 => "Today".to_string(),
        1 => "Tomorrow".to_string(),
        n => format!("In {} · {}", count(n, "day"), f.on.strftime("%a, %b %-d")),
    };
    let years = years_text(d, f.on);
    if years.is_empty() { when } else { format!("{when} · {years}") }
}

fn row(item: &Item, today: Date) -> Value {
    let d = fields(item).cloned().unwrap_or_default();
    let date_text = match d.day() {
        None => String::new(),
        Some(x) if d.no_year => x.strftime("%B %-d").to_string(),
        Some(x) => x.strftime("%B %-d, %Y").to_string(),
    };
    let next = d.next(today).map(|on| {
        let l = length(today, on);
        json!({
            "date": on.to_string(), "dateText": on.strftime("%a, %b %-d, %Y").to_string(), "days": l.days, "text": until_text(l.days),
            "calendar": l.calendar, "weeks": l.weeks, "years": years_text(&d, on),
        })
    });
    let since = d.since(today).filter(|x| *x < today).map(|x| {
        let l = length(x, today);
        json!({ "days": l.days, "daysText": count(l.days, "day"), "calendar": l.calendar, "weeks": l.weeks, "months": l.months })
    });
    json!({
        "id": item.id.to_string(),
        "title": item.title,
        "description": item.body.plain_text().trim(),
        "date": d.date,
        "dateText": date_text,
        "noYear": d.no_year,
        "kind": d.kind.as_str(),
        "yearly": d.yearly,
        "reminders": d.reminders,
        "time": d.time,
        "next": next,
        "since": since,
        "tags": item.tags,
        "updated": item.updated.millis,
    })
}

impl App {
    fn dates(&self) -> Vec<Item> {
        self.vault.as_ref().and_then(|v| v.list(Section::Date, false).ok()).unwrap_or_default()
    }

    /// {"all", "soon" (within 30 days), "birthday", "anniversary", "death", "event"}
    pub fn date_overview(&self) -> String {
        let today = today();
        let items = self.dates();
        let mut o = json!({ "all": items.len(), "soon": items.iter().filter(|i| in_scope(i, "soon", today)).count() });
        for k in Kind::ALL {
            o[k.as_str()] = json!(items.iter().filter(|i| in_scope(i, k.as_str(), today)).count());
        }
        o.to_string()
    }

    /// scope: "all", "soon" or a kind. What comes next is first; what is
    /// over follows, latest first.
    pub fn list_dates(&self, scope: &str, query: &str) -> String {
        let today = today();
        let q = query.trim().to_lowercase();
        let mut items: Vec<Item> = self
            .dates()
            .into_iter()
            .filter(|i| in_scope(i, scope, today))
            .filter(|i| q.is_empty() || i.title.to_lowercase().contains(&q) || i.body.plain_text().to_lowercase().contains(&q))
            .collect();
        items.sort_by_cached_key(|i| {
            let d = fields(i).cloned().unwrap_or_default();
            let k = match (d.next(today), d.since(today)) {
                (Some(n), _) => (0, days_between(today, n)),
                (None, Some(s)) => (1, days_between(s, today)),
                (None, None) => (2, 0),
            };
            (k, i.title.to_lowercase())
        });
        Value::Array(items.iter().map(|i| row(i, today)).collect()).to_string()
    }

    pub fn date_detail(&self, id: &str) -> String {
        let (Some(v), Some(id)) = (&self.vault, parse_id(id)) else { return "{}".into() };
        match v.get(id) {
            Ok(item) if fields(&item).is_some() => row(&item, today()).to_string(),
            _ => "{}".into(),
        }
    }

    /// "Mom's birthday 3/14/1958" → a new date. Without a day it's today.
    pub fn create_date(&mut self, line: &str) -> Res<String> {
        let today = today();
        let (title, typed) = parse_line(line, today);
        if title.is_empty() {
            return Err("Type what the date is for.".into());
        }
        let kind = Kind::guess(&title);
        let mut d = DateFields { kind, yearly: kind.yearly(), date: today.to_string(), ..Default::default() };
        if let Some(t) = typed {
            d.set_day(t, today);
        }
        let mut item = Item::new(Section::Date, title);
        item.fields = Fields::Date(d);
        self.change(|v| v.put(&mut item))?;
        Ok(item.id.to_string())
    }

    /// What a typed day means: "March 14, 1958", or "" if not understood.
    pub fn parse_date(&self, text: &str) -> String {
        match parse_day(text, today()) {
            Some(t) if t.no_year => t.date.strftime("%B %-d").to_string(),
            Some(t) => t.date.strftime("%B %-d, %Y").to_string(),
            None => String::new(),
        }
    }

    /// patch keys: title, description, date (as typed), kind, yearly,
    /// reminders ([days ahead]), time ("HH:MM"), tags.
    pub fn update_date(&mut self, id: &str, patch: &str) -> Res<()> {
        let id = parse_id(id).ok_or("Bad id.")?;
        let p: Value = serde_json::from_str(patch).map_err(err)?;
        let today = today();
        let bad = |m: &str| pim_core::Error::BadFile(m.into());
        self.change(|v| {
            let mut item = v.get(id)?;
            if let Some(t) = p.get("title").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()) {
                item.title = t.to_string();
            }
            if let Some(n) = p.get("description").and_then(Value::as_str) {
                item.body.blocks = n.trim().lines().map(|l| Block::Paragraph { content: vec![Span::plain(l)] }).collect();
            }
            if let Some(tags) = tags_of(&p) {
                item.tags = tags;
            }
            if let Fields::Date(d) = &mut item.fields {
                if let Some(k) = p.get("kind").and_then(Value::as_str).and_then(Kind::parse) {
                    d.kind = k;
                    d.yearly = k.yearly() || d.no_year;
                }
                if let Some(t) = p.get("date").and_then(Value::as_str) {
                    d.set_day(parse_day(t, today).ok_or_else(|| bad("Couldn't read that date. Try “3/14/1958” or “March 14”."))?, today);
                }
                if let Some(y) = p.get("yearly").and_then(Value::as_bool) {
                    // without a year there's nothing else it could be
                    d.yearly = y || d.no_year;
                }
                if let Some(r) = p.get("reminders").and_then(Value::as_array) {
                    let mut r: Vec<u16> = r.iter().filter_map(Value::as_u64).map(|n| n.min(365) as u16).collect();
                    r.sort_unstable();
                    r.dedup();
                    d.reminders = r;
                }
                if let Some(t) = p.get("time").and_then(Value::as_str) {
                    d.time = parse_time(t).ok_or_else(|| bad("Use a time like 09:00."))?.strftime("%H:%M").to_string();
                }
            }
            v.put(&mut item)
        })
    }
}

fn in_scope(item: &Item, scope: &str, today: Date) -> bool {
    let Some(d) = fields(item) else { return false };
    match scope {
        "all" => true,
        "soon" => d.next(today).is_some_and(|n| days_between(today, n) <= 30),
        k => d.kind.as_str() == k,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::ToSpan;
    use pim_core::crypto::KdfParams;

    fn app() -> App {
        let dir = std::env::temp_dir().join(format!("pim-dates-{}", uuid::Uuid::now_v7()));
        let mut a = App::new(dir.join("vault"), dir.join("cache"));
        a.vault = Some(pim_core::Vault::create_with_kdf(dir.join("vault"), "test-password", KdfParams::insecure_for_tests()).unwrap());
        a
    }
    fn j(s: String) -> Value {
        serde_json::from_str(&s).unwrap()
    }

    #[test]
    fn add_count_and_change() {
        let mut a = app();
        let now = today();
        let ago = now.checked_sub(1000.days()).unwrap();
        let id = a.create_date(&format!("Dad died {ago}")).unwrap();
        let r = j(a.date_detail(&id));
        assert_eq!((r["title"].as_str(), r["kind"].as_str(), r["yearly"].as_bool()), (Some("Dad died"), Some("death"), Some(true)));
        assert_eq!(r["since"]["daysText"], "1,000 days");
        assert_eq!(r["since"]["weeks"], "142 weeks, 6 days");

        let trip = a.create_date("Trip in 12 days").unwrap();
        let t = j(a.date_detail(&trip));
        assert_eq!((t["next"]["text"].as_str(), t["since"].is_null(), t["yearly"].as_bool()), (Some("in 12 days"), true, Some(false)));
        a.update_date(&trip, r#"{"description":"Two weeks\nin Maine","reminders":[3,0,3],"time":"7:30"}"#).unwrap();
        let t = j(a.date_detail(&trip));
        assert_eq!((t["description"].as_str(), t["time"].as_str()), (Some("Two weeks\nin Maine"), Some("07:30")));
        assert_eq!(t["reminders"], json!([0, 3]));
        assert!(a.update_date(&trip, r#"{"date":"someday"}"#).is_err());
        assert!(a.update_date(&trip, r#"{"time":"25:00"}"#).is_err());
        assert_eq!(j(a.date_detail(&trip))["next"]["days"], 12, "a refused change leaves it alone");

        let b = a.create_date("Ann's birthday feb 29").unwrap();
        let x = j(a.date_detail(&b));
        assert_eq!((x["dateText"].as_str(), x["noYear"].as_bool(), x["since"].is_null()), (Some("February 29"), Some(true), true));
        a.update_date(&b, r#"{"yearly":false}"#).unwrap();
        assert_eq!(j(a.date_detail(&b))["yearly"], true, "no year: it can only be yearly");

        assert_eq!(j(a.list_dates("all", "")).as_array().unwrap().len(), 3);
        assert_eq!(j(a.list_dates("all", "maine")).as_array().unwrap().len(), 1, "finds the description");
        let o = j(a.date_overview());
        assert_eq!((o["all"].as_u64(), o["death"].as_u64(), o["birthday"].as_u64()), (Some(3), Some(1), Some(1)));
        assert_eq!(j(a.list_dates("soon", ""))[0]["title"], "Trip");
        assert!(a.create_date("  ").is_err());
    }

    #[test]
    fn reminders_reach_every_list() {
        let mut a = app();
        let start = today().to_zoned_datetime(jiff::tz::TimeZone::system()).unwrap().timestamp().as_millisecond() - 1;
        let id = a.create_date("Ann's birthday in 5 days").unwrap(); // "in 5 days": this year, so the first
        a.update_date(&id, r#"{"reminders":[0,5],"time":"00:00"}"#).unwrap();
        let up = j(a.upcoming_reminders(start, 14, 100));
        let items = up["items"].as_array().unwrap();
        assert_eq!(items.len(), 2, "{up}");
        assert_eq!(items[0]["id"], format!("date:{id}"));
        assert!(items[0]["body"].as_str().unwrap().starts_with("In 5 days · "), "{up}");
        assert_eq!(items[1]["body"], "Today");
        assert!(up["next"].as_i64().unwrap() > 0, "next year's");
        assert_eq!(a.next_reminder_ms(start), start + 1);
        assert_eq!(j(a.due_reminders(start, start + 1)).as_array().unwrap().len(), 1);
        assert_eq!(j(a.due_reminders(start + 1, start + 2)).as_array().unwrap().len(), 0, "only once");
        a.delete_item(&id).unwrap();
        assert_eq!(a.next_reminder_ms(start), 0);
    }

    #[test]
    fn wording() {
        let d = |s: &str| s.parse::<Date>().unwrap();
        let f = |k: Kind| DateFields { date: "1986-03-14".into(), kind: k, yearly: true, ..Default::default() };
        let on = |fire: &str| Firing { fire: d(fire), on: d("2027-03-14") };
        assert_eq!(reminder_text(&f(Kind::Birthday), on("2027-03-14")), "Today · turns 41");
        assert_eq!(reminder_text(&f(Kind::Birthday), on("2027-03-07")), "In 7 days · Sun, Mar 14 · turns 41");
        assert_eq!(reminder_text(&f(Kind::Anniversary), on("2027-03-13")), "Tomorrow · 41 years");
        assert_eq!(reminder_text(&f(Kind::Death), on("2027-03-14")), "Today · 41 years since");
    }
}
