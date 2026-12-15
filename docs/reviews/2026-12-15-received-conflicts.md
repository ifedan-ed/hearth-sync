# Review of the received conflict copies (branch received-conflicts, 2026-12-15)

The second reader's findings on `git diff main...received-conflicts`
(crates/cli only; head 41de322). Read against the contract at the
`CONTRACT` pin (sync-api.md, I9: no server mark for a conflict copy),
the 13 guarantees and AGENTS.md, "The real clients". The engine and the
store are not changed, and the new code only reads the store, so no
guarantee is touched; what is at stake is whether `status` tells the
person the truth. The answers go beside this file
(2026-12-15-received-conflicts-answers.md), one by one.

Run on the bench machine (the bench runner, head 41de322): `cargo test -p hearth-sync-cli`
55 passed, 1 ignored; `cargo clippy -p hearth-sync-cli --all-targets
-- -D warnings` clean; `cargo fmt --all -- --check` clean.

Verdict (first reading): not approved. Findings 1 and 2 block the merge; 3 to 5 are
to be fixed or answered before it; the notes need no answer.

## Blocking

1. A person's own name is taken for a conflict copy.
   `names::looks_like_conflict_copy` is `name.contains(" (conflict ")`.
   Until now it only served the core's guarantee check on copies the
   engine made itself, where the name is always `conflict_name`'s; here it
   judges names anyone typed on any device. "Meeting (conflict with
   Bob).docx" or "Essay (conflict resolution notes).pdf", downloaded
   once, is listed among the conflict copies for good, and the desktop's
   Conflicts page offers it as one to resolve. The module's text says
   "the name `conflict_name` makes", which the test does not check. The
   exact reader exists: `strip_marker` in names.rs reads the marker from
   the end (the time, the optional number, the label, which may hold
   brackets), written for this same confusion (review-core7, finding 3).
   Wanted: a public exact test built on it (`strip_marker` of the name,
   or of its stem before `split_extension`'s extension, for the word
   `conflict`), used here; and, if it replaces `looks_like_conflict_copy`
   in the core, the core's runs AGENTS.md asks for a core change (the
   guarantee check is the other caller). A test in received.rs: "Meeting
   (conflict with Bob).docx" and "a (conflict x).txt" are not noted;
   "Budget (conflict Laptop (work), 2026-11-25 14.03.22 2).xlsx" and a
   name with no extension that ends in the marker (`p6 (conflict Lap, 2026-11-25
   14.03.28)`) are.

2. A node stays listed whatever its name becomes, and an id can name
   another database's node.
   The set is by node, and `prune` drops a node only when it has no
   local path. (a) The usual way to resolve a conflict by hand is to
   rename the copy over or beside the original ("notes (conflict ...).txt"
   becomes "notes.txt" after the old one is removed): the node stays,
   and `status` lists "notes.txt" as a conflict copy until the file is
   removed. (b) The state database is a cache that may be deleted by
   hand (I12): deleting `state.db` alone leaves `received-conflicts.json`
   behind, and its numbers then name whatever nodes the new database
   gives those numbers, so ordinary files are listed. `STATE_FILES`
   covers only the client's own removals. Wanted: `listed` and `prune`
   read the node's present name and keep a node only while that name is
   a conflict copy's (finding 1's test); one check answers both. Tests in
   host/tests.rs: the received copy renamed to a plain name leaves the
   list (and the file); a `received-conflicts.json` naming a node whose
   file has a plain name lists nothing.

## To fix or answer

3. A copy that arrives by a move is not listed. Only a finished
   `Download` is noted. A copy another device makes with
   `ConflictAsideRemote` (a Hearth file stepping aside for a folder of
   its name, R11) reaches every device that already held the file as a
   rename of a synced node (`MoveLocal`), so it is listed on none of
   them. A rename on Hearth into an exact conflict name, by another
   client, arrives the same way. Wanted: a finished move whose node now
   has a conflict copy's name is noted as well (with finding 2 the name
   is the test, so the op kind need not be), and a test; or an answer
   saying why not.

4. Copies the host never sees finish. A download that the engine's
   journal recovery finishes during `start_engine`, before the first
   look, and every conflict copy already on the device when this version
   is installed, are never noted. Say so in the module's text and in
   docs/client.md, or note them (for example, on a start, the names of
   the nodes already synced, checked once with the exact test).

5. The temporary file is not a state file. `save` writes
   `received-conflicts.json.tmp` and renames it; a crash between the two
   leaves it, and `remove_state` (connect, disconnect, `--forget`) does
   not remove it, so a forgotten device leaves it in the home. Wanted:
   the temporary name in `STATE_FILES` (or a constant beside `FILE`
   that `remove_state` also removes), and the home test that checks
   what `forget` leaves.

## Notes (no answer needed)

- Atomic writes and concurrency: only the `run` that holds the home's
  lock writes the file, from the loop's thread; `status` asks that
  process through the socket and never reads the file; `connect` and
  `disconnect` remove it under the lock. Temporary file, `sync_all`,
  rename: a reader never sees half a file. The folder is not synced
  after the rename, so a power cut may bring back the last list; for a
  list that is only shown and rebuilt by the next change that is
  acceptable, and the module's invariants could say it.
- Growth: the set holds only nodes noted and still present; after
  finding 2 it is bounded by the conflict copies on the device. `prune`
  costs one path read per noted node per step that worked, small while
  the list is.
- `status` across versions: `StatusReport` gains no field;
  `conflicts` only holds more paths. An old `status` against a new `run`
  and the reverse both read as before.
- Fresh start (`fresh_start`) reopens the same database, so the numbers
  stand; `connect` and `disconnect` remove the file with the database.
  Correct.
- The name is cut from the displayed path (`path.rsplit('/')`); the
  node's own name from the store would not depend on how a path is
  displayed. With finding 2 the name is read from the store anyway.
- A false positive is shown, never acted on: the module says the name
  decides nothing about sync, and nothing in the change does.

## The re-reading (head a58a106): approved

Read again: the whole diff from main, the answers beside this file, and
now the core's part (`names::looks_like_conflict_copy`). Each finding is
fixed with its test, as the answers say:

1. The core reads the exact marker (`strip_marker`, before the
   extension or at the end of a name without one). Every name
   `conflict_name` makes is read back as a copy's (asserted in the
   property `conflict_names_are_always_valid`), so the other caller,
   I9's check of the engine's own copies, accepts what it accepted
   before and only refuses names the engine never makes; no public type
   changed. `finding_1_a_conflict_copy_is_known_by_its_exact_marker`.
2. `copy_path` reads the node's present local name at every note,
   listing and prune. Tests for the rename and for numbers naming plain
   files.
3. Finished moves are noted as downloads are; the name decides.
4. A home without the list reads the store whole once; a damaged file
   is read as none and scanned again.
5. The temporary file is a state file, with the forget test.

Run on the bench machine (the bench runner, head a58a106): cli 59 passed, core 1,058
passed (release), clippy (cli and core, all targets, `-D warnings`) and
fmt clean; `test --release -p hearth-sync-sim --features model` all
passed; the quick set, seeds 0 to 199, 0 failed and no difference from
its list. A fresh range, seeds 71000 to 71399: 4 failed (71053 I7, a
hang; 71061 I1 and I2, the model alone; 71148 I1, the model alone;
71282 I10, the model alone). main (dc16e22) on the same range fails the
same four seeds with the same steps and requests counted (204,669 engine
steps, 89,582 requests on both), so none comes from this change, which
alters no engine decision. They are not classed here; they go to
docs/todo.md in the Hearth repository for the simulator's owner.

The mutation check was not run: the judge's change only narrows which
names I9 accepts, and the unmutated engine passing the named scenarios,
the archive and both quick ranges as on main shows it still accepts
every copy the engine makes.
