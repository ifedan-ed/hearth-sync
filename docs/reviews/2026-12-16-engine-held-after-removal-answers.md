# Answers to the review of E100 (2026-12-16)

The review is docs/reviews/2026-12-16-engine-held-after-removal.md.
Each finding in its order.

1. Fixed. The block is now one function,
   `drop_bases_of_other_mounts_items`, called by the read that finds
   the mount's folder gone or replaced and by
   `forget_removed_folder_of_returned_mount` for what it removes.
   Regression test
   `e100_the_same_when_the_share_leaves_and_returns_before_any_read`
   (P9's scene: the move journalled, the file out, the share's folder
   removed, the person's folder made, the file in, the share leaving
   and returning before any read). Without the call in the returned
   mount's path it fails with `delete_file` sent; with it nothing is
   deleted, moved or made on Hearth. The decision says both places and
   why a mount that left is not one of them.

2. Stated in docs/decisions.md and docs/progress.md: the file carried
   to another folder of home ends twice on Hearth and on the device
   (before: the person's move); a file deleted with the folder comes
   back, and a second delete reaches Hearth. Both accepted by the lead
   as known limits (2026-12-16).

3. Noted, and said in the decision.

4. For the lead; the decision says the rule is left as written.

5. Read at the lead's word. The move that still goes out is a real
   fault and not this branch's (the same on main): the step that sends
   a journalled move looks at the file, not at whether the folder it
   stands in is still the mount's own. To be fixed on a branch of its
   own, with the two scenes kept in the cut matrix; the two listing
   differences are read with it. In docs/progress.md.

6. Noted.

## Tests run

See docs/progress.md for the set on the answered head.

## Answers to the re-reading at 073d7b8

7. Fixed. `note_root_absent` calls `drop_bases_of_other_mounts_items`
   for what it removes below a left mount's folder found gone.
   Regression test
   `e100_the_same_when_a_share_that_left_has_its_folder_removed` (probe
   A's scene: the move journalled, the share leaving, the file carried
   into another held folder and the left share's folder removed, all
   before one read). Without the call `delete_file` is sent; with it
   nothing is deleted, moved or made on Hearth. The decision names the
   three places and says that a file still standing in a left share's
   folder is R6's matter, ruled on apart (branch
   engine-departed-folder-holds).

8. Taken on engine-folder-not-the-mounts (E102): probe B's scene is a
   test there
   (`e102_a_journalled_move_is_not_sent_after_the_file_was_carried_on_and_the_shares_folder_removed`)
   and passes with E102's guard, which finds no folder of the mount's
   at the place and drops the move.

9. Fixed: the blank line is back before the heading of 2026-12-15.
