# Review of E98 (branch engine-removed-mount, 2026-12-16)

The second reader's findings on `git diff main...engine-removed-mount`
(main 05cc1bf, head 06a7188, main merged in): the step's guard in
crates/core/src/engine/exec.rs (`mount_folder_removed` and its use in
`run_op_step`), the regression test
crates/core/src/tests/e98_write_into_a_removed_mount.rs, the archived
seed 144215, docs/decisions.md, docs/sim-findings.md and
docs/progress.md. Read against the contract at the `CONTRACT` pin
(unchanged by the branch), the 13 guarantees and AGENTS.md. The model
(crates/model) was not opened.

Verdict: not approved yet. The fix is right as far as it goes and
changes no outcome of the sets; findings 1 and 2 need a fix or an
answer before the merge. Notes 3 to 6 need none.

## Runs at 06a7188 (the bench machine, the bench runner)

- `cargo fmt --all --check` clean; `cargo clippy --workspace
  --all-targets --locked -- -D warnings` and the same for `-p
  hearth-sync-sim --features model` clean.
- `cargo test -p hearth-sync-core`: 1,072 passed, 6 ignored (265 s),
  the cut matrices among them.
- `cargo test --release -p hearth-sync-sim --features model`: all
  passed (lib 184, the archive with seed 144215 `fixed`, the names
  corpus, determinism, the judges).
- Named set against its list: 1 of 2,566 failed, the one listed, 0
  differences. Quick 0 to 199: 0 of 200 failed, 0 differences from its
  list.
- The reader's fresh range, 152000 to 152399: 4 of 400 fail (152035,
  152119 and 152203 the model's alone, 152146 the simulator's I7, the
  model's alone too); main 05cc1bf run beside it fails the same four
  with the same lines, the same engine steps (182,321) and requests
  (86,561). This branch changes no outcome there. Not classed here.

## Probes (scratch tests, not committed; the branch and main)

Each starts from a synced home file `h.txt` and a share `team` with
`f.txt`, makes one change, waits until its write is in the journal,
then removes the share's folder from the disk and settles.

- P3, an edit of `team/f.txt` (Upload journalled), then the folder
  removed: nothing is sent, Hearth keeps the old content, `team` is
  listed `mount_root_missing`. The same on main (the upload's read of
  the gone file fails there before anything goes).
- P2, `team/f.txt` moved on the device into home (MoveRemote
  journalled), then the folder removed: on main the move went out and
  the file left the share; on the branch the move is dropped, the
  planner's E58 rule makes the device's file a new node of home, sent
  up new (`create_file`), and the share keeps its file; `team` listed.
  The person's change reaches Hearth as a copy, nothing leaves the
  share. Right by the ruling of 2026-12-02.
- P1, `h.txt` moved on the device into `team` (MoveRemote journalled,
  the node home's), then the folder removed: finding 1.

## Findings

1. Required. A move into a removed share is not covered, and loops for
   ever. P1 does not settle (`did not settle: Unbounded`): the planner
   plans the node's MoveRemote into the share again and again (3,337
   operations when the bound stopped it), on the branch and on main
   alike. The node is home's, so `mount_folder_removed(op.node)` is
   false; its picture still stands at `team/h.txt` (a present mount's
   folder noted gone keeps the pictures below it), the step finds
   nothing there and the planner plans the same move. I7 is broken.
   It was there before this branch, but it is the very case the
   decision names ("a file sent into it ... after that would be a
   change the person did not see go") and the guard keys on the
   item's own mount only. Wanted: the root cause fixed where the
   planner decides an item whose place on the disk lies under a mount
   whose folder is removed (by the ruling it is not synced there; what
   Hearth then has of it is Hearth's, and nothing is sent into the
   share), with a regression test named after it; and the decision's
   text made true of what the guard covers (the destination of a move,
   not only the item's mount).
2. Required. `Engine::mount_folder_removed` is a copy of the body of
   `Planner::root_absent` ("the same two signs"). AGENTS.md: no
   copy-paste. If one of the two signs changes in one place only, the
   step and the planner disagree again, which is the class of fault E98
   is. Wanted: one function that both call (for instance a function of
   the store and `absent_roots` taking the mount row), the step adding
   only its own exclusions (no folder of its own, the root itself).
3. Note. The guard drops only `Planned` operations. An upload whose
   session has started is `Transferring` or later and leaves by its
   abort (R26); a circle's swap under way is `Transferring`. A
   `Planned` operation with `attempt > 0` (a lost answer) is dropped
   without settling what Hearth may have done; anything Hearth did
   comes back by the feed and waits with the mount, as the slow-retry
   guard just above already does. Nothing lost.
4. Note. Grouped transfers park and run again inside one engine step;
   no scan comes between, so the guard cannot answer differently on the
   second run of a parked upload.
5. Note. The folder back: a scan that finds the mount's folder again as
   itself takes it out of `absent_roots`, marks it and reads it
   through, so every dropped item is planned again from what is on the
   disk (an edit still there goes up then). A folder made again under
   another identity is the person's (E70), listed `mount_place_taken`,
   and nothing goes into the share; asking to sync the share again
   drops the base and the mount arrives as new. The person is told by
   the `mount_root_missing` listing, which the test asserts.
6. Note. `mount_folder_removed` reads all mounts from the store on
   every planned write's step. Mounts are few; no budget is touched.

## Re-reading at ce2108a (2026-12-16)

The answers (docs/reviews/2026-12-16-engine-removed-mount-answers.md)
read against the diff 8cd2b3f..ce2108a. Verdict: approved; findings 1
and 2 are fixed. Notes 7 and 8 need no answer.

- Finding 1: `Planner::moved_into_a_removed_mount` makes an item whose
  picture's folder is of another mount, a present one with its folder
  removed, wait on that mount's root, before its own mount is asked.
  The regression test is the reader's P1, and P1 itself now settles
  with nothing moved, deleted or made on Hearth.
- Finding 2: `view::mount_folder_removed` is the one statement;
  `Planner::root_absent` and `Engine::in_a_removed_mount` both call it.
- 7. The step's check of a move's target, left out. Weighed with a
  probe (P4, not committed): the move into the share is journalled,
  then the person takes the file out, removes the share's folder, makes
  a folder of their own at its name and puts the file back in it at the
  same path. No move into the share is sent, on the branch or on main:
  the new folder is a node of home's (E70), so the journalled move's
  place is not the share's any more. With the planner's rule and the
  move's own look no run reaches the share by that road; a second check
  at the step would hold nothing a run shows. The choice stands.
- 8. Seen in P4, the same on main 05cc1bf, not this branch's: the file
  of home put into the person's own folder at the share's place
  (listed `mount_place_taken`) is deleted from home on Hearth
  (`delete_file`), the device keeping it in that folder and home's trash
  holding it. Nothing is lost (I1); whether a held folder's content
  should keep home's entry is for the lead, not for this merge.

### Runs at ce2108a (the bench machine, the bench runner)

- fmt clean; clippy for the workspace and for the simulator with the
  model clean.
- `cargo test -p hearth-sync-core`: 1,073 passed, 6 ignored (262 s), the
  cut matrices and both tests of e98_write_into_a_removed_mount.rs
  among them.
- `cargo test --release -p hearth-sync-sim --features model`: all
  passed (lib 184, the archive, the names corpus, determinism, the
  judges).
- Named set: 1 of 2,566 failed, the one listed, 0 differences. Quick 0
  to 199: 0 of 200 failed, 0 differences.
- The reader's fresh range, 152400 to 152799: 5 of 400 fail (152421,
  152462, 152595, 152634, 152784); main 05cc1bf run beside it fails the
  same five with the same lines, the same engine steps (181,682) and
  requests (88,365). Not classed here.
