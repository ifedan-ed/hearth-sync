//! Cutting and hashing a file in one pass: every chunk's SHA-256 and the
//! whole file's, as the bytes go by.
//!
//! Why one pass: the client cuts and hashes a file while it reads it for
//! the transfer, and the whole-file hash it gets then must be the one its
//! scan recorded, else the file changed (21.7, "What the client must
//! do"). The plan's budget is for exactly this pass: at least 400 MB/s a
//! core, under 32 MiB of memory (docs/sync.md 3.18).
//!
//! Invariants of a [`Chunker`]:
//!
//! - The chunks it has handed out are contiguous from offset 0 and end
//!   at the cuts the [`Cutter`] found; `chunk` hashes exactly the bytes
//!   since the last of them, `file` every byte fed.
//! - `offset` is the number of bytes fed; `chunk_start` is where the
//!   current chunk began, and `offset - chunk_start` equals the cutter's
//!   pending length.
//! - It holds no bytes of the file: memory does not grow with the file
//!   but by one [`Chunk`] per chunk handed out.

use std::io::{self, Read};

use sha2::{Digest, Sha256};

use crate::cdc1::Cutter;
use crate::hash::Sha256Hash;

/// The size of [`chunk_reader`]'s one read buffer (1 MiB). Large enough
/// that a read's fixed cost is small against hashing it, small against
/// the memory budget of 32 MiB.
pub const READ_BUFFER: usize = 1024 * 1024;

/// The block size [`Chunker::update`] works in (64 KiB): small enough
/// to stay in a core's own cache while three passes read it.
pub const CACHE_BLOCK: usize = 64 * 1024;

/// One chunk of a file: where it is and the SHA-256 of its bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chunk {
    /// The offset of its first byte in the file.
    pub offset: u64,
    /// Its length in bytes, 1 to [`crate::cdc1::MAX`].
    pub size: u64,
    /// SHA-256 of its bytes.
    pub hash: Sha256Hash,
}

/// A whole file cut and hashed: what [`chunk_reader`] and
/// [`Chunker::finish`] give.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkedFile {
    /// The file's length in bytes.
    pub size: u64,
    /// SHA-256 of the whole file: its identity (1.5).
    pub hash: Sha256Hash,
    /// Its chunks, in order; none for an empty file.
    pub chunks: Vec<Chunk>,
}

/// Cuts a file into `cdc1` chunks and hashes them and the whole file,
/// from the file's bytes fed in order in pieces of any size.
#[derive(Debug, Clone, Default)]
pub struct Chunker {
    cutter: Cutter,
    /// SHA-256 of the current chunk's bytes so far.
    chunk: Sha256,
    /// SHA-256 of every byte fed.
    file: Sha256,
    /// Bytes fed.
    offset: u64,
    /// The offset where the current chunk began.
    chunk_start: u64,
    /// The chunks completed so far.
    chunks: Vec<Chunk>,
}

impl Chunker {
    /// A chunker at the start of a file.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds the next bytes of the file.
    ///
    /// Taken in blocks of [`CACHE_BLOCK`] bytes: the whole-file hash, the
    /// cutter and the chunk's hash each read every byte, and in blocks
    /// that small the second and third read it from the processor's
    /// cache, not from memory (docs/performance.md, 2026-11-27).
    pub fn update(&mut self, data: &[u8]) {
        for block in data.chunks(CACHE_BLOCK) {
            self.update_block(block);
        }
    }

    /// Feeds one block: hashes it whole, then cuts it and hashes its
    /// pieces into their chunks.
    fn update_block(&mut self, mut data: &[u8]) {
        self.file.update(data);
        while let Some(end) = self.cutter.push(data) {
            self.chunk.update(&data[..end]);
            self.offset += byte_count(end);
            self.close_chunk();
            data = &data[end..];
        }
        self.chunk.update(data);
        self.offset += byte_count(data.len());
    }

    /// The chunks completed so far, in order. The chunk being cut is not
    /// among them until a cut or [`Chunker::finish`] ends it.
    #[must_use]
    pub fn chunks(&self) -> &[Chunk] {
        &self.chunks
    }

    /// Ends the file: the bytes since the last cut, if any, are its last
    /// chunk (21.3, step 4).
    #[must_use]
    pub fn finish(mut self) -> ChunkedFile {
        if self.cutter.pending() > 0 {
            self.close_chunk();
        }
        ChunkedFile {
            size: self.offset,
            hash: Sha256Hash::from_bytes(self.file.finalize().into()),
            chunks: self.chunks,
        }
    }

    /// Records the chunk from `chunk_start` to `offset` and starts the
    /// next one there.
    fn close_chunk(&mut self) {
        let hash = Sha256Hash::from_bytes(self.chunk.finalize_reset().into());
        self.chunks.push(Chunk {
            offset: self.chunk_start,
            size: self.offset - self.chunk_start,
            hash,
        });
        self.chunk_start = self.offset;
    }
}

/// A length in memory as a length in a file. `usize` is at most 64 bits
/// on every target Rust supports, so this never fails.
fn byte_count(n: usize) -> u64 {
    u64::try_from(n).expect("usize fits in u64")
}

/// Reads `reader` to its end and cuts and hashes what it gave.
///
/// Memory is one buffer of [`READ_BUFFER`] bytes and the list of chunks:
/// 48 bytes a chunk, with no stop of its own. A caller decides by size
/// before cutting: block transfer is tried only for a file of at most
/// `blocksChunksMax * MAX` bytes, and a cut that passes
/// `blocksChunksMax` chunks is given up (the file goes through section
/// 10), which bounds the list at about 4.8 MB for the contract's
/// 100,000. A read interrupted by a signal is repeated;
/// every other error ends the call.
///
/// # Errors
///
/// The reader's first error other than [`io::ErrorKind::Interrupted`].
pub fn chunk_reader<R: Read>(mut reader: R) -> io::Result<ChunkedFile> {
    let mut buffer = vec![0u8; READ_BUFFER];
    let mut chunker = Chunker::new();
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => return Ok(chunker.finish()),
            Ok(n) => chunker.update(&buffer[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cdc1::{MAX, MIN};

    fn sha(data: &[u8]) -> Sha256Hash {
        Sha256Hash::from_bytes(Sha256::digest(data).into())
    }

    #[test]
    fn empty_file_has_no_chunks() {
        let file = chunk_reader(&[][..]).unwrap();
        assert_eq!(file.size, 0);
        assert_eq!(file.chunks, Vec::new());
        assert_eq!(file.hash, sha(&[]));
    }

    /// 21.3 step 2: a file of at most MIN bytes is one chunk.
    #[test]
    fn small_file_is_one_chunk() {
        let data = vec![7u8; MIN];
        let file = chunk_reader(&data[..]).unwrap();
        assert_eq!(
            file.chunks,
            vec![Chunk {
                offset: 0,
                size: byte_count(MIN),
                hash: sha(&data)
            }]
        );
        assert_eq!(file.hash, sha(&data));
    }

    /// Chunks completed are visible before the end; the last only after.
    #[test]
    fn chunks_appear_as_they_are_cut() {
        let mut chunker = Chunker::new();
        chunker.update(&vec![0u8; MAX + 1]);
        assert_eq!(chunker.chunks().len(), 1);
        assert_eq!(chunker.chunks()[0].size, byte_count(MAX));
        let file = chunker.finish();
        assert_eq!(file.chunks.len(), 2);
        assert_eq!(file.chunks[1].offset, byte_count(MAX));
        assert_eq!(file.chunks[1].size, 1);
    }

    /// A reader's error ends the call; an interruption does not.
    #[test]
    fn reader_errors() {
        struct Failing(u8);
        impl Read for Failing {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.0 += 1;
                match self.0 {
                    1 => Err(io::ErrorKind::Interrupted.into()),
                    2 => {
                        buf[0] = 1;
                        Ok(1)
                    }
                    _ => Err(io::Error::other("disk gone")),
                }
            }
        }
        let err = chunk_reader(Failing(0)).unwrap_err();
        assert_eq!(err.to_string(), "disk gone");
    }
}
