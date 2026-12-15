# Answers to the review of the cut matrix (branch engine-cuts, 2026-12-15)

One by one, to docs/reviews/2026-12-15-engine-cuts.md. All four
findings were right. Answering the first found two more faults of the
kind the branch is about; they are fixed here, by the same rule.

1. Fixed. `End` now carries the conflicts the store records (where the
   item is whose name both versions wanted, where the copy is, its
   content), the recovered rows (where each was found, its content)
   and the folders of both sides, so an empty folder is compared too
   (`FakeFs::user_folders`, `FakeRemote::folders`, new in the test
   kit). M3 is caught: 24 of 7,020 call cuts and 249 of 8,703 stops.

   With the conflicts compared, the matrix failed at the head as it
   stood, in two scenes that had passed (60 of 5,904 call cuts and 228
   of 7,021 stops then):

   - "a file edited on both sides": the download keeps the replaced
     file beside the new one as a conflict copy. A cut between that
     copy's rename and its record (a stop, or the flush after it
     failing) left the resumed step with a comment that said "the
     scanner finds the copy as a new file": it did, the copy went up,
     and no conflict was recorded for the version that lost (I9). The
     copy's place was already in the transfer's row before the rename;
     the step now finishes the record from it
     (`conflict_copy_record_after_a_cut`, crates/core/src/engine/exec.rs:
     the copy's node, the one a read gave it meanwhile or a new one,
     and the conflict's row, once).
   - "a folder made here where Hearth makes a file": Hearth's file
     steps aside on Hearth (R11). A stop between Hearth's answer and
     the batch that records it left the file under its conflict copy's
     name on both sides and no conflict recorded. The copy's name is
     now written into the operation's row before the request, a start
     keeps such an operation (`start_recover`), and its step, finding
     Hearth's entry under the name the row names, finishes the record
     (`op_aside_remote`).

   Nothing was lost by either; a conflict the person should have seen
   listed was not. The matrix is their regression test (it fails with
   either fix out: the first as above; N2 and N3 below for the second).

2. Each part is now held, by a run that fails without it. The conflicts
   in `End` hold the start's and the resync's lines (M8: 8 of 7,020
   call cuts and 249 of 8,703 stops). For the read's journal rule a
   sixteenth scene was added, as the review proposed in kind: an empty
   folder that steps aside ("an empty folder put in place of a file its
   share will not delete": the ruling on seed 21452, the folder renamed
   on the device to a conflict copy's name; the start of every scene
   gained a share that gives no right to delete, with one file). With
   the rule's `ConflictAsideLocal` out (M7): 3 of 7,020 call cuts and
   22 of 8,703 stops fail, on the volume without birth times. (A first
   form of the scene, a folder renamed onto a name Hearth takes at the
   same moment, ended differently by the order the two changes were
   read in, with no cut at all; it was dropped for one where only the
   device changes.)

3. Done as preferred: the power cut now loses content and any suffix
   of the store's pending batches.
   - `FakeFs` records every file the engine writes through `Fs`
     (`create`, `write_at`, `truncate`) with the content of its last
     `sync_file`, and `power_cut` gives each such file that content
     back (empty for one made since). What a test writes as the person
     counts as saved.
   - `stopped` runs each power cut once for every number of the
     store's pending batches that may survive (`lose_unsynced(keep)`
     for 0 to all), oldest first.
   - M4 (the step aside's rename never flushed): caught, 104 of 8,703
     stops. M5 (a download's file never flushed): caught, 4,693 of
     8,703 stops.
   - The whole core suite runs with the new power cut (the power-cut
     property and the crash tests use the same `FakeFs::power_cut`):
     1,068 passed, nothing else changed.
   - What is still not modelled is said in the module's text, in
     `FakeFs::power_cut`'s and in docs/decisions.md: some of the
     pending changes of names undone and others not (all or none); a
     file keeping a part of what was written since its flush (all or
     none); a torn batch (the store's own tests hold a batch whole or
     absent). For Hearth's docs/todo.md, Sync: "the cut matrix's power
     cut undoes unflushed names all or none and unflushed content all
     or none; partial loss of either is not proven" (the coordinator
     has the line; this repository cannot change that file).

4. Reworded as proposed, and the rule now names what the matrix
   compares and points to the module's text for what its power cut
   loses (AGENTS.md, "Rules the core keeps", the transfers' paragraph's
   neighbour).

5. Nothing needed; noted.

## The changes tried against the matrix (the review's and two more)

Each is a copy of the head with one change, the two matrices run on it
(release). All are caught.

| | Change | Caught by |
|---|---|---|
| M1, M2 | (the review's: the step's half off; the name not in the row) | as the review found |
| M3 | after a cut, the step finishes the record without the conflict's row | 24 of 7,020 call cuts, 249 of 8,703 stops |
| M4 | the step aside's rename never flushed | 104 of 8,703 stops |
| M5 | a download's file never flushed | 4,693 of 8,703 stops |
| M7 | the read's journal rule without the step aside | 3 of 7,020 call cuts, 22 of 8,703 stops |
| M8 | a start and a resync do not keep a step aside named in its row | 8 of 7,020 call cuts, 249 of 8,703 stops |
| N2 | a start does not keep a step aside on Hearth named in its row | 128 of 8,703 stops |
| N3 | the copy's name not written into the row before the request to Hearth | 128 of 8,683 stops |

## Tests run

On the test machine, on the answered head: both matrices pass (7,020
call cuts, 8,703 stops; 22 s in release); fmt and clippy clean; core
1,068 passed (6 ignored); the simulator's tests with the model all
passed; quick 0 to 199, 0 failed, no difference from its list; a fresh
range, 143000 to 143399, 4 of 400 fail (143094, 143189, 143213,
143267), the same four with the same findings and counts on main
5a63096 run beside it.
