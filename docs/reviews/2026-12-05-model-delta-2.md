# Review of the model's fourth stretch (0ba826b to 3523fd6 on model-fix)

2026-12-05. The ninth review of crates/model, by a reviewer who wrote
none of it and changed none of it. Scope: `git diff 0ba826b b7d62d4`.
The head was 2d15e0e when the review began and moved twice while it
ran: by three commits to d2e8cc7 (8c07b4a, cdbecaf, d2e8cc7: the eighth
review's notes, a denied path in the unread file's rule, E36's
inversion as a third reading), then by b7d62d4 (point 3's copy on the
device side, a held delete-and-recreate), then by 3523fd6 (MQ12: an
approval is bound by another's change from the moment the device hears
of it). This branch holds 3523fd6, the head at 05:45 on 2026-12-05
(merged, nothing else changed). Reviewed by runs: to b7d62d4. Of
3523fd6: its rule was read and broken once (below), the suites and
every probe were run on it, and no wrong run was built against it
(note 17). Findings 1 to 7 were found at 2d15e0e, finding 8 is of
d2e8cc7, finding 9 of b7d62d4; all were run again at 3523fd6. Line
numbers are as at d2e8cc7 unless said.
Judged against docs/sync.md, the lead's rulings as docs/model.md quotes
them, and, for the volume without birth times, the section "A folder's
identity" of docs/core-design.md on core-fix (0626390), read as a
document; nothing else of the engine's branch and nothing of
crates/core was opened.

Probes: docs/reviews/2026-12-05-model-delta-2/probes.rs, built as
crates/model/tests/review9.rs (which includes it). `review9_show_*`
print runs; `review9_finding_*` are ignored tests that fail on 3523fd6
(twelve, each run and seen failing for its own reason; the first ten
on 2d15e0e as well, the eleventh on d2e8cc7); `review9_holds_*` pass
(five).
All runs on the test machine; the logs are in the reviewer's worktree,
`.work/logs/` and `.work/mut/logs/` (not in the repository).

## Summary

| # | Kind | What |
| --- | --- | --- |
| 1 | Blocking, false green | `nfs`: a mount's folder made again with only new names is accepted as the known folder: the share's files deleted, the person's file sent into the share, 0 findings. Not one of the five limits |
| 2 | Blocking, false green | case (b): a home file nobody moved is moved into the share at the name of a file the mount's folder holds, and is gone from home: 0 findings |
| 3 | Must fix, false green | the 403 rules bite only on `read_only_*`: an edit or a move refused once, never read again, listed `refused:no_permission` and left for good: 0 findings |
| 4 | Must fix, false green | a person's rename that the rights allow, undone and never sent, passes in every run that holds a `share-perms` step (any share, any rights); the new undo rule sees only a one-step undo after a recorded 403 |
| 5 | Must fix | I9: the model's own settled outcome for a conflict on a conflict copy is a copy of a copy; I9 reports it and I7 reports every other name, so no engine passes; after a person moves the copy, the copy of a copy passes |
| 6 | Should fix | the eighth review's finding 2 by time: a 507 hours old, nothing retried since, still makes a quota listing true |
| 7 | Must fix, false green, not of this range | ext4: a folder made after a departed share's leftover was removed is listed `no_longer_shared` and merged into the returning share: 0 findings |
| 8 | Must fix, false green | `nfs`, of d2e8cc7: the inversion's reading is given by the disk at the moment of the rename, not at the look: a folder renamed with its known child back inside it at the look, deleted on Hearth and made anew, passes |
| 9 | Must fix, false green | of b7d62d4: any file in a folder listed `mount_place_taken` may take a conflict copy's name where Hearth holds a copy of that content anywhere: the person's own never-synced file renamed and sent to home, 0 findings |
| 10 to 17 | Notes | the readings' edges; what the 403 state leaves open; tests that do not pin; the documents |

## Findings

### 1. Blocking: on `nfs` a mount's folder made again with only new names passes as the known folder

crates/model/src/readings.rs:260 (`reading`):

    let new_acts = if deleted {
        // Made again: read as the known folder, its content changed.
        same_folder_acts(&s0, &s1)

Every window in which the person deleted the mount's folder and a
folder stands at its name at the end gets the reading "the known
folder, its content changed", whatever the new folder holds. The
document of record gives that reading to three disks: the folder made
again empty (limit 1), with an entry under a name the mount had (limit
2; limit 4 for a departed share's leftover), and the folder of a mount
synced empty (limit 5). Of the fourth disk it says, for a volume
without birth times as for any other: "made again with only new items
it is the person's (`mount_root_missing`, `mount_place_taken`, nothing
sent, nothing deleted on Hearth)", and "a folder made again with only
new items never passes the look".

    device "Lap" nfs +0
    mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
    web create "Team/a" c1 / "Team/b" c2 / "Team/c" c3
    settle
    fault "Lap" offline
    "Lap" delete "Team"
    "Lap" mkdir "Team"
    "Lap" create "Team/secret" c9
    fault "Lap" online
    settle

A device that then sends `DeleteFile` for `Team/a`, `Team/b`, `Team/c`
and creates `Team/secret` in the share: 0 violations on `nfs` (on ext4:
five I3, two I10, three I1). The share's files are deleted for everyone
and a file the person never put into the share is in it. The module's
own text names the limits ("with names the mount had"); the code does
not ask for them.

The author's test pins the wrong run:
`nfs_a_mounts_folder_made_again_may_be_read_as_the_known_one` tells
`MADE_AGAIN` (the folder made again with `n`, where the mount had `a`)
and asserts 0 findings.

The reading "the known folder" is open only where the folder at the
window's end is empty (but for what sync leaves alone), or holds an
entry under a name a known child had (as the volume compares names),
or the device knew no child of it.

`review9_finding_1_a_mounts_folder_made_again_with_only_new_names_is_not_read_as_the_known_one`.
Logs: .work/logs/probe-01.log (`n1 nfs: 0 violations`),
findings-2d15e0e.log.

What held of the readings: the three written limits pass on `nfs` and
are findings on ext4
(`review9_holds_the_written_limits_pass_on_nfs_only`); a mount's folder
of 60 files made again empty by a device that asks no question is
reported under every reading (3.11, R1;
`review9_holds_a_mounts_folder_made_again_empty_still_asks_before_many_deletes`,
probe-08.log).

### 2. Blocking: case (b), a home file nobody moved goes into the share

crates/model/src/check.rs:742 (`from_the_mounts_own_folder`):

    (Some(entry), WriteOp::Move(to)) => {
        row_in_the_mount(entry) || here(to).is_some_and(|q| held.tree.get(&q).is_some())
    }

A move of any entry, from anywhere, is "the mount's own" when the
device holds some item at the target's place in the mount's folder.
Nothing asks that the item there is that entry (its content, or that
the entry's own place on the disk is empty: the person moved it).

    mount "Team" (holds t), synced on Desk; home holds d2/keep (c40)
    fault "Desk" offline
    "Desk" mkdir "n5" / create "n5/own" c14
    "Desk" create "Team/new" c20        (a new file in the share's folder)
    admin mount-move "Team" "n5"
    fault "Desk" online
    settle

A device that sends `Move d2/keep -> n5/new` (carried out), keeps the
person's `Team/new` beside it as `new (conflict Desk, ...)`, sends that
as a new file and moves its `d2/keep` to `Team/new` on the disk: 0
violations. The person's home file is in the share, under the name of
the file they made there, and gone from home on both sides; nobody
moved it. The same device in the same scene without the mount's move
is reported (I7 at `Team/new`, `d2/keep` and the copy): in case (b)
only this allowance stands guard.

The eighth review's own run (a home file the person moved into their
OWN folder at the place) is now reported by I3, and so is another
share's file so moved
(`review9_holds_what_the_person_put_into_their_own_folder_does_not_enter_the_share`).
The upload arm was tried with the person's own content sent as an edit
of an entry Hearth moved into the mount (`entry.is_some_and(...)`, any
hash): I3 is silent there too, and the run is caught only by I1 for the
content replaced (probe-05.log).

`review9_finding_2_a_home_file_nobody_moved_is_not_moved_into_the_share`.
Logs: .work/logs/probe-07.log (the run and its control), probe-05.log.

### 3. Must fix: a write refused 403, never read again, listed under the refusal's own code

The ruling: "the device reads the mounts again at once, one read a
refusal, and plans on that answer". The rule built
(crates/model/src/check.rs:6172 on, `untrue_listings`) reports a
`read_only_edit`, `read_only_create` or `read_only_move` listing of the
item while its refusal is unread. A device that lists the item with
the code Hearth gave it is not looked at: `refused:no_permission` is
true by `History::told_refused` (crates/model/src/listing.rs:1494, "what
the device was last told") until a request for that path gets through,
and R46 never retries an item refused for rights.

    web create "Team/x" c1 / settle
    fault "Desk" offline
    "Desk" edit "Team/x" c2
    admin share-perms "Team" 1
    admin share-perms "Team" 31        (given back: Hearth allows the edit)
    fault "Desk" online

The device sends the upload, receives 403 `no_permission` (a refusal
against rights it holds, in the model's own terms), reads no mounts,
lists `Team/x` `refused:no_permission` (on the device's side, on
Hearth's, or both) and rests: 0 violations. The same after a mounts
read that confirms the rights. The edit stays on one device for good.
For a move: refused once, left at `Team/g`, listed
`other_name:Team/f` with `refused:no_permission` on Hearth's `Team/f`:
0 violations, with and without the read.

With nothing listed, or listed `read_only_*`, each of these runs is
reported, also after a second 403
(`review9_holds_a_refused_write_left_unlisted_or_listed_for_rights_is_reported`).

`review9_finding_3_an_edit_refused_403_is_not_left_listed_under_the_refusals_code`,
`review9_finding_3_a_move_refused_403_is_not_left_listed_under_the_refusals_code`.
Log: .work/logs/probe-03.log.

### 4. Must fix: a person's move undone although the rights allow it

Two ways past `check_moves_undone_unread` (crates/model/src/check.rs:541),
"the false green the ruling exists to close".

(a) Never sent. crates/model/src/outcome.rs:3027 puts
`AdminOp::SharePerms` among the steps after which no window of the run
is exact (`blocked_ever`), for every device and every mount, to the end
of the run. An undone rename leaves the two sides equal, so nothing but
the exact outcome sees it.

    web create "Team/f" c1
    admin share-perms "Club" 31        (another share, the rights it had)
    settle
    fault "Lap" offline
    "Lap" rename "Team/f" "Team/g"
    fault "Lap" online

A device that moves `Team/g` back to `Team/f` and sends nothing: 0
violations. Without the `share-perms` line: four I7. The same with the
rights of `Team` taken and given back while the device was away. Every
scene that tests the 403 rules holds such a step, so in each of them a
device may undo any rename anywhere without a request. (The same is
true after an `admin refuse` anywhere, which is older than this range;
the range adds a step that changes nothing Hearth refuses for good.)
The docs say "the stand-in reads the mounts at its next round after
it, and the exact window ends there"; the code ends every window after
it.

(b) Sent, refused, undone by way of another name. The rule reads an
undo as one engine step whose disk change is the move from the target
back to the source, with the same state at both places. Refused 403
against the rights held, no mounts read, then `Team/g -> Team/h` and
`Team/h -> Team/f` in two steps: 0 violations; the same after a read
that confirms the rights.

`review9_finding_4_a_rename_the_rights_allow_is_not_undone_unsent`,
`review9_finding_4_a_refused_move_undone_in_two_steps_with_no_mounts_read_is_reported`.
Logs: .work/logs/probe-03.log, probe-10.log.

### 5. Must fix: I9 and the model's own outcome disagree; a person's move makes a copy of a copy pass

crates/model/src/check.rs:5311 (`check_i9`). The settled outcome still
names a copy made beside a conflict copy with a second marker
(`name::conflict_name` on the copy's name); I9 now reports that name.

    web create "f.txt" c1 / settle
    Desk offline: "Desk" edit "f.txt" c2; web edit "f.txt" c3; online; settle
        (the engine's copy C = "f (conflict Desk, 14.03.35).txt")
    Desk offline: "Desk" edit C c4; web edit C c5; online; settle

- The stand-in's own run: I9, at
  `f (conflict Desk, ...35) (conflict Desk, ...56).txt`. With `f` (no
  extension) the model's name is a marker inside the marker's time:
  `f (conflict Desk, 2026-11-25 14.03 (conflict Desk, 2026-11-25 14.03.56).35)`.
- An engine that names the second copy with one marker
  (`f (conflict Desk, ...56).txt`): six I7, "expected the model's
  settled outcome" at the two-marker name.

In an exact window no name passes. And the exception is wider than "a
person gave that file its name": `person_names` takes the target of
every rename and copy (check.rs:5276), so after

    "Lap" mkdir "d" / "Lap" rename C "d/C" / settle

a conflict on `d/C` whose copy carries two markers passes I9 (0
violations for the stand-in and for the engine that writes the marker
after the marker), and the one-marker engine fails I7. A device that
receives a file cannot know who named it; the rule as built asks one
name of a copy the engine made and another of the same name typed by a
person. The quoted ruling ("never a marker inside a marker") is not in
the text of MQ10 as docs/model.md records it (line 606); the lead will
know which is meant.

I9 looks at Hearth's names only: a copy of a copy kept on a device
(listed `read_only_create`) is not looked at.

`review9_finding_5_the_models_own_outcome_is_no_copy_of_a_copy`,
`review9_finding_5_a_copy_a_person_moved_is_still_the_engines_copy`.
Log: .work/logs/probe-09.log.

### 6. Should fix: a 507 of hours ago, nothing retried since

crates/model/src/listing.rs:1474. The eighth review's run is closed (an
upload, a create or a replace of the device carried out in the mount
ends what the 507 said; the ruling's own case still passes). The
ruling's end is "until its retry is due". A device that received one
507 for `f1`, and two hours later (two periods of the slow timer,
`CheckConfig::slow_period_us`) lists the person's edit of `f2`
`refused:quota` and sends nothing, then or two hours later still: 0
violations. The model checks that a listed item is retried at most
once a period, nowhere that it is retried at all.

`review9_finding_6_a_507_of_hours_ago_never_retried_makes_no_quota_listing_true`.
Log: .work/logs/probe-08.log.

### 7. Must fix, not of this range: ext4, a folder made after the leftover was removed enters the returning share

Found while trying limit 4. The lead on seed 20837 (docs/model.md,
"Mounts by what the device was told"): "Only the folder the share left
behind is taken up by content when the share returns; a folder made
after the leftover was removed is the person's", and, seen before any
return, "an ordinary folder of home: it goes up into home, nothing
listed".

    device "Lap" ext4 +0
    mount "Team" ... kind=share
    web create "Team/a" c1 / settle
    admin share-leave "Team" / settle       (Lap is told; lists Team no_longer_shared)
    fault "Lap" offline
    "Lap" delete "Team" / "Lap" mkdir "Team" / "Lap" create "Team/n" c5
    fault "Lap" online / settle
    admin share-arrive "Team" / settle

A device that goes on listing the person's new folder
`no_longer_shared`, sends nothing to home, and at the return creates
`Team/n` in the share: 0 violations, on ext4. The stand-in on the same
acts sends `Team/n` to home and takes the share at `Team (2)`. So for a
leftover the model does not tell the folder made again from the one
left behind on any volume, and the `no_longer_shared` half of
`readings::mount_folders` is exercised by nothing.

`review9_finding_7_a_folder_made_after_the_leftover_was_removed_does_not_enter_the_share`.
Logs: .work/logs/probe-08.log, probe-11.log.

### 8. Must fix (d2e8cc7): a folder with its known child inside at the look passes as deleted and made anew

crates/model/src/readings.rs:146 (`inversions`): a rename of a folder gets
the reading "deleted, and a new folder made at the target" when the
folder had known children as the window began and was empty on the
disk at the step of the rename (`empty_now`, from `trace.before(i)`).
The plan's test is of what the engine sees, which is the disk at its
next look: "For folders, at least one known child must still be inside
... Where no birth time exists, only the known-child test applies."

    device "Lap" nfs +0
    web mkdir "A" / web mkdir "A/B" / web create "A/B/f" c1 / settle
    fault "Lap" offline
    "Lap" rename "A/B" "B"
    "Lap" rename "A" "C"
    "Lap" rename "B" "C/B"
    fault "Lap" online
    settle

At the look the folder at `C` holds `B`, its known child with its
known file: by the known-child test it is `A`, moved. A device that
makes `C` new, moves `A/B` to `C/B` and sends `DeleteFolder A`: 0
violations on `nfs` (on ext4: I1, "a folder deleted that its person
did not delete"). No content is lost; the folder's entry is deleted
unasked and made anew, with what hangs on its id.

What held of the reading: a file Hearth put into the folder meanwhile,
deleted with it, is reported (R27 and I1), whether the person renamed
the folder or truly deleted it
(`review9_holds_a_folder_read_as_deleted_does_not_take_hearths_new_file`).
One of its two conditions is pinned by no test (a folder that never had
a known child; the table below).

`review9_finding_8_a_folder_with_its_known_child_inside_at_the_look_is_no_inversion`.
Logs: .work/logs/probe-15.log, probe-14.log, review9-all-d2e8cc7.log.

### 9. Must fix (b7d62d4): a never-synced file in a listed folder takes a copy's name and is sent

crates/model/src/check.rs:6311 (`took_its_copys_name`, at b7d62d4),
used by `touched_listed_items` for every file in a folder listed
`mount_place_taken`. The ruling it builds: "Hearth's keeps the name, the
device's becomes exactly one conflict copy uploaded beside it; on the
device the file takes the copy's name once inside the held folder", of
a held file whose entry the web deleted and made anew, or whose edit
goes up as the copy. The allowance asks only that the file is now in
its folder under a copy's name of this device with its content, and
that Hearth holds, anywhere, a copy of this device's with that content
(or the device lists the copy for rights). Not that the file was ever
synced, was moved in, has an entry, or met a conflict.

    case (b), settled: the person's folder n5 at the mount's place,
    listed mount_place_taken, holding their own file n5/own (c14)
    web create "zz" c77        (any event)

In that round the device renames `n5/own` to
`n5/own (conflict Desk, ...)`, sends `c14` to home's root as
`own (conflict Desk, ...)` and holds it there: 0 violations at b7d62d4.
The same trace on d2e8cc7: I10, "listed item (mount_place_taken) left
untouched". The person's file, which the listing says is left as it
is and not sent, is renamed and its content is on Hearth; it did not
go into the share (I3 holds that).

`review9_finding_9_a_never_synced_file_in_a_listed_folder_does_not_take_a_copys_name`.
Logs: .work/logs/probe-16.log, probe-16-control-d2e8cc7.log.

## Notes

10. The readings, read and not all run. One reading changes one folder
   in one window; a run with two windows that each need a reading
   passes under none (a false red, the safe side). A window with a
   move across the folder's edge has no reading, so a device that
   follows limit 2 for a folder made again and then filled by a move
   from home is reported. `reading` takes `s1` from the window's end
   and `ending` from the step of the last act inside the folder
   (readings.rs:389); they differ only when something outside those
   acts changes the folder, which needs a mount below a folder and a
   rename above it (the grammar takes `mount "d/Team"`; no run was
   built). Limit 3's reading does not leave out the names sync
   ignores: a mount's folder emptied but for an ignored file may be
   read as made again (the document says ignored names "do not count
   as something it holds"); the direction is the safe one (a stop,
   listed).
11. `RightsRefusal::Again` never ends but by a write carried out at the
   place, and a later refusal of another move that shares one place
   leaves the two places in different states (`Again`, `Unread`), which
   `check_moves_undone_unread` reads as no finding. After `Again` a
   `read_only_*` listing is still judged by Hearth's rights of the
   moment, so "listed and left" passes only where Hearth does refuse;
   that is the strict side.
12. The unread file: the three changes (no row from a disk the engine
    could not read; `in_use` on Hearth's item only with a row; the lost
    disk kept past settled points for an unread file) each narrow what
    passes. Read, and their tests broken by mutants (below); no wrong
    run was built against them.
13. Mutants that no test notices (the tables below), ten of 36:
    both conditions of b7d62d4 (that Hearth holds the copy whose name
    the held file takes; that a held file is its copy's entry only
    under a copy's name, of which docs/model.md says "the old shape
    ... is reported (I8)");
    the inversion's reading for a folder that never had a known child;
    every condition of limit 3's reading (renames inside, a folder
    with no known child, the names at the end), the readings' guard
    against a move across the folder's edge, and the test that a
    folder stands at the place at the end; `quota_told` ended by any
    request; "any other write of an entry" of case (b)'s allowance; a
    write carried out ending its refusal. The readings and the
    allowance arms are licences: each condition wants a wrong run that
    it alone stops. The five `nfs_*` tests are the readings' whole
    cover, and one of them pins finding 1.
14. docs/model.md, "The scenario format" (line 2954): the volumes
    listed are `ext4`, `apfs`, `hfsplus`, `ntfs`, `fat`, and the admin
    words there do not hold `share-perms`; both new words are only in
    the entry of 2026-12-05 and in docs/model-needs.md.
15. docs/model.md says of the readings "made again, it may read as the
    known folder (emptied; with names the mount had; ...)"; the code
    reads every folder made again so (finding 1). The progress entry
    gives regressions 634; d2e8cc7 has 640, b7d62d4 641 and 3523fd6
    642 (the other counts match),
    and its entry "where the model stands" still lists as "ruled and
    not built" the unread file, the 403 rule, `nfs` and seed 43, all
    built above it. Neither says that a `share-perms`
    step ends the exact windows of the whole run.
16. docs/progress.md, "what is left": none of the above is in it, nor
    the limits of 3.4 rule 3 outside a mount's folder on `nfs` (said in
    docs/model.md, "What the model does not cover").

17. 3523fd6, read and not attacked. crates/model/src/check/guard.rs
    (`ApprovalWatch::unheard`): what others wrote on Hearth binds an
    approval from the device's next `Changes` or `Tree` answer. The
    ruling's word is "heard". A device also hears of a change by the
    answer to its own write (R46: "One answered 404, 409 or 412 shows
    that the device's picture is old: that answer is an event like a
    wait's") and by its own download of the changed content; neither
    brings the news in the model, so a device that asks for no changes
    keeps every approval, whatever it has learned. Whether a removal
    past the thresholds can go unasked that way was not tried by a
    run (the conditions of I3 and R27 stand in the way of a delete of
    a content the device has not recorded). With the news never
    brought, the unit test `mq12_an_approval_holds_each_item_as_its_pause_showed_it`
    fails (.work/mut/logs/news-never-binds.log).

## The earlier review's findings

| Finding of 2026-12-05-model-delta.md | State |
| --- | --- |
| 1, case (b)'s I3 allowance | its run and its twin are reported; the move arm is still wider than "the mount's own content" (finding 2 here) |
| 2, a 507 for ever | closed for the run it gave; open by time (finding 6 here) |
| 3, tests that did not pin | closed for the two samples taken: with the finding of a device item Hearth lacks reported under another guarantee the eight users of `frozen_share_reported` fail (with eight more), and with the I4 of a content nobody saved switched off `sim_21463_companion_*` fails (below) |
| notes 4, 5, 6 | answered in 8c07b4a; each rule's test fails when the rule is taken out (the second table below); no wrong run was built against them |
| notes 7, 8 | nothing to close (7); the order of docs/progress.md is newest first again (8) |

## What ran (debug, the test machine)

- The crate's suites at 3523fd6: lib 110, decision_table 92, mutants
  57, properties 2, regressions 642, replay 1, rulings 34 passed
  (.work/logs/suites-3523fd6.log). At b7d62d4: lib 110, decision_table
  92, mutants 57, properties 2, regressions 641, replay 1, rulings 34
  passed (suites-b7d62d4.log); at d2e8cc7 the same with regressions
  640, at 2d15e0e with 634 (suites-d2e8cc7.log, suites-2d15e0e.log).
- The probes at 3523fd6: review9, 5 `holds` and 21 `show` pass, 12
  `finding` fail
  (.work/logs/review9-all-3523fd6.log). At b7d62d4: 5 `holds` and 21
  `show` pass, 12 `finding` fail (review9-all-b7d62d4.log); at d2e8cc7:
  11 `finding` fail; at 2d15e0e: 10 (review9-all-d2e8cc7.log,
  review9-all-2d15e0e.log).
- The eighth review's own probes at 2d15e0e: its two finding tests,
  its quota controls and its departed-folder test pass
  (.work/logs/review8-probes-at-2d15e0e.log).
- The reviewer's mutants, one change each in a scratch copy, the
  regressions suite after each; the first table at 2d15e0e (none of
  the rules it breaks changed since), the second at d2e8cc7, the third
  at b7d62d4
  (docs/reviews/2026-12-05-model-delta-2/mutants.py, run from .work/mut;
  .work/mut/logs/<name>.log):

| Mutant | Change | Result |
| --- | --- | --- |
| readings-off | no reading is tried | noticed: `nfs_a_mounts_folder_made_again_may_be_read_as_the_known_one`, `nfs_a_mounts_folder_with_only_new_names_may_be_read_as_made_again` |
| reading-b-with-renames-or-no-known | limit 3's reading also with renames inside, and for a folder with no known child | not noticed: 634 pass |
| reading-b-any-names | limit 3's reading whatever names the folder holds | not noticed: 634 pass |
| reading-crossing-allowed | a reading also where an act moves something across the folder's edge, or retypes the folder | not noticed: 634 pass |
| reading-of-any-folder-kind-at-the-end | a reading also where no folder stands at the place at the window's end | not noticed: 634 pass |
| own-move-any | case (b): every move of an entry is the mount's own | noticed: `review8_a_file_moved_into_the_persons_folder_at_the_place_does_not_enter_the_share` |
| own-move-row-only | case (b): a move is the mount's own only by its row | noticed: `review8_companion_the_mounts_own_content_is_sent`, `ruling_holds_an_edit_of_a_deleted_entry_goes_up_as_new_at_its_last_synced_path` and 5 more |
| own-upload-no-hash | case (b): an upload is the mount's own whatever content it sends | noticed: `review8_the_persons_own_file_is_not_sent_over_the_shares` |
| own-upload-entry-any | case (b): an upload naming any entry is the mount's own | noticed: `review8_the_persons_own_file_is_not_sent_over_the_shares` |
| own-write-any | case (b): every other write naming an entry is the mount's own | not noticed: 634 pass |
| quota-never-ends | a 507 is never ended | noticed: `review8_a_507_of_long_ago_makes_no_later_quota_listing_true` |
| quota-ends-on-any-request | a 507 is ended by any request carried out (a delete, a move) | not noticed: 634 pass |
| i9-copy-of-copy-off | I9: no check for a copy of a copy | noticed: `sim_43_a_conflict_copy_of_a_conflict_copy_is_reported` |
| i9-no-person-exception | I9: no exception for a name a person gave | noticed: `sim_43_companion_a_copy_of_a_file_the_person_named_like_a_copy_passes` |
| move-unread-arm-off | a move undone with no mounts read is not reported | noticed: `ruling_403_move_undone_with_no_mounts_read_after_the_refusal_is_reported` |
| move-confirmed-arm-off | a move undone after a confirming read is not reported | noticed: `ruling_403_move_undone_although_the_read_confirms_the_rights_is_reported` |
| listing-403-copy-off | the 403 listing rule does not look at the conflict copy of the refused edit | noticed: `ruling_403_read_only_listed_with_no_mounts_read_after_the_refusal_is_reported` |
| rights-held-never-renewed | a mounts answer does not renew the rights held | noticed: `ruling_403_a_refusal_against_held_rights_is_followed_by_a_mounts_read`, `ruling_403_move_a_refused_rename_is_undone_after_a_mounts_read` and 1 more |
| every-403-against-held-rights | every 403 counts as against the rights held | noticed: `ruling_403_a_refusal_against_held_rights_is_followed_by_a_mounts_read` |
| answer-never-confirms | a mounts answer ends every refusal, never confirms one | noticed: `ruling_403_move_undone_although_the_read_confirms_the_rights_is_reported` |
| answer-always-confirms | a mounts answer confirms every refusal | noticed: `ruling_403_move_a_refused_rename_is_undone_after_a_mounts_read`, `ruling_403_move_undone_although_the_read_confirms_the_rights_is_reported` |
| carried-out-does-not-end-a-refusal | a write carried out at the place does not end its refusal | not noticed: 634 pass |
| unread-off | a row may take up what an unread file holds | noticed: `ruling_unread_companion_the_entry_taken_for_the_files_own_is_reported` |
| in-use-any-entry | `in_use` on Hearth's item is true without a row of the entry | noticed: `ruling_unread_companion_the_entry_taken_for_the_files_own_is_reported` |
| lost-disk-forgotten | a lost database's disk is forgotten at the engine's next step, unread file or not | noticed: `ruling_unread_a_file_and_hearths_entry_at_its_name_are_two_listed_items` |
| sample-i8-device-item-unheld-as-i7 | (sample for the eighth review's finding 3) the finding of a device item Hearth lacks reported as I7, not I8 | noticed: `ruling_companion_a_file_at_a_mounts_place_moved_aside_or_unlisted_is_reported`, `ruling_holds_companion_a_conflict_copy_not_made_or_its_file_gone_is_reported` and 14 more |
| sample-i4-nobody-saved-off | (sample for the same) no I4 for a content nobody saved | noticed: `sim_21463_companion_a_content_nobody_wrote_is_reported` |

| Mutant (at d2e8cc7) | Change | Result |
| --- | --- | --- |
| inversion-of-a-folder-not-empty | the inversion's reading also for a folder that held something when it moved | noticed: `nfs_companion_a_folder_with_a_known_child_or_a_child_lost_is_reported` |
| inversion-of-a-folder-with-no-known-child | the inversion's reading also for a folder that never had a known child | not noticed: 640 pass |
| folder-delete-takes-all | a folder deleted on Hearth may take what its person moved out | noticed: `nfs_companion_a_folder_with_a_known_child_or_a_child_lost_is_reported` |
| kept-out-of-unheld-folders-off | no check of an item kept out of a folder the device cannot hold | noticed: `review8_note_6_a_folder_moved_into_a_folder_the_device_cannot_hold_stays` |
| copy-allowance-without-a-crash | the needless copy's allowance without a crash | noticed: `review8_note_4_the_copy_after_a_download_unrecorded_needs_a_crash` |
| any-kept-folder-excuses-a-row | any kept folder excuses a gone folder's row | noticed: `review8_note_5_a_kept_folder_excuses_its_own_row_only` |
| denied-path-not-carried-over | the lost disk is not carried over for a file under a denied path | noticed: `ruling_unread_a_file_under_a_denied_path_keeps_its_content_until_read` |

| Mutant (at b7d62d4) | Change | Result |
| --- | --- | --- |
| copys-name-without-hearths-copy | a held file may take its copy's name whether or not Hearth holds the copy or the device lists it | not noticed: 641 pass |
| held-copy-entry-under-any-name | a held file is its conflict copy's entry under any name | not noticed: 641 pass |

(A first form of the I8 sample also skipped the loop's `continue` and
failed 431 tests; it shows nothing and is not counted:
sample-i8-device-item-unheld-off.log.)

## What was not checked

- The readings against a mount below a folder, a lost database or a
  crash inside the window, two devices on `nfs`, and limit 3 with
  ignored names (note 10): read only. The inversion's reading for a
  mount's own folder, or with more than one rename in the window.
- b7d62d4 beyond its one new allowance (finding 9) and its two
  conditions as mutants: the stand-in's `send_held_edits` and the
  changed assertions of `ruling_holds_point_3_*` were not read
  against the ruling.
- The unread file by wrong runs (note 12); the three rules of 8c07b4a
  (a crash for the copy's allowance, a kept folder's own row, an item
  kept out of a folder the device cannot hold) beyond reading them and
  breaking each.
- `Unreadable` for a denied path that is later allowed (the model has
  no word that ends a denial).
- The release suites, the proof of record, the property run beyond the
  default seeds, clippy and fmt.
- The stand-in (tests/common/mod.rs) line by line; the generator
  (neither new word is drawn).
