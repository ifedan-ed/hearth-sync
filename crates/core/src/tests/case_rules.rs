//! Each system's comparison of case, as measured on real disks (the
//! real-disk letters scene, GitHub run 47503601807; the lead's ruling of
//! 2026-12-05): APFS folds case by Unicode's full folding, NTFS by its
//! upper-case table, one unit to one, nothing outside ASCII into it. The
//! kit's volumes compare by their own readings of the two
//! (`testkit::fs`), apart from the engine's keys.

use super::*;
use crate::store::{MetaKey, Store, Write};
use crate::tree::ProblemKind;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// On APFS `Straße.txt` and `STRASSE.txt` are one name. Hearth holds both
/// in one folder: the device holds one, the other is listed as a clash,
/// and nothing is tried again and again. Keyed apart (Unicode's simple
/// folding), the second download's create collided with the first file.
#[test]
fn on_apfs_two_spellings_one_name_by_full_folding_are_one_file_and_a_listing() {
    let (mut w, mut e) = setup(65_100, VolumeRules::MACOS);
    w.remote.client_write(&["d", "Stra\u{df}e.txt"], b"one");
    w.remote.client_write(&["d", "STRASSE.txt"], b"two");
    settle(&mut w, &mut e);
    let disk = w.fs.user_files();
    let held: Vec<&String> = disk.keys().filter(|k| k.starts_with("d/")).collect();
    assert_eq!(held.len(), 1, "{disk:?}");
    let l = listed(&e);
    assert!(
        l.iter()
            .any(|(k, p)| *k == ProblemKind::NameClash && p.starts_with("d/")),
        "{l:?}"
    );
    assert_eq!(w.remote.files().len(), 2, "Hearth keeps both");
    let from = w.remote.log.len();
    for _ in 0..24 {
        w.clock.advance(3_600_000_000_000);
        settle(&mut w, &mut e);
    }
    assert!(
        w.remote.busy_requests_since(from).is_empty(),
        "nothing sent again: {:?}",
        &w.remote.log[from..]
    );
}

/// On NTFS the long s and `s`, `ẞ` and `ß` are two names each: Hearth's
/// four files are four files on the device, nothing listed. Keyed as one
/// (Unicode's simple folding), two of them were listed as clashes.
#[test]
fn on_ntfs_letters_its_table_keeps_apart_are_four_files() {
    let (mut w, mut e) = setup(65_110, VolumeRules::WINDOWS);
    for (name, body) in [
        ("\u{17f}.txt", &b"long s"[..]),
        ("s.txt", b"s"),
        ("\u{1e9e}.txt", b"capital sharp s"),
        ("\u{df}.txt", b"sharp s"),
    ] {
        w.remote.client_write(&["d", name], body);
    }
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_eq!(w.fs.user_files().len(), 4);
    assert_converged(&w, &e);
}

/// A store whose keys were built by an older rule (here: `Straße.txt`
/// keyed `straße.txt` by Unicode's simple folding, and no rule stored, as
/// every store before the keys followed the measurement): the start
/// builds every key again by its own rule before anything reads by key,
/// and stores the rule. The file is still the synced file it was: nothing
/// removed or sent; Hearth's `STRASSE.txt`, one name with it on APFS, is
/// listed. Left with the old key, the scan reads the file under its new
/// key as another item.
/// A device on APFS that synced `d/Straße.txt`, its store as an engine
/// before the keys followed the measurement left it: the file keyed
/// `straße.txt` (Unicode's simple folding) and no rule stored.
fn keyed_by_an_older_rule(seed: u64) -> (World, MemStore) {
    let (mut w, mut e) = setup(seed, VolumeRules::MACOS);
    w.remote.client_write(&["d", "Stra\u{df}e.txt"], b"one");
    settle(&mut w, &mut e);
    let mut store = e.into_store();
    let mut old = Vec::new();
    for n in store.all_nodes().expect("ok") {
        if let Some(mut l) = store.node(n).expect("ok").and_then(|r| r.local)
            && l.name.as_str() == Some("Stra\u{df}e.txt")
        {
            l.key = crate::names::NameKey("stra\u{df}e.txt".into());
            old.push(Write::PutLocal(l));
        }
    }
    assert_eq!(old.len(), 1);
    old.push(Write::DelMeta(MetaKey::NameKeys));
    store.apply(old).expect("applied");
    (w, store)
}

#[test]
fn a_start_builds_the_keys_of_an_older_rule_again() {
    let (mut w, store) = keyed_by_an_older_rule(65_120);
    let from = w.remote.log.len();
    let mut e = Engine::new(store, World::config(VolumeRules::MACOS)).expect("ok");
    w.remote.client_write(&["d", "STRASSE.txt"], b"two");
    settle(&mut w, &mut e);
    let keys: Vec<String> = e
        .store()
        .all_nodes()
        .expect("ok")
        .into_iter()
        .filter_map(|n| e.store().node(n).expect("ok").and_then(|r| r.local))
        .map(|l| l.key.0)
        .collect();
    assert!(keys.contains(&"strasse.txt".to_owned()), "{keys:?}");
    assert_eq!(
        w.remote.read_path(&["d", "Stra\u{df}e.txt"]).as_deref(),
        Some(&b"one"[..])
    );
    assert_eq!(
        w.fs.read_file(&["d", "Stra\u{df}e.txt"]).as_deref(),
        Some(&b"one"[..])
    );
    for kind in [
        "delete",
        "create_file",
        "upload_start",
        "replace_content",
        "move",
    ] {
        assert_eq!(
            w.remote.log[from..].iter().filter(|r| *r == kind).count(),
            0,
            "{kind}: {:?}",
            &w.remote.log[from..]
        );
    }
    let l = listed(&e);
    assert!(l.iter().any(|(k, _)| *k == ProblemKind::NameClash), "{l:?}");
    assert_eq!(
        e.store().meta(MetaKey::NameKeys).expect("ok"),
        Some(VolumeRules::MACOS.key_rule())
    );
}

/// The rebuild cut by a power cut at every step of the start that does
/// it (the lead's I11 and I12 ask): the rebuild commits in chunks, each
/// leaving the store consistent, and stores the rule last, so a cut leaves
/// some keys built and no rule (a cut inside a chunk:
/// `key_rebuild::a_rebuild_of_many_chunks_cut_anywhere_finishes`). The next start
/// builds the keys again where they are old, and nothing is lost: the
/// file stays on the device and on Hearth as it was, nothing of it is
/// written to Hearth, and the keys end built by the rule.
#[test]
fn a_power_cut_in_the_rebuild_of_the_keys_loses_nothing() {
    for cut_at in 1..16 {
        let (mut w, store) = keyed_by_an_older_rule(65_130);
        let from = w.remote.log.len();
        let mut e = Engine::new(store, World::config(VolumeRules::MACOS)).expect("ok");
        for _ in 0..cut_at {
            let _ = step_or_wake(&mut w, &mut e);
        }
        let mut store = e.into_store();
        store.lose_unsynced(0);
        w.fs.power_cut();
        let mut e = Engine::new(store, World::config(VolumeRules::MACOS)).expect("ok");
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(
            w.fs.read_file(&["d", "Stra\u{df}e.txt"]).as_deref(),
            Some(&b"one"[..]),
            "cut at step {cut_at}"
        );
        assert_eq!(
            w.remote.read_path(&["d", "Stra\u{df}e.txt"]).as_deref(),
            Some(&b"one"[..]),
            "cut at step {cut_at}"
        );
        for kind in [
            "delete",
            "create_file",
            "upload_start",
            "replace_content",
            "move",
        ] {
            assert_eq!(
                w.remote.log[from..].iter().filter(|r| *r == kind).count(),
                0,
                "cut at step {cut_at}, {kind}: {:?}",
                &w.remote.log[from..]
            );
        }
        assert_eq!(
            e.store().meta(MetaKey::NameKeys).expect("ok"),
            Some(VolumeRules::MACOS.key_rule()),
            "cut at step {cut_at}"
        );
    }
}
