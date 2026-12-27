//! WebDAV against a small server that can also misbehave.

use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;

use super::*;

#[path = "dav_server.rs"]
mod dav_server;
pub use dav_server::{serve, Faults};

/// The big random test through WebDAV, with a storage that is busy at times.
#[test]
fn any_order_converges_over_webdav() {
    std::thread::scope(|s| {
        for seed in 1..=4 {
            s.spawn(move || {
                let faults = Faults { busy: 7.into(), no_put_new: seed % 2 == 0, paths_only: seed > 2, ..Default::default() };
                random_run(seed, FolderTarget::dav(tmp("dav"), Arc::new(faults)));
            });
        }
    });
}

#[test]
fn it_finds_out_what_works_and_refuses_what_is_not_safe() {
    let ways = |f: Faults| WebDavTarget::find(&serve(tmp("dav"), Arc::new(f)), "me", "storage-pw").map(|t| t.ways());
    assert_eq!(ways(Faults::default()).unwrap(), Ways { to_path: false, put_new: true });
    assert_eq!(ways(Faults { no_put_new: true, ..Default::default() }).unwrap(), Ways { to_path: false, put_new: false });
    assert_eq!(ways(Faults { paths_only: true, ..Default::default() }).unwrap(), Ways { to_path: true, put_new: true });
    let e = ways(Faults { overwrites: true, ..Default::default() }).unwrap_err();
    assert!(e.to_string().contains("isn't safe"), "{e}");
    let root = tmp("dav");
    let url = serve(root.clone(), Default::default());
    assert!(matches!(WebDavTarget::find(&url, "me", "wrong"), Err(Error::Unauthorized)));
    assert!(matches!(WebDavTarget::find(&url.replace("/dav", "/other"), "me", "storage-pw"), Err(Error::Target(_))));
    WebDavTarget::find(&url, "me", "storage-pw").unwrap();
    assert_eq!(std::fs::read_dir(root.join("Tenebrary/tmp")).unwrap().count(), 0, "cleans up after itself");
    // The folder itself, typed on the next device, is the same place.
    assert_eq!(WebDavTarget::find(&format!("{url}/Tenebrary"), "me", "storage-pw").unwrap().address(), format!("{url}/Tenebrary/"));
}

/// Nextcloud and ownCloud: the address of the site is enough.
#[test]
fn the_address_of_a_nextcloud_is_enough() {
    let root = tmp("dav");
    std::fs::create_dir_all(root.join("remote.php/dav/files/me")).unwrap();
    let url = serve(root, Arc::new(Faults { site: true, ..Default::default() }));
    let t = WebDavTarget::find(&url, "me", "storage-pw").unwrap();
    assert!(t.address().ends_with("/remote.php/dav/files/me/Tenebrary/"));
}

#[test]
fn lost_answers_over_webdav_lose_nothing() {
    for put in [false, true] {
        let faults = Arc::new(Faults { no_put_new: put, ..Default::default() });
        let target = FolderTarget::dav(tmp("dav"), faults.clone());
        let mut a = first_device(&target);
        sync(&mut a, &target).unwrap();
        let id = a.device_id();
        for n in 0..12 {
            with_picture(&mut a, &format!("note {n}"), format!("picture {n}").as_bytes());
        }
        faults.lose.store(5, Relaxed);
        let mut tries = 0;
        while sync(&mut a, &target).is_err() {
            tries += 1;
            assert!(tries < 60);
        }
        faults.lose.store(0, Relaxed);
        assert!(tries > 0);
        assert_eq!(a.device_id(), id, "it recognizes its own records");
        let mut b = join_device(&target);
        let r = sync(&mut b, &target).unwrap();
        assert_eq!((r.received, r.blobs_missing, r.unreadable), (12, 0, 0));
        assert_eq!(contents(&a), contents(&b));
    }
}

#[test]
fn a_file_that_is_too_big_stays_here_and_the_rest_syncs() {
    let faults = Arc::new(Faults { max: 50_000.into(), ..Default::default() });
    let target = FolderTarget::dav(tmp("dav"), faults.clone());
    let mut a = first_device(&target);
    let (id, big) = with_picture(&mut a, "Big", &[7; 60_000]);
    let small = with_picture(&mut a, "Small", b"small").1;
    let r = sync(&mut a, &target).unwrap();
    assert_eq!((r.sent, r.blobs_up, r.too_big.clone()), (2, 1, vec![big.clone()]));
    // Known by now: not sent again with every edit, but still reported.
    let before = faults.count.load(Relaxed);
    assert_eq!(sync(&mut a, &target).unwrap().too_big, vec![big.clone()]);
    assert!(faults.count.load(Relaxed) - before < 8);
    let mut b = join_device(&target);
    assert_eq!(sync(&mut b, &target).unwrap().blobs_missing, 1);
    assert_eq!(b.get_blob(&small).unwrap(), b"small");
    // A new password works with it, too.
    new_password(&mut a, &target, NEW).unwrap().apply(&mut a).unwrap();
    assert_eq!(sync(&mut a, &target).unwrap().too_big, [big]);
    edit(&mut a, id, "without it");
    assert!(sync(&mut a, &target).unwrap().too_big.is_empty());

    faults.full.store(true, Relaxed);
    new_note(&mut a, "one more");
    assert!(matches!(sync(&mut a, &target), Err(Error::Full)));
    faults.full.store(false, Relaxed);
    assert_eq!(sync(&mut a, &target).unwrap().sent, 1);
}

/// Deleted by someone, or a drive that isn't mounted: going on would leave a
/// copy with only the newest changes in it.
#[test]
fn a_target_that_lost_everything_is_not_started_over() {
    for dav in [false, true] {
        let target = if dav { FolderTarget::dav(tmp("dav"), Default::default()) } else { FolderTarget::new(tmp("target")).unwrap() };
        let mut a = first_device(&target);
        new_note(&mut a, "one");
        sync(&mut a, &target).unwrap();
        for e in std::fs::read_dir(target_root(&target)).unwrap().flatten() {
            if e.path().is_dir() { std::fs::remove_dir_all(e.path()).unwrap() } else { std::fs::remove_file(e.path()).unwrap() }
        }
        new_note(&mut a, "two");
        assert!(matches!(sync(&mut a, &target), Err(Error::Gone)));
        assert!(target.devices().unwrap().is_empty());
        // Set up again: everything goes there.
        connect(&mut a, &target).unwrap();
        assert_eq!(sync(&mut a, &target).unwrap().sent, 2);
    }
}

/// A big made-up vault on a real server, only through WebDAV:
/// `PIM_DAV_URL=http://localhost:… PIM_DAV_NOTES=2000 cargo test -p pim-sync
/// --release big_vault -- --ignored --nocapture` (user "me", "storage-pw").
#[test]
#[ignore]
fn big_vault() {
    let url = std::env::var("PIM_DAV_URL").unwrap();
    let notes: usize = std::env::var("PIM_DAV_NOTES").map_or(2000, |n| n.parse().unwrap());
    let mut last = std::time::Instant::now();
    let mut took = |what: &str| {
        println!("{:7.1} s  {what}", last.elapsed().as_secs_f32());
        last = std::time::Instant::now();
    };
    let find = || WebDavTarget::find(&url, "me", "storage-pw").unwrap();
    let target = find();
    println!("{} {:?}", target.address(), target.ways());
    took("find the storage");
    let mut a = Vault::create_with_kdf(tmp("big"), PW, KdfParams::insecure_for_tests()).unwrap();
    for n in 0..notes {
        if n % 20 == 0 {
            let data: Vec<u8> = (0..200_000u32).map(|i| (i.wrapping_mul(n as u32 + 7) >> 5) as u8).collect();
            with_picture(&mut a, &format!("picture {n}"), &data);
        } else {
            new_note(&mut a, &format!("note {n}"));
        }
    }
    let (_, big) = with_picture(&mut a, "45 MB", &vec![5; 45 << 20]);
    took("make the vault");
    connect(&mut a, &target).unwrap();
    let r = sync(&mut a, &target).unwrap();
    println!("{} sent, {} files, too big: {}", r.sent, r.blobs_up, r.too_big.len());
    took("first sync");
    assert_eq!(sync(&mut a, &target).unwrap().sent, 0);
    took("sync with nothing new");
    new_note(&mut a, "one more");
    assert_eq!(sync(&mut a, &target).unwrap().sent, 1);
    took("sync one note");
    let there = find();
    let dir = tmp("big");
    join(&dir, &there).unwrap();
    let mut b = Vault::open(&dir, PW).unwrap();
    let r = sync(&mut b, &there).unwrap();
    assert_eq!((r.received, r.unreadable), (notes + 2, 0));
    assert_eq!(r.blobs_missing, usize::from(b.get_blob(&big).is_err()));
    took("a second device gets everything");
    assert!(contents(&a) == contents(&b));
    clean(&b, &there, Hlc::now_millis(), WAIT).unwrap();
    tidy(&b, &there).unwrap();
    took("daily clean-up");
    let s = new_password(&mut a, &target, NEW).unwrap();
    s.apply(&mut a).unwrap();
    took("new password");
    assert!(matches!(sync(&mut b, &there), Err(Error::PasswordChanged)));
    receive(&b, &there, NEW).unwrap().unwrap().apply(&mut b).unwrap();
    sync(&mut b, &there).unwrap();
    new_note(&mut b, "from the second");
    sync(&mut b, &there).unwrap();
    sync(&mut a, &target).unwrap();
    assert!(contents(&a) == contents(&b));
    took("the second device follows");
}
