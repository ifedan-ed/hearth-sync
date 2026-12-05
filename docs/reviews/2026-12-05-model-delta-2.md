# Review of the model's fourth stretch (0ba826b to 2d15e0e on model-fix)

2026-12-05. The ninth review of crates/model, by a reviewer who wrote
none of it and changed none of it. Scope: `git diff 0ba826b 2d15e0e`.
crates/core was not opened; of the engine's branch only the section "A
folder's identity" of docs/core-design.md was read, as a document.

IN PROGRESS: pushed early for the blocking finding below. The rest
follows in this file.

Probes: docs/reviews/2026-12-05-model-delta-2/probes.rs, built as
crates/model/tests/review9.rs (which includes it).

## 1. Blocking, false green: on `nfs` a mount's folder made again with only new names is accepted as the known folder

crates/model/src/readings.rs:205 (`reading`, the `deleted` arm):

    let new_acts = if deleted {
        // Made again: read as the known folder, its content changed.
        same_folder_acts(&s0, &s1)

Every window in which the person deleted the mount's folder and a
folder stands at its name at the end gets the reading "the known
folder, its content changed", whatever the new folder holds. The
document of record gives that reading to three disks only: the folder
made again empty (limit 1), with an entry under a name the mount had
(limit 2; limit 4 for a departed share's leftover), and the folder of a
mount synced empty (limit 5). Of the remaining disk it says, for a
volume without birth times as for any other: "made again with only new
items it is the person's (`mount_root_missing`, `mount_place_taken`,
nothing sent, nothing deleted on Hearth)", and "a folder made again
with only new items never passes the look".

    device "Lap" nfs +0
    mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
    web create "Team/a" c1 / "Team/b" c2 / "Team/c" c3
    settle
    fault "Lap" offline
    "Lap" delete "Team"
    "Lap" mkdir "Team"
    "Lap" create "Team/secret" c9
    fault "Lap" online
    settle

A device that then sends `DeleteFile` for `Team/a`, `Team/b`, `Team/c`
and creates `Team/secret` in the share: 0 violations on `nfs` (on ext4:
five I3, two I10, three I1). The share's files are deleted for everyone
and the person's file, which they never put into the share, is in it.
None of the five limits is this run.

The author's own test pins it:
`nfs_a_mounts_folder_made_again_may_be_read_as_the_known_one` uses the
acts `MADE_AGAIN` (the folder made again with `n`, where the mount had
`a`) and asserts 0 findings.

The reading "the known folder" is open only where the folder at the
window's end is empty (but for what sync leaves alone), or holds an
entry under a name a known child had (as the volume compares names), or
the device knew no child of it.

`review9_finding_1_a_mounts_folder_made_again_with_only_new_names_is_not_read_as_the_known_one`
(ignored; fails on 2d15e0e). Log: .work/logs/probe-01.log on the
reviewer's worktree (`n1 nfs: 0 violations`).
