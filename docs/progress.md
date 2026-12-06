# Progress

Newest first. What was done, what is half done, what is next.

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
