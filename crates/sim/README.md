# hearth-sync-sim: the simulator

Runs the whole engine, unchanged, against a simulated disk, server, network and
clock, with several devices and a person at the web page changing things at any
moment.

- The disk follows each system's rules for names and keeps or loses in a power
  cut what a real one may.
- Hearth is built from the text of the sync API, with shares, outside storage
  and restores from a backup.
- The process is killed, the power cut, the database lost and the line dropped
  at any numbered point, and a person's change can land between the engine's
  plan and its step.
- Every step is judged three times: by the simulator's own record of the disk,
  Hearth and the requests, by the engine's promises, and by the
  [reference model](../model/README.md).

One number (the seed) gives the same run again. A failing run is shortened,
saved in `seeds/`, and played again with `hearth-sim replay FILE`. Runs that
fail for a known reason are listed with how they fail, and the build fails on
any other result, a pass included.

[docs/sim.md](../../docs/sim.md) says what is and is not simulated, and
[docs/sim-findings.md](../../docs/sim-findings.md) what was found.
