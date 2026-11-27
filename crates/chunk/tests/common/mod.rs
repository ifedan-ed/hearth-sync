//! Helpers the contract's vector tests share: reading the copied files,
//! the vectors' "manifest digest", and hashing.
//!
//! The two files in tests/data are byte-for-byte copies of
//! docs/sync-blocks/vectors.json and fuzz.json in the Hearth repository
//! at commit f821cf63 (contract changelog (h)); `check_copy` holds them
//! to the SHA-256 of `git show f821cf63:docs/sync-blocks/<name>`,
//! recorded in vectors.rs and fuzz.rs when they were copied. Their git blob ids there are
//! 613c3568207996e6d30547a2aad5a5a5625fd3b7 (vectors.json) and
//! a173fe0a692d78af1822fa0fe0e5cb6a721601ee (fuzz.json).

use std::path::PathBuf;

use hearth_sync_chunk::{Chunk, Sha256Hash};
use sha2::{Digest, Sha256};

/// Reads one of the copied files, after checking it is still the copy.
pub(crate) fn read_data(name: &str, sha256: &str) -> serde_json::Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name);
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(
        format!("{:x}", Sha256::digest(&bytes)),
        sha256,
        "{name} is no longer the contract's copy at f821cf63"
    );
    serde_json::from_slice(&bytes).unwrap()
}

/// SHA-256 of some bytes.
pub(crate) fn sha(data: &[u8]) -> Sha256Hash {
    Sha256Hash::from_bytes(Sha256::digest(data).into())
}

/// The vectors' `manifestDigest`: SHA-256 over, for each chunk in order,
/// its 32-byte hash then its length as 8 bytes little-endian.
pub(crate) fn manifest_digest(chunks: &[Chunk]) -> Sha256Hash {
    let mut hasher = Sha256::new();
    for chunk in chunks {
        hasher.update(chunk.hash.as_bytes());
        hasher.update(chunk.size.to_le_bytes());
    }
    Sha256Hash::from_bytes(hasher.finalize().into())
}

/// A JSON number as u64.
pub(crate) fn num(value: &serde_json::Value) -> u64 {
    value
        .as_u64()
        .unwrap_or_else(|| panic!("not a number: {value}"))
}

/// A JSON number as usize.
pub(crate) fn len(value: &serde_json::Value) -> usize {
    usize::try_from(num(value)).unwrap()
}

/// A JSON string.
pub(crate) fn text(value: &serde_json::Value) -> &str {
    value
        .as_str()
        .unwrap_or_else(|| panic!("not a string: {value}"))
}

/// Checks a cut file against one vector's or fuzz case's common fields:
/// `size`, `hash`, `lengths`, `manifestDigest`, and each chunk's offset.
pub(crate) fn assert_matches(
    name: &str,
    case: &serde_json::Value,
    file: &hearth_sync_chunk::ChunkedFile,
) {
    assert_eq!(file.size, num(&case["size"]), "{name}: size");
    assert_eq!(file.hash.to_string(), text(&case["hash"]), "{name}: hash");
    let sizes: Vec<u64> = file.chunks.iter().map(|c| c.size).collect();
    let lengths: Vec<u64> = case["lengths"]
        .as_array()
        .unwrap()
        .iter()
        .map(num)
        .collect();
    assert_eq!(sizes, lengths, "{name}: lengths");
    assert_eq!(
        manifest_digest(&file.chunks).to_string(),
        text(&case["manifestDigest"]),
        "{name}: manifestDigest"
    );
    let mut at = 0;
    for chunk in &file.chunks {
        assert_eq!(chunk.offset, at, "{name}: offsets");
        at += chunk.size;
    }
}
