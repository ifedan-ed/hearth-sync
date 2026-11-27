//! The chunker `cdc1`: where a file is cut (docs/sync-api.md 21.3,
//! normative).
//!
//! Content-defined chunking with a gear hash and normalised chunking,
//! after `FastCDC`, written out from the contract's text, not taken from a
//! library (libraries differ in masks, tables and where they start
//! hashing, and the server must cut at the same bytes).
//!
//! The rule, as 21.3 states it, for the chunk that starts at `start` of
//! a file of `n` bytes, `rest = n - start`:
//!
//! 1. `rest` is 0: no more chunks.
//! 2. `rest <= MIN`: the chunk is the rest.
//! 3. Otherwise `h = 0`, and the bytes from `start + MIN - 64` on are fed
//!    one at a time, `h = (h << 1) + GEAR[byte]` modulo 2^64. After the
//!    byte that makes the chunk `length` bytes long, from `length = MIN`,
//!    the chunk ends if the top `BITS_SMALL` bits of `h` are zero and
//!    `length < NORMAL`, or the top `BITS_LARGE` bits are zero and
//!    `length >= NORMAL`, or `length == MAX`.
//! 4. The file ends first: the chunk is the rest.
//!
//! The [`Cutter`] runs that rule over a stream without knowing `n`. It
//! tests for a cut from `length = MIN` on and ends the last chunk where
//! the input ends. That is the same rule: when `rest <= MIN` the stream
//! ends at or before the first place a cut may fall, and a cut found
//! exactly where the stream ends gives the same chunk as "the rest".
//!
//! Invariants of a [`Cutter`]:
//!
//! - Between calls, `length` is the number of bytes of the current chunk
//!   fed so far, `0 <= length < MAX` (a chunk that reaches `MAX` is cut
//!   in the same call), and `h` is the fingerprint of the bytes of the
//!   current chunk from offset `HASH_START` on (0 before that offset).
//! - A cut resets both to 0: nothing is carried from one chunk to the
//!   next, so a cut depends only on the 64 bytes before it and the length
//!   since the last cut.
//! - Its answers depend on the bytes alone, never on how they are split
//!   between calls.

use std::sync::LazyLock;

use sha2::{Digest, Sha256};

/// No chunk is shorter, except a file's last (512 KiB).
pub const MIN: usize = 524_288;
/// Before this length a cut is harder, from it on easier (2 MiB).
pub const NORMAL: usize = 2_097_152;
/// No chunk is longer (8 MiB).
pub const MAX: usize = 8_388_608;
/// Zero top bits of the fingerprint needed for a cut below [`NORMAL`].
pub const BITS_SMALL: u32 = 23;
/// Zero top bits of the fingerprint needed for a cut from [`NORMAL`] on.
pub const BITS_LARGE: u32 = 19;
/// The number of bytes the fingerprint depends on.
pub const WINDOW: usize = 64;
/// The name of this chunker in discovery (`blocksChunker`) and in every
/// manifest (`chunker`). Another choice of constants or table is another
/// name; `cdc1` never changes meaning (21.3).
pub const NAME: &str = "cdc1";

/// The offset within a chunk where the fingerprint starts: [`WINDOW`]
/// bytes before the first place a cut may fall, so that at `MIN` it is
/// the fingerprint of exactly the 64 bytes before.
const HASH_START: usize = MIN - WINDOW;

/// The bits of the fingerprint that must be zero for a cut below
/// [`NORMAL`]: its top [`BITS_SMALL`].
const MASK_SMALL: u64 = !(u64::MAX >> BITS_SMALL);
/// The bits that must be zero for a cut from [`NORMAL`] on: the top
/// [`BITS_LARGE`].
const MASK_LARGE: u64 = !(u64::MAX >> BITS_LARGE);

/// The text whose SHA-256, followed by the byte `b`, gives `GEAR[b]`.
const GEAR_SEED: &[u8; 16] = b"hearth cdc1 gear";

/// The gear table: entry `b` is the first 8 bytes, read big-endian, of
/// SHA-256 of `hearth cdc1 gear` followed by the single byte `b` (21.3).
///
/// Derived at first use rather than written out as 256 literals, so the
/// source states the rule the contract states and nothing can be copied
/// wrong; the vectors' `tableSha256` checks the result.
pub static GEAR: LazyLock<[u64; 256]> = LazyLock::new(|| {
    let mut table = [0u64; 256];
    for (b, entry) in (0..=u8::MAX).zip(table.iter_mut()) {
        let mut hasher = Sha256::new();
        hasher.update(GEAR_SEED);
        hasher.update([b]);
        let digest = hasher.finalize();
        let mut first = [0u8; 8];
        first.copy_from_slice(&digest[..8]);
        *entry = u64::from_be_bytes(first);
    }
    table
});

/// Finds the cut points of a stream of bytes, by the rule of 21.3.
///
/// Feed it the file's bytes in order, in pieces of any size, with
/// [`Cutter::push`]. It keeps two words of state and no bytes. It does
/// not hash chunks; [`crate::Chunker`] does that around it.
#[derive(Debug, Clone, Default)]
pub struct Cutter {
    /// Bytes of the current chunk fed so far.
    length: usize,
    /// The gear fingerprint of the current chunk's bytes from
    /// `HASH_START` on.
    h: u64,
}

impl Cutter {
    /// A cutter at the start of a file.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds the next bytes of the file.
    ///
    /// Returns `Some(n)` when the current chunk ends after the first `n`
    /// bytes of `data` (`1 <= n <= data.len()`); the cutter is then at
    /// the start of the next chunk, and the caller feeds `&data[n..]`
    /// next. Returns `None` when all of `data` belongs to the current
    /// chunk. At the end of the file, the bytes fed since the last cut
    /// ([`Cutter::pending`]), if any, are the last chunk.
    ///
    /// The bytes go through four phases, each its own short loop, by the
    /// length the chunk has after the byte: up to `HASH_START`, skipped;
    /// up to `MIN - 1`, fingerprinted only; `MIN` to `NORMAL - 1`, tested
    /// against the strict mask; `NORMAL` to `MAX`, against the loose one,
    /// with a cut at `MAX` whatever the fingerprint. One loop testing the
    /// length at every byte is plainer but missed the plan's budget
    /// (docs/performance.md, 2026-11-27); the property test
    /// `cuts_obey_the_rule` holds this form to a plain transcription of
    /// 21.3.
    pub fn push(&mut self, data: &[u8]) -> Option<usize> {
        let gear: &[u64; 256] = &GEAR;
        // `<<` drops the bit shifted out; the add wraps modulo 2^64.
        let step = |h: u64, byte: u8| (h << 1).wrapping_add(gear[usize::from(byte)]);
        let mut h = self.h;
        let mut length = self.length;
        // `at` bytes of `data` are fed; each phase feeds at most what is
        // left, so once `data` runs out the later phases feed nothing.
        let mut at = 0;

        // No byte before HASH_START reaches the fingerprint.
        let n = HASH_START.saturating_sub(length).min(data.len());
        length += n;
        at += n;

        // No cut can fall before MIN.
        let n = (MIN - 1).saturating_sub(length).min(data.len() - at);
        for &byte in &data[at..at + n] {
            h = step(h, byte);
        }
        length += n;
        at += n;

        // Lengths MIN to NORMAL - 1: the strict test.
        let n = (NORMAL - 1).saturating_sub(length).min(data.len() - at);
        for (k, &byte) in data[at..at + n].iter().enumerate() {
            h = step(h, byte);
            if h & MASK_SMALL == 0 {
                *self = Self::default();
                return Some(at + k + 1);
            }
        }
        length += n;
        at += n;

        // Lengths NORMAL to MAX: the loose test, and MAX itself.
        let n = MAX.saturating_sub(length).min(data.len() - at);
        for (k, &byte) in data[at..at + n].iter().enumerate() {
            h = step(h, byte);
            if h & MASK_LARGE == 0 {
                *self = Self::default();
                return Some(at + k + 1);
            }
        }
        length += n;
        at += n;
        if length == MAX {
            *self = Self::default();
            return Some(at);
        }

        self.h = h;
        self.length = length;
        None
    }

    /// The bytes of the current chunk fed since the last cut. At the end
    /// of the file, a non-zero value is the length of the last chunk.
    #[must_use]
    pub fn pending(&self) -> usize {
        self.length
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The constants are the contract's numbers (21.3), and the derived
    /// ones are what they are said to be.
    #[test]
    fn constants_are_the_contracts() {
        assert_eq!(MIN, 512 * 1024);
        assert_eq!(NORMAL, 2 * 1024 * 1024);
        assert_eq!(MAX, 8 * 1024 * 1024);
        assert_eq!(HASH_START + WINDOW, MIN);
        assert_eq!(GEAR_SEED.len(), 16);
        // "The top n bits of h are zero" is `h >> (64 - n) == 0`; the
        // masks say the same.
        for h in [
            0,
            1,
            u64::MAX,
            1 << 40,
            1 << 41,
            1 << 44,
            1 << 45,
            (1 << 41) - 1,
        ] {
            assert_eq!(h & MASK_SMALL == 0, h >> (64 - BITS_SMALL) == 0, "{h:x}");
            assert_eq!(h & MASK_LARGE == 0, h >> (64 - BITS_LARGE) == 0, "{h:x}");
        }
    }

    /// 21.3 quotes `GEAR[0]` and the SHA-256 of the whole table.
    #[test]
    fn gear_table_is_the_contracts() {
        assert_eq!(GEAR[0], 0xda3d_bb69_44e7_5180);
        let mut hasher = Sha256::new();
        for entry in GEAR.iter() {
            hasher.update(entry.to_be_bytes());
        }
        assert_eq!(
            format!("{:x}", hasher.finalize()),
            "6d85edc4e90e44a3fa67f25143aca3876a24a88d6be1da61f750409d7fb9c5fa"
        );
    }

    /// The fingerprint of 64 zero bytes is `GEAR[0] * (2^64 - 1)`, that
    /// is `-GEAR[0]` modulo 2^64, whose top bits are not zero: a run of
    /// zeros cuts at MAX only (the vector `zeros-20m` says the same).
    #[test]
    fn zeros_cut_at_max() {
        let mut fed = Cutter::new();
        assert_eq!(fed.push(&vec![0u8; MIN]), None);
        assert_eq!(fed.h, GEAR[0].wrapping_neg());
        assert_eq!(fed.h, 0x25c2_4496_bb18_ae80);
        let zeros = vec![0u8; MAX + 10];
        let mut cutter = Cutter::new();
        assert_eq!(cutter.push(&zeros), Some(MAX));
        assert_eq!(cutter.pending(), 0);
        assert_eq!(cutter.push(&zeros[MAX..]), None);
        assert_eq!(cutter.pending(), 10);
    }

    /// An empty push changes nothing.
    #[test]
    fn empty_push() {
        let mut cutter = Cutter::new();
        assert_eq!(cutter.push(&[]), None);
        assert_eq!(cutter.pending(), 0);
    }
}
