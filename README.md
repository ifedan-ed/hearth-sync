# Hearth sync

The sync engine for Hearth: one core, written in Rust, that keeps a folder
on a device and a person's files on a Hearth server the same. It is meant
for the desktop client (Windows, macOS, Linux), a command-line client for
servers, and the phone app with its file providers.

Status: early. The core (the engine's state machine, planner and
executor), its state database and the reference model with its checkers
exist. The core is tested against a fake disk and a fake Hearth; the
simulator that runs it against the model is being built. There is no real
file system or HTTP code yet, so it does not sync real folders yet.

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
- Planned: send only the changed parts of large files, cut by content
  into chunks of about 2 MiB, in both directions (the contract's section
  21). The chunker and the manifest exist (`crates/chunk`); the transfers
  that use them are not built yet.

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
  keep what they replace, conflict copies, and a holding area for
  everything sync removes. Guards for a missing root, mass deletions, a
  changed or restored server. Every outside thing (disk, Hearth, clock,
  randomness, scheduling) is an interface, so a run replays from a seed.
  It follows the rulings of the plan's section 3.17: moves the rights
  refuse are undone, a name the device cannot hold leaves only the name
  behind, unknown hashes are not differences, ignored items are counted
  rather than listed, and a replaced root or a returning share is synced
  again by content.
- `crates/chunk`: the chunker `cdc1` of the contract's section 21.3 (a
  gear hash with normalised chunking, 512 KiB to 8 MiB, about 2.4 MiB on
  average), streaming over any reader in one pass with the SHA-256 of
  every chunk and of the whole file, in bounded memory; and the manifest
  of 21.4, built from a file's chunks or checked from the wire against
  every rule and the server's limits. It reproduces every vector and all
  70 cross-check cases of the contract (copied into
  `crates/chunk/tests/data`). Not yet used by the engine.
- `crates/store`: the state database on SQLite (WAL, full fsync), with
  the same contract as the in-memory store the simulator uses.
- `crates/model`: the reference model and one checker per guarantee,
  with a seeded scenario generator, a plain-text scenario format and a
  shrinker (see Checking it). It depends on no other crate here.
- `crates/fs`, `crates/remote`, `crates/sim`, `crates/cli`, `crates/ffi`
  and `crates/desktop` are placeholders so far.
- `docs/model.md`: the model's rules, the checkers, the scenario format,
  the seed archive.
- `docs/model-needs.md`: what a runner must observe for the checkers.
- `docs/observation.md`: what checkers and the simulator can observe.
- `docs/core-design.md`: how the core is arranged and why.
- `docs/performance.md`: measured figures against the budgets.
- `docs/contract-questions.md`: open questions about the sync API.
- `docs/decisions.md` and `docs/progress.md`: choices made and why; what
  was done last and what is next.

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

The chunker's speed, against the plan's budget (docs/performance.md):

    ci/cargo.sh run -p hearth-sync-chunk --release --example throughput

For `PROPTEST_CASES`, the CI on every push uses 2,048 and the nightly
run 200,000; a failing case prints its seed and shrunk input, and is kept
as a named regression test (crates/core/src/tests/props.rs).

    PROPTEST_CASES=20000 ci/cargo.sh test -p hearth-sync-core --lib -- props

## Licence

AGPL-3.0-or-later. See `LICENSE`.
