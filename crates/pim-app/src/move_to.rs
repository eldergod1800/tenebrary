//! Moves an item to a folder, a list or another section. It stays the same
//! item, so pictures, links and tags are kept. What the other section has a
//! place for is carried over (a due date, a pin, subtasks as a checklist);
//! the rest is written as a line under the text, so nothing vanishes quietly.

use jiff::civil::Date;
use pim_core::dates::{parse_line, DateFields, Kind};
use pim_core::habits::{Goal, HabitFields, Schedule};
use pim_core::journal::{mood_label, JournalFields};
use pim_core::model::{Block, Fields, Hlc, Span};
use pim_core::tasks::{parse_rule, Due, Status, TaskFields};
use pim_core::{Item, Section};
use uuid::Uuid;

use crate::to_journal::plan;
use crate::{journal_day, local_date, parse_id, today, App, Res};

/// An item before it moved, to put it back.
pub(crate) struct Before {
    item: Item,
    /// Subtasks that became a checklist.
    subtasks: Vec<Item>,
    /// What moving made of it: only undone where it's still so.
    after: Item,
}

fn long(d: Date) -> String {
    d.strftime("%B %-d, %Y").to_string()
}

fn clock(hhmm: &str) -> String {
    pim_core::dates::parse_time(hhmm).map(|t| Date::constant(2000, 1, 1).to_datetime(t).strftime("%-I:%M %p").to_string()).unwrap_or_default()
}

fn date_text(d: &DateFields) -> String {
    let Some(day) = d.day() else { return String::new() };
    let text = if d.no_year { day.strftime("%B %-d").to_string() } else { long(day) };
    if d.yearly { format!("{text}, every year") } else { text }
}

fn due_words(due: &Due) -> String {
    let day = due.date().map(long).unwrap_or_else(|| due.date.clone());
    match due.time.as_deref().map(clock).filter(|t| !t.is_empty()) {
        Some(t) => format!("{day} {t}"),
        None => day,
    }
}

/// The first line becomes the title of an item that needs one.
fn need_title(item: &mut Item) {
    if !item.title.trim().is_empty() {
        return;
    }
    let first = item.body.blocks.iter().position(|b| {
        let one = pim_core::RichDoc { blocks: vec![b.clone()] };
        !matches!(b, Block::Image { .. } | Block::File { .. } | Block::Table { .. }) && !one.plain_text().trim().is_empty()
    });
    let Some(i) = first else {
        item.title = "Untitled".into();
        return;
    };
    let text = pim_core::RichDoc { blocks: vec![item.body.blocks[i].clone()] }.plain_text();
    let text = text.trim();
    let line = text.lines().next().unwrap_or_default().trim();
    item.title = if line.chars().count() > 100 { line.chars().take(99).chain(['…']).collect() } else { line.to_string() };
    // Said in full by the title, unless there was more to it.
    let plain = match &item.body.blocks[i] {
        Block::Paragraph { content } | Block::Heading { content, .. } => content.iter().all(|s| s.marks.link.is_none()),
        _ => false,
    };
    if plain && item.title == text {
        item.body.blocks.remove(i);
    }
}

/// Subtasks, all the way down, as checklist lines.
fn checklist(parent: Uuid, subs: &[Item], indent: u8, out: &mut Vec<Block>) {
    let mut own: Vec<&Item> = subs.iter().filter(|s| matches!(&s.fields, Fields::Task(t) if t.parent == Some(parent))).collect();
    own.sort_by_key(|s| s.created);
    for s in own {
        let checked = matches!(&s.fields, Fields::Task(t) if !t.is_open());
        out.push(Block::Check { indent, checked, content: vec![Span::plain(s.title.clone())] });
        for l in s.body.plain_text().lines().filter(|l| !l.trim().is_empty()) {
            out.push(Block::Bullet { indent: indent.saturating_add(1), content: vec![Span::plain(l)] });
        }
        checklist(s.id, subs, indent.saturating_add(1), out);
    }
}

/// `item` as something of section `to`, in `place` (a folder or a list).
fn converted(item: &Item, to: Section, place: &str, last_habit: f64, today: Date) -> Item {
    let mut out = item.clone();
    let mut facts: Vec<String> = Vec::new();
    let (mut pinned, mut starred) = (false, false);
    // days, as far as the old section knew one
    let mut due: Option<Due> = None;
    let mut repeat = None;
    let mut day: Option<Date> = None;
    let mut date: Option<DateFields> = None;
    let mut done_on: Option<Date> = None;

    match &item.fields {
        Fields::Note { pinned: p, favorite, .. } => (pinned, starred) = (*p, *favorite),
        Fields::Memo { pinned: p, .. } => pinned = *p,
        Fields::Task(t) => {
            due = t.due.clone();
            repeat = t.repeat.clone();
            if t.status == Status::Done {
                done_on = t.done_ms.map(local_date);
                facts.push(done_on.map_or("Completed".into(), |d| format!("Completed {}", long(d))));
            } else if t.status == Status::WontDo {
                facts.push("Won't do".into());
            }
            if let Some(d) = due.as_ref().filter(|_| to != Section::Date) {
                facts.push(format!("Due {}", due_words(d)));
            }
            let kept = to == Section::Habit && repeat.as_ref().is_some_and(|r| Schedule::from_rule(&r.describe()).is_some());
            if let Some(r) = repeat.as_ref().filter(|_| !kept) {
                facts.push(r.describe());
            }
            if t.priority > 0 {
                facts.push(["", "Low priority", "Medium priority", "High priority"][t.priority.min(3) as usize].into());
            }
        }
        Fields::Habit(h) => {
            let days = h.log.values().filter(|e| e.value >= h.day_target() && e.value > 0.0).count() as i64;
            repeat = parse_rule(&h.schedule.describe());
            if to != Section::Task || repeat.is_none() {
                facts.push(format!("Habit: {}", h.schedule.describe()));
            }
            if days > 0 {
                facts.push(format!("done on {}", pim_core::dates::count(days, "day")));
            }
        }
        Fields::Journal(j) => {
            let d = journal_day(item);
            day = Some(d);
            starred = j.starred;
            let time = j.time.as_deref().map(clock).filter(|t| !t.is_empty());
            if to == Section::Note && item.title.trim().is_empty() {
                // found again by a move back to the journal
                out.title = long(d);
                facts.extend(time);
            } else if to != Section::Date {
                facts.push(time.map_or(long(d), |t| format!("{} {t}", long(d))));
            }
            facts.extend(j.mood.map(|m| mood_label(m).to_string()).filter(|m| !m.is_empty()));
            facts.extend(j.location.clone());
            facts.extend(j.weather.clone());
        }
        Fields::Date(d) => {
            date = Some(d.clone());
            day = d.day().filter(|x| !d.no_year && *x <= today);
            // a to-do only knows the next one
            if to != Section::Journal || day.is_none() || d.yearly {
                facts.push(date_text(d));
            }
        }
    }

    out.fields = match to {
        Section::Note => Fields::Note { folder: pim_core::folders::clean(place), notebook: None, pinned, favorite: starred },
        Section::Memo => Fields::Memo { color: None, pinned, archived: false },
        Section::Task => {
            need_title(&mut out);
            let mut t = TaskFields { list: place.trim().to_string(), ..Default::default() };
            if let Some(d) = &date {
                t.due = d.next(today).map(Due::on);
                t.repeat = parse_rule("every year").filter(|_| d.yearly && t.due.is_some());
            } else if repeat.is_some() {
                t.due = Some(Due::on(today));
                t.repeat = repeat;
            }
            Fields::Task(t)
        }
        Section::Habit => {
            need_title(&mut out);
            let schedule = repeat.and_then(|r| Schedule::from_rule(&r.describe())).unwrap_or(Schedule::Daily);
            let mut h = HabitFields::new(Goal::Check, schedule, today);
            h.order = last_habit + 1.0;
            Fields::Habit(h)
        }
        Section::Journal => {
            if let Some(d) = done_on.or(day) {
                Fields::Journal(JournalFields::on(d))
            } else {
                let p = plan(item, today);
                out.title = p.title;
                Fields::Journal(p.fields)
            }
        }
        Section::Date => {
            need_title(&mut out);
            let (title, typed) = parse_line(&out.title, today);
            let kind = Kind::guess(&out.title);
            let mut d = DateFields { kind, yearly: kind.yearly(), date: today.to_string(), ..Default::default() };
            if let Some(x) = due.as_ref().and_then(|d| d.date()).or(day) {
                d.date = x.to_string();
            } else if let Some(t) = typed {
                d.set_day(t, today);
                if !title.is_empty() {
                    out.title = title;
                }
            } else {
                let p = plan(item, today);
                if p.from != "made" {
                    d.date = p.fields.day(today).to_string();
                }
            }
            if let Some(time) = due.and_then(|d| d.time) {
                d.time = time;
            }
            Fields::Date(d)
        }
    };
    out.section = to;
    facts.retain(|f| !f.trim().is_empty());
    if !facts.is_empty() {
        let mut line = facts.join(" · ");
        if let Some(c) = line.get(..1) {
            line = c.to_uppercase() + &line[1..];
        }
        out.body.blocks.push(Block::Paragraph { content: vec![Span::plain(line)] });
    }
    out
}

impl App {
    /// What to ask before moving, or "": only where something can't come along.
    pub fn move_warning(&self, id: &str, section: &str) -> String {
        let (Some(v), Some(id), Some(to)) = (&self.vault, parse_id(id), Section::parse(section)) else { return String::new() };
        let Ok(item) = v.get(id) else { return String::new() };
        if item.section == to {
            return String::new();
        }
        if let Fields::Habit(h) = &item.fields {
            if !h.log.is_empty() {
                let n = pim_core::dates::count(h.log.len() as i64, "day");
                return format!("This habit has {n} of history. Only a habit can keep that: after the move there's just a line saying how many days were done.");
            }
        }
        if matches!(to, Section::Habit | Section::Date) {
            let rich = item.body.blocks.iter().any(|b| match b {
                Block::Paragraph { content } => content.iter().any(|s| s.marks != Default::default()),
                _ => true,
            });
            if rich {
                return "Habits and dates only show plain text. Pictures, checkboxes and formatting won't show there, and are lost if you edit the text.".into();
            }
        }
        String::new()
    }

    /// Moves an item to a section; `place` is a note folder or a task list
    /// ("" = none / the Inbox), and ignored elsewhere.
    pub fn move_item(&mut self, id: &str, section: &str, place: &str) -> Res<()> {
        let id = parse_id(id).ok_or("Bad id.")?;
        let to = Section::parse(section).ok_or("Unknown section.")?;
        let today = today();
        let before = self.change(|v| {
            let item = v.get(id)?;
            let mut subtasks = Vec::new();
            let mut now;
            if item.section == to {
                now = item.clone();
                match &mut now.fields {
                    Fields::Note { folder, .. } => *folder = pim_core::folders::clean(place),
                    // a subtask that gets a list of its own is a task of its own
                    Fields::Task(t) => {
                        t.list = place.trim().to_string();
                        t.parent = None;
                    }
                    _ => {}
                }
            } else {
                let last = v.list(Section::Habit, false)?.iter().filter_map(|i| if let Fields::Habit(h) = &i.fields { Some(h.order) } else { None }).fold(0.0, f64::max);
                let mut from = item.clone();
                if item.section == Section::Task {
                    subtasks = v.task_descendants(id)?.into_iter().filter(|s| !s.deleted).collect();
                    checklist(id, &subtasks, 0, &mut from.body.blocks);
                }
                now = converted(&from, to, place, last, today);
            }
            v.put(&mut now)?;
            for s in &subtasks {
                let mut s = s.clone();
                if let Fields::Task(t) = &mut s.fields {
                    if t.parent == Some(id) {
                        t.parent = None; // it has no parent task any more
                    }
                }
                s.deleted = true;
                v.put(&mut s)?;
            }
            Ok(Before { item, subtasks, after: now })
        })?;
        self.moved_items.insert(id, before);
        Ok(())
    }

    /// Puts an item back where it was before its last move.
    pub fn undo_move_item(&mut self, id: &str) -> Res<()> {
        let id = parse_id(id).ok_or("Bad id.")?;
        let b = self.moved_items.remove(&id).ok_or("There's nothing to undo any more.")?;
        self.change(|v| {
            let mut now = v.get(id)?;
            now.section = b.item.section;
            now.fields = b.item.fields;
            // text changed since then stays
            if now.title == b.after.title {
                now.title = b.item.title;
            }
            if now.body == b.after.body {
                now.body = b.item.body;
            }
            v.put(&mut now)?;
            for mut s in b.subtasks {
                s.updated = Hlc::default().max(v.get(s.id).map(|x| x.updated).unwrap_or(s.updated));
                v.put(&mut s)?;
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pim_core::crypto::KdfParams;
    use serde_json::{json, Value};

    fn app() -> App {
        let dir = std::env::temp_dir().join(format!("pim-moveto-{}", Uuid::now_v7()));
        let mut a = App::new(dir.join("vault"), dir.join("cache"));
        a.vault = Some(pim_core::Vault::create_with_kdf(dir.join("vault"), "test-password", KdfParams::insecure_for_tests()).unwrap());
        a
    }
    fn j(s: String) -> Value {
        serde_json::from_str(&s).unwrap()
    }
    fn get(a: &App, id: &str) -> Item {
        a.vault.as_ref().unwrap().get(parse_id(id).unwrap()).unwrap()
    }
    fn text(a: &App, id: &str) -> String {
        get(a, id).body.plain_text().trim().to_string()
    }
    fn write(a: &mut App, id: &str, lines: &[&str]) {
        let mut i = get(a, id);
        i.body.blocks = lines.iter().map(|l| Block::Paragraph { content: vec![Span::plain(*l)] }).collect();
        a.vault.as_mut().unwrap().put(&mut i).unwrap();
    }
    /// Everything but the clocks.
    fn same(a: &Item, b: &Item) {
        let strip = |i: &Item| Item { updated: Hlc::default(), ..i.clone() };
        assert_eq!(strip(a), strip(b));
    }

    #[test]
    fn every_section_to_every_other_and_back() {
        let mut a = app();
        let ids = [
            a.create_item("note", "Tire sizes").unwrap(),
            a.create_item("memo", "").unwrap(),
            a.quick_add_task("Pay rent tomorrow 5pm !high #home ~Bills every month", "view:inbox").unwrap(),
            a.create_habit("Stretch").unwrap(),
            a.create_journal_entry("2024-12-20").unwrap(),
            a.create_date("Mom's birthday 3/14/1958").unwrap(),
        ];
        for id in &ids {
            write(&mut a, id, &["First line", "Second line"]);
            let was = get(&a, id);
            for to in Section::ALL {
                a.move_item(id, to.as_str(), "Some/Place").unwrap();
                let now = get(&a, id);
                assert_eq!((now.section, now.fields.section()), (to, to));
                assert!(now.body.plain_text().contains("Second line"), "{to:?}: {:?}", now.body);
                assert!(now.title == was.title || !now.title.is_empty() || to == Section::Journal);
                assert_eq!(now.tags, was.tags);
                a.undo_move_item(id).unwrap();
                same(&get(&a, id), &was);
            }
            assert!(a.undo_move_item(id).is_err(), "once");
        }
    }

    #[test]
    fn notes_and_memos() {
        let mut a = app();
        let id = a.create_item("memo", "").unwrap();
        write(&mut a, &id, &["buy milk"]);
        a.set_flag(&id, "pinned", "true").unwrap();
        a.move_item(&id, "note", "House/Kitchen").unwrap();
        assert!(matches!(get(&a, &id).fields, Fields::Note { ref folder, pinned: true, .. } if folder == "House/Kitchen"));
        a.move_item(&id, "note", "").unwrap();
        assert!(matches!(get(&a, &id).fields, Fields::Note { ref folder, pinned: true, .. } if folder.is_empty()));
        a.move_item(&id, "memo", "").unwrap();
        assert_eq!((get(&a, &id).title.as_str(), text(&a, &id).as_str()), ("", "buy milk"), "nothing added on the way");
        // a to-do needs a title: the only line becomes it
        a.move_item(&id, "task", "Groceries").unwrap();
        assert_eq!((get(&a, &id).title.as_str(), text(&a, &id).as_str()), ("buy milk", ""));
        assert_eq!(j(a.list_tasks("list:Groceries", ""))[0]["title"], "buy milk");
    }

    #[test]
    fn what_does_not_fit_is_written_down() {
        let mut a = app();
        let t = a.quick_add_task("Pay rent 1/5/2031 5pm !high every month", "view:inbox").unwrap();
        a.move_item(&t, "note", "").unwrap();
        assert_eq!(text(&a, &t), "Due January 5, 2031 5:00 PM · every month · High priority");
        a.undo_move_item(&t).unwrap();
        a.move_item(&t, "date", "").unwrap();
        assert!(matches!(&get(&a, &t).fields, Fields::Date(d) if d.date == "2031-01-05" && d.time == "17:00"));

        let e = a.create_journal_entry("2024-12-20").unwrap();
        a.update_journal(&e, &json!({ "mood": 4, "location": "Denver" }).to_string()).unwrap();
        a.move_item(&e, "note", "Diary").unwrap();
        assert_eq!((get(&a, &e).title.as_str(), text(&a, &e).as_str()), ("December 20, 2024", "Good · Denver"));
        a.move_item(&e, "journal", "").unwrap();
        assert!(matches!(&get(&a, &e).fields, Fields::Journal(j) if j.date == "2024-12-20"), "its day is found again");

        let d = a.create_date("Mom's birthday 3/14/1958").unwrap();
        a.move_item(&d, "task", "").unwrap();
        let Fields::Task(f) = get(&a, &d).fields else { panic!() };
        assert!(f.due.unwrap().date.ends_with("-03-14") && f.repeat.is_some());
        assert_eq!(text(&a, &d), "March 14, 1958, every year");
        let n = a.create_item("note", "Dad died 6/2/2001").unwrap();
        a.move_item(&n, "date", "").unwrap();
        assert!(matches!(&get(&a, &n).fields, Fields::Date(d) if d.date == "2001-06-02" && d.kind == Kind::Death));
    }

    #[test]
    fn subtasks_become_a_checklist() {
        let mut a = app();
        let top = a.quick_add_task("Camping", "view:inbox").unwrap();
        let tent = a.add_subtask(&top, "Tent").unwrap();
        let pegs = a.add_subtask(&tent, "Pegs").unwrap();
        a.set_task_done(&pegs, true).unwrap();
        a.move_item(&top, "note", "Trips").unwrap();
        assert_eq!(get(&a, &top).body.blocks[..2], [
            Block::Check { indent: 0, checked: false, content: vec![Span::plain("Tent")] },
            Block::Check { indent: 1, checked: true, content: vec![Span::plain("Pegs")] },
        ]);
        assert!(get(&a, &tent).deleted && get(&a, &pegs).deleted);
        a.undo_move_item(&top).unwrap();
        assert!(!get(&a, &tent).deleted && !get(&a, &pegs).deleted && get(&a, &top).body.blocks.is_empty());
        let l = j(a.list_tasks("view:inbox", ""));
        assert_eq!(l[0]["subtaskItems"][0]["subtaskItems"][0]["title"], "Pegs");
        // restored from the trash instead: a task that can be seen
        a.move_item(&top, "note", "").unwrap();
        a.restore_item(&tent).unwrap();
        assert!(j(a.list_tasks("view:inbox", "")).as_array().unwrap().iter().any(|t| t["title"] == "Tent"));
        // a subtask moved to a list stands on its own
        a.set_task_done(&pegs, false).unwrap();
        a.move_item(&pegs, "task", "Gear").unwrap();
        assert_eq!(j(a.list_tasks("list:Gear", ""))[0]["title"], "Pegs");
    }

    #[test]
    fn warns_before_losing_a_history() {
        let mut a = app();
        let h = a.create_habit("Stretch").unwrap();
        assert_eq!(a.move_warning(&h, "note"), "");
        a.habit_check(&h, "", "toggle", "").unwrap();
        assert!(a.move_warning(&h, "note").contains("1 day of history") && a.move_warning(&h, "habit").is_empty());
        let was = get(&a, &h);
        a.move_item(&h, "note", "").unwrap();
        assert!(text(&a, &h).ends_with("done on 1 day"), "{}", text(&a, &h));
        // text written since then survives the undo
        write(&mut a, &h, &["New words"]);
        a.undo_move_item(&h).unwrap();
        assert_eq!((get(&a, &h).fields, text(&a, &h).as_str()), (was.fields, "New words"));
        a.move_item(&h, "memo", "").unwrap();
        a.lock();
        assert!(a.moved_items.is_empty(), "nothing kept once locked");
    }
}
