# What the simulator found

A working record for developers, newest first. Every problem the simulator found, with the scenario that shows it and
where it stands. Observable behaviour only: what a person, the disk or
Hearth would see, never how the engine decided (the reference model's
author reads this page).

Each finding has an id that the lists of expected failures use
(`crates/sim/scenarios/known-failures.txt`,
`crates/sim/quick-expected.txt`, an archived seed's `# outcome:`). By
cause: E an engine fault; R a ruling the engine does not follow yet; M
the reference model or its adapter; C a question for the contract; O
something the observation does not carry. The simulator's own faults
are fixed, never listed (last section).

Replay a named scenario with `hearth-sim replay
crates/sim/scenarios/<name>.txt` (a generated one by its name, `hearth-sim
replay races/upload-edit-12`), a seed of a set with `hearth-sim seeds
<n>`; add `--model` for the second judge; all through `ci/cargo.sh run -p
hearth-sync-sim --features model --release --`.

## Found by the end-to-end stage of kills on 2027-01-02: E149, E150, E152, E153, E154

- E149 (an engine fault; nothing lost, but what the person had done came
  undone; fixed). Another device saves a file, and this device's download of
  it is refused 412, rightly. The device restarts and asks for the newer
  version; before the request arrives the file is saved once more, and it is
  refused 412 again, rightly again. The device then forgot what it and
  Hearth had agreed on for the whole mount and listed it from the start:
  files the person had renamed or deleted, with that not sent yet, came back
  under their old names, and old copies of files renamed elsewhere went up
  as new. In one run 459 files and 35 folders came back. The same happened
  with a replace, a large upload, a move, a folder's move and a removal, and
  when the second answer was a true 404 or 409. Scenes:
  `tests::e149_two_true_refusals`.
  First mended by asking whether Hearth had changed between the two
  refusals. A review found four more ways for both to be true: the name taken
  again and told by the feed, the item moved into a share, a share placed at
  the name, a folder moved into itself through one above it. Now no refusal
  has the mount listed again: the one item waits, listed, and is tried again
  every two minutes. That also mends a new file refused twice, which was not
  sent again until something changed, and a single item's request refused for
  good, which went out up to 600 times a minute; not so for a circle of swapped
  names, nor for a 404 (below). Scenes: `tests::refused_again`.
  The one resync left, for an entry read older than it is held, was reached
  once by true answers in review: a refusal carried the item's entry from a
  share with higher numbers, and it was held as home's. The entry in a
  refusal is not taken in any more; the feed and the read by its id bring it.
- Known and left: the feed leaves out a file put in a folder, a fault of
  Hearth's. The folder is removed on the device, and Hearth refuses the
  removal for that file. The folder stays on Hearth and is listed on the
  device as refused, and the file is not seen there. Nothing is lost.
- Known and left: the answer to an ordinary write (a create, a replace, a
  move) names no mount, and the engine takes the one its folder is held in.
  If the folder went to a share just before the write and comes back before
  the feed is read, the entry is held with the share's number as home's. Home
  counts lower, so its later news of that item counts as older and is passed
  over. A change or removal made elsewhere could then stay unseen here, and
  the item, once its folder is listed again, could leave this device while it
  is still on Hearth. Read in the code after the same fault was mended for a
  finish asked again (E150); not played, and not seen in a run. Hearth would
  have to name the mount in those answers, as it does when an entry is read.
- Known and left: what Hearth refuses for good costs requests. Each item is
  tried five times before it is listed, also after every start, so 200 items
  make a first wave of a thousand. A circle of names to be swapped, refused for
  good, is tried without end, about ten times a second, and not listed.
- Known and left, older than E149: a share withdrawn and given back between two
  reads. A 404 in between is true, no feed explains it, and that mount is
  listed again without what was agreed.
- Known and left: a 404 for an entry that Hearth's feed and listing go on
  showing, for good. Only a wrong Hearth answers so. The mount is listed again
  at every try, as it was before E149 was mended. Nothing is lost.
- E150 (an engine fault; nothing lost, but what the person had done came
  undone; fixed). Found while E149 was mended, in the test kit. A large new
  file goes up and is made on Hearth, but the answer to its finish is lost,
  or the device stops before it. Another device renames the new file or saves
  it again. The device hears of that, asks to finish once more and gets the
  first answer again, as the contract says (10.5). It took that for an
  answer that cannot be true, because the entry no longer looked so, and had
  the whole mount listed again without what was agreed, as in E149. The file
  then stood twice: under both names, or as a conflict copy. Now the entry is
  read as it is, and what was done to it elsewhere comes down as for any
  synced file. Scenes: `tests::e150_finish_answered_again`.
  One thing is left on purpose. When the new name is on this device already,
  or on its way, the old name stays beside it, here and on Hearth, and the
  person can delete one. Two earlier mends, never released, removed the old
  name, and a review found ways to lose the file with it: the person deleted
  or edited the new name in the same moment, in a share without trash.
- E152 (an engine fault; nothing lost; open, read in the code and not
  played). A small new file, or a folder, is made on Hearth and the answer is
  lost. Another device renames it before the device asks again. The device
  finds nothing under the name it sent and makes it once more, so it stands
  on Hearth under both names.
- E153 (an engine fault, older than this version; nothing lost, but what the
  person had removed came back; fixed for what lands within a minute). A small
  new file is sent and no answer comes, because the device is stopped or the
  line is lost, and Hearth is still at work on it. The device reads the feed,
  finds nothing of the file and took that as proof that nothing was made.
  Meanwhile the person moved the file, or removed it or its folder. Then
  Hearth makes the file at the old place. It counted as somebody else's new
  file and came down, and a removed folder came back with it. New content for
  a file landed late in the same way and counted as somebody else's edit.
  Hearth goes on with a write when the asker is gone. In two traces of the
  real stage it landed 2.0 and 4.8 s after the first feed of the new start: a
  replace, and a file sent in one request with others.
  Now such an upload stays in the journal for 60 seconds after its answer was
  lost, and after a start for 60 seconds from the start. What shows in that
  time is the device's own, and the person's move, edit or removal follows it
  (`engine/late_writes.rs`, `docs/decisions.md`, 2027-01-02). Scenes:
  `tests::late_writes`, `tests::not_ours`; every way of such an upload:
  `tests::one_device_by_chance::every_way_of_an_unanswered_upload`.
- E154 (an engine fault in every version up to this one; a file could be lost
  for good; fixed). Found by the review of E153, in the test kit. This device
  sends a file, hears no answer and the person removes the file. Before the
  device has read the feed again, another device puts a file with the same
  content at the same place. The device took it for its own, by place and
  content alone, and removed it on Hearth. In a folder without a trash it was
  gone for good, though it was the other person's and had another time. The
  same for new content of a file (`own_creation_found`, `own_write_settled`).
  Now, where the file is gone on this device, nothing is removed without a
  trash, nor on external storage and shares of other servers, nor when the time
  is not the one sent: the file comes down. Scenes: `tests::not_ours`.
- Known and left, of E153: what lands after the 60 seconds comes down as a new
  file, and the person can delete it again. If they had edited the file here,
  the two versions end as a conflict copy.
- Known and left, of E153: where the file is gone on the device and Hearth has
  no trash, or the storage is external or another server's, what landed late
  comes down too. Nothing tells it for certain from another device's file, and
  a removal there is for good.
- Known and left, of E153: another device puts the same file, with the same
  time, at the same place within the 60 seconds after this device's person
  removed it. It is taken for the one sent and goes, into Hearth's trash, from
  where it can be brought back. So does one that landed, was deleted and was
  brought back on the web within that time. Where the file was moved on this
  device, the other one is moved there.
- Known and left for the next version, of E154, as old as it: the answer to a
  new file is lost and the person removes the file. Another device's file with
  the same content comes in at its place before this device has noticed the
  removal, for which the watcher needs up to about 5 seconds. The device
  believes its file is still there, takes the other for its own, whatever its
  time, and then removes it, for good where there is no trash. Found by the
  review of E153 in the test kit, in 21 of 150 timings in which the device was
  not told of the removal. Possible mend: look at the disk for the file before
  an entry is taken.
- Known and left, of E153: the device asked again and was answered, and the
  file then left its place. If the first request lands only now, it finds the
  name free and makes the file once more, and that copy stays.
- Known and left, older than this version: a folder is known by its name
  alone. A folder somebody else makes at the place of one this device sent
  without an answer is taken for it. If the person had removed theirs, the
  other goes too, but only while it is empty: what this device never had keeps
  it. If they had moved theirs, the other is moved with what is in it.
- Known and left: the same for a new folder or a move that Hearth carries out
  late. Nothing in the entry says that this device asked for it. An empty
  folder can come back, or an item can stand at the place of an earlier move.
  Read in the code, not played.
- Known and left: an upload given up is stepped again and again, and its row in
  the journal written each time, until the feed can be read. Hearth has
  answered the abort, and the upload waits for the feed to say whether the file
  was made. If the request for the feed was lost, that has its own time to be
  tried again, but the upload sets itself due at once. It ends with the feed's
  retry and nothing is lost; until then the device works for nothing. In 47 of
  20,000 chance runs of the test kit, where time stands still while the engine
  works, it never ended; with time passing each did.
- Known and left, older than this version: a folder whose name another folder
  took. The engine and the check of the test kit disagree about which place a
  change not yet durable belongs to, so the disk is asked about a file below it
  (`stat`) too early. For a file the same was mended on 2027-01-02. A review read
  it in the code for folders. In 4 of 20,000 chance runs of the test kit the
  check refused such a look; all four swap two folders and remove one, so it is
  probably the same. Seen with and without the mend of E153. What a power cut at
  that moment would do was not looked into.

## Found while E153 was mended (2027-01-02): M59

- M59, 218089 (the model alone; open, no loss): in a share where the person
  may not rename, they swap two files while the device is offline. The device
  puts both back under Hearth's names, as R18 asks, and both devices and
  Hearth end equal. The model wants the files to stay as the person named
  them, listed `read_only_move`: it counts an old name as taken also when the
  file that holds it goes back itself. It shows only when the second rename
  comes before the device has undone the first, and only offline, because the
  model does not judge such a window exactly online. The seed passed before
  E153 was mended: the wait for another file's upload moved the later steps.
  The swap alone, played with 200 seeds, fails in the same 59 on the engine
  before that mend and after it, and in none where the person may rename. To
  be mended in the model in the next version.
- Left for the next version, a change of the simulator: a request of a device
  that is offline is answered as one whose answer was lost
  (`RemoteError::Lost`). The client says `NotSent` where no connection was
  made, and then nothing waits for a late write. With that changed seed 218089
  passes, though M59 stays. Every set has to be run again with it.

## Found by the end-to-end stage of kills on 2027-01-02, the time it took: E151

- E151 (an engine fault of speed; no loss; fixed). A device stopped with many
  new items to send showed "syncing" for 7 to 11 minutes after its last start
  and neither sent nor fetched anything meanwhile; the stage ran out of its
  15 minutes twice. Nothing waited for anything. At the start of every
  planning pass the engine asked which of Hearth's entries could be its own
  creations whose answer it had not heard, and for each such creation it read
  every entry of the folder: 168 creations in a folder of 173 entries, 29,000
  records, 0.8 s. A start takes every creation in the journal for possibly
  sent, and a pass ends at the first decision that only records something, so
  a thousand files gone on both sides were a thousand such passes. With 1,000
  creations in a folder of 10,000 entries one pass took 474 s. Any start
  with many new files waiting for one large folder brings it; so does a lost
  connection, for the files sent at that moment. Two more places read the
  whole folder for each new file, with no stop needed: the plan, for the name
  on Hearth, and the send, for an equal file made there meanwhile. Fixed: the
  first is answered from the journal alone (`engine::own_echoes`, compared
  with the old answer on 4,000 random states), the plan reads a folder once a
  pass (`Planner::entries_by_key`, compared likewise on 3,000), the send asks the store by name
  (`Store::remote_children_named`). The scenes count records read, not time
  (`tests::e151_many_new_in_a_large_folder`): 27,000 where it was 8.9
  million. One record a pass stays as it is: without the walk it costs a
  millisecond. Known and left: the plan still walks the folder for each new
  item in a folder where the person may not create (`pairs_in_read_only`), and
  for each item that waits for a name on Hearth (`remote_blocker`); and the
  store compares a name asked for with every entry of the folder, 14.5 ms in a
  folder of 100,000. Also left: an item whose creation was broken off nine or
  ten times in two minutes waits out its retry time, up to 300 s.

## The range 233000 to 233399 (2027-01-02)

Six of 400 seeds fail (`crates/sim/quick-expected-233000.txt`), on main
bc7fd3d2 as well, with the same findings at the same steps. No content is
lost in any of them. All are open:

- M54, 233019 and 233261 (the simulator): a lock or a full quota belongs to a
  path there, and a rename of the file or of its folder takes the file out of
  it. Nothing tells the device, which goes on listing the file until its next
  try. What a person can see: a listing that is no longer so, and a file that
  waits, for a lock up to two minutes (a large file ten), for a quota up to an
  hour.
- M55, 233169 (the world's judge): the person edits a synced file, somebody
  moves its folder into a share, and the person deletes that share's folder on
  the device. The edit goes up before the device has read of the move, so to
  the file where it now is, in the share. The device could not know of it, and
  the edit is the person's own.
- M56, 233191 (the world's judge or the runner): the device's database is
  deleted just before a settled point. The device begins anew and says hello,
  which is counted as a request too many.
- M57, 233295 (the world's judge): a file is moved into a share in the web
  app, and Hearth is then restored from a backup made before the move. The
  restore puts the file back at its old place, not the device. The judge
  excuses this for `admin restore` and not for `restore-under-write`. The
  device, which begins anew and takes nothing away, sends its copy at the new
  place again, so the file stands at both.
- M58, 233335 (the model): one request that sends a small file is told to the
  model as two, the content and the replace. Tried again and refused again for
  a lock that still stands, the second counts as another try.

## The range 232000 to 232399 (2027-01-01)

Four of 400 seeds fail (`crates/sim/quick-expected-232000.txt`), on main
0f8aab32 as well, with the same traces. Nothing is lost or overwritten in
any of them. All are open:

- E147, 232163 (an engine fault; no loss). A synced, empty folder `d2` is
  removed on a device and a file put at its name. Hearth's scanner refuses
  the file. The web deletes the folder and makes a new one of that name. The
  device lists the file as infected and is right to keep it, but Hearth's
  new folder waits for the name and is listed nowhere. The person sees
  "d2: infected" and is not told that Hearth has a folder there, which the
  other devices have.
- E148, 232167 (an engine fault; no loss; fixed on 2027-01-02 with E150,
  `tests::e150_finish_answered_again`: the file is sent again as a new one,
  so a file deleted elsewhere in that moment comes back once. The model counts
  that as a finding, rightly, and the seed stays listed: the price of never
  taking the last copy). A large new file goes up. Hearth
  answers that it is still putting it together (202) and is done a moment
  later. The web deletes the file before the device asks again. The device
  reads of both in the feed, then asks again and gets the first answer once
  more, "made", as the contract says (10.5), and takes the file for synced.
  The file stays on that device, is on no other and not on Hearth, and
  nothing says so: the status is up to date. Hearth's trash has it too. That
  lasts past the settled point; what ends it was not played.
- M52, 232103 (the model): a synced file is moved into a new folder that
  Hearth refuses for encryption, while its content is changed on Hearth's
  storage. The folder is listed and the file waits in it, and it takes
  Hearth's new content there; the person had not edited it. The model asks
  that a waiting item stays as it is. For the lead: whether it may still
  take Hearth's edits.
- M53, 232149 (the world's judge): the person puts a folder in the place of
  a synced file, and Hearth has the file locked, so its delete is refused.
  The file's name is listed as locked and the folder waits with what is in
  it. The judge lets that listing stand for the folder and not for what is
  below it.

## The range 231000 to 231399 (2027-01-01)

Five of 400 seeds fail (`crates/sim/quick-expected-231000.txt`), on main
4c07e524 as well, with the same traces. Nothing saved is lost in any of
them, and none is read as a fault of the engine. All are open, the
simulator's or the model's:

- M40 again, 231061 (the runner's): a replaced root is confirmed, the
  device is killed before that is recorded, and nobody confirms again.
- M48, 231135 (the world's judge): on a volume that does not tell case
  apart the device has the file `README`, and Hearth gets a folder `readme`
  beside it, listed as a name clash. The person deletes the file, by the
  name `readme`. It goes to Hearth's trash and the folder comes down. The
  judge takes the folder for what was deleted.
- M49, 231140 (both judges): a synced file is moved into a folder whose name
  is too long for Hearth. The folder is listed, the file is whole in it, and
  Hearth keeps it at its old place (contract question M21). The judges
  allow that for a folder refused for encryption and for a left share's
  folder, and not for a refused name.
- M50, 231200 (the world's judge): on a share without versions two files have
  one content; one is edited on the web, the other on the device. The old
  content is then nowhere, as both wanted. The judge asks the device for it,
  whose edit replaced the last one on Hearth.
- M51, 231214 (the model): the web and a device's person save the same
  content, and the person goes on to another before the device has heard.
  Hearth has the last one, and the one before as a version. The model asks
  that the device's file still holds the content both had.

## Found by the soak on 2026-12-23

- E115 (an engine fault; no loss). In a round of the soak (seed
  1797996775) one client took all the memory of its machine within two
  minutes and the system killed it. Another device had moved one folder
  into a second and given the second the first one's name, so that the
  first stood inside its own old place; the client had made the same moves
  on its disk, and was then told of a change there. Nothing was half done
  when it was killed: its database is whole and no operation was under way.
  `moved_hints::e115_*` is the scene in small.
- E116 (an engine fault; no loss). In a later round (seed 1798061317) two
  folders a person had removed came back on both devices, empty. The device
  made them again itself, fifty seconds after the removal. Its own change of
  something in a folder reaches Hearth, the line is cut before the answer,
  and the person removes the folder: the feed then brings the device its own
  change, which was read as somebody else's, and that keeps a folder. The
  soak keeps no record of which item it was, so that this is what happened
  there is inferred; `e116_*` are the scenes in small, and fail without the
  fix (but for the two that say what must not change). The same doubt made a
  file put in the removed folder's place a conflict copy, and brought back a
  large new file removed while its upload was joined on Hearth.

## Found by one device by chance, 2026-12-24

A round of the soak of b5b8bde0 (seed 1798117691) failed: a folder a person
had removed stood on both devices again, empty. No file was lost. The logs do
not name the item that kept it. A test was then written with one device,
nobody else, random acts and random cuts of the line
(`one_device_by_chance`): at the end the disk and Hearth must be as the
person left the disk. On that code 526 of 40,000 seeds failed. The causes,
each with its shortest scene in `the_faults_found_stay_fixed`:

- E117. A write whose answer was lost, and whose item the person then
  removed, moved or changed, was given up before the feed said whether
  Hearth had taken it; the feed then brought it as somebody else's. Removed
  files and folders came back, moved ones stood at the old name too. The
  most likely cause of the soak's failure.
- E118. Two items swapped, one answer lost: one of them was left on every
  device under its transient name ("... (swap Laptop ...)").
- E119. A folder removed, the answer lost, and the person made a folder of
  the same name: the new folder was removed. Seen with an empty folder
  only.
- E120. A folder moved out of another, the answer lost, and both removed:
  the moved one came back with its content.
- E121. A new folder or file whose answer was lost, then moved on, and
  another item put at its name: that one became a conflict copy.
- E122, E123. A swap broken off because the person removed the items or
  their folder: a folder came back, empty.

- E127. In the first form of E117's fix, never merged: an edit whose answer
  was lost, of a file somebody else then removed, was never sent. Found by
  the review, by reading; `e127_*` are the scenes.
- E128. Found by the simulator (seed 225207, a range not run before) in the
  code with E120's fix. One side moves a folder out of another, and the
  other side removes that other folder before it has followed the move: the
  moved folder stayed, but the folders in it were removed. When the removed
  folder's record went, only the moved folder's own base was forgotten, not
  the bases below it (`drop_node`). The gap is older; the wait E120's fix
  brought in made it reachable here. The cause was found by reading, not in
  a trace of the store; the seed passes with the change. Its short form is
  in the simulator's seed archive (`e128-225207-*`); the core's `e128_*` say what must hold,
  and pass without the change too: their timing does not reach the fault.

Still open, found by the same test (no content seen lost, each read from the
trace of one or two seeds):

- E124: fixed on 2026-12-25, see below.
- E125. The disk is read at a path before a batch that may concern it is
  durable; the test's own check stops there (seeds 1785, 5067, 7185, 9997,
  24648). Matters only for a power cut at that moment.
- E126: fixed on 2026-12-25, see below.
- Found by the review of E128's fix, by reading, not tried: somebody moves
  `a/p` out on Hearth, and before the device has followed, its person
  removes `a` and makes `a` again on the same record. R8 finds the folder
  there and takes `p` for removed by itself: it is removed on Hearth. Older
  than these changes.
- Known limit, older, reached by one more way with E128's fix: the person
  removes an item in the moved folder and then the old parent, before the
  first removal was planned. The item comes back; nothing is lost.

## Found by the soak on 2026-12-25

- E124 (an engine fault; no loss). Round 2 of the soak of 46e50a75 (seed
  1798183383) failed on it; it had been recorded as open the day before
  (seeds 1075, 3261, 4142, 7000 of `one_device_by_chance`). The person moves
  a folder out of another, removes that other one, and gives the first its
  name. On Hearth the first waited for the name, and the old folder for the
  first to leave it. The planner did not see that circle, because a removed
  folder has no place on the device to follow. Both were listed `stuck`, and
  a listed item counts as one that stays, so the first stepped aside as a
  conflict copy. Now the first leaves the old folder by an ordinary move to
  a free name beside it (`Planner::plan_step_out`), the old folder is
  removed, and the first takes the name. (Two earlier forms, never merged,
  used a swap's transient name; the review found loops and items left under
  that name in both.) The scenes are
  `e124_*` and three in `the_faults_found_stay_fixed`.
- E129, open, found by the review of E124's fix, by reading (no loss): the
  same acts while something inside the moved folder is locked on Hearth, an
  open document say. The step out is refused, the folder is listed, and it
  still ends under a conflict copy's name, as before the fix.
- E142 (fixed), found by the review of E141, by reading: a rename that changes
  only the case or the Unicode form goes through a temporary name where the
  volume holds both spellings as one. When the disk refused the second rename
  for its access rules, or twice for a file in use, the operation left the
  journal with the item under that name. The operation stays now, is tried
  again, and the item is listed meanwhile (the core's `e142_*`). The same for
  a refused look or flush after any rename of the engine's, a parked item's
  among them. Limit: while such an operation is kept, the engine is not at
  rest for the count of removals, so removals spread over days can add up to
  the mass-removal question.
- E144 (the trial of 2026-12-29 with a second account, no simulator seed):
  a share withdrawn and given again while its old folder was still on the
  receiver's device was joined with that folder by content (R6 with R5), so
  what had been deleted or renamed on Hearth meanwhile came back for
  everyone: 81 old names. By the owner's ruling of 2026-12-30 (decisions)
  the old folder is now set aside whole and the share comes from Hearth
  (`Engine::set_old_copy_aside`; the core's `e144_*`). With it came the
  ruling of 2026-12-16 on R6, built on engine-departed-folder-holds and not
  merged until now: the person's own synced file moved into a left folder
  was deleted on Hearth. It is held, and when the folder is set aside
  Hearth's entry comes down again at its place (`r6_*`).
- E143 (the long round of 2026-12-29 with a second account, no simulator
  seed): a share became read-only while three writes of its receiver were
  on their way. The first refusal had the mounts read; the edit's own came
  after that and was explained by the rights now held, so the file was
  listed `read_only` and left with the edit at the name, and Hearth's
  version never came back (3.5's permission rows). It is now planned again
  on the rights held, once for a change
  (`e143_refused_edit_decided_again`). Beside it: the detail `need` of 403
  `no_permission` is a word, and was read as the list `blocks_missing`
  has, so each such refusal was called unreadable
  (`wire::tests::a_refusals_need_is_a_word_or_a_list`). The simulated
  Hearth answers past the wire, so only a real server showed it.
- E141 (fixed; no loss), found by the review of E140, by reading: Hearth moves
  an item to another folder and the device's disk refuses the rename for its
  access rules. The refusal asked for a read of the item's folder, that read
  is the hint that plans every item listed `denied` in it again, and the
  rename was tried and refused at every pass, without end (I7), as the
  in-use refusal once was. A refusal for access rules asks for no read now; the
  next read of the folder tries again (the core's `e141_*`). Limit: a move the
  person made, refused because the folder it left is closed to looks, is tried
  again by a change there or by the full scan, not by the slow timer.
- E140 (fixed; no loss), found by a scene made from opencloud desktop 1375: a
  folder the disk will not let be read is listed `denied`, and nothing in it
  syncs. Whenever the folder was decided again (the slow timer, a listing of
  Hearth's), the planner found nothing to do for it and the listing went; the
  next read of it put it back. Whether the person was told at rest depended on
  which of the two came last. Now only a read that succeeds ends the listing,
  or the folder's going, or its being left out of sync
  (`Engine::stays_unreadable`; the core's `e140_*`). Such a folder can still be
  renamed, so it holds up nobody who wants its name (`Planner::cannot_sync`).
  Known limit: another reason that takes the listing's place and then ends
  leaves the folder unlisted until its next read (the slow timer at most).
- E139 (the world's judge; fixed, archived; no engine fault, no loss), found by the simulator (seed 228233, old; the core's `e139_*`). On a
  volume that holds `report.pdf` and `Report.pdf` as one name, Hearth renames
  `f4.txt` to `Report.pdf` beside `report.pdf`, and a new `f4.txt` is made on
  Hearth. The old item keeps the name `f4.txt` on the device, listed
  `name_clash` for `report.pdf`, and syncs on; the new one waits on Hearth,
  listed `name_clash` for the old one. The world judge finds "every item at
  this name is listed name_clash for another". The two are not listed each for
  the other: the old one waits for `report.pdf`, which is listed for nothing,
  so the rule of seed 20556 is kept, and each listing is what the plan asks for
  (3.8; R42, which lets the renamed item keep its name here). The reference
  model accepts both. The judge looks at one name at a time
  (`clashes_have_a_holder`) and does not follow the old item's listing to the
  name it waits for. It now follows that way from name to name, and finds the
  names of a pair, a ring, or a way that ends at a listed item, as before.
- E137 (an engine fault; no loss), found by the soak's trial on 2026-12-28 (seed
  1798450933; the core's `e137_*`): E124 on the device that receives it. On
  Hearth a folder moved out of another, that one was deleted, and the first got
  its name. On the disk the first waited for the name and the deleted folder for
  the first to leave it; the circle was not seen, as a deleted folder has no
  place on Hearth to follow. Both were listed `stuck`, and the deleted folder
  came back, empty, as a conflict copy, on every device. The same where a third
  folder, or a new one with the first inside it, took the name. Fixed: the
  deleted folder gives its name over first (`Planner::gives_its_name_over`): it
  takes a conflict copy's name on the disk, keeps its base, and is removed once
  empty. An earlier form, never merged, moved the item out under a parking name;
  the review found a loop, items left hidden under that name, a wait without end
  with an open file, and a cost of M squared for M items. Where the deleted folder
  has to stay for an ignored file (a `.DS_Store` on a Mac), it stays under that
  second name, on this device alone, listed `kept_for_ignored`.
- E136 (an engine fault; no loss), found by the soak on 2026-12-27 (the 4 hour
  round of 2+2+4 hours; the core's `e136_*`). A device with more to do than its
  journal takes was not done after 15 minutes, seven of them without a step.
  Three causes in the code, each with a scene (1,000 files, 330,000 to 360,000
  nodes planned): with the journal full, a pass after each operation looked at
  everything left to plan the one that fits; the count for the mass-removal
  question did so again where nothing could be asked; and each decision that
  only records something began the plan from the first item again. The last is
  the likely cause of the seven minutes, in which hardly an operation ran; the
  trace had no line for a planning pass, and has one now. Fixed: the journal is
  worked off to three quarters before it is filled again, the count is left
  out, and the plan goes on from the item it recorded.
- E134 (an engine fault; no loss), found by the same round as E133 (the
  core's `e134_*`). Two removals from the disk stood in the journal for files
  held as missing. The rest check, which decides again what waits, ran only
  with no step of the journal due, and these were due and held: thirty items
  the person had deleted elsewhere stayed on Hearth, listed nowhere. A file
  below a name that does not sync did the same for as long as it stood there.
  Fixed: a step that waits for a held item does not hold the check back
  (`Engine::none_can_run`).
- E133 (an engine fault; no loss), found by the soak on 2026-12-27 (round 2 of
  2+2+4 hours; the core's `e133_*`). A folder stood under a moving name (R15)
  when Hearth deleted it. A folder inside it was read, its last files were
  hidden by the moving name and held "in a folder this device is moving", and
  the folder waited for them to go: the device never came to rest, and the
  folder stayed. Fixed: nothing inside such a folder is read, at any depth.
  Found with it: what the person changed or added in such a folder stayed
  hidden under the moving name, or was planned again without end. Fixed: an
  item Hearth deleted on its way takes a name of its own again first
  (`Planner::back_to_a_name_of_its_own`); a file nobody changed leaves by the
  ordinary row, so that the mass-removal question counts it.
  Open, found by the review (no loss): an item whose Hearth name this device
  cannot hold stays under its moving name while its entry lives, and what is
  inside it waits (E135); one that lost its base on its way ("keep", or Hearth
  restored) comes back as "Moved item N", beside Hearth's own if that is there.
- E132 (an engine fault; no loss), found by a scene for Hearth's contract
  of 2026-12-27 (aa): an item shared with a person several times is one
  mount, and when the share that names it ends, its next id is in the same
  answer with the same storage and root. The engine took it for a new mount,
  gave it the root node of the one that left, and what the person added,
  renamed or edited in the folder did not go up, mostly with nothing listed
  (six of twelve cases). Fixed: the held mount takes the new id with all that is held of it and is
  listed again (`mounts_under_another_id`;
  `tests::e132_a_share_under_another_id`).
- E130 (an engine fault; no loss), found by the soak on 2026-12-26 (round 12
  of 12; the core's `e130_*`). A folder `sub` was moved out of `p` to the name
  of an item gone from there, and `p` was removed, while another folder could
  not be read: nothing missing is confirmed deleted then, and `sub` was listed
  as waiting for its name. When all could be read again, `p` was decided by
  that listing, which was over: a listed item stays on Hearth, so `p` was made
  again, empty, on every device. A listing for a name whose holder has left
  or is leaving, and any listing about to be decided again, is now a doubt,
  and `p` waits for `sub` to be decided. The review of the first fix found the
  same after a name Hearth refuses was made good (`e130_removed_as_*`).
  The faster soak of 2026-12-27 found it again within 65 minutes, by the
  hold of a missing item: `sub` was removed as well while a folder was closed,
  and its listing "it may be in there" was read as a reason to stay.
  A first form of the fix waited for every dirty child, and two items that
  waited for each other never came to rest (`known_share_leaving`, 122).
- E126 (an engine fault; no loss), open since the day before (seed 38813).
  A folder `r` made in `p/sub` was swapped with one outside, and `p/sub` was
  then moved into `r`. While the swap was under way on Hearth, `r` stood
  there under its transient name, still in `p/sub`. The planner took that
  for a move made on Hearth, and so the person's move of `p/sub` into `r`
  was undone on the device. A folder that an operation of this device is
  moving is now waited for (`Planner::remote_cycle`).

## The range 223000 to 223399, first run on 2026-12-23

Six seeds fail, on the code with E115 fixed; the range was not run without
the fix. Read from the logs and the shrunk scenarios only: nothing is
proved by a test, nothing is fixed, and the seeds are on no list.

- 223086 (the world's judge, I1; read as the simulator's). A file is
  removed on an outside storage behind Hearth's back. Before Hearth's scan
  finds that, a device that was just allowed the mount downloads the file;
  after the scan it takes its copy away. It held no edit of its own. That
  is Hearth's change followed (the owner, 2026-12-06). Why the judge does
  not count the removal as Hearth's here is to be found.
- 223317 (the model alone, I3; open, to be ruled). In a share a person may
  only read, they put a folder in a file's place and move that folder out.
  The file's removal is refused there and listed. Then somebody moves the
  file out of the share into the person's home, where the person may
  delete: the waiting removal is sent and the file goes to Hearth's trash.
  It can be restored. Whether a refused removal may still be sent after
  such a move is the question.
- 223295 (the model alone, I7; no loss). Offline, a person deletes a file
  and makes another of the same name; meanwhile the file gets a new name on
  Hearth. The engine reads an edit and puts the new content at the new
  name, the old one kept as a version. The model expects the old name.
- 223233 (the model alone, I10; no loss; kin of E114). The root is replaced
  and the database lost, and the person confirms: the share's own folder is
  listed `mount_place_taken`.
- 223263 (the run's own rule; no loss). The root is replaced and the
  database lost; the device pauses and the scenario confirms nothing.
- 223273 (the world's judge, I9; no loss). After a restore of Hearth, with
  an edit and a move on the web, a conflict copy holds what the file holds:
  a copy too many. Not traced further.

## The range 222000 to 222399, first run on 2026-12-23

Six seeds fail, on the code before the branch of the review before the
soak as on it. Classed by reading the logs, the shrunk scenario of each
step by step and the full run where it says something else. Nothing is
fixed yet and the seeds are on no list. In none of the six shrunk runs
does the engine take a content away wrongly: each file that leaves
Hearth or a disk does so by a person's act, as Hearth's own change
arriving, by a move, or replaced with the old version kept.

- M46, 222147 (the model alone; the model's, no loss). A device has lost
  its database and taken the file up again. Its person edits the file; the
  upload arrives and its answer is lost; the person edits it once more, and
  the second edit replaces the first on Hearth, which keeps the first as a
  version. The model asks that the device had taken up what it replaces; it
  counts an answered upload, not one that arrived with its answer lost. As
  shrunk it says something else of the same history: the edit whose answer
  was lost is sent again, and Hearth refuses it (412). To be fixed so that
  only the device's own upload is allowed, never another side's content.
- E113, 222167 (the model alone; open, no loss: too much is kept). The
  person moves a folder to a higher place inside a synced folder; before
  Hearth hears of it, somebody puts a file in the place of the outer
  folder. What was moved comes back to Hearth, with the folders leading
  there, and the file goes beside as a conflict copy. A move within a
  deleted folder is to go with it; the engine measures "out of" by the
  folder the item was in, not by the outermost one deleted.
- E114, 222119 (the model alone; open, no loss; kin of E108). The root is
  replaced and the database lost, the old root comes back, and the person
  confirms. The device lists its own share's folder `mount_place_taken`,
  and the share does not sync there until the person moves the folder.
- 222113 (the world's judge; open, nothing deleted). A person deletes a
  folder on a device that has not heard that a file in it was given an
  ignored name on Hearth and the folder another name. The folder stays on
  Hearth, listed `kept_for_ignored`. The judge wants it gone. The engine
  keeps the safe side; which is right is to be ruled.
- M47, 222169 (the model alone; open, no loss; read as the adapter's, not
  proved). A person puts a file in a folder's place; somebody fills that
  folder on Hearth and changes the case of its name. Hearth holds both, the
  device lists the clash. The two rows have one name in the synced tree the
  model reads, and it sees the folder's.
- 222389 (the world's judge; open, no loss; read as the simulator's, not
  proved). A folder gets a name a FAT volume cannot hold and holds two
  files whose names differ in case only. The device keeps the folder's old
  name and one of the files, and lists both facts. The judge compares the
  one file with the other.

## The seeds of the watcher's review, classed from their logs (2026-12-22)

From the ranges 20400 to 20799, 215000 to 215399, 216000 to 216399 and
217000 to 217399. None is caused by the changes of that branch but 185.
Until 2026-12-22 the runs of these ranges, on the branch's GitHub copy,
only printed the seeds that failed: they could not fail the job, so its
green said nothing of them. Now each range is held to a list
(`crates/sim/quick-expected-20400.txt`, `crates/sim/quick-expected-215000.txt`
for 215000 to 218399): a seed that fails and is not listed, or fails
otherwise than listed, fails the job, and so does a listed one that passes.

- The simulator's own, fixed and archived: 20427 and 216395 (a folder the
  person deletes under the name the device had given it since the last
  settled point, following Hearth, read as nobody's delete); 215301 (the
  own listing of an item for which a deleted folder stays, read as untrue
  because of the encryption policy); 215285 as shrunk (a
  share's folder removed just after a device lost its database, which it
  may know of or not).
- E111 (215286; fixed, archived; the branch's own): on a volume without
  birth times a share's folder is known by what is in it. The person
  deletes its only file and puts another there; with the delete still to
  be confirmed, which takes longer than it did, the folder read as one the
  person had made, and the share stopped syncing on that device.
- 185: the device's, fixed the same day. A folder listed for the
  encryption policy was replaced by a file, and the listing stood at the
  file for as long as the folder was looked for.
- 20498 (one losing version kept as two copies) passes since an item whose
  name another took is looked for before it is taken for deleted.
- Both judges', fixed and archived (ruled 2026-12-22): 215065, and 217075
  with the same finding. A folder refused `e2ee_required`, then the
  device's database lost; the new engine sends the folder, the answer is
  lost, and it sends it again. It had heard of no refusal. Exactly that
  history allows the send; after a refusal the device did hear, or with no
  database lost, a send again is still found. With that alone both seeds
  still failed in full, for the world's judge (I7): it let the allowance
  end at the new engine's first long wait. Its first send after the loss
  is allowed too, as the reference model had it; the next run of the
  ranges is to show both seeds passing, and they are in no list.
- E107 (215019, the model alone; archived `open`): the person puts a file
  into a share's folder, the device's database is lost, and the share
  leaves before the file went up. The folder and the file then go up into
  the person's own home. Nothing is lost and nobody new sees it. The model
  is right to object, and keeps objecting. A known limit for now
  (docs/decisions.md, 2026-12-22): the folder is to be held and listed.
- C3 (20701 and 217183; Hearth's, first classed M38, the model's, which was
  wrong; fixed on Hearth, archived). A person renames a folder inside home
  on a device that has not heard that it was moved into a share. Hearth
  should refuse that move, and Hearth's place wins (the owner, 2026-12-06).
  It was made: a folder's move is conditioned on the folder's own number,
  each storage counts its own changes, and the share had given the folder
  the very number it had in home. That needs two equal numbers, so it is
  rare, and most likely with a new share. The folder was back in home with
  nobody told; nothing was lost. The number now counts only with the epoch
  of the storage the folder is in (contract, changelog (x)). The model
  objected rightly from the start. A folder's delete was never open to
  this: its cursor names its storage.
- M39, the model's, fixed and archived (ruled 2026-12-22: the device keeps no
  copy under an ignored name): 216075. Hearth moves a file out of a
  share into a folder whose name the device cannot hold, under a name that
  is also ignored (`.DS_Store`). The device takes its copy away; the model
  expects it kept and listed. Hearth holds the file.
- E108 (216383, 215285 in full; fixed, archived): a device loses its
  database while its synced folder is away; the folder comes back and the
  person confirms it. The device listed its own share's folder
  `mount_place_taken`, though what was in it was what Hearth held, and the
  share did not sync there until the person moved the folder. Nothing was
  lost or sent. The same loss with the folder there was always right.
- E109 (217366, the model alone; fixed. 216205 reads alike, no log): a device is stopped between putting Hearth's new version of a file
  in place and recording it. When Hearth changes the file again, the device
  takes the version it had put there for the person's edit and keeps it as
  a conflict copy, which goes up. A copy too many, nothing lost.
- E110 (217048; fixed, archived; older than the branch, met by the timing
  of `scans-confirm` on one commit): the disk denies a folder while a new
  folder the person made in it is on its way to Hearth, and Hearth puts a
  file in the outer folder's place. After the denial had ended the new
  folder stayed listed `denied`, the outer one stayed for it
  (`holds_listed`), and Hearth's file waited for the name, until something
  changed there. Nothing was lost. (A first cause, found by reading and
  fixed as well, was not this seed's: a refused read noted for a file that
  is gone kept the slow look from the item.)
- E112, now M44 (218215; the model's, fixed, archived). The person moves a
  synced folder into a folder of their own that stands at a share's place
  and is listed `mount_place_taken`. A file somebody deleted on Hearth
  goes there, and a folder somebody renamed there leaves. That is right:
  Hearth is the source of truth (the owner, 2026-12-06), and only synced,
  unedited copies go. The model asked for the folder to be left untouched.
  It allowed Hearth's delete only for an item still at its synced place;
  now for one its person moved in as well. The listing's words told the
  person more than is so, and are changed.
- M43, 215273 and 219041 (the model alone; open, no loss): an upload
  arrives at Hearth and its answer is lost; the web edits the file
  (215273) or deletes it (219041) before the device has heard; the device
  takes its version for one Hearth never had, and keeps it beside as a
  conflict copy, though the web had seen it. One copy too many. On the code
  before too.
- M45, 219218 (the world's judge; fixed, archived): the person edits a file;
  another device moves the file's folder into a second folder, which the
  person deletes before hearing of it. What was moved in survives (R8), and
  the person's edit goes up beside it as a conflict copy. The judge wanted
  the copy gone with the deleted folder.
- M41, 218031 and 219183 (the model alone; open, no loss): a file listed for
  a full quota that Hearth had refused for another file of the same owner
  (219183: `f9.txt` is refused, and an edit of `d1` waits with it). To be
  read against R35 by the model's author. On the old code too. A second
  finding in 218031 was the adapter's, fixed: a losing edit waited as a
  conflict copy for the quota, its base still at the old name, and that row
  hid the row of the folder Hearth had put there.
- M42, 218199 (the world's judge; open, the simulator's): the person renames a
  file of their own into `.hearthsync`, and the judge takes it for a
  content the engine keeps there. On the old code too.
- M40, 215073 (the runner; open, the simulator's): the scenario's one
  confirmation of a replaced root is used, the device is killed before it
  is recorded, and nobody confirms again.

## Seed 159033, a device that stops syncing (2026-12-16): E103

- E103, seed 159033 (the run itself fails: one device stops; on main
  too; shrunk 109 to 19 ops, archived `fixed`). On a device two files
  in one folder trade names. The device sends that to Hearth as moves
  through a transient name; Hearth refuses the second move and then
  the move back (here because the person, meanwhile, put a folder in
  place of one of the two files, and it reached Hearth first), so one
  file stays on Hearth under the transient name, listed
  `swap_interrupted`. The person's delete of the other file is then
  carried out on Hearth, and at that moment the device stops with an
  error of its own database and syncs nothing more, also after a
  restart. Nothing is lost on Hearth or on the disk; the device simply
  no longer syncs. Fixed: the device goes on, the deleted file is gone
  from Hearth, the other file takes the name the person gave it, and
  nothing stays under a transient name. Regression test
  `e103_the_other_member_of_an_interrupted_swap_deleted_does_not_stop_the_engine`.
- 159023 of the same range (the run itself fails; 1 op). A person
  deletes the folder `.hearthsync` in the sync root. The device pauses
  and asks about its root, as it must, and the scenario has nobody
  answer. Not the device's: the generator makes a scenario that cannot
  settle. To be fixed in the simulator's generator.

## Still to class (2026-12-16)

From the readers' and the sets' fresh ranges, each failing on main
too: 174121, 174148, 174181, 161087 (the model alone, I1), 188661,
188715, 188767, 187425, 157143 (shrunk to 19 ops, not traced), and the
six of 158000 to 158399 (158095, 158145, 158177, 158241, 158285,
158366).

## The seeds of 90000 to 93999 not read before, classed (2026-12-15, branch engine-looks)

From the replays of the shrunk scenarios (on main 478b5df; logs with
the hand-over). No list changes: each gets its file when its fault is
fixed or its write-up is taken by its owner (so far 91527, 90132, 90133
and 90935, archived `fixed`).
What was observed, by class.

The engine's:

- 91527: fixed as E92 (the next section).
- 90935 (the world and the model, I10). Fixed as E97.
  `seeds/e97-90935-a-second-spelling-below-a-refused-top-folder-is-not-listed.txt`.
  The encryption policy is on. The person makes a folder at the top of
  home and, in it, two files whose names are one name on the device's
  volume (two spellings). The folder is listed `e2ee_required`,
  rightly; the second spelling was listed `name_clash` below it as
  well, where a refused top folder is listed once, as the folder.
  Nothing was sent or lost. The device now lists the folder alone;
  when the policy lifts and the folder goes up, the second spelling is
  listed for its name. Regression test:
  `e97_a_second_spelling_below_a_refused_top_folder_is_not_listed_on_its_own`.
- 90133 (the world, I10 and I8; the model, I10). Fixed as E94.
  `seeds/e94-90133-a-refused-top-folder-where-a-mount-arrives-is-listed-for-the-mount.txt`.
  The policy is on; the person makes a folder `p4` with a file at the
  top of home (listed `e2ee_required`); then a team folder is moved on
  Hearth onto the place `p4`. The person's folder stayed listed
  `e2ee_required`, which was no longer what kept it from syncing: a
  folder of the person's at a mount's place is listed
  `mount_place_taken`. Nothing was sent or lost. The device now lists
  it for the mount, once, and leaves it untouched. Regression test:
  `e94_a_refused_top_folder_at_a_place_a_mount_takes_is_listed_for_the_mount`.
- 90132 (the model, I10; the world passes). Fixed as E93.
  `seeds/e93-90132-a-file-below-an-ignored-folder-is-not-listed.txt`
  (2 ops). Hearth holds a folder `.DS_Store` with a file `n2.hearthtmp`
  in it. The device ignores the folder, brings nothing of it down, and
  listed the file inside it, `engine_name`. A file below an ignored
  folder is not synced whatever its own name, and what is outside sync
  by the ignore rules is in no listing (R16). The device now lists
  nothing there; a file of that name in a folder it does sync is
  listed as before (R14). Regression test:
  `e93_an_engine_named_file_below_an_ignored_folder_is_not_listed`.

Ruled, and fixed as E95 (two seeds, one question):

- 90343 and 91805 (the model, I7; the world passed).
  `seeds/e95-90343-a-folder-in-place-of-a-file-hearth-edited-keeps-the-name.txt`,
  `seeds/e95-91805-a-folder-in-place-of-an-edited-file-at-the-top-of-home.txt`.
  A file is synced. While the device is offline the file is edited on
  Hearth, and on the device the person deletes it and makes a folder of
  the same name. The device ended with Hearth's edited file at the
  name, on both sides, and the person's folder beside it under a
  conflict copy's name. The lead's ruling (2026-12-15, docs/decisions.md):
  the plan's 3.5 is followed, "file and folder": the folder keeps the
  name and the file becomes a conflict copy on its own side, by a
  rename on Hearth with the file's condition (R11). The device now
  ends with the folder at the name and Hearth's edited file, whole,
  under a conflict copy's name, on both sides. Where the mount refuses
  that rename the ruling on seed 21452 stands. Regression tests:
  `e95_a_folder_put_in_place_of_a_file_hearth_edited_keeps_the_name`,
  `e95_the_same_at_the_top_of_home_under_a_name_with_a_zero_width_space`.

The model's alone (the world's judges pass), for its author:

- 90757 (I10). Hearth's folder `d1` (with a file) is replaced on
  Hearth by a file `d1` while the device is offline; on the device the
  person renames the folder to a name of 255 letters.
- 91100 (I10). A crash of the device falls between a download's
  landing in a read-only share and its record; the person then edits
  the file. After the start the device takes Hearth's file again and
  keeps the person's edit beside it as a conflict copy, listed
  `read_only_create`; the model expects the edit left at the name,
  listed `read_only_edit`. Both contents are kept.
- 91405 (I8, I10). One device moves a folder into a share; another
  edits a file in that folder, its request's answer lost. The file ends
  listed `read_only_edit` on the device that edited it.
- 91871 (I3). A restore of Hearth, then the share is moved to another
  name on Hearth: the model's rule for a base taken up after a restore.

The world's judge alone (the simulator's own, to be fixed there):

- 91809 (R52). The person makes a file in `.hearthsync/` themselves;
  the judge reads it as a copy the engine keeps.
- 90556 (I8, rule F). A device's person edits a file and deletes a
  folder; meanwhile the file is edited on Hearth and moved, by another
  device, into that folder. The device keeps the person's edit as a
  conflict copy beside Hearth's file, in the folder, which stays for
  the file moved into it. The judge holds the conflict copy against the
  person's delete of the folder; it was made after that delete, of an
  edit that must not be lost.

For the lead (the contract's stated limit):

- 90166 (the world, I8; the model does not judge it). A restore that
  the guard never finds (6.8: a backup under a minute old). A device
  that had made a file after the backup was taken, and whose cursor is
  not above the restored head, is told nothing: it holds the file as
  synced and Hearth no longer has it. No request of the device's is
  refused and no answer says the past changed. Whether the world's
  judge is to excuse a device after such a restore, as the model does,
  or the contract is to give the device a way to know, is not the
  engine's to settle.
## Seed 144215, the world's I3 on main (2026-12-15): E98

One of the seven that fail on main 4caeb20 in 144000 to 144399 (the
range engine-cuts' reader and engine-listings ran), read first because
of its guarantee.

- E98, seed 144215 (the world, I3). Fixed.
  `seeds/e98-144215-a-delete-journalled-before-a-shares-folder-was-removed-is-not-sent.txt`
  (5 ops). A file is synced in a team folder that keeps neither trash
  nor versions. Offline, the device's person puts a folder in the
  file's place, and then removes the team folder itself from the
  device. Back online the device deleted the file on Hearth: a request
  it had readied when the file was replaced, sent after the share's
  folder was gone. A share whose folder the person removes from a
  device is no longer synced there and nothing of it is removed on
  Hearth (the ruling of 2026-12-02); the file's content was on Hearth
  nowhere else, and the other devices then lost it too. The device
  now sends nothing into such a share, lists its folder
  `mount_root_missing`, and Hearth keeps the file. Regression test:
  `e98_a_delete_journalled_before_the_shares_folder_was_removed_is_not_sent`.

## The second reader's five of 157000 to 157399, failing on main e4cde5a too (2026-12-16)

- 157172 (the world, I7: a hang; 7 ops). A folder from Hearth is
  replaced on one device by a file, unseen by its watcher; Hearth
  moves a folder into that folder. The device stepped 19,950 times
  without a request. The engine's: E96's third form, fixed on this
  branch with a test in the core (docs/progress.md). The seed passes
  here.
- 157344 (the world's edge judge; 20 ops). Not a loss, and not the
  engine's. A device's person moves a file from outside storage
  (versions off) to home. The device sends its copy to home first, and
  Hearth answers that it holds it (step 264 of the replay, `create
  "a:b"` done). A person in the web app then replaces that new file
  with a folder: the file goes to home's trash. Only after that does
  the device delete the file at its old place on the outside storage
  (step 280). The judge asks that Hearth hold the content at the new
  place at the moment of the delete; it held it when the copy was
  made and checked, and another person removed it since, into the
  trash. Copy, check, then delete, each conditional, is what the
  contract asks (9.5). Without the web person's act the finding is
  gone. The judge's rule is to be narrowed: a content the device's own
  finished copy put at the new place counts, whatever another person
  did to it afterwards.
- 157123 (the model alone, I7; 11 ops). In the model's view a conflict
  copy is on Hearth again after a person deleted it. The world and
  the engine's own judge pass. For the model's author.
- 157143 (I8 by the engine's judge and the world's, I10 by the
  model's; 19 ops): an item not converged at rest on one device. Not
  classed: to be replayed.
- 157279 (the world alone, I10; 6 ops). Replayed. Hearth holds
  `f7.txt`, a file another device renamed to `F7.TXT`, and
  `STRAẞE`; the device is on a volume that takes names as one
  regardless of case, and still holds the renamed file under its old
  name `Straße`. That file cannot take `F7.TXT` there while `f7.txt`
  holds it, so it is listed `name_clash` and stays where it is; and
  `STRAẞE` cannot come down while the first still stands at `Straße`,
  one name with it on that volume, so it is listed `name_clash` too.
  A chain of two waits, each behind a name really held (`f7.txt`
  holds its own), not two items holding each other up: the judge
  counts the items at `Straße` and finds both listed. Taken for the
  world judge's; read from the requests and the finding's line, the
  listings' own texts not printed.

## Four seeds of 150000 to 151399 that fail on main, read first for their guarantees (2026-12-16)

From the ranges run beside E98's and the looks' answered heads (the
same failures on main 05cc1bf). Shrunk on main; the others of those
ranges are not read yet.

- 151314 (the world, I7: a loop; 6 ops). E96's fault, the second
  form: a device's person renames a folder, its watcher misses it, and
  Hearth holds a new file in that folder; the device read the file
  from Hearth 1,000 times in a row, each time refused its place. On
  this branch, which holds E96, the seed passes (393 steps, 0 failed).
- 150304 (the model, I1; the world passes; 8 ops). On a volume without
  birth times a folder holding nothing the device knows is renamed
  twice by the person. The device cannot prove it is the same folder,
  so the old one is deleted on Hearth and a new one made: the limit
  docs/core-design.md states for such volumes (E36), an empty folder,
  nothing lost. For the model's author.
- 151136 (the world, I2; 9 ops). One read of a file gives altered
  bytes (`bitrot`) and the person moves a file just before a step, as
  in 137376 (below), which was the world judge's own. Taken as the
  same; not replayed.
- 151077 (the world, I9; 6 ops). A device's database is deleted while
  another device's write meets a restore of Hearth; afterwards a
  conflict copy holds the same content as the file beside it. Not
  classed: to be replayed.

## Seed 144352, the engine's own I8 and I10 on main (2026-12-16): E99

Another of the seven that fail on main in 144000 to 144399.

- E99, seed 144352 (the engine's own I8 and I10, the world's too).
  Fixed.
  `seeds/e99-144352-a-folder-listed-for-its-name-is-listed-again-after-a-denial-ends.txt`
  (9 ops). The person makes a folder under a name Hearth does not
  take (255 letters of two bytes each); it is listed for its name.
  The disk then refuses the device reading it for a while. When it
  can be read again and the person makes a file in it, the folder is
  on the device, not on Hearth, and listed for nothing; the file in it
  is listed `stuck`. Nothing is sent or lost. The device now lists
  the folder for its name again once it can read it, and the file
  waits inside that listing. Regression test:
  `e99_a_folder_listed_for_its_name_is_listed_so_again_after_a_denial_ends`.

## Seed 137376, the world's I2 on main (2026-12-15)

One of the five that fail alike on main 5a63096 and on engine-listings
in 137000 to 137399, read first because of its guarantee. Shrunk (6
ops) and replayed on main: not a loss, and not the engine's.

- A file is synced on four devices; one edits it. On another device
  the disk gives one read of a file altered bytes (`bitrot 1`), and the
  person moves the file into a folder just before the step that brings
  Hearth's new version down; the engine reads the folder before that
  step. The new version then replaces the file at its new place. The
  judge reports the content that was there as "not recorded as synced"
  and gone. That content is the version every device had synced and
  Hearth still keeps as the file's earlier version. The read that was
  altered left the device's picture of the moved file with another
  hash than the file's real content; the step's own check, which reads
  the file under its temporary name, found the synced content and took
  it away, as it may. The judge compares with the picture, not with
  what the check read. The world judge's own (a replace judged against
  a picture made from an altered read), to be fixed there.
- The other four of that range (137023, a file made in `.hearthsync/`;
  137089; 137258 and 137283, the run's scenario rule) are not read yet.

## The five of 133000 to 133399, classed (2026-12-15, branch engine-folder-gone)

The range the third reader of E90 ran; the same five on main fcacdc6.

- E96, seed 133184 (the world and the model, I7: one device never
  rests). Fixed.
  `seeds/e96-133184-a-folder-made-in-a-folder-replaced-by-a-file-does-not-spin.txt`
  (5 ops). A folder that came from Hearth is on a device. Its person
  replaces it with a file of the same name, and the device's watcher
  misses it. Another device then makes a folder inside that folder on
  Hearth. The first device tried to make the new folder on its disk,
  was refused by the disk (a file stands where the folder was), and
  tried again at every step for ever, doing nothing else. With a file
  arriving in the folder instead of a folder, it read that file from
  Hearth again at every round, as endlessly. Nothing was lost. The
  device now reads the place that refused it, finds the person's file
  there, and goes on from what is there. Regression test:
  `e96_a_folder_to_be_made_in_a_folder_replaced_by_a_file_does_not_spin`
  (a folder and a file arriving; ext4's and APFS's rules).
- 133194 (the model, I10): an entry bearing one of the engine's names
  in a folder the device ignores (`Team/~$n2.docx/n5.hearthtmp`). E93's
  fault; it passes on the branches that hold E93.
- 133277 (the model, I3 and I7; 7 ops). Read against the contract
  and replayed: not the engine's. Offline, a device's person moves a
  folder inside home; Hearth meanwhile moves that folder into a team
  folder. Back online the device sends its move before it has read the
  feed, with the one epoch of the mount its plan read (home's), and
  Hearth makes the move: the folder ends in home where the device's
  person put it, on both sides. The model expects both mounts' epochs
  on the request (I3) and the folder in the team folder (I7).
  Contract 8.1 has this very case: a write names the epochs of the
  storages its plan read, and a storage it touches without naming it
  ("a file the device moves inside its home mount, which the web has
  moved into a share") is judged by the write's ordinary conditions
  only. So the I3 is the model's. What is left is a question for the
  contract, not the engine: Hearth accepted a move planned before the
  device knew of Hearth's own move of the same folder, because the
  move's condition still held, so the later request won where the
  plan's rule for a folder moved on both sides would have Hearth's
  place win.
- 133359 (the model, I7): content the model holds deleted by a person
  is on Hearth again, deep in a tree of folders. The family of 31159's
  open I7 (91050, 91451, 92319, 93158): the model's.
- 133389 (the model, I10): a folder `Team` listed `mount_place_taken`
  that the model does not expect listed so. To be replayed.

## The five of 131000 to 131399, classed (2026-12-15, branch engine-folder-keeps-name)

The range the second reader of E90 ran; the same five on main. Shrunk
on this stack's engine; none is archived yet.

- 131107 (the world, R52; 1 op): a file the person makes in
  `.hearthsync/`. The world judge's own, the third seed of this kind
  (91809, 74193).
- 131187 (the world, I8; 5 ops): on ext4, offline, the person renames
  a folder, deletes it, and makes another folder; the volume gives the
  new folder the freed number. The device deletes the first folder on
  Hearth, as the person did. The judge reads the new folder as the old
  one moved. The world judge's own (a number handed out again read as
  a move), as 90225.
- 131150 (the world, the edge of the primary store): a file moved by
  the person into outside storage, which Hearth's backend then renames
  there. The judge looks for the content at the path the person gave
  it and holds the delete at the old place against its absence there.
  The world judge's own (the edge judged by path), as 92142.
- 131111 (the model, I1; 8 ops): a device's root is replaced and then
  vanishes twice around the making of a file on it. The model expects
  the file's content on Hearth or listed; the world passes. The
  model's, to be written up for its author with the replay.
- 131249 (the model, I6; 9 ops). Replayed and read: the model's. An
  empty folder takes the root's place (the volume unmounted), unseen
  by the device, which is at rest; then the database is deleted. The
  device starts as a new one on the folder that stands at the root's
  place: it writes its marker there, brings Hearth's files down into
  it, and sends the person's rename of one of them to Hearth as a
  move. When the settled point gives the first volume back, the device
  finds another folder than the one it marked, stops for the root, and
  after the person's "go on" compares that folder with Hearth by
  content: the file under its old name goes up again as a new file.
  Nothing is removed on Hearth and nothing lost. Each step is what the
  plan has for it: a device without its database has no memory of an
  earlier root (I12), and a folder changed under a marked root is a
  stop (I6). The model holds the root to be the replaced one from the
  fault to the answer, through the deleted database, and so counts the
  move against I6. For the model's author: a deleted database ends
  what the device knew of its root.

## The six of 74000 to 74399, classed (2026-12-15, branch engine-listed-below)

Run again with their shrunk scenarios on this branch's engine (the same
six as on main, each found by one judge only). None is archived yet.

- 74193 (the world, R52; 1 op): the person makes a file in
  `.hearthsync/` themselves, and the judge reads it as a copy the
  engine keeps. The world judge's own, as 91809.
- 74299 (the world, I8; 10 ops): two files whose names are one name on
  an NTFS device (`K` with the Kelvin sign, and `kk`), in a folder
  below one that Hearth renamed to a name NTFS cannot hold (a trailing
  space), which the device therefore keeps under its old name. The
  judge compares both of Hearth's files at one device path through
  that pair and finds two items for one. The second spelling is a
  clash its own listing answers for. The world judge's own (its pairing
  of a clash below a folder held under another name), to be read with
  the judge's code before it is changed.
- 74357 (the run's scenario rule, with the model's runner rule, I8 and
  I1; 8 ops): the disk is full, the root is replaced, and the person's
  "go on" cannot write the new root's marker; the device stays stopped
  and the scenario confirms no more. The plan's fourth piece (the host
  says so; the runner and the generator answer it), with 90697, 92529
  and 93787.
- 74273 (the model, I7; 7 ops): offline, the person deletes a file in
  a share and makes a new one of the same name; meanwhile Hearth moves
  the file out of the share. The device sends the new content to the
  moved file, at its new place, and nothing stands at the old name; the
  model expects the new content at the old name as a new file. The
  content is kept either way. The model's, or a ruling (whether a file
  made again under its name is the same file edited).
- 74038 (the model, I10; 6 ops): an NTFS device deletes a folder in
  which Hearth holds a file with a name that device cannot hold (a
  trailing space). The model expects the folder back on the device,
  listed `kept_for_ignored`; the device does not list it so. The
  model's by its judge, with a doubt: to be read against R21 part 3
  and R49 before it is written up for the model's author.
- 74345 (the model, I10; 8 ops): a share leaves, the root is replaced
  and confirmed on two devices; one device then shows a listing
  `no_longer_shared` with an empty path. The model holds that no mount
  left that path. To be replayed: the path shown for a departed
  share's folder that has no place on the new root looks like the
  observation's, not a second listing.

## Seed 93806 of the fresh range 90000 to 93999 (2026-12-15)

Of the 45 seeds that fail in 90000 to 93999 on main 478b5df (all
shrunk; Hearth's docs/todo.md lists them), the first classed and fixed,
taken first because a device deletes on Hearth what no person deleted.

- E90, seed 93806 (the world, I8; the model, I1). Fixed.
  `seeds/e90-93806-a-folder-moved-by-hearth-is-not-deleted-after-a-stop.txt`,
  5 ops. Two devices on volumes that keep no birth times (NFS), and a
  share `Team`. The web moves the empty folder `n1.md` of home into the
  share, to `Team/n4.txt/n7.pdf`. Lap follows the move on its disk and
  is stopped before its next step ends. After its start it sends
  `delete-folder` for `Team/n4.txt/n7.pdf`: the folder the web had just
  moved is deleted on Hearth, and no person of that device took it away.
  On the device the folder stands at its new name throughout. Only a
  folder that holds nothing the device knows goes this way, and only on
  a volume without birth times; with a file in the folder, or on ext4,
  APFS or NTFS, the same stop ends with the folder at its new place on
  both sides. No file's content is involved. The device now keeps the
  folder where Hearth moved it, sends no delete and lists nothing. Its
  regression test is the core's
  `e90_a_folder_the_engine_moved_is_not_deleted_on_hearth_after_a_cut_before_the_record`
  (volumes with and without birth times, the folder empty and not, a
  move inside home and into a share, with a start after the stop and
  without one).
- E91, seeds 90363 and 92155 (the world, I10; 90363 the model too).
  Fixed. `seeds/e91-90363-a-refused-top-folder-moved-into-another-is-listed-once.txt`
  (5 ops) and
  `seeds/e91-92155-a-refused-top-folder-moved-into-another-beside-outside-storage.txt`.
  With the encryption policy on, the person makes two folders at the
  top of home, one with a file in it; Hearth refuses both
  (`e2ee_required`) and each is listed. The person then moves the first
  into the second. The second is still listed, rightly; the moved one
  stayed listed `e2ee_required` under its new path for good, though
  the policy refuses folders at the top of home and it is no longer
  one. Nothing is sent, removed or lost either way. The device now
  lists the top folder once and nothing below it; when the policy
  lifts, everything goes up. Regression test:
  `e91_a_refused_top_folder_moved_into_another_is_no_longer_listed_on_its_own`
  (it fails on the engine before the fix with both paths listed).
- E92, seed 91527 (the world, I8 and I10; the model, I7 and I10).
  Fixed. `seeds/e92-91527-a-file-below-a-folder-whose-delete-is-locked-is-not-listed-stuck.txt`
  (5 ops). A folder with one synced file; a lock is put on Hearth on a
  path inside the folder; the device's person replaces the folder with
  a file of its name. The device asks Hearth to delete the folder and
  is refused 423. From then on the file the person had deleted with
  the folder stayed on Hearth, and the device listed it `stuck`
  ("waiting for another item that cannot change; reported as a fault"),
  beside the folder listed `locked`. Nothing was lost. The device now
  deletes that file on Hearth by itself (it is not the locked path),
  lists the folder alone, `locked`, and deletes it when the lock ends.
  Regression tests:
  `e92_a_file_below_a_retyped_folder_whose_delete_is_refused_is_not_listed_stuck`
  and `e92_a_lock_on_one_file_holds_that_file_and_the_folder_not_the_rest`.
  The core's stand-in for Hearth did not refuse the delete of a locked
  folder, nor of a locked file, which is why only the simulator met
  this; it refuses both now.
## M34 to M36 fixed in the model (branch model-fix-71k, 2026-12-15)

Three seeds of the fresh range 71000 to 71399 on main 478b5df failed
with the model alone; the world's judge passed them. Their shrunk
scenarios are archived in crates/sim/seeds/ (`m34-71061-...`,
`m35-71148-...`, `m36-71282-...`), now `fixed`. Each was the model's,
read against the plan and the contract; none is an engine finding.

- M34, seed 71061 (I1 and I2, "entries []"). Desk, offline, moves the
  synced `d1/f2.txt` out of `d1`; the web deletes the file (Hearth's
  trash keeps c1 for it) and Phone-1 deletes `d1`. Back online, Desk
  takes Hearth's delete (R55): it forgets `d1` and its synced rows one
  step before it removes the moved file. The model then found no synced
  row with c1 and judged the file as content Hearth never received. A
  file the person only moved is still the synced file of its entry
  (the model's I2 text): where the device has let go of the row, I1 and
  I2 now read the row the file stood for when its person moved it, with
  the same content. Tests: the checker test
  `m34_a_file_moved_out_of_a_folder_hearth_deleted_stands_for_its_entry`
  (with its edited twin, which is still a loss).
- M35, seed 71148 (I1 at the settled point, "which no person replaced").
  The web writes c0 into `n6` a second time (after c8 and c9), then c10.
  The settled outcome retires a file's content once however many people
  replace it, and its record of the first replace held the second c0, a
  new version, for retired already. A content written into a file is a
  new version, which a later replace retires again; "once" stays for two
  people replacing one version. Test:
  `m35_seed_71148_content_written_again_is_a_new_version` (with a twin:
  offline, a synced file deleted, made again with the same content and
  deleted again).
- M36, seed 71282 (I10). In a read-only share Lap adds `p3` to the
  synced folder `Team/n2.txt` (listed `read_only_create`); the web makes
  the folder a file, deleting the synced `p1` in it, and Lap removes
  `p1`. Read against the plan: the permissions row is "local create in a
  read-only folder: stays local, listed", which names the new item; I10
  holds "items the engine cannot sync", and `p1` syncs (its delete); I1
  and R55 take Hearth's delete of synced, unedited content as it is. The
  lead ruled the same for `mount_place_taken` ("the unedited rest of the
  folder leaves by the ordinary rows", review 7 finding 2) and for
  `e2ee_required` (seed 20137). The model was wrong: a `read_only_create`
  folder now lets go of a synced item at its row, with the row's
  content, whose entry Hearth no longer has; the new item, and an edited
  synced file, stay held. Test:
  `m36_hearths_delete_reaches_the_synced_files_of_a_read_only_create_folder`.

Each new test fails on main 478b5df and passes on the branch; the three
seeds replay clean with `--model`. The quick set on the branch: 71000 to
71399 fails only 71053 (E89, fixed on sim-seeds-71k). A fresh range,
74000 to 74399, fails six seeds, the same six with the same reports on
main's model, so none comes from this change; not classed yet:

- 74038 (Sim generator): I10 by the model, at `N2.JPG`.
- 74193: R52 by the world, at `.hearthsync/Straße`.
- 74273: I7 by the model, at `Team/f6.txt`.
- 74299: I8 by the world, at `d8/level-178/trailing /level-926/kk`.
- 74345: I10 by the model, at the root.
- 74357: the run's scenario rule, the model's runner rule, I8 and I1 by
  the model.
## The fresh range 71000 to 71399 on main 478b5df (2026-12-15)

Four seeds failed, the same on dc16e22 and 478b5df (found when
received-conflicts was read again). Each was run again on the bench machine,
shrunk, and archived in crates/sim/seeds/. Variants of the shrunk texts
(below) show what each failure depends on. One is the engine's and is
fixed; three are the model's alone, fixed since in the model (M34 to M36 above).

- E89, seed 71053 (the world and the model, I7: a hang). Fixed.
  `seeds/e89-71053-a-case-only-rename-to-an-ignored-name-rests.txt`,
  14 ops. On an APFS device (names are one regardless of case) the
  person renames the synced file `d3/.ds_sTORE` to `d3/.DS_Store`: same
  file, only the case changes, and the new name is one sync ignores
  (R21 (a): a delete for Hearth). The device plans the delete on Hearth
  and turns it back at every step. It never sends the request, never
  rests, and its last 19,997 steps all report work done. Only a volume
  that folds case (APFS, NTFS) can meet this, and only through a rename
  that changes nothing but case, into a name on the ignore list
  (`report.TMP` to `report.tmp` on a Mac or on Windows is the same
  case). A Linux volume that does not fold case never meets it. The
  engine now deletes the file on Hearth once (it goes to Hearth's
  trash), keeps the file under its ignored name on the device, and
  rests. Its regression test is the core's
  `e89_a_case_only_rename_to_an_ignored_name_is_a_delete_for_hearth`
  (it fails on 478b5df with "did not settle"). The archived seed hangs
  on 478b5df and passes with the fix, and so does the whole seed 71053.
- M34, seed 71061 (the model alone, I1 and I2). Fixed in the
  model (M34 to M36 above).
  `seeds/m34-71061-a-file-moved-out-of-a-folder-both-deleted-on-hearth.txt`,
  10 ops. Desk is offline. The web deletes `d1/f2.txt` (Hearth's trash
  keeps c1). Desk moves the file out of `d1` to the top
  (`Budget (conflict Lap, ...).xlsx`), and Phone-1 deletes `d1`. When Desk
  is back, its move is refused 404. It takes Hearth's delete (R55):
  `d1` goes, and the moved file with content c1 is removed. The model
  finds c1 lost, and "unsynced" content removed, with "entries []": it
  does not tie the removed file to the entry the web deleted. The
  world's judge holds c1 in Hearth's trash for that entry and passes. The
  name that looks like a conflict copy plays no part: the same scenario
  with `Budget.xlsx` fails alike. With the move kept inside `d1` (to
  `d1/f2 (conflict ...).txt`) it passes. What decides it is a move out
  of a folder that leaves the device in the same settle as the moved
  file. As observed, Desk removes `d1` from its disk two steps before it
  removes the moved file (the model's steps 165 and 167); the model's
  finding is at the second. The model's I2 text says that a file the person only
  renamed is still the synced file.
- M35, seed 71148 (the model alone, I1 at the settled point). Fixed in the model (M34 to M36
  above).
  `seeds/m35-71148-content-written-again-then-replaced.txt`, 8 ops. Work
  makes `n6` with c0, and it goes up. The web then writes c8, c9, c0
  again, and c10. Both devices end with c10, Hearth holds c10, and its
  versions keep the rest. The model reports c0 "which no person replaced
  or deleted" as lost, though the web replaced it twice. With the
  web's second c0 changed to a fresh c11 it passes, and so it does
  without c8 and c9 (c0, then c0 again, then c10). The failure needs one
  content written by people twice, with another content between, before
  the last replace.
- M36, seed 71282 (the model alone, I10). Fixed in the model (above).
  `seeds/m36-71282-a-hearth-delete-inside-a-read-only-listed-folder.txt`,
  5 ops. The share Team is read-only for Lap (`perms=1`). Lap adds
  `Team/n2.txt/p3` (listed `read_only_create`). The web turns the folder
  `Team/n2.txt` into a file, so the synced `p1` inside it is deleted on
  Hearth, and Hearth's trash keeps c1. Lap lists its folder
  `read_only_create` and Hearth's file `name_clash`. It keeps `p3`, and
  takes Hearth's delete of `p1` (R55). The model holds `p1` as part of
  the listed item, to be left untouched. The world's judge excuses only
  what is on the device for the refusal (the folder and `p3`) and
  passes. With the share writable (`perms=31`) the scenario passes. The
  reading to follow is R55 and the world's (a listing does not stop
  Hearth's removal of synced content below it). If the lead reads the
  listing as covering the folder's synced files too, this becomes an
  engine finding instead.

None of the three model findings was listed in an expected list: the
fresh range has no list of its own. The archive held each one `open`
until branch model-fix-71k fixed them in the model (above); they are
`fixed` there now, outcome `pass`.

With E89 the named set (1 of 2,566 failing, as listed), quick 0 to 199
(none failing) and the archive gave no difference from their lists: the
extra folder listing of the look moved no fault armed at the n-th disk
call into another outcome.

The next fresh range, 90000 to 93999, on this branch: 45 of 4,000 fail,
30 in 90000 to 91999 and 15 in 92000 to 93999. Each of the 45 fails on
478b5df (before E89) with the same invariant, at the same step and in
the same words, so none comes from E89. They are classed on their own.

## Transfers stepping together (branch fast-first-sync, 2026-12-10): classed after the review

The review of the branch (docs/reviews/2026-12-10-fast-first-sync.md)
classed what the lists said; the lists now say it:

- E88 (the engine's, older than the branch; the review's N1): after a
  power cut between a new file's landing and its record, the person
  renames the landed file before the restart. The restart finds
  neither the temporary file nor the target and does not look for the
  file the landing left by its number (`TransferRow::new_file_id`), so
  the renamed file goes up as a new one beside Hearth's (a duplicate;
  nothing lost, I1 holds). `sim-a-reused-number-at-a-moved-files-old-place-is-another-item`
  meets it on this branch (cuts 30 to 34 of 90; on phase2 cut 26):
  archived as open with that outcome. Not fixed: finding the file by
  its number means a search of the tree the scanner owns.
- The three archived failures that pass now (31091, 31159,
  `sim-a-replace-before-an-unheard-restore-is-hearths-own-change`):
  `# status: unreached`, a status added for this (docs/sim.md): the
  findings stand open, the scenarios no longer meet them at the new
  pace. 31159's kind is met on this branch by fresh seeds 31489 and
  31701; for the other two a scenario at the new pace is wanted.
- Not reached by the simulator: an answer of a grouped step left
  unread (the review's B1). The simulator puts one download in place a
  step, and 72 scenarios with a refused landing flush (`fault
  flush-refused`) beside uploads end alike with and without the fix;
  the core's `tests::grouped_unread_answers` are its only guard (the
  review's N4; the addendum of 2026-12-10).
- Fresh range 31400 to 31799 (the review's rulings): 31477 and 31523
  are the model's (M): 31477, two requests of one step sent together
  and both refused 412 `epoch` (the second was sent before the first's
  refusal was heard; the contract now says so, sync-api.md 8.1, Hearth
  branch sync-batch); 31523, a move answered 200 because the entry was
  already in place (9.5) read by the model as a write on a stale
  condition. Their fix is in `crates/model`, which this branch's author
  may not write (AGENTS.md: the model's author never reads the
  planner); for the model's author. Fixed there (branch
  model-ffs-fixes, merged): both pass on 03e9802.
- The seven left in that range on 03e9802 (`quick --model --first 31400
  --count 400`), each classed by what is seen and by whether the engine
  before the branch does the same:
  - 31489, 31701 (the model alone, I7: content a person replaced or
    deleted after seeing it is on Hearth again): 31159's finding (phase
    2 section), met at the new pace; archived as open under it
    (`ffs-31489-a-lost-answer-then-a-removal-behind-hearths-back`, `ffs-31701-edits-racing-moves-bring-back-replaced-content`). For the lead and the contract,
    as 31159.
  - 31421 (the world alone, I10: Desk lists `d10` as a mount that left,
    where no mount left at that path; the model passes). Older (the
    same on phase2 83001f4). Of 31061's kind: the world's reading of
    when a mount's place is listed; for the lead.
  - 31493 (the model alone, I10: Desk uploads `cache.tmp/f4.txt`, a
    file inside a folder whose name ends `.tmp`). Older. The world
    passes; the model takes everything below such a folder as outside
    sync. Which reading the rulings on ignored names (R14, R16) give
    for a folder's contents is for the lead; not traced further.
  - 31515, 31531 (the model alone, I7: where the model's settled
    outcome has nothing, a conflict copy's name holds a folder). Older.
    The world passes; not traced further: for the model's author and
    the lead.
  - 31720 (the model alone, I7: `Team/a*b` a file where the model
    expects a folder; a name one of the devices cannot hold). Older.
    The names corpus's question of a name refused on one volume and
    retyped on another: for the model's author.
  None is new with the branch; none is listed in an expected list yet
  (no `quick-expected-31400.txt`): that list wants the lead's finding
  ids for the five.

## Transfers stepping together (branch fast-first-sync, 2026-12-10): what the lists say now, not yet classed

The engine now takes several transfers a step on, so every run paces
its requests and disk calls otherwise than before, and a fault armed
"at the n-th call" falls elsewhere. On this branch the simulator's
devices put one download in place a step (the model reads one visible
change of the disk a step: before that bound, every scenario with two
new files failed the model's runner rule, "found several changes in
one step"). With the bound, the archive and the named scenarios differ
from their lists in five places. None is classed yet, none is listed
as expected, and the two tests that hold the lists fail on them until
each is: this section is the record, for the simulator's owner and the
lead.

- `sim-a-reused-number-at-a-moved-files-old-place-is-another-item`
  (archived as passing): now I7 by the model, at `n1.txt`. What is
  seen: a new file comes down to Desk and stands in its folder; the
  power is cut before Desk has recorded it (the scenario's cut at
  Desk's 33rd disk call now falls there; it reported nothing unflushed
  lost); before Desk starts again the person renames that file; after
  the start Desk sends the renamed file to Hearth as a new file, with
  the content Hearth's file had before somebody replaced it, and
  brings Hearth's file down beside it. The same run with one transfer
  a step, and with the scan's hash read waiting as before, ends the
  same way, so the cut's place decides it, not the files stepping
  together. The engine before this branch does the same: the
  scenario with its cut moved over Desk's disk calls 1 to 90, judged
  by the model, ends with this finding at call 26 on phase2 83001f4
  (one place of 90) and at calls 30 to 34 on this branch (five places;
  the landing and its record are now two steps with the flushes
  between). The other 85 places pass on both. So the behaviour is
  older than this branch, which widens the window it is met in; it is
  not classed (engine or model) and wants the lead.
- `phase2-31091-two-devices-keep-one-version-after-a-restore`,
  `phase2-31159-a-lost-answer-then-a-delete-on-the-web`,
  `sim-a-replace-before-an-unheard-restore-is-hearths-own-change`
  (archived as failing, open): each now passes. Nothing was fixed:
  the scenarios no longer reach what they showed. The faults behind
  them stand as written below and want scenarios that reach them at
  the new pace.
- `regressions/deleted-files-after-failed-listing`: its last fault,
  `fault "Lap" stall 4`, never happens (`scenario[Run]`): fewer
  requests are left after it is armed. With one transfer a step the
  scenario passes as written.

Not run on this branch's last code: the quick set against its list,
a fresh range, the mutation check (docs/progress.md, 2026-12-10).

## The fresh range 31000 to 31399 on phase2 (2026-12-09)

Six seeds of the 400 failed, on main 7bb5832 and on the phase 2 branch
alike. Each was shrunk and is archived in crates/sim/seeds/ (the
`phase2-` files). One was the engine's own check; none is an engine
fault by the rules as decided; five wait for the lead.

- 31239 (fixed, the engine's I8 check): a file replaced on the device by
  another while Hearth's is locked. The new file waits for the place the
  locked one still holds on Hearth, which the one listing names; the
  world and the model agree. The engine's own I8 function counted the
  new file as unconverged; it now counts a new item at the place a
  listed item still holds on Hearth as covered by that listing.
- 31091 (the world alone, I9): after a restore and a delete on the web,
  Desk makes d1/f3.txt again with its version while Lap, which has not
  yet read the feed, keeps the same version as a conflict copy. Each
  device acts on what it knows then; the model passes. The world counts
  a conflict copy equal to a file another device made in the same
  moment.
- 31071 (the world alone, I8): the state database is lost, and the
  person renames a file before the engine has read the folder again.
  With no record of the move both names are kept: after a lost database
  nothing is deleted. The model passes; the world reads it as a move
  undone.
- 31061 (the world alone, I10): the share Team leaves, Desk (offline)
  removes its folder and makes a new, empty Team, and the share comes
  back. Desk takes the new folder as the share's. The model passes; the
  world reads the rulings on E49, E62 and of 2026-12-02 as asking for
  `mount_place_taken`. For the lead: which reading holds for an empty
  folder put where the person removed the share's own.
- 31159 (the model alone, I7): Desk's replace of d2/f5.txt lands but its
  answer is lost; the web then deletes the file. A removal marker says
  nothing of the content, and a replace carries `If-Match`, so the
  device cannot tell whether the delete came first (its write refused)
  or second; it keeps its content (8.5: nothing is settled), which puts
  it back. The model takes the delete as made after the content was
  seen. For the lead and the contract (a marker's last hash would
  settle it).
- 31385 (the world and the model, I10 and I8): Lap's upload is refused
  `scan_unavailable`, then Desk renames a folder above the file. The
  engine keeps the listing until R46's slow timer, as docs/decisions.md's
  table of listings says (the slow timer, or a change of the item). The
  simulated refusal stands on a path, so after the rename the world and
  the model find the reason untrue at the new one; a scanner's refusal
  is the server's, not the path's. For the lead: the world's refusal
  could follow the entry.

## The mass-change guard rewritten (engine core-fix 6f067cd, model-fix 507f926; sim-final dcd8fc1 and after)

- M6 (mass-guard/mg-1 and mg-5, the model alone): the model's R1 line is
  the files still synced, without the count's own removed files, which
  the lead's ruling (b) counts as there; its two findings in mg-1 fall
  before any question was due (sim-final-out/mass-guard-1-dcd8fc1.txt).
- E79, withdrawn: the simulator's. The first mg-1c kept the device
  offline across the web's 940 acts, 6.5 days of the world's clock, so
  the count of the first 51 removals had ended by R1's quiet day; the
  engine asked "140 of 149" before any of the 140 went. The world forgot
  an ended count only when it counted the next file, so at the answer it
  took the ended count's 51 as done, approved 89 of the 140 and reported
  the rest. Fixed: a count past its quiet day is no part of a pause or
  of what its answer approves (test
  a_count_ended_by_a_quiet_day_is_no_part_of_a_pause, failing first:
  .work/logs/qd0-test-before.log). That scene is now mg-1d; mg-1c keeps
  no engine step between the acts (no time passes). On 6f067cd the engine
  asks "191 of 200" in mg-1c and "140 of 149" in mg-1d, both as the
  rulings give; the world passes both (.work/logs/qd2-mg1cd.log).
- M8 (mg-1c, mg-1d, the model alone): the model takes the mount's 949
  synced files for the line, not the files that are to stay after the
  heard move of 800 out of the mount (ruling (a)), and reports both
  questions as not due.
- E80 (quick 20607, the world): the engine pauses counting 61 files of a
  mount that has 5 (the world's check that a pause's own numbers hold).
- E86 (was M7, the lead's ruling 2026-12-06: the engine's): after a deny
  ends at a settle the engine does not look at the denied place again
  within a slow period. The world passed it (the settle that lifted the
  denial still excused the listing) and now finds it
  (regressions/sim-a-folder-kept-for-a-listed-item-beside-a-file-at-its-name,
  .work/logs/n5-m7.log).
- E87 (quick 22819 on 926aba4, engine core-fix 4c757c7; the engine's,
  world and model agree; the seed passed on 284ffdc): an edit and a move
  refused for a lock (423), then the web deletes the locked file: the
  device still lists its file locked and its edit never reaches Hearth
  (regressions/e87-a-locked-file-deleted-on-the-web-is-no-lock-for-the-device,
  .work/logs/n8-s22819.log).
- E85 is now judged as the owner ruled on 2026-12-06 ("Hearth is source
  of truth"): Hearth's c5 taken, no copy of the synced c2 in the
  computer's trash; the twin with a local edit keeps it as a conflict copy.
- E85 (quick 23185 on 9204253, engine core-fix 284ffdc; the engine's,
  world and model agree): a file synced in a share without versions is
  edited on the web and then moved into home; the device follows the
  move and downloads the new content over its old one without keeping
  the old one in the computer's trash, which no version on Hearth holds
  (I1). Scene regressions/e85-a-replace-made-in-a-share-without-
  versions-then-moved-home (.work/logs/m7-s23185.log).
  Fixed on core-fix e8f2c47 (merged as 4c757c7; schema 20, the base
  marked outside_versions): the scene and seed 23185 pass
  (.work/logs/n1-e85.log, n1-s23185.log); off the list.
- E83 is gone on core-fix 284ffdc (the engine lists the APFS pairs
  name_clash; the model holds those untrue: M10). M9 passes on
  model-fix cd3c5bd.
- E83 (world/names-as-real-disks-measured-them, on 226a12e): with the
  simulated volumes comparing names as real disks answered (GitHub run
  47503601807: APFS folds case fully), an APFS device takes Straße and
  STRASSE from Hearth as two names where its disk holds one, and reads
  STRASSE again a thousand times (I7). The engine's author is changing
  its keys to the measured table.
- Off the list on e5dde1a (engine 226a12e, model 0032a5e): E77, E78
  (outside-check nb- scenes) and M7 pass
  (.work/logs/h4-e5dde1a-named.log).
- E81 (quick 22248 and 22598 on 8d4f553, the engine's;
  regressions/e81-a-folder-the-disk-refused-is-made-once-the-permission-is-back):
  a folder whose making the disk refused stays listed `denied` after the
  permission is back. The host names the folder above as changed; its
  read wakes only denied children (a mount's own folder is none), and
  the slow look at denied writes takes files only (`denied_place` keeps
  `Kind::File`), so nothing makes the folder before the full rescan.
  Fixed on core-fix-hash 0eaf242 (the folder read and the slow look make
  it): the E81 scene and seed 22248 pass there (.work/logs/y2-*.log).
  Seed 22598 then showed the simulator's own part: a lifted denial gave
  the slow look no time before the next settled point; settling now
  waits for it (`Device::permission_back`; scene
  regressions/sim-a-lifted-denial-gets-the-slow-look, failing first:
  .work/logs/y6-before.log, passing y6-after.log).
- E82 (quick 22798 on 8d4f553): a download of an entry whose hash Hearth
  does not know (R19; `admin backend-retype`), altered in flight, is
  placed and recorded as synced. The lead's ruling, 2026-12-05: the plan
  verifies a hash-null download by size and etag only (a written limit),
  and repairs it when Hearth's hash for that etag arrives. The world now
  judges that rule: the link names the content of a hash-null download
  it altered (`Link::take_unverified`); R27 (I3) and the engine's I4 take
  it as agreed and whole, and I8 as equal to Hearth's while Hearth knows
  no hash of the entry, then holds the device to Hearth's bytes (test
  a_hash_null_download_is_agreed_by_size_and_etag, failing first:
  .work/logs/x7-r19-before.log in the sim-exp worktree; scenes
  regressions/e82-*: the repair passes on engine 226a12e, the plain one
  fails by the model alone, M9).
- M9 (regressions/e82-a-hash-null-download-altered-in-flight, the model
  alone): the model holds the placed bytes of a hash-null download to
  R27 and I5 as if a hash had been checked.
- M7 (regressions/sim-a-folder-kept-for-a-listed-item-beside-a-file-at-its-name,
  the model alone): with `deny-end` in the trace (a settle lifted the
  deny) the model takes the listing of the folder kept for a listed item
  as untrue; the only named run whose result `deny-end` changed. Quick
  21900 (the fresh range) is of the same kind: a `denied` listing the
  model holds untrue.
- Off the lists with these heads: M2, M3, M4, M5 (model-fix), E75 (seed
  20619: the engine's guard and the model's MQ12 as narrowed).

## The outside check of the review of the model (2026-12-05; core-fix 4166c7e)

Named scenes `outside-check/*` (areas (a) to (d) of the lead's list),
acts between two looks separated by `run 0`
(.work/logs/y3-outside-check.log):

- E77 (`nb-a-shares-folder-made-again-empty-reads-as-emptied` and its
  60-file twin): on nfs the share's folder made again empty is neither
  read as emptied (limit 1: deleted on Hearth, behind R1's question over
  the line) nor brought back: the files stay on Hearth, missing on the
  device, nothing listed for them (the world's I8, the model's I8 and
  I10). The engine's; with its author.
- M5 (`b-a-share-kept-at-its-old-place-takes-only-what-is-put-into-it`,
  the model alone): the share's folder kept at Team while the person's
  folder holds its new place Crew; the person's new file and moved home
  file in Team go into the share, as the lead asked; the model reports
  them as written into the mount from a folder at its place.
- Every other scene passes every judge: limits 2, 3, 4 and 5 exactly as
  written, the edit and the rename refused twice against rights held,
  and a left share's leftover made again on ext4 going into home.

## The fresh range 21600 to 21999 on fec9055 (core-fix 4166c7e, model-fix b7d62d4)

The final set's dry run (.work/final-set/fec9055/; the shrunk texts in
sim-final-out/fresh-21600/). Eight seeds fail; kept out of the lists
until the final heads (the lead).

- 21655 (the model's I3; the engine's by the lead): a synced file the
  disk then refuses to read, and the database deleted: on the resync the
  engine records the file as synced with Hearth's content, without
  having read it, and lists nothing.
- 21773 (the world's I10 and I8, the model's I10; the engine's): on
  FAT two files whose names are one name once composed (U+212B and
  U+00C5 "Ångström"); one goes up and the web renames it away; the
  other stays listed `name_clash` and never goes up.
- 21746 (the world's edge rule; the simulator's): a file moved across
  the primary store's edge to a name sync ignores is out of sync (R16),
  a delete on Hearth; the rule now leaves out an ignored target.
  Archived fixed: seeds/sim-a-move-to-an-ignored-name-across-the-edge-is-a-delete.txt.
- 21844 (the model's I3; the model's by the lead): a download whose
  read-back the disk refuses is synced with what the engine wrote.
- 21784 (M3 again), 21973 (the model's I2: a file in use whose folder
  is renamed by case), 21813 (the model's I10 on a `mount_place_taken`
  the rulings give), 21612 (the model's I8: a stale row of a file the
  person renamed to a refused name while another device made the name a
  folder): for the model's author to class.

## The reading on core-fix 6947237 and model-fix 0ba826b (sim-final, 2026-12-05)

The quick sets on e063950 (the two merges, the judges unchanged; the
log .work/logs/r1-e063950-quick-named.log of the simulator's worktree):
seeds 0 to 199 none failing, seed 129 (E62) among them; 20400 to 20799
one failing, 20619; seeds 20471 (E62), 20511 (E65) and 20645 (E70) pass
and leave the list. The named set (2,540 scenes): two failing,
`races/local-move-mount-remake[-then-scan]-nfs` by the world's I3 (a
share's folder made again under its number, read by the engine as
emptied: limit 1 of "A folder's identity", which the lead's rule for
the final set accepts; the world's rule follows in 596fb20). Of the
five nfs scenes of the last reading the other three pass, and the
three `rights-edit-*-back` pass too.

- E75 (quick 20619, found by the model's checker alone; the world's
  judge finds nothing): Lap pauses for 62 files of home replaced on the
  web and the person's "go on" answers it; after the answer Phone-1's
  rename of the folder `d11` to `d9/d11` reaches Hearth (Phone-1 had
  paused for its own count first); Lap then carries out the approved
  replaces, now of entries at `d9/d11/...` (on its disk still
  `d11/...`), and 51 of them go with no new pause (3.11). The lead's
  ruling (2026-12-05, under MQ12): an approved item that another person
  moved after the confirmation counts afresh, so a pause was due: the
  engine's fault, the model is right (first sent as M1, the model's, by
  my reading of MR1; that reading was wrong). Being fixed in the engine;
  the seed leaves quick-expected-20400.txt with the fix. Bisected on the
  engine alone: it passes on core-fix d91558d only because there
  Phone-1's move reached Hearth before Lap paused; from 6be663d (the
  birth-time merge, which only moved the timing) it fails
  (.work/logs/r22-seed20619-core-*.log, r25-s20619-full-replay-*.log).
  The world's own count of R1 had the same gap: another device's
  change reached a device's count only as that device's own act
  (81f47a1 made every other device take it at once). The lead's second
  ruling narrows it: an approved item counts afresh only from the
  moment the device has heard of the change (an answer of Hearth's feed
  or listing); what it carries out under the approval before that is
  covered. With the engine's fix (core-fix 57b151c) 48 of the 51
  approved replaces of seed 20619 come before Lap's next read of the
  feed and 3 after: under the line. The world now takes the web's and
  other devices' changes at the device's next `changes`, `tree` or
  `entry` answer (`Witness::unheard`). Failing first, on core-fix
  57b151c in a scratch tree: the world of 81f47a1 reports
  `pause[World]` (.work/logs/r34-20619-core57b151c-oldworld.log), the
  narrowed world does not (r35-20619-core57b151c-newworld.log); on
  6947237 the narrowed world does not either, and the model still
  reports (its author follows the same ruling). Unit test
  another_sides_change_counts_from_the_answer_that_tells_it. The seed
  stays listed (and archived open, the model's outcome) until the
  engine's fix and the model's are both in.
- The simulator's own (classed by the lead's ruling, as for quick
  21253, 2026-12-05; found by the shrink of seed 20619,
  .work/logs/h2-seed20619-shrink.log, h8-replay-shrunk-world.log):
  Phone-1's person edits `d11/m27.txt` while the web's replace of 51
  files of `d11` waits; Phone-1 pauses naming home with 51 of 52; the
  world said at most 50 could be (`pause[World]`). R1's count is made
  from what the device knows when it plans: Phone-1's store counted
  m27 at t1416, its picture showed the edit only at t1453 (a probe of
  the store's `mass_counted_nodes` in a scratch run), and the edit was
  then kept aside as a conflict copy. A count made before the edit was
  seen is right and not taken back; the world's bound now allows such a
  file once (`MassCount::could`, `Witness::edited_over_waiting`). The
  shrunk scene's `pause[World]` is gone (h11-shrunk-could.log; before:
  h9-shrunk-newcount.log).
- M2 (named `races/local-move-mount-remake[-then-scan]-nfs`, the model
  judging nfs since the adapter's f286d2f; model-fix cdbecaf): the
  share's folder made again empty under its number before the engine
  moves it for Hearth's move of the share; the engine reads it as the
  share's folder emptied and deletes Crew/plan.txt and Crew/theirs.txt
  on Hearth (limit 1 of "A folder's identity"). The lead's rule for the
  final set accepts either reading (converged or listed), and the world
  allows it (596fb20); the model reports I3 (written into a mount from a
  folder at its place), I10 (not listed `mount_place_taken`) and I1:
  its readings of the limits (`crate::readings`) do not cover this race.
  The model's, for its author (.work/logs/p6-named-model-nfs-rights.log).
  Every other nfs twin and every `rights-*` scene passes the model.
- M3 (quick seed 50, the model judging nfs since f286d2f; the world
  finds nothing): on Desk (nfs) the web made the synced file `n6` an
  empty folder, and Desk's person moves that folder to
  `n1.md/n4.pdf/n8`; the engine makes `n1.md/n4.pdf/n8` and deletes the
  folder `n6` on Hearth. Without birth times a folder with no known
  child is never a move (docs/core-design.md, "A folder's identity",
  rule 3, E36): the move reads as a delete and a new folder, and an
  empty folder loses nothing. The model reports I1 (a folder deleted
  that its person did not delete): its readings on nfs do not include
  this one. The model's, for its author. Replay: .work/s50-archived.txt
  (.work/logs/q1-681877d-quick.log, q2-s50-replay.log). Quick 20700 is
  the same (shrunk to three ops: the web makes the folder `n2.pdf`,
  Desk on nfs renames it to `N2.PDF`).
- M4 (quick 20711, the model of model-fix cdbecaf alone; on 32a8475,
  model 0ba826b, the seed passes with the same run: 760 steps; shrunk
  to seven ops, .work/s20711-archived.txt, r38-s20711-replay.log): the
  web moves the synced file into a folder `trailing.` that the device
  (ntfs) cannot hold, after the device's root was replaced and the
  person said go on (R5: the new empty root becomes the root and is
  synced as after a lost database). The model expects the item "this
  device synced" to stay at its synced place, listed `other_name`
  (the plan ruling of 2026-12-05); but after the accepted replaced root
  the device holds no history and never had the file on this root. The
  model's rule does not end with the base lost; for its author.
- R18b (named `races/rights-rename-refused-1`,
  `races/rights-move-refused-2`): the lead's ruling of 2026-12-05 on a
  person's move or rename refused 403 `no_permission` against the rights
  the device holds: one read of the mounts per refusal, then planned on
  the answer (rights back: sent again; rights confirmed gone: R18; a
  second 403 against rights just read: R18, no timer). On 6947237 the
  move is undone though the read finds the rights back: Hearth keeps
  `Team/f.txt`, the person's `Team/g.txt` (`Team/d/f.txt`) is gone. The
  engine's change is being built; the scenes leave the list with it.
  Gone on core-fix 4166c7e (both pass every judge; the named set on
  dc6d6a1, .work/logs/t1-dc6d6a1-named.log): off the list.

## The readings on sim-final (2026-12-04; core-fix cfe0c13, model-fix 99026c6 at the last)

Readings, not the final set: the lists of expected failures are not yet
made again on these heads. Every seed that failed in the last reading
(sim-final d6c6115), by what is seen:

- A mount's folder nobody removed is listed both `mount_root_missing`
  and `mount_place_taken`, and the mount stops syncing (the engine's,
  new on core-fix cfe0c13): the named regression
  `regressions/e61-a-trashed-file-on-a-mount-without-versions-goes-to-the-computers-trash`
  (a device on a volume without birth times edits a file in a share,
  the web deletes it), and quick 72, 124, 146, 20418, 20506, 20584,
  20600, 20794, 20998, 20802 (an external mount: the web creates
  "Ext/n1.txt", the device allows the mount, settles, deletes the file),
  20471 and 20645.
- Quick 20837, the whole seed (the engine's, by the lead's answer): a
  share leaves, the person deletes its folder and makes a folder of
  their own with a file at its name, the share arrives again: a plain
  arrival at a taken place, but the device lists `mount_root_missing`
  too. Its shrunk form (the person deletes a present share's folder and
  makes an empty folder at its name: listed `mount_root_missing` and
  `mount_place_taken`) is right by the ruling of 2026-12-02, point 2;
  the world's judge was wrong there and is fixed
  (`regressions/sim-an-empty-folder-made-where-the-person-removed-a-shares-folder-is-theirs`).
- Quick 20556 (the engine's): a file the person's change of a folder
  into a file took away stays listed `stuck`.
- Quick 20925, 21177, 20983 (the engine's, fixed on a branch not yet
  merged): Hearth's file never downloaded and unlisted; a file moved
  into a folder the device cannot hold.
- Quick 21031 and 21045 (the model's checker): a share whose new place
  a folder of the person's holds waits at its old place, listed there,
  and Hearth's item at that old name is listed `name_clash`; the
  world's judge accepts what the engine lists, the model does not know
  the ruling yet.
- Quick 111, 20909, 21193 of the model's seeds were the simulator's own
  (the count a pause is held to was too tight); fixed, they pass.

Fixed by the heads merged since the first reading (they pass every
judge): 43 and 21101 (a conflict copy of a conflict copy), 20461,
20511, 20577, 20801, 20819, 20843, 20869, 20988 (the model's checker),
20823, 20841, 20943, and 129.

The mutation check on d6c6115: the unmutated engine NOT CAUGHT; all 22
mutants CAUGHT AS MEANT, the new `pause-names-every-count` by its
scenario `rulings/r1-a-pause-names-only-what-crossed`. To be run again
on the final commit.

### After the readings: 2026-12-04, night (core-fix 6702f9e, model-fix c38ebc7)

- The races on local operations (`races/local-*`, `races/place-*`).
  Found on core-fix 7ac8e5f and gone on 6702f9e: an edit of a file
  between the planning of a local rename and its step was recorded with
  the old content's hash and never sent; a folder deleted and made
  again in that window was taken for the folder Hearth had moved (a
  share's: its place and files went with the person's new folder).
  Still there on 6702f9e: a file the person puts at the place of a
  share that is arriving is listed `stuck` and the share is not synced
  (`races/place-mount-file`; ruled: `mount_place_taken`).
- The fresh range 21200 to 21599, the engine's: quick 21411 (below a top
  folder refused `e2ee_required`, a file with a name Hearth refuses is
  listed on its own; contract (p): the folder is listed once).
- The model checker's alone: 20471, 20645, 20837, 20983, 21031, 21045
  on d9009f4 (not read again on c38ebc7 yet); 21253, 21285, 21351,
  21407, 21465, 21481, 21581 and 21463 of the fresh range; 21301 after
  the world's rule on an owner's 507; five `races/local-move-mount-*`
  scenes.
- The simulator's, fixed: 21264, 21320, 21375 (the world's listing and
  tree rules), and a share's folder removed at its old place after
  Hearth moved the share.

### The crash scenes: 2026-12-05 (found on core-fix 336da0f, gone on 22971fd)

- A download cut by a crash after Hearth's content was put in place:
  the person changed the file before the restart, and the restart
  recorded Hearth's content as synced. The person's content was never
  sent and nothing was listed (`races/crash-replace-file-*-20` to `-23`,
  `races/crash-new-file-*-20` to `-22`).
- A file's removal to the computer's trash cut by a crash: the person
  made a new file at the name before the restart; it was never sent and
  not listed (`races/crash-to-computer-trash-*-10`, `-11`).

## On sim-fix 7cac721 and after (model-fix 98177ec, core-fix 41f686c)

The lead's rulings of 2026-12-02 on a mount's folder removed or moved on
the device (docs/model-needs.md, `mount_root_missing` and `mount_root`),
in the simulator:

- The adapter gives the engine's `MountRootMissing` as
  `mount_root_missing` on Hearth's side, at the mount root's place on
  Hearth wherever Hearth moved the mount; a listing whose reason begins
  with the word `mount_root` is `mount_root`, and its device end
  `other_name:<Hearth's place>` by the ordinary rule of one item under
  two paths. The engine has no `mount_root` listing yet.
- The world's judge of `MountRootMissing` is by the mount's identity: true
  only of a present mount whose folder (one the device knows as the
  mount's, not a folder of the person's own at its place) the device's
  person deleted or made a file since the device's history began, at
  wherever Hearth has the mount now; what the person puts at the place
  since ends nothing (`judge::tests::mount_root_missing_is_true_only_of_a_folder_the_person_removed`).
- The world's I3: a request Hearth refuses 403 `mount_root` (a delete,
  move or replace of a mount's root) is a finding whatever the answer,
  and so is any removal, by a device's request, of content inside a mount
  whose folder that device's person removed ("a person cannot empty
  someone else's share by deleting its folder").
- `rulings/mount-root-missing-a-deleted-shares-folder-is-never-sent`
  passes every judge (the listing follows an `admin mount-move`).
- R-MOUNT-ROOT (`rulings/mount-root-a-moved-shares-folder-is-never-sent`,
  listed): the person renames a synced share's folder Team to Ours; the
  device moves it back to Team at the next settled point (the world's I8,
  a person's move undone), where the ruling keeps it where the person put
  it, the device's end of a pair, and lists Hearth's root `mount_root`.
  The engine's draft is not merged yet.
- E62's three quick seeds and its archived seed now also fail the
  model's I10 (the mount whose folder the person deleted is not listed
  `mount_root_missing`), and seeds 31 and 159 its I1: the device deletes
  on Hearth, in a share without trash or versions, a file of the mount
  whose folder its person deleted, then uploads the person's new folder
  into the mount. One cause, E62's: the folder the person made at the
  mount's place is taken for the mount's. E62's description corrected:
  Lap synced Team first, then went offline, and its person deleted Team
  and made a new folder there.
- `seeds/m-a-retype-through-another-spelling-is-settled-at-the-old-one`
  (the model's, found while hunting a catcher for
  `transfer-ignores-places`, quick 138 shrunk): on NTFS the person turns
  the synced folder n1 into a file through the spelling N1; the disk,
  every device and Hearth hold the file N1, and the model settles it at
  n1.
- The mutation check's two thin catchers (review 2026-12-01 P6):
  `no-root-guard` asked the volume outside the durability boundary, so
  the core's witness stopped the root scenarios first; asked through it,
  `world/root-replaced-found-at-a-reboot` catches it by the world's I6
  besides `nextcloud/guards/root-replaced`. `transfer-ignores-places`
  gains `world/a-file-replaced-on-the-web-while-edited-under-another-case`
  (quick 111 shrunk on the mutant; the core's witness, I11[Engine])
  besides the power cut at request 22. Single-device power cuts at an
  upload's chunks and finish, and a folder retyped through its own
  spelling, do not reach it.
- Fixed on core-fix and off the lists: E10 (baa8ec9), E54 and E55
  (b144a68), their seeds marked fixed; MR1 on model-fix b8296ea.

## Fresh seeds 20400 to 20799 on sim-fix c176228 (review 2026-12-01 P1)

Quick 20400 to 20799 on c176228 (core-fix b0e8897, model-fix 7c9d85e):
26 of 400 failed, every one classed by three helpers and sent to the
lead as found; their seeds are archived in crates/sim/seeds/ and listed
for the range in crates/sim/quick-expected-20400.txt.

Engine:

- E63 (quick 20467): an NTFS device edits a file and moves it; the web
  edits it and renames it to `CON`, which NTFS cannot hold; the folder is
  then renamed and deleted on Hearth. The device keeps its own edit,
  which is nowhere else, listed `name_not_holdable`, and never uploads it.
- E64 (quick 20483): on FAT a `name_clash` listing stays on the web's
  file after the web moves it to a place where nothing shares its name.
- E65 (quick 20511): a download whose read-back returns other bytes once,
  then the device's clock set back three years: the device goes quiet
  with the old content, unlisted.
- E66 (quick 20539): after a restore brings back a read-only share whose
  file the person edited while it was gone, Hearth's file is never
  downloaded and is not listed.
- E67 (quick 20475): a file edited and renamed on a device while the web
  renames it goes up as a new file at the device's name and Hearth's
  entry at the web's name is deleted, where the plan puts the edit at
  Hearth's place.
- E68 (quick 20445): a folder made on Hearth and taken in while the root
  was replaced unnoticed is deleted on Hearth when the real root returns.
- E69 (quick 20634): a remote mount's file renamed on the far side is
  taken off the device without the computer's trash when the web had
  copied it to an ignored name.
- E70 (quick 20645, 20633): the device synced a share's folder; its person
  deletes it and makes a new folder there with a file; the file goes up
  into the share (or, read-only, is listed `read_only_create`), and the
  folder is never listed `mount_place_taken`. The same shape as E62's
  archived seed (whose description is corrected above); one cause is
  likely.
- E71 (quick 20575): a folder moved into another and deleted, then Hearth
  restored before anything was sent: the device makes the folder on
  Hearth at its new place, which it never holds.
- E72 (quick 20530): a folder kept on a device for a denied item
  (`holds_listed`) is never joined with the folder another device makes
  at its name on Hearth, which is listed `name_clash`.
- E73 (quick 20701): a file deleted and made again at a name a swap of
  names had filled, after the change cursor expired, is listed
  `name_clash` and never sent.
- E74 (quick 20671): an upload whose finish answered 202 is aborted when
  the person edits again; Hearth makes the file visible meanwhile; the
  device takes its own upload for someone else's change and keeps the
  new edit only as a conflict copy.
- E62: quick 20471. E54: quick 20576 (fixed on core-fix since).

Model: `seeds/m-a-file-replaced-twice-is-counted-twice-for-the-mass-pause`
(quick 20619): MR1's kind, a file replaced twice counted twice; the
hand-written scenario passes since model-fix b8296ea (marked fixed).

- MR2 (quick 20619, listed in quick-expected-20400.txt): on f15af99
  (model-fix 308eabe, R1 counted by item) the model finds 51 of Desk's
  and of Lap's 65 files deleted or overwritten "since the last
  confirmation" with no pause. The device did pause for a mass change and
  was confirmed three times (home, device side: 51, 62, 62 files
  approved); the world restarts the count at those answers only (never at
  a `confirm` with no pause standing, as the lead ruled), and its highest
  counts are Desk 10, Lap 2, Phone-1 49. The trace does not carry the
  pause's crossings (docs/model-needs.md, "(wanted) the pause's
  crossings"), so the model infers them from its own count and keeps
  counting where its count had not crossed. Open until the model's trace
  type has the field; the simulator then fills it from the engine's
  `PauseReason::MassChange` items, which the world already uses.

The simulator's own, fixed (each with its regression scenario or unit
test):

- quick 20437: the judge of a folder's delete (plan 3.5 F) looked only at
  the listings of the settled point; the second of a name clash, listed
  when the person deleted the folder, stays on Hearth by R21 part 3 even
  once the clash has passed (`Witness::unsynced_below_taken`,
  `regressions/sim-a-folder-delete-keeps-what-the-device-did-not-sync`).
- quick 20530: R44's `holds_listed` was called untrue wherever Hearth had
  anything at the folder's name; only a folder there makes it untrue
  (`regressions/sim-a-folder-kept-for-a-listed-item-beside-a-file-at-its-name`).
- quick 20668: the R52 judge of outside storage took a home file the
  person moved into an external mount for the storage's item before the
  move was carried across (9.5)
  (`regressions/sim-a-file-moved-into-an-outside-mount-is-homes-until-sent`).
- quick 20691: a web retype was a delete and a make; under the encryption
  policy the make was refused after the delete, and the act counted as
  not carried out (`Hearth::web_retype`, all or nothing;
  `hearth::tests::a_web_retype_refused_halfway_changes_nothing`).
- quick 20698 (an I7 hang): a power cut while the root was replaced
  counted every number of the put-aside real volume free; back in place,
  a new file took the number of `.hearthsync` itself and the marker was
  gone. A volume that is away keeps its numbers
  (`regressions/sim-a-power-cut-while-the-root-is-away-keeps-its-numbers`).
- quick 20747: a child deleted and then its folder renamed; the engine
  moves the folder on Hearth and deletes the child at the new place,
  which the world's rule after E33 knew only at the old place
  (`Witness::person_moved`,
  `regressions/sim-a-delete-follows-the-folder-moved-after-it`).
- quick 20720: a folder holding only the person's own file at an engine
  name is rightly `kept_for_ignored` (R21 part 1, MQ5); the judge looked
  only at the person's view, which leaves engine names out
  (`regressions/sim-a-persons-engine-name-keeps-its-folder`).
- quick 20755: after a lost database, a delete before the new engine has
  paired the item is no delete (I12, R22); the judge kept the old settled
  entries as the base (`base_lost` clears them;
  `regressions/sim-a-delete-before-the-new-base-is-no-delete`).
- quick 20750: entries inside an outside mount the device had not allowed
  at the settled point are not its base
  (`regressions/sim-a-mount-allowed-since-the-settled-point-is-no-base`).
- E10 also quick 20730; E54 also quick 20776.

## Fresh seeds on sim-fix 2f0eff8 (review 2026-12-01 P1)

Seeds the branch was never run on: quick 20000 to 20399 (31 of 400
failed) and generated 7000 to 7199 (9 of 200), on 2f0eff8 (sim-fix with
core-fix 8ba5f29 and model-fix feaf097). Every failure classed by its
root cause; the engine's and the model's archived in crates/sim/seeds/
and sent to the lead as found. The simulator's own are in the last
section, fixed.

Engine:

- E10 (again, a folder): the web renames a synced folder into a name the
  device ignores (`.~lock.report.odt#`, `cache.tmp`); the device keeps the
  folder and lists it `stuck` for good, where R21 asks that it leave.
  Quick 20195, 20305; `seeds/e10-a-folder-the-web-renamed-into-an-ignored-name-is-stuck`.
- E54: a person allowed the outside mount Ext, the device made its
  folder, then the device's database was lost and the yes with it; the
  device lists its folder Ext (and all in it) `stuck`, where plan 3.13
  lists a folder at a place not synced as not selected. Also for a folder
  Ext the person makes on a device that never allowed the mount. Quick
  20040, 20184, 20282, 20336, 20348, generated 7028, 7114;
  `seeds/e54-a-folder-at-an-outside-mount-no-longer-allowed-is-listed-stuck`.
  The simulator's half (the world called `not_selected` untrue
  everywhere) is fixed here.
- E55: the person deletes a read-only share's folder, listed
  `mount_root_missing`; the share then leaves and the device keeps the
  listing for the gone mount (both judges). Quick 20007;
  `seeds/e55-a-share-whose-folder-the-person-deleted-stays-listed-missing-after-it-leaves`.
- E56: after a confirmed replaced root (R5) the device makes home's
  folders again but never a share's, and lists it
  `mount_root_missing` for good. Quick 20069;
  `seeds/e56-a-shares-folder-not-made-after-a-replaced-root-is-confirmed`,
  `regressions/e56-a-shares-folder-made-again-after-a-replaced-root`
  (listed). The world passed it at first: its judge took the listing as
  true wherever the folder was missing; now true only where the device's
  person removed the folder within the device's history (the lead's
  ruling after E56; `judge::tests::mount_root_missing_is_true_only_of_a_folder_the_person_removed`).
  The scenario's expect lines were changed once after the engine's fix
  (b0e8897), and on these grounds only: Team's `perms=1` is read alone
  (contract 4, the mounts answer: "1 read, 2 update, 4 create, 8 delete";
  5.2), so Desk's `create "Team/f7.txt"` is refused 403 `no_permission`
  (14.2) and never reaches Hearth; the plan's permission rows (3.5) keep
  the file on Desk, listed `read_only`. A file Hearth never held cannot be
  on Lap. The scenario says so itself now (`expect hearth "Team/f7.txt"
  absent`, `expect listed "Desk" "Team/f7.txt" ReadOnly`) and asks of Lap
  what R5 asks: Team made again, home's folders made again, nothing
  listed.
  The other listings of a missing item were checked for the same
  looseness: `mount_gone` asks for a mount that left at that path,
  `name_not_holdable` and the rest ask their own cause; none else is
  true merely of a missing folder.
- E57: on an NFS volume the person makes a file and it is moved into a
  folder before the engine's next step, the watcher missing the move;
  the device never goes idle: it plans the file's upload, drops it and
  plans it again, about 10,000 times in 20,000 steps, with no request
  and no change of the disk (the world's I7 hang). Generated 7140;
  `seeds/e57-an-upload-of-a-file-moved-unseen-is-planned-again-for-ever`.
- E58: a synced file the person moves out of a `remote` mount without a
  trash into home is deleted there by `delete-file` before any upload at
  its new place (9.5: "an upload or a copy there and a delete here"; the
  world's edge judge). Generated 7007;
  `seeds/e58-a-file-moved-out-of-a-remote-mount-is-deleted-there-before-it-is-uploaded`.
- E59: a device paused for a mass change (60 files edited on the web)
  and was confirmed; later the web renamed their folder and another
  device deleted it, and the device removed 51 of those files with no
  new pause (more than 50 and more than a quarter of the 67 synced). The
  ruling MQ12: items whose place a person changed after the confirmation
  count afresh (both judges). Quick 20119;
  `seeds/e59-removals-after-a-confirmed-mass-replace-are-not-counted-afresh`
  (not shrunk: the shrinker's candidate changed the cause). Rechecked
  with R1 counting each file once (the lead's ruling, 2026-12-02): 51
  distinct files of 65 still go with no pause; the engine's.
- E60: the disk denies a folder, the person saves a file in it, and the
  web adds a file elsewhere; once the permission is back the device never
  reads the folder again, and the file is neither on Hearth nor listed.
  Generated 7097 (7092 and quick 20358 shrink to the same shape, classed
  by it, not proven the same cause);
  `seeds/e60-a-file-made-in-a-denied-folder-is-never-sent-after-a-web-change`.
- E61 (the lead's ruling on 7122): on a share with a trash and no
  versions, a device edits a file and replaces it on Hearth, the web then
  deletes it; the other device removes its older copy, the last anywhere,
  on the `trashed` marker without the computer's trash. A `trashed`
  removal on a mount without versions goes to the computer's trash unless
  the device can show Hearth's trash holds that very content. Generated
  7122; `regressions/e61-a-trashed-file-on-a-mount-without-versions-goes-to-the-computers-trash`
  (listed).

- E62 (found on c176228 by the quick set 0 to 199, whose seeds the
  generator's changes of this sitting moved): a device that synced a
  team folder goes offline; its person deletes the folder and makes a
  folder of their own at the mount's place, with a file in it; once online it uploads
  the file into the mount, where the lead's ruling on E49 leaves such a
  folder untouched and lists it `mount_place_taken`. The model's I3, and
  the world's I10 since its own rule on a mount's place
  (`judge::mount_places_kept`, from the simulator's record of the
  folders the person made, the lead's ruling after E62). Quick 31, 129,
  159 (listed in quick-expected.txt);
  `seeds/e62-a-folder-of-the-persons-own-at-a-mounts-place-goes-up-into-the-mount`.

Model (sent to the lead for the model's author):

- MR1 (`rulings/r1-a-file-replaced-then-removed-counts-once`; fixed on
  model-fix b8296ea, passes on sim-fix 7cac721 and off the list):
  the lead's ruling of 2026-12-02 on R1's count: a file the device
  replaced and later removed is one file of the count, not two. Lap holds
  60 files; the web edits 30, then deletes the same 30: thirty files
  changed, no pause due. The model counts 51 and asks for one. The
  world's judge counted the same way (by file id, which a replace
  changes) and now counts by the item (seen first in quick 20119's
  shrunk form).

- `seeds/m-a-folder-move-refused-for-a-lock-below-listed-locked-called-untrue`
  (quick 20055): Hearth refuses a folder's move 423 for a locked file
  below it (9.5 allows that); the device's `refused:locked` listing of
  the folder is true, the model counts a lock at or above the path only.
- `seeds/m-a-folder-moved-into-a-refused-top-folder-and-deleted-on-the-web`
  (quick 20137): a synced folder moved into a refused top folder and then
  deleted on the web is removed by the device at its new place (plan 3.5
  G); the model holds everything under the e2ee_required listing
  untouchable. For the lead to confirm: R-E2EE-MOVE says nothing of a
  delete from Hearth.
- `seeds/m-a-shares-folder-with-an-extra-empty-folder-after-a-lost-database`
  (quick 20377): after a lost database a share's folder holding an empty
  folder the web deleted is listed `mount_place_taken`, as Q1 writes it
  ("each folder a folder there"); the model's rule counts files only.

## The final set on sim-fix c1d5d2d (core-fix b520032, model-fix feaf097)

Named 0 of 487, quick 0 of 200, both lists empty. Determinism 30 seeds,
none differed. Database cuts that took batches: named 31 in 31 runs,
quick 7 in 7. The mutation check on c1d5d2d: the unmutated engine NOT
CAUGHT, 18 of 18 mutants CAUGHT AS MEANT. No finding is open.

## On sim-fix after cb91cee (model-fix 26f1ec1)

- R21 (`rulings/r21c-web-renames-into-an-ignored-name-edit-not-sent`):
  the model's (it judged requests that never took effect), fixed on
  model-fix 26f1ec1; passes, off the list.
- MQ3 (`rulings/r30-owner-renames-a-shared-top`): a gap in the trace,
  the simulator's own, closed. The owner's rename of a shared top is now
  the model's `Event::Admin(ShareTopRename)` (its word since 26f1ec1),
  no longer left out. Passes, off the list.
- MR16 (`names/from-hfsplus-to-hearth`): the simulator's own, in its
  model adapter, fixed (engine author 20 replayed it and found the cause
  here). The engine lists name_refused (too_long), judging names in NFC
  as Hearth does. The adapter recomputed the reason by applying Hearth's
  `name_refusal` to the device's own NFD name, which gave not_nfc. It now
  judges the NFC name (`model::tests::a_refused_names_reason_is_its_nfc_names`).
  Passes, off the list. The named corpus lists nothing now.

## On sim-fix 5586d33 (core-fix 29b7d20, model-fix 5cfde52: the model's third review, contracts (o) to (q))

The model's fifth stream (a third mount, the mount cases, the policy)
reaches the quick set: 3 of 200 failing, all classed and listed; the
named corpus 3 of 484, as before.

- E52 (engine; fixed on core-fix 32cc9dc, off the list, the seed marked
  fixed): Lap's root vanishes at its first disk call while
  the web edits a file twice and then deletes it. Once the root is back
  and the pause answered, Lap asks Hearth for an entry (GET entry) that
  is gone, answered 404, a thousand times in a row (the world's I7 and
  the model's). Quick 23, `seeds/e52-a-root-back-asks-a-deleted-entry-for-ever`.
- E53 (engine; fixed on core-fix 32cc9dc, off the list, the seed marked
  fixed): on a read-only share Lap makes a file, listed
  read_only_create, and the web makes another spelling of its name. The
  person then moves the mount (`admin mount-move "Club" "Club d8"`). Lap
  moves its folder with the mount, but the listing stays at the old path,
  where nothing is: untrue (the world's I10), and the item no longer
  explained (I8). The model finds I1, I8 and I10. Quick 61,
  `seeds/e53-a-moved-mounts-listing-stays-at-its-old-place`.
- R-E2EE-MOVE, ruled by the lead: the move waits with the folder. The
  folder's one e2ee_required listing covers what was moved into it.
  Hearth's item stays exactly as it is, and the world's I8 leaves its
  old place out for exactly as long as the listing is true (judge.rs,
  `listings`). Once the folder is made the move is an ordinary move
  that keeps the entry; a move back out sends nothing; deleting the
  folder is the person's delete. Scenarios `rulings/e2ee-move-*` (three)
  pass the world and their `expect` lines.
  MR-E2EE-MOVE (the model): its I8 found the old place, in those three
  and in quick 173. Fixed on model-fix 8a37b8e; off the lists, the seed
  marked fixed. As first found: under the end-to-end policy
  Lap makes a top folder (refused, listed once, as the folder) and moves
  a synced file into it. Hearth keeps the file at its old place; the
  device has it only in the refused folder; nothing lists or excuses the
  old place, and both judges find I8. The move waits with the folder
  (the old place excused), or the file does not go into it. Quick 173,
  `seeds/re2ee-a-synced-file-moved-into-a-refused-top-folder`.
- The simulator's own, fixed: the model's listing word for
  `e2ee_required` (it was `refused:e2ee_required`; the model's reason is
  its own word).

## On sim-fix after 2a223aa (core-fix 8b843f3, model-fix 44043fa; contract (p) in the simulated Hearth)

- E51 (engine; fixed on core-fix f293863, merged after 85a3a75, the
  scenario passes and is off the list): the lead's ruling Q3. A share "Team" leaves Lap,
  whose folder stays and is listed no_longer_shared. The person adds a
  file to it. Home gets a "Team" of its own on the web, and the share
  comes back at "Team (2)". Lap syncs the share at "Team (2)", lists
  "Team" no_longer_shared and name_clash, and sends nothing of the old
  folder: all as ruled. But it also lists each file below the old folder
  as not_selected ("a local item where syncing is switched off"). Nobody
  switched syncing off, and R6 (review N3) lists a departed mount's
  folder once, as the folder. Both judges find it (the world's I10, the
  model's I10 at step 60).
  `rulings/q3-a-departed-share-back-at-another-place-syncs-there`, listed.
- The simulator's own, fixed: the listing judge took no_longer_shared as
  true only where a departed mount still sits. Under Q3 the mount is back
  elsewhere and its old place stays a departed one
  (`Hearth::is_departed_mount_path` remembers where mounts left from;
  `hearth::tests::a_departed_place_stays_one_when_the_share_returns_elsewhere`).
- Q1 and Q2 pass as ruled: `rulings/q1-*` (a share's folder equal to the
  share is adopted after a lost database; edited or added to, it is
  listed mount_place_taken and nothing is sent), and `rulings/q2-*` on
  apfs and ntfs (an unsynced "team" goes up into home, nothing into the
  share "Team").
- Contract (p): `world/e2ee-required/` passes (the folder is kept and
  listed Refused, no mkdir is sent again, nothing else is blocked).
- The grouped flush's place check, end to end: `world/place-taken/`
  passes, with the download cut at each of its first six unsynced
  commits.

## On sim-fix 6f4a063 (model-fix 735ee60, core-fix c95ad0a, contract (o) in the simulated Hearth)

The three sets on 6f4a063 (the generator makes outside mounts and
read-only places): named 4 of 443 failing, all listed (MR16 1, R21,
MQ3, E50); quick 0 of 200; determinism 30 seeds, none differed. The
model judged 406 of the named and 118 of the quick set's runs. On the
way (c2c3da5): quick 2 of 200 with 9 listed and 5 new, all classed
below.

- Fixed on core-fix 91a7aaf and b8e0308 (merged with c95ad0a) and off
  the lists: E48 (quick 185) and E49 (quick 62), their seeds marked so.
- C2 (the contract; answered by changelog (o) at Hearth f6fb4f35): a
  share arrived at `Team` while Lap's person made a private folder
  `Team` with a file; the engine sent both to home, the simulated Hearth
  took them, and the person's tree held two `Team`s. (o): a mount's path
  is a name in the folder that holds it; a create, folder, move, copy or
  upload finish onto it is 409 `exists` with the mount's root; an
  arriving mount takes the first free numbered name; a mount found on a
  home name is moved off it at Hearth's start. Built into the simulated
  Hearth (`Hearth::name_holder`, `set_share_present`,
  `move_mounts_off_taken_names`, the operator's `admin legacy-name` for
  data from before (o); server tests `hearth::tests::c2_*`). The web's
  restore onto a mount's name is refused here, not given its "restored"
  name. With it the engine meets the share and lists the folder
  `mount_place_taken`, sending nothing; the world passes.
- MR-MPT (new, the model): in that scenario the model, which had no rule
  for `mount_place_taken`, found I8, I10 and I1 at the folder. On
  model-fix f16485a it takes the device folder's listing; the engine's
  second listing, on Hearth's side at the mount's root (core-fix
  81d155f: "both are listed"), was still its I10 (also quick 73).
  Fixed on model-fix 735ee60 (both ends); the scenario and quick 73
  pass and are off the lists.
  `rulings/e49-a-private-folder-at-a-shares-place-is-listed-and-sends-nothing`.
- E50 (engine; fixed on core-fix 0a9dc8f, merged at sim-fix 802008a,
  off the list): a mount moved off a home name at Hearth's start
  (`Team` to `Team (2)`, home's own `Team` now beside it): Lap lists
  `Team` `Stuck` for good, and home's folder never comes down (the
  world's I10 and I8). (o) says a client sees it as any change of a
  mount's path. `world/c2-a-mount-on-a-home-name-is-moved-off-it`.
- An arriving share where home holds its name: placed at `Team (2)` and
  synced there; passes (`world/c2-an-arriving-share-takes-a-numbered-name`).
- The world's listing judge knows `MountPlaceTaken` (core-fix 81d155f):
  true where Hearth has a mount at the path and the device a folder there
  holding something; nothing below it is compared.
- Fixed and off the lists: E47 (quick 111 and its seed, core-fix
  32ebcf1), MR-E41 (quick 43 and `seeds/e41-*`, model-fix 2bbce53), MQ12
  (quick 23, 61, 85, 99, 119, 163, 165: the lead's ruling built on
  model-fix 2bbce53).
- The model's words `root-vanish-at` and `edit-after-rename` (model-fix
  396aae3) reach its trace: the engine's local picture
  (`DeviceView::local_view`), a root that goes inside a step recorded as
  an engine step of its own that sends no request (each request's
  record says whether the root was there when it was sent), and a
  program's write under the temporary name in the device's temporary
  places at its step.
- The simulator's own, fixed, found once the model's generator drew
  `root-vanish-at` (quick 23, 67, 113): the world's I1 and I2 read the
  empty folder left in the root's place as the person's unsynced edit
  lost, and an armed `root-vanish-at` outlived its `root-back` and fired
  rounds later. The step in which the root goes is now judged against
  the unplugged volume as its going left it, and both words end unused
  at a settle (`root-vanish-at` at a `root-back` too), as the model's
  docs say. `regressions/sim-a-root-that-goes-in-a-step-keeps-what-the-person-saved`.
  `edit-after-rename` writes only after a move from a real name to one
  of the engine's places, by rename or exchange, as both words say.
- The generator makes outside mounts (15 runs in 100, `external` or
  `remote`, allowed by most devices' people, their far side renamed and
  scanned) and read-only places (10 rounds in 100), from a stream of its
  own, so a seed that draws neither is the scenario it was. The judge
  `edge` reads Hearth as each delete found it (a step that sent the
  delete before the copy passed it before) and has its sabotage test
  (`a_delete_across_the_edge_before_the_copy_is_found`).
- The simulated disk keeps a rename or an exchange undoable by a power
  cut until both its folders are flushed (core-fix df554ef asked it, the
  strictest reading, as the core's test disk); the named corpus and the
  quick set pass under it.
- E48 (new, engine; quick 185): Desk renames folder `d1` to `f10.txt`
  and the web then makes `f10.txt` a file. Desk takes `f10.txt/f7.txt`
  away; a program writes new bytes into it under the temporary name, and
  the compare rightly puts it back. From then Desk lists `f10.txt` and
  `f10.txt/f7.txt` `Stuck` for good, and the new bytes never reach Hearth
  (the world's I10; the model's I8, I10, I1). E38's family: by that
  ruling the folder and what it holds stay a folder, Hearth's file
  becomes an ordinary conflict copy, nothing ends `Stuck`.
  `seeds/e48-a-folder-the-web-retyped-holding-a-kept-edit-is-stuck`.
- MR-EAR (new, the model; quick 45): a synced file whose content Hearth
  lost behind its back (`admin backend-retype`, R37) is taken away by
  Lap, and right after the move to the temporary name a program writes
  over it. The model's I1 finds the old content lost at the engine's
  step; the program's write replaced it (the world and the engine find
  nothing). docs/model.md names the gap: the trace has no step of the
  program's own. Fixed on model-fix a13afc2 (I1 reads the step where
  the program's write fires as that write) and marked so.
  `seeds/mr-ear-a-programs-write-over-a-content-hearth-lost`.
- E49 (new, engine, ruled by the lead; quick 62, from the generator's
  outside mounts): Lap's person allows the remote mount `Ext` (`prompt:
  ask`); Hearth is rebuilt (an empty new instance, the same mounts and
  mount ids) and the person confirms the instance pause. From then Lap
  never syncs `Ext`: no folder, no listing, no question (the world's
  I8). The lead: the yes stands across a confirmed new instance; every
  selected mount, and an ask mount the person allowed, resyncs without
  base and ids (R22), with no new question.
  `seeds/e49-an-allowed-outside-mount-is-not-synced-after-a-rebuilt-instance`.
- The simulator's own, fixed (quick 30): the shrinker dropped a device
  that only its person's `allow-mount` named, and the candidate panicked
  the run (`shrink::tests::a_device_named_by_allow_mount_alone_stays`);
  and the judge `edge` took a delete in an outside mount for the half a
  person's move leaves behind when NFS gave the deleted folder's number
  to a file downloaded meanwhile. It now names only moves the person
  made. `regressions/sim-a-reused-number-is-not-a-move-across-the-edge`.

## On sim-fix with model-fix 0211a43 merged

The three sets: named 3 of 438 failing, all listed; quick 9 of 200 (E47,
MR-E41 and MQ12's seven); determinism 30 seeds, none differed. The model
judged 120 of the quick set's 200 runs; the judges disagreed 8 times
(MQ12's seven and MR-E41), the pins CI holds the quick set to (N12).

The adapter follows the model's changes: each mount's kind in the trace
(`MountView::kind`), the file in use as the model's own fault (`fault <d>
in-use`, `in-use-end`, which a settle records for every file it closes,
and the disk's refusal of an engine's call as `DiskRefused`), and its
scenario format 2 (`kind=` on every mount; the simulator reads 1 and 2
and writes 2; kinds `team` and `library` are the primary store, as
`share`). A settle that closes a file in use lets time pass to the
engine's slow retry, as after a missed change, so a settled device lists
`in_use` only while the file is in use (`nextcloud/discovery/file-in-use`).

- MQ12 (the model, ruled by the lead; quick 23, 61, 85, 99, 119, 163,
  165): the model ended a confirmed mass change's approval at another
  device's unrelated write and counted the approved plan's removals as
  unconfirmed. The lead: the approved plan's own removals stay confirmed
  whatever unrelated writes happen meanwhile; an approved item whose
  content or place changed since the confirmation counts afresh, as does
  anything outside the plan. With the model's author; the world's R1
  count now counts a changed item afresh. `target/arch-mc/3.11-seed61.txt`
  on the worktree (shrunk).
- MR-E46 is fixed on model-fix and passes here. MR-E41 (seed 43, `seeds/e41-*`) still fails here by the same finding although c10c4c6 is merged: sent back to the lead.

## On sim-fix with core-fix 95c2e73 merged

The three sets: named 3 of 438 failing, all listed (MR16 1, R21, MQ3);
quick 2 of 200 (was 12); determinism 30 seeds, none differed.

- Fixed by the engine and marked so: E38 when the device retypes (its
  seed), E40, E43 (and `nextcloud/conflicts/same-content-both-sides` off
  the list), E44, E45 (both seeds; quick 15, 103), E46 for the engine's
  part.
- MR-E46 (the model): the same seed now fails by the model alone, which
  expects nothing at a folder Hearth renamed out of an ignored name
  (R21 makes it an ordinary item); queued on model-fix.
- E47 (new, engine; quick 111): a removal of a file the disk denied (the
  web deleted it) is never tried again once the permission is back and
  the watcher reported the folder: listed `Denied` for good, the file on
  the device and not on Hearth (E39's kind, for a removal).
  `seeds/e47-a-removal-the-disk-denied-is-not-tried-again-when-allowed`.
- Quick 43 is MR-E41 (fixed on model-fix c10c4c6, not merged here yet).
- The simulated disk answers `Fs::may_write_in` from its denials and
  from a new standing fault, `fault <d> read-only <path>` (the core's
  `FakeFs::read_only`).

## On sim-fix after bcdeee8 (core-fix 9bb3836): the U- seeds classed, outside storage

Every `U-` seed of the quick set replayed and shrunk again on bcdeee8
(target/arch-u2 on the worktree), and classed:

- E43 (new, engine; quick 131, `nextcloud/conflicts/same-content-both-sides`):
  a new file whose content Hearth holds elsewhere is sent as a server copy;
  refused 409 `exists`, it is sent at once as a create with its bytes to
  the same name, refused the same way. The contract's 14: 409 `exists` is
  "8.5, else plan". The world's new judge `exists` sees it.
  `seeds/e43-a-copy-refused-exists-is-sent-again-as-a-create`.
- E44 (new, engine; quick 73, 85): after a lost database, a share that
  leaves before its folder is read again is listed `no_longer_shared` at
  the path "" (the sync root) for a step. `seeds/e44-a-share-that-leaves-before-its-folder-is-read-is-listed-at-the-root`.
- E45 (new, engine; quick 15, 103; ruled by the lead): a folder the
  person deleted (also by a rename into an ignored name, R21) while
  another side renamed an unchanged file inside it comes back on the
  device, the file downloaded again. Plan 3.5 F keeps only children
  edited or created elsewhere; a rename inside is row D's mirror (the
  delete applies). The world's new rule F sees it.
  `seeds/e45-a-folder-deleted-while-another-device-renames-a-file-in-it-comes-back`,
  `seeds/e45-a-folder-renamed-into-an-ignored-name-while-the-web-renames-in-it`.
- E46 (new, engine; quick 172): a folder Hearth renames from an ignored
  name to an ordinary one never brings down what it holds, and nothing is
  listed. `seeds/e46-a-folder-renamed-out-of-an-ignored-name-is-never-brought-down`.
- MR-E41 (the model, by the lead's ruling on seed 43): the model holds a
  `name_clash` listing past its reason; the engine is right.
- MR-I11 (the model; quick 131): I11's record of answered uploads outlived
  a restore. Fixed on model-fix.
- The simulator's own, fixed: a `deny` was compared by text, not by the
  volume's keys (quick 111,
  `regressions/sim-a-deny-covers-names-as-the-volume-does`); a listing of
  a path with no node was read by the adapter as Hearth's item (quick
  113, `regressions/sim-a-listing-by-path-is-the-devices`; three of the
  four MR16 names scenarios were this, and pass now); the quiet steps
  did not allow R25's ack per mount (quick 23; `judge::tests::a_settled_engine_may_ack_once_per_mount`);
  a settle brought a missing or replaced root back without recording it,
  so the model never saw the root return (quick 165; MQ7).

Storage outside the primary store is built (docs/sim.md): mounts of kind
`external` and `remote`, `prompt: ask` and the person's `allow-mount`,
409 `cross_storage` for moves and copies across the edge, the web's move
across it as a copy and a removal, far-side changes seen only at Hearth's
scan, no hashing there. New judges: `edge` (the delete of a move across
the edge only after Hearth holds every content at the new place) and
R52 outside (an item of an outside mount taken off the disk is in the
computer's trash, by its own content). Scenarios `world/outside-*`:
a folder moved into and out of it, a delete, a replace and a far-side
removal going to the computer's trash, a rename on the far side.

## On sim-fix 3bf969e (core-fix 9bb3836, model-fix 0322205)

The three sets: named 6 of 432 failing, all listed (MR16 4, R21, MQ3);
quick 12 of 200 (was 18); determinism 30 seeds, none differed.

- Fixed by the engine and off the lists: E36 across mounts (quick 71, 121,
  195 and the three seeds), E38 when the web retypes (67), E39 (137), E41
  in quick 1. Still open: E40 (61), E41 (43, the model's I10: by the
  lead, in a clash under the volume's rules alone the device's item and
  Hearth's are two items, and no content goes into Hearth's), E38 when the
  device retypes (its seed; quick 120 no longer fails).
- New and not yet classed: quick 23 (`U-not-quiet`, the world's I7) and
  103 (`U-move-across-mounts`: after E36's fix, the model's I7 at `d1`).
  The other `U-` lines are as below.

## On sim-fix 7b2a348 and after (core-fix f7e8e99, model-fix ca3f9b8): the quick set classed

What ran: the three sets on 7b2a348 (named 6 of 430 failing, all
listed; quick 18 of 200, was 32; determinism 30 seeds, none differed),
then each unclassed quick seed shrunk and replayed.

- E36 across mounts (the lead's ruling: inside the primary store a
  person's move between home and a share is one move by id with both
  epochs; copy and delete only for a mount of kind `external` or
  `remote`, never read from trash or versions being off): quick 71, 103,
  121 (folders) and 195 (a file moved into the share Club while the web
  edits it: the old content is put in Club as a new file, the edit stays
  behind). `seeds/e36-a-file-moved-into-a-share-while-the-web-edits-it-goes-up-old`.
- E38 (new, engine): a file and a folder at one name after a retype (a
  folder retyped on the device while another device edited a file in it;
  a folder the web retyped holding a file the device made) are listed
  `Stuck` for good and never converge. Quick 120, 67.
  `seeds/e38-a-folder-retyped-on-the-device-whose-child-hearth-kept-is-stuck`,
  `seeds/e38-a-folder-retyped-on-the-web-with-a-new-child-on-the-device-is-stuck`.
- E39 (new, engine): a download the disk denied is listed `denied`, and
  after the permission is given back and the watcher reports its folder,
  it is never tried again; the file never arrives. Quick 137 (111 shows
  the same listing, not yet replayed).
  `seeds/e39-a-download-the-disk-denied-is-not-tried-again-when-allowed`.
- E40 (new, engine): in a read-only share, two spellings of one name in
  NFC, one from the device and one from the web, never converge by the
  engine's own check. Quick 61 (172 fails the same check of the engine,
  not yet replayed).
  `seeds/e40-two-spellings-of-one-name-in-a-read-only-share-never-converge`.
- E41 (new, engine, ruled by the lead: R42 and I10 win): a name clash
  that exists only under the device's volume rules (APFS: the Kelvin sign
  against `kk`) makes the engine rename Hearth's item to a conflict-copy
  name; it must stay listed `name_clash` and untouched. Quick 43, 1.
  `seeds/e41-a-name-clash-of-the-device-renames-hearths-item`.
- Still `U-`, shrunk and kept for the next sitting (target/arch-u on the
  worktree, not committed): content back on Hearth after a person
  deleted its folder (15, 5 ops: a rename to `swap-c6`, one of the
  engine's name shapes, then the other device deletes the folder; 165);
  a completed upload sent again (131, 25 ops); a mount's root listed
  `no_longer_shared` at the path "" after a lost database and the share
  leaving (73, 85, 9 ops); a name in NFD and NFC on Hearth (113).
- The simulator's own, fixed: a permission given back at a settle was
  never reported to the engine's watcher (now a folder change, as
  inotify's attribute events are); without it E39 could not be told
  apart from a waiting engine.

## On sim-fix with core-fix 9b22b91 (E36 by birth time, R1's quiet day)

What ran: sim-fix with core-fix through 9b22b91 and model-fix through
7e1afd2; the simulated disk with birth times, number reuse and an NFS
kind, the devices with a monotonic clock and reboots.

- E36: fixed for a folder moved within one mount (A/B inverted to B/A,
  `nextcloud/moves/invert-hierarchy` passes and is off the list; quick 27,
  45, 47, 49, 171, 193 of the old generator pass). Still open for a
  folder moved across mounts: moved by the person from home into the
  share Team, or out of it into home, its entry is deleted on Hearth and
  a new folder made there (the world's I8 by the lead's rule, the model's
  I1). `seeds/e36-a-folder-moved-into-a-share-is-made-anew`,
  `seeds/e36-a-folder-moved-out-of-a-share-is-made-anew` (three ops each).
- The simulator's own, fixed: a folder renamed into a name the device
  ignores was taken for a moved folder (old quick 103); R21 makes it a
  delete. `regressions/sim-a-rename-into-an-ignored-name-is-a-delete`.
- The new listings are judged against the world: `denied` and `in_use`
  by the fault that covered the item, `refused` by Hearth's refusals only,
  `scan_unavailable`, `holds_listed`.

## On sim-fix with model-fix 7e1afd2 and contract (m)

What ran: sim-fix with core-fix through 8eb20f4 and model-fix through
7e1afd2, the simulated Hearth of contract (m) (Hearth 8cf3ad8e).

- C1 (the contract's; first listed as E37): a device renames a file
  inside its home mount while the web moves the same file into a share.
  Hearth answered the device's move 412 `epoch` though nothing was
  restored (the share's epoch was not named, and (l) judged every
  storage the write touched); the device resynced its mount as after a
  lost database, found the renamed file only on itself and uploaded it,
  so one content was in two files on Hearth (the model's I9 counts it;
  the world's I9 rightly does not, as neither is a conflict copy). Ruled
  a fault of the contract and changed as (m): the move is now the
  ordinary 412 with the entry, and the file ends at its place in the
  share only. `seeds/e26-a-move-refused-412-sent-for-ever` (fixed),
  `rulings/c1-a-move-meets-the-web-moving-it-into-a-share`.
- The simulator's own, fixed: a `confirm` said before the device paused
  was shown to the model at the line, not at the pause it answered
  (quick 127, `regressions/sim-confirm-recorded-where-it-answers`); the
  model's `wait` was not read here (quick 9, 81).
- `admin restore-by-hand` runs are judged by the model again (MQ11's
  `admin restore-found`).

## On sim-fix with core-fix 8eb20f4 (R53, E30, R42) and model-fix c0fe3c9

What ran: sim-fix with core-fix through 8eb20f4 (R53's swap as one
operation, E33, E34, E35, R1W, E30, R42) and model-fix through c0fe3c9.
The generator changed (two to five devices, no FAT root, restores under
a write), so a quick seed's number is not the scenario it was before;
the even seeds are the simulator's, the odd ones the model's.

- Fixed and off the lists: E33 (`world/folders-the-engine-made-last-a-power-cut`),
  E34 (`rulings/r21b-web-renames-into-an-ignored-name`), E35
  (`rulings/r52-no-trash`), E30 (both archived seeds and
  `world/restore-under-a-write`), R1W on the engine's side
  (`rulings/r52-mass-delete-arriving-a-few-at-a-time`, whose expectations
  named files R1 lets go before the pause; corrected).
- E36 (new, engine, no content lost): a folder the person moved is made
  anew on Hearth and its entry deleted, instead of moved (its id, shares
  and versions lost): A/B inverted to B/A, a folder moved into a share,
  a folder renamed while its parent moves. Ruled by the lead: the move
  must reach Hearth as moves of the same entries (through R53 where
  names cross). `nextcloud/moves/invert-hierarchy`; quick 27, 45, 47, 49, 72,
  71, 103, 113, 171, 193 (the world's I8 since the ruling, and the
  model's E33 rule).
- E37 (new, not yet replayed to its cause): the archived E26 seed, fixed
  since core-fix 14d1f06, fails again: one losing version gets two
  conflict copies (the model's I9; the world's I9 does not see it).
  `seeds/e26-a-move-refused-412-sent-for-ever`.
- E25's and E29's archived seeds (both showing E33 on the last tree) and
  E30's two pass and are marked fixed.
- MQ11 (adapter, ruled): a restore by hand renews the epochs where the
  guard finds it; that moment is `SimEvent::RestoreFound`. The model has
  no event for it yet, so runs with `admin restore-by-hand` are judged by
  the world and the engine only (`rulings/r29-restore-without-new-epochs`
  passes there).
- R1W, the model's side (open with the model's author): quick 9, 81,
  119, 125, 127, 163, 165 (the model's 3.11 count), 111 (the world's).
- Not yet classed (`U-`, the quick set), each by what it shows:
  content back on Hearth after a person replaced it (15); a name's
  listing (16, 43, 167: R42's `name_clash`, to be read against the
  model's R42); not converged by the engine's own account (61, 102,
  172); a delete from Hearth after a restore without history (67); a
  write after a 412 `epoch` naming the epoch refused (73, 85; E30's
  follow-up or the adapter's epochs of a session, to be replayed); a
  completed upload sent again (131); `Refused` listed where nothing
  refused (137); a folder deleted on Hearth by the model's E33 rule only
  (155); the settled outcome (195).
- The simulator's own, fixed: the comparison of trees took two Hearth
  names one volume key holds for a pair (it now pairs a listed item by
  Hearth's spelling, and a clash stays a clash); the restore under a
  write showed the device after its step (the model read the dropped
  base as taken up again); the folder-delete rule read the deleted
  entry's Hearth path only, so a folder the web renamed and the person
  deleted under its old name was a false finding (quick 3, 99).

## On sim-fix with core-fix 07600c4 (R52) and model-fix 3945bdd (latest)

What ran: sim-fix with core-fix through 07600c4 (R52 in three commits,
E10, E24 to E29, E31, MQ9, findings 10 and 17) and the model of
model-fix 3945bdd. The simulated disk now has the computer's trash
(`Fs::move_to_system_trash`, durable on return, a death inside the call
leaving the file at its temporary name or in the trash), a no-trash
switch per volume or per place, and no holding area; the world's I1 and
I2 are AGENTS.md's since R52, and a judge R52 finds any file the engine
keeps in `.hearthsync/` outside its temporary places and `recovered/`.

- R52's 27 quick-set and 16 named failures are gone (the plan's tests
  are `rulings/r52-*`, `rulings/r37-removed-behind-hearths-back` and
  `world/trash-emptied-after-a-delete`; all pass but `r52-no-trash`,
  E35).
- Fixed and marked so in the archive: E10 (five seeds, core-fix
  a53457b), E24 and E28 (44859f5), E25 (e9b3b01), E27 (d2a74a2), E29's
  second seed and MQ9 (70b1f24).
- E33 (new, engine): a folder the engine makes is never flushed into its
  parent, so a power cut can lose it after it is recorded as synced. An
  empty folder the web made is then read as the person's delete and
  deleted on Hearth; a mount's own folder (made at the first sync) is
  listed `MountRootMissing` for good. `world/folders-the-engine-made-last-a-power-cut`;
  E29's first seed now shows it (`seeds/e29-a-temp-file-whose-removal-a-cut-undid-is-listed-recovered`).
  Neither judge sees the empty folder deleted on Hearth: the world has
  no rule that a delete a device sends must follow a person's delete
  (only the scenario's `expect` does), and the model's trees agree once
  both sides lack it. A judge hole, sent with the finding.
- E34 (new, engine, no loss): a file the web renames into a name the
  device ignores goes to the computer's trash, though Hearth's current
  file holds its content (3.7: unlinked on a mount with versions and
  trash unless the removal was reported `deleted`).
  `rulings/r21b-web-renames-into-an-ignored-name`.
- E35 (new, engine): a replace waiting on a volume without a trash is
  listed on the device's item only; docs/model-needs.md (`no_trash`)
  and 3.7 ask for the new content on Hearth's side to be listed as
  well (the model's I8). `rulings/r52-no-trash`.
- MQ9's model side: `r24-window-double-fault-12` to `-21` list the
  download stub `c4` `recovered` after the double fault, which the model
  of model-fix 766c9d5 accepts (not merged in this run).
- The quick set on this tree: 13 of 200 (was 44): R51 2, E30 3 (149,
  166, 171), E32 1 (43), and seven not yet classed (`U-`, below in
  progress). The named corpus: 19 of 396 failing, all listed.
- With model-fix 6df8de2 merged (its generator changed, so the odd seeds
  are new scenarios): quick 24 of 200. R1W 13 (a question for the lead):
  the model wants a pause before more than 50 files of a mount are
  deleted or overwritten on one side between two settled points; the
  engine takes deletes that reach it a few at a time as they come and
  never pauses (`rulings/r52-mass-delete-from-web` passes only with the
  device offline while the web deletes). R51 2, E30 2, and `U-` 7
  (settled outcome 3, names 1, content back on Hearth 1, engine not
  converged 1, a folder on the device only 1), to be classed.
- The lead's rule after E33 is now the world's: a folder a device
  deletes on Hearth is one its person took away, or below one (I8,
  `judge::tests::a_folder_deleted_on_hearth_must_follow_a_persons_act`).
  E33's scenario fails by it on this engine, and so does E25's archived
  seed (`seeds/e25-delete-in-the-journal-when-the-root-vanishes`, the
  empty `d1` deleted on Hearth after the root's cut).
- R1W, ruled by the lead: R1 counts from the last confirmation or the
  engine's first start; a settled point does not end it. The world
  judges it so (`a_mass_removal_without_a_pause_is_found_across_settled_points`);
  `rulings/r52-mass-delete-arriving-a-few-at-a-time` is the named case.
  The engine (count restarts at a settle) and the model (bursts end at
  `Settled` and at an operator's act) are both to change; the R1W
  seeds stay listed until both have.
- With both rules and the adapter's `recovered` read whole (every file
  in `recovered/`, saved or not, as MQ9 has it): named 10 of 397 (E33,
  E34, E35, R1W 1 each, R21, MQ3, MR16 4; MQ9's ten double-fault
  scenarios pass); quick 27 of 200 (R1W 14, E33 1 (27), R51 2, E30 2,
  `U-` 7: settled outcome 3, names 1, content back on Hearth 1, engine
  not converged 1, and 85 and 86, a folder deleted on Hearth that no
  person of that device took away, not yet replayed against core-fix's
  E33 fix).

## On sim-fix with core-fix 2c4572a and model-fix 3945bdd

What ran: sim-fix with core-fix through 2c4572a (F4, E21, E22) and
model-fix through 3945bdd (MQ5, MQ6, MQ7). The simulator gained the
disk's record of a person's own file at an engine name (MQ5) and its
judge; three of its own faults were fixed (last section). The quick
set's unclassed seeds are classed; each engine one is shrunk, archived
and with the engine's author:

- E25 (quick 27): the step after the root vanishes, the engine, not
  paused, still holds a delete in its journal (the engine's own I6; no
  delete is sent). `seeds/e25-delete-in-the-journal-when-the-root-vanishes`.
  Ruled: the engine pauses; a delete journalled before may wait while
  paused, and the core's checker is made exact.
- E26 (quick 73): a move refused 412 (the etag moved on with a web move
  into a share) is sent again for ever, the feed never read.
  `seeds/e26-a-move-refused-412-sent-for-ever`. Fixed with E23 (core-fix
  14d1f06).
- E27 (quick 187): a file moved out of a share, offline, just before the
  share leaves stays on the device only, never uploaded and not listed.
  `seeds/e27-a-file-moved-out-of-a-share-that-leaves-is-never-sent`.
- E28 (quick 165): a synced file put aside into the holding area is not
  durable there (the folder it arrives in is not flushed); a cut of the
  disk brings it back and it goes up again, a content another device's
  person deleted. Ruled: the engine flushes the arrival folder of every
  rename across folders; the simulated disk stays strict.
  `seeds/e28-a-delete-undone-by-a-power-cut-goes-up-again`.
- E29 (quick 13, 147; was MQ8): an operation left the journal before its
  temporary file's removal was durable; a cut of the root's disk alone
  (the database kept) brings the file back and it is listed `recovered`,
  which is true only after a lost database. Ruled: an operation leaves
  the journal only once its temporary file's removal is durable.
  `seeds/e29-a-temp-file-whose-removal-a-cut-undid-is-listed-recovered` and `-2`.
- E30 (quick 166, 149): after a restore with new epochs, a device
  replaces Hearth's content with its own edit instead of keeping both
  (the model's I6; 166 loses the content).
  `seeds/e30-after-a-restore-a-content-hearth-had-is-replaced`,
  `seeds/e30-after-a-restore-an-edit-replaces-what-hearth-had`.
- E31 (quick 101, 85): the mass-change guard counts one file once per
  pass (51 of a mount of one or two files) and pauses.
  `seeds/e31-one-file-counted-51-times-by-the-mass-change-guard`,
  `seeds/e31-after-a-restore-one-file-counted-51-times`. Both pass on
  core-fix 14d1f06; 101 and 85 now first show R52.
- E32 (quick 43): after a restore, a content the device's own person had
  replaced (an upload whose answer was lost, then another edit) is sent
  up as a conflict copy (the model's I7).
  `seeds/e32-after-a-restore-a-replaced-content-goes-up-as-a-conflict-copy`.
- MQ9 (quick 23): after a lost database an empty download stub is listed
  `recovered`. Ruled: a non-empty orphan is rightly kept and listed (the
  model will accept it); an empty one is removed and not listed (the
  engine, under R52). Listed as MQ9 until both land.
  `seeds/mq9-an-empty-download-listed-recovered-after-a-lost-database`.
- The quick set on core-fix 14d1f06: 44 of 200 (R52 27, E10 5, R51 2,
  E29 2, E30 2, E24, E25, E27, E28, E32, R42 1 each); 23 passes there
  (its shrunk seed still shows MQ9). The named corpus: 22 of 388.
- E10's five quick seeds (185, 70, 15, 171, 8) shrunk on core-fix 14d1f06
  and archived (`seeds/e10-*`); 185, 70 and 15 share one shape: a folder
  made a file while Hearth holds a child the device does not have.
- Passing now: 20 and 73 (E23), 126 (MQ5), 60 (MQ7), 74 (MQ6), 27's earlier class, 115
  (the simulator's own), `rulings/r21e-engine-names` (MQ5),
  `names/from-apfs-to-hearth`; the archived E21 and E22 seeds (core-fix
  265931a, 2c4572a).

## On sim-fix with model-fix and core-fix merged (earlier)

What ran: sim-fix with core-fix through aa99037 (389cfcf) and model-fix
through a7fee7d (MR27's final form). The model's generator changed with
MG1 (ddbf01c), so every quick seed of the model's generator (the odd
ones) is a new scenario; the simulator's own generator changed with the
`then-scan` races, so the even ones are new too. The sections further
down describe the trees before this one and are kept as the record.

The adapter's own faults, found by the new model and fixed (each with a
test in `model::tests`):

- Every record of an engine step showed the world after the whole step,
  so an upload's record showed Hearth with the file its write made, and
  a synced row a step wrote showed before the step's request: 199 of the
  named scenarios failed the model's I3 on that alone. Each request now
  shows Hearth as that request left it (`hearth::Picture`), an upload as
  before its write, and the device as the step found it until the
  step's last request (`a_plain_upload_and_replace_pass_the_model`).
- `Settled` was recorded after the quiet steps that follow it: a death in
  them came before the settled point and the restart's hello was judged
  a settled engine's (quick 148, 153; "MR25" was this)
  (`the_quiet_steps_follow_the_settled_point`).
- The model's new words (`admin backend-edit`, `fault no-trash`,
  `remove`) could not be read: the determinism test failed on the
  model's scenario text.

MI3, the question of the last tree, is gone: of the nine named
scenarios eight pass and `races/upload-edit-12` passes on MR27's final
form; of the 82 quick lines none is left as I3 alone.

MR27 (the model, ruled by the lead): R27 was judged by the path at the
end of the step, so a base at the place sent while a raced rename had
moved the file (core-fix's ruled behaviour) was taken for a row of a
content the file never held. Answered on model-fix 9721433 and a7fee7d;
every race family scenario passes now.

### The named corpus

387 scenarios (the 80 race family scenarios now in both orders), 25
failing, all listed: R52 16 (the engine keeps what it takes away in
`held/`, which the model's I1 does not count: R52 is not built in the
engine yet; and the double fault's family, `recovered/`), MR16 5, R21
2, MQ3 1, E13 1. Every `-then-scan` race happened in its order (no
`never happened`).

### The quick set

200 seeds; the classes are in quick-expected.txt by first finding:

- R52 (engine, not built yet), the largest: a removal Hearth kept
  nothing of (a file the backend retyped or deleted behind Hearth's
  back, a delete reported `deleted`, a mount without trash or versions)
  goes to the engine's holding area; the model, which follows R52,
  finds the content nowhere (I1). The world's judges pass these runs.
  To be run again when core-fix lands R52 (its plan's item 1).
- E10 (engine): an item listed `Stuck` that nothing in the world causes,
  still there on core-fix aa99037 (the seeds of the earlier E10 list
  are new scenarios now; the class is the same).
- R51 and R42 (engine, rulings not built yet): an item listed
  `name_clash` on Hearth's side is the one the engine moves aside on
  Hearth (R51: the device's own entry steps aside); a device item
  listed `name_clash` that no other item clashes with (R42).
- E20, E23 (engine, as before): a dirty mark on a missing node; a read
  refused 412 sent for ever.
- E24 (engine, 93): a synced file retyped on the web while the device's
  root is away is sent up again as a conflict copy, a content the web
  person replaced after seeing it (the model's I7).
  `seeds/e24-deleted-content-sent-again-as-a-conflict-copy`. Seed 20's
  third pause is gone on core-fix 3082fbc; it now ends in E23's loop (a
  read refused 412 sent for ever).
- MQ5, MQ6, MQ7 (the model; ruled by the lead, answered on model-fix
  3945bdd, not merged here yet): 126, a person's own file at an engine
  name, which the trace leaves out of the device's tree (the runner
  must keep it: the disk does not yet record which items a person made
  at an engine name); 74, an edit that leaves the bytes the same is no
  edit, so the remote delete wins; 60, `root-back` brings the original
  disk back with its contents.
- No loss in any of these: 74 and 126 replayed by hand (126's file stays
  on the device to the end).
- `U-` (not yet classed, each named by what it shows): `recovered`
  listed on a device that never lost its database (13, 147), a file on
  the device only at a settled point (165, 187), a third pause under
  one confirmation (85), a delete sent at a settled point (115), an
  unconfirmed pause (101), a restored Hearth's content replaced (R22:
  149, 166), a delete in flight while the root is missing (the engine's
  own I6: 27), a move refused 412 sent for ever (73).

On core-fix 3082fbc (the quick set's last run): 49 of 200 fail; 186, 179
(E10), 43 (E23) and 5 (E20) pass now; `world/upload-altered-in-flight`
(E13) passes, so the named corpus is 24 of 387.

## On 6a7efbc, as the review's replays showed (N1)

What the page said of four findings on 6a7efbc did not match the
replays; this is what the replays show, from the review
(docs/reviews/2026-11-27-sim.md, N1):

- E6. Seeds 41, 113, 163 stop at the first settled point after `admin
  share-leave "Team"`, the share's folder (and in 41 and 113 every file
  in it) listed `NotSelected`, "in a mount not synced"; in 113 the
  share's return is never reached. No run on 6a7efbc showed a share that
  comes back and is never synced again. What they show is a wrong kind
  against R6 (listed once as `no_longer_shared`) and, in 41 and 113, one
  listing per file.
- E7. Open, not "not reproduced": seeds 37, 107 and 137 each end
  `run[Run]`, the engine stopped by `Store(Constraint("name key
  NameKey("straße") ... already held"))`. The two archived E7 seeds pass.
- E16. A request answered 404 sent again for ever, reached by ordinary
  use: in all twelve seeds (0 8 15 39 40 44 51 57 99 133 172 198) the
  looping request's path was deleted or replaced by a folder while a
  device held an edit of it: by `web delete` (0, 39, 51, 57, 133), by
  `web retype` (8, 15, 40, 172, 198), by another device's delete (44,
  99). None has a share leaving, a restore or a backend act.
- E17. Seed 134 ends at step 5,102 by the loop proof, 1,005 reads of
  `Team/n1.txt` from step 107. Before it: a FAT device whose root
  vanishes and comes back, `bitrot 1`, `drop 5` (the first read fails at
  step 96), and another device's `change-during-read` of the same file.
  The refused client and the renamed `.hearthsync` belong to seed 50
  (E18).

## On this tree: the named corpus

305 named scenarios (the 208 of before, `races/` (15), two race
families (80), `regressions/sim-name-clash-file-against-folder`,
`rulings/r22-restore-unseen`). The failures by cause (each line in
known-failures.txt):

- E13 (engine): `world/upload-altered-in-flight`, one chunk altered in
  flight leaves the file unsent (I8 by the world).
- R21 (engine, ruling not followed): `rulings/r21c-...-edit-not-sent`
  (the model sees the ignored `report.tmp` uploaded), `rulings/r21e-
  engine-names` (the model's I1).
- R37 (engine, ruling not followed): `rulings/r37-removed-behind-
  hearths-back` (the model's I7).
- R52 (engine and model, ruling not built on either branch yet): the
  `rulings/r24-window-double-fault` family (24: the holding area emptied
  after the settled point, a held entry listed `recovered`, I12 and I7
  by the model) and `world/holding-area-after-the-holding-time`,
  `world/holding-area-without-a-trash` (I7 by the model). R52 removes
  the holding area; these go with it.
- MI3 (the model or its adapter; not decided): nine scenarios end on
  the model's I3 alone ("content which this request removes from Hearth
  to be the device's synced content"), the world's I3, which judges the
  same writes by entry id against the observation from before the step,
  passing: `conflict-copy-syncs-and-is-edited`, `edit-three-devices`,
  `long-paths`, `database-deleted`, `zero-byte-files`,
  `sync-loop-clock-skew`, `r22-restore-rollback`,
  `r29-restore-without-new-epochs`, `races/upload-edit-12`. In
  `zero-byte-files` the device's replace of `empty` (c1 by c0) is
  conditioned on the etag of c1, which it had downloaded; the model's
  snapshot before the request already shows the base c0. On core-fix the
  base is written in the step of the request; whether the trace must
  carry the state between them (the adapter) or the model must read
  the base from before the step (the model) is the question for the
  model's author.
- MR16 (the model): the five `names/from-*-to-hearth` scenarios
  (ignored and engine names, R14, R16).
- MQ3 (the model; not examined): `rulings/r30-owner-renames-a-shared-top`
  ends on the model's I7 alone; the world's judges pass.

Gone from the list on this tree (they pass with every judge): E1, E5,
E10, E15, E16 in the named corpus, R22, R24 and R25 there, and
`rulings/r23-folder-moved-across-storages` (N33, below).

### N33: r23 on this tree

With every act now required (N25), `rulings/r23-folder-moved-across-
storages` passes with every judge, its acts all carried out: the web's move of `d` into `Team` is followed by both
devices, the later `web edit "Team/d/a.txt" c4` and `web rename "Team/d"
"back"` are carried out, and every side ends with `back` and its
contents. The reversal the review replayed (both devices putting `d`
back in home and deleting `Team/d`) was main's engine at 6a7efbc, an
engine fault of the E5 kind; it does not happen on core-fix. Nothing to
send to the lead for it; the scenario stays as its regression.

## On this tree: races (N35)

The race scenarios and families pass on core-fix, but for
`races/upload-edit-12` (MI3 above). Two mutants: `local-delete-unchecked`
(the look at the disk before a local removal taken out) is caught by the
world's I2 in `races/edit-before-local-delete`, `remake-before-local-
delete` and `remake-before-folder-delete`. `base-at-current-place` (the
kill stage's fault, a new file's base at its present place) is caught by
one scenario only, and by its `expect` lines only:

- Not by the families (run: the 80 of `races/upload-*` and
  `races/download-*` on the mutant end as on the unmutated tree). A
  rename during the session's chunks is read as missing and the upload
  starts again under the new name. A rename just before the finish
  (`races/upload-rename-12`) does not meet it either: the finish runs in
  the same step, before the watcher's word, with the local row still at
  the planned place, so the base is the planned place on both engines.
- The fault needs the finish's answer to come after the scan has seen
  the rename: a finish answered 202, or its answer lost, or the process
  stopped after Hearth joined (the kill stage's case).
  `races/rename-before-finish-answer-lost` arms the race before the
  finish and loses the finish's answer; the repeated finish answers with
  the entry while the local row is at the new name. On core-fix (through
  67ef797) the rename is then sent (`move`) and every side ends with the
  new name. On the mutant the person's rename is undone and every side
  ends with `big.bin`.
- What sees it: the world's rule that a person's move is not undone
  (`run.rs` `undone_moves`, judged as I8 at every settled point: an item
  a person moved on a device since the last settled point is not back at
  its old place by its file id, unless somebody else may have moved it
  or a move was refused 403, R18), and the scenario's `expect` lines.
  Before the rule the world's judges passed the mutant's run (the undone
  rename converges), and the model passes it still: it reads the base
  from the engine's snapshot, where the mutant's base makes Hearth's
  place look like a move made on Hearth. The owner's ruling, sent to the
  model's author: the model derives the expected outcome from the
  people's and Hearth's acts alone. tools/mutants.py requires the
  scenario among the mutant's catches (`REQUIRED`). The rule is shown
  called by the runner (`tests/judges.rs`,
  `a_persons_move_put_back_is_found`).
- Found on the way: on core-fix before 14f384a (the tree at 9b41be7)
  the same scenario fails on the unmutated engine. After the lost answer
  the engine takes its own upload for a new file of Hearth's, downloads
  it beside the renamed one and uploads the renamed file again: Hearth
  and both devices end with `c28` twice (the model's I9). That is the
  kill stage's F1, fixed by 14f384a and 8e53e76; the scenario is its
  regression too.

## On this tree: the quick set

`quick --model --count 200 --first 0 --shrink 0`: 200 seeds, 71,972
engine steps, 27,578 requests, 108 crashes, 708 settles; 103 failed; the
model judged 165 and had no words for 35; 453 numbered faults armed, 372
happened. Determinism: 30 seeds twice, 0 differed. By cause
(quick-expected.txt):

- MI3, 78 seeds: the model's I3 alone (as in the named corpus).
- MX, 5 seeds (9 33 60 74 169): the model's other checkers alone; not
  classed.
- The twenty seeds not classed on 13b3b84 (`U-` there), shrunk,
  replayed and classed on core-fix 67ef797 (seed numbers as the quick
  set of 0c6c53d gives them; odd seeds come from the model's generator,
  so `seeds <n> --model --from-model` replays them). Engine faults, each
  archived in crates/sim/seeds/ and sent to the lead:
  - E20 (27, 158, 173): the engine stops, `Store(Constraint("dirty
    mark on missing nN"))`: it commits a dirty mark for a node it no
    longer has (crates/store has the same check). Three paths in: the
    upload of a folder the person made a file, inside a folder the web
    deleted (158); the feed after a case clash on APFS and the web's
    delete of the folder one of the pair went into (27); the feed after
    a final-sigma clash on FAT and a file made a folder (173).
    `seeds/e20-*`.
  - E13, the download side (67): a download altered in flight once is
    listed as Hearth's copy not matching its hash and never read again;
    Hearth's file is whole. `seeds/e13-download-altered-once-never-
    read-again`. Seed 50 is E13's upload side.
  - E21 (103): a file made just before the root vanished: the engine
    works against the missing root without a pause or a request and,
    the root back, settles with the file unsent. The owner's ruling: the
    engine pauses on meeting a missing root and keeps the hint until
    the folder is read after its return; the simulator gives no watcher
    event for a root leaving or coming back. `seeds/e21-*`.
  - E22 (125): a file edited while the engine was denied reading it is
    never read again once the denial ends, and was never listed. The
    owner's ruling: denials end with no event (a lock released gives
    none); the engine lists the item and retries on a timer.
    `seeds/e22-*`.
  - E23 (177): after a restore a device reads a file with the etag of
    before it, is refused 412 and sends the same read a thousand times.
    `seeds/e23-*`.
- E10's kind (3, 8, 31, 43, 57): an item listed `Stuck` ("waiting for
  another item that cannot change") that nothing in the world causes.
  Seed 3's own first finding (a `NameClash` on `d2/Ångström` after the
  device renamed `d2` to `D2`) was lost in shrinking, which keeps only
  the guarantee and the judge; it is open. To be run again when
  core-fix pushes 389cfcf (nested moves and a remade folder name no
  longer end `Stuck`, the lead says).
- MI3 alone on this engine (41, 65, 179, 183): 183's I6 in flight is
  gone with core-fix; 41, 65 and 179 were the simulator's (below).
- The simulator's own (fixed, below): 41 (I9), 65 and 179 (R25), 20
  (an unconfirmed pause after a restore). With the generator confirming
  after a restore, seed 20 shows a device pausing a third time under one
  confirmation (`U-pause-World`, open, not yet shrunk).
- MG1 (119, 147), the model's generator: its scenarios restore Hearth
  and confirm no pause, and every device pauses for a mass change
  (`scenario[Run]`). The simulator's generator confirms after a restore
  now; the model's is the model author's (sent).
- MR25 (148), the model: a power cut kills a device in the quiet steps
  and the model's R25 calls its restart's hello a request at a settled
  point; the owner's ruling (a death ends the rule) is on model-fix
  6415778, not merged here yet.

## Questions for the contract

### C1. A backup restored twice gives ids out twice (sections 1.4 and 6.8)

- The text. 1.4: an id the server gave out before a restore "is not
  given to another entry after it". 6.8: making new epochs "moves on
  every sequence that entry ids, mount ids and device ids are made
  from, by 2^32", and the bound stated is that the lost lineage "would
  have had to make more than 2^32 entries between the backup and the
  restore to be reached".
- The case. A backup B holds the sequence at s. Restore B: the sequence
  becomes s + 2^32, and the server gives out s + 2^32, s + 2^32 + 1 and
  so on. Restore the same B again (the first restore did not help, or a
  second fault): the sequence is s again, and new epochs move it to
  s + 2^32 again. The third lineage is given the ids of the second.
- Reading one: 6.8's mechanism is the rule, and 1.4 holds only for one
  restore of any one backup. Then 1.4 and 6.6 rule 9 should say so, and
  a device must expect an id it holds to name another entry after any
  epoch change (it does drop its ids then: R22 part 2; what is left is
  an id held in another mount whose epoch did not change).
- Reading two: 1.4 is the rule. Then what the sequence leaps from must
  be kept where a restore does not reach, as the lineage value is (the
  highest id ever given, or a count of restores, beside the outside
  lineage value), and 6.8 should say "from the highest value any
  lineage reached".
- The simulated server meanwhile: reading two. It leaps from the highest
  id any lineage was given (`Hearth::new_epochs`), so `admin restore`
  never gives an id twice. Ids given twice are produced only by
  `admin restore-by-hand`, in the window 6.8 itself names.

### C2. The order of the checks at a finish with chunks missing (section 10.5)

- The text. "Errors (in the order they are checked, except that the
  target and the conditions are first checked before the chunks are
  joined, as at the start ...)": the table then lists 404 `upload_gone`,
  409 `upload_incomplete`, 422 `hash_mismatch`, 422 `infected`, and the
  target's and conditions' errors.
- The case. A session with chunks missing whose condition no longer
  holds (the file was replaced meanwhile) is asked to finish.
- Reading one: the early check of the target and conditions comes
  before everything but `upload_gone`. The answer is 412, and the
  device plans again and aborts (R26).
- Reading two: the early check comes before the join only; a session
  that cannot be joined yet is told so first. The answer is 409
  `upload_incomplete` with the missing numbers; the device sends them
  and learns of the 412 at its next finish, after sending bytes that
  can no longer be used.
- The simulated server meanwhile: reading one (`upload_finish` checks
  the target and conditions, then the chunks).

## What the observation does not carry

- O1: a listing's reason code. `ProblemView` has a kind and a sentence
  for people. The model's codes say more than the kind (which of
  Hearth's name rules, which read-only case, refused by the device or by
  Hearth), so the model's adapter works the rest out from the world and
  cannot check that the engine's own reason is the right one of its
  kind (the review's finding 11).
- O3: `guarantees::i10_problems_listed` reads a node's id out of the
  sentence of `i8_converged`. It works; a field would not break
  silently.

## The mutation check

### missing-root-as-empty and local-delete-unchecked on f6def25

`tools/mutants.py missing-root-as-empty local-delete-unchecked` (100
seeds, both judges; baseline 538 scenarios, 9 failing there): the
unmutated engine NOT CAUGHT; missing-root-as-empty CAUGHT AS MEANT by
I6[World] in `world/root-vanishes-during-a-scan`; local-delete-unchecked
CAUGHT AS MEANT by I1[World] in
`races/edit-after-the-move-to-the-temporary-name`. Both are REQUIRED
catches as meant now. No mutant is left uncaught.

### On sim-fix 3bf969e (core-fix 9bb3836)

`tools/mutants.py` with 100 generated seeds, both judges: baseline 532
scenarios (12 failing there).

| Mutant | Meant for | Verdict |
| --- | --- | --- |
| the unmutated engine | | NOT CAUGHT, as it must be |
| skip-download-hash | I5, I4 | CAUGHT AS MEANT |
| drop-conflict-copy | I2, I9 | CAUGHT AS MEANT |
| missing-root-as-empty | I6 | MISSED ITS SCENARIO world/root-vanishes-during-a-scan |
| no-root-guard | I6 | CAUGHT AS MEANT |
| blind-retry-after-412 | I3 | CAUGHT AS MEANT |
| synced-from-the-feed | I3, I5 | CAUGHT AS MEANT |
| ignore-precondition | I1, I2, I3, I8 | CAUGHT AS MEANT |
| no-fsync-before-swap | I4, I1, I8 | CAUGHT AS MEANT |
| skip-upload-rehash | I5 | CAUGHT AS MEANT |
| folder-delete-ignores-412 | I8, I1, I3 | CAUGHT AS MEANT |
| local-delete-unchecked | I1, I2 | CAUGHT OTHERWISE (its scenario, by `expect[Run]` only) |
| unlink-instead-of-trash | I1 | CAUGHT AS MEANT |
| keep-a-copy | R52 | CAUGHT AS MEANT |
| base-at-current-place | I8, I7, expect | CAUGHT AS MEANT |
| transient-base | R53 | CAUGHT AS MEANT |

The four that failed to run before run now and are caught as meant.
The two not as meant, replayed under the mutant:

- missing-root-as-empty: at `root-vanish-at 3` the check of the root's
  marker and volume met the missing root, so the scan's listing (the
  mutant's place) was never reached. At 6 it is: the mutant takes
  everything for gone and deletes `d1` on Hearth once the root is back,
  which the world's I6 did not see (it judged deletes sent while the root
  was missing: review N19). Neither dead code nor a gap in the fault; a
  gap in the judge. The world's I6 now also holds that no item is taken
  for gone in a step that begins or ends with the root missing, replaced
  or another volume's; the scenario uses 6.
- local-delete-unchecked: the edit written right after the move to the
  temporary name and lost in the same step was in neither the step's
  first nor its last picture of the disk, so I1 and I2 never saw it. The
  disk now hands the judge every file another program wrote during the
  step (`StepFacts::written_meanwhile`), and I1 sees the loss.
- tools/mutants.py: a REQUIRED scenario now counts only when it is caught
  as meant (one of the mutant's guarantees, by the world's or the
  engine's judge), never by an `expect` line or the model alone.
- The model has no word for either scenario (`root-vanish-at`,
  `edit-after-rename`), so it cannot judge them; sent to the model's
  author.

### On sim-fix 7bcae51 and 7b2a348 (core-fix f7e8e99)

`tools/mutants.py` with 100 generated seeds, both judges. On 7bcae51
(the previous author's run): baseline 523 scenarios (22 failing there);
it stopped at its fifth mutant, `blind-retry-after-412`, whose patch no
longer applied (E30 gave `replace_content` its epochs; updated). On
7b2a348: baseline 530 (14 failing).

| Mutant | Meant for | 7bcae51 | 7b2a348 |
| --- | --- | --- | --- |
| the unmutated engine | | NOT CAUGHT, as it must be | NOT CAUGHT, as it must be |
| skip-download-hash | I5, I4 | CAUGHT AS MEANT | CAUGHT AS MEANT |
| drop-conflict-copy | I2, I9 | CAUGHT AS MEANT | CAUGHT AS MEANT |
| missing-root-as-empty | I6 | NOT CAUGHT | NOT CAUGHT |
| no-root-guard | I6 | CAUGHT AS MEANT | CAUGHT AS MEANT |
| blind-retry-after-412 | I3 | the patch no longer applied | CAUGHT AS MEANT |
| synced-from-the-feed | I3, I5 | not run | CAUGHT AS MEANT |
| ignore-precondition | I1, I2, I3, I8 | not run | CAUGHT AS MEANT |
| no-fsync-before-swap | I4, I1, I8 | not run | CAUGHT AS MEANT |
| skip-upload-rehash | I5 | not run | CAUGHT AS MEANT |
| folder-delete-ignores-412 | I8, I1, I3 | not run | CAUGHT AS MEANT |
| local-delete-unchecked | I1, I2 | not run | NOT CAUGHT |
| unlink-instead-of-trash | I1 | not run | FAILED TO RUN (patch updated for the delete's `kept`) |
| keep-a-copy | R52 | not run | FAILED TO RUN (as above) |
| base-at-current-place | I8, I7, expect | not run | FAILED TO RUN |
| transient-base | R53 | not run | FAILED TO RUN |

A hole in the tool itself, found on the rerun of six mutants on 3aad5bf:
its copies kept the commit's file times (`git archive`), so cargo took the
previous copy's build in the shared target directory as up to date. That
rerun's baseline ran the last mutant of the run before (transient-base:
the whole R53 family failed there), and the four FAILED TO RUN rows above
are suspect for the same reason. Each copy is now stamped at extraction
(`tar -m`), and the whole check is run again (see docs/progress.md).

Not caught, and what is done about each:

- missing-root-as-empty: the step's own check of the root runs before
  the scan, so no scenario let the scanner meet a missing root.
  `fault <d> root-vanish-at <n>` takes the root away inside a step, and
  `world/root-vanishes-during-a-scan` is written for this mutant.
- local-delete-unchecked: `races/edit-before-local-delete` is written
  for it and its outcome does not change under the mutant; why (another
  check keeping the edit, or the race no longer reaching that step) is
  not yet replayed. Sent to the lead as a hole.

`MUTANT_SEEDS=30 tools/mutants.py` on this branch (the engine of main):
every named scenario (208) and 30 seeds, both judges, each mutant's
outcomes compared with a baseline taken on the unmutated tree (238
scenarios, 68 of them failing there for the reasons above).

| Mutant | Meant for | Verdict | Caught by |
| --- | --- | --- | --- |
| the unmutated engine | | NOT CAUGHT, as it must be | |
| skip-download-hash (a download is put in place unverified) | I5, I4 | CAUGHT AS MEANT | `nextcloud/engine/checksum-validation` and seeds 2, 4, 19, 27: R27's second rule by the world's judge (the synced content became one the disk never held), the world's I5, the engine's I4, the model's I5 |
| drop-conflict-copy (the replaced, unsynced file is held, never made a conflict copy) | I2, I9 | CAUGHT AS MEANT | the world's I2 in six scenarios (`nextcloud/engine/server-mtime-only`, `world/offline-for-a-month`, two of the double-fault family, a seed): content not recorded as synced moved to the holding area |
| ignore-precondition (a 412 on an upload taken as success) | I1, I2, I3, I8 | CAUGHT AS MEANT | the world's I3 in 51 scenarios, every conflict scenario among them (`edit-both-sides`, `edit-three-devices`, `precondition-rediscovery`, ...): a write removed a version the device had not agreed on |
| no-fsync-before-swap (a download renamed into place unflushed) | I4, I1, I8 | CAUGHT AS MEANT | `nextcloud/guards/root-vanishes` and seeds 5, 23: the engine's I4 and the model's I4 (a torn file at a real name after the disk was cut) |
| folder-delete-ignores-412 | I8, I1, I3 | CAUGHT AS MEANT | `nextcloud/deletes/delete-dir-with-new-file`: I8 by the world's comparison and by the model |
| skip-upload-rehash (an upload not compared with the hash taken at rest) | I5 | CAUGHT OTHERWISE in the first run: by I8 alone (`world/file-changes-while-it-is-read`, seed 18: the file never arrives, because Hearth refuses bytes that do not match their announced hash). No judge looked at what the engine announced. One does now: the link compares every upload's announced hash with the bytes handed over (I5, `link::tests::an_upload_announced_with_another_hash_is_found`). Run again with that judge: CAUGHT AS MEANT | the world's I5 in `world/file-changes-while-it-is-read` and seed 18 |
| missing-root-as-empty (a root that cannot be listed read as emptied) | I6 | NOT CAUGHT | nothing: no outcome changes. As the review found, this mutant does no harm: the engine pauses by its other guards (at start-up and in the scan of the root) and sends no delete. It says nothing about the judge of I6 either way. That judge is shown otherwise: by its unit test (`judge::tests::no_delete_is_sent_while_the_root_is_not_there`) and by firing on the real engine in seeds 47 and 183 (E19). A mutant that takes out every guard is owed, on the merged engine |

The first six rows were run on the commit before the link's judge of I5
was added, the row of skip-upload-rehash on the commit with it; that
judge speaks only when an engine announces a hash that is not its
bytes', so it cannot take a catch away from the others.

Three of these were not caught at all at the review (skip-download-hash,
drop-conflict-copy, no-fsync-before-swap); what changed is the judges
(R27's second rule, the world's I2) and that the scenarios written for
them now meet their faults.

Owed on the merged engine: the tool's patches match engine source text
and stop loudly when it no longer applies; the mutant that removes every
root guard; and the two the rulings name (R27: a blind retry with the
refusal's etag; the synced hash set from the feed without a download).

## Closed

- E2 (two folders differing only in case: a child listed `Stuck`):
  closed on ae4c094 for its first scenario; the same listing in another
  scenario is E10.
- E3 (a refused local move left in place): fixed in ae4c094 (R18).
- E4 (the convergence check failing while Hearth's hash is unknown):
  fixed in ae4c094 (R19).
- E9 ("a folder asked for for ever after a lost answer"): not an engine
  fault. The simulated server gave an entry id out twice after a restore
  (the review's finding 1); the lost answer in the scenario was armed
  after the loop had begun. With ids never given twice by a restore
  (R22) the seed settles; it is kept as
  `seeds/restore-then-mkdir-settles.txt`, `status: fixed`.
- J4 (the model's I2 in the middle of a swap): ruled, R24. The world's
  judge follows the ruling; the model's side is MR24 above.
- K1, K2 (the mirror's first runs; the contract's amendment (b)): fixed
  in 9ff9aa8.

## The simulator's own faults, found and fixed

Those of the review (its finding 17: an empty temp file taken for a held
copy of the empty file; an event sent to settled engines; a `confirm`
lost before the pause) are in docs/sim.md with their tests. Found since,
in the first rework of the simulator and in this one, each fixed with a
test:

- A write Hearth refused whose refusal was then lost was logged as
  "carried out, answer lost", and the judge of I3 took its file for
  removed (`judge::tests::a_version_the_device_never_agreed_on_may_not_be_removed`).
- The judge of I3 found the device's synced content by Hearth's path,
  which is not the device's once Hearth renames the file. It goes by the
  entry's id (same test).
- R27's second rule asked that Hearth hold the newly synced content
  now; an upload answered just before a restore failed it. It asks that
  Hearth held it at some moment.
- The judge of I1 could not see an emptied holding-area entry at all: it
  asked the disk about the removed file after the step that removed it
  (`judge::tests::an_emptied_holding_area_entry_must_exist_elsewhere`).
  And it had lost the one exception the plan gives (a trash a person
  emptied themselves).
- A rename across folders needed both folders flushed to survive a
  power cut. A download flushed as the plan's 3.7 asks then vanished at
  a cut, and the engine was blamed for it (I1 by the model, a store
  error, a file "deleted" on Hearth). A rename is durable with the flush
  of the folder it arrives in
  (`disk::tests::a_rename_is_durable_once_the_folder_it_arrives_in_is_flushed`).
- A root that came back (`root-back`, or the disk plugged in while
  settling) was not told to the engine. A host whose watcher was not
  watching says `WatcherOverflow` (docs/core-design.md, "Telling the
  engine what happened"); without it, what a cut of the disk undid
  stood unseen until the six-hourly scan (quick seed 165: a file on the
  device only at a settled point). The archived seed
  `e28-a-delete-undone-by-a-power-cut-goes-up-again` fails otherwise if
  this is undone.
- After a network change at a settled point, R25's "a new wait and
  nothing else" was judged even after the person then changed something
  on the device (quick seed 115). A person's act ends that watch
  (`regressions/sim-person-acts-after-a-network-change`).
- A mass-change pause was judged by the engine's own counts alone, so a
  count of one file 51 times passed as over the thresholds. A count
  above the mount's number of files is a finding (`pause[World]`; E31).
- A seed archived from a model finding had the guarantee's whole text,
  spaces included, in its file name; it has the guarantee's id only.
- A name clash was judged by the item's name on the device alone; an
  item kept under its old name clashes by the name Hearth gave it.
- R24 (b) was judged after the double fault of (e) too, when nothing
  names the waiting file any more.
- A join Hearth carried out after a 202 was logged without the
  session's condition, and a finish repeated after it as a second write.
- An arriving abort moved its own session's join on by one request
  before it met it (`hearth::tests::an_abort_meeting_a_join_waits_for_its_commit_or_answers_503`).
- The files the corpus calls big were 713 bytes: no "chunked" scenario
  had ever sent a chunk, and their numbered faults fell on nothing. They
  are larger than one request now; E13 and E16 were behind that.
- `run n` did not stand in place of the seed's number before the next
  op, as its documentation said; a named scenario could not say when a
  fault is armed.
- `fault draining` was handed to the model untranslated, and the model's
  reader refused the scenario (four seeds of the quick set ended
  `model[Run]`). It is a refused request to the model, like a 429.
- Two devices that each lost with the same bytes (both held the file
  when their databases were lost) each made their conflict copy, and I9
  called it one losing version copied twice. A losing version is one
  device's (`judge::tests::conflict_copies_are_judged_from_names_and_contents`).
- A listing "the system refused access" was judged by the item's path
  now; an item denied while it lay in a folder that was moved since was
  called untrue. The files under a denied path are remembered by file
  id.
- One `confirm` answered one pause. An act that makes the engine pause
  once per mount or side was left paused at the settled point and
  reported as the scenario's defect. The person's "go on" stands until
  the next settled point; each pause is still checked to be due.
- `hearth-sim run`/`replay` refused the races' generated names
  (`races/upload-edit-12`), which this page tells readers to replay; and
  ran an archived seed as a named scenario, so a shrunk seed with an act
  that came to nothing ended `scenario[Run]` instead of as archived. The
  generator is asked which names exist; a file with `# status:` runs with
  the generated settings, as the archive test runs it.
- I9's "a conflict copy of a conflict copy" was found where a person had
  named a file like a conflict copy and it was then changed on two sides
  (quick seed 41): I9 forbids copies of copies only "while nothing else
  changes". A copy beside a name a person gave or wrote is a new conflict
  (`judge::tests::a_copy_of_a_file_a_person_named_like_a_copy_is_no_copy_of_a_copy`).
- R25's quiet after a network change was judged on a process that had
  died in the quiet steps (quick seed 65: its restart's hello), and on a
  device whose wait was answered with news another device's move had
  just made (seed 179: its read of the feed). A death ends the rule (the
  owner's ruling: a new life's start-up requests are allowed), and so
  does news (`seeds/sim-crash-in-the-quiet-steps-then-a-network-change`,
  `regressions/sim-news-after-a-network-change`).
- The generator confirmed no pause after `admin restore` or `admin
  restore-unseen`, which may make every device pause for a mass change
  (seed 20 ended `scenario[Run]`; 119 and 147 are the model generator's,
  MG1): it confirms each device now (`generate::tests::every_generated_restore_is_confirmed_by_every_device`).
- Review 2026-12-01 P1, the fresh seeds on 2f0eff8:
  - The world's folder-delete rule (plan 3.5 F, R8) held a person's
    delete that had not reached Hearth when the base it stood on went (a
    lost database, a restore, a confirmed replaced root): the engine then
    pairs without a base and deletes nothing, so the folder rightly comes
    back. A lost base forgets the person's deletes (`Witness::base_lost`;
    quick 20025, 20049, 20149, 20299, 20333;
    `regressions/sim-a-delete-the-base-went-with-is-no-delete`,
    `judge::tests::a_lost_base_forgets_the_persons_deletes`).
  - `fault in-use-end` closed a file without letting time reach the
    engine's slow retry, so a true `in_use` listing stood at the settled
    point (quick 20307; `regressions/sim-a-file-closed-before-the-settle-waits-for-the-slow-retry`).
  - The model adapter recorded an engine step in which a program wrote
    into a file under the engine's temporary name as one visible change
    (quick 7015, 20139, 20383): the step is split at the program's write
    (`regressions/sim-a-programs-write-inside-a-swap-splits-the-step`,
    `model::tests::a_programs_write_inside_a_downloads_swap_splits_its_step`).
  - The adapter's synced tree kept one row per path and lost a departed
    base's row beside a new item at its path (quick 20258, 20335):
    the departed node keeps the row until its removal
    (`regressions/sim-a-departed-base-keeps-its-row-beside-a-new-item`,
    `model::tests::a_departed_base_keeps_its_row_beside_a_new_item_at_its_path`).
  - The world called `not_selected` untrue everywhere; it is true at a
    present outside mount this device's person has not allowed (plan
    3.13; E54's half here;
    `judge::tests::not_selected_is_true_only_on_the_device_in_a_mount_not_allowed`).
- The generator let a device's person act in the engine's own folder at
  the root (a retype of `.hearthsync`, a copy into it: quick 20172 and
  20342 on 2f0eff8, from the corpus name the web uses on purpose), and
  the world's R52 judge took the person's file there for a copy the
  engine kept. Taking that folder away is the root marker's case (plan
  3.11), met by the root faults; a device's act there is left out
  (`generate::tests::no_device_act_is_in_the_engine_folder`).
- A `reboot` was told to the model as nothing (time passing), though
  the engine starts a new life after it: a reboot after a settled point
  had its hello and feed judged as a settled engine's requests (I7 by
  the model alone; quick 20118, 20244, generated 7065, 7157 on
  2f0eff8). It is told as the process's end, `EngineAction::Died`
  (`regressions/sim-a-reboot-after-a-settled-point-starts-a-new-life`).
- The world's R53 and R15 judges took any name holding the device's
  swap marker for its transient name; a conflict copy another device
  made of an item under a transient name (`f4 (swap Desk, ...)
  (conflict Lap, ...).txt`, quick 20241 on 2f0eff8) is an ordinary
  name. The marker must close the name, before the extension alone
  (`judge::tests::a_transient_name_is_told_by_its_whole_form`,
  `regressions/sim-a-conflict-copy-of-a-transient-name-is-an-ordinary-name`).
- The world's R24 (b) judge took an item parked to follow a circle of
  moves (`.<node>.moving.hearthtmp`, R53 point 8, R15) for a replaced
  file in its swap window, and called the engine's next request a
  breach (quick 20387 on 2f0eff8). A parking is a rename; (a), (c) and
  (e) still judge it
  (`judge::tests::a_parking_name_is_told_from_an_operations_temporary_name`,
  `regressions/sim-a-parked-item-is-no-replace-window`).
- The world's I11 judge at a power cut took every synced content gone
  after the cut for one the cut lost, also one the dying step had taken
  away itself before the power went (a remote delete carried out, the
  cut in the database write after it; quick 20354 on 2f0eff8). The disk
  keeps the volume as the cut found it (`SimDisk::files_before_cut`);
  I11 judges what the cut took, I1 and I2 the step's own act
  (`judge::tests::a_power_cut_is_judged_for_what_it_took`,
  `regressions/sim-a-power-cut-is-judged-for-what-it-took`).
- The simulated Hearth refused a move 423 for a lock the operator set
  on a name nothing held, the name a device's rename was about to give
  (quick 20387 on 2f0eff8, once its R24 (b) finding was fixed: the model
  called the device's `refused:locked` listing untrue). 9.5 counts the
  entry, the occupant, or what is below a folder; a lock at the target
  counts only through the entry holding the name
  (`hearth::tests::a_lock_on_a_free_name_stops_no_move_to_it`,
  `regressions/sim-a-lock-on-a-free-name-stops-no-move`).
