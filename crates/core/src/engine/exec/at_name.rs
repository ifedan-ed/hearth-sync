//! What a read of a folder would hold at one name, asked without the
//! read: the one answer every look before a write gives itself
//! (docs/plans/engine-reliable.md, piece 3; docs/decisions.md,
//! 2026-12-15, "one answer to what a read holds at a name").
//!
//! A look before a write asks the disk about a name (`stat`); a read lists
//! the folder and judges the names it holds. The two disagree about one
//! name wherever the volume answers a `stat` of one spelling with the item
//! it holds under another (APFS and NTFS take case for one name), and
//! each look used to settle that for itself. E89 was a look that judged
//! the ignore rules on the name it asked for while every read judged the
//! name held, so the look turned a delete back for ever; its first fix
//! picked the held name by the file's number and took a hard link's other
//! name. Here the question has one answer, made as the reader makes it
//! (`Engine::scan_folder`), and the looks ask it.
//!
//! What this module keeps true:
//!
//! - `Engine::at_name` answers for the entry whose key is the asked
//!   name's (`names::name_key`), under the name the disk holds it by:
//!   never for another name of the same file (a hard link), and never
//!   under the spelling asked where the disk holds another.
//! - Where several entries have that key, the one answered is the one a
//!   read takes for it: `rank_among_spellings`, the order the reader
//!   sorts by, is the single statement of that rule (R4).
//! - `AtName::pictured` is true exactly for what a read gives a picture:
//!   a file or a folder under a name the ignore rules do not leave out.
//! - On a volume where case is part of the name the folder is not
//!   listed: one `stat`, as before (docs/performance.md). There the
//!   answer is for the asked spelling alone; another Unicode form of the
//!   name standing in the folder without it (two names on such a volume,
//!   one key for sync) is found by the read of the folder, not here.
//! - Nothing here changes the disk or the store.

use super::super::{Engine, EngineResult};
use crate::env::Env;
use crate::fs::{EntryKind, FsResult, Meta};
use crate::ids::NodeId;
use crate::names::{CaseRule, LocalName, LocalPath, is_engine_name, name_key};
use crate::store::Store;
use crate::view;

/// The entry a read of the folder would hold at a name's key.
pub(in crate::engine) struct AtName {
    /// The name the disk holds it by, which on a volume that takes
    /// several spellings for one name may not be the one asked.
    pub name: LocalName,
    /// The disk's reading of it.
    pub meta: Meta,
    /// Whether a read gives it a picture: a file or a folder that the
    /// ignore rules do not leave out. A symbolic link, a special file and
    /// an ignored item hold the name on the disk and are not synced.
    pub pictured: bool,
}

/// Where a name stands among the spellings of one key in one folder, as
/// the reader takes them (R4): the one already synced first, then one
/// already in NFC on the disk, then the first by bytes. The reader sorts a
/// folder's entries by this, and `Engine::at_name` chooses by it, so the
/// two cannot come to differ.
pub(in crate::engine) fn rank_among_spellings(name: &LocalName, synced: bool) -> (u8, LocalName) {
    let rank = if synced {
        0u8
    } else if name.as_str().is_some_and(unicode_normalization::is_nfc) {
        1
    } else {
        2
    };
    (rank, name.clone())
}

impl<S: Store> Engine<S> {
    /// What a read of `folder` (at `dir` on the disk) would hold at the
    /// key of the name `asked`: none when the name is free, else the
    /// entry, under the name the disk holds, and whether a read pictures
    /// it. A failure of the disk is the inner error, for the caller's own
    /// handling (a look that cannot be made decides nothing).
    ///
    /// One `stat` of the asked name; and, where the volume takes case for
    /// one name, one listing of the folder when the `stat` found
    /// something, to learn the name held. An entry gone between the two
    /// calls is a free name, as a `stat` a moment later would say.
    pub(in crate::engine) fn at_name(
        &mut self,
        env: &mut Env<'_>,
        folder: NodeId,
        dir: &LocalPath,
        asked: &LocalName,
    ) -> EngineResult<FsResult<Option<AtName>>> {
        let found = match self.outside(env)?.fs.stat(&dir.join(asked)) {
            Ok(Some(found)) => found,
            Ok(None) => return Ok(Ok(None)),
            Err(e) => return Ok(Err(e)),
        };
        let held = if self.cfg.volume.case == CaseRule::Sensitive {
            Some((asked.clone(), found))
        } else {
            let Some(key) = name_key(asked, &self.cfg.volume) else {
                // A name that is not text has no key: a read lists it as
                // refused and pictures nothing.
                return Ok(Ok(Some(AtName {
                    name: asked.clone(),
                    meta: found,
                    pictured: false,
                })));
            };
            let entries = match self.outside(env)?.fs.list_dir(dir) {
                Ok(entries) => entries,
                Err(e) => return Ok(Err(e)),
            };
            // The spelling a read ranks first is the one already synced
            // under this key, if the store pictures one.
            let synced_name = match self.store.local_child_by_key(folder, &key)? {
                Some(n) => self
                    .rec(n)?
                    .filter(|rec| rec.synced.is_some())
                    .and_then(|rec| rec.local)
                    .map(|l| l.name),
                None => None,
            };
            let mut at_key: Vec<_> = entries
                .into_iter()
                .filter(|e| name_key(&e.name, &self.cfg.volume).is_some_and(|k| k == key))
                .collect();
            at_key.sort_by_key(|e| {
                // A link or a special file is listed by the reader and
                // takes no key: a file or a folder beside it is the entry
                // of the key, so those come first.
                let takes_key = matches!(e.meta.kind, EntryKind::File | EntryKind::Folder);
                (
                    !takes_key,
                    rank_among_spellings(&e.name, synced_name.as_ref() == Some(&e.name)),
                )
            });
            at_key.into_iter().next().map(|e| (e.name, e.meta))
        };
        Ok(Ok(held.map(|(name, meta)| {
            let pictured = self.read_pictures(dir, &name, &meta);
            AtName {
                name,
                meta,
                pictured,
            }
        })))
    }

    /// Whether a read of the folder at `dir` gives the entry `name`, read
    /// as `meta`, a picture: a file or a folder, under a name the ignore
    /// rules do not leave out. One of the engine's own names is judged by
    /// no ignore rule: a look asks about one only where an item of the
    /// person's stands under it on its way between two places, which the
    /// reader follows like any other (`scan_folder`, the tied names).
    fn read_pictures(&self, dir: &LocalPath, name: &LocalName, meta: &Meta) -> bool {
        let is_folder = match meta.kind {
            EntryKind::File => false,
            EntryKind::Folder => true,
            EntryKind::Symlink(_) | EntryKind::Special => return false,
        };
        let Some(text) = name.as_str() else {
            return false;
        };
        if is_engine_name(text, dir.0.is_empty(), &self.cfg.volume) {
            return true;
        }
        let at = dir.join(name);
        !view::path_strs(&at).is_some_and(|parts| self.ignore.is_ignored(&parts, is_folder))
    }
}
