//! Names between the engine and Windows: the engine's names are bytes,
//! Windows' are UTF-16 units. The bytes are WTF-8, the form Rust's own
//! `OsStr` takes on Windows: UTF-8, and for a lone surrogate (a name
//! another program made that is not valid Unicode) the three bytes UTF-8
//! would give it. Every name a listing gives therefore comes back to the
//! same units, and a name that is valid Unicode is plain UTF-8 to the
//! engine and to Hearth.
//!
//! Invariants:
//!
//! - `to_wide(&from_wide(u)) == u` for every sequence of units `u`.
//! - `to_wide` refuses (`NameNotHoldable`) bytes that are not WTF-8, and
//!   anything that is not one name: empty, `.`, `..`, or holding `\`,
//!   `/` or NUL. Such a component cannot come from a listing, and is
//!   refused rather than read as two components.
//! - `win32_reachable` says whether Explorer and every Win32 program can
//!   reach a name: the system's NT calls, which this module uses, make
//!   names that Win32 rewrites or refuses (`CON`, `name.`, `name `), and
//!   the engine never makes one (it lists it instead: `FsError::NameNotHoldable`).

use hearth_sync_core::fs::{FsError, FsResult};
use hearth_sync_core::names::LocalName;

/// The bytes the engine holds for a name the volume gave.
pub(crate) fn from_wide(units: &[u16]) -> LocalName {
    let mut out = Vec::with_capacity(units.len());
    for r in char::decode_utf16(units.iter().copied()) {
        match r {
            Ok(c) => {
                let mut b = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
            }
            // A lone surrogate: its three bytes as generalised UTF-8.
            Err(e) => {
                let u = u32::from(e.unpaired_surrogate());
                out.extend_from_slice(&three_bytes(u));
            }
        }
    }
    LocalName(out)
}

/// The generalised UTF-8 of a code unit in U+0800..=U+FFFF.
fn three_bytes(u: u32) -> [u8; 3] {
    // Each value is masked to its bits first, so the narrowing keeps them.
    #[allow(clippy::cast_possible_truncation)]
    [
        (0xE0 | (u >> 12)) as u8,
        (0x80 | ((u >> 6) & 0x3F)) as u8,
        (0x80 | (u & 0x3F)) as u8,
    ]
}

/// The units of a name the engine gives, checked to be one name.
pub(crate) fn to_wide(name: &LocalName) -> FsResult<Vec<u16>> {
    let b = name.0.as_slice();
    if b.is_empty() || b == b"." || b == b".." || b.iter().any(|c| matches!(c, b'/' | b'\\' | 0)) {
        return Err(FsError::NameNotHoldable);
    }
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    // Whether the last code point was a lone high half: WTF-8 never
    // writes a pair as two halves (a pair is the four-byte form), and two
    // halves side by side would come back from `from_wide` as one
    // character's four bytes, another name.
    let mut after_high = false;
    while i < b.len() {
        let (cp, len) = decode_one(&b[i..]).ok_or(FsError::NameNotHoldable)?;
        i += len;
        if after_high && (0xDC00..0xE000).contains(&cp) {
            return Err(FsError::NameNotHoldable);
        }
        after_high = (0xD800..0xDC00).contains(&cp);
        if cp >= 0x1_0000 {
            let v = cp - 0x1_0000;
            // Both halves are below 0x1_0000 by construction.
            #[allow(clippy::cast_possible_truncation)]
            out.extend_from_slice(&[(0xD800 | (v >> 10)) as u16, (0xDC00 | (v & 0x3FF)) as u16]);
        } else {
            // Below 0x1_0000: one unit.
            #[allow(clippy::cast_possible_truncation)]
            out.push(cp as u16);
        }
    }
    Ok(out)
}

/// One code point of generalised UTF-8 (surrogates allowed, nothing
/// overlong, nothing above U+10FFFF) and its length in bytes.
fn decode_one(b: &[u8]) -> Option<(u32, usize)> {
    let lead = *b.first()?;
    let (len, init, min) = match lead {
        0x00..=0x7F => return Some((u32::from(lead), 1)),
        0xC2..=0xDF => (2, u32::from(lead & 0x1F), 0x80),
        0xE0..=0xEF => (3, u32::from(lead & 0x0F), 0x800),
        0xF0..=0xF4 => (4, u32::from(lead & 0x07), 0x1_0000),
        _ => return None,
    };
    let mut cp = init;
    for k in 1..len {
        let c = *b.get(k)?;
        if c & 0xC0 != 0x80 {
            return None;
        }
        cp = (cp << 6) | u32::from(c & 0x3F);
    }
    (cp >= min && cp <= 0x10_FFFF).then_some((cp, len))
}

/// The device names Win32 takes as devices in every folder, with or
/// without an extension (`CON`, `con.txt`): a file of that name cannot be
/// opened by its path in any Win32 program.
const DEVICES: [&str; 24] = [
    "CON", "CONIN$", "CONOUT$", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Whether every Win32 program can reach a file by this name: no
/// character Win32 refuses (`< > : " | ? *` and U+0001 to U+001F), no
/// trailing dot or space (Win32 drops them), and not a device name with
/// or without an extension (`COM¹` to `COM³` and `LPT¹` to `LPT³`, the
/// superscript digits, are devices too since Windows 11).
pub(crate) fn win32_reachable(units: &[u16]) -> bool {
    if units
        .iter()
        .any(|&u| u < 0x20 || matches!(u, 0x3C | 0x3E | 0x3A | 0x22 | 0x7C | 0x3F | 0x2A))
    {
        return false;
    }
    if matches!(units.last(), Some(0x2E | 0x20)) {
        return false;
    }
    // The part before the first dot, trailing spaces dropped as Win32
    // drops them before it compares with a device's name.
    let stem: Vec<u16> = units.iter().copied().take_while(|&u| u != 0x2E).collect();
    let Ok(stem) = String::from_utf16(&stem) else {
        return true;
    };
    let stem = stem.trim_end_matches(' ').to_ascii_uppercase();
    let superscript = ['\u{B9}', '\u{B2}', '\u{B3}'];
    let device = DEVICES.contains(&stem.as_str())
        || ["COM", "LPT"].iter().any(|p| {
            stem.strip_prefix(p).is_some_and(|rest| {
                rest.chars().count() == 1 && rest.chars().all(|c| superscript.contains(&c))
            })
        });
    !device
}

/// Whether two names are one name to NTFS's lookups: the same units, each
/// compared through its simple upper case (a letter whose upper case is
/// more than one letter, as `ß`, stays itself, as NTFS's table keeps it).
pub(crate) fn same_name(a: &[u16], b: &[u16]) -> bool {
    let up = |u: u16| -> u16 {
        char::from_u32(u32::from(u))
            .map(|c| {
                let mut it = c.to_uppercase();
                match (it.next(), it.next()) {
                    (Some(one), None) => u16::try_from(u32::from(one)).unwrap_or(u),
                    _ => u,
                }
            })
            .unwrap_or(u)
    };
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| up(*x) == up(*y))
}

/// Whether a name could be another item's short (8.3) name: NTFS makes
/// one only for a long name that does not fit 8.3, always with a `~` in
/// it, and never longer than 12 units.
pub(crate) fn may_be_short_name(name: &[u16]) -> bool {
    name.len() <= 12 && name.contains(&u16::from(b'~'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn every_unit_sequence_comes_back_unchanged() {
        let cases: Vec<Vec<u16>> = vec![
            w("plain.txt"),
            w("é composed"),
            w("e\u{301} decomposed"),
            w("😀 four bytes"),
            vec![0x61, 0xD800, 0x62], // a lone high half
            vec![0xDC00],             // a lone low half
            vec![0xDBFF, 0xDFFF],     // a pair: one character
            vec![0xDC00, 0xD800],     // halves in the wrong order: two lone
        ];
        for units in cases {
            let name = from_wide(&units);
            assert_eq!(to_wide(&name).unwrap(), units, "{:?}", name.0);
        }
    }

    #[test]
    fn what_is_not_one_name_is_refused() {
        for bad in [
            &b""[..],
            b".",
            b"..",
            b"a/b",
            b"a\\b",
            b"a\0b",
            b"\xFF",
            b"\xC0\x80",
        ] {
            assert_eq!(
                to_wide(&LocalName(bad.to_vec())),
                Err(FsError::NameNotHoldable),
                "{bad:?}"
            );
        }
        // Two lone halves written apart in WTF-8 would read back as one
        // character: refused.
        let halves = [0xED, 0xA0, 0x80, 0xED, 0xB0, 0x80];
        assert_eq!(
            to_wide(&LocalName(halves.to_vec())),
            Err(FsError::NameNotHoldable)
        );
    }

    #[test]
    fn one_name_to_ntfs() {
        assert!(same_name(&w("Report.TXT"), &w("report.txt")));
        assert!(!same_name(&w("REPORT~1.TXT"), &w("Report for 2026.txt")));
        assert!(!same_name(&w("stra\u{df}e"), &w("STRASSE")));
        assert!(may_be_short_name(&w("REPORT~1.TXT")));
        assert!(!may_be_short_name(&w("a-long~name-of-more.txt")));
        assert!(!may_be_short_name(&w("plain.txt")));
    }

    #[test]
    fn names_win32_cannot_reach() {
        for bad in [
            "CON",
            "con",
            "Con.txt",
            "NUL .txt",
            "com1",
            "LPT9.log",
            "COM\u{B9}",
            "a.",
            "a ",
            "a:b",
            "a?b",
            "a*b",
            "a|b",
            "a\"b",
            "a<b",
            "a>b",
            "a\u{1}b",
        ] {
            assert!(!win32_reachable(&w(bad)), "{bad}");
        }
        for good in [
            "CONSOLE", "com10", "LPT", "a.b", ".a", " a", "COM0x", "nul_", "é",
        ] {
            assert!(win32_reachable(&w(good)), "{good}");
        }
    }
}
