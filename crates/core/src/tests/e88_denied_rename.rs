//! E88 (the simulator's seed 23371, I7): a synced file the system refuses
//! the engine reading (listed `denied`) is renamed by the person out of
//! the refused path. The volume keeps its file id, so the file at the new
//! name is the synced entry renamed (3.4 rule 3): it must go to Hearth as
//! a move of the entry, with Hearth's edit following it, never as a new
//! file beside Hearth's, which brought the content the web replaced back
//! and left the person two files. Read with other bytes than the base
//! after the rename, it is an edit against Hearth's edit (3.5): a
//! conflict copy, nothing lost.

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

/// The scene up to the rename: f5.txt synced with c2; the system denies
/// it and the engine meets the refusal (a touch it reads); the web edits
/// it to c4, not yet heard; the person renames it to f8.txt, out of the
/// denied path (the denial stays on the path f5.txt, as the simulator's).
fn renamed_out_of_a_denial(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(seed, VolumeRules::MACOS, &[(&["f5.txt"], b"c2")]);
    w.fs.denied.push(LocalPath::from_strs(&["f5.txt"]));
    w.fs.write(&["f5.txt"], b"c2");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&[])));
    settle(&mut w, &mut e);
    assert!(
        listed(&e).contains(&(ProblemKind::Denied, "f5.txt".to_owned())),
        "the read is refused and listed: {:?}",
        listed(&e)
    );
    w.remote.client_write(&["f5.txt"], b"c4");
    w.fs.rename(&["f5.txt"], &["f8.txt"]);
    (w, e)
}

/// The engine hears both sides, then the denial is lifted.
fn settle_after_the_rename(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::FolderChanged(LocalPath::from_strs(&[])));
    e.notify(Event::RemoteHint);
    settle(w, e);
    w.fs.denied.clear();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&[])));
    settle(w, e);
    after_one_slow_period(w, e);
}

/// The rename alone: Hearth's entry is renamed to f8.txt and holds the
/// web's c4; c2 never comes back as a file of its own.
#[test]
fn e88_a_denied_file_renamed_away_goes_up_as_a_rename() {
    let (mut w, mut e) = renamed_out_of_a_denial(8801);
    settle_after_the_rename(&mut w, &mut e);
    let files = w.remote.files();
    assert_eq!(
        files,
        BTreeMap::from([("f8.txt".to_owned(), b"c4".to_vec())]),
        "one file, the entry renamed, with the web's edit"
    );
    assert_nothing_lost(&w, &[b"c2", b"c4"]);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// The person also edits the file after the rename: its bytes are not the
/// base, so it is an edit against Hearth's edit: a conflict copy, and
/// nothing lost; the replaced c2 is no current file anywhere.
#[test]
fn e88_a_denied_file_renamed_and_edited_is_a_conflict() {
    let (mut w, mut e) = renamed_out_of_a_denial(8802);
    w.fs.write(&["f8.txt"], b"c9");
    settle_after_the_rename(&mut w, &mut e);
    let files = w.remote.files();
    let mut bodies: Vec<Vec<u8>> = files.values().cloned().collect();
    bodies.sort();
    assert_eq!(
        bodies,
        vec![b"c4".to_vec(), b"c9".to_vec()],
        "Hearth's edit and the person's, each once: {files:?}"
    );
    assert!(!files.contains_key("f5.txt") || files["f5.txt"] != b"c2");
    assert_eq!(conflict_copies(&w).len(), 1, "one conflict copy: {files:?}");
    assert_nothing_lost(&w, &[b"c2", b"c4", b"c9"]);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}
