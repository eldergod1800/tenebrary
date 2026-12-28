use super::leftover::WAIT;
use super::*;
use pim_core::crypto::KdfParams;
use pim_core::model::{BlobRef, Block, Item, RichDoc, Section, Span};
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

/// A folder, used directly or through WebDAV. All tests here can run either
/// way, since both keep the same files:
///
/// - `PIM_TEST_DAV=own`: through the small server in `dav_tests`
/// - `PIM_TEST_DAV=<address> PIM_TEST_DAV_DIR=<folder it shows>`: a real one
///   (user "me", password "storage-pw")
struct FolderTarget {
    folder: super::FolderTarget,
    #[cfg(feature = "webdav")]
    dav: Option<WebDavTarget>,
}

impl FolderTarget {
    fn new(path: PathBuf) -> Result<FolderTarget> {
        #[cfg(feature = "webdav")]
        match (std::env::var("PIM_TEST_DAV"), std::env::var("PIM_TEST_DAV_DIR")) {
            (Ok(url), Ok(dir)) => {
                let name = path.file_name().unwrap().to_str().unwrap();
                let root = std::path::Path::new(&dir).join(name);
                // Not behind the server's back: it may remember what is there.
                WebDavTarget::new(&url, "me", "storage-pw", Ways { to_path: false, put_new: false })?.make_dir(name)?;
                let dav = WebDavTarget::find(&format!("{}/{name}", url.trim_end_matches('/')), "me", "storage-pw")?;
                return Ok(FolderTarget { folder: super::FolderTarget::new(root.join("Tenebrary"))?, dav: Some(dav) });
            }
            (Ok(_), _) => return Ok(Self::dav(path, Default::default())),
            _ => {}
        }
        Ok(FolderTarget { folder: super::FolderTarget::new(path)?, #[cfg(feature = "webdav")] dav: None })
    }

    #[cfg(feature = "webdav")]
    fn dav(path: PathBuf, faults: std::sync::Arc<dav_tests::Faults>) -> FolderTarget {
        let url = dav_tests::serve(path.clone(), faults);
        let dav = WebDavTarget::find(&url, "me", "storage-pw").unwrap();
        FolderTarget { folder: super::FolderTarget::new(path.join("Tenebrary")).unwrap(), dav: Some(dav) }
    }

    fn blob_file(&self, name: &str) -> PathBuf {
        self.folder.blob_file(name)
    }

    fn t(&self) -> &dyn Target {
        #[cfg(feature = "webdav")]
        if let Some(d) = &self.dav {
            return d;
        }
        &self.folder
    }
}

impl Target for FolderTarget {
    fn id(&self) -> String { self.t().id() }
    fn get_header(&self) -> Result<Option<Vec<u8>>> { self.t().get_header() }
    fn put_header(&self, b: &[u8]) -> Result<()> { self.t().put_header(b) }
    fn devices(&self) -> Result<Vec<Uuid>> { self.t().devices() }
    fn read_log(&self, d: Uuid, a: u64, l: usize) -> Result<Vec<(u64, Vec<u8>)>> { self.t().read_log(d, a, l) }
    fn append(&self, d: Uuid, s: u64, b: &[u8]) -> Result<()> { self.t().append(d, s, b) }
    fn remove_records(&self, d: Uuid, s: &[u64]) -> Result<bool> { self.t().remove_records(d, s) }
    fn has_blob(&self, n: &str) -> Result<bool> { self.t().has_blob(n) }
    fn put_blob(&self, n: &str, b: &[u8]) -> Result<()> { self.t().put_blob(n, b) }
    fn get_blob(&self, n: &str) -> Result<Option<Vec<u8>>> { self.t().get_blob(n) }
    fn blobs(&self) -> Result<Option<Vec<String>>> { self.t().blobs() }
    fn remove_blobs(&self, n: &[String]) -> Result<usize> { self.t().remove_blobs(n) }
    fn set_epoch(&self, e: u32) {
        self.folder.set_epoch(e);
        self.t().set_epoch(e)
    }
    fn start_rekey(&self) -> Result<()> { self.t().start_rekey() }
    fn stage(&self, d: Uuid, s: u64, b: &[u8]) -> Result<()> { self.t().stage(d, s, b) }
    fn commit_rekey(&self, r: &Rekey) -> Result<bool> { self.t().commit_rekey(r) }
}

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

const NEW: &str = "a-brand-new-passphrase-42";

fn new_password(v: &mut Vault, target: &dyn Target, pw: &str) -> Result<Switch> {
    rekey(v, target, &|v| Ok(v.new_rotation_with_kdf(pw, KdfParams::insecure_for_tests())?), None)
}

#[test]
fn a_new_password_replaces_everything_and_reaches_other_devices() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    let pic = a.put_blob(b"png bytes").unwrap();
    let mut n = Item::new(Section::Note, "With picture");
    n.body = RichDoc { blocks: vec![Block::Image { blob: pic.clone(), alt: String::new(), width: None }] };
    a.put(&mut n).unwrap();
    let kept = new_note(&mut a, "kept");
    let purged = new_note(&mut a, "purged");
    a.add_task_list("Family").unwrap();
    sync(&mut a, &target).unwrap();
    let mut b = join_device(&target);
    let mut c = join_device(&target);
    sync(&mut b, &target).unwrap();
    sync(&mut c, &target).unwrap();
    a.delete(purged).unwrap();
    a.purge(purged).unwrap();
    let before = walk(&target_root(&target));

    // B edited something it didn't upload; C has one the others don't know of.
    edit(&mut b, kept, "b's edit");
    let only_c = new_note(&mut c, "only c");
    let s = new_password(&mut a, &target, NEW).unwrap();
    n.tags = vec!["while-uploading".into()];
    a.put(&mut n).unwrap();
    s.apply(&mut a).unwrap();
    let r = sync(&mut a, &target).unwrap();
    assert_eq!((r.sent, r.unreadable), (1, 0), "{r:?}");
    // nothing from before is left
    let after = walk(&target_root(&target));
    assert!(before.iter().filter(|p| p.file_name().unwrap() != "header").all(|p| !after.contains(p)));

    for v in [&mut b, &mut c] {
        assert!(matches!(sync(v, &target), Err(Error::PasswordChanged)));
        assert!(matches!(receive(v, &target, PW), Err(Error::Core(pim_core::Error::Decrypt))));
        receive(v, &target, NEW).unwrap().unwrap().apply(v).unwrap();
        sync(v, &target).unwrap();
        assert!(receive(v, &target, NEW).unwrap().is_none());
    }
    for _ in 0..2 {
        for v in [&mut a, &mut b, &mut c] {
            assert_eq!(sync(v, &target).unwrap().unreadable, 0);
        }
    }
    assert_eq!(contents(&a), contents(&b));
    assert_eq!(contents(&a), contents(&c));
    assert!(a.get(purged).is_err() && a.get(only_c).is_ok());
    assert_eq!(a.get(kept).unwrap().body.plain_text().trim(), "b's edit");

    // A new device needs the new password.
    let d = tmp("dev4");
    join(&d, &target).unwrap();
    assert!(Vault::open(&d, PW).is_err());
    let mut d = Vault::open(&d, NEW).unwrap();
    sync(&mut d, &target).unwrap();
    assert_eq!(contents(&a), contents(&d));
    assert_eq!(d.get_blob(&pic).unwrap(), b"png bytes");
    // and again, from another device
    let s = new_password(&mut d, &target, "third-passphrase").unwrap();
    s.apply(&mut d).unwrap();
    receive(&a, &target, "third-passphrase").unwrap().unwrap().apply(&mut a).unwrap();
    sync(&mut a, &target).unwrap();
    assert_eq!(contents(&a), contents(&d));
}

/// Fails at the n-th write, or right after the switch.
struct Cut<'a> {
    inner: &'a FolderTarget,
    left: std::cell::Cell<usize>,
    lose_answer: bool,
}

impl Cut<'_> {
    fn step(&self) -> Result<()> {
        if self.left.get() == 0 {
            return Err(Error::Unreachable("cut".into()));
        }
        self.left.set(self.left.get() - 1);
        Ok(())
    }
}

impl Target for Cut<'_> {
    fn id(&self) -> String {
        self.inner.id()
    }
    fn set_epoch(&self, e: u32) {
        self.inner.set_epoch(e)
    }
    fn get_header(&self) -> Result<Option<Vec<u8>>> {
        self.step()?;
        self.inner.get_header()
    }
    fn put_header(&self, b: &[u8]) -> Result<()> {
        self.step()?;
        self.inner.put_header(b)
    }
    fn devices(&self) -> Result<Vec<Uuid>> {
        self.step()?;
        self.inner.devices()
    }
    fn read_log(&self, d: Uuid, a: u64, l: usize) -> Result<Vec<(u64, Vec<u8>)>> {
        self.step()?;
        self.inner.read_log(d, a, l)
    }
    fn append(&self, d: Uuid, s: u64, b: &[u8]) -> Result<()> {
        self.step()?;
        self.inner.append(d, s, b)
    }
    fn remove_records(&self, d: Uuid, s: &[u64]) -> Result<bool> {
        self.step()?;
        self.inner.remove_records(d, s)
    }
    fn has_blob(&self, n: &str) -> Result<bool> {
        self.step()?;
        self.inner.has_blob(n)
    }
    fn put_blob(&self, n: &str, b: &[u8]) -> Result<()> {
        self.step()?;
        self.inner.put_blob(n, b)
    }
    fn get_blob(&self, n: &str) -> Result<Option<Vec<u8>>> {
        self.step()?;
        self.inner.get_blob(n)
    }
    fn blobs(&self) -> Result<Option<Vec<String>>> {
        self.step()?;
        self.inner.blobs()
    }
    fn remove_blobs(&self, n: &[String]) -> Result<usize> {
        self.step()?;
        self.inner.remove_blobs(n)
    }
    fn start_rekey(&self) -> Result<()> {
        self.step()?;
        self.inner.start_rekey()
    }
    fn stage(&self, d: Uuid, s: u64, b: &[u8]) -> Result<()> {
        self.step()?;
        self.inner.stage(d, s, b)
    }
    fn commit_rekey(&self, r: &Rekey) -> Result<bool> {
        self.step()?;
        let done = self.inner.commit_rekey(r)?;
        if self.lose_answer {
            return Err(Error::Unreachable("lost answer".into()));
        }
        Ok(done)
    }
}

#[test]
fn a_new_password_cut_off_anywhere_loses_nothing() {
    let finished = std::sync::atomic::AtomicBool::new(false);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let one = |cut: usize| {
        let target = FolderTarget::new(tmp("target")).unwrap();
        let mut a = first_device(&target);
        sync(&mut a, &target).unwrap();
        let mut b = join_device(&target);
        sync(&mut b, &target).unwrap();
        let id = new_note(&mut a, "important");
        for lose_answer in [false, true] {
            let t = Cut { inner: &target, left: std::cell::Cell::new(cut), lose_answer };
            let switched = new_password(&mut a, &t, NEW);
            // Which password the target has now is the one that works.
            target.set_epoch(a.epoch());
            let now = Vault::header_vault_id(&target.get_header().unwrap().unwrap()).is_ok() && receive(&a, &target, NEW).unwrap().is_some();
            if let Ok(s) = switched {
                assert!(now);
                s.apply(&mut a).unwrap();
                finished.store(true, std::sync::atomic::Ordering::Relaxed);
            } else if now {
                // This device follows like any other.
                receive(&a, &target, NEW).unwrap().unwrap().apply(&mut a).unwrap();
            }
            for _ in 0..2 {
                for v in [&mut a, &mut b] {
                    if matches!(sync(v, &target), Err(Error::PasswordChanged)) {
                        receive(v, &target, NEW).unwrap().unwrap().apply(v).unwrap();
                        sync(v, &target).unwrap();
                    }
                }
            }
            assert!(a.get(id).is_ok() && b.get(id).is_ok(), "cut {cut}");
            assert_eq!(contents(&a), contents(&b), "cut {cut}");
            if now {
                break;
            }
        }
        let _ = std::fs::remove_dir_all(target_root(&target));
    };
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                let cut = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if cut >= 60 {
                    break;
                }
                one(cut);
            });
        }
    });
    assert!(finished.into_inner());
}

#[test]
fn an_old_copy_of_the_target_is_refused() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    sync(&mut a, &target).unwrap();
    let old = target.get_header().unwrap().unwrap();
    new_password(&mut a, &target, NEW).unwrap().apply(&mut a).unwrap();
    target.put_header(&old).unwrap();
    assert!(matches!(sync(&mut a, &target), Err(Error::Target(_))));
    assert_eq!(target.get_header().unwrap().unwrap(), old);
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
    PathBuf::from(t.folder.id().trim_start_matches("folder:"))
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
fn edit_if_there(v: &mut Vault, id: Uuid, text: &str) {
    if v.get(id).is_ok() {
        edit(v, id, text);
    }
}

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
    fn set_epoch(&self, e: u32) {
        self.0.set_epoch(e)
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

/// A restored device catches up with what it wrote itself since the backup,
/// also if nothing is edited on it, and its password can be changed.
#[test]
fn a_restored_backup_catches_up_by_itself() {
    for change_first in [false, true] {
        let target = FolderTarget::new(tmp("target")).unwrap();
        let mut a = first_device(&target);
        sync(&mut a, &target).unwrap();
        let dir = tmp("backup");
        copy_vault(&a, &dir);
        let later = new_note(&mut a, "after the backup");
        sync(&mut a, &target).unwrap();
        let all = contents(&a);
        drop(a);
        let mut back = Vault::open(&dir, PW).unwrap();
        if change_first {
            new_password(&mut back, &target, NEW).unwrap().apply(&mut back).unwrap();
        }
        sync(&mut back, &target).unwrap();
        assert!(back.get(later).is_ok(), "change first: {change_first}");
        assert_eq!(contents(&back), all);
        assert_eq!(sync(&mut back, &target).unwrap().sent, 0);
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
fn folder_colors_are_the_same_everywhere() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    for f in ["Computer", "House", "Recipes"] {
        a.add_folder(f).unwrap();
    }
    sync(&mut a, &target).unwrap();
    let mut b = join_device(&target);
    sync(&mut b, &target).unwrap();
    // The computer has picks the other one never heard of (its older version
    // ignored them), and that one gives every folder a color of its own.
    for (f, c) in [("Computer", 7), ("House", 5), ("Recipes", 9)] {
        a.set_folder_color(f, c).unwrap();
    }
    assert_ne!(b.folder_colors(12).unwrap()["Recipes"], 9);
    sync(&mut a, &target).unwrap();
    for _ in 0..2 {
        sync(&mut b, &target).unwrap();
        sync(&mut a, &target).unwrap();
    }
    let picked = a.folder_colors(12).unwrap();
    assert_eq!(picked.values().copied().collect::<Vec<_>>(), [7, 5, 9], "picks win");
    assert_eq!(b.folder_colors(12).unwrap(), picked);

    // Both pick for the same folder, and both see a new one first.
    a.set_folder_color("House", 1).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(3));
    b.set_folder_color("House", 2).unwrap();
    a.add_folder("Boat").unwrap();
    b.add_folder("Boat").unwrap();
    a.add_folder("Attic").unwrap();
    a.folder_colors(12).unwrap();
    b.folder_colors(12).unwrap();
    for _ in 0..2 {
        sync(&mut a, &target).unwrap();
        sync(&mut b, &target).unwrap();
    }
    let (ca, cb) = (a.folder_colors(12).unwrap(), b.folder_colors(12).unwrap());
    assert_eq!(ca, cb);
    assert_eq!((ca["House"], ca.len()), (2, 5), "the later pick");
    // Settled, and a new device has them too.
    sync(&mut a, &target).unwrap();
    sync(&mut b, &target).unwrap();
    assert_eq!((sync(&mut a, &target).unwrap().sent, sync(&mut b, &target).unwrap().sent), (0, 0));
    let mut c = join_device(&target);
    sync(&mut c, &target).unwrap();
    assert_eq!(c.folder_colors(12).unwrap(), ca);
    assert_eq!(sync(&mut c, &target).unwrap().sent, 0);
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
            v.set_sync_state(&format!("{}/seq", target.id()), &n.to_string()).unwrap();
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
                random_run(seed, FolderTarget::new(tmp("target")).unwrap());
            });
        }
    });
}

fn random_run(seed: u64, target: FolderTarget) {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut rnd = |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 20) as usize % n
    };
    let mut devs = vec![first_device(&target)];
    let ids: Vec<Uuid> = (0..3).map(|i| new_note(&mut devs[0], &format!("note {i}"))).collect();
    sync(&mut devs[0], &target).unwrap();
    for _ in 0..2 {
        let mut d = join_device(&target);
        sync(&mut d, &target).unwrap();
        devs.push(d);
    }
    // Password changes: a device that meets one it didn't make follows it.
    let mut pw = PW.to_string();
    let round = |d: &mut Vault, t: &dyn Target, pw: &str| -> Result<Report> {
        match sync(d, t) {
            Err(Error::PasswordChanged) => {
                receive(d, &target, pw)?.unwrap().apply(d)?;
                sync(d, t)
            }
            r => r,
        }
    };
    for step in 0..40 {
        if step == 25 {
            let dir = tmp("devN");
            join(&dir, &target).unwrap();
            let mut d = Vault::open(&dir, &pw).unwrap();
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
            // Few pictures, so removed ones get used again.
            6 | 9 if d.get(id).is_ok() => {
                let mut i = d.get(id).unwrap();
                let pic = d.put_blob(format!("picture {}", rnd(4)).as_bytes()).unwrap();
                i.body.blocks.retain(|b| !matches!(b, Block::Image { .. }));
                if rnd(3) > 0 {
                    i.body.blocks.push(Block::Image { blob: pic, alt: String::new(), width: None });
                }
                d.put(&mut i).unwrap();
            }
            7 => {
                let _ = round(d, &Lossy(&target, true.into()), &pw);
            }
            8 if rnd(3) == 0 => {
                round(d, &target, &pw).unwrap();
                pw = format!("password {step}");
                let s = new_password(d, &target, &pw).unwrap();
                if rnd(2) == 0 {
                    edit_if_there(d, id, &format!("during {step}"));
                }
                // sometimes the app is closed right before it switches
                if rnd(4) > 0 {
                    s.apply(d).unwrap();
                }
            }
            _ => {
                round(d, &target, &pw).unwrap();
            }
        }
        // Whenever, also with changes unsent or an answer lost.
        if rnd(3) == 0 {
            tidy(&devs[rnd(devs.len())], &target).unwrap();
        }
        // Without any of the waiting, and by a device that isn't up to date.
        if rnd(3) == 0 {
            age_blobs(&target);
            clean(&devs[rnd(devs.len())], &target, Hlc::now_millis(), 0).unwrap();
        }
    }
    for _ in 0..4 {
        for d in &mut devs {
            assert_eq!(round(d, &target, &pw).unwrap().unreadable, 0, "seed {seed}");
            clean(d, &target, Hlc::now_millis(), WAIT).unwrap();
        }
    }
    // Every picture in use is everywhere, and no other is on the target.
    age_blobs(&target);
    clean(&devs[0], &target, Hlc::now_millis(), 0).unwrap();
    for d in &devs {
        let used = d.referenced_blobs().unwrap();
        assert!(used.iter().all(|b| d.get_blob(b).is_ok()), "seed {seed}: a picture is missing");
        let mut names: Vec<_> = used.iter().map(|b| d.blob_remote_name(b)).collect();
        let mut there = target.blobs().unwrap().unwrap();
        names.sort();
        there.sort();
        assert_eq!(names, there, "seed {seed}");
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
    // After a last tidying, a new device still gets exactly the same.
    for d in &devs {
        tidy(d, &target).unwrap();
        assert_eq!(tidy(d, &target).unwrap(), Some(0), "seed {seed}: nothing left to do");
    }
    let dir = tmp("devN");
    join(&dir, &target).unwrap();
    let mut d = Vault::open(&dir, &pw).unwrap();
    sync(&mut d, &target).unwrap();
    same(&contents(&d), &first);
    assert_eq!(d.task_lists().unwrap(), lists, "seed {seed}");
}

/// As if nobody had put there or asked for any attachment lately.
fn age_blobs(t: &FolderTarget) {
    let old = std::time::SystemTime::now() - std::time::Duration::from_millis(FRESH + 1000);
    for name in t.blobs().unwrap().unwrap() {
        let f = std::fs::File::options().append(true).open(t.blob_file(&name)).unwrap();
        f.set_modified(old).unwrap();
        let used = t.blob_file(&name).ancestors().nth(3).unwrap().join("used").join(&name);
        if let Ok(f) = std::fs::File::options().append(true).open(used) {
            f.set_modified(old).unwrap();
        }
    }
}

fn with_picture(v: &mut Vault, title: &str, data: &[u8]) -> (Uuid, BlobRef) {
    let mut n = Item::new(Section::Note, title);
    let pic = v.put_blob(data).unwrap();
    n.body = RichDoc { blocks: vec![Block::Image { blob: pic.clone(), alt: String::new(), width: None }] };
    v.put(&mut n).unwrap();
    (n.id, pic)
}

#[test]
fn pictures_nobody_uses_go_after_a_month() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    let (dropped, x) = with_picture(&mut a, "Dropped", b"x");
    let (trashed, y) = with_picture(&mut a, "In the trash", b"y");
    let (purged, z) = with_picture(&mut a, "Gone for good", b"z");
    sync(&mut a, &target).unwrap();
    let mut b = join_device(&target);
    sync(&mut b, &target).unwrap();
    let before = b.get(dropped).unwrap();

    edit(&mut a, dropped, "no picture now");
    a.delete(trashed).unwrap();
    a.delete(purged).unwrap();
    a.purge(purged).unwrap();
    sync(&mut a, &target).unwrap();
    let there = |b: &BlobRef| target.blobs().unwrap().unwrap().contains(&a.blob_remote_name(b));
    assert!(there(&x) && there(&y) && there(&z));

    // Looks once a day from day `from` up to `to`; how many it removed.
    let t0 = Hlc::now_millis();
    let look = |v: &Vault, from: u64, to: u64| (from..=to).map(|d| clean(v, &target, t0 + d * 86_400_000, WAIT).unwrap().unwrap().removed).sum::<usize>();
    age_blobs(&target);
    assert_eq!(look(&a, 0, 29), 0, "not yet");
    // One that was asked for a moment ago stays, even when it's due.
    assert!(target.has_blob(&a.blob_remote_name(&z)).unwrap());
    assert_eq!(look(&a, 30, 30), 1);
    assert!(!there(&x) && there(&z));
    age_blobs(&target);
    assert_eq!(look(&a, 31, 31), 1);
    assert!(there(&y) && !there(&z), "the trash still needs its pictures");

    // B, which sent or fetched it long ago, uses the old version again.
    sync(&mut b, &target).unwrap();
    let mut n = b.get(dropped).unwrap();
    n.body = before.body;
    b.put(&mut n).unwrap();
    assert_eq!(sync(&mut b, &target).unwrap().blobs_up, 1);
    let mut c = join_device(&target);
    assert_eq!(sync(&mut c, &target).unwrap().blobs_missing, 0);
    assert_eq!(c.get_blob(&x).unwrap(), b"x");

    // Unused again for 20 days, used, and unused: the wait starts over.
    let change = |a: &mut Vault, pic: bool| {
        let mut n = a.get(dropped).unwrap();
        n.body = para("no picture");
        if pic {
            n.body.blocks.push(Block::Image { blob: x.clone(), alt: String::new(), width: None });
        }
        a.put(&mut n).unwrap();
        clean(a, &target, 0, WAIT).unwrap(); // (its clock may be anywhere)
    };
    let look = |v: &Vault, days: u64| (0..days).map(|d| clean(v, &target, t0 + d * 86_400_000, WAIT).unwrap().unwrap().removed).sum::<usize>();
    sync(&mut a, &target).unwrap();
    change(&mut a, false);
    age_blobs(&target);
    assert_eq!(look(&a, 20), 0);
    change(&mut a, true);
    change(&mut a, false);
    assert_eq!(look(&a, 28), 0);
    // A clock that jumps by years, or a long absence, counts as two days.
    assert_eq!(clean(&a, &target, t0 * 2, WAIT).unwrap().unwrap().removed, 1);
}

/// Changing the password starts the bookkeeping over; what's still to be
/// downloaded isn't forgotten.
#[test]
fn a_picture_that_comes_late_survives_a_new_password() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    let (_, x) = with_picture(&mut a, "Note", b"x");
    sync(&mut a, &target).unwrap();
    let file = target.blob_file(&a.blob_remote_name(&x));
    std::fs::remove_file(&file).unwrap();
    let mut b = join_device(&target);
    assert_eq!(sync(&mut b, &target).unwrap().blobs_missing, 1);
    new_password(&mut b, &target, "another-password").unwrap().apply(&mut b).unwrap();
    assert_eq!(sync(&mut b, &target).unwrap().blobs_missing, 1);
    receive(&a, &target, "another-password").unwrap().unwrap().apply(&mut a).unwrap();
    assert_eq!(sync(&mut a, &target).unwrap().blobs_up, 1);
    assert_eq!(sync(&mut b, &target).unwrap().blobs_down, 1);
    assert_eq!(b.get_blob(&x).unwrap(), b"x");
}

#[test]
fn a_wrong_clock_does_not_use_up_the_wait() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    let (id, _) = with_picture(&mut a, "Note", b"x");
    sync(&mut a, &target).unwrap();
    edit(&mut a, id, "no picture");
    age_blobs(&target);
    let now = Hlc::now_millis();
    for t in [now, 0, now, now * 3, 5, now * 2, now] {
        assert_eq!(clean(&a, &target, t, WAIT).unwrap().unwrap().removed, 0);
    }
}

#[test]
fn a_picture_missing_from_the_target_is_put_back() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    let (_, x) = with_picture(&mut a, "Note", b"x");
    sync(&mut a, &target).unwrap();
    std::fs::remove_file(target.blob_file(&a.blob_remote_name(&x))).unwrap();
    // The first round looked already; the next look is a day away.
    assert_eq!(sync(&mut a, &target).unwrap().blobs_up, 0);
    a.set_sync_state(&key(&target, "attachments"), "{\"looked\":0,\"tried\":0,\"leftover\":{}}").unwrap();
    assert_eq!(sync(&mut a, &target).unwrap().blobs_up, 1);
    let mut b = join_device(&target);
    sync(&mut b, &target).unwrap();
    assert_eq!(b.get_blob(&x).unwrap(), b"x");
}

#[test]
fn no_picture_goes_while_something_cannot_be_read() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    let (id, x) = with_picture(&mut a, "Note", b"x");
    sync(&mut a, &target).unwrap();
    edit(&mut a, id, "no picture");
    sync(&mut a, &target).unwrap();
    // Unused for long enough, as far as this device noted.
    age_blobs(&target);
    let long_ago = format!("{{\"looked\":0,\"tried\":0,\"leftover\":{{\"{}\":{WAIT}}}}}", a.blob_remote_name(&x));
    let due = || a.set_sync_state(&key(&target, "attachments"), &long_ago).unwrap();
    for mut r in [Report { unreadable: 1, ..Default::default() }, Report { header_rejected: true, ..Default::default() }] {
        due();
        leftover::if_due(&a, &target, &mut r);
        assert_eq!(r.blobs_removed, 0);
    }
    // Cut off at any point: an error stays inside, and it's still there or gone.
    leftover::if_due(&a, &Cut { inner: &target, left: 1.into(), lose_answer: false }, &mut Report::default());
    assert_eq!(target.blobs().unwrap().unwrap().len(), 1);
    // An older server can't list them.
    due();
    assert_eq!(clean(&a, &Lossy(&target, false.into()), Hlc::now_millis(), 0).unwrap(), None);
    let mut r = Report::default();
    leftover::if_due(&a, &target, &mut r);
    assert_eq!((r.blobs_removed, target.blobs().unwrap().unwrap().len()), (1, 0));
}

fn log_len(t: &FolderTarget, v: &Vault) -> usize {
    t.read_log(v.device_id(), 0, 100_000).unwrap().len()
}

#[test]
fn tidying_keeps_the_newest_and_everyone_catches_up() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    let (id, gone) = (new_note(&mut a, "v0"), new_note(&mut a, "deleted later"));
    sync(&mut a, &target).unwrap();
    let mut away = join_device(&target);
    sync(&mut away, &target).unwrap();
    for i in 1..=30 {
        edit(&mut a, id, &format!("v{i}"));
        a.add_task_list(&format!("list {i}")).unwrap();
        sync(&mut a, &target).unwrap();
    }
    a.purge(gone).unwrap();
    let last = new_note(&mut a, "the last one");
    sync(&mut a, &target).unwrap();
    // The one that was away changed something meanwhile, too.
    let other = new_note(&mut away, "written while away");
    let mut t = away.get(id).unwrap();
    t.tags = vec!["away".into()];
    away.put(&mut t).unwrap();

    let before = log_len(&target, &a);
    let removed = tidy(&a, &target).unwrap().unwrap();
    assert_eq!(log_len(&target, &a), before - removed);
    assert_eq!(log_len(&target, &a), 4, "the note, the lists, the deletion, the last note");

    let r = sync(&mut away, &target).unwrap();
    assert_eq!((r.received, r.conflicts, r.unreadable), (4, 0, 0), "{r:?}");
    let mut fresh = join_device(&target);
    for d in [&mut a, &mut away, &mut fresh] {
        sync(d, &target).unwrap();
    }
    assert_eq!((title(&away, id).as_str(), title(&away, gone).as_str(), title(&away, last).as_str()), ("v30", "(gone)", "the last one"));
    assert_eq!(a.get(id).unwrap().tags, ["away"], "and its own change arrived");
    assert_eq!(title(&fresh, other), "written while away");
    assert_eq!(contents(&a), contents(&away));
    assert_eq!(contents(&a), contents(&fresh));
    // Numbering goes on, and a new password still works.
    edit(&mut a, id, "v31");
    assert_eq!(sync(&mut a, &target).unwrap().sent, 1);
    new_password(&mut a, &target, NEW).unwrap().apply(&mut a).unwrap();
    assert_eq!(title(&a, id), "v31");
    assert!(target.remove_records(a.device_id(), &[u64::MAX]).is_err(), "never the last one");
}

#[test]
fn it_tidies_by_itself_and_failing_changes_nothing() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    let id = new_note(&mut a, "v0");
    let mut tidied = 0;
    for i in 1..=230 {
        edit(&mut a, id, &format!("v{i}"));
        let r = sync(&mut a, &target).unwrap();
        tidied += r.tidied;
    }
    assert!(tidied >= 190, "{tidied}");
    assert!(log_len(&target, &a) < 40);
    for i in 0..10 {
        edit(&mut a, id, &format!("w{i}"));
        sync(&mut a, &target).unwrap();
    }
    let before = contents(&a);
    for left in 0..3 {
        let _ = tidy(&a, &Cut { inner: &target, left: left.into(), lose_answer: false });
        let mut n = join_device(&target);
        sync(&mut n, &target).unwrap();
        assert_eq!(contents(&n), before, "cut off after {left}");
    }
    // An older server can't: nothing happens, and syncing goes on.
    assert_eq!(tidy(&a, &Lossy(&target, false.into())).unwrap(), None);
}

#[test]
fn a_record_that_could_not_be_read_and_was_replaced_is_forgotten() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let mut a = first_device(&target);
    let id = new_note(&mut a, "v1");
    sync(&mut a, &target).unwrap();
    // damaged on the target for B, but not when A looks
    let file = walk(&target_root(&target)).into_iter().find(|p| p.ends_with(format!("{}/{:020}", a.device_id(), 1))).unwrap();
    let good = std::fs::read(&file).unwrap();
    std::fs::write(&file, b"junk").unwrap();
    let mut b = join_device(&target);
    assert_eq!(sync(&mut b, &target).unwrap().unreadable, 1);
    edit(&mut a, id, "v2");
    sync(&mut a, &target).unwrap();
    assert_eq!(tidy(&a, &target).unwrap(), Some(0), "what can't be read stays");
    std::fs::write(&file, good).unwrap();
    assert_eq!(tidy(&a, &target).unwrap(), Some(1));
    let k = format!("{}/unread", target.id());
    b.set_sync_state(&k, &b.sync_state(&k).unwrap().unwrap().replace(env!("CARGO_PKG_VERSION"), "older")).unwrap();
    assert_eq!(sync(&mut b, &target).unwrap().unreadable, 0);
    assert_eq!(title(&b, id), "v2");
}

#[test]
fn a_folder_still_waits_for_records_on_their_way() {
    let target = FolderTarget::new(tmp("target")).unwrap();
    let d = Uuid::now_v7();
    for s in [1, 2, 3, 4, 6] {
        target.append(d, s, b"x").unwrap();
    }
    let seqs = |after| target.read_log(d, after, 10).unwrap().into_iter().map(|r| r.0).collect::<Vec<_>>();
    target.remove_records(d, &[1, 3]).unwrap();
    assert_eq!(seqs(0), [2, 4], "5 hasn't arrived");
    target.append(d, 5, b"x").unwrap();
    assert_eq!(seqs(0), [2, 4, 5, 6]);
    target.remove_records(d, &[2, 4]).unwrap();
    assert_eq!((seqs(0), seqs(2)), (vec![5, 6], vec![5, 6]));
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
    target.put_header(&first).unwrap();
    a.add_key_slot("Key", "pim", b"c", b"s", &[7; 32]).unwrap();
    sync(&mut a, &target).unwrap();
    assert!(sync(&mut b, &target).unwrap().header_updated);
    target.put_header(&first).unwrap();
    assert!(!sync(&mut b, &target).unwrap().header_updated);
    assert_eq!(b.key_slots().unwrap().len(), 1);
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

#[cfg(feature = "webdav")]
#[path = "dav_tests.rs"]
mod dav_tests;

/// A browser: empty every time, but always the same device.
#[test]
fn a_browser_goes_on_as_the_same_device() {
    let dir = tmp("browser-target");
    let t = FolderTarget::new(dir.clone()).unwrap();
    let mut a = Vault::create_with_kdf(tmp("browser-a"), PW, KdfParams::insecure_for_tests()).unwrap();
    connect(&mut a, &t).unwrap();
    let mut note = Item::new(Section::Note, "from a");
    a.put(&mut note).unwrap();
    sync(&mut a, &t).unwrap();

    let visit = |before: Option<(Uuid, u64)>| {
        let d = tmp("browser-visit");
        join(&d, &t).unwrap();
        let mut v = Vault::open(&d, PW).unwrap();
        let r = resume(&mut v, &t, before).unwrap();
        assert_eq!(r.sent, 0, "looking around writes nothing");
        let me = (v.device_id(), r.seen[&v.device_id()]);
        (v, me)
    };
    // Only looking leaves no trace on the target.
    let (_, _) = visit(None);
    assert_eq!(t.devices().unwrap().len(), 1);

    let mut me = None;
    for n in 1..=3u64 {
        let (mut v, now) = visit(me);
        if let Some((id, seq)) = me {
            assert_eq!(now, (id, seq), "the same device, where it left off");
        }
        let mut i = v.get(note.id).unwrap();
        i.title = format!("visit {n}");
        v.put(&mut i).unwrap();
        let r = sync(&mut v, &t).unwrap();
        assert_eq!((r.sent, r.conflicts), (1, 0));
        me = Some((v.device_id(), r.seen[&v.device_id()]));
        assert_eq!(me.unwrap().1, n);
        // Edits elsewhere in between build on it, without conflict copies.
        let r = sync(&mut a, &t).unwrap();
        assert_eq!((r.changed, r.conflicts), (1, 0));
        let mut i = a.get(note.id).unwrap();
        assert_eq!(i.title, format!("visit {n}"));
        i.tags = vec![format!("a{n}")];
        a.put(&mut i).unwrap();
        sync(&mut a, &t).unwrap();
    }
    assert_eq!(t.devices().unwrap().len(), 2, "one log for the browser, however many visits");
    let (v, _) = visit(me);
    assert_eq!((v.get(note.id).unwrap().title.as_str(), v.get(note.id).unwrap().tags.clone()), ("visit 3", vec!["a3".to_string()]));

    // The target lost some of its records (an old backup): others may have
    // read those numbers, so it must not use them again.
    let (id, seq) = me.unwrap();
    let (v, now) = visit(Some((id, seq + 2)));
    assert_ne!(v.device_id(), id);
    assert_eq!(now.1, 0);
}
