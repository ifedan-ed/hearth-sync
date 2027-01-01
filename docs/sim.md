# The simulator

`crates/sim` runs the real engine (`crates/core`, unchanged) against a
simulated disk, network, clock and Hearth, drives it with scenarios that
include crashes and faults at numbered points, and judges every step. It
is layer 3 of the plan (Hearth repository, docs/sync.md 7.3), where "no
room for errors" is earned: one thread, no real time, so a seed is a
complete description of a run and any failure replays exactly.

## How a run goes

1. The world is built from the scenario's header: Hearth with a home
   mount and the shares named, and per device a disk of the volume kind
   named, a network link, a clock in the device's time zone, and an engine
   on an empty in-memory state database.
2. The ops are played in order. Between two ops the engines take a number
   of steps the seed chooses (or up to `run n`, fewer when no device
   has work left), one device at a time,
   the device chosen by the seed; so a person acts at any moment, also in
   the middle of a transfer.
3. Every engine step is judged: I1, I2, I3, I5 and I6 by the world's
   judge, I4 and I6 by the engine's own functions, I11 after every crash.
   The step in which a process dies or the power is cut is judged like any
   other, with the disk as the cut left it, and so is the first step after
   a deleted database.
4. At `settle` (and at the end of every scenario) standing conditions are
   lifted: the network returns, the root comes back, space is freed,
   denied paths open, Hearth serves again. Numbered faults are not
   cleared: one that has not happened yet happens while settling. The
   A root that comes back (here or by `root-back`) is told to its
   engine as a host whose watcher was not watching tells it:
   `WatcherOverflow`, and the engine scans everything. The
   engines then run until each is quiet: idle, and Hearth's wait has
   nothing new. Then I2's bound and I7 to I10 are judged, every disk is
   compared with Hearth, and quiet is checked: four more steps of each
   engine may make no request but the wait (and an ack per mount, R25) and change nothing on disk.
5. Hearth takes a backup at every settle (what `admin restore` restores).
6. At the end every numbered fault is counted as armed and as having
   happened or not. In a named scenario a fault that never happened is a
   finding (`scenario[Run]`): a scenario written to meet a power cut must
   meet it. In a generated scenario, which arms faults blindly, they are
   counted and the counts printed with the set.

A run stops at its first finding: that is what is shrunk, archived and
replayed.

An engine is told nothing the scenario does not say (plan 3.17, R25):
settling tells it that the network changed only when its network came
back; `fault "<device>" network-change` is the word for a change with
nothing else. A `confirm` is the person saying "go on": it answers the
device's present pause and every pause it comes to up to the end of the
next settle (a scenario writes it on the line after the act that will
make the engine pause, and one act can make it pause once per mount and
side). Each pause is still checked: that it is due, and that the engine
does nothing while it stands; and an engine that pauses more often under
one confirmation than once per mount and side is found (`pause[World]`).

## What is modelled

### The disk (`disk.rs`, `volume.rs`)

- Names by the volume's rules, written from the operating systems'
  documented behaviour, not from the engine's name code: ext4 (case
  sensitive, bytes as given), APFS (case insensitive, normalisation
  insensitive, preserving), HFS+ (as APFS, stores names decomposed, its
  255 UTF-16 units counted in that form), NTFS
  and FAT (case insensitive by an upper-case table, no normalisation,
  Windows' refused characters, trailing dots and spaces, device names),
  and NFS (an ext4 server's names through an NFS mount, without birth
  times). The engine is given what its own set-up probe
  (`hearth_sync_core::volume::probe`) measures when it asks its questions
  of a fresh simulated disk of the device's kind (`probe::sim_volume`),
  so the simulated volume reaches the engine only through the probe, as
  a real disk does; a kind the probe misreads or the engine refuses
  stops the run at set-up, named.
- File ids that stay with an item across renames; on ext4 and NFS a
  freed number is given to the next new item, and `fault reuse-number`
  gives the next new item the number removed last on any volume.
- A birth time per item (`Meta::birth_ns`, plan 3.4 rule 3, E36): set by
  the device's clock when the item is made, kept across renames, new for
  a new item also on a reused number; shown on every volume but NFS
  (`VolumeKind::has_birth_times`). The world judges a folder the person
  moved and whose entry the engine deleted on Hearth (E36's rule) only
  where birth times exist, across mounts too: inside the primary store a
  person's move between home and a share is one move by id with both
  epochs (the lead's ruling); into or out of an `external` or `remote`
  mount it is a copy and a delete (below, "Storage outside the primary
  store"); the model judges an NFS run too, with its own `nfs` volume
  (model-fix 3f54258), and `admin share-perms` is its `SharePerms` step.
- Durability as a directory flush promises it and no more (the
  invariants at the top of `disk.rs`): a change of names is certain to
  survive only after `sync_dir` of a folder that gains or loses a name by
  it (for a rename the folder the name arrives in, which is the flush
  the plan's 3.7 asks for in step 6; for an exchange either folder);
  `sync_file` makes that file's bytes and times certain and no name. A
  rename is kept or lost whole. A power cut keeps or loses each
  unflushed change in one of two patterns the seed picks: as a journal
  would (a prefix of the name changes, per file a prefix of its writes)
  or scattered (each by itself, so a later rename survives an earlier
  unrelated one and a lost write under a kept later one leaves zeros), a
  lost write possibly torn. A change never survives one it stands on. A
  killed process (not a power cut) keeps everything. This is harsher
  than ext4 in practice and is meant to be: an engine correct here is
  correct there.
  The lead's ruling on E28 (2026-11-27) keeps it so: a rename across
  folders lasts only once the folder it arrives in is flushed; a flush
  of the folder it left is not enough, and the engine flushes the
  arrival folder of every such rename. A removal, of a file or of an
  emptied folder, is a change of names like the others: a power cut
  undoes it until the folder it left is flushed (core-fix's ruling 3:
  `Fs::sync_dir` makes a removal durable).
- A person's act is durable at once with the folders leading to it, and
  flushes nothing of the engine's.
- A rename moves the item's change time. Every item remembers whether it
  was ever at a real name, which is how a replaced file waiting in the
  engine's temp place is told from a download in progress.
- Faults at numbered calls, each happening once: the process dies; the
  power is cut; the disk is full from a write on; a read returning other
  bytes than were written; a file changing between two reads of it.
  Standing: permission denied below a path; a place that may be read and
  not written (`Fs::may_write_in` answers from it and from the denials);
  a file in use by another program; the root missing, replaced by an empty folder without the
  marker (both a power cut for the disk that was there), or answered by
  another volume with the same files.
- The disk's own contract: the engine may take a file away only from its
  temporary places, by `remove_temp` (unlinked) or
  `move_to_system_trash` (into the computer's trash); a call on any
  other path, or a trash call naming an engine path as the file's
  original place, is recorded as a breach of I1. There is no holding
  area (R52).
- The computer's trash (R52), kept per device outside the sync root, as
  the freedesktop.org trash does it on Linux: `move_to_system_trash`
  renames the examined file from its temporary name into the trash,
  which records the file's real original path; it is durable on return
  (the file in the trash, its removal from the temporary name flushed
  with what that stands on), and nothing ever leaves the trash in a run.
  A death inside the call leaves the file at its temporary name or in
  the trash, by the call's number. The switch "no trash", for the whole
  volume (`fault "<d>" no-trash`, the model's word) or below a place
  (`fault "<d>" no-trash "<path>"`), makes the call answer `NoTrash` and
  move nothing; `settle` does not lift it. The trash's bytes are on the
  root's volume and count as used.
- Every item remembers whether the act that put it at its present name
  was a person's or the engine's, so a person's own file at an engine
  name (`n1.hearthtmp`, or anything below a folder a person so named) is
  told from the engine's temporary files (`persons_at_engine_name`; the
  lead's ruling MQ5).

### Hearth (`hearth/`)

Built from docs/sync-api.md alone (version 1, the text with its changelog
entries 2026-11-25 (f), 2026-11-26 (g), 2026-11-27 (l) and 2026-11-28 (m), at Hearth 8cf3ad8e for (m) and
3f54cc69; the table "The rulings R20 to
R41" below says item by item what is built), section by section: discovery, mounts and their tag, the
feed with numbers per storage, markers decided when the change is made
(one per departing entry; a move inside a mount leaves a marker that is
delivered only if the entry has left the mount when the feed is read),
`list` on every folder a move or restore ever placed, pages that carry the
folders above their entries and what moved inside the mount before their
end (changelog (y) and (bb)),
`rootSize` on every listing,
paging that never ends between equal numbers, cursors sealed and expiring
by retention, epoch, `ahead` and `invalid`; listings paged by id; one
entry; wait; ranged reads on `If-Match`; conditional writes with the
refusal bodies of 8.4; the no-change write; moves keeping ids, also
between mounts; trash and versions; upload sessions with per-chunk and
whole hashes, a finish that may answer 202 and repeats its answer, expiry
from last activity, and a restart that reopens a finishing session; the
hash check; name refusals of section 13; quota; refusals by path (a lock,
the virus scanner); rights per mount, taken back and given with the tag;
a restore from the last backup with new epochs and the id sequence moved
on; a database put back by hand, served as it is until the restore guard
finds it; a rebuilt instance, with the same files or empty; shares
arriving, leaving, moved, and their top folder renamed by the owner; a
storage that is down; files changed, removed or changed in kind behind
Hearth's back, and the hashing job. The mounts tag is derived from the
mounts answer.

The limits it announces are small on purpose (16 KiB a request, 1 to
8 KiB chunks), and the devices' settings match (`run::sim_config`), so
files of a few kilobytes take the paths a 10 GB file takes. `pageMax` is
the run's own, chosen by the seed from 2, 3, 5, 8 and 16
(`hearth::PAGE_MAX_CHOICES`): the feed and the listings end pages with
`more: true` in most runs, a page can end between two changes of one
number, and a crash or a change falls between two pages (review N4;
before, 1000 meant no run ever had a second page).

A restore the guard never finds (`admin restore-unseen`: a backup under a
minute old restored after a crash, a machine put back from an image,
contract 6.8) serves the old lineage for good, so an id or a number may
be given twice and stay so (review N10). The server counts every id it
gives a second time (`Hearth::ids_reused`) and keeps the epochs a
restore replaced, for the `expect` words below.

### Storage outside the primary store (`hearth/outside.rs`)

A mount line may say `kind=external` or `kind=remote` (the contract
treats the two alike in every rule): `mount "Ext" kind=external
trash=no versions=no perms=31 at-start=yes`; the reader refuses such a
mount with a trash or versions (4; R52: "neither versions nor trash").
From docs/sync-api.md:

- The mounts answer says `prompt: ask` (4): the engine syncs it only
  once the person says yes, `"<device>" allow-mount "<path>"`
  (`Engine::select_mount`). Until then a settled point does not compare
  it for that device; a lost database forgets the yes.
- A mount moved by the person (contract (o); the model's word with its
  third review): `admin mount-move "<mount>" "<to>"`, the mount named by
  the scenario's name, moves it to `to` in home's root, keeping its id,
  storage, root and contents; a taken place, a refused name or a place
  inside a folder changes nothing. The web's rename of a mount's top is
  the same move (`Hearth::mount_move`, `web_rename`). `share-arrive` and
  `share-leave` name a mount by the scenario's name too, wherever it sits.
  The trace's `MountView::id` is the mount's `id`, `storage` and `root`
  together.
- An organisation's encryption policy (contract (p), Hearth 4a7f1208; the
  simulator's reference is now 904d7d83, through (s); `CONTRACT` moves with the engine at the merge):
  under `admin e2ee-required on`, `POST /sync/folders` directly in the
  person's home root is 403 `e2ee_required` and makes nothing; a folder
  inside another, at a share's top, or moved to the top (9.5) is not
  refused (`Hearth::e2ee_required`, `hearth::tests::e2ee_required_*`).
  The web refuses its own plain top folder alike: the lead's ruling,
  from Hearth's O4 (2c34aab2), which refuses a plain top folder by the
  web, WebDAV and this API alike (the contract names this API and
  WebDAV). The listing judge takes `e2ee_required` as true only of a
  folder on the device at the top of home that Hearth lacks, while the
  policy stands (review P2), and any listing below such a folder as
  untrue (it is listed once, as the folder). `admin e2ee-default` sets
  the value `default` (6.3), which refuses nothing and makes its own
  item (review P10); the model has no words for `default`, so those
  runs are judged by the world and the engine.
- The policy's feed item (contract (q), Hearth cf74324b, 6.3 and 6.6
  rule 10): whenever `admin e2ee-required` changes the value, the home
  storage's feed gets `{"policy": {"seq", "e2ee"}}` at its next number,
  delivered in the person's own home mount only, never in a share's;
  hello offers `policy-events` (`Hearth::set_e2ee_required`,
  `hearth::tests::a_policy_change_is_one_item_in_the_home_feed_only`).
  The world's I7 holds a device to rule 10: a folder refused
  `e2ee_required` is sent again at most once per `policy` item read and
  once per listing of the home mount after the first, and never without
  one (`Link::e2ee_send`; sabotage test
  `link::tests::a_refused_folder_sent_again_without_a_trigger_is_found`).
  Scenarios `world/e2ee-required/`: refused, kept and listed; lifted and
  synced after the item, with no send before it; set again before the
  device reads, no repeat; a listing of home retries once; the database
  cut at each of the first five commits of the settle that reads the
  item.
- A mount's name (contract (o), Hearth f6fb4f35): a mount's path is a
  name in the folder that holds it. A create, folder made, move, copy or
  upload into that folder under it is 409 `exists` with the mount's root
  as `details.entry`, and the web's doors refuse it too
  (`Hearth::name_holder`); names compare in NFC. An arriving share takes
  the first free numbered name ("Team (2)"); a mount found on a home
  entry's name is moved to one at Hearth's start. A move with `replace`
  onto a mount's name is 409 `exists` naming the mount's root, as any
  move there (o), not 412 (review P10). A web restore from the trash
  whose own name is held, by an entry or a mount, takes its restored name
  in the same folder (contracts (r) and (s), Hearth 904d7d83, section 4):
  `<stem> (restored YYYY-MM-DD HH.MM)<ext>`, the extension split for
  files only, from a last dot that is not the first character; if that
  name is held too it is refused 409 `exists` and changes nothing
  (`Hearth::web_restore`, `restored_name`). The minute is written in
  UTC, as (s) says; the world's clock makes it the same every run. A
  restore whose folder is gone is not simulated (the web refuses it
  here; (r) makes the folders again, and (s) refuses one that would be
  made under a mount's name with `details.entry`). The web's refusals
  reach no client in the simulator (a web act is carried out or not), so
  (s)'s `details.entry` on the web door has nothing to show here. `details.entry` is
  always given on a mount's 409: one person in the world, who may read
  every mount's root.
- Moves of the sync API into or out of it answer 409 `cross_storage`
  (9.5), and so does any copy touching it (9.6). The web app's own move
  across the edge is Hearth's copy with new ids and a removal (6.10:
  gone `deleted` where it left).
- Hearth learns of changes on the far side only by scanning (4,
  `prompt`): a backend act there (`admin backend-change`, `-edit`,
  `-delete`, `-retype`, `-rename`) waits, outside Hearth's database, for
  `admin scan` or the next settle, which scans first. A rename on the far
  side is found as a `deleted` marker and new entries.
- Its hashing job is off (18.2): what the scan finds has `hash: null`
  for good; files written through this API keep their hashes.
- Its owner is its storage key (4, `owner`).

The scenario text stays at the model's version 1, whose mounts are all
shares of the primary store; a scenario with an outside mount (and its
`allow-mount` and `admin scan`) is not given to the model (`model: not
judged`), and is judged by the world and the engine. The trace carries
each mount's kind (`MountView::kind`).

### The network (`link.rs`)

Per device, at numbered requests: reset before Hearth acts, stalled past
the timeout, the answer lost after Hearth acted, 429, 500 after acting,
503 `unavailable` and 503 `draining` before acting, the request reaching
Hearth twice, a download or an upload altered in flight, the process
killed at the request (half the time after Hearth acted). Standing:
offline; every request refused as signed out, revoked, a refused client,
a disabled account or an unsupported API version. A numbered fault that
cannot take effect at its request (the link is offline, another fault
took it) moves to the next request: none is lost without happening. The link also checks the instance id of every
answer against the last hello, as the HTTP client must.

### Time (`clock.rs`)

One world time that moves only when the runner moves it (a millisecond
per engine step, on to a near retry timer when an engine waits for one,
and by `wait <seconds>` for what waits for days: a trash's days,
an upload session's life, a page value's age, the hourly and six-hourly
timers); per device a skew (hours or years, either way) and a time zone,
and a monotonic clock (`Clock::monotonic_ns`, `boot_id`): the world's time
since the device's present boot, which no skew moves. `fault reboot <s>`
shuts the machine down cleanly (the disk flushed, the engine stopped
between steps and started again on its database), keeps it off for that
many seconds while the world goes on, and boots it again with a new boot
id and the monotonic clock from zero. A device's time on over its boots
(`SimClock::on_time_ns`) is what the world's R1 judge measures the quiet
day on, and the model's `DeviceView::on_time`; time off never counts.
People's saves sometimes carry modification times in the future, at
zero, or equal to the previous one; `touch` sets them on purpose.

### The state database (`store.rs`)

The core's `MemStore` behind a kill switch: once the process died in a
step, no further batch of that step commits. A power cut inside a commit
is the core's `fail_writes_after`.

The engine commits with `apply_unsynced` and makes its batches durable
with `sync` before it calls the disk or Hearth (docs/core-design.md, "The
durability boundary"). Every power cut (at a disk call, or inside a
commit) also cuts the database: of the batches applied since the last
`sync`, a random number survive, oldest first, and the rest are lost
(`SimStore::power_cut`, on the core's `MemStore::lose_unsynced`), as the
real store's write-ahead log loses only a suffix of its unflushed
commits. A killed process loses none of them. Nothing is drawn when no
batch waits, so an engine that keeps the boundary draws as before. An
engine that reached the outside with its batches not yet durable is then
caught by what the next start finds: a record of what it did on the disk
or Hearth gone, judged by I1, I2, I3 and I11 as any other.

The boundary itself is judged at every call, cut or not
(`BoundaryWatch`), by the lead's rule on grouping: one flush may cover a
group of outside calls only when each call's own intent row, and
anything its recovery depends on, is durable before that call. Two
judges ask it side by side (review 2026-12-01 P3, P4):

- The world's own (`boundary.rs`), written from the rule alone: the
  store wrapper records what each unsynced batch wrote (every row named,
  read against the store before and after the batch), and the simulator
  describes each call from its own disk and Hearth. A call that changes
  the outside depends on every waiting row about an item at a place it
  names, above one or below one; an operation's rows are read whole (its
  node, where it goes, every member of a swap with both places, its
  transfer's temporary file and session); a mount's row binds a call at
  its place and an acknowledgement of the feed; any other value of the
  root binds every changing call. Not depended on: a read, progress
  rows (a transfer row whose file and session a durable row names, an
  operation row changing only its attempt or retry time), the planner's
  bookkeeping (dirty marks, waits, listings, counts, problems), id
  counters. A breach is the world's I11.
- The core's test-kit witness (`MemStore::witness`), the engine author's
  encoding of the same rule. A breach is I11 by the engine's judge.

A call the two judge differently is a disagreement, printed with the
set's (`JUDGES DISAGREE`) and counted by `--disagreements-at-most`.
`not-durable-before-outside` with the witness silenced
(`not-durable-witness-off` in tools/mutants.py) is caught by the world's
judge alone.

A cut at a disk call meets the window between a commit and its `sync`
only where the engine broke the boundary, so `fault db-cut <n>` cuts the
power just after the n-th unsynced commit, before the sync: the database
then loses a random suffix of what waits (at least the last batch may
go). The generator draws it for half of its database faults, from a
stream of its own (generate.rs). The family `world/db-cut/after-commit-<n>`
cuts a settle that downloads, uploads, edits, renames and deletes at
each of its first 20 commits and asks that every content end where the
people put it. `fault power-cut-at-request <n>` cuts the power at the
n-th request, half the time after Hearth acted (review P8: the moment
Hearth has acted and the batch before may not yet be durable, which a
kill, keeping every batch, never meets); the family
`world/power-cut-at-request/request-<n>` cuts the same settle at each of
its first 24 requests, and the generator draws it for half its deaths
at a request. The sets print how many cuts took batches, in how many
runs.

## Not simulated, or not yet

- Overlapping mounts (two mounts on one storage) and mounts nested below
  a folder of home: every share is a top-level folder on its own storage.
  So of R30 the owner's rename or move of a shared top is simulated (the
  root entry changes, the mount does not), and an entry passing from one
  mount to another because a folder above a shared top moved is not.
- A mount whose root is a file, end-to-end encrypted folders, Photos'
  resumable door.
- Of outside storage: a far side that changes an entry between Hearth's
  scan and a read (Hearth answers from what it last saw); the generator
  makes no outside mounts yet (the model has no word for them), so only
  the named `world/outside-*` scenarios reach them.
- Waiting for the engine's types (its `MountInfo` and `Details`):
  `owner` and `ownerName` of a mount, and `details.owner` of a 507
  (R35); `details.mount` of the 503 a storage that is down answers (R31:
  the 503 is answered, without the mount's name). The moment the engine
  has the fields, the simulated server fills them (`hearth/mod.rs`,
  `mounts` and `unavailable_mount`).
- The token's rotation, `/sync/ack`, the event stream, the device grant
  and guests (R28, R32 to R34, R36): the engine's `Remote` has no such
  request; they are `crates/remote`'s and the server's.
- 9.5 `replace` (a move that takes an occupant's place) from a device:
  the engine's `MoveRequest` has no such field, so no device sends it.
  The simulated Hearth has the door (`Hearth::move_replacing`), tested on
  its own: onto a mount's top it is 403 `mount_root` (changelog (o)
  leaves it so), onto a file it takes the file's place under the
  occupant's condition (`hearth::tests::a_replacing_move_*`).
- A body cut in the middle of a read: through the engine's `Remote` a cut
  body is an error, which `fault drop` on a read already is; whether a
  half body can reach the engine is `crates/remote`'s to say.
- The `details` of section 14 that the engine's `Details` has no field
  for (`need`, `needed`, `free`, `expected`, `actual`, `limit`, `size`,
  `virus`, a 410's `epoch`), and 10.1's "keep the execute bit" on a
  session's replace (`UploadStart::exec` is a plain value).
- Quota counts the home storage only and counts its trash.
- Selective sync (the engine's `unselect`): no scenario word yet.
- Names that are not UTF-8: the scenario text cannot write them; the
  core's own tests and the corpus file cover them.
- Path length limits (260, 32,767), NTFS per-folder case sensitivity,
  ext4 casefold folders, 8.3 short names; a volume without the atomic
  exchange (FAT is refused as a sync root by default, plan 3.7, so the
  fallback rename has no run).
- Two saves within one world millisecond that keep size, modification
  time and change time alike (a person's save always carries the present
  time as change time).
- The real state database (`crates/store`): the core's in-memory store
  runs here, durable at each `apply` and `sync`, and losing a suffix of
  the `apply_unsynced` batches at a power cut, as the real one's settings
  promise (WAL; `FULL` and `NORMAL`).
- Parallel operations inside one engine (the engine runs one step at a
  time; parallel transfers are step 3).
- The wire: header names, JSON fields, etag quoting, 411, 428 for a
  missing condition. The engine talks to this Hearth through the typed
  `Remote` trait; the wire is `crates/remote`'s and the shared request
  scripts' (sync-api.md 17, 20.6), which are not written yet. Until they
  are, this server is checked by its table tests and by reading.
- Real file systems, real power loss, the three operating systems: layers
  5 and 6.

## The judges

Three, and a fourth voice for the run itself:

- `Engine`: the engine's own guarantee functions
  (`hearth_sync_core::guarantees`), fed with the simulated world. They
  compare the engine's account of itself, so they are a second opinion,
  never the only one. (`i10_problems_listed` reads the node's id out of
  another function's sentence: docs/sim-findings.md, O3.)
- `World`: the simulator's own judge (`judge.rs`), from the disk, Hearth
  and the requests. It reads the engine's observation only where the
  guarantee itself speaks of what the engine recorded, and no sentence
  anywhere.
- `Model`: the reference model's checkers (`model.rs`, feature `model`)
  on the trace of the run. A scenario with a word the model does not
  have is run without it; every set prints how many runs it judged.
- `Run`: the engine stopped with an error, or the scenario did not do
  what it says (a numbered fault that never happened, a pause nobody
  confirms, a scenario the model should read and cannot).

Rules of the judging that the review of 2026-11-27 asked for:

- The four quiet steps at a settled point are ordinary steps
  (`World::step`): faults falling into them happen and are counted, a
  crash there is a crash, and they are judged for I1 to I6 as well as
  for quiet; a pause there is I7 (N5).
- One item under two paths (docs/model-needs.md): a listed item whose
  device path differs from its Hearth path is compared through the pair,
  Hearth's subtree below the device's, and the listing excuses the item
  at its device path; two of Hearth's items compared at one device path
  are a finding (I8). Not for `SwapInterrupted`, whose device place
  Hearth holds for another item: it excuses both subtrees.
- A listing excuses its own item, and below it only what its kind names
  (`judge::excused_below`): the whole subtree for a name the other side
  cannot hold, a share that left (its folder alone is `MountGone`), a
  folder the device may not read; what is on the device only for a
  refusal of Hearth's (rights, quota, the scanner), so a download owed is
  never excused; nothing below for a lock or a folder kept for ignored
  items. `ReadOnly` is true only where the item's mount lacks a right
  and the item is there, on the device or on Hearth at one of the
  listing's paths (quick 20823: a listing of a file the person deleted
  is not so),
  `Quota` only where a quota refusal stood or the item's bytes would not
  fit now, `NameClash` only where another item, told by its file id on
  the device and its entry id on Hearth (never by path text), has the
  name (N2, N3).
- What the first reading of 2026-12-04 changed in the world's judge,
  each by a ruling, with a unit test and a regression (the commits are
  listed in docs/progress.md for the reviewer):
  a `Refused` listing whose reason begins `mount_root` is held to the
  ruling of 2026-12-02 (a folder the device knew as a present mount's,
  at another place than the mount has on Hearth), and compared through
  the pair; a folder the person newly makes is theirs whatever number
  the volume gives it (ext4 gives a freed number again), so
  `mount_places_kept` sees the folder made after a mount's folder was
  deleted; F keeps the folders above an empty folder another side made
  (E45); what `MountRootMissing` stands on is kept through a restore
  of Hearth and ends with a lost database or a confirmed replaced root
  (the ruling on quick 129); a departed mount's place stays one until
  a mount that left from it is back there, whatever other mount Hearth
  places there (Q3); a folder's delete is the person's also by the
  entry's place at the last settled point, the world's own record, not
  the engine's rows alone (E33's rule, the archived seed e59).
- What the delta review of 2026-12-04 tightened (B2, B3), and the
  rulings on quick 21045 and 21031: the world keeps, per mount, the
  folder the device held as that mount's own (seen at the mount's place
  at a settled point, before an operator's act, or when the person moves
  it; until the device's own record ends). A `mount_root` listing is
  true only of that folder and leaves nothing out: the folder and all in
  it are compared through the pair. `MountGone` where another mount is
  placed since is true only while the departed mount's own folder still
  stands there. While a folder of the person's holds a mount's place
  (`mount_place_taken`), the mount's own folder standing elsewhere is
  the device's end of the mount: compared with Hearth's mount by
  identity, and it must be listed; an item Hearth then has at that old
  name, listed `NameClash`, is left out on Hearth's side alone, by its
  entry. A folder's delete is the person's through the settled record
  only while the entry is still inside the folder the person took away
  on Hearth (R8's survivor is not), and the engine's own row counts only
  for an entry the world has no settled record of. A mass-change pause
  names only crossings: every named mount and side must be over the
  thresholds by the engine's numbers and by the world's own count
  (removed or replaced there since the last confirmation the engine
  took, less what that confirmation approved, plus the synced files that
  could still be, read from the disk and from Hearth). A confirmation
  restarts only the counts the world agrees with, and only once the
  engine acts on it: at the first file it then removes or replaces
  there. An engine that asks again for the same mount and side first did
  not take the approval, and the count stands.
- The world's rules on mounts by what the device was told (the lead,
  2026-12-04). A device is told of its mounts by the answer to `mounts`
  alone (an answer to `changes` or `wait` with a changed tag says that
  something changed, not which mount left). A present mount (as
  told) whose folder the device's person removed is listed
  `mount_root_missing` and its folder is not made again, until the
  device is told the mount left, its database is lost or a replaced
  root is confirmed; what the person puts at that place, a file or a
  folder, full or empty, is theirs and listed `mount_place_taken` (an
  empty folder becomes the root only of a mount that arrives or moves
  there). A removal counts only of the folder the device held as the
  mount's by its own record (a settled point, or the engine's row). The folder is looked for where the device holds it, also
  after Hearth moved the mount. No delete goes to Hearth inside a mount
  that had left by the last answer the device received.
- The world's rules on listings added on 2026-12-04. `name_not_holdable`
  is true also of an item held at another place than Hearth's whose
  folder above on Hearth the volume cannot hold. `kept_for_ignored` is
  true also where Hearth holds in the folder a name the device cannot
  hold, an engine name or the second of a name clash. Of the items at a
  name where `name_clash` listings stand, one at least is not itself
  listed `name_clash`: no pair holds each other up. A listing for a
  lock, a quota, an infection, a scanner that is down or another
  refusal is true when it is the last such refusal the device received
  for the item, until a write there goes through; a quota listing also
  from a 507 the device received for another upload of the same owner
  (R35); and one older than twice the slow timer's period with no new
  request is a finding (R46). An engine name is told as the volume
  compares names (`.hearthsync` at the root, `*.hearthtmp` anywhere).
  An item only Hearth has, listed with all below it, is left out by
  Hearth's own path also below a folder compared through a pair.
  `read_only` is true also by a `no_permission` refusal (403) the
  device received for the item, but only until the answer to `mounts`
  that must follow it: a 403 against the rights the device holds has
  the mounts read again, once, and from that answer the rights decide;
  a second 403 after that answer stands until a write there goes
  through. No timer bounds a `read_only` listing (R46); an item listed
  `read_only` where the mount gives every right, on a first 403 that
  no answer to `mounts` followed, is a finding (the lead's rule for the
  final set, 2026-12-05; docs/decisions.md of that day);
  `mount_place_taken` also of a person's file at a mount's place. I9
  leaves out a file a person made, copied or wrote under a name of a
  conflict copy's form.
- The model's adapter keeps, of two bases at one path, the row of the
  node that is leaving: the one whose entry left Hearth, or whose item
  left the device (quick 21099: a file made a folder while its delete
  still waited).
- The world's I7 carries what the run is stuck on in its outcome's path:
  `loop: <request> <path> <answer>` or `hang: <devices>`; the shrinker
  keeps only candidates stuck on the same (N7).
- Each judge is shown to be called by the runner, not only to work
  (tests/judges.rs, N37): a sabotage only that judge sees (`Sabotage`):
  a file removed as a process dies or after a lost database (I1, I2), an
  unsynced file moved unexamined into the computer's trash (I2), a listing nothing
  gives (I10), one losing version copied twice on Hearth (I9), a synced
  file's byte changed with its size and times kept (I5), a person's
  move put back on the device and on Hearth alike (the undone-move rule
  of I8), a synced file of an external mount taken off the disk without
  the computer's trash (R52 outside), and the delete of a file moved
  from home into an external mount sent before Hearth holds it there
  (`edge`: home's trash keeps the bytes, so I1 says nothing).

### Where each guarantee is checked

| | Engine's functions | World (`judge.rs`) | Model |
| --- | --- | --- | --- |
| I1 | | every step, the dying step and the first after a lost database included: a saved content that was on the device (at a real name, or under an engine name after having been at one) is still on it, among Hearth's files, versions or trash or in what Hearth's writes ever kept, or in the computer's trash (AGENTS.md I1 since R52); a content a device's write removed from Hearth for good is still on that device or in its computer's trash unless its person removed it there; a person's own file at an engine name is still on the device, unless an operation of the journal names its path (MQ5); the disk's own contract; R52: no file in `.hearthsync/` but the marker, the temporary places and `recovered/` (no copy kept) | every step; "the last copy everywhere", per entry |
| I2 | | every step: a content not recorded as synced stays at a real name, or waits under a temporary name (R24), never elsewhere in the engine's folder and never only in the computer's trash; at every settled point it is at a real name again | every step |
| I3 | `i3_condition_seen` at every conditional write (R27: "not the guarantee") | every write Hearth carried out: what it removed from Hearth's current files is the device's synced content for that entry, by the entry's id (R27), for every file of a deleted folder too; and the synced content of an entry changes only to one the device's disk and Hearth both had; every request: none asks to delete, move or replace a mount's root (Hearth's 403 `mount_root`), and none removes anything inside a mount whose folder that device's person deleted or made a file (the lead's ruling of 2026-12-02), except where the person made the folder again at the mount's place under the number it had on a volume without birth times (limits 1 and 2 of "A folder's identity", docs/core-design.md: the engine cannot tell it; the lead's rule for the final set, 2026-12-05, accepts either reading) | every write |
| I4 | every step: a file at a real name holds a content that was whole somewhere | (Hearth is atomic by construction) | every step |
| I5 | | every step: a file recorded as synced and unchanged since (id, size, both times) holds the recorded content; every upload: the hash announced is the hash of the bytes the engine handed over | with I4 |
| I6 | every step: no delete in flight while the root is missing | every step: no delete sent while the root is missing, replaced or another volume's | while the root is missing |
| I7 | | the settle bound (20,000 steps), or sooner one request for one path answered the same way a thousand times in a row (a loop); four quiet steps after every settle; quiet after a network change at a settled point (R25); an error or pause in those steps | after each settled point |
| I8 | settle: the engine's three pictures | every step: a folder a device deletes on Hearth is at or below one its person took away since the last settled point (a delete, a rename's or move's old place, a change of kind; the lead's rule after E33: an empty folder counts too), and never one whose entry is an item the person moved and did not delete (the lead's ruling on E36: its file id is on a folder at a real name); settle: every disk against Hearth's tree; a person's move or rename on a device since the last settled point is not undone (the item back at its old place, by file id), unless somebody else may have moved it or a move was refused 403 (R18) | settle |
| I9 | settle: the engine's own conflict rows | settle, on Hearth's tree: no copy of a copy, no losing version copied twice, no copy equal to its file | settle |
| I10 | settle: derived from its I8 | settle: every listing is checked against the world by kind, and only a true one excuses its path from I8 (`MountRootMissing` is true only at the present place of a mount whose folder, one the device knew as the mount's, its person deleted or made a file since the device's history began: the lead's rulings after E56 and of 2026-12-02); a folder of the person's own holding something at a present mount's place, never known as the mount's, is listed `mount_place_taken` and nothing of it goes up (`mount_places_kept`, the lead's rulings on E49 and E62); neither listing is asked for where the person made the mount's folder again at its place under the number it had on a volume without birth times (limits 1 and 2 of "A folder's identity", docs/core-design.md; the lead's rule for the final set, 2026-12-05: converged or listed); every step: a person's own file at an engine name is not changed or moved by the engine, except into `recovered/` (MQ5; removed is I1) | settle and every step |
| I11 | store consistency after every crash and at settle | the dying step's I1, I2, I3, I5, I6 | no completed transfer redone |
| I12 | | the step after a deleted database is judged with nothing recorded as synced | no transfer of content both sides hold |
| I13 | | tests/determinism.rs, `hearth-sim determinism` | `check_i13` |
| pause | | a paused engine makes no request, changes nothing and stays paused (two steps after every pause); a mass-removal pause names something, and with what it says was removed before in the same run is over the engine's line (`Config::mass_change_count`), by the engine's own numbers. The world keeps no count of its own any more: the engine asks as Nextcloud's client does, once per run of more than the line (the engine's docs/decisions.md, 2026-12-06), and a run (from one rest of the engine to the next) is not something the world sees. R1's judge (a count per mount and side between two confirmations, its line, quiet day and approvals) is gone with the rule | a device paused at a settled point |
| edge | | every delete Hearth carries out of the half an item left when the person moved it into or out of an `external` or `remote` mount: each content it takes is already among Hearth's current files at the item's new place, by hash, when the delete was carried out (Hearth at the step's end, read back through the step's later writes: a step may send the delete before the copy) (9.5, plan 4.3: the copy first) | |
| R52 outside | | every step: an item last at a real name inside an `external` or `remote` mount that the engine takes off the disk is in the computer's trash by its own content (stricter than I1, which a copy elsewhere satisfies), unless the person pressed "Remove" | |
| F | | settle: a folder this device's person deleted (also by a retype or a rename into an ignored name) keeps on Hearth, by its entry wherever it now is, only what another side made, wrote, restored or moved into it since the last settled point, and the folders leading there (plan 3.5 F, R8; the lead's rule after E45); not judged where a refusal, a missing right, a listing or the person's own new item stands there | |
| exists | | after a new file's write refused 409 `exists`, no create, copy or upload start for that path before the device reads Hearth again (14: "8.5, else plan"; E43) | |
| R26 | | after a finish refused 404, 409 or 412, the abort of that session before the device's next write or other session for that path | |

### Every exception in front of a check

Each is at its check in `judge.rs` with its source. In short:

| Check | Exception | Allowed by |
| --- | --- | --- |
| I1, I2 | only contents a person made or Hearth held count; a file the engine made in its temp places and that never was at a real name is not the device's saved content | plan 2, "saved" |
| I1, I2 | a content another program replaced while the engine read the file | plan 7.3: the person's act |
| I1 | the content a backend act replaced behind Hearth's back on a mount with versions (it was never a version), whatever step removes it; the model allows it only to the download of what that act wrote | AGENTS.md I1's accepted risk; R52 |
| I1 | the content of an item listed `no_trash` that the person pressed "Remove" on, until the next settled point | 3.7, R52 |
| I1 (left Hearth for good) | the device's person removed or replaced that content there | plan 2: a person's own delete |
| I2 | the content waits under `.hearthsync/tmp/` or a `*.hearthtmp` name | R24 (a) to (c) |
| I2 | in `recovered/` after a crash and then a lost database, listed `recovered` | R24 (e), R17, R52 |
| I2 at settle | the content is on Hearth, or the person removed it | the conflict copy synced and was then removed by a person |
| I3 | a write that leaves the content as it was | it removes nothing |
| I3 | a folder's move | R27: the server's `ifSeq` is the guard |
| I5 | the file changed since it was recorded (the change time shows it) | plan 7.3, "equal across a content change" |
| I7 | requests named `wait`, and one `ack` per mount at each settled point | R25 |
| I7, settle | a timer more than ten minutes ahead is not waited for, unless the watcher missed a change (then the six-hourly scan is) | 3.10: the longest backoff is five minutes |
| I8 | a path a true listing covers, with what is below it | I10 |
| I8 | an item kept under its old name is compared under it | R10 |
| I8 | names the ignore rules match | R16 |
| I8, I10 | a listing of a kind that passes on its own excuses nothing | docs/model-needs.md, `transient` |
| settle | a paused device is not compared; the unanswered pause is the scenario's defect (`scenario[Run]`) | 3.11, R1: pausing is right |

Not judged by the world, and why: that the engine's reason for a listing
is the right one of its kind (the observation carries the kind and a
sentence, no code: O1 in docs/sim-findings.md); "left untouched" of I10
item by item (I1 and I2 guard the bytes; the model checks the item). R24
(a) is judged from the temporary file's name, which carries its
operation's number, against the operations of the observation.

A finding by the model that the others do not make, or the reverse, is
reported with the set (`JUDGES DISAGREE`), and so is a call the two
judges of the durability boundary judge differently.

Where each judge lives (review P12): `judge.rs` (the settled point's
and every step's world rules, listings, I1, I2, I8, I9, I10, F, edge,
R52); `run.rs` (a person's move undone, on a device and in the web app;
I7's settle bound and quiet steps; the pause); `link.rs` (I3, I5's
announcements, rule 10's retries); `store.rs` and `boundary.rs` (I11's
boundary, both judges).

Since review 2026-12-01:

- `e2ee_required` (P2) is true only of a folder on the device directly
  in home's root that Hearth lacks, while the policy `required` stands;
  it excuses that folder and what the device holds below it only.
- R-E2EE-MOVE (P11): a synced item the device moved into a refused top
  folder excuses Hearth's side at its old place only, and only while
  the entry there is the item's own (by entry id); a world rule holds
  that entry where it was while the item waits, unless somebody else
  acted there.
- Web moves (P7): an entry the person moved in the web app since the
  last settled point is not back at its old place on Hearth at the next,
  by entry, unless a device's move, delete or retype or an operator's
  act may have moved it.
- Rule 10's retries (P9): a `policy` item or a later listing of home
  allows each held folder one send; allowances never add up, and lapse
  at the engine's next long wait.

## Scenarios

Plain text, the reference model's format (docs/model.md, "The scenario
format"), read and written here independently, plus the simulator's own
words, which the model does not know:

    "<device>" symlink <path> <target>
    "<device>" touch <path> zero|future|past
    admin unrefuse <path>
    admin new-instance
    admin quota <bytes>
    admin e2ee-required on|off              the organisation requires new top
                                            folders end to end encrypted
                                            (contract (p)), or no longer does
    admin e2ee-default                      the policy value `default` (6.3):
                                            refuses nothing
    admin backend-change <path> <content>
    admin hash-all
    fault "<device>" power-cut <n>          at the n-th disk call
    fault "<device>" store-cut <n>          inside the n-th database write
    fault "<device>" db-cut <n>             the power cut just after the n-th
                                            batch committed and not yet durable
                                            (`apply_unsynced`), before the next
                                            `sync` or call to the outside
    fault "<device>" kill-at-request <n>
    fault "<device>" power-cut-at-request <n>
                                            the power cut at the n-th request,
                                            half the time after Hearth acted
    fault "<device>" throttle|server-error|unavailable|duplicate <n>
    fault "<device>" bitrot <n>             the n-th local read
    fault "<device>" in-use <path>
    fault "<device>" deny-end <path>        the denial of `deny` at that path is lifted
                                            (a settle lifts every one; both are the
                                            model's `deny-end` in the trace)
    fault "<device>" in-use-end <path>      the program holding the file closes it
                                            (a settle closes every one; both are
                                            the model's `in-use-end` in the trace,
                                            and each refusal of the disk for a file
                                            in use is its `DiskRefused`)
    fault "<device>" read-only <path>       nothing at or below it may be changed,
                                            everything read (`Fs::may_write_in`
                                            answers false there); settle lifts it
    fault "<device>" reboot <seconds>       a clean shutdown, off that long, a new boot
    fault "<device>" reuse-number           the next item made takes the number
                                            of the item removed last
    fault "<device>" root-vanish-at <n>     the root goes at the n-th disk call,
                                            inside a step after its root check (a
                                            power cut for the disk; the step is
                                            judged against the unplugged volume);
                                            a root-back or a settle ends it unused
    fault "<device>" edit-after-rename <n> <content>
                                            right after the engine's n-th move
                                            of a file from a real name to one of
                                            its own places (rename or exchange),
                                            a program holding it open writes
                                            into it there; a settle ends it
                                            unused
    fault "<device>" watcher-overflow|watcher-miss
    fault "<device>" watcher-miss-entered   the next moved item: the folder it
                                            left is told, the one it entered not
    fault "<device>" scans-confirm          from here on the host tells every
                                            engine that only a full scan confirms
                                            an item gone, as the client's does
    fault "<device>" network-change         the host says the network changed
    fault "<device>" signed-out|revoked|client-refused|account-disabled|api-unsupported
    fault "<device>" served                 Hearth serves the device again
    fault "<device>" draining <n>           503 draining at the n-th request
    fault "<device>" corrupt-upload <n>     the n-th upload altered in flight
    fault "<device>" change-during-read <path> <content>
    fault "<device>" volume-changed         until root-back
    fault "<device>" restore-under-write    Hearth restored from its backup at
                                            the device's next request that
                                            carries the epoch header, built
                                            before the restore (contract (l));
                                            the end of the next settle ends
                                            it unused
    fault "<device>" no-trash <path>        no computer trash at or below the
                                            path, for the rest of the run (R52)
    web restore <path>                      from Hearth's trash
    admin new-instance empty
    admin restore-by-hand                   the backup without new epochs
    admin share-move <from> <to>
    admin share-perms <path> <bits>
    admin maintenance on|off
    wait <seconds>                          world time passes
    admin backend-delete <path>             removed behind Hearth's back (R37)
    admin backend-retype <path> <content>   a file found to be a folder, or the reverse
    admin storage-down <share path>         its storage is down ("" is home; R31)
    admin storage-up <share path>
    admin share-top-rename <share> <name>   the owner renames the shared top (R30)
    admin backend-rename <from> <to>        renamed on the storage behind Hearth's
                                            back: found as a removal and a new entry
    admin scan                              Hearth scans its outside storages
    admin legacy-name <mount path>          a folder under a present mount's
                                            name in the folder that holds it, as
                                            data from before contract (o); Hearth
                                            moves the mount off it at its next
                                            start (admin restart)
    "<device>" allow-mount <path>           the person says yes to syncing a
                                            mount Hearth said to ask about
    fault "<device>" crash-db-lost <n>      killed at the n-th disk call, the
                                            database lost before the restart
    fault "<device>" race edit|rename|move|delete|remake|remake-full <n> [then-scan]
    fault "<device>" place file|folder "<path>" <n>
    fault "<device>" place-at-copy file|folder "<path>"
    fault "<device>" after-crash <n> edit|remake|remake-full "<old>" "<new>"
                                            at the n-th step that starts with an
                                            operation in flight on an item of
                                            the disk, the person changes that
                                            item before the step; the watcher
                                            tells the engine after it
    admin restore-unseen                    the backup put back, never found
    run <n>                                 up to n engine steps here; fewer
                                            when no device has work left
    expect hearth <path> file <content>|folder|absent
    expect trash|no-trash <content>
    expect hearth-holds <content>           some current file on Hearth
    expect device "<device>" <path> file <content>|folder|absent
    expect device-holds "<device>" <content>
    expect computer-trash|not-computer-trash "<device>" <content>
    expect recovered|not-recovered "<device>" <content>
    expect engine-folder-clean "<device>"   only the root marker in .hearthsync/
    expect hearth-kept <content>            in what Hearth's writes kept
    expect listed "<device>" <path> <ProblemKind>
    expect lists-nothing "<device>"
    expect sent|never-sent "<device>" <request name>
    expect sent-in-round|never-sent-in-round "<device>" <request name>
                                            counted from the settled point
                                            before the last one
    expect paused "<device>" <word>         root, instance, mass_change,
                                            signed_out, client_refused,
                                            api_version
    expect hearth-ids-unique|hearth-id-reused
    expect epochs-renewed                   every storage's epoch differs from
                                            the one before the last restore

A race (review N35) is the one fault that puts a person's change between
the planning pass that made an operation and the step that carries it
out. People's acts otherwise come between steps and the watcher tells
the engine at once, so the engine always scans them before its next
operation; a real watcher is late. The seed picks which operation in
flight, the act is logged (`race ... on op <id>`) and recorded in the
model's trace as the person's own, and the watcher's word is held until
the operation has moved to another durable point or left, the step did no
work, or eight steps passed. `scenarios/races/` has one scenario per
removal and transfer path (local delete, folder removal, the download's
swap, upload, local move), and one where a rename before an upload's
finish meets a lost answer, so the repeated finish is answered after the
engine has seen the rename (`races/rename-before-finish-answer-lost`, the
end-to-end kill stage's case); the generator arms races of every kind,
in both orders.

`then-scan` is the other order, the one the kill stage met with nothing
lost on the way (the lead, on N35): the person's change is made, the
watcher's word is given at once, the engine's scan of the folder records
the change in the item's local picture, and only then does the raced
operation's step run (an upload planned for `P` finishing while the
local row already says `Q`). The engine chooses its own order of work,
so the runner watches for it (`then_scan_after_step`): the race counts
as happened (`race-then-scan`) only when the engine's picture of the item
changed while the operation was still at the point it was raced at; if
the operation moved on first, or nothing read the change within eight
steps, it did not happen, which a named scenario reports. Each scenario
of the two families comes in both orders (`races/upload-<kind>-<n>` and
`races/upload-<kind>-<n>-then-scan`, the same for downloads), and
tools/mutants.py requires `base-at-current-place` to be caught by one of
the `-then-scan` ones, besides `races/rename-before-finish-answer-lost`.
Two more families race the engine's local operations (2026-12-04, after
the engine's re-review found two data-loss paths in that window which
no seed had met). `races/local-<operation>-<kind>[-then-scan]`: the
person changes the item of Hearth's rename of a file or a folder, of a
share's move, of Hearth's delete of a file or an empty folder, or of a
conflict copy's rename, before the operation's step; `race remake-full`
is a remake whose new folder holds a file of the person's
(`private.txt`). `races/place-<operation>-<file|folder>[-<n>]`: `fault
"<device>" place file|folder "<path>" <n>` puts a file or an empty
folder of the person's at the name an operation is about to make an
item at (a folder made, a download landing, a rename arriving, a
share's folder made), before the n-th step with that operation in
flight. `fault "<device>" place-at-copy file|folder "<path>"` does the
same at the name the conflict copy of the file at that path is about to
get (`races/place-conflict-copy-*`): the engine chooses that name in
the step that makes the copy, so the runner works it out from the plan
(3.5.1) and the device's picture of the file. `races/crash-<operation>-
<kind>-<n>` cuts a local operation by a crash at each of its disk calls
(`fault crash <n>`) and has the person act on the item before the
restart's first step (`fault after-crash`: the item is at its old
place, at its new one, or at neither, between the operation's two
renames); no watcher tells the engine of it. `remake-full`, `place`,
More families of the same kind, each a table in generate.rs (2026-12-05):
`races/recrash-*` (a second crash inside the recovery from the first;
`after-crash <n>` names the death it follows), `races/pair-*` (a
folder's rename or delete with a transfer of a file in it in flight),
`races/two-*` (two devices change one item offline, one is cut by a
crash when it comes online), `<scene>-nfs|-ntfs|-apfs|-fat` (the local
race, place and seven crash families with Lap's volume changed; on nfs
`races/local-move-mount-remake[-then-scan]` carries no `expect` line:
its end is "converged or listed", either reading of the written limits,
held by the judges),
`races/rights-*` (a share made read-only under an operation, and
writable again twenty steps later with no time given for a retry; an
edit refused in flight, `rights-edit-6/7/8-back`, is up with nothing
listed), `races/rights-<rename|move>-refused-*` (a person's move
in a share refused 403 against the rights held, the rights back after
`k` steps: sent again where the mounts read finds them back; the lead's
ruling of 2026-12-05), `races/restore-*` (Hearth
restored under an operation), `races/late-answer-*` (a mass-change
pause answered after the plan changed), `races/full-*` (the disk full
at each write of an operation) and `races/clock-*` (the device's clock
moved between conflict copies of one file). A range in such a table
ends where the operation's cuts do: a numbered fault that never
happens is a finding in a named scenario.
`place-at-copy` and `after-crash` are for named scenarios; the
generator draws neither, so a seed's run is what it was.
The content a race saves is `c90000` for the scenario's first race,
`c90001` for its second, and so on (`scenario::race_content`).

In a named scenario every act must be carried out: one that finds
nothing to act on is a finding `scenario[Run]` at that act (review N25).
A generated scenario's acts are drawn blindly and only logged. It also
runs the engine the way the client does: every device's host tells its
engines that only a full scan confirms an item gone
(`RunConfig::scans_confirm`); a named scenario says so itself
(`fault "<device>" scans-confirm`).

An `expect` line is checked against the world at that point of the run
(no engine step is taken before it); one that does not hold is a finding
`expect[Run]`. The rulings' tests state their outcomes so.

`admin refuse <path> forbidden` takes the rights of the share holding the
path back to reading (rights are per mount, sync-api.md 5.2); in the home
mount it does nothing and says so in the log. The reader refuses any word,
device, refusal code or number it does not know.

Content tokens stand for bytes (`c0` is the empty file; about one token
in eight is larger than a one-request upload).

Where they come from:

- `crates/sim/scenarios/`: named scenarios. `nextcloud/` replicates the
  scenario classes of the Nextcloud desktop client's test suite (the
  ideas of its tests, named in each file's first line; no code), by
  class: engine, moves, conflicts, deletes, transfers, discovery,
  permissions, retry, journal, guards. `regressions/` holds that client's
  known failure classes (files deleted after a failed listing, zero-byte
  files, the invalid modification time breakage, sync loops, conflict
  copies of conflict copies) and the simulator's own former faults
  (`sim-*`). `rulings/` has the scenarios the rulings R20 to R41 ask of
  the simulator, each with its outcome as `expect` lines; two families
  of them are generated, one scenario per disk call the process dies at
  (`rulings/r24-window-crash-<n>`, `rulings/r24-window-double-fault-<n>`:
  `generate::ruling_scenarios`). `world/` has one scenario per part of the contract the
  simulated server and disk produce beyond those. `basic/` is the
  smallest smoke test.
- The nasty-names corpus (crates/core/corpus/nasty-names.txt, the one
  list every layer reads): every name made on Hearth and synced to every
  kind of volume, and every name made on each kind of volume and synced
  up (`generate::names_scenarios`).
- The simulator's generator (`generate.rs`): two to five devices (the
  plan's 7.3) on random volumes other than FAT, which is refused as a
  root by default (review N17),
  sometimes a share, people's changes on every side, names from the
  corpus and names the ignore rules match (so items are renamed into
  and out of ignored names: R21), and the world-level faults. From a
  stream of their own (`Gen::extra`, so a seed that draws neither is the
  scenario it was): in 15 runs of 100 a mount `Ext` of kind `external`
  or `remote` (with or without a trash and versions, R56; most devices' people allow it after
  the first settle, some never), which the people's moves cross like any
  folder, with its far side renamed behind Hearth's back and Hearth's
  scan in some rounds; and in 10 rounds of 100 a place on one device
  that may be read and not written (`fault read-only`).
- The reference model's generator (feature `model`): every other seed.

## Running

Every command goes through `ci/cargo.sh` (loadwait, 4 CPUs, core dumps
off). The feature `model` adds the second judge and the model's
scenarios.

    ci/cargo.sh test -p hearth-sync-sim --features model --release
    ci/cargo.sh run -p hearth-sync-sim --features model --release -- named --model --expect crates/sim/scenarios/known-failures.txt
    ci/cargo.sh run -p hearth-sync-sim --features model --release -- quick --model --shrink 0 --expect crates/sim/quick-expected.txt
    ci/cargo.sh run -p hearth-sync-sim --features model --release -- merge --model
    ci/cargo.sh run -p hearth-sync-sim --features model --release -- replay crates/sim/seeds/<file>.txt --model
    ci/cargo.sh run -p hearth-sync-sim --features model --release -- seeds 17 --model --from-model --tail 30
    ci/cargo.sh run -p hearth-sync-sim --features model --release -- determinism --count 50 --model
    tools/mutants.py                         the mutation check

`hearth-sim series <command> then <command> ...` runs several of these
in one process, each as if given alone (its own options; `--model` on
each that wants it), every one whatever the ones before found, and fails
if any failed: for a machine where each run waits its turn.

A readiness claim runs the quick set twice: seeds 0 to 199 against its
list, and a fresh range of at least 400 that the branch was never run on
(`quick --model --first <n> --count 400`), with every failure classed
(review 2026-12-01 P1: seeds tuned against for a week say little).

The sets and their budgets:

| Set | Where | Scenarios | Time on 4 cores |
| --- | --- | --- | --- |
| tests (`cargo test`) | every commit, Forgejo CI | the named corpus against its list, the archive, the judges' own tests, 12 seeds twice | minutes |
| quick | every commit, Forgejo CI, against its list | 200 seeds | minutes |
| merge | before a merge, by hand | 2,000 seeds | under an hour |
| nightly | GitHub, off until the quick set's list is empty | 100,000 seeds per job, seed range from the run number | hours |

Every set prints, beside its failures, how many runs the model judged
and had no words for, and how many numbered faults were armed and how
many happened. `--model-judged-at-least <n>` and `--disagreements-at-most
<n>` hold a set to those counts (review N12); CI's quick set pins both
at what this tree gives, so a change that takes runs away from the model
or makes the judges part fails, and lowering a pin is a commit of its
own with its reason.

## Expected failures: lists that only shrink

A run's result is its outcome: `pass`, or the kinds of its findings in
the order first found and the path of the first, for example
`I8[World]+I7[Model] @"Team/f"`. Three places pin outcomes:

- `crates/sim/scenarios/known-failures.txt`: named scenarios that fail
  for a written-up reason: `<name> <finding id> <outcome>`. The corpus
  test fails on a failure that is not listed, a listed scenario that
  fails with another outcome, one that passes, and a listed name that
  does not exist.
- `crates/sim/quick-expected.txt`: the same for the quick set's seeds
  (`seed-<n>`), checked by `quick --expect` in CI.
- `crates/sim/quick-expected-20400.txt`: the same for the fresh range
  20400 to 20799 of review 2026-12-01 P1, with the findings its seeds
  were classed under (`quick --model --first 20400 --count 400 --expect
  crates/sim/quick-expected-20400.txt`); not run in CI.
- `crates/sim/quick-expected-215000.txt`: the same for the ranges 215000 to
  218399 of the watcher's review (2026-12-22), run in parts by
  sim-final.yml.
- `crates/sim/quick-expected-231000.txt`: the same for the range 231000 to
  231399 (2027-01-01), run by sim-final.yml.
- `crates/sim/quick-expected-232000.txt`: the same for the range 232000 to
  232399 (2027-01-01), run by sim-final.yml.
- `crates/sim/seeds/*.txt`: an archived seed says `# status: open` with
  its `# outcome:`, or `# status: fixed`; the archive test fails on any
  other result. `# status: unreached` (with an `# unreached:` line) is a
  seed whose finding stands open but which no longer meets it, because
  the engine's pace changed (its requests and disk calls fall
  otherwise): it must pass, and the line says where the finding is
  carried now or that a scenario is wanted.

So a new failure cannot hide behind a known one, and a fixed fault takes
its line with it. A seed set is held to the lines of its own seeds
(`--first`, `--count`): a range may run in parts side by side, each part
against the whole range's list, and the parts together check every line
once; a listed seed inside a part that passes or was not run is still a
difference there. `--write-expected FILE` writes the list a run would
expect, keeping the finding ids of the list given with `--expect`; a
line with `?` has no write-up yet and must get one in
docs/sim-findings.md before it is committed.

## When something fails

The output names the seed, the outcome and the first finding. The failing
scenario is shrunk (runs of ops removed, devices and mounts dropped,
names made plain, fault positions moved first) while its first finding
keeps its guarantee and judge, replayed twice to prove the replay is
exact, and with `--archive DIR` saved there with the commit, its outcome
and `# status: open`. `hearth-sim replay <file>` prints its whole log.
With `--model`, a failed run's log ends with what the model's trace
holds at each step a model finding names and the twelve steps before
it (with `--model-trace` as well, at every step of the run, passed or
not: `hearth-sim replay --model --model-trace <file>`, the whole trace for
the model's author, whose own replay runs its stand-in, not the engine;
a shrunk quick seed replays as generated only with its `# status:` line): the event, what the step changed on Hearth (its tree, its entry
ids, what its writes kept) and on each device (disk, synced rows,
listings, temporary places, recovered, trash, pause, root). The model
counts steps its own way, so its step numbers are not lines of the log
above; these notes are how a finding is read.
A set given `--print-shrunk` prints each failure's shrunk text after its
results (for a run whose folder cannot be read afterwards).
When the fault is fixed, the file's status becomes `fixed` and it is a
regression test for ever (tests/archive.rs). `hearth-sim seeds <n>
--tail <k>` runs a seed and prints its findings, its scenario and the
last k telling lines of its log: what led to the first finding. A run
that does not settle says in its finding what it was busy with (the
request that repeats, or how its steps ended).

## The mutation check

On a volume without birth times the world accepts either reading of a
mount's folder made again under its number (the lead's rule for the
final set), so there the named scenes' `expect` lines are the outside
check of the written limits (`outside-check/nb-*`, held by the mutants
nb-old-name-not-known, for limits 2 and 4, and nb-empty-share-not-known).


`tools/mutants.py` applies small deliberate defects to scratch copies of
the engine. It first runs every named scenario and `MUTANT_SEEDS` seeds
on the unmutated tree and keeps each outcome as the baseline; a mutant is
caught only by a scenario whose outcome differs from the baseline's. The
results of the last run are in docs/sim-findings.md.

`MUTANT_CARGO` names the command that runs cargo in a copy (the default
is the copy's `ci/cargo.sh`; `cargo` is plain cargo). The check can be
shared out: `tools/mutants.py --baseline-to FILE` runs the unmutated
tree twice and keeps the baseline, `--baseline-from FILE NAME...` runs
mutants against it, `--list` names them. The workflow
`.github/workflows/sim-final.yml` (started by hand, or by a run copy of
the head as a branch `sim-run-<commit>`) does so, one mutant a runner,
beside a job that runs the rest of the final set and keeps its output.
A run copy reaches the public build copy only by the coordinator's
filtered mirror route (AGENTS.md, "The public build copy"): it is never
pushed there as it is, and helpers push nothing there. A kept baseline
names the commit it was made on in its first line, and a run on another
commit refuses it.

## Adding a fault

1. Give it a word in `scenario.rs` (`Fault`, the parser, `op_text`; the
   round-trip test covers the text).
2. Make it happen where it happens: a numbered call in `disk.rs`, a
   numbered request in `link.rs`, or a change of Hearth in `hearth/`.
3. Arm it in `run.rs` (`World::fault`). If it happens once at a numbered
   point, give it a word in `Fault::once` and report it in `take_fired`:
   it is then never cleared and must happen. If it is a standing
   condition, lift it in `settle`.
4. Have the generator use it (`generate.rs`), and add a named scenario
   that provokes it on purpose.
5. If the reference model has an equivalent, translate it in
   `model.rs` (`model_fault`); if not, name it in `no_words`.
6. Write it into this document.

## What reaches the model's trace

The model's adapter (`model.rs`) builds the trace docs/model-needs.md
asks for. What its author asked about, and what a reader of a trace
should know:

- Requests. `wait`, `changes`, `tree`, `mounts` are the model's own
  kinds. A download is `Download`; a one-request create or replace is an
  `Upload` and a `Write` (two steps, one request); a session's finish
  that makes the file is the same pair; a move, a delete and a folder
  made are a `Write`. Everything else is `Other(<name>)` with the
  request's name here: `hello`, `entry` (one entry, 6.5), `hashes-have`,
  `copy`'s source check aside (a copy is a `Write` that creates), and of
  an upload session `upload-start`, `upload-chunk`, `upload-status`,
  `upload-abort`, and a finish answered 202 or repeated after the file
  was made (`upload-finish`, no write). A join Hearth carries out after
  a 202 while the device is away is recorded at that moment as the
  device's `Upload` and `Write` with the outcome `AnswerLost` (Hearth
  acted; the device has not been told). The engine has no `ack` and no
  token rotation in its `Remote`, so `Ack` and `TokenRotation` never
  appear.
- So once settled, `hashes-have` and the session requests of a slow
  retry would be `Other`, which the model forbids there. No run reaches
  that today (a settle does not wait for the hourly retry). If one does,
  the right record is the model's to choose: this adapter can put the
  session's parts in as `EngineAction::Note`, as docs/model-needs.md
  offers. Nothing for the model to change now.
- The simulator's own scenario words:

  | Word | In the model's scenario | In the trace |
  | --- | --- | --- |
  | `admin backend-delete <path>` | the same | `Event::Admin(BackendDelete)`: nothing goes to the trash, nothing into `server.kept` |
  | `admin backend-retype <path> <content>` | the same | `Event::Admin(BackendRetype)` |
  | `admin backend-edit <path> <content>` (new bytes behind Hearth's back, hashed as the scanner finds them) | the same | `Event::Admin(BackendEdit)` |
  | `fault no-trash` | the same | `Event::Fault(NoTrash)`: the disk's trash refuses everything from then on |
  | `fault no-trash <path>` (a place without a trash) | the model has no words | the run is not judged by the model |
  | `remove <device> <path>` | the same | `Event::Remove`: pressed on the item listed `NoTrash` there (`Engine::remove_without_trash`); with no such listing a named scenario's `remove` is `scenario[Run]` |
  | `admin storage-down`, `storage-up` | left out | no event: nothing a snapshot shows changes |
  | `admin share-top-rename` | the same | `Event::Admin(ShareTopRename)` (the model's word since model-fix 26f1ec1; MQ3) |
  | `wait <seconds>` (one spelling for both readers) | the same | no event: the time in the next snapshot has moved (R1's quiet day) |
  | `confirm <device>` | the same | `Event::Confirm` at each pause it answers, which may be later than the line (a "go on" said before the pause waits for it); one that meets no pause up to the next settle is no event |
  | `fault power-cut`, `store-cut`, `db-cut`, `kill-at-request` | `fault crash` | `Event::Fault(Crash)` |
  | `fault crash-db-lost <n>` | `fault crash <n>`, `fault db-deleted` | `Event::Fault(Crash)` when armed, `Event::Fault(DbDeleted)` when the database is lost |
  | `fault throttle`, `unavailable`, `draining` | `fault drop` | `Event::Fault(Drop)` |
  | `fault server-error` | `fault lose-answer` | `Event::Fault(LoseAnswer)` |
  | `fault bitrot` | `fault corrupt` | `Event::Fault(Corrupt)` |
  | `fault deny <path>`, `deny-end <path>` | the same | `Event::Fault(Deny)`, `Event::Fault(DenyEnd)` (a settle records a `deny-end` for every denial it lifts; model-fix d4f7d64) |
  | `fault in-use <path>`, `in-use-end <path>` | the same | `Event::Fault(InUse)`, `Event::Fault(InUseEnd)` (a settle records an `in-use-end` for every file it closes); each refusal of the disk for that file is `EngineAction::DiskRefused`; on NTFS a folder holding such a file cannot be moved or removed either (the engine's NTFS ruling), and that refusal is `DiskRefused` at the folder, `in_use` (model-fix 7c9d85e) |
  | `fault root-vanish-at <n>` | the same | `Event::Fault(RootVanishAt)` when armed; where the root goes, an engine step of its own that sends no request (`SimEvent::RootWent`, `EngineAction::Note("the sync root went")`): the device as the step found it, but for its disk, now out of sight, and the engine's local picture as the step left it (I6 judges that picture across this step); placed after the step's requests sent while the root was there and before those sent after it (each request's record says which: `Logged::root_away`) |
  | `fault edit-after-rename <n> <content>` | the same | `Event::Fault(EditAfterRename)` when armed; the content in the device's `temporary` at the records of the engine step the program wrote it in, though that step put the file back at its name before it ended; that step is recorded in two, split at the write (`SimDisk::take_moment`): its records up to the write show the disk as the write left it, and the rest of the step is a record of its own, so no record holds two visible changes (quick 7015, 20139, 20383; `regressions/sim-a-programs-write-inside-a-swap-splits-the-step`) |
  | `fault network-change` | the same | `Event::Fault(NetworkChange)` |
  | `admin restore-by-hand` | `admin restore` | `Event::Admin(Restore)` where it is made, the epochs unchanged |
  | the guard's finding of a restore by hand (at a request or a restart, when it renews the epochs) | - | `SimEvent::RestoreFound`, the model's `Event::Admin(RestoreFound)` with Hearth as the finding left it; at a request it lands inside that device's engine step, the device shown as the step found it (the lead's ruling on MQ11) |
  | `fault restore-under-write` | the same | `Event::Fault(RestoreUnderWrite)` when armed; when it takes effect `Event::Admin(Restore)`, with Hearth as the restore left it, just before the request it landed under |
  | `fault duplicate`, `watcher-overflow`, `watcher-miss`, `watcher-miss-entered`, `scans-confirm` | left out | no event |
  | `fault reboot <s>` | left out | `EngineAction::Died` where the reboot stops the process (its restart is a new life: hello and the feed are a start-up's, R25); the time off shows as time passing without the device's `on_time` |
  | `fault reuse-number` | left out | no event: a reused number is the disk's own doing |
  | a device on NFS | the model's `nfs` (model-fix 3f54258): judged as any other, its checker accepting the readings the plan's limits leave open | judged |
  | `run <n>`, `expect ...` | left out | no event |
  | `admin backend-change`, `hash-all`; `symlink`, `touch`, `web restore`; `admin new-instance`, `quota`, `unrefuse`, `refuse ... forbidden`, `share-move`, `maintenance`; the faults that stop Hearth serving a device; `corrupt-upload`, `change-during-read`, `volume-changed`, `read-only` | the model has no words | the run is not judged by the model and is counted so |

- Two of these could be first-class in the model if its author wants
  them judged: `admin backend-change` with `hash-all` (a file's bytes
  changed behind Hearth's back, its hash unknown for a while: R19), and
  `fault watcher-miss` (a change the device learns of only by its next
  scan; today it is left out, so the model sees a person's act and a
  device that is slow to follow, which it allows).
- Steps. A request, a change on disk and a commit that only changes the
  engine's own state (`EngineAction::Note("commit")`) are each recorded
  with the engine's state after that step, and a request with Hearth as
  that request left it (`hearth::Picture`, taken by the link after each
  request when a recorder asks: an engine step's second request is not
  shown Hearth as its third left it). A join Hearth carries out for a
  session answered 202 is recorded, as its session's device's write, at
  the request during which it went on, before that request. A request is judged against
  the device as its engine step found it: the recorder is told when a
  step begins (`Recorder::step_begins`) and gives that view as
  `Step::held` to each request of the step whose snapshot before no
  longer shows it (a second request of the step, or one sent after the
  step committed; the lead's ruling MI3). A death is
  `EngineAction::Died`, after what the life that ended did in its last
  step and before a database lost with it (`crash-db-lost`). A run that
  passes a bound ends with `Event::Stuck`.
- The engine's local picture (`DeviceView::local_view`, model-fix
  396aae3): every node of the observation with a local picture whose
  parents reach the root, by its path under the sync root
  (`NodeView::local_path`), with the hash the engine recorded; read from
  the observation, never from the disk.
- Epochs (contract (l)). Every `Write` carries `epochs`, the
  `X-Hearth-Epoch` header the request carried as sent (`Logged::epochs`;
  a join after a 202 carries its finish's), never the engine's state; and
  every mount of a snapshot its storage's present `epoch`
  (`Picture::epochs`).
- Mass-change confirmations. The world restarts R1's count only for the
  crossings (mount, side, count) a confirmation answered
  (`Witness::mass_confirmed`). The model's `Event::Confirm` names the
  device alone; the crossings are in the snapshot it answers
  (`devices[name].pause_crossings`, MR2), filled by the adapter
  (`model::pause_crossings`) from the engine's `Observation::mass_change`,
  the view of the `PauseReason::MassChange` that `answer_pause` approves:
  each side in the model's word, each mount by its path on Hearth, an
  empty list while no mass-change pause stands. A crossing's `items` are
  the engine's examples, at most ten paths, not every item it counted:
  the observation carries no more. The model judges by side and mount.
- Entry ids (R50). Hearth's tree carries every entry's id (the server's
  entry number), and so do the device's view of Hearth (its nodes'
  remote ids) and its synced tree (the id its node last showed: the
  engine drops a node's remote picture when Hearth's entry leaves, before
  it settles the base; forgotten with a lost database). Every request
  about an entry names it (`Logged::entry`).
- Two bases at one path. The synced tree holds one row per path, but
  the engine may hold two bases there for a while: a node whose entry
  left Hearth (deleted or retyped) while its person moved the file away
  on the device, and the node of Hearth's new item at that path, made on
  the device before the old content's removal. The departed node's row
  is kept until that removal drops it, so I1 and I2 judge the removal as
  of synced content of the entry whose kept contents count (quick 20258,
  20335; `regressions/sim-a-departed-base-keeps-its-row-beside-a-new-item`).
- What Hearth kept (`server.kept`). The simulated server records per
  entry what its own writes put into versions (a replace on a mount
  with them) and the trash (each file a delete put there):
  `HearthState::kept`. Retention takes nothing out of the record, a
  restore puts back the backup's, an act behind Hearth's back adds
  nothing (`hearth::tests::what_hearths_writes_kept_is_recorded_per_entry`).
- A device's tree. What the disk holds, without `.hearthsync/` and the
  engine's temporary names; a person's own item at an engine name is
  shown unless an operation of the journal names its path (MQ5).
- A device's places (R52). `recovered` is what is under
  `.hearthsync/recovered/` (saved content only, as for `temporary`).
  `trash` is what entered the simulated computer's trash from this
  root, as (the original path it records, the content), read from the
  disk (`SimDisk::trash`); nothing ever leaves it. There is no holding
  area anywhere: a file the engine kept elsewhere in `.hearthsync/` is
  in no field, and the world's R52 judge finds it at its step.
- Listings. `ProblemKind` maps to the model's codes as
  docs/model-needs.md says, each on its side (`ListedAt`). Where the
  engine's reason begins with a documented word that is one of the
  model's codes (`engine_name`, `read_only_edit`, `read_only_move`,
  `read_only_create`), the code is the engine's word.

## The review of 2026-11-25: what was done about each finding

docs/reviews/2026-11-25-sim.md reviewed the simulator at ccf9a58. Per
finding: what was done, and the test that fails if it is undone. Unit
tests are named by module (`hearth::tests::...` is
crates/sim/src/hearth/tests.rs); scenarios are under
crates/sim/scenarios; "judges" is crates/sim/tests/judges.rs.

| Finding | What was done | Proved by |
| --- | --- | --- |
| 1 (blocking): an id given out twice after a restore | Ruled (R22). A restore with new epochs moves the id sequence on past every id any lineage was given; the one window in which an id can return is the contract's own (a database put back by hand, until the guard runs) | `hearth::tests::ids_are_never_given_out_twice_after_a_restore`, `before_the_guard_runs_an_id_and_a_number_can_be_given_again`; the archived seed `restore-then-mkdir-settles` |
| 2: a lock below a folder | A folder's move or delete is refused 423 for a lock anywhere below it | `hearth::tests::a_lock_below_a_folder_stops_the_folders_move_and_delete`; `world/lock-below-a-deleted-folder` |
| 3: a 202 never completing by itself | The join goes on with the server's next requests, whoever makes them, and is recorded as its device's write | `hearth::tests::a_join_answered_202_is_carried_out_while_the_client_is_away` |
| 4: numbers across storages | Ruled (R23): everything a move carries to another storage is numbered anew, consecutively | `hearth::tests::a_folder_moved_to_another_storage_is_numbered_anew_with_all_it_carries`; `rulings/r23-folder-moved-across-storages` |
| 5: `refuse forbidden` on one path | A right taken back is the share's `perms` lowered, with the tag; in home it does nothing and says so | `hearth::tests::a_right_taken_back_is_the_mounts_rights_and_tag_changing` |
| 6: parts never produced | Now produced: `ahead` and the answers that cannot be true (`admin restore-by-hand`); a restore from the trash (`web restore`); 401, 403, 400 and 503 for a device or the whole server (`fault signed-out` and its kin, `admin maintenance`, `fault draining`); a share moved, its rights changed; a rebuilt empty instance; a file changing while it is read; another volume at the root; an upload altered in flight; a month offline (`wait`). Not produced, and listed under "Not simulated": `prompt: ask`, a mount whose root is a file, a body cut in the middle, 9.5 `replace` | the scenarios of `world/`; `hearth::tests::a_restore_by_hand_answers_ahead_until_the_guard_finds_it`, `a_delete_is_one_marker_and_a_restore_from_the_trash_an_upsert_with_list`, `maintenance_answers_503_to_everything_and_changes_nothing`, `a_rebuilt_empty_instance_has_the_mounts_and_no_file` |
| 7: small leniencies | A `limit` outside 1 to `pageMax`, a wait without cursors or over `waitMax` are 422; a page value is tied to its mount, root and epoch; the line that did nothing is gone. Left, and listed under "Not simulated": the `details` the engine's type has no field for, the execute bit kept by a session's replace, quota counting home and its trash | `hearth::tests::a_page_never_ends_between_equal_numbers_and_limits_are_checked`, `a_listing_pages_by_id_and_a_page_value_belongs_to_its_listing`, `the_wait_answers_on_news_and_checks_its_arguments` |
| 8 (blocking): the dying step not judged | Every step is judged with the observation and files from before it, the step a process dies or the power is cut in and the first step after a lost database included | judges: `the_step_a_process_dies_in_is_judged`, `the_step_the_power_is_cut_in_is_judged`, `the_first_step_after_a_deleted_database_is_judged` (each removes a file in that step and must be found there) |
| 9: I2, I6, I9, I10 by the engine's word | The world's judge has its own: I2 with R24's window and bound; I6 from the requests sent while the root is not there; I9 from Hearth's tree; I10 by checking every listing against the world | judges: `an_unsynced_file_put_in_the_computers_trash_is_found` (was the holding area's, before R52); `judge::tests::the_swap_window_is_allowed_in_the_temporary_places_only`, `no_delete_is_sent_while_the_root_is_not_there`, `conflict_copies_are_judged_from_names_and_contents` |
| 10: every listing taken as true | Only a listing the world agrees with excuses its path from the comparison of trees; an untrue one is a finding (`I10[World]`) | the known failures of E1, E6 and E10 fail by exactly that judge (`scenarios/known-failures.txt`) |
| 11: the reason written by the adapter | Answered, not closed: the observation carries a kind and a sentence for people, no code, so the adapter still works the model's code out from the world (never from the sentence). What is asked of the engine is O1 in docs/sim-findings.md | - |
| 12: unjudged runs not counted | Every set prints how many runs the model judged and had no words for; a scenario the model should read and cannot is a finding (`model[Run]`) | the line "the model judged N runs and had no words for M" of every set |
| 13: I3 could hardly fail | Ruled (R27): what a request removes from Hearth must be the device's synced content for that entry, by id; the synced content changes only to one both sides had | `judge::tests::a_version_the_device_never_agreed_on_may_not_be_removed`, `what_leaves_hearth_for_good_must_be_on_the_device_or_the_persons_doing` |
| 14: the server checked by nothing | Table tests per section of the contract, from its own rules | `hearth::tests`, one group per section |
| 15: the holding area's exception too wide | The exception is narrowed to the plan's own limit: an entry of the holding area whose last copy on Hearth a person removed by emptying the trash. A content that left Hearth by a device's write, or behind Hearth's back, is never excused; a content saved again is no longer excused. (The first rework removed the exception whole, and could not see an emptied entry at all: it asked the disk about the removed file after the step that removed it) | Moot since R52 (no holding area): `judge::tests::a_removed_file_must_be_on_hearth_or_in_the_computers_trash`; `world/trash-emptied-after-a-delete`, `world/delete-on-a-mount-without-a-trash`, `rulings/r37-removed-behind-hearths-back` |
| 16: the power cut too kind | Names are durable only after `sync_dir` of a folder the change adds a name to or takes one from; a file's flush flushes that file; a person's save flushes nothing of the engine's; a vanishing root is a cut; changes are lost one by one in one of two patterns. One point of the review's fix is answered, not followed: it asked that a rename across folders need both folders flushed. A flush of the folder the name arrives in makes that entry durable on every file system that honours a directory flush, and it is the flush the plan's 3.7 asks for in step 6 ("Flush the folder", the target's, before the trees are committed); requiring the other folder too made a correctly flushed download vanish at a power cut, a fault of the simulator's, not the engine's. A rename here is durable with the flush of the folder it arrives in, and whole | `disk::tests::only_what_was_flushed_is_certain_to_survive_a_power_cut`, `a_rename_is_durable_once_the_folder_it_arrives_in_is_flushed`, `a_persons_save_does_not_flush_the_engines_changes`, `a_vanishing_root_is_a_power_cut_for_that_disk`, `unflushed_changes_are_lost_one_by_one_but_never_out_of_order` |
| 17a (blocking): an empty temp file as content `c0` | A file the engine made in its own places and that never was at a real name is nobody's saved content, for both judges | `regressions/sim-empty-download-is-not-a-held-copy`; `judge::tests::a_download_in_progress_is_not_saved_content` |
| 17b (blocking): settling poked settled engines | An engine is told nothing the scenario does not say (R25); a network change is an op, `fault network-change` | `regressions/sim-settling-twice-pokes-nobody`; `rulings/r25-network-change-at-a-settled-point` |
| 17c (blocking): an early `confirm` lost | A `confirm` answers the present pause or is kept for the next one up to the end of the next settle | judges: `a_confirmation_given_early_answers_the_pause_when_it_comes`; `regressions/sim-confirm-before-the-pause` |
| 18 (blocking): the findings did not match the replays | docs/sim-findings.md is rewritten from replays on this commit; E9 is closed as the simulated server's fault and its seed renamed | the archive test replays every seed against the outcome its file states |
| 19 (blocking): the quick set red and quiet | `quick --expect crates/sim/quick-expected.txt` fails on any seed that fails and is not listed, fails otherwise than listed, or passes though listed; CI runs it as a gate | `expected::tests::a_list_only_shrinks`; the CI step "Simulator, quick set" |
| 20: APFS and HFS+ by lower case | Simple case folding (final sigma, long s) | `volume::tests::names_as_each_volume_treats_them` |
| 21: small things the disk did not do | A rename moves the change time. Still not done, and listed: a volume without the atomic exchange; two saves in one millisecond with every time equal | `disk::tests::a_rename_moves_the_change_time_and_marks_a_real_name` |
| 22: time never moved far | `wait <seconds>`, used by the generator | `world/delete-on-a-mount-without-a-trash`, `world/offline-for-a-month`; `hearth::tests::a_restart_reopens_a_join_and_an_idle_session_expires` |
| 23: pedantic lints, module invariants | `clippy::pedantic` is on for this crate (its Cargo.toml), warnings are errors in CI; every module opens with its invariants | the CI step "Lints" |
| 24: unwraps and silent fallbacks | The reader refuses an unknown device, word, refusal code or number; the command line refuses a malformed option; an error or a pause in the quiet steps is a finding; a write past the volume's size is "no space" | `scenario::tests::the_reader_refuses_what_it_does_not_know` |
| 25, 26 (blocking): tests that pass without testing; a listed scenario failing any way | Lists of expected failures pin the outcome (the kinds of findings in order, and the first path); the corpus test and the archive test fail on a new failure, another failure, an unexpected pass and a listed name that was not run; the corpus test also demands a least number of scenarios | `expected::tests::a_list_only_shrinks`; tests/corpus.rs, tests/archive.rs |
| 27 (blocking): the unmutated engine "caught" | `hunt` compares every outcome with a baseline taken on the unmutated tree; tools/mutants.py runs the unmutated tree against its own baseline (it must be NOT CAUGHT) and reports for each mutant whether a guarantee meant for it caught it | the tool's own first line of results; docs/sim-findings.md, "The mutation check" |
| 28 (blocking): faults armed and never met | A numbered fault is never cleared and moves on while it cannot take effect; a named scenario whose fault never happened has a finding (`scenario[Run]`); every set counts faults armed and happened. The files the corpus calls big are now larger than one request (they were 713 bytes: no "chunked" scenario had ever sent a chunk) | judges: `a_fault_that_never_happens_is_found_in_a_named_scenario`, `a_fault_armed_before_settle_happens_while_settling`; the corpus test (every named scenario runs with `RunConfig::named`) |

## The rulings R20 to R41, and the contract's changelog (f) and (g)

What the simulated server and the judges do about each. "Nothing here"
means the ruling binds a part the engine reaches through no request of
its `Remote` (sign-in, tokens, events), or the real server's inside.

| Ruling | The simulated server | The judges and scenarios |
| --- | --- | --- |
| R20: the hash check answers for current files only | `/sync/hashes/have` looks at current files of the mount, never the trash or versions (`hearth::tests::the_hash_check_answers_within_the_mount_for_current_files_only`) | I1 (since R52): every content a device takes away is on Hearth, in what its writes kept, or in the computer's trash (`world/trash-emptied-after-a-delete`, `world/delete-on-a-mount-without-a-trash`) |
| R21: engine names, ignored names, renames into and out of them, no folder delete over what is not held | names are refused by section 13's rules only; `.hearthsync` and `*.hearthtmp` are ordinary names on Hearth | the comparison of trees leaves out what the ignore rules match on both sides (R16) and takes a true `KeptForIgnored`; I3 judges every file of a deleted folder against the synced tree (part 3); `rulings/r21a` to `r21e` state the five outcomes; the generator makes, renames into and renames out of ignored names |
| R22: ids and a restored server | part 1: ids are not given twice by a restore with new epochs; parts 3 and 4: `admin restore-by-hand` produces the 404 without a marker, the id given again and the cursor that is `ahead`; part 5: a mount's `id`, `storage` and `root` are in the mounts answer and its tag | `rulings/r22-restore-rollback`, `rulings/r29-restore-without-new-epochs` (nothing deleted, every content on both sides); I1 and I2 at every step; the archived seed `restore-then-mkdir-settles` |
| R23: numbers never cross storages | `commit_move`: new consecutive numbers for everything carried, `list` still set | `rulings/r23-folder-moved-across-storages` |
| R24: the swap window | - | I2: (a) and (c) the waiting content is under a temporary name an operation of the journal names, never elsewhere in the engine's folder; (b) and (d) no request while a window is open, also after a restart; (e) at a settled point it is at a real name, or after the double fault in `recovered/` and listed `recovered`. `rulings/r24-window-offline`, the families `r24-window-crash-<n>` and `r24-window-double-fault-<n>` |
| R25: what a settled device sends | F11: a cursor returned with `more: false` stands at the storage's head, and the wait stays silent for it (`hearth::tests::the_wait_answers_on_news_and_checks_its_arguments`) | I7: four quiet steps after every settle, and after `fault network-change` at a settled point, may send the wait and nothing else; the runner sends no event the scenario does not name |
| R26: a refused finish | the session stays open (removed after `infected`), the next finish is judged afresh, only success is remembered (`hearth::tests::a_refused_finish_is_judged_afresh_the_next_time`) | `R26[World]`: the abort before the next request for that path; `rulings/r26-refused-finish-is-aborted` |
| R27: I3 for a judge | every write is logged with what it removed from Hearth's current files, by entry id, and only when Hearth carried it out | I3, both rules (above) |
| R28: the token switch | nothing here | - |
| R29: finding a restore | `admin restore` is the playbook's (new epochs before the server answers); `admin restore-by-hand` is served as it is until the guard runs: at a restart, or 60 seconds after the put-back | settling waits out the guard's minute; `rulings/r29-restore-without-new-epochs`; `hearth::tests::a_restore_by_hand_answers_ahead_until_the_guard_finds_it` |
| R30: one answer, one instant | every answer is computed in one call on one thread; `admin share-top-rename` is the owner renaming or moving the shared top | `rulings/r30-owner-renames-a-shared-top`; `hearth::tests::the_owner_renaming_a_shares_top_changes_no_mount_and_loses_no_change` |
| R31: a mount that is gone, one that is down | a mount leaves the list only by `admin share-leave`; `admin storage-down` keeps the mount and its tag and answers 503 `unavailable` to reading and writing contents; home is in every answer | `rulings/r31-storage-down-during-transfers`; `hearth::tests::a_storage_that_is_down_keeps_its_mount_and_refuses_contents`. Waiting: `details.mount` |
| R32: `device_revoked` | `fault signed-out` (401 `unauthorized`) and `fault revoked` (401 `device_revoked`), both until `served` | `world/not-served-signed-out`, `world/not-served-revoked`: nothing changes on disk while refused (the pause's judge) |
| R33, R34: typing the code, guests | nothing here | - |
| R35: `owner` | waiting for the engine's `MountInfo` | - |
| R36: events | nothing here: the runner wakes a quiet device when Hearth changed, as an open wait would | - |
| R37: a change of kind, a removal behind Hearth's back | `admin backend-retype` (a `deleted` marker, then a new id, consecutive numbers); `admin backend-delete` (`deleted`, also where there is a trash) | `rulings/r37-removed-behind-hearths-back` (the copy is in the computer's trash, R52), `rulings/r37-kind-changed-behind-hearths-back`; I1 |
| R53: a circle of names carried through on Hearth by one transient name | nothing here: three ordinary moves by id with their conditions | every step: no base this device records has the name its own swaps give (` (swap <device>, `), unless its history was lost (a lost database, a restored or rebuilt Hearth: point 6); `SwapInterrupted` is true only where Hearth has the item's entry under this device's transient name and the item's place on the device is held on Hearth (once it is free the engine moves it there); at a settled point every such name on Hearth is listed so (R15 as point 7 amends it, judge `R15`); a member of a circle waits with the refusal any member met (point 4: the listing's refusal is looked for at every member's place, the circle followed by entry id). `rulings/r53-swap-two-folders`, `-rotate-three`, `-swap-locked`, `-rotate-three-locked`, `-swap-seen`, and the families `r53-swap-killed-<n>` (the process killed at each request in turn) and `r53-swap-cut-<n>` (the power cut at each disk call). swap-last-refused and swap-renamed-on-web need a fault at the transient name, which a scenario cannot name before the engine picks it, and swap-seen-unholdable a volume that refuses the name, which no simulated volume does: the core's own tests (crates/core/src/tests/r53.rs) have them. The race picks among every member of a swap in flight (the store's `swap_members`), not the operation's first node alone |
| R52: no copies on a device; the computer's trash where Hearth keeps nothing | the server's record of what its writes kept (`server.kept`) and of what a backend act replaced on a mount with versions (the accepted risk); the disk's trash, its no-trash switch per volume or per place, and Remove | I1 and I2 as AGENTS.md has them since R52, and no file kept in `.hearthsync/` but the marker, the temporary places and `recovered/` (judge R52); the plan's tests as `rulings/r52-replace-synced`, `r52-unseen-edit-then-trash`, `r52-outside-delete-and-replace`, `r52-behind-the-back-edit`, `r52-no-trash`, `r52-no-trash-for-one-place`, `r52-mass-delete-from-web`, with `rulings/r37-removed-behind-hearths-back` (behind-the-back-remove) and `world/trash-emptied-after-a-delete` (trash-outlived); held-migrated is the engine's own test |
| R38: `replace.ifHash` | nothing here: neither the engine's `MoveRequest` nor this server has `replace` | - |
| R39: times on an S3 primary store | `mtime` is the writer's on every write, and the no-change write holds (`hearth::tests::the_same_write_again_changes_nothing`) | - |
| R40: a create whose folder moved meanwhile | a request names its folder by id and is carried out where that folder is; one thread, so nothing moves in between | - |
| R41: between the backend and the rows | a refused write changes nothing; there is no half-made state in one thread | - |
| (f), 6.3 and 6.6: the rest | covered by R22, R23, R25, R30 above | - |
| (g), 10.5: a finish that died | a join cut by a restart is answered as joining (202, status `finishing`) for 30 seconds of world time, then the session is open with its chunks; the target and conditions are checked before the join (`hearth::tests::a_dead_join_is_finishing_for_thirty_seconds_then_open`, `a_finish_bound_to_be_refused_is_refused_at_once`) | `nextcloud/transfers/server-restart-during-finish` |
| (l) and (m), 8.1, 8.2, 10.1, 10.5: the epoch on every write | hello offers `epoch-writes`; `X-Hearth-Epoch` on 9.1 to 9.7 and a session's start and finish, read as 8.1 says (400 for a bad form, 412 `epoch` at once for an epoch no storage has); judged first among the conditions: since (m) 412 `epoch`, with no entry and nothing changed, only for a named epoch that is not its storage's present one, and a storage the write touches but did not name is left to the ordinary conditions (the ordinary 412 with the entry where one fails: C1); a session keeps its start's epochs and judges each of them and of the finish's at the finish and at a 202 join's commit; a device that sent the header once is 428 without it, with `details.condition` "epoch" (`hearth/epochs.rs`; `hearth::tests::a_write_on_a_past_epoch_is_refused_and_changes_nothing`, `a_restore_between_the_plan_and_the_write_refuses_the_write`, `a_malformed_header_or_an_unknown_epoch_is_refused_at_once`, `a_move_across_storages_is_refused_only_for_a_stale_epoch`, `a_write_whose_entry_moved_into_a_storage_not_named_is_an_ordinary_412`, `a_device_that_sent_the_header_once_must_always_send_it`, `a_session_started_before_new_epochs_is_refused_at_its_finish`, `a_join_across_new_epochs_is_refused_at_its_commit`) | since E30 the engine hands every write its epochs (`Remote`'s last argument); the link sends them as that request's header and keeps no state (`Link::send_write`), a request the network delivers twice arrives again with the header it was first sent with, and the log keeps the header as sent (`Logged::epochs`). `fault restore-under-write` restores Hearth under the next such request; `world/restore-under-a-write` and E30's seeds pass |
| (g), 10.6: an abort meets a finish | still joining: nothing is made; making the file visible: the abort waits for it, or is answered 503 `unavailable` and the file appears with the server's next act (`hearth::tests::an_abort_meeting_a_join_waits_for_its_commit_or_answers_503`) | - |
