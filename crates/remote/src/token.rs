//! Where a device's sync token is kept, and the file form of it.
//!
//! The HTTP client rotates the token itself (sync-api.md 3.4), so it must
//! be able to store the new one durably before the first request that
//! uses it. That is this interface. The desktop clients will put the
//! system's secret store behind it; the headless client uses
//! `FileTokenStore` (module `token_file`), a file only its owner can read, which the person
//! chooses explicitly at sign-in (docs/sync.md 4.6).
//!
//! Invariants:
//!
//! - `save` returns without an error only after the token would survive
//!   a power cut: a new token is used for a request only then, so a crash
//!   at any point leaves the device with a token the server still accepts
//!   (3.4: the old one works until the new one is first used).
//! - After a `save` that failed, the store holds the old token or the new
//!   one, and which is not known (a file that was put in place but could
//!   not be flushed). The caller goes on with the old token, and stores
//!   it again before it asks the server for anything that would end the
//!   new one (`HttpRemote::rotate`).
//! - A token is never written to a log or an error text.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A sync token and when it was made, as kept between runs.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredToken {
    /// The token, `hsd_` and 43 characters (3.3).
    pub token: String,
    /// When it was handed out or last rotated, in seconds since 1970 by
    /// this device's clock. Used only to know when the next rotation is
    /// due.
    pub since_s: i64,
}

impl fmt::Debug for StoredToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never the token itself.
        f.debug_struct("StoredToken")
            .field("token", &"hsd_...")
            .field("since_s", &self.since_s)
            .finish()
    }
}

/// Whether text has the form of a sync token (3.3). The token goes into a
/// header, so nothing else is ever accepted as one.
#[must_use]
pub fn is_sync_token(s: &str) -> bool {
    s.strip_prefix("hsd_").is_some_and(|rest| {
        rest.len() == 43
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    })
}

/// Why the token could not be read or kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenStoreError {
    /// No token is stored: the device is not connected.
    Missing,
    /// What is stored is not a token (damaged, or not ours).
    Unreadable(String),
    /// The file can be read by others; it is not used until that is put
    /// right (`chmod 600`).
    Exposed(String),
    /// The store failed, with the system's words.
    Io(String),
}

impl fmt::Display for TokenStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TokenStoreError::Missing => write!(f, "this device is not connected"),
            TokenStoreError::Unreadable(s) => write!(f, "the stored token cannot be read: {s}"),
            TokenStoreError::Exposed(p) => {
                write!(f, "{p} can be read by others; make it readable by you only")
            }
            TokenStoreError::Io(s) => write!(f, "the token store failed: {s}"),
        }
    }
}

impl std::error::Error for TokenStoreError {}

/// A place that keeps one device's token.
pub trait TokenStore {
    /// The stored token.
    ///
    /// # Errors
    ///
    /// `Missing` when there is none; the other kinds when it cannot be
    /// read.
    fn load(&mut self) -> Result<StoredToken, TokenStoreError>;

    /// Stores a token in place of any other, durably (see the module's
    /// invariants).
    ///
    /// # Errors
    ///
    /// `Io` when it could not be made durable. The store then holds the
    /// old token or the new one; the caller must not take it for either.
    fn save(&mut self, token: &StoredToken) -> Result<(), TokenStoreError>;

    /// Forgets the token (disconnect). Nothing stored is not an error.
    ///
    /// # Errors
    ///
    /// `Io` when the store failed.
    fn clear(&mut self) -> Result<(), TokenStoreError>;
}

/// A store in memory, for tests of the rotation's order.
#[cfg(test)]
#[derive(Clone, Debug, Default)]
pub(crate) struct MemTokenStore {
    pub(crate) token: Option<StoredToken>,
    pub(crate) fail_saves: bool,
    /// The next save puts the token in place and then fails (a file
    /// renamed whose folder could not be flushed).
    pub(crate) fail_next_save_after_writing: bool,
    pub(crate) saves: u32,
}

#[cfg(test)]
impl TokenStore for MemTokenStore {
    fn load(&mut self) -> Result<StoredToken, TokenStoreError> {
        self.token.clone().ok_or(TokenStoreError::Missing)
    }

    fn save(&mut self, token: &StoredToken) -> Result<(), TokenStoreError> {
        if self.fail_saves {
            return Err(TokenStoreError::Io("disk full".into()));
        }
        if std::mem::take(&mut self.fail_next_save_after_writing) {
            self.token = Some(token.clone());
            return Err(TokenStoreError::Io(
                "the folder could not be flushed".into(),
            ));
        }
        self.saves += 1;
        self.token = Some(token.clone());
        Ok(())
    }

    fn clear(&mut self) -> Result<(), TokenStoreError> {
        self.token = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "hsd_Q0x0b0mVZ1o1mKf2y8cQ3n9s0W7t5u4e2r1a6d8f0gH";

    #[test]
    fn the_form_of_a_sync_token() {
        assert!(is_sync_token(TOKEN));
        assert!(!is_sync_token("hsd_short"));
        assert!(!is_sync_token(&TOKEN.replace("hsd_", "xyz_")));
        assert!(!is_sync_token(&format!("{}\n", &TOKEN[..46])));
    }

    #[test]
    fn the_token_is_never_shown() {
        let t = StoredToken {
            token: TOKEN.into(),
            since_s: 1,
        };
        assert!(!format!("{t:?}").contains("Q0x0"));
    }
}
