# Answers to the review of the Windows layer (2026-12-15)

The review: docs/reviews/2026-12-15-windows.md (head 77f12fb). Each
finding with what was done and the test that proves it, or why not. The
fixes are commit 225a783 and the docs beside it; the proof runs are
named at the end.

## 1. A file that takes the person's name during the swap (blocking)

Fixed as asked (crates/fs/src/windows/swap.rs, `exchange`):

- `a` is opened first, with the scanners' wait, and the download is
  renamed to its swap name (step 1, with its own wait); only then is `b`
  opened, asking for deletion and sharing read and write but not
  deletion (`nt::Share::ReadWrite`). No wait falls inside the hold.
- `b` is held to the end of step 2 and closed just before step 3 (and
  before any undoing, whose removal of the link at `a`, the same file,
  would meet it). A failure to open `b` (a holder without shared
  deletion, `InUse`), a read-only `b`, or a failed link undo step 1:
  nothing moved.
- The one window left (the close to step 3, one call) is said in
  swap.rs at the close and in docs/core-design.md, "The swap on
  Windows", beside what Linux gives.
- Regression tests (windows::tests), with a test-only act at step 2
  (`swap::PAUSE`, set per thread, compiled into the test build only):
  `finding_1_a_save_that_renames_the_persons_file_away_during_the_swap_is_refused`
  (the rename of `b` to a backup name is refused, the swap completes,
  nothing lost), `finding_1_a_file_renamed_onto_the_persons_name_during_the_swap_is_refused`
  (std's POSIX rename of P onto `b` is refused; P stays at its own name,
  O at `a`, N at `b`), and
  `finding_1_a_program_that_holds_the_file_sharing_deletion_may_still_write_it_during_the_swap`
  (a holder that shares deletion writes during the hold; its write lands
  in O, under the temporary name).

## 2. A repair that fails at the first call is never tried again

Fixed: `open_root` sets `repair_due` whenever it takes a root, and only a
repair that finished clears it; while it fails every call fails with it
(mod.rs's invariants say so). Test:
`finding_2_a_repair_that_fails_at_the_first_call_is_tried_again_at_the_next`
(a scanner holds the link at `a` without shared deletion: the first call
fails; released, the next call repairs before it answers).

## 3. The watcher frees what the system may still write into

Fixed: `impl Drop for State` calls `disarm` (cancel, then wait for the
read's end); `arm`'s SAFETY text points at it. Every way the state ends
(the loop's returns, an unwinding sink, a failure in `start` after
`arm`) now waits.

## 4. Overflow is not proved

Fixed: `changes_the_system_could_not_keep_are_told_as_lost_and_the_watch_goes_on`
replaces the old test. The sink blocks at the first hint while 4,000
long names are made, so the system's own buffer fills; the test asserts
`Overflow` is told and that a change made after it is hinted.

## 5. A downloaded file carries the temporary folder's permissions

Fixed (the first of the two ways asked): a download takes, before it
takes any name outside the temporary folder, the access list a file made
in its destination folder gets there (`nt::take_folders_inheritance`:
that folder's descriptor, `CreatePrivateObjectSecurityEx` with automatic
inheritance, the list set on the file). Done for a new file's rename out
of the temporary folder (`WindowsFs::rename_noreplace`) and for the swap
(before step 1). Test:
`finding_5_a_download_takes_the_permissions_of_the_folder_it_lands_in`
(a folder narrowed with inheritance cut; a new file and a replaced one
end with exactly the list of a file made there by hand).

## 6. Short (8.3) names reach other files

Fixed: a name that could be a short name (12 units at most, with a `~`)
is checked against the item's own long name (`nt::own_name`,
`FileNormalizedNameInformation`). Reaching an item only by its short
name, it is nothing to `stat` and to the walk through folders, `NotFound`
to a read or a write, and `NameNotHoldable` (listed) to `create`, `mkdir`
and a rename's target. A watcher record with a component that may be
short is read as long names by opening it; where that cannot be done
(the folder is gone), `Overflow` is told so everything is scanned. Test
on the runner with short names on for C: and D: (`fsutil 8dot3name set`
in the workflow): `finding_6_a_short_name_never_reaches_another_file`.
The watcher's reading of short names has no test: the system's records
carry short names only in cases a test cannot bring about at will (a
program that opened the item by its short name); the code path is the
same `own_name` the file layer's test proves.

## 7. Reach of deep paths, and two device names

- Deep paths: answered, not refused. Refusing a path whose Win32 form
  passes 260 units would leave Hearth's deep trees unsynced on Windows;
  the layer makes them and the text now says so and what the person
  meets (mod.rs's invariants, docs/client.md "crates/fs on Windows",
  docs/decisions.md 2026-12-15). Past the system's own 32,767 units the
  name is refused and listed, as measured.
- `CONIN$` and `CONOUT$` added to `DEVICES`, with the test
  (`names_win32_cannot_reach`).

## Notes taken up

- A read-only temporary file is removed (`FILE_DISPOSITION_IGNORE_READONLY_ATTRIBUTE`
  on every removal of the layer, which removes only the engine's own
  names and empty folders).
- The repair's "every call fails while it fails" is in mod.rs's text.
- A case-sensitive folder is in client.md.
- Not taken up: the refusal's words for Windows before 1809, and the
  probe's own scanner wait (an error, not a refusal, at set-up).

## Proof runs

- GitHub workflow `windows`, run 49494456983 (mirror branch
  ci-core-22b99170, branch head 22b9917): crates/fs 48 passed, 1
  ignored (the crash tests' child): every test named above passed, with
  short names on for C: and D: (the test printed `REPORT~1.TXT`,
  `AFOLDE~1`); the 500-swap reader test (8,031 looks, none missing or
  partial); the deep-path test (270 folders, 32,670 units, the next
  refused `NameNotHoldable`); probe 6, identity 30, core volume 35.
- The same with the lints run (the run after it; its short-name step's
  `query` had ended that step with an exit code and skipped the lints):
  see docs/progress.md.
- End to end on Windows with the same code: workflow `windows-e2e`, run
  49494457082 (docs/progress.md has what it did): passed.
