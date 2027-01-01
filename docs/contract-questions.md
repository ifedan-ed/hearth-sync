# Questions about the contract

A working record for developers: open and answered questions about the sync API.

Where docs/sync-api.md (version 1, at the commit `CONTRACT` pins) is
unclear or seems wrong for the engine. Each question says what the engine
does meanwhile: always the conservative reading, the one that cannot lose
data. The contract is changed only in the Hearth repository (its section
0.3); when an answer lands there, the code and `CONTRACT` move together and
the question is closed here with the commit.

## Answered (contract 2026-11-24 (b), commit a0e967e, pinned in CONTRACT)

- Q1: an API matter for the server's helper (sync-api.md 20, point 9);
  the engine's conservative rule stands until then.
- Q2: the engine's reading is the intended behaviour (20, point 10).
- Q3: `list` is set on every folder placed by a move or restore; a folder
  that arrives from another mount is listed (6.3, 6.6 rule 4). The engine
  already listed it.
- Q4: `/sync/tree` answers `rootSize` (advice only). The engine reads it
  into `TreePage::root_size`; step 1 does not ask by size yet.
- Q5: recorded as the engine's choice (20, point 11).
- Q6: one marker per departing folder stays; in addition the server
  delivers the marker of a move inside the mount whose entry has left the
  mount by the time the feed is read. 6.6 rule 6 now drops what a client
  kept aside below an id it does not hold. The engine applies both; the
  test kit's Hearth follows the new rule (no marker per descendant).

## Rulings (2026-11-24): M1 to M16 and the judges' disagreements

Decided in the Hearth repository, docs/sync.md section 3.17 (R1 to
R19), with the reason for each; the contract's words follow in its
changelog entry 2026-11-24 (c) (still version 1). Decided from the
documents alone. `CONTRACT` keeps its pin until the code follows R14
and R19; then it moves to a commit that holds (c).

| Question | Ruling (sync.md 3.17) | Who changes |
| --- | --- | --- |
| M1 mass change | R1: files deleted or overwritten, per mount and side, by count against the synced tree; conflict copies do not count | model (overwrites count) |
| M2 extension | R2: after the last dot, when it is neither first nor last | none (as the model read it) |
| M3 device label | R3: NFC, cleaned, 30 characters, trimmed; `device` if empty | both check against the text |
| M4 two local names, one NFC | R4: the synced one, else the NFC one, else first by bytes; the other listed `name_clash` | model; engine if its choice differs |
| M5 replaced root, "go on" | R5: a new root with no history, synced as after a lost database | none |
| M6 a share that leaves | R6: the local folder stays as it is, unsynced, listed `no_longer_shared`; no rename, nothing uploaded | model if it expects the renamed folder |
| M7 case folding | R7: simple folding, C and S, no T or F, one Unicode version named in docs/decisions.md | both name the version |
| M8 moved out of a deleted folder | R8: survives at its new place when it was deleted only with its folder; a direct delete still applies | engine, model |
| M9 edit against delete, read-only | R9: stays local, listed `read_only_edit` | none |
| M10, M15 a name the device cannot hold | R10: only the name stays behind; content and a folder's contents keep syncing by identity | engine, model, simulator |
| M11 a remote file's conflict copy | R11: the acting device's label, the file's own time | none |
| M12 holding area's age | R12: age or low space, and always proof the bytes exist elsewhere | none |
| M13 deleted files back after a lost database | R13: yes, and the plan says so | none |
| M14 `*.hearthtmp` | R14: the engine's in every folder; never unlinked unless tied to an operation | model-needs' `engine_name` row |
| M16 no invented names | R15: as read | none |
| name clash judged untrue | R4: the engine's listing is true; device trees are kept by names on disk | model |
| ignored names | R16: outside sync both ways, not listed as problems, default list in sync.md 3.14 | model, simulator; engine for the ignored view |
| a replaced file in `.hearthsync/tmp` | R17: held | simulator (`holding` covers `held/`, `tmp/` and `*.hearthtmp`) |
| a move the rights refuse | R18: undone on the device; listed only if it cannot go back | engine |
| unknown hash and convergence | R19: not a difference; etag and size stand in | engine's convergence check |

## Rulings (2026-11-25): R20 to R41, contract 2026-11-25 (f)

Decided in the Hearth repository, docs/sync.md 3.17 (R20 to R41), each
with its reason, who changes what and a test; the contract's words are
its changelog entry 2026-11-25 (f), still version 1. Every question
below is answered. `CONTRACT` keeps its pin until the code and the
simulated server follow (f); the Hearth repository's docs/todo.md lists
what that is for the engine, the simulator and the model.

| Question | Ruling (sync.md 3.17) | Who changes here |
| --- | --- | --- |
| Q1 hash check for versions and trash | R20: no, current files only, for good; the engine's conservative rule is the rule | none |
| Q2 a mount that disappears | R6 (stands); R31: a mount is never missing because something failed | engine: 503 naming a mount, a list without home not acted on |
| Q3 a folder between two mounts | contract (b) stands; R23: across storages everything moved is numbered anew, and the arriving number is taken | engine (6.6 rule 4), simulator |
| Q4 a folder's size | contract (b), `rootSize` | none |
| Q5 equal hash, other mtime | the engine's recorded choice (contract 20, point 11) | none |
| Q6 moved into a folder then trashed | contract (b), 6.3 | none |
| M17 the engine's names against the ignore list; renames into and out of ignored names (asked on branch model-rulings) | R21: engine names are fixed above the list, ignored on a device, listed `engine_name` on Hearth; ignored names are left out of both trees before comparing, so a rename into one is a delete for the other side and a rename out of one a creation; a folder is never deleted on Hearth over anything the device does not hold as synced | engine, model, simulator |
| Simulator review 1: an id given out again after a restore | R22: never; a changed epoch resyncs the mount without its base or ids; answers that cannot be true; no deletion from a 404 | engine, simulator (E9), model |
| Simulator review 2: numbers below a folder moved to another storage | R23 | simulator, engine |
| Simulator review 3 (J4): the replaced file between steps 4 and 5 | R24: allowed under a journalled temporary name only, waiting for nothing, never at a settled point | engine, model, simulator |
| Simulator review 4: a feed read after a network change when settled | R25: against I7; a new wait only | engine, simulator, model |
| Simulator review 5: a refused finish | R26: the session is open, the next finish judged afresh; abort before planning again | engine (the abort) |
| Simulator review 6: "never retry with the new etag blindly" | R27: what a write removes from Hearth is the device's synced content for that entry | simulator (`judge_i3`), model |
| Server review 1 to 10 | R28 to R37 | engine: R28 (crates/remote), R31, R32, R35, R36, R37; simulator: R29, R30, R31, R35, R37 |
| The write path's three | R38 to R41 | none yet (`replace` is not built here) |

What the engine does about each ruling, one by one, and which belong to
the HTTP crate or the server, is the table "The rulings of 2026-11-25 in
the engine" in docs/core-design.md. In short, for `crates/core` on
branch core-rulings: R21, R22, R23, R24, R25, R26 (with the contract's
(g) for 10.5 and 10.6), R31, R32, R35 and R37 are followed, each with a
test named after it; R20, R27, R36, R39, R40 need nothing of the engine;
R28 and R38 are the HTTP crate's; R29, R30, R33, R34 and R41 are the
server's or the host's.

## Asked since (2026-11-27)

Q7. The versions basis for a held file. When a download replaces a
synced file, the engine holds the replaced content and records "Hearth
keeps it as a version" when the mount's `versions` is true (the plan's
3.7; the contract's 8.3: on mounts with `versions`, the content a write
replaced is kept as a version). R37 ruled the same question for the
trash: the mount's flag says only where this API's own deletes go, and
the proof may come from a `trashed` marker alone. For versions there is
no such marker: an upsert with a new content does not say whether the
old one became a version (a write through Hearth: yes; a change on the
backend behind Hearth's back, found by the scanner: no). So a file
changed behind Hearth's back on a mount with versions leaves the
device's copy of the old content held with a proof that is not true,
and it is emptied after seven days.

Meanwhile: as before (`RemoteVersions` from the mount's flag), since no
ruling covers it and the safe alternative (never record it, so every
replaced file stays held until the person empties "Removed by sync")
has a price in disk that Maintainer should see. Asked: should the feed say
it (a field on the upsert, "the content this replaced is a version"),
or should the device never record a versions basis?

Q8 (answered by R53 at Hearth 4f31298d: one transient name on Hearth,
`<name> (swap <device>, <time>)`; the engine carries swaps through since
core-fix's circle commit). Two names swapped on the device. A person renames `x` to a third
name, `y` to `x`, and the third to `y` (or a tool does it in one step).
Each of the two wants the name the other holds on Hearth, and a move
there never replaces a folder; so the swap needs a third name on Hearth
for a moment, and the plan gives the engine none it may invent there
(R15: at a settled point every name on Hearth is one a person gave or a
conflict copy's). For a swap that Hearth made, the device steps one item
aside under one of its own temporary names (R15 allows that on the
device); the same on Hearth would show other devices an engine name,
which they would take for a removal (R21).

Meanwhile: nothing is moved on Hearth; the two items are listed (a name
clash each, true: the other holds the name), their contents go on
syncing by identity (a file made in the folder now called `y` on the
device is uploaded into the folder Hearth still calls `x`), nothing is
deleted, and the run settles. The device's tree and Hearth's then differ
in those two names until one is renamed again. The same holds for a
longer circle of names.

Asked: may the engine give one of the two a transient name on Hearth (a
conflict copy's form, say, taken away again by the second move), and
what should stand there if the device dies in between?

The questions as they were asked follow.

## Q1. The holding area needs to know whether Hearth still has some bytes

docs/sync.md 3.7 empties a holding-area entry after its days "only for
entries whose hash Hearth still has in files, versions or trash". The
contract's hash check (12) answers for current files only; nothing answers
for versions or trash.

Meanwhile: the engine records, when it holds something, why the bytes are
safe elsewhere: removed because Hearth deleted it on a mount with a trash
(`RemoteTrash`), replaced by a newer version on a mount with versions
(`RemoteVersions`), equal to what replaced it, or the current file of an
unselected folder. Those are emptied after 7 days. An entry without such a
reason (`Unproven`, for example a delete on external storage, which has no
trash) is emptied only when the hash check finds the bytes in a current
file; otherwise it stays. The person emptying Hearth's trash after the
engine recorded `RemoteTrash` is the limit docs/sync.md 2 already states.

Asked: should `/sync/hashes/have` (or a named feature) answer for versions
and trash too?

## Q2. A mount that disappears while the device holds it

Section 4 says a share the person leaves, or that is withdrawn, disappears
from the mounts list, and refers to docs/sync.md 4.2 for what the client
does with local changes not yet uploaded. The plan does not say it in
words the engine can follow.

Meanwhile: the engine leaves the mount's local folder exactly as it is,
forgets Hearth's picture and the base of everything in it, marks it not
synced, and lists it once ("no longer available; the local copy is
kept"). Nothing is deleted on either side, nothing is uploaded elsewhere.
If the mount comes back with the same id, it is listed again.

Asked: is that the intended behaviour, and should the client offer to move
not-yet-uploaded changes into the person's own files?

## Q3. A folder that moves between two mounts of the person

Section 6.6 rule 4 moves a held entry to the mount whose feed now shows
it. For a folder, the old mount marks it and everything below it
departed (rule 5), but the new mount's feed carries only the folder: what
is inside keeps numbers the new mount's feed will not send, and `list` is
documented as meaningless for an id the client already holds (6.3). Read
literally, the contents would be resolved as removed by rule 7.

Meanwhile: when a folder arrives in a mount by rule 4, the engine lists
it in that mount (6.4: "when in doubt, listing is always correct"), so its
contents arrive there by rule 4 too before rule 7 can resolve anything.

Asked: should 6.3 say that `list` is set (or must be acted on) when the
folder came from another mount of the same person?

## Q4. The size of a remote folder

docs/sync.md 3.13 asks before syncing new remote folders above 500 MB.
Folders carry no size on this API (5.1), so the client can only add up a
listing.

Meanwhile: step 1 does not ask by size (only mounts with `prompt: ask` wait
for the person). Not a risk to data; a missing courtesy.

Asked: is a folder's total size worth a field on `/sync/tree` for its root?

## Q6. An entry moved into a folder that is then trashed is never announced

6.10 says a folder deleted gives one `gone` for the folder and nothing for
what was in it, and 6.3 makes markers only for entries that leave the
mount. Take `a/f` moved to `b/f` (a move inside the mount: no marker) and
then `b` trashed (one marker, for `b`). A client whose cursor is before
both reads no upsert for `f` (it is no longer in the mount) and a `gone`
for `b`, which it may hold without `f` below it: it still holds `f` at
`a/f`. F5 ("holds exactly the entries that were in the mount") then does
not hold. The core's random tests found this.

Meanwhile: the core needs nothing new (a marker for `f` is applied by rule
5 like any other; one for an id it does not hold is ignored by rule 6).
The test kit's Hearth gives a marker, in the folder's change, to every
entry below the folder (a narrower rule, only entries newer than the
folder's own number, misses a folder moved after something moved into
it); the simulated Hearth should do the same until the contract says
otherwise.

Asked: should 6.10 say that trashing or deleting a folder also makes a
marker for every entry below it whose `seq` is above the folder's own (or,
simpler, for every entry below it)?

## Q5. A replace with an equal hash but a different mtime

9.2 says a replace whose hash is equal but whose mtime or exec differs is
a change of those alone. The engine never sends such a replace: it plans
an upload only when the content differs from the base. Changes of the
execute bit or the modification time alone are not synced by step 1 (the
plan's 3.9 syncs the execute bit; `PATCH /sync/files/{id}` is the way).
Recorded so it is a choice, not an oversight; no question for the contract.

## From the reference model (crates/model), 2026-11-24

M1 to M16 are ruled (the first table above; sync.md 3.17, R1 to R19),
M17 is ruled by R21, and M18 and M19 by R42 to R51 (2026-11-27); the
model follows all of them (docs/model.md, "The rulings R20 to R41, one
by one" and "The rulings R42 to R53, one by one"). The questions are
kept below as asked. M20 and M21 are open: readings the model uses
meanwhile.

| Question | Ruling (sync.md 3.17, 2026-11-27) |
| --- | --- |
| M18 (a) a rename into a name another item holds | R42: the model's reading, with the move followed where the name is free (point 4) |
| M18 (b) the kept folder and its name | R43: a folder of Hearth's joins it, a file waits |
| M18 (c) a folder holding what cannot sync | R44: the model's reading, required of an engine |
| M19 (a) the hash check once settled | R45: moot since R52; R25's list stands |
| M19 (b) the slow retry | R46: the reading made exact (the period, a lock's `until`, a stale answer as an event) |
| M19 (c) R24 (b) in a trace | R47: the reading |
| M19 (d) a resync without history as time goes on | R48: the reading, two points made exact |
| M19 (e) how long "listed once" lasts | R49: while the cause stands; for R21 part 3 to the folder's filling, a lost database or a resync |
| M19 (f) ids in a trace | R50: yes, and both of R27's rules by id |
| M19 (g) a waiting item and a rename onto its name | R51: the creation rows, but two entries of Hearth's never made one |

M17. The engine's own names and the ignore rules. Ruled: R21. As
asked: (a) whether an item on Hearth with an engine name is listed
`engine_name` or ignored and not listed; (b) what a rename into or out
of an ignored name means, by a rename or by a move into or out of a
folder with such a name, on either side.

How the model follows the ruling: the names outside sync (the default
ignore list and the engine's own names, as the volume compares them)
are left out of the device's tree and of Hearth's before anything is
compared; an entry on Hearth that bears an engine name is listed
`engine_name`, and a checker requires it. One point the ruling does not
say in so many words, read from its parts together: an item Hearth
renames to an engine name is treated like one renamed to any ignored
name (for this device it was deleted on Hearth; an edit here goes up
as a new file under the old name), because the two engine patterns are
in every root's list (3.14) and part 2 leaves ignored names out of both
pictures; it is not kept under its old name as R10 keeps a name the
device cannot hold. The model did the latter until this ruling.

M18. Readings the model uses where the plan has no sentence, found by
the random runs of 2026-11-25. None is ruled; each is the reading that
follows the nearest ruling, and each has a test that states it.

(a) Hearth renames an item this device holds to a name that another
item on the device already has under the volume's rules (`x.txt` to
`REPORT.TXT` beside the device's own `report.txt` on NTFS). 3.8 speaks
of two remote names of which "the second is listed ... and left on
Hearth", R10 of a name the device "cannot hold". Reading: it is R10's
case (a name another item holds is one this device cannot give): the
item keeps the name it has here, listed (`name_clash` on Hearth's name,
`other_name` on the device's), and its content goes on syncing.
(reconcile.rs, `resolve_device_names`; table test
`names_an_item_renamed_into_a_clash_keeps_its_name_here`.)

(b) A folder the device keeps only because ignored files remain in it
(3.14), when Hearth then has another item that wants the folder's
name. Reading, as R6 says of a departed share's folder: the folder
holds its name; the other item is the name clash and waits on Hearth.
(reconcile.rs; table test
`r16_a_folder_kept_for_ignored_files_holds_its_name`.)

(c) A folder that sync would remove on one side while an item that
cannot be synced (a denied path, a refused write) remains in it there.
I10 leaves the item "untouched on the side that has it"; nothing says
what becomes of its folder. Reading: the folder stays on that side,
holding just that item, and is listed (`holds_listed`), as 3.14 says
of a folder that holds ignored files. (listing.rs; the checkers accept
the listing, they do not require this behaviour of an engine that
finds another way to leave the item untouched.)

Asked: are these the intended behaviours?

M19. Readings the model uses in following R20 to R41, where a ruling
leaves room. None is ruled; each has a test that states it.

(a) R25 and R20: the hash check once settled. R25 lists what a settled
device sends "and nothing else"; R20 has a holding-area entry emptied
on "the hash check finding its bytes in a current file", which for an
entry without a recorded basis comes days after the device settled.
`/sync/hashes/have` is not in R25's list. Reading: R25's list is
complete, so a hash check at a settled point is reported (I7); an
engine checks while it is syncing anyway. Asked: may a settled device
send the hash check for a holding-area entry, and how often?
(check.rs, `settled_may_send`.)

(b) R25: the slow retry. "The slow timer's retry of an item it lists
as waiting for a lock, quota or the scanner." Reading: a write to
Hearth (an upload, or a write of contract section 9) at or below a
path the device lists `refused:locked`, `refused:quota` or
`refused:scan_unavailable`; never a download, never an item refused
for a virus or for rights. An ack is counted (at most one per mount
the person has) and so is a rotation (at most one) between a settled
point and the next event that gives a device something to do; "when it
is due" is not observable. (check.rs, `Quiet`; unit tests
`r25_...`.)

(c) R24 (b) for a judge. "The operation waits for nothing between the
two steps: no request, no timer, no other operation, no person", and
"other operations may run in between". A trace does not say which
operation a request belongs to. Reading: while a replaced, unsynced
content is under its temporary name, the device does not send
`/sync/wait` (that is the engine at rest), and after a crash sends no
request at all before the content is out ((d)); any other request is
taken for another operation's. (check.rs, `check_i2`.)

(d) R22: what "nothing is deleted on either side" lets a device do
later. A resync without history deletes nothing, but news that arrive
after it do (someone deletes a file on Hearth an hour later). Reading,
from the restore (or the lost database) to the next settled point: a
content leaves a disk's real names only if Hearth's current files hold
it or have held it since the loss; a content is removed from Hearth's
current files only if that device's own person replaced, deleted or
took it out of sync since the loss, or it is still among Hearth's
current files afterwards. A delete or an edit made before the loss and
not sent by then is not sent after it (R13). (check.rs,
`resync_without_history`.)

(e) R21 part 3: how long a folder "made again on the device ... and
listed once" stays listed. Reading: the listing is required at the
settled point after the person's delete while the folder is empty on
the device, and is true for as long as Hearth holds in the folder
something this device does not sync. (check.rs,
`unlisted_kept_folders`; listing.rs.)

(f) R27, "for that entry", in a trace that names entries by path.
Reading: the content a write removes must be in the device's synced
tree, at any path; and "both had" is read over the run so far. An
entry's identity is not observable from paths once either side has
renamed it. Asked: should a trace carry Hearth's entry ids, so that
both rules can be judged entry by entry? (docs/model.md, "The
checkers", the two limits.)

(g) A waiting item that steps aside. A file on Hearth waits for its
name on a case-insensitive device (the second of a name clash); the
person then renames the item that holds the name on the device so that
it takes the waiting file's exact name on Hearth. Reading: two items
want one name on Hearth, the creation rows of 3.5 apply ("one side
created a name the other side moved a node to"), and the file becomes
a conflict copy by a rename on Hearth from that device (R11), although
3.8 says the engine never renames a file on Hearth because a device
cannot hold its name: here Hearth itself cannot hold both.
(regressions.rs, seed 562.)

Asked: are these the intended readings?

Questions on the plan (docs/sync.md) as much as on the contract, numbered
M1 and on. Each gives the reading the model uses meanwhile.

M1. Mass change: what counts. sync.md 3.11 pauses "a plan that would
delete or overwrite more than 50 files and more than a quarter of a
mount on either side". A plan is not observable from outside the
engine. Reading: the checker counts files an engine run removes (from
its disk, or from Hearth's tree) between two outside events concerning
that device, per mount, against the mount's files at the start of that
run; overwrites are not counted (an overwrite keeps the old content as
a version or a conflict copy). (crates/model/src/check.rs,
`check_mass_change`.) Should overwrites count, and is "a quarter of a
mount" the mount's file count or bytes?

M2. Conflict copy names: the extension. 3.5.1 says the extension is
never shortened but not where it starts. Reading: from the last dot,
when that dot is neither the first nor the last character; `.bashrc`
and `notes.` have none, `a.tar.gz` has `.gz`. (name.rs,
`split_extension`.)

M3. Conflict copy names: the device label. "Cut to 30 characters and
cleaned of characters any OS refuses." Reading: remove `< > : " / \ | ?
*` and control characters, cut to 30 characters (not bytes), then
remove trailing dots and spaces (Windows refuses a name ending so, and
the label is followed by a comma, but a reader would be surprised by
`Laptop. ,`). (name.rs, `conflict_device_label`.)

M4. Two local files that differ only by Unicode normalisation (an ext4
or NTFS volume holds both `Café` composed and decomposed) want one name
on Hearth, which stores NFC. The creation rows of 3.5 do not cover two
local items. Reading: the first by identity is uploaded under the NFC
name; the other stays local, untouched, listed as `name_clash`.
(reconcile.rs, `resolve_server_clashes`.)

M5. A replaced root confirmed. 3.11: a root without its marker pauses
and "nothing is deleted anywhere" until the person confirms. What does
"go on" do with an empty folder there? Reading: the folder becomes a
new, empty root; everything on Hearth is downloaded into it; nothing is
deleted on Hearth. (The model's test sync does this; the checkers only
require that nothing is deleted on Hearth while the root is replaced.)

M6. A share that leaves with local changes not uploaded. sync.md 4.2:
they "stay on disk, in a folder renamed '<name> (no longer shared)',
and are listed". Is that folder synced into the home mount (it sits in
the home part of the tree), or kept local and listed? Reading: kept
local, listed with `no_longer_shared`, never uploaded (the person
decides). Where exactly does it sit: beside where the mount was?
Reading: yes, at the mount's place, named after the mount's last name.

M7. Case folding. 3.8 says "Unicode simple folding". Which Unicode
version, and the Turkish rules (status T in CaseFolding.txt) left out?
Reading: status C and S, no T, so `İ` (U+0130) folds to nothing and
`ı` stays itself; `ß` does not fold to `ss`. (name.rs, `simple_fold`.)

M8. A file moved out of a folder that the other side deletes. The table
says local delete against remote move is "delete on Hearth", so a file
someone deliberately moved elsewhere is deleted because its old folder
was deleted on the other side. Reading: as the table says (the file is
in Hearth's trash). Intended?

M9. A read-only mount where Hearth deleted a file that this device
edited (B in a read-only mount): "uploaded again as a new file" cannot
happen. Not in the Permissions rows. Reading: the edited file stays
local, untouched, listed as `read_only_edit`. (reconcile.rs, stage 3.)

M10. Hearth renames a file to a name this device cannot hold (`a:b` on
Windows). 3.8 covers a remote file "not synced to a Windows device" but
not one the device already holds under an old name. Reading: the local
file stays at its old name, untouched; the Hearth item is listed
`device_refused:...` and the local copy `other_name`; the synced
tree keeps its old state so nothing is retried. (reconcile.rs, stage 8.)

M13. A lost state database (I12) after a person deleted a file locally
but before the delete was sent: the device cannot tell the delete from
a file it never had, so the file is downloaded again. Reading: that is
the documented behaviour ("the next start compares disk and Hearth by
content hash and resyncs"), not a resurrection; the checkers allow it.
Should the plan say so plainly, since a person will see deleted files
come back?

M11. In the creation row "file and folder: the file becomes a conflict
copy on its own side", when the file is Hearth's, whose device name and
time does the copy carry? Reading: the device that makes the copy, and
the file's own mtime. (reconcile.rs, `rename_to_copy`.)

M12. Holding area expiry: 3.7 empties entries "after 7 days ... or when
the volume runs short of space ... only for entries whose hash Hearth
still has". The checker requires the hash condition (through I1) but
not the age, since running short of space may empty earlier. Correct?

M14. The engine's own names. sync-api 13: "the engine never syncs a
remote entry with such a name at a sync root". But the engine's
temporary files (`.<name>.<op id>.hearthtmp`, sync.md 3.7) sit beside
their targets in any folder, so a remote `x.hearthtmp` in a subfolder
would collide with them, and an observer cannot tell a person's
`x.hearthtmp` from the engine's. Reading: `.hearthsync` is the engine's
at the sync root only; any name ending `.hearthtmp` is the engine's in
every folder, never synced in either direction, listed `engine_name`
when it is on Hearth. (name.rs, `is_engine_name`.)

M15. A folder Hearth renamed to a name this device cannot hold (M10 for
a folder). Reading: the device keeps the folder at its old name and
leaves everything in it as it is; changes made inside it on Hearth do
not reach this device until the name is one it can hold (the folder's
listing covers its contents). The alternative, syncing the contents
into the old-named folder, would make the device's tree differ from
Hearth's in a way no listing explains. (reconcile.rs, stage 8.)

M16. Names the engine may give. sync.md 3.8: "The engine never renames
a file on Hearth because one device cannot hold its name." Reading,
checked: at a settled point every name on Hearth is one a person gave
(on any side) or a conflict copy name of 3.5.1. A device's "(no longer
shared)" folder stays local (M6).

M20. A conflict copy's name when the extension and the marker alone
pass Hearth's 250 bytes (the model's review, note 38: a name of 242
bytes with a 240-byte extension). 3.5.1: "If the name would pass the
length limit, the stem is shortened, never the extension or the
marker." With the stem already empty there is no rule, and a copy
named past the limit is one Hearth refuses (sync-api 13), so it could
never sync, against I9 ("conflict copies themselves sync as ordinary
files"). Reading: the extension is then cut from its end, after the
whole stem, never below its dot; the marker is never cut. The other
choice is to keep such a copy on the device, listed. Asked: which?
(name.rs, `marked_name`; unit test `m20_a_conflict_name_always_fits`.)

M21. A synced item the device moves into a folder whose name Hearth
refuses (the model's review, finding 19: `d/x.txt` moved into a new
`.htaccess/`). For a rename to a refused name the item "stays local and
is listed" and Hearth keeps its entry (3.8; sync-api 13); for an item
renamed to an ignored name R21 decided that it is a delete for the
other side, and said the price. For a move into a refused folder
nothing says which. The model deleted the entry on Hearth (the folder
stays on the device, so did everything in it), so the file went to
Hearth's trash and off every other device because of where it was
moved to on one. Reading now: as for a rename to a refused name,
Hearth's entry is kept as it is (Hearth's item points at the device's
path, `other_name:<device path>`; the reason is the folder's
`name_refused`), and what is inside a moved folder goes on syncing by
identity. Asked: is this the intended behaviour? (reconcile.rs,
`spread_device_only`; table test
`m21_a_synced_file_moved_into_a_refused_folder_keeps_hearths_entry`.)


M22. R52's accepted risk when the web edits the file again before the
device reads the feed (seed 443: a backend edit replaces c4 with c9,
then the web edits c9 to c12; the device, offline meanwhile, takes c12).
R52's model sentence reports apart "the content a backend act replaced
in that entry, taken away from the device by the download of the
content that act wrote". The device here downloads a later content; c4
was never a version either way, and an engine following 3.7 (a replace
on a mount with versions is unlinked) cannot tell. Reading: the removal
by the download of that content or of a later content of the same entry
is the accepted risk; a removal by a delete is judged as usual. Asked:
is that the meaning? (check.rs, `Removal::outside_change`.)

Closed 2026-12-04 by the owner's decision: accepted, the same risk as
R52, and wider than the reading above. It is R54 in the plan: "Hearth's present state is the truth and supersedes a device's unedited copy. The accepted risk is about the content, not the step: a synced content that a backend act replaced on a mount with versions may leave the device by the download of what the act wrote or of a later content of the same entry, or by Hearth's delete or trash of that same entry. A delete that comes from Hearth on a mount with versions removes the device's copy as 3.7 says. A content the device had not synced, any other entry's content, and a mount without versions are judged as before."
The checker follows it (`Removal::outside_change`; regressions
`sim_20801_*` for the simulator's quick seeds 20801 and 20577).
