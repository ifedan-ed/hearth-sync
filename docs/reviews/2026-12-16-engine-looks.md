# Review of the looks through `at_name` (branch engine-looks, 2026-12-16)

The second reader's findings on `git diff main...engine-looks` (main
05cc1bf, head d7de446, main merged in): `Engine::at_name` and
`rank_among_spellings` (crates/core/src/engine/exec/at_name.rs), the
looks moved onto it in crates/core/src/engine/exec.rs
(`back_at_its_name`, `pictured_still_at_its_name` before a folder's
making and a move, the check that a case-only rename was made), the
reader's sort in crates/core/src/engine/scan.rs, the tests in
crates/core/src/tests/at_name.rs, docs/decisions.md,
docs/performance.md, docs/core-design.md, the new rule in AGENTS.md and
docs/sim-findings.md. Read against the contract at the `CONTRACT` pin
(unchanged by the branch), the 13 guarantees and AGENTS.md. The model
(crates/model) was not opened. The answers go beside this file
(2026-12-16-engine-looks-answers.md), one by one.

Verdict: not approved. Findings 1 and 2 block the merge; 3 is to be
fixed before it; 4 and 5 are notes.

## Runs at d7de446 (the bench machine, the bench runner)

- `cargo fmt --all --check` clean; `cargo clippy --workspace
  --all-targets --locked -- -D warnings` and the same for `-p
  hearth-sync-sim --features model` clean.
- `cargo test -p hearth-sync-core`: 1,074 passed, 6 ignored (264 s),
  the two cut matrices among them; both again alone in release
  (`cut_matrix`): 2 passed (22 s).
- `cargo test --release -p hearth-sync-sim --features model`: all
  passed (lib 184, the archive, the names corpus, determinism, the
  judges).
- Quick 0 to 199: 0 of 200 failed, 0 differences from its list. Named
  set: 1 of 2,566 failed, the one listed, 0 differences. `archive
  --model`: passed.
- The reader's fresh range, 158800 to 159199: 2 of 400 fail (159023 and
  159033, both from the model's generator: `scenario[Run]+runner
  rule[Model]+I8[Model]` and `run[Run]`); main 05cc1bf run beside it
  fails the same two with the same lines. Totals 190,540 steps and
  90,314 requests here, 190,541 and 90,313 on main: no outcome differs.
  Not traced seed by seed (the kind is the one traced below).

## The totals of 145000 to 145399, traced

Each of the 400 seeds was run alone on both heads (`series quick
--model --first <n> --count 1`). The sums match the progress entry
(192,604 / 91,788 here, 192,642 / 91,806 on main). Two seeds differ, and
only those two:

| seed | here (steps / requests) | main | why |
| --- | --- | --- | --- |
| 145358 | 427 / 176 | 463 / 196 | `fault "Work" crash 30` on NTFS fires one disk call sooner |
| 145322 | 492 / 247 | 494 / 245 | `fault "Lap" crash 21` on APFS fires one disk call sooner |

No look turns a step back. In each seed the device on a volume that
folds case makes a folder on Hearth after its `crash <n>` is armed
(145358: Work makes `n4` at t130; 145322: Lap makes `Team/n4.txt` at
t209). The look before that making now lists the folder
(`pictured_still_at_its_name`, the cost docs/performance.md states), one
disk call more, so the n-th call, where the kill is armed, comes one
call earlier: 145358 dies at t205 (main: at t207, at a store write);
145322 dies at t246 before its upload chunk (main: after it). What
follows is the same work at other times:

- 145358: here Work's edit of `n1.txt` is sent before the web's edit
  arrives, and the web's edit then comes down over it (Work's version
  stays in Hearth's versions). On main Work, a step later after its
  slower restart, sends after the web's edit, is refused 412, and keeps
  its edit as `n1 (conflict Work, ...).txt`. Both are the rules of 3.5
  for the order each run had; nothing is lost in either; the judges and
  the model pass both.
- 145322: here the interrupted upload of `Team/n1.md` is asked its
  status after the restart and finished with its last chunks (two
  requests more); on main the chunk went before the kill. The same
  upload finishes; the conflict copy of `CON` that both runs make has a
  later time in its name here.

So the difference is AGENTS.md's "a change to how many disk calls a
step makes moves every fault a scenario arms at the n-th call", not a
lost or held write. The progress entry says otherwise (finding 3).

## Findings

### 1. A case-sensitive APFS volume is taken as one that answers for the asked spelling alone (blocking)

`at_name` skips the listing when `self.cfg.volume.case ==
CaseRule::Sensitive`, and its invariants, docs/decisions.md ("Known
limit") and docs/performance.md say that there "the `stat` answers for
the asked name alone". That holds for ext4, not for every volume the
engine accepts: `VolumeRules::from_facts` takes a disk with case kept
and `forms_one_name` true (APFS formatted case-sensitive, which still
compares names normalised) as `Sensitive` with `forms_distinct: false`.
There a `stat` of the NFC spelling is answered with the item held in
NFD.

What that breaks: the check that a normalisation-only rename was made
(`op_move_local`, the two-step rename after a stop). Main asked
`spelled_as_on_disk`, which listed the folder on every volume. Here, on
such a volume, the item still at its old form is found at the target,
`held.name == asked` holds by construction, and the operation is
finished without the second rename: seed 22981's fault again, for form
instead of case. The look before a delete also judges the ignore rules
on the asked spelling there, not the held one.

Fix: list where the volume may answer a `stat` of one spelling with an
entry held under another, which is `case != Sensitive ||
!forms_distinct`; correct the module's invariants, the decision and the
performance table to say so. A test needs the test kit's disk to hold
names as such a volume does (its `lookup` compares bytes whenever case
is kept), and a scene of the two-step rename stopped between its two
halves on it, failing before the fix.

### 2. The reason given for leaving `looked_at_file` and `looked_at` unmoved does not hold on NTFS (blocking)

docs/decisions.md: looks that take a file by number, size and times
"already refuse a file renamed since its picture, by its change time,
whatever name answered". crates/fs/tests/real_disk_identity.rs
(`the_change_time_moves_with_a_rename_and_with_a_hidden_edit`) asserts
that the Windows layer reports no change time (0 before and after a
rename). On NTFS, then, a file renamed by case alone to an ignored name
(`a.TMP` to `a.tmp`) after the plan is taken by those looks as the
pictured file: an upload sends its content to Hearth under `a.TMP`, and
a download's replace moves it aside and puts Hearth's content at
`a.TMP`, touching an item the device ignores (R16; the same kind as the
two faults this branch closes). The simulator cannot show it: the test
kit's disk moves the change time on every volume, NTFS's rules
included.

Either move those looks onto `at_name` too (whether a read still
pictures the item at its name), or give a reason that holds where the
change time is 0, with a scene on the Windows rules and a disk that
reports no change time. As it stands the decision's reason is untrue
for one of the two systems it is about.

### 3. The progress entry's explanation of the totals (to fix)

docs/progress.md: "so in some seed a look now turns a step back that
main let through". The trace above shows the opposite cause: the added
listing shifts two `crash <n>` faults by one disk call, on seeds 145322
and 145358. Replace the sentence with that, naming the two seeds, as
AGENTS.md asks of such a difference ("each difference classed").

### 4. The cost (note)

On APFS and NTFS a folder's making and a move each list the folder the
item is in; n moves in a folder of n entries read n^2 entries. For a
person renaming 10,000 photos in one folder that is 10^8 entries read,
beside 10,000 requests whose round trips already take minutes; the
listing is likely below the requests' time, but unmeasured. Acceptable
for this merge since correctness comes first and the remedy (the held
name of one entry from the disk layer, which both systems give) is
written down; it belongs in the Hearth repository's docs/todo.md under
this repository's heading as "measure on real Mac and Windows disks",
with the merge, so it is not lost.

### 5. Unicode rules (note)

Checked by reading: `at_name` and the reader both take the key from
`name_key` with the volume's rules, and choose among spellings by the
one `rank_among_spellings`; a link or special file is passed over in
both (the reader lists it before it takes the key, `at_name` ranks it
last). So `ß`/`ss` and the dotted capital I on APFS (full folding), the
dotless and dotted i and `ß` kept apart on NTFS (`Upcase`), and NFC/NFD
on APFS give the same entry in the look as in the read. On NTFS two
forms can stand side by side; when the asked form is absent and the
other present the `stat` finds nothing and `at_name` says the name is
free, as it does on ext4: the decision's "Known limit" names ext4 and
NTFS, which is right, but the module's text puts it under "where case
is part of the name" only; worth one line there.

# Second reading at e788ce8 (2026-12-16)

`git diff 996cf21..e788ce8` read whole against the answers
(2026-12-16-engine-looks-answers.md), the contract at the `CONTRACT`
pin (unchanged) and the 13 guarantees; crates/model not opened.

Verdict: not approved, for three small changes (R1 to R3 below); the
two blocking findings of the first reading are fixed. Once R1 to R3 are
in, nothing else stands in the way of the merge.

## Runs at e788ce8 (the bench machine, the bench runner)

- `cargo fmt --all --check` clean; clippy on the workspace and on `-p
  hearth-sync-sim --features model`, `-D warnings`, clean.
- `cargo test -p hearth-sync-core`: 1,078 passed, 6 ignored (263 s);
  the two cut matrices alone in release: 2 passed (22 s).
- `cargo test --release -p hearth-sync-sim --features model`: all
  passed.
- Quick 0 to 199: 0 failed, 0 differences. Named set: 1 of 2,566
  failed, the one listed, 0 differences. `archive --model`: passed.
- The reader's fresh range, 162000 to 162399: 6 of 400 fail (162093,
  162186, 162196, 162197, 162230, 162371); main 05cc1bf run beside it
  fails the same six with the same lines. Totals 193,698 steps and
  94,653 requests here, 193,755 and 94,735 on main.

## The answers

1. Fixed. `answers_for_another_spelling` is the right condition and
   the test kit's disk now holds names as APFS formatted
   case-sensitive does. On the scene not made: accepted. On such a
   volume a key is the NFC of the name, the planner compares places in
   NFC, and Hearth's names are NFC, so no rename of the form alone is
   planned and the two-step branch is not entered there; the condition
   closes the fault in any case, and the function's test holds it.
2. Fixed by moving every look that takes a person's file from its name
   onto `at_name`, with no reading of the item standing in for it. The
   three tests run on APFS's rules, on NTFS's, and on NTFS's with no
   change times; the answers say they fail with the look off. The rule
   below a parked folder (nothing there judged by the ignore rules) is
   what the reader does, which does not read such a folder.
3. Fixed for 145000 to 145399. See R3 for 151000 to 151399.
4. The todo line went to the coordinator; see R2.
5. Done.

## 151000 to 151399, traced

Every seed alone on both heads: the sums are the progress entry's, and
15 seeds differ (151006, 151017, 151024, 151144, 151157, 151176,
151177, 151202, 151221, 151236, 151274, 151315, 151346, 151360,
151388). All 15 pass on both heads; the eight failing seeds fail
alike. Each was replayed on both heads with the disk calls and the
journal written out after every step (a reader's patch to the
simulator, not kept):

- 14 seeds: a `crash <n>` or `power-cut <n>` fires at an earlier step
  here, because the looks list folders (an upload's look is a `stat`,
  a listing, and the look by readings). Examples: 151315, Desk on NTFS
  is killed after its look and before the rename of `f4.txt` into
  `d3` (main: after the rename), and makes the move after its restart;
  151236, Desk's power cut falls after the folder `Team/n7` is made and
  before its flush (main: after the flush), so the folder is lost with
  the cut and made again after the restart, one step sooner than main
  reads it. Every interrupted act is finished after the restart.
- 151360: a look that turns a step back, and rightly. Lap's upload of
  `n1.pdf/n2.jpg` waits offline; a `race remake` then has the person
  delete the file and make a new one at the name (a new number). Here
  the upload's look finds at the name an item that is not the pictured
  one, plans again and reads the folder, and the new file is planned
  as it is. Main sends the old operation again (it fails offline) and
  comes to the same file later. What follows differs in timing (whose
  conflict copy of `n1.pdf` is made), and both pass every judge.

No write is lost or held back in any of them.

## Required

### R1. A loosened count (AGENTS.md: no loosened check)

crates/core/src/tests/names_by_code_point.rs,
`a_name_left_that_no_spelling_waits_for_reads_no_folder`: `assert_eq!(listed_dirs, 0)` became
`assert!(listed_dirs <= 1)`. Each of the three moves pays exactly one
listing (the move's own look); with `assert_eq!(listed_dirs, 1, ...)`
the test passes at e788ce8 (the reader ran it on the bench machine). As
written, a change that dropped the move's look and read a folder for
the waiting spelling would pass. Pin it to 1, and bring the test's doc
comment ("reads no folder of the disk") into line.

### R2. The decision says two things about the cost's remedy

docs/decisions.md, the cost bullet: the held-name call "is to be in
the Mac and Windows disk layers before either ships", and in the next
sentence the remedy comes "if a measurement on those systems asks for
it ... Not done before it is measured". Keep the first (it is what
docs/performance.md and the answers say) and drop the second.

### R3. The progress entry on 151000 to 151399

It says all the differences are moved faults, untraced. Replace that
with the trace above: 14 seeds of moved `crash`/`power-cut` faults,
and 151360, where the upload's look turns back an upload whose file
the person deleted and made again, correctly.

## Notes

- The cost on APFS and NTFS is now a listing per file sent, replaced,
  removed or moved. In 151360 the device Old, whose upload waits in its
  group, looks again at every step it waits (here a `stat`, a listing
  and a `stat`; main a `stat`): a parked step's look is paid at each
  return. That belongs with the held-name call before the Mac and
  Windows clients ship; nothing is required here, since neither
  client exists yet and Linux pays nothing.
- The upload's look is made in `Planned` only. A rename after the
  session has started is the race any request has with the person; the
  file goes up under the name it had, and the read after it sends the
  delete. Nothing required.

# Third reading at ca69e8c (2026-12-16)

`git diff 1c1f682..ca69e8c` (main ec4af49, with E98, merged into the
branch at 186eb64). R1: `names_by_code_point` holds exactly one
listing, the move's own look. R2: the decision says one thing, the
held-name call before the Mac and Windows clients ship. R3: the
progress entry carries the trace of 151000 to 151399.

Runs on the merged head (the bench machine): `cargo test --release -p
hearth-sync-sim --features model` all passed (204); quick 0 to 199, 0
failed, 0 differences; named set 1 of 2,566, the one listed, 0
differences; `archive --model` passed. The reader's fresh range, 163000
to 163399: 6 of 400 fail (163001, 163041, 163097, 163203, 163253,
163305), and main ec4af49 run beside it fails the same six with the
same lines; totals 186,540 steps and 88,449 requests here, 186,526 and
88,443 on main, of the kind traced above (not traced seed by seed).

Verdict: approved. A note needing no answer: the test's doc comment
still ends "reads no folder of the disk"; the assertion's own comment
says the look's one listing is counted. Merged by the reader.
