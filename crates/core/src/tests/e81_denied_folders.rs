//! E81 (the simulator's seeds 22248 and 22598): a folder the disk would
//! not let the engine make is listed `denied`, and must be made once the
//! permission is back, by the same two wakes a refused download has
//! (E39, E47; R46: no new timer). A read of the folder it goes into wakes
//! it; with no such read, the slow look at denied writes
//! (`wake_denied_writes`) finds its place open. Before, both took files
//! only: a folder of Hearth's (22598) waited for the full rescan, and a
//! mount's own folder (22248), whose place is the mount's path and not a
//! child of any entry, was never made.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

/// Lets the slow timer's period pass (and not the full rescan's), and runs
/// to idle again.
fn after_one_slow_period(w: &mut World, e: &mut Engine<MemStore>) {
    let period = i64::try_from(e.config().problem_retry_s).expect("small");
    w.clock.advance(period * 1_000_000_000 + 1);
    settle(w, e);
}

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("ok")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// 22598: a folder made on Hearth inside a folder the device may not
/// write in is listed `denied`; the person opens the folder again and no
/// watcher event names it: the next slow period makes the folder.
#[test]
fn e81_a_denied_folder_is_made_on_the_slow_timer_once_its_place_opens() {
    let (mut w, mut e) = synced(8101, VolumeRules::LINUX, &[(&["d", "a.txt"], b"a")]);
    w.fs.read_only.push(LocalPath::from_strs(&["d"]));
    w.remote.client_mkdir(&["d", "sub"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(listed(&e), vec![(ProblemKind::Denied, "d/sub".to_owned())]);
    assert!(!w.fs.exists(&["d", "sub"]));
    let from = w.remote.log.len();
    after_one_slow_period(&mut w, &mut e);
    assert_empty(&w.remote.busy_requests_since(from));
    assert_eq!(listed(&e).len(), 1, "still closed, still listed");

    w.fs.read_only.clear();
    after_one_slow_period(&mut w, &mut e);
    assert!(w.fs.exists(&["d", "sub"]), "made once the place is open");
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// 22248: a mount's own folder, whose place (the sync root here) the
/// device may not write in, is listed `denied`; the person opens the root
/// again and the watcher names the root: its read wakes the mount's
/// folder, which is no child of any entry of Hearth's.
#[test]
fn e81_a_denied_mount_folder_is_made_when_the_folder_above_is_read() {
    let (mut w, mut e) = synced(8102, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    w.fs.read_only.push(LocalPath::from_strs(&[]));
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(listed(&e), vec![(ProblemKind::Denied, "Team".to_owned())]);
    assert!(!w.fs.exists(&["Team"]));

    w.fs.read_only.clear();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&[])));
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Team"]), "made at the read of the root");
    assert_empty(&listed(&e));
    w.remote.client_write(&["Team", "g.txt"], b"g");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Team", "g.txt"]).as_deref(),
        Some(&b"g"[..])
    );
    assert_converged(&w, &e);
}

/// The same mount's folder with no watcher event: the slow look finds the
/// mount's place open.
#[test]
fn e81_a_denied_mount_folder_is_made_on_the_slow_timer_once_its_place_opens() {
    let (mut w, mut e) = synced(8103, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    w.fs.read_only.push(LocalPath::from_strs(&[]));
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(listed(&e), vec![(ProblemKind::Denied, "Team".to_owned())]);

    w.fs.read_only.clear();
    after_one_slow_period(&mut w, &mut e);
    assert!(w.fs.exists(&["Team"]), "made once the place is open");
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// A file whose read the disk refused, deleted by the person while Hearth
/// edits it: Hearth's edit wins and comes down, into a folder the device
/// may not write in by then, and is listed `denied`. Once the folder is
/// open the slow look must find it. The note of the refused read outlived
/// the file, the slow look left the item to that read, and there was
/// nothing to read: it stayed listed until the full rescan.
#[test]
fn a_download_denied_after_a_refused_read_is_made_once_its_place_opens() {
    let (mut w, mut e) = synced(8103, VolumeRules::LINUX, &[(&["d", "a.txt"], b"a")]);
    // The person's edit cannot be read: listed.
    w.fs.write(&["d", "a.txt"], b"edited here");
    w.fs.denied.push(LocalPath::from_strs(&["d", "a.txt"]));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::Denied, "d/a.txt".to_owned())]
    );
    // Hearth edits it, and the person deletes it; nothing may be written
    // in the folder.
    w.fs.denied.clear();
    w.fs.remove(&["d", "a.txt"]);
    w.fs.read_only.push(LocalPath::from_strs(&["d"]));
    w.remote.client_write(&["d", "a.txt"], b"edited on Hearth");
    e.notify(Event::RemoteHint);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::Denied, "d/a.txt".to_owned())]
    );

    w.fs.read_only.clear();
    after_one_slow_period(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_eq!(
        w.fs.read_file(&["d", "a.txt"]).as_deref(),
        Some(&b"edited on Hearth"[..])
    );
    assert_converged(&w, &e);
}

/// The simulator's seed 217048: the disk denies a folder while a new one in
/// it is on its way to Hearth, and Hearth puts a file in the outer folder's
/// place meanwhile. Once the denial has ended nothing stays listed for it
/// after a slow period, whichever step of the engine the denial came at.
/// Before, the outer folder stayed for the listed one in it and the listed
/// one waited for the outer: no timer came for a new folder's denial.
#[test]
fn a_new_folder_denied_on_its_way_is_looked_at_again_once_the_denial_ends() {
    let mut denied_alone = 0;
    for steps in 0..12 {
        let files: &[(&[&str], &[u8])] = &[(&["d", "a.txt"], b"a"), (&["keep.txt"], b"k")];
        let (mut w, mut e) = synced(8104, VolumeRules::LINUX, files);
        w.fs.mkdir_all(&["d", "new"]);
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
        for _ in 0..steps {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        w.fs.denied.push(LocalPath::from_strs(&["d"]));
        for _ in 0..20 {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        denied_alone += usize::from(listed(&e).iter().any(|(_, at)| at == "d/new"));
        w.remote.client_delete(&["d"]);
        w.remote.client_write(&["d"], b"a file now");
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        w.fs.denied.clear();
        after_one_slow_period(&mut w, &mut e);
        after_one_slow_period(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
    }
    assert!(denied_alone > 0, "the new folder was never listed itself");
}
