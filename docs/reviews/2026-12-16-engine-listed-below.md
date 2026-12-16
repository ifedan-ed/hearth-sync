# Review of the listings below what the device leaves out (branch engine-listed-below, 2026-12-16)

The second reader's findings on `git diff fd210f7...2844cee` (main
fd210f7 merged into the branch): E93 in `Planner::remote_filtered`, E94
in the policy's hold of `Planner::mkdir_remote` with
`at_a_pending_mount_place`, E97 in `Engine::commit`
(`path_listings_follow_a_policy_listing`) and the reader
(`below_a_folder_listed_for_the_policy`), the three regression tests,
the three archived seeds, docs/sim-findings.md and docs/progress.md.
Read against the contract at the `CONTRACT` pin (unchanged by the
branch), the 13 guarantees and AGENTS.md. The model (crates/model) was
not opened.

Verdict: approved. No finding blocks the merge; 1 was fixed by the
reader in the review's commit (documents only), 2 to 5 are notes.

## Runs at 2844cee (the bench machine, the bench runner)

- `cargo fmt --all --check` clean; `cargo clippy --workspace
  --all-targets --locked -- -D warnings` and the same for `-p
  hearth-sync-sim --features model` clean.
- `cargo test -p hearth-sync-core`: 1,083 passed, 6 ignored (302 s),
  the two cut matrices among them; both again alone in release
  (`cut_matrix`): 2 passed.
- `cargo test --release -p hearth-sync-sim --features model`: all
  passed (the archive with the three new seeds, the names corpus,
  determinism, the judges).
- Quick 0 to 199: 0 of 200 failed, 0 differences from its list. Named
  set: 1 of 2,566 failed, the one listed, 0 differences. `archive
  --model`: passed.
- The reader's fresh range, 171000 to 171399, on both heads: 2 of 400
  fail (171269 and 171273), on main fd210f7 the same two with the same
  lines, both the model's alone: `scenario[Run]+runner rule[Model]+...`,
  a device paused at the settled point (root) that the scenario never
  confirms: the kind of 74357, 90697, 92529 and 93787 (the plan's fourth
  piece, the runner and the generator). Totals 184,682 steps and 88,890
  requests here, 184,654 and 88,889 on main: no outcome differs. Not
  traced seed by seed.

## The fixes, each without its change

Each regression test was run on the branch with its fix taken out:

- The commit hook off (`path_listings_follow_a_policy_listing`
  returning at once): the E97 test fails at its first assertion,
  `[(E2eeRequired, "d5"), (NameClash, "d5/σοφίασ")]`, the clash read
  before the refusal left standing.
- The reader's hold off: the E97 test fails at the second read, the
  same two listings: the clash read again while the folder is listed.
- `plan/mod.rs` as on main: the E93 test lists
  `.DS_Store/n2.hearthtmp` beside `kept/n3.hearthtmp`; the E94 test
  keeps `(E2eeRequired, "p4")` where `(MountPlaceTaken, "p4")` is
  meant.

So each half of E97 is needed and each is tested.

## The commit hook, weighed

- Cost. For every node listing put or ended in a batch, one keyed read
  of that node's listing. Only when a folder becomes listed
  `e2ee_required` are the path listings read through
  (`path_problems`), which every read of a folder already does today.
  The reader's check walks up the local tree from the folder read (its
  depth in keyed reads), next to the `path_problems` read the reader
  already makes for every folder: nothing that grows with the tree's
  size per batch. Ending a listing queues one read of that folder
  through (see note 3).
- Hiding a listing that should show. While the top folder is listed for
  the policy nothing in it is sent, and the folder's listing is what the
  person acts on; I10 asks a listing per thing that cannot sync, and
  the folder answers for what it holds. Every way the listing ends puts
  the read back: its `DelProblem` (the retry of rule 10, E91's leaving
  the top, Hearth making the folder) and another kind replacing it
  (E94's `mount_place_taken`). A node that is gone has no folder to
  read, and its parent's read already drops path listings below folders
  no longer there. After a restart the listing is in the store and the
  start's read holds back as before; with the database lost (I12) the
  folder is refused again and listed again. I found no path that ends
  the listing and keeps the held items unlisted.
- The cut matrix. The extra `DelProblem`s are written in the same batch
  as the listing that causes them, so a cut keeps both or neither. The
  queued read is memory only: lost with a kill or a power cut, it is
  replaced by the start's read of the root. The matrices pass, in debug
  and in release.

## Findings

### 1. Two lines said what is no longer so (fixed by the reader)

docs/progress.md's entry still called 90935 "open for the listings
piece" in its first paragraph, though its own bullet fixes it as E97;
docs/sim-findings.md's section on 90000 to 93999 still said "None is
archived yet". Both corrected in the review's commit (documents only),
with the entry's last line naming this review.

### 2. E93 judges the folders above twice (note)

`IgnoreRules::is_ignored` already tries every folder above the path
before the item itself, so the new call on the folders above repeats
work the later call on the whole path does, for every entry of Hearth
at every plan. It must come before the engine's names are judged (an
engine name wins over the ignore list where the device syncs), so the
plain form is right; the cost is a second pass over the depth times
the rules, small beside the plan, and docs/performance.md has no
budget it nears. Worth measuring if the ignore list ever grows long.

### 3. Each rule-10 retry reads a refused folder through (note)

`retry_e2ee_refusals` ends every `e2ee_required` listing at each policy
item that is not `required`; the hook then queues a read of each such
folder through, and if that read runs before the folder is refused
again, its path listings show until the refusal takes them away. A
policy item is rare and the read is bounded by the folder; no
judge sees the brief listing at rest. If policy items ever come often,
the read could wait for the refusal's answer instead.

### 4. Only stored path listings are taken away (note)

The hook removes the path listings already in the store, not ones put
in the same batch as the folder's listing. Today no batch carries both
(a folder is listed for the policy by a step's answer or a plan pass;
path listings come from reads), so nothing shows it. A later change
that lists both in one batch would leave such an item listed; the
function's text could say so.

### 5. The classing of the unread seeds (note)

Reasonable. Of 90000 to 93999: the four engine faults are now E92,
E93, E94, E97; 90343/91805 is a real question between two rulings of
3.5 and rightly the lead's; the four the model alone fails and the two
the world's judge alone fails are put with their owners, observable
only. Of 74000 to 74399: 74193 and 74299 as the world judge's own and
74357 with the plan's fourth piece hold up; two are not yet a class:
74273 ("the model's, or a ruling") and 74345 ("to be replayed": the
empty path it describes would be the observation's, an O or E, not the
model's). They are written as open and none is listed, so nothing is
hidden by them; they need their class before any list carries them.
The simulator's own (74193, 74299, 74357, 91809, 90556) are to be fixed
there, never listed (AGENTS.md).

## Not done here

The Hearth repository's docs/todo.md and roadmap state line are the
coordinator's, as for the branches before.
