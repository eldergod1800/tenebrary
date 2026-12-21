//! The QObject that QML talks to. Everything crosses the bridge as QString
//! (JSON for structured data) to keep the C++ surface small.

use std::path::PathBuf;
use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use pim_core::export::{self, Format};
use pim_core::import;
use pim_core::html::{self, HtmlOptions};
use pim_core::model::{Block, Fields};
use pim_core::{Hlc, Item, Section, Vault};
use serde_json::{json, Value};
use uuid::Uuid;
use zeroize::Zeroizing;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cpp/theme.h");
        /// Applies the Ink colors and font to the whole app (see theme.h).
        fn pim_apply_ink(scheme_path: &QString);
    }

    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(bool, unlocked)]
        #[qproperty(bool, vault_exists)]
        #[qproperty(QString, last_error)]
        #[qproperty(i32, revision)]
        #[qproperty(QString, vault_path)]
        /// A security-key operation (enrol/unlock) is waiting for a touch.
        #[qproperty(bool, key_busy)]
        /// A sync round (or sync setup / sign-in) is running.
        #[qproperty(bool, sync_busy)]
        type Backend = super::BackendRust;

        /// A sync round, setup or sign-in ended. message: what happened.
        /// conflicts: conflict copies made this round.
        #[qsignal]
        fn sync_finished(self: Pin<&mut Backend>, ok: bool, message: QString, conflicts: i32);

        /// JSON {configured, kind ("server"|"folder"), url, account, lastOk
        /// (ms), lastMessage, lastError, needsSignIn, pending}.
        #[qinvokable]
        fn sync_info(self: &Backend) -> QString;
        /// Starts syncing this vault. url: https://… (then account +
        /// password; invite non-empty = create the account) or a folder path.
        /// Result arrives as syncFinished.
        #[qinvokable]
        fn sync_setup(self: Pin<&mut Backend>, url: &QString, account: &QString, password: &QString, invite: &QString);
        /// One sync round in the background (no-op if busy or not set up).
        #[qinvokable]
        fn sync_now(self: Pin<&mut Backend>);
        /// The server signed this device out: sign in again.
        #[qinvokable]
        fn sync_sign_in(self: Pin<&mut Backend>, password: &QString);
        /// Stops syncing on this device (data stays).
        #[qinvokable]
        fn sync_disable(self: Pin<&mut Backend>);
        /// Local changes waiting to upload.
        #[qinvokable]
        fn sync_has_pending(self: &Backend) -> bool;
        /// No vault yet: fetch it from a sync server (or folder) and open it
        /// with the vault password. Result as syncFinished; unlocked on success.
        #[qinvokable]
        fn join_from_server(self: Pin<&mut Backend>, url: &QString, account: &QString, password: &QString);

        /// A security-key operation ended. ok=false: message says why.
        #[qsignal]
        fn key_finished(self: Pin<&mut Backend>, ok: bool, message: QString);

        /// JSON [{id,label,created}] of enrolled security keys (works locked).
        #[qinvokable]
        fn key_slots(self: &Backend) -> QString;
        /// Self-test only: whether the simulated key is on (never touches hardware).
        #[qinvokable]
        fn simulated_key(self: &Backend) -> bool;
        /// Number of FIDO2 keys plugged in right now.
        #[qinvokable]
        fn keys_connected(self: &Backend) -> i32;
        /// PIN + touch; opens the vault. Result arrives as keyFinished.
        #[qinvokable]
        fn unlock_with_key(self: Pin<&mut Backend>, pin: &QString);
        /// Enrols the plugged-in key (two touches). Result as keyFinished.
        #[qinvokable]
        fn add_key(self: Pin<&mut Backend>, label: &QString, pin: &QString);
        #[qinvokable]
        fn remove_key(self: Pin<&mut Backend>, id: &QString) -> bool;

        #[qinvokable]
        fn create_vault(self: Pin<&mut Backend>, password: &QString) -> bool;
        #[qinvokable]
        fn unlock(self: Pin<&mut Backend>, password: &QString) -> bool;
        #[qinvokable]
        fn lock(self: Pin<&mut Backend>);
        #[qinvokable]
        fn change_password(self: Pin<&mut Backend>, current: &QString, new_password: &QString) -> bool;

        /// JSON array of item summaries for a section.
        #[qinvokable]
        fn list_items(self: &Backend, section: &QString, query: &QString, archived: bool) -> QString;
        /// Notes in a folder. folder: "*" = all notes, "" = not in a folder,
        /// else that folder (and, while searching, its subfolders).
        #[qinvokable]
        fn list_notes(self: &Backend, folder: &QString, query: &QString) -> QString;
        /// JSON [{path,name,depth,count,hasChildren}] in tree order.
        #[qinvokable]
        fn note_folders(self: &Backend) -> QString;
        /// Returns the new folder's path, or "" on failure (see lastError).
        #[qinvokable]
        fn add_folder(self: Pin<&mut Backend>, path: &QString) -> QString;
        #[qinvokable]
        fn rename_folder(self: Pin<&mut Backend>, from: &QString, to: &QString) -> QString;
        /// Notes in it (and subfolders) move to its parent.
        #[qinvokable]
        fn delete_folder(self: Pin<&mut Backend>, path: &QString) -> bool;
        #[qinvokable]
        fn set_folder(self: Pin<&mut Backend>, id: &QString, path: &QString) -> bool;
        // ── to-dos ──
        /// JSON {views:{inbox,today,next7,all,completed}, lists:[{name,count}]}
        #[qinvokable]
        fn task_overview(self: &Backend) -> QString;
        /// scope: "view:today|inbox|next7|all|completed" or "list:<name>".
        /// JSON array of top-level tasks (subtasks are in task_detail).
        #[qinvokable]
        fn list_tasks(self: &Backend, scope: &QString, query: &QString) -> QString;
        /// Parses a quick-add line; the scope fills in a list (or today's
        /// date in Today). Returns the new task's id.
        #[qinvokable]
        fn quick_add_task(self: Pin<&mut Backend>, line: &QString, scope: &QString) -> QString;
        /// Ticks a task (repeating ones move to their next date) or reopens
        /// it. Returns a message to show, e.g. "Next: Sun, Dec 27".
        #[qinvokable]
        fn set_task_done(self: Pin<&mut Backend>, id: &QString, done: bool) -> QString;
        /// JSON: the task's fields + subtasks + repeat/reminder text.
        #[qinvokable]
        fn task_detail(self: &Backend, id: &QString) -> QString;
        /// patch: JSON with any of title, list, priority, due (null or
        /// {date,time}), repeat (null or rule), reminders, status, tags.
        #[qinvokable]
        fn update_task(self: Pin<&mut Backend>, id: &QString, patch: &QString) -> bool;
        /// How many notes there are (not trashed).
        #[qinvokable]
        fn notes_total(self: &Backend) -> i32;
        /// Calendar: JSON {"YYYY-MM-DD": [{id,title,priority,done,time,
        /// repeat (true for a future occurrence of a repeating task)}]}
        /// for open top-level tasks due between from and to (inclusive).
        #[qinvokable]
        fn tasks_calendar(self: &Backend, from: &QString, to: &QString) -> QString;
        /// Reminders that went off in (since_ms, now_ms]: JSON
        /// [{id,title,body}], oldest first.
        #[qinvokable]
        fn due_reminders(self: &Backend, since_ms: f64, now_ms: f64) -> QString;
        /// "fri 5pm" → {"date","time","text"} or null.
        #[qinvokable]
        fn parse_due(self: &Backend, text: &QString) -> QString;
        /// "every 2 weeks" → {"rule":{…},"text"} or null.
        #[qinvokable]
        fn parse_repeat(self: &Backend, text: &QString) -> QString;
        #[qinvokable]
        fn add_subtask(self: Pin<&mut Backend>, parent: &QString, title: &QString) -> QString;
        #[qinvokable]
        fn add_task_list(self: Pin<&mut Backend>, name: &QString) -> QString;
        #[qinvokable]
        fn rename_task_list(self: Pin<&mut Backend>, from: &QString, to: &QString) -> QString;
        #[qinvokable]
        fn delete_task_list(self: Pin<&mut Backend>, name: &QString) -> bool;
        #[qinvokable]
        fn trash_items(self: &Backend) -> QString;
        /// Creates an item; returns its id.
        #[qinvokable]
        fn create_item(self: Pin<&mut Backend>, section: &QString, title: &QString) -> QString;
        /// JSON with the item's fields and its body as editor HTML.
        #[qinvokable]
        fn load_item(self: &Backend, id: &QString) -> QString;
        #[qinvokable]
        fn save_item(self: Pin<&mut Backend>, id: &QString, title: &QString, html: &QString, default_font: &QString) -> bool;
        /// key: pinned | favorite | archived (value "true"/"false"), color (name or "").
        #[qinvokable]
        fn set_flag(self: Pin<&mut Backend>, id: &QString, key: &QString, value: &QString) -> bool;
        #[qinvokable]
        fn delete_item(self: Pin<&mut Backend>, id: &QString) -> bool;
        #[qinvokable]
        fn restore_item(self: Pin<&mut Backend>, id: &QString) -> bool;
        #[qinvokable]
        fn purge_item(self: Pin<&mut Backend>, id: &QString) -> bool;
        #[qinvokable]
        fn empty_trash(self: Pin<&mut Backend>) -> bool;
        #[qinvokable]
        fn backlinks(self: &Backend, id: &QString) -> QString;
        /// Items in every section matching `query`, for the [[ link picker.
        #[qinvokable]
        fn link_candidates(self: &Backend, query: &QString, exclude_id: &QString) -> QString;
        /// Encrypts an image file into the vault; returns the URL the editor shows it with.
        #[qinvokable]
        fn add_image(self: Pin<&mut Backend>, file_url: &QString) -> QString;
        /// Suggested export file name. section: "note" | "memo" | "" (all);
        /// format: "markdown" | "html" | "backup".
        #[qinvokable]
        fn export_file_name(self: &Backend, section: &QString, format: &QString) -> QString;
        /// Writes an export to `path`; returns a one-line summary, or "" on
        /// failure (see lastError).
        #[qinvokable]
        /// password: "" for a plain file; otherwise the file is encrypted
        /// (age, .age added to the name).
        fn export_to(self: Pin<&mut Backend>, section: &QString, format: &QString, path: &QString, password: &QString) -> QString;
        /// kind: "anchor" | "notesnook" | "markdown" | "backup"; path: a .zip or
        /// a folder. Returns a summary, or "" on failure (see lastError).
        #[qinvokable]
        /// password: for an encrypted file ("" otherwise). When one is
        /// needed and missing, lastError is "needs-password".
        fn import_from(self: Pin<&mut Backend>, kind: &QString, path: &QString, password: &QString) -> QString;

        // ── Habits ──
        /// {"today": due today, "all": active, "archived": n}
        #[qinvokable]
        fn habit_overview(self: &Backend) -> QString;
        /// scope: "today" | "all" | "archived". JSON array of habit rows,
        /// each with its last 7 days.
        #[qinvokable]
        fn list_habits(self: &Backend, scope: &QString, query: &QString) -> QString;
        /// A row plus fields, stats and `weeks` of history ending this week.
        #[qinvokable]
        fn habit_detail(self: &Backend, id: &QString, weeks: i32) -> QString;
        /// New yes/no daily habit starting today; returns its id.
        #[qinvokable]
        fn create_habit(self: Pin<&mut Backend>, title: &QString) -> QString;
        /// date "YYYY-MM-DD" ("" = today); action: toggle | add | set | skip |
        /// unskip | clear | note; value: the amount (add/set) or the note text.
        #[qinvokable]
        fn habit_check(self: Pin<&mut Backend>, id: &QString, date: &QString, action: &QString, value: &QString) -> bool;
        /// patch keys: title, notes, goal, target, step, unit, schedule
        /// ({kind,…}), reminders (["HH:MM"]), start, end, archived, color.
        #[qinvokable]
        fn update_habit(self: Pin<&mut Backend>, id: &QString, patch: &QString) -> bool;

        // ── Journal ──
        /// {"all","onThisDay","starred","thisMonth","streak","best","wroteToday"}
        #[qinvokable]
        fn journal_overview(self: &Backend) -> QString;
        /// scope: "all" | "onthisday" | "starred" | "day:YYYY-MM-DD" |
        /// "month:YYYY-MM". Entries newest first.
        #[qinvokable]
        fn list_journal(self: &Backend, scope: &QString, query: &QString) -> QString;
        /// month "YYYY-MM" → {"YYYY-MM-DD": {"count", "mood"}} (mood: the day's best, or 0)
        #[qinvokable]
        fn journal_days(self: &Backend, month: &QString) -> QString;
        /// New entry on `date` ("" = today) at the current time; returns its id.
        #[qinvokable]
        fn create_journal_entry(self: Pin<&mut Backend>, date: &QString) -> QString;
        /// One entry's journal fields (same shape as a list row).
        #[qinvokable]
        fn journal_entry(self: &Backend, id: &QString) -> QString;
        /// patch keys: date, time ("" = none), mood (0 = none), location,
        /// weather, starred, tags.
        #[qinvokable]
        fn update_journal(self: Pin<&mut Backend>, id: &QString, patch: &QString) -> bool;
        /// "yesterday", "dec 20", "12/20"… → "YYYY-MM-DD", or "".
        #[qinvokable]
        fn parse_journal_date(self: &Backend, text: &QString) -> QString;
    }

    impl cxx_qt::Threading for Backend {}
}

pub struct BackendRust {
    unlocked: bool,
    vault_exists: bool,
    last_error: QString,
    revision: i32,
    vault_path: QString,
    key_busy: bool,
    sync_busy: bool,
    pub(crate) vault: Option<Vault>,
    pub(crate) dir: PathBuf,
}

impl Default for BackendRust {
    fn default() -> Self {
        let dir = vault_dir();
        BackendRust {
            unlocked: false,
            vault_exists: dir.join("vault.json").exists(),
            last_error: QString::default(),
            revision: 0,
            vault_path: QString::from(dir.display().to_string().as_str()),
            key_busy: false,
            sync_busy: false,
            vault: None,
            dir,
        }
    }
}

impl Drop for BackendRust {
    fn drop(&mut self) {
        if let Some(v) = &self.vault {
            wipe_image_cache(v);
        }
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn import_message(kind: import::Kind, s: &import::Summary) -> String {
    let (one, many) = match kind {
        import::Kind::Anchor => ("memo", "memos"),
        import::Kind::Backup => ("item", "items"),
        import::Kind::OpenTodo => ("to-do", "to-dos"),
        _ => ("note", "notes"),
    };
    let mut msg = if s.habits > 0 {
        format!("Imported {} and {}", plural(s.imported - s.habits, one, many), plural(s.habits, "habit", "habits"))
    } else {
        format!("Imported {}", plural(s.imported, one, many))
    };
    if s.attachments > 0 {
        msg.push_str(&format!(" with {}", plural(s.attachments, "attachment", "attachments")));
    }
    msg.push('.');
    if s.skipped > 0 {
        msg.push_str(&format!(" {} already imported before.", plural(s.skipped, "item was", "items were")));
    }
    if s.trashed > 0 {
        msg.push_str(&format!(" {} in the other app's trash left out.", plural(s.trashed, "item", "items")));
    }
    if s.missing > 0 {
        msg.push_str(&format!(" {} not found in the export.", plural(s.missing, "attachment was", "attachments were")));
    }
    for n in &s.notes {
        msg.push(' ');
        msg.push_str(n);
    }
    msg
}

/// `$PIM_VAULT_DIR`, else `$XDG_DATA_HOME/pim/vault`, else `~/.local/share/pim/vault`.
fn vault_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PIM_VAULT_DIR") {
        return PathBuf::from(d);
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"));
    data.join("pim/vault")
}

/// Decrypted images live only in RAM (`$XDG_RUNTIME_DIR` is a per-user tmpfs),
/// in a 0700 directory removed on lock and exit.
fn image_cache(v: &Vault) -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("pim").join(v.vault_id().to_string())
}

fn wipe_image_cache(v: &Vault) {
    let _ = std::fs::remove_dir_all(image_cache(v));
}

fn ensure_private_dir(p: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(p)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700))?;
        if let Some(parent) = p.parent() {
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    Ok(())
}

fn image_prefix(v: &Vault) -> String {
    format!("file://{}/", image_cache(v).display())
}

pub(crate) fn q(s: &str) -> QString {
    QString::from(s)
}

fn parse_id(id: &QString) -> Option<Uuid> {
    Uuid::parse_str(&id.to_string()).ok()
}

/// Up to `max` preview lines; check items get ☐/☑ like a Keep card.
fn preview_lines(item: &Item, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    for b in &item.body.blocks {
        if out.len() >= max {
            break;
        }
        let text = |c: &pim_core::model::Inline| c.iter().map(|s| s.text.as_str()).collect::<String>();
        let line = match b {
            Block::Check { checked, content, .. } => format!("{} {}", if *checked { "☑" } else { "☐" }, text(content)),
            Block::Bullet { content, .. } => format!("• {}", text(content)),
            Block::Numbered { content, .. } => text(content),
            Block::Paragraph { content } | Block::Heading { content, .. } | Block::Quote { content } => text(content),
            Block::Callout { content, .. } => text(content),
            Block::Code { text, .. } => text.lines().next().unwrap_or("").to_string(),
            Block::Image { .. } => "🖼".into(),
            Block::Table { .. } => "▦ table".into(),
            Block::File { name, .. } => format!("📎 {name}"),
            _ => continue,
        };
        for l in line.split('\n') {
            if out.len() < max {
                out.push(l.to_string());
            }
        }
    }
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    out
}

fn summary(item: &Item) -> Value {
    let (pinned, favorite, archived, color) = match &item.fields {
        Fields::Note { pinned, favorite, .. } => (*pinned, *favorite, false, None),
        Fields::Memo { pinned, archived, color } => (*pinned, false, *archived, color.clone()),
        _ => (false, false, false, None),
    };
    let folder = match &item.fields {
        Fields::Note { folder, .. } => folder.as_str(),
        _ => "",
    };
    json!({
        "id": item.id.to_string(),
        "section": item.section.as_str(),
        "title": item.title,
        "preview": preview_lines(item, 10),
        "more": preview_lines(item, 11).len() > 10,
        "updated": item.updated.millis,
        "pinned": pinned,
        "favorite": favorite,
        "archived": archived,
        "color": color.unwrap_or_default(),
        "deleted": item.deleted,
        "folder": folder,
        "tags": item.tags,
    })
}

fn today() -> jiff::civil::Date {
    jiff::ZonedDateTime::now().date()
}

fn task_json(item: &Item, all: &[Item], today: jiff::civil::Date) -> Value {
    use pim_core::tasks::Status;
    let Fields::Task(t) = &item.fields else { return Value::Null };
    let due_date = t.due.as_ref().and_then(|d| d.date());
    let subs: Vec<&Item> = all
        .iter()
        .filter(|s| matches!(&s.fields, Fields::Task(st) if st.parent == Some(item.id)))
        .collect();
    let subs_done = subs.iter().filter(|s| matches!(&s.fields, Fields::Task(st) if !st.is_open())).count();
    json!({
        "id": item.id.to_string(),
        "title": item.title,
        "preview": preview_lines(item, 2),
        "list": t.list,
        "priority": t.priority,
        "status": match t.status { Status::Open => "open", Status::Done => "done", Status::WontDo => "wontdo" },
        "done": !t.is_open(),
        "doneMs": t.done_ms,
        "due": t.due.as_ref().map(|d| json!({ "date": d.date, "time": d.time })),
        "dueText": t.due.as_ref().map(|d| due_text(d, today)).unwrap_or_default(),
        "overdue": t.is_open() && due_date.is_some_and(|d| d < today),
        "dueToday": due_date == Some(today),
        "repeat": t.repeat.as_ref().map(repeat_text).unwrap_or_default(),
        "reminders": t.reminders,
        "tags": item.tags,
        "subtasks": subs.len(),
        "subtasksDone": subs_done,
        "parent": t.parent.map(|p| p.to_string()),
    })
}

/// "Today", "Tomorrow 5:00 PM", "Wed", "Dec 29", "Jan 15, 2028".
fn due_text(d: &pim_core::tasks::Due, today: jiff::civil::Date) -> String {
    let Some(date) = d.date() else { return d.date.clone() };
    let days = (date - today).get_days();
    let day = match days {
        0 => "Today".to_string(),
        1 => "Tomorrow".to_string(),
        -1 => "Yesterday".to_string(),
        2..=6 => date.strftime("%a").to_string(),
        _ if date.year() == today.year() => date.strftime("%b %-d").to_string(),
        _ => date.strftime("%b %-d, %Y").to_string(),
    };
    match d.time() {
        Some(t) => format!("{day} {}", jiff::civil::DateTime::from_parts(date, t).strftime("%-I:%M %p")),
        None => day,
    }
}

fn repeat_text(r: &pim_core::tasks::Repeat) -> String {
    r.describe()
}

fn is_pinned(item: &Item) -> bool {
    matches!(&item.fields, Fields::Note { pinned: true, .. } | Fields::Memo { pinned: true, .. })
}

fn habit_row(item: &Item, h: &pim_core::habits::HabitFields, today: jiff::civil::Date) -> Value {
    let st = h.stats(today);
    let week: Vec<Value> = (0..7)
        .rev()
        .filter_map(|back| today.checked_sub(jiff::Span::new().days(back)).ok())
        .map(|d| json!({ "date": d.to_string(), "state": h.state_on(d, today), "value": h.value(d), "scheduled": h.scheduled_on(d) }))
        .collect();
    json!({
        "id": item.id.to_string(),
        "title": item.title,
        "color": h.color.clone().unwrap_or_default(),
        "goal": h.goal,
        "target": h.day_target(),
        "step": if h.step > 0.0 { h.step } else { 1.0 },
        "unit": h.unit_label(),
        "scheduleText": h.schedule.describe(),
        "progressText": h.progress_text(today),
        "valueToday": h.value(today),
        "doneToday": h.done_on(today),
        "skippedToday": h.skipped_on(today),
        "dueToday": h.due_on(today),
        "archived": h.archived,
        "streak": st.current,
        "best": st.best,
        "streakUnit": st.unit,
        "reminders": h.reminders,
        "tags": item.tags,
        "week": week,
    })
}

fn local_date(ms: u64) -> jiff::civil::Date {
    jiff::Timestamp::from_millisecond(ms as i64)
        .map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).date())
        .unwrap_or_else(|_| today())
}

fn journal_of(item: &Item) -> Option<&pim_core::journal::JournalFields> {
    match &item.fields {
        Fields::Journal(j) => Some(j),
        _ => None,
    }
}

fn journal_day(item: &Item) -> jiff::civil::Date {
    journal_of(item).map(|j| j.day(local_date(item.created.millis))).unwrap_or_else(|| local_date(item.created.millis))
}

fn journal_row(item: &Item, today: jiff::civil::Date) -> Value {
    let j = journal_of(item).cloned().unwrap_or_default();
    let day = journal_day(item);
    let text = item.body.plain_text();
    let words = text.split_whitespace().count();
    let has_images = item.body.blocks.iter().any(|b| matches!(b, Block::Image { .. }));
    json!({
        "id": item.id.to_string(),
        "title": item.title,
        "date": day.to_string(),
        "time": j.time.unwrap_or_default(),
        "mood": j.mood.unwrap_or(0),
        "moodLabel": j.mood.map(pim_core::journal::mood_label).unwrap_or(""),
        "location": j.location.unwrap_or_default(),
        "weather": j.weather.unwrap_or_default(),
        "starred": j.starred,
        "tags": item.tags,
        "preview": preview_lines(item, 3),
        "words": words,
        "images": has_images,
        "yearsAgo": (today.year() - day.year()) as i32,
        "updated": item.updated.millis,
    })
}

fn habit_of(item: &Item) -> Option<&pim_core::habits::HabitFields> {
    match &item.fields {
        Fields::Habit(h) => Some(h),
        _ => None,
    }
}

pub(crate) fn json_q(v: &Value) -> QString {
    q(&v.to_string())
}

impl qobject::Backend {
    pub(crate) fn fail(mut self: Pin<&mut Self>, msg: impl std::fmt::Display) -> bool {
        self.as_mut().set_last_error(q(&msg.to_string()));
        false
    }

    pub(crate) fn bump(mut self: Pin<&mut Self>) {
        let r = *self.revision() + 1;
        self.as_mut().set_revision(r);
    }

    pub(crate) fn opened(mut self: Pin<&mut Self>, v: Vault) {
        let _ = ensure_private_dir(&image_cache(&v));
        self.as_mut().rust_mut().vault = Some(v);
        self.as_mut().set_last_error(QString::default());
        self.as_mut().set_vault_exists(true);
        self.as_mut().set_unlocked(true);
        self.bump();
    }

    pub fn create_vault(self: Pin<&mut Self>, password: &QString) -> bool {
        let pw = Zeroizing::new(password.to_string());
        let dir = self.dir.clone();
        match Vault::create(&dir, &pw) {
            Ok(v) => {
                self.opened(v);
                true
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn unlock(self: Pin<&mut Self>, password: &QString) -> bool {
        let pw = Zeroizing::new(password.to_string());
        let dir = self.dir.clone();
        match Vault::open(&dir, &pw) {
            Ok(v) => {
                self.opened(v);
                true
            }
            Err(pim_core::Error::Decrypt) => self.fail("Wrong password."),
            Err(e) => self.fail(e),
        }
    }

    pub fn key_slots(&self) -> QString {
        let slots = Vault::key_slots_at(&self.dir).unwrap_or_default();
        let list: Vec<Value> = slots
            .iter()
            .filter(|s| s.rp_id == crate::fido::RP_ID)
            .map(|s| json!({ "id": s.id.to_string(), "label": s.label, "created": s.created_ms }))
            .collect();
        q(&Value::Array(list).to_string())
    }

    pub fn simulated_key(&self) -> bool {
        crate::fido::simulated()
    }

    pub fn keys_connected(&self) -> i32 {
        crate::fido::devices().len() as i32
    }

    fn key_done(mut self: Pin<&mut Self>, ok: bool, msg: &str) {
        self.as_mut().set_key_busy(false);
        self.key_finished(ok, q(msg));
    }

    pub fn unlock_with_key(mut self: Pin<&mut Self>, pin: &QString) {
        if *self.key_busy() {
            return;
        }
        let pin = Zeroizing::new(pin.to_string());
        let dir = self.dir.clone();
        let slots = match Vault::key_slots_at(&dir) {
            Ok(s) if !s.is_empty() => s,
            Ok(_) => return self.key_done(false, "No security key is set up for this vault."),
            Err(e) => return self.key_done(false, &e.to_string()),
        };
        self.as_mut().set_key_busy(true);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let res = crate::fido::unlock_secret(&slots, &pin);
            let _ = thread.queue(move |mut this: Pin<&mut qobject::Backend>| match res {
                Ok((slot, secret)) => match Vault::open_with_key_slot(&dir, slot, &secret) {
                    Ok(v) => {
                        this.as_mut().opened(v);
                        this.key_done(true, "");
                    }
                    Err(pim_core::Error::Decrypt) => {
                        this.key_done(false, "The key answered, but its secret doesn't open this vault.")
                    }
                    Err(e) => this.key_done(false, &e.to_string()),
                },
                Err(msg) => this.key_done(false, &msg),
            });
        });
    }

    pub fn add_key(mut self: Pin<&mut Self>, label: &QString, pin: &QString) {
        if *self.key_busy() || self.vault.is_none() {
            return;
        }
        let label = match label.to_string().trim() {
            "" => "Security key".to_string(),
            l => l.chars().take(60).collect(),
        };
        let pin = Zeroizing::new(pin.to_string());
        self.as_mut().set_key_busy(true);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let res = crate::fido::enroll(&pin);
            let _ = thread.queue(move |mut this: Pin<&mut qobject::Backend>| {
                let added = match (res, this.as_mut().rust_mut().vault.as_mut()) {
                    (Ok(e), Some(v)) => v
                        .add_key_slot(&label, crate::fido::RP_ID, &e.credential_id, &e.salt, &e.secret)
                        .map(|_| ())
                        .map_err(|e| e.to_string()),
                    (Ok(_), None) => Err("The vault was locked before the key was added.".to_string()),
                    (Err(msg), _) => Err(msg),
                };
                match added {
                    Ok(()) => this.key_done(true, &format!("“{label}” can now unlock this vault.")),
                    Err(msg) => this.key_done(false, &msg),
                }
            });
        });
    }

    pub fn remove_key(mut self: Pin<&mut Self>, id: &QString) -> bool {
        let Ok(id) = Uuid::parse_str(&id.to_string()) else { return false };
        let res = match self.as_mut().rust_mut().vault.as_mut() {
            Some(v) => v.remove_key_slot(id),
            None => return self.fail("Locked."),
        };
        match res {
            Ok(()) => true,
            Err(e) => self.fail(e),
        }
    }

    pub fn lock(mut self: Pin<&mut Self>) {
        if let Some(v) = self.as_mut().rust_mut().vault.take() {
            wipe_image_cache(&v);
        }
        self.as_mut().set_unlocked(false);
        self.bump();
    }

    pub fn change_password(mut self: Pin<&mut Self>, current: &QString, new_password: &QString) -> bool {
        let cur = Zeroizing::new(current.to_string());
        let new = Zeroizing::new(new_password.to_string());
        if let Err(e) = pim_core::password::check_new(&new) {
            return self.fail(e);
        }
        let dir = self.dir.clone();
        if Vault::open(&dir, &cur).is_err() {
            return self.fail("The current password is wrong.");
        }
        let res = match self.as_mut().rust_mut().vault.as_mut() {
            Some(v) => v.change_password(&new).and_then(|()| crate::syncing::password_changed(v, &new)),
            None => return self.fail("Locked."),
        };
        match res {
            Ok(()) => {
                self.sync_now();
                true
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn list_items(&self, section: &QString, query: &QString, archived: bool) -> QString {
        let (Some(v), Some(sec)) = (&self.vault, Section::parse(&section.to_string())) else {
            return q("[]");
        };
        let items = v.search(&query.to_string(), Some(sec)).unwrap_or_default();
        let mut list: Vec<&Item> = items
            .iter()
            .filter(|i| match &i.fields {
                Fields::Memo { archived: a, .. } => *a == archived,
                _ => !archived,
            })
            .collect();
        // pinned first, then newest
        list.sort_by(|a, b| is_pinned(b).cmp(&is_pinned(a)).then(b.updated.cmp(&a.updated)));
        json_q(&Value::Array(list.into_iter().map(summary).collect()))
    }

    pub fn list_notes(&self, folder: &QString, query: &QString) -> QString {
        let Some(v) = &self.vault else { return q("[]") };
        let (folder, query) = (folder.to_string(), query.to_string());
        let items = v.search(&query, Some(Section::Note)).unwrap_or_default();
        let searching = !query.trim().is_empty();
        let mut list: Vec<&Item> = items
            .iter()
            .filter(|i| {
                let Fields::Note { folder: f, .. } = &i.fields else { return false };
                match folder.as_str() {
                    "*" => true,
                    "" => f.is_empty(),
                    want if searching => pim_core::folders::is_within(f, want),
                    want => f == want,
                }
            })
            .collect();
        list.sort_by(|a, b| is_pinned(b).cmp(&is_pinned(a)).then(b.updated.cmp(&a.updated)));
        json_q(&Value::Array(list.into_iter().map(summary).collect()))
    }

    pub fn note_folders(&self) -> QString {
        let Some(v) = &self.vault else { return q("[]") };
        let all = v.note_folders().unwrap_or_default();
        let rows: Vec<Value> = all
            .iter()
            .enumerate()
            .map(|(i, (path, count))| {
                let has_children = all.get(i + 1).is_some_and(|(next, _)| pim_core::folders::parent(next) == path);
                json!({
                    "path": path,
                    "name": pim_core::folders::name(path),
                    "depth": path.matches('/').count(),
                    "count": count,
                    "hasChildren": has_children,
                })
            })
            .collect();
        json_q(&Value::Array(rows))
    }

    pub fn add_folder(mut self: Pin<&mut Self>, path: &QString) -> QString {
        let res = match self.as_mut().rust_mut().vault.as_mut() {
            Some(v) => v.add_folder(&path.to_string()),
            None => return QString::default(),
        };
        match res {
            Ok(p) => {
                self.bump();
                q(&p)
            }
            Err(e) => {
                self.fail(e);
                QString::default()
            }
        }
    }

    pub fn rename_folder(mut self: Pin<&mut Self>, from: &QString, to: &QString) -> QString {
        let res = match self.as_mut().rust_mut().vault.as_mut() {
            Some(v) => v.rename_folder(&from.to_string(), &to.to_string()),
            None => return QString::default(),
        };
        match res {
            Ok(p) => {
                self.bump();
                q(&p)
            }
            Err(e) => {
                self.fail(e);
                QString::default()
            }
        }
    }

    pub fn delete_folder(mut self: Pin<&mut Self>, path: &QString) -> bool {
        let res = match self.as_mut().rust_mut().vault.as_mut() {
            Some(v) => v.delete_folder(&path.to_string()),
            None => return false,
        };
        match res {
            Ok(()) => {
                self.bump();
                true
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn set_folder(mut self: Pin<&mut Self>, id: &QString, path: &QString) -> bool {
        let Ok(id) = Uuid::parse_str(&id.to_string()) else { return false };
        let path = pim_core::folders::clean(&path.to_string());
        let res = match self.as_mut().rust_mut().vault.as_mut() {
            Some(v) => v.get(id).and_then(|mut item| match &mut item.fields {
                Fields::Note { folder, .. } => {
                    *folder = path;
                    v.put(&mut item)
                }
                _ => Ok(()),
            }),
            None => return false,
        };
        match res {
            Ok(()) => {
                self.bump();
                true
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn task_overview(&self) -> QString {
        use pim_core::tasks::View;
        let Some(v) = &self.vault else { return q("{}") };
        let items = v.list(Section::Task, false).unwrap_or_default();
        let today = today();
        let count = |view: View| {
            items
                .iter()
                .filter(|i| matches!(&i.fields, Fields::Task(t) if t.parent.is_none() && view.includes(t, today)))
                .count()
        };
        let lists: Vec<Value> = v
            .task_lists()
            .unwrap_or_default()
            .into_iter()
            .map(|(name, count)| json!({ "name": name, "count": count }))
            .collect();
        json_q(&json!({
            "views": {
                "inbox": count(View::Inbox), "today": count(View::Today), "next7": count(View::Next7),
                "all": count(View::All), "completed": count(View::Completed),
            },
            "lists": lists,
        }))
    }

    pub fn list_tasks(&self, scope: &QString, query: &QString) -> QString {
        use pim_core::tasks::{sort_key, View};
        let Some(v) = &self.vault else { return q("[]") };
        let (scope, query) = (scope.to_string(), query.to_string());
        let all = v.list(Section::Task, false).unwrap_or_default();
        let matches: std::collections::HashSet<Uuid> = if query.trim().is_empty() {
            all.iter().map(|i| i.id).collect()
        } else {
            v.search(&query, Some(Section::Task)).unwrap_or_default().iter().map(|i| i.id).collect()
        };
        let today = today();
        let mut list: Vec<&Item> = all
            .iter()
            .filter(|i| matches.contains(&i.id))
            .filter(|i| {
                let Fields::Task(t) = &i.fields else { return false };
                if t.parent.is_some() {
                    return false;
                }
                if let Some(name) = scope.strip_prefix("list:") {
                    t.list == name && t.is_open()
                } else {
                    View::parse(scope.strip_prefix("view:").unwrap_or(&scope)).unwrap_or(View::All).includes(t, today)
                }
            })
            .collect();
        if scope == "view:completed" {
            list.sort_by_key(|i| std::cmp::Reverse(match &i.fields { Fields::Task(t) => t.done_ms.unwrap_or(0), _ => 0 }));
        } else {
            list.sort_by(|a, b| match (&a.fields, &b.fields) {
                (Fields::Task(x), Fields::Task(y)) => sort_key(x).cmp(&sort_key(y)).then(b.created.cmp(&a.created)),
                _ => std::cmp::Ordering::Equal,
            });
        }
        json_q(&Value::Array(list.into_iter().map(|i| task_json(i, &all, today)).collect()))
    }

    pub fn quick_add_task(self: Pin<&mut Self>, line: &QString, scope: &QString) -> QString {
        use pim_core::tasks::{parse_quick_add, Due};
        let (line, scope) = (line.to_string(), scope.to_string());
        let today = today();
        let q_ = parse_quick_add(&line, today);
        if q_.title.trim().is_empty() {
            self.fail("Type what the task is.");
            return QString::default();
        }
        let mut item = Item::new(Section::Task, q_.title.trim());
        item.tags = q_.tags.clone();
        if let Fields::Task(t) = &mut item.fields {
            t.priority = q_.priority;
            t.due = q_.due.clone();
            t.repeat = q_.repeat.clone();
            t.list = q_.list.clone().unwrap_or_else(|| scope.strip_prefix("list:").unwrap_or("").to_string());
            if t.due.is_none() && (scope == "view:today" || scope == "view:next7") {
                t.due = Some(Due::on(today));
            }
            // "date:2026-12-29": a day picked in the calendar
            if let Some(d) = scope.strip_prefix("date:").and_then(|d| d.parse::<jiff::civil::Date>().ok()) {
                match &mut t.due {
                    Some(due) if q_.due.as_ref().is_some_and(|x| x.date == today.to_string()) && due.time.is_some() => {
                        // only a time was typed ("5pm"): keep it, on the picked day
                        due.date = d.to_string();
                    }
                    None => t.due = Some(Due::on(d)),
                    _ => {}
                }
            }
        }
        let id = item.id.to_string();
        if self.with_vault(move |v| v.put(&mut item)) { q(&id) } else { QString::default() }
    }

    pub fn set_task_done(mut self: Pin<&mut Self>, id: &QString, done: bool) -> QString {
        use pim_core::tasks::Completed;
        let Some(id) = parse_id(id) else { return QString::default() };
        let today = today();
        let mut msg = String::new();
        let ok = {
            let msg = &mut msg;
            self.as_mut().with_vault(move |v| {
                let mut item = v.get(id)?;
                if let Fields::Task(t) = &mut item.fields {
                    if done {
                        if let Completed::Rescheduled(d) = t.complete(Hlc::now_millis(), today) {
                            *msg = format!("Next: {}", due_text(&d, today));
                        }
                    } else {
                        t.reopen();
                    }
                }
                v.put(&mut item)
            })
        };
        if ok { q(&msg) } else { QString::default() }
    }

    pub fn task_detail(&self, id: &QString) -> QString {
        let (Some(v), Some(id)) = (&self.vault, parse_id(id)) else { return q("{}") };
        let Ok(item) = v.get(id) else { return q("{}") };
        let all = v.list(Section::Task, false).unwrap_or_default();
        let today = today();
        let mut j = task_json(&item, &all, today);
        let mut subs: Vec<&Item> = all
            .iter()
            .filter(|s| matches!(&s.fields, Fields::Task(st) if st.parent == Some(item.id)))
            .collect();
        subs.sort_by_key(|s| s.created);
        j["subtaskItems"] = Value::Array(subs.into_iter().map(|s| task_json(s, &all, today)).collect());
        if let Fields::Task(t) = &item.fields {
            if let Some(p) = t.parent.and_then(|p| all.iter().find(|x| x.id == p)) {
                j["parentId"] = json!(p.id.to_string());
                j["parentTitle"] = json!(p.title);
            }
            j["repeatRule"] = serde_json::to_value(&t.repeat).unwrap_or(Value::Null);
            j["historyCount"] = json!(t.history.len());
        }
        json_q(&j)
    }

    pub fn update_task(self: Pin<&mut Self>, id: &QString, patch: &QString) -> bool {
        use pim_core::tasks::{Due, Repeat, Status};
        let Some(id) = parse_id(id) else { return false };
        let Ok(p) = serde_json::from_str::<Value>(&patch.to_string()) else { return false };
        self.with_vault(move |v| {
            let mut item = v.get(id)?;
            if let Some(t) = p.get("title").and_then(Value::as_str) {
                item.title = t.trim().to_string();
            }
            if let Some(tags) = p.get("tags").and_then(Value::as_array) {
                item.tags = tags.iter().filter_map(Value::as_str).map(|s| s.trim().trim_start_matches('#').to_string()).filter(|s| !s.is_empty()).collect();
            }
            if let Fields::Task(t) = &mut item.fields {
                if let Some(l) = p.get("list").and_then(Value::as_str) {
                    t.list = l.trim().to_string();
                }
                if let Some(n) = p.get("priority").and_then(Value::as_u64) {
                    t.priority = n.min(3) as u8;
                }
                if let Some(d) = p.get("due") {
                    t.due = serde_json::from_value::<Option<Due>>(d.clone()).ok().flatten().filter(|d| d.date().is_some());
                }
                if let Some(r) = p.get("repeat") {
                    t.repeat = serde_json::from_value::<Option<Repeat>>(r.clone()).ok().flatten();
                }
                if let Some(r) = p.get("reminders").and_then(Value::as_array) {
                    t.reminders = r.iter().filter_map(Value::as_i64).collect();
                }
                match p.get("status").and_then(Value::as_str) {
                    Some("wontdo") => {
                        t.status = Status::WontDo;
                        t.done_ms = Some(Hlc::now_millis());
                    }
                    Some("open") => t.reopen(),
                    _ => {}
                }
            }
            v.put(&mut item)
        })
    }

    pub fn notes_total(&self) -> i32 {
        self.vault.as_ref().and_then(|v| v.list(Section::Note, false).ok()).map_or(0, |l| l.len() as i32)
    }

    pub fn tasks_calendar(&self, from: &QString, to: &QString) -> QString {
        use jiff::civil::Date;
        let Some(v) = &self.vault else { return q("{}") };
        let (Ok(from), Ok(to)) = (from.to_string().parse::<Date>(), to.to_string().parse::<Date>()) else { return q("{}") };
        let mut days: std::collections::BTreeMap<String, Vec<Value>> = std::collections::BTreeMap::new();
        for item in v.list(Section::Task, false).unwrap_or_default() {
            let Fields::Task(t) = &item.fields else { continue };
            // open top-level tasks only: completed ones just clutter the month
            if t.parent.is_some() || !t.is_open() {
                continue;
            }
            let Some(due) = t.due.as_ref() else { continue };
            let Some(first) = due.date() else { continue };
            let entry = |ghost: bool| {
                json!({
                    "id": item.id.to_string(), "title": item.title, "priority": t.priority,
                    "done": !t.is_open(), "time": due.time, "repeat": ghost,
                })
            };
            if first >= from && first <= to {
                days.entry(first.to_string()).or_default().push(entry(false));
            }
            // Later dates of an open repeating task (as TickTick shows them).
            if let (Some(rep), true) = (&t.repeat, t.is_open()) {
                if !rep.from_completion {
                    let mut d = first;
                    for _ in 0..400 {
                        match rep.next_after(first, d) {
                            Some(n) if n <= to => {
                                if n >= from {
                                    days.entry(n.to_string()).or_default().push(entry(true));
                                }
                                d = n;
                            }
                            _ => break,
                        }
                    }
                }
            }
        }
        for list in days.values_mut() {
            list.sort_by(|a, b| {
                let k = |x: &Value| (x["done"].as_bool(), x["time"].as_str().unwrap_or("99:99").to_string(), std::cmp::Reverse(x["priority"].as_u64()));
                k(a).cmp(&k(b))
            });
        }
        json_q(&serde_json::to_value(days).unwrap_or_default())
    }

    pub fn due_reminders(&self, since_ms: f64, now_ms: f64) -> QString {
        let Some(v) = &self.vault else { return q("[]") };
        let (since, now) = (since_ms as i64, now_ms as i64);
        let today = today();
        let mut out: Vec<(i64, Value)> = Vec::new();
        for item in v.list(Section::Task, false).unwrap_or_default() {
            let Fields::Task(t) = &item.fields else { continue };
            for at in t.reminder_times() {
                if at > since && at <= now {
                    let when = t.due.as_ref().map(|d| due_text(d, today)).unwrap_or_default();
                    let body = if t.list.is_empty() { format!("Due {when}") } else { format!("Due {when} · {}", t.list) };
                    out.push((at, json!({ "id": item.id.to_string(), "title": item.title, "body": body })));
                }
            }
        }
        // Habits still to do today (and yesterday, for a reminder just before midnight).
        for item in v.list(Section::Habit, false).unwrap_or_default() {
            let Some(h) = habit_of(&item) else { continue };
            for day in [today.yesterday().unwrap_or(today), today] {
                for at in h.reminder_times(day) {
                    if at > since && at <= now {
                        let mut body = h.schedule.describe();
                        let prog = h.progress_text(day);
                        if !prog.is_empty() {
                            body = format!("{prog} · {body}");
                        }
                        out.push((at, json!({ "id": format!("habit:{}", item.id), "title": item.title, "body": body })));
                    }
                }
            }
        }
        out.sort_by_key(|(at, _)| *at);
        json_q(&Value::Array(out.into_iter().map(|(_, v)| v).collect()))
    }

    pub fn parse_due(&self, text: &QString) -> QString {
        let today = today();
        let p = pim_core::tasks::parse_quick_add(&text.to_string(), today);
        match p.due {
            Some(d) => json_q(&json!({ "date": d.date, "time": d.time, "text": due_text(&d, today) })),
            None => q("null"),
        }
    }

    pub fn parse_repeat(&self, text: &QString) -> QString {
        let p = pim_core::tasks::parse_quick_add(&text.to_string(), today());
        match p.repeat {
            Some(r) => json_q(&json!({ "rule": r, "text": repeat_text(&r) })),
            None => q("null"),
        }
    }

    pub fn add_subtask(mut self: Pin<&mut Self>, parent: &QString, title: &QString) -> QString {
        let (Some(pid), title) = (parse_id(parent), title.to_string()) else { return QString::default() };
        if title.trim().is_empty() {
            return QString::default();
        }
        let mut item = Item::new(Section::Task, title.trim());
        let id = item.id.to_string();
        let ok = self.as_mut().with_vault(move |v| {
            let list = match &v.get(pid)?.fields {
                Fields::Task(p) => p.list.clone(),
                _ => String::new(),
            };
            if let Fields::Task(t) = &mut item.fields {
                t.parent = Some(pid);
                t.list = list;
            }
            v.put(&mut item)
        });
        if ok { q(&id) } else { QString::default() }
    }

    pub fn add_task_list(mut self: Pin<&mut Self>, name: &QString) -> QString {
        let name = name.to_string();
        let mut out = String::new();
        let ok = {
            let out = &mut out;
            self.as_mut().with_vault(move |v| v.add_task_list(&name).map(|n| *out = n))
        };
        if ok { q(&out) } else { QString::default() }
    }

    pub fn rename_task_list(mut self: Pin<&mut Self>, from: &QString, to: &QString) -> QString {
        let (from, to) = (from.to_string(), to.to_string());
        let mut out = String::new();
        let ok = {
            let out = &mut out;
            self.as_mut().with_vault(move |v| v.rename_task_list(&from, &to).map(|n| *out = n))
        };
        if ok { q(&out) } else { QString::default() }
    }

    pub fn delete_task_list(self: Pin<&mut Self>, name: &QString) -> bool {
        let name = name.to_string();
        self.with_vault(move |v| v.delete_task_list(&name))
    }

    pub fn trash_items(&self) -> QString {
        let Some(v) = &self.vault else { return q("[]") };
        let trash = v.trash().unwrap_or_default();
        // subtasks whose parent is also in the trash come back with it
        let shown = trash.iter().filter(|it| match &it.fields {
            Fields::Task(t) => !t.parent.is_some_and(|p| trash.iter().any(|x| x.id == p)),
            _ => true,
        });
        json_q(&Value::Array(shown.map(summary).collect()))
    }

    pub fn create_item(mut self: Pin<&mut Self>, section: &QString, title: &QString) -> QString {
        let Some(sec) = Section::parse(&section.to_string()) else { return QString::default() };
        let mut item = Item::new(sec, title.to_string());
        let res = match self.as_mut().rust_mut().vault.as_mut() {
            Some(v) => v.put(&mut item),
            None => return QString::default(),
        };
        match res {
            Ok(()) => {
                self.as_mut().bump();
                q(&item.id.to_string())
            }
            Err(e) => {
                self.fail(e);
                QString::default()
            }
        }
    }

    pub fn load_item(&self, id: &QString) -> QString {
        let (Some(v), Some(id)) = (&self.vault, parse_id(id)) else { return q("{}") };
        let Ok(item) = v.get(id) else { return q("{}") };
        // decrypt this item's images into the RAM cache
        let cache = image_cache(v);
        let _ = ensure_private_dir(&cache);
        for b in &item.body.blocks {
            if let Block::Image { blob, .. } = b {
                let path = cache.join(&blob.0);
                if !path.exists() {
                    if let Ok(bytes) = v.get_blob(blob) {
                        let _ = std::fs::write(&path, bytes);
                    }
                }
            }
        }
        let prefix = image_prefix(v);
        let opts = HtmlOptions { image_prefix: &prefix, ..Default::default() };
        let mut s = summary(&item);
        s["html"] = Value::String(html::to_html(&item.body, &opts));
        json_q(&s)
    }

    pub fn save_item(
        mut self: Pin<&mut Self>,
        id: &QString,
        title: &QString,
        html_in: &QString,
        default_font: &QString,
    ) -> bool {
        let Some(id) = parse_id(id) else { return false };
        let font = default_font.to_string();
        let res = {
            let mut this = self.as_mut().rust_mut();
            let Some(v) = this.vault.as_mut() else { return false };
            let prefix = image_prefix(v);
            let opts = HtmlOptions { image_prefix: &prefix, ..Default::default() };
            match v.get(id) {
                Ok(mut item) => {
                    let body =
                        html::from_html(&html_in.to_string(), &opts, (!font.is_empty()).then_some(font.as_str()));
                    let new_title = title.to_string();
                    if body == item.body && new_title == item.title {
                        return true; // nothing changed; don't bump the clock
                    }
                    item.body = body;
                    item.title = new_title;
                    v.put(&mut item)
                }
                Err(e) => Err(e),
            }
        };
        match res {
            Ok(()) => {
                self.bump();
                true
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn set_flag(mut self: Pin<&mut Self>, id: &QString, key: &QString, value: &QString) -> bool {
        let Some(id) = parse_id(id) else { return false };
        let (key, value) = (key.to_string(), value.to_string());
        let on = value == "true";
        let res = {
            let mut this = self.as_mut().rust_mut();
            let Some(v) = this.vault.as_mut() else { return false };
            match v.get(id) {
                Ok(mut item) => {
                    match (&mut item.fields, key.as_str()) {
                        (Fields::Note { pinned, .. } | Fields::Memo { pinned, .. }, "pinned") => *pinned = on,
                        (Fields::Note { favorite, .. }, "favorite") => *favorite = on,
                        (Fields::Memo { archived, .. }, "archived") => *archived = on,
                        (Fields::Memo { color, .. }, "color") => *color = (!value.is_empty()).then_some(value.clone()),
                        _ => return false,
                    }
                    v.put(&mut item)
                }
                Err(e) => Err(e),
            }
        };
        match res {
            Ok(()) => {
                self.bump();
                true
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn habit_overview(&self) -> QString {
        let Some(v) = &self.vault else { return q("{}") };
        let today = today();
        let items = v.list(Section::Habit, false).unwrap_or_default();
        let hs: Vec<_> = items.iter().filter_map(habit_of).collect();
        json_q(&json!({
            "today": hs.iter().filter(|h| h.due_on(today)).count(),
            "all": hs.iter().filter(|h| !h.archived).count(),
            "archived": hs.iter().filter(|h| h.archived).count(),
        }))
    }

    pub fn list_habits(&self, scope: &QString, query: &QString) -> QString {
        let Some(v) = &self.vault else { return q("[]") };
        let (scope, query) = (scope.to_string(), query.to_string().to_lowercase());
        let today = today();
        let mut rows: Vec<(bool, f64, i64, Value)> = Vec::new();
        for item in v.list(Section::Habit, false).unwrap_or_default() {
            let Some(h) = habit_of(&item) else { continue };
            let keep = match scope.as_str() {
                "archived" => h.archived,
                "today" => !h.archived && h.active_on(today) && (h.due_on(today) || h.scheduled_on(today) || h.entry(today).is_some()),
                _ => !h.archived,
            };
            if !keep || (!query.is_empty() && !item.title.to_lowercase().contains(&query)) {
                continue;
            }
            // still-to-do first, then manual order, then oldest first
            rows.push((!h.due_on(today), h.order, item.created.millis as i64, habit_row(&item, h, today)));
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
        json_q(&Value::Array(rows.into_iter().map(|r| r.3).collect()))
    }

    pub fn habit_detail(&self, id: &QString, weeks: i32) -> QString {
        let (Some(v), Some(id)) = (&self.vault, parse_id(id)) else { return q("{}") };
        let Ok(item) = v.get(id) else { return q("{}") };
        let Some(h) = habit_of(&item) else { return q("{}") };
        let today = today();
        let mut j = habit_row(&item, h, today);
        let st = h.stats(today);
        j["stats"] = json!({
            "current": st.current, "best": st.best, "unit": st.unit, "rate30": st.rate_30,
            "total": st.total, "periodDone": st.period_done, "periodTarget": st.period_target,
        });
        j["schedule"] = serde_json::to_value(&h.schedule).unwrap_or(Value::Null);
        j["rawUnit"] = json!(h.unit);
        j["rawTarget"] = json!(h.target);
        j["start"] = json!(h.start.clone().unwrap_or_default());
        j["end"] = json!(h.end.clone().unwrap_or_default());
        j["notes"] = json!(item.body.plain_text().trim());
        j["noteToday"] = json!(h.entry(today).map(|e| e.note.clone()).unwrap_or_default());
        // History grid: whole weeks (Mon–Sun) ending with this week.
        let weeks = weeks.clamp(1, 60) as i64;
        let back = today.weekday().to_monday_one_offset() as i64 - 1 + (weeks - 1) * 7;
        let mut d = today.checked_sub(jiff::Span::new().days(back)).unwrap_or(today);
        let mut days = Vec::new();
        for _ in 0..weeks * 7 {
            let e = h.entry(d);
            days.push(json!({
                "date": d.to_string(), "state": h.state_on(d, today), "value": h.value(d),
                "note": e.map(|e| e.note.as_str()).unwrap_or(""),
            }));
            d = match d.tomorrow() { Ok(n) => n, Err(_) => break };
        }
        j["history"] = Value::Array(days);
        // Recent check-ins with notes, newest first.
        j["notesLog"] = Value::Array(
            h.log.iter().rev().filter(|(_, e)| !e.note.is_empty()).take(20).map(|(k, e)| json!({ "date": k, "note": e.note })).collect(),
        );
        json_q(&j)
    }

    pub fn create_habit(mut self: Pin<&mut Self>, title: &QString) -> QString {
        use pim_core::habits::{Goal, HabitFields, Schedule};
        let title = title.to_string();
        let title = title.trim();
        if title.is_empty() {
            self.fail("Give the habit a name.");
            return QString::default();
        }
        let mut item = Item::new(Section::Habit, title);
        let mut h = HabitFields::new(Goal::Check, Schedule::Daily, today());
        // new habits go to the end
        let last = self.vault.as_ref().and_then(|v| v.list(Section::Habit, false).ok()).unwrap_or_default().iter().filter_map(habit_of).map(|h| h.order).fold(0.0, f64::max);
        h.order = last + 1.0;
        item.fields = Fields::Habit(h);
        let id = item.id.to_string();
        if self.as_mut().with_vault(move |v| v.put(&mut item)) { q(&id) } else { QString::default() }
    }

    pub fn habit_check(self: Pin<&mut Self>, id: &QString, date: &QString, action: &QString, value: &QString) -> bool {
        let Some(id) = parse_id(id) else { return false };
        let date = date.to_string();
        let day: jiff::civil::Date = if date.trim().is_empty() { today() } else {
            match date.trim().parse() { Ok(d) => d, Err(_) => return false }
        };
        if day > today() {
            return self.fail("That day hasn't happened yet.");
        }
        let (action, value) = (action.to_string(), value.to_string());
        self.with_vault(move |v| {
            let mut item = v.get(id)?;
            let Fields::Habit(h) = &mut item.fields else { return Ok(()) };
            let num = value.trim().parse::<f64>().ok().filter(|n| n.is_finite());
            match action.as_str() {
                "toggle" => h.toggle(day),
                "add" => h.add(day, num.unwrap_or(h.step)),
                "set" => h.set_value(day, num.unwrap_or(0.0)),
                "skip" => h.set_skipped(day, true),
                "unskip" => h.set_skipped(day, false),
                "clear" => {
                    h.set_value(day, 0.0);
                    h.set_skipped(day, false);
                }
                "note" => h.set_note(day, &value),
                _ => return Ok(()),
            }
            v.put(&mut item)
        })
    }

    pub fn update_habit(self: Pin<&mut Self>, id: &QString, patch: &QString) -> bool {
        use pim_core::habits::{Goal, Schedule};
        let Some(id) = parse_id(id) else { return false };
        let Ok(p) = serde_json::from_str::<Value>(&patch.to_string()) else { return false };
        let date_or_none = |v: &Value| -> Option<Option<String>> {
            if v.is_null() { return Some(None) }
            let s = v.as_str()?.trim();
            if s.is_empty() { return Some(None) }
            s.parse::<jiff::civil::Date>().ok().map(|d| Some(d.to_string()))
        };
        self.with_vault(move |v| {
            let mut item = v.get(id)?;
            if let Some(t) = p.get("title").and_then(Value::as_str) {
                item.title = t.trim().to_string();
            }
            if let Some(n) = p.get("notes").and_then(Value::as_str) {
                item.body.blocks = n
                    .trim()
                    .lines()
                    .map(|l| Block::Paragraph { content: vec![pim_core::Span::plain(l)] })
                    .collect();
            }
            if let Some(tags) = p.get("tags").and_then(Value::as_array) {
                item.tags = tags.iter().filter_map(Value::as_str).map(|s| s.trim().trim_start_matches('#').to_string()).filter(|s| !s.is_empty()).collect();
            }
            if let Fields::Habit(h) = &mut item.fields {
                if let Some(g) = p.get("goal").and_then(|g| serde_json::from_value::<Goal>(g.clone()).ok()) {
                    if g != h.goal {
                        h.goal = g;
                        let (t, st) = match g { Goal::Check => (1.0, 1.0), Goal::Count => (h.target.max(1.0), 1.0), Goal::Minutes => (if h.target > 1.0 { h.target } else { 10.0 }, 5.0) };
                        h.target = t;
                        h.step = st;
                    }
                }
                if let Some(n) = p.get("target").and_then(Value::as_f64).filter(|n| *n > 0.0 && n.is_finite()) {
                    h.target = n;
                }
                if let Some(n) = p.get("step").and_then(Value::as_f64).filter(|n| *n > 0.0 && n.is_finite()) {
                    h.step = n;
                }
                if let Some(u) = p.get("unit").and_then(Value::as_str) {
                    h.unit = u.trim().to_string();
                }
                if let Some(s) = p.get("schedule").and_then(|s| serde_json::from_value::<Schedule>(s.clone()).ok()) {
                    h.schedule = match s {
                        Schedule::EveryNDays { n } => Schedule::EveryNDays { n: n.clamp(1, 365) },
                        Schedule::PerWeek { times } => Schedule::PerWeek { times: times.clamp(1, 7) },
                        Schedule::PerMonth { times } => Schedule::PerMonth { times: times.clamp(1, 31) },
                        Schedule::Weekdays { mut days } => {
                            days.retain(|d| (1..=7).contains(d));
                            days.sort();
                            days.dedup();
                            if days.is_empty() || days.len() == 7 { Schedule::Daily } else { Schedule::Weekdays { days } }
                        }
                        s => s,
                    };
                }
                if let Some(r) = p.get("reminders").and_then(Value::as_array) {
                    let mut times: Vec<String> = r
                        .iter()
                        .filter_map(Value::as_str)
                        .filter_map(|t| {
                            let (hh, mm) = t.trim().split_once(':')?;
                            let (hh, mm): (u8, u8) = (hh.parse().ok()?, mm.parse().ok()?);
                            (hh < 24 && mm < 60).then(|| format!("{hh:02}:{mm:02}"))
                        })
                        .collect();
                    times.sort();
                    times.dedup();
                    h.reminders = times;
                }
                if let Some(d) = p.get("start").and_then(date_or_none) {
                    h.start = d;
                }
                if let Some(d) = p.get("end").and_then(date_or_none) {
                    h.end = d;
                }
                if let Some(a) = p.get("archived").and_then(Value::as_bool) {
                    h.archived = a;
                }
                if let Some(c) = p.get("color") {
                    h.color = c.as_str().map(str::trim).filter(|c| !c.is_empty()).map(str::to_string);
                }
                if let Some(o) = p.get("order").and_then(Value::as_f64) {
                    h.order = o;
                }
            }
            v.put(&mut item)
        })
    }

    pub fn journal_overview(&self) -> QString {
        use pim_core::journal::{is_on_this_day, writing_streak};
        let Some(v) = &self.vault else { return q("{}") };
        let today = today();
        let items = v.list(Section::Journal, false).unwrap_or_default();
        let days: std::collections::BTreeSet<_> = items.iter().map(journal_day).collect();
        let (streak, best) = writing_streak(&days, today);
        let month = &today.to_string()[..7];
        json_q(&json!({
            "all": items.len(),
            "onThisDay": items.iter().filter(|i| is_on_this_day(journal_day(i), today)).count(),
            "starred": items.iter().filter(|i| journal_of(i).is_some_and(|j| j.starred)).count(),
            "thisMonth": items.iter().filter(|i| journal_day(i).to_string().starts_with(month)).count(),
            "streak": streak,
            "best": best,
            "wroteToday": days.contains(&today),
        }))
    }

    pub fn list_journal(&self, scope: &QString, query: &QString) -> QString {
        use pim_core::journal::is_on_this_day;
        let Some(v) = &self.vault else { return q("[]") };
        let (scope, query) = (scope.to_string(), query.to_string().to_lowercase());
        let today = today();
        let mut items: Vec<Item> = v
            .list(Section::Journal, false)
            .unwrap_or_default()
            .into_iter()
            .filter(|i| {
                let day = journal_day(i).to_string();
                let keep = match scope.as_str() {
                    "onthisday" => is_on_this_day(journal_day(i), today),
                    "starred" => journal_of(i).is_some_and(|j| j.starred),
                    s if s.starts_with("day:") => day == s[4..],
                    s if s.starts_with("month:") => day.starts_with(&s[6..]),
                    _ => true,
                };
                keep && (query.is_empty()
                    || i.title.to_lowercase().contains(&query)
                    || i.body.plain_text().to_lowercase().contains(&query)
                    || i.tags.iter().any(|t| t.to_lowercase().contains(&query))
                    || journal_of(i).is_some_and(|j| j.location.as_deref().unwrap_or("").to_lowercase().contains(&query)))
            })
            .collect();
        let key = |i: &Item| (journal_day(i), journal_of(i).and_then(|j| j.time.clone()).unwrap_or_default(), i.created.millis);
        items.sort_by_key(|i| std::cmp::Reverse(key(i)));
        json_q(&Value::Array(items.iter().map(|i| journal_row(i, today)).collect()))
    }

    pub fn journal_days(&self, month: &QString) -> QString {
        let Some(v) = &self.vault else { return q("{}") };
        let month = month.to_string();
        let mut out = serde_json::Map::new();
        for i in v.list(Section::Journal, false).unwrap_or_default() {
            let day = journal_day(&i).to_string();
            if !day.starts_with(&month) {
                continue;
            }
            let mood = journal_of(&i).and_then(|j| j.mood).unwrap_or(0) as u64;
            let e = out.entry(day).or_insert_with(|| json!({ "count": 0, "mood": 0 }));
            e["count"] = json!(e["count"].as_u64().unwrap_or(0) + 1);
            e["mood"] = json!(e["mood"].as_u64().unwrap_or(0).max(mood));
        }
        json_q(&Value::Object(out))
    }

    pub fn create_journal_entry(mut self: Pin<&mut Self>, date: &QString) -> QString {
        use pim_core::journal::JournalFields;
        let date = date.to_string();
        let day: jiff::civil::Date = if date.trim().is_empty() { today() } else {
            match date.trim().parse() {
                Ok(d) => d,
                Err(_) => {
                    self.fail("That isn't a date.");
                    return QString::default();
                }
            }
        };
        let mut item = Item::new(Section::Journal, "");
        let mut j = JournalFields::on(day);
        if day == today() {
            let now = jiff::ZonedDateTime::now();
            j.time = Some(format!("{:02}:{:02}", now.hour(), now.minute()));
        }
        item.fields = Fields::Journal(j);
        let id = item.id.to_string();
        if self.as_mut().with_vault(move |v| v.put(&mut item)) { q(&id) } else { QString::default() }
    }

    pub fn journal_entry(&self, id: &QString) -> QString {
        let (Some(v), Some(id)) = (&self.vault, parse_id(id)) else { return q("{}") };
        match v.get(id) {
            Ok(item) if journal_of(&item).is_some() => json_q(&journal_row(&item, today())),
            _ => q("{}"),
        }
    }

    pub fn parse_journal_date(&self, text: &QString) -> QString {
        pim_core::journal::parse_day(&text.to_string(), today()).map(|d| q(&d.to_string())).unwrap_or_default()
    }

    pub fn update_journal(self: Pin<&mut Self>, id: &QString, patch: &QString) -> bool {
        let Some(id) = parse_id(id) else { return false };
        let Ok(p) = serde_json::from_str::<Value>(&patch.to_string()) else { return false };
        let text = |v: &Value| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        self.with_vault(move |v| {
            let mut item = v.get(id)?;
            if let Some(tags) = p.get("tags").and_then(Value::as_array) {
                item.tags = tags.iter().filter_map(Value::as_str).map(|s| s.trim().trim_start_matches('#').to_string()).filter(|s| !s.is_empty()).collect();
            }
            if let Fields::Journal(j) = &mut item.fields {
                if let Some(d) = p.get("date").and_then(Value::as_str) {
                    match d.trim().parse::<jiff::civil::Date>() {
                        Ok(d) => j.date = d.to_string(),
                        Err(_) => return Err(pim_core::Error::BadFile("That isn't a date.".into())),
                    }
                }
                if let Some(t) = p.get("time") {
                    j.time = match text(t) {
                        None => None,
                        Some(t) => {
                            let ok = t.split_once(':').and_then(|(h, m)| Some((h.parse::<u8>().ok()?, m.parse::<u8>().ok()?)));
                            match ok {
                                Some((h, m)) if h < 24 && m < 60 => Some(format!("{h:02}:{m:02}")),
                                _ => return Err(pim_core::Error::BadFile("Use a 24-hour time like 08:30 or 21:15.".into())),
                            }
                        }
                    };
                }
                if let Some(m) = p.get("mood").and_then(Value::as_u64) {
                    j.set_mood(m.min(255) as u8);
                }
                if let Some(l) = p.get("location") {
                    j.location = text(l);
                }
                if let Some(w) = p.get("weather") {
                    j.weather = text(w);
                }
                if let Some(s) = p.get("starred").and_then(Value::as_bool) {
                    j.starred = s;
                }
            }
            v.put(&mut item)
        })
    }

    fn with_vault(mut self: Pin<&mut Self>, f: impl FnOnce(&mut Vault) -> pim_core::Result<()>) -> bool {
        let res = match self.as_mut().rust_mut().vault.as_mut() {
            Some(v) => f(v),
            None => return false,
        };
        match res {
            Ok(()) => {
                self.bump();
                true
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn delete_item(self: Pin<&mut Self>, id: &QString) -> bool {
        let Some(id) = parse_id(id) else { return false };
        self.with_vault(|v| v.delete(id))
    }

    pub fn restore_item(self: Pin<&mut Self>, id: &QString) -> bool {
        let Some(id) = parse_id(id) else { return false };
        self.with_vault(|v| v.restore(id))
    }

    pub fn purge_item(self: Pin<&mut Self>, id: &QString) -> bool {
        let Some(id) = parse_id(id) else { return false };
        self.with_vault(|v| v.purge(id))
    }

    pub fn empty_trash(self: Pin<&mut Self>) -> bool {
        self.with_vault(|v| {
            for item in v.trash()? {
                v.purge(item.id)?;
            }
            Ok(())
        })
    }

    pub fn backlinks(&self, id: &QString) -> QString {
        let (Some(v), Some(id)) = (&self.vault, parse_id(id)) else { return q("[]") };
        json_q(&Value::Array(v.backlinks(id).unwrap_or_default().iter().map(summary).collect()))
    }

    pub fn link_candidates(&self, query: &QString, exclude_id: &QString) -> QString {
        let Some(v) = &self.vault else { return q("[]") };
        let exclude = parse_id(exclude_id);
        let items = v.search(&query.to_string(), None).unwrap_or_default();
        let list: Vec<Value> = items
            .iter()
            .filter(|i| Some(i.id) != exclude)
            .take(30)
            .map(|i| {
                let mut s = summary(i);
                s["link"] = Value::String(i.link());
                s
            })
            .collect();
        json_q(&Value::Array(list))
    }

    pub fn export_file_name(&self, section: &QString, format: &QString) -> QString {
        let fmt = Format::parse(&format.to_string()).unwrap_or(Format::Backup);
        q(&export::default_file_name(Section::parse(&section.to_string()), fmt))
    }

    pub fn export_to(self: Pin<&mut Self>, section: &QString, format: &QString, path: &QString, password: &QString) -> QString {
        let password = zeroize::Zeroizing::new(password.to_string());
        let Some(fmt) = Format::parse(&format.to_string()) else {
            self.fail("Unknown export format.");
            return QString::default();
        };
        let sec_s = section.to_string();
        let sec = Section::parse(&sec_s);
        if sec.is_none() && !sec_s.is_empty() {
            self.fail("Unknown section.");
            return QString::default();
        }
        let mut dest = PathBuf::from(path.to_string());
        let mut name = dest.file_name().unwrap_or_default().to_string_lossy().to_string();
        if let Some(n) = name.strip_suffix(".age") {
            name = n.to_string();
        }
        if !name.ends_with(&format!(".{}", fmt.extension())) {
            name.push_str(&format!(".{}", fmt.extension()));
        }
        if !password.is_empty() {
            name.push_str(".age");
        }
        dest.set_file_name(name);
        let Some(v) = self.vault.as_ref() else {
            self.fail("Locked.");
            return QString::default();
        };
        let res = if password.is_empty() {
            export::export(v, sec, fmt, &dest)
        } else {
            export::export_encrypted(v, sec, fmt, &dest, &password)
        };
        match res {
            Ok(s) => {
                let noun = match (sec, s.items) {
                    (Some(Section::Note), 1) => "note".to_string(),
                    (Some(Section::Memo), 1) => "memo".to_string(),
                    (Some(x), _) => x.display_name().to_lowercase(),
                    (None, 1) => "item".to_string(),
                    (None, _) => "items".to_string(),
                };
                let mut msg = format!("Exported {} {noun}", s.items);
                if s.attachments > 0 {
                    msg.push_str(&format!(
                        " and {} attachment{}",
                        s.attachments,
                        if s.attachments == 1 { "" } else { "s" }
                    ));
                }
                msg.push_str(&format!(" to {}.", dest.display()));
                if !password.is_empty() {
                    msg.push_str(" It is encrypted with your password.");
                }
                if s.missing > 0 {
                    msg.push_str(&format!(
                        " {} attachment{} could not be read and {} left out.",
                        s.missing,
                        if s.missing == 1 { "" } else { "s" },
                        if s.missing == 1 { "was" } else { "were" }
                    ));
                }
                q(&msg)
            }
            Err(e) => {
                self.fail(format!("Export failed: {e}"));
                QString::default()
            }
        }
    }

    pub fn import_from(mut self: Pin<&mut Self>, kind: &QString, path: &QString, password: &QString) -> QString {
        let password = zeroize::Zeroizing::new(password.to_string());
        let Some(k) = import::Kind::parse(&kind.to_string()) else {
            self.fail("Unknown import type.");
            return QString::default();
        };
        let path = PathBuf::from(path.to_string());
        let res = match self.as_mut().rust_mut().vault.as_mut() {
            Some(v) => import::import_with_password(v, k, &path, (!password.is_empty()).then_some(password.as_str())),
            None => {
                self.fail("Locked.");
                return QString::default();
            }
        };
        match res {
            Ok(s) => {
                self.as_mut().bump();
                q(&import_message(k, &s))
            }
            Err(pim_core::error::Error::NeedsPassword) => {
                self.fail("needs-password");
                QString::default()
            }
            Err(pim_core::error::Error::Decrypt) => {
                self.fail("Wrong password for this file.");
                QString::default()
            }
            Err(e) => {
                self.fail(format!("Import failed: {e}"));
                QString::default()
            }
        }
    }

    pub fn add_image(mut self: Pin<&mut Self>, file_url: &QString) -> QString {
        let url = file_url.to_string();
        let path = PathBuf::from(url.strip_prefix("file://").unwrap_or(&url));
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                self.fail(format!("Could not read {}: {e}", path.display()));
                return QString::default();
            }
        };
        let res = match self.as_mut().rust_mut().vault.as_mut() {
            Some(v) => v.put_blob(&bytes).map(|b| (b, image_cache(v), image_prefix(v))),
            None => return QString::default(),
        };
        match res {
            Ok((blob, cache, prefix)) => {
                let _ = ensure_private_dir(&cache);
                let _ = std::fs::write(cache.join(&blob.0), &bytes);
                q(&format!("{prefix}{}", blob.0))
            }
            Err(e) => {
                self.fail(e);
                QString::default()
            }
        }
    }
}
