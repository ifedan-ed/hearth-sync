//! Contract (q) (Hearth 30e598d8, branch policy-events): the home mount's
//! feed carries a `policy` item when the person's effective encryption
//! policy changes, and the device then sends again, once each, what it
//! holds refused `e2ee_required` (6.6 rule 10); nothing else retries those
//! items, no timer included.

use super::*;
use crate::engine::Event;
use crate::tree::ProblemKind;

/// The listings, as kind and path.
fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// How many folders the device asked Hearth to make.
fn mkdirs(w: &World) -> usize {
    w.remote.log.iter().filter(|l| *l == "make_folder").count()
}

/// A world where the policy holds and the person's new top folder `Plain`
/// (with a file and a folder inside) was refused and is listed once.
fn refused(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    settle(&mut w, &mut e);
    w.remote.set_e2ee_policy("required", true);
    w.fs.mkdir_all(&["Plain", "deep"]);
    w.fs.write(&["Plain", "a.txt"], b"a");
    w.fs.write(&["Plain", "deep", "b.txt"], b"b");
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::E2eeRequired, "Plain".to_owned())]
    );
    assert_eq!(mkdirs(&w), 1);
    (w, e)
}

/// The policy is lifted, the `policy` item arrives, and the folder syncs
/// with what it holds.
#[test]
fn q_the_policy_lifted_the_item_arrives_and_the_folder_syncs() {
    let (mut w, mut e) = refused(1801);
    w.remote.set_e2ee_policy("off", true);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
    assert_eq!(
        w.remote.read_path(&["Plain", "deep", "b.txt"]).as_deref(),
        Some(&b"b"[..])
    );
}

/// The item arrives but Hearth still refuses (another policy still covers
/// the person): one more request, listed again, and no more. An item that
/// says `required` brings no request at all (the rule lets it be skipped).
#[test]
fn q_the_item_arrives_but_the_policy_holds_one_retry_and_no_more() {
    let (mut w, mut e) = refused(1802);
    w.remote.set_e2ee_policy("default", true);
    w.remote.e2ee_required = true;
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(mkdirs(&w), 2, "{:?}", w.remote.log);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::E2eeRequired, "Plain".to_owned())]
    );
    for _ in 0..3 {
        e.notify(Event::RemoteHint);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
    }
    assert_eq!(mkdirs(&w), 2, "not repeated");
    w.remote.set_e2ee_policy("required", true);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(mkdirs(&w), 2, "an item saying `required` is skipped");
}

/// Without the item nothing ever retries: a server without
/// `policy-events` lifts the policy silently, the slow timer comes and
/// goes, and the folder stays listed (as before (q)) until it changes.
#[test]
fn q_no_retry_ever_happens_without_the_item() {
    let (mut w, mut e) = refused(1803);
    w.remote.set_e2ee_policy("off", false);
    let retry = i64::try_from(e.config().problem_retry_s).expect("small");
    for _ in 0..4 {
        w.clock.advance(retry * 1_000_000_000 + 1);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
    }
    assert_eq!(mkdirs(&w), 1);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::E2eeRequired, "Plain".to_owned())]
    );
    // Renamed at the top it is still what the policy covers: held. Moved
    // into a folder of the person's, it is not, and it goes.
    w.fs.rename(&["Plain"], &["Plain2"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_eq!(mkdirs(&w), 1);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::E2eeRequired, "Plain2".to_owned())]
    );
    w.fs.mkdir_all(&["inside"]);
    w.fs.rename(&["Plain2"], &["inside", "Plain2"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// A power cut after the feed page with the item was committed, before it
/// was flushed: the cut takes the page and its retry together, the page is
/// read again, and the folder syncs (I11). Played at every step after the
/// item, one cut each.
#[test]
fn q_the_policy_item_is_retried_across_a_power_cut() {
    for cut_after in 1u64..12 {
        let (mut w, e) = refused(1810 + cut_after);
        w.remote.set_e2ee_policy("off", true);
        let mut e = e;
        e.notify(Event::RemoteHint);
        for _ in 0..cut_after {
            if e.step(&mut w.env()).expect("ok") != crate::engine::StepOutcome::Worked {
                break;
            }
        }
        let mut store = e.into_store();
        store.lose_unsynced(0);
        w.fs.power_cut();
        let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
    }
}

/// A listing of the home mount passes over any `policy` item before its
/// cursor (it expired, `retention`), so it brings the same single retry.
#[test]
fn q_a_listing_of_the_home_mount_brings_the_same_retry() {
    let (mut w, mut e) = refused(1804);
    w.remote.set_e2ee_policy("off", true);
    w.remote.client_write(&["other.txt"], b"other");
    w.remote.expire_markers();
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    // One retry of `Plain`, which is made, and then its folder `deep`.
    assert_eq!(mkdirs(&w), 3, "{:?}", w.remote.log);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// A restart is no retry either: the store keeps the listing, and nothing
/// sends the folder again until the item comes.
#[test]
fn q_a_restart_brings_no_retry() {
    let (mut w, e) = refused(1805);
    w.remote.set_e2ee_policy("off", false);
    let store = e.into_store();
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(mkdirs(&w), 1, "{:?}", w.remote.log);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::E2eeRequired, "Plain".to_owned())]
    );
}

/// A `policy` item in another mount's feed (a share on the same storage
/// never carries one, contract (q)) is no news of the person's policy: it
/// brings no retry, and nothing else of the share's feed is lost.
#[test]
fn q_a_policy_item_in_another_mounts_feed_brings_no_retry() {
    let (mut w, mut e) = refused(1806);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.client_write(&["Team", "a.txt"], b"a by ada");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.remote.set_e2ee_policy("off", false);
    w.remote.misplaced_policy("share:1", "off");
    w.remote.client_write(&["Team", "b.txt"], b"b by ada");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(mkdirs(&w), 1, "{:?}", w.remote.log);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::E2eeRequired, "Plain".to_owned())]
    );
    assert_eq!(
        w.fs.read_file(&["Team", "b.txt"]).as_deref(),
        Some(&b"b by ada"[..])
    );
}
