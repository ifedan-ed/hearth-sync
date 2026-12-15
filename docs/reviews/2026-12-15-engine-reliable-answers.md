# Answers to the review of E90 (branch engine-reliable, 2026-12-15)

One by one, to docs/reviews/2026-12-15-engine-reliable.md.

1. Fixed. The tests now go on after the cut in five ways (`After` in
   crates/core/src/tests/e90_own_move_after_a_stop.rs): a start, news of
   everything, no news at all before the failed step's own retry, news
   of the folder entered alone, and news of the folder left read to
   rest before news of the one entered. The folder's test runs all
   five over the same volumes, contents and destinations (40 scenes),
   and there is a file's test (10 scenes) and a share's own folder's (5).
   With the step's half turned off (the new branch of `op_move_local`
   never taken), the three tests fail at "no news": `delete_folder` and
   `make_folder` for the folder, `delete_file` and `create_file` for the
   file, the share listed. With it on, all pass.

2. Fixed. docs/core-design.md, "A folder's identity": the list of where
   identity is decided names `moved_here_by_the_journal`; the rule for a
   volume without birth times states the exception (a folder found at
   the place a move in the journal was taking it to, under its number,
   by the look every finished rename is given); and the reused number at
   exactly the target is written among the limits (limit 9: the
   person's delete of the folder reads as "emptied"; nothing lost; a
   file is not taken so).

3. Fixed, by asking more of a file, not by leaving files out. Files
   need the step's half as much as folders do: with it off, the file's
   "no news" scene sends `delete_file` and `create_file` (the retry
   reads only the folder left). So the step asks a file at the target
   for its number and for `scan::same_file` (the birth time where both
   readings have one, else size and time), which the engine's rename
   leaves as they were (`is_the_item_this_move_renamed`). Scene:
   `e90_a_file_made_at_the_target_under_the_freed_number_is_not_the_moved_file`
   (after the cut the person deletes the moved file and makes another of
   another size at the target, under the freed number: it goes up as a
   new entry, never as a version of the moved one).

4. The order is possible, and it stopped the share. Scene:
   `e90_an_empty_shares_folder_the_engine_moved_is_not_taken_for_the_persons`
   (an empty share's folder that Hearth moves into another folder, the
   five ways on). Before the fix below it failed where the folder left
   was read first: the share's folder was noted gone, the empty folder
   at the target refused as "made after it was seen missing", and the
   share listed `mount_root_missing`. Now a note of the folder gone does
   not count against the folder a row in the journal names
   (`folder_the_engine_moved`, used by the read's half and the step's):
   it was seen missing because the engine moved it. Found so, it is
   planned again and read through, as a mount's folder found back at its
   own place is. The ruling of 2026-12-02 ("full or empty, is theirs")
   stands for a folder the person made after the mount's was seen
   missing; here no person acted.

5. The scenes found a fault, in files as in folders and on every
   volume: news of the folder left, read to rest, then the quiet period
   (`Config::missing_confirm_s`) confirmed the item gone before the
   step was tried again or the folder entered was told, and the device
   sent a delete (`delete_file`, `create_file` for a file). A read of
   the folder left alone cannot know the engine's rename; the journal
   can. Fixed: an item read missing that a move of the engine's own
   in the journal took to its target, and that stands there by the look
   the step gives it, is not confirmed gone by the quiet period
   (`moved_to_by_the_journal`, `settle_missing`): the folder it entered
   is read, and the read finds it (a file by size and time, a folder by
   the witness). With nothing of the item at the target the row changes
   nothing, and the quiet period decides as ever. (A first form held
   every item with a move in the journal back; the named scenarios
   races/local-move-*-delete-then-scan and crash-move-file-edit-04-nfs
   caught it, 11 of them: the person's delete before the move was made
   never settled. It was never pushed.) The two orders
   (`After::TargetOnly`, `After::OldThenTarget`) are in all three tests.

6. (Second reading.) Confirmed: the hold asked for the read of the
   folder entered at every settle, with no end when that read failed.
   Fixed (`held_at_its_moves_target`, crates/core/src/engine/scan.rs;
   docs/decisions.md): the folder is queued once for each time the item
   is noted missing (`Missing::entered_read`); while it is listed as
   not readable (`unread`) or stands under a moving name nothing is
   queued, and the item stays held, since the look still finds it at
   the target: the folder's read comes by the slow timer of unread
   folders, a hint, or its leaving the moving name. After a read that
   was made and left the item missing the hold ends and the rules as
   they were decide. The hold now also comes before the full scan's
   confirmation: a full scan that could not list the folder entered
   would otherwise confirm the item gone and send the delete the hold
   is there to stop. Of the two forms offered, the first in spirit
   (wait on the listing's own slow timer), with the second's bound of
   one queued read; "fall to the rules as they were" is kept for a read
   that was made, never for one refused, so that no refused listing
   turns the engine's rename into a delete.
   Regression test:
   `e90_an_item_held_at_a_target_that_cannot_be_listed_is_neither_spun_on_nor_deleted`
   (the file's scene, the cut, news of the folder left, then only
   `home-dir`'s listing refused, the test kit's new `unlistable`): the
   engine rests within 200 steps with the clock standing still, three
   times across the quiet period; no delete is sent while the file
   stands at the target; a new file elsewhere goes up meanwhile; with
   the listing given back the record is finished, nothing listed. On
   the head before the fix (a1b5482) it fails with no rest (below).
   The note on `folder_the_engine_moved`: its text now says it is a
   question with effects and where alone it is asked.

## Tests run

On the test machine: the four tests of e90_own_move_after_a_stop.rs
pass at this head, and three of them fail with the step's half off
(above). The whole set on this head (fmt, clippy, core, the simulator's
tests with the model, quick 0 to 199) is in docs/progress.md.

After the second reading: the new test fails on a1b5482 ("no rest in
200 steps, 108 listings asked", the four others passing) and all five
pass with the fix. The whole set on the fixed head is in
docs/progress.md.
