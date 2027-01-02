# How the core is built

For developers: a note for whoever reads or changes `crates/core` and `crates/store`. The
plan (Hearth repository, docs/sync.md) says what the engine must do; the
contract (docs/sync-api.md) says what Hearth answers; this says how the
code is arranged to do it, and why. What can be observed from outside is
docs/observation.md.

## The pieces

    ids, names, ignore      values: typed ids, SHA-256, names and their keys,
                            the corpus of nasty names, gitignore rules
    tree                    the rows: three pictures per node, the journal,
                            transfers, problems, what was recovered
    store, memstore         the Store interface (reads by index, batches
                            all or nothing) and the in-memory store
    fs, remote, env         the outside world as traits: disk, Hearth,
                            clock, randomness, scheduling
    view                    places and paths of nodes, read from the rows
    plan, plan::table       the decision table as data, and the planner
                            that checks what the table assumes
    engine                  the state machine: start-up, Hearth's side,
                            the disk's side, planning passes, operations
    failure                 every error classified once
    observe, guarantees     what checkers can see, and the guarantees as
                            functions over it
    photo                   the photo uploader's shapes (no behaviour yet)
    testkit                 a small fake disk and fake Hearth (feature)

`crates/store` maps the rows to SQLite tables and passes the same
conformance suite as `MemStore`.

## Three pictures and a node

Every file or folder the engine has linked is a node, with up to three
rows: Hearth's picture (what the feed last said), the disk's picture
(what the last scan or the engine's own write saw), and the base (the
last state both agreed on). The node id is the engine's own, because an
item may be on one side only and both outside ids can change.

Rows keep parents, never paths. Hearth's picture keeps the parent's
Hearth id (so entries whose parent has not arrived yet, which the feed
allows, need no special table); the disk's picture and the base keep the
parent's node.

### Which reading set a remote row

Contract 6.6 judges a marker by the numbers alone (rules 5 and 6). Two
facts make the numbers not enough, and each remote row therefore keeps
the mount it is in and which reading of Hearth last set it
(`RemoteRow::source`: the feed, a listing, or an answer; schema 12):

- A number belongs to one storage (6.2). A row must name the mount its
  number came from, or a marker of one mount is judged against a number
  of another. The answer to one of the device's own writes, and the entry
  a refusal carries (8.4), name the mount of their parent as held
  (`Engine::mount_of_answer`). When a move's answer takes an entry to
  another mount, that is rule 4 for an answer: the node moves with it,
  the row takes the answer's number, and a folder is listed in its new
  mount in the same batch, because what is held below it still names the
  old mount (6.2: inside one storage its contents keep their numbers, so
  the new mount's feed may never send them).
- Moving a folder does not renumber what is in it (6.2, 9.5). An entry
  can be back in a mount with exactly the number of its own departure
  from that mount: it left (the marker and its new state take one
  number), and a folder holding it moved in later.

The rule, for a marker of id `x` at number `s` read in the feed of mount
`M`:

1. Only a row of `x` held in `M` is judged (rule 5). A row of `x` held in
   another mount is left as it is (rule 6). Below an id not held in `M`,
   the rows kept aside for their parent (rule 3) with a number at or
   below `s` are dropped, and only rows the feed or a listing set can
   have been kept aside: a row an answer set is never dropped so.
2. The row is newer than the marker, and the marker is ignored (rule 6),
   when its number is above `s`, or when it equals `s` and a listing set
   the row. A listing shows the mount after every marker at or below its
   cursor, that is after every marker the feed had not yet given when the
   listing began, and the only way to hold `x` in `M` at the number of its
   departure from `M` is the folder that moved in, after the departure.
3. Otherwise the marker applies to the row (a number at or below the
   marker's, as rule 5 says) and to what is held below it in `M`; a row
   below it held in another mount is not this marker's. At the same
   number a row the feed or an answer set takes the marker: in one
   mount's feed a move's marker comes with the upsert of the entry's new
   state at the same number, which puts the row back (`upsert`, the
   departed arm); and an answer's row names the mount the entry went to,
   so the old mount's marker meets no row of its own.

A listing that delivers the state already held, at the same number, makes
the listing the row's source (it is the later reading of that state). A
row of a database older than schema 12 reads as set by the feed, which is
how every row was judged before.

Test: `props::regression_a_file_moved_out_of_a_share_in_a_folder_moved_into_it`
(the review's seed 6090435533843523561 of
`random_changes_with_an_ignored_name_and_a_share`).

## The step

`Engine::step` does one unit of work and commits what it learned before
returning (durable as "The durability boundary" below says): a request
to Hearth, a folder read, a file hashed, a planning
pass, or one durable step of one operation. Nothing runs between steps,
so a simulated crash is simply dropping the engine between two calls.

The order inside a step is fixed (start-up, Hearth, disk, plan, operate,
trim), and the only choice the engine makes between equals, which
operation to step next, goes to the `Scheduler`. Everything else is
determined by the store's rows, which are always read in key order.

A step that looks at the disk before a write and a read of the folder
give one answer about a name. Where a step is to tell Hearth of an item
because of what stands at a name (a delete held back for an item put
back, a folder made, a move sent), it asks `Engine::at_name`
(`engine/exec/at_name.rs`): the entry a read would hold at that name's
key, under the name the disk holds, and whether a read pictures it. The
reader and the function choose among spellings of one key by the same
rule (`rank_among_spellings`). docs/decisions.md (2026-12-15) lists the
looks that ask it and those that need not.

## Planning

The planner runs only when every followed mount has answered `more:
false`, no listing or departed entry waits (contract 6.6 rule 7), and no
folder or file waits to be read.

### A folder's identity

A volume gives a freed file number to the next new item (ext4 does), so
a folder deleted and made again can come back under the number it had.
The number alone therefore never says "the same folder". A folder's
identity is its number and its birth time, wherever the scanner
recognises a folder by what the disk reports:

- at its own place (3.4 rule 1, and the look before a folder is read as
  itself): `Engine::folder_known_here`;
- at a new place (rule 3, a move): `Engine::same_folder`, and, for a
  folder the engine itself was moving, the journal's witness
  (`Engine::moved_here_by_the_journal`, below);
- when the store is asked whether a missing folder is held elsewhere:
  `Engine::held_elsewhere`.

With a birth time on both readings, the stored picture's and the disk's,
the birth time decides alone: equal or earlier is the same folder
(`same_birth`; limits 6 and 7 below), later is a new folder under a
reused number. A folder at its own place that is not the known one is
then read by the rules after rule 1: in home, rule 2
keeps its node by the name (the folder stays on Hearth, what it held is
deleted there and what is new in it is created: the person's change,
exactly); a mount's folder this device synced is never taken by rule 2
(E70), so the mount is listed `mount_root_missing`, the new folder is
the person's own, listed `mount_place_taken`, and nothing is sent into
or removed from the mount (the lead's ruling of 2026-12-02). What was
synced already and moved into a folder listed so goes on following
Hearth, a delete included (R55; docs/decisions.md, 2026-12-22, E112).

A volume without birth times (or a picture stored before birth times
were kept: either reading without one). One rule, no guess:

- At a new place (rule 3) a folder is the known one only while one of
  its known children is still inside it (E36). A folder with no known
  child is never a move of the person's. One exception, which is no
  guess: a folder found at the very place a move on the disk in the
  journal was taking it to, under the moved folder's number, is that
  folder (`moved_here_by_the_journal`, E90). The operation's row was
  durable before the engine's rename and names both places, so after a
  stop or a failed call between the rename and its record the row says
  what the disk cannot. The look is the one every finished rename of
  the engine's is given (`folder_known_here` at the target; for a
  mount's folder its rule below, except that a note of the folder gone
  from its old name does not count against it: the engine moved it).
- At its own place, a folder that is not a synced mount's folder is the
  known one by its number. Rule 2 would keep its node by the name
  anyway, so no answer could change which node it is, and no read is
  spent on it. What it holds is read when the watcher names it, as for
  any folder (with a birth time a folder made again is read through at
  once); where the engine's own rename would take that news away, the
  engine reads it (below).
- At its own place, a synced mount's folder is the known one unless it
  holds something and nothing in it is known: neither by number and
  content (a known child, below) nor by the name, of any kind, of a known
  child (`has_known_name`). What sync leaves alone (ignored names) does
  not count as something it holds. So an ordinary save (a new file
  renamed over the old: the name stays, the number changes), an edit in
  place (the size and the time change), a rename of some of its files
  and the person emptying it are never the folder made again; made
  again with only new items it is the person's (`mount_root_missing`,
  `mount_place_taken`, nothing sent, nothing deleted on Hearth). A
  mount's folder known so, by what it holds, is read whenever the folder
  above it is read: the watcher may name only the folder above (inotify
  tells a folder removed and made in it, and nothing inside the new
  one), and only the folder's own read shows what is gone from it.
- A mount's folder seen missing (read gone, so listed
  `mount_root_missing`; the scans' note of it, `absent_roots`, comes back
  from that listing at a start, with or without the folder's base: a
  restore of Hearth drops the base and not the note (seed 24037), and a
  replaced root confirmed takes the listing away with the note) is found
  again at its place as the known folder only by a known child by number
  and content: put back whole, it is the mount's again, planned again
  and read through. A folder made at its place after it was seen
  missing, empty or holding only names the mount had, is the person's:
  `mount_root_missing` on the mount, `mount_place_taken` on the folder,
  nothing sent and nothing deleted on Hearth (the ruling of 2026-12-02,
  point 2: "full or empty, is theirs"), whatever folders the watcher
  names (`tests/mount_folder_seen_missing.rs`). Before, an empty one was
  taken for the mount's emptied, and the end hung on the news: news of
  both folders deleted the mount's files on Hearth, news of one left
  them on Hearth, not on the device and covered by nothing. Without
  birth times, "seen missing" is what tells the two readings apart; with
  them, the birth time does, as everywhere.

Limits of that rule, all only on a volume that keeps no birth times
and hands a freed number out again (NFS exports and some FUSE and
network file systems; not ext4, APFS, NTFS or HFS+ as the scanner reads
them), and only when the mount's folder is deleted and made again
between two looks:

1. Made again empty, it reads as emptied: the mount's files read as the
   person's deletions and are deleted on Hearth, behind R1's question
   where the count crosses it, and into Hearth's trash where the mount
   has one, whatever folders the watcher names (the folder is read when
   the folder above is). Not when the engine read the folder gone in
   between: then it is the person's (above).
2. Made again with an entry of any kind under a name the mount had (as
   the volume compares names), it reads as the known folder, and all
   that it holds is sent into the mount: a file under a name the mount
   had replaces the mount's file on Hearth with the person's content
   (an edit; a folder there is a retype), every other file or folder
   the person put there goes into the mount as new, and the mount's
   files that are not there read as deleted, as in 1. For a share this
   is content of the person's, which they never put into the share,
   reaching the other people of the share, and their file replaced by
   it.

3. The other way round, with no delete of the folder at all: every
   known file of the mount's folder gone and other names there between
   two looks leaves the same disk as the folder made again with new
   items, and reads as that. The mount stops, listed
   `mount_root_missing` and `mount_place_taken`; nothing is sent and
   nothing is deleted on Hearth
   (`without_birth_times_every_file_replaced_by_new_names_reads_as_made_again`).
   The other choice would send the person's new files into a share and
   delete on Hearth on a guess; a stop the person sees and can end is
   the safe side (the lead's ruling of 2026-12-04). The person ends it
   as any `mount_root_missing`: they move their folder off the place
   and ask to sync the share again.

4. For the folder a mount that left kept on the disk (below, "A
   mount's folder gone from the disk"): made again under its number
   with an entry of any kind under a name the leftover had, it reads as
   the leftover, and is set aside whole when the mount returns (E144),
   with all the person put there. Nothing of it goes into the share, and
   nothing of the share is deleted.

5. A mount synced empty has no known child, so its folder made again
   with files is, on the disk, the first files put into an empty mount:
   they go into the mount
   (`accepted_limit_without_birth_times_an_empty_shares_folder_made_again_with_a_file_sends_it`).
   Nothing on such a volume tells the two apart: the folder has the
   same number, no birth time, and nothing in it that the tree knew.
   A rule that refused it would refuse the first file anyone puts into
   an empty share.

9. The journal's witness (E90): while a move on the disk is in the
   journal, the person deletes the folder (at its old name, or at the
   target after the engine's rename) and makes a folder at exactly the
   target's name, between two looks, and the volume gives it the freed
   number. It reads as the moved folder: it keeps its node, and so its
   id, shares and versions on Hearth; what the old folder held reads as
   deleted and what is new in it as new (the step that records the move
   reads the folder through, `read_a_folder_known_by_its_number_alone`).
   The person's delete of the folder itself is taken for "emptied".
   Nothing is lost: every removal that follows is of a child read
   missing, behind its own checks. For a mount's folder limits 1 to 5
   say what "emptied" and "a name it had" cost. A file is not taken so:
   the step asks a file at the target for its size and time as well
   (`same_file`), as a read does.
   An item held at such a target because its folder cannot be listed
   stays held for as long as that lasts (`held_at_its_moves_target`):
   its move is not recorded until the folder is readable, and the
   folder's listing says why.

7. On a volume with birth times: an item whose birth time under its
   number is the known one or EARLIER is the same item (`same_birth`);
   only a later one means "made again". APFS moves a birth time back to
   the modification time when that is set to before it (`touch -t`,
   `rsync -t`, archive tools), and no file system gives a new item an
   earlier birth time than the one it replaces while its clock runs
   forward. The hole: an item removed and made again under its reused
   number after the clock was set back past the OLD item's birth time
   reads as the old item. That needs a volume that hands numbers out
   again, a remake, and a clock step backwards larger than the old
   item's whole age (months, for a share's folder synced months ago; a
   time-service step of seconds reaches only an item made seconds
   before). What it then costs is what limits 1, 2 and 5 say of a
   volume without birth times. A file is judged by its other witnesses
   as well (size, times, then content), so this matters for folders.
   (Limit 6, an item made again within one tick of an ext4 volume's
   clock, is written with the real-disk measurements.)

   Measured by the real-disk tests of crates/fs on three systems: no
   act moves a birth time later on a living item on any of them. APFS
   moves a birth time back when the modification time is set to before
   it (set to 2001, then to 1999; setting it to 2010 afterwards leaves
   1999), for files and for folders, under the same number; a change
   of mode, an extended attribute, a write, children added, a later
   modification time and a rename all leave it. APFS and the Windows
   volume handed out no number twice in 4,021 items made. On Windows a
   name made again gets the OLD creation time under a NEW number in
   about 4 of 10 tries (the system's tunnelling of a name's times), so
   the number stays the first test, as it is. ext4 hands a freed
   number out again at once, and its birth time is stable.

8. Of files, on every volume, and the one window no test can reach
   (the test kit acts between the engine's calls of the disk, never
   inside a step's own sequence of them): a save into a file that
   keeps its size and puts the old modification time back,
   - into a downloaded file between its landing at its name and the
     record of it, in the same run (`downloaded_pictures`: "the
     engine's own" is the journal's number with the size and
     modification time read just before the file was put in place), or
   - into the old file of a download that is undone, while it is off
     its name or before the record (`download_unswap`: number, size
     and modification time),
   is recorded with the hash the engine held. The change time cannot
   tell either, because the engine's own renames move it inside the
   same window. Nothing closes it: the only witness left is the
   content, and reading every downloaded file once more after its
   landing would double the disk work of every download for a save
   that must fall into a few calls and forge its time. The cost is
   bounded: the save is not sent until the file changes again; it is
   never lost, since before anything replaces or removes a file its
   content is compared under a temporary name and a content that is
   not the recorded one is kept (R24, I2). After a stop the window
   does not exist: the content is read (`downloaded_pictures`, rule 1
   of the decision of 2026-12-05).

Limits 2, 4 and 5 are those where content of the person's reaches a
share they did not put it in; limit 2 also replaces and deletes there.
In 1 and 2 the deletions are what the person's own removals mean anyway. The
other choice (empty reads as made again) would stop a share, listed,
whenever the person empties its folder on such a volume, and the rule
before this one (a known child by number and content only) stopped it
after any edit of its only file (the simulator's regression e61).

A known child is an entry under a known child's number that is of its
kind and, for a file, the known file by rule 3's own test (its size and
mtime where there is no birth time): the number alone is no evidence,
because the numbers of what the deleted folder held are freed with it
and go to the next items made, which are often the first files put into
the folder made again (`is_known_child`).

The executor's looks before it renames, steps aside or removes an item
on the disk ask the same question, by the same test
(`Engine::is_the_pictured_item`): the item there must be the one the
plan was made for. A file is that by the metadata the scanner compares
(3.3), a folder by this section's identity; if it is not, the step does
not run and the folder is read. A picture written after the engine's
own rename carries a hash only for the size and time it was read from.
By the number alone, a file saved just before the engine's rename was
recorded as synced with its old hash, and a share's folder made again
was moved as the share's (review of 2026-12-04, second round;
tests/rv8_looks.rs).

Where the look could not prove the folder (no birth time on one of
the two readings, so the number alone, or the one rule for a mount's
folder), the engine reads the folder with everything below it right
after its own rename of it (a move, a step aside; the same after a
stop, since every way through a move ends in the one record):
`Engine::read_a_folder_known_by_its_number_alone`. The rename takes
away what would have shown a folder made again: the watcher's news of
the person's act names the old path, which is gone, and the picture
written at the new name is the folder's present one. Without the read
the pictures of what the old folder held stood as if on the disk and
the two sides stayed apart with nothing listed. With it, what is
missing reads as the person's deletes and what is new as new; for a
mount's folder that is limit 1 (made again empty) or limit 2 (with a
name the mount had), and a folder made again with only new items never
passes the look. A folder's removal needs no such read: the disk
refuses to remove a folder that holds something, and that refusal has
the folder read. The cost is one listing per folder below the one
moved, on such volumes only; no file is read. On a volume with birth
times nothing is read (`tests/nb_folder_acts.rs`).

Tests: `tests/mount_folder_remade.rs` (the simulator's seeds 20943 and
20837), on the test kit's volume that reuses numbers
(`FakeFs::reuse_freed_ids`), with and without birth times.

What a real disk answers is checked apart from the engine, in
`crates/fs/tests/real_disk_identity.rs`: through the reading the
engine's `fs::Meta` is built from (`hearth_sync_fs::identity::read`), in
a scratch folder of the build directory on each system CI runs (ext4,
APFS, NTFS), and on Linux a second time on a volume without birth times
(an ext2 image the workflow mounts and names in `HEARTH_FS_NOBIRTH_DIR`).
Those tests are marked ignored: a run that does not ask for them
reports them ignored, never passed, and the workflow asks for them in a
step of its own (`-- --ignored`), where the variable unset fails them.
The test machine cannot mount such an image (no root), and its tmpfs
keeps birth times, so there they are not run. Each test names the
rule above that leans on it: a birth time is reported only where the
volume keeps one; a rename keeps number and birth time and a copy has
its own number; a save by replacement puts another number at the name
and a save in place shows in size or time; a case-only rename in two
steps keeps the identity; a file and a folder at one name are never
confused; no two items share a number. Where the systems differ the
answer of each is asserted, and what a system answers is printed before
it is judged, with the volume's file system as the system names it. On
Windows every scene runs a second time on the system drive.

The same file holds a scene of names
(`two_spellings_of_a_name_are_what_the_engines_rules_say`): in a folder
it makes the first of two spellings of one name, then the second with
create-new semantics, for four pairs: the Angstrom sign against a
composed `Å`, NFC against NFD of `été.txt`, ASCII case, and the case of
a non-ASCII letter (`été`/`ÉTÉ`). It prints whether the second was
refused as existing or made, the names the folder holds as stored (code
points), and which file each spelling opens. Then it holds the disk to
the engine's `VolumeRules` for that system (LINUX, MACOS, WINDOWS, the
constants the probe's facts are compared with, "The volume probe"):
where `forms_distinct` is false two forms are one name, where
`case_insensitive` holds two cases are one, and the second create must
be refused or reach the first file; otherwise both files stand under
their own spellings. A disk that answers otherwise fails the test, and
the rules are changed only by a ruling. Measured on 2026-12-05: ext4
keeps all four pairs as two files, as LINUX says; APFS takes all four as
one name, as MACOS says; NTFS (D: and the system drive) keeps both forms
(the first two pairs) as two files and takes both case pairs, accented
too, as one name. WINDOWS said one name for the forms (E40, R7's
estimate); the lead's ruling corrected it to `forms_distinct = true`.
Hearth holds names in NFC and compares them exactly, so two files whose
names are one in NFC are R4's case on every volume that holds both: the
first synced, the second listed `name_clash` until the first leaves the
name.

A second scene of the same kind
(`letters_systems_compare_otherwise_are_one_name_or_two_as_ruled`, the
two share `TwoSpellings`) makes pairs of letters that systems may
compare otherwise than Unicode's simple case folding: the Kelvin sign
(`K\u{212A}` against `kk`), the long s, `Straße` against `STRASSE`, the
capital sharp s against `ss` and against `ß`, the dotless `ı` against
`I` and `i`, the dotted `İ` against `i` and `I` (the nine measured by
GitHub run 47503601807: ext4 two names for all; APFS one for the first
five, two for the four i pairs; NTFS two for all nine, on both drives),
and the ninth review's: `ẛ`/`Ṡ`, `ᾳ`/`ᾼ` and `ῳ`/`ῼ`, `j`/`J` before a combining
caron, the composed `ǰ` against `J` and the caron, the final sigma
against `σ` and `Σ`, `σ`/`Σ`, `ﬀ`/`ff`, Deseret's `𐐨`/`𐐀`, and the
combining ypogegrammeni against the capital iota (expected from APFS's
full folding and Windows 7's table; the Windows runner's volume has a
later table, so its run is the measurement). Each pair carries what
the volume does and what the engine's key says per system; the key may
take as one what the volume keeps apart (the Kelvin sign, `ǰ` beside
`J` and the caron, the final sigma: the second listed), never the other
way round, which the scene also asserts against what the volume did.

The engine's key (`names::key_of_str`), by the volume's `CaseRule` (the
lead's ruling of 2026-12-05, each system's key following its
measurement; names one in NFC are one name for sync on every volume):

- `Sensitive` (ext4): the NFC name.
- `Upcase` (NTFS, FAT): the decomposed name (NFD), each character to
  its simple upper case (UnicodeData.txt's field 12, `names::simple_upper`:
  one character to one, so `ᾳ` to `ᾼ`, not the full mapping's `ΑΙ`) where
  that and the character are each one unit of the Basic Multilingual
  Plane, except into ASCII from outside it (`ı` and `ſ` stay themselves,
  measured, and `ẛ`, which decomposes to `ſ` and its dot) and but for
  combining marks (the ypogegrammeni stays), then
  composed again (NFC). NTFS upper-cases the units of the name as the
  disk holds it and normalises nothing; taking the upper case of the
  decomposed name makes every two names the table takes as one (as held)
  one key, and names one in NFC one key as well (the ninth review's F1
  and F2). Held to Windows 7's table for every unit of the plane
  (`names::tests::the_ntfs_key_never_keeps_apart_what_windows_7s_table_takes_as_one`,
  crates/core/data/ntfs-upcase-windows-7.txt); where the key takes as
  one what the table keeps apart (the final sigma, the micro sign, the
  titlecase digraphs, `ǰ` beside `J` and the caron), the second name is
  listed.
- `Folded` (APFS): the decomposed name, each character by Unicode's full
  folding (CaseFolding.txt statuses C and F: `ß` and `ẞ` to `ss`, `ſ` to
  `s`, `İ` to `i` and its dot), composed again.

The probe tells the rule by two questions besides `a`/`A` and `é`/`É`:
`ſ` against `s` and `ß` against `ss` (`long_s_one_name`,
`sharp_s_one_name`, question set 3): both one name is `Folded`, both two
`Upcase` where case is folded, `Sensitive` where it is not; any other
answer is refused. The stored keys carry the rule they were built by
(`MetaKey::NameKeys`, `VolumeRules::key_rule`): a start under another
rule, or a store from before the rule was stored, builds every local
row's key again before the scan (`Engine::name_keys_for_these_rules`).
No schema change: the keys are a column the engine writes, and the store
cannot build them, not knowing the volume. The rebuild:

- goes folder by folder and commits every 10,000 writes
  (`KEY_REBUILD_CHUNK`), so its memory is bounded; the stored rule is
  taken away in the first chunk and stored after the last, and every
  chunk leaves each folder's keys unique, so a crash anywhere leaves a
  store the next start finishes, whatever its rules (I11, I12);
- where rows of one folder meet one new key (a raise of the Unicode
  version, rows that outlived their files), keeps one by the scanner's
  order (an operation in the journal, synced, NFC on disk, first by
  bytes) and lets the others go of their local picture and base, and
  everything below them: the scan lists the second spelling, Hearth's
  item comes down as a new one and is listed too; nothing is deleted on
  either side (the ninth review's F5: the one batch failed on the
  store's unique key at every start);
- where a row's new key is another row's old one, parks every changed
  row of the folder under a key no name can have (NUL and the node's
  number) before giving each its new key.

The rule names the Unicode version of the keys (`key_rule`), so a raise
of the compiler's Unicode tables alone rebuilds them.

What the real disks answered (the runs of 2026-12-05 on CI's three
systems and on the test machine). Each line is asserted by a scene, so
a system that comes to answer otherwise fails the run, except the
counts: how often ext4 and ext2 hand a number out again, how often
ext4 gives the old number and birth time together, and NTFS's
tunnelling are printed, not asserted (the ranges are those of the runs
seen; what is asserted of them is "never" on APFS and NTFS, and on ext4
"only within one step of the clock"):

| | ext4 | ext2, 128-byte inodes | APFS | NTFS |
| --- | --- | --- | --- | --- |
| Birth time reported | yes | no (none, never zero) | yes | yes |
| Moved by a write, a rename, children, permissions, an attribute, a later modification time | no | - | no | no |
| Moved by a modification time set before it | no | - | yes: back to that time, never forward (file and folder) | no |
| A copy by the system's call | new number, own birth time | new number | new number, the original's birth time (a clone) | new number, own birth time |
| Number of an item made again at its name, 200 lives | comes back (109 to 200 of 200) | comes back (200 of 200) | never | never |
| Old number and old birth time together | only within one step of the clock (0 to 199 of 200, by kernel) | - | never | never |
| Old birth time under another number | within one clock step | - | never | 70 of 200 files, 83 of 200 folders (tunnelling) |
| A number seen twice in 4,021 items made in turn | about 3,900 | 4,017 | 0 | 0 |
| At the name after a save by replacement | new number, new file's birth time | new number | new number, new file's birth time | new number, new file's birth time (not tunnelled) |
| Change time | moves with a rename and a hidden edit | the same | the same | not read (0) |
| Two Unicode forms of a name (U+212B / U+00C5; NFC / NFD) | two files | two files | one name | two files |
| Two cases of a name (ASCII; `é` / `É`) | two files | two files | one name | one name |

Not covered by any test (no such volume or program on the runners): a
program that sets an item's creation time itself (Windows
`SetFileTime`, macOS `setattrlist`), which can move a birth time
forward on NTFS and APFS and would read a share's folder as made
again; and FAT or exFAT, where numbers come from the directory slot and
file managers copy creation times, the one kind of volume where a
reused number with an earlier birth time is plausible, which
`same_birth` would take for the same item.

Two of these the real-disk branch found before the rule took them in;
the facts are held by its tests:

- APFS moves a birth time. A modification time set before an item's
  birth time (`touch -t`, `rsync -t`, an archive tool, on a file or a
  folder that exists) moves the birth time back to it; the number
  stays. Read as "equal is the same", a share's folder so touched
  would be another folder; the rule therefore takes a birth time equal
  to or earlier than the known one as the same item (`same_birth`,
  limit 7 above, which holds what it leaves open). A clone carries its
  original's birth time. What holds on APFS is the number: none was
  handed out a second time.
- NTFS gives an item made again at a name the old item's creation time
  in about a third of the lives (tunnelling), under another number. The
  rule compares the number first, so it reads them apart.

Limit 6, on a volume with birth times (measured on ext4; the others
above are of volumes without): an item made again under its number has
another birth time unless both were made within one step of the
volume's clock. A birth time has the grain of that clock (on ext4 the
kernel's tick, a few milliseconds), and ext4 hands the freed number out
again at once: in a loop on the test machine a file deleted and made
again at once had the number and the birth time it had in about three
lives of four, a folder the same. An item the engine has known across a
look cannot be met this way unless it was made, read, removed and made
again within that step; then the remade item reads as the known one,
and what it holds as the person's changes to it. The real-disk tests
hold ext4 to exactly this: the pair comes back only while the volume's
clock has not stepped since the first was made, and never after
(`an_item_made_again_at_once_has_its_old_pair_only_within_one_clock_step`,
`an_item_that_lived_a_clock_step_is_never_the_pair_it_was_when_made_again`).
APFS and NTFS handed no number out again in the tests' runs, and the
tests assert it.

### The written limits, in plain words

What the engine is known not to get right, each written in full where
its rule is (above, and the decisions named). None loses a file of the
person's from the device; the ones that send or remove something on
Hearth say so.

On a volume that keeps no birth times and gives a freed file number to
the next new item (NFS exports, some FUSE and network file systems; not
ext4, APFS, NTFS or HFS+), when a share's or home's synced folder is
deleted and a folder is made at its place under the same number
between two looks of the engine (when the engine read the folder gone
in between, the folder made afterwards is the person's whatever it
holds: the mount is listed `mount_root_missing`, their folder
`mount_place_taken`, nothing is sent or deleted):

1. Made again empty: it reads as the person emptying it. The mount's
   files are deleted on Hearth (behind the mass-change question when
   there are many, into Hearth's trash where the mount has one).
2. Made again holding something under a name the mount had: it reads
   as the old folder. All it holds is sent into the mount: a file
   under an old name replaces Hearth's file as an edit, the rest goes
   up as new, and the mount's files not there are deleted on Hearth.
   In a share, the person's content reaches the other people of the
   share.
3. Every known file of the folder replaced by other names, with no
   delete of the folder: it reads as made again. The mount stops,
   listed; nothing is sent or deleted. The person moves their folder
   off the place and asks to sync the share again.
4. The folder a share that left kept on the disk, made again with an
   old name in it: when the share comes back, it is set aside whole
   (E144). Nothing of it goes into the share, nothing of the share is
   deleted.
5. A share synced empty whose folder is deleted and made again with
   files: the files are sent into the share. Nothing on such a volume
   tells this from the person putting the first files into the empty
   share, and refusing it would refuse that too.

On a volume with birth times:

6. An item deleted and made again under its number within one tick of
   the volume's clock (on ext4 a few milliseconds) has the old birth
   time too, and reads as the old item: what it holds reads as the
   person's changes to it. The engine must have read the first item
   inside that same tick to be misled.
7. An item deleted and made again under its reused number after the
   computer's clock was set back past the old item's birth time reads
   as the old item, with the costs of limits 1, 2 and 5. It needs a
   clock step backwards longer than the old item's whole life.

On every volume:

8. A save into a file that keeps its size and puts the old
   modification time back, made in the few calls between a download
   landing at its name and the engine's record of it (or into the old
   file of a download being undone), in the same run: the file is
   recorded with Hearth's content. The person's save is not sent until
   the file changes again; it is never lost, since a file's content is
   compared before anything replaces or removes it.

And one consequence of the rules, not a fault (the third review's N1;
the decision of 2026-12-05 on steps finished from the journal): when a
download of Hearth's new content has landed on the device and the
person saves over that file, or makes another file at its name, before
the engine records the download (after a crash or a power cut in
between, or in the same run), the person's file goes up as an edit of
Hearth's new content. On a mount that keeps versions Hearth's content
becomes a version. On a mount without versions it is gone from Hearth,
as after any save over a synced file, and the person may never have
seen it.

### A mount's folder gone from the disk: what is remembered, and until when

The scans note a mount's folder gone in memory (`absent_roots`) and keep
its pictures; the planner holds the mount (`mount_root_missing`) on that
note, or on a base with no picture. Two things end with it:

- A mount that left keeps its folder on the disk, and its row, so that
  this very folder is set aside whole when the mount returns (R6, E144).
  The folder is known by its identity, as a synced mount's is. When a
  scan finds it gone (removed, or another item at its place), nothing
  is noted: the mount is forgotten durably (`note_root_absent`), and
  its return is a mount arriving. A folder the person made at the place
  is then theirs (E49: `mount_place_taken` with content, the mount's
  when empty), never the mount's folder (I3). On a volume without birth
  times that reuses the number, a folder made again with a file under a
  name the leftover had reads as the leftover and is set aside whole
  (limit 4 of "A folder's identity").
- The note ends when the mount comes back after leaving. A folder
  removed before the mount returned (while it was the person's own, R6,
  or before the mount left: E55) is not the returned mount's folder
  removed: the note and the pictures of a folder not on the disk go when
  the same mount arrives again at its place
  (`forget_removed_folder_of_returned_mount`, which also looks at the
  disk for a deletion no read has seen yet), and the mount is made as
  any arriving one (seed 20645).
- A listing of an item of the mount ends with the folder: an item that
  waits for its mount's removed folder is no longer on the disk, and the
  planning pass takes its listing away; the folder's one listing covers
  the mount. The pass marks what is listed of the mount for deciding
  again when it lists the folder missing (seed 20823).

### Missing, not yet confirmed

An item that a read of its folder does not find is not deleted on Hearth,
nor is anything below it, until it is confirmed gone. A watcher tells the
two folders of a move through a debounce, one news item per folder (3.3:
at most 5 s), so the folder a moved item entered can be told after the
folder it left was read. Until it is confirmed, the item keeps its local
picture and is held in the scanner's `missing` set with the time it went
missing; the planner leaves it, everything below it on disk, and
everything that would go into it from Hearth's side waiting for it
(`Planner::unconfirmed`), and no step runs of an operation whose node or
target folder is on the way below it (but the replaced file's window,
R24, and an abort, R26). Everything else is planned and synced as usual.

The condition. An item is confirmed gone when either holds:

1. Quiet: `Config::missing_confirm_s` (10 s, twice the watcher's longest
   gathering) have passed since a read first missed it, every folder
   hinted until then has been read (the scan queue is empty), and no
   other node's local picture holds its file id as rule 3 of 3.4 would
   pair them (of its kind; a file or a folder with its birth time, or,
   where either has none, a file with its size and mtime and a folder
   holding one of its known children; E67), asked of the store's (volume,
   file id) index. If one does, the quiet rule does not decide: a full
   scan is queued and decides. Nor does it ever decide under a host with
   a real watcher (`Event::OnlyAFullScanConfirms`, which such a host tells
   every engine from its start): the folder the item entered may not be
   watched, or be told late. A full scan is then queued when the quiet
   period ends, `Config::confirm_scan_gap_s` (60 s) after the last one
   made for this at the earliest, or four times what the reads of that
   one took where that is longer, an hour at most
   (`Engine::next_confirm_scan_ns`). While it walks, the
   files' transfers of the journal take turns with it, half the time each
   (`Engine::operations_turn`); every other operation waits, for a folder
   moved during the walk could be read by it nowhere (`choose_transfer`),
   and nothing new is planned before it ends. And the item is confirmed gone one more
   quiet period after that scan's end (docs/decisions.md, 2026-12-22). The
   simulator's generated scenarios run so; a named one where it says so
   (`scans-confirm`).
2. A full scan, begun after it went missing, has read every folder.

Neither holds while a folder could not be read (`Engine::unread`): the
item may stand in it. The unread folders are read once more; while one
still cannot be, the item is held and listed `denied`, naming that folder
(`hold_missing`), and everything else syncs. A folder the person left out of sync does not count,
and `lost+found` at the root is ignored (`ignore::DEFAULT_RULES`): a folder
nobody can read would otherwise hold every delete for good.

Nor is an item confirmed gone that is found, by its identity, where no
known folder is read: at a name listed by its path alone (not valid UTF-8,
or a second spelling of a name there), below a folder of such a name, or
below a folder the engine has under one of its moving names
(`where_nothing_syncs`; ruled 2026-12-22). It is held and listed `denied`,
with the place. Only it is held: other deletes go. It is looked for when a
full scan ends and again when it falls due, at most `MOST_LOOKED_THROUGH`
items at a time and with a rest between two looks.

Whatever held an item, a full scan's word that it is gone counts no more
once the hold ends (`Missing::held`): the item was where the scan could not
see. A full scan begun after that decides.

An item that waits for a name on Hearth held by a held item is listed
`name_clash` itself. While nothing changes the held items are not looked
at again (`Engine::missing_rest`): any read of a folder, a new missing
item, a folder left out or the next due time ends that.

If a read finds it anywhere before that (rule 3, or rules 1 and 2 at its
own place), it is a move (or nothing happened), it leaves `missing`, and
its dirty mark wakes what waited for it. Once confirmed, its picture and
those below it go, and the ordinary rows send the delete. The set is in
memory: a start scans everything, which finds the item missing again.
The timer shows in `Idle { wake_at }`; its quiet period runs on the
engine's timeline (below, `Clock`), so no setting of the clock lengthens
or shortens it.

For each dirty node it decides one step. The table (plan::table) names
the cell from how each side changed against the base; the planner turns
the cell into its first step and checks that step's preconditions:

- the target folder exists on that side, else wait for that folder;
- the name is free on that side, or its holder leaves (wait for it), or
  Hearth keeps the name and the local item steps aside as a conflict copy;
  a holder gone from the disk leaves Hearth's name only when its delete
  will be sent: the mount allows deletes and, for a folder, nothing below
  it on Hearth survives (E10); with no base on either side, a name pairs
  with the entry of exactly that name first and with one of the same
  name under the volume's rules only when none has it exactly, on both
  sides alike (R42); an entry of Hearth's whose name the device's own
  file holds that the disk will not let the engine read is listed
  `name_clash` with it before any pairing, and planned again when that
  file is read or goes (seed 20925: the pairing's "not ready" is for the
  node whose own hash is missing, never for another's);
- a folder Hearth deleted that stays here for what it holds, and is made
  again on Hearth where Hearth now has a file of its name, waits for that
  file to step aside on Hearth (E38). The file may have decided earlier,
  while everything in the folder was being taken away, to wait for the
  folder to go; nothing in the file's rows changes when the folder's
  answer does (an edit kept by a removal's look). So the folder, finding
  the file parked on it, wakes it to decide again before it waits for it
  (E48); it fires only while the file is parked, so it cannot repeat
  without a new change;
- the device can hold Hearth's name, Hearth accepts the local name; a
  name Hearth gives an item the device keeps at its base's place, that
  another item here holds under the volume's rules (not exactly) and
  keeps, is one the device cannot give (R42): the item keeps its name
  here, listed `name_clash` with `other_name`, and its content, contents,
  renames and deletes sync by identity, as R10's; moved by Hearth to
  another folder too, it goes there under its own name when that is free
  there, and otherwise stays, listed the same; the holder's change or
  departure plans it again (`Planner::staying_holder`); an item Hearth
  moved into a folder that is not on the disk because a name on the way
  to it cannot be held stays where the base has it, listed `other_name`
  with Hearth's place, syncing by identity, and follows when that folder
  is made here (seed 20983, `Planner::below_not_holdable`); into a
  folder kept here under its old name (R10) the move is followed;
- the mount's rights allow the write, else the read-only rows of 3.5;
  a new file of Hearth's whose name the device's own unsynced item holds
  in another spelling (one name in NFC, other bytes) in a folder the
  device may not add to is never met with a conflict copy, which could
  not go up, nor by touching the person's item (E40,
  `plan::other_spelling_in_read_only`): on a volume that holds both
  spellings (`VolumeRules::forms_distinct`, ext4) Hearth's file comes
  down under its own spelling and the device's item gives up its node as
  it lands, listed `read_only_create` by its path; elsewhere the device's
  item keeps its node, listed `read_only_create`, and Hearth's entry is
  listed `name_clash` until the name is free; a creation listed
  `read_only_create` before Hearth made an entry of exactly its name is
  planned again by that entry when it arrives, and paired then (E66 in
  two rounds, seed 21177, `Planner::stale_read_only_holder`);
- no cycle (Hearth's move wins, the local one is undone). A move the
  person made that would put a folder into itself on Hearth waits for a
  folder on the way that leaves there, and only for one whose own move
  on the device will be sent (Hearth has it where the base has it, and
  its move is not undone); with none such, Hearth's place wins for this
  one too (`Planner::remote_cycle`; the eleventh review's F1: waiting
  for a folder whose move was being undone, while that folder waited on
  the disk for this one to leave it, listed both `Stuck`). Such a wait is
  for any operation to end, not for that folder's own changes: whether
  its move will be sent rests on folders further down on Hearth. The
  answer of "will this folder's move be sent" is kept for the pass
  (`Planner::sent`): asked of every folder below on the way, it cost
  twice as much for every level of a chain (the twelfth review's F2).
  A wait for any operation (here, and in `move_local`'s circle branch)
  whose waits lead to a listed item is a wait for that item instead
  (`Planner::listed_on_the_way`; any listed item, or a node already
  waiting inside a listing; the
  way walked on whichever side each node moves, and woken by a change of
  any node on it, `Engine::watching`): the waiting node is inside its listing
  (E10), never listed `Stuck` (the twelfth review's F5); a new listing
  (not `Stuck`, not the same problem listed again, never the listed node
  itself) wakes those waiting for any operation, so a node planned
  in the pass that listed the item decides again. A move to a name
  Hearth refuses is not sent. And a folder the
  person removed keeps, for what stays in it on Hearth, a child the
  person moved away by a move the device undoes (Hearth's place wins for
  it): that child comes back into the folder, which is made again
  (`remote_child_stays`; the twelfth review's F4);
- not excluded by selective sync, end-to-end encryption or ignore rules.

A folder deleted on one side (3.5, row F) takes with it everything in it
that the other side did not edit or create (rows B and E): a file the
other side only renamed, or moved within the folder (into a folder below
it too), goes with it, its content in Hearth's trash. Only an item the
other side moved out of the folder survives (R8,
`Planner::moved_out_of_deleted`; E45).

A server copy (9.6) refused for its source (gone, no longer holding the
bytes, a folder, other storage, an encryption boundary) is followed by
the upload; any other refusal is the upload's own, so a 409 `exists` is
settled from its entry (8.5) and never sent again as a create (E43).

A move on the disk is checked against the disk's tree once more when it
is carried out: when the folder it goes into is by then inside the item
(a move carried out since the plan put it there), the plan is stale and
the node is planned again (`op_move_local`), never retried as a passing
failure of the disk, which tried it for ever.

When the step completes, the base records what both sides now agree on
(a place, a content, or both), the node is dirty again, and the next pass
finds it in a simpler cell. "Move, then download" is two passes; the
second never acts on a plan made before the first.

Circles of waits. Nodes can wait for each other in a circle, which no
operation in flight will open. On the disk's side (Hearth swapped names,
or moved folders into each other) one member steps to a parking name of
the engine's own in its folder on disk (R15), `.<node>.moving.hearthtmp`
(`names::parking_name`). An item under a parking name, or under a
two-step rename's middle name (`.op<id>.hearthtmp`), is a person's item
on its way between two places, never the engine's data, and a read never
leaves it to the ignore list (`*.hearthtmp`): the name is the item's
place for the scanner while its node's local picture holds it, or while
a move on the disk in the journal targets it (a crash between the rename
and its record: the start's read finds the item there by rule 3, and the
kept operation records it, `op_move_local`). A folder under such a name
is not read inside while it waits, at any depth (every item in it would
sit below an ignored name and be taken for deleted); it is read through
when it arrives. One whose entry Hearth deletes meanwhile has nowhere to
arrive: it takes a name of its own again, the one Hearth had it by or a
conflict copy's of it, and the ordinary rows decide from there (E133).
One that no node or operation names (a crash and a lost
database) is the person's item with nothing left to name it: each file
in it goes to `.hearthsync/recovered/`, listed `recovered`
(`recover_stray_moving`, R14 with R17), and the emptied folders under
the engine's name are removed. A crash never leaves a person's file
hidden under the engine's name. A file held under the temporary
name for a check (the window of R24) whose own folder the person moved
or removed meanwhile is placed in the nearest folder above that the
disk still has, a replaced version as a recorded conflict copy, a save
of a deleted file under its own name; only when no folder above takes
it does it go to `recovered/`, under its own name, listed with the
path it had (E96; docs/decisions.md, 2026-12-16). On Hearth's side (the
person swapped names, rotated them, or moved folders into new folders of
their old names, so a new folder waits for an old one to leave its name
there and the old one waits, through folders not yet made there, for the
new one) the circle is carried through on Hearth as one operation, R53's
(`Planner::plan_swap`, `OpKind::SwapRemote`, crates/core/src/engine/exec/
swap.rs). Its members are moves "moved on the device, unchanged on
Hearth", or folders the person made on the device that the circle runs
through; all in the primary store (a circle through external or remote
storage is listed `name_clash` and left, R53 point 1). The first member
is one that holds a name another wants (one Hearth refused last time if
there is one, otherwise the lowest node); it steps aside to R53's
transient name in its own folder (`names::swap_name`: `Photos (swap
Daniels-Laptop, 2026-11-27 14.03.22)`, checked against the folder's names
on Hearth, Hearth's rules, this device's rules, the ignore rules and the
engine's own names); the others go in the reverse of the waits, each to
the place the one before freed or into the folder the one before made;
last the first goes to its place. The whole order is checked against
Hearth's picture before it is planned (`swap_order_fits`).

A circle can also run through a folder the person removed: an item moved
out of it takes its name (or the name of one that takes it), and Hearth can
remove the folder only when the item has left it (E124). The item then
steps out first (`Planner::plan_step_out`): an ordinary `MoveRemote` to a
free name beside the removed folder, its own where that is free, recorded in
its base as any move. From there every rule holds as it stands: the folder
is removed, and the item is one the person moved from beside it to its
place. If the folder stays after all, the item steps aside as before. For
that short while Hearth and the other devices show the item beside the
folder, under a name the person had given it before.

The operation and every member (`SwapMemberRow`, schema 7) are written in
the batch that journals it, before the first request; no member is
planned on its own meanwhile (`Engine::nodes_in_flight`). Each answer is
kept in its member's row (its place, the condition of its next move);
only the last answer writes the bases of all members, so the transient
name is never a synced place. A folder the operation makes is recorded at
once (it is the person's, at its real place) and kept on the way back. A
refusal after the first move turns the operation back (`Restoring`): the
answered moves are undone in reverse order, each with the condition of
its own last answer, the first member last; then the first refusal is
handled as a single move's (planned again after a feed round; every
member listed with a lock's or a quota's code; or, for rights, every
move undone on the device, R18). A refused undo, or a member found
somewhere the operation did not put it, drops the operation and plans
the members again from the three trees; if the first member is still
under the transient name as the operation left it, the operation keeps
it alone (`Interrupted`), lists it `swap_interrupted`, and moves it to
its place on the device as soon as that place is free on Hearth. A lost
answer, or a restart, marks the member (every member, after a restart)
to be fetched by id before its next move (`verify`); 3.10's soon
failures are retried in place. R22's resync drops the operation with the
mount's others and plans every member again.

A node that cannot go yet is parked with the node it waits for (its
folder, a name's holder). One that waits, directly or through other
parked nodes, for a listed item is inside that listing and is not listed
again (`inside_listed`); only a wait that nothing listed, in flight or
missing explains is listed `Stuck`, as a fault. The batch that changes that node wakes it, in
the same transaction. Parked nodes are not read by later passes, so a
first sync of a million files does not plan the waiting ones again after
every completed download.

### Holds, and mounts this device does not sync (the rulings of 2026-12-04)

A hold keeps names and moves, never unsent content.

- A folder is held out of sync when it is on the device, not on Hearth,
  and listed for a reason the slow timer does not try again (the
  person's own folder at a mount's place, a name Hearth refuses). A
  folder refused `e2ee_required` is not: contract (p) keeps an edit
  made inside it with the move (R-E2EE-MOVE). `Planner::hold_above` gives, for a node, the topmost
  folder above it that Hearth does not have, and whether it is held.
- A file the person moved into such a folder and edited takes its
  content step first, at the entry it was synced from, wherever Hearth
  holds that entry (`content_at_the_entry`): an upload to the entry's id
  under its version condition; where Hearth changed the entry too, the
  ordinary download with a conflict copy, and the copy goes up beside
  the entry; where Hearth deleted the entry, a new upload at the last
  synced folder, the folder of that place made again on Hearth
  when Hearth deleted it too (`place_onto_hearth`,
  `last_place_of_a_held_edit`). The base stays at, or is recorded at,
  the place on Hearth, so what remains is the person's move, which
  waits with the folder under the folder's one listing. Without the
  right to update, 3.5's permission row applies as anywhere: Hearth's
  version comes back, the edit is kept as a conflict copy, listed.
- A node with unsent content below folders not on Hearth and not held
  waits for the topmost of them, so that folder's listing wakes it.
- A mount is not synced on this device when its folder was removed here
  (`root_absent`), when its root is held off by a name clash
  (`root_held_off`), or when it waits for a place the person's own item
  holds (`place_holder`). An item Hearth moves into such a mount is
  split (the `away` branch of `Planner::plan`): Hearth's entry becomes a
  node of the mount, which waits with it, and the device's picture stays
  in the mount around it on the disk, where the ordinary rows take it:
  unchanged it leaves the device, edited it goes up as new at its last
  synced path, its folder made new there under the same name. Nothing
  is written into the mount.

- A mount's place counts for every mount whose root is not at that
  place on the device (`pending_mount_places`): one that has no folder
  yet, and one Hearth moved while its folder stands at the old place.
  The person's item at the place is never sent. A folder with anything
  in it, or a file, is listed `mount_place_taken`, and the mount's
  folder waits for it, listed at its old place with Hearth's place
  (`other_name`; an item Hearth has at that old name is then the name
  clash, R10) (`check_local_target`). An empty folder,
  where the mount has its folder elsewhere, is removed by
  `RemoveLocalFolder` (which fails on a folder that is not empty, so
  what is made in it meanwhile survives) and the mount's folder moves
  there (seeds 21031 and 21045).

- A move across mounts that the rights refuse is undone on the device
  (R18) only while Hearth has the entry. Where Hearth deleted it, the
  item leaves by the rows where it stands, or, if it stays (edited, or
  a folder holding something that stays), passes to the mount around
  it with its node and goes up new there (seed 20841).

- A holder's listing stops a node that wants its name only when the
  holder is listed for a reason of its own (`Planner::cannot_sync`): a
  holder listed `name_clash` against another waits for that one's name,
  and the question passes along the chain of holders; a chain that
  comes round has no reason in it, and `Stuck` is none either. The
  chain is memory: after a start, an item listed `name_clash` whose
  plan has not run again is waited for until it has. When a node's own
  listing ends, the nodes listed against its name decide again
  (`Engine::commit`). No ring of items, of any length, is listed each
  for the next one's listing, in one run or across a stop (seed 20556;
  review of 2026-12-04, second round, finding 3).

- A folder Hearth deleted that the device keeps for what it does not
  sync (`kept_for_ignored`) keeps its base row: the last agreed place,
  history, and what tells the planner the folder is not new. It is no
  claim about that path now; a file of Hearth's may stand there with a
  base of its own (seed 21407).

- An item with a base whose entry Hearth deleted, standing below a
  folder held out of sync, goes up new in its last synced folder,
  under the rights of that folder's mount, whichever mount its node is
  counted in meanwhile (it passes to the mount around it, as outside a
  hold); a hold never keeps unsent content (finding 5 of the second
  review of 2026-12-04; third review, must fix 2).

- A conflict copy the engine makes below a held folder for a file whose
  entry is in another mount this device syncs is an item of that mount
  (`Planner::is_a_held_copy_beside_an_entry`): it goes up beside the entry
  under that mount's rights, or is listed `read_only_create` where it
  is. Held content never waits behind a hold (A8).

- A node that wants a name on the device held by a node parked on it
  (a new file waiting for a removed folder to leave Hearth's name, when
  the folder then stays) marks the holder for deciding again
  (`check_local_target`, E48's twin; seed 20556 as it ran). Without it
  the two waited for each other, listed `Stuck`.

### The guards around a pass (3.11)

- The root guard. The root marker and the volume are checked at every
  start, at every read of the root folder, before a pass journals any
  operation that removes or replaces something on either side or moves
  something on Hearth, and again before each step of such an operation.
  A missing or different marker pauses with `RootUnavailable` and
  nothing is sent: a root emptied or unmounted under a running engine is
  never read as "everything deleted" (I6). After `resume()` the start's
  recovery drops those operations and the root is scanned again.
- The question before many removals (`mass_removal`; docs/decisions.md,
  2026-12-06, which replaced R1's guard with the rule of Nextcloud's
  client). Before a pass journals anything, the files its plan would
  remove are counted for the whole root, both sides together: a file the
  device loses because Hearth no longer holds its entry, a file Hearth
  loses because the person removed it, every file below a folder deleted
  on Hearth in one request. A replace is not counted, nor a folder the
  person stopped syncing. A pass cut at the operations budget whose plan
  removes something plans the rest of the dirty nodes for the count,
  unless the person let the run go on.
  With the files the passes before it journalled since the engine last
  rested or was answered (`run_removals`), more than
  `Config::mass_change_count` (100) pauses with
  `PauseReason::MassChange` and nothing of the pass written.
  `approve_mass_change` lets exactly the removals shown go on, each once
  (`mass_agreed`: ended by the removal done, a plan that decides
  otherwise, the engine's next rest, a restart, a restore of Hearth);
  `keep_mass_change` drops their bases, so each is made again on the
  side that lost it. Before anything is planned on an answer, every
  mount's feed is read to its end. Nothing of this is in the store.
- The rest (`decided_otherwise_at_rest`; docs/decisions.md, 2026-12-06).
  A pass with nothing to plan, an empty journal and nothing missing puts
  every waiting node and every listed node to the planner again, writing
  nothing; a node whose answer differs from what the store records of it
  is planned by the next pass, and only a pass that finds none lets the
  engine rest. So a wait or a listing that outlived its reason is found
  whatever changed it. A node listed by a step's outcome (Hearth or the
  disk refused it, the scan could not read it) is left to its own timer.
- The guard against a stall (`list_stuck`): at a rest (above), with
  every waiting node just decided again, a node still waiting is listed
  `Stuck` unless it waits behind a listed item (its way, decided now,
  passes that listing; E10). A wait record alone never spares a node
  (the lead's ruling on the fourteenth review's F4).
- A write refused for a cause R46's slow retry waits out (423 `locked`,
  507 `quota`, 503 `scan_unavailable`) lists its item, and the listing
  holds it: no write of that item goes to Hearth before its period since
  the listing (`slow_retry_due`), whatever marks it dirty meanwhile,
  across a start too (R46, E23). The period is an hour
  (`problem_retry_s`), for a lock two minutes (`lock_retry_s`) or the
  lock's end where that comes first. Of the items listed for a lock twenty
  are tried in one period (`locks_a_period`), those refused longest ago
  first, since a refusal does not say where its lock stands; when one goes
  through, the next ones follow at once (`Engine::whose_turn`). So with n
  items listed each has its turn within two minutes for every twenty of
  them, and two more: 1,000 items, 102 minutes at most. The order is read
  from the listings, so a start does not change it.
  A file over 64 KiB listed for a lock is sent by an upload session
  whatever its size: Hearth refuses the session's start for the lock, so
  the tries send no content. Smaller ones go with theirs: twenty of them
  are at most 640 KiB a minute. A new or changed file over 8 MiB
  (`small_file_max`) is read whole at each try, so it waits ten minutes, not
  two (`retry_after`), and then its turn.
- A folder Hearth said to list (`list: true`, or a folder that crossed
  from another mount) is a row (`FolderListRow`) from the batch that
  applies its upsert, with the cursor past it, to the batch that applies
  its listing's last page. Planning waits for every such row, and so does
  every removal not yet begun, on either side: until the listing ends,
  Hearth's picture of that folder's contents is not whole, and a folder
  delete judged from it could take files the device never had.

## Operations

Each operation is a row written before its first effect and removed in
the transaction that changes the pictures. Its durable points (planned,
transferring, verified, swapping, swapped, finishing) are the plan's
3.10. Recovery after a crash keeps only the operations whose restart
would redo a transfer or leave a file between two places, and looks at
the world before continuing them (a download's bytes so far, flushed
only at its end, are kept when Hearth's hash will check them and read
again from the first byte when it will not): the file ids say whether a swap
happened; Hearth's session status says which chunks arrived; the place an
old file was being put aside is written down before the rename. Every
other operation is dropped and its node marked dirty: the pictures still
say what is to be done, and every remote write carries its condition, so
one that had in fact succeeded is seen as such through the feed.

A rename of the engine's own on the disk (a move that follows Hearth)
is known again by its row, not by a guess. The row is durable before the
rename and names both places. A read that comes between the rename and
its record (after a stop every folder is read first; without one, the
watcher tells of the rename) takes a folder found at the row's target
under the moved folder's number for that folder
(`moved_here_by_the_journal`), where the disk's readings cannot prove
identity; and the step itself, finding the old name empty and the item
at the target, finishes the record. Left to identity alone, an empty
folder on a volume without birth times read as deleted and made anew,
and was deleted on Hearth (E90; `tests/e90_own_move_after_a_stop.rs`).
A step aside (a conflict copy's rename) follows the same rule: the
copy's name is written into its row before the rename, and the step
after a cut finishes the record from the row (`aside_already_made`).
So do the two other places a conflict copy is made. A download that
keeps the replaced file beside the new one writes the copy's place into
its transfer row before the rename, and after a cut finishes the copy's
picture and the conflict's row from it
(`conflict_copy_record_after_a_cut`). A step aside made on Hearth (R11)
writes the copy's name into its row before the request; a start keeps
it, and its step, finding Hearth's entry under that name, records the
conflict (`op_aside_remote`). Without these a cut left the copy in
place and no conflict recorded (I9).

Every act on the disk is cut on purpose (`tests/cut_matrix.rs`): each
way the engine changes the disk, on each kind of volume, with every
call of the disk failing in turn and with the engine stopped at every
write to the store (as a kill, and as a power cut that loses unflushed
content, unflushed names and any suffix of the store's pending
batches), must end as the uncut run ends: files, folders, listings,
recorded conflicts and recovered files, and what was asked of Hearth.
A new step that changes the disk and records afterwards gets a scene
there.

Remote writes cannot be written without a condition: the request types
of the `Remote` trait have no "unconditional" form (I3 by the compiler).

An etag names a state of one entry, not the past it was seen in: after a
restore from a backup Hearth holds old etags again. So every write also
carries the epochs of the mounts its plan read (contract 8.1, feature
`epoch-writes`, changelog (l); E30): an explicit `Epochs` argument on each
write of the `Remote` trait, so the remote keeps no state of its own about
it. `Engine::write_epochs` takes them from the mount rows (the node's
mount, the one its entry came through, the folder it goes into, and for
R53's circle every member's), which change their epoch only together with
a resync that drops the mount's operations. They are sent when hello
offers the feature, and for good once sent: `MetaKey::EpochWrites` is
committed before the first such request leaves, so neither a restart nor
a hello without the feature drops the header (Hearth answers 428
otherwise). A 412 `epoch` is `Failure::Resync`: the operation is dropped
and every mount whose epoch it carried is resynced without its base and
its held ids, as after 410 `epoch` (6.8); a circle refused so goes with
the resync, not into its way back. A 428 whose `details.condition` is
`"epoch"` (the store lost the flag, as with a lost database) lists the
item and records the flag first, so its next try carries the epochs. A
write never reads a mount under another epoch than the one it carries for
it: a move into another mount of the primary store is one move by id
carrying both mounts' epochs (plan 4.3 at Hearth 79c1a8ac; to or from
external or remote storage, by the mount's kind, it is a copy there and a
delete here, since Hearth refuses the move), and a resync drops every
operation with a node in the resynced mount. A confirmed new instance forgets the flag with the
rest of Hearth's history.

An operation that follows Hearth (a folder made, a download, a move on
disk) is planned from Hearth's picture, and the feed can change that
picture before the step runs. Each such step, before it touches the
disk, checks that the picture still holds the entry, of the kind it
brings, at the place the operation takes it to
(`hearth_still_holds_it_there`; a move on disk checks the folder only,
since its name may be R10's or a parking name). Otherwise it does
nothing and the node is planned again. A folder made on disk after
Hearth's entry had gone would have no base, be taken for the person's
new folder and be made again on Hearth (the kill stage's F3).

A download checks every range's answer before its bytes are written:
the length asked, the whole size the feed announced (`X-Hearth-Size`),
and the etag the download was planned against (the answer's `ETag`
equal to the `If-Match` sent). Any of them different is not this
download's bytes: nothing is written and the read is tried again by the
ordinary backoff (`Failure::Retry`), never listed and never placed. Once
whole, the temp file is hashed and compared with Hearth's hash. Where
Hearth knows no hash (`hash: null`, contract 7, R19) there is nothing to
compare it with: the file is verified by size and etag only, as the plan
says (docs/sync.md 4.5 item 2). The hash recorded in the base is the
hash of the bytes received and written, kept as they arrive
(`OpRuntime::received`), confirmed by the read of the temp file: a read
that gives other bytes (a fault of the disk) is never the base; nothing
is placed and the download starts again, as a mismatch with Hearth's
hash does (the simulator's seed 23078; R27, I5). Those received bytes are
memory. A restart already sets such a download back to its first byte
(`start_recover`, review note 26), which the lead's ruling (a) of
2026-12-06 confirms; the step itself starts it again once more only when
Hearth's hash went in the middle of a run and the ranges written do not
match the bytes received. The observation says so
(`SyncedView::checked`, `Checked::SizeAndEtagOnly`, while Hearth's
picture has no hash). When Hearth's hash comes for that etag, the
planner compares it with the base's like any hash of Hearth
(`remote_file_change`): equal, nothing; different, Hearth's side is the
edit, so the file is downloaded again and verified, never uploaded over.
A same-size alteration of an unhashed download on the way is therefore
placed until Hearth's hash arrives: the plan's accepted limit
(docs/decisions.md, "Unhashed downloads"; `tests/r19_unhashed.rs`).

A transfer whose bytes fail their hash check (a download whose temp file
does not hash to Hearth's hash, an upload Hearth answers 422
`hash_mismatch`) is a fault on the way, not a verdict (E13). Nothing of
it becomes visible (I5); the node is planned again, and its next
transfer, a download read from the start or an upload in a new session
(R26 aborts the old one first), waits for the transfer backoff. Only
after `exec::MISMATCHES_BEFORE_LISTING` (3) failures in a row of the
same content (the same etag and hash from Hearth, the same hash from
the disk) is the item listed `HashMismatch`; the count starts again when
the content changes on either side, and the slow timer tries a listed
item again. The count is in memory: a restart costs a few more tries.

An operation leaves the journal only once everything it did on disk is
durable, the removal of its temp file included (E29): a download given
up before its swap removes its temp file and flushes the temp folder
first (`exec::remove_temp_durably`). When that fails, the operation stays
as `Aborting`, which for a download means "only its temp file to clear",
and is tried again after the backoff (`step_clear_temp`); its listing, if
it was given up for one, follows the clearing, as an upload's follows
R26's abort. Otherwise a cut of the disk alone brings the temp file back
with no operation naming it, and the next start lists it `recovered`.
At a start, a temp file no operation names that is empty holds no saved
bytes and is removed, unlisted (MQ9); one with bytes is kept and listed.

A file another program holds open (3.10's "file in use", Hearth
c609e721). The disk refuses a step of it `InUse`: the first refusal is
retried with the backoff, the second in a row lists the item `in_use`
(`exec::IN_USE_BEFORE_LISTING`, counted in memory per node, ended by any
other outcome of a step of it; counted before R24 (c)'s guard, so the
listing never gives up an operation with something under its temporary
name). The swap of a download (the exchange of a replace, the rename of
a new file onto a name held open) and a removal's rename to its
temporary name are atomic, so a refusal there moved nothing: the
operation goes back before that step in the same step (`Verified`,
`Planned`), and nothing waits under a temporary name. A new file's
download left at `Swapping` was given up by the listing with its bytes
under its temporary name, which the next start moved into `recovered/`
(the simulator's seed 23157): `recovered/` is only for the temps of
operations nobody knows after a lost database (R17, R24 (e)), and the
last resort for a file of the window whose folder is gone and that no
folder above takes (E96). A
listed download stays in the journal with its verified bytes, its next
try the swap alone at the slow timer's period, or at once when a read of
its folder (a hint) finds the item; it never sends a request again (the
slow retry is never a download, R46), and an edit meanwhile sends it
back to the planner (I2). Anything else listed in use is dropped and
planned again on the slow timer (`ProblemKind::retried_by_slow_timer`)
or a read of its folder; a file the system will not let the engine read
is read again the same way (as E22's refused reads). A synced file in
use in a folder Hearth deleted keeps the folder (R44, `holds_listed`).

From a download's swap to the check of what it replaced (R24), the step
runs whatever Hearth's picture became meanwhile: a change there sends a
download back to the planner only before its swap.

Taking a file away (3.7, R52). A removal from the disk takes the path of
a replace without the new file: `Planned` (the look: the local picture,
the base and Hearth's side as planned), `Swapping` (written before the
rename to `.hearthsync/tmp/<op id>`), `Swapped` (examined there in the
same step: anything but the synced content, or a Hearth side no longer
the one planned on, goes back to its name, or beside it as a conflict
copy when the name was taken, and the node is planned again). Both the
download and the removal are in R24's window while something
unexamined is under the temporary name; a single fault there keeps the
file under that name and tries again, never moving it elsewhere. The
synced content is then removed: Hearth is the source of truth (R55,
the owner's ruling of 2026-12-06), on every mount: outside storage
(`external`, `remote`) is synced like any folder (docs/decisions.md,
2026-12-06), and the engine never uses the computer's trash. No hash
check is asked before any removal, a folder the person stopped syncing
(3.13) included.

A pass that ends in a change of the store alone (a `Record`: a split, a
merge, an agreement) commits the decisions it made before that record
first and the record after them, so a node the record changes stays
dirty even if it was decided clean earlier in the pass.

### Transfers advanced together

One step of one operation at a time made a first sync of many small
files pay, for every file in turn, a request and several waits for the
disk (docs/performance.md, 2026-12-10). So a step now takes many files'
transfers one step on each, and makes the calls those steps come to
once for all of them (`engine/exec/group.rs`, whose opening text is the
rule; Maintainer, 2026-12-10: several transfers at once, and small files
packed into batches).

When the scheduler's choice is a file's transfer in a state that groups
(a download before its swap, a new file's landing, an upload before its
finish), the step also takes the other such transfers that are ready, in
the journal's order: small files' (below `Config::copy_check_min`) up to
`Config::group_ops`, larger files' up to `Config::parallel_transfers`.
Each member takes its ordinary step. Where that step reaches one of four
calls it parks, having committed nothing:

| Call | Asked by | Made as |
| --- | --- | --- |
| a read of content | a download's range | `Remote::read_many`: whole small files of one request share a batch read where hello lists `batch` (contract 22.3); every other range is its own request; `parallel_transfers` requests at once |
| a whole file sent | a one-request upload | `Remote::upload_many`: small files with the same epochs share a batch (22.2); every other file is its own request |
| a chunk sent | an upload session or a block upload | `Remote::send_chunks`: each its own request, `parallel_transfers` at once |
| a flush for a download | its temporary file once whole; the folders its landing changed | `Fs::sync_many`: each path once, `Config::flushes_at_once` flushes waiting together |

When every member has had its turn the calls are made, and each parked
step is run again from its beginning, finding its answer where it asked.
A transfer that steps alone goes the same way, as a group of one: there
is no second form of these calls in the engine. The traits' own forms of
the grouped calls make each file's call alone, one after another, which
is what the fake Hearth and disk of the test kit and the simulator use:
a batch means each file as its own request, so every check and every
fault they have falls on one file of a group as on one request.

What keeps the order of what has an order:

- Only transfers of file content group. Folders, moves, removals,
  conflict steps and aborts are one operation a step, as before, and
  the planner still gives a node one operation at a time: a file is
  planned into a folder only once the folder exists on that side, and a
  content change follows the move planned before it. The members of a
  group are different items, each with its own condition on Hearth (I3).
- A file that replaces another keeps R24: its swap and the check of what
  it replaced are one member's step, and a member whose step leaves its
  download in that window ends the group's step at once, before any
  grouped call. A new file replaces nothing: its look at the name writes
  `Swapping` and its landing (the rename, which refuses a name taken
  since) is a step of its own, taken at once for a file alone and after
  every other new file's look in a group, so one flush of the journal
  covers all their rows (`OpRuntime::landing`; after a restart the file
  ids say what happened, as before).
- An ask is sent, and an answer used, only for the operation whose row is
  still the one that parked (R22: an operation a resync dropped has its
  ask dropped, or its answer unread, which is then a lost answer).

The durability boundary for grouped calls: everything committed is
durable before them (rule 1), unless every call is on a download's own
temporary file whose row is durable (rule 4, for many downloads as for
one). A member's own step keeps its footprint (rule 2).

What is resumed after a stop is each file, never a group or a batch: a
batch is not a write, so nothing of it is undone or started over. The
files Hearth wrote before the stop are found as any write whose answer
was lost (8.5: the creation's echo is adopted, a replace is seen by its
hash); a download's bytes are in its own temporary file under its own
row; the rest is sent or read again. The group itself lives in memory
for one step only.

A step's small files are spread over the requests that go at once:
with four transfers at a time, 512 files travel as four batches of 128
under way together, not two of 256 one after the other
(`Engine::batches_of`).

A step puts at most `Config::placements_a_step` downloads in place (a
new file's landing, a replaced file's swap): 512 for a client. The
simulator sets 1, because the reference model reads one visible change
of the disk per engine step (docs/model-needs.md) and a step that landed
several files gave it several. So in the simulator the transfers step
together in their requests, their batches and the flushes of their
temporary files, and land one a step; a step that lands many is proven
by the core's own tests (`tests::grouped_transfers`, the power-cut
property, each under the witness) and by the end-to-end fault runs. To
have the simulator judge many landings in one step, its record would
need a snapshot at each visible change, and the model the words for it:
open, for the model's and the simulator's owners.

Memory: what a step's asks hold of file content, to send or to be
answered, is at most `Config::group_bytes` (32 MiB), or one ask.

Tests: `tests::grouped_transfers`.

## What the engine keeps in memory

What ends with an item, with a past of Hearth or with the disk under
the root ends in one place, `engine/memory.rs` (`Engine::forget`), which
names every field of the engine, so a new one must say where it belongs.

Some facts live only in memory, each rebuilt by a start (a full scan,
every listed node planned again): the scan and hash queues, the missing
items, a name clash's listed nodes by the node holding the name, the
refused moves, the folders deleted child by child, mount roots absent
on disk, the folders whose read the disk refused and the files the
system refused the engine reading (both read again on the slow timer),
the last request of each node that Hearth refused for the state it
assumed (not sent again before the entry is read, E23), when free space is measured next for what waits for space,
the items found under a moving name that nothing names (taken to
`recovered/`), how many steps of each node in a row the disk refused as
in use (listed at the second: a restart costs one more try), the
files whose last step the outside did not take (not counted as still
changing at their next save), the nodes whose write Hearth refused for
rights the device held (the mounts are read again once for each), the
old places of the folders the engine renamed itself (until a full scan has
read over them; `engine/moved.rs`; the one that may outlive its node,
since it is only asked where the folder is and never written for).
Of the others none outlives its node: the batch that removes a node from the
store is followed, once committed, by `Engine::forget_node`, which
drops it from every one of them. Otherwise a later batch would write for
a node the store no longer has, and the store refuses that (the
simulator's E20: a clash's listed node, gone with a folder deleted on
Hearth, woken by its holder's change as `MarkDirty`).

### A request refused again (E23, E149)

A request Hearth refused for the state it assumed goes again unchanged only
after the feed and the item's entry were read. Refused five times in a row,
none of its requests having gone through between, the item is listed as
refused and left alone for two minutes, whatever marks it to be planned
meanwhile; then it is tried once more by itself, and so on. Of items due at the
same moment twenty are tried and the rest two minutes later; items due at
different moments each have their own try (`refused_too_often`,
`refused_tried_again`). New
content, a new name or a new place ends the wait and the count at once. The
count is in memory: a start tries the listed ones and counts anew.

No number of refusals for an entry's state or place (412, 409) has the mount
listed again; a 404 that the feed does not explain still has (8.4, rule 8). A
refusal may be true each
time, for Hearth may change between every read and the next request, and no
look at what changed tells all such cases apart. Taken for an answer that
cannot be true, two of them made the device forget every move and removal of
the mount not yet sent. The worst a wait costs is one item that waits.

One thing read on this way does have the mount resynced without its bases (6.6
rule 9, 6.8): the entry, read by its id, has a lower number than it is held
with, in the same mount. Numbers only rise, and the read was sent after the
higher one was stored, since the engine makes this request with no other under
way. So Hearth was restored from a backup without a new epoch, and has counted
past the cursor since: nothing else tells. It is not believed at once. The
mounts and the feed are read, then the entry once more: a mount that came to
another storage has other numbers (6.2), and the mounts answer makes it a new
mount. An entry inside a refusal, or a first answer given again, never counts.

An entry inside a refusal is not taken into the picture at all. It names no
mount, and its folder may have gone to another mount than the one it is held
in; its number, held as the old mount's, could stand above every later one. The
feed and the entry read by its id, whose answer names the mount, bring the same
news. An entry read so is taken in only if its folder is held in that mount.

What the person sees then: files deleted or renamed here after the backup was
made, or not sent yet, may come back under their old names, and a file that
differs is kept twice. That is right after a restore. Neither side's past can
be trusted to say what was deleted, so nothing is.

### A finish answered again (E150, E148)

A large file's finish that had succeeded and is asked again (its answer was
lost, it was answered 202, or the device stopped) gets its first answer once
more (8.5, 10.5), as does the status of its session: the entry as it was when
it was made. `upload_answered_again` reads the entry by its id. What was sent,
at the place it was sent to, is the base; the entry as read is Hearth's
picture; the planner then decides as for any synced file.

- The picture joins the file's node only if the mount the read names is the one
  the file was sent to, and the entry's folder is held in that mount. The feed
  may have brought the entry first, as a node of its own: a mere picture is
  joined, too.
- In every other case the file stays and is planned again without a base, as a
  new one: the entry is on this disk already, or on its way, as an item of its
  own; it is not found; it, or its folder, is in another mount or not held; or
  it reads older than it was.
- Each such file is counted, apart from refused requests: after five in a row
  the item is listed as refused and tried once an hour, for every try makes one
  more copy on Hearth. This meets an inbox that a rule empties at once, when
  Hearth answers the finish with 202.

Nothing is taken off the disk for what is found here. So a file renamed
elsewhere between its finish and the repeat can keep its old name beside the
new one, on the device and on Hearth, and a file deleted or changed elsewhere
in that time comes back once, or stands beside its newer version. Removing the
old name would be right only while the new one still holds the content. The
person may delete or edit it, or it may move to a share without trash, between
any look and the removal. A person can delete one file too many; a lost one
nobody brings back.

## The store

One batch, all or nothing. The SQLite store runs a batch as one
IMMEDIATE transaction; `MemStore` keeps an undo list and replays it
backwards on failure. Both refuse the same writes (a duplicate name key
in a folder, a remote id on two nodes, a node removed while an operation
or a child holds it), which the conformance suite checks on random
batches against each other.

`apply` is durable before it returns, and with it every batch before
(SQLite: the commit under `synchronous=FULL` flushes the whole write-ahead
log). `apply_unsynced` is not: SQLite commits it under `synchronous=
NORMAL`, which in WAL mode keeps each commit whole and in order but does
not flush the log, so a power cut loses a suffix of the commits since the
last flush, never part of one; `sync` flushes the log (it commits one row
of its own under `FULL`, since a commit that writes nothing flushes
nothing). `MemStore` plays the same: the undo lists of the batches since
the last `sync` are kept, and `MemStore::lose_unsynced(keep)` is the power
cut, keeping the first `keep` of them and undoing the rest newest first.

### The durability boundary

The engine commits every batch with `apply_unsynced` (`Engine::commit`)
and makes them durable at one boundary (engine/durable.rs). The rule
(I11's purpose, the lead's ruling of 2026-11-29 on grouping): every call
to the outside is made with its own intent rows, and every row its
recovery reads, durable. In practice:

1. Before a call to the outside, the disk or Hearth, every batch
   committed so far is durable (`Engine::outside`, the one way engine code
   reaches `env.fs` and `env.remote`; free helpers that take the world are
   handed it by their caller through it), unless rule 2, 3 or 4 lets the
   call go ahead.
2. A file's transfer goes ahead of batches about other items. A step of
   a download or an upload (`Engine::run_op`) in a state that moves its
   bytes (not `Aborting`: an abort names the session's target as it was
   when the session began, which a resync may since have given another
   node, so its footprint, read from the pictures, would not name it;
   review 2026-11-29 delta, F1), whose node is a file in
   every picture, carries its footprint (`Engine::begin_step`), read
   when its first call meets batches pending, from the pictures as they
   are then (a folder's chain up is kept in memory until a batch writes
   a node in it): the node, the folder it goes into, and every
   folder above either, by the disk's, Hearth's and the base's pictures.
   Its calls are made without a flush when every batch pending wrote rows
   of single items only (`Write::about`: no meta value, mount, selection,
   listing, count or recovered file), none of those items is on the
   footprint, and no item those batches wrote any row of held, before
   the batch or after it, a place the step names: its node's name in its
   folder, and the name it goes to, on the disk and on Hearth (a file
   stepping aside from a name a download then takes is another item, but
   the download depends on its going). Every row counts, the planner's
   bookkeeping too (a dirty mark, a wait, a listing of a node; a listing
   of a path is wide): the witness below counts the same rows, so the
   rule and its outside check are one rule (review 2026-11-29 delta, F2;
   docs/decisions.md). Its own rows from an earlier step are on it, so they are
   durable before its first call; anything it commits during the step is
   on it too, so a later call of the same step flushes first. A call
   the step makes for another item than its own goes by rule 1 alone
   (`Engine::outside_for_another`): the resync that a 412 `epoch` of the
   step's write starts removes the temporary file of each other download
   of the mount, whose last range's rows may be pending (the simulator's
   seeds 23805 and 23589).
   An id counter written with a batch (`MetaKey::NextNode` and its kin,
   `WriteAbout::Counter`) counts as nothing: no call reads it, and it is
   in the batch whose rows use its ids, so a cut that loses it loses
   them.
3. The root check's two reads, the root's marker and its volume
   (`Engine::outside_to_read_root`), go ahead of batches about single
   items: a read changes nothing outside, so no recovery depends on it.
   Without it every planning pass that planned a download flushed.
   The scanner's read of a file at rest goes ahead the same way
   (`Engine::begin_read`, 2026-12-10): the two looks at the file and
   the read between them that hash it, when every batch pending is
   about single items and none wrote a row of the file's node or of a
   folder above it by the disk's picture, or gave or took the place it
   is read at. A row whose place another item took counts at its name
   until it is found again, though its key is no name's
   (`Engine::disk_places`, 2027-01-02). With its own rows pending (the scan that found it) it
   waits. Without it a first scan flushed once for every file it
   hashed, each hash's row being pending when the next file was looked
   at (docs/performance.md, 2026-12-10).
4. A download's step on its own temporary file, Hearth's read of the
   range, the write into the file, the hash read of it, its times, its
   flush and the look at it (`Engine::outside_for_temp`), go ahead with
   batches pending once that operation's row naming the file
   (`Transferring` or `Verified`) is durable. Only that row knows the
   file; whatever a cut leaves the row saying (fewer bytes done,
   `Transferring` for `Verified`), the next step resumes or reads the file
   again and checks its hash before it is visible (I4, I5), and the
   download's own row being durable keeps the file from being found as an
   orphan (`recovered`).
   Not once a row of the download written since names another state:
   the exception follows the operation's present row, in the engine and
   in the witness (F8).
   A step whose write Hearth refused for the state it assumed (the codes
   of E23, `failure::refuses_the_assumed_state`, the list the executor
   and `engine::noting` read; the test kit's watch keeps its own, from
   the contract, and a test holds the two equal: G3) or for R46's slow
   retry (a lock, a full quota, a scan Hearth could not make,
   `failure::waits_for_the_slow_retry`: G5) ends with everything
   durable: the refusal's handling must not be lost to a cut, or the
   next start sends the same request again with no news between, or
   sooner than R46's period.
   What holds the request across a start is durable too: the E23 hold on
   a node with an entry (`MetaKey::RefusedEntries`, read back as a hold
   on every write of the node until its entry is read), and the
   listing
   of an item refused for a lock, a full quota or a scan, which a start
   does not plan again (it waits for R46's slow retry, a whole period
   after its own refusal, or a change; F3, G9). A resync of the mount
   (`drop_held_of_mount`) drops the E23 holds of its nodes, in memory and
   in the store, with every other hold a refusal of Hearth's past set
   (R22; G1).
5. A call of the person or the host that commits (select, unselect,
   approve, confirm a new instance or a replaced root, keep in my files,
   remove without trash) is durable before it returns, and so is
   everything when a step answers idle or paused: the host may sleep or
   stop for long.
6. A new engine starts with everything counted as not yet durable, and
   what it holds as not known: an earlier life's last commits may still
   be in the system's buffers. Its first call flushes.

Why this keeps I11. A power cut takes away a suffix of the batches since
the last flush. Under rules 1 and 5 those batches were followed by no call
at all, as before (rule 3's reads change nothing): the next start finds a state the engine was in before
its last act. Under rule 2 they may have been followed by transfers'
calls; each such call was made with its own rows and every row on its
footprint durable, so its recovery finds what it needs (`Swapping` before
the rename, a session before its chunks, `Verified` before the swap, as
when each batch was durable at once). What the cut takes away is then the
results of other items' calls (a download done, an upload answered): those
items' own rows, durable from before their calls, say the call may have
happened, and their recovery (the swap's file ids, 8.5's repeat of an
upload, the feed) finds out, as after a cut right after the call. Their
recovery reads their own footprint, which the calls made since did not
change: a transfer changes one file, never a folder, and the file is on no
one else's footprint. What is lost is work done again, never a state no
recovery expects.

How it is checked, from outside the engine: the store's witness
(`MemStore::witness`, engine-independent, crates/core/src/memstore/
witness.rs) is told what each batch wrote as the outside names it (the
local paths of the nodes it wrote, before and after, the places their
bases hold on the disk, counted exactly (G2), their entries on Hearth and their places
there, a download's temporary file, or that it
wrote more than single items; every row counts, as in rule 2), and the test kit's disk and Hearth ask it
at every call with the paths, entries (with the folders above them) and
places the call names (`DiskCall`, `HearthCall`, `FakeFs::durability`,
`FakeRemote::durability`). The folders above an entry are those the
device's pictures give it where it has a picture of the entry, as the
engine's rule reads them: an entry Hearth moved that the device has not
heard of sits in a folder the device cannot know of (a shrunk case of the
R1 property, `props_r1::regression_r1_an_answer_then_hearth_not_reached_keeps_the_durability_boundary`,
held an upload back for a batch about the folder the file had been moved
into unheard; the same at 84e1758). With batches pending a call fails the test
when one of them was wide, when it moves or removes a folder, when it is
a change that names nothing (a marker, an acknowledgement), when one of
its paths is at or under a pending path or, for a change, above one, or
is a pending base's place, or
when it names a pending entry or place; rule 4's calls pass, and so do
reads that name nothing (rule 3's) when nothing wide is pending. Every core
test runs so. The property `random_changes_with_power_cuts_lose_nothing`
cuts the power (the disk's unflushed changes and the store's unsynced
batches, a random suffix) at random steps and checks I1 to I5 and
convergence after each; the kill tests stop the engine at every step.

No read a step makes decodes the whole journal (docs/performance.md,
2026-11-29): the next operation is counted and fetched by position from
the store's index of retry times (`count_runnable_ops`, `runnable_ops`;
`engine/choose.rs` applies the engine's own holds when any is in force),
R24's window asks for its two states only (`ops_in_states`), the
planner's budget is a count, an idle engine's next wake asks for the
earliest retry after now (`earliest_retry_after`), and whether one node is
in flight is two indexed reads (`ops_of_node`, `swaps_holding`). The
planning pass still reads the journal whole: it needs all of it. The order is the journal's, by id, in both
stores, so the scheduler's choice, and with it every simulated run, is
what it was when the whole journal was read (I13).

`Store::fail_writes_after` makes the next batch fail at its n-th write,
for crash tests and for the simulator's power cuts of the database.

## What a host must do

A host is whatever owns an engine: the command-line client, the desktop
service, the phone app, the simulator. The engine is one deterministic
state machine with no thread, timer or socket of its own. This section is
the whole agreement between it and a host. The traits are synchronous on
purpose: one call, one answer, nothing running between two calls, so a
simulated crash is "stop calling" and a simulated run replays from a seed.

### The engine and its loop

One engine per sync root, owned by one thread; every call below is made
from that thread, one at a time.

`Config::volume` (`volume::Volume`) is what the host's probe measured of
the root's volume at this start (`hearth_sync_fs::probe::probe(root)`)
and the rules built from it: whether the volume ignores case, refuses
Windows' names, how long a name may be, and whether two Unicode forms of
one name stand side by side as two names. The host probes before every
`Engine::new`; a probe that fails, or facts the engine refuses
(`Volume::from_facts` answers `Unsupported`), start no engine, and the
host shows the words. See "The volume probe" below.

    let mut engine = Engine::new(store, config)?;
    loop {
        // between two steps: hand over what happened outside
        for e in watcher_events() { engine.notify(e); }
        match engine.step(&mut env)? {
            StepOutcome::Worked => continue,
            StepOutcome::Paused(reason) => {
                show(reason);
                wait_for_the_person();   // then the matching call below
            }
            StepOutcome::Idle { wake_at } => {
                // never past the engine's next timer
                let secs = min(wait_s, seconds_until(wake_at));
                match engine.wait_remote(&mut env, secs)? {
                    WaitOutcome::Answered { .. } => continue,
                    WaitOutcome::NotAsked => sleep_until(wake_at),
                    WaitOutcome::BackingOff { until_ns } =>
                        sleep_until(min(wake_at, until_ns)),
                    WaitOutcome::Unreachable { retry_at_ns } =>
                        sleep_until(min(wake_at, retry_at_ns)),
                    WaitOutcome::Paused(reason) => { show(reason); ... }
                }
            }
        }
    }

- `step` does one unit of work and has committed what it learnt when it
  returns. `Worked`: call again. Between two steps the host may do
  anything: hand over events, read `observe()`, stop for good.
- `Idle { wake_at }`: nothing to do until an event, a change on Hearth,
  or the time `wake_at` (nanoseconds on the `Clock`, the next timer's
  delay from the clock's present reading; none when no timer runs). The host then calls `wait_remote`, the one request an idle
  engine makes (`POST /sync/wait`, after a `POST /sync/ack` when a
  mount's applied cursor has moved: 6.7), which blocks for up to the seconds
  it is given: `Config::wait_s` (the recommended value; the engine caps
  it at the server's `waitMax`), and never past `wake_at`. A wait that
  outlasted `wake_at` would hold back a retry the engine has timed (an
  operation's backoff, the rescan) by up to the whole wait; so the host
  passes the seconds until `wake_at` when they are fewer, rounded up,
  or ends the open wait when `wake_at` comes, as for local news.
- `sleep_until(t)` above means: sleep until the time `t`, or until an
  event arrives (a watcher event, a network change, a hint from the
  event stream, the person's action, shutdown), whichever is first; with
  no time given, until an event. Then step again. A host must never call
  `step` or `wait_remote` in a loop without one of the two having
  blocked or the engine having answered `Worked`: `NotAsked`,
  `BackingOff` and `Unreachable` all mean "no request can be made now",
  and the next `step` would answer `Idle` again.
- `WaitOutcome`, exactly: `Answered { news }`: Hearth answered, or the
  host ended the wait early (below); step again. `NotAsked`: nothing was
  sent because the engine is not at the point of waiting (it has not
  reached Hearth yet and its hello backs off, it follows no mount yet,
  or a replaced file's check waits for its retry, R24). `BackingOff`:
  nothing was sent because an earlier request failed and its retry time
  has not come. `Unreachable`: the request was sent and failed; the
  engine now backs off. `Paused`: as from `step`.
- The wait must be endable. When the host has local news (a watcher
  event), learns that the network changed, or wants to stop, it ends
  the open request; the `Remote` then answers as Hearth does when the
  time runs out: `WaitAnswer { changed: [], mounts_changed: false,
  mounts_tag: <the tag sent> }`. The engine treats that as "nothing
  new": no row is written and nothing is read. (It does count as "Hearth
  was reachable" for the backoff of the next failure, which is
  harmless: nothing is sent sooner because of it.)
- An error from `step` or `wait_remote` (`EngineError::Store`) means the
  state database failed; its last committed state stands. The host
  drops the engine, opens the store again and builds a new engine, as
  after a crash. If that fails again it stops and tells the person.

### Telling the engine what happened

`Engine::notify(Event)`, between two steps. Events are hints, never
facts: the engine looks for itself.

| Event | When | What the engine does |
| --- | --- | --- |
| `FolderChanged(path)` | the watcher names a folder, or an item in it (a path under the sync root, as name components) | reads that folder again (or the nearest folder it knows above it); an item no longer there is held as missing, not yet confirmed (above) |
| `WatcherOverflow` | the watcher lost events, was restarted without a resume point, or the host was not watching for a while | scans everything |
| `OnlyAFullScanConfirms` | at once after the engine is made, by every host whose hints come from a real watcher | confirms nothing missing by the quiet rule any more: a full scan decides (above) |
| `RemoteHint` | the event stream sent `files` or `mounts`, or a push arrived (their data is not read: R36) | reads `/sync/changes` of every mount |
| `NetworkChanged` | the network came back or changed | tries now what was backing off; a settled engine then sends its wait and nothing else (R25) |

- A hint for a path the engine does not know yet is never lost. The
  engine's tree can be behind the disk when a hint arrives (the folder
  it names was just made, renamed or moved). The engine then reads the
  deepest folder it does know on that path, finds the first unknown name
  there as a new item or as a known folder at a new place, and reads
  either with everything below it. So a host may tell a hint by the
  path as it is on disk when told, in any order with other hints, and
  need not hold it back until the folders above are known. What a host
  must still do: tell a hint for every folder in which something
  changed (or `WatcherOverflow` when it cannot), the two folders of a
  move within `Config::missing_confirm_s` of each other, and compute the
  path when the hint is told, not when the change was seen. A folder
  that is not told is not read before the next full scan.
- The engine's own renames of folders are the exception to "compute
  the path when told": a hint under the path a folder had before the
  engine moved it (following Hearth, or stepping it aside) is read
  where the folder is now, and at the place named as well
  (`engine/moved.rs`). The engine keeps those old places in memory
  until a full scan that began after the rename has read every folder;
  a start begins with a full scan. A rename the person or another
  program made is still the host's to follow.
- The host should drop watcher events whose path begins with
  `.hearthsync`: that is the engine's own folder, and its temp files
  would otherwise have the root read again for nothing.
- The engine's own writes cause watcher events like anyone's. They are
  harmless: the folder is read, and equals what the engine recorded.
- Without a watcher the engine still scans everything every
  `Config::rescan_interval_s` (its timer shows in `wake_at`).
- On a network change: end the open wait, `notify(NetworkChanged)`,
  step. The engine's next `Idle` leads to a new wait.

### Pauses, the person's choices, stopping

- `Paused(reason)`: nothing changes anywhere until the host calls the
  matching method: `resume()` after the cause is gone (`RootUnavailable`:
  the disk is back; `SignedOut`, also for a removed device,
  R32: connected again; `ClientRefused`; `Forbidden`, a 403 to a
  request of the whole root, such as a guest's credentials: connected
  with an account of the person's own; `ApiVersion`;
  `TempFolderUnreadable(why)`: `.hearthsync/tmp` could not be read at a
  start, and what an earlier life left in it may be the person's replaced
  file, so nothing syncs until it is read, finding 10;
  `VolumeChanged(changes)`: the folder is back on the disk it was set up
  on, "The volume probe"),
  `approve_mass_change(token)` or `keep_mass_change(token)`,
  `confirm_new_instance()`,
  `confirm_replaced_root(env)`. A paused engine answers `Paused` to
  every `step` and sends nothing.
- A full disk is no pause (I10, F4): a download that does not fit beside
  the reserve and what the downloads under way have still to write, and
  any disk call refused `NoSpace`, lists its item `NoSpace` ("waiting
  for space") and holds back that item alone. The feed, the wait,
  uploads, moves and removals go on. A waiting item is planned again
  when its entry changes or goes, at a start, and when the engine
  measures free space again (every `Config::space_check_s`, 60 s, while
  anything waits; a local call, no request) and the item fits. The host
  needs to do nothing; `Idle { wake_at }` names the next measurement.
- "Pause sync" by the person is the host's: stop calling `step` and end
  the open wait. To go on: if the watcher was stopped meanwhile,
  `notify(WatcherOverflow)`; then step.
- Selective sync and mounts: `unselect(node)`, `reselect(node)`,
  `select_mount(id, bool)`, `keep_in_my_files(mount)`; between steps.
- Shutdown: stop between two steps and drop the engine. There is nothing
  to flush: every duty the engine has taken on is a row by then (an
  operation, a mount's listing, a folder's pending listing, the
  mass-change count). Being killed inside a step is covered by recovery.
- A start is always the same: `Engine::new` on the store, then steps. The
  engine checks the root, recovers its journal, finishes the check of any
  replaced file before its first request (R24), says hello, reads the
  mounts and scans everything. The host queues nothing.
- One writer per sync root: the host makes sure no second process runs
  an engine on the same root and database (a lock file of its own).
- `observe()` is for status screens and tests; it reads the whole
  store, so not after every step of a large tree. A status screen shows
  the nodes of `Observation::inside_listings` under the listing they wait
  behind (each waits, directly or through others, for a listed node),
  not as problems of their own.

### The other three interfaces

- `Clock`: the system's real-time clock in nanoseconds since 1970, and
  the local zone's offset for a moment, and the machine's elapsed time
  since boot with the boot's id. Every timer of the engine (backoffs,
  retries, quiet periods, the periodic timers) runs on its own timeline,
  which moves with elapsed time only and starts at the wall clock
  (engine/timeline.rs, the lead's ruling on E65): a clock set back by
  years or forward by hours neither strands nor hurries a retry. The wall
  clock itself is read for dates only (the holding area's days, conflict
  copies' and transient names, a recovered file's date). The times handed
  to the host (`wake_at`, `until_ns`, `retry_at_ns`, an operation's
  `next_try`) are wall moments: the timer's delay from the clock's
  present reading.
  The boot's id is asked for at every reading of the timeline, several
  times a step: a host reads it once, at its start, and hands back the
  kept value (on Linux, `/proc/sys/kernel/random/boot_id` read once).
- `Random`: the system's random source (the root marker, backoff jitter).
- `Scheduler`: `FirstReady`.

### The volume probe

docs/sync.md 3.8: "The engine probes the sync root's volume at set-up
... and stores the answers; it re-probes at every start and stops with a
clear message if they changed". Until 2026-12-05 the host handed the
engine one of three constants instead, and real disks overturned two of
their assumptions (APFS moves a birth time back; NTFS keeps two Unicode
forms of a name as two files while folding case). The engine's rules for
names are now built from what the volume answers.

What is measured (`volume::VolumeFacts`, one `Fact` each: measured, or
not measured with the reason; never a default), in a scratch folder
`.volume-probe.hearthtmp` of the root (an engine name: sync never reads
or sends it):

| Fact | Question | ext4 | APFS | NTFS |
| --- | --- | --- | --- | --- |
| `ascii_case_one_name`, `accented_case_one_name` | `case-a` then `CASE-A` (and `é`/`É`) made with a taken name refused | two | one | one |
| `forms_one_name`, `angstrom_one_name` | composed `é` then decomposed; U+212B then U+00C5 | two | one | two |
| `listed_composed`, `listed_decomposed` | the form a listing hands back (HFS+ decomposes) | as given | as given | as given |
| `trailing_dot`, `trailing_space` | `dot.`, `space ` made and listed | kept | kept | dropped |
| `windows_characters` | `w<c>w` for each of `< > : " \ \| ? *` and U+0001 | kept | kept | refused, `:` too (through the standard library's create-new open) |
| `name_lengths` | 255 and 256 ASCII; 128 and 255 times `é` | 255 bytes | 255 units | 255 units |
| `three_byte_255` | 255 times `一` (U+4E00: 765 bytes, 255 units, no decomposition) | refused | kept | kept |
| `births` | a file and a folder renamed and written into, then a modification time set an hour after and a day before the birth time | kept, never moves | kept, pulled back to an earlier time set | kept, never moves |
| `numbers` | stable through a rename; a freed number back at once, `REUSE_TRIES` (4) tries each for a file and a folder | stable, seen | stable, not seen in 4 | stable, not seen in 4 |
| `time_grain_ns` | 1,700,000,001.987654321 s set and read back | 1 | 1 | 100 |
| `rename_noreplace`, `exchange` | `renameat2` flags (Linux), `renameatx_np` `RENAME_EXCL`/`RENAME_SWAP` (macOS), `MoveFileExW` without replacing and the Windows layer's own swap ("The swap on Windows" below) | both | both | both |

ext2 with 128-byte inodes (the volume without birth times the tests use)
answers as ext4 with births not kept and a grain of a second. The
expected answers of each file system are `volume::expected`; the
real-disk test `crates/fs/tests/real_disk_probe.rs` holds each system's
disk to them. Part of the
table is from the identity measurements of 2026-12-05 where they asked
the same question (case, forms, births, numbers) and from the systems'
documentation otherwise. Measured by the probe itself: ext4 and ext2
(GitHub run 47487190015 and the test machine) and APFS (the same run:
every row of the APFS column, the name limit of 255 UTF-16 units, kept
trailing dot, space and Windows characters, a 1 ns grain and both
renames among them), and NTFS on D: and the system drive (run
47488572474, the same answers on both; the one prediction it overturned:
`:` is refused, not made into a stream).

How the rules are built: `VolumeRules::from_facts`, the one function.
`case_insensitive` from the ASCII pair (the accented pair must agree);
`forms_distinct` from the forms pair (the Angstrom pair must agree);
`windows_names` when any of the dot, the space and the characters is
not kept as given (the device names, `CON` and its kin, are never made by
a probe: on Windows `CON` opens the console; the rule refuses them with
the rest, which can only list a name the volume could hold); the length
limit from the four lengths and the three-byte one (255 bytes; 255
UTF-16 units; or 255 UTF-16 units of the decomposed form, HFS+, where
`é` counts two and `一` one; nothing else). It refuses a volume, naming the fact, where the answers contradict
the engine's rules or assumptions: the two case pairs or the two form
pairs disagreeing, another length limit, a name fact not measured, a
birth time moved by a rename, a write or a later modification time (or
moved anywhere but to an earlier one set), a number changed by a rename,
and a no-replace rename or a swap measured as not available (the
engine's download guarantees rest on both; docs/decisions.md).

A swap or a no-replace rename not measured is refused like any fact the
rules need, and one measured as not available refuses the volume with
the words "On Windows, sync needs a folder on an NTFS drive: FAT, exFAT,
ReFS (a Dev Drive) and most network shares are not known to keep the
replaced file safe" (until
2026-12-15 a swap not measured let an NTFS volume start, because no
Windows layer had chosen its call).

### The swap on Windows

Windows has no call that swaps two names. The engine's replace of a
file by a download (`Fs::exchange` of the temporary file `a`, holding
the download N, and the person's file `b`, holding O) is built on
Windows from three calls of the system's file layer, each on an open
handle and a name relative to an open folder (crates/fs, module
`windows::swap`):

0. `a` is opened (an antivirus scanner's short hold of the fresh
   download waited out here, at most half a second), and given the
   access list a file made in `b`'s folder gets there (a download made in
   the temporary folder would otherwise carry that folder's).
1. `a` is renamed to its swap name `x` (`a` + `.swapping`), never
   replacing: x = N, a free, b = O.
   Then `b` is opened asking for deletion and sharing read and write but
   not deletion, and held to the end of step 2. A program that holds the
   file without sharing deletion (Word with a document open) makes this
   open fail at once with a sharing violation: `InUse`, step 1 undone,
   nothing moved. While it is held, no program can rename, remove or
   replace `b` (each needs deletion of its name), so the file step 3
   takes the name from is the one looked at; a program that holds it
   sharing deletion goes on reading and writing it. A read-only `b` is
   refused here (`PermissionDenied`).
2. O is given the second name `a`, a hard link (`FileLinkInformationEx`):
   x = N, a = b = O. The hold of `b` ends (a POSIX replace of a file held
   without shared deletion is refused, ours included).
3. `x` is renamed onto `b` with `FILE_RENAME_FLAG_REPLACE_IF_EXISTS |
   FILE_RENAME_FLAG_POSIX_SEMANTICS` (`FileRenameInformationEx`): one
   step of NTFS's own log takes the name over. a = O, b = N.

The end is what an atomic swap gives: each file keeps its identity
(file id), content and times; only the names changed hands. `b` names a
whole file at every instant (O until step 3, N after), which is what I4
and the person need. One moment is not closed: between the end of the
hold and step 3, one call, a program could put another file at `b`
(rename it there, or save by "old away, new in"), and that file would
lose the name to the download with no copy. Linux's `RENAME_EXCHANGE`
has no such moment (it takes whatever is at `b` and leaves it under the
temporary name). Until the review of 2026-12-15 the hold shared
deletion and the window was the whole call (finding 1). What differs from Linux's `RENAME_EXCHANGE` is
only the engine's own temporary name `a`, which is free between steps
1 and 2 (N is then at `x`); the engine never looks at it inside the
call, and the repair below makes sure it never meets that state after a
death.

A program that held O sharing deletion keeps its open file through the
swap, and what it writes lands in O, now at `a`, which the engine
examines (I2): a save made while the download came in becomes a
conflict copy, as on Linux.

Every failure inside the call is undone before it returns (step 2's:
`x` back to `a`; step 3's: the link at `a`, checked to be O by its file
id, removed, then `x` back to `a`), so `InUse`, `PermissionDenied` and
the rest mean "nothing moved", as the engine assumes. A sharing
violation on the engine's own file `a` (an antivirus scanner opens a
file just written for a few milliseconds, without sharing deletion) is
waited out for at most half a second; one on the person's file is
reported at once and left to the engine's backoff (3.10).

A process killed between two steps, or an undoing that failed, leaves
the swap name. `swap::repair`, run on the engine's temporary folder
before any other call of the file layer (and before the next call after
a failed undoing), puts each one back:

| Found | State | Repair | Then |
| --- | --- | --- | --- |
| `x`, nothing at `a` | after step 1 | `x` back to `a` | before the swap |
| `x`, a file at `a` with another name too | after step 2 | the link at `a` removed (the file keeps its other name), `x` back to `a` | before the swap |
| `x`, a file at `a` with no other name | after step 2, and the person replaced or removed `b` since | `x` (the download: the engine's own bytes) removed; `a` stays | after the swap |

"Before the swap" is what the engine's recovery of a `Swapping`
operation reads as "not swapped" (its download at the temporary name,
by its file id) and takes up again; "after the swap" is what it reads
as swapped, and the file at `a` is examined (`Engine::download_in_window`). A
power cut is a kill whose last steps may also be undone by the volume:
NTFS's log replays a prefix of the metadata operations, so the folder
is in one of the states above, which the same repair handles; this is
the documented behaviour of NTFS's log and is not tested (no runner can
cut power).

Where it does not work, the probe measures the swap as not available
and the volume is refused: FAT and exFAT have no hard links (and no file
number, where the probe already stops); a network share
may refuse the link or the POSIX
rename (Windows 10 1809 is the first with POSIX rename on NTFS); ReFS is
refused by name (docs/client.md). A
non-atomic fallback (rename `b` away, then `a` to `b`) would leave `b`
missing for a moment and missing for good after a death at the wrong
instant; no fallback is offered, as Dropbox and OneDrive also require
NTFS. Proved on the GitHub runner's NTFS by `windows::tests` in
crates/fs: each file whole with its identity; 500 swaps with a reader
that never found `b` missing or partial; `InUse` with nothing moved for
a holder without shared deletion of either file; a holder with shared
deletion keeping the old file; a scanner's short hold waited out; a
read-only target refused; a process killed after each step and repaired
to before or after; a kill after step 2 followed by the person's save
over `b`.

The constants `VolumeRules::LINUX`, `MACOS`, `WINDOWS` stay as what the
tests compare built rules with, and as what the test kit's volumes are
set up from; no host hands one to an engine. Each system's expected
facts build its constant exactly (`WINDOWS` says two forms are two
names since the lead's ruling of 2026-12-05).

What is stored, and the check at every start (`engine::startup`,
`volume_at_start`, before the root guard's marker and volume id):

- The facts' record (`VolumeFacts::record`: the question set's version
  `QUESTIONS`, then one line per fact, values as text with names as code
  points) in the meta table, `MetaKey::VolumeFacts`: one per store, so
  one per root.
- None stored (a first start, a database of an older schema, a lost
  database): this start's are stored, once the root guard has found the
  root to be this store's. A folder moved to another disk before its
  first probe cannot be seen by this check; the root's marker and volume
  id guard that case as before.
- Stored and the same: nothing. Stored by another question set: compared
  on the facts both records hold only (a question added is new
  knowledge, never a stop), and the new record stored.
- Stored and different: `PauseReason::VolumeChanged(changes)`, each
  change named with what it was and what it is
  (`volume::changed_message` words it). Nothing is synced, nothing is
  adopted. The facts are the host's measurement given to `Engine::new`;
  no call of a running engine takes new ones, so when the person moves
  the folder back the host probes again and starts a new engine
  (`resume()` compares the same facts and stops again; the eighth
  review's F2). The person's other way out is `confirm_replaced_root`:
  the root is set up again as a new disk (every base dropped, R5) and
  this start's facts are stored.

Cost: 138 calls to the disk on ext4 (144 in the GitHub run, where a
reuse try missed once; 172 on APFS and 158 on NTFS, whose reuse question
takes all its tries), all in the scratch folder, under a
millisecond on the test machine (the real-disk test prints both); once
per start, never during a run. A probe killed midway leaves its scratch
folder, which the next probe removes by its exact name before it begins;
a panic or a failure removes it on the way out
(`hearth_sync_fs::probe::Scratch`). A root the process may not write in,
or a full volume, fails the probe with the system's words.

The test kit: `FakeFs::facts` says what each kit volume answers (worked
out from its rules, its name comparison, its birth times and its number
reuse), and a test asks the probe's own questions of every kit volume
through the same interface (`testkit::probe`) and compares. The fake
refuses, in the engine's calls that make or rename an item, the names its
rules refuse; the person's helpers make any name, so a test can stand for
a disk another system wrote. `World::config(rules)` gives the engine the
facts of `FakeFs::new(rules)`, which build exactly those rules. Where the
fake is not the system it stands for: no kit volume moves a birth time
when a modification time is set (`touch_before_birth` does it where a
scene wants APFS's answer).

### `Fs`: the disk under the sync root

Every path is a `LocalPath`: name components under the sync root, as
bytes. An implementation joins them to the root itself, never interprets
`.` or `..`, and never follows a symbolic link (the engine asks about
links, never through them).

| Method | Must |
| --- | --- |
| `volume` | A stable id of the volume the root is on. `RootUnavailable` when the root is missing or is not a folder. |
| `read_marker`, `write_marker` | Read and write `.hearthsync/root`. None when the root is there and the marker is not. The write is durable before it returns (file and folder flushed) and makes `.hearthsync` if needed. |
| `list_dir` | Every entry but `.` and `..`, with metadata as `lstat` gives it, names as the disk holds them (also names that are not UTF-8). `NotFound` when the folder is gone, `NotAFolder`, `PermissionDenied`. |
| `stat` | `Ok(None)` when nothing is at the path (also when a component above it is missing or is a file); links reported as links. |
| `may_write_in` | Whether the system's access rules let this process make, rename and remove entries in a folder, read from its permissions alone and never by writing a probe: `access(2)` with `W_OK \| X_OK` on Unix (ACLs and a read-only mount included), the folder's effective rights to add a file and delete a child on Windows. `NotFound`, `NotAFolder`, `PermissionDenied` as `stat`. Asked only on the slow timer, for a download, a folder to make or a removal the disk refused (E39, E47, E81). |
| `read` | Up to `len` bytes at `offset`; fewer only at the end of the file. `InUse` when the file is locked against reading. |
| `create` | A new empty file, never replacing: `Exists` otherwise. Used for the engine's temp files only. |
| `write_at`, `truncate` | On an existing regular file. |
| `set_meta` | The modification time (as finely as the volume keeps it) and the execute bit (no-op where the system has none). |
| `sync_file` | The file's content and metadata on stable storage when it returns: `fsync`, `F_FULLFSYNC` on Apple systems, `FlushFileBuffers`. A failure is reported, never swallowed. |
| `sync_dir` | The folder's entries on stable storage (nothing to do where the system has no such call). |
| `rename_noreplace` | Atomic. `Exists` when the target name is taken, under whatever the volume holds as the same name. Works for files and folders, between any two folders under the root (the holding area included). `NotFound` when the source or the target's folder is missing. The engine never asks it to rename an item onto another spelling of its own name; it goes through a temp name for that. |
| `exchange` | Swaps two existing files atomically: at no instant is either name missing, and each file keeps its identity (`file_id`), content and metadata; only the names change hands. The engine tells the replaced file from the new one by identity afterwards. The engine calls it with its own temporary file as the first name only; on Windows that name alone is free for a moment inside the call ("The swap on Windows"). |
| `mkdir`, `remove_empty_dir` | One level. `Exists`; `NotEmpty`; `NotFound`. A new folder is committed with the folder it is in, and a removal with the folder it left: the engine flushes that folder (`sync_dir`) before it records the new folder (E33) or forgets the removed one's node, so `sync_dir` must make both durable. |
| `remove_temp` | Unlinks one file under `.hearthsync/tmp` or with a `.hearthtmp` name. An implementation refuses any other path (the test kit's fake asserts it). The engine flushes the folder (`sync_dir`) before the operation that named the file leaves the journal (E29), so `sync_dir` must make a removal durable too. |
| `free_space` | Bytes this user may still write on the root's volume. |

`Meta`: `file_id` is the volume's own identity of the item (volume and
inode, NTFS file id), the same before and after a rename; `size`,
`mtime_ns` and `ctime_ns` as the system reports them (`ctime_ns` 0 where
there is none); `exec` false where there is no such bit; `birth_ns` the
item's birth time where the system keeps one (statx `btime` on Linux,
the creation time on macOS, Windows and FAT), and none, never a guess,
where it does not (a Linux file system or kernel without `btime`).

Errors by class, which is what the engine acts on:

| `FsError` | From | The engine |
| --- | --- | --- |
| `NotFound`, `Exists`, `NotEmpty`, `NotAFolder` | the plain cases | plans the item again |
| `PermissionDenied` | access refused, a read-only volume | lists the item; a download, a folder to make (a mount's own folder included, at its mount's path) or a removal refused so is planned again when a read of the folder it acts in succeeds, or on the slow timer once a look at the disk alone (the folder listed, the place looked at, `may_write_in` true) finds it open, never with a request before that; that look ends the listing (an item listed is one that cannot sync to the other decisions, so a name it held from an item that waited on it kept the write from coming: seed 23803), a read of the folder keeps it until the write is done (E39, E47, E81, R46) |
| `NameNotHoldable` | the volume refuses the name (too long, a character it cannot hold) | lists the item |
| `InUse` | a sharing violation (another program holds the item open) | tries again with backoff once; at the second refusal in a row lists the item `in_use` and tries it again on the slow timer and on any read of its folder (3.10); a refused swap or rename moved nothing, so a download waits before its swap with its bytes and is never written into the file |
| `Io(text)` | anything else, with the system's words | tries again with backoff |
| `NoSpace` | disk or quota full | the item waits for space, listed `NoSpace`; the engine goes on |
| `RootUnavailable` | the sync root itself is missing or on another volume | pauses the root (I6) |
| `CrossVolume` | a rename or exchange between two volumes (EXDEV) | lists the item `OtherVolume` and leaves it where it is (I10) |

What the test kit's fake disk does silently and a real one must do
itself: flush for real (the fake's `sync_*` only check the path);
answer `RootUnavailable`, not `NotFound`, whenever the root is gone;
report links and special files as such; compare names as the volume
does in `rename_noreplace`, `create` and `mkdir`; keep identities across
`exchange`; refuse `remove_temp` outside the temporary places. The fake's file ids are reused only when a test asks: for
one item (`FakeFs::mkdir_reusing_id`, `write_reusing_id`), or for the
whole volume (`FakeFs::reuse_freed_ids`: what the person removes frees its
numbers and the next new item takes the lowest, as ext4), always with a
new birth time. A real volume reuses inode numbers after a delete, which
the engine allows for wherever it recognises an item: a file also
compares size and time; a folder its birth time, or, where either
reading has none, the one rule of "A folder's identity" above (3.4 rules
1 and 3, E36). The fake reports birth times unless `FakeFs::birth_times` is off. Its
folders without write permission (`FakeFs::read_only`) refuse a change of
their entries and answer `may_write_in` false; a real disk reads that
from the folder's mode and ACL.

The fake's volume with Windows' rules compares names as NTFS does, by
code points through an upper-case table with no normalisation
(`NameCompare::CodePoints`), so two Unicode forms of one name are two
files on it, as measured on NTFS (the lead's ruling of 2026-12-05); its
table is the kit's own reading of NTFS's (nothing outside ASCII
upper-cased into it, nothing beyond the Basic Multilingual Plane). Its
other case-insensitive volume (macOS' rules, `NameCompare::Folded`)
compares by the kit's own reading of APFS (decomposed, Unicode's full
folding read from CaseFolding.txt), apart from the engine's key, so a
scene shows where the two differ. A test may set `FakeFs::names` to
build the other combination.

### `Remote`: Hearth's sync API

One method per request of the contract; one request at a time; each call
blocks until it has an answer or gives up. An implementation:

- sends `X-Hearth-Sync-Api: 1` on every request but `hello`, the device's
  token and `X-Hearth-Device`;
- compares `X-Hearth-Instance` on every answer with the latest `hello`'s
  and answers `RemoteError::InstanceChanged` before giving any body;
- sends `X-Hearth-Epoch` on a write exactly when its `epochs` argument
  is not empty, as one line of the epochs joined by commas, and no such
  header otherwise; it adds, drops and remembers none itself (8.1);
- never repeats a write on its own, and need not repeat a read: the
  engine decides, from the contract's 8.5, and has its own backoff;
- gives up after a timeout of its own with `RemoteError::Lost` (the
  wait: after `wait_s` plus a margin). `Lost` means "no usable answer":
  no connection, a cut body, a timeout, and also a 2xx whose body it
  cannot read as the contract's shape or that lacks a required field
  (a mount without `owner`, say). It never invents a missing value. The
  engine treats `Lost` as a lost answer: it may have happened;
- turns every refusal into `ApiError`: the status, `ErrorCode::parse(code,
  status)`, the message, `Retry-After`, and `details` as given: `entry`,
  `failed` (as text; the engine plans again for any 412 whatever it
  names, so `replace.ifHash` and names not yet invented need no code:
  R38), `reason`, `lock`, `missing`, `mount` (503 `unavailable`: R31),
  `owner` (507 `quota`: R35), `condition` (428: `"epoch"`, 8.1). A 412
  with code `epoch` is `ErrorCode::Epoch`. An answer of a proxy without a body is
  parsed with an empty code;
- rotates the device's token itself (contract 3.4, R28): every request
  built after the new token is stored carries the new one, a retry
  included. The engine knows nothing of tokens, and `Limits` carries no
  rotation period: the implementation reads `tokenRotateDays` from its
  own parse of the hello. A token that ended shows as 401 on whatever
  request meets it, and the engine pauses (`SignedOut`);
- reads no event's data (R36); a `files` or a `mounts` event is
  `Event::RemoteHint` for the host to hand over.

| Method | Notes for an implementation |
| --- | --- |
| `hello` | The limits come from here; the engine has none of its own. |
| `mounts` | Every field of section 4, `owner` and `ownerName` included. The engine itself refuses to act on a list without the home mount (R31). |
| `changes`, `tree`, `entry` | Entries as section 5, unknown fields ignored, `list` where present. 400 `cursor_invalid` is `ErrorCode::CursorExpired`. |
| `wait` | Blocks up to `wait_s` seconds; endable by the host (above). |
| `read` | `If-Match` with the etag given, one range. `bytes` is what arrived, `total` the whole file's size (`X-Hearth-Size`), `etag` the answer's `ETag` as given (never filled in from the request). The engine checks the length, the size and the etag of every range, and the hash where Hearth knows one. |
| `create_file`, `replace_content` | The whole body in one request (the engine sends only files up to `bodyMax` this way), `X-Hearth-Hash`, the condition in its header form. |
| `make_folder`, `move_entry`, `copy` | Conditions in the body. The engine sends no `replace` on a move. |
| `delete_file`, `delete_folder` | The marker's `reason` from the answer. |
| `upload_start` ... `upload_abort` | 200 or 201 to a finish is `Done(entry)`; 202 is `Finishing(Retry-After)`. An abort answered 503 is an ordinary refusal: the engine asks again (contract 10.6). |
| `hashes_have` | Within the mount named. |
| `ack` | `POST /sync/ack` with the cursors given; 204. The engine sends it before a wait, for the mounts whose committed cursor moved since their last ack, each at most once a minute (6.7); advice only: a failure is not sent again for that cursor, and only an answer that stops any request (401, another instance) stops the engine. |

What the test kit's fake Hearth does silently and a real client must do
itself: the headers above; the instance check; conditions in the right
place, never in both; NFC names in requests (the engine sends NFC);
timeouts; and telling a lost answer from a refusal.

## The rulings of 2026-11-25 in the engine

docs/sync.md 3.17, R20 to R41, and the contract's changelog (f) and (g),
one by one: what the engine does, or why it has nothing to do. "HTTP"
is `crates/remote`. The tests are in crates/core/src/tests/
rulings_r20_r41.rs, named after the ruling.

| Ruling | What the engine does |
| --- | --- |
| R20 the hash check answers for current files only | Nothing since R52: there is no holding area to empty, and the engine sends no hash check (R45 moot). |
| R21 the engine's names, ignored names, folder deletes | Part 1: an engine name on Hearth is listed (`engine_name: ...`) and never downloaded, checked before the ignore list so no list can switch it off; on the device it is counted among the ignored. Part 2: the planner's input leaves out Hearth's side of an entry under an ignored name (it gets a node of its own that is never planned), and the scanner makes no picture for an ignored name on disk; a rename into or out of such a name is then a delete or a creation by the ordinary rows. Part 3: a folder goes from Hearth in one request only when everything the remote picture holds below it is in the base unchanged; otherwise child by child, and a folder kept on Hearth for what the device does not sync is made again on the device and listed `kept_for_ignored` while that lasts. |
| R22 ids and a restored server | Part 2: after `epoch`, `ahead`, `invalid` (and when the mounts answer shows a new epoch) the mount's remote pictures, bases, held ids and operations are dropped before the listing; the listing is paired with the disk by path and content; where Hearth's hash is unknown the file is downloaded to its temp place and compared before anything is decided. Part 3: a creation's answer with a held id, an entry of another kind than held (in any answer), and a 404 the feed does not explain are not applied, the operation is dropped, and the mount (and the mount holding the id) is resynced the same way. A 404 is one answer: a request naming entries of two mounts (a move from home into a share) is explained when either mount's feed shows any named entry changed, and judged unexplained only once every mount it named has been read to its end (`Unexplained`, the simulator's seed 22899). Part 4: no 404 removes an entry; the feed is read first and nothing is planned meanwhile. Part 5: a mount is the one held only with the same id, storage and root; otherwise the held one leaves (R6) and the listed one is new. For the home mount the sync root is then synced with the new one as after a lost database. |
| R22 and a new instance the person confirmed (E49) | What the engine knew of the old instance is forgotten, its mount rows with it, and every mount is read as new. Two facts of each mount (but home) carry over, by mount id, in `MetaKey::ForgottenMounts` (the id in hex, the root node, whether it was an ask mount the person allowed; one line each) from the forgetting to the first mounts answer applied after it, which drops the key: an allowed ask mount is selected again, with no new question; and the mount's folder, when it is still at the mount's place, is the new mount's root (`Engine::known_folder_of`), synced by content. Any other folder at a mount's place is decided by the planner (`Planner::mount_place_taken`, docs/decisions.md 2026-11-29): taken only when it holds nothing the person made; a folder of the person's own with content is listed `mount_place_taken` with the mount's root, sends nothing and is left untouched, and the mount is made once it is moved away. The scanner takes no folder as a root by itself. Tests `guards::e49_an_allowed_ask_mount_stays_allowed_across_a_confirmed_new_instance`, `guards::e49_a_shares_folder_is_its_root_again_after_a_confirmed_new_instance`, `guards::a_private_folder_where_a_share_arrives_is_listed_and_nothing_is_uploaded`, `guards::an_empty_folder_where_a_share_arrives_is_its_root`. |
| R23 numbers never cross storages | A node arriving from another mount takes the arriving state and number whatever it held (rule 4); a folder arriving so is listed. |
| R24 the replaced file's window | The swap and the check of what it replaced are one step. A check the disk refuses is retried before anything else, a request and the wait included. After a crash the check is finished before the hello. An operation in the window leaves the journal only when nothing is under its temporary name. |
| R25 what a settled device sends | A network change reads nothing; it only brings retries forward. The wait is not sent while a retry time has not come. |
| R26, (g) 10.5, 10.6 a refused finish | An upload given up after its session was started (a refused finish, a file that changed, a resync) stays in the journal as `Aborting` until Hearth has answered the abort; only then is its node planned again. A 503 to the abort is asked again; a 202 to the finish is asked again after `Retry-After`. |
| R27 I3 for a judge | Nothing to change: after a refusal the entry is read by its id and applied to the remote picture, and the node planned again from the three pictures; an upload is planned only where the base's content is what Hearth holds. |
| R28 the token switch | HTTP. The engine knows nothing of tokens. |
| R29 finding a restore, R30 one answer one instant | The server's. The engine's own net is R22 parts 3 and 4. |
| R31 a mount gone, a mount down | A mounts answer without the home mount changes nothing and is asked again after a backoff. A 503 naming a mount holds that mount's operations and reads back together, shown as `MountView::held_back`; the others go on; the mount is not read as gone. |
| R32 `device_revoked` | One handling for both 401 codes: `Paused(SignedOut(message))`. |
| R33 typing the code, R34 guests | The host's (what it shows) and the server's. A guest's 403 `forbidden` to an item's own request is listed as a refusal like any request the engine got wrong; to a request of the whole root (hello, the mounts, the feed, the wait, the ack) it stops the root, `Paused(Forbidden(message))`, as 14.1 says (`failure::classify_feed`). The host that signs in sees it first. |
| R35 `owner` | `MountInfo::owner` is kept on the mount row and compared for equality only: after a 507, uploads to mounts with that owner are listed as waiting without being sent, until the slow timer tries one or an upload for that owner succeeds. `owner_name` is only shown (`MountView::owner_name`). |
| R36 events | `Event::RemoteHint` carries nothing. |
| R37 a change of kind; the trash basis | A `trashed` marker's id is kept on the base until the entry is back, so a restore (an upsert of the same id) finds its node again. It takes no part in where the device's copy goes (R56: only the mount's kind and its `versions` or `trash`). A changed `type` is R22 part 3. |
| R38 `replace.ifHash` | HTTP passes `failed` through as text; the engine plans again for any 412. It sends no `replace`. |
| R39 times on S3 | Nothing: the engine records the answer's `mtime`. |
| R40 a create whose folder moved | Nothing: the answer's entry says where the file is, and the feed says where the folder is. |
| R41 between the backend and the rows | The server's. A 503 `unavailable` for an entry being put right is retried with backoff like any other. |

The same by the contract's changelog, entry by entry, for whoever reads
from that side:

| Contract (f) and (g) | In the engine |
| --- | --- |
| 1.4 an id is never given out twice | Relied on; when it is broken all the same, R22 part 3. |
| 3.1, 3.2, 3.6, 14.4 the typed code; 3.2, 3.5 guests | The host's sign-in; nothing in the core. |
| 3.3, 6.7 events without data; streams end with the device | `Event::RemoteHint` has no data. Ending a stream is HTTP's. |
| 3.4 the replaced token's 60 seconds | HTTP (R28). |
| 3.6, 14.1 `unauthorized` and `device_revoked` | One handling (R32). |
| 4 `owner`, `ownerName`; no mount left out; the same mount; one instant | R35; R31; R22 part 5; the last is the server's. |
| 5, 6.10 a change of kind is a removal and a new id; a marker's reason is the truth | R22 part 3 when it is broken; R37. |
| 6.2, 6.3, 6.6 rule 4, 6.10, 9.5, 9.7 numbers never cross storages | R23. A folder's delete sends the cursor of the folder's own mount. |
| 6.3, 6.7, 6.9 F10, F11; what a settled client sends | R25. The engine keeps the cursor of every `more: false` answer and gives it to the wait. |
| 6.6 rules 8 and 9, 6.8 | R22. |
| 6.8, 18.6 the restore guard | The server's. |
| 8.2, 14.5 between the backend and the rows; an id means the entry where it is | R41, R40: nothing. |
| 8.4 `replace.ifHash`; an etag learnt from a refusal | R38 (HTTP passes it through); R27 (after a refusal the entry is read, applied and the node planned again). |
| 1.6, 9.2, 9.3 `mtime` | R39: nothing. |
| 9.7, 13 what a device does not hold as synced; the engine's names | R21. |
| 10.5 a refused finish leaves the session open | R26. |
| 12 the hash check | R20: nothing. |
| 17 rows I1, I2, I3, I6, I7 | R37 and R22 (the proofs); R24; R27; R22; R25. |
| (g) 10.5 a finish whose predecessor died answers 202 for up to 30 s | Asked again after `Retry-After`; no state of the engine depends on why it was 202. |
| (g) 10.5 the target and conditions checked before the join | Nothing: a refusal is a refusal, sooner. |
| (g) 10.6 an abort may answer 503 | Asked again with backoff; the node waits for the abort's answer. |

## The rulings of 2026-11-27 in the engine

docs/sync.md 3.17, R42 to R53, one by one. The tests are in
crates/core/src/tests/r42_r51.rs (R42 to R51), r52.rs and r53.rs, named
after the plan's tests.

| Ruling | What the engine does |
| --- | --- |
| R42 a name another item here holds | The item keeps its name, listed `name_clash` with `other_name`, and syncs by identity; without a base a name pairs exactly first. An ignored item holds its name too: the scanner keeps the ignored names per folder (`Engine::ignored_names`), the planner reads them where it asks whether a name is free (`Planner::ignored_holder`), and the folder stands as the blocker, planned again when its ignored names change. Tests `r42_clash_rename`, `..._freed`, `..._lost_db`, `r42_clash_rename_onto_an_ignored_file`, `r42_a_new_file_onto_an_ignored_name_waits`. A link, a special file or a placeholder holds its name the same way (`tests/links_and_mounts.rs`). |
| R43 the kept folder's name | A folder on Hearth of the kept folder's name becomes one with it; a file of that name waits there, listed. Tests `r43_kept_folder_returns`, `r43_kept_folder_file`. |
| R44 a folder that holds what cannot sync | A folder Hearth deleted that holds an item sync cannot take (`Planner::held_by_device`: denied by the disk, a link or special file listed by its path, a name refused or clashing, an R10 or R42 item, an item without trash or on another volume, a folder kept so) stays, listed `holds_listed`, and is never made again on Hearth; what else is in it leaves; it goes with its last such item (the scanner plans a folder again when the items it lists by path change). A folder that holds only folders kept for ignored files is itself `kept_for_ignored` (3.14). An edit or a creation still makes the folder again (3.5 F). Tests `r44_holds_denied`, `r44_holds_in_use`, `r44_holds_a_symlink`, `r44_holds_an_item_kept_by_r42`, `props::regression_a_folder_holding_only_a_folder_kept_for_ignored_files`. |
| R45 the hash check and a settled device | Moot (R52): the engine sends no hash check. |
| R47 R24 (b) in a trace | Nothing new: while a replaced content is under its temporary name the engine makes no request at all, the wait included (R24 (b) as built is stricter than R47 asks). Test `rulings_r20_r41::r47_window_busy` (a download of several ranges in flight while another's check is refused once). |
| R48 restore-then-news | Nothing new: after a resync without history no base of before counts (R22, R27). Test `rulings_r20_r41::r48_restore_then_news`. |
| R49 how long "listed once" lasts | One problem row, true while its cause stands, outliving a restart; a folder made again for what Hearth keeps stays an ordinary folder once that is gone, and no delete is kept in mind. Tests `r44_holds_denied` (kept-listed-restart) and `rulings_r20_r41::r21_a_folder_is_not_deleted_on_hearth_over_what_the_device_does_not_sync` (R21's test (d), continued). |
| R50 ids in a trace | Nothing for the engine. |
| R51 a rename onto a waiting item's name | A synced node the person moved onto the exact name of an entry of Hearth's that is not in the base (one waiting for its name here, 3.8, and listed, or one Hearth made meanwhile) is 3.5's name wanted twice, whatever the listing: a file meeting a folder steps aside on Hearth by a rename of its own entry (`ConflictAsideRemote`, R11, `Planner::aside_on_hearth`); otherwise the moved node steps aside under a conflict copy's name by a rename of its own entry, on the device and then on Hearth by its id. Two entries of Hearth's are never made one. A name equal only under this volume's rules is a plain rename on Hearth. Tests `r51_seed_562_a_waiting_file_steps_aside_for_a_folder_renamed_onto_its_name`, `r51_waiting_near_miss`, `r51_waiting_folder_shared`. |
| R46 the slow retry | Only items listed `refused:locked`, `refused:quota` or `refused:scan_unavailable` (and hash mismatches, not settled) are tried by the slow timer, once per `problem_retry_s`, those for a lock once per `lock_retry_s`; a retry refused again sends nothing more; the mounts are not read for the quota. 503 `scan_unavailable` is `ErrorCode::ScanUnavailable`, listed `ProblemKind::ScanUnavailable`, no backoff loop. A 423's `lock.until` brings one more try at that time (`Engine::lock_ends`, kept in the listing's time). Tests in crates/core/src/tests/locked_sooner.rs. Tests `r46_slow_retry`, `r46_a_lock_is_tried_again_at_its_until`, `r46_scan_unavailable_is_a_slow_retry`. On the device's side, a file in use (3.10) is tried by the slow timer too, with no request: its download waits before the swap (tests in crates/core/src/tests/in_use.rs). |

## Decisions taken here

See docs/decisions.md.
