# hearth-sync-core: the engine

Three pictures of every item (Hearth's, the
disk's, and the last agreed base); the decision table of every pair of
local and remote change as data; a planner that checks names, rights,
free places and cycles before any step; an executor with resumable
downloads and upload sessions, SHA-256 checks end to end, swaps that
examine what they replace, removals that examine what they take,
conflict copies. Guards for a missing root, a changed or restored
server, and one question before more than a hundred files are removed
(go on, or keep the files). Every outside thing (disk, Hearth, clock,
randomness, scheduling) is an interface, so a run replays from a seed.
It follows the rulings of the plan's section 3.17: moves the rights
refuse are undone, a name the device cannot hold leaves only the name
behind, unknown hashes are not differences, ignored items are counted
rather than listed and left out of both sides before anything is
compared, and a replaced root or a returning share is synced again by
content. After a restored server (a new epoch, or an answer that
cannot be true) a mount is synced again without anything the engine
held of it, keeping both contents wherever they differ; a "not found"
never deletes anything; a folder is never deleted on the server over
files the device does not sync; an upload that is given up is aborted
on the server before anything else is tried for that file; a storage
that is down holds back its own mount only.
