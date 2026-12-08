//! The look before the disk is changed, as a value the change requires
//! (I2; docs/decisions.md, 2026-12-06, "a look the types require").
//!
//! Every step that moves a person's item on the disk (a rename, a step
//! aside, the move to a temporary name before a removal, the exchange
//! with a download) first looks at the item and goes on only when it is
//! the one the store pictures. That rule was kept by each operation
//! calling the look itself; the two data losses of 2026-12-04 were
//! operations that looked at too little. Here the look gives a value,
//! `Looked`, and the only functions that rename a person's item or
//! exchange it take that value.
//!
//! What this module keeps true:
//!
//! - A `Looked` is made only by the looks below, each for the path it was
//!   asked about, when the item found there is the pictured one.
//! - `Fs::rename_noreplace` and `Fs::exchange` are called in the engine
//!   only here (clippy.toml forbids them elsewhere; the build fails on
//!   one). A person's item is the source of a rename, or the far side of
//!   an exchange, only through a `Looked` for its path; anything else
//!   moved is under a name the engine gave it (`move_own`).
//! - A `Looked` is used once: the function that takes it consumes it.

use super::super::{Engine, EngineResult};
use crate::env::Env;
use crate::fs::{Fs, FsError, FsResult, Meta, layout};
use crate::names::{LocalPath, is_moving_name};
use crate::store::Store;
use crate::tree::LocalRow;

/// The item at a path, looked at in this step and found to be the one
/// the store pictures.
pub(in crate::engine) struct Looked {
    /// Where it was looked at.
    path: LocalPath,
}

impl<S: Store> Engine<S> {
    /// The look at a file whose content is about to be taken from its
    /// name (replaced by a download, removed): by the metadata the scanner
    /// compares (`LocalRow::same_metadata`), so that a save since the
    /// picture sends the step back to the planner.
    pub(in crate::engine) fn looked_at_file(
        l: &LocalRow,
        path: &LocalPath,
        m: &Meta,
    ) -> Option<Looked> {
        l.same_metadata(m).then(|| Looked { path: path.clone() })
    }

    /// The look at an item about to be renamed or stepped aside
    /// (`is_the_pictured_item`): a file by its metadata, a folder by its
    /// identity.
    pub(in crate::engine) fn looked_at(
        &mut self,
        env: &mut Env<'_>,
        l: &LocalRow,
        path: &LocalPath,
        m: &Meta,
    ) -> EngineResult<Option<Looked>> {
        Ok(self
            .is_the_pictured_item(env, l, path, m)?
            .then(|| Looked { path: path.clone() }))
    }

    /// The look at an item under the middle name of the engine's own
    /// two-step rename, found there after a stop
    /// (`is_the_pictured_item_after_its_rename`).
    pub(in crate::engine) fn looked_at_after_its_rename(
        &mut self,
        env: &mut Env<'_>,
        l: &LocalRow,
        path: &LocalPath,
        m: &Meta,
    ) -> EngineResult<Option<Looked>> {
        Ok(self
            .is_the_pictured_item_after_its_rename(env, l, path, m)?
            .then(|| Looked { path: path.clone() }))
    }
}

/// Moves the looked-at item to a free name; fails `Exists` if anything is
/// there.
// The one place the engine renames a person's item (the module's rule).
#[allow(clippy::disallowed_methods)]
// Taken by value on purpose: a look is used once.
#[allow(clippy::needless_pass_by_value)]
pub(in crate::engine) fn rename_looked(
    fs: &mut dyn Fs,
    item: Looked,
    to: &LocalPath,
) -> FsResult<()> {
    fs.rename_noreplace(&item.path, to)
}

/// Exchanges the file under the engine's temporary name `own` with the
/// looked-at file, atomically: the download takes the name, and the file
/// that was there is under `own` for its examination.
// The one place the engine exchanges a person's file (the module's rule).
#[allow(clippy::disallowed_methods)]
// Taken by value on purpose: a look is used once.
#[allow(clippy::needless_pass_by_value)]
pub(in crate::engine) fn exchange_looked(
    fs: &mut dyn Fs,
    own: &LocalPath,
    item: Looked,
) -> FsResult<()> {
    if !is_own(own) {
        return Err(not_own(own));
    }
    fs.exchange(own, &item.path)
}

/// Moves what is under a name the engine gave (inside its own folder, the
/// middle name of a two-step rename, a parking name) to a free name; fails `Exists` if anything is there. No look is asked: the
/// source is never a name a person's item stands at by the person's
/// doing, and nothing is replaced. Refused for any other source.
// The one place the engine moves what it holds under its own names.
#[allow(clippy::disallowed_methods)]
pub(in crate::engine) fn move_own(
    fs: &mut dyn Fs,
    own: &LocalPath,
    to: &LocalPath,
) -> FsResult<()> {
    if !is_own(own) {
        return Err(not_own(own));
    }
    fs.rename_noreplace(own, to)
}

/// Whether a path is under a name the engine gave and moves from: below
/// its temporary folder (`.hearthsync/tmp`) or an older engine's holding
/// area (`.hearthsync/held`), or at or below a moving name
/// (`names::is_moving_name`: a temporary name beside its target, a
/// person's item the engine parked between two places, which a crash and
/// a lost database may leave for `recovered/`). Nothing else of
/// `.hearthsync` (the root marker, `recovered/`) is ever a source: the
/// review of the engine's simplification, note 8, found the whole folder
/// allowed where only these are moved from.
fn is_own(path: &LocalPath) -> bool {
    let below = |dir: &LocalPath| path.0.len() > dir.0.len() && path.0.starts_with(&dir.0);
    below(&layout::tmp_dir())
        || below(&layout::old_held_dir())
        || path
            .0
            .iter()
            .any(|n| n.as_str().is_some_and(is_moving_name))
}

/// The refusal of a move whose source is not the engine's: a fault in the
/// engine, answered as a failure of the disk so that nothing is moved.
fn not_own(path: &LocalPath) -> FsError {
    FsError::Io(format!(
        "refused: {} is not a name the engine gave, and was not looked at",
        path.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::is_own;
    use crate::names::LocalPath;

    fn p(parts: &[&str]) -> LocalPath {
        LocalPath::from_strs(parts)
    }

    /// The review of the engine's simplification, note 8: only the places
    /// the engine moves its own items from count as its own; the rest of
    /// its folder (the root marker, `recovered/`) and the person's names
    /// never do.
    #[test]
    fn note_8_only_the_places_moved_from_are_the_engines_own() {
        for own in [
            p(&[".hearthsync", "tmp", "17"]),
            p(&[".hearthsync", "held", "2026-11-27", "3", "f"]),
            p(&["d", ".op42.hearthtmp"]),
            p(&["d", ".7.moving.hearthtmp", "inside.txt"]),
        ] {
            assert!(is_own(&own), "{own:?}");
        }
        for not_own in [
            p(&[".hearthsync"]),
            p(&[".hearthsync", "tmp"]),
            p(&[".hearthsync", "root"]),
            p(&[".hearthsync", "recovered", "1-a.txt"]),
            p(&["d", "a.txt"]),
            p(&["d", "op42.hearthtmp"]),
        ] {
            assert!(!is_own(&not_own), "{not_own:?}");
        }
    }
}
