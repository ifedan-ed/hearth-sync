//! E99 (the simulator's seed 144352): a folder listed for one reason,
//! then denied to the engine, is listed for its first reason again when
//! the denial ends.
//!
//! An item has one listing. A folder whose name Hearth refuses is listed
//! for that; while the disk then refuses the engine reading it, it is
//! listed as not readable instead. When it could be read again that
//! listing went and nothing decided the folder anew: it stayed on the
//! device unsynced and unlisted, and a file made in it waited for it,
//! listed `stuck`.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

#[test]
fn e99_a_folder_listed_for_its_name_is_listed_so_again_after_a_denial_ends() {
    // 255 letters of two bytes each: more than Hearth takes for a name.
    let name: String = "\u{e9}".repeat(255);
    let n = name.as_str();
    for rules in [VolumeRules::LINUX, VolumeRules::WINDOWS] {
        let listed = |e: &Engine<MemStore>| -> Vec<(ProblemKind, String)> {
            e.observe()
                .expect("observable")
                .problems
                .into_iter()
                .map(|p| (p.kind, p.path))
                .collect()
        };
        let (mut w, mut e) = synced(144_352, rules, &[(&["keep.txt"], b"k")]);
        w.fs.mkdir_all(&[n]);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_eq!(listed(&e), vec![(ProblemKind::NameRefused, name.clone())]);
        // The disk refuses the engine the folder for a while.
        w.fs.denied.push(LocalPath::from_strs(&[n]));
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        w.fs.denied.clear();
        // The person makes a file in it; the folder is read again.
        w.fs.write(&[n, "n4.md"], b"c6");
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        w.clock.advance(3_600_000_000_000);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_eq!(
            listed(&e),
            vec![(ProblemKind::NameRefused, name.clone())],
            "{rules:?}: the folder alone, for its name; the file waits inside it"
        );
        let obs = e.observe().expect("observable");
        let v = guarantees::i10_problems_listed(&obs);
        assert!(v.is_empty(), "{rules:?}: I10: {v:#?}");
        let v = guarantees::i8_converged(&obs);
        assert!(v.is_empty(), "{rules:?}: I8: {v:#?}");
        assert_eq!(w.fs.read_file(&[n, "n4.md"]).as_deref(), Some(&b"c6"[..]));
    }
}
