# Performance

What was measured, newest first, for developers. Each section says on which
machine and at which state of the code; none of it was measured on an ordinary
laptop yet. The budgets it speaks of are in docs/sync.md (7.9) in the Hearth
server's repository. They were set before anything was measured.

The figures a reader asks for first:

- 200,000 small files (up to 2 KiB each): sent by one computer and received by another in
  24 minutes, 140 files a second, with 107 and 22 MiB of memory (2026-12-10).
- The state database takes 473 MB for a million files; the budget is 300 MB
  (2026-11-24).
- On Windows and the Mac a folder is read again for every file changed in it,
  so one folder of many thousands of files is slow (2026-12-15, `at_name`).

## 2026-12-16: the look at a mount's folder before a write from it (E102; branch engine-folder-not-the-mounts; counts, not times)

Before a planned upload, a new file's or folder's creation, or a move
is sent for an item that stands in a mount's folder (a share, a team
folder, outside storage; never home), the step looks at that mount's
folder (`Engine::mounts_folder_above_not_its_own`). Not measured; the
cost by reading:

- An upload in pieces looks again before each piece and its finish: a
  step that sends one chunk makes one look (since 2026-12-31).
- In the store: a walk up the item's folders to the mount's folder,
  one row read per level.
- On the disk, on a volume with birth times (ext4, APFS, NTFS, btrfs):
  one `stat` of the mount's folder per such write. For n new files in
  a share that is n more `stat` calls beside the n uploads.
- On a volume without birth times (NFS, some FUSE volumes), where a
  folder is known by what it holds: that `stat` and one listing of the
  mount's top folder per such write. For n new files made directly at
  the top of a share that is n listings of a folder of at least n
  entries: n squared entries read. For files made deeper in the share
  it is n listings of the top folder only, whatever it holds.
- Considered and not done: keeping the answer for the rest of a pass.
  A kept answer is the stale belief this look exists to refuse: the
  person may replace the folder between two steps of one pass, and the
  first write after that is the one that must not go. A cheaper sign
  that the folder is unchanged since it was last read (its own change
  time) was not used either: the looks do not rest on change times,
  which some volumes do not keep (NTFS through some drivers; the
  review of the looks, 2026-12-15).
- If the squared case is met in use (a first upload of a very large
  flat folder at the top of a share on NFS), the remedy is a held name
  in the disk layer (a folder handle kept open by the engine, asked
  whether it is still the folder at the path), which Mac and Windows
  need for `at_name` as well.

## 2026-12-15: the looks through `at_name` (branch engine-looks; counts, not times)

The looks before a request to Hearth now ask one function what a read
would hold at a name (docs/decisions.md). Disk calls per look, counted
from the code (crates/core/src/tests/at_name.rs and looks_and_bases.rs
drive each path; `where_case_is_part_of_the_name_the_look_lists_no_folder`
holds the first row):

| look | names are bytes (ext4) | volume that may answer for another spelling (APFS, also case-sensitive; NTFS) |
| --- | --- | --- |
| before a delete on Hearth, the name free (the common delete) | 1 stat, as before | 1 stat, as before |
| before a delete on Hearth, something at the name | 1 stat, as before | 1 stat + 1 listing, as before |
| before a folder is made on Hearth | 1 stat, as before | 1 stat + 1 listing (was 1 stat) |
| before a move is sent to Hearth | 1 stat, as before | 1 stat + 1 listing (was 1 stat) |
| a case-only rename found made after a stop | 1 stat (was 1 stat + 1 listing) | 1 stat + 1 listing, as before |
| before a file's upload (since the review) | none, as before | 1 stat + 1 listing (was none) |
| before a download's replace, a removal, a move or a step aside on the disk (since the review) | as before | 1 stat + 1 listing more |

A listing reads the whole folder. On Linux nothing is added. On APFS and
NTFS every step that sends, replaces, removes or moves a file, or makes
a folder on Hearth, lists the folder the item is in: n files in one
folder of n entries read n times n entries (a first sync of 10,000
files in one folder: 10^8 entries read, beside 10,000 requests). That
is correct and slow for large folders, and both systems still do it
(2027-01-01; not measured). The remedy is to have the disk layer answer
for the held name of one entry, which both systems give in one call.

## 2026-12-15: the look before a delete on Hearth after E89 (branch sim-seeds-71k; counts, not times)

The review of E89, finding 2. `back_at_its_name` looks at the disk just
before a delete on Hearth. Its disk calls per delete, by what it finds,
counted from the code (the core's tests drive each path):

| what the stat finds at the old name | 478b5df | E89 first (1e0d14c) | now |
| --- | --- | --- | --- |
| nothing (the common delete) | 1 stat | 1 stat | 1 stat |
| an item of the base's kind, case-sensitive volume (ext4) | 1 stat | 1 stat + 1 listing | 1 stat |
| an item of the base's kind, volume that folds case (APFS, NTFS) | 1 stat | 1 stat + 1 listing | 1 stat + 1 listing |

The listing reads the whole folder (on Linux a statx per entry), and is
made only when a put-back or a case-only rename is found, on a volume
that folds case: rare, and followed by a read of the same folder by the
planner in any case. No budget of the plan's 7.9 moves. The named set,
quick 0 to 199 and the archive gave no difference from their lists with
the listing on every volume (sim-findings, the fresh range 71000 to
71399).

## 2026-12-15: the desktop fields of the status (the journal read after each step; branch desktop-host)

The review of 2026-12-15, finding 5: the host now reads the journal of
operations after every step that worked (at most `max_ops_in_flight`,
1,000 rows) for the recent activity, and a path for each operation when
it is first seen and when it ends (the mounts read once per look, and
only for an item not on disk).

How: tools/e2e `--stage scale --scale-files 20000`, one run each, the
same day on the bench machine (6 cores, shared with other helpers' jobs: load
about 12 during both), against one throwaway Hearth build (Hearth's main
1e8e5a63a, without the batch API, so one request a file), release
builds: main 09f758b and this branch at 0548c2b.

| client | first sync of 20,000 files, to both equal | files a second | peak memory a / b | restart and rescan |
| --- | --- | --- | --- | --- |
| main 09f758b | 242 s | 83 | 19 / 16 MiB | 6 s, 12 / 13 MiB |
| desktop-host 0548c2b | 243 s | 82 | 22 / 18 MiB | 6 s, 13 / 13 MiB |

The time is the same within one run's noise on a shared machine; the
first sync is bound by one request a file here, not by the host. Peak
memory is 3 MiB and 2 MiB higher: the operations seen in flight (at most
1,000 small records) and the 50 lines kept. Not measured: the 200,000
file stage (the soak has the bench machine's long slots), and a run with the
batch API, where more operations end per step; the cost per step is
bounded by the journal's 1,000 rows either way.

## 2026-12-10: a slow line, several requests at once (the review's M1; branch fast-first-sync)

How: tools/e2e `--stage slowline --relay --trace` on the proof's
desktop: both devices behind the script's relay, each line held to 16
KiB/s each way (the slowest line the client's time limits are meant to
wait for), the throwaway Hearth of branch sync-batch (before the
review's fixes). The clients: the head before the review (after3), the
first M1 fix (each request's body given its share of the line; after4),
and the head with the wait for an answer's start also allowing for the
body still on its way (after5, 03e9802's code).

| run | files | client | outcome | content sent by a | tries of a 3 MiB file |
| --- | --- | --- | --- | --- | --- |
| 1 | 1,200 small, one of 3 MiB | after3 | equal after 687 s | 10.7 MiB | 4 |
| 1 | the same | after4 | equal after 705 s | 11.0 MiB | 4 |
| 1 | the same | after5 | equal after 519 s | 4.7 MiB | 1 |
| 2 | 200 small, four of 3 MiB | after3 | not settled after 3,000 s | (Hearth logged the files' bodies cut again and again) | many |
| 2 | the same | after5 | equal after 1,569 s | 12.3 MiB | 1 each |

What it showed: the share of the line for a body was not enough. On a
slow line the system's buffers take megabytes of a body at once, so
the client had handed the whole file over long before Hearth had it,
and its 90 s wait for the answer's start ran out while the bytes were
still on their way: every try of a 3 MiB file was given up and sent
again. The wait for the answer's start now has the body's own time on
the line added (`http::in_flight_time`, the share of the line times
the size). With both, four large files at once on 16 KiB/s go once
each, where before they never ended.

## 2026-12-10: the first sync of 200,000 small files, before and after the transfers step together (branch fast-first-sync)

How: tools/e2e `--stage scale --scale-files 200000 --trace`, on the
proof's desktop (6 cores, a SATA disk under btrfs, the throwaway Hearth
with its database in memory, both devices and the server on the one
disk): 200,000 files of 0 to 2 KiB in folders of a hundred written on
one device, up to Hearth and down to the other; the time is from the
last write until both are up to date and equal by SHA-256. The machine
was shared with other jobs throughout (its load is given), so the two
runs of 2026-12-10 are a pair under like load and the run of 2026-12-09
is the quieter one.

| | before (phase2 83001f4, Hearth 8e59fbed) | before, again | after (887b2fe, Hearth sync-batch 245cefe2) |
| --- | --- | --- | --- |
| when, load | 2026-12-09, quieter | 2026-12-10, load 5 to 30 | 2026-12-10, load 5 to 25 |
| both up to date after | 7,153 s | 10,002 s | 1,648 s |
| files a second | 28 | 20 | 121 |
| first transfer after the last write | not kept | 726 s | 211 s |
| requests, the sending device | not kept | 202,213 (200,000 `create_file`, 2,001 `make_folder`) | 3,005 (783 `batch_files`, 2,001 `make_folder`) |
| requests, the receiving device | not kept | 206,097 (199,893 `read`) | 2,367 (958 `batch_read`, 119 `read`) |
| peak memory, sender and receiver | 99 and 10 MiB | 101 and 10 MiB | 103 and 15 MiB |
| restart and rescan of both | 22 s | 33 s | 38 s |

6.1 times the pair's "before" and 4.3 times the quieter run: short of
five times against the quieter run, past it against the run made the
same night. Requests fell by a factor of 67 (sender) and 87 (receiver).
Memory is where it was: the sender's peak is the scan of 200,000 files,
as before; the receiver holds up to 512 small files' bytes for a step.

Where the time was, a file, before (the client's trace): the request
for a new file took 25 to 30 ms on the server (it flushes the staged
file, the staging folder and the folder the file enters, each write
alone), the sender flushed its journal before every request (10 ms),
and the receiver flushed the journal, the downloaded file and two
folders for every file. And the scan before the first transfer flushed
the journal once for every file it hashed: 726 s.

What changed it: the journal is flushed once for a step's files; one
request carries up to 256 files, and the server writes eight of them
at once with their folder flushes shared (Hearth's
internal/storage/local/syncdir.go); the receiver flushes a step's
downloaded files sixteen at a time and each folder once; the scan's
hash read no longer waits for other files' rows (211 s, of which the
2,000 folder reads still flush once each).

What limits it now, in this order (from the run's traces):

1. The server's writes: 150 files a second up while the receiver kept
   to 136. Each small write is still three flush waits and two
   transactions under a hold, and Hearth allows at most half its
   database pool to hold at once (10 of 20 by default), so sixteen
   workers of two batches wait on ten holds. The build measured sent a
   step's 512 files as two batches of 256; the head spreads them over
   the four requests that go at once (`Engine::batches_of`): measured
   below as the head.
2. The scan before the first transfer: 211 s, 1 ms a file, one flush
   of the journal for each of the 2,000 folders and the hash of every
   file one step each.
3. The engine itself is one thread. Its own cost a file with the
   database on disk was 3 to 5 ms before a step's files shared their
   flushes (2026-11-29); what it is now was not measured apart from
   the disk and the server.

The head (1505d21's code, Hearth sync-batch 245cefe2), right after the
"after" run, the next night at load 5 to 15: both up to date and equal
1,424 s after the last write (140 files a second); the sender made
3,781 requests (1,564 `batch_files`, 2,001 `make_folder`), the receiver
2,732 (1,726 `batch_read`, 343 `read`); peak memory 107 and 22 MiB;
restart and rescan of both 29 s (13 and 13 MiB). That is 7.0 times the
same night's "before" (10,002 s) and 5.0 times the quieter one (7,153 s).

Against plan 7.9's "10,000 files of 10 KB, upload on a LAN: 60 s"
(167 files a second): the sender's 150 a second on this disk, with the
server on the same disk, is the first figure near it.

A smaller pair, for the shape: 20,000 files after, at load 17 to 32:
386 s (152 s of it the scan before the hash read went ahead; 79
`batch_files` and 89 `batch_read` in all).

## 2026-12-05: the walk on Hearth's side down a deep chain (the twelfth review's F2; branch core-fix-circles)

`remote_cycle` asks `local_move_is_sent` of each folder on its way, which
asks `remote_cycle` again for that folder. Unremembered, a chain of `k`
folders cost `2^k`; the answer is now kept for the pass (`Planner::sent`,
as `survives` is), so each folder's question is worked out once per pass
and a pass costs at most the chain's length per folder planned
(`k^2` lookups for the scene's chain, nothing for a tree without moves
against Hearth's).

The review's scene D (`rc18_circle_scenes::a_deep_chain_flattened_*`):
`g0/.../g{k}` and `w`; Hearth moves `w` into `g{k}`, the person flattens
the chain into `g{k}` inside `w`. Time to rest (every pass of the run),
release build. Before: the review's run on x86run (dlarge-scn.log,
scn-probes2.log in its .work). After: `a_deep_chain_flattened_timed`,
best of three, on the sync machine (c18-dtimed.log in the helper's
.work). Neither machine measures time for a budget: the shape is the
point.

| k | before | after |
| --- | --- | --- |
| 10 | 4.5 ms | 2.6 ms |
| 15 | between 32 ms (14) and 98 ms (16) | 2.9 ms |
| 20 | 1.5 s | 4.4 ms |
| 24 | 24.8 s | 6.3 ms (one run) |
| 25 | | 7.4 ms |
| 30 | about half an hour (by the growth) | 8.4 ms |
| 35 | | 11.7 ms |
| 40 | weeks (by the growth) | 14.2 ms |

A second run on the merged head, the machine busier (f2-scenes-rel.log):
2.5, 8.7, 7.1, 13.8, 18.7, 20.7 and 24.1 ms for k = 10 to 40 by 5; the
same shape, at most a few milliseconds per level.

Against 7.9's "planner, 1,000,000 nodes, 100 changed: 50 ms": a whole
run to rest of a 41-folder chain flattened against Hearth's move now
takes well under one budget; before, one pass at 24 levels took 500
times it. The ordinary test holds every `k` from 6 to 40 under 5 s in a
debug build.

N1 (the wait for any operation under 300 downloads, scene C): `a` is
woken 304 times in 1,532 steps, as at 6b0b52f; each wake now reruns a
walk whose answers are kept for the pass, so the wakes cost a lookup
each (c18-dtimed.log).

## 2026-12-05: a mount that leaves, read for its counts (the eleventh review, F2): not measured, the cost by reading

When a mount leaves, `counts_of_a_departed_mount` reads the mount's
nodes once, walks the journal once (up to `max_ops_in_flight`
operations: each one's members, and a mark read for each item of an
operation of a counted kind that leaves), and the marks of each count it
lowers (two indexed queries, and each kept item's path for the count's
examples, at most `MASS_EXAMPLES`; the twelfth review's F1 and F6). Once per departure, which is rare; nothing at any
other time. A turned-back operation now writes its marks' end in its
own batch (one commit fewer than before).

## 2026-12-05: the look for a counted item that left its mount, at each counted operation's step (the tenth review's N2; counts, not times)

`overtaken_marks` runs at the step of every counted operation not yet
begun: the approval's look (`approvals_no_longer_as_shown`, a mark read
per mount per item) and the look for a mark in a mount the item left
(`counted_in_a_mount_left`). The second reads the item's mark in the
mount it is in first and stops there when that mount counts it (the
common case), so it adds one read per item; only an item counted in a
mount it has left reads the other mounts. A probe (a counter on the
in-memory store's reads of the marks; `.work/probe/overtaken_reads_probe.rs`
in the engine author's worktree, not kept in the tree), 40 files of
home removed on the device, one by one or as their folder, release, on
the test machine (counts):

| mounts | 40 removals, without the look | with it | folder's delete, without | with |
| --- | --- | --- | --- | --- |
| 1 | 320 | 360 | 123 | 163 |
| 10 | 680 | 720 | 483 | 523 |
| 40 | 1,880 | 1,920 | 1,683 | 1,723 |

The look adds one read per item carried out, whatever the mounts; the
reads that grow with the mounts are the approval's look, a point read
each. Logs: `.work/h5-reads-h5b.log` (without), `.work/h5-reads-h5a.log`
(with).

## 2026-12-05: an approval looked for in every mount at its operation's step (the R1 property's case c): not measured, the cost by reading

At the step of an operation of a counted kind not yet begun, the check
that its approved items are still as shown (`approvals_no_longer_as_shown`)
now reads the mount table once and each item's mark in every mount (one
point read per mount per item), where it read the mark under the node's
present mount only and the table only when a mark was found. For a
file's operation with a few mounts that is a few point reads; for a
folder's delete on Hearth, the files below it times the mounts. It runs
once per such step, not per pass.

## 2026-12-05: the read of a folder while anything is listed: the mounts read once, not once per mount (counts, not times)

A read of a folder, while any item is listed, looks for listed items it
wakes, among them a mount's own folder placed in it (E81). Each mount's
place was found through a helper that read the whole mount table again,
so every folder read cost the square of the mounts in mount rows. It now
reads the table once per folder read (and once per slow look at denied
writes, `wake_denied_writes`, which had the same shape per listed item).
A probe (`.work/probe/scan_mounts_probe.kept.rs` in the engine author's
worktree, not kept in the tree: a counter on the in-memory store's
`mounts()`), one full scan of 100 folders with one item listed, release,
on the test machine (which takes no timings: these are counts):

| mounts | mount-table reads before | rows read before | reads after | rows after |
| --- | --- | --- | --- | --- |
| 10 | 1,584 | 17,424 | 352 | 3,872 |
| 40 | 6,264 | 256,824 | 442 | 18,122 |
| 160 | 42,984 | 6,920,424 | 802 | 129,122 |

Against the budget of a full scan of 1,000,000 files in 30 s: at 100,000
folders and 160 mounts the old form read about 2.6 billion mount rows in
16 million queries for one scan while anything was listed, well past the
budget on any store; the new one reads 16 million rows in 100,000
queries. Logs: `.work/g4-probe-g4b.log` (before), `.work/g4-probe-g4a.log`
(after).

## 2026-12-05: the rebuild of the name keys at a million rows (the ninth review's F6; branch core-fix-names2)

How: `BUDGET_NODES=1000000 cargo test --release -p hearth-sync-store
--test budgets -- key_rebuild_at_a_million_files --ignored --nocapture`
(crates/store/tests/budgets.rs), on the sync test machine, which takes
no timings that count for a budget (the times below are an order of
size, for comparing the two forms with each other). A device on NTFS,
its SQLite store on disk, with 1,000,000 local rows in folders of 1,000,
each keyed by its bytes, so every key changes (the worst case: the first
start after an engine whose NTFS key rule differs). The resident memory
is the process's, reset to its level at rest just before the start's
first step, which does the rebuild.

| form | resident before | peak during the step | after | time |
| --- | --- | --- | --- | --- |
| one batch of every changed row (89f5935) | 14 MB | 389 MB | 114 MB | 7.6 s |
| chunks of 10,000 writes, not flushed between | 14 MB | 312 MB | 305 MB | 22.1 s |
| chunks of 10,000 writes, each made durable (this branch) | 14 MB | 26 MB | 19 MB | 31.3 s |

Budgets (7.9): 400 MB peak, 150 MB idle. The one batch was at 389 MB
for the rebuild alone, with nothing else of a client running. The
chunks alone were not enough: the durability boundary keeps every node
and place a batch wrote until the next flush, and the rebuild makes no
call to the outside between its chunks, so the whole tree was held
again (305 MB after the step). Each chunk is now made durable before
the next is built (a hundred flushes for a million rows), and the
memory stays at the level of one chunk.

Time: the chunks read each node twice (itself, and as its folder's
child) and each changed row a third time, and the engine's commit notes
each written node's places for the durability boundary; with a flush
per chunk the step took 31 to 34 s (bench-new3.log, bench-new2.log) against 7.6 s for the one batch (the same
machine, not a timing machine). Once per change of the key rule, at a
start; no budget of 7.9 covers it. If a timing run shows it too slow,
the third read can go (the folder's rows kept from the second) at the
price of a folder's rows in memory.

Logs (helper's `.work`): bench-old.log (89f5935), bench-new.log
(chunks not flushed), bench-new2.log and bench-new3.log (this branch).

## 2026-12-05: the seventh review's F4: the sweep for overtaken approvals, before and after (counts, not times)

The reviewer's speed probe (`review-core13/.work/tools/rc13_speed.rs`,
counters of the plan passes and of the operations the look for an
overtaken approval reads), a first sync of 3,000 files, release, on the
test machine (which takes no timings: these are counts):

| head | budget | plan passes | operations looked at | a file |
| --- | --- | --- | --- | --- |
| 6f067cd (the sweep at the start of every pass) | 1,000 | 15,006 | 13,471,176 | 4,490 |
| 6f067cd | 100 | 15,006 | 1,493,389 | 497 |
| this round (the look at an operation's own step only) | 1,000 | 15,006 | 12,001 | 4 |
| this round | 100 | 15,006 | 12,001 | 4 |

Logs: the reviewer's `review-core13/.work/speed.log` (before) and the
engine author's `.work/f5-speed-after.log` (after; its second probe,
the line while a count grows, does not settle within the kit's step
bound, as in the reviewer's run). The quiet day's look at the journal
(`count_waits_in_journal`) reads every operation once per count per
pass and per reading of the slow timer: two point reads each, up to
`max_ops_in_flight` operations, only while a count exists.

## 2026-12-05: a mount's folder known by what it holds is read with the folder above (volumes without birth times): not measured

On a volume that keeps no birth times, every read of a folder that
holds a synced mount's folder queues a read of that mount's folder (one
listing of it, nothing below it, no file read), besides the listing its
identity look already makes. Mounts are few, and the folder above is
read only when news names it or at a full scan. On a volume with birth
times nothing is added.

## 2026-12-05: the mass-change guard read from the store at every pass (the sixth review): not measured, the cost by reading

The test machine takes no timings; the cost by reading:

- The line (`mass_line`) is read at every pass that counts a change into a count over
  the absolute threshold, not once per count: one walk of the mount's
  nodes with a read of each (the synced files), once per mount per such
  pass, and the marks of that mount (its approved ones and the count's
  own, two indexed queries). A removal of many files under the line in
  a large mount pays that walk once per pass it takes (a pass plans up
  to `max_ops_in_flight` operations): for 20,000 removals in a mount of
  100,000 files at the recommended 1,000 a pass, 20 walks of 100,000
  rows. Before, the walk was made once, at the count's first crossing.
  If a measurement shows it against a budget, the store can answer the
  count of a mount's synced files from an index; the count is what is
  needed, not the files.
- Each node planned reads its marks on both sides (two point reads) to
  end an approval that the plan no longer holds; with an approved mark,
  its print (a walk up Hearth's path).
- When one operation's approval is found overtaken at its step, the
  look of the previous section runs once for every operation in the
  journal (up to `max_ops_in_flight`), once per such news.

## 2026-12-05: the volume probe (core-fix-probe): its cost per start

The probe (`hearth_sync_fs::probe`) runs once at every start, before the
engine, and never during a run. Counted on the test machine's ext4 by the
real-disk test `the_probes_cost_in_calls` (.work/p4-fs-linux.log): 138
calls to the disk through the probe's interface, each one system call or
a few (a listing reads the scratch folder, which never holds more than
four items), all in one scratch folder, in under a millisecond (974
microseconds in that run; the test machine takes no timings that count,
so this is an order of size, not a figure against a budget). On a volume
that never hands a number out again the reuse question takes all its 4
tries for a file and for a folder (48 calls of the 138 at most); ext4
answers at the first. No budget of docs/sync.md 7.9 covers a start's
fixed cost; a start already reads the whole tree, beside which this is
nothing. At start the engine reads one meta row and compares 16 short
lines.

## 2026-12-05: the rounds after 6947237 (core-fix, 57b151c and after): not measured, the cost by reading

The test machine takes no timings (benchrun is for those, and no budget
of 7.9 is near these paths), so this is the cost by reading, as the
fifth review asked (its N4):

- The look before a counted step (`approvals_no_longer_as_shown`, MQ12):
  at every step of a download until its swap (one per chunk) and at the
  first step of an upload or a removal, two point reads of the store
  (the node, and its mass-change mark), whether or not anything was
  ever approved; with an approved mark, the mounts and a walk up
  Hearth's path for the print. For a folder's delete on Hearth it walks
  every file below the folder with a read of each one's mark, at each
  try of the step while it is still `Planned`, besides the plan pass's
  own walk for the count: a folder of very many files pays that walk
  twice or more per delete. Not measured; if a measurement shows it
  against a budget, the look can stop at the first file with no
  approved mark of its kind.
- A question computes a print per item it holds (a walk up Hearth's
  path each): once per question.
- `check_space` reads the journal's transfers once more per space check
  (N5 of the fourth review).
- `end_moves_refused_for_a_place_left` reads the node of each refused
  move at each plan pass: the set is empty but for moves Hearth refused.

## 2026-12-04: the round after b520032 (core-fix, this head against b520032)

How: `engine_first_sync` (release, 5,000 files in folders of 100,
Hearth's listing in, the disk empty, run to idle), the database on disk,
1,000 and 50 in flight, b520032 and the head each from its own copy and
target in one kept job on the bench machine (`the bench runner`), seven rounds
alternating, the order in each pair swapped every round
(core25-out/bench.sh). 25,117 steps in every run.

First run, at 94c6721: the head was slower by a third to a half (medians
39.3 s against 55.4 s at 1,000 in flight, 29.9 s against 37.2 s at 50),
with the flushes near doubled: 5,131 to 10,180 and 6,052 to 11,101, one
more an item made. The cause: a754a2d's `DelApprovedMassCounted`,
written with every finished operation, was scoped to everything, so the
next call to the outside after each finished operation flushed first. It
is about its node now (decisions.md, 2026-12-04).

Second run, the fixed head; ms a file, the median then the range (one
b520032 run at 1,000 failed to start; six runs there):

| database, in flight | b520032 | head | flushes |
| --- | --- | --- | --- |
| on disk, 1,000 | 10.11 (8.08 to 11.46) | 8.78 (7.49 to 13.02) | 5,131 |
| on disk, 50 | 5.50 (4.31 to 8.49) | 8.25 (4.31 to 10.24) | 6,052 |
| in memory, 50 (five pairs) | 0.91 (0.84 to 1.08) | 0.92 (0.90 to 0.98) | 6,052 |

The bench machine's load ran 12 to 17 through most of the disk runs (the runner
waits for it under 12 before each start, and it rose during runs). At
1,000 in flight the head was faster in five pairs of six; at 50 slower
in five of seven. In memory, the engine's own work, the two are level.
The flushes are b520032's exactly. The on-disk gap at 50 is not
isolated: the round adds per-pass reads (a mount's root picture for
`root_absent`, E68's marker before each folder made) that a database in
memory does not price, but nothing written and no flush.

Not measured: the rulings of 2026-12-04 add one `Store::node` read of
the folder above (`Planner::hold_above`) for every new upload and every
folder made, a second read of what `check_remote_target` reads next,
and one `place_holder` question for every node of a mount whose root is
not on the device. No bench ran for them (timings on the test machine
do not count).

Third run, the gap at 50 in flight settled: 967222a against b520032, on
disk, 50 in flight, seven pairs alternating on the bench machine, each
started with its load under 6. Ms a file:

| | 1 | 2 | 3 | 4 | 5 | 6 | 7 | median |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| b520032 | 5.48 | 6.01 | 7.88 | 6.31 | 6.48 | 4.68 | 10.11 | 6.31 |
| 967222a | 5.67 | 6.27 | 4.53 | 5.36 | 6.27 | 4.50 | 5.59 | 5.59 |

6,052 flushes and 25,117 steps in every run of both. There is no gap:
the one above was the machine's load.

## 2026-12-03: the round after b520032 (core-fix, a089e9d): not measured

The comparison asked for (b520032 against a089e9d, `engine_first_sync`,
the database on disk, 1,000 and 50 in flight, seven alternating runs, on
the bench machine through `the bench runner`, each tree its own target) could
not run: the bench machine's build area was over its disk cap (87 GB of 80, also
with its caches emptied), and with the bench machine asked for alone the job does
not fall back to this server, whose load (35 to 73 that evening) would
not give figures comparable with the bench machine's. The script is
core24-out/bench.sh; it is to be run when the bench machine has room.

What of this round runs in that benchmark at all, by reading: E68 adds a
marker read before each folder made on the disk (`MkdirLocal` now needs
the root check), so a first sync with many folders pays one small read
per folder; E67's pairing and E64's listing check cost nothing measurable
on a first sync (no moves, no listings); E70's check is one store read per
name read again under another file id. The rest runs only on refusals,
aborts, moves or mounts.

## 2026-12-01: the delta review of 32cc9dc (core-fix, 42a6c86 against 27a47df)

How: `engine_first_sync` as below (release, the capped container: 4
CPUs; 5,000 files in folders of 100, Hearth's listing in, the disk
empty, run to idle), on 27a47df and on the head, each from its own copy
and build volume, alternating, five rounds of every cell, the order in
each pair swapped every round (core21-out/bench.sh). 25,117 steps and
the same flushes in every run of a configuration. Figures are ms a
file: the median, then the range of the five.

Second sitting, the final head 42a6c86 (13:45 to 14:30, load 15 to 41):

| database, in flight | 27a47df | 42a6c86 | flushes |
| --- | --- | --- | --- |
| on disk, 1,000 | 6.77 (5.98 to 8.08) | 7.01 (4.89 to 7.99) | 5,131 |
| on disk, 50 | 3.60 (3.18 to 4.00) | 3.78 (3.12 to 3.81) | 6,052 |
| in memory, 1,000 | 2.25 (2.18 to 3.04) | 2.27 (2.08 to 2.82) | 5,131 |
| in memory, 50 | 0.78 (0.71 to 0.81) | 0.82 (0.78 to 1.01) | 6,052 |

First sitting, fc8bb65 (13:12 to 13:28, load 19 to 42):

| database, in flight | 27a47df | fc8bb65 |
| --- | --- | --- |
| on disk, 1,000 | 5.82 (5.19 to 7.23) | 7.72 (5.85 to 8.51) |
| on disk, 50 | 4.82 (3.37 to 5.51) | 4.35 (4.00 to 5.53) |
| in memory, 1,000 | 2.67 (2.16 to 2.95) | 2.70 (2.37 to 3.23) |
| in memory, 50 | 0.82 (0.75 to 0.91) | 0.88 (0.75 to 1.00) |

In the first sitting fc8bb65 was slower on disk at 1,000 in flight in
four pairs of five. Of its changes, only one runs in this benchmark at
all: G11's read of Q1's marker, one database read at each planning pass
(a meta value; in memory it costs nothing, and the memory columns are
level). 42a6c86 reads it only while the store may hold the marker
(`Engine::lost_database_marker`), so a store that lost nothing pays no
read. In the second sitting the two trees overlap in every cell; the
difference was not isolated (the load moved 15 to 41 during the runs),
so the read is a likely cause, not a proven one. The other changes of
the round run nothing here (no refusal, no resync, no folder move, no
power cut).

The spread is the server's: the same tree moves by a third on disk
between runs (5.98 to 8.08 ms). At 1,000 in flight on disk both trees
are near or over the 6 ms a file that 7.9's "10,000 files in 60 s"
gives, at these loads; at 50 in flight both are well under. The figures
on a quiet reference machine are step 3's.

## 2026-11-30: the delta review's fixes (core-fix, c9dc327 against 27a47df)

How: `engine_first_sync` as below (release, the capped container: 4
CPUs; 5,000 files in folders of 100, Hearth's listing in, the disk
empty, run to idle), on 27a47df (before the fixes F1 to F18) and on
c9dc327 (after), each in its own worktree and build volume, alternating
in one sitting on the shared build server, twice round; the load
average is given per run (a mutant run of the core shared the server
throughout). 25,117 steps and the same flushes in every run of a
configuration: the fixes moved no flush in this run.

| database, in flight | 27a47df | c9dc327 | flushes | load |
| --- | --- | --- | --- | --- |
| on disk, 1,000 | 4.68, 4.88 ms a file (23.4, 24.4 s) | 4.32, 5.79 ms (21.6, 28.9 s) | 5,131 | 16-19 |
| on disk, 50 | 2.80, 2.73 ms (14.0, 13.6 s) | 2.94, 2.48 ms (14.7, 12.4 s) | 6,052 | 16-20 |
| in memory, 1,000 | 1.99, 2.08 ms (9.9, 10.4 s) | 2.17, 2.02 ms (10.8, 10.1 s) | 5,131 | 16-20 |
| in memory, 50 | 0.68, 0.76 ms (3.4, 3.8 s) | 0.81, 0.88 ms (4.1, 4.4 s) | 6,052 | 16-29 |

On disk the two columns overlap within the server's spread (4.32 and
5.79 for the same tree). In memory at 1,000 in flight they overlap too.
In memory at 50 in flight c9dc327 is slower in both pairs, by about
0.1 ms a file (0.68 to 0.81, 0.76 to 0.88; the second "after" ran as the
load rose to 29): the cost of the stricter rule (F2: every row a pending
batch wrote holds its item's places, its base's among them, read for
each transfer step that meets one). It stays; the safety is the point,
and it is well inside 7.9's 6 ms a file. 9c3afb4 after it changes no
step of this run (the slow timer, a 404's hold, a folder's path
listings, a conflict copy's aside row) and was not measured apart.

## 2026-11-29 (afternoon): one flush for many transfers (core-fix, 652b564 against 0a9dc8f)

How: `engine_first_sync` as before (release, the capped container: 4
CPUs; 5,000 files in folders of 100, Hearth's listing in, the disk empty,
run to idle), on 0a9dc8f (a scratch worktree, its own volume) and on
652b564, alternating in one sitting on the shared build server, the load
given per pair. Both trees run with the test kit's faster Hearth of
652b564 (its `below` in one pass, the bulk writer for the set-up), so the
columns differ only in the engine, and the absolute figures are not those
of the entries below. 25,117 steps in every run: the scheduler's order is
unchanged, only where the flushes fall moved. "Flushes" is
`Engine::flushes`; on 279fb1b a scratch counter in the store gave 29,111
at 1,000 in flight and 30,061 at 50 (the rule there is 0a9dc8f's).

| database, in flight | 0a9dc8f | 652b564 | flushes after | load |
| --- | --- | --- | --- | --- |
| on disk, 1,000 | 9.83 ms a file (49.2 s) | 4.95 ms (24.8 s) | 5,131 | 34 |
| on disk, 1,000, again | 9.22 ms (46.1 s) | 4.95 ms (24.7 s) | 5,131 | 21-30 |
| on disk, 50 | 6.10 ms (30.5 s) | 3.18 ms (15.9 s) | 6,052 | 27-25 |
| in memory, 1,000 (four pairs) | 2.35, 2.29, 2.31, 2.32 ms | 2.13, 2.21, 2.32, 2.14 ms | 5,131 | 18-42 |
| in memory, 50 (four pairs) | 1.16, 0.83, 0.83, 0.87 ms | 1.45, 0.84, 0.80, 0.93 ms | 6,052 | 21-41 |

On disk the cost a file is halved at both sizes (flushes 29,111 to 5,131
at 1,000 in flight). In memory the two columns are the same within the
server's noise (the first pair at 50 ran at load 21 against 41); the
rule's own reads were counted on a scratch build: for the 5,000 files,
about 10,000 footprints read (one node row each; folders' chains came
from memory but for 50 reads), 124 to 418 earlier places read and 50
operation rows. The first form of the rule (8be9cba) read every
footprint whole at every step and was slower in memory (2.58 against
2.28 ms a file): docs/progress.md, 2026-11-29 (afternoon), item 5.

A first sync of a million files (the database in memory, 1,000 in
flight; the test kit's disk and Hearth of the commit after 83a65b1, which
no longer search the whole tree per rename, listing page or name; started
18:04 at load 20 to 30): 3,674.8 s, 5,021,022 steps, 3.67 ms a file, 732
us a step, 1,022,900 flushes. Its progress lines: the first 39,096 files
in 507 s (Hearth's listing of the million is in it), then about 105 s
for every 40,000 files up to 400,000 (2.6 ms a file) and 150 s near the
end (3.7 ms; the load rose). The run before that fix (652b564's test
kit, stopped by hand at 119,006 files) went 10 then 16 ms a file over
its second and third 40,000: the test kit's disk searched every inode for
each folder above a rename's target. So the engine's cost a file grows
little with the tree: 2.1 to 2.3 ms at 5,000 files, 2.6 at 100,000 to
400,000 and 3.7 at a million, on a shared server. The one before both
fixes (04239cb, 3.9 h, no figure) is the paragraph below.

Against plan 7.9's "10,000 files of 10 KB, upload on a LAN: 60 s" (6 ms a
file, network included): the engine's own cost on disk is now 4.95 ms a
file at 1,000 in flight and 3.18 ms at 50 on this loaded server, inside
the budget before the network; whether it holds with the network is for
the release runners, and these figures are a download, not the plan's
upload. What remains on disk is about one flush a file: each download's
`Swapping` row, written and used in the step that swaps (R24 keeps the
look at the target and the swap in one step). A step boundary there
would let those flushes group too; that is a change to R24's step, not
made here.

## 2026-11-29 (night): fewer durable commits, and the whole change since dc8b88e (core-fix)

How: `engine_first_sync` (crates/store/tests/budgets.rs, release, the
capped container: 4 CPUs) on dc8b88e (the core-fix-base worktree, its own
volume) and on 04239cb, run one after the other in one sitting on the
shared build server, before and after alternating; the load average is
given per run. 5,000 files in folders of 100, Hearth's listing in, the
disk empty, run to idle; 25,117 steps every time in both columns (the run
is deterministic and the steps are the same).

| database, operations in flight | dc8b88e | 04239cb | load (before / after) |
| --- | --- | --- | --- |
| in memory, 1,000 | 20.66 ms a file (103.3 s) | 2.74 ms (13.7 s) | 23-43 / 43 |
| in memory, 50 | 5.01 ms (25.1 s) | 0.98 ms (4.9 s) | 43-32 / 32-31 |
| on disk, 1,000 | 43.20 ms (216.0 s) | 9.59 ms (48.0 s) | 31-42 / 42-35 |
| on disk, 50 | 12.55 ms (62.8 s) | 6.87 ms (34.3 s) | 35-33 / 33-31 |

Nothing is slower: every figure is 1.8 to 7.5 times faster. What each
change brought (the earlier entry measured the first): the journal read
by index (most of the in-memory gain at 1,000 in flight); the test kit's
free space as a running counter (its walk of every file at every write
grew with the tree, and was part of the "before" column); and the
durability boundary (docs/core-design.md), which turns most per-step
flushes into one per call to the outside: on disk the cost of durability
per file went from about 22 ms (43.20 less 20.66) to about 6.9 ms (9.59
less 2.74) at 1,000 in flight, and from 7.5 ms to 5.9 ms at 50.

Against plan 7.9's "10,000 files of 10 KB, upload on a LAN: 60 s" (6 ms
a file, network included): the engine's own cost now meets it with the
database in memory (2.7 ms a file at 1,000 in flight, 1.0 ms at 50), and
misses it with the database on disk, 9.6 ms a file at 1,000 in flight and
6.9 ms at 50, on a server at load 30 to 43, before any network. The
budget is not yet met for a real client: what is left on disk is one
flush for most steps that call the outside (a download's swap, its check,
a folder's flush), and these figures are a download, not the plan's
upload. To be measured again on the release runners, where no other job
runs, before the gates use it.

A first sync of a million files through the engine (04239cb only, the
database in memory, 1,000 in flight; started 06:55 at load 39): it did
not finish. The run was stopped by its time limit of 14,000 s (3.9 h) at
10:48, at load 9, and the benchmark prints only at the end, so how far it
got is not known. At the 5,000 files' 2.74 ms a file a million would take
46 minutes; it took more than five times that. The hours were the test
kit's Hearth, not the engine: its set-up searched every entry for each
name written (10^12 visits for a million files) and each listing page
walked every entry once per folder (10^10 a page). Both are fixed
(docs/progress.md, 2026-11-29 (afternoon), item 6), the benchmark prints
its progress every 200,000 steps, and the run on the fixed test kit (a
third search, the disk's, found on the way) is the entry above's: 3.67
ms a file, 3,675 s.

## 2026-11-29: the journal read by index, not whole (core-fix, after dc8b88e)

How: `engine_first_sync` (5,000 files, 1,000 operations in flight, the
database in memory), with every `Store` call timed by a wrapper kept out
of the repository; dc8b88e and this commit built side by side and run one
after the other on the shared server (load 39 to 43 throughout, so the
absolute times are higher than on 2026-11-28; compare the two columns).

| | dc8b88e | this commit |
| --- | --- | --- |
| whole run, 25,117 steps (the same steps) | 102.8 s | 16.9 s |
| `ops()`, the whole journal decoded | 77,921 calls, 56.1 s | 7,699 calls, 4.5 s |
| `remote_departed` | 50,210 calls, 15.7 s | 0.04 s |
| `transfer` (the free-space check) | 2.36 M calls, 4.1 s | 10,000 calls, 0.05 s |
| `apply` (in memory, no flush) | 3.6 s | 1.2 s |
| the store in all | 85.5 s | 10.3 s |

What changed:

- The next operation is chosen by the store: `count_runnable_ops` counts
  every operation less those whose retry time is still ahead (index
  `op_retry`), and `runnable_ops` returns the one at the scheduler's
  position by stepping the index `op_runnable` (ids with their retry
  times). The choice is the old one: the engine's own holds (a pending
  listing, orphan temps, an item missing, a hash mismatch's backoff, a
  mount down) still read every runnable operation and filter them as
  before (`engine/choose.rs`), and a test compares the new choice with
  the old whole-journal one on 4,000 random journals and holds, the
  scheduler's draws included.
- R24's window and the wait ask only for the operations in `Swapping` and
  `Swapped` (`ops_in_states`, index `op_state`); the planner's budget is a
  count (`op_count`); the free space promised to downloads under way is
  one query (`transfer_bytes_left`); a failed step finds its row by id
  (`op`).
- Schema 11: those indexes, the dirty nodes that wait for nothing in node
  order (`dirty_ready`: in a first sync nearly every file waits for its
  folder, and each page of dirty nodes stepped over all of them), and the
  departed entries indexed by node, so their read in node order walks the
  few departed ones instead of every remote picture. The hot reads name
  their index (`INDEXED BY`), so a statement fails rather than fall back
  to a whole table.
- The connection keeps 128 prepared statements instead of rusqlite's 16:
  the store has about fifty, and most were prepared again at every step.

Left: the planning pass still reads the whole journal once (the nodes in
flight, the names they claim), 0.6 ms at 1,000 operations; and every step
still commits durably. Both are the next commits'.

## 2026-11-28: the first sync again, and the engine's own step (core-fix)

How: crates/store/tests/budgets.rs in release, in the capped container
(4 CPUs), on the shared build server (20 cores). The load average is
given with each run; it moved between 13 and 32 while these ran.

The planner at a million entries (`store_and_planner_at_a_million_
entries`, on 32ebcf1; load 31.7 before, 27.1 after):

| | Figure |
| --- | --- |
| build of the synced tree | 54.0 s |
| database size (file and WAL) (budget 300 MB) | 474 MB |
| planner, 1,000,000 nodes, 100 changed (budget 50 ms) | 5.5 ms |
| the same with 100 items missing, not yet confirmed | 12.3 ms |
| confirmation's index check, 100 missing items | 5.6 ms |
| planner, first sync of 1,000,000 nodes (budget 60 s) | 52.3 s: met |
| memory idle after the build (budget 150 MB) | 14 MB |
| memory peak over the run (budget 400 MB) | 16 MB |

The first-sync figure is one planning pass over a million nodes, the
budget's measure; it never calls `step`, so how often a step reads the
journal (the review's note 30) cannot explain the earlier 63 to 66 s:
that was the load. The step was measured on its own instead, with a new
benchmark (`engine_first_sync`): Hearth holds 5,000 files in folders of
100, the disk nothing, and the engine runs to idle on the SQLite store
(25,117 steps every time: the run is deterministic).

| | before (32ebcf1) | after |
| --- | --- | --- |
| on disk, per step (load 24.9 / 17.3) | 6,264 us | 5,595 us |
| database in memory, per step (load 18.4 / 16.1) | 3,682 us | 2,961 us |
| in memory, at most 50 operations in flight (load 15.0) | 1,029 us | |

What it shows:

- A step's cost grows with the journal's size: with 50 operations in
  flight it is a third of what it is with the setting's 1,000. The review
  was right that the journal is read whole several times a step: at the
  top of every step twice for R24's window, then again to choose the
  next operation (`op_work`), and when idle for the next timer. The two
  reads for the window are now one (`Engine::window`): 11 % less per
  step on disk, 20 % in memory.
- The durable commit of each step costs about 2.6 ms here (the on-disk
  figure less the in-memory one): `synchronous=FULL`, one fsync per
  step, as I11 asks.
- The test kit's disk and Hearth add their own cost (the fake disk sums
  its files to answer free space), so these are for comparing the engine
  with itself, not a budget's figure. At about 28 ms a file, a first
  sync of a million files would take hours: the choice of the next
  operation by an index instead of a whole read of the journal, and
  fewer durable commits per file, are the next speed work (both change a
  public trait or a durability point, so they are decisions for the
  owner and the lead; docs/progress.md lists them).

## 2026-11-28: the simulator's three sets (review N22)

How: `./runall.sh <tag>` in the simulator's output folder: the named
corpus with both judges (`named --model`), the quick set (`quick --model
--count 200 --shrink 0`) and determinism (`determinism --count 30
--model`), release build, the capped container (4 CPUs), on the shared
build server (load 36 to 48 on 64 cores during the runs). Wall time from
start to end, waits of the load guard included. No budget of 7.9 covers
the simulator; these are for planning runs and spotting a slowdown.

| Tree | Named (430 scenarios) | Quick (200 seeds) | Determinism (30 seeds twice) | All three |
| --- | --- | --- | --- | --- |
| sim-fix 7bcae51 (the previous entry's run, a busier machine) | | | | 1,868 s |
| sim-fix 7b2a348 | about 60 s (47,700 engine steps) | 543 s | 67 s | 675 s |

The review measured on 6a7efbc: the corpus test 12 s in release, the
whole hunt (408 runs, both judges) 158 s on one thread.

## 2026-11-27: missing, not yet confirmed

How: crates/store/tests/budgets.rs (release, a million entries, the
capped container), which now also plans the 100 changed files with 100
other files held as missing, and runs the confirmation's index check for
100 missing items. The server was loaded (the build of the synced tree
took 101 s against 60 s on quieter days), so compare within the run.

| | Figure |
| --- | --- |
| planner, 1,000,000 nodes, 100 changed (budget 50 ms) | 12.0 ms |
| the same with 100 items missing, not yet confirmed | 19.1 ms |
| confirmation's index check, 100 missing items | 9.1 ms (0.09 ms each) |
| planner, first sync of 1,000,000 nodes (budget 60 s) | 92.2 s (the load; nothing missing) |

What it costs and when: with nothing missing, nothing (one test of an
empty set per planned node). With items missing, each planned node
walks its folders up to the root against the set, plus one name lookup
for a node from Hearth's side: 0.07 ms per planned node here, a tree of
depth 2; it grows with depth, not with the tree's size. The executor
does the same walk per ready operation while something is missing. The
confirmation asks the (volume, file id) index once per missing item
when its quiet period ends, with each holder's row (and for a folder the
two folders' children): a few indexed reads, independent of the tree's
size. A full scan that the check asks for in the rare case it finds a
pairing the reads missed costs what any full scan costs.

## 2026-11-27: the planner after the rulings R20 to R41

How: the same benchmark (crates/store/tests/budgets.rs, release build, a
million entries), run on the commit before this work (main at c8a822e)
and after it, one after the other on the shared build server in the
capped container. The server was busier than on 2026-11-24 (load between
45 and 65, the build queue waiting on CPU), so the absolute times are
higher than the table below and only the two columns are to be compared
with each other.

| | Before (c8a822e) | After (branch core-rulings) |
| --- | --- | --- |
| planner, 1,000,000 nodes, 100 changed (budget 50 ms) | 15.8 ms and 5.8 ms (two runs) | 5.8 ms and 6.9 ms |
| planner, first sync of 1,000,000 nodes (budget 60 s) | 63.8 s and 62.6 s | 66.3 s (72.6 s before the change below) |
| database size | 473 MB | 473 MB |
| memory, idle and peak | 13 MB, 16 MB | 15 MB, 16 MB |

What changed on the planner's path, and what was done about it:

- Every node with a picture on Hearth is now asked whether its name
  there is one the planner leaves out (R21): one of the engine's own
  names, then the ignore rules. Before, only nodes that exist on Hearth
  alone were asked, and only for the ignore rules. In a first sync all
  nodes are of that kind, so the added work is the engine-name check.
  As first written it built each name's comparison key (72.6 s); it now
  compares an ASCII name in place and builds the key only for other
  names (66.3 s, within the noise of the two runs before).
- The first-sync figure misses its 60 s budget in all three columns of
  this day, before and after alike: the load, not the change. It is to
  be measured again on a quiet machine (the release runners) before the
  gates use it.

The scanner (not in this benchmark; there is no scan benchmark yet): a
folder found at another place than the tree had, or under another name,
is now read with everything below it, where before only the folder
itself was looked at. The cost is one listing of every folder below a
moved or renamed folder: for the plan's case of a folder with 100,000
files renamed on the device, 100,000 directory entries read and compared
with their rows, no hashing (the metadata is unchanged) and still one
request to Hearth. It is what makes a watcher's hint for something
inside such a folder safe to tell in any order. To be measured with the
real file system (budget: under 2 s for that rename).

Feed pages: applying a page asks the store once per page for the bases
marked as trashed on Hearth (an indexed query that is empty but for the
moments between a `trashed` marker and the local removal).
## 2026-11-27: the chunker `cdc1` (crates/chunk)

Budget (docs/sync.md 3.18, added to 7.9): cutting and hashing chunks
while the whole file is hashed, at least 400 MB/s a core with SHA
extensions; memory under 32 MiB.

How: `HS_CPUS=1 ci/cargo.sh run -p hearth-sync-chunk --release --example
throughput` (crates/chunk/examples/throughput.rs): one thread, a
container capped at one CPU, on the shared build server (AMD EPYC 9645,
20 virtual CPUs with SHA extensions) while its load average was between
54 and 68, so every figure is pessimistic and noisy. 256 MiB of
pseudo-random bytes in memory, passed over 8 times; and a 4 GiB stream
made as it is read, through `chunk_reader`.

Each column is one run, after one change, in this order: the plain
cutter; the cutter in four phase loops; the same with `Chunker::update`
in 64 KiB blocks (what the branch holds). Figures of one column are not
comparable with another's beyond what the load allows.

| | Plain cutter | Four loops | Four loops, 64 KiB blocks |
| --- | --- | --- | --- |
| SHA-256 alone (the floor; the pass hashes every byte twice) | 1,091 MB/s | 1,154 MB/s | 1,021 MB/s |
| cutter alone | 732 MB/s | 1,352 MB/s | 1,452 MB/s |
| whole pass, in memory | 290 MB/s | 330 MB/s | 399 MB/s |
| whole pass, 4 GiB through `chunk_reader` | 317 MB/s | 365 MB/s | 333 MB/s |
| peak memory of that run (VmHWM) | 3.0 MB | 3.0 MB | 3.0 MB |

The review of the branch measured the last form again on the same
machine (load average 44 to 57): SHA-256 alone 1,249 MB/s, cutter alone
1,417, whole pass in memory 370, through `chunk_reader` 303, peak memory
3.0 MB.

- Memory: met. 3 MB against 32 MiB: one 1 MiB read buffer, two SHA-256
  states, and 48 bytes per chunk found (a `Chunk`: offset, size, 32-byte
  hash). The whole of a 4 GiB file never sits in memory. The chunk list
  is the one part that grows with the file: a file that reaches
  `blocksChunksMax` chunks is about 4.8 MB of list (see the note on
  `chunk_reader`).
- Speed: not met. The whole pass ran at 399 MB/s here and 370 in the
  review, under the 400 budget by 0.25 % and 7.5 %: within 7.9's tenth,
  so it would not fail a build, but not the budget. Through
  `chunk_reader` it ran at 333 and 303 MB/s, which also counts making
  the bytes (a SplitMix64 per 8 bytes) and misses by more than a tenth.
  Both were on a machine whose cores were shared about three times
  over. On this machine the pass has little room: with SHA-256 at
  1,249 MB/s and the cutter at 1,417, one core doing two hashes and a
  cut tops out near 1 / (2 / 1249 + 1 / 1417) = 434 MB/s. On a quiet
  core of this kind (SHA-256 near 2 GB/s) it would be near 750 MB/s,
  but that is not measured. Not met until measured on a quiet machine:
  the release benchmarks on GitHub's runners (step 3) decide.
- The 64 KiB blocks made the in-memory pass faster (330 to 399) and
  the `chunk_reader` figure no faster (365, then 333): the reader's
  1 MiB pieces were in cache already, so that change is noise there.
- The remedy if it is missed there: hash the whole file and the chunks
  on two cores (the budget is per core). Nothing more is to be had from
  the cutter, which already runs faster than SHA-256.

Tests' speed (the test profile builds this crate and sha2 optimised):
the vectors 3 s, the fuzz cases with the tiny pieces 4 s, the 5
properties at 256 cases 13 to 32 s (with the load), at 2,048 cases 91 s.

## 2026-11-24: step 1, the store and the planner at a million entries

How: `cargo test --release -p hearth-sync-store --test budgets -- --ignored
--nocapture` (crates/store/tests/budgets.rs). A tree of 1,000 folders of
1,000 files each in a SQLite file, built through the store's own batches
of 5,000 nodes. Measured on the shared build server inside a container
capped at 4 CPUs, while the server's load average was between 60 and 95
(it runs many other jobs), so the times are pessimistic and noisy; memory
and size are not affected by the load.

| Budget (7.9) | Target | Measured | |
| --- | --- | --- | --- |
| planner, 1,000,000 nodes, 100 changed | 50 ms | 7 ms | met |
| planner, first sync of 1,000,000 nodes | 60 s | 40 s | met (136 s before the per-pass folder caches; see below) |
| database size at 1,000,000 files | 300 MB | 473 MB | missed by 58 % |
| memory idle at 1,000,000 files | 150 MB | 15 MB (the store and planner alone) | met, but see below |
| memory, peak | 400 MB | 17 MB (the store and planner alone) | met, but see below |
| writing the synced tree (not a budget) | | 84 to 90 s | |

What these figures do and do not cover:

- The planner figure for 100 changed nodes is the planner alone: 100
  decisions read through the SQLite store's indexes, about 70 µs each.
- The first-sync figure is one planning pass over a million nodes Hearth
  listed and the disk does not have: 1,000 folders to make and 998,999
  files that wait for their folder. With persisted, targeted waits the
  files are not planned again until their folder exists, so the whole
  first sync plans each node about twice. The first measurement, 136 s,
  read every folder's ancestors again for every file below it (selective
  sync, encryption and ignore checks); caching each folder's answer for
  the pass brought it to 40 s.
- Memory is the test process's resident size: the store (SQLite's page
  cache at its default 2 MB) and the planner. It does not include a host's
  scanner, transfers or HTTP, which come in step 3, so the budget is not
  yet proven for a whole client.
- The database is over its budget. Per file it holds three pictures with
  three hashes (32 bytes each), the name three times plus its comparison
  key, two 16-byte file ids and six indexes. Ways to bring it in, to be
  measured before choosing: keep the comparison key only where it differs
  from the name (most names are their own key on a case-sensitive
  volume); keep the base's hash only where it differs from the local
  one; a numeric remote id where Hearth's ids are numbers; drop the
  node-by-mount index in favour of the remote table's mount column. The
  plan's budget stands until then.

Tests' speed (debug build, same server): the core's 102 tests take about
45 s with 1,024 property cases each; the store's contract suite 6 s; the
crash test (8 killed writers) under 1 s.
