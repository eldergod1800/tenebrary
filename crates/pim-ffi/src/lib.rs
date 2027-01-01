//! UniFFI bindings of `pim-app` for the Android app (Kotlin). Every call is
//! blocking: Kotlin calls them from a background dispatcher. Queries return
//! JSON strings (same shapes the desktop uses); changes return Result.

use std::sync::{Arc, Mutex, MutexGuard};

use pim_app::{reminders::Access, sync, App};
use zeroize::Zeroizing;

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum PimError {
    /// A message for the user.
    #[error("{reason}")]
    Failed { reason: String },
}

fn fail(reason: impl Into<String>) -> PimError {
    PimError::Failed { reason: reason.into() }
}

type R<T> = Result<T, PimError>;

/// What a sync round did.
#[derive(uniffi::Record)]
pub struct SyncResult {
    pub message: String,
    /// Something on this device changed: refresh the screen.
    pub changed: bool,
    pub conflicts: u32,
}

fn outcome(o: sync::Outcome) -> R<SyncResult> {
    let (r, message) = o.map_err(fail)?;
    Ok(SyncResult { message, changed: r.changed > 0 || r.conflicts > 0 || r.header_updated, conflicts: r.conflicts as u32 })
}

#[derive(uniffi::Object)]
pub struct PimApp {
    app: Mutex<App>,
}

impl PimApp {
    fn a(&self) -> MutexGuard<'_, App> {
        self.app.lock().unwrap_or_else(|p| p.into_inner())
    }
}

#[uniffi::export]
impl PimApp {
    /// `vault_dir`: the app's private files folder; `cache_dir`: its cache
    /// folder (decrypted pictures, wiped on lock).
    #[uniffi::constructor]
    pub fn new(vault_dir: String, cache_dir: String) -> Arc<Self> {
        // The app's own folder, and one process: whatever is here is left over.
        let _ = std::fs::remove_dir_all(std::path::Path::new(&cache_dir).join("pim"));
        Arc::new(PimApp { app: Mutex::new(App::new(std::path::PathBuf::from(vault_dir), std::path::PathBuf::from(cache_dir))) })
    }

    pub fn about(&self) -> String {
        pim_app::about::about()
    }
    pub fn vault_exists(&self) -> bool {
        self.a().vault_exists()
    }
    pub fn is_unlocked(&self) -> bool {
        self.a().is_unlocked()
    }
    pub fn create_vault(&self, password: String) -> R<()> {
        let pw = Zeroizing::new(password);
        self.a().create_vault(&pw).map_err(fail)
    }
    pub fn unlock(&self, password: String) -> R<()> {
        let pw = Zeroizing::new(password);
        self.a().unlock(&pw).map_err(fail)
    }
    pub fn lock(&self) {
        self.a().lock()
    }
    pub fn check_password(&self, password: String) -> bool {
        let pw = Zeroizing::new(password);
        self.a().check_password(&pw)
    }
    pub fn change_password(&self, current: String, new_password: String) -> R<()> {
        let (c, n) = (Zeroizing::new(current), Zeroizing::new(new_password));
        self.a().change_password(&c, &n).map_err(fail)
    }

    // ── recovery key ──

    /// JSON {on, created (ms)}; also while locked.
    pub fn recovery_info(&self) -> String {
        self.a().recovery_info()
    }
    pub fn set_recovery_key(&self, password: String, words: String) -> R<()> {
        let (pw, w) = (Zeroizing::new(password), Zeroizing::new(words));
        self.a().set_recovery_key(&pw, &w).map_err(fail)
    }
    pub fn remove_recovery_key(&self) -> R<()> {
        self.a().remove_recovery_key().map_err(fail)
    }
    /// Opens the vault with its recovery key and sets a new password. "" when
    /// done. Otherwise nothing changed, and this says why the server didn't
    /// take it; `stop_sync` goes on without the server.
    pub fn recover(&self, words: String, new_password: String, stop_sync: bool) -> R<String> {
        let (w, pw) = (Zeroizing::new(words), Zeroizing::new(new_password));
        self.a().recover(&w, &pw, stop_sync).map(Option::unwrap_or_default).map_err(fail)
    }

    // ── shared from another app ──

    /// `section`: memo or note. `files`: JSON [{blob, name}] from add_file.
    pub fn save_shared(&self, section: String, title: String, text: String, files: String) -> R<String> {
        self.a().save_shared(&section, &title, &text, &files).map_err(fail)
    }

    // ── backup ──

    pub fn backup_name(&self) -> String {
        self.a().export_file_name("", "backup") + ".age"
    }
    /// Writes everything, encrypted with `password`, to `path`: what's in it.
    pub fn back_up(&self, path: String, password: String) -> R<String> {
        let pw = Zeroizing::new(password);
        self.a().back_up(&path, &pw).map_err(fail)
    }
    /// The reason "needs-password" asks for the file's password.
    pub fn restore_backup(&self, path: String, password: String) -> R<String> {
        let pw = Zeroizing::new(password);
        self.a().import_from("backup", &path, &pw).map_err(fail)
    }

    // ── notes, memos ──

    pub fn list_items(&self, section: String, query: String, archived: bool) -> String {
        self.a().list_items(&section, &query, archived)
    }
    pub fn list_notes(&self, folder: String, query: String) -> String {
        self.a().list_notes(&folder, &query)
    }
    pub fn note_folders(&self) -> String {
        self.a().note_folders()
    }
    /// JSON {"main folder": color number below `palette`}.
    pub fn folder_colors(&self, palette: u32) -> String {
        self.a().folder_colors(palette as usize)
    }
    /// `name`: a main folder.
    pub fn set_folder_color(&self, name: String, color: u32) -> R<()> {
        self.a().set_folder_color(&name, color as usize).map_err(fail)
    }
    pub fn set_folder(&self, id: String, path: String) -> R<()> {
        self.a().set_folder(&id, &path).map_err(fail)
    }
    pub fn rename_folder(&self, from: String, to: String) -> R<String> {
        self.a().rename_folder(&from, &to).map_err(fail)
    }
    pub fn delete_folder(&self, path: String) -> R<()> {
        self.a().delete_folder(&path).map_err(fail)
    }
    pub fn rename_task_list(&self, from: String, to: String) -> R<String> {
        self.a().rename_task_list(&from, &to).map_err(fail)
    }
    pub fn delete_task_list(&self, name: String) -> R<()> {
        self.a().delete_task_list(&name).map_err(fail)
    }
    pub fn add_folder(&self, path: String) -> R<String> {
        self.a().add_folder(&path).map_err(fail)
    }
    pub fn create_item(&self, section: String, title: String) -> R<String> {
        self.a().create_item(&section, &title).map_err(fail)
    }
    /// Saves what was typed in the memo quick box; returns the memo's id.
    pub fn capture_memo(&self, typed: String) -> R<String> {
        self.a().capture_memo(&typed).map_err(fail)
    }
    pub fn note_blocks(&self, id: String) -> String {
        self.a().note_blocks(&id)
    }
    /// Ok(false): nothing changed.
    pub fn save_note_blocks(&self, id: String, title: String, blocks: String) -> R<bool> {
        self.a().save_note_blocks(&id, &title, &blocks).map_err(fail)
    }
    /// Stores the file at `path` encrypted; JSON {blob, name, size}.
    pub fn add_file(&self, path: String, name: String) -> R<String> {
        self.a().add_file(&path, &name).map_err(fail)
    }
    /// JSON {here, size, program}.
    pub fn file_info(&self, blob: String, name: String) -> String {
        self.a().file_info(&blob, &name)
    }
    /// Path of a readable copy in the cache folder, gone on lock. Not for
    /// programs.
    pub fn open_file(&self, blob: String, name: String) -> R<String> {
        self.a().open_file(&blob, &name).map_err(fail)
    }
    /// The same for any file, to save it somewhere.
    pub fn file_copy(&self, blob: String, name: String) -> R<String> {
        self.a().file_copy(&blob, &name).map_err(fail)
    }
    pub fn set_flag(&self, id: String, key: String, value: String) -> R<()> {
        self.a().set_flag(&id, &key, &value).map_err(fail)
    }

    // ── to-dos ──

    pub fn task_overview(&self) -> String {
        self.a().task_overview()
    }
    pub fn list_tasks(&self, scope: String, query: String) -> String {
        self.a().list_tasks(&scope, &query)
    }
    pub fn task_detail(&self, id: String) -> String {
        self.a().task_detail(&id)
    }
    pub fn quick_add_task(&self, line: String, scope: String) -> R<String> {
        self.a().quick_add_task(&line, &scope).map_err(fail)
    }
    /// Returns e.g. "Next: Sun, Dec 27" for a repeating task, else "".
    pub fn set_task_done(&self, id: String, done: bool) -> R<String> {
        self.a().set_task_done(&id, done).map_err(fail)
    }
    /// Folds a task's subtasks away in lists (this device only).
    pub fn set_task_collapsed(&self, id: String, collapsed: bool) -> R<()> {
        self.a().set_task_collapsed(&id, collapsed).map_err(fail)
    }
    pub fn update_task(&self, id: String, patch: String) -> R<()> {
        self.a().update_task(&id, &patch).map_err(fail)
    }
    pub fn add_subtask(&self, parent: String, title: String) -> R<String> {
        self.a().add_subtask(&parent, &title).map_err(fail)
    }
    pub fn add_task_list(&self, name: String) -> R<String> {
        self.a().add_task_list(&name).map_err(fail)
    }
    pub fn set_shopping_list(&self, name: String, on: bool) -> R<()> {
        self.a().set_shopping_list(&name, on).map_err(fail)
    }
    /// Moves a shopping list's ticked items to the trash; returns how many.
    pub fn clear_ticked(&self, list: String) -> R<u32> {
        self.a().clear_ticked(&list).map(|n| n as u32).map_err(fail)
    }
    pub fn tasks_calendar(&self, from: String, to: String) -> String {
        self.a().tasks_calendar(&from, &to)
    }
    /// How this phone shows times and weeks. `first_day`: 0 = Sunday.
    pub fn set_display(&self, clock24: bool, first_day: u8) {
        pim_app::set_display(clock24, first_day)
    }
    /// "9:15 PM" → "21:15"; "" if it isn't a time.
    pub fn parse_time(&self, text: String) -> String {
        pim_app::parse_time(&text)
    }
    pub fn parse_due(&self, text: String) -> String {
        self.a().parse_due(&text)
    }
    pub fn parse_repeat(&self, text: String) -> String {
        self.a().parse_repeat(&text)
    }
    pub fn due_reminders(&self, since_ms: i64, now_ms: i64) -> String {
        self.a().due_reminders(since_ms, now_ms)
    }
    /// {items,next}: what to set alarms for; "" while locked.
    pub fn upcoming_reminders(&self, after_ms: i64, days: i64, max: u32) -> String {
        self.a().upcoming_reminders(after_ms, days, max as usize)
    }
    /// Reminders up to when this device has shown; 0 = never recorded.
    pub fn reminders_seen(&self) -> i64 {
        self.a().reminders_seen()
    }
    pub fn set_reminders_seen(&self, ms: i64) {
        self.a().set_reminders_seen(ms)
    }
    /// The next reminder after `after_ms`, or 0.
    pub fn next_reminder_ms(&self, after_ms: i64) -> i64 {
        self.a().next_reminder_ms(after_ms)
    }

    // ── habits ──

    pub fn habit_overview(&self) -> String {
        self.a().habit_overview()
    }
    /// scope: today, all, archived.
    pub fn list_habits(&self, scope: String, query: String) -> String {
        self.a().list_habits(&scope, &query)
    }
    pub fn habit_detail(&self, id: String, weeks: i32) -> String {
        self.a().habit_detail(&id, weeks)
    }
    pub fn create_habit(&self, title: String) -> R<String> {
        self.a().create_habit(&title).map_err(fail)
    }
    /// action: toggle, add, set, skip, unskip, clear, note. date "" = today.
    pub fn habit_check(&self, id: String, date: String, action: String, value: String) -> R<()> {
        self.a().habit_check(&id, &date, &action, &value).map_err(fail)
    }
    pub fn update_habit(&self, id: String, patch: String) -> R<()> {
        self.a().update_habit(&id, &patch).map_err(fail)
    }

    // ── journal ──

    pub fn journal_overview(&self) -> String {
        self.a().journal_overview()
    }
    /// scope: all, onthisday, starred, day:YYYY-MM-DD, month:YYYY-MM.
    pub fn list_journal(&self, scope: String, query: String) -> String {
        self.a().list_journal(&scope, &query)
    }
    pub fn journal_days(&self, month: String) -> String {
        self.a().journal_days(&month)
    }
    pub fn create_journal_entry(&self, date: String) -> R<String> {
        self.a().create_journal_entry(&date).map_err(fail)
    }
    pub fn journal_entry(&self, id: String) -> String {
        self.a().journal_entry(&id)
    }
    pub fn parse_journal_date(&self, text: String) -> String {
        self.a().parse_journal_date(&text)
    }
    pub fn update_journal(&self, id: String, patch: String) -> R<()> {
        self.a().update_journal(&id, &patch).map_err(fail)
    }

    // ── important dates ──

    pub fn date_overview(&self) -> String {
        self.a().date_overview()
    }
    /// scope: all, soon, birthday, anniversary, death, event.
    pub fn list_dates(&self, scope: String, query: String) -> String {
        self.a().list_dates(&scope, &query)
    }
    pub fn date_detail(&self, id: String) -> String {
        self.a().date_detail(&id)
    }
    pub fn create_date(&self, line: String) -> R<String> {
        self.a().create_date(&line).map_err(fail)
    }
    pub fn parse_date(&self, text: String) -> String {
        self.a().parse_date(&text)
    }
    pub fn update_date(&self, id: String, patch: String) -> R<()> {
        self.a().update_date(&id, &patch).map_err(fail)
    }

    // ── move ──

    /// What to ask before moving an item to a section; "" = nothing.
    pub fn move_warning(&self, id: String, section: String) -> String {
        self.a().move_warning(&id, &section)
    }
    /// To another section, folder or list (`place`).
    pub fn move_item(&self, id: String, section: String, place: String) -> R<()> {
        self.a().move_item(&id, &section, &place).map_err(fail)
    }
    /// Puts it back as it was; only until the vault locks.
    pub fn undo_move_item(&self, id: String) -> R<()> {
        self.a().undo_move_item(&id).map_err(fail)
    }

    // ── trash ──

    pub fn delete_item(&self, id: String) -> R<()> {
        self.a().delete_item(&id).map_err(fail)
    }
    pub fn restore_item(&self, id: String) -> R<()> {
        self.a().restore_item(&id).map_err(fail)
    }
    pub fn trash_items(&self) -> String {
        self.a().trash_items()
    }
    /// Deletes one item in the trash for good.
    pub fn purge_item(&self, id: String) -> R<()> {
        self.a().purge_item(&id).map_err(fail)
    }
    pub fn empty_trash(&self) -> R<()> {
        self.a().empty_trash().map_err(fail)
    }

    // ── sync (blocking: call off the main thread) ──

    pub fn sync_info(&self) -> String {
        self.a().sync_info()
    }
    pub fn sync_configured(&self) -> bool {
        self.a().sync_configured()
    }
    pub fn sync_has_pending(&self) -> bool {
        self.a().sync_has_pending()
    }
    /// One round. Runs on its own vault handle, so the screens stay usable.
    pub fn sync_now(&self) -> R<SyncResult> {
        let mut h = {
            let a = self.a();
            if !a.sync_configured() {
                return Err(fail("Sync isn't set up."));
            }
            a.background_handle().map_err(fail)?
        };
        outcome(sync::run(&mut h))
    }
    pub fn sync_setup(&self, url: String, account: String, password: String, invite: String) -> R<SyncResult> {
        let pw = Zeroizing::new(password);
        let (mut h, dir) = {
            let a = self.a();
            (a.background_handle().map_err(fail)?, a.dir().to_path_buf())
        };
        outcome(sync::setup(&mut h, &dir, &url, &account, &pw, &invite))
    }
    /// Through WebDAV storage; `password` is the storage's.
    pub fn sync_setup_storage(&self, url: String, user: String, password: String) -> R<SyncResult> {
        let pw = Zeroizing::new(password);
        let mut h = self.a().background_handle().map_err(fail)?;
        outcome(sync::setup_storage(&mut h, &url, &user, &pw))
    }
    pub fn sync_sign_in(&self, password: String) -> R<SyncResult> {
        let pw = Zeroizing::new(password);
        let mut h = self.a().background_handle().map_err(fail)?;
        let (out, switch) = sync::sign_in(&mut h, &pw);
        drop(h);
        let done = outcome(out)?;
        let Some(s) = switch else { return Ok(done) };
        self.a().apply_switch(&s).map_err(fail)?;
        self.sync_now()?;
        Ok(done)
    }
    pub fn sync_disable(&self) {
        self.a().sync_disable()
    }
    /// This phone's reminder plan, sealed; empty while locked.
    pub fn plan(&self) -> Vec<u8> {
        self.a().vault().and_then(sync::plan).unwrap_or_default()
    }
    /// Access for reminders while locked: keep it in secure storage.
    pub fn plan_access(&self, titles: bool) -> R<String> {
        let h = self.a().background_handle().map_err(fail)?;
        sync::plan_access(&h, titles).map_err(fail)
    }
    /// A new phone: downloads the vault from the server and opens it.
    /// Returns the message to show.
    pub fn join_from_server(&self, url: String, account: String, password: String) -> R<String> {
        let pw = Zeroizing::new(password);
        self.join(|dir| sync::join(dir, &url, &account, &pw))
    }
    /// The same from WebDAV storage. `password` is the vault's.
    pub fn join_from_storage(&self, url: String, user: String, storage_password: String, password: String) -> R<String> {
        let (storage, pw) = (Zeroizing::new(storage_password), Zeroizing::new(password));
        self.join(|dir| sync::join_storage(dir, &url, &user, &storage, &pw))
    }
}

impl PimApp {
    fn join(&self, fetch: impl FnOnce(&std::path::Path) -> Result<(pim_core::Vault, String), String>) -> R<String> {
        let dir = {
            let a = self.a();
            if a.is_unlocked() || a.vault_exists() {
                return Err(fail("This phone already has a vault."));
            }
            a.dir().to_path_buf()
        };
        let (vault, msg) = fetch(&dir).map_err(fail)?;
        self.a().set_vault(vault);
        Ok(msg)
    }
}

/// 24 new words for a recovery key. They open nothing until set_recovery_key.
#[uniffi::export]
pub fn new_recovery_words() -> String {
    pim_app::recovery::new_words().to_string()
}

// ── reminders while the vault is locked (no vault needed) ──

#[derive(uniffi::Enum)]
pub enum PlanFetch {
    /// Use this plan from now on.
    New { plan: Vec<u8> },
    /// The current plan stands.
    Same,
    /// No answer from the server; try again later.
    Offline,
    /// The access ended: ask for a new one after the next unlock.
    Ended,
}

#[uniffi::export]
pub fn plan_fetch(access: String, current: Vec<u8>) -> PlanFetch {
    let Some(a) = Access::from_json(&access) else { return PlanFetch::Ended };
    match sync::plan_fetch(&a, &current) {
        Ok(Some(plan)) => PlanFetch::New { plan },
        Ok(None) => PlanFetch::Same,
        Err(e) if sync::is_signed_out(&e) => PlanFetch::Ended,
        Err(_) => PlanFetch::Offline,
    }
}

/// {"items": […], "next": ms} in time zone `zone`, or "".
#[uniffi::export]
pub fn plan_read(access: String, plan: Vec<u8>, zone: String) -> String {
    Access::from_json(&access).map(|a| a.read(&plan, &zone)).unwrap_or_default()
}

#[uniffi::export]
pub fn plan_release(access: String) {
    if let Some(a) = Access::from_json(&access) {
        sync::plan_release(&a);
    }
}
