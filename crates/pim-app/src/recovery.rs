//! The recovery key, for when the vault password is forgotten.

use std::path::Path;

use pim_core::{Error, Vault};
use serde_json::json;

use crate::{err, sync, App, Res};

pub use pim_core::recovery::new_words;

/// What came of [`recover`].
pub enum Recovered {
    /// Open, with the new password.
    Open(Box<Vault>),
    /// The words are right, but where the vault syncs didn't take the new
    /// password, so nothing changed. Why; `stop_sync` would go on without it.
    SyncRefused(String),
}

/// Opens the vault in `dir` with its recovery key and gives it a new
/// password. The server only knows a sign-in made from the forgotten
/// password, so it changes through the session this device still has.
/// With `stop_sync` the vault stops syncing here instead. Blocks.
pub fn recover(dir: &Path, words: &str, new_password: &str, stop_sync: bool) -> Res<Recovered> {
    pim_core::password::check_new(new_password).map_err(err)?;
    let mut v = Vault::open_with_recovery_key(dir, words).map_err(|e| match e {
        Error::Decrypt => "These words don't open this vault. Was a newer recovery key made, or the password changed since you wrote them down?".into(),
        Error::NotFound => "This vault has no recovery key. Changing the password ends the one before it.".into(),
        e => err(e),
    })?;
    if sync::configured(&v) && !stop_sync {
        let s = match sync::change_password(&mut v, new_password) {
            Ok(s) => s,
            Err(why) => return Ok(Recovered::SyncRefused(why)),
        };
        s.apply(&mut v).map_err(|e| format!("The password was changed, but not everything was finished ({e}). Unlock with the new password to finish it."))?;
    } else {
        v.change_password(new_password).map_err(err)?;
        if sync::configured(&v) {
            sync::disable(&v);
        }
    }
    Ok(Recovered::Open(Box::new(v)))
}

impl App {
    /// JSON {on, created (ms)}. Also while locked.
    pub fn recovery_info(&self) -> String {
        let made = Vault::recovery_key_at(self.dir()).ok().flatten();
        json!({ "on": made.is_some(), "created": made }).to_string()
    }

    /// Makes `words` the recovery key, in place of an earlier one.
    pub fn set_recovery_key(&mut self, password: &str, words: &str) -> Res<()> {
        self.v()?;
        if !self.check_password(password) {
            return Err("Wrong password.".into());
        }
        self.change(|v| v.set_recovery_key(words))
    }

    pub fn remove_recovery_key(&mut self) -> Res<()> {
        self.change(|v| v.remove_recovery_key())
    }

    /// [`recover`] for this vault. `Some`: the reason of
    /// [`Recovered::SyncRefused`].
    pub fn recover(&mut self, words: &str, new_password: &str, stop_sync: bool) -> Res<Option<String>> {
        match recover(self.dir(), words, new_password, stop_sync)? {
            Recovered::Open(v) => {
                self.set_vault(*v);
                Ok(None)
            }
            Recovered::SyncRefused(why) => Ok(Some(why)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pim_core::crypto::KdfParams;

    #[test]
    fn a_forgotten_password() {
        let base = std::env::temp_dir().join(format!("pim-app-recover-{}", uuid::Uuid::now_v7()));
        let dir = base.join("vault");
        let (old, new) = ("the first password", "the second password");
        let mut a = App::new(&dir, base.join("cache"));
        a.set_vault(Vault::create_with_kdf(&dir, old, KdfParams::insecure_for_tests()).unwrap());
        a.create_item("note", "kept").unwrap();
        let words = new_words();
        assert!(a.recovery_info().contains("\"on\":false"));
        assert_eq!(a.set_recovery_key("not it", &words).unwrap_err(), "Wrong password.");
        a.set_recovery_key(old, &words).unwrap();
        a.lock();
        assert!(a.recovery_info().contains("\"on\":true"), "known while locked");

        assert!(a.recover(&words, "short", false).is_err());
        assert!(a.recover(&new_words(), new, false).unwrap_err().contains("don't open"));
        assert!(!a.is_unlocked() && a.check_password(old), "nothing changed");
        assert_eq!(a.recover(&words, new, false).unwrap(), None);
        assert!(a.is_unlocked() && a.check_password(new) && !a.check_password(old));
        assert_eq!(a.notes_total(), 1);

        // Syncing through a folder that isn't there: nothing changes, unless
        // syncing may stop.
        let folder = base.join("target");
        let mut h = a.background_handle().unwrap();
        sync::setup(&mut h, &dir, &folder.display().to_string(), "", new, "").unwrap();
        drop(h);
        a.set_recovery_key(new, &words).unwrap();
        a.lock();
        std::fs::rename(&folder, base.join("moved")).unwrap();
        assert!(a.recover(&words, old, false).unwrap().is_some());
        assert!(!a.is_unlocked() && a.check_password(new));
        assert_eq!(a.recover(&words, old, true).unwrap(), None);
        assert!(a.check_password(old) && !a.sync_configured());
        a.lock();
        let _ = std::fs::remove_dir_all(base);
    }
}
