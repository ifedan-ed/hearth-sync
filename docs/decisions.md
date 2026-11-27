# Decisions

Choices with lasting effect, and why. Newest first.

## 2026-11-27: the simulator after its review (sync-sim)

- The world has a judge of its own (`crates/sim/src/judge.rs`). The
  engine's guarantee functions compare the engine's account of itself
  and the model does not judge every run; so each guarantee that can be
  read from the disk, Hearth and the requests is judged from them, and
  the engine's observation is read only where the guarantee itself
  speaks of what the engine recorded. No check reads a sentence.
- A result is an outcome: the kinds of findings (guarantee and judge) in
  the order first found, and the first finding's path. Lists of expected
  failures pin outcomes and can only shrink: a new failure, another
  failure and an unexpected pass all fail the build. A red set that
  gates nothing is not kept anywhere.
- A numbered fault is never cleared. It happens, or the run ends with
  it armed and says so; in a named scenario that is a finding.
- A named scenario says exactly when things happen (`run n` stands in
  place of the seed's number before the next op) and what must be so
  afterwards (`expect` lines). The rulings' tests are written so.
- Durability of names: a change of names is durable with the flush of a
  folder that gains or loses a name by it; a rename with the flush of
  the folder the name arrives in, kept or lost whole. The review asked
  for both folders of a rename; that is harsher than a directory flush
  on any file system that honours one, contradicts the flush the plan's
  3.7 asks for, and made a correctly flushed download vanish at a power
  cut. Not followed, and said in docs/sim.md.
- A restored server. `admin restore` is the playbook's restore (new
  epochs before the first answer; ids never given twice). `admin
  restore-by-hand` is the contract's own gap (6.8, "what the guard does
  not catch"): the database as it was put back is served until the
  guard runs, and in that window an id or a number of the lost lineage
  is given again. Settling waits out the guard's minute, as it waits
  out a retry timer.
- Ids across two restores of one backup. The contract moves the id
  sequence on by 2^32 from the restored value, which lands in the same
  place twice. The simulated server keeps the promise (1.4), not the
  mechanism: it leaps from the highest id any lineage was given. The
  question is C1 in docs/sim-findings.md.
- The mounts tag is derived from the mounts answer, as section 4 says,
  not counted: it changes when the answer does and comes back when the
  answer does.
- The simulator's own faults are fixed and never listed. Every other
  finding is classed (the engine's, a ruling the engine does not follow
  yet, the model's, the contract's) before a list may hold it.

## 2026-11-24: the simulator's choices (sync-sim)

- One dependency beyond the engine: `unicode-normalization`, already in
  the build for the core (the simulated volumes store and compare names
  in each system's form; the simulated Hearth refuses non-NFC names). The
  seeded generator (splitmix64) and every fault are written here, so no
  outside crate decides what a seed means.
- The reference model is a cargo feature (`model`) of the simulator, not
  a plain dependency: the simulator builds and judges with the engine's
  own functions alone, and the model's author never needs the simulator.
  CI turns the feature on.
- The runner knows nothing of the model: it reports events through a
  `Recorder`, and the model's adapter is one recorder. Nothing of the
  engine's internals crosses that seam.
- The scenario text is the model's format, read and written here
  independently, extended with words for the faults the model has no
  name for. Where the model has no equivalent, it does not judge that
  run; the run is still judged by the engine's functions and the world
  checks.
- A run stops at its first finding, which is then shrunk to the same
  guarantee, replayed twice to prove the replay, and saved as text.
- The simulated Hearth announces small limits (16 KiB a request, 1 to
  8 KiB chunks) and the devices use matching settings, so small files
  take the paths of large ones and a run of small scenarios stays fast.
- Each share is a top-level mount on a storage of its own; overlapping
  mounts are not simulated yet (docs/sim.md lists what is not).
## 2026-11-24: the core follows the rulings R1 to R19 (sync.md 3.17)

- Case folding (R7): Unicode simple case folding, statuses C and S of
  CaseFolding.txt, applied to the NFC name and not normalised again. The
  Unicode version is the pinned compiler's standard library tables:
  Unicode 18.0.0 (`char::UNICODE_VERSION` of Rust 1.100.0). The table in
  `names::fold_char` covers where folding differs from the library's
  lowercase mapping. Changing the compiler's Unicode version is a
  migration of the database's name keys: a commit of its own.
- The device label (R3), which of two NFC-equal local names syncs (R4),
  the engine's own names compared as the volume compares them (R14), the
  exact default ignore list and ignored items as a count, not problems
  (R16), as the rulings say.
- A circle of waits is broken by parking a node under one of the
  engine's own temp names, tied to that node (R15: no invented visible
  names); the scanner follows a node parked so.
- Temp files the journal does not name go to the holding area, never
  unlinked (R14, R17).
- Read-only moves are undone on the device, a late 403 included (R18);
  an unknown hash on Hearth is not a difference (R19); an item moved out
  of a folder the other side deleted survives (R8); a name this device
  cannot hold leaves only the name behind (R10).

## 2026-11-24: the reference model stands alone (sync-model)

crates/model depends on no crate of the workspace and on one outside
crate, unicode-normalization (NFC is part of what a name is, sync-api
13). It has its own seeded random generator (SplitMix64) and its own
shrinker over the scenario text instead of proptest's: a seed must give
the same scenario on every machine and compiler for ever (I13 and the
seed archive), and the archive keeps scenario text that anyone can read,
edit and replay with this crate alone. The model does not call the
core's `guarantees` functions (docs/observation.md 4): two independent
judgements are the check.

## 2026-11-24: crash dumps, large files, the mirror's one route

- Two crash dumps (13 MB each) were committed in crates/core. Removed in
  an ordinary commit; history is not rewritten here (the public mirror's
  filter drops them from every commit). Core dumps are off in every test
  run (`ulimit -c 0`, `--ulimit core=0` in `ci/cargo.sh`), ignored by
  patterns that match only dump files (a bare `core` rule would also hide
  the crate folder crates/core), and any file over 5 MB is refused by CI
  and by the pre-commit hook.
- The public build copy is made only by `tools/export/public-mirror.sh`,
  deterministic and fast-forward only, so it can run after every merge
  without anyone choosing what to rewrite by hand.

## 2026-11-24: platform order and device sign-in (Maintainer's answers)

- Linux first (his Dell), with good Windows support as well; macOS after.
  The Linux file system implementation and its real-file-system tests come
  first when step 3 arrives. Windows name and path rules (reserved device
  names, trailing dots and spaces, case-insensitive volumes, long paths)
  are first-class in the core's name handling and decision table from the
  start (`VolumeRules::WINDOWS`, the corpus); macOS's decomposed names are
  handled in the core's logic now, its platform work comes last.
- A device's sync sign-in renews every 30 days and ends after 180 days
  idle, as the contract has it (sync-api.md 3.4).

## 2026-11-24: the core's step-1 choices (sync-core)

- One step per node and planning pass. A composite cell of the decision
  table is done as its first step; the base then records what both sides
  agree on and the node is planned again. Every step's precondition is
  checked against the world after the previous one, never against a plan
  made earlier. Slower by a planning pass per composite cell, which is
  cheap; simpler to prove.
- Waits are persisted and targeted: a node that cannot go yet records the
  node it waits for, and the transaction that changes that node wakes it.
  Without this, a first sync of a million files would plan the waiting
  ones again after every completed download (quadratic).
- The planner runs only when every mount is caught up and no scan is half
  done (contract 6.6 rule 7, and so an item moved between two folders is
  never seen as deleted from one before it is found in the other).
- Recovery keeps only operations whose restart would redo a transfer or
  leave a file between two places; all others are dropped and planned
  again from the pictures. Safe because every remote write carries its
  condition: a write that had succeeded before the crash shows in the feed
  and the planner finds both sides agree.
- Hearth's picture keeps the parent's Hearth id, not a node: the feed and
  listings may deliver a child before its parent (F3), and this needs no
  table for orphans.
- Ignore rules: a matcher of our own (about 200 lines, tested against
  gitignore's documented cases) instead of the `ignore` crate, which
  brings a directory walker, threads and file reading the core must not
  have.
- Name keys: NFC always (one name on Hearth is one name here, even on
  ext4), plus Unicode simple case folding on case-insensitive volumes,
  from the standard library's lowercase mapping and a table of the
  characters whose folding differs. The fs crate's probe of the real
  volume decides which rules apply.
- Conflict copies' local time comes from the `Clock` interface's offset,
  so the simulator controls it.
- A missing mount root (a share's folder gone from disk) leaves that
  mount alone, as a missing sync root pauses everything (I6 for mounts).
- Mount gone from Hearth's list: its local folder is kept and listed,
  nothing deleted (docs/contract-questions.md Q2).
- Dependencies: `sha2` (SHA-256, RustCrypto), `unicode-normalization`
  (NFC), `rusqlite` with bundled SQLite (the store), `proptest` (tests
  only). Nothing else.
