//! One HTTP request and its answer, and the one place where an answer
//! becomes the core's result: a body to read, a refusal (`ApiError`), a
//! lost answer, or another instance.
//!
//! Invariants:
//!
//! - A request is sent once. Nothing here repeats one: whether a request
//!   whose answer was lost is sent again is the engine's decision alone
//!   (sync-api.md 8.5), and it builds the repeat anew.
//! - No redirect is followed: an answer that sends the client elsewhere
//!   is not Hearth's answer, and following it would carry the token to
//!   another address.
//! - An answer is trusted only if it carries `X-Hearth-Instance` (1.9).
//!   One that carries another id than the instance connected to is
//!   `InstanceChanged` before its body is looked at; one without the
//!   header did not come from Hearth (a proxy, a captive portal) and is a
//!   lost answer, never a refusal the engine would act on.
//! - The transport is HTTPS. Plain HTTP is accepted for a loopback
//!   address only (`localhost`, `127.0.0.1`, `[::1]`), which is how the
//!   tests reach a server on the same machine; the token never crosses a
//!   network unencrypted.
//! - File contents are never compressed (1.1): this client offers no
//!   content encoding, and an answer that carries one is refused.

use std::time::Duration;

use hearth_sync_core::remote::{ApiError, Details, ErrorCode, RemoteError, RemoteResult};
use ureq::Agent;
use ureq::http::{HeaderMap, Method};

use crate::wire::{self, WProblem};

/// The contract version this client speaks (1.2).
pub(crate) const SYNC_API: &str = "1";

/// The longest JSON body read: far above a full page of entries, and a
/// bound on what a faulty server can make the client hold.
const JSON_LIMIT: u64 = 64 << 20;

/// Time allowed to reach the server and set up TLS.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// A body is given at least this long, and longer by its size at
/// `SLOWEST_BYTES_PER_S`: a slow line is waited for, a dead one is not.
const BODY_TIMEOUT_BASE: Duration = Duration::from_secs(60);

/// The slowest transfer still waited for (16 KiB per second).
const SLOWEST_BYTES_PER_S: u64 = 16 << 10;

/// The time a body of `len` bytes may take in one direction.
pub(crate) fn body_timeout(len: u64) -> Duration {
    BODY_TIMEOUT_BASE + Duration::from_secs(len / SLOWEST_BYTES_PER_S)
}

/// Why an address cannot be a Hearth server's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressError(pub String);

impl std::fmt::Display for AddressError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for AddressError {}

/// A Hearth server's origin, checked: `https://host[:port]`, or
/// `http://` on a loopback address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin(String);

impl Origin {
    /// Reads an address as a person types it. A trailing slash is
    /// dropped; a path, a query or sign-in details in it are refused.
    ///
    /// # Errors
    ///
    /// `AddressError` saying what is wrong with the address.
    pub fn parse(address: &str) -> Result<Origin, AddressError> {
        let a = address.trim().trim_end_matches('/');
        let (scheme, rest) = a
            .split_once("://")
            .ok_or_else(|| AddressError(format!("{address}: an address starts with https://")))?;
        if rest.is_empty()
            || !rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']'))
        {
            return Err(AddressError(format!(
                "{address}: only the server's name and port, nothing after it"
            )));
        }
        let host = match rest.strip_prefix('[') {
            // An IPv6 address in brackets, with or without a port.
            Some(v6) => v6.split_once(']').map_or(rest, |(h, _)| h),
            None => rest.rsplit_once(':').map_or(rest, |(h, _)| h),
        };
        match scheme {
            "https" => {}
            "http" if matches!(host, "localhost" | "127.0.0.1" | "::1") => {}
            "http" => {
                return Err(AddressError(format!(
                    "{address}: Hearth is reached over https only"
                )));
            }
            _ => {
                return Err(AddressError(format!(
                    "{address}: an address starts with https://"
                )));
            }
        }
        Ok(Origin(format!("{scheme}://{rest}")))
    }

    /// The origin as text, without a trailing slash.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What a request sends as its body.
#[derive(Clone, Debug)]
pub(crate) enum Payload<'a> {
    /// No body (GET, DELETE).
    None,
    /// A POST without a body (`Content-Length: 0`).
    Empty,
    /// A JSON body.
    Json(Vec<u8>),
    /// File content, as it is (borrowed: a chunk is not copied to be
    /// sent).
    Bytes(&'a [u8]),
}

/// One request. Without file content it borrows nothing (`Call<'static>`)
/// and can be handed to another thread, as the wait is.
#[derive(Clone, Debug)]
pub(crate) struct Call<'a> {
    pub(crate) method: Method,
    /// The address below the origin, starting with `/api/v1/sync/`, its
    /// segments already checked to be plain.
    pub(crate) path: String,
    /// Query pairs, percent-encoded when sent.
    pub(crate) query: Vec<(&'static str, String)>,
    /// Headers besides the ones every request carries.
    pub(crate) headers: Vec<(&'static str, String)>,
    /// The sync token, for every request but hello and the grant.
    pub(crate) token: Option<String>,
    /// Whether `X-Hearth-Sync-Api` is sent (every request but hello).
    pub(crate) versioned: bool,
    pub(crate) payload: Payload<'a>,
    /// The longest answer body read, in bytes.
    pub(crate) answer_limit: u64,
    /// The time the server may take before its answer begins.
    pub(crate) answer_timeout: Duration,
}

impl Call<'static> {
    /// A request with the usual settings: versioned, a JSON answer, the
    /// ordinary time to answer.
    pub(crate) fn new(method: Method, path: String) -> Call<'static> {
        Call {
            method,
            path,
            query: Vec::new(),
            headers: Vec::new(),
            token: None,
            versioned: true,
            payload: Payload::None,
            answer_limit: JSON_LIMIT,
            answer_timeout: Duration::from_secs(90),
        }
    }
}

impl<'a> Call<'a> {
    pub(crate) fn query(mut self, key: &'static str, value: &str) -> Call<'a> {
        self.query.push((key, value.to_owned()));
        self
    }

    pub(crate) fn header(mut self, name: &'static str, value: String) -> Call<'a> {
        self.headers.push((name, value));
        self
    }

    pub(crate) fn token(mut self, token: &str) -> Call<'a> {
        self.token = Some(token.to_owned());
        self
    }

    pub(crate) fn json(mut self, body: &serde_json::Value) -> Call<'a> {
        // A `Value` always serialises: its keys are strings.
        self.payload = Payload::Json(body.to_string().into_bytes());
        self
    }

    /// File content as the body.
    pub(crate) fn bytes(mut self, body: &'a [u8]) -> Call<'a> {
        self.payload = Payload::Bytes(body);
        self
    }

    /// A POST without a body.
    pub(crate) fn empty(mut self) -> Call<'a> {
        self.payload = Payload::Empty;
        self
    }

    /// The time the server may take before its answer begins.
    pub(crate) fn answer_within(mut self, t: Duration) -> Call<'a> {
        self.answer_timeout = t;
        self
    }

    /// The longest answer body read.
    pub(crate) fn answer_up_to(mut self, bytes: u64) -> Call<'a> {
        self.answer_limit = bytes;
        self
    }

    /// A request that carries no contract version (hello only).
    pub(crate) fn unversioned(mut self) -> Call<'a> {
        self.versioned = false;
        self
    }
}

/// An answer as it came, before anything is concluded from it.
#[derive(Clone, Debug)]
pub(crate) struct Raw {
    pub(crate) status: u16,
    pub(crate) headers: HeaderMap,
    pub(crate) body: Vec<u8>,
}

impl Raw {
    /// A header's value as text, if present and plain.
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }

    /// `Retry-After` in seconds (1.9: an integer, never a date).
    pub(crate) fn retry_after_s(&self) -> Option<u64> {
        self.header("retry-after").and_then(|v| v.parse().ok())
    }
}

/// The HTTP client every request goes through.
pub(crate) fn agent(user_agent: &str) -> Agent {
    Agent::config_builder()
        // The status is read here, not turned into an error by the library.
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        // One explicit route: no proxy taken from the environment.
        .proxy(None)
        .user_agent(user_agent)
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .build()
        .new_agent()
}

/// Sends one request and reads its whole answer. An error is text for a
/// lost answer: the request may or may not have happened (14.5).
pub(crate) fn execute(agent: &Agent, origin: &Origin, call: &Call<'_>) -> Result<Raw, String> {
    let url = format!("{}{}", origin.as_str(), call.path);
    let sent = match &call.payload {
        Payload::Json(b) => b.len() as u64,
        Payload::Bytes(b) => b.len() as u64,
        Payload::None | Payload::Empty => 0,
    };
    let mut headers: Vec<(&str, String)> = Vec::new();
    if call.versioned {
        headers.push(("X-Hearth-Sync-Api", SYNC_API.to_owned()));
    }
    if let Some(t) = &call.token {
        headers.push(("Authorization", format!("Bearer {t}")));
    }
    headers.extend(call.headers.iter().map(|(n, v)| (*n, v.clone())));

    // The two builder types (with and without a body) share no trait, so
    // the common settings are applied by this macro to either.
    macro_rules! prepared {
        ($builder:expr) => {{
            let mut b = $builder;
            for (k, v) in &call.query {
                b = b.query(k, v);
            }
            for (n, v) in &headers {
                b = b.header(*n, v.as_str());
            }
            b.config()
                .timeout_send_body(Some(body_timeout(sent)))
                .timeout_recv_response(Some(call.answer_timeout))
                .timeout_recv_body(Some(body_timeout(call.answer_limit)))
                .build()
        }};
    }
    let result = match (&call.method, &call.payload) {
        (&Method::GET, Payload::None) => prepared!(agent.get(&url)).call(),
        (&Method::DELETE, Payload::None) => prepared!(agent.delete(&url)).call(),
        (&Method::POST, Payload::Empty) => prepared!(agent.post(&url)).send_empty(),
        (&Method::POST, Payload::Json(b)) => prepared!(agent.post(&url))
            .content_type("application/json; charset=utf-8")
            .send(b.as_slice()),
        (&Method::PATCH, Payload::Json(b)) => prepared!(agent.patch(&url))
            .content_type("application/json; charset=utf-8")
            .send(b.as_slice()),
        (&Method::PUT, Payload::Bytes(b)) => prepared!(agent.put(&url))
            .content_type("application/octet-stream")
            .send(*b),
        (m, _) => return Err(format!("no such request is built here: {m} {}", call.path)),
    };
    let mut response = result.map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    if headers.contains_key("content-encoding") {
        return Err("the answer carries a content encoding".to_owned());
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(call.answer_limit)
        .read_to_vec()
        .map_err(|e| format!("the answer's body was cut: {e}"))?;
    Ok(Raw {
        status,
        headers,
        body,
    })
}

/// What an answer means, given the instance connected to (none before the
/// first hello): the answer itself when its status is below 400, else
/// the core's error.
pub(crate) fn judge(raw: Raw, instance: Option<&str>) -> RemoteResult<Raw> {
    let Some(theirs) = raw.header("x-hearth-instance").map(str::to_owned) else {
        // Not Hearth's answer. A gateway's 5xx is the server failing
        // (14.1: 502 and 504 may come without a body); anything else is
        // someone else's page.
        return Err(match raw.status {
            500..=599 => RemoteError::Api(Box::new(ApiError {
                status: raw.status,
                code: ErrorCode::ServerError,
                message: format!("the server or a proxy answered {}", raw.status),
                details: Details::default(),
                retry_after_s: raw.retry_after_s(),
            })),
            s => RemoteError::Lost(format!("an answer ({s}) that is not Hearth's")),
        });
    };
    if let Some(ours) = instance
        && ours != theirs
    {
        return Err(RemoteError::InstanceChanged(theirs));
    }
    if raw.status < 400 {
        return Ok(raw);
    }
    Err(refusal(&raw))
}

/// The core's error for an answer with status 400 or above (1.8).
fn refusal(raw: &Raw) -> RemoteError {
    let retry_after_s = raw.retry_after_s();
    let unreadable = |why: String| {
        // Hearth answered, but not in the contract's shape: acted on by
        // its status class alone (1.8), as an unknown code is.
        RemoteError::Api(Box::new(ApiError {
            status: raw.status,
            code: ErrorCode::parse("", raw.status),
            message: why,
            details: Details::default(),
            retry_after_s,
        }))
    };
    let problem: WProblem = match wire::parse(&raw.body) {
        Ok(p) => p,
        Err(e) => return unreadable(format!("a refusal without a readable body: {e}")),
    };
    if problem.status != raw.status {
        return unreadable(format!(
            "a refusal whose body says {} under status {}",
            problem.status, raw.status
        ));
    }
    let code = ErrorCode::parse(&problem.code, raw.status);
    let message = problem.message.clone();
    match problem.details() {
        Ok(details) => RemoteError::Api(Box::new(ApiError {
            status: raw.status,
            code,
            message,
            details,
            retry_after_s,
        })),
        // The code stands; facts that cannot be read are not passed on.
        Err(e) => RemoteError::Api(Box::new(ApiError {
            status: raw.status,
            code,
            message: format!("{message} (details unreadable: {e})"),
            details: Details::default(),
            retry_after_s,
        })),
    }
}

/// The answer if its status is one of those the operation may give; any
/// other status below 400 (a redirect, a status the contract does not
/// name here) is a lost answer.
pub(crate) fn expect(raw: Raw, statuses: &[u16]) -> RemoteResult<Raw> {
    if statuses.contains(&raw.status) {
        Ok(raw)
    } else {
        Err(RemoteError::Lost(format!(
            "an answer with status {} where the contract has none",
            raw.status
        )))
    }
}

/// A lost answer from an unreadable body of a successful status: the
/// request happened, and what it did is not known.
pub(crate) fn unreadable(e: &wire::WireError) -> RemoteError {
    RemoteError::Lost(format!("an answer that cannot be read: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(status: u16, instance: Option<&str>, body: &str) -> Raw {
        let mut headers = HeaderMap::new();
        if let Some(i) = instance {
            headers.insert("x-hearth-instance", i.parse().unwrap());
        }
        Raw {
            status,
            headers,
            body: body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn addresses_are_https_or_loopback() {
        assert_eq!(
            Origin::parse("https://hearth.example/").unwrap().as_str(),
            "https://hearth.example"
        );
        assert!(Origin::parse("http://127.0.0.1:18930").is_ok());
        assert!(Origin::parse("http://localhost:1").is_ok());
        assert!(Origin::parse("http://[::1]:8080").is_ok());
        assert!(Origin::parse("http://hearth.example").is_err());
        assert!(Origin::parse("http://127.0.0.1.evil.example").is_err());
        assert!(Origin::parse("https://user@hearth.example").is_err());
        assert!(Origin::parse("https://hearth.example/path").is_err());
        assert!(Origin::parse("hearth.example").is_err());
        assert!(Origin::parse("ftp://hearth.example").is_err());
    }

    #[test]
    fn an_answer_without_the_instance_header_is_never_a_refusal() {
        let e = judge(raw(404, None, r#"{"status":404,"code":"not_found"}"#), None).unwrap_err();
        assert!(matches!(e, RemoteError::Lost(_)));
        let e = judge(raw(200, None, "<html>sign in to the hotel</html>"), None).unwrap_err();
        assert!(matches!(e, RemoteError::Lost(_)));
        let e = judge(raw(502, None, ""), None).unwrap_err();
        assert_eq!(e.code(), Some(&ErrorCode::ServerError));
    }

    #[test]
    fn another_instance_is_told_before_the_body_is_read() {
        let e = judge(raw(200, Some("b"), "{}"), Some("a")).unwrap_err();
        assert_eq!(e, RemoteError::InstanceChanged("b".into()));
        let e = judge(raw(404, Some("b"), "{}"), Some("a")).unwrap_err();
        assert_eq!(e, RemoteError::InstanceChanged("b".into()));
        assert!(judge(raw(200, Some("a"), "{}"), Some("a")).is_ok());
    }

    #[test]
    fn a_refusal_carries_its_code_and_facts() {
        let body = r#"{"status":412,"code":"precondition","message":"changed",
            "details":{"failed":"ifMatch"}}"#;
        let RemoteError::Api(a) = judge(raw(412, Some("a"), body), Some("a")).unwrap_err() else {
            panic!("not a refusal");
        };
        assert_eq!(a.code, ErrorCode::Precondition);
        assert_eq!(a.details.failed.as_deref(), Some("ifMatch"));
    }

    #[test]
    fn a_refusal_that_cannot_be_read_is_acted_on_by_its_status_alone() {
        let e = judge(raw(404, Some("a"), "not json"), Some("a")).unwrap_err();
        assert!(matches!(e.code(), Some(ErrorCode::Unknown(_))));
        let e = judge(
            raw(404, Some("a"), r#"{"status":412,"code":"precondition"}"#),
            Some("a"),
        )
        .unwrap_err();
        assert!(matches!(e.code(), Some(ErrorCode::Unknown(_))));
    }
}
