# The reference model

crates/model is a second, much simpler statement of what correct sync
means. The engine is run against it over many random scenarios; where
they disagree, one of them is wrong, and the plan decides which.

It is written from two documents in the Hearth repository only: the
plan (docs/sync.md: section 2, the guarantees; 3.5 and 3.5.1, the
decision table and conflict copies; 3.7, putting a file in place and
taking one away; 3.8, names; 3.10, errors and the slow timer; 3.11, the
guards; 3.14, the ignore rules; 3.17, the rulings R1 to R53; 7.2 and
7.3, the tests) and the contract (docs/sync-api.md, version 1 with
changelog (l): sections 4, 5, 6.6, 6.7, 6.8, 8, 9, 13, 14, 17). Built
against the Hearth repository's main at 8102312a, and for (l) at
af63b034 (R52 as Maintainer
decided it, and the points of section 12, answer 8, that he confirmed
there).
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
   right is undone and kept as a conflict copy (uploaded where the
   person may create, else on the device only, listed); a local delete
   without the delete right is undone; a local create without the
   create right stays local; a local edit of a file Hearth deleted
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
   may arrive first. An item outside sync that is on the disk holds its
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
  point (seed 3744). What a rule let stay is live from the settled point as often as it is
  visible, outside sync on a disk included (seed 2178). At each settled point the counts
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
  17: a file the person edited since is the edit's).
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
  stays a finding). Such an allowance lasts to the
  next settled point and no longer (the review's finding 12): what is on
  Hearth by a rule at that point is from then on an ordinary live file.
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
| I1 | At every engine step, "for that entry" (R52): a content that leaves the device's own places (its real names, its temporary names, `recovered/`) is, after the step, among Hearth's current files, or in what Hearth's own writes put into the versions or trash of the entry the device held it for (its synced rows with that content, by id; whatever retention did since), or new in the computer's trash under the file's own name and place (or a place in the engine's own folder), on a device that has one (the trash is a list, one entry per time a file entered, so a second trashing of the same content from the same place is new: seed 1491): after `fault <device> no-trash` what a runner shows entering that trash keeps nothing. A coincidence elsewhere does not count. Passed apart: what the person removed with "Remove" on a `no_trash` listing, and R52's accepted risk, the content a backend edit replaced on a mount with versions, taken away by the download of what it wrote, at the entry's synced row or where Hearth has the entry now (seed 3342) (`outside_changes`, counted, no violation). No engine step removes a content's last copy everywhere, except a write the contract makes final (a delete without trash, a replace without versions). A content only ever under a temporary name (a download being written) was never saved (the review's finding 10). At every settled point: every live version is visible. | `check_i1`, `outside_changes`, `outcome::check_versions` |
| I2 | At every engine step: a file replaced or removed whose content the synced tree does not record (anywhere: a file the person only renamed is still the synced file) keeps that content at a real name on the device or among Hearth's current files (a conflict copy), or under a journalled temporary name (R24), or in `recovered/` listed `recovered`; never only in the computer's trash. While it waits there the device does not go idle (no `/sync/wait`, R24 (b), R47) and, after a crash, sends no request at all before it is out (R24 (d)). At `Settled` no replaced, unsynced content is in the temporary places. A download being written is not a replaced file (finding 10). | `check_i2` |
| I3 | By Hearth's ids (R50). Every write Hearth carried out had its operation's condition (sync-api 8.1), and a file condition named the version Hearth held for that entry. Every file content the write removed from Hearth's current files (a replace, a delete, a move's target, every file of a deleted folder) is the content of the device's synced row for that entry by id, as it stood before the step (R27); a folder's delete takes along nothing the device lists as a name it cannot hold or the second of a name clash (R21 part 3). At every engine step, a synced row that takes a content takes one that Hearth's entry of that id has held and the device's item held, judged by the item: at the row's path or where the person's own renames since the last settled point took it, before or after the step, or as the content of the item's latest read in that window (an upload's or a download's hash, by entry or followed path), from that read to the record (R27's second rule as R50 states it; the lead's ruling MR27 and its sequel: a later edit or delete is the person's new change; an older content of the file is no read: mutant `RecordsStaleContent`); and Hearth's files change only at a write Hearth carried out (an upload commits nothing: the review's finding 11). A write's `before` must be what Hearth's tree held for its entry, and a synced row must carry its id, or the runner is reported (note 30). | `check_i3` |
| I3, contracts (l) and (m) | The epoch on every write (sync-api 8.1, 6.8): a named epoch is stale when it is no storage's present epoch (an epoch names its storage and its past together; a storage whose mount is away keeps its last epoch until a restore renews every one). A write Hearth carried out that carried `X-Hearth-Epoch` named no stale epoch; a write carried out without the header came from a device that never sent it (else 428); a write refused 412 `epoch` named a stale epoch, and changed nothing (Hearth's tree and what its writes kept, as for every refusal). A storage the write touches but did not name is judged by its ordinary conditions only, never by 412 `epoch` (changelog (m), C1-unnamed, the simulator's E37). After a 412 `epoch` the device writes nothing on the epoch it was refused for. The resync without history that must follow is judged from the restore that made the epoch stale (`check_i6`). A storage's epoch changes only at `admin restore` or at `admin restore-found`, where Hearth found a restore made by hand at a later request (the lead's ruling MQ11); anywhere else it is a finding. A trace carries one list of epochs per write, so a session's start and finish are judged on that one list. | `check_i3_epochs`, `check_i3` |
| I1, E33 | A folder a device deletes on Hearth is one its person deleted, made a file or renamed to a name outside sync since the last settled point, or one inside such a folder, known by its entry through the person's renames to the synced rows (the simulator's E33: a folder the engine made was lost to a power cut and deleted on Hearth; an empty folder has no content for the version check to miss). And 3.4 rule 3 as changed for E36 (Hearth main 517c4d97): a folder is the same folder by its file id and an unchanged birth time, wherever its children went, so a rename keeps it (turning `A/B` into `B/A` moves `A`, and its delete on Hearth is the finding above), and a folder its person deleted or made a file is never moved on Hearth by its device to a new place (a reused file id has a new birth time). Every volume the model knows gives a birth time; a volume without one (the known-child test) is not in the model. | `check_folder_deletes` |
| I4, I5 | At every step, every file at a real name on any disk and on Hearth holds a content some person saved (or a backend act wrote): on Hearth, otherwise I5; on a device, I5 after an injected corruption, else I4. | `check_i4_i5` |
| I6 | While a root is missing or replaced, its engine deletes and moves nothing on Hearth. From a restore, and from the confirmation of a replaced root (R5; the review's note 20), to the next settled point the devices concerned are held to a resync without history (R22, R48): a content leaves the real names of its disk by the engine's hand only if Hearth's current files hold it or have held it since; a content its request removes from Hearth's current files is still among them afterwards, or one its own person replaced, deleted or took out of sync after the engine had taken it up since the loss. | `check_i6`, `resync_without_history` |
| I7 | Per device (the review's note 26), after `Settled` until an event gives that device something to do (its person's act, a fault on it, its confirmation or "Remove", any change on Hearth): only `/sync/wait`, at most one `/sync/ack` per mount, at most one token rotation, and the slow retry of an item listed `refused:locked`, `refused:quota` or `refused:scan_unavailable`, at most once per period of the slow timer (once more for a lock's `until`), a retry refused again followed by no other request for it until a wait, one answered 404, 409 or 412 ending the quiet (R25, R46); no read of the feed, the tree or the mounts, no download, no disk change. A recorded network change gives a device nothing to do. A death (`EngineAction::Died`) ends the device's quiet until the next settled point: the new life's start-up is allowed and counts against the bound. Requests are judged by `Trace::held` (MI3). The settle took at most the bound of engine steps; the runner did not give up (`Event::Stuck`). The exact outcome where fixed; no superseded content back on Hearth. | `check_i7_quiescence`, `outcome` |
| I8 | At `Settled`: Hearth's names in NFC; every item on a device on Hearth with the same content at the path it stands for (its own in NFC, or through the pair of an item kept under another name, R10, R42), never two device items for one Hearth item (R4); every Hearth item on the device so, or listed: by its own listing, or, for the new content of a replace that waits, by the `no_trash` listing on the device's item of that entry (one listing per item, the lead's ruling E35; a listing on another item explains nothing); names outside sync left out on both sides (R16, R21); the synced tree recording each; and the synced tree holding nothing else: every file row on Hearth by its id and on the device with its content, or the row of a listed item (the review's finding 18). A device whose root is away or that the scenario does not name is reported as the runner's slip (note 29). The only differences allowed are those a listing explains by its own rule. | `check_i8`, `listing` |
| I9 | At `Settled`: no content on Hearth more often than it is live and let stay by a rule (with the versions); engine-made conflict names well formed with a device of the run. | `outcome::check_versions`, `check_i9` |
| I10 | At every settled point every listing is true of its item, on the side it belongs to; no name outside sync is listed, except that every entry on Hearth with an engine name must be listed `engine_name` (R21 part 1); a folder the device's person deleted that is back on the device, empty, while Hearth holds in it something outside sync, a name the device cannot hold or the second of a name clash, is listed `kept_for_ignored` from the delete until the folder is no longer empty there, the database is lost or the mount resynced without history (R21 part 3, R49); every content in `recovered/` is listed `recovered`; every name on Hearth and on each device is one a person gave, a conflict copy name, or a transient swap name its device lists `swap_interrupted` (R15, R53; on devices: the review's note 41; an arriving share's names are its owner's: finding 21). At every engine step: a listed device item is exactly as it was (for R10 and R42 its kind: the content syncs, and it may follow Hearth's move under its own name; a folder kept for Hearth's sake is on both sides and syncs like any folder); a Hearth item that waits for its name is not written by the device that lists it, unless it steps aside as a conflict copy for an item that device moves onto its very name (3.5 creation rows, R11, R51); nothing leaves `recovered/`; a departed share's folder on the device stays exactly as it was until the share returns or the person acts in it (R6; the review's finding 14); nothing outside sync is uploaded, downloaded, deleted, moved or overwritten on either side (R14, R16, R21 part 2); a folder newly listed `no_longer_shared` is that of a mount that left (R6, R31). | `check_i10`, `listing` |
| I11 | No upload repeated after one was answered and Hearth holds it; no download repeated after one is in place. | `check_i11` |
| I12 | After a lost database, until settled: no transfer of a content both sides hold at one path at that moment; and the device is held to a resync without history as for I6 (R13, R48). | `check_i12`, `resync_without_history` |
| I13 | Two runs of one seed have byte-identical logs; the property run writes per-seed digests of the scenario, every step and the findings (`MODEL_DIGESTS`) for two processes to be compared. | `check_i13`, tests/properties.rs |
| 3.11, R1, R1W, R1 (b) | Per device, mount and side, the files deleted or overwritten since the last confirmation that named that mount and side, or since the run's start (the lead's ruling R1W), or since a quiet day: at least 86,400 s of the device's elapsed time (`on_time`, else Hearth's clock) with no counted change there ends the count, and the next change starts from nothing (Maintainer's option (b), "fewer questions"; a wall-clock skew never ends one, a reboot leaves out the time the device was off). A settled point, an operator's act, a web act, a person's act and a fault end no count. No count passes 50 and a quarter of the mount's synced files (at the start of the engine's present run, the largest number the plan may have counted against) without a pause; a file counts when its content leaves a path and no new path of that side takes it in at the same step (a move and a conflict copy do not count; a delete is not cancelled by the same content arriving at another name at a later step, seed 1343; sixty deletes of one content count sixty; the review's finding 15). A confirmation counts only where the device shows a pause when it is given: one given ahead lets nothing through. What it lets go is the plan it approved, the device's engine steps up to the next outside event concerning it or the settled point, not counted against the new window. Which mounts and sides the pause named is read from the counts until a trace carries the pause's crossings (docs/model-needs.md): those the count before the confirmation and the approved plan together take past both thresholds restart from nothing, and every other count runs on with the plan's files in it (the lead, answering the model's question). And no pause where none is due: a mass-change pause confirmed with no outside event between must name at least one mount and side so read (not judged where another device's write changed Hearth before the plan's end: seed 7728). | `check_mass_change` |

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
| unlinks where Hearth keeps nothing (a delete on a mount without trash) | I1 (R52) |
| keeps a copy of what it takes away in `.hearthsync/` | I10 (R17, R52: `recovered/` unlisted) |
| takes a departed share's folder off the disk | I10 (R6) |
| replaces a file on Hearth by an upload alone | I3 (finding 11) |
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
| R46 the slow retry, the ack, the rotation | `Quiet`: one attempt per listed item per period of the slow timer (`CheckConfig::slow_period_us`), once more for a lock; a retry refused again followed by no other request for it until a wait; 404, 409, 412 end the device's quiet; acks and rotations as before. Unit tests `r46_*`. |
| R47 R24 (b) in a trace | Nothing new: `check_i2`'s three rules; the comment names docs/observation.md section 1 (the review's note 25). |
| R48 a resync without history as time goes on | `resync_without_history` with R48's two points made exact: "by the engine's hand", and a removal from Hearth only of what the person changed after the engine had taken it up since the loss. |
| R49 how long "listed once" lasts | `DeletedFolders`: required from the person's delete until the folder is no longer empty on the device, the database is lost or the mount resynced without history (a restore, the mount leaving or returning). Ruling `r49_a_folder_that_came_back_is_an_ordinary_folder`. |
| R50 entry ids in a trace | Every tree but a disk's carries ids; every request about an entry names it; I3's two rules and the version check's retirement are by id. |
| R51 a waiting item, and a rename onto its name | Stage 7: two entries Hearth holds are never made one; the device's moved item steps aside under a conflict copy's name, for equal contents too. Table test `r51_two_entries_of_hearths_are_never_made_one`; seed 562; ruling `r51_waiting_near_miss`. |
| R52 devices keep no copies; the computer's trash | No holding area in the trace or the stand-in; I1 for that entry, by Hearth's per-entry record and the computer's trash; `outside_change` counted apart; `no_trash` and "Remove"; `recovered/` the one engine place. See the checkers' table, and the rulings `r52_*`. |
| R53 names swapped on the device | The stand-in carries a circle of moves through one transient name `<name> (swap <device>, <time>)`; R15 allows a transient name at a settled point only where its device lists `swap_interrupted`. Rulings `r53_swap_two_folders`, `r53_rotate_three`. |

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
  <locked|quota|virus|forbidden|scan_unavailable>`, `admin backend-edit
  <path> <content>`, `admin backend-delete <path>`, `admin
  backend-retype <path> <content>` (behind Hearth's back: R37, R52);
- `fault <device> offline|online|network-change|root-vanish|root-back|root-replaced|db-deleted|no-trash|restore-under-write`
  (`network-change`: the host reports another network while the device
  stays reachable, R25; `restore-under-write`: Hearth is restored, as by
  `admin restore`, between the device's next plan with a write and that
  write's arrival, contract (l)),
  `fault <device> drop|stall|lose-answer|crash|disk-full|corrupt <n>`
  (at the device's n-th request or disk call from then), `fault <device>
  deny <path>`, `fault <device> skew <seconds>`;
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

Ready for an independent review (docs/progress.md, the top entry): the
four seeds of the proof on 8273ed0 are fixed at the root, the plan's
3.4 rule 3 (a folder's birth time) and contract (m) are in, and the
proof on one head (ca3f9b8: seeds 0 to 15999 clean, 40 of 40 cells in
every span, the digests of seeds 0 to 499 the same in two processes) is
recorded there. What the model does not cover is said here, so that
nobody takes the gap for strength.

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
- The readings M20 (a conflict name that cannot fit), M21 (a move into
  a folder Hearth refuses) and M22 (R52's accepted risk with a later
  content) wait for the plan's owner (docs/contract-questions.md).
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

