# The model, twelfth review: 9dd6134..cd3c5bd (2026-12-05)

Branch review-model12, at the model's cd3c5bd (code head bd58e1d).
Scope: `git diff 9dd6134 cd3c5bd` (16 files, about 2,550 lines): the
fixes of the eleventh review (docs/reviews/2026-12-05-model-delta-4.md,
origin/review-model11 fd6d9bf), the lead's rulings since (R1 counts by
the mount's identity; ruling (a) on both sides; R19 asks a complete
download; the line counts only synced bases; a mount folder waiting at
its old place stays rowless; NTFS keys per UTF-16 unit), seeds 54821,
57715, 58489 and 59779, and the six mutants the eleventh review found
unnoticed. Judged against the plan (Hearth docs/sync.md: 3.5, 3.8, 3.11,
3.17 R1, R19, R22 and the rulings as docs/model.md quotes them) and the
contract (docs/sync-api.md at the `CONTRACT` pin). The engine's planner
was not opened.

The view below was formed before reading the eleventh review; its
findings are checked at the end.

Every claim has a run. Logs are in the worktree's `.work/logs` (not in
the commit; the exact command is each log's first line). The probes are
ignored tests in crates/model/tests/review12_greens.rs and
review12_names.rs; each fails at cd3c5bd for its finding's own reason,
and each has a `review12_holds_*` control that passes (not ignored).
All of them: `.work/logs/probes-5.log`. The red seeds of the spans are
ignored tests in crates/model/tests/review12_seeds.rs (finding 4).

## Summary

| # | Severity | Kind | What |
| --- | --- | --- | --- |
| 1 | Must fix | false green | the 3.5 adopt check (E84) reads only `RequestKind::MountRead`, which no trace producer emits: it judges no run, the simulator's or the stand-in's |
| 2 | Must fix | false green | I4: one `corrupt` fault anywhere in the run, on any file, excuses every later torn download of a hash-null entry on that device |
| 3 | Should fix | false green | R1's line: a file the person moved out of the mount and edited before the look stays in the line (the disk's look ties the places by content only) |
| 4 | Must fix | red gate, older than the range | both new spans are red: seeds 62121, 63648 (span 62000), 64928, 65078, 65625 (span 64000); all five fail the same at 9dd6134 |
| 5 to 10 | Notes | | held probes, mutants, the authors' open points, NTFS table, the eleventh review's findings |

No blocking finding.

## Findings

### 1. Must fix, false green: the adopt check judges no run

crates/model/src/check.rs:7455-7470 (`check_equal_adopted`). The fix of
the eleventh review's finding 4 hears a path only from a read of its
mount's feed to the last page, `RequestKind::MountRead { mount,
last_page: true }` (crates/model/src/trace.rs:420). Nothing emits that
kind: the stand-in's reads are all `RequestKind::Changes`
(tests/common/mod.rs:2228, 2274, 2479, 2841), and the simulator's
adapter maps every read to `Changes` or `Tree`
(origin/sim-final crates/sim/src/model.rs:960-961: `("changes", _) =>
vec![mt::RequestKind::Changes]`). So 3.5's creation row after a lost
record (E84, the simulator's seed 22768) is judged in no property run
and in no simulator run; only the hand-made trace of
`sim_22768_*` (tests/regressions.rs, which builds a `MountRead` by hand)
reaches it.

    Work makes n3 c9; settled; its row is lost (died)
    a read of the feed (as every producer traces it: Changes, Done)
    Work uploads c9 to n3 again, refused 409

Home is the only mount, Hearth holds `n3` with `c9` under the entry the
device heard, and the bytes go again: nothing is reported. The same run
with the read named as `MountRead` of home is reported
(`review12_holds_finding_1_a_named_read_is_judged`). The authors list
this ("judges nothing until the engine emits MountRead"); docs/progress.md
says so too. It is the check the simulator's E84 found a real engine
fault with, and it is now silent for every engine run. Until the
adapter and the stand-in name the mount and the page's end, the check
should not be off: either a read the trace does not name counts where
it can only be one mount's (one mount present), or a run whose reads
name no mount is the runner's fault (Guarantee::Runner), so the gap is
seen instead of passing green. The stand-in should emit `MountRead` so
that the property runs judge the check at all.

Probe `review12_finding_1_the_adopt_check_judges_a_read_as_any_engine_traces_it`;
controls `review12_holds_finding_1_a_named_read_is_judged`,
`review12_holds_finding_1_the_stand_in_never_names_a_read`.
Logs: probes-1.log, probes-5.log.

### 2. Must fix, false green: one `corrupt` fault excuses every later torn hash-null download

crates/model/src/check.rs:4588 and :4634 (`check_i4_i5`). The fix of the
eleventh review's finding 3 (the lead: "R19 relaxes the hash check only;
the bytes placed must still be a COMPLETE download of the announced size
and etag") takes a hash-null entry's unknown content as agreed only on a
device with a `corrupt` fault. `corrupted` is a set of device names,
filled at the fault and never emptied: one fault anywhere in the run, on
any file, excuses every later file of the device. A `corrupt` fault
alters the device's next download (`corrupt_next_download`,
tests/common/mod.rs:2135), and nothing after that one.

    web create G c7; fault A corrupt 1; settled
      (A's download of G is altered, refused by its hash, fetched again)
    web mkdir F; settled; admin backend-retype F c1 (hash null); settled
    wrong run: A's F, on the disk and in its row, holds c1-half-written

Nothing is reported. The same torn `F` with no fault in the run is
reported (`review11_finding_3_*`, an ordinary test now). The eleventh
review asked for "a `corrupt` fault since the last settled point"; the
tighter reading is the download the fault altered: excuse the unknown
content only at the path (entry) of the device's first download after
the fault.

Probe `review12_finding_2_a_corrupt_fault_on_another_file_excuses_a_torn_hash_null_download`.
Logs: probes-1.log, probes-5.log.

### 3. Should fix, false green: a move out of the mount with an edit stays in R1's line

crates/model/src/check/guard.rs:2076 (`moved_out_on_the_disk`), used by
`line_total` (:2025). The fix of the eleventh review's finding 2 ties a
synced row to its new place by content: a row whose place the device's
last look no longer holds, and whose content the look holds at a new
place of another mount. A file the person moved out of the mount and
edited before the engine looked is not found, and stays in the line.

    Team: a c1, b c2, c c3, d c4, synced
    the look: Team/a gone, home a with c9 (moved out and edited)

`line_total` gives 4; with `c1` at home (no edit) it gives 3. The
ruling (a): "Files moved out of the mount, by Hearth or by the person
(once the disk shows them gone from the mount and present elsewhere),
are not to stay." The engine follows a person's move by the file's
identity (3.4), edit or not, and the trace has the person's act
(`Act::Rename`); a disk's look having no ids is the model's limit, not
the engine's. Each such file makes the line one larger, and with it the
quarter: a removal of a quarter of what is truly left passes unasked
(at the plan's sizes, a mount of 300 with 100 moved out and edited, 51
removals: 51 > 200/4 is due, 51 > 300/4 is not). The stand-in reads its
line by the same function (the eleventh review's note 11), so no
stand-in-built test can see it. Follow the person's renames of the
trace (with the moves `disk_change` already reads) rather than the
content.

Probe `review12_finding_3_a_move_out_with_an_edit_stays_in_the_line`; control
`review12_holds_finding_3_a_plain_move_out_leaves_the_line`.
Logs: probes-1.log, probes-5.log.

### 4. Must fix, red gate (older than the range): five seeds of the new spans

The two spans asked for, release, `MODEL_SEEDS=2000
MODEL_REPORT_EVERY=1 MODEL_REQUIRE_CELLS=1`, both reaching all 40 cells:

- 62000-63999: red, seeds 62121 and 63648 (span62000-cd3c5bd.log);
- 64000-65999: red, seeds 64928, 65078 and 65625
  (span64000-cd3c5bd.log).

Each shrunk scenario is in crates/model/tests/review12_seeds/ and runs as
an ignored test in review12_seeds.rs; each draws the same findings at
9dd6134 (seeds-9dd6134.log against seeds-cd3c5bd.log): older than the
range, met now because the spans are new. Traced step by step
(seed-steps.log) for the two short ones:

- 62121 (I10, engine_name not listed): the web names a file
  `d1/x.hearthtmp`; Lap lists it `engine_name` (R14); encryption is
  required, Lap's person makes `d8` (refused 403 `e2ee_required`) and
  moves `d1` to `d8/d12`. The stand-in drops the Hearth listing at the
  move, though Hearth still holds the entry at that name and the move
  waits. A fault of the stand-in; the checker is right.
- 65078 (I7, "expected content c57 gone"): the web moves `d9/n2` into
  `d9/d11` while Desk and Lap are offline; Lap moves `d9/d11` to `d14`;
  Desk, which saw `n2` at `d9/n2`, deletes `d9`. By R8 the file moved
  out of the deleted folder survives, and the stand-in ends with
  `d14/n2` (c57) on Hearth and both disks. The I7 "gone" rule reads
  Desk's delete as a delete of `n2`: a false red of the checker, the
  class of seed 57715 (the file reached the folder that left by a web
  move the deleting device never saw).
- 63648 (I10, a `holds_listed` folder not left untouched: Desk denies a
  deep file; Phone-1 deletes a folder above it, the web moves another),
  64928 and 65625 (shrunk to the runner rule "no device paused at
  Settled": a folder of 51 or more files moved by the web or another
  device into a place the device denies or deletes; Lap pauses
  `mass_change` and the run settles paused; at full size I1, I8, I10
  and, in 65625, a pause the checker finds not due): not narrowed.

As with the eleventh review's findings 8 and 9, the proof's gate stays
red until each is fixed or ruled.

Logs: span62000-cd3c5bd.log, span64000-cd3c5bd.log, seeds-cd3c5bd.log,
seeds-9dd6134.log, seed-steps.log, probes-5.log.

## Notes

5. Held: rows under a mount folder waiting at its old place. I8's
   `waiting_mount_folders` (crates/model/src/check.rs:4483, used at
   :5619) takes every device item under such a folder as recorded,
   history or not, row right or wrong. A false row there (Lap's row of
   `Club/f` holding `c9`, disk and Hearth `c5`, no restore) is still
   reported by another checker
   (`review12_holds_a_false_row_under_a_waiting_mount_folder_is_reported`;
   the same false row with no move is reported too,
   `review12_holds_a_false_row_elsewhere_is_reported`). A row
   dropped under the waiting folder by a device that kept its history
   passes (`review12_holds_a_dropped_row_under_a_waiting_folder_with_history_passes`).
   The ruling was given for a restore without history; the code reads
   it for every device. Harmless as far as found (3.5 adopts equal
   content when the folder moves), but the lead may want it scoped.
6. Mutants (each a copy of cd3c5bd with one exact replacement,
   `.work/mut/mutants.py`; the release suites but properties and
   replay, the review11_* binaries included; one log each,
   `.work/logs/mut-<name>.log`). Killed: `altered-always`,
   `moved-out-none`, `has-left-no-hash`, `has-left-not-followed-only`,
   `taken-back-below-off`, `engine-deleted-off`,
   `removed-before-leaving-kept`, `aside-never-cleared`,
   `crossing-by-place`, `versions-nfc-from`. Not noticed by any test:
   - `waiting-any-listing` (any `other_name` listing exempts the rows,
     not only a waiting mount folder): no test has an `other_name`
     folder with rowless or false rows below it;
   - `pair-ended-any` (every device item with an `other_name` pair is
     skipped by I10's untouched rule, whether or not its pair ended):
     no test touches such an item while its pair stands; see note 7;
   - `in-use-first-spelling` (the file in use found by its NFC path
     alone, not the fault's own spelling first): seed 59779's names sort
     so the first is the one named; a scene naming `\u{212b}` would pin it;
   - `mount-read-any-page` (a read short of the last page hears all):
     no test has `last_page: false`;
   - `approval-mountread-unheard` and `upcase-astral`: equivalent while
     nothing emits `MountRead` (finding 1), and while `upcase` checks the
     uppercase's units again after the early return.
   The eleventh review's six unnoticed mutants, re-applied at cd3c5bd
   (`.work/logs/mut11-<name>.log`): all six are noticed now
   (`heard-kept-never`, `adopt-any-entry`, `adopt-hearth-now-unchecked`,
   `hash-never-known-again`, `apfs-no-nfc-after-fold`,
   `t10-known-any-place`), each by the test the authors name.
7. `touched_listed_items`' `pair_ended` (crates/model/src/check.rs:7192)
   asks only that the Hearth end's `other_name` listing is gone by the
   run's end; its comment says "Hearth deleted the entry". A pair can
   end otherwise (the entry renamed on the web, the engine dropping the
   listing). I1 and I8 stand behind most such runs; no wrong run was
   built. Read and mutant only (note 6).
8. The authors' open points:
   - the adopt check judging nothing: finding 1;
   - NTFS letters of the basic plane given an uppercase after the
     volume's table: note 9;
   - the stand-in planning fill-stage losses on rows from before the
     round: not probed. The stand-in counts with the checker's own line
     function, so a fault there moves both judges together (the
     eleventh review's note 11); the property runs cannot see it, and
     a hand-counted table of lines remains the independent judge.
9. NTFS keys against the table. ntfs-3g's `ntfs_upcase_table_build`
   (libntfs-3g/unistr.c: "the table as defined by Windows XP" with the
   Vista and Windows 7 changes) maps Georgian Mkhedruli U+10D0, Cherokee
   U+13F8 and U+AB70 to themselves; the model joins each with its
   capital by present Unicode (`upcase`, crates/model/src/name.rs:361).
   The corpus has none of them, so no generated run meets it. The same
   table maps final sigma to itself (the Windows 7 change of the XP
   row), as the model does. Probe
   `review12_note_9_ntfs_keeps_letters_newer_than_its_table_apart`
   (review12_names.rs); control `review12_holds_ntfs_final_sigma_and_plain_letters`.
   Read from the published table, not measured on a disk.
10. Clippy (`--all-targets -D warnings`) and `cargo fmt --all --check`:
    clean at cd3c5bd (clippy-fmt-cd3c5bd.log) and on this branch with
    the probes (branch-clippy.log, branch-fmt.log).

## The eleventh review's findings

Checked after the view above was formed. Each of its probes is now an
ordinary test (review11_guard, review11_hash, review11_answers,
review11_names), and all pass at cd3c5bd in the debug and release
suites (debug-cd3c5bd.log, release-cd3c5bd.log).

| Eleventh review | State at cd3c5bd |
| --- | --- |
| 1, a count starts again at a mount move | closed (`review11_finding_1_*`; counts keyed by `MountView::id`) |
| 2, the person's moves out stay in the line | closed for a plain move; a move with an edit stays (finding 3 here) |
| 3, any content at a hash-null path passes I4/I5 | closed for a run with no `corrupt` fault; any fault on the device reopens it (finding 2 here) |
| 4, the adopt check hears all of Hearth from one answer | closed as a false red, by making the check silent for every producer (finding 1 here) |
| 5, a departed item hidden by a new file | closed (`Items::has_left`; the lead's ruling on heard arrivals; mutants `has-left-*` killed) |
| 6, NTFS joins letters outside the basic plane | closed (`review11_finding_6_*`); the basic-plane kind is note 9 |
| 7, the swap mark kept for good | closed (`aside` ends with the swap; mutant `aside-never-cleared` killed) |
| 8, seed 54821 | closed (`review11_finding_8_*`; mutant `removed-before-leaving-kept` killed) |
| 9, seed 57715 | closed (`review11_finding_9_*`); seed 65078 (finding 4) is the same class by another path |
| notes 12, 15 | closed (`review11_note_12_*`, `review11_note_15_*`; mutants `engine-deleted-off`, `taken-back-below-off` killed) |
| note 13, six unnoticed mutants | closed (note 6) |

Seeds 58489 and 59779: their tests (`seed_58489_*`, `seed_59779_*`)
pass; the fix of 59779 is pinned only by that seed (mutant
`in-use-first-spelling`, note 6), and 58489's by none beyond the seed
(`pair-ended-any`).

## What ran

All at cd3c5bd unless said; heavy work on syncrun (bench_FIRST=1, at
most three slots) and x86run.

- Debug suites (`cargo test -p hearth-sync-model --locked
  --no-fail-fast`): 1,143 passing, 8 ignored (debug-cd3c5bd.log).
- Release suites (the same with `--release`): 1,143 passing, 8 ignored
  (release-cd3c5bd.log).
- Clippy and fmt: note 10.
- Property spans 62000-63999 and 64000-65999: finding 4.
- The probes: probes-1 to probes-5 (probes-5.log is the final one: the
  three finding probes, note 9's and the five seeds fail; the seven
  `holds` tests pass).
- 16 new mutants and the eleventh review's 6 (note 6).
- seeds-cd3c5bd.log and seeds-9dd6134.log: the five shrunk seeds on the
  model at cd3c5bd and at 9dd6134; seed-steps.log: 62121 and 65078 step
  by step.

## What was not checked

- Seeds 63648, 64928 and 65625: not narrowed past their shrunk form.
- The adopt check with a mount moved between the read and the upload
  (the path told is read at the upload's path).
- Note 7's broader `pair_ended`: no wrong run built.
- The stand-in's fill-stage losses (note 8).
