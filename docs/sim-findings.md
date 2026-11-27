# What the simulator found

Every problem the simulator found, with the scenario that shows it and
where it stands. Observable behaviour only: what a person, the disk or
Hearth would see, never how the engine decided (the reference model's
author reads this page).

Each finding has an id that the lists of expected failures use
(`crates/sim/scenarios/known-failures.txt`,
`crates/sim/quick-expected.txt`, an archived seed's `# outcome:`). By
cause: E an engine fault; R a ruling the engine does not follow yet; M
the reference model or its adapter; C a question for the contract; O
something the observation does not carry. The simulator's own faults
are fixed, never listed (last section).

Replay a named scenario with `hearth-sim replay
crates/sim/scenarios/<name>.txt` (a generated one by its name, `hearth-sim
replay races/upload-edit-12`), a seed of a set with `hearth-sim seeds
<n>`; add `--model` for the second judge; all through `ci/cargo.sh run -p
hearth-sync-sim --features model --release --`.

What ran: branch sim-fix, the engine of core-fix through 9b41be7 and the
model of model-3 (c48af85). The generator changed on this branch (races,
roots read while gone, restores never found, small pages), so a seed
number of the quick set is not the scenario it was on 6a7efbc, and the
quick set's classes below are this tree's own.

## On 6a7efbc, as the review's replays showed (N1)

What the page said of four findings on 6a7efbc did not match the
replays; this is what the replays show, from the review
(docs/reviews/2026-11-27-sim.md, N1):

- E6. Seeds 41, 113, 163 stop at the first settled point after `admin
  share-leave "Team"`, the share's folder (and in 41 and 113 every file
  in it) listed `NotSelected`, "in a mount not synced"; in 113 the
  share's return is never reached. No run on 6a7efbc showed a share that
  comes back and is never synced again. What they show is a wrong kind
  against R6 (listed once as `no_longer_shared`) and, in 41 and 113, one
  listing per file.
- E7. Open, not "not reproduced": seeds 37, 107 and 137 each end
  `run[Run]`, the engine stopped by `Store(Constraint("name key
  NameKey("straße") ... already held"))`. The two archived E7 seeds pass.
- E16. A request answered 404 sent again for ever, reached by ordinary
  use: in all twelve seeds (0 8 15 39 40 44 51 57 99 133 172 198) the
  looping request's path was deleted or replaced by a folder while a
  device held an edit of it: by `web delete` (0, 39, 51, 57, 133), by
  `web retype` (8, 15, 40, 172, 198), by another device's delete (44,
  99). None has a share leaving, a restore or a backend act.
- E17. Seed 134 ends at step 5,102 by the loop proof, 1,005 reads of
  `Team/n1.txt` from step 107. Before it: a FAT device whose root
  vanishes and comes back, `bitrot 1`, `drop 5` (the first read fails at
  step 96), and another device's `change-during-read` of the same file.
  The refused client and the renamed `.hearthsync` belong to seed 50
  (E18).

## On this tree: the named corpus

305 named scenarios (the 208 of before, `races/` (15), two race
families (80), `regressions/sim-name-clash-file-against-folder`,
`rulings/r22-restore-unseen`). The failures by cause (each line in
known-failures.txt):

- E13 (engine): `world/upload-altered-in-flight`, one chunk altered in
  flight leaves the file unsent (I8 by the world).
- R21 (engine, ruling not followed): `rulings/r21c-...-edit-not-sent`
  (the model sees the ignored `report.tmp` uploaded), `rulings/r21e-
  engine-names` (the model's I1).
- R37 (engine, ruling not followed): `rulings/r37-removed-behind-
  hearths-back` (the model's I7).
- R52 (engine and model, ruling not built on either branch yet): the
  `rulings/r24-window-double-fault` family (24: the holding area emptied
  after the settled point, a held entry listed `recovered`, I12 and I7
  by the model) and `world/holding-area-after-the-holding-time`,
  `world/holding-area-without-a-trash` (I7 by the model). R52 removes
  the holding area; these go with it.
- MI3 (the model or its adapter; not decided): nine scenarios end on
  the model's I3 alone ("content which this request removes from Hearth
  to be the device's synced content"), the world's I3, which judges the
  same writes by entry id against the observation from before the step,
  passing: `conflict-copy-syncs-and-is-edited`, `edit-three-devices`,
  `long-paths`, `database-deleted`, `zero-byte-files`,
  `sync-loop-clock-skew`, `r22-restore-rollback`,
  `r29-restore-without-new-epochs`, `races/upload-edit-12`. In
  `zero-byte-files` the device's replace of `empty` (c1 by c0) is
  conditioned on the etag of c1, which it had downloaded; the model's
  snapshot before the request already shows the base c0. On core-fix the
  base is written in the step of the request; whether the trace must
  carry the state between them (the adapter) or the model must read
  the base from before the step (the model) is the question for the
  model's author.
- MR16 (the model): the five `names/from-*-to-hearth` scenarios
  (ignored and engine names, R14, R16).
- MQ3 (the model; not examined): `rulings/r30-owner-renames-a-shared-top`
  ends on the model's I7 alone; the world's judges pass.

Gone from the list on this tree (they pass with every judge): E1, E5,
E10, E15, E16 in the named corpus, R22, R24 and R25 there, and
`rulings/r23-folder-moved-across-storages` (N33, below).

### N33: r23 on this tree

With every act now required (N25), `rulings/r23-folder-moved-across-
storages` passes with every judge, its acts all carried out: the web's move of `d` into `Team` is followed by both
devices, the later `web edit "Team/d/a.txt" c4` and `web rename "Team/d"
"back"` are carried out, and every side ends with `back` and its
contents. The reversal the review replayed (both devices putting `d`
back in home and deleting `Team/d`) was main's engine at 6a7efbc, an
engine fault of the E5 kind; it does not happen on core-fix. Nothing to
send to the lead for it; the scenario stays as its regression.

## On this tree: races (N35)

The race scenarios and families pass on core-fix, but for
`races/upload-edit-12` (MI3 above). Two mutants: `local-delete-unchecked`
(the look at the disk before a local removal taken out) is caught by the
world's I2 in `races/edit-before-local-delete`, `remake-before-local-
delete` and `remake-before-folder-delete`. `base-at-current-place` (the
kill stage's fault, a new file's base at its present place) is caught by
one scenario only, and by its `expect` lines only:

- Not by the families (run: the 80 of `races/upload-*` and
  `races/download-*` on the mutant end as on the unmutated tree). A
  rename during the session's chunks is read as missing and the upload
  starts again under the new name. A rename just before the finish
  (`races/upload-rename-12`) does not meet it either: the finish runs in
  the same step, before the watcher's word, with the local row still at
  the planned place, so the base is the planned place on both engines.
- The fault needs the finish's answer to come after the scan has seen
  the rename: a finish answered 202, or its answer lost, or the process
  stopped after Hearth joined (the kill stage's case).
  `races/rename-before-finish-answer-lost` arms the race before the
  finish and loses the finish's answer; the repeated finish answers with
  the entry while the local row is at the new name. On core-fix (through
  67ef797) the rename is then sent (`move`) and every side ends with the
  new name. On the mutant the person's rename is undone and every side
  ends with `big.bin`.
- What sees it: the scenario's `expect` lines (`expect[Run]`). The
  world's judges and the model both pass the mutant's run. The undone
  rename converges, so I8 holds, and the model reads the base from the
  engine's snapshot, where the mutant's base makes Hearth's place look
  like a move made on Hearth. A world rule that the engine moves a local
  item only to follow a move made on Hearth by somebody else (with R18's
  rollback and concurrent moves as its exceptions) would see it without
  an `expect`; it is owed, with N33's rule of the same kind. The
  model's side is a question for the model's author (sent with MI3).
- Found on the way: on core-fix before 14f384a (the tree at 9b41be7)
  the same scenario fails on the unmutated engine. After the lost answer
  the engine takes its own upload for a new file of Hearth's, downloads
  it beside the renamed one and uploads the renamed file again: Hearth
  and both devices end with `c28` twice (the model's I9). That is the
  kill stage's F1, fixed by 14f384a and 8e53e76; the scenario is its
  regression too.

## On this tree: the quick set

`quick --model --count 200 --first 0 --shrink 0`: 200 seeds, 71,972
engine steps, 27,578 requests, 108 crashes, 708 settles; 103 failed; the
model judged 165 and had no words for 35; 453 numbered faults armed, 372
happened. Determinism: 30 seeds twice, 0 differed. By cause
(quick-expected.txt):

- MI3, 78 seeds: the model's I3 alone (as in the named corpus).
- MX, 5 seeds (9 33 60 74 169): the model's other checkers alone; not
  classed.
- Not yet classed on this tree, each with what the run shows (ids `U-`,
  by the first finding not the model's). Candidates for the engine, to
  be shrunk and replayed before they are sent as faults:
  - U-run-Run (27, 158, 173): the engine stops, `Store(Constraint("dirty
    mark on missing nN"))`.
  - U-I6-Engine (183): a delete in flight while the root is missing
    (E19's kind).
  - U-I9-World (41): a conflict copy of a conflict copy on Hearth.
  - U-I8-Engine (103, 125), U-I8-World (50, 67): not converged.
  - U-I7-World (177): a loop, `read d1/f8.txt` refused 412 a thousand
    times; (65, 179): `changes` sent at a settled point.
  - U-I10-World (3, 8, 31, 43, 57): untrue listings (31: `Stuck`, E10's
    kind; 3: a `NameClash` the judge finds no other item for, which may
    be this branch's judge (N2) or the engine).
  - U-scenario-Run (20, 119, 147): a mass-change pause at the settled
    point that the generated scenario does not confirm (the generator
    or core-fix's count across passes; open).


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
