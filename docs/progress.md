# Progress

Newest first. What was done, what is half done, what is next.

## 2026-12-03: the mirror never rewrites what is published (branch public-incremental)

- Maintainer: no history rewrites at all. The export no longer refilters
  the whole history and demands a fast-forward of it: it finds the commit
  of main the published tip was made from (by its author and committer
  times) and lays the filtered copies of the later commits on the
  published tip (tools/export/public-graft.py). Published commits stay
  exactly as they are, trailers and all; the rules and checks apply to
  new commits only (the lines they add, the paths they touch, their
  identities and messages, new blobs, gitleaks over the new range), and a
  private path is refused in the new tip too. The earlier entry's plan to
  replace the published main is dropped.
- Matching made firmer (from Hearth Mail's export, whose upstream has
  chains of commits made in the same second): a published commit's source
  is found by its id when no rule touched it, by today's filtered copy
  being exactly it, and only then by author and committer times, with
  same-second commits told apart by their parents' sources.
- Tests added: an older list publishes a word and a later export leaves
  that commit exactly as it is; nothing new is "up to date"; a refused
  word in a new commit on top of a published one stops it; a rule change
  rewrites nothing and still fast-forwards; a new commit removing a
  refused word goes out; an unreadable public copy stops the export.
- Review (a second helper, 2026-12-03): nothing blocks. Fixed from it:
  the clone and the graft read one pinned commit of main; new commits
  that all come out empty leave the published tip as it is (up to date,
  not a refusal); two tests above. Fixed besides: two commits made in the
  same second are told apart by their parents' times. Open: a private
  record of published-to-source commits (instead of times) if a collision
  ever stops the export (it fails closed, exit 2); whether gitleaks reads
  merges' own changes over a range.

## 2026-12-03: the mirror's checks fail closed (branch public-checks)

- tools/export/public-mirror.sh searched `git log` through a pipe into
  `grep -m5` inside `if`: git died of SIGPIPE and pipefail read that as
  "no match", so a hit could be printed and still published. Every
  history is now written to a file first and searched by
  tools/export/public-scan.py with one word list (public-deny.txt) over
  file lines, file and folder paths, identities and messages; exact
  exceptions in public-allow.txt (one: the iana-time-zone-haiku crate in
  files named Cargo.lock). A check that cannot run stops the export (exit 2).
- The exemption for co-author trailers before 2026-11-25 is gone: every
  assistant trailer is stripped from messages. That changes published
  commits from the first one on, so the next normal run refuses (not a
  fast-forward) until Maintainer approves the prepared replacement of the
  published main (same trees, messages without trailers; it is an
  ancestor of what this script now makes).
- docs/reviews/2026-11-27-chunk.md named a server folder: the export now
  writes it as a relative path.
- tools/export/public-mirror.test.sh: a clean history passes; a private
  word in a file, a model name in a file, a private word in a folder
  name, a private author address, a model name in a message and an empty
  denylist each stop the export; a co-author trailer is stripped.
- Review (a second helper, 2026-12-03): the first version still passed
  binary files (crash dumps under another name), files marked -diff and,
  under a user's log.showRoot=false, the first commit; all three are now
  read (--root --text, no textconv or external diff) and tested. Also
  fixed from it: the owner's name is replaced and refused in any case; a
  message line that looks like a diff header no longer changes the
  scanner's context (messages are read as messages only); the crate
  exception is limited to files named Cargo.lock; tests added for the
  private-path, big-blob and many-hits refusals. Answered, not changed:
  AGENTS.md's "history already pushed stays as it is" is Maintainer's to
  change when he approves the replacement of the public main; a gitleaks
  run that cannot start still refuses (its message says "found
  something").

## 2026-11-27: the day's sync work, where each branch stands (coordinator)

Merged today: `crates/chunk` (below), with its review. Nothing else of
this day is on main yet; each branch is on the Forgejo remote, none
reviewed again after its fixes.

- The kill stage's "lost file" (docs/handoff-2026-11-27.md) was an
  engine fault, found with the client's new trace (`HEARTH_SYNC_TRACE`,
  branch `kill-trace`): an upload planned at one place ran after the
  person renamed the file, and its base took the file's new place while
  Hearth held the planned one; the next pass took that for Hearth's
  move and renamed the file back. No content was lost; renames were
  undone. Fixed on `core-fix` (a base records only what Hearth
  confirmed), with tests that rename between planning and the step.
  The strict kill stage then ran its whole churn; its settle found two
  more engine faults, fixed on `core-fix` since: a write whose answer a
  kill lost was not settled first (a file the person deleted came
  back), and nested folder moves were taken for a cycle (Stuck).
- Reviews finished: the model (docs/reviews/2026-11-27-model.md on
  `review-model`: 9 blocking, 13 must fix, 20 notes), the engine
  (2026-11-27-core.md on `review-core`: 8, 12, 22), the simulator
  (2026-11-27-sim.md on `review-sim`: 4, 12, 21), the chunker
  (2026-11-27-chunk.md, merged here).
- `core-fix` (from a6e7a02): the engine review's blocking findings 1,
  2, 3, 5, 8, the planning part of 9, 10 for downloads, must-fix 6, 11,
  14, and the three faults of the end-to-end runs. Open: a property
  case (a folder made again before its delete is sent), R52 as decided
  at Hearth 4f31298d with findings 4, 7, 9, 12, 13, 16, 17, R42 to R53,
  a guard for items a partial scan finds missing.
- `model-fix` (from c48af85): the model review's findings, R42 to R53
  and the new R52; in progress.
- `sim-fix` (from `sim-3`): the review's N1 to N5, N7, N9, N25, N34 to
  N37; a fault that changes an item between planning and carrying out
  its step (N35, the class of the kill-stage fault). Open: proving the
  race families catch that class, classing the quick set's failures.
- `kill-int`: `client-int` with `kill-trace` and `core-fix`, for the
  end-to-end runs; the client is to be rebased onto main and reviewed
  again after the engine merges.
- R52 (Hearth 4f31298d, changelog (j)): devices keep no "Removed by
  sync" copies; the computer's trash only where Hearth keeps nothing;
  `.hearthsync/recovered/` after a crash with a lost database. Built
  nowhere yet; AGENTS.md's I1 and I2 change with the engine's commit.
- `CONTRACT` still pins 5a7281a. It moves with the engine's merge, to a
  Hearth commit holding (g), (h), (j) and (k) (ec0b0e5a or later).

## 2026-11-27: the chunker `cdc1` and the manifest (chunk)

Built against the contract at Hearth commit ec0b0e5a (changelog (h),
and (k), which settled the five questions this work raised: the
reasons of `manifest_invalid`, a malformed hash in a manifest, 21.8's
step 0, the hex recipe part, fuzz.json's `about` text); `CONTRACT` is
not moved (it moves when the engine and the simulated
server implement section 21). New crate `crates/chunk`
(hearth-sync-chunk), depending on sha2 only and on no crate here:

- `cdc1::Cutter`: the cut points of 21.3, streaming, two words of
  state; the gear table derived from its stated rule at first use.
- `Chunker` and `chunk_reader`: one pass that cuts, hashes every chunk
  and hashes the whole file, over pieces of any size or any reader, with
  one 1 MiB buffer (peak memory 3 MB for a 4 GiB stream).
- `Manifest`: built from a cut file (`build`) or checked from the wire
  form (`validate`, `ManifestParts`) against the seven rules of 21.4
  with the server's `Limits` (21.2), among them one hash with two sizes
  (changelog (h)). Each error's `reason` is the one 21.5 lists
  (`chunker`, `hash`, `lengths`, `chunks`, `size`, `total`, `small`);
  which one comes back when several rules break is not promised. No
  JSON here: that is the HTTP crate's.
- Tests (33): vectors.json (all 11 vectors, the gear table and the
  parameters, and the table in 21.3's text) and fuzz.json (all 70
  cases, the six "hex" edge recipes among them), both copied byte for
  byte and held to their SHA-256 from `git show`; 5 properties (read
  sizes, exact cover and hashes, the bounds and the cuts against a plain
  transcription of 21.3, edits keep the chunks away from them, built
  manifests validate and round-trip); the six edge cases and 20 MiB of
  zeros cut in pieces of 1 to 7 bytes; 13 manifest rule tests; 10 unit
  tests. A deliberate off-by-one at NORMAL fails fuzz-68, in both forms
  the cutter had (see docs/decisions.md).
- Speed: the whole pass at 399 MB/s here and 370 in the review, on the
  loaded shared server: under the 400 budget, within 7.9's tenth, not
  met until measured on a quiet machine; memory 3 MB, met
  (docs/performance.md).

Reviewed: docs/reviews/2026-11-27-chunk.md (no blocking finding; the
four must-fix findings answered, the second look at 96c05b02 found it
ready). Merged to main. Next: the engine's use
(the local chunk index, upload and download by manifest in crates/core,
the requests in crates/remote, the simulated Hearth's section 21), and
what (k) left to them: crates/remote decodes a manifest into
`ManifestParts` with a wrong JSON type or unknown field as `invalid`
on the server's side of the test and `null` read as missing, and
ignores unknown fields in the server's answer; the engine keeps 21.8
step 0's state (a manifest that fails `validate` or does not match the
feed entry: download whole, use nothing of it, do not ask for that
etag's manifest again; no manifest request for an entry whose hash is
`null`); and
the measurements P1 and the rest of docs/sync.md 3.18 when both halves
exist.

## 2026-11-25: rulings R20 to R41 (contract changelog (f))

Docs only; nothing built here. The questions of
docs/contract-questions.md (Q1, M17), of the simulator's review and of
the server's review are answered in the Hearth repository:
docs/sync.md 3.17 (R20 to R41) and docs/sync-api.md, changelog
2026-11-25 (f), still version 1. docs/contract-questions.md has the
table. `CONTRACT` is not moved: the code and the simulated server do
not follow (f) yet. What follows for this repository, by crate, is in
the Hearth repository's docs/todo.md ("build, engine", "build,
simulator", "build, model"). The ones that touch a guarantee first:
R22 (a changed epoch resyncs a mount without its base or its ids; an
answer that cannot be true; no deletion from a 404), R27 (I3 judged
against the synced tree), R24 (I2's window), R21 (ignored names left
out of both trees; no folder delete over what is not held as synced).

## 2026-11-25: block-level transfer designed (contract section 21)

Docs only; nothing built here. Decided in the Hearth repository:
docs/sync.md 3.18 (the study, the reasons, the measurements, who builds
what) and docs/sync-api.md section 21 (changelog 2026-11-25 (e), still
version 1, feature `blocks`). For this repository it means, after the
server's upload sessions are live: a new crate `crates/chunk` (the
chunker `cdc1`, which must reproduce Hearth's
docs/sync-blocks/vectors.json; no chunking library), upload and
download by manifest in the core and the HTTP crate, and the simulated
Hearth's section 21. The reference model does not change. `CONTRACT`
moves to a commit holding (e) when that code begins.

## 2026-11-24, night: the core follows the rulings (sync-core)

The engine is in line with docs/sync.md 3.17 and contract 2026-11-24 (c)
(`CONTRACT`: 5a7281a). Per ruling:

- R18: a local move the rights refuse (inside, out of or into a read-only
  mount, or a late 403) is undone on the device and not listed; listed
  `read_only_move` only if it cannot go back.
- R19: an unknown hash on Hearth is not a difference (I8's check and the
  planner use the verified etag and size); a hash that arrives and
  differs makes a download, never an upload.
- R8: an item moved out of a folder the other side deleted survives at
  its new place (its base, and that of what is below it, is forgotten, so
  it is copied to the side it is gone from); a direct delete against a
  move stays cell D.
- R10: a name this device cannot hold leaves only the name behind
  (listed `other_name`); content and a folder's contents keep syncing.
- R4: of two local names one in NFC, the synced one, else the NFC one,
  else the first by bytes syncs. R7: simple folding without a second
  normalisation; the Unicode version named in docs/decisions.md.
- R3: the device label (`device` when nothing is left). R16: the exact
  default ignore list; ignored items are a count (`Observation::ignored`),
  never problems. R14, R17: the engine's names compared as the volume
  compares; a temp file no operation names goes to the holding area,
  never unlinked; a replaced file is never removed before it is examined.
- R1: the mass-change guard counts plain overwrites and deletes of files
  against the mount's synced files; conflict-copy replaces do not count.
- R5: `Engine::confirm_replaced_root` (a new root with no history). R6:
  a mount that returns syncs again by content; `Engine::keep_in_my_files`;
  a folder shut out holds its name (others are the clash). R9: listed
  `read_only_edit`. R12: short of space, proven entries are emptied
  before their days. R15: the circle-breaking parking name is now one of
  the engine's own temp names, followed by the scanner. R2, R11, R13: as
  built.
- Found by the 20,000-case runs and fixed, with a named regression: a
  deleted folder kept for ever by the base of a child whose move back is
  listed (bases of children gone from both sides are now forgotten).
- Tests: 120 in the core (12 for the rulings in tests/rulings.rs), the
  store's 8 and its crash test. Both random-run properties passed 20,000
  cases each after the last fix, and a second independent 20,000 each.
- Not done: a test of R6's returning mount (the test kit's Hearth has one
  mount); the client's display of the ignored count.

## 2026-11-24, night: rulings on M1 to M16 and the judges' disagreements

Docs only. Decided in Hearth's docs/sync.md 3.17 (R1 to R19); the table
of who changes is in docs/contract-questions.md, "Rulings". Next, in
code: the engine (R8, R10, R16, R18, R19), the model (R1, R4, R8, R10,
R16), the simulator (R10, R16, R17); then `CONTRACT` moves to the
contract's entry (c).

## 2026-11-24, later: CI findings fixed, contract (b) followed (sync-core)

- The build copy's CI (2,048 cases) found two faults in the
  case-insensitive property test, and local runs of 20,000 cases found
  four more. Fixed at the root, each with a named regression test in
  crates/core/src/tests/props.rs: a folder read where names pass between
  nodes (a store constraint error: moving nodes now let go of their names
  first); a folder Hearth deleted around a listed item (it now stays with
  the item); a circle of waits through folders not yet on disk (broken by
  a parking name); a folder deleted on disk that Hearth moved onto a name
  the disk gave another folder (Hearth's keeps the name, the other steps
  aside).
- The engine follows contract 2026-11-24 (b), commit a0e967e: move
  markers for entries gone with a folder, the amended rule 6, `rootSize`.
- Property cases: the nightly workflow runs 200,000 per property; CI on
  every push 2,048; here the case-insensitive and the case-sensitive
  random-run properties passed 20,000 cases each, clean, after the last
  fix (the runs before it found the faults above at 627, 2,990, 13,105
  and 17,088 cases).
## 2026-11-24: documentation catch-up (docs only)

- README: the status and "What exists" now name the reference model and
  say which crates are still placeholders; `ci/cargo.sh`'s settings and
  the random tests' settings listed.
- AGENTS.md: the standing rule (README, AGENTS.md and the roadmap in
  every merge; the roadmap is the Hearth repository's), helpers'
  worktrees and small rebased merges, the mirror run by the coordinator
  only, scratch on disk.
- Seen, not changed: `CONTRACT` pins the contract before its changelog
  entry "2026-11-24 (b)" (the answers to Q1 to Q6); `ci/cargo.sh` does
  not pass `MODEL_SEEDS` and `MODEL_FIRST_SEED` into its container.

## 2026-11-24: the reference model and the checkers (sync-model)

Done:

- `crates/model`, written from docs/sync.md and docs/sync-api.md only
  (and docs/observation.md for what can be seen); it depends on no crate
  of the workspace. Name rules of Hearth and of each volume, conflict
  copy names; the decision table of sync.md 3.5 as a three-way merge
  (`reconcile`); one checker per guarantee I1 to I13 and the mass-change
  guard, over a trace of observations; the settled outcome, exact where
  the plan fixes it and as a set of allowed outcomes where the order of
  devices is free; a seeded scenario generator weighted toward the nasty
  cases, the names corpus of sync.md 7.7, a plain-text scenario format
  and a shrinker.
- docs/model.md (the rules in prose, the allowed-outcome sets, the
  scenario format, how to add a guarantee), docs/model-needs.md (what a
  runner must observe, and how to fill it from docs/observation.md),
  questions M1 to M16 in docs/contract-questions.md, README section.
- Tests: 19 unit tests; 59 decision-table tests (one per cell, all 46
  cells reached); 18 mutant tests: a naive test sync broken on purpose
  in 17 ways (at least one per guarantee), each caught by the checker
  meant for it while the unbroken sync passes the same scenario; the
  property run of the naive sync, clean for seeds 0 to 999 (CI runs
  100). `cargo fmt`, `cargo clippy -- -D warnings` clean; no unsafe.

Half done:

- Seeds 1000 to 3999 still show six rare cases, listed with their
  scripts in docs/model.md, "Open findings". Not yet settled whether
  the test stand-in, the merge or a checker is at fault in each.

Next:

- The simulator (`sync-sim`) maps the engine's observation to
  `hearth_sync_model::trace::Trace` (docs/model-needs.md) and runs the
  generated scenarios against the engine, calling `check::check_trace`.
- The open findings; answers to M1 to M16.

## 2026-11-24: step 1, the core and the store (sync-core)

Done:

- `crates/store`: SQLite state database (schema 1, forward-only
  migrations, WAL, `synchronous=FULL`, full fsync on Apple systems),
  behind the core's `Store` interface; same contract as the in-memory
  `MemStore` (conformance suite, random batches compared with it, failures
  injected at every write point, a killed writer process leaving only
  whole batches).
- `crates/core`: the engine as a deterministic state machine stepped by
  its host; every outside thing behind a trait (`Fs`, `Remote` with the
  contract's requests and conditions as types, `Clock`, `Random`,
  `Scheduler`); the feed client of contract 6.6 (rules 1 to 7, listings,
  cursor expiry by reason, epoch and instance changes); scanning with
  rename and move detection by file id; hashing at rest; the decision
  table as data and the planner; the executor with resumable downloads
  (ranges, temp files, hash check, swap that keeps the replaced file) and
  upload sessions (chunk hashes, second hash while reading, repeatable
  finish); conflict copies; the holding area with its 7 days; selective
  sync and ignore rules; the root marker, mass-change and server identity
  guards; error classes and backoff; recovery after a crash; the
  observation interface and the guarantees as functions; the photo
  uploader's shapes.
- Tests (all green, `cargo clippy -- -D warnings` clean): 102 in the core
  (every cell of the files and folders tables end to end by name, the
  creations, rights, names from the corpus, guards, the holding area,
  cursor expiry and restored servers, lost answers, corrupted downloads,
  a crash between every two steps of a scenario, a store failure at each
  of 60 write points, a deleted database, the same seed giving the same
  run, the store contract, and property tests: random changes on both
  sides on a case-sensitive and a case-insensitive volume with random
  crashes, a replayed feed, names over the corpus' alphabet); 8 for the
  SQLite store against the same contract and random batches compared
  with the in-memory store; a killed-writer crash test; the budgets
  benchmark (docs/performance.md). Property cases run locally: 1,024 per
  property; the nightly workflow runs 200,000.
- The random tests found, and the code now handles: a resync listing
  that removed what its last page delivered; swapped names waiting on
  each other (now untangled through a parking name); a move into a name
  whose holder Hearth itself moved there; folder moves whose children
  were renamed at the same time; and a gap in the contract's feed rules
  (docs/contract-questions.md Q6).

Not done in step 1 (by the plan's split or the brief):

- The real file system (`crates/fs`), HTTP (`crates/remote`), the CLI, the
  simulator (`crates/sim`) and the reference model (`crates/model`) are
  other helpers' work.
- Exec bit and mtime-only changes are not synced; folder size prompts are
  not asked (docs/contract-questions.md Q4, Q5).
- Moves between mounts are done as delete and create, not as the
  server's id-keeping move.
- Parallel transfers: one operation step at a time; the host may later run
  steps of different operations side by side.
- The holding area is not trimmed early when the disk runs short.

Next: sync-sim drives the core through `Env` and `Engine::step`
(docs/observation.md); sync-model checks the guarantees over traces.
