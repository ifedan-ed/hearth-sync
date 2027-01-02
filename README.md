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
[hearth-native](https://github.com/Hearthsuite/hearth-native), and the page for
the people who use them is
[Desktop sync](https://docs.hearthsuite.cloud/user/desktop-sync).

## State

The apps and the engine work on all three systems and are in testing.
Nothing is released yet. Do not give it files you have no backup of.

So far it has synced generated files only: at most 50 GiB in one run and
200,000 files in another. Before it is called ready for real files it has to
pass thirty nights of random tests in a row without a fault and a 14-day run,
both on all three systems, and an audit by somebody outside the project.

How it is tested:

- Unit tests and random tests on Linux, Windows and macOS, with the part
  that touches the disk run on real disks of each.
- A simulator that plays thousands of made-up stories with crashes, network
  faults and several devices. A second, much simpler program works out what
  should have happened, and the two are compared. The cases that still fail
  are written up in [docs/sim-findings.md](docs/sim-findings.md).
- The finished program against a real Hearth on all three systems: killed in
  the middle of transfers, lines cut, conflicts, large files, folders moved
  away.
- Long runs between two Linux machines.

What it cannot do yet is a short list in
[docs/client.md](docs/client.md#not-built-and-limits).

## What it is built to do

- Sync both ways between a local folder and Hearth, continuously.
- Recognise a file itself, not its path, so a rename or a move is one cheap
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
  by content) when the server offers it; transfers that were cut off resume.

## How it is put together

A Cargo workspace, one job per crate.

| Crate | What it owns |
| --- | --- |
| [crates/core](crates/core/README.md) | The engine: compares the folder, Hearth and the last synced state, and decides and does what is needed. |
| [crates/chunk](crates/chunk/README.md) | Cuts large files into pieces, so that only changed pieces travel. |
| [crates/store](crates/store/README.md) | The state database (SQLite). |
| [crates/fs](crates/fs/README.md) | The real file system on each operating system. |
| [crates/remote](crates/remote/README.md) | The server's sync API over HTTP. |
| [crates/model](crates/model/README.md) | What sync should do, stated a second time and much more simply, to check the engine against. |
| [crates/sim](crates/sim/README.md) | A simulated disk, server, clock and network with faults; one number replays a whole run. |
| [crates/cli](crates/cli/README.md) | `hearth-sync`, the command-line client the apps run. |
| crates/ffi, crates/desktop | Empty; the desktop apps do not use them. |

The core reaches disk, network, time and randomness only through
interfaces. The client plugs in the real thing; the tests plug in a
simulation. The protocol between the engine and the server is written down
once, with the server; `CONTRACT` names the version this code implements.

## Using the command line

The apps need none of this. With the client built (below) and a folder made for it:

    hearth-sync connect https://hearth.example ~/Hearth --token-store file
    hearth-sync run

`connect` opens a page of your Hearth in the browser, where you sign in
and press Allow. [crates/cli/README.md](crates/cli/README.md) has every
command, the service file for Linux, and where the folder may be on each
system.

## Building

    cargo build --workspace
    cargo test --workspace

[ci/README.md](ci/README.md) has the simulator's quick run and the settings
of the random tests.

## Documentation

For using it:

- [Desktop sync](https://docs.hearthsuite.cloud/user/desktop-sync): the apps.
- [crates/cli/README.md](crates/cli/README.md): the command line.
- [The documentation of the Hearth suite](https://docs.hearthsuite.cloud).

For working on it:

- [docs/client.md](docs/client.md): how the program reaches the disk and the
  server on each system, and what it cannot do yet.
- [docs/core-design.md](docs/core-design.md): how the engine is built.
- [docs/model.md](docs/model.md), [docs/model-needs.md](docs/model-needs.md),
  [docs/observation.md](docs/observation.md): the reference model and what it
  reads.
- [docs/sim.md](docs/sim.md), [docs/sim-findings.md](docs/sim-findings.md):
  the simulator, and what it found.
- [docs/performance.md](docs/performance.md): what was measured.
- [tools/e2e/README.md](tools/e2e/README.md): runs against a real Hearth.
- [docs/decisions.md](docs/decisions.md): choices made and why;
  [docs/progress.md](docs/progress.md): the work log, newest first.

## Licence

AGPL-3.0-or-later. See `LICENSE`.
