# hearth-sync-store: the state database

What the engine must remember between two starts, in SQLite (write-ahead log,
flushed in full). A database of an older version is brought up to date when it
is opened; the version now is 21. It passes the same tests as the in-memory
store the simulator uses. The database is a cache: if it is deleted, no file is
lost, and everything is compared with Hearth again.
