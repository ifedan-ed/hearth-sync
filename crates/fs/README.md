# hearth-sync-fs: the real file system

On Linux (`linux`) and macOS (`macos`), sharing `unix`: every path is
resolved beneath the sync root without following a link or crossing a
mount; the root folder is held open, so a folder removed and made
again is never taken for it; files are put in place by one atomic
rename that never replaces unseen; inotify, or FSEvents, gives hints of
what changed, and says when it cannot. On Windows (`windows`): the same over
the system's own calls, one name at a time below the held root, names
every Windows program can reach, the swap built from a hard link and a
POSIX replace (repaired after a kill), and `ReadDirectoryChangesW` for
hints. On Linux, macOS and Windows: the
reading of one item's kind, file number, birth time, size and times
(`identity`), and the set-up probe of the sync root's volume
(`probe::probe(root)`), whose facts a host hands to the engine
(`Config::volume`) and from which the engine's rules for names are
built; with tests that hold a real disk on each system to what the
engine assumes of it and to the facts the probe is expected to measure
there (a second time, on Linux, on a volume without birth times and on
a full volume: set `HEARTH_FS_NOBIRTH_DIR` and `HEARTH_FS_FULL_DIR` to
folders on such volumes and run `cargo test -p hearth-sync-fs --tests
-- --ignored`).
