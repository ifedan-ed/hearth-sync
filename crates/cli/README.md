# hearth-sync, the command-line client

Linux, macOS and Windows. The folder to sync must exist; the client keeps its
own files (settings, the device's token, its state) in
`~/.local/share/hearth-sync` (Linux, macOS) or `%LOCALAPPDATA%\hearth-sync`
(Windows), or in the folder `--home` names. On Windows the folder must be
on an NTFS drive, on macOS (14 or newer) on an APFS
one. Do not put it inside iCloud
Drive, OneDrive, Dropbox or another sync program's folder.

    hearth-sync connect https://hearth.example ~/Hearth --token-store file
    hearth-sync run

`connect` opens a page of your Hearth in this machine's browser, where
you sign in and press Allow; on a machine without a browser, `connect
--code` prints the page's address and a short code to type there
instead. The client never sees your password. `run` syncs until stopped.

Some files are never synced, because programs and systems make them for
themselves: `.DS_Store`, `Thumbs.db`, `desktop.ini`, `*.tmp`, and Office's
and LibreOffice's lock files (`~$...`, `.~lock...#`). One made in the
folder stays on this device only. One that is on Hearth stays on Hearth
and is not kept here: a file somebody renames to such a name on Hearth
leaves this device, and Hearth has it. To have it here again, give it
another name on Hearth.

So is `lost+found` at the top of the synced folder.

A file or folder you delete is deleted on Hearth only once the client has
looked everywhere for it, since it may only have been moved. While a
folder cannot be read (it belongs to another account, say), it cannot
look there: deletes wait, and `status` lists them with that folder. Give
the client the right to read it, and they go on. Leaving the folder out
with `hearth-sync folders exclude PATH` ends the wait too, but then what
you moved into it counts as gone from sync and is deleted on Hearth: look
into the folder first. Likewise a file moved into a folder whose
name cannot be synced is kept on Hearth and listed until that name is
changed.

| Command | What it does |
| --- | --- |
| `connect SERVER FOLDER --token-store file` | Connects this device (`--name` for its name, `--code` to approve with a typed code, `--exclude PATH` for folders not to sync, `--events` for a desktop app: the sign-in as JSON lines, no browser opened) |
| `run` | Syncs in the foreground until Ctrl-C or `stop` (a second Ctrl-C ends it at once) |
| `status [--json]` | What it is doing; what is not synced and why; conflict copies; with `--json` also the stop's kind, the recent activity, the transfers under way and the limits |
| `folders`, `folders exclude PATH`, `folders include PATH` | Chooses what is synced; a folder that is only on this device stays where it is |
| `pause`, `resume` | Stops and starts syncing; kept across restarts |
| `approve` | Lets a large removal that waits for you go on; the rest of that run's removals are carried by the same answer |
| `keep` | Keeps the files a large removal that waits for you would take: they are put back |
| `confirm-instance` | Says a changed server is the right one |
| `confirm-root` | Says the folder now at the synced folder's place is to be synced instead of the one that was set up |
| `stop` | Ends the running client |
| `limits [--upload KIB\|off] [--download KIB\|off]` | Shows or sets the bandwidth limits |
| `transfers [N]` | Shows or sets how many transfers run at once (1 to 16; 4 unless set) |
| `disconnect [--forget]` | Removes the device from Hearth and forgets it here; the folder stays |

The token is kept in a file only you can read, in the client's own
folder, which must be yours alone (mode 0700; on Windows an access list
with you alone, which the client gives the folder it makes). On Windows
the running client listens on a named pipe only you may open
(`\\.\pipe\hearth-sync-<home's folder name>-<hash of its path>`), and
Ctrl-C, Ctrl-Break, closing the console, signing out and shutting down
stop it between two steps. Symbolic links and
special files are not synced and are listed by `status`. If the synced
folder goes away (a disk not plugged in), nothing is deleted anywhere:
the client waits and looks for it again every minute. The folder's
volume is measured at every start (how it treats case, Unicode forms and
long names); if the folder turns up on another kind of volume, the
client stops and says what changed. Stop the client
before unmounting the disk the folder is on. See ../../docs/client.md.

`hearth-sync limits --upload 2048 --download off` sets the bandwidth
limits in KiB a second (`off`: none; without arguments it shows them);
they are kept across restarts. While a limit is set, the transfers in
that direction go one at a time, so the limit is kept exactly.

Files move several at a time. Small files (under 1 MiB) travel in
batches, many in one request, where the server offers them; larger
files and the chunks of large ones go up to four requests at once.
`hearth-sync transfers 8` sets that number (1 sends one request after
another); it is kept across restarts and used from the client's next
start. Each file is still checked by its SHA-256 and recorded on its
own answer, and after a stop each file resumes on its own: none is sent
twice because it shared a request with others.

To run it as a service of your user, install
`systemd/hearth-sync.service` as the file says: it starts at
login (or at boot with lingering), restarts after a failure, and its
words go to the journal (`journalctl --user -u hearth-sync`).

For finding the cause of a fault, `HEARTH_SYNC_TRACE=FILE hearth-sync
run` appends to FILE one line for every change the client makes to the
folder, every request to Hearth with its answer, and every hint of the
folder watcher. It holds names and the shapes of answers, never file
contents; it is off unless the variable is set.
