//! Sync on the desktop: runs `pim_app::sync` rounds on a thread with a
//! second vault handle (`Vault::reopen`), so typing never waits for the
//! network, and reports back on the UI thread.

use std::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::QString;
use pim_app::sync::{self, Outcome};
use pim_core::Vault;
use zeroize::Zeroizing;

use crate::bridge::{q, qobject};

impl qobject::Backend {
    fn sync_done(mut self: Pin<&mut Self>, out: Outcome) {
        self.as_mut().set_sync_busy(false);
        match out {
            Ok((r, msg)) => {
                if r.changed > 0 || r.conflicts > 0 || r.header_updated {
                    self.as_mut().bump();
                }
                self.sync_finished(true, q(&msg), r.conflicts as i32);
            }
            Err(msg) => self.sync_finished(false, q(&msg), 0),
        }
    }

    /// Runs `job` on a thread with a second handle on the open vault.
    fn spawn_with_handle(mut self: Pin<&mut Self>, job: impl FnOnce(&mut Vault) -> Outcome + Send + 'static) {
        if *self.sync_busy() || !self.app.is_unlocked() {
            return;
        }
        let handle = match self.app.background_handle() {
            Ok(h) => h,
            Err(e) => return self.sync_finished(false, q(&e), 0),
        };
        self.as_mut().set_sync_busy(true);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let mut h = handle;
            let out = job(&mut h);
            drop(h);
            let _ = thread.queue(move |this: Pin<&mut qobject::Backend>| this.sync_done(out));
        });
    }

    pub fn sync_info(&self) -> QString {
        q(&self.app.sync_info())
    }

    pub fn sync_has_pending(&self) -> bool {
        self.app.sync_has_pending()
    }

    pub fn sync_now(self: Pin<&mut Self>) {
        if !self.app.sync_configured() {
            return;
        }
        self.spawn_with_handle(sync::run);
    }

    pub fn sync_setup(self: Pin<&mut Self>, url: &QString, account: &QString, password: &QString, invite: &QString) {
        let (url, account, invite) = (url.to_string(), account.to_string(), invite.to_string());
        let pw = Zeroizing::new(password.to_string());
        let dir = self.app.dir().to_path_buf();
        self.spawn_with_handle(move |v| sync::setup(v, &dir, &url, &account, &pw, &invite));
    }

    pub fn sync_sign_in(self: Pin<&mut Self>, password: &QString) {
        let pw = Zeroizing::new(password.to_string());
        self.spawn_with_handle(move |v| sync::sign_in(v, &pw));
    }

    pub fn sync_disable(mut self: Pin<&mut Self>) {
        self.app.sync_disable();
        self.as_mut().bump();
    }

    pub fn join_from_server(mut self: Pin<&mut Self>, url: &QString, account: &QString, password: &QString) {
        if *self.sync_busy() || self.app.is_unlocked() {
            return;
        }
        let (url, account) = (url.to_string(), account.to_string());
        let pw = Zeroizing::new(password.to_string());
        let dir = self.app.dir().to_path_buf();
        self.as_mut().set_sync_busy(true);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let res = sync::join(&dir, &url, &account, &pw);
            let _ = thread.queue(move |mut this: Pin<&mut qobject::Backend>| {
                this.as_mut().set_sync_busy(false);
                match res {
                    Ok((vault, msg)) => {
                        this.as_mut().opened(vault);
                        this.sync_finished(true, q(&msg), 0);
                    }
                    Err(msg) => this.sync_finished(false, q(&msg), 0),
                }
            });
        });
    }
}
