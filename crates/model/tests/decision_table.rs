//! One named test per cell of the decision table of docs/sync.md 3.5,
//! and per rule of its creation rows, permissions and names (3.8). Each
//! states the outcome the plan's text fixes for that cell, as trees.
//!
//! The base of every file case: folders `d` and `e`, and the file
//! `d/x.txt` holding `c0`. The local side edits to `c1` and moves to
//! `e/l.txt`; the remote side edits to `c2` and moves to `e/r.txt`.

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

use std::collections::{BTreeMap, BTreeSet};

use hearth_sync_model::name::Volume;
use hearth_sync_model::reconcile::{
    DeviceContext, Listing, MountRule, Settled, all_cells, perms, reconcile,
};
use hearth_sync_model::tree::{IdTree, Kind, NodeId, ROOT};

const D: NodeId = 1;
const E: NodeId = 2;
const X: NodeId = 10;
const COPY: &str = "(conflict Lap, 1970-01-01 00.00.00)";

fn file(h: &str) -> Kind {
    Kind::File {
        hash: h.into(),
        mtime: 0,
    }
}

fn ctx(volume: Volume, mounts: Vec<MountRule>) -> DeviceContext {
    DeviceContext {
        device: "Lap".into(),
        utc_offset_secs: 0,
        volume,
        mounts,
        removed_alone: BTreeSet::new(),
    }
}

fn base() -> IdTree {
    let mut t = IdTree::new();
    t.insert(D, ROOT, "d", Kind::Folder);
    t.insert(E, ROOT, "e", Kind::Folder);
    t.insert(X, D, "x.txt", file("c0"));
    t
}

/// A side's change of `x.txt`, by the plan's kind names.
#[derive(Clone, Copy, Debug)]
enum C {
    None,
    Edit,
    Move,
    Both,
    Delete,
}

fn changed(c: C, hash: &str, to: &str) -> IdTree {
    let mut t = base();
    match c {
        C::None => {}
        C::Edit => t.insert(X, D, "x.txt", file(hash)),
        C::Move => t.insert(X, E, to, file("c0")),
        C::Both => t.insert(X, E, to, file(hash)),
        C::Delete => {
            t.nodes.remove(&X);
        }
    }
    t
}

fn file_case(l: C, r: C) -> Settled {
    let local = changed(l, "c1", "l.txt");
    let remote = changed(r, "c2", "r.txt");
    reconcile(&base(), &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("well formed")
}

/// The files of a tree, as (path, hash), sorted.
fn files(t: &IdTree) -> Vec<(String, String)> {
    t.to_paths()
        .entries
        .into_iter()
        .filter_map(|(p, k)| k.hash().map(|h| (p, h.clone())))
        .collect()
}

fn want(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = pairs
        .iter()
        .map(|(p, h)| (p.to_string(), h.to_string()))
        .collect();
    v.sort();
    v
}

/// Asserts both sides end with exactly these files.
fn ends_with(s: &Settled, pairs: &[(&str, &str)]) {
    assert_eq!(files(&s.server), want(pairs), "server");
    assert_eq!(files(&s.device), want(pairs), "device");
}

macro_rules! file_cell {
    ($name:ident, $l:ident, $r:ident, [$(($p:expr, $h:expr)),*]) => {
        #[test]
        fn $name() {
            let s = file_case(C::$l, C::$r);
            ends_with(&s, &[$(($p, $h)),*]);
        }
    };
}

// Row none.
file_cell!(file_none_none_nothing, None, None, [("d/x.txt", "c0")]);
file_cell!(file_none_edit_download, None, Edit, [("d/x.txt", "c2")]);
file_cell!(file_none_move_move_locally, None, Move, [("e/r.txt", "c0")]);
file_cell!(
    file_none_both_move_then_download,
    None,
    Both,
    [("e/r.txt", "c2")]
);
file_cell!(file_none_delete_remove_locally, None, Delete, []);
// Row edit.
file_cell!(file_edit_none_upload, Edit, None, [("d/x.txt", "c1")]);
file_cell!(
    file_edit_edit_a_conflict_copy,
    Edit,
    Edit,
    [("d/x.txt", "c2"), (&format!("d/x {COPY}.txt"), "c1")]
);
file_cell!(
    file_edit_move_upload_and_move_locally,
    Edit,
    Move,
    [("e/r.txt", "c1")]
);
file_cell!(
    file_edit_both_a_at_remote_place,
    Edit,
    Both,
    [("e/r.txt", "c2"), (&format!("e/r {COPY}.txt"), "c1")]
);
file_cell!(
    file_edit_delete_b_edit_wins,
    Edit,
    Delete,
    [("d/x.txt", "c1")]
);
// Row move.
file_cell!(
    file_move_none_move_on_hearth,
    Move,
    None,
    [("e/l.txt", "c0")]
);
file_cell!(
    file_move_edit_move_on_hearth_download,
    Move,
    Edit,
    [("e/l.txt", "c2")]
);
file_cell!(
    file_move_move_c_hearth_wins,
    Move,
    Move,
    [("e/r.txt", "c0")]
);
file_cell!(
    file_move_both_c_then_download,
    Move,
    Both,
    [("e/r.txt", "c2")]
);
file_cell!(file_move_delete_d_delete_applied, Move, Delete, []);
// Row both.
file_cell!(
    file_both_none_move_and_upload,
    Both,
    None,
    [("e/l.txt", "c1")]
);
file_cell!(
    file_both_edit_a_at_local_place,
    Both,
    Edit,
    [("e/l.txt", "c2"), (&format!("e/l {COPY}.txt"), "c1")]
);
file_cell!(
    file_both_move_c_then_upload,
    Both,
    Move,
    [("e/r.txt", "c1")]
);
file_cell!(
    file_both_both_c_and_a,
    Both,
    Both,
    [("e/r.txt", "c2"), (&format!("e/r {COPY}.txt"), "c1")]
);
file_cell!(file_both_delete_b, Both, Delete, [("e/l.txt", "c1")]);
// Row delete.
file_cell!(file_delete_none_delete_on_hearth, Delete, None, []);
file_cell!(
    file_delete_edit_e_edit_wins,
    Delete,
    Edit,
    [("d/x.txt", "c2")]
);
file_cell!(file_delete_move_delete_on_hearth, Delete, Move, []);
file_cell!(file_delete_both_e, Delete, Both, [("e/r.txt", "c2")]);
file_cell!(file_delete_delete_drop, Delete, Delete, []);

#[test]
fn file_edit_edit_equal_hashes_nothing_moves() {
    let mut local = base();
    local.insert(X, D, "x.txt", file("same"));
    let remote = local.clone();
    let s = reconcile(&base(), &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    ends_with(&s, &[("d/x.txt", "same")]);
    assert_eq!(s.copies, Vec::new());
}

#[test]
fn file_move_move_c_records_the_move_back() {
    let s = file_case(C::Move, C::Move);
    assert!(s.moved_back.contains(&X));
}

/// Creations: one new file per side, same name.
fn creations(local_kind: Kind, remote_kind: Kind) -> Settled {
    let mut local = base();
    local.insert(20, ROOT, "n", local_kind);
    let mut remote = base();
    remote.insert(21, ROOT, "n", remote_kind);
    reconcile(&base(), &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok")
}

#[test]
fn creation_file_file_equal_hash_adopted_as_one() {
    let s = creations(file("c5"), file("c5"));
    ends_with(&s, &[("d/x.txt", "c0"), ("n", "c5")]);
    assert_eq!(s.server.at_path(&["n".into()]), Some(21));
}

#[test]
fn creation_file_file_different_remote_keeps_name() {
    let s = creations(file("c5"), file("c6"));
    ends_with(
        &s,
        &[("d/x.txt", "c0"), ("n", "c6"), (&format!("n {COPY}"), "c5")],
    );
}

#[test]
fn creation_file_folder_the_folder_keeps_the_name() {
    let s = creations(file("c5"), Kind::Folder);
    ends_with(&s, &[("d/x.txt", "c0"), (&format!("n {COPY}"), "c5")]);
    assert!(s.server.to_paths().get("n").is_some_and(Kind::is_folder));
    // And the mirror: the remote file steps aside on its own side.
    let s = creations(Kind::Folder, file("c6"));
    ends_with(&s, &[("d/x.txt", "c0"), (&format!("n {COPY}"), "c6")]);
}

#[test]
fn creation_folder_folder_merged_recursively() {
    let mut local = base();
    local.insert(20, ROOT, "n", Kind::Folder);
    local.insert(22, 20, "a", file("c7"));
    local.insert(23, 20, "same", file("c9"));
    let mut remote = base();
    remote.insert(21, ROOT, "n", Kind::Folder);
    remote.insert(24, 21, "b", file("c8"));
    remote.insert(25, 21, "same", file("c10"));
    let s = reconcile(&base(), &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    ends_with(
        &s,
        &[
            ("d/x.txt", "c0"),
            ("n/a", "c7"),
            ("n/b", "c8"),
            ("n/same", "c10"),
            (&format!("n/same {COPY}"), "c9"),
        ],
    );
}

#[test]
fn creation_a_name_the_other_side_moved_a_node_to() {
    let mut local = base();
    local.insert(20, ROOT, "r.txt", file("c5"));
    let mut remote = base();
    remote.insert(X, ROOT, "r.txt", file("c0"));
    let s = reconcile(&base(), &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    ends_with(&s, &[("r.txt", "c0"), (&format!("r {COPY}.txt"), "c5")]);
}

#[test]
fn creation_same_id_both_sides_without_base_is_a() {
    // A node both sides hold with no base (state database lost, I12).
    let mut local = IdTree::new();
    local.insert(X, ROOT, "x.txt", file("c1"));
    let mut remote = IdTree::new();
    remote.insert(X, ROOT, "x.txt", file("c2"));
    let s = reconcile(
        &IdTree::new(),
        &local,
        &remote,
        &ctx(Volume::Ext4, vec![]),
        100,
    )
    .expect("ok");
    ends_with(&s, &[("x.txt", "c2"), (&format!("x {COPY}.txt"), "c1")]);
    let s = reconcile(
        &IdTree::new(),
        &remote,
        &remote,
        &ctx(Volume::Ext4, vec![]),
        100,
    )
    .expect("ok");
    ends_with(&s, &[("x.txt", "c2")]);
    assert_eq!(s.copies, Vec::new());
}

/// Folder cases: the folder `d` (holding `x.txt`, unchanged) moved to
/// `e/dl` locally or `e/dr` remotely, or deleted with what it holds.
fn folder_case(l: C, r: C) -> Settled {
    let side = |c: C, to: &str| {
        let mut t = base();
        match c {
            C::Move => t.insert(D, E, to, Kind::Folder),
            C::Delete => {
                t.nodes.remove(&D);
                t.nodes.remove(&X);
            }
            _ => {}
        }
        t
    };
    reconcile(
        &base(),
        &side(l, "dl"),
        &side(r, "dr"),
        &ctx(Volume::Ext4, vec![]),
        100,
    )
    .expect("ok")
}

/// Every entry of a tree, folders included, as (path, hash or "" for a
/// folder), sorted.
fn entries(t: &IdTree) -> Vec<(String, String)> {
    t.to_paths()
        .entries
        .into_iter()
        .map(|(p, k)| (p, k.hash().cloned().unwrap_or_default()))
        .collect()
}

/// Asserts both sides end with exactly these entries, folders included
/// (the review's note 42: a folder cell says where the folder ends, not
/// only its file).
fn ends_with_tree(s: &Settled, pairs: &[(&str, &str)]) {
    assert_eq!(entries(&s.server), want(pairs), "server");
    assert_eq!(entries(&s.device), want(pairs), "device");
}

macro_rules! folder_cell {
    ($name:ident, $l:ident, $r:ident, [$(($p:expr, $h:expr)),*]) => {
        #[test]
        fn $name() {
            let s = folder_case(C::$l, C::$r);
            ends_with_tree(&s, &[$(($p, $h)),*]);
        }
    };
}

folder_cell!(
    folder_none_none_nothing,
    None,
    None,
    [("d", ""), ("e", ""), ("d/x.txt", "c0")]
);
folder_cell!(
    folder_none_move_move_locally,
    None,
    Move,
    [("e", ""), ("e/dr", ""), ("e/dr/x.txt", "c0")]
);
folder_cell!(
    folder_none_delete_f_remove_locally,
    None,
    Delete,
    [("e", "")]
);
folder_cell!(
    folder_move_none_move_on_hearth,
    Move,
    None,
    [("e", ""), ("e/dl", ""), ("e/dl/x.txt", "c0")]
);
folder_cell!(
    folder_move_move_c,
    Move,
    Move,
    [("e", ""), ("e/dr", ""), ("e/dr/x.txt", "c0")]
);
folder_cell!(folder_move_delete_g, Move, Delete, [("e", "")]);
folder_cell!(
    folder_delete_none_f_delete_on_hearth,
    Delete,
    None,
    [("e", "")]
);
folder_cell!(folder_delete_move_g, Delete, Move, [("e", "")]);
folder_cell!(folder_delete_delete_nothing, Delete, Delete, [("e", "")]);

#[test]
fn folder_f_an_edited_child_keeps_its_folders() {
    let mut local = base();
    local.insert(X, D, "x.txt", file("c1"));
    let mut remote = base();
    remote.nodes.remove(&D);
    remote.nodes.remove(&X);
    let s = reconcile(&base(), &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    ends_with(&s, &[("d/x.txt", "c1")]);
}

#[test]
fn folder_g_survivors_stay_at_the_new_place() {
    let mut local = base();
    local.nodes.remove(&D);
    local.nodes.remove(&X);
    let mut remote = base();
    remote.insert(D, E, "dr", Kind::Folder);
    remote.insert(X, D, "x.txt", file("c2"));
    let s = reconcile(&base(), &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    ends_with(&s, &[("e/dr/x.txt", "c2")]);
}

#[test]
fn folder_created_in_a_folder_the_other_side_deleted_survives() {
    let mut local = base();
    local.insert(30, D, "new.txt", file("c3"));
    let mut remote = base();
    remote.nodes.remove(&D);
    remote.nodes.remove(&X);
    let s = reconcile(&base(), &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    ends_with(&s, &[("d/new.txt", "c3")]);
}

#[test]
fn folder_moves_into_each_other_hearth_wins() {
    let mut local = base();
    local.insert(D, E, "d", Kind::Folder);
    let mut remote = base();
    remote.insert(E, D, "e", Kind::Folder);
    let s = reconcile(&base(), &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    ends_with(&s, &[("d/x.txt", "c0")]);
    assert!(s.server.to_paths().get("d/e").is_some_and(Kind::is_folder));
    assert!(s.moved_back.contains(&D));
}

#[test]
fn retype_is_delete_and_create() {
    // Locally x.txt became a folder (new id); remotely untouched: the
    // file is deleted on Hearth and the folder made.
    let mut local = base();
    local.nodes.remove(&X);
    local.insert(31, D, "x.txt", Kind::Folder);
    let s = reconcile(&base(), &local, &base(), &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    ends_with(&s, &[]);
    assert!(
        s.server
            .to_paths()
            .get("d/x.txt")
            .is_some_and(Kind::is_folder)
    );
    // Remotely edited meanwhile: E keeps the file, the folder takes the
    // name, the file steps aside as a copy on its own side.
    let mut remote = base();
    remote.insert(X, D, "x.txt", file("c2"));
    let s = reconcile(&base(), &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    ends_with(&s, &[(&format!("d/x {COPY}.txt"), "c2")]);
}

fn read_only() -> Vec<MountRule> {
    vec![MountRule {
        root: D,
        perms: perms::READ,
    }]
}

#[test]
fn permissions_read_only_edit_restored_and_copy_kept_locally() {
    let mut local = base();
    local.insert(X, D, "x.txt", file("c1"));
    let s = reconcile(
        &base(),
        &local,
        &base(),
        &ctx(Volume::Ext4, read_only()),
        100,
    )
    .expect("ok");
    assert_eq!(files(&s.server), want(&[("d/x.txt", "c0")]));
    assert_eq!(
        files(&s.device),
        want(&[("d/x.txt", "c0"), (&format!("d/x {COPY}.txt"), "c1")])
    );
    assert!(s.listed.values().any(|l| *l == Listing::ReadOnlyEdit));
}

/// The mount `d` with exactly these rights.
fn mount_with(rights: u8) -> Vec<MountRule> {
    vec![MountRule {
        root: D,
        perms: rights,
    }]
}

/// Locally `d/x.txt` is edited; Hearth deleted it (cell B).
fn edit_against_delete(rights: u8) -> Settled {
    let mut local = base();
    local.insert(X, D, "x.txt", file("c1"));
    let mut remote = base();
    remote.nodes.remove(&X);
    reconcile(
        &base(),
        &local,
        &remote,
        &ctx(Volume::Ext4, mount_with(rights)),
        100,
    )
    .expect("ok")
}

#[test]
fn r9_edit_against_delete_without_the_right_to_create_stays_local() {
    // 3.5 Permissions, R9: "local edit of a file Hearth deleted, no right
    // to create -> stays local, listed". The right to update changes
    // nothing: there is no file left to update.
    for rights in [perms::READ, perms::READ | perms::UPDATE] {
        let s = edit_against_delete(rights);
        assert!(files(&s.server).is_empty(), "rights {rights}");
        assert_eq!(
            files(&s.device),
            want(&[("d/x.txt", "c1")]),
            "rights {rights}"
        );
        assert_eq!(
            s.listed.get(&X),
            Some(&Listing::ReadOnlyEdit),
            "rights {rights}"
        );
    }
}

#[test]
fn r9_edit_against_delete_with_the_right_to_create_is_uploaded_again() {
    // Cell B: "uploaded again as a new file", which needs the right to
    // create and no other (found by the tightened read_only_edit truth).
    let s = edit_against_delete(perms::READ | perms::CREATE);
    assert_eq!(files(&s.server), want(&[("d/x.txt", "c1")]));
    assert_eq!(files(&s.device), want(&[("d/x.txt", "c1")]));
    assert!(s.listed.is_empty());
}

/// Seed 15703: a file of a read-only mount that the person renamed and
/// edited, while Hearth deleted it. Cell B keeps the edit, R9 keeps it on
/// the device alone, listed `read_only_edit`; R18's undoing of the move
/// has no place on Hearth to go back to, so the file stays where the
/// person put it, whether its old name is free or taken.
#[test]
fn r9_a_renamed_and_edited_file_hearth_deleted_stays_where_the_person_put_it() {
    for old_name_taken in [false, true] {
        let mut local = base();
        local.insert(X, D, "y.txt", file("c1"));
        if old_name_taken {
            local.insert(30, D, "x.txt", file("c3"));
        }
        let mut remote = base();
        remote.nodes.remove(&X);
        let s = reconcile(
            &base(),
            &local,
            &remote,
            &ctx(Volume::Ext4, read_only()),
            100,
        )
        .expect("ok");
        assert!(files(&s.server).is_empty(), "taken {old_name_taken}");
        let mut device = vec![("d/y.txt", "c1")];
        if old_name_taken {
            device.push(("d/x.txt", "c3"));
        }
        assert_eq!(files(&s.device), want(&device), "taken {old_name_taken}");
        assert_eq!(
            s.listed.get(&X),
            Some(&Listing::ReadOnlyEdit),
            "taken {old_name_taken}"
        );
        assert!(!s.moved_back.contains(&X), "taken {old_name_taken}");
    }
}

#[test]
fn permissions_read_only_delete_downloaded_again() {
    let mut local = base();
    local.nodes.remove(&X);
    let s = reconcile(
        &base(),
        &local,
        &base(),
        &ctx(Volume::Ext4, read_only()),
        100,
    )
    .expect("ok");
    ends_with(&s, &[("d/x.txt", "c0")]);
}

#[test]
fn permissions_read_only_create_stays_local() {
    let mut local = base();
    local.insert(30, D, "new.txt", file("c3"));
    let s = reconcile(
        &base(),
        &local,
        &base(),
        &ctx(Volume::Ext4, read_only()),
        100,
    )
    .expect("ok");
    assert_eq!(files(&s.server), want(&[("d/x.txt", "c0")]));
    assert_eq!(
        files(&s.device),
        want(&[("d/x.txt", "c0"), ("d/new.txt", "c3")])
    );
    assert_eq!(s.listed.get(&30), Some(&Listing::ReadOnlyCreate));
}

#[test]
fn permissions_read_only_move_out_undone() {
    // R18: undone on the device, not listed (the activity list says so).
    let mut local = base();
    local.insert(X, E, "x.txt", file("c0"));
    let s = reconcile(
        &base(),
        &local,
        &base(),
        &ctx(Volume::Ext4, read_only()),
        100,
    )
    .expect("ok");
    ends_with(&s, &[("d/x.txt", "c0")]);
    assert!(s.moved_back.contains(&X));
    assert!(s.listed.is_empty());
}

#[test]
fn permissions_read_only_move_stays_when_its_place_is_taken() {
    // R18: only if it cannot go back does it stay, listed, nothing sent.
    let mut local = base();
    local.insert(X, E, "x.txt", file("c0"));
    local.insert(30, D, "x.txt", file("c9"));
    let s = reconcile(
        &base(),
        &local,
        &base(),
        &ctx(Volume::Ext4, read_only()),
        100,
    )
    .expect("ok");
    assert_eq!(s.listed.get(&X), Some(&Listing::ReadOnlyMove));
    assert!(files(&s.server).contains(&("d/x.txt".to_string(), "c0".to_string())));
    assert!(files(&s.device).contains(&("e/x.txt".to_string(), "c0".to_string())));
}

#[test]
fn r8_moved_out_of_a_folder_the_other_side_deleted_survives() {
    // Locally x.txt is taken out of d; Hearth deletes d (and so x.txt).
    let mut local = base();
    local.insert(X, E, "x.txt", file("c0"));
    let mut remote = base();
    remote.nodes.remove(&D);
    remote.nodes.remove(&X);
    let s = reconcile(&base(), &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    ends_with(&s, &[("e/x.txt", "c0")]);
    assert!(s.server.to_paths().get("d").is_none());
    // The mirror: moved out on Hearth, the folder deleted here.
    let s = reconcile(&base(), &remote, &local, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    ends_with(&s, &[("e/x.txt", "c0")]);
}

#[test]
fn r8_a_direct_delete_against_a_move_stays_d() {
    // Deleted by itself (its folder still there): cell D applies.
    let mut local = base();
    local.insert(X, E, "x.txt", file("c0"));
    let mut remote = base();
    remote.nodes.remove(&X);
    let s = reconcile(&base(), &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    ends_with(&s, &[]);
}

/// The lead's ruling on seed 26800: a file Hearth removed by itself (a
/// marker of its own in the feed) before its folder went is row D, also
/// when the device took it out of that folder: the delete applies. The
/// same trees without that marker are R8's (above): the file survives.
#[test]
fn r8_a_file_hearth_removed_before_its_folder_stays_d() {
    let mut local = base();
    local.insert(X, E, "x.txt", file("c0"));
    let mut remote = base();
    remote.nodes.remove(&D);
    remote.nodes.remove(&X);
    let mut alone = ctx(Volume::Ext4, vec![]);
    alone.removed_alone.insert(X);
    let s = reconcile(&base(), &local, &remote, &alone, 100).expect("ok");
    ends_with(&s, &[]);
    assert!(!s.cells.contains("rule:R8 moved out of a deleted folder"));
    // Only the file's own marker counts: the folder's marker alone (the
    // folder removed by itself, the file with it) leaves R8 as it was.
    let mut folder_alone = ctx(Volume::Ext4, vec![]);
    folder_alone.removed_alone.insert(D);
    let s = reconcile(&base(), &local, &remote, &folder_alone, 100).expect("ok");
    ends_with(&s, &[("e/x.txt", "c0")]);
}

#[test]
fn r8_a_folder_moved_out_keeps_its_contents() {
    // A folder f inside d is moved to the root here; Hearth deletes d.
    let mut b = base();
    b.insert(40, D, "f", Kind::Folder);
    b.insert(41, 40, "in.txt", file("c4"));
    let mut local = b.clone();
    local.insert(40, ROOT, "f", Kind::Folder);
    let mut remote = b.clone();
    for id in [D, X, 40, 41] {
        remote.nodes.remove(&id);
    }
    let s = reconcile(&b, &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    ends_with(&s, &[("f/in.txt", "c4")]);
}

#[test]
fn names_hearth_refuses_stay_local() {
    let mut local = base();
    local.insert(30, ROOT, "a\\b", file("c3"));
    let s = reconcile(&base(), &local, &base(), &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    assert_eq!(files(&s.server), want(&[("d/x.txt", "c0")]));
    assert!(files(&s.device).contains(&("a\\b".to_string(), "c3".to_string())));
    assert!(matches!(s.listed.get(&30), Some(Listing::HearthRefused(_))));
    // A rename to a refused name: Hearth keeps the old name.
    let mut local = base();
    local.insert(X, D, ".htaccess", file("c0"));
    let s = reconcile(&base(), &local, &base(), &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    assert_eq!(files(&s.server), want(&[("d/x.txt", "c0")]));
    assert_eq!(files(&s.device), want(&[("d/.htaccess", "c0")]));
    // Decided the same way again next time (never retried).
    let again = reconcile(&s.base, &local, &s.server, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    assert_eq!(files(&again.server), files(&s.server));
    assert_eq!(files(&again.device), files(&s.device));
}

#[test]
fn names_a_device_cannot_hold_stay_on_hearth() {
    let mut remote = base();
    remote.insert(30, ROOT, "what?", file("c3"));
    remote.insert(31, ROOT, "con.txt", file("c4"));
    remote.insert(32, ROOT, "trail.", file("c5"));
    let s = reconcile(&base(), &base(), &remote, &ctx(Volume::Ntfs, vec![]), 100).expect("ok");
    assert_eq!(files(&s.server).len(), 4);
    assert_eq!(files(&s.device), want(&[("d/x.txt", "c0")]));
    assert_eq!(s.listed.len(), 3);
    // An ext4 device holds all of them.
    let s = reconcile(&base(), &base(), &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    assert_eq!(files(&s.device).len(), 4);
}

#[test]
fn names_case_clash_on_an_insensitive_device_one_arrives() {
    let mut remote = base();
    remote.insert(30, ROOT, "Report.pdf", file("c3"));
    remote.insert(31, ROOT, "report.pdf", file("c4"));
    let s = reconcile(&base(), &base(), &remote, &ctx(Volume::Ntfs, vec![]), 100).expect("ok");
    assert_eq!(files(&s.server).len(), 3);
    assert_eq!(files(&s.device).len(), 2);
    assert_eq!(s.device_alternatives, vec![BTreeSet::from([30, 31])]);
    // The one already on the device keeps its place.
    let mut local = base();
    local.insert(31, ROOT, "report.pdf", file("c4"));
    let mut b = base();
    b.insert(31, ROOT, "report.pdf", file("c4"));
    let s = reconcile(&b, &local, &remote, &ctx(Volume::Ntfs, vec![]), 100).expect("ok");
    assert!(files(&s.device).contains(&("report.pdf".to_string(), "c4".to_string())));
    assert_eq!(s.device_alternatives, Vec::new());
}

#[test]
fn names_nfd_local_file_uploaded_under_its_nfc_name() {
    let mut local = base();
    local.insert(30, ROOT, "Cafe\u{301}", file("c3"));
    let s = reconcile(&base(), &local, &base(), &ctx(Volume::HfsPlus, vec![]), 100).expect("ok");
    assert!(files(&s.server).contains(&("Caf\u{E9}".to_string(), "c3".to_string())));
    // Not a rename next time: same name in another form.
    let again = reconcile(
        &s.base,
        &local,
        &s.server,
        &ctx(Volume::HfsPlus, vec![]),
        100,
    )
    .expect("ok");
    assert_eq!(files(&again.server), files(&s.server));
    assert_eq!(again.copies, Vec::new());
}

#[test]
fn r10_only_the_name_stays_behind() {
    // Hearth renames x.txt to a name NTFS cannot hold and edits it: the
    // device keeps the old name and gets the new content.
    let mut remote = base();
    remote.insert(X, D, "x?.txt", file("c2"));
    let s = reconcile(&base(), &base(), &remote, &ctx(Volume::Ntfs, vec![]), 100).expect("ok");
    assert_eq!(files(&s.server), want(&[("d/x?.txt", "c2")]));
    assert_eq!(files(&s.device), want(&[("d/x.txt", "c2")]));
    assert!(matches!(s.listed.get(&X), Some(Listing::DeviceRefused(_))));
    // A local edit then goes up by identity, and nothing is renamed back.
    let mut local = s.device.clone();
    local.insert(X, D, "x.txt", file("c7"));
    let next = reconcile(&s.base, &local, &s.server, &ctx(Volume::Ntfs, vec![]), 200).expect("ok");
    assert_eq!(files(&next.server), want(&[("d/x?.txt", "c7")]));
    assert_eq!(files(&next.device), want(&[("d/x.txt", "c7")]));
    assert_eq!(next.copies, Vec::new());
    // A folder: its contents keep syncing under the old name.
    let mut remote = base();
    remote.insert(D, ROOT, "d:", Kind::Folder);
    remote.insert(X, D, "x.txt", file("c3"));
    let s = reconcile(&base(), &base(), &remote, &ctx(Volume::Ntfs, vec![]), 100).expect("ok");
    assert_eq!(files(&s.device), want(&[("d/x.txt", "c3")]));
}

#[test]
fn r4_two_local_spellings_of_one_name() {
    // An ext4 device holds both spellings; neither is synced yet: the
    // NFC one gets the name, the other stays, listed, never merged.
    let mut local = base();
    local.insert(30, ROOT, "Cafe\u{301}", file("c5"));
    local.insert(31, ROOT, "Caf\u{E9}", file("c6"));
    let s = reconcile(&base(), &local, &base(), &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    assert!(files(&s.server).contains(&("Caf\u{E9}".to_string(), "c6".to_string())));
    // The second spelling stays on the device, listed as a name clash.
    assert_eq!(s.listed.get(&30), Some(&Listing::SecondSpelling));
    assert_eq!(Listing::SecondSpelling.code(), "name_clash");
    let device = files(&s.device);
    assert!(
        device.contains(&("Cafe\u{301}".to_string(), "c5".to_string())),
        "{device:?}"
    );
    assert!(
        device.contains(&("Caf\u{E9}".to_string(), "c6".to_string())),
        "{device:?}"
    );
}

#[test]
fn r16_ignored_names_stay_where_they_are() {
    let mut local = base();
    local.insert(30, D, "~$x.docx", file("c5"));
    let mut remote = base();
    remote.insert(31, E, "Thumbs.db", file("c6"));
    let s = reconcile(&base(), &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    assert!(!files(&s.server).iter().any(|(p, _)| p.contains("~$")));
    assert!(!files(&s.device).iter().any(|(p, _)| p.contains("Thumbs")));
    assert!(s.listed.is_empty());
    // A folder deleted on Hearth stays here while ignored files remain.
    let mut remote = base();
    remote.nodes.remove(&D);
    remote.nodes.remove(&X);
    let s = reconcile(&base(), &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    assert_eq!(files(&s.device), want(&[("d/~$x.docx", "c5")]));
    assert_eq!(s.listed.get(&D), Some(&Listing::KeptForIgnored));
    assert!(s.server.to_paths().get("d").is_none());
}

#[test]
fn r16_an_ignored_folder_is_not_listed_as_kept_for_ignored_files() {
    // Seed 2771: a folder that is itself ignored, with something in it,
    // was listed as a folder kept for ignored files when its contents
    // happened to be read first. Ignored names are in no listing (R16).
    // And by R21 part 2 the synced file moved into it is, for sync,
    // deleted on the device: the delete goes to Hearth, and the file
    // under the ignored folder is not touched.
    let mut local = base();
    local.insert(40, ROOT, ".DS_Store", Kind::Folder);
    // An item with a lower id than its ignored folder, inside it.
    local.insert(X, 40, "x.txt", file("c0"));
    let s = reconcile(&base(), &local, &base(), &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    assert!(s.listed.is_empty(), "{:?}", s.listed);
    assert_eq!(files(&s.server), Vec::new());
    assert_eq!(files(&s.device), want(&[(".DS_Store/x.txt", "c0")]));
    assert!(s.base.to_paths().get("d/x.txt").is_none());
}

/// The synced `d/x.txt` under another name on one side.
fn renamed(to: &str, hash: &str) -> IdTree {
    let mut t = base();
    t.insert(X, D, to, file(hash));
    t
}

#[test]
fn r21_renamed_to_an_ignored_name_on_the_device_is_a_delete_for_hearth() {
    // R21, test (a): Hearth's tree has neither name (the entry is in its
    // trash), the device holds `x.tmp` byte for byte, nothing is listed.
    let ext4 = ctx(Volume::Ext4, vec![]);
    let s = reconcile(&base(), &renamed("x.tmp", "c0"), &base(), &ext4, 100).expect("ok");
    assert_eq!(files(&s.server), Vec::new());
    assert_eq!(files(&s.device), want(&[("d/x.tmp", "c0")]));
    assert!(s.listed.is_empty());
    // An edit made on Hearth meanwhile wins (row E): it is downloaded
    // beside the ignored file, which is not touched.
    let s = reconcile(
        &base(),
        &renamed("x.tmp", "c0"),
        &renamed("x.txt", "c2"),
        &ext4,
        100,
    )
    .expect("ok");
    assert_eq!(files(&s.server), want(&[("d/x.txt", "c2")]));
    assert_eq!(
        files(&s.device),
        want(&[("d/x.tmp", "c0"), ("d/x.txt", "c2")])
    );
    // Renamed back out of the ignored name later: a creation.
    let first = reconcile(&base(), &renamed("x.tmp", "c0"), &base(), &ext4, 100).expect("ok");
    let mut local = first.device.clone();
    let id = local.at_path(&["d".into(), "x.tmp".into()]).expect("there");
    local.insert(id, D, "y.txt", file("c0"));
    let s = reconcile(&first.base, &local, &first.server, &ext4, 200).expect("ok");
    assert_eq!(files(&s.server), want(&[("d/y.txt", "c0")]));
}

#[test]
fn r21_renamed_to_an_ignored_name_on_hearth_is_a_delete_for_the_device() {
    // R21, test (b): the device's file leaves (through the holding
    // area), Hearth has `x.tmp`, and the device never downloads it.
    let ext4 = ctx(Volume::Ext4, vec![]);
    let s = reconcile(&base(), &base(), &renamed("x.tmp", "c0"), &ext4, 100).expect("ok");
    assert_eq!(files(&s.server), want(&[("d/x.tmp", "c0")]));
    assert_eq!(files(&s.device), Vec::new());
    assert!(s.listed.is_empty());
    // Test (c): with an edit on the device not yet sent, the edit wins
    // (row B) and is uploaded as a new file under its old name.
    let s = reconcile(
        &base(),
        &renamed("x.txt", "c1"),
        &renamed("x.tmp", "c0"),
        &ext4,
        100,
    )
    .expect("ok");
    assert_eq!(
        files(&s.server),
        want(&[("d/x.tmp", "c0"), ("d/x.txt", "c1")])
    );
    assert_eq!(files(&s.device), want(&[("d/x.txt", "c1")]));
    // Hearth's entry keeps its id; the new file has one of its own.
    assert_eq!(s.server.get(X).map(|n| n.name.as_str()), Some("x.tmp"));
    assert!(s.renumbered.contains_key(&X));
}

#[test]
fn r21_a_folder_is_not_deleted_on_hearth_over_what_the_device_does_not_sync() {
    // R21, test (d): Hearth's folder holds `x.txt` and a web-made
    // `Thumbs.db`; the device deletes its folder. `x.txt` is deleted on
    // Hearth, the folder and `Thumbs.db` stay there, and the folder is
    // back on the device, listed.
    let mut remote = base();
    remote.insert(31, D, "Thumbs.db", file("c6"));
    let mut local = base();
    local.nodes.remove(&D);
    local.nodes.remove(&X);
    let s = reconcile(&base(), &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    assert_eq!(files(&s.server), want(&[("d/Thumbs.db", "c6")]));
    assert!(s.device.get(D).is_some_and(|n| n.kind.is_folder()));
    assert_eq!(files(&s.device), Vec::new());
    assert_eq!(s.listed.get(&D), Some(&Listing::KeptForIgnored));
    // The same for a name the device cannot hold.
    let mut remote = base();
    remote.insert(31, D, "a:b", file("c6"));
    let s = reconcile(&base(), &local, &remote, &ctx(Volume::Ntfs, vec![]), 100).expect("ok");
    assert_eq!(files(&s.server), want(&[("d/a:b", "c6")]));
    assert_eq!(s.listed.get(&D), Some(&Listing::KeptForIgnored));
    assert!(s.device.get(D).is_some_and(|n| n.kind.is_folder()));
}

#[test]
fn r16_a_folder_kept_for_ignored_files_holds_its_name() {
    // Seeds 5814 and 7446: Hearth replaced the folder `e` by a file `e`
    // while the device has an ignored file in the folder. The folder
    // stays, listed once (3.14), and holds its name: the file that wants
    // it is the clash and waits on Hearth, instead of landing on top of
    // the folder and the ignored file in it.
    let mut local = base();
    local.insert(31, E, "~$lock.docx", file("c8"));
    let mut remote = base();
    remote.nodes.remove(&E);
    remote.insert(40, ROOT, "e", file("c9"));
    let s = reconcile(&base(), &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    assert_eq!(s.listed.get(&E), Some(&Listing::KeptForIgnored));
    assert_eq!(s.listed.get(&40), Some(&Listing::NameClash));
    assert!(s.device.get(E).is_some_and(|n| n.kind.is_folder()));
    assert!(files(&s.device).contains(&("e/~$lock.docx".to_string(), "c8".to_string())));
    assert!(!s.device.has(40));
    assert!(files(&s.server).contains(&("e".to_string(), "c9".to_string())));
    assert!(!s.server.has(E));
}

#[test]
fn names_an_item_renamed_into_a_clash_keeps_its_name_here() {
    // Seed 6769: on a volume that folds case the device holds a new
    // `report.txt`, and Hearth renames `x.txt` (which the device holds)
    // to `REPORT.TXT`. The disk cannot give it that name. It keeps the
    // name it has here, listed, and its content goes on syncing (R10);
    // before, the outcome held both names in one NTFS folder.
    let mut local = base();
    local.insert(30, D, "report.txt", file("c5"));
    let mut remote = base();
    remote.insert(X, D, "REPORT.TXT", file("c0"));
    let ntfs = ctx(Volume::Ntfs, vec![]);
    let s = reconcile(&base(), &local, &remote, &ntfs, 100).expect("ok");
    assert_eq!(
        files(&s.server),
        want(&[("d/REPORT.TXT", "c0"), ("d/report.txt", "c5")])
    );
    assert_eq!(
        files(&s.device),
        want(&[("d/report.txt", "c5"), ("d/x.txt", "c0")])
    );
    assert_eq!(s.listed.get(&X), Some(&Listing::NameClash));
    // Hearth then edits it: the content arrives under the kept name.
    let mut remote = s.server.clone();
    remote.insert(X, D, "REPORT.TXT", file("c2"));
    let next = reconcile(&s.base, &s.device, &remote, &ntfs, 200).expect("ok");
    assert!(files(&next.device).contains(&("d/x.txt".to_string(), "c2".to_string())));
    assert_eq!(next.copies, Vec::new());
    // On a volume that keeps case apart there is no clash at all.
    let s = reconcile(&base(), &local, &s.server, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    assert!(s.listed.is_empty());
    assert!(files(&s.device).contains(&("d/REPORT.TXT".to_string(), "c0".to_string())));
}

#[test]
fn names_case_only_rename_is_a_rename() {
    let mut local = base();
    local.insert(X, D, "X.TXT", file("c0"));
    let s = reconcile(&base(), &local, &base(), &ctx(Volume::Ntfs, vec![]), 100).expect("ok");
    ends_with(&s, &[("d/X.TXT", "c0")]);
}

#[test]
fn names_engine_names_at_the_root_are_not_synced() {
    let mut remote = base();
    remote.insert(30, ROOT, ".hearthsync", Kind::Folder);
    remote.insert(31, ROOT, "a.hearthtmp", file("c3"));
    let s = reconcile(&base(), &base(), &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    assert_eq!(s.listed.get(&30), Some(&Listing::EngineName));
    assert_eq!(s.listed.get(&31), Some(&Listing::EngineName));
    assert_eq!(files(&s.device), want(&[("d/x.txt", "c0")]));
}

#[test]
fn r21_renamed_to_an_engine_name_on_hearth_is_a_delete_for_the_device() {
    // R21 parts 1 and 2: the two engine patterns are in every root's
    // list, so an entry Hearth renames to one is left out of Hearth's
    // picture like any ignored name; the one difference is the listing.
    let ext4 = ctx(Volume::Ext4, vec![]);
    let on_hearth = renamed("x.hearthtmp", "c0");
    let s = reconcile(&base(), &base(), &on_hearth, &ext4, 100).expect("ok");
    assert_eq!(files(&s.server), want(&[("d/x.hearthtmp", "c0")]));
    assert_eq!(files(&s.device), Vec::new());
    assert_eq!(s.listed, BTreeMap::from([(X, Listing::EngineName)]));
    // An edit made on the device wins (row B): a new file under the old
    // name, beside the entry that is not touched.
    let s = reconcile(&base(), &renamed("x.txt", "c1"), &on_hearth, &ext4, 100).expect("ok");
    assert_eq!(
        files(&s.server),
        want(&[("d/x.hearthtmp", "c0"), ("d/x.txt", "c1")])
    );
    assert_eq!(files(&s.device), want(&[("d/x.txt", "c1")]));
    // "Compared as the volume compares names" (R14): in upper case the
    // name is the engine's on NTFS and anyone's on ext4.
    let upper = renamed("X.HEARTHTMP", "c0");
    let ntfs = ctx(Volume::Ntfs, vec![]);
    let s = reconcile(&base(), &base(), &upper, &ntfs, 100).expect("ok");
    assert_eq!(files(&s.device), Vec::new());
    assert_eq!(s.listed, BTreeMap::from([(X, Listing::EngineName)]));
    let s = reconcile(&base(), &base(), &upper, &ext4, 100).expect("ok");
    assert_eq!(files(&s.device), want(&[("d/X.HEARTHTMP", "c0")]));
    assert_eq!(s.listed, BTreeMap::new());
}

#[test]
fn r21_an_engine_name_is_listed_where_it_is_the_topmost_name_outside_sync() {
    // What is inside an ignored folder is as unseen as the folder; what
    // is inside an engine-named folder is covered by that folder's
    // listing.
    let mut remote = base();
    remote.insert(30, D, "cache.tmp", Kind::Folder);
    remote.insert(31, 30, "a.hearthtmp", file("c3"));
    remote.insert(32, D, "b.hearthtmp", Kind::Folder);
    remote.insert(33, 32, "inner.hearthtmp", file("c4"));
    let s = reconcile(&base(), &base(), &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    assert_eq!(s.listed, BTreeMap::from([(32, Listing::EngineName)]));
    assert_eq!(files(&s.device), want(&[("d/x.txt", "c0")]));
    assert_eq!(s.server, remote);
}

#[test]
fn names_an_item_moved_into_a_folder_that_waits_is_not_deleted_next_time() {
    // Seed 8712. The device holds `n2`; Hearth has renamed it to a name
    // the device cannot hold (R10) and then moved its folder into a
    // folder that waits on this device for its name. The item is then on
    // Hearth alone, and so is no longer in the synced tree: kept there,
    // the next merge would read the device's missing copy as the
    // person's delete and send it.
    let ntfs = ctx(Volume::Ntfs, vec![]);
    let (held, folder, item, waits) = (20, 21, 22, 30);
    let mut b = IdTree::new();
    b.insert(held, ROOT, "Report.txt", file("c5"));
    b.insert(folder, ROOT, "d2", Kind::Folder);
    b.insert(item, ROOT, "n2", file("c2"));
    let mut remote = IdTree::new();
    remote.insert(held, ROOT, "Report.txt", file("c5"));
    remote.insert(waits, ROOT, "report.txt", Kind::Folder);
    remote.insert(folder, waits, "d2", Kind::Folder);
    remote.insert(item, folder, "what?", file("c2"));
    let s = reconcile(&b, &b, &remote, &ntfs, 100).expect("ok");
    assert_eq!(s.server, remote);
    assert_eq!(files(&s.device), want(&[("Report.txt", "c5")]));
    assert_eq!(s.listed.get(&waits), Some(&Listing::NameClash));
    assert_eq!(s.base.get(item), None);
    let again = reconcile(&s.base, &s.device, &s.server, &ntfs, 200).expect("ok");
    assert_eq!(again.server, remote);
    assert_eq!(files(&again.device), want(&[("Report.txt", "c5")]));
}

#[test]
fn names_an_ignored_file_on_the_disk_holds_its_name() {
    // Seed 9809. The device's own `Thumbs.db` is outside sync, but it is
    // on the disk, and NTFS holds `thumbs.db` as the same name. A folder
    // Hearth renames to `thumbs.db` cannot take the name here: it keeps
    // the name it has (R10; contract-questions M18 (a)), and a new item
    // of that name waits on Hearth (3.8).
    let ntfs = ctx(Volume::Ntfs, vec![]);
    let (folder, litter, new) = (20, 21, 30);
    let mut b = IdTree::new();
    b.insert(folder, ROOT, "d1", Kind::Folder);
    let mut local = b.clone();
    local.insert(litter, ROOT, "Thumbs.db", file("c3"));
    let mut remote = IdTree::new();
    remote.insert(folder, ROOT, "thumbs.db", Kind::Folder);
    let s = reconcile(&b, &local, &remote, &ntfs, 100).expect("ok");
    assert_eq!(s.server, remote);
    assert_eq!(s.device, local);
    assert_eq!(s.listed, BTreeMap::from([(folder, Listing::NameClash)]));
    // A new file of that name on Hearth: it waits there.
    let mut remote = b.clone();
    remote.insert(new, ROOT, "thumbs.db", file("c4"));
    let s = reconcile(&b, &local, &remote, &ntfs, 100).expect("ok");
    assert_eq!(s.device, local);
    assert_eq!(s.listed, BTreeMap::from([(new, Listing::NameClash)]));
    // On ext4 the two are two names, and both arrive.
    let ext4 = ctx(Volume::Ext4, vec![]);
    let s = reconcile(&b, &local, &remote, &ext4, 100).expect("ok");
    assert_eq!(s.listed, BTreeMap::new());
    assert_eq!(
        files(&s.device),
        want(&[("Thumbs.db", "c3"), ("thumbs.db", "c4")])
    );
}

#[test]
fn r16_a_folder_kept_for_ignored_files_becomes_hearths_folder_of_that_name() {
    // Seed 9168. The device keeps a folder Hearth deleted for the
    // ignored file in it (3.14). When Hearth has a new folder at that
    // very name, the two are one folder (3.5, "folder and folder"): it
    // is Hearth's, the ignored file is in it, and nothing is listed.
    let ext4 = ctx(Volume::Ext4, vec![]);
    let (old, litter, new) = (20, 21, 30);
    let mut b = IdTree::new();
    b.insert(old, ROOT, "d2", Kind::Folder);
    let mut local = b.clone();
    local.insert(litter, old, "Thumbs.db", file("c3"));
    let mut remote = IdTree::new();
    remote.insert(new, ROOT, "d2", Kind::Folder);
    let s = reconcile(&b, &local, &remote, &ext4, 100).expect("ok");
    assert_eq!(s.server, remote);
    assert_eq!(s.listed, BTreeMap::new());
    let mut expected = remote.clone();
    expected.insert(litter, new, "Thumbs.db", file("c3"));
    assert_eq!(s.device, expected);
    // Two folders made apart on the two sides are one in the same way,
    // and what the device's held outside sync stays in it.
    let mut local = IdTree::new();
    local.insert(old, ROOT, "d2", Kind::Folder);
    local.insert(litter, old, "Thumbs.db", file("c3"));
    let s = reconcile(&IdTree::new(), &local, &remote, &ext4, 100).expect("ok");
    assert_eq!(s.server, remote);
    assert_eq!(s.device, expected);
}

#[test]
fn conflict_copy_numbering_when_the_name_is_taken() {
    let mut b = base();
    b.insert(40, D, &format!("x {COPY}.txt"), file("old"));
    let mut local = b.clone();
    local.insert(X, D, "x.txt", file("c1"));
    let mut remote = b.clone();
    remote.insert(X, D, "x.txt", file("c2"));
    let s = reconcile(&b, &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    let names: Vec<String> = files(&s.server).into_iter().map(|(p, _)| p).collect();
    assert!(
        names.contains(&"d/x (conflict Lap, 1970-01-01 00.00.00 2).txt".to_string()),
        "{names:?}"
    );
}

/// The review's finding 7: on NTFS, a synced folder `g` holds `k.txt`;
/// the person makes `g/.htaccess` (Hearth refuses the name: it stays
/// local); the web moves `g` into a new folder `what?`, which NTFS cannot
/// hold. The file that never left the device stays on it, and so does
/// its folder, listed `holds_listed` (R44, I10); before, it was in
/// neither tree.
#[test]
fn finding_7_a_device_only_file_keeps_its_folder_when_hearth_moves_it_away() {
    const G: NodeId = 3;
    const K: NodeId = 11;
    const QUESTION: NodeId = 4;
    let mut b = IdTree::new();
    b.insert(G, ROOT, "g", Kind::Folder);
    b.insert(K, G, "k.txt", file("c0"));
    let mut local = b.clone();
    local.insert(30, G, ".htaccess", file("c9"));
    let mut remote = IdTree::new();
    remote.insert(QUESTION, ROOT, "what?", Kind::Folder);
    remote.insert(G, QUESTION, "g", Kind::Folder);
    remote.insert(K, G, "k.txt", file("c0"));
    let ntfs = ctx(Volume::Ntfs, vec![]);
    let s = reconcile(&b, &local, &remote, &ntfs, 100).expect("ok");
    assert_eq!(
        entries(&s.server),
        want(&[("what?", ""), ("what?/g", ""), ("what?/g/k.txt", "c0")])
    );
    // The lead's ruling of 2026-12-05 (R42's fourth point and R10)
    // replaces what this test pinned for `g` and `k.txt`: "a FOLDER
    // Hearth moves into a folder the device cannot hold stays at its
    // synced place with what is in it, listed other_name, its contents
    // syncing by identity". Before: `k.txt` left the device, and `g`
    // stayed only for the file Hearth refuses, listed `holds_listed`.
    assert_eq!(
        entries(&s.device),
        want(&[("g", ""), ("g/.htaccess", "c9"), ("g/k.txt", "c0")])
    );
    assert!(matches!(s.listed.get(&G), Some(Listing::DeviceRefused(_))));
    assert!(matches!(s.listed.get(&30), Some(Listing::HearthRefused(_))));
    // Decided the same way next time.
    let next = reconcile(&s.base, &s.device, &s.server, &ntfs, 200).expect("ok");
    assert_eq!(entries(&next.device), entries(&s.device));
    assert_eq!(entries(&next.server), entries(&s.server));
}

/// The review's finding 8 and R44: a folder Hearth deleted that holds an
/// item sync cannot take "stays, holding just that, and is listed
/// `holds_listed` ... The folder is not uploaded and not made again on
/// Hearth." In a share the person may only read (a new file there stays
/// local), and in the home mount (a name Hearth refuses).
#[test]
fn r44_a_folder_hearth_deleted_stays_on_the_device_alone_for_what_cannot_go_up() {
    const M: NodeId = 5;
    let mut b = IdTree::new();
    b.insert(M, ROOT, "m", Kind::Folder);
    b.insert(D, M, "d", Kind::Folder);
    b.insert(X, D, "x.txt", file("c0"));
    let mut local = b.clone();
    local.insert(30, D, "new.txt", file("c9"));
    let mut remote = IdTree::new();
    remote.insert(M, ROOT, "m", Kind::Folder);
    let read_only = ctx(
        Volume::Ext4,
        vec![MountRule {
            root: M,
            perms: perms::READ,
        }],
    );
    let s = reconcile(&b, &local, &remote, &read_only, 100).expect("ok");
    assert_eq!(entries(&s.server), want(&[("m", "")]));
    assert_eq!(
        entries(&s.device),
        want(&[("m", ""), ("m/d", ""), ("m/d/new.txt", "c9")])
    );
    assert_eq!(s.listed.get(&D), Some(&Listing::HoldsListed));
    assert_eq!(s.listed.get(&30), Some(&Listing::ReadOnlyCreate));
    // The home mount and a name Hearth refuses.
    let mut local = base();
    local.insert(30, D, ".htaccess", file("c9"));
    let mut remote = base();
    remote.nodes.remove(&D);
    remote.nodes.remove(&X);
    let s = reconcile(&base(), &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    assert_eq!(entries(&s.server), want(&[("e", "")]));
    assert_eq!(
        entries(&s.device),
        want(&[("d", ""), ("d/.htaccess", "c9"), ("e", "")])
    );
    assert_eq!(s.listed.get(&D), Some(&Listing::HoldsListed));
    // An edit that survives (row B) takes the folder back to Hearth.
    local.insert(X, D, "x.txt", file("c1"));
    let s = reconcile(&base(), &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    assert_eq!(
        entries(&s.server),
        want(&[("d", ""), ("d/x.txt", "c1"), ("e", "")])
    );
    assert!(!s.listed.contains_key(&D));
}

/// The review's finding 9: R4 says "items", and it comes before the
/// creation rows, which speak of the two sides. Two new local folders of
/// one NFC name are not merged: the one already NFC on disk syncs; a new
/// local file and folder: the NFC one syncs, the other stays as it is; a
/// synced file and a new folder: the synced one keeps the name.
#[test]
fn r4_two_local_items_of_one_name_whatever_their_kinds() {
    let ext4 = ctx(Volume::Ext4, vec![]);
    let mut local = IdTree::new();
    local.insert(30, ROOT, "Cafe\u{301}", Kind::Folder);
    local.insert(31, 30, "a.txt", file("c5"));
    local.insert(32, ROOT, "Caf\u{E9}", Kind::Folder);
    local.insert(33, 32, "b.txt", file("c6"));
    let s = reconcile(&IdTree::new(), &local, &IdTree::new(), &ext4, 100).expect("ok");
    assert_eq!(
        entries(&s.server),
        want(&[("Caf\u{E9}", ""), ("Caf\u{E9}/b.txt", "c6")])
    );
    assert_eq!(entries(&s.device), entries(&local));
    assert_eq!(s.listed.get(&30), Some(&Listing::SecondSpelling));
    // A file and a folder.
    let mut local = IdTree::new();
    local.insert(30, ROOT, "Cafe\u{301}", file("c5"));
    local.insert(32, ROOT, "Caf\u{E9}", Kind::Folder);
    let s = reconcile(&IdTree::new(), &local, &IdTree::new(), &ext4, 100).expect("ok");
    assert_eq!(entries(&s.server), want(&[("Caf\u{E9}", "")]));
    assert_eq!(entries(&s.device), entries(&local));
    assert_eq!(s.copies, Vec::new());
    // The file, not already NFC on disk, is the one that stays, listed
    // (the review of 2026-11-28, note 17).
    assert_eq!(s.listed.get(&30), Some(&Listing::SecondSpelling));
    // A synced file and a new folder: "the one already synced".
    let mut b = IdTree::new();
    b.insert(30, ROOT, "Caf\u{E9}", file("c5"));
    let mut local = b.clone();
    local.insert(32, ROOT, "Cafe\u{301}", Kind::Folder);
    let s = reconcile(&b, &local, &b, &ext4, 100).expect("ok");
    assert_eq!(entries(&s.server), want(&[("Caf\u{E9}", "c5")]));
    assert_eq!(entries(&s.device), entries(&local));
    assert_eq!(s.listed.get(&32), Some(&Listing::SecondSpelling));
}

/// The review's finding 19 (contract-questions M21): a synced file moved
/// on the device into a new folder whose name Hearth refuses cannot go
/// up; Hearth's entry is kept as it is, as for a rename to a refused
/// name, and it is not deleted on Hearth.
#[test]
fn m21_a_synced_file_moved_into_a_refused_folder_keeps_hearths_entry() {
    let mut local = base();
    local.insert(30, ROOT, ".htaccess", Kind::Folder);
    local.insert(X, 30, "x.txt", file("c0"));
    let ext4 = ctx(Volume::Ext4, vec![]);
    let s = reconcile(&base(), &local, &base(), &ext4, 100).expect("ok");
    assert_eq!(entries(&s.server), entries(&base()));
    assert_eq!(entries(&s.device), entries(&local));
    assert_eq!(s.listed.get(&X), Some(&Listing::MovedIntoKept));
    assert!(matches!(s.listed.get(&30), Some(Listing::HearthRefused(_))));
    // Decided the same way next time, and nothing is sent.
    let next = reconcile(&s.base, &local, &s.server, &ext4, 200).expect("ok");
    assert_eq!(entries(&next.server), entries(&base()));
    assert_eq!(entries(&next.device), entries(&local));
}

/// R42, point 4: an item that keeps its own name on the device (R10)
/// and that Hearth also moved to another folder "moves there under the
/// name it has on the device when that name is free there ...; otherwise
/// it stays where it is, listed the same".
#[test]
fn r42_an_item_kept_under_its_name_follows_hearths_move_where_the_name_is_free() {
    let ntfs = ctx(Volume::Ntfs, vec![]);
    let mut remote = base();
    remote.insert(X, E, "x?.txt", file("c0"));
    let s = reconcile(&base(), &base(), &remote, &ntfs, 100).expect("ok");
    assert_eq!(
        entries(&s.device),
        want(&[("d", ""), ("e", ""), ("e/x.txt", "c0")])
    );
    assert!(matches!(s.listed.get(&X), Some(Listing::DeviceRefused(_))));
    // Where `e` already holds an `x.txt` of the device's, it stays.
    let mut local = base();
    local.insert(30, E, "X.TXT", file("c5"));
    let s = reconcile(&base(), &local, &remote, &ntfs, 100).expect("ok");
    assert!(entries(&s.device).contains(&("d/x.txt".to_string(), "c0".to_string())));
    assert!(entries(&s.device).contains(&("e/X.TXT".to_string(), "c5".to_string())));
}

/// R51: "Two entries that both exist on Hearth are never made one." A
/// folder the device renames onto the name of a folder of Hearth's that
/// waits there steps aside under a conflict copy's name by a rename of
/// its own entry; the same for a file of equal content.
#[test]
fn r51_two_entries_of_hearths_are_never_made_one() {
    const W: NodeId = 40;
    let ntfs = ctx(Volume::Ntfs, vec![]);
    // Hearth: folders `Taxes` (synced here) and `taxes` (waiting: NTFS
    // holds the two as one).
    let mut b = IdTree::new();
    b.insert(D, ROOT, "Taxes", Kind::Folder);
    let mut remote = b.clone();
    remote.insert(W, ROOT, "taxes", Kind::Folder);
    let mut local = IdTree::new();
    local.insert(D, ROOT, "taxes", Kind::Folder);
    let s = reconcile(&b, &local, &remote, &ntfs, 100).expect("ok");
    let names: Vec<String> = s.server.nodes.values().map(|n| n.name.clone()).collect();
    assert_eq!(s.server.nodes.len(), 2, "{names:?}");
    assert!(s.server.get(W).is_some_and(|n| n.name == "taxes"));
    assert!(
        s.server
            .get(D)
            .is_some_and(|n| n.name.contains(" (conflict Lap, "))
    );
    // Two files of one content, both Hearth's: still two entries.
    let mut b = IdTree::new();
    b.insert(30, ROOT, "A.txt", file("c1"));
    let mut remote = b.clone();
    remote.insert(31, ROOT, "B.txt", file("c1"));
    let mut local = IdTree::new();
    local.insert(30, ROOT, "B.txt", file("c1"));
    let s = reconcile(&b, &local, &remote, &ctx(Volume::Ext4, vec![]), 100).expect("ok");
    assert_eq!(s.server.nodes.len(), 2);
    assert!(s.server.get(31).is_some_and(|n| n.name == "B.txt"));
    assert!(
        s.server
            .get(30)
            .is_some_and(|n| n.name.contains(" (conflict Lap, "))
    );
}

#[test]
fn every_cell_is_reached() {
    let kinds = [C::None, C::Edit, C::Move, C::Both, C::Delete];
    let mut reached = BTreeSet::new();
    for l in kinds {
        for r in kinds {
            reached.extend(file_case(l, r).cells);
        }
    }
    let folder_kinds = [C::None, C::Move, C::Delete];
    for l in folder_kinds {
        for r in folder_kinds {
            reached.extend(folder_case(l, r).cells);
        }
    }
    reached.extend(creations(file("a"), file("b")).cells);
    reached.extend(creations(Kind::Folder, Kind::Folder).cells);
    let mut both = IdTree::new();
    both.insert(50, ROOT, "f", Kind::Folder);
    both.insert(51, ROOT, "g", file("c"));
    let ctx = ctx(Volume::Ext4, vec![]);
    reached.extend(
        reconcile(&IdTree::new(), &both, &both, &ctx, 100)
            .expect("ok")
            .cells,
    );
    let missing: Vec<String> = all_cells()
        .into_iter()
        .filter(|c| !reached.contains(c))
        .collect();
    assert!(missing.is_empty(), "cells never reached: {missing:?}");
}

/// The lead's ruling on seed 9779 (R4): two spellings on the device and
/// Hearth's own file of that name, of another content. The spelling R4
/// prefers loses the name to Hearth's file and becomes a conflict copy;
/// the other is then alone at the name and becomes one too, and Hearth's
/// file comes down. The same at once as round by round: merging the
/// outcome again changes nothing.
#[test]
fn r4_two_spellings_meet_hearths_own_file_the_same_at_once_and_round_by_round() {
    let ext4 = ctx(Volume::Ext4, vec![]);
    let mut local = IdTree::new();
    local.insert(30, ROOT, "\u{212b}ngstr\u{f6}m", file("c9"));
    local.insert(31, ROOT, "\u{c5}ngstr\u{f6}m", file("c10"));
    let mut remote = IdTree::new();
    remote.insert(8, ROOT, "\u{c5}ngstr\u{f6}m", file("c11"));
    let s = reconcile(&IdTree::new(), &local, &remote, &ext4, 100).expect("ok");
    let server = files(&s.server);
    assert_eq!(server.len(), 3, "{server:?}");
    assert!(server.contains(&("\u{c5}ngstr\u{f6}m".into(), "c11".into())));
    for h in ["c9", "c10"] {
        assert!(
            server
                .iter()
                .any(|(p, c)| c == h && p.contains(" (conflict ")),
            "{h} not a conflict copy: {server:?}"
        );
    }
    assert_eq!(files(&s.device), server);
    assert!(s.listed.is_empty(), "{:?}", s.listed);
    // Round by round: the outcome merged again is the outcome.
    let again = reconcile(&s.base, &s.device, &s.server, &ext4, 200).expect("ok");
    assert_eq!(files(&again.server), server);
    assert_eq!(files(&again.device), server);
    assert!(again.listed.is_empty(), "{:?}", again.listed);
}

/// Seed 15506: without a base (after a restore), the disk's folder `D8`
/// and Hearth's folders `D8` and `d8`, all holding one equal file, on a
/// volume that holds `D8` and `d8` as one name. The disk's `D8` becomes
/// one with Hearth's `D8` (3.5, "folder and folder"), and as the item on
/// the device under that name it keeps the name (3.8: "the first to
/// arrive is synced"; R7: the disk holds it): Hearth's `d8` waits, listed
/// `name_clash`. The same for a file adopted as Hearth's file of equal
/// content. Before, the made-one node was not known as the disk's, the
/// name went to `d8`, and the device took its folder away to download the
/// same files again.
#[test]
fn r7_a_disk_item_made_one_with_hearths_keeps_its_name_against_another_spelling() {
    const DISK_FOLDER: NodeId = 40;
    const DISK_FILE: NodeId = 41;
    const DISK_TOP: NodeId = 42;
    const LOWER: NodeId = 50;
    const UPPER: NodeId = 51;
    let mut local = IdTree::new();
    local.insert(DISK_FOLDER, ROOT, "D8", Kind::Folder);
    local.insert(DISK_FILE, DISK_FOLDER, "n2", file("c1"));
    local.insert(DISK_TOP, ROOT, "A.txt", file("c5"));
    let mut remote = IdTree::new();
    remote.insert(LOWER, ROOT, "d8", Kind::Folder);
    remote.insert(52, LOWER, "n2", file("c1"));
    remote.insert(UPPER, ROOT, "D8", Kind::Folder);
    remote.insert(53, UPPER, "n2", file("c1"));
    remote.insert(54, ROOT, "a.txt", file("c5"));
    remote.insert(55, ROOT, "A.txt", file("c5"));
    let s = reconcile(
        &IdTree::new(),
        &local,
        &remote,
        &ctx(Volume::Apfs, vec![]),
        100,
    )
    .expect("ok");
    assert_eq!(
        files(&s.device),
        want(&[("D8/n2", "c1"), ("A.txt", "c5")]),
        "the disk keeps what it holds"
    );
    assert_eq!(
        files(&s.server),
        want(&[
            ("D8/n2", "c1"),
            ("d8/n2", "c1"),
            ("A.txt", "c5"),
            ("a.txt", "c5")
        ])
    );
    assert_eq!(s.listed.get(&LOWER), Some(&Listing::NameClash));
    assert_eq!(s.listed.get(&54), Some(&Listing::NameClash));
    assert!(!s.listed.contains_key(&UPPER) && !s.listed.contains_key(&55));
}

/// Seed 20536 (stage 8, 3.8 and 3.5's creation row): a new file of the
/// disk and a new file of Hearth's, unknown to each other, whose names are
/// one on this volume (`f3.txt`, `F3.TXT` on NTFS) and whose contents are
/// equal, are one file: Hearth's entry, at Hearth's spelling, nothing
/// sent. With different contents they stay apart: Hearth's waits, listed
/// as the clash, and the disk's goes up under its own name (the lead's
/// ruling on the simulator's seed 43).
#[test]
fn creations_one_name_on_the_volume_and_equal_content_adopt_as_one() {
    let base = IdTree::new();
    let mut remote = IdTree::new();
    remote.insert(20, ROOT, "F3.TXT", file("c1"));
    let mut local = IdTree::new();
    local.insert(30, ROOT, "f3.txt", file("c1"));
    let s = reconcile(&base, &local, &remote, &ctx(Volume::Ntfs, vec![]), 100).expect("ok");
    ends_with(&s, &[("F3.TXT", "c1")]);
    assert!(
        s.server.has(20) && s.device.has(20),
        "Hearth's entry is the file"
    );
    assert!(s.listed.is_empty(), "{:?}", s.listed);
    // Different contents: the clash.
    local.insert(30, ROOT, "f3.txt", file("c2"));
    let s = reconcile(&base, &local, &remote, &ctx(Volume::Ntfs, vec![]), 100).expect("ok");
    assert_eq!(
        files(&s.server),
        want(&[("F3.TXT", "c1"), ("f3.txt", "c2")])
    );
    assert_eq!(files(&s.device), want(&[("f3.txt", "c2")]));
    assert_eq!(s.listed.get(&20), Some(&Listing::NameClash));
}

/// Seed 25047 (stage 3, "local create in a read-only folder"): the right
/// to create is judged where the create lands. A folder the person moved
/// into a read-only mount goes back (R18), and the file they made in it
/// goes back with it and up; one made in a folder of that mount that
/// stays there stays local, listed.
#[test]
fn permissions_a_create_is_judged_where_its_folder_lands() {
    let mut b = base();
    b.insert(40, ROOT, "f", Kind::Folder);
    let mut local = b.clone();
    local.insert(40, D, "f", Kind::Folder);
    local.insert(41, 40, "new.txt", file("c7"));
    let s = reconcile(&b, &local, &b, &ctx(Volume::Ext4, read_only()), 100).expect("ok");
    assert!(
        files(&s.server).contains(&("f/new.txt".to_string(), "c7".to_string())),
        "{:?}",
        files(&s.server)
    );
    assert!(!s.listed.contains_key(&41), "{:?}", s.listed);
    // Made in the read-only folder itself: it stays local, listed.
    let mut local = b.clone();
    local.insert(41, D, "new.txt", file("c7"));
    let s = reconcile(&b, &local, &b, &ctx(Volume::Ext4, read_only()), 100).expect("ok");
    assert_eq!(s.listed.get(&41), Some(&Listing::ReadOnlyCreate));
    assert!(!files(&s.server).iter().any(|(p, _)| p.ends_with("new.txt")));
}

/// Seed 20841 (a fault of the merge, R18): the source's rights hold a
/// moved item only while Hearth still has it. Hearth deleted `x.txt`
/// (in 20841: made the folder a file), so there is nothing at the old
/// place to keep, and the person's move out of the read-only folder is
/// neither undone nor listed `read_only_move`. While Hearth has it, the
/// move stays listed (the test above), and with the old name free it is
/// undone (`permissions_read_only_move_out_undone`).
#[test]
fn permissions_a_move_out_of_a_read_only_folder_of_an_item_hearth_deleted() {
    let mut local = base();
    local.insert(X, E, "x.txt", file("c0"));
    local.insert(30, D, "x.txt", file("c9"));
    let mut remote = base();
    remote.nodes.remove(&X);
    let s = reconcile(
        &base(),
        &local,
        &remote,
        &ctx(Volume::Ext4, read_only()),
        100,
    )
    .expect("ok");
    assert_ne!(s.listed.get(&X), Some(&Listing::ReadOnlyMove));
    assert!(!s.moved_back.contains(&X));
}
