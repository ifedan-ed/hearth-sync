# Answers to the review of a folder gone from under a step (2026-12-16)

The review is docs/reviews/2026-12-16-engine-folder-gone.md. Each
finding in its order.

1. Fixed. `hold_recovered` names the kept file after the original's
   last name where one is known (`1-f.txt`; the number before it keeps
   two of one name apart), and after the name it was found by
   otherwise. The window's listing starts with the path the file had
   (`d/f.txt: its folder was moved or removed while sync held this
   file for a check; kept here`). Test
   `e96_a_file_kept_in_recovered_keeps_its_name_and_is_listed_with_its_path`.
   The client's "recovered after a crash" wording has a line for
   crates/cli's owner in docs/progress.md.

2. Done, the better way the review weighs: the file is placed in the
   nearest folder above that still stands, found by `stat` alone
   (`window_file_to_the_nearest_folder`). A replaced version is placed
   under a conflict copy's name with its picture and the conflict's
   row, and syncs (I9); a removal's save is placed under its own name,
   or a conflict copy's where that is taken, and goes up as the
   person's file. `recovered/` is the last resort, when no folder above
   takes the file. docs/decisions.md (2026-12-16) says what the first
   form cost, why this one is sound, and the limit that remains (the
   file does not follow a folder the person moved; in the last resort
   the version is on this device only). docs/core-design.md names the
   case in both places that speak of `recovered/`. Tests: the two
   window scenes now end with the save in the tree and on Hearth and
   nothing in `recovered/`;
   `e96_the_replaced_version_placed_above_is_a_recorded_conflict_copy`.

3. Written up in docs/sim-findings.md. 157172 is the engine's and is
   fixed here as E96's third form (`op_move_local` reads the folder
   the item goes into; test
   `e96_an_item_hearth_moved_into_a_folder_replaced_by_a_file_does_not_spin`,
   which does not settle before the fix). 157344 was read first: the
   device's copy reached Hearth and was answered before a person in
   the web app replaced it, and the delete on the outside storage came
   after; the world judge's, not a loss. 157123 is the model's. 157143
   and 157279 are not yet replayed and are listed so.

4. Noted. The third-try rule is unchanged; what follows it is finding
   2's.

5. Done as a test beside the window scenes:
   `e96_the_window_with_its_folder_gone_stopped_at_every_write_keeps_the_save`
   stops the engine at every write to its store after the folder went,
   in both scenes, the folder moved and removed, the folder above
   taking the file and refusing it, as a kill and as a power cut for
   every number of pending batches kept. Every run must rest with the
   save in the tree and on Hearth, or kept once in `recovered/` and
   recorded, and nothing under the temporary name.

   A second test cuts every call of the disk after the folder went,
   the same engine going on and a new one started
   (`e96_the_window_with_its_folder_gone_cut_at_every_disk_call_keeps_the_save`).
   It found a hang that is not the window's and is in main's code too,
   fixed here as E101 with a test of its own (a folder listed as not
   readable and then removed was read again and again for ever;
   docs/progress.md). The stop test found a fault of the test kit's
   power cut (a rename undone into a folder the person had removed),
   fixed in the kit.

6. Kept as it is, and said in docs/decisions.md: where the tree has no
   path for the item the listing names the temporary path. No scene
   reaches it (the window holds the reads that would move the node),
   so no code was written for it.

7. Noted; nothing needed.

8. Fixed on engine-folder-keeps-name (6971dd6) and merged in here.

## Tests run

See docs/progress.md for the set on the answered head.
