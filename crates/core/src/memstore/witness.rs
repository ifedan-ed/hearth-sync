//! The test kit's check of the engine's durability boundary, from outside
//! the engine (docs/core-design.md, "The durability boundary").
//!
//! The store tells the witness what each batch wrote, every row of it
//! (the planner's dirty marks, waits and listings too, as the engine's
//! rule counts them: review 2026-11-29 delta, F2), described as the
//! outside names it: the local paths of the nodes it wrote (as they were
//! before the batch and after it), the places their bases hold on the
//! disk (the base's folder's path and its name: a node the person removed
//! holds its name by its base alone, review 2026-11-30 delta, G2), their entries
//! on Hearth, and their places there (a folder's entry and a name); a
//! download's own temporary file; or that it wrote more than single
//! items. The test kit's disk and
//! Hearth ask the witness at every call, with the paths, entries and
//! places the call names, whether it may be made now. The witness reads
//! none of the engine's own reasoning; only the store's rows.
//!
//! The rule it checks, the boundary's:
//!
//! - With nothing pending, any call.
//! - A download's step on its own temporary file whose durable row names
//!   it (`Transferring`, `Verified`), and Hearth's read for it, while no
//!   row of that download written since names another state.
//! - With batches pending: never when one of them wrote more than single
//!   items, never a call that moves or removes a folder, never a change
//!   that names nothing (a marker, an acknowledgement); otherwise only a
//!   call none of whose paths lies at or under a pending path, or is a
//!   pending base's place, that
//!   changes nothing above one (a disk call), and that names no pending
//!   entry and no pending place (a Hearth call, whose entries come with
//!   the folders above them).
//!
//! What it keeps true: `unsynced` counts the batches since the store was
//! last durable, and `pending` describes exactly what they wrote; both
//! are emptied when the store becomes durable or loses them.

use std::collections::{BTreeMap, BTreeSet};

use crate::ids::{OpId, RemoteId};
use crate::names::{LocalName, LocalPath, NameKey};

/// What a store's durability looks like from outside: held by a test
/// kit's disk and Hearth (`FakeFs::durability`, `FakeRemote::durability`).
#[derive(Clone, Debug, Default)]
pub struct DurabilityWitness(pub(super) std::sync::Arc<std::sync::Mutex<WitnessState>>);

/// A download's temporary file and the entry it reads from Hearth.
pub(super) type TempFile = (LocalPath, Option<RemoteId>);

/// What batches wrote, as the outside names it.
#[derive(Debug, Default)]
pub(super) struct Touched {
    /// More than single items (meta values, mounts, selection, listings,
    /// counts), or an operation the store does not know.
    pub(super) wide: bool,
    /// The local paths of the nodes written, as disk names: a call at or
    /// under one waits.
    pub(super) paths: BTreeSet<Vec<LocalName>>,
    /// The places their bases hold on the disk (the base's folder's path
    /// and its name): a call at exactly one waits. Only exactly, as the
    /// engine's rule counts a base's place (`durable::places_of`, a
    /// folder's node and a name); what is under a folder's old place is
    /// under whichever folder holds that place now, which the engine
    /// counts by its node (review 2026-11-30 delta, G2).
    pub(super) base_places: BTreeSet<Vec<LocalName>>,
    /// Their entries on Hearth.
    pub(super) ids: BTreeSet<RemoteId>,
    /// Their places on Hearth: the folder's entry and the name.
    pub(super) places: BTreeSet<(RemoteId, String)>,
}

impl Touched {
    /// Adds what another description holds.
    pub(super) fn extend(&mut self, other: Touched) {
        self.wide |= other.wide;
        self.paths.extend(other.paths);
        self.base_places.extend(other.base_places);
        self.ids.extend(other.ids);
        self.places.extend(other.places);
    }
}

/// The witness's view: what is durable, and what was written since.
#[derive(Debug, Default)]
pub(super) struct WitnessState {
    /// Batches applied since the store was last durable.
    pub(super) unsynced: usize,
    /// The downloads whose durable row names their temporary file: the
    /// file, and the entry they read from Hearth.
    pub(super) temps: BTreeMap<OpId, TempFile>,
    /// The operations written since the store was last durable, in order:
    /// what `temps` becomes for each once they are durable (`None`: not a
    /// download on its temporary file, or removed).
    pub(super) pending_temps: Vec<(OpId, Option<TempFile>)>,
    /// What the batches since the store was last durable wrote.
    pub(super) pending: Touched,
    /// Each entry's folder on Hearth as the device's pictures have it
    /// (the last remote row written of it). The engine's rule reads the
    /// folders above a call's entry from its pictures (`durable`'s
    /// footprint), and so does this check: an entry Hearth moved that the
    /// device has not heard of is in a folder it cannot know, and a batch
    /// about that folder is none its call depends on. Judged by Hearth's
    /// own tree, the check held an upload back for a batch about a folder
    /// the file had been moved into unheard (a shrunk case of the R1
    /// property). Forgotten at a power cut (what is left is judged by
    /// Hearth's tree, the stricter).
    pub(super) pictured_parents: BTreeMap<RemoteId, Option<RemoteId>>,
}

impl WitnessState {
    /// Everything applied is durable.
    pub(super) fn durable(&mut self) {
        self.unsynced = 0;
        self.pending = Touched::default();
        for (id, temp) in std::mem::take(&mut self.pending_temps) {
            match temp {
                Some(t) => self.temps.insert(id, t),
                None => self.temps.remove(&id),
            };
        }
    }

    /// A power cut: what was not durable is gone.
    pub(super) fn cut(&mut self) {
        self.unsynced = 0;
        self.pending = Touched::default();
        self.pending_temps.clear();
        self.pictured_parents.clear();
    }
}

/// A call to the disk, as the witness is asked about it.
pub struct DiskCall<'a> {
    /// The paths it names.
    pub paths: &'a [&'a LocalPath],
    /// The path it is on when it may be a download's step on its
    /// temporary file.
    pub temp: Option<&'a LocalPath>,
    /// It changes what is on the disk.
    pub changes: bool,
    /// It moves or removes a folder.
    pub folder: bool,
}

/// A call to Hearth, as the witness is asked about it.
pub struct HearthCall<'a> {
    /// The entries it names, each with the folders above it.
    pub ids: &'a [RemoteId],
    /// The places it writes at: a folder's entry and a name.
    pub places: &'a [(RemoteId, String)],
    /// The entry it reads when it may be a download's read.
    pub read: Option<&'a RemoteId>,
    /// It changes something on Hearth.
    pub changes: bool,
    /// It moves or removes a folder.
    pub folder: bool,
}

/// Whether `inner` is `outer` or lies under it, compared by `key` (the
/// volume's comparison of names).
fn at_or_under(
    inner: &[LocalName],
    outer: &[LocalName],
    key: &dyn Fn(&LocalName) -> Option<NameKey>,
) -> bool {
    inner.len() >= outer.len() && outer.iter().zip(inner).all(|(a, b)| key(a) == key(b))
}

impl WitnessState {
    /// Whether `path` is the temporary file of a download whose durable
    /// row names it, and no row of that download written since says
    /// otherwise (review 2026-11-29 delta, F8: the exception follows the
    /// operation, not the path alone).
    fn durable_temp(&self, found: impl Fn(&TempFile) -> bool) -> bool {
        self.temps.iter().any(|(id, t)| {
            found(t)
                && self
                    .pending_temps
                    .iter()
                    .rev()
                    .find(|(i, _)| i == id)
                    .is_none_or(|(_, now)| now.as_ref() == Some(t))
        })
    }
}

impl DurabilityWitness {
    /// The folder of an entry on Hearth as the device's pictures have it,
    /// when it has a picture of the entry (`WitnessState::pictured_parents`).
    #[must_use]
    pub fn pictured_parent(&self, id: &RemoteId) -> Option<Option<RemoteId>> {
        self.state().pictured_parents.get(id).cloned()
    }

    fn state(&self) -> std::sync::MutexGuard<'_, WitnessState> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether a disk call may be made now (the module's rule); `key` is
    /// the disk's comparison of names.
    #[must_use]
    pub fn allows_disk(
        &self,
        call: &DiskCall<'_>,
        key: &dyn Fn(&LocalName) -> Option<NameKey>,
    ) -> bool {
        let w = self.state();
        if w.unsynced == 0 || call.temp.is_some_and(|p| w.durable_temp(|(t, _)| t == p)) {
            return true;
        }
        if w.pending.wide || call.folder || (call.changes && call.paths.is_empty()) {
            return false;
        }
        !call.paths.iter().any(|p| {
            w.pending
                .paths
                .iter()
                .any(|q| at_or_under(&p.0, q, key) || (call.changes && at_or_under(q, &p.0, key)))
                || w.pending
                    .base_places
                    .iter()
                    .any(|q| q.len() == p.0.len() && at_or_under(&p.0, q, key))
        })
    }

    /// Whether a Hearth call may be made now (the module's rule).
    #[must_use]
    pub fn allows_hearth(&self, call: &HearthCall<'_>) -> bool {
        let w = self.state();
        if w.unsynced == 0
            || call
                .read
                .is_some_and(|r| w.durable_temp(|(_, x)| x.as_ref() == Some(r)))
        {
            return true;
        }
        if w.pending.wide
            || call.folder
            || (call.changes && call.ids.is_empty() && call.places.is_empty())
        {
            return false;
        }
        !call.ids.iter().any(|i| w.pending.ids.contains(i))
            && !call.places.iter().any(|p| w.pending.places.contains(p))
    }
}
