//! Tidying up: a device removes records from its **own** log that a later
//! record in the same log makes superfluous.
//!
//! No other device is asked or waited for. Whoever hasn't read a removed
//! record yet reads the later one, which includes everything it said. What
//! may go is decided from what the target really holds, read back and
//! decrypted, never from what this device believes it sent.

use std::collections::HashMap;

use pim_core::store::Vault;
use pim_core::sync::{Record, Version};
use pim_core::Hlc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{open, set_state_json, state_json, state_u64, Result, Target, PAGE};

/// Records written since the last time before it's worth another look.
const AFTER: u64 = 200;
const HOUR_MS: u64 = 3_600_000;

#[derive(Default, Serialize, Deserialize)]
struct Last {
    /// Own record number at the last tidying, and how many it left.
    seq: u64,
    kept: u64,
    /// When it was last tried, so a target that can't do it isn't asked
    /// (and the log not read) every round.
    tried: u64,
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum About {
    Item(Uuid),
    Setting(String),
}

struct Entry {
    seq: u64,
    about: About,
    /// `None`: a deletion from before 0.2.10, which doesn't say what it knew of.
    version: Option<Version>,
    deletion: bool,
    print: String,
}

impl Entry {
    fn new(seq: u64, record: &Record) -> Result<Entry> {
        let (about, version, deletion) = match record {
            Record::Item { item, version, .. } => (About::Item(item.id), Some(Version::of(version, item.updated)), false),
            Record::Meta { key, hlc, version, .. } => (About::Setting(key.clone()), Some(Version::of(version, *hlc)), false),
            Record::Purge { id, version } => (About::Item(*id), version.clone(), true),
        };
        let print = pim_core::crypto::fingerprint(&serde_json::to_vec(record).map_err(pim_core::Error::from)?);
        Ok(Entry { seq, about, version, deletion, print })
    }

    /// Reading `self` alone leaves a device where reading `old` and then
    /// `self` would. Two different results of the same edits both stay: every
    /// device compares them to pick the same one.
    fn replaces(&self, old: &Entry) -> bool {
        if self.print == old.print {
            return true;
        }
        // An item written after its deletion doesn't undo what the deletion
        // says about other devices' copies.
        if old.deletion && !self.deletion {
            return false;
        }
        match (&self.version, &old.version) {
            (Some(new), Some(old)) => new != old && new.covers(old),
            _ => false,
        }
    }
}

/// The record numbers that can go, given a whole log in order. Never the last
/// one: the numbering and [`crate::Rekey::seen`] rest on it.
fn superfluous(log: Vec<Entry>) -> Vec<u64> {
    let mut kept: HashMap<About, Vec<Entry>> = HashMap::new();
    let mut out = Vec::new();
    for e in log.into_iter().rev() {
        // Only what stays counts, so nothing rests on a removed record.
        if kept.get(&e.about).is_some_and(|later| later.iter().any(|l| l.replaces(&e))) {
            out.push(e.seq);
        } else {
            kept.entry(e.about.clone()).or_default().push(e);
        }
    }
    out.reverse();
    out
}

/// Tidies this device's log now. `None`: the target can't.
pub fn tidy(vault: &Vault, target: &dyn Target) -> Result<Option<usize>> {
    let me = vault.device_id();
    target.set_epoch(vault.epoch());
    if !target.remove_records(me, &[])? {
        return Ok(None);
    }
    let (mut log, mut last, mut total) = (Vec::new(), 0, 0u64);
    loop {
        let page = target.read_log(me, last, PAGE)?;
        let full = page.len() >= PAGE;
        for (seq, sealed) in page {
            if seq <= last {
                return Err(crate::Error::Target("it sent records out of order".into()));
            }
            last = seq;
            total += 1;
            // One that can't be read stays, and proves nothing.
            if let Some(env) = open(vault, me, &sealed) {
                log.push(Entry::new(seq, &env.record)?);
            }
        }
        if !full {
            break;
        }
    }
    let mut gone = superfluous(log);
    gone.retain(|s| *s != last);
    if !gone.is_empty() {
        target.remove_records(me, &gone)?;
    }
    let done = Last { seq: last, kept: total - gone.len() as u64, tried: Hlc::now_millis() };
    set_state_json(vault, target, "tidy", &done)?;
    Ok(Some(gone.len()))
}

/// Tidies when enough has piled up. Best effort: the round itself is done.
pub(crate) fn if_due(vault: &Vault, target: &dyn Target) -> usize {
    let due = || -> Result<bool> {
        let last: Last = state_json(vault, target, "tidy")?;
        let new = state_u64(vault, target, "seq")?.saturating_sub(last.seq);
        let now = Hlc::now_millis();
        if new < AFTER.max(last.kept / 2) || now.abs_diff(last.tried) < HOUR_MS {
            return Ok(false);
        }
        set_state_json(vault, target, "tidy", &Last { tried: now, ..last })?;
        Ok(true)
    };
    if !due().unwrap_or(false) {
        return 0;
    }
    tidy(vault, target).ok().flatten().unwrap_or(0)
}
