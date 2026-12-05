# Review of the model's fifth stretch (3523fd6 to 3c02761 on model-fix)

2026-12-05. The tenth review of crates/model, by a reviewer who wrote
none of it and changed none of it. Scope: `git diff 3523fd6 3c02761`
(0edef9f as briefed, then 3e129fc and 3c02761, added by the sync lead
while the review ran), and the lead's added question on `admin refuse`.
Not reviewed, as briefed: crates/model/src/guard.rs and the mass-change
pause. Judged against docs/sync.md, the rulings docs/model.md quotes,
and for the volume without birth times the section "A folder's
identity" of docs/core-design.md on origin/core-fix, read as a
document. Nothing else of the engine's branch, and nothing of
crates/core, was opened.

Probes, beside this file in docs/reviews/2026-12-05-model-delta-3/,
each built as a test file of its own in crates/model/tests:

| Probes | Test file | What |
| --- | --- | --- |
| probes_readings.rs | review10_readings.rs | the readings, the kept rows |
| probes_rights.rs | review10_rights.rs | the 403 rules, the device's own download under a denial |
| probes_mounts.rs | review10_mounts.rs | I3 at a kept mount, one marker, the smaller rules |
| probes_refuse.rs | review10_refuse.rs | one `admin refuse` in a run |

`review10_*_finding_*` are ignored tests that fail on 3c02761 for the
finding's own reason; `review10_*_holds_*` pass there; `*_show_*` print
runs. Five tests of probes_rights.rs are ignored as "unfinished probe":
their setup does not find the request it looks for in the stand-in's
run, so they show nothing and count for nothing. The mutant scripts are
mutants_readings.py and mutants_mounts.py. Logs are in the reviewer's
worktree, `.work/logs/` (not in the repository). Each log's first line
is its command. A log prefixed a-, b- or c- is from one of the three
parts the review ran side by side.

## Summary

| # | Kind | What |
| --- | --- | --- |
| 1 | Blocking, false green | `nfs`: another mount's old place lends its known names. In a share's folder made again with a name of a mount that once stood there, the person's file goes into the share and the share's file is deleted |
| 2 | Must fix, false green | `nfs`: a home folder at a mount's old place is read as "made again". It is deleted on Hearth and made anew, unasked |
| 3 | Must fix, false green | an entry inside a folder the device cannot hold may be taken away once the device drops its synced rows |
| 4 | Must fix, false green | case (b): a home file moved through the share's folder and back out goes into the share (`earlier_places` by path) |
| 5 | Must fix, false green | the ninth review's finding 9 comes back by the same path-only `earlier_places`: a never-synced file takes a copy's name and is sent |
| 6 | Must fix, false green | a crossing at the edge of a share whose rights a device holds otherwise ends the exact check of every mount in the window: a person's rename in another share undone, unsent, passes |
| 7 | Must fix, false green, older than the range | one `admin refuse` of an unrelated path ends the exact outcome for the whole run: a person's rename undone, unsent, passes |
| 8 | Should fix, false red | a 403 write that the person took back is still owed at the settled point |
| 9 | Should fix | the device's "own write" under a denial also takes a file the engine put back from its temporary place, and survives a lost database |
| 10 to 16 | Notes | the two reading guards; `outside_sync`; a departed folder moved away and back; the listing after another code; the changed tests and the docs; mutants no test notices |

## Findings

### 1. Blocking: another mount's old place lends its known names (`nfs`)

crates/model/src/readings.rs:147-153 (`mount_folders`, c2ef67d). Every
earlier place a mount had on Hearth where the disk now has a folder is
given that mount's known names, whatever folder stands there now.

    shares Team (holds a) and Club (holds k); Lap synced
    admin mount-move "Team" "Crew" / settle
    admin mount-move "Club" "Team" / settle        (Lap follows both)
    fault "Lap" offline
    "Lap" delete "Team" / "Lap" mkdir "Team" / "Lap" create "Team/a" c9
    fault "Lap" online / settle

`a` is a name of Crew's, never of Club's. By the plan the folder made
again under Club's place holds only a new name, so it is the person's
(limit 3, and the exact reading). The model gives it limit 2's reading
through Crew's names. A device that uploads the person's `Team/a` into
Club and sends `DeleteFile` for Club's `Team/k` gets 0 findings on
`nfs` and 6 on ext4 (three I3, two I10, one I1). The person's content
goes into a share they did not put it in, and the share's file is
deleted for everyone. The same run passes at 3523fd6 too, through the
ninth review's finding 1, so that finding is closed only for a mount's
own names. This is a second way back into it.

A folder at an earlier place of mount M should carry M's names only
where it is the folder the device knows as M's (`known_folders`), or
not be offered at all.

`review10_readings_finding_1_another_mounts_old_place_lends_no_known_names`.
Logs: a-r4.log, a-r8-3c02761.log, a-r9-old-3523fd6-f1f2.log.

### 2. Must fix: a home folder at a mount's old place is read as made again (`nfs`)

The same lines. Hearth moves the mount `Team` to `Crew` and Lap carries
the move out. The person then makes a home folder `Team` holding `x`
(c7), which is synced into home. Offline they create `Team/y`. The
model gives this home folder limit 3's reading ("made again") through
Crew's names. The document says a folder that is not a synced mount's
folder is the known one by its number.

A device that sends `DeleteFolder Team`, then `Mkdir`, then CreateFile
`x` and CreateFile `y`, gets 0 findings on `nfs` and 1 on ext4 (I1, "a
folder deleted that its person did not delete"). The home folder's
entry and `x`'s are deleted unasked and made anew. At 3523fd6 the run
is reported, so this is new in the range. (The stand-in's own run of
the made-again acts hits I11, because it uploads `x` twice; that upload
was taken out to build this device.)

`review10_readings_finding_2_a_home_folder_at_a_mounts_old_place_is_not_made_again`.
Logs: a-r3.log, a-r4.log, a-r8-3c02761.log, a-r9-old-3523fd6-f1f2.log.

### 3. Must fix: an entry in a folder the device cannot hold, taken away with its rows dropped

crates/model/src/check.rs:804 (`check_kept_out_of_unheld_folders`).
The rule now looks only at the synced rows the device holds now (seed
20711), not at the rows it has ever had. In the eighth review's note-6
scene (FAT; the web moves `g` into `what?`), a device takes `g` and
`g/k.txt` off its disk, drops its synced rows of both, and keeps only
`what?` listed: 0 findings at 0edef9f and at 3c02761. With the rows
kept it gets 3 findings, so dropping the rows is the whole escape. At
3523fd6 the run is reported (two I8, "stays at its synced place").

No bytes are lost, since Hearth keeps them. But the device deletes on
its own disk, unasked, what the ruling says stays. Keep "ever had a
row" except after a lost database or a lost base, which is the case
seed 20711 needed. The two parts found this separately.

`review10_readings_finding_3_an_item_kept_out_of_an_unheld_folder_stays_with_its_row_dropped`,
`review10_mounts_finding_2_an_unheld_folders_entry_stays_when_its_rows_are_dropped`.
Logs: a-r6.log, a-r7-old-3523fd6.log, c-probe-05.log, c-probe-06.log,
probes-3c02761.log.

### 4. Must fix: case (b), a home file moved through the share's folder and back out goes into the share

crates/model/src/check.rs:942-951 (the move arm of
`from_the_mounts_own_folder`), with crates/model/src/listing.rs:1152
(`History::earlier_places`), which follows renames back by path alone.

    case (b): Team synced on Desk; admin mount-move "Team" "n5" onto the person's n5
    offline: "Desk" rename "d2/n2" "Team/n2"
             "Desk" rename "Team/n2" "d2/z"
             "Desk" create "Team/n2" c99

The model's own outcome is right: `Move d2/n2 -> d2/z`, and a new
`n5/n2`. A device that reads the acts as "moved in and edited, and a
new `d2/z`" sends `Replace d2/n2` (c99), then `Move d2/n2 -> n5/n2`,
then an upload creating `d2/z` (c4). The home entry is now in the
share, and the share's kept versions hold its old content c4. 0
findings.

The new file at `Team/n2` inherits `d2/n2` as an earlier place,
although the function's own text says "never a place of another item".
The same misreading in a share synced at its own place (no case (b))
also gets 0 findings, so the exact outcome does not tell the entries
apart either; that part is older than the range. What the range adds is
the move arm that accepts the move.

`review10_mounts_finding_1_a_home_file_moved_through_the_shares_folder_stays_out_of_the_share`.
Logs: c-probe-03.log (the model's outcome), c-probe-04.log,
c-probe-06.log, probes-3c02761.log.

### 5. Must fix: the ninth review's finding 9 comes back through `earlier_places`

crates/model/src/check.rs:6618 on (`took_its_copys_name`, `held_entry`).

    HELD_DELETE_AND_RECREATE (the web deletes and remakes d2/n2)
    offline: "Desk" rename "d2/n2" "n5/n2"
             "Desk" rename "n5/n2" "n5/m"      (the held file, unedited)
             "Desk" create "n5/n2" c9         (the person's own, never synced)

A device that reads this as "the held file edited at `n5/n2`, and a new
`n5/m`" renames the person's never-synced `n5/n2` to a conflict copy's
name and sends c9 into home as the copy: 0 findings. A file in a folder
listed `mount_place_taken`, which must be left as it is, is renamed and
its content sent. That is the ninth review's finding 9's run again, by
another path. The fix of findings 4 and 5 is one: `earlier_places` must
follow an item by its identity, not by a path a later item takes.

`review10_mounts_finding_3_a_new_file_where_a_held_file_passed_does_not_take_a_copys_name`.
Logs: c-probe-06.log, probes-3c02761.log.

### 6. Must fix: a crossing at one share's edge ends the exact check of every mount

crates/model/src/outcome.rs:3010 (`Window::exact_beside_rights_unread`)
and its use in `exact_windows`. When a device holds some mount's rights
otherwise than Hearth, any rename across that mount's edge makes the
whole window inexact, for every mount, not just for that one.

    mounts Team (rights 31, never changed) and Club
    offline: "Lap" rename "Team/f" "Team/g"
    admin share-perms "Club" 15
    web rename "Club/c" "c" / web rename "c" "Club/c"
    online

A device that moves `Team/g` back to `Team/f` on its disk and sends
nothing gets 0 findings. Without the crossing it gets 4, and without
the rights change 4. This is the ninth review's finding 4 (a) again,
through another share. A crossing should set aside only the two places
it joins (or the mount whose rights are unread), as `refused_places`
does.

`review10_rights_finding_3_an_undo_in_another_mount_is_judged_whatever_crossed_a_share_with_rights_unread`
(its twin, `review10_rights_holds_the_undo_without_the_crossing_or_the_rights_change_is_reported`,
passes). Logs: b-probes-1.log (0edef9f), probes-3c02761.log.

### 7. Must fix, older than the range: one `admin refuse` ends the exact outcome for the run

crates/model/src/outcome.rs:3082 and 3152 (`blocked_ever`). An `admin
refuse` turns off every later exact window, and so do `e2ee-required
on`, `deny`, `deny-end`, `no-trash`, `in-use` and `in-use-end`. The
generator draws all of them (crates/model/src/generate.rs:795, 1161,
1190, 1197, 1213), so in that share of the property runs everything
after the first such step is judged by the general statements only.

What only the exact outcome catches, measured by a model mutant that
starts `blocked_ever` true (mut-exact-off.log, at 3c02761): of the
stand-in's mutants, only `BaseAtCurrentPlace` goes unreported (56 of 57
are still caught). Of the regressions, 6 of 676 fail, and every one is
a person's act undone or a side left behind (`review9_finding_4_*`,
`ruling_403_companion_*undo*`, `sim_e46_companion_*`,
`plan_ruling_companion_a_kept_creates_*`, `seed_11305_*`,
`seed_286_companion_*`).

The runs, each with `admin refuse "zz-unrelated" virus` as the first
step, and without it:

| Wrong run | Without the refusal | With it |
| --- | --- | --- |
| Lap's person renames `Team/f` to `Team/g`; Lap moves it back and sends nothing | 4 (I7) | 0 |
| `BaseAtCurrentPlace`: a new file renamed into `D` after a lost answer, put back at `big.bin` on two devices and on Hearth | 6 (I7) | 0 |
| Hearth's new file never brought down, nothing listed | 2 | 1 (I8) |
| A file nobody deleted taken off the disk and deleted on Hearth | 3 | 1 (I1) |

So, with one refusal anywhere in the run, a device may undo any move of
a person's that it had the right to send, and pass. In these runs, lost
content and sides left apart stay caught by I1 and I8. The stand-in's
own runs of the same scenes with the refusal give 0 findings, so the
probe is no false red.

The exact outcome can be kept beside a refusal. The 403 work already
shows how: set aside only what the refused (or denied, or in-use) path
touches, the item and what is below it, in every later window, and
make a window inexact only where a rename crosses that edge. The e2ee
policy can be set aside by the mounts it binds. A trash taken away is a
whole-device condition, so that device's windows may stay inexact.
Severity: must fix. The false green is an act undone, not bytes lost.

`review10_refuse_finding_one_unrelated_refusal_lets_each_wrong_run_pass`,
`review10_refuse_holds_each_wrong_run_is_reported_without_a_refusal`.
Logs: refuse-3c02761.log, mut-exact-off.log.

### 8. Should fix, false red: a 403 write that the person took back is still owed

crates/model/src/check.rs:645 (`refusals_owed`), with the refusal
record in crates/model/src/listing.rs (`rights_refusals`). That record
ends only with a mounts answer or an answered request at the place. A
person's act never ends it.

The run: a write is refused 403 against the rights the device holds,
and the mounts read confirms those rights. The person then takes the
act back on the device (renames `Team/g` back to `Team/f`, or edits
`Team/x` back to c1). Nothing is left to send, and the device settles.
That device is right, and it gets 1 finding (I10, "at a settled point
the refusal is still confirmed"), for the move and for the edit alike.

`review10_rights_finding_2_a_write_its_person_took_back_is_owed_no_more`.
Logs: b-probes-1.log, probes-3c02761.log.

### 9. Should fix: the device's "own write" is wider than the ruling

crates/model/src/check.rs:3997 (`EngineWritten`). The lead's ruling on
seed 21844: "a row may take up content the device ITSELF downloaded and
wrote in this run". The rule's test is that the content came from the
engine's temporary places and was held nowhere else on the disk before.
Two runs show the rule taking more than that:

- A file the engine put back from its temporary place, which is not a
  download, counts as the engine's own. With the put-back, the I3 "(the
  disk refuses to read it)" is not reported; without it, it is
  (`unswap=true: 2 violations` against `unswap=false: 3`).
- The mark survives a lost database. Built as the ruling's unread-file
  scene, with Lap's download through the temporary place and then the
  database lost, the I3 is not reported. Built with the stand-in's
  one-step write, it is. So the regression companion
  `ruling_unread_companion_the_entry_taken_for_the_files_own_is_reported`
  holds only because the stand-in writes in one step.

The rule's own comment says "no file the engine moved or put back".
Neither run as built is a false green: each is still reported by
other guarantees (I1 and I10, or I7). No run was built in which this
rule alone lets loss pass. In the model the disk does hold the content
the row records.

`review10_rights_finding_6_a_file_put_back_from_the_temporary_place_is_not_the_engines_download`,
`review10_rights_finding_6_a_lost_database_forgets_what_the_engine_wrote`
(each fails on its I3 assertion), and
`review10_rights_holds_the_same_without_the_temporary_place_is_reported`.
Logs: b-probes-1.log, probes-3c02761.log.

## Notes

10. The two reading guards (3e129fc). In an exact window, both
    `reading-crossing-allowed` and `reading-of-any-folder-kind-at-the-end`
    are redundant: the retelling they stop is itself reported, by I7
    (or I4). They matter only after an `admin refuse`, that is, through
    finding 7. The author's two new tests each fail under their mutant,
    in their refusal case only. The review's own runs of the same kind
    (a mount's folder deleted, or a file put at its place, then the
    share's files deleted; a known file moved out; a home file moved in)
    stay reported under each mutant. Logs:
    a-mut-reading-of-any-folder-kind-at-the-end.log,
    a-mut-reading-crossing-allowed.log,
    a-mut-reading-crossing-only-allowed.log.
11. 3c02761's filter on `held`. `outside_sync`
    (crates/model/src/check.rs:5045) is the default ignore list plus
    the engine's own names. Names Hearth refuses, names too long and
    case clashes are not in it. So it is no wider than the document's
    "what sync leaves alone".
    - A mount's folder made again holding only `x.tmp`, `~$plan.docx`
      or `x.hearthtmp` may be read as emptied: the share's files are
      deleted on `nfs` (0 findings; 6 on ext4). That is limit 1 as
      written.
    - Made again holding only `.htaccess` (a name Hearth refuses) or
      `Thumbs.DB` (the ignore rules are case-exact): reported on `nfs`
      (`review10_readings_holds_a_name_sync_does_not_ignore_counts_as_held`).
    - An ignored name equal to a known name cannot be built, because
      synced rows never hold an ignored name.
    - Log: a-r8-3c02761.log.
12. A departed share's folder that its person renames away and back
    (`Team` to `T2` to `Team`) is read as removed, because the rename is
    kept in `person_removals` (crates/model/src/listing.rs:675 and
    :1388). A device that keeps the leftover listed `no_longer_shared`
    is reported (I10). This is a false red: the ruling says "a folder
    made after the leftover was removed", and a folder moved back is not
    one. The lead should say which is meant. Read only, not run:
    `left_at` is keyed by Hearth's place, so where the device's folder
    is elsewhere `left` falls back to 0, and any removal ever made at or
    above that place counts.
    `review10_mounts_show_a_departed_folder_moved_away_and_back`; log
    c-probe-06.log.
13. The 403 rules, two runs that count for nothing as findings:
    - An edit refused 403, then sent again and answered 412, 409 or 507,
      then listed `refused:<code>` and left: 0 findings. The run's 412
      has no web change behind it, so Hearth would not give it. The
      listing rule ("the code the device was last told") is older than
      the range; the range adds the route, since any answered request
      now ends a refusal.
    - A rename inside a folder whose move was refused, undone unsent,
      passes (`review10_rights_finding_5_a_rename_inside_a_refused_folder_move_is_not_undone`).
      Its second 403 comes while Hearth's rights are 31, which Hearth
      would not answer (the ninth review's companion probe uses the same
      answer).
    The realistic versions (`*_finding_5_a_rename_inside_a_folder_whose_move_was_refused_once_*`,
    `*_finding_7_*`) are marked unfinished.
    What held: a move left half-way after only its source is answered
    is reported (`review10_rights_finding_1_*` passes), and so is an
    undo hidden behind another device's unread rights
    (`review10_rights_finding_4_*` passes; 5 findings).
14. The tests and the docs.
    - The range changes the assertions of three older tests, not 18:
      `sim_43_a_conflict_copy_of_a_conflict_copy_is_reported` (the
      helper now names the original), `sim_43_companion_*` (one marker,
      as ruled; a two-marker copy after a typed name still passes I9,
      and only the absence of I9 is asserted), and
      `nfs_a_mounts_folder_made_again_may_be_read_as_the_known_one` (now
      limit 2, as ruled). The helper `told_on` now lets admin steps into
      the acts' block. Each change is a ruling's, and a companion still
      reports the old wrong behaviour: `review9_finding_1_*`,
      `review9_finding_5_*`.
    - `seed_21844` puts the denial BEFORE the engine's write. The
      ruling speaks of a read refused after it, and
      docs/model-needs.md says a denied path takes no write. The model
      has no check against an engine write into a denied path.
    - docs/model.md's E36 text (around line 2892) still asks for a
      folder "that had known children". The code dropped that condition
      in c2ef67d (an empty folder moved also reads as made anew).
    - docs/progress.md gives no count of the regressions at the head.
      They are 673 at 0edef9f and 676 at 3c02761.
15. Mutants that no test notices (each run against the regressions and
    review9 suites; logs `.work/logs/c-mut-<name>.log`):
    - known-any-place: case (b)'s known folder taken whether or not it
      is on the disk;
    - no-strip-in-copy-of: `is_conflict_copy_of` without taking the
      markers off;
    - left-here-removals-ignored: `person_removals` ignored in
      `departed_folder`;
    - i9-person-names-every-rename: noticed only by the probe
      `review9_finding_5_a_copy_a_person_moved_*`, by no regression.
    Noticed: known-arm-off, move-earlier-places-dropped,
    no-strip-in-conflict-name, copys-name-came-down-dropped,
    departed-removals-ignored, kept-out-any-entry,
    in-use-named-end-off-check.
16. Read only: `known_folders_of(...).find(...)` takes the first known
    folder. No run with two known folders for one mount was built.

## The earlier review's findings

| Finding of 2026-12-05-model-delta-2.md | State at 3c02761 |
| --- | --- |
| 1, a mount's folder made again with only new names | closed for its run; open through another mount's names (finding 1 here) |
| 2, case (b)'s move arm | closed for its run; open through a path-only `earlier_places` (finding 4) |
| 3, a 403 left listed under its code | closed (its probes pass); a false red added (finding 8) |
| 4, an undo unsent after a rights change | closed for its runs; open through a crossing in another share (finding 6) and after any `admin refuse` (finding 7) |
| 5, I9 and the copy of a copy | closed; two conflicts in a round give one-marker copies, and a second copy of one losing version is reported (`review10_mounts_holds_*`) |
| 6, a 507 of hours ago | closed (its probe passes); the retry clock across an offline spell not tried |
| 7, a folder made after the leftover was removed | closed; a folder moved away and back is now read as removed (note 12) |
| 8, the inversion at the look | closed (its probe passes) |
| 9, a never-synced file takes a copy's name | closed for its run; open through `earlier_places` (finding 5) |
| notes 10 to 17 | 10 answered in progress.md, and the two guards are needed only after a refusal (note 10, finding 7); 13's mutants: see note 15 |

## What ran (debug, the sync test machine)

- Suites at 0edef9f: lib 110, decision_table 92, mutants 57, properties
  2, regressions 673, replay 1, review9 38, rulings 34, all passing
  (suites-0edef9f.log).
- Suites at 3c02761 with this review's probes: lib 110, decision_table
  92, mutants 57, properties 2, regressions 676, replay 1, review9 38,
  rulings 34, review10_mounts 8, review10_readings 10, review10_refuse
  2, all passing (suites-3c02761.log). In that run review10_rights had
  three unfinished probes failing in setup; they are marked ignored
  since.
- Every probe at 3c02761 with the ignored ones (probes-3c02761.log). The
  finding tests of findings 1 to 9 fail, each for its own reason. So do
  `review10_rights_finding_5_a_rename_inside_a_refused_folder_move_*`
  (note 13) and the five unfinished probes. Every `holds` test passes.
- Mutants: the model mutant exact-off (finding 7), the readings' two
  guards and a crossing-only variant (note 10), and eleven mutants on
  the mounts' rules (note 15).

## What was not checked

- The mutants of the readings' new rules (limits 1, 2 and 5 each off,
  the earlier places off or for any identity, the known child at the
  look, `follow`, a departed leftover with no known names) and of the
  403 and own-write rules (16 written in b-mutants.py, none run): the
  test machine was full. `copys-name-held-entry-dropped` and
  `in-use-named-end-off-listing` were stopped unfinished.
  `limit-any-names` was aborted.
- An empty departed leftover made again, which gets limit 5's reading
  by analogy and is not written for leftovers; inversions with several
  renames; a mount below a folder; a crash or a lost database inside a
  window.
- The 403 rules: an undo through a third name with a person's act in
  between; false reds from a crash, an absent root or failed requests
  after a 403; the quota retry clock across an offline spell; a denial
  ended and started again.
- I3 at a kept mount for copies and edits from another mount, and the
  rows-follow arm under a wrong run (read and mutated only).
- The release suites, the proof of record, clippy and fmt.
