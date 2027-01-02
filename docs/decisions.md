# Decisions

A working record for developers: choices with lasting effect, and why. Newest
first. An entry says what was true on its day; a later one may replace it.

## 2027-01-02: a file sent without an answer is waited for a minute

Hearth goes on with a write when the device that asked is stopped or its line
is lost. The device took one feed round that did not show the file as proof
that nothing was made, and a file the person had removed meanwhile came back
(E153). So an upload without an answer, whose file has changed since, now
stays in the journal for 60 seconds and is settled by what shows in that time.

- Only a request that may have left the device is waited for: not one for
  which no connection was made, nor one that was answered. After a start the
  device does not know which were sent, so all that were kept count, from the
  start. A file still as it was sent is sent again at once.
- Nothing is asked of Hearth for it. The ordinary feed wakes the operation,
  and the feed is read once more at the end.
- Operations that wait are left out of the 1,000 that may be planned at once,
  or a thousand files cut off together would stop everything else. At most
  another 1,000 are left out, so the journal never holds more than 2,000.
- Where the file is gone on the device, the entry found is removed on Hearth
  only if place, content and time are the ones sent and the mount has a trash.
  This holds from the first feed round on; before, another device's file with
  another time was removed. On external storage and shares of other servers
  nothing is removed, since the time may change there. Otherwise the file
  comes down again.
- An exact match is still no proof. The same file with the same time, put
  there by another device within the minute, is removed as well. That was
  accepted: it is in Hearth's trash and can be brought back. Where the file
  was moved here, the other is moved and nothing is removed.
- The time sent is in the operation's row, in a column added without a new
  schema number: an older program reads and writes the table without it, and
  an operation it wrote removes nothing.

The other way was to remember what was sent for a day and to recognise it
when it landed. It was built and dropped: a copy the person made on the web,
or a file brought back from the trash, looks just the same, and a day is long
enough for that to happen.

## 2027-01-02: what waits for a lock is tried every two minutes

R46 gave a lock the slow timer's hour and one more try at the end Hearth
names. In use that was too late: a lock released early is told to nobody, and
for a new file in a locked folder Hearth's refusal names no lock, so no end
either (`details.lock` is filled only where the refused entry exists). So an
item listed for a lock is tried every two minutes (`lock_retry_s`), and at the
end where one is named. Quota and scanner keep the hour.

A refusal does not say where its lock stands. A thousand files below one
locked folder look like a thousand locks, so twenty are tried in two minutes,
in turn, and one that goes through lets the next twenty follow at once. The
model and the test kit's watch hold a lock to two minutes as well.

A file up to 8 MiB goes with its content in one request, and Hearth's refusal
can come after the content: an open document of 8 MiB would have sent 240 MiB
an hour. So a file over 64 KiB that is listed for a lock goes by an upload
session, whose start Hearth refuses for the lock before any content.

A file over 8 MiB is read whole at each try, for the list of its blocks is
made before Hearth is asked. Such a file, new or changed, is tried every ten
minutes instead. Asking first with an empty session was the other way: it
needs the session ended again before the blocks can start, one more state to
recover from, for a file that is rarely locked.

## 2027-01-01: something that never syncs in a synced item's place deletes nothing on Hearth

The plan (3.9) says links, special files and mount points are skipped and
listed, and not what becomes of a synced item whose place one takes. A
person who moves a big folder to another disk and leaves a link did not
ask for it to go from Hearth and every other device. So the item is held
and listed until something ordinary is at the name again, or nothing at
all, which is a delete. What Hearth deletes meanwhile is not held behind
a link. Under a mounted disk the old files are still there, as a placeholder
is still the item: it waits, and is deleted here once it can be seen.

## 2026-12-30: a share given again comes from Hearth, and the old folder is set aside (E144)

The owner: "easiest, server as source of truth". It replaces R6's "if the
same mount returns, the folder is synced with it as in R5".

- When a mount arrives, new or back, at a place where a folder stands that
  a mount left there, that folder is moved in one rename into
  `.hearthsync/recovered/` and listed there once. Nothing in it is sent,
  compared, merged or deleted. The mount is then made from Hearth.
- Why whole: sorting what was unsent from what was only old needs a record
  of what Hearth did while the device had no access, and a wrong guess
  brings deleted files back for everyone. The person can take a file out of
  the old folder; nobody can take 81 names out of everyone's share.
- While the folder cannot be moved (open in a program, no right to), the
  mount waits, the folder is listed with the reason, and it is tried again
  each minute, later where looking through it takes long. Nothing is sent
  meanwhile. A share that Hearth says to ask about arrives like any other:
  its old folder is set aside before the person has answered.
- A mount that is on the device and that Hearth moves onto a left folder has
  not arrived. It waits for the place, as before.
- A folder left at another place than the one Hearth now gives the share is
  in nobody's way and stays as it is.
- Before the folder goes, the engine looks through it on the disk, for what
  must keep it in its place (another share, a file being worked on). After
  the rename it is looked through once more, and what the person carried in
  is let go of, as is everything known in the folder: with a base kept, each
  would read as deleted by the person and be deleted on Hearth (the review's
  findings 1 and 2).
- 2026-12-31: what is known in the folder is not let go of before the
  rename. A stop between the two left the person's edited file in the folder
  without its base, and it was moved out. What no read has seen in it yet is
  let go of together with the record made before the rename: only that look
  knows it is there, and the person may delete the kept folder before the
  next look. If the folder cannot be moved after all, Hearth's entry comes
  down again at its place and the device holds the content twice. Until the
  look after the rename has succeeded, over any stop, the listing of the
  kept folder says that it is still to be looked through, and nothing
  missing is taken for deleted. Without that a file carried in just before
  the rename was deleted on Hearth when the look was refused or the program
  stopped.
- 2026-12-31: a new file or folder of the person's whose creation Hearth has
  not confirmed yet, carried in just before the rename, comes down again
  when Hearth has made it. It was taken for the device's own, with no file,
  and deleted on Hearth.
- 2026-12-31: the rename is flushed before anything else is done. While the
  disk fails that flush sync waits, listed, asks Hearth nothing, and tries
  again each minute. A folder that is gone, is no folder any more or may not
  be read is not waited for, and a root that is gone is the usual pause.
  Without that a power cut could put the old folder back as one nobody knew,
  in the way of its own share for good.
- 2026-12-31: a share still given that is carried in at that moment keeps
  what is known of it. A place the person frees is taken as soon as a read
  has seen it, not at the next try.
- Open: a file carried in between the last look and the rename, where the
  look after it fails or the program stops, and the person then removes the
  kept folder, or only that file from it, before the next look. It reads as
  deleted by them.
- The person's own synced file, moved into the left folder, was never taken
  off Hearth (the ruling of 2026-12-16); it goes aside with the folder and
  comes down again at its place.
- A device that was off for the whole time saw nothing leave. It has its
  base and goes on as any device that was offline.

## 2026-12-22: what holds a delete back, and what ends it (branch sync-engine-followups)

After the second reading of the watcher's branch. Ruled the same day.

- A folder that can never be read stopped every delete of the device for
  good. Two ways out: `lost+found` at the root is ignored by default (an
  addition to the list of docs/sync.md 3.14), and a folder the person
  leaves out of sync (`folders exclude`) holds nothing back. The price of
  the second: an item moved into such a folder leaves sync, so its entry
  is deleted on Hearth, as with any folder left out.
- An item moved under a name that nothing syncs (not valid UTF-8, or a
  second spelling of a name there), or into a folder of such a name, was
  deleted on Hearth and not sent up again. It is held and listed until the
  name is changed or the item is really gone. Never deleted. A name the
  ignore rules match stays what it was: moved to one, an item leaves sync
  (R21). Where a volume keeps no birth times, another item under the same
  number holds it too; the opposite mistake would lose a file on Hearth.
- These hold deletes the device would send. A change of Hearth's to a held
  item is not refused (R55): it is carried out as soon as the device knows
  where the item is, and the listing says so meanwhile.
- A folder skipped because the engine has it under a moving name is looked
  through for the missing items instead. Counted as not read, as first
  ruled, it could wait for a deleted item to give up a name while that
  item's delete waited for the folder, both for good. A confirming scan is
  not begun while such a folder is about to go on, by a move that can run
  now: one held for a missing folder waits for that very scan.
- When a hold ends, the scan that missed the item proves nothing: it was
  where no scan sees. A new full scan decides (the third reading, G1).
- While the confirming scan walks, files' transfers go on and nothing else:
  an operation that moves a folder could carry it past the scan unread (the
  third reading, G2). Safety before speed.
- Between two scans made to confirm deletes lies the longer of 60 s and
  four times the last scan (its reads alone, an hour at most: counted by
  the clock, a computer that slept during a scan had its deletes wait for
  days), and files' transfers go on during it.
- A held item's listing follows what is in the way now, and an item that
  waits for a held item's name is listed itself.

## 2026-12-22: Hearth's changes still arrive in a folder at a share's place (E112, a hold ruled and withdrawn the same day)

A folder of the person's at a share's place is listed `mount_place_taken`.
Seed 218215: the person moves a synced folder into it, and Hearth's delete
of a file and rename of the folder are carried out there. For some hours
the ruling was that they wait while the folder is listed. It was built on
sync-engine-followups, never merged, and taken out again whole.

Why withdrawn: it contradicts the owner's decision of 2026-12-06, "Hearth
is source of truth" (R55, below). A change made on Hearth, a delete
included, is taken by the device, and synced content that goes with it,
unedited, is no loss. So the sentence of 2026-12-04 stands too: "The
unedited rest of the folder leaves by the ordinary rows."

What was wrong is what the person was told. The listing now says that new
items in the folder are not sent, and that changes made on Hearth to what
was already synced still arrive. The model asked for more than the
decision allows (M44) and is corrected. What the decision protects is held
by tests: an edited file stays whenever the delete is heard, and where
both sides edited, one conflict copy keeps the device's version
(`tests/e112_*`).

## 2026-12-22: known limit, a left share's folder goes into the person's home after a lost database (E107, seed 215019)

A device whose state database was lost knows its folders again only by
comparing them with Hearth. If a share leaves before the new engine has
paired its folder (the person had put a file of their own into it, not yet
sent), nothing tells the engine that the folder was the share's. It takes
the folder for the person's own.

What the person sees: the share is gone, and a folder of its name with the
file they had put in it is in their own home, on Hearth and on their other
devices. Nothing is lost, and nobody sees the file who could not before.

That is not what R6 asks (nothing in a departed share's folder goes up
anywhere), so it is a limit, not a rule. To be built, on the to-do list:
where a new database cannot tell where a folder at a former or present
mount's place came from, the folder is held and listed instead of sent.
The model keeps reporting the seed until then.

## 2026-12-22: what makes an item gone, before its delete goes to Hearth (branch watch-folder-renamed-above)

A wrong delete reaches every device and takes the entry's id, versions
and share links; a late one costs a wait. So under a real watcher, whose
hints can be late or missing without its knowing:

- Only a full scan confirms, one begun after the item went missing and in
  which every folder could be read. A folder that cannot be read holds
  every delete on the device, each listed with that folder.
- The scan's end is not enough: the item is held one more quiet period
  (10 s). An item moved a second time while the scan walked, out of a
  folder not yet read into one already read, is in no folder the scan
  saw; the hint of that move comes within the period (5 s at the latest
  from a watcher that is not walking) and its read finds the item.
- Where the index shows the item's file id at another node after the scan,
  one more scan is made, once. Never more: a hard link shows there for
  good, and the person's delete of the other name must go.
- Cost: a delete reaches Hearth 20 s and a scan after it was made, or up
  to a minute more when deletes follow each other
  (`Config::confirm_scan_gap_s`).

Not covered, known and accepted: an item moved twice, the second time
during the deciding scan, from a folder it had not read into one it had,
where nobody tells of the second folder within those 10 s, because it has
no watch or because the watcher is walking the tree. That item is deleted
on Hearth, with its id, versions and share links, and goes up as a new one
at the next scan; its bytes stay on the device and in Hearth's trash. Only
two scans that agree would show it, at twice the walks for every group of
deletes; and an item moved during both would still be missed.

Rejected: "a hint came since the scan began, so scan again": a walk of the
tree each time, without end on a device where something is always written.


## 2026-12-16: a departed mount's folder holds a move into it (the lead's ruling on R6; branch engine-departed-folder-holds)

R6 shuts a departed mount's folder out of sync, and the engine read a
synced item the person moved into it as leaving sync: its entry was
deleted on Hearth, and so on every other device (the ruling on the
fourteenth review's F5). The lead withdrew that for this case
(2026-12-16; the text stands after R6 in Hearth's docs/sync.md): a
person's move of a synced item never becomes a delete on Hearth
because the place it landed in is not synced.

- The folder holds the move, as a folder listed `e2ee_required` or
  `mount_place_taken` does. The item keeps its node, its entry and its
  base; nothing of it is sent, Hearth's entry is not brought down
  again, and it waits inside the folder's one listing
  (`no_longer_shared`). In the planner this is a wait on the departed
  folder (`Planner::departed_folder_above`), where F5 split the node.
- How it ends. Moved out to a synced place: the same item, a move on
  Hearth. "Keep in my files": the move is sent into the folder. (The same
  mount returning did that too, until E144 of 2026-12-30: now the file is
  set aside with the folder and Hearth's entry comes down again.) Deleted inside the departed folder: Hearth's
  entry is not deleted; the scanner drops the item's base with its
  picture (`deleted_in_a_departed_folder`) and the entry comes down
  again at its old place (the safe side, as R13).
- A folder of the departed mount can stand outside the departed
  folder, with no listing above it: Hearth moved a home folder into
  the share and the share left before the device followed; or a
  share's folder stands below one Hearth moved out of the share to a
  name the volume cannot hold. An item moved into such a folder is
  held the same way under a listing of its own of the same kind
  (`HELD_IN_A_DEPARTED_FOLDER`), since a wait that no listing covers
  would be listed as a fault. Such a folder does not stay as it is:
  it is the person's in the mount it stands in and goes up there
  (E27), and then the item's move is sent as a move. The listing is
  there for the time between.
- One case keeps F5's split: the item's entry is already gone from
  Hearth. Nothing can be deleted there, and the item is a file of the
  folder's.
- The model may still expect the delete; seeds that differ only by
  that are the model's to follow (docs/sim-findings.md).

## 2026-12-16: a write from what stands in a mount's folder is sent only while that folder is the mount's own (E102, branch engine-folder-not-the-mounts)

A folder of the person's own standing where a share's folder was is
theirs, and nothing of it goes into the share (E70; the rulings on E49
and E62). The read of the folder above enforces that. A step that ran
before any such read did not: an upload or a move already in the
journal looked at the file, found the pictured file at its path, and
was sent. The person had removed the share's folder, made their own
and put the file in it; with no word from the watcher (or a failed
call of the disk before the retry), the file went into the share
(I3: a private file shown to everyone the share is shared with).

- Before a planned upload, a new file's or folder's creation, or a
  move is sent, the step looks at the mount's folder above the item's
  place on the device (`Engine::mounts_folder_above_not_its_own`): by
  its number and birth time, or, without birth times, by what it holds
  (`folder_known_here`, the scanner's own rule). If it is not the
  mount's folder, the operation is dropped, the folder above is read,
  and the read stops the mount as it always did.
- A move into another mount is also sent only while the item stands at
  the place the move was planned to: a read since may have found it
  elsewhere (the person carried it on, out of the share's folder), and the
  plan is then made again. Without this a journalled move went out after
  the read, with no failed call needed.
- That was first asked of every move, and is asked only of these since
  2026-12-31. The step out of a removed folder (E124) goes to a place the
  item does not stand at, by its nature, and was planned again without
  end. And two files of home that swapped names while Hearth renamed one
  of them ended listed `name_clash` (seed 20787). Inside one mount a move
  to a place already left shows the entry to nobody new, but for a home
  folder the person shares with others: there it is seen until the next
  move.
- An upload in pieces is asked the same before each piece and before its
  finish. Its session is aborted, as for a file that changed.
- An answer already in hand is taken in whatever stands at the place
  (2026-12-31, on porting this to main): the uploads of one step are sent
  together and each file's step runs again with its answer, so the folder
  can be replaced in between. The look then dropped the operation with
  Hearth's answer unread, and when the share's folder came back, the
  device's own write was somebody else's: a conflict copy of the person's
  next edit. A write whose answer was lost is settled from the feed before
  this look drops it, for the same reason (E117).
- The same holds once a scan has seen the folder gone or replaced (E146,
  2026-12-31): the older check for a removed mount (E98), which comes
  first then, settles such a write before it drops it, and gives up an
  upload partly sent. A look the system refuses settles it too, before the
  item is listed.
- A circle of names between home and a share is one operation (R53), and
  every item of it is looked at before each of its requests (E146). Not
  begun, it is planned again; begun, it goes back, also when the share's
  folder was removed: the requests back only undo its own, and without
  them an item stayed under the transient name.
  Turned back, every item of it is planned again, and a look the system
  refuses lists every item. The item of an interrupted circle that waits
  under the transient name is looked at before it is moved to its place.
  Left open: when the share's folder is replaced while an interrupted item
  waits, the item comes down under its transient name, unlisted. Nothing
  is lost.
- A step aside on Hearth is asked the same (E146). A new folder carried
  into another mount before it was made is not made in the one it left;
  one with a base is, for an unsent edit in it (ruling B.2).
- Where the folder above cannot be read, nothing tells of the person's
  folder, and the write was planned again without end (I7). From the
  second time in a row on it waits, longer each time, to the longest
  retry delay (E146).
- Removals are sent as before: they say something is gone, which no
  folder standing there now makes untrue.
- Home has no such folder, so nothing is asked for an item in home.
  For an item in a share the cost is one look at the share's folder
  per write; on a volume without birth times also one listing of that
  one folder.
- The limit that stays: a volume without birth times cannot tell a
  folder made again under the same number, holding a name the share
  had, from the share's own (docs/core-design.md). The two scenes of
  the cut matrix are not run there for that reason.
- The two differences in what was listed in those scenes (a file
  listed `stuck` where the folder's `mount_place_taken` was meant, and
  that listing missing at the end) were E99's fault, met by another
  way in: a failed read listed the person's folder as not readable in
  place of its first listing, and nothing listed it again. E99's fix
  (engine-folder-gone, which this branch holds) ends both; the scenes
  hold it in the matrix.

## 2026-12-16: an item of another mount that goes with a removed share's folder is brought back, not deleted (E100, branch engine-held-after-removal)

When a read finds another folder standing where a share's folder was
(E70: the person removed the share's folder and made their own), it
lets go of every picture below the share's folder. The share's own
items are protected by the mount's base: the mount reads as missing on
the disk, nothing of it as deleted. An item of another mount that the
person had moved in, its move not yet on Hearth, had no such
protection: without a picture it read as deleted by the person, and its
delete went to Hearth.

- Such an item loses its base together with its picture. Hearth's
  entry is then, for this device, an entry it does not have: it comes
  down again at its place. Whether the person deleted the item with
  the folder or carried it elsewhere is not known to the read that
  drops the pictures; bringing a file back is the safe side of that
  doubt, the one the plan takes after a lost database (R13).
- If the item stands elsewhere on the disk (in the person's own folder
  at the share's place, say), the read of that place finds it as the
  person's, held or synced by that place's rules. The device may then
  hold the content twice.
- Known limit, accepted by the lead (2026-12-16): the device may hold
  the content twice, in home again and where the person put it. The
  held-folder ruling A, point 1, has such a file wait in the held
  folder with Hearth's entry not downloaded again; that outcome needs
  the item followed by its number to where it stands, which means the
  dropped picture, or the number, kept in the store across reads and
  across a start. Later work (Hearth's docs/todo.md has the line). A
  duplicate is far better than a delete: nothing is deleted on Hearth
  and nothing is lost. The order of events that meets it (a move into
  a share, the file taken out, the folder removed, another made and
  the file put in, all between two reads) is rare.
- Two more effects of the same doubt (the review of E100, finding 2),
  both safe, both different from what the engine did before, and both
  accepted by the lead as known limits (2026-12-16; nothing is lost):
  - A file the person carried out of the share's folder to another
    folder of home before the read goes up at its new place as a new
    file, and Hearth's entry at the old place is kept: Hearth and the
    device then hold it twice. Before, it was a delete and a creation,
    which is the person's move. The read cannot tell this carry from
    the file put into the held folder, so both get the safe side.
  - A file the person deleted together with the share's folder comes
    back in home. Deleting it again reaches Hearth: dropping the base
    never stops a delete the person makes after the read that dropped
    it.
- The base is dropped at the three places that let go of a mount's
  pictures because its folder is gone, through one function
  (`drop_bases_of_other_mounts_items`): the read that finds the folder
  gone or replaced, a mount come back whose folder was removed
  meanwhile (`forget_removed_folder_of_returned_mount`), and a mount
  that left whose folder is found gone (`note_root_absent`: the person
  had carried the file elsewhere and then removed the left share's
  folder, before one read). What happens to a file still standing in
  a left share's folder is another matter, R6's, and is not changed
  on this branch (the lead ruled on it on 2026-12-16; branch
  engine-departed-folder-holds).
- Rejected: leaving the item unplanned with a listing of its own. The
  listing would have no end the person could bring about: the item is
  not on the device to be deleted or moved.
## 2026-12-16: a file held in the window whose folder has gone goes to the nearest folder above, and only then to `recovered/` (E96's review, findings 1 and 2; changes the entry below)

The entry below sent the file straight to `recovered/`. What the person
lost by that, which the entry did not say:

- For a download whose replaced file held a save, the person's version
  became no conflict copy: none was made, none recorded, and it never
  reached Hearth or another device. I9 promises one conflict copy for
  a losing version, syncing as an ordinary file.
- For a removal's put-back, the person's save of a file Hearth deleted
  stayed on this one device, where I2 has it go back to its name and
  3.5's row B has it go up again.
- The kept file was named after the engine's temporary name (`1-op4`
  for `f.txt`), and its listing did not say which file it was.

Both were safe (the bytes kept and listed, never unlinked), and both
narrowed I9 and I2 more than the case needs. Now:

- The engine looks, by `stat` alone (no read: the window still holds
  the reads), at each folder above the item's own, from the nearest
  up to the sync root, and takes the first the disk has as a folder.
  The version a download replaced is placed there under a conflict
  copy's name, with its picture and the conflict's row, as the step
  would have placed it beside the file; it syncs as an ordinary file
  (I9). The save of a file a removal took is placed there under its
  own name, or a conflict copy's name where its own is taken, and goes
  up as the person's new file (`window_file_to_the_nearest_folder`).
- Why it is sound. Only the file the engine itself holds under its
  temporary name is moved; the rename refuses an existing name; the
  name is checked against the tree and the disk first; the rename is
  flushed before the operation ends. A stop between the rename and its
  record leaves an ordinary file the next read finds as the person's
  new file: it still goes up, and only the conflict's row is not
  written (the file's name still says what it is). Stopped at every
  write, as a kill and as a power cut, the save is whole every time
  (`e96_the_window_with_its_folder_gone_stopped_at_every_write_keeps_the_save`).
- What the person sees: the file is one or more folders above where it
  was, because the folder it was in is gone or moved and nothing may
  be read to find it. If they moved the folder, the file does not
  follow it. That is the limit, and it is stated here plainly: the
  file is in their tree and on Hearth, not beside its old neighbours.
- `recovered/` remains the last resort, when no folder above answers
  or takes the file (a folder that refuses a new entry). The kept file
  then has its own name after the number that keeps two apart
  (`1-f.txt`), and its listing starts with the path it had. There the
  version is on this device only, as before: stated, not hidden.
- Where the tree has no path for the item, the listing can only name
  the temporary path; rare, since the window holds the reads that
  would move the node.

## 2026-12-15: a file held in the window whose folder has gone goes to `recovered/` (E96, branch engine-folder-gone)

Between a download's swap or a removal's take and the check of the file
taken aside, nothing else runs (R24), and the window must end (the
ruling of 2026-12-06 on seed 23768: after three tries the file goes
back at a free name). "Back" needs the folder it came from. If the
person moves or removes that folder while the file is under the
temporary name, no read can say where it went, because the window
holds the reads too: the put-back was refused for good, the file stayed
under the engine's name, and the device synced nothing more.

- When the third try's put-back fails and the folder the tree has for
  the item is not on the disk, the file is moved to
  `.hearthsync/recovered/`, recorded and listed `recovered`
  (`hold_recovered`, the same path a lost database's leftovers take),
  the operation ends, and the folders are read. Never unlinked, never
  left unlisted (I2).
- Rejected: letting reads run during the window. The window's rule is
  that nothing comes between the look and the check; a read would be
  harmless here but the rule is kept whole, and this case is rare.
- Rejected: making the folder again to put the file back in it. The
  person removed or moved it; a folder appearing again at the old path
  would go up to Hearth as theirs.
- A disk that does not answer about the folder is not "gone": the
  window waits, as before.

## 2026-12-15: a folder put in place of a file Hearth edited keeps the name (the lead's ruling; seeds 90343 and 91805; branch engine-folder-keeps-name)

The case: a file is synced; it is edited on Hearth; on the device,
before that edit is seen, the person deletes the file and makes a
folder of the same name. The engine renamed the person's folder to a
conflict copy's name and let Hearth's file keep the name. The model
expected the reverse.

The ruling: the written plan is followed. A retype is a delete of the
base node and a creation at the same name (Hearth docs/sync.md 3.5).
The delete meets Hearth's edit, and the edit wins (row E): Hearth's file
stays. The creation then meets it at one name, and for a file and a
folder the folder keeps the name, the file becoming a conflict copy on
its own side and syncing under that name (3.5, creations, "file and
folder"). R11 says how when the file is Hearth's: a rename on Hearth by
the device that meets the clash, conditional on the file's etag, so
Hearth's edit is kept whole under the conflict copy's name. The model
was right.

In the engine (`Planner::folder_put_in_place_of_hearths_file`, asked in
`check_local_target` for the file and in `check_remote_target` for the
folder): the file that comes back to a name the person's new folder
holds steps aside on Hearth (`aside_on_hearth`, the operation R11
already had for a file new on Hearth), and the folder waits for that
rename, then is made on Hearth under its name.

What stands beside it:

- The ruling on seed 21452 (2026-12-04, below): where the mount's rights
  refuse the rename of Hearth's file, the file keeps its name and the
  folder steps aside on the device. The new rule is asked only where
  the mount allows the rename.
- A file the person replaced with a folder that Hearth did not edit is
  deleted on Hearth by the ordinary row, and the folder is made: no
  clash, as before.
- Nothing is removed on either side by this rule: one rename on Hearth
  with its condition, one download.

Tests: crates/core/src/tests/e95_folder_in_place_of_an_edited_file.rs
(both seeds' scenes; ext4's, APFS's and NTFS's rules; the folder empty
and not). Both shrunk seeds are archived `fixed`.

## 2026-12-15: one answer to what a read holds at a name (branch engine-looks)

A look before a write asks the disk about one name (`stat`); a read
lists the folder and judges the names it holds. On a volume that takes
several spellings for one name the two differ, and each look settled
that for itself: E89 was one that judged the name asked for, and its
first fix took a hard link's other name. The plan's third piece
(docs/plans/engine-reliable.md).

- One function says what a read of a folder would hold at a name's
  key: `Engine::at_name` (crates/core/src/engine/exec/at_name.rs). It
  answers for the entry whose key is the asked name's, under the name
  the disk holds, never for another name of the same file; among
  several spellings of one key it takes the one the reader takes
  (`rank_among_spellings`, which the reader itself now sorts by); and it
  says whether a read gives that entry a picture (a file or a folder the
  ignore rules do not leave out).
- The looks before a request to Hearth that rest on an item standing at
  a name ask it: the look before a delete (`back_at_its_name`, as E89
  left it, now through the function), before a folder is made on Hearth
  and before a move is sent (`pictured_still_at_its_name`; both asked
  the disk for the pictured spelling and took whatever answered by its
  number, so an item renamed by case alone to an ignored name was told
  to Hearth under the name it had left, and deleted there afterwards).
  The check that a case-only rename was made (the spelling held at the
  target) asks it too; `spelled_as_on_disk` is gone.
- After the second reader's findings
  (docs/reviews/2026-12-16-engine-looks.md): the steps that take a
  person's file from its name, replace it, move it, step it aside or
  send its content ask too (`renamed_out_of_its_picture`: a download's
  replace, a removal, a move and a step aside on the disk, an upload).
  The first form left them out on the ground that a rename moves a
  file's change time, which the looks by number, size and times
  compare. That does not hold where it matters: the Windows disk layer
  reports no change time, a coarse clock can give a rename the time
  the picture has, and an upload has no look by readings at all. So
  the folder is asked, always, wherever the volume may answer for
  another spelling; no reading of the item stands in for it.
- Where the folder is listed is decided by what the volume does with
  names, not by case alone (`VolumeRules::answers_for_another_spelling`):
  it takes case for one name, or the Unicode forms of a name. APFS
  formatted case-sensitive keeps case and still compares names
  normalised; taken as "case-sensitive, so the asked spelling is the
  held one", a `stat` of one form answered for the other unseen.
- Not moved, and why. Looks at the engine's own names (temporary files,
  moving names) ask about names no person and no folding rule changes;
  and nothing below a folder parked under a moving name is judged by
  the ignore rules (the reader does not read there either). Looks for a
  free name (before a download
  lands, a conflict copy's name) want the disk's own answer, which is
  what a rename there would meet. The scanner's own looks (a move's old
  place, the hold of E90) compare identity at a place the journal or the
  tree names, not a name's rules.
- Cost (docs/performance.md): where names are bytes (ext4 and its
  like), one `stat`, as before, and no listing. Where the volume may
  answer for another spelling (APFS, NTFS), one listing of the folder
  besides, when the `stat` found something: for a folder made on
  Hearth, a move sent, and, since the review, every upload, replace,
  removal, move and step aside of a file. Many files in one large
  folder pay it once each, which is not acceptable for a first sync on
  those systems as it stands: the held-name call below is to be in
  the Mac and Windows disk layers before either ships (Hearth's
  docs/todo.md has the line). That call gives the held name of one
  entry (both systems have one); it replaces the listing inside
  `at_name` and nothing else, and is measured on real disks when it is
  written. Not replaced by a shortcut through the change time, which
  FAT and exFAT do not keep and the Windows layer does not report.
- Known limit, unchanged: where two forms of a name can stand side by
  side (ext4, NTFS) and the asked form is absent while the other is
  there, the `stat` finds nothing and the look says the name is free.
  That other form (two names on such a volume, one key for sync) is
  found by the folder's read, not by a look.
## 2026-12-15: nothing journalled is sent into a share whose folder the person removed (E98, branch engine-removed-mount)

The ruling of 2026-12-02 (below): a mount whose folder the person
removes from the device stops syncing there, listed
`mount_root_missing`, and nothing of it is removed on Hearth. The
planner has kept that since. A write already in the journal when the
folder went was not covered: it was planned on a true picture (the
person had deleted or replaced one file in the share) and sent later.
Seed 144215 is that order, and the share kept neither trash nor
versions.

- A planned write to Hearth (an upload, a folder's making, a move, a
  delete, a step aside there, a circle's moves) whose item belongs to a
  mount with its folder removed is dropped at its step, before any
  request, and the node is planned again, which plans nothing while the
  folder is gone. An upload whose session was started is not touched
  here: it leaves by its abort, as ever (R26).
- An item of another mount that the person moved into the share before
  removing its folder (the review's finding 1; it looped on main as
  well): its place on the disk is in a mount that is not synced any
  more, so the planner plans nothing for it; it waits with the mount,
  inside the mount's one listing (`Planner::moved_into_a_removed_mount`).
  Its move, if already in the journal, is turned back by the move's own
  look (nothing stands at the place) and is not planned again. Hearth
  keeps the item where it was. A guard at the step for the target's
  mount was tried and taken out: with the planner's rule no run needs
  it.
- One function says when a mount's folder is removed
  (`view::mount_folder_removed`); the planner and the step both ask it.
- Why the whole of it and not only removals: the ruling says the mount
  is not synced on this device any more; a file sent into it, or moved
  out of it, after that would be a change the person did not see go.
- The person's earlier delete of one file is not carried out. That is
  the safe side of a doubt the device cannot settle: removing the
  folder is how a person stops a share on a computer, and what they
  did in it a moment before is then theirs to do again elsewhere.

## 2026-12-15: every act on the disk is cut on purpose; a step aside names its copy in the journal first (branch engine-cuts)

The plan's second piece (docs/plans/engine-reliable.md). E90 was found
when a random seed happened to stop a device between a rename and its
record. Every such point is now visited on purpose
(`tests::cut_matrix`): for each way the engine changes the disk, on
each kind of volume, the scene runs uncut, then once for every call of
the disk with that call failing (the same engine going on, and a new
one started), and once for every write to the store with the engine
stopped there. Each run must end as the uncut run: the same files and
folders on both sides, nothing more listed, the same conflicts and
recovered files recorded, and no request that removes, moves or makes
anything on Hearth beyond the uncut run's.

- The rule the matrix holds the engine to: an act of the engine's own
  is known again by its row in the journal, never by what a read makes
  of the disk afterwards. A new step that changes the disk and records
  afterwards gets a scene there.
- What it found beyond E90: a step aside (a conflict copy's rename) cut
  after its rename. Its row named no target, so the read after the cut
  took the copy for an item the person had renamed, and the step tried
  again renamed it a second time: the copy ended under a second name
  (`... 2`) and no conflict was recorded. Nothing was lost. The copy's
  name is now written into the operation's row before the rename
  (`op_aside_local`; the row's target), the step finishes the record
  from it (`aside_already_made`), a start and a resync keep such an
  operation (`start_recover`, `begun_on_disk`), and the read's journal
  rule knows it (`moved_here_by_the_journal`).
- After the second reader's findings (docs/reviews/2026-12-15-engine-cuts.md):
  - The matrix compares more: the folders of both sides, the conflicts
    the store records (where the item is, where the copy is, its
    content) and the recovered files. With the conflicts compared it
    found two more faults of the same kind, both now fixed by the same
    rule. A download's conflict copy (the replaced file kept beside
    the new one) whose rename was made and whose record a cut lost was
    left for the scanner to find as a new file: the copy went up, and
    no conflict was recorded (I9). The row already named the copy's
    place before the rename; the step now finishes the record from it
    (`conflict_copy_record_after_a_cut`). And a step aside made on
    Hearth (R11, a rename of Hearth's file by this device): a stop
    between Hearth's answer and its record left the file under its
    conflict copy's name everywhere with no conflict recorded. The
    copy's name now goes into the row before the request, a start keeps
    such an operation, and its step, finding Hearth's entry under that
    name, finishes the record (`op_aside_remote`, `start_recover`).
  - The power cut is honest for content and for the store's log too:
    the fake disk gives every file the engine wrote and did not flush
    the content of its last flush, and each stop is tried once for
    every number of the store's pending batches that may survive. What
    it still does not model is in the module's text (some of the
    pending changes of names undone and others not; a part of a file's
    unflushed bytes kept; a torn batch).
  - Each part of the step aside's fix is held by a run that fails
    without it; the answers list the seven changes tried and what
    caught each. A sixteenth scene was added for the two parts nothing
    held (an empty folder that steps aside, in a share that will not
    delete the file it replaced).
- Rejected: a new operation state for "renaming". The target columns
  were unused by this kind; a state would need a schema version and
  says no more.
- The cost: one more batch per conflict copy made on the device (the
  row with its name, durable before the rename as every row is before a
  call outside). Conflict copies are rare; no figure of
  docs/performance.md moves.
- The matrix's volumes are the fake disk's: with and without birth
  times (numbers reused), and the two that fold case. What a real disk
  answers is the real-disk tests' part (crates/fs), not this one's.

## 2026-12-15: the journal is the witness of the engine's own renames (E90, branch engine-reliable)

A rename the engine makes on the disk and the batch that records it are
two things, and a stop or a failed call can fall between them. The
operation's row is durable before the rename is asked and names both
places. Until now the next read of the disk was left to work out what
had happened from the item's identity alone (its number, its birth time,
a known child inside): where the disk cannot prove identity (a volume
without birth times, a folder with no known child) the read took the
engine's own rename for the person's delete of the old name and a new
folder at the target, and the folder Hearth had just moved was deleted
on Hearth (the simulator's seed 93806; no file is lost so, since a
folder's delete checks what is below it, R21, but no person asked for
the delete).

- A read that finds, at the target of a move on the disk in the journal,
  a folder under the moved folder's number takes it for that folder
  (`Engine::moved_here_by_the_journal`), when the look given to every
  finished rename of the engine's passes (`folder_known_here`). Only
  where the two readings do not both hold a birth time: with both, the
  birth time decides alone, as before. A file needs no such rule: the
  engine's rename leaves its size and times, which a read knows it by.
- The move's step, finding nothing at the old name and the item itself
  at the target, finishes the record (`op_move_local`), whether or not a
  read came first.
- An item read missing from its old name that stands at the target of
  such a row is not confirmed gone by the quiet period
  (`moved_to_by_the_journal`): the folder it entered is read, and the
  read finds it. The watcher tells one folder at a time, and news
  of the folder left, alone, had the clock turn the engine's own rename
  into a delete on Hearth, for a file as for a folder (the review's
  finding 5).
- That hold is bounded in the work it asks, not in time (the second
  reading's finding 6; `held_at_its_moves_target`). The folder entered
  is queued for a read once for each time the item is noted missing.
  While that folder cannot be read (its listing refused, so it is
  listed as not readable and read again on the slow timer; or under one
  of the engine's moving names, read when it leaves it) the item stays
  held and nothing is queued, so the engine rests and syncs everything
  else. It stays held through a full scan too: a scan that could not
  list that folder says nothing of what stands in it. After a read of
  the folder that was made and left the item missing, the hold ends and
  the quiet period and the full scan decide as before.
  The fallback chosen is the safe side: while the look finds the item
  at the target and the folder cannot be listed, no delete goes to
  Hearth for it, however long; what it costs is that the move's record
  waits for the folder to be readable, with the folder's own listing
  saying why. Rejected: ending the hold when the folder is not
  readable ("hold only while not listed"): the clock would then send
  the delete of the engine's own rename, E90's fault, because of a
  refused listing.
- A file at the target is the moved file by its number and by its size
  and time, as a read knows a file at a new place (finding 3). A mount's
  folder noted gone from its old name is still the mount's at the
  target the row names (`folder_the_engine_moved`, finding 4).
- Rejected: a new journal state written before every rename ("renaming").
  The row that is there is already durable before the rename and names
  both places; a second commit per move would add a flush and say
  nothing more.
- Rejected: finishing such moves at the start, before any read. The same
  cut happens without a start (a call after the rename fails, the
  watcher tells of the engine's own rename, the folders are read before
  the step is tried again), so the read itself must know.
- What it costs: nothing on the common path. The journal is asked (by
  node, an indexed read) only for a folder found under a known number at
  a new place whose identity the disk could not prove.

The wider plan this is the first piece of: docs/plans/engine-reliable.md.

## 2026-12-15: The swap on Windows, and the Windows file layer (branch windows)

The engine replaces a file by a download with `Fs::exchange`, an atomic
swap of two names; Windows has none. Decided (the coordinator agreed,
2026-12-15): a hard link and a POSIX replace, in three calls of the
system's own file layer, with a repair at the next start for a process
that died between them (docs/core-design.md, "The swap on Windows").

- Why not `ReplaceFileW`: it moves the replaced file to its backup name
  and then the replacement onto the name, so the name is missing in
  between, and some of its documented failures
  (`ERROR_UNABLE_TO_MOVE_REPLACEMENT_2`) leave it missing. It also copies
  the replaced file's attributes and streams onto the replacement, which
  is not what Hearth sent. Rejected.
- Why not two renames (the old file away, the new one in): the person's
  name would be missing for a moment, and missing for good after a death
  at that moment. Rejected, also as a fallback for FAT and exFAT.
- Why the POSIX replace: it takes a taken name over in one step of
  NTFS's log, and it works while another program holds the replaced file
  open sharing deletion (that program keeps its file, which the engine
  then examines under the temporary name, as on Linux). A program that
  holds it without sharing deletion (Word) is met before anything moves:
  the swap first opens the person's file asking for deletion, which fails
  at once with a sharing violation (`InUse`), and holds it to the end.
- Why the hard link: the replaced file must stay whole under the
  temporary name (I2, R24), and the link puts it there before the replace
  without a copy and without a moment where it is under no name.
- FAT, exFAT and shares that refuse the link or the POSIX rename are
  refused at set-up by the probe, with words for the person ("sync needs
  a folder on an NTFS drive"), as Dropbox and OneDrive require NTFS. A
  swap or a no-replace rename not measured is now refused like any fact
  the rules need (`VolumeRules::from_facts`); `Moved::NotAsked` and
  `WINDOWS_EXCHANGE_NOT_ASKED` are gone.
- The Windows layer reaches every item by one name relative to an open
  folder (`NtCreateFile` with a root handle), never by a whole path: no
  link or mount on the way is followed (a reparse point, or another
  volume, ends the walk as "not a folder", as `RESOLVE_NO_SYMLINKS |
  RESOLVE_NO_XDEV` does on Linux), and no path is rewritten or limited by
  Win32 (device names, trailing dots and spaces, 260 units). The real
  limit measured on the runner's NTFS: 32,670 units below the root made,
  the next folder refused as a name the volume cannot hold (the system
  keeps an open file's full name within 32,767 units).
- Names the engine makes are reachable by every Win32 program (one name
  at a time; a whole path deeper than 260 units is made all the same, as
  refusing it would leave Hearth's deep trees unsynced on Windows; what
  Explorer then meets is in client.md): `create`,
  `mkdir` and a rename's target refuse `CON`, `name.`, `a:b` and their
  kin (`NameNotHoldable`, listed), even though the NT layer could make
  them. Names are WTF-8 bytes to the engine, so a name that is not valid
  Unicode (a lone surrogate another program made) round-trips.
- The change time is not read (`ctime_ns` 0, as before): the swap's link
  and rename move it, and nothing of the engine's needs it.
- A sharing violation on the engine's own temporary file is waited out
  for half a second (antivirus scanners open a file just written for a
  few milliseconds); one on the person's file is reported at once and
  left to the engine's backoff.
- Reparse points that are not links (cloud-file placeholders, dedup and
  WOF-compressed files) are not synced: their bytes are another program's
  to hand out. (Since 2027-01-01 they are `Placeholder`, and a synced item
  that becomes one where it stands is held, not deleted on Hearth.) Hidden and system files sync as any file (the attribute is
  not carried); `.hearthsync` is made hidden.
- The watcher is one `ReadDirectoryChangesW` on the root for the whole
  tree: no per-folder watches, so no limit and nothing unwatched; a lost
  batch is told as `Overflow` at once.
- After the second reading (docs/reviews/2026-12-15-windows.md and its
  answers): the person's file is held without shared deletion through
  the link, so no file can take its name during the swap but in one call
  before step 3; downloads take their folder's inheritable access list;
  short names are never names of the engine's.

## 2026-12-10: Transfers advanced together: batches, parallel requests, grouped flushes (branch fast-first-sync)

Maintainer approved the standard fix for a slow first sync of many small
files: several transfers at once, and small files packed into batches,
"as Dropbox does". Before: 200,000 files of up to 2 KiB, one device up
and the other down, one operation a step: about 30 files a second in
the transfers, a request and several waits for the disk a file
(docs/performance.md, 2026-12-10).

- The engine stays what it was: one thread, one deterministic state
  machine, synchronous traits (docs/core-design.md, "What a host must
  do"). Nothing runs beside a step. What is new is that a step takes
  many files' transfers one step on each and makes the calls they come
  to once for all of them (`engine/exec/group.rs`; docs/core-design.md,
  "Transfers advanced together"). Rejected: threads in the core, or
  asynchronous traits, with operations under way between steps. The
  simulator's "a crash is the engine dropped between two calls" and the
  replay of a run from its seed both rest on the step; they are worth
  more than what an event loop would add.
- One path. A member's step is the step it takes alone, and a transfer
  alone is a group of one. The single calls of `Remote` and `Fs` stay,
  and the traits' own forms of the grouped calls are those single calls
  one after another, which is what a batch means file by file (contract
  22); so the test kit and the simulator need no second Hearth, and
  every fault they have falls on one file of a group.
- The time of a small file was mostly its waits for the disk (the
  journal's flush before its request, the server's flush of the file,
  the flushes of the temp file and of two folders for a download), so
  the flushes group too (`Fs::sync_many`), and a new file's landing is
  taken after every other new file's look so that one flush of the
  journal covers all their `Swapping` rows. A file that replaces another
  keeps R24 whole: its swap and check are one step, and nothing else
  runs while one waits.
- What resumes is a file, never a batch: each file of a batch is its own
  write with its own condition (I3), durable alone, and its answer lost
  is its own lost answer (8.5). Rejected with the server: a batch as one
  transaction (Hearth's docs/decisions.md, 2026-12-10).
- Settings, one each: `parallel_transfers` (4; the client's `transfers`
  command) for requests at once; `group_ops` (512) for how many small
  files step together; `placements_a_step` (512) for how many downloads
  a step puts in place; `group_bytes` (32 MiB) for what the grouped
  requests hold in memory; `flushes_at_once` (16).
- The simulator runs with `placements_a_step` 1. Its reference model
  holds a run to one visible change of the disk per engine step
  (docs/model-needs.md), and every scenario that landed two files in a
  step failed that rule. Rejected for now: leaving the bound out and
  teaching the simulator's record a snapshot at each change (the
  model's owner's to decide, and the model's to judge); and one landing
  a step for every client, which keeps two folder flushes for every
  downloaded file (about 66 files a second on the proof's disk). What
  this leaves unsimulated is many landings in one step; the core's
  power-cut property and kill tests run them under the witness, and
  the end-to-end fault run kills and cuts in the middle of them. The size below which
  a file is small for all this is `copy_check_min` (1 MiB), the size
  from which a new file is first looked for on Hearth by its hash: below
  it a file's only request is the one a batch can carry.
- With a bandwidth limit set, requests in that direction go one at a
  time: the limit is kept by pacing whole requests, which several under
  way together would break.
- Time limits on a shared line (the review of 2026-12-10, M1): every
  request under way together is given the time its file content would
  take at the slowest line waited for (16 KiB/s) times the number of
  requests going at once (`http::shared_body_timeout`), so four at once
  on a slow line are waited for as one was; and the wait for an
  answer's start has the body's own time on the line added
  (`http::in_flight_time`): the system's buffers take megabytes of a
  body at once, so a slow line still carries it after the client has
  handed it over (docs/performance.md, 2026-12-10, slow line). The
  cost, accepted: a dead line or a stalled server is noticed later, up
  to four times the old limits when four requests go at once (four of
  8 MiB: about 35 minutes before each is given up as a lost answer).
  "A slow line is waited for" is the rule; a dead one still ends in a
  lost answer, only later (the addendum to the review of 2026-12-10). Chosen over falling back
  to one at a time after a timeout: that would need a state of its own
  and a rule for when to go back, and the first sync on a slow line
  would still lose its first round. Proven by the end-to-end stage
  `slowline` (both lines at 16 KiB/s).
- What a step leaves unread is recorded (the review of 2026-12-10, B1):
  a whole upload sent and left unread by the second pass (its row
  changed, or the pass stopped at a landing in R24's window) raises its
  `attempt`, as a lost answer does, so its next step settles what
  Hearth may have done (8.5). Chosen over reading every answer before
  the pass may stop: reading an answer is running that operation's
  step, which R24's window holds back.
- Found on the way and fixed: the download limit paced nothing. A
  request counted as "reads file content" when the answer it allowed was
  larger than the largest JSON answer (64 MiB), which no range is. The
  request now says so itself (`Call::content`).

## 2026-12-08: Linux at full size (phase 2 of Hearth's docs/plans/sync-real-folders.md)

- One mass-removal question a run (the coordinator, 2026-12-08). "Go
  on" carries every removal of the run it was given in, however the
  journal's passes cut them, until the engine rests
  (`Engine::mass_run_let_go`, cleared at rest with `run_removals`).
  Removals read before the rest are the same run's; after it, a new run
  may be asked about again. Nextcloud's client asks the same way.
- Block transfer (contract 21) in the engine, `engine/exec/blocks.rs`.
  Upload: the file is cut while it is read, one `range_size` piece a
  step, and the cut's whole-file hash must be the scan's (10.4); only the
  chunks Hearth names are sent, each read and hashed again as it goes.
  The manifest lives in memory only: after a restart the file is cut
  again and Hearth's status says what it still needs (the transfer row
  says the session is a block one: schema 21's `transfer.blocks`).
  Download: only for a file the device holds an earlier version of
  (21.8: "for a file it holds no earlier version of, it does not ask at
  all"); Hearth's manifest is checked by step 0, the old version is cut,
  and each chunk is taken from it only when its bytes, read at that
  moment, hash as the manifest says; the rest come as ranges, neighbours
  joined up to `range_size`. Everything is written in order into the
  download's temporary file, so `done`, the resume and the whole-file
  check before the swap are those of a ranged download. Every refusal of
  the feature's own (`blocks_unsupported`, `manifest_invalid`, two
  `blocks_missing`, a finish's `hash_mismatch`, a manifest not to be
  used, a fetched chunk wrong twice) sends the file whole and lists
  nothing. No `sources`: only the target's mount is looked in.
- The simulated Hearth offers blocks with `blocksMinFile` at its
  one-request limit (16 KiB), so its larger contents (one in eight) move
  by blocks; each is one chunk under `cdc1`. A block session there is an
  upload session with a manifest, so every judge of sessions reads it.
- Bandwidth limits pace whole requests (crates/remote `pace`): a request
  that moves file content waits as long as the content moved before it
  takes at the limit; a quiet time earns no credit. One setting each
  (`upload_kib`, `download_kib`; `hearth-sync limits`); none means none.
  429 and 503 are the engine's backoff with `Retry-After` as before.
- `Expect: 100-continue` on file bodies of 1 MiB or more: an early 412
  is read as that refusal, never as a lost answer (the test that allowed
  either now asks for the refusal).
- A status costs no read of every node (`Engine::summary`, the store's
  `synced_counts`): at 200,000 files the full observation took seconds
  of SQLite reads, and a status asked every two seconds (the end-to-end
  script, a desktop app) starved the engine for over half an hour before
  it had read its own folder. The full observation stays for the
  folders list and the checks.
- What waited only for Hearth to answer goes at once when it answers
  again (`Engine::lost_ops`). An operation whose request got no answer,
  and the retries that follow it while the feed that settles it (8.5)
  cannot be read, each raised its own backoff: after a few cuts of the
  line in the bulk and big stages, uploads waited up to five minutes
  each after the line was back. Now, when the engine's own reads go
  through again after they too had failed, those operations are tried
  at the next step. An operation Hearth answered "later" (429, 503 with
  `Retry-After`) keeps its time, and a request that alone keeps failing
  while the reads go through keeps its backoff (no fast loop).
- The systemd user unit is `crates/cli/systemd/hearth-sync.service`.
- The 50 GiB proof runs device b in a container on the bench machine (its own
  processes, mounts and network-facing line through its own relay; the
  same disk and kernel). A kill of b's container is the reboot of its
  machine; the page cache survives it, so it is not a power cut of the
  disk. The large generated files are a quarter random so the bench machine's
  compressing btrfs holds the three copies; every byte still moves,
  is hashed and is cut.

## 2026-12-09: a folder Hearth keeps comes back (branch kept-folders)

Maintainer decided that Notes' default folder cannot be deleted or renamed
anywhere (Hearth's decisions.md, 2026-12-09, "Notes' default folder is
kept in Files too"); Hearth refuses a delete or move of it, of its
notebook and of Notebooks with 403 `kept_folder` (the contract's
changelog (v)).

- A refused delete brings the folder back with everything Hearth holds
  in it, as Hearth's web changes nothing on the same refusal: the synced
  rows of the folder and of everything below it are dropped in the
  batch that records the refusal (`Engine::drop_kept_delete`), so they
  come down as new. The effect is in the store, not in memory: a stop,
  a power cut or a dropped past of Hearth while the folder comes back
  changes nothing (the review of 2026-12-10, B1: a note in memory was
  lost at a restart and the pages not yet back were deleted on Hearth).
  Nothing is listed for it; the folder comes back (the contract's "at
  most listed").
- Where the delete is sent as one request, what the person deleted
  below a kept folder is not deleted on Hearth either. The engine sends
  it as one request only when nothing below the folder stands in the
  way; otherwise R21 splits it: the pages left go one by one, which
  Hearth allows inside a kept folder, and to Hearth's trash, before the
  folder's own delete is refused and the folder comes back with what is
  left. R21 splits it whenever any of these holds below the folder:
  Hearth holds something the device does not sync (an ignored
  `Thumbs.db`, an item the device cannot hold); a page was moved out of
  the folder before it was deleted (the move is sent before the
  folder's delete: the review's re-check, A1); an edit of a page
  already seen and not yet sent (an edit seen in the same look as the
  folder's delete does not split it). The engine learns that a folder
  is kept only from a refusal: no field of the contract says so
  beforehand (the review of 2026-12-10, S2 and A1; a `kept` flag on an
  entry is in Hearth's docs/todo.md).
- A kept folder put back with one edited page in it ends with one
  conflict copy for that page: the refusal dropped the page's base with
  the rest (B1's fix), so when the device's version and Hearth's meet
  there is no common version to tell an edit from a difference, and the
  device's is kept beside Hearth's. Nothing is lost; accepted as the
  price of a refusal that survives a stop (the review's re-check, N6).
- A refused move or rename is undone through R18's undo
  (`Engine::refused_moves`) at once: the refusal stands whatever the
  rights, so no read of the mounts and no second try (unlike 403
  `no_permission`); a circle (R53) with a kept folder in it is undone
  whole the same way (`swap_after_back`; the review's S1). Where the
  undo cannot be made (the person's new item holds the old name), the
  item stays and is listed with Hearth's code and words, not as a
  read-only folder's move (`RefusedChange::words`; the review's S3).
- A later delete or move by the person is sent (and refused) once more:
  each refusal costs one request per change of the person's, never a
  loop.
- An engine without this lists the refusal by its status class (1.8)
  and leaves the folder deleted or renamed on the device.

## 2026-12-08: the Linux client on today's engine (phase 1 of Hearth's docs/plans/sync-real-folders.md)

- The client follows the engine's simplification as it is: no layer of
  its own comes back for what the engine dropped. No holding area
  (`remove_held` is gone with `.hearthsync/held`'s writes), no
  computer's trash (`Fs::move_to_system_trash`, `TrashPlace`,
  `FsError::NoTrash` are gone from the core with the call), and a mass
  removal is asked about once, as Nextcloud's client does: `approve`
  lets it go, `keep` (new) puts the files back
  (`Engine::keep_mass_change`).
- The volume: the client's own probe and the settings' copy of the
  rules are gone. The engine keeps the facts with its state and compares
  them at every start (docs/core-design.md, "The volume probe"); the
  host probes with `hearth_sync_fs::probe::probe` before every engine it
  makes. The probe writes, so it runs only for a folder known to be the
  root (the marker is the database's, a first start, or the person's
  `confirm-root`). Where the folder is not known to be the root, the
  host makes no engine at all and looks again every minute: an engine
  needs facts, and facts measured in a folder that may not be ours are
  neither wanted nor safe to write for. A stop for the root or for a
  changed volume is ended by a new engine with a new probe, never by
  `resume()` of the old one, which holds the old facts.
- `LinuxFs` builds `Meta` with `identity::from_statx`, the one
  conversion the real-disk tests hold to the engine's assumptions, so
  birth times are read where the volume keeps them.
- HTTP: every write carries `X-Hearth-Epoch` exactly as the engine gives
  it (one line, comma separated), and nothing when it gives none; an
  epoch not in the contract's form is never sent. `ack` is sent as the
  engine asks. A `policy` item of the feed is read (contract (q)); a
  change of a kind this version does not know still makes the page
  unreadable.
- The store's schema 20 drops what the old guard and the trash kept
  (`mass_count`, `mass_counted`, `removal_approval`, `op.counted_in`)
  and moves the stored codes after the two retired ones down by one. An
  operation found on its way to the trash becomes `Swapped`: its step
  examines the synced content again and removes it, which is what
  today's rules do with it.
- The rest check (review of the simplification, finding 2) runs
  whenever nothing can run now, an operation waiting for its retry
  included; the planner keeps the names such an operation takes while it
  checks (`drop_claims`). The run's count of removals still ends only at
  a true rest (an empty journal), so a removal that backs off is still
  counted with what follows. Note 4: each item is woken by the check at
  most once until the engine rests or does other work (`rest_woken`).
  Note 6: an item that left its name is looked for by the set of bases
  without a picture, not by comparing two counts. Note 8: `move_own`
  takes only `.hearthsync/tmp`, the old holding area and moving names.
  Note 9: a folder's read asks the store for listings by path only, and
  whether anything is listed, by those two reads.
- An answer to the mass-removal question adds to what earlier answers
  let go, never replaces it (found by the bulk stage: two answered
  questions whose removals were still cut into passes undid each other
  and were asked for ever). A folder's making on Hearth looks at the
  folder on the disk first, as a delete on Hearth does since the
  simplification (seed 23466: a folder moved before its making was made
  at the place it left).

## 2026-12-06: the owner report's engine known issues after the simplification

The eight engine items of the owner's report of 2026-12-06, each as it
stands on engine-simplify. Where a choice was needed, the pattern
followed is named.

- 1 (a file renamed out of a refused folder goes up as a new file). Not
  changed. Nextcloud's client and Dropbox both treat a file they could
  not read as unknown and what appears elsewhere as new; the engine does
  the same today. To do better it has to keep the picture of what a
  refused folder held and match by file id on the way out, which is the
  scanner's work and is not in this branch.
- 2 and 3 (a disk that never lets a temporary file be removed: a removal
  cycles, and a replaced file equal to the download can still become a
  copy). Not changed: both are the end of R24 (b) after its tries, on a
  disk that refuses the engine its own temporary names. MEGA's client
  stops and reports such a disk as a stall for the person; that would be
  the pattern to follow, as a listing of the folder instead of a copy.
- 4 (a new file moved just before a stop during an upload session). Not
  changed.
- 5 (seeds 23466, 23499, 23567). Run again on this branch: 23499 and
  23567 pass; 23466 fails as before (a folder stays on Hearth that the
  device no longer has). Of the simulator's item 12, 23449 passes and
  23547 fails.
- 6 (the scan's fallback takes a file pushed out of its name, in a folder
  read first, for new). Not changed then; fixed 2026-12-22, because it was
  more than a transfer: `mv M/x V/x; mv M/y M/x`, with `M` read before
  `V`, dropped `x`'s picture at once, past the rule that an item is not
  gone until it is confirmed, and `x` was deleted on Hearth, with its id,
  versions and share links, on every device. The same when an item of the
  other kind took the name. The item now keeps its picture under a key no
  name can have and is held as missing (`Engine::displace`), and what took
  its name waits for it on Hearth's side. Related and done: an item found
  back at the name it left is that item (the entry above).
- 7, the review notes. Gone with their mechanisms: the stale in-memory
  listing after a denied write ends (no listing is kept in memory any
  more, `is_listed` reads the store) and the put-back that restarted the
  quiet day (no quiet day). Standing: a server that holds two entries at
  one name is asked about at every rest that finds a node stuck on it;
  the store's consistency check with no mount rows; a restore whose
  image lacks a folder (R22, as ruled).
- 8 (the probe had no facts for btrfs). Done: `volume::expected::btrfs`
  from the record measured on the build machine's disk (as ext4, but a
  freed number was not seen handed out again), and the real-disk probe
  test expects it there.

## 2026-12-06: a look the types require; two ways to make a base; a stat before a delete on Hearth; an item back at its name is that item

The design review's third change (its class H, the only true data-loss
class: looks before acting and records after a crash).

- The look is a value. `engine/exec/looks.rs`: the looks give a `Looked`
  for the path they were asked about, when the item found there is the
  pictured one; `rename_looked` and `exchange_looked` take it and consume
  it. What the engine moves under a name it gave itself (a temporary
  name, the middle name of a two-step rename, a parking name) goes
  through `move_own`, which refuses any other source. The disk's two
  moving calls, `Fs::rename_noreplace` and `Fs::exchange`, are forbidden
  everywhere else by clippy.toml (`disallowed-methods`), so an operation
  that renames without a look fails the build's lint step. The fake
  disk's own helpers and the volume probe carry an `#[allow]` with their
  reason.
- A base is made in two ways only: `SyncedRow::of_disk` (from the
  device's picture as read) and `SyncedRow::of_hearth` (from what Hearth
  confirmed, with the file it was read from). No lint can forbid a row
  literal, so a test reads the engine's and the planner's sources and
  fails on one (`tests::looks_and_bases`). The store's codec and the
  tests still build rows as data.
- A stat before every delete on Hearth (`back_at_its_name`): the plan to
  delete rests on the scanner's "missing, confirmed", which may be
  minutes old. If something stands at the name the item left and the
  store pictures no item there, nothing is removed: the folder is read
  and the planner decides again. What stands there counts only as a
  read would picture it: of the item's kind, and under a name the ignore
  rules keep, judged on the name a read would picture at the item's key
  (2026-12-15, E89): a volume that folds case answers the stat of the
  old name with an item now under an ignored name, and judging the asked
  name turned the delete back for ever. On such a volume the folder is
  listed and the entry whose key is the old name's is judged, by name
  and not by file id (a hard link's other, ignored name must not let the
  delete go: the review of E89, finding 1); none there, the delete
  stands. Where case is part of the name the stat answers only for the
  exact name, which is judged as asked, with no listing.
- So that this look changes the end and not only the order: an item the
  scan finds at the name a known item left (its base in that folder, its
  local picture gone, its entry still on Hearth, the same kind) is that
  item, put back (`left_their_names`). This is how Nextcloud's client
  and Dropbox see a file: the file at its path. Its content is compared
  with the base like any change; equal, nothing is sent; changed, it
  goes up as a version of the same entry. Before, it was a new item
  beside the old one: the entry was deleted on Hearth and the same bytes
  sent up as another entry, without its versions, links and id.

## 2026-12-06: waits and listings are decided again whenever the engine would rest

The design review's first change (its class A: wake-ups and labels kept
by hand). The planner is a pure function of the store, so what a waiting
or a listed item should do now can always be asked again; what the store
records of it (a wait for a node, a listing) is only the answer of the
last time it was asked.

- When a planning pass finds nothing to plan, nothing in the journal and
  no item missing whose removal is unconfirmed, every waiting node and
  every listed node is put to the planner again, with nothing written
  (`Engine::decided_otherwise_at_rest`). A node whose answer differs from
  its record is planned by the next pass; only when none differs does
  the engine rest (`rest_checked`, ended by any step that works).
- "Differs" is written once, with the rule the pass itself uses for a
  wait that ends a listing (`wait_ends_listing`). A node listed by a
  step's outcome (Hearth or the disk refused it; the scan could not read
  it) is not woken for an answer that would act or that is clean: those
  are tried again by their own timers, never at every rest. Which
  listings are the planner's own is kept as they are written
  (`plan_listed`).
- Gone, because the rest finds what they woke: the ways watched in memory
  (`watching`, `watched_by`, the planner's `take_ways`), the reverse map
  of name holders (`listed_for`), the once-per-stall flag and its test
  counters, the wake of every node waiting for any operation at a new
  listing, the wake of a node at the end of its own listing, the wake of
  a mount's listed items when its folder is found removed, the start's
  wake of the nodes waiting inside listings.
- Whether a node is listed is read from the store (`is_listed`); the set
  kept beside it (`with_problem`) is gone, with the seven places that
  had to keep it in step.
- Kept, as the fast path: a node marked dirty, listed or removed wakes
  the nodes that wait for it, and a finished operation wakes those that
  wait for any, in the same batch (`commit`). The marks that say "this
  node's own pictures or surroundings changed" stay too (76 writes in the
  engine, of 80 before): a clean node is not asked again at rest, only waiting and
  listed ones are.

Cost: one plan of each waiting and listed node per rest, and none while
the engine works. A first sync is never at rest until its journal is
empty.

## 2026-12-06: one owner for what the engine remembers in memory

The design review's second change (its class B: memory that outlives
what it stood for). `engine/memory.rs`: `Engine::forget` ends everything
kept in memory about what ended, for the three things that can end: an
item (`Void::Item`, its node left the store), a past of Hearth
(`Void::HearthPast`: a restore, a resync without history, a mount that
left, a new instance) and the disk under the root (`Void::DiskPast`, a
replaced root confirmed).

- The function names every field of the engine in a pattern with no
  rest, so a field added later does not compile until it is given its
  group there. Three scenes fill every set and check each case.
- `forget_node` and the lists of single removals in `drop_held_of_mount`
  and `confirm_replaced_root` are that one call now.
- Wider than before, on purpose: a new instance the person confirmed
  (`forget_remote_history`) now ends every hold the old instance's
  answers left (refusals, locks' ends, notes of rights, quotas, mounts
  held back), which it did not; a mount's void past also ends its split
  folder deletes, its answered removals and the cursor last acknowledged;
  a replaced root also ends the read queues, the ignored names and the
  old places of moved folders, which the full scan that follows builds
  again.

## 2026-12-06: mass removals are asked about once, as Nextcloud's client asks (R1 replaced)

The owner's decision on the design review of 2026-12-06 ("I don't
understand this mass change thing, just follow Dropbox/Nextcloud"). The
guard of R1 is gone whole: the counts per mount and side kept in the
store, the line of fifty and a quarter, the quiet day, the approvals
carried item by item with their prints, the sweep and the turn-back of
journalled operations, the count across passes.

The pattern followed is Nextcloud's desktop client (`deleteFilesThreshold`
in its sync engine, read as behaviour, no code taken): when one sync run
would remove more than a set number of files, it stops before the first
and asks once; "proceed" lets that run go; "restore" clears what it
recorded as synced, so the files come back from the side that still has
them. Here:

- A planning pass counts the files its plan would remove, for the whole
  root, both sides together: a file the device loses because Hearth no
  longer holds its entry, a file Hearth loses because the person removed
  it, every file below a folder removed on Hearth in one request. A pass
  cut at the operations budget plans the rest of the dirty nodes for the
  count before it journals anything, unless the person let the run go on.
  More than `Config::mass_change_count`
  (100, Nextcloud's default) pauses with `PauseReason::MassChange`.
- A replace is not counted (Hearth keeps versions; Nextcloud counts
  removals only), nor a folder the person stopped syncing (Nextcloud
  leaves selective sync out).
- `Engine::approve_mass_change` lets exactly the removals shown go on,
  each once, in memory: an answer ends with each removal done, with a
  plan that decides otherwise for the item, when the engine next rests,
  at a restart (the question is asked again), and with a restore of
  Hearth (`void_mass_question`, the ruling on seed 23863, kept). Before
  anything is planned on an answer every mount's feed is read to its end.
- `Engine::keep_mass_change` is Nextcloud's "restore files": the base of
  everything shown is dropped, nothing is removed, and the next plan makes
  each item again on the side that lost it.

Not taken from Nextcloud: its second trigger, "every file of the folder
would be removed". It exists to catch a folder emptied or unmounted under
the client; the root marker and the volume check already stop that here
(I6), and with it removing the last file of a folder would ask every
time. MEGA's client and Dropbox ask nothing before removals (MEGA moves
what sync removes into a debris folder, Dropbox keeps removed files for
its history); Hearth's trash and versions are that net here.

What this gives up, knowingly: removals that arrive in several passes,
each under the line, are never added up (Nextcloud does not add up
several runs either), and nothing of a question survives a restart.

## 2026-12-06: outside storage is synced like any folder (R56's exception removed)

The owner's decision of the same day ("same thing for the outside
storage stuff"). R56 kept the synced content a replace or a removal took
in the computer's trash on a mount of kind `external` or `remote` without
versions or without a trash, with a journalled state (`Trashing`), a
listing where the computer has no trash (`no_trash`) and the person's
"Remove". All of it is gone from the engine: on every mount the examined,
synced content is removed (R55, Hearth is the source of truth), and
`Engine::remove_without_trash` no longer exists.

The pattern followed is Nextcloud's: external storage is asked about
before it is synced (its `confirmExternalStorage`; here the mount's
`prompt: ask` and `Engine::select_mount`, unchanged) and from then on is
a folder like any other. MEGA and Dropbox have no separate rule for
storage behind the server either. Unchanged: what the device has not
sent is never taken away (I2: the compare under the temporary name, the
conflict copy, the put back), and a move between an outside mount and
another is still a removal and a creation, because the contract has no
move across storages.

Accepted risk, wider than R55's by exactly these mounts: what Hearth
replaced or removed on an outside storage without versions or trash is
kept nowhere once devices follow.

## 2026-12-06: the simulator's fresh range, second half (seeds 23803, 23577, 23466, 23686, 24037)

Five engine faults on 539b9ac, each with a scene in
`tests/fresh2_scenes.rs` that fails on 539b9ac and passes now.

- 23803 (I10): a download the disk denied was listed `denied`, and its
  listing stood until the write was done. A listed item is one that
  cannot sync to every other decision (`Planner::cannot_sync`), so the
  file whose new name it held (another device swapped the two names)
  was listed `name_clash` against it, and it waited for that file: the
  write never came, and `denied` stood after the denial ended. The slow
  look that finds the place open (`wake_denied_writes`) now ends the
  listing with the wake; a write refused again lists it again.
- 23577 (I10): a pass that the root guard or the mass-change question
  stops writes nothing, but the listings it ended had already left the
  engine's memory of who is listed (`with_problem`); no later pass took
  their rows away (a name clash whose holder moved stayed listed after
  Hearth's file came down). The pass now writes its listings only once
  it is sure to be written (`write_listings`).
- 23466 (I8): a new file the person moved into their folder at a
  share's place (held out of sync, `mount_place_taken`) during its
  upload was read from there and made on Hearth at the place it left.
  A read that finds such a creation's file moved before its finish
  (`creations_moved`) has it planned again from where the file is, the
  session aborted first (R26); in a held folder it then waits with the
  folder.
- 23686 (I10, I8): a server put back from an image the guard never
  finds gave a folder's id out again; the device read the folder renamed
  onto the name of a file whose delete marker it never received, and the
  folder waited for good, listed `Stuck`. Before a node is listed
  `Stuck`, a picture with two entries at one name in one folder (which
  no honest server has at a point where every feed was read to its end)
  is read back by id: a 404 goes to rule 8 and, unexplained, rule 9
  resyncs the mount; an answer that confirms both at the one name cannot
  be true and resyncs it as `invalid` (6.6, 6.8).
- 24037 (I10): a mount's folder the person removed stayed listed
  `mount_root_missing` across a restore of Hearth in the running engine,
  but a start restored the hold only while the folder had a base, which
  the restore had dropped. The hold is the device's knowledge of its own
  disk (the ruling of 2026-12-02, point 1, names what ends it): a start
  restores it from the listing whatever the base, and a replaced root
  confirmed takes the listing away in its own batch (E56).

Three seeds of the range are the simulator's judges, not the engine,
and wait for the lead's ruling: 24200 (the settle moved the clock two
slow periods on for another device's timers while this one was taken
as quiet, and its slow retry then fell in the quiet steps, on time by
R46), 24236 (a person's move judged undone by an ext4 inode number the
removed file's successor was given again) and 23649 (a person's folder
at the place of an `ask` mount never allowed is a place not synced,
`not_selected` by E54; the judge asks for `mount_place_taken`).

## 2026-12-06: the R1 property's Ubuntu case (7 against a line of 6) and seed 23371 (a rename out of a denied path)

The R1 property on GitHub's Ubuntu runner at dc9d29f (seed 0, shrunk:
two removals, a restore, six removals, six more, the answer at the end):
a question named 7 files against a line of 6. An engine fault present at
c11e9a4, 682a1c4 and dc9d29f (.work/hF-*-scene-debug.log). A file put
back as a new node is shown in the question under its node now
(`counted_at_place`, rekeyed), but the asking pass writes nothing, so
after the answer its old node's mark (the node gone, unapproved) stayed
in the count beside the approved new node, and the next question counted
the file twice. `approve_what_was_shown` now drops the old mark of a
shown item rekeyed at its place, and leaves it out of the count that
stays. Scene `props_r1::regression_r1_a_question_never_names_more_than_its_line`
(fails at the three commits, passes after: .work/hG-scene.log), and the
twin `mass_guard_edges::the_answer_keeps_the_mark_of_a_counted_file_moved_away_from_a_place_shown`
(a mark at the same place whose node is still here stays). Mutants:
`R1U-keep-stale` (no drop, the count still left out) survives the
scene: the stale mark only adds the one file to the next line (asks
later by one file); `R1U-drop-any` survives: a shown item at that place
is approved again in the same batch (ApproveMassItem inserts), an earlier
approval there would be asked again, the safe side.

Seed 23371 (the simulator, dc9d29f; the lead's ruling: an engine fault,
I7): a synced file refused to the engine (`denied`), renamed by the
person out of the denied path, was uploaded as a new file with its old
content while Hearth's edit came down at the old name. The move's
identity match asked whether the old place still held the file
(`find_moved`, scan.rs) and took a refused look at it for "still there".
Now a refused look asks the old place's folder instead (`folder_lists`):
the old place is empty only when the listing succeeds without the file;
a refused listing still counts as there. Scene `tests::e88_denied_rename`
(the rename; the rename with an edit: a conflict copy), failing first
(.work/hH-before.log), passing after (.work/hH-after.log); the
simulator's scene replays clean (.work/hH-sim.log). Mutant `E88-no-list`.

## 2026-12-06: an unhashed download's base is the bytes received, confirmed by the read (the simulator's seed 23078)

Seed 23078 (fails on every engine from 284ffdc to 682a1c4 under the
simulator since its outside-mount work; an engine fault, not a
regression): a file of an outside storage renamed behind Hearth's back
has no hash on Hearth (R19). Its download read the temp file back once
and, with no Hearth hash to compare, took that read's hash for the base
(exec.rs, the `Transferring` step's `op.expect_hash = Some(got)`). A read
the disk altered (the simulator's `bitrot`) became a base the disk never
held (I5; R27: a base only for content both sides had). sync.md 3.6 asks
for a content observed twice, and R19 and 4.5 item 2 excuse only an
alteration on the way from Hearth.

Now the engine keeps a running hash of the bytes received and written
(`OpRuntime::received`) and the read-back must equal it; otherwise
nothing is placed and the download goes through `hash_mismatch`
(backoff, listed after repeats) and starts again. The running hash is
memory: an unhashed download cut by a restart starts again from byte 0,
which `start_recover` already did (review note 26) and the lead's ruling
(a) confirms; it is no new exception (the eighteenth review's S1). The
step's own reset serves a hash that goes in the middle of a run. The
mismatch is keyed by the bytes received, so a disk that alters every
read differently is still listed (S2). Downloads Hearth gives a hash of are as
before. The test kit gains `FakeFs::bitrot_next_read_under`. Scenes
`tests::r19_altered_read` (two), failing first on the head
(.work/hC-scene-before.log), passing after (.work/hC-scene-after.log);
the simulator's shrunk scene and the seed replay clean
(.work/hC-replay-fix.log, hC-seed-fix.log).

## 2026-12-06: the seventeenth review's F3 and F4, and the mutant accounting at 682a1c4

Scenes for the review's surviving mutants, each killing its mutant:
`tests::rc24_review17` (the 404 record: the club-first 22899 scene, a
404 whose second mount is listed from the start, an entry moved to
another mount between the 404 and the feed; a new file's refused read),
`tests::rc24_restore_in_flight` (a restore while an outside storage's
trash step or its undoing is held, with a failed call, a stop and a lost
database at every disk call; a 404 heard before a restore),
`tests::rc24_guard_survivors` (the guard's approvals ended by a clean
plan and by a folder's downloads, a departed mount's count, a removal
begun on the disk at a departure, a share's folder found back, a
circle planned otherwise and never sent), and rv8_replay's trash scene on
an external mount (TR1). Terms answered at the code as keeping more:
`adopt-unplanned`, the three `folder-adopt` terms and the two
`refused-delete` terms. RC11-F1 is equivalent (the answered count has no
quiet reading between the answer and the pass that takes it).
A11, A-wait and W1 (wake targets) and RC-P1 survived their old killers
because later code made the term redundant in those scenes (the
once-per-stall decision of every waiting node, plan_pass.rs `list_stuck`;
the print check in `approvals_ended_by`); RR5's old scene settles between
its edits. `tests::rc24_former_kills` kills each again: the wakes come
with no stall, a pass cut at the operations budget counts an approved
item whose print changed, and a save right after a write that went
through is refused as a first refusal. The
accounting file: .work/mutant-accounting-682a1c4.txt.

## 2026-12-06: a lock that outlives its named end waits for the slow retry (the seventeenth review, blocking)

The seventeenth review (c11e9a4..caa2fee): a 423 lock that outlasts the
`until` Hearth gave (an administrator's lock, or a device clock ahead)
was sent again at every step, for ever (I7: about 10,000 tries in 20,000
steps), also across a stop. The once-more try at the end was refused
with the same, now past, end, which went back into `lock_ends` and fired
at once. Now an end is kept only while it is ahead: a lock refused past
its named end is held by its listing alone, tried once a slow period as
any lock (R46), across a stop (the listing's time is the refusal's), and
stays listed (I10). The listing's time is set one period before the end
only for an end still ahead (`problem_write`). The review's scenes, taken
in as `tests::rc23_review`: the four `rc23_lock_*` fail first on d8f5251
(.work/zr-rc23-before.log), pass after (.work/zr-rc23-after.log; an
earlier after-run on x86run reused a kept job's stale tree and is
superseded).

## 2026-12-06: a folder making heard on Hearth before it is sent is merged (23187's folder twin)

Seed 23187's fix (core-fix-restore2) adopts a file whose equal Hearth's
feed brought before its creation was sent; the lead asked whether a
folder has the same gap. It had: four folders made on the device, made
on Hearth by another device while their makings waited, were each sent
after the feed had brought Hearth's folders (`make_folder` refused 409
`exists`, the folder planned again). Now the making's step, at its first
try and for the folder at its planned place, adopts Hearth's folder of
the name that no node of the device holds (`own_creation_found`, as the
retry of a lost answer already did, E84) and plans the node again so
what is in Hearth's folder meets the device's. Scene
`tests::heard_folder_creations`, failing first on caa2fee
(.work/zr-heardfolder.log), passing after (.work/zr-heardfolder-after.log).

## 2026-12-06: a lock's `until` outlives a stop (the fifteenth review's F3)

R46: "once more at a lock's until". The end Hearth names for a lock was
kept in memory alone (`lock_ends`), so after a stop a 423 with an
`until` ten minutes ahead waited for the slow timer's whole hour. Now a
`locked` listing whose lock ends within a slow period is written as
refused one period before that end (`problem_write`: `last_ns` is the
earlier of now and the end less a period). Its retry, read from the
listing as every slow retry is (`slow_retry_due`, `slow_retries_due`,
which a start already runs, G9), falls due at the end, across a stop.
No new column. The test kit gains a lasting lock with an end
(`FakeRemote::lock_until`, `unlock`), so the 423 carries
`details.lock.until`. Scene `tests::rc21_lock_until`, failing first on
3bc0b0b (.work/zr-f3-before.log: the started engine woke an hour on),
passing after (.work/zr-f3-after.log).

The review's note on a held `SwapRemote` (dropped whole, its own node
alone cleared): the scene `tests::r53::rc21_a_held_circle_keeps_every_member_listed`
(a swap locked, both members listed, then the folder read again before
the slow retry) passes as the code stands (.work/zr-swaphold.log): both
members stay listed and nothing is sent. Kept as a guard; no change.

Review 16 (origin/review-core22 c834af2, clean) in the same change: its
matrix test, which holds the two terms of the trash decision no branch
test held (kind `remote`; a removal on outside storage that has a trash),
taken into the branch as `tests::rc22_r56_matrix`, with two scenes of
our own for the same terms in tests/e85_versions_across_mounts.rs; the
comments still telling the removed rule (`Engine::unselect`,
`SyncedRow::trashed`, the fs module) brought to R56; a comment that a
removal whose mount row is gone follows Hearth (N4); and the test kit's
Hearth copies across an outside storage as the contract has it (a
`deleted` on the side left, new ids on the other; N3), where it moved
the entry by id.

## 2026-12-06: a lock leaves with its entry (E87)

The simulator's quick seed 22819 (4c757c7; passed on 284ffdc): the
device's edit and rename of a file Hearth held locked were refused 423;
the web then deleted the file. The slow-retry hold, read from the
durable `locked` listing (the fourteenth review's F7), held back what the
device now sends, the edit as a new file by the rule for an edit meeting
a delete: the edit never reached Hearth for a whole slow period, and the
device listed its file `locked` at a place nothing locked (I8, I10).

A lock is on an entry. A `locked` listing ends in the batch that takes
the node's entry out of Hearth's picture (`locks_gone_with_their_entries`
in the commit), so the hold reads no listing and what the device sends
next goes. A listing written after the entry left (a folder made again
and refused 423 inside a locked folder, F7's case) stays. (A first try,
ending the hold for any node with a base and no entry, held F7's folder
no more and failed `rc20_f7_a_locked_folder_making_waits_for_its_slow_retry`.) The test kit gains a lasting lock (`FakeRemote::lock`:
every replace or move of the entry refused 423 `locked`), the
simulator's `admin refuse ... locked`. Scene `tests::e87_lock_gone`,
failing first on c11e9a4 (.work/zr-e87-before.log), passing after
(.work/zr-e87-after.log).

## 2026-12-06: a base only for content read (R27, the lead's ruling)

The lead's ruling on the simulator's R27 group (seeds 20530, 22935,
22967, 23051, 22968): the engine may not take up or take up again a
synced row for content it has not read in this life of its database. A
file it cannot read at that moment (denied, held open without sharing,
behind a root that is away or replaced) stays without a base and listed
until it is read; then the plan's 3.5 creation row applies: equal
content is adopted as one node with no transfer, different content is
kept (a conflict copy, or sent up).

The code: when the engine drops what it held of a mount from Hearth (a
restore's new epoch, `ahead`, `invalid`, an answer that cannot be true,
a mount that left; `drop_held_of_mount`), it also forgets the hash of
every file of the mount, except the files of an operation that stays
(begun on the disk, or aborting: their own check reads them), and queues
each for a read. The planner already waits for a hash before any
adoption (`plan_creation`, `plan_mount_root`), so nothing else changes.
Cost: one read of the mount's files per restore, as after a lost
database; a restore is rare.

Not a fault of the engine: in seed 22967 the simulator's `in-use` fault
refuses writes only, so the engine's read after the restore is a read;
the model's judgement of it went to the model's author (the lead,
2026-12-06).

## 2026-12-06: a new file at the name of a refused delete is a new item (seed 23103)

The lead's ruling on the simulator's seed 23103 (the reference model is
right). In a share that allows creating but not deleting, the person
deletes a synced file and makes a new file at its name before the
deleted one is back. Where the volume shows the new file's identity
(its file id or birth time is not the synced file's, so the scan gives
it a node of its own), the refused delete is undone as R18 has it:
Hearth's file comes back at the name. The new file is a new item, not
an edit; the share allows creating, so it steps aside under a conflict
copy's name and goes up there. The reading as an edit (`read_only_edit`)
is allowed only where the volume cannot tell the two apart (no birth
times), and is not changed here.

The code: a holder of the name on Hearth that is listed `read_only` for
a refused delete, gone from the disk and coming back by its download,
is no item that "cannot sync" (`Planner::refused_delete_comes_back`);
the new item steps aside for it (`ConflictAsideLocal`), as for any
holder that stays. Before, the new item was listed `name_clash` and
kept the name, and Hearth's file, waiting for it, never came back
(`tests::refusals2::s23103_*`).

## 2026-12-06: Hearth is the source of truth (R55, amended by R56)

The owner's ruling (Maintainer, 2026-12-06): "Hearth is source of truth"
(the plan's R55), amended the same day by his answers (R56; Hearth
abeeb38, the contract's changelog (u), now the `CONTRACT` pin). A
replace or a removal Hearth made is taken by the device as it is: the
examined synced content is unlinked. The computer's trash keeps it only
on an outside storage, a mount of kind `external` or `remote`: a replace
there on a mount without versions (an identical replacement excepted),
a removal there on a mount without a trash, whatever the marker's
reason. Hearth's own storage (home, shares, team folders, libraries)
follows Hearth even with versions or a trash off, and for every
`deleted` report. There is no setting to bring the trash back
elsewhere. No hash check is asked before any removal, a folder the
person stopped syncing (3.13) included. Content Hearth never had keeps
I2's guards (the compare under the temporary name, a conflict copy, a
put back), unchanged.

The code: one decision, by the mount alone
(`computer_trash_keeps_a_replace`, `computer_trash_keeps_a_removal`,
`outside_storage` in the executor); the base's `trashed` mark takes no
part in it (it stays for a restore by id, R37). Gone:
`hearth_keeps_what_a_delete_takes`, `a_current_file_may_keep_it`,
`a_current_file_holds` and the planner's `split_off` note. The trash step
(`Trashing`, the undo of a refused trash, `Fs::move_to_system_trash`,
`no_trash` and the person's Remove) stays, reached on outside storage
only.

What it supersedes:
- E85's fix (e8f2c47: the base's `outside_versions` mark,
  `Write::MarkOutsideVersions` and store schema 20 with its column),
  reverted. That schema 20 never shipped: nothing has merged to main and
  no database outside the tests held it, so it is dropped, not migrated
  away; the store is at schema 19 again.
- The lead's widening of R52 on 2026-12-02 (E61) and the ruling on E69,
  superseded by R55 and R56: on Hearth's own storage a `trashed` removal
  on a mount without versions, a `deleted` removal, a delete on a mount
  without a trash and a replace on a mount without versions follow
  Hearth with no copy.

Scenes, run on 4c757c7 first (.work/zr-before.log) and after
(.work/zr-after.log): tests/e85_versions_across_mounts.rs (E85 and its
five siblings on Hearth's own storage, each failing first with `c2` in
the computer's trash; an unsent edit kept as a conflict copy, and an
external mount with versions and a trash following Hearth, passing on
both; an external mount without versions keeping a replaced file and
one without a trash keeping a removed file in the computer's trash,
passing on both as the trash step's guards), finding 9 (a stop-sync
removal with no hash check, failing first), and the tests that expected
the computer's trash on home or a share (e61, e69, r37, r52's
behind-the-back case, a removal planned before the entry came back,
rc19 B1, now failing its unlink once instead of the trash call). R52's
outside, `no_trash` and stop tests run on a mount of kind `external`
(`Ext`), as R56 has them.

## 2026-12-06: the round's wake lines, each with a scene or gone (the fifteenth review's F4)

- The start's wake of the listings' waiters (`waiters_of_listings`)
  stays, with scene P7 (`tests::rc20_probes`): after a start, a wait
  behind a lock (which a start does not plan again) is woken by the
  change of its way itself, with no stall needed (a test-only count,
  `Engine::stall_replans`). Without the wake, O1 and O2 after a start
  each need a stall's replan.
- The watches of a walk's starts (`wait_on_the_way`) and of the folders
  on the way down to a listed target (`wait_on_the_way_into`) are taken
  out. Since the stall's replan (the fourteenth review's F4) every wait
  they would wake is decided again at the next stall, and their mutants
  changed no end in the core suite, P1, P7 or the rc20 family at
  150,000. What they watched is found one stall later; the way walked is
  still watched.
- The copy rule's mutant f5-copy-departed-waits (a copy in a departed
  mount waited for), killed before only by the rc20 family, now has a
  core test: `known_copy_in_a_departed_mount`, its 13 cases of the
  search at 150,000, all `Stuck` under the mutant and passing at head.

## 2026-12-06: F5's split only for the person's own move (the fifteenth review's F1)

- The F5 split (a move by the person into a share's folder, the share
  gone before the move ran) now also asks where the base was: only a
  node whose base is in its own mount is the person's move. A node whose
  entry Hearth moved out of the share (its mount home's by feed rule 4,
  its base still in the share's folder), renamed by the person inside
  the share, follows Hearth, planned as any item, as for a move across
  mounts (`base_mount`). Taken for the person's move, the device deleted
  home's entry and left the only live copy in a folder no longer synced
  (k = 0 to 6 at 4c757c7). Scene `tests::rc21_leaving`.

## 2026-12-06: an item only on the device below a departed share's folder is counted in its folder's mount (the rc20 family's last I10 cases)

- What the person moved into a share's folder before the share left is
  split off into a node of the share (F5); what is in it keeps its node in
  the mount it came from. Below the departed folder that item is shut out
  (R6) and so is not listed by itself, which is right; but when the share
  comes back only the share's own nodes are planned again, and the item,
  counted in another mount, never was: the folder was made on Hearth, the
  file stayed on the device, unsent and unlisted (nine cases at 150,000 on
  ff0b46d, 57730 among them, 78956 since b5f5a1b).
- An item only on the device takes the mount of its folder on the disk
  before it is shut out as a departed share's (`Exclusion::Departed`), by
  the rule that already applied to it everywhere else
  (`Planner::pass_to_its_folders_mount`). Shut out in the share's mount,
  it is planned again with the share's nodes when the share comes back.
- Not done in the engine (marking dirty everything below a returning
  share's folder whatever its mount): wider, and rehoming there is the
  engine author's (E85). Test `known_share_back_cases`.

## 2026-12-05: the rc20 family's share-leaving cases (Stuck and stale), after 98ddfe5 and b5f5a1b

- A move by the person into a folder inside a departed share's folder is
  a move into the departed share (the lead's ruling on the fourteenth
  review's F5) though that folder's own mount is another, unless a folder
  between the item and the departed folder is one Hearth holds in a mount
  still synced: that folder follows Hearth out of the departed folder
  and takes the item with it (`Planner::left_with_a_departed_folder`, in
  the F5 check and in `moved_copy_not_sent`). Without the exception the
  rule turned 279 converging cases into copies kept in the departed
  folder, listed nowhere (rc20 at 7cc1e42, c25-rc20.log against core-fix's
  z7-rc20-150k.log). Scenes `a_move_into_a_folder_inside_a_departed_share`
  (17261) and `known_departure_round_cases` (43938, 50074, 60311).
- An entry that comes into a folder on Hearth, new or moved there, makes
  that folder decide again (`upsert`): a folder the person removed waits
  for one child (`folder_deleted_locally`), and a child arriving changes
  its answer (stale waits 82452, 137173).
- A rule tried and taken out: marking dirty what is below a folder the
  engine moves across a departed folder's boundary. Needed at 7cc1e42,
  equivalent once b5f5a1b (Departed not passed down a folder Hearth holds
  in a synced mount) was merged (c27-vno3.log against c27-vnone.log).

## 2026-12-05: an item Hearth holds in a synced mount is never taken for unselected through a departed share's folder (the rc20 family's I10 class)

The rc20 family at 150,000 on 124c744 had 749 cases unconverged and
unlisted, every one with a share leaving. Traced on #2433 (seed 796730):
Hearth moved `Team/s` out of the share into home before the share left;
the device had moved `Team/s/v` into home's `c` as `m8`; `v`'s folder on
Hearth (`a/p/m7`, Team/s's node) still had its copy under the departed
share's folder. The planner's exclusion walks both pictures' parents, and
the departed share's root is unselected (R6, `mount_left`): `c/m8/f.txt`
was taken for an item of an unselected folder, its synced copy removed
from the device (`plan_unselected`), and Hearth's entry, remote-only, was
planned `Clean` there for good. The same cause listed `c` `Stuck` in the
circles helper's #472 (seed 550831). Now the exclusion says `Departed`
for what lies below a departed share's folder; such an item with no
picture of Hearth's is that folder's and shut out as before (E51), and
one that Hearth holds in a mount this device syncs is planned as any item
(its copy is there only because the device has not followed Hearth yet).
Both cases are kept as `props::rc20_circles::known_departed_exclusion`,
failing at 124c744 (z6-departed-before.log) and passing
(z6-departed-after.log). The rerun at 150,000 (107 failures, from 952)
showed what the person put on the device in a folder Hearth holds, below
such a folder on Hearth's side, shut out with it and never sent (#128151,
#2177): `Departed` was passed down through the Hearth-held folder. It no
longer is: a folder Hearth holds in a synced mount is planned as any
item, and so is what is in it. Both added to the same test, failing at
98ddfe5 (z9-departed-before.log).

## 2026-12-05: the fourteenth review (origin/review-core20, a85670a): the engine author's share

F1 is the earlier entry (an upload given up when its mount leaves).
F2, F3 and the circle survivors of F6 are the circles helper's.

- F4, the lead's ruling: the kit's guarantees do not trust the engine's
  wait records. I8 is converged or listed: `inside_listings` excuses
  nothing there any more. I10 counts a node that waits behind a listing
  as covered, trusted only where the runner checks the waits itself: the
  kit's runner (`run_cut`, so every property and circle family) now ends
  with the review's oracle, `waits_hold_when_decided_again` (every
  waiting node marked to be planned again at rest and run to rest: the
  two trees must not change; with no operation in the journal no node
  waits for itself). The engine's `list_stuck` no longer spares a node
  by its old record alone: once per stall every waiting node decides
  again, covered or not, so a wait behind a listing stands only where
  its way passes that listing as decided now; any other wait is `Stuck`
  at the next stall. Every test passes with both (y5-core.log). The
  review's mutant `wait-any-listed` (a wait for any operation recorded on
  some listed node) is a written survivor, accepted by the lead's ruling
  for the next review to judge: with the stall's decision again and the
  kit's oracle at rest, a wrong wait delays its node's convergence by at
  most one stall (the stall decides it again, and it moves once what it
  waited for is done) and can never stay unlisted at rest (the oracle
  would see the trees change). The outcome is equal, and both checks
  guard the bound. Two scenes hold the ordinary case
  (`props::regression_a_wait_for_any_operation_is_not_covered_by_an_unrelated_listing`,
  `..._a_circle_waiting_for_a_move_is_not_covered_by_an_unrelated_listing`).
- F5, the lead's ruling: a folder the person moved into a share that
  leaves before the move is carried out stays where the person put it
  (R6: the share's folder is the person's now); its content left home,
  a removal there like any item's that left home (R1 counts it). The
  planner splits the device's picture off into the departed folder
  before anything else is asked of the node, and the delete at home no
  longer waits for a copy in a departed mount (`moved_copy_not_sent`:
  never sent; the bytes stay on the device). The review's P8 fails at
  284ffdc (y4-f5f7-before.log) and passes (y4-f5f7-after.log).
- F7, traced with the review's replay (case 154, seed 949418): a
  folder's making refused 423 `locked` was listed for the slow retry,
  and a child's removal ending marked the folder dirty: the same making
  went out again at once. An item listed for a slow-retry cause now
  sends no write to Hearth before its slow period has passed since the
  listing, or the lock's end, whatever marks it dirty meanwhile; decided
  from the listing, which is durable (a first form held the refused
  request in memory, and the rc20 family at 150,000 found 14 cases where
  a stop lost it and the making went out again). Scene
  `rc20_f7_a_locked_folder_making_waits_for_its_slow_retry` (with a
  stop after the refusal) fails at 284ffdc and passes; case 154 replays
  clean (y4-case154.log).
- F6, R13rest: `props::the_at_rest_check_catches_a_store_written_by_a_round_that_ends_idle`
  (a settled node marked dirty behind the engine's back; the round plans
  it and writes the mark away; the check must fail) kills it
  (y5-rest-mutant.log).

## 2026-12-05: the fourteenth review (origin/review-core20, a85670a): ways woken after a start and through the folder to enter (F2, F3), the round's survivors (F6)

- F2 (the lead's ruling): at a start the nodes waiting behind a listing
  of any kind are planned again (`start_recover`), since the ways that
  wake them are memory; nothing is sent for the listed item itself. An
  item listed for a lock, a full quota or a scan is not planned again at
  a start (E23), and its waiters stayed apart until the slow timer's
  hour. Scene P1 (`tests::rc20_probes`), with a lock and a start, fails
  at the merge of 284ffdc (c23-before.log). The texts at
  `Engine::watching` and the thirteenth review's entry below said every
  listed item was planned again; corrected.
- F3: a wait behind a listing watches every start of its walk (the
  folder that should leave, the folders on the way down to the folder
  to enter, and that folder) as well as the way walked
  (`Planner::watch_way`). A walk that found the listed item at once
  watched nothing, and a third device's move of the folder to enter woke
  nothing. The review's `known_stale_waits` (five cases of its search,
  on its oracle `waits_hold_when_decided_again`) fail at the merge of
  284ffdc and pass now.
- `held_where_it_is` taken out: with the ways watched, a wait stops at
  any listed node on its way. Its mutant "every listed node holds" was
  no worse anywhere and better in the review's search at 150,000 cases:
  two cases (2528, 62776) ended `Stuck` with the rule, none without
  (f6-rc20.log against mutlogs3/z4-full.log); in 2528 the folder was
  kept where it stands, listed, because Hearth has it in a folder this
  device cannot hold, so its place on the disk read as its place, and the
  folder waiting behind it was listed `Stuck`. 2528 is in the family's
  known list.
- F6: the ways' upkeep and the stall's reset have tests now:
  `Engine::stale_ways` (memory naming a node gone or no longer waiting)
  is empty at rest in O1, O2, P3 and P4; `a_stall_replan_is_reset_by_a_planned_operation`;
  and `known_mutant_cases` (six cases of the review's search: five end
  with stale waits when every listed node holds, one `Stuck` when the
  walk follows Hearth's side alone).
- Mutants (mutlogs3/z*): the start's wake (z7) is killed by P1, the
  watch of the starts (z6, z8) by `known_stale_waits`, the unwatch at a
  plan (z1) by O1, O2 and P4 (`stale_ways`), the stall's reset (z3) by
  its scene, the walk on Hearth's side alone (z5) by `known_mutant_cases`.
  The watches dropped when a node goes (`forget_node`, z2) survive every
  test and search: a waiter and the nodes of its way are planned again
  before they go, which drops their watches. Kept, as the same upkeep of
  `listed_for` is (the mutant RC27 of that record): memory that named a
  node gone would mark it dirty, which the store refuses (E20).
- The review's search is `tests::props::rc20_circles` (`sampled`, run by
  name with `HEARTH_CIRCLE_CASES`; `replay`; the two known lists in every
  run), with its own oracle until the kit's (F4) is merged. At 150,000
  cases it fails 6,963 (f6-rc20.log, z4-full.log): 6,779 with a share
  leaving (the review's F5, the engine author's), 183 the refused
  `make_folder` sent again after 423 (F7), and one (130363) with a share
  leaving in the third device's changes; none is a stale wait.

## 2026-12-05: an upload given up when its mount leaves leaves the journal once its abort is answered (the fourteenth review, blocking)

When a share left while an upload's session was open, the departure gave
the upload up (`Aborting`) and Hearth answered its abort, but the
operation never left the journal: after the answer, `step_abort` waits
for a feed round of the node's mount before settling what a finish might
have made (E74), and a mount the device no longer syncs is never read.
The step asked again at once, every step: run_to_idle never ended (the
review's P7: 20,000 steps; P5, the same with the upload already given up
before the departure). Both fail at 78a4194 (x1-p5p7-before.log) and at
e0fca72 (the review's old-aborting-2.log), so the fault is older than
the thirteenth review's change for `Aborting` operations; that change
made it no worse. Now the settle is asked only of a mount the device
syncs (`selected`); for any other, the answered abort ends the
operation (R26: an upload whose session was started leaves the journal
only by succeeding or through `Aborting`), whatever happened to its
mount. The review's scenes are kept as `tests/rc20_aborting.rs`
(x1-p5p7-after.log).

## 2026-12-05: the thirteenth review (origin/review-core19, a6a06cd): the engine author's share, and the at-rest check

F1 (the self-wake, blocking) and F2 (waits on listed items) are the
circles helper's (core-fix-circles). This entry is the rest.

- The lead's ask after F1, which no property or search had caught: the
  test kit's runner (`run_cut`, so `run_checked`, every property and
  every circle search) and both settled checks now hold an engine at
  rest for five more rounds (a step, the feed's wait, a step): nothing
  is sent but the wait, nothing is written to the store
  (`MemStore::writes_applied`), and the store's rows are as they were
  (`quiet_at_rest`). The regression
  `props::regression_at_rest_a_folder_waiting_behind_a_listed_name_writes_nothing`
  runs the review's L3 world through the runner; it fails at e0fca72
  (t1-at-rest-e0fca72.log; there by the runner's bound, the self-wake
  working at every round); it went in with the merge of the circles fix
  (c758f28) and passes there (v1-core.log). Every other test passes the new check
  at e0fca72 (t1-core.log, u3-core.log).
- F3: the twelfth review's entry read f2-begun-dropped as unreachable;
  it is not (corrected there). The review's scene B1 is kept, with its
  M1 to M3 (the merged folder edited, cut at every step, its database
  lost), as `tests/rc19_probes.rs`.
- F4: f1-staying-ignored and f6-count-all have scenes
  (`rc19_f4_an_approval_carried_by_a_staying_removal_outlives_its_mount`,
  `rc19_f4_approved_items_leaving_a_count_leave_its_number_as_it_is`);
  f3-no-dirty: the line is out (the scene written for it,
  `rc18_f3_a_child_removed_on_the_device_under_the_merged_folder_is_planned_again`,
  passes without it, and is kept): a child whose base the merge moves is
  marked to be planned again already, by the merge's own loop over the
  folder's local children or by the scan that saw it leave the folder
  or go;
  f1-aborting: a change of behaviour, not only a line taken out (for the
  next review to judge). Before, an operation in `Aborting` (an upload's
  session being aborted, a download's temp file being cleared) was taken
  as staying when its mount left, so its marks stayed in the count it
  was planned in. Now it leaves with the mount like one dropped: its
  marks come out of that count. The reason: it carries out nothing more
  (it stays in the journal only until its abort is answered), so a mark
  kept for it stood for a change that would not happen. No scene shows
  the old behaviour going wrong; the change is on the side of fewer
  marks of things not happening, which can mean one question fewer for
  a count that held such a mark.
  Mutants: u2m/out.txt.
- N4: a count a turn back leaves with no mark ends, as after a
  departure (`lowered_or_ended`, one place for both);
  `rc16_f5_a_count_left_by_an_item_counts_one_fewer` now asserts it.
- N1, N2, N5: nothing of this area to change. N3 (a removed folder made
  again empty after its child moved to a refused name) is the circles
  helper's code (`remote_child_survives`).

## 2026-12-05: the thirteenth review (origin/review-core19, a6a06cd): a wait behind a listing woken by its way (F2), the review's search as a family, N3

- F2: a node that waits behind a listed item (`Planner::wait_on_the_way`)
  waits for that item, inside its listing (E10), and is woken as well by
  a change of any node on the way before it (`Planner::take_ways`, kept
  by the engine as `watching` and `watched_by`, woken in
  `Engine::commit`; memory only: at a start every node waiting behind a
  listing is planned again, the fourteenth review's F2). The way is walked on
  whichever side each node moves (`blocker_on_either_side`), ends at the
  waiting node itself (a circle, never a wait for itself) and at a node
  already waiting inside a listing. The observation shows the nodes
  inside a listing by their wait (`Observation::inside_listings`, the
  same set the engine's `list_stuck` spares), and the guarantees count
  them as covered. Scenes O1 and O2 fail at 882cb11 (c21-o-before.log).
- A wait for any operation decided before another node's wait put its
  way inside a listing was woken by nothing (a wait record is no
  change): once per stall the nodes waiting for any operation decide
  again before anything is listed `Stuck` (`Engine::stall_replanned`,
  reset by a pass that plans an operation; the review's search, seed
  633689).
- The review's search is `tests::props::rc19_circles` (its 102 cases that
  ended `Stuck` or apart and unlisted at e0fca72, and its first 40
  loops, in every run; 2,000 sampled, 150,000 by setting). At 882cb11
  (L3 fixed) the full search had 128 failures and no loop: the review's
  6,859 loops all go with L3 (c21-rc19-head.log, 0 "no bound"). The 11
  `Stuck` cases older than the round: the way crossed sides (a folder on
  the disk behind a folder the person moved, whose move waited on Hearth
  behind a folder of a refused name), and a way passed a node already
  waiting inside a listing. Both are rules of `listed_on_the_way` above.
  The full search at this round's tree found seven more (c21-full.log,
  kept in the family's list): for a folder that should go into one
  inside it, the walk also starts at each folder on the way down to that
  folder and at it (`wait_on_the_way_into`), and a listed target holds it
  however it is listed (it is the folder that must leave, and a listed
  item stays where it is).
- Mutants of these lines (mutlogs3/): the way's wake (x1) is killed by
  `engine::tests::a_wait_behind_a_listing_is_woken_by_its_way` (every
  search passes without it: the waiters met so far are also woken by the
  read of a folder moved around them); the stall's replan (x2), the stop
  at the waiting node (x4), the stop at a node inside a listing (x5),
  the observation's cover (x6), the listed target (y1) and the starts on
  the way (y2) by the families. The walk on either side (x3, the disk's
  side alone) survives every search and the core tests: the stop at a
  node inside a listing now catches the case it was written for (seed
  370122). Kept: a way may cross sides, and the walk follows what each
  node on it waits for; written down as a survivor.
- N3 (scene S1): a child the person moved out of a folder they removed,
  to a name Hearth refuses, stays where they put it, listed; Hearth
  still holds it in the folder, so the folder stays on Hearth and is
  made again on the device, empty (3.5, F: the folder is made again
  when something in it on Hearth stays). The comment of
  `remote_child_survives` now says so. Nothing is lost either way (I1).

## 2026-12-05: circles with a name the volume cannot hold, on Windows rules (the lead's request after the thirteenth review's L3)

L3 slipped through because no search reached its shape: a name the
volume cannot hold behind a circle. Both circle families now have it:
Hearth may rename a folder, where it is, to `n<k>:` (a name Windows
cannot hold), and the searches run on a Windows volume as well as a
Linux one (on Windows, as `random_case` does, what does not converge
must be listed and nothing `Stuck`). New: `circles_deep::with_renames_sampled`
and `rc18_circles::with_renames_sampled` (each on both volumes, from
new fixed states, so the older searches draw the same cases as before),
and `sampled` of both families runs on Windows too.

One fault found (2,000 sampled on Windows, c20-next-1.log; seed 46913):
the person moves `b` into `a/p` and `c` into `a/p/q`; Hearth renames
`a/p` to `n1:`, moves `b` into `c` and `a` into `b/r`. `p` keeps its
name here, listed (R10), and syncs on where it stands. `a`, waiting for
the folders inside it to move out, met `p`'s listing on the way and,
by the twelfth review's F5 rule, waited for `p` alone; `b` and `c`
moved, `p` never changed, and `a` stayed, listed nowhere (I10). The
rule then stopped only at a listed node its listing held from a place it
should go to (`held_where_it_is`); since the fourteenth review's F3 the
waiting node is woken when the folders around it move, and the rule is
gone (see that entry).
Scene `circles_deep::a_wait_past_a_folder_listed_for_its_name_alone`
(fails at 0f52b2e: c20-old-scene.log). Full size afterwards, every
family on both volumes: 0 failures (c20-next-full.log: 150,000 each of
the two-by-three, the renames, the three-by-three, the wide and its
renames; the known lists, the one-by-two, the three-folder search).

## 2026-12-05: the twelfth review (origin/review-core18, 13acbe9): the walk's cost down a chain, circles with a folder removed, a wait behind a listed item (F2, F4, F5, N1)

The review's wide search is the core's own family
(`tests::props::rc18_circles`: the 71 cases that ended `Stuck` at
6b0b52f and 2,000 sampled in every run, the 150,000 with
`HEARTH_CIRCLE_CASES`), and its scenes C, D (with D larger, timed), H and
I are `tests::rc18_circle_scenes`. Failing first at 6b0b52f
(c18-before.log): 71 of 71, one of the 2,000, D at k = 20 (8.6 s in a
debug build), H listed `Stuck` behind `in_use`. F3's two cases (the
store refusing a batch) are the engine author's, fixed on core-fix
(f867562, merged here): in the family they are ordinary cases.

- F2: `local_move_is_sent` is kept for the pass (`Planner::sent`), as
  `local_child_survives` is: a pass changes no row before it ends. The
  question asks itself only of folders strictly below on Hearth, so the
  memory is filled bottom up and each folder is worked out once per
  pass. Figures in docs/performance.md (k = 40: 14 ms to rest).
- F4: every one of the 71 had the same cause. A folder the person
  removed asks of each child Hearth holds in it whether it stays there
  (`remote_child_survives`). A child the person had moved away was
  taken to be leaving Hearth's folder; but where the device undoes that
  move (Hearth's place wins for it, the eleventh review's rule), the
  child comes back into the folder. The folder then waited for the child
  to leave, and the child for the folder to be made again: a circle of
  waits that only the `Stuck` listing woke, and the node that waited for
  any operation in the meantime stayed listed. Such a child now stays,
  so the folder is made again on the device. One rule, all 71 (c18-fix2.log).
- F5: a node that waits for any operation to end (`move_local`'s circle
  branch, `move_remote`'s wait for a folder's move) and whose waits lead
  to a listed item waits for that item (`Planner::listed_on_the_way`):
  it is inside that listing (E10), woken when the item changes; while
  the item is listed, the waits that end at it cannot end. Scene H:
  `[(InUse, "c/m0/m3")]` alone. A listing (other than `Stuck`) also
  wakes the nodes that wait for any operation (`Engine::commit`): planned
  in the pass that listed the item, they had waited for any operation
  and were then listed `Stuck` (scene J2: a new folder with a name Hearth
  refuses, a moved folder in it, and a folder moved into that). A
  `Stuck` listing wakes nobody: it only reports nodes that wait, and
  waking them would plan them again for ever. Only a new listing wakes
  them (no row of that kind for the subject before the batch), and never
  the listed node itself: a planner's note is written again at every
  plan of its node, and a node that waited for any operation and carried
  one woke itself at every pass, for ever (the thirteenth review's L3,
  blocking: `a_noted_wait_for_any_operation_does_not_wake_itself`, fails
  at e0fca72, c19-l3-before.log). The rule's four halves each have a
  test that fails without them (`engine::tests::a_listing_wakes_those_waiting_for_any_operation_only_when_new`;
  for a listing written again also
  `two_noted_waits_for_any_operation_do_not_wake_each_other`, unbounded
  without it: mutlogs3/w6..w10-*.log). Open: a wait through a
  listed item whose way also runs past a folder that could still move
  of its own accord wakes only with the listed item (no scene of this
  was found; the searches pass).
- J (found writing F5's scenes): a move to a name Hearth refuses is not
  sent (`local_move_is_sent`): the item stays where the person put it,
  listed, and keeps its place on Hearth. A folder moved into it would go
  into itself on Hearth, so Hearth's place wins for that one; it waited
  for the move that is never sent and was listed `Stuck`.
- N1: `a` is woken 304 times under 300 downloads, as before; each wake
  now costs lookups (docs/performance.md).

## 2026-12-05: the twelfth review (origin/review-core18, 13acbe9): one rule for a departed mount's counts, a merged folder's bases, a lowered count's examples

The review's scenes A, B, E, F and G are kept as `tests/rc18_probes.rs`
(with this round's own F7 scenes), its migration scenes as
`crates/store/tests/rc18_migration.rs`, and F3's two cases as
`tests/rc18_store_constraint.rs`. F2, F4, F5 and the scenes C, D, H, I
(the circles family) are the circles helper's (branch core-fix-circles).

- F1, the lead's ruling, one rule for both directions: an operation that
  leaves the journal with a departed mount takes its marks out of the
  count it was planned in (`OpRow::counted_in`), whatever mount that is;
  one that stays, its item in another mount now, keeps its marks until
  its own turn back moves them. Every approval of the departed mount
  that no staying operation carries ends; a count left with no mark
  ends (`counts_of_a_departed_mount`). Scenes A and B fail at 6b0b52f
  (q1-before.log).
- F3 (older than this round): `Planner::merge` made a local-only folder
  and Hearth's node one and forgot the local node while its children's
  bases still named it as their folder (its own base dropped when
  Hearth moved it into another mount, where it is a new entry); the
  store refused the batch on every step. The bases move with the local
  picture now. Traced from the failing batch (p1-f3-trace.log); both
  cases fail at 6b0b52f (q1-before.log) and settle, nothing listed, the
  files of the folders neither side removed on both sides.
- F6: a count lowered (a departed mount, a turn back) names the items it
  keeps, as they are named now (`count_without`); scene E fails at
  6b0b52f.
- F7: scenes for f2-approvals-kept and f2-never-ends
  (`rc18_f7_a_departed_mount_takes_its_approvals_and_its_empty_count`,
  with two operations a pass, so that most approvals have no operation
  yet) and n5-parent (`rc18_f7_a_new_file_moved_as_it_is_between_two_tries_is_created_where_it_is`:
  without the parent check the old operation created the file in the
  folder it left and Hearth moved it after). f2-begun-dropped: this
  entry first read it as unreachable, which was wrong (the thirteenth
  review, F3): R24's window is `Swapping` and `Swapped` only, and R52's
  `Trashing` (a removal begun on the disk, waiting for the computer's
  trash) lets the engine go on reading Hearth, so a departure meets it.
  The code is right; the review's scene
  `rc19_b1_a_departure_meets_a_removal_begun_on_the_disk` holds the line.
  Mutants: q2m/out.txt.
- N2: the migration scenes pass and are kept. N3: closed. N6 (a creation
  at a mount's top): nothing to change. N1, N4, N5: the circles helper's.

## 2026-12-05: the eleventh review (origin/review-core17, 8cc9ead): a departed mount's counts, the count a change was planned in, one batch for a turn back

The review's scenes are kept as `tests/rc17_probes.rs` (as written
there, but for `rc17_f1_a_start_on_the_old_orders_state`, its N2, which
fails by design: see below). F1 (circles of folder moves three deep) is
another helper's (branch core-fix-circles), as are m10, m11, m13 and the
tenth review's g2 (F5).

- F2: a mount that leaves takes out of its mass-change counts, on both
  sides, every change not carried out (its operation leaves the journal
  with the mount; one begun on the disk finishes and stays) and every
  approval; a count left with no mark ends (`counts_of_a_departed_mount`,
  from `mount_left`). Not the whole count, as the review's direction
  read: what was carried out stays counted, since those files did go,
  and the seventh review's M3 (`rc13_m3_a_share_leaves_and_returns_mid_count`:
  45 removed, the share leaves and returns, 10 more, asked) holds a
  count across a departure; ending the counts whole failed it
  (j4-core.log). `rc17_b2_a_mount_leaving_while_its_count_waits` fails at
  ee790c3 (j2-before.log).
- F3: an operation of a counted kind keeps the mount whose count it was
  planned in (`OpRow::counted_in`, schema 19, a column of `op` with its
  migration test). A change whose item was heard in another mount leaves
  that count and no other; a mark the mount it is in now holds is of an
  older change carried out there and stays. An operation journaled
  before schema 19 is judged by the marks alone, as before.
  `rc17_b1b_a_change_counted_in_team_carried_out_back_in_home` fails at
  ee790c3 (j2-before.log).
- N4: a turned-back operation leaves the journal in the same batch that
  ends its marks (`Engine::turn_back`, `Fail::also`): no stop falls
  between them. Of the tenth review's two orders, marks first let an
  operation run in no count, and going back first left the old mark in
  the count the item had left. Scene
  `rc17_n4_a_stop_inside_the_turn_back_leaves_no_mark_in_the_count_left`
  (a cut at every write) fails at ee790c3 (j2-before.log).
- N3, the lead's ruling, in its words: a count does not run out while
  counted, unapproved changes of it wait in the journal. An approval
  ends by its quiet day even if the removals it approved still wait in
  the journal; then the question is asked again (`rc17_b3`, the seventh
  review's F2 and q2). Written in docs/core-design.md, the guard's
  point 6.
- N5: a new file renamed or moved between two tries of its creation is
  planned again from where it is, as a folder is:
  `rc17_n5_a_file_renamed_between_two_tries_is_planned_again` (two
  creations after the rename; three at ee790c3: j6-n5-m5-before.log).
- F4, m5: `rc17_m5_a_creation_whose_answer_is_lost_waits_for_the_feed`,
  with a new fault of the kit (`Fault::LoseAnswerTo`: the answer to the
  next request of a name is lost while the engine runs on) and the
  feed's reads refused three times after it, so the retry comes before
  the echo; m5 fails it (j6-m5-mutant.log). m7 and m9 are killed by the
  review's scenes, kept. Mutants of this round: j3m/out.txt (f2, f3, n4
  killed; n5's parent half survives, the name half of the same check
  holding the scene).
- N2 (the state the old order left at e14e907): not mended by the start
  sweep, as the review says; e14e907 never ran on anyone's files, so no
  store holds that state. Its scene is not kept (a test that fails by
  design).
- N1, N6: nothing to change.

## 2026-12-05: circles of folder moves three deep (the eleventh review, origin/review-core17 8cc9ead, F1, F4's m10/m11/m13, F5's g2)

The review's search (six folders `a`, `a/p`, `a/p/q`, `b`, `b/r`, `c`;
two device moves, three Hearth changes; 150,000 fixed cases) failed 357
at ee790c3: 332 listed `Stuck`, 25 a move on the disk retried for ever,
listed nowhere. The search is now the core's own family
(`tests::props::circles_deep`): the 357 cases and 2,000 sampled in every
ordinary run, the full search with `HEARTH_CIRCLE_CASES=150000`, the
review's one-by-two and the tenth review's three-folder search by name,
and a wider one (three device moves) by name.

The cause was not the disk's circle walk. Traced (seed 126285): `b`
(moved into `r` on the device) could not go there on Hearth, where `r`
is inside `b`; `remote_cycle` had it wait for `r`'s own move on Hearth,
because the device had moved `r` too. But `r`'s move is never sent:
Hearth moved `a` into `r`, so on Hearth `r` would go into itself, and
Hearth's place wins for it (3.5, C); `r` goes back into `b` on the
device, and waited there for `b` to leave it. Two waits, one on each
side, each for a move the other would never make; the disk's walk and
Hearth's walk each saw half. Parking a member under the engine's name
would not have helped: a folder parked in its own folder is still inside
the one it must leave. So the rule is made right where it was wrong:

- A move the person made that would put a folder into itself on Hearth
  waits only for a folder on the way whose own device move will be
  sent: Hearth has it where the base has it (renamed there too, the two
  moves meet and Hearth wins) and `local_move_is_sent` holds. With none
  such, the cycle stands against Hearth's tree and Hearth's place wins
  for this move too, which is undone on the device. The question asked
  of a folder is asked only of folders strictly below it on Hearth, so
  it ends. `local_move_is_sent` alone left 137 of the 357
  (cfc-fix1-scenes.log); with the rename half none (cfc-fix2-scenes.log).
- Such a wait is for any operation to end (`Wait(None)`), as
  `move_local`'s circle branch already waits: whether the folder's move
  will be sent rests on folders further down on Hearth, whose changes
  are not its own. Found by the wider search (seed 915400, one case of
  150,000; a scene of its own).
- A move on the disk whose target folder another move, carried out
  since the plan, put inside it, is planned again (`op_move_local`):
  the disk refuses it as a move into itself, which was taken as a
  passing failure and retried for ever (the review's loop had this
  shape; with the planner fixed the searches no longer reach it, so it
  has a scene of its own where a folder held open keeps the circle
  from closing: 776 tries before, none after).

The disk's circle rule is unchanged and stays as written (core-design,
"Circles of waits"): every circle the searches build is found by the
walk and broken by its lowest member that holds a name. The lead asked
for a graph over both sides' pending moves; the cases showed no circle
the walk misses once the waits it follows are true, and a second
mechanism beside the one in place would be two answers to keep in step.

The head passes: the core tests (950), clippy and fmt, the full search
(0 of 150,000), the one-by-two (0 of 79,200), the three-folder search
(0 of 97,872), the three-by-three (0 of 150,000) (fin-*.log in the
helper's .work), and the convergence properties at 20,000 cases on two
seeds. Mutants of the new lines: the `local_move_is_sent` test and the
rename test each fail the family (mutlogs/n1-, n2-circles.log), the
any-operation wait fails its scene (n4-family.log), the stale-plan guard
fails its scene (n3-scene.log).

The review's surviving mutants:

- m13 (no "Hearth places it elsewhere" in `child_on_the_way`): removed.
  A folder at its place on Hearth has its folder there on the disk too,
  `node` or one inside it, so "out of `node`" already refuses it: the
  two were one test.
- m10 (no "out of `node`"): with m13's line gone, it is the old form
  (the child on the way, m12) and fails the three-folder search (12 of
  97,872) and the tenth review's regression (mutlogs/fin-m10-search.log,
  fin-m10-core.log).
- m11 (deepest first): survives every search and the core tests
  (mutlogs/fin-m11-*.log). Either
  order frees the way (the folder chosen leaves `node` with `inside`
  below it); the order only decides which member's waits the walk
  follows. Kept shallowest first, written down as a survivor: a scene
  that tells them apart needs two folders on the way that both leave,
  only one of them in the circle and the other held for good.
- g2 (the walk takes the inner folder itself): survives every search
  and the core tests (mutlogs/fin-g2-*.log), as in the tenth review. Kept, so that the walk
  follows exactly the wait `move_local` answers for the member; a scene
  needs a circle whose member to step aside is not the one entering its
  own subfolder and a target two levels down. Written down as a
  survivor.

## 2026-12-05: the tenth review (origin/review-core16, 201a01c): point 5 across a stop, the rebuild past a let-go folder, a creation's backoff

The review's scenes are kept as `tests/rc16_probes.rs` (as written
there); this round's own as `tests/rc16_fixes.rs` and in
`tests/key_rebuild.rs`. Each fails at e14e907 or on the mutant the
review found surviving (logs in the engine author's `.work`: h4-new-before.log,
h4m/out.txt).

- F1 (point 5 across a stop): an overtaken operation goes back to the
  plan first and its marks end after (`turn_back_overtaken_approvals`).
  A stop between the two now leaves the operation out of the journal and
  its old mark standing: the plan counts the item afresh where it is,
  and an approval whose print no longer matches carries nothing; one more
  question at most. The other order left an operation in the journal in
  no count, carried out with no question. The twin, the approvals' half,
  showed a second fault under a cut: of seven overtaken uploads, those
  turned back before the stop were planned at the next start alone,
  under the line, and carried out before the rest were turned back. So
  the start (`start_recover`) turns back every overtaken operation
  together before any pass (once per start; the step of each operation
  still looks only at itself). Scenes with a cut at every write:
  `rc16_r1_a_stop_between_leaving_the_old_count_and_the_turn_back`,
  `rc16_f1_a_stop_between_ending_approvals_and_the_turn_back` (the
  reorder alone fails it: h2-f1-reorder-only.log).
- F2 (the rebuild past a let-go folder): the rebuild keeps the set of
  nodes it let go of and keys nothing below them; the store does not see
  the writes still waiting in the chunk. Scenes: the review's two (APFS)
  and `a_rebuild_letting_go_of_a_folder_keys_nothing_below_it_on_ntfs`
  (NTFS at this upgrade: `ǰ` and `J` + U+030C meet under the new key).
- F3 (a creation's backoff): a creation tried before is settled from the
  feed and, with nothing made, sent again by the same operation with its
  count of tries (`settle_creation_before_sending`); planned again only
  when the file changed or the folder moved since. 23 creates in an hour
  of 503s, as an edit (the review's `rc16_e84_a_creation_refused_503_keeps_its_backoff`).
- F4 (E82's walk half, mutant g2): a search of every circle of up to
  two folder moves on the device and three changes on Hearth over the
  three folders, two seeds (97,872 cases), found a new fault, not the
  mutant's: the person moves `a` into `b` and `b` into `c`, Hearth moves
  `c` into `a`, makes a new `c` and moves `a` (not `b`) into it; `b`
  stays in the old `c`, and the folder waited on as the one to leave,
  `b`, never moved: four nodes listed `Stuck` (12 of the cases, one shape;
  h6-walk-search-head.log, at e14e907 and at this round's code alike).
  `child_on_the_way` now gives the first folder on the way down that
  Hearth places out of the moving folder (here `a`), else the child on
  the way as before. Regression
  `props::regression_folder_moves_crossing_on_both_sides_seen_by_the_walk`
  (fails first: h6-e82-walk-before.log); the search passes every case
  (h7-walk-search-fix.log). The mutant g2 still survives the search, the
  regressions and the convergence property at 50,000 cases twice
  (h7-g2-mutant.log, h3-g2-search-*.log): with `move_local`'s own wait
  each circle is seen from the member that enters its own subfolder, and
  no scene was found where only another member's walk sees it. Written
  down as a survivor; the walk's step stays for the circle's other
  members.
- F5: scenes for g3 (`rc16_f5_a_change_carried_out_in_the_old_mount_stays_in_its_count`),
  g4 (`..._a_count_left_by_an_item_counts_one_fewer`) and g8
  (`..._a_change_in_another_count_does_not_keep_a_count_running`).
- F6: scenes for g12 (`a_rebuild_keeps_the_row_an_operation_waits_on`),
  g13 (`a_row_let_go_by_the_rebuild_never_reads_as_a_delete`: the claim
  below, on the base let go with the local picture, now has its test)
  and g14 (`a_rebuild_cut_after_its_first_chunk_leaves_no_rule_stored`:
  no rule is stored once a chunk is, so a start on any rules builds the
  keys again).
- F7 (E84's folder half): `rc16_f7_a_folder_whose_answer_was_lost_is_adopted_where_it_stands`.
- N1: the doc comments of `child_on_the_way` and `local_cycle` are each
  at their own function again.
- N2: measured (docs/performance.md).
- N3: noted; the judge is the stricter for a change begun before a heard
  move, never the more lenient. Nothing to change.
- N4: g5 (approved marks taken as left too) is equivalent where reached,
  as the review reads it; g7 as the ninth review's n15; g15 is held by
  the ignored benchmark only (crates/store/tests/budgets.rs).
- N5: the NTFS shape now has its scene (F2 above).

## 2026-12-05: a counted change belongs to the mount it is carried out in (the lead's ruling on the R1 property's case e2), and the property's open cases

The R1 property at 20,000 cases failed in 3 of 4 runs at 4d69ff4, and at
other seeds (8675309, 4242), and once on Windows (GitHub run
47515630604). A triage traced each case; fixed by its findings, each
case a named regression beside the property that fails first:

- Engine, case c (seed 71839618025794333): an approval was looked for
  under the node's present mount; after Hearth moved `d` into the share
  fourteen approved downloads ran unchecked. The mark is looked for in
  every mount (MQ12: an approved item whose place changed counts afresh).
- Engine, case e2 (seed 15525091295021556792), the lead's ruling: a
  counted change belongs to the mount the file is in when the change is
  carried out. A counted, journaled change not yet begun whose item has
  been heard in another mount leaves the old count and is counted afresh
  in the new mount's before it runs (`counted_in_a_mount_left`); the
  question, if due, is asked of the mount where the person sees the file
  go. It extends MQ12 to unapproved items and errs toward more questions,
  never fewer. Only an item its present mount does not count leaves: one
  counted there too holds this change there. A begun change finishes in
  its count, which takes the reading of its quiet day when it is carried
  out, found by the item's mark (`carried_out_for_a_count`; before, by
  the node's present mount, the scene
  `r1_a_begun_change_carried_out_after_a_move_stamps_the_count_it_was_counted_in`).
- The judge (tests/props_r1.rs), cases a2, d (seeds 777220245344631110,
  7969631988889184319): its line had no base paths; files moved one by
  one into the share and their folder after them are the share's by their
  bases. Cases a1, w1 (1603941683841435854, 21307035847832478): it ended
  a window by the quiet day while a counted change of its side waited in
  the journal (the ruling on the seventh review's F1). Case e1
  (16485337296508155119): it keyed files by path, and a file overwritten
  in `d` then removed as `Team/d/...` was two takes; files are keyed by
  node and by path (a file put back at its place is the same file).

## 2026-12-05: the ninth review (origin/review-core15, 41c08f1): R1's line by the synced places, the property's judge from the engine's bases, E84

- F3 (must fix): a file counts in a mount's line where its synced
  base's place is, walked up the synced tree to a mount's root
  (`synced_files_of`, `place_mount`), not by the mount of its base's
  parent node: a folder the web moved into a mount put all its files in
  that mount's line as soon as the move was heard. The review's scenes
  (`rc15_f3`) fail at 89f5935 (f15-f3-before.log) and pass.
- F4 (must fix), the property's judge: it knew which moves the device
  had followed by the disk, and took a followed file the person then
  removed for not followed. The judge now reads the engine's bases
  after every step (`based`), and judges each take in the window of the
  mount the engine heard the file in, its last place on Hearth
  (`last_on_hearth`); it holds a window's line at the largest seen since
  the answer (`line_max`: the line is the plan's, which the judge does
  not see). The GitHub run's case (seed 5139804819266553820) was the
  same fault: files the web moved into home and the device followed,
  then removed. Both are named regressions
  (`rc15_shrunk_r1_home_remote_side_after_a_restart`,
  `regression_r1_remote_side_after_a_web_move_and_a_restart`). The
  generator was missing the shape of the last faults: a second property
  draws web moves, removals, restarts and rests most of all
  (`r1_with_moves_removals_and_restarts`), and both draw folder moves
  across mounts (`Act::WebMoveFolder`). Its first runs found nine more
  judge faults, each kept (`regression_r1_moves_both_ways`,
  `regression_r1_folder_moves`); no engine fault among them. Not done:
  at this commit the four runs of 20,000 (f17-props-a.log to
  f17-props-d.log) still fail in three, with three new shrunk cases
  (.work/r1-open-cases.txt), not traced: a line one apart on the
  Remote or Local side after web moves, folder moves, days or an
  answer. Which side is wrong is open.
- E84 (the simulator's seed 22768; the lead's ruling): a creation kept
  across a stop as possibly sent (`start_recover`) is settled from the
  feed first, whatever the item is now, and adopted with no transfer
  when Hearth holds it (3.5's creation row): a file is no longer created
  again to be refused 409 `exists`, a folder no longer made again.
  Scenes `e84_lost_answers` (a file, a folder with a file, a move, a
  delete, each cut zero to five steps after the answer); the file and
  folder ones fail at 38307d4 (f17-e84-before.log), the move and delete
  ones pass there too.
- F7 n16 (a failed read in the guard): done after this entry (2a113d3):
  the kit's store fails the reads of the guard's marks on demand, and
  tests/rc15_guard_reads.rs holds the error path.

## 2026-12-05: the NTFS key is the simple upper case, unit by unit, of the decomposed name; the rebuild of the keys in chunks (the ninth review, F1, F2, F5, F6, F7)

The ninth review of the core fixes (origin/review-core15 41c08f1,
docs/reviews/2026-12-05-core-fixes-9.md) found the NTFS key
(`CaseRule::Upcase`) keeping apart names NTFS takes as one, so the
engine placed both for ever (I7, I10):

- F1: the key took `char::to_uppercase`, Unicode's full mapping. For
  the 27 small Greek letters with ypogegrammeni (U+1F80..1F87,
  1F90..1F97, 1FA0..1FA7, 1FB3, 1FC3, 1FF3) that is two letters (`ᾳ` to
  `ΑΙ`); Windows' table maps each to its one-letter capital (`ᾼ`).
- F2: the key upper-cased the NFC name; NTFS upper-cases the units as
  the disk holds them and normalises nothing, so `j` + U+030C and `J` +
  U+030C are one name there, while NFC composed the first to `ǰ`, which
  has no one-letter capital.

Decision: the NTFS key is the decomposed name, each character to its
simple upper case (UnicodeData.txt field 12: one character to one),
composed again. Why this form: NTFS joins names that are equal after
the table, unit by unit, as held; the engine must also join names equal
in NFC (R4: they are one on Hearth). The key has to join both relations
at once, and a key that depends only on the decomposed name does: names
one in NFC have one decomposed form, and every unit of the plane has one
key with its own upper case (`every_unit_and_its_upper_case_have_one_ntfs_key`;
its first run found `ẛ`, the long s with a dot above, upper-cased to `Ṡ`
as a unit while its decomposition keeps the long s: the unit is now
kept too, as Windows 7's table keeps it, and the pair is in the
real-disk scene).
Where composition hides a letter that has no composed capital (`ǰ`), the
key joins more, never less. So the precomposed `ǰ` beside `J` and the caron, two
names on NTFS, are one to the engine (the second listed, never synced
over the first): the safe side, accepted in the brief. Combining marks
keep themselves (the one with an upper case, U+0345, is mapped by
Windows 7's table to itself, and upper-cased it would have joined `ᾳ`
with `ΑΙ`), and so does anything beyond the Basic Multilingual Plane
(two units, which no table entry maps: Deseret's `𐐨`/`𐐀` two names).

How it is held: the standard library gives the full mapping only; the
simple one differs from it exactly for the 27 letters above
(`names::simple_upper`), checked against field 12 of every scalar value
(`simple_upper_is_field_12_of_the_named_unicode_version`, the lines of
UnicodeData.txt 18.0.0 with that field kept as published in
crates/core/data). The key is held to Windows 7's table for every unit
of the plane (`the_ntfs_key_never_keeps_apart_what_windows_7s_table_takes_as_one`;
27 kept apart at 89f5935, none now), the table kept as data
(crates/core/data/ntfs-upcase-windows-7.txt, 973 entries, the table as
ntfs-3g rebuilds it, listed by the review); the kit's NTFS compares by
it, no longer by its own copy of the key's mapping, which hid F1. Where
the key joins what Windows 7's table keeps apart (the final sigma, the
micro sign, the titlecase digraphs: the review's N2), the second name
is listed. Windows 8 and later write a later table, which nothing here
rebuilds: the real-disk letters scene asks the Windows runner's volume
(`ᾳ`/`ᾼ`, `ῳ`/`ῼ`, `j`/`J` with the caron, `ǰ`/`J` with the caron, the
sigmas, `ﬀ`/`ff`, Deseret, U+0345/U+0399, `ẛ`/`Ṡ`), each pair with what the
volume and the key are expected to say per system; a disk that answers
otherwise fails the scene and comes back for a ruling. The key's rule
name changes ("nfd simple-upcase nfc"), so every NTFS store rebuilds
its keys at the next start.

The rebuild of the stored keys (`Engine::name_keys_for_these_rules`):

- F5: where two rows of a folder meet one new key, the store's unique
  key failed the one batch at every start, for good. Now one row is kept
  by the scanner's own order (an operation in the journal, synced, NFC,
  bytes) and the others let go of their local picture and base, and of
  everything below them, deepest first: the scan lists the second
  spelling and Hearth's item comes down as new and is listed too, so
  nothing is deleted on either side. Letting go of the local picture
  alone would have read as the person's delete and removed Hearth's file
  (to its trash) while the device still holds it. Where rows exchange
  keys, they are parked first under a key no name can have.
- F6: one batch of every changed row (over 300 MB at a million files)
  is now chunks of 10,000 writes, folder by folder, each leaving the
  store consistent; the stored rule goes in the first chunk and comes
  back after the last, so a crash anywhere leaves a store the next
  start (whatever its rules) finishes. Measured in docs/performance.md.
- F7 n7: `key_rule` names the Unicode version (now through
  `key_rule_of_unicode`), tested to differ between two versions, and a
  store keyed at 17.0.0 is rebuilt.

Logs (helper's `.work`): old-1.log (89f5935 with the new tests: six
fail), new-1.log (all pass), mut-n2-n7.log (the two surviving mutants
of the review, killed), new-core2.log, new-fs3.log, new-clippy3.log,
new-fmt3.log, bench-old.log, bench-new.log, bench-new2.log,
bench-new3.log (the rebuild at a million rows).

## 2026-12-05: E82: folders moved into each other across both sides, one level deeper, break their circle (the convergence property at 20,000 cases)

Shrunk case (seed 0): the person moves `a` into `b` and `b` into `c`;
Hearth moves `c` into `a`, writes `c/f.txt` (a new folder `c`) and
moves `b` into the new `c`. By 3.5 C Hearth's places win: on the device
the old `c` goes into `a`, which is inside it through `b`; `b` goes
into the new `c`, which waits for the old `c` to leave the name. A
circle of waits: the new `c` waits for the old `c`'s name, the old `c`
for `b` to leave it, `b` for the new `c`. The planner followed a
folder that must enter one inside it by that inner folder (`a`), which
is where it belongs and waits for nothing, so the circle was never
seen, no member stepped to a parking name, and four nodes were listed
`Stuck` (I7). Older than this round: it fails at 84e1758 and 226a12e
(f9-fold-84e.log, f9-fold-old.log) and at 38307d4 (f11-e82-before.log).

Fix (`Planner::child_on_the_way`): what must leave the folder is its
own child on the way down to the inner folder (`b` here; the inner
folder itself where it is a direct child, as before), both in
`move_local`'s wait and in the circle's walk (`local_blocker`). The
circle is then seen and broken as any other on the disk's side: the
old `c` steps to its parking name, the new `c` is made, `b` goes into
it, the old `c` goes into `a`. Regression
`props::regression_folder_moves_crossing_on_both_sides`; the
convergence properties at 20,000 cases twice (f11-props-a.log,
f11-props-b.log with `PROPTEST_RNG_SEED=5150`).

## 2026-12-05: each system's name key follows its measured comparison of case (GitHub run 47503601807; the lead's ruling)

Measured on real disks (core-fix-hash d216367, the letters scene): APFS
takes `ß`, `ẞ` and `ss` as one name, `ſ` as `s`, the Kelvin sign as
`k`, and keeps `ı` and `İ` apart from `i` and `I`: Unicode's full
folding. NTFS (both drives) keeps all nine pairs apart: its upper-case
table maps one unit to one and nothing outside ASCII into it. The
engine folded every insensitive volume by simple folding: on APFS
`Straße`/`STRASSE` and `ẞ`/`ss` were two names where the volume holds
one (the unsafe direction: the second create collides, and the scene
`case_rules::on_apfs_...` never settles with the old key); on NTFS
`ſ`/`s` and `ẞ`/`ß` were one where the volume keeps two (needless
clashes).

- `VolumeRules::case: CaseRule` (`Sensitive`, `Upcase`, `Folded`)
  replaces `case_insensitive: bool` (now a method). One setting, read
  from the probe: `long_s_one_name` and `sharp_s_one_name` tell `Folded`
  (both one) from `Upcase` (both two); any other answer is refused.
  Question set 3.
- The Kelvin sign stays one name with `K` on every volume, NTFS too:
  NFC makes it `K` (Hearth holds names in NFC), the rule for every name
  one in NFC (as the Angstrom sign on NTFS). The real-disk scene exempts
  that pair from its check of the engine's key, saying so.
- The kit's volumes compare by their own readings of APFS and NTFS, not
  by the engine's key, so a scene shows where the two differ.
- Stored keys: rebuilt at a start whose rule differs from the stored one
  (`MetaKey::NameKeys`), every store before this one included (none
  stored). Not a schema step: the store cannot build keys without the
  volume's rules, which only the engine has at a start. Left with the
  old keys, a start reads a file under its new key as another item:
  the rebuild scene with the rebuild taken out lost Hearth's file
  (f10-mut-norekey2.log).
- Not measured: the rest of NTFS's table (set by the Windows version
  that formatted the volume) beyond these letters; the engine follows
  the standard library's Unicode tables for the rest.

A power cut at any of the first fifteen steps of the start that
rebuilds: the next start rebuilds where the keys are old and loses
nothing (`case_rules::a_power_cut_in_the_rebuild_of_the_keys_loses_nothing`;
with the rebuild taken out it fails, f11-mut-norekey.log). The rebuild
is one batch, one transaction of the store.

Logs: f10-before.log (the key test fails at 3547d03), f10-core2.log,
f10-mut-oldkey.log (all three scenes fail with the old key),
f10-mut-norekey2.log.

## 2026-12-05: the eighth review (origin/review-core14, 31a5f39, of 226a12e)

- F1 (blocking), the lead's ruling: a mount's line counts the files
  whose synced base is in that mount's synced tree when the plan is
  made. A file the web moved into another mount, which the device has
  not followed yet, is out of the line of the mount it left once the
  move is heard (ruling (a)) and not in the line of the mount it went to
  until the move is followed; removed meanwhile, it is in no line
  (`synced_files_of` by the base's folder). The reviewer's shrunk case is
  kept as `props_r1::rc14_shrunk_home_local_removals_web_moves_replaces_and_removals`
  (fails at 226a12e: f7-rc14-before.log, and the review's head-props.log).
  The property's judge follows the same rule (a moved file counts where
  it went once the device holds it there); its three corrections of this
  round are kept as named cases. At the new head the property passes
  20,000 cases twice, once with proptest's own seed and once with
  `PROPTEST_RNG_SEED=8812` (f8-props-20000c.log, f8-props-20000d.log).
- F2: `resume()` cannot see a folder moved back: the doc now says what
  is so: the facts are the host's measurement given to `Engine::new`, no
  call of a running engine takes new ones, and when the person moves the
  folder back the host probes again and starts a new engine
  (`PauseReason::VolumeChanged`, docs/core-design.md, the volume probe).
- F3: the changed-volume message reads without runs of spaces
  (`volume::tests::the_changed_volume_message_has_no_runs_of_spaces`,
  fails at 226a12e: f8-before.log); the pause's doc comment reflowed.
- F4: `count_waits_in_journal` passes a failed store read up instead of
  reading it as "not waiting" (by reading: the kit's store cannot fail a
  read); `op_carries_an_item` calls `op_items` instead of repeating it;
  `mass_line`'s look for forgotten nodes passes errors up too.
- F5, the mutants that survived the suite: V6 (the volume compared on a
  root that cannot be read) killed by
  `volume_probe::a_root_that_cannot_be_read_at_a_start_is_no_change_of_its_volume`
  (f8-mut-v6.log). P4 (a new file at a counted file's place taken for it
  though that file was only moved away) killed by
  `mass_guard_edges::a_new_file_at_the_place_of_a_counted_file_moved_away_is_counted`
  (f9-mut-p4.log). T1 (no hold while a turned-back download leaves the
  journal) killed by
  `mass_guard_edges::a_download_turned_back_whose_temp_file_waits_holds_the_plan`,
  its temp file's removal failing once: without the hold the question
  names 59, not 60 (f9-mut-t1.log; the turned-back download stays only
  when its temp removal fails, as only operations not yet swapped are
  turned back). C2 survives, traced: the scene
  `rc12_rulings::n5_a_circle_planned_otherwise_in_between_has_its_own_first_try_again`
  reaches it (the note of the circle's carrier kept where the head drops
  it, f9-tr2-c2.log and f9-tr2-head.log), and the first refusal of the
  circle planned anew still reads as a first one, its notes compared
  member by member against the places this circle gives (not all
  matched, though all three were noted). Written at `RefusedChange::is`
  as an untested branch; not shown equivalent. Q5, Q6 as the review says
  (N4).
- F6: docs/progress.md lists schema 18's public changes and the probe's.
- N2 is folded into the HFS+ item (below). N3 went to the helper of
  core-fix-hash with the lead's ruling (NTFS compares by its upcase
  table, per-unit simple uppercase). N5 stays as written, for the
  owner's report. N1, N6 to N9: no action (N8 is the witness's rule as
  intended; N9 an incident of the review's own runs).

## 2026-12-05: the probe tells the unit of the name limit apart (the simulator's finding on HFS+; the lead's ruling)

HFS+ keeps names decomposed and limits them to 255 UTF-16 units of that
form (Apple's TN1150). The probe's four length questions answer there
"255 ASCII kept, 256 refused, 128 two-byte refused, 255 two-byte
refused" (`é` is two units decomposed), and `VolumeRules::from_facts`
read a limit of 255 bytes: 127 times `ΐ` (U+0390, 254 bytes, 381 units
decomposed) was taken as holdable, and the volume refuses it; 86 to 255
CJK letters (over 255 bytes, under 255 units) were listed as not
holdable, and the volume holds them. The ruling: the probe tells the
unit apart instead of inferring bytes. A fifth question,
`three_byte_255` (255 times U+4E00: 765 bytes, 255 units, none
decomposing), is a fact of its own (question set 2; a record of set 1 is
compared on the facts both hold, so no stored volume reads as changed),
and `VolumeRules::max_name_nfd_utf16` holds a limit in decomposed units
(`names::nfd_utf16_len`, read by `hold_refusal` and by the kit's disk).
Scene `volume::tests::hfs_plus_a_limit_in_decomposed_units_is_not_read_as_bytes`
on the expected HFS+ facts (`volume::expected::hfs_plus`), failing first
(f6-hfs-before.log: the rules read 255 bytes); the kit has an HFS+
volume that answers the probe as its facts say, and builds its rules.

The eighth review's N2, folded in: TN1150 leaves U+2000 to U+2FFF
undecomposed, so on HFS+ the Angstrom sign and a composed `Å` are two
names while composed and decomposed `é` are one. The engine's rules fold
every form or none, so `from_facts` refuses such a volume, naming
`angstrom_one_name` (scene `volume::tests::hfs_plus_as_documented_is_refused_for_its_angstrom_answer`),
though the plan's 3.8 lists HFS+. The lead's ruling (2026-12-05): HFS+
stays refused at set-up, with the person shown the reason, until a real
HFS+ volume is measured. `from_facts` names it: forms one name and the
Angstrom sign apart is refused as HFS+ (Mac OS Extended), "not supported
yet", in words a host shows as they are. Owner item, for the owner's
report: the plan's 3.8 table lists HFS+; the plan should say HFS+ is
not supported yet.

Not yet measured: no HFS+ volume on the test machines. GitHub's macOS
runners could make one (`hdiutil create -fs HFS+`, mounted), which a
real-disk scene in `crates/fs/tests/real_disk_probe.rs` would then hold
to `expected::hfs_plus`; asked of the coordinator, not built here.

## 2026-12-05: E81: a folder the disk refused is made once the permission is back (the simulator's seeds 22248 and 22598)

A folder of Hearth's the disk would not let the engine make is listed
`denied`, as a download is. The two wakes a refused download has (a read
of the folder it acts in, E39; the slow look at the place on the disk
alone, `wake_denied_writes`, E39 and E47; R46: no request while closed,
no new timer) took files only: `denied_place` kept `Kind::File`, and a
read woke the folder's children by the local and the remote tree, of
which a mount's own folder is neither (its place is its mount's path).
So a folder made on Hearth inside a closed folder (22598) waited for the
full rescan, and a mount's folder in a closed place (22248) was never
made while nothing else read its place.

Now `denied_place` gives a folder the device does not hold its place
from Hearth's (`view::remote_place`, which puts a mount's root at its
mount's path), as for a file; a folder the device holds has no write to
wait for. The read of a folder also wakes a denied mount's folder whose
place is in it. Kept out of the mass-change guard. Tests
`tests/e81_denied_folders.rs` (fail at 77d3c00, the engine of 226a12e
for this: cfh-e81-old.log; pass after: cfh-e81-fixed.log).

## 2026-12-05: Unhashed downloads: verified by size and etag only, as the plan says (the simulator's seed 22798; the lead's ruling)

The case: an admin retyped a folder into a file on Hearth's backend, so
Hearth had no hash for it (`hash: null`); its download was altered on
the way by one byte, the same size; the engine placed it and recorded it
synced. The lead's ruling, from the plan and the contract: this is the
plan's line, not a fault, and the engine does exactly that, no more and
no less.

- The plan: docs/sync.md 4.5 item 2 (the Hearth repository, about line
  3638): a file with `hash: null` "the client verifies by size and etag
  only, and says so in its log"; R19 (line 1332): such a file is
  converged on the device's hash, the base's, and the etag and size
  recorded; when Hearth later reports the hash for that same etag, equal
  is nothing, different means the bytes on one side are wrong, and the
  file is downloaded again and verified, never uploaded over. The
  contract's section 7 (at the `CONTRACT` pin, 904d7d8) says the same.
- What the engine does: every range's answer is checked for the length
  asked, the whole size the feed announced, and the etag planned against
  (`ReadAnswer::etag`, new: the answer's `ETag`, compared with the
  `If-Match` sent). Any difference: nothing written, the read tried again
  by the ordinary backoff. The size check was there; the etag check is
  new (before, an answer for another version than asked, by a server or
  proxy that did not keep the condition, was placed:
  `r19_an_unhashed_read_answered_for_another_etag_is_not_placed` failed
  at 226a12e). The base records the hash the device computed;
  `SyncedView::checked` says `SizeAndEtagOnly` while Hearth has no hash
  (the engine has no log of its own: the observation is what a host's
  log and status show). The later hash is compared by the planner as any
  hash of Hearth's; no column of its own is needed, since the base's
  hash is always the device's own reading (for a hashed file it was also
  equal to Hearth's).
- The limit, in the owner's report: a same-size alteration on the way
  of a file Hearth has not hashed is placed and counted synced until
  Hearth's hash job reaches the file; then it is downloaded again. TLS
  makes such an alteration unlikely on the wire; a faulty proxy or disk
  on Hearth's side is what remains. The stronger option, for the owner
  to choose later: such a download is not placed (or placed and listed)
  until Hearth's hash is known, which would need the server to hash on
  read or on request (a contract change) and leaves the file missing on
  the device meanwhile.
- The simulator's checkers (I3, I4, I5 in the world and the model) still
  flag seed 22798's scene: they hold every placed content to "Hearth had
  it". They are to follow the plan's line for unhashed entries (their
  owners'), not the engine.

Tests: `tests/r19_unhashed.rs` (the 22798 scene end to end with the
later hash, the observation, the size and the etag checks). Logs in the
helper's worktree `.work/logs/`: cfh-scene-old-226a12e.log (the scene
passes at 226a12e: the engine already did R19's later compare),
cfh-read-checks-old2.log (the etag check fails at 226a12e, the size one
passes), cfh-observed-old.log (no observation of it at 226a12e: does not
compile), cfh-fixed-r19.log and the full runs named in docs/progress.md.

## 2026-12-05: the seventh review (origin/review-core13, c3ec4f0, of 6f067cd): the quiet day from what is carried out, approvals end with it, each file counted once, the sweep at an operation's step

The review's scenes are kept as `tests/rc13_probes.rs` and its two
shrunk property cases at the end of `tests/props_r1.rs`; at 6f067cd seven
fail (f5-rc13-before.log): q1, q2, l2, n5, n6 and both shrunk cases. Two
are adopted with their ends changed by the lead's rulings: n6 (the
review's N5, ruled a limit: a web edit does not reach the moved file
listed `read_only_move`, by I10, and the listing stays while it holds)
and q2 (the approval ends with its count's quiet day, so the question
may come while Hearth is still not reached; what is asked is that it
comes before any of the sixty goes). docs/core-design.md, the guard's
points 1, 5 and 6, says each rule.

- F1 (blocking), the lead's ruling: a count's quiet day runs from its
  last counted change carried out (`carried_out_for_a_count`, at every
  operation done that carries one of its items), and a count never runs
  out while an item it counts waits in the journal
  (`count_waits_in_journal`). Its second shrunk shape (home, moves, a
  day, budget 8) passes with the same change; it was the count of the
  first ending a day after its plan while its items waited.
- F2: an answer starts the answered count's reading (a count first met
  at the question gets a row); a count that ends by its quiet day sends
  back to the plan what its approvals let into the journal and is not
  begun (`end_count`), to be counted afresh. Approvals held in the
  journal do not keep the count alive; counted items do.
- F3, the lead's ruling (fixed, not a limit: the person is never shown a
  false number): a count's item is a file, known by its place (its whole
  path within the mount, NFC, as the side it was counted on names it;
  schema 18, `MassItem::place`, `Store::mass_counted_at`,
  `Write::DelMassCounted`). Keyed by the path, not by the folder's node:
  a folder above can come back as a new node too (rc13_l2 is a share's
  files removed and put back; the lead's point). A new node counted at
  the place of an item whose node is gone takes that item over, and the
  line counts it once; a node still in the tree under another name is
  another file, so a new file at its old place is new.
- F4: the sweep for overtaken approvals runs at an operation's own step
  only (it was taken out of the pass's start in this round before the
  review reached the author): 13,471,176 operation looks become 12,001 on
  the reviewer's probe (docs/performance.md). Scene that it still
  happens where needed: `rc12_c3` and `mass_guard_edges`' download part
  way.
- F5: a circle's note is of its members and the places it gives each
  (`RefusedChange::circle(member)`; the same circle refused again is one
  whose every member is noted with this circle's place), so another
  circle after a first refusal has its own first try (rc13_n5).
- F6: docs/progress.md lists the public changes (the round's entry).
- N1: the count's number is still kept beside its marks and equal to
  them on every path read; reading it from the marks is the next step if
  a path is found where they part (not changed now: no run shows one).
- N2: a waiting node keeps its approval when its print changes until it
  is planned for an operation (`approvals_ended_by`); point 4 now says so
  plainly: such an approval can carry nothing, since the operation it
  would let through is judged by its print at its own step
  (`approvals_no_longer_as_shown`) and at the count. Its one effect is in
  the line's "going" set, the safe side.
- N3: the judge's tree at a question adds paths the synced tree may not
  hold yet; it loosens the judge, never the engine. Kept, written in the
  property's text.
- N4: the generator's reach is as the review lists; the scenes of the
  shapes it does not make are kept (`rc13_probes`).
- N5 (the lead's ruling): a limit, as above.
- N6: the kit asks 191 of 200 as ruled.

The property itself, run to 20,000 cases in this round, found faults of
its own judge, each kept as a named case at the end of `props_r1.rs`
with the correction: a case's copy of the template shared the
template's durability witness (each case now has its own, seeded with
the store's pictures); a web move's source path was judged as a
removal; the tree kept from a question, from a run's start and from the
last rest (what the engine plans against); a standing question keeps
its window through a day; conflict copies are files of the line. And
one engine fault of this round's own code, found before it was pushed:
a file put back at its place was counted both as staying and as an item
that left (`regression_r1_files_put_back_are_not_also_counted_as_left`).
A run of 20,000 cases passed at 226a12e (f5-props-20000c.log, and the
end-head fend-props.log); the cases are drawn afresh at each run, and
the eighth review's run of the same head failed after 17,350 (its F1,
below): one run of 20,000 is no proof, and since then each such claim is
two runs with different seeds.

The reviewer's guard mutants not caught by the property in 2,000 cases,
each against the suite (the scenes count, as the lead allowed):
P2a is MG1 (killed by `rc12_a2`), P2b is MG2 (`rv8_mass`), P3b is MG14,
P4a is MG3 (`rc12_a1`), P5a is MG15, P5b is MG9 (`faults`), P5c is MG7,
P5d is MG8; their results are in the end-head mutant run.

## 2026-12-05: NTFS keeps two Unicode forms of a name as two files: `VolumeRules::WINDOWS` says so (the lead's ruling on the real-disk measurements)

Measured by `two_spellings_of_a_name_are_what_the_engines_rules_say`
(crates/fs/tests/real_disk_identity.rs) on GitHub's runners (run
47484141136; the ext4 column also on the test machine):

| Pair | ext4 | APFS | NTFS (D: and C:) |
| --- | --- | --- | --- |
| Angstrom sign U+212B / composed U+00C5 | two files | one name | two files |
| `été.txt` in NFC / in NFD | two files | one name | two files |
| `report.txt` / `REPORT.txt` | two files | one name | one name |
| `été.txt` / `ÉTÉ.txt` | two files | one name | one name |

NTFS compares names by code points through its upper-case table and
normalises nothing; the constant said two forms were one name there
(E40, R7's estimate). The ruling: `WINDOWS.forms_distinct = true`. With
it:

- The test kit's volume with Windows' rules compares by code points
  (`NameCompare::CodePoints`) by default, so the kit holds both forms as
  NTFS does.
- The plan's rows decide what follows: Hearth holds names in NFC and
  compares them exactly, so two files whose names are one in NFC are
  R4's case on every volume that holds both: the first synced, the
  second listed `name_clash` until the first leaves the name. The same
  holds for the Kelvin sign (U+212A, canonically `K`) against `K` and,
  case folded, `k` on NTFS, which keeps them apart (GitHub run
  47503601807): one name for sync, the second listed (the lead's
  acceptance, 2026-12-05; the letters scene exempts that pair from its
  check of the engine's key). On such a
  volume a file of Hearth's comes down beside the device's other
  spelling where the folder takes no upload (E40's rule for ext4).
- Changed expectations: E40's scene on Windows' rules moves from "holds
  one spelling" (the device keeps its file, Hearth's listed
  `name_clash`) to "holds both" (Hearth's comes down under its own
  spelling beside the device's, which is listed `read_only_create`); the
  kit's own test of the code-point volume checks the new default;
  `volume::tests::each_file_systems_facts_build_its_rules` compares the
  NTFS facts with the constant itself. The scenes of seed 21773
  (`tests/names_by_code_point.rs`) hold unchanged: they ran on a
  code-point disk already. No other scene leaned on the old value.

## 2026-12-05: the engine's rules for names are built from what the volume answers (the set-up probe, docs/sync.md 3.8; the lead's rulings)

Before: a host handed the engine one of three constants
(`VolumeRules::LINUX`, `MACOS`, `WINDOWS`), and real disks overturned two
of their assumptions (APFS moves a birth time back to a modification time
set before it; NTFS keeps two Unicode forms of a name as two files). Now
the host probes the root's volume at every start
(`hearth_sync_fs::probe`), the engine is given the facts
(`Config::volume`, a `volume::Volume`), its rules are built from them by
one function (`VolumeRules::from_facts`), and the facts are stored with
the root and compared at every start. docs/core-design.md, "The volume
probe", has what is measured and how.

- One explicit path: no fallback to a constant. A fact the rules need
  that was not measured, or answers the rules cannot describe, refuse the
  volume with the fact named (`volume::Unsupported`); the host starts no
  engine and shows the words.
- Changed facts stop the engine (`PauseReason::VolumeChanged`, each
  change named). Nothing new is adopted silently: the person moves the
  folder back, or sets the root up again (`confirm_replaced_root`, which
  means a new disk: every base dropped, R5, and the message says so).
  The lead's ruling (2) of the design note.
- A store with no facts stored (a first start, an older schema, a lost
  database) records the facts of its start. A move to another disk made
  before the first probe is not seen by this check; the root's marker
  and volume id guard that case as before. The lead's ruling (1).
- The record carries the version of the question set (`QUESTIONS`). A
  record of another set is compared on the facts both hold only: a
  question added is never a stop. The lead's addition.
- The constants stay as what tests compare built rules with and what the
  kit's volumes are set up from; each system's expected facts build its
  constant exactly (`WINDOWS` corrected by the entry above).
- Name questions the probe does not ask: the Windows device names (`CON`
  opens the console on Windows, so it is not made); `windows_names`
  refuses them whenever any Windows name is not kept as given, which can
  only list a name the volume could hold.
- Number reuse is "seen" or "not seen in 4 tries" for a file and a
  folder, never "never", and has no chance part in the record, so a
  volume gives the same record at every start.

A known product limit (the lead's ruling (3)): a volume whose rename
that refuses a taken name, or whose atomic swap, is measured as not
available does not start: the engine's guarantees for a download (I2,
I4: the old file kept under the temporary name, nothing replaced
unexamined) rest on both. Which common volumes that shuts out, by reading
of the kernels' rename code and not measured, except where said:

- Linux: an NFS mount (the NFS client takes no `renameat2` flags:
  `EINVAL`); an SMB/CIFS mount and NTFS through the ntfs3 driver and
  exFAT (each takes `RENAME_NOREPLACE` only, so no swap); FAT (vfat)
  before Linux 6.0 (the swap was added in 6.0); ext2 under the old ext2
  driver (no-replace only). ext2 mounted by the ext4 driver, as Ubuntu
  does, has both (to be measured by the CI run on its image).
- macOS: FAT, exFAT and SMB volumes, where `RENAME_SWAP` answers
  `ENOTSUP`, by reading.
- Windows: none by this rule, and that is not a proof: the swap is not
  measured there (Windows has no atomic swap of two names; no layer has
  chosen the call that stands for it), and `from_facts` lets a volume
  whose swap is not measured start, because no rule reads the fact and
  the call is the layer's. So on Windows today the guarantee of a
  download that replaces a file (the replaced file kept under the
  temporary name and examined, I2, R24) rests on a call that does not
  exist yet. Open item for the Windows file layer, before any Windows
  client runs: choose that call, prove it on NTFS, and let the probe
  measure it.

Whether the engine should later run on such volumes by another route is
the owner's question, not built now.

## 2026-12-05: R1's line after the sixth review: E80 (seed 20607), the lead's rulings on the line pinned, and the rewrite's mutants

- E80, the simulator's seed 20607 at 6f067cd: the device asked about
  "60 of 1". The person removed a folder of 60 files while offline and
  the web renamed it; the device asked, the person answered; online, the
  rename made the approved delete no longer as shown, and its 60 files
  were counted afresh, while their approved marks (a question writes
  nothing of its pass) were taken for files an approval is still
  removing and left out of the line. The line now leaves out only
  approved removals that this count does not hold afresh (`mass_line`).
  Scene `mass_guard_edges::seed_20607_a_question_never_names_more_files_than_its_line`
  (fails at 77aa78c: f3-e80-before.log). The property checks the same
  for every question it meets (a question never names more files than
  its line); its random runs have no folders and did not meet this shape.
- The lead's rulings on the line, as the code has them: (b) the line is
  the files that stay now plus the count's own that left; 99 of 400 asks
  nothing, 100 of 400 is a quarter and not above it, 101 asks
  (`tests/r1_line_rulings.rs`); (a) files moved out of the mount, once
  heard of, do not stay: the one-read form asked 191 of 200 at 6f067cd
  (f3-r1rulings-1.log), not kept as a scene; `rc12_a3b` is its read-apart
  form. E79 (the simulator's mg-1c) was the simulator's world's own fault
  (its count did not end with its quiet day); the engine asked "140 of
  149" before any went (f4-e79-replay.log).
- The rewrite's mutants: MG1 to MG5, MG7, MG9 and N5a to N6d, SM1 to SM10
  as the end-head list says. Two pieces were taken out as redundant
  (above). Three survive, with the scene written for each in
  `tests/mass_guard_edges.rs`, which passes with them too:
  - MG12 (a count's items counted already though the count ran out): an
    untested branch. A count that ran out is ended by the slow timer's
    reading of the quiet periods, which runs before planning whenever it
    is due (a start, and every `problem_retry_s`); only a pass in the
    hour between a quiet day's end and that reading that plans an item of
    the ended count again reaches it, and no scene builds that hour.
  - MG8 (the passes not held back while a turned-back download leaves
    the journal) and MG13 (an approval of a folder's delete kept by the
    files' own plans): the scenes reach the shapes and end the same with
    the mutants; what else ends them was not traced. Written down, not
    shown equivalent. (MG8 is the eighth review's T1, killed since: see
    that review below.)

## 2026-12-05: a share's folder made again empty without birth times: limit 1 when unseen, the person's when seen missing, whatever the watcher names (the outside check's nb-a-shares-folder-made-again-empty scenes; the lead's reading)

On a volume without birth times that hands numbers out again, a share's
folder (files synced) deleted by the person and made again EMPTY. The
simulator's outside check found that the engine did neither written
reading: only `mount_root_missing`, the files on Hearth, not on the
device, nothing covering them. Run in the test kit with every form of
the watcher's news (the folder above alone, the folder alone, both),
the end hung on the news, in both cases:

- Not seen in between (limit 1): news of the folder above alone took
  the folder for the mount's under its number (empty, so the rule's
  "the person emptied it") and never read it; the pictures of the files
  stood as if on the disk, nothing was sent or listed. Now a mount's
  folder known by what it holds, not by a birth time, is read whenever
  the folder above is read (`Engine::known_by_contents`), and limit 1
  holds as written whatever the news: the removals go, behind R1's
  question over the line.
- Seen missing in between (the simulator's replay had the engine list
  `mount_root_missing` before the remake): the documents give one end,
  which the lead confirmed: the folder made afterwards is the person's,
  full or empty (the ruling of 2026-12-02, point 2), `mount_root_missing`
  on the mount and `mount_place_taken` on the folder, nothing sent or
  deleted. docs/core-design.md said such a folder "needs no rule", which
  was not true of an empty one: `folder_known_here` took it for the
  mount's emptied (news of both folders: the files deleted on Hearth;
  of one: only `mount_root_missing`). Now, once the folder is read gone
  (`absent_roots`), only a known child by number and content makes a
  folder at its place the mount's again; an empty one, or one holding
  only names the mount had, is the person's. The note comes back at a
  start from the mount's listing while the folder has a base (a start
  took the folder made while it was stopped for the mount's, emptied).
  A folder found back as itself by its own read (news of the folder
  alone) is planned again and read through, as when the folder above
  finds it; before, its listing stayed for good, with and without birth
  times.

Limit 1's text stands (an empty remake between two looks cannot be told
from the folder emptied); it now says that a folder read gone in
between is the person's, and core-design.md's "seen missing" paragraph
says what is done. Scenes: `tests/mount_folder_seen_missing.rs`, seven,
each over the three forms of news: all seven fail at 84e1758
(f1-seen-before2.log). The neighbour that must not stop (the folder put
back whole, with and without birth times) is one of them.

## 2026-12-05: the sixth review (origin/review-core12, 60757ab): the mass-change guard computed from the store at every pass; the lead's rulings on R1's line, N5, N6 and the fifth review's N7

The review's 19 scenes are kept as `tests/rc12_probes.rs` (the count's
row has no `total` since schema 16, so three of their print lines name
the count alone). At 84e1758 six fail: `rc12_a1`, `a2`, `a3`, `a3b`,
`a4`, `c3` (f2-rc12-before.log in the engine author's `.work/`).

The lead asked for one change, not five patches: four rounds of review
had each found a number or a mark of the guard that outlived what it
stood for. The guard's invariants are written first, in
docs/core-design.md ("The guards around a pass", the mass-change guard,
points 1 to 6), and the code computes from the store at every pass:

- F1 (blocking): the line is read at every pass that counts a change
  into a count over the absolute threshold (`mass_line`): the mount's synced files that are to stay, and the
  count's own items that left the mount. The kept denominator is gone,
  from the code and from the store (schema 16 drops the column;
  `MassCountRow::total` is removed).
- F4, the lead's ruling of 2026-12-05 on R1's denominator: the files an
  approval carries for a removal not yet carried out are not among
  those that stay; they leave the line at once. To go into the plan's
  R1 at the merge.
- F2: an approval carries an item while the plan holds that change with
  the print shown, and no longer (`approvals_ended_by`): the plan
  decides it clean or decides another operation, and the approval ends
  in that pass. A node that waits, is listed or is not decidable keeps
  it (ended there, an item that waits would be asked about, approved
  and asked about again with no end; the lead accepted this), and loses
  it when its print changes or its count ends. The answer is taken at
  the start of the pass, before anything is planned, so that pass's
  decisions end what went away. (A first form also ended at the answer
  the approval of an item neither dirty nor in the journal: mutant MG10
  survived the suite, and by reading it changes nothing, since such an
  item's change was carried out and its print with it; the code is
  gone.)
- F3: the print holds the entry's etag (a file whose hash Hearth does
  not know has no other mark of its content there).
- F5: every operation in the journal that has not begun and whose
  approved change is no longer as shown is turned back together
  (`turn_back_overtaken_approvals`), at the step of the first one
  found, and no pass plans while one of them is still leaving the
  journal (a download's temp file). (A first form swept at the start of
  each pass as well: mutants MG6 and MG7 each survived because the
  other place covered it; the sweep at the pass is gone.) The count ahead is no
  longer a flag kept per burst: a cut pass whose plan holds a counted
  change of an item no count holds plans the rest of the dirty nodes
  (`holds_a_change_no_count_holds`). The flag, set for one burst, hid
  the next one that came while operations were in the journal.

The property the lead asked for, seeded by the review's `rc12_a5`:
`tests/props_r1.rs`, `r1_never_more_than_the_line_between_two_answers`,
R1 judged from the disk and Hearth alone over random runs of two mounts
(removals, replaces, restores, moves between the mounts, the person's
removals and edits, partial runs, answers taken, late or never, stops,
Hearth not reached for hours with approved changes waiting, days
passing, budgets of 1000, 8 and 3 operations). Its absolute
threshold is lowered to 6 for mounts of 48 and 12 files (the rule is the
same; with the recommended 50 a case needed mounts of hundreds of files
and took seconds), and every case starts from one synced world copied
per thread. Its judge sees only the disk and Hearth: a file (by path)
whose content left a side in an engine step was taken there; the line is
the quarter of every path of the mount on either side now and at the
engine's last rest (a file removed on both sides is still in the synced
tree until the engine plans it), plus what the window took that left;
after an answer the window allows what it showed and what the answer
before it still carries; a quiet day ends a window; files the web moved
between the mounts are judged once the engine rests. Its shrunk cases
are kept as named tests; both were the judge's (the quiet day; the tree
at a question), not the engine's. At 84e1758 it fails in its first
2,000 cases (f2-r1prop-old-2000b.log: 8 and 9 files taken over the
line); at the new head 2,000 cases pass (f2-r1prop-2000g.log, and the
end-head runs).

The lead's rulings on the notes, built:

- N5: a circle refused 403 against the rights held gets what a single
  move gets: one read of the mounts, the circle sent once more, R18 on
  a second refusal (no second read). The note of a circle is of its
  kind alone (`RefusedChange::circle`, on every member), since the
  member it is journaled on may change when it is planned again; it is
  written when the circle's operation leaves the journal
  (`Engine::circle_refused_first`), since leaving the journal ends an
  operation node's notes. `tests/rc12_rulings.rs`: two scenes, both
  fail at 84e1758 (f2-rulings-before.log).
- N6: an undo by R18 never moves a person's new item aside. Where the
  old name is held by an item the person made there (on the device
  only, never synced), the moved item stays where they put it, listed
  `read_only_move` and planned again when that item changes
  (`Planner::undo_move`), and the person's item is listed for the name
  Hearth keeps, untouched (`check_remote_target`). Two scenes in the
  same file, both fail at 84e1758.
- N1: the table of node-keyed notes below now says every one and only
  the ends the code has.

The review's other notes: N2 (two ends of a refusal's note say the same
thing; R16's exception by reading): kept as two, each the other's net;
not changed. N3, N4: the mutants as the review lists them; X2's comment
is now true (an item of a database older than schema 14 is left
counted). N7 (the answer to a count that ran out ends its approvals
with it): kept; it is point 6 of the invariants. N8: the store's
comment on `Write::ApproveMassItem` says every end it has. N9: the
property runs keep the random cases; a fixed list beside them is for
the lead. N10: no action.

### The engine's memory keyed by node, every note, with the ends the code has

| note | what it says | ends |
| --- | --- | --- |
| `refused_against_held_rights` | a write, move or circle refused 403 though the rights held allow it | its change done or gone from the plan, a rights change, a mount's past dropped (R22), the node forgotten |
| `refused_moves` | a move the person made that Hearth refused for rights (R18 undoes it) | undone or done (a local move done), the item off the place given, a rights change, a mount's past dropped, the node forgotten |
| `refused` | a refusal's hold of one request (`same_request`) | the operation done; a mount's past dropped; the node forgotten |
| `lock_ends` | Hearth's lock of the file, until when | its own time (one plan of the node); a mount's past dropped; the node forgotten. Not the operation done: a write that went through before the lock's end leaves one plan of a clean node then |
| `mismatches` | transfers whose bytes did not hash, by Hearth's etag | the transfer verified; a mount's past dropped; the node forgotten |
| `swap_refused` | a circle's member to step aside first | the circle done; a mount's past dropped; the node forgotten. It only chooses the order |
| `split_deletes` | a split's deletes on Hearth, until read | the mount's next feed read; the node forgotten |
| `split_off` | a removal may unlink where a current file on Hearth holds the content | the node forgotten (checked at the removal, so an old note removes nothing Hearth does not hold) |
| `clash_not_decided`, `blocked_on`, `listed_for`, `with_problem` | a listing's own bookkeeping | decided afresh at each plan of the node; the node forgotten |
| `in_use`, `hash_tries`, `changed_again`, `held_up_outside` | counts of what the disk or the outside did to the file | its operation done or the file read changed; none decides a request to Hearth |
| the scanner's: `scan_queue`, `missing`, `hash_queue`, `unread`, `refused_reads`, `absent_roots`, `ignored`, `ignored_names` | facts about the disk | each read; none decides a request to Hearth |

By operation, each ending with its operation: `runtime`,
`swap_refusal`, `after_abort`, `awaiting_echo`, `aborts_answered`,
`turned_back`. Transient, within one step: `circle_refused_first`.

### Known, not changed (the lead's rulings)

- The fifth review's N7: a person's delete of a file that the web moved
  into a share without the right to delete is carried out when the
  share later gives the right, an unbounded time after it was made; on
  a share without a trash the file is then gone from both sides. Ruled
  by the lead as the table's row (the delete stands while the person's
  removal stands, and is sent when the rights allow it).

## 2026-12-05: a second spelling waits only while its holder holds the name (the simulator's seed 21773)

The scene: a device on FAT (the simulator's FAT and NTFS disks keep names
by code point, with an upper-case table for case and no normalisation:
docs/sync.md 3.8), given `VolumeRules::WINDOWS`, under which two Unicode
forms of one name are one name. The person makes the Angstrom sign's
`Ångström` (U+212B) and the composed one (U+00C5) in one folder. The disk
keeps both; the engine syncs one and lists the other `name_clash` by its
path (`scan_folder`: a second spelling gets no node). Hearth then renames
the one that went up; the engine follows on the disk; the name is free
in the folder, and the second spelling stayed listed for good and never
went up (I7, I10).

Root cause: a listing by path is decided only by a read of its folder,
because the item has no node and so no row of its own that wakes the
planner. The person's own move or removal of the holder is a change the
watcher reports in that folder, and the folder is read. The engine's own
(a `MoveLocal`, `DeleteLocal`, `RemoveLocalFolder` that follows Hearth)
is not reported, and nothing asked for the read. Now `op_done` asks for
it: when an operation's batch takes its node off its (folder, name key),
and that folder holds a `name_clash` listed by path whose name has the
same key, the folder is queued for a read
(`Engine::name_freed_for_a_waiting_spelling`). The read decides the clash
afresh: the next spelling takes the name and goes up, and with three
spellings the third waits for that one. It costs one listing of one
folder, only when such a listing is there.

The previous scene of this seed (`unconverged::seed_21773_...`) used
Linux's rules with Windows' names, and a full scan after the move, which
hid the stale listing; the test kit could not build the seed's real
combination, because its case-insensitive volume compared by the
engine's key and so merged the two spellings. It now has a volume that
compares by code points (`testkit::fs::NameCompare::CodePoints`), and
`tests/names_by_code_point.rs` holds the seed and its neighbours, each
with the holder renamed within the folder, moved out to a name Windows
refuses (the seed's "time 10:30", listed `other_name` there), and
deleted: two spellings; the same with a restart of the engine between
the clash and the leaving; three spellings, which go up one by one; NFC
against NFD of `été.txt`. All four fail at 84e1758 (before-fix-final.log
in this branch's `.work`) and pass with the fix (after-fix-3.log); the
core package, the fs crate, clippy and fmt at the head: p1b-*.log.
Mutants of the fix: `.work/mut/OUT.txt`.

## 2026-12-05: the fifth review (origin/review-core11, 23df50a): three must-fix items, the notes of a refused change, and the mutants told by nothing

Each fix with the review's scene failing first (the review's scenes are
kept as `tests/rc11_probes.rs`; at 57b151c `rc11_b3`, `rc11_c2` and
`rc11_c4` fail: e7-rc11-before.log).

F1 (R1, a regression of 32ec6d9). An answer to a question of a count
whose quiet period had run out was not taken: the answered row went
back with the ended count's stamp, and the count after it set the
approvals aside and asked again after every answer until the slow
timer read. The ended count now ends first, in the batch before the
approvals, and the answered count starts as a new one
(`approve_what_was_shown`).

F2 and F3 (R18, R46, the lead's ruling of 2026-12-05), one rule: a note
of a refused change belongs to one pending change of one node
(`RefusedChange`: its kind and where it puts the node) and ends with it:
the change done; planned clean or for another step (withdrawn by the
person, overtaken); for a move the person made, the item no longer at
the place they gave it; and any mounts answer that changes a mount's
rights. It never speaks for a later change. The notes of this kind, the
engine's memory keyed by node, each with its end:

| note | what it says | ends |
| --- | --- | --- |
| `refused_against_held_rights` | a write or move refused 403 though the rights held allow it | the change done or gone from the plan (this entry), a rights change, a mount's past dropped (R22), the node forgotten |
| `refused_moves` | a move the person made that Hearth refused for rights (R18 undoes it) | undone or done, the item off the place given (this entry), a rights change (this entry), a mount's past dropped, the node forgotten |
| `refused` | a refusal's hold of one request (`same_request`) | already of that request only: a different request is not held by it; the operation done; a mount's past dropped |
| `lock_ends` | Hearth's lock of the file, until when | a fact about the file, not about a change: a later change of a locked file waits for the same lock; the operation done; a mount's past dropped |
| `mismatches` | transfers whose bytes did not hash, by Hearth's etag | already of one content (the etag); the transfer verified; a mount's past dropped |
| `swap_refused` | a circle's member to step aside first | the circle done or dropped; a mount's past dropped |
| `in_use`, `hash_tries`, `changed_again`, `held_up_outside` | counts of what the disk or the outside did to the file | each ends with its operation done or the file read changed; none decides a request to Hearth |

Found beside them, by the scene written for the review's mutant X4: the
items of a count removed before the question (their nodes forgotten)
were left unapproved by the answer and stayed the count's own, so the
next crossing's denominator counted them among the mount's files: 190
of 740 files went with no question, judged against 800. They are
approved with the rest (node numbers are never given again; the mark
carries nothing and ends with the count). Scene
`rv8_mass::after_an_answer_the_line_is_a_quarter_of_the_files_at_the_next_crossing`
(fails before: e7-x4.log); it also kills X4 (as X4r). The review's X1
(approve a shown item whose node is gone) is now the rule.

The lead's ruling on seed 20619's replay (MQ12 binds a device by what
it has heard): a step carried out before the news of the change reached
the device goes under the approval; after it, the item counts afresh.
Pinned by `rv8_mass::seed_20619_steps_before_the_news_go_under_the_approval_and_those_after_count_afresh`.

The notes:

- N3, mutants told by nothing, each with its reason (by reading, unless
  a run is named): PR1 (the entry's id in the print): a node's Hearth
  id changes only by a resync, which compares by content and keeps both
  where they differ, so no counted replace or removal is planned on a
  changed id with the rest equal. P6 (the look also once the step has
  begun): a begun step is not turned back by design (part of it is on
  the disk or on Hearth); no scene changes a place mid-transfer. P7 (an
  item carried for another kind counts as changed at the look):
  equivalent: an operation of another kind was planned after its plan
  counted the item afresh, which replaced the mark with an unapproved
  one, so the look finds no approval. X2 (`count: 0` for the answered
  count): equivalent since F1: nothing is counted while a question
  stands, the question showed every unapproved mark of its count, and
  an ended count now ends first. X5 (the ended count's marks shown and
  approved): an ended count's marks are of changes already carried out
  or planned since; approved with their present print they carry only a
  change identical to the present state, none. Y4 (the read of the
  mounts after a move refusal the held rights explain): no end differs:
  the held rights already decide the undo, and any change of them is
  reported by the feed. Z1 and Z2 (two of the clash branch's
  conditions): an item on the device has its R42 listing from
  `remote_place` before this branch; an item without a base gets
  Hearth's own place, which a second item where Hearth has it cannot
  hold (two entries of one name). W1 and W2 (a download's look counting
  its own bytes; the memory store ignoring `except`): equivalent:
  `no_room_for` runs only at a download's `Planned` step, before its
  transfer is `Transferring`, so its own bytes are never among those
  counted. X4: killed (above). X8, X8b: the token changes nothing a test
  sees, as the review says; it stays, as the question's name.
- N5 (an approved change that goes away keeps its mark until its node
  is forgotten or the count ends): decided as the review states: the
  same change of the same file to the same content at the same place is
  exactly what was shown and approved.
- N7 (a delete carried out when it became allowed, an unbounded time
  after the person made it): ruled by the lead as the table's row;
  known, not changed (the entry of the sixth review, above).
- N8: the answering loop of `faults::approve_until_settled` is bounded.
- N4: docs/performance.md, the cost by reading.
- N1: the progress entry names the four mutants that did not apply
  (RR5, MA1 to MA3) and what replaced them, and is written after its
  runs.

## 2026-12-05: an approval carries each item only as the question showed it (MQ12; the simulator's seed 20619; the lead's ruling)

A confirmation approves exactly the plan shown: each item only while
its entry, its contents and its place are as the question showed them.
Changed since by Hearth or a person, a move of a folder above it
included, it is a new decision and counts afresh.

Built on the item approval of the entry below (must fix 2): the
question keeps, with each item, a print of it (`mass_print`: its entry
on Hearth, its contents on both sides, its folder and name on the
device, its whole path on Hearth). The answer writes each item as
approved with that print (`Write::ApproveMassItem`, which replaces the
approval of a whole count). The count skips an approved item only for
the same kind of change and the same print; and before an operation of
a counted kind has changed anything (a download until its swap, the
others before their first step), an item whose print changed has its
approval withdrawn and is planned again (`approvals_no_longer_as_shown`),
so what is planned is counted afresh. The device's own place is its
folder and name, not its whole path: the engine's own move of a folder
above it, following Hearth's, is told by Hearth's path, and is no new
decision; a whole local path read every following move as one and
asked about the same plan again. The print is stored: schema 15 adds
`mass_counted.shown` (an approval of an earlier version has none and is
counted afresh at its next plan; in doubt, the guard asks).

Scenes, tests/rv8_mass.rs:
`seed_20619_an_approval_does_not_carry_items_whose_place_changed_since_the_question`
(the move before the answer's pass; fails on 6947237 and on 0626390:
e6-20619-before-6947237.log, e6-20619-before-0626390.log) and
`seed_20619_replaces_journaled_by_the_answer_are_counted_afresh_when_their_folder_moves`
(the move after the answer's pass has journaled the replaces). The
store: `a_version_14_database_migrates_with_its_approved_items_unprinted`.

Not closed: the simulator's own run of seed 20619, replayed with this
engine in a scratch copy of sim-final (d0bb18a, its two store adapters
changed to the new trait), still fails 3.11 (e6-20619-sim.log). By its
trace the device read no changes from Hearth between its question
(t1549) and t2329, the move having been made at t1555, and carried out
48 of the 51 approved replaces in that time, as shown, at the place it
knew; the last three came after it read the move and were counted
afresh. The engine learns of Hearth's moves by the feed; whether an
approved replace must ask Hearth for news before it goes is for the
lead (sent).

## 2026-12-05: the fourth review's notes N3 to N5

N4 (`held_up_outside`). The mark that the outside did not take a step
stayed when a later try went through, until the next read found the
file changed, and that save was then not counted toward
`still_changing`. A done operation now takes it out
(`op_done`). Scene `rv9::rv9_n4_a_held_up_step_that_went_through_leaves_the_count_as_it_was`:
listed after 5 saves instead of 4 before (e6-n4-before.log), the same
count as a file never held up after (e6-n4-after.log).

N5 (`check_space`). The space timer measured the room without the
bytes the downloads under way still have to write, which a download's
own look (`no_room_for`) counts: an item a running download kept out
was ended at every period and listed again by its download's look (the
disk measured twice a period, the listing written anew each time). The
timer now takes those bytes off too. To ask for all of them,
`Store::transfer_bytes_left` takes `except: Option<OpId>` (a public
trait of the core: both stores and the conformance check changed with
it). Scene `rv9::rv9_n5_the_space_timer_counts_the_bytes_promised_to_downloads_under_way`:
"measured once a period: 10 in 5" before (e6-n5-before.log), passes
after (e6-n5-after.log); the store package at 200 seeds passes
(e6-n5-store.log).

N3, the review's surviving mutants:

- M12 and M22, M33 are this author's SD3, NB4 and NB2: killed (the
  entry "The survivors at 6947237").
- M14 (the `other_name` note of `place_with_no_place_here` dropped).
  In a share without the right to delete the item's own listing
  (`read_only`, the delete that cannot go) stands over the note while
  it waits, so no scene of that shape tells; in home, where Hearth's
  edit wins over the person's delete, the note is the only listing.
  Killed (as RC14) by
  `unconverged::seed_21045_a_file_coming_back_is_listed_with_hearths_name_while_it_waits`.
- M27 (`forget_node` leaves the records of the nodes listed against a
  forgotten holder) and M28 (`list_against` without `unlist`): both
  survive the whole suite (RC27, RC28). Neither changes an end: the
  holder's removal wakes every node listed against it in the batch
  that removes it (`commit`, `listed_for`), and each such node, planned
  in the next pass, has its record taken out and written anew
  (`plan_pass`); a stale reverse entry (M28) costs a node one more plan
  when its old holder changes. What they can change is the reason a
  third item's listing gives for one pass. No scene was built for that;
  they are written down, not shown equivalent.

## 2026-12-05: the fourth review (origin/review-core10): three must-fix items and the lead's ruling on R18 and R46

Each fix with a scene that fails on the code before it (logs in the
engine author's `.work`, e6-*). The review's own scenes are kept as
`tests/rc10_probes.rs`.

Must fix 1 (R22). The note that a write was refused for rights the
device holds (`refused_against_held_rights`) is a fact about Hearth's
rights, and outlived `epoch`, `ahead` and `invalid`: the first refusal
after a restore counted as the second, and the item stayed listed
`read_only` and unsent for good with every right given.
`drop_held_of_mount` drops it with the rest. Scenes:
`rights_refused::a_refusal_against_held_rights_is_forgotten_at_a_restore`,
`..._at_a_cursor_ahead`, `..._at_an_invalid_cursor` (all three fail
before: e6-mf1-before.log; pass: e6-mf1-after.log), and the review's
`rc10_a1`. The other memory added since 25b7cf4, looked at for the
same mistake: `old_places` (the engine's own renames on the disk),
`listed_for` (who is listed against whom, decided again when each node
is planned, and a resync marks every node of the mount dirty),
`mount_roots` (dropped at every batch that writes a mount) and
`held_up_outside` (that the outside did not take a step: it changes
only what a later save counts for `still_changing`, never a request;
dropped by the next read that finds the file changed). None is a fact
of Hearth that a decision about Hearth uses after a resync.

Must fix 2 and N1 (R1). The pass after the person's answer took the
answer for whatever plan it held, judged by the counts per mount and
side, and set those counts to nothing: the files shown put back and as
many others changed before that pass went with no question, and so
did a different plan of the same size (the token named only the
counts). Now the question keeps the items it counted
(`ShownMassChange`); the answer approves exactly those, the counts it
named start afresh, and anything planned beyond them is counted from
there, and asked about over the line (`approve_what_was_shown`). The
token names the items too. Seed 21253's case (the plan shrank before
the pass after the answer) holds: the items still planned are among
those shown. A test that wanted a grown plan asked about as a whole
(`an_approval_is_not_taken_for_a_count_that_names_more_than_was_shown`)
is rewritten to the lead's rule: the nineteen not shown run on, and the
count goes on from them
(`an_approval_covers_the_items_shown_and_what_was_planned_beyond_them_counts_on`,
fails before: e6-mf2-rv8-before.log). The review's `rc10_a2` scenes
fail before (e6-rc10-old.log) and pass (e6-mf2-after.log).
`MassChangeView::token` is public: its meaning changed (it names the
items), its type did not.

Must fix 3 (I10). A file that must come back under the name it had
(seed 21045's rule), where another item holds that name exactly and
Hearth has that item there too, waited for the holder for good and was
listed `Stuck`, the engine's fault word. The holder has nowhere to go:
the item is a name another item holds (R42), listed `name_clash`
against it and planned again when it changes or goes; the entry stays
on Hearth (`Planner::check_local_target`). The executor's look needs
nothing more: the steps that make an item at a new name look at the
disk and the store first (`name_taken_locally`); a check added there
was told by no scene and is not kept. Scenes: the review's `rc10_a3`
(a file and a folder holding the name) and
`unconverged::seed_21045_a_file_whose_old_name_is_taken_after_the_plan_is_listed_as_a_name_clash`
(the name taken after the plan); both fail before
(e6-mf3-n2-before.log).

The lead's ruling of 2026-12-05 on R18 and R46 (the review's N2). A
move or rename the person made, refused 403 `no_permission` though the
rights the device holds allow it, has not shown that the rights
changed until the mounts are read: R18 speaks of a refusal "after the
rights changed". So it follows the rule of a write: the mounts are read
once and the move planned again on the answer. Rights confirmed gone:
R18 as written (undone, or listed `read_only_move` where the item
cannot go back). Rights allow it: sent again, once. A second 403
against rights just confirmed: undone by R18, with no further request
and no timer (R46). A refusal the held rights already explain is
undone at once, as before (`op_move_remote`). Scenes in
tests/rights_refused.rs: sent again after one read
(`a_rename_refused_against_the_rights_held_is_sent_again_after_one_read_of_the_mounts`),
refused again and undone (`a_rename_refused_again_against_rights_just_confirmed_is_undone`),
both failing before; rights truly gone, undone after the read (a
neighbour that passed before); and the review's `rc10_a5`. The older
`rulings::r18_a_late_refusal_undoes_the_move` injected a refusal with
the rights unchanged on Hearth; it now takes the rights away on Hearth,
which is what it describes.

## 2026-12-05: the survivors at 6947237 (MH5, MH9, RR10, SD3, SD4; HB1 and SP3 of the round before; NB2 and NB4 again)

Each mutant of the list that survived the whole core library suite at
6947237 is now killed by a scene that fails with it applied and passes
without, or is shown equivalent by a run. Logs in the engine author's
`.work` (e6-*).

- RR10 (the rights a rename on Hearth needs, judged by the right to
  read alone). Killed by
  `rights_refused::a_refused_rename_the_held_rights_explain_reads_no_mounts`:
  a conflict copy's rename on Hearth (R11) planned, the share losing
  the right to delete, or to create, before the step; the rename is
  refused and the held rights explain it, so no mounts are read. With
  the mutant the mounts were read a second time. A move the person made
  never reaches this test (`op_move_remote` answers its own 403).
- SD3 and SD4 (either half of the executor's test that lets a step
  bring an item back under its old name). A file's download cannot
  tell them: Hearth's rename gives the file a new etag, and the etag
  check before the step plans it again first. A folder has no etag.
  Killed by two scenes of seed 21045's shape for an empty folder
  renamed on Hearth between the plan that brings it back and the step:
  `unconverged::seed_21045_a_folder_whose_return_was_planned_under_its_old_name_takes_hearths_new_name`
  (SD3 made it at its old name and moved it after) and
  `..._under_hearths_name_comes_back_under_its_old_name` (SD4 made it
  at a name it never had here and Hearth no longer gives).
- SP3. The mutant of the round before (a start's space timer set
  whatever waits) survived because that is the right rule: the commit
  that followed made the timer due at every start. Its other half, that
  the first look with nothing listed asks the disk nothing, had no
  scene; SP3 now removes that look (`check_space`), and
  `rv9::rv9_a_start_with_nothing_listed_for_space_does_not_measure_the_disk`
  kills it.
- NB2 and NB4 (the engine's read of a folder known by its number
  alone, after its step aside, and after a move where one reading has
  no birth time) were killed when they were written and survived the
  whole list at 20b187c: the scenes gave the watcher's late news under
  the folder's old path, which the engine follows since `moved`, so
  that read and the redirect each ended the scene alone. Two scenes of
  tests/nb_folder_acts.rs now run also with news of the folder above
  only (a watcher that sees nothing made in a new folder before it
  watches it); the folder made again is then named by no news, and
  only the engine's own read looks inside. Both mutants are killed
  there.
- HB1 (the planner's branch of 5652339). Handled in the third round:
  the branch was removed, since no scene needed it (entry below).
- MH5, equivalent. It forgets also the moves made while the finished
  full scan ran. The engine renames a folder only in an operation's
  step (`note_folder_moved_by_the_engine` has two callers, both in the
  executor's rename steps). A running engine takes an operation
  (`op_work`) only after `scan_work` found the scan queue empty in the
  same step, which ends the running full scan first; R24's window runs
  only downloads and local removals, which rename no folder, and it is
  the only operation a start's stages run (`start_window`). So no
  rename is
  ever recorded while a full scan runs, and `>=` and `>` keep the same
  moves. The run: a probe that panics when a folder rename is recorded
  while a full scan runs, over the whole core library (749 tests) and
  the properties at PROPTEST_CASES=20000: never hit
  (e6-mh5-probe-core.log, e6-mh5-probe-props.log).
- MH9, equivalent. Its old text (a return for a path with no keys) is
  no longer in the code; at this head MH9 removes the early return of
  `places_now_of_a_hint` for an empty list of moves. The walk after it
  asks `one_move_on`, whose loop over that empty list finds nothing,
  so the answer is the same empty list: the return is speed only, for
  every hint of a run in which the engine moved no folder. It survives
  the whole suite (e6mut-MH9.log), as it must.

## 2026-12-05: a write refused for rights the device holds has the mounts read again, once (the simulator's scenes races/rights-edit-6-back to -8-back; the lead's ruling; R46 as written)

A share turns read-only on Hearth while a device's upload is under
way; the upload's finish is refused 403 `no_permission`; the share
turns writable again before the device has read the mounts. The
device listed the file `read_only` (true by the refusal) and, 7,300 s
later, had sent nothing more: the edit stayed unsent with the share
writable. R46 leaves an item refused for rights to "a change that the
feed or the disk reports", and never to the slow timer. The feed
cannot report this change: the device learned of the lost right only
by the 403, never by a mounts answer, so when the right is back the
mounts tag is the one it holds and nothing is ever told.

The rule, with R46 unchanged: a 403 `no_permission` on a write that
the rights the device HOLDS allow contradicts the mounts it holds. The
mounts are read again, one request for that refusal (not a poll), and
the item is planned again on the answer
(`Engine::refused_against_held_rights`, `held_rights_allow`,
`fail_op`):

- Hearth still gives no right: the answer says so, the plan lists the
  item by the rights now held, and the feed reports their return (the
  tag differs then).
- Hearth gives the right (the same rights as held): the write goes
  once more.
- A second 403 for the same item while nothing changed the rights
  since: a server that contradicts itself (its mounts say yes, its
  write says no). Known and not retried: the item is listed
  `read_only` and left to a change of the item or of the mounts. No
  timer, no further request (three slow periods pass with none). A
  later change of the item is tried once, with no read of the mounts.
- A 403 the held rights already explain (a mounts answer took the
  right away between the plan and the step): no mounts are read.
- The note of a node ends with its next operation that is done, and
  all notes end when a mounts answer changes a mount's rights. In
  memory: after a start a listed item is planned again, which costs
  one write and, if refused, one read of the mounts.

The right a write needs: to replace content, update; to make a file
or folder, create; to delete, delete; to move or rename, delete and
create. A move the person made keeps its own answer to 403 (undone on
the device, the mounts read: R18, `op_move_remote`).

Every listing kind, and what has its item tried or decided again
(besides a start, which plans every listed item again but those of
R46's slow retry):

| listing | where it comes from | what ends or retries it |
| --- | --- | --- |
| `locked`, `quota`, `scan_unavailable` | Hearth's refusal of a write (423, 507, 503) | the slow timer, one write per period counted from the refusal (R46); a lock once more at its `until`; a change of the item |
| `read_only` by a refusal (403 `no_permission`) | Hearth's refusal of a write the held rights allowed | the mounts read it causes, once; then a change of the item or of the mounts' rights. Never a timer (R46) |
| `read_only` by the rights held | the plan (no right to update, create or delete; an edit kept as a conflict copy; a delete brought back) | a mounts answer that changes the mount's rights or path; a change of the item |
| `infected` | Hearth's refusal (422) | never sent again unchanged; a change of the file |
| `name_refused` | Hearth's refusal of the name, or the plan (a name Hearth would refuse) | a rename of the item; never a timer |
| `e2ee_required` | Hearth's refusal (403) | each `policy` item of the home mount's feed and a listing of home (contract (q)); a change of the item |
| `refused` (a mount's root, cross-storage, crypt, a faulty request, an unknown 4xx) | Hearth's refusal | a change of the item |
| `hash_mismatch` | the bytes failed their check again and again | the slow timer; a change of the item |
| `in_use` | the disk (another program holds the item), twice in a row | the slow timer; any read of its folder |
| `denied` | the disk's access rules | a refused read: the slow timer and a read of its folder; a refused write: the slow timer after a look at the place finds it open, and a read of its folder |
| `no_space` | the disk, or the room measured before a download | the space timer (`space_check_s`): when the item fits its listing ends and it is planned again; a start measures at once |
| `no_trash`, `other_volume` | the disk | a change of the item or of Hearth's side; for `no_trash` the person's Remove |
| `still_changing` | the file changed under the engine's work on it | its next step that is done |
| `name_clash`, `name_not_holdable` (also `other_name`) | the plan | decided afresh at every plan of the item; the holder's change or departure, a rename, the end of the holder's own listing |
| `mount_root_missing`, `mount_place_taken`, `mount_gone`, `not_selected` | the plan, the mounts | a read that finds the folder back or moved away, a mounts answer, the person's choice |
| `kept_for_ignored`, `holds_listed` | the plan (a folder Hearth deleted kept for what it holds) | the folder emptied, or a folder of its name arriving on Hearth |
| `symlink`, `special`, `e2ee_unsupported` | a read of the folder (items sync never takes) | the next read of the folder that no longer finds them |
| `recovered` | the engine's own (a file taken to `recovered/`) | listed once; the person |
| `swap_interrupted` | a circle of names not carried through (R53) | Hearth's place free, by the feed |
| `stuck` | the engine found no way forward (a fault) | any change of the item or of what it waits for |

Of all of these only `read_only` by a refusal could be ended by a
change of state that the feed fails to report, which is what this
entry closes.

Regressions, tests/rights_refused.rs (7 scenes; 5 fail before): the
simulator's shape, in one request and in a session whose finish is
refused (the edit is up within the same settle, nothing listed, one
read of the mounts; and a later refusal of the same file is a first
one again); a new file, a new folder and a delete; rights still gone
at the mounts read (a neighbour); the second refusal (listed, one
mounts read, two writes, nothing across three slow periods, then one
try at the person's next save); a later refusal of the same item (no
second mounts read); a refusal the held rights explain, for update,
create and delete (no mounts read; a neighbour in its end); a change
of the rights ending what was confirmed. Mutants RR1 to RR11: RR10
survived at 6947237 (the rights a rename on Hearth needs) and is
killed since by `a_refused_rename_the_held_rights_explain_reads_no_mounts`
(the entry "The survivors at 6947237" below).

The test kit: a session's finish judged the session's epochs against
the home storage's epoch alone, so a session into a share could never
finish (412 `epoch`, for ever); it judges them as a request's own are
judged. No scene had finished a session in a share before.

## 2026-12-05: a deleted file that must come back, under a name of Hearth's the volume cannot hold, comes back under the name it had (the simulator's seed 21045); a folder moved into a folder the device cannot hold (the lead's question)

Seed 21045, on a volume with Windows' names: the person deletes
`Team (2)/f4.txt` while the web moves that file into the share `Team`,
which gives no right to delete, as `time 10:30`. The rows: the delete
cannot go, so the file is brought back (3.9); Hearth's name cannot be
held, so only the name stays behind (R10): it stands in `Team`'s
folder under the name it had, listed `other_name` with Hearth's name.
The device instead held nothing of it and listed Hearth's name (as a
name it cannot hold; or `read_only`, "no permission", where its delete
had gone out and been refused before the feed told of the move), for
good.

Two causes. The planner's place on the device for Hearth's entry
(`remote_place`) kept the device's own name for an entry whose name
cannot be held only while the item stood on the device; an item the
person had deleted here has no place, so Hearth's name was given, and
the download that brings the file back was refused at its target as a
name that cannot be held. It now takes the base's name there
(`place_with_no_place_here`). And the executor's look before a
download (`hearth_still_holds_it_there`) held the target to Hearth's
name: with the first cause fixed alone the download was planned again
at every step, for ever (run). The name may now be the base's where
Hearth's is one the volume cannot hold; the folder and the kind are
checked as before.

Only that case is built. Where Hearth's name is one another item here
holds (R42) and the item is deleted here, the entry is listed as the
name clash it was (probed: `.work` scene, a share without rights; not
ruled, not changed).

Regression, tests/unconverged.rs:
`seed_21045_a_deleted_file_hearth_moved_to_a_name_the_volume_cannot_hold_comes_back_under_its_old_name`,
in both orders (everything seen at one look; the delete sent and
refused first), then a stop, then Hearth's rename to a name that can
be held, which the file takes. Fails before in both orders. Mutants
SD1, SD2 killed; SD3 and SD4 (either half of the executor's test of
the name alone) survived at 6947237 and are killed since by two scenes
of a folder renamed on Hearth between the plan and the step (the
entry "The survivors at 6947237" below).

The lead's question: a FOLDER with files that Hearth moves into a
folder this device cannot hold. The engine does what R10 and R42's
fourth point give, and did before this change: the folder stays at
its synced place with what is in it, listed `other_name` with
Hearth's place; edits and new files sync both ways by identity; the
move is followed when the folder above gets a name the device can
hold. Pinned:
`seed_20983_a_folder_moved_into_a_folder_the_device_cannot_hold_stays_and_syncs_what_it_holds`
(passes before and after).

## 2026-12-05: `still_changing` is true of the file: a save that follows a step the outside did not take is not counted (the third review's note N3; the lead's ruling)

A file saved several times while Hearth could not be reached was
listed `still_changing`, "still being written", from the fifth save
until it synced: the count was of every read that found the file
changed again before it was in sync, and each of those saves was only
an edit waiting for the network. A listing must be true of the item.
The lead ruled that only a change under the engine's own attempt
counts.

Built: when a step of the item was made and the outside did not take
it (Hearth gave no answer or refused, the disk would not: `Retry` and
`WaitForChange`, never a step turned back because the item was not as
planned), the node is noted (`Engine::held_up_outside`), and the next
read that finds the file changed takes the note away instead of
counting. Everything else counts as before: a read overtaken by the
next save, a change found before the last was planned or its
operation ran, a step turned back by the look.

The ruling's words were "count only a read that follows a turned-back
step or a failed read". Built to that letter first, the scene of 400
writes was no longer listed at one, two or three engine steps between
writes (run): there no step of the file is ever reached, so none is
turned back; the file changes before the engine has read, planned or
begun. Those are the file changing under the engine's work all the
same, so the rule is built from the other side (what is NOT the file
changing: the outside not taking a step that was made), which gives
the ruled ends in every scene.

Regressions, tests/rv9.rs:
`rv9_n3_a_file_saved_six_times_while_hearth_cannot_be_reached_is_not_listed`
(fails before, listed at the fifth save) and
`rv9_n3_a_file_that_changes_under_each_attempt_is_still_listed` (a
save between the plan of each upload and its step: listed, nothing
sent; also after the file was held up by Hearth once). The scene of
400 writes (`rv8_fix_...`) passes unchanged. Mutants HU1, HU2, HU3
killed.

## 2026-12-05: the review's third round (origin/review-core9, docs/reviews/2026-12-05-core-fixes-3.md): a listing for space ends when the room is there; the branch no scene told is gone; limit 8

Must fix 1. A download listed `no_space`, then the file replaced by a
folder holding a file: the file stayed listed `no_space` with room on
the disk and the folder `name_clash`, "held on Hearth by an item that
cannot sync", for good. Root cause: the listing for space ended only
when a download of the item was done. The space timer measured, found
room and had the item planned again, but its plan was no longer the
download (it waited for the folder at its name), so the listing stood;
the folder, asking whether the holder of its name can sync, read that
listing as a reason of the holder's own (which it is, while it is
true), and was listed against it. After a stop it was worse: the timer
is memory and nothing measured at all. It is older than the reviewed
delta: the scene fails the same way on the tree before 6702f9e (run).
Now the listing ends where its reason ends: `check_space` takes the
listing of an item that fits away as it has it planned again (a
download that meets a full disk after all is listed again by its own
refusal), and a start makes the timer due at once. The folder, listed
against the file, is woken by the listing's end, steps aside under a
conflict copy's name (Hearth changed the file, so the name is
Hearth's: E10) and goes up; Hearth's file comes down. Regressions,
tests/rv9.rs: `rv9_a_download_listed_for_space_and_the_file_replaced_by_a_folder`
(with and without a stop; fails before),
`rv9_a_download_listed_for_space_stays_listed_while_the_disk_is_full`
(the other side: both listed while the disk is full, the room measured
once a period, both ended when room returns; fails before at its end)
and `..._and_a_save_into_the_file` (a neighbour). Mutants SP1, SP2
killed.

Must fix 2. The branch 5652339 added to `plan` (an item with a base
whose entry Hearth deleted, below a hold, stays in the mount it left)
is told by no scene: the reviewer is right, and the belief written with
that commit (mutant HB1 killed) was wrong. HB1 run at this head against
the whole core library suite: survives. The other half of that commit
(the own-mount check removed from `place_onto_hearth`) gives the ruled
end alone, whichever mount the node is counted in, and the scene's
`held_later` halves already ran a node passed to the mount around it.
No scene was found that needs the branch, so it is removed, with the
texts that described it (the code's, docs/core-design.md). The ruling
(the edit goes up in the share it left, under the share's rights, or is
listed `read_only`) stands and its scene passes unchanged.

Limit 8 (docs/core-design.md, "A folder's identity"; stated at
`downloaded_pictures` and `download_unswap`): a save of the same size
that puts the old modification time back, inside one run between a
download's landing and its record, or into the old file of a download
that is undone, is recorded with the hash the engine held. Nothing
closes it; it is never lost (R24's comparison by content before any
replace or removal), only unsent until the file changes again.

The notes, each acted on or answered:

- N1 (Hearth's content, in place on the device, replaced by the
  person's file before the record: their file goes up as an edit of
  it): no change. It is the rule of any save over a synced file; on a
  mount without versions Hearth's content is gone from Hearth, as
  after any such save.
- N2, N4, N5, N7, N8, N9: nothing asked.
- N3 (a file saved several times while Hearth cannot be reached):
  built as a probe and true: from the fifth save the file is listed
  `still_changing`, "still being written", until it syncs; nothing is
  lost and the listing ends with the upload. Whether saves made while
  nothing of the file could be sent should count is not decided by the
  plan: sent to the lead, not changed.
- N6 (`downloaded_pictures` pictures a folder at the target as a
  file): answered at the code, not changed. The picture has no hash
  and the scanner's read finds the retype; the replay scenes prove it
  at every cut, and asking the kind first would add a second way
  through each of those paths for the same end.
- TR1 (the removal's look at the name, `delete_done_writes`): the
  reviewer did not find it under that name; it is in the mutant list
  (the reviewer's R1) and in the table of docs/progress.md now.
- The reviewer's D1n (the run's test without the journal's number)
  survives for the reason of limit 8's window; DP2, DP3, DP5, DP8, CS4
  as before.

## 2026-12-05: news told under the old path of a folder the engine moved is read where the folder is now (the lead's ruling)

Found while building the entry on folders known by their number alone,
on every volume: the person saves, adds or removes something inside a
folder just before the engine's own rename of that folder (following
Hearth's move, or stepping it aside), and the watcher tells the folder
after its quiet period by the path it had then. That path was gone:
the news fell on the nearest folder the tree knew above it, whose read
found the moved folder exactly as the engine had recorded it, and
nothing looked inside. The change waited, unsent and unlisted, for the
next full scan (six hours by default). The host's rule ("compute the
path when the hint is told") put this on the host, and a watcher that
names paths as of the event cannot always keep it. The lead ruled that
the engine does not lean on the host here.

The engine now remembers the old path of every folder it renames on
the disk itself, with the folder's node (`engine/moved.rs`). A hint is
read at the path it names, as always, and also where that path leads
through those old places: the longest old place it begins with is
replaced by where that folder is now (asked of the tree then, so a
later move needs no bookkeeping), and the place found is followed the
same way (a folder above moved first, then the folder itself) until
there is no further old place or one comes round. The place named is
read too because the person may have made something new there (the
old name taken again: both are read). What moved with the folder needs
no entry of its own: its path begins with the folder's.

The end, not a guessed time: an old place is forgotten when a full
scan that began after the rename has read every folder; that scan
looked into the folder at its new place. In memory only: a start
begins with a full scan (`start_recover`), which is the same end for
every move made before it. A file's old name needs nothing: news of it
falls on its folder, whose read finds the file by its metadata.

The host's rule in docs/core-design.md stays as the cheaper path for
hosts that can keep it, and now says that the engine covers its own
moves.

Regressions, tests/moved_hints.rs (9 scenes, 6 fail with the redirect
switched off): the lead's scene with and without birth times (a file
added and a file edited, told late under the old path); the same two
levels down with a removal; the old name taken again by the person; a
chain (renamed, renamed again, the folder above moved); the folder
above moved first; a folder renamed and renamed back (read once); a
folder stepped aside; a restart in between (a neighbour: the start's
full scan finds it); and the end (two folders listed for a hint before
a full scan, one after). Mutants MH1 to MH8; MH5 survives (forgetting
also the moves made while the finished full scan was under way: no
scene has the engine rename a folder while a full scan runs, since a
read of the disk goes before an operation's step; equivalent, shown in
the entry "The survivors at 6947237" below).

## 2026-12-05: the store's crash test writes the mount of its nodes (the check of 0242c07 stands)

`crates/store/tests/crash.rs`, `a_killed_writer_leaves_whole_batches_only`,
failed on all three systems of the heavy run since 0242c07:
`check_consistency` there gained "a node is of a mount the store has",
and the test's writer made nodes of `home` without ever writing that
mount. The store package was not run after that commit (only the core
library was). Which is wrong was decided by reading and by a run: the
check is right. An engine sets its root, and so makes its first node,
only from a mounts answer, in the batch that writes the mount
(`remote_sync.rs`: `PutNode(root_node)` and `PutMount` together), and
`tests/recovery.rs` runs the check on the store after a stop at every
step from the first, which passes. The fixture was wrong: its first
batch now writes the mount with the first node, as an engine does. The
other store tests and the conformance suite that call the check write
their mounts already (they pass unchanged).

Runs at this change (the test machine): the store package whole at
STORE_SEEDS=2000: 21 contract tests and the crash test pass (with the
old fixture: the crash test fails with the 21 lines of the heavy run);
the properties at PROPTEST_CASES=20000 in release: 33 pass. From now
the store package is run after every commit that touches
`check_consistency` or the store.

## 2026-12-05: a folder the engine renames by its number alone is read afterwards (the simulator's scenes races/local-move-folder-remake-nfs and local-move-mount-remake-nfs)

On a volume that keeps no birth times and hands a freed number out
again, a folder the person deletes and makes again between the plan and
the engine's rename of it has the known folder's number and nothing
else to tell it by. The look before the step grants it by the one rule
(`folder_known_here`: a folder of home by its number; a mount's folder
unless it holds only new items), which is as ruled. The fault was after
it: the rename ran and nothing read the folder. Three things together
hid the person's act for good: the pictures of what the old folder held
stayed; the watcher's late news named the old path, which no longer
exists, and fell on the folder above; and the record of the move wrote
the folder's present picture, so the read of the folder above found
nothing changed. End: the device held `D/sub2` empty (or with the
person's new file), Hearth `D/sub2/f.txt`; the delete never sent, the
new file never seen, nothing listed (I7, I8, I10). For a share moved on
Hearth: an empty `Crew` on the device and both files on Hearth, never
brought down. By reading, it is older than the look (6702f9e): before it
the number alone decided on every volume, and nothing read the folder either.

Now a folder whose identity the disk did not prove (no birth time on
the stored picture or on the disk's reading) is read with everything
below it right after the engine's rename of it
(`Engine::read_a_folder_known_by_its_number_alone`, called where a
move is recorded, which every path of a move ends in, a stop's
included, and after a step aside). What is missing is then the
person's deletes (behind R1's question where the count crosses it),
what is new is new. Which folder it is taken for is unchanged: for a
mount's folder made again empty that is limit 1, with a name the mount
had limit 2, with only new items the look refuses as before. The cost:
one listing per folder below the one moved, on such volumes only; no
file is read, and nothing at all where both readings have a birth
time.

Every act on a folder by identity was read through:

| act | on a folder known by its number alone |
| --- | --- |
| move (also the two-step rename, and both ways a stop can leave it) | read afterwards (this change) |
| step aside (R51) | read afterwards (this change) |
| removal | none needed: only an empty folder can be removed, and the disk's refusal of one that holds something has it read (as before) |
| a folder made, a merge, an adoption of a mount's folder | no act on an existing folder by identity |

Regressions, tests/nb_folder_acts.rs (10 scenes; every count of steps
before the person's act; the only news afterwards is the watcher's,
late, by the old path; 7 fail before, the 2 neighbours pass both ways,
and the tenth was added for mutant NB6):
a home folder made again empty, with a file and a folder below made
again under its number as well, and with pictures from before birth
times were stored; the folder above read before the rename; a share's
folder made again empty (limit 1, and behind R1 with 62 files), with a
name the share had (limit 2), with only new items (the ruling of
2026-12-02, a neighbour); a folder's step aside; a folder's removal (a
neighbour); that a volume with birth times reads nothing after a
move; and that a file's move reads no folder. Mutants NB1 to NB6, all
killed.

The test kit: a number a test hands out itself (`mkdir_reusing_id`,
`write_reusing_id`) is no longer left among the free ones.

Found beside it: news told under the old path of a folder the engine
moved, on every volume. Ruled and built: the entry above.

## 2026-12-05: a birth time that moves earlier is the same item (`same_birth`; the lead's ruling on the real-disk measurements)

Measured on real volumes: APFS moves an item's birth time back to its
modification time when that is set to before it (`touch -t`,
`rsync -t`, archive tools), under the same number. The engine read
"same number, other birth time" as another item in five places: a
share whose folder was touched so stopped, listed
`mount_root_missing`, and a file touched and renamed went up as a new
file. One function now holds the rule (`scan::same_birth`): under the
same number a found birth time equal to or earlier than the known one
is the same item; only a later one means "made again". The places:
`folder_known_here` (and through it the executor's look before a
move, a step aside and a folder's removal), `same_file` (rule 3's
moved file, a moved folder's child, a known child), `same_folder`,
`held_elsewhere`, and the executor's look after its own rename. The
picture takes the earlier value by the scanner's ordinary write; a
file's hash goes only as it always does, when its size or times
changed. No knowledge of volume kinds is added to the core.

The hole is limit 7 of "A folder's identity" (docs/core-design.md): a
remake under a reused number after the clock was set back past the old
item's birth.

Regressions, tests/rv8_birth.rs (the fake disk gets
`touch_before_birth`): a share's folder touched back, twice, goes on
syncing and its picture carries the earlier time; the same just before
the engine's move of the share; a file and a folder touched back and
renamed are renames (Hearth's entries keep their ids); a file touched
back under the temporary name of a two-step rename cut by a refusal,
with and without a stop. All four fail before. A later birth time is
still "made again": the scenes of seeds 20943 and 20837 and E36's are
unchanged and kill the mutant of the direction (BT6, 16 tests). BT1,
BT2, BT4, BT5 killed; BT3 (`held_elsewhere`) survives, with its reason
at the code.

## 2026-12-05: an approval is taken by the count after it unless that count names more (R1; the simulator's seed 21253)

The person's answer to a mass change was taken only when the pass
after it counted exactly what was shown. Where the plan had shrunk
meanwhile (the person had deleted one of the files to be replaced, so
fifty stood where fifty-one were shown and nothing was over the line),
the answer was dropped unused: the number ran on from before the
answer, and nine more files brought a second question naming sixty,
the files replaced before the first one among them. R1 counts between
two confirmations, and the person had confirmed.

Now the answer is for the first count after it, and is taken where
that count asks nothing beyond what was shown: the same plan, less of
it, or nothing over the line at all. The counting of the mounts and
sides the answer named starts afresh then, as before. A count that
names more than was shown is another plan and is asked about (as
before: an approval does not carry over to a larger plan). An answer
not taken by that count is gone.

Regressions, tests/rv8_mass.rs:
`seed_21253_an_approval_is_taken_when_the_plan_shrank_before_the_count_after_it`
(one of the files deleted, and all six that brought the question;
fails before with a second question naming 59),
`seed_21253_a_plan_that_grows_after_its_approval_is_asked_about_only_for_the_growth`
and `an_approval_is_not_taken_for_a_count_that_names_more_than_was_shown`
(both guards). Mutants MA1, MA2, MA3 killed.

## 2026-12-05: a node is of a mount the store has (review, second round, finding 6)

`check_consistency` (I11) now says so. A share that left and whose
folder is then gone is forgotten (`note_root_absent`), and a node that
outlives it (a file the person took out of the folder first) passes to
home in the same batch. No test looked: left in the forgotten mount the
node was moved on by the planner a pass later, so the end was the same
and only the rows were wrong for a while (the reviewer's mutant S12).
Scenes `a_file_taken_out_of_a_left_shares_folder_before_it_is_removed_goes_up_into_home`
(kills S12 by the new check) and
`a_left_shares_folder_renamed_unseen_goes_up_into_home_with_what_it_holds`.
Of the same finding: S4 and S16 have scenes (the entry on the limits),
A8's check is gone (the entry on finding 5), M7 has its reason at the
code. AB3, AB5 (the two halves of `is_a_held_copy_beside_an_entry`
alone) and BK2 remain without a scene of their own.

## 2026-12-05: three costs taken out by reading (review, second round, finding 7; no timings)

- The planner asked of every item that is only on the device whether
  it is a held conflict copy (a walk up through the folders above)
  before the test of the mounts, which is false for nearly all of
  them. The cheap test runs first; the meaning is the same.
- A changed node found the nodes listed against it by walking the
  whole record of who is listed for whom. The record is kept the other
  way round as well (`Engine::listed_for`), one lookup.
- A read of a folder asks of every folder it meets whether it is a
  mount's, and each answer read the mounts table from the store. The
  roots are read once and kept until a batch writes a mount
  (`Engine::mount_roots`, cleared in `durable` where every batch
  passes). Mutant MR1 (never cleared).

## 2026-12-05: the limits of the folder rule without birth times, as they are (review, second round, finding 4)

docs/core-design.md, "A folder's identity", now says all of what the
reviewer's probes showed. Limit 2: the person's file replaces the
mount's file for everyone, every other file they put in the folder
made again goes into the mount as new, and the rest read as deleted.
Limit 4: the conflict copy beside the share's file, and the folder's
new files into the share; "the one limit" was not true. New, limit 5:
a mount synced empty whose folder is made again with files sends them
into the mount; on the disk it is the first file put into an empty
mount, and no rule can tell them apart without a birth time. The two
tests that pin other people's files deleted or replaced carry
`accepted_limit` in their names, as the new pin does. Two scenes of the
reviewer's for branches no test told (mutants S4 and S16):
`without_birth_times_the_first_file_put_into_an_empty_share_goes_up`
and `without_birth_times_a_shares_only_folder_renamed_is_a_rename`.

## 2026-12-05: a file rewritten without end is listed `still_changing` (review, second round, finding 8)

A program that rewrites a file again and again, each write between two
steps of the engine, was never listed: every write was read whole and
planned, and the look before the step turned it back when the next
write had come. In 400 writes nothing was sent and nothing said why
(I10). The engine now counts, per file, the reads of its folder that
find it changed again before it is in sync
(`Engine::changed_again`; a step turned back by the look is followed
by such a read, so a refusal counts through it), and lists the file
`still_changing` at `Config::hash_attempts` in a row, the bound the
plan gives for a file that changes while it is read. The count ends
with a plan that finds the file clean; the listing with the file's
next step that is done. Nothing waits on the listing: when the program
stops, the file syncs.

On a real disk a write during the read of the file takes the older
way to the same listing (`retry_hash`); the test kit writes only
between steps, so its scenes show the count alone.

Regressions, tests/rv8_looks.rs:
`rv8_fix_a_file_rewritten_continuously_while_its_rename_is_to_follow`
(1, 2, 3, 5, 8, 13 and 40 steps between writes; fails before at 1) and
`rv8_fix_a_file_saved_many_times_with_each_save_synced_is_never_listed_still_changing`.
Mutants SC1, SC2, SC4 killed.

## 2026-12-05: a share's edited file moved below a hold, whose entry Hearth deleted, goes up in the share (review, second round, finding 5; the lead's ruling)

Holds keep names and moves, never unsent content. The file was passed
to the mount around the held folder (seed 20841's step) and waited
behind the hold, unsent and unlisted. Below a hold it now stays an item
of the mount it left, and row B sends it up new in its last synced
folder there, under that mount's rights and with the name it has now;
on the device it stays where the person put it (their move waits with
the folder). Where the share gives no right to create it stays, listed
`read_only`. The check in `place_onto_hearth` that the folder be in the
node's own mount (mutant A8, never told by a scene) is removed: an item
passed to the mount around it before the folder above came to be held
is sent to its base's folder all the same, and the folder's mount
decides the rights. Regression
`rv8_q5_a_shares_edited_file_moved_below_a_hold_whose_entry_hearth_deleted`
(with and without the right to create; the hold there first, and
arriving after the file was passed on); fails before. Mutant HB1.

Two answers without a change. The simulator's seed 21407: a folder
Hearth deleted that the device keeps for a file it does not sync keeps
its base row; the row is the last agreed place, history, not a claim
about that path now (a file of Hearth's may stand there with a base of
its own), and it is what tells the planner that the folder is not new.
Seed 21253: R1's count is made from what the device knows when it
plans; a planned overwrite of a file the device had not yet seen gone
counts, the count errs toward asking and is not taken back.

## 2026-12-05: a step finished from the journal looks at the item before it records it (data loss; the simulator's crash races)

Three causes, one rule: a journaled step that is finished after a stop
(or in a later step of the same run) writes a picture only from a look
at what stands there now. All three go back to the engine's first
commit (ac3884f).

1. A download in place, its record not written (new file and
   replacing): the picture took the size and time from the disk and the
   hash from the download. A save into the file, or another file made
   at the name, before the next start was recorded as synced with
   Hearth's hash: nothing was sent, and Hearth's next version replaced
   it with no copy kept. `Engine::downloaded_pictures` now decides: the
   file is the engine's own where it has the number the journal holds
   and the size and time read just before it was put in place (kept in
   memory for the run that wrote it), or where its content, read now,
   is the content downloaded (after a start; only a file of the
   downloaded size is read). Anything else is the person's: its picture
   is written without a hash and the base is Hearth's content, so the
   rows send it as an edit of that, or keep both where Hearth changed
   too. No journal column was added.
2. The exchange made, and the downloaded file removed and another made
   at the name before the start: the file taken out could not be put
   back at a taken place, and the download stayed listed `refused`
   until the person moved their file. The taken file is now examined as
   after any exchange, and the target recorded by rule 1.
3. A removal whose file is off its name (under the temporary name, or
   in the computer's trash) while the person makes a file at the name:
   the read after the start took it for the file, edited, under the
   picture the removal's record then deleted. It stayed on the device,
   never sent, not listed. The record now looks at the name and has the
   folder read again when something stands there
   (`Engine::delete_done_writes`).

Every step the journal can finish, and what it looks at before it
writes a picture:

| step | found after a stop | the look |
| --- | --- | --- |
| download, new file | the file at the target with the journal's number | `downloaded_pictures` (rule 1) |
| download, replacing | `Swapping`: where the new file is, by the journal's number; `Swapped`: the file taken out is examined by content; then the target | `downloaded_pictures`; the taken file by content (R24) |
| download, undone (`Restoring`) | the old file back at its name | number, size and modification time of its picture, else the folder is read |
| download, the taken file to the trash (`Trashing`) | then the target | `downloaded_pictures` |
| upload | no local picture is written; the base is the bytes sent, and Hearth's answer | none needed |
| local move | under the temporary name, at the target | the item's identity (`is_the_pictured_item_after_its_rename`); the hash only for the size and time it was read from |
| step aside | not journaled: a rename made and not recorded is found by the read | the scanner |
| removal of a file | `Swapping`: by the number, then the take's own look (`same_metadata`); `Swapped`: examined by content; done: the name is looked at | rule 3 |
| removal, put back (`Restoring`) | the file back at its name | the hash only for the size and time it was read from |
| folder made, folder removed | not journaled: `Exists`, or an identity look before the removal | the scanner |

Regressions, tests/rv8_replay.rs: the process killed at every call of
the disk a download makes, in turn (replacing and new), and the file
saved into (other size, and the size of Hearth's content) or made
again before the start; the same for a removal to the computer's trash
in a share with neither trash nor versions, with a file made at the
name. All four fail before. Mutants DP1, DP4, DP7 killed; DP2 and DP3
(the two tests that only spare the read), DP5 (the base's size) and DP8
(the hash rule on a removal put back) survive, with reasons at the
code.

## 2026-12-04 (night): a listing that only waits for another's name is no reason to list a third; rings of any length, across a stop; `Stuck` is no reason (review, second round, finding 3)

7ac8e5f and d85b6ec excused one pair in one run of the engine. The
rule, in `Planner::cannot_sync`:

- An item listed `name_clash` against a holder waits for that holder's
  name; whether it "cannot sync" is the holder's question, followed
  along the chain (`listed_against`, the engine's `blocked_on`). A chain
  that comes round has no reason in it: each waits for the next, and
  the planner's cycle break makes the moves. A chain that ends at an
  item listed for something of its own, or at one that is not listed
  (it holds its name and stays), stands.
- The chain is memory, and stays so: nothing is added to the problem
  row or the database. A start plans every `name_clash` item again
  (startup.rs), which writes its holder anew; until that plan has run
  the item is in `Engine::clash_not_decided`, and an item that wants
  its name waits for it instead of being listed. The plan's listing
  wakes the waiter, which then finds the chain.
- `Stuck` is a wait, not a reason: an item that wants a stuck item's
  name waits too. Two items listed `Stuck` no longer turn into two
  `name_clash` listings that hide the engine's fault word.

Regressions, tests/held_folders.rs: `rv8_q4_names_turned_round_while_one_file_is_held`
(three names and four, the held file at three places, with and without
a stop), `rv8_q4_the_pair_across_a_restart`,
`rv8_q4_two_items_listed_stuck_are_not_listed_name_clash_for_each_other`
(all three fail before), and the other side,
`rv8_q4_a_clash_that_stands_keeps_the_item_that_wants_its_name_listed_across_a_restart`.
The simulator's seed 21351 is the same rule seen from the item with a
reason of its own: a file the disk refuses, inside a ring of three
names, had its `denied` listing replaced by a `name_clash` of the
ring; it now stays `denied` while the disk refuses it
(`seed_21351_a_file_the_disk_refuses_stays_listed_denied_inside_a_ring_of_names`,
fails at 336da0f).
Mutants CS1, CS2, CS3, CS5, CS6, CS8 killed; CS4 (a clash with no
holder) and CS7 (a chain that comes round without the asker) survive,
each with its reason at the code.

## 2026-12-04 (night): a move finished after a stop takes up only the item itself; a kind in the scanner's comparison (review, second round, N11 and N12)

The looks that find an item after a stop inside a local move (the
second rename of a two-step rename not made, or made and not recorded)
knew it by its number alone. For a file the hash rule bound what was
recorded; for a folder nothing did: a share's folder removed and made
again under the number, between the rename and the step that finishes
it, was recorded as the share's folder (the mechanism of finding 2, in
a narrower window). The same identity now holds there
(`Engine::is_the_pictured_item_after_its_rename`: the engine's rename
moved the change time, so a file is known by number and birth time, a
folder as everywhere), under the temporary name as at the target; what
is not the item is left where it stands and the folder is read. Also
from the first commit of the engine (ac3884f).

`LocalRow::same_metadata` compares the kind: a folder under a file's
number is never the file.

Regressions, tests/rv8_crash_looks.rs:
`rv8_n11_a_shares_folder_made_again_inside_a_two_step_rename_cut_by_a_stop`
(the cut before and after the second rename, on a volume that folds
case and on one that does not, the person acting before a start or
before the step's next try; fails before: the share held only the
person's file), `rv8_n11_same_metadata_never_takes_a_folder_for_a_file`,
and for the look before a step aside
`rv8_n12_a_save_just_before_the_step_aside_never_leaves_the_copy_a_hash_of_older_content`
(the copy's picture and record at the moment it is made). Mutants: NA1,
NA2, NA4 and X3 killed (X3 survived before this scene). NA3 and NA5
survive with their reasons at the code, as X4 and X5 do.

## 2026-12-04 (night): a file of the person's at an arriving mount's place is listed, and the mount waits (the simulator's race place-mount-file)

A share arrives and a file of the person's stands at its place on the
device (made just before the step that makes the share's folder, or
there all along: no race is needed). The file waited for the share's
folder and the folder for the file's name, and the file, the share and
the share's files were listed `Stuck`. The ruling on E49 already says
whose it is: the person's, listed `mount_place_taken`, nothing of it
into the share, and the share waits until they move it away.
`Planner::mount_place_taken` read only a folder with content as
taken; a file is now listed there too, with its own words. Regression
`rv8_place_a_file_at_an_arriving_shares_place_is_the_persons_and_the_share_waits`
(every count of engine steps before the person's act, with and without
a restart; fails before with three `Stuck`). Mutant Z1.

## 2026-12-04 (night): nothing below a listed folder that is not on Hearth is listed for its name (the simulator's seed 21411)

Contract (p): a top folder Hearth refuses `e2ee_required` is listed
once, and what it holds is held by that listing. A file in it renamed
to a name longer than Hearth takes was listed `name_refused` beside
it. Nothing below the folder was sent: the planner judged the name
before it asked whether the folder the item goes into is on Hearth.
The name is now judged where the item would be sent: in a folder that
is not on Hearth the item waits for the folder like any other
(`Planner::is_in_a_folder_not_on_hearth`; whatever the folder waits or
is listed for, and whichever of the two is planned first), and the
name is listed once the folder is made. Regressions
`p_a_name_hearth_would_refuse_below_a_refused_top_folder_is_not_listed_on_its_own`
(with and without a restart) and `..._below_a_folder_listed_for_its_name_...`
(a folder whose own name is refused, made with the file in one look);
both fail before with two listings. Mutant Y1.

## 2026-12-04 (night): one look before every step that renames, steps aside or removes on the disk; a hash only for what it was read from (review, second round, findings 1 and 2: data loss)

Not of today's changes: both go back to the first commit of the engine
(ac3884f, 2026-11-24, `op_move_local`, `op_aside_local` and
`fresh_local` as they were written then), and were the open point of
"the executor's looks" in docs/core-design.md, "A folder's identity",
which said those looks were not this question. They are.

1. An edit lost (I1, I2), with no reused number: the look before the
   engine's own rename of a file compared the file number alone, and the
   picture written after the rename took the size and time from the
   disk and the hash from before. A file saved in place between the
   device's last look and that rename was recorded as synced at its new
   name; nothing went up, and Hearth's next version replaced it as an
   unedited file: no conflict copy, nothing in the trash. The same for
   a file removed and made again under its freed number.
2. I3 and deletions through the same look for a folder: a share's
   folder the person removed and made again (the number handed out
   again) just before the engine followed Hearth's move of the share
   was renamed as the share's, and its number and birth time stored as
   the share folder's identity. The person's file went into the share
   and the share's files were deleted on Hearth.

The rule, one for every such step (`Engine::is_the_pictured_item`,
engine/exec.rs): the item on the disk must be the one the plan was made
for, by the test the scanner uses. A file: the metadata the scanner
compares (3.3: number, size, modification and change time, the
executable bit). A folder: number and birth time, and without birth
times the one rule of `folder_known_here`. Another kind is never it.
If it is not, the step does not run; the folder is read and the node
planned again. The steps: `op_move_local` (the look before the rename),
`op_aside_local`, `op_remove_local_folder`; a file's removal already
compared the scanner's metadata (`delete_take`), and a download's and
an upload's looks are theirs (3.7). The looks that find an item after a
crash (the rename made, its record not) stay by the number: they do not
decide whether to act, and what they record is bound by the second
half.

The second half (`hash_only_for_what_it_was_read_from`): a picture
written after the engine's rename carries a hash only where its size
and modification time are those of the picture the step was planned
on; otherwise it is written without one, so the file is read and its
content synced.

Regressions, tests/rv8_looks.rs (the reviewer's scenes, each also with
a restart between the person's act and the engine's next step, every
count of engine steps before the act): the edit in place (also of
equal size with the old time put back), the file made again under its
number, the share's folder made again (fail before); a folder made
under a file's number, a home folder made again before its removal,
and a save just before a step aside (guards: the last two pass before).
Also an ordinary folder of home made again before the engine's move of
it (the simulator's races local-move-folder-remake: by rule 2 of the
scanner the folder made again at the name is the folder Hearth renamed,
so it ends at the new name with the person's file, the old file's
deletion gone to Hearth, as when the person's act is seen first; the
lead's ruling of 2026-12-04), and a save into
the file between the two renames of a case-only rename, where the
second half works alone (no look runs when a rename is finished after
a refusal or a crash).
Mutants: X1, X2, X6, X7, X8 killed. X4 (the second half after a step
aside), X3 (the look before a step aside) and X5 (before a folder's
removal) survive, each with its reason at the code: the kit cannot act
between a look and its rename; an upload reads the copy after a step
aside; an empty folder made again is the same node by rule 2.

The steps that make an item were read for the same question and are
unchanged: a folder is made with a call that fails where anything
stands at the name, a new file's download lands by a rename that never
replaces, and a download onto a known file looks by the scanner's
metadata, exchanges the two files in one call and examines the one it
took out before anything else runs.

## 2026-12-04 (night): a folder that stays wakes the file that waits for it to go (seed 20556 as it ran; E48's twin)

The simulator's run, rebuilt in the kit from its acts: the person edits
`n1.pdf/n3.pdf`, and while its upload session is open another device
replaces the file on Hearth; the person then removes the folder `n1.pdf`
and makes a file of that name. The cause was neither a program holding
the file nor the volume (it is the same with birth times): the engine
first read the folder as leaving, and the new file parked on it,
waiting for Hearth's name to be free. When Hearth's edit of `n3.pdf`
was read, the folder stayed (3.5, F) and waited for its name on the
device, which the file holds. Nothing woke the file. The two waited for
each other, the wait was listed `Stuck` (the engine's fault word) on
both and on `n3.pdf`, and their next pass turned the two into
`name_clash` each for the other, since each then found the other
listed.

The fix is at the first step, as E48 has it for the other direction:
a node that wants a name on the device held by a node parked on it
marks that node for deciding again (`Planner::check_local_target`). The
file then finds the folder staying and steps aside as a conflict copy
(E38): the folder with Hearth's `n3.pdf` on both sides, the person's
file beside it under the copy's name, nothing listed. Regression:
`held_folders::seed_20556_a_folder_that_stays_wakes_the_file_waiting_for_it_to_go`
(with and without birth times; fails before). The two earlier changes
for this seed stand (a pair listed for each other does end, and the
record is kept), but they were not this run's cause, and what the
entry below says of a program holding the file is one more way into
the same pair, not the simulator's.

## 2026-12-04 (night): what is listed of a mount's folder is decided again after a mounts answer (seed 20645)

The ruling of 2026-12-02, point 1: a mount whose folder the person
removed stays listed `mount_root_missing` until the person asks to sync
the share again, the database is lost, or a replaced root is confirmed.
Every mounts answer took away what was listed of each mount's folder
(to end a listing the answer made untrue) and marked the folder for
deciding again only when its rights or place changed. So when Hearth
moved another mount, the removed folder's `mount_root_missing` went and
never came back; `mount_place_taken` on the person's folder stood
alone. Now the listing is taken away only where there is one, and the
folder is decided again in the same batch: the planner lists it again
where its reason stands (`Engine::refresh_mounts`, engine/remote_sync.rs).
Regression: `mount_folder_remade::seed_20645_a_removed_mounts_folder_stays_listed_when_another_mount_moves`.

## 2026-12-04 (night): a known name counts whatever its kind, as the volume compares names (seeds 20506, 20794)

The folder rule without birth times knew a mount's folder by a known
child's name and kind. A retype of the share's only file (the file
removed, a folder made at its name) keeps the name and changes the kind
and the number: the share's folder read as made again and the share
stopped, though nobody touched the folder. The lead's decision: an entry
under a known child's name counts whatever its kind; a retype is an
ordinary act of the person's. The name is compared by the volume's key
(case and composition as the volume folds them), not by its bytes
(`has_known_name`). Limits 2 and 4 widen with it: "an entry of any kind
under a name the folder had". Regressions:
`without_birth_times_a_retype_of_a_shares_only_file_is_not_the_folder_made_again`
(both seeds' forms, one name not ASCII) and
`without_birth_times_a_known_name_is_compared_as_the_volume_compares`.

## 2026-12-04 (night): a held conflict copy goes up beside its entry in the share (the lead's ruling on review-core7's A8)

The person moves a file of a share into a folder held out of sync (their
own folder at a mount's place) and edits it; the web edits the entry
too. Row A at the entry brings Hearth's version down at the file's
place and keeps the device's content as a conflict copy beside it, in
the held folder. The copy was a new item of home's, waiting behind the
hold. Ruled: holds never keep unsent content, with no exception for an
entry in another mount; the copy belongs beside its entry, sent as an
item of the share under the share's rights, and without the right to
create there it stays where it is, listed `read_only_create`.

Built with less than passing a node: the engine makes the copy's node
in the entry's mount already, and it was the planner's step "a new item
belongs to the mount of the folder it is in" that gave it to home. That
step now leaves such a copy alone
(`Planner::is_a_held_copy_beside_an_entry`: a conflict copy the
engine made, of a file that has an entry, below a held folder). The ordinary creation then sends it to the entry's folder
(`place_onto_hearth`, within the node's own mount as ever) or lists it.
Its place on the device reads as the person's move into the held
folder, which waits with the folder, as the file's does. A copy made in
a folder that is on Hearth is unchanged: an item of that folder's
mount, sent beside the file the person moved
(`rv7_a8_a_conflict_copy_in_a_folder_on_hearth_goes_up_there`). The
same-mount check in `place_onto_hearth` (mutant A8) is reached by no
scene since: the reason is at the code.

Regressions: `held_folders::rv7_a8_a_held_conflict_copy_of_a_shares_file_goes_up_beside_its_entry_in_the_share`
and `..._of_a_file_of_a_share_without_create_stays_listed` (the right
to create taken away once the copy is made: a share without it from
the start has the person's move undone first, R18, and the copy is made
in the share's own folder); both fail before.

## 2026-12-04 (night): a folder made where a left share's folder was removed is the person's own (I3; the ruling on E49)

The fault (the simulator, on 6a9b89f): a share leaves and the device is
told; the person deletes the folder it left and makes a folder there
with a file; the share arrives again. The engine took the new folder as
the share's: the person's file went up into the share and the share's
file came down into it. Two causes. The mount's row is kept in its
"left" state so that the folder it left is recognised and taken up by
content on return (R6), but nothing asked whether the folder at the
place was that folder: the scan gave the left mount's root to any
folder found at its place (rule 2 by the name, or the rule for a root
with no picture), and the return looked only for a folder missing.

The rule: only the folder the mount left is the one taken up again. It
is known by its identity (number and birth time), as a synced mount's
folder is.

- `Engine::is_synced_mount_folder` counts a left mount's folder: rule 2
  never gives its node to another folder at the name, and
  `folder_known_here` reads it by the one rule of "A folder's identity".
- `Engine::note_root_absent`: when a scan finds a left mount's folder
  gone from the disk (removed, or another item at its place), the mount
  is forgotten durably (its row deleted, its pictures dropped, its nodes
  passed to home, where they end). Its return is then a mount arriving:
  made where nothing stands; a folder of the person's with content at
  its place is theirs, listed `mount_place_taken` (E49), nothing of it
  sent into the share; an empty one is E49's empty folder, taken as the
  mount's. A present mount's folder gone is noted as before
  (`mount_root_missing`).
- `Engine::forget_removed_folder_of_returned_mount`: on return, a folder
  at the place that is not the one the mount left (read by nothing
  since) is forgotten like a missing one.

What follows, derived and not ruled: a folder the person makes at the
place while the share is still away, and the device reads then, is an
ordinary folder of home and goes up into home.

Limit 4 (beside the three of the folder rule without birth times,
below), on a volume without birth times that hands the number out again,
and with limit 2 one of the two where content of the person's can reach
a share (worded anew on 2026-12-04, night: it said "the one limit" and
left the new files out):
a folder made again under the leftover's number with a file under a
name the leftover had reads as the leftover (the rule of "A folder's
identity"), and is taken up by content: that file meets the share's
file, and where they differ the person's goes into the share as a
conflict copy; every other file the person put in the folder goes into
the share as new. Made again with only new names it is the person's, as
above; made again empty it is E49's empty folder either way.

Regressions (tests/mount_folder_remade.rs):
`a_folder_made_where_a_left_shares_folder_was_removed_is_the_persons_when_it_returns`
(with and without a look between, on a volume that reuses numbers and
one that does not) and
`a_folder_replacing_a_left_shares_folder_unseen_is_the_persons_when_it_returns`
fail before;
`an_empty_folder_made_where_a_left_shares_folder_was_removed_becomes_the_shares`,
the leftover kept (taken up by content) and the leftover removed with
nothing there (made) pass before and after.

## 2026-12-04 (night): a synced share kept at its old place is no hold for its own content (the lead's decision, R42/R10); a share away and back unseen (seed 20837 whole)

- A share already synced on this device that Hearth moves to a place
  the person's folder holds keeps its folder at the old place, listed
  `other_name` with Hearth's place, and is no hold for its own content:
  an edit in the kept folder goes to its entry in the share, a change
  of the share's comes down there, and a move from home into it is a
  move into the share, sent with its edit under the share's rights (the
  ordinary permission rows where the share refuses). The hold rulings
  (14152 A/B.1, 28211, 21452, B.3) are for the person's own folder at
  the place (`mount_place_taken`), for a mount that never came down or
  returned to a taken place, for a mount the device does not sync, and
  for `name_clash` holds. The engine did this already; pinned, tests
  only: `held_folders::a_synced_share_kept_at_its_old_place_takes_a_folder_moved_into_it_with_its_edit`
  (14152's own scene, the move seen before the share moved and not),
  `..._still_syncs_its_own_content` (the edit before and after the
  listing, the web's change, a home file moved in with its edit) and
  `a_synced_read_only_share_kept_at_its_old_place_refuses_by_the_permission_rows`
  (the move is put back, R18, and its edit goes up in home; the edit of
  the share's file is a conflict copy listed `read_only_create`).
- Seed 20837 whole: a share that left and returned while the device was
  offline, its folder deleted and made again with a file in between.
  The device was never told the share was away, so by what it knows a
  present mount's folder was removed and a folder made there: the
  ruling of 2026-12-02, point 2 (both listings, nothing sent). No
  change; pinned by
  `mount_folder_remade::seed_20837_a_share_away_and_back_unseen_is_a_present_mounts_folder_made_again`.

## 2026-12-04 (night): no two items are listed each for the other's listing (the lead's rule; the simulator's seed 20556)

The scene, whole: the web (another device) edits `n1.pdf/n3.pdf` while
the person deletes the folder `n1.pdf` and makes a file of that name.
By E38's ruling the folder Hearth kept stays a folder on both sides with
the file it kept, and the person's file becomes the conflict copy
beside it. In the simulator's run the person's new file could not be
taken at the first look (in the kit: held by a program, `in_use`), so
the folder, which needs the name on the device, was listed `name_clash`
against it: rightly, while the file cannot move. When the file was
free, it was listed `name_clash` in turn, because the holder of its
name on Hearth, the folder, "cannot sync": each listed for the other
for good, and `n1.pdf/n3.pdf` `Stuck` behind them.

The rule: a listing whose only reason is another item's listing ends
when that item's own reason ends; no pair may hold each other up.

- `Planner::cannot_sync`: the holder of a name counts as an item that
  cannot sync only when it is listed for a reason of its own. One
  listed `name_clash` against the very node that asks (it waits for
  that node's name; the engine's `blocked_on`, handed to the planner as
  `listed_against`) is not one. Used wherever a holder's listing decides
  (`check_local_target`, `check_remote_target`).
- `Engine::commit`: when a node's own listing ends
  (`Write::DelProblem`), the nodes listed as clashing with its name
  decide again. Before, they looked again only when the holder changed
  or went.

- Second part (the simulator's run still ended with the pair on
  6a9b89f): the record of who is listed against whom (`blocked_on`) was
  taken out when the holder was marked for deciding again, which the
  slow timer's retry does too. The pass that then decided both no
  longer knew the folder was listed for the file, listed the file for
  the folder, and nothing looked again. The record now stays until the
  listed node itself is decided again (`Engine::commit`; `plan_pass`
  takes out a node listed anew or no longer listed). In the kit: the
  file held by a program at the first look, then free, and nothing but
  the slow timer's retry; with and without the file saved once more.
  What listed the file first in the simulator's own run (no program
  holds it there) is not known from its log; the pair cannot stand
  whatever it was, as long as each listing is recorded against its
  holder, which both `cannot sync` listings are (`Planner::clash`).

Regression: `held_folders::seed_20556_two_items_are_never_listed_each_for_the_others_listing`
(the file unreadable, and held open, at the first look; both fail
before). Limits: `blocked_on` is the engine's memory, so after a restart
a pair already listed against each other from before this fix is not
told apart until one of them changes; and a ring of three or more
listings is not looked for (no scene makes one).

## 2026-12-04 (night): a mount's folder without a birth time is the known one unless everything in it is new (the lead's ruling; the simulator's regression e61)

The fault, a regression of the merged mount branch: on a volume without
birth times a synced mount's folder under its number was the known one
only while a known child was inside by number and content
(`is_known_child`: for a file, its size and mtime as known). Any edit of
the share's only file, by a save that replaces it or in place, made the
share's own folder read as made again: the share was listed
`mount_root_missing` and `mount_place_taken` and nothing of it synced
again.

The rule (the lead's yes of 2026-12-04): without a birth time on either
reading, a synced mount's folder found under its number is the known
folder unless it holds something and nothing in it is known by number
and content or by a known child's name and kind (since widened: the
name as the volume compares it, of any kind, so that a retype of the
share's only file is no more the folder made again; seeds 20506 and
20794; limits 2 and 4 read "an entry of any kind under a name"). An
ordinary save, an
edit in place or the person emptying the folder must never stop a
share.

Limits, only on volumes with no birth times that hand the number out
again (NFS exports and some FUSE and network file systems), and only for
a delete and make-again between two looks; what happens then is what the
person's own removals mean anyway:

1. Made again empty reads as emptied: the mount's files are removed on
   Hearth, behind R1's question where it applies and into Hearth's trash
   where the mount has one.
2. Made again with a file under a name the mount had: that file goes up
   as an edit of the mount's file and the rest read as deleted.

3. Ruled, kept as built: with no delete of the folder at all, every
   known file of it gone and other names there between two looks leaves
   the same disk as the folder made again with new items and reads as
   that (the mount stops, listed `mount_root_missing` and
   `mount_place_taken`; nothing sent, nothing deleted on Hearth). The
   other choice sends the person's new files into a share and deletes
   on Hearth on a guess; a visible stop the person can end is the safe
   side. The person ends it by moving their folder off the place and
   asking to sync the share again.

The simulator's family of twelve (seed 20802: an external mount allowed
after the start, its only file deleted) is the emptied case:
`without_birth_times_the_only_file_of_an_allowed_external_mount_deleted_is_a_deletion`;
what sync ignores does not count as held:
`..._an_emptied_mounts_folder_holding_an_ignored_file_is_not_made_again`.

Where: `Engine::folder_known_here`, `has_known_name` (engine/scan.rs);
docs/core-design.md, "A folder's identity". The two listings seen
together in the regression were two nodes at one path (the mount's root
`mount_root_missing`, the folder read as the person's
`mount_place_taken`), E70's true state for a real make-again; in the
save scene neither arises now. Scenes in tests/mount_folder_remade.rs:
`without_birth_times_an_edit_of_a_shares_only_file_is_not_the_folder_made_again`
(replace and in place, with and without the web's delete) and
`without_birth_times_renames_and_an_emptied_mounts_folder_are_the_persons_changes`
fail before; `..._made_again_with_new_items_is_the_persons` (20837's
scene) stays; the limits are pinned by
`..._made_again_empty_reads_as_emptied`,
`..._a_large_mounts_folder_made_again_empty_asks_first` and
`..._made_again_with_an_old_name_reads_as_edited`; the seen-missing case
by `..._seen_missing_then_made_again_is_the_persons`. The scene of 20943
without birth times (made again empty) is limit 1 now and left the
tests that expected the mount untouched.

## 2026-12-04: review-core7's notes: known and not changed; ruled and not built

Known, not changed (the lead's confirmations; no code):

- Hearth's later edit of an entry does not come down while its file
  waits in a held folder (note 2). After a held edit went up onto its
  entry, a further edit on Hearth stays there; the device keeps its
  content in the held folder under the folder's one listing and takes
  Hearth's when the hold ends (one file, the entry's id kept). One
  direction of content passes a hold, the other does not.
- The person's unsent rename of a file is dropped when Hearth moves that
  file into a share this device does not sync (note 3): by ruling B the
  unchanged file leaves the device; the renamed file goes through the
  computer's trash, Hearth keeps the content in the share, and nothing
  is said of the rename.
- A case twin of a mount's place is not the place (note 10, by Q2): on
  a case-insensitive volume the person's `P2` where a share is moved to
  `p2` is made in home on Hearth, and the share is listed `name_clash`
  at its old place, a name the person will not connect with `P2`.
- Three of the ruling scenes pin behaviour 967222a already had, not the
  new branches (note 9):
  `ruling_14152_an_unsent_edit_in_a_folder_a_mount_arrives_on_goes_up_in_home`,
  `ruling_b2_an_unsent_edit_in_a_folder_hearth_deleted_goes_up_in_a_new_folder_of_its_name`
  and the two `ruling_21452_*`.
- The test of the delta review's finding 1 (`base_mount`: the base's
  folder inside the mount means the person's move out) reads that
  folder's mount as it is now, so for a child the person moved
  elsewhere in home, of a folder Hearth moved into a share not synced
  here, the answer depends on which of the two is planned first (note
  4). Both answers are safe (the child goes up as new in home, or
  leaves as note 3's file does); the order is not relied on, and the
  code says so.

Ruled, and built since (the entry "a held conflict copy goes up beside
its entry in the share" above): a conflict copy the engine makes in a
held folder of home for a file of a share this device syncs.

## 2026-12-04: a conflict marker is only what the engine wrote in full (review-core7, finding 3)

The marker rule of the 21101 ruling took any ending ` (conflict ...)`
without a bracket inside for a marker. A device label may hold brackets
("Laptop (work)"), so such a device's copies were not recognised (a
marker inside a marker, the time's `.28)` read as an extension), and a
name of the person's own ("Meeting (conflict with Bob).txt") lost their
words. `names::strip_marker` now reads the engine's own shape from the
end: `)`, an optional ` n`, the time `yyyy-MM-dd HH.mm.ss`, `, `, a
label of any content, and the opening ` (<word> `. Anything else is the
person's name and is kept whole. Regression:
`names::tests::a_marker_is_only_what_the_engine_wrote_in_full`.

## 2026-12-04: an item on its way off a name does not hold a mount's place (review-core7, finding 2)

`Planner::place_holder` read any item with an entry or a base at a
mount's exact name as holding the place for good, so the mount counted
as one this device does not sync (ruling B.1). Home's `Team` renamed
`Old` on the web, a share arriving at `Team`, and `h.txt` (edited on
the device, unsent) moved into the share by the web: the edit went up
as a second `h.txt` in home; unedited, the file went through the
computer's trash and was downloaded again. A regression against
967222a. Now the holder is "for good" only if it stays: Hearth has it
at this very place. One Hearth moved, renamed or deleted is leaving the
name (R42's reading of names: an item that is itself waiting to go does
not hold one); the mount's items wait for it, and the mount syncs here
once it is off. The edit lands on `Team/h.txt`, one file. Regressions,
failing before:
`rv7_a_share_arriving_where_a_renamed_home_folder_stood_takes_the_edit_moved_into_it`
(the reviewer's) and `..._takes_the_file_moved_into_it` (nothing
through the trash).

On seed 20841's entry below: the unedited file that leaves by row D is
taken away by the ordinary removal of 3.7 (examined first; removed
where Hearth's trash keeps the content, else moved to the computer's
trash), pinned by `assert_nothing_lost` in
`seed_20841_an_unchanged_folder_moved_out_leaves_with_hearths_delete`.

## 2026-12-04: a move out of a mount is not undone for an entry Hearth deleted (the simulator's seed 20841)

The scene. In a read-only share the web makes the folder `Club/f4.txt`
a file while the person puts a file into that folder and moves the
folder out of the share, to `d6/p5/f15.txt`. The device ended with the
folder listed `Stuck`, the person's file in it listed
`read_only_create` (outside the share), and Hearth's file `name_clash`.

The outcome, from the plan's rows. A retype is a delete of the base
node plus a create at the same name (3.5). Hearth deleted the folder;
the device moved it and put something new in it. A folder Hearth
deleted that holds something of the person's stays and is made again on
Hearth (F), where the person put it: in home, with the new file. The
unedited files Hearth deleted with it leave (row D). Hearth's new file
comes down at its name, which nothing holds any more. Nothing is
listed.

Two faults, each fixed where it was:

- The undo. A move out of a mount without the right to delete is undone
  on the device (R18), so that the entry's synced place is never the one
  it left. That was applied to an entry Hearth no longer has: the folder
  went back for a name Hearth's new file held, and each waited for the
  other. Now, in the planner's cross-mount step, an item whose entry
  Hearth deleted is neither undone nor copied: one that leaves by the
  rows leaves by them where it stands (row D), and one that stays
  (edited, or holding something that stays:
  `Planner::local_child_survives`) passes to the mount around it
  (`Write::PutNode`) and goes up new there by the ordinary rows. The
  node keeps its identity, so what is unedited inside a kept folder is
  still at its base's place in it and leaves by row D; given a new node,
  those files read as moved out of a deleted folder (R8) and went up
  again.
- The stale listing. Where the device saw Hearth's file while the
  folder still held the name, the file was listed `name_clash` (the
  share lets nothing step aside: `Planner::aside_on_hearth`) with
  nothing to wake it when the folder left the name. It now looks again
  when the folder changes or goes, as every other clash does.

Regressions, all failing on the planner before:
`seed_20841_a_folder_moved_out_of_a_read_only_share_that_hearth_made_a_file`,
`seed_20841_the_clash_of_hearths_file_ends_when_the_folder_leaves_the_name`,
`seed_20841_an_unchanged_folder_moved_out_leaves_with_hearths_delete`,
`seed_20841_an_edited_file_moved_out_of_a_read_only_share_that_hearth_deleted_goes_up_new`.
The seed's scene was also run at 196 points of the engine's progress
between the three changes; all end as above.

## 2026-12-04: a synced item Hearth moves into a folder this device cannot hold (the simulator's seed 20983; the lead's ruling; I10, R10, R42)

The ruling. The web makes a folder `what?`, a name the device's volume
cannot hold (listed, 3.8: never made here), and moves the synced
`f8.txt` into it. Where the destination folder is not on the device at
all, the file stays at its synced place, untouched, listed
`other_name` with Hearth's place; its content and its delete sync by
identity; the move is followed when the folder can be held (I10; 3.5,
"names the other side cannot hold"; R42's fourth point, which holds
for R10's case too). The limit: where the destination folder IS on the
device under its old name (R10: everything inside it, under the old
name), the move is followed into that folder and nothing more is
listed.

The fault. The file's move waited for the folder (`move_local`, the
folder not on the disk), covered by the folder's listing as the engine
counts it, so it was listed nowhere: on the device it sat at a place
where Hearth has nothing, outside any listed folder. The held-folder
principle's one listing (2026-12-03) is for the person's own move into
a held folder, where the item sits inside the listed folder on the
device.

The fix, in `Planner::remote_place`, beside R10's and R42's cases: for
an item the device keeps where the base has it, a place Hearth gives
it in another folder that is not on the disk because a name on the way
to it cannot be held (`below_not_holdable`: that folder's, or one
above it not on the disk either; a folder on the disk ends the walk)
reads as the item's place here, with the note that lists it (kind
`NameNotHoldable`, `other_name: Hearth has it at "what?/f8.txt", in a
folder this device cannot hold`). The table then sees no move, and the
other cells apply by identity. The folder it would go into is its
blocker (`blocked_on`): made here, it is marked dirty, which plans the
item again, and the move is followed. Another item Hearth then gives
the old name is the name clash of the listed holder, as R10 says.

Open, not ruled (the lead: recorded, no rule built). The person
renames the waiting file on the device (`f8.txt` to `g8.txt`) while
Hearth has it in `what?`. Today: both sides moved it, so cell C gives
Hearth's place; the move onto the disk waits for the folder; the file
stays as `g8.txt`, the rename is not sent, and it is not listed (the
folder's listing covers it as the engine counts it; the simulator's
judge of the two trees would count `g8.txt` as on the device and not
on Hearth). Nothing is lost and nothing loops.

Regressions (`tests/unconverged.rs`):
`seed_20983_a_file_moved_into_a_folder_the_device_cannot_hold_waits_listed`
(with an edit each way and the folder's rename),
`seed_20983_a_file_moved_below_a_folder_the_device_cannot_hold_waits_listed`,
`seed_20983_the_waiting_file_restarted_moved_back_or_deleted`,
`seed_20983_the_waiting_file_follows_when_its_folder_is_merged_with_one_here`
(the blocker's wake),
`seed_20983_the_waiting_file_renamed_on_the_device_loses_and_sends_nothing`
(the open point below: only that nothing is lost or sent), and the
limit, which passes before and after,
`seed_20983_a_move_into_a_folder_kept_under_its_old_name_is_followed`.

## 2026-12-04: a creation listed read-only, then Hearth's entry of exactly its name (the simulator's seed 21177; the lead's ruling; E66 in two rounds)

The ruling. The person makes `Café.txt` in a share without the right
to create (listed `read_only_create`); the web then makes a file of
that name. Sent decomposed, Hearth keeps it in NFC: exactly the
device's name, so neither E40 (another spelling) nor R4 (two items on
the device). It is E66's own sentence arriving in two rounds instead
of one: 3.5's creation row (Hearth keeps the name, the device's file
becomes a conflict copy), then the permission row for the copy.
Hearth's file comes down at the name; the device's file steps aside as
a conflict copy, listed `read_only_create`; nothing is sent. Equal
content is one item, no copy, the listing gone. A device's file in
another spelling stays E40's: never renamed.

The fault. E66's pairing (`pairs_in_read_only`) runs when the device's
creation is planned. Listed before the entry arrived, it was not
planned again: nothing in its own rows changes when Hearth gains an
entry of its name. The entry waited for it to step aside by its own
decision, covered by its listing, for good: never downloaded, never
listed.

The fix. The entry that finds such a holder has it planned again
before it waits (`Planner::stale_read_only_holder`, in
`check_local_target`; the way E48's folder wakes the file parked on
it): only when the holder is
listed `read_only_create`, is not already to be planned (`is_dirty`:
an entry planned before the holder in every pass would otherwise ask
again for ever), and its own decision would now be the pairing. So it
cannot repeat without a new change: once planned the holder pairs, and
a holder whose decision would be its listing again is left alone.

Regressions (`tests/unconverged.rs`):
`seed_21177_hearths_file_takes_the_name_a_listed_read_only_creation_held`
(ext4, APFS and NTFS rules),
`seed_21177_a_listed_read_only_creation_met_by_an_equal_file_or_a_folder`,
`seed_21177_an_entry_known_first_and_renamed_onto_a_listed_creation`
(the entry planned before the holder),
and the limit, which passes before and after,
`seed_21177_a_listed_creation_in_another_spelling_stays_e40s`.

## 2026-12-04: Hearth's entry at the name of a file the disk will not let the engine read (the simulator's seed 20925; I7, I8, I10)

The fault. After a lost database the device holds `f5.txt` with an
unsent edit, and the disk refuses the engine reading it (listed
`denied`); Hearth has its own `f5.txt`. The two cannot be paired
without the device's hash. Hearth's entry, planned beside the unread
file, got the pairing's "not ready" (`Planner::pair`), which takes a
node off the dirty set until its own hash arrives. The hash was the
other node's to bring: when the file could be read it was marked
dirty, stepped aside as the conflict copy and went up (right, I12),
and nothing planned Hearth's entry again. Its file was never
downloaded, the name stayed free on the device, and nothing was
listed, before or after.

The rule. "Not ready" is the answer of the node whose own hash is
missing, never of another. An entry of Hearth's whose name on the
device is held by the device's own file with no hash (a pass runs only
when no file waits to be read, so it is one the disk will not let the
engine read: listed `denied`, `in_use` or still being written) is the
name clash of that moment: listed `name_clash` with the holder
(`Planner::check_local_target`, before any pairing), so it is planned
again when the holder is read or goes, as every clash is
(`Engine::blocked_on`). Nothing waits unlisted meanwhile (I10): the
unread file has its own listing and Hearth's entry this one, both at
the one path. Once the file is read the creation rows decide as ever:
equal, one item; different, the device's steps aside as a conflict
copy and Hearth's file comes down.

Why a listing and not a silent wait on the holder: the core's I8 judge
counts Hearth's file at the place of a listed file of the device's as a
download owed (E66), so a wait there must be said.

Regressions (`tests/unconverged.rs`):
`seed_20925_hearths_file_comes_down_once_the_unread_file_of_its_name_stepped_aside`
(denied, and held open by another program),
`seed_20925_an_unread_file_equal_to_hearths_is_adopted_once_read`.

## 2026-12-04: a mount moved onto the person's folder (the simulator's seeds 21031 and 21045; the ruling on a mount at a deleted folder's name; E49, E62, I3)

The fault. Hearth moves a share the device already syncs (its folder
stands at `Team`) to the place `p2`, where the person has made a folder
offline. The planner knew "a mount's place" only for a mount with no
folder on the device at all (`Planner::pending_mount_places`), so the
person's `p2` was sent as a new folder of home (409 `exists`, twice,
then listed `refused`) and the share's folder, unable to move onto the
name, was listed `name_clash`. Nothing was lost and nothing went into
the mount, but two requests were refused and both listings were wrong.

The rule, which is the ruling of 2026-11-29 (E49, E62) for a mount that
moved instead of arriving: a mount's place counts for every mount whose
root is not at that place on the device.

- The person's folder there with anything in it stays as it is, listed
  `mount_place_taken`; nothing is sent. The mount's folder stays at its
  old place, goes on syncing both ways there, and is listed there with
  Hearth's place while it waits (`other_name`, R42 with R10: the
  listing `refused`, reason `mount_root, other_name:"<place>"`, as for
  a mount's folder the person moved); when the person moves theirs
  away, the mount's folder moves to its place, the person's goes up in
  home, and both listings go. An item Hearth then has at the mount's
  old name (another device made a home folder there, seed 21031 whole)
  is the name clash and waits, listed `name_clash`, with what is below
  it (R10); nothing of the mount's folder steps aside and nothing is
  merged into it; it comes down when the mount's folder has moved.
- An empty folder there is taken as the mount's: it is removed, only by
  the operation that fails on a folder that is not empty
  (`OpKind::RemoveLocalFolder`; never a check followed by a recursive
  removal), and the mount's own folder then moves to the place, with
  whatever unsent edits it holds. A file made in the empty folder
  between the look and the removal survives, and the folder then counts
  as one with content.
- A file of the person's at the place is listed `mount_place_taken`
  likewise.

The lead's ruling for the same root: "Where Hearth deleted the edited
file's folder and a mount then holds that folder's name, row B makes
the file and its folder new items of the person's; the folder at the
mount's place is then the case of the ruling of 2026-11-29: it stays on
the device with what is in it, listed mount_place_taken, and nothing is
sent, least of all into the mount (I3). The unedited rest of the folder
leaves by the ordinary rows. Point B.2 ('made new in home') does not
reach a name a mount holds."

Where: `Planner::pending_mount_places` (the place counts unless the
root stands at it), `Planner::check_remote_target` (the empty folder's
removal, the file's listing), `Planner::check_local_target` (the root
waits for the person's item). Regressions, all failing on the planner
before: the four `seed_21031_*` scenes (empty, with a file, a file
arriving before the removal, the mount's folder moving with an unsent
edit), `seed_21031_a_file_of_the_persons_where_a_share_is_moved_to_is_listed`
and `ruling_a_mount_on_the_name_of_a_deleted_folder_with_an_edit_sends_nothing`.
The listing with Hearth's place and the clash at the old name:
`seed_21045_the_waiting_shares_folder_is_listed_with_hearths_place` and
`seed_21031_a_home_folder_at_the_waiting_shares_old_name_is_the_clash_and_waits`
(both fail without the listing: the home folder waited with nothing
listed).

## 2026-12-04: no copy of a copy (the lead's ruling on the simulator's seeds 21101 and 43; I9, MQ10)

The ruling, from the plan's 3.5 in order. The device's change is "both"
(an edit, and a move of `f3.txt` to `p6`), Hearth's is an edit: the cell
is "A, at the local's new place". Hearth's version belongs at the
entry's new name and the device's content becomes the one conflict copy
beside it, uploaded as a new file; the person's move of the entry is
honoured and sent. The entry's new name is held on Hearth by another
file, so the name-clash rule applies to the moved entry: Hearth's `p6`
keeps the name and the entry steps aside under a conflict copy's name.
Row A comes first (the losing content takes the first name), then the
clash (the entry takes the next free one). Never a marker inside a
marker.

Two faults, each fixed where it was:

- The order. The planner takes the place step of a composite cell
  first; here the place step was the step aside (the name is Hearth's
  other file's), so the entry was renamed to the conflict name the
  losing copy needed, the move sent, and row A then made a copy of that
  conflict-named file. Now, in "A, at the local's new place", when the
  move's answer is to step aside, the content step goes first
  (`Planner::content_before_stepping_aside`): Hearth's version comes
  down at the file's place and the device's content becomes the
  conflict copy; the entry then steps aside and its move goes up.
- The name. `names::marked_name` read the end of a conflict marker's
  time (`.28)`) as an extension and put the new marker before it, and
  knew nothing of a marker already there. A name that carries a marker
  of the same word now gives the stem before it (`split_marked`): the
  new marker takes the old one's place, the caller's next number where
  that name is taken, and nothing inside a marker is an extension.

Regressions: `rulings::ruling_21101_a_moved_edit_against_an_edit_and_a_taken_name_makes_no_copy_of_a_copy`,
`names::tests::a_conflict_copys_name_is_never_marked_twice`. In the
scene the two names carry different times (each the time of the file it
was made for, 3.5.1), so neither is numbered; with one time the entry's
is ` 2`, as the unit test shows. Seed 43 has no scene of its own in the
core: by reading, its rows are a resync's row A (the device's content
set aside as a conflict copy, not yet sent) followed by the creation
row "file and folder" (Hearth's file moved aside for the person's new
folder, to the same conflict name, which Hearth knew nothing of); the
device's copy then met its own name on Hearth and nested. With the
name fixed it takes the next number. To be confirmed by the simulator.

## 2026-12-04: a held edit steps aside once (the independent re-review of f9904aa, review-core7)

Blocking finding: a file moved into a held folder and edited, whose
entry the web deleted and replaced by a new file of that name, was
renamed on the device at every pass, without end; the edit never
reached Hearth. Row B sent it up as new at its last synced folder
under the base's name (`Planner::place_onto_hearth`), where Hearth's
new file holds that name: two creations of one name, the device's steps
aside by a local rename. The next pass aimed at the base's name again.
The place now carries the name the item has on the device, so the name
sent follows the step aside: one rename, one conflict copy, uploaded at
the last synced folder. The other new branches send to the item's own
place on the device (B.1, B.2, B.4, B.5) or to the entry's folder under
the device's name (a conflict copy beside its entry), so none aims at a
name a step aside cannot change. Regression: the reviewer's scene,
`held_folders::rv7_q3_a_held_edit_whose_entry_was_deleted_and_replaced_by_a_new_file`
(fails before as `Settled::Unbounded`).

## 2026-12-04: a folder is known by its number and its birth time, also at its own place (seeds 20943, 20837, 20471); a returned mount's folder (20645); listings below a removed mount folder (20823)

- The fault (I3). A volume gives a freed file number to the next new
  item (ext4). The person deletes a mount's folder and makes a folder of
  its name: the new folder has the old number and a new birth time. The
  scanner knew a folder at its own place by the number alone, at two
  looks: 3.4 rule 1 in the read of the folder above, and the look before
  a folder is read as itself. So the new folder was the mount's: what the
  mount held read as deleted and was deleted on Hearth (20943, another
  person's file), and what the person put in it was created in the mount
  (20837, 20471). E70's guard (rule 2 never takes a synced mount's
  folder) was never reached, because rule 1 had already claimed it.
  Confirmed by the scenes on a test volume that reuses numbers; the same
  scenes pass on a volume that does not.
- The rule. A folder's identity is its number and its birth time
  wherever the scanner recognises a folder by what the disk reports:
  rule 1 and the look before a read (`Engine::folder_known_here`, new),
  rule 3 (`same_folder`, E36) and the store's index (`held_elsewhere`).
  A folder made again at a mount's place is then decided by the rules
  that were already there: the mount `mount_root_missing`, the folder
  the person's own, `mount_place_taken`, nothing sent into or removed
  from the mount (the lead's ruling of 2026-12-02). In home, rule 2
  keeps the node by the name, on every kind of volume alike: the
  folder's Hearth entry stays, what it held is deleted there, what is
  new in it is created.
- A volume without birth times, one rule (docs/core-design.md, "A
  folder's identity"): a synced mount's folder under its number at its
  place is the known one only while a known child is still inside it, or
  when the tree knows no child of it; any other folder at its place is
  the known one by its number, since rule 2 gives the same node either
  way. Two consequences, chosen and stated, for the lead to overrule if
  wanted: a mount's folder synced empty and made again is the mount's
  (nothing tells them apart); and a mount's folder whose known children
  are all gone at one read is taken as made again also when the person
  only emptied it in one go (listed, nothing deleted on Hearth), because
  the evidence fits a folder made again and nothing of a mount is
  removed on such evidence.
- Found on the way: the known-child test took a child's number alone as
  evidence, in E36's rule too. The numbers of what a deleted folder held
  are freed with it and go to the next items made, so the first file put
  into the folder made again had a deleted child's number and "proved"
  the folder was the old one (the scene of 20837 without birth times
  failed on it). A known child is now of the known kind and, a file, the
  known file by rule 3's own test (`is_known_child`), for both uses.
- Not changed, and why: the executor's looks before a move or a removal
  on the disk compare the number only. They ask whether the place holds
  another item than the planned one; a folder made again in that window
  at a home name is that name's node by rule 2, and a mount's folder
  moved in that window is decided by the read at its new place, by
  identity.
- Seed 20645 (I8, I10): a share leaves, the person deletes its folder
  (their own by R6), the share arrives again. The scans' note of a
  mount's folder gone (`absent_roots`) and the folder's pictures outlived
  the mount's absence, so the arrived share read as "its folder removed
  by the person": listed `mount_root_missing`, never made. When the same
  mount comes back at its place, the note and the pictures of a folder
  not on the disk go (`forget_removed_folder_of_returned_mount`; the
  disk is looked at, so a deletion not yet read is covered), and the
  share is made as any arriving one. A folder still on the disk is
  untouched: synced by content (R6).
- Its neighbour, read from E55 and R6: the folder deleted while the
  share is present (`mount_root_missing`), then the share leaves and
  arrives again. E55: nothing of a mount that left stays listed, and the
  hold no longer applies to a mount that left; R6 and R5: the mount that
  comes back is a root without history; and the ruling of 2026-12-02
  ends the hold with whatever drops the base, which the leaving does. So
  the share is made on the disk again. For the lead to confirm: the
  ruling's list of what ends the hold does not name "the share left and
  came back" in words.
- Seed 20823 (I10): a listing of an item inside a mount (a conflict copy
  listed read-only) stayed for ever after the person deleted the mount's
  folder with the item in it. An item that waits for its mount's removed
  folder has its listing ended by the planning pass, and the folder's
  one listing stands for the mount; a mount's folder found removed has
  what is listed of the mount decided again, since nothing else wakes an
  item whose rows did not change (`engine/plan_pass.rs`). If the folder
  comes back, the item is decided again and listed again when its reason
  holds. I1 owes nothing: the copy held the person's unsent edit and the
  person deleted it. The planner's rows are untouched; `root_absent` is
  now visible to the pass (one word).
- Tests: `tests/mount_folder_remade.rs`.

## 2026-12-04: a folder put in place of a file the mount will not delete (the lead's ruling on seed 21452)

A retype is a delete of the base node plus a create at the same name
(plan 3.5), and the rows for each apply. Where the mount's rights refuse
the delete of Hearth's file, the read-only delete row applies: the file
is downloaded again and keeps its name. The person's new folder then
meets the name-clash rule: the folder is renamed on the device to a
conflict copy's name and made on Hearth under that name with what is in
it. Where the mount gives no CREATE either, the folder stays on the
device, listed `read_only_create`. Nothing the rights refuse is sent;
Hearth's file is never moved.

21452 without CREATE: the folder cannot step aside onto Hearth, so it
stays on the device untouched at its name, listed itself with what is in
it; Hearth's file is untouched, listed as waiting for its name, and is
not brought down while the folder holds it.

The engine did this already; nothing changed. Pinned by two scenes
(`tests/held_folders.rs`, `ruling_21452_*`). What the second shows,
exactly: with no CREATE nothing is sent and nothing is brought down; the
folder stays at its own name, untouched, listed read-only with the file
in it, and Hearth's file is not downloaded while the folder holds its
name: it waits, listed `name_clash`.

## 2026-12-04: holds keep names and moves, never unsent content (the lead's rulings A and B, seeds 14152, 46119 and 28211)

Ruling A. An unsent edit goes up as an edit of the Hearth entry it was
synced from, wherever Hearth holds that entry now, with the contract's
version condition (I3). If that entry changed, it becomes the ordinary
conflict copy beside it. If it was deleted or moved away, it goes up as
new in home in its last synced folder, under the name the person gave
it on the device (the lead's confirmation on review-core7's note 1: a
rename the person made inside the held folder goes up with the
content). A folder listed
`mount_place_taken` is no exception: the folder stays listed and
waiting, only the move is held. Seed 14152's scene: offline, the device
edits `d2/n2` and moves `d2` into `Team`, while an admin's mount-move
puts the share `Team` onto the device's own folder: the edit goes onto
Hearth's `d2/n2`, only the move of `d2` stays held, and nothing new
appears on Hearth.

Ruling B (seed 28211).

1. Where the unsent edit's Hearth entry is now inside a mount this
   device does not sync (waiting for a place, held off, or its folder
   removed) because Hearth moved the entry, or a folder above it, there:
   the edit goes up as new in home in the file's last synced folder,
   under the name the person gave it on the device. A
   folder of that path that home no longer has on Hearth is made new in
   home for it, under the same name. Nothing is written into the mount
   (I3). Unchanged items below a moved folder follow the rows they
   followed before.
2. The same where the entry's last synced folder is gone from Hearth
   altogether.
3. Where the row that would carry the edit needs a right its mount does
   not give, the plan's permission rows of 3.5 apply exactly as written:
   an edit of a read-only file has Hearth's version restored at the name
   and the edit kept as a conflict copy beside it, listed; an edit of a
   file Hearth deleted where there is no right to create stays on the
   device untouched, listed `read_only_edit` (R9). In both the file or
   its copy is listed itself; it is never an unlisted wait behind a
   hold's listing.
4. A file the person made (no Hearth entry yet) inside a folder Hearth
   moved into a mount this device does not sync goes up as new in home
   at its path, the folder made new in home as in point 1. It does not
   wait for the mount.
5. Where a folder of the last synced path must be made new in home and
   Hearth has a file at that name, the plan's ordinary row for a new
   local folder against a Hearth file of that name applies, whatever it
   gives; no special rule.
6. A file in use behind a hold is the ordinary in-use row: listed
   `in_use` itself by the usual rule.

This replaces one point of the held-folder principle of 2026-12-03: a
move into a held folder still waits with it, but an edit of the moved
file no longer waits with the move. Contract (p)'s folder, refused
`e2ee_required`, is not under these rulings: an edit made inside it
waits with the move, as before.

What was wrong, and what the planner does now (`plan/mod.rs`):

- A file moved into a held folder and edited (the cells "move and
  upload" and "A at the local place") takes the place step first, the
  move, which waited for the folder: the edit waited with it, unlisted,
  for as long as the hold lasted. `Planner::hold_above` now names the
  topmost folder above a node that Hearth does not have, and whether it
  is held: listed, for a reason the slow timer does not try again, and
  not `e2ee_required` (contract (p): an edit made inside a folder
  Hearth refuses for the encryption policy waits with the move, so it
  never goes up unencrypted to the place it left; R-E2EE-MOVE,
  2026-11-30, stands). Then
  the content step goes first (`content_at_the_entry`): an upload to the
  entry's id under its version condition, wherever Hearth has it; the
  base keeps its place, so the move stays as it was, held. Where the
  entry changed too, Hearth's version comes down at the file's place on
  the device and the device's becomes the conflict copy of 3.5.1, which
  goes up beside the entry, in the entry's folder
  (`place_onto_hearth`, `folder_of_the_original`), not into the held
  folder's wait. Where the entry was deleted, the file goes up as new at
  the folder of its last synced place, under its name on the device
  (row B, sent to the base's folder); the
  base then records that place and the file's place on the device reads
  as the person's move, which waits. Where the last synced folder was
  deleted too and still stands on the device, it is made again on Hearth
  for the file (`last_place_of_a_held_edit`; row F) instead of being
  removed as empty.
- A file with unsent content below folders that are not held but not yet
  on Hearth waited for the folder it is in. A listing of the topmost one
  woke only that folder's own waiters, so the file slept through it. It
  now waits for the topmost one (`wait_at`), and decides again when that
  is made or listed.
- B.1: a mount that waits for a place (its folder never came to the
  device, the person's own item stands at its place, listed
  `mount_place_taken`) is not synced on this device, like the removed
  share (2026-12-03) and the mount held off by a name clash (46119).
  `Planner::place_holder` finds the item at the place and whether it
  holds it for good; the split of the `away` branch then gives Hearth's
  moved entry a node of its own that waits with the mount, and the
  device's picture stays in home: edited it goes up as new at its last
  synced path (row B), its folder is made new in home under the same
  name (row F), and unchanged items leave the device by the ordinary
  rows (Hearth holds them in the share). Before, the edit followed its
  entry and was written into the share. While it cannot be told yet
  whether the item at the place is the person's own, the moved item
  waits for that item.
- B.3: with the entry as the base has it and no right to update in its
  mount, a file inside a held folder takes 3.5's permission row as
  anywhere (`read_only_edit`): Hearth's version comes back at the name
  and the edit is kept as a conflict copy beside it. The copy is a new
  file: with the right to create it goes up beside the entry and nothing
  is left to list; without it, it is listed `read_only_create` itself.
  The lead's sentence: "A conflict copy made by the read-only edit row
  syncs as an ordinary file (I9): where the mount gives CREATE it goes
  up beside the entry and nothing stays listed; it is listed 'not
  uploaded: read-only' only where it cannot go up." The right to create
  is `upload_new`'s ordinary listing, unchanged.
- B.4 to B.6 needed no code of their own: a file the person made in the
  moved folder is a new file of the folder that stays in home, and goes
  up when the folder is made again; a file at the folder's name on
  Hearth meets the row for a new local folder (the folder keeps the
  name, Hearth's file becomes the conflict copy); a file that cannot be
  read is listed `in_use` by the scanner before any row is asked.

Scenes (`tests/held_folders.rs`): `ruling_14152_*` (two),
`ruling_a_an_edit_inside_a_held_folder_of_an_entry_hearth_changed_is_a_conflict_copy_beside_it`,
`ruling_a_an_edit_inside_a_held_folder_of_an_entry_hearth_deleted_goes_up_at_its_last_place`,
`ruling_b2_*` (two), `ruling_28211_*`, `ruling_b3_*` (two),
`ruling_b4_*`, `ruling_b5_*`, `ruling_b6_*`; and
`held_a_an_edit_inside_a_mount_place_taken_folder_never_goes_into_the_mount`
now expects the edit on Hearth's old place.

Not covered: a last synced folder gone from both sides (the person
removed it on the device too). The file's base goes with the folder's
node, so it reads as a new file in the held folder and waits with it,
covered by the folder's listing. A place in another mount than the
node's own is not sent to by these steps either (E58's copy across
mounts decides there).

Ruling C: finding 3 of the delta review, below.

## 2026-12-04: the delta review of 967222a (review-core6: findings 1 to 3, notes 4 to 6)

- Finding 1 (blocking): the split for Hearth's move of an item into a
  mount this device does not sync (`Planner::plan`, the `away` branch)
  asked only where the item is on the disk, not who moved it. A file the
  person moved out of a share into home, the share's folder then removed
  before anything was sent, met the same test: Hearth's entry was split
  off, the device's picture given to home with the share's base and no
  entry, and the ordinary rows removed the file from home as "deleted on
  Hearth". The branch is now taken only for Hearth's move in: the base's
  place is outside the mount. A base inside it is the person's move out,
  E58's cross-mount move: the device's picture becomes a node of its own
  (`split_local`), new in the mount it sits in, and the mount's node
  keeps its entry and base and waits with the absent root, so nothing is
  deleted at the old place. Regressions: `tests/held_folders.rs`,
  `rv6_*` (the reviewer's two scenes).
- Finding 2: an approval's items were removed for the finished
  operation's own node only. A folder's delete on Hearth is counted by
  the files below it, so their items stayed approved after it was done.
  `Write::DelNode` now takes the items an approval carried for the node
  it forgets, in both stores: a folder's delete forgets the files it
  took in its own result. `Engine::op_done` removes them for the
  operation's node and every member of a circle (an item of a running
  count stays: the denominator counts the files that left). The
  invariant of `engine/plan_pass.rs` says so. No schema change: no
  column is new. Regressions:
  `e59_a_folder_delete_approved_and_done_leaves_no_approved_item`,
  `e59_a_file_found_again_after_its_folders_approved_delete_goes_up_new_and_leaves_no_approved_item`,
  and the store contract's `removing_a_node_cascades`. A further
  removal in `op_done`, for the entries a folder's delete took, was
  drafted and taken out again: no test reached it (its mutant survived),
  and a build that panics where a node outlives its folder's delete ran
  the whole core suite and the properties at 20,000 cases without
  meeting one. Staged by hand (the device learns of a file moved out
  while the approved delete is under way), the planner sends the file's
  move first and the delete takes nothing of it.
- Finding 3: the test kit's Hearth placed a mount anywhere; contract (o),
  section 4, places a mount that arrives at a taken name under the first
  free numbered name. `FakeRemote::add_mount` now does (`arriving_path`),
  so no test builds a world Hearth cannot by that door. The ruling on
  seed 46119 is held by the reviewer's scene, a case twin on a
  case-insensitive volume
  (`ruling_46119_an_unsent_edit_moved_into_a_share_held_off_by_a_case_twin_goes_up_in_home`).
  The planner's branch for a mount's root whose exact place a staying
  item holds (E50's other half) is met only with data from before (o),
  or while the device's picture of the holder is behind Hearth's; it
  keeps a scene of its own in such a world
  (`e50_a_mount_found_on_a_synced_home_name_is_the_listed_clash_until_moved_off`).
- Note 4: the held-folder tests read the listings as they are (`listed`);
  the helper that folded two listings of one place into one is gone, so
  a second listing of a place-taken folder fails every point's test.
- Note 5: `Engine::placed_nodes` reads a node's picture only for a node
  the scans hold as missing (the only ones its answer is used for); a
  first sync reads none.
- Note 6: `Clock::boot_id` is asked for at every reading of the timeline;
  a host reads the id once and keeps it (env.rs; core-design, "What a
  host must do").

## 2026-12-04: a mount held off by a name clash, and Hearth moves into it (the lead's ruling on seed 46119)

The ruling: a mount waiting as `name_clash` is not synced on that device.
When the web moves a file with an unsent device edit into it, the edit
goes up as new in home at its device place, and Hearth's moved copy is
left alone; an unsent edit always ends on Hearth.

Checked with a scene (tests/held_folders.rs, `ruling_46119_*`: a synced
home file `Team` holds the place a share then takes). Two faults:

- The mount's root waited for the home file at its place, unlisted, as
  for a holder that would step aside; a synced item Hearth keeps at that
  very place never does, so the root was listed `Stuck` as a fault (E50
  had the reverse case, a mount's root holding a home entry's name). A
  mount's root whose exact place is held by an item whose place on the
  device is its place on Hearth is now the clash, listed `name_clash`,
  and looks again when the holder changes or goes (`check_local_target`).
- The item Hearth moved in followed its entry into the mount and its
  edit never went up. The planner's split for a removed share's folder
  (`root_absent`, the ruling of 2026-12-03) now covers a mount whose
  root is held off this way (`root_held_off`: no picture, no base,
  listed `name_clash`): Hearth's entry gets a node of its own, which
  waits with the listed root; the device's picture stays in home and,
  edited, goes up there as new (row B). The rest of such a mount waits
  with its listed root, as before.

## 2026-12-04: an operation's end removes its node's approved items, about that node only

The benchmark of b520032 against 94c6721 (seven alternating rounds on
the bench machine) showed the head slower on disk by a third, with the flushes of
a first sync of 5,000 files near doubled at both sizes (5,131 to 10,180
at 1,000 in flight, 6,052 to 11,101 at 50): one more flush an item made.
The cause: a754a2d's `Write::DelApprovedMassCounted(node)`, written with
every finished operation (E59), was scoped as `WriteAbout::Everything`,
so the next call to the outside after every finished operation flushed
first. The write removes only that node's approved items, in every mount
and side; no unapproved count changes, so no question about another node
can depend on it, and the node's own calls still wait for it (the same
batch's `DelOp` names the node anyway). It is now about its node, as
`PutRemovalApproval` is; the engine's rule and the store's witness both
read it from `Write::about`. Regression in engine/durable.rs: another
item's transfer goes ahead of such a write, the item's own does not.

## 2026-12-03: a share whose folder the person removed, and Hearth moves into it (the lead's ruling, built)

- A share whose folder the person removed on the device (listed
  `mount_root_missing`) is not synced on that device. When Hearth moves a
  home item into it (contract 6.6 rule 4 gives the node the share's
  mount), the planner treats the move as one to a place this device leaves
  out, as R21 (b): Hearth's entry gets a node of its own
  (`split_remote`), which waits with the share, unlisted, so nothing ever
  comes down into the removed folder; the device's picture, still where
  it was on the disk, goes back to the mount around it there. Left as
  synced it leaves the device by the ordinary rows (the content stays on
  Hearth in the share, R21 part 2); edited before the device learnt of the
  move, it goes up as new in home (row B). An item the person made inside
  a moved folder goes back with it. Before, every such node waited on the
  missing share folder for good. Tests: `tests/held_folders.rs`, `held_b_*`.

## 2026-12-03: the held-folder principle, checked; a place-taken folder listed once

- A move into a folder held out of sync (refused `e2ee_required`, or the
  person's own folder listed `mount_place_taken`) waits with that folder;
  the folder's one listing covers the move (Hearth's old place left as it
  is, not downloaded), a parent delete held back by it and Hearth-only
  items below the old place. When the folder is made on Hearth or freed,
  the move goes first, then the held delete, by the ordinary rows; nothing
  goes into a mount from inside a `mount_place_taken` folder. The engine
  did this; tests for each point and both kinds: `tests/held_folders.rs`.
- One fault found: a `mount_place_taken` folder was listed twice, by the
  person's folder and by the mount's root (`Planner::pair` listed both).
  Now only the person's folder is listed; the root waits for it, unlisted.

## 2026-12-03: E63, E66, E71, E72, E73 (the simulator's runs 11)

- E66: in a folder the device may not add to, a creation of the device's
  at a name where Hearth has its own entry with no base (after a restore
  or a share's return) is paired with it before it is listed
  (`Planner::pairs_in_read_only`): equal, one item; different, the
  device's steps aside as a conflict copy, which is listed
  `read_only_create`, and Hearth's comes down at the name. It was listed
  at once and Hearth's entry waited on it, unlisted, for good. Only for
  Hearth's entry of exactly the device's spelling: another spelling in a
  read-only folder stays E40's (the device's item is never touched).
- The core's own I10 judge (`guarantees::listed_nodes`): a mount's root
  that is on Hearth only and waits at the place of a listed folder of the
  person's is covered by that listing, with what is below it (the
  held-folder ruling's one listing). No other node is covered by a place:
  Hearth's file at the place of a listed file of the device's is a
  download owed (E66's fault, which the simulator's world judge passed).
- E71: a commit takes a node whose picture it writes as seen on the disk,
  so no longer missing. A picture that changes only the node of the folder
  above (a merge of that folder with Hearth's folder of its name) is
  bookkeeping and is no longer taken as a sighting (`placed_nodes`). A
  folder the person moved and then deleted stopped being missing when a
  restore's resync merged the folder it had been in, and was made on
  Hearth at its new place.
- E72: R44's join also makes a folder kept for an item that cannot sync
  (`holds_listed`) the folder Hearth makes or moves to its name, when the
  item it is kept for was edited since its base (its content known and
  another): Hearth's delete of it lost to the edit (row B), so it lets go
  of its base and is the person's creation in the joined folder, sent once
  it can be read. An item left as synced keeps the join waiting until it
  goes: Hearth's delete of it stands, and the kept folder is no folder to
  join, so Hearth's folder is the listed name clash it was before. (A first
  build waited on such an item, unlisted, for good: the properties at
  20,000 cases found it, regression
  `props::regression_a_case_twin_moved_out_of_a_folder_deleted_and_made_again`.) A base is never rewritten to follow
  the join (a first build did, and the model's I3 judge, rightly, read it
  as the device taking up content neither side then held there).
- Found with E72's scene (I7): an upload whose read the disk refused
  (`denied`) read its folder before it was planned again, a rule E57 made
  for a file not where the tree has it. The read planned the same upload
  again, refused again, for ever. Now only a file not found (`NotFound`,
  `NotAFolder`) has its folder read (`exec::not_there`); a refused read is
  listed and waits, as before E57.
- E73: the person deleted a file and made a new one at its name, which the
  volume gave the deleted file's number (inode) again, as ext4 does. E58's
  guard (`moved_copy_not_sent`) held the delete back for "the moved copy
  not yet sent", found by that number, and the new file's upload waited
  for the name the delete frees: both were listed for good. A copy moved
  where Hearth cannot follow is always in another mount (a move within one
  mount keeps its node by the scan's rule 3), so the guard now looks there
  only. The core scene first missed the case: the test kit's disk gave the
  new file a new number; the regression makes it reuse the old one.
- E63 does not reproduce at this head (it replays "ok" on the simulator;
  its fix came with E64's); its scene is a core regression.

## 2026-12-03: every timer runs on the engine's own timeline (E65, the lead's ruling)

- Retry timing uses the device's monotonic elapsed time, never wall time.
  Before, timers were wall moments and a clock seen moving back brought a
  list of them forward to now (`mind_the_clock`); the transfer backoff of
  a download whose bytes arrived altered was not on that list, so with the
  clock set back three years the download waited three years (the
  simulator's quick seed 20511).
- Now every timer (backoffs of requests and operations, a mount held
  back, the transfer backoff, the slow timer and the listings it reads,
  missing items' quiet periods, the rescan, the space check, the orphan
  temps' retry, the ack period, a lock's end) is a moment on
  `engine::timeline::Timeline`, which starts at the wall clock and moves
  with `Clock::monotonic_ns` only within a boot; across boots the host
  cannot tell apart it moves by the wall clock's forward steps only. It
  never goes back. `mind_the_clock` is gone; a network change still makes
  every backing-off operation due.
- What is kept in the store on the timeline (an operation's next try, a
  listing's times) reads as a wall time after a restart, since the next
  run's timeline starts at the wall clock; a start already makes every
  operation due and a listing "from the future" due, so a clock set back
  between runs strands nothing.
- Wall time is read only for dates: conflict copies' and transient names,
  recovered files' dates, the mtime of a file Hearth dated zero. The
  times handed to a host (`Idle::wake_at`, `WaitOutcome`'s `until_ns`
  and `retry_at_ns`, `OpView::next_try`) are wall moments: the timer's
  delay from the clock's present reading. Their types are unchanged.

## 2026-12-03: an aborted upload whose join landed is the device's own write (E74)

- Contract 10.6: once Hearth has answered an abort, no file of the session
  can still appear, but a finish that was already making the file visible
  is waited for, and its file stays. The engine left the journal at that
  answer and took the file, when it arrived by the feed, for somebody
  else's change: the person's newer edit became a conflict copy of the
  device's own earlier content (the simulator's quick seed 20671).
- Now an upload whose abort was answered, and which was not given up for a
  refusal, is settled as a write whose answer was lost (8.5): after a feed
  round that began after the abort's answer, an entry holding exactly the
  hash the session sent is this device's own write and becomes the base,
  and the newer edit goes up as its next version; anything else, nothing
  was made, and the node is planned again as before. The abort is not
  asked again while the round is awaited (in memory; a restart asks once
  more, answered 204).

## 2026-12-03: an encrypted top folder at a path Hearth refuses (the lead's ruling, checked)

- Listed exactly once, by the refusal that decided its fate. Sent, it is
  the code Hearth answered (`e2ee_required` or another). Held back by the
  engine for a known path refusal (`names::remote_refusal`, checked in
  `check_remote_target` before anything is sent), it is that refusal's
  listing (`name_refused`), with no `e2ee_required` listing, since the
  policy is never asked. Nothing inside is listed in either case: it waits
  inside the listed folder. The engine already did this; the regression is
  `ruling_an_encrypted_top_folder_at_a_refused_path_is_listed_once_by_its_refusal`.

## 2026-12-03: a mount's folder moved or renamed on the device (the lead's ruling)

- The move is never sent (contract 5.2, 403 `mount_root`); the engine
  never sends a move, delete or retype of a mount's folder. The folder is
  not moved back either (it was, by `move_local`, before): it stays where
  the person put it, and everything in it syncs by identity through it, as
  R10 has it. Moving it back sends nothing and ends the listing. Moved
  into another mount's folder it is still its own mount's. If the mount
  leaves while it is moved, R6 lists it where it is. A folder still where
  its base has it follows a move Hearth made, as before.
- The listing: one, on the folder where it is, kind `Refused`, reason
  `mount_root, other_name:"<Hearth's place>": ...`. For the lead: the
  ruling's text ("listed `other_name:<Hearth's place>`, with Hearth's root
  listed `mount_root`") is built as this one listing carrying both codes;
  a second listing by path at Hearth's place, where nothing is on the
  disk, is not built; the lead to say if one is wanted.

## 2026-12-03: a mount's folder deleted on the device (the lead's ruling, E70); place listings follow the place (E64)

- The lead's ruling of 2026-12-02 on a mount's folder deleted on the
  device, as built:
  1. The deletion is never sent. The mount is listed `MountRootMissing`,
     and its folder stays absent, not made again for anything Hearth
     brings, until the person asks to sync the share again, the database
     is lost, or a replaced root is confirmed (each drops the base). The
     hold is durable: a mount's folder with a base and no picture on the
     disk is missing (`Planner::root_absent`), not only while the scans'
     note in memory (`absent_roots`) lasts, and every node of the mount
     waits for it.
  2. What the person puts at the mount's place, a file or a folder, full
     or empty, is theirs: listed `mount_place_taken`, and nothing of it
     goes into the share. By file identity (E70): 3.4's rule 2 (same name,
     other file id, the same node) never applies to a mount's folder this
     device synced (one with a base; a folder taken after a lost database
     and not yet synced keeps rule 2, so Q1's adoption by content stands,
     review 2026-12-01 R-G11a). A
     folder made there under another file id is a new node; the mount's
     folder lets go of the name (its pictures and those below it go, its
     base stays, so nothing of the mount reads as deleted).
  3. If Hearth then moves the mount away, the person's item at the old
     place is planned again (the mounts answer marks it) and goes up into
     home; the mount at its new place stays `MountRootMissing`.
- E64, I10: a listing of an item's place (`name_clash`,
  `name_not_holdable`) is the planner's, decided afresh on every pass, so
  one that now waits with no such note has left it, and its listing ends
  (the web moved a clashing file into a folder listed itself, which
  covers it).

## 2026-12-03: R52 has no exception but E61's (E69); a file's birth time decides a move (E67); nothing is made on the disk in a root not ours (E68)

- E69, the lead's ruling on R52: a replace on a mount without versions, a
  delete on a mount without a trash, and every removal Hearth reports
  `deleted` go to the computer's trash, with no exception. E61's "a current
  file on Hearth holds the very content" counts only for a `trashed`
  removal on a mount without versions. Before, a file renamed on an outside
  storage's far side (reported `deleted`) was removed for good because the
  web had copied its content to a name the device ignores, on a storage
  that keeps no versions. Outside R52's cases the check stands, because
  Hearth reported no removal and the node's own entry is still current: a
  folder the person stopped syncing (finding 9), and a file the web renamed
  into a name the device leaves out (R21 part 2, E34; the planner notes the
  split in memory, `Engine::split_off`, and a restart that forgets it sends
  the file to the computer's trash, the safe side).
- E67, plan 3.4 rule 3, widened for files as E36 did for folders: a file
  found under a known file id at a new place is that file when both
  readings have a birth time and it is unchanged, edited or not; a reused
  inode has a new birth time. Without birth times, size and mtime must
  match as before. An edit and a rename made while nothing watched, against
  a rename on the web, is then cell both / move (C, then upload: Hearth's
  place wins and the edit goes up as the entry's next version); read as a
  delete and a creation, it was uploaded new and the web's renamed entry
  was deleted on Hearth. `held_elsewhere` pairs by the same rule. For the
  lead: the plan's 3.4 rule 3 text names birth time for folders only.
- E68, I6: a folder made on the disk (`MkdirLocal`) waits for the root
  check before it runs, as a download does. Made in a root that replaced
  the real one, it was recorded as synced, and when the real root returned
  without it, the record read as the person's delete and went to Hearth.
  One marker read per such operation.
- E62: an entry with no parent in an answer or a refusal is a mount's root,
  and it is that mount's (`mount_of_answer`). Hearth's 409 `exists` to a
  creation at a mount's place names the mount's root (contract (o)); taken
  for the node's own mount, the share's root became a home entry with no
  place, and the engine planned it for ever. A parentless entry of a mount
  not yet known is not taken in: only the mounts answer brings a mount.

## 2026-12-03: listings of a mount end with it (E55); a place not synced (E54)

- E55, I10: when a mount leaves, nothing of it that is off the disk stays
  listed. Its folder the person deleted (`MountRootMissing`) and its items
  gone from the disk lose their listings in the batch that records the
  leaving. R6 lists a left mount's folder (`MountGone`) only while the
  folder is on the disk. The planner's `absent_roots` hold no longer
  applies to a mount that left.
- E54, plan 3.13: an item of the person's at the place of a mount this
  device does not sync (an "ask" mount never allowed, or one whose yes a
  lost database forgot) is a place not synced. It is listed `NotSelected`
  and left alone, never taken as the mount's root, and never `Stuck`
  waiting for a root that does not come.

## 2026-12-02: an approval carries its items for the change approved only (E59, MQ12)

- R1 counts "between two confirmations". The approval kept every item it
  covered as counted until the count ended (a quiet day), so that the
  approved change, planned again after a refusal, a restart or a resync,
  was not asked about again. But the same file's next change was skipped
  too: sixty files replaced and approved, then fifty-one of them removed
  (the simulator's quick seed 20119), went with no question.
- Now each item records the kind of operation it was counted for, and an
  approval marks its items as carried (schema 14, the columns
  `mass_counted.approved` and `mass_counted.kind`, `tree::MassItem`). A
  carried item is skipped only when the same kind of operation is planned
  for it again; any other change of it (a removal where a replace was
  approved: the simulator's MQ12, a folder renamed on the web and removed
  by another device) counts afresh and replaces the carried item. A
  carried item also leaves in the batch of any operation of its node that
  is done, so a later change of the same kind counts afresh too. Carried
  items are not among the next count's items or its denominator. One
  write more in every operation's last batch, found by a partial index on
  the node.
- The lead's ruling: R1 counts files, so a file replaced and then removed
  within one count is one file. An item counted since the last approval
  is counted once, whatever its next change.
- Considered and not taken: forgetting the items at the approval (the
  approved plan, carried out over many passes, would be asked about
  again: `a_mass_deletion_larger_than_the_operations_budget_pauses`), and
  forgetting any item when its operation is done (a file replaced and
  then removed in one count would count twice, against the ruling).
- A limit: an approved change overtaken before it runs by a change of the
  same kind (a second web edit of a file whose approved download was
  dropped) is not counted, once, until an operation of its node is done
  or the count ends. Before, every later change was skipped that way.
- The store's trait changed (`Store::mass_counted` answers
  `Option<MassItem>`; `Write::PutMassCounted` takes the kind;
  `Write::ApproveMassCounted`, `Write::DelApprovedMassCounted` are new):
  the simulator's store wrapper (crates/sim/src/store.rs) must follow.

## 2026-12-02: R52 widened, a `trashed` removal on a mount without versions (E61)

- The lead's ruling on the simulator's seed 7122 (E61, I1): a `trashed`
  removal on a mount that keeps no versions also goes to the computer's
  trash, unless the device can show that Hearth's trash holds the very
  content it is removing. This widens R52's list of removals that go to
  the trash (the entry of 2026-11-28 below).
- Why: the marker names the entry, not its content, and the feed gives an
  entry once, at its latest change. The web replacing a file and then
  deleting it reaches a device as the `trashed` marker alone; on a mount
  without versions the replaced content is nowhere on Hearth, and a
  device holding it may hold the last copy anywhere.
- What the device can show today: the contract carries no hash on a
  marker and no listing of the trash (the hash check answers for current
  files only, section 12). So the one proof is a current file of the mount
  holding the very content (`a_current_file_holds`, asked at that moment);
  otherwise the file goes to the computer's trash. A plain delete on such
  a mount thus leaves a second copy in the computer's trash: the cost the
  ruling accepts. On a mount with versions the marker suffices as before
  (the replaced content is a version of the trashed entry).
- R37 stands: "Hearth's trash has it" is still recorded only from a
  marker; the mount's `versions` flag only narrows when that record is
  enough. A node whose mount has left counts as a mount without versions.
- Regressions: tests/e61.rs (the scene, a plain trash, a current file
  holding the content, a mount with versions).

## 2026-12-02: the delta review of b520032 (review-core5, H1 to H11), the NTFS ruling and E58

- H1, I10: a listing by path never stays where nothing is. One read that
  finds several folders moved (a folder, and in the same moment a folder
  inside it moved out) moves each listing with the deepest folder that
  covers it, once (`scan::move_path_listings` takes all the read's moves).
  And the root of it: a folder read drops every listing below a name the
  folder no longer holds as a folder, whatever left it there (a removed
  folder left its listings for good before). A folder that comes back
  has a new change time from its move and is read through; one that came
  back with nothing changed is listed again by the next full scan, so no
  extra read was added for it.
- H3, R44 widened (as built, for the lead to confirm): `leave_old_place`
  passes on only files left as synced. Every other item keeps its node
  and its entry and follows by a move on the disk: a changed file (its
  edit goes up as the entry's next version; passed on, it went up as a
  conflict copy beside Hearth's unchanged copy, against I9's "one per
  losing version"), a folder (whole, with its ignored items, as any folder
  Hearth moves; passed on, its ignored items stayed behind at the old
  place, listed, with the old folder), and an item the person moved in
  (its base elsewhere: the person's move stands, the old folder staying
  for it and made again on Hearth as any folder Hearth deleted that holds
  one; passed on, its base was rewritten and the move undone). The first
  is the ruling's text and the third the check the code had; the second
  changes the ruling's text (folders were passed on), because the scene
  shows the passed-on form leaves debris listed for good. The split base's trash marks are cleared as the rule
  for a node with no entry; R-R44d is equivalent today (a node with an
  entry has neither mark).
- H5, R53: an operation E52's hold drops (still `Planned`) plans again
  every node it had in flight (`nodes_in_flight`), each member of a
  circle; its own node alone left the others unplanned for good.
- H6: what a resync keeps from Hearth's past. The store's listings of the
  mount's nodes from refusals before the restore (`Locked`, `Quota`,
  `ScanUnavailable`, `Refused`, `HashMismatch`) and `quota_full` by owner
  stay. Each only delays a write (later, never sooner, to the slow
  timer's next try at most); none names an id, a base or an operation, so
  R22's "nothing held of the mount is used again" holds, and I3 with it.
  The listing is the person's to see until the next try says otherwise.
- H9, MR16: a name is judged in NFC first on every volume, a case and
  normalisation sensitive one too (the rule lives in the name check, not
  the volume's rules); the reviewer's scene is kept
  (`review5_mr16_on_linux`).
- H10: 42a6c86's flag that skipped Q1's marker read is gone. It kept a
  second copy of a store fact for a gain the reviewer measured as within
  noise; the plain form wins (AGENTS.md).
- R-E52a and R-G11a are equivalent today, said at the code: a node takes
  a new id only with no entry before it (its creation, which ends the
  hold, or its trash mark, which brings the same id back); and once a
  share's root has a local picture, any folder read at its name is the
  root's by the scan's rule 2, so Q1 is not asked about the place again
  before the root's base, its next pass. Each check keeps the rule's
  words, and holds if a later way breaks the reason.
- The lead's ruling on NTFS (2026-12-01): the engine may try to move a
  folder that holds a file in use. Where the system refuses it (a sharing
  violation, `FsError::InUse`), the move waits as 3.10 says for an item in
  use (the backoff once, listed `in_use` at the second refusal, the slow
  timer and a read of its folder after that) and is never forced; the
  file in use is never changed, lost or overwritten. The test disk pins a
  folder above an open file on a volume with Windows' rules
  (`FakeFs::open_files_pin_folders`). Building the test found a loop: a
  refused step asked for a read of its folder, and that read, a hint for
  what is listed in use, planned the refused step again at once, for
  ever. A step refused for an item in use now asks for no read
  (`Fail::rescan`): the disk refused it whole, and moved nothing.
- E58, I1 (contract 9.5, plan 4.3): a move to or from external or remote
  storage is an upload there and a delete here, in that order. A remote
  delete of a synced file waits while the file's copy on the device (the
  node whose local picture holds the base's file id) has no base of its
  own, and a folder is not deleted in one request over such a file. On a
  mount with no trash the first order lost the bytes from Hearth at a
  crash between the two. A file id the volume reused for another file
  only delays the delete until that file is sent.
- Contract (r) (Hearth 48b8c555, docs only): the engine never restores,
  and meets a restore only as the feed's upsert of the same id, at its
  own name or its restored name; the node that held the id takes it there
  by the ordinary rows. The test kit's restore now takes the restored
  name, and refuses (409 `exists`, nothing changed) where that is held
  too. The pin waits for contract (s), as the lead asked.

## 2026-11-30 (later): the delta review of 32cc9dc (review-core4, G1 to G12)

- G1, R22: a resync of a mount (`drop_held_of_mount`) drops every hold a
  refusal of Hearth's past set on the mount's nodes: the E23 hold, in
  memory and in `MetaKey::RefusedEntries` (written by `commit` with the
  resync's batch), a lock's end, a move refused for rights, a circle's
  step-aside choice, a count of failed hashes (it names an etag), and,
  for each operation of the mount, the reason it was to be listed for
  after its abort, its circle's refusal and its wait for the feed's echo.
  Each node is planned again from the listing, as after a restart.
- G2, the lead's ruling (the stricter way): the witness names a base's
  place on the disk too (the base's folder's path and its name), as the
  engine's rule counts it (`durable::places_of`): exactly, never what is
  under it. What lies under a folder's old place is under whichever
  folder holds that place now, which the engine counts by its node; the
  first form, "at or under", failed all five random-run properties at
  20,000 cases on calls under a folder made again at a name whose old
  holder's base was pending (kept as
  `regression_a_call_under_a_folder_whose_old_name_a_pending_base_held`).
  A download's rename
  into such a name always follows its own `Swapping` row's flush, so the
  scene that reaches it is an upload's chunk read at a name whose other
  holder is a base alone (`review4_g2_...`).
- G3: the E23 watch keeps its own list of codes, written from the
  contract's table (sync-api.md 14.2), and a test holds it equal to the
  engine's over every word of the contract. One shared list ended the
  drift but made the outside check blind to the engine's own mistakes.
- G5: a step whose write met one of R46's codes (423, 507 `quota`, 503
  `scan_unavailable`) ends durable, as an E23 code does: the listing is
  what keeps the item to one write a period across a start, and a power
  cut that took it made the next start send the write again at once.
  Refusals are rare; the flush costs nothing that counts.
- G6: the aside arm of the temp exception stays, as a guard for a state
  the engine does not reach today (an aside place is written only after
  `Swapping`, which already ends the exception); said at the arm.
- G9: a start sets R46's per-item timer from the listings (`last_ns`
  plus the period), so an item listed for a lock, a quota or a scan is
  tried a whole period after its own refusal, not a period after the
  start. A lock's `until` is kept in memory only; after a start that
  retry comes at the period instead: later, never sooner.
- G11: Q1's marker (`MetaKey::LostDatabaseMounts`) loses a mount's line
  once that mount's root holds its place on the device as synced (Q1's
  adoption, or a download that made the folder), checked once a
  planning pass; with the last line the marker goes (the home mount's
  line goes at once: its place is the sync root). A folder at a mount's
  later place is then the person's, as on a store that lost nothing.
- G12: what is listed by path inside a folder the person moves follows
  the folder in the batch of the read that finds the move, as it follows
  a folder the engine moves (E53).
- E52 again (found when mutant V9 survived on f764c66): a hold read back
  at a start ends without a request when the feed has already brought
  news of its entry (the node's picture no longer holds that id), and
  the node is planned again from the picture as it is. Read anyway, the
  gone entry answered 404, which `fail_op` took for the new request's
  folder; no feed explains that, and the mount was resynced whole for
  nothing (it was so since E52's fix; `review_e52_...` now also counts no
  listing). V9 (the hold kept after a 404 to the read) then only costs
  reads until the feed's removal arrives, which ends the hold: bounded,
  and no test can tell it apart.
- V11 (F6's second mark cleared at a restore) is equivalent: a node is
  found again by a returning id only through its trash mark (or as a
  mount's root), so `trashed` is set whenever `removed_alone` is; a
  `deleted` marker's id never returns. The test of both marks stays as
  the rule's statement, with that reason beside it.

## 2026-11-30: a kept folder becomes a folder Hearth moved onto its name (R44 widened, the lead's ruling)

- The case (property `random_changes_with_an_ignored_name_and_a_share`
  at 20,000 cases): a folder kept on the device for its ignored files
  (`kept_for_ignored`, Hearth deleted it) and a folder Hearth moved onto
  its name. R44's merge covered only a folder made there, so the moved
  one was listed `name_clash` for ever.
- The lead's ruling: R44's merge applies whenever a folder arrives at
  that name on Hearth, made there or moved there. The device's kept
  folder becomes Hearth's folder at that place; Hearth's contents come
  into it by the ordinary rows; ignored items are never touched (R16);
  the `kept_for_ignored` listing ends and nothing is listed `name_clash`;
  anything else in the kept folder that is not ignored follows the
  creation rows (equal content adopted, different content a conflict
  copy).
- As built (`Planner::leave_old_place`): the folder's old place on the
  device passes to a node of its own with the base and no entry, so it
  reads as deleted on Hearth and goes once empty, and nothing of it is
  made on Hearth. Each item in it the device left as synced passes the
  same way, its node keeping only its entry, so it meets the kept
  folder's contents as a creation does; an item the device changed keeps
  its node and follows the folder by a move, its change going up.

## 2026-11-30: a synced item moved into a refused top folder waits with it (R-E2EE-MOVE)

- The lead's ruling on the simulator's seed 173
  (`re2ee-a-synced-file-moved-into-a-refused-top-folder`): a synced item
  the person moves on the device into a top folder Hearth refused
  `e2ee_required` waits with the folder.
- It is not a delete: Hearth's old place is left as it is, not deleted,
  not downloaded back, and not listed on its own. The folder's one
  `e2ee_required` listing covers it.
- When the folder is made (the policy lifted, contract (q)), the move
  goes as an ordinary conditional move that keeps the entry.
- The person's delete of the waiting folder is their delete of what it
  holds, by the ordinary rows. Moved back out, nothing is sent.
- The engine already did this (the move waits for its parent folder's
  entry, 3.5); the regressions in tests/p_e2ee_required.rs (`re2ee_...`)
  hold it.

## 2026-11-30: R46's period counts from the item's refusal

- R46 allows each item listed for a lock, a full quota or a scan one
  write per period of the slow timer, and one more at a lock's `until`.
  The slow timer ticked a period from the engine's start and tried every
  such item at each tick, so an item refused just before a tick went
  again at once: a quarter of a period after its refusal in
  `r46_the_period_counts_from_the_items_refusal`.
- Now such an item is tried only once a whole period has passed since
  its last refusal (the listing's `last_ns`), and the engine wakes at
  that time (`next_slow_retry_ns`), so no item waits longer than a
  period either. Other items the slow timer tries (in use, a hash
  mismatch) keep the tick.
- The test kit's watch (E23) allowed no repeat of a 423 at all, and
  counted R46's own retry as one. It now has the clock and the period,
  and accepts a locked write again with no news only as R46's retry: a
  whole period after its refusal, or at the lock's `until`. Sooner is a
  repeat. 507 `quota` and 503 `scan_unavailable` assume nothing of the
  state and stay outside the watch; the r46 tests count them.

## 2026-11-30: the delta review's rulings, as built (F1 to F7)

- The witness counts every row again (F2). At 2b41769 the witness stopped
  counting dirty marks, waits and listings to pass the property failure
  `regression_a_stat_with_a_batch_pending_on_its_path`, where a
  download's `stat` of `b/g.txt` went ahead of a batch that only parked
  the person's new `b/g.txt` (`Wait`). That made the witness weaker than
  the rule, and on a listing of a path (wide for the engine) weaker than
  the engine. The stricter way was taken: the witness counts every row as
  `Write::about` says, and the engine counts the same rows, noting the
  places of every item a pending batch wrote any row of (its local
  picture's, its base's and its remote picture's). The regression now
  passes because the engine flushes before that `stat`, which the witness
  checks; it fails with the engine's old reading (shown).
- An upload or download in `Aborting` gets no go-ahead (F1). Of the two
  ways the review gave, this one: the transfer row does not record the
  session's target, and an abort is rare. The footprint's other states
  name only their node's own entry or the place they go to: a session's
  target is replaced only by a resync, which turns the upload `Aborting`.
- A start does not plan again an item listed for a lock, a full quota or
  a scan Hearth could not make (F3): R46 allows one write per slow period
  for such an item, and nothing Hearth can tell ends a lock; planning it
  at a start sent the refused write again at once, after any stop. The
  E23 hold (the entry read before the refused request goes again) is kept
  in the store for nodes with an entry, and read back at a start as a
  hold on every write of the node: answers that cannot be true bring no
  news through the feed, so the start's feed round could not stand for
  the read. One list of the codes (`failure::refuses_the_assumed_state`),
  412 `epoch` and 423 `locked` with the rest.
- R8 reads the feed (F6): a `trashed` or `deleted` marker naming an
  item's own entry marks its base (`SyncedRow::removed_alone`, schema
  13); such an item, or one whose folder on the way up was so marked, is
  cell D. A base of an older schema is unmarked, which keeps the item (R8
  as before): nothing is lost by the upgrade.
- Q1 as ruled (F7): only after a lost database, only for the mounts of
  the first mounts answer after it (`MetaKey::LostDatabaseMounts`, written
  empty at the start that found the marker without a store, filled by
  that answer); names compared exactly in NFC; the folder and everything
  in it linked with their bases in one batch, so the comparison and the
  link cannot be split by an edit.
- No end-to-end scene reaches the Hearth place of an upload (D12): every
  batch that gives or takes a Hearth place is the feed's or a listing's
  (wide, as they move a cursor), or an answer to one of the engine's own
  writes, which the planner orders against the upload. The condition is
  kept as a guard and checked by its unit case
  (`an_upload_waits_for_a_batch_that_gives_its_place_on_hearth`). The
  disk's places (D3, D11, D13) are reached end to end.

## 2026-11-29: `e2ee_required` waits for the home mount's `policy` item (contract (q))

- The coordinator's ruling, written as contract (q) (Hearth 30e598d8):
  no timer retries a folder refused `e2ee_required`; the home mount's
  feed says when the person's policy changes, and the device retries
  each such folder once then, and once after a listing of the home mount.
  R25 stands for every other refusal. (The lead's slow-timer ruling was
  withdrawn before it was built.)
- Its own listing kind, `e2ee_required` (the lead), listed once, as the
  folder. The listing is what holds the folder; the retry takes it away
  in the batch that moves the cursor past the item.
- A rename at the top of home is no retry: the policy refuses it alike.
  A move into another folder is not what the policy covers, and goes.
- An item that says `required` brings no retry (6.6 rule 10 lets it be
  skipped): it would only be refused again.

## 2026-11-29: the lead's rulings Q1 to Q3 on a mount's place, and on the Swapping flush

- Q1 (narrows the ruling on E49, below, for a lost database, I12): a
  folder at a mount's place whose every item is the mount's at the same
  path, each file with the same known hash on both sides and each folder
  a folder there holding the same, is the mount's folder and is adopted:
  nothing in it would be uploaded. Any file that differs, that the mount
  lacks, or whose hash Hearth does not know, and the folder is listed
  `mount_place_taken`, left untouched, and nothing in it is uploaded. It
  is decided once the mount's listing is whole and every file in the
  folder is hashed (`Planner::mount_place_taken`, `same_as_on_hearth`).
- Q2: on a case-folding volume an unsynced `team` where a mount `Team`
  arrives is R42: `team` goes up into home, and the mount waits listed
  `name_clash`. A mount's place is matched by its exact name (NFC), as
  Hearth compares names under contract (o), never by the volume's key.
- Q3: a mount that left and comes back at another place (`Team (2)`) is
  synced at Hearth's place in a folder of its own. The old folder stays
  shut out and listed `no_longer_shared` until the person acts (its nodes
  pass to the home mount, as a mount's whose id another took), and a home
  entry wanting its name waits listed `name_clash` on it. A mount that
  comes back at its old place is synced in its old folder by content, as
  before (R6).
- R6's listing is the folder's, once, also after Q3 passed the folder's
  nodes to home: nothing inside it is listed `not_selected` (E51). A
  folder refused `e2ee_required` is listed once the same way (the lead,
  with E51).
- The flush of each download's `Swapping` row before its rename stays,
  and R24's step with it (one flush a file on disk remains).
- The grouping's place condition stays as a guard, though no end-to-end
  test reaches it today; the simulator is to be asked to reach it.

## 2026-11-29: a refused write's handling is durable at once (E23 across a power cut)

- Since batches commit unsynced (speed change 2), a cut could take away
  what the engine made of Hearth's refusal; the next start then sent the
  same request again before reading anything about it (the power-cut
  property found it: `props::regression_a_refused_create_sent_again_after_power_cuts`).
- A step whose write was refused for the state it assumed (412, 404, 409
  for a place or kind, `hash_unknown`) now ends with a flush. Hearth is
  passed through `engine::noting` for each operation's step, which notes
  such answers; refusals are rare, so the flush costs nothing measurable.
- Not done instead: forgetting the refusal at a restart in the test kit's
  watch, which would have loosened the check.

## 2026-11-29: 403 `e2ee_required` (contract (p))

- A plain folder Hearth refuses in home's root for an organisation's
  policy is listed with Hearth's words, kept on the disk, and holds
  nothing else. (First listed `refused`; since contract (q) its own kind,
  `e2ee_required`, above.)

## 2026-11-29: one flush for many transfers (the lead's ruling on grouping)

- The lead's ruling: flushes may be grouped, one durable sync covering a
  group of calls to the outside, provided I11's purpose holds: every
  call's own intent rows, and whatever its recovery depends on, are
  durable before the call is made.
- How it is built: no group is formed ahead and the scheduler's order is
  untouched (I13: every simulated run steps the same operations in the
  same order as before; only where the flushes fall moved). A step of a
  file's transfer (download, upload) carries its footprint: its node and
  the folders up from it and from the folder it goes into. Its calls go
  ahead without a flush when every batch pending wrote rows of single
  items only and none on the footprint; any other call flushes first, as
  before. With many transfers in flight the scheduler steps one after
  another, each step's results are pending when the next one's calls go
  out, and a flush comes when a step meets its own rows still pending,
  covering everything since: with 1,000 in flight about one flush in
  every few dozen steps.
- Why not a group planned ahead (intent rows of n operations, one sync,
  then n calls): it would change the order in which operations are
  stepped, and with it every simulated run, for the same saving.
- Why only transfers of files: their calls change one file, which is on
  no other item's footprint, so the results they go ahead of are never
  read by their recovery, nor theirs by others'. A step that moves or
  removes a folder, a circle on Hearth, a scan, a feed page, a listing,
  and every call of the person or the host flush first, as before.
- What it costs: the footprint is read at each transfer's step (a few
  rows), and each batch's written nodes are noted (an operation's node is
  read when a batch names only the operation).
- Checked from outside the engine by the store's witness (paths, entries
  and places, docs/core-design.md); a mutant that lets a transfer's calls
  go ahead of a batch on its footprint is caught by it.

## 2026-11-29: a mount's root holding a home entry's exact name is a clash (E50, contract (o))

- Before (o) Hearth could hold a home entry and a mount at one path. A
  mount's root at its place on the device is never moved by sync (5.2),
  so a home entry that wants that exact name is listed `name_clash`, as
  R42 lists an item whose name another one holds that stays, and is not
  made to wait: a wait for a holder that cannot move was listed `Stuck`,
  a fault listing, and was then never woken.
- The listing ends when the root changes: Hearth moves such a mount to a
  numbered name at its start ((o)), the mounts answer's new path marks the
  root, the root moves on the disk, and the home entry comes down at the
  name it freed.
- A 409 `exists` naming a mount's root needs nothing of its own: E23
  reads Hearth before the request is sent again, and the ruling on E49
  lists the person's folder `mount_place_taken` once the mount is known.

## 2026-11-29: which folder on the device becomes a mount's root (the lead's ruling on E49)

- A folder at the place of a mount the device does not hold yet becomes
  that mount's root in two cases only: (a) the device's store knew it as
  that same mount's folder (after a new instance the person confirmed,
  the same mount id: `MetaKey::ForgottenMounts` keeps each mount's folder
  node until the new instance's first mounts answer, which takes the
  folder again when it is still at the mount's place; it is then synced
  by content, as R22 says); (b) it holds nothing the person made: no item
  with a local picture (ignored names and the engine's own names have
  none).
- Any other folder of the person's, with content of their own, is never
  taken: its files would be uploaded into a share, where others can see
  them. The folder and the mount's root are listed `mount_place_taken`
  ("a folder of yours stands where <mount> would go"), nothing is sent,
  the folder is left untouched, and when the person moves or renames it
  away the mount is made at its place.
- Why: a share is seen by others; the device must never decide by itself
  that a person's private folder belongs in it.
- The scanner no longer takes a new folder as a mount's root the moment
  it finds it (it did so before reading what the folder held, and so
  could send a person's folder into a share); the planner decides by the
  rule above when it pairs the folder with the mount's root. The one
  place it still does: a mount that left (R6) whose root has no local
  picture yet (after a lost database, E44). Nothing goes anywhere from it
  (it is listed `no_longer_shared` and left as it is), so the rule has
  nothing to guard there.
- A cost the owner should know: after a lost database (I12) the store
  knows no mount's folder, so a share's folder that still holds files on
  the device is listed, not resynced by content, until the person moves
  it away; Hearth's files then come down into a new folder, and the old
  folder's files go to the person's own files. Nothing is lost either way.
  (Narrowed by Q1, above: a folder equal to the share is adopted.)

## 2026-11-28: clippy's pedantic group, crate by crate (finding 15)

- On by `#![warn(clippy::pedantic)]` in crates/core, crates/store and the
  store's test crates, with warnings as errors in CI like every lint. The
  workspace's lint table cannot add a group to some members only, and the
  model crate on this branch is not clean (its own branch is): the group
  moves into `[workspace.lints.clippy]` when every crate is, at the
  model's merge (the lead's ruling).
- Exceptions are item-level `#[allow]`s with the reason beside each; none
  for a crate. The long functions that keep one journalled state machine,
  one table or one set of rulings in order are such exceptions, each
  saying so.
- Integers into SQLite: counters, sizes and sequence numbers are
  converted checked (`codec::int`, `codec::uint`): out of range is a
  refused write or a corrupt row, never a wrap. A volume id is the
  system's opaque 64-bit number and may use every bit (the conformance
  suite stores `u64::MAX`): it is stored bit for bit
  (`codec::volume_col`), compared for equality only.

## 2026-11-28: the volume says whether it holds two spellings of a name (E40)

- `VolumeRules::forms_distinct` is one explicit fact of the volume, set
  by the file system crate's probe, not inferred from case sensitivity:
  ext4, btrfs and xfs keep names as bytes and hold a composed and a
  decomposed `Å` side by side; APFS and HFS+ compare normalised. NTFS
  and FAT keep code points, but the engine treats them as holding one
  form, as R7's estimate of their comparison does (the lead's ruling on
  E40). The name keys stay NFC on every volume: the fact is read only
  where Hearth's file meets the device's other spelling in a folder the
  device may not add to.
- The disk's picture keeps one item per name key (the store's unique
  index). So where both spellings stand on the disk, Hearth's synced one
  holds the node and the device's is listed by its path, as R4 has it
  for two spellings on the device.

## 2026-11-28: a refused download is looked at on the disk before it is tried again (E39)

- On the slow timer the engine reads a refused download's folder
  (listing, the place, `Fs::may_write_in`) and plans it again only when
  that allows it: a permission given back with no watcher event is found
  within one slow period, and a folder still closed costs no request
  (R46). The permission is read, never probed by a write, so the look
  changes nothing on the disk.

## 2026-11-28: upload session ids carry a tag of the store's own (note 22)

- A session id (contract 10.1: chosen by the client, unique per account)
  is `u<tag>-<op id>`. The tag was the root marker's first 16 letters
  and digits; a replaced root gets a new marker, so the abort R26
  demands for a session begun before named a session that did not
  exist, and the old one stayed open. The tag is now `MetaKey::
  SessionTag`, 16 random hex digits drawn at the store's first start and
  never changed. A new store after a lost one draws its own, so its
  operation ids, which start again at 1, never name a session of the
  lost store (with the marker's tag they could, and a start with another
  body is refused 409 `upload_mismatch`).
- The state database's step to schema 10 keeps a version 9 database's
  tag as version 9 derived it (`store::session_tag_of_marker`), so its
  open sessions are still aborted under their ids. No table changes.

## 2026-11-28: the case folding is checked against the named file (R7, finding 19)

- `names::fold_char` stays a short table of where simple folding
  differs from the library's lowercase mapping (fast: nearly every name
  is ASCII and never reaches it), and a test compares it, for every
  scalar value, with CaseFolding.txt of Unicode 18.0.0, kept as
  published in crates/core/data/ (its header carries Unicode's notice;
  the Unicode licence allows copies with it). A new compiler's Unicode
  version fails that test until the file and the table move with it.
- The check found thirteen missing mappings (the review's nine Cyrillic
  forms U+1C80 to U+1C88, and four status S additions since 15.1:
  U+1FD3, U+1FE3, U+FB05, U+1DF95). Adding them changes the name key of
  a name holding one of them. R7 calls that a migration of the stored
  keys. None is written: no database outside the tests exists (no real
  files before the gates, AGENTS.md), and a key the volume does not
  share still fails loudly on the no-replace create, costing one listed
  item (R7). For the owner: if a database from before this commit must
  ever be carried on, its keys are to be rebuilt by a full scan after a
  lost database (I12).

## 2026-11-28: a file in use waits, listed, and is never written into (3.10, the lead)

The lead's ruling, in the plan's 3.10 at Hearth c609e721: a file in use
is a wait for a change. An item is listed `in_use` (`ProblemKind::InUse`,
stored code 26) at the second refusal in a row for that reason, then
tried again on the slow timer and on any hint for it (R46); no retry
writes a download into a file in use (I2).

- The first refusal is retried with the backoff: a file held open for a
  moment (an editor saving, a virus scanner looking) passes.
- The count is in memory, per node, and ends with any other outcome of a
  step of that node. A restart costs one more try, never a loss.
- A download keeps its verified bytes and waits before its swap, in the
  journal, rather than being dropped and fetched again: the slow retry is
  never a download (R46), so its next tries are the local swap alone,
  and a device with a file open for days sends nothing for it. The price
  is the temp file's room while it waits; Hearth's change of the entry,
  or the person's edit, sends the download back to the planner as
  before a swap.
- The refused swap or rename is taken as "nothing moved": the disk's
  exchange and rename are atomic by the `Fs` contract, and the engine
  already relies on that for `Exists`. So no in-use file ever holds the
  replaced file's window (R24) open while it waits.

## 2026-11-28: the mass-change count ends after a quiet day (R1, Maintainer)

Maintainer chose R1's option (b), in his words "fewer questions": the count
of a mount and side runs between confirmations, and also ends after a day
with no counted removal or overwrite there. A sudden mass delete (minutes,
or hours) is still one count and still asked about.

- Quiet time is the machine's elapsed time since boot (`Clock::
  monotonic_ns`, `CLOCK_BOOTTIME` on Linux: never goes back, counts time
  asleep), never a difference of wall times. A skewed or jumping wall
  clock changes nothing; the wall time beside each reading is for display.
- At least `mass_change_quiet_s` (a setting, refused under 86,400 s) of
  quiet since the last counted change ends that count; the next counted
  change starts from zero. Less ends nothing.
- Each count keeps its reading (`QuietStamp`, schema 8): the boot
  (`Clock::boot_id`), the elapsed time then, the quiet time seen up to it.
  Every counted change starts it afresh; the slow timer reads and stores
  it each period. In the same boot, a process restart goes on from the
  stored reading. After a reboot elapsed time starts again, so the new
  boot's time is added to the stored quiet time: the time the machine was
  off never counts, and what ran between the last reading and the
  shutdown is lost (at most one timer period): late, never early. A
  laptop rebooted daily still reaches a day.
- In doubt, the count goes on: a host that cannot name its boot adds no
  time; a count with no reading (an older schema's row) never runs out;
  and a count the guard asks about is stored with no reading, so a
  question that stands, also across a restart, never runs out while it
  waits for the person. A lost database loses the counts, which is safe:
  nothing is removed without a base, and the engine resyncs first (I12).

## 2026-11-28: every write carries the device's epochs (E30, contract (l))

- The epochs are an explicit last argument of every write of the
  `Remote` trait (`Epochs`), not state kept in the remote: the core
  decides what a write carries, the HTTP client only formats it, and the
  simulator sees exactly what the engine meant. Empty means no header.
- They are the epochs of the mount rows the write's plan read, at the
  moment of sending. A row's epoch changes only with a resync that drops
  the mount's operations, so this is the epoch the plan was made under.
- Sent when hello offers `epoch-writes`, and for good once sent: a meta
  flag (`epoch_writes`, no schema change) is committed before the first
  write that carries it. A confirmed new instance clears it.
- 412 `epoch` is its own class (`Failure::Resync`): drop the operation,
  resync the mounts whose epochs it carried without base and ids.
- 428 with `details.condition` `"epoch"` (the lead, 2026-11-28: decide on
  the field, never the message): listed `refused`, not sent again as it
  was. Rather than stopping the mount for good, the engine records the
  flag before listing, so the next try (a change of the item, or the slow
  timer) carries the epochs: the only way the engine meets this 428 is a
  store that lost the flag (a lost database while Hearth still holds the
  device to the header), and the flag is what the store lacked. The lead
  accepted this (2026-11-28) on one condition, which holds by
  construction: the epochs a next try sends are always ones this device
  applied after its own resync. They are read from the mount rows at the
  moment of sending, never remembered apart from them; after a lost
  database the rows come from a new mounts answer and every mount is
  listed before anything is planned (I12), and a row's epoch changes only
  with a resync. Test: `e30_after_a_lost_database_only_epochs_applied_
  since_are_sent` (Hearth also restored while the device was away).

## 2026-11-28: the mass-change count runs between confirmations (R1W)

- R1: "between two confirmations, an engine that is not paused never
  removes or replaces more than that in one mount on one side". The
  count of a mount and side now runs from the last approval of it, or
  from the first start; a settle no longer ends it (it did, and deletes
  reaching the device a few per feed read were mirrored in full). It is
  of distinct files (E31's table) and durable across restarts. The pause
  comes before the first removal that would cross the line (above 50
  and above a quarter of the mount's synced files when the count first
  passes 50); an approval starts the number again and takes a new
  denominator at the next crossing.
- This window has no time limit: over a long time, ordinary churn (files
  deleted or replaced elsewhere, a few at a time) adds up, and the device
  will ask now and then. Whether a time window should end the count is a
  question the lead has put to the owner; until he answers, the engine
  follows the plan's text. The counted items of a mount and side are kept
  until then too, so the table grows with what was removed since the
  last approval.

## 2026-11-28: a current Hearth file with the content counts as kept (E34)

- A removal from the disk that the pictures would send to the computer's
  trash first asks Hearth's hash check (section 12: current files only,
  within the mount) whether a current file holds the examined content;
  if one does, the copy is unlinked (I1: "among Hearth's current
  files"). This covers a file the web renamed into a name the device
  ignores (R21 part 2: its entry left the node for one of its own). The
  cost is one request per such removal, only where the trash would
  otherwise be used (outside storages, `deleted` markers). The answer is
  true when it was made, as every picture of Hearth is.
- Every folder the engine makes is flushed into its parent before it is
  recorded (E33, `exec::mkdir_durably`), the engine's own folders at a
  start included.

## 2026-11-28: R53's circle as one journalled operation

- A circle of waits on Hearth's side is one `SwapRemote` operation with a
  row per member (schema 7), replacing the single step aside of
  2026-11-27 whose answer was recorded as the base at the transient
  place (against R53 point 3). Answers are kept in the member rows; only
  the last answer writes the bases.
- The circles the planner finds are wider than R53 point 1's (names
  swapped or rotated): folders moved into new folders of their old names
  make a circle through folders not yet on Hearth. Those new folders are
  members too (`SwapStep::Make`): made in their turn, recorded at once
  (they are the person's, at their real places) and kept on the way
  back. Where a made folder took the first member's old name, the way
  back is refused and the member ends `swap_interrupted` until its place
  on the device is free on Hearth, which the rest of the plan then
  frees.
- The whole order of steps is checked against Hearth's picture before
  the operation is planned (every step's folder there, every name free):
  a circle that something outside it also blocks is not planned, since
  its refusal would only be undone again.
- R53 point 5's fetch by id is made lazily, before a member's next move,
  for every member after a restart and for the member whose answer was
  lost: the moves of the others carry their conditions, so a member
  changed by someone else since is refused when its turn comes.
- A circle through external or remote storage lists the member being
  planned `name_clash`; the others wait inside that listing (they are
  parked on each other), rather than each carrying a listing of its own.
- What is kept in memory: the member Hearth refused (it steps aside first
  next time) and the first refusal while going back (after a restart the
  members are planned again instead). Both cost at most one more round.
- An interrupted member waits for its place with the operations backoff,
  checking Hearth's picture only (no request) until the place is free.

## 2026-11-28: one trash operation, asked at the trash step (R52)

- The lead's ruling: the disk gets one operation for the computer's
  trash, `Fs::move_to_system_trash(temp, original)`, and the core makes
  the I2 check before it calls it. The renaming a system needs for its
  trash to show the real name (3.7: a folder of the operation's, or the
  real name on macOS and Windows) is that system's implementation, not
  the core's; the core's test kit has a fake trash, the Linux one is the
  client author's.
- There is no separate question "has this place a trash?" before a
  replace (3.7 says it is found at step 1). Decided (the lead accepted it
  as built, 2026-11-28): with one operation the answer comes at the
  trash step, as it does on Windows anyway: a replace the trash refuses
  is swapped back, the downloaded file dropped, and the item listed
  `no_trash`. The cost is one download of an item the device then does
  not keep; the listing stops it being fetched again until a change or
  the person's Remove.
- Which removals go to the trash: a replace on a mount without
  `versions` (an identical replacement loses nothing and is removed); a
  removal from the disk unless its entry left by a `trashed` marker (R37)
  or a current file of the entry holds the same content (the folder was
  unselected). So a `deleted` marker, a mount without a trash and a
  listing that lacked the entry all go to the trash.
- The person's Remove is durable (the lead's ruling, 2026-11-28: a
  person's explicit decision survives a restart): a row of its own
  (schema 6, `removal_approval`), keyed by the node, with the hash of the
  content that was listed. A removal or replace of that node unlinks what
  it takes away only if it is that content; otherwise the approval is
  dropped and the file goes to the trash as any other, so a file changed
  since is asked about again. The row goes in the batch that uses it or
  finds it stale, and with the node. One left unused because Hearth's
  side changed first (the entry restored) stays bound to that content: a
  later removal of exactly those bytes from that node is the removal the
  person already chose.
- The place the trash put a file (`TrashPlace`) is not kept: accepted by
  the lead until there is an activity list to show it (a to-do of the
  merge in docs/progress.md).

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

## 2026-11-27: the simulator after its review (sync-sim)

- The world has a judge of its own (`crates/sim/src/judge.rs`). The
  engine's guarantee functions compare the engine's account of itself
  and the model does not judge every run; so each guarantee that can be
  read from the disk, Hearth and the requests is judged from them, and
  the engine's observation is read only where the guarantee itself
  speaks of what the engine recorded. No check reads a sentence.
- A result is an outcome: the kinds of findings (guarantee and judge) in
  the order first found, and the first finding's path. Lists of expected
  failures pin outcomes and can only shrink: a new failure, another
  failure and an unexpected pass all fail the build. A red set that
  gates nothing is not kept anywhere.
- A numbered fault is never cleared. It happens, or the run ends with
  it armed and says so; in a named scenario that is a finding.
- A named scenario says exactly when things happen (`run n` stands in
  place of the seed's number before the next op) and what must be so
  afterwards (`expect` lines). The rulings' tests are written so.
- Durability of names: a change of names is durable with the flush of a
  folder that gains or loses a name by it; a rename with the flush of
  the folder the name arrives in, kept or lost whole. The review asked
  for both folders of a rename; that is harsher than a directory flush
  on any file system that honours one, contradicts the flush the plan's
  3.7 asks for, and made a correctly flushed download vanish at a power
  cut. Not followed, and said in docs/sim.md.
- A restored server. `admin restore` is the playbook's restore (new
  epochs before the first answer; ids never given twice). `admin
  restore-by-hand` is the contract's own gap (6.8, "what the guard does
  not catch"): the database as it was put back is served until the
  guard runs, and in that window an id or a number of the lost lineage
  is given again. Settling waits out the guard's minute, as it waits
  out a retry timer.
- Ids across two restores of one backup. The contract moves the id
  sequence on by 2^32 from the restored value, which lands in the same
  place twice. The simulated server keeps the promise (1.4), not the
  mechanism: it leaps from the highest id any lineage was given. The
  question is C1 in docs/sim-findings.md.
- The mounts tag is derived from the mounts answer, as section 4 says,
  not counted: it changes when the answer does and comes back when the
  answer does.
- The simulator's own faults are fixed and never listed. Every other
  finding is classed (the engine's, a ruling the engine does not follow
  yet, the model's, the contract's) before a list may hold it.

## 2026-11-24: the simulator's choices (sync-sim)

- One dependency beyond the engine: `unicode-normalization`, already in
  the build for the core (the simulated volumes store and compare names
  in each system's form; the simulated Hearth refuses non-NFC names). The
  seeded generator (splitmix64) and every fault are written here, so no
  outside crate decides what a seed means.
- The reference model is a cargo feature (`model`) of the simulator, not
  a plain dependency: the simulator builds and judges with the engine's
  own functions alone, and the model's author never needs the simulator.
  CI turns the feature on.
- The runner knows nothing of the model: it reports events through a
  `Recorder`, and the model's adapter is one recorder. Nothing of the
  engine's internals crosses that seam.
- The scenario text is the model's format, read and written here
  independently, extended with words for the faults the model has no
  name for. Where the model has no equivalent, it does not judge that
  run; the run is still judged by the engine's functions and the world
  checks.
- A run stops at its first finding, which is then shrunk to the same
  guarantee, replayed twice to prove the replay, and saved as text.
- The simulated Hearth announces small limits (16 KiB a request, 1 to
  8 KiB chunks) and the devices use matching settings, so small files
  take the paths of large ones and a run of small scenarios stays fast.
- Each share is a top-level mount on a storage of its own; overlapping
  mounts are not simulated yet (docs/sim.md lists what is not).

## 2026-11-27: the model follows R42 to R53, and the review's findings (sync-model, branch model-fix)

- A trace carries Hearth's entry ids (R50): Hearth's tree, a device's
  synced tree and its view of Hearth, and every request about an entry.
  A disk's tree carries none. `PathTree` holds them beside its entries,
  so a tree with ids is still shared between snapshots as one value.
  R27's two rules, the version check's "retire a file once" and the
  synced tree's I8 rule are judged by id. The two limits of a trace by
  path are gone.
- No holding area (R52, Maintainer). The trace has no `holding`; it has
  `recovered` (the one place of the engine's own that keeps a content),
  the computer's `trash` as a record of what entered it with its
  original path, and on Hearth's side `kept`: per entry, what Hearth's
  own writes put into its versions or trash, never shrunk by retention.
  I1 is judged per entry against those places; a coincidence elsewhere
  does not count. R52's accepted risk (a backend edit on a mount with
  versions) is counted apart (`check::outside_changes`), not a
  violation. The holding area's checks (emptying, R12, the emptied
  trash allowance) are gone with it.
- Backend acts behind Hearth's back are operator acts of their own in a
  scenario (`admin backend-edit|backend-delete|backend-retype`), no
  longer recorded as the web person's: the judge needs to know a
  backend edit for R52's accepted risk, and the stand-in needs to keep
  nothing for it. A computer without a trash is `fault <device>
  no-trash`, lasting the run (a `settle` does not bring a trash back),
  so that the archived scenarios keep their meaning (a device line
  gains no field); the person's "Remove" is the op `remove <device>
  <path>`.
- Case folding is read from the pinned Unicode version's own
  CaseFolding.txt, kept in the crate byte for byte
  (crates/model/data/CaseFolding-18.0.0.txt, Unicode 18.0.0), status C
  and S lines only, as R7 names them; a test holds every such line to
  `name_key`. A hand-made table lacked four mappings (the review's
  finding 16). The file is Unicode's data, under the Unicode Data Files
  and Software licence, which allows its redistribution with its notice
  (the file's own header carries it); it is data, not code.
- NTFS's (and FAT's) case-insensitive compare in the model reads the
  upcase table Windows 7 and later write on a volume, kept in the crate
  as data (crates/model/data/ntfs-upcase-windows7.txt: one line per UTF-16
  unit the table maps to another). It was read from ntfs-3g's published
  form of the table (libntfs-3g/unistr.c, `ntfs_upcase_table_build`,
  with the Vista and Windows 7 changes; commit ff38bd6 of
  github.com/tuxera/ntfs-3g), and the whole table matches the MD5 that
  file records for the `$UpCase` of Windows 8. Only the table's values
  are kept, which every NTFS volume carries in its `$UpCase` file; no
  ntfs-3g code. Before, the model took Unicode's present case pairs less
  ranges found newer than the table, one review at a time (the twelfth
  review's note 9, the thirteenth's finding 5: 85 units differed).
- An allowance for a content to stay on Hearth after a person replaced
  or deleted it lasts from the rule that grants it to the next settled
  point; what is on Hearth by such a rule there is an ordinary file
  from then on. I9's count is kept with the versions (live files and
  what the rules let stay), so that a deleted copy lowers it.
- The merge keeps on the device what stays on the device, with its
  folders (R44; the review's findings 7 and 8), applies R4 to any two
  local items before the creation rows (finding 9), never makes two of
  Hearth's entries one (R51), lets an item kept under its own name
  follow Hearth's move where the name is free (R42), and keeps Hearth's
  entry of a synced item moved into a folder Hearth refuses the name of
  (finding 19; contract-questions M21).
- The stand-in carries a circle of moves through R53's transient name,
  and asserts that its writes make Hearth's side of the outcome (the
  silent "made so" is gone: a write it cannot send is a fault of its
  own, stopped loudly).
- A mutant is caught by the rule meant for it: `bites` asks for a
  violation whose expectation holds that rule's words (note 27).
- Checker faults are kept with a companion trace one change away from
  the correct run, which the narrowed rule must still report (note
  40), for the faults fixed in this work.
- The property run reports the cells of the decision table it reached;
  `MODEL_REQUIRE_CELLS=1` makes a missing cell a failure (3.5, 7.2).
  It writes per-seed digests to `MODEL_DIGESTS` for the determinism
  check across two processes.

## 2026-11-27: the model follows R20 to R41 (sync-model)

- A checker asks what a ruling says and no more. Two checks of the
  draft asked more than their ruling and were cut back: a folder's
  delete was held to the same relative paths in the synced tree (R27
  asks for the files' contents "for that entry", and a renamed file is
  still that entry), and no request at all was allowed while a replaced
  file waits under its temporary name (R24: "other operations may run
  in between"). The stand-in passing a check is no proof the check is
  sound for an engine: each rule is read against the ruling's words.
- The engine's own names are left out of Hearth's tree as well as the
  device's (R21: the two patterns are in every root's list), and listed
  where Hearth has them. An item Hearth renames to one is deleted on
  Hearth for this device, like one renamed to any ignored name; it is
  not an R10 pair.
- A trace names entries by path. Where a ruling speaks of an entry
  (R27), the checker looks for the content in the device's whole synced
  tree, and reads "both had" over the run so far: sound for every
  engine, blind only where equal contents sit in two places
  (docs/model.md says so; contract-questions M19 (f) asks for ids).
- One new scenario op, `fault <device> network-change` (R25: "a
  network change is a recorded op"), because I7 must know that the
  event gives a device nothing to do. A restore the server does not
  notice, an act behind Hearth's back and a storage that is down need
  no event of the model: a judge sees them as `admin restore`, as the
  web person's act and as nothing (docs/model-needs.md).
- From a restore or a lost database to the next settled point a device
  is judged as one without history (R22, R13): it takes away only what
  later news justify. What that lets it do is a reading
  (contract-questions M19 (d)).
- Rules the stand-in cannot provoke (a crash inside the swap, a holding
  area emptied, the slow timer) are proven on traces written by hand,
  once broken and once kept, in the unit tests of check.rs; the
  scenarios the rulings name as tests are in tests/rulings.rs, with the
  outcome each ruling states.
- The stand-in sends a write only when Hearth can take it, deletes a
  folder child by child unless nothing below it changed since the base
  (3.5), and records each round's commit as a step, so that the synced
  tree is seen to change at an engine's step.
- The merge hands on a synced state for a listed item only while the
  device holds the item. An item the outcome leaves on Hearth alone
  (moved there into a folder that waits for its name) has none, or the
  next merge deletes it on Hearth as if the person had (seed 8712).
- Names outside sync are left out of what is compared (R21), not out
  of the disk: an ignored file holds its name on the volume, and an
  item of Hearth's that wants that name waits or keeps the name it has
  (seed 9809). And a folder kept for its ignored files is one folder
  with Hearth's new folder of that name (seed 9168; 3.5, "folder and
  folder").
- In the stand-in a file whose entry Hearth has deleted is a new entry
  when it is sent again (R22 part 1: no id twice). Its trees share ids
  between devices and Hearth, so this has to be said; an engine gets it
  from Hearth.
- After a replaced root or a lost database the version check counts as
  "still somewhere" only what Hearth's files hold or a device holds as
  a file of its own: another device's synced copy stands for Hearth's
  file and nothing more.

## 2026-11-25: the model's listings name their side; a trace is bounded (sync-model)

- A listing in a trace is an item on a side (`trace::ListedAt`), not a
  path. A device may hold another item at the very path of the Hearth
  item it lists, and the checkers that had to guess the side from a
  path had been loosened until they excused too much. An item that is
  on both sides under two paths is a pair: the reason on the side
  where the obstacle is, `other_name:<path>` on the other
  (docs/model-needs.md).
- What a reason explains and when it is true is one module
  (`listing`), used by I8, I10 and the version check. A reason explains
  only what its own rule says; one on the wrong side, or unknown, is
  untrue. A checker is never relaxed because a case is hard to judge:
  every allowance names its rule or ruling beside it.
- A person's act meets a device's disk as the volume itself compares
  names (`name::volume_key`, the table of sync.md 3.8). The engine's
  key (`name::name_key`) is its estimate (R7) and is used only where
  the plan has the engine decide by it. The two differ exactly where
  R4 arises, which no generated scenario could reach before.
- A runner is bounded by design: it ends a run that does not come to
  rest with `Event::Stuck`, which I7 reports, and the trees of a
  trace's snapshots are shared (`trace::Shared`), so a trace costs
  memory for what changed. No run is cut silently or by a memory cap.
- The test stand-in is held to the documents like an engine: where a
  seed shows it breaking one, it is fixed. Without its history it
  forgets which of its files are Hearth's entries elsewhere (its trees
  share node ids, an engine's do not).
- Every failure of a random run is kept in
  crates/model/tests/regressions.rs as its shrunk scenario; a scenario
  there is never edited to pass.
- Clippy's pedantic lints are on in crates/model (the library and its
  tests), each exception at its item with the reason.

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
- Superseded on 2026-11-28 by R53's journalled operation (above): the
  transient place is no longer recorded as a base.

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
## 2026-11-27: the chunker and the manifest (chunk)

- Two pins for a while. `crates/chunk` is built against the contract
  at Hearth ec0b0e5a (changelog (h) and (k)), and its test data is
  copied from there; `CONTRACT` still names 5a7281a, which has no
  section 21, because nothing that talks to a server implements
  section 21 yet. The rule: no crate of the engine (crates/core,
  crates/remote, crates/sim) uses `hearth-sync-chunk` until `CONTRACT`
  names the crate's contract commit (ec0b0e5a or later), and the first
  commit that adds such a use moves `CONTRACT` in the same commit. If
  the contract moves on first, the crate's pin, its copied data and
  this note move with it.

- The gear table is derived at first use (`LazyLock`) from the rule
  21.3 states, not written as 256 literals: the source says what the
  contract says, and the vectors' `tableSha256` checks it.
- The cutter is four short loops, one per phase of a chunk's length,
  rather than one loop that tests the length at every byte: the plain
  form ran at 732 MB/s alone and 290 MB/s for the whole pass, under the
  budget of 400; the four loops ran at 1,352 and 330. A property test
  holds them to a plain transcription of 21.3 on every run, and a test
  feeds the edge cases in pieces of 1 to 7 bytes.
- `Chunker::update` works in 64 KiB blocks so the three passes over each
  byte (whole hash, cut, chunk hash) read it from cache: the whole pass
  over large slices went from 330 to 399 MB/s (370 in the review's
  run). The budget is still not met on this machine
  (docs/performance.md).
- The manifest has two forms: `ManifestParts`, as the wire carries it,
  unchecked; and `Manifest`, made only by `build` or `validate`, which
  share one set of checks. JSON stays in the HTTP crate, so this crate
  needs nothing but sha2. The limits are a `Limits` value from the
  server's hello; there are no defaults.
- The `reason` strings of `ManifestError` are the ones 21.5 lists since
  changelog (k). `NotContiguous`, which only `build` can meet (a chunk
  list that did not come from this crate's chunker), has none: it is
  this engine's fault, never a contract reason.
- The crate and sha2 are built optimised in the test profile
  (`[profile.dev.package]` in the workspace manifest): unoptimised, the
  vectors and properties (a few hundred MiB) take minutes instead of
  about 40 s. Other crates' tests are unchanged, except that sha2 is
  faster for them too.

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

The model's name keys follow Unicode 18.0.0 (sync.md 3.17, R7): case
folding from the pinned compiler's lower-case mapping (Rust 1.100.0)
plus the table of characters whose simple folding differs, and NFC from
unicode-normalization 0.1.26; both are that version, and a test in
crates/model fails if either changes. The core's keys must use the same
version (R7); a change is a migration of its database.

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
