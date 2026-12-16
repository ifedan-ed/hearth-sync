# Answers to the review of E95 (branch engine-folder-keeps-name, 2026-12-16)

One by one, to docs/reviews/2026-12-16-engine-folder-keeps-name.md.

1. Fixed at the cause, which was older than this branch and only
   reached by it. A folder the disk refuses to list is listed "this
   folder cannot be read", and the read that succeeds takes the listing
   away, but only when this run's memory (`unread`) knew of the
   refusal. A start has no such memory, so after one the listing was
   ended by nothing but a plan of the folder's own. On main the folder
   in this scene has one (it steps aside); here it only waits for
   Hearth's file to leave its name, and Hearth's file, finding its
   holder listed, was listed against it: each for the other, for good.
   Now the read that succeeds ends the listing it finds, written by
   this run or an earlier one (`scan_folder`, `UNREADABLE_FOLDER`,
   crates/core/src/engine/scan.rs).
   Regression test:
   `e95_the_folder_listed_as_not_readable_before_a_start_is_read_and_keeps_the_name`
   (crates/core/src/tests/e95_folder_in_place_of_an_edited_file.rs),
   and the scene in the cut matrix (3). With the fix out, that test
   fails and 4 of the matrix's 7,914 call cuts do not end as uncut.

2. Fixed at the cause, which is the looks' and so on main too; this
   branch's scenes were the first to meet it. Since the review of the
   looks, an upload's and a download's look ask `at_name`, which lists
   the folder on volumes that may answer for another spelling. A
   transfer's step may make its own calls ahead of batches about other
   items, because those calls read and write nothing of them; a
   folder's listing reads every name in the folder, so a batch about
   another item there is something it depends on. The listing inside
   `at_name` now waits for every batch committed, whatever step asks
   (`outside_for_another`; crates/core/src/engine/exec/at_name.rs).
   The price is a flush before such a look when batches are pending,
   on APFS and NTFS only, until the disk layer's held-name call
   replaces the listing (Hearth's docs/todo.md has that line).
   Kept as asked: the scenario
   `regressions/e95-two-devices-put-folders-in-place-of-a-file-hearth-edited`
   with its `expect` lines (the folder at `g.txt` on Hearth; c2, c3
   and c4 held by Hearth); it passes here and fails I11 with the fix
   out, as do both cut matrices (the scene uncut on APFS).

3. Done: the reader's scene is the cut matrix's seventeenth, for good.
   On the copy's name: the engine already dates a copy made on Hearth
   by the file's own modification time (R11; `hearth_mtime_ns`), and
   takes the clock's now only where Hearth gives none (a date in 1970,
   E24). The test kit's `client_write` dates its files in 1970, which
   is why a run that made the copy an hour later named it otherwise.
   The scene gives Hearth's edit a real time, as Hearth's files have
   (`FakeRemote::client_write_at`, new), and every run names the copy
   as the uncut run does. The matrix still compares names whole.

4. Noted; the variant in a share without the right to delete is the
   cut matrix's sixteenth scene's ground (the ruling on seed 21452),
   though not with a full disk. Not added here.

5. A sentence added where the folder's half decides
   (`check_remote_target`): the holder is found there by Hearth's own
   name for the place, so there is no second name to compare.

6. Noted; nothing needed.

## Tests run

On the test machine: core 1,086 passed (6 ignored), the cut matrices
with the seventeenth scene among them; the named scenario passes with
the model; the whole set on the answered head is in docs/progress.md.
