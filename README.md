# Hearth sync

**Your files on Hearth, in a folder on your computer. On Windows, on the Mac
and on Linux.**

Save a file and it is on your Hearth. Change it on Hearth and it is on your
computer. Move a whole folder and only the move is sent. Two people change
the same file, and both versions stay.

<table>
  <tr>
    <th>Windows</th>
    <th>Mac</th>
    <th>Linux</th>
  </tr>
  <tr>
    <td valign="top"><img src="docs/images/windows.png" alt="Hearth Desktop on Windows: up to date, with the last files synced" width="260"></td>
    <td valign="top"><img src="docs/images/mac.png" alt="Hearth Desktop on the Mac: up to date, with the last files synced" width="260"></td>
    <td valign="top"><img src="docs/images/linux.png" alt="Hearth Desktop on Linux: up to date, with the last files synced" width="260"></td>
  </tr>
</table>

## Hearth Desktop

The apps live in the tray or the menu bar and use each system's own look:

- sign in through your browser; the app never asks for your password;
- see what was just synced, pause and resume, choose folders, limit speed;
- settle conflicts with one press: keep both, or keep this copy;
- be asked before many files at once are removed from your Hearth;
- use several accounts, each with a folder of its own;
- sign out or remove the app, and your files stay where they are.

| System | Needs |
| --- | --- |
| Windows | Windows 10 (version 2004) or later, a drive formatted as NTFS |
| Mac | macOS 26; Apple silicon or Intel (not yet run on an Intel Mac) |
| Linux | Flatpak with Flathub |

This repository is the engine inside them, written in Rust, and the
command-line client `hearth-sync` for Linux, Windows and macOS 14 or later.
The apps themselves are in
[hearth-native](https://github.com/ifedan-ed/hearth-native), and the page for
the people who use them is
[Desktop sync](https://docs.hearthsuite.cloud/user/desktop-sync).

## State

The apps and the engine work on all three systems and are in testing.
Nothing is released yet, and it is not ready for files that matter. It has
synced generated files only, at most 50 GiB and, in another run, 200,000
files. Do not give it anything you have no backup of until the gates in
section 8 of docs/sync.md, in the Hearth server's repository, are met. Among
them are thirty nights in a row without a fault and a 14-day run, both on
all three systems, and an audit from outside.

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

## Using the command line

The apps need none of this. With the client built (below) and a folder made for it:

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
