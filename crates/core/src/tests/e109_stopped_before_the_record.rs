//! E109 (the simulator's seed 217366): the engine is stopped at a write to
//! its store while it puts Hearth's new version of a file in place, and
//! Hearth changes the file again before the next start. Stopped between
//! the removal of the replaced file and the record, the version the engine
//! itself had put there was taken for the person's edit: a conflict copy,
//! sent to Hearth and every device.

use super::*;
use crate::engine::Event;
use crate::store::Store;

/// Every write of the replace is failed once: each time the end is Hearth's
/// latest content, once, and no copy.
#[test]
fn e109_a_stop_before_the_record_of_a_replace_makes_no_conflict_copy() {
    let mut cuts = 0;
    for cut in 0..200 {
        let files: &[(&[&str], &[u8])] = &[(&["f.txt"], b"one"), (&["d", "k.txt"], b"k")];
        let (mut w, mut e) = synced(10_900, VolumeRules::LINUX, files);
        w.remote.client_write(&["f.txt"], b"two, longer");
        e.notify(Event::RemoteHint);
        e.store_mut().fail_writes_after(Some(cut));
        let stopped = (0..200).any(|_| e.step(&mut w.env()).is_err());
        if !stopped {
            break;
        }
        cuts += 1;
        let mut store = e.into_store();
        store.fail_writes_after(None);
        let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("valid");
        w.remote.client_write(&["f.txt"], b"three");
        settle(&mut w, &mut e);
        assert_empty(&conflict_copies(&w));
        assert_eq!(
            w.fs.read_file(&["f.txt"]).as_deref(),
            Some(&b"three"[..]),
            "cut {cut}"
        );
        assert_converged(&w, &e);
    }
    assert!(cuts > 5, "the replace was cut {cuts} times");
}
