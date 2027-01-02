# How the client works, and what it cannot do yet

For whoever works on `hearth-sync` or wants to know how it treats the disk
and the server. How to use it is in
[crates/cli/README.md](../crates/cli/README.md); the engine itself is in
[core-design.md](core-design.md).

    hearth-sync (crates/cli)
        one loop, one thread: owns the engine and steps it
          |            |              |
      crates/fs    crates/remote   crates/store
      the disk     Hearth, HTTP    state (SQLite)

## Not built, and limits

On every system:

- The device's token is kept in a file only you can read, not in the
  system's keychain or credential store.
- A Hearth whose certificate comes from a private authority cannot be
  reached: only the usual public authorities are trusted, and there is no
  setting for another.
- A proxy set in the environment is not used.
- One client syncs one folder. A second folder or account needs a second
  client folder (`--home`); the apps do this for you.
- A folder shared with you read-only looks like any other on the disk. What
  you change in it is not sent: a new file is listed, and an edited one comes
  back from Hearth with yours beside it as a conflict copy.
- A change of network is not noticed at once: a dead connection is found
  when it times out.
- A file somebody has locked on Hearth waits, and `status` lists it. It is
  tried again every two minutes, a new or changed file over 8 MiB every ten;
  where many wait, twenty at a time.
- Symbolic links, devices and the like are not synced; `status` lists them.
- Only a file's content, name, time and, on Linux and the Mac, whether it can
  be run are synced. The Mac's tags, comments and icons and Windows' hidden
  mark are not.
- How a disk treats upper and lower case is asked once, for the synced
  folder. A folder inside it that was given a rule of its own is not seen.

On Windows:

- The folder must be on an NTFS drive. FAT, exFAT, ReFS (a Dev Drive) and
  network shares are refused.
- A file another program has open may have to wait until it is closed.

On the Mac:

- macOS 14 or later, and a disk formatted as APFS.

On Windows and the Mac, one folder holding many thousands of files syncs
slowly: the folder is read again for every file changed in it.

## crates/fs on Linux

`LinuxFs` carries out what the engine asks of the disk; `Watcher` tells it
where something changed (inotify). Every system has two more parts:
`identity`, which reads what kind of item stands at a name, and `probe`, which
tries out how the folder's disk behaves ([core-design.md](core-design.md),
"The volume probe"). The "root" below is the synced folder.

What it keeps:

- No path leads outside the sync root. The root is opened once and held
  open. Every folder below it is resolved from that descriptor with
  `openat2` and "beneath, no symbolic links, no magic links, no other
  file system"; a file is opened by its name with the same flags, and
  every other act (create, rename, remove, stat) names an entry in its
  folder and follows nothing. A link or a mount put into the folder
  makes the kernel refuse the path. The watcher reaches folders the same
  way and watches them through their open descriptors.
- Two things no kernel flag closes. A folder's descriptor is held from
  its resolution to the act; if the person moves that very folder out of
  the root in that instant, the act lands in it where it now is. And a
  file is looked at before it is opened, so that a device node or FIFO
  is not opened; one swapped in between the look and the open is opened
  without blocking and refused by a second look, never read or written.
- The root is one folder, held open. An inode number is not given out
  again while a descriptor of it is open, so "the path leads to the
  folder held, and it is still linked" is true of the root alone:
  another folder at the path, a folder removed and made again, an empty
  mount point or nothing answer `RootUnavailable` to every call, and an
  unplugged disk or a replaced folder is never read as "everything was
  deleted". Two things make what stands at the path the root:
  writing the marker (set-up, or the person's `confirm-root`), and
  `LinuxFs::look_again`, which the host calls only together with
  `Engine::resume()` after such a stop; the engine's start-up guard then
  compares the marker and the volume with its database.
- Because the root is held open, the system refuses to unmount its
  volume while the client runs ("target is busy"). Stop the client
  first. A disk that is pulled, or unmounted by force, is the case
  above.
- A root that is itself a mount point (a disk mounted as the synced
  folder) is a folder like any other. Mount points and anything on
  another file system inside the root are reported as special.
- A synced file is never unlinked by this crate's own choice.
  `remove_temp` removes only the engine's own temporary names (a folder
  among them only when empty) and refuses any other path without
  touching it; `remove_empty_dir` removes only an empty folder. What sync
  removes here does not go to the computer's trash: Hearth keeps it in its
  versions and its trash, where it has them.
- Putting a file in place is one `renameat2`: `RENAME_NOREPLACE` for a
  new name (it fails if the name was taken meanwhile), `RENAME_EXCHANGE`
  to replace (the replaced file is then under the temporary name, to be
  examined). A volume without them is refused at set-up by the probe,
  with the reason; a kernel without `openat2` (Linux 5.6) fails the
  first call with words that say so. A rename across two file systems
  (a volume mounted inside the root) is `CrossVolume`, never a copy.
- `may_write_in` reads a folder's access rules with `access(2)`'s
  `W_OK | X_OK` on the folder's own descriptor (named through
  `/proc/self/fd`): nothing is written to find out.
- Symbolic links are reported as links with their target and never
  followed; sockets, FIFOs and devices are reported as special. The
  engine lists and skips them. One that takes the place of a synced file or
  folder (a big folder moved to another disk, with a link left; a disk
  mounted on it) deletes nothing on Hearth: the item is listed as held,
  with everything below it. It syncs again once it is back at its name; with
  the link taken away and nothing put there, it is deleted on Hearth.
- Names are bytes. A name that is not UTF-8 is listed as it is; a name
  longer than the volume holds is refused as such, never cut. A path is
  walked in pieces below the system's limit for one path, so an item is
  reached however deep it lies.
- On files, the modification time is set, and the execute bits: with
  "executable", execute is given wherever the mode has read (as `chmod
  +x` does for the usual modes); without, all three execute bits are
  cleared. Hearth keeps one bit, read from the owner's. New files and
  folders get the system's default mode.
- The volume's id is the file system's own (`f_fsid`). ext4 and btrfs
  derive it from the volume's UUID; xfs and some others from the device
  number, so there a disk that comes back under another number is
  another volume to the engine, which stops and waits for the person.

The probe is the crate's `probe::probe(root)` (docs/core-design.md, "The
volume probe"): a scratch folder `.volume-probe.hearthtmp` at the root,
the questions asked in it, removed after. The host probes before every
engine it starts and hands the facts to the engine, which keeps them
with its state and stops (`VolumeChanged`) when a later start measures
others.

The watcher keeps one inotify watch per folder and maps each watch to
its folder through its parent, so a renamed folder goes on reporting
under its new path. A hint is told after a quiet half second (at most
five seconds after the first event). What it tells besides:

- `Overflow` (events were lost): told after the tree was walked again
  and every folder is watched, so that the scan it asks for and the
  hints that follow leave no gap.
- `Limit`, once: the system's limit of watches is reached. `Unwatched`,
  once for each folder (the first 1,000): a folder that cannot be
  watched for another reason. Such folders are found by the periodic
  scan.
- `Stopped`, as the last thing: the root's path no longer leads to the
  folder watched, or the system failed the watcher. A move of the root
  is told by the kernel at once. A removal is not (a folder held open
  gets no "deleted" event), nor a lazy unmount or a rename further up
  the path, so the watcher looks at the root every five seconds.

A hint is never a fact: the engine reads the folder. The watcher needs
`/proc` mounted (a folder that is already open is watched through
`/proc/self/fd`).

## crates/fs on Windows

`WindowsFs` does the same on an NTFS folder, `windows::Watcher` tells the
changes. What differs from Linux:

- Every item is reached by one name relative to an open folder, through
  the system's own calls (`NtCreateFile` with a root handle), never by a
  whole path. A reparse point (a symbolic link, a junction, a mount
  point) or another volume on the way ends the walk as "not a folder";
  at the last name it is reported as a link or `Special` and never
  followed. No path is rewritten by Win32 (device names, trailing dots
  and spaces) or limited to 260 units; the system's own limit of a whole
  path (32,767 units) answers as a name the volume cannot hold.
- The root is one folder, held open sharing everything (the person can
  still move or remove it): another folder at its path, or the folder
  being removed, answers `RootUnavailable` until `write_marker` or
  `look_again`, as on Linux.
- The engine's swap is `windows::swap` (docs/core-design.md, "The swap
  on Windows"), and the engine's temporary folder is repaired before the
  first call. Only NTFS is accepted by the probe; FAT, exFAT, ReFS (a Dev
  Drive) and a network share are refused (`on_volumes_that_cannot_swap`).
  ReFS has every call, but the order of its renames through a power cut and
  the time of a file still open for writing were not measured.
- What is weaker than on Linux:
  - In the one call between the end of the swap's hold and its replace, a
    file another program puts at the name is lost. Linux keeps it.
  - The change time is not read: an edit that keeps a file's size and sets
    its old modification time back is not seen.
  - A file open without shared deletion (Word), or a folder with any file
    open below it, cannot be replaced, moved or removed. It is listed
    `in_use`, and closing it tells nobody: the next change beside it, or the
    hourly try, goes on. And while the engine reads a file, a person's rename
    of a folder above it is refused by Windows for that moment.
  - A real power cut was never tried. The repair relies on NTFS keeping the
    order of the renames, as it is documented to.
  - Files are flushed one after another, on Linux and the Mac several at a
    time.
  - A symbolic link is listed without what it points to.
  - A file that Windows Server's data deduplication has taken over does not
    sync: see the placeholders below.
- Names the engine makes are names every Windows program can open: `CON`,
  `CONIN$`, `name.`, `name `, `a:b` and the like are refused
  (`NameNotHoldable`, listed). Names compare as NTFS compares them (case
  folded, two Unicode forms two names) and keep their case. Names are
  WTF-8 to the engine. A folder made case-sensitive
  (`fsutil file setCaseSensitiveInfo`) is still opened case-insensitively,
  as the probe measured the volume: two names there that differ in case
  are one to the engine.
- Short (8.3) names: NTFS opens an item by its short name too
  (`REPORT~1.TXT` for "Report for 2026.txt"). A name the engine asks for
  that reaches an item only as its short name is nothing to the engine
  (`stat` none, a read `NotFound`, a folder not entered) and cannot be
  made (`NameNotHoldable`, listed): the engine knows items by their long
  names. A watcher record whose folder carries a short name is read as the
  long names; where that cannot be done, everything is scanned.
- Deep paths are made: a path is reached one name at a time, so the
  engine syncs a tree whose whole Win32 path passes 260 units (Hearth's
  paths can). Explorer and programs without Windows' long-path setting
  cannot open what lies deeper than that; the person meets "the path is
  too long" there, as with any deep tree on Windows. A file deeper than
  the system's own limit (32,767 units for the whole path) is refused as
  a name the volume cannot hold, and listed.
- A download takes the access list a file made in its folder gets there,
  before it takes its name: a folder whose list the person narrowed keeps
  its files narrowed.
- A file another program holds without sharing what the engine needs
  (a read, a write, the swap's deletion), or a byte range it locked, is
  `InUse`; the engine tries it again.
- `may_write_in` opens the folder asking to add a file and a folder: the
  folder's ACL and a read-only volume answer, and
  nothing is written.
- `set_meta` sets the modification time (100 ns steps); there is no
  execute bit. Hidden and system files sync as any file; the attribute is
  not carried. `.hearthsync` is made hidden.
- Reparse points that are not links (files data deduplication took over,
  junctions, other programs' placeholders) are `Placeholder`: never read,
  written or entered. One at a new name is listed and skipped. A synced file
  or folder that becomes one where it stands is held and listed, with
  everything below it: nothing is deleted on Hearth, and it syncs again by
  itself once it is an ordinary item.
- The watcher is one `ReadDirectoryChangesW` on the root for the whole
  tree, read into 64 KiB: no per-folder watches, so `Limit` and
  `Unwatched` are never told; a batch the system lost is `Overflow` at
  once; a folder renamed in the quiet period carries its hints; the root
  removed is told at once, moved within `root_check`.

## crates/fs on macOS

`MacFs` does the same on an APFS folder, `macos::Watcher` tells the changes.
Linux and macOS share one implementation (`unix::UnixFs`) over
each system's own calls (`linux::sys`, `macos::sys`), so what is said of
Linux above holds here but for this:

- A path is resolved below the held root with `O_NOFOLLOW_ANY` (macOS
  11): a link anywhere in it makes the kernel refuse. There is no flag
  against crossing a mount: the folder reached is compared with the
  root's device after it is opened, and left unread and untouched if it
  is another one.
- Putting in place is `renameatx_np` with `RENAME_EXCL` and
  `RENAME_SWAP`.
- A flush is `F_FULLFSYNC`, for files and folders: on macOS `fsync`
  alone leaves the data in the drive's own memory.
- Names compare as the volume compares them (APFS: case and Unicode
  forms folded, unless made case-sensitive) and are kept and listed as
  they were made.
- The volume's id is its UUID. The numbers `stat` and `statfs` give a
  volume change from one start of the computer to the next, and the
  engine would take the disk for another one.
- A locked file or folder (Finder's "Locked", `uchg`), and one an access
  list closes, is refused (`PermissionDenied`, listed); the client never
  unlocks it.
- macOS keeps some folders (Desktop, Documents, Downloads, other disks)
  from programs the person has not let in. Below the root that reads as
  `PermissionDenied`; the root itself refused stops the client like a
  missing one (nothing is changed), and `status` says that the system
  does not let it in, and where to allow it.
- Finder's tags, comments and icons, resource forks and other extended
  attributes are not synced. When Hearth's version replaces a file, those
  of the file here go with it.
- The watcher is one FSEvents stream for the whole tree: no watch and no
  open descriptor per folder, so `Limit` and `Unwatched` are never told.
  A hint carries the path a change was made at, at that time; the engine
  finds a folder that moved since by itself. Where the system says that
  it dropped events or put them together (`MustScanSubDirs`), or that
  the root was away and is back, the answer is `Overflow`: everything is
  scanned.
- macOS 14 is the oldest the client starts on: before it, iCloud put a
  file of another name in the place of one it took off the disk, which
  would read as deleted.
- The system refuses to eject the disk of a running client, as on
  Linux.

## The host on Windows

The client (crates/cli) is the same program on Windows; what differs is
in one module, `system`, and Windows' own calls are in crates/system
(the only place they need `unsafe`):

- The home is `%LOCALAPPDATA%\hearth-sync` unless `--home` names one.
  A home the client makes gets an access list with the user alone
  (protected, inherited by every file in it). `connect` and `run` refuse
  a home whose list lets another account in (besides `SYSTEM` and
  `Administrators`, who can read anything on the computer, as root can),
  naming that account; the token's file is checked the same way when it
  is read.
- Commands reach the running client over a named pipe,
  `\\.\pipe\hearth-sync-<the home's folder name>-<FNV-1a of the home's
  path>` (the name hearth-native's desktop app computes). Every instance
  of it carries a descriptor that admits the user alone, refuses clients
  on other computers, and the first is made so that a pipe of that name
  made first by another program stops the client from starting rather
  than sharing the name. A command speaks only to a pipe the user owns. A
  connection is served on a thread of its own.
- The stop: Ctrl-C and Ctrl-Break, as SIGINT on Linux; a second one ends
  the process at once. Closing the console, signing out and shutting down
  end it as a kill does: the next start goes on from there.
- The boot clock is the interrupt time (sleep included); the boot's id
  is the system's count of boots.
- The browser is opened through Explorer; the device's name is the
  computer's name.

## The host on macOS

As on Linux, but: the boot clock is the system's continuous time (sleep
included) and the boot's id `kern.bootsessionuuid` (crates/system); the
browser is opened with `open`; the device's name is the computer's
network name without `.local`. The home is checked by its mode; an
access list (`chmod +a`) on it is not looked at. The control socket's
path may be 103 bytes long at most, a limit of macOS: a home deeper than
that stops the client at its start.

## crates/remote: Hearth over HTTP

`HttpRemote` sends the engine's requests, one method for each request of the
sync API (docs/sync-api.md in the Hearth server's repository, "the contract"
below). `SignIn` connects a device. `TokenStore` is where its token lives;
`FileTokenStore`, a file, is the only one there is.

- A request is sent once. Nothing is repeated here and no redirect is
  followed; what to do about a lost answer is the engine's decision.
- An answer counts only if it carries `X-Hearth-Instance`. Another
  instance than the one hello named is told before the body is looked
  at; an answer without the header (a proxy's page, a captive portal)
  is a lost answer and never a refusal the engine would act on.
- Every id, etag, cursor and hash in an answer is checked against the
  contract's written form before it is passed on, and again before it
  goes into a header or an address. An answer with a field of the wrong
  kind is a lost answer as a whole, and so is one that lacks a key the
  contract always writes, also where the value may be null (an entry's
  `parent`, `size`, `etag`, `hash`, `perms`, `crypt`; a listing's `page`
  and `rootSize`; `lock` and a lock's `until`; an upload's `chunks`): a
  missing key is never read as null. A refusal keeps its code when the
  facts beside it cannot be read; the facts are then dropped, all of
  them.
- A range of a file is passed on only if the answer says it is the
  range asked for, of the version asked for, uncompressed.
- Every part of a request has its own time limit, from what is
  expected: 30 seconds to connect, the operation's time for the answer
  to begin, two minutes for a JSON body whatever its size, and for file
  content a minute and the time its length takes at 16 KiB a second.
- The token goes to the origin given at sign-in only, over HTTPS (plain
  HTTP is accepted for a loopback address, for tests). It is rotated
  when the server's period is over, in the order that survives a crash:
  the answer, the durable store, then the first use. A rotation that
  fails changes nothing and is tried again an hour later; after a store
  that failed part way, the token in use is stored again before the
  server is asked for another. A period of 0 days means no rotation.
  Nothing that holds a token, the grant's verifier or an answer's body
  can be printed with `{:?}`.
- `wait` can be ended early (`WaitGate::interrupt`) when there is local
  news. It then answers "nothing new", and the request left open is
  taken up again by the next wait with the same cursors, so an idle
  device still holds one open request. An open request is taken up only
  while its answer can still be on its way (the seconds it asked for and
  15 more); after that it is given up, the wait answers "no answer", and
  the engine backs off and asks anew.
- Before a body of 1 MiB or more is sent, Hearth is asked whether it will
  take it (`Expect: 100-continue`), so a refusal costs no upload.
- A device is connected by approval in the browser where the server
  offers it (the feature `grant-browser`), else by a typed code; a
  server without the feature gets exactly the request of the contract
  before it. The page of a browser approval is accepted only if it is
  an address of the server signed in to (the same scheme, host and
  port), since it is handed to a program on the person's machine.

The transport is blocking HTTP/1.1 with keep-alive.

## crates/cli: `hearth-sync`

The commands are in [crates/cli/README.md](../crates/cli/README.md). What
stands behind them:

- The client's own folder (`--home`) holds the settings, the device's token,
  the state database, a lock and the control socket. It must be yours alone
  (mode 0700, owned by you), or `connect` and `run` refuse it; the files in
  it are made 0600. The lock keeps two clients from working in one.
- `connect --events` is for a desktop app that draws the sign-in itself:
  standard output carries only JSON lines, `grant` (Hearth's page, the code
  for a code grant, the seconds it lives), then one of `connected` (user,
  device), `denied`, `expired` or `failed` (with the reason), always last. No
  browser is opened; the app opens the page on the same machine.
- A first Ctrl-C or SIGTERM stops `run` between two steps; a second ends the
  process at once, which the engine recovers from as from any kill.
- "Up to date" is said only when nothing is known to the contrary: no change
  was handed to the engine since its last step, that step found nothing to
  do, nothing is in flight, everything chosen is settled, Hearth answered the
  last wait, and the folder is being watched. A change younger than the
  watcher's quiet half second is not known yet.
- `approve` and `keep` answer the removal that waits when they are run. Over
  the socket an answer carries the `mass_change_token` of the status that
  showed the removal, and is refused when another one waits by then.
- `status --json` also carries what a desktop app draws: `stop_kind` (the
  stop by name: `root_unavailable`, `instance_changed`, `mass_change`,
  `signed_out`, `client_refused`, `api_version`, `forbidden`,
  `temp_folder_unreadable`, `volume_changed`), `activity` (the latest 50
  finished operations since the client started, newest first: path,
  `uploaded`, `downloaded`, `removed`, `moved` or `conflict`, and when),
  `transfers` (up to 20 files under way, with the bytes done) and the limits
  in force. An operation is shown only when its effect is in place and no
  problem is listed for its item (crates/cli/src/activity.rs).
- The conflict copies `status` lists are those this client made and those
  other devices made that are here, known by the marker in the name. They
  are kept beside the state database (`received-conflicts.json`) and listed
  while the name is still a copy's (crates/cli/src/received.rs).
- A path given to `folders exclude` that is on neither side yet is
  remembered, and the folder is left out as soon as either side has it,
  before anything of it is fetched or sent.
- `disconnect` forgets the state database first, then the token, and the
  settings last, so that one cut short can be run again.

How the loop works (crates/cli/src/host.rs): one thread owns the
engine, the database, the disk and the HTTP client. The watcher, the
signal handler and the control socket only put news into one channel
and then end the open wait. The loop takes all news, steps the engine
once, and repeats; when the engine has nothing to do it holds Hearth's
wait until the engine's next timer, a change on Hearth or news. A stop
or a command is acted on between two steps, never inside one. An idle
turn lasts at least a second unless news arrives.

What the loop does about failures:

- The state database fails: one fresh start (the engine dropped, the
  store opened again, a new engine built, as after a crash). A second
  failure within a minute ends `run` with the reason.
- The watcher stops, or cannot be started: a new one is started (tried
  again every minute), the engine is told to scan everything, and
  `status` says that the folder is not watched for as long as it is not.
- Every engine is made with the facts of a probe of that moment
  (docs/core-design.md: "the host probes before every `Engine::new`").
  The probe writes into the root, so it runs only when the folder is
  known to be the root: the marker there is the database's, or it is the
  first start after `connect`, or the person confirms the folder there
  (`confirm-root`). Where it is not known (a disk not plugged in, a
  folder replaced), nothing is written and there is no engine: `status`
  says the folder is missing, and every minute the host looks again.
- The engine stops because its root is missing or replaced, or because
  the volume answers otherwise than when it was set up: every minute
  (and at `resume`) the host starts a new engine with a new probe, if
  the folder is known to be the root; the new engine's start-up guard
  decides, and a new watcher is started. A folder moved back to its
  disk goes on by itself.

What a folder left out before it exists costs: its path is looked up after
every step until it appears. The look on the device's side takes 8 µs for
each name of the path, the look on Hearth's side 11 µs for every entry in the
folders along it (55 ms beside 5,000 entries; release build). So a path
mistyped beside many thousands of entries slows a long first sync; `status`
lists the paths that wait, and `folders include` takes one back. The test is
`note_34_what_a_pending_choice_costs_at_each_step`.

The loop is driven in tests with the core's test kit (a fake disk, a
fake Hearth, a clock that moves only when the loop sleeps) on the real
state database: crates/cli/src/host/tests.rs.

## Trying it end to end

[tools/e2e](../tools/e2e/README.md) runs the built program against a real
Hearth with two devices and generated files, with kills, cut connections, a
full disk and wrong clocks.
