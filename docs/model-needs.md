# What the model needs to observe

The reference model (crates/model) checks a run by reading a `Trace`
(crates/model/src/trace.rs): the scenario, the state before the first
step, and, after every step, a snapshot of everything observable. This
page says what a runner (the simulator in crates/sim, or anything else)
must put in it. It names only what can be seen from outside the engine's
decisions: trees, holding areas, listings, requests and their outcomes,
and two facts of the engine's state that the plan makes part of the
state database (its synced tree and its view of Hearth). It never asks
for a plan, a queue or a reason for a decision.

If the engine's own observation document (docs/observation.md, written
by the core) offers these under other names, the simulator maps them;
the model does not read the engine.

## One step

A step is one thing that happened, and the state right after it. The
runner records a step for:

- every act of a person (`Event::Person`), with `applied: false` when
  the act could not be done (its target was missing or its name taken
  at that moment, as `apply::apply_act` defines);
- every operator act (`Event::Admin`) and every fault set or happening
  (`Event::Fault`), and every confirmation of a pause (`Event::Confirm`).
  A runner gives an engine no event that is not a step of the scenario
  (sync.md 3.17, R25): a network change is `fault <device>
  network-change`, recorded like any other;
- every request an engine makes, with its outcome
  (`Event::Engine` / `EngineAction::Request`);
- every change an engine makes to its disk (`EngineAction::Disk`), at
  least one step per change that a reader of the disk could see: putting
  a download in place, holding a file, a rename, a folder made or
  removed. Several invisible system calls may share one step; two
  visible changes must not (I4 is checked between steps);
- a purge of the holding area (`EngineAction::Purge`);
- anything else an engine does that changes what a snapshot shows of
  it (`EngineAction::Note`): a commit that changes its synced tree or
  its listings shows at a step of that engine, never at somebody else's
  (I3 reads the synced tree before and after each engine step, R27);
- `Event::Settled` once the scenario's `settle` has been carried out:
  faults stopped, every device online, its root back, nothing left to
  do. A paused device must have been confirmed first (the scenario says
  so); a device paused at `Settled` is reported as a runner fault.

After `Settled`, the runner lets every engine run until it waits, and
records those steps too (I7 checks them against what R25 lets a settled
device send, below).

Three things of the rulings need no event of their own:

- A restore is `admin restore` whether the server notices it (a new
  epoch) or not (`ahead`, or an answer that cannot be true: R22 part 3,
  R29). To a judge it is one event: from that step every device is held
  to a resync without history.
- An act on the backend behind Hearth's back (R37: a file removed, a
  path that changes kind) is recorded as the web person's act (`delete`,
  `retype`). What tells it from a delete in the web app is the
  snapshot: nothing went to Hearth's trash or versions.
- A storage that is down (R31) changes nothing in a snapshot: the mount
  stays in `server.mounts`. The runner brings every storage back before
  `settle`, as it brings back networks and roots.

A runner is bounded by design. It has its own bound on how long the
engines may take to come to rest after an outside event (rounds, steps
or simulated time) and on the steps of a whole run. When a bound is
passed it records `Event::Stuck` with the reason as the last step and
stops: I7's checker reports it with the scenario. A run is never cut
silently and never left to fill the memory.

Trees are shared between snapshots (`trace::Shared`, an `Arc`). For
each tree of each snapshot the runner calls `trace::share(previous,
tree)`, which hands back the previous snapshot's tree when nothing
changed in it. A trace then costs memory for what changed, not a whole
world per step.

## The snapshot

| Field | What |
| --- | --- |
| `time` | Hearth's simulated clock, microseconds since 1970 UTC. |
| `server.tree` | The person's tree on Hearth: home with every present mount at its path, by path, names as stored (NFC). Files with content hash and mtime, folders. |
| `server.versions` | Every content hash Hearth keeps as an older version. |
| `server.trash` | Every content hash in Hearth's trash: what the trash truly holds at that moment, whatever a mount's `trash` flag says (a file removed behind Hearth's back is in no trash, R37). I1 is judged by this, never by the flag. |
| `server.mounts` | Present mounts by path (`""` is home): `trash`, `versions`, `perms`. |
| `devices[name].tree` | The synced folder as a person sees it, names exactly as on disk (never merged by NFC: two local spellings of one name are two entries, sync.md 3.17 R4), without `.hearthsync/` at the root and `*.hearthtmp` anywhere. Ignored names (3.14) are included: the checkers leave them out of every comparison (R16). Empty while the root is missing or replaced. |
| `devices[name].holding` | Every content hash under `.hearthsync/held/`: the holding area proper. |
| `devices[name].temporary` | Every content hash under a temporary name that an operation in the journal names: `.hearthsync/tmp/<op id>`, or `.<name>.<op id>.hearthtmp` beside a target (a download being written; a replaced file between steps 4 and 5 of 3.7). I1 counts both places as held (R17); I2 lets an unsynced file wait only here, never in `held/`, and not at `Settled` (R24). |
| `devices[name].listed` | What the device lists as not syncable: the item (`ListedAt::Device(path as on disk)` or `ListedAt::Hearth(Hearth's path)`) to its reason code (below). The side is always given: a device may hold another item at the very path of the Hearth item it lists. |
| `devices[name].synced` | The engine's synced tree (its base), by Hearth path. |
| `devices[name].remote_view` | The engine's remote tree: what Hearth last told it, by Hearth path. |
| `devices[name].root` | `Present`, `Missing` (gone), `Replaced` (a folder without the marker). |
| `devices[name].online` | Whether the device has network. |
| `devices[name].paused` | `None`, or why the engine waits for the person (`mass_change`, `root`, `instance`). |

## Requests

`RequestKind` names what the checkers need, not the wire format:

- `Wait`, `Changes`, `Tree`, `Mounts`, `Ack`, `TokenRotation`,
  `Other(text)` (hello, the device grant, the hash check, the parts of
  an upload session other than its finish). Once settled a device may
  send only `Wait`; `Ack`, at most once per mount; `TokenRotation`, at
  most once; and a write (`Upload` or `Write`) that retries an item it
  lists `refused:locked`, `refused:quota` or `refused:scan_unavailable`
  (R25: "a lock, quota or the scanner"). Everything else there is
  against I7, a recorded network change or not. A runner that wants a
  slow retry's session requests in the record puts them in as
  `EngineAction::Note`;
- `Download { path, hash }`: Hearth path and the content asked for;
- `Upload { path, hash }`: the content announced (a one-request create
  or replace, or a session's finish);
- `Write { op, path, condition, before }`: every write of sync-api 9.
  `path` is the entry's Hearth path when sent; `before` is what Hearth
  held there when the write arrived (a file's hash, `None` for a folder
  or nothing); `condition` is what the request carried, with a file
  condition given as the content hash of the version it names (etags
  map one to one to versions; the runner translates).

`Outcome`: `Done`, `Refused(status, code)`, `AnswerLost` (Hearth acted,
the answer never arrived), `Failed` (nothing happened on Hearth).

## Listing reason codes

Each listing is about one item on one side. The codes, the side each
belongs to, and when each is true (I10 checks it at every settled
point; crates/model/src/listing.rs is the rule):

| Code | Side | True when |
| --- | --- | --- |
| `name_refused:<reason>` | device | Hearth refuses the item's name, `<reason>` as sync-api 13. |
| `device_refused:windows_character`, `windows_trailing`, `windows_reserved`, `device_too_long` | Hearth | The device's volume cannot hold the name (sync.md 3.8). |
| `name_clash` | either | Another item in the folder has the same name on this device (R4). For a device item: another item on the disk, or an item on Hearth other than its own copy there. For a Hearth item that waits: another item on Hearth, or an item on the disk that is not this one. |
| `engine_name` | Hearth | The name is the engine's own (R14): `.hearthsync` at the sync root, or a name ending `.hearthtmp` in any folder, compared as the volume compares names. Outside sync like an ignored name (never downloaded, written, moved or deleted by this device), and required: at a settled point every entry on Hearth that bears such a name, and is not inside something already outside sync, is listed so (R21 part 1; I10). What is inside it is not listed. On a device such an item is among the ignored and never listed. |
| `read_only_edit` | device | A file that stays on the device because the person may not create where it is: the conflict copy of a refused edit, or an edited file Hearth deleted (R9). The mount lacks the right to create, and the file is not the one Hearth holds at that path. |
| `read_only_create` | device | A new item where the mount lacks the right to create. |
| `read_only_move` | device | A move the rights refuse that could not be undone (R18): Hearth still has the item at its old place (listed there `other_name:<this path>`), the old place may not lose it or the new one may not take it, and the old name is taken on the device. |
| `refused:<code>` | either | Hearth refuses writes at the item's path (`locked`, `quota`, `virus`, `forbidden`, `scan_unavailable`: the scanner is down, sync-api 14.2). |
| `denied` | either | The device's file system denies access at the item's path. |
| `no_longer_shared` | device | The folder of a mount that left (R6), at the mount's path, while that mount is gone. Judged at the step it is first listed too: no mount has left that path, and the listing is untrue then and there (R31: a mount is never missing because something failed). |
| `kept_for_ignored` | device | A folder kept for what sync leaves alone in it (3.14; R21 part 3), listed once. Either the device alone has it, holding something outside sync (an ignored name, an engine name); or the device deleted it and Hearth still holds in it something this device does not sync (an ignored name, an engine name, a name it cannot hold, the second of a name clash), so it stayed on Hearth and was made again on the device. |
| `holds_listed` | either | A folder that stays on this side only because an item kept back (denied, refused, or one end of a pair) remains in it; the other side does not have the folder (contract-questions M18). |
| `other_name:<path>` | either | A pointer, not a reason: the same item is at `<path>` on the other side (below). |
| `recovered` | held content (`ListedAt::Held(hash)`) | A content found under a temporary name after a crash in the swap's window and a lost database (R24 (e)): it is in `held/`, that device crashed and lost its database earlier in the run, and the engine never empties it. A content so listed counts as kept, like a listed item on the disk. |
| `transient:<kind>` | either | A problem that passes on its own (a hash mismatch being retried); accepted at any step, explains nothing at `Settled`. |

Names outside sync are never listed (R16, R21): ignored names on
either side, and the engine's own names on a device. The folder that
holds them may be (`kept_for_ignored`), and an engine name on Hearth
must be. Nothing outside sync is ever the subject of a request or
changed by an engine step, on either side (I10 checks every step).

### One item under two paths

When an item is on both sides under different paths, the reason is
listed on the side where the obstacle is and the other side carries the
pointer:

| Case | Device item | Hearth item |
| --- | --- | --- |
| Hearth renamed it to a name this device cannot hold (R10) | `other_name:<Hearth path>` | `device_refused:...` |
| The device renamed it to a name Hearth refuses (3.8) | `name_refused:...` | `other_name:<device path>` |
| A move the rights refuse that cannot be undone (R18) | `read_only_move` | `other_name:<device path>` |
| The disk denies the path it has here, Hearth has moved it | `denied` | `other_name:<device path>` |
| Hearth refuses writes where it is there, the device has moved it | `other_name:<Hearth path>` | `refused:<code>` |
| Hearth renamed it to a name another item on this device holds (R10, 3.8; contract-questions M18) | `other_name:<Hearth path>` | `name_clash` |

I8 compares through these pairs: the device item stands for the Hearth
item, and what is below a folder so paired stands for what is below
the Hearth folder. A pointer explains no difference by itself. For R10
the contents must be equal (only the name stays behind); for the other
cases the reason at the other end says what is kept back.

An item Hearth renames to an ignored name or to one of the engine's
own is not such a pair: for this device it was deleted on Hearth (R21
part 2), its copy here leaves through the holding area (or, edited,
goes up as a new file under the old name), and the entry on Hearth is
outside sync (listed `engine_name` if the name is the engine's).

## Scenario ops the runner must honour

The runner plays `Scenario::ops` in order; their meaning is in
crates/model/src/scenario.rs. `fault <device> network-change` tells the
engine's host that the network changed, and nothing else changes.
Fault positions (`drop 3`, `crash 5`)
count the device's requests or disk calls from the moment the fault op
is played. Content tokens (`c17`) become whatever bytes the runner
likes, the same bytes for the same token; their hash is the token's
hash everywhere in the trace (the model compares hashes for equality
only). `admin restore` restores Hearth to its state at the previous
`settle` and changes the epoch.

## Filling it from the engine (docs/observation.md)

The core's docs/observation.md (2026-11-24) offers what is needed. How
each field of the trace maps to it, for the simulator:

| Trace field | From |
| --- | --- |
| `devices[d].tree` | The simulated disk itself (the fake file system), not the engine's picture of it: what a person would see, names as on disk, without `.hearthsync/` and `*.hearthtmp`. |
| `devices[d].holding` | The hashes of the files under `.hearthsync/held/` on the simulated disk. |
| `devices[d].temporary` | The hashes of the files under `.hearthsync/tmp/` and of `*.hearthtmp` files beside targets, while a journal operation names them (`Observation::ops`). |
| `devices[d].listed` | `Observation::problems`: item to code, by `ProblemKind`, each on its side as the table above says: `NameNotHoldable` to `device_refused:<reason>` on Hearth's item and `other_name:<Hearth path>` on the device's item when the device keeps it (R10), `NameRefused` to `name_refused:<reason>` (and `other_name:<device path>` on Hearth's item when Hearth still has it under its old name), `NameClash` to `name_clash` on the item that stepped aside, `ReadOnly` to `read_only_edit`, `read_only_create` or `read_only_move`, `Locked` to `refused:locked`, `Quota` to `refused:quota`, `Infected` to `refused:virus`, `KeptForIgnored` to `kept_for_ignored` on the device's folder, `Recovered` to `recovered` on `ListedAt::Held(<the content's hash>)`. An ignored item (`Ignored`, or the count `Observation::ignored`) is never a listing (R16). Problems that pass on their own (`HashMismatch`, `StillChanging`) as `transient:<kind>`: accepted at any step, but a device still listing one at `Settled` has not converged (I8). Kinds no scenario provokes yet (`NotSelected`, `Symlink`, `Special`, `E2eeUnsupported`) are reported as unknown codes until the model learns them. |
| `devices[d].synced` | `NodeView.synced`, by path (the synced parents and NFC names). |
| `devices[d].remote_view` | `NodeView.remote` with `NodeView.remote_path`. |
| `devices[d].paused` | `Phase::Paused(reason)`. |
| `devices[d].root` | The simulator's own root state (the fault it injected). |
| Requests | The simulated Hearth's own log of what it received and answered, translating etags to the content hash of the version they name. |

The model does not call `hearth_sync_core::guarantees` (docs/observation.md
section 4 suggests it): the model depends on no crate of the workspace,
so that its judgement stays independent of the engine's. The simulator
may run both and report both; a guarantee one side finds broken and the
other does not is a bug in one of the two checkers.
