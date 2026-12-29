//! Web clips on the desktop: runs `pim_app::clipper`'s listener and stores
//! what it receives on the UI thread, where the vault lives. While the vault
//! is locked, clips wait in memory (never on disk) until it's unlocked.

use std::pin::Pin;
use std::sync::{mpsc, Arc};
use std::time::Duration;

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::QString;
use pim_app::clipper::{Listener, Outcome, Receiver, Settings, PORT};
use pim_core::clip::{self, Ready};
use serde_json::json;

use crate::bridge::{q, qobject};

const MAX_WAITING: usize = 20;
const MAX_WAITING_BYTES: usize = 150 * 1024 * 1024;

#[derive(Default)]
pub struct Clips {
    listener: Option<Listener>,
    settings: Settings,
    error: String,
    waiting: Vec<Ready>,
}

struct ToApp(CxxQtThread<qobject::Backend>);

impl ToApp {
    /// Runs `f` on the UI thread and waits for its answer.
    fn ask<T: Send + 'static>(&self, f: impl FnOnce(Pin<&mut qobject::Backend>) -> T + Send + 'static) -> Option<T> {
        let (tx, rx) = mpsc::channel();
        self.0
            .queue(move |this: Pin<&mut qobject::Backend>| {
                let _ = tx.send(f(this));
            })
            .ok()?;
        rx.recv_timeout(Duration::from_secs(20)).ok()
    }
}

impl Receiver for ToApp {
    fn locked(&self) -> bool {
        self.ask(|this| !this.app.is_unlocked()).unwrap_or(true)
    }

    fn receive(&self, ready: Ready) -> Outcome {
        self.ask(move |this| this.take_clip(ready)).unwrap_or_else(|| Outcome::Failed("Tenebrary is busy. Try again in a moment.".into()))
    }
}

impl qobject::Backend {
    fn take_clip(mut self: Pin<&mut Self>, ready: Ready) -> Outcome {
        if self.app.is_unlocked() {
            return self.store_clip(ready);
        }
        let waiting = &mut self.as_mut().rust_mut().clips.waiting;
        if !waiting.iter().any(|w| w.id() == ready.id()) {
            if waiting.len() >= MAX_WAITING || waiting.iter().map(Ready::size).sum::<usize>() + ready.size() > MAX_WAITING_BYTES {
                return Outcome::Failed("Tenebrary is locked and too many clips are waiting. Unlock it first.".into());
            }
            waiting.push(ready);
        }
        self.clip_waiting();
        Outcome::Waiting
    }

    fn store_clip(mut self: Pin<&mut Self>, ready: Ready) -> Outcome {
        let saved = match self.as_mut().rust_mut().app.vault_mut() {
            Some(v) => clip::save(v, ready),
            None => return Outcome::Failed("Tenebrary is locked.".into()),
        };
        match saved {
            Ok(true) => {
                self.bump();
                Outcome::Saved
            }
            Ok(false) => Outcome::Already,
            Err(e) => Outcome::Failed(format!("The clip couldn't be saved: {e}")),
        }
    }

    /// Stores the clips that came while the vault was locked.
    pub fn save_waiting_clips(mut self: Pin<&mut Self>) -> i32 {
        if !self.app.is_unlocked() {
            return 0;
        }
        let waiting = std::mem::take(&mut self.as_mut().rust_mut().clips.waiting);
        let mut saved = 0;
        for ready in waiting {
            match self.as_mut().store_clip(ready) {
                Outcome::Failed(e) => {
                    self.as_mut().fail(e);
                }
                _ => saved += 1,
            }
        }
        saved
    }

    fn clipper_restart(mut self: Pin<&mut Self>) {
        let thread = self.qt_thread();
        let mut this = self.as_mut().rust_mut();
        let clips = &mut this.clips;
        clips.listener = None; // frees the port first
        clips.error.clear();
        if !clips.settings.enabled || clips.settings.code_hash.is_empty() {
            return;
        }
        // the self-test must not get in the way of the real app
        let port = if std::env::args().any(|a| a == "--selftest") { 0 } else { PORT };
        match Listener::start(port, &clips.settings.code_hash, Arc::new(ToApp(thread))) {
            Ok(l) => clips.listener = Some(l),
            Err(e) => clips.error = format!("Can't listen on port {port}: {e}"),
        }
    }

    /// At startup: listens if the user turned it on before.
    pub fn clipper_start(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().clips.settings = Settings::file().map(|f| Settings::load(&f)).unwrap_or_default();
        self.clipper_restart();
    }

    pub fn clipper_info(&self) -> QString {
        let c = &self.clips;
        q(&json!({
            "enabled": c.settings.enabled,
            "paired": !c.settings.code_hash.is_empty(),
            "running": c.listener.is_some(),
            "port": c.listener.as_ref().map(Listener::port).unwrap_or(PORT),
            "error": c.error,
        })
        .to_string())
    }

    fn clipper_save(mut self: Pin<&mut Self>) {
        let saved = Settings::file().ok_or_else(|| std::io::Error::other("there is no home folder")).and_then(|f| self.clips.settings.save(&f));
        self.as_mut().clipper_restart();
        if let Err(e) = saved {
            self.as_mut().rust_mut().clips.error = format!("Can't save this setting: {e}");
        }
    }

    pub fn clipper_enable(mut self: Pin<&mut Self>, on: bool) {
        self.as_mut().rust_mut().clips.settings.enabled = on;
        self.clipper_save();
    }

    /// A new pairing code; browsers paired before stop working.
    pub fn clipper_new_code(mut self: Pin<&mut Self>) -> QString {
        let code = self.as_mut().rust_mut().clips.settings.new_code();
        self.clipper_save();
        q(&code)
    }
}
