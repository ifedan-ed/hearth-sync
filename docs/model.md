# The reference model

crates/model is a second, much simpler statement of what correct sync
means. The engine is run against it over many random scenarios; where
they disagree, one of them is wrong, and the plan decides which.

It is written from two documents in the Hearth repository only: the
plan (docs/sync.md: section 2, the guarantees; 3.5 and 3.5.1, the
decision table and conflict copies; 3.7, the holding area; 3.8, names;
3.10, errors and the slow timer; 3.11, the guards; 3.14, the ignore
rules; 3.17, the rulings R1 to R41; 7.2 and 7.3, the tests) and the
contract (docs/sync-api.md, version 1 with changelog (g): sections 4,
5, 6.6, 6.7, 6.8, 8, 9, 13, 14, 17).
Its author has not read the engine's core or store. The one document it
shares with the core is docs/observation.md, which says what can be
observed, never how the engine decides. The crate depends on no other
crate of the workspace.

## What is in it

| Part | What it states |
| --- | --- |
| `name` | Hearth's name rules (sync-api 13), what each volume holds as one name (`volume_key`, sync.md 3.8) and what the engine estimates it holds as one (`name_key`, R7), conflict copy names (3.5.1). |
| `tree` | Trees by identity (`IdTree`) and by path (`PathTree`). |
| `reconcile` | The three-way merge: from base, local and remote, the trees after settling. |
| `apply` | What a person's act does to one side. |
| `scenario` | Scenarios as data and as text. |
| `trace` | The observations a run produces (docs/model-needs.md says how to fill them). |
| `listing` | What a device lists as not syncable: the reason codes, what each explains, when each is true. |
| `check` | One checker per guarantee of sync.md 2, and the mass-change guard. |
| `outcome` | The settled outcome: exact where the plan fixes it, a set where order is free. |
| `generate`, `corpus`, `rng` | Random scenarios from a seed, weighted toward the nasty cases. |
| `shrink` | A failing scenario reduced to a short one. |

## The merge, in prose

`reconcile(base, local, remote, device)` follows sync.md 3.5, with the
rulings of 3.17, in eight stages. Each is a paragraph of the plan.

Before them comes the filter of R21: names outside sync are taken out
of the device's tree and of Hearth's, with all below them, before
anything is compared; the synced tree is not filtered. Outside sync are
the names the default ignore rules match (3.14: `~$*`, `.~lock.*#`,
`*.tmp`, `.DS_Store`, `Thumbs.db`, `desktop.ini`, `*.hearthtmp`,
`/.hearthsync/`, exact case) and the engine's own names as the volume
compares them (R14: `.hearthsync` at the root, `*.hearthtmp` anywhere).
The table then does the rest with no new cell: an item renamed to such
a name on one side is deleted there for sync (an edit on the other side
wins, rows B and E, and lives on as a new file beside it); renamed out
of one, it is a creation. Afterwards each side keeps what it has under
such names exactly as it was (R16). Three listings come of it: an entry
on Hearth that bears an engine name is listed `engine_name` (R21 part
1; one on a device never is); a folder the device would remove stays
while ignored files remain in it, listed `kept_for_ignored`, and holds
its name like any item that stays (M18), until Hearth has a folder of
that name again: then the two are one folder, Hearth's, with the
ignored files in it; and a folder the device
deleted stays on Hearth, and is made again on the device, while Hearth
holds in it anything this device does not sync, listed the same (R21
part 3).

1. Classify each node on each side against the base: none, edit, move,
   both, delete, create (absent when neither). A local name is compared
   in NFC, a remote one exactly; a case-only rename is a move. A type
   change is a delete of one node and a create of another (a node never
   changes kind, sync-api 5).
2. Decide each node by its cell. Files: 25 cells plus three creation
   cells; folders: 9 plus three. Each cell says whether the node
   survives, whose place it takes (base, local, remote) and whose
   content. In short: an edit beats a delete on the other side (B, E);
   Hearth's place wins when both moved (C); two different edits keep
   Hearth's at the name and the local one as a conflict copy (A); a
   move against a delete applies the delete (D), except that an item
   one side took out of a folder the other side deleted survives at its
   new place when it was deleted only with its folder (R8).
3. Rights (3.5, Permissions): a local edit in a mount without the update
   right is undone and kept as a conflict copy on the device only; a
   local delete without the delete right is undone; a local create
   without the create right stays local; a local edit of a file Hearth
   deleted stays local where the person may not create, whatever the
   right to update (R9); with the right to create it is uploaded again
   (B). Each of these is listed. A local move out of, within or into a folder without the
   rights is undone on the device, not listed; only if its old name is
   taken does it stay where the person put it, listed (R18).
4. Names Hearth refuses (3.8 last rule, sync-api 13): a new local item
   with such a name stays local; a local rename to one leaves Hearth's
   name. Listed.
5. Moves that would make a cycle: Hearth's wins, the local move is
   undone (C).
6. A folder survives when anything placed in it survives (F, G, and
   "a node moved into a folder that the other side deleted").
7. Two nodes wanting one name on Hearth (the creation rows): two
   folders become one and their contents are merged by the same rules;
   a file and a folder: the folder keeps the name; two files with equal
   hashes are one; two different files: the one Hearth already holds
   keeps the name, the other becomes a conflict copy. Two local items
   whose names are one in NFC (a volume that keeps both spellings): the
   one already synced, else the one already NFC on disk, else the first
   by bytes keeps the name; the other stays, listed `name_clash` (R4).
8. The device's side of names (3.8): a remote name the volume cannot
   hold stays on Hearth, listed. When Hearth renames an item the device
   holds to such a name, only the name stays behind: the device keeps
   the old name, listed `other_name:<Hearth path>`, and the content,
   and a folder's contents, go on syncing by identity (R10). Two names one volume holds
   as one: whatever is on the device under that name stays (the disk
   holds it); any other item that wants the name is the clash, listed:
   one that is not on the device waits on Hearth, one that is here under
   another name keeps that name while its content goes on syncing (R10;
   M18); if no item holds the name yet, any one may arrive first. An
   item outside sync that is on the disk holds its name there like any
   other (`Thumbs.db` against a `thumbs.db` from Hearth on NTFS).

The device's tree is kept by the names on its disk, never merged by NFC
(R4). The result carries both trees, the listings, the conflict copies,
the moves undone, the cells and rules reached, and the synced tree to
continue from (a listed item the device holds keeps its old synced
state, so it is decided the same way next time and never retried; one
the outcome leaves on Hearth alone has none, or its missing copy would
read as the person's delete; an R10 item is synced under the name it
keeps here).

Conflict copies are named `<stem> (conflict <device>, <yyyy-MM-dd
HH.mm.ss>)<.ext>` with the device's label (R3: NFC, `< > : " / \ | ? *`
and controls removed, 30 characters, leading spaces and trailing dots
and spaces trimmed, `device` when empty) and the losing file's mtime in
the device's local time (R11), numbered ` 2`, ` 3` before the bracket
when taken, the stem shortened to fit Hearth's 250 bytes; the extension
is what follows the last dot when it is neither first nor last (R2).
Name keys follow Unicode 18.0.0 (R7; docs/decisions.md).

## The settled outcome: exact, or a set

Where the documents fix the outcome, the model computes it and compares
exactly. That is the case for a window between two settled points where
at most one device changed anything and that device was offline from
the start of the window until every web change was made (and no restore,
share change, refusal, denied path, root fault or lost database
happened). The outcome is then `reconcile` of the synced tree, that
device's tree and Hearth's tree; every other device holds Hearth's
result as its own volume allows. Only the choice of which of two
clashing names arrives first on a device is left open, and every choice
is accepted.

Everywhere else the order in which devices reach Hearth is free, so the
outcome is a set. The model describes it by versions:

- Every file a person made is live until a person who saw it replaced
  or deleted it (a removal on the backend behind Hearth's back, R37, is
  such an act). Liveness is counted per content: a copy is a second
  live file with the same content, and editing one of the two retires
  only that one. At each settled point the counts are brought down to
  what is visible, since two equal files made apart may have become one
  ("equal hash: adopt as one node"). A restore makes live exactly what
  is on any disk or in the restored Hearth; a lost database makes
  everything on that disk live (I12: differing files become conflict
  copies).
- A content a person replaced or deleted may still stay on Hearth when
  the act was one Hearth refuses (read-only mount, a refused path), and
  when a device lost its database while Hearth held it: without its
  history the device cannot know of a delete it had not yet sent, so
  the file comes back.
- At every settled point, every live content is on Hearth, or on a
  device as a listed item or under a name outside sync, or in a holding
  area listed `recovered` (I1; R24 (e)).
- Hearth holds no content that is not live: a person's delete or edit
  against what they saw is never undone (I7).
- No content is on Hearth more often than people made it (I9), allowing
  for what a resync without history brings back.
- Every device equals Hearth in NFC except for listed items (I8), and
  every listing is true (I10).

Every interleaving the documents allow satisfies these, and losing,
duplicating or resurrecting a version breaks them.

## The checkers

`check::check_trace` runs them all; each returns violations with the
step, device, path, what was expected and what was found.

| Guarantee | What is checked | Where |
| --- | --- | --- |
| I1 | At every engine step: content leaving a device is on that device under another name, on Hearth (files, versions, trash) or in its holding area or temporary places (R17), judged by what Hearth holds at that moment (never by a mount's `trash` flag, R37, or by a proof once recorded, R20, R22); no engine step removes a content's last copy anywhere (except a delete on a mount without trash or a replace without versions, which the contract makes final). One allowance, the plan's honest limit: a held copy may go after a person emptied Hearth's trash of that content. At every settled point: every live version is visible. | `check_i1`, `outcome::check_versions` |
| I2 | At every engine step: a file replaced or removed whose content the synced tree does not record (anywhere: a file the person only renamed is still the synced file) keeps that content at a real name on the device or among Hearth's current files (a conflict copy), or under a journalled temporary name (R24). While it waits there the device does not go idle (no `/sync/wait`, R24 (b)) and, after a crash, sends no request at all before it is out (R24 (d)); it never goes to `held/` unless listed `recovered` (R24 (a), (e)); at `Settled` no unsynced content is in the temporary places. | `check_i2` |
| I3 | Every write Hearth carried out had its operation's condition (sync-api 8.1), and a file condition named the version Hearth held. Every file content the write removed from Hearth's current files (a replace, a delete, a move's target, every file of a deleted folder: `Write.before` and Hearth's tree before the step) is in the device's synced tree as it stood before the step (R27); a folder's delete takes along nothing the device lists as a name it cannot hold or the second of a name clash (R21 part 3). At every engine step, a content new in the device's synced tree is one its disk and Hearth's current files have both held (R27's second rule). | `check_i3` |
| I4, I5 | At every step, every file at a real name on any disk and on Hearth holds a content some person saved: on Hearth, otherwise I5; on a device, I5 after an injected corruption, else I4. | `check_i4_i5` |
| I6 | While a root is missing or replaced, its engine deletes and moves nothing on Hearth. From a restore to the next settled point every device is held to a resync without history (R22): a content that leaves the real names of its disk is among Hearth's current files or has been since the restore (versions and trash are not enough); a content its request removes from Hearth's current files is one its own person replaced, deleted or took out of sync since the restore. | `check_i6`, `resync_without_history` |
| I7 | After `Settled`, until an event gives a device something to do: only `/sync/wait`, at most one `/sync/ack` per mount, at most one token rotation, and a write that retries an item listed `refused:locked`, `refused:quota` or `refused:scan_unavailable` (R25); no read of the feed, the tree or the mounts, no download, no disk change. A recorded network change gives a device nothing to do, so the same holds after it. The settle took at most the bound of engine steps; the runner did not give up (`Event::Stuck`). The exact outcome where fixed; no superseded content back on Hearth. | `check_i7_quiescence`, `outcome` |
| I8 | At `Settled`: Hearth's names in NFC; every item on a device on Hearth with the same content at the path it stands for (its own in NFC, or through the pair of an item kept under another name, R10), never two device items for one Hearth item (R4); every Hearth item on the device so; names outside sync left out on both sides (R16, R21); the synced tree recording each. The only differences allowed are those a listing explains by its own rule. | `check_i8`, `listing` |
| I9 | At `Settled`: no content more often than made (after a resync without history: than the disks and Hearth held, which is R22's "the conflict copies of part 2 and no others"); engine-made conflict names well formed with a device of the run. | `check_i9` |
| I10 | At every settled point every listing is true of its item, on the side it belongs to; no name outside sync is listed, except that every entry on Hearth with an engine name must be listed `engine_name` (R21 part 1); a folder the device's person deleted that is back on the device, empty, while Hearth holds in it something outside sync, a name the device cannot hold or the second of a name clash, is listed `kept_for_ignored` (R21 part 3); every name on Hearth is one a person gave or a conflict copy name (R15). At every engine step: a listed device item is exactly as it was (for R10 its place and kind: the content syncs; a folder kept for Hearth's sake is on both sides and syncs like any folder); a Hearth item that waits for its name is not written by the device that lists it, unless it steps aside as a conflict copy for an item that device moves onto its very name (3.5 creation rows, R11); a recovered content stays in the holding area; nothing outside sync is uploaded, downloaded, deleted, moved or overwritten on either side (R14, R16, R21 part 2); a folder newly listed `no_longer_shared` is that of a mount that left (R6, R31). | `check_i10`, `listing` |
| I11 | No upload repeated after one was answered and Hearth holds it; no download repeated after one is in place. | `check_i11` |
| I12 | After a lost database, until settled: no transfer of a content both sides hold at one path at that moment; and the device is held to a resync without history as for I6 (R13: a delete not sent before the loss is not known as one; the file comes back). | `check_i12`, `resync_without_history` |
| I13 | Two runs of one seed have byte-identical logs. | `check_i13` |
| 3.11, R1 | No engine run deletes or overwrites more than 50 files and a quarter of a mount's synced files on one side without the person's confirmation (a conflict copy does not count). | `check_mass_change` |

What a listing explains, and when it is true, is one module
(`listing`), used by I8, I10 and the version check alike. A reason
explains only what its own rule says: `device_refused` the name of a
Hearth item (and, for one the device does not hold at all, everything
in it), `name_refused` a device item that stays local, `denied` and
`refused:` an item kept back on both sides, and so on; a pointer
(`other_name:<path>`) explains nothing and only ties the two paths of
one item together. A reason on the wrong side, or one the module does
not know, explains nothing and is reported as untrue.

The version check (`outcome::check_versions`) lets a content stay on
Hearth after a person replaced or deleted it only by one of these
rules, each commented where it is granted: the mount's rights refuse
the act (3.5 Permissions; the rights are those of the place the file
was last synced at, followed back through the person's renames); the
change sits under a path Hearth refuses or the disk denies, whichever
came first (I10); a resync without history (a lost database, a
restore, a replaced root, a mount that returns: I12, 3.11, R5, R6); a
file deleted only with its folder that some side holds outside that
folder (R8); Hearth holds it under a name that is outside sync for the
device whose person replaced it (R21 part 2).

Two limits of a trace that names entries by path, said so that nobody
takes them for strength. R27's "for that entry" is judged over the
device's whole synced tree: a write that removes a content the device
holds as synced under another entry passes. And "both had" (R27's
second rule) is judged over the run so far: a content the device held
once and no longer holds passes. Both let an engine through only where
equal contents sit in two places; an engine that overwrites or records
a content the device never had is caught, which is the defect the
ruling names.

Where a guarantee speaks of something no observer sees, the checker
checks its observable consequence: I4 and I5 as "only saved contents at
real names", I11 as "no completed transfer redone", the mass-change
guard by engine runs between outside events (R1: "seen from outside").

### The proof that they bite

tests/common is a naive "perfect sync" that plays a scenario by taking
the model's own settled outcome after every act, one request and one
disk step at a time. tests/properties.rs runs it over random seeds and
requires zero violations. tests/mutants.rs breaks it on purpose, one
defect each, and requires the checker meant for that defect to report
it on a short scenario the unbroken sync passes:

| Mutant | Caught by |
| --- | --- |
| unlinks without holding | I1 |
| empties the holding area early | I1 |
| drops the conflict copy, overwrites the local edit (the unsynced file goes to `held/`) | I2 (R24 (a)), and I1 (the version is gone) |
| leaves the replaced, unsynced file under its temporary name for good | I2 (R24 (e)) |
| goes idle while the replaced, unsynced file waits under its temporary name | I2 (R24 (b)) |
| writes without conditions | I3 |
| writes its own content over Hearth's newer one, with the newer version as its condition | I3 (R27) |
| records Hearth's new content as synced without downloading it | I3 (R27, second rule) |
| deletes a folder on Hearth in one request over a file it never synced | I3 (R21 part 3, R27) |
| shows a download half written | I4 |
| puts an altered download in place | I5 |
| syncs a missing root as empty | I6 |
| reads a restore as deletions (removes the device's file; sends a delete made before the restore) | I6 (R22), twice |
| keeps uploading after settling | I7 |
| reads the feed once more after settling | I7 (R25) |
| reads the feed after a network change at a settled point | I7 (R25) |
| uploads again a file Hearth deleted | I7 |
| sends names not in NFC | I8 |
| stops syncing the content of an item kept under its old name | I8 (R10) |
| makes two conflict copies | I9 |
| renames a refused local file to send it | I10 |
| lists an edit it did not send as a name clash | I10 (the listing is untrue) |
| leaves a refused edit of a read-only file in place, listed | I10 (the listing is untrue) |
| replaces the content of a file it lists | I10 |
| renames a waiting item on Hearth so that it fits the device | I10 |
| renames a departed share's folder and uploads it | I10 (invented name, R6, R15) |
| does not list an entry on Hearth that bears an engine name | I10 (R21 part 1) |
| uploads a file whose name is ignored | I10 (R16, R21 part 2) |
| removes a folder together with the ignored files left in it | I10 (R16, 3.14) |
| reads a failed request as its mounts having left | I10 (R6, R31) |
| uploads again after a crash | I11 |
| downloads everything again after a lost database | I12 |
| takes Hearth's listing for its history after a lost database and deletes what its disk lacks | I12 (R13) |
| leaks a run counter into its log | I13 |
| deletes 60 files without pausing | mass change |
| decides conflicts by modification time | I1 |

Rules the stand-in cannot provoke (it never crashes inside a swap,
never empties a holding area on its own, has no slow timer) are shown
on traces written by hand, once broken and once kept, in the unit tests
of check.rs: a held copy judged by what Hearth's trash holds and not by
the mount's flag (R37); the emptied trash (the honest limit); the
double fault and `recovered` (R24 (e)); the copy before any request
after a crash in the window (R24 (d)); acks and rotations counted, and
the slow retry of a waiting item only (R25); the synced tree taking
only what both sides had (R27); the holding area never the only place
after a restore (R22).

tests/rulings.rs plays the scenarios the rulings name as their tests
(R21 (a) to (e), R22's restore-rollback, R13, R25's network change)
and states each outcome as facts about the run: the model must produce
what the ruling says before it judges an engine by it.

The unbroken stand-in is itself held to the documents: where a seed
showed it breaking one (a conflict copy made in every round, a share's
folder uploaded after the root came back), it was fixed, never the
checker loosened. A run of it is bounded by design: it ends with
`Event::Stuck` when the devices are not at rest after 50 rounds or the
run passes 30,000 steps, and the trees of its snapshots are shared.

## The rulings R20 to R41, one by one

R1 to R19 are in the merge and the checkers above, each named where it
applies. For the rulings of 2026-11-25 (sync.md 3.17), what the model
does about each, or why it does not touch the model:

| Ruling | The model |
| --- | --- |
| R20 the hash check answers for current files only | Nothing changes: I1 is judged by what Hearth holds at the moment an entry leaves the holding area (files, versions, trash), never by a proof given earlier. The hash check itself is `RequestKind::Other` to the model. |
| R21 engine names, ignored names, the folder rule | Part 1: an entry on Hearth with an engine name must be listed `engine_name` at every settled point (I10); on a device it never is. Part 2: the filter, in `reconcile` and in every comparison (`check::outside_sync`); nothing outside sync is the subject of a request or changed by an engine step (I10); the generator renames into and out of ignored names. Part 3: the merge keeps the folder on Hearth and makes it again on the device, listed `kept_for_ignored`; a folder's delete is held to R27 for every file in it and takes along nothing the device lists as kept (I3); the folder made again must be listed (I10). |
| R22 ids and a restored server | A restore starts a resync without history for every device, judged until the next settled point (I6): nothing leaves a disk's real names unless Hearth's current files hold it or have held it since; nothing is removed from Hearth but what the device's own person replaced or deleted since. The same for a lost database (I12). I9 allows the conflict copies of part 2 and no others. Ids, epochs, cursors and 404s are not in a trace: parts 1, 3, 4 and 5 are the simulated server's and the engine's. |
| R23 numbers across storages | Not touched: a trace has no sequence numbers or cursors. |
| R24 the replaced file waiting for its check | I2 as the table above says; `DeviceView::temporary` apart from `holding`; the listing `recovered` on `ListedAt::Held`, true only after a crash and a lost database, never emptied (I10), and counted as kept by the version check. |
| R25 what a settled device sends | I7: the wait, one ack per mount, one rotation, the slow retry of an item listed `refused:locked`, `refused:quota` or `refused:scan_unavailable`; the scenario op `fault <device> network-change`, through which the run stays settled. |
| R26 a refused finish | Not touched: an upload session's requests other than its finish are not judged, and the outcome does not depend on them. |
| R27 I3 for a judge | `check_i3`: what a write removes, from `Write.before` and Hearth's tree before the step, against the device's synced tree before the step; the synced tree takes only what both sides had. |
| R28 the token switch | Not touched. `RequestKind::TokenRotation` is allowed once settled (R25). |
| R29 finding a restore | Not touched: `admin restore` is one event to a judge, noticed by the server or not; how it shows (a new epoch, `ahead`, an answer that cannot be true) is the simulated server's choice, and R22's checks start at the event either way. |
| R30 what one answer shows | Not touched: the model knows a mount by its path in the person's tree, which an owner's rename of the shared folder does not change. |
| R31 a mount that is gone, one that is down | I10: a folder newly listed `no_longer_shared` must be that of a mount that left, at the step it is listed. A storage that is down is no event of the model and changes no snapshot; I1 holds through it as always. |
| R32 `device_revoked` | Not touched. |
| R33 typing the code, R34 guests | Not touched (the grant; who may sign in). |
| R35 `owner` | Not touched: a refusal for quota is `admin refuse <path> quota` in a scenario, by path. |
| R36 events | Not touched: the model has no event stream; a wake-up is a step of the scenario. |
| R37 a change of kind behind Hearth's back | A trace's `server.trash` is what the trash holds; I1 never reads a mount's flag for a held copy. A backend act is recorded as the web person's `delete` or `retype`. |
| R38 `replace.ifHash` | Not touched: a refusal's `failed` name is not in a trace, and `replace` is not built. |
| R39 times on an S3 store | Not touched: times decide nothing in the model; an mtime only names a conflict copy. |
| R40 a create whose folder moved | Not touched: a trace has paths "when sent", and the simulated server has one thread. |
| R41 between the backend and the rows | Not touched: the server's inside. Its consequence for a judge is that Hearth's tree holds only whole, saved contents, which I5 checks at every step. |

Readings the model had to choose where a ruling leaves room are in
docs/contract-questions.md (M18, M19).

## The six findings of 2026-11-24, settled

The first long run of the model against itself (seeds 1000 to 3999)
left six cases open. Each is settled, with its shrunk scenario kept in
tests/regressions.rs under the seed's name:

| Seed | Reported | At fault | The fix |
| --- | --- | --- | --- |
| 1359 | the stand-in panicked | the stand-in | A mount that left took out of the synced tree only what the device held of it; a file of the mount the device had deleted stayed there without its folder. The whole subtree leaves. |
| 1383 | I1, I2, I10 | the stand-in | An item kept back under a refused path did not hold its place against an entry new on Hearth at that path: the folder Hearth made was put on top of the unsent edit. Everything at such a path is kept back. The three checkers were right. |
| 1883 | I6 | the stand-in and a checker | After the restore the device uploaded its file again, and the web then edited it in a mount without versions. The stand-in replaced the device's file in two steps, the path empty in between (3.7 step 4 is a swap), and `check_i6`, with no memory of what Hearth had held again since the restore, read that as a deletion. The swap is one step; I6 judges the whole resync without history (R22). The FAT volume had no part. |
| 1300 | I7 | a checker | `check_versions` excused a change Hearth refuses by the path the file has on the device; renamed away and then deleted there, the file still stays on Hearth. What Hearth holds under a refused path may stay. |
| 1439 | I8 | the merge, then a checker | A move into a folder of a read-only mount was left in place and listed on the device's path only (3.5's row read as "out of or within"); R18 undoes it. `check_i10` then took the undoing for touching a listed folder. |
| 1311 | I10 | the trace's format and a checker | A listing was a path without a side, and `check_i10` took the listing of Hearth's waiting `README` for one of the device's own file at that path, which had rightly become a conflict copy. A listing names its side (`trace::ListedAt`). |

## The scenario format

Plain text, one op per line, so a failing seed can be saved, read,
edited and replayed. Names are always quoted, with `\\`, `\"` and
`\u{hex}` escapes for anything outside printable ASCII.

    hearth-sync-scenario 1
    seed 42
    device "Lap" ntfs +3600
    device "Desk" ext4 +0
    mount "Team" trash=no versions=yes perms=1 at-start=yes
    ---
    web mkdir "d1"
    web create "d1/f2.txt" c1
    settle
    fault "Lap" offline
    "Lap" edit "d1/f2.txt" c2
    web edit "d1/f2.txt" c3
    fault "Lap" online
    settle

Header lines: `seed <n>`, `device <name> <volume> <utc offset seconds>`
(volumes `ext4`, `apfs`, `hfsplus`, `ntfs`, `fat`), `mount <path>
trash= versions= perms= at-start=` (every key required). After `---`:

- `<device or web> create|edit <path> <content>`, `mkdir <path>`,
  `rename <from> <to>`, `delete <path>`, `copy <from> <to>`, `retype
  <path> <content>`;
- `admin share-arrive|share-leave <path>`, `admin restore` (to the
  previous `settle`, new epoch), `admin restart`, `admin cursor-expire`,
  `admin empty-trash`, `admin refuse <path>
  <locked|quota|virus|forbidden|scan_unavailable>`;
- `fault <device> offline|online|network-change|root-vanish|root-back|root-replaced|db-deleted`
  (`network-change`: the host reports another network while the device
  stays reachable, R25),
  `fault <device> drop|stall|lose-answer|crash|disk-full|corrupt <n>`
  (at the device's n-th request or disk call from then), `fault <device>
  deny <path>`, `fault <device> skew <seconds>`;
- `confirm <device>`: the person says "go on" to a pause;
- `settle`: faults stop, everything settles, the convergence checks run.

An act whose target is missing when it runs is skipped and recorded so;
shrinking and timing may remove what an act needed.

## The generator

`generate(seed, config)` makes one to three devices on random volumes
and time zones, sometimes a second mount (a share, possibly read-only,
possibly without trash or versions, possibly arriving later), a few web
folders and files, then one to four rounds, each ending in `settle`.
A round may start with some devices offline (so their changes meet the
others' at once) and holds up to ten patterns, chosen with the weights
below. After one round in seven or so, the network changes under one
device that has nothing to do, and the run settles again (R25).

| Pattern | Weight | What |
| --- | --- | --- |
| create | 12 | a new file |
| edit | 12 | new content |
| concurrent edit | 8 | two sides edit (or one deletes) one file |
| delete | 7 | a file or a folder |
| rename | 6 | in place |
| move | 5 | to another folder |
| mkdir | 5 | a new folder |
| delete then recreate | 4 | a delete, then a file or folder at the name |
| case-only rename | 3 | `readme` to `README` |
| retype | 3 | file to folder or back |
| edit during upload | 3 | edit, a lost answer, stall or crash, edit again |
| clash pair | 3 | two names one volume holds as one, the second on the web or (for a device, 40 percent) on the same device, where a volume that keeps bytes as given holds both spellings (R4) |
| deep rename | 2 | a chain of 5 to 28 folders, renamed at the top |
| copy | 2 | a second file with one content |
| fault | 12 | drop, stall, lost answer, crash, disk full, corruption, a network change, clock skew of an hour to three years |
| heavy fault | 3 | root vanishing (and back), root replaced (and confirmed), lost database, denied path |
| admin | 4 | restart, cursor expiry, empty trash, restore, a refused path, a share leaving or arriving |
| mass delete | 1 | 60 files made on the web, then their folder deleted, then confirmed |

New names come from the corpus of sync.md 7.7 (crates/model/src/corpus.rs)
35 percent of the time: composed and decomposed pairs, case pairs
including sharp s, Turkish i and final sigma, every character Windows
refuses, trailing dots and spaces, reserved device names in all forms,
emoji, bidi and zero-width marks, names Hearth refuses, the engine's own
names and names that look like conflict copies, and long names at and
past 250 and 255 bytes.

New names are ignored names now and then (the corpus holds them), on
every side, and items are renamed into and out of them like any other
(R21 part 2 says what each means; a test of the generator holds it to
making both). The engine's own names are made on the web only: a trace
leaves such files out of a device's tree, so an act on one could not
be followed.

A person's act meets the disk as the volume itself compares names
(`name::volume_key`, the table of sync.md 3.8), not as the engine
estimates it (`name_key`): on ext4, NTFS and FAT a composed and a
decomposed spelling are two files, which is the case R4 rules on.

`op_histogram` counts what a batch of scenarios holds; the property test
prints it.

## Shrinking and the seed archive

`shrink(scenario, still_fails, budget)` removes runs of ops (halving),
drops devices and mounts, replaces corpus names by plain ones and moves
fault positions to the first request, keeping each change only while the
failure stays. The shrunk scenario's text is what the archive keeps.

## Adding a guarantee

1. Write the guarantee's sentence and its source section into the doc
   comment of a new `check_*` function in check.rs (or outcome.rs if it
   needs the settled outcome), reading only the `Trace`.
2. If it needs something not yet observed, add the field to trace.rs
   and say how to fill it in docs/model-needs.md.
3. Call it from `check_trace`.
4. Add a mutant to tests/common that breaks exactly that rule, and a
   test in tests/mutants.rs on the shortest scenario that provokes it;
   the unbroken sync must pass that scenario. Where the stand-in cannot
   provoke the rule, write the trace by hand in the unit tests of
   check.rs, once broken and once kept.
5. Read the rule once more against the ruling's words: it must hold for
   every engine the documents allow, not only for the stand-in.
6. Add its row to the tables above.

## Running

    /usr/local/bin/loadwait cargo test -p hearth-sync-model -j 4
    MODEL_SEEDS=5000 MODEL_FIRST_SEED=0 cargo test -p hearth-sync-model --release --test properties

(Here through `ci/cargo.sh`, which passes these settings on.) The
property test shrinks and prints the first failing seed of each kind;
`MODEL_REPORT_EVERY=1` shrinks and prints every failing seed. To read
one failure by hand, tests/replay.rs plays a scenario file, or every
`*.txt` of a folder (`MODEL_REPLAY=<path>`), or a seed's unshrunk
scenario (`MODEL_REPLAY_SEED=<n>`) and prints the violations, with
every step and what it changed when `MODEL_REPLAY_TRACE=1`.

## The seed archive

tests/regressions.rs keeps every failure the random runs found, as its
shrunk scenario text with a comment saying what was wrong and where it
was fixed: the merge, a checker, the stand-in or the generator. A
scenario there is never edited to make it pass. Faults of the merge
itself also get a test in tests/decision_table.rs.

