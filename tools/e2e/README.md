# End-to-end runs against a real Hearth

For developers: the built program, tried as people use it, on Linux, Windows
and the Mac.

`sync_e2e.py` drives the built `hearth-sync` program against a running
Hearth server with two devices (two homes, two folders) of one temporary
account, on generated files only, and checks in every stage that both
folders hold exactly what the script wrote: no byte lost, altered or
invented.

    tools/e2e/sync_e2e.py --url http://localhost:PORT --user NAME \
        --password-file FILE --bin target/release/hearth-sync \
        --work /path/on/disk [--files 3000] [--stage all]

The account must be a temporary one made for the run, and empty: the
script signs in as that person to confirm each device (the browser's
half of the device grant, through the web API), and creates, changes and
deletes files there. It never touches another account, and it stops at
its first look if the account already holds anything. `--work` must be
on a disk (not a memory file system). The script makes a folder of its
own inside it (`sync-e2e-<pid>`) and removes only that at the end,
unless `--keep` is given or the run failed in any way, a check or an
error of the script itself: everything is then left in place for
looking at, the devices stopped but still connected. Beside the devices'
folders, homes and logs there is `acts.log`: every act of the script on
a synced folder with its time, which is the history of whatever path a
check failed on.

`with-hearth.sh HEARTH_CHECKOUT WORK -- COMMAND` runs a command against
a throwaway Hearth built from a checkout's committed state, on its own
database containers, with one account made for the run, and removes all
of it afterwards. `with-hearth.sh --build HEARTH_CHECKOUT PROGRAM` builds
only the server program; with `HEARTH_E2E_PREBUILT=PROGRAM` a run uses
it instead of building (it must have been built from the checkout's
present HEAD). `--relay` (plain-HTTP servers only) puts the first
device behind the script's own relay, which the `network` stage cuts
and which lets the `large` stage count the bytes sent.

`together.py` runs two devices and Hearth's web interface side by side,
with a second person and WebDAV: editing and renaming on both sides,
names that differ only in their form, trash, sharing and taking back
rights, locks, large and many files. It needs two empty temporary
accounts on a throwaway Hearth:

    tools/e2e/together.py --e2e tools/e2e --url http://localhost:PORT \
        --user NAME --password-file FILE --user2 NAME2 --password-file2 FILE2 \
        --bin target/release/hearth-sync --work /path/on/disk [--case dav]

`together_test.py` tests its comparing code without a Hearth.

`mac-run.sh SERVER_FOLDER WORK` is the run on a Mac, which has no
containers: Hearth's server program built for macOS, on a PostgreSQL 18
and a Valkey from Homebrew that run in WORK
(`.github/workflows/mac-e2e.yml` builds the one and installs the
others). It runs every stage a Mac can, `diskfull` on a small APFS disk
image.

On Windows `.github/workflows/windows-e2e.yml` runs Hearth in WSL and the
script beside it on Windows.

The soak runs through `soak-run.sh DIR HOURS PEER_IMAGE [ROUNDS]` on the
test machine (DIR holds the built server and client and a copy of this
folder; see the script's head), as rounds of 24 hours in a row, each from
a fresh start and with a random seed of its own:
`setsid nohup DIR/e2e/soak-run.sh DIR 24 PEER_IMAGE 3 </dev/null >/dev/null 2>&1 &`.
Each start is a series with its own folder, `DIR/series-TIME` (a round's
folder, log and CSV); nothing of an earlier series is touched, and a
second start while one runs is refused. A failed round ends the series and
keeps its folder. `DIR/status` says whether the series runs, passed or
failed, the round, its seed and its planned end; `DIR/soak.log` is the
running round's log; `DIR/results.txt` has a line for each start and end.
`SOAK_SEED=N` with one round makes a round's random choices again. The
containers are named after DIR and labelled `hearth.keep` (an earlier soak
was lost to a clean-up that took them for leftovers), and a run removes
only those it made. A TERM to the launcher ends the round in good order.

Besides the ordinary changes the soak uses folder names again at once
(`Run.reuse_names`): folders made in turn under one working name, a tree
replaced by its next version, two folders swapped, one moved out with
another taking its name, a link or a file left where a folder was; and
writes into what was made there only later, so a folder the client does
not watch shows at the next comparison.

And it takes files out of a client's reach for a while
(`Run.out_of_reach`): into a folder whose name is not UTF-8 or is another's
in the other accent form, or into one that cannot be read, and then back or
to another folder. The other machine must not lose them meanwhile.

`soak-watch.py` runs every hour on a machine that is always on and reads
that status over ssh. It mails once, through the program it is given
(`--mail-command`), when the soak fails (with the first lines of the
failure), its launcher dies, no comparison comes for three hours, a
container goes missing or the machine stays silent for six hours; once
for each round that passes; and once at the end. A mail that cannot be
sent fails the look (`OnFailure=` in the service) and is sent by the next.
`soak-watch.service` and `soak-watch.timer` are the example units.
`soak_tools_test.py` tests all of this with stand-ins for docker, ssh and
the server.

When the client's mass-change guard asks before many files are removed
or overwritten at once, the script approves, as the person would, only
what it did itself: at most as many files as the script removed or
overwrote since the folders last settled. A client that asks about more
has planned a removal nobody made, and the run fails.

With `--trace` each device writes the client's trace beside its log
(`<device>.trace`, through `HEARTH_SYNC_TRACE`): every change it made to
its folder, every request to Hearth with its answer, and every hint of
the watcher, one line each, stamped in milliseconds (a write to Hearth
also gets a `send` line before it goes, so one cut off by a kill shows). Laid beside
`acts.log`, it shows which side did what to a path a check failed on.

Stages (`--stage`, several allowed):

| Stage | What it does |
| --- | --- |
| `bulk` | Several GiB of generated files (`--bulk-gib`, 5 by default), half written on each device, synced both ways at once while each device is killed (SIGKILL) and the first one's line is cut in the middle of transfers; then creates, edits, renames, moves and deletes on both sides with a large file replaced on each, a kill and a cut again; a restart; and at the end every file on both devices hashed again and compared with what the script wrote. Needs `--relay`; not part of `all` |
| `big` | A generated folder of `--big-gib` GiB (50 by default: `--big-small-files` small files, media of 4 to 40 MiB, files of 4, 5, 10 and 20 GiB) written on the first device and synced to the second, with kills, reboots of the second's machine and cuts of both lines in the middle of transfers; a 10 GiB folder renamed, which must cost one request and no transfer; 1 MiB changed inside the 4 GiB file on the second device, which must move a few chunks each way; new files the other way with faults; at the end both restarted and every file hashed on both devices and in Hearth's file store (`--hearth-files`, set by with-hearth.sh). Needs `--relay` and `--trace`; with `--peer-image IMAGE` the second device runs in a container of that image (a second machine); `--compressible` makes the large files a sixteenth random (8 KiB in every 128 KiB), to fit a compressing disk. With `--faults-in-groups` each fault waits until the device's trace shows a batch or a chunk in the last second and is then made at once, and the stage fails unless a kill of each device and a cut fell so. After the first sync it says, from the traces, how many batches were in flight at a kill and how many batches, batch reads and chunks lost their answer to a cut line. Not part of `all` |
| `soak` | The long run, on two machines: random changes on both devices for `--soak-hours` (168 by default), with cuts of either line, kills of the first device and reboots of the second's machine at random; every `--soak-period` seconds (3,600) both settle and are compared with the script's record, and each device's memory, file handles and database size go to `soak.csv` in the run's folder. Needs `--relay`; best with `--peer-image`. Not part of `all` |
| `scale` | `--scale-files` (200,000 by default) small files up from one device and down to the other in folders of a hundred, then a restart of both: the times to be up to date, the files a second and each client's peak memory; with `--trace`, the requests each device made, by kind; not part of `all` |
| `slowline` | A slow line both ways (`--line-kib`, 16 KiB/s by default): `--slow-files` small files and `--slow-large` of 3 MiB up from one device and down to the other, several requests at once. Needs `--relay`; not part of `all` |
| `basic` | A few thousand generated files up from one device and down to the other; edits, renames, folder moves, deletes in both directions |
| `conflict` | The same file changed on both devices while both are paused: both versions must survive, one as a conflict copy |
| `large` | A large file's upload killed (SIGKILL) in the middle, then resumed |
| `kill` | A churn of changes while one device is killed at random moments and restarted |
| `network` | The same churn while the connection to Hearth is cut and held at random moments (the script's own relay) |
| `diskfull` | A device whose folder is on a small volume (given with `--small-volume`; the script makes a folder of its own there and removes it) meets more than fits: it is never stopped, lists only the downloads waiting for space, damages nothing, and goes on by itself when room is made |
| `clock` | A device whose clock is wrong by years (given a preload library with `--clock-shim`) syncs the same; the stage first reads the year in the device's own log lines, and fails if the clock was not moved |
| `link` | A synced folder moved out of a device's folder with a symbolic link (on Windows a junction) left in its place: nothing leaves Hearth or the other device, over a restart too, and it syncs on once it is put back. Not part of `all` |
| `spelling` | For a disk that takes case for the same name (macOS, Windows): a file and a folder renamed in their case alone, and on macOS a file edited through the other Unicode form of its name; both devices must hold the names as they were given. Not part of `all` |
| `inuse` | Windows: Hearth's new version of a file a program has open. Not part of `all` |
| `placeholder` | Windows: another program turns a synced file and a synced folder into placeholders (entries whose content it keeps elsewhere): nothing leaves Hearth or the other device. Not part of `all` |
| `signout` | One device signs out: its folder stays as it was, and the other goes on. Not part of `all` |

`all` is `basic`, `conflict`, `large` and `kill`, with `network` when `--relay`
is given, `diskfull` with `--small-volume` and `clock` with `--clock-shim`.

What is checked, and how:

- Nothing lost, nothing altered. The script is the only
  writer, and it keeps the tree that must result from its own actions
  alone: a write sets a path's content, a rename moves a file or a
  folder with everything below it, a delete removes it. That record is
  never read back from a folder after sync has had it. In every stage
  the folders have settled only when each device holds exactly that
  tree, files by SHA-256 and folders by name. Two devices that agree
  with each other on a tree that lost a file do not pass.
- Nothing half written, nothing invented. While a stage is
  running (a device killed, a line cut), every file on a device that
  only receives it must be a whole content the script wrote, or empty.
  Empty is let through and counted in the run's last lines: an in-place
  overwrite on the writing device truncates the file first, and a
  client may see it at rest in that instant. Half of a content never
  passes.
- The same everywhere: every device says "up to date" with nothing in
  flight, twice in a row, before and after its folder is read.
- Nothing left out: `status` lists nothing as not synced and no
  new conflict copy, unless the stage expects it.
- The conflict stage does not know the names the client gives conflict
  copies, so it checks its folder by itself (both versions of every
  file present, by hash; exactly one copy for each); once checked, the
  folder is part of the expected tree for the stages that follow.

To see the checks fail, `--sabotage delete-behind`, `edit-behind` or
`mass-delete-behind` removes or overwrites synced files on the receiving
device behind the script's record after the first upload of the `basic`
stage. Sync spreads the change faithfully and both devices agree; the
run must end with a failure (exit status 1). An exit status of 3 would
mean the fault went unnoticed.

`clockshim.c` is the preload library for the `clock` stage: it moves
the time one process sees by `HEARTH_E2E_CLOCK_OFFSET` seconds.
