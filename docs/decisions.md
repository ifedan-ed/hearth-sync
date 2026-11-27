# Decisions

Choices with lasting effect, and why. Newest first.

## 2026-11-27: a full disk holds back items, not the engine

- The lead's F4 (the strict disk-full stage): with a full disk the
  engine paused (`StopReason::DiskFull`), sent nothing, and never learnt
  of the deletes on Hearth that would have freed the room. The rule now
  is I10's: a download that does not fit, or a disk call refused for
  lack of space, lists that item ("waiting for space") and holds back
  that item alone; the feed, the wait, uploads, moves and removals go
  on. `StopReason::DiskFull` and `PauseReason::DiskFull` are gone.
- This departs from the words of the plan's 3.10 ("stop the root ...
  local disk full", and R12's "a full disk pauses the root"): the lead
  ruled it from I10 and asked for it. The plan's text is the lead's to
  change. What 3.10 also says stands: the engine never removes anything
  to make space; the removals that free it are the ones Hearth asks for.
  A full disk under the state database still stops everything (a store
  error).
- Free space is measured again every `Config::space_check_s` (60 s)
  while anything waits, a local call; the items that fit, in the order
  listed, are planned again. A download about to begin counts what the
  downloads already under way have still to write, so two downloads that
  each fit alone do not fill the disk together and start again in step
  for ever.

## 2026-11-27: missing, not yet confirmed

- An item a read does not find is held as missing, in memory, until a
  quiet period (`Config::missing_confirm_s`, 10 s: twice the 5 s a
  watcher gathers one folder's events, 3.3) has passed with every hinted
  folder read and the (volume, file id) index showing no other node rule
  3 would pair it with, or until a full scan begun after it went missing
  has read every folder. Only then is it deleted (its picture removed).
- Planning is not held back for the whole tree meanwhile (a program that
  makes and removes files all the time would then stop the sync): the
  planner leaves the missing item, what is below it and what would go
  into it waiting, and the executor does not step operations on them
  (but the R24 window and R26's abort). Everything else plans on a
  picture that is at most as stale as between any two scans.
- A full scan in which the item went missing does not confirm it: a
  folder it may have moved into could have been read before the move.
- The index check finds what the reads missed only in rare cases; when
  it does, a full scan decides instead of the quiet rule, rather than a
  guess at pairing two nodes.

## 2026-11-27: a circle of waits on Hearth's side is broken by R53's transient name

- A member of a circle of waits on Hearth's side steps aside there by a
  move to R53's transient name (3.17, point 2), planned like any move;
  the base then records the transient place. R53 point 3 says the
  transient name is never recorded as a synced place, because its
  operation names every member in one journal row and plans none of them
  alone meanwhile. That operation is not built yet (the brief's R53
  item). Recording the place is what lets the step stand alone: with
  the base left at the old name, the next pass would see Hearth's entry
  moved and the device's moved too, take Hearth's place (3.5, C) and
  move the person's folder to the transient name on the device. When the
  journalled operation is built this choice is revisited.
- With it, a two-name swap made on the device is carried through on
  Hearth (three moves) instead of listed (Q8 is answered by R53).

## 2026-11-27: after the review of the real clients

The review is docs/reviews/2026-11-27-client.md; what was done about
each finding is docs/reviews/2026-11-27-client-answers.md.

- The root is a held descriptor, not a remembered number. `LinuxFs`
  keeps the root folder open for its whole life and compares what the
  path leads to with it on every call; an inode number cannot be given
  out again while it is open, so a folder removed and made again is
  another folder. The price: the system refuses to unmount the root's
  volume while the client runs, and the kernel sends no "deleted" event
  for a folder that is held open, so the watcher looks at the root
  every five seconds itself.
- Only two things adopt the folder at the root's path: writing the
  marker, and `LinuxFs::look_again`, which the host calls only with
  `Engine::resume()` after a `RootUnavailable` stop. The engine's
  start-up guard (marker and volume against the database) then decides.
  The host never decides whether a folder is the root.
- The watcher reaches folders beneath the root's descriptor like
  `LinuxFs`, and watches each through its open descriptor
  (`/proc/self/fd/N`). It needs `/proc`; in exchange no name outside
  the root is ever read through a link swapped into the tree.
- After lost events the watches are placed before `Overflow` is told,
  and existing watches stay where they are while the tree is walked.
- The watcher ends by telling `Stopped`; the host starts a new one and
  has everything scanned, also at every resume after the root was
  unavailable. A host without a watcher says so in `status` and does
  not say "up to date".
- A key the contract always writes must be in the answer even when its
  value may be null. Checked against the server's JSON types on
  2026-11-27: none of these keys is written with `omitempty`, so
  nothing had to stay lenient.
- Time limits come from what is expected: two minutes for any JSON
  body, the length's time for file content. An open wait is taken up
  again only until its own time and 15 seconds are over.
- A second SIGINT or SIGTERM ends the process at once. The first stops
  between two steps as before; a step that hangs no longer holds the
  stop, and a kill inside a step is what the engine's recovery is for.
- `status` shows "Hearth cannot be reached or refuses" from the outcome
  of the engine's wait. While the engine is still starting (it has not
  reached Hearth once), its wait is not asked, so there the HTTP
  client's own word is shown (`HttpRemote::failing`, kept for this one
  use): without it a client started with no network would say
  "starting" for ever.
- One fresh start after a failure of the state database; a second
  failure within a minute ends `run`. "In a row" is measured in time,
  not in steps: a database that fails every write must not make the
  loop spin through fresh starts, and one that hiccups twice in a long
  first sync should not end it.
- A folder to leave out is looked for on both sides. One that is only
  on the device is unselected at once and stays where it is.
- `disconnect` removes the state database first and the settings last;
  `connect` removes a database it finds without settings.
- The home must be mode 0700 and the caller's own, or `connect` and
  `run` refuse. The database and the socket are made 0600.
- The volume's probe writes, so `run` probes only a folder whose marker
  is the database's (or on the first start after `connect`). The host
  reads the marker for that; it concludes nothing else from it.
- Approval in the browser: kept as built against the contract's
  changelog (i). The page a server names is opened only if it is an
  address of the origin signed in to, compared as scheme, host and
  port; otherwise `connect` refuses and names `--code`.
- The end-to-end script holds every device to the tree its own actions
  must give, and approves a mass change only up to the number of files
  it removed or overwrote itself.

## 2026-11-27: the real clients (crates/fs, crates/remote, crates/cli)

- HTTP: `ureq` 3 with rustls, blocking, HTTP/1.1 with keep-alive. The
  core's `Remote` is synchronous and the engine runs one operation step
  at a time, so an async runtime would be carried for nothing. No gzip
  feature (file contents are never compressed on this API), no redirect
  followed, no proxy read from the environment, no request repeated by
  the client. Looked at again when transfers run side by side (HTTP/2,
  several chunks at once).
- An answer without `X-Hearth-Instance` is a lost answer, never a
  refusal: only Hearth's own answers may make the engine conclude
  something (a proxy's 404 is not "the file is gone").
- Plain HTTP is accepted for a loopback address only. That is how the
  tests reach a server on the same machine; there is no switch that
  allows it anywhere else.
- The wait is ended early by answering what the server answers when the
  time runs out, and the request left open is taken up again by the
  next wait with the same cursors. The engine needs no notion of an
  interrupted request, and an idle device still holds one request.
- The token: the HTTP crate rotates it itself behind `TokenStore`,
  which must store durably before the new token is first used. The
  headless client's store is a file of mode 0600, chosen explicitly
  with `--token-store file`; the system secret stores come with the
  desktop clients. Only one process works in a home (a lock), because
  two programs with one token look like a copied token after a
  rotation.
- Linux file system calls go through `rustix`'s safe wrappers
  (`openat2`, `renameat2`, `statx`, inotify): crates/fs has no `unsafe`
  of its own. Every path is resolved beneath the root's descriptor
  without following links or crossing mounts.
- The volume's id for the root guard is the file system's id
  (`f_fsid`), not the device number, which changes when a disk comes
  back under another number. A file system whose id changes between
  mounts stops the client at the root guard (`confirm-root` goes on):
  the safe direction.
- The command line is one loop on one thread that owns the engine; the
  watcher, signals and commands reach it through one channel. Commands
  reach a running client over a Unix socket in its home.
- One home is one synced folder and one device. Several folders are
  several homes, not a list inside one client: each has its own
  database, token and lock, and nothing is shared that could mix them.
- The client's settings are a JSON file, read and written with the
  serde the HTTP crate already needs; no further format.
## 2026-11-27: the engine follows R20 to R41 and contract (f), (g)

- Ignored names are filtered where each picture is made, with no new
  state (R21): the scanner makes no local picture for an ignored name; a
  linked node whose entry on Hearth takes an ignored name (or one of the
  engine's own) gives Hearth's picture to a node of its own, which is
  never planned. The entry stays held, which is what keeps a folder from
  being deleted over it.
- A resync without the base drops what was held when it starts, not when
  its listing ends (R22): during the listing nothing can be matched by an
  id or judged against a base of the other past.
- A 404 never removes an entry. The node is handed back, nothing is
  planned until the feed has been read to `more: false`, and if no row
  the request named changed, the 404 cannot be true and the mount is
  resynced. A delete answered 404 is finished by the feed's marker, not
  by the 404.
- A mount under a held id with another storage or root: the held one
  leaves by R6 and its nodes pass to the home mount, still shut out of
  sync, so nothing of its folder can go into the new mount. For the home
  mount the sync root stays its place and is resynced by content.
- The mark "in Hearth's trash" lives on the base and holds the id that a
  `trashed` marker took (R37). It is durable (a restart between the
  marker and the local removal must not cost the proof for a whole mass
  deletion waiting for approval), indexed (`Store::synced_trashed`), and
  a restore gives the entry back to the node that held it. Schema
  version 2.
- An upload given up after its session was started stays in the journal
  as `Aborting` until Hearth answered the abort (R26). Why it was given
  up is kept in memory only: after a restart the node is planned again,
  and listed again if the cause stands.
- Mounts held back for a storage that is down (R31), owners whose quota
  is full (R35) and 404s waiting for the feed are kept in memory: each
  is set again by the first refusal after a restart, and the safe side
  of forgetting is one more request.
- When the clock is seen to run backwards, every retry time is brought
  forward to now; a network change does the same for what backs off. An
  early retry costs a request, a stranded one leaves a file unsynced.
- A step that answers `Idle` names only timers still ahead, and the wait
  is not sent while a retry time has not come: a host cannot spin on
  either. `Engine::wait_remote` says which case it was (`WaitOutcome`).
- Two entries whose names one volume folds together are never placed in
  one pass: the planner keeps the names that operations in flight are
  about to take, and every operation that gives a name on disk checks
  the store's key first. The store's constraint is then unreachable from
  two valid names on Hearth.
- A node listed as a name clash is planned again when the node holding
  the name changes or goes (kept in memory; every listed node is planned
  again at a start).
- The replaced file of a download is compared with the base by content,
  not only by file identity: a synced content under another identity is
  held, not made a conflict copy.
- An upload in one request that may have reached Hearth (its answer was
  lost, or the process stopped) is kept across a restart and, if the
  file changed meanwhile, waits for the feed before it is given up: an
  entry at its place with exactly the hash that was sent is the device's
  own upload and becomes the base (contract 8.5; R27: both the device's
  file and Hearth's entry had that content). Otherwise the newer edit
  would end as a conflict copy of a file nobody else ever wrote.
- A folder's one-request delete refused with "changed since the cursor"
  is tried again after the feed has been read, not split for good: the
  device's own writes are above its cursor until then.
- `PauseReason::NoHomeMount` is gone: a mounts answer without the home
  mount is a failure of the server, retried (R31).
- The engine's own folder at the sync root is not counted among the
  ignored items; stray `*.hearthtmp` names are.

## 2026-11-24: the core follows the rulings R1 to R19 (sync.md 3.17)

- Case folding (R7): Unicode simple case folding, statuses C and S of
  CaseFolding.txt, applied to the NFC name and not normalised again. The
  Unicode version is the pinned compiler's standard library tables:
  Unicode 18.0.0 (`char::UNICODE_VERSION` of Rust 1.100.0). The table in
  `names::fold_char` covers where folding differs from the library's
  lowercase mapping. Changing the compiler's Unicode version is a
  migration of the database's name keys: a commit of its own.
- The device label (R3), which of two NFC-equal local names syncs (R4),
  the engine's own names compared as the volume compares them (R14), the
  exact default ignore list and ignored items as a count, not problems
  (R16), as the rulings say.
- A circle of waits is broken by parking a node under one of the
  engine's own temp names, tied to that node (R15: no invented visible
  names); the scanner follows a node parked so.
- Temp files the journal does not name go to the holding area, never
  unlinked (R14, R17).
- Read-only moves are undone on the device, a late 403 included (R18);
  an unknown hash on Hearth is not a difference (R19); an item moved out
  of a folder the other side deleted survives (R8); a name this device
  cannot hold leaves only the name behind (R10).

## 2026-11-24: the reference model stands alone (sync-model)

crates/model depends on no crate of the workspace and on one outside
crate, unicode-normalization (NFC is part of what a name is, sync-api
13). It has its own seeded random generator (SplitMix64) and its own
shrinker over the scenario text instead of proptest's: a seed must give
the same scenario on every machine and compiler for ever (I13 and the
seed archive), and the archive keeps scenario text that anyone can read,
edit and replay with this crate alone. The model does not call the
core's `guarantees` functions (docs/observation.md 4): two independent
judgements are the check.

## 2026-11-24: crash dumps, large files, the mirror's one route

- Two crash dumps (13 MB each) were committed in crates/core. Removed in
  an ordinary commit; history is not rewritten here (the public mirror's
  filter drops them from every commit). Core dumps are off in every test
  run (`ulimit -c 0`, `--ulimit core=0` in `ci/cargo.sh`), ignored by
  patterns that match only dump files (a bare `core` rule would also hide
  the crate folder crates/core), and any file over 5 MB is refused by CI
  and by the pre-commit hook.
- The public build copy is made only by `tools/export/public-mirror.sh`,
  deterministic and fast-forward only, so it can run after every merge
  without anyone choosing what to rewrite by hand.

## 2026-11-24: platform order and device sign-in (Maintainer's answers)

- Linux first (his Dell), with good Windows support as well; macOS after.
  The Linux file system implementation and its real-file-system tests come
  first when step 3 arrives. Windows name and path rules (reserved device
  names, trailing dots and spaces, case-insensitive volumes, long paths)
  are first-class in the core's name handling and decision table from the
  start (`VolumeRules::WINDOWS`, the corpus); macOS's decomposed names are
  handled in the core's logic now, its platform work comes last.
- A device's sync sign-in renews every 30 days and ends after 180 days
  idle, as the contract has it (sync-api.md 3.4).

## 2026-11-24: the core's step-1 choices (sync-core)

- One step per node and planning pass. A composite cell of the decision
  table is done as its first step; the base then records what both sides
  agree on and the node is planned again. Every step's precondition is
  checked against the world after the previous one, never against a plan
  made earlier. Slower by a planning pass per composite cell, which is
  cheap; simpler to prove.
- Waits are persisted and targeted: a node that cannot go yet records the
  node it waits for, and the transaction that changes that node wakes it.
  Without this, a first sync of a million files would plan the waiting
  ones again after every completed download (quadratic).
- The planner runs only when every mount is caught up and no scan is half
  done (contract 6.6 rule 7, and so an item moved between two folders is
  never seen as deleted from one before it is found in the other).
- Recovery keeps only operations whose restart would redo a transfer or
  leave a file between two places; all others are dropped and planned
  again from the pictures. Safe because every remote write carries its
  condition: a write that had succeeded before the crash shows in the feed
  and the planner finds both sides agree.
- Hearth's picture keeps the parent's Hearth id, not a node: the feed and
  listings may deliver a child before its parent (F3), and this needs no
  table for orphans.
- Ignore rules: a matcher of our own (about 200 lines, tested against
  gitignore's documented cases) instead of the `ignore` crate, which
  brings a directory walker, threads and file reading the core must not
  have.
- Name keys: NFC always (one name on Hearth is one name here, even on
  ext4), plus Unicode simple case folding on case-insensitive volumes,
  from the standard library's lowercase mapping and a table of the
  characters whose folding differs. The fs crate's probe of the real
  volume decides which rules apply.
- Conflict copies' local time comes from the `Clock` interface's offset,
  so the simulator controls it.
- A missing mount root (a share's folder gone from disk) leaves that
  mount alone, as a missing sync root pauses everything (I6 for mounts).
- Mount gone from Hearth's list: its local folder is kept and listed,
  nothing deleted (docs/contract-questions.md Q2).
- Dependencies: `sha2` (SHA-256, RustCrypto), `unicode-normalization`
  (NFC), `rusqlite` with bundled SQLite (the store), `proptest` (tests
  only). Nothing else.
