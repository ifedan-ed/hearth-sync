//! E36 from the simulator, as the lead ruled (option 2) and as the plan's
//! 3.4 rule 3 says at Hearth 517c4d97: a folder found at a new place under
//! the same file id with an unchanged birth time is the same folder,
//! wherever its children went; a reused inode has a new birth time and is
//! a delete and a creation; where the system keeps no birth time only the
//! known-child test applies.

use super::*;
use crate::engine::Event;

/// E36 from the simulator (scenario nextcloud/moves/invert-hierarchy):
/// the person turns `A/B` into `B/A` on the device (`A/B` to `B`, then
/// `A` into `B`). The two moves reach Hearth as moves of the same two
/// entries: both keep their ids (and so their shares and versions), no
/// folder is deleted on Hearth and none is made.
#[test]
fn e36_a_hierarchy_inverted_on_the_device_moves_both_entries() {
    for rules in [VolumeRules::LINUX, VolumeRules::WINDOWS] {
        let (mut w, mut e) = synced(9361, rules, &[(&["A", "B", "f"], b"c1")]);
        let a = w.remote.id_at(&["A"]).expect("A");
        let b = w.remote.id_at(&["A", "B"]).expect("B");
        let f = w.remote.id_at(&["A", "B", "f"]).expect("f");
        let from = w.remote.log.len();
        w.fs.rename(&["A", "B"], &["B"]);
        w.fs.rename(&["A"], &["B", "A"]);
        e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(w.remote.id_at(&["B"]), Some(b.clone()), "{rules:?}");
        assert_eq!(w.remote.id_at(&["B", "A"]), Some(a.clone()), "{rules:?}");
        assert_eq!(w.remote.id_at(&["B", "f"]), Some(f.clone()), "{rules:?}");
        let asked = w.remote.busy_requests_since(from);
        assert!(
            !asked
                .iter()
                .any(|r| r.starts_with("delete") || r == "make_folder"),
            "{rules:?}: {asked:?}"
        );
        let problems = e.observe().expect("ok").problems;
        assert!(problems.is_empty(), "{rules:?}: {problems:#?}");
    }
}

/// The reuse half of the rule: the person moves `A/f.txt` out, deletes
/// `A`, makes a new folder `C` that the volume gives `A`'s inode number
/// (with a new birth time), and puts `f.txt` into it. `C` holds a known
/// child of `A` under `A`'s number, which the known-child test alone took
/// for `A` moved: `A`'s id, shares and versions would pass to a folder the
/// person never shared. With birth times it is a delete of `A` and a new
/// folder `C`; `f.txt` keeps its id.
#[test]
fn e36_a_reused_inode_with_a_new_birth_time_is_a_delete_and_a_creation() {
    let (mut w, mut e) = synced(9362, VolumeRules::LINUX, &[(&["A", "f.txt"], b"c1")]);
    let a = w.remote.id_at(&["A"]).expect("A");
    let f = w.remote.id_at(&["A", "f.txt"]).expect("f");
    let inode = w.fs.file_id_at(&["A"]).expect("A on disk");
    w.fs.rename(&["A", "f.txt"], &["f.txt"]);
    w.fs.remove(&["A"]);
    w.fs.mkdir_reusing_id(&["C"], inode);
    w.fs.rename(&["f.txt"], &["C", "f.txt"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let c = w.remote.id_at(&["C"]).expect("C made on Hearth");
    assert_ne!(c, a, "a new folder, not A's entry");
    assert!(w.remote.id_at(&["A"]).is_none());
    assert_eq!(w.remote.id_at(&["C", "f.txt"]), Some(f));
}

/// Where the system keeps no birth time, the old rule stands: the folder
/// whose children all moved out is not known again at its new place, and
/// becomes a delete and a creation (it costs an id, never data).
#[test]
fn e36_without_birth_times_only_the_known_child_test_applies() {
    let (mut w, mut e) = setup(9363, VolumeRules::LINUX);
    w.fs.birth_times = false;
    w.remote.client_write(&["A", "B", "f"], b"c1");
    settle(&mut w, &mut e);
    let a = w.remote.id_at(&["A"]).expect("A");
    let b = w.remote.id_at(&["A", "B"]).expect("B");
    w.fs.rename(&["A", "B"], &["B"]);
    w.fs.rename(&["A"], &["B", "A"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.id_at(&["B"]), Some(b), "B kept its child");
    let new_a = w.remote.id_at(&["B", "A"]).expect("B/A");
    assert_ne!(new_a, a, "A had no known child inside");
}
