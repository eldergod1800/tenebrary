//! `pim-app` for the browser version (`apps/web`). It runs in a web worker,
//! where a call may take its time and wait for the server. The vault is only
//! ever in the worker's memory: locking ends the worker.
#![cfg(target_family = "wasm")]

#[cfg(feature = "demo")]
mod demo;

use std::cell::RefCell;

use pim_app::{sync, App};
use serde_json::Value;
use wasm_bindgen::prelude::*;
use zeroize::Zeroizing;

const DIR: &str = "/vault";

thread_local! {
    static APP: RefCell<App> = RefCell::new(App::new(DIR, "/cache"));
}

type R = Result<String, String>;

fn err(e: String) -> JsValue {
    JsValue::from_str(&e)
}

/// Signs in and gets everything. `before`: what [`device`] returned at the
/// end of the last visit, or "".
#[wasm_bindgen]
pub fn sign_in(url: &str, account: &str, password: String, before: &str) -> Result<(), JsValue> {
    let pw = Zeroizing::new(password);
    let v = sync::join_browser(std::path::Path::new(DIR), url, account, &pw, before).map_err(err)?;
    APP.with_borrow_mut(|a| a.set_vault(v));
    Ok(())
}

#[wasm_bindgen]
pub fn device() -> String {
    APP.with_borrow(|a| a.vault().map(sync::browser_device).unwrap_or_default())
}

/// One sync round → its message.
#[wasm_bindgen]
pub fn sync_now() -> Result<String, JsValue> {
    APP.with_borrow_mut(|a| {
        let v = a.vault_mut().ok_or("Locked.")?;
        sync::run(v).map(|(r, message)| {
            serde_json::json!({ "message": message, "changed": r.changed > 0 || r.conflicts > 0 }).to_string()
        })
    })
    .map_err(err)
}

/// The server ended the session: signs in again and keeps what isn't sent yet.
#[wasm_bindgen]
pub fn sign_in_again(password: String) -> Result<(), JsValue> {
    let pw = Zeroizing::new(password);
    APP.with_borrow_mut(|a| match sync::sign_in(a.vault_mut().ok_or("Locked.")?, &pw) {
        // Everything is fetched anew under the new key.
        (Ok(_), Some(_)) => Err("Your password was changed on another device. Copy anything you just wrote here, then lock and sign in with the new password.".to_string()),
        (r, _) => r.map(|_| ()),
    })
    .map_err(err)
}

/// Ends the session on the server. The worker is thrown away next.
#[wasm_bindgen]
pub fn sign_out() {
    APP.with_borrow_mut(|a| {
        if let Some(v) = a.vault() {
            sync::end_session(v);
        }
        a.lock();
    })
}

/// An attachment's content, fetched from the server the first time.
#[wasm_bindgen]
pub fn file(blob: &str) -> Result<Vec<u8>, JsValue> {
    APP.with_borrow_mut(|a| {
        #[cfg(not(feature = "demo"))]   // there, everything is already here
        sync::fetch_blob(a.vault_mut().ok_or("Locked.")?, blob)?;
        a.read_file(blob)
    })
    .map_err(err)
}

#[wasm_bindgen]
pub fn add_file(bytes: &[u8], name: &str) -> Result<String, JsValue> {
    APP.with_borrow_mut(|a| a.add_file_bytes(bytes, name)).map_err(err)
}

/// Everything else: `args` is a JSON array. The answers are those of
/// [`App`], mostly JSON.
#[wasm_bindgen]
pub fn call(name: &str, args: &str) -> Result<String, JsValue> {
    let args: Vec<Value> = serde_json::from_str(args).map_err(|e| err(e.to_string()))?;
    APP.with_borrow_mut(|a| run(a, name, &args)).map_err(err)
}

fn run(a: &mut App, name: &str, args: &[Value]) -> R {
    let s = |i: usize| args.get(i).and_then(Value::as_str).unwrap_or_default();
    let on = |i: usize| args.get(i).and_then(Value::as_bool).unwrap_or(false);
    let n = |i: usize| args.get(i).and_then(Value::as_u64).unwrap_or(0);
    let done = |r: Result<(), String>| r.map(|()| String::new());
    Ok(match name {
        "about" => pim_app::about::about(),
        "set_display" => {
            pim_app::set_display(on(0), n(1) as u8);
            String::new()
        }
        "is_password" => a.vault().ok_or("Locked.")?.is_password(s(0)).map_err(|e| e.to_string())?.to_string(),
        "sync_info" => a.sync_info(),
        // notes and memos
        "list_items" => a.list_items(s(0), s(1), on(2)),
        "list_notes" => a.list_notes(s(0), s(1)),
        "note_folders" => a.note_folders(),
        "folder_colors" => a.folder_colors(n(0) as usize),
        "add_folder" => a.add_folder(s(0))?,
        "set_folder" => done(a.set_folder(s(0), s(1)))?,
        "create_item" => a.create_item(s(0), s(1))?,
        "capture_memo" => a.capture_memo(s(0))?,
        "note_blocks" => a.note_blocks(s(0)),
        "save_note_blocks" => a.save_note_blocks(s(0), s(1), s(2))?.to_string(),
        "set_flag" => done(a.set_flag(s(0), s(1), s(2)))?,
        // to-dos
        "task_overview" => a.task_overview(),
        "list_tasks" => a.list_tasks(s(0), s(1)),
        "quick_add_task" => a.quick_add_task(s(0), s(1))?,
        "set_task_done" => a.set_task_done(s(0), on(1))?,
        "task_detail" => a.task_detail(s(0)),
        "update_task" => done(a.update_task(s(0), s(1)))?,
        "parse_due" => a.parse_due(s(0)),
        "parse_repeat" => a.parse_repeat(s(0)),
        "add_subtask" => a.add_subtask(s(0), s(1))?,
        "clear_ticked" => a.clear_ticked(s(0))?.to_string(),
        // habits
        "habit_overview" => a.habit_overview(),
        "list_habits" => a.list_habits(s(0), s(1)),
        "habit_detail" => a.habit_detail(s(0), n(1) as i32),
        "create_habit" => a.create_habit(s(0))?,
        "habit_check" => done(a.habit_check(s(0), s(1), s(2), s(3)))?,
        "update_habit" => done(a.update_habit(s(0), s(1)))?,
        // journal
        "journal_overview" => a.journal_overview(),
        "list_journal" => a.list_journal(s(0), s(1)),
        "create_journal_entry" => a.create_journal_entry(s(0))?,
        "journal_entry" => a.journal_entry(s(0)),
        "update_journal" => done(a.update_journal(s(0), s(1)))?,
        // important dates
        "date_overview" => a.date_overview(),
        "list_dates" => a.list_dates(s(0), s(1)),
        "date_detail" => a.date_detail(s(0)),
        "create_date" => a.create_date(s(0))?,
        "update_date" => done(a.update_date(s(0), s(1)))?,
        // trash
        "delete_item" => done(a.delete_item(s(0)))?,
        "restore_item" => done(a.restore_item(s(0)))?,
        "purge_item" => done(a.purge_item(s(0)))?,
        "trash_items" => a.trash_items(),
        _ => return Err(format!("unknown call: {name}")),
    })
}
