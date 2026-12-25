use super::*;
use pim_core::crypto::KdfParams;
use pim_core::model::{Block, Item, RichDoc, Section, Span};
use std::path::PathBuf;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pim-sync-{name}-{}", Uuid::now_v7()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn para(s: &str) -> RichDoc {
    RichDoc { blocks: vec![Block::Paragraph { content: vec![Span::plain(s)] }] }
}

const PW: &str = "test-password";

fn first_device(target: &FolderTarget) -> Vault {
    let mut v = Vault::create_with_kdf(tmp("dev1"), PW, KdfParams::insecure_for_tests()).unwrap();
    connect(&mut v, target).unwrap();
    v
}

fn join_device(target: &FolderTarget) -> Vault {
    let d = tmp("devN");
    join(&d, target).unwrap();
    Vault::open(&d, PW).unwrap()
}

#[test]
fn new_device_signs_in_and_gets_everything() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    let mut n = Item::new(Section::Note, "Welcome");
    let pic = a.put_blob(b"png bytes").unwrap();
    n.body = RichDoc { blocks: vec![Block::Image { blob: pic.clone(), alt: "x".into(), width: None }] };
    a.put(&mut n).unwrap();
    let mut t = Item::new(Section::Task, "Call mom");
    a.put(&mut t).unwrap();
    a.add_task_list("Family").unwrap();

    let r = sync(&mut a, &target).unwrap();
    assert_eq!((r.sent, r.blobs_up), (3, 1), "{r:?}");
    assert!(target.get_header().unwrap().is_some());

    // Wrong password on the new device: refused.
    let d = tmp("wrongpw");
    join(&d, &target).unwrap();
    assert!(Vault::open(&d, "not-the-password").is_err());

    let mut b = join_device(&target);
    let r = sync(&mut b, &target).unwrap();
    assert_eq!((r.received, r.blobs_down, r.sent), (3, 1, 0), "{r:?}");
    assert_eq!(b.get(n.id).unwrap().title, "Welcome");
    assert_eq!(b.get_blob(&pic).unwrap(), b"png bytes");
    assert!(b.task_lists().unwrap().iter().any(|l| l.0 == "Family"));

    // Nothing to do on either side now.
    assert_eq!(Report { seen: Default::default(), ..sync(&mut a, &target).unwrap() }, Report::default());
    assert_eq!(Report { seen: Default::default(), ..sync(&mut b, &target).unwrap() }, Report::default());

    // Nothing readable on the target.
    for e in walk(&target_root(&target)) {
        let bytes = std::fs::read(&e).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        for secret in ["Welcome", "Call mom", "Family", "png bytes"] {
            assert!(!text.contains(secret), "{secret} readable in {}", e.display());
        }
    }
}

#[test]
fn offline_edits_merge_and_converge() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    let mut n = Item::new(Section::Note, "Plan");
    n.body = para("v1");
    a.put(&mut n).unwrap();
    sync(&mut a, &target).unwrap();
    let mut b = join_device(&target);
    sync(&mut b, &target).unwrap();

    // Both change the body offline.
    let mut x = a.get(n.id).unwrap();
    x.body = para("from A");
    a.put(&mut x).unwrap();
    let mut y = b.get(n.id).unwrap();
    y.body = para("from B");
    y.title = "Plan (B)".into();
    b.put(&mut y).unwrap();

    sync(&mut a, &target).unwrap();
    let rb = sync(&mut b, &target).unwrap();
    assert_eq!(rb.conflicts, 1, "{rb:?}");
    sync(&mut a, &target).unwrap();
    sync(&mut b, &target).unwrap();

    let la = a.list(Section::Note, false).unwrap();
    let lb = b.list(Section::Note, false).unwrap();
    assert_eq!(la.len(), 2);
    assert_eq!(la, lb, "both devices identical");
    let orig = a.get(n.id).unwrap();
    assert_eq!(orig.title, "Plan (B)");
    assert_eq!(orig.body.plain_text().trim(), "from B", "B wrote later");
    assert!(la.iter().any(|i| i.body.plain_text().trim() == "from A" && i.title.contains("conflict copy")));
    // Settled: no more traffic.
    assert_eq!(sync(&mut a, &target).unwrap().sent, 0);
    assert_eq!(sync(&mut b, &target).unwrap().sent, 0);
}

#[test]
fn password_change_reaches_other_devices() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    sync(&mut a, &target).unwrap();
    let mut b = join_device(&target);
    sync(&mut b, &target).unwrap();
    a.change_password("a-brand-new-passphrase-42").unwrap();
    sync(&mut a, &target).unwrap();
    let r = sync(&mut b, &target).unwrap();
    assert!(r.header_updated);
    // A third device signs in with the new password only.
    let d = tmp("dev3");
    join(&d, &target).unwrap();
    assert!(Vault::open(&d, PW).is_err());
    Vault::open(&d, "a-brand-new-passphrase-42").unwrap();
}

#[test]
fn other_vault_refused_and_restored_copy_gets_new_id() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    sync(&mut a, &target).unwrap();
    let mut other = Vault::create_with_kdf(tmp("other"), PW, KdfParams::insecure_for_tests()).unwrap();
    assert!(matches!(connect(&mut other, &target), Err(Error::WrongVault)));
    assert!(matches!(sync(&mut other, &target), Err(Error::WrongVault)));

    // A restored copy: same device id, but its own count is behind the target's.
    let mut n = Item::new(Section::Note, "one");
    a.put(&mut n).unwrap();
    sync(&mut a, &target).unwrap();
    let old_id = a.device_id();
    a.set_sync_state(&format!("{}/seq", target.id()), "0").unwrap();
    a.set_sync_state(&format!("{}/sending", target.id()), "").unwrap();
    let mut m = Item::new(Section::Note, "two");
    a.put(&mut m).unwrap();
    let r = sync(&mut a, &target).unwrap();
    assert_eq!(r.sent, 1);
    assert_ne!(a.device_id(), old_id, "became a new device instead of overwriting");
    let mut b = join_device(&target);
    sync(&mut b, &target).unwrap();
    assert!(b.get(n.id).is_ok() && b.get(m.id).is_ok());
}

fn target_root(t: &FolderTarget) -> PathBuf {
    PathBuf::from(t.id().trim_start_matches("folder:"))
}

fn walk(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}

// ── order, lost answers, damage and dishonest targets (0.2.10) ──

fn title(v: &Vault, id: Uuid) -> String {
    v.get(id).map(|i| i.title).unwrap_or_else(|_| "(gone)".into())
}

fn new_note(v: &mut Vault, text: &str) -> Uuid {
    let mut n = Item::new(Section::Note, text);
    n.body = para(text);
    v.put(&mut n).unwrap();
    n.id
}

fn edit(v: &mut Vault, id: Uuid, text: &str) {
    let mut i = v.get(id).unwrap();
    i.title = text.into();
    i.body = para(text);
    std::thread::sleep(std::time::Duration::from_millis(3)); // a later time stamp
    v.put(&mut i).unwrap();
}

/// Everything in the vault, trash included, in a comparable order.
fn contents(v: &Vault) -> Vec<Item> {
    let mut all: Vec<Item> = Section::ALL.iter().flat_map(|s| v.list(*s, true).unwrap()).collect();
    all.sort_by_key(|i| i.id);
    all.dedup_by_key(|i| i.id);
    all
}

/// Two devices that took turns editing one note; the newest text is A's.
fn took_turns(target: &FolderTarget) -> (Vault, Vault, Uuid) {
    let mut a = first_device(target);
    let id = new_note(&mut a, "v1");
    sync(&mut a, target).unwrap();
    let mut b = join_device(target);
    sync(&mut b, target).unwrap();
    edit(&mut b, id, "v2 from B");
    sync(&mut b, target).unwrap();
    sync(&mut a, target).unwrap();
    edit(&mut a, id, "v3 newest");
    sync(&mut a, target).unwrap();
    sync(&mut b, target).unwrap();
    (a, b, id)
}

#[test]
fn a_new_device_gets_the_newest_version_and_sends_nothing_back() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let (mut a, mut b, id) = took_turns(&target);
    let mut c = join_device(&target);
    let r = sync(&mut c, &target).unwrap();
    assert_eq!((title(&c, id).as_str(), r.sent, r.conflicts), ("v3 newest", 0, 0), "{r:?}");
    sync(&mut a, &target).unwrap();
    sync(&mut b, &target).unwrap();
    assert_eq!(title(&a, id), "v3 newest");
    assert_eq!(contents(&a), contents(&c));
    assert_eq!(contents(&b), contents(&c));
}

/// A target that stores the next record but loses the answer.
struct Lossy<'a>(&'a FolderTarget, std::cell::Cell<bool>);
impl Target for Lossy<'_> {
    fn id(&self) -> String {
        self.0.id()
    }
    fn get_header(&self) -> Result<Option<Vec<u8>>> {
        self.0.get_header()
    }
    fn put_header(&self, b: &[u8]) -> Result<()> {
        self.0.put_header(b)
    }
    fn devices(&self) -> Result<Vec<Uuid>> {
        self.0.devices()
    }
    fn read_log(&self, d: Uuid, a: u64, l: usize) -> Result<Vec<(u64, Vec<u8>)>> {
        self.0.read_log(d, a, l)
    }
    fn append(&self, d: Uuid, s: u64, b: &[u8]) -> Result<()> {
        self.0.append(d, s, b)?;
        if self.1.replace(false) {
            return Err(Error::Unreachable("answer lost".into()));
        }
        Ok(())
    }
    fn has_blob(&self, n: &str) -> Result<bool> {
        self.0.has_blob(n)
    }
    fn put_blob(&self, n: &str, b: &[u8]) -> Result<()> {
        self.0.put_blob(n, b)
    }
    fn get_blob(&self, n: &str) -> Result<Option<Vec<u8>>> {
        self.0.get_blob(n)
    }
}

#[test]
fn a_lost_answer_loses_nothing() {
    for edit_again in [false, true] {
        let target = FolderTarget::new(tmp("target")).unwrap();
        let (mut a, mut b, id) = took_turns(&target);
        let old = a.device_id();
        let other = new_note(&mut a, "other");
        assert!(sync(&mut a, &Lossy(&target, true.into())).is_err());
        if edit_again {
            edit(&mut a, other, "other, edited before the retry");
        }
        for _ in 0..3 {
            sync(&mut a, &target).unwrap();
            sync(&mut b, &target).unwrap();
        }
        assert_eq!(a.device_id(), old, "still the same device");
        assert_eq!(title(&b, id), "v3 newest");
        assert_eq!(title(&b, other), if edit_again { "other, edited before the retry" } else { "other" });
        assert_eq!(contents(&a), contents(&b));
        assert_eq!(contents(&a).len(), 2, "no conflict copies");
    }
}

#[test]
fn a_restored_backup_keeps_both_sides_edits() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let (a, mut b, id) = took_turns(&target);
    let dir = tmp("backup");
    copy_vault(&a, &dir);
    let mut a = a;
    // The original goes on and syncs; then the copy, which knows none of it.
    edit(&mut a, id, "v4 on the original");
    sync(&mut a, &target).unwrap();
    let mut copy = Vault::open(&dir, PW).unwrap();
    assert_eq!(copy.device_id(), a.device_id());
    edit(&mut copy, id, "v5 on the copy");
    for _ in 0..2 {
        for v in [&mut copy, &mut a, &mut b] {
            sync(v, &target).unwrap();
        }
    }
    assert_ne!(copy.device_id(), a.device_id());
    assert_eq!(contents(&a), contents(&b));
    assert_eq!(contents(&a), contents(&copy));
    assert_eq!(title(&a, id), "v5 on the copy");
    let texts: Vec<String> = contents(&a).iter().map(|i| i.body.plain_text().trim().to_string()).collect();
    assert!(texts.contains(&"v4 on the original".to_string()), "kept as a conflict copy: {texts:?}");
}

fn copy_vault(v: &Vault, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for f in std::fs::read_dir(v.dir()).unwrap() {
        let p = f.unwrap().path();
        if p.is_file() {
            std::fs::copy(&p, to.join(p.file_name().unwrap())).unwrap();
        }
    }
}

#[test]
fn deleted_for_good_stays_deleted_unless_edited_meanwhile() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let (mut a, mut b, id) = took_turns(&target);
    let kept = new_note(&mut a, "kept");
    sync(&mut a, &target).unwrap();
    sync(&mut b, &target).unwrap();
    a.purge(id).unwrap();
    a.purge(kept).unwrap();
    sync(&mut a, &target).unwrap();
    edit(&mut b, kept, "edited without knowing");
    sync(&mut b, &target).unwrap();
    assert_eq!((title(&b, id).as_str(), title(&b, kept).as_str()), ("(gone)", "edited without knowing"));
    sync(&mut a, &target).unwrap();
    let mut c = join_device(&target);
    sync(&mut c, &target).unwrap();
    for v in [&a, &b, &c] {
        assert_eq!(title(v, id), "(gone)", "an old copy doesn't bring it back");
        assert_eq!(title(v, kept), "edited without knowing", "the edit survives everywhere");
    }
}

#[test]
fn records_from_before_versions_still_sync() {
    // What a 0.2.9 device writes: the same records without versions.
    let strip = |r: Record| match r {
        Record::Item { item, .. } => Record::Item { item, version: None, rough: false },
        Record::Meta { key, value, hlc, .. } => Record::Meta { key, value, hlc, version: None },
        Record::Purge { id, .. } => Record::Purge { id, version: None },
    };
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    sync(&mut a, &target).unwrap();
    let mut b = join_device(&target);
    // Both devices' whole history in the old form, as two logs.
    let old_send = |v: &mut Vault, n: &mut u64| {
        for r in v.sync_pending().unwrap() {
            *n += 1;
            let sealed = v.seal_record(&strip(r.clone())).unwrap();
            target.append(v.device_id(), *n, &sealed).unwrap();
            v.sync_done(&[r]).unwrap();
        }
    };
    let (mut na, mut nb) = (0, 0);
    let (id, gone) = (new_note(&mut a, "v1"), new_note(&mut a, "to be deleted"));
    a.add_task_list("One").unwrap();
    old_send(&mut a, &mut na);
    sync(&mut b, &target).unwrap();
    edit(&mut b, id, "v2 from B");
    edit(&mut b, gone, "still to be deleted");
    old_send(&mut b, &mut nb);
    sync(&mut a, &target).unwrap();
    edit(&mut a, id, "v3 newest");
    a.purge(gone).unwrap();
    old_send(&mut a, &mut na);

    let mut c = join_device(&target);
    let r = sync(&mut c, &target).unwrap();
    assert_eq!((title(&c, id).as_str(), title(&c, gone).as_str()), ("v3 newest", "(gone)"));
    assert_eq!((r.sent, r.conflicts, r.unreadable), (0, 0, 0), "{r:?}");
    assert!(c.task_lists().unwrap().iter().any(|l| l.0 == "One"));
    // And a new-style edit on top of it travels on.
    edit(&mut c, id, "v4 from C");
    sync(&mut c, &target).unwrap();
    sync(&mut b, &target).unwrap();
    assert_eq!((title(&b, id).as_str(), title(&b, gone).as_str()), ("v4 from C", "(gone)"));
    assert_eq!(contents(&b), contents(&c));
}

/// Random edits, deletions and syncs on four devices, some answers lost:
/// all devices end up the same, and no text just disappears.
#[test]
fn any_order_of_edits_and_syncs_converges() {
    // PIM_SEEDS=200 for a longer run.
    let seeds: u64 = std::env::var("PIM_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(16);
    let next = std::sync::atomic::AtomicU64::new(1);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                let seed = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if seed > seeds {
                    break;
                }
                random_run(seed);
            });
        }
    });
}

fn random_run(seed: u64) {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut rnd = |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 20) as usize % n
    };
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut devs = vec![first_device(&target)];
    let ids: Vec<Uuid> = (0..3).map(|i| new_note(&mut devs[0], &format!("note {i}"))).collect();
    sync(&mut devs[0], &target).unwrap();
    for _ in 0..2 {
        let mut d = join_device(&target);
        sync(&mut d, &target).unwrap();
        devs.push(d);
    }
    for step in 0..40 {
        if step == 25 {
            let mut d = join_device(&target);
            sync(&mut d, &target).unwrap();
            devs.push(d);
        }
        let who = rnd(devs.len());
        let (d, id) = (&mut devs[who], ids[rnd(3)]);
        match rnd(10) {
            0..=3 if d.get(id).is_ok() => edit(d, id, &format!("step {step}")),
            4 if d.get(id).is_ok() => {
                let mut i = d.get(id).unwrap();
                i.tags = vec![format!("t{step}")];
                d.put(&mut i).unwrap();
            }
            5 => {
                d.add_task_list(&format!("list {step}")).unwrap();
            }
            6 if rnd(4) == 0 => d.purge(id).unwrap(),
            7 => {
                let _ = sync(d, &Lossy(&target, true.into()));
            }
            _ => {
                sync(d, &target).unwrap();
            }
        }
    }
    for _ in 0..4 {
        for d in &mut devs {
            sync(d, &target).unwrap();
        }
    }
    for d in &mut devs {
        assert_eq!(sync(d, &target).unwrap().sent, 0, "seed {seed}: settled");
    }
    let same = |a: &[Item], b: &[Item]| {
        let short = |v: &[Item]| v.iter().map(|i| format!("{} {} {:?}", i.id, i.title, i.tags)).collect::<Vec<_>>();
        assert_eq!(short(a), short(b), "seed {seed}");
        assert_eq!(a, b, "seed {seed}");
    };
    let first = contents(&devs[0]);
    let lists = devs[0].task_lists().unwrap();
    for d in &devs[1..] {
        same(&contents(d), &first);
        assert_eq!(d.task_lists().unwrap(), lists, "seed {seed}");
    }
}

#[test]
fn a_damaged_record_does_not_stop_the_rest() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    sync(&mut a, &target).unwrap();
    let mut b = join_device(&target);
    let one = new_note(&mut b, "one");
    sync(&mut b, &target).unwrap();
    // Damaged, and one moved over from another device's log.
    let moved = target.read_log(b.device_id(), 0, 1).unwrap().remove(0).1;
    let bad = Uuid::now_v7();
    target.append(bad, 1, b"damaged record").unwrap();
    target.append(bad, 2, &moved).unwrap();
    let two = new_note(&mut b, "two");
    sync(&mut b, &target).unwrap();
    let mine = new_note(&mut a, "mine");
    let r = sync(&mut a, &target).unwrap();
    assert_eq!((r.sent, r.unreadable), (1, 2), "{r:?}");
    assert_eq!((title(&a, one).as_str(), title(&a, two).as_str()), ("one", "two"));
    assert_eq!(sync(&mut a, &target).unwrap().unreadable, 2, "still reported");
    sync(&mut b, &target).unwrap();
    assert_eq!(title(&b, mine), "mine");
}

#[test]
fn a_damaged_attachment_is_fetched_again_later() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    let mut n = Item::new(Section::Note, "pic");
    let pic = a.put_blob(b"png bytes").unwrap();
    n.body = RichDoc { blocks: vec![Block::Image { blob: pic.clone(), alt: String::new(), width: None }] };
    a.put(&mut n).unwrap();
    sync(&mut a, &target).unwrap();
    let name = a.blob_remote_name(&pic);
    let file = target_root(&target).join("blobs").join(&name[..2]).join(&name);
    let good = std::fs::read(&file).unwrap();
    std::fs::write(&file, b"damaged").unwrap();
    let mut b = join_device(&target);
    assert_eq!(sync(&mut b, &target).unwrap().blobs_missing, 1);
    std::fs::write(&file, good).unwrap();
    assert_eq!(sync(&mut b, &target).unwrap().blobs_down, 1);
    assert_eq!(b.get_blob(&pic).unwrap(), b"png bytes");
}

#[test]
fn only_a_genuine_newer_header_is_taken_over() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    sync(&mut a, &target).unwrap();
    let mut b = join_device(&target);
    sync(&mut b, &target).unwrap();
    let first = target.get_header().unwrap().unwrap();
    let opens = |v: &Vault, pw: &str| Vault::open(v.dir(), pw).is_ok();

    // Garbage, a swapped key, and a swapped key without the mac.
    let mut swapped: serde_json::Value = serde_json::from_slice(&first).unwrap();
    let len = swapped["master"]["sealed"].as_str().unwrap().len();
    swapped["master"]["sealed"] = serde_json::json!(format!("01{}", "00".repeat(len / 2 - 1)));
    let mut bare = swapped.clone();
    bare.as_object_mut().unwrap().remove("mac");
    for bad in [b"junk".to_vec(), serde_json::to_vec(&swapped).unwrap(), serde_json::to_vec(&bare).unwrap()] {
        target.put_header(&bad).unwrap();
        let r = sync(&mut b, &target).unwrap();
        assert!(r.header_rejected && !r.header_updated, "{r:?}");
        assert!(opens(&b, PW), "the password still opens the vault");
    }

    // A real change is taken over; the old header put back is not.
    let new = "a-brand-new-passphrase-42";
    target.put_header(&first).unwrap();
    a.change_password(new).unwrap();
    sync(&mut a, &target).unwrap();
    assert!(sync(&mut b, &target).unwrap().header_updated);
    target.put_header(&first).unwrap();
    assert!(!sync(&mut b, &target).unwrap().header_updated);
    assert!(opens(&b, new) && !opens(&b, PW));
    assert_ne!(target.get_header().unwrap().unwrap(), first, "the current one is back");
}

#[cfg(feature = "http")]
#[test]
fn a_server_asking_for_a_weak_sign_in_gets_nothing() {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            tx.send(String::from_utf8_lossy(&buf[..n]).to_string()).unwrap();
            let body = r#"{"m_kib":8,"t":1,"p":1,"salt":"00000000000000000000000000000000"}"#;
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        }
    });
    let t = HttpTarget::new(&format!("http://127.0.0.1:{port}"), "me").unwrap();
    let e = t.sign_in("password123").unwrap_err().to_string();
    assert!(e.contains("unsafe sign-in"), "{e}");
    assert!(rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap().starts_with("GET /v1/kdf"));
    assert!(rx.recv_timeout(std::time::Duration::from_millis(300)).is_err(), "nothing else was sent");
}

#[cfg(feature = "http")]
#[test]
fn server_addresses() {
    let ok = |u: &str| HttpTarget::new(u, "me").is_ok();
    for u in ["https://sync.example.com", "https://sync.example.com:8457/", "https://example.com/pim", "HTTPS://example.com", "http://localhost:8080", "http://127.0.0.1", "http://[::1]:80", "https://[2001:db8::1]"] {
        assert!(ok(u), "{u}");
    }
    for u in ["http://example.com", "http://localhost:80@example.com", "https://me:pw@example.com", "http://localhost.example.com", "http://localhost\\@example.com", "http://127.0.0.1#.example.com", "https://", "https://example.com:port", "example.com", "ftp://localhost", "https://exa mple.com"] {
        assert!(!ok(u), "{u}");
    }
}
