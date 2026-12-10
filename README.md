# Hearth sync

The sync engine for Hearth: one core, written in Rust, that keeps a folder
on a device and a person's files on a Hearth server the same. It is meant
for the desktop client (Windows, macOS, Linux), a command-line client for
servers, and the phone app with its file providers.

Status: early. The core (the engine's state machine, planner and
executor), its state database and the reference model with its checkers
exist, with a simulator that runs the whole engine against a simulated
disk, network and Hearth, and a first client for Linux: the real file
system, Hearth's API over HTTP and the `hearth-sync` command. It is
under test and is not ready for files that matter: it has synced
generated files only (at most 50 GiB in 200,000 files between two
machines), and must not be given anything without a backup
until the checks of the plan are passed.

## What it is built to do

- Sync both ways between a local folder and Hearth, continuously.
- Know files by identity, not by path, so a rename or a move is one cheap
  operation on any size of folder.
- Take the server's state for every change made there: the server is the
  source of truth, on outside storage (external or remote) as everywhere
  else. Content the server never received is never
  removed or overwritten: it is kept as a conflict copy or put back. The
  device keeps no copies of its own.
- Keep both versions when two devices change the same file, the second
  as a clearly named conflict copy.
- Verify every transfer by SHA-256 from end to end.
- Survive a crash or a power cut at any moment and carry on where it was.
- Decide nothing by a file's time: a device with a wrong clock still syncs
  correctly.
- Work with large trees (a million files) within stated limits of memory
  and time.
- Send only the changed parts of large files, cut by content into
  chunks of about 2 MiB, in both directions (the contract's section 21),
  when the server offers it; transfers cut by a stop or a lost line
  resume where they were.

## How it is put together

A Cargo workspace, one job per crate:

| Crate | What it owns |
| --- | --- |
| `crates/chunk` | Block transfer's chunker `cdc1` and its manifest: where a file is cut, each chunk's SHA-256, and the manifest's rules. A pure function of bytes. |
| `crates/core` | The three trees (remote, local, last synced), the planner, the executor. No I/O of its own. |
| `crates/store` | The state database (SQLite). |
| `crates/fs` | The real file system on each operating system: scanning, watching, atomic replace, names. |
| `crates/remote` | The server's sync API over HTTP. |
| `crates/model` | A small reference model of what sync should do, and the checkers for the engine's guarantees. |
| `crates/sim` | A simulated disk, server, clock and network, driven by one seed, with faults. |
| `crates/cli` | `hearth-sync`, the headless client. |
| `crates/ffi` | Bindings for the phone app. |
| `crates/desktop` | The desktop background service and tray. |

The core reaches disk, network, time and randomness only through
interfaces. Real clients plug in the real thing; the tests plug in a
simulation that replays exactly from one seed number, with crashes and
network faults at any point.

The protocol between the engine and the server is one written contract,
kept with the server. `CONTRACT` names the version this code implements.

## What exists

- `crates/core`: the engine. Three pictures of every item (Hearth's, the
  disk's, and the last agreed base); the decision table of every pair of
  local and remote change as data; a planner that checks names, rights,
  free places and cycles before any step; an executor with resumable
  downloads and upload sessions, SHA-256 checks end to end, swaps that
  examine what they replace, removals that examine what they take,
  conflict copies. Guards for a missing root, a changed or restored
  server, and one question before more than a hundred files are removed
  (go on, or keep the files). Every outside thing (disk, Hearth, clock,
  randomness, scheduling) is an interface, so a run replays from a seed.
  It follows the rulings of the plan's section 3.17: moves the rights
  refuse are undone, a name the device cannot hold leaves only the name
  behind, unknown hashes are not differences, ignored items are counted
  rather than listed and left out of both sides before anything is
  compared, and a replaced root or a returning share is synced again by
  content. After a restored server (a new epoch, or an answer that
  cannot be true) a mount is synced again without anything the engine
  held of it, keeping both contents wherever they differ; a "not found"
  never deletes anything; a folder is never deleted on the server over
  files the device does not sync; an upload that is given up is aborted
  on the server before anything else is tried for that file; a storage
  that is down holds back its own mount only.
- `crates/chunk`: the chunker `cdc1` of the contract's section 21.3 (a
  gear hash with normalised chunking, 512 KiB to 8 MiB, about 2.4 MiB on
  average), streaming over any reader in one pass with the SHA-256 of
  every chunk and of the whole file, in bounded memory; and the manifest
  of 21.4, built from a file's chunks or checked from the wire against
  every rule and the server's limits. It reproduces every vector and all
  70 cross-check cases of the contract (copied into
  `crates/chunk/tests/data`). The engine cuts uploads and checks
  downloads with it (`crates/core/src/engine/exec/blocks.rs`).
- `crates/store`: the state database on SQLite (WAL, full fsync), with
  the same contract as the in-memory store the simulator uses, and
  forward-only migrations (schema version 19).
- `crates/model`: the reference model and one checker per guarantee,
  with a seeded scenario generator, a plain-text scenario format and a
  shrinker (see Checking it). It depends on no other crate here.
- `crates/fs`: the real file system. On Linux (`linux`): every path is
  resolved beneath the sync root without following a link or crossing a
  mount; the root folder is held open, so a folder removed and made
  again is never taken for it; files are put in place by one atomic
  rename that never replaces unseen; inotify gives hints of what
  changed, and says when it cannot. On Linux, macOS and Windows: the
  reading of one item's kind, file number, birth time, size and times
  (`identity`), and the set-up probe of the sync root's volume
  (`probe::probe(root)`), whose facts a host hands to the engine
  (`Config::volume`) and from which the engine's rules for names are
  built; with tests that hold a real disk on each system to what the
  engine assumes of it and to the facts the probe is expected to measure
  there (a second time, on Linux, on a volume without birth times and on
  a full volume: set `HEARTH_FS_NOBIRTH_DIR` and `HEARTH_FS_FULL_DIR` to
  folders on such volumes and run `cargo test -p hearth-sync-fs --tests
  -- --ignored`).
- `crates/remote`: Hearth's sync API over HTTP: every request of the
  contract with its condition, answers checked before they are passed
  on (a missing key is never read as null), the device's sign-in in the
  browser or by a typed code, and its token with rotation.
- `crates/cli`: `hearth-sync`, the client for servers (see Using it).
- `crates/ffi` and `crates/desktop` are placeholders so far.
- `docs/client.md`: how the three fit together and what each keeps.
- `tools/e2e`: runs of the built program against a real Hearth with two
  devices, with kills, cut connections, a full disk and wrong clocks,
  each device held to the exact tree the script's own writes must give.
- `docs/model.md`: the model's rules, the checkers, the scenario format,
  the seed archive, open findings.
- `docs/model-needs.md`: what a runner must observe for the checkers.
- `crates/sim`: the whole engine run against a simulated disk (each
  operating system's name rules, file ids, what a power cut keeps and
  loses, the computer's own trash and a switch for a volume or a folder
  without one, folders that may be read and not written), a simulated
  Hearth built from the sync API's text (shares in its primary store, and
  external and remote storage outside it, whose far side Hearth sees only
  when it scans, and a mount's place a name no other entry may take), a network
  that drops, stalls, loses and repeats requests, and clocks that move
  only when told; several devices and a web user changing things at any
  moment, random runs among them with outside storage and folders that
  may be read and not written; crashes, power cuts and database failures at numbered points,
  a power cut right after a request among them;
  a person's change landing between the engine's plan of an operation
  and the step that carries it out (a race), at every step of a
  transfer.
  Every step is judged, the step a process dies in included, by a judge
  of the simulator's own that reads the disk, Hearth and the requests,
  by the engine's guarantee functions, and by the reference model. The
  durability boundary (every call to the outside made with what its
  recovery depends on durable) is judged at every call by the
  simulator's own judge, from its record of every batch not yet durable,
  beside the engine's test-kit witness; where the two differ, the run
  says so. A
  failure prints its seed, shrinks to a short scenario, is saved in
  `crates/sim/seeds/` and replays exactly (`hearth-sim replay <file>`
  takes a saved seed, a named scenario's file, or a generated scenario's
  name; `hearth-sim series A then B` runs several commands in one
  build, and the mutation check can be shared out over machines, see
  docs/sim.md). Named scenarios replicate the
  Nextcloud desktop client's test classes and known failures and state
  the outcomes the plan's rulings ask for; the nasty-names corpus runs
  on every kind of volume. Scenarios and seeds that fail for a known
  reason are listed with exactly how they fail, and the build fails on
  any other result, a pass included. `docs/sim.md` says what is and is
  not simulated.
- `docs/observation.md`: what checkers and the simulator can observe.
- `docs/core-design.md`: how the core is arranged and why; what a host
  must do (the step loop, events, waits, and the duties of the disk and
  server interfaces); what the engine does about each ruling.
- `docs/performance.md`: measured figures against the budgets.
- `docs/contract-questions.md`: open questions about the sync API.
- `docs/decisions.md` and `docs/progress.md`: choices made and why; what
  was done last and what is next.
- `docs/sim.md`, `docs/sim-findings.md`: the simulator, and what it found.

## Using it

Linux only so far. The folder to sync must exist; the client keeps its
own files (settings, the device's token, its state) in
`~/.local/share/hearth-sync`, or in the folder `--home` names.

    hearth-sync connect https://hearth.example ~/Hearth --token-store file
    hearth-sync run

`connect` opens a page of your Hearth in this machine's browser, where
you sign in and press Allow; on a machine without a browser, `connect
--code` prints the page's address and a short code to type there
instead. The client never sees your password. `run` syncs until stopped.

| Command | What it does |
| --- | --- |
| `connect SERVER FOLDER --token-store file` | Connects this device (`--name` for its name, `--code` to approve with a typed code, `--exclude PATH` for folders not to sync) |
| `run` | Syncs in the foreground until Ctrl-C or `stop` (a second Ctrl-C ends it at once) |
| `status [--json]` | What it is doing; what is not synced and why; conflict copies |
| `folders`, `folders exclude PATH`, `folders include PATH` | Chooses what is synced; a folder that is only on this device stays where it is |
| `pause`, `resume` | Stops and starts syncing; kept across restarts |
| `approve` | Lets a large removal that waits for you go on; the rest of that run's removals are carried by the same answer |
| `keep` | Keeps the files a large removal that waits for you would take: they are put back |
| `confirm-instance` | Says a changed server is the right one |
| `confirm-root` | Says the folder now at the synced folder's place is to be synced instead of the one that was set up |
| `stop` | Ends the running client |
| `limits [--upload KIB\|off] [--download KIB\|off]` | Shows or sets the bandwidth limits |
| `transfers [N]` | Shows or sets how many transfers run at once (1 to 16; 4 unless set) |
| `disconnect [--forget]` | Removes the device from Hearth and forgets it here; the folder stays |

The token is kept in a file only you can read, in the client's own
folder, which must be yours alone (mode 0700). Symbolic links and
special files are not synced and are listed by `status`. If the synced
folder goes away (a disk not plugged in), nothing is deleted anywhere:
the client waits and looks for it again every minute. The folder's
volume is measured at every start (how it treats case, Unicode forms and
long names); if the folder turns up on another kind of volume, the
client stops and says what changed. Stop the client
before unmounting the disk the folder is on. See `docs/client.md`.

`hearth-sync limits --upload 2048 --download off` sets the bandwidth
limits in KiB a second (`off`: none; without arguments it shows them);
they are kept across restarts. While a limit is set, the transfers in
that direction go one at a time, so the limit is kept exactly.

Files move several at a time. Small files (under 1 MiB) travel in
batches, many in one request, where the server offers them; larger
files and the chunks of large ones go up to four requests at once.
`hearth-sync transfers 8` sets that number (1 sends one request after
another); it is kept across restarts and used from the client's next
start. Each file is still checked by its SHA-256 and recorded on its
own answer, and after a stop each file resumes on its own: none is sent
twice because it shared a request with others.

To run it as a service of your user, install
`crates/cli/systemd/hearth-sync.service` as the file says: it starts at
login (or at boot with lingering), restarts after a failure, and its
words go to the journal (`journalctl --user -u hearth-sync`).

For finding the cause of a fault, `HEARTH_SYNC_TRACE=FILE hearth-sync
run` appends to FILE one line for every change the client makes to the
folder, every request to Hearth with its answer, and every hint of the
folder watcher. It holds names and the shapes of answers, never file
contents; it is off unless the variable is set.

## Checking it

The engine is tested against a reference model (`crates/model`): a short,
independent statement of what correct sync means, written from the plan
and the protocol alone.

- The three-way merge as a table, one test per cell.
- One checker per guarantee (nothing lost, nothing overwritten unseen,
  nothing half written, convergence, one conflict copy per losing
  version, and the rest), run after every step of every simulated run.
- Random scenarios from a seed: several devices on different file
  systems, nasty names, concurrent edits, swapped names, crashes,
  network faults, clock skew, server restores, changes made on the
  server's disk behind its back, computers without a trash. A failing
  run shrinks to a short plain-text script that is kept and replayed for
  ever. The run reports which cells of the decision table it reached.
- Nothing removed from a device is judged lost only where Hearth's
  current files, what Hearth's own writes kept of that entry (its
  versions and trash), the device under another name or the computer's
  own trash hold it: a device keeps no copies of its own.
- Deliberately broken variants prove that each checker catches what it
  is meant to.
- The expected outcome is worked out from what people and the server
  did, never from the engine's own record of what it synced.
- Every failure a random run found is kept as a named test with its
  shrunk script (`crates/model/tests/regressions.rs`).
- Scenarios name each mount's kind (`kind=`, from the server's mounts
  answer) and can make a file "in use" by another program, take the
  root away in the middle of a scan, or have a program write into a file
  just after the engine moved it to its temporary name; the nightly
  run plays a new span of 2,000 random scenarios each night with the
  decision table's coverage gate on (`MODEL_REQUIRE_CELLS=1`).
- The scenarios the plan's rulings name as their tests are played with
  the outcome each ruling states (`crates/model/tests/rulings.rs`).
- A mount is known by its identity (the server's id, storage and root),
  wherever the server places it: a shared folder that leaves and comes
  back under another name, or another one placed where a departed one
  was, is judged by which mount it is, and a person's own folder at an
  arriving mount's place is judged from the trees, listed or not. A
  device knows a mount's folder as that very folder, followed through
  its moves: a folder the person deletes and makes again at the mount's
  place is their own, and stays out of the mount.
- Scenarios can move a mount on the server (`admin mount-move`) and
  switch on an organisation's encryption policy (`admin e2ee-required
  on|off`): a plain folder made at the top of home is then refused,
  kept on the device and listed once, as the folder (nothing inside it
  is listed separately), tried again only when the policy changes or
  home is listed again, and synced once it is lifted.
- A folder whose move the computer refuses because a file in it is in
  use may wait, as the file does, or go along with the file where the
  system allows; either is accepted, a change to the file in use never.

See `docs/model.md`.

## Building

    cargo build --workspace
    cargo test --workspace
    cargo run -p hearth-sync-sim --features model --release -- quick --model --shrink 0 --expect crates/sim/quick-expected.txt

The compiler version is pinned in `rust-toolchain.toml`. `ci/cargo.sh`
runs any cargo command in a container with that compiler, with capped
CPUs and memory and core dumps off (`HS_CPUS`, default 4; `HS_MEM`, 8g;
`HS_JOBS`, 4; `HS_TARGET` names the build volume, one per checkout;
`NO_LOADWAIT=1` where no load guard is installed).
`tools/check-large-files.sh` refuses files over 5 MB; `git config
core.hooksPath tools/hooks` runs it before every commit.

The random tests take their size from the environment:

| Setting | Default | Meaning |
| --- | --- | --- |
| `PROPTEST_CASES` | 256 (proptest's own) | Cases per property in the core's property tests |
| `STORE_SEEDS` | 200 | Random batches compared between the SQLite store and the in-memory one |
| `MODEL_SEEDS` | 100 | Seeds the model's property run tries |
| `MODEL_FIRST_SEED` | 0 | The first of them, to spread long runs |
| `MODEL_REPORT_EVERY` | unset | `1`: shrink and print every failing seed, not only the first of each kind |
| `MODEL_REPLAY` | unset | A scenario file, or a folder of them, to replay and judge by hand (`--test replay`) |
| `MODEL_REPLAY_SEED` | unset | A seed whose scenario to replay instead |
| `MODEL_REPLAY_TRACE` | unset | `1`: print every step of the replay with what it changed |
| `MODEL_REQUIRE_CELLS` | unset | `1`: the property run fails unless its seeds reach every cell of the decision table (the coverage gate, for the nightly size) |
| `MODEL_DIGESTS` | unset | A file the property run writes per-seed digests of the scenario, the steps and the findings to; two runs in two processes must write the same bytes |
| `HEARTH_CIRCLE_CASES` | 2,000 | Cases of each search of circles of folder moves (crates/core/src/tests/circles_deep.rs, rc18_circles.rs and rc19_circles.rs, on Linux and Windows volumes); 150,000 is the full search |

The chunker's speed, against the plan's budget (docs/performance.md):

    ci/cargo.sh run -p hearth-sync-chunk --release --example throughput

For `PROPTEST_CASES`, the CI on every push uses 2,048 and the nightly
run 200,000; a failing case prints its seed and shrunk input, and is kept
as a named regression test (crates/core/src/tests/props.rs).

    PROPTEST_CASES=20000 ci/cargo.sh test -p hearth-sync-core --lib -- props

The searches of circles of folder moves run by name, each over all
threads of the machine:

    HEARTH_CIRCLE_CASES=150000 ci/cargo.sh test -p hearth-sync-core --release --lib -- circles_deep rc18_circles rc19_circles --include-ignored

## Licence

AGPL-3.0-or-later. See `LICENSE`.
