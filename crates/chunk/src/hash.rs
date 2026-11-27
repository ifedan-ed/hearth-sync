//! A SHA-256 digest, written as the contract writes every hash (1.5):
//! `sha256:` followed by 64 lower-case hexadecimal digits.
//!
//! Invariants: a [`Sha256Hash`] is always 32 bytes; its text form is
//! always the one form 1.5 allows, and [`Sha256Hash::parse`] accepts that
//! form only (upper case, another length or another prefix is refused),
//! so text and value convert both ways without loss.

use std::fmt;

/// The prefix of every hash in the contract's text form.
const PREFIX: &str = "sha256:";

/// A SHA-256 digest: of a chunk's bytes or of a whole file's.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Sha256Hash([u8; 32]);

impl Sha256Hash {
    /// The digest with these 32 bytes.
    #[must_use]
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The digest's 32 bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Reads the contract's text form, `sha256:` and 64 lower-case
    /// hexadecimal digits, and nothing else.
    ///
    /// # Errors
    ///
    /// [`HashParseError`] when the text is in any other form.
    pub fn parse(text: &str) -> Result<Self, HashParseError> {
        let digits = text.strip_prefix(PREFIX).ok_or(HashParseError)?;
        if digits.len() != 64 {
            return Err(HashParseError);
        }
        let mut bytes = [0u8; 32];
        // 64 digits make exactly 32 pairs: nothing is left over.
        let (pairs, _) = digits.as_bytes().as_chunks::<2>();
        for (byte, pair) in bytes.iter_mut().zip(pairs) {
            *byte = (hex_digit(pair[0])? << 4) | hex_digit(pair[1])?;
        }
        Ok(Self(bytes))
    }
}

/// The value of one lower-case hexadecimal digit.
fn hex_digit(c: u8) -> Result<u8, HashParseError> {
    match c {
        b'0'..=b'9' => Ok(c - b'0'),
        b'a'..=b'f' => Ok(c - b'a' + 10),
        _ => Err(HashParseError),
    }
}

impl fmt::Display for Sha256Hash {
    /// The contract's text form.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(PREFIX)?;
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for Sha256Hash {
    /// The same as the text form: a hash reads best as the contract
    /// writes it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// A text that is not a hash in the contract's form (1.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HashParseError;

impl fmt::Display for HashParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not `sha256:` followed by 64 lower-case hexadecimal digits")
    }
}

impl std::error::Error for HashParseError {}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPTY: &str = "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    #[test]
    fn text_round_trip() {
        let hash = Sha256Hash::parse(EMPTY).unwrap();
        assert_eq!(hash.to_string(), EMPTY);
        assert_eq!(hash.as_bytes()[0], 0xe3);
        assert_eq!(Sha256Hash::from_bytes(*hash.as_bytes()), hash);
    }

    /// 1.5: upper case, another length, another prefix are not hashes.
    #[test]
    fn refuses_every_other_form() {
        let upper = EMPTY.replace('e', "E");
        let bad = [
            "",
            "sha256:",
            &EMPTY[..EMPTY.len() - 1],
            &format!("{EMPTY}0"),
            &upper,
            &EMPTY.replace("sha256:", "SHA256:"),
            &EMPTY.replace("sha256:", "sha1:"),
            &EMPTY["sha256:".len()..],
            &EMPTY.replace('e', "g"),
            &format!(" {EMPTY}"),
        ];
        for text in bad {
            assert_eq!(Sha256Hash::parse(text), Err(HashParseError), "{text:?}");
        }
    }
}
