# The real clients: file system, HTTP, command line

How the engine reaches a real disk and a real Hearth, and the first
client built on it. The engine itself is docs/core-design.md; what it
shows of itself is docs/observation.md.

    hearth-sync (crates/cli)
        one loop, one thread: owns the engine and steps it
          |            |              |
      crates/fs    crates/remote   crates/store
      the disk     Hearth, HTTP    state (SQLite)

## crates/fs: the disk (Linux)

`LinuxFs` is the core's `Fs` on a real folder; `Watcher` hands out
hints from inotify. Beside them, for every system: `identity`, the one
reading of an item's metadata the engine's `Meta` is built from (LinuxFs
uses the same conversion of one `statx`), and `probe`, the set-up probe
of the root's volume (docs/core-design.md, "The volume probe").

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
  deleted" (I6). Two things make what stands at the path the root:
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
  touching it; `remove_empty_dir` removes only an empty folder. There is
  no holding area and no computer's trash (R52; docs/decisions.md,
  2026-12-06).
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
others. The answers are those of the root folder; a folder deeper in the
tree that was given a case rule of its own (ext4 and f2fs allow that) is
not seen.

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

`WindowsFs` is the core's `Fs` on an NTFS folder, `windows::Watcher` its
hints. What it keeps, beside what the Linux layer keeps:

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
  - No power cut was ever made. The repair relies on the volume's log
    keeping the order of the renames, which is NTFS's documented behaviour.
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
  `InUse`; the engine tries it again (3.10).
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
- Do not put the Hearth folder inside OneDrive or another sync program's
  folder.
- The watcher is one `ReadDirectoryChangesW` on the root for the whole
  tree, read into 64 KiB: no per-folder watches, so `Limit` and
  `Unwatched` are never told; a batch the system lost is `Overflow` at
  once; a folder renamed in the quiet period carries its hints; the root
  removed is told at once, moved within `root_check`.

## crates/fs on macOS

`MacFs` is the core's `Fs` on an APFS folder, `macos::Watcher` its
hints. Linux and macOS share one implementation (`unix::UnixFs`) over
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
- Do not put the Hearth folder inside iCloud Drive, OneDrive, Dropbox or
  another sync program's folder.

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

`HttpRemote` is the core's `Remote`: one method, one request of the
contract. `SignIn` is the device grant. `TokenStore` is where the
device's token lives; `FileTokenStore` is the file form of it.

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
- A device is connected by approval in the browser where the server
  offers it (the feature `grant-browser`), else by a typed code; a
  server without the feature gets exactly the request of the contract
  before it. The page of a browser approval is accepted only if it is
  an address of the server signed in to (the same scheme, host and
  port), since it is handed to a program on the person's machine.
- `X-Hearth-Device` is not sent: the contract (1.3) asks for it with a
  session or an app password, and this client signs in with a sync
  token only.

The transport is blocking HTTP/1.1 with keep-alive (docs/decisions.md).

## crates/cli: `hearth-sync`

    hearth-sync connect https://hearth.example ~/Hearth --token-store file
    hearth-sync run
    hearth-sync status [--json]
    hearth-sync folders
    hearth-sync folders exclude Photos/Raw
    hearth-sync folders include Photos/Raw
    hearth-sync pause | resume
    hearth-sync approve | confirm-instance | confirm-root
    hearth-sync stop
    hearth-sync disconnect [--forget]

`--home FOLDER` on any command names the client's own folder (default
`~/.local/share/hearth-sync`): the settings, the device's token, the
state database, a lock and the control socket. One home is one synced
folder and one device; a second folder is a second home. The home must
be yours alone (mode 0700, owned by you), or `connect` and `run` refuse
it; the files in it are made 0600.

- `connect` starts a device grant and waits for you. Where the server
  offers it, Hearth's page is opened in this machine's browser and you
  press Allow there; with `--code` (or on a server without that), the
  page's address and a code to type there are printed, for a machine
  without a browser. Hearth never gives the client a password. A page
  that was not answered in time is not used again: run `connect` once
  more. The token is kept in a file only its owner can read, and only
  because `--token-store file` says so. `--exclude PATH` (repeatable)
  names folders not to sync from the start.
- `connect --events` is for a desktop app that draws the sign-in
  itself: standard output carries only JSON lines, `grant` (Hearth's
  page, the code for a code grant, the seconds it lives), then one of
  `connected` (user, device), `denied`, `expired` or `failed` (with the
  reason), always last. No browser is opened; the app opens the page on
  the same machine (a browser grant's page is checked as before).
- `run` syncs in the foreground until Ctrl-C, SIGTERM or `stop`. Run it
  under the service manager to keep it running. It takes the home's
  lock: two clients never work in one home. A first Ctrl-C or SIGTERM
  stops it between two steps; a second ends the process at once, which
  the engine's recovery covers like any kill.
- `status` says what the client is doing and lists everything that is
  not synced with the reason, the conflict copies made, and a large
  removal that waits for `approve` or `keep` (as Nextcloud's client asks:
  `approve` lets it go, `keep` puts the files back). Each answers the
  removal that waits when it is run; over the socket an answer carries
  the `mass_change_token` of the status that showed the removal, and is
  refused when another one waits by then. "Up to date" is said only when
  nothing is known to the contrary: no change was handed to the engine
  since its last step, that step found nothing to do, nothing is in
  flight, every chosen mount is settled, Hearth answered the last wait,
  and the folder is being watched. It is "as of the last look": a
  change younger than the watcher's quiet half second is not known yet.
  When Hearth cannot be reached or answers "later", it says so.
- `status --json` also carries what a desktop app draws: `stop_kind`
  (the stop by name: `root_unavailable`, `instance_changed`,
  `mass_change`, `signed_out`, `client_refused`, `api_version`,
  `forbidden`, `temp_folder_unreadable`, `volume_changed`), `activity`
  (the latest 50 finished operations since the client started, newest
  first: path, `uploaded`, `downloaded`, `removed`, `moved` or
  `conflict`, and when), `transfers` (up to 20 files under way, with the
  bytes the engine recorded as done) and the limits in force. The
  engine keeps no history: the host reads its journal of operations
  after every step that worked, and an operation that left it is shown
  only when its effect is in place and no problem is listed for its item
  (crates/cli/src/activity.rs).
- `status`'s conflict copies are those this client made, then those other
  devices made that are here: an item a finished download or move put in
  place whose name is a conflict copy's (the exact marker the engine
  writes; the contract marks nothing else), kept by node beside the state
  database (`received-conflicts.json`) and listed while its present name
  is still a copy's. A home without that list reads the store whole once,
  so copies that were here before are found too
  (crates/cli/src/received.rs).
- `folders` chooses what is synced. A path is looked for on Hearth's
  listing and on this device. What was synced of a folder Hearth has
  leaves this device and stays on Hearth; nothing is deleted on Hearth. A folder
  that is only on this device stays where it is and is not sent. A path
  that is on neither side yet is remembered, and the folder is left out
  as soon as either side has it, before anything of it is fetched or
  sent.
- `pause` stops all syncing until `resume` and is kept across restarts.
  `resume` also tries again after a stop whose cause was fixed.
- `confirm-root` is for one case: the folder that was set up is gone
  for good and the folder now at its place is to be synced instead, as
  a new one, compared with Hearth by content. A folder that is only
  away for a while (a disk not plugged in) needs nothing: it is looked
  for again every minute.
- `disconnect` asks Hearth to remove the device and forgets it here:
  the state database first, the token, the settings last. The synced
  folder is not touched.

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

What a choice that waits costs. A path that is on neither side yet is
looked up after every step that worked, until it resolves. The look on
the device's side is one indexed read for each name of the path (8 µs
measured). The look on Hearth's side reads one row for every entry
Hearth lists directly in the folders along the path, since the store
has no lookup of Hearth's entries by name: 11 µs an entry, measured in
a release build on the build machine beside 5,000 entries (55 ms a
look). For a folder of a few dozen entries that is well under a
millisecond a step; a path mistyped beside many thousands of entries
slows a long first sync noticeably, and `status` lists the paths that
wait ("not synced once they appear") so that one can be taken back with
`folders include`. The measurement is the test
`note_34_what_a_pending_choice_costs_at_each_step`.

The loop is driven in tests with the core's test kit (a fake disk, a
fake Hearth, a clock that moves only when the loop sleeps) on the real
state database: crates/cli/src/host/tests.rs.

## Not built

- macOS.
- On Windows: a symbolic link's target in the problem list (shown empty);
  flushing many files in parallel (one after another today); the token
  in Credential Manager (the file is the one store).
- Mirroring a read-only share as read-only modes on disk.
- Noticing a network change (the client finds a dead connection by its
  time-outs).
- The system's secret store for the token (the plan's 4.6): the file is
  the one place, chosen with `--token-store file`. An app password read
  from a file is not offered either: this client signs in by the device
  grant only.
- A setting for an operator's own certificate authority: the trusted
  roots are the ones built into the HTTP library's TLS, so a Hearth
  behind a certificate of a private authority cannot be reached.
- Of the plan's 6.1: checking the database, listing conflicts as a
  command of its own (they are part of `status`), the diagnostic
  bundle, and adding a folder to a home (one home is one folder).
- A case rule set on a single folder below the root (the probe answers
  for the root).
- `Expect: 100-continue`: a large body that Hearth refuses early (a 412
  before the body is read) reaches the client as a lost answer, not as
  the refusal; the engine then asks again and gets the refusal (8.5).
  Correct, one request more than needed.
- Tests of: the watch limit, a real unmount, a mount put over a single
  file's name, an xfs or btrfs volume, a case-folding volume, and
  anything over TLS.

## Trying it end to end

tools/e2e runs the built program against a real Hearth with two devices
and generated files, with kills, cut connections, a full disk and wrong
clocks (tools/e2e/README.md). The script keeps the tree its own actions
must give and holds every device to it. docs/progress.md has the runs
made.
