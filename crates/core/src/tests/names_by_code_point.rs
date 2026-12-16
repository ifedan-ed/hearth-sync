//! Seed 21773 of the simulator and its neighbours: a volume that keeps
//! names by code point (NTFS and FAT: an upper-case table, no
//! normalisation; the kit's `fs::NameCompare::CodePoints`, what the kit's
//! Windows volume is) under an engine given `VolumeRules::WINDOWS`. When
//! the seed was found, WINDOWS took two Unicode forms of one name for one
//! name; since the lead's ruling of 2026-12-05 it says two, as NTFS
//! measured, and the scenes hold under either: Hearth holds names in NFC,
//! so two spellings that are one in NFC are R4's case on any volume that
//! holds both. The person makes two (or three) such spellings in one
//! folder; the disk keeps them all, the engine syncs one and lists the
//! others `name_clash`. A clash is decided afresh at each plan: once the
//! holder leaves the name (Hearth renames it within the folder or out of
//! it, or deletes it), the next spelling goes up, with or without a restart
//! of the engine between, and with no rescan of the folder asked for.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::testkit::fs::NameCompare;
use crate::tree::ProblemKind;

/// The Angstrom sign, then the name in NFC (a composed `A` with its ring),
/// then in NFD (`A` and a combining ring): three spellings of one name.
const SIGN: &str = "\u{212b}ngstr\u{f6}m";
/// The NFC spelling of `SIGN`.
const COMPOSED: &str = "\u{c5}ngstr\u{f6}m";
/// The NFD spelling of `SIGN`.
const DECOMPOSED: &str = "A\u{30a}ngstr\u{f6}m";

/// `ete.txt` with acute accents, in NFC.
const ETE: &str = "\u{e9}t\u{e9}.txt";

/// How Hearth takes the holder of the name away from it.
#[derive(Clone, Copy, Debug)]
enum Leave {
    /// Renamed within the folder.
    Within,
    /// Moved to the root under a name Windows refuses (the seed's own
    /// "time 10:30": listed `other_name` there, R10).
    OutToRefusedName,
    /// Deleted.
    Deleted,
}

/// What the engine lists: (kind, path).
fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    let mut v: Vec<_> = e
        .observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect();
    v.sort();
    v
}

/// The clashes listed.
fn clashes(e: &Engine<MemStore>) -> usize {
    listed(e)
        .iter()
        .filter(|(k, _)| *k == ProblemKind::NameClash)
        .count()
}

/// The state of a scene, for a failing assertion.
fn shown(w: &World, e: &Engine<MemStore>) -> String {
    let obs = e.observe().expect("observable");
    format!(
        "disk {:?}\nHearth {:?}\nlisted {:?}\nI8 {:?}",
        w.fs.user_files().keys().collect::<Vec<_>>(),
        w.remote.files().keys().collect::<Vec<_>>(),
        obs.problems,
        guarantees::i8_converged(&obs),
    )
}

/// A code-point volume, an engine with Windows' rules, folder `d1` synced,
/// then the person's spellings written in `d1` with their contents and the
/// folder's change reported. Settled: one went up, the rest are listed.
fn scene(seed: u64, spellings: &[(&str, &[u8])]) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::WINDOWS);
    assert_eq!(w.fs.names, NameCompare::CodePoints, "the kit's NTFS");
    w.remote.client_mkdir(&["d1"]);
    settle(&mut w, &mut e);
    for (name, bytes) in spellings {
        w.fs.write(&["d1", name], bytes);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d1"])));
    settle(&mut w, &mut e);
    assert_eq!(
        under_d1(&w.fs.user_files()),
        spellings.len(),
        "the disk keeps every spelling\n{}",
        shown(&w, &e)
    );
    assert_eq!(
        under_d1(&w.remote.files()),
        1,
        "one went up\n{}",
        shown(&w, &e)
    );
    assert_eq!(
        clashes(&e),
        spellings.len() - 1,
        "the others wait\n{}",
        shown(&w, &e)
    );
    (w, e)
}

/// How many files a listing has in `d1`.
fn under_d1(files: &BTreeMap<String, Vec<u8>>) -> usize {
    files.keys().filter(|p| p.starts_with("d1/")).count()
}

/// Hearth takes its file `d1/<name>` (the name in NFC, as Hearth holds
/// it) away from the name (`how`, `n` making the new name unique), and the
/// engine hears of it from Hearth alone.
fn holder_leaves(w: &mut World, e: &mut Engine<MemStore>, name: &str, how: Leave, n: usize) {
    assert!(
        w.remote.files().contains_key(&format!("d1/{name}")),
        "{how:?}: Hearth holds the name\n{}",
        shown(w, e)
    );
    let within = format!("moved {n}.txt");
    let refused = format!("time 10:3{n}");
    // The first goes to the root, as in the seed; a later one to a folder
    // of its own: the device holds each such file under its old spelling
    // where Hearth put it (R10), and two of them in one folder would be a
    // clash of their own there, which keeps the second where it was.
    let out = format!("out {n}");
    let out_to: Vec<&str> = if n == 0 {
        vec![refused.as_str()]
    } else {
        vec![out.as_str(), refused.as_str()]
    };
    match how {
        Leave::Within => w
            .remote
            .client_move(&["d1", name], &["d1", within.as_str()]),
        Leave::OutToRefusedName => w.remote.client_move(&["d1", name], &out_to),
        Leave::Deleted => w.remote.client_delete(&["d1", name]),
    }
    e.notify(Event::RemoteHint);
    settle(w, e);
}

/// Every content is on Hearth, every one is still on the device or in
/// Hearth's trash, nothing is a clash, and the engine's view converged.
fn assert_all_up(w: &World, e: &Engine<MemStore>, contents: &[&[u8]], tag: &str) {
    assert_eq!(clashes(e), 0, "{tag}: no clash left\n{}", shown(w, e));
    let on_hearth = w.remote.all_hashes();
    for c in contents {
        assert!(
            on_hearth.contains(&crate::ids::Hash::of(c)),
            "{tag}: {:?} reached Hearth\n{}",
            String::from_utf8_lossy(c),
            shown(w, e)
        );
    }
    assert_nothing_lost(w, contents);
    assert_empty(&guarantees::i8_converged(&e.observe().expect("ok")));
}

/// Seed 21773: the Angstrom sign and the composed spelling. Whichever went
/// up leaves the name on Hearth (renamed within `d1`, moved out to a name
/// the device refuses, deleted); the other spelling goes up and nothing
/// is listed as a clash. Before the fix it stayed listed for good.
#[test]
fn seed_21773_a_second_spelling_on_a_code_point_volume_goes_up_when_its_holder_leaves() {
    for how in [Leave::Within, Leave::OutToRefusedName, Leave::Deleted] {
        let (mut w, mut e) = scene(21_773, &[(SIGN, b"c6"), (COMPOSED, b"c7")]);
        holder_leaves(&mut w, &mut e, COMPOSED, how, 0);
        assert_all_up(&w, &e, &[b"c6", b"c7"], &format!("{how:?}"));
    }
}

/// The same with the engine restarted (its database kept) between the
/// clash and the holder's leaving.
#[test]
fn seed_21773_a_restart_between_the_clash_and_the_leaving_changes_nothing() {
    for how in [Leave::Within, Leave::OutToRefusedName, Leave::Deleted] {
        let (mut w, e) = scene(21_773, &[(SIGN, b"c6"), (COMPOSED, b"c7")]);
        let mut e = Engine::new(e.into_store(), World::config(VolumeRules::WINDOWS)).expect("ok");
        settle(&mut w, &mut e);
        assert_eq!(clashes(&e), 1, "{how:?}: still waiting\n{}", shown(&w, &e));
        holder_leaves(&mut w, &mut e, COMPOSED, how, 0);
        assert_all_up(&w, &e, &[b"c6", b"c7"], &format!("{how:?}"));
    }
}

/// Three spellings: two wait. When the holder leaves, one of the two goes
/// up and holds the name, and the third still waits, for it; when that
/// one leaves too, the third goes up.
#[test]
fn three_spellings_go_up_one_by_one_as_each_holder_leaves() {
    for how in [Leave::Within, Leave::OutToRefusedName, Leave::Deleted] {
        let (mut w, mut e) = scene(
            21_774,
            &[(SIGN, b"sign"), (COMPOSED, b"nfc"), (DECOMPOSED, b"nfd")],
        );
        holder_leaves(&mut w, &mut e, COMPOSED, how, 0);
        assert_eq!(
            clashes(&e),
            1,
            "{how:?}: the third waits for the new holder\n{}",
            shown(&w, &e)
        );
        holder_leaves(&mut w, &mut e, COMPOSED, how, 1);
        assert_all_up(&w, &e, &[b"sign", b"nfc", b"nfd"], &format!("{how:?}"));
    }
}

/// NFC against NFD of one name (`ete` with acute accents) on such a
/// volume: two files on the disk, one name for the engine; the second goes
/// up when the first leaves.
#[test]
fn nfc_and_nfd_of_one_name_on_a_code_point_volume_go_up_in_turn() {
    for how in [Leave::Within, Leave::OutToRefusedName, Leave::Deleted] {
        let (mut w, mut e) = scene(21_775, &[(ETE, b"nfc"), ("e\u{301}te\u{301}.txt", b"nfd")]);
        holder_leaves(&mut w, &mut e, ETE, how, 0);
        assert_all_up(&w, &e, &[b"nfc", b"nfd"], &format!("{how:?}"));
    }
}

/// The read costs one listing only where a spelling waits for the name
/// that was left: Hearth renaming another file of the folder with the
/// waiting spelling, a file of that very name in another folder, or one
/// beside a link of another spelling (listed by its path too, but as a
/// link, which no free name changes), reads no folder of the disk.
#[test]
fn a_name_left_that_no_spelling_waits_for_reads_no_folder() {
    let (mut w, mut e) = scene(21_776, &[(SIGN, b"c6"), (COMPOSED, b"c7")]);
    w.remote.client_write(&["d1", "other.txt"], b"other");
    w.remote.client_write(&["d2", COMPOSED], b"elsewhere");
    w.remote.client_write(&["d3", COMPOSED], b"beside a link");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.fs.symlink(&["d3", SIGN], "anywhere");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d3"])));
    settle(&mut w, &mut e);
    assert!(
        listed(&e)
            .iter()
            .any(|(k, p)| *k == ProblemKind::Symlink && p.starts_with("d3/")),
        "the link is listed\n{}",
        shown(&w, &e)
    );
    for (from, to) in [
        (["d1", "other.txt"], ["d1", "renamed.txt"]),
        (["d2", COMPOSED], ["d2", "renamed.txt"]),
        (["d3", COMPOSED], ["d3", "renamed.txt"]),
    ] {
        let calls = w.fs.calls.len();
        w.remote.client_move(&from, &to);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert!(
            w.fs.read_file(&to).is_some(),
            "{from:?}: followed on the disk\n{}",
            shown(&w, &e)
        );
        let listed_dirs = w.fs.calls[calls..]
            .iter()
            .filter(|c| **c == "list_dir")
            .count();
        // Exactly one listing: the move's own look at the name it takes
        // the file from (`renamed_out_of_its_picture`, since the review
        // of the looks: this volume answers for other spellings). No
        // folder is read for the spelling that waits.
        assert_eq!(
            listed_dirs, 1,
            "{from:?}: the look's listing and no folder read"
        );
        assert_eq!(clashes(&e), 1, "{from:?}: the spelling still waits");
    }
}
