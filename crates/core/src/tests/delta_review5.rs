//! Regressions for the independent delta review of 2026-12-01
//! (docs/reviews/2026-12-01-core-delta.md, review-core5). The reviewer's
//! scenes are kept as they were run, renamed; the author's own follow
//! them. Each names the finding it answers:
//!
//! - H1: a listing by path follows the deepest folder a read finds moved,
//!   and a folder read drops listings below a name its folder no longer
//!   holds, so nothing stays listed where nothing is.
//! - H2: each hold a resync drops (G1), the slow period with the clock
//!   set back (G9), Q1's marker line until the share's root is synced
//!   (G11) and E52's hold on a node that holds another entry now.
//! - H3: R44 widened, an edit inside the folder Hearth moved onto the
//!   kept name, and the power cut at each step of it.
//! - H5: a circle whose operation E52's hold dropped is planned again,
//!   every member of it, and settles.
//! - The lead's ruling on NTFS: a folder holding a file in use is never
//!   forced; its move waits and is tried again.
//! - MR16 on a case and normalisation sensitive volume, and the exact
//!   place of a base (3c8c547) under a folder made again.

use super::delta_review::{at_each_offset, in_flight, small_steps};
use super::*;
use crate::engine::{Event, StepOutcome};
use crate::names::LocalPath;
use crate::store::Store;
use crate::tree::ProblemKind;

fn listings(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("ok")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

fn kinds(e: &Engine<MemStore>) -> Vec<ProblemKind> {
    e.observe()
        .expect("ok")
        .problems
        .iter()
        .map(|p| p.kind)
        .collect()
}

/// S1 (G12): the person moves a folder and, in the same moment, a folder
/// inside it out to the root. Both moves are found by one read of the
/// root. The listing by path inside the inner folder must end at the inner
/// folder's new place only.
#[test]
fn review5_g12_two_moves_found_in_one_read() {
    let (mut w, mut e) = synced(
        9501,
        VolumeRules::LINUX,
        &[(&["d", "c", "a.txt"], b"a"), (&["d", "b.txt"], b"b")],
    );
    w.fs.symlink(&["d", "c", "link"], "a.txt");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d", "c"])));
    settle(&mut w, &mut e);
    assert_eq!(
        listings(&e),
        vec![(ProblemKind::Symlink, "d/c/link".into())]
    );
    w.fs.rename(&["d"], &["e"]);
    w.fs.rename(&["e", "c"], &["c"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_eq!(listings(&e), vec![(ProblemKind::Symlink, "c/link".into())]);
    assert_converged(&w, &e);
}

/// S1b: the same, the inner folder moved first into a sibling folder, with
/// the hint on the root alone. The host broke its side of the hint (the
/// folder `x` changed and was not told: scan.rs, "What a hint's sender may
/// rely on"), so `x/c` is not read before the full rescan. What the
/// review found is the stale listing: `e/c/link`, below a name `e` no
/// longer holds, stayed listed for good. It goes at the read of `e`; the
/// full rescan finds `x/c` and lists the link there.
#[test]
fn review5_g12_inner_moved_to_a_sibling_and_outer_renamed() {
    let (mut w, mut e) = synced(
        9502,
        VolumeRules::LINUX,
        &[(&["d", "c", "a.txt"], b"a"), (&["x", "b.txt"], b"b")],
    );
    w.fs.symlink(&["d", "c", "link"], "a.txt");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d", "c"])));
    settle(&mut w, &mut e);
    w.fs.rename(&["d", "c"], &["x", "c"]);
    w.fs.rename(&["d"], &["e"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert!(
        listings(&e).iter().all(|(_, p)| !p.starts_with("e/")),
        "listed where nothing is: {:?}",
        listings(&e)
    );
    let secs = i64::try_from(e.config().rescan_interval_s).expect("small");
    w.clock.advance(secs * 1_000_000_000 + 1);
    settle(&mut w, &mut e);
    assert_eq!(
        listings(&e),
        vec![(ProblemKind::Symlink, "x/c/link".into())]
    );
    assert_converged(&w, &e);
}

/// The kept folder `build/` and Hearth moving `src` onto its name, as the
/// author's R44 test; `edit` is applied to the device before the engine
/// sees the move.
fn r44_with(
    seed: u64,
    files: &[(&[&str], &[u8])],
    edit: impl Fn(&mut World),
) -> (World, Engine<MemStore>) {
    let mut all: Vec<(&[&str], &[u8])> = vec![(&["build", "old.txt"], b"o")];
    all.extend_from_slice(files);
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &all);
    w.fs.write(&["build", "Thumbs.db"], b"thumbs");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["build"])));
    settle(&mut w, &mut e);
    w.remote.client_delete(&["build"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(kinds(&e), vec![ProblemKind::KeptForIgnored]);
    w.remote.client_move(&["src"], &["build"]);
    edit(&mut w);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    (w, e)
}

/// S2 (R44 widened): the person edits a file inside a subfolder of the
/// folder Hearth moves onto the kept name. `leave_old_place` counts every
/// folder child as unchanged. The edit must not be lost, and the run must
/// converge.
#[test]
fn review5_r44_an_edit_inside_a_subfolder_of_the_moved_folder() {
    let (mut w, mut e) = r44_with(
        9510,
        &[(&["src", "sub", "f.txt"], b"f"), (&["src", "a.txt"], b"a")],
        |w| {
            w.fs.write(&["src", "sub", "f.txt"], b"f edited on the device");
        },
    );
    settle(&mut w, &mut e);
    assert_nothing_lost(&w, &[b"f edited on the device", b"a", b"thumbs"]);
    let mut local = w.fs.user_files();
    local.remove("build/Thumbs.db");
    assert_eq!(local, w.remote.files(), "disk and Hearth: {:?}", kinds(&e));
    assert!(kinds(&e).is_empty(), "{:?}", listings(&e));
}

/// S3: the person edits a direct child of the moved folder (the "changed
/// item keeps its node and follows by a move" branch) and adds a new file
/// there.
#[test]
fn review5_r44_an_edit_and_a_new_file_in_the_moved_folder() {
    let (mut w, mut e) = r44_with(9511, &[(&["src", "a.txt"], b"a")], |w| {
        w.fs.write(&["src", "a.txt"], b"a edited");
        w.fs.write(&["src", "new.txt"], b"new");
    });
    settle(&mut w, &mut e);
    assert_nothing_lost(&w, &[b"a edited", b"new", b"thumbs"]);
    let mut local = w.fs.user_files();
    local.remove("build/Thumbs.db");
    assert_eq!(
        local,
        w.remote.files(),
        "disk and Hearth: {:?}",
        listings(&e)
    );
    assert!(kinds(&e).is_empty(), "{:?}", listings(&e));
}

/// S4: S2 and S3 with a power cut (disk and store) after each step k of
/// the sync that follows: nothing saved is lost, and it converges.
#[test]
fn review5_r44_power_cut_at_each_step() {
    for k in 1..60 {
        let (mut w, mut e) = r44_with(
            9600 + k,
            &[(&["src", "sub", "f.txt"], b"f"), (&["src", "a.txt"], b"a")],
            |w| {
                w.fs.write(&["src", "sub", "f.txt"], b"f edited");
                w.fs.write(&["src", "a.txt"], b"a edited");
                w.fs.write(&["src", "new.txt"], b"new");
            },
        );
        let mut done = false;
        for _ in 0..k {
            if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                done = true;
                break;
            }
        }
        if done {
            break;
        }
        let mut store = e.into_store();
        store.lose_unsynced(0);
        w.fs.power_cut();
        e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
        settle(&mut w, &mut e);
        assert_nothing_lost(&w, &[b"f edited", b"a edited", b"new", b"thumbs"]);
        let mut local = w.fs.user_files();
        local.remove("build/Thumbs.db");
        assert_eq!(local, w.remote.files(), "k={k}: {:?}", listings(&e));
        let c = check_consistency(e.store()).expect("ok");
        assert!(c.is_empty(), "k={k} I11: {c:?}");
    }
}

/// S5 (MR16) on a Linux volume: an NFD name too long in NFC is listed
/// `too_long`, never `not_nfc`, and nothing is sent.
#[test]
fn review5_mr16_on_linux() {
    let (mut w, mut e) = synced(9520, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    let nfd = "e\u{301}".repeat(128);
    w.fs.write(&[&nfd], b"long");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    let problems = e.observe().expect("observable").problems;
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(problems[0].reason.contains("too_long"), "{problems:#?}");
    // And one that fits in NFC goes up under its NFC name.
    let nfd = "e\u{301}".repeat(100);
    w.fs.write(&[&nfd], b"fits");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    let nfc = "\u{e9}".repeat(100);
    assert_eq!(w.remote.read_path(&[&nfc]).as_deref(), Some(&b"fits"[..]));
}

/// S6 (3c8c547, the exact base place): the person removes the synced
/// folder `d` and makes a new `d` with a large new file. The old folder's
/// delete on Hearth is refused 423 `locked`, so its node holds `d` by its
/// base alone and waits for R46's slow retry. The new `d/u.bin` uploads in
/// chunks, read from `d/u.bin`, under the old base's place: the engine
/// lets the reads go ahead of the retry's batches (the new `d` is another
/// node), and the narrowed witness allows it. At each offset the period
/// ends; then a power cut after `j` more steps. Nothing saved is lost and
/// it converges.
#[test]
fn review5_exact_base_place_under_a_folder_made_again() {
    let mut hits = 0;
    for j in [0usize, 1, 2, 3, 5, 8] {
        hits += at_each_offset(
            9700 + j as u64 * 100,
            16,
            crate::tree::OpKind::UploadNew,
            |w, e| {
                w.remote.client_write(&["d", "n.bin"], b"n");
                e.notify(Event::RemoteHint);
                settle(w, e);
                w.fs.remove(&["d", "n.bin"]);
                w.fs.remove(&["d", "keep.txt"]);
                w.fs.remove(&["d"]);
                e.notify(Event::FolderChanged(LocalPath::root()));
                w.remote
                    .faults
                    .push_back(crate::testkit::Fault::RefuseRequest(
                        "delete_folder".into(),
                        423,
                        "locked".into(),
                    ));
                w.remote
                    .faults
                    .push_back(crate::testkit::Fault::RefuseRequest(
                        "delete_file".into(),
                        423,
                        "locked".into(),
                    ));
                let from = w.remote.log.len();
                let mut steps = 0;
                while !w.remote.log[from..]
                    .iter()
                    .any(|r| r == "delete_folder" || r == "delete_file")
                {
                    steps += 1;
                    assert!(steps < 500, "no delete sent: {:?}", &w.remote.log[from..]);
                    if step_or_wake(w, e) != StepOutcome::Worked {
                        e.wait_remote(&mut w.env(), 0).expect("ok");
                    }
                }
                w.fs.mkdir_all(&["d"]);
                w.fs.write(&["d", "u.bin"], &[b'p'; 16 << 10]);
                e.notify(Event::FolderChanged(LocalPath::root()));
                e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
            },
            |w, e| {
                let period = i64::try_from(e.config().problem_retry_s).expect("small");
                w.clock.advance(period * 1_000_000_000 + 1);
                let _ = j;
            },
        );
    }
    assert!(hits > 0);
}

/// S6b: S6 with a power cut (disk and store) `j` steps after the period
/// ends at offset `k` of the upload; nothing saved is lost, it converges.
#[test]
fn review5_exact_base_place_power_cut() {
    let mut hits = 0;
    for k in 0..12u64 {
        for j in [0usize, 1, 2, 4, 7] {
            let (mut w, mut e) = small_steps(9800 + k * 10 + j as u64);
            w.remote.client_write(&["d", "n.bin"], b"n");
            e.notify(Event::RemoteHint);
            settle(&mut w, &mut e);
            w.fs.remove(&["d", "n.bin"]);
            w.fs.remove(&["d", "keep.txt"]);
            w.fs.remove(&["d"]);
            e.notify(Event::FolderChanged(LocalPath::root()));
            for c in ["delete_folder", "delete_file"] {
                w.remote
                    .faults
                    .push_back(crate::testkit::Fault::RefuseRequest(
                        c.into(),
                        423,
                        "locked".into(),
                    ));
            }
            let from = w.remote.log.len();
            let mut steps = 0;
            while !w.remote.log[from..]
                .iter()
                .any(|r| r == "delete_folder" || r == "delete_file")
            {
                steps += 1;
                assert!(steps < 500, "no delete sent");
                if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                    e.wait_remote(&mut w.env(), 0).expect("ok");
                }
            }
            w.fs.mkdir_all(&["d"]);
            let body = vec![b'p'; 16 << 10];
            w.fs.write(&["d", "u.bin"], &body);
            e.notify(Event::FolderChanged(LocalPath::root()));
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
            let mut offset = 0;
            let mut steps = 0;
            let mut reached = false;
            loop {
                steps += 1;
                if steps > 2000 {
                    break;
                }
                if in_flight(&e, crate::tree::OpKind::UploadNew) {
                    if offset == k {
                        reached = true;
                        break;
                    }
                    offset += 1;
                } else if offset > 0 {
                    break;
                }
                if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                    e.wait_remote(&mut w.env(), 0).expect("ok");
                }
            }
            if !reached {
                continue;
            }
            hits += 1;
            let period = i64::try_from(e.config().problem_retry_s).expect("small");
            w.clock.advance(period * 1_000_000_000 + 1);
            for _ in 0..j {
                if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                    e.wait_remote(&mut w.env(), 0).expect("ok");
                }
            }
            let mut store = e.into_store();
            store.lose_unsynced(0);
            w.fs.power_cut();
            e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
            settle(&mut w, &mut e);
            w.clock.advance(3_600_000_000_000);
            settle(&mut w, &mut e);
            assert_nothing_lost(&w, &[&body, b"n", b"k"]);
            let c = check_consistency(e.store()).expect("ok");
            assert!(c.is_empty(), "k={k} j={j} I11: {c:?}");
            assert_eq!(
                w.fs.read_file(&["d", "u.bin"]).as_deref(),
                Some(&body[..]),
                "k={k} j={j}"
            );
        }
    }
    assert!(hits > 0);
}

/// S1c: S1, then the full rescan's period passes: is the stale listing
/// ever cleared?
#[test]
fn review5_g12_two_moves_then_a_full_rescan() {
    let (mut w, mut e) = synced(
        9503,
        VolumeRules::LINUX,
        &[(&["d", "c", "a.txt"], b"a"), (&["d", "b.txt"], b"b")],
    );
    w.fs.symlink(&["d", "c", "link"], "a.txt");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d", "c"])));
    settle(&mut w, &mut e);
    w.fs.rename(&["d"], &["e"]);
    w.fs.rename(&["e", "c"], &["c"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["e"])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["c"])));
    settle(&mut w, &mut e);
    let first = listings(&e);
    let secs = i64::try_from(e.config().rescan_interval_s).expect("small");
    w.clock.advance(secs * 1_000_000_000 + 1);
    settle(&mut w, &mut e);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_eq!(
        listings(&e),
        vec![(ProblemKind::Symlink, "c/link".into())],
        "first: {first:?}"
    );
}

/// S1d: S1b with the watcher's hints for every folder touched.
#[test]
fn review5_g12_inner_to_sibling_with_hints() {
    let (mut w, mut e) = synced(
        9504,
        VolumeRules::LINUX,
        &[(&["d", "c", "a.txt"], b"a"), (&["x", "b.txt"], b"b")],
    );
    w.fs.symlink(&["d", "c", "link"], "a.txt");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d", "c"])));
    settle(&mut w, &mut e);
    w.fs.rename(&["d", "c"], &["x", "c"]);
    w.fs.rename(&["d"], &["e"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["x"])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["e"])));
    settle(&mut w, &mut e);
    assert_eq!(
        listings(&e),
        vec![(ProblemKind::Symlink, "x/c/link".into())]
    );
}

/// H1, the read itself: one read finds `d` moved to `e` and `d/c` moved
/// out to `c`. Right after that read, before `e` or `c` is read, the link
/// is listed once, at `c/link`: the deepest moved folder's move is the
/// listing's. Before, each move was applied on its own and the outer one
/// left a copy at `e/c/link`.
#[test]
fn review5_h1_one_read_moves_a_listing_with_the_deepest_folder() {
    let (mut w, mut e) = synced(
        9505,
        VolumeRules::LINUX,
        &[(&["d", "c", "a.txt"], b"a"), (&["d", "b.txt"], b"b")],
    );
    w.fs.symlink(&["d", "c", "link"], "a.txt");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d", "c"])));
    settle(&mut w, &mut e);
    w.fs.rename(&["d"], &["e"]);
    w.fs.rename(&["e", "c"], &["c"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    assert_eq!(step_or_wake(&mut w, &mut e), StepOutcome::Worked);
    assert_eq!(listings(&e), vec![(ProblemKind::Symlink, "c/link".into())]);
    settle(&mut w, &mut e);
    assert_eq!(listings(&e), vec![(ProblemKind::Symlink, "c/link".into())]);
    assert_converged(&w, &e);
}

/// H1, the root of it: whatever leaves a listing behind, a folder read
/// drops what is listed below a name it no longer holds as a folder. The
/// person removes a folder holding a link two levels down: once the read
/// of the root has found it gone, nothing is listed inside it. Before,
/// `d/c/link` stayed listed for good (no read of `d/c` could happen).
#[test]
fn review5_h1_a_listing_inside_a_removed_folder_goes() {
    let (mut w, mut e) = synced(
        9506,
        VolumeRules::LINUX,
        &[(&["d", "c", "a.txt"], b"a"), (&["b.txt"], b"b")],
    );
    w.fs.symlink(&["d", "c", "link"], "a.txt");
    w.fs.symlink(&["d", "link"], "c");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d", "c"])));
    settle(&mut w, &mut e);
    assert_eq!(listings(&e).len(), 2, "{:?}", listings(&e));
    w.fs.remove(&["d", "c", "link"]);
    w.fs.remove(&["d", "c", "a.txt"]);
    w.fs.remove(&["d", "c"]);
    w.fs.remove(&["d", "link"]);
    w.fs.remove(&["d"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_eq!(listings(&e), Vec::new());
    assert_converged(&w, &e);
}

/// Whether the journal holds a planned operation of this kind.
fn planned(e: &Engine<MemStore>, kind: crate::tree::OpKind) -> bool {
    e.store()
        .ops()
        .expect("ok")
        .iter()
        .any(|o| o.kind == kind && o.state == crate::tree::OpState::Planned)
}

/// H5: a hold of E23 read back at a start names no request, so it holds
/// any operation of its node, a circle's among them. Here the person
/// edits `a.txt`, its replace is refused 412, and the engine stops; then
/// the person swaps the names `a.txt` and `b.txt`, and the web moves
/// Hearth's `a.txt` to `c.txt` after the swap was planned. The read before
/// the circle goes out finds the entry moved and drops the operation:
/// every member of the circle is planned again, and the run settles, `b`
/// going to the name `a.txt` that is free on Hearth now (I7). Before, only
/// the operation's own node was planned again, and `b.txt` stayed where
/// it was on Hearth for good.
#[test]
fn review5_h5_a_circle_dropped_by_a_hold_is_planned_again_whole() {
    let mut dropped = 0;
    for seed in 9530..9540 {
        let (mut w, mut e) = synced(
            seed,
            VolumeRules::LINUX,
            &[(&["a.txt"], b"a"), (&["b.txt"], b"b")],
        );
        w.fs.write(&["a.txt"], b"a edited here");
        e.notify(Event::FolderChanged(LocalPath::root()));
        w.remote
            .faults
            .push_back(crate::testkit::Fault::RefuseRequest(
                "replace_content".into(),
                412,
                "precondition".into(),
            ));
        let from = w.remote.log.len();
        super::delta_review::step_until_sent(&mut w, &mut e, from, "replace_content", 1);
        let mut e = super::delta_review::restart(e);
        w.fs.rename(&["a.txt"], &["t"]);
        w.fs.rename(&["b.txt"], &["a.txt"]);
        w.fs.rename(&["t"], &["b.txt"]);
        e.notify(Event::FolderChanged(LocalPath::root()));
        let mut steps = 0;
        while !planned(&e, crate::tree::OpKind::SwapRemote) {
            steps += 1;
            if steps > 200 || step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                break;
            }
        }
        if !planned(&e, crate::tree::OpKind::SwapRemote) {
            continue;
        }
        dropped += 1;
        w.remote.client_move(&["a.txt"], &["c.txt"]);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_nothing_lost(&w, &[b"a edited here", b"b"]);
    }
    assert!(dropped > 0, "no circle was planned");
}

/// H2 (mutant R-G9b): G9's start rule with the clock set back. A replace
/// refused 423 is listed with the time of its refusal; the clock is then
/// set back a day and the engine started. A listing written later than now
/// is due (`slow_retries_due`, as `mind_the_clock` says): the item is
/// tried once within the first slow period after the start, not a day and
/// a period later, counted from a time the clock has not reached.
#[test]
fn review5_h2_g9_a_listing_from_the_future_is_due_at_a_start() {
    use crate::env::Clock;
    let (mut w, e) = delta_review::edit_refused(9550, 423, "locked");
    let period = i64::try_from(e.config().problem_retry_s).expect("small") * 1_000_000_000;
    let day = 86_400 * 1_000_000_000;
    w.clock.set(w.clock.now_ns() - day);
    let started = w.clock.now_ns();
    let mut e = delta_review::restart(e);
    let from = w.remote.log.len();
    delta_review::step_until_sent(&mut w, &mut e, from, "replace_content", 1);
    let at = w.clock.now_ns();
    assert!(
        at <= started + period,
        "tried {}s after the start",
        (at - started) / 1_000_000_000
    );
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.log[from..]
            .iter()
            .filter(|r| *r == "replace_content")
            .count(),
        1
    );
    assert_converged(&w, &e);
}

/// H2 (the scene the review asked for R-E52a): E52's hold read back at a
/// start, and the entry made again. The replace of `a.txt` is refused 412
/// and the engine stopped; on the web `a.txt` is deleted and a new `a.txt`
/// made. The feed brings both. The old id is never read (it is gone, and
/// its 404 would be taken for this node's request), and the mount is not
/// listed again; the edit meets the new file as the rows say. The new
/// entry takes a node of its own, so this scene, like every other found,
/// cannot tell R-E52a from the code: the reason is at the branch
/// (`read_before_repeating`).
#[test]
fn review5_h2_e52_a_hold_whose_node_holds_another_entry_now() {
    let (mut w, e) = delta_review::edit_refused(9551, 412, "precondition");
    let old = w.remote.id_at(&["a.txt"]).expect("on Hearth");
    let mut e = delta_review::restart(e);
    w.remote.client_delete(&["a.txt"]);
    w.remote
        .client_write(&["a.txt"], b"a made again on the web");
    assert_ne!(w.remote.id_at(&["a.txt"]), Some(old));
    e.notify(Event::RemoteHint);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    let sent = |name: &str| w.remote.log[from..].iter().filter(|r| *r == name).count();
    assert_eq!(sent("entry"), 0, "{:?}", &w.remote.log[from..]);
    assert_eq!(sent("tree"), 0, "{:?}", &w.remote.log[from..]);
    assert_empty(&w.remote.repeated);
    assert_nothing_lost(&w, &[b"a edited here", b"a made again on the web"]);
    assert_converged(&w, &e);
}

/// H2 (the scene the review asked for R-G11a): after a lost database the
/// share's folder is found empty, so the root takes it (it holds nothing
/// the person made); in the moment between that and the root's base, the
/// person puts a folder of the share's own files in its place. It is the
/// root's folder by its name (rule 2 of the scan), its files meet the
/// share's as creations do: nothing is listed and nothing is uploaded
/// into the share. This is why R-G11a cannot be told apart (the reason is
/// at `settle_lost_database_mounts`).
#[test]
fn review5_h2_g11_the_marker_line_waits_for_the_roots_base() {
    let mut met = 0;
    for seed in 9560..9570 {
        let (mut w, mut e) = delta_review::share_then_lost_database(
            seed,
            VolumeRules::LINUX,
            World::config(VolumeRules::LINUX),
            |w| {
                w.fs.remove(&["Team", "d", "b.txt"]);
                w.fs.remove(&["Team", "d"]);
                w.fs.remove(&["Team", "a.txt"]);
            },
        );
        let root_between = |e: &Engine<MemStore>| {
            e.observe().expect("ok").nodes.iter().any(|n| {
                n.local_path.as_ref() == Some(&LocalPath::from_strs(&["Team"]))
                    && n.remote.is_some()
                    && n.synced.is_none()
            })
        };
        let mut steps = 0;
        while !root_between(&e) {
            steps += 1;
            if steps > 300 || step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                break;
            }
        }
        if !root_between(&e) {
            continue;
        }
        met += 1;
        w.fs.remove(&["Team"]);
        w.fs.write(&["Team", "a.txt"], b"a by ada");
        w.fs.write(&["Team", "d", "b.txt"], b"b by ada");
        e.notify(Event::FolderChanged(LocalPath::root()));
        let from = w.remote.log.len();
        settle(&mut w, &mut e);
        let sent: Vec<&String> = w.remote.log[from..]
            .iter()
            .filter(|r| ["create_file", "upload_start", "make_folder"].contains(&r.as_str()))
            .collect();
        assert_empty(&sent);
        assert_eq!(listings(&e), Vec::new(), "seed {seed}");
        assert_converged(&w, &e);
    }
    assert!(met > 0, "the root never stood without its base");
}

/// Steps until Hearth's log holds `name` once more since `from`.
fn until_sent(w: &mut World, e: &mut Engine<MemStore>, name: &str) {
    let from = w.remote.log.len();
    delta_review::step_until_sent(w, e, from, name, 1);
}

/// Steps with the clock standing until the engine is idle, and returns
/// its next timer.
fn next_wake(w: &mut World, e: &mut Engine<MemStore>) -> Option<i64> {
    for _ in 0..BOUND {
        match e.step(&mut w.env()).expect("no store failure") {
            StepOutcome::Worked => {}
            StepOutcome::Idle { wake_at } => return wake_at,
            other @ StepOutcome::Paused(_) => panic!("not idle: {other:?}"),
        }
    }
    panic!("never idle")
}

/// H2 (mutant R-G1a), a hold on a node: a lock's end. A replace refused
/// 423 with the lock's `until` a minute ahead leaves a try due then
/// (R46). Hearth is then restored: the resync drops what was held of its
/// past, the lock's end among them, so once settled the engine's next
/// timer is not that minute (before G1, the node was planned again at a
/// lock of a past Hearth no longer has).
#[test]
fn review5_h2_g1_a_locks_end_goes_with_the_resync() {
    use crate::env::Clock;
    let (mut w, mut e) = synced(9570, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    w.fs.write(&["a.txt"], b"a edited here");
    e.notify(Event::FolderChanged(LocalPath::root()));
    let until_us = w.clock.now_ns() / 1_000 + 60_000_000;
    let details = crate::remote::Details {
        lock: Some(crate::remote::Lock {
            kind: "office".into(),
            by: "ada".into(),
            until_us: Some(until_us),
        }),
        ..crate::remote::Details::default()
    };
    w.remote.faults.push_back(crate::testkit::Fault::RefuseWith(
        "replace_content".into(),
        423,
        "locked".into(),
        Box::new(details),
    ));
    until_sent(&mut w, &mut e, "replace_content");
    assert_eq!(
        next_wake(&mut w, &mut e),
        Some(until_us * 1_000),
        "the lock's end is due"
    );
    w.remote.new_epoch("restored");
    e.notify(Event::RemoteHint);
    let wake = next_wake(&mut w, &mut e);
    assert!(
        w.clock.now_ns() < until_us * 1_000,
        "the minute is not over"
    );
    assert_ne!(wake, Some(until_us * 1_000));
    settle(&mut w, &mut e);
    assert_nothing_lost(&w, &[b"a edited here", b"a"]);
    assert_converged(&w, &e);
}

/// H2 (mutant R-G1a), a hold on a node: the count of failed hashes. The
/// upload of a new file fails its hash check on Hearth twice (the bytes
/// damaged on the way), one short of the listing. Hearth is then restored;
/// the resync drops the count with the rest of Hearth's past, so one more
/// damaged upload is a first failure, tried again after the transfer
/// backoff, and the file goes up, never listed. Kept, it made a third in
/// a row and listed the file until the slow timer.
#[test]
fn review5_h2_g1_a_count_of_failed_hashes_goes_with_the_resync() {
    let (mut w, mut e) = synced(9571, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    w.fs.write(&["n.txt"], b"new on the device");
    w.remote.corrupt_writes = 2;
    e.notify(Event::FolderChanged(LocalPath::root()));
    until_sent(&mut w, &mut e, "create_file");
    until_sent(&mut w, &mut e, "create_file");
    assert_eq!(w.remote.corrupt_writes, 0, "both uploads were damaged");
    w.remote.new_epoch("restored");
    w.remote.corrupt_writes = 1;
    e.notify(Event::RemoteHint);
    let mut steps = 0;
    while w.remote.read_path(&["n.txt"]).is_none() {
        steps += 1;
        assert!(steps < BOUND, "never went up");
        if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
        assert!(
            !kinds(&e).contains(&ProblemKind::HashMismatch),
            "listed for a count of a past Hearth no longer has"
        );
    }
    settle(&mut w, &mut e);
    assert_eq!(listings(&e), Vec::new());
    assert_eq!(
        w.remote.read_path(&["n.txt"]).as_deref(),
        Some(&b"new on the device"[..])
    );
    assert_converged(&w, &e);
}

/// H2 (mutant R-G1b), a hold on an operation: why an upload whose session
/// is aborting was given up. The finish of a chunked upload is refused 503
/// (`scan_unavailable`), so the session is aborted and the file was to be
/// listed once the abort is answered (R26, R46). The abort's first try
/// fails; Hearth is restored meanwhile. The resync drops that reason with
/// Hearth's past: once the abort is answered the file is planned again and
/// goes up, before any slow period. Kept, it was listed for a refusal of a
/// past Hearth no longer has, and waited for the slow timer.
#[test]
fn review5_h2_g1_the_reason_after_an_abort_goes_with_the_resync() {
    use crate::env::Clock;
    let (mut w, mut e) = delta_review::small_steps(9572);
    let body = vec![b'u'; 4 << 10];
    w.fs.write(&["d", "u.bin"], &body);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    w.remote
        .faults
        .push_back(crate::testkit::Fault::RefuseRequest(
            "upload_finish".into(),
            503,
            "scan_unavailable".into(),
        ));
    w.remote
        .faults
        .push_back(crate::testkit::Fault::RefuseRequest(
            "upload_abort".into(),
            503,
            "unavailable".into(),
        ));
    until_sent(&mut w, &mut e, "upload_abort");
    assert!(w.remote.faults.is_empty(), "both refusals were given");
    w.remote.new_epoch("restored");
    e.notify(Event::RemoteHint);
    let restored = w.clock.now_ns();
    until_sent(&mut w, &mut e, "upload_finish");
    let period = i64::try_from(e.config().problem_retry_s).expect("small") * 1_000_000_000;
    assert!(
        w.clock.now_ns() - restored < period,
        "it waited for the slow timer"
    );
    settle(&mut w, &mut e);
    assert_eq!(listings(&e), Vec::new());
    assert_eq!(
        w.remote.read_path(&["d", "u.bin"]).as_deref(),
        Some(&body[..])
    );
    assert_converged(&w, &e);
}

/// H3: R44 widened, an item the device changed inside the folder Hearth
/// moved onto the kept name keeps its node and its entry and follows the
/// folder by a move on the disk (`leave_old_place`). Its edit then goes up
/// as the next version of the same entry, as with no move: Hearth's
/// `build/a.txt` keeps its id and holds the edit, and there is no conflict
/// copy (I9: none without a losing version; Hearth never changed the
/// file). Passed on like an item left as synced, the edit met Hearth's
/// unchanged copy as a creation does and went up beside it as a conflict
/// copy.
#[test]
fn review5_h3_an_edit_in_the_moved_folder_goes_up_as_its_next_version() {
    let (mut w, mut e) = r44_with(9580, &[(&["src", "a.txt"], b"a")], |w| {
        w.fs.write(&["src", "a.txt"], b"a edited");
    });
    let id = w
        .remote
        .id_at(&["build", "a.txt"])
        .expect("moved on Hearth");
    settle(&mut w, &mut e);
    assert_eq!(w.remote.id_at(&["build", "a.txt"]), Some(id));
    assert_eq!(
        w.remote.read_path(&["build", "a.txt"]).as_deref(),
        Some(&b"a edited"[..])
    );
    assert_empty(&conflict_copies(&w));
    assert_nothing_lost(&w, &[b"a edited", b"thumbs"]);
    assert!(kinds(&e).is_empty(), "{:?}", listings(&e));
}

/// Contract (r): a restore from the trash onto a name that is held comes
/// back under its restored name, `<stem> (restored <minute>)<ext>`, and
/// the feed brings it as an upsert of the same id there (6.10). The node
/// that held the id (found by its trash mark) takes it at that name: the
/// file the device had put in the computer's trash is not needed, Hearth's
/// copy comes down beside the new `a.txt`, and nothing is lost. A second
/// restore whose restored name is held too is refused and changes nothing
/// the engine could see.
#[test]
fn contract_r_a_restore_onto_a_held_name_comes_under_its_restored_name() {
    let (mut w, mut e) = synced(9590, VolumeRules::LINUX, &[(&["a.txt"], b"first")]);
    let first = w.remote.id_at(&["a.txt"]).expect("on Hearth");
    w.remote.client_delete(&["a.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.remote.client_write(&["a.txt"], b"second");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let second = w.remote.id_at(&["a.txt"]).expect("on Hearth");
    w.remote.client_restore(&first);
    let restored = crate::testkit::remote::restored_name(
        "a.txt",
        crate::ids::Kind::File,
        crate::testkit::remote::RESTORE_MINUTE,
    );
    assert_eq!(restored, "a (restored 2026-12-02 10.00).txt");
    assert_eq!(w.remote.id_at(&[&restored]), Some(first.clone()));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(w.fs.read_file(&[&restored]).as_deref(), Some(&b"first"[..]));
    assert_eq!(w.fs.read_file(&["a.txt"]).as_deref(), Some(&b"second"[..]));
    assert_converged(&w, &e);
    // A second same-named restore within the minute: refused, nothing moves.
    w.remote.client_delete(&["a.txt"]);
    w.remote.client_write(&["a.txt"], b"third");
    w.remote.client_restore(&second);
    assert_eq!(w.remote.id_at(&[&restored]), Some(first));
    assert_ne!(w.remote.id_at(&["a.txt"]), Some(second));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_nothing_lost(&w, &[b"first", b"third"]);
    assert_converged(&w, &e);
}

/// H3 (mutant R-R44b): an item the person moved into the folder on the
/// device, whose base is still elsewhere, is not the folder's to pass on:
/// it keeps its node, and the person's move stands. Here Hearth moved
/// `src` onto the kept name as the person moved `x.txt` into `src`: the
/// folder `src` stays for it (3.5: a folder Hearth deleted stays for what
/// the device put in it, and is made again on Hearth), and `x.txt` goes
/// there by one move with its id kept. Passed on with the folder's items,
/// its base was rewritten into the old folder and the person's move was
/// undone: the file came back down at the root.
#[test]
fn review5_h3_an_item_moved_into_the_folder_keeps_the_persons_move() {
    let (mut w, mut e) = r44_with(
        9581,
        &[(&["src", "a.txt"], b"a"), (&["x.txt"], b"x")],
        |w| w.fs.rename(&["x.txt"], &["src", "x.txt"]),
    );
    let id = w.remote.id_at(&["x.txt"]).expect("on Hearth");
    settle(&mut w, &mut e);
    assert_eq!(w.remote.id_at(&["src", "x.txt"]), Some(id));
    assert!(!w.fs.exists(&["x.txt"]));
    assert_eq!(
        w.fs.read_file(&["src", "x.txt"]).as_deref(),
        Some(&b"x"[..])
    );
    assert_nothing_lost(&w, &[b"a", b"x", b"thumbs"]);
    let mut local = w.fs.user_files();
    local.remove("build/Thumbs.db");
    assert_eq!(local, w.remote.files());
}

/// H3 (mutant R-R44f): a folder inside the folder Hearth moved onto the
/// kept name follows by a move on the disk, whole, as any folder Hearth
/// moves does: an ignored file in it goes with it, nothing stays behind
/// at the old place and nothing is listed. Passed on as an item left as
/// synced, the folder stayed at the old place for its ignored file,
/// listed, and the old `src` with it.
#[test]
fn review5_h3_a_folder_inside_follows_whole_with_its_ignored_items() {
    let (mut w, mut e) = r44_with(9582, &[(&["src", "sub", "f.txt"], b"f")], |w| {
        w.fs.write(&["src", "sub", "Thumbs.db"], b"sub thumbs");
    });
    let id = w.remote.id_at(&["build", "sub"]).expect("moved on Hearth");
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["build", "sub", "Thumbs.db"]).as_deref(),
        Some(&b"sub thumbs"[..])
    );
    assert!(!w.fs.exists(&["src"]));
    assert_eq!(w.remote.id_at(&["build", "sub"]), Some(id));
    assert!(kinds(&e).is_empty(), "{:?}", listings(&e));
    assert_nothing_lost(&w, &[b"f", b"thumbs", b"sub thumbs"]);
    let mut local = w.fs.user_files();
    local.remove("build/Thumbs.db");
    local.remove("build/sub/Thumbs.db");
    assert_eq!(local, w.remote.files());
}

/// A remote storage with no trash and no versions, allowed on the device,
/// holding `Ext/n5.txt` (and, when `folder`, `Ext/f/a.txt` and
/// `Ext/f/b.txt`), synced.
fn outside_mount_synced(seed: u64, folder: bool) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    let i = w
        .remote
        .add_mount("ext:1", "remote", "ext:1", "Ext", "Maintainer");
    w.remote.mounts[i].trash = false;
    w.remote.mounts[i].versions = false;
    w.remote.client_write(&["Ext", "n5.txt"], b"only copy n5");
    if folder {
        w.remote
            .client_write(&["Ext", "f", "a.txt"], b"only copy a");
        w.remote
            .client_write(&["Ext", "f", "b.txt"], b"only copy b");
    }
    settle(&mut w, &mut e);
    e.select_mount(&crate::ids::MountId("ext:1".into()), true)
        .expect("ok");
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Ext", "n5.txt"]));
    (w, e)
}

/// Whether Hearth holds these bytes in any file.
fn hearth_holds(w: &World, body: &[u8]) -> bool {
    w.remote.files().values().any(|v| v.as_slice() == body)
}

/// E58 from the simulator (generated seed 7007): the person moves a synced
/// file out of a remote storage with no trash into home. Hearth cannot
/// move it across, so it is an upload there and a delete here (contract
/// 9.5), in that order: the delete waits for the upload, so Hearth holds
/// the bytes after every step. The power is cut after each step in turn
/// (disk and store), the engine started again and settled: nothing is
/// lost, on the device or on Hearth. Before, the delete went first, and
/// a crash before the upload left the bytes on the device alone.
#[test]
fn e58_a_file_moved_out_of_a_remote_mount_goes_up_before_its_delete() {
    for k in 0..40 {
        let (mut w, mut e) = outside_mount_synced(9600 + k, false);
        w.fs.rename(&["Ext", "n5.txt"], &["n8.md"]);
        e.notify(Event::FolderChanged(LocalPath::root()));
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Ext"])));
        let mut done = false;
        for _ in 0..k {
            if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                done = true;
                break;
            }
            assert!(hearth_holds(&w, b"only copy n5"), "k={k}: Hearth lost it");
        }
        let mut store = e.into_store();
        store.lose_unsynced(0);
        w.fs.power_cut();
        let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
        settle(&mut w, &mut e);
        assert!(hearth_holds(&w, b"only copy n5"), "k={k}");
        assert_eq!(
            w.remote.read_path(&["n8.md"]).as_deref(),
            Some(&b"only copy n5"[..]),
            "k={k}"
        );
        assert!(w.remote.read_path(&["Ext", "n5.txt"]).is_none(), "k={k}");
        assert_nothing_lost(&w, &[b"only copy n5"]);
        assert_converged(&w, &e);
        if done {
            break;
        }
    }
}

/// E58 for a folder moved out of the remote storage: each file in it goes
/// up before its delete, and the folder goes from the storage after them;
/// at no step is a file's only copy on the device alone.
#[test]
fn e58_a_folder_moved_out_of_a_remote_mount_goes_up_before_its_delete() {
    let (mut w, mut e) = outside_mount_synced(9650, true);
    w.fs.rename(&["Ext", "f"], &["f"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Ext"])));
    for _ in 0..BOUND {
        if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
            break;
        }
        for b in [&b"only copy a"[..], b"only copy b"] {
            assert!(
                hearth_holds(&w, b),
                "Hearth lost {:?}",
                String::from_utf8_lossy(b)
            );
        }
    }
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["f", "a.txt"]).as_deref(),
        Some(&b"only copy a"[..])
    );
    assert_eq!(
        w.remote.read_path(&["f", "b.txt"]).as_deref(),
        Some(&b"only copy b"[..])
    );
    assert!(w.remote.read_path(&["Ext", "f", "a.txt"]).is_none());
    assert_converged(&w, &e);
}

/// E58 the other way: a synced file of home moved into the remote storage
/// goes up there before home's copy is deleted, so Hearth holds the bytes
/// after every step.
#[test]
fn e58_a_file_moved_into_a_remote_mount_goes_up_before_its_delete() {
    let (mut w, mut e) = outside_mount_synced(9660, false);
    w.fs.write(&["h.txt"], b"only copy h");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    w.fs.rename(&["h.txt"], &["Ext", "h.txt"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Ext"])));
    for _ in 0..BOUND {
        if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
            break;
        }
        assert!(hearth_holds(&w, b"only copy h"), "Hearth lost it");
    }
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["Ext", "h.txt"]).as_deref(),
        Some(&b"only copy h"[..])
    );
    assert!(w.remote.read_path(&["h.txt"]).is_none());
    assert_converged(&w, &e);
}

/// E58's folder guard: the folder's one-request delete is planned only
/// after its files have been found at their new place, and while they have
/// not reached Hearth. Home's quota is full, so the uploads (and the new
/// folder) are refused 507 and wait for the slow period: every planning
/// pass in that time sees the files split and unsent. The folder must not
/// be deleted in one request over them meanwhile: on a storage without a
/// trash that request took the files' only copy on Hearth. When the
/// quota frees, the files go up, then the old folder goes.
#[test]
fn e58_a_folder_is_not_deleted_whole_over_files_not_yet_sent() {
    let (mut w, mut e) = outside_mount_synced(9670, true);
    w.remote.quota_full.insert("Maintainer".into());
    w.fs.rename(&["Ext", "f"], &["f"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Ext"])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["f"])));
    settle(&mut w, &mut e);
    for b in [&b"only copy a"[..], b"only copy b"] {
        assert!(
            hearth_holds(&w, b),
            "Hearth lost {:?} while the uploads waited",
            String::from_utf8_lossy(b)
        );
    }
    assert!(
        w.remote.read_path(&["f", "a.txt"]).is_none(),
        "not sent yet"
    );
    w.remote.quota_full.clear();
    w.clock.advance(3601 * 1_000_000_000);
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["f", "a.txt"]).as_deref(),
        Some(&b"only copy a"[..])
    );
    assert!(w.remote.read_path(&["Ext", "f", "a.txt"]).is_none());
    assert_nothing_lost(&w, &[b"only copy a", b"only copy b"]);
    assert_converged(&w, &e);
}
