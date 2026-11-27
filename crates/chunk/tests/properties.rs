//! Property tests of the chunker's invariants (src/lib.rs, 1 to 5) and of
//! the manifest built from its output, over generated inputs.
//!
//! Inputs are rows of parts: pseudo-random bytes (where cuts fall by
//! content), zeros and one repeated byte (no content cut, so MAX cuts),
//! and short repeated patterns. Lengths lean to the rule's edges: a few
//! bytes, around MIN, and up to past MAX.
//!
//! A failure is fixed at the root and its shrunk case kept as a named
//! regression test (AGENTS.md); proptest also records its seed in
//! tests/properties.proptest-regressions, beside this file.

use hearth_sync_chunk::cdc1::{BITS_LARGE, BITS_SMALL, GEAR, MAX, MIN, NORMAL, WINDOW};
use hearth_sync_chunk::{
    Chunk, ChunkedFile, Chunker, Cutter, Limits, Manifest, Sha256Hash, chunk_reader,
};
use proptest::prelude::*;
use sha2::{Digest, Sha256};
use std::io::{self, Read};

/// One part of a generated input.
#[derive(Debug, Clone)]
enum Part {
    /// Pseudo-random bytes from a seed.
    Random(usize, u64),
    /// Zero bytes.
    Zeros(usize),
    /// One byte value, repeated.
    Byte(usize, u8),
    /// A random pattern of `period` bytes, repeated.
    Repeat(usize, usize, u64),
}

/// `SplitMix64`: a small, fast generator of the random parts' bytes (the
/// bytes need only be varied, not secure).
fn random_bytes(n: usize, seed: u64) -> Vec<u8> {
    let mut state = seed;
    let mut out = Vec::with_capacity(n + 8);
    while out.len() < n {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        out.extend_from_slice(&(z ^ (z >> 31)).to_le_bytes());
    }
    out.truncate(n);
    out
}

/// The bytes of a generated input.
fn build(parts: &[Part]) -> Vec<u8> {
    let mut out = Vec::new();
    for part in parts {
        match *part {
            Part::Random(n, seed) => out.extend(random_bytes(n, seed)),
            Part::Zeros(n) => out.resize(out.len() + n, 0),
            Part::Byte(n, v) => out.resize(out.len() + n, v),
            Part::Repeat(n, period, seed) => {
                out.extend(random_bytes(period, seed).iter().copied().cycle().take(n));
            }
        }
    }
    out
}

/// A length on one of the rule's edges or between them.
fn length() -> impl Strategy<Value = usize> {
    prop_oneof![
        0usize..=4096,
        (MIN - WINDOW - 8)..=(MIN + 8),
        (MIN / 2)..=(2 * MIN),
        MIN..=(3 * MAX / 2),
    ]
}

fn part() -> impl Strategy<Value = Part> {
    prop_oneof![
        6 => (length(), any::<u64>()).prop_map(|(n, s)| Part::Random(n, s)),
        1 => length().prop_map(Part::Zeros),
        1 => (length(), any::<u8>()).prop_map(|(n, v)| Part::Byte(n, v)),
        1 => (length(), 1usize..=70_000, any::<u64>()).prop_map(|(n, p, s)| Part::Repeat(n, p, s)),
    ]
}

fn input() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(part(), 0..=3).prop_map(|parts| build(&parts))
}

/// The cut lengths, written a second time straight from 21.3's five
/// steps, as slowly and plainly as the text: the [`Cutter`] skips and
/// streams, this indexes the whole input.
fn reference_lengths(data: &[u8]) -> Vec<u64> {
    let n = data.len();
    let mut out = Vec::new();
    let mut start = 0;
    loop {
        let rest = n - start;
        if rest == 0 {
            break;
        }
        if rest <= MIN {
            out.push(rest);
            break;
        }
        let mut h: u64 = 0;
        let mut cut = rest;
        for pos in (start + MIN - 64)..n {
            h = (h << 1).wrapping_add(GEAR[usize::from(data[pos])]);
            let length = pos - start + 1;
            if length < MIN {
                continue;
            }
            if (length < NORMAL && h >> (64 - BITS_SMALL) == 0)
                || (length >= NORMAL && h >> (64 - BITS_LARGE) == 0)
                || length == MAX
            {
                cut = length;
                break;
            }
        }
        out.push(cut);
        start += cut;
    }
    out.into_iter().map(|l| u64::try_from(l).unwrap()).collect()
}

/// A reader that hands out its bytes in the given read sizes (cycled),
/// with an interruption before every third read.
struct Uneven<'a> {
    data: &'a [u8],
    sizes: Vec<usize>,
    reads: usize,
}

impl Read for Uneven<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reads += 1;
        if self.reads.is_multiple_of(3) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let want = self.sizes[self.reads % self.sizes.len()];
        let n = want.min(buf.len()).min(self.data.len());
        buf[..n].copy_from_slice(&self.data[..n]);
        self.data = &self.data[n..];
        Ok(n)
    }
}

/// SHA-256 of some bytes.
fn sha(data: &[u8]) -> Sha256Hash {
    Sha256Hash::from_bytes(Sha256::digest(data).into())
}

fn sizes(file: &ChunkedFile) -> Vec<u64> {
    file.chunks.iter().map(|c| c.size).collect()
}

/// The chunk at or after which every chunk of `a` from `skip_a` on
/// equals one of `b` from `skip_b` on, shifted by `shift` (sizes and
/// hashes equal, offsets moved).
fn same_after(a: &[Chunk], b: &[Chunk], shift: i128) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.size == y.size
                && x.hash == y.hash
                && i128::from(x.offset) + shift == i128::from(y.offset)
        })
}

proptest! {
    /// Invariant 1: the chunks do not depend on how the bytes are split
    /// into pieces or reads, interruptions included.
    #[test]
    fn independent_of_read_sizes(data in input(), pieces in prop::collection::vec(1usize..=300_000, 1..8)) {
        let whole = chunk_reader(&data[..]).unwrap();
        let mut chunker = Chunker::new();
        let mut rest = &data[..];
        let mut i = 0;
        while !rest.is_empty() {
            let n = pieces[i % pieces.len()].min(rest.len());
            chunker.update(&rest[..n]);
            rest = &rest[n..];
            i += 1;
        }
        prop_assert_eq!(&chunker.finish(), &whole);
        let uneven = Uneven { data: &data, sizes: pieces, reads: 0 };
        prop_assert_eq!(&chunk_reader(uneven).unwrap(), &whole);
        // The cutter alone, a byte at a time near the start, then in one
        // piece: the same cuts.
        let mut cutter = Cutter::new();
        let mut cuts = Vec::new();
        let mut at = 0;
        let mut since = 0;
        for byte in data.iter().take(4096) {
            at += 1;
            since += 1;
            if cutter.push(std::slice::from_ref(byte)).is_some() {
                cuts.push(since);
                since = 0;
            }
        }
        let mut tail = &data[at..];
        while let Some(n) = cutter.push(tail) {
            cuts.push(since + n);
            since = 0;
            tail = &tail[n..];
        }
        since += tail.len();
        if since > 0 {
            cuts.push(since);
        }
        let cuts: Vec<u64> = cuts.into_iter().map(|c| u64::try_from(c).unwrap()).collect();
        prop_assert_eq!(cuts, sizes(&whole));
    }

    /// Invariants 2 and 4: the chunks are contiguous, cover the input,
    /// and hash to their bytes; the whole hash is the input's.
    #[test]
    fn concatenation_is_the_input(data in input()) {
        let file = chunk_reader(&data[..]).unwrap();
        prop_assert_eq!(file.size, u64::try_from(data.len()).unwrap());
        prop_assert_eq!(file.hash, sha(&data));
        prop_assert_eq!(file.chunks.is_empty(), data.is_empty());
        let mut joined = Vec::with_capacity(data.len());
        let mut at = 0u64;
        for chunk in &file.chunks {
            prop_assert_eq!(chunk.offset, at);
            let start = usize::try_from(chunk.offset).unwrap();
            let end = start + usize::try_from(chunk.size).unwrap();
            prop_assert_eq!(chunk.hash, sha(&data[start..end]));
            joined.extend_from_slice(&data[start..end]);
            at += chunk.size;
        }
        prop_assert_eq!(joined, data);
    }

    /// Invariant 3, and the cuts themselves: every chunk is 1 to MAX
    /// bytes, all but the last at least MIN, and they fall exactly where
    /// the plain transcription of 21.3 puts them.
    #[test]
    fn cuts_obey_the_rule(data in input()) {
        let file = chunk_reader(&data[..]).unwrap();
        let lengths = sizes(&file);
        let min = u64::try_from(MIN).unwrap();
        let max = u64::try_from(MAX).unwrap();
        for (i, &l) in lengths.iter().enumerate() {
            prop_assert!(l >= 1 && l <= max, "chunk {} of {}", i, l);
            if i + 1 < lengths.len() {
                prop_assert!(l >= min, "chunk {} of {} is not the last", i, l);
            }
        }
        prop_assert_eq!(lengths, reference_lengths(&data));
    }

    /// An edit changes only the chunks near it. What holds for every
    /// input: every chunk that ends by a cut at or before the edit is
    /// kept, at the same place; and from the first cut both versions
    /// share after the edit, every chunk is kept (moved by what the edit
    /// added or removed), since no state passes a cut. The vectors show
    /// how near "near" is on real content (21.3: 26 of 28 kept).
    #[test]
    fn an_edit_changes_only_nearby_chunks(
        data in input(),
        at in any::<prop::sample::Index>(),
        kind in 0u8..3,
        edit in prop::collection::vec(any::<u8>(), 1..=4096),
    ) {
        let p = at.index(data.len() + 1);
        let (edited, removed) = match kind {
            // Overwrite (as far as the input goes).
            0 => {
                let k = edit.len().min(data.len() - p);
                let mut e = data.clone();
                e[p..p + k].copy_from_slice(&edit[..k]);
                (e, k)
            }
            // Insert.
            1 => ([&data[..p], &edit[..], &data[p..]].concat(), 0),
            // Delete.
            _ => {
                let k = edit.len().min(data.len() - p);
                ([&data[..p], &data[p + k..]].concat(), k)
            }
        };
        let added = if kind == 0 { removed } else if kind == 1 { edit.len() } else { 0 };
        let a = chunk_reader(&data[..]).unwrap().chunks;
        let b = chunk_reader(&edited[..]).unwrap().chunks;
        let p64 = u64::try_from(p).unwrap();

        // Before the edit: every chunk but the last (whose end may be the
        // input's end, not a cut) that ends at or before p.
        let kept = a.iter().take(a.len().saturating_sub(1)).take_while(|c| c.offset + c.size <= p64).count();
        prop_assert!(b.len() >= kept);
        prop_assert_eq!(&a[..kept], &b[..kept]);

        // After it: the first cut at or past the edit's end in both.
        let end_a = p64 + u64::try_from(removed).unwrap();
        let end_b = p64 + u64::try_from(added).unwrap();
        let shift = i128::from(end_b) - i128::from(end_a);
        let mut resync = None;
        for (i, c) in a.iter().enumerate() {
            let cut = c.offset + c.size;
            if cut < end_a {
                continue;
            }
            let moved = i128::from(cut) + shift;
            if let Some(j) = b.iter().position(|d| i128::from(d.offset + d.size) == moved) {
                resync = Some((i, j));
                break;
            }
        }
        if let Some((i, j)) = resync {
            prop_assert!(same_after(&a[i + 1..], &b[j + 1..], shift));
        }
    }

    /// The manifest of every cut file is valid, and its wire form
    /// validates back to the same manifest.
    #[test]
    fn built_manifests_validate(data in input()) {
        let limits = Limits { min_file: 0, chunks_max: 100_000 };
        let file = chunk_reader(&data[..]).unwrap();
        let manifest = Manifest::build(file.clone(), limits).unwrap();
        prop_assert_eq!(manifest.chunks(), &file.chunks[..]);
        let parts = manifest.to_parts();
        prop_assert_eq!(&Manifest::validate(&parts, limits).unwrap(), &manifest);
        prop_assert_eq!(Manifest::validate(&parts, limits).unwrap().to_parts(), parts);
    }
}
