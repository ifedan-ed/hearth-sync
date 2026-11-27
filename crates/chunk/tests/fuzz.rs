//! The contract's cross-check set (docs/sync-blocks/fuzz.json at
//! ec0b0e5a, copied to tests/data): 70 inputs described by recipes, and
//! the cuts the reference makes of them. The chunker must make the same.

mod common;

use common::{assert_matches, len, num, read_data, sha, text};
use hearth_sync_chunk::cdc1::{MAX, NAME};
use hearth_sync_chunk::{Chunker, Cutter, chunk_reader};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// SHA-256 of `git show ec0b0e5a:docs/sync-blocks/fuzz.json`, recorded
/// when it was copied (changelog (k) changed its `about` text only).
const FUZZ_SHA256: &str = "e8a57e5688c4278e69f316b2ee3ee9e7a3597f97d73ff4b80be423f245ca41a6";

/// The bytes of one part of a recipe (cdc1.py `fuzz_part`):
///
/// - `["stream", n, s]`: n bytes of SHA-256(`hearth cdc1 fuzz` + s as 8
///   bytes little-endian + k as 8 bytes little-endian), k = 0, 1, ...
/// - `["zeros", n]`: n zero bytes.
/// - `["byte", n, v]`: n bytes of value v.
/// - `["repeat", n, period, s]`: the first `period` bytes of
///   `["stream", period, s]`, repeated to n bytes.
/// - `["hex", n, digits]`: the n bytes the 2n hexadecimal digits write;
///   n must equal the number of bytes the digits give, or the recipe is
///   wrong (changelog (k); cdc1.py refuses such a part too).
fn part(p: &[Value]) -> Vec<u8> {
    let n = len(&p[1]);
    match text(&p[0]) {
        "stream" => stream(n, num(&p[2])),
        "zeros" => vec![0; n],
        "byte" => vec![u8::try_from(num(&p[2])).unwrap(); n],
        "repeat" => {
            let unit = stream(len(&p[2]), num(&p[3]));
            unit.iter().copied().cycle().take(n).collect()
        }
        "hex" => {
            let digits = text(&p[2]).as_bytes();
            assert_eq!(digits.len() % 2, 0, "hex digits in pairs");
            let bytes: Vec<u8> = digits
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| {
                    u8::from_str_radix(std::str::from_utf8(pair.as_slice()).unwrap(), 16).unwrap()
                })
                .collect();
            assert_eq!(bytes.len(), n, "a hex part's n is its length");
            bytes
        }
        other => panic!("a recipe part this test does not know: {other}"),
    }
}

/// The fuzz stream for seed `s`.
fn stream(n: usize, s: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(n + 32);
    let mut k: u64 = 0;
    while out.len() < n {
        let mut hasher = Sha256::new();
        hasher.update(b"hearth cdc1 fuzz");
        hasher.update(s.to_le_bytes());
        hasher.update(k.to_le_bytes());
        out.extend_from_slice(&hasher.finalize());
        k += 1;
    }
    out.truncate(n);
    out
}

/// A case's bytes, built from its recipe.
fn recipe_bytes(case: &Value) -> Vec<u8> {
    let mut data = Vec::new();
    for p in case["parts"].as_array().unwrap() {
        data.extend(part(p.as_array().unwrap()));
    }
    data
}

/// The cut lengths a bare [`Cutter`] finds when fed one byte at a time.
fn cut_byte_at_a_time(data: &[u8]) -> Vec<u64> {
    let mut cutter = Cutter::new();
    let mut lengths = Vec::new();
    // Bytes fed since the last cut.
    let mut since: u64 = 0;
    for byte in data {
        since += 1;
        if cutter.push(std::slice::from_ref(byte)).is_some() {
            lengths.push(since);
            since = 0;
        }
    }
    assert_eq!(since, u64::try_from(cutter.pending()).unwrap());
    if since > 0 {
        lengths.push(since);
    }
    lengths
}

/// A [`Chunker`] fed in pieces of 1, 2, ... 7 bytes, over and over.
fn chunk_in_tiny_pieces(data: &[u8]) -> hearth_sync_chunk::ChunkedFile {
    let mut chunker = Chunker::new();
    let mut rest = data;
    let mut piece = 0;
    while !rest.is_empty() {
        let n = (piece % 7 + 1).min(rest.len());
        chunker.update(&rest[..n]);
        rest = &rest[n..];
        piece += 1;
    }
    chunker.finish()
}

/// The cutter's four phases end at `HASH_START`, `MIN - 1`, `NORMAL - 1` and
/// `MAX`; a piece that ends exactly on one of them is where a fault in
/// working out a phase's length would show. The six edge cases (cuts at
/// MIN, NORMAL - 1, NORMAL and MAX - 1, and none at MIN - 1) and a run
/// of zeros (cuts at MAX only, 21.3's table) are cut a byte at a time by
/// a bare cutter and in pieces of 1 to 7 bytes by the chunker: every
/// boundary is then met at the end of a piece.
#[test]
fn edges_in_tiny_pieces() {
    let f = read_data("fuzz.json", FUZZ_SHA256);
    let cases = f["cases"].as_array().unwrap();
    for case in &cases[64..70] {
        let name = text(&case["name"]);
        let data = recipe_bytes(case);
        let lengths: Vec<u64> = case["lengths"]
            .as_array()
            .unwrap()
            .iter()
            .map(num)
            .collect();
        assert_eq!(cut_byte_at_a_time(&data), lengths, "{name}: byte at a time");
        assert_matches(name, case, &chunk_in_tiny_pieces(&data));
    }
    let max = u64::try_from(MAX).unwrap();
    let zeros = vec![0u8; 20 * 1024 * 1024];
    let lengths = [max, max, 4 * 1024 * 1024];
    assert_eq!(cut_byte_at_a_time(&zeros), lengths, "zeros-20m");
    let file = chunk_in_tiny_pieces(&zeros);
    assert_eq!(file, chunk_reader(&zeros[..]).unwrap(), "zeros-20m");
    let sizes: Vec<u64> = file.chunks.iter().map(|c| c.size).collect();
    assert_eq!(sizes, lengths, "zeros-20m");
}

/// Every case: its bytes from the recipe, then size, whole hash, every
/// length and the manifest digest as the reference made them.
#[test]
fn every_fuzz_case() {
    let f = read_data("fuzz.json", FUZZ_SHA256);
    assert_eq!(text(&f["chunker"]), NAME);
    let cases = f["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 70);
    let mut hex_parts = 0;
    for (i, case) in cases.iter().enumerate() {
        let name = text(&case["name"]);
        assert_eq!(name, format!("fuzz-{i:02}"));
        for p in case["parts"].as_array().unwrap() {
            if text(&p[0]) == "hex" {
                hex_parts += 1;
            }
        }
        let data = recipe_bytes(case);
        assert_eq!(data.len(), len(&case["size"]), "{name}: recipe size");
        assert_eq!(
            sha(&data).to_string(),
            text(&case["hash"]),
            "{name}: recipe bytes"
        );
        let file = chunk_reader(&data[..]).unwrap();
        assert_matches(name, case, &file);
    }
    // The last six cases sit on the rule's edges by a window given in
    // hex; all six were run.
    assert_eq!(hex_parts, 6);
}
