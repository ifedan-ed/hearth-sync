# The reference model

A working record for developers: what the model states, and every ruling it was
changed for.

crates/model is a second, much simpler statement of what correct sync
means. The engine is run against it over many random scenarios; where
they disagree, one of them is wrong, and the plan decides which.

It is written from two documents in the Hearth repository only: the
plan (docs/sync.md: section 2, the guarantees; 3.5 and 3.5.1, the
decision table and conflict copies; 3.7, putting a file in place and
taking one away; 3.8, names; 3.10, errors and the slow timer; 3.11, the
guards; 3.14, the ignore rules; 3.17, the rulings R1 to R53; 7.2 and
7.3, the tests; 4.3, mounts) and the contract (docs/sync-api.md,
version 1 through changelog (r): sections 4, 5, 6.6, 6.7, 6.8, 8, 9,
13, 14, 17). Built against the Hearth repository's main: the plan at
51f503fc, with 3.4 rule 3 at 517c4d97, R1's quiet day at 6ed0732a, 3.10's
file in use at c609e721 and 4.3's moves between mounts at 79c1a8ac; the
contract through (m) at 8cf3ad8e (R52 as Maintainer decided it, and the
points of section 12, answer 8, that he confirmed there), (n)'s mount
kinds, (o) at f6fb4f35 (a mount's name; numbered places; a mount's
change of path), (p) at 4a7f1208 (`e2ee_required`), (q) at cf74324b (the feed's policy
item) and (r) at 48b8c555, through (s) at 904d7d83 (the restored name's form, `<stem> (restored
YYYY-MM-DD HH.MM)<ext>`, and a second clash refused 409 `exists`). No
checker and no part of the stand-in relies on the restored name: a
restore from the trash is a door of the web API only, and the scenario
format has no word for it (docs/model-needs.md says what a runner that
adds one needs). The commit `CONTRACT` names has all of these. The lead's
rulings are in their own words below ("Rulings of the lead").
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
`/.hearthsync/`, `/lost+found/`, exact case) and the engine's own names as the volume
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
   new place when it was deleted only with its folder (R8). On Hearth's
   side "only with its folder" is read from the feed: an entry removed
   by a marker of its own before its folder went was deleted by itself,
   and row D applies (`DeviceContext::removed_alone`; the lead's ruling
   on seed 26800, below).
3. Rights (3.5, Permissions): a local edit in a mount without the update
   right is undone and kept as a conflict copy (uploaded where the
   person may create, else on the device only, listed); a local delete
   without the delete right is undone; a local create without the
   create right stays local, the right judged where the create lands,
   its folder at that folder's place in the outcome (a folder moved
   into a read-only mount goes back by R18, and what the person made in
   it goes up with it: seed 25047); a local edit of a file Hearth deleted
   stays local where the person may not create, whatever the right to
   update (R9); with the right to create it is uploaded again (B). Each
   of these is listed. A local move out of, within or into a folder
   without the rights is undone on the device, not listed; only if its
   old name is taken does it stay where the person put it, listed (R18).
4. Names Hearth refuses (3.8 last rule, sync-api 13): a new local item
   with such a name stays local, with what is in it; a local rename to
   one leaves Hearth's name. Listed. A synced item the person moves into
   a folder that stays local for its name keeps Hearth's entry as it is,
   as a rename to a refused name does, and what is in it goes on
   syncing by identity (contract-questions M21; the review's finding 19:
   before, it was deleted on Hearth).
5. Moves that would make a cycle: Hearth's wins, the local move is
   undone (C).
6. A folder survives when anything placed in it survives (F, G, and
   "a node moved into a folder that the other side deleted"). A survivor
   that stays on the device (a refused name, a create or an edit the
   rights refuse) brings its folder back on the device alone, listed
   `holds_listed`: "The folder is not uploaded and not made again on
   Hearth" (R44; the review's finding 8). A survivor that goes to Hearth
   brings it back on both sides.
7. Two nodes wanting one name on Hearth. First R4: two of the device's
   own items in one folder whose names are one in NFC, files or folders
   alike (the review's finding 9): the one Hearth holds under that name
   or already synced, else the one already NFC on disk, else the first
   by bytes keeps the name; the other stays, untouched, listed
   `name_clash`. Then the creation rows: two folders become one and
   their contents are merged by the same rules; a file and a folder: the
   folder keeps the name; two files with equal hashes are one; two
   different files: the one Hearth already holds keeps the name, the
   other becomes a conflict copy. But two entries Hearth already holds
   are never made one (R51): the one the device moved there steps aside
   under a conflict copy's name by a rename of its own entry, also for
   equal contents.
8. The device's side of names (3.8): a remote name the volume cannot
   hold stays on Hearth, listed. When Hearth renames an item the device
   holds to such a name, only the name stays behind: the device keeps
   the old name, listed `other_name:<Hearth path>`, and the content,
   and a folder's contents, go on syncing by identity (R10); where
   Hearth also moved it to another folder, it follows there under the
   name it has here when that name is free there (R42, point 4). Two
   names one volume holds as one: whatever is on the device under that
   name stays (the disk holds it); any other item that wants the name is
   the clash, listed: one that is not on the device waits on Hearth, one
   that is here under another name keeps that name while its content
   goes on syncing (R10, R42); if no item holds the name yet, any one
   may arrive first. But a new file of the disk and a new file of
   Hearth's, unknown to the synced tree, under one name as the volume
   compares names and with equal content, are one file, Hearth's, at
   Hearth's spelling (3.8: "the same name in another form is the same
   file, never a new one"; 3.5: "equal hash: adopt as one node"; seed
   20536, the lead's ruling below; made before stage 7, so that the
   disk's spelling held on Hearth by a file of another content is the
   clash, not a reason for a conflict copy); with different contents they stay
   the clash (the lead's ruling on the simulator's seed 43). An item outside sync that is on the disk holds its
   name there like any other (`Thumbs.db` against a `thumbs.db` from
   Hearth on NTFS).
9. Last, whatever the outcome keeps on the device keeps the folders
   above it there (the review's finding 7: a file Hearth refuses the
   name of, in a folder Hearth moved where this device cannot follow,
   was in neither tree). Such a folder stays where the disk has it,
   listed `holds_listed` (R44).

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
at most one device changed anything and that device either was offline
from the start of the window until every web change was made, or acted
while online in a window where nothing changed on Hearth's side (no web
or backend act: synced act by act, the outcome is still the merge of the
start with the person's acts; this is how an engine that undoes a
person's rename is found, the lead's ruling on
races/rename-before-finish-answer-lost) (and no
restore, share change, refusal, denied path, root fault, lost database
or computer without a trash happened). The outcome is then `reconcile`
of Hearth's tree at the window's start (as the base: it is the observed
settled state, never the engine's recorded base), that device's tree
after the person's acts and Hearth's tree after its own acts; every other
device holds Hearth's result as its own volume allows. Each device's
tree of the window starts from its own disk, what it holds outside sync
included (the review's finding 1: a copy of Hearth's tree forgot the
ignored files that keep a folder, seed 11305). A backend act behind
Hearth's back is a change on Hearth's side like a web act. Only the
choice of which of two clashing names arrives first on a device is left
open, and every choice is accepted.

Everywhere else the order in which devices reach Hearth is free, so the
outcome is a set. The model describes it by versions:

- Every file a person made is live until a person who saw it replaced
  or deleted it (a removal or an edit on the backend behind Hearth's
  back, R37, R52, is such an act). Liveness is counted per content: a
  copy is a second live file with the same content, and editing one of
  the two retires only that one. One file two people replace is retired
  once: it is known by Hearth's entry (R50; the review's finding 2, two
  spellings of one path, seed 14340), for a device's file the entry of
  the oldest place the person moved it from since the last settled
  point (seed 3744), or the Hearth place it stands for through a pair
  of listings (seed 24168). What a rule let stay is live from the
  settled point as often as it is visible, outside sync on a disk
  included (seed 2178), and as often as one disk holds it (seed 9733:
  a copy that stays local beside Hearth's file come down again is a
  file of its own). At each settled point the counts
  are brought down to what is visible, since two equal files made apart
  may have become one ("equal hash: adopt as one node"). A restore
  makes live exactly what is on any disk (a disk whose root is away as
  it was last seen: the review's finding 17) or in the restored Hearth;
  a replaced root's original disk, back by `root-back`, brings back
  everything it held (MQ7);
  a lost database makes live every file of that disk, as it was at the
  loss, that differs from Hearth (I12: differing files become conflict
  copies or go up again), compared with Hearth at every step until
  the device's engine acts again (its resync, seed 6017), while the disk
  still holds the file as it was (seed
  3486: the web moved the file away before the device resynced; seed
  17: a file the person edited since is the edit's); and a file the
  person moved away from where the disk held it at the loss, before the
  engine acted again, lets Hearth's file at the old name stay beside
  it, once per such move (I12: to an engine without a base a rename is a
  delete and a create, and "files a person deleted on the device whose
  deletes had not reached Hearth yet come back"; the review of
  2026-11-28, finding 2, seed 16281; `moved_after_loss`).
- A content a person replaced or deleted may still stay on Hearth by a
  named rule: the act was one Hearth refuses (rights, a refused path,
  also where the person moved the file away from it first, seeds 3554
  and 3563, a denied path, a name Hearth refuses: the review's finding
  6, seed 10717), R8, or a resync without history (a lost database, a restore,
  a replaced root, a mount that returns). After a restore, to the next
  settled point, also a new conflict copy that a device's engine step
  puts on Hearth of a content that device's disk held when the step
  began (the lead's ruling MQ10: without a base every differing content
  goes up as a copy; a copy of a content the device no longer holds
  stays a finding; one copy per losing version: each device at most as
  many copies of a content in the window as its disk held files of it
  that differ from Hearth's at their path when the step began, the
  review of 2026-11-28, finding 6, and the third review's note 18). A file a
  person moved out of a leaving share, not yet sent, goes up from where
  it is with the content it has, also an older one than another person
  gave the share's entry meanwhile, or than another person's unsent edit
  replaced: its content may stay once whenever it is no longer live
  (seed 7525's rule; seeds 21271 and 25597). An unsent change follows the engine's moves of its folders as
  well as its person's (seed 25353: held at the denied path the move
  took it to), and one made in a share's folder before the share left is
  held there with the folder (R6; seed 25597, shrunk on 705f583). Such an allowance lasts to the
  next settled point and no longer (the review's finding 12): what is on
  Hearth by a rule at that point is from then on an ordinary live file;
  except for a file the resync after a restore met in use (3.10) and so
  left undecided: its allowance lasts to the first settled point at
  which it is no longer listed `in_use` (seed 10467). At a replaced
  root, a file of Hearth's that another device's person replaced, not
  yet sent, keeps no content the old root held alive (seed 22932).
- At every settled point, every live content is on Hearth, or on a
  device as a listed item or under a name outside sync, or in
  `.hearthsync/recovered/` listed `recovered` (I1; R24 (e)). The
  computer's trash is not such a place: R52 puts there only what Hearth
  let go.
- Hearth holds no content that is not live or let stay by a rule: a
  person's delete or edit against what they saw is never undone (I7).
- No content is on Hearth more often than it is live and let stay (I9:
  one conflict copy per losing version; the review's finding 13: the
  allowance only grew before).
- Every device equals Hearth in NFC except for listed items (I8), and
  every listing is true (I10).

Every interleaving the documents allow satisfies these, and losing,
duplicating or resurrecting a version breaks them.

## The checkers

`check::check_trace` runs them all; each returns violations with the
step, device, path, what was expected and what was found.

| Guarantee | What is checked | Where |
| --- | --- | --- |
| I1 | At every engine step, "for that entry" (R52): a content that leaves the device's own places (its real names, its temporary names, `recovered/`) is, after the step, among Hearth's current files, or in what Hearth's own writes put into the versions or trash of the entry the device held it for (its synced rows with that content, by id; whatever retention did since), or new in the computer's trash under the file's own name and place (or a place in the engine's own folder), on a device that has one (the trash is a list, one entry per time a file entered, so a second trashing of the same content from the same place is new: seed 1491): after `fault <device> no-trash` what a runner shows entering that trash keeps nothing. A coincidence elsewhere does not count. Passed apart: what the person removed with "Remove" on a `no_trash` listing (only the item the device listed `no_trash` at that path when the person pressed it, on a device without a trash, with the content it held then: "Remove" is that listing's one control and answers nothing else; the review of 2026-11-28, finding 4), R52's accepted risk, the content a backend edit replaced on a mount with versions, taken away by the download of what it wrote, at the entry's synced row or where Hearth has the entry now (seed 3342) (`outside_changes`, counted, no violation), and, by the owner's ruling of 2026-12-06 ("Hearth is source of truth") with R55 as he amended it the same day, the synced content of an entry Hearth's side had already replaced, moved away or removed when the step took it (the device's file standing for that entry held exactly its row's content), unless the entry's row or its place on Hearth now is on outside storage (`external`, `remote`), which keeps the computer's trash (`ServerView::on_outside_storage`, `Removal::changed_on_hearth`). No engine step removes a content's last copy everywhere, except a write the contract makes final (a delete without trash, a replace without versions) and such a synced content Hearth changed. A content only ever under a temporary name (a download being written) was never saved (the review's finding 10). At every settled point: every live version is visible. | `check_i1`, `outside_changes`, `outcome::check_versions` |
| I2 | At every engine step: a file replaced or removed whose content the synced tree does not record (anywhere: a file the person only renamed is still the synced file) keeps that content at a real name on the device or among Hearth's current files (a conflict copy), or under a journalled temporary name (R24), or in `recovered/` listed `recovered`; never only in the computer's trash. While it waits there the device does not go idle (no `/sync/wait`, R24 (b), R47) and, after a crash, sends no request at all before it is out (R24 (d)). At `Settled` no replaced, unsynced content is in the temporary places. A download being written is not a replaced file (finding 10). | `check_i2` |
| I3 | By Hearth's ids (R50). Every write Hearth carried out had its operation's condition (sync-api 8.1), and a file condition named the version Hearth held for that entry. Every file content the write removed from Hearth's current files (a replace, a delete, a move's target, every file of a deleted folder) is the content of the device's synced row for that entry by id, as it stood before the step (R27); a folder's delete takes along nothing the device lists as a name it cannot hold or the second of a name clash (R21 part 3). At every engine step, a synced row that takes a content takes one that Hearth's entry of that id has held and the device's item held, judged by the item: at the row's path or where the person's own renames since the last settled point took it, before or after the step, or as the content of the item's latest read in that window (an upload's or a download's hash, by entry or followed path), from that read to the record (R27's second rule as R50 states it; the lead's ruling MR27 and its sequel: a later edit or delete is the person's new change; an older content of the file is no read: mutant `RecordsStaleContent`); and Hearth's files change only at a write Hearth carried out (an upload commits nothing: the review's finding 11). A write's `before` must be what Hearth's tree held for its entry, and a synced row must carry its id, or the runner is reported (note 30). | `check_i3` |
| I3, contracts (l) and (m) | (A storage is known by its mount's identity, `MountView::id`, never by its place: contract (o) may put another storage where a departed one was.) The epoch on every write (sync-api 8.1, 6.8): a named epoch is stale when it is no storage's present epoch (an epoch names its storage and its past together; a storage whose mount is away keeps its last epoch until a restore renews every one). A write Hearth carried out that carried `X-Hearth-Epoch` named no stale epoch; a write carried out without the header came from a device that never sent it (else 428); a write refused 412 `epoch` named a stale epoch, and changed nothing (Hearth's tree and what its writes kept, as for every refusal). A storage the write touches but did not name is judged by its ordinary conditions only, never by 412 `epoch` (changelog (m), C1-unnamed, the simulator's E37). After a 412 `epoch` the device writes nothing on the epoch it was refused for. The resync without history that must follow is judged from the restore that made the epoch stale (`check_i6`). A storage's epoch changes only at `admin restore` or at `admin restore-found`, where Hearth found a restore made by hand at a later request (the lead's ruling MQ11); anywhere else it is a finding. A trace carries one list of epochs per write, so a session's start and finish are judged on that one list. | `check_i3_epochs`, `check_i3` |
| I1, E33 | A folder a device deletes on Hearth is one its person deleted, made a file or renamed to a name outside sync since the last settled point, or one inside such a folder, known by its entry: each entry's item followed on the disk from its synced row through every move on the disk once, the person's and the engine's, a row the engine records adding its own path (`EntryPlaces`; the third review's finding 2, seed 33940: replaying the person's renames over rows the engine had already moved moved them twice); a removal the device still holds back at a settled point, its row there and the item or something in it listed, stays the person's after it (finding 1, seed 32831) (the simulator's E33: a folder the engine made was lost to a power cut and deleted on Hearth; an empty folder has no content for the version check to miss). And 3.4 rule 3 as changed for E36 (Hearth main 517c4d97): a folder is the same folder by its file id and an unchanged birth time, wherever its children went, so a rename keeps it (turning `A/B` into `B/A` moves `A`, and its delete on Hearth is the finding above), and a folder its person deleted or made a file is never moved on Hearth by its device to a new place (a reused file id has a new birth time). Every volume the model knows gives a birth time; a volume without one (the known-child test) is not in the model. | `check_folder_deletes` |
| I3, I10, the lead's `mount_place_taken` with Q1 and Q2 | Judged from the trees, never from the engine's listing (the third review's finding 5): a folder of the device at exactly a present mount's place (NFC; contract (o)) that takes it (`listing::place_taken`: a file the mount does not have with that content; not an entry Hearth has by its synced row, not the folder of a mount the device knew or of one that left) sends nothing into the mount, at any request Hearth carried out, an upload or a write, a move by its source or its target (I3); and at every settled point it is listed `mount_place_taken` (I10). Exactly one of "listed" and "adopted" is accepted for each folder. | `check_mount_place_taken`, `listing` |
| I1, I9, contract (o) | A mount's change of path (the same `MountView::id` at another place): to the next settled point, a device that held the mount's root deletes no entry that was in the mount while its disk still has the item, at the old place or the new, and uploads no new file into the new place with a content the mount held at that very place (the third review's finding 8). That the device's folder is at the new place is I8's. | `check_mount_moves` |
| I7, I10, contracts (p), (q) | A create Hearth refused 403 `e2ee_required` is sent again by that device at that path only as the one retry each policy item of the feed (an `admin e2ee-required` step that changes the policy) or listing of home (a lost database, a restore, an expired cursor) allows, or after its person acted there (6.6 rule 10, the lead); the folder, directly in home's root, is kept and listed `e2ee_required` once, as the folder (what is in it is held by that listing and not listed itself, the lead; a listing inside it is untrue; a missing one is reported at every settled point), true while Hearth has nothing of that name there and the policy is on (once an item lifts it, the folder has synced by the next settled point, I8); nothing else waits (I8). A settled device never repeats it (I7's quiet rules allow no retry of it). | `check_e2ee_refusals`, `listing` |
| I4, I5 | At every step, every file at a real name on any disk and on Hearth holds a content some person saved (or a backend act wrote): on Hearth, otherwise I5; on a device, I5 after an injected corruption, else I4. | `check_i4_i5` |
| I6 | While a root is missing or replaced, its engine deletes and moves nothing on Hearth. In an engine step that begins or ends with the root missing (a root that goes during a scan, `fault <device> root-vanish-at <n>`), nothing is dropped from the engine's local picture (`DeviceView::local_view`, its local tree) but what the disk no longer held when the step began with the root there (mutant `MissingRootAsEmpty`). From a restore, and from the confirmation of a replaced root (R5; the review's note 20), to the next settled point the devices concerned are held to a resync without history (R22, R48): a content leaves the real names of its disk by the engine's hand only if Hearth's current files hold it or have held it since; a content its request removes from Hearth's current files is still among them afterwards, or one its own person replaced, deleted or took out of sync after the engine had taken it up since the loss. | `check_i6`, `resync_without_history` |
| I7 | Per device (the review's note 26), after `Settled` until an event gives that device something to do (its person's act, a fault on it, its confirmation or "Remove", any change on Hearth): only `/sync/wait`, at most one `/sync/ack` per mount, at most one token rotation, and the slow retry of an item listed `refused:locked`, `refused:quota` or `refused:scan_unavailable` or `in_use` (3.10; for an item in use its download and the disk's refusal are one attempt), at most once per period of the slow timer (once more for a lock's `until`), a retry refused again followed by no other request for it until a wait, one answered 404, 409 or 412 ending the quiet (R25, R46); no read of the feed, the tree or the mounts, no download, no disk change. A recorded network change gives a device nothing to do. A death (`EngineAction::Died`) ends the device's quiet until the next settled point: the new life's start-up is allowed and counts against the bound. Requests are judged by `Trace::held` (MI3). The settle took at most the bound of engine steps; the runner did not give up (`Event::Stuck`). The exact outcome where fixed; no superseded content back on Hearth. | `check_i7_quiescence`, `outcome` |
| I8 | At `Settled`: Hearth's names in NFC; every item on a device on Hearth with the same content at the path it stands for (its own in NFC, or through the pair of an item kept under another name, R10, R42), never two device items for one Hearth item (R4); every Hearth item on the device so, or listed: by its own listing, or, for the new content of a replace that waits, by the `no_trash` listing on the device's item of that entry (one listing per item, the lead's ruling E35; a listing on another item explains nothing); names outside sync left out on both sides (R16, R21); the synced tree recording each; and the synced tree holding nothing else: every file row on Hearth by its id and on the device with its content, or the row of a listed item (the review's finding 18). A device whose root is away or that the scenario does not name is reported as the runner's slip (note 29). The only differences allowed are those a listing explains by its own rule. | `check_i8`, `listing` |
| I9 | At `Settled`: no content on Hearth more often than it is live and let stay by a rule (with the versions); engine-made conflict names well formed with a device of the run. | `outcome::check_versions`, `check_i9` |
| I10 | At every settled point every listing is true of its item, on the side it belongs to; no name outside sync is listed, except that every entry on Hearth with an engine name must be listed `engine_name` (R21 part 1); a folder the device's person deleted that is back on the device, empty, while Hearth holds in it something outside sync, a name the device cannot hold or the second of a name clash, is listed `kept_for_ignored` from the delete until the folder is no longer empty there, the database is lost or the mount resynced without history, known by the entry the person deleted (another entry Hearth has at that path since is another folder: seed 19568) (R21 part 3, R49); every content in `recovered/` is listed `recovered`; every name on Hearth and on each device is one a person gave, a conflict copy name, or a transient swap name its device lists `swap_interrupted` (R15, R53; on devices: the review's note 41; an arriving share's names are its owner's: finding 21). At every engine step: a listed device item is exactly as it was (for R10 and R42 its kind: the content syncs, and it may follow Hearth's move under its own name; a folder kept for Hearth's sake is on both sides and syncs like any folder); a Hearth item that waits for its name is not written by the device that lists it while the listing is true, unless it steps aside as a conflict copy for an item that device moves onto its very name (3.5 creation rows, R11, R51; once the clash is gone, 3.5's creation row applies at the exact name: the lead's ruling on the simulator's seed 43); nothing leaves `recovered/`; a departed share's folder on the device stays exactly as it was until that very mount returns at its place (known by the mount's identity, `MountView::id`: another mount placed there is "something else", R6, and a return elsewhere leaves it, the lead's Q3; the third review's finding 6) or the person deletes it, moves it away or makes it a file; an act inside it releases nothing else in it, and nothing in it is uploaded or written anywhere (R6; the review of 2026-11-28, finding 10; the review's finding 14; seed 24671); nothing outside sync is uploaded, downloaded, deleted, moved or overwritten on either side (R14, R16, R21 part 2); a folder newly listed `no_longer_shared` is that of a mount that left (R6, R31). | `check_i10`, `listing` |
| I11 | No upload repeated after one was answered and Hearth holds it; no download repeated after one is in place; both since the last restore (`admin restore`, `admin restore-found`: R22, nothing held of the mount is used again; the simulator's quick seed 131). | `check_i11` |
| I2, 3.10 | A file the disk reports in use (`fault <device> in-use <path>`, while the disk has a file there and until `in-use-end`; the watch ends only at `in-use-end` or a step that is not the engine's leaving no file there, and follows an engine's move of a folder above it) keeps its content at its path at every engine step, and no engine step takes it away or moves it (the disk refuses both; the third review's finding 11: moved aside and then written in two steps): "A retry never writes a download into a file in use" (Hearth main c609e721). Its listing `in_use` is true only after two `EngineAction::DiskRefused { reason: "in_use" }` for that file; it explains the item on both sides as a denied path does, and the folder R44 keeps for it; its slow retry once settled (a download, the disk's refusal) is R46's. | `check_in_use`, `listing`, `check_i7_quiescence` |
| I1, I2, 3.7 | A program's write into a file the engine has just moved to its temporary name (`fault <device> edit-after-rename <n> <content>`) is that device's saved content from the fault on: live for the settled outcome, known to I4 and I5, held by I1 wherever it goes. At an engine step that takes it out of the temporary place it is at a real name of the device afterwards (back at its name, or a conflict copy) or in `recovered/`; no settled point finds it still there (3.7 step 5: "if it differs it is kept"; mutant `RemovesTemporaryUnchecked`, the simulator's `local-delete-unchecked`). | `check_edit_under_temporary`, `check_i1` |
| I3, plan 4.3 | At every write Hearth carried out: a move between two mounts of the primary store names both mounts' epochs (where the device sends epochs); a move by id to or from external storage is reported (there it is a copy and a delete); an entry the device's person moved across two primary mounts since the last settled point is not deleted on Hearth by that device while the mount it went to is there. A mount is external only by its contract kind, `external` or `remote` (`MountView::kind`), never by its flags (the lead). | `check_moves_between_mounts` |
| Runner | One visible change of a disk per engine step (docs/model-needs.md): a move of one item, one item made or taken away, one item's content or kind replaced (with the conflict copy of its old content), or nothing. A step of several is the runner's slip (the review of 2026-11-28, finding 9). | `check_one_disk_change_per_step`, `disk_change` |
| I12 | After a lost database, until settled: no transfer of a content both sides hold at one path at that moment; and the device is held to a resync without history as for I6 (R13, R48). | `check_i12`, `resync_without_history` |
| I13 | Two runs of one seed have byte-identical logs; the property run writes per-seed digests of the scenario, every step and the findings (`MODEL_DIGESTS`) for two processes to be compared. | `check_i13`, tests/properties.rs |
| 3.11, R1, R1W, R1 (b) | Per device, mount and side, the files deleted or overwritten since the last confirmation that named that mount and side, or since the run's start (the lead's ruling R1W), or since a quiet day: at least 86,400 s of the device's elapsed time (`on_time`, else Hearth's clock) with no counted change there ends the count, and the next change starts from nothing (Maintainer's option (b), "fewer questions"; a wall-clock skew never ends one, a reboot leaves out the time the device was off). A settled point, an operator's act, a web act, a person's act and a fault end no count. No count passes 50 and a quarter of the mount's synced files (at the start of the engine's present run, the largest number the plan may have counted against) without a pause; a file counts when its content leaves a path, per path on the disk and per entry on Hearth, in the mount it is in then (on Hearth by the entry's path, on the disk by its synced rows: the lead's ruling on case e2, `MountPlaces`), never netted against equal content elsewhere (a move of that very item and a replace that keeps its old content as a conflict copy do not count; a content that goes to the engine's temporary name counts when it leaves it other than back to a real name; the review of 2026-11-28, finding 9; a delete is not cancelled by the same content arriving at another name at a later step, seed 1343; sixty deletes of one content count sixty; the review's finding 15); and each file once in a window, as the item it is, by its identity and not its path: one replaced, or moved, and then removed is one, the lead's MR1, `Items`). A confirmation counts only where the device shows a pause when it is given: one given ahead lets nothing through. What it lets go is exactly the plan it approved (the lead's ruling MQ12): each removal or overwrite of an item the pause showed, its entry, content and place unchanged since by anyone but the device's own engine (`approved_loss`, `ApprovalWatch`: on the disk, the content the pause showed where it showed it, followed back through the engine's own moves, with the same synced row, found through the person's moves, and no other writer at its entry since; on Hearth, the content the entry held, no other writer at it since, and the person's disk untouched at its synced row and above; an item with no synced row, by its path and every folder above it on the other side), until the settled point or the device's next confirmation, through any unrelated write, another device's among them. Every other removal or overwrite meanwhile counts afresh, and so does an approved item changed since: an old approval never lets a later burst through (the review of 2026-11-28, finding 7). An approved loss is also one that was due when the pause was shown (the third review's finding 7): on the disk, the item's entry gone from Hearth or holding another content in the snapshot the pause was shown in; on Hearth, the device's row gone or changed on the disk there; an item nobody touched that the pause did not show is no part of the plan and counts afresh. Each approved item lets one loss go. Only the confirmation of a `mass_change` pause opens an approval: confirming a root or instance pause is an outside event and approves nothing (finding 8). The stand-in and the checker count with one function (`files_changed_at`, `disk_losses`, `hearth_losses`) and the same settings (`CheckConfig::plan_defaults`, `QUIET_DAY_US`), each step at its own time. Which mounts and sides the pause named is read from the counts until a trace carries the pause's crossings (docs/model-needs.md): those the count before the confirmation and the approved plan together take past both thresholds count from the confirmation on, what came afresh since, and every other count runs on with the plan's files and what came afresh in it (the lead, answering the model's question); that is known when the approval ends, so its steps are judged then, each at its own place. And no pause where none is due: a mass-change pause confirmed with no outside event between the pause and its approval's end must name at least one mount and side so read (not judged where one came between, another device's write that changed Hearth among them: seed 7728). The lead's rulings of 2026-12-05 ("The mass-change guard's rulings of 2026-12-05" below): the line's quarter is of the files to stay, without the removals a running approval let go that are still pending; an approval covers only the change shown (a removal overtaking an approved replace, a replace with a later content, an item whose change went away as the device heard, an entry a backend act wrote again by its version: each counts afresh); and removals overtaking approved replaces, past the line by what the device knew, ask before the first. | `check_mass_change` |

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
folder, once for each move of that item out of that folder that a person of another side made since the last settled point, with the content the moved file has (R8: "an item that one side moved out of a folder which the other side deleted survives, at the place it was moved to"; never by a copy that merely exists elsewhere, the review of 2026-11-28, finding 5; the item known by its entry, never by its content, `item_places`: the third review's finding 3, seed 32975, where the deleting side had edited it first; "deleted only with its folder" judged by what the deleting device's engine observed, the lead's ruling on seed 14383); Hearth holds it under a name that is outside sync for the
device whose person replaced it (R21 part 2).

The two limits a trace by path had (R27 judged over the whole synced
tree; "both had" over the run) are gone with R50: both rules are
judged entry by entry, by Hearth's ids.

The limits that remain, said so that nobody takes them for strength
(the review's note 32):

- R19: a trace has no unknown hash; "the etag and size the device
  verified stand in for it" is not modelled.
- A denied or refused path, and a computer without a trash, last to the
  end of the run, and after the first one no window of that run is
  exact.
- "Server keeps the name" and "Hearth's place wins" are judged only in
  exact windows; elsewhere which version keeps the name is free (the
  version check sees only that both are kept).
- I2's "kept" accepts the content among Hearth's current files at any
  path, not as the conflict copy.
- The conflict copy of a refused edit is uploaded where the mount gives
  the right to create and not the right to update: 3.5's row says
  "listed as 'not uploaded: read-only'", 3.5.1 says a conflict copy "is
  uploaded"; the model chose the second where the person may create.
- Selective sync, end-to-end encrypted folders, symbolic links and
  special files are not in the model.
- The computer's trash is a record of what entered it: what the person
  or the system empties from it is not seen, and I1 does not ask how
  long the trash keeps a file (sync.md 2, the limits).
- R22 part 3 and R29: how a restore shows (a new epoch, `ahead`, an
  answer that cannot be true) is not in a trace; `admin restore` is one
  event to a judge.
- R46's "only for a cursor that moved since the last ack" and "when the
  token is `tokenRotateDays` old" are not seen in a trace: one ack per
  mount and one rotation between a settled point and the next event.

Where a guarantee speaks of something no observer sees, the checker
checks its observable consequence: I4 and I5 as "only saved contents at
real names", I11 as "no completed transfer redone", the mass-change
guard by engine runs between outside events (R1: "seen from outside").

### The proof that they bite

tests/common is a naive "perfect sync" that plays a scenario by taking
the model's own settled outcome after every act, one request and one
disk step at a time. tests/properties.rs runs it over random seeds and
requires zero violations, and reports which cells of the decision
table its merges reached (`MODEL_REQUIRE_CELLS=1` makes a missing cell
a failure: the gate of 3.5 and 7.2; the review's finding 35).
tests/mutants.rs breaks it on purpose, one defect each, and requires
the rule meant for that defect to report it (a violation of the
guarantee whose expectation holds the rule's own words: the review's
note 27) on a short scenario the unbroken sync passes:

| Mutant | Caught by |
| --- | --- |
| holds the synced content of an entry Hearth deleted, on primary storage, listed `no_trash` (the rule before the owner's ruling of 2026-12-06) | I10 |
| keeps a copy of what it takes away in `.hearthsync/` | I10 (R17, R52: `recovered/` unlisted) |
| takes a departed share's folder off the disk | I10 (R6) |
| replaces a file on Hearth by an upload alone | I3 (finding 11) |
| reads a root that vanished during its scan as empty | I6 (the local picture) |
| removes a file under its temporary name without the compare | I1, I2 (3.7 step 5) |
| drops the conflict copy, overwrites the local edit | I2, and I1 (the version is gone) |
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
| carries out a write planned before a restore on the restored entry | I3 (contract (l), E30) |
| answers a 412 `epoch` by sending the write again on the same epochs | I3 (contract (l), 6.8) |
| deletes 60 files without pausing | mass change |
| restarts the guard's counts at every settled point (R1W) | mass change |
| never ends a count after a quiet day (R1 (b)) | mass change (a pause not due) |
| takes a confirmation, also one given where nothing waits, as a standing answer that lets through whatever its engine does until the settled point, not only the items its pause showed (MQ12) | mass change |
| pauses before any round that deletes or overwrites a file | mass change (a pause not due) |
| records as synced the content a file held before its person's last edit (MR27's sequel) | I3 (R27) |
| records a new file's base at its present place after a lost answer, undoing the person's rename | I7 (the exact outcome) |
| takes a departed share's folder away after the person acted inside it | I10 (R6; the review of 2026-11-28, finding 10) |
| merges a person's folder at an arriving mount's place into the mount, unlisted | I3 (the lead's `mount_place_taken`; the third review's finding 5) |
| keeps an unsent edit waiting behind a mount that waits for a place, unlisted | I10 (the lead's ruling of 2026-12-04: holds keep no unsent content) |
| decides conflicts by modification time | I1 |

Rules the stand-in cannot provoke (it never crashes inside a swap, has
no slow timer, writes no trace by another runner's reading), and every
rule the model's review found without a proof that it can fail (its
finding 22), are shown on traces written by hand, once broken and once
kept, in src/check/tests.rs: a `deleted` marker sends the copy to the
computer's trash, never unlinked on the mount's flag (R37, R52); what
Hearth's writes kept of that entry lets a copy go whatever retention
did, and a coincidence elsewhere does not (R52, trash-outlived); the
accepted risk of a backend edit on a mount with versions, and the trash
required without versions (R52); `no_trash` true only without a trash,
and "Remove" (R52); the double fault and `recovered` (R24 (e)); the copy
before any request after a crash in the window (R24 (d)); a download
thrown away from its temporary name (finding 10); Hearth changed by an
upload alone (finding 11); the twin of R50 for both of R27's rules; a
synced row without an id and a write's `before` (R50, note 30); the
computer's trash no place after a restore (R22); acks and rotations
counted, the slow retry of a waiting item only, once per period, and
what follows a refused retry (R25, R46); `Event::Stuck`, the settle
bound, a disk change once settled, a device paused at `Settled`, a root
away at `Settled`; I1's last-copy rule and its exemption; I5 on Hearth;
I6's second rule; I8's three rules; a malformed conflict name; a
download repeated; each of I3's conditions; the mass-change guard by
mount, by file and by burst (finding 15); an arriving share's names
(finding 21); R15 on a device (note 41); a transient swap name at rest
(R53). tests/regressions.rs holds a companion beside each checker fault
the review found (findings 1, 2, 6): the same run one change away, which
the narrowed rule must still report (note 40).

tests/rulings.rs plays the scenarios the rulings name as their tests
(R21 (a) to (e), R22's restore-rollback, R13, R25's network change;
R42's clash-rename and clash-rename-freed, R43's kept-folder-returns and
kept-folder-file, R44's holds-denied, R49's continuation of R21 (d),
R51's waiting-near-miss, R52's replace-synced, unseen-edit-then-trash,
outside-delete and outside-replace, behind-the-back-remove and -edit,
trash-outlived, no-trash and mass-delete-from-web, R53's
swap-two-folders and rotate-three) and states each outcome as facts
about the run: the model must produce what the ruling says before it
judges an engine by it.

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
| R20 the hash check answers for current files only | Nothing changes: I1 is judged by what Hearth holds and what its writes kept of the entry, never by a proof given earlier. The hash check itself is `RequestKind::Other` to the model, and a settled device never sends it (R45). |
| R21 engine names, ignored names, the folder rule | Part 1: an entry on Hearth with an engine name must be listed `engine_name` at every settled point (I10); on a device it never is. Part 2: the filter, in `reconcile` and in every comparison (`check::outside_sync`); nothing outside sync is the subject of a request or changed by an engine step (I10); the generator renames into and out of ignored names. Part 3: the merge keeps the folder on Hearth and makes it again on the device, listed `kept_for_ignored`; a folder's delete is held to R27 for every file in it and takes along nothing the device lists as kept (I3); the folder made again must be listed (I10). |
| R22 ids and a restored server | A restore starts a resync without history for every device, judged until the next settled point (I6): nothing leaves a disk's real names unless Hearth's current files hold it or have held it since; nothing is removed from Hearth but what the device's own person replaced or deleted since. The same for a lost database (I12). I9 allows the conflict copies of part 2 and no others. Ids, epochs, cursors and 404s are not in a trace: parts 1, 3, 4 and 5 are the simulated server's and the engine's. |
| R23 numbers across storages | Not touched: a trace has no sequence numbers or cursors. |
| R24 the replaced file waiting for its check | I2 as the table above says; `DeviceView::temporary` apart from `recovered`; the listing `recovered` on `ListedAt::Recovered`, true only after a crash and a lost database, never removed (I10), and counted as kept by the version check. |
| R25 what a settled device sends | I7: the wait, one ack per mount, one rotation, the slow retry of an item listed `refused:locked`, `refused:quota` or `refused:scan_unavailable`; the scenario op `fault <device> network-change`, through which the run stays settled. |
| R26 a refused finish | Not touched: an upload session's requests other than its finish are not judged, and the outcome does not depend on them. |
| R27 I3 for a judge | `check_i3`: what a write removes, by entry id from Hearth's tree before the step, against the device's synced row of that id before the step; a row takes only what Hearth's entry of that id and the device's file at that row both had (R50). |
| R28 the token switch | Not touched. `RequestKind::TokenRotation` is allowed once settled (R25). |
| R29 finding a restore | Not touched: `admin restore` is one event to a judge, noticed by the server or not; how it shows (a new epoch, `ahead`, an answer that cannot be true) is the simulated server's choice, and R22's checks start at the event either way. |
| R30 what one answer shows | Not touched: the model knows a mount by its path in the person's tree, which an owner's rename of the shared folder does not change. |
| R31 a mount that is gone, one that is down | I10: a folder newly listed `no_longer_shared` must be that of a mount that left, at the step it is listed. A storage that is down is no event of the model and changes no snapshot; I1 holds through it as always. |
| R32 `device_revoked` | Not touched. |
| R33 typing the code, R34 guests | Not touched (the grant; who may sign in). |
| R35 `owner` | Not touched: a refusal for quota is `admin refuse <path> quota` in a scenario, by path. |
| R36 events | Not touched: the model has no event stream; a wake-up is a step of the scenario. |
| R37 a change of kind behind Hearth's back | A backend act is the operator's `admin backend-delete`, `backend-retype` (and `backend-edit`, R52); nothing of what it removes is in what Hearth's writes kept, so the device's copy goes to the computer's trash (I1 never reads a mount's flag). |
| R38 `replace.ifHash` | Not touched: a refusal's `failed` name is not in a trace, and `replace` is not built. |
| R39 times on an S3 store | Not touched: times decide nothing in the model; an mtime only names a conflict copy. |
| R40 a create whose folder moved | Not touched: a trace has paths "when sent", and the simulated server has one thread. |
| R41 between the backend and the rows | Not touched: the server's inside. Its consequence for a judge is that Hearth's tree holds only whole, saved contents, which I5 checks at every step. |

Readings the model had to choose where a ruling leaves room are in
docs/contract-questions.md (M18, M19, answered by R42 to R53; M20 and
M21, new).

## The rulings R42 to R53, one by one

The rulings of 2026-11-27 (sync.md 3.17), with R52 as Maintainer decided it
the same day (and section 12, answer 8, as he confirmed it):

| Ruling | The model |
| --- | --- |
| R42 Hearth renames an item into a name another item here holds | The merge's stage 8: the renamed item keeps the name it has here, listed `other_name` on the device and `name_clash` on Hearth, and syncs by identity; where Hearth also moved it to another folder it follows there under its own name when that is free (point 4), for R10's case too. The pairing without a base (its last point) is the stand-in's: a disk name keeps its entry only when Hearth has that very entry at exactly that place. Table test `r42_an_item_kept_under_its_name_follows_hearths_move_where_the_name_is_free`; rulings `r42_clash_rename_and_freed`. |
| R43 the folder kept for ignored files, and its name | A folder of Hearth's of the same mount, not a mount's root, at the kept folder's name: one folder; a file waits, listed `name_clash` (stage "3.14" of the merge, and stage 8). Rulings `r43_kept_folder_returns`, `r43_kept_folder_file`. |
| R44 a folder sync would remove, holding what cannot sync | The merge keeps it on that side alone, listed `holds_listed`, never made again on Hearth (stages 6 and 9; the review's findings 7 and 8); the checkers require it, and the folder, at a settled point (I8 explains the folder only by that listing). Held as R43 says ("A folder so kept holds its name as R43 says"): a folder of Hearth's of the same mount at its place and name makes the two one, and the listing ends (`join_kept_folders`; seeds 10544, 11162, 12047). Table test `r44_a_folder_hearth_deleted_stays_on_the_device_alone_for_what_cannot_go_up`; rulings `r44_holds_denied`. |
| R45 the hash check and a settled device | Nothing: a settled device's hash check is `Other`, against I7. |
| R46 the slow retry, the ack, the rotation | `Quiet`: one attempt per listed item per period of the slow timer (`CheckConfig::slow_period_us`), for a lock per two minutes (`lock_period_us`) and once more; a retry refused again followed by no other request for it until a wait; 404, 409, 412 end the device's quiet; acks and rotations as before. Unit tests `r46_*`. |
| R47 R24 (b) in a trace | Nothing new: `check_i2`'s three rules; the comment names docs/observation.md section 1 (the review's note 25). |
| R48 a resync without history as time goes on | `resync_without_history` with R48's two points made exact: "by the engine's hand", and a removal from Hearth only of what the person changed after the engine had taken it up since the loss. |
| R49 how long "listed once" lasts | `DeletedFolders`: required from the person's delete until the folder is no longer empty on the device, the database is lost or the mount resynced without history (a restore, the mount leaving or returning). Ruling `r49_a_folder_that_came_back_is_an_ordinary_folder`. |
| R50 entry ids in a trace | Every tree but a disk's carries ids; every request about an entry names it; I3's two rules and the version check's retirement are by id. |
| R51 a waiting item, and a rename onto its name | Stage 7: two entries Hearth holds are never made one; the device's moved item steps aside under a conflict copy's name, for equal contents too. Table test `r51_two_entries_of_hearths_are_never_made_one`; seed 562; ruling `r51_waiting_near_miss`. |
| R52 devices keep no copies; the computer's trash | No holding area in the trace or the stand-in; I1 for that entry, by Hearth's per-entry record and the computer's trash; `outside_change` counted apart; `no_trash` and "Remove"; `recovered/` the one engine place. See the checkers' table, and the rulings `r52_*`. |
| R53 names swapped on the device | The stand-in carries a circle of moves through one transient name `<name> (swap <device>, <time>)`; R15 allows a transient name at a settled point only where its device lists `swap_interrupted`. Rulings `r53_swap_two_folders`, `r53_rotate_three`. |

## Rulings of the lead

The lead's rulings the model rests on, in the lead's own words, each
with its date and the case it came from. A checker that applies one
names it in its comment.

### Hearth is source of truth (Maintainer, 2026-12-06), and R55 as he amended it the same day

The owner: "Hearth is source of truth." When a change came from Hearth
(an edit, replace, move or delete made on the web, by another device or
behind Hearth's back), the device takes Hearth's state. The device's
synced content that such a change replaced or removed is no loss,
whatever the mount keeps: it goes to no trash and is held nowhere. What
stays protected is what Hearth never received: unsynced local edits and
true conflicts keep their conflict copies, I2's put-back and the trash
rules as before. Amended (R55): outside storage, a mount of kind
`external` or `remote`, keeps the computer's trash: synced content Hearth
replaced there without versions, or removed there without a trash, goes
to the computer's trash, or stays listed `no_trash` where the computer
has none; losing it there is I1's. Everywhere else (home, shares, team
folders, libraries, with versions or trash off, and every `deleted`
report) the device follows Hearth with no copy kept.

Built: I1 passes such a removal (`Removal::changed_on_hearth`: an entry
whose synced row held exactly the content, the device's file standing
for it, and Hearth no longer holding the entry with that content before
the step), unless the row's mount or the entry's mount now is outside
storage (`ServerView::on_outside_storage`; the row's mount is known by
identity, its root entry above the row in the device's synced tree,
wherever Hearth moved the mount since: the thirteenth review's finding
2, a removal on outside storage after `admin mount-move` read as one in
home; the stand-in finds the mount the same way); a file Hearth never
received (no synced row at its path holds its content) that an engine
step takes from its path or writes over, while its bytes go to no new
place, is I1's at that step, though the same bytes sit at another name
(`Removal::unreceived_taken`; the thirteenth review's finding 1: that
other name's entry may be Hearth's to change next, and the bytes then
leave with no report); the `no_trash` listing is
true only there (`listing::hearth_lets_it_go`); the stand-in follows
Hearth with nothing kept elsewhere (`hearth_keeps_nothing`). The mutant
`HoldsWhatHearthChanged` keeps the old rule on primary storage and is
reported (I10, an untrue `no_trash`). Tests: tests/source_of_truth.rs
(E85 and its sibling, deletes and replaces where nothing is kept, a
backend edit, seed 68361, outside storage keeping the trash, and a local
edit before Hearth's replace keeping its conflict copy). Earlier tests
that pinned the trash on primary storage now pin "follow Hearth, no
copy"; those about the `no_trash` listing's truth run on outside storage.

### The simulator's fresh range 71000 to 71399 on 478b5df: M34 to M36 (2026-12-15)

Three readings of the model's own, each the model's fault by the plan
and the contract (docs/sim-findings.md has the scenarios):

- M34, seed 71061: a file the person moved out of a folder, whose
  entry and folder Hearth deleted, removed by the device after it had
  already let go of the folder's synced rows. I1 (`Removal::rows_when_moved`)
  and I2 (`unsynced_not_kept`) read, where no synced row holds the
  content any more, the row the file stood for when its person moved
  it, with that content: the file is still that entry's synced file.
- M35, seed 71148: the settled outcome's "retired once" record
  (`check_versions`, `retired`) is cleared for a file when a person or
  the backend writes a content into it again: that is a new version,
  and a later replace retires it again. "Once" is for two people
  replacing one version.
- M36, seed 71282: a synced folder kept for a new item the rights
  refuse (`read_only_create`) lets go of a synced, unedited item whose
  entry Hearth deleted, as `mount_place_taken` does by the lead's ruling
  on the seventh review's finding 2 (`touched_listed_items`). The
  permissions row lists the new item; I10 covers what cannot sync, and
  Hearth's delete of synced content syncs (R55).

### Seeds of span 68000 and the simulator's model-only list on a98d893 (2026-12-06)

- Seed 69578 (a stand-in fault): a share left and came back at another
  place (its own taken meanwhile) while the device was offline. Only a
  mounts answer tells a device that a mount left; this one never got one
  while the share was away, so to it the mount moved (contract (o)). The
  stand-in told it of the leave and the return at the return.
- Seed 69736 (a checker fault, the settled outcome): a file renamed out
  of sync, edited there and renamed back in, unseen by its engine, is
  live again with what it holds; the content the edit replaced stays
  retired.
- M10 (both sides; the lead's measurement on real APFS): on APFS and
  HFS+ two names are one where NFC and full case folding make them one
  (`Straße`/`STRASSE`, `ẞ`/`ss`), which the engine's simple folding keeps
  apart. The merge, the stand-in and the `name_clash` truth read
  `name::one_name_key`, which joins what either key joins.
- Seed 22960 (a checker fault, the exact outcome): a folder carries no
  time in a trace, so the stamp of a folder's conflict copy is not
  compared.
- Seed 20711 (a checker fault, I8's rule for an item moved into a
  folder the device cannot hold): a row still in the snapshot of the step
  that lost the base (a confirmed replaced root, a restore) was read as
  synced afresh; a row counts from the step that writes it.
- Seed 22847 (the lead's ruling): a conflict copy is named after the
  device's name for the file, "the name the person knows": where the
  device cannot hold Hearth's new name and keeps its own, the copy takes
  that one, beside it.
- Engine faults (the model right; sent on by the lead): 22949, 22981,
  22899, 23103, 23187, and of the R27 group 22935 (the lead: no row is
  taken up for a content not read in this life of the database; 20530,
  22967, 22968 and 23051 below), 23157 (the lead: `recovered/` only for the
  temporaries of operations the engine does not know, after a lost
  database; a known download's temporary is resumed or discarded, a root
  that vanished between changes nothing). 23103 the lead confirmed where
  the volume tells a new file from an edit (birth time or file id); on a
  volume without birth times (NFS) the engine's reading of the new file
  as the deleted file's edit is allowed. The model allows it as it
  stands: by 3.5's rule for an edit the rights refuse, Hearth's version
  is restored at the name and the edit kept as a conflict copy that
  goes up where the person may create, the outcome of the new item's
  reading too; the trace of the edit reading with the person's delete
  and new file passes on `nfs`
  (`sim_23103_without_birth_times_the_new_file_may_be_read_as_an_edit`).
  The engine's old outcome (the new file kept at the name, listed
  `name_clash`, Hearth's file listed `read_only_edit` and never back) is
  no outcome of either reading and is reported on `nfs` as elsewhere (I8,
  I10, I7).
- Seed 22967 (the lead's ruling, after first classing it with R27's
  engine faults): "in use" is per operation (3.7); the fault refuses
  writes only, so a read of a file in use gets through and a row may be
  taken up from it. R27's unread files are the denied paths only
  (`check::Unreadable`); a file in use is no longer one. Seed 23051
  (the same in-use read) passes with it.
- Seed 22968 (a checker fault, R21 part 3): a `name_clash` listing of
  Hearth's folder is of its name; an entry below it that the device
  holds a synced row of, with Hearth's content, is one it syncs, and its
  person's delete of it (one by one, after the folder's delete was
  refused 412) is theirs to send.
- The thirteenth review's finding 3: `fault <device> corrupt <n>` alters
  the n-th download after it, as the scenario defines it, in the stand-in
  and in R19's excuse (`check_i4_i5`); both took the first, whatever `n`.
- Seed 20530 (a checker fault, R27's second rule; the restore helper's
  engine trace, core-fix-restore/.work/cfr-20530-enginetrace.log, shows
  the base never dropped): a trace by path showed Lap's row of
  `n1.md/n2.txt` gone while its folder was made a file and made again,
  and back under the new folder with the same id and content; R27 read
  that as a content taken up from a file the disk denied. A row whose
  device's last row of that entry, in this life of its database, held
  the very content is the same row (`check::RowsHeld`).

### MR27 (2026-11-28; the simulator's race family, R27)

"R27, how an item is followed: R27 means a base takes up only a content
that both sides held. The device held it in the file the request read.
Judge it by the item: its file id, followed through the person's own
renames. Never judge it by the path at the end of the step. A base whose
content the device's file never held is a finding."

The sequel (the window): "R27's window runs from the device's read of
the content to the step that records it. A content counts as both
sides' only if it is (a) held by the item before or after the step, at
its path or followed through renames, or (b) the hash of that item's
latest read in the window, matched by entry or followed path. An older
content of the file does not count. A later edit or delete is a new
change by the person, judged at the next settled point."

### MQ5 (2026-11-28; the simulator's quick seed 126)

"A person's own file at an engine name is ignored (R21: never sent,
never listed). The engine never removes or overwrites it unless a
journal operation names it as its own temp. An orphan in the engine's
temp place goes to `.hearthsync/recovered/` (R52), never deleted. The
trace keeps such a file. I1 holds for it: it must still be on the
device or in recovered/. It is left out of 'must reach Hearth or be
listed'."

### MQ6 (2026-11-28; quick seed 74)

"An edit is a change of content, decided by hash, never by time. A
write that leaves the bytes the same is no edit, so a delete on the
other side wins. 'Edit beats delete' is judged by a hash that differs
from the base."

### MQ7 (2026-11-28; quick seed 60)

"root-back brings the original disk back with everything it held.
root-replaced put another folder at the root's place for a while (I6:
never read as a deletion), and the original was never touched. Its
contents are the person's saved content, which the engine uploads."

### MQ8, now the engine's E29 (2026-11-28; quick seeds 13, 147, 23)

"An operation leaves the journal only after everything it did on disk
is durable, the removal of its temp file included. The model keeps its
rule: `recovered` only after a lost database."

### MQ9 (2026-11-28; quick seed 23)

"After a lost database the engine cannot tell its own download stub
from a person's file. So any non-empty orphan of its temp place goes to
recovered/ and is listed, and the model accepts that listing as true
even for bytes never saved. An empty orphan is removed and not listed."

### MQ10 (2026-11-28; quick seed 43, the simulator's E32)

"Contract 6.8 stands. After an `epoch` resync there is no base (R22),
and every device content that differs from Hearth's restored content
becomes a conflict copy and is uploaded. A copy is right when the
sending device holds that content on disk as its step begins. A copy of
a content the device no longer holds is a finding. One copy per losing
version (I9)."

### MQ11 (2026-11-28; the simulator's r29-restore-without-new-epochs)

"Hearth can find a restore made by hand only at a later request, where
it renews the epochs. The simulator records a distinct event at that
request (`admin restore-found`). An epoch change is accepted only at an
admin restore or at that event. Anywhere else it is a finding."

### R1W (2026-11-28; 13 quick seeds, seed 19)

"By R1's own text, 'between two confirmations, an engine that is not
paused never removes or replaces more than that in one mount on one
side'. The window runs from the last confirmation of that mount and
side, or the first start. A settled point, an admin act, a web act, a
person's act and a fault end nothing."

The follow-up: "A confirmation answers only the mount(s) and side(s)
its pause named, and restarts those counts; every other count runs on.
The plan the person approved is not counted against the new window, up
to the next outside event concerning that device." And: "A pause
already asking never runs out."

MQ12 (2026-11-29; the simulator's quick seeds 23, 61, 85, 99, 119, 163,
165) refines "up to the next outside event": "A confirmation approves
exactly the plan that was shown: those items, with the contents they
had then. The approval stays valid for those removals or overwrites,
whatever unrelated writes happen meanwhile, including another device's
upload of a new file. The approval does not cover: any removal or
overwrite outside that set: it counts afresh in a new window; an
approved item whose content or place Hearth or a person changed since:
that is a new decision, and it counts afresh." And: "'Unchanged' is
decided per approved item: its entry, with the same content hash and
the same place as when the pause showed it. An item stays approved
while all three hold." Built in `check_mass_change` (`approved_loss`,
`ApprovalWatch`) and the stand-in. Readings of the model's own, for
what the ruling does not name, each from a seed of the run on the way:
"changed since" means changed by anyone but the device's own engine,
whose steps are the approved plan at work (seed 963: the device sent up
its person's folder move, then the deletes the plan held); a synced
row is found through the person's moves on the disk (seed 963 again);
an item the engine itself moved as the plan asked (Hearth's rename the
pause already showed) is followed back to where the pause showed it
(seed 239); and an item with no entry (a file under an ignored name that
its folder takes along) stays approved while nobody else wrote at its
path or a folder above it (seed 3183).

The lead's ruling of 2026-12-05 on MQ12 (the simulator's seed 20619):
"MQ12 as written stands (an approved item whose place or content
changed after the confirmation counts afresh), but 'changed' binds a
device from the moment it has HEARD of the change: a Changes answer it
received (or its own look, for a change on its disk). A step it carries
out under the approval before that news reached it is covered, exactly
as R1's count is made from what the device knows when it plans (the
21253 ruling)." Built in `ApprovalWatch`: a write of another device, the
web or the operator binds the approval from the device's next changes
(or tree) answer after it (`unheard`); the person's changes on the
disk bind it at once, as the engine's looks follow its disk. The
stand-in reads the changes whenever another's write changed Hearth
since its last read (`Dev::news`), also where Hearth's tree ends as it
was (an entry moved away and back: `review3_m4_*`).
`ruling_mq12_an_approval_holds_until_the_device_hears_of_the_change`
(the move unheard: covered; heard: the replaces after the answer count
afresh, reported without a pause).

### R1's quiet day (Maintainer, 2026-11-28; the plan at Hearth main 6ed0732a)

The plan's text: "R1, the quiet day (Maintainer, 2026-11-28: 'fewer
questions'). A mount and side's count runs between two confirmations
and also ends after 24 hours (86,400 s) of the device's elapsed time
with no counted removal or overwrite in that mount and side; the next
counted change starts from zero. Elapsed time is the device's monotonic
clock, sleep included, with a boot id; it is never a difference of wall
times, so a skewed or jumping clock never ends the window early. Across
a reboot only the time the device was running counts; time it was off
never does. A pause already asking never runs out, even across a
restart. When unsure, the count goes on. A sudden mass change arrives
within minutes and is still caught; a slow one spread over more than a
quiet day is not, and Hearth's trash and versions are the way back. The
setting cannot be lowered below a day (both)."

### E35 (2026-11-28; the simulator's rulings/r52-no-trash)

"One listing per item names the item and the reason. A NoTrash listing
on an item explains both sides: the device's old content staying, and
Hearth's new content not yet held, both waiting on the person's Remove
(3.7, R52). A listing on another item, or none, is a finding."

### Seed 3861 (2026-11-28)

"`name_clash` blocks the name only. Only the name stays behind (R10,
R42); the item's content keeps syncing through its pair in both
directions. I2 holds for a download into it: a local content that
differs from the base becomes a conflict copy. Its content's sync is not
'touching a listed item' for I10; only a change to its name or place
would be."

### Seed 9779 (2026-11-28)

"R4's listing of the second spelling lasts while two spellings on the
device compete for one name. Once the first spelling has left that name
(as a conflict copy), the second is an ordinary local creation against
Hearth's item. By the creation row it is renamed to a conflict copy (an
NFC name of the client's) and uploaded, and Hearth's file comes down.
The merge must be a fixed point: the same outcome merged at once or
round by round."

### Seed 13984 (2026-11-28)

"While an item listed no_trash stays on the device at a name, the
device still holds that name (R42), so a second spelling waits, listed
name_clash. 'Blocks nothing else' (3.7) means unrelated work is not held
up; it does not free the name the item occupies. After the person's
Remove, the second spelling is alone and goes up as by 9779. One device
item per Hearth path stays the invariant."

### Seed 14383, R8 (2026-11-28)

"The engine decides from the states it observed, never from the order
of watcher events. R8 applies when no observation the engine made after
the last settled point showed the folder present without the file. If
one did, the engine knew the file was deleted on its own, and cell D
applies. Judge it by the device's observations in the window."

### The simulator's seed 43, E41 (2026-11-28)

The case: "1. The device's `K\u{212a}` (Kelvin sign) goes up as a new
entry beside Hearth's `kk`, which is listed name_clash and untouched.
That much is right. 2. The person then deletes their Kelvin-sign file
and makes a folder named exactly `kk`. 3. The engine treats that as an
ordinary creation conflict: Hearth's file `kk` steps aside on Hearth as
a conflict copy (3.5, R11), and the folder goes up as `kk`. The model's
I10 reports the rename of Hearth's `kk` as touching a listed item."

The ruling: "A name_clash listing lasts only while its reason holds
(the 9779 rule). The clash that existed only under the volume's rules
ended when the person deleted their file. From then on 3.5's creation
row applies at the exact name. Make I10 end a listing when its reason
ends, and add a test both ways." (`touched_listed_items`; regressions
`sim_seed_43_*`.)

The lead again (2026-11-29), the seed still failing on the simulator:
"The ruling stands: a name_clash listing ends when its reason does.
Once the person deleted their Kelvin-sign file, Hearth's `kk` stepping
aside as a conflict copy is 3.5's creation rule." The simulator's
engine moved `kk` aside before it sent the delete of the Kelvin-sign
file; the reason still read Hearth's entry of that file as the clashing
item. An entry the device synced and its person took off the disk holds
no name there (`listing::hearth_item_clashes`; regression
`sim_seed_43_the_clash_ends_at_the_persons_delete_whatever_is_sent_first`).

### The simulator's E46, MR-E46 (2026-11-28; its quick seed 172)

The case: Hearth renames a folder from an ignored name (`Thumbs.db`) to
an ordinary one (`Shown`), with `Report.pdf` inside it. The engine
brings `Shown` and `Shown/Report.pdf` down; the model's I7 expected
nothing there.

The ruling: "The engine is right. By R21, an item renamed out of an
ignored name is from then on an ordinary item, so it and its contents
sync. The model's predicted outcome must bring both down." The fault was
the exact outcome's synced tree, which held Hearth's entries under
ignored names, so the rename read as a move on Hearth against a delete
on the device. A window's synced tree is now Hearth's without its
ignored names, as every device's is at a clean settled point
(`outcome::Window::from`; regressions `sim_e46_*` both ways).

### Seed 26800, R8 against row D (2026-11-29)

"A move by one person beside a delete of the same unchanged file by
another is row D of 3.5, or its mirror. The delete applies, and the file
goes to Hearth's trash. The one exception is R8: the file survives only
if the other side moved it out of a folder being deleted. A rename or
move within the deleted folder does not count." Built in the merge: on
Hearth's side an entry removed by a marker of its own (sync-api 6.10)
was deleted by itself, whatever went of its folder after
(`DeviceContext::removed_alone`, `IdTree::removed_by_themselves`); the
version check already read it so (`with_folder`). Regressions
`seed_26800_*` both ways, `seed_18115_*`; decision table
`r8_a_file_hearth_removed_before_its_folder_stays_d`.

### Seed 20536, one name on the volume and one content (2026-11-29)

The lead, answering the model's question: "When a file appears both on
the disk and on Hearth, unknown to the synced tree, with one name under
the volume's rules and equal content, it is one file (3.8, and 3.5's
creation row 'equal hash: adopt'). The file is Hearth's entry, and the
disk takes Hearth's spelling. Making it a case-only rename on the device
is right, since it is the same item. With different contents, the seed
43 rule stands: Hearth's file waits as name_clash, and the disk's file
goes up as a new entry." Built in the merge's stage 8
(`adopted_spelling`) and the stand-in (`adopt_identities` finds the
disk's file as the volume finds a name). Regressions `seed_20536_*` both
ways; decision table
`creations_one_name_on_the_volume_and_equal_content_adopt_as_one` both
ways.

### A folder at a new mount's place, `mount_place_taken` (2026-11-29)

The lead: the engine lists `mount_place_taken`, "a folder of yours
stands where <mount> would go". "A folder at a new mount's place
becomes that mount's root only if the device knew it as that mount's
folder before, or if it is empty, or holds only ignored or engine
names. A folder the person made, with content of their own, is listed
and left untouched, and nothing in it is uploaded. The exception is a
mount that left (R6), which takes the folder, listed no_longer_shared."
And: an upload from such a folder into the mount is I3's ("a write the
device must not make"); any loss on Hearth stays I1's. Built in
`listing` (the reason, true in exactly those cases; it keeps the folder
and the mount back on both sides), `check::check_mount_place_taken`
(I3), and the stand-in (`take_mount_places` lists and shuts the folder
out when the device meets the mount; the person's move of it away frees
the place). Regressions `ruling_mount_place_taken_*` both ways.

"Nothing in it is uploaded" is narrowed by the ruling of 2026-12-04
("Holds keep names and moves, never unsent content", below): the unsent
edit of a synced file the person moved into such a folder goes up, to
its entry and never into the mount. What stands of this ruling is the
person's own new files in the folder, which stay on the device with it
(the lead on the sixth review's note 7, below).

"Left untouched" is narrowed by the owner's "Hearth is source of truth"
(2026-12-06, above): an unedited synced item in the folder follows what
Hearth does to its entry, at its synced place (the seventh review's
finding 2) and where its person moved it into the folder (M44, the
simulator's seed 218215, 2026-12-22; `follows_hearth_there`).

With it, contract (o) (Hearth main f6fb4f35, sync-api 4, "A mount's
name"): a mount's path is a name in its folder; a write onto it is 409
`exists`; an arriving mount never takes a name a home entry holds and
is placed under the first free numbered name ("Team (2)"). The
stand-in's Hearth places it so (`free_mount_place`; a returning mount
keeps its place where it is free), and its one tree never holds a home
entry beside a mount of that name. The checkers read a mount's place
from the snapshots (`outcome::mount_placed`), never from the act's
name. Regression `contract_o_a_mount_arrives_under_the_first_free_numbered_name`.

### The lead's answers to the third review's questions (2026-11-29)

The third review (docs/reviews/2026-11-29-model.md, note 17) asked
three things the model had answered on its own. The lead:

- Q1, a lost database: "the device no longer knows a folder as the
  mount's. A folder at the mount's place whose every file equals the
  mount's file at the same path (same hash) is the mount's folder,
  adopted under I12, since nothing would be uploaded. A folder with any
  file that differs, or that the mount lacks, is listed
  mount_place_taken and left untouched, and nothing in it is uploaded.
  Exactly one of the two is accepted in each case, not both."
  Worded again by the lead on the simulator's quick seed 20377
  (2026-12-02): "the folder is adopted only if every item in it, files
  and folders alike, is the mount's at the same exact path; files must
  also have the same hash. Any item the mount lacks, even an empty
  folder, means mount_place_taken, because adopting it would create that
  folder in someone else's share." Built in `listing::holds_own_items`,
  which the checker and the stand-in both ask; regression
  `sim_20377_an_empty_folder_the_share_lacks_takes_its_place` (both
  ways). And (2026-12-02): "exact in Q1 is meant literally, all the way
  down. After a lost database, the folder is adopted only if every item
  below the mount's place matches the mount's item at the same exact NFC
  path, with files by the same hash. A name that differs only in case,
  or matches only as a case-folding volume reads it, counts as an item
  the mount lacks, and the folder is listed mount_place_taken. ... The
  seed 20536 ruling, equal new files under one volume name being
  adopted, is a general adoption rule outside Q1, and it stands. Q1 is
  the narrower, cautious case of a lost database." Built in
  `listing::mount_holds_below` (exact NFC); seed 7137's earlier reading
  is withdrawn. Regressions
  `seed_7137_a_case_variant_of_the_mounts_file_takes_the_place` (a
  case-only difference on NTFS, both ways) and
  `q1_exact_companion_the_exact_name_and_content_is_the_mounts`.
- Q2, an unsynced folder `team` at mount `Team`'s place on a
  case-insensitive volume: "this is R42, not mount_place_taken.
  Contract (o) compares exactly, so `team` is the person's home folder
  and uploads into home as usual. The mount `Team` waits, listed
  name_clash, and the holder is untouched."
- Q3, a departed mount returning at another place (it left from `Team`,
  home took `Team`, it returns as `Team (2)`): "It is the same mount by
  identity, and it is synced where Hearth places it, at `Team (2)`. The
  old departed folder at `Team` stays as R6 says, listed
  no_longer_shared, until the person acts. It is never moved or merged.
  Home's `Team` waits as a name clash on that old folder (R6: 'something
  else on Hearth later wants that name') until the person acts."

Built in `listing::place_taken` (exact place; the folder a synced row
there was made for, naming an entry Hearth has, `History::folder_stands_for`,
or the folder the device knew as the mount's, `History::knows_folder`,
takes none; every file equal to the mount's is the mount's), the
tree-based `check::check_mount_place_taken`, and the stand-in
(`take_mount_places`, `share_back_on`). The knowledge is of the folder,
not of the mount (the fourth review's finding 1): a folder becomes known
at the step its synced tree comes to hold the mount's root at the
mount's place (or at the run's start), never at a later step where the
row merely stays; it is followed through every move of it on its disk,
the person's and the engine's, but not through Hearth's move of the
mount; it ends when the disk no longer holds a folder at its place
(deleted, made a file), when the device loses its database and when its
person confirms a replaced root. A restore's resync (R22 part 2) drops
what the device held from Hearth, not which local folder is the mount's,
so after a restore the folder is merged by R22, not shut out. The
stand-in knows the same folders by their nodes (`Dev::known_mounts`).
Regressions `review4_finding_1_*` (probes A and B, both ways).
Regressions `review3_q1_*`, `review3_q2_*`, `review3_q3_*`, both ways.

### Contract (p), the organisation's encryption policy (2026-11-29)

Contract (p) (Hearth 4a7f1208): under an organisation's "end-to-end
required" policy, POST /sync/folders for a plain folder directly in
home's root is refused 403 `e2ee_required`. The lead: that is a
refusal of that create alone; the folder is kept and listed with its
reason (I10); there is no repeat in a loop (I7); nothing else is
blocked.

The lead on retries (2026-11-29, a first ruling of a slow-timer retry
withdrawn the same day): contract change (q), being written, adds a
"policy changed" event in the home mount's feed; on it the device
retries each `e2ee_required` item once; there is no timer retry, and
R25 is otherwise unchanged. Until (q) exists the model builds (p) as a
refusal with no retry: no repeat of a refused create at all.

Contract (q) (Hearth main cf74324b, feature
`policy-events`) is that event: a `policy` item in the home mount's feed
whenever the person's effective policy changes, on which the client
retries once each item it holds refused `e2ee_required`, and once after
a listing of the home mount (a resync); such items are not on the slow
timer. The lead: the model expects no repeat of a refused create until
such an item arrives, at most one retry per refused folder per item,
and the folder synced after an item that lifts the policy. In a trace
the item is the `admin e2ee-required` step that changes the policy (one
that leaves it as it was makes none); the listings of home are a lost
database (that device), a restore, a restore found and an expired
cursor (every device). The contract adds: "Where `e2ee` is `required` the
retry would only be refused again, and a client may skip it", so none
or one retry per item is accepted. The contract names no listing reason
of its own ("keep the local folder and report it"). The lead ruled a
reason of its own, `e2ee_required`, rather than a generic `refused:`
code: "The person needs a distinct reason ('your organisation requires
end-to-end folders here') rather than a generic refusal." The engine's
author writes it into docs/observation.md.

The lead on its listing (2026-11-29; the reason named as ruled after
it): "A folder refused with e2ee_required is listed once, as the
folder. The items inside it are held by that one listing and are NOT
listed separately. That follows the plan's pattern for a held folder
(R6, 3.14, kept_for_ignored: 'listed once')." The checker reports a
missing listing on the folder (`check_e2ee_refusals`), and any listing
on an item inside a folder listed `e2ee_required` or `no_longer_shared`,
whatever its reason, a name Hearth refuses among them
(`listing::is_true`, `Listings::inside_folder_held_whole`; the fourth
review's finding 4). The stand-in lists only the folder (`listed_once`).

Contract (q)'s retry count is reset only by a person's act at the
refused folder or above it (deleted and made again, moved away and
back: a new folder, whose create is new); an act inside it (a new
file, an edit, a copy out) leaves the same folder, refused, and allows
no retry: "Nothing else retries these items" (the fourth review's
finding 3).

### The name refusal wins (2026-11-30; seeds 2963, 3576 and others)

A top folder whose name Hearth refuses (13: blank, too long, reserved)
under the encryption policy. The lead: "the name refusal wins. A
folder listed for its name is never sent, so the e2ee check skips it."
`check_e2ee_refusals` asks no `e2ee_required` listing of such a folder
(`unlisted_refused_folders`); its `name_refused` listing is judged as
any other, and an `e2ee_required` listing of it is untrue: Hearth never
answered it so (`listing::e2ee_refused`; the fourth review's finding 7,
`review4_finding_7_the_name_refusal_wins_both_ways`, which also holds
the skip where an engine sent the create all the same). The stand-in sends no create for it, nor for a folder it
holds back as `denied` (seed 4530).

### R-E2EE-MOVE (2026-11-30; the simulator's seed `re2ee-a-synced-file-moved-into-a-refused-top-folder`)

The lead: "A synced item moved on the device into a top folder refused
e2ee_required waits with the folder. It is not a delete; R21's
ignored-name rule does not apply. Hearth's old place is left exactly as
it is: not deleted, not downloaded back, not listed on its own. It is
excused under I8 while the folder's one e2ee_required listing stands, and
that listing covers everything waiting on it. Once the folder is created,
the move is sent as an ordinary conditional move that keeps the entry,
and an edit on Hearth follows the ordinary rows. If the person deletes
the folder while it waits, that is their delete of its contents, by the
ordinary delete rows. Moved back out, nothing is sent."

Built in `check::moved_into_held_folder` (I8 and the synced rows: an
item inside a folder listed `e2ee_required` that had the row's place, or
stood for its entry, before the person's moves), `other_name` on Hearth's
old place is now untrue (`Reason::keeps_folder_local` no longer names
`e2ee_required`), and the stand-in lists nothing there. The same reading
holds for an item of home the person moved into a share's folder before
the share left (R6, seed 24616). Tests `r_e2ee_move_*` in
tests/rulings.rs: it waits, then moves by id; moved back out, nothing
sent; the folder deleted, its contents deleted; and the companion (a
pointer, or no folder listing, reported).

The lead, on the simulator's quick seed 20137 (2026-12-02): "An item
waiting with an e2ee_required folder (R-E2EE-MOVE) is not shielded from
Hearth's own deletes. If Hearth deletes the item while the move waits,
the ordinary rows (plan 3.5) decide it, as for any pending move, and a
device-side edit still wins. Removing it from the device by those rows
is not 'touching a listed item'." Built in `check::touched_listed_items`
(`waits_for_an_entry_hearth_deleted`: an item inside the folder whose
every entry, by the rows of the places its person's moves took it from,
Hearth no longer has); an edited content's survival is I1's. Regression
`sim_20137_a_waiting_item_hearth_deleted_is_deleted` (the companion:
the same removal with Hearth still holding the entry is reported).

### R52 widened: a `trashed` removal on a mount without versions (2026-12-02; the simulator's seed 7122)

The lead: "A `trashed` removal on a mount that keeps no versions also
goes to the computer's trash, unless the device can show that Hearth's
trash holds the very content it is removing (for example, the trashed
entry's hash equals the local content's hash). The reason: with trash
on and versions off, the device's synced content may already have been
replaced on Hearth before the delete, so Hearth's trash holds the newer
content and nothing of the device's. I1 says the device keeps it in the
computer's trash whenever Hearth keeps nothing of what leaves. R52
assumed the predecessor is among the trashed file's versions, which is
false on such a mount."

The model already read it so: I1 and R52's `no_trash` judge by the
contents Hearth's writes kept of the entry (`ServerView::kept`), never by
how a removal is reported, and the stand-in trashes by the same test.
Regressions `sim_7122_a_trashed_removal_without_versions_keeps_the_devices_content`
(the run without the computer's trash reported, I1) and
`sim_7122_companion_hearths_trash_holding_the_content_needs_no_computer_trash`.

### Probe C, a mount's folder deleted and made again (2026-12-01; the fourth review's note 12)

The case: offline, the person deletes the synced mount folder and makes
a new folder of the same name with a file of their own, before the
device observes anything. The lead: "The engine detects moves by file
identity, so the new folder is not the folder the device knew. It is
listed mount_place_taken, left untouched, with nothing uploaded into
the share. The old folder's disappearance follows the plan's existing
rules for a mount's folder deleted on the device; judge it by those,
add nothing new. The checker must accept exactly that."

Built in `listing::place_taken` (the synced row at the place was made
for the old folder, `History::folder_stands_for`, and the device never
knew the new one, `History::knows_folder`), `check_mount_place_taken`
(the upload into the share reported, I3; the folder unlisted at a
settled point reported, I10), and the settled outcome: the merge knows
nothing of a mount's place and would read the new folder as the mount's
root, so a window whose device holds, at a present mount's place, a
folder other than the one the window began with is not exact
(`outcome::mount_folder_replaced`); the general statement judges the
old folder's delete as for any mount's folder deleted on the device.
The delete alone stays exact. Regressions
`review4_probe_c_a_mount_folder_deleted_and_made_again_is_the_persons`
and its companion. The generator's fifth stream makes the case, and
probe A's (the share away between the delete and the new folder).

### NTFS and a file in use (2026-12-01; seed 3669's reading, the fourth review's note 12)

The lead: "The engine may attempt a move of a folder that holds a file
in use. Where the system refuses the move (a sharing violation), the
move waits as plan 3.10 says for in-use items, and is tried again
later. It is never forced. The model must accept both outcomes: the
folder moved with the file, where the system allows it, or the move
waiting while the file is in use. It must report any outcome where the
file in use is changed, lost or overwritten."

Built in `listing`: an `EngineAction::DiskRefused { reason: "in_use" }`
at a folder counts for every file in use at or below it
(`History::note`), and Hearth's end of a pair whose device end holds a
file listed in use (two refusals) is truly listed `in_use`: the moved
folder waits, `other_name` on the device's folder, `in_use` on Hearth's.
`check_in_use` reports a change or loss of the file in use either way.
Regressions `ruling_in_use_a_folder_move_either_goes_with_the_file_or_waits`
(the stand-in's run, and the run with the move refused twice and
waiting) and its companion (the file changed, the file lost).

### A mount's folder removed or moved on the device (2026-12-02; seeds 35929, 27879, 43461, 22635)

The contract (sync-api 5.2): "A mount's root entry cannot be moved,
renamed, deleted or replaced through this API (403 `mount_root`)". The
plan had no row for the person's act on a mount's folder; the probe C
ruling's "the plan's existing rules for a mount's folder deleted on the
device" meant this one. The lead:

- Deleted (or a folder above it): "Deleting a mount's folder on the
  device is never sent to Hearth. No DeleteFolder of a mount's root, and
  nothing inside it is deleted on Hearth: a person cannot empty someone
  else's share by deleting its folder." The device lists the mount
  `mount_root_missing` once ("the folder of this mount is missing on
  disk; nothing is changed") and changes nothing on either side. The
  folder is not downloaded back; it stays absent until the person asks
  to sync the share again, the database is lost, or a replaced root is
  confirmed (E56): then it is made again.
- Made a file, or a folder of the person's own made there (probe C):
  "the item at the mount's place is the person's own, listed
  mount_place_taken; nothing of it is uploaded into the share, and
  nothing is sent about the root."
- Then Hearth moves the mount away: the place is free, the person's
  item there is an ordinary home item and goes up into home; the mount
  at its new place stays `mount_root_missing`, not downloaded.
- Renamed or moved (after R10): the move is never sent; the folder
  stays where the person put it, the device end of a pair whose Hearth
  end is the root, listed `other_name:<Hearth's place>`, and Hearth's
  root listed `mount_root`, "the contract's own word. Make no new
  word." While the pair stands everything inside syncs through it by
  identity, both ways. Moved back, or the mount moved by Hearth to where
  the folder is, nothing is sent and both listings end. Moved into
  another mount's folder, it stays the pair of the same mount. If the
  mount leaves meanwhile, R6 applies to the folder where it is.
- "The stand-in must never send a Move, delete or retype of a mount's
  root. The checker must report any request that would delete, move or
  replace a mount's root, under I3."

Built in `check::check_mount_roots` (I3: a delete or move of a present
mount's root entry, or a move onto a mount's place, whatever Hearth
answered; I10: at every settled point a mount whose folder its device's
person removed is listed `mount_root_missing`), `History::root_missing`
(begun where a known folder, `known_folders`, leaves the disk at its
person's delete or change of kind while the mount is there; ended by a
lost database or a confirmed replaced root), the listings' truth
(`mount_root_missing`, `mount_root`, and `place_taken`: any item at the
place of a mount whose folder is missing takes it), the merge
(`Listing::MountRoot`: a mount's root moved by its person keeps Hearth's
place, the device's folder where the person put it), the settled
outcome (a window whose device lost the mount's folder it began with is
not exact, `outcome::mount_folder_replaced`; what is in a removed mount
is retired by nothing), and the stand-in (`roots_missing`, held back on
Hearth's side by `hold_back`). Regressions in tests/regressions.rs:
`review4_probe_c_companion_the_delete_alone_is_never_sent` (with the
delete sent and the listing dropped, each reported),
`ruling_mount_root_missing_*` (a retype; probe C then a mount move, with
seeds 27879 and 43461; a lost database makes the folder again),
`ruling_mount_root_*` (a rename in place, with the move sent reported; a
move into a home folder with an edit and a new file inside; a move back;
the mount leaving while moved), `seed_35929_*`; seed 22635's regression
holds by it unchanged.

### The refusal that decided (2026-12-02; seed 10749)

A top folder under the encryption policy at a path Hearth also refuses
(`admin refuse`). The lead: "The listing names the refusal that actually
decided the item's fate, exactly once. It is never 'either'." If the
device sent the create and Hearth refused it, the listing carries the
code Hearth answered for that request, read from the trace; if the
device never sent it, because it already knew Hearth refuses that path,
the item carries that known refusal's code, and the e2ee check is
skipped for it, as for "the name refusal wins". One listing, on the
folder; nothing inside it listed. The checker reports a missing listing,
a second listing, and a reason other than the one that decided.

The checker already judged so: `check_e2ee_refusals` asks `e2ee_required`
only of a folder whose create Hearth answered so, and the listing's
truth judges a path refusal's code (`History::refuses`). The stand-in
listed the path refusal Hearth took up after its answer; it now lists
the answer it got (`hold_back`: the device's `e2ee_refused` ahead of the
path refusals). Regressions `seed_10749_the_refusal_that_decided_is_listed`
(both orders) and its companion (the path refusal listed after the
`e2ee_required` answer, reported).

### MR1, R1 counts each file once (2026-12-02; the simulator's quick seed 20119)

The lead: "Count each file once: a file that is replaced and then
removed is one file toward 'more than 50 files' and toward the
quarter-of-synced bound, not two. E31 counts a file once too." And:
"after a confirmed pause, removals of files confirmed only as replaced
are a new change and count afresh (MQ12: an approval covers exactly the
plan shown)." Count by item, since a replace changes the file id.

Built in `check/guard.rs` and the stand-in alike: a count holds the
files it counted, each once as an item, by its identity and not its
path (`Items`, `ItemNo`; `Counted`, `MassCounts` hold item numbers), not
a number; a plan crosses only where it adds an item not counted yet.
The lead corrected the first reading, which counted by path: "Count by
item: its identity, not its path. A file that is moved and then
removed, or replaced (a new file id) and then removed, is still one
item." On Hearth an item is its entry, followed through every move and
through a replace that puts a new entry id at the very path the old one
left in the same step; on a disk, which has no ids, a file is followed
by its path through the moves a step's shape shows, and keeps its item
while a file stands at its path (an overwrite in place). An approved
replace and a later removal of the same file sort as before
(`approved_loss`: the removal's content is not what the pause showed, so
it counts afresh), and the file is one in the count either way.
Regressions `mr1_a_file_replaced_then_removed_counts_once` (the
simulator's scenario
crates/sim/scenarios/rulings/r1-a-file-replaced-then-removed-counts-once.txt,
built by `mr1_scenario`; no pause, and a run without the guard not
reported) and its companion (thirty replaced and thirty other files
removed: sixty, reported without the guard, and the stand-in pauses);
`mr1_a_file_moved_then_removed_counts_once` (thirty files replaced, their
folder moved, then removed at the new place: thirty, where the count by
path made sixty) and its companion
`mr1_companion_moved_files_and_other_files_are_sixty`.

### R52 with no exception but E61 (2026-12-02)

The lead: "Maintainer's R52 sends a replace on a mount without versions, a
delete on a mount without trash, and every `deleted` removal to the
computer's trash, with no exception, even when Hearth holds equal
content elsewhere. The only exception: a `trashed` removal on a mount
with trash but no versions (my E61 ruling) may skip the computer's trash
when a current file on Hearth holds the exact content."

The model had let any of Hearth's current files answer for a removed
content. Now I1 (`Removal::on_hearth`) takes Hearth's current files
only where an entry the device held the content for still holds it
(nothing left Hearth: the entry moved), or, for E61's case alone
(`Removal::trashed_without_versions`: the entry gone with what Hearth's
writes kept of it, from a mount with a trash and no versions), any
current file of that content. A content with no synced row, which no
entry names, is answered by any current file as before. The stand-in
trashes by the same test (`hearth_keeps_nothing`). Regressions
`ruling_r52_*`: the three cases, each with Hearth's
`Team/Thumbs.db` holding the content (a name the device never syncs: a
copy on the device itself answers for I1 as "the same device under
another name"), trashed, and reported without the trash; the companion
is E61's exception (seed 7122's shape with a current file of the
device's content: no trash, nothing reported).

### A removed mount's folder and what Hearth moves into it (2026-12-03; seeds 9157, 9276, 14315)

The lead accepted the model's reading as a ruling:

- "A share whose folder the person removed (MountRootMissing) is not
  synced on that device.
- What Hearth moves into it from home leaves that device by the ordinary
  rows (R21 part 2's pattern); its content stays on Hearth in the share.
- An edit the device holds goes up as new in home."

Built in the stand-in (the merge is shown such a mount under an ignored
name, and `hold_back` keeps it on Hearth as it is). Regressions
`seeds_9157_9276_14315_a_folder_moved_into_a_removed_mount_has_left_sync`
and `seeds_4127_5061_a_file_moved_into_a_removed_mount_leaves_the_device`.

After the confirmation (seed 65625 of the spans on fa74156): sixty
files another device moved into such a mount leave the device by those
rows, a mass removal the guard asks about first. The approval's reading
(`check::approved_loss`, the plan a pause shows, `ApprovalWatch::heard_kept`)
took a removal as due only where Hearth no longer had the entry, held
another content in it, or had it under a name outside sync; an entry in
a mount that has left sync for the device (`left_sync`: listed
`mount_root_missing` as its root) is the same case, and is read so now.
Before, the stand-in counted the confirmed removals afresh and paused
again after every confirmation, and the checker found those pauses not
due (3.11). Regressions `review12_seed_65625` (narrowed by hand: the
review's shrink had dropped the confirmations, so the run was no longer
one a person may play) and `review12_seed_65625_whole`.

### A mount waiting for a name, and what Hearth moves into it (2026-12-03; seed 46119)

The lead, on the model's proposal, read as the ruling on seeds 9157,
9276 and 14315:

- "A mount waiting as name_clash is not synced on that device."
- "What Hearth moves into it leaves the device by the ordinary rows; its
  content stays on Hearth in the mount."
- "An unsent device edit is never dropped: it goes up as a new file in
  home at its place on the device, and Hearth's moved file is left
  alone."
- The principle for any similar case: "the person's unsent edit must
  always end up on Hearth (or in a kept copy), never only on a device
  waiting on something it may never resolve."

A mount waits for a name where the device's volume holds its name as
one with an item of the disk's own that is not at exactly its place
(Q2 of the third review's answers: R42, not `mount_place_taken`).
Built in the stand-in (`mounts_waiting_for_a_name`: the merge is shown
such a mount under an ignored name, and `hold_back` keeps it on Hearth
as it is, listed `name_clash` once as its root, as for
`roots_missing`). The checkers needed no change: I1 and I2 found the
lost edit. Regression
`seed_46119_an_unsent_edit_of_a_file_moved_into_a_waiting_mount_goes_up_as_new`
and its companion (without the edit the file leaves the device and
nothing goes up).

### A synced item Hearth moves into a place the disk denies (2026-12-05; seed 64928)

R42's point 4 ("otherwise it stays where it is"), as the lead's plan
ruling on seed 20983 reads it for a folder the device cannot hold by its
name, holds for a place the device's disk denies as well: the item stays
where the disk has it, listed `other_name` with Hearth's place, and
Hearth's place is listed `denied` (true through the pair: the place it
stands for on the device is the denied one). What went along inside a
moved folder is covered by the folder's pair and listed nothing of its
own. The stand-in's hold pass read a denial only by the disk's paths, so
the merge's removal of the folder stood (sixty files: a mass removal the
guard paused for); it now holds a synced item the disk keeps by Hearth's
place too. `check_kept_out_of_unheld_folders` reports a device that takes
such an item away (I8). Regressions `review12_seed_64928`,
`review12_seed_64928_whole` and
`review12_seed_64928_a_removal_from_a_denied_place_is_reported`.

### The web and a mount's top (2026-12-03; seed 7119)

The lead: "A web delete or retype of a mount's top is refused and
changes nothing, as contract 5.2 says (403 mount_root: a mount's root
entry cannot be moved, renamed, deleted or replaced). The only exception
is a web rename of the top, which contract (o) reads as the mount's
move. A share leaving is its own act (admin share-leave), never a
delete." Built in the stand-in's simulated web (`web_act`: such an act
is not carried out, `applied: false`). Regression
`seed_7119_a_web_retype_of_a_mounts_top_is_refused` (Hearth's root
stays; Lap's delete of its folder is listed `mount_root_missing` and
nothing is sent).

### A pause's crossings decide only what restarts (2026-12-03; MR2)

The lead: "Whether a pause was due is judged only by the model's own
counts. The pause's named crossings decide only which (side, mount)
windows its confirmation restarts. That keeps the model independent of
the engine and keeps MassCountIgnoresQuietDay reported. One addition: if
a pause names a (side, mount) window where the model's own count shows
nothing counted, report it. A confirmation must not restart a window the
engine had no reason to name."

Built: the first part (`end_approval`: `due` from `Approval::named`, the
restart from `Approval::given`), and the addition (2026-12-03): where the
trace gives the crossings, each named (side, mount) whose count the model
shows empty (`Approval::total`: the count before the confirmation with
the plan it let through) is a finding at the confirmation, judged where
the pause is owed its due (no outside event between). Unit test
`check::tests::mr2_a_pause_that_names_an_empty_window_is_reported`.

Why only there (the fifth review's note 6): an outside event between
the pause and its confirmation (a web act, another device's round) can
empty a window the pause rightly named when it was shown; the model's
count at the confirmation then shows nothing, and the engine named it
for a reason the model no longer sees. Judged always, the addition
would report a correct engine. Restarting a window the count shows
empty changes nothing in the model's count, so nothing is lost by the
narrower judgement but the report itself.

### R1's window and an idle confirm (2026-12-02)

The lead: "A confirm act with no pause standing is a no-op and restarts
no count window. Only a confirmation that answers a standing pause, or
R1's quiet day, ends a window."

The model already judged so: `check_mass_change` passes over a confirm
where the device shows no pause, and the stand-in opens an approval only
on a `mass_change` pause. Unit test
`check::tests::ruling_r1_an_idle_confirm_restarts_no_window` (three idle
confirms among sixty deletes: reported once).

### MR2, the pause's crossings (2026-12-03; the simulator's quick seed 20619)

The lead: the engine "did pause on a mass change and was confirmed three
times. But the model's trace lacks the pause's crossings, so the model
infers them from its own count, and where its count hadn't crossed, it
treats the confirmation as answering nothing. Add the field: a pause
event carries its crossings, meaning for each mount and side the items
it named. A confirmation restarts exactly those windows, as the world
does."

Built: `DeviceView::pause_crossings` (`trace::Crossing`: side, mount,
items; docs/model-needs.md has the format), read at the confirmation in
`check/guard.rs` (`given_crossings`; whether the pause was due stays the
model's own counts' to say: an engine that counted across a quiet day
would name more than it may, the mutant of R1 (b)), and filled by the stand-in at
each pause from its own counts (`mass_change` returns the crossings, each
item by the path it lost its content at, `Items::path_of`); the
stand-in's approval restarts those. Where a trace gives none, the
crossings are read from the counts as before. Unit test
`check::tests::mr2_a_confirmation_restarts_the_crossings_its_pause_named`
(Hearth's side named: nothing reported; only the device's side named:
Hearth's count runs on and is reported).

### A move into a folder held out of sync (2026-12-02; seeds 29999, 5539)

The lead: "Both follow one principle: a move into a folder held out of
sync waits with that folder, and the folder's one listing covers
everything waiting on it."

- Seed 29999: "The person's delete of d1 cannot go while n2 waits with
  d11. So that delete waits with d11 too. It is covered by d11's one
  e2ee_required listing, and Hearth's d1 is listed nothing of its own.
  The one listing covers the folder, what was made in it, what was
  moved into it, and what is held because of those moves, such as the
  parent delete here. When d11 is created, the move goes first, and then
  the delete of d1 is sent by the ordinary rows. If the person moves n2
  back out, the delete of d1 is decided by the ordinary rows with n2
  present."
- Seed 5539: "A folder listed mount_place_taken is held out of sync
  until the person moves it away or the mount moves off its place. So a
  synced item moved into it waits with it. Hearth's old place (d1 and
  everything below it, Hearth-only items like d1/kk included) is left as
  it is, not listed on its own, and not downloaded. It is covered by the
  folder's one mount_place_taken listing. No other_name pointers, and
  d1/kk's name_clash is dropped because the listing covers it. When the
  folder is freed, it becomes the person's home content, and the waiting
  move then goes by the ordinary rows as a move within home. The checker
  must still report any upload into the mount from inside it (I3)."

Built in `Listings::folders_held_whole` (`mount_place_taken` joins
`e2ee_required` and `no_longer_shared`: a listing inside is untrue, and
I8 excuses Hearth's old place of what was moved in, `moved_into_held_folder`),
`check::held_for_a_move_out` (I8: Hearth's folder the person deleted,
from inside which an item moved into such a folder), and the stand-in
(`listed_once` and `hold_back`: no pointers for a move into a folder at a
mount's place; `keep_folders_of_kept_back`: a folder held for an item
that waits with a folder held whole is listed nothing). Regressions
`seed_29999_*` (with the companion: the policy off, the move and then
the delete go; a `holds_listed` on Hearth's `d1` reported) and
`seed_5539_*` (with the companion: the mount moved off its place, the
move goes within home).

### Holds keep names and moves, never unsent content (14152, 46119) (2026-12-04; the fifth review's finding 2)

The lead, on the fifth review's finding 2 (seed 14152 read on
2026-12-02 by the held-folder principle, before the principle of seed
46119): "A hold may hold names and moves, never content."

- "Desk's edit c8 goes up as an edit of the Hearth entry it was synced
  from: d2/n2, where Hearth still holds the base c4. It is sent with the
  contract's condition on that version. Only the move of d2 into Team
  stays held, and listed as now. Nothing new appears on Hearth: no home
  folder Team, and no new name."
- "If that entry changed or went away on Hearth meanwhile, the edit
  takes the ordinary row instead. A change gives a conflict copy beside
  the entry. A delete or move gives an upload as new in home at the
  entry's last synced place, the way 46119 went new because Hearth had
  moved its base." So 46119 and 14152 are one rule: the content goes to
  its Hearth entry if that entry is unchanged, otherwise it is kept as
  new or as a conflict copy; it never waits on the device.
- "No exception for the folder listed mount_place_taken. An unsent edit
  of a file inside it follows the same rule: an edit of its Hearth entry
  wherever Hearth holds it now, or new or a conflict copy if that entry
  changed or went away. The folder itself stays listed and waiting."

The held-folder principle (seeds 29999, 5539) still decides what stays
listed and waiting; it never holds back unsent content.

Built in the checker (`outcome::local_folders_held`: a folder at a
mount's place holds only a person's delete, and the mount's own folder
waiting at its old place, probe B, holds no change at all; the record of
seed 14152's acceptance, `folders_waiting_with_a_mount` there, is
withdrawn) and in the stand-in (`send_held_edits`, at the end of
`hold_back`). A move of the entry within what this device syncs is
"wherever Hearth holds it now"; a move into a mount not synced here is
46119's, which `hold_back` already sends as new.

The two questions this left open (a row that needs a right its mount
does not give, or a last synced folder gone from Hearth; and seed 28211)
are closed by the ruling below, which also replaces how the rule is
enforced: it has a checker of its own now. Contract (p)'s `e2ee_required`
folder is not under either ruling: the contract has an edit after the
move into it wait with it.

Regressions `seed_14152_a_held_move_sends_its_edit_to_the_entry` and
its companion (`c8` kept on the device only, Hearth's entry at `c4`:
reported).

### Holds keep names and moves, never unsent content, without exception (2026-12-04; seed 28211)

The lead, on seed 28211 and the two questions above:

"Holds keep names and moves, never unsent content, without exception.

1. Where the unsent edit's Hearth entry is now inside a mount this
   device does not sync (waiting for a place, held off, or its folder
   removed) because Hearth moved the entry, or a folder above it, there:
   the edit goes up as new in home at the file's last synced path. A
   folder of that path that home no longer has on Hearth is made new in
   home for it, under the same name. Nothing is written into the mount
   (I3). Unchanged items below a moved folder follow the rows they
   followed before.
2. The same where the entry's last synced folder is gone from Hearth
   altogether: the folders are made new in home and the edit goes up
   there.
3. Where the row that would carry the edit needs a right its mount does
   not give (UPDATE or CREATE), that is the ordinary refused write: the
   file stays untouched where it is and is listed itself with that
   row's ordinary reason (I10). It is never an unlisted wait behind a
   hold's listing.

So at a settled point an unsent edit that exists on a device only is
accepted in exactly two cases: listed on the file under 3, or contract
(p)'s e2ee_required folder."

How the model reads it:

- "A mount this device does not sync" is one listed `mount_place_taken`
  (it waits for a place the person's folder holds), `name_clash` as a
  mount (it waits for a name, seed 46119) or `mount_root_missing` (its
  folder removed). For the last two nothing had to be built: the merge
  is shown such a mount under an ignored name, and the ordinary rows
  send the edit as new and make its folder again
  (`ruling_removed_mount_*`, `seed_46119_*`).
- The mount that waits for a place has three shapes: the edited file is
  on the disk outside the person's folder, and Hearth moved its entry or
  a folder above it into the mount (seed 28211); Hearth moved the mount
  itself, and the file is in the mount's own folder where the device
  knew it (probe B); or the person moved the file into their own folder
  at the mount's place. In all three the item is held, and the stand-in's
  `send_held_edits` sends its edit as new at the last synced path and
  makes the folders of that path that Hearth no longer has there. A
  folder of the disk whose entry Hearth moved into the mount is the new
  folder in home from then on; what is unchanged in it keeps its entry
  and points into the mount, each item by itself.
- The device's file stands for what was sent (the new file, or the
  conflict copy of the ruling above), under that entry's id, and its
  synced row is at Hearth's place: a move by the person still waits, or
  follows as an ordinary move, and nothing is sent a second time.
- Point 3's reason is `read_only_edit` for all three rows (3.5
  Permissions: "the edit kept ... listed as not uploaded: read-only";
  R9). The listing is on the file, also inside the person's folder at a
  mount's place, which otherwise is listed once (`listing::is_true` and
  the stand-in's `listed_once` make that one exception). Point 3 as
  quoted above ("the file stays untouched where it is") was corrected
  by the lead in the second round, below: the plan's permission rows
  apply as written, Hearth's version restored included.
- "Exactly two cases" is read of holds of a mount. The plan's other
  refusals stay as the plan has them: a denied path, a file in use
  (3.10), a name or a path Hearth refuses, a missing trash (R52), and a
  departed share's folder (R6: "nothing in it is uploaded anywhere").
  The lead confirmed this reading in the second round.

The checker: `check::check_held_edits` (I10), at every settled point.
For every file of a device behind a hold of a mount (in a folder listed
`mount_place_taken`, or standing for a place inside a mount listed so on
Hearth's side) whose item has a synced row with another content
(`listing::held_edits`: the rows the item stood for are found by entry,
through the person's moves and the pointer's place, never by content): a synced row is the
edit's (second round, below: by entry, no longer "Hearth holds the
file's content"), or the file is listed `read_only_edit` itself, or it
is kept back for a reason of its own that is no hold of a mount.
`read_only_edit` is true of such a file exactly where the row that would
carry the edit lacks its right (`HeldEdit::refused_by_rights`). I8
accepts the row of the entry a held edit went up as while the held file
holds its content (`check::moved_into_held_folder`). The older reading,
that I1, I7 and I8 enforce it between them, missed two runs: an edit
waiting behind a pointer into the mount (I8 excused it by the mount's
listing), and an edit whose entry Hearth had deleted (nothing of the old
content was left on Hearth for I7 to find).

Faults of the earlier fix that the regressions of this ruling found:
`send_held_edits` sent the edit of a file in the mount's own folder into
the waiting mount (I3); its conflict copy left the synced row on Hearth's
content with the file on the edit, so the next round sent the edit over
Hearth's change (I1, I3, I9); and it read the mounts' rights from a
context without mounts, so every right was given.

Regressions (tests/regressions.rs, at the end), each with a companion:
`seed_28211_*`, `ruling_holds_point_1_*` (three shapes, and what is
unchanged below the moved folder), `ruling_holds_point_2_*`,
`ruling_holds_point_3_*`, `ruling_holds_an_edit_against_a_changed_entry_*`
and `ruling_holds_an_edit_of_a_deleted_entry_*` (the conflict-copy and
new-upload paths). The companions run the stand-in's mutant
`HoldsUnsentEdits` (the reading before the ruling) and require
`check_held_edits` to report it, and take the edit off Hearth and every
disk and require I1.

### The ruling's second round (2026-12-04, night; the sixth review)

The lead, after the first round and on the sixth review
(docs/reviews/2026-12-04-model-fixes.md on review-model6):

Point 3, corrected: "where the row that would carry the edit needs a
right its mount does not give, the plan's permission rows of 3.5 apply
exactly as written: an edit of a read-only file has Hearth's version
restored at the name and the edit kept as a conflict copy beside it,
listed; an edit of a file Hearth deleted where there is no right to
create stays on the device untouched, listed `read_only_edit` (R9). The
file or its copy is listed itself; never an unlisted wait behind a
hold's listing. Rebuild point 3 to that, behind holds exactly as outside
them."

Point 4: "a file the person made, with no Hearth entry yet, inside a
folder Hearth moved into a mount this device does not sync goes up as
new in home at its path, the folder made new as in point 1. It does not
wait."

Point 5: "the plan's ordinary row for a new local folder against a
Hearth file of that name applies, whatever it gives; no special rule."

Point 6: "a file in use behind a hold is the ordinary in-use row, listed
`in_use` itself by the usual rule."

On "exactly two cases": it speaks of holds of a mount only; other
refusals keep their own listed rows.

On the sixth review's note 7, "moved": "An entry Hearth moved within
what this device syncs is edited where Hearth holds it now (the table's
edit-against-move row); moved into a mount this device does not sync, or
deleted, the edit goes up as new in home at the last synced path." And
"never content": "the person's own new files inside their own new folder
listed `mount_place_taken`: the ruling of 2026-11-29 stands; they stay
on the device with the folder, which is listed and theirs to resolve by
renaming. That is a listed wait of a thing that never synced, not an
unsent edit behind someone else's hold. (Point 4 is the other case:
Hearth moved a synced folder away and the person's new file sits in
it.)"

The plan's rows used (docs/sync.md 3.5):

    local edit of a read-only file     -> remote version restored at
                                          the name; the edit kept as a
                                          conflict copy beside it, listed
                                          as "not uploaded: read-only"
    local create in a read-only folder -> stays local, listed
    local edit of a file Hearth        -> stays local, listed (R9)
      deleted, no right to create

and, for point 5, of the creation rows: "file and folder -> the folder
keeps the name; the file becomes a conflict copy on its own side and is
then synced under that name".

How the model reads it (the stand-in's `send_held_edits`, one arm for
each):

- The entry is on Hearth outside a waiting mount, unchanged, and its
  mount gives `UPDATE`: the edit goes onto the entry (as before).
- Otherwise, with `CREATE` beside the entry (Hearth changed it, row A;
  or there is no right to update): the device's file is uploaded as the
  conflict copy beside the entry, and Hearth's version comes down at the
  entry's name. Nothing is listed for it.
- Otherwise (no `CREATE`): Hearth's version comes down at its name, and
  the device's file is the conflict copy, on the device only, listed
  `read_only_edit` itself. It has no synced row and no entry.
- In both, the copy is the person's file where the hold has it (in their
  folder at the mount's place, or in the mount's own folder that
  waits): it is not moved beside Hearth's version, since moving it would
  undo a move the hold keeps ("left untouched", I10). A reading of the
  model's own, put to the lead in docs/progress.md.
- The entry is deleted, or inside a mount this device does not sync: a
  new file at the last synced path (points 1 and 2); without `CREATE`
  where the first new name of that path goes, the file stays untouched,
  listed `read_only_edit` (R9).
- Point 4: a file with no synced row whose folder on the disk has its
  entry inside a waiting mount, and no folder above it is the person's
  folder at the place or the mount's own folder: sent as new at its
  path on the disk, the folders made new as in point 1. In the person's
  own folder, or in the mount's own folder where the device knew it, a
  new file waits with the folder (the lead on note 7).
- Point 5: where a file of Hearth's holds the name of a folder of the
  path, that file steps aside under a conflict copy's name (with its own
  time, on its own side: a move on Hearth, which needs `DELETE` on it
  and `CREATE` in its folder), the folder is made, and the device then
  gets the file under that name as any new file of Hearth's. Without
  those rights nothing is sent and the checker reports the run: no row
  of the plan covers it, and it is under "What is left".
- Point 6: `in_use` goes before the hold in the stand-in's order of
  reasons, so the file is listed `in_use` itself (also inside a folder
  listed once), nothing is read from it, and the edit is sent in the
  round after the program lets go. The checker no longer excuses an
  unlisted file for being in use.

The checker (`check::check_held_edits`, `listing::held_edits`):

- The file's item is found by entry, never by content; whether its edit
  was sent is then read from a row's content. An edit is sent when a row
  of an entry the file stood for holds the file's content (the edit of
  the entry), or a synced row holds it that no file of the device has at
  its own place, in the folder of such an entry on Hearth or of an
  earlier place of the file (the conflict copy, the new file), and that
  row's entry is one this device made by a create of its own after the
  person last wrote the file (`History::went_up_as`; the seventh
  review's finding 3 and note 8: the bytes alone do not make a row the
  edit's). The content at the time of
  each move by the person is kept (`History::rows_and_places_when_moved`),
  so the rule also sees an edit whose old row is gone. A second file of
  the same bytes at its own place is no such row
  (`ruling_holds_companion_a_second_file_with_the_same_bytes_hides_no_unsent_edit`).
- `read_only_edit` behind a hold is true exactly where no arm above may
  send: the entry outside a waiting mount lacks `CREATE` beside it and
  either Hearth changed it or it lacks `UPDATE`; or the new file's place
  lacks `CREATE` (`HeldEdit::refused_by_rights`).
- Point 4 (`check::made_in_a_moved_folder`): a file with no row, in a
  folder whose synced entry Hearth holds inside a waiting mount, not
  below a held folder, whose content no synced row holds, is reported.
- `in_use` is true inside a folder held whole as `read_only_edit` is.
- A file brought to the device as Hearth's version leaves the file that
  stood for the entry without a row of its own: I8's allowance for the
  row of a new entry now asks that the device's file at the row's place
  does not hold the row's content, instead of "every former entry has no
  row".

Rights (sync-api 5.2). The stand-in's Hearth now refuses a write its
mount's rights deny, 403 `no_permission` with nothing changed
(`World::rights_refuse`: a create needs `CREATE` on the target mount, a
new version `UPDATE`, a delete `DELETE`, a move `DELETE` at the source
and `CREATE` at the target), and a plan it cannot send ends the run. A
checker reads the same from any trace: `check::check_rights`
(`Guarantee::Runner`) reports a write recorded as carried out (done, or
its answer lost) without the right, on Hearth as it was before the
step. Two faults it found at once:

- The merge sent row A's conflict copy into a share with the right to
  update and none to create. The copy now "stays local, listed"
  `read_only_create`, as any local create there (3.5). No row of the
  plan names this copy; the reading is put to the lead. Generated
  scenarios never give `UPDATE` without `CREATE` (rights 31, 1 and 5),
  so no seed had met it.
- The stand-in moved a folder into a share and then renamed a child
  inside it: now a child's move goes before the move of a folder above
  it.
- A read-only share that left and came back takes the folder it left
  behind (R6), and the merge then uploaded a file the person had made in
  it: the device's folder still had an id of its own, and the rights of
  a create were read by ids. They are read by the place as well
  (`reconcile::place_perms`), and the file "stays local, listed"
  (`a_create_in_a_read_only_share_that_came_back_stays_local`).
- The creation row "file and folder" moved Hearth's file aside in a
  share that gives no right to delete (seed 21452). The lead ruled:

  "A retype is a delete of the base node plus a create at the same name
  (plan 3.5), and the rows for each apply. Where the mount's rights
  refuse the delete of Hearth's file, the read-only delete row applies:
  the file is downloaded again and keeps its name. The person's new
  folder then meets the name-clash rule: the version committed on Hearth
  keeps the name and the local one steps aside. The folder is renamed on
  the device to a conflict copy's name and made on Hearth under that
  name with what is in it (it needs only CREATE). [...] Nothing the
  rights refuse is sent; Hearth's file is never moved." And for the
  share without `CREATE`: "the folder cannot step aside onto Hearth, so
  it stays on the device untouched at its own name, listed itself with
  what is in it (the read-only create row); Hearth's file is untouched,
  listed on Hearth's side as waiting for its name, and is not brought
  down while the folder holds it." "The row 'file and folder: the folder
  keeps the name' stays for the case where the file may be moved aside."

  Built in `reconcile::resolve_server_clashes` (the folder steps aside
  where Hearth holds the file at the name and the rights at that place
  lack `DELETE` or `CREATE`). Without `CREATE` the merge already did as
  ruled: the folder `read_only_create` on the device, Hearth's file
  `name_clash` on Hearth's side (the plan has no code of its own for a
  file of Hearth's that waits for a name a local folder holds for lack
  of rights; the existing code is used). The folder's conflict name
  carries the time of a folder, which has none (1970-01-01 in the
  device's zone), as the row "folder and folder" always gave it.
  Regression `seed_21452_ruling_*`. The same case inside point 5 (the
  last synced path lies in such a share) is not built: under "What is
  left".

On point 3 the lead added: "A conflict copy made by the read-only edit
row syncs as an ordinary file (I9): where the mount gives CREATE it goes
up beside the entry and nothing stays listed; it is listed as not
uploaded, read-only, only where it cannot go up." That is what is built.

A fault of this round's own, found by the release suites: the rule's
memory of the rows a file stood for at its person's moves outlived a
lost database, and a file the device no longer knew as Hearth's read as
an unsent edit (seeds 7137, 15013). The history forgets those rows with
the database, as it forgets the mounts' folders.

The sixth review's findings:

- 2, shape A: offline, the person moved a synced file into their new
  folder and edited it, and a mount then moved onto the folder. The
  stand-in gave every item of the folder an id of its own, so the
  file's row read as the person's delete and was sent, with the edit
  left on the device. An item with a synced row keeps its id now
  (`take_mount_places`); the edit goes onto its entry and only the move
  is held. The checker already reported the holding engine in every row
  of the review's table (`review6_finding_2_*`, seven variants of what
  Hearth did to the entry meanwhile, each with the mutant's run).
- 3: the allowance that lets a content the person deleted stay on Hearth
  below an item that waits there (`outcome::Unsent::held_under`:
  `mount_root_missing`, `name_clash`, `device_refused:`, a denied path, a
  refused path, a waiting mount) follows the entries the person's file
  was synced as and no longer any file of the same bytes
  (`review6_finding_3_*`, one wrong run for each kind of waiting item).
- 4: companions that asserted "some violation" pin guarantee, text and
  path (`seed_14152_companion_the_edit_kept_is_reported_at_its_file_and_its_entry`
  beside the older one, which stays as it was).
- Note 6: the delete test of a folder that holds only deletes is given
  the path in NFC.
- Finding 3's wrong run is reported as I7 ("content c1 gone") where
  the waiting item holds other bytes, and as I9 ("on Hearth at most 1
  times ... found 2 files hold it") where it holds the very bytes: then
  `c1` is rightly on Hearth, in the waiting item's file, so no rule can
  say the content is gone; what is wrong is that two files hold a
  content of which one version is left, and that is I9's count.
- Note 8: see docs/progress.md.

### The simulator's first full reading and the seventh review (2026-12-04, night)

After the second round the lead passed on findings of the simulator's
first full reading against the model, each with a ruling where one was
needed, and the first findings of the seventh review
(docs/reviews/2026-12-04-model-fixes-2.md on review-model6).

Quick seeds 20869 and 20511 (I1, a checker fault). A backend act replaced
a synced content on a mount with versions; the person renamed the folder
on the device before the device read the feed; the download of what the
act wrote was put in place over the file under its new name, the move
not yet sent. R52's accepted risk looked for the entry's file at the
synced row's path, a listed item's place or Hearth's place of the entry.
The file is that entry's still: `check::Removal::outside_change` follows
the row it had when its person moved it (`History::rows_when_moved`).
Regression `sim_20869_*`; the companion shows an unsynced content in
that file, and another entry's content taken away at the same step,
still reported.

Quick seeds 20801 and 20577, question M22 (I1), decided by the owner on
2026-12-04 and written into the plan as R54 (sync.md, before 3.18):
"Hearth's present state is the truth and supersedes a device's unedited copy. The accepted risk is about the content, not the step: a synced content that a backend act replaced on a mount with versions may leave the device by the download of what the act wrote or of a later content of the same entry, or by Hearth's delete or trash of that same entry. A delete that comes from Hearth on a mount with versions removes the device's copy as 3.7 says. A content the device had not synced, any other entry's content, and a mount without versions are judged as before." Built in the
same rule, which the code and the property run's count name R52 (R54) (the entry is gone from Hearth's current files after the
step). Regression `sim_20801_*`; companions: without versions the
removal is reported, and with a web edit in place of the backend edit
the content is a version and no accepted risk is recorded.

Quick seed 20843 (I1 at the settled point). The lead: "What a person
saves into the folder that stands in a missing root's place leaves with
that folder when the original root comes back. It was never in the
synced folder (I6: the engine is paused and must not read that folder as
its root), so it is no content the engine owes anyone: the model's
counts drop it at root-back." Built in `outcome::check_versions` (at
`root-back`, the files the person made in the replacement folder leave
the live counts). Regression `sim_20843_*`; the companion: a content of
the real root missing after the root is back is reported.

Quick seed 20988 (I3). The lead: "A synced row records what the engine
observed: that the device's file and Hearth's entry both held the
content when it read them. A root that goes away after the read does not
make the observation untrue; the row may be written down while the root
is away. For R27's 'both had it', the checker reads the device's disk as
it was last seen while the root was present (as it already does at a
restore). I6 is untouched: nothing is removed, sent or read as a delete
while the root is away or replaced, and a row recorded for a root that
turns out replaced is the root pause's matter." Built in
`check::synced_without_both` (the disk as last seen with the root
there, while the root is `Missing`). Regression `sim_20988_*`; the
companion: a row for a content the file did not hold when last seen is
reported.

The stand-in does not make these runs (it reads the feed after every
act, sends a move before it downloads, applies no act in a replaced
root, and commits nothing while a root is away), so each regression
builds the simulator's trace from the stand-in's by moving or changing
steps, and says so.

The seventh review:

- Finding 1 (a false report): the way back from a file to the rows it
  stood for went by path alone, and a new file at a path a synced file
  once had inherited that file's entry. `History::rows_and_places_when_moved`
  now follows the item only while it is the same item: it stops where
  the item at that place was moved on, deleted, or made afterwards (the
  history records creates, deletes and changes of kind for it).
  `review7_finding_1_*`.
- Finding 3 (an unsent edit that passed): "sent as new" took any synced
  row with the edit's bytes, without a file at its place, in the folder
  of an earlier place. A row whose entry another file of the disk stood
  for at its person's move is that file's row and is not taken.
  `review7_finding_3_*`.
- Finding 4 (an untrue listing that passed): `read_only_edit` behind a
  hold of a mount is true only by the rights of the row that would carry
  the edit, never by the rights of the waiting mount the file stands in.
  `review7_finding_4_*`.
- Note (a): row A's copy kept local is `read_only_create`;
  `read_only_edit` on a conflict copy where the person may update is
  untrue. `review7_note_a_*`.
- Finding 3, the rest ("every by-content match"): the same test stood
  in I8's allowance (`check::moved_into_held_folder`), and a second file
  the person deleted, its row kept, passed both. Both now ask the run:
  `History::went_up_as`. `review7_finding_3_a_deleted_files_row_*`.
- Note 7: `check::check_rights` judges a replace, a delete and a move's
  source at the mount of the entry the write names, where Hearth has
  it, and asks the right to delete of a move that lands on an item
  ("replaced by a move", sync-api 5.2). `review7_note_7_*`.

Quick seed 20819 (I10, `no_trash`). The lead (2026-12-04; it restates
the ruling on E69): "A removal Hearth reports as `deleted` goes to the
computer's trash with no exception, because the marker does not say what
Hearth kept; where the computer has no trash the file stays and is
listed no_trash. That listing is true of every such removal, whether or
not Hearth's versions happen to hold the content: the device cannot
know, and the checker does not ask." The history records the entries
that left Hearth by a backend act or from a mount without a trash
(`deleted`); `no_trash` is true of their device files whatever Hearth
kept. A `trashed` entry keeps its rule. `sim_20819_*`; the companions:
`no_trash` on a computer with a trash, and for an entry the web deleted
with the content kept, is untrue. Three older companions
(`seed_16900_companion_*`, `seed_20574_companion_*`,
`seed_53875_a_no_trash_rows_place_*`) built their untrue listing from a
content Hearth kept after a backend delete, which this ruling makes
true; their scenarios are unchanged and the untrue listing is now built
from Hearth still having the entry with the content.

- Finding 2, by the lead's ruling: "Where Hearth deleted the edited
  file's folder and a mount then holds that folder's name, row B makes
  the file and its folder new items of the person's; the folder at the
  mount's place is then the case of the ruling of 2026-11-29: it stays
  on the device with what is in it, listed mount_place_taken, and
  nothing is sent, least of all into the mount (I3). The unedited rest
  of the folder leaves by the ordinary rows. This is a listed wait of
  items that have no entry on Hearth, which the person ends by renaming
  the folder; it is not an unsent edit behind someone else's hold." The
  stand-in (`take_mount_places`) makes the edited files of such a
  folder the person's own and lists the folder; the unedited rest is
  taken away in the same round, which the untouched rule of a listed
  folder allows for an item still at its synced row, with the row's
  content, whose entry Hearth no longer has. `review7_finding_2_*`.
- Finding 5, by the lead ("Build it now, by the 21452 ruling as it
  stands outside a hold"): where a file of Hearth's keeps a folder's
  name of the edit's last synced path and may not be moved, the folder
  is made under a conflict copy's name beside it (it needs only
  `CREATE`), on Hearth and, empty, on the device, and the edit goes up
  in it; without `CREATE` the edit stays, listed `read_only_edit`, for
  as long as the hold has it. The rule takes a row in such a folder as
  the edit's only where a file of Hearth's holds the folder's name
  (`listing::in_the_folder_or_one_aside`). `review7_finding_5_*`.

The reading of the proof on 58d92bf showed eight seeds red in the
stand-in itself, all from the round's Hearth that refuses what the
rights do not allow: an edit sent after the move that took its entry
into a share that may not be changed (seeds 24, 3374, 5104, 7394, 9796,
14331: the stand-in now sends an edit before the moves), and a move
into the folder a read-only share left behind and took back, judged by
ids alone (seed 1048: `reconcile::rights_at`). Seed 6866 is green since
the review's fixes. `seed_*_of_the_reading_on_58d92bf_passes`.

Rulings of the lead that are not built yet (docs/progress.md has the
state of each):

- On the conflict copy of point 3: "On Hearth the copy goes up beside
  the entry at the entry's Hearth place, where CREATE allows; Hearth's
  version is restored at the file's device place. On the device both
  files stay where the hold has them (inside the held folder), and both
  moves wait with the folder under its one listing; nothing else is
  listed once the copy is on Hearth. Where CREATE is refused too, the
  copy stays on the device, listed." Built 2026-12-05 (below, "Point
  3's copy and a held delete-and-recreate").
- On a file moved into the person's folder at a mount's place and
  edited there, whose entry the web deletes and replaces by a new file
  at the same path: row B, then "Hearth's keeps the name, the device's
  becomes exactly one conflict copy uploaded beside it; on the device
  the file takes the copy's name once inside the held folder and its
  move waits with the folder." Built 2026-12-05, the same section.
- The unread file and seed 43: built 2026-12-05 (above, "The eighth
  review's findings; the rulings of 2026-12-05 built").

Point 3's copy and a held delete-and-recreate (built 2026-12-05). The
stand-in's `send_held_edits`: where the held file's edit goes up as the
conflict copy beside its entry (row A, or no right to update) or stays
as the copy on the device (no right to create), the file takes a
conflict copy's name of its own in its folder and Hearth's version of
the entry comes down at the file's place there
(`restore_beside_the_copy`); its synced row stays where it was, the
move waiting with the folder. Where the entry was deleted and Hearth
holds another file at its name, the file goes up as the copy and takes
the copy's name. The checker: a listed folder at a mount's place may
see its file take such a name once, with its content, where Hearth
holds the copy or the device lists it for rights
(`check::took_its_copys_name`); and a held file is the conflict copy's
entry only under a copy's name (`moved_into_held_folder`), so the old
shape, the file keeping its name as the copy, is reported (I8).
`ruling_held_delete_and_recreate_the_file_takes_its_copys_name_in_the_held_folder`,
`ruling_holds_point_3_the_file_is_listed_itself_inside_the_persons_folder`
(its assertions changed as the ruling requires: Hearth's `c1` back at
`Club/f`, the copy beside it listed; and with CREATE, the copy on
Hearth, nothing listed). Not reported by the checker: an engine that,
without CREATE, keeps the file at its name listed and leaves Hearth's
version at the entry's own place (the listing's truth does not ask
where Hearth's version is).

### A mount synced here, moved onto the person's folder (seeds 21045, 21031; 2026-12-04)

The lead's ruling on the simulator's seed 21045, in two cases: "(a) A
mount whose folder never came to this device (it arrives, or returns,
at a place the person's item holds): as you have it. Not synced here,
waits whole, never merged item by item, nothing written into it. Points
3/4/6 of the hold rulings rest on this case and stand. (b) A mount
ALREADY synced on this device at its place, which Hearth then moves to
a place the person's item holds: this is R42's case with R10 ... the
person's folder stays untouched, listed mount_place_taken, nothing of
it sent or merged; the share's folder keeps its old place on the
device, listed other_name with Hearth's place, and its content syncs
both ways by identity through that pair (a web create p2/b comes down
to "Team (2)/b"; a device create "Team (2)/c" goes up into the share at
p2/c under the share's rights; an edit goes to its entry). It ends when
the place is free: the folder moves, the listings go. The empty-folder
rule is unchanged. I3 is not touched: nothing of the person's folder at
p2 enters the share." And: "Regression both ways (a device that freezes
the share in case (b) for good is refused as content owed; one that
merges the person's p2 into the share is refused)."

Its companion, seed 21031 (R10: "If Hearth later has another item that
wants the old name in that folder, that one is the name clash and
waits"): "home's Team is listed name_clash, it and everything below
wait on Hearth and are not brought down, covered by that one listing;
the share's folder does not step aside and nothing is merged into it.
When the share's folder moves to its place, home's Team comes down."

The model had case (a)'s wait for both, and the hold rulings (seed
14152's A and B.1, seed 28211's points 1 to 3) were pinned on scenes
that are case (b): a mount synced at its place, moved by `admin
mount-move` onto the person's folder, the edited file in the mount's
own folder. Asked which holds, the lead decided (2026-12-04, by R42 and
R10: another side's rename "must not stop a person's work here from
reaching Hearth"): "in a synced mount's own folder kept at its old
place nothing is held: an edit there goes to its entry (n5/x becomes
c9, nothing new in home); a person's move from home into that folder is
a move into the share, sent with its edit under the share's rights (and
the ordinary permission rows where the share refuses it); a web change
in the share comes down into the folder at the old place. What keeps
the hold rulings (14152 A/B.1, 28211 points 1 to 6, 21452, B.3): the
person's own folder at the place (listed mount_place_taken: nothing of
it sent, nothing into the share), every pointer into a case (a) mount
(never came down, or returned to a taken place: not synced here), a
mount the device does not sync at all, and folders held by name_clash."

What changed:

- The stand-in (`hold_back`): where the mount's own folder is on the
  disk at another place than Hearth's, the hold has the mount's root
  (its place) and what the disk has in the person's folder, nothing of
  the mount's content; the root covers nothing below it, so the merge's
  ordinary listings in the mount's folder stand (a file made at the
  name of Hearth's in a read-only share is `read_only_create`, Hearth's
  the `name_clash`, as without the move).
- I3 (`check_mount_place_taken`): a write of an entry the device has
  synced, and a create of what the device holds at the same place in
  its folder of the mount (or a conflict copy beside it), are the
  mount's own content and pass; anything else into the mount is the
  person's folder merged, reported as before.
- The listings (`Listings::holds_the_place_alone`): the
  `mount_place_taken` of such a mount explains its root alone, and the
  person's folder's listing nothing of what Hearth has in the mount: a
  difference there is content owed, I8. Such a mount is no waiting
  mount (`in_waiting_mount`), so no file in its folder is "behind a
  hold".
- The mutant `HoldsUnsentEdits` also freezes such a mount, as the model
  read it before.

Regressions: `seed_21045_case_b_*` and its companion (the frozen share:
I8 at the edit, the device's create and the web's create; the merged
folder: I3; the web's file left on Hearth under the listings: I8),
`seed_21031_*` and its companion (home's folder unlisted, and its file
merged into the share's folder).

The older regressions whose scenario is case (b) keep their scenario
texts; their assertions changed as the decision requires, each saying
so where it does: `seed_14152_*` (the move into the share is sent with
its edit; before: the move waited and the edit went to `d2/n2`),
`ruling_holds_point_1_*` on `RULING_HOLDS_MOVED_MOUNT` (the edit goes
to its entry; before: new in home), `ruling_holds_point_2_*` on
`RULING_HOLDS_FOLDER_GONE`, `ruling_holds_an_edit_against_a_changed_entry_*`,
`ruling_holds_an_edit_of_a_deleted_entry_*` and their two companions
(the same in the share), the five `ruling_holds_point_3_*` on
`RULING_HOLDS_RIGHTS` and `RULING_HOLDS_NO_CREATE` (the ordinary
permission rows: Hearth's version at the name, the edit a conflict copy
beside it listed `read_only_create`, or sent where the rights give it;
each run equals the run of the same scene without the mount's move),
one row of `review6_finding_2_*` (Hearth moved the entry into the
synced mount: the edit goes to its entry there), and
`seed_10299_companion_*` (the file made in the read-only share's folder
is listed `read_only_create`, which before was the fault; left unlisted
it is reported). Their companions report the frozen share as content
owed (`frozen_share_reported`: I8, and no "edit behind a hold").

Where the hold rulings stay pinned: point 1 and point 2 in case (a) by
`seed_28211_*` and `ruling_holds_point_1_unchanged_*` (a share that
arrived at a taken place; the edit goes up new in home, its folder made
new); seed 14152's A and B.1 in the person's folder at the place by
`review6_finding_2_*` and `ruling_holds_*_own_folder`; point 3 there by
`ruling_holds_point_3_the_file_is_listed_itself_inside_the_persons_folder`.
A mount's own folder in case (a) cannot exist: the mount never came
down.

### Mounts by what the device was told (seed 20837; 2026-12-04)

The lead: "Ruling of 2026-12-02, point 2: what the person puts at the
place of a mount whose folder they removed, "a file or a folder, full
or empty, is theirs: listed mount_place_taken". The empty-folder-is-the-
mount's rule is only for a mount that arrives or moves to a place."
And, corrected: a share away while its folder was removed and a folder
made there returns as "a plain arrival at a taken place:
mount_place_taken only, no mount_root_missing" only "if the device was
TOLD the share left ... the device was offline across both the leave
and the return and no answer it received said the share was away; by
what it was told, a present mount's folder was removed and a folder
made there, so the 2026-12-02 point 2 result (mount_root_missing on the
mount, mount_place_taken on the person's folder) is right for it. Judge
by what the device was told (the mounts answers it received), not
Hearth's history." And: "a folder the person makes at a LEFT share's
place while the share is away (the device was told of the leave, the
leftover folder removed), seen by the device before any return, is an
ordinary folder of home: it goes up into home, nothing listed. Only the
folder the share left behind is taken up by content when the share
returns; a folder made after the leftover was removed is the person's
(if the device meets it only at the return: mount_place_taken, nothing
of it into the share; an empty one is taken as the mount's)."

The model judged by Hearth's history, and its stand-in acted on a
share's leaving the moment it happened. Now:

- A device is told by a mounts answer and by no other (the lead on
  seed 20645: "only the `mounts` answer tells a device that a mount
  left (it alone says WHICH); a changes, tree or wait answer whose tag
  changed only says that something changed"; the first build took any
  answer that carries the tag): a `Mounts` request answered `Done`
  (sync-api 4; docs/model-needs.md). The stand-in keeps a
  leave from a device until its next round, and drops it where the
  share is back at its place before that.
- `History::told_mounts`: a folder stays known as a mount's, and its
  removal by the person makes the mount's root missing, until the
  device is told the mount left; a removal before that leaves no
  departed folder behind (`removed_untold`); a move of the folder
  before that is a move of a present mount's folder (`told_gone`).
- A folder newly listed `no_longer_shared` is judged by the folder
  (`History::departed_folder`), not by the path alone: a real engine
  lists it at the step it is told, where the person has it by then.
- The outcome: a change in a share's folder waits there (R6) only on a
  device told the share left, and the returning mount's version may
  stay beside it (R5, seed 113) only if some device was told. Before,
  a content the person had replaced was let stay once whenever a share
  left and came back, told or not.

And the removed root's hold (the lead, the same day): "the person
deletes a PRESENT share's folder (mount_root_missing, the durable
hold); the share then leaves and the device is told; the share arrives
again. The hold ended with the mount: the return is an arrival, the
folder is made again and synced (E49 if the person's item stands
there). Only a device never told of the leave keeps the hold." The
history and the stand-in drop the hold at the answer that tells the
device the mount is gone
(`ruling_a_removed_roots_hold_ends_when_the_device_is_told_the_mount_left`
and its companion: the told device that keeps the listing after the
return is reported).

Regressions: `seed_20837_a_mount_is_judged_by_what_the_device_was_told`
(never told, full and empty; told, full and empty; seen before the
return) and its companion (each device with the other's listing is
reported; the merged folder is reported); `seed_113_companion_*` keeps
its scenario, in which the device is never told: no file of the
replaced content may stay, and the added one is I7's; the allowance is
pinned by `seed_113_told_the_returning_mounts_version_may_stay_once`.

### Named pause crossings (2026-12-04)

The lead, on a finding of the simulator's review: "a pause may name
only a (mount, side) whose own count by the model's numbers is over the
thresholds at that moment; a confirmation restarts only the counts that
were over; a named crossing under the thresholds is a finding, and so
is a removal later that only passes because such a count was restarted.
`items` stay examples." And sharper: "a (mount, side) that had one
confirmed crossing may not be named again in a later pause while its
own count since that confirmation is under the thresholds, even with
numbers written at or over them ... A count restarts only by a
confirmation the device took for that (mount, side) when it was truly
over."

Before, the model restarted every count a pause named and reported a
named count only where its own count held nothing. Now
(`check::guard`, `Guard::end_approval`): of the crossings a trace
gives, those the model's own count (the count before the confirmation
with the approved plan's files) has past both thresholds restart; every
other count runs on, so a removal that would pass only by the restart
is found where the count crosses; and each named crossing that is not
over is a finding of its own. The restart is decided so also where an
outside event came between the pause and the end of its approval (the
lead, closing the exception the first build had: "a count restarts only
by a confirmation the device took for a (mount, side) that was truly
over ... a device asked again with the count it had: 10 removed before
the first pause, 43 to come, named 53: that is right behaviour and must
pass"): what was counted and what the approval let go are facts of the
run, whatever became of the plan. Only the finding for a named crossing
that is not over stays with the cases where no outside event came
between, as the pause's due-ness does: the plan the device named from
may have been larger. The numbers a device writes into a crossing are
never read.

Regressions, both scenes of the lead both ways:
`pause_crossings_a_count_under_the_thresholds_runs_on_through_anothers_confirmation`
(Team 100, 40 deleted unasked, home's M of 60 confirmed, 20 more: two
pauses; the device that names the share in home's pause and lets the
twenty go is reported twice, for the named crossing and for the unasked
removals) and
`pause_crossings_a_count_once_confirmed_is_not_named_again_under_the_thresholds`
(Team 200, 60 confirmed, 30, home's M confirmed, 30 more: three pauses;
the two-pause device is reported the same way); the companion
`pause_crossings_companion_without_named_crossings_the_counts_decide`
(a trace without crossings is read by the counts, right and wrong run),
and `pause_crossings_an_outside_event_restarts_nothing_that_was_not_over`
(the first scene with a web act between home's pause and its
confirmation, both ways, and the ten-and-forty-three device).
The mutant is `NamesEveryCount` (tests/mutants.rs,
`naming_a_count_under_the_thresholds_is_caught`).

### A content a program wrote over (the simulator's seed 21581; 2026-12-05)

A checker's fault, in the settled outcome. The phone's person saved
`c5` into a file whose entry Hearth had changed; the engine moved the
file to its temporary name to make the conflict copy, and in that step
the scenario's `fault edit-after-rename` fired: the person's program
wrote `c11` over it there. The copy holds `c11`, as it must (3.7 step
5). I1's rule for the step knew the content as written over by the
program (`overwritten_by_program`); the settled outcome made `c11` live
and went on looking for `c5`, which it reported lost. It now retires
the content the write replaced (`outcome::replaced_by_program`: the one
content the disk lost in that step, under no temporary name, where it
was that file's own unsent version). The stand-in never loses a content
this way (it takes for the fault only a file whose content Hearth
holds), so the regression rebuilds the engine's order of steps from the
stand-in's run: `sim_21581_a_content_a_program_wrote_over_is_not_looked_for`,
and its companion, where the copy holds a content no program was set to
write and `c5` is reported.

The simulator's seed 21463 is the same rule's other half: the file
moved to its temporary name was a synced one that the engine was
renaming after Hearth, and the write was an edit of the content Hearth's
entry still held. That content is retired too
(`sim_21463_a_synced_content_a_program_wrote_over_is_an_edit_of_it` and
its companion); only a synced content Hearth's entry no longer holds
was retired before, by the act that made the engine move the file.

### A moved mount's folder deleted at its old place (the simulator's race scenes; 2026-12-05)

A checker's fault, in the settled outcome. Hearth moved the share
`Team` to `Crew`; the engine took the move into its synced tree, and
before it moved the folder on the disk the person deleted the folder at
its old place. The lead: "By the 2026-12-02 ruling a person's delete of
a mount's folder is never sent: mount_root_missing, the share's files
stay on Hearth." The outcome knew a mount's folder only where the
synced row of the mount's root and a folder of the disk stood at one
path, so here the share's files read as deleted by the person, and I7
reported them on Hearth. It now keeps, per device and mount, the folder
on the disk that is the mount's (`outcome::note_mount_folders`: where
the row last stood with a folder, while that folder is still there),
and a file in it counts as the mount's by the row at the mount's place
in the synced tree. `race_a_moved_mounts_folder_deleted_at_its_old_place_retires_nothing`
(the engine's order of steps built from the stand-in's run) and its
companion (the person's own unsent file in that folder is deleted with
it, and reported if Hearth has it afterwards).

### A departed folder is watched from the answer that tells the device (the simulator's seed 21285; 2026-12-05)

A checker's fault, left over from "Mounts by what the device was told".
R6's watch over a departed share's folder ("stays exactly as it is")
began at the step the share left on Hearth. In seed 21285 a download
fetched while the share was there was put in place a step after it
left, before any answer had told the device, and the model reported the
folder as touched. The watch now begins at the answer that tells the
device (`History::told_gone`); until then the folder is a present
mount's. With it, what the hold's end had dropped is kept: a mount
whose folder the person removed before it left leaves no folder behind
(`removed_before_leaving`; seed 7525 showed it).
`sim_21285_a_download_put_in_place_before_the_device_is_told_the_share_left`
and its companion (the folder changed after the device is told is
reported).

### An upload whose answer was lost, replaced by a backend edit (the simulator's seed 21465; 2026-12-05)

A checker's fault, in the settled outcome. Lap's edit `c6` reached
Hearth and the answer was lost; an operator's backend edit replaced it
before Lap asked again. Lap found Hearth's entry changed against its
own edit, took Hearth's content and kept `c6` as a conflict copy, which
is the only copy there is: a backend act keeps nothing (R37, R52). The
outcome had retired `c6` with the backend edit, as with a person's, and
I7 called the copy a content "on Hearth again". A backend act now lets
such a content stay, once per device file of that entry that holds it
while the device's synced row records another content
(`outcome::unknowingly_sent`).
`sim_21465_a_conflict_copy_of_an_upload_a_backend_edit_replaced_may_stay`
and its companion (a second file of it is reported). The same scene
with a web person's edit in the backend edit's place is not changed:
that person saw `c6` and replaced it, and Hearth's versions hold it.

### `no_trash` on a `trashed` removal without versions (the simulator's seed 21481; 2026-12-05)

A checker's fault against E61 ("R52 widened", above): "A `trashed`
removal on a mount that keeps no versions also goes to the computer's
trash, unless ... a current file on Hearth holds the exact content".
The truth of `no_trash` asked whether Hearth's writes had kept the
content of the entry, which a device cannot know on such a mount (the
trash may hold a newer content), and called the listing untrue where
they had. It is now true of every removal from a mount with a trash and
without versions unless one of Hearth's current files holds the
content (`History::trashed_unversioned`). The stand-in's own way, the
copy removed where Hearth's trash holds it, passes as before.
`sim_21481_no_trash_is_true_of_a_trashed_removal_on_a_mount_without_versions`
and its companion (with versions the listing is untrue).

### A pause is judged by the plan it showed; a kept folder's row (the simulator's seeds 21253 and 21407; 2026-12-05)

On seed 21253 the lead: "R1's count is made from what the device KNOWS
when it plans: a planned overwrite of a file the device had not yet
seen its person delete counts toward the pause, and the count is not
taken back when the look finds the path empty. The pause errs toward
asking. So "51 of 62" there is a true crossing and its confirmation
restarts the count; count by the device's knowledge at planning (its
last look), not by the disk's truth." The rule on named crossings had
counted only what was carried out. Whether a named count was over is
now judged also by the plan the pause showed (`guard::plan_shown`, read
at the step the pause appears: on the disk, each synced file the
device's last look, its `local_view`, still holds as synced whose entry
Hearth changed or no longer has; on Hearth the mirror), added to the
count before it. What an engine removed unasked is counted from the
disk and from Hearth as before. Regressions:
`pause_crossings_a_pause_is_judged_by_the_plan_it_showed` (the
simulator's own scene: fifty-one deletes asked about, five taken back
by the person's edits while the pause asked, five more deleted after)
and `sim_21253_a_planned_overwrite_of_a_file_found_gone_counts_toward_the_pause`
(the pause put into the stand-in's run; with fifty planned it is
reported as not due).

On seed 21407: "a folder the device keeps only for what it does not
sync, after Hearth deleted its entry, keeps its synced row at the last
agreed place; that row is history, not a claim that the path holds a
folder now." A trace's synced tree holds one row a path, so that row
hides the row of Hearth's file downloaded to the name; I8 no longer
asks for the file's row where the row there is a folder's whose entry
Hearth no longer has and the device lists a folder `kept_for_ignored`
(`check::row_of_a_kept_folder`).
`sim_21407_a_kept_folders_row_at_its_old_place_is_history` and its
companion (without a kept folder the row is reported).

### A file at a mount's place; a conflict copy after a crash; a file renamed out of sync (2026-12-05)

The lead, on the simulator's scene `races/place-mount-file`: "A
person's FILE at an arriving (or moved, or returning) mount's place is
treated as their folder there is: it stays untouched, listed
mount_place_taken, nothing sent, the mount waits; it ends when the
person moves or removes it. One rule for every item of the person's at
a mount's place (the 2026-12-02 "a file or a folder", extended to
arrival; an empty folder alone is taken as the mount's). The ordinary
file-against-folder row is for items inside a synced tree, not for a
mount's root: it would rename a person's file to make room for a share
they may not want there." The model had the ordinary row (the file a
conflict copy, sent). Changed: `listing::place_taken` and the
stand-in's `take_mount_places`.
`ruling_a_persons_file_at_an_arriving_mounts_place_takes_it` and its
companion (the file moved aside, and the file unlisted, are reported).

On the race scenes `crash-replace-file-*`: "After a crash the engine
may not assume what the person saw; where its own record did not yet
hold that the file had Hearth's content, keeping the person's content
as a conflict copy beside Hearth's is the safe outcome and is allowed
(a content the person replaced may stay once in that case, as you did
for 21465). A needless conflict copy after a crash is acceptable; a
lost edit never is." The outcome lets a content stay once where the
person replaces or deletes a file that holds what Hearth's entry holds
while the device's synced row records another content
(`outcome::held_unrecorded`).
`race_a_conflict_copy_after_a_download_the_record_did_not_hold_is_allowed`
(with the lost edit still reported).

The simulator's seed 20995, a fault of the fix for seed 21463: a file
Hearth renamed to a name outside sync, written over by a program under
its temporary name on the device. Hearth's file keeps its content (no
write of the device's reaches it), and the outcome retired it. Not any
more where Hearth has the entry outside sync for that device.
`sim_20995_a_file_hearth_renamed_out_of_sync_keeps_its_content`.

### A refusal's listing by what the device was told; an approval lost with the engine (2026-12-05)

The lead, on the simulator's seeds 21301 and 21545: "a 507 names the
owner, and the owner's other uploads wait: a quota listing on another
upload of the SAME owner is true from the moment the device received a
507 for that owner until its retry is due; not for another owner, not
without a 507 received. And generally: a listing for a refusal of
Hearth's is true when it is the last such refusal the device received
for that item, until its retry; Hearth changing its reason meanwhile
does not make it untrue." The model judged `refused:<code>` by Hearth's
refusals alone. Now also by the last refusal the device received for
the path, and for `quota` by a 507 it received in the same mount
(`History::told_refused`; a trace names no owner, and the mount stands
for it, which is never more than the owner's: a runner that can name
the owner could let the model take every mount of one owner). A change
of a file so listed waits, and what it replaced may stay on Hearth.
`sim_21301_a_quota_listing_on_another_upload_of_the_same_owner_is_true`,
with its companions (another owner's share; no 507 received).

On the scenes `races/crash-approved-*`: "a mass-change pause is
confirmed, the engine's process dies before or while using the approval
(the approval is lost with the process), and after the restart it asks
again. Asking again for the same crossing after a lost approval is
right ... A count restarts only by a confirmation the device took and
used." Where a device shows a new pause after its engine died under an
approval, that approval is ended without restarting any count
(`Guard::lose_approval`): what it had let go stays counted, so the
pause that asks again is due by what is left with what went. A device
that goes on without asking is judged as before.
`race_an_approval_lost_with_the_engine_is_asked_for_again`, both ways.

### The mass-change guard's rulings of 2026-12-05 (the engine review's F1 to F5; the simulator's `mass-guard` scenes)

The lead's rulings of 2026-12-05, as given:

- R1's denominator: "the line is 50 files AND a quarter of the files of
  that mount and side that are to STAY: items whose removal is already
  approved and pending are not counted in the denominator; and the line
  follows the mount as it is at each step (it is not fixed when a count
  first crosses 50)."
- An approval's end: "an approval covers the change it was asked about:
  it ends when that change is carried out, when the device's plan no
  longer holds that change of that item (e.g. the other side restored the
  file), or when the item's place or content changed again and the device
  has heard of it; a later, new change of the same item is not covered."
- A backend act: "a change made behind Hearth's own interface (the
  scenario's backend edits and deletes) to an approved item counts afresh
  like any other side's change once the device has heard of it; where
  Hearth reports no content hash, judge by the entry's version."
- Overtaking: "a removal that overtakes an approved replace of the same
  item is not covered by the replace's approval: any such removal before
  a question, past the line, is a finding."

The lead again, the same day, on two readings the model asked about
(the line's own departed files, and moves out heard in one read):

- (b) "The line's denominator is the files of that mount and side that
  are to stay NOW plus this count's own items that have already left: a
  count is measured against the mount as it was apart from the count's
  own removals. Your example: 400 files, 49 removed earlier under this
  count, 50 more planned: 99 against (351 + 49) / 4 = 100: no question;
  the 100th asks. What 'follows the mount as it is' means: everything that
  left the mount for OTHER reasons (the person's own removals that were
  asked and confirmed under another count, moves out to another mount,
  another side's count) is out of the denominator at once; it is not
  fixed at the first crossing."
- (a) "Files that the same plan moves OUT of the mount are not files that
  are to stay: they are out of the denominator from the moment the device
  knows of the move (it has heard it), carried out or not. Your example:
  home 1,000, count 51; the device hears in one read 800 moved into Team
  and 140 of the remaining 149 removed: the line is against 149 (+ the
  count's own departed 51): 191 against 200 / 4 = 50: a question is due."
  "In both, the count itself is as ruled before: made from what the
  device knows when it plans."
- The lead's correction of (b), the same day: "R1 says ABOVE a quarter,
  so in the example (400 files to stay counting the count's own 49
  departed) 99 asks nothing, 100 is exactly a quarter and asks nothing,
  and the 101st asks." And: "the count's own departed are added only
  while that count lives: a count ends by its quiet day (R1), and a new
  count after it starts from the mount as it then is." The model's
  comparison was strict already (`over_line`); the departed are read from
  the count's own items, so they end with it.

The new sync lead, the same day (from the seventh engine review): "an
R1 count's quiet day runs from the last counted change CARRIED OUT (not
planned); a count with removals still waiting never runs out; an
answered count's approval ends by the same quiet day; counts are of
files, each file once (a file removed, restored and removed again is not
counted twice)." The model counted from carried-out changes already
(`Guard::quiet_days_end`, at the step that made them), and no count ends
while an approval runs or a pause asks. New: an approval ends at the
device's first engine step a quiet day after its confirmation or its last
counted change, when none of its removals is still waiting
(`Guard::note_step`, the stand-in's `end_quiet_approval`); and `Items`
gives a file back at the place it left, with the content it had, its old
number. Not built: a count without an approval whose planned removals
wait unknown to the trace (a plan is not in it); the model sees waiting
removals only as an approval's pending ones or a standing pause.
Regressions `quiet_day_ends_an_answered_approval` and
`a_file_removed_restored_and_removed_again_counts_once` (fcbab0d's stand-in
asked in both, and its checker held the device to it).

The lead's ruling on the engine's case e2 (2026-12-05): "a counted
change belongs to the mount the file is in when the change is CARRIED
OUT; a counted change whose item was heard in another mount before it
runs leaves the old count and counts afresh in the new mount." The
model counts each change at the step that carries it out, so Hearth's
side followed it already (the entry's path in Hearth's tree before the
step). The disk's side did not: a removal or overwrite was placed by its
path on the disk in Hearth's tree, and where Hearth had moved a mount
while the device's folder was still at the old place (removals go before
moves, 3.7), the mount's files counted in home. Now a path on the disk,
and a row of the synced tree in the line, is in the mount its synced
rows say (`MountPlaces::of_row`): walked up from the path, the first row
that is a present mount's root entry names that mount wherever Hearth
has it; rows up to the top with no root on the way are home's; a path
with no row at its top is placed by Hearth's tree, as before. The
pause's plan (`plan_items`) reads its mounts the same way, and so does
the stand-in. Regressions `r1_a_removal_in_a_mount_hearth_moved_counts_in_that_mount`
(60 of the 60 files of a share Hearth moved: 2b3c164 counted them in a
home of 1,060 and asked nothing, the checker silent) and its twin
`r1_the_line_of_a_mount_hearth_moved_holds_its_files_where_the_device_has_them`
(60 of 300: 2b3c164 counted the 300 in no line and asked).

The eleventh review (docs/reviews/2026-12-05-model-delta-4.md) and the
lead's rulings on it, as given:

- "A count belongs to the mount's IDENTITY; a mount move does not end or
  restart it." `MountPlaces` names a mount by its `MountView::id`; every
  count, quiet day, flag, pending removal and plan item is keyed so. A
  pause's crossing still names its mount by its place (the trace's
  `Crossing::mount`), read through the mounts of that moment
  (`MountPlaces::at_place`; a place no mount has is kept as it is and is
  an empty window, MR2). Finding 1's probe.
- "Ruling (a) holds on both sides. Files moved out of the mount, by
  Hearth or by the person (once the disk shows them gone from the mount
  and present elsewhere), are not to stay." The line takes out a synced
  file whose place the device's last look (`local_view`) no longer
  holds while that look holds its content at a new place of another
  mount (`moved_out_on_the_disk`; a disk has no ids, the content ties
  the places, each file standing for one row). Finding 2's probe.
- The count's own departed items are counted by item: one that left
  (followed no more) and whose first place the synced tree no longer
  holds with its first content (`Items::has_left`); a new file at the
  name is another item, a removal of this run whose row the tree still
  holds is still a file of it. And the lead on finding 5: "The line
  counts only files whose SYNCED BASE is in that mount's synced tree when
  the plan is made ... A file the device has heard arrive on Hearth but
  has not yet synced is not in the line, and neither is a file not yet
  followed into the mount. 'To stay NOW' in ruling (b) reads within that
  synced tree: synced files not planned to leave, plus this count's own
  departed." `line_a_departed_item_whose_name_holds_a_synced_new_file_stays_departed`
  (new files synced before the plan: no question) and the review's probe,
  now `review11_finding_5_new_files_heard_at_departed_names_are_not_in_the_line`
  (heard, not synced: a question is due).

The lead on a restore while a mount's folder waits at its old place
(met building the test of the mutant `known-any-place`, not from a span):
"the files under the waiting, listed folder STAY ROWLESS while it waits
... a resync without history (R22) rebuilds rows only where the device
and Hearth meet at the same place ... Once the listing clears (the
person's n1 goes, so the mount folder takes its place), the 3.5 creation
row applies." I8 asks no row under a device folder listed
`other_name:<p>` whose `p` is listed `mount_place_taken`
(`waiting_mount_folders`); once the folder has moved the rows are asked
again. `restore_a_waiting_mount_folder_stays_rowless_until_it_moves`
(failing on 8f1bb92: .work/logs5/restore-wait-old.log).

Span 58000-59999 on c71d250, two faults older than the range (the same on
fd6d9bf): seed 59779, every watch of files in use (the stand-in's,
`History`'s, `InUseWatch`) was keyed by the NFC path, and on NTFS two
names of one NFC path (`\u{c5}`, `\u{212b}`) are two files: the file in
use made a folder, the other kept the watch, and the stand-in listed the
folder `in_use`. Each watch now follows the file as the disk spells it
(`listing::file_in_use_spelled`). Seed 58489, `touched_listed_items` held
a `name_refused` item through a run in which Hearth deleted its entry
(its pair's `other_name` listing ended): row D removes it, and what a
program's write put back at its name is a new item. Tests
`seed_59779_*`, `seed_58489_*` (failing on 8f1bb92:
.work/logs5/s58-tests-old.log).


The proof seeds' cause C9 (seeds 10411, 16037, 30253; the sync lead,
2026-12-05): a stand-in fault. A pause shown while an approval runs named
the running approval's window by the stand-in's own rule of seed 6630
(its approved items still in the plan) where that window held one
approved replace (another device's edit of `n1`): 1 file of 53, under
the line, which the lead's rule on named crossings (2026-12-04) forbids
and the checker reported. The stand-in now names such a window only where
it is past the line as the checker counts the new pause's window (what
came afresh in it, with the approved items the plan carries).
`proof_seed_10411_a_pause_during_an_approval_names_only_counts_over_the_line`.
Proof seed 30253 met the overtaking rule itself: Lap's approved replaces
were carried out, and only then did another device remove Hearth's
folder; the fifty removals that followed are a later change, under the
line, and the rule had reported them. A removal overtakes an approved
replace only while the replace is not done (the content it takes is still
the synced one), and the removals "known" ahead are only those of items
not yet replaced. `proof_seed_30253_a_removal_after_the_replace_is_no_overtaking`.

And the ninth review's note 17, sent on by the lead the same day: a
device hears of another's change of an entry also through an answer
about that entry, "a 404, 409 or 412 answer to the device's own write, or
its own download of the entry".

Built in `check/guard.rs`, shared with the stand-in:

- The line (`line_total`, `pending_removals`): the files of the mount in
  the device's synced tree at the start of the engine's present run (each
  outside event starts one, so what left for other reasons is out at
  once), less those whose entry the device's view of Hearth at the judged
  step has in another mount (a move out, heard, carried out or not), less
  the removals the running approval let go that are still pending then
  (the item's synced row still there, no write of another heard at its
  entry, the device not heard that its plan no longer holds it), plus the
  count's own items that have already left the synced tree (by the path a
  loss first named them at, `Items::path_of`). A pause confirmed while an approval
  runs is judged due against the same line, with the removals the
  approval before it still had pending (the simulator's mg-5: a device
  that asks for 240 of the 500 kept is right, not a pause under the
  line).
- An approval's end: the plan's items are read at the confirmation
  (`plan_items`), each a removal or a replace by the content shown; a loss
  is approved only where its place holds, after the step, the content the
  pause showed (`approved_loss`'s new `outcome`): a removal that
  overtakes an approved replace, or a replace with a later content, is
  not covered. The device's views of Hearth after its steps since the
  confirmation are kept (`ApprovalWatch::heard_kept`); one that shows the
  disk's content back at the entry or the row's place, in sync, ends that
  item's approval. Carried out, an item lets one loss go, as before.
- A backend act (`admin backend-edit`, `-retype`, `-delete`) marks the
  entry it names as written, also where it leaves the same content (the
  entry's version), heard from the device's next changes or tree answer.
- Heard through the device's own answers (`ApprovalWatch::heard_through`):
  a write refused 404, 409 or 412, or a download done, makes another's
  unheard change of that entry heard.
- Overtaking before the question (`Guard::judge_overtaking`): at a step
  of an approval that removes items the pause showed to be replaced, the
  count there with the overtaking removals the device then knew of and
  had not yet made (on the disk: gone from its view of Hearth; on Hearth:
  gone from the disk) past the line is a finding ("a pause before the
  first removal"), one per window.

What the simulator's runs showed (`.work/logs/d2-*.log` of the branch's
worktree, the model of fcbab0d with a diagnostic print, on the engine of
84e1758): the simulator stops a run at its first finding and the model
judges the trace so far. mg-1 and mg-1b ended at the scenes' first
expected pause, which is not R1's (51 removals of 1,000 are under a
quarter), so the model never saw the rest; mg-3 and mg-4 ended at the
world's finding with the engine having asked before every replace and
removal (pauses at trace steps 1198 and 1291, confirmed, then the
changes); mg-4b's engine removed nothing on either side (cell E), which is
right; mg-5 the model reported. The wrong runs are therefore built here
on the stand-in (tests/mass_guard.rs).

Regressions (tests/mass_guard.rs), each run on fcbab0d's sources first:
`denominator_a_burst_while_approved_removals_wait`,
`mg5_the_line_counts_what_is_to_stay`,
`approval_end_a_change_that_went_away_covers_nothing_later`,
`mg3_an_approval_covers_the_content_it_showed`,
`backend_act_a_new_version_of_the_same_content_counts_afresh`,
`mg4_removals_that_overtake_approved_replaces_ask_first`,
`overtaking_uploads_removed_by_the_person_ask_first`,
`heard_a_refusal_of_its_own_write_is_news_of_the_entry`,
`line_moves_out_heard_in_one_read_are_out_of_the_line`,
`line_the_counts_own_departed_items_stay_in_the_line` (both ways: 99 of
400 passes, which fcbab0d reported; 100 asks nothing either; 101 asks); pinned (fcbab0d
reports them too): `mg1_the_line_is_the_mounts_present_size`,
`mg1b_a_move_out_of_the_mount_lowers_its_line`; allowed twins in each, and
`mg5_twin_under_the_line_of_what_is_to_stay`,
`mg3_twin_the_approved_content_goes_unasked`,
`mg4b_the_persons_removal_of_files_whose_download_waits_asks_nothing`
(by the plan's cell E no question is due there: "local delete against
remote edit. The edit wins: the new remote version is downloaded").
Unit test `check::tests::mq12_a_refusal_or_a_download_of_the_entry_is_news_of_it`.
Mutants (tests/mutants.rs): `LineCountsApprovedRemovals`,
`ApprovalIgnoresLaterNews` (an item changed again, heard; bitten by the backend scene),
`CountsOvertakingAsApproved`.

### A kept create whose name Hearth later holds (plan ruling; 2026-12-05)

The lead, from the plan: "a file listed read_only_create whose name
Hearth later holds: equal content is one item; different, Hearth's file
comes down at the name and the device's becomes a conflict copy, listed
read_only_create, nothing sent. Another spelling: the device's item is
never touched (E40). The order of arrival (same round or later) changes
nothing." The model kept the device's file at the name and had Hearth's
wait, listed `name_clash`. Now such a file joins the clash of its name
in the merge (`reconcile::resolve_server_clashes`: by the same bytes)
and the rows of files decide; its copy stays on the device, listed.
`plan_ruling_a_kept_create_whose_name_hearth_later_holds` (different,
equal, another spelling; in one round and in two) and its companion
(the copy sent, and Hearth's file not held, are reported).
`seed_10299_companion_*` keeps its scenario; its assertion follows the
listing to the copy.

And on row B.1 behind a hold: "an unsent edit whose entry is gone goes
up new in its last synced FOLDER under the name the file has on the
device now" (the model sent it under the row's old name). Stand-in
(`send_held_edits`) and checker (`held_edits`: the new row's name is
the file's present one, or a conflict copy's of it).
`plan_ruling_an_edit_of_a_gone_entry_goes_up_under_the_files_present_name`,
with its companion (sent under the old name, the edit is reported as
not sent).

### A file Hearth moved into a folder the device cannot hold; the rows of a moved mount (seeds 20983, 21031; 2026-12-05)

The lead, from the plan: Hearth moves a file into a folder that is not
on the device because its name cannot be held: "the file stays at its
synced place, listed other_name with Hearth's place; content and delete
sync by identity; the move is followed when the folder can be held ...
If the destination folder is on the device under its old name (R10),
the move is followed into it and nothing is listed for the file." And,
on seed 20983, the listings in the model's terms: "the file kept at its
synced place is other_name on the device's path, and on Hearth's path
it carries the reason of the folder above that the device cannot hold"
(with the folder's own `device_refused` listing: three in all). The
model took the file off the device, under the folder's listing. Now the
merge keeps it (`reconcile::keep_what_moved_into_an_unheld_folder`, in
stage 8) and the listing is true by the folder above
(`listing::in_a_folder_the_device_cannot_hold`). A folder as a file,
the lead on my question: "R42's fourth point speaks of the renamed
"item", file or folder ... and R10 says a folder's contents go on
syncing under the old name. So a FOLDER Hearth moves into a folder the
device cannot hold stays at its synced place with what is in it, listed
other_name, its contents syncing by identity; the older decision-table
test that takes it off the device pins the opposite of the plan: change
it and say so". Changed: tests/decision_table.rs
`finding_7_a_device_only_file_keeps_its_folder_when_hearth_moves_it_away`
(the folder `g` stays with `k.txt` in it, listed by the folder above;
before, `k.txt` left the device and `g` stayed `holds_listed` for the
one file Hearth refuses), its tree texts untouched.
`sim_20983_a_file_moved_into_a_folder_the_device_cannot_hold_stays_and_syncs`
(the three listings; Hearth's edit and delete by identity; the folder
renamed to a name the device can hold, the move followed) and its
companion (the file taken away, and the file left stale, are reported).

Seed 21031 at 76e2486, a checker's fault: the engine's synced rows of a
mount follow Hearth's move of it at once (a trace's synced tree is by
Hearth's path), while the mount's folder stays where it was and the
person's folder holds the new place (case (b) above). The history took
the folder at the row's new path for the mount's, and called the
person's folder's `mount_place_taken` untrue. A folder at a row's new
path is not the row's while the folder that row was made for, or the
one the device knows as the mount's, is still on the disk elsewhere
(`History::note_known_folders`, `note_mount_roots_synced`).
`sim_21031_the_rows_of_a_moved_mount_follow_hearth_and_its_folder_does_not`,
with its companion in the test (the mount's own folder gone from the
disk: reported).

### The proof seeds of 2d15e0e (2026-12-05)

The dry run of the proof at 2d15e0e (spans of 2,000 seeds of
`naive_sync_satisfies_every_checker`, 0 to 39999) failed in every span:
69 seeds. Replayed one by one on 3b3f891, 66 still failed (4455, 22266
and 34383 were the conflict copy of a conflict copy, fixed by e8865b1).
Nine causes; eight fixed, each with a test in tests/proof_seeds.rs that
fails on 3b3f891:

- C1 (checker): R27's unread files (`check_i3`) took every `in-use`
  fault as a file the disk refuses to read, also where the disk had no
  file there (a root away, a file made later) and after the watch of
  3.10 ended (the person moved the file away, a replaced root was
  confirmed). One watch of files in use now serves I2 and R27
  (`InUseWatch`, the rules of `check_in_use` unchanged). 21 seeds.
- C2 (stand-in): a download was skipped where the disk held the content
  anywhere, also in a file the disk refuses to read (denied, in use); the
  file was put in place from bytes no engine could read. Only a readable
  file stands in for a download (`reads_locally`).
- C3 (stand-in): the commit found denied and in-use files by the volume's
  name while the round compares paths in NFC exactly, so a file the round
  had sent from `d3/F4.TXT` kept the old row of the denied `d3/f4.txt`.
  27 seeds (case, final sigma, sharp s).
- C4 (stand-in): a share that left while the device was offline and that
  a restore brought back before the device read the mounts was still
  told as gone; the restore's return now goes the way of any return
  (`tell_share_back`). 7 seeds.
- C5 (stand-in): a row the round would take up for an unread file at a
  path Hearth also refuses is held for the denial or the use, ahead of
  the refusal: before, the refusal's hold found nothing to change, and
  the file kept neither a row nor a listing. 5 seeds.
- C6 (checker): `check_mount_place_taken` took the mount's own file, kept
  under another name than Hearth's (R10) in the mount's own folder (case
  (b)), whose edit went up to its entry, for the person's folder sending
  into the mount.
- C7 (stand-in): after a restore the stand-in gave the folder it knew as
  a mount's a new id and merged without the mount's root row, so a mount
  Hearth moved meanwhile was not followed (`with_known_mount_roots`;
  `forget_identities` keeps that id). Its consequence for seed 38581: a
  restore's own change of a mount's path is no move for
  `check_mount_moves` to follow.
- C8 (checker): after a lost database a file still unread and Hearth's
  entry at its name are two items (the lead's ruling of 2026-12-05); the
  person's delete of the file is no act on the entry, and Hearth's file
  may stay and come down (`outcome::deleted_unread`).
- C10 (the model's merge; new since 2d15e0e, found by the spans on
  48b8f13: 1696, 2530, 3410): stage 8 keeps an item Hearth moved into a
  folder the device cannot hold (`keep_what_moved_into_an_unheld_folder`),
  but the name-clash loop spread "Hearth's alone" again without that
  rule, so a clash anywhere in the round took such a folder off the
  device. The loop now spreads by the same rule
  (`spread_what_is_hearths_alone`).
- C11 (checker; seed 2530 again on 691ec56):
  `check_kept_out_of_unheld_folders` forgot the rows a device held at a
  lost database or an accepted replaced root, not at a restore, whose
  resync has no history either; a restore now ends them too.
- C12 (the model's merge; spans on 9d836de: 5385, 40397, the run
  panicked): stage 8's clash loop took an item renamed on Hearth to a
  spelling the engine's key calls its own (`ẞ` folds to `ß`) for the
  holder of that name, though the volume (NTFS, FAT: their upcase table)
  holds it apart and holds the new spelling as one with another item;
  the disk was asked for both. A rename to another spelling holds the
  name only where the volume holds the two as one (R7: the disk decides).
- C13 (the model's merge; span 40000 on 9d836de: 40309):
  `settled_base` put the row of a file kept at its synced place (moved by
  Hearth into a folder the device cannot hold) at Hearth's place when an
  entry waiting on Hearth alone (a name clash) had its device place; the
  row then hung below a folder the synced tree lacks, and was lost. Only
  an entry the device holds has a row to meet.
- C9 (fixed by the guard): 10411, 16037, 30253. A pause shown while an
  approval runs names, by the stand-in's rule of seed 6630, the running
  approval's counts whose items are still in the plan; the checker's MR2
  rule finds such a count under the thresholds and reports it. Still
  failing on the guard's branch at 87bb1ab; the guard's author has the
  scenario.

### The tenth review's findings 1, 2 and 3 (2026-12-05)

docs/reviews/2026-12-05-model-delta-3.md (review-model9). Finding 1
(blocking) and 2: `readings::mount_folders` gave every earlier place of a
mount on Hearth, where the disk has a folder, that mount's known names,
whatever folder stood there: another mount's folder now at that place
(Club's at `Team`, where Crew's mount was), or the person's own home
folder made there after the device carried the move out, borrowed
Crew's names; on `nfs` a share's file was deleted and the person's file
sent into a share, or a home folder deleted and made anew. Now an
earlier place lends the names only where the folder there is no other
synced entry's (no synced row, or the mount's own root row): the
simulator's race of a mount's folder made again at its old place before
the engine's rename keeps its reading. Finding 3: the rule of an entry
kept out of a folder the device cannot hold asked only of the synced
rows held at the settled point, so a device that dropped its rows took
the entry away unreported. Now it asks of every entry the device has
held a row of since its base was last lost (a deleted database, or a
replaced root its person accepted: seed 20711 stays green).
`review10_readings_finding_1_*`, `_2_*`, `_3_*` (failing on 4a4eca6:
.work/logs3/rd10-old.log).

### A file read where it is now (the property run's seed 42310; 2026-12-05)

R27's "the disk refuses to read it" asked of every place the file had
in the window: Lap's `d2/n3`, denied by its path, moved with its folder
to `d10/d2/n3`, which the disk does not deny, and the resync after a lost
base read it there and took up its row. Now the refusal is asked where
the item is now (the last place its renames took it).
`sim_prop_42310_a_file_moved_out_of_a_denied_path_is_read_at_its_place`
(failing on 4f5710f: .work/logs3/p42310-old.log); the unread file's
rulings (`ruling_unread_*`) still pass.

### An equal file with no row is adopted, not sent again (the simulator's seed 22768; 2026-12-05)

The lead (E84 for the engine): "the engine must adopt, not send again":
after a store cut took the record of an upload, the new life read
changes in which Hearth held `n3` with `c9`, its disk `n3` with `c9`,
and no row, the state after a lost record (I12), and sent the bytes
again (refused 409). The plan's 3.5 creation row (sync.md:518, "file and
file, equal hash -> adopt as one node, no transfer"), and its lines on
equal contents adopted after a lost database. `check_equal_adopted`: a
device that has heard (a changes or tree answer) that Hearth holds at a
path, under the same entry still, the content its own file there holds,
and has no synced row there, never uploads that content there (I11 kept
strict beside it). `sim_22768_an_equal_file_with_no_row_is_adopted_not_sent_again`
(failing on 6cb72d2: .work/logs3/s22768-old.log).

### A folder renamed, then made a file (the simulator's seed 22756; 2026-12-05)

Offline, Desk's person renamed the folder `.hidden` to `a*b` and then
made `a*b` a file. The engine, which looked between the two acts, sent
the rename (the folder's entry moved to `a*b`) before the folder's
delete and the new file. `check_folder_deletes` reported every move of a
folder its person deleted ("what is made after it is a new folder"), but
this move is the person's own, made before the delete: the entry goes to
a place its item had (`EntryPlaces`), and no folder made anew takes it.
Now such a move passes; a move to any other place stays the finding.
`sim_22756_a_folder_renamed_then_made_a_file_may_be_moved_first`
(failing on d189c46: .work/logs3/s22756-old.log).

### Names on real disks (the lead, 2026-12-05, GitHub run 47503601807)

Measured on real NTFS and APFS: NTFS keeps apart `K\u{212a}`/`kk`,
`ſ`/`s`, `Straße`/`STRASSE`, `ẞ`/`ss`, `ẞ`/`ß` and the dotted and
dotless i's; APFS holds the first five as one name each (normalisation
and full case folding) and keeps the i's apart. The ruling: NTFS
compares by per-unit uppercase from its own table, which merges none of
these. `name::volume_key` now: NTFS and FAT, a lowercase letter to its
uppercase only where that lowercases back to it (one unit to one); APFS
and HFS+, NFC, full case folding (C and F), NFC again. This replaces the
mapping of b568b6d below, which joined `ſ` and `s`, and `ı` and `I`, on
NTFS. `name::tests::volume_keys_agree_with_the_real_disks` (failing on
1c6a1ef: .work/logs3/keys-old.log).

### R19, a download of an entry whose hash Hearth does not know (the simulator's E82, seed 22798; the model's M9; 2026-12-05)

The lead's ruling on 22798: such a download is checked by size and
etag only, so bytes altered in flight (size kept) may be placed and
become the synced content; the model takes them as agreed while Hearth's
hash is unknown and holds the device to Hearth's bytes once it is known.
`check::hash_unknown_by_step`: a file a backend act made of a folder
(`admin backend-retype`) has no hash on Hearth until a write through the
API sends its bytes (the hashing job has no word in the model). For such
an entry R27's row (I3), I4/I5's "content nobody saved" at the device's
file, I8 (the item and its row) and the exact outcome take the device's
verified bytes as Hearth's. `sim_e82_a_hash_null_download_altered_in_flight_is_the_agreed_content`
(failing on 1c6a1ef: .work/logs3/e82-old.log), and its companion (a
file whose hash Hearth knows, altered the same way, is reported). M6
(the R1 line, mass-guard mg-1 and mg-5) passes with the guard merged
(.work/logs3/sim-m9.log).

The lead on the eleventh review's finding 3: "R19 relaxes the hash
check only. The bytes placed must still be a COMPLETE download of the
announced size and etag; a half-written file is never visible at its
name (I4)." A complete download of that size and etag holds another
content only where it was altered in flight, which the model has as a
`corrupt` fault on that device: I4/I5 take a hash-null entry's unknown
content as agreed only on such a device; anywhere else it is torn (I4).
`review11_finding_3_*`; and an entry's hash is known again once a write
through the API sends its bytes
(`a_hash_null_entry_written_through_the_api_is_held_to_its_hash_again`,
the review's mutant `hash-never-known-again`).

### NTFS compares names by its upcase table (the simulator's seed 22117; 2026-12-05)

The lead: "NTFS compares names through its upcase table, a
per-UTF-16-unit simple uppercase mapping, not Unicode case folding.
upcase('k') = 'K' (U+004B), and U+212A KELVIN SIGN maps to itself. So
'K\u{212A}' and 'kk' are two different names on NTFS." The model's
`name::volume_key` folded NTFS and FAT names by Unicode simple folding
(the Kelvin sign to `k`), so its own run never made `kk` beside
`K\u{212a}`, and the engine's run, which did, read the person's delete of
`kk` as a loss (I1). Now NTFS and FAT map each character to its
uppercase where that is one character of as many UTF-16 units, else to
itself (as the simulator does). `name_key`, the engine's estimate (R7),
is unchanged. `sim_22117_ntfs_compares_names_by_its_upcase_table`
(failing on 691ec56: .work/logs3/s22117-old.log). The lead will have this
measured on real NTFS and APFS. Note: by this mapping U+017F LONG S
uppercases to `S` and so is one name with `s` (as in the simulator); the
lead's ruling names it among the pairs NTFS keeps apart: for the
measurement to decide.

Since the thirteenth review's finding 5 (2026-12-06) NTFS and FAT read
the table itself, not Unicode's present case pairs: the twelfth review
had found Georgian and Cherokee letters the table leaves alone, and the
thirteenth five more (`ɡ`, `ɥ`, `ʞ`, `ϳ`, `ꞵ`); the whole table against
the old mapping differed in 85 units, both ways (the table also joins the
Greek letters with ypogegrammeni to their titlecase forms). The table is
data in the crate (crates/model/data/ntfs-upcase-windows7.txt), read
from ntfs-3g's `ntfs_upcase_table_build` with the Vista and Windows 7
changes, checked against the MD5 ntfs-3g records for the `$UpCase` of
Windows 8; its entries are the same as the simulator's and the test
kit's (crates/core/data/ntfs-upcase-windows-7.txt on the core's
branches), kept here apart because the model is the engine's
independent judge. `ſ` maps to itself by it. Tests: tests/review13_names.rs
(the letters, the Greek titlecase joins, and every join of the table one
name to the engine's key, as `one_name_key` relies on).

### The exact outcome compares names in NFC (the property run's seed 3560; 2026-12-05)

With a denial no longer turning the exact outcome off (4a4eca6), a
window holding a name the person typed with the Ångström sign (U+212B)
was compared with the merge's outcome by spelling: the device's
`d2/\u{212b}ngström` and the merge's NFC `d2/Ångström` were two paths,
each reported I7. I8 asks names equal in NFC; the outcome's comparison
(`outcome::tree_diff`) now compares them so.
`sim_prop_3560_the_exact_outcome_compares_names_in_nfc` (failing on
2445df7: .work/logs3/p3560-old.log). The span's other red seeds (547,
1700, 3111) are in the old proof's list, which another helper classifies.

### The tenth review's finding 9: the device's own write, as ruled (2026-12-05)

The ruling on seed 21844 is of content the device downloaded and wrote
in this run. `check::EngineWritten` also took a file the engine put back
from its temporary place (a swap undone), and kept its mark past a lost
database. Now a content the engine moved from the disk into its
temporary places is no download when it comes back, and a lost database
forgets the marks. `review10_rights_finding_6_*` (2; failing on 3109fe0:
.work/logs3/f9b-old.log); `sim_21844_*` still pass.

### The tenth review's finding 8: a 403 write its person took back (2026-12-05)

A false red: a write refused 403 against the rights held, the mounts read
confirming them, and the person then took the act back (renamed the file
back, edited it back): nothing is left to send, and the refusal was
still owed at the settled point. Now a refusal is not owed where the
device holds at the place what Hearth holds there, and for a move,
nothing at its target (`check::taken_back`); an engine's own undo stays
judged at its step (`check_moves_undone_unread`), and a refusal with
something still to send stays owed (`review9_finding_3_*`).
`review10_rights_finding_2_a_write_its_person_took_back_is_owed_no_more`
(failing on ba36fee: .work/logs3/f8-old.log).

### The tenth review's finding 6: a crossing at a share's edge (2026-12-05)

A rename, move or copy across the edge of a mount whose rights a device
held otherwise than Hearth (or of a refused place) made the whole window
inexact, for every mount: a person's rename in another share, undone and
unsent, passed. Now such a crossing sets aside only its two ends (and
what is below them) with that mount (`Window::crossing_unread_edges`);
the rest of the window is exact.
`review10_rights_finding_3_an_undo_in_another_mount_is_judged_whatever_crossed_a_share_with_rights_unread`
(failing on c069d44: .work/logs3/f6-old.log), its twin
`review10_rights_holds_the_undo_without_the_crossing_or_the_rights_change_is_reported`.

### The tenth review's findings 4 and 5: `earlier_places` by identity (2026-12-05)

`History::earlier_places` followed renames back by path alone, so a new
file made where another item had passed through took that item's
earlier places: a home file moved through the share's folder and back
out lent `d2/n2` to the new `Team/n2`, whose move "into the share" then
passed case (b)'s I3 allowance (finding 4); and a never-synced file made
at a place a held file passed took a copy's name and was sent (finding
5, the ninth review's finding 9 again). Now the walk back stops where its
person took the item at that place away between the rename and the
later move (moved it out, deleted it, changed its kind:
`person_removals`); an engine's own move makes no new item.
`review10_mounts_finding_1_case_b_*`, `review10_mounts_finding_3_*`
(failing on 3474753: .work/logs3/f45-old.log). The same misreading in a
share at its own place (no case (b)) passed too, older than the range:
the exact outcome compared paths and contents only, and both readings
leave the same ones. Now it tells entries apart: each entry of Hearth's
tree at the window's start that the outcome keeps within its mount is at
the outcome's place (`Window::entries`; an entry Hearth no longer has is
skipped, R52 row B's new file being the merge's same node).
`review10_mounts_finding_1_a_home_file_moved_through_the_shares_folder_stays_out_of_the_share`
(both halves; failing on 8b84bda: .work/logs3/f4b-old.log).

### One lasting step no longer ends the exact outcome (the tenth review's must-fix; 2026-12-05)

docs/reviews/2026-12-05-model-delta-3.md (review-model9): one `admin
refuse` anywhere in a run (and `e2ee-required on`, `deny`, `deny-end`,
`no-trash`, `in-use`, `in-use-end`) turned off the exact settled outcome
for the rest of the run (`blocked_ever`), and the generator draws all of
them. Now `outcome::exact_windows` keeps the exact outcome beside such a
step and sets aside, for the rest of the run, only what the merge knows
nothing of (`SetAside`): for a refused, denied or in-use path, the item
there, what is below it, the folders above it (R44 keeps them for it)
and its conflict copies beside it; for the encryption policy, the items
of home (the mount it binds); for a device without a trash, the items it
lists `no_trash` (its removals kept on the device, R52) and what is
related to them. A rename, move or copy that touches a set-aside place,
or goes between home and a mount while home is set aside, makes its
window inexact. Before, such a step also made its own window inexact;
now the window is judged beside it.
`review10_refuse_finding_one_unrelated_refusal_lets_each_wrong_run_pass`
(the review's probe, failing on 664d048),
`review10_refuse_every_lasting_step_keeps_the_exact_outcome_beside_it`
(each other step; failing there too), and the allowed twins
`review10_refuse_the_stand_ins_runs_with_a_refusal_first_pass`. With a
model mutant that forces the old behaviour, those two tests fail; no
test of the mutants suite (0 of 57) and no regression (0 of 678) does.

### A denial's listing after its end (2026-12-05; the simulator's named scene `sim-a-folder-kept-for-a-listed-item-beside-a-file-at-its-name` and its seed 21900)

The simulator's adapter now records `deny-end` where a settle lifts a
denial. The lead: "A listing that was true while the deny stood must not
be called untrue at the very settled point that lifts it, before the
device has had a step to read the file again; and it must be called
untrue if it still stands after the device has read. One rule for both
scenes." In the named scene the engine ran on after the end (a changes
read, its listings) without reading the denied path again, so "a step"
cannot mean any engine step. Built: after a `deny-end`, the device's
listing for the denial stays true until it reads the path again (an
upload from it, or a change of its engine's on the disk there:
`History::denials_ended`), and, as R46's slow timer retries such an item,
at most a period of the slow timer after the end
(`check_quota_retry_due`, by `History::denial_ended_at`).
`a_listing_for_a_denial_stays_true_at_the_settled_point_that_lifts_it`
(the old checker: the simulator's I10; also ten minutes later, nothing
read); its companions
`a_listing_for_a_denial_is_untrue_once_the_device_has_read_again_or_its_retry_is_due`.
Replayed on origin/sim-final dc8e533 with this model: the named scene
and quick seed 21900 pass.

### The folder's row wins once Hearth deleted the old entry (the simulator's seed 21612; 2026-12-05)

The lead: "the folder's row wins. When Hearth has DELETED the entry
(101 replaced by folder 102), the device's edited file has no base any
more (row B: it is a new item of the person's, here under a name Hearth
refuses: listed name_refused, kept on the device); its old synced row
must go, and the row at n1 is the folder's (entry 102). Seed 1367's
allowance (the old row of a listed item its person renamed is kept)
holds only while Hearth still has that entry." The model already judged
so (I8 on the engine's trace before the engine's 84e1758; origin/sim-final
42ea2e5 passes). Pinned: `sim_21612_the_folders_row_wins_once_hearth_deleted_the_old_entry`
(the stand-in's run passes; the old row kept at `n1` is reported, I8).

### What a device wrote itself, under a denial (the simulator's seed 21844; 2026-12-05)

The lead: "a row may take up content the device ITSELF downloaded and
wrote in this run, even where the disk then refuses a read of that
path: a device knows what it wrote. R27 stays for content the device did
not write and could not read (a file found on the disk)." `check_i3`'s
rule on a row's content (`synced_without_both`) now counts, beside a
read, the content the device's own engine put at the place
(`EngineWritten`: a step of its engine after which the disk holds there
a content that came from the engine's temporary places, its download,
and that the disk held nowhere before), until the person acts on that
place. `sim_21844_a_row_takes_up_what_the_device_itself_downloaded_into_a_denied_path`
(the old checker: the simulator's I3 at `n2.pdf`); its companion, the
same file found on the disk (no download of the engine's), is reported.
The simulator's adapter at 86f2462 records no `deny-end` yet (the lead:
the simulator's author has that task).

### A leftover's listing not yet dropped (the simulator's seed 21813; 2026-12-05)

The scene: the share `p20` leaves and Desk is told; offline, its person
deletes the folder and makes a new `p20` with a file; the share arrives
again and Desk lists `p20` `mount_place_taken`. Right by the lead's
rulings on seed 20837 ("a folder made after the leftover was removed is
the person's (if the device meets it only at the return:
mount_place_taken, nothing of it into the share)"). The model read the
listing as untrue: an offline engine writes nothing down, so its record
still listed `p20` `no_longer_shared` when the person made the new
folder, and `History::note_departed_folders` took the new folder back as
the leftover from that listing. Now a listing brings no folder back that
its person removed since the mount left (`person_removals`, as for
finding 7). `sim_21813_a_folder_made_after_the_leftover_was_removed_is_listed_at_the_return`
(the old checker: the simulator's I10 at `p20`); the leftover kept is
still the share's at its return (`seed_20837_*` and its companion).

### A file in use whose folder moved, and its end (the simulator's seed 21973; 2026-12-05)

The scene: a file held open by another program in `d2` on Desk (apfs);
Lap renames `d2` to `D2` by case only; Desk's engine follows the
folder's rename; the program lets go and Phone deletes `D2/f4.txt`, and
Desk deletes it too. The plan's row, sync.md 3.10 ("File in use: an item
the disk reports in use is listed "in use" after two failures ... A
retry never writes a download into a file in use (I2)") and the lead's
ruling on seed 3669 ("NTFS and a file in use" above: "the folder moved
with the file, where the system allows it, or the move waiting ...
report any outcome where the file in use is changed, lost or
overwritten") speak of the file; a move of a folder above it is no
touching of it, and the model already took the file along with such a
move. The plan reads as the lead reads it. The finding was the model's
own: the watch moved to `D2/f4.txt`, and the simulator's `in-use-end`
names the file by the path its fault named, `d2/f4.txt`, so the model
held the file in use for ever and read Desk's delete after the end as
"the file in use left its path" (I2). Now `check_in_use`,
`History::in_use` and the stand-in keep with each watch the path its
fault named, and `in-use-end` ends the watch named by either path.
`sim_21973_a_file_in_use_ends_by_the_path_its_fault_named_after_its_folder_moved`
(the old checker: the simulator's I2 at `D2/f4.txt`); its companion, the
file deleted while still in use after the move, is reported.

### The 403 rules' end and their window (2026-12-05)

Three items of the lead on the merged 403 work (140d7b8, "The ninth
review's findings 3, 4 and 6" below).

(a) What ends an owed refusal. Built: a carried-out write, a lost answer
or a mounts answer. The lead: a re-sent write answered with another code
(412, 409, 507) ends it too, "the device did send again; the new answer
is judged by its own rule", or a correct device is reported. Now any
answered request at the refusal's places ends it (`History::note_refusals`:
carried out, answer lost, or refused, other than a 403 `no_permission`
against the rights held, which is the second refusal); only a request
whose answer never came ends nothing.
`ruling_403_a_write_sent_again_and_answered_another_code_owes_nothing`
(507 then listed `refused:quota`: nothing found; 412 and 409: the 403
rule owes nothing); its companion `ruling_403_companion_an_unanswered_send_ends_no_owed_refusal`
(a send whose answer never came, and no send after the read: still owed).

(b) A 403 `no_permission` in a window, and the exact outcome. Built in
140d7b8: such a refusal set its whole mount aside from the exact outcome
for that window. A companion built for this item showed what that left
open: in a window with a 403 of one file, a device that undid its
person's rename of another file of the same mount, and sent nothing,
passed (both sides equal, so I8 saw nothing). Now a 403 sets aside only
what the refused write leaves (`outcome::Window::refused_places`): the
item at its place (a move's source and target) and what is below it
(a conflict copy an edit the rights refuse becomes, R9, comes only where
the rights read differ from those held, which sets the whole mount
aside, below; the first build also set such copies aside, which no run
needed: the ninth review's way of a mutant noticed by no test); the
rest of the mount is exact; a rename, move or copy across the
edge of such a place makes the window inexact. A mount whose rights a
device acted on holding others than Hearth's (`rights_held_otherwise`)
is still set aside whole for the window: what the device plans there
rests on rights it has not read.
What is still judged in such a window of what is set aside, as of every
item at every step and settled point: I1 to I6 (nothing saved removed,
nothing unsynced overwritten, every remote write with its condition,
nothing half written, the hashes), I8 at the settled point (both sides
equal, or the item listed), I9, I10 (each listing true, a listed item
untouched, and the 403 rules: a refusal against the rights held owed at
a settled point, a refused move undone only as R18 and the rulings
allow, `check_moves_undone_unread`), I11 and I12. Not judged there: that
the device reaches the model's settled outcome (I7's exact statement),
so a person's change of a set-aside item that the device undoes or
leaves unsent while both sides stay equal is caught only by the 403
rules.
`ruling_403_companion_a_window_with_a_403_still_reports_an_undo_or_a_loss`
(the undo of another file's rename, I7; a new file deleted unsent, I1)
and `ruling_403_companion_a_window_with_a_403_still_reports_what_was_left_unsent`.

(c) The settled-point 403 rules ask nothing of a device that is offline
(`fault <device> offline` without its `online`) or whose root is not
present: it can read nothing and send nothing. The lead's confirmation
of 2026-12-05: "the offline exemption of the settled-point 403 rules
stands".

### The ninth review's findings 5, 7, 8 and 9 (2026-12-05)

docs/reviews/2026-12-05-model-delta-2.md (review-model8). Each probe
`review9_finding_N_*` (crates/model/tests/review9.rs, the review's
probes.rs) was run failing on fcbab0d and is no longer ignored.

Finding 8, the inversion's reading by the disk at the look. The plan,
sync.md 3.4 rule 3: "For folders, at least one known child must still be
inside ... Where no birth time exists, only the known-child test
applies." `readings::inversions` gave the reading "deleted, and a new
folder made at the target" when the folder was empty at the step of the
rename; the engine sees the disk at its next look. Now the reading is
also closed where, at the window's end, the renamed folder holds a child
the engine knew in it as the window began (each known item followed
through the person's renames and deletes in the window,
`readings::known_child_inside_at_the_look`): `B` moved out, `A` renamed
`C`, `B` moved back into `C` is `A` moved, on every volume.
`review9_finding_8_a_folder_with_its_known_child_inside_at_the_look_is_no_inversion`;
the allowed twin (`B` stays out) is
`nfs_an_inversion_may_read_as_the_folder_deleted_and_made_anew`.

Finding 9, a never-synced file in a listed folder took a copy's name.
The rulings: point 3's copy ("Hearth's version is restored at the
file's device place"), and the held delete-and-recreate ("the device's
becomes exactly one conflict copy uploaded beside it; on the device the
file takes the copy's name once inside the held folder").
`check::took_its_copys_name` asked nothing of the file's history. Now
only the file those rulings speak of may take the name: an entry's file
its person moved into the folder from the place of the entry's synced
row, holding an edit the row does not have, where by the end of the
engine's run Hearth's version of that entry is on the disk at the file's
place (point 3) or Hearth deleted the entry and holds another file at
the row's name (the delete-and-recreate).
`review9_finding_9_a_never_synced_file_in_a_listed_folder_does_not_take_a_copys_name`;
the allowed twins
`ruling_held_delete_and_recreate_the_file_takes_its_copys_name_in_the_held_folder`
and `ruling_holds_point_3_the_file_is_listed_itself_inside_the_persons_folder`.

Finding 5, I9 and the model's own outcome disagreed. The lead's ruling
(2026-12-05): "a conflict on an engine-made conflict copy gives ONE
marker: the new copy's name is the original's name (the marker
stripped: a marker is only what the engine's own name format wrote in
full: label, date, time) with a new marker, numbered " 2" if that name
is taken; never a marker inside a marker, also for names without an
extension"; and "a two-marker name passes I9 only where a person typed
that NAME (a rename that changes the name; a move into another folder
does not make it theirs)". `name::conflict_name` names a copy from the
name with its markers taken off (`name::without_conflict_markers`; a
marker is what `parse_conflict_name` reads in full), which the settled
outcome and the stand-in both use; before, a copy of `f (conflict Desk,
...35)` was `f (conflict Desk, 2026-11-25 14.03 (conflict ...).35)`.
`is_conflict_copy_of` reads the original the same way. `check_i9` takes
a person's name from a create and from a rename or copy that changes
the name, no longer from a move under the same name.
`review9_finding_5_the_models_own_outcome_is_no_copy_of_a_copy` (with
and without an extension), `review9_finding_5_a_copy_a_person_moved_is_still_the_engines_copy`.
Changed as the ruling requires: `sim_43_companion_a_copy_of_a_file_the_person_named_like_a_copy_passes`
(its scenario untouched): the stand-in's copy of a file the person named
like a copy carries one marker, and the run passes; a copy named with a
second marker after the name the person typed still passes I9.

Finding 7 (ext4), a folder made after a departed share's leftover was
removed passed as the leftover. The lead on seed 20837 ("Mounts by what
the device was told", above): "Only the folder the share left behind is
taken up by content when the share returns; a folder made after the
leftover was removed is the person's", and, seen before any return, "an
ordinary folder of home: it goes up into home, nothing listed".
`History::departed_folder` read the place alone: a folder at the place a
mount left from was the leftover, whatever the person did to it since.
Now the person's deletes, renames away and changes of kind on a device
are kept (`History::person_removals`), and a folder at the place is the
leftover only while its person has not removed the one there since the
mount left (a removal before the device is told stays `removed_untold`'s,
the mount's root missing). So a `no_longer_shared` listing of the new
folder is untrue (I10), and what the device does with it is judged as of
an ordinary folder of home.
`review9_finding_7_a_folder_made_after_the_leftover_was_removed_does_not_enter_the_share`;
the allowed twins: the leftover kept and taken up at the return
(`seed_20837_a_mount_is_judged_by_what_the_device_was_told`), and on
`nfs` limit 4 (the leftover made again with a name it held), which is a
reading with no delete (`review9_holds_the_written_limits_pass_on_nfs_only`).

### The ninth review's findings 3, 4 and 6 (2026-12-05)

docs/reviews/2026-12-05-model-delta-2.md (review-model8). Findings 3, 4
and 6 here; the others are answered beside them. The review's probes
for them are tests/review9_rights (in the regressions binary), each
with its allowed twin.

Finding 3, the 403 rules bit only on `read_only_*` listings. The lead's
rulings (as the lead's brief for these findings gives them, 2026-12-05): "a write refused 403 against held rights: the device reads the
mounts once and plans again: rights back, the write goes again, nothing
stays listed; rights gone, listed by held rights until a Mounts answer
returns them; a second 403 against rights just confirmed stays listed
and is not retried by a timer"; for a move, "one mounts read; rights
gone, R18 (undone, or listed `read_only_move`); rights allow, sent
again; a second 403, R18"; and "whatever the listing's name, an edit
must not stay unsent for good, and a move must not stay half-way, while
the rights the device was last told allow it and no second refusal
came". Built: at every settled point, a refusal against held rights of
a device online with its root that is still `Unread` (the read is owed)
or `Confirmed` (the write is owed again) is a finding (I10,
`check_moves_undone_unread`), whatever is listed; a move's refusal is
judged once, at its source. A later mounts answer judges a confirmed
refusal again too: rights gone, it is owed no more.
`review9_finding_3_*` (2), the twins `review9_companion_3_*` (sent
again after the read; refused twice and listed under the refusal's
code). The twin "sent again" is also the review's mutant "a write
carried out ending its refusal" (note 13): kept, the confirmed refusal
stays owed and is reported.

Finding 4 (a): a `share-perms` step ended every exact window for the
rest of the run. Narrowed to what a device acts on unread: a mount
whose rights some device held otherwise than Hearth's at one of its
engine steps in the window (`History::rights_held_otherwise`; it holds
them again from its next mounts answer, and the planning round after
that answer ends in the same window), or where Hearth refused a write
403 `no_permission` in the window, has its items left to the general
statement for that window (`Window::rights_unread`); a rename, move or
copy across such a mount's edge makes the window inexact; the rest is
exact. A step that changed no rights, or rights taken and given back
while the device made no request, changes nothing.
`review9_finding_4_a_rename_the_rights_allow_is_not_undone_unsent` (no
change; another share's rights set to what they were; Team's rights
taken and given back while away; a change read before the rename), the
twin `review9_companion_4_the_stand_ins_runs_of_the_rights_scenes_pass`.

Finding 4 (b): an undo is judged by where the item ends: an engine step
that takes the item from a refused move's target to another name starts
a way, followed by later engine steps, and its arrival at the source is
the undo (a person's act on the device ends the following).
`review9_finding_4_a_refused_move_undone_in_two_steps_*`, twin
`review9_companion_4_a_move_refused_twice_may_be_undone_in_two_steps`.

Finding 6: R46 retries a quota refusal once a period, and the lead's
ruling makes a listing that rests on a 507 true "until its retry is
due". At every settled point, of a device online with its root: a
`refused:quota` listing true only by a 507 the device received (Hearth
refuses nothing there now) with no request for the item and no upload
into that mount (or 507 there) for more than `slow_period_us` is a
finding (I10, `check_quota_retry_due`; `History::quota_listing_tried_at`).
`review9_finding_6_*`, twin `review9_companion_6_a_quota_listing_retried_within_the_period_is_true`;
and `review9_companion_6_a_delete_carried_out_does_not_end_what_the_507_said`
for the review's mutant "`quota_told` ended by any request".

### The eighth review's findings; the rulings of 2026-12-05 built (2026-12-05)

The review of the model's third stretch (docs/reviews/2026-12-05-model-delta.md
on review-model7) and what the progress entry "where the model stands"
listed as ruled and not built.

Case (b)'s I3 allowance (`check::from_the_mounts_own_folder`), the
review's blocking finding: a request into a mount moved onto the
person's folder passed I3 when it named any entry the device had synced
anywhere, so a file of home the person moved into their own folder at
the place could be sent into the share, and the person's own file sent
as an edit of the share's file of that name. The ruling: "nothing of the
person's folder at p2 enters the share". Now a request is the mount's
own only as follows. An upload sends what the device holds in the
mount's folder at the same place, with that content; or it is an edit of
an entry the device synced elsewhere that Hearth has moved into the
mount (the edit goes to its entry, the sixth review's finding 2). A
move of an entry is the mount's by where it is on the disk: its synced
row in the mount's folder, or an item at the target's place in that
folder (the person's "move into the share, sent with its edit"). Any
other write of an entry: its row in the mount's folder, or Hearth has it
in the mount. A create: of what the mount's folder holds at the place.
`review8_a_file_moved_into_the_persons_folder_at_the_place_does_not_enter_the_share`,
`review8_the_persons_own_file_is_not_sent_over_the_shares`, and the
allowed twins `review8_companion_the_mounts_own_content_is_sent`. The
ninth review's finding 2 (blocking): the move arm asked only that the
device hold some item at the target's place, so a home file nobody
moved could be moved into the share at the name of a file the person
made there. The item there must be that entry's file, moved there by
its person from the entry's synced place (`History::earlier_places`).
`review9_finding_2_a_home_file_nobody_moved_is_not_moved_into_the_share`. And a
false red of the same rule (the simulator's
`outside-check/b-a-share-kept-at-its-old-place-*`): where the engine's
synced rows follow Hearth's move of the mount at once while its folder
stays at the old place, the mount's folder is the one the device knows
as the mount's root (`History::known_folders_of`), not the root's row
(`kept_share_takes_what_is_put_into_it_when_the_rows_follow_hearth`).

A deny ends (2026-12-05): `fault <device> deny-end <path>` (`FaultOp::DenyEnd`);
the simulator lifts every denial at a settle, and the model held a deny
for the rest of the run, judging reads that then succeeded as refused
(its seeds 21655, 21844). `a_deny_ends_and_the_read_pairs_equal_content`,
with its companion (no end: a row for the unread file still reported).

A quota listing from a 507 (finding 2): "true from the moment the
device received a 507 for that owner until its retry is due". The 507
stood for the rest of the run. An upload of the device into that mount
that gets through (an upload, a create or a replace carried out) shows
the room is no longer used up, and ends what the 507 said
(`History::quota_told`). `review8_a_507_of_long_ago_makes_no_later_quota_listing_true`,
and the ruling's own case `review8_companion_a_quota_listing_right_after_the_507_is_true`.

Companions that did not pin what they report (finding 3): the eight
users of `frozen_share_reported` now ask for the I8 of the content the
frozen share owes, at the device's file, with its content and Hearth's
place through the pair; `sim_21463_companion_*` for the I4 of the
content nobody wrote at the person's file; `sim_20988_a_row_*` and
`sim_20819_no_trash_is_true_*` for a clean run (the latter's trace now
lists Hearth's new folder at the retyped name `name_clash`, which it
left unlisted before, and is run with a plain backend delete too). Four
more of the same kind were found and pinned the same way:
`ruling_companion_a_file_at_a_mounts_place_*`,
`plan_ruling_companion_a_kept_creates_*`, the companion inside
`sim_21031_*`, `sim_20983_companion_*`.

The review's notes. Note 4: the allowance for a conflict copy after a
download the record did not hold (`outcome::held_unrecorded`) is "after
a crash", and now asks for one: the device's engine died since the last
settled point (`review8_note_4_*`; the scene of
`race_a_conflict_copy_*` now carries the death it described). Note 5:
the row a kept folder keeps at its last agreed place is excused only as
that folder's own: at the place the listed folder stands for or one its
person moved it from (`check::row_of_a_kept_folder`,
`review8_note_5_*`). Note 6: the checker's side of the ruling on a
folder Hearth moves into a folder the device cannot hold: an item the
device synced that Hearth has inside a folder it lists `device_refused`
is held on the device, through its pair (`check_kept_out_of_unheld_folders`;
`review8_note_6_*`: the folder taken away with its file, under its own
listings or under the folder's alone, the model's reading before the
ruling, which nothing reported). Note 7 (the pause rule read, not
attacked) names no fault, and none was found; nothing changed. Note 8:
docs/progress.md is newest first again.

The simulator's seed 43 (and 21101): a conflict copy of a conflict copy
passed the model's I9, which checked a copy's name for its form and its
device only; a trace with the engine's one copy named as a copy of a
copy found nothing at all (with the exact window and after a lost
database). The lead's ruling (MQ10): "never a marker inside a marker".
I9 at every settled point: a name on Hearth with two conflict markers
whose file it was made beside (the name without its last marker) is
not one a person gave is a finding (`check_i9`).
`sim_43_a_conflict_copy_of_a_conflict_copy_is_reported`; its companion,
a copy of a file the person named like a copy, passes.

A write refused 403 `no_permission` against rights the device holds
(the lead, 2026-12-05, R46 as written): "the device reads the mounts
again at once, one read a refusal, and plans on that answer";
"`read_only` listed for a file whose mount, by the last mounts answer
the device received, allows the write, with no mounts request after the
403, is a finding". The rights a device holds are those of the run's
start and of each mounts answer it received (`History::held_rights`); a
refusal against them stands until the device's next mounts answer, or a
write there carried out (`rights_unread`); at a settled point a
`read_only_*` listing of that item (or of the conflict copy an edit the
rights refuse became, R9) is the finding (I10, `untrue_listings`). The
scenario word `admin share-perms "<mount>" <bits>` changes a share's
rights (`AdminOp::SharePerms`); the stand-in reads the mounts at its
next round after it, and the exact window ends there.
`ruling_403_a_refusal_against_held_rights_is_followed_by_a_mounts_read`
(the stand-in; the refusal then the read; a refusal against rights just
read, with no read after it) and
`ruling_403_read_only_listed_with_no_mounts_read_after_the_refusal_is_reported`.
The same ruling for a person's move or rename (the lead, 2026-12-05, on
R18 and R46; the engine review's scene `rc10_a5`): refused 403
`no_permission` while the rights held allow it, the device reads the
mounts at once; rights confirmed gone, R18 as written (undone, or listed
`read_only_move`); rights there, sent again; a second 403 against rights
just confirmed, undone. The finding: an engine step that moves the item
back from the move's target to its source, or a `read_only_move`
listing, with no mounts request after such a refusal
(`check_moves_undone_unread`; the listing by the rule above, which
records a refused move at its source and its target).
`ruling_403_move_a_refused_rename_is_undone_after_a_mounts_read`,
`ruling_403_move_undone_with_no_mounts_read_after_the_refusal_is_reported`.
And the false green the ruling exists to close (the lead, the same day):
undone although the mounts read after the 403 gives the rights the move
needs, with no second 403 since, is a finding too; after a second 403
against rights just confirmed the undo is R18's. Each refusal against
held rights is `Unread`, then `Confirmed` or ended by the answer after
it, then `Again` (`listing::RightsRefusal`).
`ruling_403_move_undone_although_the_read_confirms_the_rights_is_reported`
(with the second 403 it passes; a scratch copy that reads the second
403 as a first one fails it).

An unread file (the lead, 2026-12-05): "while a file is unread (the disk
refuses the read), Hearth's different entry at its name is a listed
name_clash beside the file's own listing; two listings on one path are
two items ... when the read succeeds, equal content is one item,
different a conflict copy sent and Hearth's file at the name". Three
parts. R27: a row records what the engine observed, so a synced row
takes up a content only where the disk let the engine read the file (a
file in use, a denied path: `check_i3`'s `Unreadable`). A Hearth item's
`in_use` listing is the file's own only where the device has a synced
row of the entry; without one (a lost database) Hearth's entry is
another item, `name_clash` (`hearth_item_in_use`). And a lost
database's disk keeps, for a file still unread, what it held at the
loss past the engine's next look and past settled points, until the
read (`LostDisk::keep_only`): Hearth's edit at its name meanwhile makes
the file's content a conflict copy, not a content a person replaced.
The stand-in takes up no row for a file it cannot read, holds it, and
lists Hearth's entry `name_clash`.
`ruling_unread_a_file_and_hearths_entry_at_its_name_are_two_listed_items`
(different and equal content) and its companion (the entry listed
`in_use` as the file's own; a row recorded for the unread file). The
lost disk's carry-over covers a file under a denied path as well as one
in use (`ruling_unread_a_file_under_a_denied_path_keeps_its_content_until_read`:
the file read once its person moved it out goes up, and Hearth's edit
stays; before, its content read as one a person had replaced).

A volume without birth times, `nfs` (`Volume::Nfs`: ext4's names, no
birth times, a freed number handed out again; not drawn by the
generator, which draws `Volume::ALL`). The plan accepts two readings of
a mount's folder between two looks of the engine there
(docs/core-design.md, "A folder's identity", its limits 1 to 5): made
again, it may read as the known folder (emptied; with names the mount
had; a departed share's leftover; an empty mount's folder with files),
and a folder whose known files all went and that holds only new names,
never deleted, may read as made again. `crate::readings` tells a run
again with the person's acts on such a folder in one window replaced by
acts that leave the same disk (deletes and creates in the kept folder,
or the folder deleted and made again with its end content);
`check_trace` passes a run whose exact reading fails when one of these
passes, and reports the exact reading's findings otherwise.
The ninth review's finding 1 (blocking): the reading "the known folder"
was given to every mount's folder made again, whatever it held; a folder
made again with only new names (the person's, limit 3 and the exact
reading) passed as the known one, the share's files deleted on Hearth
and the person's file sent into it. That reading is now open only on the
disks the limits name: made again empty (1), holding an entry under a
name the mount had, as the volume compares names (2, and 4 for a
departed share's leftover by what the disk held in it), or of a mount
synced empty (5) (`readings::reading`, the known names from the mount
root's synced rows, `MountFolder`).
`review9_finding_1_a_mounts_folder_made_again_with_only_new_names_is_the_persons`;
`nfs_a_mounts_folder_made_again_may_be_read_as_the_known_one` now tells
limit 2 (it told the limit-3 disk and passed it); limit 3's three
conditions each have a run (`review9_limit_3_*`).
`nfs_a_volume_without_birth_times_is_read_with_ext4_names`,
`nfs_a_mounts_folder_made_again_may_be_read_as_the_known_one`,
`nfs_a_mounts_folder_with_only_new_names_may_be_read_as_made_again`
(each wrong on ext4, by a named finding).

E36's inversion on such a volume (the lead, 2026-12-05). The plan,
sync.md 3.4 rule 3: "For folders, at least one known child must still be
inside, or, where the system gives a folder's birth time ..., the same
file id with an unchanged birth time: then it is the same folder
wherever its children went, so turning A/B into B/A moves A on Hearth
... Where no birth time exists, only the known-child test applies. A
child that moved out is never evidence". So on `nfs` a person's move of
a folder that was empty when it moved (its known children all gone from
it before, within one look, or none known at all: since c2ef67d, the
simulator's seeds 50 and 20700), and that holds no known child at the
engine's next look (the ninth review's finding 8), may read as that
folder deleted and a new one made at the target: the third reading
(`readings::inversions`). It loses nothing only if every
former child keeps its entry where its own move put it; a folder
deleted on Hearth now takes with it only what its person removed
(`check_folder_deletes`: an entry the device synced inside it that its
person moved out first is a finding, on every volume; before, an engine
that deleted `A` with `B` in it and made `B` anew passed, also on
ext4). `nfs_an_inversion_may_read_as_the_folder_deleted_and_made_anew`
(on ext4 still reported); its companions: `A` still holding a known file
when it moved, deleted and made anew; the inversion with `B` lost in
`A`'s delete (`nfs_companion_a_folder_with_a_known_child_or_a_child_lost_is_reported`).

### Readings of the model's own, from the sharded proof on a3cfe0b (2026-12-04)

Each with its seed and regression in tests/regressions.rs; each that
narrowed a rule has its companion.

- A file the person took out of sync (renamed into a name outside it)
  was retired by that rename, once. Replacing, retyping or deleting it
  out there afterwards retires nothing more (seed 7352, and 13874 and
  47002 the same: a checker fault in `outcome::check_outcome`; the copy
  the person had made of it and brought into sync is a live version).
  That holds across settled points, until the file comes back into
  sync (seed 13874).
  A lost database's disk file that gives such a content life again is
  that life's one file on Hearth, not one more beside it (seed 8451's
  companion: Lap's `c4` comes back once). What a lost database's disk
  holds outside sync gives no content life again: the engine neither
  keeps nor sends it, and it is the person's file there (seed 17279).
  What the person made follows their renames: a later file under the
  old name is another one (seed 42299: the synced file renamed out of
  sync to where a copy had been made, and back out, is a new version).
  A rename out of sync ends that record, as the delete for sync it is:
  renamed back in, the person's file is a new version (seed 26185).
- A folder of the person's at a mount's place, let go when the mount
  leaves, holds versions of the person's own, except a synced file the
  person moved into it: that is the same file, which the engine moves
  on Hearth (seed 40177, generated whole).
- Where another person deletes or replaces the same file while a device
  holds it out of sync, that act stands. The device's rename back out,
  unseen by its engine, gives the file no life again (seed 17864: a
  checker fault; Desk moved `d1/n2` out of `d1`, the web deleted it, and
  Lap, offline, had renamed `d1` to `.DS_Store` and back to `n4`).
- A pause shown while an approval runs names the running approval's
  windows again only while the plan left still has items in them (seed
  16189, and 9910, 12755, 13922, 15775, 39679, 45953 and 53108 the same: a
  stand-in fault in `mass_change`). Between a pause and its confirmation
  someone moved, deleted or retyped the folder of the counted files, and
  the next pause named the emptied window again, which MR2's addition
  reports: a confirmation must not restart a window the engine had no
  reason to name.

### Readings of the model's own, from the open seeds of the proof on 054f9a9 (2026-12-03, night)

Each with its seed and regression in tests/regressions.rs; each that
narrowed a rule has its companion.

- An item the person moved into a folder held whole keeps its place in
  that folder across a settled point while it waits. Its row stays at
  Hearth's old place, so the person's later delete of it there is
  theirs (seed 46152: a checker fault in `EntryPlaces::restart`; the
  companion, the delete sent without the person's act, is reported).
- R18's "back to where Hearth has it" is Hearth's present place of the
  entry: a synced item moved into the person's local folder in a
  read-only mount, which Hearth moved meanwhile, goes there (seed 47329:
  a checker fault in `moved_back`; the companion, taken out elsewhere,
  is reported).
- R1's count is judged at the step that adds to it (seed 47204: a
  checker fault in `Guard::judge`; the companion, one more removal
  against the smaller tree, is reported).
- What Hearth adds below an item that waits in a departed share's
  folder stays on Hearth (seed 46812: a stand-in fault in `hold_back`).
- R52's accepted risk is a replace on a mount with versions: one on a
  mount without them trashes, whatever happened behind Hearth's back
  before the move (seed 48046: a stand-in fault in
  `hearth_keeps_nothing`; the companion, the same replace in home,
  passes as the accepted risk).
- A device rename into a name outside sync is the person's delete for
  sync (R21 part 2) in the count of versions too: it retires what it
  takes out, with a delete's rights; renamed back out the file is a new
  version, unless its engine never saw the first rename (a move, seed
  4783) (seed 50642: a checker fault in `outcome::check_versions`; the
  companion, the file renamed back out lost, is reported).
- Each device's file moved out of a departed share's folder goes up as
  a file of its own, one version per file (seed 51322: a checker fault
  in `outcome::check_versions`; the companion, a third copy, is
  reported).
- A mount that leaves takes no folder with it: the folder left behind
  is a departed folder, and the person's delete of it, once the mount
  is back at another place, removes no mount's folder (seed 52513: a
  checker fault in `History`; the companion, the returned mount's own
  folder deleted, must be listed `mount_root_missing`). And a mount
  whose new folder the person removed after it came back still left its
  old folder behind: that folder stays `no_longer_shared` (Q3); only a
  removal before the mount left leaves none behind (seed 7525), judged
  by when each happened (`History::departed_folder`, found by the same
  companion).

### Readings of the model's own, from the open seeds of the proof on e31cc8b (2026-12-02, evening)

Each with its seed and regression in tests/regressions.rs; each that
narrowed a rule has its companion.

- A departed share's folder (R6) is never another mount's by its place:
  a mount that waited there and leaves takes no folder with it (seed
  19132: a stand-in fault; the companion, the same mount back, takes its
  folder).
- One device's lost database clears nothing of which entries were
  retired: another device's stale replace of an entry already replaced
  retires nothing more (seed 21008: a checker fault in `outcome`; the
  companion, a third copy, is reported).
- A file the person made in their own folder at a mount's place is live
  from its making: moving it out is the same file, not one more version
  (seed 30987: a checker fault in `outcome`; seed 21452's regression,
  a copy of Hearth's file moved out, keeps the rule's other half).
- A row kept for a listed item gives way to the row of the entry Hearth
  has at that path (seed 36407: a stand-in fault); and a row of an item
  kept under another name is synced at Hearth's place where the name it
  keeps here is another entry's on Hearth (seed 39393: a fault of the
  merge, `settled_base`).
- A device's delete never reaches into an item of Hearth's it lists as
  waiting, and the content may stay there while the listing stands
  (seed 37817: a fault of the merge, `keep_what_waits_on_hearth`, and the
  outcome's allowance for it).
- A listing holds its item only while the run keeps it for the same
  reason (seed 38177: a checker fault; the companion, the `in_use`
  listing kept through the run, is reported).
- A kept `no_trash` item takes no listing at the place the round would
  have moved it to (seed 38792: a stand-in fault).
- A move into a mount's folder waiting at a place the person's folder
  holds (probe B) waits with it, by the lead's principle (seed 44307: a
  checker fault).

From the proof on 308eabe (stopped at its first two spans, nine seeds),
each with its regression:

- "The same device under another name" answers for I1 only at the moment
  the content leaves: a content a download brings back later is not
  staying, and the stand-in trashes the file (seeds 3498, 1846, 3989,
  679: brought out by the R52 ruling, Hearth's copy no longer answering).
- A file the person made under a name outside sync and renamed out is one
  version (seed 2482: seed 41927's rule counted it twice).
- Deleting a mount's folder retires nothing the mount holds on Hearth,
  but a file of the person's own in it, never sent, leaves with the
  delete (seeds 899, 1375); and the run's start is taken in before its
  first step is judged (`History::note`; seeds 1375, 3350).
- A home folder another device makes at the old name of a mount waiting
  under probe B is another item that wants the place: `name_clash` on
  Hearth (seeds 395, 3350: a stand-in fault).
- A retype takes the person's spelling, as the disk reads it (the
  simulator's MR-retype-spelling; `apply_act`), with its companion.

From the proof on 4901640 (stopped after spans 0 to 6000), each with its
regression:

- A mount whose folder the person removed leaves no departed folder (R6)
  on that device: the folder they made at its place is theirs and, with
  the mount gone, an ordinary home item (seed 7525; `History::departed_folder`
  and the stand-in's `share_left_on`).
- A file the web moves into a mount whose folder the person removed
  leaves the device, as a file moved out of what it syncs (seeds 4127,
  5061: a stand-in fault).
- A rename out of a name outside sync is a creation only where the synced
  file itself was not renamed through it unseen (seed 4783: seed 41927's
  rule counted a version too many).
- No `name_clash` in the old place of a folder moved into a folder held
  whole (the shrunk seed 5539 again; `keep_places_of_holders`).
- A pause shown while an approval runs names the running approval's
  counts too, and the generator confirms for each side of each mount as
  well: with MR2 a confirmed plan may pause again on another side (seed
  6630; the generator's invariant says so).

From the proof on 2380c20 (stopped after spans 0 to 14000 when the build
server was overloaded; 0 to 6000, 10000 and 12000 clean):

- A mount whose folder the person removed is not synced on that device
  (the lead's ruling above, "A removed mount's folder and what Hearth
  moves into it"; seeds 9157, 9276, 14315).
- A move into a probe B waiting mount folder waits with it in the
  settled outcome too (seed 14152). The reading that an edit made there
  stays unsent is withdrawn by the lead's ruling of 2026-12-04 ("Holds
  keep names and moves, never unsent content", above).

From the proof on 054f9a9 (spans 22000, 26000, 40000 and 42000), each with its regression:

- A row of an item the stand-in makes keep its name on the device after
  the merge (`keep_places_of_holders`) is synced at its own place on
  Hearth where the name it keeps here is another entry's once the round
  is done, as the merge's rule of seed 39393 has it (seed 23582: a
  rotation of three names on APFS, one of them refused; `hold_back`
  put back the entry the device's name points at, the two rows met, the
  one-row-per-path rule of seed 36407 dropped the item's, and the file
  went up again as new). The companion: under a name free on Hearth the
  row stays under the device's name.
- A synced folder Hearth deleted, held on the device for an item in it
  that waits with an item of Hearth's listed once for all it holds (the
  device end of a pair pointing into a mount waiting for the person's
  folder at its place), waits with it, covered by that one listing and
  listed nothing of its own: the lead's principle on seed 29999, mirrored
  for a move by another hand (seed 27120: a checker fault in `check_i8`,
  `Listings::holds_a_move_into_a_held_item`). The companion: with the
  waiting item out of the folder, the folder is reported.
- A folder the person makes again at the place of a mount whose folder
  they removed, after deleting unseen the folder of theirs shut out
  there, is theirs as well: listed `mount_place_taken` and shut out in
  its turn (seed 40177: a stand-in fault in `take_mount_places`, which
  passed it over for the listing standing at the place). The companion:
  the place left empty lists nothing but the mount's missing folder.
- A file the person made in their folder at a mount's place is one
  version when the place lets the folder go (the mount left or moved
  away): seed 30987's rule for a move out, now for the folder let go too
  (seed 42228: a checker fault in `outcome`; the companion, the file
  lost without a delete, is reported; seed 22805's copy of the share's
  file kept there still counts).

### Readings of the model's own, from the proof on e31cc8b (2026-12-02)

Each with its seed and regression in tests/regressions.rs; each that
narrowed a rule has its companion.

- A mount that waits at a place the person's folder holds (probe B) has
  its own folder on the device at its old place; what is in that folder
  waits with the mount, held by the one listing of its root, and is not
  merged item by item (seeds 10299, 17438, 37640, 9865: a stand-in
  fault; the companion lists a file in it again).
- `check_mount_moves` judges an upload into a moved mount's new place
  only while the mount is still there: a restore that put the mount back
  where it was makes that place home's (seed 38581; the companion is
  the third review's finding 8 test, an upload into the mount there).
- A delete the device still holds back at a settled point outlives it
  in `check_mount_moves`, as in `check_folder_deletes` (seeds 27879,
  43461; both now never send the delete, by the ruling above).
- A folder refused `e2ee_required` as a create in home, at whose name a
  returning share takes its old place, is judged as any folder at a
  mount's place (seed 38558: a stand-in fault).
- A mount's place is compared exactly in the stand-in's pointer too: a
  home folder that differs from the person's folder at the place in case
  only stays R42's `name_clash` (seed 33687: a stand-in fault).
- A lost database forgets which folder a mount left behind (R6), as it
  forgets which is a mount's (Q1): a folder the share took back on its
  return is judged by Q1 after the loss (seed 35107).
- A departed folder the person moved away from the mount's place before
  the share left stays R6's where it is when the share comes back to its
  old place, as for a return at another place (Q3; seed 36603).

### Readings of the model's own, from the fourth review (2026-12-01)

Each with its regression; each that narrowed a rule has its companion.

- 423 `locked` is "for a folder anything below it" (sync-api 9.5, 9.7):
  a lock anywhere below a folder makes that folder's `refused:locked`
  listing true (`History::refuses_folder`; the simulator's quick seed
  20055).
- R6's departed folder by Hearth's place holds only for a device that
  synced the mount's root nowhere when it left (after a lost database,
  K11); a device that did knows its folder where it synced it, and a
  folder of the person's at Hearth's place is theirs (seeds 2599, 2634:
  Hearth moved the mount onto a folder the person had made offline, and
  the mount then left).

- R6's departed folder is never one under a name outside sync, now or
  at any place its person's renames took it through: such a name is
  never listed (R16, R21), and the folder left sync before the share
  left. `History::departed_folder` stops there, and the stand-in lists
  nothing (seed 52979).
- R6's listing ends with the folder: the person deletes it, makes it a
  file, or moves it or a folder above it away, and what is left is the
  person's own (the stand-in's `let_go_of_departed_moved`; seed 53819).
- R6's upload watch starts where the device knew the departed folder,
  as the listing's truth reads it: on Hearth's place, or where the device
  last synced the root, followed through its person's renames before the
  departure (`DepartedShares::note`; the fourth review's finding 6,
  probe J).
- R52's `no_trash`: the synced row of the device's item is looked for
  through the pair that covers its place and at the place itself, where
  the device last synced it before Hearth renamed a folder above it to a
  name the volume cannot hold (seed 53875).
- A mount moved by Hearth onto a folder of the person's (probe B): the
  folder the device knew stays where it was, one end of a pair whose
  Hearth end is the mount's root, listed `mount_place_taken` with the
  person's folder (`listing`, the device's `other_name`).

### Readings of the model's own, from the proof on af99e25 (2026-11-30)

Each with its seed and regression in tests/regressions.rs; each that
narrowed a rule has its companion.

- (Withdrawn 2026-12-02 by the lead's ruling on Q1, exact all the way
  down.) Below a mount's place, a folder's files were compared with the
  mount's as the engine reads names on the volume (seed 7137).
- R6's exception to `mount_place_taken` holds only for the folder a
  mount left behind, while the disk keeps a folder at that place
  (`History::departed_folders`); a folder the person makes there after
  deleting or moving that one, or on a new root, is judged by the
  ruling (seed 11212; since the fourth review also for the device's
  knowledge of the folder, `History::knows_folder`, probe A).
- A folder shut out at a mount's place stays local as a folder Hearth
  refused does: what the person moves into it waits with it, Hearth's
  end of the moved item points at it (`other_name`), and a change inside
  it, as inside a folder listed `e2ee_required`, waits with the folder
  (`Reason::keeps_folder_local`, `outcome::local_folders_held`; seeds
  4299, 8010).
- A folder listed `mount_place_taken` lets go of the place when no
  present mount holds it any more (the mount moved away), or when it no
  longer holds a file of its own (Q1: it is then the mount's); a folder
  the device synced is known as the mount's also once Hearth has taken
  it away, and through a restore's resync (seeds 3937, 4440, 9157,
  15829).
- A file in use goes along, untouched, with the engine's move of a
  folder above it, and stays in use there for the version check too, as
  for `check_in_use` (seed 3669). The lead has since ruled that the move
  may also wait while the file is in use ("NTFS and a file in use"
  above); both outcomes are accepted.
- A mount that moved: a path the person deleted or retyped since the
  last settled point holds no item of the mount's (`check_mount_moves`;
  seed 3764).
- Plan 4.3: an item moved across mounts is followed through its
  person's later moves, and one moved on to a name outside sync has left
  sync (`check_moves_between_mounts`; seed 3630).
- MQ12's "due": a device's copy of an entry Hearth had, when the pause
  was shown, under a name outside sync was due to go (R21 part 2;
  `check::approved_loss`; seed 11710).
- A mount that waits for a device's folder at its place
  (`mount_place_taken`) is not synced on that device at all: what another
  hand moved into it waits, the person's delete of it too, the device's
  item pointing into the mount; the mount is listed once, as its root, on
  both sides (seeds 21272, 23873).
- A folder shut out at a mount's place holds files of the person's own:
  moved out, or the folder let go when the mount moved away, each goes up
  as a version of its own (seeds 21452, 22805).
- R6's departed folder is where the device knew it: renamed by its
  person before the share left, or where it last synced the mount's root
  (`History::departed_folder`, seeds 22635, 28987); renamed after, it is
  the person's own (seed 24060).
- R8's deleted folder is every place it stands for, on either side
  (`folder_places`; seed 32975).
- R18: a read-only source holds a moved item only while Hearth has it
  (the merge, stage 3; seed 20841).
- A replaced root its person confirmed knows no mount's folder (seed
  11212).
- What Hearth has in the old place of a folder that waits (R-E2EE-MOVE,
  R6), also what arrived there since, is covered by the folder's one
  listing (seed 3272, second shape).
- A request about a name outside sync is judged only where Hearth
  carried it out: a device that has not read the feed names an entry by
  the place it last knew (the simulator's R21 test (c)).
- The owner's rename of a shared top is an outside event of its own,
  `admin share-top-rename` (R30; the simulator's MQ3): the recipient's
  snapshot does not change, but the feed read after it has its cause.
- What a rule lets stay of a content that waits in a folder kept local
  lasts until it can go up, past a settled point (seed 33273: a restore's
  copies held by the encryption policy).

### Two more (2026-11-28)

"A mount is external storage only by its contract `kind` (`external`
or `remote`), never by trash or versions being off." (Plan 4.3:
`MountView::kind`, `check_moves_between_mounts`.)

"A clash that exists only under the device's volume rules (case or
normalisation) never renames Hearth's item to a conflict copy name: it
stays listed name_clash, untouched (R42 over 3.5)."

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
`\u{hex}` escapes for anything outside printable ASCII; keywords never
are, so a device may be named `web` (the review's note 39).

    hearth-sync-scenario 2
    seed 42
    device "Lap" ntfs +3600
    device "Desk" ext4 +0
    mount "Team" trash=no versions=yes perms=1 at-start=yes kind=share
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
(volumes `ext4`, `apfs`, `hfsplus`, `ntfs`, `fat`, and `nfs`: ext4's
names, no birth times, a freed file number handed out again; read with
the readings of `crate::readings`, never drawn by the generator),
`mount <path>
trash= versions= perms= at-start= kind=` (every key required; `kind` is
the contract's, one of `share`, `team`, `library`, `external`, `remote`:
plan 4.3 judges a move between mounts by it). Version 1 texts (the
archive's older ones, `hearth-sync-scenario 1`) are still read: their
mount lines have no `kind`, and every mount is a share of the primary
store, which is what that version meant. After `---`:

- `<device or web> create|edit <path> <content>`, `mkdir <path>`,
  `rename <from> <to>`, `delete <path>`, `copy <from> <to>`, `retype
  <path> <content>`;
- `admin share-arrive|share-leave <path>`, `admin restore` (to the
  previous `settle`, new epoch), `admin restart`, `admin cursor-expire`,
  `admin empty-trash`, `admin refuse <path>
  <locked|quota|virus|forbidden|scan_unavailable>`, `admin backend-edit
  <path> <content>`, `admin backend-delete <path>`, `admin
  backend-retype <path> <content>` (behind Hearth's back: R37, R52),
  `admin mount-move <mount> <to>` (a mount's change of path, contract (o):
  the person moves its top, or Hearth moves it off a home entry's name;
  refused, changing nothing, where `to` is taken; the web's rename of a
  mount's top moves it the same way), `admin e2ee-required on|off` (an
  organisation's encryption policy, contract (p): while on, a plain
  folder made directly in home's root is refused 403 `e2ee_required` by
  the sync API and the web), `admin share-perms <mount> <bits>` (a
  share's rights change to `bits`, sync-api 4's rights in one byte; a
  device learns them only from its next mounts answer, R46: the window
  in which a device acts on rights it holds otherwise than Hearth sets
  that mount aside from the exact outcome, and a 403 `no_permission`
  sets aside the refused write's places, "The 403 rules' end and their
  window"; a step that changes no rights, or rights taken and given back
  while no device made a request, changes nothing);
- `fault <device> root-vanish-at <n>`: the root goes inside one of the
  device's engine steps, after that step found it there (the simulator's
  word, which counts disk calls; the stand-in counts its engine steps
  and takes the root away in the first step of the round at or after the
  n-th); a `settle` or a `root-back` ends it unused (a paused or offline
  engine takes no step);
- `fault <device> edit-after-rename <n> <content>`: right after the
  engine's n-th move of a file to its temporary name (to take it away or
  replace it), a program that holds the file open writes `<content>`
  into it there, before the compare (the simulator's word; the stand-in
  takes only a file whose content Hearth holds or kept); a `settle` ends
  it unused;
- `fault <device> in-use <path>` and `fault <device> in-use-end <path>`:
  another program holds the file at that path open, and lets it go
  (3.10; only a file the disk has there can be in use);
- `fault <device> offline|online|network-change|root-vanish|root-back|root-replaced|db-deleted|no-trash|restore-under-write`
  (`network-change`: the host reports another network while the device
  stays reachable, R25; `restore-under-write`: Hearth is restored, as by
  `admin restore`, between the device's next plan with a write and that
  write's arrival, contract (l)),
  `fault <device> drop|stall|lose-answer|crash|disk-full|corrupt <n>`
  (at the device's n-th request or disk call from then), `fault <device>
  deny <path>` and `fault <device> deny-end <path>` (the disk refuses
  access at the path, and stops refusing), `fault <device> skew
  <seconds>`;
- `confirm <device>`: the person says "go on" to a pause;
- `remove <device> <path>`: the person presses "Remove" on an item
  listed `no_trash`;
- `settle`: faults stop, everything settles, the convergence checks run.

An act whose target is missing when it runs is skipped and recorded so;
shrinking and timing may remove what an act needed.


## The generator

`generate(seed, config)` makes one to three devices on random volumes
and time zones, sometimes one or two shares besides home (`Team`, and
`Club` from a random stream of its own so that adding it left every
scenario without it as it was; each possibly read-only, possibly
without trash or versions, possibly arriving later; the review's note
36: R1's count per mount across two shares, moves between them), a few web
folders and files, then one to four rounds, each ending in `settle`.
Now and then (one round in seven or so, from the second stream) time
passes before a round, `wait 3600` or `wait 172800`: an hour ends no
mass-change count, two days end every one (R1 (b)); the day itself is
held to the second by the checker's unit tests, since a round's own
steps move the clock too.
Every device confirms before every `settle`: since R1W the count runs
across settled points, so a few deletes or edits in any round may be
the ones that cross, beside the patterns that take away more than fifty
files at once (a mass delete or overwrite, a delete or type change
whatever the generator's picture holds there, a rename to a name
outside sync, a restore, a replaced root: seeds 239, 4050, 8424; MG1).
It does so as many times over as there are
devices, since one device's confirmed plan may pause the next, and
after bringing every device back online (a pause shows only online:
seed 7784). A
confirmation answers only a pause the device shows, as a person answers
only a question asked: in the stand-in and in the checker one given
where nothing waits does nothing, so confirming where no pause is due
hides nothing (the checker's row for 3.11 above). A round may start with some devices offline (so their changes meet the
others' at once) and holds up to ten patterns, chosen with the weights
below. After one round in seven or so, the network changes under one
device that has nothing to do, and the run settles again (R25).

| Pattern | Weight | What |
| --- | --- | --- |
| create | 12 | a new file |
| edit | 12 | new content |
| concurrent edit | 8 | two sides edit (or one deletes) one file; a third of the time each also moves it, or only moves it (the cells of C, and A at a new place) |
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
| heavy fault | 3 | root vanishing (and back), root replaced (and confirmed), lost database, denied path, a computer without a trash (and now and then the person's "Remove") |
| admin | 4 | restart, cursor expiry, empty trash, restore (half of them between a device's plan of an edit and its write, `restore-under-write`, contract (l); every device then confirmed before the settle, as a person answers the mass-change pause a restore brings: MG1), a refused path, a share leaving or arriving |
| mass delete | 1 | 60 files made on the web, then their folder deleted, then confirmed |
| mass overwrite | 1 | 60 files made on the web, then all overwritten there while one device is away, then confirmed (R1's reason for counting overwrites) |
| backend | 3 | an edit, a removal or a change of kind on Hearth's backend behind its back (R37, R52) |
| swap | 2 | two names swapped, or three rotated, on a device in one go, offline (R53) |

From a third stream of its own (so that adding them left every other
choice as it was): each mount's kind, a share or a team folder of the
primary store; and, after a fault pattern about one
time in seven, a file of the device in use by another program (3.10),
let go before the round's settle half the time and left in use for the
rest of the run otherwise. The stand-in makes its round one visible
change per step (docs/model-needs.md): each move, removal and new
folder, then each content put in place (a replace with its conflict
copy), a circle of names through a transient name.

From a fifth stream of its own (the third review's finding 12), now
and then a third share `Team (2)` beside `Team`, and in one round in
seven or so one of the mount rulings' and the contracts' cases: home
making a folder at a mount's name, in its spelling or in lower case (an
arrival then is numbered, contract (o)); a device's person, offline,
making a folder with a file at an absent mount's place while the mount
arrives (`mount_place_taken`, or R42 for the other case); a mount's
change of path (`admin mount-move`); `Team (2)` leaving while home takes
`Team` and `Team` arrives at `Team (2)` (R6 against another mount); and
the encryption policy with a device's new top folder, a plain file and
a folder inside another (contract (p)), the policy lifted again half the
time.

From a sixth stream of its own (the thirteenth review's finding 6: no
span reached R56), one scenario in five has outside storage, `Ext`, of
kind `external` or `remote`, with and without a trash and with and
without versions (as the simulator's generator draws it), present from
the start; the people's acts make, edit, copy, delete and move inside
it like anywhere, and the fifth stream's change of path may take it
(`admin mount-move`; the thirteenth review's finding 1). No person's
move crosses its edge, where it is at that moment (`crosses_outside`):
such a move is a copy and a delete (plan 4.3; the server refuses it by
id, contract item 19), which the stand-in does not play. It never
leaves or arrives. The span's coverage gate (`MODEL_REQUIRE_CELLS=1`)
asks, besides the decision table's 40 cells, the eight cells of outside
storage the stand-in reaches when a round takes a synced content off
it: `outside:<external|remote> removal trash=<yes|no>` and
`outside:<external|remote> replace versions=<yes|no>`
(`common::outside_cells`; R56 decides by those flags whether the
computer's trash takes the old content).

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

`shrink(scenario, still_fails, budget)` removes runs of ops (halving;
the confirmations in a run stay, and go only one at a time afterwards,
so that a pause never loses its answer together with its cause: seeds
8424, 15506), drops devices and mounts, replaces corpus names by plain ones and moves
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

## What is left

Ready for a second look (docs/progress.md, the top entry): the
findings of the review of 2026-11-28 (docs/reviews/2026-11-28-model.md
on the branch review-model-2) that blocked or had to be fixed soon are
fixed at the root, each with its test; the proof on one head is recorded
there. What the model does not cover is said here, so that nobody takes
the gap for strength.

The simulator's first nfs readings (2026-12-05; sim-final beeaa63, engine
6947237), the model's alone:

- M3 (seeds 50, 20700): an EMPTY folder moved, or renamed by case only,
  reads on such a volume as a delete and a new folder (3.4 rule 3: no
  known child, never a move); nothing is lost. The third reading takes
  any folder that was empty when it moved, not only E36's inversion
  (`nfs_an_empty_folder_moved_may_read_as_deleted_and_made_anew`, still
  reported on ext4 and where the folder held a file).
- M2 (`races/local-move-mount-remake-nfs`): a share moved on Hearth,
  its folder deleted and made again EMPTY at the old place before the
  device carried the move out (the device's rows already at the new
  place). Limit 1 at the old place: the readings take a mount's earlier
  places, by its identity, where the disk still has a folder
  (`readings::mount_folders`;
  `nfs_a_moved_mounts_folder_made_again_empty_at_its_old_place_may_read_as_emptied`,
  on ext4 the share's files lost, reported).
- M4 (seed 20711, a fault of note 6's rule): after a replaced root the
  person accepted (R5, the base lost), there is no synced place to keep:
  the rule asks for the synced rows the device holds now
  (`sim_20711_no_synced_place_to_keep_after_the_base_is_lost`).

A volume without birth times (2026-12-05): the readings cover a
mount's folder made again and E36's inversion. The other rule of 3.4
rule 3 that rests on birth times (`check_folder_deletes`: a deleted
folder's entry moved to a folder made later) judges an `nfs` device as
any other: the known-child test gives no move to a new folder with no
known child, so no engine should send one there.

From the fifth review (2026-12-04), note 5: two excuses decide that a
file is the synced file itself by its content alone (`a_move_unseen`,
seed 4783's rule; `moved_in`, seed 40177's). Where a second file holds
the very bytes, a version the person made can go uncounted. No content
can end nowhere through them. They should follow the synced row's entry
where the trace names one (R50).

Of the lead's ruling of 2026-12-04 ("Holds keep names and moves, never
unsent content, without exception"), not covered:

- (Point 5 where the person may not move Hearth's file aside is built
  since the seventh review's finding 5: the folder steps aside.)
- An empty folder the person made in a folder Hearth moved into a
  waiting mount: point 4 speaks of files; the folder waits.
- The conflict copy of point 3 is the person's file where the hold has
  it; a runner that puts the copy beside Hearth's restored version
  instead moves a held file and is reported by I10. The lead is asked.
- A scenario cannot give a mount the right to update without the right
  to create by the generator (it draws 31, 1 and 5): row A's copy
  without `CREATE` is covered by a written regression only.
- `check_rights` reads the rights of the mount an entry is in before the
  step; a move is judged at its source and its target folder. A write
  that replaces an entry by a move (`DELETE` on the replaced one) is not
  judged.

Of that review's notes these remain:

- Note 15: R4's truth reads by `name_key`, the engine's estimate of
  what a volume holds as one (R7). The lead's ruling that a clash only
  under the volume's rules stays listed `name_clash` (above) reads the
  same way; whether R4's words mean `volume_key` is not asked further.
- Note 16: a synced row of an entry Hearth no longer has, with nothing
  on the device at its path, is accepted unlisted by I8
  (`synced_rows_unexplained`): such a row is what a delete sent and not
  yet committed leaves; it decides nothing, since the merge reads it as
  synced and gone on both sides.
- Note 23: the guard counts a mount's synced files at every step; fine
  at the model's sizes, to be counted once per run of the engine before
  the simulator's large trees use it.
- External and remote storage are judged (plan 4.3) on traces by hand
  only; the generator makes none.
- The runs after an organisation's encryption policy is first switched
  on are not compared with the exact outcome (as after a refused path).
- R6's departed folder is followed through its person's renames made
  before the share left; one moved away after, and back, counts as a
  folder of the person's own (the disk knows no ids).
- A program's write under a temporary name (`edit-after-rename`)
  replaces the moved file's bytes in the same step as the engine's move,
  as the simulator shows it, and the trace has no step of the program's
  own. I1 reads the step where the fault's content first enters the
  temporary place as that write, and the one content the disk lost there
  as overwritten by the program, not removed by the engine (the
  simulator's MR-EAR; `check::overwritten_by_program`). A runner whose
  engine loses a second file in that same step is judged for it.
- `root-vanish-at` counts disk calls in the simulator and engine steps
  in the stand-in; the checkers read only the step where the root went.

- A volume without folder birth times: 3.4 rule 3 then keeps a moved
  folder only while a known child is still inside it. Every volume the
  model knows gives one (3.4), so the model judges a folder by its
  person's acts alone; a runner on a system without birth times must
  not be judged by this model until such a volume is added (it needs the
  known-child test in `check_folder_deletes` and the stand-in).

Of the model's review (docs/reviews/2026-11-27-model.md on the branch
review-model), every finding that blocked or had to be fixed soon is
answered; of its notes these remain, each said here so that nobody takes
the gap for strength:

- Note 36, in part: a mount's rights never change during a run (a 403
  after the rights changed, R18, 7.3): the scenario format has no such
  act, and the stand-in and the version check would have to learn it
  first. (The second mount is generated.)
- Note 40 is answered: every archived checker fault that narrowed a
  rule has a companion that shows the narrowed rule still failing a run
  made wrong in that very way (seeds 17, 298, 7797, 219 and 1363: a lost
  content; 113, 239, 1952, 3437, 7298, 1300, 8451: a second copy; 286:
  the exact outcome before a refusal; 3852: I2; 1439, 408, 1137: I10;
  8005: I6; 563, 2621: I3). The checker faults found since (E33's check,
  seeds 2136 and the others; seed 12827) are narrowings of rules added in
  this work, each with its regression; `check_folder_deletes` keeps its
  unit test of the finding (E33) beside them.
- The pause's crossings (R1W) are read from the model's own counts until
  a trace carries them (docs/model-needs.md): a runner whose engine
  pauses for one mount while another also crosses in the same plan is
  judged as if the pause named both.
- Note 23's last point is ended by R50; note 32's limits are listed
  above.
- The readings M20 (a conflict name that cannot fit) and M21 (a move
  into a folder Hearth refuses) wait for the plan's owner
  (docs/contract-questions.md). M22 is decided: R54.
- I1's "the computer's trash" is a record of what entered it; how long
  it keeps a file is outside the model (sync.md 2, the limits).
- R46's "only for a cursor that moved since the last ack" and the
  rotation's age, and R19's unknown hashes, are not in a trace.

## Running

    /usr/local/bin/loadwait cargo test -p hearth-sync-model -j 4
    MODEL_SEEDS=5000 MODEL_FIRST_SEED=0 cargo test -p hearth-sync-model --release --test properties
    MODEL_SEEDS=2000 MODEL_REQUIRE_CELLS=1 cargo test -p hearth-sync-model --release --test properties
    MODEL_DIGESTS=/src/digests-1.txt ... ; MODEL_DIGESTS=/src/digests-2.txt ... ; cmp digests-1.txt digests-2.txt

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

