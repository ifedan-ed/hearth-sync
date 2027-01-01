# Engine simplification (branch engine-simplify, from main f8fc2a2)

> A plan of 2026-12-06, kept as history. Where things stand today:
> [README.md](../../README.md) and [progress.md](../progress.md).

The owner's decision of 2026-12-06 on the design review of the same day:
four structural changes, then the engine's known issues. No rewrite of the
planner's table, the journal, the model or the simulator.

## What is deleted, and what replaces it

| Step | Deleted | Replaced by | Proof |
|---|---|---|---|
| A. Mass changes and outside storage | The mass-change guard of R1 (per mount and side, counts kept in the store, quiet day, approvals carried item by item, the sweep and the turn-back, the count ahead by marks: about 1,300 lines of plan_pass.rs and their hooks in exec.rs, mod.rs, remote_sync.rs). R56's exception: the computer's trash for outside storage, with `Trashing`, `no_trash`, "Remove" approvals. | One rule, as Nextcloud's client (`deleteFilesThreshold`): a pass that would remove more than `mass_change_count` files (100) pauses once; "go on" lets the run go until the engine next rests; "keep" drops the bases of what would be removed, so both sides restore it (Nextcloud's "restore files"). Outside storage is asked about before it syncs (the mount's `prompt: ask`, as Nextcloud's `confirmExternalStorage`), then follows Hearth like any folder (R55 everywhere). | New scenes `mass_removal.rs`; the scenes of the old rules rewritten or listed as removed below; core suite. |
| B. Waits and labels decided again | The ways (`watching`, `watched_by`), `stall_replanned`, `with_problem`, the wakes of other items placed by hand in `commit` and beside single fixes. | At every pass that would rest (nothing dirty, journal empty), every waiting item and every item the planner listed is decided again, once; only a pass that then changes nothing rests. Whether an item is listed is read from the store. The store's own wake (a node waits for a node; that node changes) stays, as the fast path. | Core suite; scenes that asserted the removed wake counts rewritten to the outcome. |
| C. One owner for memory | Clearing spread over `forget_node`, `drop_held_of_mount`, `confirm_replaced_root`, `forget_remote_history` and single fixes. | `Engine::forget(Void::Item | HearthPast | DiskPast)` in `engine/memory.rs` (planned as two functions; built as one with three cases): it names every field of the engine (an exhaustive pattern), so a new set does not compile until it is given its place. | Core suite; a scene per function that fills every set and finds them empty. |
| D. Looks enforced by types | Direct calls of `fs.rename_noreplace` and `fs.exchange` from operations; base rows built in place at 20 sites. | `Looked`, a value only the look returns and the rename wrappers take; `SyncedRow::of_disk` and `SyncedRow::of_hearth`, the two makers of a base, each taking its evidence (planned as one, `agreed`); a stat of the name just before every delete on Hearth. | Core suite (rv8_looks, rv8_crash_looks); it no longer compiles without a look. |
| E. Known issues 1 to 8 | Whatever A to D did not already remove. | The pattern of Nextcloud, MEGA or Dropbox, one entry each in docs/decisions.md. | A scene per issue, failing before. |

## Order

A first (it removes the most code the other steps would otherwise have to
carry), then B, C, D, E. Each step: fmt, clippy, the core suite on the bench machine;
lines removed and added reported. At the end: the closing pieces, one GitHub
run, the simulator's quick set 0..199 and the named set, one read-only review
of the diff (data-loss paths first).

## Model and simulator

Touched only where a removed rule changes what they expect: the model's R1
check and the simulator's judge of the mass question follow the new rule;
the scenarios of the computer's trash on outside storage follow R55. Each
change is listed in docs/progress.md.

## Scenes of removed rules

Listed in docs/progress.md with the step that changed them: rewritten to the
new behaviour where the scene still says something, removed by name where it
asserted only the removed mechanism (a quiet day, an approval carried, a
per-mount line).
