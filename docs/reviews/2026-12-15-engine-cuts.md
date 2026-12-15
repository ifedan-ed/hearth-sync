# Review of the cut matrix and the step aside's journal row (branch engine-cuts, 2026-12-15)

The second reader's findings on `git diff main...engine-cuts` (main
5a63096, head d920ac9): crates/core/src/tests/cut_matrix.rs, the step
aside in crates/core/src/engine/exec.rs (`op_aside_local`,
`aside_already_made`, `aside_record`), the journal rule in
crates/core/src/engine/scan.rs (`moved_here_by_the_journal`), the start
and resync in crates/core/src/engine/startup.rs (`start_recover`,
`begun_on_disk`), docs/decisions.md, docs/core-design.md and the new
rule in AGENTS.md. Read against the contract at the `CONTRACT` pin
(unchanged by the branch), the 13 guarantees and AGENTS.md. The model
(crates/model) was not opened. The answers go beside this file
(2026-12-15-engine-cuts-answers.md), one by one.

Verdict: not approved. Findings 1 to 3 block the merge; 4 is to be
fixed or answered before it; 5 needs nothing.

## Runs at d920ac9 (the bench machine, the bench runner)

- `cargo fmt --all --check` clean; `cargo clippy --workspace
  --all-targets --locked -- -D warnings` and the same for `-p
  hearth-sync-sim --features model` clean.
- `cargo test -p hearth-sync-core`: 1,068 passed, 6 ignored (220 s).
- Both matrices alone: pass (debug, CI's profile: 96 s; release: 13 to
  21 s).
- `cargo test --release -p hearth-sync-sim --features model`: all
  passed (lib 184, the archive, the names corpus, determinism, the
  judges).
- Quick 0 to 199: 0 of 200 failed, 0 differences from its list.
- The reader's fresh range, 141000 to 141399: 5 of 400 fail (141211,
  141231, 141289, 141319, 141369); main 5a63096 run beside it fails the
  same five with the same lines and the same count of engine steps
  (178,325). This branch changes no outcome there. Older, not classed.

## What the reader changed to test the test

Each a copy of the head with one change, the two matrices run on it
(release); M4, M7 and M8 also with the whole core suite.

| | Change | Matrix | Core suite |
|---|---|---|---|
| M1 | the step's half off (`aside_already_made` never asked) | caught: 12 of 5,904 call cuts, 128 of 6,436 stops | |
| M2 | the copy's name not written into the row before the rename | caught: 8 call cuts (a file stepping aside for Hearth's folder, every volume, a second name `... 2`) | |
| M3 | after a cut, the step finishes the record without the conflict's row | **not caught** | |
| M4 | the step aside's rename never flushed (`flush_rename` skipped) | **not caught** | **not caught** |
| M5 | a download's file never flushed (`sync_many` asked for folders only, files answered Ok) | **not caught** | |
| M7 | the read's journal rule without `ConflictAsideLocal` | **not caught** | **not caught** |
| M8 | `start_recover` and `begun_on_disk` without the step aside's lines | **not caught** | **not caught** |

And a probe (a test added to a copy, not kept): for all 60 pairs of a
scene and a volume, every stop asked for is reached (`stopped` never
answered `None`), and the uncut run's calls after the cut range (the
three rounds of `come_to_rest`) are reads only: `list_dir`, `read`,
`read_marker`, `stat`, `volume`. So the matrix does cut every call of
the disk that acts, and stops at every write of the store. That part of
the claim holds.

## Findings

### 1. The oracle does not see conflicts (blocks)

`End` compares the two trees' files, the listed problems and the
requests that remove, move or make. It does not compare the store's
conflicts (`Store::conflicts`) or what is in `recovered/`. M3 drops the
conflict's row when the step finishes after a cut: the copy stands
under the right name, both sides hold the same files, and every one of
the 12,340 runs passes. That is half of the very fault the branch
found ("the copy ended under a second name and no conflict was
recorded"): the matrix caught it only because the name came out
different. A run that ends with the right files and no conflict (or
two) for one losing version breaks I9 and is accepted.

Wanted: `End` carries the conflicts (the copy's path, its hash, the
node's path) and the recovered rows, and M3 is caught. Folders (an
empty folder on both sides) are covered today only through
`changes_sent` and `assert_converged`; adding the folder paths of both
sides to `End` is cheap and closes that too.

### 2. Two of the fix's four parts are held by no test (blocks)

AGENTS.md: every failure gets its root cause fixed and a regression
test. The branch says the matrix is the fix's test. It holds the
step's half (M1) and the row before the rename (M2), but removing the
read's journal rule for a step aside (M7), or the lines that keep such
an operation at a start and through a resync (M8), passes the matrix
and the whole core suite. Either they are needed, and a scene shows it
(a folder stepping aside, on the volume without birth times, cut after
its rename and then started again, and once with a resync between), or
they are not, and they go.

### 3. The power cut is honest for names only (blocks)

What the matrix's power cut loses: the store's batches not yet durable
(all of them, `lose_unsynced(0)`), and every rename, exchange, removal
and folder made whose folders were not flushed (all at once,
`FakeFs::power_cut`). What it does not lose: a file's content written
and not flushed. `FakeFs::sync_file` records nothing, so a download
never flushed (M5) passes all 12,340 runs. Two smaller limits: the store
loses all its pending batches or none (never only the newest, which
SQLite's log allows; the memstore's own test tries every `keep`), and
the disk undoes every pending change or none. And M4, the step aside's
rename never flushed, passes the matrix and the core suite: in these
scenes another flush of the same folder comes before the next write
the matrix stops at.

The module's text, docs/decisions.md and docs/progress.md say the power
cut loses "what was not flushed". Wanted: either the fake disk's power
cut loses content not flushed (a file written since its last
`sync_file` comes back empty or as it was) and the stops try every
`keep` of the store's pending batches, so that M4 or M5 is caught; or
the texts say exactly what is cut and what is not, and docs/todo.md in
the Hearth repository names what is not proven (content durability at
a cut; partial loss of the store's batches).

### 4. The AGENTS.md rule's wording (to fix or answer)

"A step that renames, makes or removes something and records it
afterwards writes where the item goes into its row before the call":
for a removal there is no "where it goes", and a folder made already
has its place in its row from the plan. Proposed: "... writes into its
row, before the call, what the call will leave on the disk (for a
rename, the name it goes to), finishes the record from the row after a
cut, and gets a scene in `tests::cut_matrix` ...". And since findings 1
and 3 limit what a pass means, the rule should name what the matrix
compares, or point to the module's text that says it.

### 5. The fix's crash safety and the matrix's cost (nothing needed)

- The row with the copy's name is the step's own row, so `outside`
  makes it durable before the rename. A cut before the rename: the
  item is still at its name, `aside_already_made` answers `None`, the
  step runs from its look and writes a new name over the old one. A
  cut after it: the old name is empty and the item stands at the
  copy's name, the look of a finished rename holds it, and the record
  is finished. A rename refused `Exists`: the row keeps a name never
  used, and the next try finds the item still at its name. A read that
  came between and moved the picture: `pictured_there`. A read that
  gave the copy a picture of its own: the step runs from its look and
  the read's answer stands; nothing is lost, I2 holds. The reader found
  no order of a cut and a read that loses or overwrites bytes.
- Cost in CI: the two matrices take 96 s in the debug profile on 5
  CPUs (each is one test thread; they run beside the rest of the core
  suite), 13 to 21 s in release. Light enough for ci.yml as they are.

## Second reading, at 877aae3: approved

Read: the answers (2026-12-15-engine-cuts-answers.md) and the diff
from the first reading (9a0a890) to 877aae3: the wider `End`, the
sixteenth scene, `stopped` over every surviving suffix of the store's
pending batches, `FakeFs`'s content at a power cut, `user_folders` and
`FakeRemote::folders`, `conflict_copy_record_after_a_cut`, the
finishing branch and the row before the request in `op_aside_remote`,
its line in `start_recover`, and the AGENTS.md rule. Each of findings
1 to 4 is fixed as asked; 5 needed nothing.

The two new fixes: `conflict_copy_record_after_a_cut` finishes the
record from the transfer's row (written before the rename, as before),
takes the node a read gave the copy if there is one, writes the
conflict once (it looks for one recorded for the same node and name)
and records nothing when the copy is gone; the conflict's row is the
uncut step's (node, copy, name; the hash read from the disk where the
uncut step has the one it recorded, the same bytes). `op_aside_remote`
writes the copy's name into its row before the request (durable by
`outside`, the step's own row) and, when Hearth's picture already
shows the entry under that name, finishes with the uncut step's
conflict row and a re-plan. It trusts a name match alone; a conflict
copy's name carries the device and the time, so another hand making
exactly that name is not a real case. A resync after `epoch` still
drops such an operation (`begun_on_disk` has no line for it), as R22
asks of anything held from Hearth.

Runs on the bench machine at 877aae3 (the bench runner): fmt clean; clippy
on the workspace and with the simulator's model clean; core 1,068
passed, 6 ignored; both matrices pass (debug, the longer 149 s; still
one thread beside the rest of the suite, acceptable for ci.yml); the
simulator's tests with the model all passed (lib 184); quick 0 to
199, 0 of 200 failed, 0 differences from its list. The reader's fresh
range, 144000 to 144399: 7 of 400 fail (144075, 144170, 144210, 144215,
144239, 144352, 144397); main 5a63096 run beside it fails the same
seven with the same lines and the same count of engine steps (190,250).
Older, not classed.

The reader's changes against the new matrix (release, each a copy of
877aae3 with one change):

| | Change | Result |
|---|---|---|
| M1 | the step aside's after-cut finish off | caught: 24 of 7,020 call cuts, 249 of 8,703 stops |
| M3 | the after-cut finish without the conflict's row | caught: 24 call cuts, 249 stops |
| M4 | the step aside's rename never flushed | caught: 104 stops |
| M5 | a download's file never flushed | caught: 4,693 stops |
| M7 | the read's journal rule without the step aside | caught: 3 call cuts, 22 stops |
| M8 | a start and a resync without the step aside's lines | caught: 8 call cuts, 249 stops |
| R1 | `conflict_copy_record_after_a_cut` never asked | caught: 60 call cuts, 100 stops |
| R2 | `op_aside_remote`'s after-cut finish off (the row still written) | caught: 128 stops |
| R3 | M5 with the power cut's content restore off (the old model) | passes: so the new content model is what catches M5 |

Notes, nothing to answer: the content model covers `create`,
`write_at` and `truncate`, not `write_marker` (no scene writes the
marker; its own tests are crates/fs's). The limits the module's text
names (names and content all or none, no torn batch) stand as written.

Verdict: approved. Merged by the reader.
