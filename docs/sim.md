# The simulator

`crates/sim` runs the real engine (`crates/core`, unchanged) against a
simulated disk, network, clock and Hearth, drives it with scenarios that
include crashes and faults at numbered points, and judges every step. It
is layer 3 of the plan (Hearth repository, docs/sync.md 7.3), where "no
room for errors" is earned: one thread, no real time, so a seed is a
complete description of a run and any failure replays exactly.

## How a run goes

1. The world is built from the scenario's header: Hearth with a home
   mount and the shares named, and per device a disk of the volume kind
   named, a network link, a clock in the device's time zone, and an engine
   on an empty in-memory state database.
2. The ops are played in order. Between two ops the engines take a number
   of steps the seed chooses (or exactly `run n`), one device at a time,
   the device chosen by the seed; so a person acts at any moment, also in
   the middle of a transfer.
3. Every engine step is judged: I1, I2, I3, I5 and I6 by the world's
   judge, I4 and I6 by the engine's own functions, I11 after every crash.
   The step in which a process dies or the power is cut is judged like any
   other, with the disk as the cut left it, and so is the first step after
   a deleted database.
4. At `settle` (and at the end of every scenario) standing conditions are
   lifted: the network returns, the root comes back, space is freed,
   denied paths open, Hearth serves again. Numbered faults are not
   cleared: one that has not happened yet happens while settling. The
   engines then run until each is quiet: idle, and Hearth's wait has
   nothing new. Then I2's bound and I7 to I10 are judged, every disk is
   compared with Hearth, and quiet is checked: four more steps of each
   engine may make no request but the wait and change nothing on disk.
5. Hearth takes a backup at every settle (what `admin restore` restores).
6. At the end every numbered fault is counted as armed and as having
   happened or not. In a named scenario a fault that never happened is a
   finding (`scenario[Run]`): a scenario written to meet a power cut must
   meet it. In a generated scenario, which arms faults blindly, they are
   counted and the counts printed with the set.

A run stops at its first finding: that is what is shrunk, archived and
replayed.

An engine is told nothing the scenario does not say (plan 3.17, R25):
settling tells it that the network changed only when its network came
back; `fault "<device>" network-change` is the word for a change with
nothing else. A `confirm` answers the device's present pause, or, when it
is not paused yet, its next one up to the end of the next settle (a
scenario writes it on the line after the act that will make the engine
pause).

## What is modelled

### The disk (`disk.rs`, `volume.rs`)

- Names by the volume's rules, written from the operating systems'
  documented behaviour, not from the engine's name code: ext4 (case
  sensitive, bytes as given), APFS (case insensitive, normalisation
  insensitive, preserving), HFS+ (as APFS, stores names decomposed), NTFS
  and FAT (case insensitive by an upper-case table, no normalisation,
  Windows' refused characters, trailing dots and spaces, device names).
  Each kind tells the engine the rules a real probe would
  (`VolumeKind::rules`).
- File ids that stay with an item across renames; on ext4 a freed number
  is given to the next new item.
- Durability as POSIX promises it and no more (the invariants at the top
  of `disk.rs`): a change of names is certain to survive only after
  `sync_dir` of every folder it touches (both, for a rename across
  folders); `sync_file` makes that file's bytes and times certain and no
  name. A power cut keeps or loses each unflushed change in one of two
  patterns the seed picks: as a journal would (a prefix of the name
  changes, per file a prefix of its writes) or scattered (each by itself,
  so a later rename survives an earlier unrelated one and a lost write
  under a kept later one leaves zeros), a lost write possibly torn. A
  change never survives one it stands on. A killed process (not a power
  cut) keeps everything. This is harsher than ext4 in practice and is
  meant to be: an engine correct here is correct there.
- A person's act is durable at once with the folders leading to it, and
  flushes nothing of the engine's.
- A rename moves the item's change time. Every item remembers whether it
  was ever at a real name, which is how a replaced file waiting in the
  engine's temp place is told from a download in progress.
- Faults at numbered calls, each happening once: the process dies; the
  power is cut; the disk is full from a write on; a read returning other
  bytes than were written; a file changing between two reads of it.
  Standing: permission denied below a path; a file in use by another
  program; the root missing, replaced by an empty folder without the
  marker (both a power cut for the disk that was there), or answered by
  another volume with the same files.
- The disk's own contract: the engine may remove only its temp files and
  holding-area entries; any other removal is recorded as a breach of I1.

### Hearth (`hearth/`)

Built from docs/sync-api.md alone (version 1 at the `CONTRACT` pin,
changelog (c), and of changelog 2026-11-25 (f) the rulings named below),
section by section: discovery, mounts and their tag, the
feed with numbers per storage, markers decided when the change is made
(one per departing entry; a move inside a mount leaves a marker that is
delivered only if the entry has left the mount when the feed is read),
`list` on every folder placed by a move or restore after the cursor,
`rootSize` on every listing,
paging that never ends between equal numbers, cursors sealed and expiring
by retention, epoch, `ahead` and `invalid`; listings paged by id; one
entry; wait; ranged reads on `If-Match`; conditional writes with the
refusal bodies of 8.4; the no-change write; moves keeping ids, also
between mounts; trash and versions; upload sessions with per-chunk and
whole hashes, a finish that may answer 202 and repeats its answer, expiry
from last activity, and a restart that reopens a finishing session; the
hash check; name refusals of section 13; quota; refusals by path (a lock,
the virus scanner, rights); a restore from the last backup with new
epochs; a rebuilt instance; shares arriving and leaving; files changed
behind Hearth's back with an unknown hash, and the hashing job.

The limits it announces are small on purpose (16 KiB a request, 1 to
8 KiB chunks), and the devices' settings match (`run::sim_config`), so
files of a few kilobytes take the paths a 10 GB file takes.

### The network (`link.rs`)

Per device, at numbered requests: reset before Hearth acts, stalled past
the timeout, the answer lost after Hearth acted, 429, 500 after acting,
503 `unavailable` and 503 `draining` before acting, the request reaching
Hearth twice, a download or an upload altered in flight, the process
killed at the request (half the time after Hearth acted). Standing:
offline; every request refused as signed out, revoked, a refused client,
a disabled account or an unsupported API version. A numbered fault that
cannot take effect at its request (the link is offline, another fault
took it) moves to the next request: none is lost without happening. The link also checks the instance id of every
answer against the last hello, as the HTTP client must.

### Time (`clock.rs`)

One world time that moves only when the runner moves it (a millisecond
per engine step, on to a near retry timer when an engine waits for one,
and by `admin wait <seconds>` for what waits for days: the holding time,
an upload session's life, a page value's age, the hourly and six-hourly
timers); per device a skew (hours or years, either way) and a time zone.
People's saves sometimes carry modification times in the future, at
zero, or equal to the previous one; `touch` sets them on purpose.

### The state database (`store.rs`)

The core's `MemStore` behind a kill switch: once the process died in a
step, no further batch of that step commits. A power cut inside a commit
is the core's `fail_writes_after`.

## Not simulated, or not yet

- Overlapping mounts (two mounts on one storage) and mounts nested below
  a folder of home: every share is a top-level folder on its own storage.
  So R30 (the owner renames a shared folder's top) has no scenario yet.
- External and remote storage (`prompt: ask`, `cross_storage`), a mount
  whose root is a file, end-to-end encrypted folders, Photos' resumable
  door.
- A storage that is down (R31, `admin storage-down`), a change of kind
  and a removal behind Hearth's back (R37), `owner` and `ownerName`
  (R35): the engine's `MountInfo` and `Remote` have no place for the
  first and last yet; the second waits for its turn.
- Renames into and out of ignored names by the generator (R21): four
  named scenarios do it (`rulings/r21*`), the generator not yet.
- 9.5 `replace` (a move that takes an occupant's place): the engine's
  `MoveRequest` has no such field, so nothing can send it.
- A body cut in the middle of a read: through the engine's `Remote` a cut
  body is an error, which `fault drop` on a read already is; whether a
  half body can reach the engine is `crates/remote`'s to say.
- The `details` of section 14 that the engine's `Details` has no field
  for (`need`, `needed`, `free`, `expected`, `actual`, `limit`, `size`,
  `virus`, a 410's `epoch`), and 10.1's "keep the execute bit" on a
  session's replace (`UploadStart::exec` is a plain value).
- Quota counts the home storage only and counts its trash.
- Selective sync (the engine's `unselect`): no scenario word yet.
- Names that are not UTF-8: the scenario text cannot write them; the
  core's own tests and the corpus file cover them.
- Path length limits (260, 32,767), NTFS per-folder case sensitivity,
  ext4 casefold folders, 8.3 short names; a volume without the atomic
  exchange (FAT is refused as a sync root by default, plan 3.7, so the
  fallback rename has no run).
- Two saves within one world millisecond that keep size, modification
  time and change time alike (a person's save always carries the present
  time as change time).
- The real state database (`crates/store`): the core's in-memory store
  runs here, durable at each commit as the real one's settings promise.
- Parallel operations inside one engine (the engine runs one step at a
  time; parallel transfers are step 3).
- The wire: header names, JSON fields, etag quoting, 411, 428 for a
  missing condition. The engine talks to this Hearth through the typed
  `Remote` trait; the wire is `crates/remote`'s and the shared request
  scripts' (sync-api.md 17, 20.6), which are not written yet. Until they
  are, this server is checked by its table tests and by reading.
- Real file systems, real power loss, the three operating systems: layers
  5 and 6.

## The judges

Three, and a fourth voice for the run itself:

- `Engine`: the engine's own guarantee functions
  (`hearth_sync_core::guarantees`), fed with the simulated world. They
  compare the engine's account of itself, so they are a second opinion,
  never the only one. (`i10_problems_listed` reads the node's id out of
  another function's sentence: docs/sim-findings.md, O3.)
- `World`: the simulator's own judge (`judge.rs`), from the disk, Hearth
  and the requests. It reads the engine's observation only where the
  guarantee itself speaks of what the engine recorded, and no sentence
  anywhere.
- `Model`: the reference model's checkers (`model.rs`, feature `model`)
  on the trace of the run. A scenario with a word the model does not
  have is run without it; every set prints how many runs it judged.
- `Run`: the engine stopped with an error, or the scenario did not do
  what it says (a numbered fault that never happened, a pause nobody
  confirms, a scenario the model should read and cannot).

### Where each guarantee is checked

| | Engine's functions | World (`judge.rs`) | Model |
| --- | --- | --- | --- |
| I1 | | every step, the dying step and the first after a lost database included: a saved content that was on the device (at a real name, or held after having been at one) is still on it or on Hearth; a content a device's write removed from Hearth for good is still on that device unless its person removed it there; the disk's own contract | every step; "the last copy everywhere" |
| I2 | | every step: a content not recorded as synced stays at a real name, or waits under a temporary name (R24), never in `held/`; at every settled point it is at a real name again | every step |
| I3 | `i3_condition_seen` at every conditional write (R27: "not the guarantee") | every write Hearth carried out: what it removed from Hearth's current files is the device's synced content for that entry (R27), for every file of a deleted folder too | every write |
| I4 | every step: a file at a real name holds a content that was whole somewhere | (Hearth is atomic by construction) | every step |
| I5 | | every step: a file recorded as synced and unchanged since (id, size, both times) holds the recorded content | with I4 |
| I6 | every step: no delete in flight while the root is missing | every step: no delete sent while the root is missing, replaced or another volume's | while the root is missing |
| I7 | | the settle bound; four quiet steps after every settle; quiet after a network change at a settled point (R25); an error or pause in those steps | after each settled point |
| I8 | settle: the engine's three pictures | settle: every disk against Hearth's tree | settle |
| I9 | settle: the engine's own conflict rows | settle, on Hearth's tree: no copy of a copy, no losing version copied twice, no copy equal to its file | settle |
| I10 | settle: derived from its I8 | settle: every listing is checked against the world by kind, and only a true one excuses its path from I8 | settle and every step |
| I11 | store consistency after every crash and at settle | the dying step's I1, I2, I3, I5, I6 | no completed transfer redone |
| I12 | | the step after a deleted database is judged with nothing recorded as synced | no transfer of content both sides hold |
| I13 | | tests/determinism.rs, `hearth-sim determinism` | `check_i13` |
| pause | | a paused engine makes no request, changes nothing and stays paused (two steps after every pause); a mass-change pause names something over R1's thresholds | a device paused at a settled point |

### Every exception in front of a check

Each is at its check in `judge.rs` with its source. In short:

| Check | Exception | Allowed by |
| --- | --- | --- |
| I1, I2 | only contents a person made or Hearth held count; a file the engine made in its temp places and that never was at a real name is not the device's saved content | plan 2, "saved" |
| I1, I2 | a content another program replaced while the engine read the file | plan 7.3: the person's act |
| I1 | none for the holding area: an entry whose bytes are nowhere else is never emptied | R12, R20 |
| I1 (left Hearth for good) | the device's person removed or replaced that content there | plan 2: a person's own delete |
| I2 | the content waits under `.hearthsync/tmp/` or a `*.hearthtmp` name | R24 (a) to (c) |
| I2 | in `held/` after a crash and then a lost database, listed `recovered` | R24 (e), R17 |
| I2 at settle | the content is on Hearth, or the person removed it | the conflict copy synced and was then removed by a person |
| I3 | a write that leaves the content as it was | it removes nothing |
| I3 | a folder's move | R27: the server's `ifSeq` is the guard |
| I5 | the file changed since it was recorded (the change time shows it) | plan 7.3, "equal across a content change" |
| I7 | requests named `wait` | R25 |
| I7, settle | a timer more than ten minutes ahead is not waited for, unless the watcher missed a change (then the six-hourly scan is) | 3.10: the longest backoff is five minutes |
| I8 | a path a true listing covers, with what is below it | I10 |
| I8 | an item kept under its old name is compared under it | R10 |
| I8 | names the ignore rules match | R16 |
| I8, I10 | a listing of a kind that passes on its own excuses nothing | docs/model-needs.md, `transient` |
| settle | a paused device is not compared; the unanswered pause is the scenario's defect (`scenario[Run]`) | 3.11, R1: pausing is right |

Not judged by the world, and why: that an operation of the journal names
the temporary file of R24 (a), and that the engine's reason for a listing
is the right one of its kind (the observation carries neither: O1 and O2
in docs/sim-findings.md); R27's second rule (the model has the previous
snapshot's synced tree for it); "left untouched" of I10 item by item (I1
and I2 guard the bytes; the model checks the item).

A finding by the model that the others do not make, or the reverse, is
reported with the set (`JUDGES DISAGREE`).

## Scenarios

Plain text, the reference model's format (docs/model.md, "The scenario
format"), read and written here independently, plus the simulator's own
words, which the model does not know:

    "<device>" symlink <path> <target>
    "<device>" touch <path> zero|future|past
    admin unrefuse <path>
    admin new-instance
    admin quota <bytes>
    admin backend-change <path> <content>
    admin hash-all
    fault "<device>" power-cut <n>          at the n-th disk call
    fault "<device>" store-cut <n>          inside the n-th database write
    fault "<device>" kill-at-request <n>
    fault "<device>" throttle|server-error|unavailable|duplicate <n>
    fault "<device>" bitrot <n>             the n-th local read
    fault "<device>" in-use <path>
    fault "<device>" watcher-overflow|watcher-miss
    fault "<device>" network-change         the host says the network changed
    fault "<device>" signed-out|revoked|client-refused|account-disabled|api-unsupported
    fault "<device>" served                 Hearth serves the device again
    fault "<device>" draining <n>           503 draining at the n-th request
    fault "<device>" corrupt-upload <n>     the n-th upload altered in flight
    fault "<device>" change-during-read <path> <content>
    fault "<device>" volume-changed         until root-back
    web restore <path>                      from Hearth's trash
    admin new-instance empty
    admin restore-by-hand                   the backup without new epochs
    admin share-move <from> <to>
    admin share-perms <path> <bits>
    admin maintenance on|off
    admin wait <seconds>                    world time passes
    run <n>                                 exactly n engine steps here

`admin refuse <path> forbidden` takes the rights of the share holding the
path back to reading (rights are per mount, sync-api.md 5.2); in the home
mount it does nothing and says so in the log. The reader refuses any word,
device, refusal code or number it does not know.

Content tokens stand for bytes (`c0` is the empty file; about one token
in eight is larger than a one-request upload).

Where they come from:

- `crates/sim/scenarios/`: named scenarios. `nextcloud/` replicates the
  scenario classes of the Nextcloud desktop client's test suite (the
  ideas of its tests, named in each file's first line; no code), by
  class: engine, moves, conflicts, deletes, transfers, discovery,
  permissions, retry, journal, guards. `regressions/` holds that client's
  known failure classes (files deleted after a failed listing, zero-byte
  files, the invalid modification time breakage, sync loops, conflict
  copies of conflict copies) and the simulator's own former faults
  (`sim-*`). `rulings/` has the scenarios the rulings R20 to R41 ask of
  the simulator. `world/` has one scenario per part of the contract the
  simulated server and disk produce beyond those. `basic/` is the
  smallest smoke test.
- The nasty-names corpus (crates/core/corpus/nasty-names.txt, the one
  list every layer reads): every name made on Hearth and synced to every
  kind of volume, and every name made on each kind of volume and synced
  up (`generate::names_scenarios`).
- The simulator's generator (`generate.rs`): devices on random volumes,
  sometimes a share, people's changes on every side, names from the
  corpus, and the world-level faults.
- The reference model's generator (feature `model`): every other seed.

## Running

Every command goes through `ci/cargo.sh` (loadwait, 4 CPUs, core dumps
off). The feature `model` adds the second judge and the model's
scenarios.

    ci/cargo.sh test -p hearth-sync-sim --features model --release
    ci/cargo.sh run -p hearth-sync-sim --features model --release -- named --model --expect crates/sim/scenarios/known-failures.txt
    ci/cargo.sh run -p hearth-sync-sim --features model --release -- quick --model --shrink 0 --expect crates/sim/quick-expected.txt
    ci/cargo.sh run -p hearth-sync-sim --features model --release -- merge --model
    ci/cargo.sh run -p hearth-sync-sim --features model --release -- replay crates/sim/seeds/<file>.txt --model
    ci/cargo.sh run -p hearth-sync-sim --features model --release -- seeds 17 --model --from-model
    ci/cargo.sh run -p hearth-sync-sim --features model --release -- determinism --count 50 --model
    tools/mutants.py                         the mutation check

The sets and their budgets:

| Set | Where | Scenarios | Time on 4 cores |
| --- | --- | --- | --- |
| tests (`cargo test`) | every commit, Forgejo CI | the named corpus against its list, the archive, the judges' own tests, 12 seeds twice | minutes |
| quick | every commit, Forgejo CI, against its list | 200 seeds | minutes |
| merge | before a merge, by hand | 2,000 seeds | under an hour |
| nightly | GitHub, off until the quick set's list is empty | 100,000 seeds per job, seed range from the run number | hours |

Every set prints, beside its failures, how many runs the model judged
and had no words for, and how many numbered faults were armed and how
many happened.

## Expected failures: lists that only shrink

A run's result is its outcome: `pass`, or the kinds of its findings in
the order first found and the path of the first, for example
`I8[World]+I7[Model] @"Team/f"`. Three places pin outcomes:

- `crates/sim/scenarios/known-failures.txt`: named scenarios that fail
  for a written-up reason: `<name> <finding id> <outcome>`. The corpus
  test fails on a failure that is not listed, a listed scenario that
  fails with another outcome, one that passes, and a listed name that
  does not exist.
- `crates/sim/quick-expected.txt`: the same for the quick set's seeds
  (`seed-<n>`), checked by `quick --expect` in CI.
- `crates/sim/seeds/*.txt`: an archived seed says `# status: open` with
  its `# outcome:`, or `# status: fixed`; the archive test fails on any
  other result.

So a new failure cannot hide behind a known one, and a fixed fault takes
its line with it. `--write-expected FILE` writes the list a run would
expect, keeping the finding ids of the list given with `--expect`; a
line with `?` has no write-up yet and must get one in
docs/sim-findings.md before it is committed.

## When something fails

The output names the seed, the outcome and the first finding. The failing
scenario is shrunk (runs of ops removed, devices and mounts dropped,
names made plain, fault positions moved first) while its first finding
keeps its guarantee and judge, replayed twice to prove the replay is
exact, and with `--archive DIR` saved there with the commit, its outcome
and `# status: open`. `hearth-sim replay <file>` prints its whole log.
When the fault is fixed, the file's status becomes `fixed` and it is a
regression test for ever (tests/archive.rs).

## The mutation check

`tools/mutants.py` applies small deliberate defects to scratch copies of
the engine. It first runs every named scenario and `MUTANT_SEEDS` seeds
on the unmutated tree and keeps each outcome as the baseline; a mutant is
caught only by a scenario whose outcome differs from the baseline's. The
results of the last run are in docs/sim-findings.md.

## Adding a fault

1. Give it a word in `scenario.rs` (`Fault`, the parser, `op_text`; the
   round-trip test covers the text).
2. Make it happen where it happens: a numbered call in `disk.rs`, a
   numbered request in `link.rs`, or a change of Hearth in `hearth/`.
3. Arm it in `run.rs` (`World::fault`). If it happens once at a numbered
   point, give it a word in `Fault::once` and report it in `take_fired`:
   it is then never cleared and must happen. If it is a standing
   condition, lift it in `settle`.
4. Have the generator use it (`generate.rs`), and add a named scenario
   that provokes it on purpose.
5. If the reference model has an equivalent, translate it in
   `model.rs` (`model_fault`); if not, name it in `no_words`.
6. Write it into this document.
