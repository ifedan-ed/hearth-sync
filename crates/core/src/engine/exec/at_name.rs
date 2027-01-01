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
//! - The folder is listed wherever the volume may answer for another
//!   spelling than the one asked (`VolumeRules::answers_for_another_spelling`:
//!   it takes case for one name, or the Unicode forms of a name, as APFS
//!   does also when formatted case-sensitive). Only where names are
//!   bytes (ext4 and its like) is there one `stat` and no listing, as
//!   before (docs/performance.md).
//! - Where two forms of a name can stand side by side (ext4, NTFS) and
//!   the asked form is absent while the other is there, the `stat` finds
//!   nothing and the answer is "free": that other form (two names on
//!   such a volume, one key for sync) is found by the read of the
//!   folder, not here.
//! - Nothing here changes the disk or the store.

use super::super::{Engine, EngineResult};
use crate::env::Env;
use crate::fs::{EntryKind, FsResult, Meta};
use crate::ids::NodeId;
use crate::names::{LocalName, LocalPath, is_engine_name, name_key};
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
    /// One `stat` of the asked name; and, where the volume may answer
    /// for another spelling, one listing of the folder when the `stat`
    /// found something, to learn the name held. An entry gone between the two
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
        let held = if self.cfg.volume.answers_for_another_spelling() {
            let Some(key) = name_key(asked, &self.cfg.volume) else {
                // A name that is not text has no key: a read lists it as
                // refused and pictures nothing.
                return Ok(Ok(Some(AtName {
                    name: asked.clone(),
                    meta: found,
                    pictured: false,
                })));
            };
            // The listing waits for every batch committed, whatever
            // step asks (`outside_for_another`): a transfer's step may
            // make its own calls ahead of batches about other items,
            // because those calls read and write nothing of them, but a
            // folder's listing reads every name in it, and a batch
            // about another item in that folder is then something the
            // call depends on (the review of E95, finding 2; I11: the
            // looks of uploads and downloads list folders since the
            // review of the looks, and did so ahead of such batches).
            let entries = match self.outside_for_another(env)?.fs.list_dir(dir) {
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
        } else {
            Some((asked.clone(), found))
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
            EntryKind::Symlink(_) | EntryKind::Special | EntryKind::Placeholder => return false,
        };
        let Some(text) = name.as_str() else {
            return false;
        };
        if is_engine_name(text, dir.0.is_empty(), &self.cfg.volume) {
            return true;
        }
        // Nor is anything below a folder that stands under one of the
        // engine's moving names (a folder parked between two places): the
        // reader does not read such a folder while it waits there, and
        // what is in it keeps the pictures it had. Judged by the ignore
        // list, which leaves the engine's names out, everything in a
        // parked folder read as gone, and the step that would move it on
        // was turned back for ever (two of the property tests' kept
        // regressions, circles of folder moves).
        if dir
            .0
            .iter()
            .any(|part| part.as_str().is_some_and(crate::names::is_moving_name))
        {
            return true;
        }
        let at = dir.join(name);
        !view::path_strs(&at).is_some_and(|parts| self.ignore.is_ignored(&parts, is_folder))
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::Engine;
    use crate::names::{CaseRule, LocalName, LocalPath, VolumeRules};
    use crate::testkit::{World, run_to_idle};

    /// The review of this module, finding 1: a volume may keep case and
    /// still compare the Unicode forms of a name as one (APFS formatted
    /// case-sensitive). A `stat` of the composed spelling is answered
    /// there with the file held decomposed, and `at_name` must say under
    /// which name it is held: by case-sensitivity alone it took the asked
    /// spelling for the held one, with no listing.
    #[test]
    fn a_case_sensitive_volume_that_folds_forms_is_asked_for_the_name_held() {
        let rules = VolumeRules {
            case: CaseRule::Sensitive,
            forms_distinct: false,
            ..VolumeRules::MACOS
        };
        assert!(rules.answers_for_another_spelling());
        assert!(!VolumeRules::LINUX.answers_for_another_spelling());
        let mut w = World::new(4411, rules);
        let mut e = Engine::new(crate::memstore::MemStore::new(), World::config(rules))
            .expect("valid settings");
        run_to_idle(&mut e, &mut w, 20_000).expect("no store failure");
        // Held composed, asked decomposed (`e` and a combining acute), as
        // a program that normalises names its own way asks.
        w.fs.write(&["caf\u{e9}.txt"], b"held composed");
        let root = e.root.expect("set up");
        let asked = LocalName("cafe\u{301}.txt".as_bytes().to_vec());
        let lists = |w: &World| w.fs.calls.iter().filter(|c| **c == "list_dir").count();
        let before = lists(&w);
        let held = e
            .at_name(&mut w.env(), root, &LocalPath::root(), &asked)
            .expect("no store failure")
            .expect("the disk answers")
            .expect("the name is held");
        assert_eq!(held.name.as_str(), Some("caf\u{e9}.txt"));
        assert!(held.pictured);
        assert_eq!(
            lists(&w),
            before + 1,
            "the folder is listed for the name held"
        );
    }
}
