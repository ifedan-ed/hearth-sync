//! The store contract as tests, run against every implementation: the
//! in-memory store in this crate's tests and the SQLite store in its
//! crate's tests. Two implementations that pass the same suite, and agree
//! with each other on random batches, are what lets the simulator's runs on
//! `MemStore` speak for the real database.
//!
//! Each function takes a constructor of fresh, empty stores and panics with
//! a description (and the seed, for random cases) when the store breaks a
//! promise. Random cases use a small seeded generator so a failure replays
//! from the seed printed.

use std::fmt::Write as _;

use crate::ids::{
    ConflictId, Cursor, Etag, FileId, Hash, Kind, MountId, NodeId, OpId, Perms, RecoveredId,
    RemoteId,
};
use crate::memstore::MemStore;
use crate::names::{LocalName, LocalPath, NameKey};
use crate::store::{MetaKey, Store, StoreError, Write, check_consistency};
use crate::tree::{
    Condition, ConflictRow, Crypt, FolderListRow, ListReason, Listing, LocalRow, MassCountRow,
    MountKind, MountRow, OpKind, OpRow, OpState, ProblemKind, ProblemRow, RecoveredRow, RemoteRow,
    RowSource, Side, Subject, SwapAt, SwapMemberRow, SwapStep, SyncedRow, TransferRow,
};

/// A complete, deterministic text of everything a store holds, for
/// comparing two stores or a store before and after a failed batch. (A
/// write into a `String` cannot fail: its results are dropped.)
pub fn dump(store: &dyn Store) -> String {
    let mut out = String::new();
    for k in MetaKey::ALL {
        if let Ok(Some(v)) = store.meta(k) {
            let _ = writeln!(out, "meta {} = {v}", k.as_str());
        }
    }
    for m in store.mounts().unwrap_or_default() {
        let _ = writeln!(out, "{m:?}");
    }
    for n in store.all_nodes().unwrap_or_default() {
        let _ = writeln!(out, "{:?}", store.node(n).ok().flatten());
        if let Ok(Some(h)) = store.removal_approval(n) {
            let _ = writeln!(out, "  removal approved for {h:?}");
        }
        let _ = writeln!(
            out,
            "  local kids {:?} synced kids {:?}",
            store.local_children(n).unwrap_or_default(),
            store.synced_children(n).unwrap_or_default()
        );
    }
    for o in store.ops().unwrap_or_default() {
        let _ = writeln!(out, "{o:?}");
        let _ = writeln!(out, "  {:?}", store.transfer(o.id).ok().flatten());
        for m in store.swap_members(o.id).unwrap_or_default() {
            let _ = writeln!(out, "  {m:?}");
        }
    }
    // The journal's indexed reads, so two stores are compared on them too.
    let _ = writeln!(out, "op count {:?}", store.op_count());
    for now in RUNNABLE_TIMES {
        let _ = writeln!(
            out,
            "runnable at {now}: {:?} {:?}, page {:?}",
            store.count_runnable_ops(now),
            store.runnable_ops(now, 0, usize::MAX),
            store.runnable_ops(now, 1, 2)
        );
    }
    for state in OpState::ALL {
        let _ = writeln!(out, "in {state:?}: {:?}", store.ops_in_states(&[state]));
        for kind in [OpKind::Download, OpKind::Upload] {
            let _ = writeln!(
                out,
                "  {kind:?} bytes left {:?}, but op 1 {:?}",
                store.transfer_bytes_left(kind, state, None),
                store.transfer_bytes_left(kind, state, Some(OpId(1)))
            );
        }
    }
    for p in store.problems().unwrap_or_default() {
        let _ = writeln!(out, "{p:?}");
    }
    for h in store.recovered().unwrap_or_default() {
        let _ = writeln!(out, "{h:?}");
    }
    for c in store.conflicts().unwrap_or_default() {
        let _ = writeln!(out, "{c:?}");
    }
    let _ = writeln!(out, "dirty {:?}", store.dirty(None, usize::MAX));
    let _ = writeln!(out, "waiting {:?}", store.waiting(usize::MAX));
    for w in store.waiting(usize::MAX).unwrap_or_default() {
        let _ = writeln!(out, "  {w} waits; waiters on it {:?}", store.waiters_on(w));
    }
    let _ = writeln!(
        out,
        "waiters on any {:?}",
        store.waiters_on(crate::store::WAIT_ANY)
    );
    let _ = writeln!(out, "unselected {:?}", store.unselected());
    let _ = writeln!(out, "folder lists {:?}", store.folder_lists());
    let _ = writeln!(out, "mass counts {:?}", store.mass_counts());
    for m in ["home", "share"] {
        for side in [Side::Local, Side::Remote] {
            let _ = writeln!(
                out,
                "mass counted {m} {side:?} {:?}",
                store.mass_counted_nodes(&MountId(m.into()), side)
            );
            // The items an approval carries are not among the count's
            // own: asked by node, over the random batches' universe.
            let carried: Vec<_> = (1..=8)
                .map(|n| store.mass_counted(&MountId(m.into()), side, NodeId(n)))
                .collect();
            let _ = writeln!(out, "mass counted or carried {m} {side:?} {carried:?}");
            let _ = writeln!(
                out,
                "mass carried {m} {side:?} {:?}",
                store.mass_approved_nodes(&MountId(m.into()), side)
            );
        }
    }
    let _ = writeln!(out, "departed {:?}", store.remote_departed());
    let _ = writeln!(out, "trashed {:?}", store.synced_trashed());
    out
}

fn mount(id: &str, root: u64) -> MountRow {
    MountRow {
        id: MountId(id.into()),
        kind: MountKind::Home,
        storage: "home:1".into(),
        epoch: "e1".into(),
        root_remote: RemoteId(format!("r{root}")),
        root_node: NodeId(root),
        local_path: vec![],
        perms: Perms(31),
        owner: format!("owner-of-{id}"),
        owner_name: format!("Owner of {id}"),
        trash: true,
        versions: true,
        prompt_ask: false,
        selected: true,
        cursor: Some(Cursor("c1".into())),
        listing: Some(Listing {
            reason: ListReason::Relist,
            page: Some("p".into()),
            cursor: None,
            generation: 3,
        }),
        caught_up: true,
        caught_up_round: 7,
    }
}

fn remote(n: u64, parent: Option<u64>, name: &str, kind: Kind) -> RemoteRow {
    RemoteRow {
        node: NodeId(n),
        id: RemoteId(format!("r{n}")),
        mount: MountId("home".into()),
        parent: parent.map(|p| RemoteId(format!("r{p}"))),
        name: name.into(),
        kind,
        size: n * 10,
        mtime_us: -5,
        etag: (kind == Kind::File).then(|| Etag(format!("e{n}"))),
        hash: (kind == Kind::File).then(|| Hash::of(name.as_bytes())),
        exec: n.is_multiple_of(2),
        seq: n,
        crypt: Crypt::None,
        departed: None,
        listed: 0,
        // Each reading, so every store writes and reads all three.
        source: match n % 3 {
            0 => RowSource::Feed,
            1 => RowSource::Listing,
            _ => RowSource::Answer,
        },
    }
}

fn local(n: u64, parent: Option<u64>, name: &str, kind: Kind) -> LocalRow {
    LocalRow {
        node: NodeId(n),
        parent: parent.map(NodeId),
        name: LocalName(name.as_bytes().to_vec()),
        key: NameKey(name.to_lowercase()),
        kind,
        file_id: FileId {
            volume: 1,
            id: u128::from(n) << 70,
        },
        size: n,
        mtime_ns: i64::MIN + 1,
        ctime_ns: i64::MAX,
        exec: false,
        hash: (kind == Kind::File).then(|| Hash::of(&n.to_le_bytes()[..1])),
        birth_ns: n.is_multiple_of(2).then_some(i64::MIN + 7),
    }
}

fn synced(n: u64, parent: Option<u64>, name: &str, kind: Kind) -> SyncedRow {
    SyncedRow {
        node: NodeId(n),
        parent: parent.map(NodeId),
        name: name.into(),
        kind,
        size: n,
        hash: (kind == Kind::File).then(|| Hash::of(&n.to_le_bytes()[..1])),
        remote_etag: Some(Etag(format!("e{n}"))),
        local_file_id: FileId { volume: 2, id: 3 },
        local_mtime_ns: 9,
        exec: true,
        // Both values of the mark travel through both stores.
        trashed: (n % 2 == 1).then(|| RemoteId(format!("was-r{n}"))),
        removed_alone: n.is_multiple_of(3),
        outside_versions: n % 4 == 1,
    }
}

fn op(id: u64, node: u64) -> OpRow {
    OpRow {
        id: OpId(id),
        kind: nth(&OpKind::ALL, id),
        node: NodeId(node),
        state: nth(&OpState::ALL, id),
        attempt: 2,
        next_try_ns: Some(-1),
        condition: Some(match id % 5 {
            0 => Condition::IfMatch(Etag("x".into())),
            1 => Condition::IfHash(Hash::of(b"c")),
            2 => Condition::IfNoneMatch,
            3 => Condition::IfSeq(u64::MAX >> 12),
            _ => Condition::UnchangedSince(Cursor("c9".into())),
        }),
        target_parent: Some(NodeId(1)),
        target_name: Some("t\u{e9}".into()),
        expect_hash: Some(Hash::of(b"t")),
        created_ns: 5,
        counted_in: id.is_multiple_of(2).then(|| MountId("share:1".into())),
    }
}

/// The times the journal's runnable reads are compared at: before, at and
/// after every retry time the random batches write (none, -1, 5).
const RUNNABLE_TIMES: [i64; 5] = [i64::MIN, -1, 0, 5, i64::MAX];

/// The rows of a small tree: root folder 1, folder 2 inside, files 3 and 4.
fn swap_member(op: u64, ord: u32, node: u64) -> SwapMemberRow {
    SwapMemberRow {
        op: OpId(op),
        ord,
        node: NodeId(node),
        step: if ord == 2 {
            SwapStep::Make
        } else {
            SwapStep::Move
        },
        from_parent: (ord != 2).then_some(NodeId(2)),
        from_name: (ord != 2).then(|| format!("from-{ord}\u{e9}")),
        to_parent: Some(NodeId(2)),
        to_name: format!("to-{ord}"),
        condition: match ord {
            0 => Some(Condition::IfSeq(u64::MAX >> 1)),
            1 => Some(Condition::IfMatch(Etag("e\u{e9}".into()))),
            _ => None,
        },
        at: nth(
            &[SwapAt::From, SwapAt::Aside, SwapAt::To, SwapAt::Elsewhere],
            u64::from(ord),
        ),
        verify: ord == 1,
    }
}

fn folder_list(mount: &str, folder: &str, page: Option<&str>) -> FolderListRow {
    FolderListRow {
        mount: MountId(mount.into()),
        folder: RemoteId(folder.into()),
        page: page.map(str::to_owned),
    }
}

fn mass_count(mount: &str, side: Side, count: u64) -> MassCountRow {
    MassCountRow {
        mount: MountId(mount.into()),
        side,
        count,
        examples: Vec::new(),
        quiet: None,
    }
}

fn base_batch() -> Vec<Write> {
    let m = MountId("home".into());
    let mut b = vec![Write::PutMount(mount("home", 1))];
    for n in 1..=4 {
        b.push(Write::PutNode(NodeId(n), m.clone()));
    }
    b.push(Write::PutRemote(remote(1, None, "", Kind::Folder)));
    b.push(Write::PutLocal(local(1, None, "", Kind::Folder)));
    b.push(Write::PutSynced(synced(1, None, "", Kind::Folder)));
    b.push(Write::PutRemote(remote(2, Some(1), "Docs", Kind::Folder)));
    b.push(Write::PutLocal(local(2, Some(1), "Docs", Kind::Folder)));
    b.push(Write::PutSynced(synced(2, Some(1), "Docs", Kind::Folder)));
    b.push(Write::PutRemote(remote(3, Some(2), "a.txt", Kind::File)));
    b.push(Write::PutLocal(local(3, Some(2), "a.txt", Kind::File)));
    b.push(Write::PutSynced(synced(3, Some(2), "a.txt", Kind::File)));
    let mut r4 = remote(4, Some(2), "B.txt", Kind::File);
    r4.departed = Some(9);
    r4.listed = 4;
    b.push(Write::PutRemote(r4));
    b.push(Write::PutLocal(local(4, Some(2), "B.txt", Kind::File)));
    b
}

/// Every kind of row goes in and comes out unchanged.
///
/// # Panics
///
/// When the store breaks a promise of the contract, with a description of it
/// (and the seed, for random cases).
// Every row type of the store, round-tripped in one test.
#[allow(clippy::too_many_lines)]
pub fn round_trips_every_row<S: Store>(make: &dyn Fn() -> S) {
    let mut s = make();
    let mut b = base_batch();
    b.push(Write::PutMeta(MetaKey::InstanceId, "inst-\u{e9}".into()));
    b.push(Write::PutMeta(MetaKey::NextNode, "5".into()));
    b.push(Write::PutOp(op(10, 3)));
    b.push(Write::PutOp(op(11, 4)));
    b.push(Write::PutTransfer(TransferRow {
        op: OpId(10),
        temp: Some(LocalPath::from_strs(&[".hearthsync", "tmp", "op10"])),
        upload_id: Some("u_x".into()),
        total: u64::MAX >> 1,
        chunk_size: 8 << 20,
        done: 3,
        expect_etag: Some(Etag("e".into())),
        new_file_id: Some(FileId {
            volume: u64::MAX,
            id: u128::MAX,
        }),
        aside: Some(LocalPath(vec![LocalName(vec![0xff])])),
    }));
    b.push(Write::PutProblem(ProblemRow {
        subject: Subject::Node(NodeId(3)),
        kind: ProblemKind::Locked,
        reason: "locked by ada".into(),
        first_ns: 1,
        last_ns: 2,
        count: 3,
    }));
    b.push(Write::PutProblem(ProblemRow {
        subject: Subject::Path(LocalPath(vec![LocalName(vec![0xfe, 0x01])])),
        kind: ProblemKind::NameRefused,
        reason: "not utf8".into(),
        first_ns: 1,
        last_ns: 1,
        count: 1,
    }));
    b.push(Write::PutRecovered(RecoveredRow {
        id: RecoveredId(1),
        original: LocalPath::from_strs(&[".hearthsync", "tmp", "op3"]),
        place: LocalPath::from_strs(&[".hearthsync", "recovered", "2026-11-24", "1-op3"]),
        hash: Some(Hash::of(b"x")),
        size: 1,
        at_ns: 77,
    }));
    b.push(Write::PutConflict(ConflictRow {
        id: ConflictId(1),
        node: NodeId(3),
        copy: NodeId(4),
        hash: None,
        name: "a (conflict d, 2026-11-24 10.00.00).txt".into(),
        at_ns: 8,
    }));
    b.push(Write::MarkDirty(NodeId(4)));
    b.push(Write::MarkDirty(NodeId(2)));
    b.push(Write::MarkDirty(NodeId(3)));
    b.push(Write::Wait(NodeId(3), NodeId(2)));
    b.push(Write::Wait(NodeId(1), crate::store::WAIT_ANY));
    b.push(Write::Unselect(NodeId(2)));
    b.push(Write::PutFolderList(folder_list("share", "f2", None)));
    b.push(Write::PutFolderList(folder_list(
        "home",
        "f9",
        Some("p\u{e9}"),
    )));
    b.push(Write::PutFolderList(folder_list("home", "f1", None)));
    b.push(Write::PutMassCount(mass_count("home", Side::Remote, 7)));
    b.push(Write::PutMassCount(MassCountRow {
        examples: vec![String::new(), "a/b\u{e9}.txt".into(), "x\ny".into()],
        quiet: Some(crate::tree::QuietStamp {
            boot_id: "9f0e-boot".into(),
            monotonic_ns: u64::MAX >> 1,
            quiet_ns: 86_399_999_999_999,
            wall_ns: -5,
        }),
        ..mass_count("home", Side::Local, u64::MAX >> 1)
    }));
    b.push(Write::PutMassCounted(
        MountId("home".into()),
        Side::Local,
        NodeId(4),
        OpKind::DeleteLocal,
        "p".into(),
    ));
    b.push(Write::PutMassCounted(
        MountId("home".into()),
        Side::Local,
        NodeId(2),
        OpKind::DeleteLocal,
        "p".into(),
    ));
    // Counting an item twice records it once.
    b.push(Write::PutMassCounted(
        MountId("home".into()),
        Side::Local,
        NodeId(4),
        OpKind::DeleteLocal,
        "p".into(),
    ));
    b.push(Write::PutMassCounted(
        MountId("home".into()),
        Side::Remote,
        NodeId(3),
        OpKind::DeleteLocal,
        "p".into(),
    ));
    b.push(Write::PutSwapMember(swap_member(10, 1, 4)));
    b.push(Write::PutSwapMember(swap_member(10, 0, 3)));
    b.push(Write::PutSwapMember(swap_member(10, 2, 2)));
    b.push(Write::PutSwapMember(swap_member(11, 0, 4)));
    b.push(Write::PutRemovalApproval(NodeId(3), Hash([7; 32])));
    b.push(Write::PutRemovalApproval(NodeId(4), Hash([8; 32])));
    b.push(Write::PutRemovalApproval(NodeId(4), Hash([9; 32])));
    b.push(Write::DelRemovalApproval(NodeId(2)));
    s.apply(b.clone()).expect("batch applies");
    assert_eq!(
        s.swap_members(OpId(10)).unwrap(),
        vec![
            swap_member(10, 0, 3),
            swap_member(10, 1, 4),
            swap_member(10, 2, 2)
        ]
    );
    assert_eq!(
        s.swap_members(OpId(11)).unwrap(),
        vec![swap_member(11, 0, 4)]
    );
    assert_eq!(s.removal_approval(NodeId(3)).unwrap(), Some(Hash([7; 32])));
    assert_eq!(s.removal_approval(NodeId(4)).unwrap(), Some(Hash([9; 32])));
    assert_eq!(s.removal_approval(NodeId(2)).unwrap(), None);

    let rec = s.node(NodeId(3)).unwrap().unwrap();
    assert_eq!(rec.remote, Some(remote(3, Some(2), "a.txt", Kind::File)));
    assert_eq!(rec.local, Some(local(3, Some(2), "a.txt", Kind::File)));
    assert_eq!(rec.synced, Some(synced(3, Some(2), "a.txt", Kind::File)));
    assert_eq!(s.mounts().unwrap(), vec![mount("home", 1)]);
    assert_eq!(
        s.meta(MetaKey::InstanceId).unwrap().as_deref(),
        Some("inst-\u{e9}")
    );
    assert_eq!(s.ops().unwrap(), vec![op(10, 3), op(11, 4)]);
    assert_eq!(s.transfer(OpId(10)).unwrap().unwrap().total, u64::MAX >> 1);
    assert_eq!(s.problems().unwrap().len(), 2);
    // One by its key, each as the whole list holds it; another subject
    // has none.
    for p in s.problems().unwrap() {
        assert_eq!(s.problem(&p.subject).unwrap(), Some(p));
    }
    assert_eq!(s.problem(&Subject::Node(NodeId(999))).unwrap(), None);
    assert_eq!(s.recovered().unwrap().len(), 1);
    assert_eq!(s.conflicts().unwrap().len(), 1);
    assert_eq!(s.dirty(None, 10).unwrap(), vec![NodeId(2), NodeId(4)]);
    assert_eq!(s.dirty(None, 1).unwrap(), vec![NodeId(2)]);
    assert_eq!(s.dirty(Some(NodeId(2)), 5).unwrap(), vec![NodeId(4)]);
    assert_eq!(s.waiting(10).unwrap(), vec![NodeId(1), NodeId(3)]);
    assert_eq!(s.waiters_on(NodeId(2)).unwrap(), vec![NodeId(3)]);
    assert_eq!(
        s.waiters_on(crate::store::WAIT_ANY).unwrap(),
        vec![NodeId(1)]
    );
    assert_eq!(s.unselected().unwrap(), vec![NodeId(2)]);
    assert_eq!(
        s.folder_lists().unwrap(),
        vec![
            folder_list("home", "f1", None),
            folder_list("home", "f9", Some("p\u{e9}")),
            folder_list("share", "f2", None),
        ]
    );
    let counts = s.mass_counts().unwrap();
    assert_eq!(counts.len(), 2);
    assert_eq!(counts[0].side, Side::Local);
    assert_eq!(counts[0].count, u64::MAX >> 1);
    assert_eq!(
        counts[0].examples,
        vec![
            String::new(),
            "a/b\u{e9}.txt".to_string(),
            "x\ny".to_string()
        ]
    );
    assert_eq!(counts[1], mass_count("home", Side::Remote, 7));
    let home = MountId("home".into());
    assert_eq!(
        s.mass_counted_nodes(&home, Side::Local).unwrap(),
        vec![NodeId(2), NodeId(4)]
    );
    assert!(
        s.mass_counted(&home, Side::Local, NodeId(4))
            .unwrap()
            .is_some()
    );
    assert!(
        s.mass_counted(&home, Side::Remote, NodeId(4))
            .unwrap()
            .is_none()
    );
    assert!(
        s.mass_counted(&MountId("share".into()), Side::Local, NodeId(4))
            .unwrap()
            .is_none()
    );
    // An approval carries the items it showed, each with its print:
    // still counted, no longer the count's own; an operation done on a
    // node takes away the items carried for it, and only those (E59).
    s.apply(vec![
        Write::ApproveMassItem(home.clone(), Side::Local, NodeId(2), OpKind::DeleteLocal, 7),
        Write::ApproveMassItem(
            home.clone(),
            Side::Local,
            NodeId(4),
            OpKind::DeleteLocal,
            u64::MAX,
        ),
    ])
    .expect("applies");
    assert_eq!(
        s.mass_counted(&home, Side::Local, NodeId(4)).unwrap(),
        Some(crate::tree::MassItem {
            kind: Some(OpKind::DeleteLocal),
            approved: true,
            shown: Some(u64::MAX),
            place: Some("p".into())
        }),
        "a print of all 64 bits reads back as written"
    );
    assert_empty(&s.mass_counted_nodes(&home, Side::Local).unwrap());
    assert!(
        s.mass_counted(&home, Side::Local, NodeId(4))
            .unwrap()
            .is_some()
    );
    s.apply(vec![
        Write::PutMassCounted(
            home.clone(),
            Side::Local,
            NodeId(5),
            OpKind::DeleteLocal,
            "p".into(),
        ),
        Write::DelApprovedMassCounted(NodeId(4)),
    ])
    .expect("applies");
    assert!(
        s.mass_counted(&home, Side::Local, NodeId(4))
            .unwrap()
            .is_none()
    );
    assert!(
        s.mass_counted(&home, Side::Local, NodeId(2))
            .unwrap()
            .is_some()
    );
    assert_eq!(
        s.mass_counted_nodes(&home, Side::Local).unwrap(),
        vec![NodeId(5)]
    );
    s.apply(vec![Write::DelApprovedMassCounted(NodeId(5))])
        .expect("applies");
    assert!(
        s.mass_counted(&home, Side::Local, NodeId(5))
            .unwrap()
            .is_some()
    );
    // An item counted since the approval keeps its first change; a new
    // change of a carried item replaces it, counted since the approval.
    s.apply(vec![Write::PutMassCounted(
        home.clone(),
        Side::Local,
        NodeId(5),
        OpKind::Download,
        "p".into(),
    )])
    .expect("applies");
    assert_eq!(
        s.mass_counted(&home, Side::Local, NodeId(5)).unwrap(),
        Some(crate::tree::MassItem {
            kind: Some(OpKind::DeleteLocal),
            approved: false,
            shown: None,
            place: Some("p".into())
        })
    );
    s.apply(vec![Write::ApproveMassItem(
        home.clone(),
        Side::Local,
        NodeId(5),
        OpKind::DeleteLocal,
        1 << 63,
    )])
    .expect("applies");
    // An item is found by its place while the count holds it, and leaves
    // the count alone (`DelMassCounted`).
    s.apply(vec![Write::PutMassCounted(
        home.clone(),
        Side::Local,
        NodeId(6),
        OpKind::DeleteLocal,
        "d/six.txt".into(),
    )])
    .expect("applies");
    assert_eq!(
        s.mass_counted_at(&home, Side::Local, "d/six.txt").unwrap(),
        Some(NodeId(6))
    );
    assert_eq!(
        s.mass_counted_at(&home, Side::Remote, "d/six.txt").unwrap(),
        None
    );
    s.apply(vec![Write::DelMassCounted(
        home.clone(),
        Side::Local,
        NodeId(6),
    )])
    .expect("applies");
    assert_eq!(
        s.mass_counted_at(&home, Side::Local, "d/six.txt").unwrap(),
        None
    );
    assert!(
        s.mass_counted(&home, Side::Local, NodeId(6))
            .unwrap()
            .is_none()
    );
    // The carried items are asked for apart from the count's own.
    assert_eq!(
        s.mass_approved_nodes(&home, Side::Local).unwrap(),
        vec![NodeId(2), NodeId(5)]
    );
    assert!(
        !s.mass_counted_nodes(&home, Side::Local)
            .unwrap()
            .contains(&NodeId(5))
    );
    assert_empty(&s.mass_approved_nodes(&home, Side::Remote).unwrap());
    assert_eq!(
        s.mass_counted(&home, Side::Local, NodeId(5)).unwrap(),
        Some(crate::tree::MassItem {
            kind: Some(OpKind::DeleteLocal),
            approved: true,
            shown: Some(1 << 63),
            place: Some("p".into())
        })
    );
    s.apply(vec![Write::PutMassCounted(
        home.clone(),
        Side::Local,
        NodeId(5),
        OpKind::Download,
        "p".into(),
    )])
    .expect("applies");
    assert_eq!(
        s.mass_counted(&home, Side::Local, NodeId(5)).unwrap(),
        Some(crate::tree::MassItem {
            kind: Some(OpKind::Download),
            approved: false,
            shown: None,
            place: Some("p".into())
        }),
        "a new change of a carried item is counted afresh, without its print"
    );
    // Ending a count removes its items, and only its own.
    s.apply(vec![Write::DelMassCount(home.clone(), Side::Local)])
        .expect("applies");
    assert_empty(&s.mass_counted_nodes(&home, Side::Local).unwrap());
    assert_eq!(
        s.mass_counted_nodes(&home, Side::Remote).unwrap(),
        vec![NodeId(3)]
    );
    assert_eq!(
        s.node_by_remote(&RemoteId("r4".into())).unwrap(),
        Some(NodeId(4))
    );
    assert_eq!(s.remote_departed().unwrap(), vec![NodeId(4)]);
    assert_eq!(
        s.nodes_by_file_id(local(4, None, "", Kind::File).file_id)
            .unwrap(),
        vec![NodeId(4)]
    );
    assert_eq!(
        s.local_children(NodeId(2)).unwrap(),
        vec![NodeId(3), NodeId(4)]
    );
    assert_eq!(
        s.local_child_by_key(NodeId(2), &NameKey("b.txt".into()))
            .unwrap(),
        Some(NodeId(4))
    );
    assert_eq!(
        s.remote_children(&RemoteId("r2".into())).unwrap(),
        vec![NodeId(3), NodeId(4)]
    );
    assert_eq!(s.synced_children(NodeId(2)).unwrap(), vec![NodeId(3)]);
    assert_eq!(s.count_nodes(&MountId("home".into())).unwrap(), 4);
    assert_empty(&check_consistency(&s).unwrap());

    // The same batch on the reference store gives the same dump.
    let mut reference = MemStore::new();
    reference.apply(b).unwrap();
    reference
        .apply(vec![Write::DelMassCount(home, Side::Local)])
        .unwrap();
    assert_eq!(dump(&s), dump(&reference));
}

/// A batch that breaks a constraint changes nothing.
///
/// # Panics
///
/// When the store breaks a promise of the contract, with a description of it
/// (and the seed, for random cases).
pub fn constraints_refuse_whole_batches<S: Store>(make: &dyn Fn() -> S) {
    let mut s = make();
    s.apply(base_batch()).unwrap();
    let before = dump(&s);
    // Two names with one key in one folder.
    let mut dup = local(4, Some(2), "A.TXT", Kind::File);
    dup.key = NameKey("a.txt".into());
    let r = s.apply(vec![Write::MarkDirty(NodeId(1)), Write::PutLocal(dup)]);
    assert!(matches!(r, Err(StoreError::Constraint(_))), "{r:?}");
    assert_eq!(dump(&s), before);
    // One remote id on two nodes.
    let mut r3 = remote(4, Some(2), "B.txt", Kind::File);
    r3.id = RemoteId("r3".into());
    assert!(s.apply(vec![Write::PutRemote(r3)]).is_err());
    assert_eq!(dump(&s), before);
    // A transfer without its operation.
    let t = TransferRow {
        op: OpId(99),
        temp: None,
        upload_id: None,
        total: 0,
        chunk_size: 0,
        done: 0,
        expect_etag: None,
        new_file_id: None,
        aside: None,
    };
    assert!(s.apply(vec![Write::PutTransfer(t)]).is_err());
    // A node removed while an operation acts on it, or while it has
    // children.
    s.apply(vec![Write::PutOp(op(1, 3))]).unwrap();
    // A swap member without its operation, or of a node not there.
    assert!(
        s.apply(vec![Write::PutSwapMember(swap_member(98, 0, 3))])
            .is_err()
    );
    assert!(
        s.apply(vec![Write::PutSwapMember(swap_member(1, 1, 50))])
            .is_err()
    );
    s.apply(vec![Write::PutSwapMember(swap_member(1, 1, 4))])
        .unwrap();
    let before = dump(&s);
    // A node a swap names is acted on by that operation.
    assert!(s.apply(vec![Write::DelNode(NodeId(4))]).is_err());
    assert!(s.apply(vec![Write::DelNode(NodeId(3))]).is_err());
    assert!(s.apply(vec![Write::DelNode(NodeId(2))]).is_err());
    assert!(s.apply(vec![Write::DelLocal(NodeId(2))]).is_err());
    // Rows on a node that does not exist.
    assert!(
        s.apply(vec![Write::PutLocal(local(50, Some(2), "z", Kind::File))])
            .is_err()
    );
    assert_eq!(dump(&s), before);
    // The same key moved between nodes in one batch is fine when the old
    // holder lets go first.
    let mut moved = local(4, Some(2), "a.txt", Kind::File);
    moved.key = NameKey("a.txt".into());
    s.apply(vec![
        Write::DelOp(OpId(1)),
        Write::DelLocal(NodeId(3)),
        Write::PutLocal(moved),
    ])
    .unwrap();
    assert!(
        s.swap_members(OpId(1)).unwrap().is_empty(),
        "with its operation"
    );
    assert_eq!(
        s.local_child_by_key(NodeId(2), &NameKey("a.txt".into()))
            .unwrap(),
        Some(NodeId(4))
    );
}

/// Removing a node removes everything about it.
///
/// # Panics
///
/// When the store breaks a promise of the contract, with a description of it
/// (and the seed, for random cases).
pub fn removing_a_node_cascades<S: Store>(make: &dyn Fn() -> S) {
    let mut s = make();
    s.apply(base_batch()).unwrap();
    let home = MountId("home".into());
    s.apply(vec![
        Write::MarkDirty(NodeId(4)),
        Write::PutProblem(ProblemRow {
            subject: Subject::Node(NodeId(4)),
            kind: ProblemKind::Quota,
            reason: String::new(),
            first_ns: 0,
            last_ns: 0,
            count: 1,
        }),
        Write::PutRemovalApproval(NodeId(4), Hash([1; 32])),
        // An item an approval carries for the node, and one of a running
        // count (review 2026-12-04, finding 2).
        Write::PutMassCounted(
            home.clone(),
            Side::Local,
            NodeId(4),
            OpKind::DeleteLocal,
            "p".into(),
        ),
        Write::ApproveMassItem(home.clone(), Side::Local, NodeId(4), OpKind::DeleteLocal, 3),
        Write::PutMassCounted(
            home.clone(),
            Side::Remote,
            NodeId(4),
            OpKind::DeleteRemote,
            "p".into(),
        ),
        Write::DelNode(NodeId(4)),
    ])
    .unwrap();
    assert_eq!(s.removal_approval(NodeId(4)).unwrap(), None);
    assert_eq!(
        s.mass_counted(&home, Side::Local, NodeId(4)).unwrap(),
        None,
        "no approval is carried for a forgotten node"
    );
    assert_eq!(
        s.mass_counted_nodes(&home, Side::Remote).unwrap(),
        vec![NodeId(4)],
        "a running count keeps its items (the denominator's files that left)"
    );
    assert!(s.node(NodeId(4)).unwrap().is_none());
    assert!(s.node_by_remote(&RemoteId("r4".into())).unwrap().is_none());
    assert_empty(&s.dirty(None, 10).unwrap());
    assert_empty(&s.problems().unwrap());
    assert_eq!(s.problem(&Subject::Node(NodeId(4))).unwrap(), None);
    assert_eq!(s.local_children(NodeId(2)).unwrap(), vec![NodeId(3)]);
    assert_empty(&check_consistency(&s).unwrap());
}

/// A failure injected at any write of a batch leaves the store exactly as
/// before the batch, and the same batch then applies in full (the crash
/// safety the engine relies on: docs/sync.md 3.2, I11).
///
/// # Panics
///
/// When the store breaks a promise of the contract, with a description of it
/// (and the seed, for random cases).
pub fn injected_failures_at_every_write_point<S: Store>(make: &dyn Fn() -> S) {
    let mut full = base_batch();
    full.push(Write::PutOp(op(1, 3)));
    full.push(Write::MarkDirty(NodeId(3)));
    let second = vec![
        Write::DelOp(OpId(1)),
        Write::PutLocal(local(3, Some(2), "renamed", Kind::File)),
        Write::PutSynced(synced(3, Some(1), "renamed", Kind::File)),
        Write::DelRemote(NodeId(4)),
        Write::DelLocal(NodeId(4)),
        Write::DelNode(NodeId(4)),
        Write::PutMeta(MetaKey::NextOp, "2".into()),
        Write::ClearDirty(NodeId(3)),
    ];
    let mut expected = MemStore::new();
    expected.apply(full.clone()).unwrap();
    expected.apply(second.clone()).unwrap();
    for k in 0..second.len() {
        let mut s = make();
        s.apply(full.clone()).unwrap();
        let before = dump(&s);
        s.fail_writes_after(Some(k));
        assert_eq!(
            s.apply(second.clone()),
            Err(StoreError::Injected),
            "failure at write {k}"
        );
        assert_eq!(dump(&s), before, "state after a failure at write {k}");
        assert_empty(&check_consistency(&s).unwrap());
        s.fail_writes_after(None);
        s.apply(second.clone()).unwrap();
        assert_eq!(dump(&s), dump(&expected), "after the retry of failure {k}");
    }
}

/// splitmix64: a tiny seeded generator, so a failing random case replays
/// from its printed seed without any outside crate.
pub struct Rng(pub u64);

impl Rng {
    /// The next number.
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number below `n` (n > 0).
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n.max(1)
    }

    /// An index below `n`, the length of a short list (n > 0).
    ///
    /// # Panics
    ///
    /// Never on the lengths of this suite: a `usize` length fits a `u64`,
    /// and a number below it fits a `usize`.
    pub fn index(&mut self, n: usize) -> usize {
        let len = u64::try_from(n).expect("a length fits a u64");
        usize::try_from(self.below(len)).expect("below a usize length")
    }
}

/// Asserts that a list or map is empty, and shows what it holds when it
/// is not.
#[track_caller]
fn assert_empty<C: std::fmt::Debug + ?Sized>(c: &C)
where
    for<'a> &'a C: IntoIterator,
{
    assert!(
        c.into_iter().next().is_none(),
        "expected nothing, found {c:#?}"
    );
}

/// The item of a fixed list that a number picks, round the list.
fn nth<T: Copy>(all: &[T], i: u64) -> T {
    let len = u64::try_from(all.len()).expect("a length fits a u64");
    all[usize::try_from(i % len).expect("below a usize length")]
}

/// A random write over a small universe of nodes, so constraints are hit
/// often.
// One arm per kind of write in the random universe.
#[allow(clippy::too_many_lines)]
fn random_write(rng: &mut Rng) -> Write {
    let n = 1 + rng.below(8);
    let p = 1 + rng.below(8);
    let names = ["a", "b", "A", "c\u{e9}"];
    let name = names[rng.index(4)];
    let kind = if rng.below(3) == 0 {
        Kind::Folder
    } else {
        Kind::File
    };
    match rng.below(19) {
        0 | 1 => Write::PutNode(NodeId(n), MountId(["home", "share"][rng.index(2)].into())),
        2 => Write::DelNode(NodeId(n)),
        3 => Write::PutRemote(remote(n, Some(p), name, kind)),
        4 => Write::DelRemote(NodeId(n)),
        5 | 6 => {
            let mut l = local(n, Some(p), name, kind);
            l.key = NameKey(name.to_lowercase());
            Write::PutLocal(l)
        }
        7 => Write::DelLocal(NodeId(n)),
        8 => Write::PutSynced(synced(n, Some(p), name, kind)),
        9 => Write::DelSynced(NodeId(n)),
        10 => {
            // A retry time from what was drawn already (the sequence of
            // draws stays as it was): none, past, or between the times the
            // runnable reads are asked at.
            let id = rng.below(4);
            let mut o = op(id, n);
            o.next_try_ns = [None, Some(-1), Some(5)][usize::try_from((id + n) % 3).unwrap_or(0)];
            Write::PutOp(o)
        }
        11 => Write::DelOp(OpId(rng.below(4))),
        12 => Write::MarkDirty(NodeId(n)),
        13 => Write::Wait(NodeId(n), NodeId(rng.below(9))),
        14 => Write::ClearDirty(NodeId(n)),
        15 => match rng.below(4) {
            0 => Write::PutFolderList(folder_list(
                ["home", "share"][rng.index(2)],
                ["f1", "f2"][rng.index(2)],
                [None, Some("p")][rng.index(2)],
            )),
            1 => Write::DelFolderList(
                MountId(["home", "share"][rng.index(2)].into()),
                RemoteId(["f1", "f2"][rng.index(2)].into()),
            ),
            2 => Write::PutMassCount(MassCountRow {
                examples: vec![name.into()],
                ..mass_count(
                    "home",
                    [Side::Local, Side::Remote][rng.index(2)],
                    rng.below(100),
                )
            }),
            _ => Write::DelMassCount(
                MountId("home".into()),
                [Side::Local, Side::Remote][rng.index(2)],
            ),
        },
        16 => match rng.below(6) {
            3 => Write::ApproveMassItem(
                MountId(["home", "share"][rng.index(2)].into()),
                [Side::Local, Side::Remote][rng.index(2)],
                NodeId(n),
                [OpKind::DeleteLocal, OpKind::Download][rng.index(2)],
                rng.next_u64(),
            ),
            4 if rng.below(2) == 0 => Write::DelApprovedMassCounted(NodeId(n)),
            4 => Write::DelMassCounted(
                MountId(["home", "share"][rng.index(2)].into()),
                [Side::Local, Side::Remote][rng.index(2)],
                NodeId(n),
            ),
            0 | 1 => Write::PutMassCounted(
                MountId(["home", "share"][rng.index(2)].into()),
                [Side::Local, Side::Remote][rng.index(2)],
                NodeId(n),
                [OpKind::DeleteLocal, OpKind::Download][rng.index(2)],
                format!("d/p{}.txt", rng.below(3)),
            ),
            2 if rng.below(2) == 0 => {
                Write::PutRemovalApproval(NodeId(n), Hash([p.to_le_bytes()[0]; 32]))
            }
            2 => Write::DelRemovalApproval(NodeId(n)),
            _ => Write::PutMeta(MetaKey::NextNode, rng.below(100).to_string()),
        },
        // Review note 37: the rows beside the node tables, so the two
        // stores are compared at random on them too: a transfer (whose
        // operation may be missing), a problem by node or by path, a
        // conflict, a recovered file, a mount, a selection, a member of a
        // circle.
        17 => {
            let subject = if rng.below(2) == 0 {
                Subject::Node(NodeId(n))
            } else {
                Subject::Path(LocalPath::from_strs(&[name]))
            };
            match rng.below(6) {
                0 => Write::PutTransfer(TransferRow {
                    op: OpId(rng.below(4)),
                    temp: Some(LocalPath::from_strs(&[".hearthsync", "tmp", name])),
                    upload_id: [None, Some("u_r".to_owned())][rng.index(2)].clone(),
                    total: rng.below(1 << 20),
                    chunk_size: 4,
                    done: rng.below(1 << 20),
                    expect_etag: None,
                    new_file_id: None,
                    aside: None,
                }),
                1 | 2 => Write::PutProblem(ProblemRow {
                    subject,
                    kind: [ProblemKind::Locked, ProblemKind::NameClash][rng.index(2)],
                    reason: name.into(),
                    first_ns: 1,
                    last_ns: i64::try_from(rng.below(100)).unwrap_or(0),
                    count: u32::try_from(rng.below(5)).unwrap_or(0),
                }),
                3 => Write::DelProblem(subject),
                4 => Write::PutConflict(ConflictRow {
                    id: ConflictId(rng.below(3)),
                    node: NodeId(n),
                    copy: NodeId(p),
                    hash: None,
                    name: name.into(),
                    at_ns: 1,
                }),
                _ => {
                    let id = RecoveredId(rng.below(3));
                    if rng.below(2) == 0 {
                        Write::PutRecovered(RecoveredRow {
                            id,
                            original: LocalPath::from_strs(&[name]),
                            place: LocalPath::from_strs(&[".hearthsync", "recovered", name]),
                            hash: None,
                            size: rng.below(10),
                            at_ns: 1,
                        })
                    } else {
                        Write::DelRecovered(id)
                    }
                }
            }
        }
        18 => match rng.below(5) {
            0 => Write::PutMount(mount(["home", "share"][rng.index(2)], n)),
            1 => Write::DelMount(MountId(["home", "share"][rng.index(2)].into())),
            2 => Write::Unselect(NodeId(n)),
            3 => Write::Reselect(NodeId(n)),
            _ => Write::PutSwapMember(swap_member(
                rng.below(4),
                u32::try_from(rng.below(3)).unwrap_or(0),
                n,
            )),
        },
        _ => unreachable!("below(19)"),
    }
}

/// Random batches, some with injected failures, applied to the store under
/// test and to the reference: the two must agree after every batch, on
/// success, on refusal and on failure alike.
///
/// # Panics
///
/// When the store breaks a promise of the contract, with a description of it
/// (and the seed, for random cases).
pub fn agrees_with_the_reference_on_random_batches<S: Store>(
    make: &dyn Fn() -> S,
    seeds: std::ops::Range<u64>,
) {
    for seed in seeds {
        let mut rng = Rng(seed);
        let mut s = make();
        let mut reference = MemStore::new();
        for step in 0..40 {
            let len = 1 + rng.index(6);
            let batch: Vec<Write> = (0..len).map(|_| random_write(&mut rng)).collect();
            let fail = (rng.below(4) == 0).then(|| rng.index(len));
            s.fail_writes_after(fail);
            reference.fail_writes_after(fail);
            // Durable or not makes no difference to what is read: half the
            // batches go in unsynced, and a sync comes now and then.
            let a = if rng.below(2) == 0 {
                s.apply(batch.clone())
            } else {
                s.apply_unsynced(batch.clone())
            };
            if rng.below(5) == 0 {
                s.sync().expect("syncs");
            }
            let b = reference.apply(batch.clone());
            s.fail_writes_after(None);
            reference.fail_writes_after(None);
            assert_eq!(
                a.is_ok(),
                b.is_ok(),
                "seed {seed} step {step}: {a:?} against the reference's {b:?} for {batch:?}"
            );
            assert_eq!(
                dump(&s),
                dump(&reference),
                "seed {seed} step {step}: {batch:?}"
            );
        }
    }
}

/// A random journal over three nodes: up to 29 operations of every kind
/// and state with assorted retry times, transfers for some, and members
/// for the circles. Returns its batch and how many operations it holds.
fn random_journal(rng: &mut Rng) -> (Vec<Write>, u64) {
    let mut b: Vec<Write> = (1..=3)
        .map(|n| Write::PutNode(NodeId(n), MountId("home".into())))
        .collect();
    let ops = rng.below(30);
    for id in 1..=ops {
        let mut o = op(id, 1 + rng.below(3));
        o.kind = nth(&OpKind::ALL, rng.next_u64());
        o.state = nth(&OpState::ALL, rng.next_u64());
        o.next_try_ns = [
            None,
            Some(i64::MIN),
            Some(-7),
            Some(0),
            Some(40),
            Some(i64::MAX),
        ][rng.index(6)];
        let swap = o.kind == OpKind::SwapRemote;
        b.push(Write::PutOp(o));
        if swap {
            for ord in 0..rng.below(3) {
                let ord = u32::try_from(ord).expect("small");
                b.push(Write::PutSwapMember(swap_member(id, ord, 1 + rng.below(3))));
            }
        }
        if rng.below(3) != 0 {
            b.push(Write::PutTransfer(TransferRow {
                op: OpId(id),
                temp: None,
                upload_id: None,
                total: rng.below(1000),
                chunk_size: 8,
                done: rng.below(1000),
                expect_etag: None,
                new_file_id: None,
                aside: None,
            }));
        }
    }
    (b, ops)
}

/// `ops_of_node`, `swaps_holding` and `earliest_retry_after` say what the
/// whole journal `all` says (`journal_reads_agree_with_the_whole_journal`).
fn node_and_retry_reads_agree<S: Store>(s: &S, all: &[OpRow], seed: u64) {
    for n in (1..=4).map(NodeId) {
        let want: Vec<OpRow> = all.iter().filter(|o| o.node == n).cloned().collect();
        assert_eq!(s.ops_of_node(n).expect("reads"), want, "seed {seed}: {n}");
        let mut holding = Vec::new();
        for o in all {
            if s.swap_members(o.id)
                .expect("reads")
                .iter()
                .any(|m| m.node == n)
            {
                holding.push(o.id);
            }
        }
        assert_eq!(
            s.swaps_holding(n).expect("reads"),
            holding,
            "seed {seed}: {n}"
        );
    }
    for now in [i64::MIN, -8, -7, 0, 39, 40, i64::MAX] {
        let want = all
            .iter()
            .filter_map(|o| o.next_try_ns)
            .filter(|t| *t > now)
            .min();
        assert_eq!(
            s.earliest_retry_after(now).expect("reads"),
            want,
            "seed {seed} at {now}"
        );
    }
}

/// The journal's indexed reads (`op`, `op_count`, `count_runnable_ops`,
/// `runnable_ops`, `ops_in_states`, `transfer_bytes_left`) say what the
/// store's whole journal (`ops`) says, on random journals: the same
/// operations, in the same order, at every time and position asked. The
/// executor's choice of the next operation rests on this (I13).
///
/// # Panics
///
/// When a read disagrees with the journal, with the seed.
pub fn journal_reads_agree_with_the_whole_journal<S: Store>(
    make: &dyn Fn() -> S,
    seeds: std::ops::Range<u64>,
) {
    for seed in seeds {
        let mut rng = Rng(seed);
        let mut s = make();
        let (b, ops) = random_journal(&mut rng);
        s.apply(b).expect("a valid journal");
        let all = s.ops().expect("reads");
        assert_eq!(s.op_count().expect("reads"), all.len(), "seed {seed}");
        for o in &all {
            assert_eq!(s.op(o.id).expect("reads").as_ref(), Some(o), "seed {seed}");
        }
        assert_eq!(s.op(OpId(ops + 1)).expect("reads"), None, "seed {seed}");
        node_and_retry_reads_agree(&s, &all, seed);
        for now in [i64::MIN, -8, -7, 0, 39, 40, i64::MAX] {
            let runnable: Vec<OpRow> = all.iter().filter(|o| o.runnable_at(now)).cloned().collect();
            assert_eq!(
                s.count_runnable_ops(now).expect("reads"),
                runnable.len(),
                "seed {seed} at {now}"
            );
            for skip in 0..=runnable.len() + 1 {
                for limit in [0, 1, 3, usize::MAX] {
                    let want: Vec<OpRow> =
                        runnable.iter().skip(skip).take(limit).cloned().collect();
                    assert_eq!(
                        s.runnable_ops(now, skip, limit).expect("reads"),
                        want,
                        "seed {seed} at {now}, skip {skip}, limit {limit}"
                    );
                }
            }
        }
        let states: Vec<OpState> = OpState::ALL
            .iter()
            .copied()
            .filter(|_| rng.below(3) == 0)
            .collect();
        let want: Vec<OpRow> = all
            .iter()
            .filter(|o| states.contains(&o.state))
            .cloned()
            .collect();
        assert_eq!(
            s.ops_in_states(&states).expect("reads"),
            want,
            "seed {seed}"
        );
        for kind in OpKind::ALL {
            for state in OpState::ALL {
                // Every op once, and none left out (`None`).
                let pick = rng.below(ops + 2);
                let except = (pick <= ops).then(|| OpId(1 + pick));
                let mut left: u64 = 0;
                for o in &all {
                    if Some(o.id) != except
                        && o.kind == kind
                        && o.state == state
                        && let Some(t) = s.transfer(o.id).expect("reads")
                    {
                        left = left.saturating_add(t.total.saturating_sub(t.done));
                    }
                }
                assert_eq!(
                    s.transfer_bytes_left(kind, state, except).expect("reads"),
                    left,
                    "seed {seed}: {kind:?} {state:?} but {except:?}"
                );
            }
        }
    }
}

/// `MarkOutsideVersions` marks the base as it stands when the write
/// applies (E85): a base written earlier in the same batch is the one
/// marked, with every other field as written; a node without a base
/// (none ever, or one removed earlier in the batch) gets none; a marked
/// base stays marked.
///
/// # Panics
///
/// When the store breaks that promise.
pub fn marks_a_base_outside_versions_as_it_stands<S: Store>(make: &dyn Fn() -> S) {
    let mut s = make();
    s.apply(base_batch()).expect("base batch applies");
    let mut fresh = synced(3, Some(2), "renamed.txt", Kind::File);
    fresh.outside_versions = false;
    s.apply(vec![
        Write::PutSynced(fresh.clone()),
        Write::MarkOutsideVersions(NodeId(3)),
        Write::DelSynced(NodeId(2)),
        Write::MarkOutsideVersions(NodeId(2)),
        Write::MarkOutsideVersions(NodeId(4)),
    ])
    .expect("applies");
    let base = |s: &S, n: u64| s.node(NodeId(n)).expect("reads").and_then(|r| r.synced);
    assert_eq!(
        base(&s, 3),
        Some(SyncedRow {
            outside_versions: true,
            ..fresh.clone()
        })
    );
    assert_eq!(base(&s, 2), None, "a removed base is not brought back");
    assert_eq!(base(&s, 4), None, "no base is made");
    s.apply(vec![Write::MarkOutsideVersions(NodeId(3))])
        .expect("applies");
    assert_eq!(
        base(&s, 3),
        Some(SyncedRow {
            outside_versions: true,
            ..fresh
        })
    );
}

/// Runs the whole suite.
pub fn run_all<S: Store>(make: &dyn Fn() -> S, random_seeds: std::ops::Range<u64>) {
    round_trips_every_row(make);
    journal_reads_agree_with_the_whole_journal(make, 0..200);
    constraints_refuse_whole_batches(make);
    removing_a_node_cascades(make);
    marks_a_base_outside_versions_as_it_stands(make);
    injected_failures_at_every_write_point(make);
    agrees_with_the_reference_on_random_batches(make, random_seeds);
}

#[cfg(test)]
mod tests {
    #[test]
    fn mem_store_meets_the_contract() {
        super::run_all(&crate::memstore::MemStore::new, 0..300);
    }
}
