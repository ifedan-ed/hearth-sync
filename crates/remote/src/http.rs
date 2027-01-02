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
//! - Every part of a request has its own time limit, taken from what is
//!   expected and never from the largest thing that would be accepted: an
//!   answer's first byte by the operation, a JSON body a fixed two
//!   minutes, file content by its length at the slowest speed still
//!   waited for. A connection that dies without a word holds the one
//!   thread for that long and no longer.
//! - Nothing here that holds a token, a verifier or an answer's body
//!   derives `Debug`: what `{:?}` shows of them is written out by hand
//!   and names sizes only.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use hearth_sync_core::remote::{ApiError, Details, ErrorCode, RemoteError, RemoteResult};
use ureq::Agent;
use ureq::http::{HeaderMap, Method};

use crate::wire::{self, WProblem};

/// The media type of a batch's framed body (22.1).
pub(crate) const BATCH_TYPE: &str = "application/vnd.hearth.batch";

/// The contract version this client speaks (1.2).
pub(crate) const SYNC_API: &str = "1";

/// The longest JSON body read: far above a full page of entries, and a
/// bound on what a faulty server can make the client hold.
const JSON_LIMIT: u64 = 64 << 20;

/// Time allowed to reach the server and set up TLS.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// File content is given at least this long, and longer by its size at
/// `SLOWEST_BYTES_PER_S`: a slow line is waited for, a dead one is not.
const BODY_TIMEOUT_BASE: Duration = Duration::from_secs(60);

/// The time a JSON answer's body may take, whatever its size: the largest
/// page of entries is a few megabytes, and a body that has not arrived
/// after two minutes is not coming.
pub(crate) const JSON_BODY_TIMEOUT: Duration = Duration::from_secs(120);

/// The slowest transfer still waited for (16 KiB per second).
const SLOWEST_BYTES_PER_S: u64 = 16 << 10;

/// The time file content of `len` bytes may take in one direction.
pub(crate) fn body_timeout(len: u64) -> Duration {
    BODY_TIMEOUT_BASE + Duration::from_secs(len / SLOWEST_BYTES_PER_S)
}

/// The time file content of `len` bytes may take in one direction while
/// `sharing` requests are under way together on the one line
/// (`execute_many`): each may have only its share of the slowest line
/// waited for, so it is given the time of `sharing` times its size. A
/// request alone is given what `body_timeout` gives (review of
/// 2026-12-10, M1: four at once were each given the whole line's time,
/// and on a line below about 57 KiB/s every one of them timed out, was
/// sent again and timed out again).
pub(crate) fn shared_body_timeout(len: u64, sharing: u64) -> Duration {
    body_timeout(len.saturating_mul(sharing.max(1)))
}

/// The time `len` bytes sent may still be on their way to the server
/// after the client has handed them to the system, at the slowest line
/// waited for shared by `sharing` requests: added to the wait for the
/// answer's start.
pub(crate) fn in_flight_time(len: u64, sharing: u64) -> Duration {
    Duration::from_secs(len.saturating_mul(sharing.max(1)) / SLOWEST_BYTES_PER_S)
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

/// The host of an address.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Host {
    /// A name or an IPv4 address, in lower case.
    Name(String),
    /// An IPv6 address (written in brackets).
    V6(std::net::Ipv6Addr),
}

/// The three parts that make two addresses the same origin.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Parts {
    scheme: String,
    host: Host,
    /// The port, the scheme's own when none is written.
    port: u16,
}

/// A port as written: digits only, 1 to 65535.
fn port(text: &str) -> Option<u16> {
    if text.is_empty() || text.len() > 5 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|p| *p != 0)
}

/// An authority as `host`, `host:port`, `[v6]` or `[v6]:port`, and
/// nothing else: no sign-in details, no stray characters after a bracket.
fn authority(text: &str) -> Option<(Host, Option<u16>)> {
    if let Some(rest) = text.strip_prefix('[') {
        let (v6, after) = rest.split_once(']')?;
        let host = Host::V6(v6.parse().ok()?);
        return match after.strip_prefix(':') {
            Some(p) => Some((host, Some(port(p)?))),
            None if after.is_empty() => Some((host, None)),
            None => None,
        };
    }
    let (name, p) = match text.rsplit_once(':') {
        Some((name, p)) => (name, Some(port(p)?)),
        None => (text, None),
    };
    let plain = |label: &str| {
        !label.is_empty()
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    if !name.split('.').all(plain) {
        return None;
    }
    Some((Host::Name(name.to_ascii_lowercase()), p))
}

/// The origin of an address and what follows it (a path, a query), if the
/// address is `scheme://authority` with an authority of the forms above.
fn origin_parts(address: &str) -> Option<(Parts, &str)> {
    let (scheme, rest) = address.split_once("://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, port) = authority(&rest[..end])?;
    let default = match scheme {
        "https" => 443,
        "http" => 80,
        _ => return None,
    };
    Some((
        Parts {
            scheme: scheme.to_owned(),
            host,
            port: port.unwrap_or(default),
        },
        &rest[end..],
    ))
}

impl Origin {
    /// Reads an address as a person types it. A trailing slash is
    /// dropped; a path, a query or sign-in details in it are refused.
    ///
    /// # Errors
    ///
    /// `AddressError` saying what is wrong with the address.
    pub fn parse(address: &str) -> Result<Origin, AddressError> {
        let a = address.trim().trim_end_matches('/');
        if !a.contains("://") {
            return Err(AddressError(format!(
                "{address}: an address starts with https://"
            )));
        }
        let Some((parts, after)) = origin_parts(a) else {
            return Err(AddressError(format!(
                "{address}: an address is https://, the server's name and, if it has one, its port"
            )));
        };
        if !after.is_empty() {
            return Err(AddressError(format!(
                "{address}: only the server's name and port, nothing after it"
            )));
        }
        let loopback = match &parts.host {
            Host::Name(n) => n == "localhost" || n == "127.0.0.1",
            Host::V6(a) => a.is_loopback(),
        };
        if parts.scheme == "http" && !loopback {
            return Err(AddressError(format!(
                "{address}: Hearth is reached over https only"
            )));
        }
        Ok(Origin(a.to_owned()))
    }

    /// The origin as text, without a trailing slash.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether `url` is an address of this origin: the same scheme, host
    /// and port (parsed and compared part by part, never by how the text
    /// begins), followed by nothing or a path of visible characters. What
    /// a server names as its own page is checked with this before it is
    /// opened anywhere.
    #[must_use]
    pub fn holds(&self, url: &str) -> bool {
        let Some((ours, _)) = origin_parts(&self.0) else {
            return false;
        };
        let Some((theirs, after)) = origin_parts(url) else {
            return false;
        };
        ours == theirs
            && (after.is_empty() || after.starts_with('/'))
            && url.bytes().all(|b| b.is_ascii_graphic())
    }
}

/// What a request sends as its body.
#[derive(Clone)]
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

impl std::fmt::Debug for Payload<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the bytes: a sign-in's body holds the verifier.
        match self {
            Payload::None => f.write_str("None"),
            Payload::Empty => f.write_str("Empty"),
            Payload::Json(b) => write!(f, "Json({} bytes)", b.len()),
            Payload::Bytes(b) => write!(f, "Bytes({} bytes)", b.len()),
        }
    }
}

/// One request. Without file content it borrows nothing (`Call<'static>`)
/// and can be handed to another thread, as the wait is.
#[derive(Clone)]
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
    /// The time the answer's body may take once it has begun.
    pub(crate) answer_body_timeout: Duration,
    /// The answer is file content (`content_answer`): what the download
    /// limit paces.
    pub(crate) content: bool,
}

impl std::fmt::Debug for Call<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the token, and no header or query value (a condition is
        // no secret, but nothing is gained by showing them).
        f.debug_struct("Call")
            .field("method", &self.method)
            .field("path", &self.path)
            .field("token", &self.token.as_ref().map(|_| "hsd_..."))
            .field("payload", &self.payload)
            .finish_non_exhaustive()
    }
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
            answer_body_timeout: JSON_BODY_TIMEOUT,
            content: false,
        }
    }
}

impl<'a> Call<'a> {
    /// The bytes of file content this request sends (its body when that
    /// is file content): what the upload limit paces.
    pub(crate) fn content_sent(&self) -> u64 {
        match &self.payload {
            Payload::Bytes(b) => b.len() as u64,
            Payload::Json(_) | Payload::None | Payload::Empty => 0,
        }
    }

    /// Whether the answer is file content (a read of a file or a range):
    /// what the download limit paces.
    pub(crate) fn reads_content(&self) -> bool {
        // Said by the request itself. Read from the size of the answer
        // allowed, as it was, no range below the largest JSON answer
        // counted: the download limit paced nothing.
        self.content
    }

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

    /// The answer is file content of at most `bytes`: no more is read,
    /// and its time is the time that much content may take.
    pub(crate) fn content_answer(mut self, bytes: u64) -> Call<'a> {
        self.answer_limit = bytes;
        self.answer_body_timeout = body_timeout(bytes);
        self.content = true;
        self
    }

    /// The time the answer's body may take once it has begun.
    #[cfg(test)]
    pub(crate) fn body_within(mut self, t: Duration) -> Call<'a> {
        self.answer_body_timeout = t;
        self
    }

    /// A request that carries no contract version (hello only).
    pub(crate) fn unversioned(mut self) -> Call<'a> {
        self.versioned = false;
        self
    }
}

/// An answer as it came, before anything is concluded from it.
#[derive(Clone)]
pub(crate) struct Raw {
    pub(crate) status: u16,
    pub(crate) headers: HeaderMap,
    pub(crate) body: Vec<u8>,
}

impl std::fmt::Debug for Raw {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the body: a sign-in's and a rotation's answer hold a token.
        f.debug_struct("Raw")
            .field("status", &self.status)
            .field("body", &format_args!("{} bytes", self.body.len()))
            .finish_non_exhaustive()
    }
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

/// The size of file content from which a request asks the server's word
/// before it sends the body (`Expect: 100-continue`, `execute`): below
/// it, the wait for the word costs more than a refused body.
const EXPECT_CONTINUE_FROM: usize = 1 << 20;

/// The HTTP client every request goes through.
///
/// The certificates trusted are the ones built into the HTTP library's
/// TLS (the usual public authorities). There is no setting yet for an
/// operator's own authority (docs/client.md, "Not built").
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
pub(crate) fn execute(agent: &Agent, origin: &Origin, call: &Call<'_>) -> RemoteResult<Raw> {
    execute_sharing(agent, origin, call, 1)
}

/// `execute` for a request that shares the line with `sharing - 1`
/// others under way at the same time: its file content is given the
/// time of its share of the slowest line waited for
/// (`shared_body_timeout`).
fn execute_sharing(
    agent: &Agent,
    origin: &Origin,
    call: &Call<'_>,
    sharing: u64,
) -> RemoteResult<Raw> {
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
    // A file's content of some size waits for the server's word before it
    // is sent (`Expect: 100-continue`): a write Hearth refuses on its
    // condition before reading the body (8.2) is then read as that
    // refusal, which the engine plans from, never as a connection the
    // server closed under a body still being sent (a lost answer, one
    // request more to settle it, 8.5). A server that says nothing within
    // the library's wait (a second) is sent the body all the same.
    if matches!(call.payload, Payload::Bytes(b) if b.len() >= EXPECT_CONTINUE_FROM) {
        headers.push(("Expect", "100-continue".to_owned()));
    }

    // The answer begins only once the server has the whole body, and the
    // last of a body can still be on its way when the client has handed
    // it all to the system: a slow line holds megabytes in the buffers
    // between (the end-to-end stage `slowline`: a 3 MiB file at 16 KiB/s
    // was sent four times, each time waited for 90 s after it had left
    // the client). So the wait for the answer's start has the body's own
    // time on the line added.
    let answer_start = call.answer_timeout + in_flight_time(sent, sharing);
    // A content answer shares the line as the body sent does; any other
    // answer's time is its own.
    let recv_body = if call.content && sharing > 1 {
        shared_body_timeout(call.answer_limit, sharing)
    } else {
        call.answer_body_timeout
    };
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
                .timeout_send_body(Some(shared_body_timeout(sent, sharing)))
                .timeout_recv_response(Some(answer_start))
                .timeout_recv_body(Some(recv_body))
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
        (&Method::PUT, Payload::Bytes(b)) => prepared!(agent.put(&url))
            .content_type("application/octet-stream")
            .send(*b),
        // The one request that posts file content: a batch (22.2).
        (&Method::POST, Payload::Bytes(b)) => prepared!(agent.post(&url))
            .content_type(BATCH_TYPE)
            .send(*b),
        (m, _) => {
            let what = format!("no such request is built here: {m} {}", call.path);
            return Err(RemoteError::NotSent(what));
        }
    };
    let mut response = result.map_err(|e| no_answer(&e))?;
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    if headers.contains_key("content-encoding") {
        return Err(RemoteError::Lost(
            "the answer carries a content encoding".to_owned(),
        ));
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(call.answer_limit)
        .read_to_vec()
        .map_err(|e| RemoteError::Lost(format!("the answer's body was cut: {e}")))?;
    Ok(Raw {
        status,
        headers,
        body,
    })
}

/// What a request that ended without an answer says of itself: never sent,
/// where no connection was made (no address for the name, refused, not in
/// its time). Anything less certain may have reached Hearth.
pub(crate) fn no_answer(e: &ureq::Error) -> RemoteError {
    let never_left = match e {
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => true,
        ureq::Error::Timeout(t) => matches!(t, ureq::Timeout::Resolve | ureq::Timeout::Connect),
        ureq::Error::Io(e) => e.kind() == std::io::ErrorKind::ConnectionRefused,
        _ => false,
    };
    if never_left {
        RemoteError::NotSent(e.to_string())
    } else {
        RemoteError::Lost(e.to_string())
    }
}

/// Sends several requests, up to `at_once` of them under way together,
/// each as `execute` sends it alone but with the time of its share of the
/// line (`shared_body_timeout`). The answers come in the
/// order of `calls`. The requests are independent: one that fails says
/// nothing of the others, and they reach the server in any order.
pub(crate) fn execute_many(
    agent: &Agent,
    origin: &Origin,
    calls: &[Call<'_>],
    at_once: usize,
) -> Vec<RemoteResult<Raw>> {
    let workers = at_once.min(calls.len());
    if workers <= 1 {
        return calls.iter().map(|c| execute(agent, origin, c)).collect();
    }
    // Every request is given the time of its share of the line: as many
    // as go at once share it.
    let sharing = u64::try_from(workers).unwrap_or(u64::MAX);
    let next = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<RemoteResult<Raw>>>> =
        calls.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(call) = calls.get(i) else {
                        break;
                    };
                    let answer = execute_sharing(agent, origin, call, sharing);
                    *slots[i].lock().unwrap_or_else(PoisonError::into_inner) = Some(answer);
                }
            });
        }
    });
    slots
        .into_iter()
        .map(|slot| {
            slot.into_inner()
                .unwrap_or_else(PoisonError::into_inner)
                .unwrap_or_else(|| Err(RemoteError::NotSent("the request was not made".to_owned())))
        })
        .collect()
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
    let problem: WProblem = match wire::parse(&raw.body) {
        Ok(p) => p,
        Err(e) => {
            return unreadable_refusal(
                raw.status,
                format!("a refusal without a readable body: {e}"),
                retry_after_s,
            );
        }
    };
    refusal_of(raw.status, problem, retry_after_s)
}

/// A refusal Hearth gave, but not in the contract's shape: acted on by
/// its status class alone (1.8), as an unknown code is.
fn unreadable_refusal(status: u16, why: String, retry_after_s: Option<u64>) -> RemoteError {
    RemoteError::Api(Box::new(ApiError {
        status,
        code: ErrorCode::parse("", status),
        message: why,
        details: Details::default(),
        retry_after_s,
    }))
}

/// The core's error for a refusal read from its body (1.8), under the
/// status it came with: an answer's own, or the status of one file's
/// outcome in a batch (22.2, 22.3), which carries the same body.
pub(crate) fn refusal_of(
    status: u16,
    problem: WProblem,
    retry_after_s: Option<u64>,
) -> RemoteError {
    if problem.status != status {
        return unreadable_refusal(
            status,
            format!(
                "a refusal whose body says {} under status {status}",
                problem.status
            ),
            retry_after_s,
        );
    }
    let code = ErrorCode::parse(&problem.code, status);
    let message = problem.message.clone();
    match problem.details() {
        Ok(details) => RemoteError::Api(Box::new(ApiError {
            status,
            code,
            message,
            details,
            retry_after_s,
        })),
        // The code stands, whatever is wrong with the facts beside it (a
        // key of another type, an id not in its written form): facts that
        // cannot be read are not passed on, none of them.
        Err(e) => RemoteError::Api(Box::new(ApiError {
            status,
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

    /// Review of 2026-12-10, M1: four requests of 8 MiB at once on a line
    /// of 16 KiB/s need 2,048 s; each was given 572 s and all four timed
    /// out. Each is now given the time of its share.
    #[test]
    fn requests_under_way_together_are_each_given_their_share_of_the_slowest_line() {
        let eight = 8u64 << 20;
        let line = SLOWEST_BYTES_PER_S;
        assert_eq!(shared_body_timeout(eight, 1), body_timeout(eight));
        assert_eq!(shared_body_timeout(eight, 0), body_timeout(eight));
        let four = shared_body_timeout(eight, 4);
        assert!(four >= Duration::from_secs(4 * eight / line), "{four:?}");
        assert_eq!(
            four,
            BODY_TIMEOUT_BASE + Duration::from_secs(4 * eight / line)
        );
        assert_eq!(shared_body_timeout(u64::MAX, 4), body_timeout(u64::MAX));
        // The answer's start is waited for the body's time on the line
        // besides: 3 MiB alone at 16 KiB/s is 192 s more.
        assert_eq!(in_flight_time(3 << 20, 1), Duration::from_secs(192));
        assert_eq!(in_flight_time(3 << 20, 4), Duration::from_secs(768));
        assert_eq!(in_flight_time(0, 4), Duration::ZERO);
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
        assert!(Origin::parse("https://[2001:db8::7]").is_ok());
        assert!(Origin::parse("https://hearth.example:8443").is_ok());
        assert!(Origin::parse("http://hearth.example").is_err());
        assert!(Origin::parse("http://[2001:db8::7]").is_err());
        assert!(Origin::parse("http://127.0.0.1.evil.example").is_err());
        assert!(Origin::parse("https://user@hearth.example").is_err());
        assert!(Origin::parse("https://hearth.example/path").is_err());
        assert!(Origin::parse("hearth.example").is_err());
        assert!(Origin::parse("ftp://hearth.example").is_err());
    }

    /// Note 31 of the review of 2026-11-27: `http://[::1]evil.example`
    /// passed as a loopback address, the host read up to the bracket and
    /// the rest kept.
    #[test]
    fn note_31_an_authority_is_a_host_and_a_port_and_nothing_else() {
        for bad in [
            "http://[::1]evil.example",
            "http://[::1]evil.example:80",
            "http://[::1]:80evil",
            "http://[::1",
            "http://[localhost]",
            "http://localhost:",
            "http://localhost:80a",
            "http://localhost:0",
            "http://localhost:65536",
            "http://localhost:000080",
            "http://local:host:80",
            "https://",
            "https://.example",
            "https://hearth..example",
            "https://hearth.example:443:443",
            "https://[::1]]",
            "https://hearth.example?x",
            "https://hearth.example#x",
            "https://hearth example",
        ] {
            assert!(Origin::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_page_is_of_the_origin_only_by_scheme_host_and_port() {
        let o = Origin::parse("https://hearth.example").unwrap();
        assert!(o.holds("https://hearth.example/connect/g_5Yb2r0yG3dZx1mQ8t7Kc9A"));
        assert!(o.holds("https://hearth.example:443/connect/g_1"));
        assert!(o.holds("https://HEARTH.example/connect/g_1"));
        assert!(o.holds("https://hearth.example"));
        for other in [
            "https://hearth.example.evil.test/connect/g_1",
            "https://hearth.example@evil.test/connect/g_1",
            "https://hearth.example:8443/connect/g_1",
            "http://hearth.example/connect/g_1",
            "https://evil.test/https://hearth.example/",
            "https://hearth.example/connect/g 1",
            "https://hearth.example/connect/g_1\n--help",
            "file:///etc/passwd",
            "/connect/g_1",
            "--version",
            "",
        ] {
            assert!(!o.holds(other), "{other}");
        }
        let local = Origin::parse("http://127.0.0.1:18930").unwrap();
        assert!(local.holds("http://127.0.0.1:18930/connect/g_1"));
        assert!(!local.holds("http://127.0.0.1:18931/connect/g_1"));
        assert!(!local.holds("http://localhost:18930/connect/g_1"));
    }

    /// Finding 7 of the review of 2026-11-27: the time for an answer's
    /// body was computed from the largest body accepted (64 MiB for every
    /// JSON answer: 69 minutes).
    #[test]
    fn finding_7_a_body_is_given_the_time_of_what_is_expected() {
        let json = Call::new(Method::GET, "/api/v1/sync/mounts".into());
        assert_eq!(json.answer_body_timeout, Duration::from_secs(120));
        let content =
            Call::new(Method::GET, "/api/v1/sync/files/1/content".into()).content_answer(8 << 20);
        assert_eq!(content.answer_limit, 8 << 20);
        // 60 s and 8 MiB at 16 KiB/s.
        assert_eq!(content.answer_body_timeout, Duration::from_secs(60 + 512));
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

    /// Note 28 of the review of 2026-11-27: a refusal whose details had a
    /// key of another type lost its code with them.
    #[test]
    fn note_28_a_refusal_keeps_its_code_when_its_details_cannot_be_read() {
        for details in [
            r#"{"missing":"three"}"#,
            r#"{"entry":{"id":"not an id"}}"#,
            r#"{"lock":7}"#,
            "[1,2]",
        ] {
            let body = format!(
                r#"{{"status":409,"code":"upload_incomplete","message":"m","details":{details}}}"#
            );
            let RemoteError::Api(a) = judge(raw(409, Some("a"), &body), Some("a")).unwrap_err()
            else {
                panic!("not a refusal");
            };
            assert_eq!(
                a.code,
                ErrorCode::parse("upload_incomplete", 409),
                "{details}"
            );
            assert_eq!(a.details, Details::default(), "{details}");
        }
    }
}
