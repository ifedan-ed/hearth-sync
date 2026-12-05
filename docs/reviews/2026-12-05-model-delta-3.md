# Review of the model's fifth stretch (3523fd6 to 3c02761 on model-fix): interim

2026-12-05. The tenth review of crates/model, by a reviewer who wrote
none of it. Scope: `git diff 3523fd6 3c02761` (0edef9f, then the two
commits 3e129fc and 3c02761 added by the sync lead), and the lead's added
question on `admin refuse`. Nothing of crates/core was opened. This is
an INTERIM text: the three parts run as separate probes (the readings;
the device's own download and the 403 rules; I3 at a kept mount, one
marker and the smaller rules) had not reported when it was written, and
none of their findings is in it.

## Summary so far

| # | Kind | What |
| --- | --- | --- |
| 1 | Must fix, false green, older than the range | One `admin refuse` of an unrelated path, early in a run, turns off the exact settled outcome for the rest of the run: a person's rename undone with nothing sent, and the stand-in's `BaseAtCurrentPlace` (a rename undone on two devices after a lost answer), pass with 0 findings |

## 1. One refusal ends the exact outcome for the whole run

crates/model/src/outcome.rs:3082 and 3152 (`exact_windows`,
`blocked_ever`): `AdminOp::Refuse` (and `E2eeRequired { on: true }`,
`Deny`, `DenyEnd`, `NoTrash`, `InUse`, `InUseEnd`) sets `blocked_ever`,
and no later window of the run is compared with the settled outcome.
The generator draws every one of these words (generate.rs:795, 1161,
1190, 1197, 1213), so in that share of the property runs everything after
the first such step is judged by the general statements only.

What only the exact outcome catches, measured by a model mutant that
starts `blocked_ever` true (.work/logs/mut-exact-off.log): of the
stand-in mutants, `BaseAtCurrentPlace` (mutants 56 of 57 still caught);
of the regressions, 6 of 676 fail, every one a person's act undone or a
side left behind: `review9_finding_4_a_rename_the_rights_allow_is_not_undone_unsent`,
`ruling_403_companion_a_window_with_a_403_still_reports_an_undo_or_a_loss`,
`sim_e46_companion_a_renamed_out_folder_left_on_hearth_is_reported`,
`plan_ruling_companion_a_kept_creates_copy_sent_or_hearths_file_unheld_is_reported`,
`seed_11305_*`, `seed_286_companion_*`.

The runs (`review10_refuse_*`, probes_refuse.rs beside this file; log
.work/logs/refuse-3c02761.log), each with `admin refuse "zz-unrelated"
virus` as the first step and without it:

| Wrong run | As is | One refusal first |
| --- | --- | --- |
| Lap's person renames `Team/f` to `Team/g`; Lap moves it back and sends nothing | 4 (I7) | 0 |
| `BaseAtCurrentPlace`: a new file renamed into `D` after a lost answer, put back at `big.bin` on both devices and on Hearth | 6 (I7) | 0 |
| Hearth's new file never brought down, nothing listed | 2 (I8, I7) | 1 (I8) |
| A file nobody deleted taken off the disk and deleted on Hearth | 3 (I1, I7) | 1 (I1) |

So with one refusal anywhere a device may undo any person's move it had
the right to send and pass; loss of content and sides left apart stay
caught by I1 and I8 in these runs. The stand-in's own runs of the same
scenes with the refusal pass (0), so the probe is not a false red.

Can the exact outcome be kept beside a refusal? The 403 work shows the
shape: `Window::refused_places` sets aside only the refused write's
places (and makes the window inexact where a rename crosses their edge).
A refused path (and a denied path, a file in use) can be set aside the
same way, the item and what is below it, for every later window, with
the rest of the run exact; the e2ee policy by the mounts it binds. A
trash taken away is a whole-device condition and may keep the device's
windows inexact. Severity: must fix (the false green is of an act
undone, not of bytes lost, and it is older than the range).

## What ran (debug, the sync test machine)

- The suites at 0edef9f: lib 110, decision_table 92, mutants 57,
  properties 2, regressions 673, replay 1, review9 38 (the ninth
  review's twelve finding probes un-ignored, all passing), rulings 34
  (.work/logs/suites-0edef9f.log). Not yet run at 3c02761.
- The model mutant exact-off at 3c02761 (above), and the refusal probes
  at 3c02761.

## The earlier review's findings

Each of the ninth review's finding probes (1 to 9) passes at 0edef9f
(review9: 38 passed): closed for the runs they gave. Whether each fix is
wider than its ruling is the open work of the three parts above.

## Not yet in this text

Priorities 1 to 6 of the brief (the readings and the two guards'
mutants, the own download under a denial, the 403 rules, I3 at a kept
mount, one marker, the changed assertions), the mutant tables, and the
docs check, beyond these notes: the range changes the assertions of
three older tests only (`sim_43_a_conflict_copy_of_a_conflict_copy_is_reported`,
`sim_43_companion_*`, `nfs_a_mounts_folder_made_again_may_be_read_as_the_known_one`),
not 18; `seed_21844` puts the denial BEFORE the engine's write, where the
ruling speaks of a read refused after it and docs/model-needs.md says a
denied path takes no write; docs/model.md's E36 text (around line 2892)
still asks for a folder "that had known children", which the code no
longer asks since c2ef67d.
