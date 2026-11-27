//! Block transfer's chunker and manifest: the contract's `cdc1` (section
//! 21.3) and its manifest (section 21.4).
//!
//! What it is for: a large file is cut by its content into chunks of
//! about 2 MiB, so that an edit changes only the chunks near it and only
//! those cross the network (docs/sync.md 3.18 in the Hearth repository).
//! The server (Go) and this engine must cut every file at exactly the
//! same bytes; the contract states the algorithm, and the vectors copied
//! into `tests/data` from the contract decide whether an implementation
//! is right. Block transfer saves bytes on the wire only: the server
//! keeps whole files, and a manifest is an index into one.
//!
//! Built against the contract (docs/sync-api.md in the Hearth
//! repository) at commit ec0b0e5a, changelog entries (h) and (k). The repository's
//! `CONTRACT` pin does not move for this crate alone; it moves when the
//! engine and the simulated server implement section 21.
//!
//! The parts:
//!
//! - [`cdc1`]: the constants, the gear table and the [`Cutter`], which
//!   finds cut points and nothing else.
//! - [`chunker`]: the [`Chunker`], which cuts and hashes every chunk and
//!   the whole file in one pass, and [`chunk_reader`] over any reader.
//! - [`hash`]: [`Sha256Hash`], a SHA-256 digest as the contract writes it.
//! - [`manifest`]: [`Manifest`], built from a file's chunks or validated
//!   from the wire form [`ManifestParts`], under the server's [`Limits`].
//!
//! Invariants (what callers may rely on; tests/properties.rs holds each):
//!
//! 1. Deterministic. The chunks of a byte string depend on its bytes
//!    alone: not on how they are split into reads, not on the time, the
//!    machine or any state outside the call.
//! 2. Exact cover. The chunks of an input are contiguous from offset 0,
//!    their sizes add up to the input's length, and an empty input has
//!    none.
//! 3. Bounds. Every chunk is 1 to [`cdc1::MAX`] bytes; every chunk but
//!    the last is at least [`cdc1::MIN`].
//! 4. Hashes. A chunk's hash is SHA-256 of exactly its bytes; the whole
//!    file's hash is SHA-256 of all of them.
//! 5. Bounded memory. No whole file and no whole chunk is ever held: a
//!    [`Cutter`] is two words, a [`Chunker`] two SHA-256 states and the
//!    chunks found, [`chunk_reader`] one read buffer of
//!    [`chunker::READ_BUFFER`] bytes besides.
//! 6. A [`Manifest`] value always obeys every rule of 21.4 under the
//!    [`Limits`] it was made with; there is no other way to make one.
//! 7. No I/O beyond the reader handed to [`chunk_reader`]; no `unsafe`.
#![forbid(unsafe_code)]

pub mod cdc1;
pub mod chunker;
pub mod hash;
pub mod manifest;

pub use cdc1::Cutter;
pub use chunker::{Chunk, ChunkedFile, Chunker, chunk_reader};
pub use hash::{HashParseError, Sha256Hash};
pub use manifest::{Limits, Manifest, ManifestError, ManifestParts};
