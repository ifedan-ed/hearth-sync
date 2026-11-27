//! The manifest's rules (sync-api.md 21.4, limits of 21.2), one test per
//! rule: a valid manifest, then the same with exactly one rule broken.

use hearth_sync_chunk::cdc1::{MAX, MIN};
use hearth_sync_chunk::{
    Chunk, ChunkedFile, Limits, Manifest, ManifestError, ManifestParts, Sha256Hash,
};

/// The contract's limits (21.2).
const LIMITS: Limits = Limits {
    min_file: 8_388_609,
    chunks_max: 100_000,
};

fn min() -> u64 {
    u64::try_from(MIN).unwrap()
}

fn max() -> u64 {
    u64::try_from(MAX).unwrap()
}

/// A hash in the contract's text form whose 32 bytes are all `b`.
fn hash(b: u8) -> String {
    Sha256Hash::from_bytes([b; 32]).to_string()
}

/// A valid manifest: chunks of MAX, MIN, MIN, then 1 byte, the two of
/// MIN with the same hash (allowed: same hash, same size).
fn valid() -> ManifestParts {
    let sizes = vec![max(), min(), min(), 1];
    ManifestParts {
        chunker: "cdc1".into(),
        size: sizes.iter().sum(),
        hash: hash(0xaa),
        hashes: vec![hash(1), hash(2), hash(2), hash(3)],
        sizes,
    }
}

fn reason(parts: &ManifestParts) -> Option<&'static str> {
    Manifest::validate(parts, LIMITS).unwrap_err().reason()
}

#[test]
fn a_valid_manifest() {
    let parts = valid();
    let m = Manifest::validate(&parts, LIMITS).unwrap();
    assert_eq!(m.size(), parts.size);
    assert_eq!(m.hash().to_string(), parts.hash);
    let offsets: Vec<u64> = m.chunks().iter().map(|c| c.offset).collect();
    assert_eq!(offsets, [0, max(), max() + min(), max() + 2 * min()]);
    assert_eq!(m.to_parts(), parts);
}

/// Rule 1: another chunker.
#[test]
fn another_chunker() {
    let mut p = valid();
    p.chunker = "cdc2".into();
    assert_eq!(
        Manifest::validate(&p, LIMITS),
        Err(ManifestError::OtherChunker("cdc2".into()))
    );
}

/// Rule 2: as many hashes as sizes.
#[test]
fn counts_differ() {
    let mut p = valid();
    p.hashes.pop();
    assert_eq!(
        Manifest::validate(&p, LIMITS),
        Err(ManifestError::CountMismatch {
            hashes: 3,
            sizes: 4
        })
    );
}

/// Rule 2: at most `blocksChunksMax` chunks, the limit itself allowed.
#[test]
fn too_many_chunks() {
    let p = valid();
    let at = Limits {
        chunks_max: 4,
        ..LIMITS
    };
    assert!(Manifest::validate(&p, at).is_ok());
    let below = Limits {
        chunks_max: 3,
        ..LIMITS
    };
    assert_eq!(
        Manifest::validate(&p, below),
        Err(ManifestError::TooManyChunks { count: 4, max: 3 })
    );
}

/// Rule 3: `blocksMinFile` itself is allowed, a byte less is not.
#[test]
fn too_small() {
    let mut p = valid();
    p.sizes = vec![max(), 1];
    p.hashes.truncate(2);
    p.size = max() + 1;
    assert_eq!(p.size, LIMITS.min_file);
    assert!(Manifest::validate(&p, LIMITS).is_ok());
    p.sizes = vec![max()];
    p.hashes.truncate(1);
    p.size = max();
    assert_eq!(reason(&p), Some("small"));
}

/// Rule 4: no chunk of 0 bytes or above MAX; none but the last below MIN.
#[test]
fn chunk_sizes() {
    let cases = [
        // (sizes, the index at fault, its size)
        (vec![max(), min() - 1, min(), 1], 1, min() - 1),
        (vec![max(), min(), min(), 0], 3, 0),
        (vec![max() + 1, min(), min(), 1], 0, max() + 1),
        (vec![max(), min(), min(), max() + 1], 3, max() + 1),
    ];
    for (sizes, index, size) in cases {
        let mut p = valid();
        p.size = sizes.iter().sum();
        p.sizes = sizes;
        assert_eq!(
            Manifest::validate(&p, LIMITS),
            Err(ManifestError::ChunkSize { index, size }),
            "{index} {size}"
        );
    }
    // The last may be short; MIN and MAX themselves are allowed anywhere.
    let mut p = valid();
    p.sizes = vec![min(), max(), max()];
    p.hashes = vec![hash(1), hash(2), hash(2)];
    p.size = p.sizes.iter().sum();
    assert!(Manifest::validate(&p, LIMITS).is_ok());
}

/// Rule 5: the sizes add up to `size`, neither more nor less.
#[test]
fn sizes_do_not_add_up() {
    for wrong in [valid().size + 1, valid().size - 1] {
        let mut p = valid();
        p.size = wrong;
        assert_eq!(
            Manifest::validate(&p, LIMITS),
            Err(ManifestError::SizeSum {
                sum: u128::from(valid().size),
                size: wrong
            })
        );
    }
}

/// Rule 6: the file's hash and each chunk's in the form of 1.5.
#[test]
fn hash_forms() {
    let mut p = valid();
    p.hash = p.hash.to_uppercase();
    assert_eq!(
        Manifest::validate(&p, LIMITS),
        Err(ManifestError::BadHash { index: None })
    );
    let mut p = valid();
    p.hashes[2] = "sha256:00".into();
    assert_eq!(
        Manifest::validate(&p, LIMITS),
        Err(ManifestError::BadHash { index: Some(2) })
    );
}

/// Rule 7 (changelog (h)): one hash with two sizes is invalid, wherever
/// the second appears; the first index at fault is named.
#[test]
fn one_hash_two_sizes() {
    let mut p = valid();
    p.hashes[3] = hash(1);
    let err = Manifest::validate(&p, LIMITS).unwrap_err();
    assert_eq!(
        err,
        ManifestError::HashTwoSizes {
            index: 3,
            hash: Sha256Hash::from_bytes([1; 32]),
            first: max(),
            size: 1
        }
    );
    assert_eq!(err.reason(), Some("size"));
}

/// A manifest that breaks several rules is refused with the reason of
/// one of them; which one is not fixed (21.5, (k)).
#[test]
fn several_rules_broken() {
    let mut p = valid();
    p.chunker = "x".into();
    p.hashes.pop();
    p.hash = "nonsense".into();
    let got = reason(&p).unwrap();
    assert!(["chunker", "lengths", "hash"].contains(&got), "{got}");
}

/// Every error has the reason 21.5 lists for its rule (changelog (k)),
/// and only the build-only fault has none.
#[test]
fn reasons_are_the_contracts() {
    let h = Sha256Hash::from_bytes([0; 32]);
    let cases = [
        (ManifestError::OtherChunker("x".into()), Some("chunker")),
        (ManifestError::BadHash { index: None }, Some("hash")),
        (
            ManifestError::CountMismatch {
                hashes: 1,
                sizes: 2,
            },
            Some("lengths"),
        ),
        (
            ManifestError::TooManyChunks { count: 2, max: 1 },
            Some("chunks"),
        ),
        (ManifestError::ChunkSize { index: 0, size: 0 }, Some("size")),
        (
            ManifestError::HashTwoSizes {
                index: 1,
                hash: h,
                first: 1,
                size: 2,
            },
            Some("size"),
        ),
        (ManifestError::SizeSum { sum: 1, size: 2 }, Some("total")),
        (
            ManifestError::TooSmall {
                size: 1,
                min_file: 2,
            },
            Some("small"),
        ),
        (ManifestError::NotContiguous { index: 1 }, None),
    ];
    for (err, reason) in cases {
        assert_eq!(err.reason(), reason, "{err}");
    }
}

/// Building from this engine's own cut: limits apply, and a list that
/// did not come from the chunker (a gap) is refused.
#[test]
fn build_checks_the_same_rules() {
    let chunks = vec![
        Chunk {
            offset: 0,
            size: max(),
            hash: Sha256Hash::from_bytes([1; 32]),
        },
        Chunk {
            offset: max(),
            size: 1,
            hash: Sha256Hash::from_bytes([2; 32]),
        },
    ];
    let file = ChunkedFile {
        size: max() + 1,
        hash: Sha256Hash::from_bytes([9; 32]),
        chunks,
    };
    let m = Manifest::build(file.clone(), LIMITS).unwrap();
    assert_eq!(Manifest::validate(&m.to_parts(), LIMITS).unwrap(), m);

    let small = Limits {
        min_file: max() + 2,
        ..LIMITS
    };
    assert_eq!(
        Manifest::build(file.clone(), small).unwrap_err().reason(),
        Some("small")
    );
    let few = Limits {
        chunks_max: 1,
        ..LIMITS
    };
    assert_eq!(
        Manifest::build(file.clone(), few).unwrap_err().reason(),
        Some("chunks")
    );

    let mut gap = file;
    gap.chunks[1].offset += 1;
    assert_eq!(
        Manifest::build(gap, LIMITS),
        Err(ManifestError::NotContiguous { index: 1 })
    );
}

/// Every error says in a sentence where the manifest is wrong.
#[test]
fn errors_read_well() {
    let mut p = valid();
    p.hashes[3] = hash(1);
    let err = Manifest::validate(&p, LIMITS).unwrap_err();
    assert!(err.to_string().contains("chunk 3"), "{err}");
}
