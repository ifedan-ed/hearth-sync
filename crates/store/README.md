# hearth-sync-store: the state database

The state database, on SQLite (WAL, full fsync), with
the same contract as the in-memory store the simulator uses, and
forward-only migrations (schema version 19).
