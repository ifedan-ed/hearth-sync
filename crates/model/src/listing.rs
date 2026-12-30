//! Listings: what a device says it cannot sync (I10), read and judged.
//!
//! A device lists an item with a reason code (docs/model-needs.md has the
//! table). This module reads the codes, says what each one explains at a
//! settled point, and says when each one is true. The sources are
//! docs/sync.md 3.5 (Permissions), 3.7 (taking a file away), 3.8
//! (names), 3.14 (ignore rules) and the rulings of 3.17 (R4, R6, R9, R10,
//! R14, R16, R17, R18, R42, R44, R52, R53), named at each rule below.
//!
//! Invariants of this module:
//!
//! - A listing is about one item on one side ([`ListedAt`]). Nothing here
//!   guesses a side from a path.
//! - A reason explains only what its own rule says. A reason that is on
//!   the wrong side, or that this module does not know, explains nothing
//!   and is never true.
//! - A pointer (`other_name:<path>`) explains nothing by itself. It ties
//!   the device's path of an item to Hearth's path of the same item; the
//!   reason is at the other end of that pair, and a pointer without that
//!   reason is false.
//! - A transient listing is always true and explains nothing: at a
//!   settled point an item still listed so has not converged.
//! - A hold of a mount (a folder at a mount's place, a mount that waits
//!   for a place) holds names and moves, never unsent content (the
//!   lead's ruling of 2026-12-04): [`held_edits`] names the edits that
//!   would wait behind one, and the only listing that is true of such a
//!   file is its own `read_only_edit`.
//! - Every function is pure: it reads a snapshot and the run's history,
//!   and changes nothing.

use std::collections::BTreeSet;

use crate::name::{Volume, device_refuses, hearth_refuses_local, one_name_key};
use crate::reconcile::perms;
use crate::scenario::{Act, AdminOp, FaultOp, Side};
use crate::trace::{DeviceView, Event, ListedAt, RequestKind, RootState, ServerView, Snapshot};
use crate::tree::{EntryId, Hash, Kind, PathTree, base_name, is_within, nfc_path, parent_path};

/// A reason code, read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason<'a> {
    /// `transient:<kind>`: a problem that passes on its own.
    Transient,
    /// `name_refused:<reason>`: Hearth refuses the device item's name
    /// (3.8, last rule; sync-api 13).
    NameRefused(&'a str),
    /// `device_refused:<reason>`: the device's volume cannot hold the
    /// Hearth item's name (3.8).
    DeviceRefused(&'a str),
    /// `refused:<code>`: Hearth refuses writes at the item's path.
    Refused(&'a str),
    /// `engine_name`: a Hearth item with one of the engine's own names
    /// (R14).
    EngineName,
    /// `name_clash`: another item in the folder has the same name on
    /// this device (3.8, R4).
    NameClash,
    /// `read_only_edit`: an edit that could not go up and stays on the
    /// device (3.5 Permissions, R9).
    ReadOnlyEdit,
    /// `read_only_create`: a new item where the person may not create.
    ReadOnlyCreate,
    /// `read_only_move`: a move the rights refuse that could not be
    /// undone (R18).
    ReadOnlyMove,
    /// `denied`: the device's file system denies access to the path.
    Denied,
    /// `e2ee_required`: a folder the device made directly in home's root
    /// that Hearth refused to create under an organisation's encryption
    /// policy (contract (p)); a reason of its own, so that the person
    /// reads "your organisation requires end-to-end folders here" (the
    /// lead). Listed once, as the folder: what is in it is held by it.
    E2eeRequired,
    /// `in_use`: the disk reports the file in use by another program, and
    /// the engine failed at it twice in a row for that reason (sync.md
    /// 3.10, "File in use", Hearth main c609e721).
    InUse,
    /// `no_longer_shared`: the folder of a mount that left (R6).
    NoLongerShared,
    /// `mount_place_taken`: "a folder of yours stands where <mount>
    /// would go": a folder the person made, with content of their own,
    /// at the place of a mount that arrived (the lead's ruling of
    /// 2026-11-29). It is left untouched, nothing in it is uploaded, and
    /// the mount waits on Hearth.
    MountPlaceTaken,
    /// `mount_root_missing`: "the folder of this mount is missing on
    /// disk; nothing is changed" (the lead, 2026-12-02): the person
    /// deleted the mount's folder on the device, or made it a file. The
    /// removal is never sent (contract 5.2: a mount's root cannot be
    /// deleted or replaced), and nothing of the mount is downloaded back.
    /// Listed once, on Hearth's side, as the mount's root.
    MountRootMissing,
    /// `mount_root`, the contract's own word (sync-api 5.2, 403
    /// `mount_root`): a mount's root whose folder the person renamed or
    /// moved on the device (the lead, 2026-12-02, after R10). The move is
    /// never sent; the device's folder points at the root
    /// (`other_name:<Hearth's place>`), and what is in it syncs through
    /// the pair. Listed on Hearth's side, as the root alone.
    MountRoot,
    /// `kept_for_ignored`: a folder kept only for the ignored files in it
    /// (3.14).
    KeptForIgnored,
    /// `holds_listed`: a folder that stays on one side only because an
    /// item kept back remains in it (I10: such an item is "left
    /// untouched on the side that has it", and its folder with it).
    HoldsListed,
    /// `recovered`: a content found under a temporary name after a crash
    /// and a lost database, moved to `.hearthsync/recovered/` and never
    /// removed by the engine (R17; R24 (e); R52).
    Recovered,
    /// `no_trash`: sync would take the item away where Hearth keeps
    /// nothing of it, and the computer has no trash for that place: it
    /// stays, listed, with the one control "Remove" (sync.md 3.7, R52).
    /// Since the owner's rulings of 2026-12-06 ("Hearth is source of
    /// truth", R55 amended) only on outside storage (`external`,
    /// `remote`): elsewhere the device follows Hearth and keeps nothing.
    NoTrash,
    /// `swap_interrupted`: an item of this device's swap of names that
    /// Hearth still has under the swap's transient name, because going
    /// back was itself refused (R53, point 6).
    SwapInterrupted,
    /// `other_name:<path>`: the same item is at `<path>` on the other
    /// side (R10 and every other case of one item under two paths).
    OtherName(&'a str),
    /// `out_of_reach`: a synced item gone from its place on the device
    /// that is not taken for deleted, because it is, or may be, where the
    /// device cannot follow it: at a name that never syncs or below one,
    /// or in a folder the disk denies (ruled 2026-12-22: "hold it and list
    /// it ... never delete"). Listed at Hearth's place: the device has
    /// nothing at its own.
    OutOfReach,
    /// A code this module does not know.
    Unknown,
}

impl<'a> Reason<'a> {
    /// Reads a reason code.
    #[must_use]
    pub fn parse(code: &'a str) -> Reason<'a> {
        if code.starts_with("transient:") {
            return Reason::Transient;
        }
        if let Some(r) = code.strip_prefix("name_refused:") {
            return Reason::NameRefused(r);
        }
        if let Some(r) = code.strip_prefix("device_refused:") {
            return Reason::DeviceRefused(r);
        }
        if let Some(r) = code.strip_prefix("refused:") {
            return Reason::Refused(r);
        }
        if let Some(p) = code.strip_prefix("other_name:") {
            return Reason::OtherName(p);
        }
        match code {
            "engine_name" => Reason::EngineName,
            "name_clash" => Reason::NameClash,
            "read_only_edit" => Reason::ReadOnlyEdit,
            "read_only_create" => Reason::ReadOnlyCreate,
            "read_only_move" => Reason::ReadOnlyMove,
            "denied" => Reason::Denied,
            "in_use" => Reason::InUse,
            "e2ee_required" => Reason::E2eeRequired,
            "no_longer_shared" => Reason::NoLongerShared,
            "mount_place_taken" => Reason::MountPlaceTaken,
            "mount_root_missing" => Reason::MountRootMissing,
            "mount_root" => Reason::MountRoot,
            "kept_for_ignored" => Reason::KeptForIgnored,
            "holds_listed" => Reason::HoldsListed,
            "recovered" => Reason::Recovered,
            "no_trash" => Reason::NoTrash,
            "swap_interrupted" => Reason::SwapInterrupted,
            "out_of_reach" => Reason::OutOfReach,
            _ => Reason::Unknown,
        }
    }

    /// Whether this is a reason a listing of a device item may carry and
    /// that explains why that item is not on Hearth as it is here.
    fn explains_device_item(self) -> bool {
        matches!(
            self,
            Reason::NameRefused(_)
                | Reason::NameClash
                | Reason::ReadOnlyEdit
                | Reason::ReadOnlyCreate
                | Reason::ReadOnlyMove
                | Reason::NoLongerShared
                | Reason::MountPlaceTaken
                | Reason::KeptForIgnored
                | Reason::HoldsListed
                | Reason::Denied
                | Reason::InUse
                | Reason::Refused(_)
                | Reason::E2eeRequired
                | Reason::NoTrash
        )
    }

    /// Whether the reason keeps a device folder local with what the
    /// person moves into it, so that an item inside it waits there and
    /// Hearth's end of it points at it: a folder whose name Hearth refuses
    /// (M21, the review's finding 19). Not a folder refused
    /// `e2ee_required` nor one shut out at a mount's place: there
    /// Hearth's old place is listed nothing of its own, the folder's one
    /// listing covers what waits on it (the lead's R-E2EE-MOVE, and his
    /// ruling on seed 5539 reading `mount_place_taken` so;
    /// `check::moved_into_held_folder`).
    fn keeps_folder_local(self) -> bool {
        matches!(self, Reason::NameRefused(_))
    }

    /// Whether the reason is about a folder alone and never about what
    /// is in it: the folder is kept for its contents' sake, and each of
    /// those answers for itself.
    fn folder_alone(self) -> bool {
        matches!(self, Reason::KeptForIgnored | Reason::HoldsListed)
    }

    /// Whether this is a reason a listing of a Hearth item may carry and
    /// that explains why that item is not on the device as it is there.
    fn explains_hearth_item(self) -> bool {
        matches!(
            self,
            Reason::DeviceRefused(_)
                | Reason::EngineName
                | Reason::NameClash
                | Reason::HoldsListed
                | Reason::Denied
                | Reason::InUse
                | Reason::Refused(_)
                | Reason::NoTrash
                | Reason::SwapInterrupted
                | Reason::MountPlaceTaken
                | Reason::MountRootMissing
                | Reason::MountRoot
                | Reason::OutOfReach
        )
    }

    /// Whether the reason keeps the item back on both sides: nothing of
    /// it moves in either direction while it lasts (I10: "left untouched
    /// on the side that has them").
    fn blocks_both_sides(self) -> bool {
        matches!(
            self,
            Reason::Denied
                | Reason::InUse
                | Reason::Refused(_)
                | Reason::E2eeRequired
                | Reason::MountPlaceTaken
        )
    }
}

/// What happened in a run that decides whether some listings are true:
/// the paths Hearth was told to refuse, the paths a device's disk denies,
/// the mounts that left. Fed one step at a time.
#[derive(Debug, Clone, Default)]
pub struct History {
    /// (Hearth path in NFC, code) of every `admin refuse`.
    refused: BTreeSet<(String, String)>,
    /// (device, path in NFC) of every `fault deny`, until its `deny-end`.
    denied: BTreeSet<(String, String)>,
    /// Per (device, path in NFC) of a denial whose `deny-end` came, the
    /// time of the end, until the device reads the path again (an upload
    /// from it, or a change of its engine's on the disk there): what the
    /// device listed for the denial stays true until then, and the slow
    /// timer makes that read due within a period (R46; the lead,
    /// 2026-12-05, on the simulator's
    /// `sim-a-folder-kept-for-a-listed-item-beside-a-file-at-its-name` and
    /// its seed 21900: "a listing that was true while the deny stood must
    /// not be called untrue at the very settled point that lifts it, before
    /// the device has had a step to read the file again; and it must be
    /// called untrue if it still stands after the device has read").
    denials_ended: std::collections::BTreeMap<(String, String), i64>,
    /// Per place (NFC), the identities (`MountView::id`) of the mounts
    /// that left from it at some point: R6 is about that mount's folder,
    /// at the place the mount had when it left. Another mount placed there
    /// later is "something else" (R6), never the departed one's return
    /// (the third review's finding 6).
    left: std::collections::BTreeMap<String, BTreeSet<String>>,
    /// (device, place in NFC) of each folder a device listed
    /// `no_longer_shared` (R6), for as long as its disk keeps a folder
    /// at that place: the folder a mount left behind there. Once the
    /// person deletes or moves it, or a new root without it is confirmed,
    /// a folder made there later is the person's own, and the lead's
    /// `mount_place_taken` judges it when a mount is there (seed 11212:
    /// after a replaced root, the person's new `Team` met the returning
    /// share).
    departed_folders: BTreeSet<(String, String)>,
    /// Per place (NFC), the number of the step at which a mount last left
    /// from it (`seen` then), and that mount's identity.
    left_at: std::collections::BTreeMap<String, (usize, String)>,
    /// Per (device, place in NFC), the mount (its identity) whose root the
    /// device's synced tree held there when the mount left, and the number
    /// of that step: a device that did not see Hearth move the mount knows
    /// its folder where it last synced it (seed 28987: offline, Lap held
    /// the share at `n2` while Desk moved it into `d1`, and it left from
    /// there). Where no synced row holds the root then (a restore's resync
    /// without history), the folders the device knows as the mount's
    /// (`known_folders`) stand in its place (seed 44307 at 2b3c164).
    left_on_devices: std::collections::BTreeMap<(String, String), (String, usize)>,
    /// How many steps have been noted: each rename and departure carries
    /// its number, so that a rule can tell which came first.
    seen: usize,
    /// The folders each device knows as a mount's root (the lead's
    /// ruling on `mount_place_taken`: "only if the device knew it as that
    /// mount's folder before"; the fourth review's finding 1): per
    /// (device, the folder's place on its disk, NFC), the identity of the
    /// mount (`MountView::id`). Known by the folder, not by the mount:
    ///
    /// - a folder becomes known at the step at which the device's synced
    ///   tree comes to hold the mount's root at the mount's place, with
    ///   the disk holding a folder there (or at the run's start, where it
    ///   already does), never at a later step where the row merely stays:
    ///   a folder the person made at that place since is another folder
    ///   (the lead on probe C: "the engine detects moves by file
    ///   identity");
    /// - it is followed through every move of it, or of a folder above
    ///   it, on its disk (the person's and the engine's: a disk knows no
    ///   ids, so a move is the one link between the folder's places);
    ///   Hearth's move of the mount is not the folder's (probe B);
    /// - it ends when the disk no longer holds a folder at its place (the
    ///   person deleted it or made it a file: probe A), when the device
    ///   loses its database (the lead's Q1), and when its person confirms
    ///   a replaced root (seed 11212). A restore's resync keeps it (R22
    ///   part 2 drops what the device held from Hearth, not which local
    ///   folder is the mount's), and so does a root that is away (its
    ///   disk is hidden, not gone). A mount that leaves ends it: what it
    ///   left behind is a departed folder (R6), the person's own, also
    ///   once the mount returns elsewhere (the lead's Q3; seed 52513:
    ///   `Club` left and came back as `Club (2)`, and the person's delete
    ///   of the folder left at `Club` read as a removal of the mount's
    ///   folder). Its return makes it known again where its root is
    ///   synced at its place.
    known_folders: std::collections::BTreeMap<(String, String), String>,
    /// (device, mount identity) of every mount whose folder, known to the
    /// device (`known_folders`), its disk lost at its person's delete or
    /// change of kind, while the root was present and the mount was
    /// there: the person deleted it (or a folder above it) or made it a file
    /// (the lead, 2026-12-02). The removal is never sent, nothing of the
    /// mount is downloaded back, and the mount is listed
    /// `mount_root_missing`, wherever Hearth moves it, until the device
    /// loses its database or its person confirms a replaced root (then
    /// the folder is made again).
    /// Each with the step (`seen`) at which it went missing: a folder
    /// the mount had left behind before then (R6) stays a departed folder
    /// (seed 52513's companion).
    roots_missing: std::collections::BTreeMap<(String, String), usize>,
    /// Per device, the mounts (by identity) it was last told are present
    /// (the lead on seed 20837, 2026-12-04: "Judge by what the device was
    /// told (the mounts answers it received), not Hearth's history"): the
    /// run's start, then Hearth's mounts at each mounts answer the device
    /// received (sync-api 4; the lead on seed 20645: "only the `mounts`
    /// answer tells a device that a mount left (it alone says WHICH); a
    /// changes, tree or wait answer whose tag changed only says that
    /// something changed"). A share that
    /// left and came back between two such answers was, to the device,
    /// there all along.
    told_mounts: std::collections::BTreeMap<String, BTreeSet<String>>,
    /// (Device, mount) of each removal in `roots_missing` made while the
    /// share was away and the device not told: the folder removed was a
    /// present mount's to it, and no folder the share left behind (R6).
    removed_untold: BTreeSet<(String, String)>,
    /// Per (device, mount), the step of a removal in `roots_missing`
    /// whose hold ended because the device was told the mount left
    /// (`History::note_told`): the mount left no folder behind there.
    /// Ended when the device's synced tree holds the mount's root at a
    /// folder of its disk again (`note_mount_roots_synced`): a later
    /// leave leaves that folder behind.
    removed_before_leaving: std::collections::BTreeMap<(String, String), usize>,
    /// Each delete, rename away or change of kind a device's person made,
    /// as (device, path in NFC, step): a departed share's folder at or
    /// below that path removed after the share left is gone, and a folder
    /// made at its place later is the person's (the lead on seed 20837:
    /// "a folder made after the leftover was removed is the person's";
    /// the ninth review's finding 7).
    person_removals: Vec<(String, String, usize)>,
    /// Per (device, mount), the step at which the device was last told
    /// that the mount is gone (`told_mounts`): until then its person's
    /// moves of the mount's folder are moves of a present mount's folder,
    /// and the folder is the one the share leaves behind wherever it is
    /// when the device learns of it.
    told_gone: std::collections::BTreeMap<(String, String), usize>,
    /// Per (device, a folder's place on its disk, NFC), the entry of the
    /// synced row that folder stands for: kept, followed and ended by the
    /// same rules as `known_folders`, for every folder row (`place_taken`
    /// asks it whether the folder at a mount's place is the one its synced
    /// row there was made for, and so holds the name by R42; a folder the
    /// person made there since is not: probe C).
    synced_folders: std::collections::BTreeMap<(String, String), EntryId>,
    /// The devices that lost their database at some point.
    lost_database: BTreeSet<String>,
    /// Per (device, file path in NFC) the disk reports in use (`fault
    /// <device> in-use`, until `in-use-end`), how many of the engine's
    /// disk operations on it the disk refused for that since (3.10), and
    /// the path the fault named: the file keeps its watch where an
    /// engine's move of a folder above it takes it, and `in-use-end` names
    /// it by the path its fault named (the simulator's seed 21973: the
    /// folder renamed `d2` to `D2`, the end naming `d2/f4.txt`), and the
    /// file's path as the disk spells it ([`file_in_use_spelled`]): the use
    /// is of that one file, which a person's delete, move or change of kind
    /// ends, whatever other name of the same NFC path the disk holds (seed
    /// 59779).
    in_use: std::collections::BTreeMap<(String, String), (usize, String, String)>,
    /// Whether an organisation's encryption policy is on now (`admin
    /// e2ee-required`; contract (p)). Its change is an item of the home
    /// feed on which every refused create is retried (contract (q)), so
    /// once it is off a refused folder is synced by the next settled
    /// point, and its listing is no longer true.
    e2ee_on: bool,
    /// The devices whose computer has no trash for the root's volume
    /// (`fault <device> no-trash`; it lasts to the end of the run).
    no_trash: BTreeSet<String>,
    /// The entries that left Hearth's current files with nothing added
    /// to what Hearth's writes kept of them: a removal Hearth reports as
    /// `deleted` (R37, R52: a backend act, a delete on a mount without a
    /// trash), not `trashed`.
    reported_deleted: BTreeSet<EntryId>,
    /// Per (device, Hearth path in NFC), the code of the last refusal the
    /// device received for an upload or a write there, until a request
    /// of its for that path gets through.
    last_refusal: std::collections::BTreeMap<(String, String), String>,
    /// (Device, mount) for which the device received a 507 `quota`, and
    /// has had no upload of its into that mount carried out since: an
    /// upload that gets through shows the owner's room is no longer used
    /// up, and what the 507 said ends with it (the review of 2026-12-05,
    /// its finding 2: kept for the rest of the run, it made every later
    /// quota listing in the mount true).
    quota_told: BTreeSet<(String, String)>,
    /// Per (device, mount), the time (Hearth's clock) of the device's
    /// last request into that mount that carried bytes (an upload, a
    /// create, a replace, whatever its answer) or was answered `quota`:
    /// when the owner's room was last tried. R46: the slow timer retries
    /// a quota refusal once a period, so a listing that rests on a 507 is
    /// true only until its retry is due (the ninth review's finding 6).
    room_tried: std::collections::BTreeMap<(String, String), i64>,
    /// Per (device, Hearth path in NFC), the time of the device's last
    /// upload or write for that path (a move: its source and its target)
    /// that Hearth answered: the item's own retry.
    requested: std::collections::BTreeMap<(String, String), i64>,
    /// The rights each device holds for each mount, by (device, the
    /// mount's identity): those of the run's start and of the last mounts
    /// answer it received (sync-api 4). The lead's ruling of 2026-12-05
    /// on a 403 against them reads a refusal against these, never against
    /// Hearth's rights of the moment.
    held_rights: std::collections::BTreeMap<(String, String), u8>,
    /// Per (device, Hearth path in NFC), each write Hearth refused 403
    /// `no_permission` although the rights the device held for its mount
    /// allowed it, with where it stands ([`RightsRefusal`]), until the
    /// mounts answer after it takes the rights away, or a write there is
    /// answered (carried out, its answer lost, or refused with another
    /// code: the lead, 2026-12-05, "the device did send again; the new
    /// answer is judged by its own rule"): the lead's rulings of
    /// 2026-12-05, "the device reads
    /// the mounts again at once, one read a refusal, and plans on that
    /// answer" (writes; and moves, R18 with R46). For a move, its source
    /// and its target.
    rights_refusals: std::collections::BTreeMap<(String, String), (RequestKind, RightsRefusal)>,
    /// The entries that left Hearth's current files by a delete on a
    /// mount with a trash and without versions (reported `trashed`; the
    /// lead's E61).
    trashed_unversioned: BTreeSet<EntryId>,
    /// (device, from, to) of every rename or move a person carried out on
    /// a device, and of every move an engine made of a synced item there
    /// ([`History::note_engine_moves`]), in the run's order, paths in
    /// NFC: the way back from an
    /// item's present place on the disk to the places it had before, for
    /// a rule that needs the synced row of that very item (R52's
    /// `no_trash`, seed 7525). A disk knows no ids, so this is the one
    /// link a judge has between a moved item and its row.
    renames: Vec<Rename>,
    /// Where a person's act began or ended an item on a device's disk
    /// (a create, a copy's target, a delete, a change of kind): (device,
    /// path in NFC, the step's number). The item at that path afterwards
    /// is another than the one before, whatever earlier renames led there.
    remade: Vec<(String, String, usize)>,
    /// Where a person's act gave a device file its content (a create, an
    /// edit, a change of kind, a copy's target): (device, path in NFC,
    /// the step's number).
    written: Vec<(String, String, usize)>,
    /// The entries a device made on Hearth by a create of its own:
    /// (device, entry, the step's number).
    uploads: Vec<(String, EntryId, usize)>,
}

/// Where a write refused 403 `no_permission` against the rights the
/// device held stands (the lead's rulings of 2026-12-05 on R46 and R18).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RightsRefusal {
    /// The device has received no mounts answer since the refusal.
    Unread,
    /// The mounts answer after it gives the rights the write needs: the
    /// write is sent again; neither a listing for rights nor a move's undo
    /// is due.
    Confirmed,
    /// Refused again after the answer confirmed the rights: "a second
    /// 403 against rights just confirmed": listed, or a move undone (R18).
    Again,
}

/// One rename or move a person carried out on a device, with the synced
/// rows of what it moved as they were just before it.
#[derive(Debug, Clone)]
struct Rename {
    /// The device whose disk it was.
    device: String,
    /// Where the item was, in NFC.
    from: String,
    /// Where it went, in NFC.
    to: String,
    /// The file rows of the device's synced tree at or below `from` just
    /// before the move, each by its place relative to `from` (`""` for
    /// the item itself), with Hearth's entry and the content. Read then,
    /// not later: once the item has left, another item may take the row
    /// at its old place (seed 927: Hearth's folder that replaced the file
    /// is synced there while the file waits elsewhere, listed `no_trash`).
    rows: Vec<(String, EntryId, Hash)>,
    /// The number of the step that made it (`History::seen` then).
    at: usize,
}

impl History {
    /// Notes the entries a step took from Hearth's current files in a way
    /// Hearth reports as `deleted` (`reported_deleted`).
    fn note_removals(&mut self, event: &Event, before: &Snapshot, after: &Snapshot) {
        if std::sync::Arc::ptr_eq(&before.server.tree, &after.server.tree) {
            return;
        }
        {
            // (An entry that is back, by a restore, is no longer gone; a
            // mount that left took its entries with it, which is no
            // removal Hearth reports.)
            let live: BTreeSet<EntryId> = after.server.tree.ids.values().copied().collect();
            self.reported_deleted.retain(|id| !live.contains(id));
            self.trashed_unversioned.retain(|id| !live.contains(id));
            // (`deleted`: by a backend act, behind Hearth's back, or on
            // a mount without a trash. What Hearth kept cannot tell: a
            // trashed content may have been a version already.)
            let backend =
                matches!(event, Event::Admin(op) if crate::check::backend_act(op).is_some());
            for (path, id) in &before.server.tree.ids {
                let mount = before
                    .server
                    .mount_of(path)
                    .filter(|(at, _)| after.server.mounts.contains_key(*at));
                if mount.is_some_and(|(_, m)| backend || !m.trash) && !live.contains(id) {
                    self.reported_deleted.insert(*id);
                } else if mount.is_some_and(|(_, m)| m.trash && !m.versions) && !live.contains(id) {
                    self.trashed_unversioned.insert(*id);
                }
            }
        }
    }

    /// Notes what a step did to the items themselves: a person's act
    /// that began, ended or wrote a device item, and a device's own
    /// create of an entry on Hearth.
    fn note_item_acts(&mut self, event: &Event, before: &Snapshot, after: &Snapshot) {
        match event {
            Event::Person {
                side: Side::Device(device),
                act:
                    act @ (Act::Create { path, .. }
                    | Act::Mkdir { path }
                    | Act::Delete { path }
                    | Act::Retype { path, .. }
                    | Act::Copy { to: path, .. }),
                applied: true,
            } => {
                self.remade
                    .push((device.clone(), nfc_path(path), self.seen));
                if !matches!(act, Act::Mkdir { .. } | Act::Delete { .. }) {
                    self.written
                        .push((device.clone(), nfc_path(path), self.seen));
                }
            }
            Event::Person {
                side: Side::Device(device),
                act: Act::Edit { path, .. },
                applied: true,
            } => {
                self.written
                    .push((device.clone(), nfc_path(path), self.seen));
            }
            Event::Engine {
                device,
                action:
                    crate::trace::EngineAction::Request(crate::trace::Request {
                        kind: crate::trace::RequestKind::Write(w),
                        ..
                    }),
            } if matches!(w.op, crate::trace::WriteOp::CreateFile) => {
                let path = nfc_path(&w.path);
                if let Some(id) = after.server.tree.id_at(&path)
                    && before.server.tree.id_at(&path) != Some(id)
                {
                    self.uploads.push((device.clone(), id, self.seen));
                }
            }
            _ => {}
        }
    }

    /// Takes note of one step of the run: its event, and the run before
    /// and after it. A mount has left when Hearth had it before a step
    /// and not after, whatever took it (a share withdrawn, or a restore
    /// to a day before the share was given).
    pub fn note(&mut self, event: &Event, before: &Snapshot, after: &Snapshot) {
        self.seen += 1;
        self.note_removals(event, before, after);
        self.note_refusals(event, before, after.time);
        self.note_denials(event, before, after);
        self.note_item_acts(event, before, after);
        self.note_mounts(before, after);
        // (The start before the first step is judged: seed 1375.)
        if self.seen == 1 {
            self.note_start_mount_folders(before);
            self.note_start_mounts_told(before);
        }
        self.note_told(event, after);
        self.note_known_folders(event, before, after);
        self.note_departed_folders(after);
        self.note_in_use_places(event, before, after);
        self.note_in_use_faults(event, before);
        match event {
            Event::Admin(AdminOp::Refuse { path, code }) => {
                self.refused.insert((nfc_path(path), code.clone()));
            }
            Event::Admin(AdminOp::E2eeRequired { on }) => self.e2ee_on = *on,
            Event::Fault {
                device,
                fault: FaultOp::DbDeleted,
            } => {
                self.lost_database.insert(device.clone());
            }
            Event::Fault {
                device,
                fault: FaultOp::NoTrash,
            } => {
                self.no_trash.insert(device.clone());
            }
            Event::Person {
                side: Side::Device(device),
                act: Act::Delete { path } | Act::Retype { path, .. },
                applied: true,
            } => {
                self.person_removals
                    .push((device.clone(), nfc_path(path), self.seen));
            }
            Event::Person {
                side: Side::Device(device),
                act: Act::Rename { from, to },
                applied: true,
            } => {
                self.person_removals
                    .push((device.clone(), nfc_path(from), self.seen));
                // By the disk's own spelling of the two places, where the
                // step shows the move: the person names a file as the
                // volume finds it, which may be another spelling of the
                // name the disk and the synced tree hold (seed 20574: a
                // FAT disk's `Σοφίας`, renamed as `σοφίασ`; the way back
                // to its row was lost).
                let shown = before
                    .devices
                    .get(device)
                    .zip(after.devices.get(device))
                    .and_then(|(b, a)| match crate::check::disk_change(&b.tree, &a.tree) {
                        crate::check::DiskChange::Moved { from, to } => Some((from, to)),
                        _ => None,
                    });
                let (from, to) = shown.unwrap_or_else(|| (from.clone(), to.clone()));
                let from = nfc_path(&from);
                let rows = before
                    .devices
                    .get(device)
                    .map_or_default(|d| rows_at_or_below(&d.synced, &from));
                self.renames.push(Rename {
                    device: device.clone(),
                    from,
                    to: nfc_path(&to),
                    rows,
                    at: self.seen,
                });
            }
            Event::Engine { device, .. } => self.note_engine_moves(device, before, after),
            _ => {}
        }
    }

    /// The departed folders' part of [`History::note`]: each folder a
    /// device lists `no_longer_shared`, kept while its disk has a folder
    /// at that place (a root that is away hides its disk; the folder is
    /// not gone).
    ///
    /// A listing the device has not yet dropped does not bring back a
    /// folder its person removed since the mount left: a folder made at
    /// the place after that is the person's (the simulator's seed 21813;
    /// the lead on seed 20837, and the ninth review's finding 7).
    fn note_departed_folders(&mut self, after: &Snapshot) {
        for (name, d) in &after.devices {
            for (at, why) in &d.listed {
                if let ListedAt::Device(p) = at
                    && why == "no_longer_shared"
                {
                    let place = nfc_path(p);
                    let left = self.left_at.get(&place).map_or(0, |(step, _)| *step);
                    if !self.removed_since(name, &place, left) {
                        self.departed_folders.insert((name.clone(), place));
                    }
                }
            }
        }
        self.departed_folders.retain(|(name, place)| {
            after
                .devices
                .get(name)
                .is_some_and(|d| d.root != RootState::Present || has_folder(&d.tree, place))
        });
    }

    /// Whether `device`'s folder at `place` (NFC) is the one a mount left
    /// behind there (R6), still on its disk.
    fn holds_departed_folder(&self, device: &str, place: &str) -> bool {
        self.departed_folders
            .contains(&(device.to_string(), place.to_string()))
    }

    /// The files in use' part of [`History::note`] for the faults and the
    /// disk's refusals: a watch begins, ends, or counts a refusal.
    fn note_in_use_faults(&mut self, event: &Event, before: &Snapshot) {
        match event {
            // Only a file the disk has can be in use (a path with none:
            // the fault does nothing).
            Event::Fault {
                device,
                fault: FaultOp::InUse(path),
            } => {
                if let Some(spelled) = before
                    .devices
                    .get(device)
                    .and_then(|d| file_in_use_spelled(&d.tree, path))
                {
                    let path = nfc_path(path);
                    self.in_use
                        .insert((device.clone(), path.clone()), (0, path, spelled));
                }
            }
            Event::Fault {
                device,
                fault: FaultOp::InUseEnd(path),
            } => {
                let end = nfc_path(path);
                self.in_use.retain(|(d, at), (_, named, _)| {
                    !(d == device && (*at == end || *named == end))
                });
            }
            Event::Engine {
                device,
                action: crate::trace::EngineAction::DiskRefused { path, reason },
            } if reason == "in_use" => {
                // The disk refuses an operation on a file in use, or on a
                // folder that holds one (NTFS refuses to move a folder
                // while a file in it is open without delete sharing: the
                // lead's ruling on seed 3669's reading): each file in use
                // at or below the path counts the failure.
                let at = nfc_path(path);
                for ((d, file), (n, ..)) in &mut self.in_use {
                    if d == device && is_within(file, &at) {
                        *n += 1;
                    }
                }
            }
            _ => {}
        }
    }

    /// The files in use' part of [`History::note`]: where each still is.
    fn note_in_use_places(&mut self, event: &Event, before: &Snapshot, after: &Snapshot) {
        // A file is in use only while the disk has a file at that path
        // (the person may delete it or make it a folder; 3.10 speaks of
        // the file the disk reports). An engine's step never ends it: the
        // disk refuses the engine's removal or move of it, and one that
        // happened all the same is `check::check_in_use`'s finding (the
        // third review's finding 11). An engine's move of a folder above
        // it takes the file along.
        // (A root that is away hides its disk; the file is not gone.)
        let engine = crate::check::engine_device(event);
        if let Some(device) = engine
            && let (Some(b), Some(a)) = (before.devices.get(device), after.devices.get(device))
            && let crate::check::DiskChange::Moved { from, to } =
                crate::check::disk_change(&b.tree, &a.tree)
        {
            let (spelled_from, spelled_to) = (from.clone(), to.clone());
            let (from, to) = (nfc_path(&from), nfc_path(&to));
            self.in_use = std::mem::take(&mut self.in_use)
                .into_iter()
                .map(|((d, path), (n, named, spelled))| {
                    if d != device {
                        return ((d, path), (n, named, spelled));
                    }
                    let spelled = if is_within(&spelled, &spelled_from) && spelled != spelled_from {
                        format!("{spelled_to}{}", &spelled[spelled_from.len()..])
                    } else {
                        spelled
                    };
                    if is_within(&path, &from) && path != from {
                        let moved = format!("{to}{}", &path[from.len()..]);
                        ((d, moved), (n, named, spelled))
                    } else {
                        ((d, path), (n, named, spelled))
                    }
                })
                .collect();
        }
        self.in_use.retain(|(device, _), (_, _, spelled)| {
            engine == Some(device.as_str())
                || after.devices.get(device).is_some_and(|d| {
                    d.root != crate::trace::RootState::Present
                        || d.tree.get(spelled).is_some_and(|k| !k.is_folder())
                })
        });
    }

    /// The start's part of `told_mounts`: every device knows the mounts
    /// the run starts with.
    fn note_start_mounts_told(&mut self, start: &Snapshot) {
        let present: BTreeSet<String> =
            start.server.mounts.values().map(|m| m.id.clone()).collect();
        for name in start.devices.keys() {
            self.told_mounts.insert(name.clone(), present.clone());
            for m in start.server.mounts.values() {
                self.held_rights
                    .insert((name.clone(), m.id.clone()), m.perms);
            }
        }
    }

    /// The answers' part of `told_mounts` and `told_gone`: a device is
    /// told of its mounts by each mounts answer it receives.
    /// A mount it is told is gone takes its `mount_root_missing` with it
    /// (the lead, 2026-12-04: "The hold ended with the mount: the return
    /// is an arrival, the folder is made again and synced ... Only a
    /// device never told of the leave keeps the hold").
    fn note_told(&mut self, event: &Event, after: &Snapshot) {
        let Event::Engine {
            device,
            action:
                crate::trace::EngineAction::Request(crate::trace::Request {
                    kind: RequestKind::Mounts,
                    outcome: crate::trace::Outcome::Done,
                }),
        } = event
        else {
            return;
        };
        // The answer gives each mount's rights, which the device holds
        // from now on; it is the read every refusal against the rights
        // held before it asked for.
        for m in after.server.mounts.values() {
            self.held_rights
                .insert((device.clone(), m.id.clone()), m.perms);
        }
        // Each refusal of this device against the rights it held is read:
        // confirmed where the answer gives the rights it needs, ended
        // where it takes them away (R18 and the listing by rights hold).
        // A confirmed one not yet sent again is read again too: rights
        // gone by a later answer, it is owed no more (the ninth review's
        // finding 3: an owed refusal is judged at every settled point).
        let refusals: Vec<((String, String), RequestKind)> = self
            .rights_refusals
            .iter()
            .filter(|((d, _), (_, state))| d == device && *state != RightsRefusal::Again)
            .map(|(k, (kind, _))| (k.clone(), kind.clone()))
            .collect();
        for (key, kind) in refusals {
            if self.held_rights_allow(device, &kind, &after.server) {
                self.rights_refusals
                    .insert(key, (kind, RightsRefusal::Confirmed));
            } else {
                self.rights_refusals.remove(&key);
            }
        }
        let now: BTreeSet<String> = after.server.mounts.values().map(|m| m.id.clone()).collect();
        let gone: Vec<String> = self
            .told_mounts
            .get(device)
            .into_iter()
            .flatten()
            .filter(|id| !now.contains(*id))
            .cloned()
            .collect();
        for id in gone {
            // (The hold ends; that the folder was removed before the
            // mount left stays known: it left no folder behind, seed
            // 7525.)
            let key = (device.clone(), id);
            if let Some(missing) = self.roots_missing.remove(&key) {
                self.removed_before_leaving.insert(key.clone(), missing);
            }
            self.told_gone.insert(key, self.seen);
        }
        // (A mount the device is told is back starts anew.)
        let back: Vec<String> = now
            .iter()
            .filter(|id| {
                self.told_mounts
                    .get(device)
                    .is_some_and(|m| !m.contains(*id))
            })
            .cloned()
            .collect();
        for id in back {
            self.removed_untold.remove(&(device.clone(), id));
        }
        self.told_mounts.insert(device.clone(), now);
    }

    /// The mounts' part of [`History::note`]: which left from where, by
    /// identity, and where each device last synced the root of each.
    fn note_mounts(&mut self, before: &Snapshot, after: &Snapshot) {
        for (place, mount) in &before.server.mounts {
            if after.server.mount_by_id(&mount.id).is_none() {
                self.left
                    .entry(nfc_path(place))
                    .or_default()
                    .insert(mount.id.clone());
                self.left_at
                    .insert(nfc_path(place), (self.seen, mount.id.clone()));
                let root = before.server.tree.id_at(place);
                for (name, d) in &before.devices {
                    if let Some(row) = root.and_then(|id| d.synced.path_of(id)) {
                        self.left_on_devices
                            .insert((name.clone(), nfc_path(row)), (mount.id.clone(), self.seen));
                    } else {
                        // No row holds the root (a restore's resync without
                        // history took it): the device still knows which
                        // local folder is the mount's (`known_folders`; R22
                        // part 2 drops what it held from Hearth, not that),
                        // and that folder is the one left behind, never
                        // Hearth's place (seed 44307 of the generator at
                        // 2b3c164: Hearth had moved the mount onto the
                        // person's own `n1`, which then read as the share's).
                        for ((dev, at), id) in &self.known_folders {
                            if dev == name && *id == mount.id {
                                self.left_on_devices.insert(
                                    (dev.clone(), at.clone()),
                                    (mount.id.clone(), self.seen),
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    /// The known folders' part of [`History::note`] (`known_folders`, and
    /// the rules there): followed through the step's move on the disk of
    /// the device it is about, ended where no folder is left at their
    /// place or the device's history is gone, and begun where the synced
    /// tree comes to hold a mount's root at its place.
    fn note_known_folders(&mut self, event: &Event, before: &Snapshot, after: &Snapshot) {
        let mover = match event {
            Event::Person {
                side: Side::Device(device),
                applied: true,
                ..
            }
            | Event::Engine { device, .. } => Some(device.as_str()),
            _ => None,
        };
        if let Some(device) = mover
            && let (Some(b), Some(a)) = (before.devices.get(device), after.devices.get(device))
            && let crate::check::DiskChange::Moved { from, to } =
                crate::check::disk_change(&b.tree, &a.tree)
        {
            let (from, to) = (nfc_path(&from), nfc_path(&to));
            follow_move(&mut self.known_folders, device, &from, &to);
            follow_move(&mut self.synced_folders, device, &from, &to);
        }
        // A lost database forgets them (the lead's Q1), and so does a
        // replaced root its person confirmed: the new, empty root starts
        // with an empty synced tree (seed 11212).
        let forgets = match event {
            Event::Fault {
                device,
                fault: FaultOp::DbDeleted,
            } => Some(device),
            Event::Confirm { device }
                if before
                    .devices
                    .get(device)
                    .is_some_and(|d| d.root == RootState::Replaced) =>
            {
                Some(device)
            }
            _ => None,
        };
        if let Some(device) = forgets {
            // (And the rows its files stood for at their person's moves:
            // with no synced tree a file on the disk is nobody's entry,
            // and what its person does to it is no unsent edit of one;
            // seeds 7137, 15013.)
            for r in &mut self.renames {
                if r.device == *device {
                    r.rows.clear();
                }
            }
            self.known_folders.retain(|(d, _), _| d != device);
            self.synced_folders.retain(|(d, _), _| d != device);
            self.roots_missing.retain(|(d, _), _| d != device);
            self.removed_untold.retain(|(d, _)| d != device);
            self.removed_before_leaving.retain(|(d, _), _| d != device);
            // (And which folder a mount left behind there: a folder the
            // share took back on its return, still at its place, is after
            // a lost database judged by Q1 as any other; seed 35107. One
            // still listed `no_longer_shared` is noted again from its
            // listing, `note_departed_folders`.)
            self.departed_folders.retain(|(d, _)| d != device);
        }
        let on_disk = |(name, place): &(String, String)| {
            after
                .devices
                .get(name)
                .is_some_and(|d| d.root != RootState::Present || has_folder(&d.tree, place))
        };
        // Only the person's own act removes a mount's folder in this
        // sense: one an engine took away (seed 9157: Hearth took the
        // mount's top away) is not missing.
        let person = match event {
            Event::Person {
                side: Side::Device(device),
                applied: true,
                act: Act::Delete { .. } | Act::Retype { .. },
            } => Some(device.as_str()),
            _ => None,
        };
        self.note_roots_missing(person, after);
        // (A mount that left takes no folder with it: see `known_folders`.)
        // (Nor does a device that has not been told the mount left stop
        // knowing its folder: `told_mounts`.)
        let told = &self.told_mounts;
        self.known_folders.retain(|at, id| {
            on_disk(at)
                && (after.server.mount_by_id(id).is_some()
                    || told.get(&at.0).is_some_and(|m| m.contains(id)))
        });
        self.synced_folders.retain(|at, _| on_disk(at));
        // The run's first step also takes in what its start held.
        let first = self.seen == 1;
        for (name, d) in &after.devices {
            let was = before.devices.get(name);
            if d.root == RootState::Present
                && (first || was.is_none_or(|b| !std::sync::Arc::ptr_eq(&b.synced, &d.synced)))
            {
                for (row, kind) in &d.synced.entries {
                    let Some(id) = d.synced.id_at(row).filter(|_| kind.is_folder()) else {
                        continue;
                    };
                    let place = nfc_path(row);
                    let newly = first || was.is_none_or(|b| b.synced.id_at(row) != Some(id));
                    // (Not where the device already has the folder that
                    // row was made for, at another place and still on
                    // its disk: the row followed Hearth's move of the
                    // item and the folder did not, so a folder at the
                    // row's new path is another one. The simulator's
                    // seed 21031: the engine's rows of a mount follow
                    // Hearth's move of it while the person's folder
                    // holds the new place.)
                    let paired = self.synced_folders.iter().any(|((dev, at), held)| {
                        dev == name && *held == id && *at != place && has_folder(&d.tree, at)
                    });
                    if newly && !paired && has_folder(&d.tree, &place) {
                        self.synced_folders.insert((name.clone(), place), id);
                    }
                }
            }
            self.note_mount_roots_synced(name, d, was, first, after);
        }
    }

    /// For [`History::note_known_folders`]: the folders device `name`
    /// comes to know as mounts' at this step: where its synced tree newly
    /// holds a mount's root at the mount's place and its disk a folder
    /// there.
    fn note_mount_roots_synced(
        &mut self,
        name: &String,
        d: &DeviceView,
        was: Option<&DeviceView>,
        first: bool,
        after: &Snapshot,
    ) {
        for (place, mount) in &after.server.mounts {
            let root = after.server.tree.id_at(place);
            let holds = |synced: &PathTree| root.is_some() && synced.id_at(place) == root;
            let newly = !was.is_some_and(|b| holds(&b.synced)) || first;
            // (Nor is a folder at the mount's new place the mount's
            // while the folder the device knows as its is still on
            // the disk elsewhere: seed 21031.)
            let known_elsewhere = self.known_folders.iter().any(|((dev, at), id)| {
                dev == name && *id == mount.id && *at != nfc_path(place) && has_folder(&d.tree, at)
            });
            let here = nfc_path(place);
            if !place.is_empty()
                && holds(&d.synced)
                && newly
                && !known_elsewhere
                && d.root == RootState::Present
                && has_folder(&d.tree, &here)
            {
                self.known_folders
                    .insert((name.clone(), here), mount.id.clone());
                // The folder is the mount's again: a removal from before
                // an earlier leave no longer says it left none behind
                // (the eleventh review's finding 8, seed 54821: deleted,
                // left, back with its folder brought down, left again).
                self.removed_before_leaving
                    .remove(&(name.clone(), mount.id.clone()));
            }
        }
    }

    /// For [`History::note_known_folders`]: each folder known as a present
    /// mount's (`known_folders`) that the act of `person` (a delete or a
    /// change of kind) took off a present root's disk is missing from now
    /// on (`roots_missing`), dated by this step.
    fn note_roots_missing(&mut self, person: Option<&str>, after: &Snapshot) {
        for ((name, place), id) in &self.known_folders {
            let Some(d) = after.devices.get(name) else {
                continue;
            };
            let present = after.server.mount_by_id(id).is_some();
            let believed = self.told_mounts.get(name).is_some_and(|m| m.contains(id));
            if person == Some(name.as_str())
                && d.root == RootState::Present
                && !has_folder(&d.tree, place)
                && (present || believed)
            {
                self.roots_missing
                    .entry((name.clone(), id.clone()))
                    .or_insert(self.seen);
                if !present {
                    self.removed_untold.insert((name.clone(), id.clone()));
                }
            }
        }
    }

    /// The folders the devices know as mounts' at the run's start
    /// (`known_folders`): a mount's root synced at its place, its folder
    /// on the disk there. Taken in before the first step is judged (seed
    /// 1375: the person's first act deleted a mount's folder, and the
    /// removal went unseen while the start was taken in only after it).
    fn note_start_mount_folders(&mut self, start: &Snapshot) {
        for (name, d) in &start.devices {
            for (place, mount) in &start.server.mounts {
                let root = start.server.tree.id_at(place);
                if !place.is_empty()
                    && root.is_some()
                    && d.synced.id_at(place) == root
                    && d.root == RootState::Present
                    && has_folder(&d.tree, &nfc_path(place))
                {
                    self.known_folders
                        .insert((name.clone(), nfc_path(place)), mount.id.clone());
                }
            }
        }
    }

    /// The move an engine step made on the device's disk: a step whose
    /// one visible change ([`crate::check::disk_change`]) is the move of
    /// one item. Kept with the person's renames, so that the way back
    /// from an item's place reaches its rows across a move of a folder
    /// above it too (seed 16900: the person renamed a file Hearth had
    /// made a folder behind its back, and then its folder; the engine
    /// followed Hearth's rename of that folder, and the file, listed
    /// `no_trash`, was no longer found by its row). The rows are those of
    /// the synced row the moved item stood for before the step, at the
    /// first of its earlier places that the synced tree holds.
    fn note_engine_moves(&mut self, device: &str, before: &Snapshot, after: &Snapshot) {
        let (Some(b), Some(a)) = (before.devices.get(device), after.devices.get(device)) else {
            return;
        };
        let crate::check::DiskChange::Moved { from, to } =
            crate::check::disk_change(&b.tree, &a.tree)
        else {
            return;
        };
        let (from, to) = (nfc_path(&from), nfc_path(&to));
        let rows = self
            .earlier_places(device, &from)
            .iter()
            .find(|place| b.synced.entries.contains_key(*place))
            .map_or_default(|row| rows_at_or_below(&b.synced, row));
        self.renames.push(Rename {
            device: device.to_string(),
            from,
            to,
            rows,
            at: self.seen,
        });
    }

    /// Whether `device`'s person removed the folder at `place` (NFC), or
    /// one above it, after step `left`, and the folder there now is not
    /// that one moved back: a folder its person renamed away and back is
    /// the same folder (the lead, 2026-12-05, on the tenth review's note
    /// 12: where the volume tells a folder's identity it is not removed;
    /// a rename keeps the identity on every volume).
    fn removed_since(&self, device: &str, place: &str, left: usize) -> bool {
        let removed = self
            .person_removals
            .iter()
            .any(|(d, p, step)| d == device && is_within(place, p) && *step > left);
        removed
            && !self
                .earlier_places(device, place)
                .iter()
                .skip(1)
                .any(|p| p == place)
    }

    /// The places the device item now at `path` had on `device`'s disk:
    /// `path` itself (in NFC) first, then each earlier place, walking the
    /// person's renames and the engine's moves back from the latest. Every place returned is one
    /// this very item had at some moment of the run (an engine's own move
    /// between two renames may put the item's row at any of them, so a
    /// rule looks at all), never a place of another item.
    #[must_use]
    pub fn earlier_places(&self, device: &str, path: &str) -> Vec<String> {
        let mut at = nfc_path(path);
        let mut out = vec![at.clone()];
        // The step of the move last followed back: the item was at `at`
        // from the rename looked at to then.
        let mut since = usize::MAX;
        for r in self.renames.iter().rev() {
            if r.device != device || !is_within(&at, &r.to) {
                continue;
            }
            // By identity, not by path: where its person took the item at
            // `at` away between that rename and the later move (moved it
            // out, deleted it, changed its kind), the item there now is
            // another one, which came after (the tenth review's findings
            // 4 and 5: a home file moved through the share's folder and
            // out again lent its place to a new file made there). An
            // engine's own move makes no new item.
            let taken_away = self.person_removals.iter().any(|(d, p, step)| {
                d == device && *step > r.at && *step < since && is_within(&at, p)
            });
            if taken_away {
                break;
            }
            at = format!("{}{}", r.from, &at[r.to.len()..]);
            out.push(at.clone());
            since = r.at;
        }
        out
    }

    /// Whether `entry` is one the device made on Hearth, by a create of
    /// its own, out of the file now at `path`: the create came after the
    /// person's last act that gave that file its content, and the person
    /// did not since delete a file at `place`, where the device would
    /// hold the new entry (that would be the entry of a file the person
    /// made and deleted, not this file's upload). The one link, by the
    /// run and never by content, between a held file and the new entry
    /// its unsent edit went up as (the seventh review's finding 3).
    #[must_use]
    pub fn went_up_as(&self, device: &str, path: &str, entry: EntryId, place: &str) -> bool {
        // The file's content dates from the newest act at a place the
        // file had while it had it.
        let mut at = nfc_path(path);
        let mut until = usize::MAX;
        let mut since = 0;
        let wrote = |at: &str, from: usize, until: usize| {
            self.written
                .iter()
                .filter(|(d, p, t)| d == device && p == at && *t > from && *t < until)
                .map(|(_, _, t)| *t)
                .max()
        };
        for r in self.renames.iter().rev() {
            if r.device != device || !is_within(&at, &r.to) {
                continue;
            }
            if let Some(t) = wrote(&at, r.at, until) {
                since = t;
                break;
            }
            at = format!("{}{}", r.from, &at[r.to.len()..]);
            until = r.at;
        }
        if since == 0 {
            since = wrote(&at, 0, until).unwrap_or(0);
        }
        let place = nfc_path(place);
        self.uploads.iter().any(|(d, id, t)| {
            d == device
                && *id == entry
                && *t > since
                && !self
                    .remade
                    .iter()
                    .any(|(d, p, gone)| d == device && *p == place && gone > t)
        })
    }

    /// The synced rows the device item now at `path` stood for at each of
    /// its person's moves, as they were just before that move: (Hearth's
    /// entry, content). Walks the same way back as
    /// [`History::earlier_places`].
    #[must_use]
    pub fn rows_when_moved(&self, device: &str, path: &str) -> Vec<(EntryId, Hash)> {
        self.rows_and_places_when_moved(device, path)
            .into_iter()
            .map(|(_, id, hash)| (id, hash))
            .collect()
    }

    /// [`History::rows_when_moved`], each row with the place the item had
    /// on the disk just before that move (in NFC): where it was last
    /// synced as that entry.
    #[must_use]
    pub fn rows_and_places_when_moved(
        &self,
        device: &str,
        path: &str,
    ) -> Vec<(String, EntryId, Hash)> {
        let mut at = nfc_path(path);
        let mut out = Vec::new();
        // The item is followed only as far as it is the same item: the
        // file now at a path is not the one an earlier rename brought
        // there if that one was since moved on, deleted, or the file was
        // made there afterwards (the seventh review's finding 1: a new
        // file at a path a synced file once had inherited that file's
        // entry, and read as its unsent edit).
        let mut until = usize::MAX;
        for r in self.renames.iter().rev() {
            if r.device != device {
                continue;
            }
            if !is_within(&at, &r.to) {
                if is_within(&at, &r.from) {
                    break;
                }
                continue;
            }
            if self
                .remade
                .iter()
                .any(|(d, p, t)| d == device && *t > r.at && *t < until && is_within(&at, p))
            {
                break;
            }
            until = r.at;
            {
                let below = &at[r.to.len()..];
                let rel = below.strip_prefix('/').unwrap_or(below);
                let before = format!("{}{below}", r.from);
                out.extend(
                    r.rows
                        .iter()
                        .filter(|(row, _, _)| row == rel)
                        .map(|(_, id, hash)| (before.clone(), *id, hash.clone())),
                );
                at = before;
            }
        }
        out
    }

    /// Whether a mount at `path` (NFC) left at some point of the run.
    #[must_use]
    pub fn has_left(&self, path: &str) -> bool {
        self.left.contains_key(path)
    }

    /// Whether the folder at `path` (NFC) is a departed mount's (R6) on
    /// Hearth `server`: a mount left from there, and the mount Hearth has
    /// there now, if any, is not that one come back.
    #[must_use]
    pub fn departed_at(&self, path: &str, server: &ServerView) -> bool {
        self.left.get(path).is_some_and(|ids| {
            server
                .mounts
                .get(path)
                .is_none_or(|now| !ids.contains(&now.id))
        })
    }

    /// The mount (its identity) whose folder, left behind (R6), the
    /// device folder at `path` is, if any: at the place the mount left
    /// from (on Hearth, or where this device last synced its root), or
    /// moved there from that place by its person's renames, all made
    /// before the mount left (seed 22635: offline, the person renamed the
    /// mount's folder, and the share then left; the folder at its new name
    /// is the departed share's). A move after the departure ends R6's
    /// watch (the second review's finding 10): the folder is then the
    /// person's own.
    ///
    /// A folder under a name outside sync, now or at any place the walk
    /// back passes, is none (R16, R21: such a name is never listed, and a
    /// folder the person moved there left sync before the share left; seed
    /// 52979, the fourth review's finding 2): the walk stops there.
    ///
    /// A mount whose folder this device's person removed (the lead's
    /// `mount_root_missing`) before it left left none behind here: what
    /// the person made at its place is theirs (seed 7525). A folder it had
    /// left behind before the removal (it left, came back elsewhere, and
    /// the person then removed its new folder: the lead's Q3) stays R6's.
    #[must_use]
    pub fn departed_folder(
        &self,
        device: &str,
        path: &str,
        server: &ServerView,
        volume: Volume,
    ) -> Option<String> {
        self.departed_folder_by_place(device, path, server, volume)
            .filter(|(left, id)| {
                [&self.roots_missing, &self.removed_before_leaving]
                    .iter()
                    .filter_map(|m| m.get(&(device.to_string(), id.clone())))
                    .all(|missing| missing > left)
                    && !self
                        .removed_untold
                        .contains(&(device.to_string(), id.clone()))
            })
            .map(|(_, id)| id)
    }

    /// [`History::departed_folder`], by places alone, with the step at
    /// which the mount left.
    fn departed_folder_by_place(
        &self,
        device: &str,
        path: &str,
        server: &ServerView,
        volume: Volume,
    ) -> Option<(usize, String)> {
        // The step at which a mount left from `at` for this device, and
        // that mount, if its folder there is that mount's still: from the
        // place on Hearth, or from where the device's synced tree held its
        // root.
        // Hearth's place stands for the device's folder only where the
        // device synced the mount's root nowhere when it left (after a
        // lost database: the fourth review's K11): a device that did knows
        // its folder where it synced it, and a folder of the person's at
        // Hearth's place is theirs (seeds 2599, 2634: offline, the person
        // made `n1`, Hearth moved the mount onto it, and the mount left;
        // `n1` is the person's own and uploads into home).
        let synced_elsewhere = |step: usize, id: &str| {
            self.left_on_devices
                .iter()
                .any(|((d, _), (was, at))| d == device && was == id && *at == step)
        };
        let left_here = |at: &str| -> Option<(usize, String)> {
            let on_hearth = self
                .departed_at(at, server)
                .then(|| self.left_at.get(at).cloned())
                .flatten()
                .filter(|(step, id)| {
                    self.left_on_devices
                        .get(&(device.to_string(), at.to_string()))
                        .is_some_and(|(was, when)| was == id && when == step)
                        || !synced_elsewhere(*step, id)
                });
            let on_device = self
                .left_on_devices
                .get(&(device.to_string(), at.to_string()))
                .filter(|(id, _)| server.mounts.get(at).is_none_or(|now| now.id != *id))
                .map(|(id, step)| (*step, id.clone()));
            on_hearth.max(on_device)
        };
        let mut at = nfc_path(path);
        if folder_outside_sync(&at, volume) {
            return None;
        }
        if let Some(left) = left_here(&at) {
            // The folder at the place is the one left behind only while
            // its person has not removed that one since the mount left (a
            // removal before the device was told is `removed_untold`'s).
            return (!self.removed_since(device, &at, left.0)).then_some(left);
        }
        let mut latest = 0usize;
        for r in self.renames.iter().rev() {
            if r.device == device && is_within(&at, &r.to) {
                at = format!("{}{}", r.from, &at[r.to.len()..]);
                latest = latest.max(r.at);
                if folder_outside_sync(&at, volume) {
                    return None;
                }
                // (A place the folder was moved away from before the mount
                // left: the mount's return there takes back nothing of it;
                // the folder stays R6's where it is, as for a return at
                // another place, the lead's Q3; seed 36603: the person
                // moved the mount's folder, it left and came back.)
                let traced = || {
                    self.left_on_devices
                        .get(&(device.to_string(), at.clone()))
                        .map(|(id, step)| (*step, id.clone()))
                };
                // (Before the device was told of it, that is: `told_gone`.)
                if let Some((left, id)) = left_here(&at).or_else(traced) {
                    let told = self
                        .told_gone
                        .get(&(device.to_string(), id.clone()))
                        .copied()
                        .filter(|told| *told >= left)
                        .unwrap_or(left);
                    return (latest < told).then_some((left, id));
                }
            }
        }
        None
    }

    /// Whether the folder at `place` (NFC) on `device`'s disk is the one
    /// its synced row of entry `id` was made for (`synced_folders`).
    fn folder_stands_for(&self, device: &str, place: &str, id: EntryId) -> bool {
        self.synced_folders
            .get(&(device.to_string(), place.to_string()))
            == Some(&id)
    }

    /// Whether `device` has been told that mount `id` is gone: the last
    /// answer it received that carries its mounts did not have it
    /// (`told_mounts`).
    #[must_use]
    pub fn told_gone(&self, device: &str, id: &str) -> bool {
        self.told_mounts
            .get(device)
            .is_some_and(|mounts| !mounts.contains(id))
    }

    /// Whether `device`'s person removed the folder it knew as mount
    /// `id`'s root, and the removal still holds (`roots_missing`).
    #[must_use]
    pub fn root_missing(&self, device: &str, id: &str) -> bool {
        self.roots_missing
            .contains_key(&(device.to_string(), id.to_string()))
    }

    /// The places (NFC) on `device`'s disk of the folders the device knows
    /// as mount `id`'s root (`known_folders`).
    #[must_use]
    pub fn known_folders_of(&self, device: &str, id: &str) -> Vec<String> {
        self.known_folders
            .iter()
            .filter(|((d, _), m)| d == device && *m == id)
            .map(|((_, place), _)| place.clone())
            .collect()
    }

    /// Whether the folder at `place` (NFC) on `device`'s disk is one the
    /// device knows as mount `id`'s root (`known_folders`).
    fn knows_folder(&self, device: &str, place: &str, id: &str) -> bool {
        self.known_folders
            .get(&(device.to_string(), place.to_string()))
            .is_some_and(|known| known == id)
    }

    /// The denials' part of [`History::note`]: a path its disk denies,
    /// until the denial ends (`deny-end`).
    fn note_denials(&mut self, event: &Event, before: &Snapshot, after: &Snapshot) {
        match event {
            Event::Fault {
                device,
                fault: FaultOp::Deny(path),
            } => {
                let key = (device.clone(), nfc_path(path));
                self.denials_ended.remove(&key);
                self.denied.insert(key);
            }
            Event::Fault {
                device,
                fault: FaultOp::DenyEnd(path),
            } => {
                let key = (device.clone(), nfc_path(path));
                if self.denied.remove(&key) {
                    self.denials_ended.insert(key, after.time);
                }
            }
            // The device reads at the path again: it sends what is there,
            // or its engine changes the disk there.
            Event::Engine { device, action } => {
                let uploaded = match action {
                    crate::trace::EngineAction::Request(crate::trace::Request {
                        kind: RequestKind::Upload { path, .. },
                        ..
                    }) => Some(nfc_path(path)),
                    _ => None,
                };
                let (b, a) = (before.devices.get(device), after.devices.get(device));
                let changed_within = |place: &str| {
                    let within = |t: &PathTree| -> Vec<(String, Option<String>)> {
                        t.entries
                            .iter()
                            .filter(|(q, _)| is_within(&nfc_path(q), place))
                            .map(|(q, k)| (nfc_path(q), k.hash().cloned()))
                            .collect()
                    };
                    b.zip(a)
                        .is_some_and(|(b, a)| within(&b.tree) != within(&a.tree))
                };
                self.denials_ended.retain(|(d, place), _| {
                    d != device
                        || !(uploaded.as_deref().is_some_and(|u| is_within(u, place))
                            || changed_within(place))
                });
            }
            _ => {}
        }
    }

    /// The refusals' part of [`History::note`]: what each device was last
    /// told by Hearth about each path it sent, and for which mounts it
    /// was told the quota is used up; and when (`time`, the step's) it
    /// last tried each path and each mount's room.
    fn note_refusals(&mut self, event: &Event, before: &Snapshot, time: i64) {
        let Event::Engine {
            device,
            action: crate::trace::EngineAction::Request(r),
        } = event
        else {
            return;
        };
        let path = match &r.kind {
            RequestKind::Upload { path, .. } => path,
            RequestKind::Write(w) => &w.path,
            _ => return,
        };
        let key = (device.clone(), nfc_path(path));
        let mount = || {
            (
                device.clone(),
                before
                    .server
                    .mount_of(&key.1)
                    .map_or_default(|(m, _)| m.clone()),
            )
        };
        // Whether the request carries bytes that count against the
        // owner's room: an upload, a create or a replace (a delete, a
        // move or a new folder says nothing of the quota).
        let takes_room = match &r.kind {
            RequestKind::Upload { .. } => true,
            RequestKind::Write(w) => matches!(
                w.op,
                crate::trace::WriteOp::CreateFile | crate::trace::WriteOp::Replace
            ),
            _ => false,
        };
        // The places a refusal for rights stands at: a move's source and
        // its target, any other write's path.
        let places: Vec<String> = match &r.kind {
            RequestKind::Write(w) => match &w.op {
                crate::trace::WriteOp::Move(to) => vec![key.1.clone(), nfc_path(to)],
                _ => vec![key.1.clone()],
            },
            _ => vec![key.1.clone()],
        };
        // When the item, and the owner's room, were last tried (R46's
        // slow retry). A request whose answer never came is no try that
        // Hearth answered.
        if !matches!(r.outcome, crate::trace::Outcome::Failed) {
            for place in &places {
                self.requested.insert((device.clone(), place.clone()), time);
            }
            if takes_room
                || matches!(&r.outcome, crate::trace::Outcome::Refused(_, code) if code == "quota")
            {
                self.room_tried.insert(mount(), time);
            }
        }
        match &r.outcome {
            crate::trace::Outcome::Refused(403, code)
                if code == "no_permission"
                    && self.held_rights_allow(device, &r.kind, &before.server) =>
            {
                for place in &places {
                    let key = (device.clone(), place.clone());
                    let state = match self.rights_refusals.get(&key) {
                        Some((_, RightsRefusal::Confirmed | RightsRefusal::Again)) => {
                            RightsRefusal::Again
                        }
                        _ => RightsRefusal::Unread,
                    };
                    self.rights_refusals.insert(key, (r.kind.clone(), state));
                }
            }
            // The write sent again (or another write there) and answered:
            // carried out, its answer lost, or refused with another code
            // (412, 409, 507, or a 403 against rights the device does not
            // hold). The device did send again; the new answer is judged
            // by its own rule (the lead, 2026-12-05). Only a request whose
            // answer never came ends nothing.
            crate::trace::Outcome::Done
            | crate::trace::Outcome::AnswerLost
            | crate::trace::Outcome::Refused(..) => {
                for place in &places {
                    self.rights_refusals
                        .remove(&(device.clone(), place.clone()));
                }
            }
            crate::trace::Outcome::Failed => {}
        }
        match &r.outcome {
            crate::trace::Outcome::Refused(_, code) => {
                if code == "quota" {
                    self.quota_told.insert(mount());
                }
                self.last_refusal.insert(key, code.clone());
            }
            crate::trace::Outcome::Done | crate::trace::Outcome::AnswerLost => {
                if takes_room {
                    self.quota_told.remove(&mount());
                }
                self.last_refusal.remove(&key);
            }
            crate::trace::Outcome::Failed => {}
        }
    }

    /// The lead's ruling on the simulator's seeds 21301 and 21545: "a
    /// listing for a refusal of Hearth's is true when it is the last such
    /// refusal the device received for that item, until its retry; Hearth
    /// changing its reason meanwhile does not make it untrue", and "a 507
    /// names the owner, and the owner's other uploads wait: a quota
    /// listing on another upload of the SAME owner is true from the
    /// moment the device received a 507 for that owner ... until its
    /// retry is due" (an upload of the device in that mount carried out
    /// since ends it, `quota_told`). Whether `device`
    /// was so told `code` for Hearth's path `path` (NFC). (A trace names
    /// no owner: the mount stands for it, which is never more than the
    /// owner's.)
    fn told_refused(&self, device: &str, path: &str, code: &str, server: &ServerView) -> bool {
        self.last_refusal
            .get(&(device.to_string(), path.to_string()))
            .is_some_and(|c| c == code)
            || (code == "quota"
                && self.quota_told.contains(&(
                    device.to_string(),
                    server.mount_of(path).map_or_default(|(m, _)| m.clone()),
                )))
    }

    /// R46 with the lead's ruling on seeds 21301 and 21545 ("until its
    /// retry is due"): for a `refused:quota` listing of `device` at
    /// Hearth's path `path` (NFC) that rests on a 507 the device received
    /// (Hearth refuses nothing there now, [`History::told_refused`]), the
    /// time the item itself or the owner's room was last tried; `None`
    /// where the listing does not rest on such a 507. The slow timer
    /// retries once a period, so past a period from that time the retry
    /// was due and did not come (the ninth review's finding 6).
    #[must_use]
    pub fn quota_listing_tried_at(
        &self,
        device: &str,
        path: &str,
        server: &ServerView,
    ) -> Option<i64> {
        if self.refuses(path, "quota") || !self.told_refused(device, path, "quota", server) {
            return None;
        }
        let mount = (
            device.to_string(),
            server.mount_of(path).map_or_default(|(m, _)| m.clone()),
        );
        let item = self.requested.get(&(device.to_string(), path.to_string()));
        item.max(self.room_tried.get(&mount)).copied()
    }

    /// The mounts (by identity) whose rights, as Hearth has them
    /// (`server`), differ from those `device` holds by its last mounts
    /// answer, or that it holds none for: a change of a share's rights
    /// reaches a device only by a mounts answer (R46 and the lead's 403
    /// ruling), so what it does there meanwhile may rest on rights Hearth
    /// no longer has.
    #[must_use]
    pub fn rights_held_otherwise(&self, device: &str, server: &ServerView) -> BTreeSet<String> {
        server
            .mounts
            .values()
            .filter(|m| self.held_rights.get(&(device.to_string(), m.id.clone())) != Some(&m.perms))
            .map(|m| m.id.clone())
            .collect()
    }

    /// Each write of `device` refused 403 `no_permission` against the
    /// rights it held that is still owed: `Unread` (the mounts are owed a
    /// read) or `Confirmed` (the write is owed again), with its place
    /// (NFC) and the request refused. (A move's refusal stands at its
    /// source and at its target.)
    #[must_use]
    pub fn rights_refusals_owed(&self, device: &str) -> Vec<(String, RightsRefusal, RequestKind)> {
        self.rights_refusals
            .iter()
            .filter(|((d, _), (_, state))| d == device && *state != RightsRefusal::Again)
            .map(|((_, place), (kind, state))| (place.clone(), *state, kind.clone()))
            .collect()
    }

    /// Whether the rights `device` holds allow the request `kind` as
    /// Hearth was (`server`): what a write needs (sync-api 5.2: to replace
    /// content, update; to make a file or folder, create; to delete,
    /// delete; to move, delete at the source and create at the target),
    /// each bit in the rights held for the mount of its place. A mount
    /// the device holds no rights for (it was never told of it) allows
    /// nothing.
    fn held_rights_allow(&self, device: &str, kind: &RequestKind, server: &ServerView) -> bool {
        let holds = |path: &str, bit: u8| {
            server.mount_of(&nfc_path(path)).is_some_and(|(_, m)| {
                self.held_rights
                    .get(&(device.to_string(), m.id.clone()))
                    .is_some_and(|held| held & bit != 0)
            })
        };
        match kind {
            RequestKind::Upload { path, entry, .. } => holds(
                path,
                if entry.is_some() {
                    perms::UPDATE
                } else {
                    perms::CREATE
                },
            ),
            RequestKind::Write(w) => match &w.op {
                crate::trace::WriteOp::Replace => holds(&w.path, perms::UPDATE),
                crate::trace::WriteOp::CreateFile | crate::trace::WriteOp::Mkdir => {
                    holds(&w.path, perms::CREATE)
                }
                crate::trace::WriteOp::DeleteFile | crate::trace::WriteOp::DeleteFolder => {
                    holds(&w.path, perms::DELETE)
                }
                crate::trace::WriteOp::Move(to) => {
                    holds(&w.path, perms::DELETE) && holds(to, perms::CREATE)
                }
            },
            _ => false,
        }
    }

    /// Whether Hearth refused `device`'s write at Hearth's path `path`
    /// (NFC) 403 `no_permission` against the rights the device held, and
    /// the device has received no mounts answer since.
    #[must_use]
    pub fn refused_against_held_rights_unread(&self, device: &str, path: &str) -> bool {
        self.rights_refusal(device, path) == Some(RightsRefusal::Unread)
    }

    /// Where `device`'s write at Hearth's path `path` (NFC), refused 403
    /// `no_permission` against the rights it held, stands, if there is one.
    #[must_use]
    pub fn rights_refusal(&self, device: &str, path: &str) -> Option<RightsRefusal> {
        self.rights_refusals
            .get(&(device.to_string(), path.to_string()))
            .map(|(_, state)| *state)
    }

    /// Whether Hearth refuses writes at `path` (NFC) with `code`.
    fn refuses(&self, path: &str, code: &str) -> bool {
        self.refused
            .iter()
            .any(|(p, c)| c == code && is_within(path, p))
    }

    /// Whether Hearth refuses writes to the folder at `path` (NFC) with
    /// `code`: as [`History::refuses`], or, for `locked`, a lock anywhere
    /// below it (sync-api 9.5 and 9.7: 423 `locked` is "the entry, the
    /// occupant, or for a folder anything below it"; the simulator's quick
    /// seed 20055: a folder's move refused for a locked file in it).
    fn refuses_folder(&self, path: &str, code: &str) -> bool {
        self.refuses(path, code)
            || (code == "locked"
                && self
                    .refused
                    .iter()
                    .any(|(p, c)| c == code && is_within(p, path)))
    }

    /// Whether the disk of `device` reports the file at `path` (NFC) in
    /// use by another program (3.10): nothing is read from it or put into
    /// it while it does, however often the engine has tried.
    #[must_use]
    pub fn is_in_use(&self, device: &str, path: &str) -> bool {
        self.in_use
            .contains_key(&(device.to_string(), path.to_string()))
    }

    /// Whether `device`'s disk reports the file at `path` (NFC) in use, and
    /// the engine was refused at it for that twice since (3.10: "listed
    /// 'in use' after two failures in a row for that reason"; before that
    /// it is retried like a transient error, and a listing is untrue).
    fn listed_in_use(&self, device: &str, path: &str) -> bool {
        self.in_use
            .get(&(device.to_string(), path.to_string()))
            .is_some_and(|(n, ..)| *n >= 2)
    }

    /// Whether a file at or below `folder` (NFC) on `device`'s disk is in
    /// use and was refused for it twice ([`History::listed_in_use`]).
    fn in_use_within(&self, device: &str, folder: &str) -> bool {
        self.in_use
            .iter()
            .any(|((d, file), (n, ..))| d == device && is_within(file, folder) && *n >= 2)
    }

    /// The paths (NFC) `device`'s disk denies, or denied until lately.
    fn denied_on(&self, device: &str) -> impl Iterator<Item = &str> {
        let now = self.denied.iter();
        now.chain(self.denials_ended.keys())
            .filter(move |(d, _)| d == device)
            .map(|(_, p)| p.as_str())
    }

    /// Whether `device`'s disk denies access at `path` (NFC), or did until
    /// a `deny-end` the device has not yet read past (`denials_ended`).
    fn denies(&self, device: &str, path: &str) -> bool {
        self.denied
            .iter()
            .any(|(d, p)| d == device && is_within(path, p))
            || self.denial_ended_at(device, path).is_some()
    }

    /// For a `denied` listing of `device` at `path` (NFC) that is true
    /// only by a denial that has ended and that the device has not read
    /// past: the time of the end. The slow timer retries such an item
    /// within a period (R46), so past a period the read was due.
    #[must_use]
    pub fn denial_ended_at(&self, device: &str, path: &str) -> Option<i64> {
        if self
            .denied
            .iter()
            .any(|(d, p)| d == device && is_within(path, p))
        {
            return None;
        }
        self.denials_ended
            .iter()
            .filter(|((d, p), _)| d == device && is_within(path, p))
            .map(|(_, t)| *t)
            .max()
    }
}

/// Whether `disk` has a file at `path` (NFC): what a fault "in use" can
/// be about (sync.md 3.10).
#[must_use]
pub fn has_file(disk: &PathTree, path: &str) -> bool {
    disk.entries
        .iter()
        .any(|(p, k)| nfc_path(p) == path && !k.is_folder())
}

/// The path, as `disk` spells it, of the file a fault `in-use <path>`
/// names: the fault's own spelling where the disk has a file so spelled,
/// else the file its NFC path names; none where the disk has no file
/// there (the fault does nothing). One NFC path may stand for two names a
/// volume holds apart (NTFS: `\u{c5}` and `\u{212b}`), and the use is of
/// one file (seed 59779).
#[must_use]
pub fn file_in_use_spelled(disk: &PathTree, path: &str) -> Option<String> {
    let file = |q: &str| disk.get(q).is_some_and(|k| !k.is_folder());
    if file(path) {
        return Some(path.to_string());
    }
    let want = nfc_path(path);
    disk.entries
        .keys()
        .find(|q| nfc_path(q) == want && file(q))
        .cloned()
}

/// Moves every place of `device` at or below `from` to the same place
/// below `to`: a move on that disk takes the folders in it along.
fn follow_move<V>(
    places: &mut std::collections::BTreeMap<(String, String), V>,
    device: &str,
    from: &str,
    to: &str,
) {
    *places = std::mem::take(places)
        .into_iter()
        .map(|((d, place), v)| {
            if d == device && is_within(&place, from) {
                let moved = format!("{to}{}", &place[from.len()..]);
                ((d, moved), v)
            } else {
                ((d, place), v)
            }
        })
        .collect();
}

/// Whether a folder's place `path` is outside sync for a device with
/// `volume` (`check::outside_sync` for a path all of whose names are
/// folders': a place a folder had, read without the tree it had then).
fn folder_outside_sync(path: &str, volume: Volume) -> bool {
    path.split('/').enumerate().any(|(i, name)| {
        crate::name::is_ignored(name, i == 0, true)
            || crate::name::is_engine_name(name, i == 0, volume)
    })
}

/// Whether `disk` has a folder at `path` (NFC).
fn has_folder(disk: &PathTree, path: &str) -> bool {
    disk.entries
        .iter()
        .any(|(p, k)| nfc_path(p) == path && k.is_folder())
}

/// The listings of one device at one moment, read once.
#[derive(Debug, Clone)]
pub struct Listings<'a> {
    /// Listings of device items: path as on disk, reason.
    device: Vec<(&'a str, Reason<'a>)>,
    /// Listings of Hearth items: Hearth path, reason.
    hearth: Vec<(&'a str, Reason<'a>)>,
    /// Items under two paths: (device path, Hearth path), from the
    /// pointers of either side.
    pairs: Vec<(&'a str, &'a str)>,
}

impl<'a> Listings<'a> {
    /// Reads the listings of `d`.
    #[must_use]
    pub fn of(d: &'a DeviceView) -> Self {
        let mut out = Listings {
            device: Vec::new(),
            hearth: Vec::new(),
            pairs: Vec::new(),
        };
        for (at, code) in &d.listed {
            let reason = Reason::parse(code);
            match at {
                ListedAt::Device(path) => {
                    if let Reason::OtherName(hearth) = reason {
                        out.pairs.push((path, hearth));
                    }
                    out.device.push((path, reason));
                }
                ListedAt::Hearth(path) => {
                    if let Reason::OtherName(device) = reason {
                        out.pairs.push((device, path));
                    }
                    out.hearth.push((path, reason));
                }
                // A recovered content has no path and explains no
                // difference between the trees.
                ListedAt::Recovered(_) => {}
            }
        }
        out
    }

    /// The device folders listed once for everything in them, with what
    /// the person moved in waiting there: refused `e2ee_required`
    /// (contract (p), R-E2EE-MOVE), left by a share (R6), or the person's
    /// own at a mount's place (`mount_place_taken`; the lead's ruling on
    /// seed 5539: read as R-E2EE-MOVE).
    pub fn folders_held_whole(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.device
            .iter()
            .filter(|(_, r)| {
                matches!(
                    r,
                    Reason::E2eeRequired | Reason::NoLongerShared | Reason::MountPlaceTaken
                )
            })
            .map(|(path, _)| *path)
    }

    /// Whether the device item at `path` lies inside a folder listed
    /// once for everything in it ([`Listings::folders_held_whole`]), not
    /// being that folder.
    #[must_use]
    pub fn inside_folder_held_whole(&self, path: &str) -> bool {
        let path = nfc_path(path);
        self.folders_held_whole().any(|folder| {
            let folder = nfc_path(folder);
            path != folder && is_within(&path, &folder)
        })
    }

    /// Whether the device item at `path` lies inside a folder listed once
    /// for everything in it, each such folder around it being the
    /// person's own at a mount's place (`mount_place_taken`): there, and
    /// only there, a file may carry a listing of its own, the
    /// `read_only_edit` of an unsent edit the rights refuse (the lead's
    /// ruling of 2026-12-04, point 3: "listed itself ... never an unlisted
    /// wait behind a hold's listing").
    #[must_use]
    pub fn inside_place_folders_only(&self, path: &str) -> bool {
        let path = nfc_path(path);
        let mut around = self
            .device
            .iter()
            .filter(|(folder, r)| {
                matches!(
                    r,
                    Reason::E2eeRequired | Reason::NoLongerShared | Reason::MountPlaceTaken
                ) && {
                    let folder = nfc_path(folder);
                    path != folder && is_within(&path, &folder)
                }
            })
            .map(|(_, r)| *r)
            .peekable();
        around.peek().is_some() && around.all(|r| r == Reason::MountPlaceTaken)
    }

    /// Whether the device item at `path` is behind a hold of a mount:
    /// inside the person's folder at a mount's place (listed
    /// `mount_place_taken` on the device), or standing, through a pair or
    /// by its own path, for a place inside a mount that waits for one
    /// (listed `mount_place_taken` on Hearth's side).
    #[must_use]
    pub fn behind_a_mount_hold(&self, path: &str) -> bool {
        let here = nfc_path(path);
        let hearth = self.to_hearth(path);
        self.device.iter().any(|(folder, r)| {
            *r == Reason::MountPlaceTaken && {
                let folder = nfc_path(folder);
                here != folder && is_within(&here, &folder)
            }
        }) || self.in_waiting_mount(&hearth)
    }

    /// Whether Hearth's path `hearth` lies at or inside a mount this
    /// device lists as waiting for a place (`mount_place_taken` on
    /// Hearth's side).
    #[must_use]
    pub fn in_waiting_mount(&self, hearth: &str) -> bool {
        self.hearth.iter().any(|(mount, r)| {
            *r == Reason::MountPlaceTaken
                && is_within(hearth, mount)
                && !self.synced_at_old_place(mount)
        })
    }

    /// The lead's ruling of 2026-12-04 on seed 21045, case (b): whether
    /// the mount at Hearth's path `mount` is one this device goes on
    /// syncing in its folder at its old place (a device item listed
    /// `other_name:<mount>`): "its content syncs both ways by identity
    /// through that pair". Such a mount holds nothing back.
    #[must_use]
    pub fn synced_at_old_place(&self, mount: &str) -> bool {
        self.device
            .iter()
            .any(|(_, r)| matches!(r, Reason::OtherName(place) if *place == mount))
    }

    /// Whether Hearth's path `hearth` is the root of a mount this device
    /// lists as waiting for a place.
    #[must_use]
    pub fn is_waiting_mount(&self, hearth: &str) -> bool {
        self.hearth.iter().any(|(mount, r)| {
            *r == Reason::MountPlaceTaken && *mount == hearth && !self.synced_at_old_place(mount)
        })
    }

    /// Whether the device item at `path` is kept back for a reason of its
    /// own, listed on it or on a folder above it, that is no hold of a
    /// mount: a denied path, a file in use, a name or path Hearth refuses,
    /// a missing right, a missing trash.
    #[must_use]
    pub fn kept_back_for_itself(&self, path: &str) -> bool {
        self.device.iter().any(|(listed, r)| {
            is_within(path, listed)
                && matches!(
                    r,
                    Reason::NameRefused(_)
                        | Reason::ReadOnlyEdit
                        | Reason::ReadOnlyCreate
                        | Reason::ReadOnlyMove
                        | Reason::Denied
                        | Reason::InUse
                        | Reason::Refused(_)
                        | Reason::NoTrash
                )
        })
    }

    /// The device items listed `no_trash` (sync.md 3.7, R52).
    pub fn no_trash_on_device(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.device
            .iter()
            .filter(|(_, r)| matches!(r, Reason::NoTrash))
            .map(|(path, _)| *path)
    }

    /// The Hearth path a device path stands for: through the pair that
    /// covers it (an item kept here under another name carries everything
    /// below it along, R10), else the same path in NFC (I8).
    #[must_use]
    pub fn to_hearth(&self, device_path: &str) -> String {
        let pair = self
            .pairs
            .iter()
            .filter(|(device, _)| is_within(device_path, device))
            .max_by_key(|(device, _)| device.len());
        match pair {
            Some((device, hearth)) => {
                format!("{hearth}{}", nfc_path(&device_path[device.len()..]))
            }
            None => nfc_path(device_path),
        }
    }

    /// The place on the device a Hearth path lands at: through the pair
    /// of a folder above it, which the device holds under another path,
    /// else the same path. The item's own pair is left out: it says where
    /// the device keeps the item now, not where Hearth's place is.
    #[must_use]
    pub fn to_device(&self, hearth_path: &str) -> String {
        let pair = self
            .pairs
            .iter()
            .filter(|(_, hearth)| *hearth != hearth_path && is_within(hearth_path, hearth))
            .max_by_key(|(_, hearth)| hearth.len());
        match pair {
            Some((device, hearth)) => format!("{device}{}", &hearth_path[hearth.len()..]),
            None => hearth_path.to_string(),
        }
    }

    /// Whether the device item at `device` stays as it is for a reason
    /// of its own: its own listing says so, or it lies in a folder the
    /// device keeps because Hearth refuses that folder's name (a synced
    /// item the person moved into such a folder keeps Hearth's entry as
    /// it is, as for a rename to a refused name: the review's finding 19,
    /// contract-questions M21).
    fn device_end_kept(&self, device: &str) -> bool {
        // A folder above the device's end that stays local keeps it, as
        // the truth rule of `other_name` reads it (seed 8010: the person
        // edited the file after moving it into a folder refused
        // `e2ee_required`, and Hearth's end, with the old content, is the
        // pair's other end all the same).
        self.device.iter().any(|(d, r)| {
            (*d == device && r.explains_device_item())
                || (*d != device && is_within(device, d) && r.keeps_folder_local())
        })
    }

    /// Whether the device folder at `folder` holds, below it, the device
    /// end of a pair whose Hearth end waits inside an item Hearth's side
    /// lists once for all it holds (a mount waiting for the person's
    /// folder at its place, `mount_place_taken`; or `e2ee_required`,
    /// `no_longer_shared`): an item another hand moved into such an
    /// item, which waits where the device has it (seeds 21272, 23873),
    /// and so holds the folder around it (the lead's principle on seed
    /// 29999: the one listing covers what is held because of such moves;
    /// seed 27120).
    #[must_use]
    pub fn holds_a_move_into_a_held_item(&self, folder: &str) -> bool {
        let folder = nfc_path(folder);
        self.pairs.iter().any(|(device, hearth)| {
            let device = nfc_path(device);
            device != folder
                && is_within(&device, &folder)
                && self.hearth.iter().any(|(held, reason)| {
                    matches!(
                        reason,
                        Reason::MountPlaceTaken | Reason::E2eeRequired | Reason::NoLongerShared
                    ) && is_within(hearth, held)
                })
        })
    }

    /// Whether the device item at `listed` is one end of a pair.
    pub(crate) fn device_end_of_pair(&self, listed: &str) -> bool {
        self.pairs.iter().any(|(device, _)| *device == listed)
    }

    /// Whether the Hearth item at `listed` is one end of a pair: the
    /// device holds it under another path.
    #[must_use]
    pub fn hearth_end_of_pair(&self, listed: &str) -> bool {
        self.pairs.iter().any(|(_, hearth)| *hearth == listed)
    }

    /// Whether a listing explains that the device item at `path` is not
    /// on Hearth as it is here.
    ///
    /// A device item's own reason covers it and, for a folder, what is in
    /// it (a new folder that stays local stays with its contents), with
    /// two exceptions: a folder kept for ignored files is covered alone
    /// (3.14: "holding just them"), and so is an item that is one end of
    /// a pair, because what is below it goes on syncing by identity
    /// (R10). A reason that blocks both sides covers the device's items
    /// from Hearth's side too.
    #[must_use]
    pub fn explains_device(&self, path: &str) -> bool {
        let own = self.device.iter().any(|(listed, reason)| {
            reason.explains_device_item()
                // An item that waits under the name its person gave it,
                // which another item holds on Hearth, while Hearth keeps
                // it at its old one (`name_clash` at the device's end of a
                // pair): only the name stays behind, and its content is
                // compared through the pair (seed 3861).
                && !(*reason == Reason::NameClash && self.device_end_of_pair(listed))
                && if reason.folder_alone()
                    || (!reason.blocks_both_sides() && self.device_end_of_pair(listed))
                {
                    path == *listed
                } else {
                    is_within(path, listed)
                }
        });
        own || {
            let hearth = self.to_hearth(path);
            self.hearth.iter().any(|(listed, reason)| {
                reason.blocks_both_sides()
                    && if self.holds_the_place_alone(listed, *reason) {
                        hearth == *listed
                    } else {
                        is_within(&hearth, listed)
                    }
            })
        }
    }

    /// The device's folders it lists kept for the ignored files in them
    /// (3.14), each as the disk spells its path.
    pub fn kept_for_ignored(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.device
            .iter()
            .filter(|(_, r)| *r == Reason::KeptForIgnored)
            .map(|(path, _)| *path)
    }

    /// The lead's ruling of 2026-12-04 on seed 21045, case (b): whether
    /// the listing `reason` of Hearth's item at `listed` is that of a
    /// mount this device goes on syncing in its folder at its old place
    /// ([`Listings::synced_at_old_place`]). It then says of the mount's
    /// root alone that it is not where Hearth has it; what is in the
    /// mount "syncs both ways by identity through that pair", and no
    /// listing of the place excuses a difference there (a device that
    /// freezes such a share is found by I8).
    fn holds_the_place_alone(&self, listed: &str, reason: Reason<'_>) -> bool {
        reason == Reason::MountPlaceTaken && self.synced_at_old_place(listed)
    }

    /// Whether a listing explains that the Hearth item at `path` is not
    /// on the device as it is there: its own reason (covering what is in
    /// it unless it is one end of a pair, as for device items), a pointer
    /// whose device end carries a reason, or a reason on the device's
    /// side that blocks both sides.
    #[must_use]
    pub fn explains_hearth(&self, path: &str) -> bool {
        let own = self.hearth.iter().any(|(listed, reason)| match reason {
            Reason::OtherName(device) => path == *listed && self.device_end_kept(device),
            reason if reason.explains_hearth_item() => {
                if reason.folder_alone()
                    || self.holds_the_place_alone(listed, *reason)
                    || (!reason.blocks_both_sides() && self.hearth_end_of_pair(listed))
                {
                    path == *listed
                } else {
                    is_within(path, listed)
                }
            }
            _ => false,
        });
        // (The person's folder at the place of a mount synced at its old
        // place is no part of the mount: its listing explains nothing of
        // what Hearth has there.)
        own || self.device.iter().any(|(listed, reason)| {
            let stands_for = self.to_hearth(listed);
            reason.blocks_both_sides()
                && is_within(path, &stands_for)
                && !self.holds_the_place_alone(&stands_for, *reason)
        })
    }

    /// Whether the Hearth item at `path` is one this device lists as not
    /// synced here and kept on Hearth: a name it cannot hold, or the
    /// second of a name clash, the item itself or a folder above it
    /// (3.17, R21 part 3 names these; what is outside sync is told by
    /// its name, not by a listing). An item the device holds under
    /// another name is not one: it syncs (R10).
    #[must_use]
    pub fn kept_on_hearth(&self, path: &str) -> bool {
        self.hearth.iter().any(|(listed, reason)| {
            matches!(reason, Reason::DeviceRefused(_) | Reason::NameClash)
                && is_within(path, listed)
                && !self.hearth_end_of_pair(listed)
        })
    }

    /// The reason listed for the Hearth item at exactly `path`, if any.
    #[must_use]
    pub fn hearth_reason(&self, path: &str) -> Option<Reason<'a>> {
        self.hearth
            .iter()
            .find(|(listed, _)| *listed == path)
            .map(|(_, reason)| *reason)
    }

    /// The reason of the device item listed at exactly `path`, if any.
    #[must_use]
    pub fn device_reason(&self, path: &str) -> Option<Reason<'a>> {
        self.device
            .iter()
            .find(|(listed, _)| *listed == path)
            .map(|(_, reason)| *reason)
    }

    /// Whether the device item at exactly `listed` is covered alone (see
    /// [`Listings::explains_device`]) rather than with what is in it.
    #[must_use]
    pub fn covers_alone(&self, listed: &str, reason: Reason<'_>) -> bool {
        reason.folder_alone()
            || matches!(reason, Reason::OtherName(_))
            || (!reason.blocks_both_sides() && self.device_end_of_pair(listed))
    }
}

/// Everything a listing's truth is judged against.
#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    /// The device's name in the scenario.
    pub device_name: &'a str,
    /// Its volume.
    pub volume: Volume,
    /// Its view at the moment judged.
    pub device: &'a DeviceView,
    /// Hearth at that moment.
    pub server: &'a ServerView,
    /// What happened in the run so far.
    pub history: &'a History,
}

/// Whether the listing of `at` with `code` is true (I10: "listed with
/// the reason"): a code the documents give, on the side it belongs to,
/// about an item that is there, for a cause that holds.
#[must_use]
pub fn is_true(at: &ListedAt, code: &str, facts: &Facts<'_>) -> bool {
    let reason = Reason::parse(code);
    if reason == Reason::Transient {
        return true;
    }
    let all = Listings::of(facts.device);
    match at {
        // A folder listed `e2ee_required` (contract (p)) or
        // `no_longer_shared` (R6) is "listed once, as the folder": the
        // items inside it are held by that one listing and are NOT listed
        // separately (the lead), whatever reason of their own they would
        // have, a name Hearth refuses among them (the fourth review's
        // finding 4, probes D and E3).
        // (But for the person's folder at a mount's place and, in it, a
        // file's `read_only_edit` or `in_use`: the lead's ruling of
        // 2026-12-04, points 3 and 6, "listed itself".)
        ListedAt::Device(path)
            if all.inside_folder_held_whole(path)
                && !(matches!(reason, Reason::ReadOnlyEdit | Reason::InUse)
                    && all.inside_place_folders_only(path)) =>
        {
            false
        }
        ListedAt::Device(path) => device_listing_is_true(path, reason, &all, facts),
        ListedAt::Hearth(path) => hearth_listing_is_true(path, reason, &all, facts),
        // R24 (e): the double fault, a crash inside the swap's window
        // and the database lost before recovery; the content is in
        // `.hearthsync/recovered/` (R17, R52).
        ListedAt::Recovered(hash) => {
            // After a lost database the engine cannot tell its own
            // download stub from a person's file: any non-empty orphan of
            // its temporary place is kept and listed, saved content or not
            // (the lead's ruling MQ9). Never without a lost database, but
            // for the old folder of a share that is back, set aside whole
            // (the owner's ruling of 2026-12-30, E144): a mount must have
            // left. Which contents may go there with it, the world's
            // judge says exactly (`set_aside_with_a_left_folder`).
            reason == Reason::Recovered
                && facts.device.recovered.contains(hash)
                && (facts.history.lost_database.contains(facts.device_name)
                    || !facts.history.left.is_empty())
        }
    }
}

/// The truth of a device item's listing.
// One arm per reason code, each its rule's sentence beside it: a reader
// checks a code against docs/model-needs.md in one place.
#[allow(clippy::too_many_lines)]
fn device_listing_is_true(
    path: &str,
    reason: Reason<'_>,
    all: &Listings<'_>,
    facts: &Facts<'_>,
) -> bool {
    let Some(here) = facts.device.tree.get(path) else {
        return false;
    };
    let name = base_name(path);
    let hearth_path = all.to_hearth(path);
    let lacks = |at: &str, bit: u8| {
        facts
            .server
            .mount_of(at)
            .is_some_and(|(_, m)| m.perms & bit == 0)
    };
    // The device's item is not the one Hearth holds at that path: Hearth
    // holds nothing there, or what it holds waits, listed, for the name.
    // (Or Hearth's item there is one the device holds at another path, the
    // pointer says so: seed 377, a move R18 could not undo whose old name
    // the device's new file took.)
    // (Or the device holds Hearth's item there as another of its own
    // items, under another spelling that is one name in NFC: R4, two
    // device items of one name; the second may also be new where the
    // person may not create, and either reason is true of it: seed 14958.)
    let held_elsewhere = facts
        .server
        .tree
        .id_at(&hearth_path)
        .and_then(|id| facts.device.synced.path_of(id))
        .is_some_and(|row| row != path && facts.device.tree.get(row).is_some());
    let not_hearths = facts.server.tree.get(&hearth_path).is_none()
        || matches!(all.hearth_reason(&hearth_path), Some(Reason::NameClash))
        || matches!(all.hearth_reason(&hearth_path), Some(Reason::OtherName(d)) if d != path)
        || held_elsewhere;
    match reason {
        Reason::NameRefused(code) => hearth_refuses_local(name).is_some_and(|r| r.code() == code),
        Reason::NameClash => device_item_clashes(path, all, facts),
        // A file stays on the device, not uploaded, only where the person
        // may not create (3.5 Permissions): the conflict copy of a
        // refused edit, a new file, an edit of a file Hearth deleted
        // (R9). With the right to create it would be on Hearth.
        // Or the file holds an unsent edit behind a hold of a mount, and
        // the row that would carry it needs a right its mount does not
        // give (the lead's ruling of 2026-12-04, point 3: "the ordinary
        // refused write: the file stays untouched where it is and is
        // listed itself with that row's ordinary reason").
        // Behind a hold of a mount only that second rule counts: the
        // place such a file stands for is in the mount that waits, where
        // nothing is written whatever its rights, and the row that would
        // carry the edit is elsewhere (the seventh review's finding 4: a
        // read-only waiting mount made the listing "true" of an edit that
        // home would have taken).
        // And the conflict copy of row A where the person may update and
        // not create is a new file kept local, `read_only_create` (the
        // lead, 2026-12-04): no edit was refused there.
        Reason::ReadOnlyEdit => {
            let row_a_copy = !lacks(&hearth_path, perms::UPDATE)
                && crate::name::parse_conflict_name(name).is_some();
            !here.is_folder()
                && ((!all.behind_a_mount_hold(path)
                    && !row_a_copy
                    && lacks(&hearth_path, perms::CREATE)
                    && not_hearths)
                    || held_edits(path, facts)
                        .iter()
                        .any(|edit| edit.refused_by_rights(all, facts)))
        }
        Reason::ReadOnlyCreate => lacks(&hearth_path, perms::CREATE) && not_hearths,
        // R18: the move stays only when it cannot be undone: Hearth still
        // has the item at its old place (the pointer there says so), the
        // rights refuse the move (the old place may not lose it, or the
        // new place may not take it), and the old name is taken on the
        // device by another item.
        Reason::ReadOnlyMove => all.pairs.iter().any(|(device, old)| {
            *device == path
                && facts
                    .server
                    .tree
                    .get(old)
                    .is_some_and(|k| k.is_folder() == here.is_folder())
                && (lacks(old, perms::DELETE) || lacks(&nfc_path(path), perms::CREATE))
                && facts.device.tree.entries.keys().any(|q| {
                    q != path
                        && crate::check::side_key(Some(facts.volume), q)
                            == crate::check::side_key(Some(facts.volume), old)
                })
        }),
        // The lead's ruling of 2026-11-29, with Q1 and Q2: true exactly
        // where `place_taken` says the folder takes a mount's place.
        Reason::MountPlaceTaken => place_taken(path, facts).is_some(),
        // R6: the folder of a mount that left, at the mount's own path,
        // while that mount is gone.
        // By the mount's identity: another mount Hearth placed there
        // since is "something else" and does not end it (R6; contract
        // (o) moves places; the third review's finding 6).
        // Or moved there by its person before the mount left (seed
        // 22635: `History::departed_folder`).
        Reason::NoLongerShared => {
            here.is_folder()
                && facts
                    .history
                    .departed_folder(facts.device_name, path, facts.server, facts.volume)
                    .is_some()
        }
        // R21 part 3 and 3.14: a folder kept for what sync leaves alone
        // in it. Either the device alone has it, holding something
        // outside sync; or both have it, and Hearth holds in it
        // something this device does not sync.
        Reason::KeptForIgnored => {
            let on_hearth = facts.server.tree.get(&hearth_path);
            let below = |tree: &PathTree, folder: &str, unsynced: &dyn Fn(&str) -> bool| {
                tree.entries
                    .keys()
                    .any(|q| q != folder && is_within(q, folder) && unsynced(q))
            };
            here.is_folder()
                && if on_hearth.is_some_and(crate::tree::Kind::is_folder) {
                    below(&facts.server.tree, &hearth_path, &|q| {
                        crate::check::outside_sync(&facts.server.tree, q, facts.volume)
                            || all.explains_hearth(q)
                    })
                } else {
                    not_hearths
                        && below(&facts.device.tree, path, &|q| {
                            crate::check::outside_sync(&facts.device.tree, q, facts.volume)
                        })
                }
        }
        // A folder the device would not have, kept because something in
        // it is kept back (explained by a reason of its own, or one end
        // of a pair).
        // (A file Hearth has at that name is another item, which waits:
        // seed 10593.)
        Reason::HoldsListed => {
            here.is_folder()
                && !facts
                    .server
                    .tree
                    .get(&hearth_path)
                    .is_some_and(crate::tree::Kind::is_folder)
                && facts.device.tree.entries.keys().any(|q| {
                    q != path
                        && is_within(q, path)
                        && (all.explains_device(q) || all.device_end_of_pair(q))
                })
        }
        Reason::Denied => facts.history.denies(facts.device_name, &nfc_path(path)),
        Reason::InUse => {
            !here.is_folder()
                && facts
                    .history
                    .listed_in_use(facts.device_name, &nfc_path(path))
        }
        // Hearth refuses writes where this item would go: its own path
        // there, or the path of the Hearth item it stands for.
        Reason::E2eeRequired => e2ee_refused(path, facts),
        Reason::Refused(code) if here.is_folder() => {
            facts.history.refuses_folder(&nfc_path(path), code)
                || facts.history.refuses_folder(&hearth_path, code)
        }
        Reason::Refused(code) => {
            facts.history.refuses(&nfc_path(path), code)
                || facts.history.refuses(&hearth_path, code)
                || facts
                    .history
                    .told_refused(facts.device_name, &hearth_path, code, facts.server)
        }
        // The device's end of a pair whose reason is on Hearth's side.
        Reason::OtherName(hearth) => {
            facts
                .server
                .tree
                .get(hearth)
                .is_some_and(|k| k.is_folder() == here.is_folder())
                && (matches!(
                    all.hearth_reason(hearth),
                    Some(
                        Reason::DeviceRefused(_)
                            | Reason::NameClash
                            | Reason::Refused(_)
                            | Reason::Denied
                            | Reason::InUse
                            | Reason::SwapInterrupted
                            | Reason::MountRoot
                    )
                )
                    // Or Hearth moved the item into a mount that waits
                    // for this device's folder at its place: the mount's
                    // listing covers what is in it (seed 21272).
                    || all.hearth.iter().any(|(listed, r)| {
                        matches!(r, Reason::MountPlaceTaken | Reason::MountRootMissing)
                            && *listed != hearth
                            && is_within(hearth, listed)
                    })
                    // Or the item is the mount's own folder, the one this
                    // device knew as its root, kept where it was because
                    // Hearth moved the mount onto a folder of the person's
                    // (`admin mount-move`), which takes the new place: the
                    // mount waits there, listed, and the pair ties its root
                    // to the folder the device knew (the fourth review's
                    // finding 1, probe B).
                    || (matches!(all.hearth_reason(hearth), Some(Reason::MountPlaceTaken))
                        && facts.server.mounts.get(hearth).is_some_and(|m| {
                            facts
                                .history
                                .knows_folder(facts.device_name, &nfc_path(path), &m.id)
                        })))
        }
        Reason::NoTrash => no_trash_on_device(path, here, all, facts),
        // (Listed on Hearth's side only: the device has no item for it,
        // or points at it.)
        Reason::MountRootMissing
        | Reason::MountRoot
        | Reason::DeviceRefused(_)
        | Reason::EngineName
        | Reason::Recovered
        | Reason::SwapInterrupted
        | Reason::Transient
        | Reason::OutOfReach
        | Reason::Unknown => false,
    }
}

/// An unsent edit behind a hold of a mount: a Hearth entry the file's
/// item was synced as, with another content than the file holds (see
/// [`held_edits`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldEdit {
    /// The file's last synced path as that entry: the entry's synced
    /// row where the device has one, else the place the item had on the
    /// disk before its person moved it.
    pub row: String,
    /// The Hearth entry.
    pub entry: EntryId,
    /// The content last synced: what the row recorded when the person
    /// moved the item, or records now for an item never moved.
    pub synced: Hash,
}

impl HeldEdit {
    /// Whether the plan's row for this edit leaves it on the device,
    /// listed `read_only_edit` (the lead's ruling of 2026-12-04, point 3,
    /// corrected: "the plan's permission rows of 3.5 apply exactly as
    /// written", behind a hold as outside it):
    ///
    /// - Hearth still has the entry, in a place this device syncs. The
    ///   edit of it needs `UPDATE`; with Hearth's content changed, or
    ///   without that right, the edit is "kept as a conflict copy beside
    ///   it", which needs `CREATE` there. Without `CREATE` the copy is
    ///   "listed as not uploaded: read-only": the file behind the hold
    ///   is that copy.
    /// - The entry is gone from Hearth, or inside a mount that waits: the
    ///   edit goes up as new at its last synced path, which needs
    ///   `CREATE` there; "local edit of a file Hearth deleted, no right
    ///   to create -> stays local, listed (R9)".
    fn refused_by_rights(&self, all: &Listings<'_>, facts: &Facts<'_>) -> bool {
        let lacks = |at: &str, bit: u8| {
            facts
                .server
                .mount_of(at)
                .is_some_and(|(_, m)| m.perms & bit == 0)
        };
        match facts
            .server
            .tree
            .path_of(self.entry)
            .filter(|at| !all.in_waiting_mount(at))
        {
            Some(at) => {
                let changed = facts.server.tree.hash_at(at) != Some(&self.synced);
                lacks(at, perms::CREATE) && (changed || lacks(at, perms::UPDATE))
            }
            None => lacks(&self.row, perms::CREATE),
        }
    }
}

/// The lead's ruling of 2026-12-04 ("Holds keep names and moves, never
/// unsent content, without exception"): the unsent edits the device file
/// at `path` holds behind a hold of a mount
/// ([`Listings::behind_a_mount_hold`]).
///
/// The file's item is followed by Hearth's entries, never by content
/// alone: the entries its synced rows named at each of its person's
/// moves ([`History::rows_and_places_when_moved`]), and the entry at the
/// Hearth place the file stands for inside a waiting mount. An edit is
/// unsent where such an entry was last synced with another content than
/// the file holds, unless the device has a synced row the edit went up
/// as:
///
/// - the row of one of those entries, with the file's content (the edit
///   of the entry); or
/// - a row with the file's content that no file of the disk holds at its
///   own place (so not the row of a second file with the very bytes),
///   in the folder of one of those entries on Hearth (the conflict copy
///   beside it) or of a place the item had (the new file at its last
///   synced path).
///
/// A file the person made in a held folder has no row and holds no edit:
/// it is the folder's own content, which waits with it.
#[must_use]
pub fn held_edits(path: &str, facts: &Facts<'_>) -> Vec<HeldEdit> {
    let all = Listings::of(facts.device);
    let Some(content) = facts.device.tree.hash_at(path) else {
        return Vec::new();
    };
    if !all.behind_a_mount_hold(path) {
        return Vec::new();
    }
    let synced = &facts.device.synced;
    // (last synced path, entry, content last synced)
    let mut stood_for: Vec<(String, EntryId, Hash)> = facts
        .history
        .rows_and_places_when_moved(facts.device_name, path);
    let hearth = all.to_hearth(path);
    if all.in_waiting_mount(&hearth)
        && let Some(entry) = facts.server.tree.id_at(&hearth)
        && let Some(row) = synced.path_of(entry)
        && let Some(hash) = synced.hash_at(row)
        && stood_for.iter().all(|(_, id, _)| *id != entry)
    {
        stood_for.push((row.clone(), entry, hash.clone()));
    }
    // The edit of one of the entries.
    let sent_to_entry = stood_for.iter().any(|(_, entry, _)| {
        synced
            .path_of(*entry)
            .is_some_and(|row| synced.hash_at(row) == Some(content))
    });
    // A conflict copy beside one of them, or a new file at a place the
    // item had.
    let places = facts.history.earlier_places(facts.device_name, path);
    // (Only the row of an entry this device made out of this file: by
    // its own create, after the file got its content. A row that merely
    // has the bytes, its file moved into the held folder too or deleted,
    // is no upload: the seventh review's finding 3.)
    let sent_as_new = synced.entries.iter().any(|(row, kind)| {
        kind.hash() == Some(content)
            && (*row == nfc_path(path)
                || (facts.device.tree.hash_at(&all.to_device(row)) != Some(content)
                    && synced.id_at(row).is_some_and(|entry| {
                        facts.history.went_up_as(
                            facts.device_name,
                            path,
                            entry,
                            &all.to_device(row),
                        )
                    })))
            && (stood_for
                .iter()
                .filter_map(|(_, entry, _)| facts.server.tree.path_of(*entry))
                .any(|at| parent_path(at) == parent_path(row))
                // (The lead's plan ruling of 2026-12-04, row B.1's wording:
                // "an unsent edit whose entry is gone goes up new in its
                // last synced FOLDER under the name the file has on the
                // device now": the name, or a conflict copy's of it where
                // that name is taken.)
                || (places.iter().any(|p| {
                    in_the_folder_or_one_aside(p, row, facts.device_name, &facts.server.tree)
                }) && {
                    let (sent, here) = (base_name(row), nfc_path(base_name(path)));
                    sent == here
                        || crate::name::is_conflict_copy_of(sent, &here, facts.device_name)
                }))
    });
    if sent_to_entry || sent_as_new || stood_for.is_empty() {
        return Vec::new();
    }
    stood_for
        .into_iter()
        .filter(|(_, _, hash)| hash != content)
        .map(|(place, entry, hash)| HeldEdit {
            row: synced.path_of(entry).map_or(place, Clone::clone),
            entry,
            synced: hash,
        })
        .collect()
}

/// Whether the synced row `row` lies in the folder of `place`, a place
/// its item had, or in that folder made again under a conflict copy's
/// name of `device` because a file of Hearth's keeps a folder's name of
/// the path (the lead's ruling on seed 21452, behind a hold too: "the
/// version committed on Hearth keeps the name and the local one steps
/// aside ... made on Hearth under that name with what is in it"; the
/// seventh review's finding 5). Each folder of the two paths is the same
/// name, or the row's is a conflict copy of the place's where Hearth
/// (`hearth`) holds a file at the place's.
pub(crate) fn in_the_folder_or_one_aside(
    place: &str,
    row: &str,
    device: &str,
    hearth: &PathTree,
) -> bool {
    let (was, now) = (parent_path(place), parent_path(row));
    if was == now {
        return true;
    }
    let (was, now): (Vec<&str>, Vec<&str>) = (was.split('/').collect(), now.split('/').collect());
    let mut aside = false;
    was.len() == now.len()
        && (0..was.len()).all(|i| {
            was[i] == now[i]
                || (!aside
                    && crate::name::is_conflict_copy_of(now[i], was[i], device)
                    && hearth
                        .get(
                            &now[..i]
                                .iter()
                                .chain([&was[i]])
                                .copied()
                                .collect::<Vec<_>>()
                                .join("/"),
                        )
                        .is_some_and(|k| !k.is_folder())
                    && {
                        aside = true;
                        true
                    })
        })
        && aside
}

/// sync.md 3.7 and 3.17, R52: "Where the computer has no trash for that
/// place ..., the item is not removed: it stays where it is, listed
/// `no_trash`". True of the device's file at `path` (`here`) when the
/// device has no trash; the file holds the synced content of its entry
/// (by the synced row its path stands for, with that row's id, or the
/// row of a place the person's renames took it from: the item stays
/// where it is, and its row may be where the move left it unsent, seed
/// 7525); and
/// Hearth no longer has that entry with that content and kept nothing of
/// it (a delete on a mount without trash, a replace without versions, a
/// removal Hearth reports as `deleted`: nothing of it is in what Hearth's
/// writes kept of the entry).
fn no_trash_on_device(
    path: &str,
    here: &crate::tree::Kind,
    all: &Listings<'_>,
    facts: &Facts<'_>,
) -> bool {
    let Some(hash) = here.hash() else {
        return false;
    };
    let now = facts
        .history
        .earlier_places(facts.device_name, path)
        .iter()
        .any(|place| {
            // The row through the pair that covers the place (an item kept
            // under another name carries what is below it along, R10), or
            // at the device's own place: where the device last synced it,
            // before Hearth renamed a folder above it to a name its volume
            // cannot hold (seed 53875: `d2/n2`'s row stayed at `d2/n2`
            // while the pair maps the place to `a<b/n2`; the fourth
            // review's finding 2).
            [all.to_hearth(place), nfc_path(place)].iter().any(|row| {
                facts.device.synced.hash_at(row) == Some(hash)
                    && facts
                        .device
                        .synced
                        .id_at(row)
                        .is_some_and(|id| hearth_lets_it_go(id, hash, facts))
            })
        });
    // The row the item stood for when its person moved it, which another
    // item may hold by now (seed 927: Hearth made the file a folder, the
    // folder took the freed name and its row; the file waits where its
    // person put it, as row D of 3.5 and 3.7's "no trash" say).
    let when_moved = || {
        facts
            .history
            .rows_when_moved(facts.device_name, path)
            .iter()
            .any(|(id, old)| old == hash && hearth_lets_it_go(*id, hash, facts))
    };
    facts.history.no_trash.contains(facts.device_name) && (now || when_moved())
}

/// The file rows of `synced` at or below `top`, by their place relative
/// to `top` (`""` for `top` itself), with entry and content.
fn rows_at_or_below(synced: &PathTree, top: &str) -> Vec<(String, EntryId, Hash)> {
    synced
        .entries
        .iter()
        .filter(|(row, _)| is_within(row, top))
        .filter_map(|(row, kind)| {
            let hash = kind.hash()?.clone();
            let id = synced.id_at(row)?;
            let below = &row[top.len()..];
            Some((
                below.strip_prefix('/').unwrap_or(below).to_string(),
                id,
                hash,
            ))
        })
        .collect()
}

/// Whether Hearth no longer has entry `id` with `hash` and kept nothing
/// of `hash` for it, on outside storage: what makes the computer's trash
/// the place a device's copy must go to (R52; R55 as amended 2026-12-06).
fn hearth_lets_it_go(id: crate::tree::EntryId, hash: &str, facts: &Facts<'_>) -> bool {
    let still = facts
        .server
        .tree
        .path_of(id)
        .is_some_and(|p| facts.server.tree.hash_at(p).is_some_and(|h| h == hash));
    let kept = facts.server.kept.get(&id).is_some_and(|k| k.contains(hash));
    // The lead's ruling of 2026-12-04 (the simulator's quick seed 20819;
    // it restates E69): "A removal Hearth reports as `deleted` goes to
    // the computer's trash with no exception, because the marker does not
    // say what Hearth kept ... whether or not Hearth's versions happen to
    // hold the content: the device cannot know, and the checker does not
    // ask."
    // And E61 (the lead, 2026-12-02 and on the simulator's seed 21481):
    // "A `trashed` removal on a mount that keeps no versions also goes to
    // the computer's trash, unless ... a current file on Hearth holds the
    // exact content": the trash may hold a newer content of the entry and
    // nothing of the device's, and the device cannot tell. So there too
    // the listing is true whatever Hearth's trash holds.
    let trashed_blind = facts.history.trashed_unversioned.contains(&id)
        && !facts
            .server
            .tree
            .entries
            .values()
            .any(|k| k.hash().is_some_and(|h| h == hash));
    // R55 as the owner amended it (2026-12-06): only outside storage
    // keeps the computer's trash; everywhere else ("Hearth is source of
    // truth") the device follows Hearth and keeps nothing, so a hold is
    // true of nothing.
    let row = facts.device.synced.path_of(id).map_or("", String::as_str);
    let outside = facts
        .server
        .on_outside_storage(&facts.device.synced, row, id);
    outside && !still && (!kept || facts.history.reported_deleted.contains(&id) || trashed_blind)
}

/// The lead's ruling of 2026-11-29 (`mount_place_taken`), with its
/// answers to the third review (Q1, Q2): the present mount (its path on
/// Hearth) whose place the device's folder at `path` takes, if any.
///
/// - The place is the mount's path exactly, after NFC (contract (o),
///   sync-api 13: `team` beside a mount `Team` is another name). A folder
///   that differs from it only in case, on a volume that folds case, is
///   R42's: the holder keeps its name and the mount waits, `name_clash`
///   (Q2; the third review's finding 4).
/// - A folder whose synced row names an entry Hearth still has (the
///   mount's root, or another entry, which holds its name by R42), and
///   that is the very folder that row was made for
///   (`History::folder_stands_for`), takes
///   no place, and neither does the folder the device knew as that
///   mount's root (`History::knows_folder`: the very folder its synced
///   tree held the root in, followed through its moves, until it leaves
///   the disk or the device loses its database; a restore's resync keeps
///   that). A folder the person made at the place after deleting or
///   moving that one is another folder (the fourth review's finding 1;
///   the lead on probe C).
/// - A folder whose every file equals the mount's file at the same path
///   (same content) is the mount's folder, adopted (I12: nothing in it
///   would be uploaded; Q1, also after a lost database): empty, or with
///   only names outside sync, it is so too. A folder with a file that
///   differs, or with a file or a folder the mount lacks, takes the place
///   ([`holds_own_items`]).
/// - The folder a mount left behind at its place, still on the disk, is
///   that mount's folder (R6: `no_longer_shared`): its own return takes
///   it back, and another mount placed there is "something else" that
///   waits, `name_clash`. A folder the person made there after deleting
///   or moving that one, or on a new root, is judged as any other (seed
///   11212).
#[must_use]
pub fn place_taken<'f>(path: &str, facts: &Facts<'f>) -> Option<&'f String> {
    let at = nfc_path(path);
    let (mount, view) = facts
        .server
        .mounts
        .get_key_value(&at)
        .filter(|(m, _)| !m.is_empty())?;
    // The person removed the folder the device knew as this mount's (the
    // lead, 2026-12-02): whatever they put at the place since, a file or
    // a folder, is theirs, and takes it.
    if facts.history.root_missing(facts.device_name, &view.id)
        && facts.device.tree.get(path).is_some()
    {
        return Some(mount);
    }
    // The lead's ruling of 2026-12-05 (the simulator's scene
    // `races/place-mount-file`): "A person's FILE at an arriving (or
    // moved, or returning) mount's place is treated as their folder there
    // is: it stays untouched, listed mount_place_taken, nothing sent, the
    // mount waits ... One rule for every item of the person's at a
    // mount's place".
    let file = facts.device.tree.get(path).is_some_and(|k| !k.is_folder());
    if file {
        let synced_here = facts
            .device
            .synced
            .id_at(&at)
            .is_some_and(|id| facts.server.tree.path_of(id).is_some());
        return (!synced_here
            && !crate::check::outside_sync(&facts.device.tree, path, facts.volume))
        .then_some(mount);
    }
    let folder = facts
        .device
        .tree
        .get(path)
        .is_some_and(crate::tree::Kind::is_folder);
    let synced_live = facts.device.synced.id_at(&at).is_some_and(|id| {
        facts.server.tree.path_of(id).is_some()
            && facts.history.folder_stands_for(facts.device_name, &at, id)
    });
    let known = facts.history.knows_folder(facts.device_name, &at, &view.id);
    let departed = facts.history.has_left(mount)
        && facts.history.holds_departed_folder(facts.device_name, &at);
    if !folder || synced_live || known || departed {
        return None;
    }
    holds_own_items(
        &facts.device.tree,
        path,
        mount,
        &facts.server.tree,
        facts.volume,
    )
    .then_some(mount)
}

/// The lead's Q1, as worded again on the simulator's quick seed 20377
/// (2026-12-02): whether the device folder at `at` (in `disk`) holds an
/// item the mount at `mount` (in `hearth`) does not have at the same
/// place below it: a file the mount lacks or holds with another content,
/// or a folder the mount lacks, even an empty one ("adopting it would
/// create that folder in someone else's share"). What is outside sync in
/// it is not looked at. Names below the place are compared exactly, as
/// [`mount_holds_below`] does. The stand-in asks the same function.
#[must_use]
pub fn holds_own_items(
    disk: &PathTree,
    at: &str,
    mount: &str,
    hearth: &PathTree,
    volume: Volume,
) -> bool {
    // (The place below the folder is read only of what is in it.)
    disk.entries.iter().any(|(q, kind)| {
        q != at
            && is_within(q, at)
            && !crate::check::outside_sync(disk, q, volume)
            && !mount_holds_below(hearth, mount, &q[at.len()..], kind)
    })
}

/// Whether the mount at `mount` holds an item like `kind` (a folder, or a
/// file with the same content) at exactly the place `rel` below it (a
/// device path below the mount's folder, starting with `/`), names
/// compared in NFC and nothing else. The lead on Q1 (2026-12-02): "exact
/// is meant literally, all the way down ... A name that differs only in
/// case, or matches only as a case-folding volume reads it, counts as an
/// item the mount lacks." (The ruling on seed 20536, equal new files
/// under one volume name adopted as one, is a general adoption rule
/// outside Q1 and stands; seed 7137's earlier reading here is withdrawn.)
#[must_use]
pub fn mount_holds_below(
    hearth: &PathTree,
    mount: &str,
    rel: &str,
    kind: &crate::tree::Kind,
) -> bool {
    let want = format!("{mount}{}", nfc_path(rel));
    hearth.entries.iter().any(|(p, k)| {
        k.is_folder() == kind.is_folder() && k.hash() == kind.hash() && nfc_path(p) == want
    })
}

/// Contract (p) (Hearth 4a7f1208): a device item listed `e2ee_required`
/// (the lead's reason of its own) is the folder the device made directly in
/// home's root, while Hearth has no entry of that name there and the
/// policy is on (once it is lifted, the feed's policy item makes the
/// device retry, contract (q), and the folder syncs). Listed once, as the
/// folder: what is in it is held by that one listing and is not listed
/// itself (the lead, as R6 and 3.14's "listed once"); any listing inside
/// it is untrue ([`is_true`]). The rule: "POST /sync/folders refuses a
/// folder directly in the person's home root ... A client keeps the local
/// folder and reports it". Only a folder directly in the root; one inside
/// another, at a share's top or moved to the top is not refused. (A
/// mount's place is a mount's, not a new folder.)
///
/// A folder whose name Hearth refuses (13) is never refused
/// `e2ee_required`: "the name refusal wins. A folder listed for its name
/// is never sent" (the lead, 2026-11-30), so Hearth never answered it so
/// (the fourth review's finding 7, probe F).
fn e2ee_refused(path: &str, facts: &Facts<'_>) -> bool {
    let top = path.split('/').next().unwrap_or(path);
    top == path
        && hearth_refuses_local(top).is_none()
        && facts.history.e2ee_on
        && facts
            .device
            .tree
            .get(top)
            .is_some_and(crate::tree::Kind::is_folder)
        && facts.server.tree.get(&nfc_path(top)).is_none()
        && !facts.server.mounts.contains_key(&nfc_path(top))
}

/// The truth of a Hearth item's `in_use` listing (3.10): the device's
/// place it stands for holds a file in use, refused twice for it, and the
/// entry is that file's own (the device has a synced row of it); or it is
/// the Hearth folder whose move the device could not follow: its device
/// end holds such a file, and the system refused the move for it, so the
/// move waits (the lead's ruling on seed 3669's reading, NTFS and a file
/// in use).
fn hearth_item_in_use(path: &str, all: &Listings<'_>, facts: &Facts<'_>) -> bool {
    // (Hearth's entry is the file's own only where the device has a
    // synced row for it: after a lost database the file in use is of no
    // known entry, and Hearth's entry at its name is another item, a
    // `name_clash` beside the file's own listing; the lead's ruling of
    // 2026-12-05 on an unread file: "two listings on one path are two
    // items".)
    let the_files_own = facts
        .server
        .tree
        .id_at(path)
        .is_some_and(|id| facts.device.synced.path_of(id).is_some());
    (the_files_own
        && facts
            .history
            .listed_in_use(facts.device_name, &all.to_device(path)))
        || all.pairs.iter().any(|(device, hearth)| {
            *hearth == path
                && facts
                    .history
                    .in_use_within(facts.device_name, &nfc_path(device))
        })
}

/// The truth of Hearth's `mount_root` listing at `path` (the lead,
/// 2026-12-02): a present mount's root there, whose folder the device
/// knows at another place, and that folder points at it.
fn mount_root_is_true(path: &str, all: &Listings<'_>, facts: &Facts<'_>) -> bool {
    facts.server.mounts.get(&nfc_path(path)).is_some_and(|m| {
        all.device.iter().any(|(listed, r)| {
            matches!(r, Reason::OtherName(h) if nfc_path(h) == nfc_path(path))
                && nfc_path(listed) != nfc_path(path)
                && facts
                    .history
                    .knows_folder(facts.device_name, &nfc_path(listed), &m.id)
        })
    })
}

/// Whether Hearth's item at `path` is truly listed as refused with
/// `code`: Hearth refuses writes there (for a folder, also below it), or
/// that is what the device was last told ([`History::told_refused`]).
fn hearth_refusal_is_true(path: &str, code: &str, folder: bool, facts: &Facts<'_>) -> bool {
    if folder {
        return facts.history.refuses_folder(path, code);
    }
    facts.history.refuses(path, code)
        || facts
            .history
            .told_refused(facts.device_name, &nfc_path(path), code, facts.server)
}

/// The lead's plan ruling of 2026-12-04, in the form of 2026-12-05 (the
/// simulator's seed 20983): Hearth moved a file into a folder this
/// device cannot hold by name; "the file stays at its synced place,
/// listed `other_name` with Hearth's place; content and delete sync by
/// identity; the move is followed when the folder can be held", and "on
/// Hearth's path it carries the reason of the folder above that the
/// device cannot hold". Whether Hearth's item at `path` is so listed
/// with `code`: the device holds it at another place through a pair, and
/// a folder above it on Hearth has a name the volume refuses for that
/// reason.
fn in_a_folder_the_device_cannot_hold(
    path: &str,
    code: &str,
    all: &Listings<'_>,
    facts: &Facts<'_>,
) -> bool {
    let mut above = parent_path(path);
    let mut refused = false;
    while !above.is_empty() && !refused {
        refused = device_refuses(facts.volume, base_name(above)).is_some_and(|r| r.code() == code);
        above = parent_path(above);
    }
    refused && all.hearth_end_of_pair(path)
}

/// Whether Hearth's item at `path` is one the device has lost sight of
/// (`out_of_reach`): it holds the entry as synced, has nothing at its row
/// that is that item, and either its person's moves took it to, or below,
/// a name the device lists as one that does not sync, or the disk denies a
/// folder, where nobody can say whether it is. Not that something else on
/// the device is listed (the third reading).
fn out_of_reach(path: &str, all: &Listings<'_>, facts: &Facts<'_>) -> bool {
    let row = facts
        .server
        .tree
        .id_at(path)
        .and_then(|id| facts.device.synced.path_of(id));
    let Some(row) = row else {
        return false;
    };
    let never_syncs = |at: &str| {
        all.device.iter().any(|(listed, r)| {
            matches!(
                r,
                Reason::NameClash | Reason::NameRefused(_) | Reason::ReadOnlyCreate
            ) && is_within(at, listed)
        })
    };
    let went_there = facts.device.tree.entries.keys().any(|at| {
        never_syncs(at)
            && facts
                .history
                .earlier_places(facts.device_name, at)
                .iter()
                .skip(1)
                .any(|was| was == row)
    });
    went_there
        || facts
            .history
            .denied_on(facts.device_name)
            .any(|p| facts.device.tree.get(p).is_none_or(Kind::is_folder))
}

/// The truth of a Hearth item's listing.
// One arm per reason code, as `device_listing_is_true` has it.
#[allow(clippy::too_many_lines)]
fn hearth_listing_is_true(
    path: &str,
    reason: Reason<'_>,
    all: &Listings<'_>,
    facts: &Facts<'_>,
) -> bool {
    let Some(there) = facts.server.tree.get(path) else {
        return false;
    };
    let name = base_name(path);
    match reason {
        Reason::DeviceRefused(code) => {
            device_refuses(facts.volume, name).is_some_and(|r| r.code() == code)
                || in_a_folder_the_device_cannot_hold(path, code, all, facts)
        }
        // R14: `.hearthsync` at the sync root, `*.hearthtmp` anywhere, as
        // the volume compares names; and not inside something that is
        // itself outside sync (R21: that is not looked into).
        Reason::EngineName => crate::check::engine_name_top(&facts.server.tree, path, facts.volume),
        Reason::OutOfReach => out_of_reach(path, all, facts),
        Reason::NameClash => hearth_item_clashes(path, all, facts),
        // A folder Hearth would not have, kept because something in it
        // is kept back.
        Reason::HoldsListed => {
            there.is_folder()
                && !facts
                    .device
                    .tree
                    .entries
                    .keys()
                    .any(|q| all.to_hearth(q) == path)
                && facts.server.tree.entries.keys().any(|q| {
                    q != path
                        && is_within(q, path)
                        && (all.explains_hearth(q) || all.hearth_end_of_pair(q))
                })
        }
        // The disk denies the place on the device this Hearth path stands
        // for: through a pair, another place than its own spelling (seed
        // 8044: Hearth moved a file into a folder this device keeps under
        // its old name, at a path the disk denies).
        Reason::Denied => facts
            .history
            .denies(facts.device_name, &all.to_device(path)),
        Reason::InUse => hearth_item_in_use(path, all, facts),
        Reason::Refused(code) => hearth_refusal_is_true(path, code, there.is_folder(), facts),
        // A mount's root whose folder the device's person moved (the
        // lead, 2026-12-02): the folder the device knows as that mount's
        // stands at another place, and points at the root.
        Reason::MountRoot => mount_root_is_true(path, all, facts),
        // The mount whose folder the device's person removed (the lead,
        // 2026-12-02), listed once, as its root, wherever it is now.
        Reason::MountRootMissing => facts
            .server
            .mounts
            .get(&nfc_path(path))
            .is_some_and(|m| facts.history.root_missing(facts.device_name, &m.id)),
        // The mount's root that waits for the device's folder at its
        // place (the engine lists both ends; the lead's ruling of
        // 2026-11-29).
        Reason::MountPlaceTaken => {
            there.is_folder()
                && facts.device.tree.entries.keys().any(|q| {
                    nfc_path(q) == nfc_path(path)
                        && place_taken(q, facts).is_some_and(|m| *m == nfc_path(path))
                })
        }
        // Hearth's end of a pair whose reason is on the device's side
        // (its own listing, or a folder above it whose name Hearth
        // refuses: the review's finding 19).
        Reason::OtherName(device) => {
            facts
                .device
                .tree
                .get(device)
                .is_some_and(|k| k.is_folder() == there.is_folder())
                && all.device.iter().any(|(listed, r)| {
                    (*listed == device
                        && matches!(
                            r,
                            Reason::NameRefused(_)
                                | Reason::NameClash
                                | Reason::Denied
                                | Reason::InUse
                                | Reason::Refused(_)
                                | Reason::ReadOnlyMove
                        ))
                        // A folder above it that stays local, with the
                        // person's move into it.
                        || (*listed != device && is_within(device, listed) && r.keeps_folder_local())
                })
        }
        // R52: a replace waits where the device keeps its old content
        // for want of a trash ("A replace there: the old content stays,
        // the new one waits, both listed"). Hearth's file is another
        // content than the device's at the path standing for it (at its
        // row's place, or moved from there by the person: seed 7525),
        // which is the synced content of this very entry.
        Reason::NoTrash => {
            let Some(id) = facts.server.tree.id_at(path) else {
                return false;
            };
            let Some(row) = facts.device.synced.path_of(id) else {
                return false;
            };
            let Some(old) = facts.device.synced.hash_at(row) else {
                return false;
            };
            facts.history.no_trash.contains(facts.device_name)
                && there.hash().is_some_and(|h| h != old)
                && facts.device.tree.entries.iter().any(|(q, k)| {
                    k.hash() == Some(old)
                        && facts
                            .history
                            .earlier_places(facts.device_name, q)
                            .iter()
                            .any(|place| all.to_hearth(place) == *row)
                })
                && hearth_lets_it_go(id, old, facts)
        }
        // R53, point 6: Hearth has the item under a transient name of
        // this device's making.
        Reason::SwapInterrupted => crate::name::parse_swap_name(name).is_some_and(|parsed| {
            parsed.device == crate::name::conflict_device_label(facts.device_name)
        }),
        Reason::NameRefused(_)
        | Reason::ReadOnlyEdit
        | Reason::ReadOnlyCreate
        | Reason::ReadOnlyMove
        | Reason::NoLongerShared
        | Reason::E2eeRequired
        | Reason::KeptForIgnored
        | Reason::Recovered
        | Reason::Transient
        | Reason::Unknown => false,
    }
}

/// R4: a `name_clash` listing is true "when another item in the same
/// folder, on this device or on Hearth, has the same name under this
/// volume's rules or under Hearth's (NFC, exact case)". Read by
/// [`one_name_key`], which joins what either the volume or the engine's
/// estimate joins (the simulator's M10: on APFS `Straße` and `STRASSE`
/// are one name, which the engine's simple folding keeps apart).
///
/// For a device item, "another item" is another entry of the device's
/// folder, or an entry of Hearth's folder other than the one the device
/// item itself stands for (by its synced row's id, R50): a synced file's
/// own copy on Hearth is not a clash, or every synced file could be
/// listed so.
fn device_item_clashes(path: &str, all: &Listings<'_>, facts: &Facts<'_>) -> bool {
    let key = one_name_key(facts.volume, base_name(path));
    let folder = parent_path(path);
    let on_device = facts.device.tree.entries.keys().any(|q| {
        q != path && parent_path(q) == folder && one_name_key(facts.volume, base_name(q)) == key
    });
    let own = all.to_hearth(path);
    let hearth_folder = parent_path(&own);
    // The device item's own entry is the one its synced row there names
    // (R50): Hearth's entry at that path is another item when the ids
    // differ, or when the device has never synced the item (seed 15434:
    // a new folder of the device's at the name of a file Hearth keeps).
    let own_id = facts.device.synced.id_at(&own);
    // Nor is it this item's own where a pair ties that Hearth path to
    // another device item: the synced row there is that item's (seed
    // 9843: the synced file moved into a denied place waits there, Hearth
    // keeps it at its old name, and a new file took that name here).
    let paired_elsewhere = |q: &str| {
        all.pairs
            .iter()
            .any(|(device, hearth)| *hearth == q && *device != path)
    };
    let is_own = |q: &str| {
        q == own
            && own_id.is_some()
            && facts.server.tree.id_at(q) == own_id
            && !paired_elsewhere(q)
            // Hearth's item there is one the device held under this name and
            // has lost sight of: the item here took its name (seed 218051).
            && all.hearth_reason(q) != Some(Reason::OutOfReach)
    };
    let on_hearth = facts.server.tree.entries.keys().any(|q| {
        !is_own(q)
            && parent_path(q) == hearth_folder
            && one_name_key(facts.volume, base_name(q)) == key
    });
    // The name the item wants on Hearth: its own name in the Hearth
    // folder its device folder stands for. Where a pair ties the item to
    // another Hearth path, its person's move there waits, and another
    // entry of Hearth's under that name in that folder is "another item
    // in the same folder" (R4) as well (review 13's seed 73114: the
    // person swapped two names in `n2`, the one file's move held by the
    // other's denied path; Hearth's `n2/n3` is the other file).
    // (Where the item does not wait, the wanted folder and name are its
    // own, and this adds nothing to `on_hearth`: review 14's finding 3.)
    let wanted_folder = all.to_hearth(folder);
    let at_wanted = facts.server.tree.entries.keys().any(|q| {
        parent_path(q) == wanted_folder
            && one_name_key(facts.volume, base_name(q)) == key
            && facts.server.tree.id_at(q) != own_id
    });
    on_device || on_hearth || at_wanted
}

/// R4 for a Hearth item that waits for its name: another entry of
/// Hearth's folder has the same name on this volume, or the device holds
/// under that name an item that is not this one: an item that stands for
/// another Hearth path (another spelling, or a pair), or one the device
/// keeps for itself, listed (R6: "If something else on Hearth later
/// wants that name, it is listed as a name clash and waits").
///
/// An entry of Hearth's that stands for an item the device synced and
/// its person has since taken off the disk holds no name there: the
/// device's delete of it is on its way, and the clash ended with the
/// person's act, whichever the engine sends first (the lead's ruling
/// MR-E41, the simulator's seed 43: Desk's person deleted the Kelvin-sign
/// file, and Hearth's `kk` stepped aside by 3.5's creation rule before
/// that delete reached Hearth). Not while the root is away: a missing
/// root is no person's delete (I6).
fn hearth_item_clashes(path: &str, all: &Listings<'_>, facts: &Facts<'_>) -> bool {
    let key = one_name_key(facts.volume, base_name(path));
    let folder = parent_path(path);
    let taken_off_the_disk = |q: &str| {
        facts.device.root == RootState::Present
            && facts
                .server
                .tree
                .id_at(q)
                .is_some_and(|id| facts.device.synced.path_of(id).is_some())
            && !facts
                .device
                .tree
                .entries
                .keys()
                .any(|p| all.to_hearth(p) == q)
    };
    let on_hearth = facts.server.tree.entries.keys().any(|q| {
        q != path
            && parent_path(q) == folder
            && one_name_key(facts.volume, base_name(q)) == key
            && !taken_off_the_disk(q)
    });
    let on_device = facts.device.tree.entries.keys().any(|q| {
        let stands_for = all.to_hearth(q);
        all.to_hearth(parent_path(q)) == folder
            && one_name_key(facts.volume, base_name(q)) == key
            && (stands_for != path || all.explains_device(q))
    });
    on_hearth || on_device
}
