# What the model needs to observe

For developers: what a test run must record so that the model can judge it.

The reference model (crates/model) checks a run by reading a `Trace`
(crates/model/src/trace.rs): the scenario, the state before the first
step, and, after every step, a snapshot of everything observable. This
page says what a runner (the simulator in crates/sim, or anything else)
must put in it. It names only what can be seen from outside the engine's
decisions: trees, the places on a device where bytes may still be (its
temporary names, `.hearthsync/recovered/`, the computer's trash), what
Hearth's own writes kept of each entry, listings, requests and their
outcomes, Hearth's entry ids (sync.md 3.17, R50), and two facts of the
engine's state that the plan makes part of the state database (its
synced tree and its view of Hearth). It never asks for a plan, a queue
or a reason for a decision.

Since R52 (2026-11-27) a device keeps no copies of what sync removes:
there is no holding area, no `held/` and no "Removed by sync" in a
trace. Since 2026-12-06 (R55) the engine does not use the computer's trash
either: what is said of it below, of `trash` on a device and of `no_trash`, is
the earlier rule, and a runner reports an empty one.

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
  a download in place, swapping a file to a temporary name, taking one
  away or putting it in the computer's trash, a rename, a folder made or
  removed. Several invisible system calls may share one step; two
  visible changes must not (I4 is checked between steps);
- every disk operation of an engine that the disk refused because the
  file is in use by another program (sync.md 3.10, Hearth main
  c609e721), as `EngineAction::DiskRefused { path, reason: "in_use" }`
  at that engine's step, path as on the disk: the listing "in use" is
  true only after two of them in a row for that file. A refused move of
  a folder that holds a file in use (NTFS, a sharing violation) is
  recorded the same way with the folder's path, and counts for every
  file in use at or below it (the lead's ruling of 2026-12-01: the move
  waits and is tried again later; the device lists its folder
  `other_name:<Hearth's place>` and Hearth's folder `in_use`). A settled
  device's slow retry of it (its download, then the refusal) is judged
  as R46's. The scenario's `fault <device> in-use <path>` and
  `in-use-end <path>` say when the disk reports the file in use; only a
  file the disk has at that path can be (at a path with none the fault
  does nothing). While it is in use no engine step may change that
  file's content ("A retry never writes a download into a file in use");
- a program's write into a file under its temporary name (`fault
  <device> edit-after-rename <n> <content>`): the scenario's fault is
  the trace's `Event::Fault` where it is set; the write shows in the
  device's `temporary` (in place of the moved file's content) at the
  engine step it happened in. From the fault on the content is the
  person's: I1, I2, I4, I5 and the settled outcome judge it so;
- anything else an engine does that changes what a snapshot shows of
  it (`EngineAction::Note`): a commit that changes its synced tree or
  its listings shows at a step of that engine, never at somebody else's
  (I3 reads the synced tree before and after each engine step, R27). A
  `Note` never carries a request: every request is a
  `EngineAction::Request` (the review's note 28);
- the death of an engine's process (`EngineAction::Died`), at the
  moment a `crash` fault takes effect, as a step of that device's
  engine. What the engine does after it is a new life: its start-up
  (hello, mounts, the feed from its cursor) is not judged as a request
  of a settled engine (R25 ends at a death and starts again at the next
  settled point), and it counts against I7's bound of engine steps;
- for every request whose engine step also wrote what the snapshot
  shows of its device (a new synced row, say, and a replace conditioned
  on the old one), `Step::held`: that device as the engine held it when
  the step began, its synced tree and its local and remote pictures
  (`DeviceView`, same fields as the snapshot's), taken from the
  observation before that engine step. A request is judged against that,
  never against a state the same step wrote (the lead's ruling MI3: I3's
  "removes only synced content", I2's waiting temporary file and I7's
  quiet rules read it; `Trace::held`). `None` when the snapshot before
  the request's trace step is that state, as it is for a step that wrote
  nothing before its request;
- the person's "Remove" on an item listed `no_trash` (`Event::Remove`):
  from then to the next settled point the engine may remove that file
  for good (sync.md 3.7, R52);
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
  to a resync without history. Where Hearth finds a restore made by hand
  only at a later request and renews the epochs there (the lead's ruling
  MQ11), the runner records that request's moment as a step of its own,
  `Event::Admin(AdminOp::RestoreFound)` (`admin restore-found`), with the
  new epochs in its snapshot. A storage's epoch may change only at an
  `admin restore` or an `admin restore-found` step; anywhere else it is a
  finding (I3, `check_i3_epochs`).
- An act on the backend behind Hearth's back is the operator's act
  `admin backend-edit`, `backend-delete` or `backend-retype` (R37, R52):
  the scanner reports it as a change like any other, and nothing of
  what it replaced or removed is in what Hearth's writes kept. The
  judge needs the act itself for one thing only: R52's accepted risk,
  a content a backend edit replaced on a mount with versions.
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
| `time` | Hearth's simulated clock, microseconds since 1970 UTC. The slow timer's period is judged against it (R46). |
| `server.tree` | The person's tree on Hearth: home with every present mount at its path, by path, names as stored (NFC). Files with content hash and mtime, folders. Every entry with its id (`PathTree::ids`, R50). |
| `server.kept` | Per entry id, every content Hearth's own writes put into that entry's versions or its trash: a replace on a mount with `versions`, a delete on a mount with `trash` (sync-api 8.3), the versions of a trashed file going with it. Retention does not take a content out of this record (R52: "whatever its retention did afterwards"): an emptied trash and thinned versions are still in it. A restore puts back the record of the backup's day. A backend act behind Hearth's back puts nothing in it (R37). I1 is judged by this record for the entry the device held, never by a mount's flag. What the simulated server must do to fill it, and nothing more: key it by the entry id the trace uses (R50); count every write Hearth carries out, a web person's as much as any engine's; take the mount's flags at the entry's place just before the write; a content that leaves its entry while the entry stays (a replace, or a file made a folder) goes in on a mount with `versions`, an entry that leaves (a delete, a move onto it that replaces it) on a mount with `trash`, and a folder's delete puts in every file inside it, each under its own id; a move alone, an unchanged content and a mount that leaves put nothing in and take nothing out. |
| `server.mounts` | Present mounts by path (`""` is home): `trash`, `versions`, `perms`, and `epoch`, the present epoch of the mount's storage (sync-api 4, 6.8; new with changelog (l)). A runner whose mounts share one storage gives them one epoch; a restore gives every storage a new one, and nothing else changes it. And `kind`, as the contract's mounts answer gives it (`home`, `share`, `team`, `library`, `external`, `remote`; new for plan 4.3 at Hearth main 79c1a8ac): a move between two mounts of the primary store is one move by id naming both epochs, to or from `external` or `remote` a copy and a delete; never read from `trash` or `versions`. And `id` (new with the model's third review, finding 6): the mount's identity, its `id`, `storage` and `root` from the mounts answer together, as one value compared only for equality (sync-api 4, 6.6 rule 5: a later answer's mount is the one held only if all three are). It stays the same while the mount's path changes (a numbered place, contract (o); a move by the person) and when a mount that left comes back; R6's departure, return and watch, and which folder a device knew as a mount's (`mount_place_taken`), are judged by it, never by the place. A runner fills it from the simulated server's mount rows (the stand-in uses the scenario's name of the mount). |
| `devices[name].tree` | The synced folder as a person sees it, names exactly as on disk (never merged by NFC: two local spellings of one name are two entries, sync.md 3.17 R4), without `.hearthsync/` at the root and without the engine's own `*.hearthtmp` files (those a journal operation names: they are `temporary`). A person's own file at an engine name that no journal operation names stays in the tree (the lead's ruling MQ5): it follows R21 (outside sync, never sent, never listed), and I1 holds for it: it stays on the device or, an orphan in the engine's temporary place, goes to `recovered/`. Ignored names (3.14) are included: the checkers leave them out of every comparison (R16). No ids: a disk knows none of Hearth's. Empty while the root is missing or replaced. |
| `devices[name].temporary` | Every content under a temporary name that an operation in the journal names: `.hearthsync/tmp/<op id>`, or `.<name>.<op id>.hearthtmp` beside a target (a download being written; a file being replaced or deleted between its swap and its check, 3.7 steps 4 and 5). A replaced file waiting there is still on the device (R17); I2 lets an unsynced file wait only here, and not at `Settled` (R24). A content there that the disk never held at a real name is a download, not a saved file (the review's finding 10). |
| `devices[name].recovered` | Every content under `.hearthsync/recovered/`: what a crash and a lost database left in the temporary places that Hearth does not have (R17, R24 (e)). Each is listed `recovered` and never removed by the engine (R52: the one place of the engine's own that keeps a content). |
| `devices[name].trash` | What entered the computer's own trash from this root, as (the original path the trash records, the content): where the engine puts a file when Hearth keeps nothing of what leaves (a replace on a mount without `versions`, a delete on a mount without `trash`, every removal reported `deleted`; 3.7, R52). The original path is the file's real path as on disk, or, for a replaced file trashed from the engine's own folder, a path under an engine name (3.7). What the person or the system empties from the trash is not taken out of this record. A list in the order things entered, one entry per time: the same content trashed twice from the same place is two entries (seed 1491: a replace on a mount without `versions`, a restore that brings the content back, a second replace). Only ever added to. |
| `devices[name].listed` | What the device lists as not syncable: the item (`ListedAt::Device(path as on disk)`, `ListedAt::Hearth(Hearth's path)` or `ListedAt::Recovered(hash)`) to its reason code (below). The side is always given: a device may hold another item at the very path of the Hearth item it lists. |
| `devices[name].synced` | The engine's synced tree (its base), by Hearth path, each row with the id of Hearth's entry it stands for (R50; `NodeView.synced` with the remote id the node holds). |
| `devices[name].remote_view` | The engine's remote tree: what Hearth last told it, by Hearth path, with ids. The mass-change guard reads it after each of the device's engine steps (the lead's rulings of 2026-12-05): an approved item whose change it shows gone ends that approval, and a file it shows moved out of its mount is out of R1's line. Nothing new is asked of a runner for the guard: it reads this field, the requests' entries (a write refused 404, 409 or 412, a download) and the `admin backend-*` acts already in the format. |
| `devices[name].local_view` | The engine's local tree (sync.md 1: what it last saw on disk), by path as on disk, without ids. It changes only at that device's engine steps. I6 reads it: in a step that begins or ends with the root missing, nothing may leave it but what the disk no longer held when the step began with the root there. A root that goes inside a step (`fault root-vanish-at`) shows as an engine step whose `before` has the root `Present` and whose `after` has it `Missing`; that step's disk going out of sight is not counted as the engine's change. |
| `devices[name].root` | `Present`, `Missing` (gone), `Replaced` (a folder without the marker). |
| `devices[name].online` | Whether the device has network. |
| `devices[name].paused` | `None`, or why the engine waits for the person (`mass_change`, `root`, `instance`). |
| `devices[name].on_time` | How long the device's machine has been on, in microseconds from any fixed start: its monotonic clock, sleep included, added up over its boots (time it was off never counts; no wall-clock skew or jump changes it). R1's quiet day is measured on it (Maintainer's option (b): a count of a mount and side ends after at least 86,400 s of it with no counted removal or overwrite there). `None` until the runner has it: the model then measures on `time`, as for a device that never reboots. A runner that reboots a device gives it in every snapshot. |
| `devices[name].pause_crossings` | For a `mass_change` pause, while it stands, the crossings it names (the lead's MR2, from the engine's `PauseReason::MassChange` items): a list of `Crossing { side, mount, items }`, `side` being `device` or `hearth`, `mount` the mount's path on Hearth (`""` for home), `items` the engine's examples of what it counted there (at most ten paths a crossing, not every item), by the path on the disk where it lost its content on the device's side and by the entry's path then on Hearth's; the model judges side and mount only and never the items. An empty list while no `mass_change` pause stands; `None` where a runner does not report it, and then the model reads the crossings from its own counts. A confirmation of the pause restarts the counts it names that were over the thresholds; every other count of the device runs on (R1W). Whether the pause was due the model judges by its own counts (a runner's items are not taken on trust), and a crossing that names a (side, mount) whose own count by the model's numbers, the count before the confirmation with the plan it let through, is not past both thresholds, nor was by the plan the pause showed (read from the device's `local_view` and synced tree against Hearth at the step the pause appears: a runner's `local_view` must be the engine's last look, not the disk), is not restarted (outside event or not), and is reported (the lead, 2026-12-04: "a pause may name only a (mount, side) whose own count by the model's numbers is over the thresholds at that moment; a confirmation restarts only the counts that were over"; judged where no outside event came between the pause and the end of its approval; the numbers an engine writes into a crossing are not read). What the crossings still decide, since a pause is judged by the plan it showed: which counts the device took the confirmation for (with them, only the named counts that were over restart; with `None`, every count that was over), and the finding for a named count that was not over, which exists only with them (the scene of tests/mutants.rs `naming_a_count_under_the_thresholds_is_caught`: reported with the crossings, clean with `None`). A true pause passes with or without them. A confirmation where no pause stands is a no-op and restarts nothing (the lead's ruling on R1's window). |

## Requests

`RequestKind` names what the checkers need, not the wire format. Every
request about an entry names it by Hearth's id (R50: "A trace carries,
for every request that names an entry, that entry's id"):

- `Wait`, `Changes`, `Tree`, `Mounts`, `Ack`, `TokenRotation`,
  `Other(text)` (hello, the device grant, the hash check). Once settled
  a device may send only what R25 and R46 allow: `Wait`; `Ack`, at most
  once per mount; `TokenRotation`, at most once; and the slow retry of
  an item it lists `refused:locked`, `refused:quota` or
  `refused:scan_unavailable`: the requests of one write for that item
  (an `Upload` and its `Write`), at most once per period of the slow
  timer (`CheckConfig::slow_period_us`, an hour by default), once more
  for a lock's `until`; a retry refused again is followed by no other
  request for it until the device waits, and one answered 404, 409 or
  412 is an event that ends the device's quiet. Everything else there is
  against I7, a recorded network change or not;
- `Download { path, entry, hash }`: Hearth path, the entry read, and the
  content asked for;
- `Upload { path, entry, hash }`: a file's bytes sent, as one request's
  body or as the parts of an upload session other than its finish
  (start, chunks, status, abort); `entry` is the entry it will replace,
  if any. An upload commits nothing: Hearth's tree never changes at an
  `Upload` step (the review's finding 11);
- `Write { op, path, entry, condition, before, epochs }`: every write of
  sync-api 9, the commit of a create or a replace (a one-request create
  or replace, or a session's finish) included. Hearth's tree changes at
  an engine's step only at a carried-out `Write`. `path` is the entry's
  Hearth path when sent; `entry` its id (`None` for a create);
  `before` is what Hearth held for that entry when the write arrived (a
  file's hash, `None` for a folder), checked against Hearth's tree;
  `condition` is what the request carried, with a file condition given
  as the content hash of the version it names (etags map one to one to
  versions; the runner translates); `epochs` is the `X-Hearth-Epoch`
  header the request carried, as a set of the epochs named, or `None`
  when it carried none (sync-api 8.1, changelogs (l) and (m): only a
  named epoch that is stale earns 412 `epoch`; a storage touched but not
  named gets the ordinary 412 `precondition`). New with (l): a
  runner must fill it from the request as sent, never from the engine's
  state. An engine built to (l) sends it on every write; one built before
  it sends `None`, and is then judged only where the contract judges a
  client without the feature (a write without the header after one with
  it must be refused 428).

`Outcome`: `Done`, `Refused(status, code)`, `AnswerLost` (Hearth acted,
the answer never arrived), `Failed` (nothing happened on Hearth). A
write refused for its epochs is `Refused(412, "epoch")`, and like every
refusal it changes nothing: not Hearth's tree, not `server.kept`.

### What a runner's server must keep, so that a trace never shows it

The model judges engines; the simulated server's own conformance is the
simulator's to test (the third review's note 19). A runner's server
keeps contracts (o) and (p), and no checker looks for the server
breaking them: no snapshot shows a mount and a home entry at one path,
no write onto a mount's name is carried out, an arriving mount takes the
first free numbered name, and only a plain folder directly in home's
root is refused `e2ee_required`, only while the policy is on.

## Listing reason codes

Each listing is about one item on one side. The codes, the side each
belongs to, and when each is true (I10 checks it at every settled
point; crates/model/src/listing.rs is the rule):

| Code | Side | True when |
| --- | --- | --- |
| `name_refused:<reason>` | device | Hearth refuses the item's name, `<reason>` as sync-api 13. |
| `device_refused:windows_character`, `windows_trailing`, `windows_reserved`, `device_too_long` | Hearth | The device's volume cannot hold the name (sync.md 3.8). |
| `name_clash` | either | Another item in the folder has the same name on this device (R4). For a device item: another item on the disk, or an item on Hearth other than its own copy there (its own copy is the entry its synced row names, R50). For a Hearth item that waits: another item on Hearth, or an item on the disk that is not this one (R42: a name another item holds is a name the device cannot give). |
| `engine_name` | Hearth | The name is the engine's own (R14): `.hearthsync` at the sync root, or a name ending `.hearthtmp` in any folder, compared as the volume compares names. Outside sync like an ignored name (never downloaded, written, moved or deleted by this device), and required: at a settled point every entry on Hearth that bears such a name, and is not inside something already outside sync, is listed so (R21 part 1; I10). What is inside it is not listed. On a device such an item is among the ignored and never listed. |
| `read_only_edit` | device | A file that stays on the device because the person may not create where it is: the conflict copy of a refused edit, or an edited file Hearth deleted (R9). The mount lacks the right to create, and the file is not the one Hearth holds at that path. Or a file behind a hold of a mount whose unsent edit the rights refuse (the lead's ruling of 2026-12-04, point 3 as corrected): the entry's mount gives no `CREATE` for the conflict copy and either Hearth changed the entry or there is no `UPDATE`, and then the file is that conflict copy, on the device only, with Hearth's version back at the entry's name; or the entry is deleted or in a mount this device does not sync and there is no `CREATE` for the new file (R9). |
| `read_only_create` | device | A new item where the mount lacks the right to create. |
| `read_only_move` | device | A move the rights refuse that could not be undone (R18): Hearth still has the item at its old place (listed there `other_name:<this path>`), the old place may not lose it or the new one may not take it, and the old name is taken on the device. |
| `refused:<code>` | either | Hearth refuses writes at the item's path, or that is the last refusal the device received for it (the lead, 2026-12-05: "until its retry; Hearth changing its reason meanwhile does not make it untrue"), or, for `quota`, the device received a 507 in the same mount (the owner's other uploads wait; a trace names no owner) (`locked`, `quota`, `virus`, `forbidden`, `scan_unavailable`: the scanner is down, sync-api 14.2). |
| `e2ee_required` | device | Contract (p) and the lead's reason of its own ("your organisation requires end-to-end folders here"): a folder directly in home's root that Hearth refused to create under an organisation's encryption policy (403 `e2ee_required`), while Hearth has nothing of that name there and the policy is on. Listed once, as the folder: what is in it is held by that listing and not listed itself, and a listing inside it is untrue. Tried once more on each policy item of the home feed and after a listing of home (contract (q), 6.6 rule 10), never on the slow timer; once the policy is lifted it syncs. |
| `denied` | either | The device's file system denies access at the item's path. |
| `no_longer_shared` | device | The folder of a mount that left (R6), at the mount's path, while that mount is gone. Judged at the step it is first listed too: no mount has left that path, and the listing is untrue then and there (R31: a mount is never missing because something failed). The folder is the one the device knew as the mount's when it was told the mount left, wherever its person had moved it by then. |
| `mount_place_taken` | device | A file of the person's (the lead, 2026-12-05: "One rule for every item of the person's at a mount's place"; not a name outside sync), or a folder of the person's, with content of their own (anything but names outside sync), at the place of a mount that is there and never left, which the device did not know as that mount's folder (its synced row there is not the mount's root): "a folder of yours stands where <mount> would go" (the lead, 2026-11-29). The folder and the mount are kept back on both sides; nothing in the folder is uploaded (I3). Listed at both ends: the device's folder, and Hearth's mount root waiting for it (`Hearth(<mount>)`, the same code), each true only with the other's truth. Two cases (the lead, 2026-12-04, seed 21045). (a) The mount's folder never came to this device (it arrived, or returned, at the taken place): the mount is not synced here and waits whole, nothing is written into it, nothing of it comes down. (b) The device already syncs the mount in its folder at another place (Hearth moved the mount onto the person's folder): that folder keeps its place, listed `other_name:<the mount's place on Hearth>` on the device's path (the engine's kind refused with the reason `mount_root, other_name:"<Hearth's place>"`), and the mount's content syncs both ways by identity through that pair, under the mount's rights; the two `mount_place_taken` listings then explain the mount's root alone, and a difference inside the mount is I8's. An item of Hearth's that wants the folder's old name is the `name_clash` (R10; seed 21031), and it and all below it wait on Hearth under that one listing. When the place is free the folder moves there and the three listings go. |
| `out_of_reach` | Hearth | A synced item gone from its place on the device and not taken for deleted (ruled 2026-12-22): it is at a name that never syncs, or below one, or a folder the disk denies may hold it. True while the device has the entry in its synced tree and its person moved it to, or below, a name the device lists, or its disk denies a folder. The engine's kind `denied`, its reason beginning "not deleted on Hearth". Nothing is sent for the item until it is found or really gone. |
| `mount_root_missing` | Hearth | The lead, 2026-12-02: the device's person deleted the folder the device knew as a present mount's, or a folder above it, or made it a file. Nothing is sent (sync-api 5.2: a mount's root is never deleted or replaced, 403 `mount_root`), nothing of the mount is downloaded back, and Hearth's mount root is listed once with this code (`Hearth(<mount's place>)`, wherever Hearth moves the mount), until the device loses its database or its person confirms a replaced root; then the folder is made again. What the person puts at the mount's place since, a file or a folder, is theirs: `mount_place_taken`. |
| `mount_root` | Hearth | The lead, 2026-12-02 (after R10): the device's person renamed or moved the folder the device knows as a present mount's. The move is never sent (sync-api 5.2); the folder stays where the person put it, listed `other_name:<Hearth's place>`, and Hearth's root is listed `mount_root`, the contract's own word. What is in it syncs through the pair by identity. Moved back (or the mount moved by Hearth to where the folder is), nothing is sent and both listings end; if the mount leaves meanwhile, R6 applies to the folder where it is. |
| `kept_for_ignored` | device | A folder kept for what sync leaves alone in it (3.14; R21 part 3), listed once. Either the device alone has it, holding something outside sync (an ignored name, an engine name); or the device deleted it and Hearth still holds in it something this device does not sync (an ignored name, an engine name, a name it cannot hold, the second of a name clash), so it stayed on Hearth and was made again on the device. |
| `holds_listed` | either | A folder that stays on this side only because an item kept back (denied, refused, a name Hearth refuses, the second of R4, a `no_trash` file, or one end of a pair) remains in it, while the other side does not have the folder at that place (R44; contract-questions M18 (c)). Not uploaded, not made again on Hearth; once empty it goes. |
| `other_name:<path>` | either | A pointer, not a reason: the same item is at `<path>` on the other side (below). |
| `recovered` | recovered content (`ListedAt::Recovered(hash)`) | A non-empty orphan the engine found in its temporary place after a lost database (R17, R24 (e)): it is in `recovered/`, that device lost its database earlier in the run (a crash is not needed, and the bytes need not be saved content: without a database the engine cannot tell its own download stub from a person's file; the lead's ruling MQ9), and the engine never removes it. Every content in `recovered/` is listed so at every settled point. A content so listed counts as kept, like a listed item on the disk. |
| `no_trash` | either | Sync would take the item away where Hearth keeps nothing of it (its entry is gone or holds another content, and nothing of the device's content is in what Hearth's writes kept of that entry) or where Hearth reports the entry's removal as `deleted` (a backend act, a mount without a trash: true whatever Hearth kept, the lead's ruling of 2026-12-04), the item holds the entry's synced content, and the computer has no trash for the root (`fault <device> no-trash`): it stays, with "Remove" (sync.md 3.7, R52). One listing per item (the lead's ruling E35): the listing on the device's item explains both sides of a replace that waits ("A replace there: the old content stays, the new one waits"), the old content staying and Hearth's new content of that entry not yet held, until the person's Remove. A runner reports it on the device's item; a listing of Hearth's item is accepted when true, but not needed. |
| `swap_interrupted` | Hearth | An item of this device's swap of names that Hearth still has under the swap's transient name (`<stem> (swap <device>, <time>)<.ext>`), because going back was itself refused (R53, point 6). At a settled point a transient name on Hearth is allowed only so listed. |
| `transient:<kind>` | either | A problem that passes on its own (a hash mismatch being retried); accepted at any step, explains nothing at `Settled`. |

For contract (o): `admin share-arrive` and `share-leave` name a mount
by its scenario name; the place Hearth gives it (a numbered name where
home holds that name) is what the trace's `ServerView::mounts` shows,
keyed by that place, with the mount's identity in `MountView::id`, and
every checker reads both there.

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
| Hearth renamed it to a name another item on this device holds (R42) | `other_name:<Hearth path>` | `name_clash` |
| The device moved a synced item into a folder whose name Hearth refuses (contract-questions M21) | (none: its folder is listed `name_refused`) | `other_name:<device path>` |
| Hearth still has the item under a swap's transient name (R53) | `other_name:<Hearth path>` | `swap_interrupted` |
| The device renamed it to a name another item holds on Hearth that cannot move (a swap where one place is denied: seed 3861) | `name_clash` | `other_name:<device path>` |

I8 compares through these pairs: the device item stands for the Hearth
item, and what is below a folder so paired stands for what is below
the Hearth folder. A pointer explains no difference by itself. For R10
and R42, and for a `name_clash` at the device's end of a pair (the
lead's reading of seed 3861: a name obstacle only), the contents must
be equal (only the name stays behind; the content syncs both ways, a
download over local content not in the base still a conflict copy by
I2); for
the other cases the reason at the other end says what is kept back.
An item kept under its own name that Hearth also moved to another
folder follows it there when its name is free there (R42, point 4).

An item Hearth renames to an ignored name or to one of the engine's
own is not such a pair: for this device it was deleted on Hearth (R21
part 2), its copy here leaves (its content is a current file on Hearth
under the ignored name; or, edited, it goes up as a new file under the
old name), and the entry on Hearth is outside sync (listed
`engine_name` if the name is the engine's).
| Code | True when |
| --- | --- |
| `name_refused:<reason>` | Hearth refuses the name, `<reason>` as sync-api 13. |
| `device_refused:windows_character`, `windows_trailing`, `windows_reserved`, `device_too_long` | The device's volume cannot hold the name (sync.md 3.8). |
| `name_clash` | Another item in the folder has the same name on this device (case or normalisation). |
| `engine_name` | A remote `.hearthsync` or `*.hearthtmp` at the sync root. |
| `read_only_edit`, `read_only_create`, `read_only_move` | The mount lacks the right (sync.md 3.5, Permissions). |
| `refused:<code>` | Hearth refused writes there (`locked`, `quota`, `virus`, `forbidden`). |
| `denied` | The device's file system denied access. |
| `no_longer_shared` | Kept local after a share left (sync.md 4.2). |
| `other_name` | One item held under two names because one side cannot take the other's name (Hearth renamed it to a name this device cannot hold, or the person renamed it to a name Hearth refuses): the refused name is listed with its reason, the other with this code. True while exactly one side holds the path. |
| `inside_listed` | Inside a listed folder on the device or on Hearth, or, for a node with neither picture, by its base (the folder's listing covers it; a runner need not list it separately; seed 23415). |
| `transient:<kind>` | A problem that passes on its own (a hash mismatch being retried); accepted at any step, excuses nothing at `Settled`. |

## Scenario ops the runner must honour

The runner plays `Scenario::ops` in order; their meaning is in
crates/model/src/scenario.rs. `fault <device> network-change` tells the
engine's host that the network changed, and nothing else changes.
Fault positions (`drop 3`, `crash 5`)
count the device's requests or disk calls from the moment the fault op
is played. Content tokens (`c17`) become whatever bytes the runner
likes, the same bytes for the same token; their hash is the token's
hash everywhere in the trace (the model compares hashes for equality
only). `admin mount-move <mount> <to>` moves a mount's top on Hearth: the
mount keeps its identity (`MountView::id`) and everything in it, and
the snapshot's `server.mounts` shows it at `to` from that step; where
`to` is taken (a home entry or another mount there) or its folder
missing, nothing changes (409 `exists`). A web rename of a mount's top,
or a device's move of it that Hearth carries out, is the same change of
path, and the runner's `server.mounts` follows it. `admin e2ee-required
on|off` switches an organisation's encryption policy (contract (p)):
while on, a plain folder made directly in home's root is refused, by
the sync API with 403 `e2ee_required` (the trace's `Outcome::Refused(403,
"e2ee_required")`) and by the web (its act not applied); a folder
inside another, at a share's top or moved to the top is made. A step
of it that changes the policy is also the home feed's `policy` item
(contract (q), Hearth main cf74324b, feature `policy-events`): the runner's
server puts that item in the home mount's feed then, and on it each
device tries every create it holds refused `e2ee_required` once more
(6.6 rule 10), as it does once after listing home again (a lost
database, a restore, an expired cursor); a step that leaves the policy
as it was makes no item. Both words are new with the model's third review: a format change of version 2 that
older texts never use. `admin share-top-rename <share> <name>` is the
owner's rename of a shared top (R30): the recipient's mount keeps its
place and name and nothing in its snapshot changes, but the step is an
outside event of its own in the trace (`Event::Admin`), the cause of the
feed read that follows a settled point (the simulator's MQ3); a runner
records it, never leaves it out. `admin restore` restores Hearth to its state at the previous
`settle` and changes the epoch; `admin restore-found` changes every
storage's epoch and nothing else (MQ11). `wait <seconds>` moves
Hearth's clock (and every device's `on_time`) on by that much and does
nothing else: no step of its own (R1's quiet day). `admin backend-edit`, `backend-delete`
and `backend-retype` act on Hearth's backend behind its back (R37,
R52). `fault <device> root-replaced` puts another, empty folder at the root's place and leaves the original disk untouched; `fault <device> root-back` then brings the original disk back with everything it held (the lead's ruling MQ7), and a `confirm` instead makes the new, empty root the root. `fault <device> deny <path>` denies the path on the device's disk (no
read, no write there or below) until `fault <device> deny-end <path>`
(2026-12-05: a runner whose disk lifts denials, at a settle say,
records one `deny-end` for each path it lifts, as `in-use-end` for a
file in use). A denial before the engine's own download into the path
(the regression `sim_21844_*`, as in the simulator's seed 21844, where
the denial came before the engine wrote the file): the simulator's disk
let the download be written, and the lead's ruling of 2026-12-05 lets
the row take up what the engine itself wrote; the model judges no
engine write into a denied path (it has no check against one), so a
runner whose denial also refuses writes simply never shows that run.
`fault <device> no-trash` takes the computer's trash away for the
rest of the run (`settle` does not bring it back), and `remove <device>
<path>` is the person's "Remove" on a `no_trash` listing.

A folder's identity follows the person's acts (sync.md 3.4 rule 3, as
changed at Hearth main 517c4d97 for E36): a `rename` keeps the folder,
wherever its children went (turning `A/B` into `B/A` moves `A` on
Hearth), and a `delete` ends it, so a folder made afterwards is a new
one, even where the disk hands it the old file id. The engine can tell
the two apart only by the folder's birth time, so the runner's disk must
show a folder's birth time wherever its volume has one, which is every
volume the model knows (statx `btime` on Linux; the creation time on
macOS, Windows and FAT): a rename keeps it, a new folder gets a new one,
also when its file id is a reused one. A simulated disk that reuses file
ids should do so, to exercise the rule. A volume with no birth time is
`nfs` (`Volume::Nfs`, 2026-12-05: ext4's names, no birth times, a freed
number handed out again); for a device on it the checker also accepts
the readings of a mount's folder that the plan's limits leave open
(`crate::readings`), and a runner shows the disk as on any other.

`admin share-perms "<mount>" <bits>` (2026-12-05) changes the rights a
share gives: the snapshot's `server.mounts` shows the new `perms` from
that step, and the step is `Event::Admin(AdminOp::SharePerms)`. What
the device holds is what its mounts answers said: a runner records every
`Mounts` request with its outcome, and every refusal with its status
and code (403 `no_permission` among them), as it does already.

## Filling it from the engine (docs/observation.md)

The core's docs/observation.md (2026-11-24) offers what is needed. How
each field of the trace maps to it, for the simulator:

| Trace field | From |
| --- | --- |
| `devices[d].tree` | The simulated disk itself (the fake file system), not the engine's picture of it: what a person would see, names as on disk, without `.hearthsync/` and without the `*.hearthtmp` files a journal operation names (a person's own file at such a name, named by no operation, is shown: MQ5). |
| `devices[d].temporary` | The hashes of the files under `.hearthsync/tmp/` and of `*.hearthtmp` files beside targets, while a journal operation names them (`Observation::ops`). |
| `devices[d].recovered` | The hashes of the files under `.hearthsync/recovered/` on the simulated disk. |
| `devices[d].trash` | The simulated computer's trash: what entered it from this root, with the original path it records (R52: "each device gets a computer's trash (a place with the name and original path of what entered it, and a switch for 'no trash on this volume')"). |
| `server.kept` | The simulated server's record of what its writes put into each entry's versions and trash, and not what its retention later removed (R52: "the simulated server records what its writes put into its versions and trash and what its retention later removed"). |
| `devices[d].listed` | `Observation::problems`: item to code, by `ProblemKind`, each on its side as the table above says: `NameNotHoldable` to `device_refused:<reason>` on Hearth's item and `other_name:<Hearth path>` on the device's item when the device keeps it (R10), `NameRefused` to `name_refused:<reason>` (and `other_name:<device path>` on Hearth's item when Hearth still has it under its old name), `NameClash` to `name_clash` on the item that stepped aside, `ReadOnly` to `read_only_edit`, `read_only_create` or `read_only_move`, `Locked` to `refused:locked`, `Quota` to `refused:quota`, `Infected` to `refused:virus`, `KeptForIgnored` to `kept_for_ignored` on the device's folder, `Recovered` to `recovered` on `ListedAt::Recovered(<the content's hash>)`, and (when the core has them, R52, R53) its `no_trash` and `swap_interrupted` kinds to those codes. An ignored item (`Ignored`, or the count `Observation::ignored`) is never a listing (R16). Problems that pass on their own (`HashMismatch`, `StillChanging`) as `transient:<kind>`: accepted at any step, but a device still listing one at `Settled` has not converged (I8). Kinds no scenario provokes yet (`NotSelected`, `Symlink`, `Special`, `E2eeUnsupported`) are reported as unknown codes until the model learns them. |
| `devices[d].synced` | `NodeView.synced`, by path (the synced parents and NFC names), each row with the remote id of its node (R50). |
| `devices[d].remote_view` | `NodeView.remote` with `NodeView.remote_path`, with `RemoteView`'s id. |
| `devices[d].local_view` | The core's local tree, by path as on disk, as its state database holds it at the end of the step. |
| `devices[d].paused` | `Phase::Paused(reason)`. |
| `devices[d].root` | The simulator's own root state (the fault it injected). |
| Requests | The simulated Hearth's own log of what it received and answered, translating etags to the content hash of the version they name, each with the entry id it names. |

The model does not call `hearth_sync_core::guarantees` (docs/observation.md
section 4 suggests it): the model depends on no crate of the workspace,
so that its judgement stays independent of the engine's. The simulator
may run both and report both; a guarantee one side finds broken and the
other does not is a bug in one of the two checkers.

## Mounts by what the device was told (the lead, 2026-12-04, seed 20837)

"Judge by what the device was told (the mounts answers it received),
not Hearth's history." And on seed 20645: "only the `mounts` answer
tells a device that a mount left (it alone says WHICH); a changes, tree
or wait answer whose tag changed only says that something changed." The
model takes a device as told of its mounts at every request of its own
of kind `Mounts` whose outcome is `Done` (sync-api 4), and at no other.
A runner records each such request as a step of that device, as it does
every request. Until
a device is told that a mount left, the folder it knows as the mount's
is a present mount's folder to it: its person's removal of that folder
is `mount_root_missing`, a move of it `mount_root`, and a share that is
back at its place before the device's next answer never left for it
(nothing is listed `no_longer_shared`, an edit made in the folder is
sent as an edit, and no content it replaced may stay).

## What the lead's rulings of 2026-12-02 (evening) ask of a runner

- A move into a folder held out of sync waits with that folder, and the
  folder's one listing covers everything waiting on it: a folder listed
  `e2ee_required`, `no_longer_shared` or `mount_place_taken`, and the
  device end of a mount waiting at a place the person's folder holds
  (probe B). Hearth's old place of what was moved in, and everything
  Hearth has below it, Hearth-only items included, is listed nothing of
  its own: no `other_name` pointer, no `name_clash`, no `holds_listed`.
  A folder whose delete cannot go because something moved out of it
  waits there is covered the same way (seed 29999: Hearth's `d1` is
  listed nothing). Once the folder is made or freed, the move goes
  first by the ordinary rows, then such a delete.
- The same the other way (seed 27120, 2026-12-03): where another hand
  moved a synced item into a mount waiting for the person's folder at
  its place, the item waits where the device has it, pointing into the
  mount (seeds 21272, 23873), and a synced folder around it that Hearth
  deleted stays on the device, listed nothing of its own: the mount's
  one `mount_place_taken` listing covers it.
- R52 with no exception but E61: a replace on a mount without versions,
  a delete on a mount without trash and every `deleted` removal put the
  device's content in the computer's trash (or list it `no_trash`), even
  when another of Hearth's files holds equal content. Only a `trashed`
  removal on a mount with a trash and no versions may rest on a current
  file of Hearth's holding the exact content.
- MR1 by item: the guard counts each file once by its identity (on
  Hearth its entry, through moves and through a replace that puts a new
  entry id at its path in the same step; on the disk its path through
  the moves a step's shape shows): a file replaced twice, or replaced,
  moved and removed, is one file.
- A listing holds its item only while the run keeps it for the same
  reason: a run may end one listing and list the same path for another
  reason, and between the two the item may move as the first one's end
  allows (seed 38177).
- A device's delete never reaches into an item of Hearth's it lists as
  waiting (`name_clash`, `device_refused`): the delete waits.
- A retype on a disk that folds names takes the act's spelling: the
  folder (or file) is deleted and the new item made under the name the
  act gave, as the disk reads it (MR-retype-spelling).

## What the seeds of the sharded proof on a3cfe0b ask of a runner

No trace format changes. What an engine must do:

- A mass-change pause shown while an earlier confirmation's plan runs
  names, in its crossings, the windows the earlier pause named only
  while the plan left still removes or overwrites something there. If
  the files moved away (into another mount, by Hearth or by the person),
  or were deleted or retyped, between the pause and its confirmation,
  the window that emptied is not named again (seed 16189 and the others
  of its family).
- A file the person renamed into a name outside sync, and then edited
  or deleted there, was sent as a delete once: nothing more goes for it
  (seed 7352).

## What the open seeds of the proof on 054f9a9 (spans 46000 to 50000) ask of a runner

No trace format changes. What an engine must do:

- A mount waiting on Hearth for a name the device's volume holds as one
  with an item of the disk's own (`name_clash`, the lead's Q2) is not
  synced on that device (the lead's ruling on seed 46119). What Hearth
  moves into it from home leaves the device by the ordinary rows. An
  unsent edit of such a file goes up as a new file in home at its place
  on the device, and Hearth's moved file stays as it is. An unsent edit
  always ends up on Hearth or in a kept copy.
- What Hearth adds below a synced item that waits in a departed share's
  folder (R6) is not downloaded. It is not written into the departed
  folder, and the device records no row for it: the folder's one
  `no_longer_shared` listing covers it (seed 46812).
- A replace on a mount without versions puts the device's old content
  in the computer's trash. This holds also when the content was changed
  behind Hearth's back while the file was on a mount with versions,
  before it moved: R52's accepted risk is a replace on a mount with
  versions only (seed 48046).
- The mass-change guard counts at the step that removes or overwrites a
  file. A run that removes nothing in a mount and side owes no pause
  there, even when a smaller synced tree makes an old count larger
  than a quarter (seed 47204).
- A synced item the person moved into a folder of their own that the
  rights keep local, which Hearth meanwhile moved too, goes to Hearth's
  place (row C, R18) (seed 47329).
- A synced item the person moved into a folder held whole, and then
  deleted there, is the person's delete by the ordinary rows: the
  delete of Hearth's entry at its old place is sent (seed 46152).
- Each device's own copy that its person moves out of a departed
  share's folder goes up from where it lands as a file of its own, also
  when another device already sent up its copy of the same content (seed
  51322).
- A synced file renamed to a name outside sync and then back out, with
  the engine seeing both renames, is a delete for sync followed by a
  creation (R21 part 2); seen as one move, it is a move (seed 50642).

## A restore from the trash (contract (r), Hearth main 48b8c555)

The scenario format has no word for a web restore from the trash, so no
trace the model judges holds one, and nothing in the model relies on
the restored name. A runner that adds one needs a scenario word for it
(the entry restored, by its path in the trash) first; the model then
accepts, as a name nobody typed, exactly `<stem> (restored YYYY-MM-DD
HH.MM)<ext>` for that entry where its own name was held (sync-api 4: the
extension split for files only, from the last dot when it is not the
first character; the minute in the server's local time), and a second
clash refused 409 `exists` with nothing changed. Today such a name is
reported by the I10 rule on invented names (R15).

## The lead's rulings of 2026-12-04: holds keep names and moves, never unsent content

No trace format change. A runner must follow them (docs/model.md, "Holds
keep names and moves, never unsent content (14152, 46119)" and "...
without exception (seed 28211)"). `check::check_held_edits` judges every
settled point by them.

- An unsent edit of a file held at a mount's place (in the person's
  folder listed `mount_place_taken`, or moved into the mount's own
  folder waiting where the device knew it) goes up as an edit of the
  Hearth entry it was synced from, wherever Hearth holds it now, with
  the contract's condition on the synced version. The move stays held
  and listed as before.
- If that entry changed on Hearth meanwhile, a conflict copy beside it.
- If it was deleted, or is now inside a mount this device does not sync
  (one that waits for a place or a name, or whose folder the person
  removed) because Hearth moved the entry, a folder above it or the
  mount itself: an upload as new at its last synced path. A folder of
  that path that Hearth no longer has there is made new under the same
  name. Nothing is written into such a mount.
- Unchanged items below a folder Hearth moved into such a mount do what
  they did before: for a mount that waits for a place they stay, each
  listed `other_name:<its place in the mount>` once the folder above
  them is the new one in home.
- Where the row needs a right its mount does not give, the plan's
  permission rows of 3.5 apply (point 3 as the lead corrected it).
  Without `UPDATE` on the entry, or against a changed entry: Hearth's
  version comes down at the entry's name and the edit is a conflict
  copy, uploaded beside the entry where the mount gives `CREATE`, else
  kept on the device and listed `read_only_edit` itself, also inside a
  folder listed `mount_place_taken`. The model takes the person's file
  where the hold has it as that copy (no row for it while it is on the
  device only; the copy's row at Hearth's place when uploaded). An edit
  of a deleted entry without `CREATE` for the new file stays untouched,
  listed `read_only_edit` (R9).
- A file the person made (no entry yet) in a folder Hearth moved into a
  mount this device does not sync goes up as new in home at its path on
  the disk, the folders made new (point 4). In the person's own folder
  at a mount's place, or in the mount's own folder that waits, a new
  file stays with the folder.
- Where a file of Hearth's holds the name of a folder to be made new,
  the plan's row "file and folder" applies (point 5): Hearth's file is
  moved to a conflict copy's name on Hearth, the folder made, and the
  file comes down under that name.
- A file in use behind a hold is listed `in_use` itself by the usual
  rule (3.10), also inside a folder listed `mount_place_taken`, and its
  edit is sent once the file can be read (point 6).
- A delete inside such a folder still waits with it.
- A folder the person put where Hearth holds a file, in a mount whose
  rights do not let that file be moved aside (the ruling on seed 21452):
  Hearth's file is downloaded again at its name, the folder is renamed
  on the device to a conflict copy's name and made on Hearth under it.
  Without the right to create the folder stays, listed
  `read_only_create`, and Hearth's file is listed `name_clash` on
  Hearth's side and not downloaded.
- No write may be recorded as carried out without the right sync-api
  5.2 asks of its mount: `check::check_rights` reports it. A conflict
  copy of row A where the mount gives no `CREATE` stays on the device,
  listed `read_only_create`.

What the trace must record for this, all of it in the format already:

- The synced row of the entry the edit went up as, with that entry's id
  (R50) and the content sent, at Hearth's path of it; and no row any
  more for the entry the file stood for before, when the edit went up
  as a new file or a conflict copy. A row left on the old entry with
  another content than the file reads as an edit not sent. The file
  itself stays where the disk has it, so the row and the file are at
  different paths while the hold lasts.
- The person's renames as acts (`Event::Person`), as always: the rule
  finds a held file's rows through them.
- The upload and the create as requests of their own (the folders made
  new are creates in home, each with its condition).
