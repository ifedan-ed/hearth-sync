# Decisions

## 2026-12-05: NTFS keeps two Unicode forms of a name as two files: `VolumeRules::WINDOWS` says so (the lead's ruling on the real-disk measurements)

Measured by `two_spellings_of_a_name_are_what_the_engines_rules_say`
(crates/fs/tests/real_disk_identity.rs) on GitHub's runners (run
47484141136; the ext4 column also on the test machine):

| Pair | ext4 | APFS | NTFS (D: and C:) |
| --- | --- | --- | --- |
| Angstrom sign U+212B / composed U+00C5 | two files | one name | two files |
| `été.txt` in NFC / in NFD | two files | one name | two files |
| `report.txt` / `REPORT.txt` | two files | one name | one name |
| `été.txt` / `ÉTÉ.txt` | two files | one name | one name |

NTFS compares names by code points through its upper-case table and
normalises nothing; the constant said two forms were one name there
(E40, R7's estimate). The ruling: `WINDOWS.forms_distinct = true`. With
it:

- The test kit's volume with Windows' rules compares by code points
  (`NameCompare::CodePoints`) by default, so the kit holds both forms as
  NTFS does.
- The plan's rows decide what follows: Hearth holds names in NFC and
  compares them exactly, so two files whose names are one in NFC are
  R4's case on every volume that holds both: the first synced, the
  second listed `name_clash` until the first leaves the name. On such a
  volume a file of Hearth's comes down beside the device's other
  spelling where the folder takes no upload (E40's rule for ext4).
- Changed expectations: E40's scene on Windows' rules moves from "holds
  one spelling" (the device keeps its file, Hearth's listed
  `name_clash`) to "holds both" (Hearth's comes down under its own
  spelling beside the device's, which is listed `read_only_create`); the
  kit's own test of the code-point volume checks the new default;
  `volume::tests::each_file_systems_facts_build_its_rules` compares the
  NTFS facts with the constant itself. The scenes of seed 21773
  (`tests/names_by_code_point.rs`) hold unchanged: they ran on a
  code-point disk already. No other scene leaned on the old value.

## 2026-12-05: the engine's rules for names are built from what the volume answers (the set-up probe, docs/sync.md 3.8; the lead's rulings)

Before: a host handed the engine one of three constants
(`VolumeRules::LINUX`, `MACOS`, `WINDOWS`), and real disks overturned two
of their assumptions (APFS moves a birth time back to a modification time
set before it; NTFS keeps two Unicode forms of a name as two files). Now
the host probes the root's volume at every start
(`hearth_sync_fs::probe`), the engine is given the facts
(`Config::volume`, a `volume::Volume`), its rules are built from them by
one function (`VolumeRules::from_facts`), and the facts are stored with
the root and compared at every start. docs/core-design.md, "The volume
probe", has what is measured and how.

- One explicit path: no fallback to a constant. A fact the rules need
  that was not measured, or answers the rules cannot describe, refuse the
  volume with the fact named (`volume::Unsupported`); the host starts no
  engine and shows the words.
- Changed facts stop the engine (`PauseReason::VolumeChanged`, each
  change named). Nothing new is adopted silently: the person moves the
  folder back, or sets the root up again (`confirm_replaced_root`, which
  means a new disk: every base dropped, R5, and the message says so).
  The lead's ruling (2) of the design note.
- A store with no facts stored (a first start, an older schema, a lost
  database) records the facts of its start. A move to another disk made
  before the first probe is not seen by this check; the root's marker
  and volume id guard that case as before. The lead's ruling (1).
- The record carries the version of the question set (`QUESTIONS`). A
  record of another set is compared on the facts both hold only: a
  question added is never a stop. The lead's addition.
- The constants stay as what tests compare built rules with and what the
  kit's volumes are set up from; each system's expected facts build its
  constant exactly (`WINDOWS` corrected by the entry above).
- Name questions the probe does not ask: the Windows device names (`CON`
  opens the console on Windows, so it is not made); `windows_names`
  refuses them whenever any Windows name is not kept as given, which can
  only list a name the volume could hold.
- Number reuse is "seen" or "not seen in 4 tries" for a file and a
  folder, never "never", and has no chance part in the record, so a
  volume gives the same record at every start.

A known product limit (the lead's ruling (3)): a volume whose rename
that refuses a taken name, or whose atomic swap, is measured as not
available does not start: the engine's guarantees for a download (I2,
I4: the old file kept under the temporary name, nothing replaced
unexamined) rest on both. Which common volumes that shuts out, by reading
of the kernels' rename code and not measured, except where said:

- Linux: an NFS mount (the NFS client takes no `renameat2` flags:
  `EINVAL`); an SMB/CIFS mount and NTFS through the ntfs3 driver and
  exFAT (each takes `RENAME_NOREPLACE` only, so no swap); FAT (vfat)
  before Linux 6.0 (the swap was added in 6.0); ext2 under the old ext2
  driver (no-replace only). ext2 mounted by the ext4 driver, as Ubuntu
  does, has both (to be measured by the CI run on its image).
- macOS: FAT, exFAT and SMB volumes, where `RENAME_SWAP` answers
  `ENOTSUP`, by reading.
- Windows: none by this rule; the swap is not measured there until a
  Windows layer chooses its call.

Whether the engine should later run on such volumes by another route is
the owner's question, not built now.

Choices with lasting effect, and why. Newest first.

## 2026-11-27: the chunker and the manifest (chunk)

- Two pins for a while. `crates/chunk` is built against the contract
  at Hearth ec0b0e5a (changelog (h) and (k)), and its test data is
  copied from there; `CONTRACT` still names 5a7281a, which has no
  section 21, because nothing that talks to a server implements
  section 21 yet. The rule: no crate of the engine (crates/core,
  crates/remote, crates/sim) uses `hearth-sync-chunk` until `CONTRACT`
  names the crate's contract commit (ec0b0e5a or later), and the first
  commit that adds such a use moves `CONTRACT` in the same commit. If
  the contract moves on first, the crate's pin, its copied data and
  this note move with it.

- The gear table is derived at first use (`LazyLock`) from the rule
  21.3 states, not written as 256 literals: the source says what the
  contract says, and the vectors' `tableSha256` checks it.
- The cutter is four short loops, one per phase of a chunk's length,
  rather than one loop that tests the length at every byte: the plain
  form ran at 732 MB/s alone and 290 MB/s for the whole pass, under the
  budget of 400; the four loops ran at 1,352 and 330. A property test
  holds them to a plain transcription of 21.3 on every run, and a test
  feeds the edge cases in pieces of 1 to 7 bytes.
- `Chunker::update` works in 64 KiB blocks so the three passes over each
  byte (whole hash, cut, chunk hash) read it from cache: the whole pass
  over large slices went from 330 to 399 MB/s (370 in the review's
  run). The budget is still not met on this machine
  (docs/performance.md).
- The manifest has two forms: `ManifestParts`, as the wire carries it,
  unchecked; and `Manifest`, made only by `build` or `validate`, which
  share one set of checks. JSON stays in the HTTP crate, so this crate
  needs nothing but sha2. The limits are a `Limits` value from the
  server's hello; there are no defaults.
- The `reason` strings of `ManifestError` are the ones 21.5 lists since
  changelog (k). `NotContiguous`, which only `build` can meet (a chunk
  list that did not come from this crate's chunker), has none: it is
  this engine's fault, never a contract reason.
- The crate and sha2 are built optimised in the test profile
  (`[profile.dev.package]` in the workspace manifest): unoptimised, the
  vectors and properties (a few hundred MiB) take minutes instead of
  about 40 s. Other crates' tests are unchanged, except that sha2 is
  faster for them too.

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
