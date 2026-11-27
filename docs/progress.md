# Progress

Newest first. What was done, what is half done, what is next.

## 2026-11-27: the simulator after its review, level with the rulings (sync-sim, first stage)

Built against the contract's working text with changelog (f) and (g);
`CONTRACT` still pins (c) and moves when the engine follows (f). The
engine and the model under test are main's (de5a4c7); the engine's
(core-rulings) and the model's (model-rulings) branches are not in yet.
Review: docs/reviews/2026-11-25-sim.md; what was done about each finding,
with its test, is the table in docs/sim.md.

Done:

- The world has a judge of its own (`judge.rs`): I1, I2 with R24's
  window, I3 as R27 words it (by entry id, both rules), I5, I6 from the
  requests, I7, I8, I9 from Hearth's tree, I10 by checking every listing
  against the world, I11 at a power cut, R26's abort, a paused engine.
  Every step is judged, the step a process dies or the power is cut in
  and the first step after a lost database included.
- The safety nets: outcomes pinned in lists that can only shrink
  (`scenarios/known-failures.txt`, `quick-expected.txt`, an archived
  seed's `# outcome:`); the corpus test, the archive test and the quick
  set fail on a new failure, another failure, an unexpected pass and a
  listed name that was not run; a numbered fault is never cleared and a
  named scenario whose fault never happened has a finding; `hunt`
  compares with a baseline and tools/mutants.py demands the unmutated
  engine NOT CAUGHT and each mutant CAUGHT AS MEANT.
- The simulated server: R22 (ids), R23, R26, R29 (a restore by hand
  served until the guard runs), R30 (the owner renames a shared top),
  R31 (`admin storage-down`), R37 (kind changes and removals behind
  Hearth's back), the mounts tag derived from the answer, contract (g)
  10.5 and 10.6; table tests per section (`hearth/tests.rs`). The walk
  through R20 to R41 and (f), (g) is a table in docs/sim.md.
- The disk: names durable by directory flush, lost one by one; a
  person's save flushes nothing of the engine's; a vanishing root is a
  cut.
- Scenarios: `expect` lines state a named scenario's outcome; `run n`
  says exactly when; `rulings/` has the tests R21 to R37 ask of the
  simulator (two families generated, one scenario per disk call); the
  generator renames into and out of ignored names and uses the new
  operator acts. The corpus' "big" files are larger than one request
  now (they were 713 bytes).
- Found: E10, E12, E13, E15, E16; the rulings the engine does not follow
  yet, each by its own test; two questions for the contract (C1, C2);
  and fifteen faults of the simulator itself, fixed (docs/sim-findings.md,
  the last section).

Results, on the engine and model of main with this simulator (commands
through `ci/cargo.sh`, build volume of this worktree):

- `test --release -p hearth-sync-sim --features model`: unit 68 (the
  server's table tests, the judge's, the disk's, the scenario reader's,
  the lists'), archive 1 (4 seeds: 3 fixed, 1 open, each as its file
  says), corpus 1 (208 named scenarios, 41,663 engine steps, 112
  numbered faults armed and 112 happened, 55 failing exactly as
  `known-failures.txt` lists them), determinism 2, judges 7. All pass.
  Without the feature (`test -p hearth-sync-sim`): the same tests, the
  lists' outcomes not compared (they are written with the model's
  judge).
- Named scenarios, the 55 that fail: 8 by engine faults (E1, E5, E10,
  E12 twice, E13, E15, E16), 13 by rulings the engine does not follow
  yet (R21 four, R22 two, R24 five, R25, R37), 34 by the model of this
  commit alone (MR24 26, MR16 six, MR21, MQ2).
- Quick set, `quick --model --count 200 --first 0 --shrink 0 --expect
  crates/sim/quick-expected.txt`: 200 seeds, 135,462 engine steps, 88
  failing, all as listed: 36 by engine faults (E1, E6, E7, E8, E10, E12,
  E13, E16, E17, E18, E19), 9 by rulings (R22, R24), 43 by the model
  alone, 0 by the simulator. The exact seeds by cause are in
  docs/sim-findings.md, "The quick set".
- `clippy -p hearth-sync-sim --features model --all-targets -- -D
  warnings` with the pedantic set (the crate's own lint table): clean.
  `fmt --all --check`: clean.
- `determinism --count 50 --model`: 50 seeds run twice, 0 differed.
  The quick set run four times in separate processes gave the same
  outcomes and step counts.
- `clippy --workspace --all-targets -- -D warnings` (the build without
  the feature, as CI runs it): clean.
- The mutation check (`MUTANT_SEEDS=30 tools/mutants.py`, 208 named
  scenarios and 30 seeds per mutant): the unmutated engine NOT CAUGHT;
  five of seven mutants CAUGHT AS MEANT (three of them were not caught
  at all at the review); a sixth, skip-upload-rehash, was caught only
  by I8, which showed that no judge looked at what an upload announces:
  the link now does (I5), and the mutant is CAUGHT AS MEANT; the
  seventh, missing-root-as-empty, is NOT CAUGHT because it does no harm
  (the engine's other root guards hold), as the review found. The table
  is in docs/sim-findings.md.

Waiting for the other two branches (then: rebase, adapt, run the full
sets, rewrite the three lists):

- The model's branch: the adapter (`model.rs`) fills the old model's
  trace. To change when the model merges: `holding` split into the
  temporary places and `held/` (R24); the codes `recovered` and
  `kept_for_ignored`; the words the model gains for what is run without
  it today (a restore without new epochs, a storage that is down, a
  change behind Hearth's back, the owner's rename, a network change);
  every `M` line of the lists.
- The engine's branch: `MountInfo.owner` and `ownerName`, `details.owner`
  of a 507 (R35); `details.mount` of the 503 of a storage that is down
  (R31: answered today without the mount's name); the `ProblemKind` a
  web-made engine name is listed with (`rulings/r21e` expects
  `NameNotHoldable`); every `R` line of the lists; E6 to be looked at
  again behind E16; the mutants' patches (tools/mutants.py matches
  engine source text and stops loudly when it no longer applies), and
  two new mutants the rulings name (a blind retry after a 412; the
  synced hash taken from the feed).

Not done, or not proven:

- The merge set (2,000 seeds) and the nightly set were not run: on the
  engine before the rulings they would list the same classes many times
  over. The quick set and the named corpus were.
- Of the quick set's failing seeds, the classes were replayed by sample,
  not seed by seed (docs/sim-findings.md says which).
- The shared request scripts (sync-api.md 17, 20.6) do not exist; the
  simulated server is held to the contract by its table tests and by
  reading.
- Not simulated: see docs/sim.md.

## 2026-11-27: the model follows R1 to R41 (sync-model, branch model-3, not merged)

Built against the plan and the contract as they stand in the Hearth
repository at 64ab0a8b (docs/sync.md 3.17 with R1 to R41;
docs/sync-api.md with changelog (f) and (g)). `CONTRACT` is not moved
here: it pins what the engine and the simulated server implement.

Done (crates/model; docs/model.md has each rule, and a table of R20 to
R41 with what the model does about each or why it is not touched):

- R21: names outside sync (the ignore list and the engine's own names)
  are left out of both trees in the merge and in every comparison; an
  engine name on Hearth must be listed; nothing outside sync is the
  subject of a request or changed by an engine step; a folder's delete
  is judged by R27 for every file in it and takes along nothing the
  device lists as kept; a folder made again for what Hearth holds in it
  is listed `kept_for_ignored`.
- R22 (and R13): from a restore, or a lost database, to the next settled
  point a device is judged as one without history: it takes away only
  what later news justify (I6, I12).
- R24: I2's window: an unsynced content at no real name only under a
  journalled temporary name, never at a settled point, never in `held/`
  unless listed `recovered`; no rest while it waits, no request after a
  crash before it is out. `DeviceView::temporary` apart from `holding`.
- R25: what a settled device sends, counted; `fault <device>
  network-change` as a scenario op, generated.
- R27: I3 from `Write.before`, Hearth's tree before the step and the
  device's synced tree before the step; the synced tree takes only what
  both sides had.
- R31, R37: a folder is listed `no_longer_shared` only for a mount that
  left; a held copy is judged by what Hearth's trash holds, never by a
  mount's flag.
- The six findings of 2026-11-24 are settled, each with its shrunk
  scenario under the seed's name in tests/regressions.rs: 1359 and 1383
  the stand-in, 1300 a checker, 1439 the merge (R18) and then a checker,
  1883 the stand-in and a checker, 1311 the trace's format (a listing
  did not name its side) and the checker that read it.
- Found by the long runs of this work and kept the same way: seeds 562,
  563, 219, 3588, 408, 1662, 1240, 1137, 2621, 8451, 8712, 9168 and
  9809. The merge was at fault in three. In 8712 an item left on Hearth
  alone, inside a folder that waits for its name, stayed in the synced
  tree, and the next merge deleted it on Hearth as if the person had.
  In 9809 a name the disk holds for an ignored file was taken for free.
  In 9168 a folder kept for its ignored files was held apart from
  Hearth's new folder of the same name. A checker was at
  fault in 562, 563, 219 and 3588 (one fault), 408, 1137, 2621 (these
  three in rules this work had just added, cut back to what R21 says)
  and 8451; the stand-in in 562, 408, 1662 and 1240.
- The draft left on this branch by the stopped attempt was read against
  the plan and the contract. Kept: the listings module, the sides of a
  listing, the shared trees of a trace, the bounded runner, the
  regression archive. Changed: engine names on Hearth are filtered like
  ignored names (the draft kept an R10 pair for them, and its own
  checker then forbade what its merge did); the folder delete check and
  the swap-window check asked more than their rulings; R27's second
  rule read "both had" at one step only; a mount that left by a restore
  was not known to have left; the stand-in sent writes in an order
  Hearth would refuse and recorded its commit at no step of its own.
- ci/cargo.sh passes MODEL_SEEDS, MODEL_FIRST_SEED and the model's other
  settings into its container.
- Clippy's pedantic lints hold for the library and for the tests (they
  were switched on by the draft but not followed: 172 findings in the
  library).

The generator changed (a network change now and then, one more fault
kind, one more refusal code), so a seed names another scenario than it
did; the archive keeps scenarios as text and is not affected.

Proof, at commit ff7e58c, every command through ci/cargo.sh (the pinned
container, under the load guard):

- `cargo test -p hearth-sync-model --locked`: 33 unit tests (9 of
  them the checker rules shown on traces written by hand, broken and
  kept), 79 decision-table tests (one per cell, and the rulings), 40
  mutants (each caught by the checker meant for it, on a scenario the
  unbroken stand-in passes), 62 regression scenarios, 10 scenarios the
  rulings name as their tests, the property test on seeds 0 to 99 and
  its determinism test, the replay tool: all pass.
- The property run, release build, `MODEL_SEEDS=1000` with
  `MODEL_FIRST_SEED` 0, 1000, and so on to 9000 (ten runs): 10,000
  scenarios, 2,266,442 steps checked, 43,173 settled points, 17,093 of
  them against the exact outcome, no violation and no panic. 83 to 122
  seconds per thousand seeds on the loaded build server; the longest
  run is 3,060 steps (seed 9509).
- `cargo clippy -p hearth-sync-model --all-targets --locked -- -D
  warnings` with the pedantic lints on in the library and in every
  test file, and `cargo fmt -p hearth-sync-model --check`: clean.

Not proven: seeds above 9999. The long runs kept finding one rare case
per thousand seeds or so up to 9999 (thirteen in all, listed above);
the same should be expected above it, and each is a fault to settle,
not noise.

Open: the readings M18 and M19 of docs/contract-questions.md (the hash
check once settled; the slow retry; R24 (b) for a judge; what a resync
without history may still take away; how long a kept folder stays
listed; entries by path; a waiting item that steps aside). Not done:
the exact outcome is not computed for windows with a restore or a lost
database (the general checks judge them); a trace has no entry ids
(M19 (f)).

Waiting: the reviewer's reading before merge. The simulator adapts to
the public changes listed in the hand-over.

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

## 2026-11-25: the simulator (sync-sim)

Done:

- `crates/sim`: the real engine run against a simulated disk (the name
  rules of ext4, APFS, HFS+, NTFS and FAT; file ids reused on ext4;
  journal-like durability with power cuts and torn writes; disk faults),
  a simulated Hearth from docs/sync-api.md alone (contract (c)), a
  network with faults at numbered requests, per-device clocks, several
  devices and a web user. Crashes, power cuts, store cuts and a deleted
  database at numbered points. Judged after every step by the engine's
  guarantee functions, by checks of the world (each settled disk against
  Hearth, quiet after settling) and, with the feature `model`, by the
  reference model's checkers; the scenario text is the model's format.
  Failures shrink, are archived (crates/sim/seeds) and replay exactly.
- 120 named scenarios (the Nextcloud desktop client's test classes and
  known failures) and the names corpus on every volume kind; the quick,
  merge and nightly sets; the mutation tool (tools/mutants.py, seven
  broken engines); CI (Forgejo: tests and the quick set; the build copy:
  eight nightly shards).
- Tests on ae4c094: unit 8, archive 1, corpus 1 (126 scenarios, 34,453
  engine steps, 16 known failures each tied to a finding), determinism 2;
  clippy and fmt clean.
- Found: E1 to E9 (docs/sim-findings.md); E2, E3, E4 fixed in ae4c094.
  Quick set on ae4c094: 200 seeds, 303,274 engine steps, 106 failed, not
  yet triaged.

Not done or not proven:

- The quick set's failures are not triaged; it does not gate CI yet.
- The mutation check has not been run on ae4c094.
- No long campaign yet (the nightly shards wait for the build copy).
- The shared request scripts that keep the simulated Hearth equal to the
  Go server (sync-api.md 17) are not written.
- Not simulated: overlapping mounts, external storage, end-to-end
  folders, selective sync, names that are not UTF-8, path length limits
  (docs/sim.md).

Next: triage the quick set; run tools/mutants.py; longer campaigns.

## 2026-11-25: the model follows the rulings (sync-model, branch model-rulings, not merged)

Done (crates/model): R1 (mass change counts deletes and overwrites, per
side and mount, against the synced tree), R3 (device label), R4 (device
trees kept by names on disk; the keeper rule; the `name_clash` truth),
R6 (a left mount's folder stays, unsynced, listed `no_longer_shared`),
R7 (Unicode 18.0.0 named and tested), R8 (moved out of a deleted
folder survives), R10 (only the name stays behind; I8 maps through
`other_name:<Hearth path>`), R14 (engine names compared as the volume
compares), R16 (the default ignore list; ignored names outside every
comparison and never listed; a folder kept for ignored files listed
once), R17 (holding covers `.hearthsync/tmp` and `*.hearthtmp`, in
docs/model-needs.md), R18 (refused moves undone, listed only when they
cannot go back). Also: a read-only copy is uploaded when the person may
create; no conflict copies of an item kept local by a refused name.

Tests: 21 unit, 66 decision-table (rulings included), 18 mutants (all
caught), fmt and clippy clean. Not clean: the property run (see
docs/model.md, "Open findings"), including the CI default seeds.

Waiting: a reviewer's reading before merge (AGENTS.md, "How the sync
work is done"); M17 (engine names against the ignore list; renames into
or out of ignored names).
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
