//! Regressions of faults found by the engine's review and by real runs
//! (docs/reviews/2026-11-27-core.md), each named after the fault it
//! keeps fixed.

use super::*;
use crate::engine::Event;
use crate::env::Clock;
use crate::ids::RemoteId;
use crate::store::Store;

/// The paths under the folder `d` that the listing scenarios use.
const D_FILES: [&str; 4] = ["a.txt", "b.txt", "c.txt", "e.txt"];

/// A world in which the folder `d` (four files) was trashed on Hearth
/// before the device first synced, and restored afterwards: its restore
/// is an upsert with `list` of a folder the device does not hold, whose
/// contents keep numbers below the device's cursor (contract 6.3, 6.10).
/// Pages hold two entries, so the folder's listing takes several pages.
/// Returns the world, the engine with the restore not yet read, and the
/// id of `d`.
fn restored_unknown_folder(seed: u64) -> (World, Engine<MemStore>, RemoteId) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote.limits.page_max = 2;
    for f in D_FILES {
        w.remote.client_write(&["d", f], f.as_bytes());
    }
    w.remote.client_write(&["k.txt"], b"k");
    let id = w.remote.id_at(&["d"]).expect("there");
    w.remote.client_delete(&["d"]);
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["d"]));
    w.remote.client_restore(&id);
    e.notify(Event::RemoteHint);
    (w, e, id)
}

/// Finding 1: a folder's pending listing was kept only in memory, so an
/// engine stopped between the feed page that names the folder and the
/// end of its listing never listed it again, and a later delete of the
/// (empty-looking) folder on the device removed its contents on Hearth.
/// The engine is stopped after every step from the feed page to the end,
/// and a new engine on the same store must bring every file.
#[test]
fn a_stop_between_a_feed_page_and_its_folder_listing_loses_nothing() {
    let mut stop_after = 0;
    loop {
        let (mut w, mut e, _) = restored_unknown_folder(9100);
        // Step until the feed page that carries the restore was read.
        let before = w.remote.log.len();
        let mut steps = 0;
        while !w.remote.log[before..].iter().any(|r| r == "changes") {
            let _ = e.step(&mut w.env()).expect("ok");
            steps += 1;
            assert!(steps < 100, "the feed is read");
        }
        if stop_after == 0 {
            let pending = e.store().folder_lists().expect("ok");
            assert_eq!(pending.len(), 1, "the duty to list is a row: {pending:?}");
        }
        // Then `stop_after` more steps before the stop.
        let mut finished = false;
        for _ in 0..stop_after {
            if !matches!(
                e.step(&mut w.env()).expect("ok"),
                crate::engine::StepOutcome::Worked
            ) {
                finished = true;
                break;
            }
        }
        let mut e2 = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
        settle(&mut w, &mut e2);
        assert_converged(&w, &e2);
        for f in D_FILES {
            assert_eq!(
                w.fs.read_file(&["d", f]).as_deref(),
                Some(f.as_bytes()),
                "stopped {stop_after} steps after the feed page: d/{f} never arrived"
            );
        }
        assert_empty(&e2.store().folder_lists().expect("ok"));
        if finished {
            break;
        }
        stop_after += 1;
    }
    assert!(stop_after >= 3, "the listing took several steps");
}

/// Finding 1, the consequence the review ran: after the restart, the
/// person deletes the folder on the device. With the folder listed, that
/// is a delete of what the device had, and nothing it never had.
#[test]
fn a_folder_deleted_after_a_stop_before_its_listing_takes_only_what_the_device_had() {
    let (mut w, mut e, _) = restored_unknown_folder(9101);
    let before = w.remote.log.len();
    while !w.remote.log[before..].iter().any(|r| r == "changes") {
        let _ = e.step(&mut w.env()).expect("ok");
    }
    let mut e2 = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    // Before the listing ends, nothing removes anything on either side.
    let start = w.remote.log.len();
    let mut steps = 0;
    while !e2.store().folder_lists().expect("ok").is_empty() || steps == 0 {
        let _ = e2.step(&mut w.env()).expect("ok");
        steps += 1;
        assert!(steps < 200, "the listing ends");
    }
    assert!(
        !w.remote
            .busy_requests_since(start)
            .iter()
            .any(|r| r.starts_with("delete")),
        "nothing deleted while the listing was pending"
    );
    settle(&mut w, &mut e2);
    assert_converged(&w, &e2);
    assert_eq!(w.fs.user_files().len(), 5);
}

/// Finding 5: a folder trashed and restored on Hearth between two reads
/// of the device (an undo on the web). The trash marker removes the
/// pictures of the folder and of everything below; the restore's upsert
/// finds the folder's node again by its trash mark, and must list the
/// folder, as `list` demands (6.3, 6.10): its files are current files on
/// Hearth again, never taken off the disk.
#[test]
fn a_folder_trashed_and_restored_between_two_reads_is_listed() {
    let (mut w, mut e) = synced(
        9105,
        VolumeRules::LINUX,
        &[
            (&["d", "a.txt"], b"a"),
            (&["d", "b.txt"], b"b"),
            (&["k.txt"], b"k"),
        ],
    );
    let id = w.remote.id_at(&["d"]).expect("there");
    w.remote.client_delete(&["d"]);
    w.remote.client_restore(&id);
    e.notify(Event::RemoteHint);
    let before = w.remote.log.len();
    settle(&mut w, &mut e);
    let asked = w.remote.busy_requests_since(before);
    assert!(asked.iter().any(|r| r == "tree"), "listed: {asked:?}");
    assert!(
        !asked.iter().any(|r| r.starts_with("delete") || r == "read"),
        "nothing removed or fetched again: {asked:?}"
    );
    assert_converged(&w, &e);
    assert_eq!(w.fs.read_file(&["d", "a.txt"]).as_deref(), Some(&b"a"[..]));
    assert_eq!(w.fs.read_file(&["d", "b.txt"]).as_deref(), Some(&b"b"[..]));
    assert!(
        e.observe().expect("ok").recovered.is_empty() && w.fs.trash.is_empty(),
        "nothing left the disk"
    );
}

/// Finding 5's sibling: a folder moved out of the home mount's view (into
/// a share on the same storage) and back before the device read either
/// move. The home feed says `gone moved` and then an upsert with `list`;
/// the device holds the folder only as departed, and what is inside it
/// (departed too) gets no upsert of its own. Without the listing, rule 7
/// would remove it from the remote picture and the files from the disk.
#[test]
fn a_folder_moved_out_and_back_between_two_reads_is_listed() {
    let (mut w, mut e) = setup(9106, VolumeRules::LINUX);
    w.remote
        .add_mount("share:1", "share", "home:1", "Team", "ada");
    w.remote.client_write(&["d", "a.txt"], b"a");
    w.remote.client_write(&["d", "b.txt"], b"b");
    w.remote.client_write(&["k.txt"], b"k");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.remote.client_move(&["d"], &["Team", "d"]);
    w.remote.client_move(&["Team", "d"], &["d"]);
    e.notify(Event::RemoteHint);
    let before = w.remote.log.len();
    settle(&mut w, &mut e);
    let asked = w.remote.busy_requests_since(before);
    assert!(
        !asked.iter().any(|r| r.starts_with("delete") || r == "read"),
        "nothing removed or fetched again: {asked:?}"
    );
    assert_converged(&w, &e);
    assert_eq!(w.fs.read_file(&["d", "a.txt"]).as_deref(), Some(&b"a"[..]));
    assert!(
        e.observe().expect("ok").recovered.is_empty() && w.fs.trash.is_empty(),
        "nothing left the disk"
    );
}

/// Finding 2: the root marker was checked only before local removals, so
/// a root emptied (or unmounted) under a running engine sent deletes to
/// Hearth. Same engine, no restart: the scan of the root, the planner and
/// the executor each find the marker gone, and nothing is sent.
#[test]
fn an_emptied_root_under_a_running_engine_sends_no_delete() {
    let (mut w, mut e) = synced(
        9102,
        VolumeRules::LINUX,
        &[(&["a.txt"], b"a"), (&["d", "b.txt"], b"b")],
    );
    w.fs.remove(&[".hearthsync"]);
    w.fs.remove(&["a.txt"]);
    w.fs.remove(&["d"]);
    e.notify(Event::WatcherOverflow);
    let before = w.remote.log.len();
    let at_start = e.observe().expect("ok");
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("ok");
    assert_eq!(
        r,
        Settled::Paused(crate::engine::PauseReason::RootUnavailable)
    );
    // The engine's own I6 check sees the emptied root as missing too
    // (review note 38): nothing planned or stepped that removes.
    let v =
        guarantees::i6_no_deletion_from_missing_root(&at_start, &e.observe().expect("ok"), false);
    assert!(v.is_empty(), "{v:?}");
    let asked = w.remote.busy_requests_since(before);
    assert!(
        !asked
            .iter()
            .any(|r| r.starts_with("delete") || r.starts_with("move")),
        "I6: {asked:?}"
    );
    assert_eq!(w.remote.files().len(), 2);
}

/// Finding 2 at the executor: a removal planned while the root was there,
/// and the root emptied before the removal's request. The step finds the
/// marker gone and pauses with nothing sent; after the person puts the
/// root back, nothing is lost.
#[test]
fn a_root_emptied_after_a_removal_was_planned_sends_nothing() {
    let (mut w, mut e) = synced(
        9103,
        VolumeRules::LINUX,
        &[(&["a.txt"], b"a"), (&["b.txt"], b"b")],
    );
    w.fs.remove(&["a.txt"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    let mut planned = false;
    for _ in 0..100 {
        let _ = step_or_wake(&mut w, &mut e);
        if e.observe()
            .expect("ok")
            .ops
            .iter()
            .any(|o| o.kind == crate::tree::OpKind::DeleteRemote)
        {
            planned = true;
            break;
        }
    }
    assert!(planned, "the removal was journalled");
    let marker =
        w.fs.read_file(&[".hearthsync", "root"])
            .expect("the marker");
    w.fs.remove(&[".hearthsync", "root"]);
    let before = w.remote.log.len();
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("ok");
    assert_eq!(
        r,
        Settled::Paused(crate::engine::PauseReason::RootUnavailable)
    );
    assert!(
        !w.remote
            .busy_requests_since(before)
            .iter()
            .any(|r| r.starts_with("delete")),
        "nothing deleted on Hearth"
    );
    assert_eq!(w.remote.files().len(), 2);
    // The marker back: the root is the one set up, and the person's own
    // removal of a.txt goes on.
    w.fs.write(&[".hearthsync", "root"], &marker);
    e.resume();
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.files().len(), 1);
}

/// A world of `n` synced files at the root, and an engine with these
/// settings.
fn many_synced(
    seed: u64,
    n: usize,
    cfg: crate::config::Config,
) -> (World, Engine<MemStore>, Vec<String>) {
    let names: Vec<String> = (0..n).map(|i| format!("f{i:05}.txt")).collect();
    let mut w = World::new(seed, VolumeRules::LINUX);
    let mut e = Engine::new(new_store(&mut w), cfg).expect("valid settings");
    for nm in &names {
        w.remote.client_write(&[nm.as_str()], nm.as_bytes());
    }
    match run_to_idle(&mut e, &mut w, 2_000_000).expect("ok") {
        Settled::Idle { .. } => {}
        other => panic!("first sync: {other:?}"),
    }
    assert_eq!(w.fs.user_files().len(), n);
    (w, e, names)
}

/// Runs to a settled state, approving every mass-change pause, and checks
/// R1 at every pause: since the last confirmation, beyond what that
/// confirmation approved, no more than the thresholds (50, or a quarter of
/// the mount's `total` files) were removed on Hearth. Returns how many
/// times it asked.
fn approve_until_settled(
    w: &mut World,
    e: &mut Engine<MemStore>,
    total: usize,
    mut approved: usize,
) -> usize {
    let limit = (total / 4).max(50);
    let mut asks = 0;
    let mut at_last_confirmation = w.remote.files().len();
    loop {
        match run_to_idle(e, w, 2_000_000).expect("ok") {
            Settled::Idle { .. } => return asks,
            Settled::Paused(crate::engine::PauseReason::MassChange(v)) => {
                asks += 1;
                // Each question is over the line, so names more than 50
                // of the `total` files, and its answer lets them go: more
                // questions than that is an answer not taken, which must
                // fail here, never loop (the fifth review, N8).
                assert!(
                    asks <= total / 50 + 2,
                    "asked {asks} times for {total} files: an answer was not taken"
                );
                let removed = at_last_confirmation - w.remote.files().len();
                assert!(
                    removed <= approved + limit,
                    "R1: {removed} removed on Hearth since the last confirmation, \
                     which approved {approved}"
                );
                at_last_confirmation = w.remote.files().len();
                approved = v
                    .items
                    .iter()
                    .map(|i| usize::try_from(i.count).expect("a small count"))
                    .sum();
                e.approve_mass_change(v.token);
            }
            other => panic!("{other:?}"),
        }
    }
}

/// Finding 3: the mass-change guard counted one planning pass, and a pass
/// is cut at the operations budget, so with the recommended settings a
/// removal of every file of a mount of more than 4,000 files never asked.
/// Now the count spans passes: it asks before a quarter is gone.
// Short names as the tests use them throughout: `w` the world, `e` the
// engine, and their few short-lived values.
#[allow(clippy::many_single_char_names)]
#[test]
fn a_mass_deletion_larger_than_the_operations_budget_pauses() {
    let n = 4100;
    let (mut w, mut e, names) = many_synced(9104, n, World::config(VolumeRules::LINUX));
    for nm in &names {
        w.fs.remove(&[nm.as_str()]);
    }
    e.notify(Event::WatcherOverflow);
    let r = run_to_idle(&mut e, &mut w, 2_000_000).expect("ok");
    let Settled::Paused(crate::engine::PauseReason::MassChange(v)) = r else {
        panic!(
            "R1: no pause; Hearth has {} of {n} files",
            w.remote.files().len()
        );
    };
    // R1 (R52): the pause comes before the plan's first removal, with the
    // whole plan counted, though it spans five passes of the budget.
    assert_eq!(
        w.remote.files().len(),
        n,
        "R1: {} removed before the question",
        n - w.remote.files().len()
    );
    assert!(v.items.iter().all(|i| i.total == n as u64), "{v:?}");
    let approved = v
        .items
        .iter()
        .map(|i| usize::try_from(i.count).expect("a small count"))
        .sum();
    assert_eq!(approved, n, "{v:?}");
    e.approve_mass_change(v.token);
    let asks = approve_until_settled(&mut w, &mut e, n, approved);
    assert_empty(&w.remote.files());
    assert_eq!(asks, 0, "what was approved is not asked again");
    // R1W: a settle does not end the count; the approval started it again.
    assert!(
        e.store()
            .mass_counts()
            .expect("ok")
            .iter()
            .all(|c| c.count == 0),
        "approved"
    );
}

/// Finding 3 with a small operations budget: passes of 20 removals, each
/// under the absolute threshold of 50, are counted together before the
/// first is journalled (R1, R52), so the question comes before any
/// removal; a stop at the question asks the same again and removes
/// nothing; and after the approval the counting starts again from zero
/// (R1W: from the confirmation, not from a settle).
// Short names as the tests use them throughout: `w` the world, `e` the
// engine, and their few short-lived values.
#[allow(clippy::many_single_char_names)]
#[test]
fn the_mass_change_count_spans_passes_and_stops_and_starts_again_at_approval() {
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.max_ops_in_flight = 20;
    let n = 200;
    let (mut w, mut e, names) = many_synced(9107, n, cfg.clone());
    for nm in &names[..120] {
        w.fs.remove(&[nm.as_str()]);
    }
    e.notify(Event::WatcherOverflow);
    let r = run_to_idle(&mut e, &mut w, 200_000).expect("ok");
    let Settled::Paused(crate::engine::PauseReason::MassChange(first)) = r else {
        panic!(
            "R1: no pause; Hearth has {} of {n} files",
            w.remote.files().len()
        );
    };
    assert_eq!(
        w.remote.files().len(),
        n,
        "nothing removed before the question"
    );
    // A stop at the question: the new engine asks the same, still before
    // any removal.
    let mut e = Engine::new(e.into_store(), cfg).expect("ok");
    let r = run_to_idle(&mut e, &mut w, 200_000).expect("ok");
    let Settled::Paused(crate::engine::PauseReason::MassChange(v)) = r else {
        panic!(
            "R1: no pause; Hearth has {} of {n} files",
            w.remote.files().len()
        );
    };
    assert_eq!(w.remote.files().len(), n);
    assert_eq!(v.items, first.items);
    let approved = v
        .items
        .iter()
        .map(|i| usize::try_from(i.count).expect("a small count"))
        .sum();
    e.approve_mass_change(v.token);
    approve_until_settled(&mut w, &mut e, n, approved);
    assert_eq!(w.remote.files().len(), n - 120);
    assert!(
        e.store()
            .mass_counts()
            .expect("ok")
            .iter()
            .all(|c| c.count == 0)
    );
    // Approved: a later removal of 40 (under the absolute threshold) is
    // counted from the approval and goes through without a question.
    for nm in &names[120..160] {
        w.fs.remove(&[nm.as_str()]);
    }
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_eq!(w.remote.files().len(), n - 160);
}

/// Finding 6: the slow timer planned every listed item again, whatever it
/// was listed for, so an upload refused as `infected` was sent again every
/// hour. Contract 14.2: not again until its content changes; R25: the
/// slow timer retries only what waits for a lock or a quota.
#[test]
fn an_infected_upload_is_not_sent_again_by_the_slow_timer() {
    let (mut w, mut e) = synced(9109, VolumeRules::LINUX, &[(&["k.txt"], b"k")]);
    w.fs.write(&["virus.bin"], b"EICAR");
    w.remote
        .faults
        .push_back(crate::testkit::Fault::RefuseRequest(
            "create_file".into(),
            422,
            "infected".into(),
        ));
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let kinds: Vec<_> = e
        .observe()
        .expect("ok")
        .problems
        .iter()
        .map(|p| p.kind)
        .collect();
    assert!(
        kinds.contains(&crate::tree::ProblemKind::Infected),
        "{kinds:?}"
    );
    let before = w.remote.log.len();
    for _ in 0..3 {
        w.clock.advance(3601 * 1_000_000_000);
        settle(&mut w, &mut e);
    }
    let sent = w.remote.log[before..]
        .iter()
        .filter(|r| *r == "create_file")
        .count();
    assert_eq!(sent, 0, "14.2: not sent again until its content changes");
    // Its content changes: it is tried again, and goes up.
    w.fs.write(&["virus.bin"], b"clean now");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
}

/// Finding 8: a listing's epoch was not compared with the mount's, and was
/// written over it at the last page. Hearth restored between two pages of
/// a `retention` listing (the restored server lacks `e.txt`) then finished
/// as an ordinary listing, and `e.txt` was taken for deleted on Hearth and
/// left the disk. A page under another epoch now starts the resync
/// without the base: what Hearth lacks is uploaded again, nothing removed.
#[test]
fn a_restore_between_two_pages_of_a_listing_removes_nothing() {
    let (mut w, mut e) = synced(
        9108,
        VolumeRules::LINUX,
        &[
            (&["a.txt"], b"a"),
            (&["b.txt"], b"b"),
            (&["c.txt"], b"c"),
            (&["d.txt"], b"d"),
            (&["e.txt"], b"e"),
        ],
    );
    w.remote.limits.page_max = 2;
    // A change after the device's cursor, then its markers expired: the
    // cursor is `retention`-expired and the mount is listed with its base.
    w.remote.client_write(&["z.txt"], b"z");
    w.remote.expire_markers();
    e.notify(Event::RemoteHint);
    let before = w.remote.log.len();
    let mut steps = 0;
    while !w.remote.log[before..].iter().any(|r| r == "tree") {
        if let crate::engine::StepOutcome::Idle { .. } = e.step(&mut w.env()).expect("ok") {
            let _ = e.wait_remote(&mut w.env(), 0);
        }
        steps += 1;
        assert!(
            steps < 2000,
            "the listing starts: {:?}",
            w.remote.busy_requests_since(before)
        );
    }
    w.remote.new_epoch("e2");
    w.remote.dishonest_vanish(&["e.txt"]);
    let start = w.remote.log.len();
    settle(&mut w, &mut e);
    let asked = w.remote.busy_requests_since(start);
    assert!(!asked.iter().any(|r| r.starts_with("delete")), "{asked:?}");
    assert_eq!(w.fs.read_file(&["e.txt"]).as_deref(), Some(&b"e"[..]));
    assert_eq!(w.remote.read_path(&["e.txt"]).as_deref(), Some(&b"e"[..]));
    assert!(
        e.observe().expect("ok").recovered.is_empty() && w.fs.trash.is_empty(),
        "nothing left the disk"
    );
    assert_converged(&w, &e);
}

/// The planner's decision for a share of one file at `shared.txt` (a mount
/// whose root is a file), with no base, given the local and Hearth's hash.
// One fixed set of rows, written out field by field so the test reads as
// the state it sets up; splitting it would hide that state.
#[allow(clippy::too_many_lines)]
fn one_file_share_decision(
    local_hash: Option<Hash>,
    remote_hash: Option<Hash>,
) -> crate::plan::Decision {
    use crate::ids::{Cursor, Etag, FileId, Kind, MountId, NodeId, Perms};
    use crate::names::{LocalName, NameKey};
    use crate::store::Write;
    use crate::tree::{Crypt, LocalRow, MountKind, MountRow, RemoteRow};
    let cfg = World::config(VolumeRules::LINUX);
    let mount = |id: &str, kind: MountKind, root: u64, path: Vec<String>| MountRow {
        id: MountId(id.into()),
        kind,
        storage: format!("{id}:1"),
        epoch: "e1".into(),
        root_remote: RemoteId(format!("r{root}")),
        root_node: NodeId(root),
        local_path: path,
        perms: Perms(31),
        owner: id.into(),
        owner_name: id.into(),
        trash: true,
        versions: true,
        prompt_ask: false,
        selected: true,
        cursor: Some(Cursor("c1".into())),
        listing: None,
        caught_up: true,
        caught_up_round: 1,
    };
    let local = |n: u64, parent: Option<u64>, name: &str, kind: Kind, hash| LocalRow {
        node: NodeId(n),
        parent: parent.map(NodeId),
        name: LocalName(name.as_bytes().to_vec()),
        key: NameKey(name.to_lowercase()),
        kind,
        file_id: FileId {
            volume: 1,
            id: u128::from(n),
        },
        size: 3,
        mtime_ns: 1,
        ctime_ns: 1,
        exec: false,
        hash,
        birth_ns: None,
    };
    let home = mount("home", MountKind::Home, 1, vec![]);
    let share = mount("share", MountKind::Share, 2, vec!["shared.txt".into()]);
    let mut store = MemStore::new();
    store
        .apply(vec![
            Write::PutMount(home.clone()),
            Write::PutMount(share.clone()),
            Write::PutNode(NodeId(1), home.id.clone()),
            Write::PutNode(NodeId(2), share.id.clone()),
            Write::PutLocal(local(1, None, "", Kind::Folder, None)),
            Write::PutLocal(local(2, Some(1), "shared.txt", Kind::File, local_hash)),
            Write::PutRemote(RemoteRow {
                node: NodeId(2),
                id: RemoteId("r2".into()),
                mount: share.id.clone(),
                parent: None,
                name: "shared.txt".into(),
                kind: Kind::File,
                size: 3,
                mtime_us: 1,
                etag: Some(Etag("e".into())),
                hash: remote_hash,
                exec: false,
                seq: 1,
                crypt: Crypt::None,
                departed: None,
                listed: 0,
                source: crate::tree::RowSource::Feed,
            }),
        ])
        .expect("rows");
    let mounts = [(home.id.clone(), home), (share.id.clone(), share)].into();
    let none = BTreeSet::new();
    let problems = BTreeMap::new();
    let ignore = crate::ignore::IgnoreRules::new(&cfg.ignore).0;
    let next = std::cell::Cell::new(10);
    let no_ignored = BTreeMap::new();
    let planner = crate::plan::Planner::new(
        &store,
        &cfg,
        &mounts,
        &none,
        &none,
        &none,
        &ignore,
        &no_ignored,
        BTreeSet::new(),
        &none,
        250,
        &problems,
        &none,
        NodeId(1),
        &next,
        BTreeMap::new(),
        0,
    );
    let rec = store.node(NodeId(2)).expect("ok").expect("there");
    assert!(rec.synced.is_none());
    planner.plan(NodeId(2)).expect("planned")
}

/// Finding 11: a file at a mount's root (a share of one file) with no base
/// was adopted when both hashes were unknown, so a later local hash made
/// an edit against a base with no content, uploaded over a content the
/// device never compared (R27's second rule, I3). Adopted only on two
/// known, equal hashes.
#[test]
fn a_one_file_share_is_never_adopted_on_two_unknown_hashes() {
    use crate::plan::Decision;
    use crate::tree::OpKind;
    let h = Hash::of(b"abc");
    assert!(
        matches!(one_file_share_decision(None, None), Decision::NotReady),
        "not adopted before the local file is hashed"
    );
    assert!(matches!(
        one_file_share_decision(None, Some(h)),
        Decision::NotReady
    ));
    match one_file_share_decision(Some(h), None) {
        Decision::Op(op) => assert_eq!(op.kind, OpKind::Download, "compared through the swap"),
        other => panic!("{other:?}"),
    }
    assert!(
        matches!(
            one_file_share_decision(Some(h), Some(h)),
            Decision::Record(_)
        ),
        "two known, equal hashes: adopted"
    );
}

/// A synced `f.txt` edited on both sides: the download of Hearth's edit
/// will swap the local edit out and examine it.
fn edited_on_both_sides(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["f.txt"], b"base")]);
    w.remote.client_write(&["f.txt"], b"edited on Hearth");
    w.fs.write(&["f.txt"], b"local edit");
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    (w, e)
}

/// Steps until a download reached its verified point.
fn step_to_verified(w: &mut World, e: &mut Engine<MemStore>) {
    for _ in 0..BOUND {
        if e.observe()
            .expect("ok")
            .ops
            .iter()
            .any(|o| o.kind == crate::tree::OpKind::Download && o.state == "Verified")
        {
            return;
        }
        assert_eq!(
            e.step(&mut w.env()).expect("ok"),
            crate::engine::StepOutcome::Worked
        );
    }
    panic!("no download reached its verified point");
}

/// Finding 10: a crash right after a download's swap leaves the person's
/// unsynced edit under the operation's temporary name; the database is
/// then lost, so the operation numbers start again; at the next start the
/// temp folder cannot be read once. The adoption of orphans gave up for
/// good, and a new download truncated the edit under the same temporary
/// name. Now the adoption stays pending, no download starts meanwhile,
/// and the edit is found.
#[test]
fn an_unreadable_temp_folder_after_a_lost_database_never_costs_an_edit() {
    let seed = 9110;
    // The call index of the swap, from a run without faults.
    let swap_at = {
        let (mut w0, mut e0) = edited_on_both_sides(seed);
        step_to_verified(&mut w0, &mut e0);
        let _ = e0.step(&mut w0.env()).expect("ok");
        w0.fs
            .calls
            .iter()
            .position(|c| *c == "exchange")
            .expect("a swap")
    };
    // The scene to the new life's settle; with `fail_list`, that call of
    // the new life (its first folder read) fails once. Returns the world
    // and the index of the new life's first folder read.
    let scene = |fail_list: Option<usize>| {
        let (mut w, mut e) = edited_on_both_sides(seed);
        w.fs.fail_at = Some((swap_at + 1, crate::fs::FsError::Io("cut".into())));
        step_to_verified(&mut w, &mut e);
        let _ = e.step(&mut w.env()).expect("ok");
        assert!(w.fs.fail_at.is_none(), "the crash point was met");
        assert!(!w.fs.user_files().values().any(|b| b == b"local edit"));
        drop(e);
        for i in 0..6 {
            w.remote.client_write(
                &[format!("n{i}.txt").as_str()],
                format!("new {i}").as_bytes(),
            );
        }
        let start = w.fs.calls.len();
        if let Some(k) = fail_list {
            w.fs.fail_at = Some((k, crate::fs::FsError::Io("unreadable once".into())));
        }
        let mut e = Engine::new(new_store(&mut w), World::config(VolumeRules::LINUX)).expect("ok");
        // An unreadable temp folder pauses (finding 10 as ruled); the
        // person's resume reads it again.
        loop {
            match run_to_idle(&mut e, &mut w, BOUND).expect("no store failure") {
                Settled::Idle { .. } => break,
                Settled::Paused(crate::engine::PauseReason::TempFolderUnreadable(_)) => e.resume(),
                other => panic!("did not settle: {other:?}"),
            }
        }
        let first_list = start
            + w.fs.calls[start..]
                .iter()
                .position(|c| *c == "list_dir")
                .expect("a folder read");
        (w, first_list)
    };
    let (_, first_list) = scene(None);
    let (w, _) = scene(Some(first_list));
    assert!(w.fs.fail_at.is_none(), "the temp folder's read failed once");
    assert!(
        w.fs.files()
            .iter()
            .any(|f| f.hash == Hash::of(b"local edit")),
        "R17: an unexamined file destroyed"
    );
    for i in 0..6 {
        assert!(w.fs.exists(&[format!("n{i}.txt").as_str()]));
    }
}

/// Finding 10, as the lead ruled it: a temporary folder that cannot be
/// read at a start pauses the engine with the reason, and nothing is
/// downloaded or removed meanwhile; once it can be read, `resume()` takes
/// in what an earlier life left there (the person's edit, after a crash
/// in the swap's window and a lost database) into `recovered/`.
#[test]
fn f10_an_unreadable_temp_folder_pauses_with_the_reason() {
    let seed = 9112;
    let swap_at = {
        let (mut w0, mut e0) = edited_on_both_sides(seed);
        step_to_verified(&mut w0, &mut e0);
        let _ = e0.step(&mut w0.env()).expect("ok");
        w0.fs
            .calls
            .iter()
            .position(|c| *c == "exchange")
            .expect("a swap")
    };
    let (mut w, mut e) = edited_on_both_sides(seed);
    w.fs.fail_at = Some((swap_at + 1, crate::fs::FsError::Io("cut".into())));
    step_to_verified(&mut w, &mut e);
    let _ = e.step(&mut w.env()).expect("ok");
    drop(e);
    w.remote.client_write(&["n.txt"], b"new");
    w.fs.denied = vec![crate::fs::layout::tmp_dir()];
    let mut e = Engine::new(new_store(&mut w), World::config(VolumeRules::LINUX)).expect("ok");
    match run_to_idle(&mut e, &mut w, BOUND).expect("no store failure") {
        Settled::Paused(crate::engine::PauseReason::TempFolderUnreadable(why)) => {
            assert!(why.contains("temporary folder"), "{why}");
        }
        other => panic!("finding 10: no pause, {other:?}"),
    }
    assert!(!w.fs.exists(&["n.txt"]), "nothing downloaded while paused");
    w.fs.denied.clear();
    e.resume();
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["n.txt"]));
    let obs = e.observe().expect("ok");
    assert_eq!(obs.recovered.len(), 1, "{:?}", obs.recovered);
    assert!(
        w.fs.files()
            .iter()
            .any(|f| f.hash == Hash::of(b"local edit")
                && f.path.display().starts_with(".hearthsync/recovered/")),
        "the edit is kept"
    );
}

/// Finding 9: a local removal planned from a `trashed` marker ran after
/// the entry was restored with other content, took the file off the disk
/// all the same and recorded "a current file has it" for bytes no current
/// file held. The removal now names Hearth's side as planned (no entry),
/// and the step hands the node back to the planner when it is not.
#[test]
fn a_removal_planned_before_the_entry_came_back_is_planned_again() {
    let (mut w, mut e) = setup(9111, VolumeRules::LINUX);
    w.remote.home_mut().versions = false;
    w.remote.client_write(&["a.txt"], b"old content");
    settle(&mut w, &mut e);
    let id = w.remote.id_at(&["a.txt"]).expect("there");
    w.remote.client_delete(&["a.txt"]);
    e.notify(Event::RemoteHint);
    let mut planned = false;
    for _ in 0..200 {
        if e.observe()
            .expect("ok")
            .ops
            .iter()
            .any(|o| o.kind == crate::tree::OpKind::DeleteLocal)
        {
            planned = true;
            break;
        }
        if let crate::engine::StepOutcome::Idle { .. } = e.step(&mut w.env()).expect("ok") {
            let _ = e.wait_remote(&mut w.env(), 0);
        }
    }
    assert!(planned, "the removal was journalled and has not run");
    w.remote.client_restore(&id);
    w.remote.client_write(&["a.txt"], b"new content");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["a.txt"]).as_deref(),
        Some(&b"new content"[..])
    );
    // Finding 9's basis under R52 (T10c): the old content is in no current
    // file and in no version (the mount keeps none, and the restore took it
    // out of Hearth's trash), so the replace put it in the computer's trash;
    // nothing rests on a record that it was "a current file" any more.
    assert!(
        w.fs.trash.iter().any(|t| t.bytes == b"old content"),
        "{:?}",
        w.fs.trash
    );
    assert!(!w.remote.keeps(&crate::ids::Hash::of(b"old content")));
    assert_nothing_lost(&w, &[b"old content"]);
}

/// Steps until an operation of this kind is journalled (planned, not yet
/// run to its end).
fn step_until_planned(w: &mut World, e: &mut Engine<MemStore>, kind: crate::tree::OpKind) {
    for _ in 0..BOUND {
        if e.observe().expect("ok").ops.iter().any(|o| o.kind == kind) {
            return;
        }
        if let crate::engine::StepOutcome::Idle { .. } = e.step(&mut w.env()).expect("ok") {
            let _ = e.wait_remote(&mut w.env(), 0);
        }
    }
    panic!("no {kind:?} was planned");
}

/// The person renames on the device, and the watcher says so.
fn rename_on_device(w: &mut World, e: &mut Engine<MemStore>, from: &[&str], to: &[&str]) {
    w.fs.rename(from, to);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
}

/// The end-to-end kill stage's lost file: a new file's upload planned at
/// `a.txt`, renamed by the person to `b.txt` before the upload ran. The
/// base was written at `b.txt` while Hearth had `a.txt`, and the next plan
/// took Hearth's place for a move made there and renamed the person's file
/// back. The base is now the place sent; the rename goes to Hearth.
#[test]
fn a_rename_between_planning_and_a_new_files_upload_is_kept() {
    let (mut w, mut e) = synced(9120, VolumeRules::LINUX, &[(&["k.txt"], b"k")]);
    w.fs.write(&["a.txt"], b"new");
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    step_until_planned(&mut w, &mut e, crate::tree::OpKind::UploadNew);
    rename_on_device(&mut w, &mut e, &["a.txt"], &["b.txt"]);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["a.txt"]), "the person's rename was undone");
    assert_eq!(w.fs.read_file(&["b.txt"]).as_deref(), Some(&b"new"[..]));
    assert_eq!(w.remote.read_path(&["b.txt"]).as_deref(), Some(&b"new"[..]));
}

/// The same fault for a replace: an edit's upload planned at `a.txt`, the
/// file renamed to `b.txt` before it ran.
#[test]
fn a_rename_between_planning_and_a_replace_is_kept() {
    let (mut w, mut e) = synced(9121, VolumeRules::LINUX, &[(&["a.txt"], b"old")]);
    w.fs.write(&["a.txt"], b"edited");
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    step_until_planned(&mut w, &mut e, crate::tree::OpKind::Upload);
    rename_on_device(&mut w, &mut e, &["a.txt"], &["b.txt"]);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["a.txt"]), "the person's rename was undone");
    assert_eq!(
        w.remote.read_path(&["b.txt"]).as_deref(),
        Some(&b"edited"[..])
    );
}

/// The same fault for a move on Hearth: `a.txt` renamed to `b.txt`, the
/// move planned, and renamed again to `c.txt` before the move's answer is
/// taken in. The base took the local row's place at answer time.
#[test]
fn a_second_rename_before_a_move_on_hearth_runs_is_kept() {
    let (mut w, mut e) = synced(9122, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    rename_on_device(&mut w, &mut e, &["a.txt"], &["b.txt"]);
    step_until_planned(&mut w, &mut e, crate::tree::OpKind::MoveRemote);
    rename_on_device(&mut w, &mut e, &["b.txt"], &["c.txt"]);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.fs.user_files().keys().collect::<Vec<_>>(), vec!["c.txt"]);
}

/// The same fault for a folder made on Hearth: `d` made, renamed to `e`
/// before the folder's creation was answered.
#[test]
fn a_rename_between_planning_and_a_folders_creation_is_kept() {
    let (mut w, mut e) = synced(9123, VolumeRules::LINUX, &[(&["k.txt"], b"k")]);
    w.fs.mkdir_all(&["d"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    step_until_planned(&mut w, &mut e, crate::tree::OpKind::MkdirRemote);
    rename_on_device(&mut w, &mut e, &["d"], &["e"]);
    w.fs.write(&["e", "x.txt"], b"x");
    e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
        "e",
    ])));
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["d"]), "the person's rename was undone");
    assert_eq!(
        w.remote.read_path(&["e", "x.txt"]).as_deref(),
        Some(&b"x"[..])
    );
}

/// The same fault for a download over a synced file: Hearth's edit of
/// `a.txt` planned for download, the file renamed on the device to
/// `b.txt` before the swap. A download moves nothing: the base stays at
/// the agreed place, and the rename goes to Hearth.
#[test]
fn a_rename_between_planning_and_a_download_is_kept() {
    let (mut w, mut e) = synced(9124, VolumeRules::LINUX, &[(&["a.txt"], b"old")]);
    w.remote.client_write(&["a.txt"], b"from Hearth");
    e.notify(Event::RemoteHint);
    step_until_planned(&mut w, &mut e, crate::tree::OpKind::Download);
    rename_on_device(&mut w, &mut e, &["a.txt"], &["b.txt"]);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["a.txt"]), "the person's rename was undone");
    assert_eq!(
        w.remote.read_path(&["b.txt"]).as_deref(),
        Some(&b"from Hearth"[..])
    );
}

/// The open fault of 8fabad3, found by the property that changes the disk
/// during a sync: the person deletes the folder `b`, the engine's read of
/// the root marks it missing, and the person makes `b/f.txt` again before
/// the missing items are settled. The next read found the new `b` by its
/// name (the scan's rule 2) but left the node marked missing, so the
/// settle removed its picture and its file's, the folder's delete went to
/// Hearth, and the new file stayed on the device alone. A node a read
/// finds is no longer missing.
#[test]
fn a_folder_deleted_and_made_again_before_the_settle_is_kept() {
    let (mut w, mut e) = synced(
        9130,
        VolumeRules::LINUX,
        &[(&["b", "f.txt"], b"first"), (&["k.txt"], b"k")],
    );
    w.fs.remove(&["b"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    // One step: the root is read and `b` is marked missing, not settled.
    let _ = e.step(&mut w.env()).expect("ok");
    let b = e
        .observe()
        .expect("ok")
        .nodes
        .iter()
        .find(|n| n.local_path == Some(crate::names::LocalPath::from_strs(&["b"])))
        .map(|n| n.node);
    assert!(b.is_some(), "the read only marks `b` missing");
    w.fs.write(&["b", "f.txt"], b"second");
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.remote.read_path(&["b", "f.txt"]).as_deref(),
        Some(&b"second"[..])
    );
    assert!(
        !w.remote.log.iter().any(|r| r == "delete_folder"),
        "no delete of the folder the person made again: {:?}",
        w.remote.log
    );
    assert_nothing_lost(&w, &[b"second", b"k"]);
}

/// Finding 16: the test kit's Hearth counted a content once trashed or
/// made a version as held for ever, also after a restore and a replace
/// on a mount without versions, so the core's I1 check could not see a
/// proof that ran out. What it holds is now what its files, its versions
/// and its trash hold at that moment.
#[test]
fn the_test_kits_hearth_holds_only_what_is_there_now() {
    let mut w = World::new(9131, VolumeRules::LINUX);
    w.remote.home_mut().versions = false;
    let old = Hash::of(b"old content");
    w.remote.client_write(&["a.txt"], b"old content");
    let id = w.remote.id_at(&["a.txt"]).expect("there");
    w.remote.client_delete(&["a.txt"]);
    assert!(w.remote.keeps(&old), "in the trash");
    // Restored and replaced without versions: the old content is gone.
    w.remote.client_restore(&id);
    w.remote.client_write(&["a.txt"], b"new content");
    assert!(!w.remote.keeps(&old));
    assert!(!w.remote.all_hashes().contains(&old));
    // With versions: a version, which goes to the trash with its entry
    // and leaves when the trash is emptied.
    w.remote.home_mut().versions = true;
    w.remote.client_write(&["b.txt"], b"first");
    w.remote.client_write(&["b.txt"], b"second");
    let first = Hash::of(b"first");
    assert!(w.remote.keeps(&first), "a version");
    w.remote.client_delete(&["b.txt"]);
    assert!(w.remote.keeps(&first), "in the trash with its entry");
    w.remote.empty_trash();
    assert!(!w.remote.all_hashes().contains(&first));
    assert!(!w.remote.all_hashes().contains(&Hash::of(b"second")));
}

/// The person's change after a creation whose answer a stop lost.
#[derive(Clone, Copy)]
enum AfterLostCreate {
    Delete,
    Rename,
    Edit,
}

/// The lead's kill stage, F1: a new file's create reached Hearth, the
/// device stopped before the answer, and the person then removed (or
/// renamed, or edited) the file. After the restart the entry Hearth made
/// was taken for somebody else's new file and downloaded: a file the
/// person deleted came back. The creation is now settled first (8.5, the
/// own write met again): the entry is the device's own, paired with its
/// node, and the person's change is then sent to it.
fn a_lost_create_answer_then(change: AfterLostCreate, seed: u64) {
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["k.txt"], b"k")]);
    w.fs.write(&["a.txt"], b"new file");
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    // The create takes effect on Hearth; its answer is lost, and the
    // device stops before it hears anything more.
    let store = lose_answer_and_stop(&mut w, e, "create_file");
    assert!(
        w.remote.read_path(&["a.txt"]).is_some(),
        "the create took effect"
    );
    match change {
        AfterLostCreate::Delete => w.fs.remove(&["a.txt"]),
        AfterLostCreate::Rename => w.fs.rename(&["a.txt"], &["b.txt"]),
        AfterLostCreate::Edit => w.fs.write(&["a.txt"], b"edited"),
    }
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    let restart = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let sent = &w.remote.log[restart..];
    assert!(
        !sent.iter().any(|r| r == "read"),
        "the device's own file is not fetched back: {sent:?}"
    );
    match change {
        AfterLostCreate::Delete => {
            assert!(!w.fs.exists(&["a.txt"]), "the deleted file came back");
            assert!(w.remote.read_path(&["a.txt"]).is_none());
            assert!(w.remote.keeps(&Hash::of(b"new file")), "in Hearth's trash");
        }
        AfterLostCreate::Rename => {
            assert!(!w.fs.exists(&["a.txt"]));
            assert_eq!(
                w.remote.read_path(&["b.txt"]).as_deref(),
                Some(&b"new file"[..])
            );
            assert!(w.remote.read_path(&["a.txt"]).is_none());
        }
        AfterLostCreate::Edit => {
            assert_eq!(
                w.remote.read_path(&["a.txt"]).as_deref(),
                Some(&b"edited"[..])
            );
            assert!(
                e.observe().expect("ok").nodes.len() == 3,
                "no conflict copy of the device's own content"
            );
        }
    }
}

#[test]
fn a_file_deleted_after_its_create_answer_was_lost_stays_deleted() {
    a_lost_create_answer_then(AfterLostCreate::Delete, 9140);
}

#[test]
fn a_file_renamed_after_its_create_answer_was_lost_is_moved_on_hearth() {
    a_lost_create_answer_then(AfterLostCreate::Rename, 9141);
}

#[test]
fn a_file_edited_after_its_create_answer_was_lost_is_uploaded_to_its_entry() {
    a_lost_create_answer_then(AfterLostCreate::Edit, 9142);
}

/// Steps until the request named `req` has been sent once since the log
/// stood at `before`, its effect made on Hearth and its answer lost; then
/// the engine is dropped (a stop) and its store returned.
fn lose_answer_and_stop(w: &mut World, mut e: Engine<MemStore>, req: &str) -> MemStore {
    let before = w.remote.log.len();
    w.remote
        .faults
        .push_back(crate::testkit::remote::Fault::LostAfter);
    for _ in 0..BOUND {
        if w.remote.log[before..].iter().any(|r| r == req) {
            return e.into_store();
        }
        let _ = e.step(&mut w.env()).expect("ok");
    }
    panic!("no {req} was sent: {:?}", &w.remote.log[before..]);
}

/// F1 for a folder: its creation reached Hearth, the answer was lost to a
/// stop, and the person removed the folder: it is not made again on the
/// device; it leaves Hearth.
#[test]
fn a_folder_deleted_after_its_mkdir_answer_was_lost_stays_deleted() {
    let (mut w, mut e) = synced(9143, VolumeRules::LINUX, &[(&["k.txt"], b"k")]);
    w.fs.mkdir_all(&["d"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    let store = lose_answer_and_stop(&mut w, e, "make_folder");
    assert!(w.remote.id_at(&["d"]).is_some(), "the folder was made");
    w.fs.remove(&["d"]);
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(
        !w.fs.exists(&["d"]),
        "the folder the person removed came back"
    );
    assert!(w.remote.id_at(&["d"]).is_none());
}

/// The same, renamed: Hearth's folder takes the person's new name; no
/// second folder is made on either side. (The folder holds a file, by
/// which the scanner knows the renamed folder as the same one, 3.4 rule
/// 3; an empty folder renamed while the engine was stopped is found as a
/// new folder, and the old one leaves Hearth.)
#[test]
fn a_folder_renamed_after_its_mkdir_answer_was_lost_is_moved_on_hearth() {
    let (mut w, mut e) = synced(9144, VolumeRules::LINUX, &[(&["k.txt"], b"k")]);
    w.fs.write(&["d", "x.txt"], b"x");
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    let store = lose_answer_and_stop(&mut w, e, "make_folder");
    let id = w.remote.id_at(&["d"]).expect("the folder was made");
    w.fs.rename(&["d"], &["e"]);
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["d"]));
    assert_eq!(w.remote.id_at(&["e"]), Some(id), "the same entry, renamed");
}

/// A move on Hearth whose answer a stop lost, then a second rename by the
/// person: the second rename is sent; Hearth's place (the first rename,
/// made by this device) does not win over it (3.5, C).
#[test]
fn a_rename_after_a_moves_answer_was_lost_is_kept() {
    let (mut w, mut e) = synced(
        9145,
        VolumeRules::LINUX,
        &[(&["a.txt"], b"a"), (&["k.txt"], b"k")],
    );
    rename_on_device(&mut w, &mut e, &["a.txt"], &["b.txt"]);
    let store = lose_answer_and_stop(&mut w, e, "move");
    assert!(
        w.remote.read_path(&["b.txt"]).is_some(),
        "the move was made"
    );
    w.fs.rename(&["b.txt"], &["c.txt"]);
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["c.txt"]).as_deref(),
        Some(&b"a"[..]),
        "the person's rename was undone"
    );
    assert_eq!(w.remote.read_path(&["c.txt"]).as_deref(), Some(&b"a"[..]));
}

/// The folders of the lead's kill stage, F2, by their roles: `a` (the old
/// top folder) holds `b/c/d`; `d` holds `e/f`; `f` holds `g/h`, and `h`
/// a file. Returns the world and an engine with all of it synced.
fn nested_for_f2(seed: u64) -> (World, Engine<MemStore>) {
    synced(
        seed,
        VolumeRules::LINUX,
        &[
            (&["a", "b", "c", "d", "e", "f", "g", "h", "x.txt"], b"x"),
            (&["a", "b", "c", "k.txt"], b"k"),
        ],
    )
}

/// The three moves of F2, in the person's order: a deep folder taken out
/// to the top (`f` becomes `top`); an ancestor of its old place put inside
/// it (`d` becomes `top/g/h/d2`); the old top folder put inside it too
/// (`a` becomes `top/a2`).
const F2_MOVES: [(&[&str], &[&str]); 3] = [
    (&["a", "b", "c", "d", "e", "f"], &["top"]),
    (&["a", "b", "c", "d"], &["top", "g", "h", "d2"]),
    (&["a"], &["top", "a2"]),
];

/// The tree both sides must end with after the three moves.
fn assert_f2_end(w: &World, e: &Engine<MemStore>) {
    assert_converged(w, e);
    let stuck: Vec<_> = e
        .observe()
        .expect("ok")
        .problems
        .into_iter()
        .filter(|p| p.kind == crate::tree::ProblemKind::Stuck)
        .collect();
    assert!(stuck.is_empty(), "{stuck:?}");
    assert!(
        !w.fs.exists(&["a"]),
        "a folder the person moved away was made again"
    );
    assert_eq!(
        w.remote.read_path(&["top", "g", "h", "x.txt"]).as_deref(),
        Some(&b"x"[..])
    );
    assert_eq!(
        w.remote
            .read_path(&["top", "a2", "b", "c", "k.txt"])
            .as_deref(),
        Some(&b"k"[..])
    );
    assert!(w.remote.id_at(&["top", "g", "h", "d2", "e"]).is_some());
}

/// F2 from the lead's kill stage: the three moves made before the engine
/// reads any of them. They ended `Stuck` ("waiting for another item that
/// cannot change"), the old top folder was never moved on Hearth, and
/// folders the person had moved away were made again on the device. A
/// plan exists: moves on Hearth in an order that never puts a folder
/// inside itself (`f` out first, then `d` into it, then `a`).
#[test]
fn nested_folder_moves_out_and_back_in_are_sent_in_an_order_that_exists() {
    let (mut w, mut e) = nested_for_f2(9150);
    for (from, to) in F2_MOVES {
        w.fs.rename(from, to);
    }
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    settle(&mut w, &mut e);
    assert_f2_end(&w, &e);
}

/// F2 with the engine's steps between the person's moves: after each
/// move, a few steps, so the moves meet plans at every stage.
#[test]
fn nested_folder_moves_with_steps_between_them_are_sent() {
    for steps in [1usize, 2, 3, 5, 8, 13] {
        let (mut w, mut e) = nested_for_f2(9151);
        for (from, to) in F2_MOVES {
            // A watcher tells both folders: the one left and the one
            // entered.
            rename_on_device(&mut w, &mut e, from, to);
            let entered = crate::names::LocalPath::from_strs(&to[..to.len() - 1]);
            e.notify(Event::FolderChanged(entered));
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("ok");
            }
        }
        settle(&mut w, &mut e);
        assert_f2_end(&w, &e);
    }
}

/// The open circle of 389cfcf (`props::regression_folders_moved_into_new_
/// folders_of_their_old_names`), driven without counting steps: the
/// person moves `b` into `a`, makes a new `b`, moves `a` into it and makes
/// a new `a`. Read by name first (3.4, rule 2), the new folders keep the
/// old nodes' names, so the old `b` (now `b/moved/moved`) waits for
/// `b/moved` to be made on Hearth, that for the new `b`, and the new `b`
/// for the old one to leave its name on Hearth: a circle across Hearth's
/// side, which ended every member `Stuck`. The old `b` now steps aside on
/// Hearth under R53's transient name, and moves on once its folder exists.
/// The later moves come after 0 to 7 steps of the engine; every run must
/// converge, and at least one must have met the circle.
#[test]
fn folders_moved_into_new_folders_of_their_old_names_step_aside_on_hearth() {
    let mut asides = Vec::new();
    for steps in 0..8 {
        let (mut w, mut e) = synced(
            9160,
            VolumeRules::LINUX,
            &[(&["a", "f.txt"], b"a1"), (&["b", "f.txt"], b"b1")],
        );
        rename_on_device(&mut w, &mut e, &["b"], &["a", "moved"]);
        e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
            "a",
        ])));
        for _ in 0..steps {
            let _ = e.step(&mut w.env()).expect("ok");
        }
        w.fs.write(&["b", "f.txt"], b"b2");
        w.fs.rename(&["a"], &["b", "moved"]);
        w.fs.write(&["a", "f.txt"], b"a2");
        e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
        let mut aside_seen = false;
        for _ in 0..400 {
            let _ = e.step(&mut w.env()).expect("ok");
            aside_seen |= w
                .remote
                .files()
                .keys()
                .any(|p| p.starts_with("b (swap ") && p.ends_with("/f.txt"));
        }
        settle(&mut w, &mut e);
        let obs = e.observe().expect("ok");
        assert!(obs.problems.is_empty(), "steps {steps}: {:?}", obs.problems);
        assert_eq!(w.fs.user_files(), w.remote.files(), "steps {steps}");
        assert_eq!(
            w.remote.files().keys().cloned().collect::<Vec<_>>(),
            ["a/f.txt", "b/f.txt", "b/moved/f.txt", "b/moved/moved/f.txt"],
            "steps {steps}"
        );
        if aside_seen {
            asides.push(steps);
        }
    }
    // The circle forms when the first move is planned but not yet sent
    // (two or three steps in); the scene must meet it.
    assert!(!asides.is_empty(), "the circle was met and broken");
}

/// Steps the engine until the journal holds an operation of `kind` whose
/// target name is `name` (and, when given, that has reached `state`).
fn step_until_op(
    w: &mut World,
    e: &mut Engine<MemStore>,
    kind: crate::tree::OpKind,
    name: &str,
    state: Option<crate::tree::OpState>,
) {
    for _ in 0..200 {
        let found = e.store().ops().expect("ok").iter().any(|o| {
            o.kind == kind
                && o.target_name.as_deref() == Some(name)
                && state.is_none_or(|s| o.state == s)
        });
        if found {
            return;
        }
        let _ = e.step(&mut w.env()).expect("ok");
    }
    panic!("no {kind:?} for {name} was planned");
}

/// F3 from the lead's kill stage: a folder's `MkdirLocal`, planned from
/// Hearth's picture, ran after the feed had brought the folder's removal.
/// The folder made on disk had no base, was taken for the person's new
/// folder, and was made again on Hearth (with the folder above it), so
/// folders deleted on Hearth came back, empty, everywhere. The step now
/// checks that Hearth's picture still holds the entry where it goes, and
/// is planned again otherwise.
#[test]
fn a_folder_removed_on_hearth_between_its_plan_and_its_mkdir_is_not_made() {
    let (mut w, mut e) = synced(9170, VolumeRules::LINUX, &[(&["k.txt"], b"k")]);
    w.remote.client_mkdir(&["d"]);
    w.remote.client_mkdir(&["d", "sub"]);
    e.notify(Event::RemoteHint);
    step_until_op(&mut w, &mut e, crate::tree::OpKind::MkdirLocal, "sub", None);
    assert!(w.fs.exists(&["d"]), "the folder above was made first");
    w.remote.client_delete(&["d"]);
    e.notify(Event::RemoteHint);
    let before = w.remote.log.len();
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["d"]), "neither folder stays on the device");
    assert!(
        !w.remote.log[before..].iter().any(|r| r == "make_folder"),
        "nothing is made on Hearth: {:?}",
        &w.remote.log[before..]
    );
    assert!(w.remote.id_at(&["d"]).is_none());
    let problems = e.observe().expect("ok").problems;
    assert!(problems.is_empty(), "{problems:?}");
}

/// F3 for a file: the removal arrives between a download's plan and its
/// first step, and between two of its reads. The file is never shown on
/// the device, and nothing is sent to Hearth.
#[test]
fn a_file_removed_on_hearth_during_its_download_is_never_shown() {
    for state in [None, Some(crate::tree::OpState::Transferring)] {
        let (mut w, mut e) = synced(9171, VolumeRules::LINUX, &[(&["k.txt"], b"k")]);
        w.remote.client_mkdir(&["d"]);
        w.remote.client_write(&["d", "f.txt"], &vec![7u8; 300_000]);
        e.notify(Event::RemoteHint);
        step_until_op(
            &mut w,
            &mut e,
            crate::tree::OpKind::Download,
            "f.txt",
            state,
        );
        w.remote.client_delete(&["d"]);
        e.notify(Event::RemoteHint);
        let before = w.remote.log.len();
        for _ in 0..200 {
            assert!(!w.fs.exists(&["d", "f.txt"]), "{state:?}: never shown");
            let _ = e.step(&mut w.env()).expect("ok");
        }
        settle(&mut w, &mut e);
        assert!(!w.fs.exists(&["d"]), "{state:?}");
        assert!(
            !w.remote.log[before..]
                .iter()
                .any(|r| r == "make_folder" || r == "create_file"),
            "{state:?}: {:?}",
            &w.remote.log[before..]
        );
        let problems = e.observe().expect("ok").problems;
        assert!(problems.is_empty(), "{problems:?}");
    }
}

/// The folders each F2 move leaves and enters, as a watcher names them.
fn f2_left_and_entered(
    from: &[&str],
    to: &[&str],
) -> (crate::names::LocalPath, crate::names::LocalPath) {
    (
        crate::names::LocalPath::from_strs(&from[..from.len() - 1]),
        crate::names::LocalPath::from_strs(&to[..to.len() - 1]),
    )
}

/// Whether Hearth was asked to delete anything since `from` in its log.
fn deletes_sent(w: &World, from: usize) -> Vec<String> {
    w.remote.log[from..]
        .iter()
        .filter(|r| r.starts_with("delete_"))
        .cloned()
        .collect()
}

/// Seen while writing F2's test (docs/progress.md): a watcher tells the
/// two folders of a move through a debounce, so the news of the folder a
/// moved item entered can come after the folder it left was read. The
/// F2 moves are told that way: each first with a hint for the folder
/// left alone (for the last move, a hint for the root alone, while `a`
/// went into `top`, which is unchanged at the root), the engine steps
/// thirty times, and only then the folder entered is told. Before the
/// missing item was held unconfirmed, the root's read settled `a` as
/// deleted and its delete went to Hearth before `top` was read. Now
/// nothing is deleted, every move is found as one, and the end is F2's.
#[test]
fn f2_with_a_hint_for_the_root_alone_deletes_nothing_before_the_folder_entered_is_told() {
    let (mut w, mut e) = nested_for_f2(9170);
    let before = w.remote.log.len();
    for (from, to) in F2_MOVES {
        let (left, entered) = f2_left_and_entered(from, to);
        w.fs.rename(from, to);
        e.notify(Event::FolderChanged(left));
        for _ in 0..30 {
            let _ = e.step(&mut w.env()).expect("ok");
        }
        // Within the watcher's gathering: less than the quiet period.
        w.clock.advance(3_000_000_000);
        assert_eq!(deletes_sent(&w, before), Vec::<String>::new());
        e.notify(Event::FolderChanged(entered));
    }
    settle(&mut w, &mut e);
    assert_f2_end(&w, &e);
    assert_eq!(deletes_sent(&w, before), Vec::<String>::new());
}

/// The other end of the quiet rule: an item gone from its folder with
/// no news of any other folder is confirmed gone once the quiet period
/// has passed, and only then is its delete sent. (Here the person had
/// moved it into an unchanged folder and the watcher never said so: the
/// next full scan finds it there as new, and nothing is lost: Hearth's
/// trash holds the old entry.)
#[test]
fn an_item_missing_with_no_other_news_is_deleted_only_after_the_quiet_period() {
    let (mut w, mut e) = synced(
        9171,
        VolumeRules::LINUX,
        &[(&["a", "f.txt"], b"f"), (&["top", "k.txt"], b"k")],
    );
    let before = w.remote.log.len();
    w.fs.rename(&["a"], &["top", "a"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    let quiet_ns = 10_000_000_000;
    let start = w.clock.now_ns();
    for _ in 0..200 {
        if let crate::engine::StepOutcome::Idle { wake_at } = e.step(&mut w.env()).expect("ok") {
            assert_eq!(
                wake_at,
                Some(start + quiet_ns),
                "the host wakes at the end of the quiet period"
            );
            break;
        }
    }
    assert_eq!(deletes_sent(&w, before), Vec::<String>::new());
    settle(&mut w, &mut e);
    assert!(w.clock.now_ns() >= start + quiet_ns);
    assert_eq!(deletes_sent(&w, before), ["delete_folder"]);
    assert_eq!(w.remote.read_path(&["a", "f.txt"]), None);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.remote.read_path(&["top", "a", "f.txt"]).as_deref(),
        Some(&b"f"[..])
    );
}

/// A full scan begun after an item went missing confirms it sooner than
/// the quiet period, and finds it where it went if it went anywhere: the
/// item moved into an unchanged folder with only the root told is a
/// move once a full scan runs (`WatcherOverflow`), with no delete sent.
#[test]
fn a_full_scan_after_an_item_went_missing_finds_it_as_a_move() {
    let (mut w, mut e) = synced(
        9172,
        VolumeRules::LINUX,
        &[(&["a", "f.txt"], b"f"), (&["top", "k.txt"], b"k")],
    );
    let id = w.remote.id_at(&["a"]).expect("there");
    let before = w.remote.log.len();
    w.fs.rename(&["a"], &["top", "a"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    for _ in 0..30 {
        let _ = e.step(&mut w.env()).expect("ok");
    }
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(deletes_sent(&w, before), Vec::<String>::new());
    assert_eq!(
        w.remote.id_at(&["top", "a"]),
        Some(id),
        "moved on Hearth, the same entry"
    );
}

/// What waited for a missing item wakes when a read finds it again
/// unchanged at its place (a folder briefly not seen): a change Hearth
/// made to a file inside it while it was missing is still brought.
#[test]
fn a_missing_folder_found_again_unchanged_wakes_what_waited_for_it() {
    let (mut w, mut e) = synced(
        9173,
        VolumeRules::LINUX,
        &[(&["a", "f.txt"], b"f1"), (&["top", "k.txt"], b"k")],
    );
    // Into an unchanged folder nobody tells of: `a` is missing.
    w.fs.rename(&["a"], &["top", "a"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    for _ in 0..5 {
        let _ = e.step(&mut w.env()).expect("ok");
    }
    // Hearth's change arrives while `a` is missing; the planner leaves it.
    w.remote.client_write(&["a", "f.txt"], b"f2");
    e.notify(Event::RemoteHint);
    for _ in 0..30 {
        let _ = e.step(&mut w.env()).expect("ok");
    }
    w.fs.rename(&["top", "a"], &["a"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.fs.read_file(&["a", "f.txt"]).as_deref(), Some(&b"f2"[..]));
}

/// The listed one of two case twins on Hearth (`d2/Report.pdf` and
/// `d2/report.pdf` on a volume that holds one name for both), by its path.
fn listed_twin(e: &Engine<MemStore>) -> Option<String> {
    e.observe()
        .expect("ok")
        .problems
        .into_iter()
        .find(|p| p.kind == crate::tree::ProblemKind::NameClash)
        .map(|p| p.path)
}

/// E20 from the simulator (seed 27, APFS): a name clash's listed node is
/// remembered with the node holding the name, to be planned again when
/// that one changes. Hearth then moved the listed twin into a folder and
/// deleted the folder, so its node went from the store; the holder's
/// edit woke it, and the engine stopped with `dirty mark on missing nN`.
/// A node the store drops is dropped from every set kept in memory.
#[test]
fn e20_a_case_twin_listed_then_deleted_on_hearth_with_its_folder_stops_nothing() {
    let (mut w, mut e) = setup(9180, VolumeRules::MACOS);
    w.remote.client_write(&["d2", "Report.pdf"], b"one");
    w.remote.client_write(&["d2", "report.pdf"], b"two");
    w.remote.client_mkdir(&["d8"]);
    settle(&mut w, &mut e);
    let listed = listed_twin(&e).expect("one twin is listed");
    let (gone, holder) = if listed.ends_with("Report.pdf") {
        ("Report.pdf", "report.pdf")
    } else {
        ("report.pdf", "Report.pdf")
    };
    w.remote.client_move(&["d2", gone], &["d8", gone]);
    w.remote.client_delete(&["d8"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.remote.client_write(&["d2", holder], b"edited");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["d2", holder]).as_deref(),
        Some(&b"edited"[..])
    );
}

/// E20 from the simulator (seed 158): a folder the person turned into a
/// file, inside a folder the web deleted meanwhile. The old folder's node
/// waited as listed for the new file holding its name; it went from the
/// store with the deleted folder, and the new file's upload woke it. The
/// web's delete comes after 0 to 19 steps of the engine.
#[test]
fn e20_a_folder_made_a_file_inside_a_folder_the_web_deleted_stops_nothing() {
    for steps in 0..20 {
        // `n2` holds on Hearth only a name the device ignores, so it is
        // empty here and kept for that file (R21).
        let (mut w, mut e) = setup(9181, VolumeRules::MACOS);
        w.remote.client_write(&["n1", "n2", "Thumbs.db"], b"k");
        w.remote.client_write(&["top.txt"], b"t");
        settle(&mut w, &mut e);
        assert!(w.fs.exists(&["n1", "n2"]));
        w.fs.remove(&["n1", "n2"]);
        w.fs.write(&["n1", "n2"], b"now a file");
        e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
            "n1",
        ])));
        for _ in 0..steps {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        w.remote.client_delete(&["n1"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        // The person's new file stays, and reaches Hearth (3.5 F). Where
        // the engine planned before the web's delete arrived, Hearth's
        // `n2` was still kept for the file this device ignores (R21 part
        // 3), so it kept its name and the new file stepped aside as a
        // conflict copy beside it (E10), which is uploaded like any file;
        // the web's delete of `n1` then takes it with the folder if it had
        // reached Hearth by then (to Hearth's trash), and otherwise the
        // folder is made again for it. Either way the person's content is
        // never lost, and never twice.
        assert_converged(&w, &e);
        let kept: Vec<String> =
            w.fs.user_files()
                .into_iter()
                .filter(|(k, v)| {
                    v == b"now a file" && (k == "n1/n2" || k.starts_with("n1/n2 (conflict "))
                })
                .map(|(k, _)| k)
                .collect();
        assert!(kept.len() <= 1, "steps {steps}: {kept:?}");
        if steps == 0 {
            assert_eq!(kept, ["n1/n2"], "steps 0: the delete is read first");
        }
        assert_nothing_lost(&w, &[b"now a file", b"t"]);
        let o = e.observe().expect("ok");
        assert!(
            o.problems
                .iter()
                .all(|p| p.kind != crate::tree::ProblemKind::Stuck),
            "steps {steps}: {:?}",
            o.problems
        );
    }
}

/// E20 from the simulator (seed 173, seen by the HFS+ device): two
/// files on Hearth whose names are one name on the volume (there a
/// capital and a final sigma), so one is listed; another device then
/// deleted one and made a folder of its name. The listed node went from
/// the store, and the holder's next change woke it. Here both the
/// listed twin and the holder are turned so, each after 0 to 9 steps.
#[test]
fn e20_a_listed_twin_turned_into_a_folder_on_hearth_stops_nothing() {
    for which in [true, false] {
        for steps in 0..10 {
            let (mut w, mut e) = setup(9182, VolumeRules::MACOS);
            w.remote.client_write(&["d1", "Name.txt"], b"one");
            w.remote.client_write(&["d1", "name.txt"], b"two");
            settle(&mut w, &mut e);
            let listed = listed_twin(&e).expect("one twin is listed");
            let listed_is_upper = listed.ends_with("Name.txt");
            let (turned, other) = if listed_is_upper == which {
                ("Name.txt", "name.txt")
            } else {
                ("name.txt", "Name.txt")
            };
            w.remote.client_delete(&["d1", turned]);
            w.remote.client_mkdir(&["d1", turned]);
            e.notify(Event::RemoteHint);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            w.remote.client_write(&["d1", other], b"edited");
            e.notify(Event::RemoteHint);
            settle(&mut w, &mut e);
            let o = e.observe().expect("ok");
            assert!(
                o.problems
                    .iter()
                    .all(|p| p.kind != crate::tree::ProblemKind::Stuck),
                "{which} {steps}: {:?}",
                o.problems
            );
        }
    }
}

/// Whether a problem of this kind is listed.
fn listed(e: &Engine<MemStore>, kind: crate::tree::ProblemKind) -> bool {
    e.observe()
        .expect("ok")
        .problems
        .iter()
        .any(|p| p.kind == kind)
}

/// E13 from the simulator (quick seed 67): a download whose bytes were
/// altered once on the way was listed `HashMismatch` and never read
/// again, because the one retry from zero was allowed only while the
/// operation's count of tries was 0, and a refused read had already
/// raised it. One mismatch is a transfer fault, not a verdict: the
/// download is read again from the start after the transfer backoff.
#[test]
fn e13_a_download_altered_twice_after_an_earlier_failure_is_read_again() {
    let (mut w, mut e) = setup(9190, VolumeRules::LINUX);
    w.remote.client_write(&["a.txt"], b"whole content");
    w.remote
        .faults
        .push_back(crate::testkit::remote::Fault::RefuseRequest(
            "read".into(),
            500,
            "internal".into(),
        ));
    // Twice in a row, below the count that lists it: the old rule (one
    // retry, and only on a first try) listed it at the first or second.
    w.remote.corrupt_reads = 2;
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!listed(&e, crate::tree::ProblemKind::HashMismatch));
}

/// The upload side of E13 (quick seed 50): bytes altered once on the
/// way to Hearth, after an earlier refusal, for a one-request upload and
/// for one in a session (a chunk altered), twice in a row. Sent again,
/// the session a new one; nothing listed.
#[test]
fn e13_an_upload_altered_twice_after_an_earlier_failure_is_sent_again() {
    for (seed, size) in [(9191u64, 6usize), (9192, 40)] {
        let mut cfg = World::config(VolumeRules::LINUX);
        cfg.small_file_max = 16;
        cfg.chunk_size = 16;
        let mut w = World::new(seed, VolumeRules::LINUX);
        let mut e = Engine::new(new_store(&mut w), cfg).expect("ok");
        settle(&mut w, &mut e);
        let body = vec![b'u'; size];
        w.fs.write(&["u.bin"], &body);
        let request = if size > 16 {
            "upload_chunk"
        } else {
            "create_file"
        };
        w.remote
            .faults
            .push_back(crate::testkit::remote::Fault::RefuseRequest(
                request.into(),
                500,
                "internal".into(),
            ));
        w.remote.corrupt_writes = 2;
        e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(w.remote.read_path(&["u.bin"]), Some(body), "size {size}");
        assert!(!listed(&e, crate::tree::ProblemKind::HashMismatch));
    }
}

/// E13's other half: a download that fails its hash every time is listed
/// after `MISMATCHES_BEFORE_LISTING` reads of the same etag, never shown,
/// and read again on the slow timer, which brings it once the fault is
/// gone; an upload likewise, which a change of its content sends again.
#[test]
fn e13_a_transfer_altered_every_time_is_listed_and_tried_again() {
    let (mut w, mut e) = setup(9193, VolumeRules::LINUX);
    w.remote.client_write(&["bad.txt"], b"bbbb");
    w.remote.corrupt_reads = 1000;
    let before = w.remote.log.len();
    let mut steps = 0;
    while !listed(&e, crate::tree::ProblemKind::HashMismatch) {
        let _ = step_or_wake(&mut w, &mut e);
        steps += 1;
        assert!(steps < BOUND, "listed in the end");
    }
    let reads = w.remote.log[before..]
        .iter()
        .filter(|r| *r == "read")
        .count();
    assert_eq!(reads, 3, "listed after three reads of the same etag");
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["bad.txt"]));
    w.remote.corrupt_reads = 0;
    let retry = e.config().problem_retry_s;
    w.clock
        .advance(i64::try_from(retry).expect("small") * 1_000_000_000 + 1);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!listed(&e, crate::tree::ProblemKind::HashMismatch));

    let (mut w, mut e) = setup(9194, VolumeRules::LINUX);
    settle(&mut w, &mut e);
    w.fs.write(&["up.txt"], b"one");
    w.remote.corrupt_writes = 1000;
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    settle(&mut w, &mut e);
    assert!(listed(&e, crate::tree::ProblemKind::HashMismatch));
    assert_eq!(w.remote.read_path(&["up.txt"]), None);
    w.remote.corrupt_writes = 0;
    w.fs.write(&["up.txt"], b"two");
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.remote.read_path(&["up.txt"]).as_deref(),
        Some(&b"two"[..])
    );
}

/// The files of the full-disk scenes: six of 20 bytes in `too-much/`.
const F4_FILES: usize = 6;

/// F4's opening (the strict disk-full stage): Hearth holds six files of
/// 20 bytes and the device's volume has room for three beside its
/// reserve. Steps until the engine is idle and returns it there: three
/// files downloaded, three listed as waiting for space, never a pause.
fn f4_disk_fills(seed: u64) -> (World, Engine<MemStore>) {
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.disk_reserve_bytes = 10;
    let mut w = World::new(seed, VolumeRules::LINUX);
    let mut e = Engine::new(new_store(&mut w), cfg).expect("ok");
    settle(&mut w, &mut e);
    w.fs.capacity = w.fs.used_bytes() + 10 + 3 * 20 + 5;
    for i in 0..F4_FILES {
        let name = format!("part-{i:03}.bin");
        w.remote
            .client_write(&["too-much", &name], format!("{i:020}").as_bytes());
    }
    e.notify(Event::RemoteHint);
    e.wait_remote(&mut w.env(), 0).expect("ok");
    let mut steps = 0;
    loop {
        match e.step(&mut w.env()).expect("no store failure") {
            crate::engine::StepOutcome::Worked => {}
            crate::engine::StepOutcome::Idle { .. } => break,
            crate::engine::StepOutcome::Paused(p) => panic!("a full disk paused: {p:?}"),
        }
        steps += 1;
        assert!(steps < BOUND, "idle in the end");
    }
    let held_back: Vec<_> = e
        .observe()
        .expect("ok")
        .problems
        .into_iter()
        .filter(|p| p.kind == crate::tree::ProblemKind::NoSpace)
        .collect();
    let on_disk =
        w.fs.user_files()
            .keys()
            .filter(|k| k.starts_with("too-much/"))
            .count();
    assert_eq!(on_disk, 3, "{:?}", w.fs.user_files().keys());
    assert_eq!(held_back.len(), F4_FILES - 3, "{held_back:#?}");
    assert!(
        held_back
            .iter()
            .all(|p| p.reason.starts_with("waiting for space")),
        "{held_back:#?}"
    );
    // The engine still follows Hearth: the idle engine's one request, the
    // wait, goes out (the stage's device sent nothing for 30 minutes).
    let before = w.remote.log.len();
    let out = e.wait_remote(&mut w.env(), 0).expect("ok");
    assert!(
        matches!(out, crate::engine::WaitOutcome::Answered { .. }),
        "{out:?}"
    );
    assert!(w.remote.log[before..].iter().any(|r| r == "wait"));
    (w, e)
}

/// F4, from the strict disk-full end-to-end stage: a device whose small
/// volume filled stopped the whole engine (`StopReason::DiskFull` was a
/// pause), sent no request for 30 minutes, never learnt that the person
/// deleted the files on Hearth and kept its copies. A full disk now holds
/// back only the downloads that do not fit (I10); the feed goes on, and
/// the removals Hearth asks for go ahead: the device removes its copies,
/// drops the waiting ones and settles.
#[test]
fn f4_a_full_disk_then_the_waiting_files_deleted_on_hearth_settles() {
    let (mut w, mut e) = f4_disk_fills(9201);
    w.remote.client_delete(&["too-much"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["too-much"]), "{:?}", w.fs.user_files());
    assert!(!listed(&e, crate::tree::ProblemKind::NoSpace));
}

/// F4's other half: room made on the device (the person freed space
/// elsewhere) is found by the engine's own measurement of free space,
/// and the waiting downloads go ahead with no act of the person: no
/// event, no resume.
#[test]
fn f4_a_full_disk_then_room_made_on_the_device_resumes_the_downloads() {
    let (mut w, mut e) = f4_disk_fills(9202);
    w.fs.capacity += 1000;
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let on_disk =
        w.fs.user_files()
            .keys()
            .filter(|k| k.starts_with("too-much/"))
            .count();
    assert_eq!(on_disk, F4_FILES);
    assert!(!listed(&e, crate::tree::ProblemKind::NoSpace));
}

/// E21 from the simulator (quick seed 103): a file made just before the
/// sync root vanished was never sent. The folder's read found it and
/// queued its hash; the hash then met the missing root, counted it as a
/// file that keeps changing, gave up after `hash_attempts`, and nothing
/// read the file again once the root was back. A disk read that meets a
/// missing root now pauses (I6) and keeps its work queued; the start
/// after `resume` scans everything, with no watcher event needed.
#[test]
fn e21_a_file_made_just_before_the_root_vanished_is_sent() {
    let (mut w, mut e) = synced(9211, VolumeRules::LINUX, &[(&["d9", "keep.txt"], b"k")]);
    w.fs.write(&["d9", "f12.txt"], b"c18");
    e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
        "d9",
    ])));
    // The read of d9 finds the file; then the root goes.
    assert_eq!(
        e.step(&mut w.env()).expect("ok"),
        crate::engine::StepOutcome::Worked
    );
    w.fs.set_root_present(false);
    let mut steps = 0;
    let paused = loop {
        match e.step(&mut w.env()).expect("ok") {
            crate::engine::StepOutcome::Worked => {}
            other => break other,
        }
        steps += 1;
        assert!(steps < BOUND, "stops in the end");
    };
    assert_eq!(
        paused,
        crate::engine::StepOutcome::Paused(crate::engine::PauseReason::RootUnavailable)
    );
    // The root is back; the host resumes, and no event tells of the file.
    w.fs.set_root_present(true);
    e.resume();
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.remote.read_path(&["d9", "f12.txt"]).as_deref(),
        Some(&b"c18"[..])
    );
}

/// E21's other half: a folder whose read the disk refused (not for a
/// missing root) used up its hint, so a file made in it was never read.
/// The folder is listed, kept, and read again on the slow timer.
#[test]
fn e21_a_folder_whose_read_failed_is_read_again_on_the_slow_timer() {
    let (mut w, mut e) = synced(9212, VolumeRules::LINUX, &[(&["d9", "keep.txt"], b"k")]);
    w.fs.write(&["d9", "f12.txt"], b"c18");
    e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
        "d9",
    ])));
    w.fs.fail_call = Some(("list_dir", crate::fs::FsError::Io("a bad sector".into())));
    settle(&mut w, &mut e);
    assert!(listed(&e, crate::tree::ProblemKind::Refused));
    assert_eq!(w.remote.read_path(&["d9", "f12.txt"]), None);
    let retry = e.config().problem_retry_s;
    w.clock
        .advance(i64::try_from(retry).expect("small") * 1_000_000_000 + 1);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(
        !listed(&e, crate::tree::ProblemKind::Refused),
        "{:#?}",
        e.observe().expect("ok").problems
    );
}

/// E22 from the simulator (quick seed 125): a file edited while the
/// system refused the engine reading it was never read again once the
/// refusal was lifted: each refused read counted as a file still being
/// written, the planner took the picture with no hash as "not ready" and
/// cleared its listing, and nothing queued another read. Now the refusal
/// is listed at once, the file is read again on the slow timer and on a
/// read of its folder, and its edit reaches Hearth.
#[test]
fn e22_an_edit_under_a_refused_path_is_read_again() {
    for by_hint in [false, true] {
        let (mut w, mut e) = synced(9221, VolumeRules::LINUX, &[(&["t", "f5.txt"], b"c2")]);
        let f5 = crate::names::LocalPath::from_strs(&["t", "f5.txt"]);
        w.fs.denied.push(f5);
        w.fs.write(&["t", "f5.txt"], b"c5");
        let t = crate::names::LocalPath::from_strs(&["t"]);
        e.notify(Event::FolderChanged(t.clone()));
        settle(&mut w, &mut e);
        let problems = e.observe().expect("ok").problems;
        assert!(
            problems.iter().any(|p| p.path == "t/f5.txt"
                && p.kind == crate::tree::ProblemKind::Denied
                && p.reason.starts_with("the system refused access")),
            "listed at once: {problems:#?}"
        );
        assert_eq!(
            w.remote.read_path(&["t", "f5.txt"]).as_deref(),
            Some(&b"c2"[..])
        );
        w.fs.denied.clear();
        if by_hint {
            e.notify(Event::FolderChanged(t));
        } else {
            let retry = e.config().problem_retry_s;
            w.clock
                .advance(i64::try_from(retry).expect("small") * 1_000_000_000 + 1);
        }
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(
            w.remote.read_path(&["t", "f5.txt"]).as_deref(),
            Some(&b"c5"[..]),
            "by hint: {by_hint}"
        );
        assert_empty(&e.observe().expect("ok").problems);
    }
}

/// A refusal with no entry, as Hearth sends it when the entry it holds
/// could not be told (or a restore made its answer look old).
fn refuse_412(request: &str) -> crate::testkit::remote::Fault {
    crate::testkit::remote::Fault::RefuseWith(
        request.into(),
        412,
        "precondition".into(),
        Box::default(),
    )
}

/// E23 from the simulator (quick seed 177; also 20 and 73): after an
/// admin restore, a read with the etag of before it was refused 412 and
/// sent again unchanged a thousand times; neither the feed nor the entry
/// was read again. A request refused for the state it assumed now makes
/// the mount's feed be read before the next plan, and an operation that
/// would send the same request reads the entry instead: a refusal that
/// the entry does not explain cannot be true, and the mount is resynced
/// (rule 9). Checked for each kind of conditioned request: a download's
/// read, a replace, a delete and a move; the watch on the requests says
/// none was sent twice in a row.
#[test]
fn e23_a_refused_request_is_never_sent_again_unchanged() {
    for (seed, request) in [
        (9231u64, "read"),
        (9232, "replace_content"),
        (9233, "delete_file"),
        (9234, "move_entry"),
    ] {
        let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["d1", "f8.txt"], b"c5")]);
        for _ in 0..3 {
            w.remote.faults.push_back(refuse_412(request));
        }
        match request {
            "read" => {
                w.remote.client_write(&["d1", "f8.txt"], b"c6");
                e.notify(Event::RemoteHint);
            }
            "replace_content" => {
                w.fs.write(&["d1", "f8.txt"], b"c7");
                e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
                    "d1",
                ])));
            }
            "delete_file" => {
                w.fs.remove(&["d1", "f8.txt"]);
                e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
                    "d1",
                ])));
            }
            _ => {
                w.fs.rename(&["d1", "f8.txt"], &["d1", "g8.txt"]);
                e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
                    "d1",
                ])));
            }
        }
        settle(&mut w, &mut e);
        assert!(
            w.remote.repeated.is_empty(),
            "{request}: sent again unchanged: {:?}",
            w.remote.repeated
        );
        assert_converged(&w, &e);
    }
}

/// E25 from the simulator (quick seed 27): the person turned the synced
/// folder `d3` into a file; the folder's delete on Hearth was refused for
/// now (it backs off) and then the root vanished. The engine's next step
/// found nothing due and was idle, not paused, with the delete waiting in
/// its journal; the old checker took that for a deletion in flight while
/// the root is missing. The ruling: nothing is sent and nothing planned
/// while the root is missing, but a removal journalled before it went,
/// from a real delete, may wait. Here the waiting delete is not judged a
/// violation, the step that comes to it pauses with nothing sent, and the
/// delete goes ahead once the root is back.
#[test]
fn e25_a_delete_journalled_before_the_root_vanished_may_wait() {
    use crate::engine::{PauseReason, StepOutcome};
    use crate::tree::OpKind;
    let removal = |o: &crate::observe::OpView| {
        matches!(o.kind, OpKind::DeleteRemote | OpKind::DeleteRemoteFolder)
    };
    let (mut w, mut e) = synced(
        9251,
        VolumeRules::LINUX,
        &[
            (&["d3", "f4.txt"], b"c1"),
            (&["d3", "f5.txt"], b"c2"),
            (&["d3", "f7.txt"], b"c4"),
            (&["keep.txt"], b"k"),
        ],
    );
    w.fs.remove(&["d3"]);
    w.fs.write(&["d3"], b"c7");
    e.notify(Event::FolderChanged(
        crate::names::LocalPath::from_strs(&[]),
    ));
    w.remote
        .faults
        .push_back(crate::testkit::Fault::RefuseRequest(
            "delete_folder".into(),
            503,
            "unavailable".into(),
        ));
    // Step until the folder's delete was refused and waits for its retry.
    let mut steps = 0;
    while !e
        .observe()
        .expect("ok")
        .ops
        .iter()
        .any(|o| removal(o) && o.attempt > 0)
    {
        step_or_wake(&mut w, &mut e);
        steps += 1;
        assert!(steps < BOUND, "the delete is tried");
    }
    w.fs.set_root_present(false);
    let sent = w.remote.log.len();
    let before = e.observe().expect("ok");
    let out = e.step(&mut w.env()).expect("ok");
    let after = e.observe().expect("ok");
    // The case the old checker judged a violation: not paused, a delete
    // in the journal, the root missing.
    assert!(matches!(out, StepOutcome::Idle { .. }), "{out:?}");
    assert!(after.ops.iter().any(removal));
    let v = guarantees::i6_no_deletion_from_missing_root(&before, &after, false);
    assert!(v.is_empty(), "{v:#?}");
    // The retry comes: the step meets the root and pauses, nothing sent.
    let mut before = after;
    let paused = loop {
        let out = step_or_wake(&mut w, &mut e);
        let after = e.observe().expect("ok");
        let v = guarantees::i6_no_deletion_from_missing_root(&before, &after, false);
        assert!(v.is_empty(), "{v:#?}");
        before = after;
        if let StepOutcome::Paused(p) = out {
            break p;
        }
        steps += 1;
        assert!(steps < BOUND, "pauses in the end");
    };
    assert_eq!(paused, PauseReason::RootUnavailable);
    assert!(
        !w.remote
            .busy_requests_since(sent)
            .iter()
            .any(|r| r.starts_with("delete")),
        "nothing deleted while the root is missing"
    );
    assert!(before.ops.iter().any(removal), "the delete still waits");
    // The root is back: the person's retype reaches Hearth.
    w.fs.set_root_present(true);
    e.resume();
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.read_path(&["d3"]).as_deref(), Some(&b"c7"[..]));
    assert_nothing_lost(&w, &[b"c1", b"c2", b"c4", b"c7", b"k"]);
}

/// E25's other side: the checker still finds a removal planned, or
/// stepped, while the root is missing.
#[test]
fn e25_the_checker_finds_a_removal_planned_or_done_while_the_root_is_missing() {
    use crate::tree::OpKind;
    let (mut w, mut e) = synced(9252, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    let empty = e.observe().expect("ok");
    w.fs.remove(&["a.txt"]);
    e.notify(Event::FolderChanged(
        crate::names::LocalPath::from_strs(&[]),
    ));
    let mut steps = 0;
    while !e
        .observe()
        .expect("ok")
        .ops
        .iter()
        .any(|o| o.kind == OpKind::DeleteRemote)
    {
        step_or_wake(&mut w, &mut e);
        steps += 1;
        assert!(steps < BOUND, "the delete is planned");
    }
    let planned = e.observe().expect("ok");
    let v = guarantees::i6_no_deletion_from_missing_root(&empty, &planned, false);
    assert_eq!(v.len(), 1, "planned: {v:#?}");
    assert_empty(&guarantees::i6_no_deletion_from_missing_root(
        &empty, &planned, true,
    ));
    // Stepped: the same journal, its try counted.
    let mut tried = planned.clone();
    for o in &mut tried.ops {
        o.attempt += 1;
    }
    let v = guarantees::i6_no_deletion_from_missing_root(&planned, &tried, false);
    assert_eq!(v.len(), 1, "stepped: {v:#?}");
    // Done: gone from the journal, the feed where it was.
    let mut done = planned.clone();
    done.ops.clear();
    let v = guarantees::i6_no_deletion_from_missing_root(&planned, &done, false);
    assert_eq!(v.len(), 1, "done: {v:#?}");
    // Dropped by a resync (the cursor moved): not judged here.
    for m in &mut done.mounts {
        m.cursor = None;
    }
    assert_empty(&guarantees::i6_no_deletion_from_missing_root(
        &planned, &done, false,
    ));
}

/// E31 from the simulator (quick seeds 101 and 85): the mass-change guard
/// counted an item once per pass that planned it, so one file of a mount
/// of one, planned again and again, paused the engine as "51 of 1". Here
/// the person's delete of the mount's one file is planned, and the engine
/// is stopped before it is sent, sixty times: each start drops the
/// operation and plans it again. Each item is now counted once from the
/// last settle, so the count is 1 and the delete goes through with no
/// question.
#[test]
fn e31_one_file_planned_again_and_again_is_counted_once() {
    use crate::tree::{OpKind, Side};
    let (mut w, mut e) = synced(9311, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    w.fs.remove(&["a.txt"]);
    e.notify(Event::FolderChanged(
        crate::names::LocalPath::from_strs(&[]),
    ));
    for start in 0..60 {
        // The new engine's start drops the operation (`start_recover`),
        // and a pass plans it again.
        let mut dropped = start == 0;
        let mut steps = 0;
        loop {
            let out = step_or_wake(&mut w, &mut e);
            assert!(
                !matches!(out, crate::engine::StepOutcome::Paused(_)),
                "start {start}: {out:?}"
            );
            let planned = e
                .store()
                .ops()
                .expect("ok")
                .iter()
                .any(|o| o.kind == OpKind::DeleteRemote);
            dropped |= !planned;
            if planned && dropped {
                break;
            }
            steps += 1;
            assert!(steps < BOUND, "the delete is planned");
        }
        let counts = e.store().mass_counts().expect("ok");
        assert!(
            counts.iter().all(|c| c.count <= 1),
            "start {start}: {counts:?}"
        );
        e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    }
    let home = e.store().mounts().expect("ok")[0].id.clone();
    assert_eq!(
        e.store()
            .mass_counted_nodes(&home, Side::Remote)
            .expect("ok")
            .len(),
        1
    );
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_empty(&w.remote.files());
    // R1W: the count runs on after a settle, and the one file stays one.
    assert!(
        e.store()
            .mass_counts()
            .expect("ok")
            .iter()
            .all(|c| c.count <= 1),
        "counted once"
    );
}

/// E24 from the simulator (quick seed 93): the device's synced, unchanged
/// `d2/f7.txt` was turned into a folder on Hearth; the engine moved the
/// file into the holding area and flushed only the folder it left, then
/// a power cut came (with the root's vanishing, in the simulator). A file
/// system commits a rename with the folder it enters, so the cut put the
/// file back at its name, while the store had already forgotten it: the
/// next scan found a new file beside Hearth's folder of its name, and it
/// was sent up as a conflict copy holding content nobody had any more.
/// Every rename now flushes both folders before it is recorded (E28).
#[test]
fn e24_a_synced_file_hearth_retyped_is_never_sent_up_after_a_power_cut() {
    use crate::tree::OpKind;
    let (mut w, mut e) = synced(
        9241,
        VolumeRules::LINUX,
        &[(&["d2", "f7.txt"], b"c5"), (&["f6.txt"], b"c4")],
    );
    w.remote.client_delete(&["d2", "f7.txt"]);
    w.remote.client_write(&["d2", "f7.txt", "in.txt"], b"c9");
    e.notify(Event::RemoteHint);
    // Step until the file's removal from the device is done.
    let mut seen = false;
    let mut steps = 0;
    loop {
        step_or_wake(&mut w, &mut e);
        let deleting = e
            .store()
            .ops()
            .expect("ok")
            .iter()
            .any(|o| o.kind == OpKind::DeleteLocal);
        seen |= deleting;
        if seen && !deleting {
            break;
        }
        steps += 1;
        assert!(steps < BOUND, "the file is taken off the device");
    }
    let undone = w.fs.power_cut();
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let copies: Vec<String> = w
        .remote
        .files()
        .into_keys()
        .filter(|k| k.contains(" (conflict "))
        .collect();
    assert!(copies.is_empty(), "sent up as a copy: {copies:?}");
    assert_eq!(undone, 0, "a rename recorded done was not durable");
    assert_eq!(
        w.fs.read_file(&["d2", "f7.txt", "in.txt"]).as_deref(),
        Some(&b"c9"[..])
    );
}

/// E24's date: a conflict copy made on Hearth was named after Hearth's
/// modification time, and an entry Hearth dated zero or 1970 (as the test
/// kit's Hearth dates every file it makes) gave a copy named
/// "1970-01-01". Such a time is replaced by the clock's now (3.15), for
/// the copy's name as for a downloaded file.
#[test]
fn e24_a_copy_of_an_entry_hearth_dated_1970_is_named_by_the_clock() {
    let (mut w, mut e) = setup(9242, VolumeRules::LINUX);
    w.remote.client_write(&["x"], b"from hearth");
    w.fs.mkdir_all(&["x"]);
    w.fs.write(&["x", "in.txt"], b"from the disk");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let copies: Vec<String> = w
        .remote
        .files()
        .into_keys()
        .filter(|k| k.contains(" (conflict "))
        .collect();
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert!(
        !copies[0].contains("1970"),
        "named from a zero time: {copies:?}"
    );
    let today = crate::names::format_date(
        w.clock.now_ns().div_euclid(1_000_000_000)
            + i64::from(w.clock.utc_offset_s(w.clock.now_ns())),
    );
    assert!(copies[0].contains(&today), "{copies:?} not dated {today}");
}

/// E28 from the simulator (quick seed 165): another device deleted the
/// folder `d12`; this device took its three files away, each moved into
/// the holding area with only the folder it left flushed, and settled.
/// A power cut then undid two of the moves, and the rescan sent
/// `d12/m0.txt` up again, a content the other person had deleted. Every
/// rename now flushes the folder it enters as well as the one it left,
/// before it is recorded; here also a move that follows Hearth's.
#[test]
fn e28_removals_and_moves_survive_a_power_cut_after_they_are_recorded() {
    let (mut w, mut e) = synced(
        9281,
        VolumeRules::LINUX,
        &[
            (&["d12", "m0.txt"], b"c71"),
            (&["d12", "m1.txt"], b"c72"),
            (&["d12", "m2.txt"], b"c73"),
            (&["a", "f.txt"], b"moved"),
            (&["b", "keep.txt"], b"k"),
        ],
    );
    w.remote.client_delete(&["d12"]);
    w.remote.client_move(&["a", "f.txt"], &["b", "f.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let undone = w.fs.power_cut();
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(
        !w.remote.files().keys().any(|k| k.starts_with("d12")),
        "sent up again: {:?}",
        w.remote.files().keys().collect::<Vec<_>>()
    );
    assert_eq!(w.remote.read_path(&["a", "f.txt"]), None);
    assert_eq!(
        w.fs.read_file(&["b", "f.txt"]).as_deref(),
        Some(&b"moved"[..])
    );
    assert_eq!(undone, 0, "a rename recorded done was not durable");
}

/// E27 from the simulator (quick seed 187): offline, the person edits
/// `Team/f6.txt` in a share and moves it into their own files as
/// `d1/f9.txt`; then the share leaves. Back online, the edit's replace on
/// the share's entry is answered 404, and the file stayed on the device
/// only, never uploaded and not listed. A file the person moved out of a
/// share is the person's content in the mount it now sits in: it is
/// uploaded there as new (4.3: a move across mounts is a copy and a
/// delete).
#[test]
fn e27_a_file_moved_out_of_a_share_before_it_leaves_is_uploaded_where_it_sits() {
    use crate::tree::OpKind;
    let (mut w, mut e) = setup(9271, VolumeRules::LINUX);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.client_write(&["d1", "keep.txt"], b"k");
    w.remote.client_write(&["Team", "f6.txt"], b"c5");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    // Offline: every request is lost on the way.
    w.remote.faults.extend(std::iter::repeat_n(
        crate::testkit::Fault::LostBefore,
        100_000,
    ));
    w.fs.write(&["Team", "f6.txt"], b"c10");
    e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
        "Team",
    ])));
    let mut steps = 0;
    while !e
        .store()
        .ops()
        .expect("ok")
        .iter()
        .any(|o| o.kind == OpKind::Upload)
    {
        step_or_wake(&mut w, &mut e);
        steps += 1;
        assert!(steps < BOUND, "the edit's replace is planned");
    }
    w.fs.rename(&["Team", "f6.txt"], &["d1", "f9.txt"]);
    for f in [&["Team"][..], &["d1"][..]] {
        e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(f)));
    }
    for _ in 0..50 {
        step_or_wake(&mut w, &mut e);
    }
    w.remote.mount_mut("share:1").listed = false;
    w.remote.faults.clear();
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["d1", "f9.txt"]).as_deref(),
        Some(&b"c10"[..]),
        "{:#?}",
        e.observe().expect("ok").problems
    );
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"c10", b"k"]);
}

/// The engine's own temp folder as the fake disk holds it now.
fn temp_folder(w: &mut World) -> Vec<String> {
    use crate::fs::Fs;
    // The test's look, not the engine's: not held to its durability.
    let witness = w.fs.durability.take();
    let names = Fs::list_dir(&mut w.fs, &crate::fs::layout::tmp_dir()).map_or_default(|es| {
        es.into_iter()
            .map(|e| String::from_utf8_lossy(&e.name.0).into_owned())
            .collect()
    });
    w.fs.durability = witness;
    names
}

/// E29 (quick seeds 13 and 147): a download given up before its swap
/// (here: Hearth's entry changed during the transfer, so it is planned
/// again) left the journal once its temp file was unlinked, before the
/// removal was durable. A cut of the disk alone (the process and its
/// database live on) brought the temp file back with no operation naming
/// it, and the next start listed it `recovered`, which is true only after
/// a lost database. Now the temp folder is flushed after the removal and
/// before the operation leaves the journal (`exec::remove_temp_durably`),
/// so the cut finds nothing to undo.
#[test]
fn e29_a_cut_of_the_disk_after_a_temp_files_removal_leaves_no_orphan() {
    use crate::tree::{OpKind, OpState, ProblemKind};
    let (mut w, mut e) = synced(9291, VolumeRules::LINUX, &[(&["k.txt"], b"k")]);
    w.remote.client_write(&["d", "f.txt"], &vec![7u8; 300_000]);
    e.notify(Event::RemoteHint);
    step_until_op(
        &mut w,
        &mut e,
        OpKind::Download,
        "f.txt",
        Some(OpState::Transferring),
    );
    assert_eq!(temp_folder(&mut w).len(), 1, "the download's temp file");
    w.remote.client_write(&["d", "f.txt"], &vec![8u8; 300_000]);
    e.notify(Event::RemoteHint);
    let first = e.store().ops().expect("ok")[0].id;
    let mut steps = 0;
    while e.store().ops().expect("ok").iter().any(|o| o.id == first) {
        step_or_wake(&mut w, &mut e);
        steps += 1;
        assert!(steps < BOUND, "the stale download is given up");
    }
    let undone = w.fs.power_cut();
    assert_eq!(undone, 0, "a removal the journal let go was not durable");
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(temp_folder(&mut w).is_empty(), "{:?}", temp_folder(&mut w));
    let problems = e.observe().expect("ok").problems;
    assert!(
        !problems.iter().any(|p| p.kind == ProblemKind::Recovered),
        "{problems:?}"
    );
    assert_eq!(w.fs.read_file(&["d", "f.txt"]), Some(vec![8u8; 300_000]));
}

/// E29's other half: when the temp file's removal cannot be made durable
/// (the flush of the temp folder fails), the download stays in the
/// journal, clearing its temp file, and leaves only once that succeeds;
/// meanwhile nothing else of it runs.
#[test]
fn e29_a_download_whose_temp_removal_is_not_durable_stays_until_it_is() {
    use crate::tree::{OpKind, OpState};
    let (mut w, mut e) = synced(9292, VolumeRules::LINUX, &[(&["k.txt"], b"k")]);
    w.remote.client_write(&["d", "f.txt"], &vec![7u8; 300_000]);
    e.notify(Event::RemoteHint);
    step_until_op(
        &mut w,
        &mut e,
        OpKind::Download,
        "f.txt",
        Some(OpState::Transferring),
    );
    w.remote.client_write(&["d", "f.txt"], &vec![8u8; 300_000]);
    e.notify(Event::RemoteHint);
    w.fs.fail_call = Some(("sync_dir", crate::fs::FsError::Io("flush refused".into())));
    let first = e.store().ops().expect("ok")[0].id;
    let mut clearing = false;
    for _ in 0..BOUND {
        let ops = e.store().ops().expect("ok");
        let Some(op) = ops.iter().find(|o| o.id == first) else {
            break;
        };
        clearing |= op.state == OpState::Aborting;
        step_or_wake(&mut w, &mut e);
    }
    assert!(clearing, "the download waited, clearing its temp file");
    assert_eq!(w.fs.power_cut(), 0, "nothing left undurable");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(temp_folder(&mut w).is_empty(), "{:?}", temp_folder(&mut w));
}

/// MQ9 (quick seed 23): the database is lost while a download has begun.
/// At the next start the temp folder holds a file no operation names. An
/// empty one (the download had made its temp file and written nothing)
/// holds no saved bytes: it is removed and not listed. One with bytes in
/// it may be someone's content and is kept and listed `recovered`, never
/// removed.
#[test]
fn mq9_after_a_lost_database_an_empty_temp_is_removed_and_a_full_one_listed() {
    use crate::tree::{OpKind, OpState, ProblemKind};
    for ranges in [0u64, 1] {
        let (mut w, mut e) = synced(9301, VolumeRules::LINUX, &[(&["k.txt"], b"k")]);
        w.remote.client_write(&["d", "f.txt"], &vec![7u8; 300_000]);
        e.notify(Event::RemoteHint);
        step_until_op(
            &mut w,
            &mut e,
            OpKind::Download,
            "f.txt",
            Some(OpState::Transferring),
        );
        let op = e.store().ops().expect("ok")[0].id;
        let done = |e: &Engine<MemStore>| e.store().transfer(op).expect("ok").map_or(0, |t| t.done);
        while (done(&e) > 0) != (ranges > 0) {
            let _ = e.step(&mut w.env()).expect("ok");
        }
        assert_eq!(temp_folder(&mut w).len(), 1, "{ranges}: the temp file");
        drop(e);
        let mut e = Engine::new(new_store(&mut w), World::config(VolumeRules::LINUX)).expect("ok");
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert!(
            temp_folder(&mut w).is_empty(),
            "{ranges}: {:?}",
            temp_folder(&mut w)
        );
        let recovered = e
            .observe()
            .expect("ok")
            .problems
            .iter()
            .filter(|p| p.kind == ProblemKind::Recovered)
            .count();
        assert_eq!(
            recovered,
            usize::from(ranges > 0),
            "{ranges}: listed recovered"
        );
    }
}

/// E10 (quick seeds 185, 70 and 15): the person turns a synced folder into
/// a file while Hearth holds a child of it the device has not seen. By
/// 3.5's folder table the change on Hearth wins for what is under the
/// folder: Hearth's folder and its child stay and come down, and the
/// person's new file is kept as an ordinary conflict copy beside it. The
/// folder's delete on Hearth counted as "leaving the name" whatever the
/// folder held, so the new file waited for the folder to leave Hearth's
/// name, the folder (to be made again on the device) waited for the file
/// to leave the device's, and both ended `Stuck`. Now a folder deleted on
/// the device leaves Hearth's name only when nothing below it on Hearth
/// survives and the mount allows the delete.
#[test]
fn e10_a_folder_made_a_file_over_a_child_on_hearth_keeps_both() {
    // `told_first`: the feed brings the child before the device's change is
    // planned (seed 185); otherwise the folder's delete goes out first and
    // is refused for the child it has not seen (seed 70).
    for told_first in [true, false] {
        let (mut w, mut e) = synced(9101, VolumeRules::LINUX, &[(&["k.txt"], b"k")]);
        w.remote.client_mkdir(&["d1"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert!(w.fs.exists(&["d1"]));
        w.remote.client_write(&["d1", "f4.txt"], b"c3");
        if told_first {
            // Read and planned, not yet brought down.
            e.notify(Event::RemoteHint);
            step_until_op(
                &mut w,
                &mut e,
                crate::tree::OpKind::Download,
                "f4.txt",
                Some(crate::tree::OpState::Planned),
            );
            assert!(!w.fs.exists(&["d1", "f4.txt"]));
        }
        w.fs.remove(&["d1"]);
        w.fs.write(&["d1"], b"c16");
        e.notify(Event::FolderChanged(
            crate::names::LocalPath::from_strs(&[]),
        ));
        settle(&mut w, &mut e);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        let obs = e.observe().expect("ok");
        assert!(obs.problems.is_empty(), "{told_first}: {:#?}", obs.problems);
        assert_converged(&w, &e);
        assert_eq!(
            w.fs.read_file(&["d1", "f4.txt"]).as_deref(),
            Some(&b"c3"[..]),
            "{told_first}: Hearth's child comes down"
        );
        let copies: Vec<String> = w
            .remote
            .files()
            .into_iter()
            .filter(|(k, v)| k.starts_with("d1 (conflict ") && v == b"c16")
            .map(|(k, _)| k)
            .collect();
        assert_eq!(
            copies.len(),
            1,
            "{told_first}: {:?}",
            w.remote.files().keys()
        );
    }
}

/// E10 (quick seed 171): Hearth is restored (a new epoch: the mount is
/// resynced without its base, R22); the web renames `d3` to `D3` and makes
/// `D3/f11.txt`. On a case-insensitive device (NTFS) the device's `d3` and
/// Hearth's `D3` are one name, and the file inside must come down.
#[test]
fn e10_a_case_only_folder_rename_after_a_restore_brings_its_file() {
    let (mut w, mut e) = synced(9102, VolumeRules::WINDOWS, &[(&["k.txt"], b"k")]);
    w.remote.client_mkdir(&["d3"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.remote.new_epoch("e2");
    w.remote.client_move(&["d3"], &["D3"]);
    w.remote.client_write(&["D3", "f11.txt"], b"c12");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let obs = e.observe().expect("ok");
    assert!(obs.problems.is_empty(), "{:#?}", obs.problems);
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["D3", "f11.txt"]).as_deref(),
        Some(&b"c12"[..])
    );
}

/// E10 (quick seed 8): on NTFS, after a lost database, the person makes a
/// folder with a name of 255 characters and a folder inside it, in a
/// share whose rights allow creating but not deleting. Both are uploaded;
/// nothing is listed `Stuck`.
#[test]
fn e10_a_long_folder_name_after_a_lost_database_is_uploaded() {
    let (mut w, mut e) = setup(9103, VolumeRules::WINDOWS);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.mount_mut("share:1").perms = 5;
    w.remote.mount_mut("share:1").trash = false;
    settle(&mut w, &mut e);
    drop(e);
    let mut e = Engine::new(new_store(&mut w), World::config(VolumeRules::WINDOWS)).expect("ok");
    w.remote.client_mkdir(&["Team", "n1.md"]);
    let long = "a".repeat(255);
    w.fs.mkdir_all(&["Team", long.as_str(), "n3"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
        "Team",
    ])));
    settle(&mut w, &mut e);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let obs = e.observe().expect("ok");
    assert!(
        obs.problems
            .iter()
            .all(|p| p.kind != crate::tree::ProblemKind::Stuck),
        "{:#?}",
        obs.problems
    );
    // The folder inside is covered by its folder's listing (the core's
    // own I10 judge, as the simulator runs it).
    let unlisted = guarantees::i10_problems_listed(&obs);
    assert!(unlisted.is_empty(), "{unlisted:#?}");
}

/// E10 (quick seed 15): the same as above on a case-insensitive device
/// (APFS), with the web having made two files whose names are one name
/// there inside the folder the person turns into a file. One of the pair
/// is listed as a name clash; nothing is `Stuck`, and the synced file the
/// folder held stays on Hearth only if the device kept it.
#[test]
fn e10_a_folder_made_a_file_holding_a_case_pair_stops_nothing() {
    let (mut w, mut e) = synced(9104, VolumeRules::MACOS, &[(&["d1", "f4.txt"], b"c2")]);
    w.remote.client_write(&["d1", "Report.pdf"], b"c10");
    w.remote.client_write(&["d1", "report.pdf"], b"c11");
    w.fs.remove(&["d1"]);
    w.fs.write(&["d1"], b"c12");
    e.notify(Event::FolderChanged(
        crate::names::LocalPath::from_strs(&[]),
    ));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let obs = e.observe().expect("ok");
    assert!(
        obs.problems
            .iter()
            .all(|p| p.kind == crate::tree::ProblemKind::NameClash),
        "{:#?}",
        obs.problems
    );
    assert!(w.fs.exists(&["d1"]), "Hearth's folder comes down");
    let copies = w
        .remote
        .files()
        .into_iter()
        .filter(|(k, v)| k.starts_with("d1 (conflict ") && v == b"c12")
        .count();
    assert_eq!(copies, 1, "{:?}", w.remote.files().keys());
    assert_nothing_lost(&w, &[b"c2", b"c10", b"c11", b"c12"]);
}

/// Finding 17, as the lead ruled it: a target on another volume than the
/// engine's temporary folder (a volume mounted inside the sync root). A
/// replace or a delete from Hearth would need a rename across volumes,
/// which the system refuses (EXDEV) and the engine never turns into a
/// copy: the item is left where it is, untouched, listed `OtherVolume`
/// (I10), and everything else syncs. Before, the refusal was an I/O error
/// tried again for ever and never listed.
#[test]
fn f17_a_target_on_another_volume_is_listed_and_left_untouched() {
    let (mut w, mut e) = synced(
        9113,
        VolumeRules::LINUX,
        &[
            (&["vol", "a.txt"], b"a"),
            (&["vol", "b.txt"], b"b"),
            (&["c.txt"], b"c"),
        ],
    );
    w.fs.other_volume = vec![crate::names::LocalPath::from_strs(&["vol"])];
    w.remote.client_write(&["vol", "a.txt"], b"a, new");
    w.remote.client_delete(&["vol", "b.txt"]);
    w.remote.client_write(&["c.txt"], b"c, new");
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["vol", "a.txt"]).as_deref(),
        Some(&b"a"[..])
    );
    assert_eq!(
        w.fs.read_file(&["vol", "b.txt"]).as_deref(),
        Some(&b"b"[..])
    );
    assert_eq!(w.fs.read_file(&["c.txt"]).as_deref(), Some(&b"c, new"[..]));
    let obs = e.observe().expect("ok");
    let listed: Vec<String> = obs
        .problems
        .iter()
        .filter(|p| p.kind == crate::tree::ProblemKind::OtherVolume)
        .map(|p| p.path.clone())
        .collect();
    assert_eq!(listed.len(), 2, "{:?}", obs.problems);
    assert_empty(&w.fs.trash);
    let engine_left: Vec<_> =
        w.fs.files()
            .into_iter()
            .filter(|f| f.path.display().starts_with(".hearthsync/tmp"))
            .collect();
    assert!(engine_left.is_empty(), "{engine_left:?}");
    assert_nothing_lost(&w, &[b"a", b"b"]);
}

/// The lead's ruling 3 (the E28 family): an empty folder the engine
/// removes is flushed out of its parent before its node is forgotten. A
/// power cut of the disk right after the folder's delete from Hearth was
/// applied used to bring the empty folder back with no node, found then as
/// the person's new folder and made again on Hearth.
#[test]
fn e28_an_empty_folder_removed_survives_a_power_cut() {
    let (mut w, mut e) = synced(
        9114,
        VolumeRules::LINUX,
        &[(&["d", "a.txt"], b"a"), (&["k.txt"], b"k")],
    );
    w.remote.client_delete(&["d"]);
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["d"]));
    w.fs.power_cut();
    assert!(!w.fs.exists(&["d"]), "the removal was durable");
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert!(w.remote.id_at(&["d"]).is_none(), "not made again on Hearth");
    assert_converged(&w, &e);
}

/// E33 (the simulator, on core-fix 07600c4; the E28 family): a folder the
/// engine makes on disk is flushed into its parent before it is recorded
/// as synced. A power cut right after an empty folder from the web was
/// made and recorded used to take it away again; the next start read it
/// as deleted by the person and deleted it on Hearth. The engine's own
/// folders made at a start are flushed the same way.
#[test]
fn e33_a_folder_the_engine_made_survives_a_power_cut() {
    let (mut w, mut e) = synced(9115, VolumeRules::LINUX, &[(&["k.txt"], b"k")]);
    w.remote.client_mkdir(&["d"]);
    w.remote.client_mkdir(&["d", "inner"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["d", "inner"]));
    w.fs.power_cut();
    assert!(w.fs.exists(&["d", "inner"]), "the folders were durable");
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert!(
        w.remote.id_at(&["d", "inner"]).is_some(),
        "not deleted on Hearth"
    );
    assert_converged(&w, &e);
    assert_empty(&e.observe().expect("ok").problems);
}

/// Finding 18 (review b366666, S3): I8's check compared kinds, hashes and
/// names, never places, so a file in folder `A` on the device and in
/// folder `B` on Hearth passed. A converged observation with the file's
/// Hearth parent changed to `B` (or its base's parent) is reported.
#[test]
fn i8_sees_a_file_in_two_folders() {
    let (_w, e) = synced(
        1801,
        VolumeRules::LINUX,
        &[(&["A", "x"], b"x"), (&["B", "y"], b"y")],
    );
    let obs = e.observe().expect("ok");
    assert_empty(&guarantees::i8_converged(&obs));
    let at = |path: &str| {
        obs.nodes
            .iter()
            .position(|n| n.local_path.as_ref().is_some_and(|p| p.display() == path))
            .expect("a node")
    };
    let (x, b) = (at("A/x"), at("B"));
    let b_id = obs.nodes[b].remote.as_ref().expect("on Hearth").id.clone();
    let b_node = obs.nodes[b].node;
    let mut on_hearth_in_b = obs.clone();
    on_hearth_in_b.nodes[x]
        .remote
        .as_mut()
        .expect("on Hearth")
        .parent = Some(b_id);
    assert_eq!(guarantees::i8_converged(&on_hearth_in_b).len(), 1);
    let mut base_in_b = obs.clone();
    base_in_b.nodes[x].synced.as_mut().expect("a base").parent = Some(b_node);
    assert_eq!(guarantees::i8_converged(&base_in_b).len(), 1);
}

/// Finding 41 of the review: the containment step of `local_blocker` (a
/// node whose Hearth folder is, on disk, inside it waits for that folder)
/// is needed when the circle it closes is to be broken by another member.
/// The device holds `a` (Y) and `b/p` (X holding P); Hearth renames `a`
/// out of the way, takes `p` out to the top as `a`, puts `b` into it as
/// `z`, and renames the first `a` to `b`. Three waits make a circle: X
/// cannot enter P while P is inside it on disk; P wants the name `a`,
/// which Y holds; Y wants the name `b`, which X holds. The members that
/// hold a wanted name are X and Y, and Y, the lower node, is the one to
/// step to a parking name. Only Y's own pass can make that step, and it
/// sees the circle only by following X's wait into P: without the step
/// the three wait for each other and are listed `Stuck`.
// Short names as the tests use them throughout: `w` the world, `e` the
// engine, and their few short-lived values.
#[allow(clippy::many_single_char_names)]
#[test]
fn finding_41_a_circle_through_a_folder_inside_the_one_it_enters_is_broken_by_another_member() {
    for rules in [VolumeRules::LINUX, VolumeRules::WINDOWS] {
        let (mut w, mut e) = synced(
            4101,
            rules,
            &[
                (&["a", "y.txt"], b"y"),
                (&["b", "x.txt"], b"x"),
                (&["b", "p", "p.txt"], b"p"),
            ],
        );
        let id = |w: &World, path: &[&str]| w.remote.id_at(path).expect("on Hearth");
        let (y, x, p) = (id(&w, &["a"]), id(&w, &["b"]), id(&w, &["b", "p"]));
        // The circle is broken by Y only when Y is the lower of the two
        // name holders; the scene is built so, and says so.
        let obs = e.observe().expect("ok");
        let node_of = |r: &RemoteId| {
            obs.nodes
                .iter()
                .find(|n| n.remote.as_ref().is_some_and(|x| &x.id == r))
                .expect("a node")
                .node
        };
        assert!(node_of(&y) < node_of(&x), "{rules:?}: Y is the lower node");
        let from = w.remote.log.len();
        w.remote.client_move(&["a"], &["t"]);
        w.remote.client_move(&["b", "p"], &["a"]);
        w.remote.client_move(&["b"], &["a", "z"]);
        w.remote.client_move(&["t"], &["b"]);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        let problems = e.observe().expect("ok").problems;
        assert!(problems.is_empty(), "{rules:?}: {problems:#?}");
        assert_eq!(w.remote.id_at(&["b"]), Some(y), "{rules:?}");
        assert_eq!(w.remote.id_at(&["a"]), Some(p), "{rules:?}");
        assert_eq!(w.remote.id_at(&["a", "z"]), Some(x), "{rules:?}");
        assert_eq!(w.fs.read_file(&["b", "y.txt"]).as_deref(), Some(&b"y"[..]));
        assert_eq!(
            w.fs.read_file(&["a", "z", "x.txt"]).as_deref(),
            Some(&b"x"[..])
        );
        assert_eq!(w.fs.read_file(&["a", "p.txt"]).as_deref(), Some(&b"p"[..]));
        // The device follows Hearth: it sends no write.
        let asked = w.remote.busy_requests_since(from);
        assert!(
            !asked.iter().any(|r| r.starts_with("delete")
                || r.starts_with("move")
                || r == "make_folder"
                || r.starts_with("create")),
            "{rules:?}: {asked:?}"
        );
    }
}

/// Review note 31: a `retention` listing may miss an entry that changed
/// while its pages were read; the feed from its cursor delivers it (6.4,
/// F6). The entry keeps its node and base: the edit is a plain download,
/// with no deletion here, no conflict copy and nothing in the trash.
#[test]
fn note_31_an_entry_changed_during_a_retention_listing_keeps_its_node() {
    let (mut w, mut e) = setup(3101, VolumeRules::LINUX);
    w.remote.limits.page_max = 1;
    for f in ["a.txt", "b.txt", "c.txt"] {
        w.remote.client_write(&[f], f.as_bytes());
    }
    settle(&mut w, &mut e);
    let b = w.remote.id_at(&["b.txt"]).expect("there");
    let node_of = |e: &Engine<MemStore>| {
        e.observe()
            .expect("ok")
            .nodes
            .iter()
            .find(|n| n.remote.as_ref().is_some_and(|r| r.id == b))
            .map(|n| n.node)
    };
    let node = node_of(&e).expect("held");
    w.remote.client_write(&["k.txt"], b"k");
    w.remote.expire_markers();
    e.notify(Event::RemoteHint);
    let before = w.remote.log.len();
    while !w.remote.log[before..].iter().any(|r| r == "tree") {
        assert_eq!(
            e.step(&mut w.env()).expect("ok"),
            crate::engine::StepOutcome::Worked
        );
    }
    // `b.txt` changes after the listing's first page, which leaves it out
    // of the pages still to come (its id is above the first page's).
    w.remote.client_write(&["b.txt"], b"b, edited on the web");
    w.remote
        .listing_skips
        .insert(b.0.parse().expect("a number"));
    settle(&mut w, &mut e);
    assert!(
        w.remote.log[before..]
            .iter()
            .filter(|r| *r == "tree")
            .count()
            > 1,
        "the listing took several pages"
    );
    assert_converged(&w, &e);
    assert_eq!(node_of(&e), Some(node), "the same node");
    assert_eq!(
        w.fs.read_file(&["b.txt"]).as_deref(),
        Some(&b"b, edited on the web"[..])
    );
    assert_empty(&conflict_copies(&w));
    assert!(w.fs.trash.is_empty(), "nothing removed here");
}

/// Review note 34: the fake Hearth pages a listing by id, as 6.4 says
/// Hearth does: an entry removed between two pages makes no unchanged one
/// skip the listing.
#[test]
fn note_34_the_fake_pages_a_listing_by_id() {
    use crate::remote::Remote;
    let mut w = World::new(3401, VolumeRules::LINUX);
    for f in ["a", "b", "c", "d"] {
        w.remote.client_write(&[f], f.as_bytes());
    }
    let home = crate::ids::MountId("home".into());
    let first = w.remote.tree(&home, None, None, 2).expect("a page");
    let mut seen: Vec<String> = first.entries.iter().map(|x| x.name.clone()).collect();
    w.remote.client_delete(&["a"]);
    let mut page = first.page;
    while let Some(p) = page {
        let next = w.remote.tree(&home, None, Some(&p), 2).expect("a page");
        seen.extend(next.entries.iter().map(|x| x.name.clone()));
        page = next.page;
    }
    for f in ["b", "c", "d"] {
        assert!(seen.iter().any(|s| s == f), "{f} listed: {seen:?}");
    }
    assert!(
        w.remote.tree(&home, None, Some("p:x"), 2).is_err(),
        "an invalid page is refused"
    );
}

/// Review note 35: the fake Hearth refuses names by its own reading of
/// the contract's section 13, with the section's `details.reason`, not
/// by the engine's (`names::remote_refusal`), and accepts what section 13
/// accepts that Windows would not.
#[test]
fn note_35_the_fake_refuses_names_as_section_13_says() {
    use crate::remote::{Epochs, Remote, RemoteError};
    let mut w = World::new(3501, VolumeRules::LINUX);
    w.remote.client_mkdir(&["d"]);
    let d = w.remote.id_at(&["d"]).expect("there");
    let long = "x".repeat(251);
    let decomposed = "A\u{30a}ngstr\u{f6}m";
    for (name, reason) in [
        ("", "empty"),
        ("..", "dot"),
        (long.as_str(), "too_long"),
        ("a\\b", "separator"),
        ("a\u{7}", "control"),
        ("   ", "blank"),
        (".PART", "reserved"),
        (decomposed, "not_nfc"),
    ] {
        match w.remote.make_folder(&d, name, &Epochs::none()) {
            Err(RemoteError::Api(a)) => {
                assert_eq!(a.status, 422, "{name:?}");
                assert_eq!(a.details.reason.as_deref(), Some(reason), "{name:?}");
            }
            other => panic!("{name:?} accepted: {other:?}"),
        }
    }
    for name in ["CON", "trailing. ", "a<b>:c", ".hearthsync", "-dash"] {
        assert!(
            w.remote.make_folder(&d, name, &Epochs::none()).is_ok(),
            "{name:?} is Hearth's to accept"
        );
    }
}

/// Review note 36: the test kit's disk is no kinder than a real one where
/// the scanner's change detection is concerned: a truncate moves the
/// file's modification time, an exchange moves both folders' times, and
/// `remove_temp` unlinks one file, refusing a folder.
#[test]
fn note_36_the_fake_disk_moves_times_as_a_disk_does() {
    use crate::fs::Fs;
    use crate::names::LocalPath;
    let mut fs = crate::testkit::FakeFs::new(VolumeRules::LINUX);
    fs.write(&["a", "f"], b"content");
    fs.write(&["b", "g"], b"other");
    let at = |fs: &mut crate::testkit::FakeFs, p: &[&str]| {
        fs.stat(&LocalPath::from_strs(p))
            .expect("ok")
            .expect("there")
            .mtime_ns
    };
    let f0 = at(&mut fs, &["a", "f"]);
    fs.truncate(&LocalPath::from_strs(&["a", "f"]), 3)
        .expect("ok");
    assert!(at(&mut fs, &["a", "f"]) > f0, "a truncate is a change");
    let (a0, b0) = (at(&mut fs, &["a"]), at(&mut fs, &["b"]));
    fs.exchange(
        &LocalPath::from_strs(&["a", "f"]),
        &LocalPath::from_strs(&["b", "g"]),
    )
    .expect("ok");
    assert!(at(&mut fs, &["a"]) > a0 && at(&mut fs, &["b"]) > b0);
    fs.mkdir_all(&[".hearthsync", "tmp", "d"]);
    fs.write(&[".hearthsync", "tmp", "d", "x"], b"x");
    assert!(
        fs.remove_temp(&LocalPath::from_strs(&[".hearthsync", "tmp", "d"]))
            .is_err()
    );
    assert!(
        fs.exists(&[".hearthsync", "tmp", "d", "x"]),
        "nothing removed"
    );
}

/// E38 from the simulator (seed e38-a-folder-retyped-on-the-device-whose-
/// child-hearth-kept-is-stuck), in E10's family and by the lead's ruling:
/// the web edits `n1.jpg/n2.jpg` while the device deletes the folder
/// `n1.jpg` and makes a file of that name. Hearth's folder and the child it
/// kept stay a folder, on both sides; the device's file becomes an
/// ordinary conflict copy beside it and syncs as a file. Nothing is
/// listed `Stuck`.
#[test]
fn e38_a_folder_retyped_on_the_device_whose_child_hearth_kept() {
    for rules in [VolumeRules::LINUX, VolumeRules::WINDOWS] {
        let (mut w, mut e) = synced(3801, rules, &[(&["n1.jpg", "n2.jpg"], b"old")]);
        w.remote
            .client_write(&["n1.jpg", "n2.jpg"], b"edited on the web");
        w.fs.remove(&["n1.jpg"]);
        w.fs.write(&["n1.jpg"], b"a file now");
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        let problems = e.observe().expect("ok").problems;
        assert!(problems.is_empty(), "{rules:?}: {problems:#?}");
        assert_eq!(
            w.remote.read_path(&["n1.jpg", "n2.jpg"]).as_deref(),
            Some(&b"edited on the web"[..]),
            "{rules:?}"
        );
        let copies = conflict_copies(&w);
        assert_eq!(copies.len(), 1, "{rules:?}: {copies:?}");
        assert_eq!(
            copies.values().next().map(Vec::as_slice),
            Some(&b"a file now"[..])
        );
    }
}

/// E38's other seed (e38-a-folder-retyped-on-the-web-with-a-new-child-on-
/// the-device-is-stuck): the web makes `d1`, the device makes `d1/p2` in
/// it, and the web turns `d1` into a file. The folder, holding what the
/// device made in it, stays a folder on both sides; Hearth's file becomes
/// an ordinary conflict copy beside it. Nothing is listed `Stuck`.
#[test]
fn e38_a_folder_retyped_on_the_web_with_a_new_child_on_the_device() {
    for rules in [VolumeRules::LINUX, VolumeRules::WINDOWS] {
        let (mut w, mut e) = setup(3802, rules);
        w.remote.client_mkdir(&["d1"]);
        settle(&mut w, &mut e);
        w.fs.write(&["d1", "p2"], b"made on the device");
        w.remote.client_delete(&["d1"]);
        w.remote.client_write(&["d1"], b"a file on the web");
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        let problems = e.observe().expect("ok").problems;
        assert!(problems.is_empty(), "{rules:?}: {problems:#?}");
        assert_converged(&w, &e);
        assert_eq!(
            w.remote.read_path(&["d1", "p2"]).as_deref(),
            Some(&b"made on the device"[..]),
            "{rules:?}"
        );
        let copies = conflict_copies(&w);
        assert_eq!(copies.len(), 1, "{rules:?}: {copies:?}");
        assert_eq!(
            copies.values().next().map(Vec::as_slice),
            Some(&b"a file on the web"[..])
        );
    }
}

/// E39 from the simulator (seed e39-a-download-the-disk-denied-is-not-
/// tried-again-when-allowed), by the lead's ruling: a download the disk
/// refused for its access rules is listed `denied`, and tried again when
/// the watcher reports its folder, as a refused read is (E22). Here the
/// system refuses the engine its look at the new file's place; once the
/// person gives the right back and the folder is reported, the file comes
/// down.
#[test]
fn e39_a_denied_download_is_tried_again_when_its_folder_is_reported() {
    let (mut w, mut e) = synced(3901, VolumeRules::LINUX, &[(&["d", "a.txt"], b"a")]);
    w.remote.client_write(&["d", "f.txt"], b"from the web");
    w.fs.denied
        .push(crate::names::LocalPath::from_strs(&["d", "f.txt"]));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let listed: Vec<_> = e
        .observe()
        .expect("ok")
        .problems
        .into_iter()
        .map(|p| p.kind)
        .collect();
    assert_eq!(listed, vec![crate::tree::ProblemKind::Denied]);
    assert!(!w.fs.exists(&["d", "f.txt"]));
    w.fs.denied.clear();
    e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
        "d",
    ])));
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["d", "f.txt"]).as_deref(),
        Some(&b"from the web"[..])
    );
    assert_empty(&e.observe().expect("ok").problems);
    assert_converged(&w, &e);
}

/// Lets the slow timer's period pass (and not the full rescan's), and runs
/// to idle again.
fn after_one_slow_period(w: &mut World, e: &mut Engine<MemStore>) {
    let period = i64::try_from(e.config().problem_retry_s).expect("small");
    w.clock.advance(period * 1_000_000_000 + 1);
    settle(w, e);
}

/// How many times Hearth was asked for a file's bytes so far.
fn reads_of_hearth(w: &World) -> usize {
    w.remote.log.iter().filter(|r| *r == "read").count()
}

/// E39, the lead's ruling: the slow timer looks again at the folder a
/// refused download goes into, on the disk alone. Here the folder has no
/// write permission, so the download's move into it is refused and the file
/// is listed `denied`. While the folder stays closed, a slow period passes
/// with no request at all (R46). Then the person opens it again, and no
/// watcher event says so: the next slow period's look finds it open, and
/// the file comes down, long before the full rescan.
#[test]
fn e39_a_denied_download_goes_ahead_on_the_slow_timer_once_its_folder_opens() {
    let (mut w, mut e) = synced(3902, VolumeRules::LINUX, &[(&["d", "a.txt"], b"a")]);
    let d = crate::names::LocalPath::from_strs(&["d"]);
    w.fs.read_only.push(d.clone());
    w.remote.client_write(&["d", "f.txt"], b"from the web");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let listed: Vec<_> = e
        .observe()
        .expect("ok")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect();
    assert_eq!(
        listed,
        vec![(crate::tree::ProblemKind::Denied, "d/f.txt".to_owned())]
    );
    assert!(!w.fs.exists(&["d", "f.txt"]));
    let reads = reads_of_hearth(&w);

    let from = w.remote.log.len();
    after_one_slow_period(&mut w, &mut e);
    let asked = w.remote.busy_requests_since(from);
    assert!(
        asked.is_empty(),
        "a folder still closed costs no request: {asked:?}"
    );
    assert!(
        w.fs.calls.contains(&"may_write_in"),
        "the folder was looked at"
    );
    assert_eq!(e.observe().expect("ok").problems.len(), 1, "still listed");

    w.fs.read_only.clear();
    after_one_slow_period(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["d", "f.txt"]).as_deref(),
        Some(&b"from the web"[..])
    );
    assert_eq!(reads_of_hearth(&w), reads + 1, "fetched once more, once");
    assert_empty(&e.observe().expect("ok").problems);
    assert_converged(&w, &e);
}

/// E39 as the simulator's seed has it (e39-a-download-the-disk-denied-is-
/// not-tried-again-when-allowed): the system refuses the engine its look at
/// the new file's place; the right comes back with no watcher event, and the
/// slow timer's look at the place brings the file down.
#[test]
fn e39_a_denied_place_is_looked_at_again_on_the_slow_timer() {
    let (mut w, mut e) = synced(3903, VolumeRules::LINUX, &[(&["d", "a.txt"], b"a")]);
    w.remote.client_write(&["d", "f.txt"], b"from the web");
    w.fs.denied
        .push(crate::names::LocalPath::from_strs(&["d", "f.txt"]));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(e.observe().expect("ok").problems.len(), 1);
    let from = w.remote.log.len();
    after_one_slow_period(&mut w, &mut e);
    let asked = w.remote.busy_requests_since(from);
    assert!(asked.is_empty(), "still refused: no request: {asked:?}");
    w.fs.denied.clear();
    after_one_slow_period(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["d", "f.txt"]).as_deref(),
        Some(&b"from the web"[..])
    );
    assert_empty(&e.observe().expect("ok").problems);
    assert_converged(&w, &e);
}

/// E38 in the device's order (seed e38-a-folder-retyped-on-the-device-
/// whose-child-hearth-kept-is-stuck), by the E10 and E38 ruling: the device
/// deletes `n1.jpg/n2.jpg`, and the read of its folder finds it missing,
/// not yet confirmed; then the device turns the folder `n1.jpg` into a
/// file, while the web edits `n2.jpg`. The folder's delete is refused for
/// the edit; Hearth's folder and the child it kept stay, the device's file
/// becomes an ordinary conflict copy beside them, and the edit comes down.
/// Nothing is `Stuck`. It was: the child waited, while missing, on itself
/// (`Planner::unconfirmed_on_the_way`), its local picture went with the
/// retyped folder, and its confirmation then woke nothing.
#[test]
fn e38_a_child_missing_when_its_folder_is_retyped_on_the_device_comes_down() {
    for rules in [VolumeRules::LINUX, VolumeRules::WINDOWS] {
        let (mut w, mut e) = synced(3804, rules, &[(&["n1.jpg", "n2.jpg"], b"c1")]);
        w.remote.client_write(&["n1.jpg", "n2.jpg"], b"c4");
        w.fs.remove(&["n1.jpg", "n2.jpg"]);
        e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
            "n1.jpg",
        ])));
        for _ in 0..3 {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        w.fs.remove(&["n1.jpg"]);
        w.fs.write(&["n1.jpg"], b"c5");
        e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
        settle(&mut w, &mut e);
        let problems = e.observe().expect("ok").problems;
        assert!(problems.is_empty(), "{rules:?}: {problems:#?}");
        assert_converged(&w, &e);
        assert_eq!(
            w.fs.read_file(&["n1.jpg", "n2.jpg"]).as_deref(),
            Some(&b"c4"[..]),
            "{rules:?}: the edit came down into Hearth's folder"
        );
        let copies = conflict_copies(&w);
        assert_eq!(copies.len(), 1, "{rules:?}: {copies:?}");
        assert_eq!(copies.values().next().map(Vec::as_slice), Some(&b"c5"[..]));
        assert_nothing_lost(&w, &[b"c4", b"c5"]);
    }
}

/// E48 from the simulator (seed e48-a-folder-the-web-retyped-holding-a-
/// kept-edit-is-stuck), by the E10 and E38 ruling: the device renames the
/// synced folder `d1` to `f10.txt`, and the web then makes `f10.txt` a
/// file. The device takes `f10.txt/f7.txt` away for the folder's delete; a
/// program writes into it under the temporary name, and the examination
/// puts it back. The folder, holding that edit, stays a folder on both
/// sides and the edit reaches Hearth; Hearth's file becomes an ordinary
/// conflict copy beside it. Nothing is `Stuck`.
#[test]
fn e48_a_folder_the_web_retyped_holding_a_kept_edit_syncs() {
    for rules in [VolumeRules::LINUX, VolumeRules::WINDOWS] {
        let (mut w, mut e) = synced(
            4801,
            rules,
            &[(&["d1", "f6.txt"], b"c5"), (&["d1", "f7.txt"], b"c6")],
        );
        w.fs.rename(&["d1"], &["f10.txt"]);
        e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
        settle(&mut w, &mut e);
        assert_eq!(
            w.remote.read_path(&["f10.txt", "f7.txt"]).as_deref(),
            Some(&b"c6"[..]),
            "{rules:?}: the rename reached Hearth"
        );
        w.remote.client_delete(&["f10.txt"]);
        w.remote.client_write(&["f10.txt"], b"c19");
        // Both children are planned away in one pass; the program writes
        // into the second one taken away, after the first is gone.
        e.notify(Event::RemoteHint);
        let renames = |w: &World| {
            w.fs.calls
                .iter()
                .filter(|c| **c == "rename_noreplace")
                .count()
        };
        let before = renames(&w);
        for _ in 0..BOUND {
            if renames(&w) > before {
                break;
            }
            let _ = step_or_wake(&mut w, &mut e);
        }
        assert_eq!(renames(&w), before + 1, "{rules:?}: the first child went");
        w.fs.edit_after_call = Some(("rename_noreplace", b"c20".to_vec()));
        settle(&mut w, &mut e);
        assert!(w.fs.edit_after_call.is_none(), "{rules:?}: the edit landed");
        let problems = e.observe().expect("ok").problems;
        assert!(problems.is_empty(), "{rules:?}: {problems:#?}");
        assert_converged(&w, &e);
        let kept: Vec<_> = ["f6.txt", "f7.txt"]
            .into_iter()
            .filter_map(|f| w.remote.read_path(&["f10.txt", f]))
            .collect();
        assert_eq!(
            kept,
            vec![b"c20".to_vec()],
            "{rules:?}: the kept edit reached Hearth"
        );
        let copies = conflict_copies(&w);
        assert_eq!(copies.len(), 1, "{rules:?}: {copies:?}");
        assert_eq!(copies.values().next().map(Vec::as_slice), Some(&b"c19"[..]));
        assert_nothing_lost(&w, &[b"c5", b"c19", b"c20"]);
    }
}

/// E43 from the simulator (quick 131): a new file whose content Hearth
/// holds elsewhere goes up as a server copy (9.6), and meanwhile another
/// device made a file of that name. The copy is refused 409 `exists`, and
/// that is the name taken, not the source: an upload would be refused the
/// same way. It is answered as an upload's 409 (8.5) from the entry it
/// carries, and never sent again as a create. With the same content the
/// entry is adopted; with another, the two are planned as a creation
/// conflict and the device's file becomes a conflict copy.
#[test]
fn e43_a_copy_refused_for_a_taken_name_is_never_sent_again_as_a_create() {
    let big = |b: u8| vec![b; 1 << 20];
    for same in [true, false] {
        let (mut w, mut e) = synced(4301, VolumeRules::LINUX, &[(&["a.bin"], &big(1))]);
        w.fs.write(&["x.bin"], &big(1));
        let theirs = if same { big(1) } else { big(2) };
        w.remote.client_write(&["x.bin"], &theirs);
        let x = w.remote.id_at(&["x.bin"]).expect("there");
        let from = w.remote.log.len();
        e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
        settle(&mut w, &mut e);
        let asked: Vec<_> = w.remote.log[from..].to_vec();
        assert!(asked.iter().any(|r| r == "copy"), "{same}: {asked:?}");
        assert!(
            !asked.iter().any(|r| r == "create_file"),
            "{same}: a refused copy is not sent again as a create: {asked:?}"
        );
        assert_eq!(w.remote.id_at(&["x.bin"]), Some(x), "{same}: untouched");
        assert_eq!(w.remote.read_path(&["x.bin"]), Some(theirs.clone()));
        assert_converged(&w, &e);
        assert_eq!(conflict_copies(&w).len(), usize::from(!same), "{same}");
        assert_nothing_lost(&w, &[&big(1), &theirs]);
    }
}

/// E45 from the simulator (quick 15, 165), by the lead's ruling: the
/// device deletes the folder `d2` while the web renames `d2/f5.txt` to
/// `d2/other.txt`, an unchanged file renamed inside the folder. Plan 3.5's
/// row F keeps a child only if the other side edited or created it (rows B
/// and E), and R8 keeps only an item moved out of the deleted folder: a
/// rename within it is neither. So the file goes with its folder, its
/// content in Hearth's trash, and the folder's delete is never undone for
/// it. In both orders of reading the two sides.
#[test]
fn e45_a_file_renamed_inside_a_folder_the_device_deleted_goes_with_it() {
    for rules in [VolumeRules::LINUX, VolumeRules::WINDOWS] {
        for local_first in [true, false] {
            let tag = format!("{rules:?}, local first {local_first}");
            let (mut w, mut e) = synced(4501, rules, &[(&["d2", "f5.txt"], b"c3")]);
            w.remote
                .client_move(&["d2", "f5.txt"], &["d2", "other.txt"]);
            w.fs.remove(&["d2"]);
            if local_first {
                e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
                settle(&mut w, &mut e);
                e.notify(Event::RemoteHint);
            } else {
                e.notify(Event::RemoteHint);
                settle(&mut w, &mut e);
                e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
            }
            settle(&mut w, &mut e);
            assert!(!w.fs.exists(&["d2"]), "{tag}: the person's delete stands");
            assert!(w.remote.files().is_empty(), "{tag}: {:?}", w.remote.files());
            assert_converged(&w, &e);
            assert!(e.observe().expect("ok").problems.is_empty(), "{tag}");
            assert_nothing_lost(&w, &[b"c3"]);
        }
    }
}

/// E45's mirror and its deeper form, by the same ruling: the web deletes
/// the folder `d2` while the device renames `d2/f5.txt` inside it, or moves
/// it into `d2/sub` (also deleted): the file goes with the folder on the
/// device too (its content is in Hearth's trash), and the delete on Hearth
/// is not undone. A move out of `d2` still survives (R8,
/// `rulings::r8_moved_out_of_a_deleted_folder_survives`).
#[test]
fn e45_a_file_moved_within_a_folder_hearth_deleted_goes_with_it() {
    for into_sub in [false, true] {
        let tag = format!("into the subfolder {into_sub}");
        let (mut w, mut e) = synced(
            4502,
            VolumeRules::LINUX,
            &[(&["d2", "f5.txt"], b"c3"), (&["d2", "sub", "s.txt"], b"s")],
        );
        if into_sub {
            w.fs.rename(&["d2", "f5.txt"], &["d2", "sub", "other.txt"]);
        } else {
            w.fs.rename(&["d2", "f5.txt"], &["d2", "other.txt"]);
        }
        w.remote.client_delete(&["d2"]);
        e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
            "d2",
        ])));
        e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
            "d2", "sub",
        ])));
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert!(!w.fs.exists(&["d2"]), "{tag}: {:?}", w.fs.user_files());
        assert!(w.remote.files().is_empty(), "{tag}: {:?}", w.remote.files());
        assert_converged(&w, &e);
        assert!(e.observe().expect("ok").problems.is_empty(), "{tag}");
        assert_nothing_lost(&w, &[b"c3", b"s"]);
    }
}

/// E47 from the simulator (seed e47-a-removal-the-disk-denied-is-not-tried-
/// again-when-allowed), the lead's ruling, as E39 for a removal: Hearth
/// deletes `d3/README` while the disk denies the device that file. The
/// removal is refused and listed `denied`, and the file stays. While the
/// disk still refuses, a slow period passes with nothing done. When the
/// right comes back, a read of its folder brings the removal; with no
/// event, the slow timer's look at the place on the disk alone does. No
/// request either way, and the listing stays until the removal is done.
#[test]
fn e47_a_denied_removal_is_tried_again_once_the_disk_allows_it() {
    for told in [true, false] {
        let tag = format!("folder reported {told}");
        let (mut w, mut e) = synced(4701, VolumeRules::MACOS, &[(&["d3", "README"], b"c1")]);
        w.fs.denied
            .push(crate::names::LocalPath::from_strs(&["d3", "README"]));
        w.remote.client_delete(&["d3", "README"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        let listed: Vec<_> = e
            .observe()
            .expect("ok")
            .problems
            .into_iter()
            .map(|p| (p.kind, p.path))
            .collect();
        assert_eq!(
            listed,
            vec![(crate::tree::ProblemKind::Denied, "d3/README".to_owned())],
            "{tag}"
        );
        assert!(w.fs.exists(&["d3", "README"]), "{tag}");
        after_one_slow_period(&mut w, &mut e);
        assert!(w.fs.exists(&["d3", "README"]), "{tag}: still refused");
        assert_eq!(e.observe().expect("ok").problems.len(), 1, "{tag}");
        let from = w.remote.log.len();
        w.fs.denied.clear();
        if told {
            e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
                "d3",
            ])));
            settle(&mut w, &mut e);
        } else {
            after_one_slow_period(&mut w, &mut e);
        }
        assert!(!w.fs.exists(&["d3", "README"]), "{tag}: removed");
        let asked = w.remote.busy_requests_since(from);
        assert!(asked.is_empty(), "{tag}: no request: {asked:?}");
        assert_empty(&e.observe().expect("ok").problems);
        assert_converged(&w, &e);
        assert_nothing_lost(&w, &[b"c1"]);
    }
}
