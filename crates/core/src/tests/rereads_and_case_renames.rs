//! Two faults the simulator found (fresh seeds 22800-23199 on c11e9a4,
//! where the reference model is right), as core scenes.
//!
//! - Seed 22899: a move the device sends across two mounts (home into a
//!   team folder) is answered 404, because the web deleted the folder
//!   it moved. The home mount's feed explains that 404; the team
//!   folder's feed has nothing to say about it. The engine judged the
//!   404 per mount, so the team folder's part stood "unexplained" and
//!   the team folder was resynced without history (rule 9), which drops
//!   every base there: a file the person had deleted on the device, its
//!   delete not yet sent, then had no evidence of that delete and was
//!   downloaded again. One 404 is one answer: it is explained when the
//!   feed shows any entry it named changed (sync-api.md 6.6 rules 8, 9).
//! - Seed 22981: Hearth renames `f3.txt` to `F3.TXT` (case only); on a
//!   volume where both spell one name the device renames through a
//!   temporary name, and the first rename is refused because another
//!   program holds the file open. The next try took the item found at
//!   `F3.TXT` (the old spelling, the same file to that volume) for the
//!   rename made before a crash, and recorded it there: nothing listed,
//!   the disk kept `f3.txt` for good. A refused case-only rename keeps
//!   its old row, is listed `in_use`, and is done when the use ends.

use super::*;
use crate::engine::Event;
use crate::env::Clock;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// Seed 22899's shape. A team folder `Club` (every right) holds
/// `f7.txt`, home holds the folder `d2`, both synced. On the device the
/// person deletes `Club/f7.txt` and moves `d2` into the team folder as
/// `Club/d9`; before the move reaches Hearth the web deletes `d2`, so
/// the move is answered 404. The person's delete reaches Hearth, the
/// file is never downloaded again, and the team folder is not resynced
/// (no whole listing of it after the 404).
#[test]
fn a_404_on_a_move_across_mounts_explained_by_one_mount_keeps_a_pending_delete() {
    let (mut w, mut e) = setup(22_899, VolumeRules::MACOS);
    w.remote
        .add_mount("team:1", "team", "team:1", "Club", "ada");
    w.remote.client_mkdir(&["d2"]);
    w.remote.client_write(&["Club", "f7.txt"], b"c5");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let from = w.remote.log.len();
    w.fs.remove(&["Club", "f7.txt"]);
    w.fs.rename(&["d2"], &["Club", "d9"]);
    w.remote.client_delete(&["d2"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let log: Vec<&String> = w.remote.log[from..].iter().collect();
    println!("22899 requests after the person's acts: {log:?}");
    println!(
        "22899 end: disk {:?}; hearth {:?}; listed {:?}",
        w.fs.user_files().keys().collect::<Vec<_>>(),
        w.remote.files().keys().collect::<Vec<_>>(),
        listed(&e)
    );
    assert!(log.iter().any(|r| *r == "move"), "the move was sent");
    assert!(
        w.fs.read_file(&["Club", "f7.txt"]).is_none(),
        "the person's delete was undone: Club/f7.txt is on the disk again"
    );
    assert!(
        w.remote.read_path(&["Club", "f7.txt"]).is_none(),
        "the person's delete never reached Hearth"
    );
    assert!(
        !log.iter().any(|r| *r == "tree"),
        "a 404 the home mount's feed explains resynced a mount: {log:?}"
    );
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// Seed 22981's shape, on a volume where case is one name (APFS). The
/// web renames `d1/f3.txt` to `d1/F3.TXT` while another program holds
/// the file open on the device. The rename is refused, retried with the
/// backoff, and listed `in_use` at the second refusal; meanwhile the
/// engine pictures the file where it is (`d1/f3.txt`). When the program
/// lets go, the slow timer does the rename, and the two sides agree
/// with nothing listed.
#[test]
fn a_case_only_rename_refused_in_use_keeps_its_row_is_listed_and_is_done_later() {
    let (mut w, mut e) = synced(22_981, VolumeRules::MACOS, &[(&["d1", "f3.txt"], b"c1")]);
    let held = LocalPath::from_strs(&["d1", "f3.txt"]);
    w.fs.in_use.push(held.clone());
    w.remote.client_move(&["d1", "f3.txt"], &["d1", "F3.TXT"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let obs = e.observe().expect("ok");
    let pictured: Vec<String> = obs
        .nodes
        .iter()
        .filter_map(|n| n.local_path.as_ref().map(LocalPath::display))
        .collect();
    println!(
        "22981 while in use: disk {:?}; pictured {pictured:?}; listed {:?}",
        w.fs.user_files().keys().collect::<Vec<_>>(),
        listed(&e)
    );
    assert!(
        w.fs.user_files().contains_key("d1/f3.txt"),
        "the disk keeps the old spelling while the file is open"
    );
    assert!(
        pictured.iter().any(|p| p == "d1/f3.txt") && !pictured.iter().any(|p| p == "d1/F3.TXT"),
        "the engine pictures the file where it is: {pictured:?}"
    );
    assert_eq!(
        listed(&e),
        [(ProblemKind::InUse, "d1/f3.txt".to_owned())],
        "a refused rename is listed in_use"
    );
    // The program lets go; the slow timer's period passes.
    w.fs.in_use.retain(|p| *p != held);
    let period = World::config(VolumeRules::MACOS).problem_retry_s;
    let t = w.clock.now_ns() + i64::try_from(period).expect("small") * 1_000_000_000 + 1;
    w.clock.set(t);
    settle(&mut w, &mut e);
    println!(
        "22981 after the use ended: disk {:?}; listed {:?}",
        w.fs.user_files().keys().collect::<Vec<_>>(),
        listed(&e)
    );
    assert!(
        w.fs.user_files().contains_key("d1/F3.TXT"),
        "the rename is done when the use ends"
    );
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}
