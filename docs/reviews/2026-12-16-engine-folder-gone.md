# Review of a folder gone from under a step (branch engine-folder-gone, 2026-12-16)

The second reader's findings on the branch's own diff,
`git diff 750aaf0 7ecc8e1` (engine-folder-keeps-name at 750aaf0, the
branch below, merged in; first read at ecc26f7 on 698bc95, the same
change but for line numbers): E96 in `Engine::op_mkdir_local` and
`Engine::download_land` (a refusal `not_there` is planned again with
the target's folder read first), E96's window in `Engine::fail_op`
with `window_folder_gone` (the third failed put-back of a file whose
folder is gone sends it to `.hearthsync/recovered/`), E99 in
`Engine::scan_folder` (the read that ends a not-readable listing marks
the folder to be decided again), the three regression test files, the
two archived seeds, docs/decisions.md, docs/sim-findings.md and
docs/progress.md. Read against the contract at the `CONTRACT` pin
(unchanged by the branch), the 13 guarantees and AGENTS.md. The model
(crates/model) was not opened.

Verdict: not approved yet. Findings 1 and 2 block the merge; 3 asks
for write-ups only; 4 to 8 are notes. The merge also waits for
engine-folder-keeps-name, and the head's fmt and clippy failures are
that branch's (note 8).

## Runs (the bench machine, the bench runner)

At ecc26f7 (the branch on 698bc95):

- `cargo fmt --all --check` clean; `cargo clippy --workspace
  --all-targets --locked -- -D warnings` and the same for `-p
  hearth-sync-sim --features model` clean.
- `cargo test -p hearth-sync-core`: 1,089 passed, 6 ignored, the cut
  matrices among them.
- `cargo test --release -p hearth-sync-sim --features model`: passed.
- Named set: 1 of 2,566 failed, the one listed (M13), 0 differences.
  Quick 0 to 199: 0 of 200 failed, 0 differences. `archive --model`:
  passed.

At 7ecc8e1 (the head, with 750aaf0):

- Core 1,090 passed, 6 ignored; the simulator's tests passed; named 1
  of 2,567 failed, the one listed, 0 differences; quick 0 to 199: 0
  failed, 0 differences; `archive --model` passed.
- `cargo fmt --all --check` and `cargo clippy --workspace` fail, both
  in files of 750aaf0 only (note 8).

The reader's fresh range, 157000 to 157399, on both heads and on main
e4cde5a: 5 of 400 fail on the branch (157123, 157143, 157172, 157279,
157344), each with the same line at the same step on main; main fails
a sixth, 157115 (the model's I7, "expected nothing; found a folder"
at a conflict copy's name), which passes here, by E95 below. Totals
207,760 steps and 90,363 requests here, 207,730 and 90,352 on main.
Classed under finding 3.

## The fixes, each without its change

The engine's changes of the branch taken out (exec.rs and scan.rs as
on engine-folder-keeps-name), the four regression tests run:

- `e96_a_folder_to_be_made_in_a_folder_replaced_by_a_file_does_not_spin`
  fails: `Unbounded`, the journal holding `MkdirLocal` planned for
  ever, the disk asked `mkdir` at every step.
- Both scenes of `e96_window_folder_gone` fail: `Unbounded`, the
  person's file under `.hearthsync/tmp/op4`, nothing sent.
- `e99_a_folder_listed_for_its_name_is_listed_so_again_after_a_denial_ends`
  fails: the file listed `Stuck` where the folder's `NameRefused` is
  meant.

So every test meets its fault.

## The step totals traced (154000 to 154399)

The author's 193,035 against 193,017 was against main fd210f7. Every
seed of that range was run one by one on the branch (ecc26f7) and on
main e4cde5a: 193,035 and 193,012 steps. Three seeds differ, all
passing on both: 154056 (+8 steps), 154280 (+10), 154342 (+5). Their
full logs compared: every request that writes on Hearth on main is
sent on the branch too, with the same answer (the same `create`,
`replace`, `delete-file`, `move` and their refusals), and the branch
sends exactly one more per seed: a `move` of Hearth's file away from
the name a person's folder took (`Team/ıstanbul`, `-leading-dash`,
`n2.md`), then `mkdir` of the folder at that name, where main made the
folder under a conflict copy's name. That is E95's ruling (the branch
below), and the other devices read the file at its copy's name. No
write is lost or dropped; the difference is not this branch's own.

## Findings

### 1. Blocking: the person is not told which file was kept, nor under its name

`hold_recovered` names the kept file after the place it was taken
from, and here that place is the engine's temporary name. A scratch
run of the two window scenes (the folder moved away, the file moved to
`recovered/`, then the folder moved back) ends with:

    .hearthsync/recovered/2026-11-25/1-op4
    listed Recovered: "its folder was moved or removed while sync held
    this file for a check; kept here"

The file's name and ending are gone (`f.txt` is `1-op4`; a document
cannot be opened by a double click), and the listing does not say
which file it was. The original path is recorded (`RecoveredRow::
original`), but nothing shows it: the client's status prints only a
count, as "N recovered after a crash", which this is not. The person
can get the file back, but only by opening each kept file to guess
what it was.

Asked: when the original is known, the kept file is named after it
(`<id>-f.txt`, through `recovered_place` with the original's name) and
the listing's reason names the original path; a test asserts both in
the two window scenes. The client's "recovered after a crash" wording
is crates/cli's (its owner's), so a line in docs/progress.md for them
is enough from this branch.

### 2. Blocking: the decision does not state what the person loses by it

docs/decisions.md weighs the window and the folder made again, but not
the consequence of the choice:

- For a download whose replaced file held a save (the conflict
  scene), the person's version becomes no conflict copy: none is made
  and none is recorded, and it does not go to Hearth. Under I9 a
  losing version gets exactly one conflict copy, which syncs as an
  ordinary file. Here it is device-only, in `recovered/`.
- For a removal's put-back, the person's save of a file Hearth
  deleted stays on this device only.

Both are safe under I1 and I2 (the bytes are kept and listed, never
unlinked), and both are rare. They are still a narrowing of I9 and of
"a deleted one goes back to its name" (I2), and the decision must say
so, with the alternative weighed: a conflict copy at the nearest
ancestor folder that is still there, found by `stat` alone with no
read, would keep I9 and reach Hearth. If the author keeps
`recovered/`, the entry says why, and docs/core-design.md's table
names the case.

### 3. Write-ups: the fresh range's five, all on main too

For docs/sim-findings.md (observable behaviour only):

- 157172 (the world, I7: a hang, simulator generator; shrunk 37 to 7
  ops). A folder from Hearth is replaced on one device by a file,
  unseen by its watcher (`retype "Team/n2.md"`); Hearth moves a folder
  into that folder. The device then steps 19,950 times without a
  request. The scene of E96 (a place inside a folder that is now a
  file), in a form this branch does not cover: likely the engine's.
  Asked: written up as its own finding (fixed here or on a branch of
  its own; the reader's suggestion is here, as E96's third form).
- 157344 (the world's edge judge; shrunk 36 to 10 ops). On a device a
  file in outside storage (`kind=external`, versions off) is moved by
  the person across the edge to home, and the device then deletes the
  file in the outside storage on Hearth before Hearth holds its
  content anywhere else. On outside storage without versions that is
  a possible I1; to be read first.
- 157123 (the model alone, I7; 126 to 11 ops): a conflict copy on
  Hearth again after a person deleted it, in the model's view. For the
  model's author.
- 157143 (I8 by the engine's judge and the world's, I10 by the
  model's; 269 to 19 ops): an item not converged at rest on one
  device. To be replayed.
- 157279 (the world alone, I10; 298 to 6 ops): every item at `F7.TXT`
  listed `name_clash` for another, none holding the name (the rule of
  quick 20556). To be replayed.

### 4. Note: the third-try move, weighed (safe)

- Only the file the engine itself holds under its temporary name is
  moved, and only into `recovered/`, recorded and listed; nothing is
  unlinked, nothing is sent to Hearth. I1 and I2 hold.
- It needs the put-back to fail and the folder to be absent in the
  same try, on the third try or later (at least 1.5 s of jittered
  backoff after the window opens). A rename of the parent is not
  "briefly absent": at the old path the folder is gone for good, and
  no try could put the file back there without reading, which the
  window forbids. A folder moved away and back between tries ends in
  `recovered/` only if it is away at that very try; the scratch run
  above moved it back after the move: the folder syncs on, the file
  stays in `recovered/`, listed, and no request follows. So the cost
  of a coincidence is finding 1's, not a loss.
- A disk that does not answer the `stat` (a refused read, an I/O
  error) is not taken for gone: the window waits, as before.

### 5. Note: the move stopped at every write (kill and power cut)

The window's move is two commits (the recovered row in
`hold_recovered`, then the operation's end). The reader stopped the
engine at every store write after the folder went, in both window
scenes, as a kill and as a power cut keeping none or all of the
pending batches, and started a new engine on the store: 327 runs (47
and 62 writes), every one ending at rest with the save kept (in the
person's folders, or in `recovered/` and listed), nothing under the
temporary name, nothing lost. AGENTS.md asks a new step that renames
and records afterwards for a scene in `tests::cut_matrix`; the matrix
has none for this one. Asked with finding 1 (not blocking alone,
since the probe passes): the stop-everywhere run as a test beside the
window scenes, or a scene in the matrix.

### 6. Note: `original` falls back to the temporary path

When the tree has no path for the node, `window_folder_gone` answers
"gone" and the recovered row's original is the temporary path, which
says nothing to the person. Rare (the window holds the reads that
would move the node); with finding 1, the listing could say "its
place is not known" there instead.

### 7. Note: E99 with the head's 750aaf0

750aaf0 now ends a not-readable listing also when it was left by an
earlier run (`UNREADABLE_FOLDER`). E99's `MarkDirty` sits in the same
branch of `scan_folder`, so it now also decides the folder again after
a start: the right outcome, covered by the head's core run. Cost: one
decision per listing ended.

### 8. Note: the head's fmt and clippy failures are 750aaf0's

At 7ecc8e1, `cargo fmt --check` reports
crates/core/src/tests/e95_folder_in_place_of_an_edited_file.rs:155,
and clippy `missing_docs` and `missing_panics_doc` on
`FakeRemote::client_write` in crates/core/src/testkit/remote.rs: its
doc comment was taken over by the new `client_write_at` above it. Both
are in engine-folder-keeps-name's commit; they go with that branch's
re-read and come here with its next merge.

## What was read and found sound

- `op_mkdir_local` and `download_land`: a refusal `NotFound` or
  `NotAFolder` ends the step with its folder read first, as an
  upload's read has since E57; `download_land` ends its landing first
  and leaves its bytes under the temporary name, which the window
  clears as before (`WindowTemp::OwnBytes`).
- The window: the move is tried only after the forced put-back failed,
  only for a folder the disk says is gone, and only by
  `hold_recovered` (which refuses anything it cannot `stat` and records
  after a flushed rename). The operation leaves the journal in the same
  step, its listing goes, the node is decided again and the folders
  are read.
- No public type of the core changed; the archived seeds pass; the
  module texts' invariants are unchanged by the diff.

## Re-reading at 0046860 (2026-12-16)

The answers (docs/reviews/2026-12-16-engine-folder-gone-answers.md)
read against `git diff f778c50 0046860` (main 8741582 merged in):
`window_file_to_the_nearest_folder` and `nearest_folder_above` in
`fail_op`'s window, the kept file's name in `hold_recovered`, the
listing with the original path, E96's third form in `op_move_local`,
E101 in `scan_folder`, the test kit's power cut (`FakeFs::name_free`
and `reachable`), the new tests, docs/decisions.md (2026-12-16),
docs/core-design.md, docs/sim-findings.md and docs/progress.md. The
model was not opened.

Verdict: approved. Findings 1 and 2 are fixed, finding 2 beyond what
was asked; 3 is written up (157172 fixed here as E96's third form);
notes 5 and 6 are answered.

Read and found sound:

- The window's file goes only into a folder the disk answers is a
  folder, by `move_own` (no replace), under its own name only where
  the tree and the disk both have nothing at that name, else a
  conflict copy's name; the rename is flushed before the operation
  ends; a version a download replaced is recorded as a conflict with
  its picture, so it syncs (I9). `recovered/` stays the last resort,
  and the kept file keeps its name and its listing names its path.
- The step writes nothing into its row before the rename, against the
  rule of E90 as AGENTS.md words it; docs/decisions.md says what a stop
  there leaves. Checked rather than taken on trust: the conflict scene
  stopped at every write to the store as a kill, the folder moved and
  removed, records the one conflict the uncut run records in every
  run, and the save is whole (the author's test adds the power cuts).
  A removal's save is meant to be found by the read as the person's
  file, so a read finding it after a stop is the uncut outcome. Taken
  as answered.
- The test kit's power cut no longer puts a rename back into a folder
  removed since: a disk that kept the later removal kept the earlier
  rename, as the module says. It narrows nothing the matrix needs.
- E101: a folder read gone loses its "not read" note and that listing;
  the folder above no longer queues it again.

Runs at 0046860 itself (the bench machine):

- fmt clean; clippy with warnings as errors clean, the workspace and
  `-p hearth-sync-sim --features model`.
- Core 1,096 passed, 6 ignored, the cut matrices among them.
- The simulator's tests with the model, release: passed.
- Named set: 1 of 2,567 failed, the one listed (M13), 0 differences.
  Quick 0 to 199: 0 of 200 failed, 0 differences. `archive --model`:
  passed.
- A fresh range, 159000 to 159399, on both heads: 4 of 400 fail, on
  main 8741582 the same four with the same lines: 159023 (the model
  and the runner: a device paused at the settled point for the root,
  which the scenario never confirms; the kind of 171269), 159033 (the
  engine stopped: `Store(Constraint("n6 removed while an operation
  acts on it"))`, the engine's, to be written up first), 159254 (the
  world's edge judge on outside storage, the kind of 157344), 159277
  (the world's I9: a conflict copy with the same content as its file).
  Totals 191,257 steps and 91,352 requests here, 191,278 and 91,357 on
  main. Not this branch's.

Each fix without its change (the reader's worktree: exec.rs and scan.rs
as at f778c50): `e96_an_item_hearth_moved_into_a_folder_replaced_by_a_file_does_not_spin`,
`e101_a_folder_listed_as_not_readable_and_then_removed_does_not_spin`,
the two window scenes, the recorded conflict copy, the kept name and
the cut-at-every-call test all fail.

The step totals of the first reading (154000 to 154399) were traced
seed by seed at ecc26f7 above: the difference is E95's one move per
seed, no write lost.
