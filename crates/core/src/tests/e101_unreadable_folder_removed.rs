//! E101 (found by E96's window cut at every call of the disk): a folder
//! the disk refused the read of, then removed by the person.
//!
//! The folder was noted as not read, to be read again when the folder
//! above is. Removed, its read found nothing and asked for the folder
//! above to be read, whose read asked for this one again: without end,
//! and nothing else synced on the device.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;

#[test]
fn e101_a_folder_listed_as_not_readable_and_then_removed_does_not_spin() {
    for (rules, denied) in [
        (VolumeRules::LINUX, false),
        (VolumeRules::LINUX, true),
        (VolumeRules::MACOS, false),
        (VolumeRules::WINDOWS, true),
    ] {
        let (mut w, mut e) = synced(
            101,
            rules,
            &[(&["d", "f.txt"], b"in the folder"), (&["keep.txt"], b"k")],
        );
        // The disk refuses the read of the folder: listed.
        if denied {
            w.fs.denied.push(LocalPath::from_strs(&["d"]));
        } else {
            w.fs.unlistable.push(LocalPath::from_strs(&["d"]));
        }
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
        settle(&mut w, &mut e);
        let listed = e.observe().expect("observable").problems;
        assert_eq!(listed.len(), 1, "{rules:?}, denied {denied}: {listed:#?}");
        // The person removes it, with what is in it.
        w.fs.denied.clear();
        w.fs.unlistable.clear();
        w.fs.remove(&["d", "f.txt"]);
        w.fs.remove(&["d"]);
        w.fs.write(&["new.txt"], b"made afterwards");
        e.notify(Event::FolderChanged(LocalPath::root()));
        let r = crate::testkit::run_to_idle(&mut e, &mut w, 3_000).expect("no store failure");
        assert!(
            matches!(r, crate::testkit::Settled::Idle { .. }),
            "{rules:?}, denied {denied}: {r:?}\n{:#?}",
            e.observe().expect("observable").problems
        );
        w.clock.advance(3_600_000_000_000);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        // The removal is the person's and reaches Hearth; nothing stays
        // listed; what they made afterwards went up.
        let listed = e.observe().expect("observable").problems;
        assert!(listed.is_empty(), "{rules:?}, denied {denied}: {listed:#?}");
        let on_hearth = w.remote.files();
        assert!(
            !on_hearth.keys().any(|k| k.starts_with("d/")),
            "{rules:?}, denied {denied}: {:?}",
            on_hearth.keys().collect::<Vec<_>>()
        );
        assert!(on_hearth.values().any(|b| b == b"made afterwards"));
        assert_converged(&w, &e);
    }
}
