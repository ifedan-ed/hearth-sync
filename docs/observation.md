# What the engine lets you observe

This is the agreement between the core (`crates/core`) and the crates that
check it: the reference model and the invariant checkers (`crates/model`)
and the simulator (`crates/sim`). It says what can be read from a running
engine and what each field means. It does not say how the planner decides
anything: the model is written without that knowledge, on purpose.

Everything named here is public in `hearth_sync_core` and keeps its meaning
for as long as this document is not changed. A change to it is announced to
the owners of `crates/model` and `crates/sim` in the same commit.

## 1. How a run is driven

The engine is a deterministic state machine. It owns no thread, timer or
socket. A host (the CLI, the desktop service, the simulator) owns it and:

1. builds it with `Engine::new(store, config)`, where `store` is any
   `Store` (the SQLite one in `hearth-sync-store`, or `MemStore` from this
   crate for simulations);
2. gives it the outside world on every call as an `Env`: the file system
   (`Fs`), Hearth (`Remote`), the clock (`Clock`), randomness (`Random`)
   and the scheduler (`Scheduler`), each a trait the simulator implements;
3. tells it what happened outside with `Engine::notify(Event)`: a watcher
   hint for a folder, a watcher overflow, a wake-up from the event stream,
   a network change, a request to scan everything;
4. calls `Engine::step(&mut env)` repeatedly. One step does at most one
   unit of work: one request to Hearth, or one file system call, or one
   planning pass, and commits what it learned to the store before it
   returns. It returns a `StepOutcome`:
   - `Worked`: call again;
   - `Idle { wake_at }`: nothing to do until an event, the time `wake_at`
     (nanoseconds on the `Clock`), or a change on Hearth. The host then
     calls `Engine::wait_remote(&mut env, seconds)`, which is the one
     request an idle engine makes (`POST /sync/wait`). It answers a
     `WaitOutcome`: `Answered { news }`, `NotAsked` (nothing was sent:
     the engine has something to do first), `BackingOff { until_ns }`
     (nothing was sent: an earlier request's retry time has not come),
     `Unreachable { retry_at_ns }` (sent and failed) or `Paused`;
   - `Paused(PauseReason)`: a guard stopped the root; nothing is changed
     anywhere until the host calls the matching method (`resume`,
     `approve_mass_change` or `keep_mass_change`, `confirm_new_instance`,
     `confirm_replaced_root`).

docs/core-design.md, "What a host must do", has the host's loop and the
duties of each interface in full. For a simulator: a network change is
an event like any other (`Event::NetworkChanged`), after which a settled
engine sends one wait and nothing else (R25); an engine that is given no
event and no passing of time makes no request at all once `step` has
answered `Idle` and `wait_remote` has answered without news.

Because every call to the outside goes through `Env`, and every choice
between two runnable pieces of work goes through `Scheduler::pick`, the
same seed in the simulator gives the same sequence of calls (I13). The
core never iterates a randomly seeded map where the order could reach a
decision.

A crash is simulated by dropping the `Engine` at any point (between any
two calls it makes to `Env`, or with a call that failed) and building a
new one on the same store. A power cut is simulated by the store and the
fake file system losing what was not yet made durable (the store's
`MemStore::crash` keeps exactly the committed batches). Deleting the
database is building a new engine on an empty store.

## 2. The observation

`Engine::observe(&self) -> Observation` returns a snapshot of the engine's
own state, read from the store in one consistent view. It is meant for
tests and for the client's status screens; it costs a pass over the store
and is not called on any hot path.

    Observation {
        phase: Phase,                 // Starting, Syncing, Idle, Paused(PauseReason)
        mounts: Vec<MountView>,
        nodes: Vec<NodeView>,         // sorted by node id
        ops: Vec<OpView>,             // operations in flight, by op id
        problems: Vec<ProblemView>,   // what is not synced and why (I10)
        recovered: Vec<RecoveredView>, // what .hearthsync/recovered/ keeps
        mass_change: Option<MassChangeView>,
        absent_roots: Vec<NodeId>,    // mount roots missing on disk
        ignored: u64,                 // items the ignore rules keep out (R16)
    }

### MountView

| Field | Meaning |
| --- | --- |
| `id` | The mount's id from Hearth (`MountId`). |
| `storage`, `epoch` | As Hearth last reported them. |
| `root_node` | The node of the mount's root entry. |
| `local_path` | Where the mount sits under the sync root (components). |
| `cursor` | The feed cursor the engine has durably applied, or none before the first complete listing. |
| `settled` | True when the last feed answer said `more: false`, no listing is in progress and no departed entry waits (contract 6.6 rule 7). The engine plans only from settled mounts. |
| `selected` | Whether the person chose to sync it (mounts with `prompt: ask` start unselected). |
| `perms` | The mount's rights bits (contract 5.2). |
| `owner_name` | The name to show for whoever a write there counts against (contract 4, `ownerName`). Never compared; the key `owner` is not shown. |
| `trash`, `versions` | As Hearth reported them. |
| `held_back` | True while Hearth says the mount's storage is down (503 `unavailable` naming it, R31): its transfers wait together, nothing of it changes on disk, and it is not listed as gone. |

### NodeView

A node is one file or folder the engine has linked. It carries up to three
pictures of that item. Absent means "this side does not have it".

| Field | Meaning |
| --- | --- |
| `node` | The engine's own id (`NodeId`); stable for the node's life, never reused within one database. |
| `mount` | The mount the node belongs to. |
| `remote` | `Option<RemoteView>`: what Hearth last reported (id, parent id, name, kind, size, etag, hash, exec, seq, mtime). |
| `local` | `Option<LocalView>`: what the engine last saw on disk (parent node, name bytes, kind, file id, size, mtime and ctime in ns, exec, hash if known). `hash` is `None` while the file is not yet hashed at rest. |
| `synced` | `Option<SyncedView>`: the base, the last state both sides agreed on (parent node, NFC name, kind, size, hash, the remote etag and local file id at that moment), and `checked`: for a file on Hearth's picture, `Checked::Hash` when Hearth's picture has a hash, `Checked::SizeAndEtagOnly` when it has none (R19: the download was verified by size and etag only, and the hash is the device's own); `None` for a folder or a file not on Hearth's picture. |
| `local_path` | The node's path under the sync root, by the local tree's parents, as name components (bytes), when the local picture exists. |
| `remote_path` | The node's path under the sync root by the remote tree (mount path plus names), when the remote picture exists and every parent is known. |
| `problem` | The problem kind if the node is listed as not syncable, else none. |

Names: `RemoteView.name` and `SyncedView.name` are NFC strings exactly as
Hearth holds them. `LocalView.name` is the bytes on disk (which may be NFD,
or not UTF-8 at all on Linux); `LocalView.name_key` is the comparison form
the engine uses on this volume (NFC, plus the volume's case rule:
NTFS's upper-case table, or Unicode's full folding on APFS;
`names::CaseRule`).

### OpView

`id` (`OpId`), `kind` (`OpKind`: Download, Upload, UploadNew, MoveLocal,
MoveRemote, DeleteLocal, RemoveLocalFolder, DeleteRemote,
DeleteRemoteFolder, MkdirLocal, MkdirRemote, ConflictAsideLocal,
ConflictAsideRemote), `node`, `state` (the durable point reached, as a
string for logs: `Planned`, `Transferring`, `Verified`, `Swapping`,
`Swapped`, `Finishing`, `Aborting`), `attempt`, `next_try` (ns or none).

Two states matter to a judge. A `Download` in `Swapping` or `Swapped`
is between its swap and the check of what it replaced: the replaced
file may be under `.hearthsync/tmp/<op id>`, the engine does nothing
else until the check is done, and the operation is in the journal for
as long as anything is under that name (R24). An `Upload` or
`UploadNew` in `Aborting` was given up after its session was started:
its only request is the session's abort, and its node is planned again
only after Hearth answered it (R26).

Every op that writes to Hearth exposes its condition in
`OpView.condition: Option<ConditionView>` (`IfMatch(etag)`,
`IfHash(hash)`, `IfNoneMatch`, `IfSeq(n)`, `UnchangedSince(cursor)`).
Writes to Hearth without a condition cannot be expressed in the core's
types; the field is there so a checker can compare the condition with
what the engine had seen (I3).

### ProblemView

`node` (if any), `path` (display form), `kind` (`ProblemKind`: for example
`NameNotHoldable`, `NameRefused`, `NameClash`, `ReadOnly`, `Locked`,
`Quota`, `Infected`, `HashMismatch`, `StillChanging`, `Ignored`,
`NotSelected`, `Symlink`, `Special`, `E2eeUnsupported`, `MountRootMissing`,
`KeptForIgnored`, `Recovered`), `reason` (free text for people; it
begins with the ruling's word where one names it: `other_name`,
`read_only_move`, `read_only_edit`, `no_longer_shared`, `engine_name`,
`kept_for_ignored`), `count`.

Which listing means what, since the rulings of 2026-11-25:

- `engine_name` (kind `NameNotHoldable`): an entry on Hearth that bears
  one of the engine's own names; never downloaded (R21). One on the
  device is not listed: it is in the `ignored` count.
- `kept_for_ignored` (kind `KeptForIgnored`): a folder that could not be
  removed because of what the device does not sync: on the device,
  ignored files remain in it (3.14); on Hearth, the folder was deleted
  on the device but holds entries the device does not sync, so it stays
  on Hearth and was made again on the device (R21). Listed while that
  lasts.
- `no_longer_shared` (kind `MountGone`): the folder of a mount that
  left, listed once, at the folder; what is in it is not listed (R6).
- kind `Recovered`: a file found under one of the engine's temporary
  names that no operation could examine any more (a crash and a lost
  database), or in an older engine's holding area, moved to
  `.hearthsync/recovered/` and never removed by the engine (R17, R24 (e),
  R52). Listed by its path there.
- kind `NoTrash`: never listed any more. The engine does not use the
  computer's trash (docs/decisions.md, 2026-12-06: outside storage is
  synced like any folder), and `Engine::remove_without_trash` is gone;
  the kind stays in the store's vocabulary until its rows are removed.
- kind `OtherVolume`: the item is on another volume than the engine's
  temporary folder (a volume mounted inside the root), and is left where
  it is (3.7).
- kind `Refused` on a node whose download or removal is between its swap
  and its check: the disk refuses a step of the check, which is being
  retried before anything else (R24).
- kind `Denied` (the model's `denied`): the device's file system refused
  the engine access to the item. Hearth's own refusals are `Refused`. A
  refused read is read again on the slow timer and on a read of its
  folder.
- `holds_listed` (kind `HoldsListed`): a folder Hearth deleted that stays
  on the device alone for an item in it that sync cannot take (R44): a
  path the disk denies, a symbolic link or special file, a name Hearth
  refuses or that clashes here, an item kept under its own name by R10 or
  R42, a folder itself kept so. The item keeps its own listing; the
  folder is never made again on Hearth, and goes once it is empty.
- `mount_place_taken` (kind `MountPlaceTaken`): a folder of the person's
  own, holding what they made, stands where a mount the device does not
  hold yet would go. It is never the mount's root: what the person made in
  it is not sent anywhere, and the mount is not made. What was synced
  already and moved into it is not cut off: an edit goes up to its entry,
  and what Hearth changes, moves or deletes is carried out there (R55), so
  no host may show the folder as left alone. Both the
  folder and the mount's root are listed, by the folder's path. Ends when
  the person moves or renames the folder away.
- `e2ee_required` (kind `E2eeRequired`, contract (p) and (q)): Hearth
  refused a plain folder at the top of the person's own files for their
  organisation's encryption policy. The reason is Hearth's own words. The
  folder stays on the device, listed once (what it holds is held by the
  listing), and is sent again once when the home mount's feed says the
  policy changed, or after a listing of the home mount (6.6 rule 10);
  never by a timer, a restart or a rename at the top of home. Moved into
  another folder it is no longer what the policy covers, and syncs.

### RecoveredView

`id`, `original_path` (where it was found: the temporary place, or the
place an older engine's holding area recorded), `path` (under
`.hearthsync/recovered/<date>/`), `hash` (when it could be read), `size`,
`at` (ns). The engine never removes such a file; when the person has
taken it away, the next start drops its record and listing, and after a
lost database a start records and lists what is there again.

### MassChangeView

When a run of the engine would remove more than
`Config::mass_change_count` files (100), the engine pauses with this
before the first of them: the files already removed in this run
(`removed_before`) and, per mount and side, the count and the first
paths of those the plan would remove now.
`Engine::approve_mass_change(token)` lets exactly those removals go on;
`Engine::keep_mass_change(token)` keeps the files: nothing is removed,
and each is made again on the side that lost it.

## 3. Facts the engine records for checkers

- `Engine::conflict_copies()`: every conflict copy the engine made, with
  the node it came from, the losing version's hash, and the name given.
  I9 counts these. `name` is the copy's file name alone, as given when
  it was made, never a path: the copy is in the folder its node (`copy`)
  is in, and may have been renamed, moved or removed by the person
  since. A client that shows it reads the node's present path, and falls
  back to the bare name when the node is gone.
- `.hearthsync/recovered/` (`recovered`) is the one place of the
  engine's own that keeps a content (I1, R52); what sync removes or
  replaces is in Hearth's versions or trash where the mount keeps them
  (the computer's trash is never used; `guarantees::WorldHashes::
  computer_trash` is always empty).
- `Observation::ops` shows intent written before effect (I11): an op
  appears before its first side effect and disappears in the transaction
  that changes the trees.

## 4. The guarantees as functions

`hearth_sync_core::guarantees` has one function per guarantee that can be
judged from a single observation plus the simulated world's own state. The
model's checkers call them after every step and add what needs a whole
trace (I1's history of saved hashes, I7's bound and quiescence, I13's
byte-identical logs). Each returns `Vec<Violation>`; empty means it holds.

| Guarantee | Function | Needs |
| --- | --- | --- |
| I1 | `i1_saved_bytes_present(saved, obs, world)` | the set of saved hashes the model keeps; `world` lists hashes present on disk, on Hearth (files, versions, trash) |
| I2 | `i2_no_unsynced_overwrite(before, after)` | two disk snapshots around one step and the observation before it |
| I3 | `i3_conditions_seen(obs, request)` | each write request the fake Hearth received, with the state the engine had seen |
| I4 | `i4_nothing_half_written(disk)` | a disk snapshot: no engine temp name outside `.hearthsync/tmp` except the documented beside-the-target form while its op exists |
| I5 | `i5_hashes_verified(disk, obs)` | a disk snapshot: every file the local tree records as synced has the hash recorded |
| I6 | `i6_no_deletion_from_missing_root(before, after, root_present)` | the observations either side of one step and whether the simulated root was present during it: no removal journalled and none stepped while it is missing; one journalled before it went may wait (E25) |
| I7 | (trace) the model counts steps and requests after faults stop |
| I8 | `i8_converged(obs)` | the observation alone, when the engine is idle; an unknown hash on Hearth is not a difference (R19: etag and size stand in); a node below a listed folder, on either side, is covered by that listing (`inside_listed`, E10) |
| I9 | `i9_conflict_copies(obs, copies)` | the conflict copy log |
| I10 | `i10_problems_listed(obs)` | the observation: every node not converged is listed with a reason |
| I11 | `i11_store_consistent(store)` | the store after a crash: parents exist and are folders, no cycles, unique name keys per folder, no orphan ops or transfers |
| I12 | (trace) the model deletes the store and checks I1 to I5 and I8 |
| I13 | (trace) the simulator compares logs of two runs |

## 5. What is deliberately not observable

How the planner chose an operation, the dirty set, and the order of the
scheduler's queue are internal and may change without notice. The model
must judge outcomes, never mirror the engine's reasoning.

## 6. What the rulings of 2026-11-27 change here

Written by the model's author, as the brief of that work asked; the
core's author changes the sections above when the engine follows (the
plan's 3.17, R50, R52, R53; contract changelog (j)). Until then the
sections above describe the engine as it is, and the simulator maps
them to the model's trace as docs/model-needs.md says.

The invariants, as the plan's section 2 now states them:

- I1. The engine removes or replaces a file on a device only when its
  content is the synced content of that entry, which Hearth has had
  (I2 keeps every other content), and at that moment the same bytes
  exist in at least one of: Hearth's current files; what Hearth's own
  write put into that entry's versions or trash when it left the
  current files (however long Hearth keeps it); the same device under
  another name; or the computer's own trash, where the engine puts the
  file whenever Hearth keeps nothing of what leaves (a replace on a
  mount without `versions`, a delete on a mount without `trash`, every
  removal reported `deleted`). Devices keep no copies of their own of
  what sync removes. A file waiting under a temporary name for its
  check is still on the device. Accepted (R52): a content changed on
  Hearth's backend behind its back, on a mount with versions, was never
  a version; and what Hearth's retention let go is gone.
- I2. The engine never overwrites a local file whose current content
  it has not recorded as synced. Before a replace (and, since R52,
  before a delete) it swaps the file to a temporary name, compares it
  with the synced tree, and keeps it as a conflict copy if it differs;
  only the synced content is then removed. The file waits under the
  temporary name only between the swap and that check (R24). The one
  place of the engine's own that keeps a content is
  `.hearthsync/recovered/`: what a crash and a lost database left in
  the temporary places, listed `recovered`, never removed.

What a checker then needs from an observation, in place of section 2's
`held` and `HeldView` (which R52 retires with the holding area, the
emptying pass and `PurgeBasis`):

- the contents under `.hearthsync/recovered/`, each with its
  `Recovered` problem;
- what the engine put in the computer's trash, with the original path
  the trash records (the platform layer's trash interface reports it;
  the simulator's simulated trash holds it);
- a `NoTrash` problem kind (code `no_trash`) for an item left where it
  is because the computer has no trash for its place, and the host's
  "Remove" for it;
- a `SwapInterrupted` problem kind (code `swap_interrupted`) for an
  item Hearth still has under a swap's transient name (R53);
- Hearth's entry id with every node's synced and remote picture (both
  are there: `RemoteView.id`, and the node's remote id for its synced
  row) and with every request the simulated server logs (R50).
