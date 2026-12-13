# hearth-sync-chunk: block transfer's chunker

The chunker `cdc1` of the contract's section 21.3 (a
gear hash with normalised chunking, 512 KiB to 8 MiB, about 2.4 MiB on
average), streaming over any reader in one pass with the SHA-256 of
every chunk and of the whole file, in bounded memory; and the manifest
of 21.4, built from a file's chunks or checked from the wire against
every rule and the server's limits. It reproduces every vector and all
70 cross-check cases of the contract (copied into
`tests/data`). The engine cuts uploads and checks
downloads with it (`crates/core/src/engine/exec/blocks.rs`).
