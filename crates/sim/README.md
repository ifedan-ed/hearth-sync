# hearth-sync-sim: the simulator

The whole engine, run against a simulated disk (each
operating system's name rules, file ids, what a power cut keeps and
loses, the computer's own trash and a switch for a volume or a folder
without one, folders that may be read and not written), a simulated
Hearth built from the sync API's text (shares in its primary store, and
external and remote storage outside it, whose far side Hearth sees only
when it scans, and a mount's place a name no other entry may take), a network
that drops, stalls, loses and repeats requests, and clocks that move
only when told; several devices and a web user changing things at any
moment, random runs among them with outside storage and folders that
may be read and not written; crashes, power cuts and database failures at numbered points,
a power cut right after a request among them;
a person's change landing between the engine's plan of an operation
and the step that carries it out (a race), at every step of a
transfer.
Every step is judged, the step a process dies in included, by a judge
of the simulator's own that reads the disk, Hearth and the requests,
by the engine's guarantee functions, and by the reference model. The
durability boundary (every call to the outside made with what its
recovery depends on durable) is judged at every call by the
simulator's own judge, from its record of every batch not yet durable,
beside the engine's test-kit witness; where the two differ, the run
says so. A
failure prints its seed, shrinks to a short scenario, is saved in
`seeds/` and replays exactly (`hearth-sim replay <file>`
takes a saved seed, a named scenario's file, or a generated scenario's
name; `hearth-sim series A then B` runs several commands in one
build, and the mutation check can be shared out over machines, see
../../docs/sim.md). Named scenarios replicate the
Nextcloud desktop client's test classes and known failures and state
the outcomes the plan's rulings ask for; the nasty-names corpus runs
on every kind of volume. Scenarios and seeds that fail for a known
reason are listed with exactly how they fail, and the build fails on
any other result, a pass included. `../../docs/sim.md` says what is and is
not simulated.
