//! End-to-end tests of the engine against the test kit: every cell of the
//! decision table (docs/sync.md 3.5) by name, the creations, the folder
//! rules, rights, names, the guards, the holding area, recovery after a
//! crash at every step, and random runs as property tests.
//!
//! Each test builds a world from a seed, so a failure replays exactly; the
//! random ones print their seed and case.

mod at_name;
mod blocks;
mod case_rules;
mod cells;
mod cut_matrix;
mod delta_review;
mod delta_review4;
mod delta_review5;
mod e100_moved_into_own_folder_at_a_removed_shares_place;
mod e101_unreadable_folder_removed;
mod e102_folder_no_longer_the_mounts;
mod e109_stopped_before_the_record;
mod e112_deleted_in_a_folder_moved_to_a_taken_place;
mod e116_folder_removed_while_an_answer_is_out;
mod e124_takes_the_name_of_its_removed_folder;
mod e127_wait_for_the_feed_ends;
mod e128_moved_out_of_a_removed_folder;
mod e130_removed_behind_a_held_name;
mod e132_a_share_under_another_id;
mod e133_deleted_while_on_its_way;
mod e134_rest_with_held_steps;
mod e136_a_large_pile;
mod e137_hearth_gives_a_removed_folders_name;
mod e138_removed_behind_a_stuck_item;
mod e139_names_that_wait_for_each_other;
mod e140_unreadable_folder_stays_listed;
mod e141_a_refused_move_rests;
mod e142_refused_between_two_names;
mod e143_refused_edit_decided_again;
mod e144_shared_again_hearth_wins;
mod e146_unsettled_writes;
mod e149_two_true_refusals;
mod e150_finish_answered_again;
mod e151_many_new_in_a_large_folder;
mod e30;
mod e36;
mod e40;
mod e54_e61;
mod e62_e69;
mod e63_e73;
mod e81_denied_folders;
mod e84_lost_answers;
mod e85_versions_across_mounts;
mod e86_denial_ended;
mod e87_lock_gone;
mod e88_denied_rename;
mod e90_own_move_after_a_stop;
mod e92_retyped_folder_delete_refused;
mod e93_below_an_ignored_folder;
mod e95_folder_in_place_of_an_edited_file;
mod e96_folder_made_in_a_folder_now_a_file;
mod e96_window_folder_gone;
mod e98_write_into_a_removed_mount;
mod e99_listing_after_a_denial_ends;
mod faults;
mod feed_told_between_pages;
mod fresh2_scenes;
mod fresh_23200;
mod grouped_transfers;
mod grouped_unread_answers;
mod guards;
mod heard_creations_and_known_temps;
mod heard_folder_creations;
mod held_folders;
mod in_use;
mod kept_folders;
mod kept_folders_review;
mod key_rebuild;
mod late_writes;
mod links_and_mounts;
mod locked_sooner;
mod looks_and_bases;
mod mass_removal;
mod mount_folder_remade;
mod mount_folder_seen_missing;
mod moved_hints;
mod names_by_code_point;
mod nb_folder_acts;
mod not_ours;
mod ntfs_upcase;
mod o_mount_names;
mod one_device_by_chance;
mod others_reports;
mod p_e2ee_required;
mod placeholders;
mod props;
mod q_policy_events;
mod q_rulings;
mod r19_altered_read;
mod r19_unhashed;
mod r42_r51;
mod r52;
mod r53;
mod r6_move_into_a_departed_folder;
mod rc10_probes;
mod rc11_probes;
mod rc12_probes;
mod rc12_rulings;
mod rc13_probes;
mod rc16_fixes;
mod rc16_probes;
mod rc17_probes;
mod rc18_circle_scenes;
mod rc18_probes;
mod rc18_store_constraint;
mod rc19_probes;
mod rc20_aborting;
mod rc20_probes;
mod rc21_leaving;
mod rc21_lock_until;
mod rc22_r56_matrix;
mod rc23_review;
mod rc24_former_kills;
mod rc24_guard_survivors;
mod rc24_restore_in_flight;
mod rc24_review17;
mod rc24r_scenes;
mod recovery;
mod refusals2;
mod refused_again;
mod rereads_and_case_renames;
mod restore_unread;
mod rights_refused;
mod rulings;
mod rulings_r20_r41;
mod rv8_birth;
mod rv8_crash_looks;
mod rv8_looks;
mod rv8_replay;
mod rv9;
mod unconverged;
mod unread_adoption;
mod unwatched_folders;
mod unwatched_holds;
mod volume_probe;

use std::collections::{BTreeMap, BTreeSet};

use crate::engine::Engine;
use crate::guarantees;
use crate::ids::Hash;
use crate::memstore::MemStore;
use crate::names::VolumeRules;
use crate::store::check_consistency;
use crate::testkit::{Settled, World, run_to_idle};

/// The step bound of a run (I7: a sync loop fails the test).
const BOUND: usize = 20_000;

/// A world and an engine over an empty in-memory store.
/// The test kit's disk and Hearth check every call against the store's
/// durability (docs/core-design.md, "The durability boundary").
fn setup(seed: u64, rules: VolumeRules) -> (World, Engine<MemStore>) {
    let mut world = World::new(seed, rules);
    let mut store = MemStore::new();
    watch_durability(&mut world, &mut store);
    let engine = Engine::new(store, World::config(rules)).expect("valid settings");
    (world, engine)
}

/// An empty store (a lost database) whose durability the world's disk and
/// Hearth check from now on.
fn new_store(world: &mut World) -> MemStore {
    let mut store = MemStore::new();
    watch_durability(world, &mut store);
    store
}

/// Gives the world's disk and Hearth the witness of `store`'s durability.
fn watch_durability(world: &mut World, store: &mut MemStore) {
    let w = store.witness();
    world.fs.durability = Some(w.clone());
    world.remote.durability = Some(w);
}

/// One step; when the engine is idle until a timer (an item missing, not
/// yet confirmed, waits out its quiet period), the clock is set to that
/// timer, as a host's sleep would end there, and the engine steps again.
/// For tests that step until something happens without settling.
fn step_or_wake(w: &mut World, e: &mut Engine<MemStore>) -> crate::engine::StepOutcome {
    use crate::env::Clock;
    let out = e.step(&mut w.env()).expect("no store failure");
    if let crate::engine::StepOutcome::Idle { wake_at: Some(t) } = out
        && t > w.clock.now_ns()
    {
        w.clock.set(t);
        return e.step(&mut w.env()).expect("no store failure");
    }
    out
}

/// Runs to idle and asserts it settled (not paused, not looping).
fn settle(world: &mut World, engine: &mut Engine<MemStore>) {
    match run_to_idle(engine, world, BOUND).expect("no store failure") {
        Settled::Idle { .. } => {}
        other => panic!("did not settle: {other:?}\n{:#?}", engine.observe()),
    }
}

/// A world where Hearth and the disk hold the same files, synced.
fn synced(seed: u64, rules: VolumeRules, files: &[(&[&str], &[u8])]) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, rules);
    for (p, b) in files {
        w.remote.client_write(p, b);
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// The disk's files (outside the engine's places) and Hearth's are the
/// same, and the engine's guarantees hold for what it observes.
fn assert_converged(w: &World, e: &Engine<MemStore>) {
    let local = w.fs.user_files();
    let remote = w.remote.files();
    assert_eq!(local, remote, "disk and Hearth differ");
    let obs = e.observe().expect("observable");
    let v = guarantees::i8_converged(&obs);
    assert!(v.is_empty(), "I8: {v:#?}\n{obs:#?}");
    let c = check_consistency(e.store()).expect("readable");
    assert!(c.is_empty(), "I11: {c:#?}");
    let v = guarantees::i5_hashes_verified(&obs, &w.fs.files());
    assert!(v.is_empty(), "I5: {v:#?}");
}

/// I1: every content in `saved` still exists on the device (its
/// recovered folder included), on Hearth (files, versions, trash) or in the
/// computer's trash.
fn assert_nothing_lost(w: &World, saved: &[&[u8]]) {
    let world = guarantees::WorldHashes {
        device: w.fs.files().into_iter().map(|f| f.hash).collect(),
        hearth: w.remote.all_hashes(),
    };
    let saved: BTreeSet<Hash> = saved.iter().map(|b| Hash::of(b)).collect();
    let v = guarantees::i1_saved_bytes_present(&saved, &world);
    assert!(v.is_empty(), "I1: {v:#?}");
}

/// The user files on disk whose names mark them as conflict copies.
fn conflict_copies(w: &World) -> BTreeMap<String, Vec<u8>> {
    w.fs.user_files()
        .into_iter()
        .filter(|(k, _)| k.contains(" (conflict "))
        .collect()
}

/// Asserts that a list or map is empty, and shows what it holds when it
/// is not.
#[track_caller]
fn assert_empty<C: std::fmt::Debug + ?Sized>(c: &C)
where
    for<'a> &'a C: IntoIterator,
{
    assert!(
        c.into_iter().next().is_none(),
        "expected nothing, found {c:#?}"
    );
}
