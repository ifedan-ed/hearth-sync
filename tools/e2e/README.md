# End-to-end runs against a real Hearth

`sync_e2e.py` drives the built `hearth-sync` program against a running
Hearth server with two devices (two homes, two folders) of one temporary
account, on generated files only, and checks after each stage that both
folders hold the same bytes and that no byte was lost or invented.

    tools/e2e/sync_e2e.py --url http://localhost:PORT --user NAME \
        --password-file FILE --bin target/release/hearth-sync \
        --work /path/on/disk [--files 3000] [--stage all]

The account must be a temporary one made for the run: the script signs
in as that person to confirm each device (the browser's half of the
device grant, through the web API), and creates, changes and deletes
files there. It never touches another account. `--work` must be on a
disk (not a memory file system) and is removed at the end unless
`--keep` is given or a check failed (everything is then left in place
for looking at, the devices stopped but still connected).

`with-hearth.sh HEARTH_CHECKOUT WORK -- COMMAND` runs a command against
a throwaway Hearth built from a checkout's committed state, on its own
database containers, with one account made for the run, and removes all
of it afterwards. `--relay` (plain-HTTP servers only) puts the first
device behind the script's own relay, which the `network` stage cuts
and which lets the `large` stage count the bytes sent.

When the client's mass-change guard asks before many files are removed
or overwritten at once, the script approves, as the person would, and
says so in its output.

Stages (`--stage`, several allowed):

| Stage | What it does |
| --- | --- |
| `basic` | A few thousand generated files up from one device and down to the other; edits, renames, folder moves, deletes in both directions |
| `conflict` | The same file changed on both devices while both are paused: both versions must survive, one as a conflict copy |
| `large` | A large file's upload killed (SIGKILL) in the middle, then resumed |
| `kill` | A churn of changes while one device is killed at random moments and restarted |
| `network` | The same churn while the connection to Hearth is cut and held at random moments (the script's own relay) |
| `diskfull` | A device whose folder is on a small volume (given with `--small-volume`) meets more than fits; nothing is damaged, and it goes on when room is made |
| `clock` | A device whose clock is wrong by years (given a preload library with `--clock-shim`) syncs the same |

What is checked, everywhere: every file in either folder has content
the script itself wrote (nothing half written, nothing invented: I4,
I5); every content the script wrote and did not later replace or delete
is in both folders when they settle (nothing lost: I1 to I3); the two
folders are equal when settled (I7, I8); `status` lists nothing as not
synced unless the stage expects it.

`clockshim.c` is the preload library for the `clock` stage: it moves
the time one process sees by `HEARTH_E2E_CLOCK_OFFSET` seconds.
