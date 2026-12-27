//! Attachments nothing uses any more are removed from the target.
//!
//! The target can't tell which those are: it knows neither what is in a
//! record nor which attachment a name stands for. So each device looks once a
//! day, right after a full round, and compares what is there with its own
//! items (the trash included). An attachment goes once the same device has
//! seen it unused for [`WAIT`]. Three things keep a needed one safe:
//!
//! - Before sending a record a device makes sure that its attachments are on
//!   the target ([`Target::has_blob`]), it doesn't rely on having sent them.
//! - The target keeps what was put there or asked for in the last day, so
//!   one that is just being used again doesn't vanish in between.
//! - A device puts back what its items use and the target lacks. Local copies
//!   aren't removed.

use std::collections::{BTreeMap, HashMap, HashSet};

use pim_core::store::Vault;
use pim_core::Hlc;
use serde::{Deserialize, Serialize};

use crate::{set_state_json, state_json, Report, Result, Target};

const HOUR_MS: u64 = 3_600_000;
const DAY_MS: u64 = 24 * HOUR_MS;
/// How long an attachment has to be unused before it goes. Counted from look
/// to look, at most [`STEP`] each time: a clock that jumps (or a device that
/// was off for weeks) can't use it up in one go.
pub const WAIT: u64 = 30 * DAY_MS;
const STEP: u64 = 2 * DAY_MS;
/// How long a target keeps one that was put there or asked for.
pub const FRESH: u64 = DAY_MS;

#[derive(Default, Serialize, Deserialize)]
struct Seen {
    /// The last look, and when one was last tried.
    looked: u64,
    tried: u64,
    /// Unused ones, by their name on the target, and for how long.
    leftover: BTreeMap<String, u64>,
}

/// What a look did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Cleaned {
    pub removed: usize,
    pub put_back: usize,
}

/// Looks now, as if it were `now`. Only right after a round that read
/// everything. `None`: the target can't list attachments (an older server).
pub fn clean(vault: &Vault, target: &dyn Target, now: u64, wait: u64) -> Result<Option<Cleaned>> {
    target.set_epoch(vault.epoch());
    let Some(there) = target.blobs()? else { return Ok(None) };
    let there: HashSet<String> = there.into_iter().collect();
    let used: HashMap<String, _> = vault.referenced_blobs()?.into_iter().map(|b| (vault.blob_remote_name(&b), b)).collect();
    let mut done = Cleaned::default();
    for (name, b) in &used {
        if !there.contains(name) && vault.has_blob(b) {
            target.put_blob(name, &vault.blob_sealed(b)?)?;
            done.put_back += 1;
        }
    }
    let before: Seen = state_json(vault, target, "attachments")?;
    let step = now.saturating_sub(before.looked).min(STEP);
    let mut leftover = BTreeMap::new();
    for name in there.into_iter().filter(|n| !used.contains_key(n)) {
        let unused = before.leftover.get(&name).map_or(0, |t| t + step);
        leftover.insert(name, unused);
    }
    let due: Vec<String> = leftover.iter().filter(|(_, t)| **t >= wait).map(|(n, _)| n.clone()).collect();
    set_state_json(vault, target, "attachments", &Seen { looked: now, tried: before.tried, leftover })?;
    if !due.is_empty() {
        done.removed = target.remove_blobs(&due)?;
    }
    Ok(Some(done))
}

/// Looks if the last time is a day ago. Best effort: the round itself is done.
pub(crate) fn if_due(vault: &Vault, target: &dyn Target, report: &mut Report) {
    // What can't be read may use any of them.
    if report.unreadable > 0 || report.header_rejected {
        return;
    }
    let now = Hlc::now_millis();
    let due = || -> Result<bool> {
        let last: Seen = state_json(vault, target, "attachments")?;
        // If it fails, again in an hour.
        if now.abs_diff(last.looked) < DAY_MS || now.abs_diff(last.tried) < HOUR_MS {
            return Ok(false);
        }
        set_state_json(vault, target, "attachments", &Seen { tried: now, ..last })?;
        Ok(true)
    };
    if !due().unwrap_or(false) {
        return;
    }
    if let Ok(Some(done)) = clean(vault, target, now, WAIT) {
        report.blobs_removed = done.removed;
        report.blobs_up += done.put_back;
    }
}
