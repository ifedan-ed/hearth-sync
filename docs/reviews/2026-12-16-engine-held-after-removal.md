# Review of E100 (branch engine-held-after-removal, 2026-12-16)

The second reader's findings on `git diff main...engine-held-after-removal`
(main e4cde5a, head 4b895ca): the block in `scan_folder`
(crates/core/src/engine/scan.rs, the E70 path), the regression tests
crates/core/src/tests/e100_moved_into_own_folder_at_a_removed_shares_place.rs,
docs/decisions.md and docs/progress.md. Read against the contract at the
`CONTRACT` pin (unchanged by the branch), the 13 guarantees and
AGENTS.md. The model (crates/model) was not opened.

Verdict: not approved. The block is right for the place it covers and
changes no outcome of the sets, but the same fault is reached by one of
the other places that drop a mount's pictures (finding 1), and the
decision understates what the block costs (finding 2). Notes 3 to 6 need
no answer.

## Runs at 4b895ca (the bench machine, the bench runner)

- `cargo fmt --all --check` clean; `cargo clippy --workspace
  --all-targets --locked -- -D warnings` and the same for `-p
  hearth-sync-sim --features model` clean.
- `cargo test -p hearth-sync-core`: 1,085 passed, 6 ignored (335 s), the
  cut matrices and both E100 tests among them.
- `cargo test --release -p hearth-sync-sim --features model`: all
  passed (the archive, the names corpus, determinism, the judges).
- Named set: 1 of 2,566 failed, the one listed, 0 differences. Quick 0
  to 199: 0 of 200 failed, 0 differences.
- The reader's fresh range, 184000 to 184399: 6 of 400 fail (184068,
  184083, 184101, 184227, 184234, 184349); main e4cde5a run beside it
  fails the same six with the same lines, the same engine steps
  (198,747) and requests (92,717). This branch changes no outcome
  there. Not classed here.

## Probes (scratch tests, not committed; the branch and main)

Each starts from a synced home file `h.txt`, `keep.txt` and a share
`Team` with one file.

| | Scene | Path that drops pictures | Branch | Main |
|---|---|---|---|---|
| P1 | share leaves; `h.txt` moved into its folder | none (R6) | `delete_file` at the move | the same |
| P2 | move into `Team` journalled; share leaves; file carried to a new `Mine/`, `Team` removed | left mount | `Mine/h.txt` made, `h.txt` deleted (a move) | the same |
| P3 | move into `Team` journalled; share leaves | none (R6) | `delete_file` after the leave | the same |
| P4, P5 | share left, file moved in and settled; then folder replaced / file carried out; share returns | returned mount | nothing more (already deleted at the move) | the same |
| P6 | move journalled; file carried to `Mine/`, `Team` replaced by the person's folder | E70 (this block) | `Mine/h.txt` made, `h.txt` kept: both on Hearth and on the device | `Mine/h.txt` made, `h.txt` deleted |
| P7 | move journalled; `Team` removed with the file in it, the person's folder made | E70 (this block) | `h.txt` comes down again; the person's later delete of it reaches Hearth | `h.txt` deleted |
| P8 | the move already done on Hearth, then the reader's order | none | nothing sent; the file stays in the share | the same |
| P9 | move journalled; the reader's order (file out, `Team` removed, own folder made, file in); the share leaves and returns before any read of the disk | returned mount | `delete_file` for `h.txt`; the device holds it only in the person's folder, listed `mount_place_taken` | the same |
| P10 | as P9, the file carried to `Mine/` and `Team` removed | returned mount | `Mine/h.txt` made, `h.txt` deleted (a move) | the same |

P9 with the same base drop added in
`Engine::forget_removed_folder_of_returned_mount` (for the nodes of
other mounts in its `removed` set): nothing deleted, `h.txt` kept on
Hearth (`tree`, `read` only).

## The cut matrix with E100 scenes (scratch, not committed)

The matrix of crates/core/src/tests/cut_matrix.rs was run with two
scenes added, each after the move of `full/a.txt` into `team` has been
journalled: (a) the reader's order, the file put into the person's
folder at `team`; (b) `team` removed with the file in it and the
person's folder made. Both matrices on the branch and on main.

- Main's uncut end of (a) deletes `full/a.txt` on Hearth (E100 itself);
  the branch's keeps it. The matrix reaches the fault.
- Apart from that end, the branch's differences are main's, one for one
  (30 of 1,374 stops and 63 of 1,083 failed calls on the branch): on
  nfs (no birth times) only the order of `delete_folder` and `move`, the
  accepted limit of a mount's folder made again without birth times;
  some runs where the cut call is never met (a limit of the scratch
  scene: the call indices of the person's prepared move). The rest is
  note 5. The block adds no difference.

## Findings

1. Required. The same delete through the returned mount's path (P9).
   `forget_removed_folder_of_returned_mount` drops the pictures below
   the old folder exactly as the E70 path does, and an item of another
   mount among them keeps its base: with no picture it reads as deleted
   by the person, and `delete_file` goes to Hearth while the device holds
   the file only in the person's held folder. The same on main, but it
   is the case this branch exists for, reached by the order the brief
   named. Wanted: the base dropped for such items there too, with one
   function for both places (not a second copy of the block), a
   regression test named after it (P9's scene), and the decision's
   "the base is dropped only at this one place" made true of both. The
   left mount's path (`note_root_absent` for a mount that left) did not
   reach a delete that R6 does not already send (P1, P3: a file moved
   into a left share's folder is deleted on Hearth at once, on main too;
   note 4).
2. Required. The decision's known limit names one duplicate (the file in
   home again and in the person's folder) and says nothing is made on
   Hearth. Two more consequences of the block, both safe and both
   different from main:
   - P6: a file carried out of the share's folder to another folder of
     home before the read is sent up there and Hearth's entry is kept,
     so Hearth and the device hold it twice. Main sent this as a delete
     and a create, which is the person's move.
   - P7: a file the person deleted together with the share's folder
     comes back in home. A second delete reaches Hearth (checked).
   Wanted: both stated in the decision and in progress as accepted
   (or not) by the lead, beside the one already there.

## Notes

3. A later real delete by the person still reaches Hearth: after the
   base is dropped and Hearth's entry has come down (P7), deleting the
   file sends `delete_file`. Dropping the base never stops a delete the
   person makes after the read that dropped it; it only undoes a delete
   the read could not tell from a carry (finding 2).
4. For the lead, not this merge: a home file moved into the folder of a
   share that left (R6, shut out like an unselected folder) is deleted
   on Hearth at once (P1, P3). The held-folder principle of 2026-12-03
   names `e2ee_required` and `mount_place_taken` folders only, so this
   follows the rules as written; whether a left share's folder should
   hold such a move is a ruling.
5. For the lead, not this merge (the same on main): in scene (a) of the
   matrix, with the disk's call 5 failing and nothing told before the
   retry (`NoNews`), on ext4, apfs and ntfs, the journalled move into the
   share goes out: Hearth ends with `team/a.txt` in the share and
   `full/a.txt` gone from home, a file in the person's folder sent into
   the share (the E70 class, I3). With call 16 failing the same way the
   file is listed `stuck` instead of the folder `mount_place_taken`; in
   (b) with call 13 or 14 the `mount_place_taken` listing is missing at
   the end. Worth a finding and the scenes kept in the matrix.
6. The block reads the store row of every freed node (`store.node`), a
   lookup per item below a removed mount's folder, once per such read.
   No budget is touched.

## Re-reading at 073d7b8 (2026-12-16)

The answers (docs/reviews/2026-12-16-engine-held-after-removal-answers.md)
read against the diff 0c1efab..073d7b8 (main 8741582 merged in).
Verdict: not approved. Findings 1 and 2 are done as asked, but the
third place that drops a mount's pictures, the one the decision leaves
out on purpose, reaches the same delete (finding 7).

- Finding 1: `drop_bases_of_other_mounts_items` is the one function,
  called by the E70 path of `scan_folder` and by
  `forget_removed_folder_of_returned_mount`; the regression test is P9's
  scene and passes.
- Finding 2: both effects are in the decision and in progress, accepted
  by the lead.

### Runs at 073d7b8 (the bench machine, the bench runner)

- fmt clean; clippy for the workspace and for the simulator with the
  model clean.
- `cargo test -p hearth-sync-core`: 1,089 passed, 6 ignored (285 s), the
  cut matrices and the three E100 tests among them.
- `cargo test --release -p hearth-sync-sim --features model`: all
  passed. Named set: 1 of 2,567 failed, the one listed, 0 differences.
  Quick 0 to 199: 0 of 200, 0 differences. Archive: passed.
- The reader's fresh range, 185000 to 185399: 3 of 400 fail (185119,
  185295, 185337); main 8741582 beside it fails the same three with the
  same lines, engine steps (195,360) and requests (94,461). Not classed
  here.

### Probes at 073d7b8 (scratch, not committed; the branch and main)

Each starts from a synced home file `h.txt`, a share `Team` and a share
`Club` whose folder the person replaced with one of their own (held,
listed `mount_place_taken`); `h.txt` is moved into `Team` and the move
journalled.

| | Scene | Path | Branch | Main |
|---|---|---|---|---|
| A | `Team` leaves (read); the person carries `h.txt` into the held `Club` folder and removes `Team`; one read | a mount that left (`note_root_absent`) | `delete_file`; the device holds the file only in `Club`, listed | the same |
| B | `Team` present; the file carried into `Club`, `Team` removed | a present mount gone (no pictures dropped) | the journalled `move` goes out: the file lands in the share on Hearth, the device has it only in `Club` | the same |
| C | as B, and the person's own folder made at `Team` | E70 (the function) | nothing sent; Hearth's `h.txt` comes down again (the accepted limit) | `delete_file` |
| D | `Team` leaves; folder replaced with the file in it | a mount that left, E70 | the new folder is home's: made on Hearth with the file; `h.txt` kept (twice, nothing lost) | `make_folder`, `create_file`, `delete_file` (a move) |
| E | the reader's order, then a start before the first read | E70 | nothing sent; `h.txt` kept | `delete_file` |

A with `drop_bases_of_other_mounts_items(root, &removed, batch)` added
in the left branch of `note_root_absent`, after its pictures are
dropped: nothing sent, `h.txt` kept on Hearth and brought down; the
other four probes unchanged.

The other places that drop pictures were read again: the gone path of
a present mount stops at the mount's folder and keeps every picture
below it (B: no drop, but see note 8); a retype's
`remove_local_subtree` stops at a mount's folder the same way;
`Engine::forget` drops every picture and every base of the old root;
the start's rebuild drops pictures of a root that is not ours. None of
those drops a picture of another mount's item while its base stays.

### Findings

7. Required. A mount that left drops the pictures below its folder in
   `note_root_absent` (the folder found gone), and an item of another
   mount among them keeps its base: probe A sends `delete_file` for the
   home file while the device holds it only in another held folder
   (the person carried it there, then removed the left share's folder,
   before one read). This is not R6's rule about a file moved into a
   left share's folder: the file was no longer there. Without the
   removal of `Team` the read follows the file into `Club` and holds
   it. Wanted: the function called there too, a regression test of
   A's scene, and the decision's sentence "A mount that left is not
   such a place" made true (three places, R6's own deletion of a file
   still in a left share's folder unchanged).
8. Note, for the lead, not this branch's (the same on main): probe B
   sends the journalled move into a share whose folder the person
   removed, after they carried the file into a held folder of home. It
   is the fault of note 5 reached without any cut: the step that sends
   the move does not ask whether the file still stands where the move
   was planned from. The branch of its own the answers name should take
   B's scene too.
9. Note: in docs/decisions.md the merge of main left the heading of
   2026-12-15 ("a folder put in place of a file Hearth edited keeps the
   name") directly after E100's last bullet, with no blank line.

## Third reading at 262f2dd (2026-12-16)

The answers to the re-reading (the same answers file, its second part)
read against the diff c91c014..d99384c, then the head 262f2dd (main
e05760f merged in; the E100 code unchanged since d99384c, the merge
clean in the code). Verdict: approved.

- Finding 7: `note_root_absent` calls `drop_bases_of_other_mounts_items`
  for what it removes below a left mount's folder found gone; the
  regression test is probe A's scene. The left mount's own nodes are
  not dropped twice in effect: the store still names them the left
  mount's when the function reads them, and a second `DelSynced` of
  the same node in one batch (the E70 path that then calls
  `note_root_absent`) is a no-op in both stores.
- Note 8: on E102's branch, as the answers say. Note 9: fixed.
- The decision names the three places and leaves R6's own deletion of
  a file still in a left share's folder to the lead's ruling on its
  own branch.

### Probes at d99384c (scratch, not committed; the branch and main)

A home file `h.txt` and a home folder `d/` with a file, both moved into
`Team` (moves journalled); `Club` a share whose folder the person
replaced with their own (held).

| | Scene | Branch | Main |
|---|---|---|---|
| A | `Team` leaves; both carried into `Club`; `Team` removed; one read | nothing sent; Hearth keeps both; they come down again in home | `delete_file`, `delete_folder` |
| F | as A, and the person's own folder made at `Team` | an empty `Team` made in home; nothing deleted | `delete_file`, `make_folder`, `delete_folder` |
| G | as F, and both put into the new `Team` | the new folder synced as home's with both inside; Hearth's kept (twice, the accepted limit) | a move (delete and create) |
| H | `Team` removed with both carried into `Club`, then the share leaves and returns before a read | nothing sent | `delete_folder`, `delete_file` |
| I | as A, then a start before the first read | nothing sent | `delete_file`, `delete_folder` |
| J | `Team` leaves; removed with both inside | both come back; the person's second delete of `h.txt` reaches Hearth | both deleted |

The other places that drop pictures, read again: none drops the
picture of another mount's item while its base stays (the re-reading's
list stands).

### Runs at 262f2dd (the bench machine, the bench runner)

- fmt clean; clippy for the workspace and for the simulator with the
  model clean.
- `cargo test -p hearth-sync-core`: 1,101 passed, 6 ignored (288 s),
  the cut matrices and the four E100 tests among them.
- `cargo test --release -p hearth-sync-sim --features model`: all
  passed. Named set: 1 of 2,567 failed, the one listed, 0 differences.
  Quick 0 to 199: 0 of 200, 0 differences. Archive: passed.
- The reader's fresh range, 187000 to 187399: 1 of 400 fails (187181,
  the world's I10 at `Team`); main e05760f beside it fails the same one
  with the same line, engine steps (187,571) and requests (87,037). Not
  classed here.
- At d99384c (main 954c0b7) before the merge, the same checks: core
  1,100 passed; the sets as listed; 186000 to 186399 the same four
  seeds as main (186117, 186183, 186289, 186398), same totals.
