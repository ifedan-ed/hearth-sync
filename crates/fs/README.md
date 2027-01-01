# hearth-sync-fs: the real file system

What the engine asks of a disk, on Linux (`linux`), macOS (`macos`, sharing
`unix` with Linux) and Windows (`windows`):

- No path leads out of the synced folder: links are not followed and other
  mounted disks are not entered.
- The synced folder is held open, so one that was removed and made again, or a
  disk that is not plugged in, is never taken for an emptied folder.
- A file is put in place in one step that never replaces something unseen. On
  Windows, which has no call for that, it is done in three, and repaired after
  a crash.
- The system tells where something changed (inotify, FSEvents,
  `ReadDirectoryChangesW`), and the engine then reads that folder.
- `probe` tries out, in a scratch folder, how a disk treats upper and lower
  case, accents, long names and times.

What differs between the systems is in
[docs/client.md](../../docs/client.md).

The tests run on the real disk of the machine. On Linux some need two more, a
volume that keeps no birth times and a full one: set `HEARTH_FS_NOBIRTH_DIR`
and `HEARTH_FS_FULL_DIR` to folders on them and run
`cargo test -p hearth-sync-fs --tests -- --ignored`.
`.github/workflows/ci.yml` makes both, and on Windows the FAT, exFAT and ReFS
volumes and the network share that must be refused.
