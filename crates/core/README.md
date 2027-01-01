# hearth-sync-core: the engine

For every file and folder the engine keeps three pictures: what Hearth has,
what the disk has, and what both last agreed on. From the differences it
decides what to do and does it.

- The decisions are a table with one row for every pair of changes. Before a
  step is taken, its name, rights and place are checked.
- Downloads and uploads that were cut off resume. Every transfer is checked by
  SHA-256.
- Before a file is replaced or removed it is looked at once more. One that has
  changes Hearth has not got is kept, as a conflict copy where both sides
  changed.
- "Not found" from the server never deletes anything here, and a folder is not
  deleted on Hearth over files this device does not sync.
- It stops and asks, or waits, when the synced folder is missing, when another
  server answers, and before more than a hundred files are removed.
- After a server was restored from a backup, everything is compared again by
  content, and where the two sides differ both are kept.
- What cannot be synced is left alone and listed with the reason.

Disk, server, clock and randomness are interfaces, so a run can be repeated
exactly. See [docs/core-design.md](../../docs/core-design.md).
