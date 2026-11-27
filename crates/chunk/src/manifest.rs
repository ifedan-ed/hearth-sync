//! The manifest of block transfer (docs/sync-api.md 21.4): a file's
//! size, whole-file hash and ordered chunks, and the rules it must obey.
//!
//! Two forms:
//!
//! - [`ManifestParts`]: the manifest as the wire carries it (21.4's JSON:
//!   `chunker`, `size`, `hash`, `hashes`, `sizes`), unchecked. The HTTP
//!   crate decodes into and encodes from it; this crate does no JSON.
//! - [`Manifest`]: a manifest that obeys every rule, with each chunk's
//!   offset. It is made only by [`Manifest::build`] (from this engine's
//!   own cut of a file) or [`Manifest::validate`] (from the wire), and
//!   both run the same checks, so there is one statement of the rules.
//!
//! The rules (21.4, with the limits of 21.2 and the conditions of 21.5's
//! `manifest_invalid`):
//!
//! 1. `chunker` is `cdc1`.
//! 2. `hashes` and `sizes` have the same number of entries, at most
//!    `blocksChunksMax`.
//! 3. `size` is at least `blocksMinFile`.
//! 4. Every size is from 1 to MAX; every size but the last is at least
//!    MIN.
//! 5. The sizes add up to `size`; chunk `i` begins at the sum of the
//!    sizes before it, so the chunks are contiguous and cover the file.
//! 6. `hash` and every entry of `hashes` are hashes in the form of 1.5.
//! 7. The same hash may appear more than once only with the same size.
//!
//! Invariant of a [`Manifest`]: it obeys all seven under the [`Limits`]
//! it was made with. What no manifest can show, and so is not checked
//! here: that the cuts are where `cdc1` would cut, and that the hashes
//! are the bytes' (21.8: the whole-file hash at the end is the
//! guarantee; a wrong manifest costs a transfer, never a wrong byte).

use std::collections::HashMap;
use std::fmt;

use crate::cdc1::{MAX, MIN, NAME};
use crate::chunker::{Chunk, ChunkedFile};
use crate::hash::Sha256Hash;

/// The server's limits for block transfer, from `limits` of
/// `GET /api/v1/sync/hello` (21.2). Always the server's own numbers:
/// this crate has no defaults for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// `blocksMinFile`: files smaller than this have no manifest and go
    /// whole.
    pub min_file: u64,
    /// `blocksChunksMax`: the most chunks a manifest may hold.
    pub chunks_max: usize,
}

/// A manifest as the wire carries it (21.4), not yet checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestParts {
    /// The chunker's name; `cdc1` is the only one.
    pub chunker: String,
    /// The file's length in bytes.
    pub size: u64,
    /// The whole file's hash, in the text form of 1.5.
    pub hash: String,
    /// Each chunk's hash, in order.
    pub hashes: Vec<String>,
    /// Each chunk's length, in order.
    pub sizes: Vec<u64>,
}

/// A manifest that obeys every rule of 21.4 (see the module's text).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    size: u64,
    hash: Sha256Hash,
    chunks: Vec<Chunk>,
}

impl Manifest {
    /// The manifest of a file this engine cut itself.
    ///
    /// # Errors
    ///
    /// [`ManifestError::TooSmall`] and [`ManifestError::TooManyChunks`]
    /// are the expected answers for a file block transfer does not cover
    /// (it goes whole, through section 9 or 10). Any other error means
    /// `file` did not come from this crate's chunker.
    pub fn build(file: ChunkedFile, limits: Limits) -> Result<Self, ManifestError> {
        let sizes: Vec<u64> = file.chunks.iter().map(|c| c.size).collect();
        check_count(sizes.len(), sizes.len(), limits)?;
        check_sizes(file.size, &sizes, limits)?;
        check_one_size_per_hash(file.chunks.iter().map(|c| (c.hash, c.size)))?;
        let mut at = 0;
        for (index, chunk) in file.chunks.iter().enumerate() {
            if chunk.offset != at {
                return Err(ManifestError::NotContiguous { index });
            }
            at += chunk.size;
        }
        Ok(Self {
            size: file.size,
            hash: file.hash,
            chunks: file.chunks,
        })
    }

    /// Checks a manifest from the wire against every rule of 21.4 and
    /// gives it with each chunk's offset.
    ///
    /// The checks run in the order of the module's list, and the first
    /// rule broken is the answer.
    ///
    /// # Errors
    ///
    /// The first rule `parts` breaks, as a [`ManifestError`]; its
    /// [`ManifestError::reason`] is a short stable name for logs and for
    /// `details.reason`.
    pub fn validate(parts: &ManifestParts, limits: Limits) -> Result<Self, ManifestError> {
        if parts.chunker != NAME {
            return Err(ManifestError::OtherChunker(parts.chunker.clone()));
        }
        check_count(parts.hashes.len(), parts.sizes.len(), limits)?;
        check_sizes(parts.size, &parts.sizes, limits)?;
        let hash =
            Sha256Hash::parse(&parts.hash).map_err(|_| ManifestError::BadHash { index: None })?;
        let mut chunks = Vec::with_capacity(parts.sizes.len());
        let mut offset = 0;
        for (index, (text, &size)) in parts.hashes.iter().zip(&parts.sizes).enumerate() {
            let hash = Sha256Hash::parse(text)
                .map_err(|_| ManifestError::BadHash { index: Some(index) })?;
            chunks.push(Chunk { offset, size, hash });
            offset += size;
        }
        check_one_size_per_hash(chunks.iter().map(|c| (c.hash, c.size)))?;
        Ok(Self {
            size: parts.size,
            hash,
            chunks,
        })
    }

    /// The wire form of this manifest.
    #[must_use]
    pub fn to_parts(&self) -> ManifestParts {
        ManifestParts {
            chunker: NAME.to_owned(),
            size: self.size,
            hash: self.hash.to_string(),
            hashes: self.chunks.iter().map(|c| c.hash.to_string()).collect(),
            sizes: self.chunks.iter().map(|c| c.size).collect(),
        }
    }

    /// The file's length in bytes.
    #[must_use]
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The whole file's hash.
    #[must_use]
    pub fn hash(&self) -> Sha256Hash {
        self.hash
    }

    /// The chunks in order, each with its offset; contiguous from 0 to
    /// [`Manifest::size`].
    #[must_use]
    pub fn chunks(&self) -> &[Chunk] {
        &self.chunks
    }
}

/// Rule 2: as many hashes as sizes, and not more than the server takes.
fn check_count(hashes: usize, sizes: usize, limits: Limits) -> Result<(), ManifestError> {
    if hashes != sizes {
        return Err(ManifestError::CountMismatch { hashes, sizes });
    }
    if sizes > limits.chunks_max {
        return Err(ManifestError::TooManyChunks {
            count: sizes,
            max: limits.chunks_max,
        });
    }
    Ok(())
}

/// Rules 3 to 5: the file is large enough, each size is within bounds,
/// and the sizes add up to the file's.
fn check_sizes(size: u64, sizes: &[u64], limits: Limits) -> Result<(), ManifestError> {
    if size < limits.min_file {
        return Err(ManifestError::TooSmall {
            size,
            min_file: limits.min_file,
        });
    }
    let min = u64::try_from(MIN).expect("MIN fits in u64");
    let max = u64::try_from(MAX).expect("MAX fits in u64");
    let last = sizes.len().saturating_sub(1);
    // Summed in 128 bits: at most usize::MAX sizes of at most MAX each
    // cannot overflow it, so no case is left unchecked.
    let mut sum: u128 = 0;
    for (index, &chunk) in sizes.iter().enumerate() {
        let lowest = if index == last { 1 } else { min };
        if !(lowest..=max).contains(&chunk) {
            return Err(ManifestError::ChunkSize { index, size: chunk });
        }
        sum += u128::from(chunk);
    }
    if sum != u128::from(size) {
        return Err(ManifestError::SizeSum { sum, size });
    }
    Ok(())
}

/// Rule 7: one hash, one size. A hash map is used for lookups only, so
/// its order never reaches the answer: the first index at fault, in
/// manifest order, is reported.
fn check_one_size_per_hash(
    chunks: impl Iterator<Item = (Sha256Hash, u64)>,
) -> Result<(), ManifestError> {
    let mut seen: HashMap<Sha256Hash, u64> = HashMap::new();
    for (index, (hash, size)) in chunks.enumerate() {
        let first = *seen.entry(hash).or_insert(size);
        if first != size {
            return Err(ManifestError::HashTwoSizes {
                index,
                hash,
                first,
                size,
            });
        }
    }
    Ok(())
}

/// A rule of 21.4 a manifest breaks. On the server each is 422
/// `manifest_invalid` (21.5); a client that meets one in a manifest the
/// server gave downloads the file whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestError {
    /// The manifest names another chunker than `cdc1`.
    OtherChunker(String),
    /// `hashes` and `sizes` have different numbers of entries.
    CountMismatch {
        /// Entries of `hashes`.
        hashes: usize,
        /// Entries of `sizes`.
        sizes: usize,
    },
    /// More chunks than `blocksChunksMax`.
    TooManyChunks {
        /// The manifest's chunks.
        count: usize,
        /// The server's limit.
        max: usize,
    },
    /// The file is smaller than `blocksMinFile`.
    TooSmall {
        /// The file's size.
        size: u64,
        /// The server's limit.
        min_file: u64,
    },
    /// A chunk's size is 0, above MAX, or below MIN and not the last.
    ChunkSize {
        /// The chunk's index.
        index: usize,
        /// Its size.
        size: u64,
    },
    /// The sizes do not add up to the file's size.
    SizeSum {
        /// Their sum.
        sum: u128,
        /// The file's size.
        size: u64,
    },
    /// A hash is not in the form of 1.5.
    BadHash {
        /// The chunk's index; `None` for the whole file's hash.
        index: Option<usize>,
    },
    /// One hash with two sizes (21.4, changelog (h)).
    HashTwoSizes {
        /// The index of the chunk whose size differs from the first.
        index: usize,
        /// The hash.
        hash: Sha256Hash,
        /// The size it had where it first appeared.
        first: u64,
        /// The size it has at `index`.
        size: u64,
    },
    /// A chunk does not begin where the one before it ends. Only
    /// [`Manifest::build`] can meet this (the wire form has no offsets).
    NotContiguous {
        /// The chunk's index.
        index: usize,
    },
}

impl ManifestError {
    /// A short, stable name of the rule broken, for logs and for
    /// `details.reason` of `manifest_invalid`. The contract fixes no
    /// values for it (21.5 writes `"..."`), so these are this engine's.
    #[must_use]
    pub fn reason(&self) -> &'static str {
        match self {
            Self::OtherChunker(_) => "chunker",
            Self::CountMismatch { .. } => "counts",
            Self::TooManyChunks { .. } => "too_many_chunks",
            Self::TooSmall { .. } => "small",
            Self::ChunkSize { .. } => "chunk_size",
            Self::SizeSum { .. } => "size_sum",
            Self::BadHash { .. } => "hash_form",
            Self::HashTwoSizes { .. } => "hash_two_sizes",
            Self::NotContiguous { .. } => "not_contiguous",
        }
    }
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OtherChunker(name) => {
                write!(f, "the manifest names the chunker {name:?}, not {NAME:?}")
            }
            Self::CountMismatch { hashes, sizes } => {
                write!(f, "the manifest has {hashes} hashes and {sizes} sizes")
            }
            Self::TooManyChunks { count, max } => {
                write!(f, "the manifest has {count} chunks, more than {max}")
            }
            Self::TooSmall { size, min_file } => {
                write!(
                    f,
                    "a file of {size} bytes is below the {min_file} of block transfer"
                )
            }
            Self::ChunkSize { index, size } => {
                write!(f, "chunk {index} has a size of {size} bytes")
            }
            Self::SizeSum { sum, size } => {
                write!(f, "the chunks add up to {sum} bytes, the file is {size}")
            }
            Self::BadHash { index: None } => {
                f.write_str("the file's hash is not in the contract's form")
            }
            Self::BadHash { index: Some(i) } => {
                write!(f, "chunk {i}'s hash is not in the contract's form")
            }
            Self::HashTwoSizes {
                index,
                hash,
                first,
                size,
            } => {
                write!(
                    f,
                    "chunk {index} has the hash {hash} with {size} bytes; earlier it had {first}"
                )
            }
            Self::NotContiguous { index } => {
                write!(
                    f,
                    "chunk {index} does not begin where the one before it ends"
                )
            }
        }
    }
}

impl std::error::Error for ManifestError {}
