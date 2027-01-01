//! The QObject that QML talks to. Everything crosses the bridge as QString
//! (JSON for structured data) to keep the C++ surface small.

use std::path::PathBuf;
use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use pim_app::{App, Res};
use pim_core::Vault;
use serde_json::{json, Value};
use uuid::Uuid;
use zeroize::Zeroizing;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cpp/theme.h");
        /// Applies the Ink colors and font to the whole app (see theme.h).
        fn pim_apply_ink(scheme_path: &QString);
        include!("cpp/desktop.h");
        /// Hands over to an instance that is already running; true = done,
        /// this process should exit (see desktop.h).
        fn pim_hand_over(request: &QString, token: &QString, instance: &QString) -> bool;
        /// Says which .desktop file is ours (see desktop.h).
        fn pim_desktop_file();
        /// Lets the desktop's portal find out who we are (see desktop.h).
        fn pim_meet_portal();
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

        /// A password change that `change_password` accepted ended.
        #[qsignal]
        fn password_finished(self: Pin<&mut Backend>, ok: bool, message: QString);

        /// A web clip arrived while the vault is locked.
        #[qsignal]
        fn clip_waiting(self: Pin<&mut Backend>);
        /// Web clipper: listen again if it was turned on before.
        #[qinvokable]
        fn clipper_start(self: Pin<&mut Backend>);
        /// JSON {enabled, paired, running, port, error}.
        #[qinvokable]
        fn clipper_info(self: &Backend) -> QString;
        #[qinvokable]
        fn clipper_enable(self: Pin<&mut Backend>, on: bool);
        /// Makes a new pairing code and returns it (it's not kept).
        #[qinvokable]
        fn clipper_new_code(self: Pin<&mut Backend>) -> QString;
        /// Stores clips that came while locked; returns how many.
        #[qinvokable]
        fn save_waiting_clips(self: Pin<&mut Backend>) -> i32;

        /// JSON {configured, kind ("server"|"folder"), url, account, lastOk
        /// (ms), lastMessage, lastError, needsSignIn, pending}.
        #[qinvokable]
        fn sync_info(self: &Backend) -> QString;
        /// Starts syncing this vault. url: https://… (then account +
        /// password; invite non-empty = create the account) or a folder path.
        /// Result arrives as syncFinished.
        #[qinvokable]
        fn sync_setup(self: Pin<&mut Backend>, url: &QString, account: &QString, password: &QString, invite: &QString);
        #[qinvokable]
        fn sync_setup_storage(self: Pin<&mut Backend>, url: &QString, user: &QString, password: &QString);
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
        #[qinvokable]
        fn join_from_storage(self: Pin<&mut Backend>, url: &QString, user: &QString, storage_password: &QString, password: &QString);

        /// The vault is about to lock: save what is being typed.
        #[qsignal]
        fn about_to_lock(self: Pin<&mut Backend>);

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
        /// {on, created (ms)}; also while locked.
        #[qinvokable]
        fn recovery_info(self: &Backend) -> QString;
        /// 24 words that open nothing until `set_recovery_key`.
        #[qinvokable]
        fn new_recovery_words(self: &Backend) -> QString;
        #[qinvokable]
        fn set_recovery_key(self: Pin<&mut Backend>, password: &QString, words: &QString) -> bool;
        #[qinvokable]
        fn remove_recovery_key(self: Pin<&mut Backend>) -> bool;
        /// Opens the vault with its recovery key and a new password, in the
        /// background; ends with `recovery_finished`.
        #[qinvokable]
        fn recover(self: Pin<&mut Backend>, words: &QString, new_password: &QString, stop_sync: bool);
        /// Not ok with `sync_refused`: the words are right, but the server
        /// didn't take the new password, so nothing changed.
        #[qsignal]
        fn recovery_finished(self: Pin<&mut Backend>, ok: bool, sync_refused: bool, message: QString);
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
        /// JSON {"main folder": color number below `palette`}.
        #[qinvokable]
        fn folder_colors(self: &Backend, palette: i32) -> QString;
        #[qinvokable]
        fn set_folder_color(self: Pin<&mut Backend>, name: &QString, color: i32) -> bool;
        /// JSON array of the list folders folded in the sidebar.
        #[qinvokable]
        fn folded_lists(self: &Backend) -> QString;
        #[qinvokable]
        fn set_list_folded(self: Pin<&mut Backend>, path: &QString, folded: bool) -> bool;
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
        /// JSON array of top-level tasks with their subtasks nested inside.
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
        /// Folds a task's subtasks away in the list, or shows them again.
        #[qinvokable]
        fn set_task_collapsed(self: Pin<&mut Backend>, id: &QString, collapsed: bool) -> bool;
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
        /// [{id,title,body,at}], oldest first.
        #[qinvokable]
        fn due_reminders(self: &Backend, since_ms: f64, now_ms: f64) -> QString;
        /// The next two weeks': JSON {items:[{id,title,body,at}], next}.
        #[qinvokable]
        fn upcoming_reminders(self: &Backend, after_ms: f64) -> QString;
        /// Reminders up to when (ms) were already shown here; 0 = unknown.
        #[qinvokable]
        fn reminders_seen(self: &Backend) -> f64;
        #[qinvokable]
        fn set_reminders_seen(self: &Backend, ms: f64);
        /// Version, license and donation link for the About page (JSON).
        #[qinvokable]
        fn about(self: &Backend) -> QString;
        /// "fri 5pm" → {"date","time","text"} or null.
        #[qinvokable]
        fn parse_due(self: &Backend, text: &QString) -> QString;
        /// How times and weeks are shown. `first_day`: 0 = Sunday.
        #[qinvokable]
        fn set_display(self: Pin<&mut Backend>, clock24: bool, first_day: i32);
        /// "9:15 PM" → "21:15"; "" if it isn't a time.
        #[qinvokable]
        fn parse_time(self: &Backend, text: &QString) -> QString;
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
        fn set_shopping_list(self: Pin<&mut Backend>, name: &QString, on: bool) -> bool;
        /// Ticked items of a shopping list go to the trash. How many, or "".
        #[qinvokable]
        fn clear_ticked(self: Pin<&mut Backend>, list: &QString) -> QString;
        #[qinvokable]
        fn trash_items(self: &Backend) -> QString;
        /// Creates an item; returns its id.
        #[qinvokable]
        fn create_item(self: Pin<&mut Backend>, section: &QString, title: &QString) -> QString;
        /// Saves what was typed in the memo quick box; returns the memo's id.
        #[qinvokable]
        fn capture_memo(self: Pin<&mut Backend>, typed: &QString) -> QString;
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
        /// Encrypts any file into the vault; JSON {blob, name, size}, or "".
        #[qinvokable]
        fn add_file(self: Pin<&mut Backend>, path: &QString) -> QString;
        /// JSON {here, size, program} of an attached file.
        #[qinvokable]
        fn file_info(self: &Backend, blob: &QString, name: &QString) -> QString;
        /// Path of a readable copy, gone on lock and exit; "" on failure.
        #[qinvokable]
        fn open_file(self: Pin<&mut Backend>, blob: &QString, name: &QString) -> QString;
        #[qinvokable]
        fn save_file(self: Pin<&mut Backend>, blob: &QString, path: &QString) -> bool;
        #[qinvokable]
        fn file_save_name(self: &Backend, name: &QString) -> QString;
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

        // ── notes → journal ──
        /// Notes in a folder ("*": all; subfolders too if asked) with the day each
        /// would get: [{id,title,preview,folder,date,dateText,from}]
        #[qinvokable]
        fn journal_candidates(self: &Backend, folder: &QString, subfolders: bool, query: &QString) -> QString;
        /// ids: JSON array. Returns how many were moved, or -1.
        #[qinvokable]
        fn move_to_journal(self: Pin<&mut Backend>, ids: &QString) -> i32;
        /// Puts the last moved ones back. Returns how many, or -1.
        #[qinvokable]
        fn undo_move_to_journal(self: Pin<&mut Backend>) -> i32;
        #[qinvokable]
        fn can_undo_move(self: &Backend) -> bool;
        /// What to ask before moving an item to a section; "" = nothing.
        #[qinvokable]
        fn move_warning(self: &Backend, id: &QString, section: &QString) -> QString;
        /// To another section, folder or list (`place`).
        #[qinvokable]
        fn move_item(self: Pin<&mut Backend>, id: &QString, section: &QString, place: &QString) -> bool;
        #[qinvokable]
        fn undo_move_item(self: Pin<&mut Backend>, id: &QString) -> bool;
        /// The section an item is in now ("" if gone): a link may be older.
        #[qinvokable]
        fn section_of(self: &Backend, id: &QString) -> QString;

        // ── Important dates ──
        /// {"all","soon","birthday","anniversary","death","event"}
        #[qinvokable]
        fn date_overview(self: &Backend) -> QString;
        /// scope: "all" | "soon" | a kind. What comes next is first.
        #[qinvokable]
        fn list_dates(self: &Backend, scope: &QString, query: &QString) -> QString;
        #[qinvokable]
        fn date_detail(self: &Backend, id: &QString) -> QString;
        /// "Mom's birthday 3/14/1958" → id
        #[qinvokable]
        fn create_date(self: Pin<&mut Backend>, line: &QString) -> QString;
        /// patch keys: title, description, date (as typed), kind, yearly,
        /// reminders ([days ahead]), time, tags.
        #[qinvokable]
        fn update_date(self: Pin<&mut Backend>, id: &QString, patch: &QString) -> bool;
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
    /// The vault and everything the screens ask of it (shared with Android).
    pub(crate) app: App,
    pub(crate) clips: crate::clipping::Clips,
}

impl Default for BackendRust {
    fn default() -> Self {
        let dir = vault_dir();
        let ram = picture_base();
        BackendRust {
            unlocked: false,
            vault_exists: dir.join("vault.json").exists(),
            last_error: QString::default(),
            revision: 0,
            vault_path: QString::from(dir.display().to_string().as_str()),
            key_busy: false,
            sync_busy: false,
            app: App::new(dir, ram),
            clips: Default::default(),
        }
    }
}

impl Drop for BackendRust {
    fn drop(&mut self) {
        self.app.lock();
    }
}

/// Decrypted images live only in RAM ($XDG_RUNTIME_DIR is a per-user
/// tmpfs), in a 0700 folder removed on lock and exit.
///
/// A Flatpak has its own runtime folder, except `app/<id>`: only from there
/// can other programs open an attached file.
fn picture_base() -> PathBuf {
    let Some(run) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) else { return std::env::temp_dir() };
    match std::env::var_os("FLATPAK_ID") {
        Some(id) => run.join("app").join(id),
        None => run,
    }
}

/// The app quits without locking first.
pub(crate) fn clear_pictures() {
    pim_app::clear_pictures(&vault_dir(), &picture_base());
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

pub(crate) fn q(s: &str) -> QString {
    QString::from(s)
}

fn s(x: &QString) -> String {
    x.to_string()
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

    /// A change's result: bump on success, lastError on failure.
    fn done<T>(mut self: Pin<&mut Self>, r: Res<T>) -> Option<T> {
        match r {
            Ok(v) => {
                self.as_mut().bump();
                Some(v)
            }
            Err(e) => {
                self.fail(e);
                None
            }
        }
    }

    fn act(mut self: Pin<&mut Self>, f: impl FnOnce(&mut App) -> Res<()>) -> bool {
        let r = f(&mut self.as_mut().rust_mut().app);
        self.done(r).is_some()
    }

    fn act_s(mut self: Pin<&mut Self>, f: impl FnOnce(&mut App) -> Res<String>) -> QString {
        let r = f(&mut self.as_mut().rust_mut().app);
        self.done(r).map(|v| q(&v)).unwrap_or_default()
    }

    pub(crate) fn opened(mut self: Pin<&mut Self>, v: Vault) {
        self.as_mut().rust_mut().app.set_vault(v);
        self.as_mut().set_last_error(QString::default());
        self.as_mut().set_vault_exists(true);
        self.as_mut().set_unlocked(true);
        self.bump();
    }

    fn after_open(mut self: Pin<&mut Self>, r: Res<()>) -> bool {
        match r {
            Ok(()) => {
                self.as_mut().set_last_error(QString::default());
                self.as_mut().set_vault_exists(true);
                self.as_mut().set_unlocked(true);
                self.bump();
                true
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn create_vault(mut self: Pin<&mut Self>, password: &QString) -> bool {
        let pw = Zeroizing::new(s(password));
        let r = self.as_mut().rust_mut().app.create_vault(&pw);
        self.after_open(r)
    }

    pub fn unlock(mut self: Pin<&mut Self>, password: &QString) -> bool {
        let pw = Zeroizing::new(s(password));
        let r = self.as_mut().rust_mut().app.unlock(&pw);
        self.after_open(r)
    }

    pub fn lock(mut self: Pin<&mut Self>) {
        if self.app.is_unlocked() {
            self.as_mut().about_to_lock();
        }
        self.as_mut().rust_mut().app.lock();
        self.as_mut().set_unlocked(false);
        self.bump();
    }

    // ── recovery key ──

    pub fn recovery_info(&self) -> QString {
        q(&self.app.recovery_info())
    }

    pub fn new_recovery_words(&self) -> QString {
        q(&pim_app::recovery::new_words())
    }

    pub fn set_recovery_key(self: Pin<&mut Self>, password: &QString, words: &QString) -> bool {
        let (pw, w) = (Zeroizing::new(s(password)), Zeroizing::new(s(words)));
        self.act(move |a| a.set_recovery_key(&pw, &w))
    }

    pub fn remove_recovery_key(self: Pin<&mut Self>) -> bool {
        self.act(|a| a.remove_recovery_key())
    }

    pub fn recover(mut self: Pin<&mut Self>, words: &QString, new_password: &QString, stop_sync: bool) {
        use pim_app::recovery::{recover, Recovered};
        if *self.sync_busy() || self.app.is_unlocked() {
            return;
        }
        let (w, pw) = (Zeroizing::new(s(words)), Zeroizing::new(s(new_password)));
        let dir = self.app.dir().to_path_buf();
        self.as_mut().set_sync_busy(true);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let res = recover(&dir, &w, &pw, stop_sync);
            let _ = thread.queue(move |mut this: Pin<&mut qobject::Backend>| {
                this.as_mut().set_sync_busy(false);
                match res {
                    Ok(Recovered::Open(v)) => {
                        this.as_mut().opened(*v);
                        this.recovery_finished(true, false, q(""));
                    }
                    Ok(Recovered::SyncRefused(why)) => this.recovery_finished(false, true, q(&why)),
                    Err(e) => this.recovery_finished(false, false, q(&e)),
                }
            });
        });
    }

    // ── security keys (desktop only) ──

    pub fn key_slots(&self) -> QString {
        let slots = Vault::key_slots_at(self.app.dir()).unwrap_or_default();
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
        let dir = self.app.dir().to_path_buf();
        let slots = match Vault::key_slots_at(&dir) {
            Ok(s) if s.iter().any(|s| s.rp_id == crate::fido::RP_ID) => s,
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
        if *self.key_busy() || !self.app.is_unlocked() {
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
                let added = match (res, this.as_mut().rust_mut().app.vault_mut()) {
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
        let res = match self.as_mut().rust_mut().app.vault_mut() {
            Some(v) => v.remove_key_slot(id),
            None => return self.fail("Locked."),
        };
        match res {
            Ok(()) => true,
            Err(e) => self.fail(e),
        }
    }

    // ── notes, memos ──

    pub fn list_items(&self, section: &QString, query: &QString, archived: bool) -> QString {
        q(&self.app.list_items(&s(section), &s(query), archived))
    }
    pub fn list_notes(&self, folder: &QString, query: &QString) -> QString {
        q(&self.app.list_notes(&s(folder), &s(query)))
    }
    pub fn note_folders(&self) -> QString {
        q(&self.app.note_folders())
    }
    pub fn folder_colors(&self, palette: i32) -> QString {
        q(&self.app.folder_colors(palette.max(1) as usize))
    }
    pub fn set_folder_color(self: Pin<&mut Self>, name: &QString, color: i32) -> bool {
        let n = s(name);
        self.act(move |a| a.set_folder_color(&n, color.max(0) as usize))
    }
    pub fn folded_lists(&self) -> QString {
        q(&self.app.folded_lists())
    }
    pub fn set_list_folded(self: Pin<&mut Self>, path: &QString, folded: bool) -> bool {
        let p = s(path);
        self.act(move |a| a.set_list_folded(&p, folded))
    }
    pub fn add_folder(self: Pin<&mut Self>, path: &QString) -> QString {
        let p = s(path);
        self.act_s(move |a| a.add_folder(&p))
    }
    pub fn rename_folder(self: Pin<&mut Self>, from: &QString, to: &QString) -> QString {
        let (f, t) = (s(from), s(to));
        self.act_s(move |a| a.rename_folder(&f, &t))
    }
    pub fn delete_folder(self: Pin<&mut Self>, path: &QString) -> bool {
        let p = s(path);
        self.act(move |a| a.delete_folder(&p))
    }
    pub fn set_folder(self: Pin<&mut Self>, id: &QString, path: &QString) -> bool {
        let (i, p) = (s(id), s(path));
        self.act(move |a| a.set_folder(&i, &p))
    }
    pub fn notes_total(&self) -> i32 {
        self.app.notes_total() as i32
    }
    pub fn create_item(self: Pin<&mut Self>, section: &QString, title: &QString) -> QString {
        let (sec, t) = (s(section), s(title));
        self.act_s(move |a| a.create_item(&sec, &t))
    }
    pub fn capture_memo(self: Pin<&mut Self>, typed: &QString) -> QString {
        let t = s(typed);
        self.act_s(move |a| a.capture_memo(&t))
    }
    pub fn load_item(&self, id: &QString) -> QString {
        q(&self.app.load_item(&s(id)))
    }
    pub fn save_item(mut self: Pin<&mut Self>, id: &QString, title: &QString, html_in: &QString, default_font: &QString) -> bool {
        let r = self.as_mut().rust_mut().app.save_item(&s(id), &s(title), &s(html_in), &s(default_font));
        match r {
            Ok(true) => {
                self.bump();
                true
            }
            Ok(false) => true, // nothing changed
            Err(e) => self.fail(e),
        }
    }
    pub fn set_flag(self: Pin<&mut Self>, id: &QString, key: &QString, value: &QString) -> bool {
        let (i, k, v) = (s(id), s(key), s(value));
        self.act(move |a| a.set_flag(&i, &k, &v))
    }
    pub fn add_image(mut self: Pin<&mut Self>, file_url: &QString) -> QString {
        // Not a change to any item yet: no revision bump.
        match self.as_mut().rust_mut().app.add_image(&s(file_url)) {
            Ok(src) => q(&src),
            Err(e) => {
                self.fail(e);
                QString::default()
            }
        }
    }
    pub fn add_file(mut self: Pin<&mut Self>, path: &QString) -> QString {
        let r = self.as_mut().rust_mut().app.add_file(&s(path), "");
        self.text_or_error(r)
    }
    pub fn file_info(&self, blob: &QString, name: &QString) -> QString {
        q(&self.app.file_info(&s(blob), &s(name)))
    }
    pub fn open_file(self: Pin<&mut Self>, blob: &QString, name: &QString) -> QString {
        let r = self.app.open_file(&s(blob), &s(name));
        self.text_or_error(r)
    }
    pub fn save_file(self: Pin<&mut Self>, blob: &QString, path: &QString) -> bool {
        match self.app.save_file(&s(blob), &s(path)) {
            Ok(()) => true,
            Err(e) => self.fail(e),
        }
    }
    pub fn file_save_name(&self, name: &QString) -> QString {
        q(&self.app.file_save_name(&s(name)))
    }
    fn text_or_error(self: Pin<&mut Self>, r: Result<String, String>) -> QString {
        match r {
            Ok(t) => q(&t),
            Err(e) => {
                self.fail(e);
                QString::default()
            }
        }
    }

    // ── to-dos ──

    pub fn task_overview(&self) -> QString {
        q(&self.app.task_overview())
    }
    pub fn list_tasks(&self, scope: &QString, query: &QString) -> QString {
        q(&self.app.list_tasks(&s(scope), &s(query)))
    }
    pub fn quick_add_task(self: Pin<&mut Self>, line: &QString, scope: &QString) -> QString {
        let (l, sc) = (s(line), s(scope));
        self.act_s(move |a| a.quick_add_task(&l, &sc))
    }
    pub fn set_task_done(self: Pin<&mut Self>, id: &QString, done: bool) -> QString {
        let i = s(id);
        self.act_s(move |a| a.set_task_done(&i, done))
    }
    pub fn set_task_collapsed(self: Pin<&mut Self>, id: &QString, collapsed: bool) -> bool {
        let i = s(id);
        self.act(move |a| a.set_task_collapsed(&i, collapsed))
    }
    pub fn task_detail(&self, id: &QString) -> QString {
        q(&self.app.task_detail(&s(id)))
    }
    pub fn update_task(self: Pin<&mut Self>, id: &QString, patch: &QString) -> bool {
        let (i, p) = (s(id), s(patch));
        self.act(move |a| a.update_task(&i, &p))
    }
    pub fn tasks_calendar(&self, from: &QString, to: &QString) -> QString {
        q(&self.app.tasks_calendar(&s(from), &s(to)))
    }
    pub fn reminders_seen(&self) -> f64 {
        self.app.reminders_seen() as f64
    }

    pub fn set_reminders_seen(&self, ms: f64) {
        self.app.set_reminders_seen(ms as i64)
    }

    pub fn due_reminders(&self, since_ms: f64, now_ms: f64) -> QString {
        q(&self.app.due_reminders(since_ms as i64, now_ms as i64))
    }
    pub fn upcoming_reminders(&self, after_ms: f64) -> QString {
        q(&self.app.upcoming_reminders(after_ms as i64, 14, 500))
    }
    pub fn about(&self) -> QString {
        q(&pim_app::about::about())
    }
    pub fn parse_due(&self, text: &QString) -> QString {
        q(&self.app.parse_due(&s(text)))
    }
    pub fn set_display(self: Pin<&mut Self>, clock24: bool, first_day: i32) {
        pim_app::set_display(clock24, first_day.rem_euclid(7) as u8);
    }
    pub fn parse_time(&self, text: &QString) -> QString {
        q(&pim_app::parse_time(&s(text)))
    }
    pub fn parse_repeat(&self, text: &QString) -> QString {
        q(&self.app.parse_repeat(&s(text)))
    }
    pub fn add_subtask(self: Pin<&mut Self>, parent: &QString, title: &QString) -> QString {
        let (p, t) = (s(parent), s(title));
        if t.trim().is_empty() {
            return QString::default();
        }
        self.act_s(move |a| a.add_subtask(&p, &t))
    }
    pub fn add_task_list(self: Pin<&mut Self>, name: &QString) -> QString {
        let n = s(name);
        self.act_s(move |a| a.add_task_list(&n))
    }
    pub fn rename_task_list(self: Pin<&mut Self>, from: &QString, to: &QString) -> QString {
        let (f, t) = (s(from), s(to));
        self.act_s(move |a| a.rename_task_list(&f, &t))
    }
    pub fn delete_task_list(self: Pin<&mut Self>, name: &QString) -> bool {
        let n = s(name);
        self.act(move |a| a.delete_task_list(&n))
    }
    pub fn set_shopping_list(self: Pin<&mut Self>, name: &QString, on: bool) -> bool {
        let n = s(name);
        self.act(move |a| a.set_shopping_list(&n, on))
    }
    pub fn clear_ticked(self: Pin<&mut Self>, list: &QString) -> QString {
        let l = s(list);
        self.act_s(move |a| a.clear_ticked(&l).map(|n| n.to_string()))
    }

    // ── habits ──

    pub fn habit_overview(&self) -> QString {
        q(&self.app.habit_overview())
    }
    pub fn list_habits(&self, scope: &QString, query: &QString) -> QString {
        q(&self.app.list_habits(&s(scope), &s(query)))
    }
    pub fn habit_detail(&self, id: &QString, weeks: i32) -> QString {
        q(&self.app.habit_detail(&s(id), weeks))
    }
    pub fn create_habit(self: Pin<&mut Self>, title: &QString) -> QString {
        let t = s(title);
        self.act_s(move |a| a.create_habit(&t))
    }
    pub fn habit_check(self: Pin<&mut Self>, id: &QString, date: &QString, action: &QString, value: &QString) -> bool {
        let (i, d, ac, v) = (s(id), s(date), s(action), s(value));
        self.act(move |a| a.habit_check(&i, &d, &ac, &v))
    }
    pub fn update_habit(self: Pin<&mut Self>, id: &QString, patch: &QString) -> bool {
        let (i, p) = (s(id), s(patch));
        self.act(move |a| a.update_habit(&i, &p))
    }

    // ── notes → journal ──

    pub fn journal_candidates(&self, folder: &QString, subfolders: bool, query: &QString) -> QString {
        q(&self.app.journal_candidates(&s(folder), subfolders, &s(query)))
    }
    pub fn move_to_journal(self: Pin<&mut Self>, ids: &QString) -> i32 {
        let i = s(ids);
        self.act_s(move |a| a.move_to_journal(&i).map(|n| n.to_string())).to_string().parse().unwrap_or(-1)
    }
    pub fn undo_move_to_journal(self: Pin<&mut Self>) -> i32 {
        self.act_s(|a| a.undo_move_to_journal().map(|n| n.to_string())).to_string().parse().unwrap_or(-1)
    }
    pub fn move_warning(&self, id: &QString, section: &QString) -> QString {
        q(&self.app.move_warning(&s(id), &s(section)))
    }
    pub fn move_item(self: Pin<&mut Self>, id: &QString, section: &QString, place: &QString) -> bool {
        let (i, sec, p) = (s(id), s(section), s(place));
        self.act(move |a| a.move_item(&i, &sec, &p))
    }
    pub fn undo_move_item(self: Pin<&mut Self>, id: &QString) -> bool {
        let i = s(id);
        self.act(move |a| a.undo_move_item(&i))
    }
    pub fn can_undo_move(&self) -> bool {
        self.app.can_undo_move()
    }
    pub fn section_of(&self, id: &QString) -> QString {
        q(&self.app.section_of(&s(id)))
    }

    // ── important dates ──

    pub fn date_overview(&self) -> QString {
        q(&self.app.date_overview())
    }
    pub fn list_dates(&self, scope: &QString, query: &QString) -> QString {
        q(&self.app.list_dates(&s(scope), &s(query)))
    }
    pub fn date_detail(&self, id: &QString) -> QString {
        q(&self.app.date_detail(&s(id)))
    }
    pub fn create_date(self: Pin<&mut Self>, line: &QString) -> QString {
        let l = s(line);
        self.act_s(move |a| a.create_date(&l))
    }
    pub fn update_date(self: Pin<&mut Self>, id: &QString, patch: &QString) -> bool {
        let (i, p) = (s(id), s(patch));
        self.act(move |a| a.update_date(&i, &p))
    }

    // ── journal ──

    pub fn journal_overview(&self) -> QString {
        q(&self.app.journal_overview())
    }
    pub fn list_journal(&self, scope: &QString, query: &QString) -> QString {
        q(&self.app.list_journal(&s(scope), &s(query)))
    }
    pub fn journal_days(&self, month: &QString) -> QString {
        q(&self.app.journal_days(&s(month)))
    }
    pub fn create_journal_entry(self: Pin<&mut Self>, date: &QString) -> QString {
        let d = s(date);
        self.act_s(move |a| a.create_journal_entry(&d))
    }
    pub fn journal_entry(&self, id: &QString) -> QString {
        q(&self.app.journal_entry(&s(id)))
    }
    pub fn parse_journal_date(&self, text: &QString) -> QString {
        q(&self.app.parse_journal_date(&s(text)))
    }
    pub fn update_journal(self: Pin<&mut Self>, id: &QString, patch: &QString) -> bool {
        let (i, p) = (s(id), s(patch));
        self.act(move |a| a.update_journal(&i, &p))
    }

    // ── trash, links ──

    pub fn delete_item(self: Pin<&mut Self>, id: &QString) -> bool {
        let i = s(id);
        self.act(move |a| a.delete_item(&i))
    }
    pub fn restore_item(self: Pin<&mut Self>, id: &QString) -> bool {
        let i = s(id);
        self.act(move |a| a.restore_item(&i))
    }
    pub fn purge_item(self: Pin<&mut Self>, id: &QString) -> bool {
        let i = s(id);
        self.act(move |a| a.purge_item(&i))
    }
    pub fn empty_trash(self: Pin<&mut Self>) -> bool {
        self.act(|a| a.empty_trash())
    }
    pub fn trash_items(&self) -> QString {
        q(&self.app.trash_items())
    }
    pub fn backlinks(&self, id: &QString) -> QString {
        q(&self.app.backlinks(&s(id)))
    }
    pub fn link_candidates(&self, query: &QString, exclude_id: &QString) -> QString {
        q(&self.app.link_candidates(&s(query), &s(exclude_id)))
    }

    // ── export, import ──

    pub fn export_file_name(&self, section: &QString, format: &QString) -> QString {
        q(&self.app.export_file_name(&s(section), &s(format)))
    }
    pub fn export_to(self: Pin<&mut Self>, section: &QString, format: &QString, path: &QString, password: &QString) -> QString {
        let pw = Zeroizing::new(s(password));
        match self.app.export_to(&s(section), &s(format), &s(path), &pw) {
            Ok(msg) => q(&msg),
            Err(e) => {
                self.fail(e);
                QString::default()
            }
        }
    }
    pub fn import_from(self: Pin<&mut Self>, kind: &QString, path: &QString, password: &QString) -> QString {
        let (k, p, pw) = (s(kind), s(path), Zeroizing::new(s(password)));
        self.act_s(move |a| a.import_from(&k, &p, &pw))
    }
}
