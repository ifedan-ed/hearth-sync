# hearth-sync-model: the reference model

A second, much simpler statement of what sync should do. It was written from
the plan and the sync API alone, by somebody who had not read the engine, and
depends on no other crate here. The simulator runs both and compares them;
where they differ, one is wrong.

- It works out what must be on every device and on Hearth from what people and
  the server did, never from what the engine recorded.
- One checker for each promise: nothing lost, nothing overwritten unseen,
  nothing half written, all devices the same in the end, one conflict copy for
  each losing version, everything not synced listed.
- It makes random scenarios from a number: several devices on different file
  systems, difficult names, edits at the same time, crashes, network faults,
  wrong clocks, a server restored from a backup, files changed behind the
  server's back. A failing one is shortened to a few lines of text and kept as
  a test (`tests/regressions.rs`).
- Variants broken on purpose show that each checker catches what it is for.

The nightly run plays 2,000 new scenarios and fails unless every row of the
decision table was reached. See [docs/model.md](../../docs/model.md).
