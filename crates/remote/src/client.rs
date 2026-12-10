//! `HttpRemote`: the core's `Remote` over HTTP, one method per request of
//! the contract, with the device's token and its rotation.
//!
//! Invariants:
//!
//! - Every request but hello carries the token that is stored at the
//!   moment the request is built. A new token is used only after the
//!   store has it durably (sync-api.md 3.4): rotation is answer, store,
//!   then use, so a crash at any point leaves a token the server accepts.
//! - A failed rotation changes nothing: the token in use stays, and the
//!   rotation is tried again later. It never fails the request it ran
//!   before. No rotation is asked of the server while the store may hold
//!   another token than the one in use (a store that failed part way):
//!   the token in use is stored again first.
//! - A rotation period of 0 days means "no rotation", as a hello without
//!   the limit does: a settled device stays quiet.
//! - Every write carries its condition, taken from the typed arguments
//!   (the core cannot express a write without one); none is added,
//!   dropped or guessed here.
//! - A read's bytes are passed on only if the answer says they are the
//!   range asked for of the version asked for.
//! - `wait` is the only request that may be ended early, by
//!   [`WaitGate::interrupt`], and it then answers what the server answers
//!   when the time runs out: nothing new. The request left open is taken
//!   up again by the next wait with the same cursors, so an idle device
//!   still costs one open request. It is taken up only while its answer
//!   can still be on its way: the seconds it asked for and `WAIT_GRACE`.
//!   After that the request is given up (its late answer, if any, is
//!   dropped) and the wait answers `Lost`, so a connection that stalled
//!   is slept through for that long at most and the engine backs off and
//!   asks anew.
//! - Nothing that holds the token derives `Debug`.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hearth_sync_core::ids::{Cursor, Etag, Hash, MountId, RemoteId};
use hearth_sync_core::remote::{
    BlocksSession, BlocksStart, ChangesPage, ChunkSend, Entry, EntryInfo, Epochs, ErrorCode,
    FileCondition, FinishAnswer, GoneReason, HaveHash, Hello, ManifestAnswer, Mounts,
    MoveCondition, MoveRequest, ReadAnswer, ReadAsk, Remote, RemoteError, RemoteResult, TreePage,
    UploadRequest, UploadSession, UploadStart, UploadTarget, WaitAnswer, WholeUpload,
};
use serde::de::DeserializeOwned;
use serde_json::json;
use ureq::Agent;
use ureq::http::Method;

use crate::http::{self, Call, Origin, Raw};
use crate::pace::Pace;
use crate::token::{StoredToken, TokenStore, TokenStoreError, is_sync_token};
use crate::wire::{self, WireResult};

/// Seconds in a day, for the rotation period.
const DAY_S: u64 = 86_400;

/// The root of every address of the API (1.1).
const API: &str = "/api/v1/sync";

/// How long after a failed rotation the next one is tried.
const ROTATE_RETRY: Duration = Duration::from_secs(3600);

/// What a 202 from a finish is taken to say when it names no time (10.5
/// says it does).
const FINISH_RETRY_S: u64 = 5;

/// How much longer than the wait asked for the server and the network are
/// given to deliver its answer.
const WAIT_GRACE: Duration = Duration::from_secs(15);

/// How long `wait` itself stays beyond the seconds asked for, so that an
/// answer sent at the last moment is still taken in the same call.
const WAIT_LINGER: Duration = Duration::from_secs(2);

/// The longest a finish or an abort is waited for: the server holds each
/// for up to 50 seconds (10.5, 10.6).
const SLOW_ANSWER: Duration = Duration::from_secs(90);

/// The `User-Agent` of sync-api.md 1.2: `hearth-sync/<version> (<os>;
/// <host>)`, where `host` says which client this is (`cli`).
#[must_use]
pub fn user_agent(version: &str, host: &str) -> String {
    format!("hearth-sync/{version} ({}; {host})", std::env::consts::OS)
}

/// The handle that ends an open wait early. Cloned to whatever learns of
/// local news (the watcher's thread, a signal, a command).
#[derive(Clone, Debug)]
pub struct WaitGate(Arc<Gate>);

impl WaitGate {
    /// Ends the wait that is open, or the next one if none is: it answers
    /// "nothing new" at once. The caller first puts its news where the
    /// host will find it, then calls this, so no news is slept through.
    pub fn interrupt(&self) {
        self.0.lock().interrupted = true;
        self.0.cv.notify_all();
    }
}

/// The state shared between `wait`, its request's thread and the gate.
#[derive(Debug, Default)]
struct Gate {
    state: Mutex<GateState>,
    cv: Condvar,
}

#[derive(Debug, Default)]
struct GateState {
    /// An interrupt not yet taken by a wait.
    interrupted: bool,
    /// The number of the request whose answer `wait` will take.
    current: u64,
    /// That request's answer, once it has come.
    finished: Option<Result<Raw, String>>,
}

impl Gate {
    /// The state. A thread that panicked while holding it left it whole
    /// (every change is one assignment), so a poisoned lock is still
    /// read.
    fn lock(&self) -> MutexGuard<'_, GateState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A wait request in flight, and what it asked. No `Debug` but the one
/// below: it holds the token.
struct OpenWait {
    /// The body and token it was sent with: a later wait takes it up only
    /// if it would send the same.
    body: Vec<u8>,
    token: String,
    /// When its answer is overdue: sent, the seconds it asked the server
    /// to wait, and the grace.
    overdue_at: Instant,
}

impl std::fmt::Debug for OpenWait {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenWait")
            .field("overdue_at", &self.overdue_at)
            .finish_non_exhaustive()
    }
}

/// Seconds since 1970 by the system's clock.
fn system_now_s() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Hearth's sync API over HTTP for one connected device.
pub struct HttpRemote<T: TokenStore> {
    agent: Agent,
    origin: Origin,
    tokens: T,
    token: StoredToken,
    /// The instance of the latest hello (1.9); none before the first.
    instance: Option<String>,
    /// `limits.tokenRotateDays` of the latest hello.
    rotate_days: Option<u32>,
    /// No rotation is tried before this (after a failed one).
    rotate_not_before: Option<Instant>,
    /// How long after a failed rotation the next one is tried
    /// (`ROTATE_RETRY`; none in tests).
    rotate_retry: Duration,
    /// A store of a new token failed, so the store may hold either token:
    /// the one in use is stored again before anything else is asked.
    store_unsure: bool,
    gate: Arc<Gate>,
    open_wait: Option<OpenWait>,
    /// How much longer than the wait asked for an open wait's answer is
    /// taken (`WAIT_GRACE`; shorter in tests).
    wait_grace: Duration,
    /// Whether the latest request got no answer from Hearth, or one that
    /// says "later".
    failing: bool,
    now_s: Box<dyn Fn() -> i64 + Send>,
    /// The upload limit (`set_limits`): file content sent.
    up: Pace,
    /// The download limit: file content received.
    down: Pace,
}

impl<T: TokenStore> std::fmt::Debug for HttpRemote<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpRemote")
            .field("origin", &self.origin)
            .field("instance", &self.instance)
            .finish_non_exhaustive()
    }
}

impl<T: TokenStore> HttpRemote<T> {
    /// The API of the server at `origin`, for the device whose token is
    /// in `tokens`. Nothing is sent until the first request.
    ///
    /// # Errors
    ///
    /// The store's error when no token can be loaded (`Missing`: the
    /// device is not connected).
    pub fn new(
        origin: Origin,
        user_agent: &str,
        mut tokens: T,
    ) -> Result<HttpRemote<T>, TokenStoreError> {
        let token = tokens.load()?;
        Ok(HttpRemote {
            agent: http::agent(user_agent),
            origin,
            tokens,
            token,
            instance: None,
            rotate_days: None,
            rotate_not_before: None,
            rotate_retry: ROTATE_RETRY,
            store_unsure: false,
            gate: Arc::new(Gate::default()),
            open_wait: None,
            wait_grace: WAIT_GRACE,
            failing: false,
            now_s: Box::new(system_now_s),
            up: Pace::default(),
            down: Pace::default(),
        })
    }

    /// The bandwidth limits, bytes a second, each or none (the client's
    /// settings; `pace`): the next request that moves file content waits
    /// as long as the content moved before it takes at its limit.
    pub fn set_limits(&mut self, upload: Option<u64>, download: Option<u64>) {
        self.up.set(upload);
        self.down.set(download);
    }

    /// The limits in force, bytes a second (upload, download).
    #[must_use]
    pub fn limits(&self) -> (Option<u64>, Option<u64>) {
        (self.up.limit(), self.down.limit())
    }

    /// The same with another clock, for tests of the rotation.
    #[cfg(test)]
    pub(crate) fn with_clock(mut self, now_s: Box<dyn Fn() -> i64 + Send>) -> Self {
        self.now_s = now_s;
        self
    }

    /// The handle that ends an open wait early.
    #[must_use]
    pub fn wait_gate(&self) -> WaitGate {
        WaitGate(Arc::clone(&self.gate))
    }

    /// The same with a shorter grace for an open wait, for the tests of a
    /// wait that is never answered.
    #[cfg(test)]
    pub(crate) fn with_wait_grace(mut self, grace: Duration) -> Self {
        self.wait_grace = grace;
        self
    }

    /// Whether the latest request got no answer from Hearth (the network
    /// is down, or something else answered) or one that says "later" (429
    /// or a 5xx). For showing only, and only while the engine has not
    /// reached Hearth for the first time: what to do about it is the
    /// engine's decision, from each request's result.
    #[must_use]
    pub fn failing(&self) -> bool {
        self.failing
    }

    /// Records whether a request's result was an answer Hearth stands by.
    fn note<R>(&mut self, result: RemoteResult<R>) -> RemoteResult<R> {
        self.failing = match &result {
            Err(RemoteError::Lost(_)) => true,
            Err(RemoteError::Api(a)) => a.status == 429 || a.status >= 500,
            // An answer, or another instance answering: Hearth is there.
            Ok(_) | Err(RemoteError::InstanceChanged(_)) => false,
        };
        result
    }

    /// The token store, for the tests.
    #[cfg(test)]
    pub(crate) fn tokens(&self) -> &T {
        &self.tokens
    }

    /// The token store, for the tests to make it fail.
    #[cfg(test)]
    pub(crate) fn tokens_mut(&mut self) -> &mut T {
        &mut self.tokens
    }

    /// The same with another time between a failed rotation and the next,
    /// for the tests of what the next one does.
    #[cfg(test)]
    pub(crate) fn with_rotate_retry(mut self, retry: Duration) -> Self {
        self.rotate_retry = retry;
        self
    }

    /// `DELETE /sync/device`: disconnects this device. The server ends
    /// the token; the stored copy is then forgotten. Nothing on disk is
    /// touched.
    ///
    /// # Errors
    ///
    /// As any request; and a lost answer if the token could not be
    /// removed from its store afterwards.
    pub fn disconnect(&mut self) -> RemoteResult<()> {
        self.send(Call::new(Method::DELETE, format!("{API}/device")), &[204])?;
        self.tokens
            .clear()
            .map_err(|e| RemoteError::Lost(format!("disconnected, but {e}")))
    }

    // ----- sending -----

    /// Sends one request with the token and reads what its answer means.
    /// `statuses` are the successful ones the operation may give.
    fn send(&mut self, call: Call<'_>, statuses: &[u16]) -> RemoteResult<Raw> {
        self.rotate_if_due();
        let call = call.token(&self.token.token);
        // The bandwidth limits: a request that moves file content waits
        // its turn, and counts what it moved when it is done (`pace`).
        let sent = call.content_sent();
        let reads = call.reads_content();
        let wait = if sent > 0 {
            self.up.wait_at(Instant::now())
        } else if reads {
            self.down.wait_at(Instant::now())
        } else {
            Duration::ZERO
        };
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
        let result = http::execute(&self.agent, &self.origin, &call);
        if sent > 0 {
            self.up.moved(sent, Instant::now());
        }
        if reads && let Ok(raw) = &result {
            self.down.moved(raw.body.len() as u64, Instant::now());
        }
        let result = result
            .map_err(RemoteError::Lost)
            .and_then(|raw| http::judge(raw, self.instance.as_deref()))
            .and_then(|raw| http::expect(raw, statuses));
        self.note(result)
    }

    /// Sends a request and reads its JSON answer with `read`.
    fn ask<W: DeserializeOwned, R>(
        &mut self,
        call: Call<'_>,
        statuses: &[u16],
        read: impl FnOnce(W) -> WireResult<R>,
    ) -> RemoteResult<R> {
        let raw = self.send(call, statuses)?;
        wire::parse::<W>(&raw.body)
            .and_then(read)
            .map_err(|e| http::unreadable(&e))
    }

    /// Rotates the token when its days are over (3.4). Failure of any
    /// kind leaves the present token in use and is tried again later.
    fn rotate_if_due(&mut self) {
        // No period, or a period of no days: no rotation. (Read as "every
        // request", 0 would put a rotation before each wait and a settled
        // device would never be quiet.)
        let Some(days) = self.rotate_days.filter(|d| *d > 0) else {
            return;
        };
        let age_s = ((self.now_s)() - self.token.since_s).unsigned_abs();
        if age_s < u64::from(days) * DAY_S {
            return;
        }
        if self.rotate_not_before.is_some_and(|t| Instant::now() < t) {
            return;
        }
        if self.rotate().is_none() {
            self.rotate_not_before = Some(Instant::now() + self.rotate_retry);
        }
    }

    /// One rotation: ask, store durably, then use. None if any step
    /// failed (the old token is then still the one in use, and the server
    /// still accepts it: a new token unused never ends the old one).
    fn rotate(&mut self) -> Option<()> {
        if self.store_unsure {
            // An earlier store of a new token failed part way: the store
            // may hold that token, which this rotation would end on the
            // server. The token in use goes back into the store first.
            self.tokens.save(&self.token).ok()?;
            self.store_unsure = false;
        }
        let call = Call::new(Method::POST, format!("{API}/device/token/rotate"))
            .empty()
            .token(&self.token.token);
        let raw = http::execute(&self.agent, &self.origin, &call).ok()?;
        let raw = http::expect(http::judge(raw, self.instance.as_deref()).ok()?, &[200]).ok()?;
        let rotated: wire::WRotated = wire::parse(&raw.body).ok()?;
        if !is_sync_token(&rotated.token) {
            return None;
        }
        let fresh = StoredToken {
            token: rotated.token,
            since_s: (self.now_s)(),
        };
        if self.tokens.save(&fresh).is_err() {
            // Which of the two the store holds now is not known (see
            // `TokenStore::save`). The old one stays in use, which keeps
            // both good on the server.
            self.store_unsure = true;
            return None;
        }
        self.token = fresh;
        Some(())
    }

    /// The header of a file's condition (8.1).
    fn condition_header(condition: &FileCondition) -> RemoteResult<(&'static str, String)> {
        Ok(match condition {
            FileCondition::IfMatch(etag) => ("If-Match", quoted(etag)?),
            FileCondition::IfHash(hash) => ("X-Hearth-If-Hash", hash.to_string()),
        })
    }

    /// A write with the epochs of the storages its plan read
    /// (`X-Hearth-Epoch`, 8.1, feature `epoch-writes`): one line, the
    /// epochs separated by commas, exactly as the engine gave them; none
    /// at all when it gave none. Each is checked against the contract's
    /// form first (1 to 64 of `[A-Za-z0-9_-]`, at most eight): one that is
    /// not is never sent, as a cursor or an etag that is not.
    fn with_epochs<'a>(call: Call<'a>, epochs: &Epochs) -> RemoteResult<Call<'a>> {
        if epochs.is_empty() {
            return Ok(call);
        }
        let ok = |e: &String| {
            (1..=64).contains(&e.len())
                && e.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        };
        if epochs.as_slice().len() > 8 || !epochs.as_slice().iter().all(ok) {
            return Err(faulty("not the epochs' written form"));
        }
        Ok(call.header("X-Hearth-Epoch", epochs.as_slice().join(", ")))
    }

    /// The request that creates a file (9.1).
    // One argument per part of the contract's request, as the trait's.
    #[allow(clippy::too_many_arguments)]
    fn create_call<'a>(
        parent: &RemoteId,
        name: &str,
        body: &'a [u8],
        hash: Hash,
        mtime_us: i64,
        exec: bool,
        epochs: &Epochs,
    ) -> RemoteResult<Call<'a>> {
        let call = Call::new(Method::PUT, format!("{API}/files"))
            .query("parent", parent.as_str())
            .query("name", name)
            .header("If-None-Match", "*".to_owned())
            .header("X-Hearth-Hash", hash.to_string())
            .header("X-Hearth-MTime", mtime_us.to_string())
            .header("X-Hearth-Exec", u8::from(exec).to_string())
            .bytes(body);
        Self::with_epochs(call, epochs)
    }

    /// The request that replaces a file's content (9.2).
    fn replace_call<'a>(
        id: &RemoteId,
        condition: &FileCondition,
        body: &'a [u8],
        hash: Hash,
        mtime_us: i64,
        epochs: &Epochs,
    ) -> RemoteResult<Call<'a>> {
        let (name, value) = Self::condition_header(condition)?;
        let call = Call::new(Method::PUT, entry_path(id, "/content")?)
            .header(name, value)
            .header("X-Hearth-Hash", hash.to_string())
            .header("X-Hearth-MTime", mtime_us.to_string())
            .bytes(body);
        Self::with_epochs(call, epochs)
    }

    /// The request of one whole file alone, by its target, and the status
    /// that answers it.
    fn whole_call<'a>(
        file: &'a WholeUpload,
        epochs: &Epochs,
    ) -> RemoteResult<(Call<'a>, &'static [u16])> {
        match &file.target {
            UploadTarget::Create { parent, name } => Self::create_call(
                parent,
                name,
                &file.body,
                file.hash,
                file.mtime_us,
                file.exec,
                epochs,
            )
            .map(|call| (call, &[201u16][..])),
            UploadTarget::Replace {
                file: id,
                condition,
            } => Self::replace_call(id, condition, &file.body, file.hash, file.mtime_us, epochs)
                .map(|call| (call, &[200u16][..])),
        }
    }

    /// Sends several requests, up to `at_once` under way together, and
    /// reads what each answer means, in the order given; each request is
    /// sent once, with the statuses that answer it. While a bandwidth
    /// limit is set for a direction, the requests that move content in it
    /// go one at a time through `send`: the limit is kept by pacing whole
    /// requests (`pace`), which requests under way together would break.
    fn send_many(
        &mut self,
        calls: Vec<(Call<'_>, &'static [u16])>,
        at_once: usize,
    ) -> Vec<RemoteResult<Raw>> {
        let paced = calls.iter().any(|(c, _)| {
            (c.content_sent() > 0 && self.up.limit().is_some())
                || (c.reads_content() && self.down.limit().is_some())
        });
        if at_once <= 1 || calls.len() <= 1 || paced {
            return calls
                .into_iter()
                .map(|(call, statuses)| self.send(call, statuses))
                .collect();
        }
        self.rotate_if_due();
        let (calls, statuses): (Vec<Call<'_>>, Vec<&[u16]>) = calls
            .into_iter()
            .map(|(call, statuses)| (call.token(&self.token.token), statuses))
            .unzip();
        http::execute_many(&self.agent, &self.origin, &calls, at_once)
            .into_iter()
            .zip(statuses)
            .map(|(answer, statuses)| {
                let result = answer
                    .map_err(RemoteError::Lost)
                    .and_then(|raw| http::judge(raw, self.instance.as_deref()))
                    .and_then(|raw| http::expect(raw, statuses));
                self.note(result)
            })
            .collect()
    }

    /// The body field of a file's condition (8.1).
    fn condition_field(condition: &FileCondition) -> (&'static str, serde_json::Value) {
        match condition {
            FileCondition::IfMatch(etag) => ("ifMatch", json!(etag.as_str())),
            FileCondition::IfHash(hash) => ("ifHash", json!(hash.to_string())),
        }
    }

    /// The wait's request on a thread of its own, its answer left at the
    /// gate under `serial`.
    fn spawn_wait(&self, call: Call<'static>, serial: u64) -> Result<(), String> {
        let agent = self.agent.clone();
        let origin = self.origin.clone();
        let gate = Arc::clone(&self.gate);
        std::thread::Builder::new()
            .name("hearth-sync-wait".into())
            .spawn(move || {
                let result = http::execute(&agent, &origin, &call);
                let mut state = gate.lock();
                // A wait given up meanwhile (other cursors, another token)
                // has nobody to answer to.
                if state.current == serial {
                    state.finished = Some(result);
                    gate.cv.notify_all();
                }
            })
            .map(drop)
            .map_err(|e| format!("no thread for the wait: {e}"))
    }
}

/// An etag as a quoted strong validator (1.7), on its way into a header:
/// checked again here, as a cursor is, since it may come from a database
/// written by an older version. One that is not in the written form is
/// not sent.
fn quoted(etag: &Etag) -> RemoteResult<String> {
    wire::etag(etag.as_str()).map_err(|e| faulty(&e.to_string()))?;
    Ok(format!("\"{}\"", etag.as_str()))
}

/// The address of an entry, or an error if the id is not one an answer
/// could have given (ids are checked when read; this guards a caller's
/// mistake, since the id goes into the address).
fn entry_path(id: &RemoteId, rest: &str) -> RemoteResult<String> {
    wire::remote_id(id.as_str()).map_err(|e| faulty(&e.to_string()))?;
    Ok(format!("{API}/files/{}{rest}", id.as_str()))
}

/// The address of an upload session: its id is the engine's own, 8 to 64
/// characters of `[A-Za-z0-9_-]` (10.1).
fn upload_path(id: &str, rest: &str) -> RemoteResult<String> {
    if !wire::is_upload_id(id) {
        return Err(faulty("not an upload id"));
    }
    Ok(format!("{API}/uploads/{id}{rest}"))
}

/// The address of a block session (21.5): one namespace of ids with the
/// whole-file sessions'.
fn blocks_path(id: &str, rest: &str) -> RemoteResult<String> {
    if !wire::is_upload_id(id) {
        return Err(faulty("not an upload id"));
    }
    Ok(format!("{API}/blocks/uploads/{id}{rest}"))
}

/// The longest manifest answer read (21.4: 100,000 chunks are about
/// 9 MB of JSON).
const MANIFEST_LIMIT: u64 = 16 << 20;

/// A request this client will not build because an argument cannot be
/// right. Nothing was sent.
fn faulty(why: &str) -> RemoteError {
    use hearth_sync_core::remote::{ApiError, Details};
    RemoteError::Api(Box::new(ApiError {
        status: 400,
        code: ErrorCode::BadRequest,
        message: format!("not sent: {why}"),
        details: Details::default(),
        retry_after_s: None,
    }))
}

/// A cursor on its way into a header: checked again, since it may come
/// from a database written by an older version.
fn cursor_text(c: &Cursor) -> RemoteResult<&str> {
    if wire::token_text(c.as_str(), 512) {
        Ok(c.as_str())
    } else {
        Err(faulty("not a cursor"))
    }
}

/// `Content-Range: bytes a-b/total` as (a, b, total).
fn content_range(v: &str) -> Option<(u64, u64, u64)> {
    let (range, total) = v.strip_prefix("bytes ")?.split_once('/')?;
    let (a, b) = range.split_once('-')?;
    Some((a.parse().ok()?, b.parse().ok()?, total.parse().ok()?))
}

/// The request that reads one range of a file (7).
fn read_call(ask: &ReadAsk) -> RemoteResult<Call<'static>> {
    if ask.len == 0 {
        return Err(faulty("a read of no bytes"));
    }
    let last = ask
        .offset
        .checked_add(ask.len - 1)
        .ok_or_else(|| faulty("a range beyond any file"))?;
    Ok(Call::new(Method::GET, entry_path(&ask.id, "/content")?)
        .header("If-Match", quoted(&ask.etag)?)
        .header("Range", format!("bytes={}-{last}", ask.offset))
        // A server may answer the whole file to a range (200); that
        // is read only when it is not much more than was asked.
        .content_answer(ask.len.saturating_add(1 << 20)))
}

/// The most a line that describes one file of a batch takes (22.1).
const BATCH_LINE_MAX: u64 = 4096;

/// The request that reads several whole files in one answer (22.3).
fn batch_read_call(asks: &[ReadAsk]) -> RemoteResult<Call<'static>> {
    let mut files = Vec::with_capacity(asks.len());
    let mut bytes = 0u64;
    for ask in asks {
        if !ask.whole || ask.offset != 0 {
            return Err(faulty("a batch reads whole files only"));
        }
        // The id and the etag in their written forms, as in an address
        // and a header.
        entry_path(&ask.id, "")?;
        quoted(&ask.etag)?;
        files.push(json!({ "id": ask.id.as_str(), "etag": ask.etag.as_str() }));
        bytes = bytes.saturating_add(ask.len);
    }
    // The files' bytes, a line for each (a refusal's line carries the
    // present entry, 8.4) and the end line.
    let lines = BATCH_LINE_MAX.saturating_mul(asks.len() as u64 + 1);
    Ok(Call::new(Method::POST, format!("{API}/batch/content"))
        .json(&json!({ "files": files }))
        .content_answer(bytes.saturating_add(lines)))
}

/// A batch read's answer (22.3), file by file as asked: before each
/// file's bytes a line that says what follows, or the file's refusal.
/// Each file is given the answer a request of its own would have had.
/// Where the answer stops being the contract's (a cut, a line for
/// another file), that file and every later one have no answer: lost.
/// What came whole before is used: the engine checks each file by its
/// own hash and size.
fn batch_read_answers(raw: &Raw, asks: &[ReadAsk]) -> Vec<RemoteResult<ReadAnswer>> {
    let mut rest = raw.body.as_slice();
    let mut cut: Option<String> = None;
    let mut out = Vec::with_capacity(asks.len());
    for ask in asks {
        if let Some(why) = &cut {
            out.push(Err(RemoteError::Lost(why.clone())));
            continue;
        }
        match batch_read_file(&mut rest, ask) {
            Ok(answer) => out.push(answer),
            Err(why) => {
                let why = format!("a batch answer not to be used: {why}");
                out.push(Err(RemoteError::Lost(why.clone())));
                cut = Some(why);
            }
        }
    }
    out
}

/// One file of a batch read's answer, taken from the front of `rest`.
/// `Err` when what is there is not this file's part of the answer.
fn batch_read_file(rest: &mut &[u8], ask: &ReadAsk) -> Result<RemoteResult<ReadAnswer>, String> {
    let end = rest
        .iter()
        .position(|b| *b == b'\n')
        .ok_or("the answer was cut before a file's line")?;
    let (line, after) = rest.split_at(end);
    let value: serde_json::Value =
        serde_json::from_slice(line).map_err(|e| format!("a line that is not JSON: {e}"))?;
    let file: wire::WBatchFile = serde_json::from_value(value.clone())
        .map_err(|e| format!("a line that is not a file's: {e}"))?;
    if file.id != ask.id.as_str() {
        return Err("a line for another file than the one asked".into());
    }
    *rest = &after[1..];
    if file.status >= 400 {
        let problem: wire::WProblem =
            serde_json::from_value(value).map_err(|e| format!("a refusal not to be read: {e}"))?;
        let retry_after_s = problem.retry_after;
        return Ok(Err(http::refusal_of(file.status, problem, retry_after_s)));
    }
    if file.status != 200 {
        return Err(format!("a file's line with status {}", file.status));
    }
    let size = file.size.ok_or("a file's line without its size")?;
    let len = usize::try_from(size).map_err(|_| "a size beyond memory")?;
    if rest.len() < len {
        return Err("the answer was cut inside a file's bytes".into());
    }
    let (bytes, after) = rest.split_at(len);
    *rest = after;
    if file.etag.as_deref() != Some(ask.etag.as_str()) {
        // As for a read alone: bytes of another version are not this
        // read's, whatever else is right.
        return Ok(Err(RemoteError::Lost(
            "a content answer not to be used: the bytes are of another version than the one asked for"
                .into(),
        )));
    }
    let hash = match file.hash.as_deref().map(wire::hash).transpose() {
        Ok(h) => h,
        Err(e) => {
            return Ok(Err(RemoteError::Lost(format!(
                "a content answer not to be used: {e}"
            ))));
        }
    };
    Ok(Ok(ReadAnswer {
        bytes: bytes.to_vec(),
        total: size,
        hash,
        etag: ask.etag.clone(),
    }))
}

/// The framed body of an uploaded batch (22.1, 22.2): for each file a
/// line of JSON, then its bytes.
fn batch_body(files: &[WholeUpload]) -> RemoteResult<Vec<u8>> {
    let bytes: usize = files.iter().map(|f| f.body.len()).sum();
    let mut body = Vec::with_capacity(bytes + files.len() * 512);
    for f in files {
        let mut line = match &f.target {
            UploadTarget::Create { parent, name } => {
                entry_path(parent, "")?;
                json!({ "op": "create", "parent": parent.as_str(), "name": name, "exec": f.exec })
            }
            UploadTarget::Replace { file, condition } => {
                entry_path(file, "")?;
                let mut line = json!({ "op": "replace", "id": file.as_str() });
                match condition {
                    FileCondition::IfMatch(etag) => {
                        quoted(etag)?;
                        line["ifMatch"] = json!(etag.as_str());
                    }
                    FileCondition::IfHash(hash) => line["ifHash"] = json!(hash.to_string()),
                }
                line
            }
        };
        line["size"] = json!(f.body.len());
        line["hash"] = json!(f.hash.to_string());
        line["mtime"] = json!(f.mtime_us);
        // A `Value` writes itself on one line: a line feed in a name is
        // escaped.
        body.extend_from_slice(line.to_string().as_bytes());
        body.push(b'\n');
        body.extend_from_slice(&f.body);
    }
    Ok(body)
}

/// Whether a batch's own refusal says it was past the batch's limits
/// (22.2, 413 `batch_too_large`): nothing was written.
fn batch_too_large(e: &RemoteError) -> bool {
    matches!(e.code(), Some(ErrorCode::Unknown(code)) if code == "batch_too_large")
}

/// The answer of a file whose own request was never made: replaced by
/// that request's answer before anything reads it.
fn not_sent() -> RemoteError {
    RemoteError::Lost("the file's own request was not made".into())
}

/// An uploaded batch's answer (22.2): one outcome for each file, each
/// the answer a request of its own would have had. An answer that is not
/// the contract's, or speaks of another number of files, answers none of
/// them: every file's answer is lost (it may have been written). A file
/// done is done with the status its own request expects (201 for a
/// creation, 200 for a replace, 9.1 and 9.2); another is an answer that
/// cannot be true, that file's lost answer (review of 2026-12-10, S3).
fn batch_results(body: &[u8], sent: &[WholeUpload]) -> Vec<RemoteResult<Entry>> {
    let files = sent.len();
    let lost = |why: String| -> Vec<RemoteResult<Entry>> {
        (0..files)
            .map(|_| {
                Err(RemoteError::Lost(format!(
                    "a batch answer not to be used: {why}"
                )))
            })
            .collect()
    };
    let results = match wire::parse::<wire::WBatchResults>(body) {
        Ok(r) => r.results,
        Err(e) => return lost(e.to_string()),
    };
    if results.len() != files {
        return lost(format!("{} outcomes for {files} files", results.len()));
    }
    results
        .into_iter()
        .zip(sent)
        .map(|(item, file)| match wire::batch_item(item) {
            wire::BatchItem::Done(status, entry) => {
                let expected = match file.target {
                    UploadTarget::Create { .. } => 201,
                    UploadTarget::Replace { .. } => 200,
                };
                if status == expected {
                    Ok(entry)
                } else {
                    Err(RemoteError::Lost(format!(
                        "a batch answer not to be used: {status} for a write that is answered {expected}"
                    )))
                }
            }
            wire::BatchItem::Refused(status, problem) => {
                let retry_after_s = problem.retry_after;
                Err(http::refusal_of(status, problem, retry_after_s))
            }
            wire::BatchItem::Unreadable(why) => Err(RemoteError::Lost(format!(
                "a batch answer not to be used: {why}"
            ))),
        })
        .collect()
}

/// What a content answer says, checked against what was asked (7).
fn read_answer(raw: Raw, etag: &Etag, offset: u64, len: u64) -> Result<ReadAnswer, String> {
    if raw.header("etag") != Some(format!("\"{}\"", etag.as_str()).as_str()) {
        return Err("the bytes are of another version than the one asked for".into());
    }
    let total: u64 = raw
        .header("x-hearth-size")
        .and_then(|v| v.parse().ok())
        .ok_or("no X-Hearth-Size")?;
    let hash = raw
        .header("x-hearth-hash")
        .map(wire::hash)
        .transpose()
        .map_err(|e| e.to_string())?;
    let got = raw.body.len() as u64;
    if raw.status == 200 {
        // The whole file, whatever range was asked.
        if got != total {
            return Err(format!("{got} bytes of a file of {total}"));
        }
        let end = offset.saturating_add(len).min(total);
        let start = offset.min(end);
        // Both are at most `total`, the length of the body in memory.
        #[allow(clippy::cast_possible_truncation)]
        let bytes = raw.body[start as usize..end as usize].to_vec();
        return Ok(ReadAnswer {
            bytes,
            total,
            hash,
            etag: etag.clone(),
        });
    }
    let (a, b, of) = raw
        .header("content-range")
        .and_then(content_range)
        .ok_or("no Content-Range on a partial answer")?;
    // Checked arithmetic: the numbers are the server's, and a range like
    // `0-18446744073709551615` must be refused, not overflow.
    let said = b.checked_sub(a).and_then(|d| d.checked_add(1));
    if a != offset || of != total || said != Some(got) || got > len {
        return Err("the range answered is not the range asked for".into());
    }
    Ok(ReadAnswer {
        bytes: raw.body,
        total,
        hash,
        etag: etag.clone(),
    })
}

impl<T: TokenStore> Remote for HttpRemote<T> {
    fn hello(&mut self) -> RemoteResult<Hello> {
        // No sign-in and no version header (2); the answer names the
        // instance every later answer is held to.
        let call = Call::new(Method::GET, format!("{API}/hello")).unversioned();
        let result = http::execute(&self.agent, &self.origin, &call)
            .map_err(RemoteError::Lost)
            .and_then(|raw| http::judge(raw, None))
            .and_then(|raw| http::expect(raw, &[200]));
        let raw = self.note(result)?;
        let read = wire::parse::<wire::WHello>(&raw.body)
            .and_then(wire::WHello::read)
            .map_err(|e| http::unreadable(&e))?;
        if raw.header("x-hearth-instance") != Some(read.hello.instance_id.as_str()) {
            return Err(RemoteError::Lost(
                "a hello whose header and body name two instances".into(),
            ));
        }
        self.instance = Some(read.hello.instance_id.clone());
        self.rotate_days = read.token_rotate_days;
        Ok(read.hello)
    }

    fn mounts(&mut self) -> RemoteResult<Mounts> {
        let call = Call::new(Method::GET, format!("{API}/mounts"));
        self.ask(call, &[200], wire::WMounts::read)
    }

    fn changes(
        &mut self,
        mount: &MountId,
        cursor: &Cursor,
        limit: u32,
    ) -> RemoteResult<ChangesPage> {
        let call = Call::new(Method::GET, format!("{API}/changes"))
            .query("mount", mount.as_str())
            .query("cursor", cursor.as_str())
            .query("limit", &limit.to_string());
        self.ask(call, &[200], wire::WChanges::read)
    }

    fn tree(
        &mut self,
        mount: &MountId,
        root: Option<&RemoteId>,
        page: Option<&str>,
        limit: u32,
    ) -> RemoteResult<TreePage> {
        let mut call = Call::new(Method::GET, format!("{API}/tree")).query("mount", mount.as_str());
        if let Some(r) = root {
            call = call.query("root", r.as_str());
        }
        if let Some(p) = page {
            call = call.query("page", p);
        }
        call = call.query("limit", &limit.to_string());
        self.ask(call, &[200], wire::WTree::read)
    }

    fn entry(&mut self, id: &RemoteId) -> RemoteResult<EntryInfo> {
        let call = Call::new(Method::GET, entry_path(id, "")?);
        self.ask(call, &[200], wire::WEntryInfo::read)
    }

    fn wait(
        &mut self,
        cursors: &[(MountId, Cursor)],
        mounts_tag: &str,
        wait_s: u32,
    ) -> RemoteResult<WaitAnswer> {
        self.rotate_if_due();
        let quiet = || WaitAnswer {
            changed: Vec::new(),
            mounts_changed: false,
            mounts_tag: mounts_tag.to_owned(),
        };
        // What identifies the question: the cursors and the tag. The
        // seconds are left out, so a wait cut short by a timer takes up
        // the request it left open.
        let asked = json!({ "cursors": wire::cursors_object(cursors), "mountsTag": mounts_tag });
        let key = asked.to_string().into_bytes();
        let same = self
            .open_wait
            .as_ref()
            .is_some_and(|w| w.body == key && w.token == self.token.token);
        if same
            && self
                .open_wait
                .as_ref()
                .is_some_and(|w| Instant::now() >= w.overdue_at)
            && self.gate.lock().finished.is_none()
        {
            // The open request should have been answered long ago: its
            // connection is dead or stalled. It is given up, whatever it
            // may still answer goes nowhere, and the engine is told that
            // no answer came, so it backs off and asks anew.
            let mut state = self.gate.lock();
            state.current += 1;
            state.finished = None;
            drop(state);
            self.open_wait = None;
            return self.note(Err(RemoteError::Lost(
                "the open wait was not answered in its time".into(),
            )));
        }
        if !same {
            let serial = {
                let mut state = self.gate.lock();
                state.current += 1;
                state.finished = None;
                state.current
            };
            let body = json!({
                "cursors": wire::cursors_object(cursors),
                "mountsTag": mounts_tag,
                "wait": wait_s,
            });
            let call = Call::new(Method::POST, format!("{API}/wait"))
                .json(&body)
                .token(&self.token.token)
                .answer_within(Duration::from_secs(u64::from(wait_s)) + self.wait_grace);
            self.open_wait = None;
            self.spawn_wait(call, serial).map_err(RemoteError::Lost)?;
            self.open_wait = Some(OpenWait {
                body: key,
                token: self.token.token.clone(),
                overdue_at: Instant::now()
                    + Duration::from_secs(u64::from(wait_s))
                    + self.wait_grace,
            });
        }
        let deadline = Instant::now() + Duration::from_secs(u64::from(wait_s)) + WAIT_LINGER;
        let mut state = self.gate.lock();
        let result = loop {
            if let Some(r) = state.finished.take() {
                break r;
            }
            if state.interrupted {
                state.interrupted = false;
                return Ok(quiet());
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(quiet());
            }
            state = self
                .gate
                .cv
                .wait_timeout(state, left)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        };
        drop(state);
        self.open_wait = None;
        let result = result
            .map_err(RemoteError::Lost)
            .and_then(|raw| http::judge(raw, self.instance.as_deref()))
            .and_then(|raw| http::expect(raw, &[200]));
        let raw = self.note(result)?;
        // A server that is stopping ends open waits with an empty 200
        // (14.5): nothing new was said.
        if raw.body.iter().all(u8::is_ascii_whitespace) {
            return Ok(quiet());
        }
        wire::parse::<wire::WWait>(&raw.body)
            .and_then(wire::WWait::read)
            .map_err(|e| http::unreadable(&e))
    }

    fn read(
        &mut self,
        id: &RemoteId,
        etag: &Etag,
        offset: u64,
        len: u64,
    ) -> RemoteResult<ReadAnswer> {
        let ask = ReadAsk {
            id: id.clone(),
            etag: etag.clone(),
            offset,
            len,
            whole: false,
        };
        let raw = self.send(read_call(&ask)?, &[200, 206])?;
        read_answer(raw, etag, offset, len)
            .map_err(|why| RemoteError::Lost(format!("a content answer not to be used: {why}")))
    }

    fn create_file(
        &mut self,
        parent: &RemoteId,
        name: &str,
        body: &[u8],
        hash: Hash,
        mtime_us: i64,
        exec: bool,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        let call = Self::create_call(parent, name, body, hash, mtime_us, exec, epochs)?;
        self.ask(call, &[201], wire::WEntryAnswer::read)
    }

    fn replace_content(
        &mut self,
        id: &RemoteId,
        condition: &FileCondition,
        body: &[u8],
        hash: Hash,
        mtime_us: i64,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        let call = Self::replace_call(id, condition, body, hash, mtime_us, epochs)?;
        self.ask(call, &[200], wire::WEntryAnswer::read)
    }

    fn make_folder(
        &mut self,
        parent: &RemoteId,
        name: &str,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        let call = Call::new(Method::POST, format!("{API}/folders"))
            .json(&json!({ "parent": parent.as_str(), "name": name }));
        let call = Self::with_epochs(call, epochs)?;
        self.ask(call, &[201], wire::WEntryAnswer::read)
    }

    fn move_entry(
        &mut self,
        id: &RemoteId,
        req: &MoveRequest,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        let mut body = json!({ "parent": req.parent.as_str(), "name": req.name });
        let (field, value) = match &req.condition {
            MoveCondition::File(c) => Self::condition_field(c),
            MoveCondition::Folder(seq) => ("ifSeq", json!(seq)),
        };
        body[field] = value;
        let call = Call::new(Method::POST, entry_path(id, "/move")?).json(&body);
        let call = Self::with_epochs(call, epochs)?;
        self.ask(call, &[200], wire::WEntryAnswer::read)
    }

    fn copy(
        &mut self,
        id: &RemoteId,
        parent: &RemoteId,
        name: &str,
        if_hash: Hash,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        let call = Call::new(Method::POST, entry_path(id, "/copy")?).json(&json!({
            "parent": parent.as_str(),
            "name": name,
            "ifHash": if_hash.to_string(),
        }));
        let call = Self::with_epochs(call, epochs)?;
        self.ask(call, &[201], wire::WEntryAnswer::read)
    }

    fn delete_file(
        &mut self,
        id: &RemoteId,
        condition: &FileCondition,
        epochs: &Epochs,
    ) -> RemoteResult<GoneReason> {
        let (name, value) = Self::condition_header(condition)?;
        let call = Call::new(Method::DELETE, entry_path(id, "")?).header(name, value);
        let call = Self::with_epochs(call, epochs)?;
        self.ask(call, &[200], wire::WGoneAnswer::read)
    }

    fn delete_folder(
        &mut self,
        id: &RemoteId,
        unchanged_since: &Cursor,
        epochs: &Epochs,
    ) -> RemoteResult<GoneReason> {
        let call = Call::new(Method::DELETE, entry_path(id, "")?).header(
            "X-Hearth-If-Unchanged-Since",
            cursor_text(unchanged_since)?.to_owned(),
        );
        let call = Self::with_epochs(call, epochs)?;
        self.ask(call, &[200], wire::WGoneAnswer::read)
    }

    fn upload_start(
        &mut self,
        start: &UploadStart,
        epochs: &Epochs,
    ) -> RemoteResult<UploadSession> {
        upload_path(&start.id, "")?;
        let mut body = json!({
            "id": start.id,
            "size": start.size,
            "hash": start.hash.to_string(),
            "chunkSize": start.chunk_size,
            "mtime": start.mtime_us,
            "exec": start.exec,
        });
        match &start.target {
            UploadTarget::Create { parent, name } => {
                body["target"] = json!({ "parent": parent.as_str(), "name": name });
                body["ifNoneMatch"] = json!("*");
            }
            UploadTarget::Replace { file, condition } => {
                body["target"] = json!({ "file": file.as_str() });
                let (field, value) = Self::condition_field(condition);
                body[field] = value;
            }
        }
        let call = Call::new(Method::POST, format!("{API}/uploads")).json(&body);
        let call = Self::with_epochs(call, epochs)?;
        self.ask(call, &[200, 201], |a: wire::WUploadAnswer| {
            a.read(&start.id)
        })
    }

    fn upload_chunk(&mut self, id: &str, n: u64, body: &[u8], hash: Hash) -> RemoteResult<()> {
        let call = Call::new(Method::PUT, upload_path(id, &format!("/{n}"))?)
            .header("X-Hearth-Hash", hash.to_string())
            .bytes(body);
        self.send(call, &[200]).map(drop)
    }

    fn upload_many(
        &mut self,
        requests: &[UploadRequest],
        at_once: usize,
    ) -> Vec<Vec<RemoteResult<Entry>>> {
        // The batches' framed bodies first: their requests borrow them.
        let framed: Vec<Option<RemoteResult<Vec<u8>>>> = requests
            .iter()
            .map(|r| (r.files.len() > 1).then(|| batch_body(&r.files)))
            .collect();
        let mut out: Vec<Option<Vec<RemoteResult<Entry>>>> = vec![None; requests.len()];
        let mut calls = Vec::new();
        let mut sent = Vec::new();
        for (i, r) in requests.iter().enumerate() {
            let call = match (&framed[i], r.files.as_slice()) {
                (_, []) => continue,
                (Some(Ok(body)), _) => Self::with_epochs(
                    Call::new(Method::POST, format!("{API}/batch/files"))
                        .bytes(body)
                        .answer_within(SLOW_ANSWER),
                    &r.epochs,
                )
                .map(|call| (call, &[200u16][..])),
                (Some(Err(e)), _) => Err(e.clone()),
                (None, [file, ..]) => Self::whole_call(file, &r.epochs),
            };
            match call {
                Ok(call) => {
                    calls.push(call);
                    sent.push(i);
                }
                // Not sent: every file of the request is told why.
                Err(e) => out[i] = Some(r.files.iter().map(|_| Err(e.clone())).collect()),
            }
        }
        let mut too_large = Vec::new();
        for (answer, i) in self.send_many(calls, at_once).into_iter().zip(sent) {
            let files = requests[i].files.len();
            out[i] = Some(match answer {
                // Past the batch's own limits nothing was written: the
                // files go alone (22.2), never to a session for it.
                Err(e) if files > 1 && batch_too_large(&e) => {
                    too_large.push(i);
                    continue;
                }
                // The whole request failed: each file's request did.
                Err(e) => (0..files).map(|_| Err(e.clone())).collect(),
                Ok(raw) if files == 1 => vec![
                    wire::parse::<wire::WEntryAnswer>(&raw.body)
                        .and_then(wire::WEntryAnswer::read)
                        .map_err(|e| http::unreadable(&e)),
                ],
                Ok(raw) => batch_results(&raw.body, &requests[i].files),
            });
        }
        if !too_large.is_empty() {
            let mut calls = Vec::new();
            let mut at = Vec::new();
            for i in too_large {
                let files = &requests[i].files;
                let mut answers: Vec<RemoteResult<Entry>> =
                    files.iter().map(|_| Err(not_sent())).collect();
                for (j, file) in files.iter().enumerate() {
                    match Self::whole_call(file, &requests[i].epochs) {
                        Ok(call) => {
                            calls.push(call);
                            at.push((i, j));
                        }
                        Err(e) => answers[j] = Err(e),
                    }
                }
                out[i] = Some(answers);
            }
            for (answer, (i, j)) in self.send_many(calls, at_once).into_iter().zip(at) {
                if let Some(answers) = out[i].as_mut() {
                    answers[j] = answer.and_then(|raw| {
                        wire::parse::<wire::WEntryAnswer>(&raw.body)
                            .and_then(wire::WEntryAnswer::read)
                            .map_err(|e| http::unreadable(&e))
                    });
                }
            }
        }
        out.into_iter().map(Option::unwrap_or_default).collect()
    }

    fn read_many(
        &mut self,
        requests: &[Vec<ReadAsk>],
        at_once: usize,
    ) -> Vec<Vec<RemoteResult<ReadAnswer>>> {
        let mut out: Vec<Option<Vec<RemoteResult<ReadAnswer>>>> = vec![None; requests.len()];
        let mut calls = Vec::new();
        let mut sent = Vec::new();
        for (i, asks) in requests.iter().enumerate() {
            let call = match asks.as_slice() {
                [] => continue,
                [ask] => read_call(ask),
                many => batch_read_call(many),
            };
            match call {
                Ok(call) => {
                    calls.push((call, &[200u16, 206][..]));
                    sent.push(i);
                }
                Err(e) => out[i] = Some(asks.iter().map(|_| Err(e.clone())).collect()),
            }
        }
        for (answer, i) in self.send_many(calls, at_once).into_iter().zip(sent) {
            let asks = &requests[i];
            out[i] =
                Some(match (answer, asks.as_slice()) {
                    (Err(e), _) => asks.iter().map(|_| Err(e.clone())).collect(),
                    (Ok(raw), [ask]) => vec![
                        read_answer(raw, &ask.etag, ask.offset, ask.len).map_err(|why| {
                            RemoteError::Lost(format!("a content answer not to be used: {why}"))
                        }),
                    ],
                    (Ok(raw), many) => batch_read_answers(&raw, many),
                });
        }
        out.into_iter().map(Option::unwrap_or_default).collect()
    }

    fn send_chunks(&mut self, chunks: &[ChunkSend], at_once: usize) -> Vec<RemoteResult<()>> {
        let mut out: Vec<Option<RemoteResult<()>>> = vec![None; chunks.len()];
        let mut calls = Vec::new();
        let mut sent = Vec::new();
        for (i, c) in chunks.iter().enumerate() {
            let path = if c.blocks {
                blocks_path(&c.session, &format!("/chunks/{}", c.index))
            } else {
                upload_path(&c.session, &format!("/{}", c.index))
            };
            match path {
                Ok(path) => {
                    let call = Call::new(Method::PUT, path)
                        .header("X-Hearth-Hash", c.hash.to_string())
                        .bytes(&c.body);
                    calls.push((call, &[200u16][..]));
                    sent.push(i);
                }
                Err(e) => out[i] = Some(Err(e)),
            }
        }
        for (answer, i) in self.send_many(calls, at_once).into_iter().zip(sent) {
            out[i] = Some(answer.map(drop));
        }
        out.into_iter()
            .map(|a| a.unwrap_or_else(|| Err(RemoteError::Lost("the chunk was not sent".into()))))
            .collect()
    }

    fn upload_status(&mut self, id: &str) -> RemoteResult<UploadSession> {
        let call = Call::new(Method::GET, upload_path(id, "")?);
        self.ask(call, &[200], |a: wire::WUploadAnswer| a.read(id))
    }

    fn upload_finish(&mut self, id: &str, epochs: &Epochs) -> RemoteResult<FinishAnswer> {
        let call = Call::new(Method::POST, upload_path(id, "/finish")?)
            .empty()
            .answer_within(SLOW_ANSWER);
        let call = Self::with_epochs(call, epochs)?;
        let raw = self.send(call, &[200, 201, 202])?;
        let retry = raw.retry_after_s().unwrap_or(FINISH_RETRY_S);
        wire::parse::<wire::WFinish>(&raw.body)
            .and_then(|f| f.read(raw.status, retry))
            .map_err(|e| http::unreadable(&e))
    }

    fn upload_abort(&mut self, id: &str) -> RemoteResult<()> {
        let call = Call::new(Method::DELETE, upload_path(id, "")?).answer_within(SLOW_ANSWER);
        self.send(call, &[204]).map(drop)
    }

    fn ack(&mut self, cursors: &[(MountId, Cursor)]) -> RemoteResult<()> {
        for (_, c) in cursors {
            cursor_text(c)?;
        }
        let call = Call::new(Method::POST, format!("{API}/ack"))
            .json(&json!({ "cursors": wire::cursors_object(cursors) }));
        self.send(call, &[204]).map(drop)
    }

    fn hashes_have(&mut self, mount: &MountId, hashes: &[Hash]) -> RemoteResult<Vec<HaveHash>> {
        let list: Vec<String> = hashes.iter().map(ToString::to_string).collect();
        let call = Call::new(Method::POST, format!("{API}/hashes/have"))
            .json(&json!({ "mount": mount.as_str(), "hashes": list }));
        self.ask(call, &[200], wire::WHave::read)
    }

    fn blocks_start(
        &mut self,
        start: &BlocksStart,
        epochs: &Epochs,
    ) -> RemoteResult<BlocksSession> {
        blocks_path(&start.id, "")?;
        let m = start.manifest.to_parts();
        let mut body = json!({
            "id": start.id,
            "manifest": {
                "chunker": m.chunker,
                "size": m.size,
                "hash": m.hash,
                "hashes": m.hashes,
                "sizes": m.sizes,
            },
            "mtime": start.mtime_us,
            "exec": start.exec,
        });
        match &start.target {
            UploadTarget::Create { parent, name } => {
                body["target"] = json!({ "parent": parent.as_str(), "name": name });
                body["ifNoneMatch"] = json!("*");
            }
            UploadTarget::Replace { file, condition } => {
                body["target"] = json!({ "file": file.as_str() });
                let (field, value) = Self::condition_field(condition);
                body[field] = value;
            }
        }
        // Hearth looks for each chunk in the target's mount when it
        // starts (21.6): for a large file that may take a while.
        let call = Call::new(Method::POST, format!("{API}/blocks/uploads"))
            .json(&body)
            .answer_within(SLOW_ANSWER);
        let call = Self::with_epochs(call, epochs)?;
        self.ask(call, &[200, 201], |a: wire::WBlocksAnswer| {
            a.read(&start.id)
        })
    }

    fn blocks_chunk(&mut self, id: &str, index: u64, body: &[u8], hash: Hash) -> RemoteResult<()> {
        let call = Call::new(Method::PUT, blocks_path(id, &format!("/chunks/{index}"))?)
            .header("X-Hearth-Hash", hash.to_string())
            .bytes(body);
        self.send(call, &[200]).map(drop)
    }

    fn blocks_status(&mut self, id: &str) -> RemoteResult<BlocksSession> {
        let call = Call::new(Method::GET, blocks_path(id, "")?).answer_within(SLOW_ANSWER);
        self.ask(call, &[200], |a: wire::WBlocksAnswer| a.read(id))
    }

    fn blocks_finish(&mut self, id: &str, epochs: &Epochs) -> RemoteResult<FinishAnswer> {
        let call = Call::new(Method::POST, blocks_path(id, "/finish")?)
            .empty()
            .answer_within(SLOW_ANSWER);
        let call = Self::with_epochs(call, epochs)?;
        let raw = self.send(call, &[200, 201, 202])?;
        let retry = raw.retry_after_s().unwrap_or(FINISH_RETRY_S);
        wire::parse::<wire::WFinish>(&raw.body)
            .and_then(|f| f.read(raw.status, retry))
            .map_err(|e| http::unreadable(&e))
    }

    fn blocks_abort(&mut self, id: &str) -> RemoteResult<()> {
        let call = Call::new(Method::DELETE, blocks_path(id, "")?).answer_within(SLOW_ANSWER);
        self.send(call, &[204]).map(drop)
    }

    fn manifest(&mut self, id: &RemoteId, etag: &Etag) -> RemoteResult<ManifestAnswer> {
        let call = Call::new(Method::GET, entry_path(id, "/manifest")?)
            .header("If-Match", quoted(etag)?)
            .content_answer(MANIFEST_LIMIT);
        let raw = self.send(call, &[200, 202])?;
        wire::parse::<wire::WManifestAnswer>(&raw.body)
            .and_then(|a| a.read(raw.status))
            .map_err(|e| http::unreadable(&e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Finding 6 of the review of 2026-11-27: `OpenWait` printed the token
    /// it was sent with.
    #[test]
    fn finding_6_an_open_wait_never_shows_its_token() {
        let open = OpenWait {
            body: br#"{"cursors":{"home":"c1.abc"}}"#.to_vec(),
            token: "hsd_Q0x0b0mVZ1o1mKf2y8cQ3n9s0W7t5u4e2r1a6d8f0gH".into(),
            overdue_at: Instant::now(),
        };
        assert!(!format!("{open:?}").contains("Q0x0"));
    }
}
