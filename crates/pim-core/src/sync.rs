//! Sync: what travels between devices, and how two versions of an item merge.
//!
//! Every device appends encrypted **records** to its own log on the sync
//! target (`<device>/<seq>`), so the target learns nothing but sizes and
//! timing: item ids, sections and titles are all inside the ciphertext.
//!
//! Every version says which edits it includes ([`Version`]), so an old one is
//! ignored and a newer one is taken as it is. Only versions edited apart are
//! merged: three ways, against the **base**, the last version of the item
//! this device and the sync target agreed on (kept locally per item).
//!
//! - A field only one side changed takes that change.
//! - A field both sides changed takes the later one (HLC, then device id), so
//!   every device picks the same winner and they all end up identical.
//! - Nested objects merge key by key, so a habit's check-ins merge per day
//!   and a task's due date and title merge separately.
//! - Tags merge as a set (adds and removals from both sides apply).
//! - The **body** is not merged inside: if both sides changed it, the later
//!   body wins and the other becomes a **conflict copy**, a separate item
//!   whose id is derived from its content, so both devices create the same
//!   copy rather than two.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::model::{Hlc, Item};

/// What a device uploads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Record {
    /// An item as it is now (tombstoned items included).
    Item {
        item: Box<Item>,
        /// Which edits it includes. Absent: written before 0.2.10.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<Version>,
        /// Merged without a common earlier version (see [`Relation::Apart`]):
        /// gives way to a proper merge of the same edits.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        rough: bool,
    },
    /// A small synced setting (e.g. the list of task lists), with its HLC.
    Meta {
        key: String,
        value: Value,
        hlc: Hlc,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<Version>,
    },
    /// The item was deleted for good (trash emptied), as of `version`: an
    /// edit the deleting device hadn't seen survives.
    Purge {
        id: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<Version>,
    },
}

/// Which edits a version of an item includes: per device, the last one. It
/// tells an old version (to ignore) from one edited at the same time (to
/// merge), whatever order the records arrive in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    /// The state it grew from, if that was written before versions existed.
    #[serde(default)]
    pub floor: Hlc,
    #[serde(default)]
    pub edits: BTreeMap<Uuid, Hlc>,
}

impl Version {
    pub fn floor(at: Hlc) -> Version {
        Version { floor: at, edits: BTreeMap::new() }
    }

    /// Includes everything `other` does.
    pub fn covers(&self, other: &Version) -> bool {
        self.floor >= other.floor && other.edits.iter().all(|(d, at)| self.edits.get(d).is_some_and(|mine| mine >= at))
    }

    pub fn join(&mut self, other: &Version) {
        self.floor = self.floor.max(other.floor);
        for (d, at) in &other.edits {
            let e = self.edits.entry(*d).or_default();
            *e = (*e).max(*at);
        }
    }

    pub fn latest(&self) -> Hlc {
        self.edits.values().copied().max().unwrap_or_default().max(self.floor)
    }

    /// Adds an edit by `device`, later than all the others.
    pub fn edited(mut self, device: Uuid, at: Hlc) -> Version {
        let at = if at > self.latest() { at } else { self.latest().tick(0) };
        self.edits.insert(device, at);
        self
    }

    /// The version of something that may predate versions.
    pub fn of(version: &Option<Version>, updated: Hlc) -> Version {
        version.clone().unwrap_or_else(|| Version::floor(updated))
    }
}

/// How a remote version relates to the local one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    /// The same edits.
    Same,
    /// The local one already includes it.
    Older,
    /// It includes the local one.
    Newer,
    /// Each has edits the other lacks. `base_ok`: the stored base is an
    /// earlier version of both, so it can tell who changed what.
    Apart { base_ok: bool },
}

/// Compares two versions (each with its `updated` time). `dirty`: the local
/// one has edits that weren't uploaded.
///
/// Records from before 0.2.10 carry no version. A device always read the
/// others' records before uploading, so among those the time decides.
pub fn relate(local: (&Option<Version>, Hlc), dirty: bool, base: Option<(&Option<Version>, Hlc)>, remote: (&Option<Version>, Hlc)) -> Relation {
    if let (Some(l), Some(r)) = (local.0, remote.0) {
        return match (l.covers(r), r.covers(l)) {
            (true, true) => Relation::Same,
            (true, false) => Relation::Older,
            (false, true) => Relation::Newer,
            (false, false) => Relation::Apart {
                base_ok: base.is_some_and(|(b, at)| b.as_ref().map_or(at <= remote.1, |b| r.covers(b))),
            },
        };
    }
    let known = if dirty { base.map(|b| b.1) } else { Some(local.1) };
    if known.is_some_and(|at| remote.1 < at) {
        return if remote.0.is_none() { Relation::Older } else { Relation::Apart { base_ok: false } };
    }
    if dirty { Relation::Apart { base_ok: base.is_some() } } else { Relation::Newer }
}

/// The plaintext inside one encrypted record file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    /// Format version of the envelope.
    pub v: u32,
    /// Device that wrote it.
    pub device: Uuid,
    pub record: Record,
}

pub const ENVELOPE_VERSION: u32 = 1;

/// Result of merging a remote version into the local one.
#[derive(Clone, Debug, PartialEq)]
pub struct Merged {
    pub item: Item,
    /// The losing body, kept as a new item, when both sides changed the text.
    pub conflict: Option<Item>,
}

/// Merges `remote` (written by `remote_device`) into `local` (this device's
/// current version) against `base`, the last version both agreed on.
/// The result does not depend on which side is "local": merging the other
/// way round gives the same item and the same conflict copy.
pub fn merge_items(base: Option<&Item>, local: &Item, local_device: Uuid, remote: &Item, remote_device: Uuid) -> Merged {
    if local == remote {
        return Merged { item: local.clone(), conflict: None };
    }
    let remote_wins = (remote.updated, remote_device) > (local.updated, local_device);
    let (winner, loser) = if remote_wins { (remote, local) } else { (local, remote) };

    let to_obj = |i: &Item| -> Map<String, Value> {
        match serde_json::to_value(i) {
            Ok(Value::Object(m)) => m,
            _ => Map::new(),
        }
    };
    let (mut l, mut r) = (to_obj(local), to_obj(remote));
    let mut b = base.map(to_obj);

    // Body: whole, with a conflict copy when both changed it.
    let lb = l.remove("body").unwrap_or(Value::Null);
    let rb = r.remove("body").unwrap_or(Value::Null);
    let bb = b.as_mut().and_then(|b| b.remove("body"));
    let mut conflict = None;
    let body = if lb == rb {
        lb
    } else if bb.as_ref() == Some(&lb) {
        rb
    } else if bb.as_ref() == Some(&rb) {
        lb
    } else {
        // Both changed it (or there's no common base): the later wins.
        if !loser.body.blocks.is_empty() {
            conflict = Some(conflict_copy(loser, if remote_wins { local_device } else { remote_device }));
        }
        if remote_wins { rb } else { lb }
    };

    // Tags: as a set.
    let tags = merge_tags(base.map(|b| b.tags.as_slice()), &local.tags, &remote.tags, &winner.tags);
    for m in [Some(&mut l), Some(&mut r), b.as_mut()].into_iter().flatten() {
        m.remove("tags");
        m.remove("created");
        m.remove("updated");
    }

    let rest = merge3(b.map(Value::Object).as_ref(), &Value::Object(l), &Value::Object(r), remote_wins);
    let mut obj = match rest {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    obj.insert("body".into(), body);
    obj.insert("tags".into(), serde_json::to_value(tags).unwrap_or(Value::Array(vec![])));
    obj.insert("created".into(), serde_json::to_value(local.created.min(remote.created)).unwrap_or(Value::Null));
    obj.insert("updated".into(), serde_json::to_value(local.updated.max(remote.updated)).unwrap_or(Value::Null));
    let item = serde_json::from_value(Value::Object(obj)).unwrap_or_else(|_| winner.clone());
    Merged { item, conflict }
}

/// Three-way merge of JSON values. Objects merge key by key; anything else
/// that both sides changed goes to the winner. A missing key counts as null.
pub fn merge3(base: Option<&Value>, local: &Value, remote: &Value, remote_wins: bool) -> Value {
    if local == remote {
        return local.clone();
    }
    if let Some(b) = base {
        if local == b {
            return remote.clone();
        }
        if remote == b {
            return local.clone();
        }
    }
    if let (Value::Object(lo), Value::Object(ro)) = (local, remote) {
        // A base that lacked this object (e.g. a habit with no check-ins yet,
        // skipped when serialized) counts as an empty one.
        let empty = Map::new();
        let bo = match base {
            Some(Value::Object(m)) => Some(m),
            Some(Value::Null) => Some(&empty),
            _ => None,
        };
        let mut keys: Vec<&String> = lo.keys().chain(ro.keys()).collect();
        if let Some(bo) = bo {
            keys.extend(bo.keys());
        }
        keys.sort();
        keys.dedup();
        let mut out = Map::new();
        for k in keys {
            let lv = lo.get(k).unwrap_or(&Value::Null);
            let rv = ro.get(k).unwrap_or(&Value::Null);
            let v = match (bo, base) {
                (Some(bo), _) => merge3(Some(bo.get(k).unwrap_or(&Value::Null)), lv, rv, remote_wins),
                // No base at all: a key only one side has is kept.
                (None, None) if lv.is_null() => rv.clone(),
                (None, None) if rv.is_null() => lv.clone(),
                _ => merge3(None, lv, rv, remote_wins),
            };
            if !v.is_null() {
                out.insert(k.clone(), v);
            }
        }
        return Value::Object(out);
    }
    if remote_wins { remote.clone() } else { local.clone() }
}

/// Set merge: what's in the base, plus both sides' additions, minus both
/// sides' removals. Order follows the winner, then additions.
/// [`merge_tags`] for setting lists (task lists, note folders): local order first.
pub fn merge_set(base: Option<&[String]>, local: &[String], remote: &[String]) -> Vec<String> {
    merge_tags(base, local, remote, local)
}

fn merge_tags(base: Option<&[String]>, local: &[String], remote: &[String], winner: &[String]) -> Vec<String> {
    let base = base.unwrap_or(&[]);
    let removed = |side: &[String], t: &String| base.contains(t) && !side.contains(t);
    let mut out: Vec<String> = Vec::new();
    for t in winner.iter().chain(local).chain(remote) {
        if !out.contains(t) && !removed(local, t) && !removed(remote, t) {
            out.push(t.clone());
        }
    }
    out
}

/// The losing version's text as an item of its own. Deterministic: both
/// devices that see the same conflict make the identical copy.
fn conflict_copy(loser: &Item, loser_device: Uuid) -> Item {
    let body_json = serde_json::to_vec(&loser.body).unwrap_or_default();
    let mut h = blake3::Hasher::new();
    h.update(b"pim/v1/conflict-copy");
    h.update(loser.id.as_bytes());
    h.update(&body_json);
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&h.finalize().as_bytes()[..16]);
    let id = uuid::Builder::from_random_bytes(bytes).into_uuid();
    let title = if loser.title.trim().is_empty() { "Untitled".to_string() } else { loser.title.trim().to_string() };
    let short = loser_device.simple().to_string();
    Item {
        id,
        section: loser.section,
        title: format!("{title} (conflict copy from device {})", &short[short.len() - 6..]),
        body: loser.body.clone(),
        fields: loser.fields.clone(),
        tags: loser.tags.clone(),
        created: loser.updated,
        updated: loser.updated,
        deleted: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Block, Fields, RichDoc, Section, Span};
    use serde_json::json;

    fn dev(n: u8) -> Uuid {
        Uuid::from_bytes([n; 16])
    }

    fn text(s: &str) -> RichDoc {
        RichDoc { blocks: vec![Block::Paragraph { content: vec![Span::plain(s)] }] }
    }

    fn note(title: &str, body: &str, at: u64) -> Item {
        let mut i = Item::new(Section::Note, title);
        i.id = Uuid::from_bytes([7; 16]);
        i.body = text(body);
        i.created = Hlc { millis: 100, counter: 0 };
        i.updated = Hlc { millis: at, counter: 0 };
        i
    }

    /// Merging A into B and B into A must give the same thing.
    fn both_ways(base: Option<&Item>, a: &Item, b: &Item) -> Merged {
        let m1 = merge_items(base, a, dev(1), b, dev(2));
        let m2 = merge_items(base, b, dev(2), a, dev(1));
        assert_eq!(m1, m2, "merge must not depend on which side is local");
        m1
    }

    #[test]
    fn different_fields_both_kept() {
        let base = note("Trip", "pack", 200);
        let mut a = base.clone();
        a.title = "Trip to Denver".into();
        a.updated.millis = 300;
        let mut b = base.clone();
        b.fields = Fields::Note { folder: "Travel".into(), notebook: None, pinned: true, favorite: false };
        b.updated.millis = 250;
        let m = both_ways(Some(&base), &a, &b);
        assert_eq!(m.item.title, "Trip to Denver");
        assert!(matches!(&m.item.fields, Fields::Note { folder, pinned: true, .. } if folder == "Travel"));
        assert_eq!(m.item.body, base.body);
        assert_eq!(m.item.updated.millis, 300);
        assert!(m.conflict.is_none());
    }

    #[test]
    fn same_field_later_wins() {
        let base = note("Trip", "pack", 200);
        let mut a = base.clone();
        a.title = "A".into();
        a.updated.millis = 300;
        let mut b = base.clone();
        b.title = "B".into();
        b.updated.millis = 400;
        assert_eq!(both_ways(Some(&base), &a, &b).item.title, "B");
        // same time: device id breaks the tie, the same way on both sides
        b.updated.millis = 300;
        assert_eq!(both_ways(Some(&base), &a, &b).item.title, "B");
    }

    #[test]
    fn body_conflict_makes_one_copy() {
        let base = note("Trip", "pack", 200);
        let mut a = base.clone();
        a.body = text("pack the tent");
        a.updated.millis = 300;
        let mut b = base.clone();
        b.body = text("pack the stove");
        b.updated.millis = 400;
        let m = both_ways(Some(&base), &a, &b);
        assert_eq!(m.item.body, text("pack the stove"));
        let c = m.conflict.expect("a conflict copy");
        assert_eq!(c.body, text("pack the tent"));
        assert!(c.title.starts_with("Trip (conflict copy from device"), "{}", c.title);
        assert_ne!(c.id, base.id);
        // only one side changed the body: no copy
        let mut b2 = base.clone();
        b2.title = "x".into();
        b2.updated.millis = 400;
        let m = both_ways(Some(&base), &a, &b2);
        assert_eq!(m.item.body, text("pack the tent"));
        assert!(m.conflict.is_none());
    }

    #[test]
    fn tags_merge_as_a_set() {
        let mut base = note("T", "x", 200);
        base.tags = vec!["a".into(), "b".into()];
        let mut a = base.clone();
        a.tags = vec!["a".into(), "c".into()]; // removed b, added c
        a.updated.millis = 300;
        let mut b = base.clone();
        b.tags = vec!["a".into(), "b".into(), "d".into()]; // added d
        b.updated.millis = 250;
        let m = both_ways(Some(&base), &a, &b);
        let mut t = m.item.tags.clone();
        t.sort();
        assert_eq!(t, ["a", "c", "d"]);
    }

    #[test]
    fn habit_check_ins_merge_per_day() {
        use crate::habits::{Goal, HabitFields, Schedule};
        let day = |d: i8| jiff::civil::Date::new(2026, 12, d).unwrap();
        let mut base = Item::new(Section::Habit, "Stretch");
        base.fields = Fields::Habit(HabitFields::new(Goal::Check, Schedule::Daily, day(1)));
        base.updated = Hlc { millis: 200, counter: 0 };
        let mut a = base.clone();
        let mut b = base.clone();
        if let Fields::Habit(h) = &mut a.fields {
            h.toggle(day(20));
        }
        a.updated.millis = 300;
        if let Fields::Habit(h) = &mut b.fields {
            h.toggle(day(21));
            h.reminders = vec!["08:00".into()];
        }
        b.updated.millis = 250;
        let m = both_ways(Some(&base), &a, &b);
        let Fields::Habit(h) = &m.item.fields else { panic!() };
        assert!(h.done_on(day(20)) && h.done_on(day(21)), "both days kept");
        assert_eq!(h.reminders, ["08:00"]);
    }

    #[test]
    fn delete_vs_edit_and_no_base() {
        let base = note("T", "x", 200);
        let mut a = base.clone();
        a.deleted = true;
        a.updated.millis = 300;
        let mut b = base.clone();
        b.title = "edited".into();
        b.updated.millis = 250;
        let m = both_ways(Some(&base), &a, &b);
        assert!(m.item.deleted && m.item.title == "edited", "different fields: both apply");
        // No base (e.g. a device that never saw it): the later wins, other text kept as a copy.
        let x = note("T", "one", 300);
        let y = note("T", "two", 400);
        let m = both_ways(None, &x, &y);
        assert_eq!(m.item.body, text("two"));
        assert_eq!(m.conflict.unwrap().body, text("one"));
    }

    #[test]
    fn merge3_basics() {
        let b = json!({ "a": 1, "n": { "x": 1, "y": 1 } });
        let l = json!({ "a": 2, "n": { "x": 1, "y": 1 } });
        let r = json!({ "a": 1, "n": { "x": 1, "y": 5 }, "z": true });
        assert_eq!(merge3(Some(&b), &l, &r, true), json!({ "a": 2, "n": { "x": 1, "y": 5 }, "z": true }));
        // a key removed on one side, untouched on the other: removed
        let l2 = json!({ "n": { "x": 1, "y": 1 } });
        assert_eq!(merge3(Some(&b), &l2, &b, false), l2);
    }
}
