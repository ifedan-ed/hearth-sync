# Phase 2: proof done, waiting for fast-first-sync (2026-12-10)

Branch phase2 (pushed). Not merged: the soak is to run on the engine
that ships, after branch fast-first-sync (from 83001f4).

Done (docs/progress.md, 2026-12-10): the scale stage at 200,000 files,
the 50 GiB proof between two machines, and the mutation check (25 of 28
caught as meant; 3 missed their scenario, the same on main 4478f3f).

Left, in order:

1. After fast-first-sync: run the scale and big stages again on its
   head, then the 7-day soak (~/sync-p2/soak.sh on the bench machine, with
   hearth-sync rebuilt into ~/sync-p2), and report when it starts.
2. The mutation check on that head (tools/mutants.py, with MUTANT_CARGO
   set to `the bench runner {copy} cargo`).
3. Merge into main and push; update Hearth's sync-plan branch
   (docs/todo.md, roadmap.md, the plan's state line for phase 2).
4. For the simulator's owner: point REQUIRED at scenarios that still
   meet base-at-current-place, transfer-ignores-places and
   mount-root-missing-made-again.
