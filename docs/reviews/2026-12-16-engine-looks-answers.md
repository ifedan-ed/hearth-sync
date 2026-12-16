# Answers to the review of the looks (branch engine-looks, 2026-12-16)

One by one, to docs/reviews/2026-12-16-engine-looks.md.

1. Fixed as proposed. `at_name` lists wherever the volume may answer a
   `stat` of one spelling with an entry held under another:
   `VolumeRules::answers_for_another_spelling` (it takes case for one
   name, or the forms of a name). The module's invariants, the
   decision and the performance table say so, and the known limit (two
   forms side by side, the asked one absent) is in the module's text
   under the volumes it is true of, ext4 and NTFS (finding 5).
   The test kit's disk now holds names as such a volume does (case
   kept, forms compared normalised: `FakeFs::lookup`, and its facts say
   `forms_one_name`, so the probe builds the rules a real APFS
   case-sensitive volume gets).
   Test: `engine::exec::at_name::tests::a_case_sensitive_volume_that_folds_forms_is_asked_for_the_name_held`
   (a file held composed, asked decomposed: the name held is answered,
   by one listing). With the old condition it fails.
   On the scene asked for, the two-step rename stopped between its
   halves on such a volume: I could not make one. The planner compares
   places in NFC (`view::local_place`), so on a volume that keeps case
   it plans no rename that changes the form alone, and the two-step
   rename is entered only for a name of the same key and another
   spelling, which there would be exactly that. The check's fault is
   real by reading and is closed by the condition; it is held by the
   function's test, not by a scene of the rename. If the reader has a
   way into that branch on such a volume, I will add its scene.

2. Fixed by moving those looks onto `at_name`, on every volume that
   may answer for another spelling, with no reliance on the change
   time at all (`renamed_out_of_its_picture`, asked before a download's
   replace, a removal, a move and a step aside on the disk, and before
   an upload, which had no look at the name of any kind). A first form
   trusted an equal change time where the disk reports one; the upload
   scene on APFS's rules failed with it (the rename fell in the tick of
   the save), so it went: the folder is asked, always.
   Tests (crates/core/src/tests/at_name.rs), each on APFS's rules, on
   NTFS's, and on NTFS's with a disk that reports no change time (the
   test kit's new `change_times`):
   `a_file_renamed_by_case_to_an_ignored_name_before_its_upload_is_not_sent`,
   `..._before_its_replace_is_left_alone`,
   `..._before_its_removal_is_left_alone`.
   The cost is in docs/performance.md and the decision, said plainly:
   a listing per file sent, replaced, removed or moved on APFS and
   NTFS, which a first sync cannot carry; it is on no released system,
   and the disk layer's held-name call replaces it before the Mac or
   Windows client ships.
   Two things this changed elsewhere, for the reader:
   - `names_by_code_point::a_name_left_that_no_spelling_waits_for_reads_no_folder`
     counted no listing during a move on NTFS's rules; the move's own
     look is now one, and the test allows it.
   - `at_name` does not judge by the ignore rules what stands below a
     folder parked under one of the engine's moving names (the list
     ignores those names, so everything in a parked folder read as
     gone): two kept regressions of the property tests looped until it
     did not.

3. Corrected: docs/progress.md names seeds 145358 and 145322 and the
   cause the reader traced (the added listing moves an armed crash one
   disk call earlier; no write lost or held).

4. The line for Hearth's docs/todo.md, Sync, sent to the coordinator
   (this repository cannot change that file): "before the Mac or
   Windows client ships, replace the folder listing inside the sync
   engine's `at_name` by the disk layer's held-name call and measure
   it on real APFS and NTFS disks (today: one listing per file sent,
   replaced, removed or moved, and per folder made, on those volumes)".

5. Done with 1 (the module's text).

## Tests run

On the test machine: fmt and clippy clean; core 1,078 passed (6
ignored); the simulator's tests with the model all passed; quick 0 to
199, 0 failed; a fresh range, 151000 to 151399, fails the same eight
seeds as main 05cc1bf, with other totals (docs/progress.md says why).
With finding 1's condition put back to case alone, the function's test
fails; with `renamed_out_of_its_picture` answering "no", the three file
tests fail.
