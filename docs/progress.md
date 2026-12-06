# Progress

Newest first. What was done, what is half done, what is next.

## 2026-12-06: M12, review 13's red seeds, the simulator's 23211, review 14's findings (sync-model, branch model-fix-m12)

Logs in .work/m12, each with its command as the first line.

- M12 (the simulator's 36 `races/crash-to-computer-trash-*`): a removal
  Hearth called for, cut by a crash with the file in the engine's
  temporary place and finished after the restart, follows Hearth on
  primary storage (R56). `m12_*` fails on baaa04f.
- Seeds 72537 (a restore resyncs as after a lost database: an unread
  file the person deletes is no act on Hearth's entry) and 73114
  (`name_clash` is true where the item waits to go, R4): checker faults;
  tests/review13_spans.rs fails on baaa04f.
- Span 0's 1553 and the simulator's 23049, and r13b's 72554: R55's
  file-by-file pass reads a file Hearth received by the row it stood for
  when its person moved it (109037c; r13b's 3865388 is the same rule,
  only its 72554 probe kept).
- The simulator's 23211: a file the disk let the engine read since its
  base was last lost was observed; a later deny does not make the row
  untrue (`sim_23211_*` fails on 2d883bb). 23371 is the engine's (the
  lead's ruling): the model stays.
- Span 68000's 69077 (stand-in): a folder refused `e2ee_required` waits
  as `name_clash` once another device's item has its name.
- The simulator's fresh seeds on engine 539b9ac (.work/m12/u1-replay-*.log):
  23427 (a lost database ends R6's watch), 23985 (a program's write is an
  edit the rights may refuse), 24119/24239/24311/23711 (names the
  engine's key joins and NTFS/FAT keeps apart: two permitted outcomes,
  the window inexact), 23547 (I4: what the person moves out of the
  engine's places is whole; `sim_23547_*` with its twin). 24062, 23595
  and 23863 posted as engine questions.
- Review 14's last mutants: `seen-restore-kept` and `seen-person-kept`
  killed by their controls (mut-seen-*.log).
- Review 14 (origin/review-model14): finding 1, the file-by-file pass
  follows a file through the temporary place
  (`review14_finding_*` fails on 7580c43); finding 2, its control kills
  `moved-row-any-content` (mut-moved-row-any-content.log); finding 3,
  `waits_to_move` dropped as redundant, `r4_a_files_own_entry_at_its_name_is_no_clash`
  kills `clash-own-id-any` (mut-clash-own-id-any.log).

## 2026-12-06: the thirteenth review's NTFS letters, outside storage generated, mutants, 23103 on NFS (sync-model, branch model-fix-r13b, not merged)

The review: origin/review-model13, docs/reviews/2026-12-06-model-delta-6.md.
Logs in .work/logs, each with its command as the first line.

- Finding 5: NTFS and FAT names compare through the upcase table Windows
  writes on the volume, kept as data (crates/model/data/ntfs-upcase-windows7.txt,
  from ntfs-3g's `ntfs_upcase_table_build`, checked against the MD5 it
  records for Windows 8's `$UpCase`), not Unicode's case pairs less
  ranges: 85 units differed. tests/review13_names.rs: the letters and the
  Greek titlecase joins fail on baaa04f (base-new-tests-baaa04f.log).
- Finding 6: the generator draws outside storage `Ext` (external or
  remote, with and without trash and versions; moved now and then; no
  move across its edge), and the coverage gate asks eight cells of
  outside storage besides the decision table's. The generator's test
  fails on baaa04f (same log).
- Note 9's unnoticed mutants: `pair-ended-entry-any`
  (`a_refused_name_whose_hearth_listing_is_dropped_is_held_untouched`),
  `waiting-rows-any-time` (`review13_a_resync_before_the_wait_excuses_no_dropped_row`)
  and `ever-every-row`
  (`sim_20711_rows_shown_at_the_step_that_lost_them_are_not_synced_afresh`)
  are killed (mut-<name>-baaa04f.log; each control passes on baaa04f).
  `carried-any-below` is equivalent: `disk_change` reads a step as
  `Moved` only when every path removed below the source stands below the
  target with the same kind and nothing else changed, so in a tree whose
  paths all have their folders, what lies below the item before equals
  what lies below its new place after.
- 23103 on a volume without birth times: the edit reading passes as the
  model stands (`sim_23103_without_birth_times_the_new_file_may_be_read_as_an_edit`,
  passing on baaa04f too: base-23103-baaa04f.log). The engine's old outcome
  (`name_clash` and `read_only_edit`, Hearth's file never back) is reported
  on `nfs` as on `ntfs` (scratch-23103-2.log): no reading gives it; for the
  lead if that outcome was what the ruling meant.
- Spans on edbe88b (.work/spans): 0 red on 1553, 72000 red on 72537 and
  73114 (the other model author's) and 72554. 1553 was red the same on
  baaa04f (model-fix .work/spans-baaa04f/span-0.log): a checker fault of
  finding 1 as built there, `Removal::unreceived_taken` read the synced
  row only at the file's present path, so a file whose folder (1553) or
  own name (72554) its person changed offline read as one Hearth never
  received when Hearth's delete took it. The row its person's moves took
  it from now counts. The rule is model-fix-m12's 109037c (the same
  reading, made there first); of this branch's 3865388 only the probe
  `seed_72554_*` is kept (1553's is `span0_seed_1553` in
  tests/review13_spans.rs). `seed_72554_*` fails on baaa04f
  (seed72554-baaa04f.log) and passes here (seed72554-head-x86.log).

## 2026-12-06: Hearth is source of truth; span 68000's seeds; the simulator's model-only list (sync-model, branch model-fix, not merged)

Logs in .work/logs8, each with its command as the first line.

- The owner's ruling "Hearth is source of truth" and R55 as he amended
  it the same day: a Hearth-made replace or removal of the device's
  synced content is no loss on primary storage, whatever the mount
  keeps; outside storage (`external`, `remote`) keeps the computer's
  trash and the `no_trash` hold. I1 (`Removal::changed_on_hearth`,
  `ServerView::on_outside_storage`), the `no_trash` truth and the
  stand-in follow it; the mutant `HoldsWhatHearthChanged` replaces
  `UnlinksWhereHearthKeepsNothing`. tests/source_of_truth.rs: five of
  its tests fail on a98d893 (r2-old-a98d893.log; the local-edit one, a
  guard, passes there too). Seed 68361 passes. Tests that pinned the
  trash on primary storage now pin "follow Hearth"; those about the
  listing's truth run on outside storage; four companions whose rule is
  gone were removed (seeds 927, 16900 and 1491's kept, 20574's and the
  second review's finding 4 moved to outside storage).
- Seed 69578: a stand-in fault (a share's leave told at its return with
  no mounts answer). Seed 69736: a checker fault (a content re-lived at
  a rename back into sync though the file was edited out there). M10: the
  merge, the stand-in and the clash truth read `one_name_key` (APFS full
  folding). Seed 22847 (the lead's ruling): a conflict copy takes the
  device's name. Each test fails on a98d893 (r4-old-review13.log).
- The simulator's 16 model traces (sim 34e16b6) replayed with the model
  at a98d893 (sim-old-a98d893.log, 15 red) and here (sim-new-1.log, 11
  red): 20711 and 22960 (checker faults), 22847 and M10 fixed; the 11
  left are engine faults by the lead's rulings (docs/model.md, "Seeds of
  span 68000 and the simulator's model-only list").
- Open: 23103's allowance on a volume without birth times (NFS); see
  above.

## 2026-12-05 (late night): the twelfth review answered (sync-model, branch model-fix, not merged)

The review: origin/review-model12 35264b3,
docs/reviews/2026-12-05-model-delta-5.md. Findings 1 to 3, seeds 62121,
63648 and 65078, notes 5, 7 and 9 and three of the four unnoticed
mutants: 31c9bd1 and fa74156 (each probe failed on 35264b3,
.work/logs6/probes-old.log). Then, from fa74156 (logs in .work/logs7):

- Seed 64928 (a stand-in fault, with a checker false green under it):
  the web moved a folder Lap holds synced into a folder at a path Lap's
  disk denies. By R42's point 4, as the ruling on seed 20983 reads it,
  the folder stays where Lap has it, listed `other_name`, Hearth's place
  `denied`; the hold pass read a denial only by the disk's paths, so the
  merge's removal of sixty files stood and paused. Hold by Hearth's place
  too; `check_kept_out_of_unheld_folders` now reports such a removal
  (it read only a folder the device refuses by name).
- Seed 65625 (a fault of the approval's reading, shared by the stand-in
  and the checker): another device moved sixty files into a share whose
  folder Lap's person removed. By the ruling of 2026-12-03 they leave
  Lap, asked about first; after the confirmation the stand-in counted
  them afresh, pause after pause, because a removal was due only where
  Hearth no longer had the entry, held another content or had it under
  an ignored name. An entry in a mount listed `mount_root_missing` has
  left sync too (`left_sync`, in `approved_loss`, the plan a pause shows
  and `heard_kept`). The review's shrink of 65625 had dropped the
  confirmations (the runner rule was its kind), so the test runs a
  narrowing by hand that keeps them, and both seeds also run whole.
- Seeds 66895 and 67303 of span 66000 on fe7d7da (a fault of the
  merge, older than the range): a second spelling (R4) that Hearth keeps
  under its old name kept both sides' contents as they were; only the
  name waits, the content syncs through the pair (the ruling on seed
  3861), and the synced row records it at Hearth's place.
- Spans (release, MODEL_REQUIRE_CELLS=1) on fe7d7da: 0, 62000, 64000
  green; 66000 red on 66895 and 67303 (fixed above); 68000 red on 68361
  (a `no_trash` hold of a synced file Hearth renamed and replaced: the
  case of the owner's ruling of 2026-12-06, "Hearth is source of truth",
  not yet built), 69578 (I7, a file deleted offline in a share that left
  and came back) and 69736 (I1, a copy renamed through `Thumbs.db` and
  edited offline): all three red the same on fa74156, open. A round on
  a98d893 is running (.work/spans-a98d893).
- Mutant `pair-ended-any`: in R42's scene no Hearth listing points back
  at the device's item, so `pair_ended` is never asked and the review's
  test could not tell; `a_refused_name_whose_pair_stands_is_held_untouched`
  (a rename to a name Hearth refuses, the web's delete unheard) fails
  with the mutant and passes without it.

## 2026-12-05 (night): the eleventh review answered (sync-model, branch model-fix, not merged)

The review (origin/review-model11 fd6d9bf, docs/reviews/2026-12-05-model-delta-4.md)
merged with its probes; each finding's probe failed on fd6d9bf (the
model at 9dd6134; .work/logs5/probes-old.log) and passes here. The lead's
rulings are quoted in docs/model.md.

- 1: R1 counts by the mount's identity (`MountPlaces` answers
  `MountView::id`; crossings still name places, read through the mounts
  of the moment). 2: the person's moves out of a mount leave its line
  (`moved_out_on_the_disk`, from the device's last look). 5: the count's
  own departed counted by item (`Items::has_left`); by the lead's ruling a
  heard, unsynced arrival is not in the line, so the review's scene is
  kept as the case where a question is due, and the synced case is
  `line_a_departed_item_whose_name_holds_a_synced_new_file_stays_departed`.
- 3: R19 takes a hash-null entry's unknown content as agreed only on a
  device whose download was altered in flight (a `corrupt` fault); a torn
  file is I4. `sim_e82_*` now shows the alteration as that fault.
- 4: the adopt check hears a path only from a read of its mount's feed to
  the last page (new `RequestKind::MountRead`; a bare `Changes`/`Tree`
  tells of no path). The simulator's adapter maps every read to
  `Changes`, so E84 is not judged in its runs until it names the mount.
- 6: NTFS keys map only characters of one UTF-16 unit. 7: the swap's
  mark ends when the content leaves the temporary place. 8 (seed 54821):
  a removal before a leave ends when the root syncs again. 9 (seed
  57715): R8's move out is found by the volume's spelling of the name.
- Notes 12 and 15 probed: both false greens, fixed (`entries_misplaced`
  reports an entry the outcome keeps that an engine's delete took;
  `taken_back` compares a folder's contents). The six unnoticed mutants
  each fail a test now (.work/logs5/mut-*.log).
- The lead's ruling on a restore while a mount's folder waits: rows stay
  off while it waits (I8, `waiting_mount_folders`).
- Span 58000 on c71d250 found two faults older than the range: 59779
  (every watch of files in use keyed by NFC; now by the disk's spelling)
  and 58489 (a listed item whose entry Hearth deleted held untouched).

Spans (release, MODEL_REQUIRE_CELLS=1) on bd58e1d, all green: 0-1999,
54000-55999, 56000-57999, 58000-59999, 60000-61999
(.work/spans-bd58e1d); release suites 1,143 tests, clippy and fmt clean.

## 2026-12-05 (late): seed 44307, the R1 ruling on case e2 (the disk's side), three checker faults of span 48000 (sync-model, branch model-fix, not merged)

From 2b3c164. Every fix with a test run first on the older code and
seen to fail there (logs in the worktree's .work/logs4).

- Seed 44307 (I10, a checker fault, failing the same on 78394f8 and
  4f5710f): Hearth moved a share onto the person's own `n1`, a restore
  took the device's synced row of the share's root, and the share left.
  `History::note_mounts` found the root synced nowhere and took Hearth's
  place for the device's folder: `n1` read as the departed share's.
  Where no row holds the root, the folder the device knows as the
  mount's (`known_folders`, which a restore keeps) is where it left from.
  `seed_44307_a_restore_keeps_which_folder_a_departed_mount_left_behind`.
- The lead's R1 ruling on case e2 ("a counted change belongs to the
  mount the file is in when the change is carried out"): Hearth's side
  followed it already; the disk's did not. A removal or overwrite on the
  disk was placed by its disk path in Hearth's tree, so after Hearth moved
  a mount, while the device's folder was still at the old place
  (removals go before moves), the mount's files counted in home, and the
  line held them in no mount. Now a disk path, a row of the line, and an
  item of a pause's plan are in the mount their synced rows say
  (`MountPlaces::of_row`), for the checker and the stand-in alike.
  `r1_a_removal_in_a_mount_hearth_moved_counts_in_that_mount` (silent on
  2b3c164: no question asked, none reported) and its twin
  `r1_the_line_of_a_mount_hearth_moved_holds_its_files_where_the_device_has_them`
  (2b3c164 asked, 60 against no line). docs/model.md, the guard's
  rulings.
- Span 48000-49999 on 1b0933a, three checker faults (the same on
  2b3c164): 48541, `check_mount_moves` found a deleted entry's item on
  the disk by Hearth's place of it, where another device's swap of two
  names had put the other file (`moved_item_place`: by the device's
  row); 48178, `from_the_mounts_own_folder` looked for the composed name
  of a file HFS+ holds decomposed in a mount's waiting folder; 48134, the
  exact statement set a file in use aside at the fault's place only,
  and the engine's move of the mount took it elsewhere
  (`SetAside::follow_engine_move`). One regression each.

Spans (release, MODEL_REQUIRE_CELLS=1): on 1b0933a 0-1999, 44000-45999,
46000-47999 green, 48000-49999 red (above). Round two on 0a4cc77: all
four spans green (.work/spans-0a4cc77), with every release suite (1,115
tests), clippy -D warnings and fmt clean on the same head.

## 2026-12-05: the mass-change guard's wrong runs and the lead's rulings on R1's line, an approval's end, a backend act and overtaking (sync-model, branch model-fix-guard, for model-fix; not merged)

On fcbab0d. docs/model.md, "The mass-change guard's rulings of
2026-12-05". Touched: `check/guard.rs` (the guard), `check.rs` (its
exports), `check/tests.rs` (`approved_loss`'s new argument, one unit
test), the stand-in (tests/common: the same line and outcome, three
mutants), tests/mass_guard.rs (new), tests/mutants.rs. Each regression
was run on fcbab0d's sources first and failed there with the checker
silent (logs in the worktree's .work/logs: `o1-*`, `o2-*`, `o3-*` on
fcbab0d; `b*` on the branch).

| Rule | Failing on fcbab0d | Twin |
| --- | --- | --- |
| R1's line: pending approved removals out | `denominator_a_burst_while_approved_removals_wait`, `mg5_the_line_counts_what_is_to_stay` | `mg5_twin_under_the_line_of_what_is_to_stay` |
| R1's line (b): the count's own departed items in | `line_the_counts_own_departed_items_stay_in_the_line` (99 of 400 reported there) | the same, 102 asks |
| R1's line (a): moves out heard in one read out | `line_moves_out_heard_in_one_read_are_out_of_the_line` | the same, the run that asks |
| an approval's end: a replace with a later content | `mg3_an_approval_covers_the_content_it_showed` (the unheard form) | `mg3_twin_the_approved_content_goes_unasked` |
| a backend act by the entry's version | `backend_act_a_new_version_of_the_same_content_counts_afresh` | the run that asks |
| overtaking | `mg4_removals_that_overtake_approved_replaces_ask_first` (unheard; the late question), `overtaking_uploads_removed_by_the_person_ask_first` (the late question) | the runs that ask; `mg4b_*` (cell E: none due) |
| heard through its own answers (the ninth review's note 17) | `heard_a_refusal_of_its_own_write_is_news_of_the_entry` | the run that asks |

| the quiet day ends an answered approval (the lead, from the seventh engine review) | `quiet_day_ends_an_answered_approval` | - |
| each file once: removed, put back, removed again | `a_file_removed_restored_and_removed_again_counts_once` | - |

| proof seed 30253: a removal after the approved replace was carried out is no overtaking | `proof_seed_30253_a_removal_after_the_replace_is_no_overtaking` (failing on 87bb1ab) | - |
| C9 of the proof seeds (10411, 16037, 30253): the stand-in named an approval's window under the line | `proof_seed_10411_a_pause_during_an_approval_names_only_counts_over_the_line` (failing on 87bb1ab) | - |

The simulator's mass-guard scenes replay clean with this model on
sim-final dcd8fc1 (all seven) and 7acd5d2 (mg-1c, mg-1d: the finding M8
was of the model merged there, without ruling (a)).

Pinned, already reported on fcbab0d: `mg1_*`, `mg1b_*`,
`approval_end_a_change_that_went_away_covers_nothing_later`. Mutants:
`LineCountsApprovedRemovals`, `ApprovalIgnoresLaterNews`,
`CountsOvertakingAsApproved`.

## 2026-12-05 (night): the proof seeds of 2d15e0e (sync-model, branch model-proof-seeds, not merged)

The proof's dry run at 2d15e0e failed in every span (69 seeds over 0 to
39999). Replayed one by one on 3b3f891: 66 still failed. Eight causes
fixed (docs/model.md, "The proof seeds of 2d15e0e"): three checker faults
(C1 one watch of files in use for I2 and R27; C6 the mount's own file
under another name; C8 an unread file deleted after a lost database) and
five stand-in faults (C2 local copies from unreadable files; C3 deny
spellings at the commit; C4 a share a restore brings back; C5 an unread
row at a refused path; C7 a known mount's folder after a restore, with
its consequence for `check_mount_moves`, seed 38581). Each with a test in
tests/proof_seeds.rs (12), all failing on 3b3f891, passing here; merged
with model-fix 40c1e7e, every suite green (regressions 679), clippy and
fmt clean. Then C10, new since 2d15e0e (spans on 48b8f13: 1696, 2530,
3410): the merge's name-clash loop undid stage 8's keeping of a folder
Hearth moved into one the device cannot hold; its test fails on model-fix
0032a5e and passes here, every suite green. And C11 (seed 2530 again,
after a restore): `check_kept_out_of_unheld_folders` now forgets the rows
held before a restore, as before a lost database. Merged model-fix
4f5710f; the trimmed spans (4000-9999, 40000-41999) on 9d836de found C12
(5385, 40397: stage 8 took a rename to a spelling the volume holds apart
for a holder of the name) and C13 (40309: `settled_base` lost a kept
file's row beside a waiting name clash), both in the merge, both failing
the same on model-fix 4f5710f; tests fail on 7ee3f2c, every suite green
on the fix. Open: C9, a pause shown during an approval naming a count
under the line (10411, 16037, 30253), the guard's (model-fix-guard).
Built against the contract pin in `CONTRACT`. Logs and the seed table in
the worktree's .work (seeds-table.md, REPORT-final.md).

## 2026-12-05 (night): the tenth review answered (sync-model, branch model-fix, not merged)

docs/reviews/2026-12-05-model-delta-3.md (review-model9 a7bfd89, merged).
Each fix failed first with the reviewer's probe on the head before it
(logs in .work/logs3); docs/model.md has a section for each.

| Finding | Commit | Probe (failing first) |
| --- | --- | --- |
| 1 (blocking), 2, 3 | 3b3f891 | `review10_readings_finding_1..3` (rd10-old.log) |
| 4 (case (b) half), 5 | c069d44 | `review10_mounts_finding_1_case_b_*`, `_finding_3_*` (f45-old.log); the share-at-its-place half is older and open |
| 6 | ba36fee | `review10_rights_finding_3_*` (f6-old.log) |
| 7 | 4a4eca6 | `review10_refuse_*` |
| 8 | 3109fe0 | `review10_rights_finding_2_*` (f8-old.log) |
| 9 | 56f95ba | `review10_rights_finding_6_*` (2; f9b-old.log) |

Also the deny-end scenes (664d048). The notes, answered:

- 10: the two reading guards matter only where the exact outcome is off;
  since 4a4eca6 that is far rarer (a set-aside place). Their tests stand.
- 11: as the review says, limit 1 as written; nothing to change.
- 12: by the lead's ruling, a departed share's folder its person renames
  away and back is the same folder: `History::removed_since` asks that
  the folder now there is not that one moved back (by identity,
  `earlier_places`). `review10_mounts_note_12_*` (failing on 56f95ba:
  n12-old.log).
- 13: the two runs count for nothing, as the review says.
- 14: docs/model.md's E36 text fixed; docs/model-needs.md says where
  `sim_21844_*` puts the denial and what the model does not judge.
  Regressions at this head: 678.
- 15, the four mutants: `no-strip-in-copy-of` is now noticed by
  `name::tests::a_copy_of_a_copy_is_a_copy_of_the_original`;
  `left-here-removals-ignored` by
  `review9_finding_7_the_new_folders_leftover_listing_is_untrue`;
  `i9-person-names-every-rename` by the ninth review's probe
  `review9_finding_5_a_copy_a_person_moved_*` (no longer ignored, in the
  review9 suite); `known-any-place` changes nothing that can pass: the
  reason is written at the code (check.rs, `from_the_mounts_own_folder`).
  Logs .work/m9/logs15.
- 16: read only, as the review says.

Not yet: the property spans with every change (the rule: two spans of
2,000 seeds, release, `MODEL_REQUIRE_CELLS=1`, before a head is called
done), the merge of model-fix-guard and of model-proof-seeds.

## 2026-12-05 (evening): the readings' last two mutants and the review's note 10 (sync-model, branch model-fix, not merged)

The lead: build the wrong run each of the readings' two unnoticed guards
stops, or show which other guard catches it first.

- `reading-crossing-allowed` and `reading-of-any-folder-kind-at-the-end`
  (3e129fc): in an exact window the retelling these guards stop is
  itself reported. Its acts keep a folder the disk lacks, or name a file
  nobody saved, so the settled outcome's I7 (or I4) catches it first.
  After any `admin refuse` no window of the run is exact, and there each
  guard alone stops the wrong run: a device that, on `nfs`, puts the
  person's home file into the share over its file
  (`nfs_a_move_across_the_folders_edge_gives_no_reading`), or deletes
  the share's file on Hearth after its person removed the mount's folder
  (`nfs_no_reading_where_no_folder_stands_at_the_place`). Each passes
  with its mutant on, and is reported without it (.work/m9/logs14). Not
  redundant.
- Note 10, limit 1 with ignored names (a false red): a mount's folder
  made again empty but for an ignored file is made again empty, so on
  `nfs` the reading "the known folder, emptied" is open
  (`readings::reading` counts no name outside sync as held).
  `nfs_a_mounts_folder_made_again_with_only_an_ignored_name_is_made_again_empty`
  failed before (.work/logs3/ign-old.log); on ext4 the same run is still
  reported.
- Note 10, answered in writing:
  - A mount below a folder renamed above it: the rename's paths are not
    inside the mount's folder, so it is not among the window's acts; but
    the folder is then not at its place at the window's end, and the
    guard tested above gives no reading. A false red at most.
  - A lost database or a crash inside the window: a reading changes
    only the person's acts; the engine's steps and the faults stay and
    are judged as in the exact run, so nothing new is allowed.
  - Two devices on such volumes: each reading changes one device's
    window, so a run that needs a reading on two devices at once passes
    under none: a false red, never a false green; open.
  - The inversion on a mount's own folder: `readings::inversions` takes
    any folder; an empty mount's folder that its person moved reads as
    deleted and made anew at the target, which is the plan's own reading
    (3.4 rule 3, no known child, no birth time): the mount's root
    missing and the new folder the person's, nothing deleted on Hearth.
    No run built.
- Note 17 is the guard helper's (the lead passes it on).

## 2026-12-05 (afternoon): the ninth review's findings 5, 7, 8, 9 and notes; the 403 rules' end and window; seeds 21973, 21813 (sync-model, branch model-fix, not merged)

On fcbab0d. docs/model.md: "The ninth review's findings 5, 7, 8 and 9",
"The 403 rules' end and their window", "A file in use whose folder
moved, and its end", "A leftover's listing not yet dropped". Each test
was run failing first on the older sources (logs in the worktree's
.work/logs3 and .work/m9, outside the repository).

| Change | Failing first | Test |
| --- | --- | --- |
| finding 8: the inversion's reading only where no known child is inside at the look | fcbab0d | `review9_finding_8_*` |
| finding 9: only a held entry's file whose version came down, or whose entry was made anew, takes its copy's name | fcbab0d | `review9_finding_9_*`; its companion `review9_finding_9_companion_*` (Hearth's version not back) |
| finding 5: one marker (`name::without_conflict_markers`); I9's person's name only where typed | fcbab0d | `review9_finding_5_*` (2); `sim_43_companion_*` changed as ruled |
| finding 7: a folder made after the leftover was removed is the person's (`History::person_removals`) | fcbab0d | `review9_finding_7_*` |
| (a) an owed 403 ends with an answered resend | cee6354's listing.rs | `ruling_403_a_write_sent_again_*`, companion `ruling_403_companion_an_unanswered_send_*` |
| (b) a 403 sets aside only the refused write's places | cee6354's outcome.rs | `ruling_403_companion_a_window_with_a_403_still_reports_an_undo_or_a_loss`, `..._what_was_left_unsent` |
| seed 21973: a file in use's end by the path its fault named | e8865b1's checker (the simulator's I2) | `sim_21973_*` (2) |
| seed 21813: a listing not yet dropped brings back no removed leftover | a0f165e's checker (the simulator's I10) | `sim_21813_*` |
| note 13: the mutants no test noticed | each mutant in a scratch copy | `review9_note_13_*` (2), `review9_finding_9_companion_*` |

The ninth review's notes, answered:

- 10 (the readings' edges): unchanged and open, each on the side of a
  false red (a finding where the plan allows the run): one reading per
  window; no reading for a window with a move across the folder's edge;
  `s1` and `ending` that differ only for a mount below a folder renamed
  above it (no run built); limit 3 that counts ignored names.
- 11: `RightsRefusal::Again` now also ends with an answered resend (item
  (a)); two refusals sharing a place stay judged on the strict side.
- 12: no change; the review broke each rule by a mutant.
- 13, the ten mutants: `reading-b-with-renames-or-no-known` and
  `reading-b-any-names` are noticed by `review9_limit_3_*` (227630f);
  `quota-ends-on-any-request` by `review9_companion_6_a_delete_*`;
  `carried-out-does-not-end-a-refusal` by `review9_companion_3_*` and
  `ruling_403_a_write_sent_again_*`;
  `inversion-of-a-folder-with-no-known-child` changes nothing since
  c2ef67d, where that condition was dropped and an empty folder moved
  may read as made anew (`nfs_an_empty_folder_*`);
  `copys-name-without-hearths-copy`, `held-copy-entry-under-any-name`
  and `own-write-any` are now noticed by `review9_note_13_*`.
  `reading-crossing-allowed` and `reading-of-any-folder-kind-at-the-end`
  are still noticed by no test. No wrong run was found that either guard
  alone stops. The crossing guard repeats `renamed_inside` for a rename
  into the folder, and a copy into the folder is allowed anyway. Both
  guards close readings, which puts them on the strict side. They are
  open. The fix's own mutants: `f8-known-child-off`, `f9-any-held-file`,
  `f9-no-came-down`, `f7-removal-off` and `b-whole-mount` are each
  noticed. `b-copies-not-set-aside` was noticed by nothing, so its
  clause was dropped (a conflict copy from rights refused comes only
  where the whole mount is set aside).
- 14: the scenario format lists `nfs`, `admin share-perms` and
  `fault deny-end` in place.
- 15: limits 1, 2, 4 and 5 are in the code since 227630f. What a
  `share-perms` step does to the exact windows is in the scenario
  format and in "The 403 rules' end and their window".
- 16: added to "where the model stands" below.
- 17: MQ12 "heard" through the answers to the device's own writes and
  its downloads: not changed here (guard.rs belongs to the other
  helper), and open.

Seeds of the simulator, replayed with origin/sim-final 86f2462 and this
model (release): 21784, 21973 and 21813 green; 21844 (no `deny-end` in
that adapter) and 21612 (the engine without 84e1758) reported. The lead
then ruled both, and origin/sim-final 42ea2e5 (engine 84e1758, model
81bcd11, the adapter's `deny-end`) passes every judge for 21612, 21655,
21844, 21784, 21813 and 21973 (the lead's replay). Built and pinned
after it: a row may take up what the device's own engine downloaded
and wrote, even under a denial (`sim_21844_*`, failing first on 81bcd11
with the simulator's I3); the folder's row wins once Hearth deleted the
old entry (`sim_21612_*`, which the model already judged so).

Where the model stands: ruled and not built, none. Open: the readings'
edges (note 10); MQ12's "heard" (note 17); the mutants
`reading-crossing-allowed` and `reading-of-any-folder-kind-at-the-end`
(note 13); the limits of 3.4 rule 3 outside a mount's folder on
`nfs` (docs/model.md, "What the model does not cover"). The proof of
record has not run on this head: it waits for the lead's confirmation
of both heads and another review.

## 2026-12-05: the ninth review's findings 3, 4 and 6 (sync-model, branch model-fix-b, for model-fix; not merged)

On 3523fd6. docs/model.md, "The ninth review's findings 3, 4 and 6".
Each test was run first on 3523fd6's sources and failed there; the
twins passed there (logs outside the repository, in the worktree's
.work/logs).

| Finding | Test (failing on 3523fd6) | Twin |
| --- | --- | --- |
| 3: a 403 against held rights owed at a settled point, whatever the listing | `review9_finding_3_*` (2) | `review9_companion_3_*` (also the mutant "a write carried out ending its refusal") |
| 4 (a): a `share-perms` step narrowed to the mounts a device acts on unread | `review9_finding_4_a_rename_the_rights_allow_is_not_undone_unsent` | `review9_companion_4_the_stand_ins_runs_*` |
| 4 (b): an undo judged by where the item ends | `review9_finding_4_a_refused_move_undone_in_two_steps_*` | `review9_companion_4_a_move_refused_twice_*` |
| 6: a quota listing on a 507 true until the retry is due | `review9_finding_6_*` | `review9_companion_6_*` (2; one for the mutant "`quota_told` ended by any request") |

## 2026-12-05 (morning): the eighth review answered; the 403 rules, the unread file and `nfs` built; seed 43 (sync-model, branch model-fix, not merged)

On top of 0ba826b. docs/model.md, "The eighth review's findings; the
rulings of 2026-12-05 built". Each change was run failing first: on the
tests of this commit with the sources of 0ba826b (the checker's files,
or the stand-in's where the stand-in changed), or with the one change
reverted in a scratch copy; both runs' logs are kept outside the
repository.

| Change | Failing first | Test |
| --- | --- | --- |
| review finding 1: case (b)'s I3 allowance by where the request comes from | 0ba826b's check.rs | `review8_a_file_moved_into_the_persons_folder_*`, `review8_the_persons_own_file_*`; allowed twins `review8_companion_the_mounts_own_content_is_sent` |
| finding 2: a 507 ends with an upload carried out in the mount | 0ba826b's listing.rs | `review8_a_507_of_long_ago_*`; control `review8_companion_a_quota_listing_right_after_the_507_is_true` |
| finding 3: twelve companions pin their finding | each target broken in a scratch copy (I8 of a device item Hearth lacks, I4 of a content nobody saved, the settled outcome's I7, untrue listings, the 20988 and 20819 allowances); the old assertions passed under four of those breaks | `ruling_holds_*` (8), `sim_21463_companion_*`, `sim_20988_a_row_*`, `sim_20819_no_trash_is_true_*`, `ruling_companion_a_file_at_a_mounts_place_*`, `plan_ruling_companion_a_kept_creates_*`, `sim_21031_*`, `sim_20983_companion_*` |
| seed 43: no copy of a copy (I9) | 0ba826b's check.rs: 0 findings on the wrong run | `sim_43_*` (2) |
| 403 against held rights, writes | 0ba826b's checker | `ruling_403_*` (2) |
| the same for a move (R18/R46) | 0ba826b's checker | `ruling_403_move_*` (2) |
| a move undone although the read after the 403 confirms the rights | 3f54258's checker; the second 403's allowance by a revert | `ruling_403_move_undone_although_the_read_confirms_the_rights_is_reported` |
| an unread file: no row, `name_clash` beside it, the copy after the read | 0ba826b's checker; 0ba826b's stand-in | `ruling_unread_*` (2) |
| review notes 4, 5, 6 (a crash for the copy's allowance; a kept folder's own row; a folder kept out of an unheld folder) | 2d15e0e's checker | `review8_note_4_*`, `review8_note_5_*`, `review8_note_6_*` |
| the unread file's carry-over under a denied path | 8c07b4a's outcome | `ruling_unread_a_file_under_a_denied_path_*` |
| `nfs`: E36's inversion as the third reading; a folder's delete takes only what its person removed (all volumes) | cdbecaf's checker | `nfs_an_inversion_*`, `nfs_companion_a_folder_with_a_known_child_or_a_child_lost_is_reported` |
| point 3's copy on the device side; a held delete-and-recreate (stand-in and checker) | d2e8cc7's stand-in, and its checker for the old shape | `ruling_holds_point_3_the_file_is_listed_itself_*` (changed as ruled), `ruling_held_delete_and_recreate_*` |
| MQ12 by what the device heard (the lead, 2026-12-05; seed 20619) | b7d62d4's guard.rs | `ruling_mq12_an_approval_holds_until_the_device_hears_of_the_change` |
| the simulator's nfs readings M2, M3 and seed 20711 (M4) | 3523fd6's readings.rs and check.rs | `nfs_a_moved_mounts_folder_*`, `nfs_an_empty_folder_*`, `sim_20711_*` |
| ninth review, finding 1: "the known folder" only on the limits' disks | c2ef67d's readings.rs; limit 3's three conditions each by a revert | `review9_finding_1_*`, `review9_limit_3_*` |
| ninth review, finding 2: case (b)'s move arm by the person's own move | 5db8eb2's check.rs | `review9_finding_2_*` (twin: `review8_companion_the_mounts_own_content_is_sent`) |
| a deny ends (`deny-end`); case (b)'s mount folder where the rows follow Hearth (outside-check b) | 4320d52 (no word; the rule by the root's row) | `a_deny_ends_*`, `kept_share_takes_*` |
| `nfs` and its readings | 0ba826b does not know the volume; with the readings switched off the two reading tests fail | `nfs_*` (3) |

New words: `admin share-perms "<mount>" <bits>`, the volume `nfs`
(neither drawn by the generator, so a seed's run is what it was).

Debug, the test machine, at this commit's tree: fmt and clippy clean;
lib 110, decision_table 92, mutants 57, properties 2 (default seeds),
regressions 634, replay 1, rulings 34 passed. Not run on this head yet
when this entry was written: the release suites and the proof of
record.

## 2026-12-05: where the model stands (sync-model, branch model-fix, not merged; HALF DONE)

The head of the work described in the entries below is e9bb3ff; at it
the property test with its default seeds passed too (2 passed; debug,
the test machine).

Not run on any head since d9009f4: the release suites and the proof of
record (seeds 0 to 53999 with the coverage gate, and the three
determinism pairs). The lead holds the proof back until the rules are
final. A reading of the proof on d9009f4 ran on the bench machine for
seeds 0 to 47999 with one red seed, 21285 (I9), in a scene the
told-by-the-mounts-answer rule has since changed; it was not run again.

Ruled and not built:

- "while a file is unread (the disk refuses the read), Hearth's
  different entry at its name is a listed name_clash beside the file's
  own listing; two listings on one path are two items": the lead's
  scene is a device with its database lost and a file whose read the
  disk refuses (or a program holds open), Hearth holding another
  content at the name; when the read succeeds, equal content is one
  item, different a conflict copy sent and Hearth's file at the name.
- A write refused 403 `no_permission` against rights the device holds:
  the device reads the mounts again at once, one read a refusal, and
  plans on that answer; `read_only` listed for a file whose mount, by
  the last mounts answer the device received, allows the write, with no
  mounts request after the 403, is a finding.
- The volume without birth times ("nfs": ext4's name rules; a flag "no
  birth times, numbers handed back"), on which five readings of a
  mount's folder made again are accepted beside the exact one. The
  model does not know the volume at all and cannot read the simulator's
  scenes that name it.
- Point 3's copy on the device side in the person's-folder shape (the
  lead's decision (1); a patch against d9009f4 is kept outside the
  repository), the delete-and-recreate scene behind a hold, and the
  simulator's seed 43 (a conflict copy of a conflict copy passes I9;
  not looked into).

## 2026-12-05 (early): case (b) of a mount moved onto the person's folder, mounts by what the device was told (sync-model, branch model-fix, not merged; HALF DONE, the proof of record not run)

On top of d9009f4. Rulings quoted in docs/model.md, "A mount synced
here, moved onto the person's folder" and "Mounts by what the device
was told". Reverts as in the entry below (a scratch copy of the tree
with a build of its own, debug, the test machine).

| Change | Reverted | Fails without it |
| --- | --- | --- |
| case (b), stand-in: the hold has the mount's root and the person's folder only | the case's branch in `hold_back` | `seed_21045_case_b_a_synced_mount_moved_onto_the_persons_folder_syncs_through_the_pair` |
| the synced mount's root covers nothing below it | `synced_roots` | both `seed_10299_*` |
| I3 lets the mount's own content through | `from_the_mounts_own_folder` | `seed_21045_case_b_*`, `ruling_holds_point_1_an_edit_*` |
| the place's listings explain the root alone | `holds_the_place_alone` | `seed_21045_companion_*`, `seed_21031_companion_*`, `seed_10299_companion_*`, `ruling_holds_point_1_companion_*` |
| such a mount is no waiting mount | both `!synced_at_old_place` | six `ruling_holds_*` companions (`frozen_share_reported`: no "edit behind a hold") |
| told, stand-in: a share back at its place before the device's next round never left for it | the arm in `tell_share_back` | `seed_113_a_returning_mount_keeps_its_versions` |
| told, stand-in: an untold leave's root is a present mount's | the chain in `mount_roots_as_told` | `seed_20837_a_mount_is_judged_by_what_the_device_was_told` |
| told, history: a removal before the device is told makes the root missing | `believed` in `note_roots_missing` | both `seed_20837_*` |
| told, outcome: a change waits in a departed folder only on a told device | the filter on `departed_folders` | `seed_113_companion_a_second_copy_is_reported` |
| a newly listed departed folder is judged by the folder | the `departed_folder` call in `listed_gone_while_present` | `seed_22635_the_departed_folder_is_where_the_device_knew_it` |
| a told leave ends the removed root's hold, stand-in | the removal after `share_left_on` | `ruling_a_removed_roots_hold_ends_when_the_device_is_told_the_mount_left` |
| the same, history | the removal in `note_told` | that test and its companion |

Assertions changed in older regressions, scenarios untouched, as the
lead's decision requires (listed in docs/model.md): 18 tests of
`seed_14152_*`, `ruling_holds_*`, `review6_finding_2_*`,
`seed_10299_companion_*`.

Run on the test machine at this commit's tree (debug): `ci/cargo.sh
test -p hearth-sync-model --locked --lib --test mutants --test rulings
--test decision_table --test replay --test regressions`: 110, 56, 34,
92, 1 and 584 passed, 0 failed; `ci/cargo.sh clippy -p
hearth-sync-model --all-targets --locked -- -D warnings` and `ci/cargo.sh
fmt --all --check` clean. `--test properties` with its default seeds
passed before the last two changes (the hold's end, the lints) and was
not run again. Not run: the release suites, the proof.

## 2026-12-05: a folder moved into a folder the device cannot hold stays too (sync-model, branch model-fix, not merged)

On top of 28fba8e, by the lead's answer (quoted in docs/model.md with
plan ruling (2)). The regression is the decision-table test
`finding_7_a_device_only_file_keeps_its_folder_when_hearth_moves_it_away`,
whose assertions changed as the ruling requires; at 28fba8e, where only
files stay, the tree it now asserts is not what the merge gives (the
test passed there with the old assertion). Debug, the test machine:
lib 110, decision_table 92, mutants 57, rulings 34, regressions 617
passed; clippy and fmt clean; the property test not run on it.

## 2026-12-05: plan ruling (2) and seed 20983; seed 21031's rows (sync-model, branch model-fix, not merged)

On top of 17432f8; docs/model.md, "A file Hearth moved into a folder
the device cannot hold; the rows of a moved mount".

| Change | Reverted | Fails without it |
| --- | --- | --- |
| the merge keeps a file moved into a folder the device cannot hold | the call of `keep_what_moved_into_an_unheld_folder` | `sim_20983_a_file_moved_into_a_folder_the_device_cannot_hold_stays_and_syncs` |
| its listing on Hearth's path is true by the folder above | `in_a_folder_the_device_cannot_hold` | the same test |
| a folder at a moved mount's new place is not the mount's while the known one is on the disk | `known_elsewhere` and `paired` | `sim_21031_the_rows_of_a_moved_mount_follow_hearth_and_its_folder_does_not` |

Debug, the test machine, at this commit: every target of the crate
passed (lib 110, decision_table 92, mutants 57, properties 2 with its
default seeds, regressions 617, replay 1, rulings 34); clippy and fmt
clean.

On the engine's traces (the simulator's replay with this tree, its
branch at dcceda7): the shrunk scenes of 21031 and 20983 pass. Seed
21045's shrunk scene stays reported and is classed as not the
checker's (told the lead).

## 2026-12-05: plan ruling (1), a kept create whose name Hearth later holds; row B.1's name (sync-model, branch model-fix, not merged)

Row B.1's name: reverted, the stand-in's leaf and the checker's name
test, each alone; both fail
`plan_ruling_an_edit_of_a_gone_entry_goes_up_under_the_files_present_name`.
Debug, the test machine: with plan ruling (1) every target of the crate
passed (lib 110, decision_table 92, mutants 57, properties 2 with its
default seeds, regressions 613, replay 1, rulings 34); with row B.1's
name on top mutants 57, rulings 34, regressions 614; clippy and fmt
clean.

On top of 76e2486; docs/model.md, "A kept create whose name Hearth
later holds". Reverted: the file's joining of its name's clash
(`kept_create` in `resolve_server_clashes`); fails without it:
`plan_ruling_a_kept_create_whose_name_hearth_later_holds`, its
companion and `seed_10299_companion_*` (assertion changed, scenario
untouched).

## 2026-12-05: a refusal's listing by what the device was told; a lost approval (sync-model, branch model-fix, not merged)

On top of 98fdb16; docs/model.md, "A refusal's listing by what the
device was told; an approval lost with the engine". At 98fdb16 the
property test with its default seeds, decision_table and replay passed
(2, 92, 1; debug, the test machine).

| Change | Reverted | Fails without it |
| --- | --- | --- |
| `refused:quota` true by a 507 the device received in the mount | the quota disjunct of `told_refused` | `sim_21301_a_quota_listing_on_another_upload_of_the_same_owner_is_true` |
| a change of a file listed refused waits | `listed_refused` in the outcome | the same test |
| an approval is lost where the device asks again after its engine died | the call of `lose_approval` | `race_an_approval_lost_with_the_engine_is_asked_for_again` |

On the engine's traces (the simulator's replay with this tree, its
branch at 518aac0): crash-approved-01 and -02, place-mount-file,
crash-replace-file-edit-24 and -remake-25, seeds 21301, 21545, 20995
and its scene of a confirmed pause pass.

## 2026-12-05: a file at a mount's place, the crash-replace scenes, seed 20995 (sync-model, branch model-fix, not merged)

On top of 5f8edf2; docs/model.md, "A file at a mount's place; a
conflict copy after a crash; a file renamed out of sync".

| Change | Reverted | Fails without it |
| --- | --- | --- |
| a person's file at a mount's place takes it, stand-in | `a_file` | both `ruling_*a_file_at*` tests |
| the same, the listing's truth | the file's branch in `place_taken` | `ruling_a_persons_file_at_an_arriving_mounts_place_takes_it` |
| a content may stay once where the record did not hold that the file had it | the `excuse` | `race_a_conflict_copy_after_a_download_the_record_did_not_hold_is_allowed` |
| a content Hearth holds outside sync is not retired by a program's write | the `outside_sync` filter | `sim_20995_a_file_hearth_renamed_out_of_sync_keeps_its_content` |

## 2026-12-05: a pause judged by the plan it showed; seed 21407 (sync-model, branch model-fix, not merged)

On top of 73e7fbe; docs/model.md, "A pause is judged by the plan it
showed; a kept folder's row".

| Change | Reverted | Fails without it |
| --- | --- | --- |
| a named count is over also by the plan the pause showed | `by_plan` | `pause_crossings_a_pause_is_judged_by_the_plan_it_showed` |
| a kept folder's stale row does not stand for its old place | `row_of_a_kept_folder` | `sim_21407_a_kept_folders_row_at_its_old_place_is_history` |

`sim_21253_*` passes by the first change (a second mechanism, counting
at the download onto the empty path, was built, found unneeded on the
engine's trace of seed 21253 and taken out again). On the engine's
traces (the simulator's replay with this tree): its scene
`sim-a-confirmed-pause-restarts-the-count-it-names`, seeds 21253 and
21407 pass.

## 2026-12-05: told by the mounts answer alone; seed 21481 (sync-model, branch model-fix, not merged)

On top of 6238383.

| Change | Reverted | Fails without it |
| --- | --- | --- |
| a device is told of its mounts by a `Mounts` answer alone (the lead on seed 20645) | changes and wait answers telling too | `seed_20645_only_a_mounts_answer_tells_a_device_that_a_mount_left` |
| `no_trash` true of a `trashed` removal on a mount without versions (E61; seed 21481, which the entry below wrongly lists as not the checker's) | `trashed_blind` | `sim_21481_no_trash_is_true_of_a_trashed_removal_on_a_mount_without_versions` |

The stand-in reads the mounts (a `Mounts` request) at the start of a
round whenever they changed since it last did. Debug, the test machine,
at this commit: lib 110, mutants 57, rulings 34, regressions 601, all
passed; clippy and fmt clean.

## 2026-12-05: seed 21465 (sync-model, branch model-fix, not merged)

On top of 3f639c7; docs/model.md, "An upload whose answer was lost,
replaced by a backend edit". Reverted: the allowance
(`unknowingly_sent`); fails without it:
`sim_21465_a_conflict_copy_of_an_upload_a_backend_edit_replaced_may_stay`.
Debug, the test machine, at this commit: lib 110, mutants 57, rulings
34, regressions 598, all passed; clippy and fmt clean.

Classed on the engine's traces and reported to the lead as not the
checker's: seeds 21253 (the model counts fifty overwrites where the
pause names fifty-one), 21351 (a denied file's listing replaced by a
pointer), 21407 (the synced tree records a folder where the device
holds Hearth's file) and 21481 (`no_trash` on a removal Hearth reports
`trashed`).

## 2026-12-05: a departed folder watched from the telling answer (sync-model, branch model-fix, not merged)

On top of f888e42; docs/model.md, "A departed folder is watched from
the answer that tells the device".

| Change | Reverted | Fails without it |
| --- | --- | --- |
| R6's watch begins when the device is told | the `told_gone` filter | `sim_21285_a_download_put_in_place_before_the_device_is_told_the_share_left` |
| a root removed before the mount left leaves no folder behind, also after the hold's end | (shown by `seed_7525_a_removed_mount_folder_leaves_no_departed_folder`, which failed with the first change alone) | that test |

The stand-in now shows the answer that tells a device of a leave as a
`Mounts` request of its own, ahead of what the device does about it
(the mutants `i10_takes_a_departed_share_away*` showed the removal a
step before any answer).

Debug, the test machine, at this commit: lib 110, mutants 57, rulings
34, regressions 596, all passed; clippy and fmt clean; decision_table
and replay not run again (nothing of theirs changed).

## 2026-12-05: the pause rule's exception closed; the simulator's seed 21581 and its race scenes (sync-model, branch model-fix, not merged)

On top of c38ebc7; docs/model.md, "Named pause crossings", "A content a
program wrote over" and "A moved mount's folder deleted at its old
place".

| Change | Reverted | Fails without it |
| --- | --- | --- |
| a named count that was not over is not restarted after an outside event either | the `owed` condition put back | `pause_crossings_an_outside_event_restarts_nothing_that_was_not_over` |
| the settled outcome retires the content a program's write replaced | the `retire` | `sim_21581_a_content_a_program_wrote_over_is_not_looked_for` |

| the same for a synced content Hearth's entry still held (seed 21463) | `hearth_has_it` | `sim_21463_a_synced_content_a_program_wrote_over_is_an_edit_of_it` |
| a mount's folder on the disk is known while its synced row has moved ahead of it | `mount_folders` in `removed_mounts` | `race_a_moved_mounts_folder_deleted_at_its_old_place_retires_nothing` |

Run on the test machine at this commit (debug): lib 110, mutants 57,
rulings 34, decision_table 92, replay 1, regressions 594, all passed;
clippy `-D warnings` and fmt clean. The property test was not run on
it.

Seed 21581 was read on the engine's own trace: the simulator's replay
(`replay <file> --model`) run from a scratch worktree of the
simulator's branch with this branch's model in it.

## 2026-12-05 (early): named pause crossings (sync-model, branch model-fix, not merged)

On top of 72f7051. The rule is quoted in docs/model.md, "Named pause
crossings".

| Change | Reverted | Fails without it |
| --- | --- | --- |
| a confirmation restarts only the named counts that were over | the intersection in `Guard::end_approval` | both `pause_crossings_a_count_*` |
| a named crossing under the thresholds is a finding | the finding narrowed back to an empty count | both `pause_crossings_a_count_*` |

The mutant `NamesEveryCount` and its test
`naming_a_count_under_the_thresholds_is_caught` (tests/mutants.rs). The
suites and lints run at this commit are in the entry above's commands;
counts: lib 110, mutants 57, rulings 34, decision_table 92, replay 1,
regressions 587, and `--test properties` with its default seeds: 2
passed, 0 failed (debug, the test machine).

## 2026-12-04 (late night): the simulator's first findings, the seventh review, the reading of the proof (sync-model, branch model-fix, not merged; HALF DONE, the proof of record not run)

On top of the second round (a587e70). Rulings are quoted in
docs/model.md, "The simulator's first full reading and the seventh
review". Each change has a regression that fails without it; the
reverts were run in a scratch copy of the tree with a build of its own
(debug, the test machine), as in the entry below.

| Change | Reverted | Fails without it |
| --- | --- | --- |
| R52's risk follows the entry through its person's unsent rename (quick seeds 20869, 20511) | `outside_change`'s `moved()` | `sim_20869_a_backend_edit_downloaded_over_a_renamed_file_is_r52s_risk` |
| R54 (question M22, closed by the owner 2026-12-04): the risk also where Hearth deletes or trashes the entry (quick seeds 20801, 20577) | `entry_gone` | `sim_20801_a_backend_edit_then_hearths_delete_is_r52s_risk` |
| what was saved into a replaced root's folder leaves the counts at root-back (quick seed 20843) | the drop in `check_versions` | `sim_20843_what_was_saved_into_a_replaced_roots_folder_leaves_with_it` |
| a row written while the root is away is judged by the disk as last seen (quick seed 20988) | `seen_before_the_root_left` | `sim_20988_a_row_written_while_the_root_is_away_records_what_was_read` |
| `no_trash` true of every removal reported `deleted` (quick seed 20819) | the `reported_deleted` disjunct | `sim_20819_no_trash_is_true_of_a_removal_reported_deleted` |
| review 7, finding 1: a moved item is followed only while it is the same item | the two stops in `rows_and_places_when_moved` | `review7_finding_1_a_new_file_at_an_old_place_inherits_no_entry` |
| finding 2, stand-in: row B's folder at a mount's place is the person's | `kept_by_row_b` in `known` | both `review7_finding_2_*` |
| finding 2, checker: the unedited rest may leave a listed folder | the filter in the untouched rule | `review7_finding_2_row_bs_folder_at_a_mounts_place_stays_listed_and_the_rest_leaves` |
| finding 3: an upload is an entry the device made out of that file (`History::went_up_as`), in the rule | the call in `held_edits` | both `review7_finding_3_*` |
| the same in I8's allowance | the call in `moved_into_held_folder` | `review7_finding_3_a_deleted_files_row_is_no_new_upload_of_the_edit` |
| finding 4: `read_only_edit` behind a hold by the carrying row only | `!all.behind_a_mount_hold(path)` | `review7_finding_4_read_only_edit_behind_a_hold_is_judged_by_the_carrying_row` |
| note (a): row A's copy is `read_only_create` | `!row_a_copy` | `review7_note_a_row_as_copy_listed_read_only_edit_is_untrue` |
| note 7: rights at the entry's mount | the entry's path | `review7_note_7_rights_are_judged_at_the_entry_and_at_a_replaced_file` |
| note 7: the right to delete of a move onto an item | that disjunct | the same test |
| finding 5, stand-in: the edit's folder steps aside | the branch (name kept instead) | both `review7_finding_5_*` |
| finding 5, checker: a row in the folder made aside | `in_the_folder_or_one_aside` | `review7_finding_5_the_edits_folder_steps_aside_where_hearths_file_may_not_move` |
| a refused held edit stays listed after its row is gone | `refused_copies.extend(sent.refused)` | the same test |
| the stand-in sends an edit before the moves | the preference | six `seed_*_of_the_reading_on_58d92bf_passes` (24, 3374, 5104, 7394, 9796, 14331) |
| a move's target judged by its place too | `rights_at` | `seed_1048_of_the_reading_on_58d92bf_passes` |
| a file made in a waiting mount's own folder is not point 4's | the exclusion in `made_in_a_moved_folder` | `seed_17438_a_file_made_in_a_waiting_mounts_own_folder_waits_with_it` |

One filter (rows of entries other files stood for) was built for
finding 3 and removed again: with `went_up_as` no regression failed
without it. The second companion asked for seed 20988 is
`sim_20988_companion_a_delete_sent_while_the_root_is_away_is_reported`.

Three older companions changed their construction, not their scenario
(`seed_16900_companion_*`, `seed_20574_companion_*`,
`seed_53875_a_no_trash_rows_place_*`): the ruling on seed 20819 makes
the listing they called untrue true; see docs/model.md.

What ran:

| What | Where | Commit | Result |
| --- | --- | --- | --- |
| the regression file, debug (`cargo test -p hearth-sync-model --locked --test regressions`) | the test machine | the tree of this entry's commit | 575 passed |
| clippy, the model crate, all targets, warnings as errors; `cargo fmt --all --check` | the test machine | the same | clean |
| the reverts above, each with its tests | the test machine, a scratch copy | as each change came | each fails as listed |
| scenarios written by hand for each change (replay, every step printed) | the test machine | as each change came | 0 violations each at the end |
| the whole proof as `.github/workflows/model-proof.yml`, as a reading | the test machine, four runs at a time, from a checkout frozen at 58d92bf | 58d92bf | stopped after ten spans of 27 (the head had moved on): spans 10000, 12000 and 18000 passed; red seeds 24, 1048, 3374, 5104, 6866, 7394, 9796, 14331, 16511 (the stand-in's own panics, and 6866 I10) and 17438 (I10); all ten are regressions now and pass. No determinism pair ran |

Not run on this head: the release suites, the proof of record
and its three determinism pairs. Spans 20000 to 52000 have not been
read on any head of this round.

Not built yet (the rulings are quoted in docs/model.md): the device
side of point 3's conflict copy by the lead's decision (the seventh
review's finding 6); the delete-and-recreate scene; the simulator's
seed 43; the two cases of a waiting mount (seeds 21045, 21031); the
three plan rulings; the rule on named pause crossings.

## 2026-12-04 (night): the ruling's second round and the sixth review (sync-model, branch model-fix, not merged; the whole proof started on this head, not finished)

The lead's second round on "Holds keep names and moves, never unsent
content" and the sixth review's standing findings
(docs/reviews/2026-12-04-model-fixes.md on review-model6). The rulings
are quoted in docs/model.md, "The ruling's second round"; what a runner
must do is in docs/model-needs.md.

Built:

- Point 3 by the plan's permission rows: Hearth's version comes down at
  its name; the edit is a conflict copy, uploaded beside the entry where
  the mount gives the right to create, else on the device only and
  listed `read_only_edit` itself. The copy is the person's file where
  the hold has it.
- Point 4: a file the person made in a folder Hearth moved into a mount
  this device does not sync goes up as new in home.
- Point 5: a file of Hearth's that holds the name of a folder to be made
  steps aside (the plan's row "file and folder").
- Point 6: a file in use behind a hold is listed `in_use` itself; the
  checker no longer excuses an unlisted one.
- `check_held_edits` follows entries, never content.
- Rights: the stand-in's Hearth refuses a write its mount's rights deny,
  and `check::check_rights` reports one recorded as carried out. That
  found four faults: row A's conflict copy uploaded without the right to
  create (now local, listed `read_only_create`); a child renamed inside
  a share after its folder was moved in (order of the stand-in's
  moves); a file uploaded into a read-only share that came back (the
  rights of a create are read by its place too); and the row "file and
  folder" moving Hearth's file aside without the right to delete, on
  which the lead ruled (seed 21452: the folder steps aside under a
  conflict copy's name).
- The sixth review: finding 2's shape A (a synced file moved into the
  person's folder keeps its id and entry); finding 3 (the allowances for
  what waits on Hearth follow the entry); finding 4 (companions pin
  guarantee, text and path); note 6 (the path in NFC).
- `.gitattributes` at the root keeps the chunk crate's copied test data
  byte for byte (that crate is not on this branch; no other hash-pinned
  copied data was found outside crates/core, which this author does not
  open).

The sixth review's finding 5 and notes, answered:

- The record of the commits before this round: bc38c28 does not compile
  (E0597 in outcome.rs, fixed in d596c61); no test named in its entry
  can have run on it. d596c61 narrowed `send_held_edits` to files inside
  the held folder; that narrowing went with 53cd6dc. A bisect over this
  branch must skip bc38c28.
- The mirror record: beside the six files of crates/model that differ in
  comment lines, `.github/workflows/model-proof.yml` differs on the
  mirror's `proof-run` commit (a `push` trigger for that branch, and
  default first and last seeds of 0 and 52000). That file sets the span
  the proof ran.
- docs/model.md no longer says "which `hold_back` already sends as new",
  and "A folder at a new mount's place" (2026-11-29) says what the
  ruling of 2026-12-04 narrows.
- Note 6: fixed, with `review6_note_6_an_edit_under_a_decomposed_name_is_no_delete`.
- Note 8 (`held_files` holds by folder, by content): not changed. A
  narrowing to files whose synced row does not hold their content was
  built and taken out again: no regression failed without it, and no
  trace was found in which the wider set lets a wrong run pass. It keeps
  an allowance alive, it gives none; what it keeps too long is under
  "What is left" in docs/model.md as before (allowances by content).
- Finding 3's wrong run with the very bytes in the waiting item is
  reported as I9, not I7: the content is rightly on Hearth in the
  waiting item's file, so "gone" cannot be asked of it; two files hold a
  content of which one version is left, which is I9's count. With other
  bytes in the waiting item the same run is I7's.
- Note 10 (the bench machine named in older entries of this file and in
  older commit messages): the older entries below are left as written.

Regressions (tests/regressions.rs, at the end; no older scenario
changed, none removed), and the change each fails without. Shown by
reverting one change at a time in a scratch copy of the tree with a
build of its own (the test machine, debug; the first eighteen against
the round's tests, the last three against the whole file):

| Change reverted | Tests that then fail |
| --- | --- |
| Hearth's version restored, the file kept as the copy | `ruling_holds_point_3_corrected_hearths_version_is_restored_at_the_name` |
| the copy uploaded where the person may create | `..._point_3_corrected_the_copy_goes_up_where_the_person_may_create` |
| `read_only_edit` true only where no row may send (checker) | the same |
| the device-only copy stays listed in later rounds | four of point 3 |
| point 4 in the stand-in | `..._point_4_a_new_file_...`, its companion |
| point 4 in the checker | `..._point_4_companion_a_new_file_left_waiting_is_reported` |
| point 5 | `..._point_5_a_file_holding_the_folders_name_steps_aside` |
| `in_use` before the hold (stand-in) | `..._point_6_a_file_in_use_...`, its companion |
| `in_use` kept inside a folder listed once (stand-in) | the same two |
| `in_use` true inside a folder held whole (checker) | `..._point_6_a_file_in_use_behind_a_hold_is_listed_in_use` |
| the checker excuses a file in use | `..._point_6_companion_...` |
| held edits by entry | `ruling_holds_companion_a_second_file_with_the_same_bytes_hides_no_unsent_edit` |
| the content at the person's move kept (rows gone) | `review6_finding_2_...`, point 5 |
| `check_rights` | `rights_companion_a_write_carried_out_without_the_right_is_reported` |
| row A's copy local without the right to create | `row_a_conflict_copy_stays_local_...`, one of point 3 |
| a child's move before its folder's | `ruling_holds_an_edit_against_a_changed_entry_goes_up_as_a_conflict_copy` |
| shape A: a synced item keeps its id | `review6_finding_2_an_edit_in_a_folder_at_a_mounts_place_is_sent` |
| the shut-out mark follows a file's new id | the same |
| finding 3: the allowance by entry | `review6_finding_3_a_deleted_file_brought_back_is_reported_whatever_waits_on_hearth` |
| I8's row of a new entry judged at its place | `review6_finding_2_...`, one of point 3 |
| note 6 | `review6_note_6_...` |
| a create's rights read by its place | `a_create_in_a_read_only_share_that_came_back_stays_local`, seed 35107's two |
| the folder steps aside (seed 21452's ruling) | `seed_21452_ruling_...`, `seed_22805_...` |
| the history forgets move-time rows with the database | `seed_15829_...`, seed 7137's two |

What ran, where, at which commit (the code of 58d92bf; later commits
of this entry change documents only):

| What | Where | On | Result |
| --- | --- | --- | --- |
| `cargo test -p hearth-sync-model --release --locked --no-fail-fast --lib --test decision_table --test mutants --test regressions --test rulings --test replay` | a test machine (arm64) | 58d92bf | lib 110, decision_table 92, mutants 56, regressions 544, replay 1, rulings 34: all passed |
| the same | a test machine (x86) | 067ad89 (one commit earlier) | the same counts, all passed |
| the same, the first run of the round | a test machine (x86) | ee247ee | regressions 536 passed, 6 failed: seeds 15829, 7137 (two) by the history's rows after a lost database; seeds 22805, 35107 (two) by the two faults of the merge the refusing Hearth found. All fixed after it |
| the regression file, debug | the test machine | the tree of 58d92bf | 544 passed |
| clippy, the model crate, all targets, warnings as errors; `cargo fmt --all --check` | the test machine | the tree of 58d92bf | clean |
| 29 scenarios written by hand for the round (replay, every step printed) | the test machine | the tree of 58d92bf | 0 violations each |
| the reverts of the table above | the test machine, a scratch copy with a build of its own | the trees of a4e67a1 to 067ad89, as each change came | each fails as listed |
| the whole proof: seeds 0 to 53999 in spans of 2,000 with the coverage gate, and the three determinism pairs (500 seeds at 0, 17000 and 52000, twice each), the command and variables of `.github/workflows/model-proof.yml` | the test machine (four runs at a time, from a checkout frozen at 58d92bf) | 58d92bf | started; not finished when this was written. Results go into the next entry |

Not run: clippy over the whole workspace (only the model crate
changed). A span of the proof started on a test machine (x86) at
ee247ee and at 067ad89 was stopped unfinished when the jobs moved.

Not built, and what I believe may be wrong (docs/model.md, "What is
left", has the list):

- The conflict copy of point 3 is the person's file where the hold has
  it. The plan says "beside it"; moving the file there would undo the
  move the hold keeps. A runner that does the plan's words literally is
  reported by I10. For the lead.
- Row A's copy without the right to create is listed `read_only_create`
  by this author's reading of "local create in a read-only folder"; no
  row names that copy.
- Point 5, and the ruling on seed 21452, where the last synced path of a
  held edit lies in a share whose rights do not let Hearth's file be
  moved aside: the stand-in sends nothing and the checker reports it.
- An empty new folder in a folder Hearth moved into a waiting mount
  waits (point 4 speaks of files).
- The generator never gives a mount the right to update without the
  right to create, nor delete without create: those rows have written
  regressions only.
- The folder that steps aside in seed 21452's ruling gets a conflict
  name with the time 1970-01-01, a folder having none (as the row
  "folder and folder" already did).

## 2026-12-04 (evening): the lead's ruling on seed 28211, holds keep no unsent content (sync-model, branch model-fix, not merged; the whole proof not run on this head)

The lead ruled on seed 28211 and on the two questions the entry below
left open: "Holds keep names and moves, never unsent content, without
exception", in three points (docs/model.md has the text and how the
model reads it; docs/model-needs.md what a runner must do and record).

Built:

- The checker has a rule of its own for it, `check::check_held_edits`
  (I10), at every settled point: a file behind a hold of a mount whose
  item has a synced row with another content is on Hearth with that
  content, or listed `read_only_edit` itself, or kept back for a reason
  of its own. `read_only_edit` is true of such a file exactly where the
  row that would carry the edit lacks its right, and is the one listing
  that stands inside a person's folder at a mount's place. Before, I1,
  I7 and I8 were said to enforce the principle between them, and two
  runs passed with the edit on the device only: seed 28211's (a pointer
  into the mount excused it) and an edit whose folder Hearth had
  deleted.
- The stand-in's `send_held_edits` is the one path for every held edit,
  no longer for files inside the held folder only (d596c61's narrowing,
  the "keeps waiting" path, is gone). An entry inside a waiting mount
  is never written: the edit goes up as new at its last synced path,
  with the folders of that path made new where Hearth no longer has
  them (points 1 and 2). A row the rights refuse sends nothing and
  lists the file (point 3).
- Three faults of the earlier fix (bc38c28), found by the regressions
  asked for its two untested paths and by probes: the edit of a file in
  a moved mount's own folder was written into the waiting mount (I3);
  the conflict-copy path left the synced row on Hearth's content with
  the file on the edit, so the next round sent the edit over Hearth's
  change (I1, I3, I9); and the rights were read from a context without
  mounts, so that every right was given and an edit was written into a
  read-only share. No checker reports a write a mount's rights refuse
  (a real Hearth answers 403): under "What is left".
- A mutant, `HoldsUnsentEdits` (the reading before the ruling), with its
  test in tests/mutants.rs.

Regressions (tests/regressions.rs, at the end; no older scenario
changed, none removed; `SEED_28211` also stays in seed 21272's family):

| Regression | Companion |
| --- | --- |
| `seed_28211_an_edit_below_a_folder_moved_into_a_waiting_mount_goes_up_as_new` | `seed_28211_companion_the_edit_kept_on_the_device_or_lost_is_reported` |
| `ruling_holds_point_1_what_is_unchanged_below_the_moved_folder_waits_as_before` | the same scenario's shape is 28211's |
| `ruling_holds_point_1_an_edit_in_a_moved_mounts_own_folder_goes_up_as_new_in_home` | `ruling_holds_point_1_companion_the_edit_in_a_moved_mounts_folder_kept_or_lost_is_reported` |
| `ruling_holds_point_1_an_edit_moved_into_the_persons_folder_goes_up_as_new_in_home` | `ruling_holds_point_1_companion_the_edit_in_the_persons_folder_kept_or_lost_is_reported` |
| `ruling_holds_point_2_an_edit_whose_folder_is_gone_from_hearth_goes_up_in_folders_made_new` | `ruling_holds_point_2_companion_the_edit_kept_on_the_device_or_lost_is_reported` |
| `ruling_holds_point_3_an_edit_the_rights_refuse_is_listed_on_the_file`, `..._the_file_is_listed_itself_inside_the_persons_folder`, `..._a_copy_or_a_new_file_without_the_right_to_create_is_listed` | `ruling_holds_point_3_companion_an_unlisted_wait_or_an_untrue_listing_is_reported` (and each of the three runs its own scenario with the mutant) |
| `ruling_holds_an_edit_against_a_changed_entry_goes_up_as_a_conflict_copy` (the conflict-copy path) | `ruling_holds_companion_a_conflict_copy_not_made_or_its_file_gone_is_reported` (also I8's widened row rule: the copy's row with the held file gone is reported) |
| `ruling_holds_an_edit_of_a_deleted_entry_goes_up_as_new_at_its_last_synced_path` (the new-upload path) | `ruling_holds_companion_a_new_upload_not_made_or_lost_is_reported` |

Each fails without its change. Shown by reverting one change at a time
in a scratch copy of the tree and running these tests there (on the
test machine, one focused run each, debug build):

| Change reverted | Tests that then fail |
| --- | --- |
| held edits outside the held folder are sent (d596c61's narrowing put back) | `seed_28211_an_edit_...`, `point_1_what_is_unchanged_...` |
| an entry inside a waiting mount is not written | the three of point 1 and `seed_28211_an_edit_...` |
| the conflict-copy path (bc38c28's put back) | `..._goes_up_as_a_conflict_copy` and its companion |
| the new-upload path (bc38c28's put back) | `..._goes_up_as_new_at_its_last_synced_path`, point 2, the three of point 1 beside 28211, point 3's create rows |
| the mounts' rights read as they are now | the three of point 3 |
| the disk's folder taken over as the new one in home | the three of point 1 |
| the file that became the copy is no newcomer | the two of the conflict copy |
| `read_only_edit` kept inside a folder listed once (stand-in) | `point_3_the_file_is_listed_itself_...` |
| `check_held_edits` | every companion, the mutant's test, two of point 3 |
| `read_only_edit` true of a held edit the rights refuse (checker) | the three of point 3 |
| `read_only_edit` true inside a folder held whole (checker) | `point_3_the_file_is_listed_itself_...` |
| I8's row of the entry a held edit went up as | the two of the conflict copy |

What ran, where, at which commit:

| What | Where | On | Result |
| --- | --- | --- | --- |
| clippy, the model crate, all targets, warnings as errors (`cargo clippy -p hearth-sync-model --all-targets --locked -- -D warnings`) | the test machine, capped | 873ec56 | clean |
| `cargo fmt --all --check` | the test machine | 873ec56 | clean |
| the 17 new regressions with seeds 14152, 21272 and 46119's (23 tests), debug | the test machine, one focused run | the tree of 873ec56 | 23 passed |
| the mutant's test `i10_keeps_an_unsent_edit_waiting_behind_a_mount` | the test machine, focused; and in the suite run below | the tree of 873ec56 less the checker (fails, as it must); the earlier tree (passes) | as said |
| 26 scenarios written by hand for the ruling (replay, every step printed) | the test machine, one focused run | the tree of 873ec56 | 0 violations each |
| the reverts of the table above, one focused run each | the test machine, a scratch copy | the tree of 873ec56 | each fails as listed |
| lib, decision_table, mutants, regressions, rulings, release | the bench machine | an uncommitted tree between e33e0e5 and 53cd6dc, one refactor before this head (it still parted a file from its entry before the merge, a second path that 53cd6dc removed as redundant) | lib 110, decision_table 92, mutants 56, regressions 528, rulings 34: all passed |

Not run on this head by me: the whole suites (lib, decision_table,
mutants, regressions, rulings, the saved-seed replays) in release. The
bench machine was closed to heavy jobs before my run on 873ec56 got its
turn; the lead runs them on the public mirror from the crates tree of
873ec56 (its ci and model-proof runs), and their results are the lead's
to record. Clippy over the whole workspace was not run (only the model
crate changed). No property seed was run on this head, and the whole
proof (seeds 0 to 53999) was not started.

Not proven, and what I believe may be wrong:

- How the ruling's rule behaves over random seeds is unknown until the
  proof runs: `check_held_edits` is new and strict, and the stand-in's
  `send_held_edits` has several branches no seed has yet walked.
- Point 3 against the plan: 3.5's row for an edit of a read-only file
  restores Hearth's version at the name and keeps the edit as a
  conflict copy, listed. The ruling has the file "untouched where it
  is", listed itself. I built the ruling's words (the file in place,
  `read_only_edit`) for a file behind a hold, and left 3.5's row as it
  is elsewhere. If the ruling meant 3.5's row carried out behind the
  hold, the listing would be on the copy instead: for the lead.
- "Exactly two cases" is built for holds of a mount only. A departed
  share's folder (R6: "nothing in it is uploaded anywhere") and the
  plan's other refusals (denied, in use, a refused name, no trash) keep
  an edit on the device as before, each with its own listing.
- "At the file's last synced path": where a file of Hearth's now holds
  the name of a folder of that path, the stand-in sends nothing and the
  checker reports the run. No rule says where the edit goes then.
- A new file (no Hearth entry) made in a folder Hearth moved into a
  waiting mount is not under the ruling's words and still waits.
- A file in use behind a hold waits unlisted, as before.
- No checker judges a write against its mount's rights (docs/model.md,
  "What is left").

Left as it was: scratch probes and the kept folder on the bench machine
are removed; `CONTRACT` is not moved.

## 2026-12-04 (later): the fifth review's findings (sync-model, branch model-fix, not merged; the whole proof on this head to follow)

The fifth review (docs/reviews/2026-12-04-model-delta.md on
review-model5, f854075) judged feaf097..0489620: 1 blocking, 3 must
fix, 5 notes.

| Finding | Fix |
| --- | --- |
| 1, blocking: a correct run of the ruling on a removed mount's folder reported I7 | `check_versions`: content below an item listed `mount_root_missing` may stay on Hearth as below one listed `name_clash` or `device_refused:` (the ruling's "its content stays on Hearth in the share"). Regression `ruling_removed_mount_an_edit_of_a_file_moved_into_it_goes_up_as_new` (the review's probe 5) and its companion (the edit left unsent, unlisted or listed either way, and the edit lost everywhere: reported) |
| 2: seed 14152's acceptance against the principle of 46119 | the lead's ruling of 2026-12-04, "Holds keep names and moves, never unsent content (14152, 46119)", in docs/model.md and docs/model-needs.md. Checker: `local_folders_held` holds content only for `e2ee_required` (contract (p)); a folder at a mount's place holds a delete only; the probe B waiting end none. Stand-in: `send_held_edits` sends the held edit to its entry, as a conflict copy, or as new at its last synced place. Regression `seed_14152_a_held_move_sends_its_edit_to_the_entry` and its companion (`c8` kept on the device only: reported) |
| 3: seed 13874's narrowing had no companion | `seed_13874_companion_the_copy_brought_into_sync_is_live` (the review's probe 6) |
| 4: the proof's mirror commits | recorded in the entry below, with the check that the trees differ from d1222ef and e8850fa in comments only |

The notes:

- 5 (two "same file" tests by content, `a_move_unseen` and `moved_in`):
  kept as they are for now. Both can only under-count versions where a
  second file holds the very bytes, never hide content that ends
  nowhere, as the review found. Following by entry where the trace
  names one (R50) is the better rule; it is under "What is left" in
  docs/model.md.
- 6 (MR2's addition judged only where the pause is owed its due): the
  reason is now written beside the ruling in docs/model.md. An outside
  event between the pause and its confirmation can empty a window the
  pause rightly named, so judging it always would report a correct
  engine.
- 7 (46119 enforced through I1, I8 and I10): the sentence is in
  docs/model.md under the new ruling, which covers 46119 as well.
- 8 (64-bit digests): accepted as they are. They are enough to catch
  nondeterminism. The whole-trace comparison the review prepared
  (`review5_whole_traces_to_files`) remains open.
- 9: recorded. Probes 5 and 6 are now regressions here. Probes 1 to 4
  stay in the review's file.

Open from the review: the revert spot-checks of the regressions, and
the review's own determinism runs on the bench machine, were not run by the
review and are not run here either.

## 2026-12-04: the whole proof clean on d1222ef, sharded (sync-model, branch model-fix, not merged; ready for the delta review)

Continued from 9fc6d37, against the same plan and contract (Hearth
904d7d83, through (s)); `CONTRACT` is not moved here. The proof now runs
sharded: `.github/workflows/model-proof.yml` (34517f6) gives each span of
2000 seeds its own runner on the public mirror, and the three
determinism pairs run apart, compared byte for byte by a last job.

| Seed | Fault | Fix |
| --- | --- | --- |
| 7352 (proof on a3cfe0b) | checker (`outcome::check_versions`) | a file a rename took out of sync is retired once; a later edit or delete of it out there retires nothing more |
| 8451, companion (after 7352's fix) | checker (`LostDisk::update`) | a lost database's file that gives a content life again is allowed on Hearth once, not twice |
| 13874 (proof on ac6f675) | checker (`outcome::check_versions`) | what a rename took out of sync stays retired once across settled points, until it is renamed back into sync |
| 16189 and its family (proof on a3cfe0b) | stand-in (`mass_change`) | a pause during an approval names again only the windows still asked, none its plan left empty |
| 17279 (proof on 333f51e) | checker (`LostDisk::update`) | a lost disk's files outside sync give no content life again |
| 17864 (proof on a3cfe0b) | checker (`outcome::check_versions`) | another person's delete stands through a rename back into sync |
| 26185, 49519 (proof on 869f05e) | checker (`outcome::check_versions`) | a rename out of sync ends the record of what the person made there; renamed back in, the file is a new version (42299's fix had kept the record) |
| 40177, generated whole (proof on 276d118) | checker (mount let go) | a synced file moved into a folder let go at a mount's place is one file, not two |
| 42299 (proof on 333f51e) | checker (`outcome::check_versions`) | what the person made follows their renames |

Each has its regression `seed_<n>_*` and, where a rule narrowed, a
companion. The readings are in docs/model.md ("Readings of the model's
own, from the sharded proof on a3cfe0b"), what a runner must follow in
docs/model-needs.md. There is no trace format change. The commits are
34517f6 to d1222ef, then e8850fa (`crates/model/.gitattributes`: the
Unicode data files stay LF on a Windows checkout, which fixes
`name::tests::unicode_version_is_the_named_one` there; Linux results do
not change).

The proof, GitHub run 47311002077 on d1222ef's crates (proof-run
00ec26a): 27 spans, seeds 0 to 53999, every cell required, all clean,
and the determinism pairs at 0, 17000 and 52000 byte for byte the same
(500 lines each):

How the mirror's commit was matched to d1222ef (the fifth review's
finding 4). The public mirror's filter rewrites the owner's first name
in comments as "Maintainer", so its commits are not Forgejo's. Mirror
commit 00ec26a153cd3d2dda8fe02cc75da9bccbf56169 has `crates/model` tree
125141a against d1222ef's 14d6438; its `cli`, `core`, `desktop`, `ffi`,
`fs`, `remote`, `sim` and `store` trees are identical to d1222ef's, and
it has main's `crates/chunk` besides, which the model does not use.
Compared blob by blob (`gh api
repos/ifedan-ed/hearth-sync/git/trees/<sha>?recursive=1` against `git
ls-tree -r d1222ef:crates/model`), six files differ: src/check/guard.rs,
src/check/tests.rs, src/scenario.rs, src/trace.rs, tests/mutants.rs and
tests/regressions.rs, each in comment lines only (the rewritten name;
`diff` of the fetched file against `git show d1222ef:<path>`). The CI
run 47331518838 ran on mirror commit
01981ede95199351845c5581adcf1e1943da88c3, `crates/model` tree f30da35
against e8850fa's 6ebcc12: the same six files, the same way, and the
other crates' trees identical. Cargo.toml, Cargo.lock and
rust-toolchain.toml are the same on both sides.

| First seed | sha256 of the digests |
| --- | --- |
| 0 | 5f1dbbfd90b560a32d0e4fc133f2510f98e9bcf714da40355e9b027e6e7e2ac4 |
| 17000 | d0417debda59dbd1e6e40a3ad40642f9cd3b1fa539bfed214d5b2e32172d4e39 |
| 52000 | e3c32c36609b4d6b66e617cad6ddc2604b364b8cfbc8aa1629dcab0542b1d591 |

They are the digests of a3cfe0b, on the bench machine and on GitHub alike: the
fixes are in the checkers and the stand-in's judging, not in what the
scenarios generate. CI on e8850fa (run 47331518838): fmt, clippy and the
tests pass on Linux, macOS and Windows.

Open: restores from the trash are not judged; the items under "What is
left" in docs/model.md stand; the chunk crate's Windows checkout is fixed
at merge time.

## 2026-12-03: seeds 46119, 46152, 46812, 47204, 47329, 48046, 50642, 51322, 52513 and 47921, clippy and fmt on 9fc6d37 (sync-model, branch model-fix, not merged; the whole proof on this head to follow)

Continued from 9fc6d37, against the same plan and contract (Hearth
904d7d83, through (s)); `CONTRACT` is not moved here. Clippy (-D
warnings) was clean on 9fc6d37; fmt found the regressions of 40177 and
42228 unformatted, fixed here.

| Seed | Fault | Fix |
| --- | --- | --- |
| 46119 (span 46000) | stand-in (`mounts_waiting_for_a_name`) | the lead's ruling on this seed: a mount waiting on Hearth as `name_clash` is not synced on that device; an unsent edit of a file Hearth moved into it goes up as new in home at its place on the device |
| 46152 (span 46000) | checker (`EntryPlaces::restart`) | an item moved into a folder held whole keeps its places in that folder across a settled point while it waits, so the person's delete of it there is theirs |
| 46812 (span 46000) | stand-in (`hold_back`) | what Hearth adds below a synced item waiting in a departed share's folder stays on Hearth, not written into the folder |
| 47204 (span 46000) | checker (`Guard::judge`) | a count is judged only at a step that adds to it, never again at a later run against its smaller synced tree |
| 47329 (span 46000) | checker (`moved_back`) | an item taken back out of a local folder may go to Hearth's present place of its entry (R18, row C) |
| 47921 (span 46000) | none | passes with 42228's fix, confirmed by replay |
| 48046 (span 48000) | stand-in (`hearth_keeps_nothing`) | a replace on a mount without versions trashes the old content, even after a backend edit made while the file was on a mount with versions |
| 50642 (span 50000) | checker (`outcome::check_versions`) | a device rename into a name outside sync retires what it takes out, as the delete for sync it is (R21 part 2); renamed back out unseen it is live again |
| 52513 (span 52000) | checker (`History::known_folders`) | a mount that leaves takes no folder with it, so deleting the departed folder after the mount came back elsewhere is no `mount_root_missing` |
| 51322 (span 50000) | checker (`outcome::check_versions`) | each device's file moved out of a departed share's folder is one more version, once per file |

Each has its regression `seed_<n>_*` and, where a rule narrowed, a
companion. The ruling is in docs/model.md ("A mount waiting for a name,
and what Hearth moves into it"), the readings under "Readings of the
model's own, from the open seeds of the proof on 054f9a9". What the
simulator must follow is in docs/model-needs.md. There is no trace
format change.

Replays: cargo through the test machine's lane passes MODEL_REPLAY as
`--config 'env.MODEL_REPLAY="../../.scratch/..."' --config
'env.MODEL_REPLAY_TRACE="1"'` (the lane passes no MODEL_REPLAY itself).

## 2026-12-03: seeds 23582, 27120, 40177 and 42228, the lead's addition to MR2 (sync-model, branch model-fix, not merged, in progress: six seeds of span 46000 open, no proof run on this head yet)

Continued from 6bc709f (model code as at 054f9a9). Built against the same
plan and contract (Hearth 904d7d83, through (s)); `CONTRACT` is not moved
here.

| Seed | Fault | Fix |
| --- | --- | --- |
| 23582 (proof on 054f9a9, span 22000) | stand-in (`keep_places_of_holders`) | a row of an item made to keep its name after the merge is synced at its own Hearth place where the name it keeps here is another entry's once the round is done (seed 39393's rule, now also after `hold_back`); 39393's and 36407's fixes stand |
| 27120 (proof on 054f9a9, span 26000) | checker (`check_i8`) | a synced folder Hearth deleted, held on the device for an item in it that points into a mount waiting for the person's folder (another hand's move into it), waits with it, covered by the mount's one listing (the lead's principle on seed 29999; `Listings::holds_a_move_into_a_held_item`) |
| 40177 (proof on 054f9a9, span 40000) | stand-in (`take_mount_places`) | a folder the person makes again at a taken mount place, after deleting the shut-out one unseen, is shut out and listed `mount_place_taken` in its turn (the standing listing no longer passes it over) |
| 42228 (proof on 054f9a9, span 42000) | checker (`outcome`) | a file the person made in their folder at a mount's place is one version when the place lets the folder go (seed 30987's rule, for the folder let go) |
| MR2's addition (the lead) | checker (`check/guard.rs`) | a pause whose crossings name a (side, mount) where the model's own count (before the confirmation, with the plan it let through) holds nothing is reported, where the pause is owed its due |

Seed 23582's cause: the merge (correctly, on its own inputs) moved Lap's
`n1` (entry 1) to `n3` and undid the other two moves; the stand-in's
`hold_back` then held back both items at the refused `n3`, putting entry
1 back at `n1` on Hearth, and `keep_places_of_holders` made entry 8 keep
its device name `n1` and wrote its synced row there. Two rows met at
`n1`, and the one-row-per-path rule of seed 36407 dropped entry 8's, so
after Desk's delete of `n1` the file went up again as new. Regressions
`seed_23582_a_row_kept_under_a_name_hearth_gives_another_is_at_hearths_place`
and its companion (under a name free on Hearth the row stays under the
device's name); `seed_27120_*` with its companion (the waiting item out
of the folder: the folder is reported); `seed_40177_*` with its companion
(the place left empty lists nothing but the mount's missing folder);
`seed_42228_*` with its companion (the file lost without a delete is
reported); unit test
`check::tests::mr2_a_pause_that_names_an_empty_window_is_reported`.

For the simulator (docs/model-needs.md): a pause's `pause_crossings`
must name only (side, mount) windows whose files it counted; one the
model's own count shows empty is a `MassChange` finding at the
confirmation. No trace format change.

The previous driver (`.scratch/runs24`, on 054f9a9, kept job proof15a)
goes on with spans 48000 to 52000 and the determinism pairs. On 054f9a9
spans 24000, 28000 to 38000 and 44000 were clean; 26000 found 27120,
40000 found 40177, 42000 found 42228 (all fixed above), and 46000 found
seven seeds, six of them open (47921 has 42228's shape and should pass
with its fix; to be confirmed by replay):

| Seed | Finding (read from the shrunk scenario and the checker's message; not yet traced) |
| --- | --- |
| 46119 | I1/I2: after a confirmed mass-change pause, Lap's unsent edit of `d19/n53` (`c142`), which the web moved into `Club` (arrived while Lap's own `club` holds the place on APFS, read-only perms), is removed with no copy kept |
| 46152 | I1: under the policy (`e2ee-required on`) Lap moved `d1/d8` into its own refused `d6`, then deleted `d6/d8`: a delete of Hearth's `d1/d8` was sent that the person did not make (the ruling on seed 29999: the move waits with `d6`) |
| 46812 | I10 and I3: Desk moved `d2` into its own `Team (2)/d6` while offline, the share left (R6); the departed folder was changed by a later round, and a row took up `c10` its disk never held |
| 47204 | 3.11: three folders of 60 web files; Desk deleted `d10` and the policy came on: 51 to 60 files removed on Hearth and on Phone-1 without a pause |
| 47329 | I10: on the read-only `Team`, Lap moved `d1` into its own `Team/d10` (listed `read_only_create`) while the web renamed `d1` to `d14`; the listed `Team/d10/d13` left the disk |
| 47921 | I1: as 42228 (a file made in a folder at a mount's place, the share left, the folder deleted) |

Shrunk texts in `.scratch/runs24/seeds/s<seed>.txt` (47204's was
interleaved with the harness's output in the log and was repaired by
hand); replay each with `MODEL_REPLAY=../../.scratch/runs24/seeds/s<seed>.txt
MODEL_REPLAY_TRACE=1` on the bench machine (`cargo test -p hearth-sync-model --release --locked --test replay --
--nocapture` there). Each to be fixed at the root with its regression; then
the whole proof on the final head: `.scratch/runs25/proof.sh <head>`
(it waits for the previous driver to end, drops proof15a, removes the
worktree model-fix-proof15, then runs seeds 0 to 53999 one span at a
time in the one kept job proof16a and the determinism pairs; results in
`.scratch/runs25/done.txt`). It is not running now: a proof on this
head would only find the open seeds again. The bench machine's queue was the
bottleneck this round (jobs of this author waited up to three hours for
a slot).

## 2026-12-02 (evening): the eleven open seeds, MR1 by item, R52 with no exception, the lead's rulings on moves into held folders (sync-model, branch model-fix, not merged, in progress: the whole proof running)

Continued from 98177ec. Built against the same plan and contract (Hearth
904d7d83, through (s)); `CONTRACT` is not moved here. Each fix at the
root with its regression in tests/regressions.rs, a companion where a
rule narrowed; docs/model.md has the rulings ("R52 with no exception but
E61", "A move into a folder held out of sync", MR1 corrected) and the
readings; docs/model-needs.md says what a runner must do.

| Seed | Fault | Fix |
| --- | --- | --- |
| 19132 | stand-in | a departed folder is never another mount's by its place (`share_left_on`) |
| 21008 | checker (`outcome`) | one device's lost database clears nothing of which entries were retired |
| 29999 | both, by the lead's ruling | a parent delete held by a move into a held folder waits with it, listed nothing (`held_for_a_move_out`, `held_back`; stand-in: no `holds_listed` for what a held-whole folder covers) |
| 30987 | checker (`outcome`) | a file the person made in their folder at a mount's place is one version when moved out |
| 36407 | stand-in | a row kept for a listing gives way to the entry Hearth has at its path (`commit`) |
| 37817 | merge | a device's delete never reaches into what waits on Hearth (`keep_what_waits_on_hearth`), and the outcome lets it stay |
| 38177 | checker | a listing holds its item only while the run keeps it for the same reason |
| 38792 | stand-in | a kept `no_trash` item takes no listing at the place it does not go to |
| 39393 | merge | a row kept under another name is synced at Hearth's place where that name is another entry's (`settled_base`) |
| 44307 | checker | a move into a probe B mount folder waits with it (`folders_waiting_with_a_mount`) |
| 5539 | both, by the lead's ruling | `mount_place_taken` read as R-E2EE-MOVE: held whole, no pointers (`folders_held_whole`, `keeps_folder_local`, stand-in `listed_once`, `hold_back`); seed 4299's companion turned (a pointer there is untrue) |
| MR1 | both, the lead's correction | the guard counts by item (`Items`, `ItemNo`): moved-then-removed and replaced-twice (the simulator's quick seed 20619) are one |
| R52 | both, the lead's ruling | equal content elsewhere on Hearth answers only for E61's case (`Removal::on_hearth`, stand-in `hearth_keeps_nothing`) |
| 3498, 1846, 3989, 679 (proof on 308eabe) | stand-in | "the same device under another name" only for what the disk holds throughout (`pull_to_device`, `keep_without_trash`) |
| 2482 (proof on 308eabe) | checker (`outcome`) | a file made under an ignored name and renamed out is one version |
| 899, 1375 (proof on 308eabe) | checker | a person's own unsent file in a removed mount folder leaves with the delete; the start taken in before the first step (`History::note`) |
| 395, 3350 (proof on 308eabe) | stand-in | a newcomer at a probe B waiting end waits, `name_clash` |
| MR-retype-spelling (the simulator) | model (`apply_act`) | a retype takes the act's spelling |
| MR2 (the simulator's quick seed 20619) | both, the lead's ruling | the trace carries the pause's crossings (`DeviceView::pause_crossings`); a confirmation restarts exactly those counts; the stand-in fills them; due-ness stays the model's own count's |
| R1's window (the lead's ruling) | none (already so) | an idle confirm is a no-op: unit test |
| 7119 (proof on 4901640) | stand-in, by the lead's ruling | the web refuses a delete or retype of a mount's top |
| 7525 | both | a removed mount folder leaves no departed folder |
| 4127, 5061 | stand-in | a file moved into a removed mount leaves the device |
| 4783 | checker (`outcome`) | a rename through an ignored name unseen is a move |
| 5539 (shrunk again) | stand-in | no `name_clash` in a moved-in folder's old place |
| 6630 | stand-in and generator | a pause during an approval names its counts too; more confirmation rounds (MR2) |
| 9157, 9276, 14315 (proof on 2380c20) | stand-in | a removed mount has left sync for that device (R21 part 2 by analogy): the merge sees it under an ignored name |
| 14152 | checker (`outcome`) | a probe B waiting mount folder holds what is moved into it |

Proofs this round: on 308eabe, ee6c7cc, 4901640 and 2380c20 each
stopped once it had found seeds (all fixed and in this table). The whole
proof on 054f9a9 (code as at 4aa4a97: the commits since are docs only)
runs on the bench machine, one span at a time in the kept target proof15a
(the test machine's lane only when the bench machine refuses), driven by `.scratch/runs24/resume.sh` and
`spans4.sh` in this worktree, with the proof worktree
../hearth-sync-wt/model-fix-proof15 and results in
`.scratch/runs24/done.txt`. Finished clean (exit 0, 40 of 40 cells):
spans 0 to 20000. Span 22000 failed with one seed, 23582 (I9: `c3` twice
on Hearth), shrunk in `.scratch/runs24/seeds/s23582.txt`, open: on Lap
(APFS), offline, the person rotated `n1` (`c2`), `f6.txt` (`c3`, which
the web renamed `F6.TXT`) and `n3` (`c4`, refused `scan_unavailable`)
through `n5`; Desk then deleted `n1`; Lap uploaded its `n1` (`c3`, entry
8's file, listed waiting at `F6.TXT`) as a new file instead of sending
the waiting move of entry 8, because its synced row for entry 8 was gone
after the round at step 38. Suspect: seed 39393's change to
`reconcile::settled_base` (a row kept under another name is synced at
Hearth's place where that name is another entry's) or the stand-in's
one-row-per-path rule in `commit` (seed 36407); the seed passed on
e31cc8b. The driver goes on with spans 24000 to 52000 and the
determinism pairs, to find any other seed before the fix; after the fix
the whole proof runs again. On an all-clean result: the "ready for the delta review" entry,
then the kept target proof15a dropped, the proof worktree removed,
and the lane's volume hearth-sync-target-model-proof15a removed if it
was made; the earlier volumes hearth-sync-target-model-proof15a/-b on
the test machine are to be removed too.

Open: the lead's addition to MR2 (a pause that names a (side, mount)
whose count the model shows empty is reported), for the round after this
proof. After the proof: the "ready for the delta review" entry only on
an all-clean result, then remove the proof worktree and its two volumes.

## 2026-12-02 (later): the proof's older seeds, the lead's rulings on a mount's folder, MR1 and seed 10749 (sync-model, branch model-fix, not merged, in progress: 11 seeds open, no proof run yet)

Continued from 7c9d85e. Built against the same plan; the contract
through (s) (Hearth 904d7d83), noted in docs/model.md; `CONTRACT` is not
moved here. Each fix at the root, with its regression in
tests/regressions.rs and a companion where a rule narrowed; docs/model.md
has the rulings ("A mount's folder removed or moved on the device",
"The refusal that decided", "MR1") and the readings ("Readings of the
model's own, from the proof on e31cc8b").

| Seeds | Fault | Fix |
| --- | --- | --- |
| 10299, 17438, 37640, 9865 | stand-in | probe B: what is in the mount's own folder, kept where the device knew it while the mount waits, waits with the mount (`hold_back`: the waiting ends; a device-side ancestor held whole covers the merge's listings) |
| 27879, 43461, 35929 | both, by the lead's ruling | a mount's folder deleted or made a file is never sent; `mount_root_missing` on Hearth's root; what the person puts at the place is theirs (`mount_place_taken`); `check_mount_roots` (I3 for any delete or move of a mount's root, I10 for the listing); the stand-in's `roots_missing`; windows not exact (`outcome::mount_folder_replaced`); a held delete outlives a settled point in `check_mount_moves` |
| 22635 (existing regression) | both, by the lead's ruling | a mount's folder renamed or moved is never sent: a pair, `other_name` on the device's folder, `mount_root` on Hearth's root, content syncing through it (`reconcile::Listing::MountRoot`) |
| 38581 | checker | an upload into a moved mount's new place is judged only while the mount is still there (a restore put it back) |
| 38558 | stand-in | a folder refused `e2ee_required` at a returning share's place is judged as a folder at a mount's place |
| 41927, 38834 | checker | a rename out of a name outside sync is a creation (R21): one more version a person made (I9) |
| 10749 | stand-in, by the lead's ruling | the listing names the refusal that decided: the create's `e2ee_required` answer, ahead of a path refusal Hearth took up later |
| 33687 | stand-in | a mount's place compared exactly for Hearth's pointer (`keep_places_of_holders`) |
| 35107 | checker | a lost database forgets which folder a mount left behind (Q1) |
| 36603 | checker | a departed folder moved away before the share left outlives the share's return at its old place (Q3) |
| MR1 (the simulator's scenario) | both | the guard counts each file once, by its path (`Counted`, `MassCounts`); seed 1343's regression gains two edited files to keep its point |

Trace and format changes for the simulator (docs/model-needs.md): two
listing codes on Hearth's side, `mount_root_missing` (the mount whose
folder the person removed, at its root's place, wherever it moves) and
`mount_root` (a mount's root whose folder the person moved; the device's
folder lists `other_name:<Hearth's place>`). A runner never sends a
delete, move or change of kind of a mount's root, nor a move onto a
mount's place.

Open, each to be traced and fixed at the root with its regression
(shrunk texts in .scratch/runs19/seeds/s<seed>.txt, replay with
`MODEL_REPLAY=/src/<file>` and `MODEL_REPLAY_TRACE=1`, test `replay`):
19132 (R6: a mkdir sent into a departed `Team (2)`'s folder), 21008 (I9),
29999 (I10 `holds_listed` on Hearth after a move out and a delete under
the policy), 30987 (I1), 36407 and 37817 (I3), 38177 (I10 `in_use` with
an edit after rename), 38792 (I10 `other_name` to a reserved name
`COM1` on FAT), 39393, 44307, 5539 (I8).

Then the whole proof (`.scratch/runs19/spans.sh`, with a proof worktree
and volumes of its own, removed after), and the "ready for the delta
review" entry only on an all-clean result.

## 2026-12-02: the fourth review's findings and the lead's rulings of 2026-12-02 (sync-model, branch model-fix, not merged, in progress: the proof is not clean, 26 seeds open)

Continued from feaf097. Answers docs/reviews/2026-12-01-model.md on
origin/review-model4 (d5d3307). Built against the same plan and contract
as before (Hearth main; the contract through (q), cf74324b); `CONTRACT`
is not moved here. The lead's two rulings on note 12 are in
docs/model.md ("Probe C" and "NTFS and a file in use").

| Finding | Fix | Test |
| --- | --- | --- |
| 1 (blocks): a mount's folder known by the mount | `History::knows_folder` (by the folder: begun where the synced tree comes to hold the root, followed through moves on the disk, ended when the disk loses it, a lost database, a confirmed replaced root) and `History::folder_stands_for` (the folder a synced row was made for, for R42's holder); the device end of a pair whose Hearth end is the moved mount's root waiting is true (probe B); a window whose device holds another folder at a mount's place is not exact (`outcome::mount_folder_replaced`, probe C) | `review4_finding_1_probe_a_*`, `review4_finding_1_probe_b_*` (both ways), `review4_probe_c_*` and its companion |
| 2 (blocks), seed 53819 | the stand-in ends a departed folder's listing at its person's act on it or above (`let_go_of_departed_moved`); probe A's merge came from the same stale listing | `seed_53819_a_deleted_departed_folder_is_listed_no_more` (also moved away) |
| 2, seed 52979 | R16/R21 win: `History::departed_folder` stops at a name outside sync; the stand-in lists no such folder | `seed_52979_*` and its companion |
| 2, seed 53875 | the `no_trash` truth rule looks for the row at the device's own place as well as through the pair | `seed_53875_*` (companion: a content Hearth kept) |
| 3: (q)'s reset by acts inside | only an act at the folder or above (a copy's target only) resets | `review4_finding_3_*` (probes E, E2; the move away and back companion); kills K7 |
| 4: listed once | any listing inside a folder listed `e2ee_required` or `no_longer_shared` is untrue (`Listings::inside_folder_held_whole`); the stand-in lists only the folder (`listed_once`) | `review4_finding_4_*` (probes D, E3, and R6) |
| 5: the retry after a listing of home | tests only | `review4_finding_5_*` (lost database, restore, expired cursor; one accepted, two reported); kills K4, K5 |
| 6: R6's watch | starts from `History::departed_folder`'s places | `review4_finding_6_probe_j_*` |
| 7: the name refusal both ways | `e2ee_refused` false where Hearth refuses the name | `review4_finding_7_*` (probe F; the skip held where an engine sent the create); kills K13 |
| 8: K9, K11, K18 | tests | `review4_finding_8_k9_*`, `review4_finding_8_k11_*`, `review4_finding_8_k18_*` |
| 9 | the E35 paragraph moved back onto `waits_for_remove` | |
| 10 | the quotation in docs/model.md made to read as said; observation.md is the engine's file (its words `e2ee_required` and `mount_place_taken` still wanted there) | |
| 11 | test of the allowance's end | `seed_33273_companion_the_allowance_ends_once_the_folder_went_up` |
| 12 | the lead's rulings built: probe C (above) and NTFS in use (a refused folder move counts for its files in use; Hearth's end of the waiting pair is truly `in_use`) | `ruling_in_use_*` (both outcomes accepted; the file changed or lost reported) |
| 13 | `expect` with its reason in the fifth stream; check.rs not split (a move of 470 lines with no change of behaviour, left for its own commit) | |
| 14 | unchanged: the statement says exactly what is judged | |

The generator's fifth stream also makes probes A, B and C
(`mount_folder_made_again`, `move_a_mount` onto a person's folder).

Trace format for the simulator (docs/model-needs.md): a refused move of
a folder holding a file in use is `EngineAction::DiskRefused { path:
<the folder>, reason: "in_use" }`, counted for every file in use in it;
the device lists the folder `other_name:<Hearth's place>` and Hearth's
folder `in_use`.

Mutants: the review's K4, K5, K7 (now the reverse: the wider reset put
back), K9, K11, K13, K18 and six of this round's own (knowledge kept
after the folder left the disk; the synced-row identity dropped; the
listed-once rule dropped; the R6 watch at Hearth's place only; the name
refusal dropped from `e2ee_refused`; the `no_trash` row at the device's
place dropped) are each caught by the new tests.

Also folded in, from the lead on 2026-12-02 (docs/model.md has each in
the lead's words): contract (r) at 48b8c555 (nothing in the model relies
on the restored name; docs/model-needs.md says what a runner adding a
trash restore needs); the simulator's quick seeds 20055 (a lock below a
folder), 20137 (an R-E2EE-MOVE item Hearth deleted), 20377 and the Q1
wording (any item the mount lacks, an empty folder too, and names below
the place compared exactly: seed 7137's reading withdrawn, its seed kept
with the new outcome) and seed 7122 (R52 widened; the model already
judged by the content Hearth kept). Commits 74b7b45, 1b9ad08, e4969ea,
e31cc8b, 7326fa1, 6aadc38.

The proofs this round:

- On 74b7b45 (stopped for the rulings): spans 0 clean, 2000 failed 2599
  and 2634 (R6 by Hearth's place for a person's folder the mount was
  moved onto), fixed in e4969ea.
- On e31cc8b (`.scratch/runs19/spans.sh`, seeds 0 to 53999; stopped
  after span 44000): 0, 2000, 12000, 14000, 22000 and 24000 clean; 30
  failing seeds in the rest. Their shrunk texts were replayed on feaf097
  (the head the fourth review judged) and on this round's head: 27 of
  them fail on feaf097 as well, faults older than this round that the
  generator's new cases (probes A, B, C) and the new spans reach. Fixed:
  the three that were this round's own, 43047 and 28892 (6aadc38:
  Hearth's pointer into a folder listed once) and 29936 (6aadc38: a
  replaced root comes back with its departed folders), and one older,
  7452 (7326fa1: a folder deleted by itself and then with a folder above
  it, unseen between, holds R8 as a file does).

Open, each to be fixed at the root with its regression (shrink with
`MODEL_FIRST_SEED=<n> MODEL_SEEDS=1 MODEL_REPORT_EVERY=1` on 6aadc38):

- Probe B's shape (a mount moved onto a folder the person made
  offline: the mount's folder kept at its old place while the mount
  waits): 10299, 17438, 37640, 9865 (I10, `read_only_create` inside the
  kept folder untrue), 35929 (I10, Hearth's `mount_place_taken` after
  another device retyped the folder), 38558 (I10, with the encryption
  policy), 27879, 43461 (I1, `check_mount_moves`: the kept folder's
  delete read as a delete of the moved mount's entries), 38581 (I9, an
  upload into the moved mount).
- Probes A and C's shapes and R6: 33687 (I10, a case variant `team` of
  home beside the mount's folder made again, HFS+), 35107 (I10, a share
  that left and came back, a lost database, a delete behind Hearth's
  back), 19132 (I10, a create sent into a departed share's folder),
  36603 (I10, `.htaccess` listed `no_longer_shared`).
- Contract (p): 10749 (I10, a refused `virus` path on a folder refused
  `e2ee_required`).
- Others: 21008, 38834, 41927 (I9), 29999 (I10 `holds_listed`), 30987
  (I1), 36407, 37817 (I3), 38177 (I10 `in_use`), 38792 (I10
  `other_name` to a reserved name), 39393, 44307, 5539 (I8).

Then the whole proof again on one head (`.scratch/runs19/spans.sh`:
seeds 0 to 53999 in 27 spans with the coverage gate, determinism pairs
0, 17000 and 52000), and the "ready for the delta review" entry only on
an all-clean result. The proof worktree and its two volumes, and the
worktree and volume used to replay on feaf097, are removed.

## 2026-12-01: the proof's seeds after the third review, the clean proof on 7211042 (sync-model, branch model-fix, not merged, ready for the delta review)

Continued from af99e25. Ready for the delta review: the whole proof on
7211042 is clean (the last paragraph of this entry).

What changed since af99e25, each seed fixed at the root with its
regression (tests/regressions.rs, tests/rulings.rs, tests/decision_table.rs,
src/check/tests.rs) and a companion where a rule narrowed; docs/model.md
has the readings ("Readings of the model's own, from the proof on
af99e25", "R-E2EE-MOVE", "The name refusal wins"):

- The proof on af99e25 (spans 0 to 15999), 47 seeds: 5cfde52.
- The proof on 5cfde52: 64bd5fa (17014, 17825, 16178) and 8a37b8e (the
  lead's R-E2EE-MOVE and about 25 seeds in 9 families; R18 in the merge,
  seed 20841).
- The proof on 8a37b8e: fac59b4 (3272 second shape), 860b987 (14398),
  8fc8ab3 (16717, 17014 second shape, 33273).
- The simulator's listed failures (26f1ec1): R21 test (c) was a model
  fault, now fixed; MQ3 needs the new word `admin share-top-rename`
  (docs/model-needs.md), and the simulator has to record it; MR16 is an
  engine fault (it lists an HFS+ NFD name `not_nfc` instead of
  normalising it; the right reason is `too_long`). Reported to the lead.
- The proof on 914c1b5 (runs16): 15 of 17 spans clean, both determinism
  pairs the same (366ed691..., 6d08fdae...); seeds 28085 and 32975
  (third shape) fixed in 7211042.

The clean proof, on 7211042 (every span built from that one committed
head, in a worktree of its own, two build volumes;
`.scratch/runs17/spans.sh`, `MODEL_REQUIRE_CELLS=1`): seeds 0 to 33999,
34,000 scenarios, 12,044,809 steps checked, 150,083 settled points
(57,130 against the exact outcome), 6,357 removals passed as R52's
accepted risk, no failing seed; every one of the 17 spans of 2,000
reaches the 40 cells of the decision table (40 of 40). Longest run:
5,563 steps (seed 4483). Determinism (I13): seeds 0 to 499 and 17000 to
17499, each in two processes, the digests the same (seeds 0 to 499:
366ed691cb7834edc5afbae4fa926882f2a63489b36a45c13f9fe6e169c697db; 17000
to 17499: 6d08fdae89160470ff76296a415de29dd22ac948fc1f7f510ed86ed4381a697a;
both unchanged from the proof on 914c1b5). The proof worktree and its
two volumes are removed.

## 2026-11-29: the third review's findings (sync-model, branch model-fix, not merged, in progress)

Continued from 44043fa. Answers docs/reviews/2026-11-29-model.md on
origin/review-model3 (341d3fc). Built against Hearth main: the plan as
before (51f503fc with 517c4d97, 6ed0732a, c609e721, 79c1a8ac); the
contract through (o) (f6fb4f35), (p) (4a7f1208) and (q) (cf74324b). `CONTRACT` is not moved here.

| Finding | Test |
| --- | --- |
| 1 (blocks), seed 32831: a removal the device still holds back at a settled point (its row there, the item or something in it listed) stays the person's after it (`check_folder_deletes`, `held_back`) | `seed_32831_a_held_delete_outlives_the_settled_point`; companion `seed_32831_companion_a_delete_nothing_held_is_reported` |
| 2 (blocks), seed 33940: each entry's item is followed on the disk from its synced row through every move on the disk once, the person's and the engine's; a row the engine records adds its own path (`EntryPlaces`) | `seed_33940_renames_are_not_replayed_over_rows_already_moved`; companion `seed_33940_companion_a_folder_the_person_kept_is_reported` |
| 3 (blocks), seed 32975: R8 keyed by the item's entries, not its content (`item_places`); the moved file's content may stay once per move | `seed_32975_r8_is_keyed_by_the_item_not_its_content`; companion `seed_32975_companion_the_deleting_sides_own_move_earns_no_r8` (also finding 10: kills M2) |
| 4 (blocks) and Q2: `place_taken` compares a mount's place exactly (NFC; contract (o)); a folder whose synced row names an entry Hearth has holds its name by R42; the stand-in the same | `review3_finding_4_a_home_folder_differing_in_case_keeps_its_name` (both ends untrue), `review3_q2_a_new_folder_differing_in_case_goes_up_into_home` |
| Q1: a folder whose every file equals the mount's is the mount's; one with a file of its own takes the place, also after a lost database; a device knows a mount's folder until it loses its database (`History::knows_mount`), a restore's resync keeps that | `review3_q1_after_a_lost_database_an_equal_folder_is_the_mounts`, `review3_q1_after_a_lost_database_a_folder_with_its_own_file_is_listed` |
| 5 (blocks): `check_mount_place_taken` judged from the trees: nothing sent into the mount (I3, any write and any upload: also M3), and the folder listed by the settled point (I10) | mutant `i3_merges_a_persons_folder_into_an_arriving_mount` (`MergesFolderIntoArrivingMount`); `review3_finding_5_an_unlisted_folder_at_a_mounts_place_is_reported` |
| 6 (blocks) and Q3: R6's departure, return and watch, and the settled outcome's departed shares, keyed by the mount's identity (`MountView::id`, a trace change: docs/model-needs.md); the stand-in takes back only the folder that very mount left, at the place it is back at | `review3_finding_6_another_mount_at_a_departed_folder_is_something_else` and its companion; `review3_q3_a_departed_mount_returns_at_another_place` and its companion |
| 13, M7: the truth rule of `no_longer_shared` alone | `review3_m7_no_longer_shared_needs_a_mount_that_left` |
| 7, MQ12: an approved loss must have been due when the pause was shown (on the disk, the entry gone from Hearth or holding another content then; on Hearth, the row gone or changed on the disk then) (`approved_loss`) | `review3_finding_7_an_approval_covers_only_the_plan_shown` (probe p4) |
| 13, M4: an approved item another side moved away and back since the pause counts afresh | `review3_m4_an_approved_item_moved_by_another_counts_afresh` (both ways) |
| 8: a mount's change of path, `admin mount-move <mount> <to>` (a format change), and a web rename of a mount's top: the stand-in's mount follows its root; `check_mount_moves`: no delete of the mount's entries, nothing of it sent again | `review3_finding_8_a_mount_that_moves_is_followed` (probes p5, p5b), `review3_finding_8_companion_a_moved_mount_is_not_deleted_or_sent_again` |
| 9, M1: the content condition of Remove | `review3_finding_9_*` |
| 10, M2: R8 only for another side's move | `seed_32975_companion_the_deleting_sides_own_move_earns_no_r8` |
| 11, plan 3.10: the watch of a file in use ends only at the person's act or `in-use-end`; an engine step that takes it away or moves it is reported (`check_in_use`, `History`) | `review3_finding_11_a_download_into_a_file_in_use_in_two_steps` (probe p6, both shapes) |
| 12: the generator's fifth stream: a third share `Team (2)`; home at a mount's name (both spellings); a device's folder at an arriving mount's place made offline; `admin mount-move`; a departed `Team (2)` meeting `Team`; the encryption policy | generator `mount_rulings_and_contracts_o_and_p_are_generated` |
| Contracts (p) and (q) (cf74324b) and the lead's rulings (listed once, as the folder; one retry per policy item or listing of home; synced once lifted): `admin e2ee-required on|off` (a format change); the stand-in refuses a plain top folder once, keeps and lists it `e2ee_required`, never sends it again; `check_e2ee_refusals` (I7); the listing's truth (`listing::e2ee_refused`) | `contract_p_a_plain_top_folder_is_refused_kept_and_not_sent_again`, `contract_p_companion_a_repeat_or_a_missing_listing_is_reported` |
| A span of 2,000 seeds on this work, before the proof: seeds 1553, 1367, 532 (I2, stand-in: it held a file in use by its old path after its own engine moved the folder above it, and downloaded into it; it now follows its engine's folder moves); 173, 1741, 833 (I10, I8: a move into a top folder refused `e2ee_required` waits with it; Hearth's pointer is true through the folder's listing, as for M21; a row stands for its entry through a pair at the entry's present place); 1001, 1938, 1971 (I3, a checker fault: epochs judged by the mount's identity, not its place); 1938 (I1, a checker fault older than this work: a content the departed share never took away is retired by the person's edit in its folder, `kept_for_return`); 182, 428, 660, 1377, 1461 (I10, stand-in: no create of a top folder outside sync under the policy); `place_taken` read the place below a folder of every path (a panic) | `seed_1553_*`, `seed_1367_*`, `seed_532_*`, `seed_173_*` and its companion, `seed_1741_*`, `seed_833_*` and its companion, `seed_1001_*`, `seed_1938_*` and its companion, `seed_182_*`, `review3_place_taken_*` (both ways) |
| Notes: 14 (the header names (o) and (p)), 15 (the three comments), 16 (the guard is `check/guard.rs`; the place bound once), 18 (MQ10's bound counts only files that differ from Hearth's at their path), 19 (docs/model-needs.md: what a runner's server keeps) | |

Format and trace changes for the simulator (docs/model-needs.md):
`MountView::id` (the mount's id, storage and root as one value); the
scenario words `admin mount-move <mount> <to>` and `admin e2ee-required
on|off`; a write refused `e2ee_required` is `Outcome::Refused(403,
"e2ee_required")`, and the folder is listed `e2ee_required` once, as the folder; an `admin e2ee-required`
step that changes the policy is the home feed's policy item (contract
(q)), on which each refused create is tried once more.

## 2026-11-29: the second review's findings fixed, plan 3.10 and 4.3, the lead's rulings in full, MQ12, mount_place_taken and contract (o), the clean proof on 4bb4dde (sync-model, branch model-fix, not merged, ready for a second look)

Continued from 0322205. Answers docs/reviews/2026-11-28-model.md on
origin/review-model-2 (8040700). Built against Hearth main: the plan at
51f503fc with 3.4 rule 3 (517c4d97), R1's quiet day (6ed0732a), 3.10's
file in use (c609e721) and 4.3's moves between mounts (79c1a8ac); the
contract through (m) (8cf3ad8e). `CONTRACT` is not moved here.

| Finding | Commit | Test |
| --- | --- | --- |
| 1 (blocks), seed 16134: the stand-in put two items at one name on a FAT disk (a rotation of three names through a place the disk denies); an item made to keep its name on the device holds it in turn (`keep_places_of_holders`) | 910f5e0 | regressions `seed_16134_a_rotation_through_a_denied_place_keeps_one_item_per_name` |
| 2 (blocks), seed 16281: a rename after a lost database brings the old name back (I12); the checker counted only files at their old path; a file moved away before the engine acted again lets Hearth's file at the old name stay beside it, once per move (`outcome::moved_after_loss`) | b5a828c | `seed_16281_a_rename_after_a_lost_database_brings_the_old_name_back`; companion `seed_16281_companion_without_the_rename_a_third_copy_is_reported` (also a fourth copy with the rename) |
| 3 (blocks), seeds 16714 and 16900: the stand-in asked what Hearth kept by the merge's own id of an item under an ignored name (`Dev::entry_of`); and (16900, a checker fault found beside it) the way back from a `no_trash` item to its row did not cross the engine's own move of a folder above it (`History::note_engine_moves`, read from a step whose one change is a move) | 64aa597, b19323e | `seed_16714_what_hearths_versions_kept_is_not_listed_no_trash`, `seed_16900_a_no_trash_file_is_followed_through_the_engines_move_of_its_folder`; companion `seed_16900_companion_a_no_trash_listing_hearth_kept_is_reported` |
| 4 (blocks): a Remove answers only an item listed `no_trash` on a device without a trash when pressed, with the content it held then (`check::removable_items`; the stand-in the same) | 90d2686 | `review2_finding_4_a_remove_on_an_unlisted_item_excuses_no_unlink` (both ways) |
| 5 (blocks): R8's allowance once per move of the content out of the deleted folder by a person of another side, since the last settled point (with 14383's observation rule as before) | 5a41653 | `review2_finding_5_r8_needs_a_move_out_of_the_folder` (both ways), `review2_finding_5_r8_lets_the_moved_item_stay_once` |
| 6: MQ10 one copy per losing version: per device and content at most as many copies as the disk held files of it when the step began | f8f00c8 | `review2_finding_6_mq10_one_copy_per_losing_version` |
| 7: an approval ends at another device's write that changes Hearth (an outside event for every other device); the stand-in the same (the mutant `TakesConfirmationAhead` now keeps its approval across it too) | 1a1568a | `review2_finding_7_an_approval_ends_at_another_devices_write` (inside the approval and after a settled point); `seed_3588` gains Lap's answer to the pause this now brings, as its comment says |
| 8: only a `mass_change` pause's confirmation opens an approval; a root or instance confirmation is an outside event (checker and stand-in) | 1a1568a | unit `r1_a_confirmed_root_pause_approves_no_mass_change` |
| 9: the guard counts per path on the disk and per entry on Hearth, never netted across paths (`check/disk.rs`: `disk_change`, `disk_losses`, `hearth_losses`); a loss into the temporary place counts when it leaves it other than back to a real name; one visible disk change per engine step is a runner rule (`check_one_disk_change_per_step`); the stand-in makes its rounds step by step (`move_stages`, `fill_stages`, `adopt_folders`) and counts its own recorded steps with the checker's function (`files_changed_at`), at each step's time (note 18), with `CheckConfig::plan_defaults` and `QUIET_DAY_US` (note 19) | b19323e | `review2_finding_9_sixty_overwrites_beside_sixty_copies_pause` (Lap pauses; the round in one step is the runner's slip and sixty unasked overwrites); unit tests in `check/disk.rs` |
| 10: R6's watch ends only when the person deletes the folder, moves it away or makes it a file, or the share returns | 7ec0313 | mutant `i10_takes_a_departed_share_away_after_an_act_inside_it` |
| 11: plan 3.10, file in use: `fault <d> in-use <path>`, `in-use-end`; `EngineAction::DiskRefused`; listing `in_use` true after two refusals, explaining both sides and R44's folder; the slow retry allowed (a download and the refusal are one attempt); no download into a file in use (`check_in_use`, I2); generated from a third stream; the stand-in holds the file back, refused twice | 7ab82e0, d974075, ae4ebdb | `review2_finding_11_*` (five: the listing after two refusals and the wait, one refusal untrue, a download into it, the slow retry once and twice, R44); generator `files_in_use_are_generated_and_let_go`; seeds 82, 2175, 2774, 2222 of the runs (a file is in use only while the disk has it, and a root away hides it) |
| 12: the nightly runs the model with `MODEL_REQUIRE_CELLS=1`, a new span of 2,000 seeds each night | eeaa714 | (.github/workflows/nightly.yml) |
| 13: plan 4.3: `MountSpec::kind`, `MountView::kind` (the contract's kind; scenario format 2, `kind=`; version 1 still read, all primary shares); `check_moves_between_mounts`: both epochs on a move between primary mounts, no move by id to or from external storage, no delete of an entry the person moved across primary mounts while that mount is there | d974075, ae4ebdb | unit `plan_4_3_a_move_between_mounts` (both epochs right; a copy and a delete reported; external by kind reported; no trash and no versions is no external storage); `m_412_epoch_only_for_a_stale_epoch_the_write_named` reads 4.3; seed 3430 |
| MR-E46 (the simulator's E46): a folder Hearth renames out of an ignored name comes down; the exact outcome's synced tree leaves Hearth's ignored entries out | 0211a43 | rulings `sim_e46_a_folder_renamed_out_of_an_ignored_name_comes_down`; companion `sim_e46_companion_a_renamed_out_folder_left_on_hearth_is_reported` |
| Seed 2561: the stand-in lets go of a file in use at its person's act that leaves its path empty, as the checker does (`let_go_of_files_gone`) | f6a946b | `seed_2561_a_file_moved_to_the_place_of_a_file_in_use_is_not_in_use`; companion `seed_2561_companion_the_newcomer_listed_in_use_is_reported` |
| The simulator's words `root-vanish-at` and `edit-after-rename`: I6 judges the engine's local picture in a step the root went in; I1 and I2 a program's write under the temporary name; generated from a fourth stream | 396aae3 | mutants `i6_reads_a_root_that_vanished_during_a_scan_as_empty` (`MissingRootAsEmpty`), `i1_removes_a_temporary_file_unchecked`, `i2_removes_a_temporary_file_unchecked` (`RemovesTemporaryUnchecked`); rulings `sim_root_vanishes_during_a_scan`, `sim_edit_after_the_move_to_the_temporary_name`; `words_seed_*` |
| MQ12 (the lead, 2026-11-29; the simulator's quick seeds 23, 61, 85, 99, 119, 163, 165): a confirmation approves exactly the plan it showed, item by item (`check::approved_loss`, `ApprovalWatch`: entry, content and place, changed since by nobody but the device's own engine), through unrelated writes, another device's among them; a removal or overwrite outside it, or of an approved item changed since, counts afresh; the approval ends only at the settled point or the next confirmation; the mounts and sides it named are read when it ends, and its steps judged then. Readings of the model's own, from the seeds of the work: the engine's own writes are the plan at work (seed 963); a synced row is found through the person's moves (963); the engine's own moves are followed back (239); an item without an entry by its path and the folders above (3183). The stand-in sorts its plan and its steps with the same function, and ends approvals only where the checker does; the mutant `TakesConfirmationAhead` is now a standing answer | 2bbce53 | `seed_61_an_approval_outlives_another_devices_upload` (the seed, and in the simulator's order); `mq12_a_burst_outside_the_approved_plan_pauses`; `mq12_an_approved_item_edited_before_its_overwrite_counts_afresh` (web and person, both ways, with the mutant); `seed_963_an_engines_own_writes_change_no_approved_item`; unit `mq12_an_approval_holds_each_item_as_its_pause_showed_it`, `mq12_a_path_is_followed_back_through_the_engines_moves`; finding 7's test, renamed `review2_finding_7_another_devices_burst_is_no_part_of_an_approval`, reports the burst as before; mutant `a_confirmation_given_ahead_answers_nothing` bites; seeds 239 and 3183 hold |
| MR-E41 again (the lead, 2026-11-29: the simulator's seed 43 still failed): the simulator's engine moved `kk` aside before sending the delete of the Kelvin-sign file, and sent the folder up in a later run. An entry the device synced and its person took off the disk holds no name there (`listing::hearth_item_clashes`), and a Hearth `name_clash` whose reason ended holds nothing, on the record or not (`touched_listed_items`) | 2bbce53 | `sim_seed_43_the_clash_ends_at_the_persons_delete_whatever_is_sent_first` (gives the simulator's finding word for word on the old rules); the companion `sim_seed_43_companion_while_the_clash_holds_the_item_waits` still reported |
| Seed 1544 (I3, plan 4.3's rule, older than this work: it fails on 688d25e too): a file made again at a name its person deleted is a new item; the old row does not move with its folder to another mount (`rows_moved_with`) | 2bbce53 | `seed_1544_a_file_made_again_at_a_deleted_name_did_not_move_with_its_folder`; companion `seed_1544_companion_a_moved_entry_deleted_on_hearth_is_reported` |
| Seed 2491 (I1; a stand-in fault in `edit_after_rename`, found by the proof on 2bbce53): the program's write under a temporary name took a file whose content Hearth kept only of another entry (a copy); it now takes only one whose content Hearth holds, or kept of that very entry (I1's places) | 9edc5e8 | `seed_2491_a_program_writes_only_into_a_file_hearth_keeps` |
| The simulator's MR-EAR (its quick seed 45): Hearth lost a content behind its back, and a program's write under the temporary name overwrote the device's last copy in the engine's own step. I1 reads the step where the fault's content first enters the temporary place as that write; the one content the disk lost there is the program's, not the engine's (`overwritten_by_program`) | a13afc2 | unit `mr_ear_a_programs_write_over_a_content_hearth_lost_is_not_the_engines` (with its two companions: no write set, a write set that did not fire there) |
| Seeds 12350, 15233, 13736, 15636, 17386, 23141, 24718, 28525, 28890 (I3, plan 4.3's rule; the proof on a13afc2, failing on 688d25e too): a move across mounts to a name outside sync leaves sync, and its delete on Hearth is R21 part 2's; no move by id was due | 789d2b4 | `seed_15233_a_move_across_mounts_to_an_ignored_name_leaves_sync`, `seed_12350_a_move_across_mounts_into_an_ignored_folder_leaves_sync` |
| Seeds 26800 and 18115 (I7; the lead's ruling, 2026-11-29: a move beside a delete of the same unchanged file is row D; R8 only for a file deleted because its folder was): the merge read R8 from the trees alone; on Hearth's side an entry removed by a marker of its own was deleted by itself (`DeviceContext::removed_alone`, `IdTree::removed_by_themselves`, in the stand-in and the exact outcome) | f19da09 | `seed_26800_a_move_beside_a_delete_of_the_same_file_is_row_d`, companion `seed_26800_companion_a_file_gone_only_with_its_folder_survives_by_r8`, `seed_18115_a_file_deleted_before_its_folder_was_made_a_file`; decision table `r8_a_file_hearth_removed_before_its_folder_stays_d` (both ways) |
| Seed 9733 (I7, a checker fault): at a settled point what a rule let stay is live also as often as one disk holds it (a copy left local, `read_only_create`, beside Hearth's file come down again after a restore) | f19da09 | `seed_9733_a_local_copy_beside_hearths_file_is_a_file_of_its_own`; companion `seed_9733_companion_a_further_copy_is_reported` |
| Seed 10467 (I7, a checker fault): a file the resync after a restore met in use is undecided at the settled point; the resync's allowance lasts for it to the first settled point at which it is no longer listed `in_use` (`in_use_undecided`) | f19da09 | `seed_10467_a_file_in_use_through_a_restore_is_decided_later`; companion `seed_10467_companion_a_second_copy_is_reported` |
| Seed 17077 (I10, a checker fault): an item kept under its own name (R10) whose content's swap moves it to its temporary name, where a program writes into it, is not touched when it is back under that name by the end of the engine's run | f19da09 | `seed_17077_a_paired_items_content_swap_keeps_its_name`; companion `seed_17077_companion_an_item_not_back_by_the_runs_end_is_reported` |
| Seeds 19530 and 23599 (I8, I3 R27; a stand-in fault): a kept-back item's old synced row and another entry the device moved to that place made two rows at one path; the kept row moves to where the item is on the disk (`held_rows_give_way`) | f19da09 | `seed_19530_a_kept_back_row_gives_its_place_to_the_entry_moved_there`, `seed_23599_a_kept_back_row_does_not_show_through_later` |
| Seed 19568 (I10, a checker fault): R21 part 3's `kept_for_ignored` is asked of the folder the person deleted, known by its entry; a new folder another device made at that path is another folder | f19da09 | `seed_19568_a_new_folder_at_a_deleted_folders_path_is_another_folder`; companion `seed_19568_companion_the_deleted_folder_kept_on_hearth_is_listed` |
| Seed 20536 (I9, a fault of the merge, stage 8): a new file of the disk and a new file of Hearth's under one name as the volume compares names, with equal content, are one file, Hearth's, at Hearth's spelling (3.8, 3.5's creation row); different contents stay the clash (the lead's ruling on the simulator's seed 43). The stand-in finds the disk's file as the volume finds a name | f19da09 | `seed_20536_one_name_on_the_volume_and_one_content_is_one_file`; decision table `creations_one_name_on_the_volume_and_equal_content_adopt_as_one` (both ways) |
| Seed 20574 (I10, a checker fault): a person's rename is followed back by the disk's own spelling of the move (`History::note`), not the act's | f19da09 | `seed_20574_a_rename_by_another_spelling_keeps_the_way_to_its_row`; companion `seed_20574_companion_a_no_trash_listing_hearth_kept_is_reported` |
| Seeds 21271 and 25597 (I7, a checker fault): a file a person moved out of a leaving share goes up from where it is (seed 7525's rule) also with an older content than another person gave the share's entry meanwhile (`moved_out_older`) | f19da09 | `seed_21271_a_file_moved_out_of_a_leaving_share_keeps_its_older_content`, `seed_25597_a_file_moved_out_of_a_team_folder_edited_meanwhile`; companions `*_companion_a_second_copy_is_reported` |
| Seed 22932 (I1, a checker fault): at a replaced root, a file of Hearth's that another device's person has replaced, not yet sent, keeps no content of the old root alive | f19da09 | `seed_22932_a_file_waiting_to_be_replaced_keeps_no_lost_copy_alive`; companion `seed_22932_companion_without_the_edit_the_content_is_required` |
| Seed 23556 (I9, a stand-in fault): a content the round itself sends as a new file (a conflict copy Hearth alone can hold) needs no `no_trash` listing (`keep_without_trash`) | f19da09 | `seed_23556_a_copy_sent_by_the_round_needs_no_no_trash_listing` |
| Seed 23595 (I8, I1; a stand-in fault): a new file kept back because the place it stands for through its folder's pair is refused is listed `refused:` on the device (`hold_back`) | f19da09 | `seed_23595_a_new_file_kept_back_through_a_folders_pair_is_listed` |
| Seed 24168 (I7, a checker fault): a file one person deleted and another edited is retired once also where the device's file stands for the entry through a pair (`replaced_file`) | f19da09 | `seed_24168_one_file_two_people_replaced_through_a_pair_is_retired_once`; companion `seed_24168_companion_the_content_is_required` |
| Seed 24671 (I10; two stand-in faults and a checker gap): a departed mount's folder is found by its place when the disk does not hold the mount's ids (`share_left_on`); R6's "nothing in it is uploaded anywhere" is judged (`DepartedShares::touched`); a shut-out file is never adopted as Hearth's (`adopt_identities`) | f19da09 | `seed_24671_a_departed_folder_found_by_its_place_is_shut_out`; companions `seed_24671_companion_an_upload_from_a_departed_folder_is_reported`, `seed_24671_companion_hearths_new_file_at_a_departed_folders_path` |
| Seed 25047 (I7, a fault of the merge, stage 3): a create's right is judged where it lands, its folder at its place in the outcome (a folder moved into a read-only mount goes back by R18, and what was made in it goes up) | f19da09 | `seed_25047_a_file_made_in_a_folder_moved_back_goes_up`; decision table `permissions_a_create_is_judged_where_its_folder_lands` (both ways) |
| Seed 25353 (I7, a checker fault): an unsent change follows the engine's moves of its folders, and is held where the move took it | f19da09 | `seed_25353_an_unsent_edit_follows_the_engines_move_of_its_folder`; companion `seed_25353_companion_a_second_copy_is_reported` |
| Seed 27254 (I10, a stand-in fault): a download that waits for a name a kept-back item holds is listed on Hearth only (`newcomers_wait_on_hearth`) | f19da09 | `seed_27254_a_download_that_waits_is_listed_on_hearth` |
| Seed 28756 (I1 E33, a stand-in fault): the row of an entry Hearth moved out of a leaving mount stays only where the disk holds that entry outside the mount's folder (`share_left_on`) | f19da09 | `seed_28756_a_row_moved_out_of_a_leaving_share_is_not_kept_for_a_file_inside` |
| Seed 30787 (I2, a checker fault): I2 reads a program's write under a temporary name as I1 does (MR-EAR) | f19da09 | `seed_30787_a_programs_write_over_an_unsynced_content_is_not_the_engines`; companion `seed_30787_companion_without_the_programs_write_i2_reports_the_step` |
| The lead's ruling on seed 20536 (asked by the model): one name on the volume and one content is one file, Hearth's, at Hearth's spelling; different contents stay the clash (seed 43) | 705f583 | `seed_20536_companion_different_contents_stay_the_clash`; docs/model.md, "Rulings of the lead" |
| The lead's ruling `mount_place_taken` (2026-11-29; the simulator's MR-MPT, its rulings/e49): a folder at a new mount's place becomes its root only if the device knew it as that mount's folder, or it is empty or holds only names outside sync; otherwise it is listed at both ends, left untouched, nothing in it uploaded (I3, `check_mount_place_taken`); a mount that left takes its folder (R6). The stand-in lists it when the device meets the mount (`take_mount_places`) and frees the place when the person moves the folder away. With it contract (o) (Hearth main f6fb4f35): an arriving mount takes the first free numbered name where home holds its own (`free_mount_place`); the checkers read a mount's place from the snapshots (`outcome::mount_placed`) | 84b9c96, f16485a, 735ee60 | `ruling_mount_place_taken_*` (listed; an upload reported; empty or ignored-only becomes the root, both ends untrue there; a mount that left takes its folder; moved away frees the place), `sim_e49_a_private_folder_at_a_shares_place_is_listed_and_sends_nothing`, `contract_o_a_mount_arrives_under_the_first_free_numbered_name` |
| The proof on 705f583 (spans clean but 20000 and 24000; digests the same): seed 20536 unshrunk (I9): the equal new file is adopted before stage 7 meets an exact name of another content (`adopt_equal_new_files`); seed 25597 shrunk anew (I7): an unsent change made in a share's folder before it left is held there (R6) | 635ae82 | `seed_20536_the_equal_file_is_adopted_before_an_exact_name_of_another_content`, `seed_25597_an_unsent_edit_in_a_departed_folder_is_held_there`; companion `seed_25597_companion_held_in_a_departed_folder_a_second_copy_is_reported` |
| The proof on 635ae82 (spans clean but 24000; digests the same): seed 25597 a third time (I7): a file moved out of a leaving share may stay with a content another person's unsent edit replaced (`moved_out_contents`) | 4bb4dde | `seed_25597_a_file_moved_out_whose_content_another_person_replaced_unsent`; companion `seed_25597_companion_both_moved_out_a_second_copy_is_reported` |

On MQ12, two choices said here for the reviewer: another device's
write still starts a new run of the engine for the denominator, as
before (MQ12 is about approvals, not about the tree a plan is counted
against); and an approval's own steps are judged when it ends, so that
a mount its pause named counts from the confirmation even where the
engine meets an item outside the plan before it has done the plan's
own. Seed 3588 and the mutant `TakesConfirmationAhead` were read again:
3588 keeps its last confirmation (finding 8; Lap holds no approval);
the mutant had to become a standing answer, since under MQ12 an early
confirmation approves nothing a later delete changes.

Notes: 14 (the rulings in their words: docs/model.md, "Rulings of the
lead"), 17 (the R4 file-and-folder listing asserted; overwrites in the
guard by finding 9's test), 18, 19 (settings and `Kind::mtime`), 20
(the header), 21 (the mutant table), 22 (10717's companion holds the
version rule) and 24 (README) are done. 15, 16 and 23 remain, said in
docs/model.md, "What is left".

Model findings sent meanwhile, fixed: the lead's ruling on the
simulator's seed 43 (E41: a `name_clash` listing holds its Hearth item
only while true; c10c4c6, `sim_seed_43_*` both ways); the simulator's
quick 131 (I11's record ends at a restore; 6ca7828, unit
`i11_a_restore_ends_the_record_of_answered_transfers`). Quick 165 was
the runner's slip (a root brought back without `root-back`), answered.
The simulator's words `root-vanish-at` and `edit-after-rename` are
taken in (396aae3).

For the owners of `crates/sim`: the trace gains
`EngineAction::DiskRefused { path, reason }` and `MountView::kind`; the
scenario format is version 2 (`kind=` on every mount line); `FaultOp`
gains `InUse` and `InUseEnd`; a runner must keep one visible disk change
per engine step, now a checked rule (docs/model-needs.md).

The proof on a13afc2 was clean for seeds 0 to 7999; 31 seeds from 8000
on failed, every one also on 688d25e, so older than MQ12: nine are
answered in 789d2b4, the other 22 in f19da09 (the rows above).

The clean proof, on 4bb4dde (every span built from that one committed
head, in a worktree of its own, two build volumes;
`.scratch/runs10/spans.sh` pointed at it, `MODEL_REQUIRE_CELLS=1`):
seeds 0 to 31999, 32,000 scenarios, 11,522,609 steps checked, 141,357
settled points (58,712 against the exact outcome), no failing seed;
every span of 2,000 reaches the 40 cells of the decision table (40 of
40). Determinism (I13): seeds 0 to 499 and 17000 to 17499, each in two
processes, the digests the same (the digests of seeds 0 to 499: 84ef4b57…; of 17000 to 17499: 652d9388…). The worktree and the three
proof volumes are removed.

## 2026-11-28 (night): the seeds of the proofs on 8273ed0 and 116c17e, plan 3.4 rule 3 (E36), contract (m), the clean proof on ca3f9b8 (sync-model, branch model-fix, not merged, ready for an independent review)

Continued from 798b2b0. Built against Hearth main 8cf3ad8e: the plan's
3.4 rule 3 for E36 (517c4d97), R1's quiet day as at 6ed0732a, and the
contract with changelog (m) (697a3939). `CONTRACT` is not moved here.
The plan's 3.10 change of c609e721 (a file in use) is not taken in.

| Item | Commit | Test |
| --- | --- | --- |
| Seed 3861 (I10): two names swapped offline where the disk denies one place. The lead's ruling: `name_clash` at the device's end of a pair blocks only the name, the content syncs both ways through the pair, I2 holds for the download. Checker: `touched_device_item`, `Listings::explains_device`. Stand-in: the newcomer that waits on Hearth keeps the content the round agreed on, on Hearth and in its synced row (`agreed_content`), not the old row. docs/model-needs.md's table of one item under two paths gains the shape | 95c9326 | `seed_3861_an_item_waiting_for_its_new_name_takes_hearths_edit`; companion `seed_3861_companion_a_waiting_item_with_another_content_is_reported` |
| Seed 1491 (I1): a replace on a mount without versions trashed `c2`, a restore brought it back, a second replace trashed it again. The trace's `DeviceView::trash` was a set, so the second could not show as new (and the person may have emptied the trash between). Now a list, one entry per trashing, only added to; what entered at a step is counted (`newly_trashed`) | 7e1afd2 | `seed_1491_the_same_content_trashed_twice_from_one_place`; companion `seed_1491_companion_a_second_replace_without_trashing_is_reported` |
| Seed 927 (I10): Hearth made a file a folder on a mount that keeps nothing, on a device without a trash; the file stays listed `no_trash` (3.7) and its person moved it deep into another folder; Hearth's folder then took the freed name and its synced row (3.5: a retype is a delete plus a create, row D). `no_trash_on_device` read the row at the earlier place at the settled point. `History` now keeps, at each person's move, the synced rows the moved item stood for then (`rows_when_moved`) | 698abd8, 657fd65 | `seed_927_a_moved_no_trash_item_keeps_the_row_it_had_when_moved`; companion `seed_927_companion_a_no_trash_listing_on_other_content_is_reported` |
| Seed 1343 (3.11): the stand-in compared a round's start with its end, so a delete (`n1`, copied to `n3` by another device, then deleted) was cancelled by `n3` arriving a step later, and Desk passed 50 without a pause. The stand-in now counts as the checker does (R1W): the device's two visible steps of a round apart (`moved_shape`, then the contents put in place), Hearth's writes each alone (only an entry's own move keeps its content) | f82fe78 | `seed_1343_a_delete_is_not_cancelled_by_a_copy_that_arrives_later` (Desk pauses on the 51st) |
| Plan 3.4 rule 3 (E36): a folder keeps its identity by its file id and an unchanged birth time wherever its children went; a reused file id has a new birth time. `check_folder_deletes` already reported `A`'s delete when `A/B` becomes `B/A`; it now also reports a device that moves the entry of a folder its person deleted (or made a file) to a new place. Every volume the model knows gives a birth time; docs/model-needs.md says the runner's disk must show one (a rename keeps it, a new folder gets a new one, also under a reused file id), and docs/model.md that a volume without one is not in the model | 751500b | unit `e36_a_b_into_b_a_keeps_a_where_birth_times_exist`, `e36_a_reused_file_id_with_a_new_birth_time_is_a_delete_plus_create`; rulings `e36_a_b_into_b_a_moves_a_on_hearth_by_its_id` |
| Contract (m) (Hearth main 697a3939, the simulator's E37, C1-unnamed): 412 `epoch` only when an epoch the write named is not its storage's present one; a storage touched but not named is judged by the ordinary conditions. `check_i3_epochs` calls a named epoch stale when it is no storage's present epoch (a storage whose mount is away keeps its last epoch until a restore renews every one) | 116c17e | unit `m_412_epoch_only_for_a_stale_epoch_the_write_named` (both ways); `l_the_epoch_on_every_write` reads the new rule |
| The proof on 116c17e (spans 0, 2000, 4000, 14000 clean; digests the same): seed 7195 (I1, E36's check): a folder its person deleted that a restore brought back and the resync put on the disk again is that entry's folder once more, and may move (`forget_folders_back_on_disk`) | bd4f889 | `seed_7195_a_deleted_folder_brought_back_by_a_restore_may_move`; the unit test of E36 stays the companion |
| Seeds 10724, 11696 (I10): by the 3861 ruling the content of an item waiting for its name syncs both ways; the held-listing rule of `check_i10` still reported a content write to the Hearth end (`other_name`) of such a pair. A `Replace` there is right; a rename is still reported (`Listings::device_reason`) | 4804094 | `seed_10724_an_edit_of_an_item_waiting_for_its_name_goes_up`, `seed_11696_an_edit_of_a_retyped_item_waiting_for_its_name_goes_up`; companion `seed_10724_companion_a_rename_of_the_waiting_hearth_item_is_reported` |
| Seed 9843 (I10, older than this branch): `device_item_clashes` took Hearth's `n3` for a new file's own entry by the synced row there, which is the other end of a pair (a synced file moved into a denied place). A Hearth path a pair ties to another device item is not this item's own | 702b05c | `seed_9843_a_new_file_at_the_name_a_waiting_file_keeps_on_hearth_clashes` |
| Seed 8044 (I8, I10, older than this branch): Hearth moved a file into a folder an NTFS device keeps under its old name (R10), at a place the disk denies; the stand-in kept it back unlisted (Hearth's path compared with the denied place as text), and a Hearth item's `denied` was judged by its own spelling. The stand-in lists Hearth's item `denied` and the device's `other_name`; the rule reads the place through the pair of the folder above (`Listings::to_device`) | 8e400ef | `seed_8044_a_file_moved_into_a_denied_place_through_a_pair_is_listed`; companion `seed_8044_companion_the_kept_back_file_unlisted_is_reported` |
| Seed 13984 (I10, older than this branch), the lead's ruling on the question sent: a file listed `no_trash` still holds its name on the device, so a second spelling of it (NFC and NFD on FAT) keeps waiting, `name_clash`, until the Remove; "blocks nothing else" frees no name it occupies; one device item per Hearth path. The stand-in sent the second spelling up; what stays for want of a trash now holds the Hearth name it stands for (`newcomers_wait_on_hearth`) | ca3f9b8 | `seed_13984_a_no_trash_file_keeps_its_name_from_another_spelling`; companion `seed_13984_companion_the_second_spelling_on_hearth_is_reported` |

For the owners of `crates/sim`: `DeviceView::trash` is now a
`Vec<(String, Hash)>`, one entry per file that entered the computer's
trash, in order, never taken out (docs/model-needs.md); and a simulated
disk should give folders birth times as above.

Ruling questions: one, seed 13984, sent and answered by the lead (the
second spelling waits). 3861 had the lead's ruling before; 927 is
answered by the plan's table (row D and the retype); 1491 and 1343 were
faults of the trace's shape and of the stand-in.

The clean proof, on ca3f9b8 (every span built from that one committed
head, in a worktree of its own, two build volumes; `.scratch/runs9/spans.sh`
pointed at it): seeds 0 to 15999, 16,000 scenarios, 5,366,100 steps
checked, 70,571 settled points (32,188 against the exact outcome), no
failing seed; every span of 2,000 reaches the 40 cells of the decision
table (40 of 40). Determinism (I13): seeds 0 to 499 in two processes,
the digests of all 500 the same. One seed over 20 s (4483: 4,862 steps,
16 s to run). The worktree and the two volumes are removed.

On the way: the proof on 751500b was stopped after its first two spans
(clean) when contract (m) changed the head; the proof on 116c17e ran in
full (spans 0, 2000, 4000, 14000 clean, digests the same) and found
seeds 7195, 8044, 9843, 10724, 11696 and 13984, fixed above at the root.
Of those, 8044, 9843 and 13984 fail on 798b2b0 too (older faults the
longer run reached), and 10724 and 11696 failed there differently (I7).

Fixed tests on ca3f9b8: lib 91, decision_table 88, mutants 50,
regressions 192, rulings 29, and the default property run; clippy
pedantic and rustfmt clean.

Ready for an independent review: the brief's four seeds, plan 3.4 rule
3 and contract (m) are in, and the proof is clean on one head. The
review reads the whole diff from 8f66e0e (the last entry's base) or from
main, against the contract at (m) and the plan's section 2.

## 2026-11-28 (evening): R1W, R1 (b), E35, MQ11, the folder cells, note 40 (sync-model, branch model-fix, not merged, not yet ready for review)

Continued from 8f66e0e. Built against Hearth main 1427fa43 (the plan:
docs/sync.md, unchanged in sync since af63b034 but for a pointer) and
the contract with changelog (l). `CONTRACT` is not moved here. Rulings
taken in: the lead's R1W (with the answer that a confirmation restarts
only the counts its pause named), E35, MQ11, and Maintainer's option (b) for
R1 as the lead ruled it.

| Item | Commit | Test |
| --- | --- | --- |
| R1W: the mass-change count runs per device, mount and side between confirmations (a settled point, an admin act and every other event end nothing; a confirmation restarts what its pause named, read from the counts; the approved plan is not counted); the stand-in and the generator (confirms before every settle) count the same | 3d1affc | unit `r1w_sixty_deletes_in_batches_of_five_count_across_settled_points`; mutant `r1w_a_count_that_ends_at_a_settled_point` |
| R1 (b): a quiet day (at least 86,400 s of the device's elapsed time, `DeviceView::on_time`, else Hearth's clock) ends a count; `wait <seconds>`; the generator passes an hour or two days | 8273ed0 | unit `r1b_a_quiet_day_ends_the_count_and_a_second_less_does_not`, `r1b_a_skew_inside_the_gap_changes_nothing`, `r1b_a_reboot_inside_the_gap_leaves_out_the_time_the_device_was_off`; mutant `r1b_a_count_that_ignores_a_quiet_day` |
| E35: a `no_trash` listing on the device's item explains Hearth's new content of that entry (I8), at its place or one its person moved it from; the stand-in lists the device's item only | d8d38a2 | unit `e35_a_no_trash_listing_explains_hearths_new_content_of_its_item` (both ways); rulings `e35_r52_no_trash_one_listing_per_item` (the simulator's `rulings/r52-no-trash`) |
| Found with E35: a computer without a trash keeps nothing there (I1 took the stand-in's trash on such a device as a place) | d8d38a2 | unit `r52_a_computer_without_a_trash_keeps_nothing_there` |
| Note 40: companions for seeds 286, 3852, 1439, 1363, 8005, 563, 408, 1137, 2621 | 7d43cc7 | regressions `seed_*_companion_*` |
| E33's check (`check_folder_deletes`): an act's path as the volume reads it; items moved into a deleted folder go with it; a folder moved into a share that left is taken out of sync (seeds 2136, 3187, 4037, 1554, 3871, 5685, 6057, 6539, 6612, 6875, 8250, 8395, 13143, 13268, 14836 of the run on d2082c2) | 45f3ced, cdcb477, e751521 | regressions named after each seed |
| Seed 12827 (I7): an edit in a departed share's folder retired a copy made out of it (`outcome::check_versions`) | e751521 | `seed_12827_*`, `seed_49_*` |
| MQ11: an epoch changes only at `admin restore` or `admin restore-found` (new event; docs/model-needs.md) | 4ea9251 | unit `mq11_an_epoch_changes_only_at_a_restore_or_where_hearth_found_one`; rulings `mq11_a_restore_found_later_renews_the_epochs_there` (the simulator's `r29-restore-without-new-epochs`) |
| The folder cells of moves: a quarter of concurrent edits meet on a folder (move/move, move/delete) | c0fe3c9 | unit `folders_are_moved_against_moves_and_deletes`; every span below reaches 40 of 40 |
| A seed over 20 s is named with where its time went | ae17767 | (the reading below) |
| R1 (b) as now in the plan (Hearth main 6ed0732a): "A pause already asking never runs out": no quiet day ends a count while a confirmation's plan runs, and the counts a pause was judged on are those at the pause | HEAD | unit `r1b_a_pause_already_asking_never_runs_out` |

The runner must now fill `DeviceView::on_time` (or leave it `None`) and
record `admin restore-found` where Hearth renews epochs for a restore it
found (docs/model-needs.md); the pause's crossings are wanted there too.

Why the 400-seed check with the folder patch did not finish (item 3 of
the brief): a slow shrink, not a stuck run. On d2082c2 with the patch,
seed 85 runs in under a second to 2,273 steps and fails the old guard
(61 files deleted unconfirmed, the generator's confirmations of that
day); shrinking that long scenario took the rest of the time. On the
fixed head the same 400 seeds run clean in about two minutes.

The old run on d2082c2 (seeds 0 to 15999; before R1W and E35) finished:
its failures are the E33 seeds and seed 12827 above, all fixed at the
root; its worktree and volume are removed.

Checked against the plan's text of R1's quiet day (Hearth main
6ed0732a): it matches the lead's ruling; the one point added there, a
pause already asking never runs out, is in HEAD. "The setting cannot be
lowered below a day" concerns the engine's setting; the model's
`QUIET_DAY_US` is that day.

The proof on 8273ed0 (stopped after spans 0 and 2000, superseded): 4000
scenarios, every cell reached in both spans (40 of 40), the quiet-day
rule reached; four seeds failed, not yet fixed:

- 3861 (I10): two names swapped offline where the disk denies one place;
  the item waiting under its new name (`name_clash` on the device's
  end, `other_name` on Hearth's) takes Hearth's edit. The lead ruled it
  a name obstacle only: content syncs both ways through the pair, I2
  still holds. Half done, in .scratch/wip-after-8273ed0.patch (not
  committed): the checker part (`touched_device_item`: name only for
  that shape; `Listings::explains_device`: content compared through the
  pair), the regression and its companion, and the new row of
  docs/model-needs.md's table. Still failing there: the stand-in keeps
  the item's old synced row after the download (I8 "the synced tree to
  record c19"); `hold_back`/`settled_base` must record the agreed
  content for that shape too.
- 1491 (I1): `restore-under-write` and web edits on a mount without
  versions; c2 taken off the device in no place of that entry.
- 927 (I10): a `no_trash` listing on an item the person moved deep into
  a renamed folder after the web retyped it, listed untrue.
- 1343 (3.11): 51 overwrites counted on a device that was offline from
  the start, without a pause, against 49 synced files: likely the
  stand-in's per-round count against the checker's per-step count, to
  be read from the trace.

The shrunk scenarios of all four are in the span logs of that run
(.scratch/runs9/span-0.log and span-2000.log, in the worktree, not in
git), and seed 3861's in .scratch/s3861/.

Owed after those, in order: the plan's 3.4 rule 3 change (Hearth main
517c4d97: a folder found under the same file id with an unchanged birth
time is the same folder; where the system gives none, at least one
known child must still be inside): check whether the merge or the
checkers lean on the old rule, and say in docs/model-needs.md what the
runner must show (a folder's birth time); then the clean proof (seeds
0 to 15999 on one head, .scratch/runs9/spans.sh, and the digests), and
the review note in this file and docs/model.md.

Fixed tests on HEAD: lib 88, decision_table 88, mutants 50,
regressions 176, rulings 28, and the default property run; clippy
pedantic and rustfmt clean.

## 2026-11-28 (later): the four open seeds, contract (l), E33 (sync-model, branch model-fix, not merged, not yet ready for review)

Continued from bffb321. Built against Hearth main 4f31298d (R52) and,
for contract (l), af63b034. `CONTRACT` is not moved here.

| Item | Commit | Test |
| --- | --- | --- |
| 15003 (I1), checker: "moved out of a leaving share" judged by the entry's synced row inside the share | 22e04ad | regressions `seed_15003_a_file_the_web_moved_into_a_leaving_share_while_the_device_renamed_it` |
| 14958 (I10), checker: a Hearth item the device holds under another spelling is not this item's (`read_only_create` true) | 22e04ad | `seed_14958_a_new_nfd_file_beside_hearths_nfc_one_in_a_read_only_share` |
| 15703 (I10), merge: an item kept on the device alone (R9) is not moved back by R18 | 22e04ad | `seed_15703_*`; table `r9_a_renamed_and_edited_file_hearth_deleted_stays_where_the_person_put_it` |
| 15506 (3.11), merge: stage 8 knows the disk item made one with Hearth's in stage 7 (`on_disk_as`) | 22e04ad | `seed_15506_*`; table `r7_a_disk_item_made_one_with_hearths_keeps_its_name_against_another_spelling` |
| Contract (l): `Write::epochs`, `MountView::epoch`, `check_i3_epochs`, refused writes change nothing (kept too), `fault <d> restore-under-write`, generator, stand-in 412 `epoch` and resync | d2082c2 | unit `l_the_epoch_on_every_write`; mutants `i3_writes_on_a_restored_past`, `i3_resends_after_an_epoch_refusal` |
| E33 (the lead): a folder a device deletes on Hearth is one its person deleted (`check_folder_deletes`) | d2082c2 | unit `e33_a_folder_deleted_on_hearth_is_one_its_person_deleted` |

The runner must now fill `Write::epochs` and `MountView::epoch`
(docs/model-needs.md).

Fixed tests on d2082c2: lib 79, decision_table 88, mutants 48,
regressions 150, rulings 26, and the default property run; clippy
pedantic and rustfmt clean.

Not done (context ran out), in order:

1. R1W (the lead): the mass-change count runs from the last
   confirmation of that device, mount and side across settled points
   and admin acts, reset only by a confirmation (check.rs
   `check_mass_change`, the `Settled` and `Admin` arms clear `bursts`);
   the stand-in's guard (tests/common `mass_change`) and the
   generator's confirmations must count the same way; test: 60 deletes
   in batches of 5 with settles between, the 51st unpaused a finding.
2. E35 (the lead): a `no_trash` listing on an item explains Hearth's
   content not held there too (I8, `check_i8`); a test both ways.
3. The proof: seeds 0 to 15999 on one head (.scratch/runs8/spans.sh
   runs them from the worktree .scratch/proof-wt, then the digests);
   started on d2082c2, which predates 1 and 2, so it must be run again
   after them.
4. The folder cells of the generator: .scratch/generator-folder-cells.patch
   (a quarter of concurrent edits meet on a folder, second stream) is
   written but not proven: a 400-seed run with it did not finish in 35
   minutes and was stopped; find why (a slow shrink, or a stuck run)
   before taking it.
5. Note 40 companions for seeds 286, 3852, 1439, 1363, 8005, 563, 408,
   1137, 2621 (docs/model.md, "What is left").

## 2026-11-28: the sixteen open seeds fixed; the guard's confirmations; note 40 (sync-model, branch model-fix, not merged)

Continued from 775f348. Built against the same plan and contract
(Hearth main 8102312a; docs/sync-api.md with changelog (j)), with the
lead's rulings on seeds 9779 and 14383 and MQ10 taken in. `CONTRACT` is
not moved here.

Each open seed of the proof on 5d67eed, to its root, with its test
(regressions, named after the seed; the `open_seed_*` ignores are gone):

| Seed | Cause | Fixed in | Test |
| --- | --- | --- | --- |
| 7525 | checker: a `no_trash` item moved by its person looked for its row by its present path | listing.rs `History::earlier_places`, both `no_trash` rules | `seed_7525_a_no_trash_item_moved_by_its_person_is_found_by_its_row` |
| 10544, 11162, 12047 | merge: a folder kept `holds_listed` stayed beside Hearth's new folder of its name (R44: "holds its name as R43 says") | reconcile.rs `join_kept_folders` | `seed_10544_*`, `seed_11162_*`, `seed_12047_*` |
| 11245, 12923, 14321 | stand-in: a `no_trash` item listed at its old path after Hearth moved a folder above it | tests/common `keep_without_trash` (listed where the round leaves it) | `seed_11245_*`, `seed_12923_*`, `seed_14321_*` |
| 11410 | merge: an item kept under a refused name renamed on the disk when its entry stepped aside on Hearth; its row kept at a place the round gave away | reconcile.rs `rename_to_copy`, `settled_base` | `seed_11410_an_item_kept_under_a_refused_name_steps_aside_on_hearth_only` |
| 14383 | checker: R8 granted by the people's acts, not by what the engine observed (the lead's ruling: (a), narrowed to observations) | outcome.rs `unseen_alone` | `seed_14383_r8_by_what_the_engine_observed`; unit `r8_is_judged_by_what_the_engine_observed` (both ways) |
| 15595, 8668 | stand-in: a kept-back item's listing overwritten by the merge's (a name left behind) | tests/common `sync_device` (the block's listing stays) | `seed_15595_*`, `seed_8668_*` |
| 9245 | checker: I8 did not follow a folder's pair to an item kept under its own name in it | check.rs `check_i8` | `seed_9245_*` |
| 9779 | merge: R4's second spelling listed in one pass, copied in the next (the lead's ruling: (b), the merge a fixed point) | reconcile.rs `resolve_server_clashes` | `seed_9779_*`; table `r4_two_spellings_meet_hearths_own_file_the_same_at_once_and_round_by_round` |
| 15003, 8424, 15506 | open at seed level; the shrinker lost the confirmation | shrink.rs (confirmations go only one at a time) | unit `a_confirmation_is_removed_only_on_its_own`; the seed run below |

MQ10 (the simulator's E32): after a restore, a new conflict copy of a
content the sending device's disk held when its step began may stay
(outcome.rs); unit `mq10_after_a_restore_a_content_the_disk_holds_goes_up_as_a_conflict_copy`,
positive and negative.

The guard (item 2 of the brief): a confirmation counts only where the
device shows a pause (check.rs `check_mass_change`, and the stand-in);
a mass-change pause followed by a burst under the thresholds is a
finding; the generator confirms where a pause may be due, as many
times over as there are devices. Units
`r1_a_confirmation_where_no_pause_waits_lets_nothing_through`,
`r1_a_pause_not_due_is_a_finding`; mutants `TakesConfirmationAhead`,
`PausesWithoutCause`.

Finding 17: unit `finding_17_a_restore_while_a_root_is_away_counts_what_that_disk_holds`.
Note 36: a second share (`Club`, from a stream of its own) is generated;
a rights change during a run is not. Note 40: companions for seeds 17,
298, 7797, 219 (loss reported) and 113, 239, 1952, 3437, 7298, 1300,
8451 (a copy beyond the allowance reported); the others are listed in
docs/model.md, "What is left".

What the first spans then found, each fixed at the root with its
regression: 547 (I8's rows rule: a row of an entry moved to a name
outside sync is as gone), 7728 and 7264 (a pause overtaken by another
device's write is not judged as not due), 7784 (every device online
before the confirmations), 8424 (every delete or type change is
confirmed, whatever the generator's picture holds), 11385 (a returning
share ends only its own listing; stand-in).

Run, seeds 0 to 15999 in eight spans of 2000, one process each, on
6df8de2 (spans 12000 and 14000 were built with 627c02b's stand-in fix
for 11385 already in the working tree; the code of the checkers and the
generator was 6df8de2's throughout): 16000 scenarios, 5,380,307 steps
checked, 70,651 settled points, 31,870 of them against the exact
outcome; 2,994 removals passed as R52's accepted risk; every cell of
the files and folders table reached in at least one span (40 of 40 in
four; `folder:move/move` or `folder:move/delete` missed in four). Five
seeds failed: 11385 (fixed since, 627c02b) and four left open:

- 15003 (I1, shrunk: a file the web moves into a share while the
  offline device moves it elsewhere, then the share leaves), 15506
  (3.11: 59 files deleted after a restore against one synced file):
  the two older ones, not yet run to their cause;
- 14958 (I10: a device's new NFD-spelled file in a read-only share,
  Hearth holding the NFC name, listed `read_only_create`), 15703 (I10:
  `read_only_move` in a read-only share on FAT): new with the second
  share's rights, not yet run to their cause.

Determinism, on 627c02b: seeds 0 to 499 twice, in two processes, the
digests of every scenario, step and finding byte for byte the same
(500 lines compared).

Fixed tests on 627c02b: lib 77, decision_table 86, mutants 46,
regressions 146 (none ignored), rulings 26; clippy pedantic and
rustfmt clean.

Not done, and why: the four seeds above (context ran out; each has its
shrunk scenario in the span logs and above); note 36's rights change
during a run; note 40 for the listing, I2, I3, I6 and exact-outcome
faults (docs/model.md, "What is left"). A clean full run on one head is
still owed after those four.

## 2026-11-27: the model answers its review and follows R42 to R53 (sync-model, branch model-fix, not merged)

Built from `model-3` at c48af85; the uncompiled start of R51 on top of
it (816ce08) was dropped and R51 done again from the text. Built against
the plan and the contract in the Hearth repository at main 8102312a
(docs/sync.md 3.17 with R1 to R53, R52 as Maintainer decided it and section
12, answer 8, as he confirmed it; docs/sync-api.md with changelog (j)).
`CONTRACT` is not moved here.

The review (branch review-model, docs/reviews/2026-11-27-model.md at
f5b561e), finding by finding, each fixed at the root with a test named
after it:

| Finding | Severity | Fixed in | Test |
| --- | --- | --- | --- |
| 1 seed 11305, exact outcome forgot what a disk holds outside sync | blocks | outcome.rs `Window::from`; the online-device skip narrowed to name listings | regressions `seed_11305_the_exact_outcome_knows_what_a_disk_holds_outside_sync` (with its companion) |
| 2 seed 14340, one file retired twice under two spellings | blocks | outcome.rs `replaced_file` (by Hearth's entry id, R50) | `seed_14340_one_file_two_spellings_is_retired_once` (with companion) |
| 3 seed 13692, a cancelled download kept its synced row | blocks | tests/common `hold_back` | `seed_13692_a_cancelled_download_leaves_no_synced_row` |
| 4 seed 10593, a kept folder lost its synced row | blocks | tests/common `keep_folders_of_kept_back`; listing.rs `holds_listed` (a file of Hearth's at that name) | `seed_10593_a_folder_kept_for_a_denied_file_keeps_its_synced_row` (asserts no device write before the rename) |
| 5 seed 15434, stand-in panic, a restored name taken | blocks | tests/common `newcomers_wait_on_hearth`; listing.rs `name_clash` by id | `seed_15434_a_kept_back_item_holds_its_name_on_hearth` |
| 6 seed 10717, an edit under a name Hearth refuses taken for a sent replace | blocks | outcome.rs `Unsent::under_refused_names` | `seed_10717_an_edit_under_a_name_hearth_refuses_is_not_sent` (with companion) |
| 7 a device-only file in neither tree | blocks | reconcile.rs `keep_folders_of_what_stays`, server-only spread stops at device-only nodes | table `finding_7_a_device_only_file_keeps_its_folder_when_hearth_moves_it_away`; regression `finding_7_a_file_that_stays_on_the_device_keeps_its_folder` |
| 8 a deleted folder made again on Hearth for a device-only child | blocks | reconcile.rs stages 5 and 6 (R44) | table `r44_a_folder_hearth_deleted_stays_on_the_device_alone_for_what_cannot_go_up`; regression `finding_8_a_deleted_folder_is_not_made_again_for_what_stays_local` |
| 9 R4 for two files only | blocks | reconcile.rs `resolve_server_clashes` | table `r4_two_local_items_of_one_name_whatever_their_kinds`; regression `finding_9_two_local_folders_of_one_name_are_not_merged` |
| 10 a discarded download counted as lost bytes | must fix | check.rs `EverHeld::saved`, `device_places`, I2's temporary rule | unit `a_download_thrown_away_from_its_temporary_name_is_no_lost_content` |
| 11 R27 skipped for an `Upload` | must fix | check.rs `check_i3` (Hearth changes only at a carried-out write) | unit `hearths_files_change_only_by_a_carried_out_write`; mutant `i3_replaces_by_an_upload_alone` |
| 12 "content came back" unjudged after a resync | must fix | outcome.rs: allowances per window (`MayStay`), promoted at the settled point | covered by the version check's runs; seed 60 regression (the waiting kind) |
| 13 I9's allowance only grew | must fix | outcome.rs: I9 counted with the versions (live + allowed) | seed 56 regression; property runs |
| 14 R6 not judged | must fix | check.rs `DepartedShares` | mutant `i10_takes_a_departed_share_away` |
| 15 mass-change guard: mount, per content, per burst | must fix | check.rs `check_mass_change`, `changed_files`; the stand-in's guard the same | unit `r1_the_mass_change_guard_counts_by_mount_by_file_and_by_burst`; ruling `r52_mass_delete_from_web` |
| 16 case folding not C and S of CaseFolding.txt | must fix | name.rs (the file itself, data/CaseFolding-18.0.0.txt) | unit `r7_case_folding_is_every_c_and_s_line_of_the_file` |
| 17 a restore while a root is away | must fix | outcome.rs `live_after_restore` | (by reading; property runs) |
| 18 I8: extra synced rows | must fix | check.rs `synced_rows_unexplained` | unit `i8_judges_the_synced_tree_and_both_sides` |
| 19 a move into a refused folder deleted on Hearth | must fix | reconcile.rs `spread_device_only` (contract-questions M21) | table `m21_a_synced_file_moved_into_a_refused_folder_keeps_hearths_entry`; regression `finding_19_a_move_into_a_refused_folder_deletes_nothing_on_hearth` |
| 21 an arriving share's names called invented | must fix | check.rs `check_i10` (`given`) | unit `the_names_a_share_brings_are_not_invented` |
| 22 rules with no proof they can fail | must fix | src/check/tests.rs | one unit test per rule named (see docs/model.md, "The proof that they bite") |
| 35 cells reached not measured | must fix | tests/properties.rs, `run_with_cells`, `MODEL_REQUIRE_CELLS` | the property run's report |
| 20 resync judged at a confirmed replaced root | note | check.rs `check_i6` | (via R5 runs) |
| 25 R24 (b) rests on observation.md | note | check.rs comment | — |
| 26 one event ended the quiet for all | note | check.rs `Quiet` per device | units `r46_*` |
| 27 a mutant caught by any rule | note | tests/mutants.rs `bites` asks for the rule's words | all 42 mutants |
| 28 `Note` steps with requests | note | model-needs.md: a `Note` never carries a request; session parts are `Upload` | — |
| 29 devices skipped without a word | note | check.rs `check_i8` reports the runner | unit `a_root_away_at_settled_is_the_runners_slip` |
| 30 `Write.before` believed | note | check.rs `before_problem` | unit `a_writes_before_is_checked_against_hearths_tree` |
| 31 dead code; a blanket allow | note | `Listings::device_items`, `PathTree::nfc` removed; `#[allow(dead_code)]` at each `mod common` with its reason | — |
| 32 limits not said | note | docs/model.md, the limits | — |
| 33 the determinism test narrow | note | tests/properties.rs `MODEL_DIGESTS`; the in-process test compares steps and findings | the two-process run below |
| 34 sentences saying more than the code | note | name.rs, docs/model.md, model-needs.md corrected | — |
| 36 parts of 7.2 not generated | note, partly | generate.rs: mass overwrite, backend acts, no-trash and "Remove", swaps and rotations | left: a second mount, a rights change during a run |
| 37 long names the corpus lacks | note, left | — | — |
| 38 a copy name past 250 bytes | note | name.rs `marked_name` (contract-questions M20) | unit `m20_a_conflict_name_always_fits` |
| 39 a device named `web` | note | scenario.rs quoted words | unit `devices_named_like_keywords_round_trip` |
| 40 checker fixes held by `passes` only | note, partly | companions for 1, 2, 6 and 60 | left: the 17 older ones |
| 41 R15 on devices | note | check.rs `invented_names` on each disk | unit `r15_the_engine_invents_no_name_on_the_device_either` |
| 42 folder cells do not look at folders | note | tests/decision_table.rs `ends_with_tree` | the nine folder cells |
| 23, 24 | note | R50 ends 23's widths; 24 needed nothing | — |

Rulings: R42 to R53 as docs/model.md's table "The rulings R42 to R53,
one by one" says. The holding area is gone from the trace, the
stand-in and the checkers (R52): I1 is judged per entry against
Hearth's current files, what Hearth's writes kept of that entry, the
device under another name, `recovered/` and the computer's trash; R52's
accepted risk is counted apart (`check::outside_changes`). Entry ids are
in every trace (R50).

The lead's rulings taken in on the way, each in its own commit with
its test: Q2 (the expected outcome from the people's acts alone, mutant
`BaseAtCurrentPlace`), MI3 (`Step::held`), the crash in the quiet steps
(`EngineAction::Died`), MG1 (the generator confirms after a restore),
MR27 and its sequel (R27 judged by the item, from its latest read to the
record; mutant `RecordsStaleContent`), MQ5 (a person's file at an engine
name stays in the device's tree), MQ6 (an edit is decided by hash), MQ7
(root-back after root-replaced brings the original disk back) and MQ9
(after a lost database any orphan may be listed `recovered`).

Proof, on 5d67eed: seeds 0 to 15999 in eight spans of 2000, one process
each: 16000 scenarios, 5,267,847 steps checked, 70,653 settled points,
32,355 of them against the exact outcome; 3,038 removals passed as R52's
accepted risk; every cell of the files and folders table reached in at
least one span (40 of 40 in five; `folder:move/move` or
`folder:move/delete` missed in three). Seeds 0 to 5999 pass. Sixteen
seeds fail (listed below). Determinism: seeds 0 to 499 twice, in two
processes, digests compared. Fixed tests: lib 69, decision_table 85,
mutants 44, regressions 118 (and 13 ignored, the open seeds), rulings
26; clippy pedantic and rustfmt clean. Earlier spans ran on earlier
heads while fixes went in; only the run on 5d67eed is the proof.

Not done, and why:

- Sixteen seeds of 16000 still fail on 5d67eed, each a deep meeting of
  two rules the stand-in or a checker does not yet compose: 7525 (a
  `no_trash` item moved by both sides; the listing looks for its row by
  path), 10544, 11162, 12047 (a folder kept `holds_listed` meets a new
  folder of Hearth's of the same name), 11245, 12923, 14321 (a `no_trash`
  item later taken off the disk), 11410 (a conflict copy taken off the
  disk), 14383 (a deleted content back on Hearth), 15595, 8668, 9245
  (names the device cannot hold, and pairs), 9779 (a conflict copy's
  name as the volume spells it), 15003 (a file moved into a share that
  leaves; its first shape is fixed), 8424 and 15506 (a mass change after
  a restore or a mass delete; their shrunk forms lose the confirmation
  and read as runner slips, so they are open at seed level). Thirteen
  are kept as ignored regressions (`open_seed_*`), with what is known.
- Notes 36 (a second mount, a rights change during a run) and 40 (the
  seventeen older checker-fault regressions without companions).
- Contract questions M20, M21 and M22 wait for the plan's owner.
- An empty orphan in the engine's temporary place after a lost database
  is the engine's to fix (MQ9).

## 2026-11-27: the model follows R1 to R41 (sync-model, branch model-3, not merged)

Built against the plan and the contract as they stand in the Hearth
repository at 64ab0a8b (docs/sync.md 3.17 with R1 to R41;
docs/sync-api.md with changelog (f) and (g)). `CONTRACT` is not moved
here: it pins what the engine and the simulated server implement.

Done (crates/model; docs/model.md has each rule, and a table of R20 to
R41 with what the model does about each or why it is not touched):

- R21: names outside sync (the ignore list and the engine's own names)
  are left out of both trees in the merge and in every comparison; an
  engine name on Hearth must be listed; nothing outside sync is the
  subject of a request or changed by an engine step; a folder's delete
  is judged by R27 for every file in it and takes along nothing the
  device lists as kept; a folder made again for what Hearth holds in it
  is listed `kept_for_ignored`.
- R22 (and R13): from a restore, or a lost database, to the next settled
  point a device is judged as one without history: it takes away only
  what later news justify (I6, I12).
- R24: I2's window: an unsynced content at no real name only under a
  journalled temporary name, never at a settled point, never in `held/`
  unless listed `recovered`; no rest while it waits, no request after a
  crash before it is out. `DeviceView::temporary` apart from `holding`.
- R25: what a settled device sends, counted; `fault <device>
  network-change` as a scenario op, generated.
- R27: I3 from `Write.before`, Hearth's tree before the step and the
  device's synced tree before the step; the synced tree takes only what
  both sides had.
- R31, R37: a folder is listed `no_longer_shared` only for a mount that
  left; a held copy is judged by what Hearth's trash holds, never by a
  mount's flag.
- The six findings of 2026-11-24 are settled, each with its shrunk
  scenario under the seed's name in tests/regressions.rs: 1359 and 1383
  the stand-in, 1300 a checker, 1439 the merge (R18) and then a checker,
  1883 the stand-in and a checker, 1311 the trace's format (a listing
  did not name its side) and the checker that read it.
- Found by the long runs of this work and kept the same way: seeds 562,
  563, 219, 3588, 408, 1662, 1240, 1137, 2621, 8451, 8712, 9168 and
  9809. The merge was at fault in three. In 8712 an item left on Hearth
  alone, inside a folder that waits for its name, stayed in the synced
  tree, and the next merge deleted it on Hearth as if the person had.
  In 9809 a name the disk holds for an ignored file was taken for free.
  In 9168 a folder kept for its ignored files was held apart from
  Hearth's new folder of the same name. A checker was at
  fault in 562, 563, 219 and 3588 (one fault), 408, 1137, 2621 (these
  three in rules this work had just added, cut back to what R21 says)
  and 8451; the stand-in in 562, 408, 1662 and 1240.
- The draft left on this branch by the stopped attempt was read against
  the plan and the contract. Kept: the listings module, the sides of a
  listing, the shared trees of a trace, the bounded runner, the
  regression archive. Changed: engine names on Hearth are filtered like
  ignored names (the draft kept an R10 pair for them, and its own
  checker then forbade what its merge did); the folder delete check and
  the swap-window check asked more than their rulings; R27's second
  rule read "both had" at one step only; a mount that left by a restore
  was not known to have left; the stand-in sent writes in an order
  Hearth would refuse and recorded its commit at no step of its own.
- ci/cargo.sh passes MODEL_SEEDS, MODEL_FIRST_SEED and the model's other
  settings into its container.
- Clippy's pedantic lints hold for the library and for the tests (they
  were switched on by the draft but not followed: 172 findings in the
  library).

The generator changed (a network change now and then, one more fault
kind, one more refusal code), so a seed names another scenario than it
did; the archive keeps scenarios as text and is not affected.

Proof, at commit ff7e58c, every command through ci/cargo.sh (the pinned
container, under the load guard):

- `cargo test -p hearth-sync-model --locked`: 33 unit tests (9 of
  them the checker rules shown on traces written by hand, broken and
  kept), 79 decision-table tests (one per cell, and the rulings), 40
  mutants (each caught by the checker meant for it, on a scenario the
  unbroken stand-in passes), 62 regression scenarios, 10 scenarios the
  rulings name as their tests, the property test on seeds 0 to 99 and
  its determinism test, the replay tool: all pass.
- The property run, release build, `MODEL_SEEDS=1000` with
  `MODEL_FIRST_SEED` 0, 1000, and so on to 9000 (ten runs): 10,000
  scenarios, 2,266,442 steps checked, 43,173 settled points, 17,093 of
  them against the exact outcome, no violation and no panic. 83 to 122
  seconds per thousand seeds on the loaded test machine; the longest
  run is 3,060 steps (seed 9509).
- `cargo clippy -p hearth-sync-model --all-targets --locked -- -D
  warnings` with the pedantic lints on in the library and in every
  test file, and `cargo fmt -p hearth-sync-model --check`: clean.

Not proven: seeds above 9999. The long runs kept finding one rare case
per thousand seeds or so up to 9999 (thirteen in all, listed above);
the same should be expected above it, and each is a fault to settle,
not noise.

Open: the readings M18 and M19 of docs/contract-questions.md (the hash
check once settled; the slow retry; R24 (b) for a judge; what a resync
without history may still take away; how long a kept folder stays
listed; entries by path; a waiting item that steps aside). Not done:
the exact outcome is not computed for windows with a restore or a lost
database (the general checks judge them); a trace has no entry ids
(M19 (f)).

Waiting: the reviewer's reading before merge. The simulator adapts to
the public changes listed in the hand-over.

## 2026-11-25: rulings R20 to R41 (contract changelog (f))

Docs only; nothing built here. The questions of
docs/contract-questions.md (Q1, M17), of the simulator's review and of
the server's review are answered in the Hearth repository:
docs/sync.md 3.17 (R20 to R41) and docs/sync-api.md, changelog
2026-11-25 (f), still version 1. docs/contract-questions.md has the
table. `CONTRACT` is not moved: the code and the simulated server do
not follow (f) yet. What follows for this repository, by crate, is in
the Hearth repository's docs/todo.md ("build, engine", "build,
simulator", "build, model"). The ones that touch a guarantee first:
R22 (a changed epoch resyncs a mount without its base or its ids; an
answer that cannot be true; no deletion from a 404), R27 (I3 judged
against the synced tree), R24 (I2's window), R21 (ignored names left
out of both trees; no folder delete over what is not held as synced).

## 2026-11-25: the model follows the rulings (sync-model, branch model-rulings, not merged)

Done (crates/model): R1 (mass change counts deletes and overwrites, per
side and mount, against the synced tree), R3 (device label), R4 (device
trees kept by names on disk; the keeper rule; the `name_clash` truth),
R6 (a left mount's folder stays, unsynced, listed `no_longer_shared`),
R7 (Unicode 18.0.0 named and tested), R8 (moved out of a deleted
folder survives), R10 (only the name stays behind; I8 maps through
`other_name:<Hearth path>`), R14 (engine names compared as the volume
compares), R16 (the default ignore list; ignored names outside every
comparison and never listed; a folder kept for ignored files listed
once), R17 (holding covers `.hearthsync/tmp` and `*.hearthtmp`, in
docs/model-needs.md), R18 (refused moves undone, listed only when they
cannot go back). Also: a read-only copy is uploaded when the person may
create; no conflict copies of an item kept local by a refused name.

Tests: 21 unit, 66 decision-table (rulings included), 18 mutants (all
caught), fmt and clippy clean. Not clean: the property run (see
docs/model.md, "Open findings"), including the CI default seeds.

Waiting: a reviewer's reading before merge (AGENTS.md, "How the sync
work is done"); M17 (engine names against the ignore list; renames into
or out of ignored names).
## 2026-11-25: block-level transfer designed (contract section 21)

Docs only; nothing built here. Decided in the Hearth repository:
docs/sync.md 3.18 (the study, the reasons, the measurements, who builds
what) and docs/sync-api.md section 21 (changelog 2026-11-25 (e), still
version 1, feature `blocks`). For this repository it means, after the
server's upload sessions are live: a new crate `crates/chunk` (the
chunker `cdc1`, which must reproduce Hearth's
docs/sync-blocks/vectors.json; no chunking library), upload and
download by manifest in the core and the HTTP crate, and the simulated
Hearth's section 21. The reference model does not change. `CONTRACT`
moves to a commit holding (e) when that code begins.

## 2026-11-24, night: the core follows the rulings (sync-core)

The engine is in line with docs/sync.md 3.17 and contract 2026-11-24 (c)
(`CONTRACT`: 5a7281a). Per ruling:

- R18: a local move the rights refuse (inside, out of or into a read-only
  mount, or a late 403) is undone on the device and not listed; listed
  `read_only_move` only if it cannot go back.
- R19: an unknown hash on Hearth is not a difference (I8's check and the
  planner use the verified etag and size); a hash that arrives and
  differs makes a download, never an upload.
- R8: an item moved out of a folder the other side deleted survives at
  its new place (its base, and that of what is below it, is forgotten, so
  it is copied to the side it is gone from); a direct delete against a
  move stays cell D.
- R10: a name this device cannot hold leaves only the name behind
  (listed `other_name`); content and a folder's contents keep syncing.
- R4: of two local names one in NFC, the synced one, else the NFC one,
  else the first by bytes syncs. R7: simple folding without a second
  normalisation; the Unicode version named in docs/decisions.md.
- R3: the device label (`device` when nothing is left). R16: the exact
  default ignore list; ignored items are a count (`Observation::ignored`),
  never problems. R14, R17: the engine's names compared as the volume
  compares; a temp file no operation names goes to the holding area,
  never unlinked; a replaced file is never removed before it is examined.
- R1: the mass-change guard counts plain overwrites and deletes of files
  against the mount's synced files; conflict-copy replaces do not count.
- R5: `Engine::confirm_replaced_root` (a new root with no history). R6:
  a mount that returns syncs again by content; `Engine::keep_in_my_files`;
  a folder shut out holds its name (others are the clash). R9: listed
  `read_only_edit`. R12: short of space, proven entries are emptied
  before their days. R15: the circle-breaking parking name is now one of
  the engine's own temp names, followed by the scanner. R2, R11, R13: as
  built.
- Found by the 20,000-case runs and fixed, with a named regression: a
  deleted folder kept for ever by the base of a child whose move back is
  listed (bases of children gone from both sides are now forgotten).
- Tests: 120 in the core (12 for the rulings in tests/rulings.rs), the
  store's 8 and its crash test. Both random-run properties passed 20,000
  cases each after the last fix, and a second independent 20,000 each.
- Not done: a test of R6's returning mount (the test kit's Hearth has one
  mount); the client's display of the ignored count.

## 2026-11-24, night: rulings on M1 to M16 and the judges' disagreements

Docs only. Decided in Hearth's docs/sync.md 3.17 (R1 to R19); the table
of who changes is in docs/contract-questions.md, "Rulings". Next, in
code: the engine (R8, R10, R16, R18, R19), the model (R1, R4, R8, R10,
R16), the simulator (R10, R16, R17); then `CONTRACT` moves to the
contract's entry (c).

## 2026-11-24, later: CI findings fixed, contract (b) followed (sync-core)

- The build copy's CI (2,048 cases) found two faults in the
  case-insensitive property test, and local runs of 20,000 cases found
  four more. Fixed at the root, each with a named regression test in
  crates/core/src/tests/props.rs: a folder read where names pass between
  nodes (a store constraint error: moving nodes now let go of their names
  first); a folder Hearth deleted around a listed item (it now stays with
  the item); a circle of waits through folders not yet on disk (broken by
  a parking name); a folder deleted on disk that Hearth moved onto a name
  the disk gave another folder (Hearth's keeps the name, the other steps
  aside).
- The engine follows contract 2026-11-24 (b), commit a0e967e: move
  markers for entries gone with a folder, the amended rule 6, `rootSize`.
- Property cases: the nightly workflow runs 200,000 per property; CI on
  every push 2,048; here the case-insensitive and the case-sensitive
  random-run properties passed 20,000 cases each, clean, after the last
  fix (the runs before it found the faults above at 627, 2,990, 13,105
  and 17,088 cases).
## 2026-11-24: documentation catch-up (docs only)

- README: the status and "What exists" now name the reference model and
  say which crates are still placeholders; `ci/cargo.sh`'s settings and
  the random tests' settings listed.
- AGENTS.md: the standing rule (README, AGENTS.md and the roadmap in
  every merge; the roadmap is the Hearth repository's), helpers'
  worktrees and small rebased merges, the mirror run by the coordinator
  only, scratch on disk.
- Seen, not changed: `CONTRACT` pins the contract before its changelog
  entry "2026-11-24 (b)" (the answers to Q1 to Q6); `ci/cargo.sh` does
  not pass `MODEL_SEEDS` and `MODEL_FIRST_SEED` into its container.

## 2026-11-24: the reference model and the checkers (sync-model)

Done:

- `crates/model`, written from docs/sync.md and docs/sync-api.md only
  (and docs/observation.md for what can be seen); it depends on no crate
  of the workspace. Name rules of Hearth and of each volume, conflict
  copy names; the decision table of sync.md 3.5 as a three-way merge
  (`reconcile`); one checker per guarantee I1 to I13 and the mass-change
  guard, over a trace of observations; the settled outcome, exact where
  the plan fixes it and as a set of allowed outcomes where the order of
  devices is free; a seeded scenario generator weighted toward the nasty
  cases, the names corpus of sync.md 7.7, a plain-text scenario format
  and a shrinker.
- docs/model.md (the rules in prose, the allowed-outcome sets, the
  scenario format, how to add a guarantee), docs/model-needs.md (what a
  runner must observe, and how to fill it from docs/observation.md),
  questions M1 to M16 in docs/contract-questions.md, README section.
- Tests: 19 unit tests; 59 decision-table tests (one per cell, all 46
  cells reached); 18 mutant tests: a naive test sync broken on purpose
  in 17 ways (at least one per guarantee), each caught by the checker
  meant for it while the unbroken sync passes the same scenario; the
  property run of the naive sync, clean for seeds 0 to 999 (CI runs
  100). `cargo fmt`, `cargo clippy -- -D warnings` clean; no unsafe.

Half done:

- Seeds 1000 to 3999 still show six rare cases, listed with their
  scripts in docs/model.md, "Open findings". Not yet settled whether
  the test stand-in, the merge or a checker is at fault in each.

Next:

- The simulator (`sync-sim`) maps the engine's observation to
  `hearth_sync_model::trace::Trace` (docs/model-needs.md) and runs the
  generated scenarios against the engine, calling `check::check_trace`.
- The open findings; answers to M1 to M16.

## 2026-11-24: step 1, the core and the store (sync-core)

Done:

- `crates/store`: SQLite state database (schema 1, forward-only
  migrations, WAL, `synchronous=FULL`, full fsync on Apple systems),
  behind the core's `Store` interface; same contract as the in-memory
  `MemStore` (conformance suite, random batches compared with it, failures
  injected at every write point, a killed writer process leaving only
  whole batches).
- `crates/core`: the engine as a deterministic state machine stepped by
  its host; every outside thing behind a trait (`Fs`, `Remote` with the
  contract's requests and conditions as types, `Clock`, `Random`,
  `Scheduler`); the feed client of contract 6.6 (rules 1 to 7, listings,
  cursor expiry by reason, epoch and instance changes); scanning with
  rename and move detection by file id; hashing at rest; the decision
  table as data and the planner; the executor with resumable downloads
  (ranges, temp files, hash check, swap that keeps the replaced file) and
  upload sessions (chunk hashes, second hash while reading, repeatable
  finish); conflict copies; the holding area with its 7 days; selective
  sync and ignore rules; the root marker, mass-change and server identity
  guards; error classes and backoff; recovery after a crash; the
  observation interface and the guarantees as functions; the photo
  uploader's shapes.
- Tests (all green, `cargo clippy -- -D warnings` clean): 102 in the core
  (every cell of the files and folders tables end to end by name, the
  creations, rights, names from the corpus, guards, the holding area,
  cursor expiry and restored servers, lost answers, corrupted downloads,
  a crash between every two steps of a scenario, a store failure at each
  of 60 write points, a deleted database, the same seed giving the same
  run, the store contract, and property tests: random changes on both
  sides on a case-sensitive and a case-insensitive volume with random
  crashes, a replayed feed, names over the corpus' alphabet); 8 for the
  SQLite store against the same contract and random batches compared
  with the in-memory store; a killed-writer crash test; the budgets
  benchmark (docs/performance.md). Property cases run locally: 1,024 per
  property; the nightly workflow runs 200,000.
- The random tests found, and the code now handles: a resync listing
  that removed what its last page delivered; swapped names waiting on
  each other (now untangled through a parking name); a move into a name
  whose holder Hearth itself moved there; folder moves whose children
  were renamed at the same time; and a gap in the contract's feed rules
  (docs/contract-questions.md Q6).

Not done in step 1 (by the plan's split or the brief):

- The real file system (`crates/fs`), HTTP (`crates/remote`), the CLI, the
  simulator (`crates/sim`) and the reference model (`crates/model`) are
  other helpers' work.
- Exec bit and mtime-only changes are not synced; folder size prompts are
  not asked (docs/contract-questions.md Q4, Q5).
- Moves between mounts are done as delete and create, not as the
  server's id-keeping move.
- Parallel transfers: one operation step at a time; the host may later run
  steps of different operations side by side.
- The holding area is not trimmed early when the disk runs short.

Next: sync-sim drives the core through `Env` and `Engine::step`
(docs/observation.md); sync-model checks the guarantees over traces.
