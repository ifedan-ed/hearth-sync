//! The contract's vectors (docs/sync-blocks/vectors.json at ec0b0e5a,
//! copied to tests/data): the chunker is right when it reproduces every
//! one (sync-api.md 21.3).

mod common;

use std::collections::HashSet;

use common::{assert_matches, len, num, read_data, sha, text};
use hearth_sync_chunk::cdc1::{BITS_LARGE, BITS_SMALL, GEAR, MAX, MIN, NAME, NORMAL, WINDOW};
use hearth_sync_chunk::{ChunkedFile, Chunker, Sha256Hash, chunk_reader};
use sha2::{Digest, Sha256};

const MIB: usize = 1024 * 1024;

/// SHA-256 of `git show ec0b0e5a:docs/sync-blocks/vectors.json`,
/// recorded when it was copied.
const VECTORS_SHA256: &str = "211ad26d2e99f8ed0570efb014ce3e5f2d2b82560b43ad74bc90a2e3a7bc6169";

/// A JSON array of numbers (the vectors' `lengths`).
fn nums(value: &serde_json::Value) -> Vec<u64> {
    value.as_array().unwrap().iter().map(num).collect()
}

/// The test stream of 21.3: SHA-256 of `hearth cdc1 test` followed by
/// `k` as 8 bytes little-endian, for k = 0, 1, 2, ..., joined and cut to
/// `n` bytes.
fn stream(n: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(n + 32);
    let mut k: u64 = 0;
    while out.len() < n {
        let mut hasher = Sha256::new();
        hasher.update(b"hearth cdc1 test");
        hasher.update(k.to_le_bytes());
        out.extend_from_slice(&hasher.finalize());
        k += 1;
    }
    out.truncate(n);
    out
}

/// The first MiB of the stream, each byte XOR 0xff: the "changed bytes"
/// of the vectors `overwrite-middle` and `insert-quarter`.
fn changed(t: &[u8]) -> Vec<u8> {
    t[..MIB].iter().map(|b| b ^ 0xff).collect()
}

/// Each vector's input, built as its `input` text says (cdc1.py `main`).
fn input(name: &str, t: &[u8]) -> Vec<u8> {
    match name {
        "stream-64m" => t.to_vec(),
        "empty" => Vec::new(),
        "one-byte" => t[..1].to_vec(),
        "at-min" => t[..MIN].to_vec(),
        "min-plus-one" => t[..=MIN].to_vec(),
        // The first chunk of stream-64m, and one byte more; 21.3's table
        // gives that length, 3019700, and the test below holds it.
        "first-chunk-exact" => t[..3_019_700].to_vec(),
        "first-chunk-plus-one" => t[..=3_019_700].to_vec(),
        "zeros-20m" => vec![0; 20 * MIB],
        "overwrite-middle" => [&t[..32 * MIB], &changed(t), &t[33 * MIB..]].concat(),
        "insert-quarter" => [&t[..16 * MIB], &changed(t), &t[16 * MIB..]].concat(),
        "remove-start" => t[1000..].to_vec(),
        other => panic!("a vector this test does not know: {other}"),
    }
}

/// Cuts `data` in pieces of an odd size, so the vectors are also met
/// when bytes arrive in pieces that are not the reader's.
fn cut_in_pieces(data: &[u8], piece: usize) -> ChunkedFile {
    let mut chunker = Chunker::new();
    for part in data.chunks(piece) {
        chunker.update(part);
    }
    chunker.finish()
}

#[test]
fn parameters_and_gear_table() {
    let v = read_data("vectors.json", VECTORS_SHA256);
    assert_eq!(text(&v["chunker"]), NAME);
    let p = &v["parameters"];
    assert_eq!(len(&p["min"]), MIN);
    assert_eq!(len(&p["normal"]), NORMAL);
    assert_eq!(len(&p["max"]), MAX);
    assert_eq!(u32::try_from(len(&p["bitsSmall"])).unwrap(), BITS_SMALL);
    assert_eq!(u32::try_from(len(&p["bitsLarge"])).unwrap(), BITS_LARGE);
    assert_eq!(len(&p["window"]), WINDOW);
    let g = &v["gear"];
    for (key, index) in [("0", 0), ("1", 1), ("255", 255)] {
        assert_eq!(
            format!("{:016x}", GEAR[index]),
            text(&g[key]),
            "GEAR[{index}]"
        );
    }
    let table: Vec<u8> = GEAR.iter().flat_map(|e| e.to_be_bytes()).collect();
    assert_eq!(
        format!("{:x}", Sha256::digest(&table)),
        text(&g["tableSha256"])
    );
}

/// Every vector: size, whole hash, chunk count, every length, the
/// manifest digest, the first and last chunk's hash, and the chunks in
/// common with stream-64m; once through the reader, once in pieces.
#[test]
fn every_vector() {
    let v = read_data("vectors.json", VECTORS_SHA256);
    let t = stream(64 * MIB);
    let base = chunk_reader(&t[..]).unwrap();
    let base_hashes: HashSet<Sha256Hash> = base.chunks.iter().map(|c| c.hash).collect();
    let vectors = v["vectors"].as_array().unwrap();
    assert_eq!(vectors.len(), 11);
    for case in vectors {
        let name = text(&case["name"]);
        let data = input(name, &t);
        let file = chunk_reader(&data[..]).unwrap();
        assert_matches(name, case, &file);
        assert_eq!(file.chunks.len(), len(&case["chunks"]), "{name}: chunks");
        assert_eq!(file, cut_in_pieces(&data, 65_537), "{name}: in pieces");
        assert_eq!(file.hash, sha(&data), "{name}: whole hash");
        if let (Some(first), Some(last)) = (file.chunks.first(), file.chunks.last()) {
            assert_eq!(
                first.hash.to_string(),
                text(&case["firstChunk"]),
                "{name}: firstChunk"
            );
            assert_eq!(
                last.hash.to_string(),
                text(&case["lastChunk"]),
                "{name}: lastChunk"
            );
        } else {
            assert!(case.get("firstChunk").is_none(), "{name}");
        }
        if let Some(also) = case.get("chunksAlsoIn") {
            let hashes: HashSet<Sha256Hash> = file.chunks.iter().map(|c| c.hash).collect();
            assert_eq!(
                hashes.intersection(&base_hashes).count(),
                len(&also["stream-64m"]),
                "{name}: chunks also in stream-64m"
            );
        }
    }
}

/// The table in 21.3's text says what the vectors say: the text and the
/// file cannot drift apart unseen.
#[test]
fn the_texts_table() {
    let v = read_data("vectors.json", VECTORS_SHA256);
    let by_name = |name: &str| {
        v["vectors"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| text(&c["name"]) == name)
            .unwrap_or_else(|| panic!("{name}"))
            .clone()
    };
    let lengths = |name: &str| nums(&by_name(name)["lengths"]);
    assert_eq!(lengths("empty"), Vec::<u64>::new());
    assert_eq!(lengths("at-min"), [524_288]);
    assert_eq!(lengths("min-plus-one"), [524_289]);
    assert_eq!(lengths("stream-64m").len(), 28);
    assert_eq!(lengths("stream-64m")[0], 3_019_700);
    assert_eq!(
        text(&by_name("first-chunk-plus-one")["input"]),
        "stream(3019701)"
    );
    assert_eq!(lengths("first-chunk-plus-one"), [3_019_700, 1]);
    assert_eq!(lengths("zeros-20m"), [8_388_608, 8_388_608, 4_194_304]);
    for (name, chunks, common) in [
        ("overwrite-middle", 28, 26),
        ("insert-quarter", 29, 26),
        ("remove-start", 28, 27),
    ] {
        let case = by_name(name);
        assert_eq!(nums(&case["lengths"]).len(), chunks, "{name}");
        assert_eq!(len(&case["chunksAlsoIn"]["stream-64m"]), common, "{name}");
    }
}
