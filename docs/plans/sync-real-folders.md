# Sync: from a proven engine to real folders

> A plan of 2026-12-08, kept as history; code comments refer to it. Where things stand
> today: [README.md](../../README.md) and [progress.md](../progress.md).

> Moved here on 2026-12-13 from Hearth's docs/plans (branch sync-plan,
> never merged there), as the code and docs of this repository cite it.
> docs/sync.md and docs/sync-api.md below are Hearth's.

Written 2026-12-08 after a read of projects/hearth-sync, the desktop
branches of projects/hearth-native and docs/sync.md. Nothing here changes
docs/sync.md: its guarantees, rulings and gates (section 8) still decide.
This plan only orders the remaining work so a real folder syncs as soon as
it safely can.

## Where it stands

- The engine (hearth-sync `crates/core`, about 84k lines with tests) is
  done to a high standard against fakes: three-way merge, conflict
  copies, crash recovery, selective sync, resumable whole-file uploads,
  the mass-removal question as Nextcloud's client asks it (the
  simplification of 2026-12-06, merged as main 7bb5832). A reference
  model (76k lines) and a simulator (35k lines) judge every step; on
  7bb5832 the named set of 2,559 scenes and quick seeds 0 to 199 pass
  with one listed failure.
- Hearth's side is live on the owner's server: `/api/v1/sync/hello`
  answers with feed, wait, uploads, hashes, copy, blocks, grant-browser,
  epoch-writes and policy-events.
- What makes a real folder sync is not on main. `crates/remote`,
  `crates/cli`, `crates/ffi` and `crates/desktop` are placeholders, and
  `crates/fs` only reads one item's identity and probes a volume. The
  real pieces (Linux file system and watcher, the HTTP client with the
  device grant, the `hearth-sync` command with its control socket, an
  end-to-end harness: about 12k lines) are on branch `client-int`
  (a204663, 2026-11-27). It was built against the engine of that day;
  main has moved 1,062 commits since and the contract pin moved to
  abeeb38. Its last commit is marked unproven, with one open e2e failure.
- Block transfer: the chunker (`crates/chunk`) exists and Hearth's half
  is live; the engine does not use it yet. No bandwidth limit. No
  Windows or macOS file system code.
- Hearth Desktop (hearth-native branch `desktop`, about 21k lines, not
  merged): Windows (WinUI), Mac (SwiftUI) and Linux (GTK) apps with a
  tray, sign-in and settings, built against a stand-in service that
  speaks the same control protocol as `hearth-sync run`.
- Phones: the Hearth app's File Provider (iOS) and DocumentsProvider
  (Android) give on-demand access through the app's own core
  (hearth-native `crates/files`), not through the sync engine. There is
  no folder sync on a phone.

When the work stopped (2026-12-06 evening) the engine's author had just
merged the simplification. Left open by that entry in hearth-sync
docs/progress.md: the old guard's unused store rows and `Fs` trash call,
`tools/mutants.py` still naming removed mutants, the review's finding 2
and four notes, seeds 23466 and 23547, and the model's full release suite
(stopped for time). Nobody has touched the client since 2026-11-27.

## Phases

Each phase ends with one proof, run on a real machine and recorded in
hearth-sync docs/progress.md with its logs. No phase starts before the
one above it has its proof. Efforts are rough, for one builder with
reviews.

### Phase 1: the client back on today's engine (3 to 4 days)

Bring `client-int`'s `crates/fs` (Linux), `crates/remote`, `crates/cli`
and `tools/e2e` onto main 7bb5832 and the contract pin abeeb38: the
engine's public types changed (mass change, `Looked`, `forget`), the
store is at schema 19, the server gained epoch writes and policy events.
Close the 2026-11-27 client review's blocking and must-fix findings that
still apply, and its one open e2e failure. Clear the simplification's
leftovers listed above in the same pass.

Proof: `hearth-sync` on the bench machine syncs a 5 GB generated folder both ways
with a throwaway Hearth (tools/e2e/with-hearth.sh): creates, edits,
renames, moves, deletes on each side, a kill -9 and a network cut in the
middle of transfers, and every file compared by SHA-256 on both sides at
the end. The simulator's named set and quick set still pass on the merged
head.

State (2026-12-08): done, merged in hearth-sync (its docs/progress.md,
2026-12-08, has the figures and what is left for phase 2).

### Phase 2: Linux at full size (5 to 7 days)

- Block transfer in the engine: the chunk manifest on upload and
  download (contract section 21), only missing chunks sent, downloads by
  ranges, every guarantee kept; the simulator learns blocks.
- Large files: resume across restarts for both directions, a file of
  50 GB in one piece, the free-space check before a download.
- Bandwidth: an upload and a download limit in the config (one setting
  each), and backing off when Hearth answers 429 or 503.
- Large trees: the budgets of docs/sync.md 7.9 measured at 200,000
  files (memory, first scan, rescan after a restart).
- The systemd user unit, and `hearth-sync status` reading the control
  socket.

Proof: a real 50 GB folder (generated tree of 200,000 small files plus
media and three files of 5 to 20 GB; none of Maintainer's own files) syncs
up from one Linux machine and down to a second (the bench machine and a VM) with
no loss: hashes equal on both machines and on Hearth; a 10 GB folder
renamed costs one move request and no transfer; 1 MB changed inside a
4 GB file moves a few chunks, not the file; kill -9, reboot and a cable
pulled at random points during the run all end converged. Then 7 days
of continuous random changes on both machines (the soak's start) with
no violation.

### Phase 3: macOS and Windows file systems (6 to 8 days)

`crates/fs` for macOS (FSEvents, APFS case and normalisation, `renamex_np`)
and Windows (ReadDirectoryChangesW, NTFS names and reserved names,
files in use, `MoveFileEx`). The real-disk tests of docs/sync.md 7.5 and
the crash tests of 7.6 on each.

Proof: the same 50 GB folder synced across Linux, macOS and Windows at
once, with edits on all three and on the web during the run; equal
hashes everywhere at the end, conflict copies only where two devices
changed the same file, and each conflict copy's content equal to the
version it kept.

### Phase 4: Hearth Desktop on the real engine (4 to 6 days)

Merge hearth-native's `desktop` branch and point each app at the real
`hearth-sync run` instead of the stand-in: sign-in by the browser grant,
choosing the folder, selective sync, the mass-removal question,
conflicts, pause and limits. Packaging as the desktop plan says
(Flatpak and AppImage, MSIX, signed DMG), the service started at
sign-in.

Proof: a fresh Windows, a fresh Mac and a fresh Linux install each go
from download to a synced 50 GB folder with only the app's own screens,
survive a reboot and an app update mid-sync, and show every problem the
stand-in's scenes show, now from real causes. Screenshots of each screen
on each system.

### Phase 5: the gates and the move to real files (calendar time, little building)

docs/sync.md section 8: the nightly suites, the 14-day soak, the
independent review (G9) and the outside audit (G9b, vendor Maintainer's
choice). Then the four stages of 8, each at least a week, Maintainer
deciding each move. Until stage 4 the desktop clients that sync today
keep syncing his real folders.

Proof: stage 4 reached: Maintainer's folders on Hearth Desktop on all his
computers, the old client switched off for them, a week with daily hash
comparisons clean.

### Phase 6: files on demand on the desktop (2 to 3 weeks)

Windows Cloud Files API first, then macOS File Provider (replicated),
Linux last (docs/sync.md 6.6), each behind its own gates: placeholders,
"always keep on this device" and "free up space", fetch on open.

Proof: on Windows and macOS, a 500 GB Hearth account shown in Explorer
and Finder on a machine with 50 GB free; opening any file fetches it;
freeing space and pinning work; the Phase 3 proof run again with half
the files as placeholders, with no loss.

### Phase 7: phones (1 to 2 weeks)

The engine through `crates/ffi` in the Hearth app: Android folder sync
(a chosen folder on the phone kept in step, in WorkManager within the
system's limits) and photo backup on the engine (docs/sync.md 6.5);
on iOS the File Provider moves onto the engine's state where it gains
from it (offline edits, conflicts), since iOS has no free folders to
sync.

Proof: on a real Android phone a 5 GB folder synced both ways with the
app closed, through Doze and a reboot, no loss; on an iPhone, files
edited offline in the Files app and on the web meanwhile end as one
version plus one conflict copy, nothing lost.

## Not in this plan

End-to-end encrypted folders in the engine (docs/sync.md step 5) come
after Phase 4 and run beside Phases 5 to 7.

## Start now

Phase 1. It is the whole reason no real folder syncs today, it needs no
decision from Maintainer, and its proof is the first time the engine moves a
real file.
