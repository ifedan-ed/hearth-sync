# Decisions

Choices with lasting effect, and why. Newest first.

## 2026-11-27: the model follows R20 to R41 (sync-model)

- A checker asks what a ruling says and no more. Two checks of the
  draft asked more than their ruling and were cut back: a folder's
  delete was held to the same relative paths in the synced tree (R27
  asks for the files' contents "for that entry", and a renamed file is
  still that entry), and no request at all was allowed while a replaced
  file waits under its temporary name (R24: "other operations may run
  in between"). The stand-in passing a check is no proof the check is
  sound for an engine: each rule is read against the ruling's words.
- The engine's own names are left out of Hearth's tree as well as the
  device's (R21: the two patterns are in every root's list), and listed
  where Hearth has them. An item Hearth renames to one is deleted on
  Hearth for this device, like one renamed to any ignored name; it is
  not an R10 pair.
- A trace names entries by path. Where a ruling speaks of an entry
  (R27), the checker looks for the content in the device's whole synced
  tree, and reads "both had" over the run so far: sound for every
  engine, blind only where equal contents sit in two places
  (docs/model.md says so; contract-questions M19 (f) asks for ids).
- One new scenario op, `fault <device> network-change` (R25: "a
  network change is a recorded op"), because I7 must know that the
  event gives a device nothing to do. A restore the server does not
  notice, an act behind Hearth's back and a storage that is down need
  no event of the model: a judge sees them as `admin restore`, as the
  web person's act and as nothing (docs/model-needs.md).
- From a restore or a lost database to the next settled point a device
  is judged as one without history (R22, R13): it takes away only what
  later news justify. What that lets it do is a reading
  (contract-questions M19 (d)).
- Rules the stand-in cannot provoke (a crash inside the swap, a holding
  area emptied, the slow timer) are proven on traces written by hand,
  once broken and once kept, in the unit tests of check.rs; the
  scenarios the rulings name as tests are in tests/rulings.rs, with the
  outcome each ruling states.
- The stand-in sends a write only when Hearth can take it, deletes a
  folder child by child unless nothing below it changed since the base
  (3.5), and records each round's commit as a step, so that the synced
  tree is seen to change at an engine's step.
- The merge hands on a synced state for a listed item only while the
  device holds the item. An item the outcome leaves on Hearth alone
  (moved there into a folder that waits for its name) has none, or the
  next merge deletes it on Hearth as if the person had (seed 8712).
- Names outside sync are left out of what is compared (R21), not out
  of the disk: an ignored file holds its name on the volume, and an
  item of Hearth's that wants that name waits or keeps the name it has
  (seed 9809). And a folder kept for its ignored files is one folder
  with Hearth's new folder of that name (seed 9168; 3.5, "folder and
  folder").
- In the stand-in a file whose entry Hearth has deleted is a new entry
  when it is sent again (R22 part 1: no id twice). Its trees share ids
  between devices and Hearth, so this has to be said; an engine gets it
  from Hearth.
- After a replaced root or a lost database the version check counts as
  "still somewhere" only what Hearth's files hold or a device holds as
  a file of its own: another device's synced copy stands for Hearth's
  file and nothing more.

## 2026-11-25: the model's listings name their side; a trace is bounded (sync-model)

- A listing in a trace is an item on a side (`trace::ListedAt`), not a
  path. A device may hold another item at the very path of the Hearth
  item it lists, and the checkers that had to guess the side from a
  path had been loosened until they excused too much. An item that is
  on both sides under two paths is a pair: the reason on the side
  where the obstacle is, `other_name:<path>` on the other
  (docs/model-needs.md).
- What a reason explains and when it is true is one module
  (`listing`), used by I8, I10 and the version check. A reason explains
  only what its own rule says; one on the wrong side, or unknown, is
  untrue. A checker is never relaxed because a case is hard to judge:
  every allowance names its rule or ruling beside it.
- A person's act meets a device's disk as the volume itself compares
  names (`name::volume_key`, the table of sync.md 3.8). The engine's
  key (`name::name_key`) is its estimate (R7) and is used only where
  the plan has the engine decide by it. The two differ exactly where
  R4 arises, which no generated scenario could reach before.
- A runner is bounded by design: it ends a run that does not come to
  rest with `Event::Stuck`, which I7 reports, and the trees of a
  trace's snapshots are shared (`trace::Shared`), so a trace costs
  memory for what changed. No run is cut silently or by a memory cap.
- The test stand-in is held to the documents like an engine: where a
  seed shows it breaking one, it is fixed. Without its history it
  forgets which of its files are Hearth's entries elsewhere (its trees
  share node ids, an engine's do not).
- Every failure of a random run is kept in
  crates/model/tests/regressions.rs as its shrunk scenario; a scenario
  there is never edited to pass.
- Clippy's pedantic lints are on in crates/model (the library and its
  tests), each exception at its item with the reason.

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

The model's name keys follow Unicode 18.0.0 (sync.md 3.17, R7): case
folding from the pinned compiler's lower-case mapping (Rust 1.100.0)
plus the table of characters whose simple folding differs, and NFC from
unicode-normalization 0.1.26; both are that version, and a test in
crates/model fails if either changes. The core's keys must use the same
version (R7); a change is a migration of its database.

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
