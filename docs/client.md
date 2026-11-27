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

`LinuxFs` is the core's `Fs` on a real folder; `probe` reads what the
volume does with names and whether it can hold a sync root; `Watcher`
hands out hints from inotify.

What it keeps, whatever happens in the folder while it runs:

- Nothing outside the sync root is read, written, renamed or removed.
  Every path is resolved from the root's descriptor with `openat2` and
  "beneath, no symbolic links, no magic links, no other file system",
  and the last name is acted on relative to its folder with "do not
  follow". A link or a mount put into the folder in the middle of a call
  makes the kernel refuse the path; it never leads outside.
- The root is the folder found there first (device and inode). Another
  folder at the root's path, or none, answers `RootUnavailable` to every
  call until the marker is written again, so an unplugged disk or a
  replaced folder is never read as "everything was deleted" (I6).
- A synced file is never unlinked. `remove_temp` removes only the
  engine's own temporary names and `remove_held` only what is below the
  holding area; both refuse any other path without touching it.
- Putting a file in place is one `renameat2`: `RENAME_NOREPLACE` for a
  new name (it fails if the name was taken meanwhile), `RENAME_EXCHANGE`
  to replace (the replaced file is then under the temporary name, to be
  examined). A volume without them is refused at set-up, with the
  reason; so is a kernel without `openat2` (Linux 5.6).
- Symbolic links are reported as links with their target and never
  followed; sockets, FIFOs, devices and anything on another mounted file
  system are reported as special. The engine lists and skips them.
- Names are bytes. A name that is not UTF-8 is listed as it is; a name
  longer than the volume holds is refused as such, never cut.
- Only the owner's execute bit and the modification time are set on
  files; new files and folders get the system's default mode.

The watcher keeps one inotify watch per folder and maps each watch to
its folder through its parent, so a renamed folder goes on reporting
under its new path. A hint is told after a quiet half second (at most
five seconds after the first event). Lost events (queue overflow, the
root itself moved) are told as "scan everything"; reaching the system's
limit of watches is told once, and the folders beyond it are found by
the periodic scan. A hint is never a fact: the engine reads the folder.

Not built: macOS and Windows; mirroring a read-only share as read-only
modes on disk; noticing a network change (the client then finds a dead
connection by its time-outs).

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
  contract's written form before it is passed on, and an answer with a
  field of the wrong kind is a lost answer as a whole.
- A range of a file is passed on only if the answer says it is the
  range asked for, of the version asked for, uncompressed.
- The token goes to the origin given at sign-in only, over HTTPS (plain
  HTTP is accepted for a loopback address, for tests). It is rotated
  when the server's period is over, in the order that survives a crash:
  the answer, the durable store, then the first use. A rotation that
  fails changes nothing and is tried again an hour later.
- `wait` can be ended early (`WaitGate::interrupt`) when there is local
  news. It then answers "nothing new", and the request left open is
  taken up again by the next wait with the same cursors, so an idle
  device still holds one open request.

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
folder and one device; a second folder is a second home.

- `connect` starts a device grant, prints the page to open and the code
  to type there, and waits. Hearth never gives the client a password.
  The token is kept in a file only its owner can read, and only because
  `--token-store file` says so. `--exclude PATH` (repeatable) names
  folders not to sync from the start.
- `run` syncs in the foreground until Ctrl-C, SIGTERM or `stop`. Run it
  under the service manager to keep it running. It takes the home's
  lock: two clients never work in one home.
- `status` says what the client is doing and lists everything that is
  not synced with the reason, the conflict copies made, and a large
  removal that waits for `approve`.
- `folders` chooses what is synced. A folder left out leaves this
  device through the holding area; nothing is deleted on Hearth.
- `pause` stops all syncing until `resume` and is kept across restarts.
  `resume` also tries again after a stop whose cause was fixed.
- `disconnect` asks Hearth to remove the device and forgets it here.
  The synced folder is not touched.

How the loop works (crates/cli/src/host.rs): one thread owns the
engine, the database, the disk and the HTTP client. The watcher, the
signal handler and the control socket only put news into one channel
and then end the open wait. The loop takes all news, steps the engine
once, and repeats; when the engine has nothing to do it holds Hearth's
wait until the engine's next timer, a change on Hearth or news. A stop
or a command is acted on between two steps, never inside one.

## Trying it end to end

tools/e2e runs the built program against a real Hearth with two devices
and generated files, with kills, cut connections, a full disk and wrong
clocks (tools/e2e/README.md). docs/progress.md has the runs made.
