//! E96 (the simulator's seed 133184): a folder to be made inside a folder
//! that the person has meanwhile replaced with a file, unseen.

use super::*;
use crate::engine::Event;

/// Hearth's folder `n4.jpg` is on the device. The person replaces it with
/// a file of that name and the watcher says nothing; then Hearth gets a
/// folder `n4.jpg/p4` (or a file there). The device must come to rest,
/// with the person's file kept.
#[test]
fn e96_a_folder_to_be_made_in_a_folder_replaced_by_a_file_does_not_spin() {
    for (rules, a_file) in [
        (VolumeRules::MACOS, false),
        (VolumeRules::LINUX, false),
        (VolumeRules::MACOS, true),
        (VolumeRules::LINUX, true),
    ] {
        let (mut w, mut e) = synced(133_184, rules, &[(&["keep.txt"], b"k")]);
        w.remote.client_mkdir(&["n4.jpg"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert!(w.fs.exists(&["n4.jpg"]));
        w.fs.remove(&["n4.jpg"]);
        w.fs.write(&["n4.jpg"], b"c6");
        if a_file {
            w.remote.client_write(&["n4.jpg", "p4.txt"], b"from Hearth");
        } else {
            w.remote.client_mkdir(&["n4.jpg", "p4"]);
        }
        e.notify(Event::RemoteHint);
        let from = w.remote.log.len();
        let calls = w.fs.calls.len();
        let r = crate::testkit::run_to_idle(&mut e, &mut w, 3_000).expect("no store failure");
        let ops: Vec<_> = {
            use crate::store::Store;
            e.store()
                .ops()
                .expect("readable")
                .iter()
                .map(|o| (o.node, o.kind, o.state, o.attempt))
                .collect()
        };
        let mut tail: Vec<&str> = w.fs.calls[calls..].iter().rev().take(24).copied().collect();
        tail.reverse();
        assert!(
            matches!(r, crate::testkit::Settled::Idle { .. }),
            "{rules:?}, a file {a_file}: {r:?}\nops {ops:?}\nasked {:?}\nthe disk's last calls {tail:?}\n{:#?}",
            &w.remote.log[from..],
            e.observe().expect("observable").problems
        );
        assert_nothing_lost(&w, &[b"c6"]);
    }
}

/// The third form (the simulator's seed 157172): Hearth moves a folder
/// (or a file) into a folder that the person has meanwhile replaced with
/// a file, unseen. The device must come to rest, with the person's file
/// kept and the moved item still on the device.
#[test]
fn e96_an_item_hearth_moved_into_a_folder_replaced_by_a_file_does_not_spin() {
    for (rules, a_file) in [
        (VolumeRules::MACOS, false),
        (VolumeRules::LINUX, false),
        (VolumeRules::WINDOWS, false),
        (VolumeRules::MACOS, true),
        (VolumeRules::LINUX, true),
        (VolumeRules::WINDOWS, true),
    ] {
        let (mut w, mut e) = synced(157_172, rules, &[(&["keep.txt"], b"k")]);
        w.remote.client_mkdir(&["team"]);
        w.remote.client_mkdir(&["team", "n2.md"]);
        if a_file {
            w.remote.client_write(&["n3"], b"moved by Hearth");
        } else {
            w.remote.client_mkdir(&["n3"]);
        }
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert!(w.fs.exists(&["team", "n2.md"]));
        w.fs.remove(&["team", "n2.md"]);
        w.fs.write(&["team", "n2.md"], b"c3");
        w.remote.client_move(&["n3"], &["team", "n2.md", "n6.jpg"]);
        e.notify(Event::RemoteHint);
        let from = w.remote.log.len();
        let calls = w.fs.calls.len();
        let r = crate::testkit::run_to_idle(&mut e, &mut w, 3_000).expect("no store failure");
        let mut tail: Vec<&str> = w.fs.calls[calls..].iter().rev().take(24).copied().collect();
        tail.reverse();
        assert!(
            matches!(r, crate::testkit::Settled::Idle { .. }),
            "{rules:?}, a file {a_file}: {r:?}\nasked {:?}\nthe disk's last calls {tail:?}\n{:#?}",
            &w.remote.log[from..],
            e.observe().expect("observable").problems
        );
        if a_file {
            assert_nothing_lost(&w, &[b"c3", b"moved by Hearth"]);
        } else {
            assert_nothing_lost(&w, &[b"c3"]);
        }
        // At rest for good, not between two tries: nothing is left to do.
        {
            use crate::store::Store;
            let ops = e.store().ops().expect("readable");
            assert!(ops.is_empty(), "{rules:?}, a file {a_file}: {ops:?}");
        }
    }
}
