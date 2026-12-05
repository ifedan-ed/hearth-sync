//! Regressions for the independent delta review of 2026-11-30
//! (docs/reviews/2026-11-30-core-delta.md, review-core4), each named after
//! the scene it keeps, with the finding it answers:
//!
//! - G1: the E23 hold kept in the store outlived a restore's resync, and
//!   the next start read the entry by its id from before the restore while
//!   the listing was untrusted (R22).
//! - G4: Q1's adoption takes no item busy with an operation, none already
//!   linked and none with a base.
//! - G5: R46's once a period across a start, for a full quota and a scan
//!   Hearth could not make (the watch of E23 does not see those codes, so
//!   the requests are counted here by hand).
//! - G12: a listing by path inside a folder the person moves follows the
//!   folder at the next read.
//!
//! Every world here has the witness of the store's durability on its disk
//! and Hearth (`setup`), and the watch of E23 on Hearth (`World::remote`).

use super::delta_review::{
    at_each_offset, edit_refused, power_cut, restart, share_root_decision_with,
    share_then_lost_database, step_until_sent,
};
use super::*;
use crate::engine::Event;
use crate::ids::{FileId, Kind, NodeId};
use crate::names::LocalPath;
use crate::plan::Decision;
use crate::store::{MetaKey, Store, Write};
use crate::tree::{ProblemKind, SyncedRow};

/// How many requests of this name Hearth's log holds since `from`.
fn sent_since(w: &World, from: usize, name: &str) -> usize {
    w.remote.log[from..].iter().filter(|r| *r == name).count()
}

/// G1, the reviewer's scene: a replace refused 412 `precondition` leaves
/// the E23 hold on the node, kept in the store (F3). Hearth is restored;
/// the resync that follows drops the hold, in memory and in the store, in
/// its own batch. A power cut and a start after that read no entry by an
/// id from before the restore (R22: the resync compares by path and
/// content only), and the run settles. Before, `RefusedEntries` was still
/// `2\t101` after the resync, and the new life read entry 101.
#[test]
fn review4_g1_a_refusal_hold_does_not_outlive_a_resync() {
    let (mut w, mut e) = edit_refused(9401, 412, "precondition");
    assert!(
        e.store()
            .meta(MetaKey::RefusedEntries)
            .expect("ok")
            .is_some(),
        "the hold is kept in the store"
    );
    w.remote.new_epoch("restored");
    e.notify(Event::RemoteHint);
    let from = w.remote.log.len();
    step_until_sent(&mut w, &mut e, from, "tree", 1);
    assert_eq!(
        e.store().meta(MetaKey::RefusedEntries).expect("ok"),
        None,
        "the resync dropped the hold"
    );
    let mut e = power_cut(e);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_eq!(
        sent_since(&w, from, "entry"),
        0,
        "an id from before the restore was read again"
    );
    assert_empty(&w.remote.repeated);
    assert_converged(&w, &e);
}

/// G1 without a start: the hold held in memory goes with the resync too,
/// so the node's next write after the restore reads no entry by its old
/// id (before, the hold stayed for as long as the node had no finished
/// operation).
#[test]
fn review4_g1_the_hold_in_memory_goes_with_the_resync() {
    let (mut w, mut e) = edit_refused(9402, 412, "precondition");
    w.remote.new_epoch("restored");
    e.notify(Event::RemoteHint);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_eq!(
        sent_since(&w, from, "entry"),
        0,
        "an id from before the restore was read"
    );
    assert_empty(&w.remote.repeated);
    assert_converged(&w, &e);
}

/// G1 across a plain stop and start (the hold durable before the restore):
/// the start reads the hold back; the restore found after it drops it, so
/// no entry is read by its old id either.
#[test]
fn review4_g1_a_hold_read_back_at_a_start_goes_with_the_resync() {
    let (mut w, e) = edit_refused(9403, 412, "precondition");
    let mut e = restart(e);
    w.remote.new_epoch("restored");
    e.notify(Event::RemoteHint);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_eq!(sent_since(&w, from, "entry"), 0);
    assert_eq!(e.store().meta(MetaKey::RefusedEntries).expect("ok"), None);
    assert_converged(&w, &e);
}

/// G4 (mutant V13): Q1 does not adopt a folder at a share's place while an
/// item in it, or the share's item it would be linked to, is busy with an
/// operation: the root waits for that operation's end, and decides then.
#[test]
fn review4_g4_q1_an_item_busy_with_an_operation_is_not_adopted() {
    for busy in [NodeId(4), NodeId(5)] {
        let d = share_root_decision_with(false, Vec::new(), [busy].into());
        assert!(matches!(d, Decision::Wait(Some(_))), "{busy}: {d:?}");
    }
    // The same state with nothing busy is adopted (the check above is the
    // only thing that kept it).
    let d = share_root_decision_with(false, Vec::new(), BTreeSet::new());
    assert!(matches!(d, Decision::Record(_)), "{d:?}");
}

/// G4 (mutant V14): Q1 takes only items not yet linked: a device item
/// with a base or with an entry of its own, or a share's item that already
/// has a local picture, is no match, and the folder is listed.
#[test]
fn review4_g4_q1_an_item_linked_or_with_a_base_is_not_adopted() {
    let h = Hash::of(b"a by ada");
    let base = Write::PutSynced(SyncedRow {
        node: NodeId(4),
        parent: Some(NodeId(3)),
        name: "a.txt".into(),
        kind: Kind::File,
        size: 8,
        hash: Some(h),
        remote_etag: None,
        local_file_id: FileId { volume: 1, id: 4 },
        local_mtime_ns: 1,
        exec: false,
        trashed: None,
        removed_alone: false,
        outside_versions: false,
    });
    let own_entry = {
        let mut r = crate::tree::RemoteRow {
            node: NodeId(4),
            id: crate::ids::RemoteId("r40".into()),
            mount: crate::ids::MountId("home".into()),
            parent: Some(crate::ids::RemoteId("r1".into())),
            name: "elsewhere.txt".into(),
            kind: Kind::File,
            size: 8,
            mtime_us: 1,
            etag: None,
            hash: Some(h),
            exec: false,
            seq: 1,
            crypt: crate::tree::Crypt::None,
            departed: None,
            listed: 0,
            source: crate::tree::RowSource::Listing,
        };
        r.etag = Some(crate::ids::Etag("t40".into()));
        Write::PutRemote(r)
    };
    let theirs_linked = Write::PutLocal(crate::tree::LocalRow {
        node: NodeId(5),
        parent: Some(NodeId(1)),
        name: crate::names::LocalName(b"b.txt".to_vec()),
        key: crate::names::NameKey("b.txt".into()),
        kind: Kind::File,
        file_id: FileId { volume: 1, id: 5 },
        size: 8,
        mtime_ns: 1,
        ctime_ns: 1,
        exec: false,
        hash: Some(h),
        birth_ns: None,
    });
    for (what, w) in [
        ("a base", base),
        ("an entry of its own", own_entry),
        ("the share's item linked", theirs_linked),
    ] {
        // Not adopted: the person's folder is listed `mount_place_taken`,
        // once, and the share's root waits for it, unlisted (the
        // held-folder ruling of 2026-12-03).
        let d = share_root_decision_with(false, vec![w], BTreeSet::new());
        assert!(matches!(d, Decision::Wait(Some(_))), "{what}: {d:?}");
    }
}

/// A synced `a.txt` edited, its replace refused with this code; then a
/// power cut (`cut`) or a plain stop and start. Checks R46 by hand: no
/// replace before a whole slow period from the refusal, the item listed
/// as `kind`, then exactly one replace at the period, and the run settles.
fn slow_refusal_across_a_start(seed: u64, status: u16, code: &str, kind: ProblemKind, cut: bool) {
    let (mut w, e) = edit_refused(seed, status, code);
    let mut e = if cut { power_cut(e) } else { restart(e) };
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_eq!(
        sent_since(&w, from, "replace_content"),
        0,
        "{code}, cut {cut}: nothing sent before the slow period"
    );
    let listed: Vec<ProblemKind> = e
        .observe()
        .expect("ok")
        .problems
        .iter()
        .map(|p| p.kind)
        .collect();
    assert_eq!(listed, vec![kind], "{code}, cut {cut}");
    let period = i64::try_from(e.config().problem_retry_s).expect("small");
    let from = w.remote.log.len();
    w.clock.advance(period * 1_000_000_000 + 1);
    settle(&mut w, &mut e);
    assert_eq!(
        sent_since(&w, from, "replace_content"),
        1,
        "{code}, cut {cut}: one slow retry"
    );
    assert_eq!(
        w.remote.read_path(&["a.txt"]).as_deref(),
        Some(&b"a edited here"[..]),
        "{code}, cut {cut}"
    );
    assert_converged(&w, &e);
}

/// G5 (mutant V20): F3's start rule for the two codes of R46 that are not
/// E23's, 507 `quota` and 503 `scan_unavailable`: an item listed for one
/// is not planned again at a start, but waits for its slow retry, once a
/// period, as one listed for a lock does
/// (`review_a_locked_refusal_across_a_power_cut`).
#[test]
fn review4_g5_quota_and_scan_refusals_wait_for_the_period_across_a_start() {
    for (i, cut) in [true, false].into_iter().enumerate() {
        let s = 9420 + 2 * u64::try_from(i).expect("small");
        slow_refusal_across_a_start(s, 507, "quota", ProblemKind::Quota, cut);
        slow_refusal_across_a_start(
            s + 1,
            503,
            "scan_unavailable",
            ProblemKind::ScanUnavailable,
            cut,
        );
    }
}

/// G12: E53 moves path listings with the engine's own moves. When the
/// person moves the folder, the next read of the new place lists the item
/// there, and the listing at the old path goes: nothing stays listed where
/// nothing is (I10).
#[test]
fn review4_g12_a_listing_by_path_follows_a_folder_the_person_moves() {
    let (mut w, mut e) = synced(9430, VolumeRules::LINUX, &[(&["d", "a.txt"], b"a")]);
    w.fs.symlink(&["d", "link"], "a.txt");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    let listings = |e: &Engine<MemStore>| -> Vec<(ProblemKind, String)> {
        e.observe()
            .expect("ok")
            .problems
            .into_iter()
            .map(|p| (p.kind, p.path))
            .collect()
    };
    assert_eq!(listings(&e), vec![(ProblemKind::Symlink, "d/link".into())]);
    w.fs.rename(&["d"], &["e"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_eq!(listings(&e), vec![(ProblemKind::Symlink, "e/link".into())]);
    assert_eq!(
        w.remote.read_path(&["e", "a.txt"]).as_deref(),
        Some(&b"a"[..])
    );
    assert_converged(&w, &e);
}

/// G2: a name held on the disk by a base alone. The person removes the
/// synced `d/n.bin` while, on the web, it moves to `d/m.bin`; its delete
/// on Hearth is refused 423 `locked`, so its node waits, listed for R46's
/// slow retry, holding `d/n.bin` by its base only (no local picture).
/// The person then makes a new `d/n.bin`, which uploads in chunks, each
/// read from `d/n.bin`. At each offset of that upload the slow period
/// ends: the retry's batches are about the removed file's node, whose
/// base holds the name the upload reads, so the next read must not go
/// ahead of them. The witness counts the base's place on the disk as the
/// engine's rule does (`durable::places_of`), and fails the run if it
/// does. (A download's rename into such a name always follows its own
/// `Swapping` row's flush, so it cannot show this.)
#[test]
fn review4_g2_an_upload_waits_for_a_batch_about_a_name_a_base_holds() {
    let hits = at_each_offset(
        9440,
        24,
        crate::tree::OpKind::UploadNew,
        |w, e| {
            w.remote.client_write(&["d", "n.bin"], b"n");
            e.notify(Event::RemoteHint);
            settle(w, e);
            w.fs.remove(&["d", "n.bin"]);
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
            w.remote.client_move(&["d", "n.bin"], &["d", "m.bin"]);
            w.remote
                .faults
                .push_back(crate::testkit::Fault::RefuseRequest(
                    "delete_file".into(),
                    423,
                    "locked".into(),
                ));
            e.notify(Event::RemoteHint);
            let from = w.remote.log.len();
            step_until_sent(w, e, from, "delete_file", 1);
            w.fs.write(&["d", "n.bin"], &[b'p'; 16 << 10]);
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
        },
        |w, e| {
            let period = i64::try_from(e.config().problem_retry_s).expect("small");
            w.clock.advance(period * 1_000_000_000 + 1);
        },
    );
    assert!(hits > 0);
}

/// G11: Q1's marker is kept only until it has served. After a lost
/// database the share's folder, equal to the share, is adopted; from then
/// on the share's line of `MetaKey::LostDatabaseMounts` is gone (and the
/// home mount's, whose place is the sync root), so the marker goes. A
/// folder of the same files the person makes later at the share's new
/// place (Hearth moved it, (o) b) is the person's: listed, nothing in it
/// uploaded into the share.
#[test]
fn review4_g11_q1s_marker_goes_once_the_shares_folder_is_taken() {
    let (mut w, mut e) = share_then_lost_database(
        9450,
        VolumeRules::LINUX,
        World::config(VolumeRules::LINUX),
        |_| {},
    );
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        e.store().meta(MetaKey::LostDatabaseMounts).expect("ok"),
        None,
        "the marker served and went"
    );
    // A copy of the share's files at a place the share is then moved to.
    w.fs.write(&["Club", "a.txt"], b"a by ada");
    w.fs.write(&["Club", "d", "b.txt"], b"b by ada");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    let from = w.remote.log.len();
    w.remote.mount_mut("share:1").path = "Club".into();
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let sent: Vec<&String> = w.remote.log[from..]
        .iter()
        .filter(|r| ["create_file", "upload_start", "make_folder"].contains(&r.as_str()))
        .collect();
    assert_empty(&sent);
    assert_eq!(
        w.remote.read_path(&["Club", "d", "b.txt"]).as_deref(),
        Some(&b"b by ada"[..])
    );
}

/// G9: R46's period across a start counts from the item's own refusal,
/// as without a start. A replace refused 423 half a period before a
/// restart is tried once when the period since the refusal is over: not
/// sooner, and not a whole period after the start (before, the first try
/// came at the slow timer's first tick, half a period late).
#[test]
fn review4_g9_the_slow_period_counts_from_the_refusal_across_a_start() {
    use crate::env::Clock;
    let (mut w, e) = edit_refused(9460, 423, "locked");
    let refused_at = w.clock.now_ns();
    let period = i64::try_from(e.config().problem_retry_s).expect("small") * 1_000_000_000;
    w.clock.advance(period / 2);
    let mut e = restart(e);
    let from = w.remote.log.len();
    step_until_sent(&mut w, &mut e, from, "replace_content", 1);
    let at = w.clock.now_ns();
    assert!(at >= refused_at + period, "sooner than the period");
    assert!(
        at < refused_at + period + period / 4,
        "{}s after the refusal",
        (at - refused_at) / 1_000_000_000
    );
    settle(&mut w, &mut e);
    assert_eq!(sent_since(&w, from, "replace_content"), 1);
    assert_empty(&w.remote.repeated);
    assert_converged(&w, &e);
}

/// G11 with V16 of the delta review: while a mount known at the loss
/// still has its line (its place is taken by a folder that differs, so it
/// is listed), Q1's marker is not filled again by a later mounts answer.
/// A share that arrives after the loss is new to the device, and a folder
/// of the same files at its place is the person's: listed, nothing in it
/// uploaded into the share.
#[test]
fn review4_g11_a_share_new_after_the_loss_takes_no_folder_while_the_marker_stays() {
    let (mut w, mut e) = share_then_lost_database(
        9451,
        VolumeRules::LINUX,
        World::config(VolumeRules::LINUX),
        |w| w.fs.write(&["Team", "d", "b.txt"], b"b edited here"),
    );
    settle(&mut w, &mut e);
    assert!(
        e.store()
            .meta(MetaKey::LostDatabaseMounts)
            .expect("ok")
            .is_some_and(|m| m.lines().any(|l| l == "share:1")),
        "the listed share keeps its line"
    );
    let from = w.remote.log.len();
    w.fs.write(&["Club", "c.txt"], b"c by bo");
    w.remote
        .add_mount("share:2", "share", "home:9", "Club", "bo");
    w.remote.client_write(&["Club", "c.txt"], b"c by bo");
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let sent: Vec<&String> = w.remote.log[from..]
        .iter()
        .filter(|r| ["create_file", "upload_start", "make_folder"].contains(&r.as_str()))
        .collect();
    assert_empty(&sent);
    let listed: Vec<(ProblemKind, String)> = e
        .observe()
        .expect("ok")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect();
    assert!(
        listed.contains(&(ProblemKind::MountPlaceTaken, "Club".into())),
        "{listed:?}"
    );
}
