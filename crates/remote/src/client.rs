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
//!   before.
//! - Every write carries its condition, taken from the typed arguments
//!   (the core cannot express a write without one); none is added,
//!   dropped or guessed here.
//! - A read's bytes are passed on only if the answer says they are the
//!   range asked for of the version asked for.
//! - `wait` is the only request that may be ended early, by
//!   [`WaitGate::interrupt`], and it then answers what the server answers
//!   when the time runs out: nothing new. The request left open is taken
//!   up again by the next wait with the same cursors, so an idle device
//!   still costs one open request.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hearth_sync_core::ids::{Cursor, Etag, Hash, MountId, RemoteId};
use hearth_sync_core::remote::{
    ChangesPage, Entry, EntryInfo, FileCondition, FinishAnswer, GoneReason, HaveHash, Hello,
    Mounts, MoveCondition, MoveRequest, ReadAnswer, Remote, RemoteError, RemoteResult, TreePage,
    UploadSession, UploadStart, UploadTarget, WaitAnswer,
};
use serde::de::DeserializeOwned;
use serde_json::json;
use ureq::Agent;
use ureq::http::Method;

use crate::http::{self, Call, Origin, Raw};
use crate::token::{StoredToken, TokenStore, TokenStoreError, is_sync_token};
use crate::wire::{self, WireResult};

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

/// The device as the server knows it (3.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// Its id (`d_81`).
    pub id: String,
    /// The name the person sees.
    pub name: String,
    /// `linux`, `macos`, ...
    pub platform: String,
}

impl Device {
    pub(crate) fn read(d: wire::WDevice) -> Device {
        Device {
            id: d.id,
            name: d.name,
            platform: d.platform,
        }
    }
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

/// A wait request in flight, and what it asked.
#[derive(Debug)]
struct OpenWait {
    /// The body and token it was sent with: a later wait takes it up only
    /// if it would send the same.
    body: Vec<u8>,
    token: String,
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
    gate: Arc<Gate>,
    open_wait: Option<OpenWait>,
    /// Whether the latest request got no answer from Hearth.
    unreachable: bool,
    now_s: Box<dyn Fn() -> i64 + Send>,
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
            gate: Arc::new(Gate::default()),
            open_wait: None,
            unreachable: false,
            now_s: Box::new(system_now_s),
        })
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

    /// Whether the latest request got no answer from Hearth (the network
    /// is down, or something else answered). For showing only: what to
    /// do about it is the engine's decision, from each request's result.
    #[must_use]
    pub fn unreachable(&self) -> bool {
        self.unreachable
    }

    /// Records whether a request's result was an answer from Hearth.
    fn note<R>(&mut self, result: RemoteResult<R>) -> RemoteResult<R> {
        self.unreachable = matches!(result, Err(RemoteError::Lost(_)));
        result
    }

    /// The token store, for the tests.
    #[cfg(test)]
    pub(crate) fn tokens(&self) -> &T {
        &self.tokens
    }

    /// `GET /sync/device`: this device as the server knows it.
    ///
    /// # Errors
    ///
    /// As any request (`RemoteError`).
    pub fn device(&mut self) -> RemoteResult<Device> {
        let raw = self.send(Call::new(Method::GET, format!("{API}/device")), &[200])?;
        let d: wire::WDeviceAnswer = wire::parse(&raw.body).map_err(|e| http::unreadable(&e))?;
        Ok(Device::read(d.device))
    }

    /// `PATCH /sync/device`: gives the device another name.
    ///
    /// # Errors
    ///
    /// As any request (`RemoteError`).
    pub fn rename_device(&mut self, name: &str) -> RemoteResult<Device> {
        let call = Call::new(Method::PATCH, format!("{API}/device")).json(&json!({ "name": name }));
        let raw = self.send(call, &[200])?;
        let d: wire::WDeviceAnswer = wire::parse(&raw.body).map_err(|e| http::unreadable(&e))?;
        Ok(Device::read(d.device))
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
        let result = http::execute(&self.agent, &self.origin, &call)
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
        let Some(days) = self.rotate_days else { return };
        let age_s = ((self.now_s)() - self.token.since_s).unsigned_abs();
        if age_s < u64::from(days) * 86_400 {
            return;
        }
        if self.rotate_not_before.is_some_and(|t| Instant::now() < t) {
            return;
        }
        if self.rotate().is_none() {
            self.rotate_not_before = Some(Instant::now() + ROTATE_RETRY);
        }
    }

    /// One rotation: ask, store durably, then use. None if any step
    /// failed (the old token is then still the one in use, and the server
    /// still accepts it: a new token unused never ends the old one).
    fn rotate(&mut self) -> Option<()> {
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
        self.tokens.save(&fresh).ok()?;
        self.token = fresh;
        Some(())
    }

    /// The headers of a file's condition (8.1).
    fn condition_header(condition: &FileCondition) -> (&'static str, String) {
        match condition {
            FileCondition::IfMatch(etag) => ("If-Match", quoted(etag)),
            FileCondition::IfHash(hash) => ("X-Hearth-If-Hash", hash.to_string()),
        }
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

/// An etag as a quoted strong validator (1.7). The etag was checked when
/// it was read from an answer (`wire::etag`), so it cannot hold a quote.
fn quoted(etag: &Etag) -> String {
    format!("\"{}\"", etag.as_str())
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
    let ok = (8..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'));
    if !ok {
        return Err(faulty("not an upload id"));
    }
    Ok(format!("{API}/uploads/{id}{rest}"))
}

/// A request this client will not build because an argument cannot be
/// right. Nothing was sent.
fn faulty(why: &str) -> RemoteError {
    use hearth_sync_core::remote::{ApiError, Details, ErrorCode};
    RemoteError::Api(Box::new(ApiError {
        status: 400,
        code: ErrorCode::BadRequest,
        message: format!("not sent: {why}"),
        details: Details::default(),
        retry_after_s: None,
    }))
}

/// A cursor on its way into a header: checked again, since it may come
/// from an older database.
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

/// What a content answer says, checked against what was asked (7).
fn read_answer(raw: Raw, etag: &Etag, offset: u64, len: u64) -> Result<ReadAnswer, String> {
    if raw.header("etag") != Some(quoted(etag).as_str()) {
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
        return Ok(ReadAnswer { bytes, total, hash });
    }
    let (a, b, of) = raw
        .header("content-range")
        .and_then(content_range)
        .ok_or("no Content-Range on a partial answer")?;
    if a != offset || of != total || b < a || b - a + 1 != got || got > len {
        return Err("the range answered is not the range asked for".into());
    }
    Ok(ReadAnswer {
        bytes: raw.body,
        total,
        hash,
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
        let taken_up = self
            .open_wait
            .as_ref()
            .is_some_and(|w| w.body == key && w.token == self.token.token);
        if !taken_up {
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
                .answer_within(Duration::from_secs(u64::from(wait_s)) + WAIT_GRACE);
            self.open_wait = None;
            self.spawn_wait(call, serial).map_err(RemoteError::Lost)?;
            self.open_wait = Some(OpenWait {
                body: key,
                token: self.token.token.clone(),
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
        if len == 0 {
            return Err(faulty("a read of no bytes"));
        }
        let last = offset
            .checked_add(len - 1)
            .ok_or_else(|| faulty("a range beyond any file"))?;
        let call = Call::new(Method::GET, entry_path(id, "/content")?)
            .header("If-Match", quoted(etag))
            .header("Range", format!("bytes={offset}-{last}"))
            // A server may answer the whole file to a range (200); that
            // is read only when it is not much more than was asked.
            .answer_up_to(len.saturating_add(1 << 20));
        let raw = self.send(call, &[200, 206])?;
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
    ) -> RemoteResult<Entry> {
        let call = Call::new(Method::PUT, format!("{API}/files"))
            .query("parent", parent.as_str())
            .query("name", name)
            .header("If-None-Match", "*".to_owned())
            .header("X-Hearth-Hash", hash.to_string())
            .header("X-Hearth-MTime", mtime_us.to_string())
            .header("X-Hearth-Exec", u8::from(exec).to_string())
            .bytes(body);
        self.ask(call, &[201], wire::WEntryAnswer::read)
    }

    fn replace_content(
        &mut self,
        id: &RemoteId,
        condition: &FileCondition,
        body: &[u8],
        hash: Hash,
        mtime_us: i64,
    ) -> RemoteResult<Entry> {
        let (name, value) = Self::condition_header(condition);
        let call = Call::new(Method::PUT, entry_path(id, "/content")?)
            .header(name, value)
            .header("X-Hearth-Hash", hash.to_string())
            .header("X-Hearth-MTime", mtime_us.to_string())
            .bytes(body);
        self.ask(call, &[200], wire::WEntryAnswer::read)
    }

    fn make_folder(&mut self, parent: &RemoteId, name: &str) -> RemoteResult<Entry> {
        let call = Call::new(Method::POST, format!("{API}/folders"))
            .json(&json!({ "parent": parent.as_str(), "name": name }));
        self.ask(call, &[201], wire::WEntryAnswer::read)
    }

    fn move_entry(&mut self, id: &RemoteId, req: &MoveRequest) -> RemoteResult<Entry> {
        let mut body = json!({ "parent": req.parent.as_str(), "name": req.name });
        let (field, value) = match &req.condition {
            MoveCondition::File(c) => Self::condition_field(c),
            MoveCondition::Folder(seq) => ("ifSeq", json!(seq)),
        };
        body[field] = value;
        let call = Call::new(Method::POST, entry_path(id, "/move")?).json(&body);
        self.ask(call, &[200], wire::WEntryAnswer::read)
    }

    fn copy(
        &mut self,
        id: &RemoteId,
        parent: &RemoteId,
        name: &str,
        if_hash: Hash,
    ) -> RemoteResult<Entry> {
        let call = Call::new(Method::POST, entry_path(id, "/copy")?).json(&json!({
            "parent": parent.as_str(),
            "name": name,
            "ifHash": if_hash.to_string(),
        }));
        self.ask(call, &[201], wire::WEntryAnswer::read)
    }

    fn delete_file(
        &mut self,
        id: &RemoteId,
        condition: &FileCondition,
    ) -> RemoteResult<GoneReason> {
        let (name, value) = Self::condition_header(condition);
        let call = Call::new(Method::DELETE, entry_path(id, "")?).header(name, value);
        self.ask(call, &[200], wire::WGoneAnswer::read)
    }

    fn delete_folder(
        &mut self,
        id: &RemoteId,
        unchanged_since: &Cursor,
    ) -> RemoteResult<GoneReason> {
        let call = Call::new(Method::DELETE, entry_path(id, "")?).header(
            "X-Hearth-If-Unchanged-Since",
            cursor_text(unchanged_since)?.to_owned(),
        );
        self.ask(call, &[200], wire::WGoneAnswer::read)
    }

    fn upload_start(&mut self, start: &UploadStart) -> RemoteResult<UploadSession> {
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
        self.ask(call, &[200, 201], wire::WUploadAnswer::read)
    }

    fn upload_chunk(&mut self, id: &str, n: u64, body: &[u8], hash: Hash) -> RemoteResult<()> {
        let call = Call::new(Method::PUT, upload_path(id, &format!("/{n}"))?)
            .header("X-Hearth-Hash", hash.to_string())
            .bytes(body);
        self.send(call, &[200]).map(drop)
    }

    fn upload_status(&mut self, id: &str) -> RemoteResult<UploadSession> {
        let call = Call::new(Method::GET, upload_path(id, "")?);
        self.ask(call, &[200], wire::WUploadAnswer::read)
    }

    fn upload_finish(&mut self, id: &str) -> RemoteResult<FinishAnswer> {
        let call = Call::new(Method::POST, upload_path(id, "/finish")?)
            .empty()
            .answer_within(SLOW_ANSWER);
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

    fn hashes_have(&mut self, mount: &MountId, hashes: &[Hash]) -> RemoteResult<Vec<HaveHash>> {
        let list: Vec<String> = hashes.iter().map(ToString::to_string).collect();
        let call = Call::new(Method::POST, format!("{API}/hashes/have"))
            .json(&json!({ "mount": mount.as_str(), "hashes": list }));
        self.ask(call, &[200], wire::WHave::read)
    }
}
