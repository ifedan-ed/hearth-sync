# What the simulator found

Every engine or contract problem found by the simulator (or by the
mirror's first runs while it was being built), with the scenario that
shows it and where it stands. Observable behaviour only: what a person,
the disk or Hearth would see, never how the engine decided (the reference
model's author reads this page). Newest first.

Replay a named scenario with `hearth-sim replay
crates/sim/scenarios/<name>.txt` and an archived one with `hearth-sim
replay crates/sim/seeds/<file>.txt` (add `--model` for the second
judge), through `ci/cargo.sh run -p hearth-sync-sim --features model
--release --`.

## Open engine faults (reproduced on hearth-sync main ae4c094)

### E1. A case clash stays listed after the other name leaves Hearth

`scenarios/nextcloud/engine/case-clash-removed`. Hearth holds `A.txt`
and `a.txt`; the NTFS device holds `A.txt` and lists `a.txt` as "name
clash on this device with A.txt" (true). Then `A.txt` is deleted on
Hearth. After settling the device still lists `a.txt` with the same text,
although `A.txt` is gone from Hearth, and `a.txt` never arrives.

Guarantees: I8 and I10 (the model: the listing is untrue at step 26).
Suspected cause: a clash, once listed, is not looked at again when the
other name's entry leaves Hearth.

### E5. A move on Hearth out of a share into home is undone by the devices

`scenarios/nextcloud/moves/move-out-of-share`. `Team/f` (in a share) is
moved on the web to `g` in home; Hearth keeps its id, and the feeds say
`gone moved` in the share and an upsert in home (sync-api.md 6.3, 6.6
rule 4). The devices put it back: one creates `Team/f` again on Hearth
from its local copy and deletes `g` there; the other tries to delete `g`
(404) and to copy into `Team/f` (409). After settling Hearth and both
devices hold `Team/f` and no `g`: the person's move is reversed. No bytes
are lost.

Guarantees: I7 (the settled outcome reverses a person's move; the model,
step 63) and I8. Suspected cause: a `gone moved` in one mount and the
same id's upsert in another are taken as a remote delete and a new
remote file, not as one move (contract 6.6 rule 4).

### E6. A share that leaves and comes back is never synced again

`scenarios/nextcloud/permissions/share-leaves-and-returns`. While the
share is gone, its items are listed as "in a mount not synced" (not as
no longer available, R6). When the same share comes back (same mount
id), they stay listed so and nothing in it syncs again.

Guarantees: I8 and I10 (the model, step 45). Suspected cause: the
mount's "not synced" state is kept when the same mount id is listed
again.

### E7. Two remote names that one volume folds together stop the engine

`seeds/e7-store-constraint-sigma.txt` (APFS: Hearth holds `Σοφίας` and
`σοφίασ` in one folder) and `seeds/e7-store-constraint-sharp-s.txt`
(NTFS: `Straße` made on another device and `STRAẞE` made on the web).
The engine stops with a store error, "name key ... in n2 already held by
n3": it tried to record both names in one folder where the volume holds
one. Expected: one arrives, the other is listed as a name clash.

Guarantee: I11 (the engine stops with a store error: step 29 on APFS, 49
on NTFS) and I10. Suspected cause: two remote entries that the volume's
rules give one key are both placed under one local folder without the
clash check new arrivals get.

### E8. After the device's clock moves back, a file made offline is never uploaded

`seeds/e8-offline-upload-after-clock-back.txt`: a device offline makes
`Team/n1.pdf` in a share; its clock is moved back two hours; the network
returns. The file is never uploaded: not converged at settle (the
engine's own I8: local only, no remote, no base) and still not after
many simulated hours of its hourly retries. Also
`scenarios/regressions/sync-loop-clock-skew` (one device's clock three
years back) no longer settles within 20,000 steps on ae4c094; the same
family, not yet shrunk apart.

Guarantees: I7 and I8 (the engine's I8 at step 23). Suspected cause: the
pending upload's retry time, set before the clock moved back, lies hours
in the device's future and is not brought forward when the network
returns; why it is not tried even then is not known.

### E9. A folder made on Hearth whose answer was lost is asked for for ever

`seeds/e9-mkdir-retry-loop.txt`. After a restore and a lost answer, the
device sends `POST /sync/folders` for `d2/d10` again and again, each
answered 409 `exists` with the folder's entry (a folder: 8.5 says adopt
it). It never settles.

Guarantee: I7 (not settled within 20,000 steps; first repeat at step
76). Suspected cause: a 409 `exists` whose entry is the wanted folder is
not adopted after a lost answer (contract 8.5).

## Closed

- E2 (two folders differing only in case: a child listed `Stuck`):
  passes on ae4c094.
- E3 (a refused local move left in place): an engine fault by ruling
  R18; fixed in ae4c094 (`remote-move-forbidden-rolled-back` passes).
- E4 (the convergence check failing while Hearth's hash is unknown): an
  engine fault by ruling R19; fixed in ae4c094.
- K1 (the mirror's first CI run: a property test of the core failing on
  all three systems, a "stuck" item after a remote folder move and
  delete, and a store constraint after two local moves): fixed in
  9ff9aa8. E7 is the same kind of store error reached another way.
- K2 (the contract amendment 2026-11-24 (b)): the engine follows it
  since 9ff9aa8; the simulated Hearth follows it, and (c), which changed
  no answer.

## Awaiting the rulings' merges in the model (not engine faults)

- R16: ignored names (`*.tmp`, `*.hearthtmp`, `~$*` and the rest of the
  default list) are outside sync and not listed; the model still expects
  them synced or listed (`names/*`, and the model's I1 on `x.hearthtmp`).
- R4: two local names differing only by normalisation; the engine's
  `name_clash` is true; the model's checker judged it untrue.
- R10: the model maps paths through listed names; the simulator's world
  check does already.
- R17: done in the simulator (the model's holding area is
  `.hearthsync/held/`, `.hearthsync/tmp/` and `*.hearthtmp`).

## Judges' disagreements still to rule on

### J4. The model's I2 at the middle of a swap

`scenarios/nextcloud/conflicts/edit-both-sides` and every scenario where
a local edit meets a remote one. The engine replaces the file by an
atomic swap and the replaced, unsynced content then waits in
`.hearthsync/tmp/` until it is compared and made a conflict copy in a
later step (sync.md 3.7, steps 4 and 5). The model's I2 reads the step in
between as "an unsynced content replaced and nowhere visible". The
engine's own I2 and the world check pass, and the conflict copy is on
Hearth at settle. By R17 the file is held during that window; whether I2
allows the same window is for the arbiter.

## The quick set on ae4c094, not yet triaged

200 seeds (0 to 199), 303,274 engine steps, 123,510 requests, 97 crashes
and 663 settles: 106 failed. By first finding: the model's I2 39 (the
J4 pattern among them), the model's I1 15, not settled within 20,000
steps 12, paused for a mass change the scenario never confirms 9, the
model's I10 8, a device's disk differing from Hearth at settle (world
I8) 7, the model's I8 5, the model's I7 6 (5 of them a feed read after
settling), E7 2, the model's I12 2, the model's I3 1. Each is to be shrunk, replayed and
classed as an engine fault, a simulator fault or a disagreement of the
judges before it is reported; until then the Forgejo CI runs the quick
set without failing the build (the simulator's tests do fail it).
