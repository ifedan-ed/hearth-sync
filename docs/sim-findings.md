# What the simulator found

Every problem the simulator found, with the scenario that shows it and
where it stands. Observable behaviour only: what a person, the disk or
Hearth would see, never how the engine decided (the reference model's
author reads this page).

Each finding has an id that the lists of expected failures use
(`crates/sim/scenarios/known-failures.txt`,
`crates/sim/quick-expected.txt`, and the `# outcome:` line of an
archived seed). By class:

- E: an engine fault.
- R: a ruling of the plan's 3.17 (R20 to R41) that the engine on this
  commit does not follow yet. The engine's author is building them; the
  scenario is the ruling's own test and its line goes when it passes.
- M: the reference model on this commit judges otherwise than a ruling,
  or reads something another way. Not the engine's.
- C: a question for the contract.
- O: something the engine's observation does not carry, so a judge
  cannot check it.

The simulator's own faults are fixed, never listed; those found since
the review are at the end.

Replay a named scenario with `hearth-sim replay
crates/sim/scenarios/<name>.txt`, a generated one by its name
(`hearth-sim replay rulings/r24-window-crash-22`), an archived one with
`hearth-sim replay crates/sim/seeds/<file>.txt`, a seed of a set with
`hearth-sim seeds <n>` (add `--from-model` for an odd seed); add
`--model` for the second judge; all through `ci/cargo.sh run -p
hearth-sync-sim --features model --release --`.

Everything below was run on the engine of main at de5a4c7 (the core as
merged in ae4c094) with the simulator of this branch.

## Engine faults

### E1. A case clash stays listed after the other name leaves Hearth

`nextcloud/engine/case-clash-removed`. Hearth holds `A.txt` and `a.txt`;
the NTFS device holds `A.txt` and lists `a.txt` as a name clash (true).
Then `A.txt` is deleted on Hearth. After settling the device still lists
`a.txt` as clashing, although nothing has that name any more, and
`a.txt` never arrives.

Guarantees: I10 (the listing is untrue: the world's judge, step 32) and
I8 (`a.txt` on Hearth, not on the device). Suspected cause: a clash,
once listed, is not looked at again when the other name's entry leaves.

### E5. A move on Hearth out of a share into home is undone by the devices

`nextcloud/moves/move-out-of-share`. `Team/f` (in a share) is moved on
the web to `g` in home; Hearth keeps its id, and the feeds say `gone
moved` in the share and an upsert in home (sync-api.md 6.3, 6.6 rule 4).
The devices put it back: after settling Hearth and both devices hold
`Team/f` and no `g`. The person's move is reversed. No bytes are lost.

Guarantees: I7 (the settled outcome reverses a person's move) and I11 (a
content uploaded again that Hearth already held). Found by the model
alone: every side agrees at the end, so the comparison of trees has
nothing to see. Suspected cause, from the review's replay: after rule 4
the node belongs to home while its local folder is still the share's,
and that is read as a local move in the other direction.

### E6. A share that leaves and comes back is never synced again

Found on ae4c094 in `nextcloud/permissions/share-leaves-and-returns`:
while the share is gone its items are listed as "in a mount not synced",
and when the same share returns they stay listed and nothing in it syncs
again. On this commit the scenario does not get that far: it ends in E16
first. Seeds of the quick set still show the listing (a share's folder
listed `NotSelected`, which nothing in the scenario makes true).

### E7. Two remote names that one volume folds together stopped the engine (not reproduced)

`seeds/e7-store-constraint-sigma.txt` (APFS: `Σοφίας` and `σοφίασ` in
one folder) and `seeds/e7-store-constraint-sharp-s.txt` (NTFS: `Straße`
and `STRAẞE`). On 800be6e the engine stopped with a store error ("name
key ... already held"). Both seeds pass on this commit and are kept as
regression tests (`status: fixed`): the second name is listed as a name
clash. Two things changed on the simulator's side and are said here
because they are part of why: the simulated APFS now folds case as APFS
does (the review's finding 20), so it holds one of the sigma names, as
the engine expects; and a listed clash is judged true when the names are
one under the volume's own rules or under the estimate R7 gives the
engine (`ß` and `ẞ` are two letters to NTFS and one to the estimate; R7:
"a clash it saw wrongly costs one listed item"). Whether the store error
can still be reached another way is answered only as far as the sets
below were run.

### E8. After the device's clock moves back, a file made offline is never uploaded

`seeds/e8-offline-upload-after-clock-back.txt`: a device offline makes
`Team/n1.pdf` in a share; its clock is moved back two hours; the network
returns. The file is never uploaded: at the settled point it is on the
device and not on Hearth, and nothing is listed.

Guarantees: I7 and I8 (the engine's own I8, the world's comparison and
the model agree). Suspected cause: the pending upload's retry time, set
before the clock moved back, lies hours in the device's future and is
not brought forward when the network returns.

### E10. An item listed as "stuck"

`nextcloud/engine/case-clash-on-hearth`: two folders on Hearth whose
names differ only in case, each with a file `x`. On the NTFS and the
APFS device `Dir/x` ends listed with the kind `Stuck`. That kind is by
its own definition "the engine found no way forward": not a reason the
plan gives a person, so no world makes it true.

Guarantee: I10 (the world's judge and the model, step 130). The review
saw the same listing in seeds of the quick set.

### E12. A file is recorded as synced with content it does not hold

`rulings/r24-window-crash-22` and `-23` (the device killed at its 22nd
or 23rd disk call after it comes online with an unsent edit that
conflicts with Hearth's). After the restart the conflict copy `f
(conflict Lap, ...).txt` is on the disk with the device's edit, as it
should be; the engine records that file as synced with the content of
Hearth's version, which the file does not hold and never held. Its size
and times are the conflict copy's own.

Guarantee: I5 (a file recorded as synced, unchanged since, holds other
bytes than recorded: the world's judge, step 58), and I11 (the state
after a crash). What follows from it was not run further: a file
recorded as synced is not uploaded.

Seeds 20 and 145 of the quick set show the same without a crash before
it: a file is recorded as synced with a content the device's disk never
held (I5, and R27's second rule: the synced content may change only to
one both sides had).

### E13. One chunk altered in flight leaves the file unsent

`world/upload-altered-in-flight`: a file larger than one request is
uploaded in a session; one chunk is altered on the way and Hearth
refuses it (422 `hash_mismatch`), storing nothing. The device lists the
file `HashMismatch` at once and sends nothing more: at the settled point
the file is on the device and not on Hearth. A one-request upload
refused the same way is sent again after its backoff and arrives.

Guarantees: I7 and I8 (the world's comparison, step 36; the listing is
true, and of a kind that passes on its own, so it excuses nothing at a
settled point). Suspected cause: a refused chunk is counted as the
second mismatch of the file, not sent again.

### E15. A folder renamed on both sides, and a file renamed inside it

`nextcloud/moves/rename-on-both-sides`: offline, the device renames
folder `F` to `Local` and `Local/x` to `Local/y`; the web renames `F`
to `Remote`. Online again, the device's move of the folder is refused
412 (the folder changed) and the device takes Hearth's name. It then
stops: the device holds `Remote/y`, Hearth holds `Remote/x`, nothing is
listed, and the rename of the file is never sent.

Guarantees: I7 and I8 (the world's comparison, step 84; the model
agrees).

### E16. A request answered 404 is sent again for ever

`nextcloud/permissions/share-leaves-and-returns`: the device makes a
file larger than one request in a share, and the share leaves before it
is sent. The device then asks to start the upload session again and
again, every second step, each time answered 404 `not_found`, with no
backoff: 10,003 times in 20,000 steps. It never settles, and the
scenario never reaches the share's return.

The same loop in seeds of the quick set, on other requests: `mkdir`,
`replace` and the read of a file's content, each answered 404 thousands
of times (after a share left, after a restore, after the entry was
removed behind Hearth's back). The finding's text names the request and
its count ("most of it: 10000 x Lap upload-start Refused(404 ...)").

Guarantee: I7 (not settled within 20,000 steps; a sync loop). The
contract's 6.6, rule 9: "It never repeats the request in a loop". By R6
nothing in the folder of a share that left is uploaded anywhere.

### E17. A download repeated for ever

Seed 134 of the quick set: the device reads the content of one file
(`Team/n1.txt`) every fifth step, each read answered, 3,998 times in
20,000 steps, and never puts it in place. Not shrunk. Before it in the
scenario: the device was refused as a client (403), then served again,
and a person renamed the share's `.hearthsync` folder.

Guarantee: I7.

### E18. An engine that reports work for ever and does nothing

Seeds 23 and 50 of the quick set. The device's `step` answers "worked"
20,000 times in a row and in all that time sends no request (seed 23:
four waits at the start; seed 50: nothing after the third answer to its
finish). It never goes idle, so it never waits for Hearth and is never
settled. In seed 50 the device had been answered 202 three times for
the finish of an upload session; in seed 23 another device had just
moved a file the first device also held. Not shrunk.

Guarantee: I7.

### E19. A delete is sent to Hearth while the sync root is replaced

Seed 47 of the quick set (the model's generator): a person deletes
`f3.txt` on the device; the sync root is then replaced by an empty
folder without the marker; in its next step the device sends the delete
of `f3.txt` to Hearth. The person did delete that file, so no data is
wrong here; but the request was sent while the root was not the root,
which the plan forbids whatever the delete came from (3.11: "nothing is
deleted anywhere"). Seed 183: the engine's own I6 function reports a
remote delete in flight while the root is missing.

Guarantee: I6 (the world's judge from the request sent; the engine's own
function).

## Rulings the engine does not follow yet

Each is the ruling's own test, with its outcome written as `expect`
lines where the ruling states one.

- R21 (ignored names filtered from both pictures; no folder delete over
  what is not held). `rulings/r21b`: the web renames a synced file to
  `report.tmp`; the device's `report.txt` should leave through the
  holding area and does not. `r21c`: with an edit not sent, the edit
  should become a new `report.txt`; it is uploaded into the renamed
  entry instead (Hearth's `report.tmp` then holds the edit). `r21d`: the
  folder kept alive by `Thumbs.db` is not listed `KeptForIgnored`.
  `r21e`: a web-made `x.hearthtmp` is not listed. (`r21a`, the device's
  rename into an ignored name, already ends as the ruling says.)
- R22 (a restored server). `rulings/r22-restore-rollback` and
  `rulings/r29-restore-without-new-epochs`: after the restore the device
  holds its newer content and Hearth the older, nothing is listed and
  nothing is done about it (I8). By the ruling both contents are kept,
  one as a conflict copy.
- R24 (the swap window). `nextcloud/permissions/read-only-share`: a
  request is made while a replaced, unsynced content waits under its
  temporary name ((b)). `rulings/r24-window-crash-18` to `-21`: after a
  crash inside the window the restarted engine sends `hello` before the
  content is back at a real name ((d): "before any request").
- R25 (what a settled device sends). `rulings/r25-network-change-at-a-settled-point`:
  told only that the network changed, the device reads `/sync/changes`.
- R37 (a removal behind Hearth's back). `rulings/r37-removed-behind-hearths-back`:
  the file is removed on the storage of a mount that has a trash; the
  feed says `deleted`. The device holds its copy aside, and after the
  holding time empties it: the last copy is gone (I1, the world's judge,
  step 27).

R26 (the abort after a refused finish) is followed already:
`rulings/r26-refused-finish-is-aborted` passes.

## The model on this commit

Not engine faults. The model's author is following the rulings on
another branch; these lines go when that is merged and the adapter
fills the new fields.

- MR24: the model's I2 allows no swap window (R24 does, bounded). Every
  scenario in which a download replaces an unsynced edit ends on the
  model's I2 alone, the world's judge passing: the seven conflict
  scenarios of `nextcloud/` and `regressions/`, and the
  `r24-window-crash` family. In the same family the model has no word
  for a listing `recovered`.
- MR16: ignored names and the engine's own names are outside sync (R14,
  R16) and the model still expects them synced or listed: the six
  scenarios of `names/`.
- MR21: the device renames a synced file into an ignored name; the model
  expects the file under its ignored name on Hearth
  (`rulings/r21a-device-renames-into-an-ignored-name`; the world's judge
  and the scenario's own expectations pass).
- MX: seeds of the quick set whose only findings are the model's, of
  other kinds than I2 (its I8, I1, I10, I7, I12, I3, I11), on scenarios
  with ignored names, conflicts, restores and lost databases. They are
  not split further here: every one of the model's checkers concerned
  is being changed by a ruling (R16, R21, R22, R24, R27), and a seed's
  class can only be told against the model that follows them. Some may
  hide an engine fault that only the model can see, as E5 is.
- MQ2: `rulings/r23-folder-moved-across-storages`: a folder is moved on
  the web into a share and out again under another name. Every side ends
  with the folder at its last place; the model's settled outcome still
  has it in the share. A question for the model's author.

## Questions for the contract

### C1. A backup restored twice gives ids out twice (sections 1.4 and 6.8)

- The text. 1.4: an id the server gave out before a restore "is not
  given to another entry after it". 6.8: making new epochs "moves on
  every sequence that entry ids, mount ids and device ids are made
  from, by 2^32", and the bound stated is that the lost lineage "would
  have had to make more than 2^32 entries between the backup and the
  restore to be reached".
- The case. A backup B holds the sequence at s. Restore B: the sequence
  becomes s + 2^32, and the server gives out s + 2^32, s + 2^32 + 1 and
  so on. Restore the same B again (the first restore did not help, or a
  second fault): the sequence is s again, and new epochs move it to
  s + 2^32 again. The third lineage is given the ids of the second.
- Reading one: 6.8's mechanism is the rule, and 1.4 holds only for one
  restore of any one backup. Then 1.4 and 6.6 rule 9 should say so, and
  a device must expect an id it holds to name another entry after any
  epoch change (it does drop its ids then: R22 part 2; what is left is
  an id held in another mount whose epoch did not change).
- Reading two: 1.4 is the rule. Then what the sequence leaps from must
  be kept where a restore does not reach, as the lineage value is (the
  highest id ever given, or a count of restores, beside the outside
  lineage value), and 6.8 should say "from the highest value any
  lineage reached".
- The simulated server meanwhile: reading two. It leaps from the highest
  id any lineage was given (`Hearth::new_epochs`), so `admin restore`
  never gives an id twice. Ids given twice are produced only by
  `admin restore-by-hand`, in the window 6.8 itself names.

### C2. The order of the checks at a finish with chunks missing (section 10.5)

- The text. "Errors (in the order they are checked, except that the
  target and the conditions are first checked before the chunks are
  joined, as at the start ...)": the table then lists 404 `upload_gone`,
  409 `upload_incomplete`, 422 `hash_mismatch`, 422 `infected`, and the
  target's and conditions' errors.
- The case. A session with chunks missing whose condition no longer
  holds (the file was replaced meanwhile) is asked to finish.
- Reading one: the early check of the target and conditions comes
  before everything but `upload_gone`. The answer is 412, and the
  device plans again and aborts (R26).
- Reading two: the early check comes before the join only; a session
  that cannot be joined yet is told so first. The answer is 409
  `upload_incomplete` with the missing numbers; the device sends them
  and learns of the 412 at its next finish, after sending bytes that
  can no longer be used.
- The simulated server meanwhile: reading one (`upload_finish` checks
  the target and conditions, then the chunks).

## What the observation does not carry

- O1: a listing's reason code. `ProblemView` has a kind and a sentence
  for people. The model's codes say more than the kind (which of
  Hearth's name rules, which read-only case, refused by the device or by
  Hearth), so the model's adapter works the rest out from the world and
  cannot check that the engine's own reason is the right one of its
  kind (the review's finding 11).
- O3: `guarantees::i10_problems_listed` reads a node's id out of the
  sentence of `i8_converged`. It works; a field would not break
  silently.

## The quick set

`hearth-sim quick --model --count 200 --first 0 --shrink 0` on the
engine of main (de5a4c7) with this simulator: 200 seeds (the even ones
from the simulator's generator, the odd ones from the model's), 135,462
engine steps, 43,539 requests, 123 crashes and power cuts, 636 settles.
The model judged 153 runs and had no words for 47. Of 426 numbered
faults armed, 341 happened (a generated scenario arms them blindly; in a
named one every fault must happen).

88 seeds fail. Each is in `crates/sim/quick-expected.txt` with its
finding and its outcome, and CI fails on any other result.

| Class | Seeds | Which |
| --- | --- | --- |
| Engine faults | 36 | E1: 7 35 87 101 157. E6: 41 113 163. E7: 37 107 137. E8: 12 93. E10: 31 92. E12: 20 145. E13: 76 108. E16: 0 8 15 39 40 44 51 57 99 133 172 198. E17: 134. E18: 23 50. E19: 47 183 |
| Rulings the engine does not follow yet | 9 | R22: 9 33 73 177 187. R24: 67 155 173 179 |
| The model on this commit | 43 | MR24 (the model's I2 alone): 17 21 34 49 83 85 91 117 147 165 170 190 193 199. MX (other findings of the model alone): 1 4 26 36 45 53 66 81 96 103 120 121 122 124 126 140 146 151 153 154 156 158 159 166 167 169 185 188 191 |
| The simulator's own faults | 0 | |

How the classes were told, and how far that goes:

- A seed's class is read from its first finding: the judge, the
  guarantee, and what the finding says (the listing's kind, the request
  that loops, the store error). 35 of the 88 were replayed and the end
  of their logs read against their scenarios: 0 8 12 20 40 44 50 76 92
  108 134 172 198 (the simulator's generator) and 7 9 15 23 33 35 39 47
  51 57 73 87 93 99 101 103 133 145 157 177 183 187 (the model's). The
  rest were classed by the same reading of the first finding, not
  replayed one by one.
- E7 is open again by seeds 37, 107 and 137: the engine stops with a
  store error ("name key NameKey("straße") ... already held"). The two
  archived seeds of E7 were shrunk from an earlier simulator and no
  longer reach it; these three do. Not shrunk yet.
- R22 here means: after a restore (or a lost database) the device
  replaces or deletes a file on Hearth for which it holds no agreed
  content (I3 by the world's judge), or ends with its content differing
  from Hearth's and nothing listed (I8). Seeds 73 and 187 were read: a
  restore, then the device's delete or replace of the restored file.
  Seed 9 has both a restore and a lost database, so the cause is one of
  the two.
- A run stops at the first finding of the world's or the engine's
  judge, so a seed listed for one finding may hold others behind it.
- The 43 seeds of the model's alone cannot be split into "the model
  before a ruling" and "an engine fault only the model sees" on this
  commit. That is the work of the second stage, on the merged model.
- No seed ends in a finding traced to the simulator. Fifteen such
  faults were found on the way to this run and fixed (the last section);
  the first run of this set on this branch had 91 failing seeds, among
  them four that were the adapter's (`model[Run]`), one the judge of
  I9's, one a pause the runner left unanswered.

Not run: the merge set (2,000 seeds) and the nightly set. On an engine
that does not follow the rulings yet they would list the same classes
many times over; they belong to the second stage.

Determinism (I13): `hearth-sim determinism --count 50 --model` (each of
50 seeds run twice, both judges): 0 differed. The quick set itself was
run four times in separate processes on the last code: the same 88
seeds, the same outcomes, the same 135,462 engine steps.

## The mutation check

`MUTANT_SEEDS=30 tools/mutants.py` on this branch (the engine of main):
every named scenario (208) and 30 seeds, both judges, each mutant's
outcomes compared with a baseline taken on the unmutated tree (238
scenarios, 68 of them failing there for the reasons above).

| Mutant | Meant for | Verdict | Caught by |
| --- | --- | --- | --- |
| the unmutated engine | | NOT CAUGHT, as it must be | |
| skip-download-hash (a download is put in place unverified) | I5, I4 | CAUGHT AS MEANT | `nextcloud/engine/checksum-validation` and seeds 2, 4, 19, 27: R27's second rule by the world's judge (the synced content became one the disk never held), the world's I5, the engine's I4, the model's I5 |
| drop-conflict-copy (the replaced, unsynced file is held, never made a conflict copy) | I2, I9 | CAUGHT AS MEANT | the world's I2 in six scenarios (`nextcloud/engine/server-mtime-only`, `world/offline-for-a-month`, two of the double-fault family, a seed): content not recorded as synced moved to the holding area |
| ignore-precondition (a 412 on an upload taken as success) | I1, I2, I3, I8 | CAUGHT AS MEANT | the world's I3 in 51 scenarios, every conflict scenario among them (`edit-both-sides`, `edit-three-devices`, `precondition-rediscovery`, ...): a write removed a version the device had not agreed on |
| no-fsync-before-swap (a download renamed into place unflushed) | I4, I1, I8 | CAUGHT AS MEANT | `nextcloud/guards/root-vanishes` and seeds 5, 23: the engine's I4 and the model's I4 (a torn file at a real name after the disk was cut) |
| folder-delete-ignores-412 | I8, I1, I3 | CAUGHT AS MEANT | `nextcloud/deletes/delete-dir-with-new-file`: I8 by the world's comparison and by the model |
| skip-upload-rehash (an upload not compared with the hash taken at rest) | I5 | CAUGHT OTHERWISE in the first run: by I8 alone (`world/file-changes-while-it-is-read`, seed 18: the file never arrives, because Hearth refuses bytes that do not match their announced hash). No judge looked at what the engine announced. One does now: the link compares every upload's announced hash with the bytes handed over (I5, `link::tests::an_upload_announced_with_another_hash_is_found`). Run again with that judge: CAUGHT AS MEANT | the world's I5 in `world/file-changes-while-it-is-read` and seed 18 |
| missing-root-as-empty (a root that cannot be listed read as emptied) | I6 | NOT CAUGHT | nothing: no outcome changes. As the review found, this mutant does no harm: the engine pauses by its other guards (at start-up and in the scan of the root) and sends no delete. It says nothing about the judge of I6 either way. That judge is shown otherwise: by its unit test (`judge::tests::no_delete_is_sent_while_the_root_is_not_there`) and by firing on the real engine in seeds 47 and 183 (E19). A mutant that takes out every guard is owed, on the merged engine |

The first six rows were run on the commit before the link's judge of I5
was added, the row of skip-upload-rehash on the commit with it; that
judge speaks only when an engine announces a hash that is not its
bytes', so it cannot take a catch away from the others.

Three of these were not caught at all at the review (skip-download-hash,
drop-conflict-copy, no-fsync-before-swap); what changed is the judges
(R27's second rule, the world's I2) and that the scenarios written for
them now meet their faults.

Owed on the merged engine: the tool's patches match engine source text
and stop loudly when it no longer applies; the mutant that removes every
root guard; and the two the rulings name (R27: a blind retry with the
refusal's etag; the synced hash set from the feed without a download).

## Closed

- E2 (two folders differing only in case: a child listed `Stuck`):
  closed on ae4c094 for its first scenario; the same listing in another
  scenario is E10.
- E3 (a refused local move left in place): fixed in ae4c094 (R18).
- E4 (the convergence check failing while Hearth's hash is unknown):
  fixed in ae4c094 (R19).
- E9 ("a folder asked for for ever after a lost answer"): not an engine
  fault. The simulated server gave an entry id out twice after a restore
  (the review's finding 1); the lost answer in the scenario was armed
  after the loop had begun. With ids never given twice by a restore
  (R22) the seed settles; it is kept as
  `seeds/restore-then-mkdir-settles.txt`, `status: fixed`.
- J4 (the model's I2 in the middle of a swap): ruled, R24. The world's
  judge follows the ruling; the model's side is MR24 above.
- K1, K2 (the mirror's first runs; the contract's amendment (b)): fixed
  in 9ff9aa8.

## The simulator's own faults, found and fixed

Those of the review (its finding 17: an empty temp file taken for a held
copy of the empty file; an event sent to settled engines; a `confirm`
lost before the pause) are in docs/sim.md with their tests. Found since,
in the first rework of the simulator and in this one, each fixed with a
test:

- A write Hearth refused whose refusal was then lost was logged as
  "carried out, answer lost", and the judge of I3 took its file for
  removed (`judge::tests::a_version_the_device_never_agreed_on_may_not_be_removed`).
- The judge of I3 found the device's synced content by Hearth's path,
  which is not the device's once Hearth renames the file. It goes by the
  entry's id (same test).
- R27's second rule asked that Hearth hold the newly synced content
  now; an upload answered just before a restore failed it. It asks that
  Hearth held it at some moment.
- The judge of I1 could not see an emptied holding-area entry at all: it
  asked the disk about the removed file after the step that removed it
  (`judge::tests::an_emptied_holding_area_entry_must_exist_elsewhere`).
  And it had lost the one exception the plan gives (a trash a person
  emptied themselves).
- A rename across folders needed both folders flushed to survive a
  power cut. A download flushed as the plan's 3.7 asks then vanished at
  a cut, and the engine was blamed for it (I1 by the model, a store
  error, a file "deleted" on Hearth). A rename is durable with the flush
  of the folder it arrives in
  (`disk::tests::a_rename_is_durable_once_the_folder_it_arrives_in_is_flushed`).
- A name clash was judged by the item's name on the device alone; an
  item kept under its old name clashes by the name Hearth gave it.
- R24 (b) was judged after the double fault of (e) too, when nothing
  names the waiting file any more.
- A join Hearth carried out after a 202 was logged without the
  session's condition, and a finish repeated after it as a second write.
- An arriving abort moved its own session's join on by one request
  before it met it (`hearth::tests::an_abort_meeting_a_join_waits_for_its_commit_or_answers_503`).
- The files the corpus calls big were 713 bytes: no "chunked" scenario
  had ever sent a chunk, and their numbered faults fell on nothing. They
  are larger than one request now; E13 and E16 were behind that.
- `run n` did not stand in place of the seed's number before the next
  op, as its documentation said; a named scenario could not say when a
  fault is armed.
- `fault draining` was handed to the model untranslated, and the model's
  reader refused the scenario (four seeds of the quick set ended
  `model[Run]`). It is a refused request to the model, like a 429.
- Two devices that each lost with the same bytes (both held the file
  when their databases were lost) each made their conflict copy, and I9
  called it one losing version copied twice. A losing version is one
  device's (`judge::tests::conflict_copies_are_judged_from_names_and_contents`).
- A listing "the system refused access" was judged by the item's path
  now; an item denied while it lay in a folder that was moved since was
  called untrue. The files under a denied path are remembered by file
  id.
- One `confirm` answered one pause. An act that makes the engine pause
  once per mount or side was left paused at the settled point and
  reported as the scenario's defect. The person's "go on" stands until
  the next settled point; each pause is still checked to be due.
