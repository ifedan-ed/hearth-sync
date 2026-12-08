//! Signing in a device (sync-api.md 3): the grant, its approval in the
//! browser (or by a typed code, for a device without a browser), and the
//! one collection of the token.
//!
//! Invariants:
//!
//! - `approval` is sent only to a server whose hello lists
//!   `grant-browser` (a server without it refuses the unknown field, and
//!   gets exactly the request of the contract before that feature); a
//!   grant's answer must be of the kind asked for: a code grant has a
//!   code, a browser grant has none.
//! - A browser grant's page is given to the caller only if it is an
//!   address of the origin signed in to (scheme, host and port, parsed):
//!   the caller hands it to a program on the person's machine, and the
//!   server's answer must not choose what that program is given.
//! - The verifier is 32 bytes from the operating system's random source,
//!   lives only in memory, and travels only in the poll (3.1): what is
//!   sent first is its SHA-256.
//! - The token answer is accepted only from the instance hello named, and
//!   only if the token has the form of a sync token.
//! - Nothing is stored here: the caller stores the token (durably) before
//!   it starts syncing.

use std::fmt;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hearth_sync_core::remote::{ErrorCode, RemoteError};
use serde_json::json;
use sha2::{Digest, Sha256};
use ureq::Agent;
use ureq::http::Method;

use crate::http::{self, Call, Origin};
use crate::token::{StoredToken, is_sync_token};
use crate::wire;

/// How the person approves a device (3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Approval {
    /// Allow on Hearth's page, opened in the browser of the machine the
    /// client runs on. Nothing is typed.
    Browser,
    /// A short code the device shows, typed into the page on any machine:
    /// for a device with no browser of its own.
    Code,
}

/// A grant waiting for the person (3.1).
pub struct Grant {
    /// The code the person types into Hearth's page; none for a grant
    /// approved in the browser.
    pub code: Option<String>,
    /// Hearth's page for this grant. For a browser grant it is opened on
    /// this machine and never handed on, and it is an address of the
    /// origin signed in to (checked when the grant was started); for a
    /// code grant it is shown with the code, for the person to read. It
    /// never carries the code.
    pub verify_url: String,
    /// Seconds until the grant ends undecided.
    pub expires_in_s: u64,
    /// Seconds between two polls.
    pub interval_s: u64,
    id: String,
    verifier: String,
}

impl fmt::Debug for Grant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never the verifier.
        f.debug_struct("Grant")
            .field("code", &self.code)
            .field("verify_url", &self.verify_url)
            .finish_non_exhaustive()
    }
}

/// A device that was connected: its token and who it belongs to.
#[derive(Clone, Debug)]
pub struct Connected {
    /// The token, to be stored durably before anything else is done.
    pub token: StoredToken,
    /// The device's name as the server keeps it.
    pub device_name: String,
    /// The person's username.
    pub username: String,
    /// The person's name for showing.
    pub display_name: String,
    /// The instance the token belongs to.
    pub instance_id: String,
}

/// One poll's answer (3.3).
#[derive(Debug)]
pub enum Poll {
    /// Not decided yet: ask again after the interval.
    Pending,
    /// The person connected the device.
    Connected(Box<Connected>),
}

/// Why signing in did not go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GrantError {
    /// The person pressed Cancel, or typed a wrong code five times.
    Denied,
    /// Nobody decided in time.
    Expired,
    /// The grant is unknown or its token was already collected: start
    /// again.
    Gone,
    /// Anything else the server or the network said.
    Remote(RemoteError),
}

impl fmt::Display for GrantError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GrantError::Denied => write!(f, "the device was not connected (cancelled)"),
            GrantError::Expired => write!(f, "nobody confirmed in time"),
            GrantError::Gone => write!(f, "this sign-in is over; start again"),
            GrantError::Remote(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for GrantError {}

impl From<RemoteError> for GrantError {
    fn from(e: RemoteError) -> Self {
        // The grant's own codes are not among the engine's: they are
        // told apart here (14.4).
        match e.code() {
            Some(ErrorCode::Unknown(c)) if c == "grant_denied" => GrantError::Denied,
            Some(ErrorCode::Unknown(c)) if c == "grant_expired" => GrantError::Expired,
            Some(ErrorCode::NotFound) => GrantError::Gone,
            _ => GrantError::Remote(e),
        }
    }
}

/// The sign-in of one device at one server.
#[derive(Debug)]
pub struct SignIn {
    agent: Agent,
    origin: Origin,
    instance: String,
    /// Whether hello listed `grant-browser`.
    browser_approval: bool,
}

/// Seconds since 1970 by the system's clock.
fn now_s() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

impl SignIn {
    /// Reaches the server (hello) and remembers which instance it is.
    ///
    /// # Errors
    ///
    /// As any request; `Lost` when the address does not answer as Hearth.
    pub fn new(origin: Origin, user_agent: &str) -> Result<SignIn, RemoteError> {
        let agent = http::agent(user_agent);
        let call = Call::new(Method::GET, "/api/v1/sync/hello".into()).unversioned();
        let raw = http::execute(&agent, &origin, &call).map_err(RemoteError::Lost)?;
        let raw = http::expect(http::judge(raw, None)?, &[200])?;
        let read = wire::parse::<wire::WHello>(&raw.body)
            .and_then(wire::WHello::read)
            .map_err(|e| http::unreadable(&e))?;
        if read.hello.api_min > 1 || read.hello.api_max < 1 {
            return Err(RemoteError::Lost(format!(
                "this Hearth speaks versions {} to {} of the sync API, this client version 1",
                read.hello.api_min, read.hello.api_max
            )));
        }
        Ok(SignIn {
            agent,
            origin,
            browser_approval: read.hello.has("grant-browser"),
            instance: read.hello.instance_id,
        })
    }

    /// Whether this server offers approval in the browser (the feature
    /// `grant-browser`). Without it only [`Approval::Code`] can be asked.
    #[must_use]
    pub fn offers_browser_approval(&self) -> bool {
        self.browser_approval
    }

    /// Starts a grant for a device called `name` (3.1). `client` is the
    /// program and version for the person's device list.
    ///
    /// # Errors
    ///
    /// As any request; `Lost` when the system has no randomness to give,
    /// when browser approval is asked of a server that does not offer
    /// it, when the answer is not a grant of the kind asked for, or when
    /// a browser grant's page is not an address of this server.
    pub fn start(
        &self,
        name: &str,
        platform: &str,
        client: &str,
        approval: Approval,
    ) -> Result<Grant, RemoteError> {
        if approval == Approval::Browser && !self.browser_approval {
            return Err(RemoteError::Lost(
                "this Hearth does not offer approval in the browser".into(),
            ));
        }
        let mut secret = [0u8; 32];
        getrandom::fill(&mut secret)
            .map_err(|e| RemoteError::Lost(format!("no randomness from the system: {e}")))?;
        let verifier = URL_SAFE_NO_PAD.encode(secret);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut body = json!({
            "name": name,
            "platform": platform,
            "client": client,
            "challenge": challenge,
        });
        // The field is unknown to a server without the feature, which
        // would refuse the request; there a grant is a code grant anyway.
        if self.browser_approval {
            body["approval"] = json!(match approval {
                Approval::Browser => "browser",
                Approval::Code => "code",
            });
        }
        let call = Call::new(Method::POST, "/api/v1/sync/device/grants".into()).json(&body);
        let raw = http::execute(&self.agent, &self.origin, &call).map_err(RemoteError::Lost)?;
        let raw = http::expect(http::judge(raw, Some(&self.instance))?, &[201])?;
        let g: wire::WGrant = wire::parse(&raw.body).map_err(|e| http::unreadable(&e))?;
        if g.code.is_some() != (approval == Approval::Code) {
            return Err(RemoteError::Lost(
                "a grant of another kind than the one asked for".into(),
            ));
        }
        if approval == Approval::Browser && !self.origin.holds(&g.verify_url) {
            return Err(RemoteError::Lost(
                "a page to open that is not an address of this Hearth".into(),
            ));
        }
        Ok(Grant {
            code: g.code,
            verify_url: g.verify_url,
            expires_in_s: g.expires_in,
            interval_s: g.interval.max(1),
            id: g.grant,
            verifier,
        })
    }

    /// Asks once whether the person has decided (3.3). The caller waits
    /// [`Grant::interval`] between two polls.
    ///
    /// # Errors
    ///
    /// `Denied`, `Expired`, `Gone`, or what the server or network said.
    pub fn poll(&self, grant: &Grant) -> Result<Poll, GrantError> {
        let call = Call::new(Method::POST, "/api/v1/sync/device/token".into())
            .json(&json!({ "grant": grant.id, "verifier": grant.verifier }));
        let raw = http::execute(&self.agent, &self.origin, &call).map_err(RemoteError::Lost)?;
        let raw = http::expect(http::judge(raw, Some(&self.instance))?, &[200, 202])?;
        if raw.status == 202 {
            return Ok(Poll::Pending);
        }
        let t: wire::WTokenAnswer = wire::parse(&raw.body).map_err(|e| http::unreadable(&e))?;
        if !is_sync_token(&t.token) || t.instance_id != self.instance {
            return Err(GrantError::Remote(RemoteError::Lost(
                "a token answer that is not this instance's sync token".into(),
            )));
        }
        Ok(Poll::Connected(Box::new(Connected {
            token: StoredToken {
                token: t.token,
                since_s: now_s(),
            },
            device_name: t
                .device
                .name()
                .map_err(|e| GrantError::Remote(http::unreadable(&e)))?,
            username: t.user.username,
            display_name: t.user.display_name,
            instance_id: t.instance_id,
        })))
    }
}

impl Grant {
    /// The time to wait between two polls.
    #[must_use]
    pub fn interval(&self) -> Duration {
        Duration::from_secs(self.interval_s)
    }
}
