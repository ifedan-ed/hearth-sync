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
3. After every engine step the guarantees that must always hold are
   judged (I1 to I6, I3 at every write, I11 after every crash).
4. At `settle` (and at the end of every scenario) faults stop, roots come
   back, every device comes online, and the host fixes what a host fixes
   (`resume` after the disk came back or space was freed). The engines
   then run until each is quiet: idle, and Hearth's wait has nothing new.
   Then I7 to I10 are judged, the world itself is compared (every disk
   against Hearth), and quiet is checked: four more steps of each engine
   may make no request but the wait and change nothing on disk.
5. Hearth takes a backup at every settle (what `admin restore` restores).

A run stops at its first finding: that is what is shrunk, archived and
replayed.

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
- Durability as a journalling file system gives it: changes are logged
  until a flush; `sync_file` commits every change of names so far and
  that file's bytes, `sync_dir` the names. A power cut keeps a random
  prefix of the unflushed name changes and, per file, a random prefix of
  its unflushed writes, the last one possibly torn. A killed process (not
  a power cut) keeps everything.
- Faults at numbered calls: the process dies; the power is cut; the disk
  is full from a write on; permission denied below a path; a file in use
  by another program; a read returning other bytes than were written; the
  root missing; the root replaced by an empty folder without the marker.
- The disk's own contract: the engine may remove only its temp files and
  holding-area entries; any other removal is recorded as a breach of I1.
- People's changes (`person_*`) are durable at once and are not the
  engine's calls.

### Hearth (`hearth/`)

Built from docs/sync-api.md alone (version 1, with the changelog entry
2026-11-24 (b)), section by section: discovery, mounts and their tag, the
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

Per device, at numbered requests: offline, reset before Hearth acts,
stalled past the timeout, the answer lost after Hearth acted, 429, 500
after acting, 503 before acting, the request reaching Hearth twice, a
download altered in flight, the process killed at the request (half the
time after Hearth acted). The link also checks the instance id of every
answer against the last hello, as the HTTP client must.

### Time (`clock.rs`)

One world time that moves only when the runner moves it (a millisecond
per engine step, and on to a near retry timer when an engine waits for
one); per device a skew (hours or years, either way) and a time zone.
People's saves sometimes carry modification times in the future, at
zero, or equal to the previous one; `touch` sets them on purpose.

### The state database (`store.rs`)

The core's `MemStore` behind a kill switch: once the process died in a
step, no further batch of that step commits. A power cut inside a commit
is the core's `fail_writes_after`.

## Not simulated, or not yet

- Overlapping mounts (two mounts on one storage) and mounts nested below
  a folder of home: every share is a top-level folder on its own storage.
- External and remote storage (`prompt: ask`, `cross_storage`), end-to-end
  encrypted folders, Photos' resumable door.
- Selective sync (the engine's `unselect`): no scenario word yet.
- Names that are not UTF-8: the scenario text cannot write them; the
  core's own tests and the corpus file cover them.
- Path length limits (260, 32,767), NTFS per-folder case sensitivity,
  ext4 casefold folders, 8.3 short names.
- Parallel operations inside one engine (the engine runs one step at a
  time; parallel transfers are step 3).
- The shared request scripts that keep this Hearth equal to the Go server
  (sync-api.md 17, 20.6): not written yet. Until they are, this server is
  checked only by its own tests and by reading.
- Real file systems, real power loss, the three operating systems: layers
  5 and 6.

## The judges

- The engine's own guarantee functions (`hearth_sync_core::guarantees`),
  fed with the simulated world: I1 (with every content a person made or
  Hearth held as "saved"), I2, I3 (on every write, with what the link saw
  the engine told), I4, I5, I6 after every step; I8, I9, I10 and I11 at
  every settle; I11 after every crash.
- The world checks (`judge.rs`, `run.rs`): every settled device's disk,
  as a person lists it, equals Hearth's tree, names compared in NFC as the
  volume compares them, except what the device lists and what its ignore
  rules leave out; the settle bound and quiet (I7); the disk's own
  contract (I1).
- The reference model's checkers (`model.rs`, feature `model`): the run's
  events become the model's trace as docs/model-needs.md asks (device
  trees from the simulated disk, never from the engine's picture), and
  `check::check_trace` judges it. Scenarios that use a fault the model
  has no words for are translated where an equivalent exists (a power cut
  is a crash to it, a 500 after acting a lost answer); where none exists
  (a rebuilt instance, quota, a backend change, `touch`, a symbolic link)
  the model does not judge that run.

A finding by one judge that the other does not make is itself reported
(`JUDGES DISAGREE`): one of the two is wrong, and docs/sim-findings.md
records which.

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
    run <n>                                 exactly n engine steps here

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
  copies of conflict copies). `basic/` is the smallest smoke test.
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
    ci/cargo.sh run -p hearth-sync-sim --features model --release -- quick --model
    ci/cargo.sh run -p hearth-sync-sim --features model --release -- merge --model
    ci/cargo.sh run -p hearth-sync-sim --features model --release -- nightly --model --first 1000000 --count 100000 --archive crates/sim/seeds --commit $(git rev-parse --short HEAD)
    ci/cargo.sh run -p hearth-sync-sim --features model --release -- replay crates/sim/seeds/i8-seed42.txt
    ci/cargo.sh run -p hearth-sync-sim --features model --release -- determinism --count 50
    tools/mutants.py                         the mutation check

The sets and their budgets:

| Set | Where | Scenarios | Time on 4 cores |
| --- | --- | --- | --- |
| tests (`cargo test`) | every commit, Forgejo CI | named corpus + 12 seeds twice + archive | minutes |
| quick | every commit, Forgejo CI | 200 seeds | minutes |
| merge | before a merge, by hand | 2,000 seeds | under an hour |
| nightly | GitHub, nightly | 100,000 seeds per job, seed range from the run number | hours |

The nightly seed range is printed in the output and recorded with any
failure, so a night's coverage can be stated exactly.

## When something fails

The output names the seed, the guarantee, the judge and the first line
of what was found. The failing scenario is shrunk (runs of ops removed,
devices and mounts dropped, names made plain, fault positions moved
first) while it fails the same guarantee, replayed twice to prove the
replay is exact, and saved in `crates/sim/seeds/` with the commit it
failed on and `# status: open`. `hearth-sim replay <file>` prints its whole
log. When the fault is fixed, the file's status becomes `fixed` and it is
a regression test for ever (tests/archive.rs). A named scenario that
fails for a known, reported reason is listed in
`scenarios/known-failures.txt` with its finding.

## Adding a fault

1. Give it a word in `scenario.rs` (`Fault`, the parser, `op_text`; the
   round-trip test covers the text).
2. Make it happen where it happens: a numbered call in `disk.rs`, a
   numbered request in `link.rs`, or a change of Hearth in `hearth/`.
3. Arm it in `run.rs` (`World::fault`) and clear it in `settle`.
4. Have the generator use it (`generate.rs`), and add a named scenario
   that provokes it on purpose.
5. If the reference model has an equivalent, translate it in
   `model.rs` (`model_fault`); if not, say so there.
6. Write it into this document.
