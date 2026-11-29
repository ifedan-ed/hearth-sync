//! Contract (p) (Hearth 4a7f1208): under an organisation's "required"
//! encryption policy Hearth refuses a plain folder made directly in the
//! person's home root with 403 `e2ee_required`. The engine keeps the local
//! folder, lists it with Hearth's reason (I10), sends nothing again until
//! something changes, and holds nothing else back.
//!
//! The test kit's Hearth refuses so while `FakeRemote::e2ee_required` is
//! set.

use super::*;
use crate::engine::Event;
use crate::tree::ProblemKind;

/// How many requests of a name Hearth received.
fn sent(w: &World, name: &str) -> usize {
    w.remote.log.iter().filter(|l| *l == name).count()
}

/// A plain top folder refused for the policy is listed with Hearth's
/// reason and not sent again; a folder inside another folder, a top file
/// and a file in a synced folder go up; the local folder is kept as it is.
/// Once the policy is lifted, a rename of the folder brings the try that
/// makes it.
#[test]
fn p_a_top_folder_refused_e2ee_required_is_listed_and_blocks_nothing() {
    let (mut w, mut e) = synced(1601, VolumeRules::LINUX, &[(&["a", "old.txt"], b"old")]);
    w.remote.e2ee_required = true;
    w.fs.mkdir_all(&["Plain"]);
    w.fs.write(&["Plain", "secret.txt"], b"secret");
    w.fs.mkdir_all(&["Plain", "deep"]);
    w.fs.write(&["Plain", "deep", "inner.txt"], b"deep inside");
    w.fs.mkdir_all(&["a", "sub"]);
    w.fs.write(&["a", "sub", "inner.txt"], b"inner");
    w.fs.write(&["top.txt"], b"top");
    w.fs.write(&["a", "new.txt"], b"new");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let problems = e.observe().expect("observable").problems;
    let listed: Vec<_> = problems.iter().map(|p| (p.kind, p.path.clone())).collect();
    // Listed once, as the folder: what it holds is held by that listing
    // (the lead's ruling, as R6 and 3.14), never listed item by item.
    assert_eq!(
        listed,
        vec![(ProblemKind::Refused, "Plain".to_owned())],
        "{problems:#?}"
    );
    // Hearth's own words, as the person reads them (not a code).
    assert_eq!(
        problems[0].reason,
        "Your organisation requires new folders here to be end-to-end encrypted"
    );
    for (path, body) in [
        (&["top.txt"][..], &b"top"[..]),
        (&["a", "new.txt"][..], &b"new"[..]),
        (&["a", "sub", "inner.txt"][..], &b"inner"[..]),
    ] {
        assert_eq!(w.remote.read_path(path).as_deref(), Some(body), "{path:?}");
    }
    assert!(w.remote.id_at(&["Plain"]).is_none());
    assert_eq!(
        w.fs.read_file(&["Plain", "secret.txt"]).as_deref(),
        Some(&b"secret"[..]),
        "the local folder is kept"
    );
    let made = sent(&w, "make_folder");
    // Nothing is sent again while nothing changes.
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(sent(&w, "make_folder"), made, "{:?}", w.remote.log);
    // The policy lifted, and the person renames the folder: it is tried
    // again and made, with what it holds. (Nothing tells a device that the
    // policy changed; the slow timer does not try a `refused` item again,
    // R25. A question for the owner: docs/progress.md.)
    w.remote.e2ee_required = false;
    w.fs.rename(&["Plain"], &["Plain2"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_empty(&e.observe().expect("observable").problems);
    assert_converged(&w, &e);
}
