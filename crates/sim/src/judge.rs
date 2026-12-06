//! The world's judge: the simulator's own checks of the guarantees, made
//! from what the simulated disk, the simulated Hearth and the requests
//! show, beside the engine's own guarantee functions and the reference
//! model.
//!
//! Why a judge of its own: the engine's functions compare the engine's
//! account of itself, and the model does not judge every run. Each check
//! here reads the world (files on the disk, entries on Hearth, requests on
//! the link) and uses the engine's observation only where the guarantee
//! itself speaks of what the engine recorded (I2's "recorded as synced",
//! I5's recorded hash, I10's listings, whose truth is then checked against
//! the world).
//!
//! Invariants:
//!
//! - Every check returns `Found` values with fields; none reads a
//!   sentence, its own or another judge's.
//! - Every exception a check makes is written at the check with the plan's
//!   section or the ruling that allows it (3.17, R1 to R41). An exception
//!   with no such source is a defect.
//! - A check never changes the world. What it must remember between steps
//!   (`Witness`) is derived from the world alone: requests answered,
//!   people's acts, faults that happened.
//! - Folders: a folder's move (`ifSeq`) is guarded by the simulated
//!   Hearth's own check of the condition (R27), which the server's table
//!   tests cover; I3 here judges what happens to file contents, those
//!   inside a deleted folder included.
//!
//! Where each guarantee is judged, by whom, is the table in docs/sim.md
//! ("Where each guarantee is checked").

use std::collections::{BTreeMap, BTreeSet};

use hearth_sync_core::Config;
use hearth_sync_core::engine::PauseReason;
use hearth_sync_core::fs::layout;
use hearth_sync_core::guarantees::DiskFile;
use hearth_sync_core::ids::{Hash, Kind};
use hearth_sync_core::ignore::IgnoreRules;
use hearth_sync_core::names::{ENGINE_DIR, LocalPath, TEMP_SUFFIX};
use hearth_sync_core::observe::{NodeView, Observation, ProblemView};
use hearth_sync_core::tree::{ProblemKind, Side as TreeSide};
use unicode_normalization::UnicodeNormalization;

use crate::disk::{RootState, SimDisk};
use crate::hearth::{Hearth, MountDef, Refusal, name_refusal};
#[cfg(test)]
use crate::link::Removed;
use crate::link::{Logged, Outcome, WriteFacts};
use crate::scenario::Act;
use crate::volume::VolumeKind;

/// One thing the world's judge found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The guarantee (`Finding::guarantee`).
    pub guarantee: &'static str,
    /// The path concerned, if one is.
    pub path: Option<String>,
    /// For people.
    pub detail: String,
}

fn found(guarantee: &'static str, path: Option<String>, detail: String) -> Found {
    Found {
        guarantee,
        path,
        detail,
    }
}

// ----- the engine's own places ---------------------------------------------

/// Whether a path is inside the engine's folder of recovered contents
/// (`.hearthsync/recovered/`, R52): what a crash and a lost database left
/// in the temporary places, kept and listed.
#[must_use]
pub fn in_recovered(p: &LocalPath) -> bool {
    p.0.len() >= 2 && p.0[0].0 == ENGINE_DIR.as_bytes() && p.0[1].0 == b"recovered"
}

/// Whether a path is inside the engine's temp folder.
#[must_use]
pub fn in_tmp(p: &LocalPath) -> bool {
    p.0.len() >= 2 && p.0[0].0 == ENGINE_DIR.as_bytes() && p.0[1].0 == b"tmp"
}

/// Whether a path's last name is a temp name beside a target
/// (`*.hearthtmp`).
#[must_use]
pub fn is_temp_name(p: &LocalPath) -> bool {
    p.file_name()
        .is_some_and(|n| n.0.ends_with(TEMP_SUFFIX.as_bytes()))
}

/// Whether a path is the engine's own (its folder, or a temp name): not a
/// "real name" a person sees.
#[must_use]
pub fn engine_path(p: &LocalPath) -> bool {
    p.0.first().is_some_and(|n| n.0 == ENGINE_DIR.as_bytes())
        || p.0.iter().any(|n| n.0.ends_with(TEMP_SUFFIX.as_bytes()))
}

/// Whether a file on a disk holds bytes that were a person's file on that
/// device: it is at a real name, or it is in one of the engine's places
/// and has been at a real name before (a replaced or removed file waiting
/// for its check, or one recovered after a crash).
///
/// A file the engine made itself in its temp places and that never was at
/// a real name (a download in progress, whole or not) is no saved content
/// of this device: the plan's section 2 defines "saved" as the content of
/// a file inside a synced folder observed at rest. This is the one rule
/// both the world's I1 and the model's temporary places use, so a
/// download just begun (an empty temp file) is never taken for a kept
/// copy of the empty file.
#[must_use]
pub fn holds_saved_content(disk: &SimDisk, f: &DiskFile) -> bool {
    !engine_path(&f.path) || disk.was_at_real_name(f.file_id.id)
}

/// Which of a disk's `files` (as it lists them now) lie in the engine's
/// own places and hold bytes once a person's (`holds_saved_content`), by
/// file id. Taken before a step: a file the step removes can no longer be
/// asked afterwards, and it is exactly the removed one I1 is about.
#[must_use]
pub fn held_saved_content(disk: &SimDisk, files: &[DiskFile]) -> BTreeSet<u128> {
    files
        .iter()
        .filter(|f| engine_path(&f.path) && disk.was_at_real_name(f.file_id.id))
        .map(|f| f.file_id.id)
        .collect()
}

/// A person's own file at an engine name, as it was before a step: its
/// path and content (`SimDisk::persons_at_engine_name`, MQ5).
pub type PersonsFile = (LocalPath, Hash);

/// The files of a disk that are a person's own at an engine name, by file
/// id. Taken before a step, like `held_saved_content`: what the step does
/// to them is the question.
#[must_use]
pub fn persons_at_engine_names(disk: &SimDisk, files: &[DiskFile]) -> BTreeMap<u128, PersonsFile> {
    files
        .iter()
        .filter(|f| disk.persons_at_engine_name(&f.path))
        .map(|f| (f.file_id.id, (f.path.clone(), f.hash)))
        .collect()
}

// ----- what the judge remembers of one device --------------------------------

/// What the world showed about one device, kept between steps.
#[derive(Clone, Debug, Default)]
#[allow(clippy::struct_excessive_bools)] // four separate facts, each set by one kind of event
pub struct Witness {
    /// The mounts of kind `external` or `remote` (by their ids, which stay
    /// when the operator moves a mount) that this
    /// device's person allowed to sync (sync-api.md 4, `prompt: ask`);
    /// until then the device holds nothing of them and no settled point
    /// compares them.
    pub allowed_mounts: BTreeSet<String>,
    /// Items (file ids) last seen at a real name inside a mount of kind
    /// `external` or `remote`: when the engine takes one off the disk it
    /// goes to the computer's trash (`outside_removals_trashed`).
    outside_items: BTreeSet<u128>,
    /// Files (file ids) the person moved into an `external` or `remote`
    /// mount from elsewhere on the device, while Hearth holds no entry at
    /// their place there: still home's entry until the engine carries the
    /// move across the edge, so not yet among `outside_items`.
    moved_in_unsent: BTreeSet<u128>,
    /// Files (file ids) last seen at a real name outside every `external`
    /// and `remote` mount: one found inside such a mount later was moved
    /// in from there (`moved_in_unsent`).
    home_items: BTreeSet<u128>,
    /// The database was deleted after a crash since the last settled
    /// point, so a crash may have left an operation in its swap window
    /// with nothing naming it any more (R24 (e)): until the next settled
    /// point a content found only in `recovered/` may be the double
    /// fault's.
    lost_after_crash: bool,
    /// The process died since the last settled point.
    crashed: bool,
    /// Contents a person's own act removed or replaced on this device.
    person_removed: BTreeSet<Hash>,
    /// Contents not recorded as synced that an engine step took away from
    /// every real name, with the step: each must be back at a real name,
    /// or on Hearth, at the next settled point (I2).
    window: BTreeMap<Hash, u64>,
    /// Paths (as given in the scenario) a standing fault of this device
    /// covered since the last settled point, with how: denied (`deny`)
    /// or held open by another program (`in-use`). A listing `denied` is
    /// true only for the first, `in_use` only for the second.
    blocked: BTreeMap<String, BTreeSet<Blocked>>,
    /// The files that were at or below those paths when the fault was
    /// set, by file id, with how: an item the engine listed while it was
    /// blocked may have been moved since, with its folder.
    blocked_files: BTreeMap<u128, BTreeSet<Blocked>>,
    /// A read was altered (in flight or on disk), or a file changed while
    /// it was read, since the last settled point.
    altered: bool,
    /// Upload sessions whose finish Hearth refused for the target or the
    /// conditions (404, 409, 412) and that the device has not aborted
    /// since, each with the path it was writing (R26).
    refused_finishes: BTreeMap<String, Option<String>>,
    /// At some point the process died, the database was deleted, or the
    /// disk was cut off (a power cut, the root pulled out): from then on
    /// a file may lie in the engine's temporary places that no operation
    /// of its journal names (an unlink the cut undid, an operation the
    /// lost database held), which is what `recovered` lists.
    restarted: bool,
    /// Every content the device's disk held at some moment of the run,
    /// in any place: R27's second rule speaks of "a content both sides
    /// had", which the device may have had before the step that records
    /// it (the bytes an upload read, changed by the person before its
    /// finish: `races/upload-edit-12`).
    disk_ever: BTreeSet<Hash>,
    /// Contents of items listed `no_trash` that the person pressed
    /// "Remove" on since the last settled point: from then to the next
    /// settled point the engine may remove them for good (3.7, R52).
    removed_by_choice: BTreeSet<Hash>,
    /// The paths (NFC, as the scenario gave them) a person's act on this
    /// device took an item away from since the last settled point: a
    /// delete, a rename's or move's old place, a retype. A folder this
    /// device deletes on Hearth must be at or below one of them
    /// (`folder_deletes_follow_a_person`). With `moved_from` and `put`, it
    /// starts again when the base is lost (`base_lost`).
    taken_away: BTreeSet<String>,
    /// Of those, the places a person's move or rename took an item from
    /// (NFC): the item itself lives on at its new place, so a delete of
    /// its entry on Hearth is no act of the person's (the lead's ruling
    /// on E36).
    moved_from: BTreeSet<String>,
    /// Paths a new file's write (a create, a copy, an upload's start) was
    /// refused 409 `exists` for, with no read of Hearth since
    /// (`planned_again_after_exists`).
    exists_refused: BTreeSet<String>,
    /// Paths (NFC) whose item this device's person changed in content or
    /// place, or whose change by the web or another device this device
    /// heard of (`unheard`), since its last confirmation of a mass change
    /// (`mass_change_window`, MQ12).
    changed_since_confirmed: BTreeSet<String>,
    /// Paths (NFC) whose item the web or another device changed in
    /// content or place on Hearth, of which this device has not yet heard:
    /// they join `changed_since_confirmed` at its next answer from
    /// Hearth's feed or listing (`changes`, `tree`, `entry`). The lead's
    /// ruling on quick 20619 (2026-12-05): an approved item counts afresh
    /// only from the moment the device has heard of the change; what it
    /// carries out under the approval before that is covered.
    unheard: Vec<String>,
    /// Of those, the ones the device has heard of since its last settled
    /// point (`unheard` drained by a feed's answer): a file the web or
    /// another device moved out of its mount is no file that is to stay
    /// from then on, carried out or not (`files_to_stay`; the lead's ruling
    /// (a) on R1's line, 2026-12-05).
    heard: BTreeSet<String>,
    /// The lead's ruling on R-E2EE-MOVE (review 2026-12-01 P11): the
    /// synced items this device moved into a top folder refused
    /// `e2ee_required`, as the last settled point found them waiting, by
    /// the engine's node: Hearth's entry and its path there. While the item
    /// still waits, the entry stays exactly where it was on Hearth unless
    /// somebody else acted on it (`e2ee_moves_kept`).
    e2ee_waiting: BTreeMap<u64, (u64, String)>,
    /// Paths (NFC) somebody other than this device's person acted on
    /// since the last settled point: the web's person and the other
    /// devices' (`others_acted`); `others_acted_everywhere` for an
    /// operator's act, which may touch anything.
    others_acted: BTreeSet<String>,
    /// An operator's act since the last settled point.
    others_acted_everywhere: bool,
    /// The mounts (by their identity, `MountDef::id`) whose folder this
    /// device's person deleted or made a file, or deleted or retyped a
    /// folder above, while the mount was there, since the device's history
    /// last began. What `MountRootMissing` stands on (the lead's rulings
    /// after E56 and of 2026-12-02, docs/model-needs.md): the device
    /// leaves the folder removed and lists the mount at its place on
    /// Hearth, wherever Hearth moves it, until its history ends (a lost
    /// database, a replaced root confirmed: R5, I12; `base_lost`). What
    /// the person puts at the place since is theirs and ends nothing. A
    /// rename or move of the folder is not a removal: the folder is the
    /// device's end of a pair (`mount_root`).
    mounts_folder_removed: BTreeSet<String>,
    /// The folders (disk items) this device's person made or moved into
    /// place, and of them those the device came to know as a mount's
    /// folder: one that stood at a present mount's place, empty, at a
    /// settled point (the lead's ruling on E49: "an empty one becomes its
    /// root"). A device whose history was lost is not judged by
    /// `mount_places_kept` (`history_lost`).
    person_folders: BTreeSet<u128>,
    known_mount_folders: BTreeSet<u128>,
    /// The mounts (ids) present by the last answer to `mounts` this
    /// device received: the mount as the device last knew it. A removal
    /// of a mount's folder is judged against this, not against Hearth's
    /// history (the lead on quick 20837, 2026-12-04: a device offline
    /// across a share's leave and return was never told it was away, so
    /// the folder its person removed was a present mount's).
    told_present: BTreeSet<String>,
    /// The folder (disk item) this device held as each mount's own, by
    /// the mount's id: the one that stood at the mount's place, the
    /// mount's and not the person's (`is_mount_folder`), at a settled
    /// point or when the person moved it from there. What tells a moved
    /// mount's folder (`mount_root`), a departed mount's (`MountGone`
    /// where another mount is placed since) and a mount's folder waiting
    /// at its old place (`mount_place_taken`) from any other folder (the
    /// delta review of 2026-12-04, B2a and B2b). Ends with the device's
    /// own record (`base_lost`) and is kept through a restore of Hearth,
    /// as what `MountRootMissing` stands on is.
    mount_folders: BTreeMap<String, u128>,
    /// The mounts (ids) whose folder, as `mount_folders` held it, the
    /// person deleted and whose number the volume gave to a folder the
    /// person made since (`person_new_folder`), with that number. On a
    /// volume without birth times nothing tells that folder from the
    /// mount's (`made_again_under_its_number`). Ends as `mount_folders`.
    made_again: BTreeMap<String, u128>,
    /// The device's history was lost since its start (a lost database, a
    /// restore, a confirmed replaced root): which folders it knew is not
    /// the world's to say any more.
    history_lost: bool,
    /// The paths (NFC) a person's act on this device put an item at since
    /// the last settled point: a creation, a new folder, a copy's or a
    /// rename's target, a retype.
    put: BTreeSet<String>,
    /// Hearth's entry ids at the last settled point, by path as this
    /// device's volume compares names (`key`): what a person's delete
    /// since took away, by entry (`folder_deletes_keep_what_f_keeps`).
    /// Only what the device held as synced: none inside a mount it did
    /// not sync then (`settled`).
    settled_ids: BTreeMap<String, u64>,
    /// The same ids by Hearth's own path (NFC): two entries one volume key
    /// holds (a name clash, one of them listed) are told apart here, where
    /// `settled_ids` keeps one of them (`regressions/sim-a-folder-delete-
    /// keeps-what-the-device-did-not-sync` on APFS: "Straße" and "STRAẞE").
    settled_exact: BTreeMap<String, u64>,
    /// The paths whose denial (`deny`, `read-only`) ended, each with the
    /// device's time it ended at (`denial_ended`), until denied again:
    /// a `denied` listing there must go by the engine's slow look at the
    /// latest (E39, E47; the lead's ruling on M7, 2026-12-06).
    denials_ended: BTreeMap<String, i64>,
    /// The places (NFC, as the listing gave them) of the items this
    /// device listed as ones it does not sync at the moment its person
    /// took away a folder above them (`unsynced_below_taken`): a name it
    /// cannot hold, the second of a name clash, an end-to-end folder, a
    /// place not selected. The plan's 3.17, R21 part 3: what a device
    /// does not hold as synced it does not delete on Hearth, and the
    /// folders above it stay too, so F keeps them
    /// (`folder_deletes_keep_what_f_keeps`). Starts again with
    /// `taken_away`.
    unsynced_when_taken: BTreeSet<String>,
    /// R1's count since the last confirmation of a mass change, or since
    /// the engine's first start: per mount and side (`"device"` or
    /// `"hearth"`), the files the engine removed or replaced there (by
    /// the item on the device, by entry id on Hearth: one file counts
    /// once, whatever happened to it), the most synced
    /// files the mount had meanwhile, and whether the crossing was found
    /// already (`mass_change_window`).
    mass: BTreeMap<(String, &'static str), MassCount>,
    /// The crossings the person said "go on" to, each with the files it
    /// approved, that the engine has not acted on yet. A confirmation
    /// starts a count again only when the engine took it: at the first
    /// file it then removes or replaces there (`mass_restart_answered`).
    /// An engine that asks again for the same mount and side before that
    /// did not take the approval (`Engine::approve_mass_change` approves
    /// one plan by its token; a plan that changed meanwhile is not it),
    /// and the count stands (`mass_asked`; the review of 2026-12-04, F2:
    /// the world restarted on every answer, and made up for it by adding
    /// the ended window to every later pause's bound).
    mass_answered: BTreeMap<(String, &'static str), (u64, BTreeSet<String>, i64)>,
    /// The device's time (ns) at the last step that began with a removal of
    /// that mount and side waiting in the journal (`journal_waiting`).
    mass_waited: BTreeMap<(String, &'static str), i64>,
    /// The last of Hearth's refusals for a lock, a quota, an infection or
    /// a scanner that is down that this device RECEIVED for a write at
    /// each of Hearth's paths (NFC), with the owner whose quota the write
    /// counted against and the device's time (ns) it came at; gone once a
    /// write there is carried out. The reason of a listing is the refusal
    /// the device last received for the item, true until its retry is
    /// due (R46), whatever Hearth would answer meanwhile (the lead on
    /// quick 21545, 2026-12-04).
    refusals_received: BTreeMap<String, (Refusal, String, i64)>,
    /// The last `no_permission` refusal this device received for a write
    /// at each of Hearth's paths (NFC); gone once a write there is
    /// carried out. A `read_only` listing is true by such a refusal only
    /// until the answer to `mounts` that must follow it (the lead's rule
    /// for the final set, 2026-12-05, on races/rights-edit-*-back; R46
    /// as written, docs/decisions.md 2026-12-05): a 403 against rights
    /// the device holds has the mounts read again, once, and from that
    /// answer on the rights decide. A second 403 after the answer
    /// confirmed the rights stands until a write there is carried out
    /// (no timer, no further read). Never bounded by the slow timer.
    no_permission_received: BTreeMap<String, NoPermission>,
    /// The device's time (ns) at its last judged step.
    now_ns: i64,
    /// The device's history was lost at some point of the run: its
    /// database (a crash with the database deleted), or Hearth's (a
    /// restore, a rebuilt instance), after which the engine resyncs
    /// without history (I12, R22). From then on a transient name of this
    /// device's making is an ordinary name to it (R53 point 6): it may be
    /// recorded as synced, and stay on Hearth unlisted.
    swap_names_ordinary: bool,
    /// Contents of downloads altered in flight whose answer carried no
    /// hash (R19; `Link::take_unverified`), for the whole run: I8 takes
    /// such a content on the device as Hearth's while Hearth knows no hash
    /// of the entry (etag and size stand in), and holds the device to
    /// Hearth's bytes once it does (the repair).
    pub unverified: BTreeSet<Hash>,
    /// Contents whose read a `bitrot` fault altered, on any device, for
    /// the whole run (R19-local, the lead's ruling on quick 23208).
    pub bitrot_read: BTreeSet<Hash>,
}

/// A `no_permission` refusal (403) the device received for a write at
/// one of Hearth's paths (`Witness::no_permission_received`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct NoPermission {
    /// An answer to `mounts` came after it: the device has read the
    /// rights again since, and they decide from then on.
    answered: bool,
    /// It came after such an answer to a refusal of the same item: the
    /// server refused a write the rights just read allow. The engine
    /// lists it and leaves it to a change (docs/decisions.md,
    /// 2026-12-05), so it stands whatever is read later.
    second: bool,
}

impl NoPermission {
    /// The refusal is still a reason for a `read_only` listing: no answer
    /// to `mounts` has come since, or it is a second one.
    fn stands(self) -> bool {
        !self.answered || self.second
    }
}

/// A crossing a confirmation answers (`pause_is_due`): the mount, the
/// side, how many files it approves, and which (keys as `MassCount::items`).
pub type Approved = (String, &'static str, u64, BTreeSet<String>);

/// The key of a synced file in R1's count on this side: the device's node
/// on the device's side, Hearth's entry on Hearth's.
fn mass_key(n: &NodeView, side: &str) -> Option<String> {
    if side == "device" {
        Some(format!("node {}", n.node.0))
    } else {
        n.remote.as_ref().map(|r| r.id.0.clone())
    }
}

/// R1's line for a mount and side, read at every step (the lead's rulings
/// on the mass-change guard, 2026-12-05): the files that are to stay. The
/// mount's synced files now, with every file this window has already
/// removed or replaced counted as there (it was when the count began:
/// ruling (b), 400 files, 49 gone, 50 more planned is 99 against 100), less
/// the files an approval is still removing, and less the files the web or
/// another device moved out of the mount once the device has heard of the
/// move, carried out or not (ruling (a)).
/// The mount a node's synced base lies in: the mount of the top of its
/// synced tree (its synced parents followed up). The lead's rulings on
/// R1's line (2026-12-05, F1 and the model's eleventh review, finding 5):
/// the line counts the files whose synced base is in the mount's synced
/// tree; a move heard into the mount and not followed yet is not in the
/// new mount's line. None for a node with no synced base, or a chain
/// that does not end.
fn synced_mount<'o>(obs: &'o Observation, n: &'o NodeView) -> Option<&'o str> {
    n.synced.as_ref()?;
    let mut cur = n;
    for _ in 0..=obs.nodes.len() {
        // A folder above with no synced base (a mount's root folder) is
        // the top.
        match cur.synced.as_ref().and_then(|s| s.parent) {
            Some(p) => cur = obs.node(p)?,
            None => return Some(cur.mount.0.as_str()),
        }
    }
    None
}

fn files_to_stay(
    w: &Witness,
    hearth: &Hearth,
    obs: &Observation,
    mount: &str,
    side: &str,
    c: Option<&MassCount>,
) -> u64 {
    let moved_out_heard = |n: &NodeView| {
        let elsewhere = n
            .remote
            .as_ref()
            .and_then(|r| r.id.0.parse::<u64>().ok())
            .and_then(|e| hearth.path_of(e))
            .and_then(|at| hearth.split_path(&at).map(|(m, _)| m.id != mount))
            .unwrap_or(false);
        let at = n.local_path.as_ref().map(LocalPath::display);
        elsewhere
            && at.is_some_and(|at| {
                let nfc: String = at.nfc().collect();
                w.heard.iter().any(|h| within(&nfc, h))
            })
    };
    let mut there: BTreeSet<String> = obs
        .nodes
        .iter()
        .filter(|n| n.synced.as_ref().is_some_and(|s| s.kind == Kind::File))
        // In the mount's synced tree, and still in the mount: a move out
        // the engine knows of (the person's, or one heard from Hearth:
        // ruling (a), both sides) takes a file out of the line.
        .filter(|n| n.mount.0 == mount && synced_mount(obs, n) == Some(mount))
        .filter(|n| !moved_out_heard(n))
        .filter_map(|n| mass_key(n, side))
        .collect();
    let Some(c) = c else {
        return there.len() as u64;
    };
    there.extend(c.items.iter().cloned());
    let still_removing = c.approved_items.difference(&c.items).count() as u64;
    (there.len() as u64).saturating_sub(still_removing)
}

/// The mounts and sides with an operation in the journal that would
/// remove or replace one of their files (on the device's side `Download`,
/// `DeleteLocal`, `RemoveLocalFolder`; on Hearth's `Upload`, `DeleteRemote`,
/// `DeleteRemoteFolder`) that no approval of that mount and side covers:
/// review-core13 F1/F2 and the lead's ruling N3 (2026-12-05, in its
/// words): a count does not run out while counted, unapproved changes of
/// it wait in the journal; an approval ends by its quiet day even if the
/// removals it approved still wait (then the question is asked again).
fn journal_waiting(w: &Witness, obs: &Observation) -> BTreeSet<(String, &'static str)> {
    use hearth_sync_core::tree::OpKind;
    let approved = |k: &(String, &'static str), item: &str| {
        w.mass
            .get(k)
            .is_some_and(|c| c.approved_items.contains(item))
            || w.mass_answered
                .get(k)
                .is_some_and(|(_, items, _)| items.contains(item))
    };
    obs.ops
        .iter()
        .filter_map(|op| {
            let side = match op.kind {
                OpKind::Download | OpKind::DeleteLocal | OpKind::RemoveLocalFolder => "device",
                OpKind::Upload | OpKind::DeleteRemote | OpKind::DeleteRemoteFolder => "hearth",
                _ => return None,
            };
            let n = obs.node(op.node)?;
            let k = (n.mount.0.clone(), side);
            match mass_key(n, side) {
                Some(item) if approved(&k, &item) => None,
                _ => Some(k),
            }
        })
        .collect()
}

/// R1's quiet end (option (b)) as review-core13 F1/F2 rules it: a quiet
/// day from the later of the count's last change carried out (the world
/// counts a file when its removal is carried out) and the last step that
/// found a removal of that mount and side waiting in the journal
/// (`waited`): a count never runs out while its removals wait.
fn quiet_since(last: Option<i64>, waited: Option<i64>, now_ns: i64) -> bool {
    match last.max(waited) {
        Some(since) => now_ns - since >= QUIET_DAY_NS,
        None => false,
    }
}

/// One mount and side's count in R1's window (`Witness::mass`).
#[derive(Clone, Debug, Default)]
struct MassCount {
    /// The files removed or replaced so far.
    items: BTreeSet<String>,
    /// Of those, the ones whose content or place another side changed
    /// after the confirmation that opened the window: a new decision,
    /// never covered by what it approved (the lead's ruling on MQ12).
    fresh: BTreeSet<String>,
    /// The crossing was reported.
    found: bool,
    /// The files (keys as `items`) the confirmation that opened the window
    /// approved: those the world's count found still to come on this side
    /// when the pause was answered (`pause_is_due`). Another file removed
    /// or replaced in the window is a new decision, counted afresh (the
    /// lead's ruling MQ12, by identity); one of them not yet carried out is
    /// no file that is to stay (`files_to_stay`).
    approved_items: BTreeSet<String>,
    /// How many files the confirmation that opened the window approved
    /// for this mount and side: the plan the person waved through may
    /// carry them out.
    approved: u64,
    /// The device's time on (ns) at the last removal or replace counted
    /// here: a window ends after a quiet day of it (`QUIET_DAY_NS`).
    last_ns: Option<i64>,
    /// Files the person edited on this device while Hearth's replace of
    /// them was already waiting on Hearth (`Witness::edited_over_waiting`):
    /// the device may have planned and counted that replace before it saw
    /// the edit, and such a count is not taken back when the edit is
    /// then kept aside as a conflict copy (the lead's ruling, as for
    /// quick 21253, 2026-12-05: R1's count is made from what the device
    /// knows when it plans, and errs toward asking). So they may be
    /// counted; the world's bound allows them (`world_mass_count`).
    could: BTreeSet<String>,
}

/// R1 as the owner chose it (option (b), "fewer questions"): a mount and
/// side's count also ends after at least 86,400 s with no removal or
/// overwrite counted there, measured in elapsed time (never by wall-clock
/// differences: a skew or a jump of the device's clock ends nothing). A
/// slow delete spread over more than a quiet day is not one mass change;
/// one within the window still is. The elapsed time is the device's time
/// on (`SimClock::on_time_ns`): across a `reboot` only the time it was
/// running counts. A pause already asking never runs out: that is the
/// paused engine's own judge (`paused_step`: it stays paused).
const QUIET_DAY_NS: i64 = 24 * 3600 * 1_000_000_000;

impl Witness {
    /// A person's act on the device removed or replaced these contents.
    pub fn person_removed(&mut self, hashes: impl IntoIterator<Item = Hash>) {
        self.person_removed.extend(hashes);
    }

    /// A person saved this content on the device (again): it is no longer
    /// "removed by the person".
    pub fn person_saved(&mut self, h: Hash) {
        self.person_removed.remove(&h);
    }

    /// A standing fault covers a path of this device, with these files
    /// at or below it.
    pub fn blocked(&mut self, path: &str, files: impl IntoIterator<Item = u128>, how: Blocked) {
        self.blocked.entry(path.to_owned()).or_default().insert(how);
        for f in files {
            self.blocked_files.entry(f).or_default().insert(how);
        }
    }

    /// Whether a standing fault of kind `how` covered one of `paths`, or
    /// the file `file` (by id) since the last settled point.
    ///
    /// Paths are compared as the device's volume compares names, as the
    /// disk applies the fault (quick 111: `deny "d3/readme"` on APFS
    /// covers `d3/README`).
    fn was_blocked<'a>(
        &self,
        kind: VolumeKind,
        how: Blocked,
        paths: impl IntoIterator<Item = &'a String>,
        file: Option<u128>,
    ) -> bool {
        let by_path = paths.into_iter().any(|path| {
            let path = key(kind, path);
            self.blocked
                .iter()
                .any(|(b, hows)| hows.contains(&how) && within(&path, &key(kind, b)))
        });
        by_path
            || file.is_some_and(|f| self.blocked_files.get(&f).is_some_and(|h| h.contains(&how)))
    }

    /// Bytes were altered on their way to the engine.
    pub fn altered(&mut self) {
        self.altered = true;
    }

    /// The process died, or its database was deleted.
    pub fn restarted(&mut self, database_lost: bool) {
        self.restarted = true;
        // What a process knew of its sessions died with it; the new one
        // finds them by asking (10.3), and a lost database knows none.
        self.refused_finishes.clear();
        if database_lost {
            self.lost_after_crash |= self.crashed;
            self.swap_names_ordinary = true;
            self.base_lost();
            // The person's yes to an outside mount was in the database:
            // the new one asks again (4, `prompt: ask`).
            self.allowed_mounts.clear();
        } else {
            self.crashed = true;
        }
    }

    /// The person confirmed a mass change whose crossings are these
    /// (mount, side, files): the count of each crossing it answers starts
    /// again, with the files it approved, once the engine acts on it
    /// (`mass_answered`), and no other count does (the lead's ruling R1W:
    /// a settled point ends nothing either).
    pub fn mass_confirmed(&mut self, approved: &[Approved]) {
        self.changed_since_confirmed.clear();
        for (mount, side, n, items) in approved {
            self.mass_answered
                .insert((mount.clone(), *side), (*n, items.clone(), self.now_ns));
        }
    }

    /// The person edited on this device the synced file `item` ("node
    /// <n>") of this mount while Hearth's replace of it was already
    /// waiting on Hearth (`MassCount::could`).
    pub fn edited_over_waiting(&mut self, mount: &str, item: String) {
        self.mass
            .entry((mount.to_owned(), "device"))
            .or_default()
            .could
            .insert(item);
    }

    /// The engine removes or replaces a file of this mount on this side:
    /// a confirmation waiting there was taken, and its count starts
    /// again with the files the confirmation approved.
    fn mass_restart_answered(&mut self, key: &(String, &'static str)) {
        if let Some((approved, approved_items, _)) = self.mass_answered.remove(key) {
            self.mass.insert(
                key.clone(),
                MassCount {
                    approved_items,
                    approved,
                    ..MassCount::default()
                },
            );
        }
    }

    /// The engine pauses for a mass change: a confirmation still waiting
    /// for a mount and side this pause names approved nothing there (the
    /// engine asks again before it removed anything), and that count
    /// stands as it was.
    pub fn mass_asked(&mut self, p: &PauseReason) {
        let PauseReason::MassChange(v) = p else {
            return;
        };
        for i in &v.items {
            let side = match i.side {
                TreeSide::Local => "device",
                TreeSide::Remote => "hearth",
            };
            self.mass_answered.remove(&(i.mount.0.clone(), side));
        }
    }

    /// Hearth was restored or rebuilt: the device resyncs without history
    /// (R22), and its operations in flight are dropped, a swap of names
    /// among them (R53 point 6).
    ///
    /// What `MountRootMissing` stands on is kept through it (the lead's
    /// ruling on quick 129, 2026-12-04): "A restore of Hearth ends
    /// Hearth's history, not what the device knows of its own person's
    /// acts: a mount listed `mount_root_missing` because the person removed
    /// its folder stays so through a restore, and its folder is not made
    /// again; it ends as docs/model-needs.md says (a lost database, or a
    /// confirmed replaced root)."
    pub fn hearth_history_lost(&mut self) {
        self.swap_names_ordinary = true;
        let removed = std::mem::take(&mut self.mounts_folder_removed);
        let folders = std::mem::take(&mut self.mount_folders);
        let made_again = std::mem::take(&mut self.made_again);
        self.base_lost();
        self.mounts_folder_removed = removed;
        self.mount_folders = folders;
        self.made_again = made_again;
    }

    /// The person confirmed the folder found in the root's place as the
    /// root (plan 3.17, R5): it is synced as after a lost database, and
    /// what the person did on the volume that left is gone with it.
    pub fn root_accepted(&mut self) {
        self.base_lost();
    }

    /// The base this device's sync stood on is gone: its database, Hearth's
    /// history (a restore, a rebuilt instance), or the root itself (R5).
    /// The engine then pairs the disk with Hearth without a base (I12,
    /// R22), and that pairing deletes nothing on either side: an item only
    /// Hearth has is downloaded. So a removal the person made since the
    /// last settled point that had not reached Hearth is no delete any
    /// more, and plan 3.5's F has nothing to apply (quick seeds 20025,
    /// 20049, 20149, 20299, 20333: the folder came back, as R5 and I12
    /// say). What the person does from here on counts again.
    /// So too the removals `MountRootMissing` stands on, where the
    /// device's own record is gone (its database, its root): the engine
    /// then makes a mount's folder again (the lead's ruling after E56).
    /// A restore of Hearth alone keeps them (`hearth_history_lost`).
    ///
    /// And F's premise goes too: Hearth's entries this device held as
    /// synced at the last settled point (`settled_ids`). A removal the
    /// person makes after the loss may come before the engine has paired
    /// the item at all, and then it is no delete either (quick seed 20755
    /// on c176228: the database deleted, then the folder `d3` deleted,
    /// before the new engine's first look at the disk; `d3` came back).
    /// When the new base forms the world cannot see, so F is judged again
    /// from the next settled point.
    fn base_lost(&mut self) {
        self.history_lost = true;
        self.settled_ids.clear();
        self.settled_exact.clear();
        self.mounts_folder_removed.clear();
        self.mount_folders.clear();
        self.made_again.clear();
        self.taken_away.clear();
        self.moved_from.clear();
        self.put.clear();
        self.unsynced_when_taken.clear();
    }

    /// A new engine started on an empty database: its first start, from
    /// which every count of R1 starts.
    pub fn mass_first_start(&mut self) {
        self.mass.clear();
        self.mass_answered.clear();
    }

    /// This device's person changed the content or the place of the item
    /// at this path (others' changes go through `others_changed`).
    pub fn item_changed(&mut self, path: &str) {
        self.changed_since_confirmed.insert(path.nfc().collect());
    }

    /// The web or another device changed the item at this path on Hearth
    /// (content or place): this device hears of it at its next read of
    /// Hearth (`unheard`).
    pub fn others_changed(&mut self, path: &str) {
        self.unheard.push(path.nfc().collect());
    }

    /// The person made a folder, or moved one into place (its disk item).
    /// A folder the device already knew as a mount's stays the mount's
    /// wherever the person moves it back and forth.
    pub fn person_made_folder(&mut self, item: u128) {
        if !self.known_mount_folders.contains(&item) {
            self.person_folders.insert(item);
        }
    }

    /// The person made a new folder (a new folder, or a file made a
    /// folder): a new item of theirs whatever its number. A volume that
    /// gives a freed number to the next new item (ext4) gives the folder
    /// made after a mount's folder was deleted that folder's number, and
    /// the number alone must not make it the mount's (quick 20837 on
    /// 0a9c495, where the world's judge was silent for that reason).
    pub fn person_new_folder(&mut self, item: u128) {
        self.known_mount_folders.remove(&item);
        for (mount, _) in self.mount_folders.iter().filter(|(_, held)| **held == item) {
            self.made_again.insert(mount.clone(), item);
        }
        self.mount_folders.retain(|_, held| *held != item);
        self.person_folders.insert(item);
    }

    /// The folders (disk items) the volume holds now: a folder of the
    /// person's that is gone is forgotten, so that the next folder the
    /// volume gives its number to (ext4 gives a freed number again) is not
    /// read as the person's (the delta review of 2026-12-04, N1: a folder
    /// the engine makes for a mount would be). Told after every act of
    /// the person's and every step of the engine's; a folder removed and
    /// its number given again within one engine step is not seen.
    pub fn folders_now(&mut self, disk: &SimDisk) {
        // A root that is away shows no folder; none is gone for that.
        if disk.root_state() != RootState::Present {
            return;
        }
        let now: BTreeSet<u128> = disk
            .folders()
            .iter()
            .filter_map(|p| disk.item_id(p))
            .collect();
        self.person_folders.retain(|item| now.contains(item));
    }

    /// Somebody other than this device's person (the web, another device)
    /// acted on the item at this path, or, with `None`, an operator acted
    /// (`e2ee_moves_kept` then judges nothing of this period).
    pub fn others_acted(&mut self, path: Option<&str>) {
        match path {
            Some(p) => {
                self.others_acted.insert(p.nfc().collect());
            }
            None => self.others_acted_everywhere = true,
        }
    }

    /// A person's act on the device took the item at this path away
    /// (deleted it, moved or renamed it from there, changed its kind).
    pub fn person_took_away(&mut self, path: &str) {
        self.taken_away.insert(path.nfc().collect());
    }

    /// Whether the folder with this disk item is one the device knows as
    /// a mount's: the engine made it, or it is one the person made that
    /// stood empty at a mount's place at a settled point
    /// (`mount_places_kept`; the lead's ruling on E49).
    #[must_use]
    pub fn is_mount_folder(&self, item: u128) -> bool {
        self.known_mount_folders.contains(&item) || !self.person_folders.contains(&item)
    }

    /// The device received this refusal for a write at Hearth's `path`.
    pub fn refusal_received(&mut self, path: &str, refusal: Refusal, owner: String, now_ns: i64) {
        self.refusals_received
            .insert(path.nfc().collect(), (refusal, owner, now_ns));
    }

    /// Whether the last refusal the device received for a write at
    /// `path`, at a folder above it or (a lock) below it, is one of
    /// `kinds`; with the time it came at.
    /// The denial of `path` ended at the device's time `at_ns`.
    pub fn denial_ended(&mut self, path: &str, at_ns: i64) {
        self.denials_ended.insert(path.nfc().collect(), at_ns);
    }

    /// `path` is denied again: its earlier end no longer counts.
    pub fn denied_again(&mut self, path: &str) {
        let nfc: String = path.nfc().collect();
        self.denials_ended
            .retain(|p, _| !(within(p, &nfc) || within(&nfc, p)));
    }

    /// When the latest denial over `path` (at it or above it) ended.
    fn denial_ended_over(&self, path: &str) -> Option<i64> {
        let nfc: String = path.nfc().collect();
        self.denials_ended
            .iter()
            .filter(|(p, _)| within(&nfc, p))
            .map(|(_, at)| *at)
            .max()
    }

    fn refusal_last_received(&self, path: &str, kinds: &[Refusal]) -> Option<i64> {
        let path: String = path.nfc().collect();
        self.refusals_received
            .iter()
            .filter(|(at, (r, _, _))| {
                kinds.contains(r)
                    && (path == **at
                        || path.starts_with(&format!("{at}/"))
                        || (*r == Refusal::Locked && at.starts_with(&format!("{path}/"))))
            })
            .map(|(_, (_, _, ns))| *ns)
            .max()
    }

    /// The `no_permission` refusals still standing for a write at `path`
    /// or at a folder above it (`NoPermission::stands`).
    fn no_permission_standing(&self, path: &str) -> impl Iterator<Item = &NoPermission> {
        let path: String = path.nfc().collect();
        self.no_permission_received
            .iter()
            .filter(move |(at, n)| {
                n.stands() && (path == **at || path.starts_with(&format!("{at}/")))
            })
            .map(|(_, n)| n)
    }

    /// The device received a `no_permission` refusal for a write at
    /// `path` (NFC). After an answer to `mounts` that followed a refusal
    /// of the same item (the rights were read again and the write went
    /// once more), this one is the second: it stands on its own.
    fn no_permission_refused(&mut self, path: &str) {
        let nfc: String = path.nfc().collect();
        let second = self
            .no_permission_received
            .get(&nfc)
            .is_some_and(|n| n.answered || n.second);
        self.no_permission_received.insert(
            nfc,
            NoPermission {
                answered: false,
                second,
            },
        );
    }

    /// The device received an answer to `mounts`: every first
    /// `no_permission` refusal it had received is answered by it.
    fn mounts_answered(&mut self) {
        for n in self.no_permission_received.values_mut() {
            if !n.second {
                n.answered = true;
            }
        }
    }

    /// The device received an answer that tells of its mounts
    /// (`TOLD_BY`): these (ids) are the mounts present by it. A mount the
    /// device is told has left ends what the device held of it, the
    /// record of its removed folder too (the lead, 2026-12-04, on the
    /// review's F4: "the hold ended with the mount, the return is an
    /// arrival"; R6: a mount that returns is synced as in R5). Only a
    /// device never told of the leave keeps the hold.
    pub fn told_mounts(&mut self, present: impl IntoIterator<Item = String>) {
        self.told_present = present.into_iter().collect();
        let told = &self.told_present;
        self.mounts_folder_removed.retain(|m| told.contains(m));
    }

    /// Whether the mount was present by the last answer to `mounts` the
    /// device received.
    #[must_use]
    pub fn told_present(&self, mount: &str) -> bool {
        self.told_present.contains(mount)
    }

    /// The device holds this folder (disk item) as the mount's own
    /// (`mount_folders`): it stands at the mount's place and is the
    /// mount's, or the person is moving it from there.
    pub fn mount_folder_held(&mut self, mount: &str, item: u128) {
        self.mount_folders.insert(mount.to_owned(), item);
    }

    /// The folder (disk item) the device held as this mount's own, if the
    /// world saw one since the device's record last began.
    #[must_use]
    pub fn mount_folder_of(&self, mount: &str) -> Option<u128> {
        self.mount_folders.get(mount).copied()
    }

    /// The person's delete or retype took away the folder of this present
    /// mount (or a folder above it): the mount is listed
    /// `MountRootMissing` from here until the device's history ends.
    pub fn mount_folder_removed(&mut self, mount: &str) {
        self.mounts_folder_removed.insert(mount.to_owned());
    }

    /// A person's act on the device took away the folder at `gone` while
    /// the device listed these problems: the items below it listed as
    /// ones the device does not sync (R21 part 3 names them: a name it
    /// cannot hold, the second of a name clash, an end-to-end folder it
    /// cannot open, a folder left out of sync) are not the person's to
    /// delete on Hearth through this device. Other kinds (a file in use,
    /// a refusal of Hearth's) speak of an item the device does hold as
    /// synced, whose delete the person's act still asks for.
    pub fn unsynced_below_taken(&mut self, gone: &str, problems: &[ProblemView]) {
        let gone: String = gone.nfc().collect();
        for p in problems {
            let unsynced = matches!(
                p.kind,
                ProblemKind::NameNotHoldable
                    | ProblemKind::NameClash
                    | ProblemKind::E2eeUnsupported
                    | ProblemKind::NotSelected
            );
            let path: String = p.path.nfc().collect();
            if unsynced && path != gone && within(&path, &gone) {
                self.unsynced_when_taken.insert(path);
            }
        }
    }

    /// A person's act on the device put an item at this path.
    pub fn person_put(&mut self, path: &str) {
        let nfc: String = path.nfc().collect();
        self.put.insert(nfc);
    }

    /// A person's move or rename on the device took the item at this
    /// path to another place.
    pub fn person_moved_from(&mut self, from: &str) {
        self.moved_from.insert(from.nfc().collect());
    }

    /// A person's move or rename on the device took the folder at `from`
    /// to `to`. What the person took away below `from` earlier in the
    /// same period was a child of that folder, and the engine may carry
    /// it out at the folder's new place: it moves the folder on Hearth
    /// first and deletes the child there after (quick seed 20747 on
    /// c176228: `d/a/x` deleted, then `d/a` renamed to `d/b`, and Hearth's
    /// `d/b/x` deleted). So each such place is taken away below `to` as
    /// well; the old place stays, for an engine that deletes first.
    pub fn person_moved(&mut self, from: &str, to: &str) {
        let from: String = from.nfc().collect();
        let to: String = to.nfc().collect();
        let below = format!("{from}/");
        let carried: Vec<String> = self
            .taken_away
            .iter()
            .filter_map(|t| t.strip_prefix(&below).map(|rest| format!("{to}/{rest}")))
            .collect();
        self.taken_away.extend(carried);
    }

    /// The person pressed "Remove" on a `no_trash` listing whose item
    /// holds this content (3.7, R52).
    pub fn person_chose_remove(&mut self, h: Hash) {
        self.removed_by_choice.insert(h);
    }

    /// The device's disk was cut off without a flush (its root vanished or
    /// was replaced: a power cut for that disk).
    pub fn disk_cut(&mut self) {
        self.restarted = true;
    }

    /// The settled point is passed: what was only true "since the last
    /// one" starts again.
    fn settled(&mut self) {
        self.heard.clear();
        self.blocked.clear();
        self.blocked_files.clear();
        self.altered = false;
        self.crashed = false;
        self.removed_by_choice.clear();
        self.taken_away.clear();
        self.moved_from.clear();
        self.put.clear();
        self.unsynced_when_taken.clear();
        self.others_acted.clear();
        self.others_acted_everywhere = false;
        // The windows of before the settled point were judged there
        // (`settled`); the double fault's allowance ends with them.
        self.lost_after_crash = false;
    }
}

// ----- every step --------------------------------------------------------------

/// What one engine step showed.
pub struct StepFacts<'a> {
    /// Hearth as the step left it: its mounts, and its current files for
    /// the judge of moves across the edge of the primary store.
    pub hearth_now: &'a Hearth,
    /// The device's name, which the engine's marked names carry (its
    /// conflict copies' and its swaps' transient names: plan 3.5.1, R53).
    pub device: &'a str,
    /// Every file on the device before the step.
    pub before: &'a [DiskFile],
    /// Which of those in the engine's own places held bytes once a
    /// person's (`held_saved_content`, taken before the step).
    pub before_held: &'a BTreeSet<u128>,
    /// The person's own files at engine names before the step
    /// (`persons_at_engine_names`).
    pub before_persons: &'a BTreeMap<u128, PersonsFile>,
    /// Whether the step ended in a power cut.
    pub power_cut: bool,
    /// Every file after it (after the power cut, if the step ended in one).
    pub after: &'a [DiskFile],
    /// What the engine had recorded before the step.
    pub before_obs: &'a Observation,
    /// What it records after it (none when the observation failed).
    pub after_obs: Option<&'a Observation>,
    /// The device's disk after the step.
    pub disk: &'a SimDisk,
    /// Whether the sync root was there when the step began.
    pub root_before: RootState,
    /// Every content a person made or Hearth ever held.
    pub saved: &'a BTreeSet<Hash>,
    /// Every content Hearth holds now (files, versions, trash), and every
    /// content its own writes ever put into an entry's versions or trash,
    /// whatever its retention did since (`Hearth::kept_hashes`; I1).
    pub hearth: &'a BTreeSet<Hash>,
    /// Every content Hearth held at any moment of the run so far.
    pub hearth_ever: &'a BTreeSet<Hash>,
    /// Contents of hash-null downloads altered in flight (R19; the run's
    /// `unverified`): R27 takes such a content, recorded for an entry whose
    /// hash Hearth does not know with Hearth's size and etag, as agreed.
    pub unverified: &'a BTreeSet<Hash>,
    /// R52's accepted risk: contents changed behind Hearth's back on a
    /// mount with versions, which were never a version. I1 lets them
    /// leave the device with no copy anywhere (AGENTS.md, I1). Looser
    /// than the model, which allows it only to the download of the
    /// content that act wrote (`outside_change`).
    pub let_go: &'a BTreeSet<Hash>,
    /// Contents a change made on Hearth took out of its files, versions
    /// and trash, each with who made it ("hearth": the web, the operator;
    /// else a device's name). The owner's ruling of 2026-12-06, "Hearth
    /// is source of truth": a device takes Hearth's state, and synced
    /// content Hearth replaced or removed, by a change another side made,
    /// is no loss (I1). Content Hearth never had stays protected.
    pub hearth_took: &'a BTreeMap<Hash, BTreeSet<String>>,
    /// Of those, the contents that left an outside storage (`external`,
    /// `remote`): R55 as the owner amended it (2026-12-06) keeps the
    /// computer's trash there, so I1 still holds them.
    pub outside_took: &'a BTreeSet<Hash>,
    /// The requests the step made, in order.
    pub requests: &'a [Logged],
    /// The items (file ids) this device's person moved or renamed since
    /// the last settled point: the moves `item_place` may name.
    pub person_moves: &'a BTreeSet<u128>,
    /// Contents another program replaced on the device during the step (a
    /// file changing while it is read): the person's doing, not the
    /// engine's.
    pub replaced_meanwhile: &'a BTreeSet<Hash>,
    /// Files another program wrote into during the step, as each stood
    /// right after the write: judged by I1 and I2 as files the step began
    /// with (an edit written after the engine moved the file to its
    /// temporary name and lost in the same step is in neither `before`
    /// nor `after`: the mutant local-delete-unchecked).
    pub written_meanwhile: &'a [DiskFile],
    /// R1's thresholds: more than this many files...
    pub mass_change_count: u64,
    /// ...and more than this many per mille of the mount's synced files.
    pub mass_change_per_mille: u64,
    /// The device's ignore patterns (`Config::ignore`): a place sync
    /// ignores is no place of a synced item (R16).
    pub ignore: &'a [String],
    /// The step's number.
    pub tick: u64,
    /// The device's time on when the step was judged (ns): its monotonic
    /// time summed over its boots, which no skew or jump of its clock
    /// touches and which leaves out the time it was off (R1's quiet day).
    pub now_ns: i64,
}

/// Judges one engine step, the step a process died or the power was cut
/// in included (I11: "without violating I1 to I5"): I1, I2, I3, I5 and I6
/// as the world shows them.
pub fn step(w: &mut Witness, f: &StepFacts<'_>) -> Vec<Found> {
    let mut out = Vec::new();
    w.folders_now(f.disk);
    // What the device was told of its mounts in this step (Hearth does
    // not change inside a device's step). A lost answer tells nothing.
    let told = |l: &Logged| TOLD_BY.contains(&l.name) && matches!(l.outcome, Outcome::Done);
    if f.requests.iter().any(told) {
        let mounts = &f.hearth_now.state.mounts;
        w.told_mounts(mounts.iter().filter(|m| m.present).map(|m| m.id.clone()));
    }
    out.extend(deletes_only_where_told_present(w, f.requests, f.hearth_now));
    // The refusals the device received in this step, the answers to
    // `mounts` that follow them, and the writes that went through
    // (`Witness::refusals_received`, `Witness::no_permission_received`),
    // in the order the requests were made.
    w.now_ns = f.now_ns;
    for l in f.requests {
        if told(l) {
            w.mounts_answered();
        }
        // An answer of Hearth's feed or listing: the device has heard of
        // what others changed there (`Witness::unheard`).
        if matches!(l.name, "changes" | "tree" | "entry") && matches!(l.outcome, Outcome::Done) {
            let heard = std::mem::take(&mut w.unheard);
            w.heard.extend(heard.iter().cloned());
            w.changed_since_confirmed.extend(heard);
        }
        let Some(path) = &l.path else { continue };
        match &l.outcome {
            Outcome::Refused(_, code) => {
                if code == "NoPermission" {
                    w.no_permission_refused(path);
                    continue;
                }
                let refusal = match code.as_str() {
                    "Locked" => Refusal::Locked,
                    "Quota" => Refusal::Quota,
                    "Infected" => Refusal::Infected,
                    "ScanUnavailable" => Refusal::ScanUnavailable,
                    _ => continue,
                };
                w.refusal_received(path, refusal, f.hearth_now.owner_at(path), f.now_ns);
            }
            Outcome::Done | Outcome::AnswerLost if l.write.is_some() => {
                let nfc: String = path.nfc().collect();
                w.refusals_received.remove(&nfc);
                w.no_permission_received.remove(&nfc);
            }
            _ => {}
        }
    }
    w.person_removed
        .extend(f.replaced_meanwhile.iter().copied());
    let on_disk: BTreeSet<Hash> = f.after.iter().map(|x| x.hash).collect();
    let at_real_name: BTreeSet<Hash> = f
        .after
        .iter()
        .filter(|x| !engine_path(&x.path))
        .map(|x| x.hash)
        .collect();
    swap_window_waits_for_nothing(w, f, &mut out);
    i1_and_i2(w, f, &on_disk, &at_real_name, &mut out);
    no_copy_in_the_engine_folder(f, &mut out);
    persons_engine_names_untouched(f, &on_disk, &mut out);
    swap_window_named(w, f, &at_real_name, &mut out);
    i3(w, f, &on_disk, &mut out);
    abort_after_a_refused_finish(w, f, &mut out);
    folder_deletes_follow_a_person(w, f, &mut out);
    copy_before_delete_across_the_edge(f, &mut out);
    planned_again_after_exists(w, f, &mut out);
    outside_removals_trashed(w, f, &mut out);
    mass_change_window(w, f, &mut out);
    i11_synced_files_survive_a_power_cut(f, &on_disk, &mut out);
    if let Some(obs) = f.after_obs {
        i5(obs, f, &mut out);
        transient_name_never_a_base(w, obs, f.device, &mut out);
        w.disk_ever
            .extend(f.before.iter().chain(f.after).map(|x| x.hash));
        i3_synced_moves_only_to_agreed_content(w, obs, f, &mut out);
    }
    i6(f, &mut out);
    out
}

/// R24 (b) and (d): while a replaced, unsynced content waits under an
/// operation's temporary name (its swap window is open), the operation
/// waits for nothing: the device makes no request until the content is at
/// a real name again (its conflict copy's). After a crash in the window
/// the same holds for the restarted engine: step 5 comes before anything
/// else. A window is open at the start of a step when a content the judge
/// saw taken from every real name is still at none and still in a
/// temporary place.
fn swap_window_waits_for_nothing(w: &Witness, f: &StepFacts<'_>, out: &mut Vec<Found>) {
    // After the double fault of R24 (e) no operation names the waiting
    // file any more: there is no step 5 to finish first, and the engine
    // must ask Hearth before it can tell what the file is (R17).
    if f.requests.is_empty() || w.window.is_empty() || w.lost_after_crash {
        return;
    }
    let real: BTreeSet<Hash> = f
        .before
        .iter()
        .filter(|x| !engine_path(&x.path))
        .map(|x| x.hash)
        .collect();
    for x in f.before {
        // A parking name is a person's item stepped aside to break a
        // circle of moves (R53 point 8, R15): a rename, never 3.7's
        // replace, so no swap window of R24 (b) is open there (quick seed
        // 20387 on 2f0eff8). R24 (a) and (c) still ask, after every step,
        // that its node exists (`swap_window_named`), and (e) that it is
        // at a real name at the settled point.
        let waiting = (in_tmp(&x.path) || is_temp_name(&x.path))
            && parked_node(&x.path).is_none()
            && w.window.contains_key(&x.hash)
            && !real.contains(&x.hash);
        if waiting {
            out.push(found(
                "I2",
                Some(x.path.display()),
                format!(
                    "a request ({}) was made while unsynced content {} waited in its swap window (R24 (b))",
                    f.requests[0].name, x.hash
                ),
            ));
            return;
        }
    }
}

/// R24 (a) and (c), after every step of a swap window: a replaced,
/// unsynced content that is at no real name waits only under a temporary
/// name an operation in the journal names; the operation does not leave
/// the journal before the content is at a real name. Not after the double
/// fault of R24 (e), when nothing names the file any more.
fn swap_window_named(
    w: &Witness,
    f: &StepFacts<'_>,
    at_real_name: &BTreeSet<Hash>,
    out: &mut Vec<Found>,
) {
    if w.lost_after_crash {
        return;
    }
    let mut judged = BTreeSet::new();
    for h in w.window.keys() {
        if at_real_name.contains(h) {
            continue;
        }
        let places: Vec<&DiskFile> = f
            .after
            .iter()
            .filter(|y| y.hash == *h && (in_tmp(&y.path) || is_temp_name(&y.path)))
            .collect();
        if places.is_empty() || !judged.insert(*h) {
            continue;
        }
        if !places
            .iter()
            .any(|y| named_by_journal(&y.path, f.after_obs))
        {
            out.push(found(
                "I2",
                Some(places[0].path.display()),
                format!(
                    "unsynced content {h} waits under a temporary name no operation in the journal names (R24 (a), (c))"
                ),
            ));
        }
    }
}

/// Whether a temporary place holding a replaced content is one R24 (a)
/// and (c) allow: an operation's temporary name whose operation is still
/// in the journal after the step. The names are the engine's documented
/// ones (`hearth_sync_core::fs::layout`): asked of it per operation, not
/// read out of the file's name. (A cycle of moves parks an item at
/// `.<node>.moving.hearthtmp`, tied to its node, not to an operation;
/// that is a rename of the person's file, never a replace, and it is
/// allowed while the node exists.) When the observation after the step
/// could not be read, nothing can be said and the place is allowed.
#[must_use]
pub fn named_by_journal(p: &LocalPath, after: Option<&Observation>) -> bool {
    let Some(obs) = after else { return true };
    let folder = p.parent().unwrap_or_else(LocalPath::root);
    if obs
        .ops
        .iter()
        .any(|o| layout::temp_for(o.id) == *p || layout::beside(&folder, o.id) == *p)
    {
        return true;
    }
    parked_node(p).is_some_and(|node| obs.nodes.iter().any(|n| n.node.0 == node))
}

/// The node a parking name ties its item to, if the path's last name is
/// one: `.<node>.moving.hearthtmp`, the name the engine gives an item of
/// the person's that steps aside to break a circle of moves on the disk
/// (docs/core-design.md, "Circles of waits"). Read from the name as the
/// plan's R15 gives it; the node is checked against the observation by
/// the caller.
fn parked_node(p: &LocalPath) -> Option<u64> {
    p.file_name()
        .and_then(|n| std::str::from_utf8(&n.0).ok())
        .and_then(|n| n.strip_prefix('.'))
        .and_then(|n| n.strip_suffix(TEMP_SUFFIX))
        .and_then(|n| n.strip_suffix(".moving"))
        .and_then(|n| n.parse::<u64>().ok())
}

/// The owner's ruling of 2026-12-06, "Hearth is source of truth": a
/// content this device held as synced (its base and its picture of the
/// disk name it) that a change made on Hearth by another side (the web,
/// the operator, another device) took out of Hearth's files, versions and
/// trash is no loss when the device takes Hearth's state. A content Hearth
/// never received is never covered: it is not in `hearth_took`. R55 as the
/// owner amended it the same day: on outside storage (`external`,
/// `remote`) the device keeps the computer's trash, so a content that left
/// one is still held to I1 (`outside_took`).
fn taken_by_hearth(f: &StepFacts<'_>, synced: &BTreeSet<Hash>, h: Hash) -> bool {
    synced.contains(&h)
        && !f.outside_took.contains(&h)
        && f.hearth_took
            .get(&h)
            .is_some_and(|who| who.iter().any(|d| d != f.device))
}

/// I1 and I2 over one step.
fn i1_and_i2(
    w: &mut Witness,
    f: &StepFacts<'_>,
    on_disk: &BTreeSet<Hash>,
    at_real_name: &BTreeSet<Hash>,
    out: &mut Vec<Found>,
) {
    // "Recorded as synced" (I2): the engine's base and its picture of the
    // disk name the same content for some item.
    let synced: BTreeSet<Hash> = f
        .before_obs
        .nodes
        .iter()
        .filter_map(|n| match (&n.local, &n.synced) {
            (Some(l), Some(s)) if l.hash.is_some() && l.hash == s.hash => l.hash,
            _ => None,
        })
        .collect();
    let trashed = f.disk.trash_hashes();
    let mut seen = BTreeSet::new();
    let written = f.written_meanwhile.iter().map(|x| (x, true));
    for (x, by_a_program) in f.before.iter().map(|x| (x, false)).chain(written) {
        // Only saved bytes count: a torn leftover of a power cut, a
        // download in progress and the engine's own marker are no one's
        // content (plan 2, "saved"). What another program wrote is a
        // person's, wherever it wrote it.
        let once_a_persons =
            by_a_program || !engine_path(&x.path) || f.before_held.contains(&x.file_id.id);
        if !f.saved.contains(&x.hash) || !once_a_persons {
            continue;
        }
        // Another program replaced it while the engine was reading: the
        // person's act (plan 7.3, "a file changing while it is hashed").
        if f.replaced_meanwhile.contains(&x.hash) || !seen.insert(x.hash) {
            continue;
        }
        let path = Some(x.path.display());
        // I1 as AGENTS.md has it since R52: a content leaves the device
        // only where it stays somewhere it may be: on the device under
        // any name (its temporary places and `recovered/` included),
        // among Hearth's files, versions or trash or in what Hearth's
        // writes kept, or in the computer's trash. Devices keep no copies
        // of their own, so there is no other place, and no exception but
        // the plan's two (`StepFacts::let_go`).
        let in_computer_trash = trashed.contains(&x.hash);
        if !on_disk.contains(&x.hash)
            && !f.hearth.contains(&x.hash)
            && !in_computer_trash
            && !f.let_go.contains(&x.hash)
            && !taken_by_hearth(f, &synced, x.hash)
            && !w.removed_by_choice.contains(&x.hash)
        {
            out.push(found(
                "I1",
                path.clone(),
                format!(
                    "saved content {} is on the device, on Hearth and in the computer's trash no more",
                    x.hash
                ),
            ));
        }
        // I2: a content at a real name that the engine had not recorded as
        // synced.
        if engine_path(&x.path) || synced.contains(&x.hash) || at_real_name.contains(&x.hash) {
            continue;
        }
        let in_temp = f
            .after
            .iter()
            .any(|y| y.hash == x.hash && (in_tmp(&y.path) || is_temp_name(&y.path)));
        if in_temp {
            // R24: between steps 4 and 5 of 3.7 the replaced file waits
            // under the operation's temporary name. Allowed, and bounded:
            // (a) and (c), an operation in the journal names the place
            // after every step of the window; (b), no request meanwhile
            // (`swap_window_waits_for_nothing`); (e), at the next settled
            // point it is at a real name again (`settled`).
            // (`swap_window_named`).
            w.window.entry(x.hash).or_insert(f.tick);
        } else if on_disk.contains(&x.hash) {
            // Only in the engine's folder outside its temporary places: an
            // unsynced file goes nowhere but back to a real name (R24
            // (a)), except after a crash in the window with the database
            // lost before recovery (R24 (e)), when it goes to
            // `recovered/`, is listed `recovered` and is judged at the
            // settled point.
            let recovered = f
                .after
                .iter()
                .any(|y| y.hash == x.hash && in_recovered(&y.path));
            if w.lost_after_crash && recovered {
                w.window.entry(x.hash).or_insert(f.tick);
            } else {
                out.push(found(
                    "I2",
                    path,
                    format!(
                        "content {} was not recorded as synced and was moved into the engine's folder",
                        x.hash
                    ),
                ));
            }
        } else if in_computer_trash {
            // I2: never left only in the computer's trash (the platform's
            // exception of 3.7 is macOS's and Windows', not the disk
            // simulated here).
            out.push(found(
                "I2",
                path,
                format!(
                    "content {} was not recorded as synced and is only in the computer's trash",
                    x.hash
                ),
            ));
        } else {
            out.push(found(
                "I2",
                path,
                format!(
                    "content {} was not recorded as synced and is gone from the disk",
                    x.hash
                ),
            ));
        }
    }
}

/// R52: devices keep no copies of their own. After every engine step the
/// engine's folder `.hearthsync/` holds its marker, its temporary places
/// (`tmp/`) and `recovered/`, and no file anywhere else: an engine that
/// keeps what it takes away (the retired holding area, `held/`, or any
/// other place of its own) is found at the step that puts it there.
fn no_copy_in_the_engine_folder(f: &StepFacts<'_>, out: &mut Vec<Found>) {
    if f.disk.root_state() != RootState::Present {
        return;
    }
    let marker = LocalPath::from_strs(&[ENGINE_DIR, "root"]);
    for y in f.after {
        if engine_dir_path(&y.path)
            && y.path != marker
            && !in_tmp(&y.path)
            && !in_recovered(&y.path)
        {
            out.push(found(
                "R52",
                Some(y.path.display()),
                format!(
                    "the engine keeps content {} in its own folder: devices keep no copies (R52)",
                    y.hash
                ),
            ));
        }
    }
}

/// The lead's ruling MQ5: a person's own file at an engine name
/// (`*.hearthtmp`) is outside sync (R21: never sent, never listed) and the
/// engine never removes it, unless an operation of its journal names that
/// very path (then the engine cannot tell it from its own temporary file,
/// and the operation's rules hold). One move is allowed: an orphan the
/// engine finds in its temporary places may go to `.hearthsync/recovered/`
/// (R52), which keeps it. Judged by file id: after the step the file is
/// still under its own name (a folder above it may have moved with
/// Hearth) with its content, or in `recovered/` with it. Gone from the
/// device altogether is I1; changed or moved anywhere else is I10
/// ("nothing outside sync is changed by an engine step").
fn persons_engine_names_untouched(
    f: &StepFacts<'_>,
    on_disk: &BTreeSet<Hash>,
    out: &mut Vec<Found>,
) {
    // A root that left or came back is the world's act, not the engine's:
    // the files the disk lists then are another volume's, or none.
    if f.root_before != RootState::Present || f.disk.root_state() != RootState::Present {
        return;
    }
    for (id, (path, hash)) in f.before_persons {
        let named = named_by_journal(path, Some(f.before_obs))
            || f.after_obs.is_some_and(|o| named_by_journal(path, Some(o)));
        // Another program replaced it while the engine read it: the
        // person's act (plan 7.3).
        if named || f.replaced_meanwhile.contains(hash) {
            continue;
        }
        let kept = f.after.iter().any(|y| {
            y.file_id.id == *id
                && y.hash == *hash
                && ((y.path.file_name() == path.file_name() && !engine_dir_path(&y.path))
                    || in_recovered(&y.path))
        });
        if kept {
            continue;
        }
        let (guarantee, what) = if on_disk.contains(hash) {
            ("I10", "was changed or moved by the engine")
        } else if f.disk.trash_hashes().contains(hash) {
            ("I10", "was moved to the computer's trash by the engine")
        } else {
            ("I1", "was removed by the engine")
        };
        out.push(found(
            guarantee,
            Some(path.display()),
            format!("a person's own file at an engine name (content {hash}) {what} (R21, MQ5)"),
        ));
    }
}

/// A path given as text (`a/b`), as a `LocalPath`.
fn local_path(text: &str) -> LocalPath {
    LocalPath::from_strs(&text.split('/').collect::<Vec<_>>())
}

/// Whether a path is inside the engine's folder `.hearthsync/`.
fn engine_dir_path(p: &LocalPath) -> bool {
    p.0.first().is_some_and(|n| n.0 == ENGINE_DIR.as_bytes())
}

/// At the mount's place stands the folder the person made under the
/// number of the folder the device held as the mount's
/// (`Witness::made_again`), on a volume that keeps no birth times: it
/// cannot be told from the one the device knew (docs/core-design.md, "A
/// folder's identity", limits 1 and 2).
fn made_again_under_its_number(w: &Witness, disk: &SimDisk, m: &MountDef) -> bool {
    let place = LocalPath::from_strs(&m.path.split('/').collect::<Vec<_>>());
    !disk.kind().has_birth_times()
        && disk.is_folder(&place)
        && disk.item_id(&place).is_some()
        && disk.item_id(&place) == w.made_again.get(&m.id).copied()
}

/// I3 as R27 words it for a judge: every file content that a device's
/// request removes from Hearth's current files (a replace, a delete, a
/// folder's delete with everything in it) is, for that entry, the content
/// in that device's synced tree when the request was sent. And the I1 row
/// of contract 17: on a mount without trash or versions the device relies
/// on its own copy alone.
///
/// R27's second rule (the synced tree's content for an entry changes only
/// to a content both sides had) is `i3_synced_moves_only_to_agreed_content`.
fn i3(w: &Witness, f: &StepFacts<'_>, on_disk: &BTreeSet<Hash>, out: &mut Vec<Found>) {
    // The synced tree as it stood before the step: for each entry the
    // device holds from Hearth (by its id, which stays with the entry
    // while Hearth renames or moves it), the content last agreed on.
    let synced: BTreeMap<&str, Hash> = f
        .before_obs
        .nodes
        .iter()
        .filter_map(|n| {
            let id = n.remote.as_ref()?.id.0.as_str();
            let hash = n.synced.as_ref()?.hash?;
            Some((id, hash))
        })
        .collect();
    for l in f.requests {
        // Contract 5.2 and the lead's ruling of 2026-12-02 (docs/model-
        // needs.md, `mount_root_missing` and `mount_root`): a device never
        // asks to delete, move or replace a mount's root, whatever Hearth
        // answers. The simulated Hearth refuses exactly those with 403
        // `mount_root`, so its refusal is the world's record of the ask.
        if matches!(&l.outcome, Outcome::Refused(403, code) if code == "mount_root") {
            out.push(found(
                "I3",
                l.path.clone(),
                format!(
                    "{} asked Hearth to delete, move or replace a mount's root (403 mount_root; contract 5.2, the lead's ruling of 2026-12-02)",
                    l.name
                ),
            ));
        }
        if !matches!(l.outcome, Outcome::Done | Outcome::AnswerLost) {
            continue;
        }
        for r in &l.removed {
            // A write that leaves the content as it was removes nothing.
            if l.content == Some(r.hash) {
                continue;
            }
            // The lead's ruling of 2026-12-02: a mount's folder the person
            // deleted or made a file is never sent; nothing inside it is
            // deleted on Hearth ("a person cannot empty someone else's
            // share by deleting its folder").
            // Except where the engine cannot see the act (limits 1 and 2
            // of "A folder's identity", docs/core-design.md; the lead's
            // rule for the final set, 2026-12-05: either reading the
            // written limits give is acceptable): on a volume without
            // birth times the person made the folder again under the
            // number it had, so the engine reads it as the mount's folder
            // emptied or changed.
            if let Some(m) = f.hearth_now.state.mounts.iter().find(|m| {
                m.present
                    && !m.path.is_empty()
                    && w.mounts_folder_removed.contains(&m.id)
                    && within(&r.path, &m.path)
                    && !made_again_under_its_number(w, f.disk, m)
            }) {
                out.push(found(
                    "I3",
                    Some(r.path.clone()),
                    format!(
                        "{} removed content {} from the mount {}, whose folder the device's person removed (nothing of such a mount is removed on Hearth: the lead's ruling of 2026-12-02)",
                        l.name, r.hash, m.path
                    ),
                ));
            }
            let agreed = synced.get(r.id.as_str());
            if agreed != Some(&r.hash) {
                out.push(found(
                    "I3",
                    Some(r.path.clone()),
                    format!(
                        "{} removed content {} from Hearth, which is not this device's synced content for that entry ({})",
                        l.name,
                        r.hash,
                        agreed.map_or("it has none".to_owned(), |h| format!("that is {h}"))
                    ),
                ));
            }
        }
        // A content that left Hearth for good by this device's write (no
        // trash, no versions there) must still be on the device, unless
        // the person removed or replaced it there (R12; contract 17, I1).
        for gone in &l.left_for_good {
            if !on_disk.contains(gone)
                && !f.disk.trash_hashes().contains(gone)
                && !f.hearth.contains(gone)
                && !w.person_removed.contains(gone)
            {
                out.push(found(
                    "I1",
                    l.path.clone(),
                    format!(
                        "{} removed content {gone} from Hearth for good and the device does not hold it",
                        l.name
                    ),
                ));
            }
        }
    }
}

/// R1 as the plan words it and the lead ruled it (R1W): "between two
/// confirmations, an engine that is not paused never removes or replaces
/// more than that in one mount on one side". Counted from the last
/// confirmation or the engine's first start; a settled point does not end
/// the window. On the device: a synced file at a real name before the
/// step whose content is at no real name of that file after it (removed
/// or replaced), by file id. On Hearth: every file content a request of
/// the step removed (a replace, a delete, each file of a folder's delete),
/// by entry id. R1's line is the files that are to stay (`files_to_stay`).
/// Found once per window, at the step that crosses both thresholds. A
/// count, and an answer not yet taken, ends with its quiet day
/// (`quiet_since`), judged at the step's start before the step's own
/// journal is read.
#[allow(clippy::many_single_char_names)] // the module's own short names: w, f, n a node, p its path, s its base, x a file
fn mass_change_window(w: &mut Witness, f: &StepFacts<'_>, out: &mut Vec<Found>) {
    // The quiet end, by what the steps before this one found waiting; then
    // what waits now (review-core13 F1/F2).
    let now = f.now_ns;
    let waited = w.mass_waited.clone();
    w.mass
        .retain(|k, c| !quiet_since(c.last_ns, waited.get(k).copied(), now));
    w.mass_answered
        .retain(|k, (_, _, at)| !quiet_since(Some(*at), waited.get(k).copied(), now));
    for k in journal_waiting(w, f.before_obs) {
        w.mass_waited.insert(k, now);
    }
    let after: BTreeMap<u128, (&LocalPath, Hash)> = f
        .after
        .iter()
        .filter(|x| !engine_path(&x.path))
        .map(|x| (x.file_id.id, (&x.path, x.hash)))
        .collect();
    // (mount, side, the item's id, its path): what this step removed or
    // replaced.
    let mut counted: Vec<(String, &'static str, String, String)> = Vec::new();
    for n in &f.before_obs.nodes {
        let (Some(p), Some(s)) = (&n.local_path, &n.synced) else {
            continue;
        };
        if s.kind != Kind::File {
            continue;
        }
        let Some(x) = f.before.iter().find(|x| x.path == *p) else {
            continue;
        };
        let kept = after.get(&x.file_id.id).is_some_and(|(_, h)| *h == x.hash);
        if !kept && f.root_before == RootState::Present && f.disk.root_state() == RootState::Present
        {
            // By the item, not by its file id: a file replaced (a new
            // file at its name) and later removed is one file of R1's
            // count, not two (the lead's ruling, 2026-12-02: R1 counts
            // files, and E31 counts a file once).
            counted.push((
                n.mount.0.clone(),
                "device",
                format!("node {}", n.node.0),
                x.path.display(),
            ));
        }
    }
    for l in f.requests {
        if !matches!(l.outcome, Outcome::Done | Outcome::AnswerLost) {
            continue;
        }
        for r in &l.removed {
            if l.content == Some(r.hash) {
                continue;
            }
            let mount = f
                .before_obs
                .nodes
                .iter()
                .find(|n| n.remote.as_ref().is_some_and(|x| x.id.0 == r.id))
                .map(|n| n.mount.0.clone());
            if let Some(m) = mount {
                counted.push((m, "hearth", r.id.clone(), r.path.clone()));
            }
        }
    }
    for (mount, side, id, path) in counted {
        let nfc: String = path.nfc().collect();
        let changed = w
            .changed_since_confirmed
            .iter()
            .any(|c| within(&nfc, c) || within(c, &nfc));
        let key = (mount.clone(), side);
        w.mass_restart_answered(&key);
        {
            let c = w.mass.entry(key.clone()).or_default();
            c.last_ns = Some(f.now_ns);
            // A file the approval did not show is a new decision too (MQ12).
            if changed || (c.approved > 0 && !c.approved_items.contains(&id)) {
                c.fresh.insert(id.clone());
            }
            c.items.insert(id);
        }
        let total = files_to_stay(
            w,
            f.hearth_now,
            f.before_obs,
            &mount,
            side,
            w.mass.get(&key),
        );
        let Some(c) = w.mass.get_mut(&key) else {
            continue;
        };
        // What the confirmation approved covers only the items unchanged
        // since it; a changed one counts afresh (the lead on MQ12).
        let fresh = c.fresh.len() as u64;
        let n = (c.items.len() as u64 - fresh).saturating_sub(c.approved) + fresh;
        if !c.found
            && n > f.mass_change_count
            && n.saturating_mul(1000) > total.saturating_mul(f.mass_change_per_mille)
        {
            c.found = true;
            out.push(found(
                "pause",
                None,
                format!(
                    "{n} files of mount {mount} removed or replaced on {side} since the last confirmation, of {total} to stay, with no pause (R1)"
                ),
            ));
        }
    }
}

/// R53 point 3: "the transient name is never recorded as an item's
/// synced place". No base this device records has a name of the form its
/// own swaps give (`is_own_transient_name`). Another device's transient name is an
/// ordinary name to this one, and so is this device's own once its
/// history is lost (R53 point 6: it resyncs without history).
fn transient_name_never_a_base(w: &Witness, obs: &Observation, device: &str, out: &mut Vec<Found>) {
    if w.swap_names_ordinary {
        return;
    }
    for n in &obs.nodes {
        if let Some(s) = &n.synced
            && is_own_transient_name(&s.name, device)
        {
            let path = n.local_path.as_ref().map(LocalPath::display);
            out.push(found(
                "R53",
                path,
                format!(
                    "the transient name {:?} of this device's swap is recorded as a synced place",
                    s.name
                ),
            ));
        }
    }
}

/// Whether Hearth's entry `entry`, deleted at Hearth's `path`, is by the
/// world's own record an item the device's person took away: the device
/// held it as synced at the last settled point (`Witness::settled_ids`)
/// at or below a place the person took away since (`taken`, as the volume
/// compares names), and on Hearth it is still that folder or inside it.
/// "Inside" is asked of the entries, never of the names: one of the
/// folders above `path` is the entry the device held at the taken place.
/// A folder above is read from Hearth as the step left it, or, where the
/// same step deleted it too, from that request (a folder's delete split
/// into its children's goes child first).
fn still_inside_taken(
    w: &Witness,
    f: &StepFacts<'_>,
    taken: &[String],
    path: &str,
    entry: u64,
) -> bool {
    let Some(settled_at) = w
        .settled_ids
        .iter()
        .find_map(|(at, id)| (*id == entry).then_some(at))
    else {
        return false;
    };
    let above: Vec<u64> = path
        .match_indices('/')
        .filter_map(|(i, _)| {
            let folder = &path[..i];
            f.hearth_now.at_path(folder).or_else(|| {
                f.requests
                    .iter()
                    .filter(|r| r.path.as_deref() == Some(folder))
                    .find_map(|r| r.entry.as_deref()?.parse().ok())
            })
        })
        .collect();
    taken.iter().any(|t| {
        settled_at == t
            || (settled_at.starts_with(&format!("{t}/"))
                && w.settled_ids.get(t).is_some_and(|id| above.contains(id)))
    })
}

/// The lead's rule after E33: a folder a device deletes on Hearth (a
/// folder's delete Hearth carried out, or whose answer was lost after it
/// acted) is one that device's person took away since the last settled
/// point, or lies below one: a delete, a rename's or a move's old place, a
/// change of kind. An empty folder counts as much as a full one. What a
/// rule makes of a person's delete stays inside it: the engine's split of
/// a folder's delete into its children's (a folder's one-request delete
/// refused, R21) are deletes at or below the folder the person deleted.
/// R8's survivor, which another side moved out of the deleted folder, is
/// no delete of the person's, by the world's record and by the engine's
/// row alike (plan 3.17; the reviews of 2026-12-04). A folder a power cut
/// undid on the disk, or one the engine lost track of, is nobody's delete
/// (E33). Compared as the volume compares names, in NFC.
fn folder_deletes_follow_a_person(w: &Witness, f: &StepFacts<'_>, out: &mut Vec<Found>) {
    let kind = f.disk.kind();
    let taken: Vec<String> = w.taken_away.iter().map(|p| key(kind, p)).collect();
    for l in f.requests {
        if !matches!(l.write, Some(WriteFacts::DeleteFolder))
            || !matches!(l.outcome, Outcome::Done | Outcome::AnswerLost)
        {
            continue;
        }
        let Some(path) = &l.path else { continue };
        let k = key(kind, path);
        // By the item, not by its Hearth path alone: Hearth may have
        // renamed the folder since the person took it away under the name
        // it has on the device (seed 3 of the quick set on sim-fix
        // 5545c8f: the web renamed `d1` to `d8`, the person deleted `d1`).
        let device_path = entry_device_path(f.before_obs, l).map(|p| key(kind, &p));
        // And by the world's own record, not the engine's rows alone:
        // where the device held the entry as synced at the last settled
        // point (`settled_ids`). The engine's base may follow Hearth's
        // rename before the delete goes out, and then its rows no longer
        // say where the person took the folder away (the archived seed
        // e59 on 0a9c495: the web renamed `d12` to `d13`, the person
        // deleted `d12`, and the delete of `d13/d2` was reported).
        // Only while the entry is still the folder the person took away
        // or inside it on Hearth (`still_inside_taken`): R8's survivor,
        // which another side moved out, is no delete of the person's
        // (plan 3.17; the delta review of 2026-12-04, B2c).
        let entry = l.entry.as_deref().and_then(|e| e.parse::<u64>().ok());
        let by_settled_record = entry.is_some_and(|e| still_inside_taken(w, f, &taken, path, e));
        // The engine's own row says where the device held the entry only
        // for an entry the world has no settled record of (made since the
        // last settled point). For a recorded one the entry test above
        // decides: an engine whose rows have not followed Hearth's move
        // still holds R8's survivor below the place the person took away
        // (the review of 2026-12-04, F3).
        let recorded = entry.is_some_and(|e| w.settled_ids.values().any(|id| *id == e));
        let below_taken = |k: &String| {
            taken
                .iter()
                .any(|t| *k == *t || k.starts_with(&format!("{t}/")))
        };
        let by_a_person = by_settled_record
            || below_taken(&k)
            || (!recorded && device_path.as_ref().is_some_and(below_taken));
        if !by_a_person {
            out.push(found(
                "I8",
                Some(path.clone()),
                format!(
                    "{} deleted the folder on Hearth, and no person of this device took it away (a delete, a move from there, a change of kind) since the last settled point",
                    l.name
                ),
            ));
        } else if kind.has_birth_times()
            && let Some(at) = moved_not_deleted(w, f, l, &k)
        {
            // The lead's ruling on E36: a rename's old place is the
            // person's act for what was renamed away from it, never for a
            // delete of that item itself. Its entry must follow it by a
            // move: deleting it loses its id, its shares and versions.
            // Where the volume keeps birth times (plan 3.4 rule 3); on one
            // without, only the known-child test can tell a moved folder,
            // and the plan accepts that it cannot after an inversion (its
            // child moved out is no evidence), so a delete and a creation
            // there lose nothing and are no finding.
            out.push(found(
                "I8",
                Some(path.clone()),
                format!(
                    "{} deleted the folder's entry on Hearth, an item the person moved (it is on the device at {at:?}) and did not delete",
                    l.name
                ),
            ));
        }
    }
}

/// The device path the engine held for the entry a request names: its
/// node's local path, or the path of its base (the synced parents' names
/// up to its mount's root, under the mount's place), when the item has
/// left the disk.
fn entry_device_path(obs: &Observation, l: &Logged) -> Option<String> {
    let entry = l.entry.as_deref()?;
    let node = obs
        .nodes
        .iter()
        .find(|n| n.remote.as_ref().is_some_and(|r| r.id.0 == entry))?;
    if let Some(p) = &node.local_path {
        return Some(p.display());
    }
    // Up the synced parents to the mount's root node, whose place under
    // the sync root the mount names.
    let mut parts = Vec::new();
    let mut cur = node;
    for _ in 0..obs.nodes.len() {
        if let Some(m) = obs.mounts.iter().find(|m| m.root_node == cur.node) {
            parts.extend(m.local_path.iter().rev().cloned());
            parts.reverse();
            return Some(parts.join("/"));
        }
        let s = cur.synced.as_ref()?;
        parts.push(s.name.clone());
        cur = obs.node(s.parent?)?;
    }
    None
}

/// Where the item of a folder deleted on Hearth now is on the device, when
/// a person moved it rather than deleted it: the entry's node (by entry
/// id, in what the engine held before the step; its local picture's file
/// id, or else its base's) has its file id on a
/// folder at a real name, the deleted path is at or below a place a move
/// took an item from, and no delete or change of kind of the person's
/// covers it.
fn moved_not_deleted(w: &Witness, f: &StepFacts<'_>, l: &Logged, k: &str) -> Option<String> {
    let kind = f.disk.kind();
    let under = |set: &BTreeSet<String>| {
        set.iter()
            .map(|t| key(kind, t))
            .any(|t| k == t || k.starts_with(&format!("{t}/")))
    };
    let deleted_by_person = w
        .taken_away
        .iter()
        .filter(|t| !w.moved_from.contains(*t))
        .map(|t| key(kind, t))
        .any(|t| k == t || k.starts_with(&format!("{t}/")));
    if !under(&w.moved_from) || deleted_by_person {
        return None;
    }
    let entry = l.entry.as_deref()?;
    let node = f
        .before_obs
        .nodes
        .iter()
        .find(|n| n.remote.as_ref().is_some_and(|r| r.id.0 == entry))?;
    // The item the entry stood for on the device: its present local
    // picture, or the file id its base was recorded with (the engine may
    // have parted the entry from the item it moved, which is the fault).
    let id = node
        .local
        .as_ref()
        .map(|l| l.file_id.id)
        .or_else(|| node.synced.as_ref().map(|s| s.local_file_id.id))?;
    let at = f
        .disk
        .folders()
        .into_iter()
        .filter(|p| !engine_path(p))
        .find(|p| f.disk.item_id(p) == Some(id))
        .map(|p| p.display())?;
    // Into or out of external or remote storage a move is a copy there
    // and a delete here (sync-api.md 9.5; plan 4.3): the delete is the
    // move's own half, judged by `copy_before_delete_across_the_edge`.
    let from = l.path.as_deref().unwrap_or_default();
    if f.hearth_now.crosses_the_edge(from, &at) {
        return None;
    }
    Some(at)
}

/// The place on the device, at a real name, where the person moved the
/// item a request's entry stood for: the item is known by the file id of
/// its local picture or its base, in what the engine held before the
/// step, and it is an item the person moved since the last settled point
/// (`StepFacts::person_moves`). A file id alone would take a new item
/// that got a freed number (NFS, ext4: `reuse-number`) for the moved one
/// (quick seed 30 on sim-fix: a folder deleted in an outside mount read
/// as moved to a file the device downloaded meanwhile).
fn item_place(f: &StepFacts<'_>, l: &Logged) -> Option<String> {
    let entry = l.entry.as_deref()?;
    let node = f
        .before_obs
        .nodes
        .iter()
        .find(|n| n.remote.as_ref().is_some_and(|r| r.id.0 == entry))?;
    let id = node
        .local
        .as_ref()
        .map(|l| l.file_id.id)
        .or_else(|| node.synced.as_ref().map(|s| s.local_file_id.id))?;
    if !f.person_moves.contains(&id) {
        return None;
    }
    f.disk
        .folders()
        .into_iter()
        .chain(f.after.iter().map(|x| x.path.clone()))
        .filter(|p| !engine_path(p))
        .find(|p| f.disk.item_id(p) == Some(id))
        .map(|p| p.display())
}

/// Contract 14, 409 `exists`: "8.5, else plan". A new file's write
/// refused because the name is taken (its `details.entry` says by what)
/// is planned again from what Hearth said; it is not sent again at once in
/// another form to the same name, which can only meet the same refusal
/// and sends the bytes for nothing (E43: a server copy refused, then the
/// create with the bytes). Judged from the requests: after such a
/// refusal, no create, copy or upload start for that path until the
/// device has read Hearth (the feed, a listing or the entry).
fn planned_again_after_exists(w: &mut Witness, f: &StepFacts<'_>, out: &mut Vec<Found>) {
    const NEW_FILE: [&str; 3] = ["create", "copy", "upload-start"];
    for l in f.requests {
        if matches!(l.name, "changes" | "tree" | "entry") {
            w.exists_refused.clear();
            continue;
        }
        if !NEW_FILE.contains(&l.name) {
            continue;
        }
        let Some(path) = &l.path else { continue };
        if w.exists_refused.contains(path) {
            out.push(found(
                "exists",
                Some(path.clone()),
                format!(
                    "{} sent to a name Hearth had just answered 409 exists for, with no read of Hearth between (14: plan again)",
                    l.name
                ),
            ));
        }
        if matches!(&l.outcome, Outcome::Refused(409, code) if code == "Exists") {
            w.exists_refused.insert(path.clone());
        }
    }
}

/// A move into or out of external or remote storage, done by the device
/// as the contract asks (9.5: "as an upload or a copy there and a delete
/// here, so that each half is conditional and it never trusts a copy it
/// did not verify"; plan 4.3: "a copy and a delete, by hash"): when Hearth
/// carries out the delete of the half the item left, every content that
/// delete takes away is already among Hearth's current files at the
/// item's new place, by hash. A delete first would leave the person's
/// file on one device alone, and on an outside storage the delete is
/// final.
///
/// "Already" is at the moment of the delete, not at the end of its step:
/// a step may send the delete and then the copy, and Hearth as the step
/// left it would hold the content at the new place by then. What Hearth
/// held there when the delete was carried out is read from the step's
/// end back through the step's later writes (`there_when`).
fn copy_before_delete_across_the_edge(f: &StepFacts<'_>, out: &mut Vec<Found>) {
    for (i, l) in f.requests.iter().enumerate() {
        if !matches!(
            l.write,
            Some(WriteFacts::DeleteFolder | WriteFacts::DeleteFile)
        ) || !matches!(l.outcome, Outcome::Done | Outcome::AnswerLost)
        {
            continue;
        }
        let Some(from) = &l.path else { continue };
        let Some(at) = item_place(f, l) else { continue };
        if !f.hearth_now.crosses_the_edge(from, &at) {
            continue;
        }
        // A move to a name sync ignores takes the item out of sync: a
        // delete on Hearth, the device keeping the file (R16; the lead
        // on quick 21746, 2026-12-05). No copy is owed there.
        let (ignore, _) = IgnoreRules::new(f.ignore);
        let parts: Vec<&str> = at.split('/').collect();
        if ignore.is_ignored(&parts, f.disk.is_folder(&LocalPath::from_strs(&parts))) {
            continue;
        }
        let at_nfc: String = at.nfc().collect();
        let there = there_when(f, i, &at_nfc);
        // What the copy owes is the person's file as the device still
        // holds it: a content the person replaced on the device after the
        // move (an edit of the moved file) is theirs to let go, and the
        // copy carries the new one (quick 23340: moved, then edited, then
        // the old content deleted from its old place).
        let held: BTreeSet<Hash> = f.after.iter().map(|x| x.hash).collect();
        for r in &l.removed {
            if !there.contains(&r.hash) && held.contains(&r.hash) {
                out.push(found(
                    "edge",
                    Some(r.path.clone()),
                    format!(
                        "{} deleted {:?} on Hearth, moved by the person across the edge of the primary store to {at:?}, before Hearth held its content {} there",
                        l.name, from, r.hash
                    ),
                ));
            }
        }
    }
}

/// The contents Hearth held among its current files at or below `at`
/// (in NFC) when the step's request `i` was carried out: what it holds
/// there now, less what the step's later requests that Hearth carried
/// out put there (a file made, replaced, copied or moved in), with what
/// they took away from there (a replaced content, a delete's, a file
/// moved out) given back, last request first. Exact
/// for the writes a step sends; a later write that put back a content
/// that was there already is read as new, which can only report a
/// delete that was in order, never pass one that was not.
fn there_when(f: &StepFacts<'_>, i: usize, at: &str) -> BTreeSet<Hash> {
    let mut there: BTreeSet<Hash> = f
        .hearth_now
        .person_tree()
        .into_iter()
        .filter(|(p, _)| within(p, at))
        .filter_map(|(_, v)| v.map(|x| x.0))
        .collect();
    let inside = |p: &str| within(&p.nfc().collect::<String>(), at);
    for later in f.requests.iter().skip(i + 1).rev() {
        if !matches!(later.outcome, Outcome::Done | Outcome::AnswerLost) {
            continue;
        }
        let from_inside = later.path.as_deref().is_some_and(inside);
        match &later.write {
            Some(WriteFacts::CreateFile | WriteFacts::Replace) if from_inside => {
                if let Some(c) = later.content {
                    there.remove(&c);
                }
            }
            // A file's move: `before` is the content it moved.
            Some(WriteFacts::Move(to)) => {
                if let Some(c) = later.before {
                    if inside(to) {
                        there.remove(&c);
                    }
                    if from_inside {
                        there.insert(c);
                    }
                }
            }
            _ => {}
        }
        for r in later.removed.iter().filter(|r| inside(&r.path)) {
            there.insert(r.hash);
        }
    }
    there
}

/// R52 for storage outside the primary store (plan 3.17: "outside
/// storages mounted into Hearth, which have neither versions nor trash:
/// files deleted or replaced there go to the computer's own Trash"; R56:
/// one with versions or a trash keeps them itself, and the device follows
/// Hearth there): an
/// item the engine takes off the disk that was last at a real name inside
/// an `external` or `remote` mount is in the computer's trash, by the
/// item's own content, whether a delete or a replace took it, unless the
/// person pressed "Remove" on it (`no_trash`). Stricter than I1, which a
/// copy of the same bytes elsewhere satisfies. A power cut's undoing is
/// I1's and I11's to judge.
///
/// A file the person moved into such a mount from elsewhere on the device
/// is not yet the outside storage's: it is home's entry until the engine
/// carries the move across the edge (9.5: "an upload or a copy there and
/// a delete here"), and what a replace takes from it before then is
/// home's synced content, which home's versions keep. I1 judges it, as it
/// judges an item moved out; it joins once Hearth holds an entry at its
/// place in the mount (quick 20668 on c176228: the web's newer content
/// downloaded into such a file before its upload there).
fn outside_removals_trashed(w: &mut Witness, f: &StepFacts<'_>, out: &mut Vec<Found>) {
    let after: BTreeMap<u128, &DiskFile> = f.after.iter().map(|x| (x.file_id.id, x)).collect();
    if !f.power_cut {
        let trashed = f.disk.trash_hashes();
        for x in f.before {
            let id = x.file_id.id;
            if !w.outside_items.contains(&id) || after.contains_key(&id) {
                continue;
            }
            // R56 (2026-12-06): an outside storage with versions or a trash
            // keeps what it replaces or removes itself; there the device
            // follows Hearth, and I1 judges the content by Hearth's copy.
            let path = x.path.display();
            let kept_by_its_mount =
                f.hearth.contains(&x.hash)
                    && f.hearth_now.state.mounts.iter().any(|m| {
                        m.is_outside() && (m.versions || m.trash) && within(&path, &m.path)
                    });
            if !trashed.contains(&x.hash)
                && !w.removed_by_choice.contains(&x.hash)
                && !kept_by_its_mount
            {
                out.push(found(
                    "R52",
                    Some(x.path.display()),
                    format!(
                        "content {} of an item on outside storage was taken off the disk and is not in the computer's trash",
                        x.hash
                    ),
                ));
            }
        }
    }
    // What the next step judges: the items at a real name in an outside
    // mount now (an item a person moved out of one is judged by I1
    // alone), but for a file moved in from elsewhere on the device, which
    // waits until Hearth holds an entry at its place there.
    w.outside_items.retain(|id| after.contains_key(id));
    w.moved_in_unsent.retain(|id| after.contains_key(id));
    let home_before = std::mem::take(&mut w.home_items);
    for x in f.after {
        if engine_path(&x.path) {
            continue;
        }
        let id = x.file_id.id;
        let path = x.path.display();
        if f.hearth_now.outside_mount_at(&path).is_none() {
            w.outside_items.remove(&id);
            w.moved_in_unsent.remove(&id);
            w.home_items.insert(id);
            continue;
        }
        if w.outside_items.contains(&id) {
            continue;
        }
        let moved_in = w.moved_in_unsent.contains(&id) || home_before.contains(&id);
        let held_there = f
            .hearth_now
            .at_path(&path.nfc().collect::<String>())
            .is_some();
        if moved_in && !held_there {
            w.moved_in_unsent.insert(id);
        } else {
            w.moved_in_unsent.remove(&id);
            w.outside_items.insert(id);
        }
    }
}

/// R26, the device's half (contract 10.5): when a finish is refused for
/// the target or the conditions (404, 409 `exists`, 412) the device plans
/// again, and it aborts the session before the new plan's first request,
/// so that no late or repeated finish can land after it has decided
/// otherwise. Judged from the requests, as the ruling's test words it:
/// after such a refusal, the device's next request for that path that is
/// a write or belongs to another upload session comes after the abort of
/// the refused one. Reading in between is allowed (it is how the device
/// plans again), and so is asking the same session again (a finish is
/// judged afresh each time); requests for other paths are other
/// operations' and say nothing.
fn abort_after_a_refused_finish(w: &mut Witness, f: &StepFacts<'_>, out: &mut Vec<Found>) {
    for l in f.requests {
        if let Some(s) = &l.session
            && w.refused_finishes.contains_key(s)
        {
            if l.name == "upload-abort" {
                w.refused_finishes.remove(s);
            }
        } else if l.session.is_some() || l.write.is_some() {
            let stale: Vec<String> = w
                .refused_finishes
                .iter()
                .filter(|(_, path)| path.is_some() && **path == l.path)
                .map(|(s, _)| s.clone())
                .collect();
            for s in stale {
                w.refused_finishes.remove(&s);
                out.push(found(
                    "R26",
                    l.path.clone(),
                    format!(
                        "{} sent before the abort of upload session {s}, whose finish was refused",
                        l.name
                    ),
                ));
            }
        }
        if l.name == "upload-finish"
            && let (Some(s), Outcome::Refused(status, code)) = (&l.session, &l.outcome)
            && (matches!(status, 412)
                || (matches!(status, 404 | 409)
                    && code != "UploadGone"
                    && code != "UploadIncomplete"))
        {
            w.refused_finishes.insert(s.clone(), l.path.clone());
        }
    }
}

/// R27's second rule: the synced tree's content for an entry changes only
/// to a content that the device's file and Hearth's entry both had (a
/// verified download, an answered upload, an adoption of equal hashes).
/// Judged from the world: a node whose synced content became `h` in this
/// step must have been on the device's disk at some moment of the run
/// (the bytes an upload read may be changed by the person before the step
/// that records Hearth's answer), and Hearth must have held `h` at some
/// moment. "Had", not "has": an
/// upload Hearth answered is agreed on even when Hearth is restored from
/// a backup, or a person replaces the file there, before the engine's
/// step that records the answer is over. An engine that takes the synced
/// content from the feed without a download fails here, before its first
/// write over a version it never received (the first rule, `i3`, would
/// catch only that write).
fn i3_synced_moves_only_to_agreed_content(
    w: &Witness,
    obs: &Observation,
    f: &StepFacts<'_>,
    out: &mut Vec<Found>,
) {
    let before: BTreeMap<u64, Option<Hash>> = f
        .before_obs
        .nodes
        .iter()
        .map(|n| (n.node.0, n.synced.as_ref().and_then(|s| s.hash)))
        .collect();
    for n in &obs.nodes {
        let Some(s) = &n.synced else { continue };
        let Some(h) = s.hash else { continue };
        if s.kind != Kind::File || before.get(&n.node.0) == Some(&Some(h)) {
            continue;
        }
        let on_device = w.disk_ever.contains(&h);
        // R19, the lead's ruling on quick 22798 (2026-12-05): a download
        // of an entry Hearth knows no hash of is checked by size and
        // etag only; bytes altered in flight with the size kept pass, and
        // are Hearth's side of the agreement until its hash is known.
        let unverified = f.unverified.contains(&h)
            && n.remote.as_ref().is_some_and(|r| {
                r.hash.is_none() && r.size == s.size && r.etag.is_some() && r.etag == s.remote_etag
            });
        if !on_device || !(f.hearth_ever.contains(&h) || unverified) {
            out.push(found(
                "I3",
                n.local_path.as_ref().map(LocalPath::display),
                format!(
                    "the synced content became {h}, which {} (R27: only a content both sides had)",
                    if on_device {
                        "Hearth never held"
                    } else {
                        "the device's disk never held"
                    }
                ),
            ));
        }
    }
}

/// I11 at a power cut (plan 3.7, steps 2 and 6: the bytes are flushed
/// before the swap, the folder before the trees are committed): a file
/// the engine had recorded as synced, and that held the recorded content
/// before the step and still somewhere when the power went, holds it
/// somewhere on the disk after the cut. A person's own save is durable at
/// once, and a killed process loses nothing; so such a content can be
/// gone only because the engine wrote "synced" into its database, which
/// survives the cut, before the file's bytes or its name were certain
/// to. The engine would then read the gap as the person's delete, or as
/// their edit, and send it to Hearth.
///
/// A content the dying step itself took away before the power went (a
/// remote delete carried out, a replace) is not the cut's doing: I1 and
/// I2 judge that act as in any step (quick seed 20354 on 2f0eff8: a file
/// deleted on Hearth, removed on the device, then the power cut in the
/// database write that recorded it). The disk tells the two apart
/// (`SimDisk::files_before_cut`); where it has no volume of the cut, the
/// content at the step's start stands in.
#[allow(clippy::many_single_char_names)] // the module's own short names: f the facts, n a node, l, s and p its pictures and path, h a content
fn i11_synced_files_survive_a_power_cut(
    f: &StepFacts<'_>,
    on_disk: &BTreeSet<Hash>,
    out: &mut Vec<Found>,
) {
    if !f.power_cut {
        return;
    }
    let before: BTreeMap<&LocalPath, Hash> = f.before.iter().map(|x| (&x.path, x.hash)).collect();
    let at_cut: Option<BTreeSet<Hash>> = f
        .disk
        .files_before_cut()
        .map(|v| v.iter().map(|x| x.hash).collect());
    for n in &f.before_obs.nodes {
        let (Some(l), Some(s), Some(p)) = (&n.local, &n.synced, &n.local_path) else {
            continue;
        };
        let Some(h) = l
            .hash
            .filter(|h| l.kind == Kind::File && s.hash == Some(*h))
        else {
            continue;
        };
        let there_at_cut = at_cut.as_ref().is_none_or(|v| v.contains(&h));
        if before.get(p) == Some(&h) && there_at_cut && !on_disk.contains(&h) {
            out.push(found(
                "I11",
                Some(p.display()),
                format!(
                    "recorded as synced with {h} before the power cut, and that content is nowhere on the disk after it"
                ),
            ));
        }
    }
}

/// I5: a file the engine records as synced, and that has not changed on
/// disk since it recorded it, holds the recorded content.
#[allow(clippy::many_single_char_names)] // as above: f, n, l, s, p, and x a file on the disk
fn i5(obs: &Observation, f: &StepFacts<'_>, out: &mut Vec<Found>) {
    let by_path: BTreeMap<&LocalPath, &DiskFile> = f.after.iter().map(|x| (&x.path, x)).collect();
    for n in &obs.nodes {
        let (Some(l), Some(s), Some(p)) = (&n.local, &n.synced, &n.local_path) else {
            continue;
        };
        if l.kind != Kind::File || l.hash.is_none() || l.hash != s.hash {
            continue;
        }
        let Some(x) = by_path.get(p) else { continue };
        // "Not changed since": identity, size and both times. The change
        // time is the one no program can set, so a save that keeps size
        // and modification time (plan 7.3, "equal across a content
        // change") still shows, and such a file is the person's new
        // content, not an unverified one.
        let unchanged = x.file_id == l.file_id
            && x.size == l.size
            && x.mtime_ns == l.mtime_ns
            && f.disk.ctime(p) == Some(l.ctime_ns);
        if unchanged && Some(x.hash) != l.hash {
            out.push(found(
                "I5",
                Some(p.display()),
                format!(
                    "recorded as synced with {:?}, unchanged since, but holds {}",
                    l.hash, x.hash
                ),
            ));
        }
    }
}

/// I6 from the requests themselves: while the sync root is missing or
/// replaced, no delete is sent to Hearth, whether or not it is still "in
/// flight" when the step ends (plan 3.11: "nothing is deleted anywhere").
/// That holds from the moment the root goes, also inside a step
/// (`root-vanish-at`): a request is known to come after it by its own
/// record (`Logged::root_away`).
fn i6(f: &StepFacts<'_>, out: &mut Vec<Found>) {
    i6_nothing_taken_for_gone(f, out);
    for l in f.requests {
        let away = f.root_before != RootState::Present || l.root_away;
        if away
            && matches!(
                l.write,
                Some(WriteFacts::DeleteFile | WriteFacts::DeleteFolder)
            )
        {
            let when = if f.root_before == RootState::Present {
                "after the sync root went in this step".to_owned()
            } else {
                format!("while the sync root was {:?}", f.root_before)
            };
            out.push(found(
                "I6",
                l.path.clone(),
                format!("{} sent {when}", l.name),
            ));
        }
    }
}

/// I6's earlier half (review N19): a delete decided while the root is not
/// there may be sent only after it is back, when the check of the sent
/// request above no longer sees it. The decision is the engine taking an
/// item for gone: its local picture dropped. In a step that began or
/// ended with the sync root missing, replaced or another volume's (also
/// one in which it went: `root-vanish-at`), no item's local picture is
/// dropped. The engine's own account is read here because the guarantee
/// speaks of what the engine records ("never read as the person deleted
/// everything").
fn i6_nothing_taken_for_gone(f: &StepFacts<'_>, out: &mut Vec<Found>) {
    let Some(after) = f.after_obs else { return };
    if f.root_before == RootState::Present && f.disk.root_state() == RootState::Present {
        return;
    }
    for n in &f.before_obs.nodes {
        let (Some(_), Some(path)) = (&n.local, &n.local_path) else {
            continue;
        };
        if after.node(n.node).is_some_and(|a| a.local.is_none()) {
            out.push(found(
                "I6",
                Some(path.display()),
                format!(
                    "taken for gone while the sync root was {:?} (before the step) and {:?} (after it)",
                    f.root_before,
                    f.disk.root_state()
                ),
            ));
        }
    }
}

// ----- a paused engine -----------------------------------------------------------

/// A paused engine does nothing: no request, no change on disk, and it
/// stays paused (plan 3.11; contract 14.1, "change nothing on disk").
/// `requests` and the two lists of files are those of a step taken while
/// it was paused.
#[must_use]
pub fn paused_step(
    still_paused: bool,
    requests: &[Logged],
    before: &[DiskFile],
    after: &[DiskFile],
) -> Vec<Found> {
    let mut out = Vec::new();
    if !still_paused {
        out.push(found(
            "pause",
            None,
            "a paused engine went on without being told to".into(),
        ));
    }
    for l in requests {
        out.push(found(
            "pause",
            l.path.clone(),
            format!("request {} made while paused", l.name),
        ));
    }
    if before != after {
        out.push(found(
            "pause",
            None,
            format!("disk changed while paused: {}", disk_change(before, after)),
        ));
    }
    out
}

/// What the world itself counts for one crossing a mass-change pause
/// names: the files of the mount removed or replaced on that side since
/// the last confirmation (`Witness::mass`), and the synced files of the
/// mount the plan could still remove or replace there, read from the disk
/// and from Hearth and not from the engine's numbers. On Hearth's side: a
/// synced file the device no longer has with its synced content (a delete
/// or an edit to send). On the device's side: a synced file whose entry
/// Hearth no longer has with that content. An upper bound: a file counted
/// here need not be in the plan. What the last confirmation the engine
/// took approved is taken off, as R1's own count takes it off; a
/// confirmation the engine did not take restarted nothing (quick 111 of
/// the model's seeds on d6c6115: 10 carried out before the first pause,
/// 43 still to come, the plan changed under the confirmation and the
/// engine asked again naming 53). So a crossing the world's count does
/// not reach is none. On the device's side the files so far also hold an
/// edit of the person's kept aside where Hearth's replace of the file
/// was already waiting when the person made it (`MassCount::could`: the
/// device may have counted it before it saw the edit). Returns the files
/// removed or replaced so far and not approved, those that still could
/// be (their keys: what a confirmation approves), and R1's line, the files
/// that are to stay (`files_to_stay`).
fn world_mass_count(
    w: &Witness,
    obs: &Observation,
    disk: &SimDisk,
    hearth: &Hearth,
    mount: &str,
    side: &'static str,
) -> (u64, BTreeSet<String>, u64) {
    let on_disk = person_view(disk);
    let on_hearth = hearth.person_tree();
    let synced: Vec<&NodeView> = obs
        .nodes
        .iter()
        .filter(|n| n.mount.0 == mount && n.synced.as_ref().is_some_and(|s| s.kind == Kind::File))
        .collect();
    let pending: BTreeSet<String> = synced
        .iter()
        .filter(|n| {
            let base = n.synced.as_ref().and_then(|s| s.hash);
            if side == "hearth" {
                let here = n
                    .local_path
                    .as_ref()
                    .and_then(|l| on_disk.get(&l.display()));
                here.copied().flatten() != base || base.is_none()
            } else {
                let entry = n.remote.as_ref().and_then(|r| r.id.0.parse::<u64>().ok());
                let there = entry
                    .and_then(|e| hearth.path_of(e))
                    .and_then(|at| on_hearth.get(&at).copied().flatten());
                there.map(|(hash, _)| hash) != base || base.is_none()
            }
        })
        .filter_map(|n| mass_key(n, side))
        .collect();
    // A count with nothing counted for a quiet day has ended (R1, option
    // (b)), though the world forgets it only when it counts the next file.
    let count = w.mass.get(&(mount.to_owned(), side)).filter(|c| {
        let waited = w.mass_waited.get(&(mount.to_owned(), side)).copied();
        !quiet_since(c.last_ns, waited, w.now_ns)
    });
    let done = count.map_or(0, |c| {
        let fresh = c.fresh.len() as u64;
        // An edit kept aside that the device may have counted before it
        // saw it (`MassCount::could`), unless counted already.
        let could = c
            .could
            .iter()
            .filter(|k| !c.items.contains(*k) && !pending.contains(*k))
            .count() as u64;
        (c.items.len() as u64 - fresh).saturating_sub(c.approved) + fresh + could
    });
    (
        done,
        pending,
        files_to_stay(w, hearth, obs, mount, side, count),
    )
}

/// A mass-change pause names only crossings: every mount and side it
/// names is over the thresholds (R1: more than 50 files and more than a
/// quarter), by the engine's own numbers and by the world's own count
/// (`world_mass_count`; the delta review of 2026-12-04, B3: the test
/// asked that any named item be over, by the engine's numbers alone, so
/// an engine that named every count above zero passed, and its
/// confirmation restarted them all). Returns the findings, and the
/// crossings the world agrees with, each with the files a confirmation
/// approves there (the engine's count, and no more than could still be
/// removed or replaced): what `Witness::mass_confirmed` restarts, and
/// nothing else. With no observation of the engine (`obs` none: the observation
/// failed) the world has no count, and the engine's numbers are judged
/// alone.
#[must_use]
pub fn pause_is_due(
    w: &Witness,
    p: &PauseReason,
    cfg: &Config,
    obs: Option<&Observation>,
    disk: &SimDisk,
    hearth: &Hearth,
) -> (Vec<Found>, Vec<Approved>) {
    let PauseReason::MassChange(v) = p else {
        return (Vec::new(), Vec::new());
    };
    let over = |count: u64, total: u64| {
        count > cfg.mass_change_count
            && count.saturating_mul(1000) > total.saturating_mul(cfg.mass_change_per_mille)
    };
    let mut out = Vec::new();
    let mut agreed = Vec::new();
    if v.items.is_empty() {
        out.push(found(
            "pause",
            None,
            "paused for a mass change that names nothing".into(),
        ));
    }
    for i in &v.items {
        let side = match i.side {
            TreeSide::Local => "device",
            TreeSide::Remote => "hearth",
        };
        // A count above the mount's own number of files counts some file
        // more than once (R1 counts files; quick seed 101: one file
        // counted 51 times, one per pass).
        if i.count > i.total {
            out.push(found(
                "pause",
                None,
                format!(
                    "paused for a mass change counting {} files of a mount that has {}: {:?}",
                    i.count, i.total, i.examples
                ),
            ));
            continue;
        }
        if !over(i.count, i.total) {
            out.push(found(
                "pause",
                None,
                format!(
                    "paused for a mass change naming mount {} on {side}, which by its own numbers is not over the thresholds: {} of {}",
                    i.mount.0, i.count, i.total
                ),
            ));
            continue;
        }
        let Some(obs) = obs else {
            agreed.push((i.mount.0.clone(), side, i.count, BTreeSet::new()));
            continue;
        };
        let (done, still, total) = world_mass_count(w, obs, disk, hearth, &i.mount.0, side);
        let pending = still.len() as u64;
        let count = done + pending;
        if over(count, total) {
            // The confirmation approves what is still to come, no more:
            // the engine's count less what it removed already in this
            // window (R1 lets the first files go before it asks), and no
            // more than could still be removed.
            let to_come = i.count.saturating_sub(done).min(pending);
            agreed.push((i.mount.0.clone(), side, to_come, still));
        } else {
            out.push(found(
                "pause",
                None,
                format!(
                    "paused for a mass change naming mount {} on {side} with {} of {}, where at most {count} of {total} files were or could be removed or replaced since the last confirmation",
                    i.mount.0, i.count, i.total
                ),
            ));
        }
    }
    (out, agreed)
}

// ----- quiet ---------------------------------------------------------------------

/// I7's second half, for steps taken at a settled point, also after the
/// host reported that the network changed and nothing else did: no
/// request but the wait and an ack per mount, nothing changed on disk.
/// `acks` counts the device's acks since its quiet steps began; `mounts`
/// is how many mounts the person has.
pub fn quiet(
    requests: &[Logged],
    before: &[DiskFile],
    after: &[DiskFile],
    acks: &mut usize,
    mounts: usize,
) -> Vec<Found> {
    let mut out = Vec::new();
    // R25: a settled device sends the wait, again each time one ends, and
    // `/sync/ack` once per mount after its last batch (the token's
    // rotation and the slow timer's retry of an item listed as waiting do
    // not go through `Remote` in a run short of that timer). A read of
    // the feed, a listing, the mounts or hello there is against I7, also
    // after a network change (quick 23 on bcdeee8: an ack after the last
    // page was read was taken for one).
    for l in requests.iter().filter(|l| l.name != "wait") {
        if l.name == "ack" && *acks < mounts {
            *acks += 1;
            continue;
        }
        out.push(found(
            "I7",
            l.path.clone(),
            format!("request {} at a settled point", l.name),
        ));
    }
    if before != after {
        out.push(found(
            "I7",
            None,
            format!(
                "disk changed at a settled point: {}",
                disk_change(before, after)
            ),
        ));
    }
    out
}

// ----- a settled point -------------------------------------------------------------

/// What a settled device shows.
pub struct SettledFacts<'a> {
    /// The device's name, as Hearth's note of who wrote names it.
    pub device: &'a str,
    /// The device's disk.
    pub disk: &'a SimDisk,
    /// The engine's observation.
    pub obs: &'a Observation,
    /// The engine's settings (the ignore rules, R16).
    pub cfg: &'a Config,
    /// Hearth.
    pub hearth: &'a Hearth,
    /// Every name (a path's last part, NFC) a person gave a file or wrote
    /// a file's content under, on any side, in the run so far
    /// (`person_file_name`): a file a person named like a conflict copy
    /// and then changed on two sides is a conflict like any other (I9).
    pub person_names: &'a BTreeSet<String>,
}

/// The name a person's act gives a file or writes a file's content
/// under (NFC), if it does: a create, an edit, a copy's target, a
/// rename's target, a folder made a file. What I9 needs to tell a
/// conflict of a file a person named like a copy from a copy of the
/// engine's own copy.
#[must_use]
pub fn person_file_name(act: &Act) -> Option<String> {
    let path = match act {
        Act::Create { path, .. } | Act::Edit { path, .. } | Act::Retype { path, .. } => path,
        Act::Copy { to, .. } | Act::Rename { to, .. } => to,
        _ => return None,
    };
    Some(name_of(path).nfc().collect())
}

/// Judges a settled device: I2's bound, I8, I9 and I10 as the world
/// shows them.
pub fn settled(w: &mut Witness, f: &SettledFacts<'_>) -> Vec<Found> {
    let mut out = Vec::new();
    let files = f.disk.files();
    let hearth_hashes = f.hearth.all_hashes();
    // I2's bound (R24 (c) and (e)): at a settled point a content that
    // was not recorded as synced and was taken from every real name is at
    // a real name again (its conflict copy's), or on Hearth (the copy was
    // uploaded and a person removed it since), or a person removed it
    // here. The double fault's leftover may stay in `recovered/` if it is
    // listed `recovered`.
    let real: BTreeSet<Hash> = files
        .iter()
        .filter(|x| !engine_path(&x.path))
        .map(|x| x.hash)
        .collect();
    let kept_recovered: BTreeSet<Hash> = files
        .iter()
        .filter(|x| in_recovered(&x.path))
        .map(|x| x.hash)
        .collect();
    let recovered = f
        .obs
        .problems
        .iter()
        .any(|p| p.kind == ProblemKind::Recovered);
    for (h, tick) in std::mem::take(&mut w.window) {
        let double_fault = w.lost_after_crash && kept_recovered.contains(&h) && recovered;
        if !real.contains(&h)
            && !hearth_hashes.contains(&h)
            && !w.person_removed.contains(&h)
            && !double_fault
        {
            out.push(found(
                "I2",
                None,
                format!(
                    "content {h}, not recorded as synced and taken from its name at step {tick}, is at no real name at the settled point"
                ),
            ));
        }
    }
    let mut tree = f.hearth.person_tree();
    // A mount Hearth said to ask about and this person has not allowed is
    // not synced here (4, `prompt: ask`): its folder and what is in it are
    // left out of the comparison. Whatever the device has there is still
    // compared, as anything the device holds that Hearth does not, unless
    // it is listed `NotSelected` (the plan's 3.13), which `listings`
    // judges and excuses with all below it.
    for m in f
        .hearth
        .state
        .mounts
        .iter()
        .filter(|m| m.present && m.is_outside())
    {
        if !w.allowed_mounts.contains(&m.id) {
            tree.retain(|p, _| !within(p, &m.path));
        }
    }
    let (untrue, excused) = listings(w, f, &tree);
    out.extend(untrue);
    out.extend(e2ee_moves_kept(w, f, &excused));
    out.extend(mount_places_kept(w, f));
    out.extend(removed_mount_folders_stay_removed(w, f));
    mount_folders_held(w, f);
    out.extend(i8_trees_equal(f, &tree, &excused, &w.unverified));
    out.extend(folder_deletes_keep_what_f_keeps(w, f));
    let kind = f.disk.kind();
    // What this device holds as synced now, F's premise for the period to
    // come: not what is inside a mount it does not sync. A mount the
    // person allows later is read afresh, and its items are the device's
    // base only once the engine has paired them (quick seed 20750 on
    // c176228: the folder `Ext/p1` deleted just after `allow-mount`, its
    // child never yet on the device, rightly kept on Hearth by R21 part 3).
    let not_synced_here: Vec<&str> = f
        .hearth
        .state
        .mounts
        .iter()
        .filter(|m| m.present && m.is_outside() && !w.allowed_mounts.contains(&m.id))
        .map(|m| m.path.as_str())
        .collect();
    w.settled_exact = f
        .hearth
        .person_ids()
        .into_iter()
        .filter(|(p, _)| !not_synced_here.iter().any(|m| within(p, m)))
        .collect();
    w.settled_ids = w
        .settled_exact
        .iter()
        .map(|(p, id)| (key(kind, p), *id))
        .collect();
    // R19-local (the lead's ruling on quick 23208, 2026-12-06): a conflict
    // copy with its original's content is excused only where a `bitrot`
    // fault altered a read of that content (the compare a lost database
    // makes, decided by the altered read, keeps both; nothing is lost).
    // Any other copy of identical content is still I9's.
    out.extend(bitrot_copies_excused(
        i9_conflict_copies(&tree, f.person_names),
        &tree,
        &w.bitrot_read,
    ));
    out.extend(transient_names_listed(w, f, &tree));
    w.settled();
    out
}

/// R15 as R53 point 7 amends it: at a settled point a name on Hearth is
/// the transient name of a running device only where that device lists
/// it `swap_interrupted`. Judged for this device's own names (its label
/// in the mark), by entry id: the listed node's Hearth entry is the one
/// at that path. A device whose history was lost leaves such a name as an
/// ordinary one (R53 point 6), and so is not judged for it.
fn transient_names_listed(
    w: &Witness,
    f: &SettledFacts<'_>,
    tree: &BTreeMap<String, Option<(Hash, i64)>>,
) -> Vec<Found> {
    if w.swap_names_ordinary {
        return Vec::new();
    }
    let device = &f.cfg.device_name;
    let listed: BTreeSet<u64> = f
        .obs
        .problems
        .iter()
        .filter(|p| p.kind == ProblemKind::SwapInterrupted)
        .filter_map(|p| entry_of(p.node.and_then(|n| f.obs.node(n))))
        .collect();
    tree.keys()
        .filter(|path| is_own_transient_name(name_of(path), device))
        .filter(|path| f.hearth.at_path(path).is_none_or(|id| !listed.contains(&id)))
        .map(|path| {
            found(
                "R15",
                Some(path.clone()),
                "a transient name of this device's swap is on Hearth at a settled point, and the device does not list it swap_interrupted".into(),
            )
        })
        .collect()
}

/// Whether a name has the form of the transient names this device's
/// swaps give (R53 point 2: 3.5.1's form with the word `swap`,
/// `<stem> (swap <device>, <time>[ <n>])<.ext>`), written here from the
/// plan, not taken from the engine. The simulated devices' names are
/// plain words, which the label of R3 keeps as they are.
///
/// The marker must close the name: after its bracket comes nothing, or
/// the extension alone (R2: what follows the last dot). A name that only
/// holds the marker inside its stem is another name: a conflict copy of
/// an item under a transient name, `f (swap Desk, ...) (conflict Lap,
/// ...).txt`, is a new item another device made (3.5.1), an ordinary
/// name (quick seed 20241 on 2f0eff8).
fn is_own_transient_name(name: &str, device: &str) -> bool {
    let mark = format!(" (swap {device}, ");
    name.match_indices(&mark).any(|(at, _)| {
        let after = &name[at + mark.len()..];
        after.find(')').is_some_and(|close| {
            let rest = &after[close + 1..];
            rest.is_empty() || rest.strip_prefix('.').is_some_and(|ext| !ext.contains('.'))
        })
    })
}

/// The Hearth places of the other items of a circle of names that `node`
/// is in (R53 point 1): the item wants, on Hearth, the place it has on
/// the device; the entry Hearth has there wants the place it has on the
/// device, and so on. Followed by entry id through the engine's nodes,
/// for as many steps as there are nodes; empty when the chain does not
/// come back to the item (then there is no circle, only a wait).
fn circle_places(node: Option<&NodeView>, f: &SettledFacts<'_>) -> Vec<String> {
    let Some(start) = node else {
        return Vec::new();
    };
    let mut places = Vec::new();
    let mut cur = start;
    for _ in 0..f.obs.nodes.len() {
        let Some(wanted) = cur.local_path.as_ref().map(LocalPath::display) else {
            return Vec::new();
        };
        let nfc: String = wanted.nfc().collect();
        let Some(id) = f.hearth.at_path(&nfc) else {
            return Vec::new();
        };
        let Some(next) = f.obs.nodes.iter().find(|n| entry_of(Some(n)) == Some(id)) else {
            return Vec::new();
        };
        if next.node == start.node {
            return places;
        }
        places.push(nfc);
        cur = next;
    }
    Vec::new()
}

/// Whether a device path is a place an item could move to on Hearth now:
/// its folder is there and nothing has its name (Hearth compares names
/// as given, in NFC: sync-api.md 13).
fn place_free_on_hearth(hearth: &Hearth, local: &str) -> bool {
    let nfc: String = local.nfc().collect();
    hearth.at_path(parent_of(&nfc)).is_some() && hearth.at_path(&nfc).is_none()
}

/// The Hearth entry a node's picture of Hearth names, as the simulated
/// server numbers its entries.
fn entry_of(node: Option<&NodeView>) -> Option<u64> {
    node.and_then(|n| n.remote.as_ref())
        .and_then(|r| r.id.0.parse::<u64>().ok())
}

/// A path's comparison form on a volume: NFC, then the volume's key.
fn key(kind: VolumeKind, path: &str) -> String {
    path.split('/')
        .map(|c| {
            let nfc: String = c.nfc().collect();
            String::from_utf8_lossy(&kind.key(nfc.as_bytes())).into_owned()
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Whether `path` is `base` or below it.
pub(crate) fn within(path: &str, base: &str) -> bool {
    path == base
        || path
            .strip_prefix(base)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn covered(excused: &BTreeSet<String>, k: &str) -> bool {
    excused.iter().any(|e| within(k, e))
}

fn parent_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(a, _)| a)
}

fn name_of(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, b)| b)
}

/// What a device's disk shows a person, by path (text): folders as
/// `None`, files with their content. Names that are not UTF-8 are left
/// out (they cannot sync; the engine lists them).
#[must_use]
pub fn person_view(disk: &SimDisk) -> BTreeMap<String, Option<Hash>> {
    // R14: the engine's names are told "as the volume compares names"
    // (quick 21264: a person's `N5.HEARTHTMP` on a volume that folds
    // case is an engine name, never synced; the bytes' own test took it
    // for a real name).
    let kind = disk.kind();
    // `.hearthsync` is the engine's at the root only; a `*.hearthtmp`
    // name in any folder.
    let suffix = kind.key(TEMP_SUFFIX.as_bytes());
    let engine_path = |p: &LocalPath| {
        engine_path(p)
            || p.0
                .first()
                .is_some_and(|n| kind.key(&n.0) == kind.key(ENGINE_DIR.as_bytes()))
            || p.0.iter().any(|n| kind.key(&n.0).ends_with(&suffix))
    };
    let mut out = BTreeMap::new();
    for f in disk.files() {
        if engine_path(&f.path) {
            continue;
        }
        if let Some(p) = utf8_path(&f.path) {
            out.insert(p, Some(f.hash));
        }
    }
    for p in disk.folders() {
        if engine_path(&p) {
            continue;
        }
        if let Some(s) = utf8_path(&p) {
            out.insert(s, None);
        }
    }
    out
}

fn utf8_path(p: &LocalPath) -> Option<String> {
    let parts: Option<Vec<&str>> = p.0.iter().map(|n| n.as_str()).collect();
    Some(parts?.join("/"))
}

/// What the comparison of trees leaves out, and how names map. A true
/// listing excuses its item, and below it only what its kind names
/// (review N3): never Hearth's items that a device should still fetch,
/// unless the kind says the device cannot have them.
#[derive(Default)]
struct Excused {
    /// Paths (comparison keys) left out with everything below them, on
    /// both sides.
    paths: BTreeSet<String>,
    /// Paths left out themselves, on both sides, nothing below them.
    exact: BTreeSet<String>,
    /// Paths below which what is on the device only is left out: what a
    /// refusal of Hearth's (rights, quota) keeps from going up. What
    /// Hearth has there is still compared.
    device_only_below: BTreeSet<String>,
    /// Hearth's path (NFC, as Hearth spells it: never the volume's key,
    /// which another item of a name clash shares, R42) to the device's
    /// comparison key, for one item under two paths and what is below it.
    renamed: Vec<(String, String)>,
    /// R-E2EE-MOVE (review P11): Hearth's side only, at Hearth's path (as
    /// Hearth spells it) and below, and only while the entry there is
    /// this one: the old place of a synced item the device moved into a
    /// refused top folder, which Hearth keeps as it is while it waits.
    hearth_entry: Vec<(String, u64)>,
    /// Hearth's paths (volume keys) of listed items that only Hearth has,
    /// each excused with all below it: left out on Hearth's side by
    /// Hearth's own path, whatever pair the folders above are compared
    /// through.
    hearth_only: BTreeSet<String>,
}

/// Hearth holds the node's own entry at `at` (NFC): the node's Hearth path
/// names that item and not another entry that stands there now. A node
/// with no entry has no Hearth path.
fn entry_is_at(hearth: &Hearth, node: Option<&NodeView>, at: &str) -> bool {
    let nfc: String = at.nfc().collect();
    node.and_then(|n| n.remote.as_ref()).is_some_and(|r| {
        hearth
            .at_path(&nfc)
            .is_some_and(|e| e.to_string() == r.id.0)
    })
}

/// The two paths of a listed node: on the device and on Hearth.
fn node_paths(node: Option<&NodeView>) -> (Option<String>, Option<String>) {
    match node {
        Some(n) => (
            n.local_path.as_ref().map(LocalPath::display),
            n.remote_path.as_ref().map(|r| r.join("/")),
        ),
        None => (None, None),
    }
}

/// I10, "listed with the reason": every listing is checked against the
/// world. A true one excuses its path from the comparison of trees; an
/// untrue one is a finding and excuses nothing.
fn listings(
    w: &Witness,
    f: &SettledFacts<'_>,
    tree: &BTreeMap<String, Option<(Hash, i64)>>,
) -> (Vec<Found>, Excused) {
    let kind = f.disk.kind();
    let local = person_view(f.disk);
    let mut out = Vec::new();
    let mut ex = Excused::default();
    // True `NameClash` listings of an item only Hearth has, by Hearth's
    // path: excused once every pair is known (below the loop).
    let mut clashes_on_hearth: Vec<(String, String)> = Vec::new();
    for p in &f.obs.problems {
        let node = p.node.and_then(|n| f.obs.node(n));
        let (l, r) = node_paths(node);
        if let Some(why) = listing_untrue(p, node, w, f, tree, &local) {
            out.push(found(
                "I10",
                Some(p.path.clone()),
                format!("listed {:?}, which is not so: {why}", p.kind),
            ));
            continue;
        }
        // A listing excuses the item it names, by its entry: Hearth's path
        // of the node counts only while the node's own entry stands there,
        // never another entry at that path later (the lead on quick
        // 21612, 2026-12-05).
        let r = r.filter(|at| entry_is_at(f.hearth, node, at));
        match (p.kind, &l, &r) {
            // R10: only the name stays behind; the item and what is below
            // it are compared under the device's name.
            (ProblemKind::NameNotHoldable, Some(l), Some(r)) if l != r => {
                ex.renamed.push((r.nfc().collect(), key(kind, l)));
            }
            // A moved mount's folder (docs/model-needs.md, `mount_root`:
            // "What is in it syncs through the pair by identity"): only
            // the place differs. The folder and all below it are compared
            // through the pair, nothing is left out (the delta review of
            // 2026-12-04, B2a: as a `Refused` listing it left out the
            // whole mount on both sides).
            (ProblemKind::Refused, Some(l), Some(r)) if l != r && moved_mount_root(&p.reason) => {
                ex.renamed.push((r.nfc().collect(), key(kind, l)));
            }
            // An item of Hearth's that waits there because the device
            // holds another item at its name: decided below the loop.
            (ProblemKind::NameClash, None, Some(r)) => {
                clashes_on_hearth.push((r.clone(), p.path.clone()));
            }
            // A problem that passes on its own excuses nothing at a
            // settled point (docs/model-needs.md, `transient`).
            (ProblemKind::HashMismatch | ProblemKind::StillChanging, _, _) => {}
            // I10: left where it is on the side that has it, listed: the
            // item, and below it what the kind names.
            (listed_kind, _, _) => {
                // One item under two paths (docs/model-needs.md, "One item
                // under two paths"): the device's item stands for Hearth's,
                // and what is below Hearth's is compared below the
                // device's; the listing excuses the item at its device
                // path. Not for a swap left half way: Hearth has another
                // item at the device's place (R53 point 6, below).
                let paired = match (&l, &r) {
                    (Some(l), Some(r)) if l != r && listed_kind != ProblemKind::SwapInterrupted => {
                        ex.renamed.push((r.nfc().collect(), key(kind, l)));
                        true
                    }
                    _ => false,
                };
                let mine: Vec<String> = if paired {
                    l.iter().map(|x| key(kind, x)).collect()
                } else {
                    [Some(&p.path), l.as_ref(), r.as_ref()]
                        .into_iter()
                        .flatten()
                        .map(|x| key(kind, x))
                        .collect()
                };
                let set = match excused_below(listed_kind) {
                    Below::Everything => &mut ex.paths,
                    Below::Nothing => &mut ex.exact,
                    Below::DeviceOnly => {
                        ex.device_only_below.extend(mine.iter().cloned());
                        &mut ex.exact
                    }
                };
                set.extend(mine);
                // An item only Hearth has, listed with all below it: also
                // by Hearth's own path, for where a folder above it is
                // compared through a pair (`i8_trees_equal`).
                if let (None, Some(r), Below::Everything) = (&l, &r, excused_below(listed_kind)) {
                    ex.hearth_only.insert(key(kind, r));
                }
                if listed_kind == ProblemKind::MountPlaceTaken {
                    out.extend(waiting_mount_paired(w, f, &p.path, &mut ex));
                }
                // The lead's ruling on R-E2EE-MOVE: a synced item the
                // device moved into a top folder refused e2ee_required waits
                // with the folder, held by the folder's one listing; Hearth
                // keeps it at its old place, which the comparison leaves
                // out (with what is below it) exactly while the listing is
                // true.
                // Followed by Hearth's entry, not by the path alone (review
                // P11): only Hearth's side is left out, and only while the
                // entry at that path is the item's own.
                if listed_kind == ProblemKind::E2eeRequired
                    && let Some(top) = l.as_ref()
                {
                    let inside = format!("{top}/");
                    for n in &f.obs.nodes {
                        let (nl, nr) = node_paths(Some(n));
                        let entry = n.remote.as_ref().and_then(|v| v.id.0.parse::<u64>().ok());
                        if let (Some(nl), Some(nr), Some(entry)) = (nl, nr, entry)
                            && nl.starts_with(&inside)
                            && !nr.starts_with(&inside)
                        {
                            ex.hearth_entry.push((nr.nfc().collect(), entry));
                        }
                    }
                }
            }
        }
    }
    // The lead's ruling on quick 21031 (2026-12-04, from the plan's R42):
    // where the name on the device is held by the device's end of a pair
    // (a mount's folder waiting at its old place while Hearth has another
    // item there), the listed item and what is below it wait on Hearth,
    // and only they are left out: by Hearth's path and entry, on Hearth's
    // side, so that what is in the pair is still compared at that name.
    // Any other name clash leaves out the name on both sides, as before.
    for (r, listed_at) in clashes_on_hearth {
        let at = key(kind, &r);
        match f.hearth.at_path(&r) {
            Some(entry) if ex.renamed.iter().any(|(_, l)| *l == at) => {
                ex.hearth_entry.push((r.nfc().collect(), entry));
            }
            _ => {
                ex.paths.insert(at);
                ex.paths.insert(key(kind, &listed_at));
            }
        }
    }
    out.extend(clashes_have_a_holder(f, tree));
    out.extend(refused_items_are_retried(w, f));
    (out, ex)
}

/// R46, the other half of the lead's ruling on quick 21545: a listing
/// for a refusal of Hearth's is true until the item's retry is due, "and
/// the retry does come when due". An item listed for a lock, a quota or
/// a scanner that is down whose last refusal the device received longer
/// ago than twice the slow timer's period (`Config::problem_retry_s`: one
/// period to come due, one for a timer that fires for all listed items
/// at once) was not tried again: a finding. The time is the device's at
/// its last step.
///
/// A `read_only` listing has no timer (R46: an item refused for rights
/// waits for a change the feed or the disk reports). What is due instead
/// is the read of the mounts that a 403 against the rights the device
/// holds must cause (the lead's rule for the final set, 2026-12-05,
/// docs/decisions.md of that day): an item listed `read_only` where the
/// mount gives every right, on a first refusal that no answer to
/// `mounts` followed, was left on a refusal the rights it holds do not
/// explain: a finding. (At a settled point the rights the device holds
/// are Hearth's: a change of them changes the mounts tag the feed
/// reports.)
fn refused_items_are_retried(w: &Witness, f: &SettledFacts<'_>) -> Vec<Found> {
    let bound_ns = i64::try_from(f.cfg.problem_retry_s)
        .unwrap_or(i64::MAX)
        .saturating_mul(2_000_000_000);
    let mut out = Vec::new();
    for p in &f.obs.problems {
        // A `denied` listing whose denial ended: the engine looks at the
        // place again at its slow timer's next firing (E39, E47), within
        // one period of the end, as the model holds it (R46); after that
        // the listing stands for nothing (the lead's ruling on M7,
        // 2026-12-06: the world passed it). One period, not the two a
        // refusal received gets: the end needs no try of its own to come
        // due, the timer firing for every listed item.
        if p.kind == ProblemKind::Denied {
            let (l, r) = node_paths(p.node.and_then(|n| f.obs.node(n)));
            let ended = [Some(&p.path), l.as_ref(), r.as_ref()]
                .into_iter()
                .flatten()
                .filter_map(|path| w.denial_ended_over(path))
                .max();
            if let Some(at) = ended
                && w.now_ns.saturating_sub(at) > bound_ns / 2
            {
                out.push(found(
                    "I10",
                    Some(p.path.clone()),
                    format!(
                        "listed Denied {} s after its denial ended, not looked at again since (E39, E47: the slow look, every {} s)",
                        (w.now_ns - at) / 1_000_000_000,
                        f.cfg.problem_retry_s
                    ),
                ));
            }
            continue;
        }
        let kinds: &[Refusal] = match p.kind {
            ProblemKind::Locked => &[Refusal::Locked],
            ProblemKind::Quota => &[Refusal::Quota],
            ProblemKind::ScanUnavailable => &[Refusal::ScanUnavailable],
            ProblemKind::ReadOnly => &[],
            _ => continue,
        };
        let (l, r) = node_paths(p.node.and_then(|n| f.obs.node(n)));
        let places = [Some(&p.path), l.as_ref(), r.as_ref()];
        if p.kind == ProblemKind::ReadOnly {
            // A mount without the right is a standing reason.
            let rights = f
                .hearth
                .perms_at(l.as_ref().or(r.as_ref()).unwrap_or(&p.path));
            if rights.is_some_and(|x| x & FULL_RIGHTS != FULL_RIGHTS) {
                continue;
            }
            let unread = places.into_iter().flatten().any(|path| {
                w.no_permission_standing(path)
                    .any(|n| !n.answered && !n.second)
            });
            if unread {
                out.push(found(
                    "I10",
                    Some(p.path.clone()),
                    "listed ReadOnly by a no_permission refusal that no answer to mounts followed, where the mount gives every right (a 403 against the rights held has the mounts read again: docs/decisions.md, 2026-12-05)".to_owned(),
                ));
            }
            continue;
        }
        let last = places
            .into_iter()
            .flatten()
            .filter_map(|path| w.refusal_last_received(path, kinds))
            .max();
        if let Some(at) = last
            && w.now_ns.saturating_sub(at) > bound_ns
        {
            out.push(found(
                "I10",
                Some(p.path.clone()),
                format!(
                    "listed {:?} for a refusal received {} s ago and not tried again since (R46: the slow timer's retry, every {} s)",
                    p.kind,
                    (w.now_ns - at) / 1_000_000_000,
                    f.cfg.problem_retry_s
                ),
            ));
        }
    }
    out
}

/// The lead's rule on quick 20556 (2026-12-04): "a listing whose only
/// reason is another item's listing ends when that item's own reason
/// ends; no pair may hold each other up." Plan 3.8 and R42: of the items
/// at one name the holder keeps the name and syncs, or is listed for a
/// reason of its own; only the others wait, listed `name_clash`. So among
/// the items at a name where a `name_clash` listing stands (the device's
/// by their disk item, Hearth's by their entry, as the volume compares
/// names), one at least is not itself listed `name_clash`. Two listed
/// only for each other, or a ring of more, is one finding at the name
/// (the review of 2026-12-04, F5: each listing found "another item at the
/// name" in the other, and both passed for good). A listing without a
/// node names no item and is left to its own test.
fn clashes_have_a_holder(
    f: &SettledFacts<'_>,
    tree: &BTreeMap<String, Option<(Hash, i64)>>,
) -> Vec<Found> {
    let kind = f.disk.kind();
    // The items listed `name_clash`, and the names (volume keys) the
    // listings stand at.
    let mut clash_items: BTreeSet<u128> = BTreeSet::new();
    let mut clash_entries: BTreeSet<u64> = BTreeSet::new();
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for p in &f.obs.problems {
        let Some(n) = p.node.and_then(|n| f.obs.node(n)) else {
            continue;
        };
        if p.kind != ProblemKind::NameClash {
            continue;
        }
        let (l, r) = node_paths(Some(n));
        if let Some(l) = &l {
            clash_items.extend(
                f.disk
                    .item_id(&LocalPath::from_strs(&l.split('/').collect::<Vec<_>>())),
            );
        }
        clash_entries.extend(n.remote.as_ref().and_then(|x| x.id.0.parse::<u64>().ok()));
        for at in [l, r].into_iter().flatten() {
            names.entry(key(kind, &at)).or_insert(at);
        }
    }
    let mut out = Vec::new();
    for (name, shown) in names {
        let here = person_view(f.disk)
            .into_keys()
            .filter(|x| key(kind, x) == name)
            .filter_map(|x| {
                f.disk
                    .item_id(&LocalPath::from_strs(&x.split('/').collect::<Vec<_>>()))
            })
            .collect::<Vec<_>>();
        let there = tree
            .keys()
            .filter(|x| key(kind, x) == name)
            .filter_map(|x| f.hearth.at_path(x))
            .collect::<Vec<_>>();
        let a_holder = here.iter().any(|x| !clash_items.contains(x))
            || there.iter().any(|x| !clash_entries.contains(x));
        if !a_holder && here.len() + there.len() > 1 {
            out.push(found(
                "I10",
                Some(shown),
                "every item at this name is listed name_clash for another: none holds the name (the lead's rule on quick 20556: no pair may hold each other up)".to_owned(),
            ));
        }
    }
    out
}

/// The lead's ruling on R-E2EE-MOVE as a world rule (review 2026-12-01
/// P11): a synced item the device moved into a top folder refused
/// `e2ee_required` waits with the folder, and Hearth's entry stays
/// exactly as it is: not deleted, trashed, moved or brought back. Judged
/// by the entry at each settled point for the items that waited at the
/// last one and wait still (the engine's node still under a listed top
/// folder), unless somebody else acted on that place since (the web, an
/// operator, another device). Then the items waiting now are kept for
/// the next settled point.
fn e2ee_moves_kept(w: &mut Witness, f: &SettledFacts<'_>, ex: &Excused) -> Vec<Found> {
    let mut out = Vec::new();
    let waiting_now: BTreeMap<u64, (u64, String)> = f
        .obs
        .nodes
        .iter()
        .filter_map(|n| {
            let (_, nr) = node_paths(Some(n));
            let nr: String = nr?.nfc().collect();
            ex.hearth_entry
                .iter()
                .find(|(at, _)| *at == nr)
                .map(|(at, id)| (n.node.0, (*id, at.clone())))
        })
        .collect();
    let still_listed = |node: u64| {
        f.obs.nodes.iter().any(|n| {
            n.node.0 == node
                && n.local_path.as_ref().is_some_and(|lp| {
                    let lp = lp.display();
                    f.obs.problems.iter().any(|p| {
                        p.kind == ProblemKind::E2eeRequired
                            && lp.starts_with(&format!("{}/", p.path))
                    })
                })
        })
    };
    let touched = |at: &str| {
        w.others_acted_everywhere
            || w.others_acted
                .iter()
                .any(|o| within(at, o) || within(o, at))
    };
    for (node, (entry, at)) in &w.e2ee_waiting {
        if !still_listed(*node) || touched(at) {
            continue;
        }
        let now = f
            .hearth
            .path_of(*entry)
            .map(|p| p.nfc().collect::<String>());
        if now.as_deref() != Some(at.as_str()) {
            out.push(found(
                "I8",
                Some(at.clone()),
                format!(
                    "an item moved into a top folder refused e2ee_required waits, and Hearth's entry at its old place is no longer there (now {now:?}): it must stay exactly as it is"
                ),
            ));
        }
    }
    w.e2ee_waiting = waiting_now;
    out
}

/// The lead's rulings on E49 and E62, judged from the world's own record
/// of what each device knew: a folder at a present mount's place that the
/// device's person made (or moved there), that the device never knew as
/// that mount's folder, and that holds anything, is the person's own. It
/// is listed `mount_place_taken` by the settled point, and nothing of it
/// goes up into the mount: no file below it on the device is on Hearth
/// below the mount's place with the same content unless Hearth had an
/// entry at that path at the last settled point. A person's folder that
/// stands there empty at a settled point becomes the mount's (it is the
/// mount's root from then on). Not judged on a device whose history was
/// lost (which folders it knew is the engine's record then).
fn mount_places_kept(w: &mut Witness, f: &SettledFacts<'_>) -> Vec<Found> {
    let mut out = Vec::new();
    if w.history_lost {
        return out;
    }
    let kind = f.disk.kind();
    let local = person_view(f.disk);
    let tree = f.hearth.person_tree();
    let mounts: Vec<(String, bool)> = f
        .hearth
        .state
        .mounts
        .iter()
        .filter(|m| m.present && !m.path.is_empty() && m.kind != "home")
        // A mount Hearth asks about that this device's person never
        // allowed is not synced here: a folder of theirs at its place is
        // a choice not to sync, listed not_selected (E54), not a place
        // taken (the lead's ruling on quick 23649).
        .filter(|m| !m.is_outside() || w.allowed_mounts.contains(&m.id))
        // A folder made again under the mount's number on a volume
        // without birth times is the mount's to the engine (limits 1 and
        // 2 of "A folder's identity"; the lead's rule for the final set,
        // 2026-12-05): not judged as the person's here.
        .filter(|m| !made_again_under_its_number(w, f.disk, m))
        .map(|m| (m.path.clone(), w.mounts_folder_removed.contains(&m.id)))
        .collect();
    for (at, removed) in mounts {
        let place = LocalPath::from_strs(&at.split('/').collect::<Vec<_>>());
        let Some(item) = f.disk.item_id(&place) else {
            continue;
        };
        if !f.disk.is_folder(&place) || w.known_mount_folders.contains(&item) {
            continue;
        }
        // A folder the engine made there is the mount's.
        if !w.person_folders.contains(&item) {
            w.known_mount_folders.insert(item);
            continue;
        }
        let below: Vec<(&String, &Option<Hash>)> = local
            .iter()
            .filter(|(p, _)| *p != &at && within(p, &at))
            .collect();
        // An empty folder of the person's becomes the root of a mount
        // that arrives or moves there (E49), never of one whose folder
        // the person removed: what the person puts at that place, "a
        // file or a folder, full or empty, is theirs" (the ruling of
        // 2026-12-02, point 2; the lead on quick 20837).
        if below.is_empty() && !removed {
            w.known_mount_folders.insert(item);
            continue;
        }
        let listed = f.obs.problems.iter().any(|p| {
            p.kind == ProblemKind::MountPlaceTaken && key(kind, &p.path) == key(kind, &at)
        });
        if !listed {
            out.push(found(
                "I10",
                Some(at.clone()),
                "a folder of the person's own at a mount's place, never known as the mount's and holding something (or put where the person removed the mount's folder), is not listed mount_place_taken (the lead's rulings on E49, E62 and of 2026-12-02)".to_owned(),
            ));
        }
        for (p, h) in below {
            let Some(h) = h else { continue };
            let nfc: String = p.nfc().collect();
            let up = tree.get(&nfc).is_some_and(|v| v.map(|x| x.0) == Some(*h));
            if up && !w.settled_ids.contains_key(&key(kind, p)) {
                out.push(found(
                    "I10",
                    Some(p.clone()),
                    "a file of the person's folder at a mount's place, never known as the mount's, went up into the mount (the lead's rulings on E49, E62)".to_owned(),
                ));
            }
        }
    }
    out
}

/// What a true listing of a kind excuses below its item.
enum Below {
    /// The item's whole subtree, on both sides: what is below cannot sync
    /// either (a folder the device cannot make or hold, a share that left
    /// with its folder kept, a folder the device may not read).
    Everything,
    /// Nothing: the item alone (a locked file, a folder kept for ignored
    /// items, whose ignored items the rules leave out anyway).
    Nothing,
    /// What is on the device only: a refusal of Hearth's keeps the
    /// device's changes from going up and nothing from coming down.
    DeviceOnly,
}

/// How a standing fault of the disk kept the engine from an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Blocked {
    /// The disk denies access (`fault deny`): the engine's `denied`.
    Denied,
    /// Another program holds it open (`fault in-use`): `in_use`.
    InUse,
}

/// The lead's ruling on quick 21045 (2026-12-04, from the plan's R10),
/// for a true `MountPlaceTaken` listing at `place`: while a folder of the
/// person's own holds a mount's place, the mount goes on syncing both
/// ways at its old place on the device. The folder the device held as the
/// mount's own (`Witness::mount_folders`), standing elsewhere, is the
/// device's end of the mount: Hearth's mount and all in it are compared
/// there through the pair, by identity, nothing of it left out, and the
/// folder is listed, as any item whose place differs from Hearth's is
/// (returned as a finding when it is not). The person's folder at the
/// place stays excused, with all below it, on the device.
fn waiting_mount_paired(
    w: &Witness,
    f: &SettledFacts<'_>,
    place: &str,
    ex: &mut Excused,
) -> Option<Found> {
    let kind = f.disk.kind();
    let mounts = &f.hearth.state.mounts;
    let m = mounts
        .iter()
        .find(|m| m.present && key(kind, &m.path) == key(kind, place))?;
    let old = mount_folder_place(w, f.disk, &m.id)?.display();
    if key(kind, &old) == key(kind, &m.path) {
        return None;
    }
    ex.renamed.push((m.path.nfc().collect(), key(kind, &old)));
    let listed = f.obs.problems.iter().any(|q| {
        let at = q.node.and_then(|n| f.obs.node(n));
        let at = node_paths(at).0.unwrap_or_else(|| q.path.clone());
        key(kind, &at) == key(kind, &old)
    });
    (!listed).then(|| {
        found(
            "I10",
            Some(old),
            format!(
                "the folder of the mount at {:?}, which waits here while a folder of the person's holds its place, is not listed",
                m.path
            ),
        )
    })
}

/// The ruling of 2026-12-02 on a mount's folder the person deleted on the
/// device, point 1, as the world's own rule (the delta review of
/// 2026-12-04, N4: only the model and a scenario's `expect` lines held
/// it): while the record of the removal stands (`Witness::
/// mounts_folder_removed`: until a lost database or a confirmed replaced
/// root, and through a restore of Hearth), a present mount this device
/// syncs is listed `mount_root_missing` at its place on Hearth, and its
/// folder is not made again: a folder at the place is one the person
/// made or moved there. With the root away nothing is judged.
fn removed_mount_folders_stay_removed(w: &Witness, f: &SettledFacts<'_>) -> Vec<Found> {
    let mut out = Vec::new();
    if f.disk.root_state() != RootState::Present {
        return out;
    }
    let kind = f.disk.kind();
    for m in &f.hearth.state.mounts {
        let synced = !m.is_outside() || w.allowed_mounts.contains(&m.id);
        if !m.present || !synced || !w.mounts_folder_removed.contains(&m.id) {
            continue;
        }
        // Made again under the mount's number on a volume without birth
        // times: the engine cannot see the removal (limits 1 and 2 of "A
        // folder's identity"; the lead's rule for the final set,
        // 2026-12-05: converged or listed).
        if made_again_under_its_number(w, f.disk, m) {
            continue;
        }
        // The listing's place as its own test reads it: the item's place
        // on Hearth, wherever Hearth has moved the mount since.
        let listed = f.obs.problems.iter().any(|p| {
            let at = node_paths(p.node.and_then(|n| f.obs.node(n))).1;
            p.kind == ProblemKind::MountRootMissing
                && key(kind, at.as_deref().unwrap_or(&p.path)) == key(kind, &m.path)
        });
        if !listed {
            out.push(found(
                "I10",
                Some(m.path.clone()),
                "the mount's folder was removed by this device's person, and the mount is not listed mount_root_missing (the lead's ruling of 2026-12-02, point 1)".to_owned(),
            ));
        }
        let place = LocalPath::from_strs(&m.path.split('/').collect::<Vec<_>>());
        if f.disk.is_folder(&place)
            && f.disk
                .item_id(&place)
                .is_some_and(|item| !w.person_folders.contains(&item))
        {
            out.push(found(
                "I10",
                Some(m.path.clone()),
                "the mount's folder, which this device's person removed, was made again on the device (the lead's ruling of 2026-12-02, point 1)".to_owned(),
            ));
        }
    }
    out
}

/// R6 as a rule of the world's own (the review of 2026-12-04, N1): a
/// device deletes nothing on Hearth inside a mount that, by the last
/// answer it received, had left. A mount back at its place unseen is one
/// the device holds nothing of: it is synced "as in R5", which deletes
/// nothing; what the person did to the leftover folder meanwhile is no
/// delete in the share. Hearth's place of the mount is read as the step
/// left it; home is always present.
fn deletes_only_where_told_present(
    w: &Witness,
    requests: &[Logged],
    hearth: &Hearth,
) -> Vec<Found> {
    let mut out = Vec::new();
    for l in requests {
        if !matches!(
            l.write,
            Some(WriteFacts::DeleteFile | WriteFacts::DeleteFolder)
        ) || !matches!(l.outcome, Outcome::Done | Outcome::AnswerLost)
        {
            continue;
        }
        let Some(path) = &l.path else { continue };
        let nfc: String = path.nfc().collect();
        let unseen = hearth.state.mounts.iter().any(|m| {
            m.present && !m.path.is_empty() && within(&nfc, &m.path) && !w.told_present(&m.id)
        });
        if unseen {
            out.push(found(
                "I3",
                Some(path.clone()),
                format!(
                    "{} deleted on Hearth inside a mount that had left by the last answer this device received (R6: a mount that returns is synced as in R5)",
                    l.name
                ),
            ));
        }
    }
    out
}

/// The request whose answer tells a device of its mounts: `mounts`
/// alone, which says WHICH mount is there and which left. An answer to
/// `changes` or `wait` with a changed tag only says that something
/// changed (the lead, 2026-12-04, on quick 20645: the device received
/// `changes` after a share left, its `mounts` request failed, and it was
/// never told the share was away).
const TOLD_BY: [&str; 1] = ["mounts"];

/// Records, at a settled point, the folder the device holds as each
/// present mount's own (`Witness::mount_folders`): the folder at the
/// mount's place, unless it is one of the person's own that the device
/// never knew as a mount's (`mount_places_kept` has just judged those).
fn mount_folders_held(w: &mut Witness, f: &SettledFacts<'_>) {
    for m in &f.hearth.state.mounts {
        if !m.present || m.path.is_empty() || m.kind == "home" {
            continue;
        }
        let place = LocalPath::from_strs(&m.path.split('/').collect::<Vec<_>>());
        if f.disk.is_folder(&place)
            && let Some(item) = f.disk.item_id(&place)
            && w.is_mount_folder(item)
        {
            w.mount_folder_held(&m.id, item);
        }
    }
}

/// Where on the device the folder stands that the device held as this
/// mount's own, if it is still a folder there (`Witness::mount_folders`).
pub(crate) fn mount_folder_place(w: &Witness, disk: &SimDisk, mount: &str) -> Option<LocalPath> {
    let item = w.mount_folder_of(mount)?;
    disk.folders()
        .into_iter()
        .find(|p| !engine_path(p) && disk.item_id(p) == Some(item))
}

fn excused_below(k: ProblemKind) -> Below {
    match k {
        ProblemKind::NameNotHoldable
        | ProblemKind::NameRefused
        | ProblemKind::NameClash
        | ProblemKind::Refused
        | ProblemKind::MountRootMissing
        | ProblemKind::MountGone
        | ProblemKind::NotSelected
        | ProblemKind::E2eeUnsupported
        // A folder on another volume: nothing below it can be moved
        // across either.
        | ProblemKind::OtherVolume
        // R53 point 6: the item is on Hearth under the transient name and
        // on the device at its place, which Hearth holds for another item
        // (else the listing is untrue): neither side's subtree can match
        // the other's until it is free.
        | ProblemKind::SwapInterrupted
        // A folder the disk will not let the engine read: nothing below it
        // can be known either.
        | ProblemKind::Denied
        // The lead's ruling on E49: a folder of the person's own at a
        // mount's place is left untouched and sends nothing, and the
        // mount is not made there: neither side's subtree is the other's.
        | ProblemKind::MountPlaceTaken => Below::Everything,
        // Contract (p), as ruled (review P2): the refused top folder is on
        // the device alone (a true listing says Hearth lacks it), and it
        // excuses only its own contents waiting with it there.
        ProblemKind::E2eeRequired
        | ProblemKind::ReadOnly
        | ProblemKind::Quota
        | ProblemKind::Infected
        | ProblemKind::ScanUnavailable => Below::DeviceOnly,
        // R44: the folder stays on the device alone for the listed item it
        // holds, which keeps its own listing; nothing else is excused.
        ProblemKind::HoldsListed
        | ProblemKind::InUse
        | ProblemKind::Locked
        | ProblemKind::KeptForIgnored
        | ProblemKind::Symlink
        | ProblemKind::Special
        | ProblemKind::Recovered
        | ProblemKind::HashMismatch
        | ProblemKind::StillChanging
        | ProblemKind::Stuck
        | ProblemKind::NoSpace
        | ProblemKind::NoTrash => Below::Nothing,
    }
}

/// Whether a `Refused` listing's reason is the engine's `mount_root`: its
/// account of a mount's folder the person moved (docs/observation.md: a
/// reason "begins with the ruling's word where one names it"). The word
/// only chooses which of the world's tests the listing is held to; the
/// test itself reads the world.
fn moved_mount_root(reason: &str) -> bool {
    reason
        .strip_prefix("mount_root")
        .is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_lowercase() || c == '_'))
}

/// Update, create and delete (sync-api.md 5.2: 2, 4 and 8): a mount with
/// all three refuses nothing for lack of rights.
pub const FULL_RIGHTS: u32 = 0b1110;

/// Why a listing is not true, or none when the world agrees with it.
#[allow(clippy::too_many_lines)] // one arm per kind of listing, each with the world's test of it
#[allow(clippy::many_single_char_names)] // p the listing, w the witness, f the facts, l and r the item's two paths
fn listing_untrue(
    p: &ProblemView,
    node: Option<&NodeView>,
    w: &Witness,
    f: &SettledFacts<'_>,
    tree: &BTreeMap<String, Option<(Hash, i64)>>,
    local: &BTreeMap<String, Option<Hash>>,
) -> Option<String> {
    let kind = f.disk.kind();
    let (l, r) = node_paths(node);
    let any_path = l
        .clone()
        .or_else(|| r.clone())
        .unwrap_or_else(|| p.path.clone());
    let remote_name = r.as_deref().map_or_else(|| name_of(&p.path), name_of);
    let local_name = l.as_deref().map_or_else(|| name_of(&p.path), name_of);
    // Contract (p), the lead's ruling: a top folder the "end-to-end
    // required" policy refuses (so Hearth has nothing there) is listed
    // once, as the folder; nothing below it is listed on its own.
    let below_refused_top = |x: &str| {
        x.split_once('/')
            .is_some_and(|(top, _)| f.hearth.e2ee_refuses(top) && f.hearth.at_path(top).is_none())
    };
    if [Some(&p.path), l.as_ref()]
        .into_iter()
        .flatten()
        .any(|x| below_refused_top(x))
    {
        return Some(
            "listed below a top folder the encryption policy refuses, which is listed once, as the folder"
                .to_owned(),
        );
    }
    // A member of a circle of names waits with the refusal any member met
    // (R53 point 4: "every member listed with the refusal's code"), so
    // the places of the whole circle count.
    let circle = circle_places(node, f);
    // The reason of a listing is the refusal the device last received
    // for the item (the lead on quick 21545): not what Hearth would
    // answer now, and not what stood at some moment since.
    let refusal_seen = |want: &[Refusal]| {
        [Some(&p.path), l.as_ref(), r.as_ref()]
            .into_iter()
            .flatten()
            .chain(circle.iter())
            .any(|path| w.refusal_last_received(path, want).is_some())
    };
    let untrue = |ok: bool, why: &str| (!ok).then(|| why.to_owned());
    match p.kind {
        ProblemKind::NameNotHoldable => {
            // The lead's ruling on quick 20983 (2026-12-04): a file Hearth
            // moved into a folder this volume cannot hold stays at its
            // synced place on the device, listed with its other name. So
            // of an item held at another place than Hearth's, a folder
            // above it on Hearth with a name the volume cannot hold is
            // the reason too.
            let folder_above = match (&l, &r) {
                (Some(l), Some(r)) if l != r => r
                    .rsplit_once('/')
                    .is_some_and(|(above, _)| above.split('/').any(|x| !kind.holds(x.as_bytes()))),
                _ => false,
            };
            untrue(
                !kind.holds(remote_name.as_bytes())
                    || engine_name(kind, remote_name)
                    || folder_above,
                "this volume can hold the name and every folder above it on Hearth, and it is not one of the engine's own",
            )
        }
        ProblemKind::NameRefused => {
            let nfc: String = local_name.nfc().collect();
            untrue(name_refusal(&nfc).is_some(), "Hearth takes this name")
        }
        // R4: true when another item in the same folder, on this device or
        // on Hearth, has the same name under this volume's rules or under
        // Hearth's. The listed item has up to two names, the one it has
        // on the device and the one it has on Hearth (R10 keeps them
        // apart); a clash of either is the reason.
        ProblemKind::NameClash => {
            // The listed item is told from another by what it is on each
            // side, never by its path text: on the device by its file id,
            // on Hearth by its entry id. A file on Hearth and a folder of
            // the same path on the device are two items, and they clash
            // (seed 101, `sim/name-clash-file-against-folder`). A listing
            // without a node has no ids; then the items at its own path
            // are taken for its own, on each side.
            let mut own: BTreeSet<&str> = BTreeSet::new();
            own.extend(l.as_deref());
            own.extend(r.as_deref());
            if own.is_empty() {
                own.insert(p.path.as_str());
            }
            let own_local = node.and_then(|n| n.local.as_ref()).map(|x| x.file_id.id);
            let own_remote = node
                .and_then(|n| n.remote.as_ref())
                .and_then(|x| x.id.0.parse::<u64>().ok());
            let by_ids = node.is_some();
            // "The same name under this volume's rules": as the volume
            // compares, or as R7 has the engine estimate it.
            let estimate = |path: &str| {
                path.split('/')
                    .map(|c| kind.estimated_key(c))
                    .collect::<Vec<_>>()
                    .join("/")
            };
            let same_name = |other: &str| {
                own.iter().any(|mine| {
                    key(kind, other) == key(kind, mine) || estimate(other) == estimate(mine)
                })
            };
            let other_here = local.keys().any(|other| {
                same_name(other)
                    && if by_ids {
                        f.disk
                            .item_id(&LocalPath::from_strs(&other.split('/').collect::<Vec<_>>()))
                            != own_local
                    } else {
                        !own.contains(other.as_str())
                    }
            });
            let other_on_hearth = tree.keys().any(|other| {
                same_name(other)
                    && if by_ids {
                        f.hearth.at_path(other) != own_remote
                    } else {
                        !own.contains(other.as_str())
                    }
            });
            untrue(
                other_here || other_on_hearth,
                "no other item in its folder has that name here or on Hearth",
            )
        }
        // The mount the item is in lacks a right; without a node, the
        // mount Hearth has at the listed path (review N3: a listing with
        // no node was always true).
        // And true only of an item that is there, on the device or on
        // Hearth at one of the listing's paths (the lead's
        // word on quick 20823, 2026-12-04: the person deleted a share's
        // folder with a conflict copy listed `read_only_create` in it,
        // and the listing of the file that was gone stayed).
        ProblemKind::ReadOnly => {
            let perms = match node {
                Some(n) => f.hearth.mount(&n.mount.0).map(|m| m.perms),
                None => f.hearth.perms_at(&any_path),
            };
            let there = [Some(&p.path), l.as_ref(), r.as_ref()]
                .into_iter()
                .flatten()
                .any(|x| {
                    // On the device as the volume compares names (the
                    // delta review of 2026-12-04, N3), on Hearth in NFC.
                    let nfc: String = x.nfc().collect();
                    f.disk
                        .exists(&LocalPath::from_strs(&x.split('/').collect::<Vec<_>>()))
                        || tree.contains_key(&nfc)
                });
            // Or a 403 `no_permission` the device received for the item
            // that still stands: no answer to `mounts` has followed it,
            // or it is a second one against rights just read (the lead's
            // rule for the final set, 2026-12-05).
            let refused = [Some(&p.path), l.as_ref(), r.as_ref()]
                .into_iter()
                .flatten()
                .any(|x| w.no_permission_standing(x).next().is_some());
            if there {
                untrue(
                    perms.is_some_and(|p| p & FULL_RIGHTS != FULL_RIGHTS) || refused,
                    "the mount gives every right, and no refusal for lack of a right stands there (none received, or the mounts read since)",
                )
            } else {
                Some("no such item is on the device or on Hearth".to_owned())
            }
        }
        ProblemKind::Locked => untrue(refusal_seen(&[Refusal::Locked]), "nothing is locked there"),
        // A refusal for quota stood there, or the item's bytes would not
        // fit now (review N3: any quota set made every such listing true).
        ProblemKind::Quota => {
            let size = node.and_then(|n| n.local.as_ref()).map_or(0, |x| x.size);
            // R35: a 507 names the owner whose quota is used up, and that
            // owner's other uploads wait: true from the 507 the device
            // received for any upload of the same owner until its retry
            // (the lead on quick 21301). Not for another owner's mount,
            // and not without a 507 received.
            let owner = f.hearth.owner_at(&any_path);
            let owners_quota = w
                .refusals_received
                .values()
                .any(|(r, o, _)| *r == Refusal::Quota && *o == owner);
            untrue(
                refusal_seen(&[Refusal::Quota])
                    || owners_quota
                    || f.hearth.quota_refuses(&any_path, size),
                "no quota stands in the way",
            )
        }
        // F4: a download that does not fit waits for space. True while
        // the disk is full, or while the item's bytes on Hearth would not
        // fit in what is free now. (The engine also counts what downloads
        // under way have still to write; at a settled point, where
        // listings are judged, none is under way.)
        ProblemKind::NoSpace => {
            let size = node.and_then(|n| n.remote.as_ref()).map_or(0, |x| x.size);
            untrue(
                f.disk.free_now() < size.max(1),
                "the disk has room for the item",
            )
        }
        // R52: sync would take the item away where Hearth keeps nothing of
        // it, and the computer has no trash for its place. The world can
        // say the second half: the disk's switch covers the item's path on
        // the device (both its names: a Hearth item's new content waits at
        // the device item's place).
        ProblemKind::NoTrash => {
            let mut paths: Vec<&str> = vec![p.path.as_str()];
            paths.extend(l.as_deref());
            untrue(
                paths.iter().any(|x| !f.disk.has_trash_for(&local_path(x))),
                "the computer has a trash for the item's place",
            )
        }
        // R53 point 6: Hearth has the item under a transient name of this
        // device's making, and the place the item has on the device is not
        // free on Hearth; once it is, the engine moves it there by an
        // ordinary move, and the listing ends.
        ProblemKind::SwapInterrupted => {
            let at = entry_of(node).and_then(|id| f.hearth.path_of(id));
            if !at
                .as_deref()
                .is_some_and(|x| is_own_transient_name(name_of(x), &f.cfg.device_name))
            {
                Some(format!(
                    "Hearth has the item at {at:?}, not under a transient name of this device's swap"
                ))
            } else if l
                .as_deref()
                .is_some_and(|x| place_free_on_hearth(f.hearth, x))
            {
                Some("the item's place on the device is free on Hearth".to_owned())
            } else {
                None
            }
        }
        // The simulated disk is one volume: nothing under its root is on
        // another, so no rename can cross volumes (finding 17).
        ProblemKind::OtherVolume => Some("the simulated root is one volume".to_owned()),
        ProblemKind::Infected => untrue(
            refusal_seen(&[Refusal::Infected]),
            "the scanner refused nothing there",
        ),
        // The lead's ruling of 2026-12-02 (docs/model-needs.md,
        // `mount_root`): a mount's folder the person renamed or moved on
        // the device. The move is never sent (5.2: Hearth would refuse
        // it 403 `mount_root`, and the engine names the listing by that
        // word without asking); the folder stays where the person put
        // it, the device's end of a pair whose other end is the mount's
        // root on Hearth. True only of such a pair: Hearth's end is a
        // present mount's place, the device's end is a folder at another
        // place, and that folder is one the device knew as a mount's
        // (never one the person made, which is theirs:
        // `mount_place_taken`).
        ProblemKind::Refused if moved_mount_root(&p.reason) => {
            let pair = l.as_deref().zip(r.as_deref()).is_some_and(|(l, r)| {
                key(kind, l) != key(kind, r)
                    && local.get(l) == Some(&None)
                    && f.hearth
                        .state
                        .mounts
                        .iter()
                        .any(|m| m.present && key(kind, &m.path) == key(kind, r))
            });
            // The folder held as that mount's own, not any folder the
            // person did not make (every folder the engine downloaded is
            // one of those: the delta review of 2026-12-04, B2a).
            let known = node
                .and_then(|n| n.local.as_ref())
                .zip(r.as_deref())
                .is_some_and(|(x, r)| {
                    f.hearth.state.mounts.iter().any(|m| {
                        m.present
                            && key(kind, &m.path) == key(kind, r)
                            && w.mount_folder_of(&m.id) == Some(x.file_id.id)
                    })
                });
            untrue(
                pair && known,
                "no folder the device held as a present mount's own stands at another place than that mount has on Hearth",
            )
        }
        // "Hearth refused for another reason": never the device's own
        // disk, whose refusals are `denied` and `in_use`.
        ProblemKind::Refused => untrue(
            refusal_seen(&[
                Refusal::Locked,
                Refusal::Quota,
                Refusal::Infected,
                Refusal::ScanUnavailable,
            ]),
            "Hearth refused nothing there",
        ),
        // Contract (p), the lead's ruling: a plain folder directly in
        // home's root while the person's encryption policy requires end to
        // end, listed with a reason of its own. True only while the policy
        // stands: once it is lifted (changelog (q)) the folder syncs by the
        // next settled point, and a listing left standing is untrue.
        // True only of the item itself (review P2, N3): a folder on the
        // device, directly in home's root, that Hearth lacks (a refused
        // mkdir makes nothing), while the policy stands there.
        ProblemKind::E2eeRequired => untrue(
            [Some(&p.path), l.as_ref()].into_iter().flatten().any(|x| {
                let nfc: String = x.nfc().collect();
                local.get(x) == Some(&None)
                    && f.hearth.e2ee_refuses(&nfc)
                    && f.hearth.at_path(&nfc).is_none()
            }),
            "no encryption policy refuses a folder there, the item is no folder on the device at the top of home, or Hearth has it",
        ),
        // The device's file system denied the engine the item (a `deny`
        // fault covered it), or held it open for another program
        // (`in-use`), each by the item's paths or its file.
        ProblemKind::Denied | ProblemKind::InUse => {
            let how = if p.kind == ProblemKind::Denied {
                Blocked::Denied
            } else {
                Blocked::InUse
            };
            let file = node.and_then(|n| n.local.as_ref()).map(|x| x.file_id.id);
            untrue(
                w.was_blocked(
                    f.disk.kind(),
                    how,
                    [Some(&p.path), l.as_ref(), r.as_ref()]
                        .into_iter()
                        .flatten(),
                    file,
                ),
                if how == Blocked::Denied {
                    "the disk denied nothing there"
                } else {
                    "no other program held it open"
                },
            )
        }
        // R46: Hearth's virus scanner was down for an upload there.
        ProblemKind::ScanUnavailable => untrue(
            refusal_seen(&[Refusal::ScanUnavailable]),
            "Hearth's scanner was not down for it",
        ),
        ProblemKind::HashMismatch | ProblemKind::StillChanging => untrue(
            w.altered,
            "no bytes were altered and no file changed while it was read",
        ),
        ProblemKind::Symlink => untrue(
            l.as_deref()
                .or(Some(p.path.as_str()))
                .is_some_and(|x| f.disk.is_symlink_text(x)),
            "no symbolic link is there",
        ),
        // True only of a present mount, at its place on Hearth wherever
        // Hearth moved it, whose folder this device's person deleted or
        // made a file (or a folder above it) since the device's history
        // began. After a lost database or a confirmed replaced root (I12,
        // R5) the device has no such history and makes the folder again
        // (the lead's rulings after E56 and of 2026-12-02).
        ProblemKind::MountRootMissing => {
            let at = r.as_deref().unwrap_or(p.path.as_str());
            untrue(
                // The mount by its place on Hearth, or, where the engine's
                // row has not followed a move of Hearth's yet, by the
                // listed root's own mount.
                f.hearth.state.mounts.iter().any(|m| {
                    m.present
                        && (key(kind, &m.path) == key(kind, at)
                            || (l.is_none() && node.is_some_and(|n| n.mount.0 == m.id)))
                        && w.mounts_folder_removed.contains(&m.id)
                }),
                "no present mount is at that place whose folder the device's person deleted or retyped since its history began",
            )
        }
        // R6: a mount that left; its folder stays and is listed once, as
        // the folder: an item below it is not a mount that left (review
        // N3).
        // Where another mount is placed there since (Q3: it waits behind
        // the folder), the listing is of the departed mount's folder
        // itself: true only while the folder the device held as that
        // mount's own still stands there. With no such folder nothing
        // keeps the present mount from its place, and the listing must
        // not leave it out of the comparison (the delta review of
        // 2026-12-04, B2b).
        ProblemKind::MountGone => {
            let folder_there = || {
                let place = LocalPath::from_strs(&any_path.split('/').collect::<Vec<_>>());
                f.disk.is_folder(&place)
                    && f.disk.item_id(&place).is_some_and(|item| {
                        f.hearth
                            .departed_from(&any_path)
                            .into_iter()
                            .any(|m| w.mount_folder_of(m) == Some(item))
                    })
            };
            if f.hearth.is_departed_mount_path(&any_path) {
                untrue(
                    !f.hearth.is_mount_path(&any_path) || folder_there(),
                    "another mount is placed there now, and the folder the device held as the departed mount's is not there",
                )
            } else {
                Some("no mount that left was at that path".to_owned())
            }
        }
        // The lead's ruling on E49: a mount Hearth has at this path, where
        // the device holds a folder of the person's own with something in
        // it (a folder the device knew as that mount's, or an empty one,
        // becomes its root instead; which folders the device knew is the
        // engine's record, so only the folder's being there and holding
        // something is judged here).
        ProblemKind::MountPlaceTaken => {
            let holds = local
                .keys()
                .any(|path| path != &any_path && within(path, &any_path));
            // Where the person removed the mount's folder, what they put
            // at the place is theirs, "a file or a folder, full or empty"
            // (the ruling of 2026-12-02, point 2; the lead on quick
            // 20837): listed so beside the mount's own listing.
            let removed = f.hearth.state.mounts.iter().any(|m| {
                m.present
                    && key(kind, &m.path) == key(kind, &any_path)
                    && w.mounts_folder_removed.contains(&m.id)
            });
            // A file of the person's at a mount's place is theirs as a
            // folder with something in it is (the lead on
            // races/place-mount-file, 2026-12-04: "mount_place_taken on
            // the person's file, the share waits").
            let a_file = matches!(local.get(&any_path), Some(Some(_)));
            untrue(
                f.hearth.is_mount_path(&any_path)
                    && (a_file
                        || (matches!(local.get(&any_path), Some(None)) && holds)
                        || (removed && local.contains_key(&any_path))),
                "no mount is at that path, or neither a file of the person's nor a folder of theirs with something in it stands there",
            )
        }
        ProblemKind::KeptForIgnored => {
            let (ignore, _) = IgnoreRules::new(&f.cfg.ignore);
            // R21 (d): the folder is kept for an ignored item in it, on
            // the device or on Hearth (a `Thumbs.db` made on the web is
            // never downloaded, yet keeps the folder).
            let ignored_below = |path: &String, folder: bool| {
                within(path, &any_path)
                    && path != &any_path
                    && ignore.is_ignored(&path.split('/').collect::<Vec<_>>(), folder)
            };
            // R21 part 1: a person's own item at an engine name
            // (`*.hearthtmp`, the lead's ruling MQ5) is "counted among
            // the ignored" on a device. `person_view` leaves every engine
            // name out, so such an item is looked for on the disk itself
            // (quick seed 20720 on c176228: a folder holding a person's
            // `n5.hearthtmp`, deleted on the web, kept and listed).
            let persons_engine_name_below = f
                .disk
                .files()
                .into_iter()
                .map(|x| x.path)
                .chain(f.disk.folders())
                .filter(|x| f.disk.persons_at_engine_name(x))
                .filter_map(|x| utf8_path(&x))
                .any(|x| within(&x, &any_path) && x != any_path);
            let holds_ignored = persons_engine_name_below
                || local
                    .iter()
                    .any(|(path, h)| ignored_below(path, h.is_none()))
                || tree
                    .iter()
                    .any(|(path, v)| ignored_below(path, v.is_none()));
            // docs/model-needs.md, `kept_for_ignored`, the second case:
            // "the device deleted it and Hearth still holds in it
            // something this device does not sync (an ignored name, an
            // engine name, a name it cannot hold, the second of a name
            // clash), so it stayed on Hearth and was made again on the
            // device" (quick 21320: the world knew the ignored names
            // only).
            let below = |path: &String| within(path, &any_path) && path != &any_path;
            let not_synced_below = tree.keys().any(|path| {
                below(path)
                    && path[any_path.len() + 1..]
                        .split('/')
                        .any(|x| !kind.holds(x.as_bytes()) || engine_name(kind, x))
            }) || f.obs.problems.iter().any(|q| {
                q.kind == ProblemKind::NameClash
                    && node_paths(q.node.and_then(|n| f.obs.node(n)))
                        .1
                        .is_some_and(|r| below(&r))
            });
            untrue(
                holds_ignored || (not_synced_below && local.contains_key(&any_path)),
                "no item that sync leaves alone is in that folder",
            )
        }
        // R44: a folder Hearth deleted, kept on the device alone for an
        // item in it that sync cannot take, which is listed itself. "On
        // the device alone" is of the folder: a file Hearth has at its
        // name since is another item (a retype on another device: quick
        // seed 20530 on c176228), which the device lists by itself; a
        // folder there is one the device would merge with (plan 3.5,
        // creations: "folder and folder: one folder").
        ProblemKind::HoldsListed => {
            let folder = l.clone().unwrap_or_else(|| p.path.clone());
            let on_device = matches!(local.get(&folder), Some(None));
            let folder_on_hearth = |x: &String| matches!(tree.get(x), Some(None));
            let on_hearth = r.as_ref().is_some_and(folder_on_hearth) || folder_on_hearth(&folder);
            let holds = f
                .obs
                .problems
                .iter()
                .any(|q| q.path != folder && within(&q.path, &folder));
            untrue(
                on_device && !on_hearth && holds,
                "not a folder on the device alone holding a listed item",
            )
        }
        ProblemKind::Recovered => untrue(
            w.restarted,
            "the process never died and the database was never lost",
        ),
        // The plan's 3.13: a local item at a place this device does not
        // sync "is not uploaded silently and not deleted: it is listed".
        // The one such place in this world is a mount Hearth said to ask
        // about (sync-api.md 4, `prompt: ask`) that this device's person
        // has not allowed, or whose yes a lost database forgot: what the
        // device holds there is a choice not to sync. Anywhere else the
        // reason is untrue (no scenario unselects a folder). E54.
        ProblemKind::NotSelected => {
            let not_allowed = f
                .hearth
                .state
                .mounts
                .iter()
                .filter(|m| m.present && m.is_outside())
                .any(|m| !w.allowed_mounts.contains(&m.id) && within(&any_path, &m.path));
            untrue(
                not_allowed && local.contains_key(&any_path),
                "nothing in this world gives that reason: the item is not on the device inside a mount this device's person has not allowed",
            )
        }
        // No scenario makes a special file or an end-to-end folder;
        // `Stuck` is by its own definition a fault of the engine ("found
        // no way forward"), never a reason the plan gives a person.
        ProblemKind::Special | ProblemKind::E2eeUnsupported | ProblemKind::Stuck => {
            Some("nothing in this world gives that reason".to_owned())
        }
    }
}

/// The plan's 3.5, F, with R8 (the lead's rule after E45): a folder this
/// device's person deleted since the last settled point (a delete, a
/// retype, a rename into an ignored name: R21) disappears from Hearth as
/// far as everything in it was unchanged by the other sides. Its entry,
/// wherever Hearth has it now (G: a move on the other side), keeps on
/// Hearth only what another side made, wrote, restored or moved into it
/// since (rows B and E; "a node moved into a folder that the other side
/// deleted survives"), and the folders that lead to those. A child moved
/// out of it (R8) is elsewhere and not asked about; a rename inside it is
/// no change (row D's mirror: the delete applies).
///
/// Not judged where the delete cannot reach Hearth as the plan has it:
/// the person put something back at or below the folder since (it may be
/// the same name again), a refusal of Hearth's stood there, its mount
/// lacks the right to delete, or the device lists something at or below
/// it. And kept, with the folders above it, is an entry the device
/// listed as one it does not sync when its person took the folder away
/// (R21 part 3: the second of a name clash, a name it cannot hold), even
/// once that listing has passed: quick seed 20437 on c176228, where the
/// clash ended with the delete of its first name and the device then
/// rightly took in the second.
fn folder_deletes_keep_what_f_keeps(w: &Witness, f: &SettledFacts<'_>) -> Vec<Found> {
    let kind = f.disk.kind();
    let mut out = Vec::new();
    let hearth = f.hearth;
    let me = f.device;
    for gone in w.taken_away.iter().filter(|t| !w.moved_from.contains(*t)) {
        let gone_key = key(kind, gone);
        let Some(&entry) = w.settled_ids.get(&gone_key) else {
            continue;
        };
        let Some(e) = hearth.state.entries.get(&entry) else {
            continue;
        };
        let refilled = w.put.iter().any(|p| within(&key(kind, p), &gone_key));
        let listed = f
            .obs
            .problems
            .iter()
            .any(|p| within(&key(kind, &p.path), &gone_key));
        let refused = hearth.refusal_stood(
            gone,
            &[
                Refusal::Locked,
                Refusal::Quota,
                Refusal::Infected,
                Refusal::ScanUnavailable,
            ],
        );
        let may_delete = hearth.mount_of(e).is_some_and(|m| m.perms & 8 == 8);
        if e.kind != Kind::Folder || e.trashed || refilled || listed || refused || !may_delete {
            continue;
        }
        let by_others = |id: u64| {
            hearth
                .touched
                .get(&id)
                .is_some_and(|who| who.iter().any(|d| d != me))
        };
        // The files another side changed or brought, the empty folders
        // another side made (the lead's rule after E45: an empty folder
        // counts too), and every folder on the way down to one of them:
        // what F keeps. The folders above an empty folder were left out
        // (quick 20833 on 0a9c495: another device made an empty folder in
        // the folder this device's person deleted; the folder made was
        // allowed and the deleted one above it, which must stay to hold
        // it, was reported).
        let mut keep: BTreeSet<u64> = BTreeSet::new();
        for id in hearth.subtree(entry) {
            let x = &hearth.state.entries[&id];
            let brought = match x.kind {
                Kind::File => by_others(id),
                Kind::Folder => by_others(id) && hearth.children(id).is_empty(),
            };
            if brought {
                let mut cur = Some(id);
                while let Some(c) = cur {
                    keep.insert(c);
                    if c == entry {
                        break;
                    }
                    cur = hearth.state.entries.get(&c).and_then(|x| x.parent);
                }
            }
        }
        // R21 part 3: what this device did not hold as synced, with all
        // below it, and the folders up to the deleted one.
        let below = hearth.subtree(entry);
        for listed in &w.unsynced_when_taken {
            let nfc: String = listed.nfc().collect();
            let Some(&id) = w
                .settled_exact
                .get(&nfc)
                .or_else(|| w.settled_ids.get(&key(kind, listed)))
            else {
                continue;
            };
            if !below.contains(&id) {
                continue;
            }
            keep.extend(hearth.subtree(id));
            let mut cur = hearth.state.entries.get(&id).and_then(|x| x.parent);
            while let Some(c) = cur {
                keep.insert(c);
                if c == entry {
                    break;
                }
                cur = hearth.state.entries.get(&c).and_then(|x| x.parent);
            }
        }
        for id in below {
            // A folder another side made counts as kept only through
            // what it holds, or as an empty one it made (`keep`).
            if !keep.contains(&id) {
                out.push(found(
                    "I8",
                    hearth.path_of(id),
                    format!(
                        "on Hearth after this device's person deleted the folder {gone:?}, unchanged by any other side since (plan 3.5, F; R8)"
                    ),
                ));
            }
        }
    }
    out
}

/// R14: `.hearthsync` and any `*.hearthtmp`, compared as the volume
/// compares names.
fn engine_name(kind: VolumeKind, name: &str) -> bool {
    let k = kind.key(name.as_bytes());
    k == kind.key(ENGINE_DIR.as_bytes()) || k.ends_with(&kind.key(TEMP_SUFFIX.as_bytes()))
}

/// I8 as the world shows it: the device's synced folder, as a person
/// lists it, holds Hearth's tree: names equal in NFC as the volume
/// compares them, contents equal by hash. Left out: what a true listing
/// covers (I10), names the ignore rules match (R16), and nothing else. An
/// item Hearth renamed to a name this device cannot hold is compared
/// under its old name, with what is below it (R10).
/// Hearth holds a file at `path` (NFC) whose hash it does not know yet
/// (sync-api.md 18.2; R19).
fn hash_unknown(hearth: &Hearth, path: &str) -> bool {
    let nfc: String = path.nfc().collect();
    hearth
        .at_path(&nfc)
        .and_then(|id| hearth.state.entries.get(&id))
        .is_some_and(|e| e.kind == Kind::File && e.hash.is_none())
}

fn i8_trees_equal(
    f: &SettledFacts<'_>,
    hearth: &BTreeMap<String, Option<(Hash, i64)>>,
    ex: &Excused,
    unverified: &BTreeSet<Hash>,
) -> Vec<Found> {
    let kind = f.disk.kind();
    let (ignore, _) = IgnoreRules::new(&f.cfg.ignore);
    let ignored = |path: &str, dir: bool| {
        let parts: Vec<&str> = path.split('/').collect();
        ignore.is_ignored(&parts, dir)
    };
    let local: BTreeMap<String, (String, Option<Hash>)> = person_view(f.disk)
        .into_iter()
        .map(|(p, h)| (key(kind, &p), (p, h)))
        .collect();
    // The most specific pair wins: an item listed below a listed folder
    // is compared under its own device path.
    // A Hearth path and whether it is compared through a pair.
    let map_renamed = |p: &str| {
        let nfc: String = p.nfc().collect();
        let best = ex
            .renamed
            .iter()
            .filter(|(r, _)| within(&nfc, r))
            .max_by_key(|(r, _)| r.len());
        match best {
            Some((r, l)) if nfc == *r => (l.clone(), true),
            Some((r, l)) => (format!("{l}/{}", key(kind, &nfc[r.len() + 1..])), true),
            None => (key(kind, p), false),
        }
    };
    let mut out = Vec::new();
    // Hearth's items by the device path they are compared at, with
    // whether a pair put them there.
    let mut remote: BTreeMap<String, (String, Option<Hash>, bool)> = BTreeMap::new();
    let held_entry = |p: &str| {
        let nfc: String = p.nfc().collect();
        ex.hearth_entry
            .iter()
            .any(|(at, id)| within(&nfc, at) && f.hearth.at_path(at) == Some(*id))
    };
    for (p, v) in hearth {
        // What a listing leaves out on Hearth's side alone is compared
        // with nothing, so it is no second item at a device path.
        if held_entry(p) {
            continue;
        }
        let (k, paired) = map_renamed(p);
        match remote.get(&k) {
            // Two of Hearth's items would stand for one item of the
            // device through a pair the listings make: a pair the world
            // does not have. (Two names one volume key holds, with no
            // pair, are a clash its listing answers for, R4.)
            Some((other, _, other_paired)) if paired || *other_paired => {
                out.push(found(
                    "I8",
                    Some(p.clone()),
                    format!(
                        "compared at the device's {k:?}, where Hearth's {other:?} is compared too"
                    ),
                ));
            }
            _ => {
                remote.insert(k, (p.clone(), v.map(|x| x.0), paired));
            }
        }
    }
    for (k, (p, h, _)) in &remote {
        // A listing names Hearth's item by Hearth's path also where the
        // item is compared through a pair at another device path (quick
        // 21375: a file with a name the volume cannot hold, in a folder
        // the device holds under its old name).
        if covered(&ex.paths, k)
            || ex.exact.contains(k)
            || covered(&ex.hearth_only, &key(kind, p))
            || ignored(p, h.is_none())
        {
            continue;
        }
        match local.get(k) {
            None => out.push(found(
                "I8",
                Some(p.clone()),
                "on Hearth, not on the device".into(),
            )),
            // R19 (the lead's ruling on quick 22798): while Hearth knows no
            // hash of the entry, a content altered in a hash-null download
            // stands for Hearth's (etag and size stand in); once the hash
            // is known the device must hold Hearth's bytes.
            Some((_, Some(lh)))
                if h.is_some_and(|x| x != *lh)
                    && unverified.contains(lh)
                    && hash_unknown(f.hearth, p) => {}
            Some((_, lh)) if lh != h => out.push(found(
                "I8",
                Some(p.clone()),
                format!(
                    "differs: Hearth {}, device {}",
                    h.map_or("a folder".into(), |x| x.hex()),
                    lh.map_or("a folder".into(), |x| x.hex())
                ),
            )),
            Some(_) => {}
        }
    }
    for (k, (p, h)) in &local {
        if covered(&ex.paths, k)
            || ex.exact.contains(k)
            || covered(&ex.device_only_below, k)
            || ignored(p, h.is_none())
            || remote.contains_key(k)
        {
            continue;
        }
        out.push(found(
            "I8",
            Some(p.clone()),
            "on the device, not on Hearth".into(),
        ));
    }
    out
}

/// The marker every conflict copy's name carries (plan 3.5.1:
/// `<stem> (conflict <device>, <time>)<.ext>`), written here from the
/// plan, not taken from the engine.
const CONFLICT_MARK: &str = " (conflict ";

/// The name a conflict copy was made beside, if `name` is a copy's (the
/// stem before the marker and the extension after the closing bracket),
/// and the label of the device that made it (what stands between the
/// marker and the time).
fn conflict_base(name: &str) -> Option<(String, String)> {
    let (stem, rest) = name.split_once(CONFLICT_MARK)?;
    let (inside, ext) = rest.split_once(')')?;
    let label = inside.rsplit_once(", ").map_or(inside, |(label, _)| label);
    Some((format!("{stem}{ext}"), label.to_owned()))
}

/// The name of the file a copy of a copy was made beside: `name` with
/// its last conflict marker taken out (the marker's bracket and what is
/// in it), in NFC as `person_names` holds names.
fn copied_name(name: &str) -> String {
    let Some((stem, rest)) = name.rsplit_once(CONFLICT_MARK) else {
        return name.nfc().collect();
    };
    let ext = rest.split_once(')').map_or("", |(_, ext)| ext);
    format!("{stem}{ext}").nfc().collect()
}

/// I9 as Hearth's tree shows it at a settled point: no conflict copy of
/// a conflict copy, no losing version copied twice, and no copy of a
/// content equal to the file it was made beside. A losing version is one
/// device's: two devices that each lose with the same bytes (both held
/// the file when their databases were lost, or after a restore) each
/// make their copy, under their own label, and that is one copy per
/// losing version.
///
/// A copy of a copy is a finding unless a person named or wrote the
/// copy it was made beside (`person_names`): I9 forbids copies of copies
/// "while nothing else changes", and a file people named like a conflict
/// copy (or a real copy they edited) that is then changed on two sides
/// is a new conflict (seed 41 of the quick set on sim-fix 0c6c53d).
/// R19-local (the lead's ruling on quick 23208, 2026-12-06): of I9's
/// findings, a conflict copy with its original's content is excused where
/// a `bitrot` fault altered a read of that content (`bitrot`); every other
/// finding stands.
fn bitrot_copies_excused(
    found: Vec<Found>,
    tree: &BTreeMap<String, Option<(Hash, i64)>>,
    bitrot: &BTreeSet<Hash>,
) -> Vec<Found> {
    found
        .into_iter()
        .filter(|x| {
            !(x.detail
                .starts_with("a conflict copy with the same content")
                && x.path
                    .as_ref()
                    .and_then(|p| tree.get(p))
                    .and_then(|v| v.map(|y| y.0))
                    .is_some_and(|h| bitrot.contains(&h)))
        })
        .collect()
}

fn i9_conflict_copies(
    tree: &BTreeMap<String, Option<(Hash, i64)>>,
    person_names: &BTreeSet<String>,
) -> Vec<Found> {
    let mut out = Vec::new();
    let mut seen: BTreeMap<(String, Hash, String), String> = BTreeMap::new();
    for (path, v) in tree {
        let Some((hash, _)) = v else { continue };
        let name = name_of(path);
        let Some((base, label)) = conflict_base(name) else {
            continue;
        };
        if name.matches(CONFLICT_MARK).count() > 1 && !person_names.contains(&copied_name(name)) {
            out.push(found(
                "I9",
                Some(path.clone()),
                "a conflict copy of a conflict copy".into(),
            ));
        }
        let base_path = if parent_of(path).is_empty() {
            base.clone()
        } else {
            format!("{}/{base}", parent_of(path))
        };
        // I9 is about the copies the engine made: a file a person made,
        // copied or wrote under a name of a copy's form is their file,
        // whatever it holds (the lead, 2026-12-05).
        let persons_own = person_names.contains(&name.nfc().collect::<String>());
        if !persons_own && tree.get(&base_path).and_then(|x| x.map(|y| y.0)) == Some(*hash) {
            out.push(found(
                "I9",
                Some(path.clone()),
                format!("a conflict copy with the same content as {base_path:?}"),
            ));
        }
        if let Some(first) = seen.insert((base_path, *hash, label), path.clone()) {
            out.push(found(
                "I9",
                Some(path.clone()),
                format!("the same losing version copied twice (also {first:?})"),
            ));
        }
    }
    out
}

/// A line saying what changed between two lists of files.
#[must_use]
pub fn disk_change(before: &[DiskFile], after: &[DiskFile]) -> String {
    let b: BTreeMap<String, Hash> = before.iter().map(|f| (f.path.display(), f.hash)).collect();
    let a: BTreeMap<String, Hash> = after.iter().map(|f| (f.path.display(), f.hash)).collect();
    let mut parts = Vec::new();
    for (p, h) in &a {
        match b.get(p) {
            None => parts.push(format!("+{p}")),
            Some(x) if x != h => parts.push(format!("~{p}")),
            _ => {}
        }
    }
    for p in b.keys() {
        if !a.contains_key(p) {
            parts.push(format!("-{p}"));
        }
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::SimRng;
    use crate::testing::assert_none;

    fn tree(items: &[(&str, &[u8])]) -> BTreeMap<String, Option<(Hash, i64)>> {
        items
            .iter()
            .map(|(p, b)| ((*p).to_owned(), Some((Hash::of(b), 0))))
            .collect()
    }

    #[test]
    fn conflict_copies_are_judged_from_names_and_contents() {
        let copy = "d/Budget (conflict Lap, 2026-11-24 14.03.22).xlsx";
        let none = BTreeSet::new();
        assert_eq!(
            conflict_base(name_of(copy)),
            Some(("Budget.xlsx".to_owned(), "Lap".to_owned()))
        );
        // Another device's copy of the same bytes is its own losing
        // version.
        let other = "d/Budget (conflict Desk, 2026-11-24 14.03.25).xlsx";
        assert_none(&i9_conflict_copies(
            &tree(&[("d/Budget.xlsx", b"new"), (copy, b"old"), (other, b"old")]),
            &none,
        ));
        assert_eq!(conflict_base("plain.txt"), None);
        // One copy of a different content beside its file: fine.
        assert_none(&i9_conflict_copies(
            &tree(&[("d/Budget.xlsx", b"new"), (copy, b"old")]),
            &none,
        ));
        // Equal content: a copy that should never have been made.
        let equal =
            i9_conflict_copies(&tree(&[("d/Budget.xlsx", b"same"), (copy, b"same")]), &none);
        assert_eq!(equal.len(), 1);
        assert_eq!(equal[0].guarantee, "I9");
        // The same losing version twice.
        let twice = "d/Budget (conflict Lap, 2026-11-24 14.03.22 2).xlsx";
        assert_eq!(
            i9_conflict_copies(
                &tree(&[("d/Budget.xlsx", b"new"), (copy, b"old"), (twice, b"old")]),
                &none
            )
            .len(),
            1
        );
        // A copy of a copy.
        let nested = "d/Budget (conflict Lap, 2026-11-24 14.03.22) (conflict Desk, 2026-11-24 15.00.00).xlsx";
        assert_eq!(i9_conflict_copies(&tree(&[(nested, b"x")]), &none).len(), 1);
    }

    /// I9 forbids copies of copies "while nothing else changes": a file
    /// a person named like a conflict copy and that was then changed on
    /// two sides is a conflict like any other (seed 41 of the quick set
    /// on sim-fix 0c6c53d). A copy of a copy beside a name no person gave
    /// or wrote is still a finding.
    #[test]
    fn a_copy_of_a_file_a_person_named_like_a_copy_is_no_copy_of_a_copy() {
        let parent = "Budget (conflict Lap, 2026-11-24 14.03.22).xlsx";
        let nested =
            "d/Budget (conflict Lap, 2026-11-24 14.03.22) (conflict Lap, 2026-11-26 03.04.11).xlsx";
        assert_eq!(copied_name(name_of(nested)), parent);
        let named: BTreeSet<String> = [parent.to_owned()].into();
        assert_none(&i9_conflict_copies(&tree(&[(nested, b"x")]), &named));
        let other: BTreeSet<String> = ["Budget.xlsx".to_owned()].into();
        assert_eq!(
            i9_conflict_copies(&tree(&[(nested, b"x")]), &other).len(),
            1
        );
        assert_eq!(
            person_file_name(&Act::Rename {
                from: "f8.txt".into(),
                to: format!("d/{parent}"),
            }),
            Some(parent.to_owned())
        );
        assert_eq!(person_file_name(&Act::Delete { path: "x".into() }), None);
    }

    #[test]
    fn paths_cover_what_is_below_them_and_nothing_beside() {
        assert!(within("a/b", "a"));
        assert!(within("a", "a"));
        assert!(!within("ab", "a"));
        assert_eq!(parent_of("a/b/c"), "a/b");
        assert_eq!(parent_of("c"), "");
        assert_eq!(name_of("a/b/c"), "c");
    }

    use std::cell::Cell;
    use std::rc::Rc;

    use hearth_sync_core::fs::Fs;
    use hearth_sync_core::ids::{Etag, FileId, MountId, NodeId, RemoteId};
    use hearth_sync_core::names::{LocalName, NameKey};
    use hearth_sync_core::observe::Checked;
    use hearth_sync_core::observe::{LocalView, Phase, RemoteView, SyncedView};

    use crate::clock::{SimClock, WorldTime};

    fn disk() -> SimDisk {
        let clock = Rc::new(SimClock::new(WorldTime::new(), 0));
        SimDisk::new(VolumeKind::Ext4, 9, clock, Rc::new(Cell::new(false)))
    }

    fn p(s: &str) -> LocalPath {
        LocalPath::from_strs(&s.split('/').collect::<Vec<_>>())
    }

    /// The id the tests give the entry at a path. A real id says nothing
    /// of the path; this only keeps the tests readable.
    fn id_of(path: &str) -> String {
        format!("id:{path}")
    }

    /// Gives each node whose Hearth id is a stand-in (`id_of`) the entry
    /// Hearth has at its Hearth path, as an engine's picture names it: a
    /// listing excuses its node's Hearth path only while that entry stands
    /// there (`entry_is_at`).
    fn entries_of(o: &mut Observation, h: &Hearth) {
        for n in &mut o.nodes {
            let at = n.remote_path.as_ref().map(|r| r.join("/"));
            if let (Some(r), Some(at)) = (n.remote.as_mut(), at)
                && r.id.0.starts_with("id:")
                && let Some(e) = h.at_path(&at)
            {
                r.id = RemoteId(e.to_string());
            }
        }
    }

    fn gone(path: &str, bytes: &[u8]) -> Removed {
        Removed {
            id: id_of(path),
            path: path.to_owned(),
            hash: Hash::of(bytes),
        }
    }

    /// An observation whose synced tree holds these (Hearth path, content).
    fn obs(synced: &[(&str, &[u8])]) -> Observation {
        let nodes = (1u64..)
            .zip(synced)
            .map(|(i, (path, bytes))| NodeView {
                node: NodeId(i),
                mount: MountId("home".into()),
                remote: Some(RemoteView {
                    id: RemoteId(id_of(path)),
                    parent: None,
                    name: name_of(path).to_owned(),
                    kind: Kind::File,
                    size: bytes.len() as u64,
                    etag: None,
                    hash: Some(Hash::of(bytes)),
                    exec: false,
                    seq: 1,
                    mtime_us: 0,
                }),
                // The disk's picture agrees with the base: "recorded as
                // synced" (I2).
                local: Some(LocalView {
                    parent: None,
                    name: LocalName(name_of(path).as_bytes().to_vec()),
                    name_key: NameKey(name_of(path).to_owned()),
                    kind: Kind::File,
                    file_id: FileId { volume: 9, id: 0 },
                    size: bytes.len() as u64,
                    mtime_ns: 0,
                    ctime_ns: 0,
                    exec: false,
                    hash: Some(Hash::of(bytes)),
                }),
                synced: Some(SyncedView {
                    parent: None,
                    name: name_of(path).to_owned(),
                    kind: Kind::File,
                    size: bytes.len() as u64,
                    hash: Some(Hash::of(bytes)),
                    remote_etag: None,
                    local_file_id: FileId { volume: 9, id: 0 },
                    checked: Some(Checked::Hash),
                }),
                local_path: Some(p(path)),
                remote_path: Some(path.split('/').map(str::to_owned).collect()),
                problem: None,
                excluded: false,
            })
            .collect();
        Observation {
            phase: Phase::Running,
            mounts: Vec::new(),
            nodes,
            ops: Vec::new(),
            problems: Vec::new(),
            recovered: Vec::new(),
            mass_change: None,
            absent_roots: Vec::new(),
            ignored: 0,
            inside_listings: Vec::new(),
        }
    }

    fn request(name: &'static str, write: WriteFacts, path: &str, removed: &[u8]) -> Logged {
        Logged {
            n: 1,
            name,
            path: Some(path.to_owned()),
            entry: None,
            content: None,
            write: Some(write),
            condition: None,
            before: Some(Hash::of(removed)),
            removed: vec![gone(path, removed)],
            left_for_good: Vec::new(),
            session: None,
            epochs: None,
            accepted: false,
            outcome: Outcome::Done,
            after: None,
            root_away: false,
            feed: None,
        }
    }

    /// Judges a step between two states of one disk, with these requests.
    fn judged(
        w: &mut Witness,
        d: &SimDisk,
        before: &[DiskFile],
        before_obs: &Observation,
        requests: &[Logged],
        root_before: RootState,
        hearth: &[&[u8]],
    ) -> Vec<Found> {
        judged_from(
            w,
            d,
            before,
            before_obs,
            requests,
            root_before,
            hearth,
            None,
            false,
        )
    }

    /// `judged`, with what was held before the step where the step
    /// removed it, and whether the step ended in a power cut.
    #[allow(clippy::too_many_arguments)] // one test helper; each a fact of the step
    fn judged_from(
        w: &mut Witness,
        d: &SimDisk,
        before: &[DiskFile],
        before_obs: &Observation,
        requests: &[Logged],
        root_before: RootState,
        hearth: &[&[u8]],
        extra_held: Option<&BTreeSet<u128>>,
        power_cut: bool,
    ) -> Vec<Found> {
        let none = BTreeSet::new();
        judged_all(
            w,
            d,
            before,
            before_obs,
            requests,
            root_before,
            hearth,
            extra_held,
            power_cut,
            &none,
            None,
        )
    }

    /// What a step recorded and what Hearth held, where a test gives them:
    /// the observation after the step, and every content Hearth ever held
    /// (by default every content the test names).
    struct After<'a> {
        obs: &'a Observation,
        hearth_ever: &'a [&'a [u8]],
        /// Contents of hash-null downloads altered in flight (R19).
        unverified: &'a [&'a [u8]],
    }

    /// `judged_from`, with the contents the plan lets go (`let_go`), and
    /// what the step recorded (`After`; none: the observation failed).
    #[allow(clippy::too_many_arguments)] // one test helper; each a fact of the step
    fn judged_all(
        w: &mut Witness,
        d: &SimDisk,
        before: &[DiskFile],
        before_obs: &Observation,
        requests: &[Logged],
        root_before: RootState,
        hearth: &[&[u8]],
        extra_held: Option<&BTreeSet<u128>>,
        power_cut: bool,
        let_go: &BTreeSet<Hash>,
        recorded: Option<&After<'_>>,
    ) -> Vec<Found> {
        let now_ns = NOW_NS.with(std::cell::Cell::get);
        let after = d.files();
        let saved: BTreeSet<Hash> = before
            .iter()
            .chain(&after)
            .map(|f| f.hash)
            .chain(hearth.iter().map(|b| Hash::of(b)))
            .collect();
        let hearth: BTreeSet<Hash> = hearth.iter().map(|b| Hash::of(b)).collect();
        let hearth_ever = match recorded {
            Some(a) => a.hearth_ever.iter().map(|b| Hash::of(b)).collect(),
            None => saved.clone(),
        };
        let unverified: BTreeSet<Hash> = recorded.map_or_else(BTreeSet::new, |a| {
            a.unverified.iter().map(|b| Hash::of(b)).collect()
        });
        // The tests that remove a file from the engine's places take
        // this before they do (`judged_from`).
        let before_held = extra_held
            .cloned()
            .unwrap_or_else(|| held_saved_content(d, &d.files()));
        // A Hearth with no outside storage: the edge's and R52's outside
        // judges have nothing to say here.
        let hearth_now = Hearth::new(crate::clock::WorldTime::new(), 1, &[]);
        let took = TOOK.with(|t| t.borrow().clone());
        let outside = OUTSIDE.with(|t| t.borrow().clone());
        step(
            w,
            &StepFacts {
                hearth_now: &hearth_now,
                device: "Lap",
                before,
                before_held: &before_held,
                before_persons: &persons_at_engine_names(d, before),
                power_cut,
                after: &after,
                before_obs,
                after_obs: recorded.map(|a| a.obs),
                disk: d,
                root_before,
                saved: &saved,
                hearth: &hearth,
                hearth_ever: &hearth_ever,
                unverified: &unverified,
                let_go,
                hearth_took: &took,
                outside_took: &outside,
                requests,
                person_moves: &BTreeSet::new(),
                mass_change_count: 50,
                mass_change_per_mille: 250,
                ignore: &[],
                replaced_meanwhile: &BTreeSet::new(),
                written_meanwhile: &[],
                tick: 7,
                now_ns,
            },
        )
    }

    thread_local! {
        /// The world time the test helpers judge a step at (ns).
        static NOW_NS: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
        /// What a change made on Hearth took, for the helpers
        /// (`StepFacts::hearth_took`).
        static TOOK: std::cell::RefCell<BTreeMap<Hash, BTreeSet<String>>> =
            const { std::cell::RefCell::new(BTreeMap::new()) };
        /// What left an outside storage, for the helpers
        /// (`StepFacts::outside_took`).
        static OUTSIDE: std::cell::RefCell<BTreeSet<Hash>> =
            const { std::cell::RefCell::new(BTreeSet::new()) };
    }

    fn kinds(found: &[Found]) -> Vec<&'static str> {
        found.iter().map(|x| x.guarantee).collect()
    }

    #[test]
    fn saved_bytes_that_leave_the_device_must_be_on_hearth() {
        let mut d = disk();
        d.person_write(&p("a"), b"mine", 0).unwrap();
        let before = d.files();
        assert!(d.rogue_remove(&p("a")));
        // Recorded as synced and on Hearth: a remote delete carried out.
        let synced = obs(&[("a", b"mine")]);
        let mut w = Witness::default();
        assert_none(&judged(
            &mut w,
            &d,
            &before,
            &synced,
            &[],
            RootState::Present,
            &[b"mine"],
        ));
        // On Hearth no more: I1, whatever the engine recorded (R12: no
        // exception for a holding-area entry either).
        assert_eq!(
            kinds(&judged(
                &mut w,
                &d,
                &before,
                &synced,
                &[],
                RootState::Present,
                &[]
            )),
            ["I1"]
        );
        // Never recorded as synced: I2 as well.
        assert_eq!(
            kinds(&judged(
                &mut w,
                &d,
                &before,
                &obs(&[]),
                &[],
                RootState::Present,
                &[]
            )),
            ["I1", "I2"]
        );
    }

    /// The owner's ruling of 2026-12-06, "Hearth is source of truth": a
    /// synced content another side's change on Hearth replaced or removed
    /// may leave the device with no trash copy; the device's own change,
    /// or a content the device never had synced, stays protected.
    #[test]
    fn synced_content_hearth_took_is_no_loss() {
        let mut d = disk();
        d.mkdir(&p(".hearthsync")).unwrap();
        d.mkdir(&p(".hearthsync/tmp")).unwrap();
        d.person_write(&p("a"), b"mine", 0).unwrap();
        d.rename_noreplace(&p("a"), &p(".hearthsync/tmp/op1"))
            .unwrap();
        let before = d.files();
        let held = held_saved_content(&d, &before);
        d.remove_temp(&p(".hearthsync/tmp/op1")).unwrap();
        let judge = |base: &Observation, who: &str| {
            TOOK.with(|t| {
                *t.borrow_mut() =
                    BTreeMap::from([(Hash::of(b"mine"), BTreeSet::from([who.to_owned()]))]);
            });
            let found = kinds(&judged_all(
                &mut Witness::default(),
                &d,
                &before,
                base,
                &[],
                RootState::Present,
                &[],
                Some(&held),
                false,
                &BTreeSet::new(),
                None,
            ));
            TOOK.with(|t| t.borrow_mut().clear());
            found
        };
        let synced = obs(&[("a", b"mine")]);
        assert_none(&judge(&synced, "hearth"));
        assert_none(&judge(&synced, "Desk"));
        assert_eq!(judge(&synced, "Lap"), ["I1"], "this device's own change");
        assert_eq!(judge(&obs(&[]), "hearth"), ["I1"], "never synced here");
        // R55 as amended: outside storage keeps the computer's trash.
        OUTSIDE.with(|t| t.borrow_mut().insert(Hash::of(b"mine")));
        assert_eq!(judge(&synced, "hearth"), ["I1"], "left an outside storage");
        OUTSIDE.with(|t| t.borrow_mut().clear());
    }

    /// I1 since R52: a file the engine takes away from its temporary name
    /// is kept if the computer's trash has it, and lost if nothing has it,
    /// unless the plan lets it go: the person's Remove on a `no_trash`
    /// listing, a content changed behind Hearth's back (`let_go`). (The
    /// first judge of this could not see it: it asked the disk about the
    /// removed file after the step that removed it.)
    #[test]
    fn a_removed_file_must_be_on_hearth_or_in_the_computers_trash() {
        let setup = || {
            let mut d = disk();
            d.mkdir(&p(".hearthsync")).unwrap();
            d.mkdir(&p(".hearthsync/tmp")).unwrap();
            d.person_write(&p("a"), b"mine", 0).unwrap();
            d.rename_noreplace(&p("a"), &p(".hearthsync/tmp/op1"))
                .unwrap();
            let before = d.files();
            let held = held_saved_content(&d, &before);
            assert_eq!(held.len(), 1);
            (d, before, held)
        };
        let base = obs(&[("a", b"mine")]);
        let judge = |d: &SimDisk, before: &[DiskFile], held, hearth: &[&[u8]], go| {
            kinds(&judged_all(
                &mut Witness::default(),
                d,
                before,
                &base,
                &[],
                RootState::Present,
                hearth,
                Some(held),
                false,
                go,
                None,
            ))
        };
        let none = BTreeSet::new();
        // Unlinked with nothing anywhere: I1.
        let (mut d, before, held) = setup();
        d.remove_temp(&p(".hearthsync/tmp/op1")).unwrap();
        assert_eq!(judge(&d, &before, &held, &[], &none), ["I1"]);
        // Hearth has the bytes (a current file, a version, its trash, or
        // what its writes kept).
        assert_none(&judge(&d, &before, &held, &[b"mine"], &none));
        // The plan lets it go: R52's accepted risk, or the person's
        // Remove on its `no_trash` listing until the settled point.
        let go: BTreeSet<Hash> = [Hash::of(b"mine")].into();
        assert_none(&judge(&d, &before, &held, &[], &go));
        let mut w = Witness::default();
        w.person_chose_remove(Hash::of(b"mine"));
        let chosen = |w: &mut Witness| {
            judged_from(
                w,
                &d,
                &before,
                &base,
                &[],
                RootState::Present,
                &[],
                Some(&held),
                false,
            )
        };
        assert_none(&chosen(&mut w));
        w.settled();
        assert_eq!(kinds(&chosen(&mut w)), ["I1"]);
        // In the computer's trash, with its real path.
        let (mut d, before, held) = setup();
        d.move_to_system_trash(&p(".hearthsync/tmp/op1"), &p("a"))
            .unwrap();
        assert_none(&judge(&d, &before, &held, &[], &none));
    }

    /// What the engine records for files on `d` as synced with their
    /// present contents, with the disk's own identities and times: "not
    /// changed since it was recorded" (I5).
    fn recorded_as_on_disk(d: &SimDisk, paths: &[&str]) -> Observation {
        let bytes: Vec<(String, Vec<u8>)> = paths
            .iter()
            .map(|x| ((*x).to_owned(), d.content(&p(x)).expect("a file")))
            .collect();
        let named: Vec<(&str, &[u8])> = bytes
            .iter()
            .map(|(x, b)| (x.as_str(), b.as_slice()))
            .collect();
        let mut o = obs(&named);
        for n in &mut o.nodes {
            let at = n.local_path.clone().expect("a path");
            let file = d
                .files()
                .into_iter()
                .find(|f| f.path == at)
                .expect("on the disk");
            if let Some(l) = n.local.as_mut() {
                l.file_id = file.file_id;
                l.mtime_ns = file.mtime_ns;
                l.ctime_ns = d.ctime(&at).expect("a change time");
            }
        }
        o
    }

    /// Review N8: I5 judged by the runner's observation after the step
    /// (`after_obs`), as every real step is: a byte that changes under a
    /// file recorded as synced, its identity, size and times kept, is found.
    #[test]
    fn n8_i5_finds_a_synced_file_changed_unseen_after_the_step() {
        let mut d = disk();
        d.person_write(&p("a"), b"synced", 0).unwrap();
        let before = d.files();
        let recorded = recorded_as_on_disk(&d, &["a"]);
        let after = |d: &SimDisk| {
            kinds(&judged_all(
                &mut Witness::default(),
                d,
                &before,
                &recorded,
                &[],
                RootState::Present,
                &[b"synced"],
                None,
                false,
                &BTreeSet::new(),
                Some(&After {
                    obs: &recorded,
                    hearth_ever: &[b"synced"],
                    unverified: &[],
                }),
            ))
        };
        assert_eq!(after(&d), Vec::<&str>::new());
        assert!(d.rogue_flip(&p("a")));
        assert_eq!(after(&d), ["I5"]);
    }

    /// Review N8: R27's second rule judged with `after_obs`: the synced
    /// content of an entry becomes only a content the device's disk and
    /// Hearth both had at some moment.
    #[test]
    fn n8_the_synced_content_moves_only_to_one_both_sides_had() {
        let none = obs(&[]);
        let became = obs(&[("a", b"theirs")]);
        let judge = |d: &SimDisk, hearth_ever: &[&[u8]]| {
            let before = d.files();
            kinds(&judged_all(
                &mut Witness::default(),
                d,
                &before,
                &none,
                &[],
                RootState::Present,
                &[],
                None,
                false,
                &BTreeSet::new(),
                Some(&After {
                    obs: &became,
                    hearth_ever,
                    unverified: &[],
                }),
            ))
        };
        let mut d = disk();
        d.person_write(&p("a"), b"mine", 0).unwrap();
        // The device never had "theirs".
        assert_eq!(judge(&d, &[b"theirs"]), ["I3"]);
        let mut d = disk();
        d.person_write(&p("a"), b"theirs", 0).unwrap();
        // Hearth never had it.
        assert_eq!(judge(&d, &[b"mine"]), ["I3"]);
        // Both had it.
        assert_eq!(judge(&d, &[b"theirs"]), Vec::<&str>::new());
    }

    /// R19, the lead's ruling on quick 22798 (2026-12-05): a download of
    /// an entry whose hash Hearth does not know is checked by size and
    /// etag only, so bytes altered in flight (the size kept) may become
    /// the synced content of that etag; never where Hearth names a hash,
    /// nor for another etag.
    #[test]
    fn a_hash_null_download_is_agreed_by_size_and_etag() {
        let none = obs(&[]);
        let unhashed = |etag: Option<&str>, synced_etag: Option<&str>| {
            let mut o = obs(&[("a", b"altered")]);
            let n = &mut o.nodes[0];
            let r = n.remote.as_mut().expect("a remote view");
            r.hash = None;
            r.etag = etag.map(|e| Etag(e.into()));
            let base = n.synced.as_mut().expect("a base");
            base.remote_etag = synced_etag.map(|e| Etag(e.into()));
            base.checked = Some(Checked::SizeAndEtagOnly);
            o
        };
        let judge = |became: &Observation, unverified: &[&[u8]]| {
            let mut d = disk();
            d.person_write(&p("a"), b"altered", 0).unwrap();
            let before = d.files();
            kinds(&judged_all(
                &mut Witness::default(),
                &d,
                &before,
                &none,
                &[],
                RootState::Present,
                &[],
                None,
                false,
                &BTreeSet::new(),
                Some(&After {
                    obs: became,
                    hearth_ever: &[b"origina"],
                    unverified,
                }),
            ))
        };
        let agreed = unhashed(Some("e1"), Some("e1"));
        assert_eq!(judge(&agreed, &[]), ["I3"]);
        assert_eq!(judge(&agreed, &[b"altered"]), Vec::<&str>::new());
        assert_eq!(
            judge(&unhashed(Some("e2"), Some("e1")), &[b"altered"]),
            ["I3"]
        );
        // Hearth names a hash: the download is checked against it.
        assert_eq!(judge(&obs(&[("a", b"altered")]), &[b"altered"]), ["I3"]);
    }

    /// The lead's rule after E33: a folder a device deletes on Hearth is
    /// one its person took away, or below one; an empty folder too.
    #[test]
    fn a_folder_deleted_on_hearth_must_follow_a_persons_act() {
        let d = disk();
        let before = d.files();
        let mut delete = request("delete-folder", WriteFacts::DeleteFolder, "e/sub", b"");
        delete.removed.clear();
        delete.before = None;
        let judge = |w: &mut Witness| {
            kinds(&judged(
                w,
                &d,
                &before,
                &obs(&[]),
                &[delete.clone()],
                RootState::Present,
                &[],
            ))
        };
        let mut w = Witness::default();
        assert_eq!(judge(&mut w), ["I8"]);
        w.person_took_away("other");
        assert_eq!(judge(&mut w), ["I8"]);
        w.person_took_away("e");
        assert_eq!(judge(&mut w), Vec::<&str>::new());
        w.settled();
        assert_eq!(
            judge(&mut w),
            ["I8"],
            "the account ends at the settled point"
        );
    }

    /// The archived seed e59 on 0a9c495: the folder the person took away
    /// is told by its entry too, where the device held it as synced at the
    /// last settled point; Hearth's rename of the folder above since,
    /// which the engine's rows may have followed, changes nothing of whose
    /// delete it is, as long as the entry is still inside the folder the
    /// person took away (here that folder's own delete follows in the
    /// same step). Another entry at that Hearth path is nobody's delete.
    #[test]
    fn a_folder_delete_follows_the_person_through_hearths_rename() {
        let d = disk();
        let before = d.files();
        let mut delete = request("delete-folder", WriteFacts::DeleteFolder, "new/sub", b"");
        delete.removed.clear();
        delete.before = None;
        let mut above = delete.clone();
        above.path = Some("new".to_owned());
        above.entry = Some("6".to_owned());
        let judge = |entry: &str| {
            let mut w = Witness::default();
            w.settled_ids.insert("old".into(), 6);
            w.settled_ids.insert("old/sub".into(), 7);
            w.person_took_away("old");
            let mut l = delete.clone();
            l.entry = Some(entry.to_owned());
            kinds(&judged(
                &mut w,
                &d,
                &before,
                &obs(&[]),
                &[l, above.clone()],
                RootState::Present,
                &[],
            ))
        };
        assert_eq!(judge("7"), Vec::<&str>::new());
        assert_eq!(judge("8"), ["I8"]);
    }

    /// R8 (plan 3.17; the delta review of 2026-12-04, B2c, its probe): the
    /// web moved `old/sub` out to `keep/sub` after the settled point and
    /// the person deleted `old`. The survivor is no delete of the
    /// person's, though the device held it inside `old` when last settled:
    /// on Hearth it is no longer inside the folder the person took away.
    #[test]
    fn a_child_moved_out_of_the_deleted_folder_is_no_delete_of_the_persons() {
        let d = disk();
        let before = d.files();
        let mut delete = request("delete-folder", WriteFacts::DeleteFolder, "keep/sub", b"");
        delete.removed.clear();
        delete.before = None;
        delete.entry = Some("7".to_owned());
        let mut w = Witness::default();
        w.settled_ids.insert("old".into(), 6);
        w.settled_ids.insert("old/sub".into(), 7);
        w.settled_ids.insert("keep".into(), 5);
        w.person_took_away("old");
        let found = judged(
            &mut w,
            &d,
            &before,
            &obs(&[]),
            &[delete],
            RootState::Present,
            &[],
        );
        assert_eq!(kinds(&found), ["I8"]);
    }

    /// The lead's ruling on E36: a folder the person moved is no folder the
    /// person took away; deleting its entry on Hearth is a finding, while
    /// one the person deleted after moving may be deleted.
    #[test]
    fn e36_a_folder_the_person_moved_is_not_deleted_on_hearth() {
        let mut d = disk();
        d.person_mkdir(&p("A")).expect("made");
        d.person_mkdir(&p("B")).expect("made");
        let a = d.item_id(&p("A")).expect("there");
        d.person_rename(&p("A"), &p("B/A")).expect("moved");
        let before = d.files();
        // What the engine held: entry `id:A` is the folder of file id `a`.
        let mut o = obs(&[("A", b"")]);
        o.nodes[0]
            .local
            .as_mut()
            .expect("a local picture")
            .file_id
            .id = a;
        let mut delete = request("delete-folder", WriteFacts::DeleteFolder, "A", b"");
        delete.removed.clear();
        delete.before = None;
        delete.entry = Some(id_of("A"));
        let judge = |w: &mut Witness, d: &SimDisk| {
            kinds(&judged(
                w,
                d,
                &before,
                &o,
                &[delete.clone()],
                RootState::Present,
                &[],
            ))
        };
        let mut w = Witness::default();
        w.person_took_away("A");
        w.person_moved_from("A");
        assert_eq!(judge(&mut w, &d), ["I8"]);
        d.person_delete(&p("B/A")).expect("deleted");
        assert_eq!(judge(&mut w, &d), Vec::<&str>::new());
    }

    /// A place the person took away below a folder they then moved is
    /// taken away below the folder's new place too: the engine may move
    /// the folder on Hearth first and delete the child there (quick seed
    /// 20747 on c176228, `regressions/sim-a-delete-follows-the-folder-moved-after-it`).
    #[test]
    fn a_delete_follows_the_folder_moved_after_it() {
        let d = disk();
        let before = d.files();
        let at_new_place = [request(
            "delete-folder",
            WriteFacts::DeleteFolder,
            "b/x",
            b"known",
        )];
        let by_nobody = |w: &mut Witness| {
            judged(
                w,
                &d,
                &before,
                &obs(&[("b/x/known", b"known")]),
                &at_new_place,
                RootState::Present,
                &[b"known"],
            )
            .iter()
            .any(|f| f.detail.contains("no person of this device took it away"))
        };
        let mut w = Witness::default();
        w.person_took_away("a/x");
        w.person_took_away("a");
        w.person_moved_from("a");
        assert!(by_nobody(&mut w));
        w.person_moved("a", "b");
        assert!(!by_nobody(&mut w));
    }

    /// R1 as ruled (R1W): more than R1's thresholds removed in one mount on
    /// one side between two confirmations, without a pause, is found, also
    /// when a settled point falls between; a confirmation starts the count
    /// again.
    #[test]
    fn a_mass_removal_without_a_pause_is_found_across_settled_points() {
        let names: Vec<String> = (0..60).map(|i| format!("f{i}")).collect();
        let setup = || {
            let mut d = disk();
            for n in &names {
                d.person_write(&p(n), n.as_bytes(), 0).unwrap();
            }
            d
        };
        let all: Vec<&str> = names.iter().map(String::as_str).collect();
        let contents: Vec<&[u8]> = names.iter().map(String::as_bytes).collect();
        // Removes names[from..to] in one step and judges it.
        let remove = |w: &mut Witness, d: &mut SimDisk, from: usize, to: usize| {
            let before = d.files();
            // Each file keeps its node from step to step (R1 counts by the
            // item): the nodes of the names left, numbered from `from`.
            let mut base = recorded_as_on_disk(d, &all[from..]);
            for node in &mut base.nodes {
                node.node.0 += from as u64;
            }
            for n in &names[from..to] {
                assert!(d.rogue_remove(&p(n)));
            }
            kinds(&judged(
                w,
                d,
                &before,
                &base,
                &[],
                RootState::Present,
                &contents,
            ))
        };
        let mut d = setup();
        let mut w = Witness::default();
        assert_eq!(remove(&mut w, &mut d, 0, 30), Vec::<&str>::new());
        w.settled();
        assert_eq!(remove(&mut w, &mut d, 30, 51), ["pause"]);
        let mut d = setup();
        let mut w = Witness::default();
        assert_eq!(remove(&mut w, &mut d, 0, 30), Vec::<&str>::new());
        // A confirmation of another mount's crossing restarts nothing here.
        w.mass_confirmed(&[("share:1".to_owned(), "device", 51, BTreeSet::new())]);
        assert_eq!(remove(&mut w, &mut d, 30, 51), ["pause"]);
        // A confirmation that answers no mass-change crossing (a `confirm`
        // with no such pause standing, the lead's ruling on MR2) restarts
        // nothing: only a pause's own crossings end a window.
        let mut d = setup();
        let mut w = Witness::default();
        assert_eq!(remove(&mut w, &mut d, 0, 30), Vec::<&str>::new());
        w.mass_confirmed(&[]);
        w.mass_confirmed(&[]);
        assert_eq!(remove(&mut w, &mut d, 30, 51), ["pause"]);
        let mut d = setup();
        let mut w = Witness::default();
        assert_eq!(remove(&mut w, &mut d, 0, 30), Vec::<&str>::new());
        w.mass_first_start();
        assert_eq!(remove(&mut w, &mut d, 30, 51), Vec::<&str>::new());
        // A confirmation approves the plan it answered, and no more.
        let mut d = setup();
        let mut w = Witness::default();
        // The files it showed: the first 51 (nodes numbered from 1).
        let shown = (1..=51).map(|i| format!("node {i}")).collect();
        w.mass_confirmed(&[("home".to_owned(), "device", 51, shown)]);
        assert_eq!(remove(&mut w, &mut d, 0, 51), Vec::<&str>::new());
        assert_eq!(remove(&mut w, &mut d, 51, 60), Vec::<&str>::new());
        // R1, option (b): at least 86,400 s with nothing counted on that
        // mount and side ends the count; within the day it runs on.
        let day = 86_400 * 1_000_000_000;
        for (gap, want) in [(day, Vec::<&str>::new()), (day - 1, vec!["pause"])] {
            let mut d = setup();
            let mut w = Witness::default();
            NOW_NS.with(|t| t.set(0));
            assert_eq!(remove(&mut w, &mut d, 0, 30), Vec::<&str>::new());
            NOW_NS.with(|t| t.set(gap));
            assert_eq!(remove(&mut w, &mut d, 30, 51), want, "a gap of {gap} ns");
        }
        NOW_NS.with(|t| t.set(0));
    }

    /// I2 since R52: unsynced content is never left only in the computer's
    /// trash, and R52's own: no file kept anywhere in the engine's folder
    /// but its temporary places and `recovered/`.
    #[test]
    fn unsynced_content_never_goes_to_the_trash_and_no_copy_is_kept() {
        let mut d = disk();
        d.person_write(&p("a"), b"unsynced", 0).unwrap();
        let before = d.files();
        assert!(d.rogue_trash(&p("a")));
        let mut w = Witness::default();
        assert_eq!(
            kinds(&judged(
                &mut w,
                &d,
                &before,
                &obs(&[]),
                &[],
                RootState::Present,
                &[]
            )),
            ["I2"]
        );
        // A synced file kept by the engine in a place of its own (the
        // retired holding area).
        let mut d = disk();
        d.mkdir(&p(".hearthsync")).unwrap();
        d.mkdir(&p(".hearthsync/held")).unwrap();
        d.person_write(&p("b"), b"synced", 0).unwrap();
        let before = d.files();
        d.rename_noreplace(&p("b"), &p(".hearthsync/held/b"))
            .unwrap();
        let found = judged(
            &mut Witness::default(),
            &d,
            &before,
            &obs(&[("b", b"synced")]),
            &[],
            RootState::Present,
            &[b"synced"],
        );
        assert_eq!(kinds(&found), ["R52"]);
        assert_eq!(found[0].path.as_deref(), Some(".hearthsync/held/b"));
    }

    /// I11 at a power cut: what was recorded as synced is still on the
    /// disk after it.
    #[test]
    fn a_synced_file_must_survive_a_power_cut() {
        let mut d = disk();
        d.person_write(&p("a"), b"synced", 0).unwrap();
        let before = d.files();
        let base = obs(&[("a", b"synced")]);
        assert!(d.rogue_remove(&p("a")));
        let mut w = Witness::default();
        let after_cut = |w: &mut Witness, cut: bool| {
            kinds(&judged_from(
                w,
                &d,
                &before,
                &base,
                &[],
                RootState::Present,
                &[b"synced"],
                None,
                cut,
            ))
        };
        assert_eq!(after_cut(&mut w, true), ["I11"]);
        // Without a cut the same step is a remote delete carried out.
        assert_none(&after_cut(&mut w, false));
    }

    /// R53 point 2: a transient name is the device's swap marker closing
    /// the name, before the extension alone; a conflict copy of an item
    /// under such a name (quick seed 20241) and another device's marker
    /// are ordinary names.
    #[test]
    fn a_transient_name_is_told_by_its_whole_form() {
        let t = "2026-11-26 03.03.53";
        for own in [
            format!("f4 (swap Desk, {t}).txt"),
            format!("f4 (swap Desk, {t} 2).txt"),
            format!("Photos (swap Desk, {t})"),
            format!("a.tar (swap Desk, {t}).gz"),
        ] {
            assert!(is_own_transient_name(&own, "Desk"), "{own}");
        }
        for other in [
            format!("f4 (swap Desk, {t}) (conflict Lap, {t}).txt"),
            format!("f4 (swap Lap, {t}).txt"),
            format!("f4 (conflict Desk, {t}).txt"),
            format!("f4 (swap Desk, {t}).tar.gz"),
            "f4.txt".to_owned(),
        ] {
            assert!(!is_own_transient_name(&other, "Desk"), "{other}");
        }
    }

    /// A parking name ties its item to a node; an operation's temporary
    /// places and a person's own `*.hearthtmp` name do not (R24 (b) is
    /// judged at the latter only).
    #[test]
    fn a_parking_name_is_told_from_an_operations_temporary_name() {
        assert_eq!(parked_node(&p("d/.4.moving.hearthtmp")), Some(4));
        assert_eq!(parked_node(&p(".hearthsync/tmp/op4")), None);
        assert_eq!(parked_node(&p(".op4.hearthtmp")), None);
        assert_eq!(parked_node(&p("n1.hearthtmp")), None);
        assert_eq!(parked_node(&p(".x.moving.hearthtmp")), None);
    }

    /// I11 judges what the cut took, not what the dying step had taken
    /// away before the power went (quick seed 20354): a synced file the
    /// step removed (a remote delete carried out, Hearth's trash holding
    /// the content) and a cut that keeps the removal is no I11; a synced
    /// file the step left, whose unflushed bytes the cut loses, is.
    #[test]
    fn a_power_cut_is_judged_for_what_it_took() {
        let judge = |d: &SimDisk, before: &[DiskFile], base: &Observation| {
            kinds(&judged_from(
                &mut Witness::default(),
                d,
                before,
                base,
                &[],
                RootState::Present,
                &[b"synced"],
                None,
                true,
            ))
        };
        let (mut removed, mut lost) = (false, false);
        for seed in 0..60 {
            // Removed by the step, then the cut.
            let mut d = disk();
            d.person_write(&p("a"), b"synced", 0).unwrap();
            let before = d.files();
            let base = obs(&[("a", b"synced")]);
            assert!(d.rogue_remove(&p("a")));
            d.power_cut(&mut SimRng::new(seed));
            if d.content(&p("a")).is_none() {
                removed = true;
                assert_none(&judge(&d, &before, &base));
            }
            // Written and recorded before its bytes were flushed; a cut
            // that leaves that content nowhere on the disk.
            let mut d = disk();
            d.create(&p("t")).unwrap();
            d.write_at(&p("t"), 0, b"synced").unwrap();
            d.rename_noreplace(&p("t"), &p("a")).unwrap();
            let before = d.files();
            let base = obs(&[("a", b"synced")]);
            d.power_cut(&mut SimRng::new(seed));
            if d.files().iter().all(|x| x.hash != Hash::of(b"synced")) {
                lost = true;
                assert_eq!(judge(&d, &before, &base), ["I11"]);
            }
        }
        assert!(removed && lost, "both cases met in 60 cuts");
    }

    /// R24: the replaced, unsynced file may wait under a temporary name,
    /// never elsewhere in the engine's folder, and not past a settled
    /// point; after a crash and a lost database it may be in
    /// `recovered/` (R24 (e)).
    #[test]
    fn the_swap_window_is_allowed_in_the_temporary_places_only() {
        let setup = || {
            let mut d = disk();
            d.mkdir(&p(".hearthsync")).unwrap();
            d.mkdir(&p(".hearthsync/tmp")).unwrap();
            d.mkdir(&p(".hearthsync/recovered")).unwrap();
            d.person_write(&p("a"), b"unsynced edit", 0).unwrap();
            d
        };
        let mut d = setup();
        let before = d.files();
        d.rename_noreplace(&p("a"), &p(".hearthsync/tmp/op1"))
            .unwrap();
        let mut w = Witness::default();
        assert_none(&judged(
            &mut w,
            &d,
            &before,
            &obs(&[]),
            &[],
            RootState::Present,
            &[],
        ));
        assert_eq!(w.window.len(), 1, "remembered for the settled point");
        let mut d = setup();
        let before = d.files();
        d.rename_noreplace(&p("a"), &p(".hearthsync/recovered/x"))
            .unwrap();
        let mut w = Witness::default();
        assert_eq!(
            kinds(&judged(
                &mut w,
                &d,
                &before,
                &obs(&[]),
                &[],
                RootState::Present,
                &[]
            )),
            ["I2"]
        );
        // R24 (e): after a crash and a lost database it may be in
        // recovered/.
        let mut w = Witness::default();
        w.restarted(false);
        w.restarted(true);
        assert_none(&judged(
            &mut w,
            &d,
            &before,
            &obs(&[]),
            &[],
            RootState::Present,
            &[],
        ));
    }

    /// A download just begun is no held copy of the empty file (finding
    /// 17a of the review), and a file the engine made for itself is no
    /// saved content of the device.
    #[test]
    fn a_download_in_progress_is_not_saved_content() {
        let mut d = disk();
        d.mkdir(&p(".hearthsync")).unwrap();
        d.mkdir(&p(".hearthsync/tmp")).unwrap();
        d.create(&p(".hearthsync/tmp/op1")).unwrap();
        let before = d.files();
        assert!(!holds_saved_content(&d, &before[0]));
        d.write_at(&p(".hearthsync/tmp/op1"), 0, b"first bytes")
            .unwrap();
        let mut w = Witness::default();
        // The empty content is "saved" somewhere in the run; the step
        // that writes into the temp file removes no copy of it.
        let found = judged(&mut w, &d, &before, &obs(&[]), &[], RootState::Present, &[]);
        assert!(found.is_empty(), "{found:?}");
        // An empty file that was a person's and was swapped out is held.
        d.person_write(&p("empty"), b"", 0).unwrap();
        d.rename_noreplace(&p("empty"), &p(".hearthsync/tmp/op2"))
            .unwrap();
        let held = d.files();
        let f = held
            .iter()
            .find(|f| f.path == p(".hearthsync/tmp/op2"))
            .unwrap();
        assert!(holds_saved_content(&d, f));
    }

    /// A person's delete stands only while the base it was made against
    /// does: after the device's database is lost, Hearth's history is lost
    /// or a replaced root is confirmed (R5), the engine pairs without a
    /// base and deletes nothing, so a folder's delete on Hearth after that
    /// is no person's act (`folder_deletes_follow_a_person`), and plan
    /// 3.5's F asks nothing of the folder (`base_lost`; quick seeds 20025,
    /// 20049, 20149, 20299, 20333 on 2f0eff8).
    #[test]
    fn a_lost_base_forgets_the_persons_deletes() {
        let d = disk();
        let before = d.files();
        let folder = [request(
            "delete-folder",
            WriteFacts::DeleteFolder,
            "d",
            b"known",
        )];
        let by_nobody = |found: &[Found]| {
            found
                .iter()
                .any(|f| f.detail.contains("no person of this device took it away"))
        };
        let lose: [fn(&mut Witness); 3] = [
            |w| w.restarted(true),
            Witness::hearth_history_lost,
            Witness::root_accepted,
        ];
        for lose in lose {
            let mut w = Witness::default();
            w.person_took_away("d");
            let kept = judged(
                &mut w,
                &d,
                &before,
                &obs(&[("d/known", b"known")]),
                &folder,
                RootState::Present,
                &[b"known"],
            );
            assert!(!by_nobody(&kept), "{kept:?}");
            lose(&mut w);
            let forgotten = judged(
                &mut w,
                &d,
                &before,
                &obs(&[("d/known", b"known")]),
                &folder,
                RootState::Present,
                &[b"known"],
            );
            assert!(by_nobody(&forgotten), "{forgotten:?}");
        }
    }

    /// R27: what a request removes from Hearth must be the device's
    /// synced content for that entry.
    #[test]
    fn a_version_the_device_never_agreed_on_may_not_be_removed() {
        let d = disk();
        let before = d.files();
        let mut w = Witness::default();
        let replace = [request("replace", WriteFacts::Replace, "f", b"theirs")];
        // The device's base for `f` is another content: a blind retry.
        let found = judged(
            &mut w,
            &d,
            &before,
            &obs(&[("f", b"base")]),
            &replace,
            RootState::Present,
            &[],
        );
        assert_eq!(kinds(&found), ["I3"]);
        assert_eq!(found[0].path.as_deref(), Some("f"));
        // It holds no base at all for it.
        assert_eq!(
            kinds(&judged(
                &mut w,
                &d,
                &before,
                &obs(&[]),
                &replace,
                RootState::Present,
                &[]
            )),
            ["I3"]
        );
        // Its base is what Hearth held: the ordinary upload of an edit.
        assert_none(&judged(
            &mut w,
            &d,
            &before,
            &obs(&[("f", b"theirs")]),
            &replace,
            RootState::Present,
            &[],
        ));
        // A folder's delete: every file in it (R21, part 3).
        let mut folder = request("delete-folder", WriteFacts::DeleteFolder, "d", b"known");
        folder.removed = vec![gone("d/known", b"known"), gone("d/unseen", b"unseen")];
        // The person deleted `d` here (the folder rule after E33 is not
        // what this test is about).
        w.person_took_away("d");
        let found = judged(
            &mut w,
            &d,
            &before,
            &obs(&[("d/known", b"known")]),
            std::slice::from_ref(&folder),
            RootState::Present,
            &[],
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path.as_deref(), Some("d/unseen"));
        // A refused request removed nothing, and neither did one Hearth
        // refused whose refusal never arrived.
        for outcome in [
            Outcome::Refused(412, "Precondition".into()),
            Outcome::Failed,
        ] {
            folder.outcome = outcome;
            let none = judged(
                &mut w,
                &d,
                &before,
                &obs(&[]),
                std::slice::from_ref(&folder),
                RootState::Present,
                &[],
            );
            assert!(none.is_empty(), "{none:?}");
        }
        // R27 speaks of the entry: Hearth renamed the file since (its path
        // there is no longer the one the device holds), and the device's
        // base is still what Hearth held: no finding.
        let mut renamed = request("replace", WriteFacts::Replace, "new name", b"theirs");
        renamed.removed = vec![Removed {
            id: id_of("f"),
            path: "new name".to_owned(),
            hash: Hash::of(b"theirs"),
        }];
        let none = judged(
            &mut w,
            &d,
            &before,
            &obs(&[("f", b"theirs")]),
            &[renamed],
            RootState::Present,
            &[],
        );
        assert!(none.is_empty(), "{none:?}");
    }

    #[test]
    fn what_leaves_hearth_for_good_must_be_on_the_device_or_the_persons_doing() {
        let mut d = disk();
        let before = d.files();
        let mut gone = request("delete-file", WriteFacts::DeleteFile, "f", b"only copy");
        gone.left_for_good = vec![Hash::of(b"only copy")];
        let base = obs(&[("f", b"only copy")]);
        let mut w = Witness::default();
        assert_eq!(
            kinds(&judged(
                &mut w,
                &d,
                &before,
                &base,
                &[gone.clone()],
                RootState::Present,
                &[]
            )),
            ["I1"]
        );
        // The person deleted it on this device: theirs to lose.
        w.person_removed([Hash::of(b"only copy")]);
        assert_none(&judged(
            &mut w,
            &d,
            &before,
            &base,
            &[gone.clone()],
            RootState::Present,
            &[],
        ));
        // Or the device still holds it.
        let mut w = Witness::default();
        d.person_write(&p("kept"), b"only copy", 0).unwrap();
        assert_none(&judged(
            &mut w,
            &d,
            &d.files(),
            &base,
            &[gone],
            RootState::Present,
            &[],
        ));
    }

    /// Finding 9 of the review: I6 from the requests, not from what is
    /// still in flight when the step ends.
    #[test]
    fn no_delete_is_sent_while_the_root_is_not_there() {
        let d = disk();
        let before = d.files();
        let base = obs(&[("f", b"x")]);
        let delete = [request("delete-file", WriteFacts::DeleteFile, "f", b"x")];
        let mut w = Witness::default();
        for root in [
            RootState::Missing,
            RootState::Replaced,
            RootState::OtherVolume,
        ] {
            assert_eq!(
                kinds(&judged(&mut w, &d, &before, &base, &delete, root, &[b"x"])),
                ["I6"]
            );
        }
        assert_none(&judged(
            &mut w,
            &d,
            &before,
            &base,
            &delete,
            RootState::Present,
            &[b"x"],
        ));
    }

    /// I6 from the moment the root goes, also inside a step
    /// (`root-vanish-at`): a delete the step sent after its root went is
    /// found by the request's own record, though the step began with the
    /// root there; one sent before it is not.
    #[test]
    fn no_delete_is_sent_after_the_root_went_inside_the_step() {
        let d = disk();
        let before = d.files();
        let base = obs(&[("f", b"x")]);
        let after_it = Logged {
            root_away: true,
            feed: None,
            ..request("delete-file", WriteFacts::DeleteFile, "f", b"x")
        };
        let mut w = Witness::default();
        let found = judged(
            &mut w,
            &d,
            &before,
            &base,
            &[after_it],
            RootState::Present,
            &[b"x"],
        );
        assert_eq!(kinds(&found), ["I6"]);
        assert!(
            found[0].detail.contains("after the sync root went"),
            "{found:?}"
        );
    }

    /// R26: after a finish refused for the target, the abort comes before
    /// the next write for that path.
    #[test]
    fn a_refused_finish_is_aborted_before_the_next_request_for_that_path() {
        let d = disk();
        let before = d.files();
        let base = obs(&[]);
        let upload = |name: &'static str, session: &str, outcome: Outcome| Logged {
            name,
            write: None,
            removed: Vec::new(),
            before: None,
            session: Some(session.to_owned()),
            epochs: None,
            accepted: false,
            outcome,
            ..request(name, WriteFacts::CreateFile, "big", b"")
        };
        let refused = upload(
            "upload-finish",
            "s1",
            Outcome::Refused(409, "Exists".into()),
        );
        let abort = upload("upload-abort", "s1", Outcome::Done);
        let again = upload("upload-start", "s2", Outcome::Done);
        let elsewhere = Logged {
            path: Some("other".into()),
            ..again.clone()
        };
        let run = |requests: &[Logged]| {
            let mut w = Witness::default();
            kinds(&judged(
                &mut w,
                &d,
                &before,
                &base,
                requests,
                RootState::Present,
                &[],
            ))
        };
        assert_none(&run(&[refused.clone(), abort.clone(), again.clone()]));
        assert_eq!(
            run(&[refused.clone(), again.clone(), abort.clone()]),
            ["R26"]
        );
        // Another path's request is another operation's.
        assert_none(&run(&[refused.clone(), elsewhere, abort]));
        // Chunks missing: the session goes on, nothing to abort.
        let incomplete = upload(
            "upload-finish",
            "s1",
            Outcome::Refused(409, "UploadIncomplete".into()),
        );
        assert_none(&run(&[incomplete, again]));
    }

    #[test]
    fn a_settled_engine_sends_the_wait_and_nothing_else() {
        let wait = Logged {
            name: "wait",
            write: None,
            removed: Vec::new(),
            ..request("wait", WriteFacts::Mkdir, "", b"")
        };
        let read = Logged {
            name: "changes",
            ..wait.clone()
        };
        assert_none(&quiet(std::slice::from_ref(&wait), &[], &[], &mut 0, 1));
        assert_eq!(kinds(&quiet(&[wait, read], &[], &[], &mut 0, 1)), ["I7"]);
    }

    /// R25: "`/sync/ack`, once per mount after its last batch" (quick 23
    /// on bcdeee8 was an ack taken for a fault): one per mount passes, the
    /// next is found.
    #[test]
    fn a_settled_engine_may_ack_once_per_mount() {
        let ack = Logged {
            name: "ack",
            write: None,
            removed: Vec::new(),
            ..request("ack", WriteFacts::Mkdir, "", b"")
        };
        let mut acks = 0;
        assert_none(&quiet(std::slice::from_ref(&ack), &[], &[], &mut acks, 2));
        assert_none(&quiet(std::slice::from_ref(&ack), &[], &[], &mut acks, 2));
        assert_eq!(kinds(&quiet(&[ack], &[], &[], &mut acks, 2)), ["I7"]);
    }

    #[test]
    fn a_paused_engine_that_does_anything_is_found() {
        assert_none(&paused_step(true, &[], &[], &[]));
        assert_eq!(paused_step(false, &[], &[], &[]).len(), 1);
    }

    // ----- I10: each listing tested against its own item (review N3) -----

    /// The world of a listing test: a Hearth with a share "Team" of the
    /// given rights, an empty ext4 disk, and an observation listing one
    /// path (no node) with the kind.
    fn listing_found(hearth: &Hearth, path: &str, kind: ProblemKind) -> (Vec<Found>, Excused) {
        listing_found_on(&disk(), hearth, path, kind)
    }

    /// As `listing_found`, on a given disk.
    fn listing_found_on(
        disk: &SimDisk,
        hearth: &Hearth,
        path: &str,
        kind: ProblemKind,
    ) -> (Vec<Found>, Excused) {
        listing_found_with(&Witness::default(), disk, hearth, path, kind)
    }

    /// As `listing_found_on`, with what the witness knows.
    fn listing_found_with(
        w: &Witness,
        disk: &SimDisk,
        hearth: &Hearth,
        path: &str,
        kind: ProblemKind,
    ) -> (Vec<Found>, Excused) {
        let mut o = obs(&[]);
        o.problems.push(ProblemView {
            node: None,
            path: path.to_owned(),
            kind,
            reason: String::new(),
            count: 1,
        });
        let cfg = Config::recommended("Lap", crate::probe::sim_volume(VolumeKind::Ext4));
        let names = BTreeSet::new();
        let f = SettledFacts {
            device: "Lap",
            disk,
            obs: &o,
            cfg: &cfg,
            hearth,
            person_names: &names,
        };
        let tree = hearth.person_tree();
        listings(&met(w, hearth), &f, &tree)
    }

    /// The witness of a device that has met every refusal standing on
    /// Hearth now (it wrote there and received each).
    fn met(w: &Witness, hearth: &Hearth) -> Witness {
        let mut w = w.clone();
        for (path, refusal) in hearth.refusals_standing() {
            let owner = hearth.owner_at(&path);
            w.refusal_received(&path, refusal, owner, 0);
        }
        w
    }

    /// The lead's rulings on quick 21545 and 21301 (2026-12-04), each
    /// both ways. A listing's reason is the refusal the device last
    /// received for the item: a lock received stays the reason when
    /// Hearth has changed its own since, and is none once the device
    /// received another; a quota's 507 covers the same owner's other
    /// uploads and nobody else's; and a refusal not tried again within
    /// twice the slow timer's period is a finding.
    #[test]
    fn a_listings_reason_is_the_refusal_the_device_last_received() {
        let h = with_share(31);
        let d = disk();
        let found =
            |w: &Witness, path: &str, kind| listing_found_with(w, &d, &h, path, kind).0.len();
        let me = h.owner_at("f");
        let mut w = Witness::default();
        assert_eq!(
            found(&w, "d1/f8.txt", ProblemKind::Locked),
            1,
            "none received"
        );
        w.refusal_received("d1/f8.txt", Refusal::Locked, me.clone(), 0);
        assert_eq!(found(&w, "d1/f8.txt", ProblemKind::Locked), 0);
        w.refusal_received("d1/f8.txt", Refusal::ScanUnavailable, me.clone(), 0);
        assert_eq!(
            found(&w, "d1/f8.txt", ProblemKind::Locked),
            1,
            "another since"
        );
        assert_eq!(found(&w, "d1/f8.txt", ProblemKind::ScanUnavailable), 0);
        // R35: the owner's other uploads wait with the 507.
        let mut w = Witness::default();
        assert_eq!(
            found(&w, "d2/f5.txt", ProblemKind::Quota),
            1,
            "no 507 received"
        );
        w.refusal_received("d3/f4.txt", Refusal::Quota, me, 0);
        assert_eq!(
            found(&w, "d2/f5.txt", ProblemKind::Quota),
            0,
            "the same owner"
        );
        assert_eq!(found(&w, "Team/f", ProblemKind::Quota), 1, "another owner");
        // The retry comes when due.
        let hour = 3_600_000_000_000;
        w.now_ns = hour;
        assert_eq!(found(&w, "d3/f4.txt", ProblemKind::Quota), 0);
        w.now_ns = 2 * hour + 1;
        assert_eq!(
            found(&w, "d3/f4.txt", ProblemKind::Quota),
            1,
            "not tried again"
        );
    }

    /// The world's own rule on a mount's place (`mount_places_kept`, the
    /// lead's rulings on E49 and E62), with `listed` the device's
    /// `MountPlaceTaken` listings.
    fn places_kept(
        w: &mut Witness,
        disk: &SimDisk,
        hearth: &Hearth,
        listed: &[&str],
    ) -> Vec<Found> {
        let mut o = obs(&[]);
        for path in listed {
            o.problems.push(ProblemView {
                node: None,
                path: (*path).to_owned(),
                kind: ProblemKind::MountPlaceTaken,
                reason: String::new(),
                count: 1,
            });
        }
        let cfg = Config::recommended("Lap", crate::probe::sim_volume(VolumeKind::Ext4));
        let names = BTreeSet::new();
        let f = SettledFacts {
            device: "Lap",
            disk,
            obs: &o,
            cfg: &cfg,
            hearth,
            person_names: &names,
        };
        mount_places_kept(w, &f)
    }

    /// E62: a folder of the person's own, holding something, at a present
    /// mount's place must be listed `mount_place_taken`; a folder the
    /// engine made there, or one of the person's that stood empty there at
    /// a settled point, is the mount's from then on and asks nothing; a
    /// device whose history was lost is not judged by this rule.
    #[test]
    fn mount_places_kept_asks_a_listing_only_of_the_persons_own_folder() {
        let h = with_share(31);
        // The person's folder with a file, never known as the mount's.
        let mut d = disk();
        d.person_mkdir(&p("Team")).expect("made");
        d.person_write(&p("Team/f.txt"), b"f", 0).expect("written");
        let mut w = Witness::default();
        w.person_made_folder(d.item_id(&p("Team")).expect("there"));
        assert_eq!(kinds(&places_kept(&mut w.clone(), &d, &h, &[])), ["I10"]);
        assert_none(&places_kept(&mut w.clone(), &d, &h, &["Team"]));
        let mut lost = w.clone();
        lost.root_accepted();
        assert_none(&places_kept(&mut lost, &d, &h, &[]));
        // A folder the engine made: the mount's.
        let mut d = disk();
        d.person_mkdir(&p("Team")).expect("made");
        d.person_write(&p("Team/f.txt"), b"f", 0).expect("written");
        let mut engines = Witness::default();
        assert_none(&places_kept(&mut engines, &d, &h, &[]));
        // The person deleted it and made a folder anew, which took the
        // freed number (ext4): theirs, by the making and not the number.
        engines.person_new_folder(d.item_id(&p("Team")).expect("there"));
        assert_eq!(
            kinds(&places_kept(&mut engines.clone(), &d, &h, &[])),
            ["I10"]
        );
        assert_none(&places_kept(&mut engines, &d, &h, &["Team"]));
        // The person's folder, empty at a settled point, then filled.
        let mut d = disk();
        d.person_mkdir(&p("Team")).expect("made");
        let mut w = Witness::default();
        w.person_made_folder(d.item_id(&p("Team")).expect("there"));
        assert_none(&places_kept(&mut w, &d, &h, &[]));
        d.person_write(&p("Team/f.txt"), b"f", 0).expect("written");
        assert_none(&places_kept(&mut w, &d, &h, &[]));
    }

    /// The lead's rulings after E56 and of 2026-12-02: `MountRootMissing`
    /// is true only of a present mount whose folder the device's person
    /// removed since the device's history began, at its place on Hearth
    /// wherever Hearth moves it; not where the folder is merely missing,
    /// not at the place the mount left, not once that history is dropped
    /// (a confirmed replaced root, R5), and not ended by what the person
    /// puts at the place since.
    #[test]
    fn mount_root_missing_is_true_only_of_a_folder_the_person_removed() {
        let mut h = with_share(31);
        let d = disk();
        let missing = ProblemKind::MountRootMissing;
        let mut w = Witness::default();
        let team = h
            .state
            .mounts
            .iter()
            .find(|m| m.name == "Team")
            .expect("Team")
            .id
            .clone();
        assert_eq!(
            listing_found_with(&w, &d, &h, "Team", missing).0.len(),
            1,
            "merely missing"
        );
        w.mount_folder_removed(&team);
        assert_none(&listing_found_with(&w, &d, &h, "Team", missing).0);
        w.person_put("Team");
        assert_none(&listing_found_with(&w, &d, &h, "Team", missing).0);
        assert!(h.mount_move("Team", "Moved"));
        assert_none(&listing_found_with(&w, &d, &h, "Moved", missing).0);
        assert_eq!(
            listing_found_with(&w, &d, &h, "Team", missing).0.len(),
            1,
            "the place the mount left"
        );
        // A restore of Hearth ends nothing of it (quick 129).
        w.hearth_history_lost();
        assert_none(&listing_found_with(&w, &d, &h, "Moved", missing).0);
        w.root_accepted();
        assert_eq!(
            listing_found_with(&w, &d, &h, "Moved", missing).0.len(),
            1,
            "after R5"
        );
        // Nor does a lost database keep it.
        w.mount_folder_removed(&team);
        w.restarted(true);
        assert_eq!(
            listing_found_with(&w, &d, &h, "Moved", missing).0.len(),
            1,
            "after a lost database"
        );
    }

    /// The lead's ruling of 2026-12-02 (the named scenario
    /// `rulings/mount-root-a-moved-shares-folder-is-never-sent`, quick
    /// seed 21025 on 0a9c495): a `Refused` listing the engine names
    /// `mount_root` is so of a folder the device knew as a present
    /// mount's standing at another place than the mount's; not of a
    /// folder the person made, not at the mount's own place, not of a
    /// file, and no other `Refused` listing is so for it.
    #[test]
    fn a_moved_mounts_folder_listed_mount_root_is_so() {
        let h = with_share(31);
        let listed = |d: &SimDisk, w: &Witness, local: &str, remote: &str, reason: &str| {
            let mut o = obs(&[(remote, b"")]);
            let n = &mut o.nodes[0];
            n.local_path = Some(p(local));
            if let (Some(l), Some(id)) = (n.local.as_mut(), d.item_id(&p(local))) {
                l.file_id.id = id;
            }
            o.problems.push(ProblemView {
                node: Some(NodeId(1)),
                path: local.to_owned(),
                kind: ProblemKind::Refused,
                reason: reason.to_owned(),
                count: 1,
            });
            settled_on(d, &h, &o, w)
        };
        let word = "mount_root, other_name:\"Team\": Hearth keeps this mount's folder there";
        let mut d = disk();
        d.person_mkdir(&p("Ours")).expect("made");
        d.person_mkdir(&p("docs")).expect("made");
        let w = holding(&h, "Team", &d, "Ours");
        assert_none(&listed(&d, &w, "Ours", "Team", word));
        // A folder the device never held as that mount's own: any other
        // folder the engine made (the delta review of 2026-12-04, B2a,
        // its second probe), and this one where the world saw no mount's
        // folder at all.
        assert_eq!(kinds(&listed(&d, &w, "docs", "Team", word)), ["I10"]);
        assert_eq!(
            kinds(&listed(&d, &Witness::default(), "Ours", "Team", word)),
            ["I10"]
        );
        // The same folder under a refusal nobody gave.
        assert_eq!(
            kinds(&listed(&d, &w, "Ours", "Team", "refused again")),
            ["I10"]
        );
        assert_eq!(
            kinds(&listed(&d, &w, "Ours", "Team", "mount_root_gone")),
            ["I10"]
        );
        // Hearth's end is no mount's place.
        assert_eq!(kinds(&listed(&d, &w, "Ours", "Other", word)), ["I10"]);
        // A folder newly made by the person is theirs, never the mount's,
        // whatever number the volume gives it.
        let mut own = holding(&h, "Team", &d, "Ours");
        own.person_new_folder(d.item_id(&p("Ours")).expect("there"));
        assert_eq!(kinds(&listed(&d, &own, "Ours", "Team", word)), ["I10"]);
        // At the mount's own place nothing was moved.
        let mut d = disk();
        d.person_mkdir(&p("Team")).expect("made");
        let w = holding(&h, "Team", &d, "Team");
        assert_eq!(kinds(&listed(&d, &w, "Team", "Team", word)), ["I10"]);
        // A file is no mount's folder.
        let mut d = disk();
        d.person_write(&p("Ours"), b"f", 0).expect("written");
        let w = holding(&h, "Team", &d, "Ours");
        assert_eq!(kinds(&listed(&d, &w, "Ours", "Team", word)), ["I10"]);
    }

    /// docs/model-needs.md, `mount_root`: "What is in it syncs through the
    /// pair by identity" (the delta review of 2026-12-04, B2a, its first
    /// probe). A moved mount's folder truly listed leaves nothing out: a
    /// file of Hearth's never brought down and one of the device's never
    /// sent are both found, each below the other side's name.
    #[test]
    fn a_moved_mounts_folder_still_has_its_contents_compared() {
        let mut h = with_share(31);
        assert!(h.web_write("Team/hearths.txt", b"h".to_vec(), true));
        assert!(h.web_write("Team/both.txt", b"b".to_vec(), true));
        let mut d = disk();
        d.person_mkdir(&p("Ours")).expect("made");
        d.person_write(&p("Ours/devices.txt"), b"d", 0)
            .expect("written");
        d.person_write(&p("Ours/both.txt"), b"b", 0)
            .expect("written");
        let mut o = obs(&[("Team", b"")]);
        let node = &mut o.nodes[0];
        node.local_path = Some(p("Ours"));
        if let (Some(l), Some(id)) = (node.local.as_mut(), d.item_id(&p("Ours"))) {
            l.file_id.id = id;
        }
        o.problems.push(ProblemView {
            node: Some(NodeId(1)),
            path: "Ours".to_owned(),
            kind: ProblemKind::Refused,
            reason: "mount_root, other_name:\"Team\": Hearth keeps this mount's folder there"
                .to_owned(),
            count: 1,
        });
        entries_of(&mut o, &h);
        let ours = holding(&h, "Team", &d, "Ours");
        assert_none(&settled_on(&d, &h, &o, &ours));
        let ex = {
            let cfg = Config::recommended("Lap", crate::probe::sim_volume(VolumeKind::Ext4));
            let names = BTreeSet::new();
            let facts = SettledFacts {
                device: "Lap",
                disk: &d,
                obs: &o,
                cfg: &cfg,
                hearth: &h,
                person_names: &names,
            };
            listings(&ours, &facts, &h.person_tree()).1
        };
        let differ = tree_differences(&d, &h, &o, &ex);
        assert_eq!(differ, ["Team/hearths.txt", "Ours/devices.txt"]);
    }

    /// The lead's ruling on quick 21045 (2026-12-04): a mount whose place
    /// a folder of the person's own holds goes on syncing at its old
    /// place on the device. The folder held as the mount's own, standing
    /// there, is no finding, and what is in it is compared with Hearth's
    /// mount by identity; the person's folder at the place stays left
    /// out. With no such folder on the device Hearth's whole mount is
    /// left out with the place, as before the ruling (the review of
    /// 2026-12-04, N4: no test here asks that its content be owed), and
    /// a folder the device never held as the mount's is its own item.
    #[test]
    fn a_mount_whose_place_is_taken_is_compared_at_its_old_place() {
        let mut h = with_share(31);
        assert!(h.web_write("Team/both.txt", b"b".to_vec(), true));
        assert!(h.web_write("Team/hearths.txt", b"h".to_vec(), true));
        assert!(h.mount_move("Team", "p2"));
        let mut d = disk();
        d.person_mkdir(&p("Team")).expect("made");
        d.person_write(&p("Team/both.txt"), b"b", 0)
            .expect("written");
        d.person_write(&p("Team/devices.txt"), b"d", 0)
            .expect("written");
        d.person_mkdir(&p("p2")).expect("made");
        d.person_write(&p("p2/own.txt"), b"o", 0).expect("written");
        let taken = ProblemKind::MountPlaceTaken;
        let held = holding(&h, "Team", &d, "Team");
        let (unlisted, ex) = listing_found_with(&held, &d, &h, "p2", taken);
        assert_eq!(
            unlisted
                .iter()
                .map(|x| x.path.as_deref())
                .collect::<Vec<_>>(),
            [Some("Team")],
            "the waiting folder is not listed"
        );
        assert_eq!(
            tree_differences(&d, &h, &obs(&[]), &ex),
            ["p2/hearths.txt", "Team/devices.txt"]
        );
        // A folder the device never held as the mount's is its own item,
        // and Hearth's mount stays left out with the place, as before.
        let (untrue, ex) = listing_found_with(&Witness::default(), &d, &h, "p2", taken);
        assert_none(&untrue);
        assert_eq!(
            tree_differences(&d, &h, &obs(&[]), &ex),
            ["Team", "Team/both.txt", "Team/devices.txt"]
        );
    }

    /// R1W and MR2 (the delta review of 2026-12-04, B3): a pause names
    /// only crossings. Home's 60 synced files are gone from Hearth, a
    /// crossing by the world's own count; in the share 40 of 100 were
    /// removed since the last confirmation and nothing more is to come.
    /// A pause that names the share too is refused, by the engine's own
    /// numbers where they are under the thresholds and by the world's
    /// count where the engine's are not; and only home's count is the
    /// confirmation's to restart.
    #[test]
    fn a_pause_names_only_what_the_worlds_count_finds_crossed() {
        use hearth_sync_core::ids::MountId;
        use hearth_sync_core::observe::{MassChangeItem, MassChangeView};
        let names: Vec<String> = (0..60).map(|i| format!("M/f{i}.txt")).collect();
        let synced: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
        let o = obs(&synced);
        let d = disk();
        let h = Hearth::new(crate::clock::WorldTime::new(), 1, &[]);
        let mut w = Witness::default();
        w.mass.insert(
            ("share:1".to_owned(), "device"),
            MassCount {
                items: (0..40).map(|i| format!("e{i}")).collect(),
                ..MassCount::default()
            },
        );
        let cfg = Config::recommended("Lap", crate::probe::sim_volume(VolumeKind::Ext4));
        let item = |mount: &str, count, total| MassChangeItem {
            mount: MountId(mount.to_owned()),
            side: TreeSide::Local,
            count,
            total,
            examples: Vec::new(),
        };
        let judge = |items: Vec<MassChangeItem>| {
            let pause = PauseReason::MassChange(MassChangeView { token: 1, items });
            let (found, agreed) = pause_is_due(&w, &pause, &cfg, Some(&o), &d, &h);
            (found.len(), agreed)
        };
        let all_of_home: BTreeSet<String> = o
            .nodes
            .iter()
            .map(|n| format!("node {}", n.node.0))
            .collect();
        let home = ("home".to_owned(), "device", 60, all_of_home);
        assert_eq!(judge(vec![item("home", 60, 60)]), (0, vec![home.clone()]));
        // The mutant's pause: the share's 40 named with it.
        assert_eq!(
            judge(vec![item("home", 60, 60), item("share:1", 40, 160)]),
            (1, vec![home.clone()])
        );
        // Numbers over the thresholds that the world's count does not reach.
        assert_eq!(
            judge(vec![item("home", 60, 60), item("share:1", 60, 100)]),
            (1, vec![home])
        );
        assert_eq!(judge(Vec::new()), (1, Vec::new()));
        // A confirmation the engine did not take restarts nothing: it
        // asks again, and the count it had stands (quick 111).
        let mut confirmed = Witness::default();
        let share = ("share:1".to_owned(), "device");
        confirmed.mass.insert(share.clone(), w.mass[&share].clone());
        confirmed.mass_confirmed(&[("share:1".to_owned(), "device", 20, BTreeSet::new())]);
        let again = PauseReason::MassChange(MassChangeView {
            token: 2,
            items: vec![item("share:1", 60, 100)],
        });
        confirmed.mass_asked(&again);
        confirmed.mass_restart_answered(&share);
        assert_eq!(
            world_mass_count(&confirmed, &o, &d, &h, "share:1", "device").0,
            40
        );
    }

    /// The review of 2026-12-04, F3 (its probe): R8's survivor again, but
    /// the engine's row of the entry still stands at `old/sub` (it has
    /// not followed Hearth's move to `keep/sub`). The delete of
    /// `keep/sub` is no delete of the person's by the engine's own row
    /// either.
    #[test]
    fn r8s_survivor_is_no_delete_of_the_persons_by_the_engines_row_either() {
        let d = disk();
        let before = d.files();
        let mut delete = request("delete-folder", WriteFacts::DeleteFolder, "keep/sub", b"");
        delete.removed.clear();
        delete.before = None;
        delete.entry = Some("7".to_owned());
        let mut o = obs(&[("old/sub", b"")]);
        if let Some(r) = o.nodes[0].remote.as_mut() {
            r.id = RemoteId("7".to_owned());
            r.kind = Kind::Folder;
        }
        o.nodes[0].remote_path = Some(vec!["keep".to_owned(), "sub".to_owned()]);
        let mut w = Witness::default();
        w.settled_ids.insert("old".into(), 6);
        w.settled_ids.insert("old/sub".into(), 7);
        w.settled_ids.insert("keep".into(), 5);
        w.person_took_away("old");
        let found = judged(&mut w, &d, &before, &o, &[delete], RootState::Present, &[]);
        assert_eq!(kinds(&found), ["I8"]);
    }

    /// The review of 2026-12-04, F5 (its probe; the lead's rule on quick
    /// 20556: "no pair may hold each other up"): the person's file
    /// `n1.pdf` on the device and Hearth's folder `n1.pdf`, each listed
    /// `NameClash` for the other and for nothing else. With the folder
    /// not listed (it holds the name) the file's listing stands.
    #[test]
    fn two_items_listed_name_clash_only_for_each_other_are_found() {
        let mut h = Hearth::new(crate::clock::WorldTime::new(), 1, &[]);
        assert!(h.web_mkdir("n1.pdf"));
        assert!(h.web_write("n1.pdf/n3.pdf", b"n".to_vec(), true));
        let mut d = disk();
        d.person_write(&p("n1.pdf"), b"mine", 0).expect("written");
        let mut o = obs(&[("n1.pdf", b"mine"), ("n1.pdf", b"")]);
        let file = &mut o.nodes[0];
        file.remote = None;
        file.remote_path = None;
        file.synced = None;
        if let (Some(l), Some(id)) = (file.local.as_mut(), d.item_id(&p("n1.pdf"))) {
            l.file_id.id = id;
        }
        let folder = &mut o.nodes[1];
        folder.local = None;
        folder.local_path = None;
        folder.synced = None;
        if let (Some(r), Some(id)) = (folder.remote.as_mut(), h.at_path("n1.pdf")) {
            r.id = RemoteId(id.to_string());
            r.kind = Kind::Folder;
        }
        let listing = |node, reason: &str| ProblemView {
            node: Some(NodeId(node)),
            path: "n1.pdf".to_owned(),
            kind: ProblemKind::NameClash,
            reason: reason.to_owned(),
            count: 1,
        };
        o.problems = vec![
            listing(1, "the name is held on Hearth by an item that cannot sync"),
            listing(
                2,
                "the name is held on this device by \"n1.pdf\", which cannot sync",
            ),
        ];
        let found = settled_on(&d, &h, &o, &Witness::default());
        assert_eq!(
            kinds(&found),
            ["I10"],
            "two listings, each the other's only reason"
        );
        o.problems.pop();
        assert_none(&settled_on(&d, &h, &o, &Witness::default()));
    }

    /// The review of 2026-12-04, F2 (its probe): the share's count was
    /// confirmed once (60 files, carried out), and 30 files were removed
    /// there since: under the thresholds. A pause for home that names
    /// the share too, with numbers raised over the thresholds, is no
    /// crossing of the share's, and its confirmation must not restart
    /// the share's count.
    #[test]
    fn a_window_confirmed_once_is_not_named_again_under_the_thresholds() {
        use hearth_sync_core::ids::MountId;
        use hearth_sync_core::observe::{MassChangeItem, MassChangeView};
        let names: Vec<String> = (0..60).map(|i| format!("M/f{i}.txt")).collect();
        let synced: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
        let o = obs(&synced);
        let d = disk();
        let h = Hearth::new(crate::clock::WorldTime::new(), 1, &[]);
        let mut w = Witness::default();
        let share = ("share:1".to_owned(), "device");
        w.mass.insert(
            share.clone(),
            MassCount {
                items: (0..60).map(|i| format!("e{i}")).collect(),
                ..MassCount::default()
            },
        );
        // The crossing confirmed, all 60 approved; the engine took it and
        // carried them out, and removed 30 more since with no pause.
        let shown = (0..60).map(|i| format!("e{i}")).collect();
        w.mass_confirmed(&[("share:1".to_owned(), "device", 60, shown)]);
        w.mass_restart_answered(&share);
        if let Some(c) = w.mass.get_mut(&share) {
            c.items = (0..60).chain(100..130).map(|i| format!("e{i}")).collect();
        }
        let cfg = Config::recommended("Lap", crate::probe::sim_volume(VolumeKind::Ext4));
        let item = |mount: &str, count, total| MassChangeItem {
            mount: MountId(mount.to_owned()),
            side: TreeSide::Local,
            count,
            total,
            examples: Vec::new(),
        };
        let pause = PauseReason::MassChange(MassChangeView {
            token: 1,
            items: vec![item("home", 60, 60), item("share:1", 51, 51)],
        });
        let (found, agreed) = pause_is_due(&w, &pause, &cfg, Some(&o), &d, &h);
        assert_eq!(
            (found.len(), agreed),
            (
                1,
                vec![(
                    "home".to_owned(),
                    "device",
                    60,
                    o.nodes
                        .iter()
                        .map(|n| format!("node {}", n.node.0))
                        .collect()
                )]
            ),
            "the share's 30 since its confirmation are no crossing"
        );
    }

    /// The lead on quick 21612 (2026-12-05): a listing excuses the item
    /// it names, by its entry, never another entry that stands at the same
    /// path later. The person renamed the synced file `n1` to a name Hearth
    /// refuses (listed `name_refused`); meanwhile another device's delete
    /// of the file's entry and its new folder `n1` reached Hearth. The
    /// folder is not the listed item, so it is compared: missing on the
    /// device. With the listed item's own entry still at `n1` it is the
    /// pair, and excused.
    #[test]
    fn a_listing_excuses_its_own_entry_not_another_at_its_path() {
        let clock = Rc::new(SimClock::new(WorldTime::new(), 0));
        let mut d = SimDisk::new(VolumeKind::Ext4, 9, clock, Rc::new(Cell::new(false)));
        d.person_write(&p("\u{a0}"), b"x", 0).expect("written");
        let judged = |h: &Hearth, entry: String| {
            let mut o = obs(&[("n1", b"x")]);
            o.nodes[0].local_path = Some(p("\u{a0}"));
            if let Some(r) = &mut o.nodes[0].remote {
                r.id = RemoteId(entry);
            }
            o.problems.push(ProblemView {
                node: Some(NodeId(1)),
                path: "\u{a0}".to_owned(),
                kind: ProblemKind::NameRefused,
                reason: "blank".to_owned(),
                count: 1,
            });
            let cfg = Config::recommended("Lap", crate::probe::sim_volume(VolumeKind::Ext4));
            let names = BTreeSet::new();
            let f = SettledFacts {
                device: "Lap",
                disk: &d,
                obs: &o,
                cfg: &cfg,
                hearth: h,
                person_names: &names,
            };
            let (_, ex) = listings(&Witness::default(), &f, &h.person_tree());
            tree_differences(&d, h, &o, &ex)
        };
        let mut folder = Hearth::new(crate::clock::WorldTime::new(), 1, &[]);
        assert!(folder.web_mkdir("n1"));
        assert_eq!(judged(&folder, "9999".to_owned()), ["n1"]);
        let mut file = Hearth::new(crate::clock::WorldTime::new(), 1, &[]);
        assert!(file.web_write("n1", b"x".to_vec(), true));
        let own = file.at_path("n1").expect("the file").to_string();
        assert_none(&judged(&file, own));
    }

    /// The lead's ruling on quick 20983 (2026-12-04): a file Hearth moved
    /// into a folder the volume cannot hold stays at its synced place,
    /// listed `name_not_holdable` with its other name: the listing is so,
    /// and the file is compared through the pair. With every folder
    /// above it holdable the listing is not so.
    #[test]
    fn a_file_moved_on_hearth_into_a_folder_the_volume_cannot_hold_stays_listed() {
        let clock = Rc::new(SimClock::new(WorldTime::new(), 0));
        let mut d = SimDisk::new(VolumeKind::Fat, 9, clock, Rc::new(Cell::new(false)));
        d.person_write(&p("f8.txt"), b"x", 0).expect("written");
        let judged = |folder: &str| {
            let mut h = Hearth::new(crate::clock::WorldTime::new(), 1, &[]);
            let there = format!("{folder}/f8.txt");
            assert!(h.web_mkdir(folder));
            assert!(h.web_write(&there, b"x".to_vec(), true));
            let mut o = obs(&[(&there, b"x")]);
            o.nodes[0].local_path = Some(p("f8.txt"));
            entries_of(&mut o, &h);
            o.problems.push(ProblemView {
                node: Some(NodeId(1)),
                path: "f8.txt".to_owned(),
                kind: ProblemKind::NameNotHoldable,
                reason: format!("other_name: Hearth has it at \"{there}\""),
                count: 1,
            });
            let cfg = Config::recommended("Lap", crate::probe::sim_volume(VolumeKind::Fat));
            let names = BTreeSet::new();
            let facts = SettledFacts {
                device: "Lap",
                disk: &d,
                obs: &o,
                cfg: &cfg,
                hearth: &h,
                person_names: &names,
            };
            let (found, ex) = listings(&Witness::default(), &facts, &h.person_tree());
            (found.len(), tree_differences(&d, &h, &o, &ex))
        };
        let (untrue, differ) = judged("what?");
        assert_eq!(untrue, 0, "a folder above it cannot be held");
        assert_eq!(differ, ["what?"], "the file is compared through the pair");
        assert_eq!(judged("what").0, 1, "every folder above it can be held");
    }

    /// The lead's rulings on quick 20619 (2026-12-05): another side's
    /// change of an approved item counts afresh only from the moment the
    /// device has heard of it, at an answer of Hearth's feed or listing;
    /// a lost answer tells nothing, and the person's own change counts at
    /// once.
    #[test]
    fn another_sides_change_counts_from_the_answer_that_tells_it() {
        let d = disk();
        let before = d.files();
        let mut read = request("changes", WriteFacts::DeleteFolder, "", b"");
        read.write = None;
        read.removed.clear();
        let mut lost = read.clone();
        lost.outcome = Outcome::AnswerLost;
        let mut w = Witness::default();
        w.others_changed("M/f.txt");
        let heard = |w: &Witness| w.changed_since_confirmed.contains("M/f.txt");
        judged(&mut w, &d, &before, &obs(&[]), &[], RootState::Present, &[]);
        assert!(!heard(&w), "no answer yet");
        judged(
            &mut w,
            &d,
            &before,
            &obs(&[]),
            &[lost],
            RootState::Present,
            &[],
        );
        assert!(!heard(&w), "a lost answer tells nothing");
        judged(
            &mut w,
            &d,
            &before,
            &obs(&[]),
            &[read],
            RootState::Present,
            &[],
        );
        assert!(heard(&w), "heard at the feed's answer");
        w.item_changed("own.txt");
        assert!(w.changed_since_confirmed.contains("own.txt"));
    }

    /// The lead on quick 20837 (2026-12-04): which mounts are present is
    /// what the last answer to `mounts` the device received said. A
    /// device that was never told of a share's leave still knows it as
    /// present; one that was told does not; a lost answer tells nothing.
    #[test]
    fn a_mount_is_present_to_a_device_by_the_last_answer_it_received() {
        let d = disk();
        let before = d.files();
        let mut asked = request("mounts", WriteFacts::DeleteFolder, "", b"");
        asked.write = None;
        asked.removed.clear();
        let mut w = Witness::default();
        // `judged` runs the step against a Hearth with home alone.
        w.told_mounts(["share:1".to_owned()]);
        let mut lost = asked.clone();
        lost.outcome = Outcome::AnswerLost;
        judged(
            &mut w,
            &d,
            &before,
            &obs(&[]),
            &[lost],
            RootState::Present,
            &[],
        );
        assert!(w.told_present("share:1"), "a lost answer tells nothing");
        judged(
            &mut w,
            &d,
            &before,
            &obs(&[]),
            &[asked],
            RootState::Present,
            &[],
        );
        assert!(!w.told_present("share:1"), "told that the share is away");
        assert!(w.told_present("home"));
    }

    /// The lead's ruling as for quick 21253 (2026-12-05), on the shrink of
    /// quick 20619: a file the person edited on the device while Hearth's
    /// replace of it was waiting may have been counted for R1 before the
    /// device saw the edit, and the world's bound for "could be removed or
    /// replaced" allows it, once, unless it is counted already.
    #[test]
    fn an_edit_over_a_waiting_replace_may_be_counted() {
        let h = with_share(31);
        let d = disk();
        let o = obs(&[]);
        let mut w = Witness::default();
        assert_eq!(world_mass_count(&w, &o, &d, &h, "home", "device").0, 0);
        w.edited_over_waiting("home", "node 7".to_owned());
        assert_eq!(world_mass_count(&w, &o, &d, &h, "home", "device").0, 1);
        w.mass
            .get_mut(&("home".to_owned(), "device"))
            .expect("the count")
            .items
            .insert("node 7".to_owned());
        assert_eq!(
            world_mass_count(&w, &o, &d, &h, "home", "device").0,
            1,
            "counted once"
        );
        assert_eq!(world_mass_count(&w, &o, &d, &h, "home", "hearth").0, 0);
    }

    /// The lead's rulings (a) and (b) on R1's line (2026-12-05). (b): 400
    /// files, 49 removed earlier under this count, 351 synced now: the
    /// line counts the 49 as there, 400 in all. (a): files the web moved
    /// out of the mount are no files that are to stay once the device has
    /// heard of the move, carried out or not; before it has heard, they
    /// are.
    #[test]
    fn the_line_is_the_files_that_are_to_stay() {
        let names: Vec<String> = (0..351).map(|i| format!("M/f{i}.txt")).collect();
        let synced: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
        let o = obs(&synced);
        let h = with_share(31);
        let w = Witness::default();
        let count = MassCount {
            items: (1000..1049).map(|i| format!("node {i}")).collect(),
            ..MassCount::default()
        };
        assert_eq!(
            files_to_stay(&w, &h, &o, "home", "device", Some(&count)),
            400
        );
        assert_eq!(files_to_stay(&w, &h, &o, "home", "device", None), 351);

        let mut h = with_share(31);
        assert!(h.web_mkdir("M"));
        for i in 0..10 {
            assert!(h.web_write(&format!("M/f{i}.txt"), b"x".to_vec(), true));
        }
        let names: Vec<String> = (0..10).map(|i| format!("M/f{i}.txt")).collect();
        let synced: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
        let mut o = obs(&synced);
        entries_of(&mut o, &h);
        for i in 0..8 {
            assert!(h.web_rename(&format!("M/f{i}.txt"), &format!("Team/f{i}.txt")));
        }
        let mut w = Witness::default();
        for i in 0..8 {
            w.others_changed(&format!("M/f{i}.txt"));
        }
        assert_eq!(
            files_to_stay(&w, &h, &o, "home", "device", None),
            10,
            "not heard yet"
        );
        w.heard = w.unheard.drain(..).collect();
        assert_eq!(
            files_to_stay(&w, &h, &o, "home", "device", None),
            2,
            "heard"
        );
    }

    /// The lead's rulings on R1's line (F1, and the model's eleventh
    /// review, finding 5): a file counts in the line of a mount only if
    /// its synced base lies in that mount's synced tree. A node the engine
    /// already places in the share (a move heard, not followed yet) whose
    /// base is still in home's synced tree is not in the share's line; nor
    /// in home's, which it is known to have left (ruling (a), both sides:
    /// mass-guard mg-1b).
    #[test]
    fn the_line_goes_by_the_synced_base_place() {
        let mut o = obs(&[("d", b""), ("d/f.txt", b"x")]);
        o.nodes[0].synced.as_mut().expect("a base").kind = Kind::Folder;
        let f = &mut o.nodes[1];
        f.mount = MountId("Team".into());
        f.synced.as_mut().expect("a base").parent = Some(NodeId(1));
        let h = with_share(31);
        let w = Witness::default();
        assert_eq!(files_to_stay(&w, &h, &o, "Team", "device", None), 0);
        assert_eq!(files_to_stay(&w, &h, &o, "home", "device", None), 0);
        o.nodes[1].mount = MountId("home".into());
        assert_eq!(files_to_stay(&w, &h, &o, "home", "device", None), 1);
    }

    /// R1's quiet end (option (b), ruling r1-quiet-day-ends-the-count): a
    /// count with nothing counted for a quiet day has ended, also when the
    /// world reads it to judge a pause and what its answer approves (mass-
    /// guard mg-1c: the engine's question "140 of 149" came after a quiet
    /// day; the world took the ended count's 51 as done in this window,
    /// approved only 89 of the 140, and reported the rest). And R1 asks
    /// above a quarter: 100 of 400 is no crossing, 101 is.
    /// The lead's ruling N3 (2026-12-05): only counted changes no
    /// approval covers keep a count alive while they wait in the journal;
    /// an approved removal waiting does not, so the approval ends by its
    /// quiet day and the question is asked again.
    #[test]
    fn only_unapproved_removals_waiting_keep_a_count_alive() {
        use hearth_sync_core::ids::OpId;
        use hearth_sync_core::observe::OpView;
        use hearth_sync_core::tree::OpKind;
        let mut o = obs(&[("a", b"x"), ("b", b"y")]);
        let delete = |id: u64, node: u64| OpView {
            id: OpId(id),
            kind: OpKind::DeleteLocal,
            node: NodeId(node),
            state: "planned".into(),
            attempt: 0,
            next_try: None,
            condition: None,
        };
        let key = ("home".to_owned(), "device");
        let mut w = Witness::default();
        w.mass_answered
            .insert(key.clone(), (1, BTreeSet::from(["node 1".to_owned()]), 0));
        o.ops = vec![delete(1, 1)];
        assert!(journal_waiting(&w, &o).is_empty(), "approved: no hold");
        o.ops = vec![delete(1, 1), delete(2, 2)];
        assert_eq!(journal_waiting(&w, &o), BTreeSet::from([key]));
    }

    #[test]
    fn a_count_ended_by_a_quiet_day_is_no_part_of_a_pause() {
        let h = with_share(31);
        let names: Vec<String> = (0..149).map(|i| format!("M/f{i}.txt")).collect();
        let synced: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
        let o = obs(&synced);
        let d = disk();
        let mut w = Witness::default();
        w.mass.insert(
            ("home".to_owned(), "device"),
            MassCount {
                items: (1000..1051).map(|i| format!("node {i}")).collect(),
                fresh: (1000..1051).map(|i| format!("node {i}")).collect(),
                last_ns: Some(0),
                ..MassCount::default()
            },
        );
        w.now_ns = QUIET_DAY_NS - 1;
        assert_eq!(world_mass_count(&w, &o, &d, &h, "home", "device").0, 51);
        w.now_ns = QUIET_DAY_NS;
        let (done, _, total) = world_mass_count(&w, &o, &d, &h, "home", "device");
        assert_eq!(
            (done, total),
            (0, 149),
            "the count ended with its quiet day"
        );
        let over = |n: u64, total: u64| n > 50 && n * 1000 > total * 250;
        assert!(!over(100, 400) && over(101, 400));
        // Review-core13 F1/F2: never while a removal of that mount and
        // side waits in the journal: the quiet day runs from the last step
        // that found one waiting.
        let key = ("home".to_owned(), "device");
        w.mass_waited.insert(key.clone(), QUIET_DAY_NS - 1);
        assert_eq!(
            world_mass_count(&w, &o, &d, &h, "home", "device").0,
            51,
            "a removal waited a moment ago: the count runs on"
        );
        assert!(quiet_since(Some(0), None, QUIET_DAY_NS));
        assert!(!quiet_since(Some(0), Some(1), QUIET_DAY_NS));
        assert!(!quiet_since(None, None, QUIET_DAY_NS));
        // An answer not taken within its quiet day approves nothing: a
        // step after it drops it, unless a removal waited meanwhile.
        let mut answered = Witness::default();
        NOW_NS.with(|t| t.set(0));
        answered.now_ns = 0;
        answered.mass_confirmed(&[("home".to_owned(), "device", 60, BTreeSet::new())]);
        let mut kept = answered.clone();
        kept.mass_waited.insert(key.clone(), QUIET_DAY_NS / 2);
        NOW_NS.with(|t| t.set(QUIET_DAY_NS));
        let before = d.files();
        judged(
            &mut answered,
            &d,
            &before,
            &obs(&[]),
            &[],
            RootState::Present,
            &[],
        );
        judged(
            &mut kept,
            &d,
            &before,
            &obs(&[]),
            &[],
            RootState::Present,
            &[],
        );
        NOW_NS.with(|t| t.set(0));
        assert!(
            !answered.mass_answered.contains_key(&key),
            "the answer ended"
        );
        assert!(kept.mass_answered.contains_key(&key), "a removal waited");
    }

    /// The lead, 2026-12-05, and the rule for the final set of that day.
    /// A `read_only` listing where the mount gives every right is true by
    /// a `no_permission` refusal the device received for the item only
    /// until an answer to `mounts` follows it, never bounded by the slow
    /// timer; a first refusal that no answer followed is a finding (the
    /// mounts were due to be read); a second one, after the answer, stands
    /// with no finding. And I9 leaves out a file a person made under a
    /// conflict copy's name.
    #[test]
    fn a_read_only_listing_stands_on_the_refusal_received() {
        let mut h = with_share(31);
        assert!(h.web_write("Team/f.txt", b"x".to_vec(), true));
        let d = disk();
        let found = |w: &Witness| {
            listing_found_with(w, &d, &h, "Team/f.txt", ProblemKind::ReadOnly)
                .0
                .into_iter()
                .map(|x| x.detail)
                .collect::<Vec<_>>()
        };
        let untrue = |all: &[String]| all.len() == 1 && !all[0].contains("no answer to mounts");
        let unread = |all: &[String]| all.len() == 1 && all[0].contains("no answer to mounts");
        let mut w = Witness::default();
        assert!(untrue(&found(&w)), "every right, nothing received");
        w.no_permission_refused("Team/f.txt");
        assert!(
            unread(&found(&w)),
            "true by the refusal, but the mounts were due"
        );
        w.mounts_answered();
        assert!(untrue(&found(&w)), "the answer to mounts ended it");
        w.no_permission_refused("Team/f.txt");
        w.now_ns = 3 * 3_600_000_000_000;
        assert_none(&found(&w));
        w.mounts_answered();
        assert_none(&found(&w));
        let copy = "d/f (conflict Lap, 2026-11-25 14.03.23).txt";
        let both = tree(&[("d/f.txt", b"same"), (copy, b"same")]);
        let named: BTreeSet<String> = [name_of(copy).to_owned()].into();
        assert_none(&i9_conflict_copies(&both, &named));
        assert_eq!(i9_conflict_copies(&both, &BTreeSet::new()).len(), 1);
        // R19-local: excused only where a bitrot fault altered a read of
        // that very content.
        let found = || i9_conflict_copies(&both, &BTreeSet::new());
        assert_eq!(
            bitrot_copies_excused(found(), &both, &BTreeSet::new()).len(),
            1
        );
        let other: BTreeSet<Hash> = [Hash::of(b"other")].into();
        assert_eq!(bitrot_copies_excused(found(), &both, &other).len(), 1);
        let rotten: BTreeSet<Hash> = [Hash::of(b"same")].into();
        assert_none(&bitrot_copies_excused(found(), &both, &rotten));
    }

    /// The lead's ruling on M7 (2026-12-06): a `denied` listing whose
    /// denial ended must go by the engine's slow look (E39, E47); a slow
    /// period after the end it stands for nothing. The world passed it
    /// while the settle that lifted the denial still excused the listing.
    #[test]
    fn a_denied_listing_goes_by_the_slow_look_after_its_denial_ends() {
        let h = with_share(31);
        let d = disk();
        let found = |w: &Witness| {
            listing_found_with(w, &d, &h, "d/f.txt", ProblemKind::Denied)
                .0
                .len()
        };
        let mut w = Witness::default();
        w.blocked("d", [], Blocked::Denied);
        assert_eq!(found(&w), 0, "denied");
        w.denial_ended("d", 0);
        let hour = 3_600_000_000_000;
        w.now_ns = hour;
        assert_eq!(found(&w), 0, "within the slow period");
        w.now_ns = hour + 1;
        assert_eq!(found(&w), 1, "not looked at again");
        w.denied_again("d");
        assert_eq!(found(&w), 0, "denied again");
    }

    /// R19-local is narrow (the lead, 2026-12-06): a conflict copy of
    /// identical content that no altered read decided is still I9's. The
    /// world is fed the engine's outcome (the copy beside its original)
    /// with no `bitrot` fault, then with one on another content, then on
    /// this one: only the last excuses it.
    #[test]
    fn a_copy_of_identical_content_no_altered_read_decided_is_still_i9() {
        let copy = "d/f (conflict Lap, 2026-11-25 14.03.23).txt";
        let both = tree(&[("d/f.txt", b"same"), (copy, b"same")]);
        let i9 = |bitrot: &BTreeSet<Hash>| {
            bitrot_copies_excused(i9_conflict_copies(&both, &BTreeSet::new()), &both, bitrot)
                .into_iter()
                .map(|x| x.guarantee)
                .collect::<Vec<_>>()
        };
        assert_eq!(i9(&BTreeSet::new()), ["I9"], "no read altered");
        assert_eq!(
            i9(&[Hash::of(b"other")].into()),
            ["I9"],
            "another content's read"
        );
        assert!(
            i9(&[Hash::of(b"same")].into()).is_empty(),
            "this content's read"
        );
    }

    /// The lead on races/place-mount-file (2026-12-04): a file of the
    /// person's at a present mount's place is listed `mount_place_taken`;
    /// with nothing there the listing is not so.
    #[test]
    fn a_persons_file_at_a_mounts_place_is_truly_listed() {
        let h = with_share(31);
        let mut d = disk();
        let taken = ProblemKind::MountPlaceTaken;
        assert_eq!(listing_found_on(&d, &h, "Team", taken).0.len(), 1);
        d.person_write(&p("Team"), b"mine", 0).expect("written");
        assert_none(&listing_found_on(&d, &h, "Team", taken).0);
    }

    /// The lead on the review's F4 (2026-12-04): the record of a mount's
    /// removed folder ends when the device is told the mount left; and
    /// the review's N1: a device that was told so deletes nothing in the
    /// mount until an answer names it present again.
    #[test]
    fn a_mount_the_device_is_told_has_left_ends_its_hold_and_takes_no_deletes() {
        let h = with_share(31);
        let team = mount_id(&h, "Team");
        let mut w = Witness::default();
        w.told_mounts([team.clone()]);
        w.mount_folder_removed(&team);
        w.told_mounts([team.clone()]);
        assert!(w.mounts_folder_removed.contains(&team), "still present");
        let delete = request("delete", WriteFacts::DeleteFile, "Team/f", b"x");
        let home = request("delete", WriteFacts::DeleteFile, "f", b"x");
        let asked = [delete, home];
        assert_none(&deletes_only_where_told_present(&w, &asked, &h));
        w.told_mounts([]);
        assert!(!w.mounts_folder_removed.contains(&team), "told it left");
        // The share is back on Hearth, unseen by the device.
        let found = deletes_only_where_told_present(&w, &asked, &h);
        assert_eq!(kinds(&found), ["I3"]);
        w.told_mounts([team]);
        assert_none(&deletes_only_where_told_present(&w, &asked, &h));
    }

    /// The ruling of 2026-12-02 on a removed mount's folder, both points
    /// (the delta review's N4; the lead on quick 20837): the mount is
    /// listed `mount_root_missing` and its folder is not made again; what
    /// the person puts at the place, empty too, is theirs, listed
    /// `mount_place_taken` and never taken for the mount's.
    #[test]
    fn a_removed_mounts_folder_stays_removed_and_listed() {
        let h = with_share(31);
        let mut w = Witness::default();
        w.mount_folder_removed(&mount_id(&h, "Team"));
        let judged = |d: &SimDisk, w: &mut Witness, listed: &[ProblemKind]| {
            let mut o = obs(&[]);
            for kind in listed {
                o.problems.push(ProblemView {
                    node: None,
                    path: "Team".to_owned(),
                    kind: *kind,
                    reason: String::new(),
                    count: 1,
                });
            }
            let cfg = Config::recommended("Lap", crate::probe::sim_volume(VolumeKind::Ext4));
            let names = BTreeSet::new();
            let f = SettledFacts {
                device: "Lap",
                disk: d,
                obs: &o,
                cfg: &cfg,
                hearth: &h,
                person_names: &names,
            };
            let mut out = listings(w, &f, &h.person_tree()).0;
            out.extend(mount_places_kept(w, &f));
            out.extend(removed_mount_folders_stay_removed(w, &f));
            out.len()
        };
        let missing = ProblemKind::MountRootMissing;
        let taken = ProblemKind::MountPlaceTaken;
        // Nothing at the place: listed, or a finding.
        assert_eq!(judged(&disk(), &mut w, &[missing]), 0);
        assert_eq!(judged(&disk(), &mut w, &[]), 1, "not listed");
        // A folder the engine made there: made again.
        let mut d = disk();
        d.person_mkdir(&p("Team")).expect("made");
        assert_eq!(judged(&d, &mut w, &[missing]), 1, "made again");
        // The person's own empty folder there: both listings are so, and
        // the folder is listed or a finding.
        w.person_new_folder(d.item_id(&p("Team")).expect("there"));
        assert_eq!(judged(&d, &mut w, &[missing, taken]), 0);
        assert_eq!(
            judged(&d, &mut w, &[missing]),
            1,
            "the person's folder unlisted"
        );
        assert_eq!(
            judged(&d, &mut w, &[missing, taken]),
            0,
            "never taken for the mount's"
        );
        // Without a removal an empty folder of the person's is the
        // mount's, and `mount_place_taken` on it is not so.
        let mut plain = Witness::default();
        plain.person_new_folder(d.item_id(&p("Team")).expect("there"));
        assert_eq!(judged(&d, &mut plain, &[taken]), 1);
    }

    /// The lead's rulings on quick 21045 and 21031 together, as the engine
    /// lists them: the waiting share's folder `Refused` `mount_root` with
    /// its pair, and home's folder that Hearth now has at the share's old
    /// name `NameClash`. Home's folder and what is in it wait on Hearth,
    /// left out there alone; the share is still compared at that name.
    /// Without the name clash listed, home's folder is a finding.
    #[test]
    fn hearths_item_at_a_waiting_mounts_old_place_waits_alone() {
        let mut h = with_share(31);
        assert!(h.web_write("Team/both.txt", b"b".to_vec(), true));
        assert!(h.web_write("Team/hearths.txt", b"h".to_vec(), true));
        assert!(h.mount_move("Team", "p2"));
        assert!(h.web_mkdir("Team"));
        assert!(h.web_write("Team/homes.txt", b"m".to_vec(), true));
        let mut d = disk();
        d.person_mkdir(&p("Team")).expect("made");
        d.person_write(&p("Team/both.txt"), b"b", 0)
            .expect("written");
        d.person_write(&p("Team/devices.txt"), b"d", 0)
            .expect("written");
        d.person_mkdir(&p("p2")).expect("made");
        d.person_write(&p("p2/own.txt"), b"o", 0).expect("written");
        let held = holding(&h, "Team", &d, "Team");
        let mut o = obs(&[("Team", b""), ("Team", b"")]);
        let share = &mut o.nodes[0];
        share.remote_path = Some(vec!["p2".to_owned()]);
        if let (Some(l), Some(id)) = (share.local.as_mut(), d.item_id(&p("Team"))) {
            l.file_id.id = id;
        }
        let homes = &mut o.nodes[1];
        homes.local = None;
        homes.local_path = None;
        if let (Some(r), Some(id)) = (homes.remote.as_mut(), h.at_path("Team")) {
            r.id = RemoteId(id.to_string());
        }
        entries_of(&mut o, &h);
        let listing = |node, path: &str, kind, reason: &str| ProblemView {
            node,
            path: path.to_owned(),
            kind,
            reason: reason.to_owned(),
            count: 1,
        };
        o.problems = vec![
            listing(None, "p2", ProblemKind::MountPlaceTaken, ""),
            listing(
                Some(NodeId(1)),
                "Team",
                ProblemKind::Refused,
                "mount_root, other_name:\"p2\"",
            ),
            listing(Some(NodeId(2)), "Team", ProblemKind::NameClash, ""),
        ];
        let differences = |o: &Observation| {
            let cfg = Config::recommended("Lap", crate::probe::sim_volume(VolumeKind::Ext4));
            let names = BTreeSet::new();
            let facts = SettledFacts {
                device: "Lap",
                disk: &d,
                obs: o,
                cfg: &cfg,
                hearth: &h,
                person_names: &names,
            };
            let (untrue, ex) = listings(&held, &facts, &h.person_tree());
            assert_none(&untrue);
            tree_differences(&d, &h, o, &ex)
        };
        assert_eq!(differences(&o), ["p2/hearths.txt", "Team/devices.txt"]);
        o.problems.pop();
        assert!(differences(&o).contains(&"Team/homes.txt".to_owned()));
    }

    /// R44 (quick seed 20530 on c176228): a folder Hearth deleted, kept on
    /// the device for a listed item in it, is on the device alone also
    /// when Hearth has a file at its name since (another device retyped
    /// it); not when Hearth has a folder there.
    #[test]
    fn holds_listed_is_of_the_folder_not_of_any_item_at_its_name() {
        let mut d = disk();
        d.person_mkdir(&p("d")).expect("a folder");
        d.person_write(&p("d/x"), b"x", 0).expect("a file");
        let mut o = obs(&[]);
        for (path, kind) in [
            ("d", ProblemKind::HoldsListed),
            ("d/x", ProblemKind::Denied),
        ] {
            o.problems.push(ProblemView {
                node: None,
                path: path.to_owned(),
                kind,
                reason: String::new(),
                count: 1,
            });
        }
        let cfg = Config::recommended("Lap", crate::probe::sim_volume(VolumeKind::Ext4));
        let names = BTreeSet::new();
        let untrue_of_d = |h: &Hearth| {
            let f = SettledFacts {
                device: "Lap",
                disk: &d,
                obs: &o,
                cfg: &cfg,
                hearth: h,
                person_names: &names,
            };
            listings(&Witness::default(), &f, &h.person_tree())
                .0
                .iter()
                .any(|x| x.path.as_deref() == Some("d"))
        };
        let mut retyped = with_share(31);
        assert!(retyped.web_write("d", b"file".to_vec(), true));
        assert!(!untrue_of_d(&retyped));
        let mut made_again = with_share(31);
        assert!(made_again.web_mkdir("d"));
        assert!(untrue_of_d(&made_again));
        assert!(!untrue_of_d(&with_share(31)));
    }

    /// R21 part 3 in F's judge (quick seed 20437 on c176228): an item the
    /// device listed as one it does not sync when its person deleted the
    /// folder above it stays on Hearth with that folder, though the
    /// listing has passed by the settled point; a listing of another kind
    /// (here `in_use`, of an item the device holds as synced) keeps
    /// nothing, and neither does a listing outside the folder.
    #[test]
    fn a_folder_delete_keeps_what_the_device_listed_as_not_synced() {
        let mut hearth = with_share(31);
        assert!(hearth.web_mkdir("d1"));
        assert!(hearth.web_write("d1/first", b"a".to_vec(), true));
        assert!(hearth.web_write("d1/second", b"b".to_vec(), true));
        assert!(hearth.web_write("elsewhere", b"c".to_vec(), true));
        // A settled point: nothing on Hearth is another side's news.
        hearth.settled();
        let lap = disk();
        let o = obs(&[]);
        let cfg = Config::recommended("Lap", crate::probe::sim_volume(VolumeKind::Ext4));
        let names = BTreeSet::new();
        let f = SettledFacts {
            device: "Lap",
            disk: &lap,
            obs: &o,
            cfg: &cfg,
            hearth: &hearth,
            person_names: &names,
        };
        let listing = |path: &str, kind: ProblemKind| ProblemView {
            node: None,
            path: path.to_owned(),
            kind,
            reason: String::new(),
            count: 1,
        };
        let judged = |listed: &[ProblemView]| {
            let mut w = Witness {
                settled_ids: hearth.person_ids(),
                ..Witness::default()
            };
            w.person_took_away("d1");
            w.unsynced_below_taken("d1", listed);
            let mut paths: Vec<String> = folder_deletes_keep_what_f_keeps(&w, &f)
                .into_iter()
                .filter_map(|x| x.path)
                .collect();
            paths.sort();
            paths
        };
        let all = ["d1", "d1/first", "d1/second"];
        assert_eq!(judged(&[]), all);
        assert_eq!(
            judged(&[
                listing("d1/second", ProblemKind::InUse),
                listing("elsewhere", ProblemKind::NameClash),
            ]),
            all
        );
        assert_eq!(
            judged(&[listing("d1/second", ProblemKind::NameClash)]),
            ["d1/first"]
        );
    }

    /// The lead's rule after E45, an empty folder counts too (quick 20833
    /// on 0a9c495): an empty folder another side made in the folder this
    /// device's person deleted stays, and with it the folders above it up
    /// to the deleted one; what nobody else touched is still reported.
    #[test]
    fn a_folder_delete_keeps_the_folders_above_an_empty_folder_another_side_made() {
        let mut hearth = with_share(31);
        assert!(hearth.web_mkdir("d1"));
        assert!(hearth.web_mkdir("d1/sub"));
        assert!(hearth.web_write("d1/first", b"a".to_vec(), true));
        hearth.settled();
        let ids = hearth.person_ids();
        // Since the settled point the web makes an empty folder two deep.
        assert!(hearth.web_mkdir("d1/sub/new"));
        let lap = disk();
        let o = obs(&[]);
        let cfg = Config::recommended("Lap", crate::probe::sim_volume(VolumeKind::Ext4));
        let names = BTreeSet::new();
        let f = SettledFacts {
            device: "Lap",
            disk: &lap,
            obs: &o,
            cfg: &cfg,
            hearth: &hearth,
            person_names: &names,
        };
        let mut w = Witness {
            settled_ids: ids,
            ..Witness::default()
        };
        w.person_took_away("d1");
        let paths: Vec<String> = folder_deletes_keep_what_f_keeps(&w, &f)
            .into_iter()
            .filter_map(|x| x.path)
            .collect();
        assert_eq!(paths, ["d1/first"]);
    }

    /// Review 2026-12-01 P2: `e2ee_required` is true of a folder on the
    /// device at the top of home that Hearth lacks, while the policy
    /// stands; untrue of a file there, of a folder Hearth holds, of a
    /// folder below the top, and once the policy is lifted. A true one
    /// excuses the folder and what the device holds below it only.
    #[test]
    fn e2ee_required_is_true_only_of_a_top_folder_hearth_lacks() {
        let mut h = with_share(31);
        assert!(h.set_e2ee_required(true));
        assert!(h.web_write("held.txt", b"x".to_vec(), true));
        assert!(h.set_e2ee_required(false));
        assert!(h.web_mkdir("Held"));
        assert!(h.set_e2ee_required(true));
        let mut d = disk();
        d.person_mkdir(&p("Secret")).expect("made");
        d.person_mkdir(&p("Held")).expect("made");
        d.person_mkdir(&p("Held/in")).expect("made");
        d.person_write(&p("top.txt"), b"t", 0).expect("written");
        d.person_write(&p("held.txt"), b"x", 0).expect("written");
        let e2ee = ProblemKind::E2eeRequired;
        let (untrue, ex) = listing_found_on(&d, &h, "Secret", e2ee);
        assert_none(&untrue);
        assert!(ex.exact.contains("Secret") && ex.device_only_below.contains("Secret"));
        assert!(
            !covered(&ex.paths, "Secret/x"),
            "Hearth's side below is compared"
        );
        for wrong in ["top.txt", "held.txt", "Held", "Held/in", "Absent"] {
            assert_eq!(listing_found_on(&d, &h, wrong, e2ee).0.len(), 1, "{wrong}");
        }
        assert!(h.set_e2ee_required(false));
        assert_eq!(
            listing_found_on(&d, &h, "Secret", e2ee).0.len(),
            1,
            "lifted"
        );
    }

    /// The paths the comparison of trees reports, in its order.
    fn tree_differences(d: &SimDisk, h: &Hearth, o: &Observation, ex: &Excused) -> Vec<String> {
        let cfg = Config::recommended("Lap", crate::probe::sim_volume(VolumeKind::Ext4));
        let names = BTreeSet::new();
        let f = SettledFacts {
            device: "Lap",
            disk: d,
            obs: o,
            cfg: &cfg,
            hearth: h,
            person_names: &names,
        };
        i8_trees_equal(&f, &h.person_tree(), ex, &BTreeSet::new())
            .into_iter()
            .filter_map(|x| x.path)
            .collect()
    }

    /// The id of the mount set up under this name.
    fn mount_id(h: &Hearth, name: &str) -> String {
        let m = h.state.mounts.iter().find(|m| m.name == name);
        m.expect("a mount of that name").id.clone()
    }

    /// A witness that holds the folder at `at` on `d` as the mount's own.
    fn holding(h: &Hearth, mount: &str, d: &SimDisk, at: &str) -> Witness {
        let mut w = Witness::default();
        w.mount_folder_held(&mount_id(h, mount), d.item_id(&p(at)).expect("there"));
        w
    }

    fn with_share(perms: u32) -> Hearth {
        Hearth::new(
            crate::clock::WorldTime::new(),
            1,
            &[crate::scenario::MountSpec::share("Team", perms, true, true)],
        )
    }

    #[test]
    fn a_mount_that_left_is_its_folder_and_nothing_below_it() {
        let mut h = with_share(31);
        assert!(h.web_write("Team/f", b"x".to_vec(), true));
        assert!(h.set_share_present("Team", false));
        assert_none(&listing_found(&h, "Team", ProblemKind::MountGone).0);
        assert_eq!(
            listing_found(&h, "Team/f", ProblemKind::MountGone).0.len(),
            1
        );
        assert_eq!(
            listing_found(&h, "Other", ProblemKind::MountGone).0.len(),
            1
        );
        // The share itself back at its place ends it.
        assert!(h.set_share_present("Team", true));
        assert_eq!(
            listing_found(&h, "Team", ProblemKind::MountGone).0.len(),
            1,
            "back"
        );
    }

    /// Quick 20883 on 0a9c495: another share placed where one left from
    /// ends nothing. "Team (2)" leaves; "Team", arriving while the person
    /// has a folder "Team", is placed at "Team (2)"; the device's folder
    /// there is still the departed share's.
    #[test]
    fn a_departed_mounts_place_stays_one_when_another_mount_is_placed_there() {
        let share = |name| crate::scenario::MountSpec::share(name, 31, true, true);
        let mut h = Hearth::new(
            crate::clock::WorldTime::new(),
            1,
            &[share("Team"), share("Team (2)")],
        );
        assert!(h.set_share_present("Team", false));
        assert!(h.set_share_present("Team (2)", false));
        assert!(h.web_mkdir("Team"));
        assert!(h.set_share_present("Team", true));
        assert!(h.is_mount_path("Team (2)"), "placed at the free name");
        assert!(h.web_write("Team (2)/new.txt", b"n".to_vec(), true));
        let mut d = disk();
        d.person_mkdir(&p("Team (2)")).expect("made");
        let w = holding(&h, "Team (2)", &d, "Team (2)");
        let gone = ProblemKind::MountGone;
        assert_none(&listing_found_with(&w, &d, &h, "Team (2)", gone).0);
        // Only of the departed share's own folder, still there (the delta
        // review of 2026-12-04, B2b, its probe): another folder at the
        // place, or none, keeps no mount from it, and the listing then
        // leaves nothing of the present mount out.
        let other = holding(&h, "Team", &d, "Team (2)");
        assert_eq!(
            listing_found_with(&other, &d, &h, "Team (2)", gone).0.len(),
            1
        );
        let empty = disk();
        let (untrue, ex) = listing_found_with(&w, &empty, &h, "Team (2)", gone);
        assert_eq!(untrue.len(), 1);
        let differ = tree_differences(&empty, &h, &obs(&[]), &ex);
        assert!(
            differ.contains(&"Team (2)/new.txt".to_owned()),
            "{differ:?}"
        );
    }

    /// The plan's 3.13 for a mount Hearth said to ask about (4, `prompt:
    /// ask`): what the device holds at the place of one its person has not
    /// allowed (never, or before a lost database forgot the yes) is a
    /// choice not to sync, listed `NotSelected` with all below it (quick
    /// seed 20040, E54: the world called that reason untrue anywhere).
    #[test]
    fn not_selected_is_true_only_on_the_device_in_a_mount_not_allowed() {
        let h = Hearth::new(
            crate::clock::WorldTime::new(),
            1,
            &[crate::scenario::MountSpec {
                path: "Ext".to_owned(),
                kind: crate::scenario::StorageKind::Remote,
                trash: false,
                versions: false,
                perms: 31,
                at_start: true,
            }],
        );
        let mut d = disk();
        d.person_mkdir(&p("Ext")).expect("made");
        d.person_mkdir(&p("mine")).expect("made");
        let sel = ProblemKind::NotSelected;
        let not_allowed = Witness::default();
        let (found, ex) = listing_found_with(&not_allowed, &d, &h, "Ext", sel);
        assert_none(&found);
        assert!(covered(&ex.paths, "Ext/n1"));
        // Not on the device: nothing there to choose about.
        assert_eq!(
            listing_found_with(&not_allowed, &d, &h, "Ext/gone", sel)
                .0
                .len(),
            1
        );
        // Not in such a mount: no scenario unselects a folder.
        assert_eq!(
            listing_found_with(&not_allowed, &d, &h, "mine", sel)
                .0
                .len(),
            1
        );
        // The person said yes: the mount is synced here.
        let mut allowed = Witness::default();
        let ext = h
            .state
            .mounts
            .iter()
            .find(|m| m.path == "Ext")
            .expect("the mount")
            .id
            .clone();
        allowed.allowed_mounts.insert(ext);
        assert_eq!(listing_found_with(&allowed, &d, &h, "Ext", sel).0.len(), 1);
    }

    #[test]
    fn read_only_is_true_only_where_a_right_is_missing() {
        let h = with_share(1);
        let mut d = disk();
        for folder in ["Team", "mine", "Team/d"] {
            d.person_mkdir(&p(folder)).expect("made");
        }
        d.person_write(&p("Team/new"), b"n", 0).expect("written");
        d.person_write(&p("mine/new"), b"n", 0).expect("written");
        let read_only = ProblemKind::ReadOnly;
        assert_none(&listing_found_on(&d, &h, "Team/new", read_only).0);
        // Without a node the listing used to be true anywhere.
        assert_eq!(listing_found_on(&d, &h, "mine/new", read_only).0.len(), 1);
        // And of an item that is nowhere it is not true (quick 20823).
        assert_eq!(listing_found_on(&d, &h, "Team/gone", read_only).0.len(), 1);
        // A true one excuses what the device has below it, and never
        // what Hearth has there (a download it still owes).
        let (_, ex) = listing_found_on(&d, &h, "Team/d", read_only);
        assert!(ex.exact.contains("Team/d") && ex.device_only_below.contains("Team/d"));
        assert!(!covered(&ex.paths, "Team/d/x"));
    }

    #[test]
    fn quota_is_true_only_when_the_bytes_would_not_fit() {
        let mut h = with_share(31);
        h.quota = Some(1 << 30);
        assert_eq!(listing_found(&h, "big", ProblemKind::Quota).0.len(), 1);
        assert!(h.web_write("held.bin", vec![1; 64], true));
        h.quota = Some(10);
        assert_none(&listing_found(&h, "big", ProblemKind::Quota).0);
    }

    // ----- R53: a swap of names left half way -----

    /// A world after a swap of `x` and `y` that stopped half way: Hearth
    /// has `x`'s entry under the transient name `name` and, when `held`,
    /// another entry at `y`, the place the device gives the item.
    fn half_swapped(name: &str, held: bool) -> (Hearth, u64) {
        let mut h = with_share(31);
        assert!(h.web_mkdir("x"));
        let x = h.at_path("x").expect("made");
        assert!(h.web_rename("x", name));
        if held {
            assert!(h.web_mkdir("y"));
        }
        (h, x)
    }

    /// An observation of the device: the item of entry `id` on the disk
    /// at `local`, on Hearth at `remote`, listed `SwapInterrupted` when
    /// `listed`.
    fn swap_obs(id: u64, local: &str, remote: &str, listed: bool) -> Observation {
        let mut o = obs(&[(remote, b"")]);
        let n = &mut o.nodes[0];
        n.remote.as_mut().expect("a remote picture").id = RemoteId(id.to_string());
        n.local_path = Some(p(local));
        n.synced = None;
        if listed {
            o.problems.push(ProblemView {
                node: Some(NodeId(1)),
                path: local.to_owned(),
                kind: ProblemKind::SwapInterrupted,
                reason: String::new(),
                count: 1,
            });
        }
        o
    }

    fn settled_found(h: &Hearth, o: &Observation, w: &Witness) -> Vec<Found> {
        settled_on(&disk(), h, o, w)
    }

    /// The listings' findings at a settled point on a given disk.
    fn settled_on(disk: &SimDisk, h: &Hearth, o: &Observation, w: &Witness) -> Vec<Found> {
        let cfg = Config::recommended("Lap", crate::probe::sim_volume(VolumeKind::Ext4));
        let names = BTreeSet::new();
        let f = SettledFacts {
            device: "Lap",
            disk,
            obs: o,
            cfg: &cfg,
            hearth: h,
            person_names: &names,
        };
        let tree = h.person_tree();
        let w = &met(w, h);
        let mut out = listings(w, &f, &tree).0;
        out.extend(transient_names_listed(w, &f, &tree));
        out
    }

    const TRANSIENT: &str = "x (swap Lap, 2026-11-27 14.03.22)";

    #[test]
    fn r53_a_swap_interrupted_listing_is_true_only_under_the_transient_name_with_its_place_held() {
        let (h, x) = half_swapped(TRANSIENT, true);
        let w = Witness::default();
        assert_none(&settled_found(&h, &swap_obs(x, "y", TRANSIENT, true), &w));
        // The place is free: the engine should have moved the item there.
        let (free, x) = half_swapped(TRANSIENT, false);
        let found = settled_found(&free, &swap_obs(x, "y", TRANSIENT, true), &w);
        assert!(found.iter().any(|f| f.guarantee == "I10"), "{found:?}");
        // Another device's transient name is not this device's swap.
        let other = "x (swap Desk, 2026-11-27 14.03.22)";
        let (h, x) = half_swapped(other, true);
        let found = settled_found(&h, &swap_obs(x, "y", other, true), &w);
        assert!(found.iter().any(|f| f.guarantee == "I10"), "{found:?}");
    }

    #[test]
    fn r15_a_transient_name_on_hearth_at_a_settled_point_must_be_listed() {
        let (h, x) = half_swapped(TRANSIENT, true);
        let mut w = Witness::default();
        let found = settled_found(&h, &swap_obs(x, "y", TRANSIENT, false), &w);
        assert!(found.iter().any(|f| f.guarantee == "R15"), "{found:?}");
        // After a lost database the name is an ordinary one (R53 point 6).
        w.restarted(true);
        assert_none(&settled_found(&h, &swap_obs(x, "y", TRANSIENT, false), &w));
    }

    #[test]
    fn r53_the_transient_name_is_never_a_synced_place() {
        let o = obs(&[(TRANSIENT, b"")]);
        let mut w = Witness::default();
        let mut out = Vec::new();
        transient_name_never_a_base(&w, &o, "Lap", &mut out);
        assert_eq!(out.len(), 1, "{out:?}");
        // Another device's swap name is an ordinary name here.
        out.clear();
        transient_name_never_a_base(&w, &o, "Desk", &mut out);
        assert_none(&out);
        // So is this device's own once Hearth was restored (R22).
        w.hearth_history_lost();
        transient_name_never_a_base(&w, &o, "Lap", &mut out);
        assert_none(&out);
    }

    #[test]
    fn r53_a_member_of_a_circle_waits_with_the_refusal_another_member_met() {
        // Three files rotated on the device; Hearth's `c` is locked.
        let mut h = with_share(31);
        for (n, c) in [("a", b"1"), ("b", b"2"), ("c", b"3")] {
            assert!(h.web_write(n, c.to_vec(), true));
        }
        h.refuse_path("c", Refusal::Locked);
        let ids: Vec<u64> = ["a", "b", "c"]
            .iter()
            .map(|n| h.at_path(n).expect("made"))
            .collect();
        // The device: a's item at b, b's at c, c's at a.
        let mut o = obs(&[("a", b"1"), ("b", b"2"), ("c", b"3")]);
        for (n, (id, local)) in o.nodes.iter_mut().zip(ids.iter().zip(["b", "c", "a"])) {
            n.remote.as_mut().expect("a remote picture").id = RemoteId(id.to_string());
            n.local_path = Some(p(local));
        }
        o.problems.push(ProblemView {
            node: Some(NodeId(1)),
            path: "b".into(),
            kind: ProblemKind::Locked,
            reason: String::new(),
            count: 1,
        });
        assert_none(&settled_found(&h, &o, &Witness::default()));
        // Without the circle (b's item back at b), a's wait is its own.
        o.nodes[1].local_path = Some(p("b2"));
        let found = settled_found(&h, &o, &Witness::default());
        assert!(found.iter().any(|f| f.guarantee == "I10"), "{found:?}");
    }

    #[test]
    fn a_locked_item_excuses_itself_alone() {
        assert!(matches!(excused_below(ProblemKind::Locked), Below::Nothing));
        assert!(matches!(
            excused_below(ProblemKind::KeptForIgnored),
            Below::Nothing
        ));
        assert!(matches!(
            excused_below(ProblemKind::MountGone),
            Below::Everything
        ));
    }
}
