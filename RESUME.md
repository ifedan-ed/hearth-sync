# Phase 2: paused 2026-12-09 (bugs first, the bench machine needed elsewhere)

Branch phase2 (pushed), on main 4478f3f. Not merged: the proof is not
finished.

## Done and green on the head (c053614 and this note)

- One mass-removal question a run; bandwidth limits (`hearth-sync limits`);
  `Expect: 100-continue` for bodies of 1 MiB or more; the systemd unit.
- Block transfer (contract 21) in the engine (engine/exec/blocks.rs),
  remote crate, test kit, the simulated Hearth (`hearth blocks` in half the
  generated runs; the model reads scenarios without it); schema 21.
- Status without a read of every node (Engine::summary, synced_counts);
  a scan's hash read goes ahead of other files' pending rows; retry at once
  after an outage (Engine::lost_ops); a block cut settles a creation once.
- Seeds 31061 31071 31091 31159 31239 31385 classed and archived
  (docs/sim-findings.md); 31239 was the engine's own I8 check, fixed; the
  other five wait for the lead.
- Tests on the head: core (with props), remote, cli, store, chunk; sim
  lib, archive, corpus, determinism; quick 0-199 matches its list (0
  failed, model judged 122); fresh 31000-31399: only the five open seeds;
  clippy (workspace and sim with model) clean.
- E2e on the bench machine (logs in ../phase2-proof/logs): diskfull and clock pass;
  sabotage x3 exit 1 as they must; big stage dry run (3 GiB, 3,033 files,
  a container as the second machine, kills, a reboot, cuts) passed: equal
  on both machines and on Hearth's storage, rename = one `move` and 1.2 KB,
  1 MiB change in a 0.2 GiB file = 2 chunks each way.
- Mutation check: ran on c79a0c0 until stopped, 9 of 28 mutants, all
  caught as meant (.work/mutants.log).

## Not done (in order)

1. Scale stage at 200,000 files on the head (the scan-flush fix is in;
   the run was stopped before its first figure).
2. The 50 GiB big stage: ../phase2-proof/chain2.sh (needs ~/sync-p2 on the
   Dell set up again: hearth-src tar of Hearth a51338f19 + web dist, the
   built `hearth` server, run-e2e.sh, clockshim.so, the client binary;
   --compressible, --peer-image hearth-ci-runner-rust:1.100.0). SendMessage
   the coordinator at its result.
3. The 7-day soak: `--stage soak --relay --peer-image ...` (tools/e2e).
4. Mutation check on the final head (tools/mutants.py, ~7 h on the bench machine).
5. Then merge phase2 into main, push, update Hearth's sync-plan branch
   (docs/todo.md, roadmap.md, the plan's state line for phase 2), report.
