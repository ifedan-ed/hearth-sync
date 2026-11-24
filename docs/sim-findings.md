# What the simulator found

Every engine or contract problem found by the simulator (or by the
mirror's first runs while it was being built), with the scenario or seed
that shows it and where it stands. Observable behaviour only: what a
person, the disk or Hearth would see, never how the engine decided (so
this page can be read by the reference model's author). Newest first.

Replay a seed with `hearth-sim seeds <n>` (add `--from-model` for the
reference model's generator) and a saved scenario with
`hearth-sim replay <file>`; both through `ci/cargo.sh run -p
hearth-sync-sim --features model --release --`.

## Engine faults (confirmed on hearth-sync main 9ff9aa8)

Each replays from the named scenario given (`hearth-sim replay
crates/sim/scenarios/<name>.txt`, `--model` for the second judge).

### E1. A case clash stays listed after the other name leaves Hearth

`nextcloud/engine/case-clash-removed`. Hearth holds `A.txt` and
`a.txt`; the NTFS device holds `A.txt` and lists `a.txt` as "name clash
on this device with A.txt" (true). Then `A.txt` is deleted on Hearth.
After settling, the device still lists `a.txt` with the same text,
although `A.txt` is gone from Hearth, and `a.txt` never arrives on the
device. Judged untrue by the model's I10 and not converged by the world
check. Status: open, for the engine's helper.

### E2. Two folders that differ only in case: a child is reported "stuck"

`nextcloud/engine/case-clash-on-hearth`. Hearth holds folders `Dir`
and `dir` and `Dir/x`. On the NTFS device the engine lists `Dir` as a
name clash (true) and `Dir/x` as `Stuck` ("waiting for another item
that cannot change; reported as a fault"), the kind the engine itself
uses for a state with no way forward. On APFS (the other order) the same
scenario settles cleanly. Status: open.

### E3. A local move that Hearth refuses is left in place, not undone (ruling R18)

`nextcloud/engine/remote-move-forbidden-rolled-back` (a move into a
folder Hearth answers with 403) and `nextcloud/permissions/read-only-share`
(a folder renamed inside a read-only share). The device keeps the item
where the person moved it and lists it ("no permission", "not uploaded:
the folder is read-only"); Hearth keeps it at the old place, so the trees
differ for good. sync.md 3.5 and ruling R18 (3.17): undone on the device,
listed only if it cannot go back. Status: an engine fault by R18; the
engine's helper has the ruling.

### E4. The engine's own convergence check fails when Hearth's hash is unknown (ruling R19)

`nextcloud/engine/remote-change-hash-unknown`,
`nextcloud/engine/server-mtime-only`. A file changed on Hearth's storage
behind its back has `hash: null` until Hearth hashes it. The engine
downloads it and verifies it by size and etag as the contract allows
(section 7), and records the content it computed; but
`guarantees::i8_converged` then reports the file not converged ("remote
... None"), so a quiet, correct device fails I8 until Hearth's hashing
job runs. Ruling R19: an unknown hash is not a difference when the
device's hash equals the synced one and the etag and size are the
verified ones. Status: an engine fault by R19 (its check); awaiting the
engine's merge.

### E5. A move on Hearth out of a share into home is undone by the devices

`nextcloud/moves/move-out-of-share`. A file `Team/f` (in a share) is
moved on the web to `g` in home; Hearth keeps its id, and the feeds say
`gone moved` in the share and an upsert in home (sync-api.md 6.3, 6.6
rule 4). Both devices then put it back: one creates `Team/f` again on
Hearth from its local copy and deletes `g` on Hearth; the other tries to
delete `g` (404) and to copy into `Team/f` (409). After settling, Hearth
and both devices hold `Team/f` and no `g`: the person's move is
reversed. No bytes are lost (the content is in `Team/f` and the trash).
Status: open.

### E6. A share that leaves and comes back is never synced again

`nextcloud/permissions/share-leaves-and-returns`. While the share is
gone, both devices list its items as `NotSelected` ("in a mount not
synced"), not as "no longer available" (ruling R6: `no_longer_shared`).
When the same share comes back (same mount id), the items stay listed so
and nothing syncs in it again: a file made in it on Hearth afterwards
would never arrive. Status: open.

## Awaiting the rulings' merges (not faults of the engine)

- R4 (`names/from-ntfs-to-hearth`, `names/from-fat-to-hearth`): two
  local files differing only by Unicode normalisation; the engine lists
  one `name_clash` (true by R4); the model's checker judged it untrue.
  The model changes.
- R16 (`names/*`, the corpus name `*.tmp`): ignored names are outside
  sync and not listed; the model expected them synced or listed. The
  model and the simulator change (the simulator's world check already
  leaves ignored names out).
- R17: the simulator's adapter now gives the model, as the device's
  holding area, the hashes in `.hearthsync/held/`, `.hearthsync/tmp/`
  and `*.hearthtmp` files (done here).
- R10: the world check compares an item Hearth renamed to a name this
  device cannot hold under its old local name, contents included (done
  here); the model changes.

## Judges' disagreements still to rule on

### J4. The model's I2 at the middle of a swap

`nextcloud/conflicts/edit-both-sides` and every scenario where a local
edit meets a remote one. The engine replaces the file by an atomic swap
and the replaced, unsynced content then waits in `.hearthsync/tmp/`
until it is compared and made a conflict copy in a later step (sync.md
3.7, steps 4 and 5). The model's I2 reads the step in between as "an
unsynced content replaced and nowhere visible". The engine's own I2 and
the world check pass, and the conflict copy is on Hearth at settle. By
R17 the file is held during that window; whether I2 must allow the same
window is the arbiter's question.

## Known before the simulator ran

### K1. A random-changes property test of the core fails on all three systems

The mirror's first CI run (GitHub, run 45463552021, commit 3c7461f, the
same code as Forgejo dca7f7b) ran the core's own property tests with
2,048 cases instead of 1,024 and failed the same test on Linux, macOS and
Windows: `tests::props::random_changes_on_a_case_insensitive_volume`.
Nothing in it is specific to an operating system (the test uses the
core's fake disk); the larger case count found it.

- Linux and macOS: after a remote folder move followed by a remote
  delete of that folder, an item stays listed as "stuck: waiting for
  another item that cannot change". Shrunk: `remotes = [Move(2,0,0,2),
  DeleteFolder(2)]` and `[Move(1,0,2,2), DeleteFolder(1)]`.
- Windows: two local moves made the engine write a database row whose
  folder already held that name key ("name key f.txt in n2 already held
  by n3"); the engine stopped with a store error. Shrunk: `locals =
  [Move(0,0,0,1), Move(1,2,0,2)]`.

Status: fixed by the core's helper in hearth-sync 9ff9aa8 (with four
more faults found at 20,000 cases).

### K2. The contract amendment of 2026-11-24 (b)

The simulated Hearth follows the amended contract (docs/sync-api.md in
the Hearth repository, changelog "2026-11-24 (b)"): a folder leaving a
mount gives one marker, for itself; a move inside a mount leaves a marker
delivered only when its entry has left the mount by the time the feed is
read; `list` is set on every folder placed by a move or a restore after
the cursor. The engine and its `CONTRACT` pin move to that text in the
core author's next merge. Until then a disagreement on exactly these
points was expected until 9ff9aa8, which moved the engine and its
`CONTRACT` pin to (b); since then both follow the same rule.
