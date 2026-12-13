# hearth-sync-model: the reference model

The reference model and one checker per guarantee,
with a seeded scenario generator, a plain-text scenario format and a
shrinker (below, "Checking the engine against it"). It depends on no other crate here.

## Checking the engine against it

The engine is tested against a reference model (this crate): a short,
independent statement of what correct sync means, written from the plan
and the protocol alone.

- The three-way merge as a table, one test per cell.
- One checker per guarantee (nothing lost, nothing overwritten unseen,
  nothing half written, convergence, one conflict copy per losing
  version, and the rest), run after every step of every simulated run.
- Random scenarios from a seed: several devices on different file
  systems, nasty names, concurrent edits, swapped names, crashes,
  network faults, clock skew, server restores, changes made on the
  server's disk behind its back, computers without a trash. A failing
  run shrinks to a short plain-text script that is kept and replayed for
  ever. The run reports which cells of the decision table it reached.
- Nothing removed from a device is judged lost only where Hearth's
  current files, what Hearth's own writes kept of that entry (its
  versions and trash), the device under another name or the computer's
  own trash hold it: a device keeps no copies of its own.
- Deliberately broken variants prove that each checker catches what it
  is meant to.
- The expected outcome is worked out from what people and the server
  did, never from the engine's own record of what it synced.
- Every failure a random run found is kept as a named test with its
  shrunk script (`tests/regressions.rs`).
- Scenarios name each mount's kind (`kind=`, from the server's mounts
  answer) and can make a file "in use" by another program, take the
  root away in the middle of a scan, or have a program write into a file
  just after the engine moved it to its temporary name; the nightly
  run plays a new span of 2,000 random scenarios each night with the
  decision table's coverage gate on (`MODEL_REQUIRE_CELLS=1`).
- The scenarios the plan's rulings name as their tests are played with
  the outcome each ruling states (`tests/rulings.rs`).
- A mount is known by its identity (the server's id, storage and root),
  wherever the server places it: a shared folder that leaves and comes
  back under another name, or another one placed where a departed one
  was, is judged by which mount it is, and a person's own folder at an
  arriving mount's place is judged from the trees, listed or not. A
  device knows a mount's folder as that very folder, followed through
  its moves: a folder the person deletes and makes again at the mount's
  place is their own, and stays out of the mount.
- Scenarios can move a mount on the server (`admin mount-move`) and
  switch on an organisation's encryption policy (`admin e2ee-required
  on|off`): a plain folder made at the top of home is then refused,
  kept on the device and listed once, as the folder (nothing inside it
  is listed separately), tried again only when the policy changes or
  home is listed again, and synced once it is lifted.
- A folder whose move the computer refuses because a file in it is in
  use may wait, as the file does, or go along with the file where the
  system allows; either is accepted, a change to the file in use never.

See ../../docs/model.md.
