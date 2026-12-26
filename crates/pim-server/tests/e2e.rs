//! Two devices syncing through a real pim-server on localhost.

use pim_core::crypto::KdfParams;
use pim_core::model::{Block, Item, RichDoc, Section, Span};
use pim_core::store::Vault;
use pim_sync::{change_password, connect, join, receive, sync, Error, HttpTarget, Target};
use uuid::Uuid;

fn tmp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("pim-e2e-{name}-{}", Uuid::now_v7()))
}

/// Starts a server on a free port; returns its URL and storage.
fn start_server() -> (String, pim_server::db::Store, std::path::PathBuf) {
    let dir = tmp("server");
    let store = pim_server::db::Store::open(&dir).unwrap();
    let app = pim_server::api::router(store.clone());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async move {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send(l.local_addr().unwrap()).unwrap();
            axum::serve(l, app).await.unwrap();
        });
    });
    (format!("http://{}", rx.recv().unwrap()), store, dir)
}

fn blob_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let (mut stack, mut out) = (vec![dir.join("blobs")], Vec::new());
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() { stack.push(p) } else { out.push(p) }
        }
    }
    out
}

const PW: &str = "test-password";

/// The server sends a big log in parts; a caller sees it as one, since it
/// takes a short answer as the end of the log.
#[test]
fn a_big_log_arrives_whole() {
    let (url, store, _) = start_server();
    let t = HttpTarget::new(&url, "me").unwrap();
    t.register(&store.invite("me").unwrap(), PW).unwrap();
    let d = Uuid::now_v7();
    for seq in 1..=5 {
        t.append(d, seq, &vec![seq as u8; 12 << 20]).unwrap();
    }
    let seqs = |after, limit| t.read_log(d, after, limit).unwrap().into_iter().map(|(s, b)| {
        assert!(b.len() == 12 << 20 && b[0] as u64 == s);
        s
    }).collect::<Vec<_>>();
    assert_eq!(seqs(0, 500), [1, 2, 3, 4, 5]);
    assert_eq!(seqs(1, 3), [2, 3, 4], "never more than asked for");
    assert!(seqs(5, 500).is_empty());
}

#[test]
fn two_devices_through_the_server() {
    let (url, store, dir) = start_server();
    assert!(HttpTarget::new("http://example.com", "me").is_err(), "plain http only for localhost");

    // Device A: register with an invite, connect, sync.
    let invite = store.invite("me").unwrap();
    let mut a = Vault::create_with_kdf(tmp("a"), PW, KdfParams::insecure_for_tests()).unwrap();
    let ta = HttpTarget::new(&url, "me").unwrap();
    ta.register(&invite, PW).unwrap();
    connect(&mut a, &ta).unwrap();
    let mut note = Item::new(Section::Note, "Shopping");
    let pic = a.put_blob(b"jpeg").unwrap();
    note.body = RichDoc {
        blocks: vec![
            Block::Paragraph { content: vec![Span::plain("eggs")] },
            Block::Image { blob: pic.clone(), alt: String::new(), width: None },
        ],
    };
    a.put(&mut note).unwrap();
    let r = sync(&mut a, &ta).unwrap();
    assert_eq!((r.sent, r.blobs_up), (1, 1), "{r:?}");

    // Device B: wrong password refused; right password signs in and joins.
    let tb = HttpTarget::new(&url, "me").unwrap();
    assert!(matches!(tb.sign_in("wrong-password-here"), Err(Error::Unauthorized)));
    tb.sign_in(PW).unwrap();
    let dir_b = tmp("b");
    join(&dir_b, &tb).unwrap();
    let mut b = Vault::open(&dir_b, PW).unwrap();
    let r = sync(&mut b, &tb).unwrap();
    assert_eq!((r.received, r.blobs_down), (1, 1), "{r:?}");
    assert_eq!(b.get(note.id).unwrap().title, "Shopping");
    assert_eq!(b.get_blob(&pic).unwrap(), b"jpeg");

    // An edit on B shows up on A; the saved token keeps working.
    let mut n = b.get(note.id).unwrap();
    n.title = "Shopping list".into();
    b.put(&mut n).unwrap();
    sync(&mut b, &tb).unwrap();
    let ta2 = HttpTarget::with_token(&url, "me", &ta.token().unwrap()).unwrap();
    let r = sync(&mut a, &ta2).unwrap();
    assert_eq!(r.changed, 1);
    assert_eq!(a.get(note.id).unwrap().title, "Shopping list");

    // Password change on A: the server switches to a new key in one step,
    // and signs B out.
    let new_pw = "the-new-vault-passphrase-7";
    let old_header = a.header_bytes().unwrap();
    let old_files = blob_files(&dir);
    let auth = || Some(HttpTarget::new_auth(new_pw).unwrap());
    let plan_token = ta2.new_plan_token().unwrap().unwrap();
    change_password(&mut a, &ta2, new_pw, auth()).unwrap().apply(&mut a).unwrap();
    assert_eq!(sync(&mut a, &ta2).unwrap().sent, 0);
    assert!(HttpTarget::with_token(&url, "me", &plan_token).unwrap().get_plan().is_err());
    assert!(blob_files(&dir).iter().all(|f| !old_files.contains(f)));
    assert!(matches!(sync(&mut b, &tb), Err(Error::Unauthorized)));
    assert!(tb.sign_in(PW).is_err());
    tb.sign_in(new_pw).unwrap();
    // Before B has the new key it can neither read nor write there, whatever
    // it tries; an app that doesn't know of such keys sends no epoch at all.
    tb.set_epoch(0);
    assert!(tb.devices().is_err());
    assert!(tb.append(b.device_id(), 1, b"old").is_err());
    assert!(tb.put_header(&old_header).is_err());
    let (kdf, key) = HttpTarget::new_auth(PW).unwrap();
    assert!(tb.set_auth(&kdf, &key).is_err());
    let late = Item::new(Section::Note, "Written before B knew");
    b.put(&mut late.clone()).unwrap();
    assert!(matches!(sync(&mut b, &tb), Err(Error::PasswordChanged)));
    receive(&b, &tb, new_pw).unwrap().unwrap().apply(&mut b).unwrap();
    let r = sync(&mut b, &tb).unwrap();
    assert_eq!((r.sent, r.unreadable), (1, 0), "{r:?}");
    assert_eq!(sync(&mut a, &ta2).unwrap().changed, 1);
    b.delete(late.id).unwrap();
    b.purge(late.id).unwrap();
    sync(&mut b, &tb).unwrap();
    let tc = HttpTarget::new(&url, "me").unwrap();
    assert!(tc.sign_in(PW).is_err());
    tc.sign_in(new_pw).unwrap();
    let dir_c = tmp("c");
    join(&dir_c, &tc).unwrap();
    let mut c = Vault::open(&dir_c, new_pw).unwrap();
    sync(&mut c, &tc).unwrap();
    assert_eq!(c.get(note.id).unwrap().title, "Shopping list");

    // Signed out: refused until signing in again.
    tb.sign_out().unwrap();
    assert!(matches!(sync(&mut b, &tb), Err(Error::Unauthorized)));

    let accts = store.accounts().unwrap();
    assert_eq!((accts.len(), accts[0].blobs), (1, 1));

    // The server holds nothing readable: scan every file it wrote.
    let mut stack = vec![dir];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let bytes = std::fs::read(&p).unwrap();
            for secret in [&b"Shopping"[..], b"eggs", b"jpeg"] {
                assert!(!bytes.windows(secret.len()).any(|w| w == secret), "{:?} readable in {}", std::str::from_utf8(secret), p.display());
            }
        }
    }
}

/// A to-do moved on the desktop reaches a phone whose vault is locked.
#[test]
fn reminders_reach_a_locked_phone() {
    use pim_app::{reminders::Access, sync, App};
    let (url, store, dir) = start_server();
    let invite = store.invite("me").unwrap();
    let items = |json: &str| serde_json::from_str::<serde_json::Value>(json).unwrap()["items"].as_array().unwrap().clone();

    let mut desktop = App::new(tmp("desk"), tmp("desk-cache"));
    desktop.set_vault(Vault::create_with_kdf(desktop.dir(), PW, KdfParams::insecure_for_tests()).unwrap());
    let mut h = desktop.background_handle().unwrap();
    sync::setup(&mut h, desktop.dir(), &url, "me", PW, &invite).unwrap();
    let day = |n: i64| pim_app::today().checked_add(jiff::Span::new().days(n)).unwrap().to_string();
    let due = |d: String| serde_json::json!({ "due": { "date": d, "time": "17:00" }, "reminders": [0] }).to_string();
    let id = desktop.quick_add_task("Email the vet", "view:inbox").unwrap();
    desktop.update_task(&id, &due(day(1))).unwrap();
    sync::run(&mut h).unwrap();

    // The phone signs in, allows reminders while locked, then locks.
    let (v, _) = sync::join(&tmp("phone"), &url, "me", PW).unwrap();
    let access = Access::from_json(&sync::plan_access(&v, true).unwrap()).unwrap();
    let mine = sync::plan(&v).unwrap();
    drop(v);
    let got = items(&access.read(&mine, ""));
    assert_eq!((got.len(), got[0]["wall"].as_str().unwrap()), (1, format!("{}T17:00", day(1)).as_str()));

    // Moved on the desktop: the locked phone gets the new day.
    desktop.update_task(&id, &due(day(2))).unwrap();
    sync::run(&mut h).unwrap();
    let new = sync::plan_fetch(&access, &mine).unwrap().expect("a new plan");
    let got = items(&access.read(&new, ""));
    assert_eq!((got.len(), got[0]["wall"].as_str().unwrap()), (1, format!("{}T17:00", day(2)).as_str()));
    assert_eq!(got[0]["title"], "Email the vet");
    assert!(sync::plan_fetch(&access, &new).unwrap().is_none(), "nothing newer");

    // Done on the desktop: no reminder any more.
    desktop.set_task_done(&id, true).unwrap();
    sync::run(&mut h).unwrap();
    let new = sync::plan_fetch(&access, &new).unwrap().expect("a new plan");
    assert!(items(&access.read(&new, "")).is_empty());

    // Access ended: the phone is told to ask again.
    sync::plan_release(&access);
    assert!(sync::is_signed_out(&sync::plan_fetch(&access, &new).unwrap_err()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn tidying_through_the_server() {
    let (url, store, _) = start_server();
    let invite = store.invite("me").unwrap();
    let mut a = Vault::create_with_kdf(tmp("a"), PW, KdfParams::insecure_for_tests()).unwrap();
    let ta = HttpTarget::new(&url, "me").unwrap();
    ta.register(&invite, PW).unwrap();
    connect(&mut a, &ta).unwrap();
    let mut n = Item::new(Section::Note, "v0");
    a.put(&mut n).unwrap();
    sync(&mut a, &ta).unwrap();
    let tb = HttpTarget::new(&url, "me").unwrap();
    tb.sign_in(PW).unwrap();
    let dir_b = tmp("b");
    join(&dir_b, &tb).unwrap();
    let mut b = Vault::open(&dir_b, PW).unwrap();
    sync(&mut b, &tb).unwrap();
    for i in 1..=20 {
        n.title = format!("v{i}");
        a.put(&mut n).unwrap();
        sync(&mut a, &ta).unwrap();
    }
    assert_eq!(pim_sync::tidy(&a, &ta).unwrap(), Some(20));
    assert_eq!(store.accounts().unwrap()[0].records, 1);
    let r = sync(&mut b, &tb).unwrap();
    assert_eq!((r.received, r.conflicts), (1, 0), "{r:?}");
    assert_eq!(b.get(n.id).unwrap().title, "v20");

    // Never the last one, all or none, and only when signed in.
    let id = store.session(&ta.token().unwrap()).unwrap().unwrap();
    n.title = "v21".into();
    a.put(&mut n).unwrap();
    sync(&mut a, &ta).unwrap();
    assert!(ta.remove_records(a.device_id(), &[21, 22]).is_err());
    assert_eq!(store.remove_records(id, a.device_id(), &[21], 7).unwrap(), None, "for another key");
    assert_eq!(store.accounts().unwrap()[0].records, 2);
    assert!(HttpTarget::with_token(&url, "me", &"0".repeat(64)).unwrap().remove_records(a.device_id(), &[21]).is_err());

    // A new password compares how far each log was read: still works.
    let new_pw = "the-new-vault-passphrase-7";
    pim_sync::tidy(&a, &ta).unwrap();
    change_password(&mut a, &ta, new_pw, Some(HttpTarget::new_auth(new_pw).unwrap())).unwrap().apply(&mut a).unwrap();
    assert_eq!(sync(&mut a, &ta).unwrap().sent, 0);
    assert_eq!(a.get(n.id).unwrap().title, "v21");
}
