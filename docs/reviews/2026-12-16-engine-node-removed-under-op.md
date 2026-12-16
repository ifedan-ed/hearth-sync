# Review of E103, an interrupted swap's other member deleted (branch engine-node-removed-under-op, 2026-12-16)

The second reader's findings on the branch's diff against main 954c0b7,
read at its head 8b03031: `interrupted_keeping_its_first_member`
(crates/core/src/engine/exec/swap.rs, called from `swap_drop`),
`interrupted_with_old_rows` (crates/core/src/engine/startup.rs, called
from `start_recover`), the regression test in
crates/core/src/tests/r53.rs, the archived seed 159033 and
docs/progress.md. Read against the contract at the `CONTRACT` pin
(unchanged by the branch), the 13 guarantees and AGENTS.md. The model
(crates/model) was not opened.

Verdict: the code is approved. The merge waits for finding 1 (a
write-up the rules ask for); finding 2 is to be answered, not
necessarily on this branch; 3 to 5 are notes.

## Runs (the bench machine, the bench runner, all at 8b03031)

- `cargo fmt --all --check` clean; `cargo clippy --workspace
  --all-targets --locked -- -D warnings` and the same for `-p
  hearth-sync-sim --features model` clean.
- `cargo test -p hearth-sync-core`: 1,097 passed, 6 ignored; both cut
  matrices among the passed.
- `cargo test --release -p hearth-sync-sim --features model`: passed.
- Named set: 1 of 2,567 failed, the one listed, 0 differences. Quick 0
  to 199: 0 of 200 failed, 0 differences. `archive --model`: passed, the
  new seed `as expected (pass)`.
- The reader's fresh range, 174000 to 174399, on the branch and on main
  954c0b7: 3 of 400 fail on both (174121, 174148, 174181), with the same
  lines at the same steps, and the same totals (174,707 engine steps,
  81,431 requests). Classed under finding 2.

## The fix, each half without its change

- `swap_drop` as on main (the interrupted operation written over the old
  row, every member's row kept), the test's member count taken out so the
  run goes on: `e103_...` fails, "a new engine false:
  Err(Store(Constraint("n3 removed while an operation acts on it")))".
- The start's call of `interrupted_with_old_rows` taken out: `e103_...`
  fails the same way in its second half ("a new engine true").

So each half meets its fault, as progress.md says.

## What the reader checked beside the test (scratch tests, not kept)

Run on the bench machine in a scratch copy of the head; all passed:

- The E103 scene cut everywhere: the scene (the circle, the three
  refusals, the person's delete at rest) run uncut (543 writes to the
  store, 325 calls of the disk), then once with each write failing and
  a new engine started on the store (without a power cut, and with one
  keeping 0, 1, 2, 3 or all pending batches), and once with each call of
  the disk failing (the same engine going on, and a new one): 3,908
  runs. Each must end with Hearth and the device holding `y.txt` with
  the first file's bytes and `keep.txt`, nothing under a transient name,
  nothing listed, the journal empty, nothing lost. None differed. The
  same harness on the old `swap_drop` fails at once with the store's
  error, so it sees the fault.
- The start's repair cut: a store with the old rows, the person
  deleting the other file (and, in a second form, the kept file too)
  while the engine is stopped, the first start's repair batch failing,
  then a start again, plain and after a power cut keeping 0 or 1 batch.
  Every run ends converged with nothing listed and no operation; the
  kept member gone from the device is planned again and its entry
  deleted on Hearth, as the person did. The repair is one batch with the
  id counter (`commit` adds it), so a stop leaves the old rows whole
  and the next start repeats it.
- Two interrupted circles in one store, both with old rows: one start
  gives each its own new operation with its one row, and the old rows of
  both are gone; with the others deleted, everything converges.
- No lost move: `r53_swap_interrupted_until_its_place_is_free` (the other
  member not deleted) passes: the other member's own move goes to Hearth
  once its lock ends, and the kept one then takes its place. The other
  members are marked dirty and read before planning in `swap_drop` as
  before; only their rows go.

## Other writers of multi-member operations

`SwapRemote` is the only operation with member rows, and the rows leave
the store only with `DelOp`. Every other end of a circle drops the
operation whole (`op_done`, `Outcome::Listed`, `drop_planned_op`, the
mount's past dropped), or keeps it with every member still in flight
(`Fail`, the way back). `Interrupted` is the one state in which an
operation stays while some of its members are planned on their own, and
it is written only by `swap_drop`. No other place has the flaw.

## Findings

### 1. Required: E103 is not written up in docs/sim-findings.md

AGENTS.md: a failing seed is archived and "written up in
docs/sim-findings.md as observable behaviour only". The seed is archived
and progress.md tells it, but sim-findings.md has no E103 entry (the
review of engine-folder-gone asked for 159033 "to be written up first").
Asked: an entry in the form of E98's and E99's (the seed, the judge, what
the person did, what the device did, fixed by this branch).

### 2. To answer: the fresh ranges' failures on main

None is this branch's; each wants its class and a line in
sim-findings.md or docs/todo.md (here or on a branch of its own):

- 174121 (the model, I10 by the world; 3 ops). On an NTFS device the
  person makes a folder `team`; a share named `Team` arrives on it; the
  web adds a file to the share. The person's folder holds the share's
  place on that volume and is not listed `mount_place_taken`.
- 174148 (the simulator's generator, I8 by the world; 6 ops). On an APFS
  device an empty folder from Hearth with a conflict copy's name is moved
  by the person into a folder of theirs under another case of its name,
  unseen by the watcher. The device then deletes the folder on Hearth
  instead of moving it; the person moved it and did not delete it.
- 174181 (the model and the engine, I8; 17 ops). Two names traded on a
  device that is offline, one of them a file Hearth refuses as locked,
  the other moved there from a device whose answer was lost: the device
  ends with a file at `d2/f6.txt` that Hearth holds at `f9.txt`, never
  converging. A circle (R53) with a lock, the area of this branch, but
  the same on main.
- 159023 (progress.md: "the generator's"): AGENTS.md says the
  simulator's own faults are fixed, never only noted; it needs a fix in
  crates/sim or a line in the to-do.
- 161087 (the model's I1, the author's range, same on main): not yet
  classed in sim-findings.md.

### 3. Note: the module's invariants could say the new fact

swap.rs's opening text says the interrupted operation "keeps that member
alone"; that is now true of the store too. One sentence there that an
interrupted operation holds exactly one member row, its own node, and
that the start rewrites an older store so, would state the invariant the
store's constraint leans on (AGENTS.md: a change that alters one alters
the text).

### 4. Note: a new operation id where the old one would do

`interrupted_keeping_its_first_member` takes a new id; `DelOp` then
`PutOp` of the same id in one batch would give the same result. The new
id is harmless (the counter is written in the same batch, and the
journal's order only moves an operation that waits anyway); a word on
why, or the old id, would save the next reader the question.

### 5. Note: the filters on `Interrupted` are now belt and braces

`nodes_in_flight` and `in_flight` still skip an interrupted operation's
members; with one member, its own node, the filters change nothing once
the start has run. Kept, they cost nothing; no change asked.
