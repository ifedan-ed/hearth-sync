# Answers to the review of E98 (branch engine-removed-mount, 2026-12-16)

One by one, to docs/reviews/2026-12-16-engine-removed-mount.md.

1. Fixed, at the cause, in the planner. An item whose place on the
   disk lies inside another mount than its own, whose folder the
   person removed, is not planned: it waits with that mount, inside
   the mount's one listing (`Planner::moved_into_a_removed_mount`,
   asked in `plan` before the item's own mount is looked at;
   crates/core/src/plan/mod.rs). The pictures below a removed mount's
   folder are kept, as before, so the item's picture still stands in
   the share; that was what had the move planned again each time the
   step turned it back.
   Regression test:
   `e98_a_move_into_a_share_whose_folder_was_then_removed_is_not_sent_and_settles`
   (the reviewer's P1): it settles, nothing is moved, deleted or made
   on Hearth, Hearth keeps the file in home, and the share's folder
   alone is listed. With the planner's rule out it fails, "did not
   settle".
   The step's guard still asks about the item's own mount only. A
   check of the target's mount there was written first and taken out
   again: with it removed and the planner's rule in, both tests pass
   (the journalled move is turned back by its own look, which finds
   nothing at the place), so no run held it. The decision's text says
   which part covers what.

2. Done. `view::mount_folder_removed(store, absent_roots, mount)` is the
   one statement of the two signs; `Planner::root_absent` is a call of
   it, and so is the step's `Engine::in_a_removed_mount`, which adds
   only its own exclusion (the mount's root itself; home is excluded by
   the function, having no folder).

3 to 6. Notes; nothing needed. (6: the step now reads the mounts once,
   as before.)

## Tests run

On the test machine: core 1,073 passed (6 ignored) with both tests of
e98_write_into_a_removed_mount.rs; fmt and clippy clean; the
simulator's tests with the model all passed; quick 0 to 199, 0 failed;
a fresh range, 150000 to 150399, fails the same five seeds as main
05cc1bf (docs/progress.md).
