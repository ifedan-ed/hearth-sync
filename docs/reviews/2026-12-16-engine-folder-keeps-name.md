# Review of a folder put in place of a file Hearth edited (branch engine-folder-keeps-name, 2026-12-16)

The second reader's findings on `git diff e4cde5a...698bc95` (main
e4cde5a merged into the branch): E95 in `Planner::check_local_target`
and `Planner::check_remote_target` with
`folder_put_in_place_of_hearths_file`, the two regression tests, the
two changed rv9 tests, the two archived seeds, docs/decisions.md,
docs/sim-findings.md and docs/progress.md. Read against the contract at
the `CONTRACT` pin (unchanged; 9.5 for the rename and its condition),
the 13 guarantees, the plan's 3.5 and R11 as the ruling cites them, and
AGENTS.md. The model (crates/model) was not opened.

Verdict: not approved yet. Findings 1 and 2 block the merge: each is a
failure of a guarantee that main does not have in the same scene. 3 to
7 are notes.

## Runs at 698bc95 (the bench machine, the bench runner)

- `cargo fmt --all --check` clean; `cargo clippy --workspace
  --all-targets --locked -- -D warnings` and the same for `-p
  hearth-sync-sim --features model` clean.
- `cargo test -p hearth-sync-core`: 1,085 passed, 6 ignored; the cut
  matrices again alone in release (`cut_matrix`): passed.
- `cargo test --release -p hearth-sync-sim --features model`: passed.
- Quick 0 to 199: 0 of 200 failed, 0 differences from its list. Named
  set: 1 of 2,566 failed, the one listed, 0 differences. `archive
  --model`: passed.
- The reader's fresh range, 187200 to 187399 and on to 187599 (400
  seeds), on both heads: 1 of 400 fails, 187425, on main e4cde5a the
  same seed with the same line (note 7). Totals 189,485 steps and
  89,148 requests here, 189,416 and 89,120 on main.

## The reader's probes (scratch, not in the branch)

Core tests written against the branch, run on the bench machine:

- A newer edit on Hearth after the rename was planned with the first
  edit's etag (ext4, APFS, NTFS): the move is refused 412, planned
  again, and sent with the new etag (`move, changes, move`); the newest
  edit ends whole under the copy's name, the first kept in Hearth's
  versions, nothing deleted, nothing listed. The etag condition holds
  (the contract's 9.5: a rename gives a file a new etag, so a second
  device's rename with the old etag is refused too).
- The share loses the right to delete after the rename was planned,
  unheard by the device: the rename is refused 403, the mounts are read
  again, and the ruling on seed 21452 holds (Hearth's file keeps the
  name; the folder steps aside on the device and goes up under the
  copy's name). The two `ruling_21452_*` tests pass unchanged.
- The rename's answer lost: one conflict copy, one conflict recorded.
- A stop (a new engine on the store) right after the rename is planned:
  converges as uncut.
- The E95 scene on volumes that hand freed numbers out again, with and
  without birth times, uncut: converges on ext4, NFS, APFS and NTFS.

Simulator scenarios with the model (`replay --model`):

- Two devices, both offline, each replacing the edited file with a
  folder, both back at once (APFS and NTFS): passed, every judge.
- One device edits the file twice around another's retype: passed.
- Two devices retype offline; the second comes back only after the
  first's rename and folder are on Hearth (ext4 and FAT): fails, the
  engine's I11 (finding 2). Without its `expect` lines it passes on
  main.

And the E95 scene added to the cut matrix as a 17th scene (in
`full/`, a file Hearth edits replaced by a folder holding a file): the
matrix fails on the branch and passes on main with the same scene
(findings 1 and 2).

## Findings

### 1. Blocking: a failed read of the person's folder, then a start, leaves the two listed for each other for good (I7, I8)

In the cut matrix's E95 scene, the scene's disk call 17 on ext4 and
NTFS, 21 on NFS (each a `list_dir` of `full/a.txt`, the person's new
folder) failing, then a new engine started on the store
(`AfterCut::Start`): the run never converges. After three rounds of the
watcher's overflow and Hearth's hint, an hour apart each:

- listed: `(NameClash, "full/a.txt", "the name is held on this device
  by \"a.txt\", which cannot sync")` and `(Refused, "full/a.txt", "this
  folder cannot be read: Io(\"cut\")")`;
- no operation in the journal, no rename or folder sent;
- the device holds `full/a.txt/in.txt`, Hearth `full/a.txt` (its edited
  file).

The read that failed is not failing any more, but the folder stays
listed `refused` and Hearth's file stays listed against it. The same
cut ends as uncut on main. The same cut followed by `News` or
`NoNews` converges on the branch.

Required: the root cause fixed, a regression test named after it, and
the scene added to the cut matrix for good (below).

### 2. Blocking: a folder read while a batch it may depend on is not durable (I11)

The durability witness of the test kit fails twice:

- the cut matrix's E95 scene uncut on APFS: "the disk's `list_dir` was
  called on [\"full/a.txt\"] with a batch not yet durable that it may
  depend on" (both matrices stop there);
- the simulator, two devices on ext4 and FAT, the scenario below:
  `I11[Engine] step 299 Desk: the disk's list_dir on ["g.txt"] while a
  batch it may depend on was not yet durable`. On main the same
  scenario passes every judge.

```
hearth-sync-scenario 2
seed 95007
device "Lap" ext4 +0
device "Desk" fat +0
---
web create "g.txt" c1
settle
fault "Lap" offline
fault "Desk" offline
web edit "g.txt" c2
"Lap" retype "g.txt" c3
"Lap" create "g.txt/in-Lap.txt" c3
"Desk" retype "g.txt" c4
"Desk" create "g.txt/in-Desk.txt" c4
fault "Lap" online
run 200
fault "Desk" online
settle
```

Required: the root cause fixed; the scenario kept as a named regression
(with its `expect` lines: the folder at `g.txt` on Hearth, c2, c3 and
c4 all on Hearth).

### 3. Note: the cut matrix should hold the E95 scene

The matrix has the ruling on seed 21452's scene (the folder steps aside
on the disk) but no scene where Hearth's file steps aside for the
folder; findings 1 and 2 were found only by adding one. The reader's
scene:

```rust
Scene {
    name: "a folder put in place of a file Hearth edited",
    change: |w| {
        w.remote.client_write(&["full", "a.txt"], b"a, edited on Hearth");
        w.fs.remove(&["full", "a.txt"]);
        w.fs.mkdir_all(&["full", "a.txt"]);
        w.fs.write(&["full", "a.txt", "in.txt"], b"in the person's folder");
    },
},
```

With it, the `NoNews` runs after calls 17 (ext4, NTFS) and 21 (NFS)
end with Hearth's copy named an hour later than uncut
(`full/a (conflict Laptop, 2026-11-25 15.03.22).txt` for `14.03.22`):
the copy's name takes its time from the clock at the rename, and the
run's retry comes an hour on. Nothing is lost and one copy is made, but
the matrix compares names: the author says whether the name should
take Hearth's mtime of the file (it is known from the feed) or the
matrix should compare a copy's name without its time.

### 4. Note: the two changed rv9 tests still test something

`rv9_a_download_listed_for_space_and_the_file_replaced_by_a_folder`
still holds its must-fix: with room back the `no_space` listing ends
and everything converges (now the folder at the name and Hearth's file
whole under a copy's name, three files on Hearth).
`rv9_a_download_listed_for_space_stays_listed_while_the_disk_is_full`
still holds that the room is measured once a period and that the
listing stays while the disk is full and ends when room returns; the
listing is now the copy's (the rename needs no room), and the folder is
listed for nothing. What these tests no longer reach is a folder
listed `name_clash` against a holder listed `no_space` (the original
fault of rv9's must-fix 1). That path is still possible where the
mount refuses the rename (the ruling on seed 21452). A variant of the
first rv9 test in a share without the right to delete would keep it
covered.

### 5. Note: the folder's half does not compare the names

`check_local_target` asks `o_name == place.name` before the file steps
aside; `check_remote_target` does not, and relies on the holder being
found by Hearth's name. Hearth compares names exactly (13) and the
device's key may fold case, so the two halves can disagree only where
the device's key and Hearth's name differ, which no scene builds. Not a
fault found; worth a sentence in the code saying why the folder's half
needs no such check.

### 6. Note: `folder_put_in_place_of_hearths_file` does not ask whether Hearth edited the file

It does not need to (an unedited file whose delete may be sent leaves
by `o_leaves` first, and an unedited one whose delete may not be sent
is excluded by the mount's rights), but a file Hearth moved onto the
person's new folder's name, unedited, also meets the rule and steps
aside on Hearth. That is what 3.5 says for a file and a folder at one
name; the doc comment says "Hearth still holds", which covers it. A
scene for it would show it.

### 7. Note: seed 187425 (the reader's fresh range; main fails the same)

`I10[World]+I8[World] @"d1/.htaccess"`: Desk lists `d1/.htaccess`
`name_refused` below a top folder listed for the encryption policy,
where only the folder is to be listed. Shrunk 254 to 5 ops, not
archived. The engine's (E97's family: E97 made the listings by path
below a folder listed `e2ee_required` follow that folder's, and a name
Hearth refuses is not yet one of them). Not this branch's; for the
next engine branch to archive and fix.

## Answered as asked

- The etag condition: held (first probe; the contract's 9.5).
- Where the mount refuses the rename: the ruling on seed 21452 holds,
  both where the rights are known and where they are learnt from a 403.
- Two devices: back together, every judge passes (by the contract a
  second rename with the old etag is refused, a rename giving a file a
  new etag; the log was not read request by request); finding 2 in the
  one order where the second device comes back late.
- No content lost in any order tried, finding 1's stall included
  (nothing is removed there; it only never converges).

## Re-reading at 6971dd6 (2026-12-16)

The answers (docs/reviews/2026-12-16-engine-folder-keeps-name-answers.md)
read against `git diff 64e4c05..6971dd6`: the not-readable listing ended
by the read that succeeds, whichever run wrote it
(`UNREADABLE_FOLDER` in `scan_folder`); the listing inside `at_name`
made through `outside_for_another`; the scene as the cut matrix's
seventeenth with a real time for Hearth's edit
(`FakeRemote::client_write_at`); the two-device scenario as a named
regression with its `expect` lines; a sentence for note 5.

Verdict: approved. Findings 1 and 2 are fixed at their causes and each
fix is tested; notes 3, 5 and 6 are answered, note 4 left as said.

Runs at 6971dd6 itself (the bench machine):

- fmt clean; clippy with warnings as errors clean, the workspace and
  `-p hearth-sync-sim --features model`.
- Core 1,086 passed, 6 ignored; the cut matrices alone in release: 2
  passed (with the seventeenth scene).
- The simulator's tests with the model, release: passed.
- Quick 0 to 199: 0 of 200 failed, 0 differences. Named set: 1 of 2,566
  failed, the one listed, 0 differences (the new scenario passes).
  `archive --model`: passed.
- A fresh range, 188400 to 188799, on both heads: 3 of 400 fail
  (188661 `I8[World]`, a web move read as undone; 188715 `I8[World]`,
  a folder delete; 188767 `I7[Model]`), on main e4cde5a the same three
  with the same lines; totals 192,661 steps and 95,032 requests here,
  192,623 and 95,017 on main. Not this branch's; not traced seed by
  seed, to be classed with their shrunk scenarios.

Each fix without its change (the reader's worktrees):

- `scan.rs` as at 64e4c05: the new
  `e95_the_folder_listed_as_not_readable_before_a_start_is_read_and_keeps_the_name`
  fails, and 4 of 7,914 call cuts of the matrix do not end as uncut.
- `at_name` through `outside` again: both cut matrices fail with the
  durability witness on `full/a.txt`, and the named scenario fails
  `I11[Engine]` at step 299 on Desk, as found.

On the price of finding 2's fix: the flush is made only where the
`stat` found something at the asked name and the volume may answer for
another spelling, with batches pending; Linux volumes never list there.
Not measured.

Note 7 (seed 187425, on main as well) is not in the answers: it stays
for the next engine branch, as the review said.
