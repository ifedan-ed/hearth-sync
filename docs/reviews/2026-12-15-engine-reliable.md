# Review of E90, the journal as witness of the engine's own renames (branch engine-reliable, 2026-12-15)

The second reader's findings on `git diff main...engine-reliable` (main
478b5df, head 4b6c96b): crates/core/src/engine/scan.rs
(`find_moved`, `moved_here_by_the_journal`), crates/core/src/engine/exec.rs
(the new branch of `op_move_local`), the test
crates/core/src/tests/e90_own_move_after_a_stop.rs, the archived seed,
docs/decisions.md (2026-12-15), docs/core-design.md and
docs/plans/engine-reliable.md. Read against the contract at the
`CONTRACT` pin (unchanged by the branch), the 13 guarantees and
AGENTS.md. The model (crates/model) was not opened. The answers go
beside this file (2026-12-15-engine-reliable-answers.md), one by one.

Run on the bench machine (the bench runner, head 4b6c96b): `cargo fmt --all
--check` clean; `cargo clippy --workspace --all-targets --locked -- -D
warnings` and the same for `-p hearth-sync-sim --features model` clean;
`cargo test -p hearth-sync-core` 1,059 passed, 6 ignored; `cargo test
--release -p hearth-sync-sim --features model` all passed (lib 184, the
archive with the new seed, the names corpus, determinism, the judges);
the quick set, seeds 0 to 199: 0 of 200 failed, no difference from its
list. The fresh range was not run again here (the author's 120000 to
120399 matches main seed for seed).

What the reader ran besides, each on the bench machine with the e90 test alone:

- main's engine (crates/core/src/engine from 478b5df) with the branch's
  test: fails, `delete_folder`, `make_folder` sent (birth times false,
  empty, into the share, restart true). The test catches E90.
- The branch with the scanner's half off (`moved_here_by_the_journal`
  never asked): fails the same way. That half is needed and held.
- The branch with the step's half off (the new branch of
  `op_move_local` never taken): passes. With the test's
  `WatcherOverflow` after the cut removed (restart false: the failed
  step's own retry comes first, no news of the rename), it fails:
  `delete_folder` and then `make_folder` sent. The branch as it is, with
  that same scene: passes. So the step's half is needed and right, but
  only a scene the branch's test does not have holds it (finding 1).

Verdict: not approved. Findings 1 and 2 block the merge; 3 to 5 are to be
fixed or answered before it.

## Does the witness ever take a person's act for the engine's?

The question asked of this change: a stale or reused row, the same name
reused, a reused number. What the reader found:

- A stale row. A `MoveLocal` row lives only while its operation does;
  when the read sees the old name empty and nothing under the number at
  the target, the node is read missing and the operation is planned
  again, so a row cannot outlive a read that saw the person's delete.
  The window is one read: a delete and a remake between two looks.
- The same name reused, a different item. The witness asks the found
  entry's number to be the moved folder's (`nodes_by_file_id`, then
  `folder_known_here`'s first test). Another item at the name under
  another number is never claimed.
- A reused number. This is the case that can claim a person's act. On a
  volume without birth times that hands numbers out again, the person
  deletes the folder (at its old name, or at the target after the
  engine's rename) and makes a folder at exactly the target name, between
  two looks, and the new folder gets the freed number. The read takes it
  for the moved folder: the folder keeps its node, id, shares and
  versions on Hearth; what it held reads as deleted and what is new in it
  as new (the step queues a read below it,
  `read_a_folder_known_by_its_number_alone`). No content is lost (I1,
  I2 hold: every removal is still a read missing child, behind its
  checks), but the person's delete of the folder itself is taken for
  "emptied". For a mount's folder `folder_known_here`'s mount rules
  apply, so limits 1 to 5 of "A folder's identity" are unchanged. This is
  limit-shaped, the same as the step's existing branches after a cut
  (Transferring, `from == to`) already accept; it needs writing down
  (finding 2), not a change of rule.
- Birth times on both readings: the witness is not asked; the birth time
  decides, as before. Correct.

## Blocking

1. The step's half has no test that holds it. The test's scenes all
   make a read come before the failed step is tried again (a start, or
   `WatcherOverflow` right after the cut), and in every one the
   scanner's half claims the folder first; the new branch of
   `op_move_local` is then never what decides (the reader's run with it
   off passes all 16 scenes). Yet it is needed: when the failed step's
   own retry comes before any news (real inotify may deliver the
   engine's own rename late, or a watcher may lose it), the fall-through
   `stat(from) == None` gives `replan().rescan(l.parent)`, which reads
   only the old folder, and the folder is deleted on Hearth and made
   again (the reader's run: `delete_folder`, then `make_folder`). The
   decision says the step finishes the record "whether or not a read came
   first"; AGENTS.md asks for a real test of each rule. Wanted: scenes
   with no news between the cut and the retry (restart false, nothing
   notified before the clock moves on), which fail with the branch off,
   across the same volumes and contents.

2. docs/core-design.md, "A folder's identity", still states the rule the
   change alters. Its "one rule, no guess" for volumes without birth
   times says: "At a new place (rule 3) a folder is the known one only
   while one of its known children is still inside it (E36). A folder
   with no known child is never a move." That is no longer true: the
   journal's witness is a third way. The new paragraph near "Surviving
   failure" describes it, but the section a reader of identity opens says
   otherwise, and its list of where identity is decided
   (`folder_known_here`, `same_folder`, `held_elsewhere`) lacks
   `moved_here_by_the_journal`. Wanted: the exception in that bullet and
   in the list, and the reused-number case above among the limits (a
   folder deleted and made again under its freed number at exactly the
   target of a move of the engine's in the journal, between two looks,
   reads as the moved folder, emptied).

## To fix or answer

3. The step's half claims files by number alone where the scanner did
   not. For a file, `is_the_pictured_item_after_its_rename` is the number
   and, only where both readings have one, the birth time. Before this
   branch, a step that found its source gone rescanned, and the scanner
   took a file at a new place only with the same size and mtime
   (`same_file`); now, with no read first, a file made again at exactly
   the target under a freed number is taken for the moved file. Its hash
   is dropped (`hash_only_for_what_it_was_read_from`), so its content is
   read and sent as a new version of the moved file, nothing lost, but
   the person's delete becomes an edit. The engine's own rename keeps a
   file's size and mtime, so asking `same_file` here (or limiting the
   branch to folders, the only kind the witness is needed for, as
   decisions.md itself says) costs nothing for the cut it is meant for.
   Wanted: one of the two, or the reason it must stay as it is, with a
   scene either way.

4. A mount's folder read missing before the target is read. With a
   mount's folder moved by Hearth (E53's case) and the cut, if the read
   that sees the old name empty runs first and notes the folder in
   `absent_roots`, `folder_known_here` then refuses the empty folder at
   the target (`!seen_missing`), the witness does not hold, and the
   folder reads as the person's. Is that order possible after a start or
   with news of both folders? Wanted: a scene with a mount's folder
   moved and cut, or the reason it cannot reach that order.

5. The scenes without a start use `WatcherOverflow`, which reads every
   folder. The real news of the engine's rename names the two folders
   (or, inotify, one at a time). A scene where only the target folder's
   news comes, and one where only the old folder's comes first, would
   show the claim does not hang on the order of the reads.

## Notes (no answer needed)

- The branch has since merged main (af03f34, with E89). The E90 code is
  unchanged by that merge; the runs above are of 4b6c96b, and the next
  reading runs the sets again on the head it reads.
- Interaction with E89 (the look judges the name at the asked key): the witness
  compares the found entry's key with the key of the row's target name,
  which is the read's way (the held name judged by key), so piece 3's one
  look will not need to change it. The step's half uses `stat(to)`, a
  look by the asked name; on a folding volume, after a person's case-only
  rename at the target, `finish` records the target's spelling while the
  disk holds another, and the next read of that folder sends the
  person's rename. That is right, and it belongs to piece 3's list of
  looks.
- Crashes: the operation's row is durable before the rename
  (`outside`: `step_goes_ahead` refuses while the op's node has a
  pending row), so a stop anywhere between the plan and the record
  leaves the witness. A stop before the rename leaves the folder at the
  old name and the ordinary path runs. The piece-2 cut matrix
  (engine-cuts) is the proof that every cut was tried; this branch is
  only the rename's.
- Performance: the journal is asked only for a folder found under a
  known number whose old place is empty and that `same_folder` refused,
  by node through the index `op_node`. Nothing on the common path.
- The archived seed file follows the format and is `fixed`; the finding
  in docs/sim-findings.md is written as observed, without the planner's
  reasoning.

## Second reading (head 01fefc8, answers in 2026-12-15-engine-reliable-answers.md)

Run on the bench machine (the bench runner, 01fefc8, main 2926cf3 merged in):
fmt clean; clippy on the workspace and on the simulator with the model
(`-D warnings`) clean; `cargo test -p hearth-sync-core` 1,065 passed, 6
ignored; `cargo test --release -p hearth-sync-sim --features model` all
passed (lib 184, the archive, the names corpus, determinism, the
judges); the quick set 0 to 199, 0 of 200 failed, no difference from
its list. A fresh range of the reader's own, 131000 to 131399: 5 of 400
fail (131107 R52, 131111 I1, 131150 edge, 131187 I8, 131249 I6), and
main 2926cf3 on the same range fails the same five seeds with the same
findings (180,236 engine steps there, 180,230 here), so E90 changes no
outcome in it. They are older faults, not classed here (for Hearth's
docs/todo.md with the others of 90000 to 93999).

Answers 1 to 4: accepted. The step's half is now held by the "no news"
scenes; core-design's identity section names the witness and limit 9;
a file at the target needs `same_file`; a mount's folder noted gone is
the mount's at the row's target. Read against the question asked of
this branch: none of them lets the witness take a person's change for
the engine's beyond limit 9 (the reused number at exactly the target,
between two looks), which is written down.

Answer 5, whether the hold can keep back a person's real delete: it
cannot. The hold needs the item itself at the row's target by the
step's look; a person who deletes it leaves the target empty (or another
item there, refused by number, and for a file by size and time), and
the quiet period decides as before. The one way is limit 9's.

Verdict: not approved. One new finding blocks the merge.

### Blocking

6. The hold has no end when the folder entered cannot be read. An item
   held by `moved_to_by_the_journal` leaves the hold only by a read of
   the target folder that finds it. If that read does not (the folder's
   listing refused, `chmod u-r` with search left, or any other failure
   of `list_dir` there; a folder under a moving name, which
   `scan_folder` skips), every `settle_missing` queues the same read
   again, the read fails again (listed `unread`, meant for the slow
   timer), and the queue is never empty. `scan_work` comes before
   planning and every operation in `step`, so the whole engine spins
   and never rests, and nothing else syncs: I7, and I10 ("blocks nothing
   else").
   The reader's probe (a test kept out of the tree: the file test's
   scene, the cut, news of the folder left, one step, then only
   `home-dir`'s listing refused `PermissionDenied`, the clock past the
   quiet period, then steps without moving the clock): at 01fefc8 no
   rest in 20,000 steps, 10,007 listings of `home-dir`, nothing sent.
   With `moved_to_by_the_journal` off, the same scene rests in 7 steps
   (and sends `delete_file`, E90's fault the hold is there to stop).
   Wanted: the hold bounded, so that a target that cannot be read is
   waited for on the listing's own slow timer and not re-queued at every
   settle (for example: hold only while the target folder is not listed
   `unread`, or hold once per item's missing note and then fall to the
   rules as they were, a full scan included), and the regression test
   of this scene asserting both that the engine rests and that no delete
   is sent while the item stands at the target.

### Note (no answer needed)

- `folder_the_engine_moved` is a question with effects (it takes the
  node out of `absent_roots`, commits `MarkDirty` and queues a read),
  and `moved_to_by_the_journal` asks it from inside `settle_missing` at
  every settle while an item is held. It is correct as far as the
  scenes show, but the next change that asks it "just to see" will
  change state; a name or a comment at the function that says so would
  help.

## Third reading (head a84c3be, main fcacdc6 merged in)

Run on the bench machine (the bench runner, a84c3be): fmt clean; clippy on
the workspace and on the simulator with the model (`-D warnings`)
clean; `cargo test -p hearth-sync-core` 1,066 passed, 6 ignored; `cargo
test --release -p hearth-sync-sim --features model` all passed (lib 184,
the archive, the names corpus, determinism, the judges); the quick set
0 to 199, 0 of 200 failed, no difference from its list. A fresh range of
the reader's own, 133000 to 133399: 5 of 400 fail (133184 I7, a hang;
133194 I10; 133277 I3 and I7; 133359 I7; 133389 I10), and main fcacdc6
on the same range fails the same five seeds with the same findings
(208,201 engine steps there, 208,200 here), so E90 changes no outcome in
it. Older faults, not classed here (for Hearth's docs/todo.md).

Answer 6: accepted. The hold asks for the target folder's read once per
missing note (`Missing::entered_read`), waits without queueing while
that folder is listed unread or under a moving name, and comes before a
full scan's confirmation; after a read that was made and left the item
missing, the rules as they were decide. The regression test rests
across the quiet period with the listing refused, sends no delete, lets
another file go up meanwhile, and finishes the record once the folder
can be listed. The reader's own probe (kept out of the tree) ran the
same scene for a share's own folder and for a plain folder moved by
Hearth into the unlistable folder: both rest within the bound through
an hour of clock, send nothing, list nothing for the share, and
converge with no delete or `make_folder` once the listing is given
back. The waiting answer is safe for a person's delete: a delete at the
target leaves the look empty, so the hold ends and the quiet period
decides; only limit 9's reused number at exactly the target is held,
as written.

Verdict: approved. Every finding is fixed or answered.
