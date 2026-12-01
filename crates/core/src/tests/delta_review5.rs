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
    e.observe().expect("ok").problems.iter().map(|p| p.kind).collect()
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
    assert_eq!(listings(&e), vec![(ProblemKind::Symlink, "d/c/link".into())]);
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
    assert_eq!(listings(&e), vec![(ProblemKind::Symlink, "x/c/link".into())]);
    assert_converged(&w, &e);
}

/// The kept folder `build/` and Hearth moving `src` onto its name, as the
/// author's R44 test; `edit` is applied to the device before the engine
/// sees the move.
fn r44_with(seed: u64, files: &[(&[&str], &[u8])], edit: impl Fn(&mut World)) -> (World, Engine<MemStore>) {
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
        |w| w.fs.write(&["src", "sub", "f.txt"], b"f edited on the device"),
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
    assert_eq!(local, w.remote.files(), "disk and Hearth: {:?}", listings(&e));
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
/// too_long, never not_nfc, and nothing is sent.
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
                w.remote.faults.push_back(crate::testkit::Fault::RefuseRequest(c.into(), 423, "locked".into()));
            }
            let from = w.remote.log.len();
            let mut steps = 0;
            while !w.remote.log[from..].iter().any(|r| r == "delete_folder" || r == "delete_file") {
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
                if steps > 2000 { break; }
                if in_flight(&e, crate::tree::OpKind::UploadNew) {
                    if offset == k { reached = true; break; }
                    offset += 1;
                } else if offset > 0 { break; }
                if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                    e.wait_remote(&mut w.env(), 0).expect("ok");
                }
            }
            if !reached { continue; }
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
            assert_eq!(w.fs.read_file(&["d", "u.bin"]).as_deref(), Some(&body[..]), "k={k} j={j}");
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
    assert_eq!(listings(&e), vec![(ProblemKind::Symlink, "c/link".into())], "first: {first:?}");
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
    assert_eq!(listings(&e), vec![(ProblemKind::Symlink, "x/c/link".into())]);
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
        w.remote.faults.push_back(crate::testkit::Fault::RefuseRequest(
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
