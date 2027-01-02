# Progress

The work log, for developers, newest first. An entry says what was true on its
day: "not merged" or "not built" in an older one is no statement about today.

## 2027-01-02: a look at a place a file had just left (branch stat-order)

Found by a random test on the Mac, and older than today's work. A new file
moves away and another takes its place while the sync runs: the scanner looked
at that place to hash the second file while the row of the first one's move was
not yet durable. The engine went by the key under which the first one waited,
the test kit's check by its name. The engine counts the name too now, so the
row is made durable first. Nothing could be lost before: the place was given to
the second file by an earlier, durable batch, and a start finds the first one
by its file number (`tests/props.rs`, with the power cut at each step).

## 2027-01-02: locked items are tried again sooner (branch locked-sooner)

Every two minutes, twenty at a time, and at the lock's end, over a start too
(docs/decisions.md of this day; `tests/locked_sooner.rs`). Open at Hearth: its
423 for a new file in a locked folder, and for a lock below a folder, should
name the lock.

## 2027-01-02: many new files in a large folder (branch folder-once)

After a start the engine read a folder of Hearth's once for every new file
waiting for it, in every planning pass, and was busy for minutes (E151 in
docs/sim-findings.md). The plan reads it once a pass at most now. The send asks
the store for one name; the store still compares it with every entry of the
folder, which is fast but not free (an index by name would end that).

## 2027-01-01: the documents for visitors rewritten (branch docs-clean)

README.md, docs/client.md and the READMEs of the crates, of tools/e2e and of
ci say in plain words what is there today; "Not built" is now a short list of
limits at the top of docs/client.md. The two hand-off pages (2026-11-27 and
2026-12-17) are removed, git keeps them; the old plans and reviews are marked
as history. Documents only.

## 2027-01-01: the README says what is true today (branch docs-state-2027)

README.md names the three systems, how it is tested and that nothing is
released; RESUME.md, of 2026-12-10, is gone. The four seeds of the range
232000 are listed and written up. Two are faults of the engine without loss,
open: E147 and E148 in docs/sim-findings.md.

## 2027-01-01: a link or a mounted disk in a synced item's place (branch links-and-mounts-held, merged)

A synced file or folder replaced by a symbolic link or a special file, or
with a disk mounted on it, was deleted on Hearth after the quiet time, a
folder with everything below it. It is held and listed now, by the hold of
the Windows placeholders (`Missing::in_its_place`). Scenes:
`tests/links_and_mounts.rs`. The five seeds of the range 231000 are listed.

When Hearth got a file or folder at the name of a link, a special file or a
placeholder that was never synced, the client never came to rest. The planner
did not know that the name was taken, so the download was made, found no place
and was planned again. Such names are now told to it with the ignored items'
(`Engine::ignored_names`): Hearth's item is listed `name_clash` and comes down
when the name is free.

## 2027-01-01: macOS (branch mac-disk, merged)

The disk layer (`crates/fs/src/macos`, sharing `unix` with Linux), the
watcher over FSEvents, and the client on macOS. What is weaker than on
Linux stands in docs/client.md, "crates/fs on macOS".

## 2027-01-01: the Windows layer on main (branch windows-on-main, merged)

- Branch windows (2026-12-15, below) merged onto main 4c07e52. The shared
  parts are split by unix and windows, by linux only where Linux alone has
  the call. `Timing::recheck` is the Linux watcher's alone.
- A folder with a file open below it is `InUse`: Windows says "access
  denied", and it was listed as a missing right.
- FAT and exFAT were refused with a bare status number, never with the
  words: no file number there, so the probe stopped before the swap. Now
  the words; tested on real volumes, a network share too. ReFS is refused as
  well until it is measured (docs/client.md).
- After the review: a synced item that another program turns into a
  placeholder where it stands (data deduplication) was deleted on
  Hearth. It is held and listed now, also moved over another item. The core has a new
  `fs::EntryKind::Placeholder` for it (only Windows tells it) and the scenes
  `tests/placeholders.rs`; the end-to-end run has a stage `placeholder`.
- The client speaks only to a control pipe the user owns; the pipe goes on
  after a command that died; Word's temporary files have a folder read, not
  everything.
- The end-to-end run has a stage `inuse`. What is weaker than on Linux:
  docs/client.md, "crates/fs on Windows".

## 2027-01-01: status names a conflict copy's original (branch conflict-originals)

Hearth Desktop's "Keep This Copy" read the original's name from the copy's,
where a long name is cut, and could take an unrelated file for it. `status`
now carries the original of each copy this client made (`originals`), by
node, where both are files on the device; none for a copy that arrived from
another device. A copy made here that the person has renamed or removed
leaves the list, as a received one did. `received.rs` has the same rule for
both.

After the review of the same day: a copy has a record of each time it was set
aside, and only the newest is read (a copy renamed to a plain name and set
aside again, R51, named the first conflict's file). And an answer to a large
removal (`approve_mass_change`, `keep_mass_change`) carries the question's
token, `mass_change_token` in the status: another question than the one shown
is not answered, and an answer without a token is refused. `hearth-sync
approve` and `keep` take the token from the status themselves.

## 2026-12-31: E102 brought to main (branch write-target-check)

The look at the mount's folder before a write (built 2026-12-16, below),
merged onto main with E144. New against that branch: an answer in hand is
taken in, a write with its answer lost is settled before it is dropped, an
upload in pieces is looked at before each piece and its finish, and the
place a move was planned to is asked only of moves into another mount.
Scenes: `tests/e102_*` and the second half of
`tests/grouped_unread_answers.rs`, where the share's folder is replaced
before every single call of the disk in the step that sends.

## 2026-12-24: the device's own writes, given up too early (E117 to E123)

The soak of b5b8bde0 failed in its third round of two hours: a folder the
script had removed stood on both devices, empty. No file was lost. A test of
one device with random acts and cuts (`one_device_by_chance`) failed for 526
of 40,000 seeds on that code. The causes are in docs/sim-findings.md.

- An operation that may have changed Hearth unheard is not dropped before
  the feed has been read (`fail_op`, `possibly_made`, `own_write_settled`),
  removals included. A removal is kept over a restart to be settled, and is
  not sent again from there: it is planned again.
- A circle broken off writes down the moves it made (`swap_drop`); a member
  fetched after a lost answer is taken into Hearth's picture
  (`swap_verify`); one the person removed does not keep its folder.
- R8 waits for the device's own move (`kept_by_a_move_out`), and a name held
  by the device's own new item is waited for (`check_remote_target`).
- Each fault has its shortest scene in `the_faults_found_stay_fixed`; all
  fail on the code before.
- The review, by a second helper by reading, found one wait without end in
  the first form (E127) and four smaller faults. Scenes show E127, a refused
  move sent again, and an earlier wait taken for the one after an abort. Two
  were fixed from reading alone: a move into a share awaits both feeds, and
  a failed read does not end a kept removal's wait. Left from
  it: a device's removal of a folder forgets the base of an item in it that
  somebody else had removed by itself, so a copy the person kept elsewhere
  goes up again as new (`own_write_settled`); nothing is lost.
- The simulator then found E128 in this code, before the merge: folders in
  a folder moved elsewhere on Hearth were removed with its old parent. Fixed
  in `Planner::drop_node`.
- Left, found by the same test and older: E125 (E124 and E126 are
  fixed since: the soak met E124 on 2026-12-25).

Next: review, the full check, then the soak again from its first round.

## 2026-12-24: a removed folder came back, empty (E116)

The soak of ee919be1 failed in its third round of two hours: two folders the
script had removed stood on both devices, empty. The device's own change in
a folder, whose answer a cut of the line had lost, kept the folder as
somebody else's change does. The folder waits now until that operation has
ended (`Planner::remote_child_stays`), and so does a file put in its place.

- Reviewed three times by a second helper, not the author, by reading. Its
  verdict each time: merge, no wrong delete and no endless wait found. It
  named three neighbours of the fault: a file put in the folder's place, an
  item listed for a lock whose retry is out, and a new file made by an
  upload being aborted, which came back itself. All three are fixed, with
  scenes that fail without the change.
- Known limit, older than this change and a little likelier with it: while
  the device's upload of a new file is in doubt and the person has removed
  the file, somebody else's new file of the same folder, name and exact
  content cannot be told from the device's own (contract 8.5). It is taken
  as such and removed with it, into Hearth's trash where the mount has one.
- Left: the walk over what a removed folder holds is not remembered within a
  pass, as before; many writes in doubt below a big folder cost more reads.

Next: the full check, then the soak again from its first round.

## 2026-12-23: a lookup that never ended (E115), and the soak's tools

The soak of d5d60ce9 failed in its sixth round of two hours: one client
took all the memory of its machine. The lookup of where a hinted path is
now followed a folder into its own old place without end
(`places_now_of_a_hint`). It follows each move once now. No file was lost.

- Reviewed by a second helper, not the author, by reading and with a model
  of the lookup over 2.02 million hints: 166,897 never ended before, none
  now. Its verdict: merge. In 90 of them a place found before is missed
  now, and is read at the next full scan; 520 missed before are found.
- Left for a later commit, none with a failure that can be reached: the
  comments in moved.rs that promise too much, and guards for the other
  walks up a tree (plan_pass.rs, exec.rs, view.rs, scan.rs, mod.rs,
  startup.rs).
- Branch soak-rounds comes with it (the entry below).
- The simulator's sets are as their lists say; six seeds of a new range are
  read in docs/sim-findings.md. None shows an unedited file wrongly gone
  for good; 223317 needs a ruling.

Next: the soak again from its first round, twelve rounds of two hours. The
owner made it one day instead of five on 2026-12-23.

## 2026-12-22: the soak's tools after their review (branch soak-rounds)

The branch was rewritten before any merge: an address, a login, paths of
one installation and the names of its mail modules were in soak-watch.py
and in this file. They are arguments and placeholders now, and the mail
goes through a program named by `--mail-command`.

- soak-run.sh: one series at a time in a folder (a lock); each series and
  each round has a folder of its own, so no evidence is written over; the
  running round's log is linked from its start; TERM is handed on to the
  round; HOURS is checked; every round has its own seed, written down
  (before, every round ran with seed 1: the same choices each time).
- with-hearth.sh and the script's second machine: containers are removed
  by the id they were made with, never by name.
- soak-watch.py: what the soak did not say itself is looked at twice, and
  containers are not asked for in a round's first half hour, so no false
  mail at a round's start or end; the mail goes before the marker, and one
  that cannot be sent fails the look and is sent by the next.
- sync_e2e.py: the soak uses folder names again at once (`reuse_names`),
  the acts that a watcher going by paths loses folders over
  (branch watch-folder-renamed-above).
- sync_e2e.py: files taken out of the client's reach for a while
  (`out_of_reach`), after the third reading of branch sync-engine-followups.
- tools/e2e/soak_tools_test.py, run by CI.

Not run yet: a soak with the new acts. A short round (HOURS 0.5) in a
folder of its own comes before the next series, which runs the engine of
branch sync-engine-followups once it is on main, against the server of the
live image (`HEARTH_E2E_PREBUILT`; the image's label names its commit). The
old series goes on beside it with the engine it was started with; its
results speak for that engine alone.

## 2026-12-22: the soak in 24-hour rounds (branch soak-rounds, on soak-guard)

Maintainer, 2026-12-22: the soak runs 24 hours at a time, several times,
instead of one week. `soak-run.sh DIR HOURS PEER_IMAGE [ROUNDS]` runs
ROUNDS fresh runs of HOURS in a row (three of 24 hours); a failed round
ends the series and keeps its folder and log; a passed one keeps its log
and CSV. The watcher names the round in its marker and mails each round
that passes, a failure (with the first lines of the failure from the
round's log) and the end. The 7-day run of 2026-12-14 failed in its
round 143 on a fault of the watcher (branch watch-folder-renamed-above,
entry there); the first series runs that branch's engine.

## 2026-12-22: before the release and the new soak (branch sync-engine-followups)

- E108, E109, and the corrections of both judges (docs/sim-findings.md).
- E112's hold was built, run once and taken out again: it was ruled in
  contradiction to the owner's decision of 2026-12-06 (docs/decisions.md).
  What stays is the listing's words and the model's correction (M44).
- The contract moved to changelog (x) (`CONTRACT`; the server's branch
  sync-ifseq-epoch, to be on Hearth's main before this is released): a
  folder's number counts only with its storage's epoch (C3, seeds 20701
  and 217183). The engine already names the epochs it needs. The ruling of
  the same day that the later move wins rested on a wrong cause and is
  withdrawn.
- What holds a delete back (docs/decisions.md, 2026-12-22): `lost+found`,
  a folder left out, items where nothing syncs (N1), folders under a moving
  name (N2), the listings' words (H2). Scenes: `tests/unwatched_holds.rs`.
- Held items are settled once and then left until something changes
  (`Engine::missing_rest`): a look at an item held where nothing syncs reads
  those folders on the disk, which is not to be done at every step. Beyond
  that nothing was gained (H3): with 19,999 files held, 500 uploads took
  3.5 s, and 3.7 s on the engine before; 2.2 and 2.3 s with none held. Two
  further shortcuts were tried and taken out again.
- The gap between confirming scans grows with their length, and transfers
  go on during one. The measurement on a real disk:
  `host::scan_measure` (`SCAN_FILES`, run with `--ignored --nocapture`).
- After the third reading, before the soak: the look for a transfer during a
  confirming scan has a twentieth of the time when there is none; a
  confirming scan waits for a folder on its way; a parked folder is looked
  through, not counted as unread, which could stall it and a delete for
  good (`a_parked_folder_does_not_wait_for_an_item_that_waits_for_it`).
- The generated scenarios draw `watcher-miss-entered` for half of the
  `watcher-miss` faults.
- The reference model knows an item held as missing by a reason of its own
  (`out_of_reach`, docs/model-needs.md).
- First run (GitHub 51107175852, commit 31e80bbd): every unit test passes on
  Linux but N2's, whose scene parked no folder; all others fail on the code
  before. The simulator found the scan gap wrong: measured by the clock, it
  grew by the time a device was asleep or offline during a walk, and
  deletes waited for hours (eleven seeds). It counts the reads now.
- Second run (GitHub 51144788598, commit d29862b9): Linux 2,823 and Windows
  2,711 tests pass, but one new test that measured the runner's timers, not
  the engine's; macOS was given no machine. N1's, N2's and the transfers'
  scenes fail on the engine before. The simulator: all eleven seeds pass,
  20701 and the lists hold but for 218051 (the model had no rule for the
  item that took a held item's name) and 218031 (M41, more of it seen); the
  fresh range 219000 ends the same on the engine before (219041, 219183,
  219218).
- Third run (GitHub 51192001170, commit d5d60ce9): every step is green on
  Linux, Windows and macOS, and in the simulator every set agrees with its
  list. The scenes of the third and sixth readings (G1, G2, S1) and the one
  of the parked folder pass; each had failed on an engine before its fix.
  Range 222000, run for the first time, has six failures (222113, 222119,
  222147, 222167, 222169, 222389), the same six on main's engine before this
  branch. They are not looked into yet and are on no list.

## 2026-12-22: after the second reading of the fixes (branch watch-folder-renamed-above)

The second reader's verdict on d9ad5a9b: merge, with two things put right
first. Not yet compiled or run when this was written.

- The world's judge kept for the rest of a run that a share's folder "may
  be known as removed" after a lost database, so a listing given wrongly
  later passed as true. The next settled point now tells which it is
  (`Witness::maybe_removed_is_known`; its test
  `a_listing_given_after_the_settled_point_is_judged_afresh`).
- 215065 and 217075 were called fixed and still failed in full: the judge's
  part is here now (the first send by an engine that lost its database).
- The seed ranges on the branch's GitHub copy were printed and could not
  fail the job. They are held to lists now (docs/sim-findings.md).

## 2026-12-22: the second reading's findings (branch watch-folder-renamed-above)

A second reader read the entry below. Every finding held; F1 to F7 are
done, with the reader's scenes and more. Not yet compiled or run when this
was written: the runs are the coordinator's to start.

- F1, F2, F4 (engine and host). No delete goes to Hearth on the watcher's
  silence, nor on a scan that could not read everything.
  `Event::PartlyUnwatched` became `Event::OnlyAFullScanConfirms`, told by
  the client's host to every engine from its start, watcher or no watcher:
  a missing item is confirmed gone only by a full scan begun after it went
  missing. Such scans keep `Config::confirm_scan_gap_s` (60 s) from the end
  of one to the start of the next. While any folder cannot be read, nothing
  is confirmed gone by either rule: the item is held and listed `denied`,
  naming the folder. The change-time comparison proposed below is not
  built (ruled 2026-12-22).
- F5 (engine, its own commit): an item whose name another took is held as
  missing, not deleted (docs/decisions.md, 2026-12-06, item 6).
- F3, F6, F7 (watcher): the note of a new folder brought by an exchange is
  kept; "not a folder" or "a link" met on a stale path inside a walk is
  looked at again (the entry below said this of every stale path; inside a
  walk it was not so); a folder moved out no longer lifts the 500 ms limit
  of one read. F7 has no test, accepted so (ruled 2026-12-22): it needs
  events faster than they are read for half a second, which no test can
  promise.
- Simulator: `fault watcher-miss-entered`, `fault scans-confirm`, a named
  scene, and the workflow sim-trace.yml.

What to expect of the simulator: the hold for an unread folder and F5
change what every engine does, with or without the event, so runs with a
denied folder or a name taken again may end otherwise. Each difference is
to be classed. The reference model's rule for an item gone while a folder
cannot be read is its author's to write; it is not touched here. The
generated sets run with `scans-confirm` from the commit after those of the
findings (ruled 2026-12-22: the tests run the way the client runs); what
that changes is to be classed from its first run.

Known limit: an item moved twice during the very scan that decides it,
each time into a folder the scan has already read, is not found by it,
and was then deleted on Hearth. Closed as far as the watcher tells of the
second move within 10 s (docs/decisions.md, 2026-12-22, which names what is
left open): the item is held one more quiet period after the deciding scan.

First run (GitHub 50992885801): the scenes fail on the code before, the
watcher's (F3), four of the engine's (F1, F5) and the host's (F2). Against
that code the simulator differs in two seeds of the 1,000 compared (0 to
199 against their list, 20400 to 20799 and 216000 to 216399 before and
after): 20498 (two copies of one losing version, I9) passes now, by F5;
185 failed, a fault of F5's first form, fixed: an item whose name another
took kept its listing, which stood at the other's path. Looking for its
neighbours by reading found a worse one, fixed with it: such a folder,
unreadable, and the folder above queued each other without end. The
reference model did not disagree about an item held for an unread folder
in any of them, so nothing was changed in it.

Second run (GitHub 51002245926): the simulator green, the named scenes and
the archive as listed with and without `scans-confirm`; of 1,400 seeds
three end otherwise with it (20701 and 217075 pass, 217048 fails, to be
traced).

Third run (GitHub 51014291038, commit 2f1c10b4): every unit test passes on
Linux, Windows and macOS, the real-disk ones on Linux too; Linux red for the
formatting of two lines only. The double move is deleted on the code before
its rule and not with it. The simulator green.

Fourth and fifth runs (GitHub 51045609618 and 51061725861; the last on
a535c504): seed 217048 fails on the commit it was found on and passes there
with E110's fix alone; the first cause taken for it did not change it. The
simulator green, the named scenes and the archive as listed, seeds 0 to 199
all passing. Linux: every test passes, red for the formatting of two places
in the judge, changed since and nothing else. E111, met by this branch's
longer hold, is fixed. What is older than the branch went to
sync-engine-followups: E108, E109, E112 (seed 218215, the same on the code
before the second reading), the rulings on the model, and the rest of the
seeds.

The unclassed seeds are read from their logs now; docs/sim-findings.md,
"The seeds of the watcher's review", has each.

## 2026-12-22: the watcher's other gaps (branch watch-folder-renamed-above)

An independent reading of the fix below found that a folder could still
be left without a watch, or watched under another folder's row, and what
that costs: a move into such a folder is a delete on Hearth (the entry
below, corrected). All in crates/fs/src/linux/watch.rs.

The cause under all of them: the watcher looked at the disk in the middle
of a read of the queue, with paths computed from rows older than the
disk. Now events only change the rows and note the places they name; the
places are looked at when the queue has been read, and a folder is taken
for the one at a place only if the folder above it (`..`) is the one the
row names. What that closes, each with its test (linux/tests.rs through
the public watcher, the others in watch.rs on its state):

- a place is looked at before it is given up for its age;
- "not a folder" and "a link" on the way are looked at again like
  "nothing there" (a file or a link at the old name above; for a folder
  met inside a walk only since the entry above);
- a refusal met on a stale path is not told as `Unwatched`;
- a place ends with its folder's removal or departure, is looked at again
  at most once in `Timing::quiet`, and 10,000 are kept at most (more: one
  walk of the tree);
- another tree at the old name (`live` to `old`, `staging` to `live`),
  and folders made in turn under one working name;
- a folder that takes the name of one moved out of the root in the same
  read keeps its watches; two folders exchanged are each at the other's
  place;
- every folder watched after the start is hinted, at any depth;
- a row that twice does not agree with the disk ends in what lost events
  end in: everything watched afresh, `Overflow`;
- every six hours, as often as the engine scans everything, the tree is
  walked and the watches put right (`Timing::recheck`); before, a folder
  missed stayed without a watch until the client started again.

The engine's part: `Event::PartlyUnwatched` (new; a change of the core's
public type, for whoever owns a host). The host sends it when the watcher
says `Limit` or `Unwatched`, and to every engine it starts while that
holds. From then on the quiet rule confirms nothing gone: a full scan
decides (`Engine::settle_missing`), so a file moved into a folder that
cannot be watched is found there and moved on Hearth. Only such devices
pay for it, with a full scan for each group of deletes. The simulator
never sends the event: its runs are unchanged.

Proof (GitHub, run 50962775494, with branch windows-lint-identity): Linux
green; the seven tests that also build on the code before (six of the
watcher, one of the host) fail there. The simulator with its model: seeds
20400 to 20799 and 215000 to 215399 end the same before and after, with
the same failures. Eight of those are in no list and are not classed: 20427
(a folder deleted on Hearth that nobody took away, I8), 20498, 20701,
215019, 215065, 215073, 215285, 215301. Windows: the lints pass; one test
failed, of a crate not changed here
(`r28_a_wait_across_a_rotation_is_asked_anew_with_the_new_token`: it takes
the order in which two overlapping requests arrive for granted). macOS:
the lints pass, the tests had not ended when this was written.

Open then, closed by the entry above in another way: a folder that is
unwatched without the watcher knowing. Proposed, not built, because it changes the disk calls of every run with a delete
(every armed fault moves, so the simulator's lists are to be classed
again) and needs its own review: before the quiet rule confirms an item
gone, compare each known folder's change and modification times with
those of its last read, kept in memory, and read the ones that differ,
once for each missing item. A folder an item entered has new times.

## 2026-12-22: the soak's failure, a new folder unwatched (branch watch-folder-renamed-above)

The 7-day soak (engine 09f758b) failed in round 143, 2026-12-20 21:38
(test machine time), a day before its end: "not settled after 900 s",
both devices `up_to_date` with nothing in flight, and device a without
six files that device b holds on its disk. b's state database does not
know them either: b never saw them.

What b did (acts.log): at 21:19:39.899 two folders were made in
`.../item-200704/item-200718`, and at 21:19:39.900 `item-200704` was
renamed. Files were written into the two folders from 21:19:45 on.

The cause is in the Linux watcher (crates/fs/src/linux/watch.rs). The
kernel tells the creation before the rename. The watcher computed the
new folder's path from its tree as it was before the rename, found
nothing there (ENOENT, then taken as "nothing to watch") and placed no
watch. Its parent's hint was told under the new path, so the engine
read the empty folders and sent them; the files made in them later were
never hinted and would have waited for the six-hourly full scan. In the
soak that was a stuck upload. It can be worse (corrected after the
review, entry above): a synced file moved from a watched folder into the
unwatched one is read as gone from the first and never told in the
second, so after `missing_confirm_s` (10 s) the engine deletes it on
Hearth, and with it on every other device; the next full scan sends it
up again as a new entry. The bytes are kept (on this disk, and in
Hearth's trash), the entry's id, versions and share links are not.

The fix: a folder not found at its path (ENOENT only) is kept by
(parent watch, name) and looked for again after each later read of the
queue, under its parent's present path, for `Timing::max_delay`; found,
it is watched with what it holds and hinted. The same for a folder below
a new tree that a walk missed. An overflow clears the list (the walk
from the root covers it). Regression test:
`a_folder_made_just_before_a_folder_above_it_is_renamed_is_watched`
(crates/fs/src/linux/tests.rs), which holds the watcher's thread so the
creation and the rename are read in one batch.

Not covered: the stale path leading to another folder that exists (a
folder renamed away and another made at its old name before the events
are read) watches that folder under the wrong row; older than this
change, not seen in the soak.

Contract: unchanged (CONTRACT as on main). Needs the second reader
before it merges.

## 2026-12-17: the hand-off page (docs only)

docs/handoff-2026-12-17.md, for the engine's new owner: how the engine
is built and tested, what is merged (E89 to E103, one line each), every
open branch with what is left, the open findings and unread seeds, the
rulings and where they are written, the accepted limits, the desktop
apps per system, the soak, and an order of work. It is built on the
entry below and links the files instead of repeating them. The README
points to it. No code changed; nothing was run.

Two things it says that the entry below does not:

- E105's review exists as an uncommitted draft in the reader's worktree
  (review-e105, docs/reviews/2026-12-16-engine-folder-delete-waits.md):
  not approved, five findings, the first blocking (a full read that
  could not list one folder still confirms a missing folder gone). The
  hand-off page lists them.
- The running soak is on the engine of main 09f758b (2026-12-13),
  before every merge since E89. A pass speaks for that engine; the one
  that ships needs a soak of its own.

## 2026-12-16, evening: hand-over of the sync engine (state of every branch, findings, seeds, rulings, test machine)

Written at a stop asked for by the lead: the engine passes to another
owner. Main is 5b2be38 when this is written. Every branch below is
pushed; worktrees are under ../hearth-sync-wt/<branch>.
Nothing here was merged by its author; each merge needs its reader.

Merged today (on main): E95 (a folder put in place of a file Hearth
edited keeps the name), E96 with E99 and E101 (a folder gone from
under a step; a listing after a denial ends; an unreadable folder
removed), E103 (the engine stopped when the other member of an
interrupted swap was deleted), E100 (an item of another mount that
goes with a removed share's folder is brought back, not deleted).

Branches not merged:

- engine-folder-delete-waits (E105, 8d22db5, off main 5b2be38): a
  folder's delete on Hearth waits for a read of every folder. Its set
  is green and recorded on the branch; a reader had started. Nothing
  known to be wrong.
- engine-departed-folder-holds (the ruling on R6, 905bf3a, main
  5b2be38 merged in): a departed mount's folder holds a move into it.
  A reader had started on 44fb7d3, whose set was green. 905bf3a adds a
  named scenario, one widened condition in the world's judge
  (crates/sim/src/judge.rs) and the CONTRACT pin moved to Hearth's
  f8c450a. On 905bf3a: fmt clean, core 1,108 passed, clippy clean; the
  simulator's tests, quick and the fresh range were stopped and are
  NOT run. They must run before a merge, because the judge changed.
- engine-folder-not-the-mounts (E102, d776b28, holds main 5b2be38):
  NOT approved and UNFINISHED. The reader's blocking finding: a failed
  look at the share's folder let the write go out. The last commit
  makes a failed look hold the operation (`MountsFolder::NotKnown`,
  `folder_known_or_unlistable`) and adds the test
  `e102_a_failed_look_at_the_shares_folder_sends_nothing` and the
  note in docs/performance.md. State of that commit: the core compiled
  and passed except the new test, which paused for the root in its own
  harness; the harness was changed for that and the test has not been
  run since. fmt and clippy not run. Still owed to the reader: the
  test seen failing without the fix, seed 163371 archived and written
  up (below), an answers file, the whole set, then a fresh reader.
- engine-waits-listed (E106, afca86f, off main 5b2be38): an item that
  waits behind a listed item is listed too. UNFINISHED: both tests
  pass and fail without the change; core 1,103 passed and clippy clean
  on 13faf45; afca86f applies three format hunks and was not
  rechecked; the simulator's tests, quick and the fresh range were
  NOT run. No reader asked yet.
- engine-node-listed-below-policy (43780d9, off main e05760f): docs
  only, the classing of the readers' seeds in docs/sim-findings.md
  (the name is from a fix that turned out not to be needed). To merge
  with a reader when convenient; it will conflict in
  docs/sim-findings.md with the E-branches' own entries (keep both).

Open findings:

- 163371 (the model alone, "no second upload of a content whose first
  upload was answered"): fails on E102's branch and not on main. Read:
  the guard never fires in it; with the guard made to look and never
  drop, it fails the same way, step for step. The guard's looks shift
  the scenario's numbered crash to between an upload's answer and its
  record, where main also sends the upload again. Not archived, not
  written up in docs/sim-findings.md; whether a second upload after
  such a crash is acceptable (contract 8.5) is undecided.
- 158366 (the world, I8; 7 ops): two devices, a file made a folder on
  one while the web app edits and renames it; a conflict copy stays on
  one device and not on Hearth. Not read.
- 157143 (I8 by the engine's judge and the world's; 19 ops): shrunk,
  not traced.
- 163253 and 163305 (the world, I8: a conflict copy on Hearth after
  the device's person deleted its folder), 163001, 163041 (the model),
  163097 (the world judge's policy rule on `recovered/`, as 162197),
  163203 (the generator's, as 159023): seen in the last fresh range on
  main, not shrunk.
- Not yet shrunk: 158095, 158145, 158177, 158241, 158285.
- World-judge fixes owed in crates/sim, each written up in
  docs/sim-findings.md on the classing branch: 157344 and 162230 (a
  content another person replaced after the device's copy), 187425
  and 162197 (a top folder not on Hearth taken for one the policy
  refused), 157279 (a chain of two name waits taken for a pair),
  174121, 188661, 188715 (classed from the scenario, not replayed).
  The generator's: a pause at a settled point nobody confirms (159023,
  162371, 163203).
- The disk layer: `at_name` lists a folder per look on volumes that
  fold names, and E102 adds a listing per write on volumes without
  birth times (docs/performance.md); both want a held-name call in
  crates/fs before Mac and Windows ship.
- Not started: plan piece 4 (confirm on a full disk), the Linux
  desktop end-to-end run and Flatpak on the merged engine, the Mac
  disk layer, the Windows items.

Rulings made on 2026-12-16 (the lead), each in docs/decisions.md on
its branch and, where it changes the plan, in Hearth's docs/sync.md:
E100's three known limits (a file twice on the device; a carried file
twice on Hearth; a deleted file coming back); R6, a departed mount's
folder holds a move into it, and a delete there brings Hearth's entry
down again; a folder's delete waits for a read of every folder, files
keep the quiet-period rule; an item waiting behind a listed item is
listed with that item's kind and path, except behind a held folder's
one listing; E102's guard is to hold on a failed look.

The test machine (the bench runner, bench_KEEP names): the logs
are on this server under
../hearth-sync-wt/engine-reliable-out/ (the scripts
there too: sets-full.sh, apply_fmt.py, keep_both.py). The last ones:
e105s2-* (E105's set), r6s4-* and r6s5-* (the R6 branch, the second
stopped), e102s3-* and e102-9.log, e102-10.log (E102; the last was
stopped), e106s-* (E106, stopped), main-fresh-163000.log (main beside
that range), class-<seed>.log and rep-<seed>.log (shrunk seeds and
replays). The kept build folders on the test machine were dropped at
the hand-over; a first run of any branch builds again from nothing.
The soak (sync-soak-*) was not touched.


## 2026-12-18: R6 simulator comparison at 905bf3a3

On the bench machine, 204 simulator tests passed and seeds 0–199 had zero
differences. The 400 scenarios starting at 231800 failed on 231925,
231939, 231991, 232103, 232149, 232163 and 232167, the same seven as
5b2be380. Both runs took 173,092 engine steps, 81,393 requests and
243 crashes. The fresh range remains red. Mutation check and review
still outstanding.

## 2026-12-16: a departed mount's folder holds a move into it (branch engine-departed-folder-holds, off main 8741582)

The lead's ruling of 2026-12-16 on R6 (docs/decisions.md). No public
type of the core changed.

- The planner holds a synced item the person moved into a departed
  mount's folder (a wait on that folder, covered by its listing) where
  it split the node and deleted the entry on Hearth
  (`Planner::plan_node`, `departed_folder_above`,
  crates/core/src/plan/mod.rs). The scanner drops the base of such an
  item deleted there, so Hearth's entry comes down again
  (`deleted_in_a_departed_folder`, crates/core/src/engine/scan.rs).
- Tests: crates/core/src/tests/r6_move_into_a_departed_folder.rs, seven:
  held and not deleted (ext4, APFS, NTFS rules; an edit there is not
  sent); moved out again is one move; deleted there comes down again;
  the mount returning sends the move; "keep in my files" sends the
  move; a move journalled before the share left is held too. Before
  the change the first sends `delete_file`.
- A folder of the departed mount standing outside its folder (no
  listing above it): an item moved into it is listed itself, with the
  same kind, until that folder has gone up as an ordinary one and the
  move is sent (the lead's word on the first form's limit, which
  deleted the entry there). Test
  `r6_a_move_into_a_departed_shares_folder_standing_outside_it_is_not_a_delete`:
  one `make_folder` and one `move`, no delete. A plain wait there was
  listed as a fault in twelve cases of the property search
  (`known_copy_in_a_departed_mount`, `known_share_back_cases`), which
  is why it has a listing of its own. Only an item whose entry is
  already gone from Hearth keeps the old split.
- On the question whether such a folder itself sits unsynced with no
  listing: it does not. It is taken for the person's folder in the
  mount it stands in and goes up there (E27); the test above shows
  it.
- A named scenario reaches the rule in the simulator, with two
  devices: crates/sim/scenarios/regressions/r6-a-file-moved-into-a-departed-shares-folder-is-held.txt
  (the share leaves, the file is moved into its folder and held, then
  moved out again: one move). The world's judge did not know the
  ruling and found Hearth's entry "not on the device"; it now leaves
  out, on Hearth's side and only while the entry is the item's own,
  the old place of an item held in a departed mount's folder, as it
  does for a folder the encryption policy refuses (crates/sim/src/judge.rs).
  The scenario passes with the three judges.
- The `CONTRACT` pin is moved to Hearth's f8c450a (the lead's word).
  Between the old pin and it, docs/sync-api.md changed in wording only
  (three commits: names in the examples, citations of working notes
  and of source files taken out, the block-transfer and bundle
  sections reworded); read through, no request, answer, code or rule
  differs. The rulings of 2026-12-16 are in docs/sync.md at that
  commit.
- The set, on the test machine, with main 5b2be38 merged in: fmt and
  clippy clean, core 1,108 passed (6 ignored), the simulator's tests
  with the model all passed, quick 0 to 199: 0 failed, no difference
  from its list. A fresh range, 163000 to 163399: 6 of 400 fail
  (163001, 163041, 163097, 163203, 163253, 163305), the same six with
  the same lines and the same totals on main 5b2be38 run beside it
  (186,649 engine steps, 88,493 requests): no seed of the range meets
  the change, in either direction. The model was expected to differ
  where it still holds the withdrawn rule; in these sets it did not.

## 2026-12-18: E102 failed lookup verified (engine-folder-not-the-mounts)

The failed-lookup test from d776b285 failed against e8ab2844 on the
Dell: a move was sent when disk call 2 failed. On d776b285 all four
E102 tests passed. Applied the four formatting changes; workspace fmt
and core clippy (all targets, warnings denied) passed. This does not
resolve the model-only finding at seed 163371.

## 2026-12-16: E102, a journalled write is not sent from the person's own folder at a share's place (branch engine-folder-not-the-mounts, on engine-folder-gone and engine-held-after-removal)

From the review of E100, note 5, at the lead's word. Built against the
contract at the `CONTRACT` pin (unchanged). No public type of the core
changed.

- The fault (on main too): a move into a share, or an upload in it,
  in the journal; the person removes the share's folder, makes their
  own at its place and puts the file in it; the step runs again before
  any read (no word from the watcher, or a call of the disk failed and
  nothing was told before the retry). The move, or the upload, went
  out: the file in the person's own folder was in the share.
- The fix (docs/decisions.md): the step looks at the mount's folder
  above the item before an upload, a creation or a move is sent
  (`mounts_folder_above_not_its_own`, `sends_what_stands_in_a_mounts_folder`,
  crates/core/src/engine/exec.rs), drops the operation when that folder
  is no longer the mount's own, and has the folder above read.
- Tests: crates/core/src/tests/e102_folder_no_longer_the_mounts.rs (a
  move and an upload, the rules of ext4, APFS and NTFS; without the
  guard `move` and `create_file` are sent). The cut matrix has the
  reader's two scenes for good (a scene may now have a step that comes
  before its change with the engine going, and may end held), on the
  three volumes with birth times: before the fix, with call 5 failing
  and nothing told, the move went out on all three.
- The second reading of E100, note 8: a journalled move also went out
  with no cut at all, after the person carried the file on into a
  folder of their own and removed the share's folder, and the read saw
  it. The guard above does not see that (the file no longer stands in
  the share's folder); the move's step now also asks that the item
  still stands at the place the move was planned to
  (`op_move_remote`), and plans again when a read has found it
  elsewhere. Test
  `e102_a_journalled_move_is_not_sent_after_the_file_was_carried_on_and_the_shares_folder_removed`
  (with the guard alone `move` is sent).
- The two listing differences of those scenes are ended by E99, which
  is why this branch stands on engine-folder-gone; it stands on
  engine-held-after-removal for the scenes' uncut end (E100).
- The matrix's uncut run now counts the disk's calls from after the
  change: a rename by the person in a scene's change is a call too,
  and was taken for one of the engine's to cut (never met).
- The set, on the test machine, with main 5b2be38 merged in: fmt and
  clippy clean, core 1,104 passed (6 ignored) with the cut matrices,
  the simulator's tests with the model all passed, quick 0 to 199: 0
  failed, no difference from its list. A fresh range, 163000 to
  163399: 7 of 400 fail; six are main's with the same lines (163001,
  163041, 163097, 163203, 163253, 163305), and one is not main's:
  163371, the model alone ("no second upload of a content whose first
  upload was answered"; the world and the engine's own judge pass).
  Read: the guard never fires in that seed. With the guard made to
  look at the disk and never drop anything, the seed fails the same
  way, step for step. The guard's looks are calls of the disk, the
  scenario's faults are numbered by such calls, and the scenario's
  crash now falls between an upload's answer and its record; the
  engine then sends the upload again, as main does whenever a crash
  falls there. So it is main's behaviour reached by another timing,
  and the model's finding to class, not an operation this branch
  drops. The simulator's tests, quick and the fresh range ran before
  one format hunk and the move of one check into a function of its
  own (for a function's length); fmt, clippy and the core ran again
  after them. The totals differ from main's (186,635 engine steps and
  88,496 requests here, 186,649 and 88,493 there), not traced seed by
  seed.

## 2026-12-16: E100 after its review (branch engine-held-after-removal)

Approved by its second reader at the third reading, on the head with
main e05760f merged in (docs/reviews/2026-12-16-engine-held-after-removal.md,
"Third reading"): the sets as listed; the reader's fresh ranges 186000
to 186399 and 187000 to 187399 fail the same seeds as main; merged.

The review is docs/reviews/2026-12-16-engine-held-after-removal.md, the
answers docs/reviews/2026-12-16-engine-held-after-removal-answers.md.

- Finding 1: the same delete went out by the other place that drops a
  mount's pictures for a folder gone, a mount come back
  (`forget_removed_folder_of_returned_mount`). Both places now drop
  the base of another mount's items through one function
  (`drop_bases_of_other_mounts_items`, crates/core/src/engine/scan.rs).
  Regression test
  `e100_the_same_when_the_share_leaves_and_returns_before_any_read`
  (without the fix `delete_file` goes to Hearth).
- Finding 2: docs/decisions.md names the two further effects, both
  safe and both different from before (a file carried to another
  folder of home ends twice on Hearth and on the device; a file
  deleted with the folder comes back, and a second delete reaches
  Hearth). Accepted by the lead as known limits (2026-12-16).
- The review's note 5 (the same on main), read: a journalled move
  into a share that still goes out after the person replaced the
  share's folder with their own, when a call of the disk fails and
  nothing is told before the retry, is a real fault (a file in the
  person's own folder sent into the share, I3). Not this branch's: to
  be fixed on a branch of its own with the reader's two scenes in the
  cut matrix. The two listing differences beside it (a file listed
  `stuck` where the folder's `mount_place_taken` is meant; that
  listing missing at the end) are I10 faults of the same scenes, to be
  read with it.
- The second reading's finding 7: the third place that drops a
  mount's pictures, a mount that left whose folder is found gone
  (`note_root_absent`), sent the same delete. It calls the one
  function too. Regression test
  `e100_the_same_when_a_share_that_left_has_its_folder_removed`
  (without the call `delete_file` goes to Hearth). Its note 8 (a
  journalled move sent after the file was carried on and the share's
  folder removed, no cut needed) is a test on E102's branch, where the
  guard stops it.
- The same set again with main e05760f (E103) merged in: fmt and
  clippy clean, core 1,101 passed (6 ignored), the simulator's tests
  with the model all passed, quick 0 to 199: 0 failed. A fresh range,
  162000 to 162399: 6 of 400 fail (162093, 162186, 162196, 162197,
  162230, 162371), the same six with the same lines and totals on main
  e05760f beside it (193,722 engine steps, 94,685 requests). Not
  classed yet; 162230 is the world's I1 and is read first.
- The set on the head that answers the second reading, with main
  954c0b7 merged in: fmt and clippy clean, core 1,100 passed (6
  ignored), the simulator's tests with the model all passed, quick 0
  to 199: 0 failed. A fresh range, 161000 to 161399: 1 of 400 fails
  (161087, the model's I1), the same one with the same line and totals
  on main 954c0b7 beside it (192,305 engine steps, 91,841 requests).
- The set on the answered head with main 8741582 merged in, on the
  test machine: fmt and clippy clean, core 1,089 passed (6 ignored),
  the simulator's tests with the model all passed, quick 0 to 199: 0
  failed, no difference from its list. A fresh range, 159000 to
  159399: 4 of 400 fail (159023, 159033, 159254, 159277), the same
  four with the same lines on main 8741582 run beside it and the same
  totals (191,278 engine steps, 91,357 requests). Not classed; two of
  them (159023, 159033) are failures of the run itself, to be read
  first.

## 2026-12-16: E100, a home file that went with a removed share's folder is not deleted on Hearth (branch engine-held-after-removal, off main)

The edge E98's reader found (its note 8), judged against the plan at the
coordinator's word. Built against the contract at the `CONTRACT` pin
(unchanged). No public type of the core changed.

- The rule. A folder of the person's own at a mount's place is theirs,
  listed `mount_place_taken`, sending nothing (the rulings on E49, E62
  and of 2026-12-02), and a synced file moved into such a held folder
  waits with it, Hearth's entry staying where it is (the held-folder
  ruling A, point 1). The device must not delete the file from home on
  Hearth; the plan and the coordinator's leaning agree.
- What happened. In the plain order (the share's folder removed, the
  person's folder made, then the file moved in) the engine already
  held the file with the folder (the first test passes on main). In
  the reader's order it deleted it on Hearth: the file was first moved
  into the share while the share's folder stood, so its picture was
  below that folder; then, before any read, the person took it out,
  removed the share's folder, made their own at the place and put the
  file in it. The read above found another folder at the share's name
  (E70) and let go of every picture below the share's folder. The
  share's own items are covered by the mount's base; the home file
  was not, and with no picture it read as deleted by the person.
- The fix (docs/decisions.md): an item of another mount whose picture
  goes with a removed mount's folder loses its base with it
  (`scan_folder`, crates/core/src/engine/scan.rs). Hearth's entry is
  then one the device does not have and comes down again at its place;
  the file in the person's folder is read there as theirs, held with
  the folder. Nothing is deleted, moved or made on Hearth.
- Where this stops short of ruling A (accepted by the lead as a known
  limit, 2026-12-16; docs/decisions.md and Hearth's docs/todo.md): the
  ruling has the moved file wait in the held folder with Hearth's
  entry "not downloaded again". Here the read that drops the pictures
  cannot know where the file went, so Hearth's file is brought down
  again in home and the device holds it twice (once in home, once in
  the person's folder). Following the file by its number into the held
  folder would need the dropped picture kept across reads and starts;
  not built.
- Regression tests:
  crates/core/src/tests/e100_moved_into_own_folder_at_a_removed_shares_place.rs
  (the plain order; and the reader's, which fails on main with
  `delete_file` sent). Core 1,085 passed, 6 ignored.
- On the test machine (main e4cde5a merged in): fmt and clippy clean,
  core 1,085 passed (6 ignored), the cut matrix among them, the
  simulator's tests with the model all passed, quick 0 to 199, 0
  failed, no difference from its list. A fresh range, 155000 to
  155399: 3 of 400 fail (155008, 155039, 155103), the same three with
  the same findings, engine steps (198,906) and requests on main
  e4cde5a run beside it. Older, not classed.
- Not merged: it waits for its second reader.
## 2026-12-16: E103, the engine stopped when the other member of an interrupted swap was deleted (branch engine-node-removed-under-op, off main)

Merged after its review, docs/reviews/2026-12-16-engine-node-removed-under-op.md:
the code approved at 8b03031 (each half fails its test when taken out;
the scene stopped at every write and cut at every call of the disk;
the start's repair stopped and repeated; the sets and the fresh range
174000 to 174399 as on main). Its one required change, E103's entry in
docs/sim-findings.md, is 1f1f3e5. Still open from it: the seeds listed
there as still to class, and notes 3 to 5 of the review.

The simulator's seed 159033, from the fresh range run beside E100's
answered head (the same on main). Built against the contract at the
`CONTRACT` pin (unchanged). No public type of the core changed.

- What happened. Two files trade names on the device, sent as one
  circle of moves on Hearth (R53). Hearth refuses the second move and
  then the way back, so the first file stays under its transient name
  and the operation is interrupted: it keeps that one member, and the
  other is planned on its own again (R53 point 6). The other member's
  row stayed in the store under the operation all the same. When the
  person then deleted that other file (in the seed: put a folder in
  its place), its delete went to Hearth, and the batch that removes
  its node was refused by the store, "removed while an operation acts
  on it". The engine stopped with that error and synced nothing more;
  a restart met the same row.
- The fix: an interrupted operation is written anew with the one
  member it keeps, and the old operation goes with every member's row
  (`interrupted_keeping_its_first_member`,
  crates/core/src/engine/exec/swap.rs). A store written before the fix
  is put right at the start (`start_recover`,
  crates/core/src/engine/startup.rs). The stale rows had a second
  effect, gone with them: the kept member's move counted the other
  members' mounts among those it reads.
- Regression test
  `e103_the_other_member_of_an_interrupted_swap_deleted_does_not_stop_the_engine`
  (crates/core/src/tests/r53.rs), the same engine going on and a new
  one started on a store with the old rows. Without the first part the
  first run stops with the store's error; without the start's part the
  second does. The shrunk seed is archived `fixed`.
- 159023 of the same range, read: a person deletes the engine's own
  folder `.hearthsync` (one op). The engine pauses for the root, as it
  must (I6), and the scenario has nobody confirm the root: the
  generator's, not the engine's.
- The set, on the test machine, with main 954c0b7 merged in: fmt and
  clippy clean (the workspace, and the simulator with the model), core
  1,097 passed (6 ignored), the simulator's tests with the model all
  passed (the archive with this seed among them), quick 0 to 199: 0
  failed, no difference from its list. A fresh range, 161000 to
  161399: 1 of 400 fails (161087, the model's I1), the same one with
  the same line and the same totals on main 954c0b7 run beside it
  (192,305 engine steps, 91,841 requests). The simulator's tests, the
  quick set and the fresh range ran before one format hunk in the test
  and the move of the start's rewrite into a function of its own (for
  its length); fmt, clippy and the core ran again after them.
## 2026-12-16: E96 after its review (branch engine-folder-gone)

The review is docs/reviews/2026-12-16-engine-folder-gone.md, the
answers docs/reviews/2026-12-16-engine-folder-gone-answers.md.

- Finding 2, taken further than asked: a file of the window whose
  folder is gone is placed in the nearest folder above that the disk
  still has (`window_file_to_the_nearest_folder`,
  crates/core/src/engine/exec.rs): a version a download replaced as a
  recorded conflict copy that syncs (I9), a save of a file Hearth
  deleted under its own name, going up as the person's file.
  `recovered/` is the last resort. docs/decisions.md says what the
  first form cost and what the limit still is.
- Finding 1: a file kept in `recovered/` has its own name after the
  number (`1-f.txt`, `hold_recovered`, crates/core/src/engine/startup.rs),
  and the window's listing starts with the path it had.
- For crates/cli's owner: the status line counts every kept file as
  "N recovered after a crash". Some are now kept for another reason
  (a folder moved or removed during a check), and each row's reason
  and original path say which; the wording and a way to show the
  reason and the path are the client's to change.
- E96's third form (the simulator's seed 157172, a hang, on main too):
  Hearth moves an item into a folder the person has replaced with a
  file, unseen. The disk refused the rename, only the item's own
  folder was read, and the same move was planned at every step for
  ever. The folder it goes into is read too now (`op_move_local`).
  Regression test
  `e96_an_item_hearth_moved_into_a_folder_replaced_by_a_file_does_not_spin`
  (a file and a folder, the rules of ext4, APFS and NTFS; before the
  fix it does not settle).
- Tests: crates/core/src/tests/e96_window_folder_gone.rs, now six:
  the two scenes end with the save in the tree and on Hearth; the
  conflict copy is recorded; the last resort keeps the name and lists
  the path; and the window stopped at every write after the folder
  went, as a kill and as a power cut (the review's note 5).
- E101, found by the new cut-at-every-call test (a hang, in main's
  code too): a folder the disk refused the read of (listed "cannot be
  read") and then removed by the person. Its note as not read stayed,
  so every read of the folder above queued it again, its own read
  found nothing and queued the folder above, and the two went round
  for ever with nothing else synced. A folder read gone now loses the
  note and that listing (`scan_folder`, crates/core/src/engine/scan.rs).
  Regression test
  `e101_a_folder_listed_as_not_readable_and_then_removed_does_not_spin`
  (denied and failing reads; before the fix it does not settle).
- The test kit's power cut put a file back into a folder the person
  had removed since (the file was then nowhere): a rename is undone
  only into a folder still reachable from the root
  (`FakeFs::name_free`), found by the stop-at-every-write test.
- The set on the answered head, with main 8741582 merged in, on the
  test machine: fmt clean, clippy clean (the workspace, and the
  simulator with the model), core 1,096 passed (6 ignored) with the cut
  matrices, the simulator's tests with the model all passed, quick 0
  to 199: 0 failed, no difference from its list. A fresh range, 158000
  to 158399: 6 of 400 fail (158095, 158145, 158177, 158241, 158285,
  158366), the same six with the same lines on main 8741582 run beside
  it, and the same totals (175,941 engine steps, 83,223 requests). Not
  classed yet. The simulator's tests, the quick set and the fresh range
  ran on the commit before two clippy items in the window's tests and
  the split of one function for its length; fmt, clippy and the core
  ran again after them.
- The reader's five seeds of 157000 to 157399 are written up in
  docs/sim-findings.md: 157172 fixed here; 157344 is the world
  judge's, not a loss; 157123 the model's; 157279 replayed and
  taken for the world judge's; 157143 shrunk, not yet traced.
- Still to class, from the readers' ranges: 188661, 188715, 188767
  (the same on main), 187425, and the six of 158000 above.
- Re-read and approved at 0046860, merged: review in
  docs/reviews/2026-12-16-engine-folder-gone.md (the re-reading's runs
  at its end), answers beside it. The re-reading's range 159000 to
  159399 adds four to class (159023, 159033, 159254, 159277), the same
  on main 8741582; 159033 stops the engine on a store constraint.

## 2026-12-15: the 7-day soak again, from zero (branch soak-guard)

The soak started 2026-12-10 (engine f6c2a91, Hearth 9bfe62098) ran 47
rounds, every one equal to the script's record, memory, handles and
database sizes flat. On 2026-12-12 at 17:02 (the bench machine's clock) its
Postgres, Valkey and second machine (hs-e2e-pg-245137,
hs-e2e-kv-245137, hearth-e2e-b-245636) were removed by hand during the
clean-up of a 73 GB copy on the bench machine, taken for two-day-old test
leftovers. The script saw it at its next reboot of b (17:11, "No such
container") and stopped with exit 1. No out-of-memory kill, no reboot,
no full disk, and no fault of the engine. Nothing told anyone for five
days. Kept in ~/sync-soak-20261210 on the bench machine.

- The run's containers are named after it and labelled (sync-soak-pg,
  -kv, -b; `hearth.keep`), through with-hearth.sh's `HEARTH_E2E_NAME`
  and sync_e2e.py's `--run-name`. The label `hearth-ci.slot` keeps
  the bench runner's clean-up after a test-bed job (which removes unlabelled
  containers made since that job began) off them.
- tools/e2e/soak-run.sh launches it and writes `status` (running,
  passed, failed; pid, start, end, commits); the run's folder is kept
  at the end, so soak.csv survives a pass.
- tools/e2e/soak-watch.py runs hourly on the coordinator's server
  (sync-soak-watch.timer) and mails once, the way the backup alerts
  do, on a failed, dead or stalled soak, a missing container, or a
  machine silent for 6 hours; once on a pass. Its last look is in
  MARKER-FILE. Tried on the bench machine with a
  stand-in mailer: a 3-minute soak that passed (one mail), and one
  whose Postgres was removed (one mail, not repeated). The SMTP login
  of the real path was checked; no real mail was sent.
- Hearth main now makes Documents, Music, Photos and Videos in every
  new account (37c7a55da); the script refused that account as not
  empty. At the first settle it now takes such empty top-level folders
  into its record; a file or anything deeper still stops the run.
- with-hearth.sh --build with a relative PROGRAM put the program
  inside the sources and failed; the scratch folder is now absolute.

Running now: engine main 09f758b, Hearth main 1e8e5a63a (snapshot
130da68 in ~/sync-soak/hearth-src), from 2026-12-14 21:11:46 on the
Dell's clock (2026-12-15 03:11 CET) to 2026-12-21 21:11:46 (2026-12-22
03:11 CET).

## 2026-12-15: E96, a folder gone from under a step (branch engine-folder-gone, on engine-folder-keeps-name)

From the range the third reader of E90 ran (133000 to 133399, classed
in docs/sim-findings.md). Built against the contract at the `CONTRACT`
pin (unchanged). No public type of the core changed.

- E96 (quick seed 133184, a hang): a folder to be made on the disk, or
  a downloaded file to be put in place, inside a folder that is no
  longer there (the person removed it or put a file in its place, with
  no word from the watcher). The disk's refusal was answered by
  planning again from the same pictures, so the same step ran at every
  round for ever (the making tried again; the file read from Hearth
  again), and nothing else synced. Now the folder that refused is read
  first (`op_mkdir_local`, `download_land`, crates/core/src/engine/exec.rs:
  `Fail::replan().rescan(..)` for `not_there`, as an upload's read has
  had since E57).
- Regression test
  `e96_a_folder_to_be_made_in_a_folder_replaced_by_a_file_does_not_spin`
  (four scenes; it fails before the fix, not settled, for the folder
  and for the file each). The shrunk seed is archived `fixed`.
- The two other places that move a file out of the engine's temporary
  name, looked at with scenes (the coordinator's ask): a replaced
  file's conflict copy, and a file a removal puts back, each with a
  save landing in it under the temporary name, the placing cut, and
  the folder then moved away or removed by the person. Both ended the
  same way, and badly: the window (R24) holds every read, so nothing
  ever learned where the folder had gone; every try asked for a place
  in a folder that was not there; the person's file stayed under
  `.hearthsync/tmp/` listed `refused`, and nothing else synced on the
  device, for good (2,499 tries in the test's 5,000 steps). Now, when
  the forced put-back of the third try fails and the item's folder is
  not on the disk, the file goes to `.hearthsync/recovered/`, listed
  `recovered`, never unlinked, the window closes and the folders are
  read (`fail_op`, `window_folder_gone`). Tests:
  crates/core/src/tests/e96_window_folder_gone.rs (two scenes, the
  folder moved and removed; both fail before, not settled, and pass
  now).
- E98 (quick seed 144215) was first fixed here and then taken to a
  branch of its own off main, where it merged (below); this branch
  holds main's form of it.
- E99 (quick seed 144352, the engine's own I8 and I10, on main too):
  an item has one listing, and a folder's "cannot be read" took the
  place of the reason it was listed for before (a name Hearth
  refuses). When the folder could be read again that listing went and
  nothing decided the folder anew: it stayed unsynced and unlisted,
  and what was in it was listed `stuck`. The read that ends the
  listing now marks the folder to be decided again
  (`scan_folder`, crates/core/src/engine/scan.rs). Regression test
  `e99_a_folder_listed_for_its_name_is_listed_so_again_after_a_denial_ends`
  (ext4's and NTFS's rules; it fails before the fix with the file
  listed `stuck`). The shrunk seed is archived `fixed`; its replay
  with the model runs with the branch's set. Core 1,084 passed.
- Seeds 133277 and 131249 read to their ends: both the model's
  (docs/sim-findings.md); 133277 leaves one question for the contract.
- On the head with main e4cde5a and the branch below merged in, on
  the test machine: fmt and clippy clean, core 1,089 passed (6
  ignored), the cut matrix among them, the simulator's tests with the
  model all passed (the archive with E96's and E99's seeds), quick 0
  to 199, 0 failed, no difference from its list. A fresh range, 154000
  to 154399: 3 of 400 fail (154043, 154109, 154256), the same three
  with the same findings on main fd210f7 run beside it (193,035 engine
  steps here, 193,017 on main; not traced seed by seed). Older, not
  classed; 154256 is the model's I1.
- Reviewed, answered, re-read and merged: see the entry above.

## 2026-12-15: where the engine's branches stand (evening)

Six branches, each on the one before, none merged, each waiting for its
own second reader in this order: engine-reliable (E90; its second
reading's finding 6 answered, the re-reading asked for), engine-cuts
(the cut matrix), engine-listings (E91, E92), engine-looks (the plan's
third piece, `Engine::at_name`), engine-listed-below (E93, E94, the
classing of the unread seeds), engine-folder-keeps-name (E95, the
lead's ruling). All hold main fcacdc6.

- Running on the test machine when this was written: the whole set of
  each of the five upper branches on its merged head, one after
  another, each with a fresh range of 400 seeds (136000, 137000,
  138000, 139000, 140000) and main beside it on the same range
  (hearth-sync-wt/engine-reliable-out/final-chain.sh; logs
  fin-<branch>-*.log and main-fresh-<range>.log there). A branch's
  entry gets its figures when its set ends; a failure in a fresh range
  that main does not share is read before its reader is asked for.
- Next, in order: the readers one at a time as each branch below
  merges; then 90935 (the last open seed of the listings family; what
  it needs is in the entry below), seed 131249's open question (the
  root after a deleted database; docs/sim-findings.md), the world
  judge's own faults found by the classing (a person's file in
  `.hearthsync/` read as the engine's copy: 91809, 74193, 131107; a
  number handed out again read as a move: 131187; the edge judged by
  path: 131150; a conflict copy held against a folder's delete: 90556;
  a clash below a folder held under another name: 74299), the plan's
  fourth piece (74357 with 90697, 92529, 93787), and the write-ups for
  the model's author (90757, 91100, 91405, 91871, 74273, 74038, 74345,
  131111).
- Not started: the Linux desktop's end-to-end run and Flatpak build on
  the merged engine (they wait for the merges), the Mac disk layer, the
  Windows branch's remaining items.

## 2026-12-15: a folder put in place of a file Hearth edited keeps the name (branch engine-folder-keeps-name, on engine-listed-below)

The lead's ruling on quick seeds 90343 and 91805 (docs/decisions.md,
2026-12-15, citing the plan's 3.5 and R11): the model was right. Built
against the contract at the `CONTRACT` pin (unchanged). No public type
of the core changed.

- E95: a file edited on Hearth while the device's person replaces it
  with a folder of the same name. The folder now keeps the name, and
  Hearth's file steps aside on Hearth under a conflict copy's name (a
  rename with its condition, the operation R11 had), then comes down
  there (`Planner::folder_put_in_place_of_hearths_file`, asked in
  `check_local_target` and `check_remote_target`). Before, the folder
  stepped aside on the device. Where the mount refuses the rename the
  ruling on seed 21452 stands.
- Regression tests: crates/core/src/tests/e95_folder_in_place_of_an_edited_file.rs
  (both seeds' scenes; three kinds of volume; the folder empty and
  not). They fail on engine-listed-below 9a04868 (the folder not at
  its name) and pass here; core 1,078 passed, 6 ignored. Both shrunk
  seeds are archived `fixed` and pass with the model.
- For the reviewer, two tests that held the old outcome now hold the
  ruling's (crates/core/src/tests/rv9.rs:
  `rv9_a_download_listed_for_space_and_the_file_replaced_by_a_folder`,
  `rv9_a_download_listed_for_space_stays_listed_while_the_disk_is_full`):
  their scene is this case with a full disk, and their texts say what
  they held before. No judge of the simulator changed.
- After the branches below it merged (main e4cde5a, in this branch;
  the code under test is that of the set's head, the merges since
  brought documents and one test's assertion), on the test machine:
  fmt and clippy clean, core 1,085 passed (6 ignored), the cut matrix
  among them, the simulator's tests with the model all passed, quick 0
  to 199, 0 failed, no difference from its list. A fresh range, 153000
  to 153399: 0 of 400 fail. Main run beside it (ec4af49 then) failed
  one, 153150, which is E93's fault (an engine-named file below an
  ignored folder), merged since.
- The second reader did not approve it
  (docs/reviews/2026-12-16-engine-folder-keeps-name.md, answered beside
  it), with two findings, both fixed at causes that were there before
  this branch and that its scenes were the first to reach. A folder's
  "cannot be read" listing was ended only by the run that remembered
  the refusal, so after a start it stood for good where the folder
  had no plan of its own: the read that succeeds now ends the listing
  it finds. And the looks' listing of a folder (since the review of
  the looks) was made by transfers' steps ahead of batches about other
  items in the folder: it now waits for every batch committed (I11).
  The reader's scene is the cut matrix's seventeenth; the two-device
  scenario is a named regression with its `expect` lines. With either
  fix out the matrix fails (and the named test, or the scenario's
  I11). For the reviewer of the simulator: one scenario added
  (`regressions/e95-two-devices-put-folders-in-place-of-a-file-hearth-edited`);
  no judge changed. The test kit gained `FakeRemote::client_write_at`
  (a file written on Hearth with a real modification time).
- Re-read and approved at 6971dd6, merged: review in
  docs/reviews/2026-12-16-engine-folder-keeps-name.md (the re-reading's
  runs at its end), answers beside it.

## 2026-12-15: listed below what the device leaves out (branch engine-listed-below, on engine-looks)

The seeds of 90000 to 93999 that the hand-over left unread are classed
(docs/sim-findings.md, "The seeds of 90000 to 93999 not read before"):
91527 fixed as E92 (branch engine-listings), 90132, 90133 and 90935
here (E93, E94, E97), 90343 and 91805 one question for a
ruling, 90757, 91100, 91405 and 91871 the model's, 91809 and 90556 the
world judge's own, 90166 the contract's stated limit (a restore the
guard never finds). Built against the contract at the `CONTRACT` pin
(unchanged). No public type of the core changed.

- E93 (quick seed 90132): an entry on Hearth bearing one of the
  engine's names, in a folder the device ignores, was listed
  `engine_name`. Hearth's side of an entry is now left out with an
  ignored folder above it before its own name is judged
  (`Planner::remote_filtered`). Regression test
  `e93_an_engine_named_file_below_an_ignored_folder_is_not_listed`
  (ext4's, APFS's and NTFS's rules; a file of that name where the
  device does sync is still listed). The shrunk seed is archived
  `fixed` and passes with the model (it fails on main 478b5df with
  the listing); core 1,075 passed, 6 ignored. Clippy, fmt and the
  simulator's sets run with the branch's set.
- E94 (quick seed 90133): a folder of the person's at the top of
  home, listed `e2ee_required`, stayed listed so when a mount came to
  its place. The policy's hold in `Planner::mkdir_remote` no longer
  applies at a pending mount's place, so the ordinary rule lists the
  folder `mount_place_taken`. Regression test
  `e94_a_refused_top_folder_at_a_place_a_mount_takes_is_listed_for_the_mount`
  (fails before the fix, listed `e2ee_required`; the 12 tests of the
  policy pass). The shrunk seed is archived `fixed`.
- E97 (quick seed 90935): a second spelling inside a folder listed
  `e2ee_required` was listed `name_clash` beside it. The listings by
  path below such a folder now follow the folder's listing
  (`Engine::path_listings_follow_a_policy_listing`, asked of every
  batch in `commit`): they go when the folder is listed, the reads hold
  them back while it is (`below_a_folder_listed_for_the_policy`), and
  the folder is read through again when its listing ends, so that they
  are said then. Regression test
  `e97_a_second_spelling_below_a_refused_top_folder_is_not_listed_on_its_own`
  (NTFS's rules; before and after the policy lifts). The shrunk seed
  is archived `fixed` and passes with the model; core 1,077 passed.
  The listings' family of 90000 to 93999 has no open seed left.
- After the branches below it merged (main fd210f7, in this branch;
  the code under test is that of 581a778, the merges since brought
  one test's assertion and documents), on the test machine: fmt and
  clippy clean, core 1,083 passed (6 ignored), the cut matrix among
  them, the simulator's tests with the model all passed, quick 0 to
  199, 0 failed, no difference from its list. A fresh range, 152000
  to 152399: 4 of 400 fail (152035, 152119, 152146, 152203), the same
  four with the same findings on main run beside it (main ec4af49
  then, before the looks merged: 182,321 engine steps there, 183,187
  here; main fd210f7 is run on the range again for the totals). Older,
  not classed; 152203 is the model's I1.
- Reviewed and approved (docs/reviews/2026-12-16-engine-listed-below.md;
  the reader's fresh range 171000 to 171399 fails the same two seeds as
  main fd210f7, with the same lines); merged.

## 2026-12-15: one answer to what a read holds at a name (branch engine-looks, on engine-listings)

The plan's third piece (docs/plans/engine-reliable.md,
docs/decisions.md). Built against the contract at the `CONTRACT` pin
(unchanged). No public type of the core changed.

- `Engine::at_name` (crates/core/src/engine/exec/at_name.rs): what a
  read of a folder would hold at a name's key, under the name the disk
  holds, and whether a read pictures it; the reader sorts by the same
  `rank_among_spellings`. E89's rules (the name at the key, never a
  hard link's other name; the ignore rules on the name held) are its
  rules, for every look that asks.
- Asked by: the look before a delete on Hearth (`back_at_its_name`),
  the look before a folder is made on Hearth and before a move is sent
  (`pictured_still_at_its_name`), and the check that a case-only rename
  was made (`spelled_as_on_disk` is gone). The other looks are listed
  in docs/decisions.md with why they need not.
- Two faults of E89's kind closed by it, each with a regression test
  (crates/core/src/tests/at_name.rs, on APFS's and NTFS's rules; both
  fail on engine-listings 7800b0b and pass here): a new folder renamed
  by case alone to an ignored name before its making was made on
  Hearth under the name it had left and deleted there afterwards; a
  moved file renamed so before its move was sent was moved on Hearth
  first. Nothing was lost by either; Hearth was told of items the
  device ignores.
- Cost: docs/performance.md. Nothing added where case is part of the
  name (a third test holds that no folder is listed); one listing per
  folder made and per move sent on volumes that fold case.
- On the test machine: core 1,071 passed, 6 ignored; clippy on the
  workspace and fmt clean. The simulator's sets are run on this head
  and again when the branches below it are merged.
- After engine-cuts and engine-listings merged (main 05cc1bf, in this
  branch), on the test machine: fmt and clippy clean, core 1,074
  passed (6 ignored), the cut matrix among them, the simulator's tests
  with the model all passed, quick 0 to 199, 0 failed, no difference
  from its list. A fresh range, 145000 to 145399: 5 of 400 fail
  (145011, 145157, 145165, 145191, 145197), the same five with the
  same findings on main 05cc1bf run beside it. The totals differ
  (192,604 engine steps and 91,788 requests here; 192,642 and 91,806
  on main) in two seeds only, as the second reader traced: 145358 and
  145322. In each a device on a volume that folds case makes a folder
  on Hearth after a `crash <n>` fault is armed; the look before that
  making now lists the folder, one disk call more, so the n-th call,
  where the kill is armed, comes one call earlier, and the same work
  follows at other times. No write is lost or held; it is AGENTS.md's
  "a change to how many disk calls a step makes moves every fault a
  scenario arms at the n-th call".
- The second reader did not approve it
  (docs/reviews/2026-12-16-engine-looks.md; answered beside it). Two
  findings blocked. `at_name` chose not to list by case-sensitivity
  alone, and APFS formatted case-sensitive still takes the forms of a
  name for one: it lists now wherever the volume may answer for
  another spelling (`VolumeRules::answers_for_another_spelling`, a new
  method of a public type; no other public type changed). And the
  looks by number, size and times were left out for a reason that does
  not hold on NTFS (no change time there): the steps that upload,
  replace, remove, move or step aside a file now ask the folder
  (`renamed_out_of_its_picture`), with tests on APFS's and NTFS's
  rules, the latter also with a disk that reports no change time (the
  test kit's `change_times`). For the reader: one test's count changed
  with it (`names_by_code_point::a_name_left_that_no_spelling_waits_for_reads_no_folder`
  allows the move's own look one listing), and what is below a folder
  parked under a moving name is not judged by the ignore rules (two
  kept regressions of the property tests looped when it was).
  On the answered head, on the test machine: fmt and clippy clean
  (after one more commit that only turns a condition round and
  formats, with the looks' tests run again on it), core 1,078 passed
  (6 ignored), the simulator's tests with the model all passed, quick
  0 to 199, 0 failed, no difference from its list. A fresh range,
  151000 to 151399: 8 of 400 fail (151077, 151136, 151149, 151229,
  151279, 151314, 151373, 151389), the same eight with the same
  findings on main 05cc1bf run beside it. The totals differ (192,170
  engine steps, 90,286 requests and 240 crashes here; 192,078, 90,282
  and 237 on main) in 15 seeds, all of which pass on both heads, as
  the second reading traced (docs/reviews/2026-12-16-engine-looks.md,
  "151000 to 151399, traced"). In 14 of them a `crash <n>` or
  `power-cut <n>` fires at an earlier step here, because the looks
  list folders before more steps; every interrupted act is finished
  after the restart. In one, 151360, a look turns a step back, and
  rightly: an upload waits offline, the person deletes the file and
  makes a new one at the name, and the upload's look finds an item
  that is not the pictured one, so the new file is planned as it is
  (main sends the old operation once more and comes to the same file
  later). No write is lost or held back in any of them. The eight
  failures are older, not classed; 151136 (the world's I2), 151077
  (I9) and 151314 (a loop) were read first (docs/sim-findings.md on
  the branches above).
- The second reading accepted findings 1 and 2 and asked for three
  small things, done: `names_by_code_point`'s count is exactly one
  listing again; the decision no longer says the held-name call waits
  for a measurement; and the paragraph above is the reader's trace.
- Reviewed a third time at ca69e8c (docs/reviews/2026-12-16-engine-looks.md):
  approved; on the head with main ec4af49 merged, the simulator's
  tests, quick 0 to 199 and the named set as listed, the archive
  passed, and the reader's fresh range 163000 to 163399 fails the same
  six as main; merged by the reader.

## 2026-12-16: E98 merged after its review

- Read twice by the second reader (docs/reviews/2026-12-16-engine-removed-mount.md):
  at 06a7188 not approved (a move into a removed share looped; the
  rule was stated twice), at ce2108a approved, both fixed. The fresh
  range 152400 to 152799 fails the same five seeds as main 05cc1bf.
- Open for the lead (the review's note 8, also on main): a home file
  put into the person's own folder at a removed share's place is
  deleted from home on Hearth (its trash holds it; the device keeps it).

## 2026-12-15: E98, nothing journalled is sent into a share whose folder was removed (branch engine-removed-mount, off main)

Taken ahead of the other branches at the coordinator's word: it loses
data on Hearth. Built against the contract at the `CONTRACT` pin
(unchanged). No public type of the core changed.

- E98 (quick seed 144215, the world's I3, on main 4caeb20): offline, a
  person replaces a file in a share with a folder, then removes the
  share's folder from the device. The device had journalled the file's
  delete when the file was replaced, and sent it after the folder was
  gone. The planner plans nothing for a mount whose folder the person
  removed (the ruling of 2026-12-02); an operation already in the
  journal was not covered. In the seed the share keeps neither trash
  nor versions: the content left Hearth for good, and the other
  devices with it.
- The fix (docs/decisions.md): a planned write to Hearth for an item
  of a mount whose folder is removed is dropped at its step, before
  any request, and the node planned again (`mount_folder_removed`,
  crates/core/src/engine/exec.rs).
- Regression test
  `e98_a_delete_journalled_before_the_shares_folder_was_removed_is_not_sent`
  (crates/core/src/tests/e98_write_into_a_removed_mount.rs): it fails
  without the fix with `delete_file` sent. The shrunk seed is archived
  `fixed`.
- On the test machine, with main 05cc1bf merged in: the test fails on
  main with `delete_file` sent and passes here; the seed passes with
  the model; fmt and clippy clean; core 1,072 passed (6 ignored), the
  cut matrix among them; the simulator's tests with the model all
  passed; quick 0 to 199, 0 failed, no difference from its list. A
  fresh range, 149000 to 149399: 3 of 400 fail (149015, 149017,
  149387), the same three with the same findings, engine steps
  (191,074) and requests on main 05cc1bf run beside it.
- The second reader did not approve it
  (docs/reviews/2026-12-16-engine-removed-mount.md, answered beside
  it): a file of another mount moved into the share before its folder
  was removed had its move planned again without end (on main too),
  and the step's rule was a copy of the planner's. Both done: the
  planner holds such an item with the mount
  (`moved_into_a_removed_mount`; test
  `e98_a_move_into_a_share_whose_folder_was_then_removed_is_not_sent_and_settles`,
  which does not settle without it), and one function says when a
  mount's folder is removed (`view::mount_folder_removed`).
  On the answered head, on the test machine: fmt and clippy clean,
  core 1,073 passed (6 ignored), the simulator's tests with the model
  all passed, quick 0 to 199, 0 failed, no difference from its list. A
  fresh range, 150000 to 150399: 5 of 400 fail (150078, 150095,
  150185, 150304, 150318), the same five with the same findings on
  main 05cc1bf run beside it (191,622 engine steps here, 191,623 on
  main; the same requests). Older, not classed; 150304 is the model's
  I1 and is read first.
- Not merged: it waits for the re-reading.
## 2026-12-15: E91, a listing that follows its item (branch engine-listings, on engine-cuts)

The first step of the plan's fifth piece (docs/plans/engine-reliable.md).
No public type of the core changed.

- E91 (quick seeds 90363 and 92155): a folder listed `e2ee_required` at
  the top of home, moved by the person into another folder, kept that
  listing under its new path for good. A wait now ends such a listing
  when the item is no longer a folder at the top of home that Hearth
  does not hold (`wait_ends_listing`, crates/core/src/engine/plan_pass.rs).
  Regression test in crates/core/src/tests/p_e2ee_required.rs (fails
  before the fix with both paths listed; the 11 tests of the policy
  pass). Both shrunk seeds archived `fixed`.
- E92 (quick seed 91527; the new owner's, 2026-12-15): a folder the
  person deleted whose delete Hearth refuses for a lock (423, a lock on
  the folder or on anything below it). Everything in the folder waited
  for the folder's one request; with that refused nothing was coming,
  and a file the person had deleted stayed on Hearth, listed `stuck`.
  Now what is below a folder listed `locked` for its delete goes on its
  own (`Planner::under_whole_delete`, crates/core/src/plan/mod.rs), each
  behind its own condition; the folder stays listed and goes when the
  lock ends. Two regression tests
  (crates/core/src/tests/e92_retyped_folder_delete_refused.rs: the
  seed's scene, and a lock on one file of the folder). The first scene
  written for it passed on the unfixed engine because the test kit's
  Hearth did not refuse a locked folder's delete (nor a locked file's):
  it does now (crates/core/src/testkit/remote.rs), and with that alone
  the scene fails as the seed does. The shrunk seed is archived
  `fixed` and passes with the model. Core 1,070 passed with it.
- On the head with main 5a63096 and engine-cuts merged in, on the test
  machine: fmt and clippy clean, core 1,071 passed (6 ignored), the
  simulator's tests with the model all passed, quick 0 to 199, 0
  failed, no difference from its list. A fresh range, 137000 to
  137399: 5 of 400 fail (137023, 137089, 137258, 137283, 137376), the
  same five with the same findings on main 5a63096 run beside it
  (192,457 engine steps on both; one request fewer here). Older, not
  classed; 137376 is the world's I2 and is read first.
- After engine-cuts merged (main 4caeb20, in this branch; the kit's
  power cut now loses unflushed content, and the cut matrix runs here
  too), on the test machine: fmt and clippy clean, core 1,071 passed
  (6 ignored), the simulator's tests with the model all passed, quick
  0 to 199, 0 failed, no difference from its list. A fresh range,
  144000 to 144399: 7 of 400 fail (144075, 144170, 144210, 144215,
  144239, 144352, 144397), the same seven with the same findings,
  engine steps (190,250) and requests on main run beside it. Older,
  not classed; 144215 (the world's I3) and 144352 (the engine's own I8
  and I10) are read first.
- Reviewed by a second reader at f66e5f7
  (docs/reviews/2026-12-16-engine-listings.md): approved, three notes
  needing no answer; its fresh range, 147200 to 147599, 4 of 400 fail, the
  same four with the same steps and requests on main 4caeb20; merged
  by the reader.
- Seeds of the same family still open: 90935 (a name clash listed below
  a refused top folder), 90133 (`e2ee_required` where
  `mount_place_taken` is true), 90132.

## 2026-12-15: every act on the disk cut on purpose (branch engine-cuts, on engine-reliable)

The plan's second piece (docs/plans/engine-reliable.md,
docs/decisions.md 2026-12-15). Built against the contract at the
`CONTRACT` pin (unchanged). No public type of the core changed.

- `tests::cut_matrix` (crates/core/src/tests/cut_matrix.rs): 15 scenes
  (16 since the review),
  one for every way the engine changes the disk (a folder or a file
  moved, renamed by case alone, a folder made, a file replaced, a file
  or a folder deleted, and four where the person's change stands beside
  Hearth's, so that an item steps aside or is looked at under a
  temporary name), on four kinds of volume (with and without birth
  times, numbers reused on both; the two that fold case). Each scene
  runs uncut, then with every call of the disk failing in turn (the
  same engine going on, and a new one started), and with the engine
  stopped at every write to its store (as a process killed, and as a
  power cut that loses what was not flushed). Every run must end as the
  uncut run: the same files on both sides, the same listings, and no
  request that removes, moves or makes anything on Hearth that the
  uncut run did not send.
- What it finds on main 478b5df: E90 again (16 of 3,880 call cuts, 8 of
  3,214 stops, all on the volume without birth times), and one new
  fault of the same kind, in a step aside: the copy's rename cut after
  the rename and before its record is renamed a second time when the
  step is tried again, so the copy ends under a second name and no
  conflict is recorded (4 call cuts, one per volume; nothing lost).
- The fix, by E90's rule: the copy's name is written into the
  operation's row before the rename (`op_aside_local`), the step
  finishes its record from the row (`aside_already_made`,
  `aside_record`), a start and a resync keep such an operation
  (`start_recover`, `begun_on_disk`), and the read's journal rule knows
  it (`moved_here_by_the_journal`). The matrix is its regression test.
- AGENTS.md has the rule for whoever adds a step that changes the disk.
- On the test machine, at the head with engine-reliable's answered
  review merged in: both matrices pass (every call failing, then news
  of everything, a start, or no news before the retry; every write
  stopped, as a kill and as a power cut); core 1,067 passed, 6 ignored;
  clippy on the workspace and fmt clean. Before that merge: the
  simulator's tests with the model all passed and quick 0 to 199 had 0
  failed, no difference from its list; a fresh range, 121000 to 121399,
  fails ten seeds (121011, 121017, 121019, 121055, 121099, 121122,
  121171, 121190, 121350, 121373), the same ten with the same findings
  on main 2926cf3 run beside it, so this branch changes no outcome
  there; they are older, not classed. The simulator's sets are run
  again on the merged head before its reading.
- After engine-reliable merged (main 5a63096, which is in this branch;
  the code under test is the same as at bb06fe4, the merge after it
  brought documents only), on the test machine: both matrices pass,
  fmt and clippy clean, core 1,068 passed (6 ignored), the simulator's
  tests with the model all passed, quick 0 to 199, 0 failed, no
  difference from its list. A fresh range, 136000 to 136399: 6 of 400
  fail (136025, 136140, 136209, 136287, 136352, 136381), the same six
  with the same findings and the same count of engine steps (192,676)
  on main 5a63096 run beside it: this branch changes no outcome there.
  They are older, not classed yet.
- The second reader did not approve it
  (docs/reviews/2026-12-15-engine-cuts.md; answered in the file beside
  it): the matrix did not compare the conflicts, two parts of the fix
  were held by no run, and its power cut lost names only. All three
  are done. The matrix now compares the folders, the recorded
  conflicts and the recovered files as well; it has a sixteenth scene
  (an empty folder that steps aside); its power cut loses unflushed
  content (the test kit's disk) and any suffix of the store's pending
  batches. With the conflicts compared it found two more faults of
  the branch's own kind, both fixed: a download's conflict copy, and a
  step aside made on Hearth, each left with no conflict recorded after
  a cut between the act and its record (I9; nothing lost). Seven
  changes of the engine were tried against it, the review's five and
  two more: each fails it. No public type of the core changed.
  On the answered head, on the test machine: both matrices pass (7,020
  call cuts, 8,703 stops), fmt and clippy clean, core 1,068 passed (6
  ignored), the simulator's tests with the model all passed, quick 0
  to 199, 0 failed, no difference from its list. A fresh range, 143000
  to 143399: 4 of 400 fail (143094, 143189, 143213, 143267), the same
  four with the same findings, engine steps (190,926) and requests on
  main 5a63096 run beside it. Older, not classed.
- Merged after the second reader's second reading approved it
  (docs/reviews/2026-12-15-engine-cuts.md, "Second reading"): every
  change it tried against the new matrix fails it, and its fresh
  range, 144000 to 144399, fails the same seven seeds as main 5a63096
  with the same lines and steps.

## 2026-12-15: E90, the journal as the witness of the engine's own renames (branch engine-reliable, merged)

The engine and the desktop sync have a new owner (the coordinator's
hand-over of 2026-12-16). The plan for reliable sync on Linux, Mac and
Windows is docs/plans/engine-reliable.md: where the engine is fragile as
a whole (four weak spots), the pieces that rewrite them, and the order
of release. This is its first piece. Built against the contract at the
`CONTRACT` pin (unchanged). No public type of the core changed.

- E90 (quick seed 93806, the first of the 45 failing seeds of 90000 to
  93999 taken, because a device deleted on Hearth what no person had
  deleted): a move on the disk that follows Hearth, cut off from its
  record by a stop or a failed call, was found again only by the
  folder's identity. On a volume without birth times an empty folder is
  never read as moved, so the old name read as the person's delete and
  the folder at the target as new, and the device sent `delete_folder`
  and `make_folder`. Now the operation's row is the witness
  (docs/decisions.md, 2026-12-15): a read takes a folder found at the
  target of a move in the journal, under the moved folder's number, for
  that folder (`Engine::moved_here_by_the_journal`,
  crates/core/src/engine/scan.rs), and the move's step, finding the old
  name empty and the item at the target, finishes the record
  (`op_move_local`).
- Regression test:
  `e90_a_folder_the_engine_moved_is_not_deleted_on_hearth_after_a_cut_before_the_record`
  (crates/core/src/tests/e90_own_move_after_a_stop.rs; 16 scenes: with
  and without birth times, the folder empty and not, inside home and
  into a share, with a start and without). On main 478b5df it fails
  with `delete_folder`, `make_folder` sent; here it passes. The shrunk
  seed is archived `fixed`
  (crates/sim/seeds/e90-93806-a-folder-moved-by-hearth-is-not-deleted-after-a-stop.txt)
  and written up in docs/sim-findings.md.
- On the bench machine (the bench runner): core 1,059 passed, 6 ignored;
  clippy on the workspace and fmt clean; the simulator's tests with the
  model all passed (the named scenarios, the names corpus, the seed
  archive with the new seed, determinism, the judges); the quick set 0
  to 199, 0 of 200 failed, no difference from its list. A fresh range, 120000 to 120399: 5 of 400 fail
  (120003, 120049, 120055, 120079, 120215), each with the same finding
  on main 478b5df run beside it, so E90 changes no outcome there; they
  are older faults, not classed yet (for Hearth's docs/todo.md with the
  45 of 90000 to 93999).
- After main 2926cf3 (E89) was merged in (head af03f34), run again:
  fmt and clippy clean, core 1,062 passed (6 ignored), the simulator's
  tests with the model all passed, quick 0 to 199, 0 failed, no
  difference from its list.
- The second reader's review (docs/reviews/2026-12-15-engine-reliable.md)
  did not approve it: two findings blocked, three to fix or answer.
  Answered in docs/reviews/2026-12-15-engine-reliable-answers.md. Its
  scenes of news told one folder at a time found one more fault (the
  quiet period confirmed an item gone while its move stood in the
  journal: a delete sent for the engine's own rename, of a file as of a
  folder), fixed with the rest: `moved_to_by_the_journal`,
  `folder_the_engine_moved`, `is_the_item_this_move_renamed`; the tests
  go on after the cut in five ways, for a folder, a file and a share's
  own folder, and three of the four fail with the step's half off.
  On the head with the answers: the four E90 tests pass, fmt and
  clippy clean, core 1,065 passed (6 ignored), the simulator's tests
  with the model all passed, quick 0 to 199, 0 failed, no difference
  from its list. A fresh range on this head, 122000 to 122399: 4 of
  400 fail (122174, 122234, 122291, 122379), the same four with the
  same findings on main 2926cf3 run beside it; older, not classed.
- The second reading (same file, "Second reading") accepted answers 1
  to 5 and blocked on one new finding, 6: the hold of an item at its
  move's target asked for the target folder's read at every settle, and
  when that folder could not be listed the engine never rested and
  synced nothing else. Fixed (`held_at_its_moves_target`,
  docs/decisions.md): the read is asked once per missing note; while
  the folder is listed as not readable or under a moving name the item
  stays held and nothing is queued (the folder's slow timer reads it);
  the hold comes before a full scan's confirmation too; after a read
  that was made and left the item missing, the rules as they were
  decide. Regression test
  `e90_an_item_held_at_a_target_that_cannot_be_listed_is_neither_spun_on_nor_deleted`
  (fails on a1b5482 with no rest in 200 steps; passes here, the five
  E90 tests together). The test kit's disk has `unlistable` (a folder
  whose listing alone is refused). No public type of the core changed.
  On the test machine at the head with main fcacdc6 merged in (the
  model's M34 to M36): fmt and clippy clean, core 1,066 passed (6
  ignored), the simulator's tests with the model all passed, quick 0
  to 199, 0 failed, no difference from its list. A fresh range,
  132000 to 132399: 2 of 400 fail (132010, the model's I3; 132179, the
  world's I8), the same two with the same findings on main fcacdc6 run
  beside it; older, not classed.
- Cost: none on the common path. The journal is asked, by node, only
  for a folder found under a known number at a new place whose identity
  the disk's readings could not prove (docs/decisions.md).
- Merged after the second reader's third reading approved it
  (docs/reviews/2026-12-15-engine-reliable.md, answers beside it). The
  reader's runs at a84c3be: fmt and clippy clean, core 1,066 passed,
  the simulator's tests with the model all passed, quick 0 to 199, 0
  failed; a fresh range of the reader's, 133000 to 133399, fails five
  seeds (133184, 133194, 133277, 133359, 133389), the same five with the
  same findings on main fcacdc6; older, not classed (Hearth
  docs/todo.md, Sync). The reader's earlier fresh range, 131000 to
  131399 at 01fefc8, failed five alike on main 2926cf3 (131107, 131111,
  131150, 131187, 131249).
- Next, on branch engine-cuts (on top of this one): the plan's piece 2,
  one test that cuts every act on the disk at every call and at every
  write to the store (`tests::cut_matrix`). On main it finds E90 again
  (16 of 3,880 call cuts, 8 of 3,214 stops) and one more of the same
  kind: a step aside cut after its rename is renamed a second time.
- The other seeds of 90000 to 93999 read so far, beyond the hand-over's
  classing (nothing fixed yet, each still to be confirmed by a replay
  before it is written up): 91527 looks like the engine's (after a
  folder's delete is refused 423, the file below it ends on Hearth, not
  on the device, listed `stuck`); 90132 is of the listings' family
  (something listed below a folder that sync leaves alone); 90531 and
  93955 look like the model's (the slow retry of a listed item after an
  hour; a download in flight whose folder Hearth renamed to an ignored
  name before the device had read the rename); 91887 looks like the
  model's too (the file was removed behind Hearth's back, I1's accepted
  risk); 90343 and 91805 need a ruling's reading (an item retyped on
  the device while Hearth edited it: which side keeps the name).
  Unread: 90166, 90556, 90757, 91100, 91405, 91809, 91871.
## 2026-12-15: M34 to M36 merged (model-fix-71k)

Merged after the second reader approved it with no finding to answer
(docs/reviews/2026-12-15-model-fix-71k.md; notes 1 to 4 need no
answer). The reader's runs on the bench machine at fb6ff91: the model's and the
simulator's tests (archive included) passed; the new tests fail on main
478b5df and pass on the branch; named 2,566 (1 failing, as listed),
quick 0 to 199 (none failing), seeds 71061, 71148 and 71282 and
`archive --model` pass; clippy clean; the mutation check: the
unmutated engine NOT CAUGHT, 27 of 30 mutants CAUGHT AS MEANT, the same
three MISSED ITS SCENARIO as on main 4478f3f (docs/sim-findings.md). The
merge with E89 (sim-seeds-71k) took this branch's seed headers
(`fixed`, outcome `pass`); the merged tree's tests and series were run
again before the push (below in this entry's commit message). Built
against the same `CONTRACT` pin. Open: the fresh range 74000 to 74399
(six failures, the same on main's model) is not classed (Hearth
docs/todo.md, Sync).

## 2026-12-15: M34 to M36, the model's three seeds of the fresh range 71000 to 71399 (branch model-fix-71k)

The three seeds that failed with the model alone on main 478b5df
(71061, 71148, 71282; the world's judge passed them) were the model's,
read against the plan and the contract; fixed in crates/model, written
up in docs/sim-findings.md ("M34 to M36 fixed in the model") and
docs/model.md. None is an engine finding (M36 was read against the
permissions row, I10 and R55: the model was wrong). The shrunk seeds,
first archived open on branch sim-seeds-71k, are carried here as
`fixed` (the same files; whichever branch merges second takes these
headers).

- M34 (I1, I2): where no synced row holds a removed file's content
  any more, the row the file stood for when its person moved it says
  which entry it was (`Removal::rows_when_moved`; I2's
  `unsynced_not_kept`). The seed 3852 companion now shows I2 still
  judging a content no row ever held (`c99`).
- M35 (the settled outcome): a content written into a file again is a
  new version; the "retired once" record is cleared for it.
- M36 (I10): a `read_only_create` folder lets go of a synced, unedited
  item whose entry Hearth deleted, as `mount_place_taken` does.

Tests: new `m34_...`, `m36_...` (check unit tests) and `m35_...`
(regressions) fail on 478b5df with the seeds' own messages and pass
here. On the bench machine: hearth-sync-model and hearth-sync-sim (feature
model) tests all passed, the archive included; clippy -D warnings and
fmt clean; the three seeds replay clean with `--model`. Built against
the contract at the `CONTRACT` pin (unchanged). The simulator's series
(named, quick 0 to 199, the range 71000 to 71399 and a fresh 74000 to
74399, all `--model`), on the bench machine: named 2566 with 0 differences from
known-failures.txt; quick 0 to 199 as quick-expected.txt; 71000 to
71399 fails only 71053 (E89, the engine's, fixed on sim-seeds-71k, not
on main); the fresh 74000 to 74399 fails six (74038, 74193, 74273,
74299, 74345, 74357), the very same six with the same reports on main's
model (478b5df): none comes from this change. They are not classed yet
(not shrunk or archived): for whoever takes the range next.
## 2026-12-15: E89 and the fresh range 71000 to 71399 merged (sim-seeds-71k)

Merged after the second reader's re-reading approved it
(docs/reviews/2026-12-15-sim-seeds-71k.md, answers beside it). The
first reading blocked on a hard link's other name being judged; it is
fixed, with two regression tests. Proof at 5ca26e9 on the test machine:
core 1,061 passed, clippy and fmt clean, the simulator's tests 204
passed, quick 0 to 199 with no difference from the list. Built against
the same `CONTRACT` pin as main. Still open: Hearth's docs/todo.md line
for 71000 to 71399 is to say merged; M34 to M36 wait for the model's
author; 90000 to 93999 are being classed on branch engine-reliable.

## 2026-12-15: E89 after its review, the runs made (branch sim-seeds-71k)

The hand-over's open runs are done; nothing of the engine changed since
dd05b14 (one line of the test kit formatted).

- The two regression tests of the review's finding 1
  (`e89r_a_file_linked_back_...`, `e89r_on_a_folding_volume_...` with
  its link named `a.txt`) fail on 1e0d14c, each with `delete_file` sent,
  and pass here.
- On the bench machine: core 1,061 passed (6 ignored); clippy clean; the
  simulator's tests with the model all passed (named scenarios, corpus,
  archive, determinism, judges); quick 0 to 199, 0 failed, no difference
  from the list.
- The answers (docs/reviews/2026-12-15-sim-seeds-71k-answers.md) say so.
  Waiting for the second reader's re-reading.
- The classing of 90000 to 93999 goes on under the plan
  docs/plans/engine-reliable.md (branch engine-reliable), where seed
  93806 is fixed as E90.

## 2026-12-15: handed over unfinished (branch sim-seeds-71k)

Stopped at the coordinator's word, mid-work. Where it stands:

- E89's review (docs/reviews/2026-12-15-sim-seeds-71k.md) blocked on
  finding 1: E89 picked a hard link's other, ignored name by file id
  and let a delete go to Hearth (a regression from 478b5df). Fixed in
  this commit, not re-read: the look judges the entry whose key is the
  asked name's, lists the folder only on volumes that fold case
  (performance.md has the counts), M34 reworded, answers beside the
  review. Proven: the reviewer's test
  (`e89r_a_file_linked_back_...`) fails on 1e0d14c; core 1,061 passed
  and clippy clean with the fix. Not run yet: the second test
  (`e89r_on_a_folding_volume_...`) with its final link name `a.txt` on
  1e0d14c and on the fix, fmt, and the named/quick/archive sets. Run
  those, then ask for the re-reading.
- Hearth's todo lists the 45 seeds (main 03845193d).
- Fresh range 90000 to 93999: 45 of 4,000 fail, all alike on 478b5df.
  All 45 shrunk; each replays (a shrunk quick seed needs a `# status:`
  line). Classed by root cause so far (from the replays; not yet written
  up per finding, nothing archived, no engine fix started):
  - Engine, likely (4 causes, 6 seeds): a crash right after a download
    followed a move between mounts deletes the moved folder on Hearth
    (93806, the world's I8 and the model's I1); listings below a top
    folder refused `e2ee_required` (90363, 92155 a refused folder moved
    into another keeps its own listing; 90935 a name clash listed
    inside); a mount moved on Hearth onto the person's refused folder
    gets `e2ee_required`, not `mount_place_taken` (90133);
    `confirm_replaced_root` returns Ok and keeps the pause when the
    marker cannot be written (a full disk), silently dropping the
    person's "go on" (90697, 92529, 93787; the runner side as well, see
    below).
  - Simulator's runner (2 causes, 2 seeds): a crash inside the confirm
    of a replaced root, then the runner answers the next "go on" with
    `resume`, not `confirm_replaced_root` (90973); a store cut during a
    confirm counted as a run failure (90740).
  - The world's judge alone (6 causes, 9 seeds): after a lost database,
    the mount's folder held to rules the device cannot know (90977,
    93985; phase2-31061's open finding); rule G (a folder moved on one
    side, deleted on the other) read as R8's survivor (92941); the edge
    judged by path when the person edited after the move or the backend
    renamed (93446, 92142); number reuse on ext4 read as a move (90225);
    a restore under a write read as the engine undoing a move (92745);
    the engine's `.hearthsync` taken for a refused top folder (90159).
  - For the lead (2 causes, 3 seeds): M21, a synced item moved into a
    folder out of sync (`name_refused`, `mount_place_taken`) keeps
    Hearth's entry with no listing (92452 both judges, 92149 the world);
    a move into a share that left before it went up, then deleted on
    Hearth (91107).
  - The model alone (4 causes, 11 seeds): 31159's open I7 (content
    replaced after seen is on Hearth again: 91050, 91451, 92319, 93158);
    R6, a departed share's folder changed by a move out of the share
    made before it left (90997, 91397); after a lost database the
    device uploads a departed share's folder it cannot know (90019,
    90161); I12 judged against a restore under the write the device had
    not read (90147, 92655).
  - Not classed yet (14): 90132 90166 90343 90531 90556 90757 91100
    91405 91527 91805 91809 91871 91887 93955.
- Logs and shrunk texts (this server):
  ../hearth-sync-wt/sim-seeds-71k-out/ (fresh-90000.log,
  fresh-92000.log, main-90k.log and main-92k.log on 478b5df, shrink-90k.log,
  shrink-92k.log, shrunk/<seed>.txt, replay-all.log and rep/<seed>.log, the
  replays with the model's trace).

## 2026-12-15: the fresh range 71000 to 71399 classed (branch sim-seeds-71k)

The four seeds main failed in the fresh range 71000 to 71399
(docs/sim-findings.md, "The fresh range 71000 to 71399 on main
478b5df"), shrunk, archived in crates/sim/seeds/ and classed.

- E89, seed 71053, the engine's, fixed: on a volume that folds case
  (APFS, NTFS), a rename that changes only the case into an ignored name
  (`.ds_sTORE` to `.DS_Store`) turned the delete on Hearth back at every
  step and the device never rested. The look before a delete on Hearth
  (`back_at_its_name`, crates/core/src/engine/exec.rs) now judges the
  ignore rules on the name the disk holds, read from the folder's
  listing, and only when an item of the base's kind answered the stat;
  docs/decisions.md says so. Regression test:
  `e89_a_case_only_rename_to_an_ignored_name_is_a_delete_for_hearth`
  (crates/core/src/tests/rulings_r20_r41.rs; fails on 478b5df with "did
  not settle"). No public type of the core changed.
- M34 (71061), M35 (71148) and M36 (71282): the model's alone, written
  up from what was observed for the model's author, archived `open`.
- Tests on the bench machine: core 1,059 passed (6 ignored), the simulator's tests
  204 passed, clippy and fmt clean. Named set 1 of 2,566 failed, as
  listed; quick 0 to 199, 0 failed; the archive as expected (E89's seed
  passes, M34 to M36 fail as written up): no difference from any list.
- Fresh range 90000 to 93999 on this branch: 45 of 4,000 fail (30 in
  90000 to 91999, 15 in 92000 to 93999). Every one fails the same way on
  478b5df, before E89 (the same invariant, step and words), so E89 changes
  no outcome there. They are classed on their own: engine bugs on
  branches of their own, the model's written up for its author.
- Not merged: it waits for a second reader (AGENTS.md).

## 2026-12-15: received conflict copies in the status (merged)

Merged after the second reader's re-reading approved it
(docs/reviews/2026-12-15-received-conflicts.md, answers beside it). Built
against the contract at the `CONTRACT` pin (unchanged). The reader's
runs: cli 59, core 1,058, the simulator's tests and the quick set (seeds
0 to 199, 0 failed) passed; a fresh range, 71000 to 71399, fails four
seeds (71053, 71061, 71148, 71282) exactly as main did before the merge,
not classed yet (Hearth docs/todo.md, Sync).

The desktop's end-to-end run showed a gap: a conflict copy another
computer made was listed only on that computer (the engine lists the
copies it made), so the receiving computer's Conflicts page was empty.
After the second reading (docs/reviews/2026-12-15-received-conflicts.md,
answered beside it): the core's `looks_like_conflict_copy` reads the
exact marker, a node is listed only while its present name is a copy's,
moves count as downloads do, a home without the list reads the store
once, and the temporary file is a state file. cli 59 and core 1,058
tests passed.
The host now notes each finished download whose name is a conflict
copy's (`names::looks_like_conflict_copy`), by node, in
`received-conflicts.json` beside the state database (forgotten with it),
and `status` lists those still on the device after its own. crates/cli
only, and the core's name test made exact. Tests: cli 55 passed (new:
`a_conflict_copy_made_elsewhere_is_listed_here_until_it_is_gone`,
`only_a_conflict_copys_name_is_noted_once_and_the_set_is_kept`), clippy
and fmt clean; hearth-native's desktop end-to-end run checks both
computers list the copy.

## 2026-12-15: Windows: the swap, the file layer and the watcher (branch windows)

Built against the contract at the `CONTRACT` pin (unchanged). The order
of hearth-native's docs/plans/desktop.md (ask 5): the swap decision, the
file layer, then the host's pipe and the end-to-end run.

- The swap (docs/core-design.md, "The swap on Windows";
  docs/decisions.md, 2026-12-15): a hard link of the replaced file to the
  temporary name and a POSIX replace, with the person's file held asking
  for deletion first; a repair of the engine's temporary folder at the
  first call. `crates/fs/src/windows/{nt,swap}.rs`.
- For the owners of the core (a public type of the core changed):
  `volume::Moved::NotAsked` and `volume::WINDOWS_EXCHANGE_NOT_ASKED` are
  gone; `VolumeRules::from_facts` refuses a swap or a no-replace rename
  not measured (before, a swap not measured let a volume start), with
  words for Windows' FAT and exFAT; `expected::ntfs()` measures the swap.
  Tests: `volume::tests` (two refusals and `ntfs_swaps`).
- `WindowsFs` (`crates/fs/src/windows/mod.rs`): every call one name
  relative to an open folder; names Win32 cannot reach never made;
  WTF-8 names; one conversion into `Meta` with the probe
  (`identity::from_windows`). `windows::Watcher` on
  `ReadDirectoryChangesW`. The hints' types moved to `crate::watch`
  (`linux::watch` re-exports them).
- Proved on GitHub's Windows runner (NTFS), workflow `windows` run
  49480292210 on 3e8e84a: 41 passed (the swap's 15: each file whole with
  its identity, 500 swaps while a reader looked at `b` 8,115 times and
  never found it missing or partial, `InUse` with nothing moved for a
  holder without shared deletion of either file, a holder with shared
  deletion keeping the old file and its later save landing under the
  temporary name, a scanner's short hold waited out and a long one
  `InUse`, read-only refused, a process killed after each of the three
  steps repaired to before or after, a kill after the link followed by a
  save over the person's file; `WindowsFs`' 17; the watcher's 7; the
  names' 3), the probe's real-disk tests (NTFS measured to swap, every
  fact as expected), the identity tests (30), the core's volume tests
  (35). Lints clean for Windows.
- Not tested: a power cut (no runner can cut power; NTFS's log replays a
  prefix, which the same repair covers); FAT, exFAT and a network share
  (the refusal is the rules' test, not a real disk's); ReFS.
- The second reading (docs/reviews/2026-12-15-windows.md) did not
  approve: finding 1 blocked (a file put at the person's name during the
  swap would lose it). All seven are fixed or answered in
  docs/reviews/2026-12-15-windows-answers.md, each with its test on the
  runner; the re-reading is asked for.
- The host on Windows (piece 3): crates/system (new; Windows only: the
  control pipe with a descriptor for the user alone and no remote
  clients, the home's access list made and checked, the console's stop,
  the boot clock and boot number); crates/cli builds on Windows (its
  `system` module holds what differs; the pipe's name is the desktop
  app's `link::pipe_name`); the token's file on Windows
  (crates/remote/src/token_file.rs). docs/client.md, "The host on
  Windows".
- End to end on Windows (piece 4): .github/workflows/windows-e2e.yml.
  Hearth built from the public mirror of its main (0d6ac0c8) on a Linux
  runner; on the Windows runner the server, PostgreSQL 18 and Redis run
  in WSL, and tools/e2e/sync_e2e.py (now runnable on Windows, with a new
  `signout` stage) drives two Windows devices: run 49494457082 passed
  basic (300 files and two upload sessions up, a tree back, churn,
  renames and moves of a whole folder, restarts), conflict (both paused,
  edited on both, resumed: both versions kept, 2 conflict copies), large
  (a 64 MiB upload killed at 22 MiB, resumed with 42 MiB), kill (6 kills
  while both wrote), network (6 cuts and stalls of a's line), signout.
- Tests on the runner (run 49494456983 and the lint run after it): crates/fs 48
  passed (the review's regressions among them), identity 30, probe 6,
  core volume 35, system 8, remote 78, cli 55.
- Found on the way, in crates/remote (another owner's): the test
  `r28_a_wait_across_a_rotation_is_asked_anew_with_the_new_token` failed
  on Windows every time: it checked the order in which two requests
  reached the server, and the first goes out on a thread of its own,
  slower on Windows than the rotation and the second wait. The test now
  waits until the first has reached the server; the client is unchanged.
  It had never run on Windows: main's Windows CI stopped at a clippy
  error in crates/fs/src/identity.rs (fixed here).
- Next: the re-reading; then hearth-native: its live test
  (core/crates/desktop/tests/live.rs) on Windows against the real host
  and a throwaway Hearth, and the MSIX with the real service in place of
  the stand-in, once this branch is on main (HEARTH_SYNC_REV).
- Where it stands at the hand-over (2026-12-15, the owner changes; the
  branch is pushed as it is, unfinished):
  - Review answers: docs/reviews/2026-12-15-windows-answers.md answers
    all seven findings; the re-reading has NOT been asked for yet.
  - Runner proof: every test passed on the Windows runner (run
    49496847849: fs 48, identity 30, probe 6, core volume 35, system 8,
    remote 78, cli 55); the Windows lints had not run in that round (the
    short-name step stopped them). The next round (49520669644) ran the
    lints and found one, an item after statements in
    crates/fs/src/windows/nt.rs (`take_folders_inheritance`); fixed in the
    last commit but NOT yet run: a cross-check of crates/fs and
    crates/system for Windows (Dell, `--target x86_64-pc-windows-msvc`)
    was stopped unfinished, and lints after crates/fs (system, remote,
    cli) have not been seen on Windows since. Linux: workspace clippy
    clean and cli, remote, fs, system tests pass on the bench machine at a62ba4e.
  - windows-e2e: ran and passed twice (runs 49494457082 and 49496847743:
    basic, conflict with pause and resume, large, kill, network, signout,
    two Windows devices against a throwaway Hearth in WSL). A third run
    (round ci-core-665d46f8) was under way at the hand-over.
  - Left: one more Windows round (lints of all five crates, tests, e2e);
    then ask for the re-reading; merge; then hearth-native's live test
    and MSIX on Windows against the real host (piece 5, not begun:
    live.rs is `#![cfg(unix)]`, reads the control socket raw once, and
    calls `python3`; HEARTH_SYNC_REV must name a main commit with this
    branch). Hearth's docs/todo.md and docs/sync.md state line are not
    yet updated for this branch.
- Not merged: waits for the re-reading (AGENTS.md).

## 2026-12-15: the desktop host (branch desktop-host)

What Hearth Desktop (hearth-native, docs/plans/desktop.md, asks 1, 3, 4
and 7) needs of the service, in crates/cli only; the engine is not
changed.

- `connect --events`: the grant and its outcome as JSON lines on
  standard output (`grant`, then `connected`, `denied`, `expired` or
  `failed`, always last), no browser opened; a browser grant's page is
  checked as before it is handed to the app on the same machine.
- `status`: `stop_kind` (the engine's `PauseReason` by name), `activity`
  (the latest 50 finished operations, crates/cli/src/activity.rs: the
  journal read after every step that worked, a line only when the
  operation's effect is in place and no problem is listed), `transfers`
  (up to 20, with the progress the engine recorded) and the limits in
  force.
- Tests: cli 53 passed (the new ones: the events' form, the activity
  newest first and kept to 50, a download's progress in ranges, the
  limits in the report, the stop's kind beside its words, and the
  review's regression tests for findings 1 to 3). Clippy and fmt clean.
  The journal read per step on the scale stage: docs/performance.md
  (20,000 files, 242 s on main, 243 s here).
- Review: docs/reviews/2026-12-15-desktop-host.md, answered in
  docs/reviews/2026-12-15-desktop-host-answers.md; the re-reading is
  asked for.
- tools/e2e/with-hearth.sh: the run's account starts with no starter
  folders (Hearth now makes them for new accounts, and the script stops
  at an account that holds anything).
- End to end: hearth-native's ci/desktop-e2e/run.sh on the bench machine runs
  this build under the desktop apps' shared crate against a throwaway
  Hearth (hearth-native's docs/progress.md).
- Not merged: it waits for the re-reading (AGENTS.md).

## 2026-12-13: the public mirror publishes again (branch public-docs-link)

The mirror had refused 1,121 commits since 12-06. The systemd unit's
`Documentation=` named the private Forgejo copy, which the deny list
blocks: it now points to https://docs.hearthsuite.cloud, and
public-replace.txt rewrites that one URL to the same in the commits
still to be published. gitleaks then found the made-up device token of
the unit tests in one commit of 2026-11-27 (crates/remote/src/client.rs,
the test of finding 6); the mirror script now reads accepted findings by
fingerprint from tools/export/gitleaks-accepted.txt, which holds that one
entry. A small tooling change, merged without a second reader's review.

## 2026-12-13: README one page (branch readme-short)

README.md went from 345 lines to one page; nothing was dropped. "What
exists" went to each crate's own README (crates/core, chunk, store, fs,
remote, model, sim); "Using it" to crates/cli/README.md; "Checking it" to
crates/model/README.md; "Building" with the random tests' settings to
ci/README.md. AGENTS.md's README rule says where each now lives.

## 2026-12-10: kept folders after their review (branch kept-folders-fix: fast-first-sync 65d084f with kept-folders 5dab08f)

The second reader's review of kept-folders (branch review-kept 0c01629,
docs/reviews/2026-12-10-kept-folders.md) found one blocking fault and
three to fix; answered here. `CONTRACT` now pins Hearth's main
fee1ab8cb, which carries changelogs (v) and (w): the code and the
simulated Hearth implement both.

- B1: a delete Hearth refuses 403 `kept_folder` drops, in one batch,
  the synced rows of the folder and of everything Hearth holds below it
  (`Engine::drop_kept_delete`): the planner sees them on Hearth only
  and brings them down as new. The notes in memory (`kept_deletes`,
  `Planner::kept`) are gone. The review's scene and a power-cut variant
  pass (`tests::kept_folders_review`).
- S1: a circle (R53) with a kept folder in it is undone whole
  (`swap_after_back`), nothing listed.
- S2: not changed in the engine, which cannot know a folder is kept
  before a refusal; docs/decisions.md says what happens where R21
  splits the delete (the pages go one by one to Hearth's trash, the
  folder comes back), and Hearth's docs/todo.md (branch
  sync-kept-flag-todo) asks for a `kept` flag on an entry. The scene
  asserts the documented behaviour.
- S3: a move that cannot be undone is listed with Hearth's code and
  words (`RefusedChange::words`), not as a read-only folder's.
- N4: Hearth's words are taken from a contract error only
  (`kept_folder_words`). N1: the simulated Hearth keeps folders (`admin
  refuse <path> kept_folder`), and the world's judge of folder deletes
  knows such a delete is refused; six named scenarios (deleted,
  renamed, in a circle, a power cut at three places while it comes
  back). The model has no word for it yet: those scenarios are not
  judged by it (for the model's owner). N3 and N5 are not done.

What ran on the bench machine (e3015e9, c35122b for the simulator's judge):
core 1,057 passed (the author's four and the review's nine among them);
the quick set 0 to 199, 0 failed and no difference from its list;
clippy on the workspace and on the simulator; fmt; the simulator's
tests with the model (the named scenarios, the six new ones among
them, the names corpus, the seed archive, determinism, the judges):
all pass, no difference from the lists.

## 2026-12-10: the review's fixes (branch fast-first-sync, after docs/reviews/2026-12-10-fast-first-sync.md)

The second reader's review (branch review-ffs, bcb6982) found one
blocking fault, two to fix before release, four to fix after; answered
here. Built against Hearth's sync-batch b70b6fa91 (contract (w) as
amended the same day); `CONTRACT` still names abeeb38, for the reason
in the entry below.

- B1: a whole upload sent and left unread by a group's second pass
  raises its `attempt`, as a lost answer does (`record_unread_writes`,
  engine/exec/group.rs; the module's text). The reviewer's two scenes
  are its regression tests (`tests::grouped_unread_answers`): both pass
  with the fix and both fail with it undone (the mutant applied by
  hand; .work/f-scenes.log, m-scenes.log). The simulator does not meet
  B1: a new disk fault `flush-refused` refuses a folder's flush, and 72
  scenarios of it beside uploads end alike with and without the fix
  (one landing a step, the review's N4); `regressions/b1-a-landing-whose-folder-flush-is-refused`
  keeps the refused landing flush. So no B1 mutant is in
  tools/mutants.py, which runs the simulator only.
- M1: each request under way together is given the time of its share
  of the line, and the wait for an answer's start the time the body
  may still be on the line (crates/remote/src/http.rs). The end-to-end
  stage `slowline` proved both halves were needed (docs/performance.md:
  four files of 3 MiB at once on 16 KiB/s never ended before; now 1,569
  s, each sent once).
- M2: the lists are green: `archive` and `corpus` pass on 03e9802. The
  three archived failures the new pace no longer meets are `# status:
  unreached` (a status added, docs/sim.md); the reused-number scenario
  is open under E88 (the engine's, older than the branch, recorded not
  fixed); the listing regression's stall is the first request after
  its arming. 31477 and 31523 were the model's and are fixed on branch
  model-ffs-fixes (merged here, crates/model only, by the model's
  author).
- S1 to S4 and N3: `retryAfter` per item both ways; 413
  `batch_too_large` for a batch's own limits, its files then sent alone;
  a done item's status checked against its `op`; at most 16 batch
  bodies held by the server at once; the host holds `transfers` to 1 to
  16 as the command does. N7 (a move's base taking the answer's etag)
  is older than the branch and not done.

What ran on the final code (03e9802; 5cac727 for the lines it changed):

- fmt and clippy (workspace; simulator with the model): clean.
- Tests: cli 45, remote 80 (with the new ones), the simulator's
  (archive, corpus, determinism, lib) all pass. Core 1,044 (with
  `grouped_unread_answers`), fs, store, chunk, the model's 1,200 and
  more with its own mutation tests (60): all pass, none failed.
- Quick set 0 to 199: 0 failed, no difference from its list.
- Fresh range 31400 to 31799: 7 of 400 fail, none new: 31421, 31493,
  31515, 31531, 31720 fail alike on phase2 83001f4 (older, not
  classed); 31489 and 31701 are 31159's kind (the review's ruling).
- The mutation check (tools/mutants.py) on 03e9802: the baseline
  2,660 scenarios, the unmutated engine NOT CAUGHT; of the 30 mutants
  27 CAUGHT AS MEANT (this branch's five, `not-durable-before-outside`
  on its moved patch, and `blind-retry-after-412`, which the addendum
  asked to see after the model's change); 3 MISSED THEIR SCENARIO,
  `base-at-current-place`, `transfer-ignores-places`,
  `mount-root-missing-made-again`, the same three as on phase2 and on
  main 4478f3f (RESUME.md, item 4 for the simulator's owner). No B1
  mutant: the simulator does not reach it (above).
- Hearth sync-batch b70b6fa91: the 41 sync tests (the batch tests, the
  rights per item, `retryAfter`, `batch_too_large`, an old client beside
  a batching one) pass. `web-check` was not run (the worktree lacks the
  web engines; the web change is two lines of generated types).
- The end-to-end slow line: above and docs/performance.md.

## 2026-12-10: the model follows 8.1's requests under way together and 9.5's move in place (branch model-ffs-fixes, on fast-first-sync 855289b)

Two seeds of the fresh range classed as the model's (M) by the
independent reviewer, fixed in crates/model:

- 31477: a write refused 412 `epoch` that was sent together with an
  earlier refused one is no breach (contract 8.1 on Hearth's sync-batch:
  the duty begins at the first refusal heard). The model reads "sent
  together" as the same engine step: the same start (synced tree, both
  pictures; `Step::held` where the step wrote between). A write on that
  past from a later engine step is still reported. Test
  `seed_31477_requests_sent_together_each_meet_the_epoch_alone`; the
  stand-in's `ResendsAfterEpochRefusal` now takes the refusal in before
  it resends (tests/mutants.rs still catches it).
- 31523: a move of an entry Hearth already holds at the target is
  answered 200 whatever its condition says (9.5); the model asks only
  for the condition its kind requires and that Hearth's files do not
  change. Test
  `seed_31523_a_move_already_in_place_is_answered_whatever_its_condition`.

Proof on the bench machine: model tests all pass, clippy clean. Seeds 31477 and
31523 (`--from-model --model`) pass. Quick 0 to 199: 0 failed before
and after. Fresh range 31400 to 31799: 9 failed before (855289b), 7
after (31421, 31489, 31493, 31515, 31531, 31701, 31720, each with the
same outcome as before). Not run: the mutation check (tools/mutants.py).

## 2026-12-10: transfers advanced together (branch fast-first-sync, on phase2 83001f4)

Maintainer's approval of 2026-12-10: several transfers at once and small
files in batches, for the first sync of many small files (200,000 files
took 7,153 s, one request and several waits for the disk a file). Not
merged: it waits for its second reader. Built against Hearth's branch
sync-batch, commit 040ba730e (contract changelog (w), section 22).
`CONTRACT` still names abeeb38: between it and (w) lies (v) (the kept
folders), which branch kept-folders implements and this branch does
not, so the pin cannot honestly move here. It moves to the commit that
carries (w) on Hearth's main when both branches are in. Nothing of (w)
is used against a server that does not list `batch`.

Done:

- `engine/exec/group.rs`: a step takes many files' transfers one step on
  each and makes their calls once for all: reads and whole files in
  batches where hello lists `batch`, `parallel_transfers` requests at
  once (chunks of sessions and block uploads too), the flushes of the
  downloads' files and folders together (docs/core-design.md,
  "Transfers advanced together"; docs/decisions.md, 2026-12-10). One
  path: a transfer alone is a group of one.
- The interfaces grew: `Remote::upload_many`, `read_many`, `send_chunks`
  (with `upload_whole`), `Fs::sync_many`, each with a form of its own in
  the trait that makes the single calls one after another; `Limits::batch`;
  `Config::parallel_transfers`, `group_ops`, `group_bytes`,
  `flushes_at_once`. For the owners of `crates/fs`, `crates/remote` and
  `crates/sim`: a decorator must pass the grouped calls on grouped
  (`noting` and the client's trace do); the test kit's watch and the
  simulator's link leave them to the single calls, on purpose.
- `crates/remote`: the two batch requests and their framing, requests
  under way together (scoped threads over the one agent), each answer
  judged as alone; one at a time in a direction while a bandwidth limit
  is set there. Found on the way: the download limit paced nothing
  (`Call::reads_content` read the answer's size limit, which no range
  reaches); fixed, with a test.
- `crates/fs`: `sync_many` on Linux, `flushes_at_once` descriptors and
  threads a round.
- `crates/cli`: `hearth-sync transfers [N]` (the one setting of the
  parallel transfers, kept across restarts, used from the next start);
  the trace writes one line a request (`batch_files`, `batch_read`).
- The scanner's read of a file at rest goes ahead of other files'
  pending rows (`Engine::begin_read`, the boundary's rule 3 for a
  file's hash). The note of 2026-12-09 says this was done; the tree had
  no such change, and a first scan of 200,000 files flushed the journal
  once for each (twelve minutes before the first transfer).
- R31 and R35 as they are now: the transfers of the step that first
  meets "this mount's storage is down" or "this owner's quota is full"
  went together and are each refused; the mount is held once for all of
  them and tried again by one request (no companion is taken from a
  held mount). Their two tests counted the requests of the one-at-a-time
  engine and count these now
  (`r31_a_503_naming_a_mount_holds_back_that_mount_only`,
  `r35_a_full_quota_holds_uploads_by_the_owner_key_only`): for the
  second reader, as a change of what a ruling's test accepts.
- The simulated Hearth offers `batch` in half the generated runs
  (`hearth batch`; limits 4 files, 6 KiB), each file of a batch a
  request of its own on the link, with every fault a request has; the
  model reads scenarios without the line.
- tools/e2e: the scale stage prints files a second and, with `--trace`,
  the requests by kind; the big stage says which grouped requests its
  kills and cuts landed in, and counts `batch_files` among the writes a
  rename must not make.
- tools/mutants.py: three mutants moved to where their code is now
  (`skip-download-hash`, `blind-retry-after-412`, `no-fsync-before-swap`)
  and two new ones for the grouped landing (`landing-before-its-row`,
  `landing-recorded-unflushed`).

For the second reader (what to look at, in order):

1. `engine/exec/group.rs` whole, against its opening text: above all
   that a parked step has changed nothing it will not find again, and
   the three places an answer is dropped unread (an operation's row
   changed before the calls; after them; a member in R24's window).
2. The landing of a new file as a step of its own (`download_swap`,
   `download_land`, `OpRuntime::landing`), and `download_landed`'s
   `outside` where a flush of everything stood.
3. `durable.rs`: `read_goes_ahead` (the new rule), `temp_row_durable`,
   and the group's use of rule 4 for many downloads at once.
4. `hold_mount` no longer raising its count for a refusal heard while
   the mount is held, and the two ruling tests above.
5. `crates/remote/src/client.rs`: `send_many`, `batch_body`,
   `batch_results`, `batch_read_answers` against contract 22.
6. `Config::placements_a_step`: 512 in a client, 1 in the simulator
   (docs/decisions.md, 2026-12-10). The simulator therefore never lands
   two files in one step. A ruling is wanted: is the core's coverage of
   that enough, or does the simulator's record get a snapshot at each
   visible change?
7. The checks nobody has a mutant for: an answer used for an operation
   whose row changed, a group that goes on past R24's window, files of
   different epochs in one batch.

What ran, all on the proof's desktop (shared with other jobs: its load
was 5 to 30 throughout):

- The scale stage, 200,000 files (docs/performance.md, 2026-12-10):
  10,002 s before and 1,648 s after the same night (20 and 121 files a
  second), 7,153 s on the quieter day before; requests 202,213 to
  3,005 on the sender and 206,097 to 2,367 on the receiver; peak memory
  101 and 10 MiB before, 103 and 15 MiB after. The head's code
  (1505d21), the next night: 1,424 s (140 files a second), 7.0 times
  the same night's "before" and 5.0 times the quieter day's; requests
  3,781 and 2,732; peak memory 107 and 22 MiB.
- The fault proof, twice, each ending with every file equal by SHA-256
  on both machines, in Hearth's own storage and to the script's record,
  a rename as one `move` and 1 MiB changed in a large file as a few
  chunks each way:
  - 6 GiB, 40,052 files (build of 887b2fe): 6 kills of the first
    device, 3 reboots of the second's machine, 6 cuts; 1,796 s. All of
    these faults fell before the first batch (the first device was
    still making its 400 folders), so this run proves the rest and not
    the batches.
  - 3 GiB, 60,013 files, `--faults-in-groups` (build of 1505d21's
    code): 8 kills, 4 reboots, 6 cuts, every one made with a batch or a
    chunk of that device under way; 4 batches were in flight at a kill
    of the sender, 232 batch reads lost their answer to a cut line;
    1,349 s; peak memory of the first device 32 MiB.
  The detector that aims the faults was changed after this run (it
  read the trace's end, where a batch read's line is soon buried; it
  now reads on from its last look): that form has not run.
- An older client (the build of phase2) against the new server: the
  basic stage, passed. The new client against the new server: the
  basic stage, passed.
- Tests on the head's code: core 1,042 (with the new
  `tests::grouped_transfers`), remote 77, cli 44, fs and store; clippy
  on the workspace and on the simulator with the model, clean after
  daa334a (a formatting break from phase2 and one clippy lint in a
  remote test); `cargo fmt --check` clean.
- The simulator: its tests end with five differences from the lists
  (docs/sim-findings.md, top section: four archived seeds and one named
  scenario; none classed, so `archive` and `corpus` are red on this
  branch). The quick set 0 to 199: 0 failed, the model judged 122, no
  difference from its list (again on 74112fd: 0 of 200 failed). The
  fresh range 31400 to 31799 on 74112fd: 9 of 400 fail (31421, 31477,
  31489, 31493, 31515, 31523, 31531, 31701, 31720; eight found by the
  model alone, 31421 by the world's I10/I8). The same range on the
  engine before this branch (83001f4): 5 of 400 fail, the same five
  with the same findings (31421, 31493, 31515, 31531, 31720): those
  are older than this branch. Four are new here: 31477 and 31523 (I3
  by the model alone: a write names an id after `epoch`, and a
  condition on c5 while Hearth holds c16), 31489 and 31701 (I7 by the
  model alone: content a person replaced is on Hearth again, the kind
  of phase2's 31159). Replayed (`seeds 31477 31489 31523 31701
  --from-model --model`), each ends as in the range. What the logs
  show, not yet classed by the lead:
  - 31477: two new files of one step go up together (`create_file`,
    each its own request on the simulated link); the first is refused
    412 `epoch`, and the second, sent with it, names the same past and
    is refused 412 `epoch` too. Nothing is written. The model reads the
    second as a write after the refusal; it was sent before the
    refusal was heard. A question for the model and the contract
    (does a request sent together with a refused one count as after
    it?), born of this branch's grouping.
  - 31523: Phone-1, after a failed mount read, moves `d1/F8.TXT`
    (entry 108) with the condition `c5` while Hearth holds `c16`, and
    the simulated Hearth accepts the move. No grouped call is in the
    step; the branch's pace reaches it. Engine (a stale base used for
    a move) or model (a move's condition read as a content condition)
    is open; it is the first to look at.
  - 31489, 31701: the I7 kind of 31159 and of the reused-number
    scenario above (content a person replaced comes back to Hearth).
  Until these are classed, the branch is not ready to merge.
- The mutation check, this branch's five (`skip-download-hash`,
  `blind-retry-after-412`, `no-fsync-before-swap`,
  `landing-before-its-row`, `landing-recorded-unflushed`): each
  CAUGHT AS MEANT.
  The named scenarios' one difference from known-failures.txt is
  `regressions/deleted-files-after-failed-listing` (its last fault,
  `fault "Lap" stall 4`, never happens: scenario[Run]).
- The mutation check on 74112fd: baseline 2,659 scenarios, the
  unmutated engine NOT CAUGHT; the 30 mutants in two streams (this
  branch's five, the other 25) were still running at this writing;
  `skip-download-hash` and `drop-conflict-copy` CAUGHT AS MEANT so far.
- The aimed fault stage again with the corrected detector (e001a61):
  passed, every fault (8 kills of a, 4 of b with 4 reboots, 6 cuts)
  with a grouped request under way; 8 batches in flight at kills of
  a; 4 batches sent and 280 batch reads lost to cuts; 1,356 s.

Not done, and why it stops here:

- The five differences are not classed. The first (a new file renamed
  by the person between its landing and its record, a power cut
  between) may be a fault of the engine as it was; that was not run.
- The whole mutation check on the head (about seven hours of the
  proof's machine).
- `CONTRACT` not moved (above). Nothing merged, no client released.

## 2026-12-10: phase 2's proof (branch phase2)

The engine is unchanged from 3e6dd44. tools/e2e was fixed on the way
(2c3da13, 58837ec, 83001f4). All runs were on the bench machine, with logs in
../phase2-proof/logs. The client was built at 3e6dd44 and the throwaway
Hearth from a51338f19.

Done:

- Scale stage, 200,000 small files (scale3.log). Writing them took 19 s.
  Both devices were up to date and equal after 7,153 s. Peak memory was
  99 MiB on a and 10 MiB on b. After a restart of both, the rescan of
  every file was up to date again in 22 s (the budget is 30 s), with
  13 MiB on each. The first sync runs at about 28 files a second: one
  transfer at a time, and each small file costs a few requests. CPU and
  the network are mostly idle, so the latency is what limits it. The
  fix (several transfers at once, small files in batches) is on branch
  fast-first-sync.
- The 50 GiB proof (big50.log). The bench machine wrote 200,455 generated files,
  50.00 GiB in all: 200,000 small files, media of 4 to 40 MiB, and files
  of 4, 5, 10 and 20 GiB. They went up to Hearth and down to a second
  machine (a container on the bench machine). During the transfers a was killed
  3 times, b's machine was rebooted once and the lines were cut 3 times.
  After 20,928 s every file was equal by SHA-256 on both machines and to
  the script's record. a sent 50.10 GiB and b received 50.30 GiB, so the
  cut transfers resumed instead of starting again.
  - Renaming the 10 GiB folder cost one `move`, with no other write and
    no read: 5.9 KB went up and 12.6 KB came down.
  - Changing 1 MiB inside the 4 GiB file on b sent 2 chunks (8.66 MB).
    a fetched 1 manifest and 2 ranges (8.66 MB).
  - Then 2.5 GiB went from b to a while a was killed twice, b rebooted
    once and the lines were cut twice. Both ended equal after 729 s.
  - Finally both devices were restarted. All 200,464 files (52.50 GiB)
    were equal on both machines, in Hearth's storage and to the record,
    after 23,834 s in all. Peak memory before the last restart was
    37 MiB on a and 24 MiB on b.
- Mutation check. Every mutant was run on 2c3da13 or 83001f4; the engine
  is the same as 3e6dd44. The unmutated engine was NOT CAUGHT. Of the
  28 mutants, 25 were CAUGHT AS MEANT. Three of these first failed to
  run because the bench runner's disk cap refused them, and were run again
  (.work/mutants-final.log, mutants-final3.log). Three were MISSED ITS
  SCENARIO: each is caught by its own guarantees, but not by the
  scenario REQUIRED names for it. They end exactly the same on main
  4478f3f (.work/mutants-main-4478f3f.log), so phase 2 did not cause
  them. Each needs the scenario named for it pointed again, or a new
  one, by the simulator's owner:
  - base-at-current-place is caught by
    races/rename-before-finish-answer-lost (I8, I7), but by no
    `races/...-then-scan` race.
  - transfer-ignores-places is caught by races/crash-new-file-edit-16*
    and others (I11[Engine]), but not by
    world/power-cut-at-request/request-22.
  - mount-root-missing-made-again is caught by
    races/crash-move-mount-remake-full-*-nfs (I10), but not by
    rulings/mount-root-missing-a-deleted-shares-folder-is-never-sent.

Fixed in tools/e2e on the way:

- The big stage's faults gave up after 600 s with nothing in flight
  while a was still hashing 50 GiB, so the first transfer had no faults
  at all. The faults now wait until `until`, and must land.
- The fault plan ended when the receiver alone was at rest. It now ends
  only when both devices are.
- btrfs on the bench machine did not compress the "compressible" content. With
  random bytes at the head of each MiB, it gives up on the whole file;
  with a pattern of random bytes, its entropy check rejects it. Now each
  128 KiB holds 8 KiB of random bytes and a 4 KiB pattern of 16 letters,
  which takes about a tenth of its size on disk. Every chunk still holds
  random bytes, and the API never compresses file bodies.
- SIGTERM now cleans up the way an interrupt does.

Not done:

- The 7-day soak. It was started and stopped after 35 minutes at the
  coordinator's word, to run on the engine that ships (after
  fast-first-sync). It had found no violation and had not finished a
  round (soak-stopped.log). To start it again, run ~/sync-p2/soak.sh on
  the bench machine with a fresh client build.
- Merging into main, and the Hearth docs, wait for that.
- The bench machine fell under its 40 GB free floor during the big run: other
  jobs grew hearth-ci from 71 to 126 GB. This run held about 15 GB on
  disk.

## 2026-12-09: phase 2, Linux at full size (branch phase2)

Phase 2 of Hearth's docs/plans/sync-real-folders.md, on main 4478f3f.
Nothing removed by the simplification comes back.

Done:

- What was open from phase 1: the mass-removal question is asked once a
  run (the batches carry the one answer); the six failing seeds of the
  fresh range shrunk, classed and archived (docs/sim-findings.md: one was
  the engine's own I8 check, fixed; five are for the lead, none an
  engine fault by the rules as decided); the disk-full and clock stages
  pass on the head; the three sabotage runs end with exit 1 as they must
  (a delete, an edit and a mass delete behind the script's back, each
  caught); the mutation check ran on c79a0c0 (every mutant caught as
  meant; figures below).
- Block transfer in the engine (contract 21; engine/exec/blocks.rs):
  uploads send only the chunks Hearth lacks, downloads take every chunk
  the device's earlier version holds and fetch the rest as joined
  ranges; schema 21 marks a block session's transfer; the remote crate
  speaks the six requests; the simulated Hearth offers blocks in half
  the generated runs (`hearth blocks`), and the model reads scenarios
  without the line.
- Resume both ways: block and whole uploads resume from Hearth's status
  after a kill, downloads from their temporary file (the big stage kills
  and reboots during every kind of transfer).
- Bandwidth limits (`hearth-sync limits`, one setting each), and
  `Expect: 100-continue` on file bodies of 1 MiB or more.
- 200,000 files: a status no longer reads every node (it starved the
  engine for over half an hour), and the first scan no longer flushes
  before each file it hashes.
- After an outage, what waited only for Hearth to answer goes at once;
  a new file's block cut after a restart is settled once, not at every
  piece.
- The systemd user unit (crates/cli/systemd/hearth-sync.service).
- tools/e2e: the big stage (phase 2's proof, with a container as the
  second machine), the scale stage, the soak stage; content streamed for
  files too large to hold.

## 2026-12-09: folders Hearth keeps come back (branch kept-folders, not merged)

Built against Hearth's contract with changelog (v) (403 `kept_folder`;
Hearth branch notes-default-guard, not on Hearth's main yet). `CONTRACT`
still pins abeeb38: it moves when (v) is on Hearth's main.

Done:

- `ErrorCode::KeptFolder`; a refused folder or file delete notes the
  item and what is below it (`Engine::kept_deletes`, ended when the item
  is on the disk again, and by `forget` as a fact of Hearth's), and the
  planner makes it again or downloads it (`Planner::kept`); a refused
  move is undone (`refused_moves`). The fake Hearth keeps folders
  (`FakeRemote::keep`).
- Tests: crates/core/src/tests/kept_folders.rs (a deleted kept folder
  comes back with its page, one request, nothing left listed, nothing
  more at rest; Notebooks deleted whole comes back whole with nothing deleted
  on Hearth; a rename and a move undone with one request each; what is
  inside moves and is deleted as ever), memory.rs's lists.

Left (Hearth's docs/todo.md, Sync): a second reader of the diff, the
simulator's tests and quick set, the simulated Hearth (crates/sim) and
the model know nothing of kept folders yet (no scenario makes one), and
the `CONTRACT` pin.

## 2026-12-08: phase 1, the Linux client on today's engine (branch client-phase1)

Phase 1 of Hearth's docs/plans/sync-real-folders.md: `client-int` (with
`kill-trace` and the disk-full stage, i.e. `kill-int`) brought onto main
7bb5832, adapted to the simplified engine and the contract pin abeeb38
(api 1, the features Hearth's live hello announces), the
simplification's leftovers cleared, and the proof run on the bench machine.
Nothing of the engine's simplification is undone or added back: no
holding area, no computer's trash, the mass removal asked once.

Done:

- Merge (57da79d): crates/fs keeps main's `identity` and `probe` beside
  the Linux module; the client's own probe is gone.
- Leftovers (837bba5, 8cf5eaa): `Fs::move_to_system_trash`,
  `TrashPlace`, `FsError::NoTrash`, `OpState::Trashing`,
  `ProblemKind::NoTrash`, the store's mass counts, items and removal
  approvals, `OpRow::counted_in`, `Store::count_nodes`; schema 20 drops
  them (migration tests for every version that had them, and for the
  codes moved). tools/mutants.py: the removed guard's and trash's
  mutants dropped, the drifted ones repointed (each replacement found
  exactly once; the mutation check itself not run). The review of the
  simplification: finding 2 (the rest check runs while operations wait
  for their retry, leaving their items to them), notes 4, 6, 8, 9
  (docs/decisions.md, 2026-12-08).
- The client (f026437, 1f71937): epochs on every write, `ack`, the
  feed's policy items, a 428's condition, the read's etag;
  `may_write_in`; `Meta` from `identity::from_statx` (birth times); the
  host probes before every engine and only for a folder known to be the
  root, with no engine (and a look every minute) while it is not; a stop
  for the root or a changed volume ends with a new engine; `keep` beside
  `approve`; the boot clock and boot id.
- Found by the real runs and fixed in the engine, each with its
  regression (crates/core/src/tests): an answer to the mass-removal
  question replaced the earlier one (two questions asked in turn for
  ever on the bulk stage's device b: `a_second_answer_keeps_what_the_
  first_let_go`); a folder's making and a move on Hearth now look at the
  item on the disk first (seed 23466's folder half; the kill stage's
  folder that came back empty after its removal:
  `a_new_folder_moved_before_its_making_is_made_where_it_is`,
  `a_folder_removed_after_its_rename_was_journalled_is_not_moved_on_hearth`).
- tools/e2e: the `bulk` stage (README), content made by the C generator.

The proof, on the bench machine (6 cores, shared with other jobs), against a
throwaway Hearth built from Hearth's origin/main a51338f19 with its own
Postgres and Valkey containers (tools/e2e/with-hearth.sh), device `a`
behind the script's relay:

- bulk (the proof, on the head be5c3d2): 6,907 generated files, 103
  folders, 5.00 GiB, half written on each device at once (three large
  files of 853 MiB a side, files of 4 to 40 MiB, small files in nested
  folders, a quarter of the names awkward), while device a was killed
  three times, b once and a's line cut three times, each in the middle
  of a transfer: both devices equal to the script's record by SHA-256
  after 1,124 s; a sent 2.50 GiB and received 2.51 GiB through the relay
  (killed and cut transfers resumed, not sent again). Then creates,
  edits, renames, moves and deletes on both sides, a large file replaced
  on each, one more kill and cut: equal again after 474 s (five
  mass-removal questions, each for removals the script made, approved).
  Both devices restarted; every one of the 5,575 files (5.07 GiB)
  hashed again on both devices and equal to what the script wrote; 1,718
  s in all. The same stage passed on 8cf5eaa (1,427 s).
- The other stages on the head: basic, conflict, large (a 192 MiB
  upload killed after 64 MiB, 128 MiB sent after), kill (20 kills; the
  2026-11-27 failure gone, after the fix below), network (20 cuts and
  holds): all passed. Kill and network again with another seed
  (98 files under the kill stage): passed.
- Found on the way and fixed (above): the first bulk run (8cf5eaa's
  binary before the mass-answer fix) asked 1,206 and 250 in turn for
  minutes; the kill stage on 8cf5eaa twice left an empty folder the
  person had removed (moved on Hearth after its removal).

Tests on the head (the bench machine, release): core 1,024, store 20 + 3
migration files, fs 29 (+ the real-disk identity 16 and probe 5), remote
68, cli 42; clippy (workspace, all targets, the model) clean; fmt.
Simulator: on the head, the named set (every scenario as the
lists expect), the archive, determinism and the judges' tests all pass;
quick 0 to 199: none failing; seed 23466 (shrunk) passes; the fresh range
31000 to 31399: six failing (31061 I10 by the world, a folder at a
mount's place not listed; 31071 I8, a person's move undone; 31091 I9, a
conflict copy equal to its file; 31159 by the model alone; 31239 I8 by
the engine; 31385 I10 and I8 on a deep path), each failing the same on
main 7bb5832 (run there): not caused here, not shrunk or classed yet.

Open, for phase 2 and the engine's list:

- Seed 23547: fails by the model alone (`scenario[Run]`: the device is
  paused at the settled point because the person moved `.hearthsync`
  away, and the scenario confirms nothing). The engine's stop is I6's
  rule; the model's runner rule is the question (the model's author's).
- The six fresh-range seeds above, to shrink, archive and class.
- The mutation check was not run (tools/mutants.py is consistent: every
  replacement found once); the e2e diskfull and clock stages and the
  three `--sabotage` runs were not run on the head; no second helper
  reviewed the merge (the brief said no helpers): AGENTS.md's review
  rule is not met for this merge.
- A mass-removal question can be asked several times in one run while
  its removals are cut into passes (each answer is kept now, so it
  ends).
- Phase 2 (Hearth's plan): block transfer in the engine, resume of large
  files in both directions, the bandwidth limits, the budgets at 200,000
  files, the systemd unit and `status` over the socket (it exists),
  `Expect: 100-continue` for an early refusal of a large body.

## 2026-12-06 (evening): the engine's simplification (branch engine-simplify, the engine's author)

The owner's decision on the design review of 2026-12-06
(docs/plans/engine-simplify.md; every choice in docs/decisions.md, the
entries of that date at its top). Branch engine-simplify from main
f8fc2a2; not merged. Built against the contract pin as it is (abeeb38);
the contract is not changed. Logs in the worktree's .work, every run on
the bench machine.

Done, in the order it was done:

- Mass removals and outside storage (810b042). R1's guard is out of the
  engine (plan_pass.rs 2,138 lines to 1,040): a run that would remove
  more than `Config::mass_change_count` files (100) pauses once, as
  Nextcloud's client does; `approve_mass_change` lets what was shown
  go, the new `keep_mass_change` restores it. R56's computer trash is
  out of exec.rs: outside storage follows Hearth like any folder.
- Waits and listings decided again at every rest; one owner for memory
  (39dc394): `decided_otherwise_at_rest`, `engine/memory.rs`.
- A look the types require, two makers of a base, a stat before a delete
  on Hearth, an item back at its name is that item (74964c0):
  `engine/exec/looks.rs`, clippy.toml, `SyncedRow::of_disk` and
  `of_hearth`, `back_at_its_name`, `left_their_names`.
- The probe's facts for btrfs (the owner report's item 8).
- The simulator and the model, only where the removed rules changed
  what they expect (listed below).

Changes of the core's public types, for the owners of `crates/fs`,
`crates/remote` and `crates/sim`:

- `Config`: `mass_change_per_mille` and `mass_change_quiet_s` are gone;
  `mass_change_count` is the one line (100) for the whole root.
  `ConfigError::TooShort` is gone.
- `MassChangeItem` has no `total`; `MassChangeView` has `removed_before`.
- `Engine::keep_mass_change(token)` is new; `Engine::remove_without_trash`
  is gone.
- Never used by the engine any more, and still in the vocabulary:
  `Fs::move_to_system_trash` and `FsError::NoTrash`, `OpState::Trashing`,
  `ProblemKind::NoTrash`, the store's rows and writes of the old guard
  (`PutMassCount`, `PutMassCounted`, `ApproveMassItem`, the removal
  approvals, `OpRow::counted_in`). Removing them is a new schema version
  of the state database and touches the store, its conformance tests
  and the simulator's store: not done here (half done, below).
- `volume::expected::btrfs` is new.

What changed in the model (crates/model) and the simulator (crates/sim):

- Model: `CheckConfig::mass_guard` (true in `plan_defaults`). The model's
  R1 check is as it was and still judges the model's own traces; the
  simulator sets it false, because the engine no longer follows R1.
  Nothing else of the model is touched; its R1 module (check/guard.rs)
  is for its author to remove or to rewrite to the new rule.
- Simulator, judges: `pause_is_due` judges a mass pause by the engine's
  own numbers against its line; the world's own R1 count
  (`mass_change_window`, `world_mass_count`, the witness's counts,
  answers, quiet day and "changed since confirmed") is gone, with its
  eight tests. `outside_removals_trashed` is gone, and I1's excuse for
  what Hearth took holds on outside storage too (`taken_by_hearth`
  without `outside_took`). The simulated Hearth records a content
  replaced behind its back as the accepted risk on every mount, and the
  runner takes that record after the scan of a settle.
- Simulator, runner: the `remove` act finds nothing to press (the engine
  lists nothing `no_trash`).
- Simulator, scenarios removed (they stated the removed rules): the nine
  of `mass-guard/`; `rulings/r1-*` (five); `rulings/r52-mass-delete-*`
  (two); `rulings/r52-no-trash*` (two);
  `rulings/r56-a-moved-outside-mount-keeps-the-computers-trash`;
  `regressions/e85-a-replace-on-outside-storage-without-versions-keeps-a-trash-copy`;
  `regressions/sim-a-confirmed-pause-restarts-the-count-it-names` (with
  its test in model.rs);
  `world/outside-a-delete-goes-to-the-computers-trash`;
  `outside-check/nb-a-shares-folder-made-again-empty-over-the-line-asks-first`.
- Simulator, scenarios rewritten to the new behaviour:
  `rulings/r52-outside-delete-and-replace` and
  `rulings/r52-behind-the-back-edit` (the old contents are in no trash);
  `world/outside-a-folder-moved-out-of-it` and
  `world/outside-renamed-on-the-far-side` (their `expect computer-trash`
  lines are gone); the generated families `races/crash-approved-*` and
  `races/late-answer-*` delete a folder of 110 files in one act (a pause
  under the new rule; deleted one by one with the engine resting between
  them, 110 files are never one run and nothing is asked, which is the
  rule); `model::tests::a_mass_change_pause_names_its_crossings` uses
  101 files.
- `scenarios/known-failures.txt`: the one line (M13, the model's) has
  another outcome on this branch (I10 alone), written there.

The closing set on the bench machine (.work/hfin-*.log on 3b408b4, the store
piece again on c1f6104 as hfin2-store.log): fmt, clippy of the workspace
and of the simulator with the model, core 1020 passed, fs passed (on
btrfs, the probe's test with it), store at 2,000 seeds, the properties at
20,000 cases on seeds 515 and 151, rc20 and the deep circles at 150,000
cases: all green. The simulator on 3b408b4: the named set 2,559
scenarios with the one listed failure and no difference from the list
(h-named.log), quick 0..199 none of 200 failing (h-quick-0.log), the
judges' tests 15 passed (h-judges.log). No fresh range of 400 seeds was
run, and the mutation check was not run: the claim is the brief's set,
not the merge rule's.

Half done or not done:

- The store's vocabulary of the old guard and the trash call of `Fs`
  (above): unused, not removed.
- `tools/mutants.py` still lists mutants of the removed guard and two
  scenarios that are gone (`pause-names-every-count`,
  `pause-names-raised`); the mutation check was not run.
- The direct dirty marks (76 writes in the engine, 80 before) were not
  thinned: a clean node is not asked again at rest, so they are needed.
- The owner report's engine items 1 to 4 and 6 stand (docs/decisions.md
  says how each stands and which pattern to follow). Its seeds on this
  branch (.work/e-seed-*.log): 23499, 23567 and 23449 pass; 23466 (I8)
  and 23547 still fail.
- The review (docs/reviews/2026-12-06-engine-simplify.md): its blocking
  finding and its finding 3 are fixed; its finding 2 (the rest check
  needs an empty journal) and four notes are open.
- The model's tests: its unit tests ran (122 passed) and the first three
  test targets; the whole release suite was stopped for time, not
  finished.
- The mirror's filter first refused the new commits (nine lines of the
  public denylist: eight in main's own unmirrored commits, the model's
  review notes of 2026-12-05 and a Python byte-code file once committed;
  one a line of a run's output that this branch's formatting helper
  wrote into crates/store/tests/contract.rs in 39dc394 and 74964c0 took
  out). Fixed by the mirror's own rules (tools/export: two private
  paths, one exact replacement; its test passes). Main does not have
  these rules until this branch is merged: for main's run they were laid
  on main in the coordinator's scratch clone only.

## 2026-12-05 (late): the reading on core-fix 6947237, the held items, the mutation check on 32a8475 (sim-final, the simulator's author)

Branch sim-final: core-fix 6947237 and model-fix 0ba826b merged
(9ef0231, e063950). Logs in the simulator's worktree, .work/logs.

Done:

- The quick sets on e063950 (r1-e063950-quick-named.log): 0 to 199 none
  failing (seed 129 passes); 20400 to 20799 one, seed 20619, by the
  model's checker alone (E75 in docs/sim-findings.md: an approved
  replace carried out after another device moved the folder above;
  first sent as the model's, M1; the lead ruled it the engine's under
  MQ12, being fixed; the world's R1 count misses it too).
  20471, 20511 and 20645 pass. The lists made again (6d51329).
- Held item 1 (596fb20): read_only by a 403 only until the mounts answer
  that follows it, no timer; a first 403 no mounts answer followed, with
  every right on the mount, is the finding. rights-*-back without the
  two hours; rights-edit-6/7/8-back expect the edit up, nothing listed.
  On the engine before 6947237 the three fail by the new I10
  (r2-oldcore-a536c97-rights.log).
- Held item 3 (596fb20): on nfs the two scenes still failing were
  races/local-move-mount-remake[-then-scan]-nfs, by I3 then I10: the
  engine reads the share's folder made again as emptied (limit 1). The
  world leaves out exactly a folder the person made at a mount's place
  under the held number on a volume without birth times; the two scenes
  carry no expect line (converged or listed). The other three nfs scenes
  pass with their ends (r13-move-mount-scenes.log).
- Held item 2: the replacement scene is in .work/for-model-author.txt,
  run in a scratch tree (r6-scratch-model-scene.log: Team alone passes,
  Team and home reported, stripped passes). The test is in
  crates/sim/src/model.rs, not crates/model; not changed here.
- The lead's ruling on a move refused 403 against held rights:
  races/rights-<rename|move>-refused-<k> (32a8475); the two scenes where
  the 403 falls between the two changes of the rights fail on 6947237
  and are listed R18b until the engine's change.
- The mutation check on 32a8475: baseline 2,650 scenarios (2 failing,
  the R18b pair), the unmutated engine not caught, 28 of 28 mutants
  caught as meant, each in its required scene (two new:
  no-mounts-read-after-403, birth-time-ignored).

Not done: the final set on the final heads (the lead names them); the
model test a_confirmed_pause_restarts_the_count_the_engine_names still
fails until its second half is replaced.

## 2026-12-05 (night's end): eight more families, the mutation check on 90aed17; not the final set (sim-final, the simulator's author)

Branch sim-final at bb5063b: core-fix 25b7cf4 and model-fix 5f8edf2
merged. Readings on the sync machine; the two quick lists are still not
made again (they wait for the heads of record).

Done since the entry below:

- Families asked by the lead, each run on the newest engine head as it
  was built; the named corpus is 2,739 scenes:
  `races/recrash-*` (a second crash inside the recovery, 354),
  `races/two-*` (two devices on one item, one cut by a crash, 276),
  `<scene>-nfs|-ntfs|-apfs|-fat` (the local race, place and seven crash
  families on the other volumes, 618), `races/rights-*` (a share's
  rights taken away under an operation, 108), `races/restore-*` (63),
  `races/late-answer-*` (9), `races/full-*` (the disk full at each
  write, 27), `races/clock-*` (14).
- What they found on core-fix 25b7cf4, by the world: five scenes on nfs
  (a folder deleted and made again before a local rename's step: the
  two sides stay apart with nothing listed; the engine's by the lead's
  word). Three `races/rights-edit-*-back` scenes are with the lead as a
  question on the world's `read_only` test. Every other scene of the
  eight families passes the engine's judge and the world.
- The mutation check on 90aed17: baseline 1,156 scenarios, the
  unmutated engine not caught, 26 of 26 mutants caught as meant, each in
  its required scene.
- The fresh range 21200 to 21599 on 5459b4e (core-fix 22971fd): five
  failing seeds: 21253 by the world (a second mass-change pause that is
  not due after a taken approval; the engine's by the lead's word), and
  21285, 21301, 21407, 21481 by the model's checker alone.
- The named set on bb5063b fails in 30 scenes: the five on nfs, the
  three of the question, and 22 by the model's checker alone (four
  causes). None is on an expected list.

Half done, or not done:

- No mutation check on a commit after 90aed17 (scenes only were added
  since, no judge changed); the whole check comes on the final commit.
- No quick ranges on bb5063b: the last were on 90aed17 (0 to 199,
  20400 to 21199) and 5459b4e (the fresh range).
- docs/sim.md does not name the eight new families yet.
- The lists of expected failures: with the final set.

## 2026-12-05 (early): crash and pair families, a reading on 90aed17; not the final set (sim-final, the simulator's author)

Branch sim-final at 90aed17: core-fix 22971fd and model-fix 6238383
merged. A reading on the sync machine, not the final set: the two quick
lists are still not made again.

Done since the entry below:

- `races/crash-*` (364 scenes; 30566aa, 28b7247): an operation cut by a
  crash at each of its disk calls (an upload at each request), and the
  person's act before the restart's first step (`fault after-crash`).
  On core-fix 336da0f it found two causes by the world: the journal's
  replay of a download recorded Hearth's content over a file the person
  had changed since (14 scenes), and a person's new file at the name of
  a file just gone to the computer's trash was never sent (4 scenes).
  Both gone on 22971fd. A fault of mine in 30566aa (the act carried out
  inside the dying step) was corrected in 28b7247; six findings I had
  sent as the model's were of that fault.
- `races/place-conflict-copy-*` (fault `place-at-copy`) and
  `races/pair-*` (99 scenes: a folder's rename or delete with a file's
  transfer in it in flight): no finding.
- The world's judge, each after the lead's word: 28b7247 (a person's
  file at a mount's place is truly listed `mount_place_taken`), 1746202
  ("told" is the `mounts` answer alone, e2c1234 taken back; a removal
  counts only of a folder the device held as the mount's by its own
  record).
- The mutation check on 2a43af0: 26 mutants, the unmutated engine not
  caught, 25 caught as meant; `clash-parked-as-a-pair` was caught by
  the world but not in the scene named for it (90aed17 names
  `races/place-rename-file`).
- The reading on 90aed17: clippy; named 1,270 scenes, six failing, all
  by the model's checker alone (four `races/crash-replace-file-*`,
  `races/place-mount-file`, the scene
  `sim-a-confirmed-pause-restarts-the-count-it-names`, with it one of
  the crate's 174 lib tests); quick 0 to 199: none failing; 20400 to
  20799: 20645 by the model alone (20471 passes and is still on the old
  list); 20800 to 21199: 20983, 20995, 21031, 21045 by the model alone;
  determinism (50 seeds twice, none differed) and the archive pass. No
  finding of the engine's judge or the world's anywhere in it.

Half done, or not done:

- The mutation check on 90aed17 is running as this is written.
- The fresh range 21200 to 21599 was not run on 90aed17 (its run on
  6e9d983 had not ended).
- The lists of expected failures (the reviews' B1 and F1): with the
  final set, on the heads of record.

## 2026-12-04 (night): races on local operations, the second review answered; still not the final set (sim-final, the simulator's author)

Branch sim-final, with core-fix 6702f9e and model-fix c38ebc7 merged.
Readings only; the lists of expected failures are not made again yet
(the second review's F1), and the last full reading was on fd54aa4.

Done:

- Two named families that race the engine's local operations, asked by
  the lead after the engine's re-review found two data-loss paths
  between an operation's planning and its execution. The race fault
  could always place a person's change there; the named scenes raced
  transfers only, and a generated race seldom falls on a local
  operation. `races/local-*` (57 scenes, 5b8988d, the ruled ends as
  expect lines) and `races/place-*` (24 scenes, 1fa90c0, the new word
  `fault place`). On core-fix 7ac8e5f six local scenes failed by the
  world (an edit inside a local rename recorded with the old hash; a
  remade folder taken for a share's, and for a home folder Hearth
  renamed); on 6702f9e none does. One place scene fails by the world on
  6702f9e (a file at an arriving share's place: listed `stuck`); with
  the engine's author.
- The fresh range 21200 to 21599 (on 58460fd): 14 failing seeds. Three
  were the simulator's (bb35224 with 788480a, 7e8b7c6, 6b0647a), two
  were rulings on listings (dbd0346), two the engine's (21411, 21463,
  the second gone on 6702f9e), seven the model checker's alone.
- The second review (review-sim4 b3c8b93, docs/reviews/
  2026-12-04-sim-fixes.md), finding by finding:
  - F1 (the lists): open, with the final set. AGENTS.md no longer says
    the lists name their heads.
  - F2: 0eedcd1. A confirmation restarts the world's count only when
    the engine took it; the ended window is no longer added. Mutant
    `pause-names-raised` with the reviewer's scene required.
  - F3: d4976d1. The engine's row counts for a folder's delete only for
    an entry with no settled record.
  - F4 and N1: 4e98b11. The record of a removed mount's folder ends
    when the device is told the mount left (the lead's ruling); no
    delete goes into a mount the device was told had left.
  - F5: 2a43af0. Among the items at a clashing name one holds it.
    Mutant `clash-parked-as-a-pair`.
  - F6: this entry, docs/sim.md (the pause's count, the rules on
    mounts and listings, the two race families) and AGENTS.md.
  - N2: acted on in 3bf7301 (a removed mount's folder is looked for
    where the device holds it, not at Hearth's place).
  - N3, N5: nothing to change, as the review says.
  - N4: the test's comment said more than the code; corrected.
- Every commit since fad37cd that changes what a judge accepts, for the
  reviewer: 3bf7301, bb35224, 788480a, 7e8b7c6, 6b0647a, e2c1234 (a
  device is told of its mounts by the answers to mounts, changes, tree
  and wait, as the model reads it), 0eedcd1, d4976d1, 4e98b11, 2a43af0,
  dbd0346. Each names its ruling and its failing-first test in its
  message.

Half done, or not done:

- The mutation check: 26 mutants now. Running on 2a43af0 as this is
  written; not run on any commit after it (dbd0346 changes a judge).
  The whole check comes again on the final commit.
- No full reading (named, the three quick ranges, the fresh range,
  determinism, archive) on the head; the last was on fd54aa4.
- Scenes waiting outside the corpus for the model, in the author's
  worktree (.work/pending): the never-told case of quick 20837, quick
  21301's (an owner's other uploads wait with a 507), quick 20983's.
- A race on a conflict copy's creation (the engine chooses that name in
  the step that makes it) is not built.
- The named set is red on the head by six scenes: five local races on a
  share's move (the model checker's alone) and `races/place-mount-file`
  (the engine's). None is on an expected list.

Next: the mutation check's result, the conflict copy's race, a full
reading on the head, then the final set on the heads of record.

## 2026-12-04 (late): the first readings on the merged heads, the delta review answered; not the final set (sim-final, the simulator's author)

Branch sim-final. Merged: core-fix cfe0c13 and model-fix 99026c6 (the
last reading), after readings on core-fix 50b5342 / model-fix a4e67a1 and
core-fix 3f2bd7e / model-fix e7a0e1e. This is an account of readings.
The final set (the lists made again on the commit that carries them, the
whole mutation check) waits for the next engine head and the model's
head of record; until then the two quick lists in the tree are NOT true
of the head (the review's B1), and that is the next thing to do.

Later the same night, two more readings, still not the final set: on
b30969d (core-fix 6a9b89f, model-fix d9009f4) and on efc2c61 (core-fix
4f40e44, the same model head). Both: clippy, tests, named (555), quick
0..199, determinism (50 seeds twice) and the archive pass; quick
20400..20799 fails 5 and 20800..21199 fails 4, none the simulator's
after f6284a3: the engine's 20506 and 20794 (a retype of a share's only
file on a volume without birth times reads as the folder made again),
20556 (a `stuck` listing), 20645 (a `mount_root_missing` listing
dropped); the model checker's alone 20471, 20837, 20983, 21031, 21045.
Three more verdict-changing commits of the simulator, each after the
lead's word: f400ceb (a removed mount's folder stays removed and
listed; what the person puts there is theirs), b30969d (the removal is
judged against the mount as the device last knew it), f6284a3 (a file
Hearth moved into a folder the volume cannot hold is truly listed at
its synced place). The mutation check on f400ceb, with the two new
mutants: 24 of 24 caught as meant, the unmutated engine not caught. One scene waits outside the
corpus for the model (.work/pending in the author's worktree, the
never-told case of quick 20837).

What ran, last, on d6c6115 (the judges as the review asked, less the
correction 57a5f88), on the sync machine: fmt, clippy with warnings as
errors, 166 unit tests, the archive, determinism (50 seeds twice, none
differed): pass. Named: 553 of 554. Quick 0 to 199: 4 fail. 20400 to
20799: 8 fail. 20800 to 21199 (run on this branch before, so no longer a
fresh range): 14 fail. The mutation check on d6c6115: baseline 654
scenarios, the unmutated engine NOT CAUGHT, 22 of 22 mutants CAUGHT AS
MEANT. docs/sim-findings.md, "The readings on sim-final", has every
failing seed with its class.

The simulator's commits that change what a judge accepts (for the
reviewer; each message says which ruling the judge follows and names its
test). Before the delta review (reviewed at caf2be9; hashes as pushed):

- a78265f: a `Refused` listing named `mount_root` is held to that
  ruling's test (narrowed by ffad7c1).
- e1f515f: a folder newly made is the person's whatever number the
  volume gives it. Stricter.
- 13343d3: the model's adapter keeps the leaving base's row (quick
  21099).
- 90bf48e: F keeps the folders above an empty folder another side made
  (quick 20833).
- 1a1a54c: `mount_root_missing` stands through a restore of Hearth (the
  ruling on quick 129).
- bf5ba10: a departed mount's place stays one when another mount is
  placed there (quick 20883; narrowed by ffad7c1).
- 41e9497: a folder's delete follows the person by the settled record
  (the archived seed e59; narrowed by 75ef841).
- 88a7d0b: a `ReadOnly` listing is true only of an item that is there
  (quick 20823). Stricter.

After the review (docs/reviews/2026-12-04-sim-delta.md on review-sim3):

- 75ef841 (B2c): the settled record counts only while the entry is
  still inside the folder the person took away on Hearth (R8). Stricter.
- ffad7c1 (B2a, B2b): the world keeps, per mount, the folder the device
  held as that mount's own; `mount_root` and `MountGone` where another
  mount stands are true only of that folder, and a moved mount's
  contents are compared. Stricter.
- 47773c5 (the rulings on quick 21045 and 21031): a share whose place a
  folder of the person's holds is compared at its old place and its
  folder there must be listed; Hearth's item at that old name, listed
  `name_clash`, waits alone on Hearth's side.
- 68e56b7 (B3) and 57a5f88: a mass-change pause names only crossings,
  by the engine's numbers and by the world's own count, and a
  confirmation restarts only those. 57a5f88 corrects the count of
  68e56b7, which was too tight (the simulator's own false finding on
  quick 111, 20909, 21193).
- d6c6115 (N1, N3): a gone folder of the person's is forgotten; the
  item of a `ReadOnly` listing is looked up as the volume compares.

Not verdict-changing: 269d8d8 (a replay's log shows the model's trace at
the steps a model finding names), 033749a (a kept baseline names its
commit; the review's M3 and N5), 15195d3 (docs/sim.md, the workflow's
comment; M4).

The review's notes not acted on in code, and why:

- N2 (the adapter's choice between two leaving bases at one path): no
  scene has two nodes at one path that both leave; the rule would be a
  guess. Open, with the note's own words as the test to write when a
  seed shows it.
- N4: acted on, after the lead's answer on quick 20837. The world now
  asks, for a present mount whose folder the person removed, that it is
  listed `mount_root_missing` and that its folder is not made again
  (`removed_mount_folders_stay_removed`), with a mutant for each half
  (`mount-root-missing-unlisted`, `mount-root-missing-made-again`); and
  what the person puts at that place, empty too, is theirs, listed
  `mount_place_taken` beside the mount's listing (E49's empty folder is
  for a mount that arrives or moves). Verdict-changing; the commit is
  the one that adds this line.
- N5, the two parts not in 033749a: nothing checks that a mutant's
  binary was built from the mutant; runs side by side must use kept
  build folders of their own (the scripts used did). Open.
- N6 (`pause_crossings` items are the engine's examples): the model's
  row in docs/model-needs.md now says so (model-fix e7a0e1e).
- N7: as the reviewer says, right once B2a is fixed. Nothing to do.
- N8: nothing to do.

Half done, next:

- The expected lists: made again on the final heads, each with the
  heads it was made on in its first lines; the archived seeds' status
  lines with them (20511's and 20645's lines, the review's M1).
- The final set and the whole mutation check on that commit, the pause
  mutant on the corrected bound among them; a fresh range never run on
  this branch (from 21200).
- The refusal of another commit's baseline (033749a) was read, not shown
  by a run.
- The single commits between caf2be9 and d6c6115 were not built one by
  one; d6c6115 and 57a5f88 were.
- The two new mutants were run with the check on f400ceb (above), both
  caught by the world.



## 2026-12-02 (evening): the mount-folder rulings, the fresh range classed, second catchers; not yet ready (sim-fix, simulator author 12)

Built against the contract at Hearth 904d7d83 (through (s)). Merged:
model-fix 98177ec (a80cc6e) and core-fix 41f686c (7cac721).

Done (docs/sim-findings.md, "On sim-fix 7cac721 and after" and "Fresh
seeds 20400 to 20799", has the detail):

- docs/model-needs.md of model-fix 98177ec: the engine's
  `MountRootMissing` is the model's `mount_root_missing` on Hearth's side
  at the mount root's place wherever Hearth moves it; a listing whose
  reason begins `mount_root` is `mount_root` (the engine has none yet).
  The world judges `MountRootMissing` by the mount's identity
  (`Witness::mounts_folder_removed`, recorded when the person deletes or
  retypes a folder the device knows as a mount's), and its I3 reports any
  request Hearth refuses 403 `mount_root` and any removal inside a mount
  whose folder the person removed. The rule "a runner never sends a
  delete, move or change of kind of a mount's root, nor a move onto a
  mount's place" is a rule of the engine's requests, now judged by the
  world as well as the model; the simulated web already refuses a
  delete of a mount's top, and its rename of one is the mount's move
  (contract (o)), as docs/model-needs.md has it. The generator's device
  acts on a mount's folder stay: they are what the rulings judge.
- Two ruling scenarios: `rulings/mount-root-missing-a-deleted-shares-folder-is-never-sent`
  (passes every judge, the listing following an `admin mount-move`) and
  `rulings/mount-root-a-moved-shares-folder-is-never-sent` (R-MOUNT-ROOT,
  listed: the engine moves the folder back; sent to the lead).
- A unit test of `judge::mount_places_kept`; the one of `MountRootMissing`
  rewritten for the identity rule.
- E10, E54, E55 pass (core-fix): their seeds marked fixed. MR1 passes
  (model-fix b8296ea): off the list, and the fresh range's MR1-kind seed
  marked fixed. E62's outcome lines rewritten (more judges see it now)
  and its description corrected (the device had synced the folder).
- The fresh range 20400 to 20799 classed by three helpers (each reported
  to the lead): engine E63 to E74, the model's MR1 kind, and nine causes
  of the simulator's own, fixed with their regression scenarios and unit
  tests (the helpers' patches reviewed and applied).
- `no-root-guard`: the mutant asked the volume straight from `env`,
  bypassing the durability boundary the real check keeps, so the core's
  witness stopped most root scenarios before the defect could show; it
  now asks through `outside_to_read_root`. Its REQUIRED pair:
  `nextcloud/guards/root-replaced` and the new
  `world/root-replaced-found-at-a-reboot` (caught by I6[World]).

- `transfer-ignores-places`: its second catcher is
  `world/a-file-replaced-on-the-web-while-edited-under-another-case`
  (quick 111, shrunk on the mutant: an edit through another spelling on
  FAT while the web replaces the file). Single-device power cuts at an
  upload's chunks and finish, and a folder retyped through its own
  spelling, do not reach it. The hunt found the model's retype through
  another spelling (archived, sent).
- crates/sim/quick-expected-20400.txt lists the fresh range on this head
  with the helpers' findings.
- model-fix 308eabe merged (f15af99): R1 counted by item. Quick 20619
  still differs (MR2): traced, the world restarts R1's count only at an
  answered mass-change pause (three here), never at an idle `confirm`
  (the lead's ruling; a case in the unit test
  `a_mass_removal_without_a_pause_is_found_across_settled_points`); the
  model infers the pause's crossings from its own count because the trace
  lacks them (docs/model-needs.md, "(wanted) the pause's crossings"). The
  lead has asked the model's author for the field.
- Checked on a7b7211 (before the merge of 308eabe): named 1 of 547
  failing, as listed (R-MOUNT-ROOT); the scenario of quick 111 added after
  passes when run alone; quick 0 to 199 three failing as listed (E62);
  the archive test; unit tests (154, and the R1 test again on 0a60355); clippy `--no-deps -D warnings` and fmt clean for the
  simulator. Scratch copies and mutant volumes removed; the build volume
  hearth-sync-target-sim12 kept for the final set.

Not yet done (next):

1. MR2: when model-fix adds the pause's crossings to the trace, fill them
   from `PauseReason::MassChange`'s items (run.rs `answer_pause` has
   them), and take quick 20619 off quick-expected-20400.txt if it passes.
2. The final set, once the lead says core-fix and model-fix each wrote a
   "ready" entry, on one commit merging both ready heads: named; quick 0
   to 199 and a fresh range from 20800 (400 or more); determinism; the
   database cuts with the power-cut-at-request points; the full mutation
   run pinned to that commit (`tools/mutants.py`, with REQUIRED now
   asking two catchers of `no-root-guard` and `transfer-ignores-places`);
   tests, clippy, fmt. Then the "ready" entry with all figures.

## 2026-12-02: the second simulator review (2026-12-01) answered, P1 to P12; not yet ready (sim-fix, simulator author 11)

Built against the contract at Hearth 904d7d83 (through (s)); `CONTRACT`
moves with the engine at the merge. Engine: core-fix b0e8897 merged
(c176228); model: model-fix 7c9d85e merged. The review is
docs/reviews/2026-12-01-sim.md on origin/review-sim2.

Done, each with its tests or scenarios (docs/sim.md and
docs/sim-findings.md have the detail):

- P1: fresh seeds, quick 20000 to 20399 and generated 7000 to 7199 on
  2f0eff8: 40 failures, every one classed. Engine: E10 (a folder), E54
  to E62 (E56 to E61 fixed on core-fix since, their seeds marked fixed;
  E62 found by the quick set after this sitting's generator changes).
  Model: three seeds (fixed on model-fix), and MR1 (R1's count, listed).
  The simulator's own, fixed: eleven causes (the last section of
  docs/sim-findings.md). AGENTS.md and docs/sim.md: a readiness claim
  runs a fresh quick range of at least 400 besides 0 to 199.
- P3, P4: crates/sim/src/boundary.rs, the world's own judge of the
  durability boundary, from the simulator's record of every batch not
  yet durable and its own description of each call; the core's witness
  beside it as the engine's judge; a call the two judge differently is
  a disagreement of the set. `not-durable-witness-off` (the boundary
  gone, the witness silenced) is caught by the world's judge alone.
  `transfer-ignores-places` is caught by the witness only: the rows at
  the place are the planner's waits, which recovery does not read.
- P8: `fault power-cut-at-request` and `world/power-cut-at-request/`
  (24 cut points); `world/db-cut/after-commit-13`, 15, 17, 19.
- P2: `e2ee_required` true only of a top folder on the device that
  Hearth lacks while the policy stands; it excuses its own contents
  only; the reviewer's probe is a scenario.
- P6: tools/mutants.py: REQUIRED for transfer-ignores-places
  (`world/power-cut-at-request/request-22`), the reviewer's two mutants
  with named scenarios, `not-durable-witness-off`, `expect` out of every
  meant list, `hunt --locked`; second catchers written for
  missing-root-as-empty, no-root-guard, folder-delete-ignores-412,
  local-delete-unchecked.
- P7: web moves undone are judged by entry (`undone_web_moves`).
- P9: rule 10's retries are not banked; one per item or listing, lapsed
  at the next long wait.
- P10: the web's refusal cites O4 (2c34aab2); the restored name as
  contracts (r) and (s) give it (UTC); the policy value `default`
  (`admin e2ee-default`); a replace-move onto a mount's name is 409.
- P11: R-E2EE-MOVE excused by entry, Hearth's side only, with a world
  rule that the entry stays.
- P12: docs/sim.md says where each judge lives. Left as they are: the
  size of judge.rs and run.rs, and N8's three missing tests (a clash by
  Hearth's name, `run n`, the denied path by file id).
- The lead's rulings of this sitting: MountRootMissing true only where
  the device's person removed the mount's folder within its history
  (E56); NotSelected at an outside mount not allowed (E54's half); R1
  counts a file once; the world's own rule on a mount's place
  (`judge::mount_places_kept`, E62, from the simulator's record of the
  folders the person made); E61; the NTFS folder pin (model-fix
  7c9d85e's DiskRefused at the folder).

Figures on c176228 (runs11/final-c176228 and runs11/mutants-c176228.log
in the simulator's output folder):

- Named: 1 of 536 failing, listed (MR1); the model judged 495.
- Quick 0 to 199: 3 failing (E62, since listed in quick-expected.txt;
  on the head with the world's own rule on a mount's place, the same
  three, now found by the world's I10 as well; named 1 of 536, listed;
  the simulator's tests all pass).
- Quick fresh 20400 to 20799: 26 of 400 failing, being classed (three
  helpers, cls/BRIEF2.txt in the output folder; reports to the lead).
- Determinism: 30 seeds twice, none differed.
- Database cuts that took batches: named 35 in 35, quick 6 in 6.
- The full mutation check on c176228: the unmutated engine NOT CAUGHT,
  21 of 21 mutants CAUGHT AS MEANT. Catches: skip-download-hash 9,
  drop-conflict-copy 91, missing-root-as-empty 2, no-root-guard 1,
  blind-retry-after-412 63, synced-from-the-feed 253,
  ignore-precondition 78, no-fsync-before-swap 86, skip-upload-rehash 3,
  folder-delete-ignores-412 2, local-delete-unchecked 2,
  unlink-instead-of-trash 25, keep-a-copy 117, base-at-current-place 28,
  not-durable-before-outside 636, not-durable-witness-off 636,
  transfer-ahead-of-everything 626, transfer-ignores-places 1,
  r-e2ee-held-below-the-top 2, r-locked-listed-as-e2ee 6,
  transient-base 27.
- The simulator's tests on c176228: one unit test failed (R1's test
  numbered its nodes afresh each step), fixed after.

Not yet done (next):

1. Class the fresh range 20400 to 20799 (helpers running; their
   patches go to cls/fix2-*.patch against c176228).
2. A unit test of `judge::mount_places_kept` beside the E62 seed and
   quick 31, 129, 159 that show it. Second catchers for no-root-guard (`root-replaced-found-by-the-
   periodic-scan` does not catch it) and transfer-ignores-places (seed
   27 no longer does, the generator having moved).
3. The final set on one commit merging the ready heads of core-fix and
   model-fix (E10, E54, E55, E62 open on the engine; MR1 and older seeds
   on the model), with a fresh quick range never run before (20800 on).
4. The "ready" entry with all figures.
5. model-fix 98177ec (the lead, 2026-12-02; docs/model-needs.md there):
   merge it; map the engine's MountRootMissing to the model's
   `mount_root_missing` at the mount root's place on Hearth's side
   (wherever the mount moves), and its `mount_root` listing for a root
   whose folder the person moved (the device's folder then lists
   `other_name:<Hearth's place>`); the generator sends no delete, move or
   change of kind of a mount's root, and no move onto a mount's place.
   Not started.
6. Clippy with dependencies fails in crates/core on core-fix b0e8897
   (plan_pass.rs:705, `map(..).unwrap_or_default()`): the engine's; the
   simulator's own (`--no-deps`) is clean.
## 2026-12-06: M12, review 13's red seeds, the simulator's 23211, review 14's findings (sync-model, branch model-fix-m12)

Logs in .work/m12, each with its command as the first line.

- M12 (the simulator's 36 `races/crash-to-computer-trash-*`): a removal
  Hearth called for, cut by a crash with the file in the engine's
  temporary place and finished after the restart, follows Hearth on
  primary storage (R56). `m12_*` fails on baaa04f.
- Seeds 72537 (a restore resyncs as after a lost database: an unread
  file the person deletes is no act on Hearth's entry) and 73114
  (`name_clash` is true where the item waits to go, R4): checker faults;
  tests/review13_spans.rs fails on baaa04f.
- Span 0's 1553 and the simulator's 23049, and r13b's 72554: R55's
  file-by-file pass reads a file Hearth received by the row it stood for
  when its person moved it (109037c; r13b's 3865388 is the same rule,
  only its 72554 probe kept).
- The simulator's 23211: a file the disk let the engine read since its
  base was last lost was observed; a later deny does not make the row
  untrue (`sim_23211_*` fails on 2d883bb). 23371 is the engine's (the
  lead's ruling): the model stays.
- Span 68000's 69077 (stand-in): a folder refused `e2ee_required` waits
  as `name_clash` once another device's item has its name.
- The simulator's fresh seeds on engine 539b9ac (.work/m12/u1-replay-*.log):
  23427 (a lost database ends R6's watch), 23985 (a program's write is an
  edit the rights may refuse), 24119/24239/24311/23711 (names the
  engine's key joins and NTFS/FAT keeps apart: two permitted outcomes,
  the window inexact), 23547 (I4: what the person moves out of the
  engine's places is whole; `sim_23547_*` with its twin). 24062, 23595
  and 23863 posted as engine questions.
- Review 14's last mutants: `seen-restore-kept` and `seen-person-kept`
  killed by their controls (mut-seen-*.log).
- Review 14 (origin/review-model14): finding 1, the file-by-file pass
  follows a file through the temporary place
  (`review14_finding_*` fails on 7580c43); finding 2, its control kills
  `moved-row-any-content` (mut-moved-row-any-content.log); finding 3,
  `waits_to_move` dropped as redundant, `r4_a_files_own_entry_at_its_name_is_no_clash`
  kills `clash-own-id-any` (mut-clash-own-id-any.log).

## 2026-12-06: the thirteenth review's NTFS letters, outside storage generated, mutants, 23103 on NFS (sync-model, branch model-fix-r13b, not merged)

The review: origin/review-model13, docs/reviews/2026-12-06-model-delta-6.md.
Logs in .work/logs, each with its command as the first line.

- Finding 5: NTFS and FAT names compare through the upcase table Windows
  writes on the volume, kept as data (crates/model/data/ntfs-upcase-windows7.txt,
  from ntfs-3g's `ntfs_upcase_table_build`, checked against the MD5 it
  records for Windows 8's `$UpCase`), not Unicode's case pairs less
  ranges: 85 units differed. tests/review13_names.rs: the letters and the
  Greek titlecase joins fail on baaa04f (base-new-tests-baaa04f.log).
- Finding 6: the generator draws outside storage `Ext` (external or
  remote, with and without trash and versions; moved now and then; no
  move across its edge), and the coverage gate asks eight cells of
  outside storage besides the decision table's. The generator's test
  fails on baaa04f (same log).
- Note 9's unnoticed mutants: `pair-ended-entry-any`
  (`a_refused_name_whose_hearth_listing_is_dropped_is_held_untouched`),
  `waiting-rows-any-time` (`review13_a_resync_before_the_wait_excuses_no_dropped_row`)
  and `ever-every-row`
  (`sim_20711_rows_shown_at_the_step_that_lost_them_are_not_synced_afresh`)
  are killed (mut-<name>-baaa04f.log; each control passes on baaa04f).
  `carried-any-below` is equivalent: `disk_change` reads a step as
  `Moved` only when every path removed below the source stands below the
  target with the same kind and nothing else changed, so in a tree whose
  paths all have their folders, what lies below the item before equals
  what lies below its new place after.
- 23103 on a volume without birth times: the edit reading passes as the
  model stands (`sim_23103_without_birth_times_the_new_file_may_be_read_as_an_edit`,
  passing on baaa04f too: base-23103-baaa04f.log). The engine's old outcome
  (`name_clash` and `read_only_edit`, Hearth's file never back) is reported
  on `nfs` as on `ntfs` (scratch-23103-2.log): no reading gives it; for the
  lead if that outcome was what the ruling meant.
- Spans on edbe88b (.work/spans): 0 red on 1553, 72000 red on 72537 and
  73114 (the other model author's) and 72554. 1553 was red the same on
  baaa04f (model-fix .work/spans-baaa04f/span-0.log): a checker fault of
  finding 1 as built there, `Removal::unreceived_taken` read the synced
  row only at the file's present path, so a file whose folder (1553) or
  own name (72554) its person changed offline read as one Hearth never
  received when Hearth's delete took it. The row its person's moves took
  it from now counts. The rule is model-fix-m12's 109037c (the same
  reading, made there first); of this branch's 3865388 only the probe
  `seed_72554_*` is kept (1553's is `span0_seed_1553` in
  tests/review13_spans.rs). `seed_72554_*` fails on baaa04f
  (seed72554-baaa04f.log) and passes here (seed72554-head-x86.log).

## 2026-12-06: Hearth is source of truth; span 68000's seeds; the simulator's model-only list (sync-model, branch model-fix, not merged)

Logs in .work/logs8, each with its command as the first line.

- The owner's ruling "Hearth is source of truth" and R55 as he amended
  it the same day: a Hearth-made replace or removal of the device's
  synced content is no loss on primary storage, whatever the mount
  keeps; outside storage (`external`, `remote`) keeps the computer's
  trash and the `no_trash` hold. I1 (`Removal::changed_on_hearth`,
  `ServerView::on_outside_storage`), the `no_trash` truth and the
  stand-in follow it; the mutant `HoldsWhatHearthChanged` replaces
  `UnlinksWhereHearthKeepsNothing`. tests/source_of_truth.rs: five of
  its tests fail on a98d893 (r2-old-a98d893.log; the local-edit one, a
  guard, passes there too). Seed 68361 passes. Tests that pinned the
  trash on primary storage now pin "follow Hearth"; those about the
  listing's truth run on outside storage; four companions whose rule is
  gone were removed (seeds 927, 16900 and 1491's kept, 20574's and the
  second review's finding 4 moved to outside storage).
- Seed 69578: a stand-in fault (a share's leave told at its return with
  no mounts answer). Seed 69736: a checker fault (a content re-lived at
  a rename back into sync though the file was edited out there). M10: the
  merge, the stand-in and the clash truth read `one_name_key` (APFS full
  folding). Seed 22847 (the lead's ruling): a conflict copy takes the
  device's name. Each test fails on a98d893 (r4-old-review13.log).
- The simulator's 16 model traces (sim 34e16b6) replayed with the model
  at a98d893 (sim-old-a98d893.log, 15 red) and here (sim-new-1.log, 11
  red): 20711 and 22960 (checker faults), 22847 and M10 fixed; the 11
  left are engine faults by the lead's rulings (docs/model.md, "Seeds of
  span 68000 and the simulator's model-only list").
- Open: 23103's allowance on a volume without birth times (NFS); see
  above.

## 2026-12-05 (late night): the twelfth review answered (sync-model, branch model-fix, not merged)

The review: origin/review-model12 35264b3,
docs/reviews/2026-12-05-model-delta-5.md. Findings 1 to 3, seeds 62121,
63648 and 65078, notes 5, 7 and 9 and three of the four unnoticed
mutants: 31c9bd1 and fa74156 (each probe failed on 35264b3,
.work/logs6/probes-old.log). Then, from fa74156 (logs in .work/logs7):

- Seed 64928 (a stand-in fault, with a checker false green under it):
  the web moved a folder Lap holds synced into a folder at a path Lap's
  disk denies. By R42's point 4, as the ruling on seed 20983 reads it,
  the folder stays where Lap has it, listed `other_name`, Hearth's place
  `denied`; the hold pass read a denial only by the disk's paths, so the
  merge's removal of sixty files stood and paused. Hold by Hearth's place
  too; `check_kept_out_of_unheld_folders` now reports such a removal
  (it read only a folder the device refuses by name).
- Seed 65625 (a fault of the approval's reading, shared by the stand-in
  and the checker): another device moved sixty files into a share whose
  folder Lap's person removed. By the ruling of 2026-12-03 they leave
  Lap, asked about first; after the confirmation the stand-in counted
  them afresh, pause after pause, because a removal was due only where
  Hearth no longer had the entry, held another content or had it under
  an ignored name. An entry in a mount listed `mount_root_missing` has
  left sync too (`left_sync`, in `approved_loss`, the plan a pause shows
  and `heard_kept`). The review's shrink of 65625 had dropped the
  confirmations (the runner rule was its kind), so the test runs a
  narrowing by hand that keeps them, and both seeds also run whole.
- Seeds 66895 and 67303 of span 66000 on fe7d7da (a fault of the
  merge, older than the range): a second spelling (R4) that Hearth keeps
  under its old name kept both sides' contents as they were; only the
  name waits, the content syncs through the pair (the ruling on seed
  3861), and the synced row records it at Hearth's place.
- Spans (release, MODEL_REQUIRE_CELLS=1) on fe7d7da: 0, 62000, 64000
  green; 66000 red on 66895 and 67303 (fixed above); 68000 red on 68361
  (a `no_trash` hold of a synced file Hearth renamed and replaced: the
  case of the owner's ruling of 2026-12-06, "Hearth is source of truth",
  not yet built), 69578 (I7, a file deleted offline in a share that left
  and came back) and 69736 (I1, a copy renamed through `Thumbs.db` and
  edited offline): all three red the same on fa74156, open. A round on
  a98d893 is running (.work/spans-a98d893).
- Mutant `pair-ended-any`: in R42's scene no Hearth listing points back
  at the device's item, so `pair_ended` is never asked and the review's
  test could not tell; `a_refused_name_whose_pair_stands_is_held_untouched`
  (a rename to a name Hearth refuses, the web's delete unheard) fails
  with the mutant and passes without it.

## 2026-12-05 (night): the eleventh review answered (sync-model, branch model-fix, not merged)

The review (origin/review-model11 fd6d9bf, docs/reviews/2026-12-05-model-delta-4.md)
merged with its probes; each finding's probe failed on fd6d9bf (the
model at 9dd6134; .work/logs5/probes-old.log) and passes here. The lead's
rulings are quoted in docs/model.md.

- 1: R1 counts by the mount's identity (`MountPlaces` answers
  `MountView::id`; crossings still name places, read through the mounts
  of the moment). 2: the person's moves out of a mount leave its line
  (`moved_out_on_the_disk`, from the device's last look). 5: the count's
  own departed counted by item (`Items::has_left`); by the lead's ruling a
  heard, unsynced arrival is not in the line, so the review's scene is
  kept as the case where a question is due, and the synced case is
  `line_a_departed_item_whose_name_holds_a_synced_new_file_stays_departed`.
- 3: R19 takes a hash-null entry's unknown content as agreed only on a
  device whose download was altered in flight (a `corrupt` fault); a torn
  file is I4. `sim_e82_*` now shows the alteration as that fault.
- 4: the adopt check hears a path only from a read of its mount's feed to
  the last page (new `RequestKind::MountRead`; a bare `Changes`/`Tree`
  tells of no path). The simulator's adapter maps every read to
  `Changes`, so E84 is not judged in its runs until it names the mount.
- 6: NTFS keys map only characters of one UTF-16 unit. 7: the swap's
  mark ends when the content leaves the temporary place. 8 (seed 54821):
  a removal before a leave ends when the root syncs again. 9 (seed
  57715): R8's move out is found by the volume's spelling of the name.
- Notes 12 and 15 probed: both false greens, fixed (`entries_misplaced`
  reports an entry the outcome keeps that an engine's delete took;
  `taken_back` compares a folder's contents). The six unnoticed mutants
  each fail a test now (.work/logs5/mut-*.log).
- The lead's ruling on a restore while a mount's folder waits: rows stay
  off while it waits (I8, `waiting_mount_folders`).
- Span 58000 on c71d250 found two faults older than the range: 59779
  (every watch of files in use keyed by NFC; now by the disk's spelling)
  and 58489 (a listed item whose entry Hearth deleted held untouched).

Spans (release, MODEL_REQUIRE_CELLS=1) on bd58e1d, all green: 0-1999,
54000-55999, 56000-57999, 58000-59999, 60000-61999
(.work/spans-bd58e1d); release suites 1,143 tests, clippy and fmt clean.

## 2026-12-05 (late): seed 44307, the R1 ruling on case e2 (the disk's side), three checker faults of span 48000 (sync-model, branch model-fix, not merged)

From 2b3c164. Every fix with a test run first on the older code and
seen to fail there (logs in the worktree's .work/logs4).

- Seed 44307 (I10, a checker fault, failing the same on 78394f8 and
  4f5710f): Hearth moved a share onto the person's own `n1`, a restore
  took the device's synced row of the share's root, and the share left.
  `History::note_mounts` found the root synced nowhere and took Hearth's
  place for the device's folder: `n1` read as the departed share's.
  Where no row holds the root, the folder the device knows as the
  mount's (`known_folders`, which a restore keeps) is where it left from.
  `seed_44307_a_restore_keeps_which_folder_a_departed_mount_left_behind`.
- The lead's R1 ruling on case e2 ("a counted change belongs to the
  mount the file is in when the change is carried out"): Hearth's side
  followed it already; the disk's did not. A removal or overwrite on the
  disk was placed by its disk path in Hearth's tree, so after Hearth moved
  a mount, while the device's folder was still at the old place
  (removals go before moves), the mount's files counted in home, and the
  line held them in no mount. Now a disk path, a row of the line, and an
  item of a pause's plan are in the mount their synced rows say
  (`MountPlaces::of_row`), for the checker and the stand-in alike.
  `r1_a_removal_in_a_mount_hearth_moved_counts_in_that_mount` (silent on
  2b3c164: no question asked, none reported) and its twin
  `r1_the_line_of_a_mount_hearth_moved_holds_its_files_where_the_device_has_them`
  (2b3c164 asked, 60 against no line). docs/model.md, the guard's
  rulings.
- Span 48000-49999 on 1b0933a, three checker faults (the same on
  2b3c164): 48541, `check_mount_moves` found a deleted entry's item on
  the disk by Hearth's place of it, where another device's swap of two
  names had put the other file (`moved_item_place`: by the device's
  row); 48178, `from_the_mounts_own_folder` looked for the composed name
  of a file HFS+ holds decomposed in a mount's waiting folder; 48134, the
  exact statement set a file in use aside at the fault's place only,
  and the engine's move of the mount took it elsewhere
  (`SetAside::follow_engine_move`). One regression each.

Spans (release, MODEL_REQUIRE_CELLS=1): on 1b0933a 0-1999, 44000-45999,
46000-47999 green, 48000-49999 red (above). Round two on 0a4cc77: all
four spans green (.work/spans-0a4cc77), with every release suite (1,115
tests), clippy -D warnings and fmt clean on the same head.

## 2026-12-05: the mass-change guard's wrong runs and the lead's rulings on R1's line, an approval's end, a backend act and overtaking (sync-model, branch model-fix-guard, for model-fix; not merged)

On fcbab0d. docs/model.md, "The mass-change guard's rulings of
2026-12-05". Touched: `check/guard.rs` (the guard), `check.rs` (its
exports), `check/tests.rs` (`approved_loss`'s new argument, one unit
test), the stand-in (tests/common: the same line and outcome, three
mutants), tests/mass_guard.rs (new), tests/mutants.rs. Each regression
was run on fcbab0d's sources first and failed there with the checker
silent (logs in the worktree's .work/logs: `o1-*`, `o2-*`, `o3-*` on
fcbab0d; `b*` on the branch).

| Rule | Failing on fcbab0d | Twin |
| --- | --- | --- |
| R1's line: pending approved removals out | `denominator_a_burst_while_approved_removals_wait`, `mg5_the_line_counts_what_is_to_stay` | `mg5_twin_under_the_line_of_what_is_to_stay` |
| R1's line (b): the count's own departed items in | `line_the_counts_own_departed_items_stay_in_the_line` (99 of 400 reported there) | the same, 102 asks |
| R1's line (a): moves out heard in one read out | `line_moves_out_heard_in_one_read_are_out_of_the_line` | the same, the run that asks |
| an approval's end: a replace with a later content | `mg3_an_approval_covers_the_content_it_showed` (the unheard form) | `mg3_twin_the_approved_content_goes_unasked` |
| a backend act by the entry's version | `backend_act_a_new_version_of_the_same_content_counts_afresh` | the run that asks |
| overtaking | `mg4_removals_that_overtake_approved_replaces_ask_first` (unheard; the late question), `overtaking_uploads_removed_by_the_person_ask_first` (the late question) | the runs that ask; `mg4b_*` (cell E: none due) |
| heard through its own answers (the ninth review's note 17) | `heard_a_refusal_of_its_own_write_is_news_of_the_entry` | the run that asks |

| the quiet day ends an answered approval (the lead, from the seventh engine review) | `quiet_day_ends_an_answered_approval` | - |
| each file once: removed, put back, removed again | `a_file_removed_restored_and_removed_again_counts_once` | - |

| proof seed 30253: a removal after the approved replace was carried out is no overtaking | `proof_seed_30253_a_removal_after_the_replace_is_no_overtaking` (failing on 87bb1ab) | - |
| C9 of the proof seeds (10411, 16037, 30253): the stand-in named an approval's window under the line | `proof_seed_10411_a_pause_during_an_approval_names_only_counts_over_the_line` (failing on 87bb1ab) | - |

The simulator's mass-guard scenes replay clean with this model on
sim-final dcd8fc1 (all seven) and 7acd5d2 (mg-1c, mg-1d: the finding M8
was of the model merged there, without ruling (a)).

Pinned, already reported on fcbab0d: `mg1_*`, `mg1b_*`,
`approval_end_a_change_that_went_away_covers_nothing_later`. Mutants:
`LineCountsApprovedRemovals`, `ApprovalIgnoresLaterNews`,
`CountsOvertakingAsApproved`.

## 2026-12-05 (night): the proof seeds of 2d15e0e (sync-model, branch model-proof-seeds, not merged)

The proof's dry run at 2d15e0e failed in every span (69 seeds over 0 to
39999). Replayed one by one on 3b3f891: 66 still failed. Eight causes
fixed (docs/model.md, "The proof seeds of 2d15e0e"): three checker faults
(C1 one watch of files in use for I2 and R27; C6 the mount's own file
under another name; C8 an unread file deleted after a lost database) and
five stand-in faults (C2 local copies from unreadable files; C3 deny
spellings at the commit; C4 a share a restore brings back; C5 an unread
row at a refused path; C7 a known mount's folder after a restore, with
its consequence for `check_mount_moves`, seed 38581). Each with a test in
tests/proof_seeds.rs (12), all failing on 3b3f891, passing here; merged
with model-fix 40c1e7e, every suite green (regressions 679), clippy and
fmt clean. Then C10, new since 2d15e0e (spans on 48b8f13: 1696, 2530,
3410): the merge's name-clash loop undid stage 8's keeping of a folder
Hearth moved into one the device cannot hold; its test fails on model-fix
0032a5e and passes here, every suite green. And C11 (seed 2530 again,
after a restore): `check_kept_out_of_unheld_folders` now forgets the rows
held before a restore, as before a lost database. Merged model-fix
4f5710f; the trimmed spans (4000-9999, 40000-41999) on 9d836de found C12
(5385, 40397: stage 8 took a rename to a spelling the volume holds apart
for a holder of the name) and C13 (40309: `settled_base` lost a kept
file's row beside a waiting name clash), both in the merge, both failing
the same on model-fix 4f5710f; tests fail on 7ee3f2c, every suite green
on the fix. Open: C9, a pause shown during an approval naming a count
under the line (10411, 16037, 30253), the guard's (model-fix-guard).
Built against the contract pin in `CONTRACT`. Logs and the seed table in
the worktree's .work (seeds-table.md, REPORT-final.md).

## 2026-12-05 (night): the tenth review answered (sync-model, branch model-fix, not merged)

docs/reviews/2026-12-05-model-delta-3.md (review-model9 a7bfd89, merged).
Each fix failed first with the reviewer's probe on the head before it
(logs in .work/logs3); docs/model.md has a section for each.

| Finding | Commit | Probe (failing first) |
| --- | --- | --- |
| 1 (blocking), 2, 3 | 3b3f891 | `review10_readings_finding_1..3` (rd10-old.log) |
| 4 (case (b) half), 5 | c069d44 | `review10_mounts_finding_1_case_b_*`, `_finding_3_*` (f45-old.log); the share-at-its-place half is older and open |
| 6 | ba36fee | `review10_rights_finding_3_*` (f6-old.log) |
| 7 | 4a4eca6 | `review10_refuse_*` |
| 8 | 3109fe0 | `review10_rights_finding_2_*` (f8-old.log) |
| 9 | 56f95ba | `review10_rights_finding_6_*` (2; f9b-old.log) |

Also the deny-end scenes (664d048). The notes, answered:

- 10: the two reading guards matter only where the exact outcome is off;
  since 4a4eca6 that is far rarer (a set-aside place). Their tests stand.
- 11: as the review says, limit 1 as written; nothing to change.
- 12: by the lead's ruling, a departed share's folder its person renames
  away and back is the same folder: `History::removed_since` asks that
  the folder now there is not that one moved back (by identity,
  `earlier_places`). `review10_mounts_note_12_*` (failing on 56f95ba:
  n12-old.log).
- 13: the two runs count for nothing, as the review says.
- 14: docs/model.md's E36 text fixed; docs/model-needs.md says where
  `sim_21844_*` puts the denial and what the model does not judge.
  Regressions at this head: 678.
- 15, the four mutants: `no-strip-in-copy-of` is now noticed by
  `name::tests::a_copy_of_a_copy_is_a_copy_of_the_original`;
  `left-here-removals-ignored` by
  `review9_finding_7_the_new_folders_leftover_listing_is_untrue`;
  `i9-person-names-every-rename` by the ninth review's probe
  `review9_finding_5_a_copy_a_person_moved_*` (no longer ignored, in the
  review9 suite); `known-any-place` changes nothing that can pass: the
  reason is written at the code (check.rs, `from_the_mounts_own_folder`).
  Logs .work/m9/logs15.
- 16: read only, as the review says.

Not yet: the property spans with every change (the rule: two spans of
2,000 seeds, release, `MODEL_REQUIRE_CELLS=1`, before a head is called
done), the merge of model-fix-guard and of model-proof-seeds.

## 2026-12-05 (evening): the readings' last two mutants and the review's note 10 (sync-model, branch model-fix, not merged)

The lead: build the wrong run each of the readings' two unnoticed guards
stops, or show which other guard catches it first.

- `reading-crossing-allowed` and `reading-of-any-folder-kind-at-the-end`
  (3e129fc): in an exact window the retelling these guards stop is
  itself reported. Its acts keep a folder the disk lacks, or name a file
  nobody saved, so the settled outcome's I7 (or I4) catches it first.
  After any `admin refuse` no window of the run is exact, and there each
  guard alone stops the wrong run: a device that, on `nfs`, puts the
  person's home file into the share over its file
  (`nfs_a_move_across_the_folders_edge_gives_no_reading`), or deletes
  the share's file on Hearth after its person removed the mount's folder
  (`nfs_no_reading_where_no_folder_stands_at_the_place`). Each passes
  with its mutant on, and is reported without it (.work/m9/logs14). Not
  redundant.
- Note 10, limit 1 with ignored names (a false red): a mount's folder
  made again empty but for an ignored file is made again empty, so on
  `nfs` the reading "the known folder, emptied" is open
  (`readings::reading` counts no name outside sync as held).
  `nfs_a_mounts_folder_made_again_with_only_an_ignored_name_is_made_again_empty`
  failed before (.work/logs3/ign-old.log); on ext4 the same run is still
  reported.
- Note 10, answered in writing:
  - A mount below a folder renamed above it: the rename's paths are not
    inside the mount's folder, so it is not among the window's acts; but
    the folder is then not at its place at the window's end, and the
    guard tested above gives no reading. A false red at most.
  - A lost database or a crash inside the window: a reading changes
    only the person's acts; the engine's steps and the faults stay and
    are judged as in the exact run, so nothing new is allowed.
  - Two devices on such volumes: each reading changes one device's
    window, so a run that needs a reading on two devices at once passes
    under none: a false red, never a false green; open.
  - The inversion on a mount's own folder: `readings::inversions` takes
    any folder; an empty mount's folder that its person moved reads as
    deleted and made anew at the target, which is the plan's own reading
    (3.4 rule 3, no known child, no birth time): the mount's root
    missing and the new folder the person's, nothing deleted on Hearth.
    No run built.
- Note 17 is the guard helper's (the lead passes it on).

## 2026-12-05 (afternoon): the ninth review's findings 5, 7, 8, 9 and notes; the 403 rules' end and window; seeds 21973, 21813 (sync-model, branch model-fix, not merged)

On fcbab0d. docs/model.md: "The ninth review's findings 5, 7, 8 and 9",
"The 403 rules' end and their window", "A file in use whose folder
moved, and its end", "A leftover's listing not yet dropped". Each test
was run failing first on the older sources (logs in the worktree's
.work/logs3 and .work/m9, outside the repository).

| Change | Failing first | Test |
| --- | --- | --- |
| finding 8: the inversion's reading only where no known child is inside at the look | fcbab0d | `review9_finding_8_*` |
| finding 9: only a held entry's file whose version came down, or whose entry was made anew, takes its copy's name | fcbab0d | `review9_finding_9_*`; its companion `review9_finding_9_companion_*` (Hearth's version not back) |
| finding 5: one marker (`name::without_conflict_markers`); I9's person's name only where typed | fcbab0d | `review9_finding_5_*` (2); `sim_43_companion_*` changed as ruled |
| finding 7: a folder made after the leftover was removed is the person's (`History::person_removals`) | fcbab0d | `review9_finding_7_*` |
| (a) an owed 403 ends with an answered resend | cee6354's listing.rs | `ruling_403_a_write_sent_again_*`, companion `ruling_403_companion_an_unanswered_send_*` |
| (b) a 403 sets aside only the refused write's places | cee6354's outcome.rs | `ruling_403_companion_a_window_with_a_403_still_reports_an_undo_or_a_loss`, `..._what_was_left_unsent` |
| seed 21973: a file in use's end by the path its fault named | e8865b1's checker (the simulator's I2) | `sim_21973_*` (2) |
| seed 21813: a listing not yet dropped brings back no removed leftover | a0f165e's checker (the simulator's I10) | `sim_21813_*` |
| note 13: the mutants no test noticed | each mutant in a scratch copy | `review9_note_13_*` (2), `review9_finding_9_companion_*` |

The ninth review's notes, answered:

- 10 (the readings' edges): unchanged and open, each on the side of a
  false red (a finding where the plan allows the run): one reading per
  window; no reading for a window with a move across the folder's edge;
  `s1` and `ending` that differ only for a mount below a folder renamed
  above it (no run built); limit 3 that counts ignored names.
- 11: `RightsRefusal::Again` now also ends with an answered resend (item
  (a)); two refusals sharing a place stay judged on the strict side.
- 12: no change; the review broke each rule by a mutant.
- 13, the ten mutants: `reading-b-with-renames-or-no-known` and
  `reading-b-any-names` are noticed by `review9_limit_3_*` (227630f);
  `quota-ends-on-any-request` by `review9_companion_6_a_delete_*`;
  `carried-out-does-not-end-a-refusal` by `review9_companion_3_*` and
  `ruling_403_a_write_sent_again_*`;
  `inversion-of-a-folder-with-no-known-child` changes nothing since
  c2ef67d, where that condition was dropped and an empty folder moved
  may read as made anew (`nfs_an_empty_folder_*`);
  `copys-name-without-hearths-copy`, `held-copy-entry-under-any-name`
  and `own-write-any` are now noticed by `review9_note_13_*`.
  `reading-crossing-allowed` and `reading-of-any-folder-kind-at-the-end`
  are still noticed by no test. No wrong run was found that either guard
  alone stops. The crossing guard repeats `renamed_inside` for a rename
  into the folder, and a copy into the folder is allowed anyway. Both
  guards close readings, which puts them on the strict side. They are
  open. The fix's own mutants: `f8-known-child-off`, `f9-any-held-file`,
  `f9-no-came-down`, `f7-removal-off` and `b-whole-mount` are each
  noticed. `b-copies-not-set-aside` was noticed by nothing, so its
  clause was dropped (a conflict copy from rights refused comes only
  where the whole mount is set aside).
- 14: the scenario format lists `nfs`, `admin share-perms` and
  `fault deny-end` in place.
- 15: limits 1, 2, 4 and 5 are in the code since 227630f. What a
  `share-perms` step does to the exact windows is in the scenario
  format and in "The 403 rules' end and their window".
- 16: added to "where the model stands" below.
- 17: MQ12 "heard" through the answers to the device's own writes and
  its downloads: not changed here (guard.rs belongs to the other
  helper), and open.

Seeds of the simulator, replayed with origin/sim-final 86f2462 and this
model (release): 21784, 21973 and 21813 green; 21844 (no `deny-end` in
that adapter) and 21612 (the engine without 84e1758) reported. The lead
then ruled both, and origin/sim-final 42ea2e5 (engine 84e1758, model
81bcd11, the adapter's `deny-end`) passes every judge for 21612, 21655,
21844, 21784, 21813 and 21973 (the lead's replay). Built and pinned
after it: a row may take up what the device's own engine downloaded
and wrote, even under a denial (`sim_21844_*`, failing first on 81bcd11
with the simulator's I3); the folder's row wins once Hearth deleted the
old entry (`sim_21612_*`, which the model already judged so).

Where the model stands: ruled and not built, none. Open: the readings'
edges (note 10); MQ12's "heard" (note 17); the mutants
`reading-crossing-allowed` and `reading-of-any-folder-kind-at-the-end`
(note 13); the limits of 3.4 rule 3 outside a mount's folder on
`nfs` (docs/model.md, "What the model does not cover"). The proof of
record has not run on this head: it waits for the lead's confirmation
of both heads and another review.

## 2026-12-05: the ninth review's findings 3, 4 and 6 (sync-model, branch model-fix-b, for model-fix; not merged)

On 3523fd6. docs/model.md, "The ninth review's findings 3, 4 and 6".
Each test was run first on 3523fd6's sources and failed there; the
twins passed there (logs outside the repository, in the worktree's
.work/logs).

| Finding | Test (failing on 3523fd6) | Twin |
| --- | --- | --- |
| 3: a 403 against held rights owed at a settled point, whatever the listing | `review9_finding_3_*` (2) | `review9_companion_3_*` (also the mutant "a write carried out ending its refusal") |
| 4 (a): a `share-perms` step narrowed to the mounts a device acts on unread | `review9_finding_4_a_rename_the_rights_allow_is_not_undone_unsent` | `review9_companion_4_the_stand_ins_runs_*` |
| 4 (b): an undo judged by where the item ends | `review9_finding_4_a_refused_move_undone_in_two_steps_*` | `review9_companion_4_a_move_refused_twice_*` |
| 6: a quota listing on a 507 true until the retry is due | `review9_finding_6_*` | `review9_companion_6_*` (2; one for the mutant "`quota_told` ended by any request") |

## 2026-12-05 (morning): the eighth review answered; the 403 rules, the unread file and `nfs` built; seed 43 (sync-model, branch model-fix, not merged)

On top of 0ba826b. docs/model.md, "The eighth review's findings; the
rulings of 2026-12-05 built". Each change was run failing first: on the
tests of this commit with the sources of 0ba826b (the checker's files,
or the stand-in's where the stand-in changed), or with the one change
reverted in a scratch copy; both runs' logs are kept outside the
repository.

| Change | Failing first | Test |
| --- | --- | --- |
| review finding 1: case (b)'s I3 allowance by where the request comes from | 0ba826b's check.rs | `review8_a_file_moved_into_the_persons_folder_*`, `review8_the_persons_own_file_*`; allowed twins `review8_companion_the_mounts_own_content_is_sent` |
| finding 2: a 507 ends with an upload carried out in the mount | 0ba826b's listing.rs | `review8_a_507_of_long_ago_*`; control `review8_companion_a_quota_listing_right_after_the_507_is_true` |
| finding 3: twelve companions pin their finding | each target broken in a scratch copy (I8 of a device item Hearth lacks, I4 of a content nobody saved, the settled outcome's I7, untrue listings, the 20988 and 20819 allowances); the old assertions passed under four of those breaks | `ruling_holds_*` (8), `sim_21463_companion_*`, `sim_20988_a_row_*`, `sim_20819_no_trash_is_true_*`, `ruling_companion_a_file_at_a_mounts_place_*`, `plan_ruling_companion_a_kept_creates_*`, `sim_21031_*`, `sim_20983_companion_*` |
| seed 43: no copy of a copy (I9) | 0ba826b's check.rs: 0 findings on the wrong run | `sim_43_*` (2) |
| 403 against held rights, writes | 0ba826b's checker | `ruling_403_*` (2) |
| the same for a move (R18/R46) | 0ba826b's checker | `ruling_403_move_*` (2) |
| a move undone although the read after the 403 confirms the rights | 3f54258's checker; the second 403's allowance by a revert | `ruling_403_move_undone_although_the_read_confirms_the_rights_is_reported` |
| an unread file: no row, `name_clash` beside it, the copy after the read | 0ba826b's checker; 0ba826b's stand-in | `ruling_unread_*` (2) |
| review notes 4, 5, 6 (a crash for the copy's allowance; a kept folder's own row; a folder kept out of an unheld folder) | 2d15e0e's checker | `review8_note_4_*`, `review8_note_5_*`, `review8_note_6_*` |
| the unread file's carry-over under a denied path | 8c07b4a's outcome | `ruling_unread_a_file_under_a_denied_path_*` |
| `nfs`: E36's inversion as the third reading; a folder's delete takes only what its person removed (all volumes) | cdbecaf's checker | `nfs_an_inversion_*`, `nfs_companion_a_folder_with_a_known_child_or_a_child_lost_is_reported` |
| point 3's copy on the device side; a held delete-and-recreate (stand-in and checker) | d2e8cc7's stand-in, and its checker for the old shape | `ruling_holds_point_3_the_file_is_listed_itself_*` (changed as ruled), `ruling_held_delete_and_recreate_*` |
| MQ12 by what the device heard (the lead, 2026-12-05; seed 20619) | b7d62d4's guard.rs | `ruling_mq12_an_approval_holds_until_the_device_hears_of_the_change` |
| the simulator's nfs readings M2, M3 and seed 20711 (M4) | 3523fd6's readings.rs and check.rs | `nfs_a_moved_mounts_folder_*`, `nfs_an_empty_folder_*`, `sim_20711_*` |
| ninth review, finding 1: "the known folder" only on the limits' disks | c2ef67d's readings.rs; limit 3's three conditions each by a revert | `review9_finding_1_*`, `review9_limit_3_*` |
| ninth review, finding 2: case (b)'s move arm by the person's own move | 5db8eb2's check.rs | `review9_finding_2_*` (twin: `review8_companion_the_mounts_own_content_is_sent`) |
| a deny ends (`deny-end`); case (b)'s mount folder where the rows follow Hearth (outside-check b) | 4320d52 (no word; the rule by the root's row) | `a_deny_ends_*`, `kept_share_takes_*` |
| `nfs` and its readings | 0ba826b does not know the volume; with the readings switched off the two reading tests fail | `nfs_*` (3) |

New words: `admin share-perms "<mount>" <bits>`, the volume `nfs`
(neither drawn by the generator, so a seed's run is what it was).

Debug, the test machine, at this commit's tree: fmt and clippy clean;
lib 110, decision_table 92, mutants 57, properties 2 (default seeds),
regressions 634, replay 1, rulings 34 passed. Not run on this head yet
when this entry was written: the release suites and the proof of
record.

## 2026-12-05: where the model stands (sync-model, branch model-fix, not merged; HALF DONE)

The head of the work described in the entries below is e9bb3ff; at it
the property test with its default seeds passed too (2 passed; debug,
the test machine).

Not run on any head since d9009f4: the release suites and the proof of
record (seeds 0 to 53999 with the coverage gate, and the three
determinism pairs). The lead holds the proof back until the rules are
final. A reading of the proof on d9009f4 ran on the bench machine for
seeds 0 to 47999 with one red seed, 21285 (I9), in a scene the
told-by-the-mounts-answer rule has since changed; it was not run again.

Ruled and not built:

- "while a file is unread (the disk refuses the read), Hearth's
  different entry at its name is a listed name_clash beside the file's
  own listing; two listings on one path are two items": the lead's
  scene is a device with its database lost and a file whose read the
  disk refuses (or a program holds open), Hearth holding another
  content at the name; when the read succeeds, equal content is one
  item, different a conflict copy sent and Hearth's file at the name.
- A write refused 403 `no_permission` against rights the device holds:
  the device reads the mounts again at once, one read a refusal, and
  plans on that answer; `read_only` listed for a file whose mount, by
  the last mounts answer the device received, allows the write, with no
  mounts request after the 403, is a finding.
- The volume without birth times ("nfs": ext4's name rules; a flag "no
  birth times, numbers handed back"), on which five readings of a
  mount's folder made again are accepted beside the exact one. The
  model does not know the volume at all and cannot read the simulator's
  scenes that name it.
- Point 3's copy on the device side in the person's-folder shape (the
  lead's decision (1); a patch against d9009f4 is kept outside the
  repository), the delete-and-recreate scene behind a hold, and the
  simulator's seed 43 (a conflict copy of a conflict copy passes I9;
  not looked into).

## 2026-12-05 (early): case (b) of a mount moved onto the person's folder, mounts by what the device was told (sync-model, branch model-fix, not merged; HALF DONE, the proof of record not run)

On top of d9009f4. Rulings quoted in docs/model.md, "A mount synced
here, moved onto the person's folder" and "Mounts by what the device
was told". Reverts as in the entry below (a scratch copy of the tree
with a build of its own, debug, the test machine).

| Change | Reverted | Fails without it |
| --- | --- | --- |
| case (b), stand-in: the hold has the mount's root and the person's folder only | the case's branch in `hold_back` | `seed_21045_case_b_a_synced_mount_moved_onto_the_persons_folder_syncs_through_the_pair` |
| the synced mount's root covers nothing below it | `synced_roots` | both `seed_10299_*` |
| I3 lets the mount's own content through | `from_the_mounts_own_folder` | `seed_21045_case_b_*`, `ruling_holds_point_1_an_edit_*` |
| the place's listings explain the root alone | `holds_the_place_alone` | `seed_21045_companion_*`, `seed_21031_companion_*`, `seed_10299_companion_*`, `ruling_holds_point_1_companion_*` |
| such a mount is no waiting mount | both `!synced_at_old_place` | six `ruling_holds_*` companions (`frozen_share_reported`: no "edit behind a hold") |
| told, stand-in: a share back at its place before the device's next round never left for it | the arm in `tell_share_back` | `seed_113_a_returning_mount_keeps_its_versions` |
| told, stand-in: an untold leave's root is a present mount's | the chain in `mount_roots_as_told` | `seed_20837_a_mount_is_judged_by_what_the_device_was_told` |
| told, history: a removal before the device is told makes the root missing | `believed` in `note_roots_missing` | both `seed_20837_*` |
| told, outcome: a change waits in a departed folder only on a told device | the filter on `departed_folders` | `seed_113_companion_a_second_copy_is_reported` |
| a newly listed departed folder is judged by the folder | the `departed_folder` call in `listed_gone_while_present` | `seed_22635_the_departed_folder_is_where_the_device_knew_it` |
| a told leave ends the removed root's hold, stand-in | the removal after `share_left_on` | `ruling_a_removed_roots_hold_ends_when_the_device_is_told_the_mount_left` |
| the same, history | the removal in `note_told` | that test and its companion |

Assertions changed in older regressions, scenarios untouched, as the
lead's decision requires (listed in docs/model.md): 18 tests of
`seed_14152_*`, `ruling_holds_*`, `review6_finding_2_*`,
`seed_10299_companion_*`.

Run on the test machine at this commit's tree (debug): `ci/cargo.sh
test -p hearth-sync-model --locked --lib --test mutants --test rulings
--test decision_table --test replay --test regressions`: 110, 56, 34,
92, 1 and 584 passed, 0 failed; `ci/cargo.sh clippy -p
hearth-sync-model --all-targets --locked -- -D warnings` and `ci/cargo.sh
fmt --all --check` clean. `--test properties` with its default seeds
passed before the last two changes (the hold's end, the lints) and was
not run again. Not run: the release suites, the proof.

## 2026-12-05: a folder moved into a folder the device cannot hold stays too (sync-model, branch model-fix, not merged)

On top of 28fba8e, by the lead's answer (quoted in docs/model.md with
plan ruling (2)). The regression is the decision-table test
`finding_7_a_device_only_file_keeps_its_folder_when_hearth_moves_it_away`,
whose assertions changed as the ruling requires; at 28fba8e, where only
files stay, the tree it now asserts is not what the merge gives (the
test passed there with the old assertion). Debug, the test machine:
lib 110, decision_table 92, mutants 57, rulings 34, regressions 617
passed; clippy and fmt clean; the property test not run on it.

## 2026-12-05: plan ruling (2) and seed 20983; seed 21031's rows (sync-model, branch model-fix, not merged)

On top of 17432f8; docs/model.md, "A file Hearth moved into a folder
the device cannot hold; the rows of a moved mount".

| Change | Reverted | Fails without it |
| --- | --- | --- |
| the merge keeps a file moved into a folder the device cannot hold | the call of `keep_what_moved_into_an_unheld_folder` | `sim_20983_a_file_moved_into_a_folder_the_device_cannot_hold_stays_and_syncs` |
| its listing on Hearth's path is true by the folder above | `in_a_folder_the_device_cannot_hold` | the same test |
| a folder at a moved mount's new place is not the mount's while the known one is on the disk | `known_elsewhere` and `paired` | `sim_21031_the_rows_of_a_moved_mount_follow_hearth_and_its_folder_does_not` |

Debug, the test machine, at this commit: every target of the crate
passed (lib 110, decision_table 92, mutants 57, properties 2 with its
default seeds, regressions 617, replay 1, rulings 34); clippy and fmt
clean.

On the engine's traces (the simulator's replay with this tree, its
branch at dcceda7): the shrunk scenes of 21031 and 20983 pass. Seed
21045's shrunk scene stays reported and is classed as not the
checker's (told the lead).

## 2026-12-05: plan ruling (1), a kept create whose name Hearth later holds; row B.1's name (sync-model, branch model-fix, not merged)

Row B.1's name: reverted, the stand-in's leaf and the checker's name
test, each alone; both fail
`plan_ruling_an_edit_of_a_gone_entry_goes_up_under_the_files_present_name`.
Debug, the test machine: with plan ruling (1) every target of the crate
passed (lib 110, decision_table 92, mutants 57, properties 2 with its
default seeds, regressions 613, replay 1, rulings 34); with row B.1's
name on top mutants 57, rulings 34, regressions 614; clippy and fmt
clean.

On top of 76e2486; docs/model.md, "A kept create whose name Hearth
later holds". Reverted: the file's joining of its name's clash
(`kept_create` in `resolve_server_clashes`); fails without it:
`plan_ruling_a_kept_create_whose_name_hearth_later_holds`, its
companion and `seed_10299_companion_*` (assertion changed, scenario
untouched).

## 2026-12-05: a refusal's listing by what the device was told; a lost approval (sync-model, branch model-fix, not merged)

On top of 98fdb16; docs/model.md, "A refusal's listing by what the
device was told; an approval lost with the engine". At 98fdb16 the
property test with its default seeds, decision_table and replay passed
(2, 92, 1; debug, the test machine).

| Change | Reverted | Fails without it |
| --- | --- | --- |
| `refused:quota` true by a 507 the device received in the mount | the quota disjunct of `told_refused` | `sim_21301_a_quota_listing_on_another_upload_of_the_same_owner_is_true` |
| a change of a file listed refused waits | `listed_refused` in the outcome | the same test |
| an approval is lost where the device asks again after its engine died | the call of `lose_approval` | `race_an_approval_lost_with_the_engine_is_asked_for_again` |

On the engine's traces (the simulator's replay with this tree, its
branch at 518aac0): crash-approved-01 and -02, place-mount-file,
crash-replace-file-edit-24 and -remake-25, seeds 21301, 21545, 20995
and its scene of a confirmed pause pass.

## 2026-12-05: a file at a mount's place, the crash-replace scenes, seed 20995 (sync-model, branch model-fix, not merged)

On top of 5f8edf2; docs/model.md, "A file at a mount's place; a
conflict copy after a crash; a file renamed out of sync".

| Change | Reverted | Fails without it |
| --- | --- | --- |
| a person's file at a mount's place takes it, stand-in | `a_file` | both `ruling_*a_file_at*` tests |
| the same, the listing's truth | the file's branch in `place_taken` | `ruling_a_persons_file_at_an_arriving_mounts_place_takes_it` |
| a content may stay once where the record did not hold that the file had it | the `excuse` | `race_a_conflict_copy_after_a_download_the_record_did_not_hold_is_allowed` |
| a content Hearth holds outside sync is not retired by a program's write | the `outside_sync` filter | `sim_20995_a_file_hearth_renamed_out_of_sync_keeps_its_content` |

## 2026-12-05: a pause judged by the plan it showed; seed 21407 (sync-model, branch model-fix, not merged)

On top of 73e7fbe; docs/model.md, "A pause is judged by the plan it
showed; a kept folder's row".

| Change | Reverted | Fails without it |
| --- | --- | --- |
| a named count is over also by the plan the pause showed | `by_plan` | `pause_crossings_a_pause_is_judged_by_the_plan_it_showed` |
| a kept folder's stale row does not stand for its old place | `row_of_a_kept_folder` | `sim_21407_a_kept_folders_row_at_its_old_place_is_history` |

`sim_21253_*` passes by the first change (a second mechanism, counting
at the download onto the empty path, was built, found unneeded on the
engine's trace of seed 21253 and taken out again). On the engine's
traces (the simulator's replay with this tree): its scene
`sim-a-confirmed-pause-restarts-the-count-it-names`, seeds 21253 and
21407 pass.

## 2026-12-05: told by the mounts answer alone; seed 21481 (sync-model, branch model-fix, not merged)

On top of 6238383.

| Change | Reverted | Fails without it |
| --- | --- | --- |
| a device is told of its mounts by a `Mounts` answer alone (the lead on seed 20645) | changes and wait answers telling too | `seed_20645_only_a_mounts_answer_tells_a_device_that_a_mount_left` |
| `no_trash` true of a `trashed` removal on a mount without versions (E61; seed 21481, which the entry below wrongly lists as not the checker's) | `trashed_blind` | `sim_21481_no_trash_is_true_of_a_trashed_removal_on_a_mount_without_versions` |

The stand-in reads the mounts (a `Mounts` request) at the start of a
round whenever they changed since it last did. Debug, the test machine,
at this commit: lib 110, mutants 57, rulings 34, regressions 601, all
passed; clippy and fmt clean.

## 2026-12-05: seed 21465 (sync-model, branch model-fix, not merged)

On top of 3f639c7; docs/model.md, "An upload whose answer was lost,
replaced by a backend edit". Reverted: the allowance
(`unknowingly_sent`); fails without it:
`sim_21465_a_conflict_copy_of_an_upload_a_backend_edit_replaced_may_stay`.
Debug, the test machine, at this commit: lib 110, mutants 57, rulings
34, regressions 598, all passed; clippy and fmt clean.

Classed on the engine's traces and reported to the lead as not the
checker's: seeds 21253 (the model counts fifty overwrites where the
pause names fifty-one), 21351 (a denied file's listing replaced by a
pointer), 21407 (the synced tree records a folder where the device
holds Hearth's file) and 21481 (`no_trash` on a removal Hearth reports
`trashed`).

## 2026-12-05: a departed folder watched from the telling answer (sync-model, branch model-fix, not merged)

On top of f888e42; docs/model.md, "A departed folder is watched from
the answer that tells the device".

| Change | Reverted | Fails without it |
| --- | --- | --- |
| R6's watch begins when the device is told | the `told_gone` filter | `sim_21285_a_download_put_in_place_before_the_device_is_told_the_share_left` |
| a root removed before the mount left leaves no folder behind, also after the hold's end | (shown by `seed_7525_a_removed_mount_folder_leaves_no_departed_folder`, which failed with the first change alone) | that test |

The stand-in now shows the answer that tells a device of a leave as a
`Mounts` request of its own, ahead of what the device does about it
(the mutants `i10_takes_a_departed_share_away*` showed the removal a
step before any answer).

Debug, the test machine, at this commit: lib 110, mutants 57, rulings
34, regressions 596, all passed; clippy and fmt clean; decision_table
and replay not run again (nothing of theirs changed).

## 2026-12-05: the pause rule's exception closed; the simulator's seed 21581 and its race scenes (sync-model, branch model-fix, not merged)

On top of c38ebc7; docs/model.md, "Named pause crossings", "A content a
program wrote over" and "A moved mount's folder deleted at its old
place".

| Change | Reverted | Fails without it |
| --- | --- | --- |
| a named count that was not over is not restarted after an outside event either | the `owed` condition put back | `pause_crossings_an_outside_event_restarts_nothing_that_was_not_over` |
| the settled outcome retires the content a program's write replaced | the `retire` | `sim_21581_a_content_a_program_wrote_over_is_not_looked_for` |

| the same for a synced content Hearth's entry still held (seed 21463) | `hearth_has_it` | `sim_21463_a_synced_content_a_program_wrote_over_is_an_edit_of_it` |
| a mount's folder on the disk is known while its synced row has moved ahead of it | `mount_folders` in `removed_mounts` | `race_a_moved_mounts_folder_deleted_at_its_old_place_retires_nothing` |

Run on the test machine at this commit (debug): lib 110, mutants 57,
rulings 34, decision_table 92, replay 1, regressions 594, all passed;
clippy `-D warnings` and fmt clean. The property test was not run on
it.

Seed 21581 was read on the engine's own trace: the simulator's replay
(`replay <file> --model`) run from a scratch worktree of the
simulator's branch with this branch's model in it.

## 2026-12-05 (early): named pause crossings (sync-model, branch model-fix, not merged)

On top of 72f7051. The rule is quoted in docs/model.md, "Named pause
crossings".

| Change | Reverted | Fails without it |
| --- | --- | --- |
| a confirmation restarts only the named counts that were over | the intersection in `Guard::end_approval` | both `pause_crossings_a_count_*` |
| a named crossing under the thresholds is a finding | the finding narrowed back to an empty count | both `pause_crossings_a_count_*` |

The mutant `NamesEveryCount` and its test
`naming_a_count_under_the_thresholds_is_caught` (tests/mutants.rs). The
suites and lints run at this commit are in the entry above's commands;
counts: lib 110, mutants 57, rulings 34, decision_table 92, replay 1,
regressions 587, and `--test properties` with its default seeds: 2
passed, 0 failed (debug, the test machine).

## 2026-12-04 (late night): the simulator's first findings, the seventh review, the reading of the proof (sync-model, branch model-fix, not merged; HALF DONE, the proof of record not run)

On top of the second round (a587e70). Rulings are quoted in
docs/model.md, "The simulator's first full reading and the seventh
review". Each change has a regression that fails without it; the
reverts were run in a scratch copy of the tree with a build of its own
(debug, the test machine), as in the entry below.

| Change | Reverted | Fails without it |
| --- | --- | --- |
| R52's risk follows the entry through its person's unsent rename (quick seeds 20869, 20511) | `outside_change`'s `moved()` | `sim_20869_a_backend_edit_downloaded_over_a_renamed_file_is_r52s_risk` |
| R54 (question M22, closed by the owner 2026-12-04): the risk also where Hearth deletes or trashes the entry (quick seeds 20801, 20577) | `entry_gone` | `sim_20801_a_backend_edit_then_hearths_delete_is_r52s_risk` |
| what was saved into a replaced root's folder leaves the counts at root-back (quick seed 20843) | the drop in `check_versions` | `sim_20843_what_was_saved_into_a_replaced_roots_folder_leaves_with_it` |
| a row written while the root is away is judged by the disk as last seen (quick seed 20988) | `seen_before_the_root_left` | `sim_20988_a_row_written_while_the_root_is_away_records_what_was_read` |
| `no_trash` true of every removal reported `deleted` (quick seed 20819) | the `reported_deleted` disjunct | `sim_20819_no_trash_is_true_of_a_removal_reported_deleted` |
| review 7, finding 1: a moved item is followed only while it is the same item | the two stops in `rows_and_places_when_moved` | `review7_finding_1_a_new_file_at_an_old_place_inherits_no_entry` |
| finding 2, stand-in: row B's folder at a mount's place is the person's | `kept_by_row_b` in `known` | both `review7_finding_2_*` |
| finding 2, checker: the unedited rest may leave a listed folder | the filter in the untouched rule | `review7_finding_2_row_bs_folder_at_a_mounts_place_stays_listed_and_the_rest_leaves` |
| finding 3: an upload is an entry the device made out of that file (`History::went_up_as`), in the rule | the call in `held_edits` | both `review7_finding_3_*` |
| the same in I8's allowance | the call in `moved_into_held_folder` | `review7_finding_3_a_deleted_files_row_is_no_new_upload_of_the_edit` |
| finding 4: `read_only_edit` behind a hold by the carrying row only | `!all.behind_a_mount_hold(path)` | `review7_finding_4_read_only_edit_behind_a_hold_is_judged_by_the_carrying_row` |
| note (a): row A's copy is `read_only_create` | `!row_a_copy` | `review7_note_a_row_as_copy_listed_read_only_edit_is_untrue` |
| note 7: rights at the entry's mount | the entry's path | `review7_note_7_rights_are_judged_at_the_entry_and_at_a_replaced_file` |
| note 7: the right to delete of a move onto an item | that disjunct | the same test |
| finding 5, stand-in: the edit's folder steps aside | the branch (name kept instead) | both `review7_finding_5_*` |
| finding 5, checker: a row in the folder made aside | `in_the_folder_or_one_aside` | `review7_finding_5_the_edits_folder_steps_aside_where_hearths_file_may_not_move` |
| a refused held edit stays listed after its row is gone | `refused_copies.extend(sent.refused)` | the same test |
| the stand-in sends an edit before the moves | the preference | six `seed_*_of_the_reading_on_58d92bf_passes` (24, 3374, 5104, 7394, 9796, 14331) |
| a move's target judged by its place too | `rights_at` | `seed_1048_of_the_reading_on_58d92bf_passes` |
| a file made in a waiting mount's own folder is not point 4's | the exclusion in `made_in_a_moved_folder` | `seed_17438_a_file_made_in_a_waiting_mounts_own_folder_waits_with_it` |

One filter (rows of entries other files stood for) was built for
finding 3 and removed again: with `went_up_as` no regression failed
without it. The second companion asked for seed 20988 is
`sim_20988_companion_a_delete_sent_while_the_root_is_away_is_reported`.

Three older companions changed their construction, not their scenario
(`seed_16900_companion_*`, `seed_20574_companion_*`,
`seed_53875_a_no_trash_rows_place_*`): the ruling on seed 20819 makes
the listing they called untrue true; see docs/model.md.

What ran:

| What | Where | Commit | Result |
| --- | --- | --- | --- |
| the regression file, debug (`cargo test -p hearth-sync-model --locked --test regressions`) | the test machine | the tree of this entry's commit | 575 passed |
| clippy, the model crate, all targets, warnings as errors; `cargo fmt --all --check` | the test machine | the same | clean |
| the reverts above, each with its tests | the test machine, a scratch copy | as each change came | each fails as listed |
| scenarios written by hand for each change (replay, every step printed) | the test machine | as each change came | 0 violations each at the end |
| the whole proof as `.github/workflows/model-proof.yml`, as a reading | the test machine, four runs at a time, from a checkout frozen at 58d92bf | 58d92bf | stopped after ten spans of 27 (the head had moved on): spans 10000, 12000 and 18000 passed; red seeds 24, 1048, 3374, 5104, 6866, 7394, 9796, 14331, 16511 (the stand-in's own panics, and 6866 I10) and 17438 (I10); all ten are regressions now and pass. No determinism pair ran |

Not run on this head: the release suites, the proof of record
and its three determinism pairs. Spans 20000 to 52000 have not been
read on any head of this round.

Not built yet (the rulings are quoted in docs/model.md): the device
side of point 3's conflict copy by the lead's decision (the seventh
review's finding 6); the delete-and-recreate scene; the simulator's
seed 43; the two cases of a waiting mount (seeds 21045, 21031); the
three plan rulings; the rule on named pause crossings.

## 2026-12-04 (night): the ruling's second round and the sixth review (sync-model, branch model-fix, not merged; the whole proof started on this head, not finished)

The lead's second round on "Holds keep names and moves, never unsent
content" and the sixth review's standing findings
(docs/reviews/2026-12-04-model-fixes.md on review-model6). The rulings
are quoted in docs/model.md, "The ruling's second round"; what a runner
must do is in docs/model-needs.md.

Built:

- Point 3 by the plan's permission rows: Hearth's version comes down at
  its name; the edit is a conflict copy, uploaded beside the entry where
  the mount gives the right to create, else on the device only and
  listed `read_only_edit` itself. The copy is the person's file where
  the hold has it.
- Point 4: a file the person made in a folder Hearth moved into a mount
  this device does not sync goes up as new in home.
- Point 5: a file of Hearth's that holds the name of a folder to be made
  steps aside (the plan's row "file and folder").
- Point 6: a file in use behind a hold is listed `in_use` itself; the
  checker no longer excuses an unlisted one.
- `check_held_edits` follows entries, never content.
- Rights: the stand-in's Hearth refuses a write its mount's rights deny,
  and `check::check_rights` reports one recorded as carried out. That
  found four faults: row A's conflict copy uploaded without the right to
  create (now local, listed `read_only_create`); a child renamed inside
  a share after its folder was moved in (order of the stand-in's
  moves); a file uploaded into a read-only share that came back (the
  rights of a create are read by its place too); and the row "file and
  folder" moving Hearth's file aside without the right to delete, on
  which the lead ruled (seed 21452: the folder steps aside under a
  conflict copy's name).
- The sixth review: finding 2's shape A (a synced file moved into the
  person's folder keeps its id and entry); finding 3 (the allowances for
  what waits on Hearth follow the entry); finding 4 (companions pin
  guarantee, text and path); note 6 (the path in NFC).
- `.gitattributes` at the root keeps the chunk crate's copied test data
  byte for byte (that crate is not on this branch; no other hash-pinned
  copied data was found outside crates/core, which this author does not
  open).

The sixth review's finding 5 and notes, answered:

- The record of the commits before this round: bc38c28 does not compile
  (E0597 in outcome.rs, fixed in d596c61); no test named in its entry
  can have run on it. d596c61 narrowed `send_held_edits` to files inside
  the held folder; that narrowing went with 53cd6dc. A bisect over this
  branch must skip bc38c28.
- The mirror record: beside the six files of crates/model that differ in
  comment lines, `.github/workflows/model-proof.yml` differs on the
  mirror's `proof-run` commit (a `push` trigger for that branch, and
  default first and last seeds of 0 and 52000). That file sets the span
  the proof ran.
- docs/model.md no longer says "which `hold_back` already sends as new",
  and "A folder at a new mount's place" (2026-11-29) says what the
  ruling of 2026-12-04 narrows.
- Note 6: fixed, with `review6_note_6_an_edit_under_a_decomposed_name_is_no_delete`.
- Note 8 (`held_files` holds by folder, by content): not changed. A
  narrowing to files whose synced row does not hold their content was
  built and taken out again: no regression failed without it, and no
  trace was found in which the wider set lets a wrong run pass. It keeps
  an allowance alive, it gives none; what it keeps too long is under
  "What is left" in docs/model.md as before (allowances by content).
- Finding 3's wrong run with the very bytes in the waiting item is
  reported as I9, not I7: the content is rightly on Hearth in the
  waiting item's file, so "gone" cannot be asked of it; two files hold a
  content of which one version is left, which is I9's count. With other
  bytes in the waiting item the same run is I7's.
- Note 10 (the bench machine named in older entries of this file and in
  older commit messages): the older entries below are left as written.

Regressions (tests/regressions.rs, at the end; no older scenario
changed, none removed), and the change each fails without. Shown by
reverting one change at a time in a scratch copy of the tree with a
build of its own (the test machine, debug; the first eighteen against
the round's tests, the last three against the whole file):

| Change reverted | Tests that then fail |
| --- | --- |
| Hearth's version restored, the file kept as the copy | `ruling_holds_point_3_corrected_hearths_version_is_restored_at_the_name` |
| the copy uploaded where the person may create | `..._point_3_corrected_the_copy_goes_up_where_the_person_may_create` |
| `read_only_edit` true only where no row may send (checker) | the same |
| the device-only copy stays listed in later rounds | four of point 3 |
| point 4 in the stand-in | `..._point_4_a_new_file_...`, its companion |
| point 4 in the checker | `..._point_4_companion_a_new_file_left_waiting_is_reported` |
| point 5 | `..._point_5_a_file_holding_the_folders_name_steps_aside` |
| `in_use` before the hold (stand-in) | `..._point_6_a_file_in_use_...`, its companion |
| `in_use` kept inside a folder listed once (stand-in) | the same two |
| `in_use` true inside a folder held whole (checker) | `..._point_6_a_file_in_use_behind_a_hold_is_listed_in_use` |
| the checker excuses a file in use | `..._point_6_companion_...` |
| held edits by entry | `ruling_holds_companion_a_second_file_with_the_same_bytes_hides_no_unsent_edit` |
| the content at the person's move kept (rows gone) | `review6_finding_2_...`, point 5 |
| `check_rights` | `rights_companion_a_write_carried_out_without_the_right_is_reported` |
| row A's copy local without the right to create | `row_a_conflict_copy_stays_local_...`, one of point 3 |
| a child's move before its folder's | `ruling_holds_an_edit_against_a_changed_entry_goes_up_as_a_conflict_copy` |
| shape A: a synced item keeps its id | `review6_finding_2_an_edit_in_a_folder_at_a_mounts_place_is_sent` |
| the shut-out mark follows a file's new id | the same |
| finding 3: the allowance by entry | `review6_finding_3_a_deleted_file_brought_back_is_reported_whatever_waits_on_hearth` |
| I8's row of a new entry judged at its place | `review6_finding_2_...`, one of point 3 |
| note 6 | `review6_note_6_...` |
| a create's rights read by its place | `a_create_in_a_read_only_share_that_came_back_stays_local`, seed 35107's two |
| the folder steps aside (seed 21452's ruling) | `seed_21452_ruling_...`, `seed_22805_...` |
| the history forgets move-time rows with the database | `seed_15829_...`, seed 7137's two |

What ran, where, at which commit (the code of 58d92bf; later commits
of this entry change documents only):

| What | Where | On | Result |
| --- | --- | --- | --- |
| `cargo test -p hearth-sync-model --release --locked --no-fail-fast --lib --test decision_table --test mutants --test regressions --test rulings --test replay` | a test machine (arm64) | 58d92bf | lib 110, decision_table 92, mutants 56, regressions 544, replay 1, rulings 34: all passed |
| the same | a test machine (x86) | 067ad89 (one commit earlier) | the same counts, all passed |
| the same, the first run of the round | a test machine (x86) | ee247ee | regressions 536 passed, 6 failed: seeds 15829, 7137 (two) by the history's rows after a lost database; seeds 22805, 35107 (two) by the two faults of the merge the refusing Hearth found. All fixed after it |
| the regression file, debug | the test machine | the tree of 58d92bf | 544 passed |
| clippy, the model crate, all targets, warnings as errors; `cargo fmt --all --check` | the test machine | the tree of 58d92bf | clean |
| 29 scenarios written by hand for the round (replay, every step printed) | the test machine | the tree of 58d92bf | 0 violations each |
| the reverts of the table above | the test machine, a scratch copy with a build of its own | the trees of a4e67a1 to 067ad89, as each change came | each fails as listed |
| the whole proof: seeds 0 to 53999 in spans of 2,000 with the coverage gate, and the three determinism pairs (500 seeds at 0, 17000 and 52000, twice each), the command and variables of `.github/workflows/model-proof.yml` | the test machine (four runs at a time, from a checkout frozen at 58d92bf) | 58d92bf | started; not finished when this was written. Results go into the next entry |

Not run: clippy over the whole workspace (only the model crate
changed). A span of the proof started on a test machine (x86) at
ee247ee and at 067ad89 was stopped unfinished when the jobs moved.

Not built, and what I believe may be wrong (docs/model.md, "What is
left", has the list):

- The conflict copy of point 3 is the person's file where the hold has
  it. The plan says "beside it"; moving the file there would undo the
  move the hold keeps. A runner that does the plan's words literally is
  reported by I10. For the lead.
- Row A's copy without the right to create is listed `read_only_create`
  by this author's reading of "local create in a read-only folder"; no
  row names that copy.
- Point 5, and the ruling on seed 21452, where the last synced path of a
  held edit lies in a share whose rights do not let Hearth's file be
  moved aside: the stand-in sends nothing and the checker reports it.
- An empty new folder in a folder Hearth moved into a waiting mount
  waits (point 4 speaks of files).
- The generator never gives a mount the right to update without the
  right to create, nor delete without create: those rows have written
  regressions only.
- The folder that steps aside in seed 21452's ruling gets a conflict
  name with the time 1970-01-01, a folder having none (as the row
  "folder and folder" already did).

## 2026-12-04 (evening): the lead's ruling on seed 28211, holds keep no unsent content (sync-model, branch model-fix, not merged; the whole proof not run on this head)

The lead ruled on seed 28211 and on the two questions the entry below
left open: "Holds keep names and moves, never unsent content, without
exception", in three points (docs/model.md has the text and how the
model reads it; docs/model-needs.md what a runner must do and record).

Built:

- The checker has a rule of its own for it, `check::check_held_edits`
  (I10), at every settled point: a file behind a hold of a mount whose
  item has a synced row with another content is on Hearth with that
  content, or listed `read_only_edit` itself, or kept back for a reason
  of its own. `read_only_edit` is true of such a file exactly where the
  row that would carry the edit lacks its right, and is the one listing
  that stands inside a person's folder at a mount's place. Before, I1,
  I7 and I8 were said to enforce the principle between them, and two
  runs passed with the edit on the device only: seed 28211's (a pointer
  into the mount excused it) and an edit whose folder Hearth had
  deleted.
- The stand-in's `send_held_edits` is the one path for every held edit,
  no longer for files inside the held folder only (d596c61's narrowing,
  the "keeps waiting" path, is gone). An entry inside a waiting mount
  is never written: the edit goes up as new at its last synced path,
  with the folders of that path made new where Hearth no longer has
  them (points 1 and 2). A row the rights refuse sends nothing and
  lists the file (point 3).
- Three faults of the earlier fix (bc38c28), found by the regressions
  asked for its two untested paths and by probes: the edit of a file in
  a moved mount's own folder was written into the waiting mount (I3);
  the conflict-copy path left the synced row on Hearth's content with
  the file on the edit, so the next round sent the edit over Hearth's
  change (I1, I3, I9); and the rights were read from a context without
  mounts, so that every right was given and an edit was written into a
  read-only share. No checker reports a write a mount's rights refuse
  (a real Hearth answers 403): under "What is left".
- A mutant, `HoldsUnsentEdits` (the reading before the ruling), with its
  test in tests/mutants.rs.

Regressions (tests/regressions.rs, at the end; no older scenario
changed, none removed; `SEED_28211` also stays in seed 21272's family):

| Regression | Companion |
| --- | --- |
| `seed_28211_an_edit_below_a_folder_moved_into_a_waiting_mount_goes_up_as_new` | `seed_28211_companion_the_edit_kept_on_the_device_or_lost_is_reported` |
| `ruling_holds_point_1_what_is_unchanged_below_the_moved_folder_waits_as_before` | the same scenario's shape is 28211's |
| `ruling_holds_point_1_an_edit_in_a_moved_mounts_own_folder_goes_up_as_new_in_home` | `ruling_holds_point_1_companion_the_edit_in_a_moved_mounts_folder_kept_or_lost_is_reported` |
| `ruling_holds_point_1_an_edit_moved_into_the_persons_folder_goes_up_as_new_in_home` | `ruling_holds_point_1_companion_the_edit_in_the_persons_folder_kept_or_lost_is_reported` |
| `ruling_holds_point_2_an_edit_whose_folder_is_gone_from_hearth_goes_up_in_folders_made_new` | `ruling_holds_point_2_companion_the_edit_kept_on_the_device_or_lost_is_reported` |
| `ruling_holds_point_3_an_edit_the_rights_refuse_is_listed_on_the_file`, `..._the_file_is_listed_itself_inside_the_persons_folder`, `..._a_copy_or_a_new_file_without_the_right_to_create_is_listed` | `ruling_holds_point_3_companion_an_unlisted_wait_or_an_untrue_listing_is_reported` (and each of the three runs its own scenario with the mutant) |
| `ruling_holds_an_edit_against_a_changed_entry_goes_up_as_a_conflict_copy` (the conflict-copy path) | `ruling_holds_companion_a_conflict_copy_not_made_or_its_file_gone_is_reported` (also I8's widened row rule: the copy's row with the held file gone is reported) |
| `ruling_holds_an_edit_of_a_deleted_entry_goes_up_as_new_at_its_last_synced_path` (the new-upload path) | `ruling_holds_companion_a_new_upload_not_made_or_lost_is_reported` |

Each fails without its change. Shown by reverting one change at a time
in a scratch copy of the tree and running these tests there (on the
test machine, one focused run each, debug build):

| Change reverted | Tests that then fail |
| --- | --- |
| held edits outside the held folder are sent (d596c61's narrowing put back) | `seed_28211_an_edit_...`, `point_1_what_is_unchanged_...` |
| an entry inside a waiting mount is not written | the three of point 1 and `seed_28211_an_edit_...` |
| the conflict-copy path (bc38c28's put back) | `..._goes_up_as_a_conflict_copy` and its companion |
| the new-upload path (bc38c28's put back) | `..._goes_up_as_new_at_its_last_synced_path`, point 2, the three of point 1 beside 28211, point 3's create rows |
| the mounts' rights read as they are now | the three of point 3 |
| the disk's folder taken over as the new one in home | the three of point 1 |
| the file that became the copy is no newcomer | the two of the conflict copy |
| `read_only_edit` kept inside a folder listed once (stand-in) | `point_3_the_file_is_listed_itself_...` |
| `check_held_edits` | every companion, the mutant's test, two of point 3 |
| `read_only_edit` true of a held edit the rights refuse (checker) | the three of point 3 |
| `read_only_edit` true inside a folder held whole (checker) | `point_3_the_file_is_listed_itself_...` |
| I8's row of the entry a held edit went up as | the two of the conflict copy |

What ran, where, at which commit:

| What | Where | On | Result |
| --- | --- | --- | --- |
| clippy, the model crate, all targets, warnings as errors (`cargo clippy -p hearth-sync-model --all-targets --locked -- -D warnings`) | the test machine, capped | 873ec56 | clean |
| `cargo fmt --all --check` | the test machine | 873ec56 | clean |
| the 17 new regressions with seeds 14152, 21272 and 46119's (23 tests), debug | the test machine, one focused run | the tree of 873ec56 | 23 passed |
| the mutant's test `i10_keeps_an_unsent_edit_waiting_behind_a_mount` | the test machine, focused; and in the suite run below | the tree of 873ec56 less the checker (fails, as it must); the earlier tree (passes) | as said |
| 26 scenarios written by hand for the ruling (replay, every step printed) | the test machine, one focused run | the tree of 873ec56 | 0 violations each |
| the reverts of the table above, one focused run each | the test machine, a scratch copy | the tree of 873ec56 | each fails as listed |
| lib, decision_table, mutants, regressions, rulings, release | the bench machine | an uncommitted tree between e33e0e5 and 53cd6dc, one refactor before this head (it still parted a file from its entry before the merge, a second path that 53cd6dc removed as redundant) | lib 110, decision_table 92, mutants 56, regressions 528, rulings 34: all passed |

Not run on this head by me: the whole suites (lib, decision_table,
mutants, regressions, rulings, the saved-seed replays) in release. The
bench machine was closed to heavy jobs before my run on 873ec56 got its
turn; the lead runs them on the public mirror from the crates tree of
873ec56 (its ci and model-proof runs), and their results are the lead's
to record. Clippy over the whole workspace was not run (only the model
crate changed). No property seed was run on this head, and the whole
proof (seeds 0 to 53999) was not started.

Not proven, and what I believe may be wrong:

- How the ruling's rule behaves over random seeds is unknown until the
  proof runs: `check_held_edits` is new and strict, and the stand-in's
  `send_held_edits` has several branches no seed has yet walked.
- Point 3 against the plan: 3.5's row for an edit of a read-only file
  restores Hearth's version at the name and keeps the edit as a
  conflict copy, listed. The ruling has the file "untouched where it
  is", listed itself. I built the ruling's words (the file in place,
  `read_only_edit`) for a file behind a hold, and left 3.5's row as it
  is elsewhere. If the ruling meant 3.5's row carried out behind the
  hold, the listing would be on the copy instead: for the lead.
- "Exactly two cases" is built for holds of a mount only. A departed
  share's folder (R6: "nothing in it is uploaded anywhere") and the
  plan's other refusals (denied, in use, a refused name, no trash) keep
  an edit on the device as before, each with its own listing.
- "At the file's last synced path": where a file of Hearth's now holds
  the name of a folder of that path, the stand-in sends nothing and the
  checker reports the run. No rule says where the edit goes then.
- A new file (no Hearth entry) made in a folder Hearth moved into a
  waiting mount is not under the ruling's words and still waits.
- A file in use behind a hold waits unlisted, as before.
- No checker judges a write against its mount's rights (docs/model.md,
  "What is left").

Left as it was: scratch probes and the kept folder on the bench machine
are removed; `CONTRACT` is not moved.

## 2026-12-04 (later): the fifth review's findings (sync-model, branch model-fix, not merged; the whole proof on this head to follow)

The fifth review (docs/reviews/2026-12-04-model-delta.md on
review-model5, f854075) judged feaf097..0489620: 1 blocking, 3 must
fix, 5 notes.

| Finding | Fix |
| --- | --- |
| 1, blocking: a correct run of the ruling on a removed mount's folder reported I7 | `check_versions`: content below an item listed `mount_root_missing` may stay on Hearth as below one listed `name_clash` or `device_refused:` (the ruling's "its content stays on Hearth in the share"). Regression `ruling_removed_mount_an_edit_of_a_file_moved_into_it_goes_up_as_new` (the review's probe 5) and its companion (the edit left unsent, unlisted or listed either way, and the edit lost everywhere: reported) |
| 2: seed 14152's acceptance against the principle of 46119 | the lead's ruling of 2026-12-04, "Holds keep names and moves, never unsent content (14152, 46119)", in docs/model.md and docs/model-needs.md. Checker: `local_folders_held` holds content only for `e2ee_required` (contract (p)); a folder at a mount's place holds a delete only; the probe B waiting end none. Stand-in: `send_held_edits` sends the held edit to its entry, as a conflict copy, or as new at its last synced place. Regression `seed_14152_a_held_move_sends_its_edit_to_the_entry` and its companion (`c8` kept on the device only: reported) |
| 3: seed 13874's narrowing had no companion | `seed_13874_companion_the_copy_brought_into_sync_is_live` (the review's probe 6) |
| 4: the proof's mirror commits | recorded in the entry below, with the check that the trees differ from d1222ef and e8850fa in comments only |

The notes:

- 5 (two "same file" tests by content, `a_move_unseen` and `moved_in`):
  kept as they are for now. Both can only under-count versions where a
  second file holds the very bytes, never hide content that ends
  nowhere, as the review found. Following by entry where the trace
  names one (R50) is the better rule; it is under "What is left" in
  docs/model.md.
- 6 (MR2's addition judged only where the pause is owed its due): the
  reason is now written beside the ruling in docs/model.md. An outside
  event between the pause and its confirmation can empty a window the
  pause rightly named, so judging it always would report a correct
  engine.
- 7 (46119 enforced through I1, I8 and I10): the sentence is in
  docs/model.md under the new ruling, which covers 46119 as well.
- 8 (64-bit digests): accepted as they are. They are enough to catch
  nondeterminism. The whole-trace comparison the review prepared
  (`review5_whole_traces_to_files`) remains open.
- 9: recorded. Probes 5 and 6 are now regressions here. Probes 1 to 4
  stay in the review's file.

Open from the review: the revert spot-checks of the regressions, and
the review's own determinism runs on the bench machine, were not run by the
review and are not run here either.

## 2026-12-04: the whole proof clean on d1222ef, sharded (sync-model, branch model-fix, not merged; ready for the delta review)

Continued from 9fc6d37, against the same plan and contract (Hearth
904d7d83, through (s)); `CONTRACT` is not moved here. The proof now runs
sharded: `.github/workflows/model-proof.yml` (34517f6) gives each span of
2000 seeds its own runner on the public mirror, and the three
determinism pairs run apart, compared byte for byte by a last job.

| Seed | Fault | Fix |
| --- | --- | --- |
| 7352 (proof on a3cfe0b) | checker (`outcome::check_versions`) | a file a rename took out of sync is retired once; a later edit or delete of it out there retires nothing more |
| 8451, companion (after 7352's fix) | checker (`LostDisk::update`) | a lost database's file that gives a content life again is allowed on Hearth once, not twice |
| 13874 (proof on ac6f675) | checker (`outcome::check_versions`) | what a rename took out of sync stays retired once across settled points, until it is renamed back into sync |
| 16189 and its family (proof on a3cfe0b) | stand-in (`mass_change`) | a pause during an approval names again only the windows still asked, none its plan left empty |
| 17279 (proof on 333f51e) | checker (`LostDisk::update`) | a lost disk's files outside sync give no content life again |
| 17864 (proof on a3cfe0b) | checker (`outcome::check_versions`) | another person's delete stands through a rename back into sync |
| 26185, 49519 (proof on 869f05e) | checker (`outcome::check_versions`) | a rename out of sync ends the record of what the person made there; renamed back in, the file is a new version (42299's fix had kept the record) |
| 40177, generated whole (proof on 276d118) | checker (mount let go) | a synced file moved into a folder let go at a mount's place is one file, not two |
| 42299 (proof on 333f51e) | checker (`outcome::check_versions`) | what the person made follows their renames |

Each has its regression `seed_<n>_*` and, where a rule narrowed, a
companion. The readings are in docs/model.md ("Readings of the model's
own, from the sharded proof on a3cfe0b"), what a runner must follow in
docs/model-needs.md. There is no trace format change. The commits are
34517f6 to d1222ef, then e8850fa (`crates/model/.gitattributes`: the
Unicode data files stay LF on a Windows checkout, which fixes
`name::tests::unicode_version_is_the_named_one` there; Linux results do
not change).

The proof, GitHub run 47311002077 on d1222ef's crates (proof-run
00ec26a): 27 spans, seeds 0 to 53999, every cell required, all clean,
and the determinism pairs at 0, 17000 and 52000 byte for byte the same
(500 lines each):

How the mirror's commit was matched to d1222ef (the fifth review's
finding 4). The public mirror's filter rewrites the owner's first name
in comments as "Maintainer", so its commits are not Forgejo's. Mirror
commit 00ec26a153cd3d2dda8fe02cc75da9bccbf56169 has `crates/model` tree
125141a against d1222ef's 14d6438; its `cli`, `core`, `desktop`, `ffi`,
`fs`, `remote`, `sim` and `store` trees are identical to d1222ef's, and
it has main's `crates/chunk` besides, which the model does not use.
Compared blob by blob (`gh api
repos/ifedan-ed/hearth-sync/git/trees/<sha>?recursive=1` against `git
ls-tree -r d1222ef:crates/model`), six files differ: src/check/guard.rs,
src/check/tests.rs, src/scenario.rs, src/trace.rs, tests/mutants.rs and
tests/regressions.rs, each in comment lines only (the rewritten name;
`diff` of the fetched file against `git show d1222ef:<path>`). The CI
run 47331518838 ran on mirror commit
01981ede95199351845c5581adcf1e1943da88c3, `crates/model` tree f30da35
against e8850fa's 6ebcc12: the same six files, the same way, and the
other crates' trees identical. Cargo.toml, Cargo.lock and
rust-toolchain.toml are the same on both sides.

| First seed | sha256 of the digests |
| --- | --- |
| 0 | 5f1dbbfd90b560a32d0e4fc133f2510f98e9bcf714da40355e9b027e6e7e2ac4 |
| 17000 | d0417debda59dbd1e6e40a3ad40642f9cd3b1fa539bfed214d5b2e32172d4e39 |
| 52000 | e3c32c36609b4d6b66e617cad6ddc2604b364b8cfbc8aa1629dcab0542b1d591 |

They are the digests of a3cfe0b, on the bench machine and on GitHub alike: the
fixes are in the checkers and the stand-in's judging, not in what the
scenarios generate. CI on e8850fa (run 47331518838): fmt, clippy and the
tests pass on Linux, macOS and Windows.

Open: restores from the trash are not judged; the items under "What is
left" in docs/model.md stand; the chunk crate's Windows checkout is fixed
at merge time.

## 2026-12-03: seeds 46119, 46152, 46812, 47204, 47329, 48046, 50642, 51322, 52513 and 47921, clippy and fmt on 9fc6d37 (sync-model, branch model-fix, not merged; the whole proof on this head to follow)

Continued from 9fc6d37, against the same plan and contract (Hearth
904d7d83, through (s)); `CONTRACT` is not moved here. Clippy (-D
warnings) was clean on 9fc6d37; fmt found the regressions of 40177 and
42228 unformatted, fixed here.

| Seed | Fault | Fix |
| --- | --- | --- |
| 46119 (span 46000) | stand-in (`mounts_waiting_for_a_name`) | the lead's ruling on this seed: a mount waiting on Hearth as `name_clash` is not synced on that device; an unsent edit of a file Hearth moved into it goes up as new in home at its place on the device |
| 46152 (span 46000) | checker (`EntryPlaces::restart`) | an item moved into a folder held whole keeps its places in that folder across a settled point while it waits, so the person's delete of it there is theirs |
| 46812 (span 46000) | stand-in (`hold_back`) | what Hearth adds below a synced item waiting in a departed share's folder stays on Hearth, not written into the folder |
| 47204 (span 46000) | checker (`Guard::judge`) | a count is judged only at a step that adds to it, never again at a later run against its smaller synced tree |
| 47329 (span 46000) | checker (`moved_back`) | an item taken back out of a local folder may go to Hearth's present place of its entry (R18, row C) |
| 47921 (span 46000) | none | passes with 42228's fix, confirmed by replay |
| 48046 (span 48000) | stand-in (`hearth_keeps_nothing`) | a replace on a mount without versions trashes the old content, even after a backend edit made while the file was on a mount with versions |
| 50642 (span 50000) | checker (`outcome::check_versions`) | a device rename into a name outside sync retires what it takes out, as the delete for sync it is (R21 part 2); renamed back out unseen it is live again |
| 52513 (span 52000) | checker (`History::known_folders`) | a mount that leaves takes no folder with it, so deleting the departed folder after the mount came back elsewhere is no `mount_root_missing` |
| 51322 (span 50000) | checker (`outcome::check_versions`) | each device's file moved out of a departed share's folder is one more version, once per file |

Each has its regression `seed_<n>_*` and, where a rule narrowed, a
companion. The ruling is in docs/model.md ("A mount waiting for a name,
and what Hearth moves into it"), the readings under "Readings of the
model's own, from the open seeds of the proof on 054f9a9". What the
simulator must follow is in docs/model-needs.md. There is no trace
format change.

Replays: cargo through the test machine's lane passes MODEL_REPLAY as
`--config 'env.MODEL_REPLAY="../../.scratch/..."' --config
'env.MODEL_REPLAY_TRACE="1"'` (the lane passes no MODEL_REPLAY itself).

## 2026-12-03: seeds 23582, 27120, 40177 and 42228, the lead's addition to MR2 (sync-model, branch model-fix, not merged, in progress: six seeds of span 46000 open, no proof run on this head yet)

Continued from 6bc709f (model code as at 054f9a9). Built against the same
plan and contract (Hearth 904d7d83, through (s)); `CONTRACT` is not moved
here.

| Seed | Fault | Fix |
| --- | --- | --- |
| 23582 (proof on 054f9a9, span 22000) | stand-in (`keep_places_of_holders`) | a row of an item made to keep its name after the merge is synced at its own Hearth place where the name it keeps here is another entry's once the round is done (seed 39393's rule, now also after `hold_back`); 39393's and 36407's fixes stand |
| 27120 (proof on 054f9a9, span 26000) | checker (`check_i8`) | a synced folder Hearth deleted, held on the device for an item in it that points into a mount waiting for the person's folder (another hand's move into it), waits with it, covered by the mount's one listing (the lead's principle on seed 29999; `Listings::holds_a_move_into_a_held_item`) |
| 40177 (proof on 054f9a9, span 40000) | stand-in (`take_mount_places`) | a folder the person makes again at a taken mount place, after deleting the shut-out one unseen, is shut out and listed `mount_place_taken` in its turn (the standing listing no longer passes it over) |
| 42228 (proof on 054f9a9, span 42000) | checker (`outcome`) | a file the person made in their folder at a mount's place is one version when the place lets the folder go (seed 30987's rule, for the folder let go) |
| MR2's addition (the lead) | checker (`check/guard.rs`) | a pause whose crossings name a (side, mount) where the model's own count (before the confirmation, with the plan it let through) holds nothing is reported, where the pause is owed its due |

Seed 23582's cause: the merge (correctly, on its own inputs) moved Lap's
`n1` (entry 1) to `n3` and undid the other two moves; the stand-in's
`hold_back` then held back both items at the refused `n3`, putting entry
1 back at `n1` on Hearth, and `keep_places_of_holders` made entry 8 keep
its device name `n1` and wrote its synced row there. Two rows met at
`n1`, and the one-row-per-path rule of seed 36407 dropped entry 8's, so
after Desk's delete of `n1` the file went up again as new. Regressions
`seed_23582_a_row_kept_under_a_name_hearth_gives_another_is_at_hearths_place`
and its companion (under a name free on Hearth the row stays under the
device's name); `seed_27120_*` with its companion (the waiting item out
of the folder: the folder is reported); `seed_40177_*` with its companion
(the place left empty lists nothing but the mount's missing folder);
`seed_42228_*` with its companion (the file lost without a delete is
reported); unit test
`check::tests::mr2_a_pause_that_names_an_empty_window_is_reported`.

For the simulator (docs/model-needs.md): a pause's `pause_crossings`
must name only (side, mount) windows whose files it counted; one the
model's own count shows empty is a `MassChange` finding at the
confirmation. No trace format change.

The previous driver (`.scratch/runs24`, on 054f9a9, kept job proof15a)
goes on with spans 48000 to 52000 and the determinism pairs. On 054f9a9
spans 24000, 28000 to 38000 and 44000 were clean; 26000 found 27120,
40000 found 40177, 42000 found 42228 (all fixed above), and 46000 found
seven seeds, six of them open (47921 has 42228's shape and should pass
with its fix; to be confirmed by replay):

| Seed | Finding (read from the shrunk scenario and the checker's message; not yet traced) |
| --- | --- |
| 46119 | I1/I2: after a confirmed mass-change pause, Lap's unsent edit of `d19/n53` (`c142`), which the web moved into `Club` (arrived while Lap's own `club` holds the place on APFS, read-only perms), is removed with no copy kept |
| 46152 | I1: under the policy (`e2ee-required on`) Lap moved `d1/d8` into its own refused `d6`, then deleted `d6/d8`: a delete of Hearth's `d1/d8` was sent that the person did not make (the ruling on seed 29999: the move waits with `d6`) |
| 46812 | I10 and I3: Desk moved `d2` into its own `Team (2)/d6` while offline, the share left (R6); the departed folder was changed by a later round, and a row took up `c10` its disk never held |
| 47204 | 3.11: three folders of 60 web files; Desk deleted `d10` and the policy came on: 51 to 60 files removed on Hearth and on Phone-1 without a pause |
| 47329 | I10: on the read-only `Team`, Lap moved `d1` into its own `Team/d10` (listed `read_only_create`) while the web renamed `d1` to `d14`; the listed `Team/d10/d13` left the disk |
| 47921 | I1: as 42228 (a file made in a folder at a mount's place, the share left, the folder deleted) |

Shrunk texts in `.scratch/runs24/seeds/s<seed>.txt` (47204's was
interleaved with the harness's output in the log and was repaired by
hand); replay each with `MODEL_REPLAY=../../.scratch/runs24/seeds/s<seed>.txt
MODEL_REPLAY_TRACE=1` on the bench machine (`cargo test -p hearth-sync-model --release --locked --test replay --
--nocapture` there). Each to be fixed at the root with its regression; then
the whole proof on the final head: `.scratch/runs25/proof.sh <head>`
(it waits for the previous driver to end, drops proof15a, removes the
worktree model-fix-proof15, then runs seeds 0 to 53999 one span at a
time in the one kept job proof16a and the determinism pairs; results in
`.scratch/runs25/done.txt`). It is not running now: a proof on this
head would only find the open seeds again. The bench machine's queue was the
bottleneck this round (jobs of this author waited up to three hours for
a slot).

## 2026-12-02 (evening): the eleven open seeds, MR1 by item, R52 with no exception, the lead's rulings on moves into held folders (sync-model, branch model-fix, not merged, in progress: the whole proof running)

Continued from 98177ec. Built against the same plan and contract (Hearth
904d7d83, through (s)); `CONTRACT` is not moved here. Each fix at the
root with its regression in tests/regressions.rs, a companion where a
rule narrowed; docs/model.md has the rulings ("R52 with no exception but
E61", "A move into a folder held out of sync", MR1 corrected) and the
readings; docs/model-needs.md says what a runner must do.

| Seed | Fault | Fix |
| --- | --- | --- |
| 19132 | stand-in | a departed folder is never another mount's by its place (`share_left_on`) |
| 21008 | checker (`outcome`) | one device's lost database clears nothing of which entries were retired |
| 29999 | both, by the lead's ruling | a parent delete held by a move into a held folder waits with it, listed nothing (`held_for_a_move_out`, `held_back`; stand-in: no `holds_listed` for what a held-whole folder covers) |
| 30987 | checker (`outcome`) | a file the person made in their folder at a mount's place is one version when moved out |
| 36407 | stand-in | a row kept for a listing gives way to the entry Hearth has at its path (`commit`) |
| 37817 | merge | a device's delete never reaches into what waits on Hearth (`keep_what_waits_on_hearth`), and the outcome lets it stay |
| 38177 | checker | a listing holds its item only while the run keeps it for the same reason |
| 38792 | stand-in | a kept `no_trash` item takes no listing at the place it does not go to |
| 39393 | merge | a row kept under another name is synced at Hearth's place where that name is another entry's (`settled_base`) |
| 44307 | checker | a move into a probe B mount folder waits with it (`folders_waiting_with_a_mount`) |
| 5539 | both, by the lead's ruling | `mount_place_taken` read as R-E2EE-MOVE: held whole, no pointers (`folders_held_whole`, `keeps_folder_local`, stand-in `listed_once`, `hold_back`); seed 4299's companion turned (a pointer there is untrue) |
| MR1 | both, the lead's correction | the guard counts by item (`Items`, `ItemNo`): moved-then-removed and replaced-twice (the simulator's quick seed 20619) are one |
| R52 | both, the lead's ruling | equal content elsewhere on Hearth answers only for E61's case (`Removal::on_hearth`, stand-in `hearth_keeps_nothing`) |
| 3498, 1846, 3989, 679 (proof on 308eabe) | stand-in | "the same device under another name" only for what the disk holds throughout (`pull_to_device`, `keep_without_trash`) |
| 2482 (proof on 308eabe) | checker (`outcome`) | a file made under an ignored name and renamed out is one version |
| 899, 1375 (proof on 308eabe) | checker | a person's own unsent file in a removed mount folder leaves with the delete; the start taken in before the first step (`History::note`) |
| 395, 3350 (proof on 308eabe) | stand-in | a newcomer at a probe B waiting end waits, `name_clash` |
| MR-retype-spelling (the simulator) | model (`apply_act`) | a retype takes the act's spelling |
| MR2 (the simulator's quick seed 20619) | both, the lead's ruling | the trace carries the pause's crossings (`DeviceView::pause_crossings`); a confirmation restarts exactly those counts; the stand-in fills them; due-ness stays the model's own count's |
| R1's window (the lead's ruling) | none (already so) | an idle confirm is a no-op: unit test |
| 7119 (proof on 4901640) | stand-in, by the lead's ruling | the web refuses a delete or retype of a mount's top |
| 7525 | both | a removed mount folder leaves no departed folder |
| 4127, 5061 | stand-in | a file moved into a removed mount leaves the device |
| 4783 | checker (`outcome`) | a rename through an ignored name unseen is a move |
| 5539 (shrunk again) | stand-in | no `name_clash` in a moved-in folder's old place |
| 6630 | stand-in and generator | a pause during an approval names its counts too; more confirmation rounds (MR2) |
| 9157, 9276, 14315 (proof on 2380c20) | stand-in | a removed mount has left sync for that device (R21 part 2 by analogy): the merge sees it under an ignored name |
| 14152 | checker (`outcome`) | a probe B waiting mount folder holds what is moved into it |

Proofs this round: on 308eabe, ee6c7cc, 4901640 and 2380c20 each
stopped once it had found seeds (all fixed and in this table). The whole
proof on 054f9a9 (code as at 4aa4a97: the commits since are docs only)
runs on the bench machine, one span at a time in the kept target proof15a
(the test machine's lane only when the bench machine refuses), driven by `.scratch/runs24/resume.sh` and
`spans4.sh` in this worktree, with the proof worktree
../hearth-sync-wt/model-fix-proof15 and results in
`.scratch/runs24/done.txt`. Finished clean (exit 0, 40 of 40 cells):
spans 0 to 20000. Span 22000 failed with one seed, 23582 (I9: `c3` twice
on Hearth), shrunk in `.scratch/runs24/seeds/s23582.txt`, open: on Lap
(APFS), offline, the person rotated `n1` (`c2`), `f6.txt` (`c3`, which
the web renamed `F6.TXT`) and `n3` (`c4`, refused `scan_unavailable`)
through `n5`; Desk then deleted `n1`; Lap uploaded its `n1` (`c3`, entry
8's file, listed waiting at `F6.TXT`) as a new file instead of sending
the waiting move of entry 8, because its synced row for entry 8 was gone
after the round at step 38. Suspect: seed 39393's change to
`reconcile::settled_base` (a row kept under another name is synced at
Hearth's place where that name is another entry's) or the stand-in's
one-row-per-path rule in `commit` (seed 36407); the seed passed on
e31cc8b. The driver goes on with spans 24000 to 52000 and the
determinism pairs, to find any other seed before the fix; after the fix
the whole proof runs again. On an all-clean result: the "ready for the delta review" entry,
then the kept target proof15a dropped, the proof worktree removed,
and the lane's volume hearth-sync-target-model-proof15a removed if it
was made; the earlier volumes hearth-sync-target-model-proof15a/-b on
the test machine are to be removed too.

Open: the lead's addition to MR2 (a pause that names a (side, mount)
whose count the model shows empty is reported), for the round after this
proof. After the proof: the "ready for the delta review" entry only on
an all-clean result, then remove the proof worktree and its two volumes.

## 2026-12-02 (later): the proof's older seeds, the lead's rulings on a mount's folder, MR1 and seed 10749 (sync-model, branch model-fix, not merged, in progress: 11 seeds open, no proof run yet)

Continued from 7c9d85e. Built against the same plan; the contract
through (s) (Hearth 904d7d83), noted in docs/model.md; `CONTRACT` is not
moved here. Each fix at the root, with its regression in
tests/regressions.rs and a companion where a rule narrowed; docs/model.md
has the rulings ("A mount's folder removed or moved on the device",
"The refusal that decided", "MR1") and the readings ("Readings of the
model's own, from the proof on e31cc8b").

| Seeds | Fault | Fix |
| --- | --- | --- |
| 10299, 17438, 37640, 9865 | stand-in | probe B: what is in the mount's own folder, kept where the device knew it while the mount waits, waits with the mount (`hold_back`: the waiting ends; a device-side ancestor held whole covers the merge's listings) |
| 27879, 43461, 35929 | both, by the lead's ruling | a mount's folder deleted or made a file is never sent; `mount_root_missing` on Hearth's root; what the person puts at the place is theirs (`mount_place_taken`); `check_mount_roots` (I3 for any delete or move of a mount's root, I10 for the listing); the stand-in's `roots_missing`; windows not exact (`outcome::mount_folder_replaced`); a held delete outlives a settled point in `check_mount_moves` |
| 22635 (existing regression) | both, by the lead's ruling | a mount's folder renamed or moved is never sent: a pair, `other_name` on the device's folder, `mount_root` on Hearth's root, content syncing through it (`reconcile::Listing::MountRoot`) |
| 38581 | checker | an upload into a moved mount's new place is judged only while the mount is still there (a restore put it back) |
| 38558 | stand-in | a folder refused `e2ee_required` at a returning share's place is judged as a folder at a mount's place |
| 41927, 38834 | checker | a rename out of a name outside sync is a creation (R21): one more version a person made (I9) |
| 10749 | stand-in, by the lead's ruling | the listing names the refusal that decided: the create's `e2ee_required` answer, ahead of a path refusal Hearth took up later |
| 33687 | stand-in | a mount's place compared exactly for Hearth's pointer (`keep_places_of_holders`) |
| 35107 | checker | a lost database forgets which folder a mount left behind (Q1) |
| 36603 | checker | a departed folder moved away before the share left outlives the share's return at its old place (Q3) |
| MR1 (the simulator's scenario) | both | the guard counts each file once, by its path (`Counted`, `MassCounts`); seed 1343's regression gains two edited files to keep its point |

Trace and format changes for the simulator (docs/model-needs.md): two
listing codes on Hearth's side, `mount_root_missing` (the mount whose
folder the person removed, at its root's place, wherever it moves) and
`mount_root` (a mount's root whose folder the person moved; the device's
folder lists `other_name:<Hearth's place>`). A runner never sends a
delete, move or change of kind of a mount's root, nor a move onto a
mount's place.

Open, each to be traced and fixed at the root with its regression
(shrunk texts in .scratch/runs19/seeds/s<seed>.txt, replay with
`MODEL_REPLAY=/src/<file>` and `MODEL_REPLAY_TRACE=1`, test `replay`):
19132 (R6: a mkdir sent into a departed `Team (2)`'s folder), 21008 (I9),
29999 (I10 `holds_listed` on Hearth after a move out and a delete under
the policy), 30987 (I1), 36407 and 37817 (I3), 38177 (I10 `in_use` with
an edit after rename), 38792 (I10 `other_name` to a reserved name
`COM1` on FAT), 39393, 44307, 5539 (I8).

Then the whole proof (`.scratch/runs19/spans.sh`, with a proof worktree
and volumes of its own, removed after), and the "ready for the delta
review" entry only on an all-clean result.

## 2026-12-02: the fourth review's findings and the lead's rulings of 2026-12-02 (sync-model, branch model-fix, not merged, in progress: the proof is not clean, 26 seeds open)

Continued from feaf097. Answers docs/reviews/2026-12-01-model.md on
origin/review-model4 (d5d3307). Built against the same plan and contract
as before (Hearth main; the contract through (q), cf74324b); `CONTRACT`
is not moved here. The lead's two rulings on note 12 are in
docs/model.md ("Probe C" and "NTFS and a file in use").

| Finding | Fix | Test |
| --- | --- | --- |
| 1 (blocks): a mount's folder known by the mount | `History::knows_folder` (by the folder: begun where the synced tree comes to hold the root, followed through moves on the disk, ended when the disk loses it, a lost database, a confirmed replaced root) and `History::folder_stands_for` (the folder a synced row was made for, for R42's holder); the device end of a pair whose Hearth end is the moved mount's root waiting is true (probe B); a window whose device holds another folder at a mount's place is not exact (`outcome::mount_folder_replaced`, probe C) | `review4_finding_1_probe_a_*`, `review4_finding_1_probe_b_*` (both ways), `review4_probe_c_*` and its companion |
| 2 (blocks), seed 53819 | the stand-in ends a departed folder's listing at its person's act on it or above (`let_go_of_departed_moved`); probe A's merge came from the same stale listing | `seed_53819_a_deleted_departed_folder_is_listed_no_more` (also moved away) |
| 2, seed 52979 | R16/R21 win: `History::departed_folder` stops at a name outside sync; the stand-in lists no such folder | `seed_52979_*` and its companion |
| 2, seed 53875 | the `no_trash` truth rule looks for the row at the device's own place as well as through the pair | `seed_53875_*` (companion: a content Hearth kept) |
| 3: (q)'s reset by acts inside | only an act at the folder or above (a copy's target only) resets | `review4_finding_3_*` (probes E, E2; the move away and back companion); kills K7 |
| 4: listed once | any listing inside a folder listed `e2ee_required` or `no_longer_shared` is untrue (`Listings::inside_folder_held_whole`); the stand-in lists only the folder (`listed_once`) | `review4_finding_4_*` (probes D, E3, and R6) |
| 5: the retry after a listing of home | tests only | `review4_finding_5_*` (lost database, restore, expired cursor; one accepted, two reported); kills K4, K5 |
| 6: R6's watch | starts from `History::departed_folder`'s places | `review4_finding_6_probe_j_*` |
| 7: the name refusal both ways | `e2ee_refused` false where Hearth refuses the name | `review4_finding_7_*` (probe F; the skip held where an engine sent the create); kills K13 |
| 8: K9, K11, K18 | tests | `review4_finding_8_k9_*`, `review4_finding_8_k11_*`, `review4_finding_8_k18_*` |
| 9 | the E35 paragraph moved back onto `waits_for_remove` | |
| 10 | the quotation in docs/model.md made to read as said; observation.md is the engine's file (its words `e2ee_required` and `mount_place_taken` still wanted there) | |
| 11 | test of the allowance's end | `seed_33273_companion_the_allowance_ends_once_the_folder_went_up` |
| 12 | the lead's rulings built: probe C (above) and NTFS in use (a refused folder move counts for its files in use; Hearth's end of the waiting pair is truly `in_use`) | `ruling_in_use_*` (both outcomes accepted; the file changed or lost reported) |
| 13 | `expect` with its reason in the fifth stream; check.rs not split (a move of 470 lines with no change of behaviour, left for its own commit) | |
| 14 | unchanged: the statement says exactly what is judged | |

The generator's fifth stream also makes probes A, B and C
(`mount_folder_made_again`, `move_a_mount` onto a person's folder).

Trace format for the simulator (docs/model-needs.md): a refused move of
a folder holding a file in use is `EngineAction::DiskRefused { path:
<the folder>, reason: "in_use" }`, counted for every file in use in it;
the device lists the folder `other_name:<Hearth's place>` and Hearth's
folder `in_use`.

Mutants: the review's K4, K5, K7 (now the reverse: the wider reset put
back), K9, K11, K13, K18 and six of this round's own (knowledge kept
after the folder left the disk; the synced-row identity dropped; the
listed-once rule dropped; the R6 watch at Hearth's place only; the name
refusal dropped from `e2ee_refused`; the `no_trash` row at the device's
place dropped) are each caught by the new tests.

Also folded in, from the lead on 2026-12-02 (docs/model.md has each in
the lead's words): contract (r) at 48b8c555 (nothing in the model relies
on the restored name; docs/model-needs.md says what a runner adding a
trash restore needs); the simulator's quick seeds 20055 (a lock below a
folder), 20137 (an R-E2EE-MOVE item Hearth deleted), 20377 and the Q1
wording (any item the mount lacks, an empty folder too, and names below
the place compared exactly: seed 7137's reading withdrawn, its seed kept
with the new outcome) and seed 7122 (R52 widened; the model already
judged by the content Hearth kept). Commits 74b7b45, 1b9ad08, e4969ea,
e31cc8b, 7326fa1, 6aadc38.

The proofs this round:

- On 74b7b45 (stopped for the rulings): spans 0 clean, 2000 failed 2599
  and 2634 (R6 by Hearth's place for a person's folder the mount was
  moved onto), fixed in e4969ea.
- On e31cc8b (`.scratch/runs19/spans.sh`, seeds 0 to 53999; stopped
  after span 44000): 0, 2000, 12000, 14000, 22000 and 24000 clean; 30
  failing seeds in the rest. Their shrunk texts were replayed on feaf097
  (the head the fourth review judged) and on this round's head: 27 of
  them fail on feaf097 as well, faults older than this round that the
  generator's new cases (probes A, B, C) and the new spans reach. Fixed:
  the three that were this round's own, 43047 and 28892 (6aadc38:
  Hearth's pointer into a folder listed once) and 29936 (6aadc38: a
  replaced root comes back with its departed folders), and one older,
  7452 (7326fa1: a folder deleted by itself and then with a folder above
  it, unseen between, holds R8 as a file does).

Open, each to be fixed at the root with its regression (shrink with
`MODEL_FIRST_SEED=<n> MODEL_SEEDS=1 MODEL_REPORT_EVERY=1` on 6aadc38):

- Probe B's shape (a mount moved onto a folder the person made
  offline: the mount's folder kept at its old place while the mount
  waits): 10299, 17438, 37640, 9865 (I10, `read_only_create` inside the
  kept folder untrue), 35929 (I10, Hearth's `mount_place_taken` after
  another device retyped the folder), 38558 (I10, with the encryption
  policy), 27879, 43461 (I1, `check_mount_moves`: the kept folder's
  delete read as a delete of the moved mount's entries), 38581 (I9, an
  upload into the moved mount).
- Probes A and C's shapes and R6: 33687 (I10, a case variant `team` of
  home beside the mount's folder made again, HFS+), 35107 (I10, a share
  that left and came back, a lost database, a delete behind Hearth's
  back), 19132 (I10, a create sent into a departed share's folder),
  36603 (I10, `.htaccess` listed `no_longer_shared`).
- Contract (p): 10749 (I10, a refused `virus` path on a folder refused
  `e2ee_required`).
- Others: 21008, 38834, 41927 (I9), 29999 (I10 `holds_listed`), 30987
  (I1), 36407, 37817 (I3), 38177 (I10 `in_use`), 38792 (I10
  `other_name` to a reserved name), 39393, 44307, 5539 (I8).

Then the whole proof again on one head (`.scratch/runs19/spans.sh`:
seeds 0 to 53999 in 27 spans with the coverage gate, determinism pairs
0, 17000 and 52000), and the "ready for the delta review" entry only on
an all-clean result. The proof worktree and its two volumes, and the
worktree and volume used to replay on feaf097, are removed.
## 2026-12-06: the R1 property's Ubuntu case, seed 23371, review 18's S1-S4 (branch core-fix)

- An answer drops the old mark of a file the question showed under its
  new node (R1: never more than the line between two answers).
- A rename out of a denied path is matched by identity through the
  folder's listing (seed 23371, E88).
- Review 18: the restart guard's comment, the mismatch keyed by the
  bytes received (scenes `rc24r_scenes`, `FakeFs::bitrot_mask`), the
  refused-delete comment, the accounting file.
- Next: the full closing set at this head.

## 2026-12-06: seed 23078 and the review-17 scenes (branch core-fix)

- An unhashed (R19) download's base is the bytes received, confirmed by
  the read of the temp file; an altered read is a mismatch, never the
  base. Such a download cut by a restart starts again from byte 0, as
  `start_recover` already did (review note 26; the lead's ruling (a)).
- The seventeenth review's F3 and F4 scenes and the guard survivors'
  scenes; the mutant accounting at 682a1c4 in
  .work/mutant-accounting-682a1c4.txt.
- Next: the full closing set at this head.

## 2026-12-06: a 404 across two mounts; a refused case-only rename (branch core-fix-refusals, from core-fix c11e9a4)

Built against the contract at Hearth abeeb383 (the `CONTRACT` pin).

- Seed 22899: one 404 naming entries of two mounts (a move from home
  into a team folder) is one answer. It is explained when the feed shows
  any named entry changed, and judged unexplained only once every named
  mount's feed was read to its end; before, the team folder's part was
  judged alone, the team folder resynced without its base, and a delete
  the person made there, not yet sent, was undone.
- Seed 22981: a case-only rename's recovery on a volume where both
  spellings are one name asks the folder for the exact spelling; a first
  rename refused `in_use` keeps the old row, is listed `in_use`, and is
  done when the use ends.
- Scenes: `tests::rereads_and_case_renames`. Seeds 23103 and 22949 went to
  branch core-fix-refusals2.

## 2026-12-06: E86 (the simulator's M7), a denied listing after the denial ended (branch core-fix-m7, from core-fix c11e9a4)

Built against the contract at Hearth abeeb383 (the `CONTRACT` pin).

- An upload's `denied` is a refused read (E22): the file is read again on
  the slow timer, and a read that succeeds ends the listing (the deny-end
  ruling, R46). Before, it was taken for a write's, and the slow look
  planned the item again without reading it: the listing stood for good
  over an unsent edit.
- A folder kept for a listed item (R44, `holds_listed`) that waits loses
  that listing, as a name clash does, so the item listed only against it
  (Hearth's file at its name) is decided again.
- Scenes `tests::e86_denial_ended` (both fail on c11e9a4). core 1032
  pass; properties at 20,000 cases (seed 5150) pass; rc20 at 150,000: 0
  failures; clippy and fmt clean.
- The simulator's scene now has no finding of the world or the model; its
  own `expect hearth "n1.md" file c6` fails: the device's edit makes its
  folder again at n1.md and Hearth's file steps aside as a conflict copy,
  as the model's trace of seed 20530 does too. Which is meant is the
  lead's to rule (the scene's line or the engine).
- Next: the engine author merges it into core-fix.

## 2026-12-06: R27, a base only for content read, after a restore (branch core-fix-restore, from core-fix c11e9a4)

- A drop of what the engine held of a mount from Hearth (a restore's new
  epoch among the causes) forgets the mount's file hashes and reads the
  files again; no base comes back for a file the disk refuses, one held
  open without sharing, or one behind a root that is away
  (docs/decisions.md, 2026-12-06; `tests::restore_unread`). Seeds 22935
  and 23051 pass in the simulator with the model.
- Seed 22967: the engine's read is a read (the simulator's `in-use`
  refuses writes only); with the model's author.
- Seed 20530, the model's: the engine read the edit (its upload had
  started) and never took a base up again; the base of n1.md/n2.txt
  (its download's content, marked `trashed` by Hearth's delete of the
  folder) moved with the kept folder when Hearth's new folder took its
  name (`Planner::merge`), and the edit then went up as a new entry. A
  kit scene with the started upload and the denial at each of 0 to 15
  steps keeps the rule on c11e9a4; it stops on the deny-end listing
  (M7, the engine author's), so it is not kept here.
- Seed 22968, the model's: an R21 delete of what the device held as
  synced, under Hearth's folder listed `name_clash` after a retype.

## 2026-12-06: refusals kept past their reason, seeds 23103 and 22949 (branch core-fix-refusals2, from core-fix c11e9a4)

Built against the contract at Hearth abeeb383 (the `CONTRACT` pin).

- 23103: a new file at the name of a synced file whose delete the share
  refused steps aside as a conflict copy and goes up; Hearth's file comes
  back at the name (docs/decisions.md, 2026-12-06).
- 22949: what is listed by node below a folder that moved (by the
  engine or the person) is planned again
  (`Engine::listings_after_folder_moves`, the former
  `move_path_listings`): a creation listed `read_only_create` in a
  read-only team folder goes up once Hearth moves its folder into home.
- Scenes `tests::refusals2` fail on c11e9a4 and pass here.
- The same 23103 shape found in one read (no read between the delete
  and the new file) ends as ruled on ext4, NTFS and APFS rules: Hearth's
  file at the name, one conflict copy up, nothing listed
  (`tests::refusals2::s23103_in_one_read_*`, a guard added with the
  fix; not run on c11e9a4).
- rc20 at 150,000: 0 failures; core 1032 passed; properties at 20,000
  (seed 23103) pass; clippy and fmt clean.

## 2026-12-06: seeds 23187 and 23157 (branch core-fix-restore2, from core-fix c11e9a4)

Built against the contract at Hearth abeeb383 (the `CONTRACT` pin).

- 23187 (the E84 class, after a restore): a creation planned for a file
  with no row is no longer sent once the feed has brought Hearth's file
  of the same name and content; the upload's step adopts it as one node
  with no transfer (3.5's creation row).
- 23157: a new file's download whose rename the disk refused for a name
  in use goes back to `Verified` with its bytes, as a refused exchange
  does; the in-use count is taken before R24 (c)'s guard. A known
  download's temp is resumed or removed, never moved into `recovered/`.
- The kit's disk refuses a rename onto a name held in use, as the
  simulator's does. Scenes: `tests::heard_creations_and_known_temps`
  (fail on c11e9a4, pass here); both seed files pass in the simulator.
- Not checked (no scene run): whether a folder's creation
  (`MkdirRemote`) heard on Hearth before it is sent has the same gap.

## 2026-12-06: R55 and R56, Hearth is the source of truth (branch core-fix)

Built against the contract at Hearth abeeb383 (contract (u), the
`CONTRACT` pin), the contract this code was built against.

- E85's `outside_versions` fix reverted; its schema 20 never shipped and
  is gone (the store is at 19).
- A replace or a removal Hearth made unlinks the synced content; the
  computer's trash keeps it only on an outside storage without versions
  (a replace) or without a trash (a removal). No hash check before a
  removal, stop-sync included (docs/decisions.md, 2026-12-06).
- I2's guards for content Hearth never had are unchanged.
- Next: E87 (a locked file deleted on the web), the deny-end listing (M7).

## 2026-12-06: the rc20 family's last I10 cases (branch core-fix-circles)

- An item only on the device below a departed share's folder takes its
  folder's mount first, so the share's return plans it again (nine cases,
  `known_share_back_cases`). rc20 at 150,000: 0 failures (was 9, all I10).

## 2026-12-05: the fourteenth review's F2, F3 and F6 (branch core-fix-circles, from core-fix 284ffdc)

- At a start, every node waiting behind a listing is planned again (F2).
- A wait behind a listing watches the folders to pass and to enter (F3).
- Tests for the ways' upkeep and the stall's reset (F6); the review's
  scenes as `tests::rc20_probes` and its search as `tests::props::rc20_circles`.
- Open: the review's F5 (a share leaving under a move into it) and F7
  (a folder's making sent again after 423) are the engine author's; the
  search keeps failing on them until they are fixed.

## 2026-12-05: L3 and names the volume cannot hold in the circle families (branch core-fix-circles, from core-fix e0fca72)

- L3 (the thirteenth review, blocking): a listing wakes the nodes that
  wait for any operation only when it is new, never a `Stuck` one, never
  the listed node itself (`Engine::commit`, `listed_in`). Pushed at
  0f52b2e.
- The thirteenth review's F2: a wait behind a listing is woken by its
  way, and shown inside the listing (`Observation::inside_listings`, a
  new public field: hosts and the simulator see it; nothing to do for
  them but read it); the review's search as `tests::props::rc19_circles`;
  its 11 older `Stuck` cases fixed; N3's comment.
- The circle families: Hearth renames to a name Windows cannot hold,
  and every search on a Windows volume too; one fault found and fixed
  (`Planner::held_where_it_is`). docs/decisions.md has both.

## 2026-12-05: the twelfth review's circles (branch core-fix-circles, from core-fix 6b0b52f, f867562 merged)

The twelfth review's F2, F4, F5 and N1, each failing first at 6b0b52f
(docs/decisions.md, "the twelfth review ... the walk's cost down a
chain"). Built against the contract at the `CONTRACT` pin (unchanged).

- `Planner::sent`: `local_move_is_sent` kept for the pass (F2; figures
  in docs/performance.md: k = 40 in 14 ms, was 2^k).
- `remote_child_survives`: a child whose move the device undoes stays
  in a folder the person removed (F4: all 71 cases).
- `Planner::listed_on_the_way` and the wake of waits for any operation
  by a new listing (`Engine::commit`): a wait behind a listed item is
  inside its listing (F5).
- `local_move_is_sent`: a move to a name Hearth refuses is not sent
  (scene J, found writing F5's scenes).
- Tests: `tests::props::rc18_circles` (the review's wide search: the 71
  cases and 2,000 sampled in every run, 150,000 by setting) and
  `tests::rc18_circle_scenes` (C, D with its timed form, H, I, J, J2).
  Logs in the helper's `.work` (core-fix-circles/.work), listed in the
  hand-back.

## 2026-12-05 (evening): the engine author's rounds after 4d69ff4 (n16, names2, R1's open cases, the tenth and eleventh reviews)

Built against the contract at the `CONTRACT` pin (unchanged). Logs in
the engine author's worktree `.work`, each with its exact command as its
first line.

- The ninth review's n16: the kit's store fails the reads of the
  guard's marks on demand (`MemStore::fail_counted_item_reads`).
  `tests/rc15_guard_reads.rs`: a failed read stops the engine and never
  ends a count whose item waits in the journal (the swallowing mutant
  fails it: g1-n16-mutant.log; passes: g5-n16-head.log), and the pass
  that would count sixty removals stops with nothing journaled. A
  mutant that swallows the reads of `mass_line` alone survives it
  (g5-n16-line-mutant.log): an earlier read of the marks in the same
  pass stops it first, so with a store failing every read of the marks
  that code is not reached.
- A folder read while anything is listed read the mount table once per
  mount (the square of the mounts); it reads it once, and so does the
  slow look at denied writes. Counts before and after in
  docs/performance.md (g4-probe-g4b.log, g4-probe-g4a.log).
- `SyncedView::checked` says `SizeAndEtagOnly` while Hearth's hash for
  the base's own etag is not the base's, until R19's second download is
  verified (`observe::checked_by`): the test fails first
  (g6-r19-checked-before.log), passes (g6-r19-checked-after.log).
- core-fix-names2 (34e193c) merged after its GitHub run 47515630604
  (core 924, fs, clippy, fmt: g8-*.log).
- R1, the property's open cases, fixed by the triage's findings and
  the lead's ruling on e2 (docs/decisions.md, "a counted change belongs
  to the mount it is carried out in"): the engine looks for an
  approval's mark in every mount (c); a counted change not yet begun
  whose item is heard in another mount leaves its count and is counted
  afresh where it is (e2); a begun one carried out stamps the count that
  holds its mark (scene `r1_a_begun_change_carried_out_after_a_move_stamps_the_count_it_was_counted_in`,
  g12-stamp-before.log fails). The judge: base paths in the line (a2,
  d), no window ends by its quiet day while a counted change of its side
  waits in the journal (a1, w1), files keyed by node and path (e1).
  Seven cases are named regressions beside the property, all failing
  first (g9-r1-regs-before.log, g11-e1e2-before.log; c and e2 with the
  judge's fixes alone: g9-r1-c-judge-only.log, g11-e2-judge-only.log).
- The tenth review (docs/decisions.md, its entry): point 5 across a
  stop (one batch for a turn back and its marks; every overtaken
  operation turned back together at a start), the key rebuild past a
  let-go folder, a creation's backoff kept by its operation, a circle of
  folder moves the walk missed (found by a search of every small
  circle), scenes for the review's surviving mutants, N2 measured.
- The eleventh review (docs/decisions.md, its entry): a departed mount
  takes its uncarried changes and approvals out of its counts (F2); an
  operation keeps the count it was planned in (F3, `OpRow::counted_in`,
  schema 19); N3's ruling written into the guard's point 6; N4 (one
  batch), N5, m5. Its F1 (circles three deep), m10, m11, m13 and g2 are
  the circles helper's (branch core-fix-circles); this branch waits for
  that merge before the end-head runs.

For the owners of `crates/sim`, `crates/model`, `crates/fs` and
`crates/remote` (public types of the core changed, AGENTS.md):

- `tree::OpRow` has a new field, `counted_in: Option<MountId>` (the
  mount whose count an operation of a counted kind was planned in;
  schema 19 of the store). Code that builds an `OpRow` sets it (None for
  kinds the guard does not count).
- The test kit's `Fault` has a new variant, `LoseAnswerTo(String)`.
- `MemStore::fail_counted_item_reads` (new, the kit's read fault).

Runs at the heads of the rounds: the properties at 20,000 on seeds
1101 2202 3303 4404 8675309 4242 at e14e907 (g14-props-*.log) and on
1101 2202 3303 4404 at ee790c3 (i1-props-*.log, all 58 each); the
end-head chain at ee790c3's exact tree (i2-*.log: fmt, clippy, core
944, fs, store with STORE_SEEDS=2000). This round's head: core 958,
clippy, fmt clean (j7-*.log), store (j5-store.log). Next, after the
circles branch is merged: the properties at 20,000 on four seeds, the
end-head runs at the exact tree and the whole mutant list
(.work/gmut/mutants26.py, 208 ids with this round's).

## 2026-12-05: circles of folder moves three deep (branch core-fix-circles, from core-fix ee790c3)

The eleventh review's F1 (circles three deep: 357 of 150,000 cases
`Stuck` or retried for ever), with F4's m10/m11/m13 and F5's g2
(docs/decisions.md, "circles of folder moves three deep"). Built against
the contract at the `CONTRACT` pin (unchanged). Not touched: the R1
guard (plan_pass.rs, remote_sync.rs) and E84, which core-fix carries.

- `Planner::remote_cycle`: a move against Hearth's tree waits only for
  a folder whose own device move will be sent; else Hearth's place wins.
  `move_remote` waits for any operation to end there.
- `op_move_local`: a target folder now inside the item is a stale plan,
  planned again (never retried as a disk failure).
- `child_on_the_way`: m13's redundant test removed.
- Tests: `tests::props::circles_deep` (the review's search as a family:
  357 known cases, 2,000 sampled, four scenes; the full search, the
  one-by-two, the three-folder and a three-by-three search by name,
  `HEARTH_CIRCLE_CASES`). Logs in the helper's `.work`
  (core-fix-circles/.work), listed in the hand-back.

Open: m11 and g2 survive every run (written down in decisions.md).

## 2026-12-05: the ninth review's names and key rebuild (branch core-fix-names2, from core-fix 89f5935)

The ninth review's F1, F2, F5, F6 and F7 (n2, n7), each with its test
failing first (docs/decisions.md, "the NTFS key is the simple upper
case ..."). Built against the contract at the `CONTRACT` pin
(unchanged). Not touched: the R1 guard (plan_pass.rs, props_r1.rs: F3,
F4) and E84, which the core-fix branch carries.

- The NTFS key (`CaseRule::Upcase`): the decomposed name, each character
  to its simple upper case (UnicodeData field 12, `names::simple_upper`),
  composed again; combining marks and letters beyond the Basic
  Multilingual Plane kept. The rule's name is now "nfd simple-upcase nfc
  <version>", so every NTFS store rebuilds its keys at its next start.
- The rebuild of the keys: folder by folder, in durable chunks of 10,000
  writes; rows that meet one key keep one (the scanner's order), the
  others let go of their local picture and base and are read again;
  rows that exchange keys are parked first.
- Data kept as published or listed: crates/core/data/ntfs-upcase-windows-7.txt
  (Windows 7's table, 973 entries), crates/core/data/UnicodeData-18.0.0-uppercase.txt
  (UnicodeData.txt's lines with a simple uppercase mapping).
- The real-disk letters scene: ten more pairs, each with the volume's
  and the key's expected answer per system. Needs a CI run on macOS and
  Windows (the Windows runner's table is later than Windows 7's).
- Benchmark `budgets::key_rebuild_at_a_million_files` (docs/performance.md).

Tests (new): `names::tests::{simple_upper_is_field_12_of_the_named_unicode_version,
the_ntfs_key_never_keeps_apart_what_windows_7s_table_takes_as_one,
every_unit_and_its_upper_case_have_one_ntfs_key,
the_upper_case_of_the_key_keeps_every_combining_class,
a_raise_of_the_unicode_version_alone_changes_the_key_rule}`,
`tests::ntfs_upcase` (three scenes), `tests::key_rebuild` (four), ten
pairs in `each_system_compares_case_as_measured`. Logs in the helper's
`.work`: old-1.log (89f5935 with the new tests: six fail), new-1.log,
mut-n2-n7.log (the review's two surviving mutants killed), new-core2.log
(core, 910 passed), new-fs3.log, new-clippy3.log, new-fmt3.log,
bench-old.log, bench-new.log, bench-new2.log, bench-new3.log (memory at a
million rows: peak 389 MB before, 26 MB now; docs/performance.md).

For the owners of `crates/sim`, `crates/model` and `crates/fs` (public
behaviour of the core changed, AGENTS.md):

- `names::key_of_str` / `name_key` on `CaseRule::Upcase` give other keys
  (the decomposed name upper-cased by the simple mapping): `ᾳ`/`ᾼ`,
  `j`+U+030C/`J`+U+030C and `ǰ`/`J`+U+030C are one key; the final sigma
  is one with the sigmas; U+0345 is not upper-cased. A model of NTFS
  names that follows the old key differs here.
- `VolumeRules::key_rule` gives "nfd simple-upcase nfc <version>" for
  `Upcase`.
- The test kit's NTFS (`testkit::fs::NameCompare::CodePoints`) compares
  by Windows 7's table (`testkit::fs::windows_7_upcase`, new, public in
  the kit), no longer by `char::to_uppercase`: it now keeps the final
  sigma and the micro sign apart from their capitals and joins `ᾳ`/`ᾼ`.
- No type changed; no schema change.

Open: the CI run of the real-disk letters scene on macOS and Windows;
the review's N4 (the probe does not ask a pair that tells Windows
tables apart) stays open.

## 2026-12-05: letters the systems compare otherwise, a real-disk scene (branch core-fix-hash)

`crates/fs/tests/real_disk_identity.rs`: the scene of names takes its
making and looking from one helper (`TwoSpellings`), and a second scene
(`letters_systems_compare_otherwise_are_one_name_or_two_as_ruled`) makes
nine pairs (Kelvin sign, long s, sharp s and its capital, dotless and
dotted i) held to the lead's ruling per system, the engine's key printed
beside each (docs/core-design.md). ext4 passes (the helper's
`.work/logs/cfh-names-fsnames.log`; clippy cfh-names-clippy.log, fmt
cfh-names-fmt3.log). Next: a CI run on macOS and Windows to measure;
then, where NTFS or APFS answer otherwise than the engine's key
(expected at least for `ı`/`I` and `ẞ`/`ß` on NTFS if the ruling holds),
a ruling on the key, a core test failing first, and the migration of the
stored keys. The engine's key is simple folding, not full folding (so
`Straße`/`STRASSE` and `ẞ`/`ss` are two names to it already).

## 2026-12-05: E81, a denied folder made once the permission is back (branch core-fix-hash)

The slow look at denied writes and the read of a folder now wake a
folder to make, a mount's own folder included (docs/decisions.md, E81).
No public type changed. Tests `tests/e81_denied_folders.rs`; runs in the
helper's `.work/logs/`: cfh-e81-old.log (three fail at 77d3c00),
cfh-e81-fixed.log, cfh-e81-full-test.log (core, 880 passed), cfh-e81-full-clippy.log, cfh-e81-full-fmt2.log. Open: the simulator's scene
e81-... (sim 0fe9255) is to be replayed on this head once the simulator
sets `ReadAnswer::etag` (see the entry below).

## 2026-12-05: unhashed downloads, the plan's line (branch core-fix-hash, from 226a12e)

Seed 22798 (a backend retype gives a file Hearth has no hash of, read
altered on the way, same size): ruled the plan's accepted limit; the
engine now does exactly what docs/sync.md 4.5 item 2 and R19 say
(docs/decisions.md, "Unhashed downloads"). Built against the contract
at the `CONTRACT` pin (904d7d8).

For the owners of `crates/sim`, `crates/remote` and `crates/fs` (public
types of the core changed, AGENTS.md):

- `ReadAnswer::etag` (new, required): the answer's `ETag` as given. The
  engine places no range whose etag is not the `If-Match` sent. The
  simulator's Hearth (`crates/sim/src/hearth/feed.rs`, `read`) sets it
  to the entry's etag; it does not build until it does.
- `SyncedView::checked: Option<Checked>` (new): `SizeAndEtagOnly` for a
  synced file Hearth's picture has no hash for. docs/observation.md has
  it.
- The test kit's Hearth: `misreported_reads` and `misreport_size`, reads
  answered with another etag or another whole size.

Runs (the helper's `.work/logs/`): before, cfh-scene-old-226a12e.log,
cfh-read-checks-old2.log, cfh-observed-old.log; after, cfh-fixed-r19.log,
cfh-full-test.log (core, 877 passed), cfh-full-clippy.log (workspace,
all targets), cfh-full-fmt2.log.

Open: the simulator's checkers still hold seed 22798's placed content to
"Hearth had it" (I3, I4, I5); they are for their owners to align with
R19.

## 2026-12-05 (late): the engine author's round after 84e1758 (in progress; the end-head entry follows)

For the owners of `crates/sim`, `crates/remote` and `crates/fs` (public
types of the core changed, AGENTS.md):

- `MassCountRow::total` is removed (schema 16 drops `mass_count.total`):
  the guard's line is read from the store at each pass that judges a
  count, never kept.
- `Store::mass_approved_nodes(mount, side)` is new and required: the
  nodes whose item an approval carries (the simulator's store wrapper
  needs it).
- `Engine::approve_mass_change` and `MassChangeView` are unchanged; the
  view's `total` is the line read at the question.
- Schema 18 (the seventh review's F3): `Write::PutMassCounted` carries
  the item's place (a fifth field, a `String`); `Write::DelMassCounted`
  and `Store::mass_counted_at(mount, side, place)` (required) are new;
  `MassItem::place` is new and `MassItem` is no longer `Copy`.
- The keys by each system's case (the lead's ruling after GitHub run
  47503601807): `VolumeRules::case_insensitive` is now a method; the
  field is `VolumeRules::case: names::CaseRule` (`Sensitive`, `Upcase`,
  `Folded`); `VolumeRules::key_rule` is new; `VolumeFacts` has
  `long_s_one_name` and `sharp_s_one_name`, and `volume::QUESTIONS` is
  3; `store::MetaKey::NameKeys` is new (`MetaKey::ALL` has 20).
- The probe (the HFS+ finding): `VolumeRules::max_name_nfd_utf16` and
  `names::nfd_utf16_len` are new; `VolumeFacts::three_byte_255` is a new
  fact (question set 2, now 3 with the case questions; a record of an older set is compared on the
  facts both hold); `volume::expected::hfs_plus` is new.
- The test kit (`crates/core/src/testkit`, `memstore/witness.rs`): the
  durability witness reads the folders above a Hearth call's entry from
  the device's pictures where it has one, as the engine's rule does
  (a shrunk case of the R1 property, failing at 84e1758 as well:
  f3-dur-old2.log, after: f3-core-l.log); a new witness starts with the
  store's pictures.

Done so far, each in docs/decisions.md with its scenes: the sixth
review's guard rewrite and rulings N5, N6 (6f067cd); a share's folder
made again empty without birth times, unseen and seen missing (77aa78c);
E80 (seed 20607), the lead's rulings on R1's line pinned, the rewrite's
mutants and two redundant pieces removed (this commit). Logs are in the
engine author's worktree, `.work/`.

## 2026-12-05: the set-up probe of the sync root's volume (branch core-fix-probe, from core-fix-names a39a7c8)

Built against the contract at the `CONTRACT` pin (unchanged). Logs in
this branch's worktree, `.work/`, each opening with its command line.

- Done: docs/sync.md 3.8's probe. `volume::VolumeFacts` and the probe's
  questions in core (over `ProbeDisk`); `hearth_sync_fs::probe` on the
  real disk; `VolumeRules::from_facts` builds the engine's rules, and
  refuses, naming the fact, a volume they cannot describe; `Config::volume`
  is a `Volume` (facts and rules); the facts' record is stored with the
  root (`MetaKey::VolumeFacts`, schema 17 with no table change) and
  compared at every start: `PauseReason::VolumeChanged` on a change,
  `confirm_replaced_root` the way out. The test kit's `FakeFs::facts`,
  held to the probe's answers on every kit volume. docs/core-design.md,
  "The volume probe"; docs/decisions.md.
- Tests that fail without the change: the engine's scenes of the stored
  facts (`tests::volume_probe`, 4 of 5 fail on the engine without the
  check, p3-scene-before.log; all pass after, p3-scene-after.log); the
  migration to schema 17 (p3-schema-before.log, then the store logs).
  The rest is new code with its own tests.
- One scene changed: `rv8_q3_a_save_into_the_file_between_the_two_
  renames_of_a_case_only_rename` restarted a store set up on the macOS
  kit volume with Linux's rules; the new check stops that as a changed
  volume, so its restart is given the macOS volume.
- Real disks: ext4 on the test machine answers exactly `expected::ext4`
  (every fact printed: p4-fs-linux.log). Not run here: APFS, NTFS (D: and
  the system drive), ext2 without birth times and the full volume, which
  run on GitHub; their expected facts are written from the identity
  measurements of 2026-12-05 where those asked the same question, and from
  the systems' documentation otherwise (docs/core-design.md says which).
  The macOS and Windows code of `hearth_sync_fs::probe` has not been
  compiled here (no standard library for those targets on the test
  machine): the GitHub run is its first build.
- GitHub run 47487190015 on 18cc597: Linux green (ext4, ext2 without
  birth times, the full volume), macOS green (APFS answered every
  expected fact, the predictions among them: 255 UTF-16 units, trailing
  dot, space and Windows characters kept, 1 ns, both renames; 172 calls,
  13 ms). Windows compiled; its probe tests did not run (cargo stopped at
  the known red scene of names). Logs: .work/ci-probe-*.log.
- The lead's ruling applied here: `VolumeRules::WINDOWS.forms_distinct`
  is true, the kit's Windows volume compares by code points; E40's
  Windows scene moved to "holds both" (w1-core-first.log shows the two
  tests that leaned on the old value failing; w1-core.log all pass).
  CI's test steps run with `--no-fail-fast`.
- GitHub run 47488572474 on b3b95dc: Linux and macOS green; Windows'
  probe ran for the first time (NTFS on D: and C:, the same answers) and
  differed from the expected facts in one fact: `:` is refused, not made
  into a stream (.work/ci2-probe-windows.log). The expected NTFS facts
  now say what was measured; a Windows-only scene prints the system's
  answer to `w:w` for the record. Open for the Windows file layer: the
  swap is not measured there and the volume starts (docs/core-design.md,
  "The volume probe").
- Next: the GitHub run of this head; the merge into core-fix (schema 17 follows its 16); a
  host that calls the probe (no host is built yet).

## 2026-12-05: seed 21773, a second spelling that waited for good (branch core-fix-names, from core-fix 84e1758)

Built against the contract at the `CONTRACT` pin (unchanged). Logs in
this branch's worktree, `.work/`, each opening with its command line.

- Done: the test kit's disk has a volume that compares names by code
  points with an upper-case table and no normalisation
  (`testkit::fs::NameCompare::CodePoints`, as NTFS and FAT), so the
  seed's combination (the disk keeps two spellings, the engine given
  `VolumeRules::WINDOWS` takes them for one name) can be built. Scenes
  in `tests/names_by_code_point.rs`: the seed (the holder renamed within
  the folder, moved out to a name Windows refuses, deleted), the same
  with a restart between, three spellings, NFC against NFD; all four
  fail at 84e1758 (before-fix-final.log) and pass after
  (after-fix-3.log). Root cause and fix in docs/decisions.md: a
  `name_clash` listed by path was decided only by a read of its folder,
  and the engine's own move or removal of the holder asked for none;
  `op_done` now does, only where such a spelling waits for that name
  (a fifth scene holds that cost: no folder read otherwise).
- Mutants of the fix NM1 to NM7: all killed (.work/mut/OUT.txt, logs
  mut-NM*.log; rounds 1 and 2 before the cost scene left NM5 to NM7
  alive: OUT-round1.txt, OUT-round2.txt).
- Counts: core package 792 passed at 84e1758 (base-core.log), 798 at
  this head (p1c-core.log); fs crate (14 passed, 14 ignored: the volume
  without birth times), clippy (workspace, all targets, warnings as
  errors) and fmt pass: p1c-*.log.
- The real-disk scene of names (crates/fs/tests/real_disk_identity.rs,
  `two_spellings_of_a_name_are_what_the_engines_rules_say`): four pairs
  of spellings, each made with create-new semantics, listed and opened,
  held to the engine's rules for the system. ext4 on the test machine:
  all four pairs two files, as LINUX says (p2-names-linux.log, p2-fs.log);
  the same scene with WINDOWS' rules forced fails on ext4, so its
  assertion bites (p2-probe-wrong-rules.log). Not run: macOS and Windows
  (written from the systems' documentation; they run on CI through the
  coordinator). Expected: APFS passes; NTFS keeps the first two pairs as
  two files while VolumeRules::WINDOWS says one name, so the scene fails
  there on D: and on the system drive. That is for the lead to rule on;
  the engine's rules are unchanged here.
- Counts at the head: core 798 passed (p2-core.log), fs crate 15
  passed and 15 ignored (was 14 and 14; p2-fs.log), clippy and fmt pass
  (p2-clippy.log, p2-fmt.log).

## 2026-12-05 (night): the engine author's round after 6947237 (survivors, the real-disk merge, the fourth review)

Built against the contract at Hearth 904d7d83 (the `CONTRACT` pin).
docs/decisions.md has each point in full, with the scene names; every
log named here is in the engine author's worktree, `.work/`, and opens
with its exact command line.

- The survivors at 6947237: RR10, SD3, SD4 killed by new scenes (a
  conflict copy's rename refused for rights; a folder renamed on Hearth
  between the plan that brings it back and its step); SP3 at this head
  (the space look with nothing listed) killed; NB2 and NB4, which the
  redirect of `moved` had come to hide, killed again by scenes with the
  watcher's news of the folder above only; MH5 and MH9 written down as
  equivalent (MH5 with a probe over the core suite and the properties
  at 20,000 cases: e6-mh5-probe-core.log, e6-mh5-probe-props.log). HB1
  was handled in the third round (branch removed). Mutant logs
  e6mut-<ID>.log.
- Merged origin/core-fix-realdisk (01019a3) with a merge commit; the
  docs keep both sides' facts and now read APFS's moving birth time
  through `same_birth`. The fs crate's tests on the test machine:
  e6-fs.log (28 passed then; the tests without birth times printed NOT
  RUN, see N6 below).
- The written limits gathered in plain words in docs/core-design.md,
  "The written limits, in plain words": limits 1 to 5 of volumes
  without birth times (the 5th: a share synced empty whose folder is
  made again with files sends them into the share), 6, 7, 8, and the
  consequence after a crash of a save over a downloaded file not yet
  recorded.
- The fourth review (origin/review-core10, 0d936b6), each with a scene
  that fails before (logs in decisions.md's entries):
  - Must fix 1, the note of a refusal against the rights held dropped
    at `epoch`, `ahead` and `invalid` (three scenes).
  - Must fix 2 and N1, a mass-change answer approves exactly the items
    its question showed; the token names them.
  - Must fix 3, a file brought back under a name another item holds is
    listed `name_clash`, not `Stuck`.
  - N2, the lead's ruling on R18 and R46: a rename refused 403 against
    the rights held reads the mounts once and is sent again where they
    allow it; a second refusal is undone by R18.
  - N3: M12, M22, M33 are SD3, NB4, NB2 (killed); M14 killed by a new
    scene (RC14); M27 and M28 survive, written down (no end differs; no
    scene built: open).
  - N4: a held-up step that went through leaves no mark (scene, fixed).
  - N5: the space timer counts the bytes promised to running downloads
    (scene, fixed).
  - N6: the real-disk tests without birth times are ignored unless
    asked for, never reported passed; asked for without the variable
    they fail (e6-fs2.log: 14 passed, 14 ignored;
    e6-fs2-ignored-unset.log: 14 failed). The test machine cannot make
    such a volume: no loop mount, and its tmpfs keeps birth times
    (e6-fs-nobirth-probe.log). The docs say which table cells are only
    printed, give 0 to 199, and write down FAT/exFAT and a creation
    time set by a program as untested.
  - N7 (MH5): as above. N8: no action.
- Seed 20619 (MQ12, the lead's ruling): an approval carries each item
  only as the question showed it (entry, contents, place; a move of a
  folder above it on Hearth included); changed, it is counted afresh,
  also when its operation was journaled by the answer's pass. Schema 15
  stores the print. Two scenes in tests/rv8_mass.rs, the first failing
  on 6947237 and 0626390. The simulator's own replay of seed 20619
  still fails with this engine (e6-20619-sim.log): the device read no
  news between its question and 48 of the 51 replaces; a question for
  the lead (decisions.md).
- For the owners of `crates/sim` and `crates/model`: `Store::transfer_bytes_left`
  takes `except: Option<OpId>`; `Write::ApproveMassCounted(mount, side)`
  is replaced by `Write::ApproveMassItem(mount, side, node, kind, print)`
  and `MassItem` has `shown` (the simulator's store adapter and
  boundary list need the two changes; done in a scratch copy only); `MassChangeView::token` names the
  items as well as the counts, and an answer approves exactly the
  items shown; a rename the person made, refused 403 against the
  rights held, is sent again after one read of the mounts (the lead's
  ruling), no longer undone at once.
- The review's scenes are kept as `tests/rc10_probes.rs`.
- The mutant list (core-mutants/mutants26.py) gained MH9 and SP3 in
  their forms at this head and RC1, RC3a, RC14, RC27, RC28, RC-N4,
  RC-N5.

End-head runs at the final head's exact tree (a clean export,
`.work/e6final`; the runs of an earlier export at 0626390 are
superseded, its partial mutant results kept in
`.work/superseded-0626390/`): e6-final-core.log, e6-final-props.log
(PROPTEST_CASES=20000; e6-final-props-cases1.log at 1 case, to show the
setting takes), e6-final-store.log (STORE_SEEDS=2000), e6-final-fs.log,
e6-final-clippy.log, e6-final-fmt.log, and the whole mutant list in
e6-final-mut-*.txt with each mutant's log e6mut-<ID>-final.log.

Open: W1 (the planner's wake of a file parked on a folder that comes to
stay) survives the whole suite; it is reached by the seed 20556 scene
(a probe, e6-w1-probe.log), which ends the same without it by another
wake not traced; not shown equivalent, no scene that needs it. M27 and
M28 as above. The earlier survivors written down at the code (the
table of the round of 2026-12-04 night) stand as written.

## 2026-12-05 (later): the engine author's round on core-fix after 2721066 (a new author; the list of the lead)

Built against the contract at Hearth 904d7d83 (the `CONTRACT` pin).
docs/decisions.md has each point in full. One commit per item.

- Item 1, volumes without birth times: a folder the engine renames by
  its number alone is read afterwards, with everything below it
  (`Engine::read_a_folder_known_by_its_number_alone`; a move, a step
  aside, a move finished after a stop). `tests/nb_folder_acts.rs`, 10
  scenes: 7 fail before. Core library tests: 708 before, 718 after, all
  pass (the test machine); clippy workspace-wide, all targets, -D
  warnings, and fmt --check: clean. Mutants NB1 to NB6: all killed
  (NB6 by a scene added for it). No timings (the test machine takes
  none); the cost is said in decisions.md. Not replayed on the
  simulator (crates/sim is not this author's). Public types: none
  changed. For the owner of `crates/sim`: nothing to change. The test
  kit: `mkdir_reusing_id` and `write_reusing_id` take their number out
  of the free ones.
- Item 3, merged on the lead's word: core-fix-birth (f3de615,
  `scan::same_birth`: under the same number a birth time equal to or
  earlier than the known one is the same item; limit 7). The real-disk
  tests of crates/fs measured no act that moves a birth time later on
  a living item; the measured facts are under limit 7 in
  docs/core-design.md. Core library tests on the merged tree: 722
  pass; clippy and fmt clean.
- Item 2, the review's third round (origin/review-core9). Must fix 1:
  a listing for space ends when the room is measured to be there, and
  a start measures at once (`check_space`, `start_recover`); older
  than the reviewed delta (run on the tree before 6702f9e). Must fix
  2: HB1 survives, as the reviewer said; the branch is removed. Limit
  8 written (the same-size save with its time put back inside one
  run). `tests/rv9.rs`, 3 scenes, 2 fail before. Core library tests:
  731 before, 734 after. Mutants SP1, SP2 killed. Notes N1, N3, N6 and
  TR1 answered in decisions.md; N3 is with the lead.
- Note N3, ruled by the lead: `still_changing` no longer counts a
  save that follows a step the outside did not take (six saves while
  Hearth cannot be reached: not listed). `tests/rv9.rs`, 2 more
  scenes, 1 fails before. Mutants HU1 to HU3 killed.
- Seed 21045: a file deleted here that must come back (no right to
  delete where Hearth moved it), under a name of Hearth's the volume
  cannot hold, comes back under the name it had, listed `other_name`
  (`Planner::place_with_no_place_here`, and the executor's look before
  a download). `tests/unconverged.rs`, 1 scene in both orders, fails
  before. Mutants SD1, SD2 killed; SD3, SD4 survive (below). The
  lead's question on a folder moved into a folder the device cannot
  hold: already as ruled, pinned by a scene.
- Item 2b (the simulator's races/rights-edit-N-back): a write refused
  403 `no_permission` though the rights the device holds allow it has
  the mounts read again, once, and the item planned again on the
  answer; a second such refusal is listed and left (R46 kept as
  written; the lead's first rule, the slow timer, was withdrawn
  against R46's text). decisions.md has the table of every listing
  kind and what wakes it. `tests/rights_refused.rs`, 7 scenes, 5 fail
  before. Mutants RR1 to RR11: RR10 survives (below). The test kit: a
  session into a share can finish (its epochs were judged against
  home's alone).
- The heavy run's one red test, `crates/store/tests/crash.rs`: its
  writer made nodes without their mount, which `check_consistency`
  refuses since 0242c07; the check is right, the fixture now writes the
  mount with its first node. Store package at STORE_SEEDS=2000: 21 and
  the crash test pass; properties at 20,000 (release): 33 pass.
- Found beside item 1, ruled by the lead and built: news told under
  the old path of a folder the engine moved is read where the folder
  is now, on every volume (`engine/moved.rs`; in memory, until a full
  scan has read over the new place). `tests/moved_hints.rs`, 9 scenes,
  6 fail with the redirect off. Core library tests: 722 before, 731
  after. Mutants MH1 to MH8: MH5 survives (forgetting also a move made
  while the finished full scan ran: a step reads the disk before it
  runs an operation, so no scene has such a move; reason at the code).

## 2026-12-05: real disks held to the identity rules (branch core-fix-realdisk)

Tests only, and the one reading they need; no rule of the engine
changed, no public type of the core changed.

Done:

- `crates/fs/src/identity.rs`: `identity::read(path)`, one look at one
  item as the core's `fs::Meta` (kind, number, birth time, size, times)
  on Linux (statx), macOS (lstat) and Windows (one handle, the 128-bit
  file id). For the owner of `crates/fs`: the Linux layer on the client
  branches builds its `Meta` in `LinuxFs::meta` from a statx mask
  without `BTIME` and has no `birth_ns` yet; when it meets this branch
  it should build from `identity` (or the tests be pointed at it), so
  that what is tested is what the engine reads. That crate there
  forbids `unsafe`; the Windows file id here needs one small block.
- `crates/fs/tests/real_disk_identity.rs`: twelve scenes (fourteen
  after the corrections below), each run on
  the build directory's volume (with birth times) and, on Linux, on a
  volume without (`HEARTH_FS_NOBIRTH_DIR`). The list and the rule each
  leans on are in the file.
- `.github/workflows/ci.yml`: the ubuntu runner makes and mounts an ext2
  image with 128-byte inodes and sets the variable.

Ran on the test machine (Linux x86, ext4 under the build directory),
`cargo test -p hearth-sync-fs`, with clippy and the format check: 23
passed, 1 failed (ruled on below). The scenes without birth times did not run there (no
right to mount; they printed so); with the variable pointed at a tmpfs
they fail as they must ("reports birth times").

Ruled by the lead the same day: ext4 gives an item deleted and made
again at once its old number and birth time (148 of 200 lives of a file,
156 of 200 of a folder, on the test machine), because a birth time has
the grain of the kernel's clock tick. It is the disk's truth: the scene
now asserts that the pair comes back only while the volume's clock has
not stepped since the first was made
(`an_item_made_again_at_once_has_its_old_pair_only_within_one_clock_step`),
and the wording that claimed more is corrected (crates/core/src/fs.rs,
a comment; docs/core-design.md, limit 6). No rule changed. With
origin/core-fix merged, the fs crate's tests, clippy and the format
check pass on the test machine.

The run on GitHub's three systems (726af2f): it compiled and passed
clippy on all three. Linux, 24 of 24, the ext2 volume without birth
times among them (the number came back in 200 of 200 lives there).
macOS: one failure, the predicted one: APFS moved a file's birth time
to a modification time set before it. Windows: two failures, both my
assertion of tunnelling: a remade file and the file a save by
replacement leaves had a new creation time.

The corrections, by the lead's ruling: Windows asserts the number only
and prints whether the creation time was tunnelled; the macOS scene
asserts what is true (number unchanged, birth time never later) and
ext4 and NTFS that nothing moves, over two sets back and one forward;
two new scenes, `a_birth_time_moves_by_no_other_act` (permissions, an
attribute, a write, children, a later modification time, a rename) and
`a_number_handed_out_again_over_two_thousand_lives` (asserted never on
APFS); every scene prints what it read before it asserts. 28 of 28 on
the test machine; macOS and Windows wait for the next run.

The second run (b090ed9) passed on all three systems. Measured:

| | ext4 | ext2, 128-byte inodes | APFS | NTFS |
| --- | --- | --- | --- | --- |
| Birth time reported | yes | no (none, never zero) | yes | yes |
| Moved by a write, a rename, children, permissions, an attribute, a later modification time | no | - | no | no |
| Moved by a modification time set before it | no | - | yes: back to that time, never forward (file and folder) | no |
| A copy by the system's call | new number, own birth time | new number | new number, the original's birth time (a clone) | new number, own birth time |
| Number of an item made again at its name, 200 lives | comes back (109 to 200 of 200) | comes back (200 of 200) | never | never |
| Old number and old birth time together | only within one step of the clock (0 to 198 of 200, by kernel) | - | never | never |
| Old birth time under another number | within one clock step | - | never | 70 of 200 files, 83 of 200 folders (tunnelling) |
| A number seen twice in 4,021 items made in turn | about 3,900 | 4,017 | 0 | 0 |
| At the name after a save by replacement | new number, new file's birth time | new number | new number, new file's birth time | new number, new file's birth time (not tunnelled) |
| Change time | moves with a rename and a hidden edit | the same | the same | not read (0) |

After it: the asserts are tightened to what was measured (APFS: the
birth time is exactly the earlier of what it was and the modification
time set; a clone has the original's birth time and another number;
NTFS: no number twice in 4,021); every line of the log names the
volume's file system as the system gives it (on Windows with the drive,
serial and flags); on Windows every scene runs again on the system
drive. 28 of 28 on the test machine; macOS and Windows wait for the
third run.

Open:

- For the engine author, through the lead: on APFS a birth time is not
  stable and a clone shares its original's (docs/core-design.md, "A
  folder's identity", the table and the two points after it).
  `fs::Meta::birth_ns` still says "it never changes for one item"; no
  engine code or comment was changed for it here.
- Unproven until the third run: the tightened asserts on macOS and
  Windows, the volume names, the scenes on the system drive.
- The first two runs' Windows volume (D:) was never named; the third
  run's log says what it is.

For the client layer (the owner of `crates/fs`):

- `LinuxFs::meta` on the client branches must build its `Meta` from
  `identity::read`'s reading (its statx mask has no `BTIME`, and its
  `Meta` no `birth_ns`), or these tests be pointed at `LinuxFs`:
  otherwise what is tested is not what the engine reads.
- That crate has `#![forbid(unsafe_code)]`; the Windows 128-bit file id
  needs one small `unsafe` block (std's `file_index` is not stable).
  One of the two gives way at the merge.
- `list_dir` against `stat`: no listing exists to test. A Windows
  directory enumeration returns sizes and times cached in the folder's
  entry, which can lag the file's own, and 64-bit ids only; the listing
  needs a scene of its own that holds it equal to `identity::read`.
- Windows change time: `identity` reports `ctime_ns` 0 (`fs::Meta`: "0
  where the OS has none"), so an edit of the same length with its
  modification time put back reads as no change there (asserted in
  `the_change_time_moves_with_a_rename_and_with_a_hidden_edit`). NTFS
  keeps a change time (`FILE_BASIC_INFO::ChangeTime`); reading it is a
  decision for the layer.
- FAT and exFAT on Windows are untested: the file index comes from the
  place of the entry in its folder, and tunnelling gives a name deleted
  within 15 seconds its old creation time, so a folder made again may
  have the number and the birth time it had, for longer than one clock
  step. A virtual disk on the Windows runner could hold a scene.
- `exchange` on macOS (`renamex_np`) and Windows (`ReplaceFileW`) is
  untested: only Linux has the call here.
- A mount point or an item of another device as `Special`, and
  `FileId::volume` against `Fs::volume()`, need the sync root and are
  the layer's, not `identity`'s.

## 2026-12-04 (night): the core author's round on core-fix (review-core7's findings, the simulator's seeds, two merges)

docs/decisions.md has each point in full; this is the list, what ran,
and what is open.

Done, one commit each with its regression (all in crates/core):

- F2a's branch removed (no state reaches it: 0 hits in 592 tests and
  20,000 property cases with a panic in its place).
- Seeds 21031, 21045 and ruling n5: a mount Hearth moves onto the
  person's folder (empty folder taken; a file or a folder with content
  listed `mount_place_taken`; the share's folder kept at its old place,
  listed with Hearth's place, `other_name`; a home folder at the
  waiting share's old name is the name clash).
- Seed 20841: an item moved into another mount whose entry Hearth
  deleted passes to the mount around it when it stays.
- review-core7 finding 2 (`place_holder`), finding 3 (a conflict marker
  is only what the engine wrote in full), finding 4 (scenes and reasons
  for A7b to A11, G5, P1; A8 built as ruled: a held conflict copy goes
  up beside its entry in the share).
- Merged: core-fix-mount (9769b8f) and core-fix-conv (23b5852).
- The folder rule without birth times (the simulator's e61 family,
  seeds 20802, 20506, 20794): a synced mount's folder is the known one
  unless it holds something and nothing in it is known by number and
  content or by name; four limits written in docs/core-design.md, "A
  folder's identity".
- Seed 20556: no two items are listed each for the other's listing
  (`Planner::cannot_sync`; the record of who is listed for whom is one
  holder per listed node, kept until that node is planned again; a
  listing's end wakes the nodes listed against it).
- Review, second round, findings 1 and 2 (data loss, from the first
  commit of the engine): one look before every step that renames, steps
  aside or removes on the disk, by the scanner's test; a hash only for
  what it was read from (tests/rv8_looks.rs).
- Seed 20556 as it ran: a folder that stays wakes the file parked on
  it (E48's twin). This, not the pair's record, was the run's cause.
- A folder made where a left share's folder was removed is the
  person's own (I3): a left mount whose folder is gone is forgotten.
- Seed 20645: what is listed of a mount's folder is decided again
  after a mounts answer.
- Pins, tests only: a synced share kept at its old place syncs its own
  content (R42/R10); seed 20837 whole.

Mutants (hearth-sync-wt/core-mutants: mutants26.py, apply26.py,
runm.sh; each alone, the core library's tests). Killed: every mutant of
the list but those below. Survivors, each with its reason at the code:

| mutant | what it removes | why no test tells |
| --- | --- | --- |
| P1a, P2 | halves of `place_holder` | the other half decides the same in every scene built |
| A9 | `sendable` for a held edit | equivalent where reached |
| A7b | `last_place_of_a_held_edit`'s second answer | reached by no scene; reason at the code |
| F1c | the order of two base mounts | the order is not relied on |
| AB3, AB5 | either half of `is_a_held_copy_beside_an_entry` | the two together are killed |
| BK2 | forgetting a listed node's holder as it is planned | needs a later `name_clash` by another route |
| X4 | the hash rule after a step aside alone | the kit cannot act between the look and the rename |
| DP2, DP3 | the two tests that spare reading a downloaded file again | the read alone gives the same answer; they are speed |
| DP5 | the base's size where the file in place is the person's | only R19's comparison reads it, for an entry whose hash Hearth does not know |
| DP8 | the hash rule on a removal put back | no scene stops a removal between the way back and its record with a save between |
| BT3 | `held_elsewhere` back to equal birth times | no scene has a read miss the pairing of a folder whose birth time moved back |
| CS4 | a holder listed `name_clash` with no holder of its own counts as unable to sync | no scene has another item want such an item's name |
| CS7 | a chain of listings that comes round without the asker | the planner breaks a ring as it forms; none stands to be asked about |
| NA3 | the identity look where the read after a start put the picture at the target | that read took the item by the scanner's identity already |
| NA5 | a file's birth time in the look after the engine's rename | a file made again differs in size or time and is written unhashed either way |
| X5 | the look before a folder's removal | an empty folder made again is the same node by rule 2 |
| L2 | waking the nodes listed against an item when its own listing ends | the scenes end the same since the record is kept; reason at the code |

Not covered by a scene: seed 43 (by reading only); the last synced
folder gone on both sides; an empty folder at a moved mount's place
when the mount's folder cannot move; a ring of three listings; a pair
listed for each other from before a restart (the record is memory).

Seed 20556's own run is rebuilt in the kit (an upload session open
at the retype, another device's edit before the engine hears of it):
the kit needed nothing new. The earlier scene (a file a program holds
at the first look) stays as another way into the same pair.

## 2026-12-04: a mount's folder made again under its freed number, and two faults beside it (core-fix-mount, on core-fix 444a9a6)

Built against the contract at Hearth 904d7d83 (the `CONTRACT` pin). A
second author's branch, for the main author to merge into core-fix; not
merged here. docs/decisions.md has each point in full.

- Seeds 20943, 20837, 20471 (I3): a folder at its own place was known by
  its file number alone. On a volume that reuses numbers a mount's
  folder deleted and made again was taken for the mount's: Hearth's
  files of the mount deleted, the person's new files created in it. A
  folder's identity is now its number and its birth time at every look
  (`Engine::folder_known_here` for rule 1 and the look before a read).
  Without birth times: one rule, docs/core-design.md, "A folder's
  identity".
- Found with it: the known-child test (E36's, and the new rule's) took a
  child's number alone, which a volume frees with the folder
  (`is_known_child`).
- Seed 20645 (I8, I10): a share that left, whose folder the person then
  deleted, was listed `mount_root_missing` when it arrived again and
  never made (`forget_removed_folder_of_returned_mount`).
- Seed 20823 (I10): a listing inside a mount stayed after the person
  removed the mount's folder with the listed item (`engine/plan_pass.rs`).
- The test kit: a volume that reuses numbers (`FakeFs::reuse_freed_ids`:
  the person's removals free numbers, the next new item takes the
  lowest, with a new birth time).
- Regressions: `tests/mount_folder_remade.rs`, 22 scenes. Failing before
  each change and passing after: the two scenes of 20943, 20837, the
  restart scene, the two scenes without birth times; the three of 20645;
  the two of 20823. The other eight are neighbours that passed before
  and must stay (a file at the mount's place, a volume that does not
  reuse numbers, home folders on the three kinds of volume, a mount's
  folder not made again, a left share's folder still on the disk, a
  listing while the folder is there, a listing when the folder is made
  again).

Proof at f98671f's code (the test machine): core, the whole package:
611 tests pass; the properties at PROPTEST_CASES=20000 (release): 33
pass; store: the 21 contract tests at STORE_SEEDS=2000 and the crash
test pass; clippy workspace-wide, all targets, -D warnings: clean; fmt
--check: clean. No timings were taken (the scanner spends one more read
only for a synced mount's folder without a birth time).

Mutants, by hand, each against the whole core library suite: 17, of
which 15 fail a scene of `tests/mount_folder_remade.rs` (the birth
comparison; rule 1's call; the call before a folder is read as itself;
the mount-only child test; a file child by number alone; a folder child
never known; no known child read as "not the folder"; an unlistable
folder read as made again; the return's call, its look at the disk, its
note kept, its picture kept, its work done for a folder still on the
disk; the listing not ended; the listed items not decided again). Three
of them survived a first round and have scenes now. Two survive: in the
planning pass, dropping either "it waits for its mount's folder" or
"that folder is removed" changes no scene, because in every scene the
suite has each implies the other. Both stay as written: the first keeps
an item that waits for something else (an item of the person's at a
mount's place) out of it, the second an item that waits for a folder
not made yet.

Public types: none changed. For the owner of `crates/sim`: nothing to
change; `FakeFs::reuse_freed_ids` is the test kit's only new door.
`Planner::root_absent` is `pub(crate)` now (no other line of
plan/mod.rs changed).

Open, for the lead (decisions.md says each): the two stated consequences
of the rule without birth times; and that "the share left and came
back" ends the hold of a folder deleted while the share was present,
read from E55 and R6. Not done: a replay of the seeds on the simulator
with this core (the simulator is not this branch's to run); the
executor's looks before a move or removal on the disk still compare the
number alone (decisions.md says why that is not this fault).

## 2026-12-04 (later): three seeds that never converged and listed nothing (core-fix-conv, on core-fix 3f2bd7e; not merged)

Built against the contract at Hearth 904d7d83 (the `CONTRACT` pin). A
second author's branch for the main author to merge. Three seeds the
simulator found on core-fix 50b5342, in each of which nothing is lost
but the device never converges and lists nothing (I7, I8, I10); the
lead ruled on each. All three fixes are in `crates/core/src/plan/mod.rs`
(`check_local_target`, `remote_place` and three new helpers), none in
the held-folder or conflict-name code; decisions.md has each in full.

- b84c1d1, seed 20925: Hearth's entry at the name of the device's own
  file that the disk will not let the engine read got the pairing's
  "not ready", which only its own hash ends; it is now the listed name
  clash of that file, planned again when the file is read.
- fb66ad4, seed 21177: a creation listed `read_only_create` before
  Hearth made an entry of exactly its name was never paired with it
  (E66 in two rounds); the entry that finds it now has it planned
  again (`stale_read_only_holder`).
- 15d7d02, seed 20983: a synced item Hearth moved into a folder this
  device cannot hold waited for it, unlisted; it now stays at its
  synced place listed `other_name` with Hearth's place, syncs by
  identity, and follows when the folder can be held
  (`below_not_holdable`).
- 4c86ad0, 77a1549: rustfmt's order of the test modules; what the
  mutants showed (two conditions removed, three scenes added).

Regressions: `tests/unconverged.rs`, 12 tests. Each seed's tests with
the planner of the commit below, then with its fix (the test machine):
20925, 0 of 2 passed, then 2 of 2; 21177, 1 of 3 (the E40 limit, which
passes both ways), then 3 of 3; 20983, 1 of 4 (the R10 limit, which
passes both ways), then 4 of 4.

Proof at 77a1549 (the test machine):

- core: 610 tests (lib) and the whole package pass;
- properties at PROPTEST_CASES=20000 (release): 33 pass;
- store: the 21 contract tests at STORE_SEEDS=2000 and the crash test
  pass (run with the three fixes, before 77a1549, which does not touch
  the store);
- clippy workspace-wide, all targets, -D warnings: clean; fmt --check:
  clean.

Mutants of the new branches, each the whole core library suite:

| mutant | result | the first test that kills it |
| --- | --- | --- |
| 20925: the branch removed | killed | seed_20925_hearths_file_comes_down_once_the_unread_file_of_its_name_stepped_aside |
| 20925: any kind of holder, or any hash | killed | cells and e40 tests (33 and 6 fail) |
| 21177: the wake removed | killed | seed_21177_hearths_file_takes_the_name_a_listed_read_only_creation_held |
| 21177: the dirty test removed, or read from the wrong position | killed | seed_21177_an_entry_known_first_and_renamed_onto_a_listed_creation |
| 21177: the `read_only_create` test removed | survives | no scene has a settled holder listed for another reason; the test keeps the change to the ruled case |
| 20983: the base-place test removed | killed | seed_20983_the_waiting_file_renamed_on_the_device_loses_and_sends_nothing |
| 20983: a folder on the disk no longer ends the walk | killed | seed_20983_a_move_into_a_folder_kept_under_its_old_name_is_followed |
| 20983: no walk above the folder | killed | seed_20983_a_file_moved_below_a_folder_the_device_cannot_hold_waits_listed |
| 20983: the blocker removed | killed | seed_20983_the_waiting_file_follows_when_its_folder_is_merged_with_one_here |
| 20983: the two-folders test removed | survives | equivalent: it spares the walk for the common item (said at the code) |
| 20983: `at_root` always false | survives | differs only for a folder named `.hearthsync` at the root, which the engine-name filter takes first |

Not done:

- Speed: not measured. The test machine does not measure time. The
  common path gains one comparison in `remote_place`; the walk and the
  two other branches run only in the cases they are for.
- The seeds were not replayed on the simulator (crates/sim is not this
  author's); the scenes are core tests built from the seeds' scripts.
- README.md, AGENTS.md and the Hearth repository's todo and roadmap
  are the merge's to update: no command, setting or rule changed.

Open, for the lead or the next author:

- The person renames the file waiting under seed 20983's rule: not
  ruled; decisions.md records the scene and what happens today.
- A settled holder listed for another reason than `read_only_create`
  (a refused upload, say) that Hearth then gives an entry of its name:
  the entry waits for the holder's slow retry. Not asked for, not
  built.
- While a read is refused, the path of seed 20925 carries two
  listings (the file's, and Hearth's entry's `name_clash`): accepted by
  the lead; the simulator's judges read listings by path.

## 2026-12-04: ready for the delta review (core-fix, after b520032; code head: this commit)

Built against the contract at Hearth 904d7d83 (contract (s), the
`CONTRACT` pin). Every commit after b520032 is for the delta review: those
the entry of 2026-12-03 (later) lists below (dc80642 to 3c080ba), and
this round's:

- 7ee1075: E65 and the lead's ruling on retry timing (the timeline).
- f725886: E66, E71, E72, the held-folder principle (one listing), the
  ruling on a removed share's folder, N-E56 and N-E62b scenes, N-E55's
  reason, E63's and E73's first scenes.
- da7698a: E72's join never rewrites a base; a refused upload read no
  longer loops (E57's rescan only for a file not found).
- 7a45d14: E73.
- 94c6721: R44's widened join never waits unlisted on an unchanged
  listed item (found by the properties at 20,000).
- b899fd7: E72's other half (kills N-E72b); N-E62b's reason at the code.
- this commit: the flush a finished operation cost (found by the
  benchmark), the ruling on seed 46119, progress and performance.

Each fix, at its root (regressions in `tests/e63_e73.rs`,
`tests/held_folders.rs`, `props.rs`; decisions.md has each in full):

- E65: every timer of the engine is a moment on its own timeline
  (`engine/timeline.rs`), moving with the machine's elapsed time; wall time
  is read for dates only, and the times handed to a host are wall moments
  converted from it. `mind_the_clock` is gone.
- E66: a creation in a read-only folder at a name where Hearth has its own
  entry of exactly that spelling, with no base, is paired before it is
  listed (`pairs_in_read_only`): the device's steps aside, Hearth's comes
  down. E40's other spellings are untouched.
- E71: a picture that changes only the node of the folder above (a merge)
  is not a sighting (`placed_nodes`), so a missing child stays missing.
- E72: R44's join covers a folder kept for an item that cannot sync, when
  that item was edited (it lets go of its base: row B); one left as synced
  keeps Hearth's delete, and the folder is the listed clash it was. No base
  is rewritten (the model's I3 judge caught a first build that did).
- E73: E58's guard looks for a moved copy in another mount only; a new
  file under a reused inode at the deleted file's own name is sent.
- E63: replays "ok" (closed by E64's fix); its scene is a regression.
- Found on the way (I7): an upload whose read the disk refused read its
  folder and was planned again for ever (`exec::not_there`).
- The held-folder principle: checked for both kinds, one fault fixed (a
  `mount_place_taken` folder was listed twice; the mount's root now waits
  for it unlisted, and the core's I10 judge counts it covered).
- The ruling on a removed share's folder: Hearth's move of a home item into
  it splits the entry off and gives the device's picture back to home.
- The ruling on seed 46119: a mount whose root is held off by a name
  clash is not synced here; Hearth's move of a home item into it splits
  the entry off like a removed share's, so an unsent edit goes up new in
  home. Found with it: a mount's root whose exact place a staying item
  holds waited for it and was listed `Stuck` as a fault; it is now the
  listed `name_clash`.
- Found by the benchmark: a754a2d's removal of a node's approved
  mass-change items, written with every finished operation, was scoped
  to everything, so each finished operation cost a flush (5,131 flushes
  became 10,180 on a first sync of 5,000 files). It is about its node
  (`Write::about`); regression in engine/durable.rs.

Every seed of the round, E63 to E74, replays "ok" on the simulator with
this core (a scratch copy of sim-fix 849c099 with this core and store).

Proof at this commit's code (the bench machine, through `the bench runner`):

- core: 568 tests (lib) and the whole package pass;
- properties at PROPTEST_CASES=20000 (release): 33 pass (the one fault
  they found this round, 94c6721, fixed with its shrunk case kept);
- store: the 21 contract tests at STORE_SEEDS=2000 and the crash test:
  pass;
- clippy workspace-wide, all targets, -D warnings: clean; fmt --check:
  clean.

Mutants (core25-out/mut: the fifth reviewer's list and one or more per fix
of every round since, 59 and N-E73; each the whole core library suite on
the bench machine; at da7698a, and N-E58, N-E62b, N-E72, N-E72b, N-E73 again at the
head after the later fixes touched them):

| mutant | result | the first test that kills it |
| --- | --- | --- |
| X1, X3, D15, V11, V9, R-G11a, R-E52a, R-R44d, R-W1, R-W2 | survive | the earlier equivalence claims, unchanged |
| N-E55 | survives | equivalent at settled points: the reason is at the code (remote_sync.rs, `mount_left`) |
| N-E62b | survives | its scene meets the case and passes either way: the reason is at the code (exec.rs, `take_in_entry`) |
| N-E56 | killed | n_e56_a_mounts_folder_noted_gone_is_made_again_after_a_replaced_root |
| N-E65 | killed | timeline tests, e65_* |
| N-E66 | killed | e66_after_a_restore_hearths_file_under_an_edit_in_a_read_only_share_is_downloaded |
| N-E71 | killed | e71_a_folder_moved_then_deleted_before_a_restore_is_not_made_on_hearth |
| N-E72, N-E57d | killed | e72_a_folder_kept_for_a_denied_item_is_joined_with_the_folder_hearth_makes_at_its_name |
| N-E72b | killed | e72_an_unchanged_denied_item_keeps_hearths_delete |
| N-E73 | killed | e73_a_file_deleted_and_made_again_under_its_old_number_is_sent |
| N-HA | killed | review4_g4_q1_an_item_linked_or_with_a_base_is_not_adopted |
| N-HB | killed | held_b_a_home_file_moved_into_a_removed_share_leaves_the_device |
| the flush scope (`DelApprovedMassCounted` wide again) | killed | an_operations_end_holds_back_only_its_own_items_calls (and the benchmark's flush count) |
| 46119 (either half: the root's clash or `root_held_off`) | killed | ruling_46119_an_unsent_edit_of_a_file_moved_into_a_clashing_mount_goes_up_in_home (failed before both halves; each half alone not run as a mutant) |
| every other mutant of the list | killed | as in the entry below |

Speed (docs/performance.md, 2026-12-04): `engine_first_sync`, 5,000
files, the database on disk, b520032 against this head on the bench machine,
seven alternating rounds, median ms a file (range). The first run at
94c6721 found a flush a finished operation (10,180 flushes for 5,131),
fixed here; with it the flushes are b520032's exactly (5,131 at 1,000
in flight, 6,052 at 50).

| in flight | b520032 | head | flushes |
| --- | --- | --- | --- |
| 1,000 | 10.11 (8.08 to 11.46), 6 runs | 8.78 (7.49 to 13.02) | 5,131 both |
| 50 | 5.50 (4.31 to 8.49) | 8.25 (4.31 to 10.24) | 6,052 both |

The bench machine's load was 12 to 17 through most of it. At 50 in flight on disk
the head was slower in five pairs of seven; with the database in memory
(the engine's own work, five alternating pairs) the two are level, 0.91
(0.84 to 1.08) against 0.92 (0.90 to 0.98) ms a file. The on-disk gap at
50 is not isolated; nothing in the round adds a write or a flush there.

Open, for the next author:

- The scratch simulator tree used for replays is not this repository's
  (crates/sim is not this author's); the seeds' status lines are for the
  simulator's owner to update.
- Not handled (from the entry below, unchanged): a mount's folder deleted
  while another mount's folder is inside it.

## 2026-12-03 (later): ready for the delta review (core-fix, after b520032; code head a089e9d)

Built against the contract at Hearth 904d7d83 (contract (s), the
`CONTRACT` pin). Every commit after b520032 is for the delta review:

- dc80642, 49b022a, 8ba5f29, eb16a19, 27836a2, aa0c832, 9a9180f,
  1c82f71, 571ab28: the fifth review answered (H1 to H11), the NTFS
  ruling, E58 (the entry of 2026-12-02 below).
- 06996ef, 652eb95, a754a2d, ab5b11e, 74376cd, b0e8897, b144a68, baa8ec9,
  41f686c: E54 to E61 and E10, contract (s) pinned (the entry of
  2026-12-03 below).
- 105496d: E62 (I3), E68 (I6, I1), E67.
- ae30e59: E69 (I1, the lead's ruling on R52).
- a90576d: E64 (I10).
- 1c60a58: E70 (I3) and the lead's ruling on a mount's folder deleted on
  the device.
- e57ad18: the lead's ruling on a mount's folder moved or renamed on the
  device; the ruling on an encrypted top folder at a refused path, checked.
- a370f1f: formatting, a clippy assert.
- a089e9d: E74.
- this commit: progress, performance.

Each fix, at its root (regressions in `tests/e62_e69.rs`; decisions.md
has each in full):

- E62: an entry with no parent in an answer or refusal is a mount's root
  and that mount's (`mount_of_answer`); Hearth's 409 `exists` to a creation
  journalled before the mount was known names the share's root, which was
  taken in as a home entry with no place and planned for ever. A
  parentless entry of a mount not yet known is not taken in. Regressions:
  the journalled creation (no repeat of `make_folder`), and a first sync
  with no database.
- E68: `MkdirLocal` waits for the root check, as a download does; a folder
  made in a replaced root was recorded synced and, the real root back,
  deleted on Hearth.
- E67: a file found under a known file id at a new place is that file when
  its birth time is unchanged (3.4 rule 3, as E36 for folders; for the
  lead: the plan's text names birth time for folders only); an edit and a
  rename made unseen, against a web rename, is cell C then upload, not a
  new file and Hearth's deleted. `held_elsewhere` pairs by the same rule.
  The reuse half has its regression (a new birth time on a reused inode).
- E69: R52 without exception for a replace without versions, a delete
  without trash and every `deleted` removal; a current file holding the
  content counts only for E61's case (`trashed`, no versions), and where
  Hearth reported no removal (a folder no longer synced; an entry split
  off under an ignored name, noted in memory, `Engine::split_off`, a
  restart sending the file to the computer's trash instead). Regressions
  for each R52 case with a copy on Hearth, and E61's case.
- E64: a place listing (`name_clash`, `name_not_holdable`) ends when the
  planner decides a wait with no such note.
- E70 and the ruling on a deleted mount folder: rule 2 of the scan never
  makes a folder the person made the folder of a mount this device synced
  (one with a base; after a lost database rule 2 stands, Q1, R-G11a's
  scene); the mount's folder lets go of the name and stays missing,
  durably (`Planner::root_absent`: base and no picture), so nothing of it
  reads as deleted and it is not made again; anything at its place is the
  person's, `mount_place_taken`; Hearth moving the mount plans the item at
  the old place again, which goes up into home. Regressions: E70 writable
  and read-only, points 1 to 3, a restart, a file at the place.
- The ruling on a mount's folder moved or renamed on the device: never
  sent, never moved back; one listing on the folder where it is (`refused`,
  "mount_root, other_name:<Hearth's place>"; for the lead, decisions.md);
  contents sync by identity both ways; back at its place nothing is sent
  and the listing ends; moved into another mount's folder it stays its
  mount's; R6 where it is when the share leaves.
- The ruling on an encrypted top folder at a refused path: the engine
  already listed it once, by the refusal that decided; regression added.
- E74: an upload whose abort Hearth answered (not given up for a refusal)
  is settled as a write whose answer was lost (8.5) after a feed round, so
  a join that landed before the abort is the device's own content and the
  newer edit goes up as its next version, no conflict copy. The test kit's
  abort can meet a join making the file visible (`join_lands_on_abort`).
- The lead's clippy note (plan_pass.rs:705): fixed in 41f686c
  (`map_or_else`); clippy is clean as CI runs it, workspace-wide too.

Proof at a089e9d (core24-out/proof.sh, logs beside it):

- core: 541 tests pass (lib), the whole package's tests pass (542 with
  this commit's R1 regression, a test only);
- properties at PROPTEST_CASES=20000 (release): all 32 pass, 135 s;
- store: 21 contract tests with STORE_SEEDS=2000, the killed-writer
  crash test (`a_killed_writer_leaves_whole_batches_only`) and the rest
  pass;
- `cargo fmt --all --check`, and `cargo clippy --workspace --all-targets
  --locked -- -D warnings` (and per crate, core and store): clean.

Mutants (core24-out/mut: the fifth reviewer's list brought to this head,
R-G13 dropped as its flag is gone, R-G11c and R44's on their new lines,
and one or more per fix of the last two rounds; each the whole core
library suite at a089e9d, 541 tests; BASE passes clean):

| mutant | result | the first test that kills it |
| --- | --- | --- |
| X1, X3, D15, V11, V9 | survive | the author's equivalence claims, as before |
| R-G1a, R-G1b | killed | review5_h2_g1_* |
| R-G5a, R-G5b, R-G9a | killed | review4_g5_quota_and_scan_refusals_* |
| R-G9b | killed | review5_h2_g9_a_listing_from_the_future_is_due_at_a_start |
| R-G11a, R-E52a, R-R44d | survive | equivalent, as decisions.md says |
| R-G11b, R-G11c | killed | review4_g11_* |
| R-G12a, G12u | killed | review5_h1_one_read_moves_a_listing_with_the_deepest_folder |
| R-R44a, R-R44b, R-R44c, R-R44f | killed | review5_h3_* |
| R-R44e | killed | r44_a_kept_folder_becomes_a_folder_hearth_moved_onto_its_name |
| R-W1 | survives | as in the reviewer's run |
| R-W2 | survives | killed in the reviewer's run by a property regression; not here (below) |
| V2 | killed | review4_g2_an_upload_waits_for_a_batch_about_a_name_a_base_holds |
| N-E54, N-E57, N-E58, N-E59, N-E60, N-E61, N-E10 | killed | each its own e54_e61 regression |
| N-E55, N-E56 | survive | below |
| N-E62 | killed | e62_a_folder_of_the_persons_own_at_a_mounts_place_is_not_sent_into_it |
| N-E62b | survives | below |
| N-E64, N-E67, N-E67r, N-E68, N-E70, N-E74 | killed | each its own e62_e69 regression |
| N-E69, N-E69s | killed | e69_*, and e34_a_file_renamed_into_an_ignored_name_is_not_trashed |
| N-E74b | killed | r26_a_confirmed_replaced_root_aborts_an_open_upload_session |
| N-R2, N-R3a, N-R3b, N-R3c | killed | the ruling_* regressions |

Survivors to look at (not settled in this round):

- N-E55 (no listing removed when a share leaves) and N-E56 (the scans'
  note of missing mount folders not cleared on a confirmed replaced root)
  survive: E55's and E56's regressions pass without those lines. Likely
  made redundant by this round's durable hold (`Planner::root_absent`,
  which reads the base, and the scan dropping a found folder from
  `absent_roots`), but not proven; a scene that needs each line, or its
  removal, is for the next author.
- N-E62b (a parentless entry of a mount not yet known is not taken in):
  no scene has a refusal naming a mount's root before the mounts answer
  brought the mount.
- R-W2 (the witness's base place compared under any depth): the property
  regression that killed it in the reviewer's run passes with it here.

Speed: not measured on the bench machine, which was over its disk cap (87 GB of
80) and refused the job; it was not run on this server instead
(docs/performance.md, 2026-12-03, says what of this round the benchmark
would exercise: chiefly one marker read per folder made, E68).

Open, for the next author (the lead's faults of 2026-12-03, seeds in
sim-fix-out/runs11/cls/seeds/; each needs a root fix and a named
regression):

- E63: an edit whose entry the web renamed to a name the device cannot
  hold (CON), then deleted by another device, stays `name_not_holdable`
  and is never sent (row B: the edit wins).
- E66: after a restore, Hearth's file at the place of the person's edit in
  a read-only share is never downloaded nor listed.
- E65: a download read back altered once is never tried again after the
  device's clock goes back three years (retry timing must survive it).
- E72: a folder kept for a denied item (`holds_listed`) is not joined with
  the folder another device makes at its name (R44's join, as widened).
- E71: after a restore, a folder moved then deleted on the device is made
  on Hearth at its new place and never on the device (I8).
- E73: a file deleted and made again at a name a swap filled, after a
  cursor expiry, is listed `name_clash` and `stuck` and never sent.
- The lead's principle on a move into a folder held out of sync
  (`e2ee_required` or `mount_place_taken`): the folder's one listing covers
  the move, a parent delete held by it and Hearth-only items below the
  old place; once freed, moves go first, then held deletes. To confirm
  with tests and record.
- The seeds of this round replayed on the simulator with this core (not
  done here: crates/sim is not this author's).
- Not handled (found by reading, no test): a mount's folder deleted on
  the device while another mount's folder is inside it, and a folder of
  the person's made at its place. The scan's freed-name step (scan.rs, E70)
  cannot remove the outer folder's picture while the inner one keeps its
  own, so the new folder's row would meet the name held, and the read's
  batch would fail the store's constraint. Rare (a mount placed inside
  another's folder); to fix with a scene first.

## 2026-12-03: E54 to E61 and E10 fixed, contract (s) pinned; E62, two rulings and the proof round left (core-fix, after 571ab28)

Built against the contract at Hearth 904d7d83 (contract (s)), now the
`CONTRACT` pin. The commits after 571ab28, each a root fix with named
regressions (most in `tests/e54_e61.rs`):

- 06996ef: E61 (I1). A `trashed` removal on a mount without versions goes
  to the computer's trash unless a current file on Hearth holds the very
  content (R52 widened, decisions.md).
- 652eb95: E58's folder guard now has a scene that kills it
  (`e58_a_folder_is_not_deleted_whole_over_files_not_yet_sent`, home's quota
  full so the uploads wait).
- a754a2d, b0e8897: E59 and MQ12. An approval carries its items only for
  the change approved, and only until an operation of their node is done.
  Items now record the kind of operation they were counted for (schema
  14: `mass_counted.approved`, `mass_counted.kind`, `tree::MassItem`).
  Within one count a file counts once (the lead's ruling). The full seed
  (quick 20119) replays "ok" on a scratch simulator tree with this core.
  The public store trait changed (`Store::mass_counted` returns
  `Option<MassItem>`, `Write::PutMassCounted` takes an `OpKind`, and
  `ApproveMassCounted` and `DelApprovedMassCounted` are new). For the
  simulator's owner: crates/sim/src/store.rs line 394 must return
  `StoreResult<Option<hearth_sync_core::tree::MassItem>>`, and until it
  does, the workspace does not build.
- ab5b11e: E60. A folder read is a hint for a child folder whose read was
  refused.
- 74376cd: E57 (I7). An upload whose read meets nothing reads its folder
  before it is planned again.
- b0e8897: E56. Confirming a replaced root forgets the old disk's pictures
  even before the mounts are read (the root node comes from
  `MetaKey::RootNode`). It also forgets the scans' notes in memory, so
  every mount's folder, read-only and writable, is made again.
- b144a68: E55, no listing of a mount outlives it where nothing of it is
  on disk. E54, an item at the place of a mount not synced here is listed
  `NotSelected` (3.13), never `Stuck`, both never allowed and after a lost
  database.
- baa8ec9: E10. A folder the web renames into an ignored name leaves the
  device: splitting its entry plans its entries on Hearth again. An edit
  on the device present when the rename arrives goes up under the old
  place. An edit sent before the device learns of the rename goes to the
  entry wherever the web put it, as for any move on the web. Contract (s)
  is pinned, and the test kit's restore minute is stated as UTC.
- this commit: clippy (`map_or_else`, a test assert), progress and decisions. Proof at this head: core 521 tests pass; store 21 contract tests and its other suites pass; clippy -D warnings and fmt --check clean for core and store (the workspace waits on the simulator store wrapper above).

Checked, nothing to change: Q1 compares exact NFC paths, and a case-only
difference after a lost database is `mount_place_taken`
(`delta_review::review_q1_names_are_compared_exactly`, MACOS and WINDOWS
rules).

Open, for the next author (state at this commit):

- E62 (I3, first in line). Draft regressions are kept in
  core23-out/e62_tests.rs. On a first sync with no database the person's
  `Team` is listed `mount_place_taken` and nothing goes up (passes). With
  home synced first and the device then offline, the `mkdir Team` that was
  planned before the mounts answer brought the team mount is answered
  409, and the engine loops: `make_folder`, `mounts`, `tree`, `changes`,
  `make_folder`, and so on, while the folder is listed `mount_place_taken`.
  The journalled `MkdirRemote` is not dropped when the planner lists its
  node. Fix that at the root, then check the simulator's upload into the
  mount (quick 129, 31, 159).
- The lead's ruling on a mount's folder moved or renamed on the device
  (R10 pattern). Today `plan_mount_root` moves it back (`move_local`). A
  draft that lists it `other_name` and leaves it where the person put it
  is kept in core23-out/mount_root_move.rs. It is untested, and Hearth's
  `mount_root` listing at the mount's place is not built.
- The lead's ruling on a mount's folder deleted on the device (four
  points): not yet checked by tests. Point 3, the mount moved by Hearth
  after the person's removal, especially.
- The lead's ruling on a top folder under the encryption policy at a
  refused path (one listing, by the refusal that decided): not yet
  checked.
- The round's end, none of it done: the reviewer's 27 mutants updated and
  rerun with new ones for each fix; properties at PROPTEST_CASES=20000;
  the store suite with its crash test (the store tests pass, run without
  the crash test's long mode); the bench machine benchmark of b520032 against the
  head; the "ready for the delta review" entry.

## 2026-12-02: the fifth review answered; E58 and the NTFS ruling; E10, E54 to E57 open (core-fix, after b520032)

The review of b520032 (review-core5 550c8ce,
docs/reviews/2026-12-01-core-delta.md), H1 to H11, answered; the lead's
NTFS ruling built; E58 fixed. Built against the contract at cf74324b;
contract (r) (Hearth 48b8c555, docs only) is met, but the pin waits for
contract (s), as the lead asked. The commits after b520032:

- dc80642: H10, 42a6c86's flag removed (Q1's marker read every pass).
- 49b022a: H8, watch.rs's opening text gives `hash_unknown` as 409.
- 8ba5f29: H1, listings by path (below).
- eb16a19: H5, every node of a dropped operation planned again; and H11,
  plan/mod.rs's opening text on R44 widened.
- 27836a2: H2 and H3 (below); the test kit's restore takes contract (r)'s
  restored name.
- aa0c832: the NTFS ruling, and the in-use loop it found.
- 9a9180f: E58.
- 1c82f71: clippy and formatting.
- this commit: progress and decisions.

Each H (the reviewer's scenes are kept, renamed `review5_*`, in
`tests/delta_review5.rs`, with the author's):

- H1: one read moves each listing with the deepest moved folder over it
  (`review5_h1_one_read_moves_a_listing_with_the_deepest_folder`), and a
  folder read drops what is listed below a name it no longer holds as a
  folder (`review5_h1_a_listing_inside_a_removed_folder_goes`, a folder
  removed with a link two levels down, which stayed listed for good
  before). The reviewer's S1, S1c and S1d pass; S1b (hint on the root
  only, the folder `x` not told, against the hint contract of scan.rs)
  is kept, checking that nothing is listed below `e/` and that the full
  rescan lists `x/c/link`. A move into another folder kills R-G12a.
- H2: `review5_h2_g1_a_locks_end_goes_with_the_resync` (R-G1a),
  `..._a_count_of_failed_hashes_goes_with_the_resync` (an upload damaged
  twice, then a restore: never listed), `..._the_reason_after_an_abort_
  goes_with_the_resync` (R-G1b: a finish refused 503 `scan_unavailable`,
  the abort's first try failing, a restore between),
  `review5_h2_g9_a_listing_from_the_future_is_due_at_a_start` (R-G9b).
  R-E52a and R-G11a are equivalent (decisions.md); the scenes the
  reviewer asked for are kept. Not given a scene of its own: a move
  refused for rights, a circle's step-aside choice, its refusal and the
  wait for an echo (each removed alone was not run; the grouped mutants
  are caught).
- H3: the changed-item branch matters (R-R44a): an edit in the moved
  folder goes up as the entry's next version, with no conflict copy
  (`review5_h3_an_edit_in_the_moved_folder_goes_up_as_its_next_version`).
  R-R44b's check matters too: an item the person moved in keeps their
  move (`..._an_item_moved_into_the_folder_keeps_the_persons_move`). R-R44f
  showed the folder rule left a subfolder's ignored items behind, listed,
  for good: folders now follow by a move, whole
  (`..._a_folder_inside_follows_whole_with_its_ignored_items`); a change
  of the lead's R44 text, for the lead to confirm (decisions.md).
  R-R44d is equivalent, said at the code.
- H4, H7: notes; nothing to change.
- H5: `review5_h5_a_circle_dropped_by_a_hold_is_planned_again_whole` (the
  web moves a member of a planned circle; with the old marking `b.txt`
  never moved).
- H6, H9: answered in decisions.md.
- H8, H10, H11: as above.

The NTFS ruling: `in_use::in_use_a_folder_holding_an_open_file_waits_to_
move_and_is_never_forced`. It looped for ever before the fix in
`Fail::rescan` (a refused in-use step asked for a read of its folder,
which planned it again at once).

E58: `e58_a_file_moved_out_of_a_remote_mount_goes_up_before_its_delete`
(a power cut after each of the first 40 steps; Hearth holds the bytes
after every step), `e58_a_folder_moved_out_...` and
`e58_a_file_moved_into_a_remote_mount_...`. Mutant checks: the file
wait off fails all three; the folder guard (no one-request delete over a
moved file not sent) off fails none, since in these scenes the folder is
planned before its files are split. The guard is kept for the order
where they are split first; a scene that forces that order is still to
write.

Checked by reading, as the lead asked: Q1 lists a share's folder that
holds any item the mount lacks, an extra empty folder included
(`same_as_on_hearth` compares folders as folders, both ways down); and
an item waiting with an `e2ee_required` folder has no shield from
Hearth's own deletes: the only rule of (q) in the planner is the
folder's own `NotReady` (`mkdir_remote`), and the waiting item is
decided by the ordinary rows of 3.5.

Proof at 1c82f71: core 503 tests pass; store 21 with the crash test
(`a_killed_writer_leaves_whole_batches_only`) and the SQLite engine run;
`cargo fmt --all --check` and `cargo clippy --workspace --all-targets
--locked -- -D warnings` clean; properties at PROPTEST_CASES=20000:
all 32 pass (release, 120 s).

Not done in this round, by the lead's plan change: the reviewer's 27
mutants rerun and the bench machine benchmark. The next author runs both once,
at the end of the round. The mutant runner and a copy of the reviewer's
list stay in review-core5-out/mut (mutants.py). After this round R-G13
cannot apply (the flag is gone), and R-R44a, b, d and f are on the new
lines.

Open, for the next author (the lead's faults of 2026-12-02; seeds in
sim-fix-out/runs11/cls/seeds/):

- E54: a local folder at an "ask" mount not allowed is listed `Stuck`
  instead of `NotSelected` (3.13), also after a lost database.
- E10: a synced folder the web renames to a name this device ignores is
  listed `Stuck` for good (R21 part 2: a delete on Hearth for this
  device; include a folder holding a device-side edit).
- E55: a share whose folder the person deleted stays listed
  `MountRootMissing` after the share leaves; no mount-scoped listing may
  outlive its mount.
- E56: after a confirmed replaced root (R5), a share's folder is never
  made again (read-only and writable shares).
- E57: an upload of a file moved unseen (NFS) is planned and dropped for
  ever.
- The CONTRACT pin to contract (s), when the lead sends its commit.

## 2026-12-01: sim-fix ready for review, the final set on c1d5d2d (sim-fix)

Head: the commit that adds this entry; the set was run on c1d5d2d, which
merges core-fix b520032 (ready; its code 42a6c86) and model-fix feaf097
(ready). Contract: Hearth cf74324b, through (q), as `CONTRACT` (moved
with the engine's merge). Every figure below is on that one commit.

- Named: 0 of 487 failing, nothing listed. The model judged 449 runs
  (no words for 38). Numbered faults: 339 armed, 339 happened.
- Quick: 0 of 200 failing, nothing listed. 123,643 engine steps. The
  model judged 118 runs (no words for 82).
- Determinism: 30 seeds run twice, none differed.
- Database cuts (`fault db-cut`, every power cut through
  `MemStore::lose_unsynced`): cuts that took batches from the database,
  named 31 in 31 runs, quick 7 in 7. No call crossed the durability
  boundary (the world's I11 at every disk call and request).
- The full mutation check, every copy made from c1d5d2d
  (runs/mutants-c1d5d2d.log in the simulator's output folder): the
  unmutated engine NOT CAUGHT; all 18 mutants CAUGHT AS MEANT, the three
  of the durability boundary among them.
- The simulator's tests: all pass (lib 133, archive, corpus,
  determinism, judges). Clippy with -D warnings: clean. fmt: clean.

What this sitting built, each with its tests (the entries below have
the detail):
- Speed change 2 in the simulator: `SimStore` passes the new reads,
  `apply_unsynced` and `sync` through. Every power cut cuts the database
  to a suffix of its unsynced batches. `fault db-cut` is the window cut,
  with `world/db-cut/`. `BoundaryWatch` judges the lead's grouping rule
  at every call.
- Contract (o) whole: a restore onto a mount's name takes its restored
  name; copy and upload onto a mount's name are `exists`; 9.5 `replace`;
  `admin mount-move`; the web's rename of a mount's top.
- Contracts (p) and (q): the policy, the refusal, the policy item in the
  home feed only, the e2ee_required listing, and rule 10's retry judged
  by the world's I7.
- The rulings Q1 to Q3 and R-E2EE-MOVE, and the place check end to end
  (`world/place-taken/`).
- The model's third-review trace (`MountView::id`, its new words) and
  `ShareTopRename`.
- tools/mutants.py: pinned to its starting commit; three new mutants;
  failures show their output.

Found and closed this sitting: E50, E51, E52, E53 (engine); MR-E2EE-MOVE
and R21 (model); MQ3 and MR16 (this simulator's, fixed here); and the
simulator's own faults listed in docs/sim-findings.md.

For the merge (the lead's): the independent review of the whole diff;
the Hearth repository's docs/todo.md and roadmap state line (not changed
from here).

## 2026-12-01: every list empty; the full mutation check whole on 14ea990; waiting for the ready heads (sim-fix)

Engine: core-fix 3c8c547 (merged at 34086b1). Model: model-fix 914c1b5.
Contract: cf74324b, through (q). Not yet the final set: engine author
21's "ready" entry and the model's are still to come.

1. Lists: known-failures.txt and quick-expected.txt are empty. Since the
   last entry: E52 and E53 fixed on core-fix 32cc9dc; MR-E2EE-MOVE fixed
   on model-fix 8a37b8e; R21 fixed on model-fix 26f1ec1; MQ3 closed here
   (the owner's rename of a shared top told to the model as
   `ShareTopRename`); MR16 was this simulator's adapter (a name_refused
   reason judged on the device's NFD name, not the NFC name Hearth
   judges), fixed with `model::tests::a_refused_names_reason_is_its_nfc_names`.
2. The sets on 14ea990 and again on 34086b1: named 0 of 487, quick 0 of
   200, determinism 30
   seeds, none differed; database cuts that took batches: named 20 in 20
   runs, quick 7 in 7.
3. The full mutation check on 14ea990 (tools/mutants.py, every copy from
   that commit; runs/mutants-14ea990.log in the simulator's output
   folder): the unmutated engine NOT CAUGHT; all 18 mutants CAUGHT AS
   MEANT, among them `not-durable-before-outside`,
   `transfer-ahead-of-everything` and `transfer-ignores-places` (by the
   world's I11 and R53; the last is reached by quick seed 27 and the R53
   swaps, not by `world/place-taken/`, whose places the engine's rule
   already keeps).
4. core-fix 3c8c547 counts a pending base's place exactly in the store's
   witness, which the watch uses. Checked against I11: a folder made
   again at a removed node's name is another node, whose calls depend on
   none of the old node's rows. The database cuts test it from outside.

Next: on the ready heads, the final set on one commit: named, quick,
determinism, the full mutation check, the simulator's tests, clippy.

## 2026-11-30: core-fix 27a47df merged, contract (q) in the simulated Hearth, (o) as the live server answers (sim-fix)

Built against the contract at Hearth cf74324b (through (q)), which the
merged core-fix also pins in `CONTRACT`. Engine: core-fix 27a47df.
Model: model-fix 44043fa.

1. Contract (q): the `policy` item in the person's own home mount feed
   only, at the home storage's next number, made only when `admin
   e2ee-required` changes the value; hello offers `policy-events`; a
   server test. The world's I7 holds a device to 6.6 rule 10 (a refused
   folder is sent again at most once per item or later listing of home,
   never without one), with its sabotage test. The listing kind is
   `e2ee_required` (the engine's, the lead's ruling); `refused` no longer
   counts there.
2. Scenarios `world/e2ee-required/` (the lead's list): lifted, then
   synced after the item; set again before the device reads, no repeat; a
   listing of home retries once; `the-policy-lifted-cut-1` to `-5` (the
   database cut around the item; a sixth commit never comes). All pass.
3. Contract (o) as the live server (Hearth 7a2af5b1) answers: a copy and
   an upload (start and finish) onto a mount's name are 409 `exists`
   naming the mount's root. 9.5 `replace` is in the simulated Hearth for
   its own tests: onto a mount's top it is 403 `mount_root`. The
   simulator had no old answers there. It moves a mount off a home name at
   Hearth's restart, where the live server does it at the next mounts
   read; the contract does not say when.

Next: engine author 19's head on core-fix (the delta review's findings),
then the model's commit; the final set and the full mutation run on
that head.

## 2026-11-29, later: core-fix 8b843f3 merged, rulings Q1 to Q3, E51; the encryption policy exact (sim-fix)

Engine: core-fix 8b843f3. Model: model-fix 44043fa.

1. Scenarios for the lead's rulings Q1 to Q3: `rulings/q1-*` (three),
   `rulings/q2-*` (apfs, ntfs), `rulings/q3-*`. Q1 and Q2 pass. Q3 finds
   E51 (engine): the files below a departed share's old folder are listed
   not_selected. It is listed and sent. The simulator's own fault, fixed:
   a departed place stays one after its mount returns elsewhere
   (`Hearth::is_departed_mount_path`).
2. Contract (p), as the lead ruled: the web refuses the plain top folder
   too (`Hearth::web_mkdir`). The refused folder is listed once, as the
   folder: a listing below such a folder is untrue (the listing judge).
   The scenario also asks that its contents never reach Hearth and that
   no create is sent in the next round.
3. The sets on 4ee8fb3: named 4 of 476 failing, all listed (MR16, R21,
   MQ3, E51); quick 0 of 200; determinism 30 seeds, none differed. Power
   cuts that took batches: named 26 in 26 runs, quick 7 in 7.
4. tools/mutants.py makes every copy from the commit the run started on,
   and a run that fails shows its output and exit status. A commit made
   during the run on d57db61 had made every later mutant fail to run. The
   new mutant `transfer-ignores-places` is for the place check.

Waits for: (q)'s "policy changed" event; E51's fix; the model's coming
changes (`MountView::id`, `admin mount-move`, the fifth stream). The
final set and the full mutation run go on the head that has them.

## 2026-11-29, late: contract (p) in the simulated Hearth, an organisation's encryption policy (sim-fix)

Built from docs/sync-api.md changelog (p) (Hearth 4a7f1208) alone;
`CONTRACT` not moved. Under `admin e2ee-required on`, `POST
/sync/folders` directly in the person's home root is 403
`e2ee_required` and makes nothing. A folder inside another, at a share's
top, or moved to the top is not refused (`Hearth::e2ee_required`;
`hearth::tests::e2ee_required_refuses_only_a_plain_folder_in_homes_root`).
The listing judge takes `refused` there as true (`Hearth::e2ee_refuses`).
The model has no words for the policy.

Scenarios `world/e2ee-required/`:
- `a-plain-top-folder-is-refused-and-kept`: the folder is kept on Lap and
  listed `Refused` (I10); no mkdir is sent in the next round, which
  settles (I7); the file and the inner folder beside it reach Hearth and
  Desk.
- `a-folder-in-a-share-or-moved-to-the-top-is-not-refused`.

Both pass on the engine of core-fix 83a65b1, which lists any 403 as
`Refused`. When the engine author's side lands, they are replayed, and
the listing's kind follows it if it changes.

## 2026-11-29, night: core-fix 8be9cba merged (grouped flushes); the watch judges the ruled rule; the mutants brought up to the engine (sim-fix)

Engine: core-fix 8be9cba. Model: model-fix 635ae82. Contract (o) in
the simulated Hearth; `CONTRACT` not moved.

1. core-fix merged to 8be9cba: one flush for many transfers, as the lead
   ruled (a call is made with its own intent rows and every row its
   recovery reads durable).
2. The watch (`BoundaryWatch`) judges exactly that rule. The simulator
   describes every call itself, from its own disk and its own Hearth,
   and asks the store's witness (`allows_disk`, `allows_hearth`; it
   reads only the store's rows). For a disk call that is the paths it
   names (compared as the volume compares names), whether it changes the
   disk, and whether it moves or removes a folder. For a request it is
   the entries, with every folder above them, and the places it writes
   at. An upload session's requests name the session's target, kept from
   its start. Checked against the plan's I11, the rule says the next
   start must find a state some recovery expects. The sim does not take
   that on the engine's word: the `db-cut` family and the generated cuts
   test it, since what they take is judged by I1 to I5, I8 and the
   model.
3. The sets on this tree: named 3 of 460 failing, all listed (MR16, R21,
   MQ3); quick 0 of 200; determinism 30 seeds, none differed; no call
   crossed the boundary. Power cuts that took batches from the database:
   named 20 in 20 runs, quick 7 in 7 (was 16 and 2 before the grouping:
   the window is wider).
4. tools/mutants.py: four mutants had gone stale with the engine's
   `self.outside(env)` (blind-retry-after-412, no-fsync-before-swap,
   unlink-instead-of-trash, keep-a-copy). They now match the code as it
   stands. `not-durable-before-outside` now removes `outside`'s flush.
   The new `transfer-ahead-of-everything` lets a transfer go ahead of
   every pending batch, ignoring its footprint.

## 2026-11-29, evening: core-fix 0a9dc8f merged (E50 passes); the database cut inside the window; the boundary judged at every call (sim-fix)

Built against contract (o) at Hearth f6fb4f35 in the simulated Hearth;
`CONTRACT` not moved here (the lead moves it at the merge). Engine:
core-fix 0a9dc8f. Model: model-fix 635ae82.

1. core-fix merged to 0a9dc8f (contract (o)'s tests, E50).
   `world/c2-a-mount-on-a-home-name-is-moved-off-it` passes; E50 is off
   known-failures.txt and marked fixed.
2. `fault db-cut <n>`: the power is cut just after the engine's n-th
   commit that is not yet durable (`apply_unsynced`), before its `sync`
   (`SimStore::cut_after_commit`, played as `Death::PowerCut`). A cut at a
   disk call never meets that window while the engine keeps its boundary
   (every cut the corpus made found all its batches durable). The
   generator draws it for half of its database faults, from a stream of
   its own (`generate:db-cut`), so no other draw moved. Family
   `world/db-cut/after-commit-<n>` (n 1 to 12, 14 to 20 by 2): a settle
   that downloads, uploads, edits, renames and deletes, cut at each commit;
   every cut lost at least one batch, and every content ends where the
   people put it, on both sides, by both judges.
3. The durability boundary judged at every call, cut or not
   (`BoundaryWatch`): the store's witness (`MemStore::witness`) is asked
   at every disk call and request; a call while a batch waits, other than
   a download's step on its own temporary file or its read, is the
   world's I11. The sets print the cuts that took batches and their runs.
   The mutant `not-durable-before-outside` was CAUGHT OTHERWISE on 0830900
   (one scenario, by the model's I10), before this watch; it is run again
   with the full check.
4. tools/__pycache__ untracked and ignored (it was committed once).

The three sets on 802008a: named 3 of 460 failing, all listed (MR16,
R21, MQ3); quick 0 of 200; determinism 30 seeds, none differed. Power
cuts that took batches from the database: named 16 in 16 runs (the
db-cut family), quick 2 in 2 runs. No call crossed the boundary.

Next: engine author 18's grouped flushes; the watch then judges the
ruled rule (each outside call's own intent row and what its recovery
needs durable before the call), checked against the plan's I11, not
the engine's wording; the final sets when both branches are ready.

## 2026-11-29, afternoon: core-fix 279fb1b merged, the database's power cut, a restore onto a mount's name (sim-fix)

Built against contract (m) at Hearth 8cf3ad8e with changelog (o) (Hearth
f6fb4f35) in the simulated Hearth, now whole; `CONTRACT` not moved.
Engine: core-fix 279fb1b. Model: model-fix 735ee60.

The three sets on this tree: named 4 of 444 failing, all listed (MR16,
R21, MQ3, E50); quick 0 of 200; determinism 30 seeds, none differed.

1. core-fix merged to 279fb1b (speed change 2). `SimStore` passes
   through `ops_of_node`, `swaps_holding`, `earliest_retry_after`,
   `apply_unsynced` and `sync`; a dead process neither commits nor
   syncs. Every power cut (at a disk call, or inside a commit) now cuts
   the database too: of the batches applied since the last `sync` a
   random number survive, oldest first, the rest are lost
   (`SimStore::power_cut` on `MemStore::lose_unsynced`); nothing is
   drawn when none waits, so the seeds draw as before. Tests
   `store::tests::a_power_cut_loses_a_suffix_of_what_was_not_synced`,
   `a_dead_process_neither_commits_nor_syncs`. What a lost batch leaves
   is judged by I1, I2, I3 and I11 as any other cut. In every cut the
   corpus and 31 probes (power cuts during a download, database cuts at
   every write 0 to 30 of a mixed settle) made, the engine had made all
   its batches durable: the boundary holds where the simulator looks.
2. Contract (o)'s last item: a web restore onto a mount's name takes its
   "restored" name beside the mount ("Team (restored)", then
   "Team (restored 2)"; the contract names the rule, not the form), its
   id and all it held kept; onto an entry's name it is still refused.
   `hearth::tests::c2_a_restore_onto_a_mounts_name_takes_its_restored_name`,
   scenario `world/c2-a-restore-onto-a-mounts-name-takes-its-restored-name`
   (passes).
3. `cargo fmt` on the simulator (disk.rs, judge.rs, model.rs had lines
   the check refused).

Next: merge model-fix 635ae82 and what engine author 18 lands (E50); the
final sets once both write "ready".

## 2026-11-29, morning: sim-fix is ready for review (sim-fix)

Head: the commit that adds this entry. Built against contract (m) at
Hearth 8cf3ad8e, with changelog (o) (Hearth f6fb4f35, a mount's name)
built into the simulated Hearth for C2; `CONTRACT` not moved (the
engine has not built (o)'s client side; the lead moves it at the
merge). The plan at Hearth main 79c1a8ac. Engine: core-fix c95ad0a.
Model: model-fix 735ee60.

The three sets on 6f4a063: named 4 of 443 failing, all listed (MR16,
R21, MQ3, E50); quick 0 of 200; determinism 30 seeds, none differed.
The model judged 406 of the named runs and 118 of the quick set's. Was, on bccbdd8: named 3 of
438, quick 9 of 200.

The mutation check, in full on 22291db (runs/mutants-22291db.log in the
simulator's output folder): the unmutated engine NOT CAUGHT; 15 of 16
mutants CAUGHT AS MEANT; missing-root-as-empty caught by nothing, since
core-fix 5a5cc69 put a look at the root before the settle of missing
items (finding 3): the scan's half alone harms nothing, every judge
passing on it. The mutant is now both halves (0b39ae0, tools/mutants.py,
the scan's reading and the settle's look at the root together),
and was run again alone on 6f4a063: the unmutated engine NOT CAUGHT,
missing-root-as-empty CAUGHT AS MEANT by its scenario
`world/root-vanishes-during-a-scan` (the world's I6 and the model's).
Every mutant is now caught as meant.

Done since bccbdd8, each with its tests:

1. model-fix merged to 735ee60 (688d25e first): the engine's local
   picture in the trace (`DeviceView::local_view`); a root that goes
   inside a step is a step of its own that sends no request (each
   request records whether the root was there, `Logged::root_away`; the
   world's I6 sees a delete sent after the root went); a program's write
   under the temporary name shows in `temporary` at its step;
   `edit-after-rename` fires only on a move from a real name to one of
   the engine's places. MR-E41 (seed 43), MQ12's seven, MR-EAR and
   MR-MPT pass and are off the lists.
2. core-fix merged to c95ad0a: E47, E48 and E49 pass and are marked
   fixed; `SimStore` passes through the six indexed journal reads; the
   simulated disk keeps a rename or an exchange undoable until both its
   folders are flushed (core-fix df554ef asked); the world's listing
   judge knows `MountPlaceTaken`.
3. Outside storage: the generator makes outside mounts and read-only
   places from a stream of its own (0649fec); the judge `edge` reads
   Hearth as each delete found it and names only the person's moves,
   with its sabotage test (`a_delete_across_the_edge_before_the_copy_is_found`).
4. Contract (o), C2: the simulated Hearth refuses a write onto a name a
   mount holds (409 `exists`, the mount's root), places an arriving
   share at the first free numbered name and moves a mount off a home
   name at its start (`admin legacy-name` makes such data); server
   tests `hearth::tests::c2_*`; scenarios
   `rulings/e49-a-private-folder-at-a-shares-place-is-listed-and-sends-nothing`
   (passes), `world/c2-an-arriving-share-takes-a-numbered-name` (passes),
   `world/c2-a-mount-on-a-home-name-is-moved-off-it` (E50).
5. The simulator's own, fixed with regressions: a root that goes inside
   a step judged as files lost, and the word outliving its root-back
   (`regressions/sim-a-root-that-goes-in-a-step-keeps-what-the-person-saved`);
   the shrinker dropping a device named only by `allow-mount`
   (`shrink::tests::a_device_named_by_allow_mount_alone_stays`); `edge`
   taking a reused NFS number for a move
   (`regressions/sim-a-reused-number-is-not-a-move-across-the-edge`);
   the stale mutant blind-retry-after-412 (it applied nowhere).
6. Findings classed and sent this sitting: E48, E49 (fixed), MR-EAR,
   MR-MPT (fixed), E50 (open, engine author 17), C2 (answered by (o)).

Open, listed: E50 (engine); MR16, R21, MQ3 in the named corpus as
before, with their authors. sim-fix is ready for review: every failure
is classed and with its author.

Not merged: core-fix 04239cb (speed change 2: `Store::apply_unsynced`,
`sync`, `ops_of_node`, `swaps_holding`, `earliest_retry_after`, and
`MemStore::lose_unsynced` for a power cut on the database). `SimStore`
must pass them through and the store's power cut should use
`lose_unsynced`; next sitting.

For the merge (the lead's): the independent review of the whole diff;
the Hearth repository's docs/todo.md and roadmap state line (not changed
from here: this brief edits nothing there).

## 2026-11-29, early: the U- seeds classed, outside storage, core-fix 95c2e73 and model-fix 0211a43 merged, the mutation check whole (sim-fix)

Built against contract (m) at Hearth 8cf3ad8e and the plan at Hearth
main 79c1a8ac; `CONTRACT` not moved.

The three sets on this commit: named 3 of 438 failing, all listed (MR16
1, R21, MQ3); quick 9 of 200 (E47; MR-E41; MQ12 seven), was 12 on
bcdeee8; determinism 30 seeds, none differed. The named corpus takes
48,495 engine steps (N15's figure, this tree). The model judges 120 of
the quick set's 200 runs; the judges disagree 8 times; CI pins both
(N12).

- The mutation check (3bf969e, then the two not caught as meant rerun on
  f6def25): every mutant CAUGHT AS MEANT, the unmutated engine NOT
  CAUGHT. missing-root-as-empty needed the root to go at the scan's
  listing (`root-vanish-at 6`) and a world I6 that sees the decision
  (N19); local-delete-unchecked needed I1 and I2 to see what another
  program wrote within a step. REQUIRED catches count only as meant by
  the world's or the engine's judge. Table in docs/sim-findings.md.
- The U- seeds classed and sent: E43 to E47 to engine author 14 (E43 to
  E46 fixed on core-fix 95c2e73, their seeds marked fixed; E47 open: a
  removal the disk denied is never tried again once allowed); MR-I11,
  MR-E46 to the model (fixed on model-fix); MR-E41 still fails here with
  c10c4c6 merged (sent back); MQ12 ruled by the lead (an approval covers
  exactly its items; a changed item counts afresh), with the model's
  author. The simulator's own four, fixed with tests: deny by the
  volume's keys, a node-less listing is the device's, R25's ack per
  mount, a settle's root return recorded.
- Outside storage from the contract: `kind=external|remote`, `prompt:
  ask` and `allow-mount`, 409 `cross_storage` for moves and copies across
  the edge, the web's move as copy and removal, far-side changes seen only
  at Hearth's scan, no hashing there; judges `edge` (copy before delete,
  by hash) and R52 outside (to the computer's trash, by the item's own
  content), with a sabotage test; scenarios `world/outside-*`.
- New world rules: F with R8 (the lead's rule after E45), `exists` (14:
  plan again after 409 exists), R1's count with MQ12's changed items.
- The merges: core-fix 95c2e73 (`Fs::may_write_in` answered from the
  disk's denials and a new `fault <d> read-only <path>`); model-fix
  0211a43 (`MountView::kind`, the in-use fault and `DiskRefused`, the
  settle's `in-use-end` and its wait for the slow retry, scenario format
  2, kinds `team` and `library`).
- Notes: N6 (every failing seed classed), N12 (pins), N13 (I1's Hearth is
  the person's mounts), N15 (figure above), N18 (a duplicate counted on
  arrival; the model has no word for it), N19 (I6 at the decision), N29
  (lint with the model in both CIs; the merge set prints its failures;
  nightly seeds from 1,000,000,000, apart from the merge set's), N32
  (answered: no shared request scripts exist; docs/sim.md says the server
  is checked by its tests and by reading).
- Not done, next: merge model-fix 688d25e (it reads `root-vanish-at`
  and `edit-after-rename`; the trace needs `DeviceView::local_view`, the
  engine's local tree, and two runner rules: a step in which the root
  goes sends no request, and the person's write under the temporary
  name shows in `temporary` at its step); then E47 from core-fix and
  MQ12 from model-fix, and the lists again. The generator makes no
  outside mounts or read-only places yet; the `edge` judge has no
  sabotage test (it fires on no run of the real engine).

Not ready for review yet: E47, MR-E41 and MQ12 are open with their
authors, and model-fix 688d25e is not merged.

## 2026-11-28, late night: core-fix 9bb3836 merged; /sync/ack; edit-after-rename (sim-fix)

- core-fix 9bb3836 (E36 across mounts by mount kind, E38, E39, E41, E42,
  `Remote::ack`, `PauseReason::Forbidden`, schema 10, `Store::problem`).
  The simulated Hearth answers `/sync/ack` 204 and drops no marker early
  (6.7: advice only); the model reads the request as its `Ack` (R25).
- Seeds now passing and marked fixed: E36's three, E38's web-retype seed,
  E39. Still failing, with engine author 14 (sent by the lead): E38's
  device-retype seed, E41 (the model's I10), E40.
- `fault <d> edit-after-rename <n> <content>` and
  `races/edit-after-the-move-to-the-temporary-name`: the mutant
  local-delete-unchecked removes R52's compare under the temporary name,
  which `races/edit-before-local-delete` never meets (its edit lands at
  the name after the move). Both missed mutants are REQUIRED catches.
- The mutation tool's own fault: copies kept the commit's file times, so
  cargo reused the previous copy's build (the baseline ran transient-base);
  copies are stamped at extraction (5c88219). The full check is run again
  on this commit; its log is in the simulator's output folder
  (`runs/mutants-<head>.log`).

## 2026-11-28, late: the quick set classed, E38 to E41, the mutation check rerun, notes N22 and N26 (sim-fix)

On 7b2a348 (core-fix f7e8e99, model-fix ca3f9b8): named 6 of 430 failing
(all listed), quick 18 of 200 (was 32), determinism 30 seeds, none
differed; the three sets took 675 s (docs/performance.md, N22).

- Classed and sent to engine author 13 (copies to the lead): E36 across
  mounts (quick 71, 103, 121, 195; the lead ruled a move between home and
  a share one move by id, copy and delete only for `external` and
  `remote` kinds), E38 (a file and a folder at one name after a retype,
  `Stuck`: 120, 67), E39 (a denied download not tried again once allowed:
  137), E40 (two spellings of one name in a read-only share: 61), E41 (a
  clash of the device's volume rules renames Hearth's item: 43, 1; the
  lead ruled R42 and I10 win). Seeds archived for each.
- The simulator's own: a permission given back at a settle is reported to
  the watcher as a folder change.
- `fault <d> root-vanish-at <n>`: the root goes at the device's n-th disk
  call, inside a step after its root check; `world/root-vanishes-during-a-scan`,
  written for the mutant `missing-root-as-empty` (NOT CAUGHT in both runs:
  the step's root guard hid the scanner's path from every scenario).
- N26: the shrinker keeps a mount an op names below its folder, and a
  name made plain is made plain in the paths below it
  (`shrink::tests::a_named_mount_stays_and_plain_names_reach_below`).
- Still `U-` (shrunk, replay next): 15 and 165 (content back on Hearth
  after its folder was deleted), 131 (an upload redone), 73 and 85 (a
  mount root listed `no_longer_shared` at ""), 113 (two forms of one
  name), 111 and 172 (as E39 and E40 by their listings, not replayed).
- The external storage kind (the lead's item after the mutation run) is
  not built: docs/sim.md lists the gap.
- Next: merge model-fix 0322205 (`DeviceView::trash` a list; a folder's
  birth time shown in the trace), the mutation table, the single run of
  `missing-root-as-empty` with the new scenario, the external kind, notes
  N6, N12, N13, N15, N18, N19, N29, N32.

## 2026-11-28, night: core-fix 9b22b91 merged; the device's monotonic clock, reboots, birth times, NFS (sim-fix)

Merged core-fix through 9b22b91 (R44, R42's ignored names, R1's quiet day
on `Clock::monotonic_ns`/`boot_id`, R46, the parking folder, in-use at
c609e721, E36 by birth time). Contract as before (Hearth 8cf3ad8e for
(m)); `CONTRACT` not moved.

- The device clock (clock.rs): `monotonic_ns` is the world's time since
  the device's boot, untouched by skew; `boot_id` names the boot;
  `fault <d> reboot <s>` is a clean shutdown (the disk flushed, the
  engine stopped between steps and started on its database), the machine
  off for s seconds while the world goes on, a new boot. `on_time_ns`
  sums the boots; the world's R1 judge measures the quiet day on it, and
  the model gets it as `DeviceView::on_time`. Scenarios
  `rulings/r1-quiet-day-time-off-not-counted` (60 deletes across a reboot
  off for 25 hours: the pause comes) and `rulings/r1-quiet-day-ends-the-count`
  (the same with the machine on: no question).
- Birth times (disk.rs): every item has one from the device's clock,
  kept by renames, new for a new item also on a reused number; shown as
  `Meta::birth_ns` on every volume but the new NFS kind (ext4's names and
  number reuse, no birth times; the model has no such volume, so NFS runs
  are judged by the world and the engine). `fault <d> reuse-number`: the
  next item made takes the number removed last.
  `world/a-reused-number-is-a-new-folder`; disk test
  `a_reused_number_comes_with_a_new_birth_time`. The world's E36 rule
  holds only where birth times exist.
- The generator: NFS among the roots; `reboot` and `reuse-number` among
  the faults. So the quick seeds' numbers are new scenarios again.
- New listings judged: `denied` and `in_use` true only where a `deny` or
  `in-use` fault covered the item (the witness keeps which), `refused`
  now Hearth's alone, `scan_unavailable` where Hearth's scanner was down,
  `holds_listed` for a folder on the device alone that holds a listed
  item and that Hearth no longer has.
- The simulator's own (quick 103 on the old generator, shrunk): a rename
  into an ignored name was taken for a move, and the folder's delete on
  Hearth for E36; R21 makes it a delete.
  `regressions/sim-a-rename-into-an-ignored-name-is-a-delete`.
- E36's ten quick seeds on the old generator with this engine: 27, 45,
  47, 49, 171 and 193 pass; 103 was the simulator's; 71 and 72 still
  show E36 for a folder moved across mounts (home into Team, Team into
  home), shrunk to three ops; 113 shows a name the model expects on
  Hearth (`d3/Ångström`), to be classed.

## 2026-11-28, night: model-fix 7e1afd2 merged; C1 and contract (m); a confirmation recorded where it answers (sim-fix)

Merged model-fix through 7e1afd2 (R1W per mount and side, E35, MQ11's
`admin restore-found`, R1's quiet day with `DeviceView::on_time`). The
simulated Hearth is built against the contract at Hearth 8cf3ad8e ((m));
`CONTRACT` is not moved here (the lead moves it on main in the engine's
merge).

- E37 replayed to its cause and reclassed C1 (the contract's): the
  device's move inside home, after the web moved the file into Team, was
  412 `epoch` with no restore (8.1 of (l) judged every storage touched);
  the device resynced the mount and uploaded the file anew, so its
  content was twice on Hearth. The world's I9 was not lax: neither file
  is a conflict copy. Ruled by the lead; contract (m): 412 `epoch` only
  for a named epoch that is stale, a storage touched and not named left
  to the ordinary conditions. Built into hearth/epochs.rs
  (`touched_storages` removed); tests
  `a_write_whose_entry_moved_into_a_storage_not_named_is_an_ordinary_412`,
  `a_move_across_storages_is_refused_only_for_a_stale_epoch`, and the
  past-epoch test with a present epoch of another storage named; the
  seed is fixed; `rulings/c1-a-move-meets-the-web-moving-it-into-a-share`.
- The model's words: `admin restore-by-hand` is the model's `admin
  restore`, the guard's finding `SimEvent::RestoreFound` (now with the
  device it was found at) the model's `admin restore-found`, so those runs
  are judged by the model again; test
  `a_restore_by_hand_and_its_finding_are_the_models_two_steps`. `wait
  <seconds>` is one spelling for both readers (was `admin wait`; the
  model's generator writes `wait`, which this reader refused: quick 9 and
  81 panicked). `DeviceView::on_time` is `None` until the devices have a
  monotonic clock (next).
- The simulator's own fault (quick 127, shrunk): a `confirm` said before
  the device paused was recorded for the model at once and answered the
  pause later, so the model saw 51 removals after a pause with no
  confirmation. A confirmation is now recorded at each pause it answers
  (`answer_pause`); `regressions/sim-confirm-recorded-where-it-answers`.
- The R1W quick seeds on this tree: 9, 81, 119, 125, 127 and 163 pass;
  165 now shows content back on Hearth (as U- 15); 111 shows `Refused`
  listed where nothing refused (as U- 137).
- rulings/r52-mass-delete-from-web was checked against R1 and the
  engine's `r52_mass_delete_from_web_pauses_before_the_first_removal`:
  its expectations (all 60 files on the device at the pause) are R1's for
  a change seen in one plan, and are unchanged. The scenario whose
  expectations were changed is `r52-mass-delete-arriving-a-few-at-a-time`
  (deletes reaching the device a few per read, each under the line): up
  to 50 may go before the pause, as R1 and the engine's
  `r1w_deletes_in_small_batches_pause_before_the_fifty_first` say.
- The mutation run on 7bcae51 stopped at its fifth mutant: baseline 523
  scenarios (22 failing); the unmutated engine NOT CAUGHT;
  skip-download-hash, drop-conflict-copy, no-root-guard CAUGHT AS MEANT;
  missing-root-as-empty NOT CAUGHT; blind-retry-after-412's patch no
  longer applied (E30 added the epochs argument; updated). To be run
  again on the tree with core-fix merged.

## 2026-11-28, evening: core-fix 8eb20f4 and model-fix c0fe3c9 merged; R53's and E30's judges; the lists rewritten (sim-fix)

Merged core-fix 96cf87d (R53's SwapRemote, E33 to E35, R1W), 698a3bf
(E30) and 8eb20f4 (R42), and model-fix 8f66e0e and c0fe3c9. Built against
the contract at Hearth af63b034 ((l)); `CONTRACT` not moved.

- R53 (525b71c): SimStore delegates `removal_approval` and
  `swap_members`; the world judges no base at this device's transient
  name (R53), `SwapInterrupted` true only under that name with the place
  held, every such name listed at a settled point (R15), a circle's
  members waiting with any member's refusal; races pick every member of
  a swap; `rulings/r53-*` and the families `r53-swap-killed-<n>`,
  `r53-swap-cut-<n>`; mutant `transient-base`.
- Model needs (50c1fd0): `Write::epochs` as sent, `MountView::epoch`,
  `fault restore-under-write`. The crossings of a pause: the model's
  trace has no field yet (model-needs "wanted"); the world already
  restarts only the crossings a confirmation answered.
- E30 (42f4c0a): the header per request (`Link::send_write`), replays
  keep theirs, the 428's `details.condition`; E30's seeds pass.
- The lead's rulings (5545c8f and the commit of this entry): E36's world
  rule; MQ11's `SimEvent::RestoreFound` (restore-by-hand runs not judged
  by the model until it has the event); R1 option (b), 86,400 s of
  elapsed time ends a count.
- Review notes done: N11, N17 (two to five devices, no FAT root), N24,
  N27, N28 (invariant corrected), N30.

Figures (named, quick, determinism; 1868 s for the three on a loaded
machine): before, named 10 of 397 and quick 27 of 200; now named 7 of 423
(MR16 4, R21, MQ3, E36), quick 32 of 200 (E36 10, R1W 8, U- 14; the
generator changed, so the seed numbers are new scenarios), determinism
30 seeds, none differed.

Next, waiting on others: core-fix's `Clock::monotonic_ns`/`boot_id`
(then a device monotonic clock, the `reboot` fault, `DeviceView::on_time`
of model-fix 8273ed0, and the world's quiet day on device time with time
off left out); core-fix's birth time in `Meta` (then a birth time per
folder in the simulated disk, a volume kind without one, a reused-inode
fault, and E36's inverted pair judged to keep A's id); the model's event
for MQ11. Mine: class the 14 `U-` quick lines and E37 (replay each),
the mutation run (tools/mutants.py), notes N6, N12, N13, N15, N18, N19,
N22, N26, N29, N32.

## 2026-12-01: ready for the delta review (core-fix, after 32cc9dc)

The delta review of 32cc9dc (review-core4 7cb78aa,
docs/reviews/2026-11-30-core-delta.md), G1 to G13, answered. Built
against the contract at cf74324b (unchanged). The commits after 32cc9dc:

- 9a5f38d: the lead's R44 ruling (a kept folder becomes the folder Hearth
  moved onto its name) and MR16's regressions (entry below).
- f764c66: G1 to G12 (below).
- 3c8c547: the witness counts a pending base's place exactly (G2's first
  form failed all five properties at 20,000 cases; the shrunk cases kept
  as `props::regression_a_call_under_a_folder_whose_old_name_a_pending_base_held`).
- fc8bb65: E52 again (found when V9 survived), and V16's regression.
- 42a6c86: Q1's marker read only while the store may hold it (G13's
  first sitting).
- this commit: progress and performance (G13).

Each G:

- G1 (blocked the merge): `drop_held_of_mount` drops every hold a refusal
  of Hearth's past set on the mount's nodes: the E23 hold in memory and in
  `MetaKey::RefusedEntries` (rewritten by `commit` in the resync's batch),
  a lock's end, a move refused for rights, a circle's step-aside choice,
  a count of failed hashes, and per operation the reason kept for after
  its abort, its circle's refusal and its wait for the echo.
  `delta_review4::review4_g1_a_refusal_hold_does_not_outlive_a_resync`
  (the reviewer's scene), `..._the_hold_in_memory_goes_with_the_resync`,
  `..._a_hold_read_back_at_a_start_goes_with_the_resync`.
- G2 (the stricter way, the lead's ruling): the witness names a base's
  place on the disk, exactly (`Touched::base_places`).
  `review4_g2_an_upload_waits_for_a_batch_about_a_name_a_base_holds`
  reaches it: a removed file's node holds `d/n.bin` by its base alone
  while a new `d/n.bin` uploads; V2 now fails at the disk's read of
  `d/n.bin`. A download cannot show it: its rename always follows its own
  `Swapping` row's flush.
- G3: `testkit::watch::WATCHED_CODES`, the watch's own list from the
  contract's table, and `watched_codes_are_the_engines` over every error
  word of the contract (V18, V19 caught).
- G4: `review4_g4_q1_an_item_busy_with_an_operation_is_not_adopted` (V13),
  `review4_g4_q1_an_item_linked_or_with_a_base_is_not_adopted` (V14). V11
  is equivalent: a node is found again by a returning id only through its
  trash mark (or as a mount's root), so `trashed` is set whenever
  `removed_alone` is; said at the code and in decisions.md. The
  reviewer's suggested scene cannot be built: a restore the device never
  saw leaves the feed nothing but the folder's removal.
- G5: a step that met 507 `quota` or 503 `scan_unavailable` now ends
  durable as an E23 code does (`failure::waits_for_the_slow_retry`, read
  by `engine::noting`): across a power cut the listing was lost and the
  write went again at once. `review4_g5_quota_and_scan_refusals_wait_for_the_period_across_a_start`
  (both codes, power cut and plain restart, counted by hand; V20 caught).
- G6: the aside arm kept, said at the arm to be a guard for a state not
  reached today. (The X3 wording was corrected in the entry below.)
- G7, G8: nothing to do (the reviewer's findings hold; V1 harmless).
- G9: a start sets R46's per-item timer from the listings, so the period
  counts from the item's own refusal across a start; a lock's `until`
  stays in memory only (later, never sooner).
  `review4_g9_the_slow_period_counts_from_the_refusal_across_a_start`.
- G10: the reviewer's scene kept as
  `p_e2ee_required::re2ee_an_edit_while_waiting_leaves_the_old_place`
  (and the edit goes up into the new folder once the policy lifts).
- G11: Q1's marker loses a mount's line once its root holds its place as
  synced, checked once a planning pass; the marker goes with its last
  line. `review4_g11_q1s_marker_goes_once_the_shares_folder_is_taken`,
  `review4_g11_a_share_new_after_the_loss_takes_no_folder_while_the_marker_stays`
  (V16).
- G12: a real gap: path listings stayed at a folder's old path when the
  person moved it. They now follow in the read's batch
  (`Engine::move_path_listings`, one helper with E53's).
  `review4_g12_a_listing_by_path_follows_a_folder_the_person_moves`.
- G13: docs/performance.md, 2026-12-01: 27a47df against the head, five
  runs a cell, alternating, two sittings, median and range. In the
  second (42a6c86) the trees overlap in every cell (on disk at 1,000 in
  flight 6.77 against 7.01 ms a file, ranges 5.98 to 8.08 and 4.89 to
  7.99). In the first, fc8bb65 was slower on disk at 1,000 in four pairs
  of five; the one change of the round that runs there was the marker's
  read each pass, now skipped (not isolated: the load moved 15 to 42).
- E52 again: a hold read back at a start ends without a request once the
  feed has brought news of its entry; read anyway, the gone entry's 404
  was taken for the new request's folder and the mount was resynced whole
  (true since E52's fix). `review_e52_a_hold_whose_entry_is_gone_is_read_once`
  now counts no listing.

The mutant table (core21-out/mut, each alone, the whole core library
suite): all 40 of the review's list and this round's own on 3c8c547;
those that touch refusal holds and V9, V16, E52u again on fc8bb65.

| Mutant | Result |
| --- | --- |
| X1, X3, D15 | survive: equivalent (G7, unchanged) |
| V1 | survives: harmless (G8) |
| V4, G2w | survive: a weaker witness with the engine correct, as expected |
| V9 | survives on fc8bb65: bounded (the feed's removal ends the hold), decisions.md |
| V11 | survives: equivalent (G4) |
| F8a, PR-F8, PR-ASIDE, V17 | `a_call_on_the_temp_waits_for_the_place_it_goes_aside_to` |
| D16 | `review_an_idle_engine_has_nothing_to_lose` |
| D12 | `an_upload_waits_for_a_batch_that_gives_its_place_on_hearth` |
| F2a, F2a+V4 | the unit case and `review4_g2_...` |
| F3b, V5 | `review4_g1_...` and `review_every_refusal_..._across_a_restart` |
| F6a | `review_r8_keeps_only_what_the_web_did_not_delete_by_itself` |
| Q1j, V15 | the q1 tests |
| M18, M20 | their review tests |
| V2, V2+G2w | `review4_g2_...` (the disk's read; with the disk half off, Hearth's chunk) |
| V7, V8 | `r46_the_period_counts_from_the_items_refusal`, `review4_g9_...` |
| V10 | `review4_g12_...`, `e53_...` |
| V13, V14 | `review4_g4_...` |
| V16 | `review4_g11_a_share_new_after_the_loss_...` |
| V18, V19 | `watched_codes_are_the_engines` and the restart and E23 tests |
| V20, G5u | `review4_g5_...` |
| X1+F8a | 51 tests, the witness |
| G1u, G9u, G11u, G12u, E52u | their own regressions |

The proof on 42a6c86 (core21-out, proof2.txt): fmt and clippy as CI
runs them (`--workspace --all-targets -D warnings`): clean; the core's
476 tests (none ignored); the store's 20 and the crash test; the 32
properties and regressions at PROPTEST_CASES=20000 (release): all pass,
154.8 s. (The same on fc8bb65, 188.3 s.) The mutant table above was not
rerun on 42a6c86: its one change since fc8bb65 is the flag that skips
the marker's read, which G11u and V16's tests cover; both pass there.

Open: nothing of the G list. The lock's `until` across a start (G9) and
V9's bounded extra reads are recorded in decisions.md as accepted.

## 2026-11-30 (later): the lead's R44 ruling, MR16, and the delta review's G list still open (core-fix)

Not a "ready" entry: the delta review of 27a47df..32cc9dc (review-core4
7cb78aa, docs/reviews/2026-11-30-core-delta.md) came in after this work
began, and its G1 to G13 are still to do (below).

1. R44 widened (the lead's ruling, docs/decisions.md 2026-11-30): a
   folder kept for its ignored files becomes the folder Hearth moved
   onto its name, not only one Hearth made there.
   `Planner::leave_old_place` and `split_with_base`: the folder's old
   place on the device passes to a node of its own with the base and no
   entry (read as deleted on Hearth, goes once empty, nothing of it made
   on Hearth); each item in it the device left as synced passes the same
   way, its node keeping only its entry, so it meets the kept folder's
   contents as a creation (equal content adopted, different a conflict
   copy, nothing there a download); a changed item keeps its node and
   follows by a move. `props::regression_a_folder_moved_here_onto_a_name_hearth_moved_a_folder_to`
   is no longer ignored; companion
   `r42_r51::r44_a_kept_folder_becomes_a_folder_hearth_moved_onto_its_name`
   (equal and different content in the kept folder; the ignored file
   untouched, the old place gone, Hearth's entry kept, nothing listed).
2. MR16 (`names/from-hfsplus-to-hearth`): the engine already lists the
   name `name_refused` with `too_long` (it judges names in NFC,
   `names::remote_refusal`) and sends nothing; a name that fits in NFC
   goes up under its NFC name. Regressions
   `e40::mr16_an_nfd_name_too_long_in_nfc_is_listed_too_long` and
   `e40::mr16_an_nfd_name_that_fits_in_nfc_goes_up_under_its_nfc_name`.
   The `not_nfc` comes from the simulator's adapter: crates/sim
   src/model.rs `listing_code` recomputes a `name_refused` listing's word
   from the device's own (NFD) name with Hearth's `name_refusal`, instead
   of from the NFC name or the engine's reason. That is the simulator's
   to fix (not edited here).
3. Correction (review G6): item 5 of the entry below calls X3 "a real
   gap". It was not: X3 was already equivalent, since the conflict copy's
   rename goes through `outside`. The aside guard stays as a stricter
   guard, and only its unit test
   (`a_call_on_the_temp_waits_for_the_place_it_goes_aside_to`) reaches it.

The proof on this commit: the core's 462 tests (none ignored), the
store's 20 and the crash test, fmt and clippy as CI runs them: all pass;
the 31 properties and regressions at PROPTEST_CASES=20000 (release): all
pass, 165.1 s.

Open, for the next author (review-core4 7cb78aa): G1 (blocks: drop a
mount's E23 holds, in memory and `MetaKey::RefusedEntries`, inside
`drop_held_of_mount`; the reviewer's scene as a regression), G2 (the
witness names base places; a scene that reaches it), G3 (the watch's own
list of E23 codes from the contract, and a test that it equals the
engine's), G4 (tests killing V13, V14, V11), G5 (quota and scan cases of
F3's start rule, killing V20), G7 to G12 as judged, and G13 (the
benchmark again on the final head against 27a47df, more runs a cell, at
a lower load, with the spread).

## 2026-11-30: ready for the delta review (core-fix, 27a47df to 9c3afb4)

The commits after 27a47df, the delta review's fixes (docs/reviews/
2026-11-29-core-delta.md on review-core3) and what came after:

- 701c3a2: F1 to F3 (no go-ahead in `Aborting`; the witness counts every
  row again and the engine the same; one list of E23's refusals; a start
  does not plan a locked, quota or scan item again, the E23 hold kept in
  the store).
- d8ff7a7: F4, F16, F17 (scenes for the place condition; `not_selected`
  below an unselected folder; the doc comment back).
- 29b7d20: F6 (R8 reads the feed's own removal marker, schema 13).
- 6090a1a: F7, F18, F8 and the D8 branch (Q1 only after a lost database,
  exact names, one batch; R53's read by id; the temp exception follows
  the operation's rows).
- c9dc327: F18's restore test checks the page's own epoch; the docs of
  the boundary as built.
- 9c3afb4 (this session):
  1. R46 (the predecessor's note on the watch): the watch had no clock
     and counted R46's own slow retry of a 423 as an E23 repeat, so the
     tests could only count it by hand. Checking the engine against the
     plan found a real gap: the slow timer ticked a period from the start
     and tried every listed item at each tick, so an item refused just
     before a tick went again at once (a quarter of a period later in the
     new test). Now an item listed for a lock, a full quota or a scan is
     tried only a whole period after its last refusal, and the engine
     wakes then (`next_slow_retry_ns`); the watch is given the time at
     each step and the period, and accepts a locked write again with no
     news only a period after its refusal or at the lock's `until`.
     `r46_the_period_counts_from_the_items_refusal` (fails with the
     engine's change undone: the upload at the tick); the r46 tests and
     `review_a_locked_refusal_across_a_power_cut` now assert the watch
     empty. docs/decisions.md, 2026-11-30.
  2. E52 (simulator quick 23): a hold read back at a start asked Hearth
     for the entry before the node's next write; the web had deleted it,
     the 404 left the hold, and the read went out at every pass, for
     ever. A 404 to that read ends the hold (it is the read the hold
     waited for); the feed explains the 404 as for any request.
     `review_e52_a_hold_whose_entry_is_gone_is_read_once` (did not settle
     with the fix undone). The seed passes on the simulator of sim-fix
     1c23cde with this core.
  3. E53 (simulator quick 61): what is listed by path inside a folder
     the engine moves (a second spelling, here in a read-only share) now
     moves with it, in the batch that records the move
     (`LocalPath::moved`). `e40::e53_a_listing_by_path_follows_its_item_when_the_mount_moves`,
     both orders of discovery (fails with the fix undone); the seed passes.
  4. R-E2EE-MOVE (the lead's ruling, decisions 2026-11-30): the engine
     already did it; `p_e2ee_required::re2ee_...` (waits with the folder,
     then `make_folder` and an ordinary `move` keeping the entry; moved
     back out, nothing sent; the folder deleted, `delete_file`, which goes
     to Hearth's trash). On the simulator the world's judge passes; the
     model's I8 still flags the old place, for the model.
  5. Mutant X3 (below) showed the temp exception wider than the grouped-
     flush ruling: a transfer row recording the place a download's file
     goes aside to (3.10) is what a crash after that rename needs, yet a
     call on the temp could go ahead of it. Engine and witness now end
     the exception at such a row; `durable::tests::a_call_on_the_temp_waits_for_the_place_it_goes_aside_to`
     (fails with the rule undone; also kills F8a).
  6. Mutant D16: `review_an_idle_engine_has_nothing_to_lose` now checks
     the step that answers idle before the host's wait (whose request
     flushed, hiding it); fails with D16 applied (2 batches unsynced).
  7. Open, not fixed: a property case found at 20,000 cases, the same on
     c9dc327. The device moves `a` (holding an ignored `x.tmp`) to
     `Team/moved` while Hearth moves `b` there and deletes `a`: `a` stays
     `kept_for_ignored`, and `b` is listed `name_clash` for ever (the
     rule that makes a kept folder the new folder of its name covers a
     folder new on Hearth, not one Hearth moved there). Kept as
     `props::regression_a_folder_moved_here_onto_a_name_hearth_moved_a_folder_to`,
     ignored, for a ruling on how the two folders become one.

The mutant table: all 56, each applied alone to c9dc327 and the whole
core library suite run (core19-out/mut, results.txt). Caught, by the
first failing test of each:

| Mutants | Caught by |
| --- | --- |
| D1, D3, D7, D8, D11, D12, D13, D14 | `durable::tests` (D1 own rows, D3/D11/D13 places, D7 a new engine, D8 an unknown operation, D12 a Hearth place, D14 a chain) and, for D3, D7, D11, D13, end-to-end scenes too |
| D2 (17), D4 (44), D5 (151), D6 (351), D9 (175), X4 (13) | the witness across the suite |
| D10 | `review_the_persons_choice_is_durable_when_it_returns` |
| N1, N2, F3a, F3c | `review_a_locked_refusal_across_a_power_cut` (and the restart tests) |
| F3b | `review_every_refusal_of_the_assumed_state_across_a_restart` |
| P1, P2, P3 | `p_a_top_folder_refused_e2ee_required_...` and the q tests (8 each) |
| M12, M13, M14 | the r1_quiet tests |
| M15, M16 | the root-check and r52 stop-at-any-call tests |
| M17 | the e36 tests |
| M18 | `review_a_restore_before_any_page_of_a_listing_removes_nothing` |
| M19 | 5 r53 tests |
| M20 | `review_r53_a_lost_answer_is_fetched_by_id_before_the_next_move` |
| E51a, Q3a | `e51_...` and `q3_...` |
| E51b | `review_a_new_file_inside_an_unselected_folder_is_listed_not_selected` |
| Q1a to Q1j | the review_q1 and q1 tests (Q1c, Q1d, Q1f, Q1i, Q1j each by its own) |
| Q2a | `q2_an_unsynced_team_where_a_mount_team_arrives_goes_up_into_home` |
| F1a | `durable::tests::an_aborting_transfer_goes_ahead_of_nothing` |
| F2a | `durable::tests::a_transfer_waits_for_a_wait_or_a_listing_on_an_item_at_its_place` |
| F6a, F6b | `review_r8_keeps_only_what_the_web_did_not_delete_by_itself` |

Survived on c9dc327, and what was done:

- D16 (idle does not flush): killed on 9c3afb4 (item 6).
- F8a (the engine's temp exception ignores rows since): killed on
  9c3afb4 by item 5's unit test (shown, the whole suite: 1 failure).
- X3 (the conflict copy's rename on the temp exception): a real gap,
  fixed (item 5); with the fix the exception flushes there, so X3 itself
  is now equivalent to the code.
- X1, X2 (a replace's exchange, a new file's rename on the temp
  exception): equivalent since F8. Both calls follow the `Swapping` row,
  which names no temp file; while it is pending `outside_for_temp` falls
  through to `outside` and flushes, exactly as the code does.
- D15 (`Swapping` counted as naming the temp): equivalent. Only
  `outside_for_temp` reads that, and every call after `Swapping` (the
  rename, the exchange, the check) goes through `outside`, which flushes
  whatever the rows say.

The proof on 9c3afb4: the core's 458 tests (1 ignored, item 7), the
store's 20 and the crash test, fmt and clippy as CI runs them: all
pass; the 30 properties and regressions at PROPTEST_CASES=20000
(release): all pass, 111.2 s. The three simulator seeds replayed on
sim-fix 1c23cde with this core: E52 and E53 pass; R-E2EE-MOVE passes the
world's judge.

Speed (docs/performance.md, 2026-11-30): 27a47df against c9dc327, one
sitting, twice round: on disk and in memory at 1,000 in flight the same
within the noise (on disk 4.68/4.88 against 4.32/5.79 ms a file); in
memory at 50 in flight about 0.1 ms a file slower (0.68/0.76 against
0.81/0.88), the cost of F2's stricter rule, kept.

## 2026-11-29 (night, after f293863): contract (q), and the (o) answers of Hearth 7a2af5b1 (core-fix)

Built against Hearth 30e598d8 (branch policy-events, contract (q)), whose
docs/sync-api.md is the one on Hearth main as cf74324b (merge 04697c8d,
live, hello lists `policy-events`). `CONTRACT` is pinned to cf74324b in
this commit.

1. Contract (q), the home mount's `policy` item (6.3, 6.6 rule 10):
   - `Change::Policy` with `E2eePolicy` (`off`, `default`, `required`,
     or one this version does not know). Read in the home mount's feed
     only; it carries no entry, and the E23 watch reads it as naming
     none.
   - A new listing kind, `ProblemKind::E2eeRequired` (`e2ee_required`,
     stored code 28, the lead's name; docs/observation.md), in place of
     `refused` for 403 `e2ee_required`. Listed once, as the folder.
   - The retry: at each `policy` item not saying `required` (the rule
     lets that one be skipped), and after each listing of the home mount
     but the first, every item listed `e2ee_required` loses its listing
     and is planned again, once, in the batch that moves the cursor (or
     ends the listing): a cut loses both or neither (I11). Refused again,
     it is listed again and waits for the next.
   - The hold: a folder listed `e2ee_required` at the top of home is not
     planned again by a start, a rescan or a rename there (all the
     policy refuses alike): `Planner::mkdir_remote`. Without it a
     restart sent it again, and the power-cut test passed for that reason
     alone. Moved into another folder it is not what the policy covers,
     and syncs.
   - The test kit's Hearth: `FakeRemote::set_e2ee_policy(e2ee, announce)`
     (the policy, and a `policy` item with the home storage's next number
     unless `announce` is false: a server without `policy-events`), the
     items in its feed, dropped as markers are by `expire_markers`, and
     `policy-events` among its features.
   - Tests, `q_policy_events`:
     `q_the_policy_lifted_the_item_arrives_and_the_folder_syncs`,
     `q_the_item_arrives_but_the_policy_holds_one_retry_and_no_more`
     (one more `make_folder`, listed again, no more over three rounds,
     none for an item saying `required`),
     `q_no_retry_ever_happens_without_the_item` (an old feed: the slow
     timer four times, nothing; a rename at the top held; moved into a
     folder, synced), `q_the_policy_item_is_retried_across_a_power_cut`
     (a cut after each of the first eleven steps after the item),
     `q_a_listing_of_the_home_mount_brings_the_same_retry` (a cursor
     expired), `q_a_restart_brings_no_retry`,
     `q_a_policy_item_in_another_mounts_feed_brings_no_retry` (a faulty
     server's item in a share's feed is ignored: no retry, the rest of
     the page applied; `FakeRemote::misplaced_policy`). Each fails with its code
     undone (shown: without the feed's retry the lifted, the one-retry,
     the power-cut and (p)'s test fail; without the listing's retry the
     listing test; without the hold the restart and no-retry tests).
   - `p_a_top_folder_refused_e2ee_required_is_listed_and_blocks_nothing`
     lists `e2ee_required` and ends by the `policy` item.
2. The (o) answers live at Hearth 7a2af5b1: writes onto a mount's name,
   by parent and name, are 409 `exists` naming the mount's root (a move
   too, no longer 403 `mount_root`; nothing is 503 there).
   - The engine held no expectation of 403 `mount_root` or 503 at a
     mount's top; the test kit's Hearth answers `mount_root` only to a
     move or delete of a mount's root itself, as the contract says.
   - Found: the person's synced folder renamed onto a mount's name sent
     its move again after the 409 (E23's read of the entry let it): only
     a new item at a mount's place was held. Now any item Hearth holds,
     planned onto a mount's place, is listed `mount_place_taken` and
     sends nothing; it is never taken as the mount's root. Test
     `o_mount_names::o_a_409_exists_on_a_move_onto_a_mount_name_is_listed_and_not_sent_again`
     (one `move`, the folder still `Mine` on Hearth, nothing into the
     share, the disk as it is, listed).
   - The case of a move with `replace` onto a mount's top cannot come
     from this engine: `MoveRequest` has no `replace`, so it never sends
     a replacing move. Nothing to test on the engine's side.

The proof on this commit: the core's 426 tests, fmt and clippy as CI
runs them: all pass. The 30 properties and regressions at
PROPTEST_CASES=20000 (release, 119.7 s) and the store's suite with the
crash test (19 and 1) pass on the same code before its last three
clippy changes (a helper split out of `changes_page`, an `if` collapsed,
a test's cast), which change no behaviour.

## 2026-11-29 (night, after 8b843f3): E51, and the "listed once" ruling for (p) (core-fix)

1. E51 (simulator, `rulings/q3-a-departed-share-back-at-another-place-
   syncs-there` on sim-fix 4ee8fb3): when the share came back at
   `Team (2)`, the old folder's nodes passed to the home mount (Q3), and
   inside a folder shut out of sync the planner listed every local item
   `not_selected`, as for a folder the person unselected. Nobody switched
   syncing off there; R6 lists the folder once, as the folder. Now an
   item below a shut-out folder listed `no_longer_shared` is that
   listing's and is not listed itself (`Planner::inside_departed_folder`,
   in `plan_unselected`). Regression
   `q_rulings::e51_a_departed_folders_items_are_not_listed_not_selected`,
   and `q3_a_departed_mount_back_at_another_place_is_synced_there` now
   asserts the exact set of listings (`no_longer_shared` and home's
   `Team` as `name_clash`, nothing else); both fail without the fix
   (shown: `not_selected` on `Team/a.txt` and `Team/mine.txt`).
2. The lead's ruling on (p): a folder refused `e2ee_required` is listed
   once, as the folder, and what it holds is held by that listing. The
   engine already did so (the folder's items wait for it, inside its
   listing); `p_a_top_folder_refused_e2ee_required_is_listed_and_blocks_nothing`
   now holds a file and a folder with a file inside, and asserts the
   listing set exactly. No change to the engine.

The proof on this commit: the core's 418 tests, the store's suite with
the crash test (19 and 1), fmt and clippy as CI runs them: all pass; the
30 properties and regressions at PROPTEST_CASES=20000 (release): all
pass, 142.2 s.

## 2026-11-29 (late evening): the lead's rulings Q1 to Q3 (core-fix, after 2b41769)

A separate commit on top of what the delta review reads (dc8b88e to
2b41769). The rulings are in docs/decisions.md (2026-11-29, "the lead's
rulings Q1 to Q3"); the planner's invariant text says Q1 and Q2.

1. Q1, a lost database and a share's folder still holding files: the
   folder is adopted when every item in it is the mount's at the same
   path (files by the same known hash, folders as folders), else listed
   `mount_place_taken` with nothing uploaded and nothing touched
   (`Planner::mount_place_taken` now answers `Taken::Free`, `Listed` or
   `NotYet`; `same_as_on_hearth`; decided once the listing is whole, and
   a decision waiting on an unhashed file is woken by its hash). Tests
   `q_rulings::q1_a_shares_folder_equal_to_the_share_is_adopted_after_a_lost_database`
   (converged, nothing sent, no conflict copy) and
   `q_rulings::q1_a_shares_folder_that_differs_is_listed_after_a_lost_database`
   (a file edited, a file added: listed, nothing sent, the folder as it
   was, the share's file unchanged). The first fails with adoption undone;
   the second holds the line the other way.
2. Q2: `o_c` covered `team` synced before the mount came; the unsynced
   case is new and was wrong: the person's new `team` matched the mount's
   place by the volume's key and was listed `mount_place_taken`. A
   mount's place is now its exact name (NFC). Test
   `q_rulings::q2_an_unsynced_team_where_a_mount_team_arrives_goes_up_into_home`
   (macOS and NTFS rules: `team` up into home, nothing into the share,
   `name_clash` listed, no `mount_place_taken`); it fails matched by key.
3. Q3: a mount that left and came back at another place took its old
   folder again as its root (R6's return), so the folder went to the new
   place with what the person had put in it meanwhile. Now the mounts answer gives it a folder of its own at
   Hearth's place; the old one passes to the home mount, shut out and
   listed `no_longer_shared`. Test
   `q_rulings::q3_a_departed_mount_back_at_another_place_is_synced_there`
   (the share's file at `Team (2)`, the person's file only in the old
   `Team`, nothing of it sent, `no_longer_shared` and home's `Team` as
   `name_clash` listed); it fails with the old branch.
4. Recorded, nothing built: the `Swapping` flush stays (ruling (b)); the
   place condition stays as a guard; the (p) retry waits for contract (q).

The proof on this commit: the core's 417 tests, the store's suite with
the crash test (19 and 1), fmt and clippy as CI runs them: all pass; the
30 properties and regressions at PROPTEST_CASES=20000 (release): all
pass, 116.9 s.

## 2026-11-29 (evening): ready for the delta review (core-fix)

Built against the plan and contract at Hearth 4a7f1208 (through (p));
`CONTRACT` not moved (it moves to 4a7f1208 at the merge).

What changed after dc8b88e, by commit (each item is in the entries
below with its test):

- 3c4dd2e the journal read by index (entry "after dc8b88e", 1).
- df554ef findings 2 and 14; 5a5cc69 findings 1, 3, 7; d17e1ee findings 4
  and 8 (entry "after dc8b88e", 2 to 4).
- 202a579 finding 5 and note 25; 4a2da3a finding 9; 145392f finding 10;
  1789f25 finding 11; 2b9aa93 findings 12 and 13; 8bb7177 finding 15
  (entry "(later)", 1 to 7).
- 91a7aaf E48; b8e0308 E49; 99ac203 the regressions of 5, 12, 13 shown
  failing before their fixes; 81d155f and c95ad0a the lead's ruling on
  which folder becomes a mount's root; 04239cb speed change 2, the test
  kit's free-space counter and the indexed wake and in-flight reads
  (entry "(night)", 1 to 7); 279fb1b its figures.
- 0a9dc8f contract (o) (the lead's three tests), E50, the benchmark's
  progress lines, the first million-file run recorded; 8be9cba speed
  change 3, one flush for many transfers, and the witness by paths,
  entries and places; 652b564 the rule's own cost cut and the test kit's
  Hearth made fit for a million files; 83a65b1 this entry and the
  figures; then the test kit's disk made fit for a million files and the
  million-file figure, the two property failures, and contract (p)
  (entry "(afternoon)", 7 to 9).

Every public change, for crates/fs, crates/remote, crates/sim, crates/cli
and anyone implementing `Store`:

- `Store`: required methods `op`, `op_count`, `count_runnable_ops`,
  `runnable_ops`, `ops_in_states`, `transfer_bytes_left` (3c4dd2e);
  `apply_unsynced`, `sync`, `ops_of_node`, `swaps_holding`,
  `earliest_retry_after` (04239cb). `MemStore` has all of them, and
  `MemStore::lose_unsynced`, `unsynced_batches`, `witness`
  (`DurabilityWitness`). Nothing new is required of a `Store` after
  04239cb.
- `ErrorCode::E2eeRequired` (contract (p)): an exhaustive match on
  `ErrorCode` needs an arm; crates/remote parses codes through
  `ErrorCode::parse`.
- `Write::about` and `WriteAbout` (8be9cba): what a write is about, one
  exhaustive match; `WriteAbout::Counter` for the id counters.
- `Engine::flushes` (8be9cba): how many flushes the engine asked for.
- The witness (8be9cba, module `memstore::witness`):
  `DurabilityWitness::allows_disk(&DiskCall, key)` and
  `allows_hearth(&HearthCall)` replace `allows(temp, read)`;
  `memstore::{DiskCall, HearthCall}` are new. A simulator that asks the
  witness itself must move to them (the test kit's disk and Hearth do).
- The test kit (feature `testkit`): `FakeRemote::legacy_home_folder`,
  `move_mounts_off_taken_names` (0a9dc8f), `client_write_new_files`
  (652b564), `FakeRemote::e2ee_required` (contract (p));
  `FakeFs::rename_noreplace` checks "into itself" by the
  target's path (no change of behaviour); the fake Hearth refuses a write onto a mount's name with 409
  `exists` naming the mount's root (0a9dc8f); `FakeFs::durability`,
  `FakeRemote::durability`, `FakeFs::trash_answer_lost`,
  `FakeFs::used_bytes_walked`, `FakeMount::prompt`,
  `FakeRemote::new_storage_epoch` (earlier); `FakeFs::used_bytes` is a
  counter; the disk undoes an unflushed rename or exchange at a power cut.
- `RemoteRow::source` with `RowSource`, schema 12 and 11 (a store of
  version 10 or 11 migrates); `OpRow::runnable_at`.
- `MetaKey::ForgottenMounts` (stored `forgotten_mounts`); the SQLite store
  writes one row of its own, `durable_mark`.
- `ProblemKind::MountPlaceTaken` (`mount_place_taken`, stored code 27):
  an exhaustive match on `ProblemKind` (the simulator's judge has two)
  needs an arm. A home entry whose exact name a mount's root holds is now
  listed `name_clash` (E50), not left to a wait and listed `Stuck`.
- `Fs::exchange` says it is not durable by itself (df554ef).
- The durability boundary (docs/core-design.md): batches commit unsynced;
  a call to the outside flushes first unless it is a file transfer's off
  the pending batches' items and places, the root check's reads, or a
  download's step on its own temporary file; a step whose write Hearth
  refused for the state it assumed ends durable.
- Nothing in crates/remote's or crates/fs's traits changed shape.

Decisions left to the owner:

- After a lost database a share's folder that still holds files is
  listed `mount_place_taken` rather than resynced by content, until the
  person moves it away (docs/decisions.md, 2026-11-29). Nothing is lost.
- One flush a file remains on disk: each download's `Swapping` row,
  written and used in the step that swaps, because R24 keeps the look at
  the target and the swap in one step. A step boundary between them would
  let those flushes group as well; it changes R24's step and needs a
  ruling (docs/performance.md, 2026-11-29 (afternoon)).
- The rule's place condition is reached by no end-to-end test (the
  planner's order makes it unreachable today); it is kept as a guard,
  with its unit test and the witness's path rule behind it.
- Plan 7.9's 6 ms a file: the engine's own cost on disk is now 4.95 ms
  at 1,000 in flight and 3.18 ms at 50 on the loaded server, before the
  network, for a download; the upload and the network are for the
  release runners.
- Contract (p): nothing tells a device that the encryption policy was
  lifted, and the slow timer does not try a `refused` item again (R25),
  so a refused top folder waits for the person to change it (a rename,
  a move). Whether the slow timer should try `e2ee_required` again, as
  it does a lock or a full quota, is for the owner or a contract note.
- The planning pass still reads the journal whole (it needs all of it).

The proof on the head: the core's 413 tests (kill-and-restart tests
among them, the witness on every call), the store's suite with the crash
test (19 and 1), fmt and clippy as CI runs them (the workspace, pedantic
in core and store): all pass. The 30 properties and regressions at
PROPTEST_CASES=20000 (release, the power-cut property among them): all
pass, 134.5 s. The first sync of a million files: 3.67 ms a file in
memory (docs/performance.md).

Next: the delta review; `CONTRACT` to 4a7f1208 at the merge; sim-fix to
build against `Store`'s methods of 04239cb and the witness's new calls,
and to replay E50's scenario on the merge.

## 2026-11-29 (afternoon): contract (o), E50, the million-file run (core-fix, after 279fb1b)

Built against the plan and contract at Hearth f6fb4f35 (through (o)),
and from item 9 on at 4a7f1208 (through (p)); `CONTRACT` not moved (it
moves at the merge).

1. The million-file first sync started on 279fb1b (in memory, 1,000 in
   flight) was stopped by its time limit, 14,000 s, without a result:
   docs/performance.md, 2026-11-29 (night). The benchmark now prints its
   progress every 200,000 steps, so a stopped run says how far it got.
2. Contract (o), "A mount's name". The test kit's Hearth keeps it
   (`FakeRemote::name_holder`: a create, folder, move or upload onto a
   name a mount holds in that folder is 409 `exists` with the mount's
   root entry), and can make data from before (o)
   (`FakeRemote::legacy_home_folder`) and move mounts off taken names at
   its start (`FakeRemote::move_mounts_off_taken_names`). The lead's three
   tests, in `tests::o_mount_names`:
   - `o_a_409_exists_naming_a_mount_root_is_listed_and_not_sent_again`:
     the person's `Team` with a file, its `mkdir` planned, the share
     arriving at `Team` before the request; the 409 names the share's
     root, the folder is listed `mount_place_taken`, `make_folder` was
     sent once and not again, nothing of the folder is on Hearth, and once
     the person moves it away it syncs to their files and the share comes
     down.
   - `o_b_a_mount_whose_path_changes_is_moved_on_the_disk_with_no_download`:
     the share's path becomes `Team (2)`; its folder moves on the disk
     with what it holds; no read and no write is sent.
   - `o_c_team_beside_a_mount_team_on_a_case_folding_disk_is_listed_as_r42`
     (macOS and NTFS rules): the person's `team` stays and syncs, the
     share is listed `name_clash`, nothing of either moves.
   The engine needed no change for these three: what (o) says a client
   meets was already handled (the 409 by E23's read before a repeat and
   the ruling on E49; the path change by the mounts answer's replan; the
   case clash by R42). How each was shown to test what it names, by
   undoing the code it rests on: with the test kit's Hearth taking the
   write onto the mount's name (as before (o)), (a) fails; with the
   mounts answer not replanning a mount whose path changed, (b) fails
   (and E50's below); with R42's clash for a holder that stays turned
   into a wait, (c) fails. Each passes with the code as it is.
3. E50 (simulator, `world/c2-a-mount-on-a-home-name-is-moved-off-it` on
   sim-fix): home's own `Team` arrived while the share's root held that
   exact name (data from before (o)); the planner made it wait for the
   holder to leave, and a mount's root never moves by sync (5.2), so it
   was listed `Stuck` (the planner's fault listing), its wait dropped;
   when Hearth then moved the share to `Team (2)` nothing woke it, and it
   stayed `Stuck`, never coming down (the world's I10 and I8). Replayed
   on sim-fix 2615a5b before the fix: as the finding says. Now a mount's
   root at its place holding exactly the name is a clash
   (`Planner::check_local_target`): the home entry is listed `name_clash`
   and looks again when the root changes; the mounts answer's new path
   marks the root, which wakes it (`Engine::commit`'s clash wake). Test
   `tests::o_mount_names::e50_a_mount_moved_off_a_home_name_syncs_both`
   (three ways: both changes seen at once; home's folder seen first, then
   the move, listed `name_clash` in between and never `Stuck`; the same
   with a file in home's folder); it fails without the fix (shown by
   undoing it: the second way ends with `Team` listed `Stuck`), and
   passed before it only the first way. The simulator cannot replay it on this
   branch's head (sim-fix does not yet build against the `Store` methods
   of 04239cb); sim-fix's merge does that.

4. Speed change 3, the lead's ruling on grouping (docs/core-design.md,
   "The durability boundary", rules 2 and 3; docs/decisions.md,
   2026-11-29, "one flush for many transfers"). No group is planned
   ahead and the scheduler's order is untouched (the steps are the same,
   25,117 for the benchmark's 5,000 files before and after); only where
   the flushes fall moved.
   - A step of a file's transfer (download, upload; the node a file in
     every picture) carries its footprint (`Engine::begin_step`,
     `end_step` around `run_op`), read when its first call meets batches
     pending; folders' chains up are kept until a batch writes a node in
     them: its node, the
     folder it goes into, every folder above either (disk, Hearth, base),
     and the places it names (its own name and the one it goes to, on the
     disk and on Hearth). Its calls go ahead without a flush when every
     batch pending wrote single items only and none on the footprint, and
     gave or took none of its places (engine/durable.rs:
     `pending_nodes`, `pending_places`, `pending_wide`).
   - What a write is about, in one exhaustive match: `Write::about`,
     `WriteAbout` (`Node`, `Nodes`, `Op`, `Counter`, `Everything`). The id
     counters count as nothing (`Counter`): written in the batch whose
     rows use their ids.
   - The root check's two reads (marker, volume) go ahead of item batches
     (`Engine::outside_to_read_root`): each planning pass that planned a
     download flushed for them.
   - Flushes in the benchmark (5,000 files, 1,000 in flight): 29,111 on
     279fb1b, 13,231 with the footprint alone, about one a file with the
     counters and the root reads (2,075 for 2,000 files). What remains is
     each download's own `Swapping` row before its rename, written and
     used in one step (R24 keeps the look at the target and the swap
     together); splitting that step is the next saving, not done here.
   - The witness (crates/core/src/memstore/witness.rs, new module of
     memstore): told by the store what each batch wrote as the outside
     names it (paths before and after, entries, places, a download's
     temporary file, or wide), asked by the test kit's disk and Hearth at
     every call with what the call names (`DiskCall`, `HearthCall`;
     `DurabilityWitness::allows_disk`, `allows_hearth` replace `allows`).
     Shown to catch a violation, each by undoing one condition in the
     engine: footprint nodes ignored, 345 of 407 core tests fail on the
     witness (the disk's `create`, Hearth's `read`, `rename_noreplace`);
     wide batches ignored, 162 fail (`read_marker`, `replace_content`);
     places ignored, only the rule's own unit test fails
     (`engine::durable::tests::a_transfer_waits_for_a_place_it_names_given_or_taken`):
     no end-to-end test reaches that case, since the planner plans a step
     onto a name only after the batch that freed it, and its own rows come
     after (the witness's path rule would catch it if one did).
   - Tests: `engine::durable::tests` (six: another item's rows, its own
     rows, a folder above, a place given or taken, a wide batch, a
     folder's step and a start). The whole core suite, the power-cut
     property and the kill tests pass with the witness on every call.
   - Public changes: `Write::about`, `WriteAbout`; `Engine::flushes` (the
     benchmark prints it); `memstore::{DiskCall, HearthCall}`,
     `DurabilityWitness::allows_disk` and `allows_hearth` (`allows` is
     gone); the test kit's `FakeFs` and `FakeRemote` ask per call.

5. The rule's own cost, measured and cut (the first form, 8be9cba, was
   slower in memory than before it: 2.58 against 2.28 ms a file, and
   4.20 against 3.17 in a second pair at a higher load). The footprint
   is now read only when a transfer's call meets batches pending that
   are not its own and not wide, once a step; folders' chains up (with
   their entries on Hearth) are kept in memory until a batch writes a
   node in one (`chains`, `chain_entries`, `chained`, emptied together);
   a node's earlier places are read once between two flushes (`noted`),
   and the step's own from its footprint. Test
   `engine::durable::tests::a_chain_is_read_again_after_a_folder_moves`.
6. The test kit's Hearth, for the million-file benchmark: `below` (every
   listing page, every move into another storage, every removal) scanned
   all entries once per folder under the top, 10^10 entry visits a page
   for a million files in 10,000 folders; and the benchmark's set-up
   (`client_write` per file) searched every entry for each name, 10^12
   visits for a million. Neither is the engine's cost, and together they
   are where the stopped run's hours went. `below` now groups children
   in one pass; `FakeRemote::client_write_new_files` writes a tree
   through its own folder index (`create`'s last step, `insert_entry`,
   shared), and the benchmark uses it. The world it builds is the same
   (the same ids and numbers in the same order: the step counts are
   equal). Both columns of docs/performance.md's new figures run with it.
7. The test kit's disk, found by the million-file run on 652b564 (10 ms a
   file at 80,000 files, 16 at 120,000): `rename_noreplace`'s check that a
   folder does not go into itself found each folder's parent by searching
   every inode, so every download's rename cost the whole disk. It now
   resolves the target path's own folders. Test
   `testkit::fs::tests::a_rename_into_itself_is_refused`. The million-file
   first sync then ran in 3,674.8 s, 3.67 ms a file
   (docs/performance.md, 2026-11-29 (afternoon)).
8. Two failures of the properties at PROPTEST_CASES=20000 on the head
   with item 7 (the run before, on 652b564, passed; the cases are drawn
   at random each run):
   - `random_changes_during_a_sync_converge_and_lose_nothing`: the
     witness failed a download's `stat` of `b/g.txt` while a batch was
     pending that only parked the person's new `b/g.txt` (`Wait`). The
     engine's rule was right (that file's pictures were durable, nothing
     gave or took the place); the witness counted the planner's
     bookkeeping (dirty marks, waits, listings), which no call reads, as
     touching the node's path. It no longer does. Regression
     `props::regression_a_stat_with_a_batch_pending_on_its_path`.
   - `random_changes_with_power_cuts_lose_nothing`: a `create_file` went
     out three times, the third with no news since Hearth's 409 `exists`
     to the second (E23). Traced: the first succeeded and a cut took its
     record; the start sent it again (8.5's repeat), answered 409 with its
     own bytes and settled; a second cut took that settling, and the next
     start sent it a third time. It fails on 0a9dc8f too (before speed
     change 3), so it came with speed change 2 (04239cb), which let a
     refusal's handling stay unsynced. Now a step whose write Hearth
     refused for the state it assumed ends durable (`engine::noting`, a
     pass-through of Hearth for the step that notes such refusals; one
     flush after a rare answer). Regression
     `props::regression_a_refused_create_sent_again_after_power_cuts`.
   Both shrunk cases fail on the code before their fixes (shown).
9. Contract (p) (Hearth 4a7f1208, the organisation's encryption policy):
   a plain folder made directly in home's root is refused 403
   `e2ee_required`. `ErrorCode::E2eeRequired` (new) is classified as a
   wait for a change, listed `refused` with Hearth's own words as the
   reason; nothing else waits for it. Before it the code was unknown and
   acted on by its class (1.8), which listed it already, but with the code
   before the words. The test kit's Hearth refuses so while
   `FakeRemote::e2ee_required` is set. Test
   `p_e2ee_required::p_a_top_folder_refused_e2ee_required_is_listed_and_blocks_nothing`
   (the folder listed with the reason, `make_folder` not sent again, a
   folder inside a folder, a top file and a file in a synced folder go
   up, the local folder kept; after the policy is lifted, a rename of the
   folder makes it). It fails with the code's parse removed (the reason
   reads `e2ee_required: ...`). Nothing tells a device that the policy
   changed, and the slow timer does not try a `refused` item again (R25):
   a question for the owner, below.

## 2026-11-29 (night): E48, E49, the checks left open, speed change 2 (core-fix, after 8bb7177)

Built against the same plan and contract (Hearth 8cf3ad8e, through (m));
`CONTRACT` not moved. One commit per item, each pushed.

1. E48 (simulator, seed e48-a-folder-the-web-retyped-holding-a-kept-edit-
   is-stuck), by the E10 and E38 ruling. The device renamed `d1` to
   `f10.txt`, the web made `f10.txt` a file; the device took the folder's
   children away and a program wrote into the second under its temporary
   name, so the look put it back. Hearth's file had decided, while both
   children were leaving, to wait for the folder to go; the folder, now
   staying, waited for the file to step aside; nothing in the file's rows
   changed to wake it, and both were listed `Stuck`. Now the folder, when
   it finds the file parked on it, wakes it to decide again
   (`Planner::check_remote_target`, R51's arm): it steps aside on Hearth
   as a conflict copy and the edit goes up. Test
   `faults::e48_a_folder_the_web_retyped_holding_a_kept_edit_syncs` (ext4
   and NTFS rules; fails without the wake). The seed passes on sim-fix
   0649fec merged with this branch, with the model. No public change.
2. E49 (simulator, seed e49-an-allowed-outside-mount-is-not-synced-after-a-
   rebuilt-instance), by the lead's ruling: the person's yes to an ask
   mount stands across a new instance they confirmed. The forgetting
   dropped every mount row, the choice with it, and the mount was never
   synced again, with no question. Now the allowed ask mounts' ids are
   kept (`MetaKey::AllowedMounts`, new, stored as `allowed_mounts`; no
   schema change) until the first mounts answer after it, which selects
   them again. The test found a second fault under it, for every mount but
   home: the mount's folder, still on the disk with its local picture, kept
   a node of its own; it was planned as a new folder of the person's own
   files at the mount's place, and the new root waited for its name,
   `Stuck`. A new mount's root is now the folder at its place when that
   folder holds nothing of Hearth's and is no other mount's root
   (`Engine::folder_at_new_mount`), as the scanner does for a folder it
   finds there first. Tests
   `guards::e49_an_allowed_ask_mount_stays_allowed_across_a_confirmed_new_instance`
   (with a restart between the confirmation and the mounts answer) and
   `guards::e49_a_shares_folder_is_its_root_again_after_a_confirmed_new_instance`;
   each fails with its half undone. The seed passes with the model. The
   test kit's mounts carry a `prompt` (`FakeMount::prompt`). (The key and
   the root's choice were reshaped by item 4.)
3. What the entry before left unverified, now run:
   - Finding 5's regression
     (`props::regression_a_file_moved_out_of_a_share_in_a_folder_moved_into_it`)
     fails on dc8b88e (the core-fix-base worktree, its own volume): the
     disk ends without `Team/moved/g.txt`, which Hearth keeps.
   - Findings 12 and 13: with `engine/exec/swap.rs` as it was at 1789f25
     (before 2b9aa93) and everything else as on this branch,
     `r53::r53_an_interrupted_member_edited_on_the_web_stays_the_operations`
     fails ("a transient base") and
     `r53::r53_a_circles_answer_of_another_kind_is_not_applied` fails ("an
     answer that cannot be true was applied"). Both pass with the fix.
4. The lead's ruling on the decision item 2 raised (which folder becomes
   a mount's root; docs/decisions.md, 2026-11-29). Only (a) the folder the
   store knew as that same mount's, or (b) one holding nothing the person
   made. A folder of the person's own with content is never taken: it and
   the mount's root are listed `mount_place_taken`, nothing is sent, the
   folder is untouched, and the mount is made once it is moved away.
   - `MetaKey::AllowedMounts` became `MetaKey::ForgottenMounts` (stored as
     `forgotten_mounts`): each mount's id, its folder's node and the ask
     mount's yes. The mounts answer takes the node as the root only when
     its folder is still at the mount's place (`Engine::known_folder_of`,
     replacing `folder_at_new_mount`).
   - The scanner took a new folder at a pending mount's place as its root
     before reading it, so a person's folder made where a share then
     arrived sent its files into the share. Shown: the new test below,
     run on 99ac203, ends with `Team/mine.txt` uploaded into the share.
     The scanner now makes an ordinary node; the planner decides
     (`Planner::mount_place_taken`, in `pair` and for a new item at a
     pending mount's place in `check_remote_target`, which otherwise sent
     it into the mount around it under the mount's name).
   - New `ProblemKind::MountPlaceTaken` (`mount_place_taken`, stored code
     27; docs/observation.md). For crates/sim, crates/model and crates/cli:
     a new listing kind and its reason, "a folder of yours stands where
     <mount> would go".
   - Tests `guards::a_private_folder_where_a_share_arrives_is_listed_and_nothing_is_uploaded`
     (listed, nothing on Hearth, the folder as it was; then moved away and
     the share made), `guards::an_empty_folder_where_a_share_arrives_is_its_root`,
     and E49's two above (its own folder adopted).
   - For the owner: after a lost database the store knows no mount's
     folder, so a share's folder still holding files is listed rather than
     resynced by content until the person moves it away (nothing is
     lost).
5. Speed change 2: fewer durable commits (docs/core-design.md, "The
   durability boundary", which says the rule and why it keeps I11).
   Items 5 to 7 are one commit: the test kit's disk carries the
   boundary's check and the counter in the same calls, and the store's
   new reads came with the new writes.
   - `Store::apply_unsynced` (a batch whole, not yet durable: a power cut
     loses only a suffix of those since the last flush) and `Store::sync`
     (everything durable). SQLite commits the first under
     `synchronous=NORMAL` and flushes the log in `sync` by a commit of its
     own row under `FULL` (`durable_mark`, read by no one; no schema
     change). `MemStore` keeps the undo lists of the batches since the last
     `sync`; `MemStore::lose_unsynced(keep)` is the power cut.
   - The engine commits every batch unsynced and makes everything durable
     before any call to the outside (`Engine::outside`, engine/durable.rs),
     the one exception a download's step on its own temporary file once
     its row naming the file is durable (`Engine::outside_for_temp`); the
     person's and host's calls that commit are durable before they
     return, and so is everything when a step answers idle or paused; a
     new engine counts the store as not durable until its first call out.
   - The test kit checks the rule from outside the engine: the store's
     witness (`MemStore::witness`, `DurabilityWitness`) is held by the
     test kit's disk and Hearth (`FakeFs::durability`,
     `FakeRemote::durability`), which fail the test on any call made with
     a batch pending, but rule 2's. Every core test runs with it
     (`tests::setup`, `tests::new_store` for a lost database). Mutant: with
     `Engine::outside` not syncing, 30 of the r52 and power-cut tests fail
     on it.
   - Tests: `props::random_changes_with_power_cuts_lose_nothing` (power
     cuts of the disk and of a random suffix of the unsynced batches at up
     to three random steps; I1, I4, I5 after every step, I3 on every
     planned write, convergence and nothing lost at the end);
     `memstore::tests::a_power_cut_loses_a_suffix_of_the_unsynced_batches`;
     the conformance suite's random batches now go in durable or not, with
     syncs between (both stores, compared with the reference); the crash
     test kills a writer of unsynced batches too.
   - For crates/sim, crates/fs, crates/cli and anyone implementing
     `Store`: `apply_unsynced` and `sync` are required. A host that wants
     its power cuts to lose what a real one would calls
     `MemStore::lose_unsynced`; a simulator that does nothing keeps the
     old meaning (a cut loses nothing committed).
6. Item 4: the test kit's free space. `FakeFs::used_bytes` walked every
   file at each call (each write of a download asks for free space), so
   a first sync of n files cost n times the tree. It is now a running
   counter kept at every change of a file's content and of what a folder
   holds (`FakeFs::link`, `unlink_name`, `set_file`, write and truncate),
   with the walk kept as `used_bytes_walked`. Tests
   `testkit::fs::tests::the_used_bytes_counter_is_the_walk` (every kind
   of change, a power cut among them) and the power-cut property, which
   compares the two after every step.
7. The remaining whole-journal reads, indexed where a step makes them
   often: an idle engine's next wake (`Engine::next_wake`: the earliest
   retry after now, `Store::earliest_retry_after`, index `op_retry`, and
   each hash mismatch's node, `Store::ops_of_node`, index `op_node`) and
   the three answers that asked whether one node was in flight
   (`Engine::in_flight`: `ops_of_node` and `Store::swaps_holding`, index
   `swap_member_node`). New `Store` methods `ops_of_node`,
   `swaps_holding`, `earliest_retry_after`, in both stores and the
   conformance suite. Still whole: the planning pass (it needs every node
   in flight, every name an operation is about to take and every
   creation's possible echo, which is the journal), and the rare reads at
   a start, a resync, a replaced root, a clock set back, a scan's moving
   names and a folder's delete on Hearth.

## 2026-11-29 (later): findings 5, 9 to 13 and 15 (core-fix, after d17e1ee)

Built against the same plan and contract (Hearth 8cf3ad8e, through (m));
`CONTRACT` not moved. One commit per item, each pushed.

1. Finding 5 (the 20,000-case seed 6090435533843523561 of
   `random_changes_with_an_ignored_name_and_a_share`). The predecessor's
   reading was close but not the trace: a step-by-step run shows the
   device's first move (`Team/f.txt` to `a/g.txt`, share to home) answered
   with a home number, and the row kept the share as its mount; the second
   move (`a` into the share) left `a`'s row at home. The home marker of
   that move then departed `a` and, through it, `g.txt`'s row (held in the
   share, so another mount's row), the share's upserts at the lower share
   number were ignored as stale, rule 7 resolved the departure as a
   removal, and E34 unlinked the copy. Fixed at the root, by contract 6.6
   alone (docs/core-design.md, "Which reading set a remote row"):
   - an answer's row (and a refusal's entry) names the mount its parent is
     in (`Engine::mount_of_answer`); a move's answer into another mount is
     rule 4 for an answer: the node moves, and a folder is listed there in
     the same batch;
   - each remote row keeps which reading set it (`RemoteRow::source`:
     `RowSource::Feed`, `Listing`, `Answer`; schema 12, test
     `a_version_11_database_migrates_with_its_remote_pictures_from_the_feed`);
   - a marker judges only rows of its own mount, and their subtree in that
     mount; at the same number a row a listing set is newer (rule 6);
     rows an answer set are never "kept aside" (rule 3).
   - Test `props::regression_a_file_moved_out_of_a_share_in_a_folder_moved_into_it`.
   - Note 25 with it: the migration's nine copied blocks are one loop.
   - For crates/sim and anyone writing `RemoteRow`s: the new field `source`.
2. Finding 9: a removal from the disk is unlinked on the pictures' word
   only for a `trashed` marker; that a current file holds the content is
   asked of Hearth at that moment (`hashes_have`), the unselect case
   included. Test `guards::finding_9_unselecting_asks_hearth_before_it_unlinks`.
3. Finding 10: the test kit's E23 watch clears a refusal only on news about
   an entry it names (a feed or tree page naming it or its folder, a read
   of it), never on another mount's feed or the mounts list; it watches
   412 `epoch`, 423 and `upload_finish`, and its keys carry the epochs.
   The property runs pass with it.
4. Finding 11: the test kit's Hearth has an epoch per storage (cursors,
   the mounts answer, pages), judges a write's every named epoch against
   the present ones, and can restore one storage alone
   (`FakeRemote::new_storage_epoch`). Test
   `e30::e30_a_move_into_a_share_restored_alone_is_refused_for_its_epoch`.
5. Finding 12: an interrupted member whose condition fails while it is
   still under the transient name (edited on the web) takes the entry's
   present state and condition and stays the operation's, listed. Test
   `r53::r53_an_interrupted_member_edited_on_the_web_stays_the_operations`.
6. Finding 13: the circle's answers are held to rule 9 (`Sent::Cannot`:
   another kind, a folder made under a held id, a move answered at another
   place; `swap_verify` checks the kind too), and a `Fail::replan` of a
   circle's step goes through `swap_drop`. Test
   `r53::r53_a_circles_answer_of_another_kind_is_not_applied`.
7. Finding 15: the test kit's disk can lose the answer of a trash call that
   took effect (`FakeFs::trash_answer_lost`). Tests
   `r52::finding_15_a_stop_inside_a_deletes_trash_call_is_finished_at_the_start`
   and the replace's twin: the journal shows `Trashing`, and the restart
   neither reads the folder again nor waits on a missing item.

## 2026-11-29: after dc8b88e, for the delta review (core-fix)

Everything below is new after dc8b88e (the head the second review read),
one commit per item, each pushed. Built against the same plan and contract
as dc8b88e; `CONTRACT` not moved.

1. The journal read by index, not whole (docs/performance.md,
   2026-11-29). In memory the first sync of 5,000 files goes from 102.8 s
   to 16.9 s on the same machine, the same steps.
   - New `Store` methods: `op`, `op_count`, `count_runnable_ops`,
     `runnable_ops`, `ops_in_states`, `transfer_bytes_left`; `OpRow::
     runnable_at`. In `MemStore`, the SQLite store and the conformance
     suite (`journal_reads_agree_with_the_whole_journal`, and `dump`
     compares both stores on them in the random batches).
   - The executor's choice moved to `engine/choose.rs`; test
     `engine::choose::tests::the_indexed_choice_is_the_whole_journals_choice`
     (the old whole-journal choice kept in the test as the reference).
   - Schema 11 (indexes only): `op_retry`, `op_runnable`, `op_state`,
     `dirty_ready`, `remote_departed` on the node; test
     `a_version_10_database_migrates_with_its_rows_and_new_indexes`.
   - The SQLite connection keeps 128 prepared statements.
   - For crates/sim and anyone implementing `Store`: the six methods
     above are required (`MemStore` has them).
2. Review 2026-11-29, findings 2 and 14 (and mutants B1, B4, B5). A
   replace's exchange is flushed (both folders) before it is recorded
   `Swapped`, and the check of what the temporary name holds compares the
   file id with the download's: the download itself there means the swap
   is not, and the operation goes back to `Verified`. The test kit's disk
   now keeps a rename or an exchange undoable by a power cut until both
   of its folders are flushed (an exchange was never undoable before).
   `Fs::exchange` says it is not durable by itself. The flush in
   `download_take_away` is gone: the swap is durable before that step.
   Test `r52::r52_a_stop_at_any_call_of_a_replace_loses_nothing` (the
   missing case: a replace on a mount with versions) fails on dc8b88e's
   code with the new disk, as does the outside mount's replace; mutants B1
   (a rename's leaving folder not flushed) and B5 (`delete_examine`'s
   flush) now fail e28, e33 and the r52 stop-at-every-call tests. Either
   guard of the swap alone passes them (they are two guards of one fault).
   For crates/sim: the simulator's disk should undo an unflushed exchange
   too.
3. Review 2026-11-29, findings 1, 3 and 7.
   - 1: a replace whose trash was refused and whose swap back then meets
     a target the person changed (saved over, removed) puts the old file
     back as a removal's is (at its name when free, else beside it as a
     conflict copy) and never ends with it under the temporary name; a
     refused trash is listed only when the file is back at its own name
     (`delete_put_back`, for removals too); after a swap back, the
     target's picture is written only when it is the old file unchanged,
     else its folder is read. A node whose local picture a batch writes
     leaves the scanner's missing set (`Engine::commit`): otherwise the
     quiet rule dropped the picture of the file just put back, and the
     next read made a second node for it (found by the test below). Tests
     `r52::finding_1_a_swap_back_that_meets_a_removed_target_puts_the_old_file_back`,
     `r52::finding_1_a_swap_back_that_meets_a_saved_over_target_keeps_both`.
   - 3: `settle_missing` checks the root (`root_is_ours`) before it drops
     any picture, and pauses with the missing items kept. Test
     `guards::finding_3_a_missing_item_under_a_replaced_root_is_never_settled_gone`.
   - 7: `fail_op` keeps every operation that may hold something under its
     temporary name (`startup::may_hold_under_temp`: R24's window and
     R52's `Trashing`, `Restoring`). Test
     `r52::finding_7_a_failed_look_in_the_trash_step_keeps_the_operation`.
4. Review 2026-11-29, findings 4 and 8.
   - 4: news that marks nodes dirty (a feed or listing page, a folder
     read, a hash: `Engine::news_counts_ahead_again`, counted by
     `Engine::dirty_marks` in `commit`) lets the next cut pass count ahead
     again, so every burst of a counting period is asked about before its
     first removal, also while an item waits for ever. Test
     `r52::finding_4_a_later_mass_change_pauses_before_its_first_removal_while_an_item_waits`.
   - 8: a 428 for missing epochs, when the store had no record of sending
     them, records the flag and plans the item again at once (`fail_op`);
     a 428 to a write that carried them stays listed. Test renamed
     `e30::e30_a_428_for_missing_epochs_sends_the_item_again_with_them`
     (it no longer writes the file a third time).

Not done yet (next, in this order), each with the review's text:

- Finding 5, diagnosed, not fixed. The trace (the review's seed, step by
  step) shows no new node: node 7 (`Team/f.txt`, entry 106) is moved by
  the device to `a/g.txt` and folder `a` into `Team/moved`. The folder
  listing of `a` in the share (`tree`) delivers 106 at seq 7; the share's
  feed read after it (from the older cursor) then applies the departure
  marker of the first move, also seq 7, because `gone` skips a marker only
  when the held seq is greater (`r.seq > seq`), and rule 7 drops the
  remote picture. The planner then sees "deleted on Hearth", E34's
  `hashes_have` finds 106's own content, the copy is unlinked, and 106,
  held by no node, never comes down. The root to fix: a marker older than
  what a listing showed must not be applied (the seq tie cannot order a
  marker against a folder listing, since moving a folder does not
  renumber its children, and the move's answer left the row's mount at
  the share). To be decided with care: the row's mount after a move's
  answer, and the tie in `gone`.
- Findings 9 to 15 and the notes, then change 2 of the speed brief
  (fewer durable commits), then the full proof and the figures.

## 2026-11-28, late night: core-fix is ready for review (core-fix)

Head: the commit that adds this entry. Built against the plan at Hearth
main 79c1a8ac (read at bf045a74, which holds it) and the contract (m) at
8cf3ad8e; `CONTRACT` not moved (the lead moves it at the merge).

The proof, on this tree (target/final-proof.log in the worktree, not
committed): `cargo fmt --all --check` clean; clippy as
.forgejo/workflows/ci.yml runs it (`--workspace --all-targets --locked
-- -D warnings`) clean; the pedantic group on core and store, no warning;
every core test (374) and the store's (16 contract tests, the crash test);
the random-run properties at PROPTEST_CASES=20000, all 26. The first sync
of a million entries again: 52.3 s against 60 s (docs/performance.md,
2026-11-28, with the load), and the engine's own step measured for the
first time (the same entry).

Done on this branch since 9bb3836, each with its named tests (the entries
below): E39 on the slow timer (aa3802a), E40 (e94e4cd), E38 in the
device's order and E41's seed ruled (4f36c8d), E44 (a476473), E43
(3406ca9), E45 (e61a537), E46 (95c2e73), finding 15 (0170dfe), E47
(32ebcf1), the step's journal reads (this commit). Replayed on sim-fix by
the simulator's author with 95c2e73 merged: E38, E40, E43, E44, E45 pass
every judge; E46 every judge but the model's (MR-E46, the model's own).

Public changes crates/fs, crates/remote, crates/sim and crates/cli must
follow (all of the branch, from ebd7f92 on):

- `Fs::may_write_in(dir) -> FsResult<bool>` (E39, E47): the folder's
  permission read, never a probe write (`access(2)` `W_OK | X_OK`;
  Windows: the rights to add a file and delete a child).
- `VolumeRules::forms_distinct` (E40): true for ext4, btrfs, xfs; false
  for APFS, HFS+, NTFS, FAT; the file system crate probes it.
- The read-only listing of a new item begins `read_only_create:`
  (`plan::READ_ONLY_CREATE`); on a volume holding both spellings the
  device's other spelling is listed by its path (E40).
- More public functions are `#[must_use]`; `# Errors` and `# Panics` are
  written on the traits (finding 15). The conformance suite's
  `Rng::index`.
- The test kit: `FakeFs::read_only`, `FakeFs::may_write_in`.
- From before this session (the entry "where core-fix stands"):
  `ProblemKind::InUse`, `FakeFs::locked`, `fs::Meta::birth_ns`,
  `LocalRow::birth_ns`, `FakeFs::birth_times`, `mkdir_reusing_id`,
  `file_id_at`, `store::MetaKey::SessionTag` and `store::session_tag_of_
  marker` (schema 10), `Remote::ack`, `Store::problem`,
  `PauseReason::Forbidden`, `failure::StopReason::Forbidden`,
  `failure::classify_feed`, the parameter `root_ours` of `guarantees::
  i6_no_deletion_from_missing_root`, `FakeRemote::acks`, `listing_skips`,
  paging by id, its section 13, `relocate`; the fake disk's times on
  truncate and exchange.

Decisions left to the owner (with the lead):

1. The engine's step at scale (docs/performance.md, 2026-11-28): a step
   reads the whole journal to choose the next operation, and commits
   durably once; at the setting's 1,000 operations in flight that is
   about 5.6 ms a step on this server, hours for a first sync of a
   million files. Two changes would bring it down, neither made here:
   the next operation chosen by an indexed query of the store (a new
   `Store` method, every store and the conformance suite with it), and
   fewer durable commits per file (a transfer's chunks recorded less
   often, which moves I11's resume points: a durability decision).
2. E44's narrow case: a mount whose id another mount takes in the window
   after a lost database and before its folder is read is listed
   `NotSelected` once read, not `no_longer_shared`.

For the merge:

- The independent review of the whole diff against the contract (8cf3ad8e)
  and the 13 guarantees, by a second helper (AGENTS.md), and its findings
  answered.
- crates/fs implements `Fs::may_write_in` and probes `forms_distinct`;
  sim-fix already answers `may_write_in` from its faults (its author).
- The simulator's seeds replayed after the merge (E38 to E47); E46's
  model fault and E41's model I10 (a listing kept past its reason) are
  the model author's.
- Clippy's pedantic group moves into `[workspace.lints.clippy]` with the
  model's merge (the lead), with fs, remote and ffi's few warnings.
- A later change of the case-folding tables changes the stored name keys
  and needs a migration once real databases exist (finding 19).
- README, AGENTS.md, the Hearth roadmap and docs/todo.md updated at the
  merge (the lead's, per AGENTS.md).

## 2026-11-28, late night: E47, a removal the disk refused (core-fix)

From the simulator (seed e47-a-removal-the-disk-denied-is-not-tried-
again-when-allowed), the lead's ruling, E39's family: Hearth deleted
`d3/README` while the disk denied the device that file; the removal was
refused and listed `denied`, and never tried again, also after the right
came back and the folder was reported (E39's wake looked at Hearth's
children of the folder only, and the file is no longer Hearth's). Now a
read of a folder wakes the device's children listed `denied` too, and the
slow timer's look on the disk alone (`Engine::wake_denied_writes`, was
`wake_denied_downloads`) covers a waiting removal at the item's own
place. No request either way; the listing stays until the removal is
done. Test `faults::e47_a_denied_removal_is_tried_again_once_the_disk_
allows_it` (the folder reported, and no event at all; each half fails
without its part of the fix). No public change.

## 2026-11-28, late night: finding 15, clippy's pedantic group on core and store (core-fix)

The review's finding 15: AGENTS.md said pedantic was on and it was not.
It is now on in crates/core, crates/store and the store's test crates,
by a crate attribute, as the lead agreed (the workspace's lint table
takes it when every crate is clean: AGENTS.md, docs/decisions.md). From
about 600 warnings to none, with CI's clippy (`-D warnings`) clean:

- `# Errors` on every public function returning a result: the `Store`
  trait (reads and `apply` apart), the `Fs` trait method by method, the
  `Remote` trait with its contract section, the engine's calls, the
  views; `# Panics` on the conformance suite and the test kit's helpers.
- `#[must_use]` on the pure readers clippy names (105 places, most by its
  fixer).
- Every integer cast in the store is a checked conversion (`codec::int`,
  `codec::uint`, `codec::small`): a value out of range is a refused write
  or a corrupt row, never a wrap. Volume ids are stored bit for bit
  (`codec::volume_col`): the conformance suite's `u64::MAX` volume showed
  that a checked conversion would refuse a real device number. In the
  core, the casts left are item-level allows where the value provably
  fits (a remainder below a `usize`, a position in a short table, a day
  of the month), each with its reason.
- Item-level allows with their reasons for the long functions that keep
  one state machine, one table or one set of rulings in order, the
  structs whose flags are independent facts, the decision table's and the
  case-folding table's rows, and the planner's short names. No crate-wide
  allow.
- Smaller cleanups the lints asked for, none changing behaviour:
  `clone_from`, `let ... else`, by-reference parameters (the in-memory
  store moves its rows in, cloning only index keys), helpers that never
  failed returning plain values, `assert_empty` in the tests (it shows
  what a list holds when it is not empty), `write!` into strings.

All 373 core tests, the store's, and the random-run properties at 2,000
cases pass. Public change, for crates/sim and crates/fs: more public
functions are `#[must_use]` (a dropped result now warns); the conformance
suite's `Rng::index`. No behaviour changes.


## 2026-11-28, late night: E46, a folder renamed on Hearth out of an ignored name (core-fix)

From the simulator (quick 172; sim-fix target/u/e46.txt): Hearth's folder
`Thumbs.db` (an ignored name) with `Report.pdf` in it, then renamed on
Hearth to `Shown`. The folder came down; what it held did not, unlisted
(the engine's own I8). Its children had been planned `Clean` while their
folder's name was ignored (R21 leaves them out of the planner's input),
and the rename of the folder alone tells nothing of them. Now a folder
made on the disk from Hearth (`MkdirLocal`) plans again everything Hearth
holds in it; what waited for the folder was woken anyway, and nested
folders carry it down. Test `rulings_r20_r41::e46_a_folder_renamed_on_
hearth_out_of_an_ignored_name_comes_down_with_its_contents` (a file and a
nested one; fails before).

No public change.

## 2026-11-28, late night: E45, a file renamed inside a deleted folder (core-fix)

From the simulator (quick 15, 165; sim-fix target/u/s15-plain.txt), the
lead's ruling (an engine fault): the device deleted the folder `d2` while
the web renamed `d2/f5.txt` to `d2/other.txt`; the engine downloaded
`other.txt` again and made `d2` anew, undoing the person's delete. R8's
check (`Planner::moved_out_of_deleted`) took any change of place for a
move out of the deleted folder. By 3.5 row F only what the other side
edited or created there survives (rows B and E), and R8 only an item
moved out of the folder. Now a move counts only when the item's folder on
the other side changed and is not inside the deleted folder
(`Planner::below_on`): a rename within it, or a move into a folder below
it, goes with the folder, its content in Hearth's trash. Both sides
alike. Tests `faults::e45_a_file_renamed_inside_a_folder_the_device_
deleted_goes_with_it` (ext4 and NTFS rules, both orders of reading) and
`faults::e45_a_file_moved_within_a_folder_hearth_deleted_goes_with_it`
(renamed, and moved into a subfolder); both fail on the old reading; R8's
`rulings::r8_moved_out_of_a_deleted_folder_survives` passes. Quick 103
(a folder renamed into an ignored name, R21's delete, against a rename
inside it) is the same fault, by the simulator author.

No public change.

## 2026-11-28, late night: E43, a copy refused for a taken name (core-fix)

From the simulator (quick 131; sim-fix target/u/e43-1.txt), the lead's
reading: a new file whose content Hearth holds elsewhere goes up as a
server copy (9.6); another device had made a file of that name, and the
copy was refused 409 `exists`. Any refused copy fell back to a create
with the bytes, which met the same 409 in the same step. A 409 `exists`
is about the place ("8.5, else plan", details.entry says what holds it),
not the source. Now only a refusal about the source (404, 409
`hash_unknown`, 412, `is_folder`, `cross_storage`, `crypt_boundary`:
`exec::copy_refused_for_its_source`) is followed by the upload; any other
is the upload's own refusal (`upload_refused`): an entry of the same
content is adopted, another is planned as a creation conflict. Test
`faults::e43_a_copy_refused_for_a_taken_name_is_never_sent_again_as_a_
create` (same and other content; fails with the old fallback).

No public change.

## 2026-11-28, late night: E44, a left share listed before its folder is read (core-fix)

From the simulator (quick 73, 85; sim-fix target/arch-u/i10-seed73.txt):
after a lost database a share left after the engine had read the mounts
and before it had read the share's folder. `mount_left` listed the root
`no_longer_shared` at once; with no local picture yet and Hearth's
dropped, the observation showed it at the sync root's path "" for a step.
Now the leave lists the root only when it has a local picture; otherwise
the planner's listing of a left mount's root comes when the read brings
the folder in (R6). Test `rulings_r20_r41::e44_a_share_that_leaves_
before_its_folder_is_read_is_listed_at_its_folder` (no listing at "" at
any step, then `Team`; fails with the old listing). Left as is: a mount
whose id another mount takes (`rehome`) in that same window is listed
`NotSelected` once read, not `no_longer_shared` (the planner keeps that
word only for a root already listed); a listing's word, no data.

No public change.

## 2026-11-28, late night: E38 in the device's order; E41's seed ruled (core-fix)

Both from the lead, replayed on sim-fix 3bf969e (its core is 9bb3836's).

- E38, the device's order (seed e38-a-folder-retyped-on-the-device-
  whose-child-hearth-kept-is-stuck): the read of `n1.jpg` found
  `n2.jpg` missing, not yet confirmed; then the device turned the folder
  into a file, while the web edited `n2.jpg`. The child waited, while
  missing, on itself (`Planner::unconfirmed_on_the_way` reaches the node
  itself). Its local picture went with the retyped folder, so its
  confirmation removed nothing, and `remove_local_subtree` marks a node
  dirty only when it removes a picture: nothing woke it, and it was
  listed `Stuck`. Now every way out of `missing` (found, moved, confirmed
  gone) marks the node dirty (`scan::leave_missing`), and the module's
  invariant says so. Test `faults::e38_a_child_missing_when_its_folder_
  is_retyped_on_the_device_comes_down` (ext4 and NTFS rules; fails
  without the mark): Hearth's folder and the child it kept stay, the
  edit comes down, the device's file is an ordinary conflict copy,
  nothing listed. Not replayed on the simulator: sim-fix runs its own
  copy of the core, to be replayed there after the merge.
- E41's seed (e41-a-name-clash-of-the-device-renames-hearths-item): by the
  lead's ruling (a) the engine was right. A `name_clash` lasts only while
  its reason holds: once the person deleted their Kelvin-sign file and
  made a folder `kk`, the clash under the volume's rules had ended, and a
  folder here against Hearth's file at one exact name with no base is
  3.5's creation conflict (the file steps aside on Hearth, R11). The
  model's I10 keeping the listing past its reason goes to the model's
  author. Test `r42_r51::e41_a_clash_under_the_volumes_rules_ends_when_
  the_devices_item_goes`: no code change.

No public change.

Queued from the simulator author (abfb3ff22d263fd21) and the lead, next
after these: E43 (a copy refused 409 `exists` is planned again from the
entry it carries, never a create in its place), E44 (nothing listed at a
path before its folder is read: the root's "" for a mount gone after a
lost database), E45 (ruled an engine fault: a file renamed or moved
within a folder the other side deleted is deleted with it, its content
in Hearth's trash; R8's moved-out case kept).

## 2026-11-28, late night: E40, two spellings of one name in a read-only share (core-fix)

The lead's ruling on E40 (seed e40-two-spellings-of-one-name-in-a-read-
only-share-never-converge). Found on this head: the device's `Ångström`
(the Ångström sign, U+212B) and Hearth's composed one are one name in
NFC; Hearth's entry paired with the device's file and waited, unlisted,
for it to step aside as a conflict copy, which a read-only share can
never take (the device's file was listed `read_only`, and planned no
more). I8 failed for Hearth's entry.

Now, in a folder the device may not add to, Hearth's new file meeting
another spelling of its name held by the device's own unsynced item is
never met with a conflict copy, and the person's item is never renamed,
moved or removed (`plan::other_spelling_in_read_only`, at the pairing in
`check_local_target`):

- A volume that holds both spellings (`VolumeRules::forms_distinct`,
  ext4): Hearth's file comes down under its own spelling
  (`plan::comes_down_beside`). The disk's picture holds one item per name
  key, so when the download is recorded the device's item gives up its
  node in the same batch (`exec::holder_giving_way`, also the swap's
  name check) and stays on the disk, listed `read_only_create` by its
  path; the scanner lists it the same from then on (R4: the synced
  spelling keeps the node; `scan::yields_to_hearths_spelling`).
- A volume that holds one (APFS, NTFS as the engine treats it): the
  device's item keeps its node, listed `read_only_create`; Hearth's entry
  is listed `name_clash` (its reason names the device's spelling), and
  is planned again when the device's item changes or goes; then Hearth's
  file comes down.

The read-only listing of a new item now begins with its code word:
`read_only_create: not uploaded: the folder is read-only`
(`plan::READ_ONLY_CREATE`), as `read_only_edit` and `read_only_move` do.

Tests (crates/core/src/tests/e40.rs), both orders of the seed's events,
each fails with the planner's branch taken out: `e40_on_a_volume_holding_
both_spellings_hearths_file_comes_down_beside_the_devices` (then the
person removes their file and both sides are equal) and `e40_on_a_volume_
holding_one_spelling_the_devices_file_stays_and_hearths_is_listed`
(macOS and Windows rules; nothing asked of Hearth on later hints; then
the person removes or renames their file and Hearth's comes down).

Public change, for crates/fs and crates/sim: `VolumeRules::forms_distinct`
(true for `LINUX`, false for `MACOS` and `WINDOWS`), probed by the file
system crate; docs/core-design.md, "The engine and its loop". For the
simulator's adapter: Hearth's entry's listing is `NameClash` on its own
node (no local picture), with the device's spelling in its words; the
device's item is `ReadOnly` with the word `read_only_create`, on its node
(one spelling) or by its path (both spellings).

## 2026-11-28, late night: E39 on the slow timer, by a look at the disk (core-fix)

The lead's ruling on E39: the full rescan alone is too slow a retry. On
the slow timer the engine now looks again, on the disk alone, at the
place of each download listed `denied` (Hearth has a file the device
does not hold as synced): the folder is listed, the place in it looked
at, and the folder's permission read. Only when all three allow it is
the download planned again (`Engine::wake_denied_downloads`, scan.rs).
A folder still closed costs no request (R46). Refused reads and refused
listings keep their own retry (`read_unread_again`).

- Test `faults::e39_a_denied_download_goes_ahead_on_the_slow_timer_
  once_its_folder_opens`: a folder without write permission; a slow
  period with it closed sends nothing; opened with no watcher event, the
  next period brings the file down, fetched once more. Test `faults::
  e39_a_denied_place_is_looked_at_again_on_the_slow_timer`: the seed's
  shape (the place itself refused). Both fail with the wake taken out.

Public change, for crates/fs and crates/sim: `Fs::may_write_in(dir) ->
FsResult<bool>` (access(2) `W_OK | X_OK`; Windows: the effective rights
to add a file and delete a child; never a probe write), in docs/core-
design.md's table. The test kit's `FakeFs::read_only` (folders whose
entries cannot be changed). The simulator's disk must answer
`may_write_in` from its `deny` faults.

## 2026-11-28, late night: where core-fix stands, and the queue (core-fix)

Head after this entry: the commit that adds it. Built against the plan
at Hearth main 79c1a8ac (4.3) and contract (m) at 8cf3ad8e; `CONTRACT`
not moved (the lead moves it at the merge).

Proof of 7db5784 (the last code commit): fmt; clippy as CI runs it (the
workspace, `-D warnings`); the whole core suite (362) and the store's
(16 contract tests and the crash test); 20,000 cases of every random-run
property (26 passed, release). The store's random batches also passed
3,000 seeds on 4857143.

Done since 8656fc4, each with its named tests (the entries below):
finding 41 kept, with the case that needs it (f7e8e99); review notes
20, 22 to 26, 30 (the problem read), 31, 33 to 40, 42; and from the
simulator with the lead's rulings: E36 across mounts and E42 (3c07ab4,
9213fdf), E38 (7000316), E41 (9213fdf), E39 (7db5784).

Notes answered without a change: 21 (with finding 14), 27 to 29 (R52),
32 (E13 already sends a refused finish again from the start: `faults::
e13_an_upload_altered_twice_after_an_earlier_failure_is_sent_again`).

Next, in order:

1. E40 (seed e40-two-spellings-of-one-name-in-a-read-only-share-never-
   converge). Found: under R4 the engine takes the device's decomposed
   `Ångström` and Hearth's composed one for one name; `Planner::pair`
   (two files, other contents) has the device's file step aside as a
   conflict copy, which a read-only share can never take up, so Hearth's
   entry waits unlisted on the device's (listed `read_only`), and I8
   fails for it. The ruling says Hearth's spelling wins on the device and
   the other stays listed and untouched. On a volume that holds both
   spellings (Linux) that is: Hearth's file comes down at its own bytes,
   the device's stays listed. On one that holds one (APFS, NTFS) both
   cannot be there: wanted from the lead, which one the device then holds.
   A draft test was written and taken out again (not committed).
2. Finding 15, clippy pedantic for crates/core and crates/store, its own
   commit: about 600 warnings on 7db5784 (`ci/cargo.sh clippy -p
   hearth-sync-core -p hearth-sync-store --all-targets --locked -- -W
   clippy::pedantic`): 100 missing `# Errors`, 71 u64 to i64 casts, 105
   `must_use`, 51 `assert!` on emptiness, 38 i64 to u64 casts, 24 u64 to
   usize, 22 `format!` appended, 11 missing `# Panics`, and smaller
   groups. Not begun.
3. The final proof, the first sync of a million entries measured again
   (note 30's first half: `step` reading the journal several times is
   the suspect named by the review), and the ready-for-review entry.

Public changes so far, for crates/fs, crates/remote, crates/sim and
crates/cli (in the entries since ebd7f92): `ProblemKind::InUse`,
`FakeFs::locked`, `fs::Meta::birth_ns`, `LocalRow::birth_ns`,
`FakeFs::birth_times`, `mkdir_reusing_id`, `file_id_at`; and since
8656fc4: `store::MetaKey::SessionTag` and `store::session_tag_of_marker`
(schema 10, a data step); `Remote::ack`; `Store::problem`;
`PauseReason::Forbidden`, `failure::StopReason::Forbidden`,
`failure::classify_feed`; `guarantees::i6_no_deletion_from_missing_
root`'s parameter `root_ours`; `FakeRemote::acks`, `listing_skips`,
paging by id, its own section 13, moves between storages of the primary
store (`relocate`); the fake disk's times on truncate and exchange.

For the merge checklist: a later change of the case-folding tables
(`names::fold_char`, CaseFolding.txt) changes name keys, and needs a
migration of the stored keys once real databases exist (none does yet;
docs/decisions.md, 2026-11-28, finding 19).

Decisions left to the owner: none new. For the lead: E40 (above); E39's
retry by the rescan rather than the slow timer (R46).

## 2026-11-28, night: E39, a denied download tried again (core-fix)

- E39 (seed e39-a-download-the-disk-denied-is-not-tried-again-when-
  allowed), by the lead's ruling: a download the disk refused for its
  access rules was listed `denied` and never planned again, also after
  the right came back and the watcher reported its folder. A read of a
  folder now wakes the listed-`denied` entries Hearth has in it, as a
  refused read is woken (E22). Not by the slow timer: its retry would be
  a download, which R46 forbids at a settled point; the full rescan reads
  every folder and so tries it on that timer (a point for the lead: the
  ruling named the slow timer too). Test `faults::e39_a_denied_download_
  is_tried_again_when_its_folder_is_reported` (fails before: nothing
  comes down). No public change.

## 2026-11-28, night: E41 and E42 (core-fix)

- E41 (seed e41-a-name-clash-of-the-device-renames-hearths-item, the
  lead's ruling: R42 and I10 win over 3.5): with no base, a folder `KK`
  made on a case-insensitive device and a file `kk` made on the web were
  paired by R42's last point, and the pairing of a folder with a file
  renamed Hearth's file to a conflict copy's name. Names equal only under
  the volume's rules are now made one node only when they are one item
  (two folders, two files of one content, or a file here not hashed yet,
  which waits): `plan::same_item_by_volume_rules`, at both pairing sites.
  Otherwise Hearth's entry stays untouched, listed `name_clash`, and the
  device's item goes up under its own name (Hearth compares exactly). A
  conflict copy is for names equal on Hearth itself. Test `r42_r51::e41_
  a_clash_only_under_the_volumes_rules_never_renames_hearths_item`
  (macOS and Windows rules; a folder and a file of other content; fails
  before: Hearth's `kk` renamed).
- E42 (the lead's ruling): a mount is external storage only by its
  `kind`. The planner's split of a move across mounts reads the kind
  alone since 3c07ab4; nothing else infers it from the trash or versions
  flags (the one use of `versions` is the replace's proof that Hearth
  keeps the old content, I1). Test `e36::e42_a_share_without_trash_or_
  versions_is_still_the_primary_store`.

No public change.

## 2026-11-28, night: E38, a file and a folder at one name after a retype (core-fix)

From the simulator (seeds e38-a-folder-retyped-on-the-device-whose-
child-hearth-kept-is-stuck, e38-a-folder-retyped-on-the-web-with-a-new-
child-on-the-device-is-stuck), with the lead's ruling (E10's family):
the folder and the children kept stay a folder; the other item becomes
an ordinary conflict copy; nothing ends `Stuck`.

- The web turning a folder the device holds into a file (a delete and a
  new entry) while the device made something in it: the folder stays for
  what it holds (3.5, F) and waited for Hearth's file to leave the name,
  which waited for the folder; both ended `Stuck` and `name_clash`, never
  converged. Now Hearth's file steps aside on Hearth under a conflict
  copy's name by a rename of its own entry (R11, `aside_on_hearth`), as
  R51 already had it for a folder the person moved there
  (`check_local_target`). Test `faults::e38_a_folder_retyped_on_the_web_
  with_a_new_child_on_the_device` (fails before: the device keeps
  `d1/p2`, Hearth the file `d1`).
- The device's retype under a child Hearth kept: test `faults::e38_a_
  folder_retyped_on_the_device_whose_child_hearth_kept` passes on the
  core as it was (E10's fix covers this order of events); the simulator's
  seed may reach it in another order. Not replayed here: the sim-fix
  worktree runs its own copy of the core. To be replayed there once this
  branch is merged into it.

No public change.

## 2026-11-28, night: E36 across mounts, a move by id (core-fix)

From the simulator (seeds e36-a-folder-moved-into-a-share-is-made-anew,
e36-a-folder-moved-out-of-a-share-is-made-anew, e36-a-file-moved-into-
a-share-while-the-web-edits-it-goes-up-old), with the lead's ruling and
plan 4.3 at Hearth 79c1a8ac: a synced item the person moved across a
mount boundary reached Hearth as a delete and a new item (a folder lost
its id, shares and versions; a file went up with its old content).

- The planner's split of such a move (`split_local`) now applies only to
  or from external or remote storage, by the mount's `kind` alone, never
  by trash or versions being off. Inside the primary store the move is
  planned by the ordinary rows as the person's move, by id, and carries
  both mounts' epochs (`Engine::write_epochs` already takes the target
  folder's mount). R18 still undoes it where the rights refuse.
- The test kit's Hearth moved entries between storages only for the web
  (`client_move`) and refused the API's move 409 `cross_storage`; both
  now go through one routine (`FakeRemote::relocate`, contract 9.5 and
  6.2), and the API refuses only to or from external or remote storage.
  (That test kit change went out by mistake in 6c798b5, with notes 40
  and 42: that commit's `git add -A` ran while it was being written. It
  compiled there and is described here.)
- Tests (crates/core/src/tests/e36.rs): `e36_a_folder_moved_into_a_
  share_and_out_again_keeps_its_id` (one move each way, epochs carried,
  no delete, creation or upload), `e36_a_file_moved_into_a_share_while_
  the_web_edits_it_keeps_the_edit`, `e36_a_file_moved_into_external_
  storage_is_a_copy_and_a_delete`. With the split always taken the first
  two fail. docs/core-design.md's line on moves between mounts follows
  4.3.

No public change. The simulated Hearth must accept a move between two
storages of the primary store (9.5) as the test kit now does.

## 2026-11-28, night: notes 40 and 42 (core-fix)

- Note 40: crates/store's tests wrote their databases under the system's
  temporary folder (memory on the build server under a plain `cargo
  test`); they now use Cargo's `CARGO_TARGET_TMPDIR`, under the target
  folder, whatever runs them.
- Note 42: `regression_a_refused_folder_delete_is_planned_again_from_
  the_feed` passed with the replan switched off; it shows the child-by-
  child path. Renamed `regression_a_folder_deleted_here_keeps_what_
  hearth_made_in_it_meanwhile`, its text saying so; the replan is shown
  by its sister `regression_a_folder_made_and_removed_before_the_feed_
  is_read_leaves_hearth`.

## 2026-11-28, night: note 39, a folder learnt from a refusal is listed (core-fix)

- Review b366666, note 39: `take_in_entry` threw away the folders the
  upsert asked to list, so a folder that crossed mounts of one storage,
  learnt first from a refusal's entry, was never listed; the feed's own
  upsert of it was then no newer, and its contents were taken for gone.
  They are now queued in the same batch. Test `e30::note_39_a_folder_
  learnt_from_a_refusal_across_mounts_is_listed` (a share on home's own
  storage; the device makes `x` while the web moves the share's `x`
  there; before the fix the device ended without `x/y.txt`). No public
  change.

## 2026-11-28, night: note 38, the I6 and I9 checks (core-fix)

- Review b366666, note 38. I6: `guarantees::i6_no_deletion_from_
  missing_root` takes the world's word for the root; its parameter is
  now `root_ours` and says that a root emptied with its marker gone
  counts as missing, as one absent or unmounted does, and finding 2's
  test `faults::an_emptied_root_under_a_running_engine_sends_no_delete`
  calls the check in that scene (it holds). I9: a second copy of one
  losing version is found by its name; two copies of the same bytes
  under two names can be two losing versions, which only a trace with
  times tells apart. Left to the simulator's checker, and said in the
  function's text. The parameter's rename is the only public change
  (for crates/sim, which passes it).

## 2026-11-28, night: note 37, the store's random batches (core-fix)

- Review b366666, note 37: the conformance suite's random batches wrote
  only the node tables. They now also write transfers (with and without
  their operation), problems by node and by path, conflicts, recovered
  files, mounts, selections and members of a circle; the SQLite store
  and `MemStore` agree on 3,000 seeds (`STORE_SEEDS=3000`). And the
  codec read a listing's missing `generation` as 0; such a row is now
  corrupt. Test `a_listing_without_its_generation_is_a_corrupt_row`
  (crates/store/tests/contract.rs). No public change.

## 2026-11-28, night: note 36, the fake disk's times (core-fix)

- Review b366666, note 36: the test kit's disk did not move a file's
  modification time on `truncate` nor the two folders' on `exchange`,
  and its unlink removed a folder with its contents. Now as a disk does;
  `remove_temp` refuses a folder. Every core test passes on it (353).
  Test `faults::note_36_the_fake_disk_moves_times_as_a_disk_does`. (The
  holding area's `remove_held` went with R52.) For crates/sim: its disk
  should move the same times.

## 2026-11-28, night: notes 31, 34, 35: a retention listing, the fake Hearth (core-fix)

- Note 31: an entry a `retention` listing did not deliver was removed at
  the listing's end, though 6.4 lets a listing miss an entry that
  changed while its pages were read, which the feed from the listing's
  cursor then brings (F6); the entry came back as a new node, its base
  lost. It is now held as departed, as after a relist, and leaves only
  when its own mount's feed has been read to its end (no listing under
  way) and the other mounts have gone round (`resolve_departed`, which
  now asks the own mount too, also for a relist). Test `faults::note_31_
  an_entry_changed_during_a_retention_listing_keeps_its_node` (on the old
  handling: another node).
- Note 34: the test kit's Hearth paged a listing by offset; it now pages
  by id, as 6.4 says Hearth does, and refuses a page it cannot read.
  Test `faults::note_34_the_fake_pages_a_listing_by_id`. `FakeRemote::
  listing_skips` stands for entries that changed during a listing.
- Note 35: the test kit's Hearth refused names with the engine's own
  `names::remote_refusal` (and gave its Rust names as reasons); it now
  reads section 13 itself and answers its `details.reason`. Test
  `faults::note_35_the_fake_refuses_names_as_section_13_says`. The
  simulated Hearth should be checked for the same two points (crates/sim).

No public change of the core. For crates/sim: paging by id and a name
check of its own, as above.

## 2026-11-28, night: note 33, a backslash in an ignore rule (core-fix)

- Review b366666, note 33: `ignore::compile` dropped a leading backslash
  before any character (`\*.txt` ignored every `.txt` file) and cut a
  trailing space a backslash quoted. A backslash now quotes the character
  after it anywhere, as gitignore has it; unquoted trailing spaces are
  dropped as before. Test `ignore::tests::a_backslash_quotes_anywhere_
  and_keeps_a_trailing_space`. No public change.

## 2026-11-28, night: note 30, a problem read by its key (core-fix)

- Review b366666, note 30 (speed), its second half: `problem_write` read
  every problem row to find the one of its subject, once per item
  listed. It now reads that one by its key (`Store::problem`, a lookup in
  both stores). The conformance suite checks it against `problems()`.
  The first half (the first sync of a million entries over its budget,
  `step` reading the journal several times) is measured with the final
  proof (docs/performance.md).

For the owners of crates/sim (and anyone wrapping a `Store`): the
`Store` trait gains `problem(&Subject) -> StoreResult<Option<ProblemRow>>`;
a wrapper such as `SimStore` delegates it.

## 2026-11-28, night: note 26, an unchecked download after a power cut (core-fix)

- Review b366666, note 26: a download records its progress after each
  range and flushes its temp file only at the end, so a power cut can
  lose bytes the progress counts. Hearth's hash finds that at the check;
  for a file whose hash Hearth does not know (as planned or as held at
  the start) there was no check, and the lost bytes became the file. The
  start's recovery now reads such a download again from its first byte.
  Test `recovery::note_26_an_unchecked_download_cut_by_power_starts_
  again_from_zero` (with the reset switched off, the zeros a power cut
  left reach the file's real name). No public change.

## 2026-11-28, night: note 25, a 403 to the whole root stops it (core-fix)

- Review b366666, note 25: a 403 `forbidden` to a feed request (a
  guest's credentials, 14.1, 3.5) was backed off and asked again for
  ever, shown to nobody. A request of the whole root (hello, mounts, a
  feed page or listing, the wait, the ack) refused so now stops the root
  with Hearth's message (`failure::classify_feed`, `StopReason::
  Forbidden`, `PauseReason::Forbidden`); `resume()` goes on. An item's
  own request refused so is listed with it, as before (R34). Tests
  `rulings_r20_r41::r34_a_forbidden_feed_request_stops_and_shows_the_
  message` (at the start's hello and on a feed page), `failure::tests::
  the_four_classes`.

For the owners of crates/cli and crates/sim (public changes):
`PauseReason::Forbidden(String)` is a new pause: show the message, ask
the person to connect the device with an account of their own, then
`resume()`. `failure::StopReason::Forbidden`, `failure::classify_feed`.

## 2026-11-28, night: note 24, a creation's echo is that entry (core-fix)

- Review b366666, note 24: a session's finish answered with an id held
  by a node with only Hearth's picture was taken for the echo of this
  creation, whatever entry that node held. It is the echo now only when
  that picture is the entry the answer gives (kind, name, folder,
  content); otherwise R22 part 3: not applied, the mount resynced. Tests
  `rulings_r20_r41::r22_a_finish_answered_with_the_id_of_another_entry_
  held_from_the_feed_is_not_applied` (fails on 1daca57: no resync) and
  `r22_a_repeated_finish_whose_file_the_feed_brought_first_is_its_echo`
  (the true echo still pairs: no resync, one upload). No public change.

## 2026-11-28, night: note 20, `/sync/ack` (core-fix)

- Review b366666, note 20: the engine never sent `/sync/ack`, which 6.7
  asks of a client "after applying a batch, at most once a minute per
  mount" (advice only). It now sends one before a wait for the mounts
  whose committed cursor moved since their last ack, each at most once a
  minute (`remote_sync::ACK_PERIOD_NS`; in memory, so a restart tells each
  cursor once more). A failed ack is not sent again for that cursor and
  starts no backoff; a 401 or another instance stops the engine as any
  request's answer does. A settled device sends one ack per mount for
  its last cursor and then only the wait (contract 17, row I7). Tests
  `rulings_r20_r41::ack_each_applied_cursor_is_told_once_at_most_once_a_
  minute`, `ack_a_failed_one_is_not_repeated_and_a_401_stops`.

For the owners of crates/remote, crates/sim and crates/cli (public
changes): `Remote` gains `ack(&mut self, cursors: &[(MountId, Cursor)])
-> RemoteResult<()>` (`POST /api/v1/sync/ack` with `{"cursors": {...}}`,
204; errors as any request's). The simulated Hearth answers it, and its
quiescence check allows one ack per mount after the last change, as
contract 17's I7 row does. The test kit's `FakeRemote` records `acks`;
`busy_requests_since` leaves out the ack as it does the wait.

## 2026-11-28, night: note 22, a replaced root aborts open sessions (core-fix)

- Review b366666, note 22: `Engine::confirm_replaced_root` dropped every
  operation, also an upload whose session was started, without its abort
  (R26). Such an upload now stays, as `Aborting`, and the start's
  recovery keeps it; the rest of the old root's journal goes as before
  (as with a lost database). Found with it: the session id was read from
  the root marker, which the same batch replaces, so the abort named a
  session that did not exist. The id now carries the store's own tag
  (`MetaKey::SessionTag`, docs/decisions.md). Test `rulings_r20_r41::
  r26_a_confirmed_replaced_root_aborts_an_open_upload_session` (an abort
  first, once, and no session left open); store
  `a_version_9_database_migrates_with_its_session_tag`.

For the owners of crates/fs, crates/remote, crates/sim and crates/cli
(public changes): `store::MetaKey` gains `SessionTag` (`MetaKey::ALL`
has 15 keys); `store::session_tag_of_marker`; the state database is
schema 10 (a data step, no table changes). A wrapper of `Store` such as
`SimStore` delegates `meta` as before; nothing else to follow.

## 2026-11-28, night: finding 41, the containment step is needed (core-fix)

- Review b366666, finding 41, as the lead ruled (a hand-written case
  first): `local_blocker`'s containment step is kept. A circle through
  it is broken by its lowest member that holds a wanted name, and only
  that member's own pass can make the step; when that member is not the
  node whose Hearth folder sits inside it on disk, its pass sees the
  circle only by following that node's wait into the folder, which is
  the step. Test `faults::finding_41_a_circle_through_a_folder_inside_
  the_one_it_enters_is_broken_by_another_member` (the device holds `a`
  and `b/p`; Hearth takes `p` out as `a`, puts `b` into it as `z`, and
  renames the first `a` to `b`): with the step removed nothing moves and
  the two sides differ at the end; with it, both volumes end as Hearth
  is, with no request but reads. The random runs had not met the shape (8656fc4's
  entry). Nothing for the owner now.

## 2026-11-28, night: where core-fix stands, and the queue (core-fix)

Head after this entry: the commit that adds it. Built against the plan
at Hearth main c609e721 and contract (m) at 8cf3ad8e (no engine change
for (m)); `CONTRACT` not moved (the lead moves it at the merge).

Proof of 52b8709 (the last code commit): fmt, the whole core and store
suites, 20,000 cases of every random-run property (26 passed), clippy
as CI runs it. Earlier commits each had the same proof except where an
entry below says it failed and what put it right (9b22b91's store
migration tests, 9b79519; 5c64534's clippy, c5832d4; c5832d4's random
case, 52b8709).

Done since ebd7f92, each with named tests: the parking folder (fbf9d64),
the file in use (b160360), E36 (9b22b91, 9b79519), R47 to R51 (5c64534,
52b8709), contract (m)'s test (17b432a), findings 18 (7711fcc) and 19
(c5832d4).

Finding 41, measured, not changed: with `local_blocker`'s containment
step removed (`Blocked::Inside` at its `local_cycle` test), all 26
random-run properties pass at 20,000 cases and the three circle
regressions pass (the run on 52b8709's tree). No case that needs the
step was found. It is kept: removing a guard of the circles on the
evidence of random runs alone is the owner's or the lead's call (keep,
as now, or remove as code no test needs). For the lead.

Next, in order:

1. The review's open notes (b366666, docs/reviews/2026-11-27-core.md):
   20, 22 to 26, 30 to 40, 42 (21 was done with 14; 27, 28 and 29 went
   with R52's retirement of the holding area). Each needs checking
   against today's code first.
2. Finding 15, clippy pedantic for crates/core and crates/store, its own
   commit: 599 warnings on 52b8709 (`ci/cargo.sh clippy -p
   hearth-sync-core -p hearth-sync-store --all-targets --locked -- -W
   clippy::pedantic`): 98 missing `# Errors`, 71 u64 to i64 casts, 104
   `must_use`, 52 `assert!` on emptiness, 39 i64 to u64 casts, 22
   `format!` appended, 20 u64 to usize casts, and smaller groups. The
   casts (the store's codec most) each want a checked conversion or an
   `#[allow]` with its reason, not a blanket allow.
3. The final proof: as above, plus the first sync of a million entries
   measured again with the machine's load (docs/performance.md), and the
   ready-for-review entry listing every public change for crates/fs,
   crates/remote, crates/sim and crates/cli (they are in the entries
   since ebd7f92: `ProblemKind::InUse`, `FakeFs::locked`, `fs::Meta::
   birth_ns`, `LocalRow::birth_ns`, schema 9, `FakeFs::birth_times`,
   `mkdir_reusing_id`, `file_id_at`).

Decisions left to the owner: finding 41's step (above); no migration of
name keys for the thirteen new foldings (docs/decisions.md).

## 2026-11-28, night: R51's step and a listed holder (core-fix)

- Found by c5832d4's 20,000-case run (`random_changes_on_a_case_
  insensitive_volume`, seed 0), caused by R51's planner change of
  5c64534 (whose own 20,000 cases, drawn at random, missed it): on NTFS
  the device deletes `a/f.txt` and makes `a/F.txt`, which the scanner
  takes for the same file edited (one name here), while Hearth moves the
  file to `b/F.txt` beside `b/f.txt` (a clash here, listed) and makes a
  new `a/F.txt`. R51's step in `check_local_target` had the new entry
  wait for the moved node to step aside; a listed node decides nothing,
  so the entry was neither downloaded nor listed (I10). Now a listed
  holder is the clash, as before R51. Regression
  `props::regression_a_new_entry_onto_the_name_of_a_listed_moved_node`
  (fails on c5832d4). A run of the same property with finding 41's step
  removed met the same case (seeds 2), so that run is made again.

## 2026-11-28, evening: finding 19, the case folding (core-fix)

- Review b366666, finding 19: `fold_char` now equals Unicode 18.0.0's
  simple case folding (statuses C and S) for every scalar value, checked
  by `names::tests::fold_char_is_the_simple_case_folding_of_the_named_
  unicode_version` against CaseFolding.txt kept in crates/core/data/. It
  found thirteen missing mappings (the review's nine and four status S
  additions after Unicode 15.1); the test fails on 7711fcc with exactly
  those. No key migration (docs/decisions.md says why; a decision for the
  owner if an older database must be carried on).
- Put right with it: clippy's `manual_is_multiple_of` in the store
  conformance suite (9b22b91's birth times), which failed the CI clippy
  run of 5c64534's proof (its suite and 20,000-case properties passed).

## 2026-11-28, evening: finding 18, I8 compares places (core-fix)

- Review b366666, finding 18: `guarantees::i8_converged` compared kinds,
  hashes and the local and remote names, never places, so a node in
  folder A on the device and B on Hearth passed (the review's S3), and
  the case-insensitive property, which judges by that check, could not
  see a node left in the wrong folder. It now requires one place on all
  three pictures: the local name in NFC equal to Hearth's and to the
  base's, the local parent equal to the base's, and that parent's Hearth
  id equal to the remote parent (a mount's root excepted). Test
  `faults::i8_sees_a_file_in_two_folders` (Hearth's parent, then the
  base's, moved to `B`: one violation each; it passes on 17b432a's check
  only for the unchanged observation). Every core test passes on the
  stricter check, the random-run properties at 20,000 cases with it
  (the next proof).

## 2026-11-28, evening: contract (m) confirmed with a test (core-fix)

The lead's request: contract (m) at Hearth 8cf3ad8e (the change in
697a3939) answers 412 `epoch` only for a stale epoch the write named; a
storage the write touches without naming it gives the ordinary 412
`precondition` with the entry, which the engine already plans again
from (E23). Confirmed, nothing changed in the engine:
`e30::e30_a_move_whose_entry_went_to_another_storage_is_planned_again_
not_resynced` (the device renames a file while the web moves its entry
into a share; the device's move, planned on the old picture, is refused;
the file ends where Hearth put it, one copy on each side, no 412
`epoch`, no `tree` read). `CONTRACT` moves with the engine's merge (the
lead's), to 8cf3ad8e or later.

## 2026-11-28, evening: R47 to R51 (core-fix)

Built against the plan at Hearth c609e721; `CONTRACT` not moved.

- R47 (window-busy) held: `rulings_r20_r41::r47_window_busy` (drafted;
  `big.bin` is now new to the device so the run's one exchange is
  `f.txt`'s) passes on 9b79519's engine and stands as the ruling's test.
- R48 held: `rulings_r20_r41::r48_restore_then_news` (a restore to an
  older content, then the web deletes the file before the device
  lists: the newer content never leaves the device and ends on Hearth
  as a new file).
- R49 held: R21's test (d) continued, in `r21_a_folder_is_not_deleted_
  on_hearth_over_what_the_device_does_not_sync` (the litter deleted on
  the web: the folder on both sides, empty, not listed, no delete sent);
  kept-listed-restart is in `r44_holds_denied`.
- R50: nothing for the engine.
- R51, changed in the planner: a synced node the person moved onto the
  exact name of an entry of Hearth's not in the base was a name clash
  on both sides whenever that entry was listed (waiting for its name,
  3.8), and nothing moved. Now 3.5's name wanted twice decides, the
  listing no reason to stay: a file meeting a folder steps aside on
  Hearth by a rename of its own entry (`check_local_target` through
  `Planner::aside_on_hearth`, factored out of `pair`); otherwise the
  moved node steps aside under a conflict copy's name by a rename of
  its own entry (`check_remote_target`: `ConflictAsideLocal`, then the
  move on Hearth by id). Tests (drafted): `r51_seed_562_...` and
  `r51_waiting_folder_shared` fail on 9b79519; `r51_waiting_near_miss`
  held.

No public change for crates/fs, crates/remote, crates/sim or crates/cli.

## 2026-11-28, evening: E36, a folder known by its birth time (core-fix)

Built against the plan's 3.4 rule 3 at Hearth 517c4d97 (the lead's
option 2, no fallback); `CONTRACT` not moved.

- `fs::Meta::birth_ns` (`Option<i64>`): the item's birth time where the
  system keeps one, none where it does not. The local picture keeps it
  (`LocalRow::birth_ns`, the state database's schema 9: a column of the
  `local` table; a picture of schema 8 has none until its next read and
  is matched by the known-child rule meanwhile). It is not compared as a
  change (`same_metadata` leaves it out).
- The scanner (`find_moved` through `same_folder`, and the quiet rule's
  `held_elsewhere`): a folder found at a new place under a known file id
  is that folder when both readings have a birth time and they are
  equal, and is not when they differ (a reused inode: a delete and a
  creation, even with a known child inside). Where either has none, the
  known-child test stands as before (`folder_still_holds_a_child`); a
  child that moved out is never evidence.
- The test kit's disk gives every inode a birth time at creation,
  reports it unless `FakeFs::birth_times` is off, and reuses a removed
  inode's number on request (`FakeFs::mkdir_reusing_id`, a new birth
  time; `FakeFs::file_id_at`).
- Tests (crates/core/src/tests/e36.rs): `e36_a_hierarchy_inverted_on_
  the_device_moves_both_entries` (the drafted test, both volumes),
  `e36_a_reused_inode_with_a_new_birth_time_is_a_delete_and_a_creation`
  (the known-child test alone handed `A`'s entry to the new folder `C`),
  `e36_without_birth_times_only_the_known_child_test_applies`. With the
  birth time ignored (the old rule) the first two fail. Store:
  `a_version_8_database_migrates_with_its_birth_times_unread`; the
  conformance suite writes pictures with and without a birth time.
- Put right in the next commit: the store's migration tests of versions
  3, 5, 6 and 7 make their older database from a current one and did
  not drop `local.birth_ns`, so version 9's step met the column already
  there (9b22b91's store suite failed; the engine was not at fault).

For the owners of crates/fs, crates/remote, crates/sim and crates/cli
(public changes): `fs::Meta` gains `birth_ns: Option<i64>`; a host's
`Fs` fills it from statx `STATX_BTIME` on Linux (none when the mask
lacks it), `st_birthtime` on macOS, the creation time on Windows
(`FILE_BASIC_INFO::CreationTime`), never a substitute. `tree::LocalRow`
gains `birth_ns`. The state database is schema 9. The simulator's disk
should model birth times and inode reuse as the test kit does.

## 2026-11-28, evening: a file in use, as ruled (core-fix)

Built against the plan's 3.10 at Hearth c609e721 (the lead's ruling:
the engine follows c609e721); `CONTRACT` not moved.

- An item the disk refuses `InUse` is retried with the backoff once and
  listed `in_use` (`ProblemKind::InUse`, stored code 26) at the second
  refusal in a row (`exec::IN_USE_BEFORE_LISTING`, counted per node in
  memory). From then on the slow timer and any read of its folder (a
  hint) try it again; nothing else waits for it.
- A download's swap and a removal's rename are atomic, so their refusal
  moved nothing: the operation goes back before that step at once and no
  in-use file holds R24's window open. A listed download stays in the
  journal with its verified bytes: its later tries are the swap alone,
  no request (the slow retry is never a download, R46), and it is never
  written into the file (I2); an edit sends it back to the planner.
- A file the system will not let the engine read (`FsError::InUse` on a
  read) is listed the same way at the second refusal, and read again on
  the slow timer and on a read of its folder.
- R44: a synced file in use in a folder Hearth deleted keeps the folder
  (`holds_listed`); `r44_holds_in_use` now settles with both listings
  and completes on the slow timer once the file is free (it did not
  settle before).
- Tests (crates/core/src/tests/in_use.rs): `in_use_a_download_waits_and_
  is_never_written_into` (the ruling's test: listed at the second
  refused swap, no request over the slow periods and a hint, the file
  untouched, then downloaded once when free), `in_use_an_edit_while_the_
  download_waits_keeps_both`, `in_use_a_removal_waits_listed_and_the_
  slow_timer_completes_it`, `in_use_a_file_locked_against_reading_is_
  listed_then_uploaded`. With the listing switched off (the count at
  1,000) the three that count refusals fail; on fbf9d64 none of them
  can be written (no such listing) and `r44_holds_in_use` does not
  settle.

For the owners of crates/fs, crates/remote, crates/sim and crates/cli
(public changes): `ProblemKind::InUse` (`ALL` has 27; a match over
`ProblemKind` gains it; the simulator and the model's word: `in_use`);
`retried_by_slow_timer` is true for it. The test kit's disk:
`FakeFs::locked` (reads, renames and exchanges of such a path refused
`InUse`). A host's `Fs` answers `InUse` for a sharing violation on a
read, rename or exchange, as before.

## 2026-11-28, evening: a crash never leaves a person's file under a parking name (core-fix)

Built against the plan at Hearth main c609e721 (3.10's in-use wording;
3.4 at 517c4d97, R1's quiet day at 6ed0732a); `CONTRACT` not moved.

- The open random-run failure of R46's entry (seed 0, crash 13) predates
  R46: the same case fails on 82cae94. Cause: a folder stepped to its
  parking name (`.3.moving.hearthtmp`, a circle of folder waits) and the
  crash's full scan read its folder. The scanner let a parking name its
  node held past the engine-name check, but then the ignore list
  (`*.hearthtmp`) took it: the folder went missing, was confirmed gone,
  its delete went to Hearth, and its file stayed hidden under the
  engine's name. Any read of that folder while the item waited (a
  watcher's hint for the engine's own rename) did the same; so did a
  read inside the parked folder, below an ignored name.
- Fixed at the root, in the scanner: a moving name (`names::is_moving_
  name`: a parking name, or a two-step rename's middle name) is the
  item's place while its node's local picture holds it or a move on the
  disk in the journal targets it, and is matched like any entry, never
  ignored. A crash between the rename and its record now ends with the
  start's read finding the item there by rule 3 and the kept `MoveLocal`
  recording it (`op_move_local`, `from == to`). A folder under a moving
  name is not read inside while it waits; it is read through when it
  arrives. A moving name nothing names (a crash and a lost database) is
  the person's item: its files go to `.hearthsync/recovered/`, listed
  `recovered`, and the emptied folders are removed
  (`Engine::recover_stray_moving`, R14 with R17).
- Tests, each failing on ebd7f92: `props::regression_a_crash_while_a_
  folder_waits_under_its_parking_name` (the shrunk case),
  `recovery::a_crash_between_parking_and_its_record_completes_the_move`
  (the store's write fails right after the rename),
  `recovery::a_crash_while_an_item_is_parked_completes_the_move`,
  `recovery::an_item_under_a_moving_name_after_a_lost_database_goes_to_
  recovered`; and `names::tests::moving_names_are_exactly_the_engines_own`.

No public change for crates/fs, crates/remote, crates/sim or crates/cli.
For the simulator's and the model's authors: a device may hold an item
under `.<node>.moving.hearthtmp` or `.op<id>.hearthtmp` only between two
steps; at a settled point none is left, and after a lost database what
was under one is in `recovered/`.

## 2026-11-28, night: where core-fix stands, and the queue (core-fix)

Head after this entry: the commit that adds it. Built against the plan at
Hearth main 517c4d97 (R1's quiet day at 6ed0732a, E36's 3.4 at 517c4d97);
`CONTRACT` not moved.

Done tonight, each with its named tests, the core and store suites,
20,000 cases of the random-run properties, fmt and clippy as CI runs
them (R46's 20,000-case run excepted, below): R44 (95ecf3a); R42's gap,
ignored holders, with R44's kept-for-ignored follow-up (67b4579); R1's
quiet day, Maintainer's option (b) (82cae94); R46 (the commit before this).

Next, in order:

1. The open props failure under R46's entry (seed 0, crash 13, a
   parking folder `.3.moving.hearthtmp` left on the device): fix at the
   root, keep as a props regression, then run the 20,000 cases again.
2. E36 as the lead ruled (option 2, no fallback) and as plan 3.4 rule 3
   says at 517c4d97: `fs::Meta` gains a birth time (`Option`, none where
   the system has none); a folder at a new place with the same file id
   is the same folder when its birth time is unchanged; with no birth
   time only the known-child test; a moved-out child is never evidence.
   The test kit's disk models birth times (and a reused inode with a new
   one). Tests: `e36_a_hierarchy_inverted_on_the_device_moves_both_
   entries` (drafted, both volumes: B keeps its id, B/A keeps A's, no
   delete, no make_folder) and a reuse test (a folder deleted and a new
   one with the same inode and a new birth time is delete plus create).
   Cause found: crates/core/src/engine/scan.rs `find_moved` and
   `folder_still_holds_a_child`. A public change for crates/fs and
   crates/sim.
3. R47 to R51, one commit each, checked against the code first. Drafted
   but not in the tree: R47 window-busy (a multi-range download in
   flight while another's check is refused once: no wait, no request in
   the window) and R51's three tests (seed 562, waiting-near-miss,
   waiting-folder-shared); R48 restore-then-news; R49 (kept-listed-restart
   is in `r44_holds_denied`; R21 (d) continued is still to write); R50
   nothing for the engine.
4. Findings 18, 19, 41 and the open notes of the review (b366666); then
   15, clippy pedantic for crates/core and crates/store, its own commit.
5. The final proof, the million-entry first sync measured again
   (docs/performance.md), and the ready-for-review entry.

Found, for the lead: the plan's 3.10 puts "file in use" among the waits
for a change; the engine retries `FsError::InUse` with backoff (see
R44's entry).

## 2026-11-28, night: R46, the slow retry (core-fix)

- Checked against the code: the slow timer already tried only locks,
  full quotas and hash mismatches, once per period, and a retry refused
  again sent nothing more (`r46_slow_retry`, the plan's slow-retry: three
  periods, three uploads refused 423, nothing between but waits; it held
  before this commit and stands as the ruling's test). The mounts are
  not read for the quota at a settled point (no code path does).
- Two gaps, now closed: 503 `scan_unavailable` was a server away (retry
  soon with backoff, never listed, the device never settled); it is now
  `ErrorCode::ScanUnavailable`, listed `ProblemKind::ScanUnavailable`
  (stored code 25) and tried by the slow timer alone, downloads going on
  (`r46_scan_unavailable_is_a_slow_retry`). A 423 with `lock.until` now
  brings one more try at that time (`Engine::lock_ends`, in memory; the
  slow timer covers a restart): `r46_a_lock_is_tried_again_at_its_until`.
  Both fail on 82cae94.

- Open, found by this commit's 20,000-case run (not yet known whether
  it predates it; R46 touches no planner, scanner or feed code):
  `random_changes_with_an_ignored_name_and_a_share` fails with seed 0,
  locals `[DeleteFolder(1), MoveFolder(0, 2)]`, remotes
  `[MoveFolder(0, 1), MoveFolder(1, 2), Write(1, 0, 0)]`, crash
  `Some(13)`: at the end the device holds
  `Team/.3.moving.hearthtmp/f.txt` (initial 0), a folder under the
  engine's parking name (a circle of folder waits broken by stepping
  aside, `wait_or_break_cycle`) that the crash left and nothing brought
  back. To fix at the root and keep as a props regression before any
  more cases (AGENTS.md). Log: the failing run's output is not kept in
  the repository.

For the owners of crates/fs, crates/remote and crates/sim (public
changes): `ErrorCode::ScanUnavailable` (parsed from `scan_unavailable`;
`Unavailable` no longer covers it); `ProblemKind::ScanUnavailable`
(`ALL` has 26), mapped to `refused:scan_unavailable`.

## 2026-11-28, night: R1's quiet day, Maintainer's option (b) (core-fix)

- Maintainer chose (b), "fewer questions": the mass-change count of a mount
  and side runs between confirmations, and also ends after a day with no
  counted removal or overwrite there (docs/decisions.md has the rule and
  its reasons). Built as the lead set it out: quiet time on the machine's
  elapsed time since boot alone; at least `Config::mass_change_quiet_s`
  (86,400 s, refused below) ends a count, and the next counted change
  starts from zero; each count keeps a `QuietStamp` (boot id, elapsed
  time, quiet seen, wall time for display), started afresh at every
  counted change and read and stored on every slow timer
  (`Engine::read_quiet_periods`); across a reboot only the new boot's
  time is added; a question that stands is stored with no reading and so
  never runs out, also across a restart. Schema 8 adds the four columns;
  a count of schema 7 has no reading and does not run out until its next
  counted change.
- Tests (crates/core/src/tests/r1_quiet.rs):
  `r1_sixty_deletes_within_an_hour_pause_before_the_fifty_first`,
  `r1_sixty_deletes_with_a_quiet_day_between_ask_nothing` (30, a day, 30:
  over 25 hours, no question), `r1_a_gap_shorter_than_a_day_ends_nothing`
  (23 hours), `r1_a_wall_clock_that_jumps_a_year_does_not_end_the_count`,
  `r1_a_process_restart_within_the_gap` (12 + 11 hours pauses, 12 + 12
  does not), `r1_a_reboot_within_the_gap_counts_no_time_off` (10 hours, 20
  off, 10: pauses; 10, 20 off, 16: does not), `r1_a_standing_question_
  does_not_run_out` (two days unanswered across a restart: asked again,
  nothing removed). Store: `a_version_7_database_migrates_with_its_
  counts_unread`; the conformance suite writes a reading.
- The plan's decision text is the Hearth repository's docs/sync.md R1 at
  main 6ed0732a (carried there by the coordinator, quoting "fewer
  questions"); built against that text. `CONTRACT` is not moved here.

For the owners of crates/cli, crates/fs, crates/remote and crates/sim
(public changes):

- `Clock` gains `monotonic_ns() -> u64` (elapsed time since boot that
  never goes back and counts time asleep: `CLOCK_BOOTTIME` on Linux,
  `mach_continuous_time` on macOS, the interrupt time with suspend on
  Windows) and `boot_id() -> String` (Linux's
  `/proc/sys/kernel/random/boot_id`; empty when the host cannot tell,
  which never lets quiet time grow). The host (crates/cli) implements
  both; the simulator's clock needs both, and a reboot.
- `Config::mass_change_quiet_s` (recommended 86,400) and
  `ConfigError::TooShort(name, floor)`; `config::MASS_CHANGE_QUIET_MIN_S`.
- `tree::MassCountRow::quiet: Option<QuietStamp>`, `tree::QuietStamp`
  (`fresh`, `read_again`). The state database is schema 8.
- The test kit's clock: `FakeClock::jump_wall` (the wall clock alone) and
  `FakeClock::reboot(off_ns)`; `advance` and `set` move elapsed time too
  (`set` only forward).
- For the model's and the simulator's authors, the rule to match: a
  count ends after at least 86,400 s of elapsed machine time with no
  counted change in that mount and side, never by a wall-clock jump; time
  the machine was off does not count; a count the guard has asked about
  does not end while the question stands.

## 2026-11-28, night: R42's gap, an ignored item holds its name (core-fix)

- R42: "who holds a name: any item on the disk in that folder ...
  ignored or not". The planner saw only the items the scanner pictures,
  so on NTFS a `THUMBS.DB` Hearth gave an item, or a new one Hearth made,
  beside the device's ignored `Thumbs.db` was downloaded onto it, met
  `Exists`, and was planned again for ever (the run never settled). Now
  the scanner keeps the ignored names of each folder in memory
  (`Engine::ignored_names`, by key under the volume's rules; refilled by
  every read, and a start reads before it places), the planner reads
  them (`Planner::ignored_holder`, in `check_local_target`,
  `staying_holder` and R42's move into another folder), and the clash's
  blocker is the folder, which the scanner plans again when its ignored
  names change.
- Tests (r42_r51.rs): `r42_clash_rename_onto_an_ignored_file` (the item
  keeps `x.txt`, listed; its edit reaches Hearth's `THUMBS.DB`; when the
  person removes `Thumbs.db` it takes Hearth's name) and
  `r42_a_new_file_onto_an_ignored_name_waits`. Both fail on 95ecf3a (the
  run does not settle).

- R44, put right in the same commit: a folder Hearth deleted that holds
  only folders kept for ignored files stays for the same reason and is
  listed `kept_for_ignored` (3.14), not `holds_listed`. Found by the
  20,000-case run of `random_changes_with_an_ignored_name_and_a_share`
  on this commit's first form: the person moves `a`, holding an ignored
  `.tmp`, into `b` while Hearth deletes both. Kept as
  `props::regression_a_folder_holding_only_a_folder_kept_for_ignored_files`.
  (Before R44 such a `b` was made again on Hearth, empty.) The words are
  one constant, `plan::KEPT_FOR_IGNORED`.

For the owners of crates/fs, crates/remote and crates/sim: `Planner::new`
takes the ignored names after the ignore rules (internal to the core; no
host calls it).

## 2026-11-28, night: R44, a folder that holds what cannot sync (core-fix)

- R44 as ruled: a folder Hearth deleted that holds an item sync cannot
  take stays on the device alone, holding just that, listed
  `holds_listed` (`ProblemKind::HoldsListed`, stored code 23); it is
  never uploaded nor made again on Hearth, what else is in it leaves by
  its own rows, and it goes with its last such item. The planner's
  `held_by_device` names those items: denied by the disk, a name Hearth
  refuses or that clashes here (R4's second name, an item R10 or R42
  keeps under its own name), no trash, another volume, and a folder kept
  so itself (`holds_listed`, `kept_for_ignored`); an item listed by its
  path (a symbolic link, a special file, a name that is not UTF-8) is
  found through the folder's by-path listings (`holds_path_listed`). An
  edit or a creation still makes the folder again (3.5 F), and an item
  listed for a refusal of Hearth's counts as one, as before.
- Before, such a folder was made again on Hearth for any listed child,
  and a folder holding only a symbolic link looped (its removal met
  `NotEmpty`, was planned again, for ever). The scanner now plans a folder
  again when the set of items it lists there by path changes, so the
  folder goes when the last of them does.
- The disk's own refusal has a kind of its own, `ProblemKind::Denied`
  (stored code 24; the model's `denied`): `classify_fs` gives it for
  `PermissionDenied`, and the scanner for a folder or file it may not
  read. Hearth's refusals stay `Refused`. R44 needs the difference: a
  file the disk denies keeps its folder on the device alone, a file
  Hearth refused (a lock, the quota) is an edit that makes it again.
- Tests (crates/core/src/tests/r42_r51.rs): `r44_holds_denied` (the
  plan's holds-denied, with a restart while it stands: R49's
  kept-listed-restart for this listing), `r44_holds_in_use`,
  `r44_holds_a_symlink`, `r44_holds_an_item_kept_by_r42`. With the
  planner's step switched off three fail (the symlink case does not
  settle); `r44_holds_in_use` held already and stands as the plan's
  test. `faults::e22_...` now expects `Denied`.
- Found, not changed (for the lead): the plan's 3.10 puts "file in use"
  among the waits for a change (listed, retried on a change or the slow
  timer); the engine classifies `FsError::InUse` as retry soon, so an
  item held open for hours is retried every five minutes and never
  listed. Changing it touches R46 (a slow retry sends no download), so it
  waits for a ruling of how a disk-side wait is retried.

For the owners of crates/fs, crates/remote and crates/sim (public
changes):

- `ProblemKind::HoldsListed` and `ProblemKind::Denied`; `ALL` has 25
  kinds. A match over `ProblemKind` gains both. The simulator maps
  `HoldsListed` to `holds_listed` and `Denied` to `denied`.
- `classify_fs(PermissionDenied)` is `WaitForChange(Denied, ..)`: a
  host's file system keeps answering `PermissionDenied` as it does.
- The test kit's disk: `FakeFs::in_use` (a rename or exchange of such a
  path is refused `InUse`).

## 2026-11-28, evening: where core-fix stands, and the queue (core-fix)

Head after this entry: the commit that adds it. Done this evening: E30
(698a3bf), R42 with R43's tests (8c8a1aa), each with 20,000 cases of the
random-run properties, the whole core and store suites and clippy as CI
runs it.

Next, in the lead's order:

1. R44 to R51 (R43 holds, shown by its tests). What each asks of the
   engine, as read so far, not yet checked against the code:
   - R44: a folder Hearth deleted that holds an item sync cannot take
     stays, listed `holds_listed` (a new `ProblemKind`, stored code 23),
     is never uploaded nor made again on Hearth; when the last such item
     goes, the empty folder is removed. Today the props regression
     `folder_deleted_around_a_listed_item` keeps such a folder; whether it
     is listed and never sent up is not checked. Tests: holds-denied,
     holds-in-use (sync.md 3.17 R44).
   - R46: the slow retry sends writes only, once per period
     (`problem_retry_s`), and once more at a lock's `until`; a retry that
     meets 404/409/412 reads the feed; no mounts read at a settled point.
     Test: slow-retry.
   - R47: no wait opened while a replaced content is under a temp name;
     no request after a crash before it is back at a real name. Test:
     window-busy.
   - R48, R50: nothing if R22 and R27 hold; test restore-then-news and
     mutant-blind-retry-twin's honest half.
   - R49: the listing of 3.14 / R21 part 3 / R44 is one row, true while its
     cause stands, outlives a restart. Tests: R21 (d) continued,
     kept-listed-restart.
   - R51: a folder renamed on the device onto a waiting item's name: the
     waiting item steps aside on Hearth by a rename of its own entry
     (R11), two entries are never made one. Tests: seed 562,
     waiting-near-miss, waiting-folder-shared.
2. Findings 18, 19, 41 and the notes (20 to 40, 42) of
   origin/review-core b366666 docs/reviews/2026-11-27-core.md; then 15
   (clippy pedantic for crates/core and crates/store) in its own commit.
3. The last proof and the ready-for-review entry, with the first sync of
   a million entries measured again (docs/performance.md).

Not changed, seen on the way: R42's holder is looked for among items
the scanner pictures; an ignored item that holds the name under the
volume's rules is not seen as a holder (a download onto it meets
`Exists` and is planned again). The planner's `remote_place` serves R10
and R42; other nodes' checks read it too, so a note may be recorded for
a node while another is planned (as R10's already was): harmless, the
note is taken when that node is planned.

## 2026-11-28, evening: R42, a name another item here holds (core-fix)

- R42 as ruled: when Hearth renames an item the device keeps at its
  base's place to a name that another item here holds under the volume's
  rules (not exactly) and keeps, the item keeps its name on the device,
  is listed `name_clash` with `other_name: Hearth calls it ...`, and syncs
  on by identity, as R10's (`Planner::remote_place`, `staying_holder`).
  The holder is never renamed, moved or held; a holder that is itself to
  take another place Hearth gave it is still waited for; the holder's
  change or departure plans the item again (it is registered as the
  item's blocker). Moved by Hearth into another folder too: there under
  its own name when free there, otherwise it stays, listed the same.
  Planner notes now carry their kind (`take_note` gives `(ProblemKind,
  String)`).
- Tests (crates/core/src/tests/r42_r51.rs): `r42_clash_rename` fails on
  698a3bf (the item was listed and its edit never reached Hearth's
  `REPORT.TXT`); `r42_clash_rename_freed` and `r42_clash_rename_lost_db`
  already held on 698a3bf (the pairing by exact name first was built with
  E10, the freed name by the clash's blocker) and stand as the ruling's
  tests. Found on the way, kept as `props::regression_a_new_file_where_
  hearth_moves_one_is_not_r42`: exactly one name wanted twice is 3.5's,
  not R42's.
- R43 already held before this commit: `r43_kept_folder_returns` and
  `r43_kept_folder_file` (the plan's kept-folder-returns and
  kept-folder-file) pass on it; built earlier with the kept folder's
  merge in `check_local_target` (props regression `a_folder_kept_for_
  ignored_files_meets_a_new_folder_of_its_name`).
- Proof: the whole core suite (300), clippy as CI runs it, fmt;
  PROPTEST_CASES=20000 of the random-run properties (23 passed, 190 s,
  release).

## 2026-11-28, evening: E30, every write carries the device's epochs (core-fix)

Built against contract changelog (l) (Hearth 278e3228, read at af63b034
and later); `CONTRACT` is not moved here: the simulated server's (l) is
on sim-fix (a167b29) and the pin moves with the merge of both.

- With `epoch-writes` in hello, every write that changes a mount carries
  the epochs of the mounts its plan read (`Engine::write_epochs`: the
  node's mount, the mount its entry came through, the target folder's,
  and for R53's circle every member's), taken from the mount rows, whose
  epoch changes only with a resync that drops the mount's operations.
- Sent for good once sent: `MetaKey::EpochWrites` (`epoch_writes`, no
  schema change) is committed before the first such write leaves; a
  restart or a hello without the feature keeps sending it. A confirmed
  new instance clears it.
- 412 `epoch` is `ErrorCode::Epoch` and `Failure::Resync`: `fail_op`
  resyncs every mount whose epoch the write carried, without base and
  ids (`resync_without_history`, the former `cannot_be_true`, which the
  resync of rule 9 also calls); the resync drops the operation (an
  upload with a session is aborted first, R26). A `SwapRemote` refused so
  goes with the resync, not into its way back.
- The lead's request: `Details::condition`; a 428 with condition `epoch`
  is decided on that field. It is listed `refused` and not sent again as
  it was; the flag is recorded before the listing, so the next try of the
  item (a change, or the slow timer) carries the epochs. The engine meets
  this 428 only when its store lost the flag (a lost database while
  Hearth holds the device to the header), so rather than stopping the
  mount for good it records what the store lacked (docs/decisions.md).
- Tests (crates/core/src/tests/e30.rs), each restore landing between the
  plan and the write: `e30_a_replace_planned_before_a_restore_keeps_both_
  contents` (seed 166), `e30_an_edit_after_a_restore_does_not_replace_
  what_hearth_has` (seed 149), `..._a_delete_..._is_not_sent`,
  `..._a_folder_delete_..._is_not_sent`, `..._a_rename_..._leaves_the_
  item_at_both_places`, `..._a_session_started_before_a_restore_is_
  aborted_not_finished`, `..._a_swap_planned_before_a_restore_goes_with_
  the_resync`, `e30_every_write_carries_the_mounts_epoch`,
  `e30_the_header_is_never_dropped_once_sent`, `e30_without_the_feature_
  no_epochs_are_sent`, `e30_a_428_for_missing_epochs_lists_the_item_and_
  the_next_try_sends_them`, `e30_after_a_lost_database_only_epochs_
  applied_since_are_sent` (the lead's condition: what a next try sends is
  an epoch applied after the resync). Mutation check: with no epochs sent, ten of
  the eleven fail (all but the one without the feature); with the flag
  not read, the restart and the 428 tests fail; with the 428 ignored, the
  428 test fails. `failure::tests::the_four_classes` covers the two new
  classifications.
- Proof on 698a3bf's code: the whole core and store suites, clippy as CI
  runs it (the workspace), fmt; PROPTEST_CASES=20000 of the random-run
  properties (22 passed, 108 s, release).

For the owners of crates/remote and crates/sim (public changes):

- `Remote`: a last argument `epochs: &Epochs` on `create_file`,
  `replace_content`, `make_folder`, `move_entry`, `copy`, `delete_file`,
  `delete_folder`, `upload_start` and `upload_finish` (not on chunk,
  status or abort). Send `X-Hearth-Epoch` with exactly those epochs, one
  line joined by `, `, when not empty; no header when empty; keep no
  state about them.
- `remote::Epochs` (`none`, `of`, `is_empty`, `as_slice`, `contains`).
- `ErrorCode::Epoch` (`parse("epoch", _)`), `Details::condition` (from
  `details.condition`, 428).
- `failure::Failure::Resync`: a match over `Failure` gains it.
- `MetaKey::EpochWrites` (`ALL` has 14 keys).
- The test kit's Hearth offers `epoch-writes` by default
  (`FakeRemote::epoch_writes`), judges epochs whatever hello says,
  answers 412 `epoch` and 428 with `condition`; `write_epochs`,
  `epoch_refusals`, `device_sent_epochs`, `hold_device_to_epochs`.

## 2026-12-01: the proof's seeds after the third review (sync-model, branch model-fix, not merged, in progress)

## 2026-12-01: the proof's seeds after the third review, the clean proof on 7211042 (sync-model, branch model-fix, not merged, ready for the delta review)

Continued from af99e25. Ready for the delta review: the whole proof on
7211042 is clean (the last paragraph of this entry).

What changed since af99e25, each seed fixed at the root with its
regression (tests/regressions.rs, tests/rulings.rs, tests/decision_table.rs,
src/check/tests.rs) and a companion where a rule narrowed; docs/model.md
has the readings ("Readings of the model's own, from the proof on
af99e25", "R-E2EE-MOVE", "The name refusal wins"):

- The proof on af99e25 (spans 0 to 15999), 47 seeds: 5cfde52.
- The proof on 5cfde52: 64bd5fa (17014, 17825, 16178) and 8a37b8e (the
  lead's R-E2EE-MOVE and about 25 seeds in 9 families; R18 in the merge,
  seed 20841).
- The proof on 8a37b8e: fac59b4 (3272 second shape), 860b987 (14398),
  8fc8ab3 (16717, 17014 second shape, 33273).
- The simulator's listed failures (26f1ec1): R21 test (c) was a model
  fault, now fixed; MQ3 needs the new word `admin share-top-rename`
  (docs/model-needs.md), and the simulator has to record it; MR16 is an
  engine fault (it lists an HFS+ NFD name `not_nfc` instead of
  normalising it; the right reason is `too_long`). Reported to the lead.
- The proof on 914c1b5 (runs16): 15 of 17 spans clean, both determinism
  pairs the same (366ed691..., 6d08fdae...); seeds 28085 and 32975
  (third shape) fixed in 7211042.

The clean proof, on 7211042 (every span built from that one committed
head, in a worktree of its own, two build volumes;
`.scratch/runs17/spans.sh`, `MODEL_REQUIRE_CELLS=1`): seeds 0 to 33999,
34,000 scenarios, 12,044,809 steps checked, 150,083 settled points
(57,130 against the exact outcome), 6,357 removals passed as R52's
accepted risk, no failing seed; every one of the 17 spans of 2,000
reaches the 40 cells of the decision table (40 of 40). Longest run:
5,563 steps (seed 4483). Determinism (I13): seeds 0 to 499 and 17000 to
17499, each in two processes, the digests the same (seeds 0 to 499:
366ed691cb7834edc5afbae4fa926882f2a63489b36a45c13f9fe6e169c697db; 17000
to 17499: 6d08fdae89160470ff76296a415de29dd22ac948fc1f7f510ed86ed4381a697a;
both unchanged from the proof on 914c1b5). The proof worktree and its
two volumes are removed.

## 2026-11-29: the third review's findings (sync-model, branch model-fix, not merged, in progress)

Continued from 44043fa. Answers docs/reviews/2026-11-29-model.md on
origin/review-model3 (341d3fc). Built against Hearth main: the plan as
before (51f503fc with 517c4d97, 6ed0732a, c609e721, 79c1a8ac); the
contract through (o) (f6fb4f35), (p) (4a7f1208) and (q) (cf74324b). `CONTRACT` is not moved here.

| Finding | Test |
| --- | --- |
| 1 (blocks), seed 32831: a removal the device still holds back at a settled point (its row there, the item or something in it listed) stays the person's after it (`check_folder_deletes`, `held_back`) | `seed_32831_a_held_delete_outlives_the_settled_point`; companion `seed_32831_companion_a_delete_nothing_held_is_reported` |
| 2 (blocks), seed 33940: each entry's item is followed on the disk from its synced row through every move on the disk once, the person's and the engine's; a row the engine records adds its own path (`EntryPlaces`) | `seed_33940_renames_are_not_replayed_over_rows_already_moved`; companion `seed_33940_companion_a_folder_the_person_kept_is_reported` |
| 3 (blocks), seed 32975: R8 keyed by the item's entries, not its content (`item_places`); the moved file's content may stay once per move | `seed_32975_r8_is_keyed_by_the_item_not_its_content`; companion `seed_32975_companion_the_deleting_sides_own_move_earns_no_r8` (also finding 10: kills M2) |
| 4 (blocks) and Q2: `place_taken` compares a mount's place exactly (NFC; contract (o)); a folder whose synced row names an entry Hearth has holds its name by R42; the stand-in the same | `review3_finding_4_a_home_folder_differing_in_case_keeps_its_name` (both ends untrue), `review3_q2_a_new_folder_differing_in_case_goes_up_into_home` |
| Q1: a folder whose every file equals the mount's is the mount's; one with a file of its own takes the place, also after a lost database; a device knows a mount's folder until it loses its database (`History::knows_mount`), a restore's resync keeps that | `review3_q1_after_a_lost_database_an_equal_folder_is_the_mounts`, `review3_q1_after_a_lost_database_a_folder_with_its_own_file_is_listed` |
| 5 (blocks): `check_mount_place_taken` judged from the trees: nothing sent into the mount (I3, any write and any upload: also M3), and the folder listed by the settled point (I10) | mutant `i3_merges_a_persons_folder_into_an_arriving_mount` (`MergesFolderIntoArrivingMount`); `review3_finding_5_an_unlisted_folder_at_a_mounts_place_is_reported` |
| 6 (blocks) and Q3: R6's departure, return and watch, and the settled outcome's departed shares, keyed by the mount's identity (`MountView::id`, a trace change: docs/model-needs.md); the stand-in takes back only the folder that very mount left, at the place it is back at | `review3_finding_6_another_mount_at_a_departed_folder_is_something_else` and its companion; `review3_q3_a_departed_mount_returns_at_another_place` and its companion |
| 13, M7: the truth rule of `no_longer_shared` alone | `review3_m7_no_longer_shared_needs_a_mount_that_left` |
| 7, MQ12: an approved loss must have been due when the pause was shown (on the disk, the entry gone from Hearth or holding another content then; on Hearth, the row gone or changed on the disk then) (`approved_loss`) | `review3_finding_7_an_approval_covers_only_the_plan_shown` (probe p4) |
| 13, M4: an approved item another side moved away and back since the pause counts afresh | `review3_m4_an_approved_item_moved_by_another_counts_afresh` (both ways) |
| 8: a mount's change of path, `admin mount-move <mount> <to>` (a format change), and a web rename of a mount's top: the stand-in's mount follows its root; `check_mount_moves`: no delete of the mount's entries, nothing of it sent again | `review3_finding_8_a_mount_that_moves_is_followed` (probes p5, p5b), `review3_finding_8_companion_a_moved_mount_is_not_deleted_or_sent_again` |
| 9, M1: the content condition of Remove | `review3_finding_9_*` |
| 10, M2: R8 only for another side's move | `seed_32975_companion_the_deleting_sides_own_move_earns_no_r8` |
| 11, plan 3.10: the watch of a file in use ends only at the person's act or `in-use-end`; an engine step that takes it away or moves it is reported (`check_in_use`, `History`) | `review3_finding_11_a_download_into_a_file_in_use_in_two_steps` (probe p6, both shapes) |
| 12: the generator's fifth stream: a third share `Team (2)`; home at a mount's name (both spellings); a device's folder at an arriving mount's place made offline; `admin mount-move`; a departed `Team (2)` meeting `Team`; the encryption policy | generator `mount_rulings_and_contracts_o_and_p_are_generated` |
| Contracts (p) and (q) (cf74324b) and the lead's rulings (listed once, as the folder; one retry per policy item or listing of home; synced once lifted): `admin e2ee-required on|off` (a format change); the stand-in refuses a plain top folder once, keeps and lists it `e2ee_required`, never sends it again; `check_e2ee_refusals` (I7); the listing's truth (`listing::e2ee_refused`) | `contract_p_a_plain_top_folder_is_refused_kept_and_not_sent_again`, `contract_p_companion_a_repeat_or_a_missing_listing_is_reported` |
| A span of 2,000 seeds on this work, before the proof: seeds 1553, 1367, 532 (I2, stand-in: it held a file in use by its old path after its own engine moved the folder above it, and downloaded into it; it now follows its engine's folder moves); 173, 1741, 833 (I10, I8: a move into a top folder refused `e2ee_required` waits with it; Hearth's pointer is true through the folder's listing, as for M21; a row stands for its entry through a pair at the entry's present place); 1001, 1938, 1971 (I3, a checker fault: epochs judged by the mount's identity, not its place); 1938 (I1, a checker fault older than this work: a content the departed share never took away is retired by the person's edit in its folder, `kept_for_return`); 182, 428, 660, 1377, 1461 (I10, stand-in: no create of a top folder outside sync under the policy); `place_taken` read the place below a folder of every path (a panic) | `seed_1553_*`, `seed_1367_*`, `seed_532_*`, `seed_173_*` and its companion, `seed_1741_*`, `seed_833_*` and its companion, `seed_1001_*`, `seed_1938_*` and its companion, `seed_182_*`, `review3_place_taken_*` (both ways) |
| Notes: 14 (the header names (o) and (p)), 15 (the three comments), 16 (the guard is `check/guard.rs`; the place bound once), 18 (MQ10's bound counts only files that differ from Hearth's at their path), 19 (docs/model-needs.md: what a runner's server keeps) | |

Format and trace changes for the simulator (docs/model-needs.md):
`MountView::id` (the mount's id, storage and root as one value); the
scenario words `admin mount-move <mount> <to>` and `admin e2ee-required
on|off`; a write refused `e2ee_required` is `Outcome::Refused(403,
"e2ee_required")`, and the folder is listed `e2ee_required` once, as the folder; an `admin e2ee-required`
step that changes the policy is the home feed's policy item (contract
(q)), on which each refused create is tried once more.

## 2026-11-29: the second review's findings fixed, plan 3.10 and 4.3, the lead's rulings in full, MQ12, mount_place_taken and contract (o), the clean proof on 4bb4dde (sync-model, branch model-fix, not merged, ready for a second look)

Continued from 0322205. Answers docs/reviews/2026-11-28-model.md on
origin/review-model-2 (8040700). Built against Hearth main: the plan at
51f503fc with 3.4 rule 3 (517c4d97), R1's quiet day (6ed0732a), 3.10's
file in use (c609e721) and 4.3's moves between mounts (79c1a8ac); the
contract through (m) (8cf3ad8e). `CONTRACT` is not moved here.

| Finding | Commit | Test |
| --- | --- | --- |
| 1 (blocks), seed 16134: the stand-in put two items at one name on a FAT disk (a rotation of three names through a place the disk denies); an item made to keep its name on the device holds it in turn (`keep_places_of_holders`) | 910f5e0 | regressions `seed_16134_a_rotation_through_a_denied_place_keeps_one_item_per_name` |
| 2 (blocks), seed 16281: a rename after a lost database brings the old name back (I12); the checker counted only files at their old path; a file moved away before the engine acted again lets Hearth's file at the old name stay beside it, once per move (`outcome::moved_after_loss`) | b5a828c | `seed_16281_a_rename_after_a_lost_database_brings_the_old_name_back`; companion `seed_16281_companion_without_the_rename_a_third_copy_is_reported` (also a fourth copy with the rename) |
| 3 (blocks), seeds 16714 and 16900: the stand-in asked what Hearth kept by the merge's own id of an item under an ignored name (`Dev::entry_of`); and (16900, a checker fault found beside it) the way back from a `no_trash` item to its row did not cross the engine's own move of a folder above it (`History::note_engine_moves`, read from a step whose one change is a move) | 64aa597, b19323e | `seed_16714_what_hearths_versions_kept_is_not_listed_no_trash`, `seed_16900_a_no_trash_file_is_followed_through_the_engines_move_of_its_folder`; companion `seed_16900_companion_a_no_trash_listing_hearth_kept_is_reported` |
| 4 (blocks): a Remove answers only an item listed `no_trash` on a device without a trash when pressed, with the content it held then (`check::removable_items`; the stand-in the same) | 90d2686 | `review2_finding_4_a_remove_on_an_unlisted_item_excuses_no_unlink` (both ways) |
| 5 (blocks): R8's allowance once per move of the content out of the deleted folder by a person of another side, since the last settled point (with 14383's observation rule as before) | 5a41653 | `review2_finding_5_r8_needs_a_move_out_of_the_folder` (both ways), `review2_finding_5_r8_lets_the_moved_item_stay_once` |
| 6: MQ10 one copy per losing version: per device and content at most as many copies as the disk held files of it when the step began | f8f00c8 | `review2_finding_6_mq10_one_copy_per_losing_version` |
| 7: an approval ends at another device's write that changes Hearth (an outside event for every other device); the stand-in the same (the mutant `TakesConfirmationAhead` now keeps its approval across it too) | 1a1568a | `review2_finding_7_an_approval_ends_at_another_devices_write` (inside the approval and after a settled point); `seed_3588` gains Lap's answer to the pause this now brings, as its comment says |
| 8: only a `mass_change` pause's confirmation opens an approval; a root or instance confirmation is an outside event (checker and stand-in) | 1a1568a | unit `r1_a_confirmed_root_pause_approves_no_mass_change` |
| 9: the guard counts per path on the disk and per entry on Hearth, never netted across paths (`check/disk.rs`: `disk_change`, `disk_losses`, `hearth_losses`); a loss into the temporary place counts when it leaves it other than back to a real name; one visible disk change per engine step is a runner rule (`check_one_disk_change_per_step`); the stand-in makes its rounds step by step (`move_stages`, `fill_stages`, `adopt_folders`) and counts its own recorded steps with the checker's function (`files_changed_at`), at each step's time (note 18), with `CheckConfig::plan_defaults` and `QUIET_DAY_US` (note 19) | b19323e | `review2_finding_9_sixty_overwrites_beside_sixty_copies_pause` (Lap pauses; the round in one step is the runner's slip and sixty unasked overwrites); unit tests in `check/disk.rs` |
| 10: R6's watch ends only when the person deletes the folder, moves it away or makes it a file, or the share returns | 7ec0313 | mutant `i10_takes_a_departed_share_away_after_an_act_inside_it` |
| 11: plan 3.10, file in use: `fault <d> in-use <path>`, `in-use-end`; `EngineAction::DiskRefused`; listing `in_use` true after two refusals, explaining both sides and R44's folder; the slow retry allowed (a download and the refusal are one attempt); no download into a file in use (`check_in_use`, I2); generated from a third stream; the stand-in holds the file back, refused twice | 7ab82e0, d974075, ae4ebdb | `review2_finding_11_*` (five: the listing after two refusals and the wait, one refusal untrue, a download into it, the slow retry once and twice, R44); generator `files_in_use_are_generated_and_let_go`; seeds 82, 2175, 2774, 2222 of the runs (a file is in use only while the disk has it, and a root away hides it) |
| 12: the nightly runs the model with `MODEL_REQUIRE_CELLS=1`, a new span of 2,000 seeds each night | eeaa714 | (.github/workflows/nightly.yml) |
| 13: plan 4.3: `MountSpec::kind`, `MountView::kind` (the contract's kind; scenario format 2, `kind=`; version 1 still read, all primary shares); `check_moves_between_mounts`: both epochs on a move between primary mounts, no move by id to or from external storage, no delete of an entry the person moved across primary mounts while that mount is there | d974075, ae4ebdb | unit `plan_4_3_a_move_between_mounts` (both epochs right; a copy and a delete reported; external by kind reported; no trash and no versions is no external storage); `m_412_epoch_only_for_a_stale_epoch_the_write_named` reads 4.3; seed 3430 |
| MR-E46 (the simulator's E46): a folder Hearth renames out of an ignored name comes down; the exact outcome's synced tree leaves Hearth's ignored entries out | 0211a43 | rulings `sim_e46_a_folder_renamed_out_of_an_ignored_name_comes_down`; companion `sim_e46_companion_a_renamed_out_folder_left_on_hearth_is_reported` |
| Seed 2561: the stand-in lets go of a file in use at its person's act that leaves its path empty, as the checker does (`let_go_of_files_gone`) | f6a946b | `seed_2561_a_file_moved_to_the_place_of_a_file_in_use_is_not_in_use`; companion `seed_2561_companion_the_newcomer_listed_in_use_is_reported` |
| The simulator's words `root-vanish-at` and `edit-after-rename`: I6 judges the engine's local picture in a step the root went in; I1 and I2 a program's write under the temporary name; generated from a fourth stream | 396aae3 | mutants `i6_reads_a_root_that_vanished_during_a_scan_as_empty` (`MissingRootAsEmpty`), `i1_removes_a_temporary_file_unchecked`, `i2_removes_a_temporary_file_unchecked` (`RemovesTemporaryUnchecked`); rulings `sim_root_vanishes_during_a_scan`, `sim_edit_after_the_move_to_the_temporary_name`; `words_seed_*` |
| MQ12 (the lead, 2026-11-29; the simulator's quick seeds 23, 61, 85, 99, 119, 163, 165): a confirmation approves exactly the plan it showed, item by item (`check::approved_loss`, `ApprovalWatch`: entry, content and place, changed since by nobody but the device's own engine), through unrelated writes, another device's among them; a removal or overwrite outside it, or of an approved item changed since, counts afresh; the approval ends only at the settled point or the next confirmation; the mounts and sides it named are read when it ends, and its steps judged then. Readings of the model's own, from the seeds of the work: the engine's own writes are the plan at work (seed 963); a synced row is found through the person's moves (963); the engine's own moves are followed back (239); an item without an entry by its path and the folders above (3183). The stand-in sorts its plan and its steps with the same function, and ends approvals only where the checker does; the mutant `TakesConfirmationAhead` is now a standing answer | 2bbce53 | `seed_61_an_approval_outlives_another_devices_upload` (the seed, and in the simulator's order); `mq12_a_burst_outside_the_approved_plan_pauses`; `mq12_an_approved_item_edited_before_its_overwrite_counts_afresh` (web and person, both ways, with the mutant); `seed_963_an_engines_own_writes_change_no_approved_item`; unit `mq12_an_approval_holds_each_item_as_its_pause_showed_it`, `mq12_a_path_is_followed_back_through_the_engines_moves`; finding 7's test, renamed `review2_finding_7_another_devices_burst_is_no_part_of_an_approval`, reports the burst as before; mutant `a_confirmation_given_ahead_answers_nothing` bites; seeds 239 and 3183 hold |
| MR-E41 again (the lead, 2026-11-29: the simulator's seed 43 still failed): the simulator's engine moved `kk` aside before sending the delete of the Kelvin-sign file, and sent the folder up in a later run. An entry the device synced and its person took off the disk holds no name there (`listing::hearth_item_clashes`), and a Hearth `name_clash` whose reason ended holds nothing, on the record or not (`touched_listed_items`) | 2bbce53 | `sim_seed_43_the_clash_ends_at_the_persons_delete_whatever_is_sent_first` (gives the simulator's finding word for word on the old rules); the companion `sim_seed_43_companion_while_the_clash_holds_the_item_waits` still reported |
| Seed 1544 (I3, plan 4.3's rule, older than this work: it fails on 688d25e too): a file made again at a name its person deleted is a new item; the old row does not move with its folder to another mount (`rows_moved_with`) | 2bbce53 | `seed_1544_a_file_made_again_at_a_deleted_name_did_not_move_with_its_folder`; companion `seed_1544_companion_a_moved_entry_deleted_on_hearth_is_reported` |
| Seed 2491 (I1; a stand-in fault in `edit_after_rename`, found by the proof on 2bbce53): the program's write under a temporary name took a file whose content Hearth kept only of another entry (a copy); it now takes only one whose content Hearth holds, or kept of that very entry (I1's places) | 9edc5e8 | `seed_2491_a_program_writes_only_into_a_file_hearth_keeps` |
| The simulator's MR-EAR (its quick seed 45): Hearth lost a content behind its back, and a program's write under the temporary name overwrote the device's last copy in the engine's own step. I1 reads the step where the fault's content first enters the temporary place as that write; the one content the disk lost there is the program's, not the engine's (`overwritten_by_program`) | a13afc2 | unit `mr_ear_a_programs_write_over_a_content_hearth_lost_is_not_the_engines` (with its two companions: no write set, a write set that did not fire there) |
| Seeds 12350, 15233, 13736, 15636, 17386, 23141, 24718, 28525, 28890 (I3, plan 4.3's rule; the proof on a13afc2, failing on 688d25e too): a move across mounts to a name outside sync leaves sync, and its delete on Hearth is R21 part 2's; no move by id was due | 789d2b4 | `seed_15233_a_move_across_mounts_to_an_ignored_name_leaves_sync`, `seed_12350_a_move_across_mounts_into_an_ignored_folder_leaves_sync` |
| Seeds 26800 and 18115 (I7; the lead's ruling, 2026-11-29: a move beside a delete of the same unchanged file is row D; R8 only for a file deleted because its folder was): the merge read R8 from the trees alone; on Hearth's side an entry removed by a marker of its own was deleted by itself (`DeviceContext::removed_alone`, `IdTree::removed_by_themselves`, in the stand-in and the exact outcome) | f19da09 | `seed_26800_a_move_beside_a_delete_of_the_same_file_is_row_d`, companion `seed_26800_companion_a_file_gone_only_with_its_folder_survives_by_r8`, `seed_18115_a_file_deleted_before_its_folder_was_made_a_file`; decision table `r8_a_file_hearth_removed_before_its_folder_stays_d` (both ways) |
| Seed 9733 (I7, a checker fault): at a settled point what a rule let stay is live also as often as one disk holds it (a copy left local, `read_only_create`, beside Hearth's file come down again after a restore) | f19da09 | `seed_9733_a_local_copy_beside_hearths_file_is_a_file_of_its_own`; companion `seed_9733_companion_a_further_copy_is_reported` |
| Seed 10467 (I7, a checker fault): a file the resync after a restore met in use is undecided at the settled point; the resync's allowance lasts for it to the first settled point at which it is no longer listed `in_use` (`in_use_undecided`) | f19da09 | `seed_10467_a_file_in_use_through_a_restore_is_decided_later`; companion `seed_10467_companion_a_second_copy_is_reported` |
| Seed 17077 (I10, a checker fault): an item kept under its own name (R10) whose content's swap moves it to its temporary name, where a program writes into it, is not touched when it is back under that name by the end of the engine's run | f19da09 | `seed_17077_a_paired_items_content_swap_keeps_its_name`; companion `seed_17077_companion_an_item_not_back_by_the_runs_end_is_reported` |
| Seeds 19530 and 23599 (I8, I3 R27; a stand-in fault): a kept-back item's old synced row and another entry the device moved to that place made two rows at one path; the kept row moves to where the item is on the disk (`held_rows_give_way`) | f19da09 | `seed_19530_a_kept_back_row_gives_its_place_to_the_entry_moved_there`, `seed_23599_a_kept_back_row_does_not_show_through_later` |
| Seed 19568 (I10, a checker fault): R21 part 3's `kept_for_ignored` is asked of the folder the person deleted, known by its entry; a new folder another device made at that path is another folder | f19da09 | `seed_19568_a_new_folder_at_a_deleted_folders_path_is_another_folder`; companion `seed_19568_companion_the_deleted_folder_kept_on_hearth_is_listed` |
| Seed 20536 (I9, a fault of the merge, stage 8): a new file of the disk and a new file of Hearth's under one name as the volume compares names, with equal content, are one file, Hearth's, at Hearth's spelling (3.8, 3.5's creation row); different contents stay the clash (the lead's ruling on the simulator's seed 43). The stand-in finds the disk's file as the volume finds a name | f19da09 | `seed_20536_one_name_on_the_volume_and_one_content_is_one_file`; decision table `creations_one_name_on_the_volume_and_equal_content_adopt_as_one` (both ways) |
| Seed 20574 (I10, a checker fault): a person's rename is followed back by the disk's own spelling of the move (`History::note`), not the act's | f19da09 | `seed_20574_a_rename_by_another_spelling_keeps_the_way_to_its_row`; companion `seed_20574_companion_a_no_trash_listing_hearth_kept_is_reported` |
| Seeds 21271 and 25597 (I7, a checker fault): a file a person moved out of a leaving share goes up from where it is (seed 7525's rule) also with an older content than another person gave the share's entry meanwhile (`moved_out_older`) | f19da09 | `seed_21271_a_file_moved_out_of_a_leaving_share_keeps_its_older_content`, `seed_25597_a_file_moved_out_of_a_team_folder_edited_meanwhile`; companions `*_companion_a_second_copy_is_reported` |
| Seed 22932 (I1, a checker fault): at a replaced root, a file of Hearth's that another device's person has replaced, not yet sent, keeps no content of the old root alive | f19da09 | `seed_22932_a_file_waiting_to_be_replaced_keeps_no_lost_copy_alive`; companion `seed_22932_companion_without_the_edit_the_content_is_required` |
| Seed 23556 (I9, a stand-in fault): a content the round itself sends as a new file (a conflict copy Hearth alone can hold) needs no `no_trash` listing (`keep_without_trash`) | f19da09 | `seed_23556_a_copy_sent_by_the_round_needs_no_no_trash_listing` |
| Seed 23595 (I8, I1; a stand-in fault): a new file kept back because the place it stands for through its folder's pair is refused is listed `refused:` on the device (`hold_back`) | f19da09 | `seed_23595_a_new_file_kept_back_through_a_folders_pair_is_listed` |
| Seed 24168 (I7, a checker fault): a file one person deleted and another edited is retired once also where the device's file stands for the entry through a pair (`replaced_file`) | f19da09 | `seed_24168_one_file_two_people_replaced_through_a_pair_is_retired_once`; companion `seed_24168_companion_the_content_is_required` |
| Seed 24671 (I10; two stand-in faults and a checker gap): a departed mount's folder is found by its place when the disk does not hold the mount's ids (`share_left_on`); R6's "nothing in it is uploaded anywhere" is judged (`DepartedShares::touched`); a shut-out file is never adopted as Hearth's (`adopt_identities`) | f19da09 | `seed_24671_a_departed_folder_found_by_its_place_is_shut_out`; companions `seed_24671_companion_an_upload_from_a_departed_folder_is_reported`, `seed_24671_companion_hearths_new_file_at_a_departed_folders_path` |
| Seed 25047 (I7, a fault of the merge, stage 3): a create's right is judged where it lands, its folder at its place in the outcome (a folder moved into a read-only mount goes back by R18, and what was made in it goes up) | f19da09 | `seed_25047_a_file_made_in_a_folder_moved_back_goes_up`; decision table `permissions_a_create_is_judged_where_its_folder_lands` (both ways) |
| Seed 25353 (I7, a checker fault): an unsent change follows the engine's moves of its folders, and is held where the move took it | f19da09 | `seed_25353_an_unsent_edit_follows_the_engines_move_of_its_folder`; companion `seed_25353_companion_a_second_copy_is_reported` |
| Seed 27254 (I10, a stand-in fault): a download that waits for a name a kept-back item holds is listed on Hearth only (`newcomers_wait_on_hearth`) | f19da09 | `seed_27254_a_download_that_waits_is_listed_on_hearth` |
| Seed 28756 (I1 E33, a stand-in fault): the row of an entry Hearth moved out of a leaving mount stays only where the disk holds that entry outside the mount's folder (`share_left_on`) | f19da09 | `seed_28756_a_row_moved_out_of_a_leaving_share_is_not_kept_for_a_file_inside` |
| Seed 30787 (I2, a checker fault): I2 reads a program's write under a temporary name as I1 does (MR-EAR) | f19da09 | `seed_30787_a_programs_write_over_an_unsynced_content_is_not_the_engines`; companion `seed_30787_companion_without_the_programs_write_i2_reports_the_step` |
| The lead's ruling on seed 20536 (asked by the model): one name on the volume and one content is one file, Hearth's, at Hearth's spelling; different contents stay the clash (seed 43) | 705f583 | `seed_20536_companion_different_contents_stay_the_clash`; docs/model.md, "Rulings of the lead" |
| The lead's ruling `mount_place_taken` (2026-11-29; the simulator's MR-MPT, its rulings/e49): a folder at a new mount's place becomes its root only if the device knew it as that mount's folder, or it is empty or holds only names outside sync; otherwise it is listed at both ends, left untouched, nothing in it uploaded (I3, `check_mount_place_taken`); a mount that left takes its folder (R6). The stand-in lists it when the device meets the mount (`take_mount_places`) and frees the place when the person moves the folder away. With it contract (o) (Hearth main f6fb4f35): an arriving mount takes the first free numbered name where home holds its own (`free_mount_place`); the checkers read a mount's place from the snapshots (`outcome::mount_placed`) | 84b9c96, f16485a, 735ee60 | `ruling_mount_place_taken_*` (listed; an upload reported; empty or ignored-only becomes the root, both ends untrue there; a mount that left takes its folder; moved away frees the place), `sim_e49_a_private_folder_at_a_shares_place_is_listed_and_sends_nothing`, `contract_o_a_mount_arrives_under_the_first_free_numbered_name` |
| The proof on 705f583 (spans clean but 20000 and 24000; digests the same): seed 20536 unshrunk (I9): the equal new file is adopted before stage 7 meets an exact name of another content (`adopt_equal_new_files`); seed 25597 shrunk anew (I7): an unsent change made in a share's folder before it left is held there (R6) | 635ae82 | `seed_20536_the_equal_file_is_adopted_before_an_exact_name_of_another_content`, `seed_25597_an_unsent_edit_in_a_departed_folder_is_held_there`; companion `seed_25597_companion_held_in_a_departed_folder_a_second_copy_is_reported` |
| The proof on 635ae82 (spans clean but 24000; digests the same): seed 25597 a third time (I7): a file moved out of a leaving share may stay with a content another person's unsent edit replaced (`moved_out_contents`) | 4bb4dde | `seed_25597_a_file_moved_out_whose_content_another_person_replaced_unsent`; companion `seed_25597_companion_both_moved_out_a_second_copy_is_reported` |

On MQ12, two choices said here for the reviewer: another device's
write still starts a new run of the engine for the denominator, as
before (MQ12 is about approvals, not about the tree a plan is counted
against); and an approval's own steps are judged when it ends, so that
a mount its pause named counts from the confirmation even where the
engine meets an item outside the plan before it has done the plan's
own. Seed 3588 and the mutant `TakesConfirmationAhead` were read again:
3588 keeps its last confirmation (finding 8; Lap holds no approval);
the mutant had to become a standing answer, since under MQ12 an early
confirmation approves nothing a later delete changes.

Notes: 14 (the rulings in their words: docs/model.md, "Rulings of the
lead"), 17 (the R4 file-and-folder listing asserted; overwrites in the
guard by finding 9's test), 18, 19 (settings and `Kind::mtime`), 20
(the header), 21 (the mutant table), 22 (10717's companion holds the
version rule) and 24 (README) are done. 15, 16 and 23 remain, said in
docs/model.md, "What is left".

Model findings sent meanwhile, fixed: the lead's ruling on the
simulator's seed 43 (E41: a `name_clash` listing holds its Hearth item
only while true; c10c4c6, `sim_seed_43_*` both ways); the simulator's
quick 131 (I11's record ends at a restore; 6ca7828, unit
`i11_a_restore_ends_the_record_of_answered_transfers`). Quick 165 was
the runner's slip (a root brought back without `root-back`), answered.
The simulator's words `root-vanish-at` and `edit-after-rename` are
taken in (396aae3).

For the owners of `crates/sim`: the trace gains
`EngineAction::DiskRefused { path, reason }` and `MountView::kind`; the
scenario format is version 2 (`kind=` on every mount line); `FaultOp`
gains `InUse` and `InUseEnd`; a runner must keep one visible disk change
per engine step, now a checked rule (docs/model-needs.md).

The proof on a13afc2 was clean for seeds 0 to 7999; 31 seeds from 8000
on failed, every one also on 688d25e, so older than MQ12: nine are
answered in 789d2b4, the other 22 in f19da09 (the rows above).

The clean proof, on 4bb4dde (every span built from that one committed
head, in a worktree of its own, two build volumes;
`.scratch/runs10/spans.sh` pointed at it, `MODEL_REQUIRE_CELLS=1`):
seeds 0 to 31999, 32,000 scenarios, 11,522,609 steps checked, 141,357
settled points (58,712 against the exact outcome), no failing seed;
every span of 2,000 reaches the 40 cells of the decision table (40 of
40). Determinism (I13): seeds 0 to 499 and 17000 to 17499, each in two
processes, the digests the same (the digests of seeds 0 to 499: 84ef4b57…; of 17000 to 17499: 652d9388…). The worktree and the three
proof volumes are removed.

## 2026-11-28 (night): the seeds of the proofs on 8273ed0 and 116c17e, plan 3.4 rule 3 (E36), contract (m), the clean proof on ca3f9b8 (sync-model, branch model-fix, not merged, ready for an independent review)

Continued from 798b2b0. Built against Hearth main 8cf3ad8e: the plan's
3.4 rule 3 for E36 (517c4d97), R1's quiet day as at 6ed0732a, and the
contract with changelog (m) (697a3939). `CONTRACT` is not moved here.
The plan's 3.10 change of c609e721 (a file in use) is not taken in.

| Item | Commit | Test |
| --- | --- | --- |
| Seed 3861 (I10): two names swapped offline where the disk denies one place. The lead's ruling: `name_clash` at the device's end of a pair blocks only the name, the content syncs both ways through the pair, I2 holds for the download. Checker: `touched_device_item`, `Listings::explains_device`. Stand-in: the newcomer that waits on Hearth keeps the content the round agreed on, on Hearth and in its synced row (`agreed_content`), not the old row. docs/model-needs.md's table of one item under two paths gains the shape | 95c9326 | `seed_3861_an_item_waiting_for_its_new_name_takes_hearths_edit`; companion `seed_3861_companion_a_waiting_item_with_another_content_is_reported` |
| Seed 1491 (I1): a replace on a mount without versions trashed `c2`, a restore brought it back, a second replace trashed it again. The trace's `DeviceView::trash` was a set, so the second could not show as new (and the person may have emptied the trash between). Now a list, one entry per trashing, only added to; what entered at a step is counted (`newly_trashed`) | 7e1afd2 | `seed_1491_the_same_content_trashed_twice_from_one_place`; companion `seed_1491_companion_a_second_replace_without_trashing_is_reported` |
| Seed 927 (I10): Hearth made a file a folder on a mount that keeps nothing, on a device without a trash; the file stays listed `no_trash` (3.7) and its person moved it deep into another folder; Hearth's folder then took the freed name and its synced row (3.5: a retype is a delete plus a create, row D). `no_trash_on_device` read the row at the earlier place at the settled point. `History` now keeps, at each person's move, the synced rows the moved item stood for then (`rows_when_moved`) | 698abd8, 657fd65 | `seed_927_a_moved_no_trash_item_keeps_the_row_it_had_when_moved`; companion `seed_927_companion_a_no_trash_listing_on_other_content_is_reported` |
| Seed 1343 (3.11): the stand-in compared a round's start with its end, so a delete (`n1`, copied to `n3` by another device, then deleted) was cancelled by `n3` arriving a step later, and Desk passed 50 without a pause. The stand-in now counts as the checker does (R1W): the device's two visible steps of a round apart (`moved_shape`, then the contents put in place), Hearth's writes each alone (only an entry's own move keeps its content) | f82fe78 | `seed_1343_a_delete_is_not_cancelled_by_a_copy_that_arrives_later` (Desk pauses on the 51st) |
| Plan 3.4 rule 3 (E36): a folder keeps its identity by its file id and an unchanged birth time wherever its children went; a reused file id has a new birth time. `check_folder_deletes` already reported `A`'s delete when `A/B` becomes `B/A`; it now also reports a device that moves the entry of a folder its person deleted (or made a file) to a new place. Every volume the model knows gives a birth time; docs/model-needs.md says the runner's disk must show one (a rename keeps it, a new folder gets a new one, also under a reused file id), and docs/model.md that a volume without one is not in the model | 751500b | unit `e36_a_b_into_b_a_keeps_a_where_birth_times_exist`, `e36_a_reused_file_id_with_a_new_birth_time_is_a_delete_plus_create`; rulings `e36_a_b_into_b_a_moves_a_on_hearth_by_its_id` |
| Contract (m) (Hearth main 697a3939, the simulator's E37, C1-unnamed): 412 `epoch` only when an epoch the write named is not its storage's present one; a storage touched but not named is judged by the ordinary conditions. `check_i3_epochs` calls a named epoch stale when it is no storage's present epoch (a storage whose mount is away keeps its last epoch until a restore renews every one) | 116c17e | unit `m_412_epoch_only_for_a_stale_epoch_the_write_named` (both ways); `l_the_epoch_on_every_write` reads the new rule |
| The proof on 116c17e (spans 0, 2000, 4000, 14000 clean; digests the same): seed 7195 (I1, E36's check): a folder its person deleted that a restore brought back and the resync put on the disk again is that entry's folder once more, and may move (`forget_folders_back_on_disk`) | bd4f889 | `seed_7195_a_deleted_folder_brought_back_by_a_restore_may_move`; the unit test of E36 stays the companion |
| Seeds 10724, 11696 (I10): by the 3861 ruling the content of an item waiting for its name syncs both ways; the held-listing rule of `check_i10` still reported a content write to the Hearth end (`other_name`) of such a pair. A `Replace` there is right; a rename is still reported (`Listings::device_reason`) | 4804094 | `seed_10724_an_edit_of_an_item_waiting_for_its_name_goes_up`, `seed_11696_an_edit_of_a_retyped_item_waiting_for_its_name_goes_up`; companion `seed_10724_companion_a_rename_of_the_waiting_hearth_item_is_reported` |
| Seed 9843 (I10, older than this branch): `device_item_clashes` took Hearth's `n3` for a new file's own entry by the synced row there, which is the other end of a pair (a synced file moved into a denied place). A Hearth path a pair ties to another device item is not this item's own | 702b05c | `seed_9843_a_new_file_at_the_name_a_waiting_file_keeps_on_hearth_clashes` |
| Seed 8044 (I8, I10, older than this branch): Hearth moved a file into a folder an NTFS device keeps under its old name (R10), at a place the disk denies; the stand-in kept it back unlisted (Hearth's path compared with the denied place as text), and a Hearth item's `denied` was judged by its own spelling. The stand-in lists Hearth's item `denied` and the device's `other_name`; the rule reads the place through the pair of the folder above (`Listings::to_device`) | 8e400ef | `seed_8044_a_file_moved_into_a_denied_place_through_a_pair_is_listed`; companion `seed_8044_companion_the_kept_back_file_unlisted_is_reported` |
| Seed 13984 (I10, older than this branch), the lead's ruling on the question sent: a file listed `no_trash` still holds its name on the device, so a second spelling of it (NFC and NFD on FAT) keeps waiting, `name_clash`, until the Remove; "blocks nothing else" frees no name it occupies; one device item per Hearth path. The stand-in sent the second spelling up; what stays for want of a trash now holds the Hearth name it stands for (`newcomers_wait_on_hearth`) | ca3f9b8 | `seed_13984_a_no_trash_file_keeps_its_name_from_another_spelling`; companion `seed_13984_companion_the_second_spelling_on_hearth_is_reported` |

For the owners of `crates/sim`: `DeviceView::trash` is now a
`Vec<(String, Hash)>`, one entry per file that entered the computer's
trash, in order, never taken out (docs/model-needs.md); and a simulated
disk should give folders birth times as above.

Ruling questions: one, seed 13984, sent and answered by the lead (the
second spelling waits). 3861 had the lead's ruling before; 927 is
answered by the plan's table (row D and the retype); 1491 and 1343 were
faults of the trace's shape and of the stand-in.

The clean proof, on ca3f9b8 (every span built from that one committed
head, in a worktree of its own, two build volumes; `.scratch/runs9/spans.sh`
pointed at it): seeds 0 to 15999, 16,000 scenarios, 5,366,100 steps
checked, 70,571 settled points (32,188 against the exact outcome), no
failing seed; every span of 2,000 reaches the 40 cells of the decision
table (40 of 40). Determinism (I13): seeds 0 to 499 in two processes,
the digests of all 500 the same. One seed over 20 s (4483: 4,862 steps,
16 s to run). The worktree and the two volumes are removed.

On the way: the proof on 751500b was stopped after its first two spans
(clean) when contract (m) changed the head; the proof on 116c17e ran in
full (spans 0, 2000, 4000, 14000 clean, digests the same) and found
seeds 7195, 8044, 9843, 10724, 11696 and 13984, fixed above at the root.
Of those, 8044, 9843 and 13984 fail on 798b2b0 too (older faults the
longer run reached), and 10724 and 11696 failed there differently (I7).

Fixed tests on ca3f9b8: lib 91, decision_table 88, mutants 50,
regressions 192, rulings 29, and the default property run; clippy
pedantic and rustfmt clean.

Ready for an independent review: the brief's four seeds, plan 3.4 rule
3 and contract (m) are in, and the proof is clean on one head. The
review reads the whole diff from 8f66e0e (the last entry's base) or from
main, against the contract at (m) and the plan's section 2.

## 2026-11-28 (evening): R1W, R1 (b), E35, MQ11, the folder cells, note 40 (sync-model, branch model-fix, not merged, not yet ready for review)

Continued from 8f66e0e. Built against Hearth main 1427fa43 (the plan:
docs/sync.md, unchanged in sync since af63b034 but for a pointer) and
the contract with changelog (l). `CONTRACT` is not moved here. Rulings
taken in: the lead's R1W (with the answer that a confirmation restarts
only the counts its pause named), E35, MQ11, and Maintainer's option (b) for
R1 as the lead ruled it.

| Item | Commit | Test |
| --- | --- | --- |
| R1W: the mass-change count runs per device, mount and side between confirmations (a settled point, an admin act and every other event end nothing; a confirmation restarts what its pause named, read from the counts; the approved plan is not counted); the stand-in and the generator (confirms before every settle) count the same | 3d1affc | unit `r1w_sixty_deletes_in_batches_of_five_count_across_settled_points`; mutant `r1w_a_count_that_ends_at_a_settled_point` |
| R1 (b): a quiet day (at least 86,400 s of the device's elapsed time, `DeviceView::on_time`, else Hearth's clock) ends a count; `wait <seconds>`; the generator passes an hour or two days | 8273ed0 | unit `r1b_a_quiet_day_ends_the_count_and_a_second_less_does_not`, `r1b_a_skew_inside_the_gap_changes_nothing`, `r1b_a_reboot_inside_the_gap_leaves_out_the_time_the_device_was_off`; mutant `r1b_a_count_that_ignores_a_quiet_day` |
| E35: a `no_trash` listing on the device's item explains Hearth's new content of that entry (I8), at its place or one its person moved it from; the stand-in lists the device's item only | d8d38a2 | unit `e35_a_no_trash_listing_explains_hearths_new_content_of_its_item` (both ways); rulings `e35_r52_no_trash_one_listing_per_item` (the simulator's `rulings/r52-no-trash`) |
| Found with E35: a computer without a trash keeps nothing there (I1 took the stand-in's trash on such a device as a place) | d8d38a2 | unit `r52_a_computer_without_a_trash_keeps_nothing_there` |
| Note 40: companions for seeds 286, 3852, 1439, 1363, 8005, 563, 408, 1137, 2621 | 7d43cc7 | regressions `seed_*_companion_*` |
| E33's check (`check_folder_deletes`): an act's path as the volume reads it; items moved into a deleted folder go with it; a folder moved into a share that left is taken out of sync (seeds 2136, 3187, 4037, 1554, 3871, 5685, 6057, 6539, 6612, 6875, 8250, 8395, 13143, 13268, 14836 of the run on d2082c2) | 45f3ced, cdcb477, e751521 | regressions named after each seed |
| Seed 12827 (I7): an edit in a departed share's folder retired a copy made out of it (`outcome::check_versions`) | e751521 | `seed_12827_*`, `seed_49_*` |
| MQ11: an epoch changes only at `admin restore` or `admin restore-found` (new event; docs/model-needs.md) | 4ea9251 | unit `mq11_an_epoch_changes_only_at_a_restore_or_where_hearth_found_one`; rulings `mq11_a_restore_found_later_renews_the_epochs_there` (the simulator's `r29-restore-without-new-epochs`) |
| The folder cells of moves: a quarter of concurrent edits meet on a folder (move/move, move/delete) | c0fe3c9 | unit `folders_are_moved_against_moves_and_deletes`; every span below reaches 40 of 40 |
| A seed over 20 s is named with where its time went | ae17767 | (the reading below) |
| R1 (b) as now in the plan (Hearth main 6ed0732a): "A pause already asking never runs out": no quiet day ends a count while a confirmation's plan runs, and the counts a pause was judged on are those at the pause | HEAD | unit `r1b_a_pause_already_asking_never_runs_out` |

The runner must now fill `DeviceView::on_time` (or leave it `None`) and
record `admin restore-found` where Hearth renews epochs for a restore it
found (docs/model-needs.md); the pause's crossings are wanted there too.

Why the 400-seed check with the folder patch did not finish (item 3 of
the brief): a slow shrink, not a stuck run. On d2082c2 with the patch,
seed 85 runs in under a second to 2,273 steps and fails the old guard
(61 files deleted unconfirmed, the generator's confirmations of that
day); shrinking that long scenario took the rest of the time. On the
fixed head the same 400 seeds run clean in about two minutes.

The old run on d2082c2 (seeds 0 to 15999; before R1W and E35) finished:
its failures are the E33 seeds and seed 12827 above, all fixed at the
root; its worktree and volume are removed.

Checked against the plan's text of R1's quiet day (Hearth main
6ed0732a): it matches the lead's ruling; the one point added there, a
pause already asking never runs out, is in HEAD. "The setting cannot be
lowered below a day" concerns the engine's setting; the model's
`QUIET_DAY_US` is that day.

The proof on 8273ed0 (stopped after spans 0 and 2000, superseded): 4000
scenarios, every cell reached in both spans (40 of 40), the quiet-day
rule reached; four seeds failed, not yet fixed:

- 3861 (I10): two names swapped offline where the disk denies one place;
  the item waiting under its new name (`name_clash` on the device's
  end, `other_name` on Hearth's) takes Hearth's edit. The lead ruled it
  a name obstacle only: content syncs both ways through the pair, I2
  still holds. Half done, in .scratch/wip-after-8273ed0.patch (not
  committed): the checker part (`touched_device_item`: name only for
  that shape; `Listings::explains_device`: content compared through the
  pair), the regression and its companion, and the new row of
  docs/model-needs.md's table. Still failing there: the stand-in keeps
  the item's old synced row after the download (I8 "the synced tree to
  record c19"); `hold_back`/`settled_base` must record the agreed
  content for that shape too.
- 1491 (I1): `restore-under-write` and web edits on a mount without
  versions; c2 taken off the device in no place of that entry.
- 927 (I10): a `no_trash` listing on an item the person moved deep into
  a renamed folder after the web retyped it, listed untrue.
- 1343 (3.11): 51 overwrites counted on a device that was offline from
  the start, without a pause, against 49 synced files: likely the
  stand-in's per-round count against the checker's per-step count, to
  be read from the trace.

The shrunk scenarios of all four are in the span logs of that run
(.scratch/runs9/span-0.log and span-2000.log, in the worktree, not in
git), and seed 3861's in .scratch/s3861/.

Owed after those, in order: the plan's 3.4 rule 3 change (Hearth main
517c4d97: a folder found under the same file id with an unchanged birth
time is the same folder; where the system gives none, at least one
known child must still be inside): check whether the merge or the
checkers lean on the old rule, and say in docs/model-needs.md what the
runner must show (a folder's birth time); then the clean proof (seeds
0 to 15999 on one head, .scratch/runs9/spans.sh, and the digests), and
the review note in this file and docs/model.md.

Fixed tests on HEAD: lib 88, decision_table 88, mutants 50,
regressions 176, rulings 28, and the default property run; clippy
pedantic and rustfmt clean.

## 2026-11-28 (later): the four open seeds, contract (l), E33 (sync-model, branch model-fix, not merged, not yet ready for review)

Continued from bffb321. Built against Hearth main 4f31298d (R52) and,
for contract (l), af63b034. `CONTRACT` is not moved here.

| Item | Commit | Test |
| --- | --- | --- |
| 15003 (I1), checker: "moved out of a leaving share" judged by the entry's synced row inside the share | 22e04ad | regressions `seed_15003_a_file_the_web_moved_into_a_leaving_share_while_the_device_renamed_it` |
| 14958 (I10), checker: a Hearth item the device holds under another spelling is not this item's (`read_only_create` true) | 22e04ad | `seed_14958_a_new_nfd_file_beside_hearths_nfc_one_in_a_read_only_share` |
| 15703 (I10), merge: an item kept on the device alone (R9) is not moved back by R18 | 22e04ad | `seed_15703_*`; table `r9_a_renamed_and_edited_file_hearth_deleted_stays_where_the_person_put_it` |
| 15506 (3.11), merge: stage 8 knows the disk item made one with Hearth's in stage 7 (`on_disk_as`) | 22e04ad | `seed_15506_*`; table `r7_a_disk_item_made_one_with_hearths_keeps_its_name_against_another_spelling` |
| Contract (l): `Write::epochs`, `MountView::epoch`, `check_i3_epochs`, refused writes change nothing (kept too), `fault <d> restore-under-write`, generator, stand-in 412 `epoch` and resync | d2082c2 | unit `l_the_epoch_on_every_write`; mutants `i3_writes_on_a_restored_past`, `i3_resends_after_an_epoch_refusal` |
| E33 (the lead): a folder a device deletes on Hearth is one its person deleted (`check_folder_deletes`) | d2082c2 | unit `e33_a_folder_deleted_on_hearth_is_one_its_person_deleted` |

The runner must now fill `Write::epochs` and `MountView::epoch`
(docs/model-needs.md).

Fixed tests on d2082c2: lib 79, decision_table 88, mutants 48,
regressions 150, rulings 26, and the default property run; clippy
pedantic and rustfmt clean.

Not done (context ran out), in order:

1. R1W (the lead): the mass-change count runs from the last
   confirmation of that device, mount and side across settled points
   and admin acts, reset only by a confirmation (check.rs
   `check_mass_change`, the `Settled` and `Admin` arms clear `bursts`);
   the stand-in's guard (tests/common `mass_change`) and the
   generator's confirmations must count the same way; test: 60 deletes
   in batches of 5 with settles between, the 51st unpaused a finding.
2. E35 (the lead): a `no_trash` listing on an item explains Hearth's
   content not held there too (I8, `check_i8`); a test both ways.
3. The proof: seeds 0 to 15999 on one head (.scratch/runs8/spans.sh
   runs them from the worktree .scratch/proof-wt, then the digests);
   started on d2082c2, which predates 1 and 2, so it must be run again
   after them.
4. The folder cells of the generator: .scratch/generator-folder-cells.patch
   (a quarter of concurrent edits meet on a folder, second stream) is
   written but not proven: a 400-seed run with it did not finish in 35
   minutes and was stopped; find why (a slow shrink, or a stuck run)
   before taking it.
5. Note 40 companions for seeds 286, 3852, 1439, 1363, 8005, 563, 408,
   1137, 2621 (docs/model.md, "What is left").

## 2026-11-28, later: Hearth's epoch on every write; the folder rule after E33; R1's window as ruled (sim-fix)

Continues the entry below. Merged model-fix 6df8de2 (4e90335). Done,
each with its tests:

- Contract (l) in the simulated server (a167b29): hello offers
  `epoch-writes`; `X-Hearth-Epoch` read and judged as 8.1 and 8.2 say;
  a session's epochs judged at the finish and at a 202 join's commit;
  428 once sent. Seven table tests in hearth/tests.rs, a restore between
  a device's plan and its write among them. The engine's `Remote` has no
  epoch yet: every engine request is an old client's. E30's seeds wait
  for core-fix's E30 (next there; it changes `Remote`).
- The lead's rule after E33 (world, I8): a folder a device deletes on
  Hearth is one its person took away, or below one. E33's scenario fails
  by it on the unfixed engine; so does E25's archived seed (now E33).
- R1W as ruled: the world counts R1 from the last confirmation of that crossing (or a
  new engine's first start), not from a settled point, the approved plan
  excepted; `rulings/r52-mass-delete-arriving-a-few-at-a-time`.
- The adapter's `recovered` is every file in `recovered/` (MQ9): the ten
  double-fault scenarios pass.
- Review N8: `judge::tests::n8_i5_finds_a_synced_file_changed_unseen_after_the_step`
  and `n8_the_synced_content_moves_only_to_one_both_sides_had` give
  `after_obs`. N23: tools/mutants.py tells a catch by the model alone
  apart (`CAUGHT AS MEANT BY THE MODEL ONLY`); its four patches that no
  longer applied follow the R52 engine; two R52 mutants added
  (`unlink-instead-of-trash`, `keep-a-copy`). The full mutation run is
  not done yet.

Figures: named 10 of 397, quick 27 of 200 (docs/sim-findings.md, first
section), determinism 30 seeds, none differed.

Next: merge core-fix 96cf87d (SimStore: `removal_approval`,
`swap_members`; `ProblemKind::SwapInterrupted` judged from R53;
`OpKind::SwapRemote`, `OpState::Interrupted`; the disk already undoes an
unflushed mkdir), rerun and rewrite the lists; E30 when it lands; class
quick 85, 86 and the `U-` lines; tools/mutants.py in full; the notes
N6, N11 to N13, N15, N17 to N19, N22, N24, N26 to N30, N32.

## 2026-11-28: core-fix's R52 merged; the computer's trash in the simulated disk (sim-fix)

Continues sim-fix from 1a99ce0. Merged: core-fix through 07600c4 (R52,
E10, E24 to E29, E31, MQ9, findings 10 and 17). The model is still
model-fix 3945bdd here. Built against the contract at Hearth 3f54cc69
(af63b034 with changelog (l)); `CONTRACT` is not moved (review N20:
that commit is the contract text the simulated server follows).

Adapted to core-fix's public changes: `SimStore` passes `recovered`,
`mass_counted` and `mass_counted_nodes` through; `judge_step` gives the
engine's I6 the observation before the step; `PauseReason::
TempFolderUnreadable` and `ProblemKind::NoTrash` and `OtherVolume` are
handled (a `NoTrash` listing is true where the disk's switch covers the
item; `OtherVolume` is never true, the simulated root being one volume).

R52 in the simulated disk, each with its tests:

- The computer's trash, per device, outside the root:
  `move_to_system_trash` renames the examined file from its temporary
  name into it, records its real path, and is durable on return; a death
  inside the call leaves it at its temporary name or in the trash; a
  call on any other path, or naming an engine path as the original, is
  a breach (`disk::tests::a_file_moved_to_the_trash_is_there_for_good`,
  `a_death_in_the_trash_call_leaves_the_file_in_one_place`,
  `engine_may_remove_only_its_own_files`).
- The no-trash switch, for the volume (`fault "<d>" no-trash`) or below a
  place (`fault "<d>" no-trash "<path>"`, the simulator's own word)
  (`no_trash_refuses_and_moves_nothing`). `remove "<d>" <path>` presses
  `Engine::remove_without_trash` on the item listed `NoTrash` there.
- An unflushed folder removal is undone by a power cut, as a rename is
  (`a_folder_removal_is_durable_once_its_parent_is_flushed`; the disk
  already logged it so).
- No holding area: `remove_held`, `rogue_hold`, `in_held` and `expect
  held` are gone; `expect computer-trash`, `recovered`,
  `engine-folder-clean` and `hearth-kept` are the new words.
- The trace's `trash` is read from the disk; `recovered` from
  `.hearthsync/recovered/` alone.
- The world's I1: a content leaves a device only into Hearth's files,
  versions, trash or what its writes ever kept (`Hearth::kept_hashes`),
  `recovered/`, the device's other names, or the computer's trash; the
  accepted risk (a backend act on a mount with versions,
  `Hearth::take_outside_changed`) and a person's Remove until the
  settled point are the two allowances. The world's I2: never only in
  the computer's trash, never elsewhere in `.hearthsync/` but after the
  double fault in `recovered/`. Judge R52: no file in `.hearthsync/` but
  the marker, `tmp/` and `recovered/`
  (`judge::tests::a_removed_file_must_be_on_hearth_or_in_the_computers_trash`,
  `unsynced_content_never_goes_to_the_trash_and_no_copy_is_kept`;
  tests/judges.rs `an_unsynced_file_put_in_the_computers_trash_is_found`).
- The plan's R52 tests as named scenarios (`rulings/r52-*`, and the
  holding area's two `world/` scenarios rewritten and renamed).

Also: `model::tests::a_death_is_a_step_of_its_device` armed its crash
after the act, which this engine finished before its next disk call;
armed before it now.

Figures (named, quick, determinism): named 19 of 396 failing, all
listed (was 22 of 388: R52 16 gone); quick 13 of 200 (was 44: R52 27,
E10 5, E29 2, E24, E25, E27, E28 gone); determinism 30 seeds, none
differed. New: E33, E34, E35 (docs/sim-findings.md, first section).
The quick set's seven `U-` lines are classed with model-fix merged, next.

## 2026-11-28, afternoon: where core-fix stands, and the queue (core-fix)

Head after this entry: the commit that adds it. Done today, each with
named tests that fail on the commit before it: the durable Remove
(bb4e81a), R53's journalled operation (b16d86b), E33, E34, E35 and R1W
(dae62c0). On dae62c0: the whole core and store suites, clippy as CI
runs it, and 20,000 cases of the random-run properties pass (b16d86b
passed 20,000 too).

Not begun, in the lead's order:

1. E30, contract (l) at Hearth af63b034 (`epoch-writes`,
   `X-Hearth-Epoch`, 412 `epoch` as 6.8's resync, 428 once sent then
   left out). The shape I would build: an `Epochs` value (the applied
   epochs of the storages a write's plan read) as a new last argument of
   every write of the `Remote` trait (create_file, replace_content,
   make_folder, move_entry, copy, delete_file, delete_folder,
   upload_start, upload_finish), empty when hello does not offer the
   feature and the device never sent it; a durable meta flag set before
   the first write that carries it, so it is never dropped after a
   restart; `ErrorCode::Epoch` for 412 `epoch`, which `fail_op` turns into
   `resync_untrusted` of every mount whose epoch was sent (a SwapRemote's
   refusal of that code goes the same way, not into its way back); the
   test kit's Hearth gains the feature, the 412 and the 428. Core tests
   first, each a restore (`FakeRemote::new_epoch`) landing between the
   plan and the write (the seeds are crates/sim/seeds/e30-* of sim-fix).
   This changes the `Remote` trait for crates/remote and crates/sim.
2. R42 to R51.
3. Findings 18, 19, 41 and the notes; then 15 (clippy pedantic for
   crates/core and crates/store) in a commit of its own.
4. The last full proof and the ready-for-review entry.

For the simulator's author, from a scratch replay of sim-fix ff62070
with dae62c0 merged (removed afterwards): `SimStore` must delegate
`removal_approval` and `swap_members`; the judge must know
`ProblemKind::SwapInterrupted` (R53 point 6: true while Hearth holds the
item under a transient name of this device's making). Replayed with
the model: folders-the-engine-made-last-a-power-cut, the e29 seed and
r21b-web-renames-into-an-ignored-name pass; quick seed 19 passes;
r52-no-trash still fails in the model's I8 at step 84 ("expected the
device to hold Hearth's c3 (or list why not); found not held, not
listed") although `Ext/b.txt`'s node is listed `NoTrash` (its path in
the observation is the local one, which is also Hearth's here). E35's
change (the listing stays until the step is done) is right on its own,
but what the model takes as a listing of Hearth's waiting content is
not known to this author (who does not read crates/model): open, for
the lead and the model's author.

## 2026-11-28, day: E33, E34, E35 from the simulator (core-fix)

The lead's three faults (sim-fix ff62070 with core-fix 07600c4), taken
right after R53 (b16d86b; 20,000 cases of the random-run properties
pass on it, with the whole core and store suites and clippy).

- E33, a loss on Hearth: a folder the engine made was never flushed into
  its parent, so a power cut after it was recorded took it away and the
  next start deleted it on Hearth (and listed a mount's folder
  `MountRootMissing` for good). Every folder the engine makes now goes
  through `exec::mkdir_durably` (mkdir, then the parent flushed, before
  the node is recorded): `op_mkdir_local` (which also makes mount
  folders), the engine's own folders at a start, the temp folder made
  again, `recovered/`'s folders. The other disk-changing calls were
  checked for the same order: a download's temp file is flushed before
  its rename and the rename flushed before the base (as before); moves,
  removals and put-backs flush through `flush_rename` and
  `remove_temp_durably`. The test kit's disk now undoes an unflushed
  `mkdir` at a power cut (`Unflushed::Made`). Regression
  `faults::e33_a_folder_the_engine_made_survives_a_power_cut`.
- E34: a file the web renamed into an ignored name went to the computer's
  trash though Hearth's current file holds the content. A removal that
  would go to the trash first asks the hash check whether a current file
  of the mount holds the content (`a_current_file_holds`), and unlinks
  if one does. Regression `r52::e34_a_file_renamed_into_an_ignored_name_
  is_not_trashed`.
- E35: the person's Remove cleared the `no_trash` listing at once, so
  between the press and the step that removes or replaces, Hearth's new
  content was neither held nor listed. The listing now stays until that
  step is done. Regression `r52::e35_a_no_trash_listing_stays_until_the_
  removal_is_done`.

- R1W (the simulator, seed 19; taken with E33): deletes reaching the
  device a few per feed read were mirrored in full, because each settle
  ended the mass-change count. The count now runs between confirmations
  (from the last approval of that mount and side, or the first start),
  of distinct files and durable; a settle only lets the next cut pass
  count ahead again (`count_ahead_again_if_settled`); an approval takes a
  new denominator at the next crossing. Regression `r52::r1w_deletes_in_
  small_batches_pause_before_the_fifty_first` (60 of 100 in batches of 5
  with a feed read, a settle and a restart between: pauses before the
  51st). docs/decisions.md says the window has no time limit, a question
  the lead put to the owner.
- `rulings_r20_r41::r21_a_rename_on_hearth_to_an_ignored_name_takes_the_
  file_off_the_device` now asks for no copy in the computer's trash (E34).

For the owners of crates/fs and crates/sim: `Fs::sync_dir` on a folder
must make a new entry in it durable (a folder made), as it already must
for renames and removals. Nothing public changed shape.

## 2026-11-28, day: R53's circle as one journalled operation (core-fix)

Built against the plan at Hearth main (3.17 R53); `CONTRACT` not moved.

- A circle of waits on Hearth's side is one `SwapRemote` operation naming
  every member (schema 7, `swap_member`), written before the first
  request, replacing 9357c9f's single step aside whose answer became the
  base at the transient place (against R53 point 3). The planner
  (`plan_swap`) takes moves "moved on the device, unchanged on Hearth"
  and folders the circle runs through that the person made (or that are
  made again, 3.5 F); checks rights, outside storage (listed, point 1),
  the transient name (point 2) and the whole order against Hearth's
  picture (`swap_order_fits`). The executor (engine/exec/swap.rs) sends
  the moves with the condition of each member's last answer, keeps every
  answer in the member's row and writes all bases with the last one;
  goes back in reverse order after a refusal in the middle and then
  handles the first refusal as a single move's; drops the operation on a
  refused undo or a member found elsewhere (by the feed, a fetch by id or
  a refusal), keeping the first member alone as `Interrupted`, listed
  `swap_interrupted`, while it is still under the transient name; fetches
  members by id after a lost answer or a restart (`verify`); retries
  3.10's soon failures in place. R22's resync drops it with the mount's
  others and plans every member again.
- Tests (crates/core/src/tests/r53.rs): `r53_swap_two_folders` (fails on
  bb4e81a: a base held the transient name), `r53_swap_killed` (a stop
  after every request, with and without the answer lost),
  `r53_swap_locked`, `r53_rotate_three`, `r53_rotate_three_locked`,
  `r53_swap_last_refused`, `r53_swap_renamed_on_web`,
  `r53_swap_interrupted_until_its_place_is_free`; the props regressions
  of folders moved into new folders of their old names pass with the
  folders made inside the operation.
- Found on the way: a name's holder listed for a lock or a full quota
  made the item wanting the name a name clash for good; such a holder
  may still leave (the slow timer tries it again), so it is now waited
  for, which is what lets a locked circle go through once the lock is
  gone.

For the owners of crates/fs, crates/remote and crates/sim (public types):
`OpKind::SwapRemote` (stored code 13), `OpState::Interrupted` (code 9;
`OpState::Restoring` is also a swap going back), `ProblemKind::
SwapInterrupted` (code 22), `tree::{SwapStep, SwapAt, SwapMemberRow}`,
`Write::PutSwapMember`, `Store::swap_members(op)` (a wrapping store
delegates it; `DelOp` removes the members, `DelNode` is refused while a
member names the node), `PlannedOp::swap`, `Planner::with_aside_first`.
Schema 7. The simulator's generator should swap and rotate names on a
device and kill and cut between the moves (R53's simulator paragraph).

## 2026-11-28, day: the person's Remove is durable (core-fix)

The lead's rulings on the open choices of the morning's entry:

- No "has this place a trash?" check before a replace: accepted as
  built; docs/decisions.md now says so as a decision.
- The person's Remove for a `no_trash` item is durable: a row of its own
  (`removal_approval`, schema 6) with the hash of the content listed.
  `Engine::remove_without_trash` writes it with the dirty mark; the
  removal or replace of that node unlinks what it takes away only when
  it is that content, and drops the row in the same batch (or when it
  finds it stale; `DelNode` takes it with the node). The in-memory
  `remove_for_good` set is gone. Regressions
  `r52::r52_no_trash_remove_survives_a_restart` (on 07600c4 the start
  listed the item again and the file stayed) and
  `r52_no_trash_remove_does_not_cover_a_content_changed_since` (on
  07600c4 the edited file, sent up again and then deleted on the web,
  was unlinked on the strength of a choice about the old bytes). Store:
  `a_version_5_database_migrates_with_no_removal_approved`; the
  conformance suite round-trips, cascades and randomises the new writes.
- `TrashPlace` not stored: accepted until there is an activity list.

To do at the merge (kept here until the merge entry takes it over):

- The place the trash put a file (`TrashPlace`) is not kept; when the
  client's activity list exists, it wants it for a replaced file trashed
  from an engine folder on macOS and Windows (3.7).

For the owners of crates/sim (and anyone wrapping a `Store`): the
`Store` trait gains `removal_approval(node) -> Option<Hash>`; `Write`
gains `PutRemovalApproval(NodeId, Hash)` and `DelRemovalApproval(NodeId)`
(a wrapper such as `SimStore` delegates the read). Schema 6.

## 2026-11-28, morning: where core-fix stands, and the queue (core-fix)

Head after this entry: the commit that adds it. R52 is done in three
commits (41fc7f4, 120638c, and this one), each with its named tests;
20,000 cases of the random-run properties passed on 120638c (the
executor, store and start changes); the whole core and store suites and
clippy pass on this commit.

The queue, in the lead's order (2026-11-28):

1. R53's journalled operation for transient names, before the merge.
   Nothing of it is begun. What is there today: `Planner::
   wait_or_break_remote_cycle` plans one `MoveRemote` of one member to
   the transient name (`names::swap_name`), and its answer is recorded as
   the base at the transient place (9357c9f), which R53 point 3 forbids.
   The way I would build it, for whoever takes it:
   - a new `OpKind::SwapRemote` (stored code 13) on the first member's
     node, and a table of its members (schema 6: `swap_member(op, ord,
     node, from_parent, from_name, to_parent, to_name, cond, step)`), one
     `Write` for the set, read by `Store::swap_members(op)`; written in the
     batch that journals the operation, before the first request;
   - the planner finds the circle as now, checks point 1 (every member
     "moved on the device, unchanged on Hearth", every move by id inside
     the primary store, the rights; a member on external or remote
     storage: none sent, every member listed, choice (1)), and plans the
     operation instead of the single move; members are `in_flight` while
     it is journalled;
   - the executor sends the moves in order (first to the transient name,
     each other to the place the one before left, the first to its
     place), each conditioned on the member's last answer (`ifSeq` or the
     etag), records each answer in the member row and never as a base;
     only the last answer writes the bases of all members, in one batch;
   - a refusal after the first move: the answered moves undone in reverse
     order with the conditions of their own answers; a refused undo drops
     the operation, every member planned again (cell C), no refusal's etag
     used to go on (R27); then the first refusal is handled as a single
     move's; 3.10's retry-soon failures retried in place;
   - recovery: kept across a restart; its step fetches each member by id
     (`entry`) and finishes or goes back as above before anything else is
     planned for them; R22's resync drops it like any operation;
   - `swap_interrupted` (a new `ProblemKind`) while Hearth holds a member
     under a transient name of this device's making that the way back
     could not take away;
   - the plan's tests: swap-two-folders, swap-killed (a stop after every
     request), swap-locked, rotate-three, rotate-three-locked,
     swap-last-refused, swap-renamed-on-web, and the open
     `props::regression_folders_moved_into_new_folders_of_their_old_names`.
2. E30 (unblocked by the lead: contract changelog (l) at Hearth af63b034,
   hello feature `epoch-writes`, header `X-Hearth-Epoch`, 412 `epoch`,
   428 once sent then left out): after R53, before R42 to R51. Send the
   mount's applied epoch on every conditioned write when the feature is
   offered; a 412 `epoch` is 6.8's resync; never drop the header once
   sent; without the feature, as today. Core tests first, each a restore
   landing between the plan and the write (seeds e30-*, quick 166, 149).
3. R42 to R51.
4. Findings 18, 19, 41 and the notes; then 15 in a commit of its own.

Seen while doing R52, not changed:

- 3.7 says whether a place has a trash is found before a replace starts
  (step 1); with the one trash operation the lead ruled, the answer
  comes at the trash step and a refused replace is swapped back, costing
  one download (docs/decisions.md, 2026-11-28).
- The person's Remove (`remove_without_trash`) is kept in memory; after
  a restart the item is listed again and must be removed again.
- The trash place `move_to_system_trash` returns is not kept: the
  client's activity list would want it for a replaced file trashed from
  an engine folder on macOS and Windows (3.7); no activity list exists in
  the core yet.
- The R1 count-ahead plans every dirty node once more per counting
  period when a cut pass has removals or overwrites in it; not measured
  against 7.9's first-sync budget (a first sync has none to count, so it
  does not pay it).

## 2026-11-28, night: R52 (3), findings 10 and 17, an empty folder's flush, R1 before the first removal (core-fix)

- Finding 10 as ruled: a temporary folder that cannot be read at a start
  pauses the engine, `PauseReason::TempFolderUnreadable(why)`; nothing
  syncs until `resume()` reads it again and takes in what it holds (a
  missing folder is made again; a missing root pauses as the root). A
  download that finds a file under its own temporary name before it made
  one never truncates it: the orphans are taken in again first.
  Regression `faults::f10_an_unreadable_temp_folder_pauses_with_the_reason`
  (on 120638c the engine retried quietly and never paused);
  `an_unreadable_temp_folder_after_a_lost_database_never_costs_an_edit`
  now resumes through the pause.
- Finding 17 as ruled: a rename or exchange across volumes is
  `FsError::CrossVolume`, and the item is left where it is, listed
  `OtherVolume`, blocking nothing (no second temp place). Regression
  `faults::f17_a_target_on_another_volume_is_listed_and_left_untouched`
  (the test kit's `FakeFs::other_volume`; before, an I/O error retried for
  ever, never listed).
- Ruling 3: after `remove_empty_dir` the parent is flushed before the
  node is forgotten; the test kit's power cut undoes an unflushed folder
  removal. Regression `faults::e28_an_empty_folder_removed_survives_a_
  power_cut` (without the flush the cut brings `d` back and it is made
  again on Hearth).
- R1 before the first removal (R52): the first pass of a counting period
  that is cut at the operations budget with removals or overwrites in it
  plans the rest of the dirty nodes for the count alone, before it
  journals anything (`plan_pass`, `mass_counted_ahead`; after a pause the
  next pass counts the same plan again so the token matches). Regressions
  `r52::r52_mass_delete_from_web_pauses_before_the_first_removal` and
  `r52_mass_delete_larger_than_a_pass_pauses_before_the_first_removal`
  (budget 10: on 120638c fifty files left the device before the
  question).
- Section 12 answer 8's four points, each with its tests: no old copies
  (`r52_replace_synced_keeps_no_copy_on_the_device`, `r52_a_delete_on_
  the_web_keeps_no_copy_on_the_device`); unsynced work never lost
  (`r52_an_edit_that_lands_during_a_delete_goes_back_and_up`, `..._during
  _a_replace_is_kept_as_a_conflict_copy`); outside storages to the
  computer's trash, or listed with Remove where it has none
  (`r52_outside_delete_and_replace_go_to_the_computers_trash`, the two
  `r52_no_trash_...` tests); the mass-change pause as the one stop (the
  two R1 tests above).

For the owners of crates/fs and crates/sim: `PauseReason::
TempFolderUnreadable(String)`; `Fs::sync_dir` must make a folder's
removal durable; `FsError::CrossVolume` for EXDEV.

## 2026-11-28, night: R52 (2), the holding area retired; `.hearthsync/recovered/` (core-fix)

- Devices keep no copies of their own: the holding area is gone with
  everything that served it: `HeldRow`, `HeldReason`, `PurgeBasis`,
  `HeldId`, `Store::held`, `Write::PutHeld`/`DelHeld`, `Fs::remove_held`,
  `purge_held` and its hourly hash checks (R45 moot; finding 13 gone with
  it), the voiding of recorded proofs at a resync (R22's last part, R48's
  last point), `Config::held_days`, `MetaKey::NextHeld` and `LastPurge`.
  Findings 4 (the `RemoteFile` basis) and 12 (version 1's flag-based
  bases) are moot: no basis is recorded any more.
- `.hearthsync/recovered/` is the one place of the engine's that keeps a
  content: the orphans a crash and a lost database leave in the
  temporary places (R17, R24 (e); MQ9's file with bytes goes there),
  recorded in a `recovered` table (`RecoveredRow`, `Store::recovered`,
  `Write::PutRecovered`/`DelRecovered`, `observe::RecoveredView`,
  `Observation::recovered`), listed `recovered`, never removed by the
  engine. At each start (`take_stock_of_recovered`): an old
  `.hearthsync/held/` is moved into it with the original places its rows
  recorded, each listed once, the emptied folders removed; a row whose
  file the person took away goes with its listing; a file with no row
  (a lost database) is recorded and listed.
- Schema 5: `recovered` made from `held`'s rows (original place kept),
  `held` dropped, the id counter's key renamed, the trimming time
  dropped. The migration test opens a version 1 database with a `held`
  row and its meta keys (finding 12's request); the version 3 test builds
  a true version 3 database.
- AGENTS.md's I1 is now the model author's wording with one sentence
  added from the plan (a file waiting under the temporary names for its
  check is still on the device, R17); I2 as in the previous commit.
- Tests: `r52::r52_held_migrated` (held-migrated) and
  `r52_recovered_follows_what_the_person_does_with_it`; the older R17 and
  R24 double-fault tests now find the file in `recovered/`; finding 9's
  test (`a_removal_planned_before_the_entry_came_back_is_planned_again`,
  T10c's scene) asks that the old content is in the computer's trash.

For the owners of crates/fs, crates/remote and crates/sim: `Fs::
remove_held` is gone; `layout::held_root` is now `layout::old_held_dir`
(read once at a start) beside `layout::recovered_dir`; the observation's
`held: Vec<HeldView>` is `recovered: Vec<RecoveredView>`; `ids::HeldId`
is `ids::RecoveredId`; `Config::held_days` is gone.

## 2026-11-28, night: R52 (1), what sync takes away is examined, and trashed where Hearth keeps nothing (core-fix)

Built against the plan at Hearth 4f31298d (R52, 3.7) and the lead's
rulings on the trash operation; `CONTRACT` not moved.

- A removal from the disk takes the path of a replace without the new
  file: renamed to `.hearthsync/tmp/<op id>` (`Swapping` written first),
  examined there in the same step (`Swapped`, now in R24's window for
  `DeleteLocal` too), and only the synced content is taken away. An edit
  that landed after the look, or a Hearth side no longer the one planned
  on (finding 9's scene, read again after the rename), puts the file back
  at its name (or beside it as a conflict copy when the name was taken)
  and plans the node again. Nothing goes to the holding area any more
  from a delete or a replace; it now keeps only what a crash left (next
  commit retires it for `recovered/`).
- Removed where Hearth keeps it (a replace on a mount with versions or by
  an identical content; a delete whose entry left by a `trashed` marker,
  or whose entry's current file holds the content), otherwise moved to
  the computer's trash: `Fs::move_to_system_trash`, journalled as
  `OpState::Trashing`. A refusal (`FsError::NoTrash`, or one a retry would
  meet) undoes the step (`OpState::Restoring`: the delete's file renamed
  back, a replace swapped back and its download dropped) and lists the
  item `ProblemKind::NoTrash`; `Engine::remove_without_trash(node)` is the
  person's Remove. A trash fault that passes is retried with backoff.
- Finding 7 with it: a single fault in the window keeps the unexamined
  file under its journalled temporary name and tries again; nothing goes
  to the holding area on a single fault (`clear_window_temp`).
- Tests: crates/core/src/tests/r52.rs (13: replace-synced, a web delete,
  an edit landing during a delete and during a replace, outside-delete
  and outside-replace, behind-the-back-remove, no-trash for a delete and
  a replace with Remove, Remove on an unlisted item, a trash fault once,
  and a stop with a power cut at every disk call of a delete, a delete to
  the trash and a replace to the trash). The R37 and R21 tests now ask
  for the computer's trash where they asked for a held copy; the tests of
  the holding area's emptying (R12's low space, its days, R22's voided
  proofs) are withdrawn with it (R45 moot, R12 withdrawn by R52). The
  new tests use the new interface and so do not build on a53457b; what
  they assert is what a53457b does not do (it kept a copy in `held/`, it
  moved a delete's late edit into `held/` away from its name, it had no
  trash).

For the owners of crates/fs, crates/remote and crates/sim (public types):
`Fs::move_to_system_trash(temp, original) -> FsResult<TrashPlace>` (its
doc comment is the contract; docs/core-design.md has the row),
`fs::TrashPlace`, `FsError::NoTrash(String)` and `FsError::CrossVolume`,
`OpState::Trashing` and `OpState::Restoring` (stored codes 7 and 8),
`ProblemKind::NoTrash` and `ProblemKind::OtherVolume` (codes 20, 21),
`guarantees::WorldHashes::computer_trash`, `Engine::remove_without_trash`.
The simulator's disk needs the trash with a no-trash switch (R52's
"simulator" paragraph).

## 2026-11-28, later: where core-fix stands, and the queue (core-fix)

Head after this entry: the commit that adds it (E10). Done since d2a74a2:
E29 with MQ9 (the commit before), E10 (this one), each with its named
tests, failing on the old engine (the E29 tests with the temp folder's
flush taken out; the E10 tests and MQ9's on the old planner and start).
All eight seeds (e29-*, mq9-*, e10-* of sim-fix) replay `ok` in a
scratch worktree of sim-fix 1a99ce0 with this branch's core and store
(removed afterwards); it needs the same two changes in the sim as
before (run.rs passes `before_obs` to `i6_no_deletion_from_missing_root`;
`SimStore` delegates `mass_counted` and `mass_counted_nodes`). 20,000
cases of the random-run properties pass with the whole core and store
suites; clippy clean.

The queue, in the lead's order (nothing of it begun):

1. R52 at 4f31298d, as in 14d1f06's brief (below) and the lead's brief of
   2026-11-28: no device-side copies (the holding area retired, old
   `held/` folders moved to `recovered/` and listed once); a delete
   renamed to the operation's temporary name and examined like a replace
   (I2); the computer's own trash only where Hearth keeps nothing (a
   replace on a mount without versions, a delete on a mount without
   trash, every `deleted` marker), as ONE operation on the core's `Fs`
   trait with an exact doc comment, used by planner and executor, faked
   in the test kit (no Linux implementation here: crates/fs is the
   client author's); `no_trash` with the Remove control; `recovered/`
   after a crash and a lost database; R1's guard before the first
   removal; section 12 answer 8's four points; findings 4, 7, 9's basis
   with T10c, 12, 13, 17 and 10 (an unreadable temp folder pauses the
   engine with a listed reason); AGENTS.md's I1 and I2 from the model
   author's wording (scratch-core-fix/r52-i1-i2-from-lead.txt) and the
   module headers in the same commit. MQ9's kept orphan then goes to
   `recovered/`.
2. R53's journalled operation for transient names (replacing 9357c9f's
   single-step base recording), with the way back after a refusal in the
   middle and the external-storage exception. Before the merge.
3. R42 to R51 (R42's pairing by the volume's rules is now built on both
   sides, E10).
4. Findings 18, 19, 41 and the notes; then 15 in a commit of its own.

E30 stays parked for contract changelog (l).

Seen while doing E29, not changed: the test kit's disk does not model a
power cut undoing `remove_empty_dir`, and the engine does not flush the
parent after removing an empty folder (`op_remove_local_folder`). A cut
could bring the empty folder back after its node was forgotten, to be
found as a new folder and made again on Hearth (the E28 family). To be
ruled with R52, which reworks removals.

## 2026-11-28: E10, five seeds, three causes (core-fix)

Seeds of sim-fix 658f62e (crates/sim/seeds/e10-*.txt), each reproduced
in the core's test kit first.

- Seeds 185, 70 and 15: a folder the person turns into a file while
  Hearth holds a child the device has not seen. The new file waited for
  the old folder to leave Hearth's name, because a folder gone from the
  disk was taken to leave by its delete whatever it held; but its child
  on Hearth survives (3.5, F), so the folder is made again on the device
  and waited, there, for the file to leave the device's name: both ended
  `Stuck`. Now a node gone from the disk leaves Hearth's name only when
  its delete will be sent: the mount allows deletes, and for a folder
  nothing below it on Hearth survives (`remote_children_survive`, also
  used by `remote_child_survives`). Otherwise Hearth keeps the name and
  the person's file steps aside as an ordinary conflict copy
  (`ConflictAsideLocal`), uploaded as a new file; Hearth's folder and its
  child come down. Seed 15's case pair inside the folder lists one of the
  pair as a name clash, as before, and nothing else.
- Seed 171: after a restore (resync without the base, R22) the web
  renamed `d3` to `D3` on an NTFS device. The device's local-only `d3`
  found no entry of exactly its name on Hearth and was made there as a
  second folder; Hearth's `D3` was then a name clash on the device, and
  the file in it `Stuck`. R42's last point was built only on the disk's
  side (`check_local_target` pairs by the volume's key): `check_remote_
  target` now pairs a local-only item with a Hearth-only entry of the
  same name under the volume's rules when no entry has exactly its name,
  as the other side does, so the order of planning does not matter.
- Seed 8: a folder whose 255-character name Hearth refuses (`too_long`)
  is listed `NameRefused`, rightly; the folder inside it waited for its
  parent to be made on Hearth and was listed `Stuck`. The lost database
  and the share's missing delete right are not part of the cause. A node
  that waits, directly or through other waiting nodes, for a listed item
  is inside that listing (docs/model-needs.md, `inside_listed`) and is
  not listed `Stuck` (`plan_pass::inside_listed`); it stays parked and is
  woken when the listed item changes. The core's I8 and I10 judges
  (`guarantees::i8_converged`) skip a node below a listed folder on
  either side for the same reason; the replay found them reporting it.
- One older test's expectation changed with the ruling, not loosened:
  `e20_a_folder_made_a_file_inside_a_folder_the_web_deleted_stops_
  nothing` expected the person's new file `n1/n2` at that name in every
  timing. Where the engine plans before the web's delete of `n1` arrives,
  Hearth's `n2` is still kept for a file this device ignores (R21 part 3),
  so by the same rule Hearth keeps the name and the new file becomes a
  conflict copy beside it, and stays so once `n1` is made again for it.
  If that copy reached Hearth before the web's delete of `n1`, the delete
  takes it to Hearth's trash with the folder, as any synced file in it.
  The test now asks: the content never lost (on the device, on Hearth or
  in its trash) and never twice, at `n1/n2` when the delete is read
  first, nothing `Stuck`.
- Regressions in faults.rs: `e10_a_folder_made_a_file_over_a_child_on_
  hearth_keeps_both` (the child read before the change is planned, and
  the folder's delete sent first and refused for the unseen child),
  `e10_a_folder_made_a_file_holding_a_case_pair_stops_nothing` (APFS),
  `e10_a_case_only_folder_rename_after_a_restore_brings_its_file`
  (NTFS), `e10_a_long_folder_name_after_a_lost_database_is_uploaded`
  (NTFS; nothing `Stuck`). Each fails on d2a74a2 (listings `Stuck`, or
  `D3` a name clash).

## 2026-11-28: E29 and MQ9, no temp file outlives its operation unflushed (core-fix)

- E29's cause (quick seeds 13 and 147): a download given up before its
  swap (planned again, waiting for a change, its mount resynced, dropped
  at a start) unlinked its temp file and left the journal in the same
  step, with the removal not yet durable. A file system commits a removal
  with the folder it leaves; a cut of the disk alone (the process and its
  database live on) brought the temp file back with no operation naming
  it, and the next start listed it `recovered`, which is true only after
  a lost database. Now an operation leaves the journal only after the
  removal is durable: `exec::remove_temp_durably` removes the file and
  flushes the temp folder, at every site (`fail_op`'s waiting and
  replanning branches, `drop_held_of_mount`, `start_recover`,
  `clear_window_temp`). When the removal or the flush fails, the download
  stays as `Aborting`, which for a download means "only its temp file to
  clear" (`step_clear_temp`, tried again after the backoff; kept across a
  restart); its listing follows the clearing, as an upload's follows
  R26's abort (`leave_after_giving_up`, shared by both). `Fs::
  remove_temp` and docs/core-design.md say so.
- The test kit's disk has the unlink side of `power_cut`: an engine's
  removal of a file (`remove_temp`, `remove_held`) stays undoable until
  its folder is flushed.
- MQ9 (quick seed 23): after a lost database an empty temp file no
  operation names holds no saved bytes; it is removed, durably, and not
  listed. One with bytes is kept and listed `recovered` as before (in the
  holding area until R52 gives it `.hearthsync/recovered/`).
- Regressions in faults.rs: `e29_a_cut_of_the_disk_after_a_temp_files_
  removal_leaves_no_orphan` (a download made stale mid-transfer, a cut
  of the disk after it left the journal, a restart: no orphan, nothing
  listed; with the flush taken out it fails, the cut undoing the
  removal), `e29_a_download_whose_temp_removal_is_not_durable_stays_
  until_it_is` (the flush refused once: the download waits as
  `Aborting` and leaves after the next try), `mq9_after_a_lost_database_
  an_empty_temp_is_removed_and_a_full_one_listed` (the database lost
  with a download begun: with no range written nothing is listed and the
  temp folder is empty; with one range the file is kept and listed).

For the owners of crates/fs and crates/sim: `Fs::sync_dir` must make a
removal durable as well as a rename (the engine relies on it after every
`remove_temp`). A download may now sit in the journal as `Aborting`.

## 2026-11-28: where core-fix stands, and the queue (core-fix)

Head after this entry: the commit that adds it (E27). Done since 14d1f06,
each with its named tests, the seed replayed `ok` in a scratch worktree
of sim-fix 1c57f27 with this branch's core and store, and 20,000 cases of
the random-run properties: E25 (e9b3b01), E31 (b422df0), E24 with E28
(44859f5), E27 (this commit). E32 needs nothing in the engine: replayed,
the copy of c9 comes from Lap, which holds c9 on disk when the resync
compares (contract 6.8); the lead ruled it a model finding.

Replays: a scratch worktree of sim-fix 1c57f27 (detached) with crates/
core and crates/store copied from this branch was used, and removed with
its build volume. It needs two changes in the sim that are the sim
author's to make: run.rs's `judge_step` passes `before_obs` to
`i6_no_deletion_from_missing_root` (E25), and `SimStore` delegates
`mass_counted` and `mass_counted_nodes` to its `MemStore` (E31).

The queue, in the lead's order:

1. E29 (quick 13 and 147: an operation left the journal before its temp
   file's removal was durable; a cut of the disk alone brings the temp
   back and it is listed `recovered`). Rule: an operation leaves the
   journal only after everything it did on disk is durable, the removal
   of its temp file included (`remove_temp` then `sync_dir` of the temp
   folder before the `DelOp` commit; the sites are `fail_op`'s
   `WaitForChange` and `Retry` branches, `drop_held_of_mount`,
   `start_recover`, `clear_window_temp`). The test kit's disk needs the
   unlink side of `power_cut` (a removal undone until its folder is
   flushed). Named test: a cut of the disk alone between the removal and
   the commit leaves no orphan.
2. MQ9 (quick 23): after a lost database an empty orphan of the temp
   place is removed and not listed; a non-empty one goes to
   `.hearthsync/recovered/` (with R52) and is listed.
3. E10, five seeds on sim-fix 658f62e (crates/sim/seeds/e10-*.txt), each
   with a named test. Three share a cause: a folder the person turns into
   a file while Hearth holds a child the device has not seen. Ruling
   (folder table, 3.5): the change on Hearth below it wins for what is
   under it; Hearth's folder and child stay and come down; the person's
   new file becomes an ordinary conflict copy beside the folder; nothing
   ends `Stuck`, nothing is read again and again (the 412 seed reads
   n2.pdf eight times). The other two need their causes found: a case-
   only rename of d3 to D3 after a restore on NTFS, and long folder names
   after a lost database on NTFS in a share without the right to delete.
4. R52 at 4f31298d, as in the brief below (14d1f06's entry). For I1 and
   I2 in AGENTS.md, the lead sent the model author's wording as the
   starting point, kept on disk at ../hearth-sync-wt/
   scratch-core-fix/r52-i1-i2-from-lead.txt; change it only where the
   plan requires, and tell the lead what changed.
5. R53's journalled operation for transient names (before the merge),
   R42 to R51, findings 18, 19, 41 and the notes, then 15 in a commit of
   its own.

E30 stays parked: the lead is writing contract changelog (l), every
conditioned write carrying the mount's epoch behind a hello feature;
the engine sends it when offered and takes its refusal as 6.8's resync,
and behaves as today without it. Wait for the SHA.

## 2026-11-28: E27, a file moved out of a share before it leaves is uploaded where it sits (core-fix)

- E27's cause (quick seed 187): offline, the person edited `Team/f6.txt`
  and moved it into their own files as `d1/f9.txt`; the share then left.
  The share's leaving dropped what was held of it from Hearth, the
  node's base among it, so the node was only on the device. But it was
  still a node of the share, and the planner shuts out every node of a
  mount that left (R6) before the rule that gives an item only on the
  device the mount of the folder it is in. The file was never uploaded
  and not listed.
- Now a node of a mount that left, only on the device and not under
  that mount's folder on disk, takes the mount of the folder it sits in
  (unless that one has left too) before the shut-out; a folder's local
  children are planned again with it, and follow it the same way. The
  file is the person's content in the mount it now sits in, and is
  uploaded there as new (4.3: a move across mounts is a copy and a
  delete). What is inside the share's own folder stays shut out (R6);
  the first form of this fix moved that too, and `rulings_r20_r41::e6_a_
  share_that_leaves_and_returns_is_synced_again` caught it.
- Regression: `faults::e27_a_file_moved_out_of_a_share_before_it_
  leaves_is_uploaded_where_it_sits` (the edit's replace planned while
  offline, then the move, the share leaving, back online). Fails on
  44859f5 (`d1/f9.txt` not on Hearth, only the share's folder listed).
- The seed replays `ok`; 20,000 cases of the random-run properties pass;
  the core tests pass; clippy clean.

## 2026-11-27, late night: E24 and E28, every rename durable before it is recorded (core-fix)

- E24's cause (quick seed 93) is E28's (quick seed 165). The
  simulator's root-vanish comes with a power cut of that disk. The engine
  took a synced file away by a rename into the holding area and flushed
  only the folder it left. A file system commits a rename with the
  folder it enters (ext4's directory journal; the simulator's disk:
  `commits_with` of a rename is its arrival folder). So the cut put the
  file back at its name after the store had forgotten the node. The next
  scan found a new file there and sent it up: in E24 as a conflict copy
  beside the folder Hearth had made of its name, in E28 as a new file
  that the other person had deleted.
- Now every rename is flushed in the folder it entered and the folder it
  left (`exec::flush_rename`) before it is recorded done: a download's
  swap or rename into place, the old content's move aside, a local move
  and its two steps, a delete into the holding area, a conflict copy set
  aside, and an orphan taken into the holding area. A failed flush fails
  the step, and its next try flushes again. The one exception is
  `hold_recovered`, where both outcomes keep the file. `Fs::
  rename_noreplace` says the same.
- The copy's date (3.15): a conflict copy made on Hearth was named after
  Hearth's mtime, so an entry Hearth dated zero or 1970 gave
  "1970-01-01". Such a time is now replaced by the clock's now
  (`hearth_mtime_ns`, also for a downloaded file's mtime, which before
  took only an exact zero as no time).
- The test kit's disk models the one part of power loss this depends on:
  an engine's rename stays undoable until its arrival folder is flushed,
  and `FakeFs::power_cut` undoes it.
- Regressions in faults.rs: `e24_a_synced_file_hearth_retyped_is_never_
  sent_up_after_a_power_cut` (with only the folder left flushed it fails
  with "sent up as a copy: d2/f7 (conflict Laptop, 2026-11-25
  14.03.22).txt"), `e24_a_copy_of_an_entry_hearth_dated_1970_is_named_
  by_the_clock`, and `e28_removals_and_moves_survive_a_power_cut_after_
  they_are_recorded` (a folder of three deleted on Hearth, and a move
  that follows Hearth's; with only the folder left flushed it fails,
  the folder's files sent up again).
- The E24 and E28 seeds replay `ok` (scratch worktree of sim-fix 1c57f27
  with this change). 20,000 cases of the four random-run properties
  pass; 244 core tests; clippy clean. E28 is done with this; E29 and MQ9
  are next in item 5.
- E32 (quick seed 43), replayed: Lap downloaded c9 (Desk's replace,
  whose answer was lost) before the restore, and holds it when the
  resync compares, so its conflict copy is what contract 6.8 asks for.
  Desk's copy holds its c10. The lead ruled it a model finding; nothing
  is changed in the engine for it.

For the owner of crates/fs: an `Fs` implementation must make `sync_dir`
a real flush where the system has one; the engine now relies on it after
every rename, in both folders.

## 2026-11-27, late night: E31, the mass-change guard counts each item once (core-fix)

- E31's seeds (quick 101 and 85, "51 of 1") pass on 14d1f06 already.
  Replayed on sim-fix 66beee5 (core 2c4572a) they fail, and with dd7f380
  merged onto it they still fail: 0faaa95 (E23, no refused request sent
  again unchanged) ended them, by ending the loop that planned the same
  read again and again. The guard's own fault stayed: an item planned
  again (an operation dropped at a restart, a refusal, a resync) was
  counted once per pass that planned it (its doc said so: "can only make
  the guard ask sooner").
- Now each item is counted once from the last settle or approval: the
  items counted are kept with the count (`Write::PutMassCounted`, the
  store's new table `mass_counted`, schema 4; `Store::mass_counted`,
  `Store::mass_counted_nodes`), and `DelMassCount` removes them with the
  count. A folder's delete on Hearth counts the files below it, each
  once. An approval sets the number to zero and keeps the items, so what
  was approved is not asked about again before the next settle. The
  denominator, taken when the count first passes the absolute
  threshold, is the mount's synced files then plus the counted items no
  longer among them (`mass_denominator`), raised later only by an item
  that became a file since: the count never exceeds the mount's files.
  docs/core-design.md says so.
- Regression: `faults::e31_one_file_planned_again_and_again_is_counted_
  once` (the person's delete of a mount's one file, the engine stopped
  before it is sent sixty times: the count stays 1 and the delete goes
  through with no question). With the check of counted items taken out
  it fails at the second start ("count: 2, examples: a.txt, a.txt").
  Store: `a_version_3_database_migrates_with_its_mass_count_kept` and the
  conformance suite (counted items, once each, removed with their count,
  in the random batches against the reference).
- Both seeds replay `ok` with this change (scratch worktree of sim-fix
  1c57f27, removed afterwards). 20,000 cases of the four random-run
  properties pass; 241 core tests; clippy clean.

For the owners of crates/sim and crates/store's users: the `Store` trait
gains `mass_counted` and `mass_counted_nodes` (the sim's `SimStore`
delegates them to its `MemStore`), and `Write` gains `PutMassCounted`.
The SQLite store is schema 4; a schema 3 database keeps its counts
without items.

## 2026-11-27, late night: E25, I6 judged over a step as ruled (core-fix)

- E25 (quick seed 27): the person made the synced folder `d3` a file;
  the folder's delete waited in the journal when the root vanished, and
  the engine's next step, finding nothing due, was idle and not paused.
  The core's checker took any removal in the journal of an engine not
  paused for a deletion in flight. The engine did nothing wrong; the
  checker said more than the ruling. `guarantees::i6_no_deletion_from_
  missing_root(before, after, root_present)` now judges one step from
  the observations either side of it: no removal journalled while the
  root is missing (nothing planned from a scan that met it); none
  stepped (same state and count of tries, and none gone from the journal
  while its mount's epoch and cursor stayed); a removal journalled before
  the root went may wait, paused or not. Its doc comment says so.
- Regressions: `faults::e25_a_delete_journalled_before_the_root_
  vanished_may_wait` (the folder's delete refused 503, then the root
  goes; the next step is idle with the delete waiting, the state the old
  checker judged a violation; the retry's step pauses, nothing sent; the
  root back, the retype reaches Hearth) and `faults::e25_the_checker_
  finds_a_removal_planned_or_done_while_the_root_is_missing`.
- The seed replays `ok` (a scratch worktree of sim-fix 1c57f27 with
  this change, removed afterwards).

For the owner of crates/sim: `i6_no_deletion_from_missing_root` takes
the observation before the step as a new first argument; run.rs's
`judge_step` passes `before_obs` (the scratch replay did exactly that).
docs/observation.md's table says so.

## 2026-11-27, late night: MQ5 in the simulator, the U- seeds classed, three faults of its own (sim-fix)

Continues sim-fix from 2a6c3ae. Merged: model-fix 3945bdd (MQ5, MQ6,
MQ7) and core-fix through 14d1f06 (F4, E21, E22, E23 with E26). Built
against the contract at Hearth main through (k); `CONTRACT` is not
moved (review N20).

Done, each with its test:

- MQ5 (2fb5549): the disk records whether a person or the engine put an
  item at its name (`SimDisk::persons_at_engine_name`); the model's tree
  shows a person's own file at an engine name unless a journal operation
  names it; a world judge finds the engine removing such a file (I1) or
  changing or moving it anywhere but `recovered/` (I10)
  (`disk::tests::a_persons_item_at_an_engine_name_is_told_from_the_engines`,
  judges: `a_persons_own_file_at_an_engine_name_is_never_removed`).
- F4 taken in: no full-disk pause; a `NoSpace` listing is true while the
  item's bytes do not fit.
- The simulator's own: a root that comes back is told to the engine as
  `WatcherOverflow` (quick 165); a person's act ends R25's quiet watch
  after a network change (quick 115,
  `regressions/sim-person-acts-after-a-network-change`); a finish whose
  own join went on at it writes nothing (`rulings/r26-refused-finish-is-
  aborted` on core-fix 14d1f06); a mass-change count above the mount's
  files is `pause[World]` (E31's judge hole); archive names without
  spaces; N14 (`run n` is up to n), N21 (time zones refused out of
  range, a failed read of conflict copies is a finding).
- Conflict markers that earlier merges had committed in
  docs/decisions.md and README.md removed (nothing lost: checked against
  core-fix's copy).
- Classed, shrunk, archived and sent to the lead: E25 (27), E26 (73,
  fixed by E23), E27 (187), E28 (165; ruled: the engine flushes the
  arrival folder), E29 (13, 147; was MQ8), E30 (166, 149; waits for the
  contract's epoch on writes, changelog (l)), E31 (101, 85; passes on
  14d1f06), E32 (43), MQ9 (23; ruled: an empty orphan is removed, a
  non-empty one kept and listed). Marked fixed: E21, E22, E23, E26, E31.

Figures (named, quick, determinism on core-fix 14d1f06): named 22 of
388 (was 24 of 387 at 2a6c3ae: R52 16, MR16 4, R21 1, MQ3 1); quick 44
of 200 (was 49): R52 27, E10 5, R51 2, E29 2, E30 2, E24, E25, E27,
E28, E32 and R42 1 each, no `U-` left; determinism 30 seeds, none
differed.

Next: (l) in the simulated server when the lead sends its commit (a
restore between the device's plan and its write; E30's seeds must
pass); E10's seeds shrunk on the latest core-fix; R52 in the simulated
disk once core-fix puts the trash on `Fs` (not there at 14d1f06); the
review's notes N6, N8 and N11 to N32 not yet done (done: N14, N21,
N16 (r29 already stated its premise; the holding area's now does));
tools/mutants.py run once in full.

## 2026-11-27, late night: where core-fix stands, and the queue (core-fix)

Head after this entry: the commit that adds it. Done on this branch
since 3082fbc, each with its named tests, the seed replayed `ok` and
20,000 cases of the random-run properties: F4 (01fb35d), E21 (265931a),
E22 (2c4572a), the folder that waits for an unhashed child (dd7f380),
E23 with E26 and quick seeds 20 and 177 (0faaa95). Note: dd7f380 alone
does not build its tests (its props.rs already asserts `w.remote.
repeated`, which 0faaa95 adds); history is not rewritten.

Replays: a scratch worktree of sim-fix c80e074 with this branch merged
was used (core-fix-sim, removed). The sim on sim-fix needs, for F4,
`PauseReason::DiskFull` taken out of run.rs (two places) and
`ProblemKind::NoSpace` added to judge.rs's two matches (the sim
author's to make); seeds are copied into the scratch tree's seeds
folder, since the container sees only that checkout.

The queue, in the lead's order (none begun but as said):

1. E30 (a real loss; first). Quick 166 and 149: after a restore the
   device replaces Hearth's content with its own. Cause, read but not
   fixed: the replace goes out before the engine has read the feed that
   would answer 410 `epoch` (166: planned while offline from the old
   picture, sent on reconnecting; 149: the edit is planned and sent
   while the engine's open wait has not yet reported the restore). The
   contract has no epoch condition on writes (8.1), so the engine must
   read the feed first. Tried and reverted (17 tests fail on exact
   request orders, unreviewed): a flag `local_news` set when a scan or
   hash changes the local picture, which makes `ready_to_plan` mark
   every followed mount `caught_up = false` (one `changes` request per
   batch of local changes); after any retryable failure the same; and
   `op_work` holds back writes to Hearth not yet begun while their
   mount is not caught up. The patch is kept on disk at
   ../hearth-sync-wt/scratch-core-fix/e30.py. Whether
   that cost (a feed request before each plan after local news) is
   acceptable is the lead's to rule; the failing tests then need their
   expected request orders reviewed one by one, not loosened blindly.
2. E25 (quick 27, with E21): `guarantees::i6_no_deletion_from_missing_
   root` to say exactly the ruling: nothing sent while the root is
   missing, nothing planned from a scan that met it; a delete waiting
   in a paused engine's journal allowed. Needs the observation before
   and after a step (a new argument: list it for crates/sim). Named test
   with the seed.
3. E31 (quick 101, 85): the mass-change count counts one file once per
   pass; count distinct items since the last settle or approval, never
   above the mount's files (finding 3's `MassCountRow`).
4. E24 and E32 (quick 93, 43; one family with E30): a conflict copy
   holds only content the device still has unsynced; a replaced or
   synced content is never sent up as a copy. Check E24 again first:
   it was found before E21's pause, which may change it. Also check the
   copy's date comes from the clock (3.15), not an mtime dated zero.
5. E27 (quick 187): a file moved out of a share into home, the share
   gone or its replace answered 404, is uploaded as new where it sits
   (4.3), never left unsent and unlisted.
6. E28 and E29 (quick 165; 13, 147, 23): every rename across folders
   flushes the folder it enters as well as the one it left (say so on
   `Fs::rename_noreplace`), and an operation leaves the journal only
   after its temp file's removal is durable (the temp folder flushed).
   Named test: a cut of the disk alone between the temp file's removal
   and the journal's commit leaves no orphan. MQ9: after a lost
   database an empty orphan temp is removed and not listed (with R52's
   `recovered/`).
7. R52 at 4f31298d, R53's journalled operation (before the merge), R42
   to R51, findings 18, 19, 41 and the notes, then 15, as in the brief
   below.

## 2026-11-27, night: a folder Hearth deleted waits for the child it cannot judge yet (core-fix)

- Found by the 20,000-case run after E23, older than it (fails on
  3082fbc): the person edits `b/f.txt` while Hearth deletes `b`, then
  deletes the file before the engine hashed it. The folder was decided
  "not ready" while its child's content was unknown, which nothing
  wakes; the file went unhashed, and the empty folder stayed on the
  device with its base and no entry on Hearth (I8). The folder now waits
  on the first child whose content is unknown (`Decision::Wait`), whose
  hash or going wakes it. Regression: `props::regression_an_edit_in_a_
  folder_hearth_deleted_then_deleted_here`.

## 2026-11-27, night: E23 and E26, no refused request is sent again unchanged (core-fix)

- E23's cause (quick seed 177; the same fault as seed 20 and E26, seed
  73): a request Hearth refused for the state it assumed (412, 404, 409
  and their kin) was replanned at once from an unchanged picture. After
  an admin restore the 412's entry looked older than the one held and
  changed nothing, and an engine that is always working never goes idle,
  so it never waited or read the feed: the same read went out a thousand
  times (a move with the old etag, E26, likewise). Now such a refusal
  (`Fail::refusal`, `refuses_the_assumed_state`):
  - makes the node's mount be read to the end of its feed before the
    next plan (`feed_round_before_planning`: `caught_up` false in the
    same batch; for an upload with a session, once R26's abort is
    answered);
  - is kept per node (`Engine::refused`), and an operation about to send
    the same request (`same_request`) reads the entry by id first
    (`read_before_repeating`, contract 6.5). A changed picture: planned
    again from it. An unchanged one: sent once more; refused again, the
    answer cannot be true (rule 9) and the mount is resynced. For a
    create with no entry, the feed round is the news; refused again, it
    is listed.
  The hold ends when a request of the node goes through or the node
  goes. Every request kind with a condition goes through it.
- A property-level guard: the test kit's Hearth is watched
  (`testkit::Watched`, `World::remote` now `Watched<FakeRemote>`, which
  dereferences to the fake): a conditioned request sent again with the
  same target and condition after such a refusal, with no read of
  Hearth's state answered in between, is recorded in `repeated`, and
  every random-run property asserts there is none.
- Regression: `faults::e23_a_refused_request_is_never_sent_again_
  unchanged` (a download's read, a replace, a delete and a move, each
  refused 412 without an entry three times). Fails on the old engine
  (the read sent again three times in a row).

For the owners of crates/sim and crates/store's tests: `testkit::World::
remote` is a `Watched<FakeRemote>`; `Watched::new(FakeRemote::new())`
where a test replaces it.

## 2026-11-27, night: E22, a file the engine may not read is listed and read again (core-fix)

- E22's cause (quick seed 125): with the system refusing the engine
  reading `f5.txt`, each refused hash counted as a file still being
  written; the planner took the picture with no hash as `NotReady`,
  cleared the node's listing with its dirty mark, and nothing queued
  another read, so the edit was never sent once the refusal ended. Now
  a hash refused `PermissionDenied` lists the file at once (`Refused`,
  "the system refused access to this item: ..."), keeps it in
  `Engine::refused_reads`, and reads it again on the slow timer and on
  any read of its folder, until it is read or gone (`read_refused`). A
  `NotReady` decision no longer clears the node's listing, and a file
  of the device with no hash and no listing has its read queued by the
  pass that meets it: a picture without a hash never settles clean.
- The test kit's disk gains `denied` (paths refused `PermissionDenied`
  for listings, looks and reads).
- Regression: `faults::e22_an_edit_under_a_refused_path_is_read_again`
  (listed at once; read again by the slow timer, and by a hint for its
  folder). Fails on the old engine ("listed at once: []"). The seed
  replays `ok` in the scratch worktree. 20,000 cases of the random-run
  properties pass (also after E21 and F4).

## 2026-11-27, night: E21, no read loses its work when the root goes (core-fix)

- E21's cause (quick seed 103, reproduced in the core test kit first):
  a folder read found the new file and queued its hash; the root then
  went, and `hash_file` took each `RootUnavailable` as a file that keeps
  changing, gave up after `hash_attempts` without a pause, and nothing
  read the file again once the root was back (the engine had never
  paused, so no `resume` and no full scan followed). Now a read or a
  hash that meets a missing root pauses with `RootUnavailable` (I6) and
  stays queued, not counted as a try (`root_away_keeping`,
  `root_away_hashing`); the start after `resume` scans everything, so
  nothing depends on a watcher event. A folder the disk refuses to list
  for another reason is listed and kept in `Engine::unread`, read again
  on the slow timer or a hint, and its listing goes when a read
  succeeds. The scanner's header says so.
- The test kit's disk gains `fail_call` (the next call of one name
  fails once).
- Regressions in faults.rs: `e21_a_file_made_just_before_the_root_
  vanished_is_sent` (fails on the old code: no pause), `e21_a_folder_
  whose_read_failed_is_read_again_on_the_slow_timer` (fails with the
  slow timer's re-read taken out). The seed replays `ok` (a scratch
  worktree of sim-fix with this branch: ../
  hearth-sync-wt/core-fix-sim, nothing pushed from it; the sim there
  needs two small changes for F4's removed `PauseReason::DiskFull` and
  the new `ProblemKind::NoSpace`, which are the sim author's to make).

## 2026-11-27 (evening): model-fix and core-fix merged, the adapter rebuilt, races in the kill stage's order (sim-fix)

Continues sim-fix from 6119ea6. Merged: model-fix through a7fee7d (entry
ids, `ServerView::kept`, `recovered/` and the computer's trash, `Step::held`,
`EngineAction::Died`, MG1, MR27) and core-fix through aa99037 (389cfcf).
Built against the same contract text; `CONTRACT` is not moved.

- The adapter fills the model's new trace (3d551ac): entry ids in every
  tree and request (`Logged::entry`; a synced row's id is the one its
  node last showed), the server's per-entry record of what its writes
  kept (`HearthState::kept`, `hearth::tests::what_hearths_writes_kept_is_recorded_per_entry`),
  `recovered/` (and the engine's holding-area entries it lists
  `recovered`, until core-fix moves them), an empty computer's trash
  (the engine has no trash operation yet), `Died` after a dying step and
  before a database lost with it, `Step::held` from
  `Recorder::step_begins`. The backend's acts are the model's own words
  (`admin backend-delete`, renamed from `backend-remove`).
- The model's new words read and run (79e6faf): `admin backend-edit`,
  `fault no-trash`, `remove` (recorded; the engine has neither trash nor
  Remove yet).
- Each request shows Hearth as it left it and its device as the step
  found it (6ec5571): 199 named scenarios failed the model's I3 because
  every record of a step showed the whole step's world. Joins Hearth
  carries out are logged in the request that made them go on.
- `race ... then-scan` (f622839), the lead's correction to N35: change,
  watcher's word, the engine's scan, then the raced step. Counted only
  when seen in that order. Every race family scenario in both orders; in
  the generator at random. tools/mutants.py's REQUIRED takes a pattern:
  `base-at-current-place` must be caught by a `-then-scan` family
  scenario too. And `Settled` is recorded before the quiet steps (quick
  148 and 153 were the simulator's, not MR25).

Results (ci/cargo.sh, volume hearth-sync-target-sim-fix): clippy pedantic
with `--features model` clean (with the model's crate, since ddbf01c);
`test --release --features model` lib 83, judges 11, determinism 2 pass;
named 387 scenarios, 25 failing, all listed (was 307 and 45; MI3's nine
gone; R52 16, MR16 5, R21 2, MQ3 1, E13 1); quick set 200 seeds, 52 failing, all listed and classed by first finding (was 104; MI3 0 of 82; R52 25, E10 6, R51 2, R42 1, E20 1, E23 1, and 16 `U-` in nine kinds);
determinism 30 seeds, 0 differed. The classes are in docs/sim-findings.md
(the first section).

Sent to the lead: model-fix's clippy faults (fixed in ddbf01c); MR27
(answered in 9721433 and a7fee7d); the quick set's classes and its `U-`
seeds.

Next: shrink seed 20 and decide it by replay; recheck E10's seeds (now
new scenario numbers) on core-fix; class the `U-` seeds; R52 in the disk
and server when core-fix has the trash operation (then the R52 lines
must go); N6, N8, the notes N11 to N32; the archive's `# outcome:` lines
on the new model.

## 2026-11-27 (later): N35 proved, the quick set's unclassed seeds classed (sim-fix)

Continues the entry below on the same branch, with origin/core-fix
merged through 67ef797 (the kill stage's F1 and F2); the model is still
model-3's (c48af85) here; model-fix (6415778) is merged next. Built
against the same contract text; `CONTRACT` is not moved.

- N35, the kill stage's class: `base-at-current-place` is met by none of
  the 80 family scenarios (run). It needs the finish's answer to come
  after the scan has seen the rename: `races/rename-before-finish-answer-
  lost` (a race before the finish, the finish's answer lost). A world
  rule sees it now: a person's move on a device is not undone at the
  next settled point (`run.rs` `undone_moves`, as I8; excused when
  somebody else may have moved the item, a move was refused 403, or the
  move went into or out of a mount lacking a right, R18), shown called
  by the runner (`tests/judges.rs`, `a_persons_move_put_back_is_found`).
  tools/mutants.py requires that scenario among the mutant's catches
  (`REQUIRED`, verdict `MISSED ITS SCENARIO`). On 9b41be7 the unmutated
  engine failed the same scenario (F1: its own upload taken for a new
  file), fixed by core-fix 14f384a and 8e53e76.
- The 20 `U-` seeds shrunk, replayed and classed (docs/sim-findings.md,
  the quick set): engine faults E20 (a dirty mark on a node the engine
  no longer has: 27, 158, 173), E13's download side (67; 50 is E13's
  upload side), E21 (a file made just before the root vanished never
  sent: 103), E22 (a denied read never retried, never listed: 125), E23
  (a read refused 412 after a restore sent for ever: 177), each archived
  in crates/sim/seeds/ and sent to the lead; E10's kind (Stuck with no
  cause: 3, 8, 31, 43, 57), to be rerun when core-fix pushes 389cfcf;
  MI3 alone on this engine (41, 65, 179, 183). The simulator's own:
  seed 41's I9 (a copy beside a name a person gave is a new conflict),
  65 and 179's R25 (a death and news end it; the owner's ruling), 20
  (the generator confirms the pauses a restore makes). 119 and 147 are
  the model generator's (MG1, sent); 148 is the model's R25 (MR25).
- `hearth-sim run`/`replay` take every generated name, and run an
  archived seed (`# status:`) with the generated settings, as the
  archive test does.

Results (through ci/cargo.sh, volume hearth-sync-target-sim-fix):
clippy pedantic with `--features model` clean; `test --release -p
hearth-sync-sim --features model`: lib 77, archive 1 (12 seeds, 8 open),
corpus 1, determinism 2, judges 11, all pass; `named --model`: 307
scenarios, 45 failing, all listed, 0 differences; quick set 200 seeds,
104 failing, all listed and classed but seed 20 (`U-pause-World`, open);
determinism 30 seeds, 0 differed. tools/mutants.py was not run whole
(the machine is shared); `base-at-current-place` was run against the
families and the new scenario only.

Next: merge model-fix (6415778: `Step::held` for MI3, the acts as the
expected outcome, `EngineAction::Died`, entry ids, no holding area) and
adapt crates/sim/src/model.rs (a trial merge gives 9 compile errors;
the substance is the entry ids, `ServerView::kept` per entry, which the
simulated server does not record yet, `recovered` and the computer's
trash, `held` per request, `Died` at a death), then rerun and rewrite
the lists; rerun E10's seeds when core-fix pushes 389cfcf; shrink seed
20; R52 in the disk and server once core-fix has the trash operation;
N6, N8, the notes.

## 2026-11-27: the simulator's review answered, and races (sim-fix)

Branch sim-fix from sim-3 (5279f38), with core-fix merged through
9b41be7 and the model of model-3 (c48af85; model-fix had no commit of its
own yet). Built against the contract's working text with changelog (f),
(g) and the plan at 4f31298d (R52 as the owner decided); `CONTRACT` is
not moved. Not merged; answers docs/reviews/2026-11-27-sim.md (branch
review-sim) and waits for a second review.

Done, by finding of the review:

- N35, races: `fault "<d>" race edit|rename|move|delete|remake <n>`
  puts a person's change between the planning pass that made an
  operation and the step that carries it out (the watcher's word comes
  after the step). In the generator at random, in `scenarios/races/`
  (one per removal and transfer path) and in two generated families,
  one scenario per step of an upload and of a download
  (`races/upload-<kind>-<n>`, `races/download-<kind>-<n>`). The mutant
  `local-delete-unchecked` (the last look before a local removal taken
  out) is caught by the world's I2 in three race scenarios; tools/
  mutants.py has it, and `base-at-current-place`, the kill stage's fault
  that core-fix fixed.
- N2: a name clash is judged by the items' ids, not their paths
  (`regressions/sim-name-clash-file-against-folder`, seed 101 cut down).
- N3: a listing excuses its own item and, below it, only what its kind
  names; `ReadOnly`, `Quota` and `MountGone` are tested against the item
  (unit tests per kind in judge.rs).
- N4, N31, N36: the run's pageMax is 2, 3, 5, 8 or 16 by seed; table
  tests for the page edge between equal numbers and the join's whole
  hash; `expect hearth-ids-unique`, `hearth-id-reused`, `epochs-renewed`
  in R22's and R29's scenarios.
- N5: the quiet steps are ordinary steps. N7: the world's I7 names its
  loop or hang in the outcome, and the shrinker keeps it. N9: `expect
  paused`. N10: `admin restore-unseen`, in the generator and
  `rulings/r22-restore-unseen`. N25: an act a named scenario cannot carry
  out is `scenario[Run]`; the twelve scenarios fixed. N34: the root
  scenarios make the engine read the root while it is gone (watcher
  overflow) and state the pause; the generator does the same. N37: each
  judge shown called by the runner (tests/judges.rs: I10, I9, I5 added).
- Found and fixed in the simulator on the way: the model's temporary
  places held a download's empty temp file as saved content (every run
  failed I1 by the model on this engine); R27's second rule looked at the
  disk of the step only, not "a content both sides had" at some moment
  (the race at an upload's finish); a folder kept for ignored items was
  judged by the device's items only (R21 (d): Hearth's `Thumbs.db`).

Not done: R52 in the simulated disk and server (core-fix has no trash
interface yet to follow); N6, N8 (partly), N11 to N32 notes.

Results (through ci/cargo.sh, volume hearth-sync-target-sim-fix):
`test --release -p hearth-sync-sim --features model` lib 75, archive 1
(E8 now fixed), judges 10, determinism 2, all pass (before the last
judge edits; the corpus test with the new lists not yet run); clippy
pedantic clean; `named --model`: 305 scenarios, 45 failing, all listed,
0 differences; quick set 200 seeds, 103 failing, written to the list;
determinism 30 seeds, 0 differed. The classes are in
docs/sim-findings.md; 22 quick seeds are not yet classed (`U-`), and the
engine's candidates among them are not shrunk or archived yet.

Next: shrink and replay the `U-` seeds, archive the engine ones and send
them; R52 once core-fix has the trash interface; the base-at-current-
place mutant against the race families; MI3 with the model's author.

## 2026-11-27, night: F4, a full disk holds back items, not the engine (core-fix)

Continues core-fix from 3082fbc. Same contract text; `CONTRACT` is not
moved. Not merged; waits for its review. The lead set the order anew:
F4 first, then E21, E22, E23, E24 (below), R52, R53's journalled
operation, R42 to R51, findings 18, 19, 41 and the notes, then 15.

- F4's cause, confirmed in the stage's c.trace: `FsError::NoSpace` and
  the download's free-space check were `StopReason::DiskFull`, a pause;
  a paused engine sends nothing, so the feed's deletes never arrived,
  and `resume` replanned the same downloads into the same pause. Now a
  full disk is I10's "wait for a change" of the one item
  (`ProblemKind::NoSpace`, new, stored code 19, reason "waiting for
  space: ..."): a download begins only when the free space covers its
  size, the reserve and what the downloads under way have still to write
  (`no_room_for`, `bytes_promised_to_downloads`); a write refused
  `NoSpace` mid-transfer lists it too and drops its temp file. The feed,
  the wait, uploads, moves and removals go on. Free space is measured
  again every `Config::space_check_s` (new, 60 s) while anything waits
  (`check_space`); the items that fit, in the order listed, are planned
  again. A change or removal of the entry plans it again as before.
  docs/decisions.md says why this departs from the plan's 3.10 wording.
- The test kit's disk has a `capacity` (it was a fixed `free`): its free
  space is the capacity less the files reachable from the root, and an
  engine's write past it fails `NoSpace`.
- Regressions in faults.rs: `f4_a_full_disk_then_the_waiting_files_
  deleted_on_hearth_settles` and `f4_a_full_disk_then_room_made_on_the_
  device_resumes_the_downloads` (six files, room for three: three
  downloaded, three listed, the wait still sent; then Hearth deletes the
  folder and the device settles without it, or room is made and the
  rest arrive with no event or resume). With the old stop put back both
  fail ("a full disk paused"). Until R52, a copy removed on the device
  goes to the holding area on the same volume, so the removal frees no
  room yet; with R52's unlink after a `trashed` marker it does, and the
  first test then checks the free space too.

For the owners of crates/fs, crates/remote, crates/sim and the client:
`PauseReason::DiskFull` and `StopReason::DiskFull` are gone (the
client's "the disk is too full ... tried again every minute" pause has
no cause any more; show the `NoSpace` listings instead). `ProblemKind::
NoSpace` and `Config::space_check_s` are new. `FsError::NoSpace` from
any call now lists the item; it must still be returned for a full disk,
never folded into `Io`.

Queued from the lead, after E23: E24 (simulator, not yet shrunk; replay
from sim-fix with `HS_TARGET=hearth-sync-target-sim-fix-mut ci/cargo.sh
run -q --release -p hearth-sync-sim --features model --locked -- seeds
--model --from-model 93`): Lap synced d1/f8.txt (c11); the web deletes
it and makes a new d1/f8.txt (c14); Lap's root vanishes and returns;
later a crash, a stall, edits c18 (web) and c19 (Lap). Lap uploads a
conflict copy dated 1970 holding c11, the deleted content. Rules: a
conflict copy keeps only a local change (local hash differs from the
base); find where the root's absence or the crash loses the base; a
lost base is recovered by hash, never taken for a new change. Also
check the copy's date comes from the clock (3.15), not an mtime Hearth
dated zero.

## 2026-11-27, night: E13, one hash mismatch is not final (core-fix)

Next, in the lead's order (none begun): E21, E22, E23 (the brief's items
0d to 0f below, unchanged), then F4 (below), then R52, R53's journalled
operation (before the merge), R42 to R51, findings 18, 19, 41 and the
notes, then 15. For the simulator's replays: a scratch worktree of
sim-fix with this branch merged was used and removed; replay with
`ci/cargo.sh run -p hearth-sync-sim --features model --release --
replay <file> --model` from sim-fix once it has merged this branch.

F4, from the lead (strict disk-full stage, core-fix 3e1ecb2 with the
client; evidence in the kill-trace-run worktree, run sync-e2e-2840374:
c.trace, c-home/state.db, acts.log, c-root-listing.txt): a device on a
small volume downloads 6 of 11 files of 64 MiB, then stops with "the
disk is too full for the next download; it is tried again every minute"
(`StopReason::DiskFull`, a pause). The files are then deleted on
another device; for 30 minutes the trace shows no request at all (no
feed, no wait), only a local check of the 4 stale planned downloads, and
`resume` changed nothing. Rules (I10): a full disk holds back only the
downloads that do not fit, never the engine; the feed, the wait,
uploads, moves and removals go on; a held-back download is planned
again when its entry changes or goes and when free space is measured
again; removals the feed asks for go ahead (under R52, the checked
delete) and free the room; it shows as a listed state ("waiting for
space"), not a pause. Named tests: a full disk, then the waiting files
are deleted on Hearth: the device removes its copies and settles; a full
disk, then room is made on the device: the downloads resume with no act
of the person.

- The cause of E13: the one retry after a mismatch was allowed only
  while the operation's count of tries was 0, and any earlier failure
  (a refused read, a refused create) had raised it, so one altered
  transfer listed the item for good; and `HashMismatch` was not among
  what the slow timer tries again. Now a mismatch on either side plans
  the node again, and its next transfer (a download read from the start,
  an upload in a new session after R26's abort) waits for the transfer
  backoff (`Engine::hash_mismatch`, `exec::Mismatch`). Listed only after
  `MISMATCHES_BEFORE_LISTING` = 3 in a row of the same content; a change
  of the content on either side starts the count again; the slow timer
  retries a listed one (`ProblemKind::retried_by_slow_timer`).
- The note confirmed and fixed: a download at `Swapping` whose remote
  picture had gone was sent back to the planner before its state check,
  which could leave the replaced file under its temporary name past the
  check R24 requires. The window states (`Swapping`, `Swapped`) now run
  first, whatever Hearth's picture is (`download_in_window`).
- The test kit's Hearth gains `corrupt_writes` (bodies altered on the
  way in, as `corrupt_reads` does for reads).
- Regressions in faults.rs: `e13_a_download_altered_twice_after_an_
  earlier_failure_is_read_again`, `e13_an_upload_altered_twice_after_an_
  earlier_failure_is_sent_again` (one request and a session),
  `e13_a_transfer_altered_every_time_is_listed_and_tried_again` (three
  reads, then listed; the slow timer brings it; an upload sent again
  after a change). Without the fix the upload test and the repeated
  one fail; the download test passes on the old code too (the earlier
  refusal in it does not raise the count of tries as the simulator's
  did), and is kept as the guard. The seed (sim-fix crates/sim/seeds/
  e13-download-altered-once-never-read-again.txt) replays `ok` with this
  change (scratch worktree of sim-fix with this branch's core).

## 2026-11-27, night: E20, a dirty mark for a node the store dropped (core-fix)

- E20 still reproduced on 3e1ecb2 (all three seeds, replayed from
  sim-fix; b82a563 had not fixed it). The cause: a name clash's listed
  node is remembered in memory (`blocked_on`) with the node that holds
  the name, to be planned again when that one changes. When the listed
  node went from the store (with a folder deleted on Hearth, or turned
  into a folder there), the memory still named it, and the holder's next
  change wrote `MarkDirty` for it in the same batch: the store refused,
  and the engine stopped. Now every committed batch that removes nodes
  is followed by `Engine::forget_node`, which drops each from every set
  the engine keeps in memory (docs/core-design.md, "What the engine keeps
  in memory"). With the fix the three seeds replay `ok` (a scratch
  worktree of sim-fix with this branch merged; nothing pushed there).
- Regressions in faults.rs, each failing without the fix with `dirty
  mark on missing nN`: `e20_a_case_twin_listed_then_deleted_on_hearth_
  with_its_folder_stops_nothing` (seed 27), `e20_a_folder_made_a_file_
  inside_a_folder_the_web_deleted_stops_nothing` (seed 158),
  `e20_a_listed_twin_turned_into_a_folder_on_hearth_stops_nothing`
  (seed 173, as the HFS+ device sees it).

## 2026-11-27, night: missing, not yet confirmed (core-fix)

Continues core-fix from 3e1ecb2. Same contract text; `CONTRACT` is not
moved. Not merged; waits for its review.

- The lead's item 0 (after F2): an item a read of one folder does not
  find is held as missing, not yet confirmed, and is not deleted on
  Hearth, nor anything below it, until a quiet period
  (`Config::missing_confirm_s`, new, 10 s) has passed with every hinted
  folder read and the (volume, file id) index showing no other node
  that rule 3 would pair it with, or a full scan begun after it went
  missing has read every folder. Found anywhere before that, it is a
  move. The planner is no longer held back while something is missing:
  it leaves the item, what is below it, what would go into it and what
  would take its name waiting (`Planner::unconfirmed`); the executor
  does not step operations on them (but the R24 window and R26's
  abort); the stuck check does not fire while something is missing. The
  condition is in docs/core-design.md ("Missing, not yet confirmed"),
  the choice in docs/decisions.md, the cost in docs/performance.md. The
  scanner's header no longer promises more than `hint_folder` does: a
  hint reads the folder it names; a folder below it that is not told is
  read at the next full scan.
- Named test: `faults::f2_with_a_hint_for_the_root_alone_deletes_nothing_
  before_the_folder_entered_is_told` (each F2 move told first for the
  folder left alone, the last one for the root alone, thirty steps, then
  the folder entered). With it: `faults::an_item_missing_with_no_other_
  news_is_deleted_only_after_the_quiet_period` (and `wake_at` is the
  quiet period's end), `faults::a_full_scan_after_an_item_went_missing_
  finds_it_as_a_move`, `faults::a_missing_folder_found_again_unchanged_
  wakes_what_waited_for_it`. With the quiet period set to 0 (the old
  behaviour) the named test, the full-scan test and the wake test fail
  (run and seen failing).
- Found by the 20,000-case run of this change:
  `props::regression_a_new_file_deleted_while_hearth_made_one_of_its_
  name` (both sides make `a/g.txt`, the person deletes theirs three
  steps in): Hearth's file was decided `NotReady` waiting for the
  missing local file's hash and was never woken. A node from Hearth's
  side whose name on disk is held by a missing item now waits for it.
- Tests that step a fixed number of times until a removal is planned
  now let the clock reach the engine's timer (`tests::step_or_wake`).

For the owners of crates/fs, crates/remote and crates/sim: `Config`
gains `missing_confirm_s` (10 in `Config::recommended`). A deletion on
the device now reaches Hearth only after that quiet period (or a full
scan), and `Idle { wake_at }` names its end: a host or the simulator
that does not move its clock to `wake_at` will not see the delete.
`plan::Planner::new` takes one more argument (the unconfirmed set);
`view::local_ancestor_in` is new.

## 2026-11-27, evening: the circle on Hearth's side, F3, and a lost dirty mark (core-fix)

Continues core-fix from aa99037. Same contract text; `CONTRACT` is not
moved. Not merged; waits for its review.

- The OPEN test of aa99037 (`props::regression_folders_moved_into_new_
  folders_of_their_old_names`) passes. A circle of waits on Hearth's side
  (a new folder waits for an old one to leave its name there, the old
  one waits, through folders not yet made there, for the new one) is
  found by `Planner::wait_or_break_remote_cycle` and broken as R53 does:
  the lowest member holding a name another wants, on Hearth where the
  base has it and with its move to be sent, moves on Hearth by id, with
  its condition, to R53's transient name (`names::swap_name`, `<name>
  (swap <device>, <time planned>)`, checked against the folder's names,
  Hearth's and the device's rules, the ignore rules and the engine's
  names; journalled as the operation's target). The base records the
  transient place (docs/decisions.md says why, against R53 point 3,
  until R53's journalled operation is built). The planner takes the
  plan's local time as a new argument of `Planner::new` (crates/store's
  budget test updated). Regression: `faults::folders_moved_into_new_
  folders_of_their_old_names_step_aside_on_hearth` (the later moves after
  0 to 7 steps; fails with the breaker off). With it, a swap of two
  names on the device is carried through on Hearth (three moves) instead
  of listed: `rulings_r20_r41::regression_a_hint_in_one_of_two_folders_
  that_swapped_names_is_not_lost` now asserts R53's outcome (Q8 marked
  answered). The 20,000-case run then found the same circle with a
  member that Hearth deleted and that is made again there because it
  holds something that stays (3.5, F): the walk now counts such a node
  as following the disk (`local_child_survives`, whose answers are kept
  for the pass so a big folder is walked once). Regression:
  `props::regression_folders_moved_into_new_folders_while_hearth_
  remakes_one`.
- Found by the 20,000-case run of the circle fix, older than it (fails
  with both fixes here off): `props::regression_a_folder_moved_into_a_
  share_after_both_sides_moved_into_it` (`b` ended `Stuck`). A pass that
  ended in a store-only `Record` committed the record first and the
  pass's earlier decisions after it, so a `ClearDirty` of a node decided
  clean earlier undid the record's `MarkDirty` of it (here the split of
  `b` into the share re-parented `a`, which was never planned again, and
  the old `b` waited for it for ever). The decisions now go first.
- F3 from the lead's kill stage (deleted folders came back empty): a
  `MkdirLocal` planned from Hearth's picture ran after the feed brought
  the folder's removal; the folder had no base and was uploaded as new.
  `MkdirLocal`, `Download` (before its swap) and `MoveLocal` (before it
  begins) check that Hearth's picture still holds the entry, of the kind
  brought, at the target (`Engine::hearth_still_holds_it_there`), and
  replan otherwise. Regressions: `faults::a_folder_removed_on_hearth_
  between_its_plan_and_its_mkdir_is_not_made` (fails without the check),
  `faults::a_file_removed_on_hearth_during_its_download_is_never_shown`
  (removal before the first step and between reads; it passes without
  the new check too, because a download already replans when the entry
  is gone: kept as the guard the lead asked for). A folder the engine
  made from Hearth's picture keeps its base, so when Hearth's entry goes
  it is removed by the ordinary row, not uploaded; under R52 that delete
  becomes the checked delete.

For the owners of crates/fs, crates/remote and crates/sim: no trait,
answer or observation changed. `plan::Planner::new` takes one more
argument (the pass's local time); `names::swap_name` is new.

Next, in the order the lead set: missing-not-confirmed, E20, E13, E21,
E22, E23, then R52 (the trash operation on the core's `Fs` trait, its
use and the test kit's fake only; no crates/fs/src/linux/trash.rs, which
goes on the client's branch), R42 to R51 and R53's journalled
operation, findings 18, 19, 41 and the notes, then 15. Finding 16 was
done earlier (9b41be7).

## 2026-11-27, later: the open fault, then R52 (core-fix, continued)

Continues core-fix from 8fabad3. Same contract text; `CONTRACT` is not
moved. Not merged; waits for its review.

- The open fault of 8fabad3 (`props::regression_a_folder_made_again_
  before_its_delete_is_sent`) is found and fixed. The cause was in the
  scanner, not in the folder's delete: the first read of the root marked
  the deleted `b` missing; the read after the person made `b` again
  matched the new folder to the old node by its name (the scan's rule 2)
  but left the node in `missing`, so the settle removed the pictures of
  `b` and of the file read inside it, and the planner then sent the
  folder's delete for a node with no local picture. Only a move (rule 3)
  took a node out of `missing`. Now every node a read matches, by any
  rule, is no longer missing (`scan_folder`; the module header says so).
  Regressions: the property's shrunk case, and
  `faults::a_folder_deleted_and_made_again_before_the_settle_is_kept`,
  which drives the same scene without counting steps.
- Finding 16: the test kit's Hearth no longer counts a content as held
  for ever. `kept` is gone; Hearth's versions are kept per entry, go to
  the trash with it, come back with its restore and leave with it when it
  is removed for good or the trash is emptied (`empty_trash`, new), so
  `all_hashes` and `keeps` are what Hearth holds at that moment. Every
  core test still passes on it (204). Regression:
  `faults::the_test_kits_hearth_holds_only_what_is_there_now`.
- The lead's kill stage, F1 (a file the person deleted came back): a
  new file's create reached Hearth and the device stopped before the
  answer; the person then removed the file. After the restart the upload
  was dropped because the file was gone, and the entry Hearth had made
  was taken for somebody else's new file and downloaded. Now a write
  that may have been sent is settled before anything else, whatever the
  file became since (contract 8.5): the operation waits for a feed round
  begun after its first ask, finds its own echo (the kind made, the name
  and folder sent, the hash sent) and pairs it with its node; the
  person's delete, rename or edit is then planned against that base.
  While it is unsettled, the planner leaves such an echo alone: it
  waits for the creating node (`possible_own_echoes`), so it is not
  downloaded meanwhile and is planned as soon as the creation settles. The same
  gap is closed for every write whose answer a stop can lose: a session
  whose finish was sent asks the session's status before it is given up
  (finished: the device's own file; still joining: aborted, R26); a folder's creation and a move on Hearth are now kept across
  a restart as possibly sent (`start_recover`), the folder settled like
  a file, the move confirmed when Hearth's picture or its 412 shows the
  entry at the place sent, so a rename made since is sent and not undone
  by row C. An answer whose entry the feed already brought as an echo
  node joins that node (`remote_answer_writes`) instead of leaving two
  nodes and a `Stuck` listing. A base made for a file no longer on disk
  records `FileId::NOT_ON_DISK` (nothing reads a base's identity).
  Regressions in faults.rs: `a_file_deleted_after_its_create_answer_was_
  lost_stays_deleted`, `..._renamed_..._is_moved_on_hearth`,
  `..._edited_..._is_uploaded_to_its_entry`, `a_folder_deleted_after_its_
  mkdir_answer_was_lost_stays_deleted`, `a_folder_renamed_after_its_mkdir_
  answer_was_lost_is_moved_on_hearth`, `a_rename_after_a_moves_answer_
  was_lost_is_kept`.
- The lead's kill stage, F2 (nested folder moves ended `Stuck`, folders
  made again): a deep folder `f` taken out to the top, then an ancestor
  `d` of its old place put inside it, then the old top folder `a` put
  inside it too. Planned before `f`'s move reached Hearth, the moves of
  `d` and `a` would put each into itself on Hearth, and the planner took
  every such cycle for row C (a move against a move, Hearth's place
  wins) and undid the person's moves on the device. A cycle on Hearth is
  row C only when a folder on the way up moved on Hearth since the base;
  otherwise a folder on the way that the person moved elsewhere holds
  the target inside the moving one for now, and the move waits for that
  folder's move (`remote_cycle`, `RemoteCycle::WaitsFor`). The device's
  tree has no cycle, so such a folder always exists and its move goes
  first. Regressions: `faults::nested_folder_moves_out_and_back_in_are_
  sent_in_an_order_that_exists` (fails on 14f384a: the moves were undone)
  and `nested_folder_moves_with_steps_between_them_are_sent` (steps of
  the engine between the moves: 1, 2, 3, 5, 8, 13). The `Stuck` rows and
  the folders made again by `mkdir` on the device in the lead's trace
  were not reproduced apart from this; whether they were this fault's
  consequence under continued churn is for the lead's rerun to show.

- Found by the 20,000-case run on 8e53e76 (and present before this
  work: the shrunk case fails on 9b41be7 too):
  `props::regression_folders_moved_into_each_other_and_a_write_during_
  the_sync`. The person deletes `b` and moves `a` into `c` while Hearth
  moves `c` into `a`; row C gives Hearth's place, so `a` is to come back
  to its name, which the person has meanwhile given to a new folder `a`.
  The new folder waited for the old one to leave Hearth's name (its
  local place differs from the base), but that move is undone, not
  sent, so both waited and ended `Stuck`. A holder leaves Hearth's name
  only if its local move will be sent (`local_move_is_sent`: not refused
  by the rights, not a cycle against a move made on Hearth); otherwise
  the new item steps aside as a conflict copy (3.5, "server keeps the
  name"), and the old folder comes back.

- OPEN, found by the 20,000-case run on 389cfcf (older: it fails on
  9b41be7 too), kept as the failing test
  `props::regression_folders_moved_into_new_folders_of_their_old_names`.
  The person moves `b` into `a`, then (three steps into the sync) makes a
  new `b`, moves `a` into it and makes a new `a`. The scan follows 3.4:
  the new `a` keeps the old node by its name (rule 2), so the old `a`,
  now at `b/moved`, is found as a new folder. The planner then meets a
  circle of waits that crosses Hearth's side, which
  `wait_or_break_cycle` (local side only) does not see: the old `b`
  (node of Hearth's `b`, now at `b/moved/moved` on the device) waits for
  its new parent `b/moved` to be made on Hearth; that waits for its
  parent, the new `b`; the new `b` waits for the old one to leave
  Hearth's name `b`. Every node ends `Stuck`. Nothing is lost (no
  removal is planned), but it never converges. The way out is a
  transient name on Hearth for the old `b` (R53's means, item 4 below):
  the fix belongs with R53. The three other random-run properties and
  the replayed feed passed at 20,000 cases on 389cfcf; 213 core tests;
  clippy clean.

For the owners of crates/fs, crates/remote and crates/sim: one public
addition, `ids::FileId::NOT_ON_DISK` (what a base records as the local
identity of a file no longer on disk when the device's own write is
settled); no trait, answer or observation changed.

Seen while writing F2's test, not changed: a hint for the root alone
(`FolderChanged` of the root, not recursive) after the person moved a
folder `a` into an existing, unchanged folder `top` reads the root, finds
`a` missing and settles it as deleted, because nothing reads `top`; the
folder's delete then goes to Hearth (into its trash) and the moved copy
is only found at the next full scan. A real watcher names the folder
entered as well (the test now does), but the module's promise ("whatever
changed at or below the path it names is read") is wider than what
`hint_folder` does for a non-recursive read. To be ruled or fixed.

Next, in order (the brief's items 3 to 5; nothing of them is begun):

0. Asked by the lead after F2 (before R52): a missing item is "missing,
   not yet confirmed". The client's watcher hints both folders of a move,
   but through a debounce, one news item per folder, so the destination's
   hint may come after the source folder is read. No delete is sent for
   such an item, or for anything below it, until a scan after a quiet
   period finds its file id nowhere (the store's (volume, file id) index
   and the folders hinted since), or a full scan has run since it went
   missing. If the id turns up elsewhere, it is a move. The condition
   chosen is stated in docs/core-design.md, and its cost at a million
   entries is measured if it needs a lookup. Named test: the F2 case
   with a hint for the root alone (seen above).
0b. E20 from the simulator (sim-fix on 67ef797): the engine stops with
   `Store(Constraint("dirty mark on missing nN"))`, a MarkDirty for a node
   the same batch removed. Shrunk paths: sim-fix crates/sim/seeds/e20-*.txt
   (seed 158: a folder turned into a file, its upload's finish, inside a
   folder the web deleted; seed 27: an APFS case clash with the web
   deleting the folder one of them went into; seed 173: a FAT final-sigma
   clash with a file turned into a folder). Rule: a dirty mark never
   outlives its node within one batch. Three named core regressions.
0c. E13 from the simulator: a single hash mismatch is a transfer fault,
   not a verdict. A download altered once is listed `HashMismatch` and
   never read again; an upload with one chunk altered is answered 422,
   its session aborted, and never sent again (quick seed 50; seed 67,
   sim-fix crates/sim/seeds/e13-download-altered-once-never-read-again.txt).
   Retry with the transfer backoff (a new session; a read from the start);
   list only after mismatches repeat on the same etag or local content
   past a stated count; try again on any change, and keep the slow retry
   going. I5 as now. Named core tests for both sides.
0d. E21 from the simulator: a file made just before the sync root
   vanished is never sent (sim-fix crates/sim/seeds/e21-new-file-before-
   the-root-vanished-never-sent.txt, quick seed 103). A scan that meets a
   missing root or any read error must not use up the hint: the folder
   stays dirty and is read again once the root is back. A missing root
   met in the middle of a pass pauses with `RootUnavailable`, like the
   start guard. On resume, everything whose hint was taken while the root
   was away is scanned again, or the whole tree is. The root's return is
   not taken from a watcher event. Named core test.
0e. E22 from the simulator (same family as E21): an edit made while the
   engine is refused reading the file is never sent; the scan keeps a
   local row with no hash and lists nothing (sim-fix crates/sim/seeds/
   e22-edit-under-a-denied-path-never-read-again.txt, quick seed 125). A
   file the engine cannot read is listed at once with its reason (I10).
   It stays dirty and is read again on the slow retry timer and on any
   hint for its folder, until it is read or gone. A row with no hash
   never lets the planner settle the node as clean. Named core test.
0f. E23 from the simulator (the E16 family): after an admin restore, a
   read with the etag from before the restore, refused 412, is sent
   unchanged 1,000 times; neither the feed nor the entry is read again
   (sim-fix crates/sim/seeds/e23-read-refused-412-after-a-restore-sent-
   for-ever.txt, quick seed 177). No refused request is repeated
   unchanged. After a 412 or 404 the step replans, the node's remote
   picture is marked stale, and the entry or a feed round is read before
   the node is planned again. Check every request kind. A property-level
   guard: the same request with the same condition never goes out twice
   in a row after a 4xx. Named core test.

1. R52 at Hearth 4f31298d (plan 3.7 "Taking a file away", 3.17 R52).
   One commit per step, each with its tests:
   a. The `Fs` interface gains one operation, `move_to_computer_trash
      (at, original)`, and `FsError::NoTrash(reason)`; the core's fake
      disk gets a trash (name, original path, bytes) and a "no trash"
      switch; `guarantees::WorldHashes` gains the device's trash as a
      place (a public type: list it for crates/sim and crates/model).
      crates/fs on this branch is a placeholder (the real one is on
      `client-int`): the freedesktop trash goes in as a module of its
      own (`crates/fs/src/linux/trash.rs`: `$topdir/.Trash/$uid` or
      `.Trash-$uid`, the home trash on the same volume, `.trashinfo`
      made with O_EXCL and flushed, then `renameat2(RENAME_NOREPLACE)`
      into `files/`, never a copy across volumes), for the client's
      author to wire into its `Fs`.
   b. The holding area goes: `HeldRow`, `HeldReason`, `PurgeBasis`,
      `held` table, `purge_held` and its hash checks, `remove_held`,
      `held_days`, `MetaKey::LastPurge`/`NextHeld`. A `recovered` table
      (schema 4, migration from 3 drops `held` rows) and
      `.hearthsync/recovered/`; `hold_recovered` (startup.rs) and
      `clear_window_temp` (exec.rs) move there. At the first start an
      old `.hearthsync/held/` is moved into `recovered/`, listed once,
      nothing removed (test held-migrated).
   c. Taking away: `download_examine` unlinks the synced old content on
      a mount with `versions` (or an identical replacement) and trashes
      it otherwise; `op_delete_local` renames to the operation's temp
      name first, examines it like a replace (an edit: renamed back
      without replacing, or beside as a conflict copy, row B), then
      unlinks when the base carries a `trashed` marker
      (`SyncedRow::trashed`, R37) and trashes in every other case
      (`deleted`, a listing that lacked it, a mount without trash); an
      unselected folder's files are current on Hearth (unlink). A
      `NoTrash` answer: the item stays, listed `no_trash`, with
      `Engine::remove_without_trash(node)` as the person's Remove; for
      a replace the swap is undone and the new file dropped. The step
      to the trash is a journalled state. The R1 guard pauses before
      the plan's first removal (check it does). I1 and I2 in AGENTS.md
      and the module headers change in the same commit.
   d. With it, the findings: 4 (the `RemoteFile` basis goes with the
      area), 7 (a single fault in the check after a swap keeps the file
      under its journalled temp name and tries again; only R24 (e)'s
      double fault goes to `recovered/`), 9 with T10c (the old content
      in the computer's trash when the mount has no versions), 12 (the
      v2 migration's `held` rows: moot once the table goes; the
      migration test opens a database with `held` rows), 13 (no hash
      checks remain), 17 (the second temp place beside a target on
      another volume, or such a target listed), and 10 under R52 (a
      temp folder that cannot be read pauses the engine with a listed
      reason).
2. R42 to R51 and R53 as each states the engine's part (sync.md
   2011-2520 and 2739 on): R42 (`name_clash` with `other_name`; a
   holder never moves; pairing by exact NFC name first after a lost
   database), R43 (a folder kept for ignored files joins a folder of its
   name from Hearth; a file waits), R44 (`holds_listed`; the kept folder
   is never uploaded), R46 (the slow retry: writes only, once per period,
   a lock's `until`), R47 (no wait opened in a swap's window), R48 and
   R50 (nothing if R22 and R27 hold: check), R49 (the listing's cause),
   R51 (the device's item steps aside under a conflict copy's name by a
   rename of its own entry; two entries are never made one), R53.
3. Findings 18, 19 and 41, the notes, then 15 (clippy pedantic for
   crates/core and crates/store) in a commit of its own.

## 2026-11-27: the review's blocking faults and the lost file of the kill stage (core-fix)

Branch core-fix from core-rulings at a6e7a02 (f6d546f, the uncompiled
WIP, is left alone). Built against the same contract text as
core-rulings; `CONTRACT` is not moved. Not merged; waits for its review.
Each fix has a regression test named after it in
crates/core/src/tests/faults.rs.

Done, from docs/reviews/2026-11-27-core.md (branch review-core):

- 1: a folder's pending listing (`list: true`, or a folder from another
  mount) is a row (`FolderListRow`, store schema 3, both stores), written
  in the batch that moves the cursor past its upsert and removed in the
  batch that applies its last page. Planning and every removal not yet
  begun wait for it; rule 7 waits for it too. A stop at any step between
  the feed page and the listing's end loses nothing.
- 2: the root marker and volume are checked at every read of the root,
  before a pass journals a removal, a replace or a move on Hearth, and
  before each step of one (I6); a root emptied under a running engine
  pauses with nothing sent.
- 3: the mass-change count spans passes and stops (`MassCountRow`), from
  the last settle or the person's approval of that mount and side, so
  R1 holds for any tree size; the denominator is kept for the counting.
- 5: a folder restored from the trash, found again by its trash mark, is
  listed; so is a folder held only as departed that comes back.
- 6: the slow timer retries only what waits for a lock or a quota (R25);
  an `infected` upload is not sent again unchanged.
- 8: an answer of the feed or the tree under another epoch than the
  mount's is not applied and starts the resync without the base.
- 9: a local removal names Hearth's side as planned (none, or the
  content for a folder no longer synced) and is planned again when that
  changed before it ran.
- 10: the adoption of orphan temps stays pending, with a backoff, until
  the temp folder was read and every orphan moved; no download starts
  meanwhile.
- 11: a file at a mount's root with no base is adopted only on two
  known, equal hashes.
- 14 and note 21: the host's loop in docs/core-design.md never waits
  past `wake_at`; `NotAsked` says to sleep until `wake_at`.

The lead's fault from the strict kill stage (the cause of its "lost
file"): a base records as agreed only what Hearth confirmed. After an
upload the base is at the place sent (the old base's for a replace, the
target for a new file), with the content sent; after a move on Hearth
and a folder made there, at the place sent; after a download over a
synced file, at the old base's place, with the etag the read was
conditioned on. A rename by the person between planning and the step
is then a local move sent to Hearth, never undone.

A delete on Hearth (file or folder) is not sent when the item is on the
device again (made again or put back after the plan): the step hands it
back to the planner.

A new random-run property, `random_changes_during_a_sync_converge_and_
lose_nothing`, applies a second batch of the person's changes after a
random number of steps of the sync (between a plan and its steps). It
found the open fault below.

OPEN, found by that property and kept as the failing test
`props::regression_a_folder_made_again_before_its_delete_is_sent`: the
person deletes folder `b`, and two steps into the sync makes `b/f.txt`
again. The run settles with `b/f.txt` on the device only, and no node
for `b` or `b/f.txt` in the store (Hearth's `b` was deleted, its content
in Hearth's trash). The check before the folder's delete is not enough:
the scan made new nodes for the remade folder, and something removed
them. Not yet found. The property fails on it at 2,000 cases; the three
older properties pass at 2,000.

Not done here, and why:

- 4, 7, 12, 13, 16, 17 and the holding area's other findings rest on
  the holding area, which R52 (Hearth 87046eee, 8102312a) removes: they
  are redone with R52.
- 15 (clippy's pedantic group for the workspace) stays the separate
  commit the hand-off names.
- 18, 19 and the notes: open.
## 2026-11-27: the simulator after its review, level with the rulings (sync-sim, first stage)

Built against the contract's working text with changelog (f) and (g);
`CONTRACT` still pins (c) and moves when the engine follows (f). The
engine and the model under test are main's (de5a4c7); the engine's
(core-rulings) and the model's (model-rulings) branches are not in yet.
Review: docs/reviews/2026-11-25-sim.md; what was done about each finding,
with its test, is the table in docs/sim.md.

Done:

- The world has a judge of its own (`judge.rs`): I1, I2 with R24's
  window, I3 as R27 words it (by entry id, both rules), I5, I6 from the
  requests, I7, I8, I9 from Hearth's tree, I10 by checking every listing
  against the world, I11 at a power cut, R26's abort, a paused engine.
  Every step is judged, the step a process dies or the power is cut in
  and the first step after a lost database included.
- The safety nets: outcomes pinned in lists that can only shrink
  (`scenarios/known-failures.txt`, `quick-expected.txt`, an archived
  seed's `# outcome:`); the corpus test, the archive test and the quick
  set fail on a new failure, another failure, an unexpected pass and a
  listed name that was not run; a numbered fault is never cleared and a
  named scenario whose fault never happened has a finding; `hunt`
  compares with a baseline and tools/mutants.py demands the unmutated
  engine NOT CAUGHT and each mutant CAUGHT AS MEANT.
- The simulated server: R22 (ids), R23, R26, R29 (a restore by hand
  served until the guard runs), R30 (the owner renames a shared top),
  R31 (`admin storage-down`), R37 (kind changes and removals behind
  Hearth's back), the mounts tag derived from the answer, contract (g)
  10.5 and 10.6; table tests per section (`hearth/tests.rs`). The walk
  through R20 to R41 and (f), (g) is a table in docs/sim.md.
- The disk: names durable by directory flush, lost one by one; a
  person's save flushes nothing of the engine's; a vanishing root is a
  cut.
- Scenarios: `expect` lines state a named scenario's outcome; `run n`
  says exactly when; `rulings/` has the tests R21 to R37 ask of the
  simulator (two families generated, one scenario per disk call); the
  generator renames into and out of ignored names and uses the new
  operator acts. The corpus' "big" files are larger than one request
  now (they were 713 bytes).
- Found: E10, E12, E13, E15, E16; the rulings the engine does not follow
  yet, each by its own test; two questions for the contract (C1, C2);
  and fifteen faults of the simulator itself, fixed (docs/sim-findings.md,
  the last section).

Results, on the engine and model of main with this simulator (commands
through `ci/cargo.sh`, build volume of this worktree):

- `test --release -p hearth-sync-sim --features model`: unit 68 (the
  server's table tests, the judge's, the disk's, the scenario reader's,
  the lists'), archive 1 (4 seeds: 3 fixed, 1 open, each as its file
  says), corpus 1 (208 named scenarios, 41,663 engine steps, 112
  numbered faults armed and 112 happened, 55 failing exactly as
  `known-failures.txt` lists them), determinism 2, judges 7. All pass.
  Without the feature (`test -p hearth-sync-sim`): the same tests, the
  lists' outcomes not compared (they are written with the model's
  judge).
- Named scenarios, the 55 that fail: 8 by engine faults (E1, E5, E10,
  E12 twice, E13, E15, E16), 13 by rulings the engine does not follow
  yet (R21 four, R22 two, R24 five, R25, R37), 34 by the model of this
  commit alone (MR24 26, MR16 six, MR21, MQ2).
- Quick set, `quick --model --count 200 --first 0 --shrink 0 --expect
  crates/sim/quick-expected.txt`: 200 seeds, 135,462 engine steps, 88
  failing, all as listed: 36 by engine faults (E1, E6, E7, E8, E10, E12,
  E13, E16, E17, E18, E19), 9 by rulings (R22, R24), 43 by the model
  alone, 0 by the simulator. The exact seeds by cause are in
  docs/sim-findings.md, "The quick set".
- `clippy -p hearth-sync-sim --features model --all-targets -- -D
  warnings` with the pedantic set (the crate's own lint table): clean.
  `fmt --all --check`: clean.
- `determinism --count 50 --model`: 50 seeds run twice, 0 differed.
  The quick set run four times in separate processes gave the same
  outcomes and step counts.
- `clippy --workspace --all-targets -- -D warnings` (the build without
  the feature, as CI runs it): clean.
- The mutation check (`MUTANT_SEEDS=30 tools/mutants.py`, 208 named
  scenarios and 30 seeds per mutant): the unmutated engine NOT CAUGHT;
  five of seven mutants CAUGHT AS MEANT (three of them were not caught
  at all at the review); a sixth, skip-upload-rehash, was caught only
  by I8, which showed that no judge looked at what an upload announces:
  the link now does (I5), and the mutant is CAUGHT AS MEANT; the
  seventh, missing-root-as-empty, is NOT CAUGHT because it does no harm
  (the engine's other root guards hold), as the review found. The table
  is in docs/sim-findings.md.

Waiting for the other two branches (then: rebase, adapt, run the full
sets, rewrite the three lists):

- The model's branch: the adapter (`model.rs`) fills the old model's
  trace. To change when the model merges: `holding` split into the
  temporary places and `held/` (R24); the codes `recovered` and
  `kept_for_ignored`; the words the model gains for what is run without
  it today (a restore without new epochs, a storage that is down, a
  change behind Hearth's back, the owner's rename, a network change);
  every `M` line of the lists.
- The engine's branch: `MountInfo.owner` and `ownerName`, `details.owner`
  of a 507 (R35); `details.mount` of the 503 of a storage that is down
  (R31: answered today without the mount's name); the `ProblemKind` a
  web-made engine name is listed with (`rulings/r21e` expects
  `NameNotHoldable`); every `R` line of the lists; E6 to be looked at
  again behind E16; the mutants' patches (tools/mutants.py matches
  engine source text and stops loudly when it no longer applies), and
  two new mutants the rulings name (a blind retry after a 412; the
  synced hash taken from the feed).

Not done, or not proven:

- The merge set (2,000 seeds) and the nightly set were not run: on the
  engine before the rulings they would list the same classes many times
  over. The quick set and the named corpus were.
- Of the quick set's failing seeds, the classes were replayed by sample,
  not seed by seed (docs/sim-findings.md says which).
- The shared request scripts (sync-api.md 17, 20.6) do not exist; the
  simulated server is held to the contract by its table tests and by
  reading.
- Not simulated: see docs/sim.md.

## 2026-11-28: the sixteen open seeds fixed; the guard's confirmations; note 40 (sync-model, branch model-fix, not merged)

Continued from 775f348. Built against the same plan and contract
(Hearth main 8102312a; docs/sync-api.md with changelog (j)), with the
lead's rulings on seeds 9779 and 14383 and MQ10 taken in. `CONTRACT` is
not moved here.

Each open seed of the proof on 5d67eed, to its root, with its test
(regressions, named after the seed; the `open_seed_*` ignores are gone):

| Seed | Cause | Fixed in | Test |
| --- | --- | --- | --- |
| 7525 | checker: a `no_trash` item moved by its person looked for its row by its present path | listing.rs `History::earlier_places`, both `no_trash` rules | `seed_7525_a_no_trash_item_moved_by_its_person_is_found_by_its_row` |
| 10544, 11162, 12047 | merge: a folder kept `holds_listed` stayed beside Hearth's new folder of its name (R44: "holds its name as R43 says") | reconcile.rs `join_kept_folders` | `seed_10544_*`, `seed_11162_*`, `seed_12047_*` |
| 11245, 12923, 14321 | stand-in: a `no_trash` item listed at its old path after Hearth moved a folder above it | tests/common `keep_without_trash` (listed where the round leaves it) | `seed_11245_*`, `seed_12923_*`, `seed_14321_*` |
| 11410 | merge: an item kept under a refused name renamed on the disk when its entry stepped aside on Hearth; its row kept at a place the round gave away | reconcile.rs `rename_to_copy`, `settled_base` | `seed_11410_an_item_kept_under_a_refused_name_steps_aside_on_hearth_only` |
| 14383 | checker: R8 granted by the people's acts, not by what the engine observed (the lead's ruling: (a), narrowed to observations) | outcome.rs `unseen_alone` | `seed_14383_r8_by_what_the_engine_observed`; unit `r8_is_judged_by_what_the_engine_observed` (both ways) |
| 15595, 8668 | stand-in: a kept-back item's listing overwritten by the merge's (a name left behind) | tests/common `sync_device` (the block's listing stays) | `seed_15595_*`, `seed_8668_*` |
| 9245 | checker: I8 did not follow a folder's pair to an item kept under its own name in it | check.rs `check_i8` | `seed_9245_*` |
| 9779 | merge: R4's second spelling listed in one pass, copied in the next (the lead's ruling: (b), the merge a fixed point) | reconcile.rs `resolve_server_clashes` | `seed_9779_*`; table `r4_two_spellings_meet_hearths_own_file_the_same_at_once_and_round_by_round` |
| 15003, 8424, 15506 | open at seed level; the shrinker lost the confirmation | shrink.rs (confirmations go only one at a time) | unit `a_confirmation_is_removed_only_on_its_own`; the seed run below |

MQ10 (the simulator's E32): after a restore, a new conflict copy of a
content the sending device's disk held when its step began may stay
(outcome.rs); unit `mq10_after_a_restore_a_content_the_disk_holds_goes_up_as_a_conflict_copy`,
positive and negative.

The guard (item 2 of the brief): a confirmation counts only where the
device shows a pause (check.rs `check_mass_change`, and the stand-in);
a mass-change pause followed by a burst under the thresholds is a
finding; the generator confirms where a pause may be due, as many
times over as there are devices. Units
`r1_a_confirmation_where_no_pause_waits_lets_nothing_through`,
`r1_a_pause_not_due_is_a_finding`; mutants `TakesConfirmationAhead`,
`PausesWithoutCause`.

Finding 17: unit `finding_17_a_restore_while_a_root_is_away_counts_what_that_disk_holds`.
Note 36: a second share (`Club`, from a stream of its own) is generated;
a rights change during a run is not. Note 40: companions for seeds 17,
298, 7797, 219 (loss reported) and 113, 239, 1952, 3437, 7298, 1300,
8451 (a copy beyond the allowance reported); the others are listed in
docs/model.md, "What is left".

What the first spans then found, each fixed at the root with its
regression: 547 (I8's rows rule: a row of an entry moved to a name
outside sync is as gone), 7728 and 7264 (a pause overtaken by another
device's write is not judged as not due), 7784 (every device online
before the confirmations), 8424 (every delete or type change is
confirmed, whatever the generator's picture holds), 11385 (a returning
share ends only its own listing; stand-in).

Run, seeds 0 to 15999 in eight spans of 2000, one process each, on
6df8de2 (spans 12000 and 14000 were built with 627c02b's stand-in fix
for 11385 already in the working tree; the code of the checkers and the
generator was 6df8de2's throughout): 16000 scenarios, 5,380,307 steps
checked, 70,651 settled points, 31,870 of them against the exact
outcome; 2,994 removals passed as R52's accepted risk; every cell of
the files and folders table reached in at least one span (40 of 40 in
four; `folder:move/move` or `folder:move/delete` missed in four). Five
seeds failed: 11385 (fixed since, 627c02b) and four left open:

- 15003 (I1, shrunk: a file the web moves into a share while the
  offline device moves it elsewhere, then the share leaves), 15506
  (3.11: 59 files deleted after a restore against one synced file):
  the two older ones, not yet run to their cause;
- 14958 (I10: a device's new NFD-spelled file in a read-only share,
  Hearth holding the NFC name, listed `read_only_create`), 15703 (I10:
  `read_only_move` in a read-only share on FAT): new with the second
  share's rights, not yet run to their cause.

Determinism, on 627c02b: seeds 0 to 499 twice, in two processes, the
digests of every scenario, step and finding byte for byte the same
(500 lines compared).

Fixed tests on 627c02b: lib 77, decision_table 86, mutants 46,
regressions 146 (none ignored), rulings 26; clippy pedantic and
rustfmt clean.

Not done, and why: the four seeds above (context ran out; each has its
shrunk scenario in the span logs and above); note 36's rights change
during a run; note 40 for the listing, I2, I3, I6 and exact-outcome
faults (docs/model.md, "What is left"). A clean full run on one head is
still owed after those four.

## 2026-11-27: the model answers its review and follows R42 to R53 (sync-model, branch model-fix, not merged)

Built from `model-3` at c48af85; the uncompiled start of R51 on top of
it (816ce08) was dropped and R51 done again from the text. Built against
the plan and the contract in the Hearth repository at main 8102312a
(docs/sync.md 3.17 with R1 to R53, R52 as Maintainer decided it and section
12, answer 8, as he confirmed it; docs/sync-api.md with changelog (j)).
`CONTRACT` is not moved here.

The review (branch review-model, docs/reviews/2026-11-27-model.md at
f5b561e), finding by finding, each fixed at the root with a test named
after it:

| Finding | Severity | Fixed in | Test |
| --- | --- | --- | --- |
| 1 seed 11305, exact outcome forgot what a disk holds outside sync | blocks | outcome.rs `Window::from`; the online-device skip narrowed to name listings | regressions `seed_11305_the_exact_outcome_knows_what_a_disk_holds_outside_sync` (with its companion) |
| 2 seed 14340, one file retired twice under two spellings | blocks | outcome.rs `replaced_file` (by Hearth's entry id, R50) | `seed_14340_one_file_two_spellings_is_retired_once` (with companion) |
| 3 seed 13692, a cancelled download kept its synced row | blocks | tests/common `hold_back` | `seed_13692_a_cancelled_download_leaves_no_synced_row` |
| 4 seed 10593, a kept folder lost its synced row | blocks | tests/common `keep_folders_of_kept_back`; listing.rs `holds_listed` (a file of Hearth's at that name) | `seed_10593_a_folder_kept_for_a_denied_file_keeps_its_synced_row` (asserts no device write before the rename) |
| 5 seed 15434, stand-in panic, a restored name taken | blocks | tests/common `newcomers_wait_on_hearth`; listing.rs `name_clash` by id | `seed_15434_a_kept_back_item_holds_its_name_on_hearth` |
| 6 seed 10717, an edit under a name Hearth refuses taken for a sent replace | blocks | outcome.rs `Unsent::under_refused_names` | `seed_10717_an_edit_under_a_name_hearth_refuses_is_not_sent` (with companion) |
| 7 a device-only file in neither tree | blocks | reconcile.rs `keep_folders_of_what_stays`, server-only spread stops at device-only nodes | table `finding_7_a_device_only_file_keeps_its_folder_when_hearth_moves_it_away`; regression `finding_7_a_file_that_stays_on_the_device_keeps_its_folder` |
| 8 a deleted folder made again on Hearth for a device-only child | blocks | reconcile.rs stages 5 and 6 (R44) | table `r44_a_folder_hearth_deleted_stays_on_the_device_alone_for_what_cannot_go_up`; regression `finding_8_a_deleted_folder_is_not_made_again_for_what_stays_local` |
| 9 R4 for two files only | blocks | reconcile.rs `resolve_server_clashes` | table `r4_two_local_items_of_one_name_whatever_their_kinds`; regression `finding_9_two_local_folders_of_one_name_are_not_merged` |
| 10 a discarded download counted as lost bytes | must fix | check.rs `EverHeld::saved`, `device_places`, I2's temporary rule | unit `a_download_thrown_away_from_its_temporary_name_is_no_lost_content` |
| 11 R27 skipped for an `Upload` | must fix | check.rs `check_i3` (Hearth changes only at a carried-out write) | unit `hearths_files_change_only_by_a_carried_out_write`; mutant `i3_replaces_by_an_upload_alone` |
| 12 "content came back" unjudged after a resync | must fix | outcome.rs: allowances per window (`MayStay`), promoted at the settled point | covered by the version check's runs; seed 60 regression (the waiting kind) |
| 13 I9's allowance only grew | must fix | outcome.rs: I9 counted with the versions (live + allowed) | seed 56 regression; property runs |
| 14 R6 not judged | must fix | check.rs `DepartedShares` | mutant `i10_takes_a_departed_share_away` |
| 15 mass-change guard: mount, per content, per burst | must fix | check.rs `check_mass_change`, `changed_files`; the stand-in's guard the same | unit `r1_the_mass_change_guard_counts_by_mount_by_file_and_by_burst`; ruling `r52_mass_delete_from_web` |
| 16 case folding not C and S of CaseFolding.txt | must fix | name.rs (the file itself, data/CaseFolding-18.0.0.txt) | unit `r7_case_folding_is_every_c_and_s_line_of_the_file` |
| 17 a restore while a root is away | must fix | outcome.rs `live_after_restore` | (by reading; property runs) |
| 18 I8: extra synced rows | must fix | check.rs `synced_rows_unexplained` | unit `i8_judges_the_synced_tree_and_both_sides` |
| 19 a move into a refused folder deleted on Hearth | must fix | reconcile.rs `spread_device_only` (contract-questions M21) | table `m21_a_synced_file_moved_into_a_refused_folder_keeps_hearths_entry`; regression `finding_19_a_move_into_a_refused_folder_deletes_nothing_on_hearth` |
| 21 an arriving share's names called invented | must fix | check.rs `check_i10` (`given`) | unit `the_names_a_share_brings_are_not_invented` |
| 22 rules with no proof they can fail | must fix | src/check/tests.rs | one unit test per rule named (see docs/model.md, "The proof that they bite") |
| 35 cells reached not measured | must fix | tests/properties.rs, `run_with_cells`, `MODEL_REQUIRE_CELLS` | the property run's report |
| 20 resync judged at a confirmed replaced root | note | check.rs `check_i6` | (via R5 runs) |
| 25 R24 (b) rests on observation.md | note | check.rs comment | — |
| 26 one event ended the quiet for all | note | check.rs `Quiet` per device | units `r46_*` |
| 27 a mutant caught by any rule | note | tests/mutants.rs `bites` asks for the rule's words | all 42 mutants |
| 28 `Note` steps with requests | note | model-needs.md: a `Note` never carries a request; session parts are `Upload` | — |
| 29 devices skipped without a word | note | check.rs `check_i8` reports the runner | unit `a_root_away_at_settled_is_the_runners_slip` |
| 30 `Write.before` believed | note | check.rs `before_problem` | unit `a_writes_before_is_checked_against_hearths_tree` |
| 31 dead code; a blanket allow | note | `Listings::device_items`, `PathTree::nfc` removed; `#[allow(dead_code)]` at each `mod common` with its reason | — |
| 32 limits not said | note | docs/model.md, the limits | — |
| 33 the determinism test narrow | note | tests/properties.rs `MODEL_DIGESTS`; the in-process test compares steps and findings | the two-process run below |
| 34 sentences saying more than the code | note | name.rs, docs/model.md, model-needs.md corrected | — |
| 36 parts of 7.2 not generated | note, partly | generate.rs: mass overwrite, backend acts, no-trash and "Remove", swaps and rotations | left: a second mount, a rights change during a run |
| 37 long names the corpus lacks | note, left | — | — |
| 38 a copy name past 250 bytes | note | name.rs `marked_name` (contract-questions M20) | unit `m20_a_conflict_name_always_fits` |
| 39 a device named `web` | note | scenario.rs quoted words | unit `devices_named_like_keywords_round_trip` |
| 40 checker fixes held by `passes` only | note, partly | companions for 1, 2, 6 and 60 | left: the 17 older ones |
| 41 R15 on devices | note | check.rs `invented_names` on each disk | unit `r15_the_engine_invents_no_name_on_the_device_either` |
| 42 folder cells do not look at folders | note | tests/decision_table.rs `ends_with_tree` | the nine folder cells |
| 23, 24 | note | R50 ends 23's widths; 24 needed nothing | — |

Rulings: R42 to R53 as docs/model.md's table "The rulings R42 to R53,
one by one" says. The holding area is gone from the trace, the
stand-in and the checkers (R52): I1 is judged per entry against
Hearth's current files, what Hearth's writes kept of that entry, the
device under another name, `recovered/` and the computer's trash; R52's
accepted risk is counted apart (`check::outside_changes`). Entry ids are
in every trace (R50).

The lead's rulings taken in on the way, each in its own commit with
its test: Q2 (the expected outcome from the people's acts alone, mutant
`BaseAtCurrentPlace`), MI3 (`Step::held`), the crash in the quiet steps
(`EngineAction::Died`), MG1 (the generator confirms after a restore),
MR27 and its sequel (R27 judged by the item, from its latest read to the
record; mutant `RecordsStaleContent`), MQ5 (a person's file at an engine
name stays in the device's tree), MQ6 (an edit is decided by hash), MQ7
(root-back after root-replaced brings the original disk back) and MQ9
(after a lost database any orphan may be listed `recovered`).

Proof, on 5d67eed: seeds 0 to 15999 in eight spans of 2000, one process
each: 16000 scenarios, 5,267,847 steps checked, 70,653 settled points,
32,355 of them against the exact outcome; 3,038 removals passed as R52's
accepted risk; every cell of the files and folders table reached in at
least one span (40 of 40 in five; `folder:move/move` or
`folder:move/delete` missed in three). Seeds 0 to 5999 pass. Sixteen
seeds fail (listed below). Determinism: seeds 0 to 499 twice, in two
processes, digests compared. Fixed tests: lib 69, decision_table 85,
mutants 44, regressions 118 (and 13 ignored, the open seeds), rulings
26; clippy pedantic and rustfmt clean. Earlier spans ran on earlier
heads while fixes went in; only the run on 5d67eed is the proof.

Not done, and why:

- Sixteen seeds of 16000 still fail on 5d67eed, each a deep meeting of
  two rules the stand-in or a checker does not yet compose: 7525 (a
  `no_trash` item moved by both sides; the listing looks for its row by
  path), 10544, 11162, 12047 (a folder kept `holds_listed` meets a new
  folder of Hearth's of the same name), 11245, 12923, 14321 (a `no_trash`
  item later taken off the disk), 11410 (a conflict copy taken off the
  disk), 14383 (a deleted content back on Hearth), 15595, 8668, 9245
  (names the device cannot hold, and pairs), 9779 (a conflict copy's
  name as the volume spells it), 15003 (a file moved into a share that
  leaves; its first shape is fixed), 8424 and 15506 (a mass change after
  a restore or a mass delete; their shrunk forms lose the confirmation
  and read as runner slips, so they are open at seed level). Thirteen
  are kept as ignored regressions (`open_seed_*`), with what is known.
- Notes 36 (a second mount, a rights change during a run) and 40 (the
  seventeen older checker-fault regressions without companions).
- Contract questions M20, M21 and M22 wait for the plan's owner.
- An empty orphan in the engine's temporary place after a lost database
  is the engine's to fix (MQ9).

## 2026-11-27: the model follows R1 to R41 (sync-model, branch model-3, not merged)

Built against the plan and the contract as they stand in the Hearth
repository at 64ab0a8b (docs/sync.md 3.17 with R1 to R41;
docs/sync-api.md with changelog (f) and (g)). `CONTRACT` is not moved
here: it pins what the engine and the simulated server implement.

Done (crates/model; docs/model.md has each rule, and a table of R20 to
R41 with what the model does about each or why it is not touched):

- R21: names outside sync (the ignore list and the engine's own names)
  are left out of both trees in the merge and in every comparison; an
  engine name on Hearth must be listed; nothing outside sync is the
  subject of a request or changed by an engine step; a folder's delete
  is judged by R27 for every file in it and takes along nothing the
  device lists as kept; a folder made again for what Hearth holds in it
  is listed `kept_for_ignored`.
- R22 (and R13): from a restore, or a lost database, to the next settled
  point a device is judged as one without history: it takes away only
  what later news justify (I6, I12).
- R24: I2's window: an unsynced content at no real name only under a
  journalled temporary name, never at a settled point, never in `held/`
  unless listed `recovered`; no rest while it waits, no request after a
  crash before it is out. `DeviceView::temporary` apart from `holding`.
- R25: what a settled device sends, counted; `fault <device>
  network-change` as a scenario op, generated.
- R27: I3 from `Write.before`, Hearth's tree before the step and the
  device's synced tree before the step; the synced tree takes only what
  both sides had.
- R31, R37: a folder is listed `no_longer_shared` only for a mount that
  left; a held copy is judged by what Hearth's trash holds, never by a
  mount's flag.
- The six findings of 2026-11-24 are settled, each with its shrunk
  scenario under the seed's name in tests/regressions.rs: 1359 and 1383
  the stand-in, 1300 a checker, 1439 the merge (R18) and then a checker,
  1883 the stand-in and a checker, 1311 the trace's format (a listing
  did not name its side) and the checker that read it.
- Found by the long runs of this work and kept the same way: seeds 562,
  563, 219, 3588, 408, 1662, 1240, 1137, 2621, 8451, 8712, 9168 and
  9809. The merge was at fault in three. In 8712 an item left on Hearth
  alone, inside a folder that waits for its name, stayed in the synced
  tree, and the next merge deleted it on Hearth as if the person had.
  In 9809 a name the disk holds for an ignored file was taken for free.
  In 9168 a folder kept for its ignored files was held apart from
  Hearth's new folder of the same name. A checker was at
  fault in 562, 563, 219 and 3588 (one fault), 408, 1137, 2621 (these
  three in rules this work had just added, cut back to what R21 says)
  and 8451; the stand-in in 562, 408, 1662 and 1240.
- The draft left on this branch by the stopped attempt was read against
  the plan and the contract. Kept: the listings module, the sides of a
  listing, the shared trees of a trace, the bounded runner, the
  regression archive. Changed: engine names on Hearth are filtered like
  ignored names (the draft kept an R10 pair for them, and its own
  checker then forbade what its merge did); the folder delete check and
  the swap-window check asked more than their rulings; R27's second
  rule read "both had" at one step only; a mount that left by a restore
  was not known to have left; the stand-in sent writes in an order
  Hearth would refuse and recorded its commit at no step of its own.
- ci/cargo.sh passes MODEL_SEEDS, MODEL_FIRST_SEED and the model's other
  settings into its container.
- Clippy's pedantic lints hold for the library and for the tests (they
  were switched on by the draft but not followed: 172 findings in the
  library).

The generator changed (a network change now and then, one more fault
kind, one more refusal code), so a seed names another scenario than it
did; the archive keeps scenarios as text and is not affected.

Proof, at commit ff7e58c, every command through ci/cargo.sh (the pinned
container, under the load guard):

- `cargo test -p hearth-sync-model --locked`: 33 unit tests (9 of
  them the checker rules shown on traces written by hand, broken and
  kept), 79 decision-table tests (one per cell, and the rulings), 40
  mutants (each caught by the checker meant for it, on a scenario the
  unbroken stand-in passes), 62 regression scenarios, 10 scenarios the
  rulings name as their tests, the property test on seeds 0 to 99 and
  its determinism test, the replay tool: all pass.
- The property run, release build, `MODEL_SEEDS=1000` with
  `MODEL_FIRST_SEED` 0, 1000, and so on to 9000 (ten runs): 10,000
  scenarios, 2,266,442 steps checked, 43,173 settled points, 17,093 of
  them against the exact outcome, no violation and no panic. 83 to 122
  seconds per thousand seeds on the loaded test machine; the longest
  run is 3,060 steps (seed 9509).
- `cargo clippy -p hearth-sync-model --all-targets --locked -- -D
  warnings` with the pedantic lints on in the library and in every
  test file, and `cargo fmt -p hearth-sync-model --check`: clean.

Not proven: seeds above 9999. The long runs kept finding one rare case
per thousand seeds or so up to 9999 (thirteen in all, listed above);
the same should be expected above it, and each is a fault to settle,
not noise.

Open: the readings M18 and M19 of docs/contract-questions.md (the hash
check once settled; the slow retry; R24 (b) for a judge; what a resync
without history may still take away; how long a kept folder stays
listed; entries by path; a waiting item that steps aside). Not done:
the exact outcome is not computed for windows with a restore or a lost
database (the general checks judge them); a trace has no entry ids
(M19 (f)).

Waiting: the reviewer's reading before merge. The simulator adapts to
the public changes listed in the hand-over.

## 2026-11-27: the engine follows R20 to R41 and contract (f), (g) (core-rulings)

Built against the contract's working text in the Hearth repository with
changelog entries 2026-11-25 (f) and 2026-11-26 (g). `CONTRACT` is not
moved (it moves when the engine and the simulator both follow (g)).
Branch core-rulings; not merged; waits for its review.

Done, in `crates/core` and `crates/store`:

- R21: the engine's own names are checked before the ignore list (listed
  `engine_name` on Hearth, counted on the device); ignored names are left
  out of both pictures, so a rename into one is a delete for the other
  side and a rename out of one a creation; a folder is deleted on Hearth
  in one request only when everything held below it is synced and
  unchanged, and a folder kept on Hearth for what the device does not
  sync comes back on the device, listed `kept_for_ignored`.
- R22: after `epoch`, `ahead`, `invalid` the mount's remote pictures,
  bases, ids and operations are dropped before the listing, and recorded
  proofs resting on that storage are void; an unknown hash is downloaded
  and compared before anything is decided; a creation answered with a
  held id, an entry of another kind than held and a 404 the feed does
  not explain are not applied and resync the mount; no 404 removes an
  entry; a mount is the same only by id, storage and root.
- R23: tested (the feed client already took the arriving number).
- R24: the swap and the check are one step; a refused check is retried
  before anything else; after a crash the check precedes the hello; an
  operation in the window stays in the journal until its temporary name
  is clear.
- R25: a network change reads nothing; the wait is not sent while
  backing off; `Engine::wait_remote` answers a `WaitOutcome`.
- R26 and contract (g): `OpState::Aborting`; the session is aborted
  before the node is planned again, across a 503 to the abort and a
  restart; a 202 to the finish is asked again.
- R31: a mounts answer without the home mount is not acted on
  (`PauseReason::NoHomeMount` is removed); a 503 naming a mount holds
  that mount back alone (`MountView::held_back`).
- R32: tested. R35: `owner` and `ownerName` on `MountInfo` and the mount
  row; uploads held by owner key after a 507. R37: the trash basis from
  a `trashed` marker only, kept on the base (`SyncedRow::trashed`), and
  a restore gives the entry back to its node. Schema version 2, with its
  migration test.
- The simulator's findings (docs/sim-findings.md on branch sim-2), each
  fixed at the root with a regression in the core's own test kit: E1 (a
  clash that ends), E5 (a move on Hearth between mounts read as a local
  one), E6 (a share that leaves is listed once and syncs again when it
  returns), E7 (two names one volume folds together), E8 (a clock set
  back stranding a retry), E9 (the same as R22's impossible answer).
- Found by the first runs of the real client and fixed: a watcher hint
  for a folder just renamed or moved was lost (the folder was found at
  its new place and not read through). A folder found at another place
  is now read with everything below it, and a hinted path that holds
  another folder than the tree has there sends the scan to the folder
  above. Three regressions.
- Found by the kill stage of the real client's end-to-end runs and
  fixed, each with regressions named for it: a folder made and removed
  before the device read the feed stayed on Hearth, listed as stuck (its
  one-request delete was refused for the device's own writes above its
  cursor, and the refusal was remembered for good; the feed is now read
  and the delete planned again); a file only this device wrote ended as
  a conflict copy of itself (its upload reached Hearth, the answer was
  lost or the process killed, and the file was edited before the device
  heard of its own upload; an entry with exactly the hash that was sent
  is now taken as the device's own and becomes the base). A folder is
  listed `kept_for_ignored` only for what the device cannot take, no
  longer for an item that merely waits.
- Found by a 20,000-case run of the case-insensitive property (case
  9,911) and fixed with a named regression: three folders waiting for
  each other in a circle that goes through a folder sitting inside the
  one that should go into it ended listed as stuck. The circle is now
  followed through that, and broken where a name is held. (The first
  form of that fix was itself caught by the next 20,000 cases: a folder
  waited for one folder where a third frees it. Corrected, with the two
  shrunk cases as a regression.)
- Proof on the last code change (4a608cf): 182 tests of the core, the
  store's 9 and its crash test; fmt; clippy as CI runs it; the three
  random-run properties at 20,000 cases each, twice, clean.
- Found while following R24 and fixed: a step that failed after it had
  recorded a further durable point was written back at the point it
  began with (a download put back before its swap; a case-only rename
  left under its temp name). Regression named for it.
- A third random-run property (crates/core/src/tests/props.rs): an
  ignored name and a share on a storage of its own, so random changes
  rename into and out of ignored names and move files and folders
  between mounts on both sides. Its 20,000 cases found two faults, each
  fixed with a named regression: a folder kept for ignored files that
  meets a new folder of its name, and an item only on the device that
  kept the mount of a folder it is no longer in.
- The test kit's Hearth has several mounts on storages of their own, a
  trash with restore, the `list` flag, storages that are down, full
  quotas, slow finishes, and the three answers that cannot be true.
- docs/core-design.md: "What a host must do" (the loop, the events, each
  interface's duties) and the table of every ruling.

Asked: docs/contract-questions.md Q7 (the versions basis for a held
file, the question R37 answered for the trash) and Q8 (two names swapped
on the device are not swapped on Hearth: it needs a third name there).

Not done: clippy's pedantic group. The workspace's lints do not turn it
on for these crates, and with `-W clippy::pedantic` the core and the
store give 456 warnings, nearly all in code this branch did not touch
(missing `# Errors` sections, `must_use`). Turning it on is a change of
its own. Clippy as CI runs it (`-D warnings`) is clean.

Changed public types, for the owners of the other crates:

- `crates/remote` fills: `MountInfo::owner`, `MountInfo::owner_name`
  (both required), `Details::mount`, `Details::owner`.
- `crates/cli`: `Engine::wait_remote` returns `WaitOutcome`;
  `StepOutcome::Idle::wake_at` names only times ahead;
  `PauseReason::NoHomeMount` is gone.
- `crates/fs`: `Fs::exchange` must leave each file its identity.
- `crates/sim`: all of the above, and `MountView::owner_name`,
  `MountView::held_back`, `OpState::Aborting` (an operation's state
  string), `Store::synced_trashed` (for a `Store` of its own),
  `SyncedRow::trashed`, `MountRow::owner` and `owner_name`,
  `Planner::new` (two more arguments), `observe::observe` (one more).
  The listings' words: `engine_name`, `kept_for_ignored`.

Next: the review of this branch; then the simulator's failing seeds
once branch sim-2 is merged. The simulator must follow the changed
public types (the list is in the review's hand-over): it does not
build against this branch until it does.
## 2026-12-03: the mirror never rewrites what is published (branch public-incremental)

- Maintainer: no history rewrites at all. The export no longer refilters
  the whole history and demands a fast-forward of it: it finds the commit
  of main the published tip was made from (by its author and committer
  times) and lays the filtered copies of the later commits on the
  published tip (tools/export/public-graft.py). Published commits stay
  exactly as they are, trailers and all; the rules and checks apply to
  new commits only (the lines they add, the paths they touch, their
  identities and messages, new blobs, gitleaks over the new range), and a
  private path is refused in the new tip too. The earlier entry's plan to
  replace the published main is dropped.
- Matching made firmer (from Hearth Mail's export, whose upstream has
  chains of commits made in the same second): a published commit's source
  is found by its id when no rule touched it, by today's filtered copy
  being exactly it, and only then by author and committer times, with
  same-second commits told apart by their parents' sources.
- Tests added: an older list publishes a word and a later export leaves
  that commit exactly as it is; nothing new is "up to date"; a refused
  word in a new commit on top of a published one stops it; a rule change
  rewrites nothing and still fast-forwards; a new commit removing a
  refused word goes out; an unreadable public copy stops the export.
- Review (a second helper, 2026-12-03): nothing blocks. Fixed from it:
  the clone and the graft read one pinned commit of main; new commits
  that all come out empty leave the published tip as it is (up to date,
  not a refusal); two tests above. Fixed besides: two commits made in the
  same second are told apart by their parents' times. Open: a private
  record of published-to-source commits (instead of times) if a collision
  ever stops the export (it fails closed, exit 2); whether gitleaks reads
  merges' own changes over a range.

## 2026-12-03: the mirror's checks fail closed (branch public-checks)

- tools/export/public-mirror.sh searched `git log` through a pipe into
  `grep -m5` inside `if`: git died of SIGPIPE and pipefail read that as
  "no match", so a hit could be printed and still published. Every
  history is now written to a file first and searched by
  tools/export/public-scan.py with one word list (public-deny.txt) over
  file lines, file and folder paths, identities and messages; exact
  exceptions in public-allow.txt (one: the iana-time-zone-haiku crate in
  files named Cargo.lock). A check that cannot run stops the export (exit 2).
- The exemption for co-author trailers before 2026-11-25 is gone: every
  assistant trailer is stripped from messages. That changes published
  commits from the first one on, so the next normal run refuses (not a
  fast-forward) until Maintainer approves the prepared replacement of the
  published main (same trees, messages without trailers; it is an
  ancestor of what this script now makes).
- docs/reviews/2026-11-27-chunk.md named a server folder: the export now
  writes it as a relative path.
- tools/export/public-mirror.test.sh: a clean history passes; a private
  word in a file, a model name in a file, a private word in a folder
  name, a private author address, a model name in a message and an empty
  denylist each stop the export; a co-author trailer is stripped.
- Review (a second helper, 2026-12-03): the first version still passed
  binary files (crash dumps under another name), files marked -diff and,
  under a user's log.showRoot=false, the first commit; all three are now
  read (--root --text, no textconv or external diff) and tested. Also
  fixed from it: the owner's name is replaced and refused in any case; a
  message line that looks like a diff header no longer changes the
  scanner's context (messages are read as messages only); the crate
  exception is limited to files named Cargo.lock; tests added for the
  private-path, big-blob and many-hits refusals. Answered, not changed:
  AGENTS.md's "history already pushed stays as it is" is Maintainer's to
  change when he approves the replacement of the public main; a gitleaks
  run that cannot start still refuses (its message says "found
  something").

## 2026-11-27: the day's sync work, where each branch stands (coordinator)

Merged today: `crates/chunk` (below), with its review. Nothing else of
this day is on main yet; each branch is on the Forgejo remote, none
reviewed again after its fixes.

- The kill stage's "lost file" (docs/handoff-2026-11-27.md) was an
  engine fault, found with the client's new trace (`HEARTH_SYNC_TRACE`,
  branch `kill-trace`): an upload planned at one place ran after the
  person renamed the file, and its base took the file's new place while
  Hearth held the planned one; the next pass took that for Hearth's
  move and renamed the file back. No content was lost; renames were
  undone. Fixed on `core-fix` (a base records only what Hearth
  confirmed), with tests that rename between planning and the step.
  The strict kill stage then ran its whole churn; its settle found two
  more engine faults, fixed on `core-fix` since: a write whose answer a
  kill lost was not settled first (a file the person deleted came
  back), and nested folder moves were taken for a cycle (Stuck).
- Reviews finished: the model (docs/reviews/2026-11-27-model.md on
  `review-model`: 9 blocking, 13 must fix, 20 notes), the engine
  (2026-11-27-core.md on `review-core`: 8, 12, 22), the simulator
  (2026-11-27-sim.md on `review-sim`: 4, 12, 21), the chunker
  (2026-11-27-chunk.md, merged here).
- `core-fix` (from a6e7a02): the engine review's blocking findings 1,
  2, 3, 5, 8, the planning part of 9, 10 for downloads, must-fix 6, 11,
  14, and the three faults of the end-to-end runs. Open: a property
  case (a folder made again before its delete is sent), R52 as decided
  at Hearth 4f31298d with findings 4, 7, 9, 12, 13, 16, 17, R42 to R53,
  a guard for items a partial scan finds missing.
- `model-fix` (from c48af85): the model review's findings, R42 to R53
  and the new R52; in progress.
- `sim-fix` (from `sim-3`): the review's N1 to N5, N7, N9, N25, N34 to
  N37; a fault that changes an item between planning and carrying out
  its step (N35, the class of the kill-stage fault). Open: proving the
  race families catch that class, classing the quick set's failures.
- `kill-int`: `client-int` with `kill-trace` and `core-fix`, for the
  end-to-end runs; the client is to be rebased onto main and reviewed
  again after the engine merges.
- R52 (Hearth 4f31298d, changelog (j)): devices keep no "Removed by
  sync" copies; the computer's trash only where Hearth keeps nothing;
  `.hearthsync/recovered/` after a crash with a lost database. Built
  nowhere yet; AGENTS.md's I1 and I2 change with the engine's commit.
- `CONTRACT` still pins 5a7281a. It moves with the engine's merge, to a
  Hearth commit holding (g), (h), (j) and (k) (ec0b0e5a or later).

## 2026-11-27: the chunker `cdc1` and the manifest (chunk)

Built against the contract at Hearth commit ec0b0e5a (changelog (h),
and (k), which settled the five questions this work raised: the
reasons of `manifest_invalid`, a malformed hash in a manifest, 21.8's
step 0, the hex recipe part, fuzz.json's `about` text); `CONTRACT` is
not moved (it moves when the engine and the simulated
server implement section 21). New crate `crates/chunk`
(hearth-sync-chunk), depending on sha2 only and on no crate here:

- `cdc1::Cutter`: the cut points of 21.3, streaming, two words of
  state; the gear table derived from its stated rule at first use.
- `Chunker` and `chunk_reader`: one pass that cuts, hashes every chunk
  and hashes the whole file, over pieces of any size or any reader, with
  one 1 MiB buffer (peak memory 3 MB for a 4 GiB stream).
- `Manifest`: built from a cut file (`build`) or checked from the wire
  form (`validate`, `ManifestParts`) against the seven rules of 21.4
  with the server's `Limits` (21.2), among them one hash with two sizes
  (changelog (h)). Each error's `reason` is the one 21.5 lists
  (`chunker`, `hash`, `lengths`, `chunks`, `size`, `total`, `small`);
  which one comes back when several rules break is not promised. No
  JSON here: that is the HTTP crate's.
- Tests (33): vectors.json (all 11 vectors, the gear table and the
  parameters, and the table in 21.3's text) and fuzz.json (all 70
  cases, the six "hex" edge recipes among them), both copied byte for
  byte and held to their SHA-256 from `git show`; 5 properties (read
  sizes, exact cover and hashes, the bounds and the cuts against a plain
  transcription of 21.3, edits keep the chunks away from them, built
  manifests validate and round-trip); the six edge cases and 20 MiB of
  zeros cut in pieces of 1 to 7 bytes; 13 manifest rule tests; 10 unit
  tests. A deliberate off-by-one at NORMAL fails fuzz-68, in both forms
  the cutter had (see docs/decisions.md).
- Speed: the whole pass at 399 MB/s here and 370 in the review, on the
  loaded shared server: under the 400 budget, within 7.9's tenth, not
  met until measured on a quiet machine; memory 3 MB, met
  (docs/performance.md).

Reviewed: docs/reviews/2026-11-27-chunk.md (no blocking finding; the
four must-fix findings answered, the second look at 96c05b02 found it
ready). Merged to main. Next: the engine's use
(the local chunk index, upload and download by manifest in crates/core,
the requests in crates/remote, the simulated Hearth's section 21), and
what (k) left to them: crates/remote decodes a manifest into
`ManifestParts` with a wrong JSON type or unknown field as `invalid`
on the server's side of the test and `null` read as missing, and
ignores unknown fields in the server's answer; the engine keeps 21.8
step 0's state (a manifest that fails `validate` or does not match the
feed entry: download whole, use nothing of it, do not ask for that
etag's manifest again; no manifest request for an entry whose hash is
`null`); and
the measurements P1 and the rest of docs/sync.md 3.18 when both halves
exist.

## 2026-11-25: rulings R20 to R41 (contract changelog (f))

Docs only; nothing built here. The questions of
docs/contract-questions.md (Q1, M17), of the simulator's review and of
the server's review are answered in the Hearth repository:
docs/sync.md 3.17 (R20 to R41) and docs/sync-api.md, changelog
2026-11-25 (f), still version 1. docs/contract-questions.md has the
table. `CONTRACT` is not moved: the code and the simulated server do
not follow (f) yet. What follows for this repository, by crate, is in
the Hearth repository's docs/todo.md ("build, engine", "build,
simulator", "build, model"). The ones that touch a guarantee first:
R22 (a changed epoch resyncs a mount without its base or its ids; an
answer that cannot be true; no deletion from a 404), R27 (I3 judged
against the synced tree), R24 (I2's window), R21 (ignored names left
out of both trees; no folder delete over what is not held as synced).

## 2026-11-25: the simulator (sync-sim)

Done:

- `crates/sim`: the real engine run against a simulated disk (the name
  rules of ext4, APFS, HFS+, NTFS and FAT; file ids reused on ext4;
  journal-like durability with power cuts and torn writes; disk faults),
  a simulated Hearth from docs/sync-api.md alone (contract (c)), a
  network with faults at numbered requests, per-device clocks, several
  devices and a web user. Crashes, power cuts, store cuts and a deleted
  database at numbered points. Judged after every step by the engine's
  guarantee functions, by checks of the world (each settled disk against
  Hearth, quiet after settling) and, with the feature `model`, by the
  reference model's checkers; the scenario text is the model's format.
  Failures shrink, are archived (crates/sim/seeds) and replay exactly.
- 120 named scenarios (the Nextcloud desktop client's test classes and
  known failures) and the names corpus on every volume kind; the quick,
  merge and nightly sets; the mutation tool (tools/mutants.py, seven
  broken engines); CI (Forgejo: tests and the quick set; the build copy:
  eight nightly shards).
- Tests on ae4c094: unit 8, archive 1, corpus 1 (126 scenarios, 34,453
  engine steps, 16 known failures each tied to a finding), determinism 2;
  clippy and fmt clean.
- Found: E1 to E9 (docs/sim-findings.md); E2, E3, E4 fixed in ae4c094.
  Quick set on ae4c094: 200 seeds, 303,274 engine steps, 106 failed, not
  yet triaged.

Not done or not proven:

- The quick set's failures are not triaged; it does not gate CI yet.
- The mutation check has not been run on ae4c094.
- No long campaign yet (the nightly shards wait for the build copy).
- The shared request scripts that keep the simulated Hearth equal to the
  Go server (sync-api.md 17) are not written.
- Not simulated: overlapping mounts, external storage, end-to-end
  folders, selective sync, names that are not UTF-8, path length limits
  (docs/sim.md).

Next: triage the quick set; run tools/mutants.py; longer campaigns.

## 2026-11-25: the model follows the rulings (sync-model, branch model-rulings, not merged)

Done (crates/model): R1 (mass change counts deletes and overwrites, per
side and mount, against the synced tree), R3 (device label), R4 (device
trees kept by names on disk; the keeper rule; the `name_clash` truth),
R6 (a left mount's folder stays, unsynced, listed `no_longer_shared`),
R7 (Unicode 18.0.0 named and tested), R8 (moved out of a deleted
folder survives), R10 (only the name stays behind; I8 maps through
`other_name:<Hearth path>`), R14 (engine names compared as the volume
compares), R16 (the default ignore list; ignored names outside every
comparison and never listed; a folder kept for ignored files listed
once), R17 (holding covers `.hearthsync/tmp` and `*.hearthtmp`, in
docs/model-needs.md), R18 (refused moves undone, listed only when they
cannot go back). Also: a read-only copy is uploaded when the person may
create; no conflict copies of an item kept local by a refused name.

Tests: 21 unit, 66 decision-table (rulings included), 18 mutants (all
caught), fmt and clippy clean. Not clean: the property run (see
docs/model.md, "Open findings"), including the CI default seeds.

Waiting: a reviewer's reading before merge (AGENTS.md, "How the sync
work is done"); M17 (engine names against the ignore list; renames into
or out of ignored names).
## 2026-11-25: block-level transfer designed (contract section 21)

Docs only; nothing built here. Decided in the Hearth repository:
docs/sync.md 3.18 (the study, the reasons, the measurements, who builds
what) and docs/sync-api.md section 21 (changelog 2026-11-25 (e), still
version 1, feature `blocks`). For this repository it means, after the
server's upload sessions are live: a new crate `crates/chunk` (the
chunker `cdc1`, which must reproduce Hearth's
docs/sync-blocks/vectors.json; no chunking library), upload and
download by manifest in the core and the HTTP crate, and the simulated
Hearth's section 21. The reference model does not change. `CONTRACT`
moves to a commit holding (e) when that code begins.

## 2026-11-24, night: the core follows the rulings (sync-core)

The engine is in line with docs/sync.md 3.17 and contract 2026-11-24 (c)
(`CONTRACT`: 5a7281a). Per ruling:

- R18: a local move the rights refuse (inside, out of or into a read-only
  mount, or a late 403) is undone on the device and not listed; listed
  `read_only_move` only if it cannot go back.
- R19: an unknown hash on Hearth is not a difference (I8's check and the
  planner use the verified etag and size); a hash that arrives and
  differs makes a download, never an upload.
- R8: an item moved out of a folder the other side deleted survives at
  its new place (its base, and that of what is below it, is forgotten, so
  it is copied to the side it is gone from); a direct delete against a
  move stays cell D.
- R10: a name this device cannot hold leaves only the name behind
  (listed `other_name`); content and a folder's contents keep syncing.
- R4: of two local names one in NFC, the synced one, else the NFC one,
  else the first by bytes syncs. R7: simple folding without a second
  normalisation; the Unicode version named in docs/decisions.md.
- R3: the device label (`device` when nothing is left). R16: the exact
  default ignore list; ignored items are a count (`Observation::ignored`),
  never problems. R14, R17: the engine's names compared as the volume
  compares; a temp file no operation names goes to the holding area,
  never unlinked; a replaced file is never removed before it is examined.
- R1: the mass-change guard counts plain overwrites and deletes of files
  against the mount's synced files; conflict-copy replaces do not count.
- R5: `Engine::confirm_replaced_root` (a new root with no history). R6:
  a mount that returns syncs again by content; `Engine::keep_in_my_files`;
  a folder shut out holds its name (others are the clash). R9: listed
  `read_only_edit`. R12: short of space, proven entries are emptied
  before their days. R15: the circle-breaking parking name is now one of
  the engine's own temp names, followed by the scanner. R2, R11, R13: as
  built.
- Found by the 20,000-case runs and fixed, with a named regression: a
  deleted folder kept for ever by the base of a child whose move back is
  listed (bases of children gone from both sides are now forgotten).
- Tests: 120 in the core (12 for the rulings in tests/rulings.rs), the
  store's 8 and its crash test. Both random-run properties passed 20,000
  cases each after the last fix, and a second independent 20,000 each.
- Not done: a test of R6's returning mount (the test kit's Hearth has one
  mount); the client's display of the ignored count.

## 2026-11-24, night: rulings on M1 to M16 and the judges' disagreements

Docs only. Decided in Hearth's docs/sync.md 3.17 (R1 to R19); the table
of who changes is in docs/contract-questions.md, "Rulings". Next, in
code: the engine (R8, R10, R16, R18, R19), the model (R1, R4, R8, R10,
R16), the simulator (R10, R16, R17); then `CONTRACT` moves to the
contract's entry (c).

## 2026-11-24, later: CI findings fixed, contract (b) followed (sync-core)

- The build copy's CI (2,048 cases) found two faults in the
  case-insensitive property test, and local runs of 20,000 cases found
  four more. Fixed at the root, each with a named regression test in
  crates/core/src/tests/props.rs: a folder read where names pass between
  nodes (a store constraint error: moving nodes now let go of their names
  first); a folder Hearth deleted around a listed item (it now stays with
  the item); a circle of waits through folders not yet on disk (broken by
  a parking name); a folder deleted on disk that Hearth moved onto a name
  the disk gave another folder (Hearth's keeps the name, the other steps
  aside).
- The engine follows contract 2026-11-24 (b), commit a0e967e: move
  markers for entries gone with a folder, the amended rule 6, `rootSize`.
- Property cases: the nightly workflow runs 200,000 per property; CI on
  every push 2,048; here the case-insensitive and the case-sensitive
  random-run properties passed 20,000 cases each, clean, after the last
  fix (the runs before it found the faults above at 627, 2,990, 13,105
  and 17,088 cases).
## 2026-11-24: documentation catch-up (docs only)

- README: the status and "What exists" now name the reference model and
  say which crates are still placeholders; `ci/cargo.sh`'s settings and
  the random tests' settings listed.
- AGENTS.md: the standing rule (README, AGENTS.md and the roadmap in
  every merge; the roadmap is the Hearth repository's), helpers'
  worktrees and small rebased merges, the mirror run by the coordinator
  only, scratch on disk.
- Seen, not changed: `CONTRACT` pins the contract before its changelog
  entry "2026-11-24 (b)" (the answers to Q1 to Q6); `ci/cargo.sh` does
  not pass `MODEL_SEEDS` and `MODEL_FIRST_SEED` into its container.

## 2026-11-24: the reference model and the checkers (sync-model)

Done:

- `crates/model`, written from docs/sync.md and docs/sync-api.md only
  (and docs/observation.md for what can be seen); it depends on no crate
  of the workspace. Name rules of Hearth and of each volume, conflict
  copy names; the decision table of sync.md 3.5 as a three-way merge
  (`reconcile`); one checker per guarantee I1 to I13 and the mass-change
  guard, over a trace of observations; the settled outcome, exact where
  the plan fixes it and as a set of allowed outcomes where the order of
  devices is free; a seeded scenario generator weighted toward the nasty
  cases, the names corpus of sync.md 7.7, a plain-text scenario format
  and a shrinker.
- docs/model.md (the rules in prose, the allowed-outcome sets, the
  scenario format, how to add a guarantee), docs/model-needs.md (what a
  runner must observe, and how to fill it from docs/observation.md),
  questions M1 to M16 in docs/contract-questions.md, README section.
- Tests: 19 unit tests; 59 decision-table tests (one per cell, all 46
  cells reached); 18 mutant tests: a naive test sync broken on purpose
  in 17 ways (at least one per guarantee), each caught by the checker
  meant for it while the unbroken sync passes the same scenario; the
  property run of the naive sync, clean for seeds 0 to 999 (CI runs
  100). `cargo fmt`, `cargo clippy -- -D warnings` clean; no unsafe.

Half done:

- Seeds 1000 to 3999 still show six rare cases, listed with their
  scripts in docs/model.md, "Open findings". Not yet settled whether
  the test stand-in, the merge or a checker is at fault in each.

Next:

- The simulator (`sync-sim`) maps the engine's observation to
  `hearth_sync_model::trace::Trace` (docs/model-needs.md) and runs the
  generated scenarios against the engine, calling `check::check_trace`.
- The open findings; answers to M1 to M16.

## 2026-11-24: step 1, the core and the store (sync-core)

Done:

- `crates/store`: SQLite state database (schema 1, forward-only
  migrations, WAL, `synchronous=FULL`, full fsync on Apple systems),
  behind the core's `Store` interface; same contract as the in-memory
  `MemStore` (conformance suite, random batches compared with it, failures
  injected at every write point, a killed writer process leaving only
  whole batches).
- `crates/core`: the engine as a deterministic state machine stepped by
  its host; every outside thing behind a trait (`Fs`, `Remote` with the
  contract's requests and conditions as types, `Clock`, `Random`,
  `Scheduler`); the feed client of contract 6.6 (rules 1 to 7, listings,
  cursor expiry by reason, epoch and instance changes); scanning with
  rename and move detection by file id; hashing at rest; the decision
  table as data and the planner; the executor with resumable downloads
  (ranges, temp files, hash check, swap that keeps the replaced file) and
  upload sessions (chunk hashes, second hash while reading, repeatable
  finish); conflict copies; the holding area with its 7 days; selective
  sync and ignore rules; the root marker, mass-change and server identity
  guards; error classes and backoff; recovery after a crash; the
  observation interface and the guarantees as functions; the photo
  uploader's shapes.
- Tests (all green, `cargo clippy -- -D warnings` clean): 102 in the core
  (every cell of the files and folders tables end to end by name, the
  creations, rights, names from the corpus, guards, the holding area,
  cursor expiry and restored servers, lost answers, corrupted downloads,
  a crash between every two steps of a scenario, a store failure at each
  of 60 write points, a deleted database, the same seed giving the same
  run, the store contract, and property tests: random changes on both
  sides on a case-sensitive and a case-insensitive volume with random
  crashes, a replayed feed, names over the corpus' alphabet); 8 for the
  SQLite store against the same contract and random batches compared
  with the in-memory store; a killed-writer crash test; the budgets
  benchmark (docs/performance.md). Property cases run locally: 1,024 per
  property; the nightly workflow runs 200,000.
- The random tests found, and the code now handles: a resync listing
  that removed what its last page delivered; swapped names waiting on
  each other (now untangled through a parking name); a move into a name
  whose holder Hearth itself moved there; folder moves whose children
  were renamed at the same time; and a gap in the contract's feed rules
  (docs/contract-questions.md Q6).

Not done in step 1 (by the plan's split or the brief):

- The real file system (`crates/fs`), HTTP (`crates/remote`), the CLI, the
  simulator (`crates/sim`) and the reference model (`crates/model`) are
  other helpers' work.
- Exec bit and mtime-only changes are not synced; folder size prompts are
  not asked (docs/contract-questions.md Q4, Q5).
- Moves between mounts are done as delete and create, not as the
  server's id-keeping move.
- Parallel transfers: one operation step at a time; the host may later run
  steps of different operations side by side.
- The holding area is not trimmed early when the disk runs short.

Next: sync-sim drives the core through `Env` and `Engine::step`
(docs/observation.md); sync-model checks the guarantees over traces.

## 2026-12-06: closing state

The engine head c8b8f92 ends the fix rounds of 2026-12-05 and 2026-12-06.

- Hearth is the source of truth (R55/R56): the device follows Hearth's own
  changes to synced content; only outside storage without versions or trash
  keeps the computer's trash; unsynced work stays protected.
- Fixed from the simulator's fresh seeds 23200-24399: an approval given before
  an admin restore no longer applies after it; a swap retried for ever; another
  download's temporary file removed early; ended listings that stayed; a new
  file moved during its upload; a folder making sent after a rename to a refused
  name; three local moves that traded places and ended Stuck; a window put-back
  that made conflict copies of a download's own bytes.
- Proof on c8b8f92: GitHub run 47657084017 (Linux, macOS, Windows); fmt,
  clippy, core 1143, fs (ext4), store at 2000 seeds, properties at 20000 cases on
  two seeds, rc20 and circles_deep at 150000 cases (logs in .work/gwin-*.log).

Known issues, not fixed: a file renamed out of a refused folder comes back as a
second file; a removal cycles on a disk that never lets a temporary file go; a
new file moved just before a stop in an upload session; fresh seeds 23466, 23499
and 23567; the file-system probe has no btrfs facts. Mutation testing was last
run in full at 539b9ac.
