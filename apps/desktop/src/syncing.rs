//! Sync on the desktop: runs `pim_app::sync` rounds on a thread with a
//! second vault handle (`Vault::reopen`), so typing never waits for the
//! network, and reports back on the UI thread.

use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use pim_app::sync::{self, Outcome, Switch};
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

    /// Like `spawn_with_handle`, for jobs after which this vault may have to
    /// follow the server to a new master key (on this thread, which has the
    /// only handle by then).
    fn spawn_switch(
        mut self: Pin<&mut Self>,
        job: impl FnOnce(&mut Vault) -> (Outcome, Option<Switch>) + Send + 'static,
        done: impl FnOnce(Pin<&mut Self>, Outcome) + Send + 'static,
    ) -> Result<(), String> {
        if *self.sync_busy() {
            return Err("Tenebrary is syncing right now. Try again in a moment.".into());
        }
        let mut h = self.app.background_handle()?;
        self.as_mut().set_sync_busy(true);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let (mut out, switch) = job(&mut h);
            drop(h);
            let _ = thread.queue(move |mut this: Pin<&mut qobject::Backend>| {
                this.as_mut().set_sync_busy(false);
                if let Some(s) = switch {
                    if let Err(e) = this.as_mut().rust_mut().app.apply_switch(&s) {
                        out = Err(if this.app.is_unlocked() { e } else { "The vault was locked before this was finished. Unlock it, then sign in to sync with the new password.".into() });
                    }
                    this.as_mut().bump();
                }
                done(this.as_mut(), out);
                this.sync_now();
            });
        });
        Ok(())
    }

    pub fn change_password(mut self: Pin<&mut Self>, current: &QString, new_password: &QString) -> bool {
        let (cur, new) = (Zeroizing::new(current.to_string()), Zeroizing::new(new_password.to_string()));
        if let Err(e) = self.app.check_password_change(&cur, &new) {
            return self.fail(e);
        }
        if !self.app.sync_configured() {
            return match self.as_mut().rust_mut().app.change_password(&cur, &new) {
                Ok(()) => {
                    self.password_finished(true, q(""));
                    true
                }
                Err(e) => self.fail(e),
            };
        }
        let job = move |v: &mut Vault| match sync::change_password(v, &new) {
            Ok(s) => (Ok((Default::default(), String::new())), Some(s)),
            Err(e) => (Err(e), None),
        };
        let started = self.as_mut().spawn_switch(job, |this, out| match out {
            Ok(_) => this.password_finished(true, q("")),
            Err(e) => this.password_finished(false, q(&e)),
        });
        match started {
            Ok(()) => true,
            Err(e) => self.fail(e),
        }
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

    pub fn sync_setup_storage(self: Pin<&mut Self>, url: &QString, user: &QString, password: &QString) {
        let (url, user) = (url.to_string(), user.to_string());
        let pw = Zeroizing::new(password.to_string());
        self.spawn_with_handle(move |v| sync::setup_storage(v, &url, &user, &pw));
    }

    pub fn sync_sign_in(mut self: Pin<&mut Self>, password: &QString) {
        let pw = Zeroizing::new(password.to_string());
        let started = self.as_mut().spawn_switch(move |v| sync::sign_in(v, &pw), |this, out| this.sync_done(out));
        if let Err(e) = started {
            self.sync_finished(false, q(&e), 0);
        }
    }

    pub fn sync_disable(mut self: Pin<&mut Self>) {
        self.app.sync_disable();
        self.as_mut().bump();
    }

    pub fn join_from_server(self: Pin<&mut Self>, url: &QString, account: &QString, password: &QString) {
        let (url, account) = (url.to_string(), account.to_string());
        let pw = Zeroizing::new(password.to_string());
        self.join_with(move |dir| sync::join(dir, &url, &account, &pw));
    }

    pub fn join_from_storage(self: Pin<&mut Self>, url: &QString, user: &QString, storage_password: &QString, password: &QString) {
        let (url, user) = (url.to_string(), user.to_string());
        let (storage, pw) = (Zeroizing::new(storage_password.to_string()), Zeroizing::new(password.to_string()));
        self.join_with(move |dir| sync::join_storage(dir, &url, &user, &storage, &pw));
    }

    fn join_with(mut self: Pin<&mut Self>, fetch: impl FnOnce(&std::path::Path) -> Result<(Vault, String), String> + Send + 'static) {
        if *self.sync_busy() || self.app.is_unlocked() {
            return;
        }
        let dir = self.app.dir().to_path_buf();
        self.as_mut().set_sync_busy(true);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let res = fetch(&dir);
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
