//! The disk's side: folders read and compared with the local picture, and
//! files hashed at rest (docs/sync.md 3.3, 3.4).
//!
//! A watcher's event is a hint that a folder needs looking at, never a
//! fact: the folder is listed again and compared. A full scan starts at
//! the sync root and walks everything.
//!
//! Missing, not yet confirmed. An item missing from its folder is not
//! taken as deleted at once: it is held as "missing" (`Engine::missing`),
//! keeps its local picture, and neither it nor anything below it is
//! planned, on either side, until it is confirmed gone. A watcher tells
//! the two folders of a move through a debounce, one news item per
//! folder, so the folder entered may be told after the folder left was
//! read; an item moved to a folder read later is then found there by its
//! file id (3.4 rule 3) instead of being deleted on Hearth and uploaded
//! again. An item is confirmed gone, and only then loses its picture
//! (which is what the planner turns into a delete), when either holds:
//!
//! - quiet: `Config::missing_confirm_s` have passed since it went
//!   missing, every folder hinted until now has been read (the queue is
//!   empty), and no other node's local picture holds its file id as rule
//!   3 would pair it (the store's (volume, file id) index); or
//! - a full scan, begun after it went missing, has read every folder.
//!
//! An item that a move of the engine's own in the journal took to its
//! target, and that stands there, is not confirmed gone by the quiet
//! period, nor by a full scan: the folder it entered is read, once on
//! the item's account, and the read finds it (`moved_to_by_the_journal`,
//! `held_at_its_moves_target`). While that folder cannot be read (the
//! disk refuses its listing, or it stands under one of the engine's
//! moving names, which a read skips) the item stays held and nothing is
//! queued: the folder is read again by the slow timer of unread folders,
//! or when it leaves the moving name, and the engine rests meanwhile.
//! After a read of that folder that was made and did not take the item,
//! the read's answer stands and the two rules above decide as ever.
//!
//! When the index shows such a node (a pairing that the reads missed),
//! the quiet rule does not decide: a full scan is queued and decides. The
//! same for every missing item under a host with a real watcher
//! (`Event::OnlyAFullScanConfirms`): the folder the item entered may not
//! be watched, or its hint may be late. Confirmed by the clock, such a
//! move was a delete on Hearth and a new entry hours later. Such scans
//! keep `Config::confirm_scan_gap_s` between them. Nor does the scan's end
//! confirm at once there: an item moved again while the scan walked, from
//! a folder it had yet to read into one it had read, is in no folder it
//! saw. The item is held one more quiet period, in which the hints of that
//! second move come and are read (`Missing::scanned_ns`); and where the
//! index shows its file id at another node, one more scan is made, once
//! (`Missing::asked_again`; once, because a second name of the same file,
//! a hard link, shows there for good).
//!
//! Neither rule confirms anything while a folder could not be read
//! (`Engine::unread`): the item may stand in that very folder, and a scan
//! that could not list it has not read every folder. The unread folders
//! are read once more on the item's account, and while one still cannot
//! be, the item is held, listed with the folder that is in the way
//! (`hold_missing`). A delete that waits for a folder's rights is worth
//! less than one that is wrong.
//! A folder that can never be read would hold every delete for good: the
//! person ends that by leaving it out of sync (`left_out`), and
//! `lost+found` at the root is ignored from the start (`ignore`).
//!
//! Nor is an item confirmed gone that stands where nothing syncs: under a
//! name that is listed by its path alone (not valid UTF-8, or a second
//! spelling of a name taken here) or anywhere below such a folder. No
//! read of a known folder finds it there, and its delete would take the
//! entry from Hearth with nothing sent up in its place. It is looked for
//! there by its identity, held and listed (`where_nothing_syncs`; ruled
//! 2026-12-22). An ignored name is another matter: moved to one, the item
//! left sync (R21).
//!
//! Nor is an item that another program turned into a placeholder where it
//! stands (`EntryKind::Placeholder`: a cloud drive that keeps the folder,
//! Windows' data deduplication), nor what is below such a folder: the
//! person deleted nothing. It is held and listed (`behind_a_placeholder`)
//! until a read finds an ordinary item there, or nothing at all; one
//! moved as well, also over another synced item, is found by its identity,
//! as above. The same where a symbolic link, a special file or a mounted
//! disk stands in the item's place (the person moved a large folder to
//! another disk and left a link), but for what Hearth has deleted
//! meanwhile: there is nothing left to hold.
//!
//! A folder that the engine has under one of its moving names (`parked`),
//! on its way between two places, is not read by a scan either, and is
//! looked through in the same way. It does not hold up the rest as an
//! unread folder does: it may itself wait for a missing item, the one that
//! has the name it is to take, and the two would wait for each other for
//! good. And no scan is begun to confirm an item gone while such a folder
//! is about to go on (`a_folder_is_about_to_move`): it would have to look
//! through what a moment later it could read.
//!
//! A hold voids the proof a full scan had given (`Missing::held`). The
//! scan missed the item because it stood, or may have stood, where the scan
//! could not see; when it is there no more, it may be anywhere, and only
//! a full scan begun after that says it is gone (the third reading's G1:
//! taken out of the badly named folder as its listing asks, and before the
//! hint of the folder it went to, it was deleted on Hearth). For the same
//! reason what stands where nothing syncs is looked for at a full scan's
//! end already, not first when the item falls due.
//!
//! What is held costs nothing while nothing changes: the settle notes
//! that it rests, and until when (`Engine::missing_rest`), and looks at
//! the items again only after a read, a new missing item, or that time.
//! Whichever way an item stops being missing (found, moved, confirmed
//! gone), it is marked dirty, which wakes what the planner left waiting
//! for it, the item itself included (E38).
//! "Missing" lasts only until a read finds the node again: a node that
//! any later read matches, by whichever rule below, is no longer missing
//! (and is marked dirty, which wakes what waited for it), so a folder
//! deleted and made again before the settle keeps its node and what was
//! read inside it.
//!
//! An item whose name another took is missing like any other: `x` moved
//! away and `y` renamed to its name, or `x` replaced by an item of the
//! other kind. The read that finds the name taken may come before the
//! folder `x` entered is read, so `x` keeps its picture, under a key no
//! name can have (`displaced_key`), and is held as missing (`displace`).
//! What took its name waits on Hearth's side for `x` to be found or
//! confirmed gone (`Planner::check_remote_target`): until then nobody
//! knows whether the name is freed there by a move or by a delete.
//!
//! What a hint's sender may rely on: the folder it names is read, also
//! when the tree does not yet know that path (the folder was just made,
//! renamed or moved: the deepest known folder on the path is read and
//! what is new or moved there is read with everything below it, see
//! `hint_folder`). A folder below it that was there before and is not
//! told is not read: a sender tells every folder in which something
//! changed, within `Config::missing_confirm_s` of the change.
//!
//! No read loses its work (E21). A read or a hash that meets a missing
//! root pauses the engine (I6) and stays queued, not counted as a try; the
//! start after `resume` scans everything, so nothing hinted while the root
//! was away waits for a watcher event. A folder the disk refuses to list
//! for another reason is listed and kept (`Engine::unread`), and read
//! again on the slow timer or a hint, its own or its parent folder's
//! (E60: a right given back is a change the disk reports in the parent),
//! until a read succeeds, which takes the listing away. A file the system refuses the engine reading is
//! listed at once and read again the same way (E22); its picture keeps no
//! hash meanwhile, and a picture with no hash is never planned as clean:
//! a pass that meets one makes sure its read is queued or listed.
//!
//! A folder is never known by its file number alone: a volume gives a
//! freed number to the next new item, so a folder deleted and made again
//! can hold the number it had. Wherever a read recognises a folder (at its
//! own place, `folder_known_here`; at a new place, `same_folder`; in the
//! store's index, `held_elsewhere`) its identity is the number and the
//! birth time, and, where a reading has no birth time, the one rule of
//! docs/core-design.md, "A folder's identity".
//!
//! Matching, in the plan's order: same folder and name key is the same
//! node, whatever its file id (rule 1 and 2: editors save by rename; but a
//! synced mount's folder, which is itself only by identity, E70); a
//! known file id elsewhere whose old place is empty, with equal size and
//! mtime for a file, and for a folder the birth time it was known by (or,
//! where either reading has none, a known child still inside: E36), is a
//! move (rule 3); anything else is new, and a node not found is deleted
//! (4).
//!
//! The engine's own rename is never judged as the person's act: a folder
//! found at the target of a move on the disk that is in the journal (or
//! of a step aside begun), under the moved folder's number, is that
//! folder where the readings
//! cannot prove identity (`moved_here_by_the_journal`, E90). The row was
//! durable before the rename, so it is the witness a read lacks after a
//! stop or a failed call between the rename and its record.
//!
//! The engine's moving names (`names::is_moving_name`: R15's parking name,
//! a two-step rename's middle name) hold a person's item on its way. A
//! read never leaves such an entry to the ignore list while a node's
//! local picture or a journalled move on the disk names it: it is matched
//! like any entry. A folder under one is not read inside until it arrives.
//! One that nothing names is queued for `.hearthsync/recovered/`
//! (`Engine::stray_moving`).
//!
//! What is listed by its path inside a folder (an item with no node: a
//! name that is not UTF-8, a link, a second spelling) follows the folder
//! when a read finds the folder moved by the person, in the batch that
//! records the move, as it follows a folder the engine moves (E53; review
//! 2026-11-30 delta, G12). Where one read finds several folders moved that
//! cover one listing, it follows the deepest of them. And whatever left a
//! listing behind, a folder read drops every listing below a name the
//! folder no longer holds as a folder. So nothing stays listed where
//! nothing is (I10; review 2026-12-01 delta, H1). A second spelling
//! listed `name_clash` waits only while another item holds its name: the
//! person's move or removal of the holder is a change of the folder, read
//! as any; the engine's own (following Hearth) has the folder read again
//! when it completes (`op_done`, seed 21773), so the spelling is decided
//! afresh and goes up once the name is free.

use std::collections::{BTreeMap, BTreeSet};

use super::{Engine, EngineResult, PauseReason, secs};
use crate::env::Env;
use crate::fs::{DirEntry, EntryKind, FsError, Meta};
use crate::ids::{Kind, MountId, NodeId};
use crate::names::{LocalName, LocalPath, VolumeRules, is_engine_name, name_key};
use crate::store::{Store, Write};
use crate::tree::{LocalRow, MountRow, ProblemKind, Subject};
use crate::view;

/// How the listing of a folder the disk refused to list begins: written
/// by the read that was refused, and known again by the read that
/// succeeds, across a start.
const UNREADABLE_FOLDER: &str = "this folder cannot be read";

/// How the listing of an item begins that is gone from its folder and not
/// confirmed gone because a folder cannot be read (`hold_missing`). Known
/// again by it when the hold ends, and at a start, whose own scan decides
/// afresh.
const HELD_MISSING: &str = "not deleted on Hearth";

/// The same of an item Hearth has deleted meanwhile: the device takes that
/// (R55), once it knows where the item is.
const HELD_FROM_REMOVAL: &str = "deleted on Hearth, not yet removed here";

/// The same of a new item that became a placeholder before it was sent.
const HELD_UNSENT: &str = "not sent to Hearth";

/// Whether a listing's words are those of an item held as missing.
pub(super) fn is_hold(reason: &str) -> bool {
    [HELD_MISSING, HELD_FROM_REMOVAL, HELD_UNSENT]
        .iter()
        .any(|held| reason.starts_with(held))
}

/// The listing of a placeholder at a name no synced item has.
const PLACEHOLDER: &str = "another program, or another folder, holds what is in this item";

/// Whether a listing by path alone is of an item that never syncs there, so
/// that no read of a known folder goes below it: because of its name, or
/// because it is a placeholder.
fn never_syncs(p: &crate::tree::ProblemRow) -> bool {
    matches!(
        p.kind,
        ProblemKind::NameRefused | ProblemKind::NameClash | ProblemKind::ReadOnly
    ) || (p.kind == ProblemKind::Special && p.reason.starts_with(PLACEHOLDER))
}

/// The key of an item whose name another item took while it is missing
/// (`Engine::displace`): no name has it (a name never holds NUL), and it
/// differs from the key rows are parked under while a folder's keys are
/// exchanged, which a start's rebuild gives their names back.
fn displaced_key(n: NodeId) -> crate::names::NameKey {
    crate::names::NameKey(format!("\u{0}gone{}", n.0))
}

/// Whether a key is one of `displaced_key`.
pub(super) fn is_displaced_key(key: &crate::names::NameKey) -> bool {
    key.0.starts_with("\u{0}gone")
}

/// How many items one look where nothing syncs goes through
/// (`where_nothing_syncs`): a step of the engine is not to last for
/// minutes. With more there, nothing is known, and the items are held.
const MOST_LOOKED_THROUGH: usize = 200_000;

/// The least time between two such looks; four times what the last one
/// took where that is longer.
const BETWEEN_LOOKS_S: u64 = 5;

/// What stands at a missing item's name that never syncs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InItsPlace {
    /// The item itself, as a placeholder (`EntryKind::Placeholder`).
    Placeholder,
    /// A symbolic link.
    Link,
    /// A special file, or a disk mounted there.
    Special,
}

/// An item a read found gone from its folder, not yet confirmed gone.
// Each bool is a fact of its own about the item.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Missing {
    /// When a read first found it gone (on the engine's timeline, which
    /// no setting of the clock moves: `timeline`).
    pub(super) since_ns: i64,
    /// `Engine::full_scans_begun` at that moment: a full scan with a
    /// higher number began after it went missing.
    pub(super) scans_begun: u64,
    /// Whether the folder its own move in the journal took it into has
    /// been queued for a read on this item's account
    /// (`held_at_its_moves_target`): once per note, so that a read which
    /// cannot be made, or does not find the item, is never asked for
    /// again at every settle.
    pub(super) entered_read: bool,
    /// Whether the folders that could not be read have been queued for
    /// another read on this item's account (`hold_missing`): once per
    /// note, then their own timers and hints go on.
    pub(super) unread_tried: bool,
    /// When the first full scan that began after it went missing, and read
    /// every folder, ended without finding it.
    pub(super) scanned_ns: Option<i64>,
    /// Whether another scan has been asked for because the index showed
    /// its file id at another node after the first (`settle_missing`).
    pub(super) asked_again: bool,
    /// Whether it is, or was at its last look, held: it may stand where
    /// the scans cannot see. What a scan said of it until then proves
    /// nothing once the hold ends.
    pub(super) held: bool,
    /// Whether only a full scan confirms it, whatever the host: a hold of
    /// it has ended.
    pub(super) must_scan: bool,
    /// What stood at its name at the last read of its folder that never
    /// syncs: it is not taken for gone, and is held.
    pub(super) in_its_place: Option<InItsPlace>,
}

/// The settle of the missing items found nothing to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct MissingRest {
    /// Until then (the next time one of them falls due).
    pub(super) until_ns: i64,
    /// Every one of them is held and listed.
    pub(super) all_held: bool,
}

/// Where a missing item was found that no read of a known folder finds.
struct Unplaced {
    /// The items found, each with its place and whether it is a
    /// placeholder there.
    found: BTreeMap<NodeId, (LocalPath, bool)>,
    /// A place there that could not be looked through, and why: any item
    /// may be in it.
    closed: Option<(LocalPath, &'static str)>,
}

/// What `held_at_its_moves_target` says of an item read missing.
enum HeldAtTarget {
    /// Not held: the rules of the quiet period and the full scan decide.
    No,
    /// Held, and this folder, which it entered, is to be read now.
    ReadNow(NodeId),
    /// Held with nothing to do: the folder it entered is read by another
    /// timer's turn (listed as not readable) or when it leaves the
    /// engine's moving name.
    Waiting,
}

impl<S: Store> Engine<S> {
    /// Queues a scan of everything.
    pub(super) fn queue_full_scan(&mut self) {
        match self.root {
            Some(r) => {
                self.scan_queue.insert(r, true);
            }
            None => self.full_scan_wanted = true,
        }
    }

    /// Queues the folder a watcher named (or its nearest known ancestor).
    ///
    /// A hint is never lost because the tree is behind the disk. Where the
    /// path cannot be followed to its end, the deepest folder the tree
    /// does know on it is read, and that read finds the first unknown
    /// name either as a new item or as a known folder at a new place; both
    /// are then read with everything below them (`scan_folder`), which
    /// covers the place the hint was about.
    ///
    /// A hint told under a path the engine's own rename of a folder has
    /// since changed is read there too, and where that folder is now
    /// (`moved`): the place named, because the person may have made
    /// something new at it.
    pub(super) fn hint_folder(&mut self, path: &LocalPath) {
        self.hint_at(path);
        for now in self.places_now_of_a_hint(path) {
            self.hint_at(&now);
        }
    }

    /// Queues the folder at `path`, or the nearest folder the tree knows
    /// above it (`hint_folder`).
    fn hint_at(&mut self, path: &LocalPath) {
        let Some(root) = self.root else {
            self.full_scan_wanted = true;
            return;
        };
        let mut cur = root;
        for name in &path.0 {
            let Some(key) = name_key(name, &self.cfg.volume) else {
                break;
            };
            match self.store.local_child_by_key(cur, &key) {
                Ok(Some(n)) => cur = n,
                _ => break,
            }
        }
        match self.store.node(cur) {
            Ok(Some(rec)) if rec.local.as_ref().is_some_and(|l| l.kind == Kind::Folder) => {
                self.scan_queue.entry(cur).or_insert(false);
            }
            Ok(Some(rec)) => {
                // A file: read the folder that holds it.
                if let Some(p) = rec.local.and_then(|l| l.parent) {
                    self.scan_queue.entry(p).or_insert(false);
                }
            }
            _ => {
                self.scan_queue.entry(root).or_insert(false);
            }
        }
    }

    /// One unit of disk work: a folder read, a file hashed, or the missing
    /// items settled. False when there is none.
    pub(super) fn scan_work(&mut self, env: &mut Env<'_>) -> EngineResult<bool> {
        if self.full_scan_wanted
            && let Some(r) = self.root
        {
            self.full_scan_wanted = false;
            self.scan_queue.insert(r, true);
        }
        if let Some((&n, &recursive)) = self.scan_queue.iter().next() {
            self.scan_queue.remove(&n);
            if recursive && Some(n) == self.root {
                // A read of the root with everything below it: a full
                // scan begins. Every folder it reaches is queued by it, so
                // it has read every folder when the queue is next empty.
                self.full_scans_begun += 1;
                self.full_scan_running = Some(self.full_scans_begun);
                self.full_scan_took_ns = 0;
            }
            let began = self.timeline.now(env.clock);
            self.scan_folder(env, n, recursive)?;
            let took = self.timeline.now(env.clock).saturating_sub(began);
            self.full_scan_took_ns = self.full_scan_took_ns.saturating_add(took.max(0));
            return Ok(true);
        }
        if let Some(k) = self.full_scan_running.take() {
            // A scan that left a folder unread has not read every folder:
            // it confirms nothing gone.
            let now = self.timeline.now(env.clock);
            if !self.some_folder_is_unread()? {
                self.full_scans_done = k;
                for m in self.missing.values_mut().filter(|m| m.scans_begun < k) {
                    m.scanned_ns.get_or_insert(now);
                }
                self.hold_what_the_scan_could_not_see(env)?;
            }
            self.missing_rest = None;
            if std::mem::take(&mut self.confirming_scan) {
                // On a tree whose walk takes minutes, a minute between
                // two would have the device walk most of the time. Only
                // the reads count, and never more than an hour comes of
                // them: a computer asleep in the middle of a walk had its
                // deletes wait four times as long as it slept.
                let walked = self.full_scan_took_ns.saturating_mul(4);
                let gap = secs(self.cfg.confirm_scan_gap_s).max(walked.min(secs(3600)));
                self.next_confirm_scan_ns = Some(now.saturating_add(gap));
            }
            self.forget_moves_read_by_a_full_scan(k);
        }
        if let Some(&n) = self.hash_queue.iter().next() {
            self.hash_queue.remove(&n);
            // The looks and the read of this one file go ahead of other
            // files' pending rows (`durable`'s rule): else every file of
            // a first scan waits for a flush of the hash before it.
            self.begin_read(n);
            let hashed = self.hash_file(env, n);
            self.end_read();
            hashed?;
            return Ok(true);
        }
        self.settle_missing(env)
    }

    /// When the next missing item can be settled, for the host's timer
    /// (`Idle { wake_at }`): its quiet period ends, and, where only a scan
    /// confirms, the next one may begin, or the quiet period after the one
    /// that missed it ends. Of the times still ahead: one
    /// that passed belongs to an item held (`hold_missing`), and must not
    /// hide the time of one that is not.
    pub(super) fn next_missing_confirm_ns(&self, now: i64) -> Option<i64> {
        let scan = self
            .next_confirm_scan_ns
            .filter(|_| self.only_scans_confirm)
            .unwrap_or(i64::MIN);
        let quiet = secs(self.cfg.missing_confirm_s);
        self.missing
            .values()
            .map(|m| match m.scanned_ns {
                Some(ended) if self.only_scans_confirm => ended.saturating_add(quiet),
                _ => m.since_ns.saturating_add(quiet).max(scan),
            })
            .filter(|t| *t > now)
            .min()
    }

    /// Whether a folder pictured on the disk could not be read and still
    /// waits to be, or is queued to be read. A note of
    /// one whose picture has gone since says nothing any more, and ends
    /// here: nothing would read it again. So does that of one the person
    /// has left out of sync, with its listing.
    fn some_folder_is_unread(&mut self) -> EngineResult<bool> {
        let mut over = Vec::new();
        for &dir in self.unread.keys() {
            if self.store.node(dir)?.is_none_or(|r| r.local.is_none()) || self.left_out(dir)? {
                over.push(dir);
            }
        }
        let mut batch = Vec::new();
        for dir in over {
            self.unread.remove(&dir);
            self.end_unreadable_listing(dir, &mut batch)?;
        }
        self.commit(batch)?;
        for dir in self.parked.clone() {
            let name = self
                .store
                .node(dir)?
                .and_then(|r| r.local)
                .map(|l| l.name.as_str().is_some_and(crate::names::is_moving_name));
            if name != Some(true) {
                // Gone, or at a name of its own again: read there, if the
                // step that brought it there has not asked for it already.
                self.parked.remove(&dir);
                if name.is_some() {
                    self.scan_queue.entry(dir).or_insert(true);
                }
            }
        }
        Ok(!self.unread.is_empty() || !self.scan_queue.is_empty())
    }

    /// Whether the person has left this folder, or one above it, out of
    /// sync: what cannot be read in it says nothing about the rest.
    fn left_out(&self, dir: NodeId) -> EngineResult<bool> {
        let unselected: BTreeSet<NodeId> = self.store.unselected()?.into_iter().collect();
        if unselected.is_empty() {
            return Ok(false);
        }
        let Some(rec) = self.store.node(dir)? else {
            return Ok(false);
        };
        let how = view::exclusion(&self.store, &unselected, &rec)?;
        Ok(how == view::Exclusion::Unselected)
    }

    /// Ends the listing "this folder cannot be read" of `dir`, if that is
    /// what it is listed for; the folder is decided again.
    fn end_unreadable_listing(&self, dir: NodeId, batch: &mut Vec<Write>) -> EngineResult<()> {
        if self
            .store
            .problem(&Subject::Node(dir))?
            .is_some_and(|p| p.reason.starts_with(UNREADABLE_FOLDER))
        {
            batch.push(Write::DelProblem(Subject::Node(dir)));
            batch.push(Write::MarkDirty(dir));
        }
        Ok(())
    }

    /// Whether `n` is a folder listed "this folder cannot be read" whose
    /// read is still refused. The planner sees nothing to do for it and
    /// calls it clean, which is no word on the disk's refusal: only a read
    /// that succeeds ends the listing, or the folder's going (`missing`),
    /// or its being left out of sync. Without this, whichever came last at
    /// rest, the read or the plan, decided whether the person was told
    /// that nothing in the folder syncs (E140, opencloud desktop 1375;
    /// I10).
    pub(super) fn stays_unreadable(&self, n: NodeId) -> EngineResult<bool> {
        Ok(self.unread.contains_key(&n)
            && !self.missing.contains_key(&n)
            && self
                .store
                .problem(&Subject::Node(n))?
                .is_some_and(|p| p.reason.starts_with(UNREADABLE_FOLDER))
            && self.store.node(n)?.is_some_and(|r| r.local.is_some())
            && !self.left_out(n)?)
    }

    /// Whether every missing item is held and listed so: nothing about
    /// them changes until a read, so the engine rests as if none were
    /// missing. Known from the settle of this very step.
    pub(super) fn missing_is_held(&self) -> bool {
        self.missing_rest.is_some_and(|r| r.all_held)
    }

    /// The settle found nothing to do now: noted, so that held items are
    /// not looked at again at every step. For an item held where nothing
    /// syncs, the look reads those folders on the disk.
    fn missing_rests(&mut self, now: i64) -> EngineResult<()> {
        let mut all_held = !self.missing.is_empty();
        for n in self.missing.keys() {
            if !self.is_listed(*n)? {
                all_held = false;
                break;
            }
        }
        self.missing_rest = Some(MissingRest {
            until_ns: self.next_missing_confirm_ns(now).unwrap_or(i64::MAX),
            all_held,
        });
        Ok(())
    }

    /// The items due to be settled, while a folder cannot be read: none is
    /// confirmed gone. The unread folders are read once more first (the
    /// refusal may have passed: too many open files, an error of the
    /// disk); then each item is listed with the folder in the way, unless
    /// it is listed for a reason of its own. True when something was
    /// queued or listed.
    fn hold_missing(&mut self, due: &[NodeId], now: i64) -> EngineResult<bool> {
        if !self.scan_queue.is_empty() {
            return Ok(true);
        }
        let mut again = false;
        for n in due {
            if let Some(m) = self.missing.get_mut(n) {
                again |= !std::mem::replace(&mut m.unread_tried, true);
            }
        }
        // Whatever a scan said of them, it was not of that folder.
        self.mark_held(due);
        if again && !self.unread.is_empty() {
            for (&dir, &recursive) in &self.unread {
                self.scan_queue
                    .entry(dir)
                    .and_modify(|r| *r |= recursive)
                    .or_insert(recursive);
            }
            return Ok(true);
        }
        let Some(&dir) = self.unread.keys().next() else {
            return Ok(false);
        };
        let at = view::local_path(&self.store, dir)?.map_or_default(|p| p.display());
        let why = format!(
            "it may be in {at:?}, which cannot be read. Give this device the right to read that \
             folder. Leaving the folder out of sync ends the wait too, but if the item is in it, \
             it is then deleted on Hearth"
        );
        self.list_held(due.iter().map(|n| (*n, why.clone())), now)
    }

    /// Lists items held as missing, each with what is in the way; one held
    /// for something else before gets the new words, one listed for a
    /// reason of its own keeps that. True when a listing was written.
    ///
    /// The path of an item whose name another took is that other's: its
    /// words say so. Who waits for a listed item is planned again, and is
    /// listed too where it stands at the held name
    /// (`Planner::check_remote_target`).
    fn list_held(
        &mut self,
        held: impl IntoIterator<Item = (NodeId, String)>,
        now: i64,
    ) -> EngineResult<bool> {
        let mut batch = Vec::new();
        for (n, in_the_way) in held {
            let Some(rec) = self.store.node(n)? else {
                continue;
            };
            let taken = rec.local.is_some_and(|l| is_displaced_key(&l.key));
            let in_its_place = self.missing.get(&n).and_then(|m| m.in_its_place);
            let held = if rec.remote.is_some() {
                HELD_MISSING
            } else if in_its_place.is_some() && rec.synced.is_none() {
                HELD_UNSENT
            } else {
                HELD_FROM_REMOVAL
            };
            let what = if taken {
                "another item has its name here now, and it was not found elsewhere"
            } else {
                "it is not in its folder"
            };
            let why = match in_its_place {
                Some(InItsPlace::Placeholder) => format!(
                    "{held}: {in_the_way}. It syncs again once it is an ordinary item on this \
                     computer. Do not put the Hearth folder inside OneDrive or another sync \
                     program's folder"
                ),
                Some(InItsPlace::Special) if rec.remote.is_none() && rec.synced.is_some() => {
                    format!("{held}: {in_the_way}")
                }
                Some(InItsPlace::Link | InItsPlace::Special) => format!(
                    "{held}: {in_the_way}. It syncs again once the item is back at its name. With \
                     nothing at that name it is deleted on Hearth"
                ),
                None => format!("{held}: {what}; {in_the_way}"),
            };
            let stands = self
                .store
                .problem(&Subject::Node(n))?
                .is_some_and(|p| p.reason == why || !is_hold(&p.reason));
            if !stands {
                batch.push(self.problem_write(Subject::Node(n), ProblemKind::Denied, why, now)?);
                for w in self.store.waiters_on(n)? {
                    batch.push(Write::MarkDirty(w));
                }
            }
        }
        let listed = !batch.is_empty();
        self.commit(batch)?;
        Ok(listed)
    }

    /// Notes that these items are held (`Missing::held`).
    fn mark_held(&mut self, held: &[NodeId]) {
        for n in held {
            if let Some(m) = self.missing.get_mut(n) {
                m.held = true;
            }
        }
    }

    /// Whether there is a place on the device that no scan reads and that is
    /// looked through instead: one listed by its path alone, for a name that
    /// does not sync, a folder under a moving name, or a placeholder at a
    /// synced item's name.
    fn something_is_not_scanned(&self) -> EngineResult<bool> {
        let listed = self.store.path_problems()?;
        Ok(!self.parked.is_empty()
            || self
                .missing
                .values()
                .any(|m| m.in_its_place == Some(InItsPlace::Placeholder))
            || listed.iter().any(never_syncs))
    }

    /// Whether a folder the engine is moving is to go on at the next steps:
    /// a move on the disk can run now that was begun already, or any while
    /// a folder stands under a moving name (the moves of one swap free the
    /// way for each other). Asked of `ready_ops`, which leaves out what is
    /// held: a move in or into a missing folder waits for the very scan
    /// that would wait for it here (the review of the soak's engine, S1:
    /// every delete then waited for the next rescan, hours later).
    fn a_folder_is_about_to_move(&self, now: i64) -> EngineResult<bool> {
        let some_parked = !self.parked.is_empty();
        Ok(self.ready_ops(now)?.iter().any(|o| {
            o.kind == crate::tree::OpKind::MoveLocal
                && (some_parked || o.state != crate::tree::OpState::Planned)
        }))
    }

    /// At a full scan's end: the missing items it did not find because they
    /// stand where nothing syncs are held from now. Looked for only when
    /// they fall due, one that the person takes out of there in between
    /// would still have the scan's word that it is gone.
    fn hold_what_the_scan_could_not_see(&mut self, env: &mut Env<'_>) -> EngineResult<()> {
        if self.missing.is_empty() || !self.something_is_not_scanned()? {
            return Ok(());
        }
        let all: Vec<NodeId> = self.missing.keys().copied().collect();
        let there = self.where_nothing_syncs(env, &all)?;
        let held: Vec<NodeId> = if there.closed.is_some() {
            all
        } else {
            there.found.into_keys().collect()
        };
        self.mark_held(&held);
        Ok(())
    }

    /// The items among `gone` whose hold has just ended: what a scan said
    /// of them is forgotten, and a full scan begun from now on decides
    /// (`Missing::held`). Taken from `gone`; true when there was one.
    fn start_again_after_a_hold(&mut self, gone: &mut Vec<NodeId>, now: i64) -> EngineResult<bool> {
        let begun = self.full_scans_begun;
        let mut batch = Vec::new();
        let mut any = false;
        let mut left = Vec::new();
        for n in gone.drain(..) {
            match self.missing.get_mut(&n) {
                Some(m) if m.held => {
                    m.held = false;
                    m.must_scan = true;
                    m.since_ns = now;
                    m.scans_begun = begun;
                    m.scanned_ns = None;
                    m.asked_again = false;
                    any = true;
                    self.end_hold(n, &mut batch)?;
                }
                _ => left.push(n),
            }
        }
        *gone = left;
        self.commit(batch)?;
        Ok(any)
    }

    /// Looks for the missing items `wanted` where no read of a known folder
    /// looks: at the names listed by their path alone (not valid UTF-8, a
    /// second spelling of a name here) and everywhere below such a folder,
    /// below the folders under a moving name (`parked`), and at the names
    /// where a placeholder stands: it may be another item, moved over the
    /// one of that name. What stood in a folder found as a placeholder is
    /// in it still. By identity: the number, and the birth time where both
    /// readings have one. Without birth times a number given again holds
    /// the item for nothing until that other item goes; the opposite
    /// mistake would take a file from Hearth. A place with more than
    /// `MOST_LOOKED_THROUGH` items is one that cannot be read.
    fn where_nothing_syncs(
        &mut self,
        env: &mut Env<'_>,
        wanted: &[NodeId],
    ) -> EngineResult<Unplaced> {
        let mut out = Unplaced {
            found: BTreeMap::new(),
            closed: None,
        };
        let mut tops: Vec<LocalPath> = self
            .store
            .path_problems()?
            .into_iter()
            .filter(never_syncs)
            .filter_map(|p| match p.subject {
                Subject::Path(at) => Some(at),
                Subject::Node(_) => None,
            })
            .collect();
        for &dir in &self.parked {
            tops.extend(view::local_path(&self.store, dir)?);
        }
        for (&n, m) in &self.missing {
            if m.in_its_place == Some(InItsPlace::Placeholder) {
                tops.extend(view::local_path(&self.store, n)?);
            }
        }
        if tops.is_empty() || wanted.is_empty() {
            return Ok(out);
        }
        // The items, and the folders they stood in.
        let mut by_id: BTreeMap<crate::ids::FileId, Vec<LocalRow>> = BTreeMap::new();
        let mut asked = BTreeSet::new();
        for n in wanted {
            let mut cur = Some(*n);
            while let Some(c) = cur.filter(|c| asked.insert(*c)) {
                let Some(l) = self.store.node(c)?.and_then(|r| r.local) else {
                    break;
                };
                cur = l.parent;
                by_id.entry(l.file_id).or_default().push(l);
            }
        }
        // Each place with the one of `tops` it is in.
        let mut todo: Vec<(LocalPath, usize)> = tops.iter().cloned().zip(0..).collect();
        let mut looked_at = 0;
        while let Some((at, top)) = todo.pop() {
            looked_at += 1;
            if looked_at > MOST_LOOKED_THROUGH {
                let why = "holds more than can be looked through; giving it a name that syncs \
                           ends the wait";
                out.closed = Some((tops.swap_remove(top), why));
                break;
            }
            let fs = &mut self.outside(env)?.fs;
            let meta = match fs.stat(&at) {
                Ok(Some(meta)) => meta,
                Ok(None) | Err(FsError::NotFound | FsError::NotAFolder) => continue,
                Err(_) => {
                    out.closed = Some((at, "cannot be read"));
                    continue;
                }
            };
            let kind = match meta.kind {
                EntryKind::File => Some(Kind::File),
                EntryKind::Folder => Some(Kind::Folder),
                // A file or a folder before: it does not say which.
                EntryKind::Placeholder => None,
                EntryKind::Symlink(_) | EntryKind::Special => continue,
            };
            for l in by_id.get(&meta.file_id).into_iter().flatten() {
                let same = kind.is_none_or(|k| l.kind == k)
                    && match (l.birth_ns, meta.birth_ns) {
                        (Some(known), Some(found)) => same_birth(known, found),
                        _ => true,
                    };
                if same {
                    out.found.insert(l.node, (at.clone(), kind.is_none()));
                }
            }
            if kind == Some(Kind::Folder) {
                match fs.list_dir(&at) {
                    Ok(inside) => todo.extend(inside.iter().map(|e| (at.join(&e.name), top))),
                    Err(FsError::NotFound | FsError::NotAFolder) => {}
                    Err(_) => out.closed = Some((at, "cannot be read")),
                }
            }
        }
        self.add_what_stood_in(&mut out.found, wanted)?;
        Ok(out)
    }

    /// Adds to `found` the items of `wanted` that stood in a folder found as
    /// a placeholder: they are in it, out of sight.
    fn add_what_stood_in(
        &self,
        found: &mut BTreeMap<NodeId, (LocalPath, bool)>,
        wanted: &[NodeId],
    ) -> EngineResult<()> {
        for n in wanted {
            let mut names = Vec::new();
            let mut cur = *n;
            // No tree is deeper than its nodes; the bound only ends a walk
            // through pictures that are not a tree.
            while names.len() < 10_000
                && !found.contains_key(n)
                && let Some(l) = self.store.node(cur)?.and_then(|r| r.local)
                && let Some(parent) = l.parent
            {
                names.push(l.name);
                if let Some((top, true)) = found.get(&parent) {
                    let at = names.iter().rev().fold(top.clone(), |at, x| at.join(x));
                    found.insert(*n, (at, true));
                }
                cur = parent;
            }
        }
        Ok(())
    }

    /// Ends the listing of an item held as missing (`hold_missing`), if
    /// that is what it is listed for.
    pub(super) fn end_hold(&self, n: NodeId, batch: &mut Vec<Write>) -> EngineResult<()> {
        if self
            .store
            .problem(&Subject::Node(n))?
            .is_some_and(|p| is_hold(&p.reason))
        {
            batch.push(Write::DelProblem(Subject::Node(n)));
        }
        Ok(())
    }

    /// Whether `dir` is, or is below, a folder at the top of home that is
    /// listed for the encryption policy (`e2ee_required`): a folder of the
    /// person's that Hearth refused, with everything in it waiting.
    pub(super) fn below_a_folder_listed_for_the_policy(&self, dir: NodeId) -> EngineResult<bool> {
        let Some(root) = self.root else {
            return Ok(false);
        };
        let mut cur = dir;
        // No tree is deeper than its nodes; the bound only ends a walk
        // through pictures that are not a tree.
        for _ in 0..10_000 {
            let Some(parent) = self
                .store
                .node(cur)?
                .and_then(|r| r.local)
                .and_then(|l| l.parent)
            else {
                return Ok(false);
            };
            if parent == root {
                return Ok(self
                    .store
                    .problem(&Subject::Node(cur))?
                    .is_some_and(|p| p.kind == ProblemKind::E2eeRequired));
            }
            cur = parent;
        }
        Ok(false)
    }

    /// Holds a node as missing from now, unless it already is (its quiet
    /// period runs from the first read that missed it).
    fn note_missing(&mut self, n: NodeId, now: i64) {
        self.missing_rest = None;
        let scans_begun = self.full_scans_begun;
        self.missing.entry(n).or_insert(Missing {
            since_ns: now,
            scans_begun,
            entered_read: false,
            unread_tried: false,
            scanned_ns: None,
            asked_again: false,
            held: false,
            must_scan: false,
            in_its_place: None,
        });
    }

    /// The item `x` (no mount's root) has lost its name here to another
    /// item: it lets go of the name and is held as missing, its picture
    /// and what is below it kept. Whatever it was listed for ends: its
    /// path is the other item's now, and a listing there would be read as
    /// that one's (the simulator's seed 185: a folder listed for the
    /// encryption policy, replaced by a file). Found again, it is decided
    /// afresh. Dropped at once, an item moved to a
    /// folder read later was deleted on Hearth and sent up as a new one
    /// (docs/decisions.md, 2026-12-06, item 6).
    fn displace(&mut self, x: NodeId, now: i64, batch: &mut Vec<Write>) -> EngineResult<()> {
        if let Some(mut l) = self.store.node(x)?.and_then(|r| r.local) {
            l.key = displaced_key(x);
            batch.push(Write::PutLocal(l));
            batch.push(Write::MarkDirty(x));
            if self.is_listed(x)? {
                batch.push(Write::DelProblem(Subject::Node(x)));
            }
            self.plan_listed.remove(&x);
            self.hash_queue.remove(&x);
            self.note_missing(x, now);
        }
        Ok(())
    }

    /// Whether `n`, or a folder above it, is held as missing: its path is
    /// then where it was, and what stands there now is not it.
    fn is_below_a_missing_item(&self, n: NodeId) -> EngineResult<bool> {
        if self.missing.is_empty() {
            return Ok(false);
        }
        let mut cur = Some(n);
        while let Some(c) = cur {
            if self.missing.contains_key(&c) {
                return Ok(true);
            }
            cur = self
                .store
                .node(c)?
                .and_then(|r| r.local)
                .and_then(|l| l.parent);
        }
        Ok(false)
    }

    /// Whether a node is some mount's root.
    pub(super) fn is_mount_root(&self, n: NodeId) -> EngineResult<bool> {
        Ok(self.mount_root(n)?.is_some())
    }

    /// Whether `n` is the folder of a mount (not the sync root) that this
    /// device holds as synced: it has a base. Such a folder is known by
    /// its identity alone, never by its name (E70; `folder_known_here`).
    ///
    /// The folder a mount that left kept on the disk (R6) is known the
    /// same way, though its base went with the mount: only that very
    /// folder is taken up by content when the mount returns. One made
    /// at its place after it was removed is the person's own (E49).
    pub(super) fn is_synced_mount_folder(&self, n: NodeId) -> EngineResult<bool> {
        if Some(n) == self.root {
            return Ok(false);
        }
        let Some(has_left) = self.mount_root(n)? else {
            return Ok(false);
        };
        Ok(has_left || self.store.node(n)?.is_some_and(|r| r.synced.is_some()))
    }

    /// Notes a mount's folder gone from the disk (`absent_roots`): the
    /// mount is left alone and nothing is deleted (I6 for mounts).
    ///
    /// For a mount that left (R6) there is nothing to hold: the folder
    /// was the person's to remove, and with it the last of the mount on
    /// this device is gone. The mount is forgotten, durably: when it
    /// returns it is a mount arriving, made where nothing stands, and a
    /// folder the person made at its place meanwhile is theirs (E49:
    /// listed `mount_place_taken` with content, nothing of it sent into
    /// the share). Kept in its left state, the returning share took the
    /// person's new folder for its own, sent their files into the share
    /// and brought the share's down into it (I3).
    pub(super) fn note_root_absent(
        &mut self,
        root: NodeId,
        batch: &mut Vec<Write>,
    ) -> EngineResult<()> {
        let mounts = self.store.mounts()?;
        let left = mounts.iter().find(|m| m.root_node == root && m.has_left());
        let home = mounts.iter().find(|m| Some(m.root_node) == self.root);
        let (Some(left), Some(home)) = (left, home) else {
            // A present mount's folder; or no home mount, which no scan
            // runs without (the sync root is its folder).
            self.absent_roots.insert(root);
            batch.push(Write::MarkDirty(root));
            return Ok(());
        };
        for n in self.store.mount_nodes(&left.id)? {
            batch.push(Write::PutNode(n, home.id.clone()));
            batch.push(Write::MarkDirty(n));
        }
        // The pictures of the folder and of what was in it go with it:
        // nothing of them is on the disk, and nothing of them is held
        // from Hearth since the mount left, so the nodes end.
        let mut removed = BTreeSet::new();
        let mut all = true;
        for c in self.store.local_children(root)? {
            all &= self.remove_local_subtree(c, batch, &mut removed)?;
        }
        // An item of another mount among them (one the person had moved
        // into the share, its move not yet on Hearth, and carried
        // elsewhere before they removed this folder) keeps no base
        // either: with no picture it read as deleted by the person, and
        // its delete went to Hearth (the second reading of E100, finding
        // 7). The mount's own nodes are not such items: the store still
        // has them in the mount that left here, the batch not written.
        self.drop_bases_of_other_mounts_items(root, &removed, batch)?;
        // A mount's folder inside it keeps its picture (its own mount
        // decides it), and then so does this one, above it.
        if all && self.store.node(root)?.is_some_and(|r| r.local.is_some()) {
            batch.push(Write::DelLocal(root));
        }
        self.absent_roots.remove(&root);
        batch.push(Write::Reselect(root));
        batch.push(Write::DelProblem(Subject::Node(root)));
        batch.push(Write::DelMount(left.id.clone()));
        Ok(())
    }

    /// Whether the folder found at its own place (`path`, read as `meta`)
    /// is the folder the picture `l` knows there, and not another made
    /// under its number: a volume hands a freed number to the next new
    /// item (ext4), so a folder deleted and made again can come back with
    /// the number it had. Taken for the known one, a mount's folder made
    /// again by the person had what they put in it sent into the mount and
    /// what the mount held deleted on Hearth (the simulator's seeds 20943,
    /// 20837 and 20471; I3).
    ///
    /// The identity is the number and the birth time. With a birth time on
    /// both readings it decides alone. With none on either (a volume that
    /// keeps none, or a picture from before birth times were stored), the
    /// one rule is (docs/core-design.md, "A folder's identity"):
    ///
    /// - a folder that is not a synced mount's folder is the known one by
    ///   its number: whichever way it is read, rule 2 keeps its node by
    ///   the name, so the answer changes nothing and no read is spent;
    /// - a synced mount's folder is the known one unless it holds
    ///   something and nothing in it is known: neither by number and
    ///   content (`is_known_child`) nor by the name (of any kind) of a known
    ///   child (`has_known_name`). An ordinary save replaces a file under
    ///   its name with a new number, an edit in place changes its size
    ///   and time, and the person may empty the folder: none of these is
    ///   the folder made again. Asked for a known child by number and
    ///   content alone, the share's folder read as made again after any
    ///   edit of its only file, and the share stopped for good, listed
    ///   (the simulator's regression e61 on a volume without birth
    ///   times). The limits of this are in docs/core-design.md.
    ///
    /// - once the mount's folder has been seen missing (`absent_roots`),
    ///   only a known child by number and content is evidence: the
    ///   person's delete was read, so a folder found at the place
    ///   afterwards, empty or holding only names the mount had, is theirs
    ///   (the lead's ruling of 2026-12-02: "full or empty, is theirs").
    ///   The rule's "the person emptied it" and "a name the mount had"
    ///   stand for a change made between two looks, where the delete was
    ///   never seen. Taken for the mount's, the empty folder read as the
    ///   share emptied and its files were deleted on Hearth, or, with
    ///   news of only one of the two folders, the mount stayed listed
    ///   missing with its files neither here nor covered (the outside
    ///   check's nb-a-shares-folder-made-again-empty scenes).
    ///
    /// A folder the disk will not list is taken as the known one: nothing
    /// inside it is read, so nothing of it reads as deleted or new, and the
    /// read that succeeds decides.
    pub(super) fn folder_known_here(
        &mut self,
        env: &mut Env<'_>,
        l: &LocalRow,
        path: &LocalPath,
        meta: &Meta,
    ) -> EngineResult<bool> {
        Ok(self
            .folder_known_or_unlistable(env, l, path, meta)?
            .unwrap_or(true))
    }

    /// `folder_known_here`, with the case it takes for "known" told
    /// apart: `Err` when the answer needs a listing of the folder and the
    /// disk will not give one. A read takes that for the known folder
    /// (nothing in it is read, so nothing of it reads as deleted or new);
    /// a step about to send something on the belief that the folder is
    /// the mount's must not (`Engine::mounts_folder_above_not_its_own`).
    pub(super) fn folder_known_or_unlistable(
        &mut self,
        env: &mut Env<'_>,
        l: &LocalRow,
        path: &LocalPath,
        meta: &Meta,
    ) -> EngineResult<Result<bool, FsError>> {
        if meta.file_id != l.file_id {
            return Ok(Ok(false));
        }
        if let (Some(known), Some(found)) = (l.birth_ns, meta.birth_ns) {
            return Ok(Ok(same_birth(known, found)));
        }
        if !self.is_synced_mount_folder(l.node)? {
            return Ok(Ok(true));
        }
        // Read gone and not found since: the scans' note, which a start
        // takes back from the mount's listing (`start_recover`).
        let seen_missing = self.absent_roots.contains(&l.node);
        // A child held as missing was found gone from this folder by a read
        // that took it for the known one: it is no child to look for. Left
        // in, the only file of a share deleted, and another put there
        // before the delete was confirmed, made the share's folder read as
        // one the person had made (the simulator's seed 215286).
        let mut known = self.known_children(l.node)?;
        known.retain(|k| !self.missing.contains_key(&k.node));
        if known.is_empty() {
            return Ok(Ok(!seen_missing));
        }
        let inside = match self.outside(env)?.fs.list_dir(path) {
            Ok(inside) => inside,
            Err(e) => return Ok(Err(e)),
        };
        // What sync leaves alone (ignored names, the engine's own) says
        // nothing either way: a folder holding only that is empty here.
        let mut holds_something = false;
        for x in &inside {
            let child = path.join(&x.name);
            let is_folder = x.meta.kind == EntryKind::Folder;
            if view::path_strs(&child)
                .is_some_and(|parts| self.ignore.is_ignored(&parts, is_folder))
            {
                continue;
            }
            if is_known_child(&known, &x.meta)
                || (!seen_missing && has_known_name(&known, x, &self.cfg.volume))
            {
                return Ok(Ok(true));
            }
            holds_something = true;
        }
        Ok(Ok(!holds_something && !seen_missing))
    }

    /// The items whose base is in this folder, whose local picture is
    /// gone (the scanner confirmed them missing) and whose entry Hearth
    /// still holds at that very place, by the key of the name they had,
    /// each with its kind: an item found at such a name is that item put
    /// back, not a new one beside it (the pattern of Nextcloud's client and
    /// of Dropbox, where a file is the file at its path; docs/decisions.md,
    /// 2026-12-06). Taken for new, its entry was deleted on Hearth and the
    /// file sent up again as another: the same bytes, without the entry's
    /// versions, links and id.
    ///
    /// Only the items with a base here and no picture here are looked at:
    /// the common read of a folder costs the two lists of its children
    /// and nothing more. (Before, the look was skipped whenever the folder
    /// had as many pictures as bases, so an item that left its name in a
    /// folder that gained a new item meanwhile was not found: the review
    /// of the engine's simplification, note 6.)
    fn left_their_names(
        &self,
        dir: NodeId,
    ) -> EngineResult<BTreeMap<crate::names::NameKey, (NodeId, Kind)>> {
        let mut left = BTreeMap::new();
        let here: BTreeSet<NodeId> = self.store.local_children(dir)?.into_iter().collect();
        let gone: Vec<NodeId> = self
            .store
            .synced_children(dir)?
            .into_iter()
            // One whose name another took, held as missing, has left too
            // (looked at below).
            .filter(|n| !here.contains(n) || self.missing.contains_key(n))
            .collect();
        if gone.is_empty() {
            return Ok(left);
        }
        let Some(mount) = self.store.node(dir)?.map(|r| r.mount) else {
            return Ok(left);
        };
        for n in gone {
            let Some(rec) = self.store.node(n)? else {
                continue;
            };
            let (Some(base), Some(r)) = (&rec.synced, &rec.remote) else {
                continue;
            };
            // Pictured here under its name, or somewhere else: not gone.
            if rec
                .local
                .as_ref()
                .is_some_and(|l| l.parent != Some(dir) || !is_displaced_key(&l.key))
            {
                continue;
            }
            // Hearth holds the entry where the base has it: the item is
            // unchanged there, and only left the disk. One Hearth moved or
            // renamed meanwhile is another case, decided as before.
            let in_place = r.departed.is_none()
                && r.mount == mount
                && r.name == base.name
                && match &r.parent {
                    Some(p) => self.store.node_by_remote(p)? == Some(dir),
                    None => false,
                };
            if in_place && rec.mount == mount {
                left.insert(
                    crate::names::key_of_str(&base.name, &self.cfg.volume),
                    (n, base.kind),
                );
            }
        }
        Ok(left)
    }

    /// Whether a folder found at its own place under its number was known
    /// there by what it holds, not by a birth time: a synced mount's
    /// folder where either reading has none (`folder_known_here`). Such a
    /// folder may have been deleted and made again between two looks
    /// (limits 1 and 2 of docs/core-design.md, "A folder's identity"), and
    /// only a read of it shows what is gone from it.
    fn known_by_contents(&self, l: &LocalRow, found: &Meta) -> EngineResult<bool> {
        Ok((l.birth_ns.is_none() || found.birth_ns.is_none())
            && self.is_synced_mount_folder(l.node)?)
    }

    /// The local pictures of the items the tree has in folder `n`: what a
    /// folder without a birth time is known by (`is_known_child`).
    fn known_children(&self, n: NodeId) -> EngineResult<Vec<LocalRow>> {
        let mut known = Vec::new();
        for k in self.store.local_children(n)? {
            if let Some(kl) = self.store.node(k)?.and_then(|r| r.local) {
                known.push(kl);
            }
        }
        Ok(known)
    }

    /// The folder under one of the engine's moving names that `dir` is, or
    /// is in at any depth: it is on its way between two places.
    fn on_its_way(&self, dir: NodeId, root: NodeId) -> EngineResult<Option<NodeId>> {
        let mut cur = dir;
        // No tree is deeper than its nodes; the bound only ends a walk
        // through pictures that are not a tree.
        for _ in 0..10_000 {
            if cur == root {
                return Ok(None);
            }
            let Some(l) = self.store.node(cur)?.and_then(|r| r.local) else {
                return Ok(None);
            };
            if l.name.as_str().is_some_and(crate::names::is_moving_name) {
                return Ok(Some(cur));
            }
            let Some(up) = l.parent else {
                return Ok(None);
            };
            cur = up;
        }
        Ok(None)
    }

    /// Reads one folder and brings the local picture in line with it.
    // One folder's read: 3.4's matching rules in their order, each settled
    // before the next.
    #[allow(clippy::too_many_lines)]
    fn scan_folder(&mut self, env: &mut Env<'_>, dir: NodeId, recursive: bool) -> EngineResult<()> {
        self.missing_rest = None;
        let root = self.root.unwrap_or(dir);
        let Some(dir_rec) = self.store.node(dir)? else {
            return Ok(());
        };
        // A folder under one of the engine's moving names is on its way
        // between two places (R15's parking name): what is in it, at any
        // depth, keeps its pictures and is read when the folder arrives
        // (`op_move_local` queues that read). Read here, every item in it
        // would sit below a name the ignore rules match (`*.hearthtmp`),
        // go missing and be taken for deleted; or, Hearth having deleted
        // the folder meanwhile, be held for a move that never ends, while
        // the folder waits for it to go (E133).
        if let Some(moving) = self.on_its_way(dir, root)? {
            // Not read: nothing is confirmed gone on such a scan.
            self.parked.insert(moving);
            return Ok(());
        }
        self.parked.remove(&dir);
        let now = self.timeline.now(env.clock);
        let mut batch = Vec::new();
        let path = if dir == root {
            // The root's own picture: the scan is what makes it.
            match self.outside(env)?.fs.stat(&LocalPath::root()) {
                Ok(Some(m)) if m.kind == EntryKind::Folder => {
                    let row = LocalRow {
                        node: dir,
                        parent: None,
                        name: LocalName(Vec::new()),
                        key: crate::names::NameKey(String::new()),
                        kind: Kind::Folder,
                        file_id: m.file_id,
                        size: 0,
                        mtime_ns: m.mtime_ns,
                        ctime_ns: m.ctime_ns,
                        exec: false,
                        hash: None,
                        birth_ns: m.birth_ns,
                    };
                    if dir_rec.local.as_ref() != Some(&row) {
                        batch.push(Write::PutLocal(row));
                        batch.push(Write::MarkDirty(dir));
                    }
                }
                _ => {
                    self.root_away_keeping(dir, recursive);
                    return Ok(());
                }
            }
            LocalPath::root()
        } else {
            let Some(p) = view::local_path(&self.store, dir)? else {
                return Ok(());
            };
            // Is the folder at this path still the one the tree has here?
            // If another folder took the name (the two were swapped, or
            // this one was moved away and another put in its place), what
            // is in it belongs to another node: reading it as this node's
            // would take this node's own children for deleted. The folder
            // above says which folder is where; it reads both through.
            let here = match self.outside(env)?.fs.stat(&p) {
                Err(FsError::RootUnavailable) => {
                    self.root_away_keeping(dir, recursive);
                    return Ok(());
                }
                other => other,
            };
            // A folder under the known number is not yet the known folder:
            // a volume gives a freed number to the next new item, so one
            // deleted and made again can hold it (`folder_known_here`).
            if let (Some(l), Ok(Some(m))) = (&dir_rec.local, here)
                && (m.kind != EntryKind::Folder || !self.folder_known_here(env, l, &p, &m)?)
            {
                // One the disk had refused the read of is not waited for
                // here any more: it is not here. Its note kept, the folder
                // above and this one queued each other without end where
                // it is held as missing (`displace`; E101's loop), and no
                // delete on the device was ever confirmed. Found again, it
                // is read through.
                self.unread.remove(&dir);
                if let Some(up) = l.parent {
                    self.scan_queue.entry(up).or_insert(false);
                }
                return Ok(());
            }
            // A mount's folder read gone and found back at its place as
            // itself (news of the folder alone): as when the read of the
            // folder above finds it (rule 1), it is planned again, so its
            // listing ends, and read through, since nothing told what
            // changed in it while it was away. Left noted, the mount
            // stayed listed `mount_root_missing` for good with its folder
            // there.
            if self.absent_roots.remove(&dir) {
                batch.push(Write::MarkDirty(dir));
                if !recursive {
                    self.scan_queue.insert(dir, true);
                }
            }
            p
        };
        // Every read of the root checks that it is the root set up: an
        // emptied, replaced or unmounted root is then a pause before its
        // emptiness is taken into the local picture (I6, 3.11). The guards
        // before planning and before every removal are the net; this is
        // the earlier and cheaper look.
        if dir == root && !self.root_is_ours(env)? {
            self.root_away_keeping(dir, recursive);
            return Ok(());
        }
        let entries = match self.outside(env)?.fs.list_dir(&path) {
            Ok(e) => e,
            Err(FsError::NotFound | FsError::NotAFolder) if dir != root => {
                // The folder went; its own folder says where (a move).
                self.mark_missing(dir, now)?;
                // One the disk had refused the read of (`unread`) is not
                // waited for any more: there is nothing to read. Its note
                // kept, every read of the folder above queued this one
                // again (E60's hint), this read found nothing and queued
                // the folder above, and the two went round without end,
                // nothing else done (E101; I7). Its "cannot be read"
                // listing goes with the note: the folder is not there.
                if self.unread.remove(&dir).is_some()
                    && self
                        .store
                        .problem(&Subject::Node(dir))?
                        .is_some_and(|p| p.reason.starts_with(UNREADABLE_FOLDER))
                {
                    self.commit(vec![Write::DelProblem(Subject::Node(dir))])?;
                }
                if let Some(p) = dir_rec.local.and_then(|l| l.parent) {
                    self.scan_queue.entry(p).or_insert(false);
                }
                return Ok(());
            }
            Err(FsError::RootUnavailable | FsError::NotFound | FsError::NotAFolder) => {
                self.root_away_keeping(dir, recursive);
                return Ok(());
            }
            // Left out of sync by the person: nothing in it is waited for,
            // and it holds nothing up (`left_out`).
            Err(_) if self.left_out(dir)? => {
                self.unread.remove(&dir);
                let mut batch = Vec::new();
                self.end_unreadable_listing(dir, &mut batch)?;
                self.commit(batch)?;
                return Ok(());
            }
            Err(e) => {
                // Listed, and read again on the slow timer (or a hint):
                // what changed inside it meanwhile is not lost.
                let recursive = recursive || self.unread.get(&dir).copied().unwrap_or(false);
                self.unread.insert(dir, recursive);
                // The disk's own refusal is `Denied`; any other failure of
                // the read is listed as the system's answer it was.
                let kind = if e == FsError::PermissionDenied {
                    ProblemKind::Denied
                } else {
                    ProblemKind::Refused
                };
                let w = self.problem_write(
                    Subject::Node(dir),
                    kind,
                    format!("{UNREADABLE_FOLDER}: {e}"),
                    now,
                )?;
                self.commit(vec![w])?;
                return Ok(());
            }
        };
        // Known as not readable by this run's memory (`unread`), or listed
        // so by an earlier run: a start reads every folder and has no
        // memory of the refusal, and the listing it left stood for good
        // once the folder could be read again. Nothing ended it but a
        // plan of the folder's own, and a folder that only waits (for
        // Hearth's file to leave its name, E95) has none: it stayed
        // listed `refused`, and the file listed against it, each for
        // the other (the review of E95, finding 1; I7).
        let listed_unreadable = self.unread.remove(&dir).is_some()
            || self
                .store
                .problem(&Subject::Node(dir))?
                .is_some_and(|p| p.reason.starts_with(UNREADABLE_FOLDER));
        if listed_unreadable {
            // Read at last: its listing goes, and a read that was to go
            // through everything below it still does.
            batch.push(Write::DelProblem(Subject::Node(dir)));
            // An item has one listing, and "cannot be read" had taken the
            // place of whatever the folder was listed for before (a name
            // Hearth refuses, say). The folder is decided again, so that
            // a reason that still stands is listed again. Without it the
            // folder was left unsynced and unlisted, and what was in it
            // waited for it, listed `stuck` (E99, the simulator's seed
            // 144352; I10).
            batch.push(Write::MarkDirty(dir));
        }
        // Path problems of this folder are listed afresh. One deeper down
        // stays only while the folder it is in can still be there: a
        // listing below a name this folder no longer holds as a folder
        // lies where nothing is, and goes, whatever left it there (I10;
        // review 2026-12-01 delta, H1). A folder that comes back has a new
        // change time from its move, so it is read through and lists its
        // items again; one that came back with nothing changed is listed
        // again by the next full scan.
        let folders_here: BTreeSet<&LocalName> = entries
            .iter()
            .filter(|e| e.meta.kind == EntryKind::Folder)
            .map(|e| &e.name)
            .collect();
        let mut listed_by_path_before = BTreeSet::new();
        for p in self.store.path_problems()? {
            let Subject::Path(pp) = &p.subject else {
                continue;
            };
            if pp.parent().as_ref() == Some(&path) {
                batch.push(Write::DelProblem(p.subject.clone()));
                listed_by_path_before.insert(pp.clone());
            } else if pp.0.len() > path.0.len() + 1
                && pp.0.starts_with(&path.0)
                && !folders_here.contains(&pp.0[path.0.len()])
            {
                batch.push(Write::DelProblem(p.subject.clone()));
            }
        }
        let existing = self.store.local_children(dir)?;
        let held_before: Vec<NodeId> = existing
            .iter()
            .copied()
            .filter(|c| {
                self.missing
                    .get(c)
                    .is_some_and(|m| m.in_its_place.is_some())
            })
            .collect();
        let mut by_key = BTreeMap::new();
        let mut synced_names = BTreeSet::new();
        // The engine's own names here that hold an item of the person's
        // on its way between two places: a node's parking name (R15) or
        // a two-step rename's middle name. Such an item is followed like
        // any other, never left to the ignore list (or a crash would leave
        // it hidden there while its node is taken for deleted).
        let mut tied_here = BTreeSet::new();
        for c in &existing {
            if let Some(rec) = self.store.node(*c)?
                && let Some(l) = rec.local
            {
                by_key.insert(l.key.clone(), *c);
                if l.name
                    .as_str()
                    .is_some_and(|n| is_engine_name(n, false, &self.cfg.volume))
                {
                    tied_here.insert(l.name.clone());
                }
                if rec.synced.is_some() {
                    synced_names.insert(l.name.clone());
                }
            }
        }
        // Where two names are one name here (or in NFC), the one that syncs
        // is the one already synced, else the one already NFC on disk, else
        // the first by bytes (R4): it is taken first, the other is listed.
        let mut entries = entries;
        // (`rank_among_spellings`, which the looks' `at_name` chooses by
        // as well.)
        entries.sort_by_key(|e| {
            super::exec::at_name::rank_among_spellings(&e.name, synced_names.contains(&e.name))
        });
        let mut seen = BTreeSet::new();
        let mut used = BTreeSet::new();
        let mounts = self.store.mounts()?;
        // First, what each entry is; problems and ignored names are settled
        // here and take no part in matching.
        let mut cands: Vec<(crate::fs::DirEntry, crate::names::NameKey, Kind)> = Vec::new();
        let mut ignored_here = 0u64;
        // The names at which something stands that never syncs.
        let mut in_their_place = BTreeMap::new();
        // The names here of what never syncs (ignored items, links, special
        // files, placeholders), by key: they hold their names on the disk
        // like any item (R42), so the planner must see them.
        let mut ignored_names_here = BTreeMap::new();
        // ... and the names an operation in the journal is moving an item
        // to: a crash between the disk's rename and its record leaves the
        // item there with its node still at its old place, and the kept
        // operation finishes the record (`op_move_local`).
        if entries
            .iter()
            .any(|e| e.name.as_str().is_some_and(crate::names::is_moving_name))
        {
            self.moving_names_in_journal(dir, &path, &mut tied_here)?;
        }
        for e in entries {
            let child_path = path.join(&e.name);
            let tied = tied_here.contains(&e.name);
            // The engine's own names are left alone, whatever the ignore
            // list says (R14, R21 part 1): counted among the ignored, never
            // listed. The exception is a name tied to an item on its way
            // (above), which is read as the item's place. A moving name
            // tied to nothing is a person's item that a crash and a lost
            // database left between two places: it goes to
            // `.hearthsync/recovered/` (`recover_stray_moving`).
            if let Some(s) = e.name.as_str()
                && is_engine_name(s, dir == root, &self.cfg.volume)
                && !tied
            {
                if crate::names::is_moving_name(s) {
                    self.stray_moving.insert(child_path);
                }
                // The engine's own folder at the root is its place, not an
                // item of the person's: only stray `*.hearthtmp` names
                // are counted.
                let own_folder = dir == root
                    && crate::names::key_of_str(s, &self.cfg.volume)
                        == crate::names::key_of_str(crate::names::ENGINE_DIR, &self.cfg.volume);
                if !own_folder {
                    ignored_here += 1;
                }
                continue;
            }
            let Some(key) = name_key(&e.name, &self.cfg.volume) else {
                batch.push(self.problem_write(
                    Subject::Path(child_path),
                    ProblemKind::NameRefused,
                    "the name is not valid UTF-8".into(),
                    now,
                )?);
                continue;
            };
            if !matches!(e.meta.kind, EntryKind::File | EntryKind::Folder)
                && let Some(name) = e.name.as_str()
            {
                ignored_names_here.insert(key.clone(), name.to_owned());
            }
            let kind = match &e.meta.kind {
                EntryKind::File => Kind::File,
                EntryKind::Folder => Kind::Folder,
                EntryKind::Symlink(t) => {
                    in_their_place.insert(key, InItsPlace::Link);
                    batch.push(self.problem_write(
                        Subject::Path(child_path),
                        ProblemKind::Symlink,
                        format!("symbolic link to {t}: not synced"),
                        now,
                    )?);
                    continue;
                }
                EntryKind::Special => {
                    in_their_place.insert(key, InItsPlace::Special);
                    batch.push(self.problem_write(
                        Subject::Path(child_path),
                        ProblemKind::Special,
                        "a special file: not synced".into(),
                        now,
                    )?);
                    continue;
                }
                // In the place of a synced item: that item is held and
                // listed (`settle_missing`), and told once.
                EntryKind::Placeholder if by_key.contains_key(&key) => {
                    in_their_place.insert(key, InItsPlace::Placeholder);
                    continue;
                }
                EntryKind::Placeholder => {
                    batch.push(self.problem_write(
                        Subject::Path(child_path),
                        ProblemKind::Special,
                        format!("{PLACEHOLDER}: not synced"),
                        now,
                    )?);
                    continue;
                }
            };
            if !used.insert(key.clone()) {
                // In a folder the device may not add to, the second
                // spelling of a name Hearth's item holds here could never
                // go up in any case: it is listed for that (E40).
                let (kind, why) = if self.yields_to_hearths_spelling(dir, &key, &mounts)? {
                    (
                        ProblemKind::ReadOnly,
                        crate::plan::READ_ONLY_CREATE.to_owned(),
                    )
                } else {
                    (
                        ProblemKind::NameClash,
                        "another item here has the same name on Hearth".to_owned(),
                    )
                };
                batch.push(self.problem_write(Subject::Path(child_path), kind, why, now)?);
                continue;
            }
            if !tied
                && let Some(parts) = view::path_strs(&child_path)
                && self.ignore.is_ignored(&parts, kind == Kind::Folder)
            {
                // Ignored: never uploaded, never deleted, not a problem
                // (3.14, R16): counted for the client's view, and left out
                // of the disk's picture (R21 part 2). So a synced item
                // renamed to an ignored name is, for sync, gone from here
                // (its node is not found under any name and its delete
                // goes to Hearth by the ordinary rows), and a node held
                // under a name that a new rule ignores loses its picture
                // without the file being touched.
                ignored_here += 1;
                if let Some(name) = e.name.as_str() {
                    ignored_names_here.insert(key, name.to_owned());
                }
                continue;
            }
            cands.push((e, key, kind));
        }
        // Below a folder listed for the encryption policy nothing is listed
        // by path: the folder is listed once, as the folder, and what is in
        // it waits with it (I10; E97). The folder is read through again
        // when that listing ends (`path_listings_follow_a_policy_listing`).
        if self.below_a_folder_listed_for_the_policy(dir)? {
            batch.retain(|w| {
                !matches!(w, Write::PutProblem(p)
                    if matches!(&p.subject, Subject::Path(at) if at.parent().as_ref() == Some(&path)))
            });
        }
        // The items listed by their path have no node, so no row of theirs
        // wakes the planner: when the set of them here changes, the folder
        // itself is planned again (a folder Hearth deleted stays for such
        // an item and goes with the last of them, R44).
        let listed_by_path_now: BTreeSet<LocalPath> = batch
            .iter()
            .filter_map(|w| match w {
                Write::PutProblem(p) => match &p.subject {
                    Subject::Path(pp) if pp.parent().as_ref() == Some(&path) => Some(pp.clone()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        if listed_by_path_now != listed_by_path_before {
            batch.push(Write::MarkDirty(dir));
        }
        // Then matching, in an order that follows identity before names, so
        // the result does not depend on the order of the names: (rule 1)
        // same name and same file id; (rule 3) a file id known elsewhere
        // whose old place no longer holds it; (rule 2) same name, other file
        // id, the node not claimed by a move; (rule 4) new.
        // Rule 1's "same file id" is, for a folder, the same identity: the
        // number and the birth time (`folder_known_here`). A folder made
        // again under a freed number is left to the rules below: in home
        // rule 2 keeps its node by the name; a mount's folder is never
        // taken by rule 2 (E70), so the new folder is the person's own.
        let mut claimed: Vec<Option<NodeId>> = vec![None; cands.len()];
        for (i, (e, key, kind)) in cands.iter().enumerate() {
            if let Some(n) = by_key.get(key).copied()
                && let Some(l) = self.store.node(n)?.and_then(|r| r.local)
                && l.file_id == e.meta.file_id
                && l.kind == *kind
                && (*kind != Kind::Folder
                    || self.folder_known_here(env, &l, &path.join(&e.name), &e.meta)?)
            {
                claimed[i] = Some(n);
                seen.insert(n);
                // A mount's folder found back after it was read gone: it
                // is planned again (its listing ends) and read through,
                // since nothing told what changed in it while it was
                // away. One known by what it holds, not by a birth time,
                // is read as well: the news may name only this folder's
                // parent, and its own read is what shows the mount's
                // files gone from it (limit 1).
                if *kind == Kind::Folder {
                    if self.absent_roots.remove(&n) {
                        batch.push(Write::MarkDirty(n));
                        self.scan_queue.insert(n, true);
                    } else if self.known_by_contents(&l, &e.meta)? {
                        self.scan_queue.entry(n).or_insert(false);
                    }
                }
            }
        }
        for (i, (e, key, kind)) in cands.iter().enumerate() {
            if claimed[i].is_some() {
                continue;
            }
            let found_at = path.join(&e.name);
            if let Some(c) = self.find_moved(env, dir, (key, &found_at), &e.meta, *kind, &seen)? {
                claimed[i] = Some(c);
                seen.insert(c);
                self.leave_missing(c, &mut batch)?;
                // A file whose creation is in the journal and not yet
                // asked to be made (its finish not sent): it is created
                // where it is now, not where it was planned (the
                // simulator's seed 23466: moved into the person's folder
                // at a share's place during its upload, it was read from
                // there and made on Hearth at the place it left, where the
                // device no longer had it).
                if self.store.ops_of_node(c)?.iter().any(|o| {
                    o.kind == crate::tree::OpKind::UploadNew
                        && matches!(
                            o.state,
                            crate::tree::OpState::Planned | crate::tree::OpState::Transferring
                        )
                }) {
                    self.creations_moved.insert(c);
                }
            }
        }
        // Rule 2 is path continuity for what an editor saves by a new file,
        // never for a mount's folder this device synced: one at its place
        // under another file id is a folder the person made there, theirs
        // (`mount_place_taken`, nothing in it sent into the share), and the
        // mount's own folder, not found, is missing (`MountRootMissing`, its
        // deletion never sent). Taken for the mount's folder, the person's
        // new file in it went up into the share (E70, I3). A mount's folder
        // with no base yet (taken after a lost database, Q1) keeps rule 2:
        // what is in the folder found there meets the share's as creations,
        // as in the first sync after a loss (review 2026-12-01, R-G11a).
        for (i, (_, key, _)) in cands.iter().enumerate() {
            if claimed[i].is_none()
                && let Some(n) = by_key.get(key).copied()
                && !seen.contains(&n)
                && !self.is_synced_mount_folder(n)?
            {
                claimed[i] = Some(n);
                seen.insert(n);
            }
        }
        // A node this read found, by whichever rule, is on the disk now,
        // whatever an earlier read said. An earlier read may have marked it
        // missing (the person deleted the folder, then made one of the
        // same name before the missing were settled): left in `missing`,
        // it would lose its picture at the settle although it is here, its
        // delete would go to Hearth, and what was read below it would be
        // forgotten with it.
        // Its dirty mark wakes whatever the planner left waiting for it
        // while it was missing, also when the read finds nothing changed.
        for n in claimed.iter().flatten() {
            self.leave_missing(*n, &mut batch)?;
        }
        // A name here now held by an item that moved in: the node that held
        // it is gone from this place, and lets go of the name in this
        // batch. It may have moved somewhere not yet read, so it is held
        // as missing (`displace`).
        let mut freed = BTreeSet::new();
        for (i, (_, key, _)) in cands.iter().enumerate() {
            let Some(x) = by_key.get(key).copied() else {
                continue;
            };
            if claimed[i] == Some(x) || seen.contains(&x) {
                continue;
            }
            if self.is_mount_root(x)? {
                // A mount's folder whose place another item took (rule 2
                // never makes that item the mount's folder, E70): the
                // folder is gone from the disk, and its pictures let go of
                // the name. Nothing of the mount reads as deleted: the
                // mount's folder keeps its base, so the mount is missing on
                // disk (`MountRootMissing`) and every node of it waits for
                // its folder, also after a start (the planner's
                // `root_absent`).
                if Some(x) != self.root {
                    let before: BTreeSet<NodeId> = freed.clone();
                    let mut all = true;
                    for c in self.store.local_children(x)? {
                        all &= self.remove_local_subtree(c, &mut batch, &mut freed)?;
                    }
                    if all {
                        batch.push(Write::DelLocal(x));
                    }
                    self.note_root_absent(x, &mut batch)?;
                    seen.insert(x);
                    let freed_here: BTreeSet<NodeId> = freed.difference(&before).copied().collect();
                    self.drop_bases_of_other_mounts_items(x, &freed_here, &mut batch)?;
                }
                continue;
            }
            self.displace(x, now, &mut batch)?;
        }
        // Rows: nodes that move or are new take their names after every
        // node that leaves a name here has let go of it.
        let mut later = Vec::new();
        let mut finals = Vec::new();
        // The folders this read finds moved, by their old and new places:
        // what is listed by path inside them follows, all moves at once.
        let mut moved_folders = Vec::new();
        for (i, (e, key, kind)) in cands.into_iter().enumerate() {
            let Some(n) = claimed[i] else {
                later.push((e, key, kind));
                continue;
            };
            self.absent_roots.remove(&n);
            let Some(l) = self.store.node(n)?.and_then(|r| r.local) else {
                continue;
            };
            if l.kind != kind {
                // The name changed kind (3.5, retype): the new item is a new
                // node, and the old one is gone from here, held as missing
                // like one whose name an item of its own kind took: the
                // person may have moved it away before they made the other.
                if self.is_mount_root(n)? {
                    self.note_root_absent(n, &mut batch)?;
                } else {
                    self.displace(n, now, &mut batch)?;
                    later.push((e, key, kind));
                }
                continue;
            }
            let row = local_row(n, Some(dir), &e.name, key, kind, &e.meta, &l);
            // A folder found under another name, in another folder or as
            // another folder than the tree had is read through and
            // through: a hint for something inside it may have been told
            // while the tree still had it at its old place, and then fell
            // on the folder above (`hint_folder`), which is this scan.
            // Nothing else would look inside it before the next full scan.
            let folder_changed_place = kind == Kind::Folder && row != l;
            if row != l {
                if row.hash.is_none() && kind == Kind::File {
                    self.hash_queue.insert(n);
                    // Changed again before anything of it was synced:
                    // counted, unless the engine's step for its last
                    // change was made and the outside did not take it.
                    if !self.held_up_outside.remove(&n) && self.changed_again(n) {
                        batch.push(self.still_changing(n, now)?);
                    }
                }
                if row.parent != l.parent || row.key != l.key {
                    // Names may pass between nodes of this folder in one
                    // read (a swap, or a rename onto a name another moved
                    // item leaves): every moving node first lets go of its
                    // old name under a key no real name can have, then
                    // all take their new names.
                    let mut parked = l.clone();
                    parked.key = crate::names::NameKey(format!("\u{0}{}", n.0));
                    batch.push(Write::PutLocal(parked));
                }
                if folder_changed_place
                    && (row.parent != l.parent || row.name != l.name)
                    && let Some(from) = view::local_path(&self.store, n)?
                {
                    moved_folders.push((from, path.join(&e.name)));
                }
                finals.push(Write::PutLocal(row));
                batch.push(Write::MarkDirty(n));
            } else if kind == Kind::File && l.hash.is_none() {
                self.hash_queue.insert(n);
            }
            if kind == Kind::Folder && (recursive || folder_changed_place) {
                self.scan_queue.insert(n, true);
            }
        }
        self.listings_after_folder_moves(&moved_folders, &mut batch)?;
        batch.extend(finals);
        // 3.10's "in use": a read of the folder is a hint for what is
        // listed in use in it, which is tried again now (a download kept
        // before its swap, at once; anything else is planned again).
        let in_use_here: BTreeSet<NodeId> = claimed
            .iter()
            .flatten()
            .copied()
            .filter(|n| {
                self.in_use
                    .get(n)
                    .is_some_and(|c| *c >= super::exec::IN_USE_BEFORE_LISTING)
            })
            .collect();
        if !in_use_here.is_empty() {
            for n in &in_use_here {
                batch.push(Write::MarkDirty(*n));
            }
            for mut op in self.store.ops()? {
                if in_use_here.contains(&op.node) && op.next_try_ns.is_some() {
                    op.next_try_ns = None;
                    batch.push(Write::PutOp(op));
                }
            }
        }
        // E60: a read of the folder is a hint for a folder in it whose
        // read the disk refused (`unread`): the person may have given the
        // right back, which the disk reports as a change here, not in the
        // refused folder. It is read again now; while still refused, it
        // stays listed and nothing else follows. Left to the slow timer,
        // what was saved in it meanwhile waited an hour, or was never sent
        // when the engine went quiet first.
        for c in self.store.local_children(dir)? {
            if let Some(&r) = self.unread.get(&c) {
                self.scan_queue
                    .entry(c)
                    .and_modify(|x| *x |= r)
                    .or_insert(r);
            }
        }
        // E39, E47: a read of the folder is a hint, too, for a download into
        // it, or a removal from it, that the disk refused for its access
        // rules (listed `denied`): the person may have given the right
        // back. It is planned again now, as a refused read is (E22): the
        // download by Hearth's children of the folder, the removal by the
        // device's (Hearth no longer has it). With no hint, the slow timer
        // looks at the place first (`wake_denied_writes`). A mount's own
        // folder is no child of any entry: its write acts in the folder its
        // path puts it in, so a read of that folder wakes it too (E81).
        if self.store.any_problem()? {
            let mut here = self.store.local_children(dir)?;
            if let Some(folder) = self.store.node(dir)?.and_then(|r| r.remote) {
                here.extend(self.store.remote_children(&folder.id)?);
            }
            // The mounts are read once for the folder, not once per mount
            // (a read per mount made each folder read cost the square of
            // the mounts while anything is listed; docs/performance.md).
            let mounts = self.mounts_by_id()?;
            for m in mounts.values() {
                if let Some(rec) = self.store.node(m.root_node)?
                    && self
                        .hearth_place(&mounts, &rec)?
                        .is_some_and(|p| p.parent == Some(dir))
                {
                    here.push(m.root_node);
                }
            }
            here.sort_unstable();
            here.dedup();
            for k in here {
                if self
                    .store
                    .problem(&Subject::Node(k))?
                    .is_some_and(|p| p.kind == ProblemKind::Denied)
                {
                    batch.push(Write::MarkDirty(k));
                }
            }
        }
        if ignored_here == 0 {
            self.ignored.remove(&dir);
        } else {
            self.ignored.insert(dir, ignored_here);
        }
        // A name one of these took or let go of may end or start a
        // clash: the nodes listed for one are woken through the folder,
        // which the planner names as their holder (R42).
        let before = self.ignored_names.get(&dir).cloned().unwrap_or_default();
        if before != ignored_names_here {
            batch.push(Write::MarkDirty(dir));
            if ignored_names_here.is_empty() {
                self.ignored_names.remove(&dir);
            } else {
                self.ignored_names.insert(dir, ignored_names_here);
            }
        }
        // The items of this folder that left their names and whose entry
        // Hearth still holds (`left_their_names`), for the new names below.
        let left = if later.is_empty() {
            BTreeMap::new()
        } else {
            self.left_their_names(dir)?
        };
        for (e, key, kind) in later {
            // New. A folder at the place of a mount that left (R6) whose root
            // has no local picture yet (a lost database, E44) is that root:
            // it stays as it is, listed, and nothing of it is sent anywhere.
            // A folder at the place of a mount still on Hearth is not taken
            // here, before anything in it is read: the planner decides it
            // with what it holds (the lead's ruling on E49,
            // `Planner::mount_place_taken`), so a folder of the person's own
            // never sends its files into a share.
            let mut node = None;
            for m in mounts.iter().filter(|m| m.has_left()) {
                if let Some((last, above)) = m.local_path.split_last() {
                    let here = view::local_node_at(&self.store, root, above, &self.cfg.volume)?;
                    if here == Some(dir)
                        && crate::names::key_of_str(last, &self.cfg.volume) == key
                        && self
                            .store
                            .node(m.root_node)?
                            .is_none_or(|r| r.local.is_none())
                    {
                        node = Some((m.root_node, m.id.clone()));
                    }
                }
            }
            // Back at the name a known item left: that item, as Nextcloud's
            // client and Dropbox take a file found again at its path. Its
            // content is read and compared with the base like any change
            // of it; its delete on Hearth, if planned, is planned again.
            if node.is_none()
                && let Some((back, was)) = left.get(&key)
                && *was == kind
            {
                node = Some((*back, dir_rec.mount.clone()));
            }
            let (n, mount) = match node {
                Some(x) => x,
                None => (self.alloc_node(), dir_rec.mount.clone()),
            };
            batch.push(Write::PutNode(n, mount));
            let fresh = LocalRow {
                node: n,
                parent: Some(dir),
                name: e.name.clone(),
                key,
                kind,
                file_id: e.meta.file_id,
                size: if kind == Kind::File { e.meta.size } else { 0 },
                mtime_ns: e.meta.mtime_ns,
                ctime_ns: e.meta.ctime_ns,
                exec: e.meta.exec,
                hash: None,
                birth_ns: e.meta.birth_ns,
            };
            batch.push(Write::PutLocal(fresh));
            batch.push(Write::MarkDirty(n));
            match kind {
                Kind::File => {
                    self.hash_queue.insert(n);
                }
                Kind::Folder => {
                    self.scan_queue.insert(n, true);
                }
            }
        }
        // A folder that was a placeholder, or had a disk mounted on it, and
        // is itself again: what is in it was out of sight meanwhile.
        for n in held_before {
            if seen.contains(&n)
                && let Some(l) = self.store.node(n)?.and_then(|r| r.local)
                && l.kind == Kind::Folder
            {
                self.scan_queue.insert(n, true);
            }
        }
        let in_their_place: BTreeMap<NodeId, InItsPlace> = in_their_place
            .into_iter()
            .filter_map(|(k, what)| by_key.get(&k).map(|n| (*n, what)))
            .collect();
        for c in existing {
            if !seen.contains(&c) {
                if self.is_mount_root(c)? {
                    self.note_root_absent(c, &mut batch)?;
                } else {
                    self.note_missing(c, now);
                    if let Some(m) = self.missing.get_mut(&c) {
                        m.in_its_place = in_their_place.get(&c).copied();
                    }
                }
            }
        }
        self.commit(batch)?;
        Ok(())
    }

    /// The names in folder `dir` (at `path`) that an operation in the
    /// journal is moving an item of the person's to: a move on the disk's
    /// target (a parking name among them) and a two-step rename's middle
    /// name. Read only when the folder holds a moving name, so the common
    /// read pays nothing for it.
    fn moving_names_in_journal(
        &self,
        dir: NodeId,
        path: &LocalPath,
        names: &mut BTreeSet<crate::names::LocalName>,
    ) -> EngineResult<()> {
        for op in self.store.ops()? {
            if op.kind != crate::tree::OpKind::MoveLocal {
                continue;
            }
            if op.target_parent == Some(dir)
                && let Some(n) = &op.target_name
            {
                names.insert(crate::names::LocalName(n.clone().into_bytes()));
            }
            if let Some(aside) = self.store.transfer(op.id)?.and_then(|t| t.aside)
                && aside.parent().as_ref() == Some(path)
                && let Some(n) = aside.file_name()
            {
                names.insert(n.clone());
            }
        }
        Ok(())
    }

    /// Rule 3: a node known by this file id elsewhere, whose old place is
    /// now empty: a file with the birth time it was known by, or, where
    /// either reading has no birth time, the same size and mtime
    /// (`same_file`); a folder with the birth time it was known by, or,
    /// where either reading has no birth time, a known child still inside
    /// (`same_folder`); or, for a folder the disk cannot prove so, the
    /// folder a move of the engine's own in the journal was taking to
    /// this very name (`moved_here_by_the_journal`). `found` is the name
    /// the entry was read under: its key and its path.
    fn find_moved(
        &mut self,
        env: &mut Env<'_>,
        dir: NodeId,
        found: (&crate::names::NameKey, &LocalPath),
        meta: &Meta,
        kind: Kind,
        claimed: &BTreeSet<NodeId>,
    ) -> EngineResult<Option<NodeId>> {
        for c in self.store.nodes_by_file_id(meta.file_id)? {
            if Some(c) == self.root || claimed.contains(&c) {
                continue;
            }
            let Some(l) = self.store.node(c)?.and_then(|r| r.local) else {
                continue;
            };
            if l.kind != kind {
                continue;
            }
            // Never into itself.
            let mut up = Some(dir);
            let mut inside = false;
            while let Some(u) = up {
                if u == c {
                    inside = true;
                    break;
                }
                up = self
                    .store
                    .node(u)?
                    .and_then(|r| r.local)
                    .and_then(|l| l.parent);
            }
            if inside {
                continue;
            }
            let old_empty = if self.missing.contains_key(&c) {
                true
            } else {
                match view::local_path(&self.store, c)? {
                    Some(p) => match self.outside(env)?.fs.stat(&p) {
                        Ok(Some(m)) => m.file_id != meta.file_id,
                        Ok(None) => true,
                        // The system refuses the old place (E88, the
                        // simulator's seed 23371: a file listed `denied`
                        // renamed out of the refused path). The refusal
                        // says nothing of what is there; its folder's
                        // listing does. Taken for "still there", the file
                        // at its new name went up as a new one, and
                        // Hearth's edit came back at the old name.
                        Err(FsError::PermissionDenied) => {
                            !self.folder_lists(env, &p, &l, meta.file_id)?
                        }
                        Err(_) => false,
                    },
                    None => false,
                }
            };
            if !old_empty {
                continue;
            }
            let same = match kind {
                Kind::File => same_file(&l, (meta.birth_ns, meta.size, meta.mtime_ns)),
                Kind::Folder => {
                    self.same_folder(env, &l, dir, meta)?
                        || self.moved_here_by_the_journal(env, &l, dir, found, meta)?
                }
            };
            if same {
                return Ok(Some(c));
            }
        }
        Ok(None)
    }

    /// Whether the folder found under the known folder `l`'s number, at
    /// the name `found` of folder `dir`, is `l` moved there by the engine
    /// itself: a move on the disk in the journal, or a step aside whose
    /// rename was begun (its row names the copy's name from then on,
    /// `op_aside_local`), takes `l`'s node to that
    /// folder and that name, and the folder is the pictured one by the
    /// look every finished rename of the engine's is given
    /// (`folder_known_here`, as `is_the_pictured_item_after_its_rename`).
    ///
    /// The journal is the witness the disk cannot be. The operation's row
    /// was durable before the rename was asked (`Engine::outside`), so a
    /// stop, or a failed call, between the rename and its record leaves
    /// the row, the old name empty and the folder at the target. On a
    /// volume without birth times a folder with no known child inside is
    /// never read as moved (`same_folder`, E36): the old name read as the
    /// person's delete, the target as a new folder, and the folder Hearth
    /// had just moved was deleted on Hearth (E90, the simulator's seed
    /// 93806). A read comes before the operation's next step (after a
    /// start every folder is read first, and the watcher tells of the
    /// engine's own rename), so the read itself must know the move.
    ///
    /// Asked only where `same_folder` could not say (its caller), and only
    /// when the readings do not both hold a birth time: with both, the
    /// birth time has decided, and a later one is a folder made again.
    /// What the folder holds now is read by the step that records the move
    /// (`read_a_folder_known_by_its_number_alone`).
    fn moved_here_by_the_journal(
        &mut self,
        env: &mut Env<'_>,
        l: &LocalRow,
        dir: NodeId,
        found: (&crate::names::NameKey, &LocalPath),
        meta: &Meta,
    ) -> EngineResult<bool> {
        if l.birth_ns.is_some() && meta.birth_ns.is_some() {
            return Ok(false);
        }
        let (key, path) = found;
        let named = self.store.ops_of_node(l.node)?.iter().any(|op| {
            matches!(
                op.kind,
                crate::tree::OpKind::MoveLocal | crate::tree::OpKind::ConflictAsideLocal
            ) && op.target_parent == Some(dir)
                && op
                    .target_name
                    .as_ref()
                    .is_some_and(|n| &crate::names::key_of_str(n, &self.cfg.volume) == key)
        });
        if !named {
            return Ok(false);
        }
        self.folder_the_engine_moved(env, l, path, meta)
    }

    /// Whether the folder at `path` is the pictured folder `l`, asked
    /// where a row in the journal says the engine itself was moving `l`
    /// to `path`: `folder_known_here`, with one difference. A mount's
    /// folder noted gone from its old name by an earlier read
    /// (`absent_roots`) was seen missing because the engine moved it, not
    /// because the person removed it, so the note does not count against
    /// the folder the row names. With it, an empty share's folder found
    /// at the target was refused as "made after it was seen missing", and
    /// the mount stopped, listed, over the engine's own rename (the
    /// review of E90, finding 4). Found so, the folder is planned again
    /// and read through, as one found back at its own place is.
    ///
    /// A question with effects: for a folder noted gone and found here
    /// it takes the note away, marks the node and queues its read. It is
    /// asked only where finding the folder is to have those effects (the
    /// read's journal rule, the move's step, the hold of `settle_missing`),
    /// never just to see.
    pub(super) fn folder_the_engine_moved(
        &mut self,
        env: &mut Env<'_>,
        l: &LocalRow,
        path: &LocalPath,
        meta: &Meta,
    ) -> EngineResult<bool> {
        let noted_gone = self.absent_roots.remove(&l.node);
        let known = self.folder_known_here(env, l, path, meta)?;
        if noted_gone {
            if known {
                self.scan_queue.insert(l.node, true);
                self.commit(vec![Write::MarkDirty(l.node)])?;
            } else {
                self.absent_roots.insert(l.node);
            }
        }
        Ok(known)
    }

    /// The folder a move of the engine's own in the journal took the
    /// missing node `n` into, when the item stands there now: the row's
    /// target holds the item itself, by the look the move's step gives it
    /// (`is_the_item_this_move_renamed`). Such an item is not confirmed
    /// gone by the quiet period (`settle_missing`): that folder is read,
    /// and the read finds it (a file by its size and time, a folder by
    /// the journal's witness). Confirmed by the clock alone, news of the
    /// folder left that came before news of the folder entered (the
    /// watcher tells one folder at a time) turned the engine's own rename
    /// into a delete on Hearth, of a file as of a folder, on every volume
    /// (the review of E90, finding 5). With nothing of the item at the
    /// target, the row changes nothing: the person removed the item
    /// before the move was made, and the quiet period decides as ever.
    fn moved_to_by_the_journal(
        &mut self,
        env: &mut Env<'_>,
        n: NodeId,
    ) -> EngineResult<Option<NodeId>> {
        let Some(l) = self.store.node(n)?.and_then(|r| r.local) else {
            return Ok(None);
        };
        for op in self.store.ops_of_node(n)? {
            if op.kind != crate::tree::OpKind::MoveLocal {
                continue;
            }
            let (Some(folder), Some(name)) = (op.target_parent, &op.target_name) else {
                continue;
            };
            let Some(dir) = view::local_path(&self.store, folder)? else {
                continue;
            };
            let to = dir.join(&crate::names::LocalName::from_str_nfc(name));
            if let Some(m) = self.outside(env)?.fs.stat(&to).ok().flatten()
                && self.is_the_item_this_move_renamed(env, &l, &to, &m)?
            {
                return Ok(Some(folder));
            }
        }
        Ok(None)
    }

    /// Whether the missing item `n` is held from being confirmed gone
    /// because it stands at the target of its own move in the journal
    /// (`moved_to_by_the_journal`), and what is to be done for it now.
    ///
    /// The hold has a bound on the work it asks (the second reading of
    /// E90, finding 6: asked at every settle, a folder whose listing the
    /// disk refused was queued again for ever, and the engine never
    /// rested nor synced anything else):
    ///
    /// - The folder entered is queued for a read once per missing note.
    /// - While that folder is listed as not readable (`unread`) or stands
    ///   under a moving name, nothing is queued: its read comes by the
    ///   slow timer, a hint, or its leaving the moving name. The item
    ///   stays held, since the look still finds it at the target: no
    ///   delete goes to Hearth for the engine's own rename because a
    ///   folder could not be listed. The folder's own listing says what
    ///   is wrong (I10), and everything else syncs.
    /// - After a read of that folder that was made and left the item
    ///   missing, the hold ends: the read judged what stands at the
    ///   target not to be this item, and the rules as they were decide.
    fn held_at_its_moves_target(
        &mut self,
        env: &mut Env<'_>,
        n: NodeId,
    ) -> EngineResult<HeldAtTarget> {
        let Some(folder) = self.moved_to_by_the_journal(env, n)? else {
            return Ok(HeldAtTarget::No);
        };
        let under_a_moving_name = view::local_path(&self.store, folder)?.is_some_and(|dir| {
            dir.0
                .iter()
                .any(|part| part.as_str().is_some_and(crate::names::is_moving_name))
        });
        if under_a_moving_name || self.unread.contains_key(&folder) {
            return Ok(HeldAtTarget::Waiting);
        }
        match self.missing.get_mut(&n) {
            Some(note) if !note.entered_read => {
                note.entered_read = true;
                Ok(HeldAtTarget::ReadNow(folder))
            }
            _ => Ok(HeldAtTarget::No),
        }
    }

    /// Whether the folder of place `p`, the place of the known item `l`
    /// that the system refused to stat, lists an entry under `l`'s name
    /// numbered `file_id`. A listing that fails says yes: a place that
    /// cannot be read is never taken for empty.
    fn folder_lists(
        &mut self,
        env: &mut Env<'_>,
        p: &LocalPath,
        l: &LocalRow,
        file_id: crate::ids::FileId,
    ) -> EngineResult<bool> {
        let Some(dir) = p.parent() else {
            return Ok(true);
        };
        let Ok(entries) = self.outside(env)?.fs.list_dir(&dir) else {
            return Ok(true);
        };
        Ok(entries.iter().any(|e| {
            e.meta.file_id == file_id
                && name_key(&e.name, &self.cfg.volume).as_ref() == Some(&l.key)
        }))
    }

    /// Whether a folder found at a new place under the file id of node
    /// `l.node` is that folder (3.4 rule 3, E36, as the plan has it at
    /// Hearth 517c4d97). With a birth time on both readings, the birth
    /// time decides alone: the same one is the same folder wherever its
    /// children went (turning `A/B` into `B/A` moves `A` and keeps its
    /// id, shares and versions); another is a reused inode, a delete and
    /// a creation. With none on either side (a system that keeps none, or
    /// a picture from before birth times were stored), a known child must
    /// still be inside. A child that moved out is never evidence: after a
    /// reuse it would hand a deleted folder's shares to a new one.
    fn same_folder(
        &mut self,
        env: &mut Env<'_>,
        l: &LocalRow,
        dir: NodeId,
        meta: &Meta,
    ) -> EngineResult<bool> {
        match (l.birth_ns, meta.birth_ns) {
            (Some(known), Some(found)) => Ok(same_birth(known, found)),
            _ => self.folder_still_holds_a_child(env, l.node, dir, meta),
        }
    }

    /// A known child of folder `c` is inside the folder found at a new
    /// place (with the found folder's name not yet known, the check looks
    /// in every entry of `dir` with the folder's file id).
    fn folder_still_holds_a_child(
        &mut self,
        env: &mut Env<'_>,
        c: NodeId,
        dir: NodeId,
        meta: &Meta,
    ) -> EngineResult<bool> {
        // Any known child inside the found folder (under any name: it may
        // have been renamed too) will do.
        let known = self.known_children(c)?;
        if known.is_empty() {
            return Ok(false);
        }
        let Some(dir_path) = (if Some(dir) == self.root {
            Some(LocalPath::root())
        } else {
            view::local_path(&self.store, dir)?
        }) else {
            return Ok(false);
        };
        let Ok(entries) = self.outside(env)?.fs.list_dir(&dir_path) else {
            return Ok(false);
        };
        for e in entries {
            if e.meta.file_id == meta.file_id
                && let Ok(inside) = self.outside(env)?.fs.list_dir(&dir_path.join(&e.name))
                && inside.iter().any(|x| is_known_child(&known, &x.meta))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn mark_missing(&mut self, n: NodeId, now: i64) -> EngineResult<()> {
        if self.is_mount_root(n)? {
            self.absent_roots.insert(n);
        } else {
            self.note_missing(n, now);
        }
        Ok(())
    }

    /// Every queued folder has been read: the missing items confirmed
    /// gone (the module's header says when) lose their local picture, and
    /// so does everything below them, deepest first; a mount's root below
    /// is kept (and its mount left alone), and so are the folders above.
    /// True when something was settled or a full scan was queued.
    fn settle_missing(&mut self, env: &mut Env<'_>) -> EngineResult<bool> {
        let now = self.timeline.now(env.clock);
        if self.missing.is_empty() || self.missing_rest.is_some_and(|r| now < r.until_ns) {
            return Ok(false);
        }
        self.missing_rest = None;
        let mut gone = Vec::new();
        let mut undecided = false;
        // Where the engine's own move took an item read missing: read
        // there before anything is confirmed (`moved_to_by_the_journal`).
        let mut entered = Vec::new();
        let mut due = self.due_missing(now);
        let held = self.behind_a_placeholder(&mut due)?;
        if self.hold_behind_placeholders(held, now)? {
            return Ok(true);
        }
        if due.is_empty() {
            self.missing_rests(now)?;
            return Ok(false);
        }
        if self.some_folder_is_unread()? {
            let due: Vec<NodeId> = due.into_iter().map(|(n, _)| n).collect();
            let worked = self.hold_missing(&due, now)?;
            if !worked && !self.unread.is_empty() {
                self.missing_rests(now)?;
            }
            return Ok(worked);
        }
        // Items held at their own move's target wait for a step of the
        // journal, which no note of a rest hears of.
        let mut waits_for_a_step = false;
        for (n, scanned) in due {
            match self.held_at_its_moves_target(env, n)? {
                HeldAtTarget::ReadNow(folder) => {
                    entered.push(folder);
                    continue;
                }
                HeldAtTarget::Waiting => {
                    waits_for_a_step = true;
                    continue;
                }
                HeldAtTarget::No => {}
            }
            if scanned {
                if self.only_scans_confirm && self.asks_for_another_scan(n)? {
                    undecided = true;
                } else {
                    gone.push(n);
                }
            } else if self.only_scans_confirm
                || self.missing.get(&n).is_some_and(|m| m.must_scan)
                || self.held_elsewhere(n)?
            {
                undecided = true;
            } else {
                gone.push(n);
            }
        }
        let reads = !entered.is_empty();
        for folder in entered {
            self.scan_queue.entry(folder).or_insert(false);
        }
        if undecided
            && self.only_scans_confirm
            && self.next_confirm_scan_ns.is_some_and(|t| now < t)
        {
            // The last such scan has only just ended: the items wait
            // (`next_missing_confirm_ns` wakes for them), with whatever
            // else goes missing meanwhile.
            undecided = false;
        }
        if undecided && self.a_folder_is_about_to_move(now)? {
            (undecided, waits_for_a_step) = (false, true);
        }
        if undecided {
            // Settling runs only with the queue empty, so no full scan is
            // under way: this one begins after every such item went
            // missing, and decides it when it ends.
            self.queue_full_scan();
            self.confirming_scan = true;
        }
        if gone.is_empty() {
            if !(undecided || reads || waits_for_a_step) {
                self.missing_rests(now)?;
            }
            return Ok(undecided || reads);
        }
        // I6: what a read missed is taken as gone only from the root set
        // up. A read of a subfolder never looks at the marker, so a root
        // replaced meanwhile (a restored copy without the item) would
        // otherwise drop pictures the real root still holds, and the next
        // plan would delete them on Hearth (review 2026-11-29, finding 3).
        // On a root that is not ours the engine pauses, the missing items
        // kept as they are.
        if !self.root_is_ours(env)? {
            return Ok(true);
        }
        let Some(listed) = self.hold_what_may_stand_elsewhere(env, &mut gone, now)? else {
            return Ok(undecided || reads);
        };
        if gone.is_empty() {
            if !(listed || undecided || reads || waits_for_a_step) {
                self.missing_rests(now)?;
            }
            return Ok(listed || undecided || reads);
        }
        self.confirm_gone(gone)
    }

    /// The missing items whose time has come, each with whether a full scan
    /// that began after it went missing has ended.
    fn due_missing(&self, now: i64) -> Vec<(NodeId, bool)> {
        let quiet = secs(self.cfg.missing_confirm_s);
        self.missing
            .iter()
            .map(|(&n, m)| (n, self.full_scans_done > m.scans_begun, m))
            .filter(|(_, scanned, m)| {
                // One quiet period from the scan's end, where hints can be
                // late, else from the moment it went missing or not at all.
                let from = match m.scanned_ns {
                    Some(ended) if self.only_scans_confirm => ended,
                    _ if *scanned => return true,
                    _ => m.since_ns,
                };
                now >= from.saturating_add(quiet)
            })
            .map(|(n, scanned, _)| (n, scanned))
            .collect()
    }

    /// Takes from the missing items `due` those that are a placeholder now
    /// or stood in a folder that is one, each with that item or folder.
    /// Another program turned the item into one where it stands (a cloud
    /// drive that keeps the folder, data deduplication): the person deleted
    /// nothing, so nothing is deleted on Hearth, for as long as it stands
    /// there. The same where a link, a special file or a mounted disk stands
    /// in the item's place. What Hearth itself has deleted goes at once
    /// where a link stands, for nothing is under it. A placeholder is the
    /// item itself, and under a mounted disk the old files are still there:
    /// forgotten, they would go up again as new ones, so they wait and are
    /// deleted once they can be seen.
    fn behind_a_placeholder(
        &self,
        due: &mut Vec<(NodeId, bool)>,
    ) -> EngineResult<Vec<(NodeId, NodeId, InItsPlace)>> {
        let mut held = Vec::new();
        if !self.missing.values().any(|m| m.in_its_place.is_some()) {
            return Ok(held);
        }
        for (n, scanned) in std::mem::take(due) {
            let mut cur = Some(n);
            let mut top = None;
            while let Some(c) = cur {
                if let Some(what) = self.missing.get(&c).and_then(|m| m.in_its_place) {
                    top = Some((c, what));
                    break;
                }
                let local = self.store.node(c)?.and_then(|r| r.local);
                cur = local.and_then(|l| l.parent);
            }
            let deleted_on_hearth = self
                .store
                .node(n)?
                .is_some_and(|r| r.synced.is_some() && r.remote.is_none());
            match top {
                Some((top, what)) if what != InItsPlace::Link || !deleted_on_hearth => {
                    held.push((n, top, what));
                }
                _ => due.push((n, scanned)),
            }
        }
        Ok(held)
    }

    /// Holds and lists the items `behind_a_placeholder` found. True when a
    /// listing was written.
    fn hold_behind_placeholders(
        &mut self,
        held: Vec<(NodeId, NodeId, InItsPlace)>,
        now: i64,
    ) -> EngineResult<bool> {
        let mut words = Vec::new();
        for (n, top, what) in held {
            self.mark_held(&[n]);
            let (at, its) = if n == top {
                ("it".to_owned(), "its place".to_owned())
            } else {
                let at = view::local_path(&self.store, top)?.map_or_default(|p| p.display());
                (format!("{at:?}"), format!("the place of {at:?}"))
            };
            let why = match what {
                InItsPlace::Placeholder => format!(
                    "another program, such as data deduplication, holds what is in {at} now"
                ),
                InItsPlace::Link => format!("a symbolic link stands in {its}"),
                InItsPlace::Special => {
                    format!("a mounted disk or a special file stands in {its}")
                }
            };
            words.push((n, why));
        }
        self.list_held(words, now)
    }

    /// The missing items `gone` are gone from the device: they lose their
    /// local picture, with everything below them.
    fn confirm_gone(&mut self, gone: Vec<NodeId>) -> EngineResult<bool> {
        let mut batch = Vec::new();
        let mut removed = BTreeSet::new();
        for n in gone {
            self.leave_missing(n, &mut batch)?;
            self.remove_local_subtree(n, &mut batch, &mut removed)?;
        }
        // The pictures are still in the store here (the batch is not
        // written yet), so each item's last place can be asked.
        for n in &removed {
            if self.deleted_in_a_departed_folder(*n)? {
                batch.push(Write::DelSynced(*n));
            }
        }
        self.commit(batch)?;
        Ok(true)
    }

    /// Takes from `gone` what is not to be confirmed now: what stands where
    /// nothing syncs, which is held and listed, and what was held until now,
    /// for which a new scan decides. True when something was done about
    /// them; None when the look has to wait, and with it every item of
    /// `gone`.
    fn hold_what_may_stand_elsewhere(
        &mut self,
        env: &mut Env<'_>,
        gone: &mut Vec<NodeId>,
        now: i64,
    ) -> EngineResult<Option<bool>> {
        let mut done = false;
        // Any of them may have gone along with an old copy, unseen.
        if let Some(kept) = self.old_copies_to_look_through()?.first() {
            let at = Subject::Path(kept.place.clone());
            let listed = self.store.problem(&at)?.map_or_default(|p| p.reason);
            let why = format!("it may be in {:?}: {listed}", kept.place.display());
            self.mark_held(gone);
            let held: Vec<_> = gone.drain(..).map(|n| (n, why.clone())).collect();
            return Ok(Some(self.list_held(held, now)?));
        }
        if self.something_is_not_scanned()? {
            // A rest between two looks: every read of a folder leads here
            // again. Nothing is decided meanwhile, which costs a delete
            // that wait at most.
            if let Some(next) = self.next_unplaced_look_ns.filter(|t| now < *t) {
                self.missing_rests(now)?;
                if let Some(rest) = &mut self.missing_rest {
                    rest.until_ns = rest.until_ns.min(next);
                }
                return Ok(None);
            }
            done = self.hold_unplaced(env, gone, now)?;
        }
        done |= self.start_again_after_a_hold(gone, now)?;
        Ok(Some(done))
    }

    /// Takes from `gone`, and lists as held, what stands where nothing
    /// syncs (`where_nothing_syncs`). True when a listing was written.
    fn hold_unplaced(
        &mut self,
        env: &mut Env<'_>,
        gone: &mut Vec<NodeId>,
        now: i64,
    ) -> EngineResult<bool> {
        let began = self.timeline.now(env.clock);
        let unplaced = self.where_nothing_syncs(env, gone)?;
        let ended = self.timeline.now(env.clock);
        let gap = ended.saturating_sub(began).max(0).saturating_mul(4);
        let gap = gap.clamp(secs(BETWEEN_LOOKS_S), secs(3600));
        self.next_unplaced_look_ns = Some(ended.saturating_add(gap));
        let mut held = Vec::new();
        gone.retain(|n| {
            let in_the_way = if let Some((at, placeholder)) = unplaced.found.get(n) {
                let moving = |x: &LocalName| x.as_str().is_some_and(crate::names::is_moving_name);
                if at.0.iter().any(moving) {
                    held.push((*n, "it is in a folder this device is moving".to_owned()));
                    return false;
                }
                let why = if *placeholder {
                    "and another program, such as data deduplication, holds what is in it now"
                } else {
                    "where nothing syncs because of the name; rename that"
                };
                format!("it is at {:?}, {why}", at.display())
            } else if let Some((at, why)) = &unplaced.closed {
                format!("it may be in {:?}, which {why}", at.display())
            } else {
                return true;
            };
            held.push((*n, in_the_way));
            false
        });
        let nodes: Vec<NodeId> = held.iter().map(|(n, _)| *n).collect();
        self.mark_held(&nodes);
        self.list_held(held, now)
    }

    /// Whether an item a full scan did not find is to have one more: the
    /// index shows its file id at another node. A read that took the item
    /// for a new one while it went back and forth leaves such a node, and
    /// the next scan, finding that node's place empty too, pairs the item
    /// where it stands. Once for each time it goes missing.
    fn asks_for_another_scan(&mut self, n: NodeId) -> EngineResult<bool> {
        if self.missing.get(&n).is_none_or(|m| m.asked_again) || !self.held_elsewhere(n)? {
            return Ok(false);
        }
        if let Some(m) = self.missing.get_mut(&n) {
            m.asked_again = true;
            m.scanned_ns = None;
            m.scans_begun = self.full_scans_begun;
        }
        Ok(true)
    }

    /// Whether the item `n`, read gone from the disk, is a synced item of
    /// a mount still synced that stood in the folder of a mount that left
    /// (R6): one the person had moved in there, held by that folder (the
    /// ruling of 2026-12-16 on R6, `Planner::plan_node`). Deleted there,
    /// it is not deleted on Hearth: the folder was not synced, and a
    /// delete in it is no more a wish to remove the item everywhere than
    /// the move into it was. Its base goes with its picture, so Hearth's
    /// entry is one the device does not have and comes down again at its
    /// old place (the safe side, as after a lost database, R13). The
    /// departed mount's own items have no base and are not asked about.
    fn deleted_in_a_departed_folder(&self, n: NodeId) -> EngineResult<bool> {
        let Some(rec) = self.store.node(n)? else {
            return Ok(false);
        };
        if rec.synced.is_none() {
            return Ok(false);
        }
        let mounts = self.store.mounts()?;
        if mounts.iter().any(|m| m.id == rec.mount && m.has_left()) {
            return Ok(false);
        }
        let mut cur = rec.local.and_then(|l| l.parent);
        // No tree is deeper than its nodes; the bound only ends a walk
        // through pictures that are not a tree.
        for _ in 0..10_000 {
            let Some(c) = cur else {
                return Ok(false);
            };
            let Some(crec) = self.store.node(c)? else {
                return Ok(false);
            };
            // The departed folder itself, or any folder of a mount that
            // left, wherever it stands (`HELD_IN_A_DEPARTED_FOLDER`).
            if mounts
                .iter()
                .any(|m| m.has_left() && (m.root_node == c || m.id == crec.mount))
                || self
                    .store
                    .problem(&Subject::Node(c))?
                    .is_some_and(|p| p.kind == ProblemKind::MountGone)
            {
                return Ok(true);
            }
            cur = crec.local.and_then(|l| l.parent);
        }
        Ok(false)
    }

    /// An item stops being missing, not yet confirmed: whatever the
    /// planner left waiting for it meanwhile, the item itself included
    /// (`Planner::unconfirmed_on_the_way`), is planned again by its dirty
    /// mark. Also when its local picture went before by another path (a
    /// folder above it retyped, E38's device order): the removal of the
    /// picture wakes it only when there is one to remove, and without this
    /// mark it waited on itself for good, listed `Stuck`.
    pub(super) fn leave_missing(&mut self, n: NodeId, batch: &mut Vec<Write>) -> EngineResult<()> {
        self.missing_rest = None;
        if self.missing.remove(&n).is_some() && self.store.node(n)?.is_some() {
            batch.push(Write::MarkDirty(n));
            self.end_hold(n, batch)?;
        }
        Ok(())
    }

    /// Whether another node's local picture holds a missing node's file
    /// id as rule 3 would pair them: of its kind, for a file or a folder
    /// with its birth time where both have one (`same_file`,
    /// `same_folder`), else, a file, with its size and mtime, or, a folder,
    /// holding one of its known children.
    /// The reads pair such a node when they find it; this asks the
    /// store's (volume, file id) index, without the disk, whether one was
    /// missed. A number merely reused (ext4) does not count.
    fn held_elsewhere(&self, n: NodeId) -> EngineResult<bool> {
        let Some(l) = self.store.node(n)?.and_then(|r| r.local) else {
            return Ok(false);
        };
        for c in self.store.nodes_by_file_id(l.file_id)? {
            if c == n {
                continue;
            }
            let Some(cl) = self.store.node(c)?.and_then(|r| r.local) else {
                continue;
            };
            let pairs = match (l.kind, cl.kind) {
                (Kind::File, Kind::File) => same_file(&l, (cl.birth_ns, cl.size, cl.mtime_ns)),
                (Kind::Folder, Kind::Folder) if l.birth_ns.is_some() && cl.birth_ns.is_some() => {
                    // `l` is the picture of the item that is missing,
                    // `cl` the one a later read wrote. (No scene has a
                    // read miss the pairing of a folder whose birth time
                    // moved back, which is what this asks about; mutant
                    // BT3 survives. The rule is the one of the reads.)
                    l.birth_ns
                        .zip(cl.birth_ns)
                        .is_some_and(|(known, found)| same_birth(known, found))
                }
                (Kind::Folder, Kind::Folder) => {
                    let mut known = BTreeSet::new();
                    for k in self.store.local_children(n)? {
                        if let Some(kl) = self.store.node(k)?.and_then(|r| r.local) {
                            known.insert(kl.file_id);
                        }
                    }
                    let mut holds = false;
                    for k in self.store.local_children(c)? {
                        if let Some(kl) = self.store.node(k)?.and_then(|r| r.local) {
                            holds |= known.contains(&kl.file_id);
                        }
                    }
                    holds
                }
                _ => false,
            };
            if pairs {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// A mount that left has come back at its place (R6): what the scans
    /// hold of its folder being gone from the disk goes, with the pictures
    /// of the folder and of what was in it. The person removed that folder
    /// while it was their own (R6: a left mount's folder is kept and not
    /// synced), or before the mount left, and a mount's listings and holds
    /// end with it (E55); the mount that arrives is a mount without
    /// history, whose folder is made as any arriving mount's. Kept, the
    /// note (`absent_roots`) read as "the person removed this mount's
    /// folder": the arrived share was listed `mount_root_missing` and never
    /// made (the simulator's seed 20645, I8 and I10).
    ///
    /// The folder is also looked for on the disk: removed while the mount
    /// was away and not yet read as gone, it would be noted at the next
    /// read, after the mount is back, and held the same way. A folder that
    /// is on the disk keeps its pictures: it is the mount's again, synced by
    /// content.
    pub(super) fn forget_removed_folder_of_returned_mount(
        &mut self,
        env: &mut Env<'_>,
        root: NodeId,
        batch: &mut Vec<Write>,
    ) -> EngineResult<()> {
        let mut gone = self.absent_roots.remove(&root);
        if !gone && let Some(p) = view::local_path(&self.store, root)? {
            // Gone, or another folder than the one the mount left here
            // (made at its place after that one was removed, and not
            // read since): that one is the person's own, found as new.
            gone = match self.outside(env)?.fs.stat(&p) {
                Ok(None) => true,
                Ok(Some(meta)) => match self.store.node(root)?.and_then(|r| r.local) {
                    Some(l) => {
                        meta.kind != EntryKind::Folder
                            || !self.folder_known_here(env, &l, &p, &meta)?
                    }
                    None => false,
                },
                Err(_) => false,
            };
        }
        if !gone {
            return Ok(());
        }
        let mut all = true;
        let mut removed = BTreeSet::new();
        for c in self.store.local_children(root)? {
            all &= self.remove_local_subtree(c, batch, &mut removed)?;
        }
        // The same doubt as at the read that finds the folder gone (E100):
        // an item of another mount among them keeps no base either.
        self.drop_bases_of_other_mounts_items(root, &removed, batch)?;
        // A mount's folder inside it keeps its picture (its own mount
        // decides it), and then so does this one, above it.
        if all && self.store.node(root)?.is_some_and(|r| r.local.is_some()) {
            batch.push(Write::DelLocal(root));
        }
        batch.push(Write::MarkDirty(root));
        Ok(())
    }

    /// The pictures of what stood in the folder of the mount `root` have
    /// just been dropped (`freed`), because that folder is gone from the
    /// disk: the base goes too for every item among them that is not the
    /// mount's own (an item of another mount that the person had moved
    /// in, its move not yet on Hearth).
    ///
    /// Such an item is not covered by the mount's base, and with its
    /// picture gone it would read as deleted by the person and be deleted
    /// on Hearth, which nobody asked (E100). Whether the person deleted
    /// it with the folder or carried it elsewhere, the drop cannot know,
    /// so its base goes with its picture: Hearth's entry is then one the
    /// device does not have, and comes down again at its place (the safe
    /// side of that doubt, as after a lost database, R13). If the item
    /// stands elsewhere on the disk, the read of that place finds it as
    /// the person's new item.
    ///
    /// The one function for the three places that drop a mount's
    /// pictures for a folder gone: the read that finds it gone or
    /// replaced (the E70 path of `scan_folder`), a mount come back whose
    /// folder was removed meanwhile
    /// (`forget_removed_folder_of_returned_mount`; the review of E100,
    /// finding 1: there the delete still went out), and a mount that left
    /// whose folder is found gone (`note_root_absent`; its second
    /// reading, finding 7: the same).
    fn drop_bases_of_other_mounts_items(
        &self,
        root: NodeId,
        freed: &BTreeSet<NodeId>,
        batch: &mut Vec<Write>,
    ) -> EngineResult<()> {
        let mount = self.store.node(root)?.map(|r| r.mount);
        for n in freed {
            if let Some(rec) = self.store.node(*n)?
                && Some(&rec.mount) != mount.as_ref()
                && rec.synced.is_some()
            {
                batch.push(Write::DelSynced(*n));
            }
        }
        Ok(())
    }

    /// Post-order removal; returns whether `n`'s picture was removed.
    pub(super) fn remove_local_subtree(
        &mut self,
        n: NodeId,
        batch: &mut Vec<Write>,
        removed: &mut BTreeSet<NodeId>,
    ) -> EngineResult<bool> {
        if removed.contains(&n) {
            return Ok(true);
        }
        if self.is_mount_root(n)? {
            self.note_root_absent(n, batch)?;
            return Ok(false);
        }
        let mut all = true;
        for c in self.store.local_children(n)? {
            all &= self.remove_local_subtree(c, batch, removed)?;
        }
        if !all {
            return Ok(false);
        }
        if self.store.node(n)?.and_then(|r| r.local).is_some() {
            batch.push(Write::DelLocal(n));
            batch.push(Write::MarkDirty(n));
        }
        self.hash_queue.remove(&n);
        removed.insert(n);
        Ok(true)
    }

    /// Hashes one file at rest: its metadata must be the same before and
    /// after the read (3.3), else it is tried again, and listed as still
    /// being written after a few tries.
    fn hash_file(&mut self, env: &mut Env<'_>, n: NodeId) -> EngineResult<()> {
        // With no file of it on the disk there is nothing to read, and the
        // refusal of its read, if one was noted, is over.
        let Some(l) = self.store.node(n)?.and_then(|r| r.local) else {
            self.refused_reads.remove(&n);
            return Ok(());
        };
        if l.kind != Kind::File {
            self.refused_reads.remove(&n);
            return Ok(());
        }
        // What stands at its path may be another item, whose bytes are not
        // this one's. Found again, it is read then.
        if self.is_below_a_missing_item(n)? {
            return Ok(());
        }
        let Some(path) = view::local_path(&self.store, n)? else {
            return Ok(());
        };
        let now = self.timeline.now(env.clock);
        let before = match self.outside(env)?.fs.stat(&path) {
            Ok(Some(m)) if m.kind == EntryKind::File => m,
            Ok(_) | Err(FsError::NotFound) => {
                if let Some(p) = l.parent {
                    self.scan_queue.entry(p).or_insert(false);
                }
                return Ok(());
            }
            Err(FsError::RootUnavailable) => {
                self.root_away_hashing(n);
                return Ok(());
            }
            Err(FsError::PermissionDenied) => return self.read_refused(n, now),
            Err(_) => {
                self.retry_hash(n, now)?;
                return Ok(());
            }
        };
        let hash = match read_hash(self.outside(env)?, &path, before.size, self.cfg.range_size) {
            Ok(h) => h,
            Err(FsError::RootUnavailable) => {
                self.root_away_hashing(n);
                return Ok(());
            }
            Err(FsError::PermissionDenied) => return self.read_refused(n, now),
            Err(FsError::InUse) => return self.read_in_use(n, now),
            Err(_) => {
                self.retry_hash(n, now)?;
                return Ok(());
            }
        };
        let after = self.outside(env)?.fs.stat(&path).ok().flatten();
        if after.as_ref() != Some(&before) {
            self.retry_hash(n, now)?;
            return Ok(());
        }
        let mut row = l.clone();
        row.file_id = before.file_id;
        row.size = before.size;
        row.mtime_ns = before.mtime_ns;
        row.ctime_ns = before.ctime_ns;
        row.exec = before.exec;
        row.hash = Some(hash);
        self.hash_tries.remove(&n);
        self.refused_reads.remove(&n);
        self.in_use.remove(&n);
        let mut b = vec![Write::PutLocal(row), Write::MarkDirty(n)];
        // A file that keeps changing stays listed until it is in sync
        // (`Engine::changed_again`).
        if !self.keeps_changing(n) {
            self.clear_problem(n, &mut b)?;
        }
        self.commit(b)?;
        Ok(())
    }

    /// The root went while a folder was to be read (E21): the engine
    /// pauses (I6), and the read stays queued, with its depth, for when
    /// the root is back. A start after `resume` also scans everything,
    /// so nothing hinted while the root was away depends on a watcher
    /// event that may never come.
    fn root_away_keeping(&mut self, dir: NodeId, recursive: bool) {
        self.scan_queue
            .entry(dir)
            .and_modify(|r| *r |= recursive)
            .or_insert(recursive);
        self.pause = Some(PauseReason::RootUnavailable);
    }

    /// The root went while a file was to be hashed (E21): the engine
    /// pauses, the hash stays queued, and the missing root does not
    /// count as a try of a file that keeps changing.
    fn root_away_hashing(&mut self, n: NodeId) {
        self.hash_queue.insert(n);
        self.pause = Some(PauseReason::RootUnavailable);
    }

    /// The writes that move what is listed by path below folders that
    /// moved, each `(from, to)` a folder's old place and its new one: one
    /// moved by the engine (E53, `op_move_local`), or those one read finds
    /// moved by the person (G12). A listing follows its item (I10). Where
    /// several moves cover one listing (a folder moved, and in the same
    /// moment a folder inside it moved out), the deepest folder's move is
    /// the item's: the listing goes where that folder is now, once (review
    /// 2026-12-01 delta, H1: each move applied on its own left a copy of it
    /// below the outer folder's new place, where nothing is). The read of
    /// each folder at `to`, queued with its move, lists what it finds there
    /// afresh.
    ///
    /// What is listed by node below a moved folder is decided again (its
    /// node marked dirty): a listing says why an item cannot sync where it
    /// was, and a move can end that reason, as a folder Hearth moved out
    /// of a read-only team folder into home ends `read_only_create` for
    /// what the person made in it (the simulator's seed 22949). Nothing of
    /// the item's own rows changes with its folder's move, so without this
    /// it stayed listed and unsent for good. One mark per move: it cannot
    /// repeat without a new move.
    pub(super) fn listings_after_folder_moves(
        &self,
        moves: &[(LocalPath, LocalPath)],
        batch: &mut Vec<Write>,
    ) -> EngineResult<()> {
        if moves.is_empty() {
            return Ok(());
        }
        for p in self.store.problems()? {
            let at = match &p.subject {
                Subject::Path(at) => at,
                Subject::Node(n) => {
                    // The store still has the item at its old place: the
                    // move's own writes are in the batch, not yet applied.
                    if let Some(at) = view::local_path(&self.store, *n)?
                        && moves
                            .iter()
                            .any(|(from, _)| at.0.len() > from.0.len() && at.0.starts_with(&from.0))
                    {
                        batch.push(Write::MarkDirty(*n));
                    }
                    continue;
                }
            };
            let deepest = moves
                .iter()
                .filter(|(from, _)| at.0.starts_with(&from.0))
                .max_by_key(|(from, _)| from.0.len());
            if let Some((from, to)) = deepest
                && let Some(now_at) = at.moved(from, to)
            {
                batch.push(Write::DelProblem(p.subject.clone()));
                batch.push(Write::PutProblem(crate::tree::ProblemRow {
                    subject: Subject::Path(now_at),
                    ..p
                }));
            }
        }
        Ok(())
    }

    /// The system refused the engine reading a file (E22): it is listed at
    /// once, its picture keeps no hash (so the planner never takes it for
    /// clean), and it is read again on the slow timer and whenever its
    /// folder is read, until it is read or gone. Not a try of a file that
    /// keeps changing: the refusal says nothing about that.
    fn read_refused(&mut self, n: NodeId, now: i64) -> EngineResult<()> {
        self.hash_tries.remove(&n);
        self.refused_reads.insert(n);
        let w = self.problem_write(
            Subject::Node(n),
            ProblemKind::Denied,
            "the system refused access to this item: it is read again when it may be".into(),
            now,
        )?;
        self.commit(vec![w])
    }

    /// Another program holds a file open so that it cannot be read (3.10's
    /// "in use"): the first time it is read again with the next turn of
    /// the hash queue, like a file still being written, and at the second
    /// in a row it is listed `in_use` and read again on the slow timer and
    /// whenever its folder is read, as a refused read is (E22). Its
    /// picture keeps no hash meanwhile, so it is never planned as clean.
    /// Not a try of a file that keeps changing.
    fn read_in_use(&mut self, n: NodeId, now: i64) -> EngineResult<()> {
        let count = self.in_use.entry(n).or_insert(0);
        *count = count.saturating_add(1);
        if *count < super::exec::IN_USE_BEFORE_LISTING {
            self.hash_queue.insert(n);
            return Ok(());
        }
        self.hash_tries.remove(&n);
        self.refused_reads.insert(n);
        let w = self.problem_write(
            Subject::Node(n),
            ProblemKind::InUse,
            "in use by another program: tried again when it may be free".into(),
            now,
        )?;
        self.commit(vec![w])
    }

    /// Folders whose read the disk refused (`unread`) go back into the
    /// scan queue: the slow timer's turn for them. They stay in `unread`
    /// until a read succeeds, which takes their listing away.
    pub(super) fn read_unread_again(&mut self) {
        for (&dir, &recursive) in &self.unread {
            self.scan_queue
                .entry(dir)
                .and_modify(|r| *r |= recursive)
                .or_insert(recursive);
        }
        // And the files the system refused (E22).
        self.hash_queue.extend(self.refused_reads.iter().copied());
    }

    /// E39 and E47, the lead's rulings: on the slow timer, a write on the
    /// disk that the disk refused for its access rules (listed `denied`) is
    /// looked at again on the disk alone, with no request to Hearth: a
    /// download of a file Hearth has, or the removal of one Hearth no
    /// longer has. The folder of its place is listed, the place looked at,
    /// and the folder's permission read (`Fs::may_write_in`). Only when all
    /// three allow it is the item woken (planned again), and its listing
    /// ends with the denial it reported: the item is decided afresh, and
    /// listed again if the write is refused again. So a place still closed
    /// costs no request at a settled point (R46), and one opened again with
    /// no watcher event is tried within one slow period, not at the full
    /// rescan hours later.
    ///
    /// The listing goes here, not when the write is done, because a listed
    /// item is one that cannot sync to every other decision
    /// (`Planner::cannot_sync`): an item whose new name it holds is listed
    /// `name_clash` against it, and an item that waits for that one keeps
    /// it from moving, so the write never came and the `denied` listing
    /// stood for good after the denial ended (the simulator's seed 23803:
    /// two files whose names another device swapped, the edited one denied
    /// here).
    ///
    /// Files the system refused the engine reading (`refused_reads`) and
    /// folders it refused listing (`unread`) are not looked at here: they
    /// are read again on the same timer (`read_unread_again`), and a read
    /// that succeeds wakes what waits in the folder.
    ///
    /// Any disk error leaves the item listed as it is, for the next period
    /// or a read of its folder; the root's absence is the scanner's to
    /// find (I6), not this look's.
    pub(super) fn wake_denied_writes(&mut self, env: &mut Env<'_>) -> EngineResult<()> {
        if self.root.is_none() {
            return Ok(());
        }
        let mut batch = Vec::new();
        let mounts = self.mounts_by_id()?;
        for p in self.store.problems()? {
            let Subject::Node(n) = p.subject else {
                continue;
            };
            if p.kind != ProblemKind::Denied
                || self.unread.contains_key(&n)
                || self.missing.contains_key(&n)
            {
                continue;
            }
            // Left to its read only while there is a file to read.
            if self.refused_reads.contains(&n)
                && self.store.node(n)?.is_some_and(|r| r.local.is_some())
            {
                continue;
            }
            let open = if let Some(place) = self.denied_place(&mounts, n)? {
                place_open(self.outside(env)?, &place)
            } else if let Some(place) = self.denied_new_folder(n)? {
                place_seen(self.outside(env)?, &place)
            } else {
                continue;
            };
            if open {
                batch.push(Write::DelProblem(Subject::Node(n)));
                batch.push(Write::MarkDirty(n));
            }
        }
        self.commit(batch)
    }

    /// The place of a new folder of the person's that is listed `denied`:
    /// not on Hearth and with no base, its making there was given up
    /// because the disk refused the look at it. (A new file's refused read
    /// has a note of its own, `refused_reads`.) No other timer comes for
    /// it, and it can hold up the folder it is in: Hearth had put a file
    /// in that folder's place, the folder stayed for the listed one in it,
    /// and the listed one waited for the folder, both listed for good after
    /// the denial had ended (the simulator's seed 217048).
    fn denied_new_folder(&self, n: NodeId) -> EngineResult<Option<(LocalPath, LocalPath)>> {
        let new = self.store.node(n)?.is_some_and(|r| {
            r.remote.is_none()
                && r.synced.is_none()
                && r.local.is_some_and(|l| l.kind == Kind::Folder)
        });
        if !new {
            return Ok(None);
        }
        let path = view::local_path(&self.store, n)?;
        Ok(path.and_then(|p| p.parent().map(|folder| (folder, p))))
    }

    /// Where the write waiting for `n` acts on the disk: the folder and the
    /// path in it. A removal (the device holds a synced item Hearth no
    /// longer has, E47) acts at the item's own place. A download acts at
    /// the file's own place when the device holds it (a replace swaps
    /// there), else at Hearth's place (`hearth_place`). A folder of
    /// Hearth's the device does not hold is made at Hearth's place too, a
    /// mount's own folder at its mount's path (E81). None for an item with
    /// no such write to wait for (nothing on Hearth, a folder the device
    /// holds, or Hearth's the content the device holds as synced, so the
    /// refusal was of something else), or whose folder the device does
    /// not hold. `mounts` as `hearth_place` takes them.
    fn denied_place(
        &self,
        mounts: &BTreeMap<MountId, MountRow>,
        n: NodeId,
    ) -> EngineResult<Option<(LocalPath, LocalPath)>> {
        let Some(rec) = self.store.node(n)? else {
            return Ok(None);
        };
        if rec.remote.is_none() && rec.local.is_some() && rec.synced.is_some() {
            let Some(path) = view::local_path(&self.store, n)? else {
                return Ok(None);
            };
            return Ok(path.parent().map(|folder| (folder, path)));
        }
        let Some(remote) = rec.remote.as_ref() else {
            return Ok(None);
        };
        if rec.local.is_some() {
            let synced_etag = rec.synced.as_ref().and_then(|b| b.remote_etag.as_ref());
            if remote.kind == Kind::Folder || synced_etag == remote.etag.as_ref() {
                return Ok(None);
            }
            let Some(path) = view::local_path(&self.store, n)? else {
                return Ok(None);
            };
            return Ok(path.parent().map(|folder| (folder, path)));
        }
        let Some(place) = self.hearth_place(mounts, &rec)? else {
            return Ok(None);
        };
        let Some(folder_node) = place.parent else {
            return Ok(None);
        };
        let Some(folder) = view::local_path(&self.store, folder_node)? else {
            return Ok(None);
        };
        let path = folder.join(&LocalName::from_str_nfc(&place.name));
        Ok(Some((folder, path)))
    }

    /// Hearth's place of a node on the device (`view::remote_place`): the
    /// node of its parent and its name, a mount's root at its mount's
    /// path. None before the sync root is known, or where the folder
    /// above is not held. `mounts` is the store's mounts by id
    /// (`mounts_by_id`), read once by a caller that asks of many nodes.
    fn hearth_place(
        &self,
        mounts: &BTreeMap<MountId, MountRow>,
        rec: &crate::tree::NodeRecord,
    ) -> EngineResult<Option<view::Place>> {
        let Some(root) = self.root else {
            return Ok(None);
        };
        Ok(view::remote_place(
            &self.store,
            mounts,
            root,
            &self.cfg.volume,
            rec,
        )?)
    }

    /// The store's mounts by id, as `hearth_place` reads them.
    fn mounts_by_id(&self) -> EngineResult<BTreeMap<MountId, MountRow>> {
        Ok(self
            .store
            .mounts()?
            .into_iter()
            .map(|m| (m.id.clone(), m))
            .collect())
    }

    /// Whether a second item at the name key `key` in the folder `dir` is
    /// the device's own spelling beside Hearth's (E40): the key is held by
    /// an item Hearth has, and the folder's mount takes no new items from
    /// this device.
    fn yields_to_hearths_spelling(
        &self,
        dir: NodeId,
        key: &crate::names::NameKey,
        mounts: &[crate::tree::MountRow],
    ) -> EngineResult<bool> {
        let Some(holder) = self.store.local_child_by_key(dir, key)? else {
            return Ok(false);
        };
        let Some(rec) = self.store.node(holder)? else {
            return Ok(false);
        };
        Ok(rec.remote.is_some()
            && mounts
                .iter()
                .find(|m| m.id == rec.mount)
                .is_some_and(|m| !m.perms.allows(crate::ids::Perms::CREATE)))
    }

    fn retry_hash(&mut self, n: NodeId, now: i64) -> EngineResult<()> {
        let tries = self.hash_tries.entry(n).or_insert(0);
        *tries += 1;
        if *tries >= self.cfg.hash_attempts {
            self.hash_tries.remove(&n);
            let w = self.still_changing(n, now)?;
            self.commit(vec![w])?;
        } else {
            self.hash_queue.insert(n);
        }
        Ok(())
    }
}

/// Whether an entry read inside a folder (`found`) is one of the items the
/// tree knows in it (`known`): the evidence that a folder without a birth
/// time is the known folder (3.4 rule 3, E36; `Engine::folder_known_here`).
/// The child's number alone is no evidence: where a folder and what it held
/// were deleted, the volume gives their freed numbers to what is made next,
/// so a new file in the folder made again can hold a deleted child's number
/// (it did, in the scene of seed 20837 without birth times). A file must
/// also be the known file by `same_file`; a folder child has nothing more
/// to compare here than its kind and number.
fn is_known_child(known: &[LocalRow], found: &Meta) -> bool {
    known.iter().any(|k| {
        k.file_id == found.file_id
            && match (k.kind, &found.kind) {
                (Kind::File, EntryKind::File) => {
                    same_file(k, (found.birth_ns, found.size, found.mtime_ns))
                }
                (Kind::Folder, EntryKind::Folder) => true,
                _ => false,
            }
    })
}

/// Whether an entry read inside a folder bears the name of one of the
/// items the tree knows in it, as the volume compares names, whatever
/// its kind: the other evidence that a folder without a birth time is
/// the known folder (`Engine::folder_known_here`). A save by replacement
/// keeps the name and changes the number; an edit in place keeps both
/// and changes the size and the time; a retype (a file removed and a
/// folder made at its name, or the reverse) keeps the name and changes
/// the number and the kind. Each is an ordinary act of the person's
/// and none is the folder made again (the simulator's seeds 20506 and
/// 20794). A name the volume's rules give no key (not UTF-8) is never
/// a synced item's.
fn has_known_name(known: &[LocalRow], found: &DirEntry, rules: &VolumeRules) -> bool {
    name_key(&found.name, rules).is_some_and(|key| known.iter().any(|k| k.key == key))
}

/// Whether a file found at a new place under the file id of the known file
/// `l` is that file (3.4 rule 3). With a birth time on both readings, the
/// birth time decides alone, as for a folder (E36): the same one is the same
/// file, edited or not, and a reused inode has a new one. So a file edited
/// and moved while nothing watched stays one node (both / move is cell C,
/// then upload); read as a delete and a creation, it was uploaded new and
/// the entry the web had renamed was deleted on Hearth (E67). With no birth
/// time on either reading, the size and the mtime must be the known ones,
/// so that a reused inode never makes a delete and an unrelated new file a
/// move.
///
/// `found` is the reading as (birth time, size, mtime): from the disk when
/// a read finds it (`find_moved`), or another node's local picture when the
/// store is asked whether a missing file is held elsewhere
/// (`held_elsewhere`); both pair by this one rule.
/// Whether an item found under a known item's number, with the birth
/// time `found`, is that item and not another made under the number
/// since: its birth time is the known one, or EARLIER.
///
/// A file system hands a freed number to a new item, which is born when
/// it is made, so later than the item it replaces: only a later birth
/// time says "made again". An earlier one is the same item whose birth
/// time was moved: APFS sets it back to the modification time when that
/// is set to before it (`touch -t`, `rsync -t`, archive tools; measured
/// on a real volume, 2026-12-05). Read as another item, a share whose
/// folder was touched so stopped, listed `mount_root_missing`, and a
/// file touched and renamed went up as a new file. The picture takes
/// the earlier value with the scanner's ordinary write, so a second
/// move back is judged from it.
///
/// The limit (docs/core-design.md, limit 7): an item removed and made
/// again under its number after the clock was set back past the old
/// item's birth reads as the old one.
pub(super) fn same_birth(known: i64, found: i64) -> bool {
    found <= known
}

pub(super) fn same_file(l: &LocalRow, found: (Option<i64>, u64, i64)) -> bool {
    let (birth_ns, size, mtime_ns) = found;
    match (l.birth_ns, birth_ns) {
        (Some(known), Some(now)) => same_birth(known, now),
        _ => l.size == size && l.mtime_ns == mtime_ns,
    }
}

/// The local picture from a directory entry, keeping the known hash when
/// the metadata the scanner compares has not changed.
fn local_row(
    n: NodeId,
    parent: Option<NodeId>,
    name: &LocalName,
    key: crate::names::NameKey,
    kind: Kind,
    meta: &Meta,
    old: &LocalRow,
) -> LocalRow {
    let unchanged = old.file_id == meta.file_id
        && old.size == meta.size
        && old.mtime_ns == meta.mtime_ns
        && old.ctime_ns == meta.ctime_ns;
    LocalRow {
        node: n,
        parent,
        name: name.clone(),
        key,
        kind,
        file_id: meta.file_id,
        size: if kind == Kind::File { meta.size } else { 0 },
        mtime_ns: if kind == Kind::File {
            meta.mtime_ns
        } else {
            old.mtime_ns
        },
        ctime_ns: if kind == Kind::File {
            meta.ctime_ns
        } else {
            old.ctime_ns
        },
        exec: meta.exec,
        hash: if unchanged && kind == Kind::File {
            old.hash
        } else {
            None
        },
        birth_ns: meta.birth_ns,
    }
}

/// Reads a whole file through the disk interface and hashes it.
pub(super) fn read_hash(
    env: &mut Env<'_>,
    path: &LocalPath,
    size: u64,
    piece: u64,
) -> Result<crate::ids::Hash, FsError> {
    let mut h = crate::ids::ContentHasher::new();
    let mut off = 0u64;
    while off < size {
        let want = piece.min(size - off);
        let bytes = env.fs.read(path, off, want)?;
        if bytes.is_empty() {
            break;
        }
        off += bytes.len() as u64;
        h.update(&bytes);
    }
    Ok(h.finish())
}

/// Whether the disk lets the engine see the item at a place again: all
/// that sending it to Hearth needs (`denied_new_folder`).
fn place_seen(env: &mut Env<'_>, (folder, path): &(LocalPath, LocalPath)) -> bool {
    env.fs.list_dir(folder).is_ok() && matches!(env.fs.stat(path), Ok(Some(_)))
}

/// E39's and E47's look at a refused write's place, on the disk alone: the
/// folder can be listed, the place in it looked at, and the folder's
/// permission lets entries be made and removed there. Any error is a no:
/// the item stays listed.
fn place_open(env: &mut Env<'_>, (folder, path): &(LocalPath, LocalPath)) -> bool {
    env.fs.list_dir(folder).is_ok()
        && env.fs.stat(path).is_ok()
        && env.fs.may_write_in(folder) == Ok(true)
}
