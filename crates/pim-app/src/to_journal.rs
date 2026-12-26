//! Moves notes to the journal: same item, so pictures, links and history
//! stay. The day comes from the title, else from the first line, else it is
//! the day the note was made.

use jiff::civil::Date;
use pim_core::journal::{find_day, Found, JournalFields};
use pim_core::model::Fields;
use pim_core::{Item, Section};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{err, local_date, parse_id, preview_lines, today, App, Res};

/// What a moved note was, to put it back.
pub(crate) struct Moved {
    id: Uuid,
    fields: Fields,
    title: String,
    /// The title it got.
    new_title: String,
}

pub(crate) struct Plan {
    pub fields: JournalFields,
    pub title: String,
    /// "title", "text" or "made"
    pub from: &'static str,
}

pub(crate) fn plan(item: &Item, today: Date) -> Plan {
    let made = local_date(item.created.millis);
    let in_title = find_day(&item.title, made, today);
    let first = preview_lines(item, 5).into_iter().find(|l| !l.trim().is_empty()).unwrap_or_default();
    // In running text a day is often about something else: only a line that is
    // just a date, or a short one that starts an entry with a full date.
    let in_text = || find_day(&first, made, today).filter(|f| f.alone || (f.year && first.chars().count() <= 40));
    let (found, from): (Option<Found>, _) = match in_title {
        Some(f) => (Some(f), "title"),
        None => match in_text() {
            Some(f) => (Some(f), "text"),
            None => (None, "made"),
        },
    };
    let date = found.map_or(made, |f| f.date);
    let mut fields = JournalFields::on(date);
    let at = found.and_then(|f| f.time).or_else(|| {
        // made on the day it's about: then the clock was right too
        let z = jiff::Timestamp::from_millisecond(item.created.millis as i64).ok()?.to_zoned_datetime(jiff::tz::TimeZone::system());
        (date == made).then(|| z.time())
    });
    fields.time = at.map(|t| t.strftime("%H:%M").to_string());
    fields.starred = matches!(item.fields, Fields::Note { favorite: true, .. });
    // An entry shows its day already
    let title = if from == "title" && found.is_some_and(|f| f.alone) { String::new() } else { item.title.clone() };
    Plan { fields, title, from }
}

impl App {
    pub fn section_of(&self, id: &str) -> String {
        let (Some(v), Some(id)) = (&self.vault, parse_id(id)) else { return String::new() };
        v.get(id).map(|i| i.section.as_str().to_string()).unwrap_or_default()
    }

    pub fn journal_candidates(&self, folder: &str, subfolders: bool, query: &str) -> String {
        let Some(v) = &self.vault else { return "[]".into() };
        let today = today();
        let mut rows: Vec<(String, Value)> = v
            .search(query, Some(Section::Note))
            .unwrap_or_default()
            .iter()
            .filter_map(|i| {
                let Fields::Note { folder: f, .. } = &i.fields else { return None };
                let inside = folder == "*" || f == folder || (subfolders && !folder.is_empty() && pim_core::folders::is_within(f, folder));
                if !inside {
                    return None;
                }
                let p = plan(i, today);
                let day = p.fields.day(today);
                let row = json!({
                    "id": i.id.to_string(), "title": i.title, "preview": preview_lines(i, 3).join(" "), "folder": f,
                    "date": day.to_string(), "dateText": day.strftime("%a, %b %-d, %Y").to_string(), "from": p.from,
                });
                Some((day.to_string(), row))
            })
            .collect();
        rows.sort_by(|a, b| b.0.cmp(&a.0));
        Value::Array(rows.into_iter().map(|r| r.1).collect()).to_string()
    }

    /// ids: JSON array of note ids. Anything that isn't a note is skipped.
    pub fn move_to_journal(&mut self, ids: &str) -> Res<usize> {
        let ids: Vec<String> = serde_json::from_str(ids).map_err(err)?;
        let today = today();
        let mut moved = Vec::new();
        let done = self.change(|v| {
            for id in ids.iter().filter_map(|i| parse_id(i)) {
                let Ok(mut item) = v.get(id) else { continue };
                if item.deleted || !matches!(item.fields, Fields::Note { .. }) {
                    continue;
                }
                let p = plan(&item, today);
                let was = Moved { id, fields: item.fields.clone(), title: item.title.clone(), new_title: p.title.clone() };
                item.section = Section::Journal;
                item.title = p.title;
                item.fields = Fields::Journal(p.fields);
                v.put(&mut item)?;
                moved.push(was);
            }
            Ok(())
        });
        let n = moved.len();
        // also after an error halfway: what did move can go back
        if n > 0 {
            self.moved = moved;
        }
        done.map(|_| n)
    }

    pub fn can_undo_move(&self) -> bool {
        !self.moved.is_empty()
    }

    pub fn undo_move_to_journal(&mut self) -> Res<usize> {
        let moved = std::mem::take(&mut self.moved);
        self.change(|v| {
            let mut n = 0;
            for m in moved {
                let Ok(mut item) = v.get(m.id) else { continue };
                if item.section != Section::Journal {
                    continue;
                }
                item.section = Section::Note;
                item.fields = m.fields;
                if item.title == m.new_title {
                    item.title = m.title; // unless renamed since
                }
                v.put(&mut item)?;
                n += 1;
            }
            Ok(n)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pim_core::crypto::KdfParams;
    use pim_core::model::{Block, Span};

    fn app() -> App {
        let dir = std::env::temp_dir().join(format!("pim-move-{}", Uuid::now_v7()));
        let mut a = App::new(dir.join("vault"), dir.join("cache"));
        a.vault = Some(pim_core::Vault::create_with_kdf(dir.join("vault"), "test-password", KdfParams::insecure_for_tests()).unwrap());
        a
    }
    fn note(a: &mut App, title: &str, text: &str, folder: &str) -> String {
        let id = a.create_item("note", title).unwrap();
        a.set_folder(&id, folder).unwrap();
        let v = a.vault.as_mut().unwrap();
        let mut i = v.get(parse_id(&id).unwrap()).unwrap();
        i.body.blocks = vec![Block::Paragraph { content: vec![Span::plain(text)] }];
        v.put(&mut i).unwrap();
        id
    }
    fn j(s: String) -> Value {
        serde_json::from_str(&s).unwrap()
    }

    #[test]
    fn moves_and_undoes() {
        let mut a = app();
        let day = note(&mut a, "Dec 20, 2024 9:15 pm", "Long drive.", "Diary/2024");
        let named = note(&mut a, "Rough day 12/21/2024", "Snow.", "Diary");
        let text = note(&mut a, "", "January 2, 2025", "Diary");
        let plain = note(&mut a, "Tire sizes", "On December 5, 2020 we bought the good ones from the shop", "Truck");
        let memo = a.create_item("memo", "x").unwrap();
        a.set_flag(&day, "favorite", "true").unwrap();

        let c = j(a.journal_candidates("Diary", true, ""));
        assert_eq!(c.as_array().unwrap().iter().map(|r| r["date"].as_str().unwrap()).collect::<Vec<_>>(), ["2025-01-02", "2024-12-21", "2024-12-20"]);
        assert_eq!(c[0]["from"], "text");
        assert_eq!(j(a.journal_candidates("Diary", false, "")).as_array().unwrap().len(), 2);
        assert_eq!(j(a.journal_candidates("*", false, "")).as_array().unwrap().len(), 4);
        assert_eq!(j(a.journal_candidates("Truck", true, ""))[0]["from"], "made", "a day inside the text isn't the note's");

        let ids = json!([day, named, text, memo, "nonsense"]).to_string();
        assert_eq!(a.move_to_journal(&ids).unwrap(), 3, "only notes");
        let e = j(a.journal_entry(&day));
        assert_eq!((e["date"].as_str(), e["time"].as_str(), e["title"].as_str(), e["starred"].as_bool()), (Some("2024-12-20"), Some("21:15"), Some(""), Some(true)));
        assert_eq!(e["preview"][0], "Long drive.");
        assert_eq!(j(a.journal_entry(&named))["title"], "Rough day 12/21/2024");
        assert_eq!((a.section_of(&day), a.section_of(&memo), a.section_of(&plain)), ("journal".into(), "memo".into(), "note".into()));
        assert_eq!(a.notes_total(), 1);

        assert!(a.can_undo_move());
        assert_eq!(a.undo_move_to_journal().unwrap(), 3);
        assert!(!a.can_undo_move());
        let back = j(a.list_notes("Diary/2024", ""));
        assert_eq!((back[0]["title"].as_str(), back[0]["favorite"].as_bool()), (Some("Dec 20, 2024 9:15 pm"), Some(true)));
        assert_eq!(a.move_to_journal("[]").unwrap(), 0);
        a.move_to_journal(&json!([day]).to_string()).unwrap();
        a.lock();
        assert!(!a.can_undo_move(), "nothing kept once locked");
    }

    #[test]
    fn the_phone_edits_it_meanwhile() {
        let mut a = app();
        let id = note(&mut a, "Dec 20, 2024", "Long drive.", "Diary");
        let uid = parse_id(&id).unwrap();
        let base = a.vault.as_ref().unwrap().get(uid).unwrap();
        a.move_to_journal(&json!([id]).to_string()).unwrap();
        let moved = a.vault.as_ref().unwrap().get(uid).unwrap();
        let mut phone = base.clone();
        phone.updated.millis += 60_000; // the later one
        phone.body.blocks.push(Block::Paragraph { content: vec![Span::plain("And rain.")] });
        if let Fields::Note { pinned, .. } = &mut phone.fields {
            *pinned = true;
        }
        let (d1, d2) = (Uuid::from_bytes([1; 16]), Uuid::from_bytes([2; 16]));
        for m in [pim_core::sync::merge_items(Some(&base), &moved, d1, &phone, d2), pim_core::sync::merge_items(Some(&base), &phone, d2, &moved, d1)] {
            assert_eq!(m.item.section, Section::Journal);
            assert!(matches!(&m.item.fields, Fields::Journal(j) if j.date == "2024-12-20"), "{:?}", m.item.fields);
            assert_eq!(m.item.body, phone.body, "and keeps what the phone wrote");
            assert!(m.conflict.is_none());
        }
        // with nothing to compare against, one side wins whole
        let m = pim_core::sync::merge_items(None, &moved, d1, &phone, d2).item;
        assert_eq!(m.section, m.fields.section());
    }

    #[test]
    fn hundreds_at_once() {
        let mut a = app();
        let ids: Vec<String> = (0..400).map(|i| note(&mut a, &format!("{}/{}/2023", i % 12 + 1, i % 28 + 1), "Text.", "Diary")).collect();
        let t = std::time::Instant::now();
        assert_eq!(a.move_to_journal(&json!(ids).to_string()).unwrap(), 400);
        eprintln!("400 moved in {:?}", t.elapsed());
        assert_eq!(a.undo_move_to_journal().unwrap(), 400);
    }
}
