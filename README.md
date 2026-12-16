# Hearth sync

The sync engine for Hearth: one core, written in Rust, that keeps a folder
on a device and a person's files on a Hearth server the same. It is meant
for the desktop client (Windows, macOS, Linux), a command-line client for
servers, and the phone app with its file providers.

Status: early. The engine, its state database, the reference model with
its checkers, a simulator and a first client for Linux exist. It is under
test and is not ready for files that matter: it has synced generated
files only (at most 50 GiB in 200,000 files between two machines), and
must not be given anything without a backup until the checks of the plan
are passed.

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
| crates/ffi, crates/desktop | Bindings for the phone app and the desktop service (placeholders so far). |

The core reaches disk, network, time and randomness only through
interfaces. Real clients plug in the real thing; the tests plug in a
simulation that replays exactly from one seed number, with crashes and
network faults at any point. The protocol between the engine and the
server is one written contract, kept with the server; `CONTRACT` names
the version this code implements.

## Using it

Linux only so far:

    hearth-sync connect https://hearth.example ~/Hearth --token-store file
    hearth-sync run

`connect` opens a page of your Hearth in the browser, where you sign in
and press Allow. crates/cli/README.md has every command, the service
file and the trace.

## Building

    cargo build --workspace
    cargo test --workspace

ci/README.md has the pinned toolchain container, the simulator's quick
run and the settings of the random tests.

## Documentation

- docs/handoff-2026-12-17.md: where the engine stands and what is open,
  for whoever takes it over; docs/progress.md has every step since.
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
