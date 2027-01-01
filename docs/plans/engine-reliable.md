# Reliable sync on Linux, Mac and Windows: the plan (2026-12-15)

> A plan of 2026-12-15, kept as history; code comments refer to it. Where things stand
> today: [README.md](../../README.md) and [progress.md](../progress.md).

For whoever owns the engine and the desktop sync. It says where the
engine is fragile as a whole, what is rewritten for it, and in what
order. docs/progress.md says how far each piece is.

## What the open failures have in common

Read together, E89 and its regression, seed 93806, the Windows swap's
first review and the failing seeds of 90000 to 93999 show four weak
spots, not forty bugs.

1. An act of the engine's own on the disk is found again by guessing.
   A rename of the engine's and its record are two things, and a stop or
   a failed call can fall between them. The operation's row is in the
   journal and names both places, yet the next read of the disk was left
   to work out what happened from the item's identity (number, birth
   time, a known child). Where the disk cannot prove identity, the read
   takes the engine's own rename for the person's delete and a new item.
   Seed 93806 is this: a folder Hearth moved was deleted on Hearth. The
   same shape is possible for every step that changes the disk and
   records afterwards (a move, a step aside, a folder made, a folder
   removed).

2. A look and a read can disagree about one name. The look before a
   write asks the disk about a name (`stat`); a read lists the folder and
   judges the names it holds. On a volume that folds case, or with a
   hard link, the two see different names for one file. E89 (the look
   judged the asked name, the read the held one) and its regression (the
   look then took another name of the same file) are both this. There
   are several such looks, each written on its own.

3. The disk layer's promises differ per system, and the difference is
   hidden below the `Fs` trait. `exchange` is one atomic call on Linux
   and Mac; on Windows it is three steps with a repair of its own at the
   next start, outside the engine's journal. The first review's data
   loss was in that hidden sequence. Mac has no disk layer at all yet.

4. A listing is kept by hand where it should follow its item. A listed
   item that moves, or whose reason changes, keeps the old listing until
   some rule happens to plan it again (90363, 92155, 90935, 90133: I10,
   nothing lost).

Beside these: the host drops the person's "go on" without a word when
the root's marker cannot be written (90697, 92529, 93787), and about
half of the failing seeds are the judges' or the runner's own.

## What is rewritten

Each piece is one branch, with its regression tests, the simulator's
sets (named, quick 0 to 199, the archive, and fresh ranges never run
before) and a second reader before it merges.

1. The journal is the witness of the engine's own acts on the disk
   (branch `engine-reliable`, first). A read that finds an item at the
   target of a move in the journal, under the moved item's number, takes
   it for that item; the move's step, finding its source gone and the
   item at the target, finishes the record. Never a guess by identity
   alone. Regression: E90 (seed 93806), on volumes with and without
   birth times, with a start and without.

2. One test that cuts every disk act (same branch, next). For every kind
   of operation that changes the disk, on every kind of volume (birth
   times or none, numbers reused or not, case folded or not): run it
   uncut, then once per disk call with that call failing, and once with
   the engine stopped there, then go on. Each run must converge with no
   delete and no creation sent to Hearth that no person asked for, and
   nothing lost. What it finds is fixed by rule 1's pattern, not case by
   case. This replaces waiting for a random seed to land on each cut.

3. One answer to "what does a read picture at this name" (E89 finished).
   The looks before a write on Hearth or on the disk ask one function,
   which answers as the reader does: the entry whose key is the asked
   name's, under the name the disk holds. The half-done fix on
   `sim-seeds-71k` already has this shape for one look; it is finished,
   re-read, and the other looks are moved onto it.
   Done on branch `engine-looks` (`Engine::at_name`; which looks ask
   it and which do not is in docs/decisions.md).

4. The host says when it could not do what the person asked
   (`confirm_replaced_root` on a full disk), and the simulator's runner
   answers a replaced root's question with the right call (90973,
   90740).

5. A listing follows its item: when an item moves or is planned again,
   its listing is decided with it (the I10 seeds).

6. The rest of the failing seeds classed: the 14 of 90000 to 93999 and
   the 6 of 74000 to 74399 not yet read. The engine's are fixed as
   above; the model's are written up for its author (the model is not
   opened from this side); the world judge's and the runner's are fixed
   in crates/sim.

## Order of release

1. Linux. Pieces 1 to 6, the long soak still passing (it ends
   2026-12-22 and is not touched), the desktop app's end-to-end run and
   a green Flatpak build.
2. Mac. A disk layer written to the same rules as Linux's
   (`renamex_np` for the two renames, `F_FULLFSYNC`, FSEvents, every
   path below the held root), the real-disk tests on APFS, piece 2's
   test on a folding volume, then the app's first finished run.
3. Windows. The branch `windows` as it stands (end to end green twice):
   the lint round on Windows, the re-reading of the seven answered
   findings, the reader for the r28 test in crates/remote, then the
   app's piece 5. The swap is kept if the re-reading approves it. If it
   finds another hole in the hidden sequence, the swap moves into the
   journal as two plain renames that never replace (take the old file
   out, put the new one in), which every system has and which cannot
   destroy a file that appears in between; its cost is that the name is
   empty for a moment, which needs the lead's word first.

## Not in this plan

Files on demand (N8), the keychain, update requests from the app.
