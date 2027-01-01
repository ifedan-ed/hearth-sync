# Hearth sync

The sync engine for Hearth: one core, written in Rust, that keeps a folder
on a device and a person's files on a Hearth server the same. It runs on
Linux, on Windows (NTFS drives) and on macOS 14 or later (APFS). This
repository has the engine and the command-line client, `hearth-sync`. The
desktop apps built on it, Hearth Desktop for the three systems, are in the
hearth-native repository.

## State

Nothing is released yet, and it is not ready for files that matter. It has
synced generated files only, at most 50 GiB and, in another run, 200,000
files. Do not give it anything you have no backup of until the gates in
section 8 of docs/sync.md, in the Hearth server's repository, are met. Among
them are thirty nights in a row without a fault on all three systems, a
14-day run on two machines, and an audit from outside.

How it is tested:

- Unit tests, random tests and lints on Linux, Windows and macOS, with the
  disk layer's tests on real volumes of each.
- A simulator that plays whole scenarios with crashes, network faults and
  several devices, judged by a reference model written apart from the
  engine. The seeds that still fail are listed in `crates/sim`, each with
  its reason in docs/sim-findings.md.
- The built client against a real Hearth on all three systems: kills, cut
  lines, conflicts, large files, folders moved away.
- Long runs between two Linux machines.

What comes next is the open findings and the gates. docs/progress.md has
the last step at its top.

## What it is built to do

- Sync both ways between a local folder and Hearth, continuously.
- Know files by identity, not by path, so a rename or a move is one cheap
  operation on any size of folder.
- Take the server's state for every change made there. Content the server
  never received is never removed or overwritten: it is kept as a
  conflict copy or put back. The device keeps no copies of its own.
- Keep both versions when two devices change the same file, the second as
  a clearly named conflict copy.
- Verify every transfer by SHA-256 from end to end.
- Survive a crash or a power cut at any moment and carry on where it was.
- Decide nothing by a file's time: a device with a wrong clock still syncs
  correctly.
- Work with large trees (a million files) within stated limits of memory
  and time.
- Send only the changed parts of large files (chunks of about 2 MiB, cut
  by content) when the server offers it; cut transfers resume.

## How it is put together

A Cargo workspace, one job per crate; each crate's README says what it
holds.

| Crate | What it owns |
| --- | --- |
| [crates/core](crates/core/README.md) | The three trees (remote, local, last synced), the planner, the executor. No I/O of its own. |
| [crates/chunk](crates/chunk/README.md) | The block-transfer chunker `cdc1` and its manifest. |
| [crates/store](crates/store/README.md) | The state database (SQLite). |
| [crates/fs](crates/fs/README.md) | The real file system on each operating system. |
| [crates/remote](crates/remote/README.md) | The server's sync API over HTTP. |
| [crates/model](crates/model/README.md) | A reference model of what sync should do, and the checkers for the engine's guarantees. |
| [crates/sim](crates/sim/README.md) | A simulated disk, server, clock and network, driven by one seed, with faults. |
| [crates/cli](crates/cli/README.md) | `hearth-sync`, the headless client. |
| crates/ffi, crates/desktop | Empty so far: bindings for phone apps, and a desktop service. The desktop apps in hearth-native do not use them. |

The core reaches disk, network, time and randomness only through
interfaces. Real clients plug in the real thing; the tests plug in a
simulation that replays exactly from one seed number, with crashes and
network faults at any point. The protocol between the engine and the
server is one written contract, kept with the server; `CONTRACT` names
the version this code implements.

## Using it

With the client built (below) and a folder made for it:

    hearth-sync connect https://hearth.example ~/Hearth --token-store file
    hearth-sync run

`connect` opens a page of your Hearth in the browser, where you sign in
and press Allow. crates/cli/README.md has every command, the service
file for Linux, the trace, and where the folder may be on each system.

## Building

    cargo build --workspace
    cargo test --workspace

ci/README.md has the pinned toolchain container, the simulator's quick
run and the settings of the random tests.

## Documentation

- docs/progress.md: what was done, newest first. docs/handoff-2026-12-17.md
  is the full account of the engine as it stood on that day.
- docs/client.md: how the client's parts fit together and what each keeps.
- docs/core-design.md: how the core is arranged and what a host must do.
- docs/model.md, docs/model-needs.md, docs/observation.md: the model, its
  checkers and what they observe.
- docs/sim.md, docs/sim-findings.md: the simulator, and what it found.
- docs/performance.md: measured figures against the budgets.
- docs/contract-questions.md: open questions about the sync API.
- docs/decisions.md: choices made and why.
- tools/e2e/README.md: runs of the built program against a real Hearth.
- The Hearth suite's documentation: https://docs.hearthsuite.cloud

## Licence

AGPL-3.0-or-later. See `LICENSE`.
