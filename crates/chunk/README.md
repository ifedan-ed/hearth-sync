# hearth-sync-chunk: large files in pieces

Cuts a file into chunks of 512 KiB to 8 MiB, about 2.4 MiB on average, at
places its content decides, so that an edit changes only the chunks near it.
It reads the file once, in bounded memory, and takes the SHA-256 of every
chunk and of the whole file. It also writes and checks the list of a file's
chunks (the manifest) that is exchanged with Hearth.

The method, `cdc1`, is the one the sync API names, and the API's test cases
are in `tests/data`. The engine sends and fetches large files with it
(`crates/core/src/engine/exec/blocks.rs`).
