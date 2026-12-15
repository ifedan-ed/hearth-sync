# Review of E91 and E92 (branch engine-listings, 2026-12-16)

The second reader's findings on `git diff main...engine-listings` (main
4caeb20, head f66e5f7, main merged in): the end of an `e2ee_required`
listing in crates/core/src/engine/plan_pass.rs (`wait_ends_listing`),
the folder delete refused for a lock in crates/core/src/plan/mod.rs
(`Planner::under_whole_delete`), the test kit's Hearth refusing the
delete of a locked folder and of a locked file
(crates/core/src/testkit/remote.rs), the regression tests, the three
archived seeds and docs/sim-findings.md. Read against the contract at
the `CONTRACT` pin (fee1ab8, unchanged by the branch: 9.7, 14.2, changelog
(p) and (q)), the 13 guarantees and AGENTS.md. The model (crates/model)
was not opened.

Verdict: approved. Nothing blocks the merge; findings 1 to 3 are notes
that need no answer.

## Runs at f66e5f7 (the bench machine, the bench runner)

- `cargo fmt --all --check` clean; `cargo clippy --workspace
  --all-targets --locked -- -D warnings` and the same for `-p
  hearth-sync-sim --features model` clean.
- `cargo test -p hearth-sync-core`: 1,071 passed, 6 ignored (287 s), the
  two cut matrices among them; both matrices again alone in release
  (`cut_matrix`): 2 passed (22 s).
- `cargo test --release -p hearth-sync-sim --features model`: all
  passed (lib 184, the archive with the three new `fixed` seeds, the
  names corpus, determinism, the judges).
- Named set against its list: 1 of 2,566 failed, the one listed (M13),
  0 differences. Quick 0 to 199: 0 of 200 failed, 0 differences from
  its list.
- The reader's fresh range, 147200 to 147599: 4 of 400 fail (147526
  the world's I2 at `N2.TXT`; 147541, 147551 and 147599 the model's);
  main 4caeb20 run beside it fails the same four with the same lines,
  the same engine steps (185,470) and the same requests (88,474). This
  branch changes no outcome there. Older, not classed.

## E92: can anything go that the person did not delete?

The change lets the items below a folder listed `locked` go one by one
instead of waiting for the folder's one request. Every path that sends
then is the ordinary child-by-child path of 3.5 F, which already ran
whenever a folder was not deletable whole: a file's delete carries its
`If-Match` or hash (I3), a folder's carries the cursor and is sent only
when `deletable_whole` holds (every entry below in the base, unchanged).
So nothing new can be removed; what changed is only when the items the
person deleted are sent.

The reader's probes (a test file added to a copy, not kept; all passed):

| | Scene | Result |
|---|---|---|
| P1 | lock on one file; another person adds `d1/new.txt` while the lock stands | the new file stays on Hearth and comes down; the folder is made again on the device; the locked file goes when the lock ends; converged, nothing lost |
| P2 | lock on the folder; when it ends, another person adds `d1/new.txt` before the device's retry, unseen | the retried delete is refused 412 by the cursor, the new file stays and comes down; converged |
| P3 | the seed's retype (folder replaced by a file) and another person's file added in the locked folder | the other's file stays a file on Hearth and comes down; converged, nothing lost |
| P4 | another person edits a sibling the device deleted, before the device's own delete of it | the delete is refused by its condition; the edit stays and comes down; converged |
| P5 | lock on a file two folders down; the person deletes the top folder | everything unlocked goes; when the lock ends all of it goes; converged |
| P6 | E91: a refused top folder moved into another, back to the top renamed, then both into a folder Hearth holds | listed once while inside; listed again at the top; empty list and converged once under a folder Hearth holds |

The contract backs both changes of the test kit: 9.7, 423 "the entry
or anything below it" for a folder's delete, the entry for a file's.

## E91: the listing across moves, renames and permissions

The listing ends only at a wait, only when the item is no longer a
folder at the top of home without a place on Hearth. A rename at the
top is not a wait (`mkdir_remote` answers `NotReady` for the listed
folder), so the listing stays, as 6.6 rule 10 asks. Moved under a folder
Hearth holds, `mkdir_remote` sends it (unchanged); moved under a refused
folder it waits and its own listing ends (P6, the regression test with
a start and without). A share's permissions do not reach this listing:
`e2ee_required` is refused in the home mount only, and a move into
another mount is a split, a new node with no listing.

## Findings

### 1. One lock, a listing per folder above it (note)

P5: a lock on `d1/s/a.txt`, the person deletes `d1`. Three items are
listed `locked`: `d1`, `d1/s` and `d1/s/a.txt`. Each is true (each
delete was refused 423), they end with the lock, and nothing else is
listed; before the change it was `d1` and `stuck` lines. The person sees
one lock three times. Not required; worth a look when listings are
grouped (it is the same family as the seeds still open, 90935).

### 2. A folder moved back to the top sends one make (note)

P6: once moved inside another folder its listing ends, so a move back to
the top sends one `make_folder`, refused 403 and listed again. That is a
person's act, not a timer, a start or a rename at the top, so 6.6 rule
10 and `mkdir_remote`'s text still hold. Nothing to do.

### 3. The test's `rest` is a second `run_to_idle` (note)

crates/core/src/tests/e92_retyped_folder_delete_refused.rs copies the
test kit's `run_to_idle` with a one-minute horizon instead of an hour,
for the reason its comment gives (two slow retries alternating). It is
in a test and says why; a horizon argument on the kit's function would
serve both when the kit is next touched. Nothing required.

Merged by the reader.
