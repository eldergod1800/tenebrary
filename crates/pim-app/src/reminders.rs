//! Reminders for a phone whose vault is locked.
//!
//! After each sync round a device leaves a **plan** on the server: the next
//! reminders, sealed in two layers with their own keys. A locked phone holds
//! only what the user allowed: the key to the *times* layer and, unless
//! titles are hidden, the key to the *text* layer. Both are derived one way
//! from the master key, so neither opens anything else in the vault. The
//! phone fetches the plan with a token that opens nothing else either.
//!
//! - Times are wall-clock times ("2026-12-26T09:00"): each phone goes by the
//!   time zone it is in.
//! - Both layers are padded, so their size says little about how many
//!   reminders there are or how long their titles.
//! - `seen` says which changes a plan takes into account. A phone never
//!   swaps its plan for one that misses a change it knows about.

use base64::Engine;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use pim_core::crypto::{open, seal, Key};
use pim_core::model::Fields;
use pim_core::{hex, Section, Vault};
use pim_sync::Seen;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{due_text, habit_of, today};

const DAYS: i64 = 14;
const MAX: usize = 100;
const PAD: usize = 4096;
const WALL: &str = "%Y-%m-%dT%H:%M";
const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

/// When a reminder goes off, in local time. Names it together with its id.
pub(crate) fn wall(at_ms: i64) -> String {
    jiff::Timestamp::from_millisecond(at_ms).map(|t| t.to_zoned_datetime(TimeZone::system()).strftime(WALL).to_string()).unwrap_or_default()
}

/// Reminders of important dates going off after `after_ms`, on days up to
/// `to`; one-off dates further ahead too. Worded for the day they go off.
pub(crate) fn of_dates(v: &Vault, after_ms: i64, to: jiff::civil::Date) -> Vec<(i64, Value)> {
    let mut out = Vec::new();
    let Some(from) = jiff::Timestamp::from_millisecond(after_ms).ok().map(|t| t.to_zoned_datetime(TimeZone::system()).date()) else { return out };
    for item in v.list(Section::Date, false).unwrap_or_default() {
        let Fields::Date(d) = &item.fields else { continue };
        for f in d.firings(from, to) {
            let Some(at) = d.fires_at(f.fire).filter(|at| *at > after_ms) else { continue };
            let body = crate::dates::reminder_text(d, f);
            out.push((at, json!({ "id": format!("date:{}", item.id), "title": item.title, "body": body, "at": at, "wall": wall(at) })));
        }
    }
    out
}

/// Reminders after `after_ms`, soonest first: at most `max` within `days`
/// days, and when the first one left out is due (0 = nothing left out).
/// Texts are worded for the day a reminder goes off.
pub(crate) fn upcoming(v: &Vault, after_ms: i64, days: i64, max: usize) -> (Vec<Value>, i64) {
    /// How far ahead habits (which never end) are searched for the next one.
    const HABIT_DAYS: i64 = 60;
    let tz = TimeZone::system();
    let day_of = |ms: i64| jiff::Timestamp::from_millisecond(ms).ok().map(|t| t.to_zoned_datetime(tz.clone()).date());
    let mut all: Vec<(i64, Value)> = Vec::new();
    for item in v.list(Section::Task, false).unwrap_or_default() {
        let Fields::Task(t) = &item.fields else { continue };
        for at in t.reminder_times().into_iter().filter(|at| *at > after_ms) {
            let Some(day) = day_of(at) else { continue };
            let when = t.due.as_ref().map(|d| due_text(d, day)).unwrap_or_default();
            let body = if t.list.is_empty() { format!("Due {when}") } else { format!("Due {when} · {}", t.list) };
            all.push((at, json!({ "id": item.id.to_string(), "title": item.title, "body": body, "at": at, "wall": wall(at) })));
        }
    }
    if let Some(first) = day_of(after_ms) {
        for item in v.list(Section::Habit, false).unwrap_or_default() {
            let Some(h) = habit_of(&item) else { continue };
            let mut day = first;
            for _ in 0..=days.max(HABIT_DAYS) {
                for at in h.reminder_times(day).into_iter().filter(|at| *at > after_ms) {
                    let mut body = h.schedule.describe();
                    let prog = h.progress_text(day);
                    if !prog.is_empty() {
                        body = format!("{prog} · {body}");
                    }
                    all.push((at, json!({ "id": format!("habit:{}", item.id), "title": item.title, "body": body, "at": at, "wall": wall(at) })));
                }
                let Ok(next) = day.tomorrow() else { break };
                day = next;
            }
        }
    }
    // A year and a bit: every yearly date comes by once, so `next` is right.
    if let Some(to) = day_of(after_ms.saturating_add(400 * 86_400_000)) {
        all.extend(of_dates(v, after_ms, to));
    }
    all.sort_by_key(|(at, _)| *at);
    let until = after_ms.saturating_add(days.saturating_mul(86_400_000));
    let n = all.iter().take(max).take_while(|(at, _)| *at <= until).count();
    let next = all.get(n).map_or(0, |(at, _)| *at);
    (all.into_iter().take(n).map(|(_, v)| v).collect(), next)
}

#[derive(Serialize, Deserialize)]
struct Entry {
    id: String,
    at: String,
}

/// The times layer.
#[derive(Serialize, Deserialize)]
struct Plan {
    v: u32,
    items: Vec<Entry>,
    /// When the first reminder left out is due.
    #[serde(default)]
    next: Option<String>,
    seen: Seen,
    /// Made while this device still had changes to upload.
    #[serde(default)]
    pending: bool,
    /// The sealed text layer: [[title, body], …] in the order of `items`.
    texts: String,
}

/// What a locked phone keeps (in its secure storage).
#[derive(Clone, Serialize, Deserialize)]
pub struct Access {
    vault: String,
    times: String,
    /// Absent: titles stay hidden.
    #[serde(default)]
    text: Option<String>,
    pub(crate) url: String,
    pub(crate) account: String,
    pub(crate) token: String,
}

fn key(hex_key: &str) -> Option<Key> {
    hex::decode(hex_key).and_then(|b| b.try_into().ok()).map(Key::from_bytes)
}

fn hex_of(k: &Key) -> String {
    k.as_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

fn times_key(v: &Vault) -> Key {
    v.subkey("reminders/v1/times")
}

fn text_key(v: &Vault) -> Key {
    v.subkey("reminders/v1/text")
}

fn aad(layer: &str, vault: &str) -> Vec<u8> {
    format!("pim/v1/reminders/{layer}/{vault}").into_bytes()
}

/// Spaces after JSON are harmless, so padding is just that.
fn padded(mut b: Vec<u8>) -> Vec<u8> {
    b.resize(b.len().div_ceil(PAD) * PAD, b' ');
    b
}

impl Access {
    pub(crate) fn new(v: &Vault, titles: bool, url: &str, account: &str, token: &str) -> Access {
        Access {
            vault: v.vault_id().to_string(),
            times: hex_of(&times_key(v)),
            text: titles.then(|| hex_of(&text_key(v))),
            url: url.into(),
            account: account.into(),
            token: token.into(),
        }
    }

    pub fn from_json(s: &str) -> Option<Access> {
        serde_json::from_str(s).ok()
    }

    fn plan(&self, sealed: &[u8]) -> Option<Plan> {
        let p: Plan = serde_json::from_slice(&open(&key(&self.times)?, &aad("times", &self.vault), sealed).ok()?).ok()?;
        (p.v == 1).then_some(p)
    }

    /// Whether `new` may replace `current`: it opens, isn't the same, and
    /// takes every change into account that `current` does.
    pub fn accepts(&self, current: &[u8], new: &[u8]) -> bool {
        let Some(n) = self.plan(new) else { return false };
        let Some(c) = self.plan(current) else { return true };
        current != new && !n.pending && !c.pending && c.seen.iter().all(|(d, s)| n.seen.get(d).copied().unwrap_or(0) >= *s)
    }

    /// {"items": [{id, at (ms), wall, title, body}], "next": ms} for a time
    /// zone ("America/Chicago"; empty or unknown = this device's), or "".
    pub fn read(&self, sealed: &[u8], zone: &str) -> String {
        let Some(p) = self.plan(sealed) else { return String::new() };
        let tz = TimeZone::get(zone).unwrap_or_else(|_| TimeZone::system());
        let ms = |w: &str| Some(DateTime::strptime(WALL, w).ok()?.to_zoned_datetime(tz.clone()).ok()?.timestamp().as_millisecond());
        let texts: Vec<(String, String)> = self
            .text
            .as_deref()
            .and_then(key)
            .and_then(|k| open(&k, &aad("text", &self.vault), &B64.decode(&p.texts).ok()?).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let hidden = ("Reminder".to_string(), "Open Tenebrary to see it.".to_string());
        let items: Vec<Value> = p
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let (title, body) = texts.get(i).unwrap_or(&hidden);
                Some(json!({ "id": e.id, "at": ms(&e.at)?, "wall": e.at, "title": title, "body": body }))
            })
            .collect();
        json!({ "items": items, "next": p.next.as_deref().and_then(ms).unwrap_or(0) }).to_string()
    }
}

/// The plan as plaintext layers: what to compare to see if it changed.
pub(crate) fn draft(v: &Vault, seen: &Seen) -> (String, String) {
    // From the start of the day, so the plan doesn't change (and the server
    // doesn't see a new one) each time a reminder goes off.
    let from = today().to_zoned_datetime(TimeZone::system()).map(|z| z.timestamp().as_millisecond() - 1).unwrap_or(0);
    let (items, next) = upcoming(v, from, DAYS, MAX);
    let s = |i: &Value, k: &str| i[k].as_str().unwrap_or("").to_string();
    let texts: Vec<(String, String)> = items.iter().map(|i| (s(i, "title"), s(i, "body"))).collect();
    let plan = Plan {
        v: 1,
        items: items.iter().map(|i| Entry { id: s(i, "id"), at: s(i, "wall") }).collect(),
        next: (next > 0).then(|| wall(next)),
        seen: seen.clone(),
        pending: crate::sync::has_pending(v),
        texts: String::new(),
    };
    (serde_json::to_string(&plan).unwrap_or_default(), serde_json::to_string(&texts).unwrap_or_default())
}

pub(crate) fn seal_draft(v: &Vault, (plan, texts): &(String, String)) -> Option<Vec<u8>> {
    let id = v.vault_id().to_string();
    let mut p: Plan = serde_json::from_str(plan).ok()?;
    p.texts = B64.encode(seal(&text_key(v), &aad("text", &id), &padded(texts.clone().into_bytes())));
    Some(seal(&times_key(v), &aad("times", &id), &padded(serde_json::to_vec(&p).ok()?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pim_core::crypto::KdfParams;
    use uuid::Uuid;

    fn vault() -> Vault {
        let dir = std::env::temp_dir().join(format!("pim-plan-{}", Uuid::now_v7()));
        Vault::create_with_kdf(dir, "test-password", KdfParams::insecure_for_tests()).unwrap()
    }

    fn sealed(v: &Vault, items: &[(&str, &str, &str)], seen: &[(u8, u64)], pending: bool) -> Vec<u8> {
        let plan = Plan {
            v: 1,
            items: items.iter().map(|(id, at, _)| Entry { id: id.to_string(), at: at.to_string() }).collect(),
            next: None,
            seen: seen.iter().map(|(d, s)| (Uuid::from_bytes([*d; 16]), *s)).collect(),
            pending,
            texts: String::new(),
        };
        let texts: Vec<_> = items.iter().map(|(_, _, t)| (*t, "Due Today")).collect();
        seal_draft(v, &(serde_json::to_string(&plan).unwrap(), serde_json::to_string(&texts).unwrap())).unwrap()
    }

    #[test]
    fn follows_the_phones_time_zone_and_hides_titles() {
        let v = vault();
        let p = sealed(&v, &[("a", "2026-12-26T09:00", "Email the vet")], &[], false);
        let full = Access::new(&v, true, "", "", "");
        let at = |zone: &str| serde_json::from_str::<Value>(&full.read(&p, zone)).unwrap()["items"][0]["at"].as_i64().unwrap();
        assert_eq!(at("America/Chicago") - at("America/New_York"), 3_600_000, "9:00 is an hour later there");
        assert!(full.read(&p, "").contains("Email the vet"));

        let hidden = Access::new(&v, false, "", "", "");
        let r = hidden.read(&p, "America/New_York");
        assert!(!r.contains("vet") && r.contains("\"title\":\"Reminder\""), "{r}");
        assert!(!serde_json::to_string(&hidden).unwrap().contains(&hex_of(&text_key(&v))), "no text key on the phone");
        // the times layer alone doesn't show titles either
        let raw = open(&times_key(&v), &aad("times", &v.vault_id().to_string()), &p).unwrap();
        assert!(!String::from_utf8(raw).unwrap().contains("vet"));
        // another vault's keys open nothing
        assert_eq!(Access::new(&vault(), true, "", "", "").read(&p, ""), "");
    }

    #[test]
    fn never_goes_back_to_a_plan_that_misses_a_change() {
        let v = vault();
        let a = Access::new(&v, true, "", "", "");
        let cur = sealed(&v, &[], &[(1, 5), (2, 3)], false);
        assert!(a.accepts(&cur, &sealed(&v, &[], &[(1, 6), (2, 3)], false)), "newer");
        assert!(a.accepts(&cur, &sealed(&v, &[], &[(1, 6), (2, 3), (3, 1)], false)), "a third device");
        assert!(!a.accepts(&cur, &sealed(&v, &[], &[(1, 9), (2, 2)], false)), "misses device 2's last change");
        assert!(!a.accepts(&cur, &sealed(&v, &[], &[(1, 9)], false)), "doesn't know device 2");
        let quiet = sealed(&v, &[], &[(1, 5), (4, 0)], false);
        assert!(a.accepts(&quiet, &sealed(&v, &[], &[(1, 6)], false)), "a phone that never uploaded anything isn't listed");
        assert!(!a.accepts(&cur, &cur) && !a.accepts(&cur, b"junk"));
        let unsent = sealed(&v, &[], &[(1, 5), (2, 3)], true);
        assert!(!a.accepts(&unsent, &sealed(&v, &[], &[(1, 9), (2, 9)], false)), "this phone has changes nobody else saw");
        assert!(a.accepts(b"", &cur), "nothing yet");
    }

    #[test]
    fn size_says_little() {
        let v = vault();
        let one = sealed(&v, &[("a", "2026-12-26T09:00", "x")], &[], false);
        let three = sealed(&v, &[("a", "2026-12-26T09:00", "A much longer title"), ("b", "2026-12-26T10:00", "y"), ("c", "2026-12-26T11:00", "z")], &[], false);
        assert_eq!(one.len(), three.len());
    }
}
