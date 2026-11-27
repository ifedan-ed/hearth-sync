# Hearth sync

The sync engine for Hearth: one core, written in Rust, that keeps a folder
on a device and a person's files on a Hearth server the same. It is meant
for the desktop client (Windows, macOS, Linux), a command-line client for
servers, and the phone app with its file providers.

Status: early. The core (the engine's state machine, planner and
executor), its state database and the reference model with its checkers
exist, and a first client for Linux: the real file system, Hearth's API
over HTTP and the `hearth-sync` command. It is under test and is not
ready for files that matter: it has synced generated files only, and
must not be given anything without a backup until the checks of the
plan are passed.

## What it is built to do

- Sync both ways between a local folder and Hearth, continuously.
- Know files by identity, not by path, so a rename or a move is one cheap
  operation on any size of folder.
- Never remove or overwrite anything without the replaced bytes existing
  somewhere else first: on the server (trash, versions) or in a holding
  area on the device.
- Keep both versions when two devices change the same file, the second
  as a clearly named conflict copy.
- Verify every transfer by SHA-256 from end to end.
- Survive a crash or a power cut at any moment and carry on where it was.
- Decide nothing by a file's time: a device with a wrong clock still syncs
  correctly.
- Work with large trees (a million files) within stated limits of memory
  and time.
- Planned, not built: send only the changed parts of large files, cut by
  content into chunks of about 2 MiB, in both directions (the contract's
  section 21; a crate of its own, `crates/chunk`).

## How it is put together

A Cargo workspace, one job per crate:

| Crate | What it owns |
| --- | --- |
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
  keep what they replace, conflict copies, and a holding area for
  everything sync removes. Guards for a missing root, mass deletions, a
  changed or restored server. Every outside thing (disk, Hearth, clock,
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
- `crates/store`: the state database on SQLite (WAL, full fsync), with
  the same contract as the in-memory store the simulator uses, and
  forward-only migrations (schema version 2).
- `crates/model`: the reference model and one checker per guarantee,
  with a seeded scenario generator, a plain-text scenario format and a
  shrinker (see Checking it). It depends on no other crate here.
- `crates/fs`: the real file system on Linux. Every path is resolved
  beneath the sync root without following a link or crossing a mount;
  the root folder is held open, so a folder removed and made again is
  never taken for it; files are put in place by one atomic rename that
  never replaces unseen; the volume is probed for what it does with
  names; inotify gives hints of what changed, and says when it cannot.
- `crates/remote`: Hearth's sync API over HTTP: every request of the
  contract with its condition, answers checked before they are passed
  on (a missing key is never read as null), the device's sign-in in the
  browser or by a typed code, and its token with rotation.
- `crates/cli`: `hearth-sync`, the client for servers (see Using it).
- `crates/sim`, `crates/ffi` and `crates/desktop` are placeholders so
  far.
- `docs/client.md`: how the three fit together and what each keeps.
- `tools/e2e`: runs of the built program against a real Hearth with two
  devices, with kills, cut connections, a full disk and wrong clocks,
  each device held to the exact tree the script's own writes must give.
- `docs/model.md`: the model's rules, the scenario format, open findings.
- `docs/model-needs.md`: what a runner must observe for the checkers.
- `docs/observation.md`: what checkers and the simulator can observe.
- `docs/core-design.md`: how the core is arranged and why; what a host
  must do (the step loop, events, waits, and the duties of the disk and
  server interfaces); what the engine does about each ruling.
- `docs/performance.md`: measured figures against the budgets.
- `docs/contract-questions.md`: open questions about the sync API.
- `docs/decisions.md` and `docs/progress.md`: choices made and why; what
  was done last and what is next.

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
| `approve` | Lets a large removal or overwrite that waits for you go on |
| `confirm-instance` | Says a changed server is the right one |
| `confirm-root` | Says the folder now at the synced folder's place is to be synced instead of the one that was set up |
| `stop` | Ends the running client |
| `disconnect [--forget]` | Removes the device from Hearth and forgets it here; the folder stays |

The token is kept in a file only you can read, in the client's own
folder, which must be yours alone (mode 0700). Symbolic links and
special files are not synced and are listed by `status`. If the synced
folder goes away (a disk not plugged in), nothing is deleted anywhere:
the client waits and looks for it again every minute. Stop the client
before unmounting the disk the folder is on. See `docs/client.md`.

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
  systems, nasty names, concurrent edits, crashes, network faults, clock
  skew, server restores. A failing run shrinks to a short plain-text
  script that is kept and replayed for ever.
- Deliberately broken variants prove that each checker catches what it
  is meant to.

See `docs/model.md`.

## Building

    cargo build --workspace
    cargo test --workspace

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

For `PROPTEST_CASES`, the CI on every push uses 2,048 and the nightly
run 200,000; a failing case prints its seed and shrunk input, and is kept
as a named regression test (crates/core/src/tests/props.rs).

    PROPTEST_CASES=20000 ci/cargo.sh test -p hearth-sync-core --lib -- props

## Licence

AGPL-3.0-or-later. See `LICENSE`.
