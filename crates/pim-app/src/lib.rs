//! pim's app logic, shared by every front end.
//!
//! The desktop (Qt) and Android (Kotlin, through `pim-ffi`) call the same
//! [`App`]: plain strings in, JSON strings out, user-facing error messages.
//! A front end only draws what it gets and sends back what the user did, so
//! both behave the same way.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::path::{Path, PathBuf};

use pim_core::export::{self, Format};
use pim_core::html::{self, HtmlOptions};
use pim_core::import;
use pim_core::model::{Block, Fields, Span};
use pim_core::{Hlc, Item, Section, Vault};
use serde_json::{json, Value};
use uuid::Uuid;

pub mod about;
mod blocks;
#[cfg(feature = "clipper")]
pub mod clipper;
mod dates;
pub mod files;
pub mod recovery;
pub mod reminders;
mod shared;
pub mod sync;
mod move_to;
mod to_journal;

/// A message for the user.
pub type Res<T> = Result<T, String>;

pub(crate) fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub(crate) fn parse_id(id: &str) -> Option<Uuid> {
    Uuid::parse_str(id.trim()).ok()
}

// How this device shows times and weeks. For the whole program: texts are
// made in many places, some without an App at hand.
static CLOCK24: AtomicBool = AtomicBool::new(false);
static FIRST_DAY: AtomicU8 = AtomicU8::new(0);

/// `first_day`: of the week, 0 = Sunday … 6 = Saturday.
pub fn set_display(clock24: bool, first_day: u8) {
    CLOCK24.store(clock24, Ordering::Relaxed);
    FIRST_DAY.store(first_day % 7, Ordering::Relaxed);
}

fn clock_as(t: jiff::civil::Time, clock24: bool) -> String {
    jiff::civil::date(2000, 1, 1).to_datetime(t).strftime(if clock24 { "%H:%M" } else { "%-I:%M %p" }).to_string()
}

/// "5:00 PM" or "17:00", as set.
pub(crate) fn clock(t: jiff::civil::Time) -> String {
    clock_as(t, CLOCK24.load(Ordering::Relaxed))
}

/// What was typed as "HH:MM"; "" if it isn't a time.
pub fn parse_time(text: &str) -> String {
    pim_core::dates::parse_time(text).map(|t| t.strftime("%H:%M").to_string()).unwrap_or_default()
}

fn tags_of(p: &Value) -> Option<Vec<String>> {
    p.get("tags").and_then(Value::as_array).map(|tags| {
        tags.iter().filter_map(Value::as_str).map(|s| s.trim().trim_start_matches('#').to_string()).filter(|s| !s.is_empty()).collect()
    })
}

pub fn ensure_private_dir(p: &Path) -> std::io::Result<()> {
    pim_core::disk::create_dir_all(p)?;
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

/// Removes the decrypted pictures of the vault in `dir`. Only this vault's:
/// another copy of the app may have a different one open.
pub fn clear_pictures(dir: &Path, cache_base: &Path) {
    if let Some(id) = pim_core::disk::read(dir.join("vault.json")).ok().and_then(|b| Vault::header_vault_id(&b).ok()) {
        let _ = pim_core::disk::remove_dir_all(cache_base.join("pim").join(id.to_string()));
    }
}

/// One open (or not yet open) vault and what the screens ask of it.
pub struct App {
    dir: PathBuf,
    /// Where decrypted images go while unlocked (a RAM folder on the desktop,
    /// the app's private cache on Android); wiped on lock.
    cache_base: PathBuf,
    pub(crate) vault: Option<Vault>,
    /// The last notes moved to the journal, to undo it. Gone on lock.
    moved: Vec<to_journal::Moved>,
    /// Items moved elsewhere, as they were. Gone on lock.
    moved_items: std::collections::HashMap<Uuid, move_to::Before>,
}

impl App {
    pub fn new(dir: impl Into<PathBuf>, cache_base: impl Into<PathBuf>) -> App {
        let app = App { dir: dir.into(), cache_base: cache_base.into(), vault: None, moved: Vec::new(), moved_items: Default::default() };
        clear_pictures(&app.dir, &app.cache_base); // left by a crash
        app
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn vault_exists(&self) -> bool {
        pim_core::disk::exists(&self.dir.join("vault.json"))
    }

    pub fn is_unlocked(&self) -> bool {
        self.vault.is_some()
    }

    pub fn vault(&self) -> Option<&Vault> {
        self.vault.as_ref()
    }

    pub fn vault_mut(&mut self) -> Option<&mut Vault> {
        self.vault.as_mut()
    }

    fn v(&self) -> Res<&Vault> {
        self.vault.as_ref().ok_or_else(|| "Locked.".to_string())
    }

    fn vm(&mut self) -> Res<&mut Vault> {
        self.vault.as_mut().ok_or_else(|| "Locked.".to_string())
    }

    /// Runs a change on the vault, turning errors into messages.
    fn change<T>(&mut self, f: impl FnOnce(&mut Vault) -> pim_core::Result<T>) -> Res<T> {
        f(self.vm()?).map_err(err)
    }

    // ── open / close ──

    /// Makes `v` the open vault (after create, unlock, security key or join).
    pub fn set_vault(&mut self, v: Vault) {
        let _ = ensure_private_dir(&self.image_cache_of(&v));
        self.vault = Some(v);
    }

    pub fn create_vault(&mut self, password: &str) -> Res<()> {
        let v = Vault::create(&self.dir, password).map_err(err)?;
        self.set_vault(v);
        Ok(())
    }

    pub fn unlock(&mut self, password: &str) -> Res<()> {
        match Vault::open(&self.dir, password) {
            Ok(v) => {
                self.set_vault(v);
                Ok(())
            }
            Err(pim_core::Error::Decrypt) => Err("Wrong password.".into()),
            Err(e) => Err(err(e)),
        }
    }

    /// True if `password` opens this vault (the open vault stays as it is).
    pub fn check_password(&self, password: &str) -> bool {
        Vault::open(&self.dir, password).is_ok()
    }

    pub fn lock(&mut self) {
        self.moved.clear();
        self.moved_items.clear();
        if let Some(v) = self.vault.take() {
            let _ = pim_core::disk::remove_dir_all(self.image_cache_of(&v));
        }
    }

    /// Before a password change: Err says what's wrong.
    pub fn check_password_change(&self, current: &str, new_password: &str) -> Res<()> {
        self.v()?;
        pim_core::password::check_new(new_password).map_err(err)?;
        if !self.check_password(current) {
            return Err("The current password is wrong.".into());
        }
        Ok(())
    }

    /// New password and master key. Waits for the server if the vault syncs
    /// (a front end can do that part in the background: [`sync::change_password`]).
    pub fn change_password(&mut self, current: &str, new_password: &str) -> Res<()> {
        self.check_password_change(current, new_password)?;
        if !self.sync_configured() {
            return self.change(|v| v.change_password(new_password));
        }
        let s = sync::change_password(&mut self.background_handle()?, new_password)?;
        self.apply_switch(&s)
    }

    /// The sync target uses a new master key: this vault follows. No
    /// background handle may be open.
    pub fn apply_switch(&mut self, s: &sync::Switch) -> Res<()> {
        s.apply(self.vm()?).map_err(|e| e.to_string())
    }

    // ── sync (rounds run elsewhere: see `sync`) ──

    pub fn sync_info(&self) -> String {
        self.vault.as_ref().map(sync::info).unwrap_or_else(|| "{}".into())
    }

    pub fn sync_configured(&self) -> bool {
        self.vault.as_ref().is_some_and(sync::configured)
    }

    pub fn sync_has_pending(&self) -> bool {
        self.vault.as_ref().is_some_and(sync::has_pending)
    }

    /// A second handle on the open vault for a background thread.
    pub fn background_handle(&self) -> Res<Vault> {
        self.v()?.reopen().map_err(err)
    }

    pub fn sync_disable(&self) {
        if let Some(v) = &self.vault {
            sync::disable(v);
        }
    }

    // ── images ──

    fn image_cache_of(&self, v: &Vault) -> PathBuf {
        self.cache_base.join("pim").join(v.vault_id().to_string())
    }

    pub fn image_cache(&self) -> Option<PathBuf> {
        self.vault.as_ref().map(|v| self.image_cache_of(v))
    }

    /// `file://…/` that image sources in item HTML start with.
    pub fn image_prefix(&self) -> String {
        self.image_cache().map(|p| format!("file://{}/", p.display())).unwrap_or_default()
    }

    /// Decrypts an item's images into the cache so the editor can show them.
    pub(crate) fn cache_images(&self, item: &Item) {
        let (Some(v), Some(cache)) = (&self.vault, self.image_cache()) else { return };
        if ensure_private_dir(&cache).is_err() {
            return; // never where others could read them
        }
        for b in &item.body.blocks {
            if let Block::Image { blob, .. } = b {
                let path = cache.join(&blob.0);
                if !pim_core::disk::exists(&path) {
                    if let Ok(bytes) = v.get_blob(blob) {
                        let _ = pim_core::store::write_private(&path, &bytes);
                    }
                }
            }
        }
    }

    /// Stores an image file encrypted; returns its source for item HTML.
    pub fn add_image(&mut self, path: &str) -> Res<String> {
        let path = PathBuf::from(path.strip_prefix("file://").unwrap_or(path));
        let bytes = files::read_to_add(&path)?;
        let blob = self.change(|v| v.put_blob(&bytes))?;
        if let Some(cache) = self.image_cache() {
            if ensure_private_dir(&cache).is_ok() {
                let _ = pim_core::store::write_private(&cache.join(&blob.0), &bytes);
            }
        }
        Ok(format!("{}{}", self.image_prefix(), blob.0))
    }

    // ── notes and memos ──

    /// JSON array of item summaries; memos: archived or not.
    pub fn list_items(&self, section: &str, query: &str, archived: bool) -> String {
        let (Some(v), Some(sec)) = (&self.vault, Section::parse(section)) else { return "[]".into() };
        let items = v.search(query, Some(sec)).unwrap_or_default();
        let mut list: Vec<&Item> = items
            .iter()
            .filter(|i| match &i.fields {
                Fields::Memo { archived: a, .. } => *a == archived,
                _ => !archived,
            })
            .collect();
        // pinned first, then newest
        list.sort_by(|a, b| is_pinned(b).cmp(&is_pinned(a)).then(b.updated.cmp(&a.updated)));
        Value::Array(list.into_iter().map(summary).collect()).to_string()
    }

    /// Notes in a folder. "*" = all notes, "" = not in a folder, else that
    /// folder (and, while searching, its subfolders).
    pub fn list_notes(&self, folder: &str, query: &str) -> String {
        let Some(v) = &self.vault else { return "[]".into() };
        let items = v.search(query, Some(Section::Note)).unwrap_or_default();
        let searching = !query.trim().is_empty();
        let mut list: Vec<&Item> = items
            .iter()
            .filter(|i| {
                let Fields::Note { folder: f, .. } = &i.fields else { return false };
                match folder {
                    "*" => true,
                    "" => f.is_empty(),
                    want if searching => pim_core::folders::is_within(f, want),
                    want => f == want,
                }
            })
            .collect();
        list.sort_by(|a, b| is_pinned(b).cmp(&is_pinned(a)).then(b.updated.cmp(&a.updated)));
        Value::Array(list.into_iter().map(summary).collect()).to_string()
    }

    pub fn notes_total(&self) -> usize {
        self.vault.as_ref().and_then(|v| v.list(Section::Note, false).ok()).map_or(0, |l| l.len())
    }

    /// JSON [{path,name,depth,count,hasChildren}] in tree order.
    pub fn note_folders(&self) -> String {
        let Some(v) = &self.vault else { return "[]".into() };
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
        Value::Array(rows).to_string()
    }

    /// JSON {"main folder": color number below `palette`}.
    pub fn folder_colors(&self, palette: usize) -> String {
        json!(self.vault.as_ref().and_then(|v| v.folder_colors(palette).ok()).unwrap_or_default()).to_string()
    }

    pub fn set_folder_color(&mut self, name: &str, color: usize) -> Res<()> {
        self.change(|v| v.set_folder_color(name, color))
    }

    pub fn add_folder(&mut self, path: &str) -> Res<String> {
        self.change(|v| v.add_folder(path))
    }

    pub fn rename_folder(&mut self, from: &str, to: &str) -> Res<String> {
        self.change(|v| v.rename_folder(from, to))
    }

    pub fn delete_folder(&mut self, path: &str) -> Res<()> {
        self.change(|v| v.delete_folder(path))
    }

    pub fn set_folder(&mut self, id: &str, path: &str) -> Res<()> {
        let id = parse_id(id).ok_or("Bad id.")?;
        let path = pim_core::folders::clean(path);
        self.change(|v| {
            let mut item = v.get(id)?;
            match &mut item.fields {
                Fields::Note { folder, .. } => {
                    *folder = path;
                    v.put(&mut item)
                }
                _ => Ok(()),
            }
        })
    }

    /// Returns the new item's id.
    pub fn create_item(&mut self, section: &str, title: &str) -> Res<String> {
        let sec = Section::parse(section).ok_or("Unknown section.")?;
        let mut item = Item::new(sec, title);
        self.change(|v| v.put(&mut item))?;
        Ok(item.id.to_string())
    }

    /// A memo typed into the quick box, saved without opening it. The first
    /// line is its title and the rest its text. A first line too long for a
    /// title (cards show two lines of it) stays in the text with the rest.
    pub fn capture_memo(&mut self, typed: &str) -> Res<String> {
        const TITLE_MAX: usize = 80;
        let typed = typed.trim();
        if typed.is_empty() {
            return Err("Nothing to save.".into());
        }
        let (first, rest) = typed.split_once('\n').unwrap_or((typed, ""));
        let (title, text) = if first.trim().chars().count() <= TITLE_MAX { (first.trim(), rest.trim()) } else { ("", typed) };
        let mut item = Item::new(Section::Memo, title);
        item.body.blocks = text.lines().map(|l| Block::Paragraph { content: vec![Span::plain(l.trim_end())] }).collect();
        self.change(|v| v.put(&mut item))?;
        Ok(item.id.to_string())
    }

    /// The item's summary plus `html` (images decrypted into the cache).
    pub fn load_item(&self, id: &str) -> String {
        let (Some(v), Some(id)) = (&self.vault, parse_id(id)) else { return "{}".into() };
        let Ok(item) = v.get(id) else { return "{}".into() };
        self.cache_images(&item);
        let prefix = self.image_prefix();
        let opts = HtmlOptions { image_prefix: &prefix, file_mark: true, ..Default::default() };
        let mut s = summary(&item);
        s["html"] = Value::String(html::to_html(&item.body, &opts));
        s.to_string()
    }

    /// Saves title and body (as HTML from the editor). Ok(false): nothing changed.
    pub fn save_item(&mut self, id: &str, title: &str, html_in: &str, default_font: &str) -> Res<bool> {
        let id = parse_id(id).ok_or("Bad id.")?;
        let prefix = self.image_prefix();
        self.change(|v| {
            let opts = HtmlOptions { image_prefix: &prefix, ..Default::default() };
            let mut item = v.get(id)?;
            let body = html::from_html(html_in, &opts, (!default_font.is_empty()).then_some(default_font));
            if body == item.body && title == item.title {
                return Ok(false); // nothing changed; don't bump the clock
            }
            item.body = body;
            item.title = title.to_string();
            v.put(&mut item).map(|()| true)
        })
    }

    /// pinned / favorite (notes), archived / color (memos).
    pub fn set_flag(&mut self, id: &str, key: &str, value: &str) -> Res<()> {
        let id = parse_id(id).ok_or("Bad id.")?;
        let on = value == "true";
        self.change(|v| {
            let mut item = v.get(id)?;
            match (&mut item.fields, key) {
                (Fields::Note { pinned, .. } | Fields::Memo { pinned, .. }, "pinned") => *pinned = on,
                (Fields::Note { favorite, .. }, "favorite") => *favorite = on,
                (Fields::Memo { archived, .. }, "archived") => *archived = on,
                (Fields::Memo { color, .. }, "color") => *color = (!value.is_empty()).then(|| value.to_string()),
                _ => return Err(pim_core::Error::BadFile(format!("can't set {key} here"))),
            }
            v.put(&mut item)
        })
    }

    // ── to-dos ──

    /// JSON {views:{inbox,today,next7,all,completed}, lists:[{name,count}]}
    pub fn task_overview(&self) -> String {
        use pim_core::tasks::View;
        let Some(v) = &self.vault else { return "{}".into() };
        let items = v.list(Section::Task, false).unwrap_or_default();
        let today = today();
        let shopping = v.shopping_lists().unwrap_or_default();
        let count = |view: View| {
            items.iter().filter(|i| matches!(&i.fields, Fields::Task(t) if t.parent.is_none() && in_view(view, t, today, &shopping))).count()
        };
        let lists: Vec<Value> =
            v.task_lists().unwrap_or_default().into_iter().map(|(name, count)| json!({ "shopping": shopping.contains(&name), "name": name, "count": count })).collect();
        json!({
            "views": {
                "inbox": count(View::Inbox), "today": count(View::Today), "next7": count(View::Next7),
                "all": count(View::All), "completed": count(View::Completed),
            },
            "lists": lists,
        })
        .to_string()
    }

    /// scope: "view:today|inbox|next7|all|completed" or "list:<name>".
    /// JSON array of top-level tasks, each with its subtasks (any depth) in
    /// "subtaskItems" and "collapsed" when they are folded away.
    ///
    /// Shopping lists are lists that keep their ticked items, below the open
    /// ones, until [`App::clear_ticked`]. Those items stay out of All and
    /// Completed (a search there still finds them).
    pub fn list_tasks(&self, scope: &str, query: &str) -> String {
        use pim_core::tasks::{sort_key, View};
        let Some(v) = &self.vault else { return "[]".into() };
        let all = v.list(Section::Task, false).unwrap_or_default();
        let matches: std::collections::HashSet<Uuid> = if query.trim().is_empty() {
            all.iter().map(|i| i.id).collect()
        } else {
            let mut found: std::collections::HashSet<Uuid> = v.search(query, Some(Section::Task)).unwrap_or_default().iter().map(|i| i.id).collect();
            // a subtask shows under its task, so that one has to be there
            let parents: std::collections::HashMap<Uuid, Uuid> =
                all.iter().filter_map(|i| if let Fields::Task(t) = &i.fields { t.parent.map(|p| (i.id, p)) } else { None }).collect();
            for id in found.clone() {
                let mut at = id;
                while let Some(p) = parents.get(&at) {
                    if !found.insert(*p) {
                        break;
                    }
                    at = *p;
                }
            }
            found
        };
        let today = today();
        let shopping = v.shopping_lists().unwrap_or_default();
        let shop = scope.strip_prefix("list:").is_some_and(|n| shopping.contains(n));
        // searching: look everywhere
        let hidden = if query.trim().is_empty() { shopping } else { Default::default() };
        let mut list: Vec<&Item> = all
            .iter()
            .filter(|i| matches.contains(&i.id))
            .filter(|i| {
                let Fields::Task(t) = &i.fields else { return false };
                if t.parent.is_some() {
                    return false;
                }
                if let Some(name) = scope.strip_prefix("list:") {
                    t.list == name && (shop || t.is_open())
                } else {
                    in_view(View::parse(scope.strip_prefix("view:").unwrap_or(scope)).unwrap_or(View::All), t, today, &hidden)
                }
            })
            .collect();
        if shop {
            // open ones as they were added, then the last ticked first
            list.sort_by_key(|i| match &i.fields {
                Fields::Task(t) if !t.is_open() => (true, u64::MAX - t.done_ms.unwrap_or(0), i.id),
                // ids are made in order, for two added at the same moment
                _ => (false, i.created.millis, i.id),
            });
        } else if scope == "view:completed" {
            list.sort_by_key(|i| std::cmp::Reverse(match &i.fields { Fields::Task(t) => t.done_ms.unwrap_or(0), _ => 0 }));
        } else {
            list.sort_by(|a, b| match (&a.fields, &b.fields) {
                (Fields::Task(x), Fields::Task(y)) => sort_key(x).cmp(&sort_key(y)).then(b.created.cmp(&a.created)),
                _ => std::cmp::Ordering::Equal,
            });
        }
        let collapsed = v.collapsed_tasks().unwrap_or_default();
        let mut out: Vec<Value> = list.iter().map(|i| task_tree(i, &all, &collapsed, today)).collect();
        if scope == "view:today" {
            // Repeating ones ticked today stay until midnight, crossed out.
            for i in all.iter().filter(|i| matches.contains(&i.id) && !list.iter().any(|x| x.id == i.id)) {
                let Fields::Task(t) = &i.fields else { continue };
                if t.parent.is_none() && t.ticked_on(today) {
                    let mut j = task_json(i, &all, today);
                    j["done"] = json!(true);
                    j["dueText"] = json!(format!("Next: {}", j["dueText"].as_str().unwrap_or("")));
                    j["subtaskItems"] = json!([]);
                    j["subtasks"] = json!(0);
                    j["collapsed"] = json!(false);
                    out.push(j);
                }
            }
        }
        Value::Array(out).to_string()
    }

    /// Folds a task's subtasks away in lists, or shows them again.
    pub fn set_task_collapsed(&mut self, id: &str, collapsed: bool) -> Res<()> {
        let id = parse_id(id).ok_or("Bad id.")?;
        self.change(|v| v.set_task_collapsed(id, collapsed))
    }

    /// Parses a quick-add line; the scope fills in a list (or today's date
    /// in Today, or a picked day "date:YYYY-MM-DD"). Returns the new id.
    pub fn quick_add_task(&mut self, line: &str, scope: &str) -> Res<String> {
        use pim_core::tasks::{parse_quick_add, Due};
        let today = today();
        let q_ = parse_quick_add(line, today);
        let shopping = self.vault.as_ref().and_then(|v| v.shopping_lists().ok()).unwrap_or_default();
        if let Some(name) = scope.strip_prefix("list:").filter(|n| shopping.contains(*n)) {
            return self.add_to_shopping(name, line);
        }
        if let Some(name) = q_.list.as_ref().filter(|n| shopping.contains(*n)) {
            let item = line.replacen(&format!("~\"{name}\""), "", 1).replacen(&format!("~{name}"), "", 1);
            return self.add_to_shopping(name, &item);
        }
        if q_.title.trim().is_empty() {
            return Err("Type what the task is.".into());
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
            remind_at_new_time(t, false);
        }
        self.change(|v| v.put(&mut item))?;
        Ok(item.id.to_string())
    }

    /// Exactly as typed: "Sun dried tomatoes" has no due date. Something
    /// already on the list isn't added twice; if ticked, it's put back.
    fn add_to_shopping(&mut self, list: &str, text: &str) -> Res<String> {
        let title = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() {
            return Err("Type what to buy.".into());
        }
        self.change(|v| {
            let same = v.list(Section::Task, false)?.into_iter().find(|i| {
                matches!(&i.fields, Fields::Task(t) if t.list == list && t.parent.is_none()) && i.title.to_lowercase() == title.to_lowercase()
            });
            let mut item = same.unwrap_or_else(|| Item::new(Section::Task, &title));
            let id = item.id.to_string();
            let Fields::Task(t) = &mut item.fields else { return Ok(id) };
            if t.list == list && t.is_open() {
                return Ok(id);
            }
            t.list = list.to_string();
            t.reopen();
            v.put(&mut item).map(|()| id)
        })
    }

    pub fn set_shopping_list(&mut self, name: &str, on: bool) -> Res<()> {
        self.change(|v| v.set_shopping_list(name, on))
    }

    /// Moves a shopping list's ticked items to the trash; returns how many.
    pub fn clear_ticked(&mut self, list: &str) -> Res<usize> {
        self.change(|v| {
            if !v.shopping_lists()?.contains(list) {
                return Ok(0);
            }
            let ticked: Vec<Uuid> = v
                .list(Section::Task, false)?
                .into_iter()
                .filter(|i| matches!(&i.fields, Fields::Task(t) if t.list == list && t.parent.is_none() && !t.is_open()))
                .map(|i| i.id)
                .collect();
            for id in &ticked {
                v.delete(*id)?;
            }
            Ok(ticked.len())
        })
    }

    /// Ticks a task (repeating ones move to their next date) or reopens it.
    /// Returns a message to show, e.g. "Next: Sun, Dec 27" (or "").
    pub fn set_task_done(&mut self, id: &str, done: bool) -> Res<String> {
        use pim_core::tasks::Completed;
        let id = parse_id(id).ok_or("Bad id.")?;
        let today = today();
        self.change(|v| {
            let mut msg = String::new();
            let mut item = v.get(id)?;
            if let Fields::Task(t) = &mut item.fields {
                if done {
                    if let Completed::Rescheduled(d) = t.complete(Hlc::now_millis(), jiff::ZonedDateTime::now().datetime()) {
                        msg = format!("Next: {}", due_text(&d, today));
                    }
                } else {
                    t.reopen();
                }
            }
            v.put(&mut item).map(|()| msg)
        })
    }

    /// JSON: the task's fields + subtasks + repeat/reminder text.
    pub fn task_detail(&self, id: &str) -> String {
        let (Some(v), Some(id)) = (&self.vault, parse_id(id)) else { return "{}".into() };
        let Ok(item) = v.get(id) else { return "{}".into() };
        let all = v.list(Section::Task, false).unwrap_or_default();
        let today = today();
        let mut j = task_json(&item, &all, today);
        j["subtaskItems"] = Value::Array(subtasks_of(item.id, &all).into_iter().map(|s| task_json(s, &all, today)).collect());
        if let Fields::Task(t) = &item.fields {
            if let Some(p) = t.parent.and_then(|p| all.iter().find(|x| x.id == p)) {
                j["parentId"] = json!(p.id.to_string());
                j["parentTitle"] = json!(p.title);
            }
            j["repeatRule"] = serde_json::to_value(&t.repeat).unwrap_or(Value::Null);
            j["historyCount"] = json!(t.history.len());
        }
        j.to_string()
    }

    /// patch: JSON with any of title, list, priority, due (null or
    /// {date,time}), repeat (null or rule), reminders, status, tags.
    pub fn update_task(&mut self, id: &str, patch: &str) -> Res<()> {
        use pim_core::tasks::{Due, Repeat, Status};
        let id = parse_id(id).ok_or("Bad id.")?;
        let p: Value = serde_json::from_str(patch).map_err(err)?;
        self.change(|v| {
            let mut item = v.get(id)?;
            if let Some(t) = p.get("title").and_then(Value::as_str) {
                item.title = t.trim().to_string();
            }
            if let Some(tags) = tags_of(&p) {
                item.tags = tags;
            }
            if let Fields::Task(t) = &mut item.fields {
                if let Some(l) = p.get("list").and_then(Value::as_str) {
                    t.list = l.trim().to_string();
                }
                if let Some(n) = p.get("priority").and_then(Value::as_u64) {
                    t.priority = n.min(3) as u8;
                }
                if let Some(d) = p.get("due") {
                    let had_time = has_time(t);
                    t.ticked = None; // a new date: nothing to take back
                    t.due = serde_json::from_value::<Option<Due>>(d.clone()).ok().flatten().filter(|d| d.date().is_some());
                    remind_at_new_time(t, had_time);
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

    /// Calendar: JSON {"YYYY-MM-DD": [{id,title,priority,done,time,repeat}]}
    /// for open top-level tasks due between from and to (inclusive).
    pub fn tasks_calendar(&self, from: &str, to: &str) -> String {
        use jiff::civil::Date;
        let Some(v) = &self.vault else { return "{}".into() };
        let (Ok(from), Ok(to)) = (from.parse::<Date>(), to.parse::<Date>()) else { return "{}".into() };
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
            // Later dates of an open repeating task.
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
        serde_json::to_value(days).unwrap_or_default().to_string()
    }

    /// Reminders that went off in (since_ms, now_ms]: JSON [{id,title,body,at}],
    /// oldest first; `at` is when it was due (ms). Habit reminders have id "habit:<id>".
    pub fn due_reminders(&self, since_ms: i64, now_ms: i64) -> String {
        let Some(v) = &self.vault else { return "[]".into() };
        let (since, now) = (since_ms, now_ms);
        let today = today();
        let mut out: Vec<(i64, Value)> = Vec::new();
        for item in v.list(Section::Task, false).unwrap_or_default() {
            let Fields::Task(t) = &item.fields else { continue };
            for at in t.reminder_times() {
                if at > since && at <= now {
                    let when = t.due.as_ref().map(|d| due_text(d, today)).unwrap_or_default();
                    let body = if t.list.is_empty() { format!("Due {when}") } else { format!("Due {when} · {}", t.list) };
                    out.push((at, json!({ "id": item.id.to_string(), "title": item.title, "body": body, "at": at, "wall": reminders::wall(at) })));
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
                        out.push((at, json!({ "id": format!("habit:{}", item.id), "title": item.title, "body": body, "at": at, "wall": reminders::wall(at) })));
                    }
                }
            }
        }
        out.extend(reminders::of_dates(v, since, today).into_iter().filter(|(at, _)| *at <= now));
        out.sort_by_key(|(at, _)| *at);
        Value::Array(out.into_iter().map(|(_, v)| v).collect()).to_string()
    }

    /// Reminders up to when (ms) this device has already shown; 0 = never
    /// recorded. Lets the desktop catch up on what fell due while it was
    /// closed or locked.
    pub fn reminders_seen(&self) -> i64 {
        self.vault.as_ref().and_then(|v| v.reminders_seen().ok().flatten()).unwrap_or(0)
    }

    pub fn set_reminders_seen(&self, ms: i64) {
        if let Some(v) = &self.vault {
            let _ = v.set_reminders_seen(ms);
        }
    }

    /// The next reminder after `after_ms` (ms), or 0: lets a phone schedule
    /// one alarm instead of polling.
    pub fn next_reminder_ms(&self, after_ms: i64) -> i64 {
        let Some(v) = &self.vault else { return 0 };
        let today = today();
        let mut best: Option<i64> = None;
        let mut consider = |at: i64| {
            if at > after_ms && best.is_none_or(|b| at < b) {
                best = Some(at);
            }
        };
        for item in v.list(Section::Task, false).unwrap_or_default() {
            if let Fields::Task(t) = &item.fields {
                t.reminder_times().into_iter().for_each(&mut consider);
            }
        }
        for item in v.list(Section::Habit, false).unwrap_or_default() {
            if let Some(h) = habit_of(&item) {
                for day in [today, today.tomorrow().unwrap_or(today)] {
                    h.reminder_times(day).into_iter().for_each(&mut consider);
                }
            }
        }
        if let Ok(to) = today.checked_add(jiff::Span::new().days(400)) {
            reminders::of_dates(v, after_ms, to).into_iter().for_each(|(at, _)| consider(at));
        }
        best.unwrap_or(0)
    }

    /// Reminders to plan ahead for (a phone sets an alarm for each): JSON
    /// {items: [{id,title,body,at}], next} with everything in
    /// (after_ms, after_ms + days], at most `max`, oldest first. `next` is
    /// the first reminder left out (0: none known). The text is written for
    /// the day it goes off, not for today. "" while locked.
    pub fn upcoming_reminders(&self, after_ms: i64, days: i64, max: usize) -> String {
        let Some(v) = &self.vault else { return String::new() };
        let (items, next) = reminders::upcoming(v, after_ms, days, max);
        json!({ "items": items, "next": next }).to_string()
    }

    /// "fri 5pm" → {"date","time","text"} or null.
    pub fn parse_due(&self, text: &str) -> String {
        let today = today();
        match pim_core::tasks::parse_quick_add(text, today).due {
            Some(d) => json!({ "date": d.date, "time": d.time, "text": due_text(&d, today) }).to_string(),
            None => "null".into(),
        }
    }

    /// "every 2 weeks" → {"rule":{…},"text"} or null.
    pub fn parse_repeat(&self, text: &str) -> String {
        match pim_core::tasks::parse_quick_add(text, today()).repeat {
            Some(r) => json!({ "rule": r, "text": repeat_text(&r) }).to_string(),
            None => "null".into(),
        }
    }

    pub fn add_subtask(&mut self, parent: &str, title: &str) -> Res<String> {
        let pid = parse_id(parent).ok_or("Bad id.")?;
        if title.trim().is_empty() {
            return Err("Type what the subtask is.".into());
        }
        let mut item = Item::new(Section::Task, title.trim());
        self.change(|v| {
            let list = match &v.get(pid)?.fields {
                Fields::Task(p) => p.list.clone(),
                _ => String::new(),
            };
            if let Fields::Task(t) = &mut item.fields {
                t.parent = Some(pid);
                t.list = list;
            }
            v.put(&mut item)
        })?;
        Ok(item.id.to_string())
    }

    /// JSON array of the list folders that are folded in the sidebar.
    pub fn folded_lists(&self) -> String {
        json!(self.vault.as_ref().and_then(|v| v.folded_lists().ok()).unwrap_or_default()).to_string()
    }

    pub fn set_list_folded(&mut self, path: &str, folded: bool) -> Res<()> {
        self.change(|v| v.set_list_folded(path, folded))
    }

    pub fn add_task_list(&mut self, name: &str) -> Res<String> {
        self.change(|v| v.add_task_list(name))
    }

    pub fn rename_task_list(&mut self, from: &str, to: &str) -> Res<String> {
        self.change(|v| v.rename_task_list(from, to))
    }

    pub fn delete_task_list(&mut self, name: &str) -> Res<()> {
        self.change(|v| v.delete_task_list(name))
    }

    // ── habits ──

    pub fn habit_overview(&self) -> String {
        let Some(v) = &self.vault else { return "{}".into() };
        let today = today();
        let items = v.list(Section::Habit, false).unwrap_or_default();
        let hs: Vec<_> = items.iter().filter_map(habit_of).collect();
        json!({
            "today": hs.iter().filter(|h| h.due_on(today)).count(),
            "all": hs.iter().filter(|h| !h.archived).count(),
            "archived": hs.iter().filter(|h| h.archived).count(),
        })
        .to_string()
    }

    pub fn list_habits(&self, scope: &str, query: &str) -> String {
        let Some(v) = &self.vault else { return "[]".into() };
        let query = query.to_lowercase();
        let today = today();
        let mut rows: Vec<(u8, f64, i64, Value)> = Vec::new();
        for item in v.list(Section::Habit, false).unwrap_or_default() {
            let Some(h) = habit_of(&item) else { continue };
            let keep = match scope {
                "archived" => h.archived,
                // days off too: a habit that comes and goes looks lost
                "today" => h.current_on(today),
                _ => !h.archived,
            };
            if !keep || (!query.is_empty() && !item.title.to_lowercase().contains(&query)) {
                continue;
            }
            // still to do, then the rest of today, then days off; in each manual order, then oldest first
            let rank = if h.due_on(today) { 0 } else if habit_off(h, today) { 2 } else { 1 };
            rows.push((rank, h.order, item.created.millis as i64, habit_row(&item, h, today)));
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
        Value::Array(rows.into_iter().map(|r| r.3).collect()).to_string()
    }

    pub fn habit_detail(&self, id: &str, weeks: i32) -> String {
        let (Some(v), Some(id)) = (&self.vault, parse_id(id)) else { return "{}".into() };
        let Ok(item) = v.get(id) else { return "{}".into() };
        let Some(h) = habit_of(&item) else { return "{}".into() };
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
        // History grid: whole weeks, from the first day of the week, ending with this week.
        let weeks = weeks.clamp(1, 60) as i64;
        let first = FIRST_DAY.load(Ordering::Relaxed) as i64;
        let back = (today.weekday().to_sunday_zero_offset() as i64 - first).rem_euclid(7) + (weeks - 1) * 7;
        let mut d = today.checked_sub(jiff::Span::new().days(back)).unwrap_or(today);
        let mut days = Vec::new();
        for _ in 0..weeks * 7 {
            let e = h.entry(d);
            days.push(json!({
                "date": d.to_string(), "state": h.state_on(d, today), "value": h.value(d),
                "note": e.map(|e| e.note.as_str()).unwrap_or(""),
            }));
            d = match d.tomorrow() {
                Ok(n) => n,
                Err(_) => break,
            };
        }
        j["history"] = Value::Array(days);
        // Recent check-ins with notes, newest first.
        j["notesLog"] = Value::Array(
            h.log.iter().rev().filter(|(_, e)| !e.note.is_empty()).take(20).map(|(k, e)| json!({ "date": k, "note": e.note })).collect(),
        );
        j.to_string()
    }

    pub fn create_habit(&mut self, title: &str) -> Res<String> {
        use pim_core::habits::{Goal, HabitFields, Schedule};
        let title = title.trim();
        if title.is_empty() {
            return Err("Give the habit a name.".into());
        }
        let mut item = Item::new(Section::Habit, title);
        let mut h = HabitFields::new(Goal::Check, Schedule::Daily, today());
        // new habits go to the end
        let last = self
            .vault
            .as_ref()
            .and_then(|v| v.list(Section::Habit, false).ok())
            .unwrap_or_default()
            .iter()
            .filter_map(habit_of)
            .map(|h| h.order)
            .fold(0.0, f64::max);
        h.order = last + 1.0;
        item.fields = Fields::Habit(h);
        self.change(|v| v.put(&mut item))?;
        Ok(item.id.to_string())
    }

    /// action: toggle, add, set, skip, unskip, clear, note. date "" = today.
    pub fn habit_check(&mut self, id: &str, date: &str, action: &str, value: &str) -> Res<()> {
        let id = parse_id(id).ok_or("Bad id.")?;
        let day: jiff::civil::Date = if date.trim().is_empty() { today() } else { date.trim().parse().map_err(|_| "That isn't a date.")? };
        if day > today() {
            return Err("That day hasn't happened yet.".into());
        }
        self.change(|v| {
            let mut item = v.get(id)?;
            let Fields::Habit(h) = &mut item.fields else { return Ok(()) };
            let num = value.trim().parse::<f64>().ok().filter(|n| n.is_finite());
            match action {
                "toggle" => h.toggle(day),
                "add" => h.add(day, num.unwrap_or(h.step)),
                "set" => h.set_value(day, num.unwrap_or(0.0)),
                "skip" => h.set_skipped(day, true),
                "unskip" => h.set_skipped(day, false),
                "clear" => {
                    h.set_value(day, 0.0);
                    h.set_skipped(day, false);
                }
                "note" => h.set_note(day, value),
                _ => return Ok(()),
            }
            v.put(&mut item)
        })
    }

    pub fn update_habit(&mut self, id: &str, patch: &str) -> Res<()> {
        use pim_core::habits::{Goal, Schedule};
        let id = parse_id(id).ok_or("Bad id.")?;
        let p: Value = serde_json::from_str(patch).map_err(err)?;
        let date_or_none = |v: &Value| -> Option<Option<String>> {
            if v.is_null() {
                return Some(None);
            }
            let s = v.as_str()?.trim();
            if s.is_empty() {
                return Some(None);
            }
            s.parse::<jiff::civil::Date>().ok().map(|d| Some(d.to_string()))
        };
        self.change(|v| {
            let mut item = v.get(id)?;
            if let Some(t) = p.get("title").and_then(Value::as_str) {
                item.title = t.trim().to_string();
            }
            if let Some(n) = p.get("notes").and_then(Value::as_str) {
                item.body.blocks = n.trim().lines().map(|l| Block::Paragraph { content: vec![pim_core::Span::plain(l)] }).collect();
            }
            if let Some(tags) = tags_of(&p) {
                item.tags = tags;
            }
            if let Fields::Habit(h) = &mut item.fields {
                if let Some(g) = p.get("goal").and_then(|g| serde_json::from_value::<Goal>(g.clone()).ok()) {
                    if g != h.goal {
                        h.goal = g;
                        let (t, st) = match g {
                            Goal::Check => (1.0, 1.0),
                            Goal::Count => (h.target.max(1.0), 1.0),
                            Goal::Minutes => (if h.target > 1.0 { h.target } else { 10.0 }, 5.0),
                        };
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
                        .filter_map(|t| Some(pim_core::dates::parse_time(t)?.strftime("%H:%M").to_string()))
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

    // ── journal ──

    pub fn journal_overview(&self) -> String {
        use pim_core::journal::{is_on_this_day, writing_streak};
        let Some(v) = &self.vault else { return "{}".into() };
        let today = today();
        let items = v.list(Section::Journal, false).unwrap_or_default();
        let days: std::collections::BTreeSet<_> = items.iter().map(journal_day).collect();
        let (streak, best) = writing_streak(&days, today);
        let month = &today.to_string()[..7];
        json!({
            "all": items.len(),
            "onThisDay": items.iter().filter(|i| is_on_this_day(journal_day(i), today)).count(),
            "starred": items.iter().filter(|i| journal_of(i).is_some_and(|j| j.starred)).count(),
            "thisMonth": items.iter().filter(|i| journal_day(i).to_string().starts_with(month)).count(),
            "streak": streak,
            "best": best,
            "wroteToday": days.contains(&today),
        })
        .to_string()
    }

    pub fn list_journal(&self, scope: &str, query: &str) -> String {
        use pim_core::journal::is_on_this_day;
        let Some(v) = &self.vault else { return "[]".into() };
        let query = query.to_lowercase();
        let today = today();
        let mut items: Vec<Item> = v
            .list(Section::Journal, false)
            .unwrap_or_default()
            .into_iter()
            .filter(|i| {
                let day = journal_day(i).to_string();
                let keep = match scope {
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
        Value::Array(items.iter().map(|i| journal_row(i, today)).collect()).to_string()
    }

    pub fn journal_days(&self, month: &str) -> String {
        let Some(v) = &self.vault else { return "{}".into() };
        let mut out = serde_json::Map::new();
        for i in v.list(Section::Journal, false).unwrap_or_default() {
            let day = journal_day(&i).to_string();
            if !day.starts_with(month) {
                continue;
            }
            let mood = journal_of(&i).and_then(|j| j.mood).unwrap_or(0) as u64;
            let e = out.entry(day).or_insert_with(|| json!({ "count": 0, "mood": 0 }));
            e["count"] = json!(e["count"].as_u64().unwrap_or(0) + 1);
            e["mood"] = json!(e["mood"].as_u64().unwrap_or(0).max(mood));
        }
        Value::Object(out).to_string()
    }

    pub fn create_journal_entry(&mut self, date: &str) -> Res<String> {
        use pim_core::journal::JournalFields;
        let day: jiff::civil::Date = if date.trim().is_empty() { today() } else { date.trim().parse().map_err(|_| "That isn't a date.")? };
        let mut item = Item::new(Section::Journal, "");
        let mut j = JournalFields::on(day);
        if day == today() {
            let now = jiff::ZonedDateTime::now();
            j.time = Some(format!("{:02}:{:02}", now.hour(), now.minute()));
        }
        item.fields = Fields::Journal(j);
        self.change(|v| v.put(&mut item))?;
        Ok(item.id.to_string())
    }

    pub fn journal_entry(&self, id: &str) -> String {
        let (Some(v), Some(id)) = (&self.vault, parse_id(id)) else { return "{}".into() };
        match v.get(id) {
            Ok(item) if journal_of(&item).is_some() => journal_row(&item, today()).to_string(),
            _ => "{}".into(),
        }
    }

    /// "yesterday", "dec 20" … → "YYYY-MM-DD", or "" if not understood.
    pub fn parse_journal_date(&self, text: &str) -> String {
        pim_core::journal::parse_day(text, today()).map(|d| d.to_string()).unwrap_or_default()
    }

    pub fn update_journal(&mut self, id: &str, patch: &str) -> Res<()> {
        let id = parse_id(id).ok_or("Bad id.")?;
        let p: Value = serde_json::from_str(patch).map_err(err)?;
        let text = |v: &Value| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        self.change(|v| {
            let mut item = v.get(id)?;
            if let Some(tags) = tags_of(&p) {
                item.tags = tags;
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
                            match pim_core::dates::parse_time(&t) {
                                Some(t) => Some(t.strftime("%H:%M").to_string()),
                                None => return Err(pim_core::Error::BadFile("Use a time like 9:15 PM or 21:15.".into())),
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

    // ── trash, links ──

    pub fn delete_item(&mut self, id: &str) -> Res<()> {
        let id = parse_id(id).ok_or("Bad id.")?;
        self.change(|v| v.delete(id))
    }

    pub fn restore_item(&mut self, id: &str) -> Res<()> {
        let id = parse_id(id).ok_or("Bad id.")?;
        self.change(|v| v.restore(id))
    }

    pub fn purge_item(&mut self, id: &str) -> Res<()> {
        let id = parse_id(id).ok_or("Bad id.")?;
        self.change(|v| v.purge(id))
    }

    pub fn empty_trash(&mut self) -> Res<()> {
        self.change(|v| {
            for item in v.trash()? {
                v.purge(item.id)?;
            }
            Ok(())
        })
    }

    pub fn trash_items(&self) -> String {
        let Some(v) = &self.vault else { return "[]".into() };
        let trash = v.trash().unwrap_or_default();
        // subtasks whose parent is also in the trash come back with it
        let shown = trash.iter().filter(|it| match &it.fields {
            Fields::Task(t) => !t.parent.is_some_and(|p| trash.iter().any(|x| x.id == p)),
            _ => true,
        });
        Value::Array(shown.map(summary).collect()).to_string()
    }

    pub fn backlinks(&self, id: &str) -> String {
        let (Some(v), Some(id)) = (&self.vault, parse_id(id)) else { return "[]".into() };
        Value::Array(v.backlinks(id).unwrap_or_default().iter().map(summary).collect()).to_string()
    }

    pub fn link_candidates(&self, query: &str, exclude_id: &str) -> String {
        let Some(v) = &self.vault else { return "[]".into() };
        let exclude = parse_id(exclude_id);
        let items = v.search(query, None).unwrap_or_default();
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
        Value::Array(list).to_string()
    }

    // ── export, import ──

    pub fn export_file_name(&self, section: &str, format: &str) -> String {
        let fmt = Format::parse(format).unwrap_or(Format::Backup);
        export::default_file_name(Section::parse(section), fmt)
    }

    /// Returns the message to show.
    pub fn export_to(&self, section: &str, format: &str, path: &str, password: &str) -> Res<String> {
        let fmt = Format::parse(format).ok_or("Unknown export format.")?;
        let sec = Section::parse(section);
        if sec.is_none() && !section.is_empty() {
            return Err("Unknown section.".into());
        }
        let mut dest = PathBuf::from(path);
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
        let v = self.v()?;
        let res = if password.is_empty() { export::export(v, sec, fmt, &dest) } else { export::export_encrypted(v, sec, fmt, &dest, password) };
        let s = res.map_err(|e| format!("Export failed: {e}"))?;
        let noun = match (sec, s.items) {
            (Some(Section::Note), 1) => "note".to_string(),
            (Some(Section::Memo), 1) => "memo".to_string(),
            (Some(x), _) => x.display_name().to_lowercase(),
            (None, 1) => "item".to_string(),
            (None, _) => "items".to_string(),
        };
        let mut msg = format!("Exported {} {noun}", s.items);
        if s.attachments > 0 {
            msg.push_str(&format!(" and {} attachment{}", s.attachments, if s.attachments == 1 { "" } else { "s" }));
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
        Ok(msg)
    }

    /// Everything into one encrypted backup file at `path` (for phones: the
    /// app then copies it to the place the user chose). Returns what's in it.
    pub fn back_up(&self, path: &str, password: &str) -> Res<String> {
        let s = export::export_encrypted(self.v()?, None, Format::Backup, Path::new(path), password).map_err(|e| format!("Backup failed: {e}"))?;
        let mut msg = plural(s.items, "item", "items");
        if s.attachments > 0 {
            msg.push_str(&format!(" and {}", plural(s.attachments, "attachment", "attachments")));
        }
        msg.push('.');
        if s.missing > 0 {
            msg.push_str(&format!(" {} on this device yet and left out: sync, then back up again.", plural(s.missing, "attachment isn't", "attachments aren't")));
        }
        Ok(msg)
    }

    /// Returns the message to show. Err("needs-password") asks for the file's password.
    pub fn import_from(&mut self, kind: &str, path: &str, password: &str) -> Res<String> {
        let k = import::Kind::parse(kind).ok_or("Unknown import type.")?;
        let v = self.vm()?;
        match import::import_with_password(v, k, Path::new(path), (!password.is_empty()).then_some(password)) {
            Ok(s) => Ok(import_message(k, &s)),
            Err(pim_core::Error::NeedsPassword) => Err("needs-password".into()),
            Err(pim_core::Error::Decrypt) => Err("Wrong password for this file.".into()),
            Err(e) if k == import::Kind::Backup => Err(format!("Nothing was restored. {e}")),
            Err(e) => Err(format!("Import failed: {e}")),
        }
    }
}

// ───────────────────────── JSON shapes ─────────────────────────

pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub fn import_message(kind: import::Kind, s: &import::Summary) -> String {
    let (one, many) = match kind {
        import::Kind::Anchor | import::Kind::Keep => ("memo", "memos"),
        import::Kind::Backup => ("item", "items"),
        import::Kind::OpenTodo => ("to-do", "to-dos"),
        _ => ("note", "notes"),
    };
    let backup = kind == import::Kind::Backup;
    let mut msg = if backup {
        format!("Restored {}", plural(s.imported, one, many))
    } else if s.habits > 0 {
        format!("Imported {} and {}", plural(s.imported - s.habits, one, many), plural(s.habits, "habit", "habits"))
    } else {
        format!("Imported {}", plural(s.imported, one, many))
    };
    if s.attachments > 0 {
        msg.push_str(&format!(" with {}", plural(s.attachments, "attachment", "attachments")));
    }
    msg.push('.');
    if s.skipped > 0 {
        msg.push_str(&format!(" {} already {}.", plural(s.skipped, "item was", "items were"), if backup { "here" } else { "imported before" }));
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

/// Up to `max` preview lines; check items get ☐/☑ like a Keep card.
pub fn preview_lines(item: &Item, max: usize) -> Vec<String> {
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

/// [ticked, all] items of a checklist.
fn check_counts(item: &Item) -> [usize; 2] {
    let checks = item.body.blocks.iter().filter_map(|b| match b {
        Block::Check { checked, .. } => Some(*checked),
        _ => None,
    });
    checks.fold([0, 0], |[done, all], c| [done + c as usize, all + 1])
}

pub fn summary(item: &Item) -> Value {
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
        "checks": check_counts(item),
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

pub fn today() -> jiff::civil::Date {
    jiff::ZonedDateTime::now().date()
}

/// A task's direct subtasks, oldest first.
fn subtasks_of(id: Uuid, all: &[Item]) -> Vec<&Item> {
    let mut subs: Vec<&Item> = all.iter().filter(|s| matches!(&s.fields, Fields::Task(t) if t.parent == Some(id))).collect();
    subs.sort_by_key(|s| s.created);
    subs
}

/// task_json plus its subtasks, all the way down. Only call this on
/// top-level tasks: a parent loop can't be reached from one.
fn task_tree(item: &Item, all: &[Item], collapsed: &std::collections::BTreeSet<Uuid>, today: jiff::civil::Date) -> Value {
    let mut j = task_json(item, all, today);
    j["collapsed"] = json!(collapsed.contains(&item.id));
    j["subtaskItems"] = Value::Array(subtasks_of(item.id, all).into_iter().map(|s| task_tree(s, all, collapsed, today)).collect());
    j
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
        "noteLine": preview_lines(item, 20).into_iter().find(|l| !l.trim().is_empty()).unwrap_or_default(),
        "list": t.list,
        "priority": t.priority,
        "status": match t.status { Status::Open => "open", Status::Done => "done", Status::WontDo => "wontdo" },
        "done": !t.is_open(),
        "tickedToday": t.ticked_on(today),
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

/// All and Completed leave out what is on `hidden` (shopping) lists.
fn in_view(
    view: pim_core::tasks::View,
    t: &pim_core::tasks::TaskFields,
    today: jiff::civil::Date,
    hidden: &std::collections::BTreeSet<String>,
) -> bool {
    use pim_core::tasks::View;
    view.includes(t, today) && !(matches!(view, View::All | View::Completed) && hidden.contains(&t.list))
}

fn has_time(t: &pim_core::tasks::TaskFields) -> bool {
    t.due.as_ref().is_some_and(|d| d.time().is_some())
}

/// A time that is new on a task also reminds at that time, unless it has a
/// reminder already. Changing the time later adds nothing, so a reminder
/// turned off stays off. Taking the time away takes "at due time" with it
/// (it would otherwise turn into one at 9:00).
fn remind_at_new_time(t: &mut pim_core::tasks::TaskFields, had_time: bool) {
    match (had_time, has_time(t)) {
        (false, true) if t.reminders.is_empty() => t.reminders = vec![0],
        (true, false) if t.due.is_some() && t.reminders == [0] => t.reminders.clear(),
        _ => {}
    }
}

/// "Today", "Tomorrow 5:00 PM", "Wed", "Dec 29", "Jan 15, 2028".
pub fn due_text(d: &pim_core::tasks::Due, today: jiff::civil::Date) -> String {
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
        Some(t) => format!("{day} {}", clock(t)),
        None => day,
    }
}

fn repeat_text(r: &pim_core::tasks::Repeat) -> String {
    r.describe()
}

fn is_pinned(item: &Item) -> bool {
    matches!(&item.fields, Fields::Note { pinned: true, .. } | Fields::Memo { pinned: true, .. })
}

/// Not expected today, and nothing entered for today either.
fn habit_off(h: &pim_core::habits::HabitFields, today: jiff::civil::Date) -> bool {
    !h.archived && !h.scheduled_on(today) && h.entry(today).is_none()
}

/// "tomorrow", "Friday", "Jan 14": the next day of a habit that has today off.
fn next_day_text(h: &pim_core::habits::HabitFields, today: jiff::civil::Date) -> String {
    let Some(d) = h.next_after(today) else { return String::new() };
    match (d - today).get_days() {
        1 => "tomorrow".into(),
        2..=6 => d.strftime("%A").to_string(),
        _ if d.year() == today.year() => d.strftime("%b %-d").to_string(),
        _ => d.strftime("%b %-d, %Y").to_string(),
    }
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
        "offToday": habit_off(h, today),
        "nextText": if habit_off(h, today) { next_day_text(h, today) } else { String::new() },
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


#[cfg(test)]
mod tests {
    use super::*;
    use pim_core::crypto::KdfParams;

    fn tmp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("pim-app-{name}-{}", Uuid::now_v7()))
    }

    fn app() -> App {
        let dir = tmp("vault");
        let v = Vault::create_with_kdf(&dir, "test-password", KdfParams::insecure_for_tests()).unwrap();
        let mut a = App::new(dir, tmp("cache"));
        a.set_vault(v);
        a
    }

    fn json(s: &str) -> Value {
        serde_json::from_str(s).unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn pictures_left_by_a_crash_go_at_the_next_start() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("pim-app-cache-{}", uuid::Uuid::now_v7()));
        let (dir, ram) = (base.join("vault"), base.join("ram"));
        let picture = base.join("p.png");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(&picture, b"\x89PNG\r\n\x1a\n").unwrap();
        let mut a = App::new(&dir, &ram);
        a.set_vault(Vault::create_with_kdf(&dir, "test-password", pim_core::crypto::KdfParams::insecure_for_tests()).unwrap());
        let src = a.add_image(&picture.display().to_string()).unwrap();
        let cached = PathBuf::from(src.strip_prefix("file://").unwrap());
        assert_eq!(std::fs::metadata(&cached).unwrap().permissions().mode() & 0o777, 0o600);
        let other = ram.join("pim").join("another-vault");
        std::fs::create_dir_all(&other).unwrap();
        drop(a); // a crash: never locked
        assert!(cached.exists());
        let _b = App::new(&dir, &ram);
        assert!(!cached.exists() && other.exists());

        // No private folder to be had: no pictures anywhere.
        std::fs::remove_dir_all(ram.join("pim")).unwrap();
        std::fs::write(ram.join("pim"), "in the way").unwrap();
        let mut c = App::new(&dir, &ram);
        c.unlock("test-password").unwrap();
        c.add_image(&picture.display().to_string()).unwrap();
        assert_eq!(std::fs::read(ram.join("pim")).unwrap(), b"in the way");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn todos() {
        let mut a = app();
        let id = a.quick_add_task("Call mom tomorrow 5pm !2 #family", "view:inbox").unwrap();
        assert!(a.quick_add_task("   ", "view:inbox").is_err());
        let t = json(&a.task_detail(&id));
        assert_eq!(t["title"], "Call mom");
        assert_eq!(t["priority"], 2);
        assert_eq!(t["dueText"], "Tomorrow 5:00 PM");
        assert_eq!(t["tags"][0], "family");
        let ov = json(&a.task_overview());
        assert_eq!(ov["views"]["next7"], 1);
        a.update_task(&id, r#"{"list":"Family"}"#).unwrap();
        assert_eq!(json(&a.list_tasks("list:Family", "")).as_array().unwrap().len(), 1);
        assert_eq!(a.set_task_done(&id, true).unwrap(), "");
        assert_eq!(json(&a.list_tasks("view:completed", "")).as_array().unwrap().len(), 1);
        // repeating: ticking moves it on
        let r = a.quick_add_task("Water plants every sunday", "view:inbox").unwrap();
        assert!(a.set_task_done(&r, true).unwrap().starts_with("Next: "));
        assert!(a.next_reminder_ms(0) == 0, "no reminders set");
    }

    #[test]
    fn ticked_repeats_stay_in_today() {
        let mut a = app();
        let id = a.quick_add_task("Water plants every day", "view:today").unwrap();
        let old = json(&a.task_detail(&id))["due"].clone();
        a.quick_add_task("Call Bob", "view:today").unwrap();
        assert!(a.set_task_done(&id, true).unwrap().starts_with("Next: "));
        let l = json(&a.list_tasks("view:today", ""));
        assert_eq!((l.as_array().unwrap().len(), &l[1]["id"], &l[1]["done"], &l[1]["dueText"]), (2, &json!(id), &json!(true), &json!("Next: Tomorrow")));
        assert_eq!(json(&a.task_overview())["views"]["today"], 1, "not counted");
        assert_eq!(json(&a.list_tasks("view:all", "")).as_array().unwrap().iter().filter(|t| t["done"] == true).count(), 0);
        // tapped again: as before
        a.set_task_done(&id, false).unwrap();
        let d = json(&a.task_detail(&id));
        assert_eq!((&d["due"], &d["historyCount"], &d["tickedToday"]), (&old, &json!(0), &json!(false)));
        // a new date picked after ticking: nothing to take back
        a.set_task_done(&id, true).unwrap();
        a.update_task(&id, r#"{"due":{"date":"2030-01-01","time":null}}"#).unwrap();
        assert_eq!(json(&a.list_tasks("view:today", "")).as_array().unwrap().len(), 1);
    }

    #[test]
    fn shopping_lists() {
        let mut a = app();
        let titles = |a: &App, scope: &str, q: &str| -> Vec<String> {
            serde_json::from_str::<Vec<Value>>(&a.list_tasks(scope, q)).unwrap().iter().map(|t| t["title"].as_str().unwrap().into()).collect()
        };
        a.add_task_list("Non food").unwrap();
        a.set_shopping_list("Non food", true).unwrap();
        let sun = a.quick_add_task("Sun dried tomatoes 5pm !2 #x", "list:Non food").unwrap();
        let d: Value = serde_json::from_str(&a.task_detail(&sun)).unwrap();
        assert_eq!((d["title"].as_str(), &d["due"], &d["tags"]), (Some("Sun dried tomatoes 5pm !2 #x"), &Value::Null, &json!([])), "as typed");
        let soap = a.quick_add_task("Soap today ~\"Non food\"", "view:today").unwrap();
        a.quick_add_task("Call Bob", "view:inbox").unwrap();
        assert_eq!(titles(&a, "list:Non food", ""), ["Sun dried tomatoes 5pm !2 #x", "Soap today"]);
        assert_eq!(titles(&a, "view:all", ""), ["Call Bob"]);
        assert_eq!(titles(&a, "view:all", "soap"), ["Soap today"], "search finds it");
        a.set_task_done(&sun, true).unwrap();
        assert_eq!(titles(&a, "list:Non food", ""), ["Soap today", "Sun dried tomatoes 5pm !2 #x"], "ticked ones stay, below");
        assert!(titles(&a, "view:completed", "").is_empty());
        let ov: Value = serde_json::from_str(&a.task_overview()).unwrap();
        assert_eq!((&ov["views"]["all"], &ov["views"]["completed"]), (&json!(1), &json!(0)));
        assert_eq!(ov["lists"], json!([{ "name": "Non food", "count": 1, "shopping": true }]));
        // typed again: put back, not doubled
        assert_eq!(a.quick_add_task("sun dried  tomatoes 5pm !2 #x", "list:Non food").unwrap(), sun);
        assert_eq!(titles(&a, "list:Non food", "").len(), 2);
        a.set_task_done(&soap, true).unwrap();
        assert_eq!(a.clear_ticked("Non food").unwrap(), 1);
        assert_eq!(titles(&a, "list:Non food", ""), ["Sun dried tomatoes 5pm !2 #x"]);
        // an ordinary list again
        a.set_shopping_list("Non food", false).unwrap();
        assert_eq!(titles(&a, "view:all", "").len(), 2);
        assert_eq!(a.clear_ticked("Non food").unwrap(), 0, "never clears an ordinary list");
    }

    #[test]
    fn search_finds_subtasks() {
        let mut a = app();
        let top = a.quick_add_task("Fix the truck", "view:inbox").unwrap();
        a.quick_add_task("Mow", "view:inbox").unwrap();
        a.add_subtask(&top, "Order brake pads").unwrap();
        let found: Vec<Value> = serde_json::from_str(&a.list_tasks("view:all", "brake")).unwrap();
        assert_eq!(found.len(), 1, "under its task");
        assert_eq!(found[0]["title"], "Fix the truck");
        assert_eq!(found[0]["subtaskItems"][0]["title"], "Order brake pads");
    }

    #[test]
    fn a_new_time_reminds() {
        let mut a = app();
        let rem = |a: &App, id: &str| serde_json::from_str::<Value>(&a.task_detail(id)).unwrap()["reminders"].clone();
        let id = a.quick_add_task("Call Bob tomorrow", "").unwrap();
        assert_eq!(rem(&a, &id), json!([]), "a day alone doesn't remind");
        a.update_task(&id, r#"{"due":{"date":"2030-01-02","time":"17:00"}}"#).unwrap();
        assert_eq!(rem(&a, &id), json!([0]), "a new time does");
        a.update_task(&id, r#"{"reminders":[]}"#).unwrap();
        a.update_task(&id, r#"{"due":{"date":"2030-01-03","time":"18:00"}}"#).unwrap();
        assert_eq!(rem(&a, &id), json!([]), "turned off stays off");
        a.update_task(&id, r#"{"reminders":[0]}"#).unwrap();
        a.update_task(&id, r#"{"due":{"date":"2030-01-03","time":null}}"#).unwrap();
        assert_eq!(rem(&a, &id), json!([]), "goes with the time");
        a.update_task(&id, r#"{"reminders":[1440]}"#).unwrap();
        a.update_task(&id, r#"{"due":{"date":"2030-01-03","time":"18:00"}}"#).unwrap();
        assert_eq!(rem(&a, &id), json!([1440]), "one that was chosen is kept");
        a.update_task(&id, r#"{"due":{"date":"2030-01-03","time":"19:00"},"reminders":[30]}"#).unwrap();
        assert_eq!(rem(&a, &id), json!([30]));
        let q = a.quick_add_task("Dentist tomorrow 5pm", "").unwrap();
        assert_eq!(rem(&a, &q), json!([0]), "typed in the title");
    }

    #[test]
    fn reminders_seen_survives_a_restart() {
        let mut a = app();
        assert_eq!(a.reminders_seen(), 0);
        let id = a.quick_add_task("Pay rent 12/1/2026 9am", "view:inbox").unwrap();
        a.update_task(&id, r#"{"reminders":[0]}"#).unwrap();
        let at = a.next_reminder_ms(0);
        a.set_reminders_seen(at - 1000);
        // closed, and opened again days later
        a.lock();
        assert_eq!(a.reminders_seen(), 0, "locked: nothing to read");
        a.unlock("test-password").unwrap();
        let seen = a.reminders_seen();
        assert_eq!(seen, at - 1000);
        let later = at + 3 * 86_400_000;
        let missed = json(&a.due_reminders(seen, later));
        assert_eq!(missed.as_array().unwrap().len(), 1);
        assert_eq!(missed[0]["at"], at);
        a.set_reminders_seen(later);
        assert_eq!(json(&a.due_reminders(a.reminders_seen(), later + 1000)).as_array().unwrap().len(), 0);
    }

    #[test]
    fn upcoming_reminders_cover_later_days() {
        let mut a = app();
        let tz = jiff::tz::TimeZone::system();
        let ms = |d: jiff::civil::Date, h: i8| d.at(h, 0, 0, 0).to_zoned_datetime(tz.clone()).unwrap().timestamp().as_millisecond();
        let day = |n: i64| today().checked_add(jiff::Span::new().days(n)).unwrap();
        let start = ms(today(), 12);
        assert_eq!(json(&a.upcoming_reminders(start, 14, 100))["next"], 0, "nothing at all");
        // a habit every day at 8: tomorrow and on, not just today
        let h = a.create_habit("Stretch").unwrap();
        a.update_habit(&h, r#"{"reminders":["08:00"]}"#).unwrap();
        let t = a.quick_add_task("Call the bank", "view:inbox").unwrap();
        a.update_task(&t, &json!({ "due": { "date": day(3).to_string(), "time": "17:00" }, "reminders": [0] }).to_string()).unwrap();
        let up = json(&a.upcoming_reminders(start, 14, 100));
        let items = up["items"].as_array().unwrap();
        assert_eq!(items.len(), 15, "14 mornings + the to-do");
        assert_eq!(items[0]["at"], ms(day(1), 8));
        assert_eq!(items[0]["id"], format!("habit:{h}"));
        let bank = items.iter().find(|i| i["id"] == t.as_str()).unwrap();
        assert_eq!(bank["body"], "Due Today 5:00 PM", "worded for the day it goes off");
        assert_eq!(up["next"], ms(day(15), 8), "the first one left out");
        // a short plan says where it stops
        let up = json(&a.upcoming_reminders(start, 14, 2));
        assert_eq!(up["items"].as_array().unwrap().len(), 2);
        assert_eq!(up["next"], ms(day(3), 8));
        a.lock();
        assert_eq!(a.upcoming_reminders(start, 14, 100), "");
    }

    #[test]
    fn subtasks_and_note_line_in_lists() {
        let mut a = app();
        let top = a.quick_add_task("Trip", "view:inbox").unwrap();
        let s1 = a.add_subtask(&top, "Pack").unwrap();
        a.add_subtask(&top, "Book").unwrap();
        a.add_subtask(&s1, "Socks").unwrap();
        a.save_item(&top, "Trip", "<p></p><p>Leave early</p><p>second line</p>", "").unwrap();
        a.save_item(&s1, "Pack", "<p>Blue bag</p>", "").unwrap();
        let l = json(&a.list_tasks("view:inbox", ""));
        assert_eq!(l.as_array().unwrap().len(), 1, "subtasks are nested, not listed twice");
        assert_eq!(l[0]["noteLine"], "Leave early");
        assert_eq!(l[0]["collapsed"], false);
        let subs = l[0]["subtaskItems"].as_array().unwrap();
        assert_eq!(subs.iter().map(|s| s["title"].as_str().unwrap()).collect::<Vec<_>>(), ["Pack", "Book"]);
        assert_eq!(subs[0]["noteLine"], "Blue bag");
        assert_eq!(subs[1]["noteLine"], "");
        assert_eq!(subs[0]["subtaskItems"][0]["title"], "Socks");
        a.set_task_collapsed(&top, true).unwrap();
        assert_eq!(json(&a.list_tasks("view:inbox", ""))[0]["collapsed"], true);
        a.set_task_collapsed(&top, false).unwrap();
        assert_eq!(json(&a.list_tasks("view:inbox", ""))[0]["collapsed"], false);
    }

    #[test]
    fn notes_and_memos() {
        let mut a = app();
        let id = a.create_item("note", "Groceries").unwrap();
        assert!(a.save_item(&id, "Groceries", "<p>milk, eggs</p>", "").unwrap());
        assert!(!a.save_item(&id, "Groceries", "<p>milk, eggs</p>", "").unwrap(), "unchanged");
        let n = json(&a.load_item(&id));
        assert!(n["html"].as_str().unwrap().contains("milk, eggs"));
        let m = a.create_item("memo", "").unwrap();
        a.set_flag(&m, "pinned", "true").unwrap();
        let memos = json(&a.list_items("memo", "", false));
        assert_eq!(memos[0]["id"], m.as_str());
        assert!(a.set_flag(&m, "favorite", "true").is_err(), "memos have no favorite");
        a.delete_item(&id).unwrap();
        assert_eq!(json(&a.trash_items()).as_array().unwrap().len(), 1);
        a.lock();
        assert!(!a.is_unlocked());
        assert_eq!(a.list_items("note", "", false), "[]");
        assert!(a.create_item("note", "x").is_err());
    }

    #[test]
    fn captured_memos_get_a_title() {
        let mut a = app();
        let mut capture = |typed: &str| {
            let id = a.capture_memo(typed).unwrap();
            let m = json(&a.list_items("memo", "", false)).as_array().unwrap().iter().find(|m| m["id"] == id.as_str()).unwrap().clone();
            (m["title"].as_str().unwrap().to_string(), m["preview"].clone())
        };
        assert_eq!(capture("  a < b & c "), ("a < b & c".into(), serde_json::json!([])));
        assert_eq!(capture("Shopping\nmilk\neggs"), ("Shopping".into(), serde_json::json!(["milk", "eggs"])));
        let exact = "é".repeat(80);
        assert_eq!(capture(&exact).0, exact);
        let long = "é".repeat(81);
        assert_eq!(capture(&long), (String::new(), serde_json::json!([long])));
        assert!(a.capture_memo(" \n ").is_err());
        assert_eq!(json(&a.list_items("memo", "", false)).as_array().unwrap().len(), 4, "no empty memo left behind");
    }

    #[test]
    fn sync_through_app() {
        let target = tmp("target");
        let mut a = app();
        let mut h = a.background_handle().unwrap();
        let (r, _) = sync::setup(&mut h, a.dir(), target.to_str().unwrap(), "", "", "").unwrap();
        assert_eq!(r.sent, 0);
        assert!(a.sync_configured());
        a.quick_add_task("From A", "view:inbox").unwrap();
        assert!(a.sync_has_pending());
        let (r, msg) = sync::run(&mut a.background_handle().unwrap()).unwrap();
        assert_eq!((r.sent, msg.as_str()), (1, "Sent 1 change"));
        // second device joins
        let dir_b = tmp("b");
        let (vb, msg) = sync::join(&dir_b, target.to_str().unwrap(), "", "test-password").unwrap();
        assert_eq!(msg, "Your vault is here: 1 item downloaded.");
        let mut b = App::new(dir_b, tmp("cache-b"));
        b.set_vault(vb);
        assert_eq!(json(&b.list_tasks("view:all", "From A")).as_array().unwrap().len(), 1);
        assert_eq!(json(&b.sync_info())["kind"], "folder");
    }

    #[test]
    fn both_clocks() {
        let t = jiff::civil::time(17, 5, 0, 0);
        assert_eq!((clock_as(t, false).as_str(), clock_as(t, true).as_str()), ("5:05 PM", "17:05"));
        assert_eq!(clock_as(jiff::civil::time(0, 5, 0, 0), false), "12:05 AM");
        assert_eq!((parse_time("9:15 pm").as_str(), parse_time("soon").as_str()), ("21:15", ""));
    }
}
