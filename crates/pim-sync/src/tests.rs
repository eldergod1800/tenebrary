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
