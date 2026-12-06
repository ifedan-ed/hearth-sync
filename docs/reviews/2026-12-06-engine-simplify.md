# Review of engine-simplify at 74964c0 (2026-12-06)

One pass by a second helper, read-only, on the diff of crates/core from
main to 74964c0 (the four changes of docs/plans/engine-simplify.md), data
loss first. Nothing was built or run by the reviewer. Its findings, and
what was done with each on the branch.

No data-loss path was found. Checked and found sound by reading: the
engine's own names (`is_own`, `move_own`), `download_swap`, `delete_take`
and `delete_examine`, `keep_what_would_be_removed`, the edge cases of
`left_their_names`, `back_at_its_name` (it can only prevent a delete),
the two makers of a base, `forget(HearthPast)`, the life of `mass_agreed`,
the count and the question.

| # | Class | Finding | Done |
|---|---|---|---|
| 1 | blocking (a hang, no loss) | `back_at_its_name` turned a delete on Hearth back for ever when what stands at the name is nothing a read pictures there: a symbolic link, a special file, an ignored item, an item of the other kind. | Fixed: only a file or folder of the base's kind under a name the rules do not ignore counts. Scene `looks_and_bases::something_no_read_pictures_at_the_name_does_not_hold_the_delete`, failing before (.work/f-old-look.log) and passing after (f-new-look.log). |
| 2 | must fix | The rest check runs only with an empty journal, and the wakes it replaced are gone: while an operation backs off for long (a mount held back for days), a listing that ended elsewhere is found only when the journal empties. | Not changed: it is the stated limit of change 1 (docs/decisions.md). Open. |
| 3 | must fix (suspected) | The rest check asked about every node with one planner, whose taken names passed from one node to the next. | Fixed: `Planner::drop_claims` before each node. |
| 4 | note | The rest loop has no bound of its own if the rest check and the pass ever disagree. | Open; none found beside 3. |
| 5 | note | An item put back while Hearth's delete of it is not yet heard is now the same item, so that delete then removes it (before: it went up as new). | As decided: the file at its path is the file (Nextcloud, Dropbox); written in docs/decisions.md. |
| 6 | note | `left_their_names` is skipped when the folder holds as many new items as items that left. | Open (the shortcut that keeps a folder's read cheap). |
| 7 | note | Vocabulary left unused: `Trashing`, `no_trash`, the trash call of `Fs`, the removal approvals, the store's rows of the old guard. | Their texts say so now; removal needs a new schema version (docs/progress.md). |
| 8 | note | `is_own` is wider than its callers need. | Open. |
| 9 | note | The scan asks the store for every listing at each folder read where it asked a set in memory. | Open (a count in the store would do). |
| 10 | note | The plan named functions otherwise than they were built. | Fixed in docs/plans/engine-simplify.md. |

Found while fixing 1: the run's count of removals counted a file once per
plan of its removal, so one file sent round by a refusal a hundred times
would have been asked about as a hundred removed. The count is by node
now (`run_removals`).
