//! The contract's cross-check set (docs/sync-blocks/fuzz.json at
//! f821cf63, copied to tests/data): 70 inputs described by recipes, and
//! the cuts the reference makes of them. The chunker must make the same.

mod common;

use common::{assert_matches, len, num, read_data, sha, text};
use hearth_sync_chunk::cdc1::NAME;
use hearth_sync_chunk::chunk_reader;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// SHA-256 of `git show f821cf63:docs/sync-blocks/fuzz.json`, recorded
/// when it was copied.
const FUZZ_SHA256: &str = "fb32de5ddea0b54cff8f94af24de2655ec9628b3403439c453e94c493ba4e3c8";

/// The bytes of one part of a recipe (cdc1.py `fuzz_part`):
///
/// - `["stream", n, s]`: n bytes of SHA-256(`hearth cdc1 fuzz` + s as 8
///   bytes little-endian + k as 8 bytes little-endian), k = 0, 1, ...
/// - `["zeros", n]`: n zero bytes.
/// - `["byte", n, v]`: n bytes of value v.
/// - `["repeat", n, period, s]`: the first `period` bytes of
///   `["stream", period, s]`, repeated to n bytes.
/// - `["hex", n, digits]`: the n bytes the hexadecimal digits write.
///   The reference decodes the digits and does not look at n; here n
///   must equal their length, so a recipe that says otherwise fails
///   loudly instead of giving other bytes than it claims.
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
        let mut data = Vec::new();
        for p in case["parts"].as_array().unwrap() {
            let p = p.as_array().unwrap();
            if text(&p[0]) == "hex" {
                hex_parts += 1;
            }
            data.extend(part(p));
        }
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
