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
//! `manifest_invalid`), each with the `reason` 21.5 gives it (changelog
//! (k)):
//!
//! 1. `chunker` is `cdc1` (`chunker`).
//! 2. `hashes` and `sizes` have the same number of entries (`lengths`),
//!    at most `blocksChunksMax` (`chunks`).
//! 3. `size` is at least `blocksMinFile` (`small`).
//! 4. Every size is from 1 to MAX; every size but the last is at least
//!    MIN (`size`).
//! 5. The sizes add up to `size` (`total`); chunk `i` begins at the sum
//!    of the sizes before it, so the chunks are contiguous and cover the
//!    file.
//! 6. `hash` and every entry of `hashes` are hashes in the form of 1.5
//!    (`hash`).
//! 7. The same hash may appear more than once only with the same size
//!    (`size`).
//!
//! A manifest that breaks several rules gets one of their reasons;
//! which one is not fixed (21.5), so no caller may rely on it.
//!
//! Not here, because the wire form here is already typed: a value of the
//! wrong JSON type (a number among `hashes`, a string or a fraction in
//! `sizes`) or a field the contract does not name is 422 `invalid`, not
//! `manifest_invalid`, and `null` reads as missing (21.5, (k)). Those
//! are the HTTP crate's checks when it decodes into [`ManifestParts`]: a
//! missing or `null` string as empty (it then fails rule 1 or 6), a
//! missing or `null` number as 0. A client decoding the server's
//! manifest (21.8) ignores fields it does not know (0.3).
//!
//! A manifest the server gives out (21.8, step 0) must pass
//! [`Manifest::validate`] and also match the feed entry that announced
//! its etag (`size`, `hash`, `id`, `etag`); the engine checks the second
//! part. If either fails, the file is downloaded whole and nothing of
//! that manifest is used: no chunk is looked for or fetched by it, none
//! of its hashes or lengths goes into the local chunk index or serves
//! another file, it is not kept, and the manifest of that etag is not
//! asked for again. An entry whose `hash` is `null` gets no manifest
//! request at all. Keeping that state is the engine's job, not this
//! crate's.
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
///
/// The type takes any numbers; the contract's are far from the edges.
/// Whoever reads the hello refuses the feature when `blocksMinFile` or
/// `blocksChunksMax` is below 1 (with `min_file` 0 a manifest of an
/// empty file would pass; with `chunks_max` 0 no file of any content
/// would), and uses it only when
/// `blocksChunker` is `cdc1`, which is not part of this value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// `blocksMinFile`: files smaller than this have no manifest and go
    /// whole.
    pub min_file: u64,
    /// `blocksChunksMax`: the most chunks a manifest may hold.
    pub chunks_max: usize,
}

/// A manifest as the wire carries it (21.4), not yet checked.
///
/// Its lists have no bound of their own: [`Manifest::validate`] checks
/// the count before it allocates anything, but by then the lists exist.
/// The decoder that fills this value (the HTTP crate) caps the number of
/// entries at `blocksChunksMax` and, for a gzip body, the bytes it
/// inflates, before it builds them.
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
    /// # Errors
    ///
    /// A rule `parts` breaks, as a [`ManifestError`]. Where several are
    /// broken, which one is reported is not promised.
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
/// its order never reaches the answer: the index reported is the first
/// at fault in manifest order, the same on every run.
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
/// server gave downloads the file whole (21.8, step 0).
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
    /// [`Manifest::build`] can meet this (the wire form has no offsets),
    /// and only for a list that did not come from this crate's chunker:
    /// a fault of this engine, with no reason of the contract.
    NotContiguous {
        /// The chunk's index.
        index: usize,
    },
}

impl ManifestError {
    /// The reason of `manifest_invalid` that names the rule broken,
    /// exactly as 21.5 lists them (changelog (k)): `chunker`, `hash`,
    /// `lengths`, `chunks`, `size`, `total`, `small`. `None` for
    /// [`ManifestError::NotContiguous`], which is no rule of the wire
    /// form.
    ///
    /// For logs, and for the simulated server, which writes it in
    /// `details`. The client never sends it, and acts on a server's
    /// `manifest_invalid` by its code alone (21.5).
    #[must_use]
    pub fn reason(&self) -> Option<&'static str> {
        match self {
            Self::OtherChunker(_) => Some("chunker"),
            Self::BadHash { .. } => Some("hash"),
            Self::CountMismatch { .. } => Some("lengths"),
            Self::TooManyChunks { .. } => Some("chunks"),
            Self::ChunkSize { .. } | Self::HashTwoSizes { .. } => Some("size"),
            Self::SizeSum { .. } => Some("total"),
            Self::TooSmall { .. } => Some("small"),
            Self::NotContiguous { .. } => None,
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
