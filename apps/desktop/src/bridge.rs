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
        type Backend = super::BackendRust;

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
    vault: Option<Vault>,
    dir: PathBuf,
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
        _ => ("note", "notes"),
    };
    let mut msg = format!("Imported {}", plural(s.imported, one, many));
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

fn q(s: &str) -> QString {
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
    use pim_core::tasks::Freq;
    let unit = |one: &str, many: &str| if r.interval == 1 { one.to_string() } else { format!("every {} {many}", r.interval) };
    let mut s = match r.freq {
        Freq::Daily => unit("daily", "days"),
        Freq::Weekly if !r.weekdays.is_empty() => {
            const N: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
            let days = if r.weekdays == [1, 2, 3, 4, 5] {
                "weekdays".to_string()
            } else {
                r.weekdays.iter().filter_map(|d| N.get((*d as usize).wrapping_sub(1))).copied().collect::<Vec<_>>().join(", ")
            };
            if r.interval == 1 { format!("every {days}") } else { format!("every {} weeks on {days}", r.interval) }
        }
        Freq::Weekly => unit("weekly", "weeks"),
        Freq::Monthly => unit("monthly", "months"),
        Freq::Yearly => unit("yearly", "years"),
    };
    if r.from_completion {
        s.push_str(" after done");
    }
    if let Some(u) = &r.until {
        s.push_str(&format!(" until {u}"));
    }
    s
}

fn is_pinned(item: &Item) -> bool {
    matches!(&item.fields, Fields::Note { pinned: true, .. } | Fields::Memo { pinned: true, .. })
}

fn json_q(v: &Value) -> QString {
    q(&v.to_string())
}

impl qobject::Backend {
    fn fail(mut self: Pin<&mut Self>, msg: impl std::fmt::Display) -> bool {
        self.as_mut().set_last_error(q(&msg.to_string()));
        false
    }

    fn bump(mut self: Pin<&mut Self>) {
        let r = *self.revision() + 1;
        self.as_mut().set_revision(r);
    }

    fn opened(mut self: Pin<&mut Self>, v: Vault) {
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
            Some(v) => v.change_password(&new),
            None => return self.fail("Locked."),
        };
        match res {
            Ok(()) => true,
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
