# The model, eleventh review: 3c02761..9dd6134 (2026-12-05)

Branch review-model11, at the model's 9dd6134. Scope: `git diff
3c02761 9dd6134` (28 files, about 8,200 lines): the tenth review's
fixes, the proof seeds' causes C1 to C13, the merged mass-change guard
(crates/model/src/check/guard.rs), M9 (R19, a hash-null download), the
measured name keys, the 3.5 adopt check, and the eight seeds fixed in the
range. Judged against the plan (Hearth docs/sync.md: 3.5, 3.8, 3.11,
3.17 R1, R7, R19, R27 and the lead's rulings of 2026-12-05 as
docs/model.md quotes them) and the contract at the `CONTRACT` pin
(5a7281a). The engine's planner was not opened.

The view below was formed before reading the tenth review
(docs/reviews/2026-12-05-model-delta-3.md); its findings are checked at
the end.

Every claim has a run. Logs are in the worktree's `.work/logs` (not in
the commit; the exact command is each log's first line). The probes are
ignored tests in crates/model/tests/review11_guard.rs,
review11_hash.rs and review11_names.rs; each fails at 9dd6134 for its
finding's own reason, and each has a `review11_holds_*` twin or control
that passes (not ignored). All of them: `.work/logs/probes-6.log`.

## Summary

| # | Severity | Kind | What |
| --- | --- | --- | --- |
| 1 | Must fix | false green | R1: a count starts again when Hearth moves the mount (counts keyed by the mount's place) |
| 2 | Must fix | false green | R1's line (ruling (a)): the person's moves out of a mount stay in the line, so a removal of most of what is left passes unasked |
| 3 | Must fix | false green | I4/I5: any content at the path of a hash-null entry passes, a half-written download with no fault in flight among them |
| 4 | Should fix | false red | the adopt check takes any changes or tree answer as news of all of Hearth; the feed is per mount and paged |
| 5 | Should fix | false red | R1's line (ruling (b)): a count's departed item whose name holds a new file is taken as still there |
| 6 | Should fix | wrong table | NTFS keys: letters outside the basic plane are joined; NTFS's table is per UTF-16 unit |
| 7 | Should fix | false red | the device's own download (seed 21844's ruling) is refused for any content the engine once swapped aside |
| 8 | Must fix | false red, older than the range | the new span 54000 is red: seed 54821, a team folder the person deleted, brought back at the share's return, is not taken for the leftover at its second leave |
| 9 | Must fix | false red | the new span 56000 is red: seed 57715, a file moved out (R8) of a folder an offline device deleted, by a spelling the FAT volume holds as its own, is taken as deleted (I7) |
| 10 to 15 | Notes | | the authors' weak points as found; one function for stand-in and checker; mutants |

No blocking finding.

## Findings

### 1. Must fix, false green: a count starts again when Hearth moves the mount

crates/model/src/check/guard.rs:250 (`Loss::key`, the count's key
`(side, mount)` with the mount by its place) and :2048
(`MountPlaces::of`, places read from Hearth's tree at each step). R1
counts "per mount and per side"; the lead on case e2: "a counted change
belongs to the mount the file is in when the change is CARRIED OUT". A
mount Hearth moves is the same mount. The guard keys its counts, its
`last_change` (quiet day) and its flags by the mount's present place, so
the count of `Team` is not the count of `x` after `admin mount-move
"Team" "x"`.

    share Team, 200 files, synced
    web removes 40 (carried out, no question: under 50)
    admin mount-move "Team" "x"; settled
    web removes 40 more in x

80 removals against (120 to stay + the count's own 40 departed) / 4 =
40, and above 50: a question is due before the 51st. The stand-in asks
none (it counts by the same key), and the checker reports nothing. The
same 80 removals with no move between them are reported.

The authors list this ("a count open across a mount move starts
again"). It is a false green of the one stop R52 left before a mass
change reaches a disk; a mount move is an ordinary admin act. Key the
count by the mount's identity (its root entry, which `MountPlaces`
already holds) and read the place from it at each step.

Probe `review11_finding_1_a_count_runs_on_across_a_mount_move`; twin
`review11_holds_finding_1_without_the_move_the_same_removals_are_reported`.
Logs: probes-1.log, probes-4.log.

### 2. Must fix, false green: the person's moves out of a mount stay in its line

crates/model/src/check/guard.rs:1980 (`line_total`). The lead's ruling
(a): "Files that the same plan moves OUT of the mount are not files that
are to stay: they are out of the denominator from the moment the device
knows of the move (it has heard it), carried out or not." `line_total`
takes out only entries whose place in the device's view of Hearth
(`remote_view`) is in another mount, so a move the person made on the
disk counts as staying until the engine has carried it out, and
removals go before moves (3.7).

    home M, 400 files, synced
    offline: the person moves 300 of them into the share Team,
             and deletes 60 of the 100 left in M
    online

On Hearth's side of home, 60 removals against the 100 to stay: past 50
and a quarter. The line is the 400 of the synced tree; 60 is under 100
and nothing is asked. The stand-in asks nothing either, and the checker
is silent. A device that also deleted the 100 (malware renaming and
deleting) would pass up to 100 removals of a mount of 100 unasked.

The authors list this ("the disk side's moves out of a mount are not
taken out of the line"). The device knows of its person's moves from its
own scan; the device's view of its disk (`local_view`) gives them.

Probe `review11_finding_2_the_persons_moves_out_of_a_mount_leave_its_line`.
Logs: probes-1.log, probes-4.log.

### 3. Must fix, false green: any content at a hash-null entry's path passes I4/I5

crates/model/src/check.rs:4485 (`downloaded_while_hash_unknown`) and
its use in `check_i4_i5` (:4573); with :4433
(`agreed_while_hash_unknown`) for I8 and the row. The lead's ruling on
22798 is of bytes altered in flight: a hash-null download is verified by
size and etag, so altered bytes of the same size may be placed. The
exemption asks nothing of where the bytes came from: any content
nobody saved, at the path of an entry whose hash Hearth does not know,
passes I4 and I5, with no `corrupt` fault anywhere in the run. A torn
(half-written) download fails the size check in any engine that keeps
R19, and I4 forbids it at the real name whatever the hash.

    web mkdir F; settled; admin backend-retype F c1 (Hearth: hash null)
    Lap downloads F; settled
    wrong run: F on the disk and its row hold c1-half-written

Nothing is reported. The same torn file of a file the web made (hash
known) is reported (I4). Ask for an alteration in flight on that device
(a `corrupt` fault since the last settled point, as I5's choice of
guarantee already reads it), or for a download of that entry whose
answer brought the bytes; otherwise judge I4 as for any file.

Probe `review11_finding_3_a_torn_download_of_a_hash_null_file_is_reported`;
control `review11_holds_finding_3_a_torn_download_hash_known_is_reported`.
Logs: probes-2.log, probes-4.log.

The rest of M9 held: the person's edit of a hash-null file, recorded
as synced and never sent, is reported, by the exact outcome (I7: Hearth
to hold the edit) and I1, though R27's row check and I8 both take any
content as Hearth's for such an entry
(`review11_holds_an_edit_of_a_hash_null_file_recorded_unsent_is_reported`,
probes-3.log). It rests on the exact outcome alone: in a window the
exact outcome sets aside (a crossing at a denied place, finding 7 of the
tenth review), only I1 is left, and I1 holds only while no later write
reaches the entry.

### 4. Should fix, false red: the adopt check hears all of Hearth from one answer

crates/model/src/check.rs:7364 (`check_equal_adopted`). The check takes
the device's last changes or tree answer as news of every path of
Hearth (`told = trace.steps[at].after.server.tree`). The contract's
feed is per mount and paged: `GET /sync/changes?mount=<mount
id>&cursor=...&limit=<n>` (sync-api 6.3, `mount` required) and
`/sync/tree?mount=...&page=...` (6.4), and the trace's
`RequestKind::Changes` names neither the mount nor the page.

    share Team; offline: the person makes Team/n.txt c9,
    and the web makes Team/n.txt c9
    online: the engine reads one feed (home's), sends its new file
    (refused 409, the create's condition), reads Team's, adopts

Legal (no bytes lost or replaced, the 409 is the contract's own answer
to a create where a file stands); reported as I11 ("c9 uploaded again,
which Hearth held there as the device had heard"). Any engine that reads
its mounts' feeds one after another can meet it. Name the mount (and the page's end) in the trace's read, or
hear a path only from the answer of the mount that holds it.

Probe `review11_finding_4_an_upload_before_its_mounts_feed_is_read_is_no_finding`.
Logs: probes-2.log, probes-4.log.

### 5. Should fix, false red: a departed item whose name holds a new file

crates/model/src/check/guard.rs:2000 (`line_total`'s `departed`). The
lead's ruling (b) adds "this count's own items that have already left".
They are found by the path a loss first named them at
(`Items::path_of`) and counted only where no file stands at that path.
A new file at the old name (a new item, new content) hides the departed
one.

    home M, 400 files; the web removes 49 (no question: under 50)
    then, in one read: the web made 49 new files (new contents) at
    those 49 names and removed 52 more

The count is 101; the line 400 to stay + 49 departed = 449, a quarter
112: no question is due. The model takes 400 (a quarter 100) and
reports an engine that asks nothing ("101 files ... (400 files to
stay)"). The stand-in asks, because it reads its line by the same
function. Count the departed by item (whether the item is still in the
synced tree), not by the path.

Probe `review11_finding_5_a_departed_item_whose_name_holds_a_new_file_stays_departed`.
Logs: probes-3.log, probes-4.log.

### 6. Should fix: NTFS keys join letters outside the basic plane

crates/model/src/name.rs:354 (`upcase`). The lead's ruling: "NTFS
compares names through its upcase table, a per-UTF-16-unit simple
uppercase mapping". `upcase` maps a character to its uppercase where
that has "as many units": a letter outside the basic plane is two
surrogate units, which a per-unit table maps to themselves, but `upcase`
maps it (both are two units). So `𐐨`/`𐐀` (Deseret) and `𐓘`/`𐒰` (Osage)
are one name on the model's NTFS and two on the disk. A smaller second
kind, not probed: letters that Unicode gave an uppercase after the table
Windows writes at format time (Georgian Mkhedruli `ა` and Mtavruli `Ა`,
Unicode 11; Cherokee small letters, Unicode 8) are joined by Unicode 18
and kept apart by the volume. The corpus (crates/model/src/corpus.rs)
has no such names, so no generated run meets this today; a scene that
does would make the model's merge ask the disk for one name where it
holds two. The measured pairs (`volume_keys_agree_with_the_real_disks`)
are all in the basic plane. Map only characters of one unit, and name
the table's Unicode version (or measure these pairs).

Probe `review11_finding_6_ntfs_keeps_letters_outside_the_basic_plane_apart`.
Logs: probes-2.log, probes-4.log.

### 7. Should fix, false red: the device's own download refused after another file's swap

crates/model/src/check.rs:4218 and :4237 (`EngineWritten::aside`). The
tenth review's finding 9 was closed by remembering each content the
engine moved from the disk into its temporary place, keyed by (device,
content), and never forgetting it. The ruling on seed 21844 is of
"content the device ITSELF downloaded and wrote in this run". After one
swap of any file holding `c0` (a replace of `z`, its old `c0` held in
the temporary place for the compare, 3.7), no later download of `c0` to
any other path is the device's own.

    web makes z c0; settled; web edits z to c5 (the swap takes c0 aside)
    web makes n2.pdf c0; the disk denies n2.pdf; Old downloads it
    through its temporary place and records its row (as seed_21844)

Reported: I3, "the device's file at that path holds it: false (the disk
refuses to read it)". Without the earlier swap the same run passes. Key
the mark by the place it was taken from (and drop it when the content
leaves the temporary place), not by the content alone.

Probe `review11_finding_7_a_download_is_the_devices_own_after_another_files_swap`;
control `review11_holds_finding_7_without_the_swap_the_download_is_the_devices_own`.
Log: probes-4.log.

### 8. Must fix, false red (older than the range): seed 54821 of the new span

crates/model/src/listing.rs:870 (`removed_before_leaving`, set when the
device is told a mount left after its person removed the mount's
folder) and :1389 (`History::departed_folder`, which refuses a leftover
when such a removal is older than the leave). The record is never ended
when the folder comes back, so a later leave of the same mount finds the
old removal and calls the leftover untrue.

The span 54000-55999 (release, `MODEL_REQUIRE_CELLS=1`, all 40 cells
reached) fails on seed 54821, shrunk by the run to:

    device "Phone-1" hfsplus; team folder Team (perms 1), synced
    "Phone-1" delete "Team"
    admin share-leave "Team"; admin share-arrive "Team"
    admin share-leave "Team"; settle

At the return the stand-in brings the (empty) team folder down; at the
second leave it keeps it and lists it `no_longer_shared` once, as R6
says. The checker reports I10 ("a listing reason the documents give,
true of this item"). The step-by-step state is in probe-54821.log. Older
than the range (the record came in 3f639c7), met now because the span is
new. A false red, but the proof's gate is red until it is fixed: end the
record when the device's synced tree holds the mount's root again.

Probe `review11_finding_8_seed_54821_a_team_folder_deleted_then_left_twice`.
Logs: span54000-9dd6134.log, probe-54821.log, probes-6.log.

### 9. Must fix, false red: seed 57715 of the new span

The span 56000-57999 (release, `MODEL_REQUIRE_CELLS=1`, all 40 cells
reached) fails on seed 57715, shrunk by the run to:

    devices Lap (fat), Desk (ntfs), Phone-1 (ext4)
    the web makes d11/n2/.../n8; Phone-1 renames d11 to d12
    the web makes d12/n2/.../n8/Report.pdf c10; Desk goes offline
    Lap renames d12/n2/.../n8/report.pdf (its volume's spelling of
    Report.pdf) to report.pdf
    Desk's person deletes d12/n2/n3, which on Desk still holds the file
    settle

By R8 the file moved out of the folder the other side deleted survives
where Lap put it. The stand-in's run ends with `report.pdf` (c10) at the
root on Hearth and on all three disks, and `d12/n2/n3` gone. The
checker reports I7: "expected content c10 gone: a person replaced or
deleted it after seeing it; found it is on Hearth again". It takes
Desk's delete of the folder for a delete of the file. Which part of the
I7 "gone" rule misses R8 here (the rename by another spelling on FAT,
the depth, or the offline device) was not narrowed: the probe prints
the end state. As with finding 8, the proof's gate stays red until it is
fixed.

Probe `review11_finding_9_seed_57715_a_file_moved_out_while_an_offline_device_deleted_its_folder`.
Logs: span56000-9dd6134.log, probe-57715.log, probes-6.log.

## Notes

10. The authors' own list of the guard's weak points, as found:
   - "the other side's removals stay in the line within a run": not
     met. 300 of 400 removed by the person (asked, confirmed) and 60
     by the web in the same run: the disk's 60 are reported when the
     question names only Hearth's side
     (`review11_holds_the_other_sides_approved_removals_leave_the_line`,
     `review11_holds_a_question_for_one_side_leaves_the_other_sides_line_lower`).
   - "an unapproved count whose planned removals wait is invisible": not
     met in this form. 85 of 160 heard in one read, 40 removed unasked,
     the machine asleep 25 hours with 45 waiting, then the 45: reported
     (`review11_holds_a_count_with_removals_waiting_never_runs_out`).
     Other shapes (a count with an approval pending elsewhere, removals
     that wait on a file in use) were not built.
   - "R1 counts keyed by the mount's place": finding 1.
   - "the disk side's moves out of a mount": finding 2.
   - "heard_kept has no fail-first test": see note 11 (mutant).
   - "overtaking checks only approved-replace items": no wrong run
     found; a removal that overtakes an approved removal is the same
     change, and a replace that overtakes an approved removal is not
     the content shown, which `approved_loss` refuses.
11. The stand-in and the checker share the guard's arithmetic
   (`line_total`, `files_changed_at`, `MountPlaces`; docs/model.md says
   so: "so that the two judges cannot part"). Findings 1, 2 and 5 are
   each invisible to every stand-in-built test for that reason: the
   stand-in asks exactly where the checker expects, and a wrong line
   makes both wrong together. The guard's tests (tests/mass_guard.rs)
   assert the stand-in's question and take it out; none builds the line
   from the rulings' words independently. A small table of hand-counted
   lines (scene, side, mount, to stay, departed, pending, line) checked
   against `line_total` would be the independent judge here.
12. The exact outcome by entry identity (`entries_misplaced`,
    crates/model/src/outcome.rs) runs only when the path comparison is
    clean and skips an entry Hearth no longer has (the authors' note).
    So an engine that sends a person's rename as a delete and a new
    upload (a new entry at the right path, same content) is not caught
    there. Read only, not run; whether another checker catches it (the
    write conditions, I3) was not tried.
13. Mutants (each a copy of 9dd6134 with one exact replacement,
    `.work/mut/mutants.py`; the release suites but properties and replay:
    lib, decision_table, mass_guard, mutants, proof_seeds, regressions,
    review9, review10_*, rulings; one log each, `.work/logs/mut-<name>.log`).
    No test notices:
    - `heard-kept-never` (`ApprovalWatch::heard_kept` always false: an
      approval never ends by the device hearing its change went away;
      the authors' own note, confirmed);
    - `adopt-any-entry` (the adopt check without "under the same entry
      still") and `adopt-hearth-now-unchecked` (without "Hearth holds it
      now"): only `sim_22768` tests the check, and it meets neither;
    - `hash-never-known-again` (an entry's hash stays unknown after a
      write through the API gives it one): R19's "held to Hearth's bytes
      once known" has no test;
    - `apfs-no-nfc-after-fold` (APFS keys without the second NFC): no
      pair in the tests needs it;
    - the tenth review's `known-any-place` (its note 15) is still noticed
      by nothing.
    Noticed: `line-departed-zero`, `line-pending-zero`,
    `line-moves-out-ignored`, `of-row-by-path`,
    `quiet-approval-never-ends`, `denied-retry-off`, `taken-back-off`,
    `written-aside-ignored`, `written-db-kept`; and of the tenth review's
    note 15, `no-strip-in-copy-of` (now by the unit test
    `a_copy_of_a_copy_is_a_copy_of_the_original`) and
    `i9-person-names-every-rename` (still only by
    `review9_finding_5_*`, a review probe made a test).
    `left-here-removals-ignored` no longer applies (its code changed).
14. The regressions that are hand-edited copies of the test device's
    runs (the authors' note): the probes here are built the same way
    (trace surgery on the stand-in's runs), and every one has a control
    that is the stand-in's run unedited or edited one way less, which
    passes.
15. `taken_back` (the tenth review's finding 8) compares a folder by
    kind only (`a.hash() == b.hash()` is `None == None`): a refused
    folder move "taken back" by a different folder at the old place
    passes. Read only, not run.

## The tenth review's findings

Checked after the view above was formed. Each of the tenth review's
finding tests is now an ordinary (not ignored) test of
review10_mounts/readings/refuse/rights, and all pass at 9dd6134 in the
debug and the release suites (debug-9dd6134.log, release-9dd6134.log).

| Tenth review | State at 9dd6134 |
| --- | --- |
| 1, another mount's old place lends its known names (blocking) | closed (`review10_readings_finding_1_*` passes) |
| 2, a home folder at a mount's old place read as made again | closed (`review10_readings_finding_2_*`) |
| 3, an entry in an unheld folder taken away with its rows dropped | closed (`review10_readings_finding_3_*`, `review10_mounts_finding_2_*`) |
| 4, case (b) through the share's folder and back | closed (`review10_mounts_finding_1_*`, both forms) |
| 5, a never-synced file takes a copy's name | closed (`review10_mounts_finding_3_*`) |
| 6, a crossing at one share's edge ends every mount's exact check | closed (`review10_rights_finding_3_*`): crossings now set aside only the places they join (`SetAside::crossed_by`) |
| 7, one `admin refuse` ends the exact outcome for the run | closed (`review10_refuse_finding_*` and the new `review10_refuse_every_lasting_step_*`); the exact outcome keeps a refused, denied or in-use place aside by its place |
| 8, a 403 write the person took back still owed (false red) | closed (`review10_rights_finding_2_*`; `taken_back`); see note 14 |
| 9, the device's own write wider than the ruling | closed for both runs (`review10_rights_finding_6_*`); the fix is too wide the other way (finding 7 here) |
| notes 12, 15 | 12 closed by the lead's ruling (`review10_mounts_note_12_*`); 15's mutants re-run here (note 13) |
| note 13 | unchanged: the unfinished probes (`review10_rights_finding_5_*` twice, `_finding_7_*`, two `show_*`, one `holds_*`) still fail and stay ignored (probes-2.log) |
| note 14 (docs) | the words it quoted ("that had known children") are gone from docs/model.md (grep) |

## What ran

All at 9dd6134 unless said; heavy work on syncrun (bench_FIRST=1), the
x86 machine refusing for disk or full.

- Debug suites (`cargo test -p hearth-sync-model --locked
  --no-fail-fast`): lib 113, decision_table 92, mass_guard 21, mutants
  60, proof_seeds 16, properties 2, regressions 689, replay 1,
  review10_mounts 13, review10_readings 13, review10_refuse 5,
  review10_rights 17 (8 ignored), review9 39, rulings 34: 1,115 passing
  (debug-9dd6134.log; mass_guard alone 30 minutes in debug).
- Release suites (the same with `--release`): the same counts, all
  passing (release-9dd6134.log).
- Clippy (`--all-targets -D warnings`) and `cargo fmt --all --check`:
  clean at 9dd6134 (clippy-fmt-9dd6134.log) and on this branch with
  the probes (branch-clippy-2.log, branch-fmt-2.log).
- Property spans (release, `MODEL_SEEDS=2000 MODEL_REPORT_EVERY=1
  MODEL_REQUIRE_CELLS=1`, `naive_sync_satisfies_every_checker`), seeds
  not run before (the proof of record ran 0 to 53999):
  - 54000-55999: red, seed 54821 (finding 8); 40 of 40 cells
    (span54000-9dd6134.log);
  - 56000-57999: red, seed 57715 (finding 9); 40 of 40 cells
    (span56000-9dd6134.log).
- The probes: probes-1 to probes-6 (probes-6.log is the final one: the
  9 finding probes fail, the 8 `holds` tests pass); probe-54821.log,
  probe-57715.log print the two seeds' runs step by step.
- 17 mutants (note 13).

## What was not checked

- Which part of the I7 "gone" rule misses R8 in seed 57715 (finding 9),
  and whether the fix of finding 8 should also end `roots_missing`.
- Findings 1 and 2 on the stand-in's side: the stand-in shares the
  checker's arithmetic, so a fix of the line moves both (note 11).
- The rest of the 3.5 adopt check's edge (a lost record mid-upload,
  answers lost), R19 with a hash becoming known for the same etag (the
  model has no event for the hashing job), APFS and NTFS pairs beyond
  the measured ones and finding 6.
- Note 12's identity check and note 15's folder comparison: read only.
- The debug suites with this branch's new `holds` tests (they ran in
  release, probes-6.log).
