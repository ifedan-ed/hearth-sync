//! When the engine's batches become durable (docs/core-design.md, "The
//! durability boundary").
//!
//! The engine commits every batch with `Store::apply_unsynced`, and makes
//! them durable with `Store::sync` only at the boundary: before any call
//! to the outside (the disk or Hearth). A power cut can then take away
//! only batches the outside has not seen acted on, so the state the next
//! start finds is one the engine was in before its last act, exactly as
//! when every batch was durable at once.
//!
//! The one exception: a download's step on its own temporary file (its
//! read from Hearth, its writes into the file, the hash read of it, its
//! times, flush and look) goes ahead with batches pending once the
//! operation's row that names the file is durable. That file is known to
//! nothing but that row, and whatever the row says after a cut (an
//! earlier count of bytes, `Transferring` instead of `Verified`), the
//! next step reads the file again or resumes it and checks the hash before
//! anything is visible (I4, I5).
//!
//! What this module keeps true:
//!
//! - `unsynced` is true exactly while a batch applied since the last
//!   `sync` may be lost.
//! - `temp_durable` holds exactly the downloads whose durable row names
//!   their temporary file (`Transferring`, `Verified`): it is updated from
//!   the rows written since the last `sync` (`temp_pending`) only when
//!   they become durable.

use std::collections::{BTreeMap, BTreeSet};

use super::{Engine, EngineResult};
use crate::env::Env;
use crate::ids::OpId;
use crate::store::{Batch, Store, Write};
use crate::tree::{OpKind, OpState};

/// What the engine knows of its batches' durability.
#[derive(Debug)]
pub(super) struct Durability {
    /// A batch applied since the last `sync` may be lost to a power cut.
    unsynced: bool,
    /// Downloads whose durable row names their temporary file.
    temp_durable: BTreeSet<OpId>,
    /// The operations written since the last `sync`, each with whether its
    /// last row written names its temporary file (false: another state, or
    /// removed).
    temp_pending: BTreeMap<OpId, bool>,
}

impl Durability {
    /// At a start: what an earlier life committed may not be durable yet
    /// (a process that stopped leaves its last commits in the system's
    /// buffers), so the first call to the outside makes it so.
    pub(super) fn at_start() -> Durability {
        Durability {
            unsynced: true,
            temp_durable: BTreeSet::new(),
            temp_pending: BTreeMap::new(),
        }
    }
}

/// Whether an operation's row names a temporary file the download's own
/// steps write and read.
fn names_its_temp(kind: OpKind, state: OpState) -> bool {
    kind == OpKind::Download && matches!(state, OpState::Transferring | OpState::Verified)
}

impl<S: Store> Engine<S> {
    /// Applies a batch that need not be durable yet: it will be before the
    /// next call to the outside.
    pub(super) fn apply_batch(&mut self, batch: Batch) -> EngineResult<()> {
        for w in &batch {
            match w {
                Write::PutOp(o) => {
                    self.durability
                        .temp_pending
                        .insert(o.id, names_its_temp(o.kind, o.state));
                }
                Write::DelOp(id) => {
                    self.durability.temp_pending.insert(*id, false);
                }
                _ => {}
            }
        }
        self.store.apply_unsynced(batch)?;
        self.durability.unsynced = true;
        Ok(())
    }

    /// Commits a batch of the person's or the host's choice (a call outside
    /// `step`), durable before the call returns: nothing may follow it for
    /// long.
    pub(super) fn commit_now(&mut self, batch: Batch) -> EngineResult<()> {
        self.commit(batch)?;
        self.make_durable()
    }

    /// Makes every batch applied so far durable.
    pub(super) fn make_durable(&mut self) -> EngineResult<()> {
        if !self.durability.unsynced {
            return Ok(());
        }
        self.store.sync()?;
        let d = &mut self.durability;
        d.unsynced = false;
        for (id, names) in std::mem::take(&mut d.temp_pending) {
            if names {
                d.temp_durable.insert(id);
            } else {
                d.temp_durable.remove(&id);
            }
        }
        Ok(())
    }

    /// The world, once everything committed is durable: the one way the
    /// engine reaches the disk or Hearth (the module's rule).
    pub(super) fn outside<'e, 'w>(
        &mut self,
        env: &'e mut Env<'w>,
    ) -> EngineResult<&'e mut Env<'w>> {
        self.make_durable()?;
        Ok(env)
    }

    /// The world for a download's step on its own temporary file: at once
    /// when the row that names the file is durable, else after `sync`
    /// (the module's one exception).
    pub(super) fn outside_for_temp<'e, 'w>(
        &mut self,
        env: &'e mut Env<'w>,
        op: OpId,
    ) -> EngineResult<&'e mut Env<'w>> {
        if !self.durability.temp_durable.contains(&op) {
            self.make_durable()?;
        }
        Ok(env)
    }
}
