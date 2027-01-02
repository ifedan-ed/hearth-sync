//! Tests of the HTTP client against a small scripted server on a loopback
//! socket: what goes over the wire for each operation, what each kind of
//! answer becomes, the rotation's order, and the wait that is ended early.
//! The contract's own behaviour is the server's to prove; here the server
//! answers what each test tells it to.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use hearth_sync_core::ids::{Cursor, Etag, Hash, MountId, RemoteId};
use hearth_sync_core::remote::{
    ChunkSend, Epochs, ErrorCode, FileCondition, FinishAnswer, GoneReason, MoveCondition,
    MoveRequest, ReadAsk, Remote, RemoteError, UploadRequest, UploadStart, UploadTarget,
    WholeUpload,
};
use sha2::Digest;

use crate::token::{MemTokenStore, StoredToken};
use crate::{Approval, GrantError, HttpRemote, Origin, Poll, SignIn};

const INSTANCE: &str = "0b6f6a0e-3f0e-4c57-9a55-0e3c2f6d1b7a";
const TOKEN: &str = "hsd_Q0x0b0mVZ1o1mKf2y8cQ3n9s0W7t5u4e2r1a6d8f0gH";
const TOKEN_2: &str = "hsd_R0x0b0mVZ1o1mKf2y8cQ3n9s0W7t5u4e2r1a6d8f0gH";
const UA: &str = "hearth-sync/0.0.0 (linux; test)";
const HASH: &str = "sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

/// A request as the server saw it.
#[derive(Clone, Debug)]
struct Seen {
    method: String,
    /// Path and query as sent.
    target: String,
    /// Header names in lower case.
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }

    fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).unwrap()
    }
}

/// What the server answers.
#[derive(Clone, Debug)]
struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    /// Held back this long before it is sent.
    after: Duration,
    /// The body is held back this long after the headers went out.
    body_after: Duration,
    /// Only this many bytes of the body are sent before the connection is
    /// closed (the length announced is the whole body's).
    cut_at: Option<usize>,
}

impl Reply {
    /// A JSON answer of this instance.
    fn json(status: u16, body: &str) -> Reply {
        Reply {
            status,
            headers: vec![("X-Hearth-Instance".into(), INSTANCE.into())],
            body: body.as_bytes().to_vec(),
            after: Duration::ZERO,
            body_after: Duration::ZERO,
            cut_at: None,
        }
    }

    fn body_after(mut self, d: Duration) -> Reply {
        self.body_after = d;
        self
    }

    fn cut_at(mut self, bytes: usize) -> Reply {
        self.cut_at = Some(bytes);
        self
    }

    fn header(mut self, name: &str, value: &str) -> Reply {
        self.headers.push((name.into(), value.into()));
        self
    }

    fn without_instance(mut self) -> Reply {
        self.headers.retain(|(n, _)| n != "X-Hearth-Instance");
        self
    }

    fn after(mut self, d: Duration) -> Reply {
        self.after = d;
        self
    }
}

type Handler = dyn Fn(&Seen) -> Reply + Send + Sync;

/// The scripted server. Its threads end with the test's process.
struct Server {
    origin: Origin,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Server {
    fn start(handler: impl Fn(&Seen) -> Reply + Send + Sync + 'static) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = Origin::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let handler: Arc<Handler> = Arc::new(handler);
        let log = Arc::clone(&seen);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let handler = Arc::clone(&handler);
                let log = Arc::clone(&log);
                std::thread::spawn(move || connection(stream, &*handler, &log));
            }
        });
        Server { origin, seen }
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    /// The requests to one path (without its query), in order.
    fn to(&self, path: &str) -> Vec<Seen> {
        self.seen()
            .into_iter()
            .filter(|s| s.target.split('?').next() == Some(path))
            .collect()
    }

    fn remote(&self) -> HttpRemote<MemTokenStore> {
        self.remote_with(MemTokenStore {
            token: Some(StoredToken {
                token: TOKEN.into(),
                since_s: 1_000_000,
            }),
            ..MemTokenStore::default()
        })
    }

    fn remote_with(&self, tokens: MemTokenStore) -> HttpRemote<MemTokenStore> {
        HttpRemote::new(self.origin.clone(), UA, tokens).unwrap()
    }
}

/// Serves one connection: requests one after another until it closes.
fn connection(stream: TcpStream, handler: &Handler, log: &Mutex<Vec<Seen>>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut stream = stream;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        let mut parts = line.split_whitespace();
        let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
            return;
        };
        let mut headers = BTreeMap::new();
        loop {
            let mut h = String::new();
            if reader.read_line(&mut h).unwrap_or(0) == 0 {
                return;
            }
            let h = h.trim_end();
            if h.is_empty() {
                break;
            }
            if let Some((n, v)) = h.split_once(':') {
                headers.insert(n.trim().to_ascii_lowercase(), v.trim().to_owned());
            }
        }
        let len: usize = headers
            .get("content-length")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let mut body = vec![0u8; len];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let seen = Seen {
            method: method.to_owned(),
            target: target.to_owned(),
            headers,
            body,
        };
        log.lock().unwrap().push(seen.clone());
        let reply = handler(&seen);
        std::thread::sleep(reply.after);
        let mut out = format!("HTTP/1.1 {} X\r\n", reply.status);
        for (n, v) in &reply.headers {
            let _ = write!(out, "{n}: {v}\r\n");
        }
        let _ = write!(out, "Content-Length: {}\r\n\r\n", reply.body.len());
        if stream.write_all(out.as_bytes()).is_err() {
            return;
        }
        std::thread::sleep(reply.body_after);
        if let Some(n) = reply.cut_at {
            let _ = stream.write_all(&reply.body[..n]);
            let _ = stream.shutdown(std::net::Shutdown::Both);
            return;
        }
        if stream.write_all(&reply.body).is_err() {
            return;
        }
    }
}

fn hello_body(rotate_days: Option<u32>) -> String {
    let rotate = rotate_days.map_or(String::new(), |d| format!(r#","tokenRotateDays":{d}"#));
    format!(
        r#"{{"instanceId":"{INSTANCE}","name":"Hearth","api":{{"min":1,"max":1}},
        "features":["feed","wait","uploads","hashes"],
        "limits":{{"pageMax":1000,"waitMax":55,"bodyMax":52428800,"chunkMin":1048576,
        "chunkMax":52428800,"chunksMax":10000,"uploadTtl":86400,"nameBytesMax":250,
        "hashesMax":1000,"goneDays":90{rotate}}},"time":1}}"#
    )
}

fn entry_body(id: &str, etag: &str) -> String {
    format!(
        r#"{{"entry":{{"id":"{id}","parent":"77","name":"a.txt","type":"file","size":4,
        "mtime":5,"etag":"{etag}","hash":"{HASH}","exec":false,"perms":null,"crypt":null,
        "seq":9}}}}"#
    )
}

fn hash() -> Hash {
    Hash::parse(HASH).unwrap()
}

fn cursors() -> Vec<(MountId, Cursor)> {
    vec![(MountId("home".into()), Cursor("c1.abc".into()))]
}

const QUIET_WAIT: &str = r#"{"changed":[],"mountsChanged":false,"mountsTag":"m_1"}"#;

#[test]
fn every_request_but_hello_carries_the_version_and_the_token() {
    let server = Server::start(|s| match s.target.as_str() {
        "/api/v1/sync/hello" => Reply::json(200, &hello_body(None)),
        _ => Reply::json(200, r#"{"mountsTag":"m_1","mounts":[]}"#),
    });
    let mut r = server.remote();
    let hello = r.hello().unwrap();
    assert_eq!(hello.instance_id, INSTANCE);
    assert_eq!(hello.limits.body_max, 52_428_800);
    r.mounts().unwrap();
    let seen = server.seen();
    assert_eq!(seen[0].header("x-hearth-sync-api"), None);
    assert_eq!(seen[0].header("authorization"), None);
    assert_eq!(seen[0].header("user-agent"), Some(UA));
    assert_eq!(seen[1].header("x-hearth-sync-api"), Some("1"));
    assert_eq!(
        seen[1].header("authorization"),
        Some(format!("Bearer {TOKEN}").as_str())
    );
    assert_eq!(seen[1].header("user-agent"), Some(UA));
    // No content encoding is offered: bytes are the file's own (1.1).
    assert_eq!(seen[1].header("accept-encoding"), None);
}

#[test]
fn a_create_carries_its_condition_hash_time_and_bit() {
    let server = Server::start(|_| Reply::json(201, &entry_body("812", "e1")));
    let mut r = server.remote();
    let e = r
        .create_file(
            &RemoteId("77".into()),
            "a b&c.txt",
            b"test",
            hash(),
            5,
            true,
            &Epochs::none(),
        )
        .unwrap();
    assert_eq!(e.id, RemoteId("812".into()));
    let s = &server.seen()[0];
    assert_eq!(s.method, "PUT");
    assert_eq!(s.target, "/api/v1/sync/files?parent=77&name=a%20b%26c.txt");
    assert_eq!(s.header("if-none-match"), Some("*"));
    assert_eq!(s.header("x-hearth-hash"), Some(HASH));
    assert_eq!(s.header("x-hearth-mtime"), Some("5"));
    assert_eq!(s.header("x-hearth-exec"), Some("1"));
    assert_eq!(s.header("content-length"), Some("4"));
    assert_eq!(s.header("content-type"), Some("application/octet-stream"));
    assert_eq!(s.body, b"test");
}

/// Contract 8.1 (feature `epoch-writes`): every write that changes a
/// mount carries exactly the epochs it is given in one `X-Hearth-Epoch`
/// line, and none when it is given none; a chunk takes none; an epoch not
/// in the contract's form is never sent.
#[test]
fn every_write_carries_exactly_the_epochs_it_is_given() {
    let server = Server::start(|s| match (s.method.as_str(), s.target.as_str()) {
        ("DELETE", _) => Reply::json(200, r#"{"gone":{"id":"812","seq":10,"reason":"trashed"}}"#),
        ("POST", "/api/v1/sync/folders") | ("PUT", "/api/v1/sync/files?parent=77&name=a") => {
            Reply::json(201, &entry_body("812", "e2"))
        }
        ("POST", t) if t.ends_with("/copy") => Reply::json(201, &entry_body("813", "e3")),
        _ => Reply::json(200, &entry_body("812", "e2")),
    });
    let mut r = server.remote();
    let two = Epochs::of(["e_91aa03c5d2f0".to_owned(), "e_4f0c2a9d1b7e".to_owned()]);
    let one = Epochs::of(["e_4f0c2a9d1b7e".to_owned()]);
    let id = RemoteId("812".into());
    let home = RemoteId("77".into());
    r.create_file(&home, "a", b"t", hash(), 5, false, &one)
        .unwrap();
    r.replace_content(&id, &FileCondition::IfHash(hash()), b"t", hash(), 6, &one)
        .unwrap();
    r.make_folder(&home, "d", &one).unwrap();
    r.move_entry(
        &id,
        &MoveRequest {
            parent: home.clone(),
            name: "b".into(),
            condition: MoveCondition::File(FileCondition::IfHash(hash())),
        },
        &two,
    )
    .unwrap();
    r.copy(&id, &home, "c", hash(), &two).unwrap();
    r.delete_file(&id, &FileCondition::IfHash(hash()), &one)
        .unwrap();
    r.delete_folder(&home, &Cursor("c1.abc".into()), &Epochs::none())
        .unwrap();
    let headers: Vec<Option<String>> = server
        .seen()
        .iter()
        .map(|s| s.header("x-hearth-epoch").map(str::to_owned))
        .collect();
    let (o, t) = (
        Some("e_4f0c2a9d1b7e".to_owned()),
        Some("e_4f0c2a9d1b7e, e_91aa03c5d2f0".to_owned()),
    );
    assert_eq!(
        headers,
        vec![o.clone(), o.clone(), o.clone(), t.clone(), t, o, None]
    );
    let bad = Epochs::of(["e 1".to_owned()]);
    let before = server.seen().len();
    assert!(r.make_folder(&home, "d", &bad).is_err());
    assert_eq!(server.seen().len(), before, "not sent");
}

/// Contract 6.7: `POST /sync/ack` names each mount's cursor and takes 204.
#[test]
fn an_ack_names_each_mounts_cursor() {
    let server = Server::start(|_| Reply::json(204, ""));
    let mut r = server.remote();
    r.ack(&[
        (MountId("home".into()), Cursor("c1.aG9tZQ".into())),
        (MountId("share:7".into()), Cursor("c1.c2hhcmU".into())),
    ])
    .unwrap();
    let s = &server.seen()[0];
    assert_eq!(
        (s.method.as_str(), s.target.as_str()),
        ("POST", "/api/v1/sync/ack")
    );
    assert_eq!(
        s.json(),
        serde_json::json!({"cursors": {"home": "c1.aG9tZQ", "share:7": "c1.c2hhcmU"}})
    );
}

#[test]
fn a_replace_and_a_delete_carry_the_condition_they_were_given() {
    let server = Server::start(|s| match s.method.as_str() {
        "DELETE" => Reply::json(200, r#"{"gone":{"id":"812","seq":10,"reason":"trashed"}}"#),
        _ => Reply::json(200, &entry_body("812", "e2")),
    });
    let mut r = server.remote();
    let id = RemoteId("812".into());
    r.replace_content(
        &id,
        &FileCondition::IfMatch(Etag("e1".into())),
        b"test",
        hash(),
        6,
        &Epochs::none(),
    )
    .unwrap();
    r.replace_content(
        &id,
        &FileCondition::IfHash(hash()),
        b"test",
        hash(),
        6,
        &Epochs::none(),
    )
    .unwrap();
    let gone = r
        .delete_file(
            &id,
            &FileCondition::IfMatch(Etag("e2".into())),
            &Epochs::none(),
        )
        .unwrap();
    assert_eq!(gone, GoneReason::Trashed);
    r.delete_folder(
        &RemoteId("77".into()),
        &Cursor("c1.abc".into()),
        &Epochs::none(),
    )
    .unwrap();
    let seen = server.seen();
    assert_eq!(seen[0].target, "/api/v1/sync/files/812/content");
    assert_eq!(seen[0].header("if-match"), Some("\"e1\""));
    assert_eq!(seen[0].header("x-hearth-if-hash"), None);
    assert_eq!(seen[1].header("if-match"), None);
    assert_eq!(seen[1].header("x-hearth-if-hash"), Some(HASH));
    assert_eq!(seen[2].header("if-match"), Some("\"e2\""));
    assert_eq!(seen[3].target, "/api/v1/sync/files/77");
    assert_eq!(
        seen[3].header("x-hearth-if-unchanged-since"),
        Some("c1.abc")
    );
    assert_eq!(seen[3].header("if-match"), None);
}

#[test]
fn a_move_names_its_condition_in_the_body() {
    let server = Server::start(|_| Reply::json(200, &entry_body("812", "e3")));
    let mut r = server.remote();
    let id = RemoteId("812".into());
    for condition in [
        MoveCondition::File(FileCondition::IfMatch(Etag("e1".into()))),
        MoveCondition::File(FileCondition::IfHash(hash())),
        MoveCondition::Folder(41),
    ] {
        r.move_entry(
            &id,
            &MoveRequest {
                parent: RemoteId("77".into()),
                name: "b.txt".into(),
                condition,
            },
            &Epochs::none(),
        )
        .unwrap();
    }
    let seen = server.seen();
    assert_eq!(seen[0].target, "/api/v1/sync/files/812/move");
    assert_eq!(
        seen[0].json(),
        serde_json::json!({"parent":"77","name":"b.txt","ifMatch":"e1"})
    );
    assert_eq!(
        seen[1].json(),
        serde_json::json!({"parent":"77","name":"b.txt","ifHash":HASH})
    );
    assert_eq!(
        seen[2].json(),
        serde_json::json!({"parent":"77","name":"b.txt","ifSeq":41})
    );
}

#[test]
fn an_upload_session_is_started_sent_and_finished() {
    let server = Server::start(|s| {
        let path = s.target.as_str();
        match (s.method.as_str(), path) {
            ("POST", "/api/v1/sync/uploads") => Reply::json(
                201,
                r#"{"upload":{"id":"u_12345678","state":"open","chunks":[]}}"#,
            ),
            ("PUT", _) => Reply::json(200, r#"{"chunk":{"n":1,"size":4}}"#),
            ("GET", _) => Reply::json(
                200,
                r#"{"upload":{"id":"u_12345678","state":"open",
                    "chunks":[{"n":1,"size":4,"hash":"sha256:x"}]}}"#,
            ),
            ("POST", _) => Reply::json(202, r#"{"state":"finishing"}"#).header("Retry-After", "3"),
            _ => Reply::json(204, ""),
        }
    });
    let mut r = server.remote();
    let start = UploadStart {
        id: "u_12345678".into(),
        target: UploadTarget::Replace {
            file: RemoteId("812".into()),
            condition: FileCondition::IfMatch(Etag("e1".into())),
        },
        size: 4,
        hash: hash(),
        chunk_size: 1_048_576,
        mtime_us: 5,
        exec: false,
    };
    let session = r.upload_start(&start, &Epochs::none()).unwrap();
    assert_eq!(session.chunks, Vec::<u64>::new());
    r.upload_chunk("u_12345678", 1, b"test", hash()).unwrap();
    assert_eq!(r.upload_status("u_12345678").unwrap().chunks, vec![1]);
    assert_eq!(
        r.upload_finish("u_12345678", &Epochs::none()).unwrap(),
        FinishAnswer::Finishing(3)
    );
    r.upload_abort("u_12345678").unwrap();
    let seen = server.seen();
    assert_eq!(
        seen[0].json(),
        serde_json::json!({"id":"u_12345678","target":{"file":"812"},"size":4,"hash":HASH,
            "chunkSize":1_048_576,"mtime":5,"exec":false,"ifMatch":"e1"})
    );
    assert_eq!(seen[1].target, "/api/v1/sync/uploads/u_12345678/1");
    assert_eq!(seen[1].header("x-hearth-hash"), Some(HASH));
    assert_eq!(seen[3].target, "/api/v1/sync/uploads/u_12345678/finish");
    assert_eq!(seen[3].header("content-length"), Some("0"));
    assert_eq!(seen[4].method, "DELETE");
    // An id that could leave its place in the address is never sent.
    assert!(r.upload_status("../../files/1").is_err());
    assert_eq!(server.seen().len(), 5);
}

#[test]
fn a_new_file_by_session_says_create_only() {
    let server = Server::start(|_| {
        Reply::json(
            201,
            r#"{"upload":{"id":"u_12345678","state":"open","chunks":[]}}"#,
        )
    });
    let mut r = server.remote();
    r.upload_start(
        &UploadStart {
            id: "u_12345678".into(),
            target: UploadTarget::Create {
                parent: RemoteId("77".into()),
                name: "big.bin".into(),
            },
            size: 4,
            hash: hash(),
            chunk_size: 1_048_576,
            mtime_us: 5,
            exec: true,
        },
        &Epochs::none(),
    )
    .unwrap();
    let body = server.seen()[0].json();
    assert_eq!(body["ifNoneMatch"], "*");
    assert_eq!(
        body["target"],
        serde_json::json!({"parent":"77","name":"big.bin"})
    );
    assert!(body.get("ifMatch").is_none());
}

#[test]
fn a_range_is_passed_on_only_if_it_is_the_one_asked_for() {
    let server = Server::start(|s| {
        let reply = Reply::json(206, "")
            .header("X-Hearth-Size", "10")
            .header("X-Hearth-Hash", HASH);
        let mut reply = Reply {
            body: b"2345".to_vec(),
            ..reply
        };
        match s.target.as_str() {
            "/api/v1/sync/files/1/content" => reply
                .header("ETag", "\"e1\"")
                .header("Content-Range", "bytes 2-5/10"),
            // Another version's bytes.
            "/api/v1/sync/files/2/content" => reply
                .header("ETag", "\"e9\"")
                .header("Content-Range", "bytes 2-5/10"),
            // Another range.
            "/api/v1/sync/files/3/content" => reply
                .header("ETag", "\"e1\"")
                .header("Content-Range", "bytes 0-3/10"),
            // A compressed body.
            _ => {
                reply
                    .headers
                    .push(("Content-Encoding".into(), "gzip".into()));
                reply
                    .header("ETag", "\"e1\"")
                    .header("Content-Range", "bytes 2-5/10")
            }
        }
    });
    let mut r = server.remote();
    let etag = Etag("e1".into());
    let a = r.read(&RemoteId("1".into()), &etag, 2, 4).unwrap();
    assert_eq!(a.bytes, b"2345");
    assert_eq!(a.total, 10);
    assert_eq!(a.hash, Some(hash()));
    let s = &server.seen()[0];
    assert_eq!(s.header("if-match"), Some("\"e1\""));
    assert_eq!(s.header("range"), Some("bytes=2-5"));
    for id in ["2", "3", "4"] {
        let e = r.read(&RemoteId(id.into()), &etag, 2, 4).unwrap_err();
        assert!(matches!(e, RemoteError::Lost(_)), "{id}: {e}");
    }
}

#[test]
fn a_refusal_becomes_its_code_with_the_present_entry() {
    let server = Server::start(|_| {
        let entry = entry_body("812", "e7");
        let entry = entry
            .trim_start_matches(r#"{"entry":"#)
            .trim_end_matches('}');
        Reply::json(
            412,
            &format!(
                r#"{{"status":412,"code":"precondition","message":"changed",
                "details":{{"failed":"ifMatch","entry":{entry}}}}}}}"#
            ),
        )
    });
    let mut r = server.remote();
    let e = r
        .replace_content(
            &RemoteId("812".into()),
            &FileCondition::IfMatch(Etag("e1".into())),
            b"test",
            hash(),
            6,
            &Epochs::none(),
        )
        .unwrap_err();
    assert_eq!(e.code(), Some(&ErrorCode::Precondition));
    assert_eq!(
        e.entry().and_then(|e| e.etag.clone()),
        Some(Etag("e7".into()))
    );
}

#[test]
fn another_instance_stops_everything_and_a_stranger_is_a_lost_answer() {
    let server = Server::start(|s| match s.target.as_str() {
        "/api/v1/sync/hello" => Reply::json(200, &hello_body(None)),
        "/api/v1/sync/mounts" => Reply::json(200, r#"{"mountsTag":"m","mounts":[]}"#)
            .without_instance()
            .header("X-Hearth-Instance", "another"),
        // A captive portal: a redirect, and a page.
        "/api/v1/sync/files/1" => Reply::json(302, "")
            .without_instance()
            .header("Location", "/api/v1/sync/hello"),
        _ => Reply::json(200, "<html>").without_instance(),
    });
    let mut r = server.remote();
    r.hello().unwrap();
    assert_eq!(
        r.mounts().unwrap_err(),
        RemoteError::InstanceChanged("another".into())
    );
    assert!(matches!(
        r.entry(&RemoteId("1".into())).unwrap_err(),
        RemoteError::Lost(_)
    ));
    assert!(matches!(
        r.entry(&RemoteId("2".into())).unwrap_err(),
        RemoteError::Lost(_)
    ));
    // The redirect was not followed.
    assert_eq!(server.to("/api/v1/sync/hello").len(), 1);
}

#[test]
fn where_nothing_listens_the_request_was_never_sent() {
    // A port nothing listens on.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let origin = Origin::parse(&format!("http://127.0.0.1:{port}")).unwrap();
    let mut r = HttpRemote::new(
        origin,
        UA,
        MemTokenStore {
            token: Some(StoredToken {
                token: TOKEN.into(),
                since_s: 0,
            }),
            ..MemTokenStore::default()
        },
    )
    .unwrap();
    assert!(matches!(r.mounts().unwrap_err(), RemoteError::NotSent(_)));
}

/// A server that rotates: hello with a period of 30 days, a rotation
/// answering `rotate_status`, and mounts.
fn rotating_server(rotate_status: u16) -> Server {
    Server::start(move |s| match s.target.as_str() {
        "/api/v1/sync/hello" => Reply::json(200, &hello_body(Some(30))),
        "/api/v1/sync/device/token/rotate" if rotate_status == 200 => {
            Reply::json(200, &format!(r#"{{"token":"{TOKEN_2}"}}"#))
        }
        "/api/v1/sync/device/token/rotate" => Reply::json(
            rotate_status,
            &format!(r#"{{"status":{rotate_status},"code":"error","message":"x"}}"#),
        ),
        _ => Reply::json(200, r#"{"mountsTag":"m_1","mounts":[]}"#),
    })
}

fn bearer(s: &Seen) -> &str {
    s.header("authorization")
        .unwrap()
        .trim_start_matches("Bearer ")
}

/// R28 (docs/sync.md 3.17): every request built after the new token is
/// stored carries the new one. The ruling speaks of four requests in
/// flight at a rotation; this client has one request at a time besides
/// the wait (the test of the wait across a rotation is below), so the
/// order of one rotation is the whole of it.
#[test]
fn r28_the_token_is_rotated_when_due_stored_and_only_then_used() {
    let server = rotating_server(200);
    let now = Arc::new(AtomicI64::new(1_000_000 + 29 * 86_400));
    let clock = Arc::clone(&now);
    let mut r = server
        .remote()
        .with_clock(Box::new(move || clock.load(Ordering::SeqCst)));
    r.hello().unwrap();
    r.mounts().unwrap();
    assert!(server.to("/api/v1/sync/device/token/rotate").is_empty());
    now.store(1_000_000 + 30 * 86_400, Ordering::SeqCst);
    r.mounts().unwrap();
    r.mounts().unwrap();
    let rotations = server.to("/api/v1/sync/device/token/rotate");
    assert_eq!(rotations.len(), 1);
    assert_eq!(rotations[0].method, "POST");
    // The rotation is asked with the old token; what follows uses the new.
    assert_eq!(bearer(&rotations[0]), TOKEN);
    let mounts = server.to("/api/v1/sync/mounts");
    assert_eq!(bearer(&mounts[0]), TOKEN);
    assert_eq!(bearer(&mounts[1]), TOKEN_2);
    assert_eq!(bearer(&mounts[2]), TOKEN_2);
    let stored = r.tokens().token.clone().unwrap();
    assert_eq!(stored.token, TOKEN_2);
    assert_eq!(stored.since_s, 1_000_000 + 30 * 86_400);
}

#[test]
fn a_token_that_could_not_be_stored_is_not_used() {
    let server = rotating_server(200);
    let mut r = server
        .remote_with(MemTokenStore {
            token: Some(StoredToken {
                token: TOKEN.into(),
                since_s: 0,
            }),
            fail_saves: true,
            ..MemTokenStore::default()
        })
        .with_clock(Box::new(|| 40 * 86_400));
    r.hello().unwrap();
    r.mounts().unwrap();
    r.mounts().unwrap();
    let mounts = server.to("/api/v1/sync/mounts");
    assert_eq!(bearer(&mounts[0]), TOKEN);
    assert_eq!(bearer(&mounts[1]), TOKEN);
    // Tried once, then left for later: not before every request.
    assert_eq!(server.to("/api/v1/sync/device/token/rotate").len(), 1);
    assert_eq!(r.tokens().token.as_ref().unwrap().token, TOKEN);
}

#[test]
fn a_failed_rotation_fails_nothing_else() {
    let server = rotating_server(500);
    let mut r = server
        .remote()
        .with_clock(Box::new(|| 1_000_000 + 31 * 86_400));
    r.hello().unwrap();
    r.mounts().unwrap();
    r.mounts().unwrap();
    assert_eq!(server.to("/api/v1/sync/device/token/rotate").len(), 1);
    assert_eq!(r.tokens().saves, 0);
    assert!(
        server
            .to("/api/v1/sync/mounts")
            .iter()
            .all(|s| bearer(s) == TOKEN)
    );
}

#[test]
fn a_wait_is_answered_and_names_what_changed() {
    let server = Server::start(|_| {
        Reply::json(
            200,
            r#"{"changed":["home"],"mountsChanged":true,"mountsTag":"m_2"}"#,
        )
    });
    let mut r = server.remote();
    let a = r.wait(&cursors(), "m_1", 5).unwrap();
    assert_eq!(a.changed, vec![MountId("home".into())]);
    assert!(a.mounts_changed);
    assert_eq!(a.mounts_tag, "m_2");
    assert_eq!(
        server.seen()[0].json(),
        serde_json::json!({"cursors":{"home":"c1.abc"},"mountsTag":"m_1","wait":5})
    );
}

#[test]
fn an_interrupted_wait_says_nothing_new_and_its_request_is_taken_up_again() {
    let server = Server::start(|_| {
        Reply::json(
            200,
            r#"{"changed":["home"],"mountsChanged":false,"mountsTag":"m_1"}"#,
        )
        .after(Duration::from_millis(1500))
    });
    let mut r = server.remote();
    let gate = r.wait_gate();
    let interrupter = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        gate.interrupt();
    });
    let started = Instant::now();
    let a = r.wait(&cursors(), "m_1", 30).unwrap();
    interrupter.join().unwrap();
    assert!(started.elapsed() < Duration::from_millis(1400));
    assert_eq!(a.changed, Vec::<MountId>::new());
    assert!(!a.mounts_changed);
    assert_eq!(a.mounts_tag, "m_1");
    // The same question again: no second request; the first one's answer.
    let a = r.wait(&cursors(), "m_1", 30).unwrap();
    assert_eq!(a.changed, vec![MountId("home".into())]);
    assert_eq!(server.seen().len(), 1);
    // Another question is a new request.
    let other = vec![(MountId("home".into()), Cursor("c1.def".into()))];
    r.wait(&other, "m_1", 30).unwrap();
    assert_eq!(server.seen().len(), 2);
}

#[test]
fn an_interrupt_before_the_wait_ends_the_next_wait_once() {
    let server = Server::start(|_| Reply::json(200, QUIET_WAIT).after(Duration::from_millis(700)));
    let mut r = server.remote();
    r.wait_gate().interrupt();
    let started = Instant::now();
    let a = r.wait(&cursors(), "m_1", 30).unwrap();
    assert!(started.elapsed() < Duration::from_millis(600));
    assert_eq!(a.changed, Vec::<MountId>::new());
    // Taken once: the next wait stays for its answer.
    let started = Instant::now();
    r.wait(&cursors(), "m_1", 30).unwrap();
    assert!(started.elapsed() >= Duration::from_millis(300));
    assert_eq!(server.seen().len(), 1);
}

#[test]
fn a_wait_ended_by_a_stopping_server_says_nothing_new() {
    let server = Server::start(|_| Reply::json(200, ""));
    let mut r = server.remote();
    let a = r.wait(&cursors(), "m_1", 5).unwrap();
    assert_eq!(a.changed, Vec::<MountId>::new());
    assert_eq!(a.mounts_tag, "m_1");
}

#[test]
fn a_wait_refused_because_the_token_ended_says_so() {
    let server = Server::start(|_| {
        Reply::json(
            401,
            r#"{"status":401,"code":"unauthorized","message":"signed out"}"#,
        )
    });
    let mut r = server.remote();
    let e = r.wait(&cursors(), "m_1", 5).unwrap_err();
    assert_eq!(e.code(), Some(&ErrorCode::Unauthorized));
}

#[test]
fn a_device_is_connected_by_grant_and_verifier() {
    let server = Server::start(|s| match s.target.as_str() {
        "/api/v1/sync/hello" => Reply::json(200, &hello_body(None)),
        "/api/v1/sync/device/grants" => Reply::json(
            201,
            r#"{"grant":"g_1","code":"KXTR-4492","verifyUrl":"https://h/connect/g_1",
                "expiresIn":600,"interval":5}"#,
        ),
        _ => Reply::json(
            200,
            &format!(
                r#"{{"token":"{TOKEN}","device":{{"id":"d_81","name":"Laptop",
                "platform":"linux","created":1}},"user":{{"id":"5","username":"ada",
                "displayName":"Ada"}},"scopes":["sync"],"instanceId":"{INSTANCE}"}}"#
            ),
        ),
    });
    let sign_in = SignIn::new(server.origin.clone(), UA).unwrap();
    let grant = sign_in
        .start("Laptop", "linux", "hearth-sync/0.0.0", Approval::Code)
        .unwrap();
    assert_eq!(grant.code.as_deref(), Some("KXTR-4492"));
    // A server without the feature gets exactly the request of the
    // contract before it: no field it does not know, which it would
    // refuse. And it is not asked for what it does not offer.
    assert!(!sign_in.offers_browser_approval());
    let sent = server.to("/api/v1/sync/device/grants")[0].json();
    let mut keys: Vec<&str> = sent
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["challenge", "client", "name", "platform"]);
    assert_eq!(sent["name"], "Laptop");
    assert_eq!(sent["platform"], "linux");
    assert_eq!(sent["client"], "hearth-sync/0.0.0");
    assert!(
        sign_in
            .start("Laptop", "linux", "c", Approval::Browser)
            .is_err()
    );
    assert_eq!(server.to("/api/v1/sync/device/grants").len(), 1);
    let Poll::Connected(c) = sign_in.poll(&grant).unwrap() else {
        panic!("not connected");
    };
    assert_eq!(c.token.token, TOKEN);
    assert_eq!(c.device_name, "Laptop");
    assert_eq!(c.username, "ada");
    // The challenge sent first is the SHA-256 of the verifier sent last.
    let start = &server.to("/api/v1/sync/device/grants")[0];
    let poll = &server.to("/api/v1/sync/device/token")[0];
    let verifier = poll.json()["verifier"].as_str().unwrap().to_owned();
    assert_eq!(verifier.len(), 43);
    let expected = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(sha2::Sha256::digest(verifier.as_bytes()));
    assert_eq!(start.json()["challenge"], expected.as_str());
    assert_eq!(start.header("authorization"), None);
    assert!(!format!("{grant:?}").contains(&verifier));
    // Finding 6: neither the token nor the verifier in what is shown of
    // the answer.
    let shown = format!("{:?}", Poll::Connected(c));
    assert!(
        !shown.contains("Q0x0") && !shown.contains(&verifier),
        "{shown}"
    );
}

#[test]
fn a_grant_pending_denied_and_expired() {
    let server = Server::start(|s| match s.target.as_str() {
        "/api/v1/sync/hello" => Reply::json(200, &hello_body(None)),
        "/api/v1/sync/device/grants" => Reply::json(
            201,
            r#"{"grant":"g_1","code":"A","verifyUrl":"u","expiresIn":600,"interval":5}"#,
        ),
        _ => Reply::json(202, r#"{"state":"pending"}"#),
    });
    let sign_in = SignIn::new(server.origin.clone(), UA).unwrap();
    let grant = sign_in
        .start("Laptop", "linux", "c", Approval::Code)
        .unwrap();
    assert!(matches!(sign_in.poll(&grant), Ok(Poll::Pending)));
    for (status, code, want) in [
        (403, "grant_denied", GrantError::Denied),
        (410, "grant_expired", GrantError::Expired),
        (404, "not_found", GrantError::Gone),
    ] {
        let server = Server::start(move |s| match s.target.as_str() {
            "/api/v1/sync/hello" => Reply::json(200, &hello_body(None)),
            "/api/v1/sync/device/grants" => Reply::json(
                201,
                r#"{"grant":"g_1","code":"A","verifyUrl":"u","expiresIn":600,"interval":5}"#,
            ),
            _ => Reply::json(
                status,
                &format!(r#"{{"status":{status},"code":"{code}","message":"x"}}"#),
            ),
        });
        let sign_in = SignIn::new(server.origin.clone(), UA).unwrap();
        let grant = sign_in
            .start("Laptop", "linux", "c", Approval::Code)
            .unwrap();
        assert_eq!(sign_in.poll(&grant).unwrap_err(), want);
    }
}

/// A server with approval in the browser; `page` makes the page it names
/// for a browser grant from the address the request was sent to.
fn browser_server(page: fn(&str) -> String) -> Server {
    Server::start(move |s| match s.target.as_str() {
        "/api/v1/sync/hello" => Reply::json(
            200,
            &hello_body(None).replace(r#""hashes"]"#, r#""hashes","grant-browser"]"#),
        ),
        _ if s.json()["approval"] == "browser" => Reply::json(
            201,
            &format!(
                r#"{{"grant":"g_1","verifyUrl":"{}","expiresIn":120,"interval":2}}"#,
                page(s.header("host").unwrap())
            ),
        ),
        // A code grant where a browser grant was asked, and the reverse.
        _ => Reply::json(
            201,
            r#"{"grant":"g_2","verifyUrl":"https://h/connect/g_2","expiresIn":600,"interval":5}"#,
        ),
    })
}

#[test]
fn a_grant_approved_in_the_browser_has_no_code_and_its_own_interval() {
    let server = browser_server(|host| format!("http://{host}/connect/g_1"));
    let sign_in = SignIn::new(server.origin.clone(), UA).unwrap();
    assert!(sign_in.offers_browser_approval());
    let grant = sign_in
        .start("Laptop", "linux", "c", Approval::Browser)
        .unwrap();
    assert_eq!(grant.code, None);
    assert_eq!(grant.expires_in_s, 120);
    assert_eq!(grant.interval(), Duration::from_secs(2));
    assert!(server.origin.holds(&grant.verify_url));
    assert_eq!(server.seen()[1].json()["approval"], "browser");
    // An answer of the other kind is not taken for the grant asked for.
    assert!(
        sign_in
            .start("Laptop", "linux", "c", Approval::Code)
            .is_err()
    );
    assert_eq!(server.seen()[2].json()["approval"], "code");
}

/// The review of 2026-11-27, on the browser approval: the page a server
/// named was handed to a program on the person's machine unchecked. A
/// page that is not an address of the origin signed in to is no grant.
#[test]
fn a_browser_grants_page_must_be_of_the_origin_signed_in_to() {
    for page in [
        (|_| "https://evil.test/connect/g_1".to_owned()) as fn(&str) -> String,
        |host| format!("http://{host}.evil.test/connect/g_1"),
        |host| format!("http://{host}@evil.test/connect/g_1"),
        |host| format!("https://{host}/connect/g_1"),
        |_| "file:///etc/passwd".to_owned(),
        |_| "--help".to_owned(),
        |host| format!("http://{host}/connect/g_1 --new-window"),
    ] {
        let server = browser_server(page);
        let sign_in = SignIn::new(server.origin.clone(), UA).unwrap();
        let e = sign_in
            .start("Laptop", "linux", "c", Approval::Browser)
            .unwrap_err();
        assert!(matches!(e, RemoteError::Lost(_)), "{e}");
    }
}

// ----- the findings of the review of 2026-11-27 -----

/// Finding 6: `Call` and `Raw` printed the token (and a sign-in's body
/// its verifier) with `{:?}`.
#[test]
fn finding_6_a_request_and_an_answer_never_show_a_token() {
    let call = crate::http::Call::new(ureq::http::Method::POST, "/api/v1/sync/device/token".into())
        .token(TOKEN)
        .json(&serde_json::json!({"grant": "g_1", "verifier": "v3r1f13r-s3cr3t"}));
    let shown = format!("{call:?}");
    assert!(
        !shown.contains("Q0x0") && !shown.contains("s3cr3t"),
        "{shown}"
    );
    assert!(shown.contains("/api/v1/sync/device/token"));
    let raw = crate::http::Raw {
        status: 200,
        headers: ureq::http::HeaderMap::new(),
        body: format!(r#"{{"token":"{TOKEN}"}}"#).into_bytes(),
    };
    let shown = format!("{raw:?}");
    // Neither as text nor as the list of its bytes.
    assert!(
        !shown.contains("Q0x0") && !shown.contains("104, 115, 100"),
        "{shown}"
    );
    let server = Server::start(|_| Reply::json(200, QUIET_WAIT));
    let shown = format!("{:?}", server.remote());
    assert!(!shown.contains("Q0x0"), "{shown}");
}

/// Finding 7: a connection that stalls after the headers held the one
/// thread for the time 64 MiB would take. The body now has its own time.
#[test]
fn finding_7_a_body_that_stalls_is_given_up_after_its_own_time() {
    let server = Server::start(|_| {
        Reply::json(200, r#"{"mountsTag":"m_1","mounts":[]}"#).body_after(Duration::from_secs(30))
    });
    let agent = crate::http::agent(UA);
    let call = crate::http::Call::new(ureq::http::Method::GET, "/api/v1/sync/mounts".into())
        .token(TOKEN)
        .body_within(Duration::from_millis(300));
    let started = Instant::now();
    let result = crate::http::execute(&agent, &server.origin, &call);
    assert!(result.is_err());
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
}

/// Finding 7: a wait whose answer stalled was taken up again by every
/// later wait with the same cursors, and the device slept through
/// Hearth's news until the request's thread gave up.
#[test]
fn finding_7_a_wait_that_is_not_answered_in_its_time_is_given_up() {
    let server =
        Server::start(|_| Reply::json(200, QUIET_WAIT).body_after(Duration::from_secs(60)));
    let mut r = server.remote().with_wait_grace(Duration::from_millis(300));
    // The wait itself answers "nothing new" when its seconds are over.
    let a = r.wait(&cursors(), "m_1", 1).unwrap();
    assert_eq!(a.changed, Vec::<MountId>::new());
    assert!(!r.failing());
    // The request it left open is overdue by now: it is not taken up
    // again, and the engine hears that no answer came.
    let started = Instant::now();
    let e = r.wait(&cursors(), "m_1", 1).unwrap_err();
    assert!(matches!(e, RemoteError::Lost(_)), "{e}");
    assert!(started.elapsed() < Duration::from_millis(500));
    assert!(r.failing());
    assert_eq!(server.seen().len(), 1);
    // The next wait is a new request (ended early here; the server sees
    // it a moment after it was sent).
    r.wait_gate().interrupt();
    r.wait(&cursors(), "m_1", 1).unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while server.seen().len() < 2 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(server.seen().len(), 2);
}

/// Finding 8, at the client: a listing page without `page` was taken for
/// the last page.
#[test]
fn finding_8_a_page_without_its_page_key_is_a_lost_answer() {
    let server = Server::start(|s| {
        if s.target.contains("mount=home") {
            Reply::json(
                200,
                r#"{"epoch":"e","rootSize":0,"entries":[],"cursor":"c1.x","mountsTag":"m"}"#,
            )
        } else {
            Reply::json(
                200,
                r#"{"epoch":"e","rootSize":0,"entries":[],"page":null,"cursor":"c1.x","mountsTag":"m"}"#,
            )
        }
    });
    let mut r = server.remote();
    let e = r
        .tree(&MountId("home".into()), None, None, 100)
        .unwrap_err();
    assert!(matches!(e, RemoteError::Lost(_)), "{e}");
    let page = r.tree(&MountId("other".into()), None, None, 100).unwrap();
    assert_eq!(page.page, None);
}

/// Note 26: `Content-Range: bytes 0-18446744073709551615/10` overflowed
/// the length's arithmetic (a panic on the engine's thread).
#[test]
fn note_26_a_content_range_that_overflows_is_a_lost_answer() {
    let server = Server::start(|_| {
        Reply::json(206, "")
            .header("X-Hearth-Size", "10")
            .header("ETag", "\"e1\"")
            .header("Content-Range", "bytes 0-18446744073709551615/10")
    });
    let mut r = server.remote();
    let e = r
        .read(&RemoteId("1".into()), &Etag("e1".into()), 0, 4)
        .unwrap_err();
    assert!(matches!(e, RemoteError::Lost(_)), "{e}");
}

/// Note 27: `tokenRotateDays: 0` put a rotation before every request.
#[test]
fn note_27_a_rotation_period_of_no_days_is_no_rotation() {
    let server = Server::start(move |s| match s.target.as_str() {
        "/api/v1/sync/hello" => Reply::json(200, &hello_body(Some(0))),
        "/api/v1/sync/device/token/rotate" => {
            Reply::json(200, &format!(r#"{{"token":"{TOKEN_2}"}}"#))
        }
        _ => Reply::json(200, r#"{"mountsTag":"m_1","mounts":[]}"#),
    });
    let mut r = server
        .remote()
        .with_clock(Box::new(|| 1_000_000 + 4000 * 86_400));
    r.hello().unwrap();
    for _ in 0..3 {
        r.mounts().unwrap();
    }
    assert!(server.to("/api/v1/sync/device/token/rotate").is_empty());
    assert!(
        server
            .to("/api/v1/sync/mounts")
            .iter()
            .all(|s| bearer(s) == TOKEN)
    );
}

/// Note 29: a store that failed after the new token was in place left the
/// file naming a token the next rotation ended on the server.
#[test]
fn note_29_after_a_store_that_failed_the_token_in_use_is_stored_again_first() {
    let server = rotating_server(200);
    let mut r = server
        .remote_with(MemTokenStore {
            token: Some(StoredToken {
                token: TOKEN.into(),
                since_s: 0,
            }),
            fail_next_save_after_writing: true,
            ..MemTokenStore::default()
        })
        .with_clock(Box::new(|| 40 * 86_400))
        .with_rotate_retry(Duration::ZERO);
    r.hello().unwrap();
    r.mounts().unwrap();
    // The store took the new token and said it failed: the old one stays
    // in use.
    assert_eq!(server.to("/api/v1/sync/device/token/rotate").len(), 1);
    assert_eq!(bearer(&server.to("/api/v1/sync/mounts")[0]), TOKEN);
    assert_eq!(r.tokens().token.as_ref().unwrap().token, TOKEN_2);
    assert_eq!(r.tokens().saves, 0);
    // The next rotation first puts the token in use back, then asks.
    r.mounts().unwrap();
    assert_eq!(r.tokens().saves, 2);
    let rotations = server.to("/api/v1/sync/device/token/rotate");
    assert_eq!(rotations.len(), 2);
    assert!(rotations.iter().all(|s| bearer(s) == TOKEN));
    assert_eq!(bearer(&server.to("/api/v1/sync/mounts")[1]), TOKEN_2);
    assert_eq!(r.tokens().token.as_ref().unwrap().token, TOKEN_2);
}

/// Note 29, the other branch: while the token in use cannot be stored
/// again, the server is not asked for another.
#[test]
fn note_29_no_rotation_is_asked_while_the_store_cannot_be_put_right() {
    let server = rotating_server(200);
    let mut r = server
        .remote_with(MemTokenStore {
            token: Some(StoredToken {
                token: TOKEN.into(),
                since_s: 0,
            }),
            fail_next_save_after_writing: true,
            ..MemTokenStore::default()
        })
        .with_clock(Box::new(|| 40 * 86_400))
        .with_rotate_retry(Duration::ZERO);
    r.hello().unwrap();
    r.mounts().unwrap();
    r.tokens_mut().fail_saves = true;
    r.mounts().unwrap();
    r.mounts().unwrap();
    assert_eq!(server.to("/api/v1/sync/device/token/rotate").len(), 1);
    assert!(
        server
            .to("/api/v1/sync/mounts")
            .iter()
            .all(|s| bearer(s) == TOKEN)
    );
}

/// Note 28: an etag went into a header unchecked when it came from the
/// database rather than from an answer.
#[test]
fn note_28_an_etag_not_in_its_written_form_is_not_sent() {
    let server = Server::start(|_| Reply::json(200, &entry_body("812", "e2")));
    let mut r = server.remote();
    let odd = Etag("e1\"\r\nX-Evil: 1".into());
    let id = RemoteId("812".into());
    assert!(r.read(&id, &odd, 0, 4).is_err());
    assert!(
        r.replace_content(
            &id,
            &FileCondition::IfMatch(odd.clone()),
            b"test",
            hash(),
            6,
            &Epochs::none()
        )
        .is_err()
    );
    assert!(
        r.delete_file(&id, &FileCondition::IfMatch(odd), &Epochs::none())
            .is_err()
    );
    assert!(server.seen().is_empty());
}

/// Note 28: the session an answer describes must be the one asked for.
#[test]
fn note_28_an_answer_about_another_upload_is_a_lost_answer() {
    let server = Server::start(|_| {
        Reply::json(
            200,
            r#"{"upload":{"id":"u_87654321","state":"open","chunks":[]}}"#,
        )
    });
    let mut r = server.remote();
    let e = r.upload_status("u_12345678").unwrap_err();
    assert!(matches!(e, RemoteError::Lost(_)), "{e}");
}

// ----- note 38: what the tests did not reach -----

#[test]
fn a_whole_file_answered_to_a_range_gives_the_range_asked_for() {
    let server = Server::start(|s| {
        let whole = Reply {
            body: b"0123456789".to_vec(),
            ..Reply::json(200, "")
        }
        .header("ETag", "\"e1\"");
        match s.target.as_str() {
            "/api/v1/sync/files/1/content" => whole.header("X-Hearth-Size", "10"),
            // A body that is not the whole file it claims to be.
            _ => whole.header("X-Hearth-Size", "12"),
        }
    });
    let mut r = server.remote();
    let etag = Etag("e1".into());
    let a = r.read(&RemoteId("1".into()), &etag, 2, 4).unwrap();
    assert_eq!(a.bytes, b"2345");
    assert_eq!(a.total, 10);
    // A range that runs past the end gives what there is.
    let a = r.read(&RemoteId("1".into()), &etag, 8, 4).unwrap();
    assert_eq!(a.bytes, b"89");
    let e = r.read(&RemoteId("2".into()), &etag, 2, 4).unwrap_err();
    assert!(matches!(e, RemoteError::Lost(_)), "{e}");
}

#[test]
fn a_redirect_is_a_lost_answer_also_when_hearth_sends_it() {
    let server = Server::start(|s| match s.target.as_str() {
        "/api/v1/sync/mounts" => Reply::json(307, "").header("Location", "/api/v1/sync/hello"),
        _ => Reply::json(200, &hello_body(None)),
    });
    let mut r = server.remote();
    assert!(matches!(r.mounts().unwrap_err(), RemoteError::Lost(_)));
    // Not followed: the token went nowhere else.
    assert_eq!(server.seen().len(), 1);
}

#[test]
fn a_gateways_failure_of_a_write_is_the_server_failing() {
    let server = Server::start(|_| {
        Reply::json(502, "<html>Bad Gateway</html>")
            .without_instance()
            .header("Retry-After", "7")
    });
    let mut r = server.remote();
    let e = r
        .create_file(
            &RemoteId("77".into()),
            "a.txt",
            b"test",
            hash(),
            5,
            false,
            &Epochs::none(),
        )
        .unwrap_err();
    assert_eq!(e.code(), Some(&ErrorCode::ServerError));
    let RemoteError::Api(a) = e else {
        panic!("not a refusal");
    };
    assert_eq!(a.retry_after_s, Some(7));
    assert!(r.failing());
    // Sent once: a write is never repeated here.
    assert_eq!(server.seen().len(), 1);
}

#[test]
fn a_body_cut_short_is_a_lost_answer() {
    let server = Server::start(|s| match s.target.as_str() {
        "/api/v1/sync/mounts" => Reply::json(200, r#"{"mountsTag":"m_1","mounts":[]}"#).cut_at(10),
        _ => Reply {
            body: b"2345".to_vec(),
            ..Reply::json(206, "")
        }
        .header("X-Hearth-Size", "10")
        .header("ETag", "\"e1\"")
        .header("Content-Range", "bytes 2-5/10")
        .cut_at(2),
    });
    let mut r = server.remote();
    assert!(matches!(r.mounts().unwrap_err(), RemoteError::Lost(_)));
    let e = r
        .read(&RemoteId("1".into()), &Etag("e1".into()), 2, 4)
        .unwrap_err();
    assert!(matches!(e, RemoteError::Lost(_)), "{e}");
}

/// The answer of a wait that was given up for another question arrives
/// while the new question waits: it is not taken for the new one's.
#[test]
fn the_late_answer_of_an_abandoned_wait_is_not_taken_for_the_next_question() {
    let server = Server::start(|s| {
        if s.json()["cursors"]["home"] == "c1.abc" {
            Reply::json(
                200,
                r#"{"changed":["home"],"mountsChanged":false,"mountsTag":"m_1"}"#,
            )
            .after(Duration::from_millis(700))
        } else {
            Reply::json(
                200,
                r#"{"changed":[],"mountsChanged":true,"mountsTag":"m_2"}"#,
            )
            .after(Duration::from_millis(1500))
        }
    });
    let mut r = server.remote();
    let gate = r.wait_gate();
    let interrupter = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        gate.interrupt();
    });
    r.wait(&cursors(), "m_1", 30).unwrap();
    interrupter.join().unwrap();
    // Another question; the first one's answer comes in half a second.
    let other = vec![(MountId("home".into()), Cursor("c1.def".into()))];
    let a = r.wait(&other, "m_1", 30).unwrap();
    assert_eq!(a.changed, Vec::<MountId>::new());
    assert!(a.mounts_changed);
    assert_eq!(a.mounts_tag, "m_2");
}

/// R28 and 3.4: a wait left open under the old token is not taken up
/// after a rotation; the next wait is a new request under the new token,
/// and the old request's answer goes nowhere.
#[test]
fn r28_a_wait_across_a_rotation_is_asked_anew_with_the_new_token() {
    let server = Server::start(move |s| match s.target.as_str() {
        "/api/v1/sync/hello" => Reply::json(200, &hello_body(Some(30))),
        "/api/v1/sync/device/token/rotate" => {
            Reply::json(200, &format!(r#"{{"token":"{TOKEN_2}"}}"#))
        }
        _ if bearer(s) == TOKEN => Reply::json(
            200,
            r#"{"changed":["home"],"mountsChanged":false,"mountsTag":"m_1"}"#,
        )
        .after(Duration::from_millis(600)),
        _ => Reply::json(200, QUIET_WAIT).after(Duration::from_millis(1200)),
    });
    let now = Arc::new(AtomicI64::new(1_000_000));
    let clock = Arc::clone(&now);
    let mut r = server
        .remote()
        .with_clock(Box::new(move || clock.load(Ordering::SeqCst)));
    r.hello().unwrap();
    r.wait_gate().interrupt();
    r.wait(&cursors(), "m_1", 30).unwrap();
    // The first wait's request goes out on a thread of its own; it has
    // reached the server before the rotation is due. (On Windows the
    // thread and its connection were slower than the rotation's request
    // and the second wait's, so the server saw the second first and the
    // order checked below was the race's, not the client's.)
    let reached = Instant::now() + Duration::from_secs(10);
    while server.to("/api/v1/sync/wait").is_empty() && Instant::now() < reached {
        std::thread::sleep(Duration::from_millis(10));
    }
    now.store(1_000_000 + 30 * 86_400, Ordering::SeqCst);
    let a = r.wait(&cursors(), "m_1", 30).unwrap();
    // The new request's own answer, not the old one's "home".
    assert_eq!(a.changed, Vec::<MountId>::new());
    let waits = server.to("/api/v1/sync/wait");
    assert_eq!(waits.len(), 2);
    // Each token asked once. Not in which order they arrived: the first
    // wait was given up before its request need have left, on a thread of
    // its own, so on a busy machine the second can reach the server first
    // (seen on Windows, 2026-12-22).
    for token in [TOKEN, TOKEN_2] {
        let asked = waits.iter().filter(|w| bearer(w) == token).count();
        assert_eq!(asked, 1, "{token}");
    }
    assert_eq!(server.to("/api/v1/sync/device/token/rotate").len(), 1);
}

/// The contract's 8.2 lets the server refuse a write whose condition
/// already fails without reading the body, and close. The client asks
/// the server's word before a large body (`Expect: 100-continue`), so
/// it reads the refusal, soon, without sending the body, and the request
/// is not sent again (phase 2: before, a lost answer was as likely).
#[test]
fn an_early_refusal_of_a_large_body_is_the_refusal() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = Origin::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
    let connections = Arc::new(Mutex::new(0u32));
    let count = Arc::clone(&connections);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            *count.lock().unwrap() += 1;
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            // The headers only; the body is never read.
            let mut expect = false;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim_end().is_empty() {
                    break;
                }
                expect |= line
                    .to_ascii_lowercase()
                    .starts_with("expect: 100-continue");
            }
            assert!(expect, "a large body asks the server's word first");
            let body = r#"{"status":412,"code":"precondition","message":"changed","details":{"failed":"ifMatch"}}"#;
            let mut stream = stream;
            let _ = write!(
                stream,
                "HTTP/1.1 412 X\r\nX-Hearth-Instance: {INSTANCE}\r\nConnection: close\r\n\
                 Content-Length: {}\r\n\r\n{body}",
                body.len()
            );
            // Closed with the body unread.
        }
    });
    let mut r = HttpRemote::new(
        origin,
        UA,
        MemTokenStore {
            token: Some(StoredToken {
                token: TOKEN.into(),
                since_s: 0,
            }),
            ..MemTokenStore::default()
        },
    )
    .unwrap();
    let body = vec![7u8; 16 << 20];
    let started = Instant::now();
    let e = r
        .replace_content(
            &RemoteId("812".into()),
            &FileCondition::IfMatch(Etag("e1".into())),
            &body,
            hash(),
            6,
            &Epochs::none(),
        )
        .unwrap_err();
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(e.code(), Some(&ErrorCode::Precondition), "{e}");
    assert_eq!(*connections.lock().unwrap(), 1, "sent once");
}

/// Block transfer (21): a hello that offers it with the chunker this
/// client speaks gives its limits; another chunker, a missing limit or a
/// server without the feature gives none.
#[test]
fn hello_offers_blocks_only_with_cdc1_and_its_limits() {
    let body = |features: &str, extra: &str| {
        format!(
            r#"{{"instanceId":"{INSTANCE}","name":"Hearth","api":{{"min":1,"max":1}},
            "features":[{features}],
            "limits":{{"pageMax":1000,"waitMax":55,"bodyMax":52428800,"chunkMin":1048576,
            "chunkMax":52428800,"chunksMax":10000,"uploadTtl":86400,"nameBytesMax":250,
            "hashesMax":1000,"goneDays":90{extra}}},"time":1}}"#
        )
    };
    let limits = r#","blocksChunker":"cdc1","blocksMinFile":8388609,"blocksChunksMax":100000,"blocksSourcesMax":8"#;
    let cases = [
        (r#""feed","blocks""#, limits.to_owned(), true),
        (r#""feed""#, limits.to_owned(), false),
        (r#""feed","blocks""#, limits.replace("cdc1", "cdc2"), false),
        (
            r#""feed","blocks""#,
            limits.replace(r#","blocksMinFile":8388609"#, ""),
            false,
        ),
    ];
    for (features, extra, offered) in cases {
        let text = body(features, &extra);
        let server = Server::start(move |_| Reply::json(200, &text));
        let hello = server.remote().hello().unwrap();
        let expected = offered.then_some(hearth_sync_core::remote::BlocksLimits {
            min_file: 8_388_609,
            chunks_max: 100_000,
            sources_max: 8,
        });
        assert_eq!(hello.limits.blocks, expected, "{features} {extra}");
    }
}

/// A block upload (21.5, 21.7): the start carries the manifest and the
/// condition, each chunk goes to its index with its hash, the status and
/// the finish are the session's own, and a `blocks_missing` refusal
/// names the chunks still needed.
#[test]
fn a_block_upload_carries_its_manifest_and_sends_chunks_by_index() {
    let server = Server::start(|s| {
        let path = s.target.as_str();
        let open = |need: &str| {
            format!(
                r#"{{"upload":{{"id":"u_12345678","state":"open","kind":"blocks","need":{need},"expires":1}}}}"#
            )
        };
        match (s.method.as_str(), path) {
            ("POST", "/api/v1/sync/blocks/uploads") => Reply::json(201, &open("[0]")),
            ("PUT", _) => Reply::json(200, r#"{"chunk":{"index":0,"size":4,"hash":"x"}}"#),
            ("GET", _) => Reply::json(200, &open("[]")),
            ("POST", _) => Reply::json(
                409,
                r#"{"status":409,"code":"blocks_missing","message":"m","details":{"need":[0]}}"#,
            ),
            _ => Reply::json(204, ""),
        }
    });
    let mut r = server.remote();
    let mut cut = hearth_sync_chunk::Chunker::new();
    cut.update(b"test");
    let manifest = hearth_sync_chunk::Manifest::build(
        cut.finish(),
        hearth_sync_chunk::Limits {
            min_file: 1,
            chunks_max: 10,
        },
    )
    .unwrap();
    let start = hearth_sync_core::remote::BlocksStart {
        id: "u_12345678".into(),
        target: UploadTarget::Replace {
            file: RemoteId("812".into()),
            condition: FileCondition::IfMatch(Etag("e1".into())),
        },
        manifest,
        mtime_us: 5,
        exec: false,
    };
    let session = r.blocks_start(&start, &Epochs::none()).unwrap();
    assert_eq!(session.need, vec![0]);
    r.blocks_chunk("u_12345678", 0, b"test", hash()).unwrap();
    assert_eq!(
        r.blocks_status("u_12345678").unwrap().need,
        Vec::<u64>::new()
    );
    let e = r.blocks_finish("u_12345678", &Epochs::none()).unwrap_err();
    assert_eq!(e.code(), Some(&ErrorCode::BlocksMissing));
    let RemoteError::Api(a) = &e else {
        panic!("{e}")
    };
    assert_eq!(a.details.missing, vec![0]);
    r.blocks_abort("u_12345678").unwrap();
    let seen = server.seen();
    assert_eq!(
        seen[0].json(),
        serde_json::json!({"id":"u_12345678","target":{"file":"812"},"mtime":5,"exec":false,
            "ifMatch":"e1","manifest":{"chunker":"cdc1","size":4,"hash":HASH,
            "hashes":[HASH],"sizes":[4]}})
    );
    assert_eq!(
        seen[1].target,
        "/api/v1/sync/blocks/uploads/u_12345678/chunks/0"
    );
    assert_eq!(seen[1].header("x-hearth-hash"), Some(HASH));
    assert_eq!(seen[2].target, "/api/v1/sync/blocks/uploads/u_12345678");
    assert_eq!(
        seen[3].target,
        "/api/v1/sync/blocks/uploads/u_12345678/finish"
    );
    assert_eq!(seen[4].method, "DELETE");
    assert_eq!(seen[4].target, "/api/v1/sync/blocks/uploads/u_12345678");
}

/// A manifest is asked for one version (`If-Match`) and given as sent
/// (the engine checks it, 21.8 step 0); 202 is "not cut yet", and
/// `blocks_unsupported` its own code.
#[test]
fn a_manifest_is_asked_for_one_version() {
    let server = Server::start(|s| match s.header("if-match") {
        Some("\"e1\"") => Reply::json(
            200,
            &format!(
                r#"{{"id":"812","etag":"e1","manifest":{{"chunker":"cdc1","size":4,"hash":"{HASH}","hashes":["{HASH}"],"sizes":[4]}}}}"#
            ),
        ),
        Some("\"e2\"") => Reply::json(202, r#"{"state":"computing"}"#).header("Retry-After", "5"),
        _ => Reply::json(
            409,
            r#"{"status":409,"code":"blocks_unsupported","message":"m","details":{"reason":"small"}}"#,
        ),
    });
    let mut r = server.remote();
    let id = RemoteId("812".into());
    match r.manifest(&id, &Etag("e1".into())).unwrap() {
        hearth_sync_core::remote::ManifestAnswer::Ready {
            id: got,
            etag,
            manifest,
        } => {
            assert_eq!((got, etag), (id.clone(), Etag("e1".into())));
            assert_eq!((manifest.size, manifest.sizes), (4, vec![4]));
        }
        other @ hearth_sync_core::remote::ManifestAnswer::Computing => panic!("{other:?}"),
    }
    assert_eq!(
        r.manifest(&id, &Etag("e2".into())).unwrap(),
        hearth_sync_core::remote::ManifestAnswer::Computing
    );
    let e = r.manifest(&id, &Etag("e3".into())).unwrap_err();
    assert_eq!(e.code(), Some(&ErrorCode::BlocksUnsupported));
    assert_eq!(server.to("/api/v1/sync/files/812/manifest").len(), 3);
}

// ----- batches and requests at once (contract 22; `upload_many`,
// `read_many`, `send_chunks`) -----

/// A whole file to create in folder 77.
fn new_file(name: &str, body: &[u8]) -> WholeUpload {
    WholeUpload {
        target: UploadTarget::Create {
            parent: RemoteId("77".into()),
            name: name.into(),
        },
        body: body.to_vec(),
        hash: Hash::of(body),
        mtime_us: 5,
        exec: false,
    }
}

/// One file's outcome in an uploaded batch's answer: done.
fn batch_done(id: &str, etag: &str) -> String {
    let entry = entry_body(id, etag);
    let entry = entry
        .trim_start_matches(r#"{"entry":"#)
        .strip_suffix('}')
        .unwrap();
    format!(r#"{{"status":201,"entry":{entry}}}"#)
}

/// Contract 22.2: several files in one request are framed as a line of
/// JSON and the bytes of each, sent once to the batch address with the
/// request's epochs, and each file gets the answer it would have alone:
/// its entry, or its own refusal with the present entry. A request of
/// one file is the single request it always was.
#[test]
fn a_batch_frames_its_files_and_gives_each_its_own_answer() {
    let server = Server::start(|s| match s.target.split('?').next().unwrap() {
        "/api/v1/sync/batch/files" => {
            let entry = entry_body("900", "e7");
            let entry = entry
                .trim_start_matches(r#"{"entry":"#)
                .strip_suffix('}')
                .unwrap();
            Reply::json(
                200,
                &format!(
                    r#"{{"results":[{},{{"status":409,"code":"exists","message":"taken",
                    "details":{{"entry":{entry}}}}},{{"status":412,"code":"precondition",
                    "message":"changed","details":{{"failed":"ifMatch"}}}}]}}"#,
                    batch_done("812", "e1")
                ),
            )
        }
        _ => Reply::json(201, &entry_body("813", "e2")),
    });
    let mut r = server.remote();
    let replace = WholeUpload {
        target: UploadTarget::Replace {
            file: RemoteId("55".into()),
            condition: FileCondition::IfMatch(Etag("e0".into())),
        },
        body: b"new".to_vec(),
        hash: Hash::of(b"new"),
        mtime_us: 6,
        exec: false,
    };
    let requests = [
        UploadRequest {
            epochs: Epochs::of(["e_1".to_owned()]),
            files: vec![
                new_file("a.txt", b"alpha"),
                new_file("b\nc.txt", b""),
                replace,
            ],
        },
        UploadRequest {
            epochs: Epochs::none(),
            files: vec![new_file("alone.txt", b"one")],
        },
    ];
    let answers = r.upload_many(&requests, 4);
    assert_eq!(answers.len(), 2);
    assert_eq!(answers[0].len(), 3);
    assert_eq!(answers[0][0].as_ref().unwrap().id, RemoteId("812".into()));
    let exists = answers[0][1].as_ref().unwrap_err();
    assert_eq!(exists.code(), Some(&ErrorCode::Exists));
    assert_eq!(
        exists.entry().map(|e| e.id.clone()),
        Some(RemoteId("900".into()))
    );
    assert_eq!(
        answers[0][2].as_ref().unwrap_err().code(),
        Some(&ErrorCode::Precondition)
    );
    assert_eq!(answers[1][0].as_ref().unwrap().id, RemoteId("813".into()));

    let batch = &server.to("/api/v1/sync/batch/files")[0];
    assert_eq!(batch.method, "POST");
    assert_eq!(
        batch.header("content-type"),
        Some("application/vnd.hearth.batch")
    );
    assert_eq!(batch.header("x-hearth-epoch"), Some("e_1"));
    // The framing: a line, then exactly the bytes it announces. A line
    // feed in a name is escaped, never a line's end.
    let mut rest = batch.body.as_slice();
    let mut lines = Vec::new();
    while !rest.is_empty() {
        let end = rest.iter().position(|b| *b == b'\n').unwrap();
        let line: serde_json::Value = serde_json::from_slice(&rest[..end]).unwrap();
        let size = usize::try_from(line["size"].as_u64().unwrap()).unwrap();
        let body = rest[end + 1..end + 1 + size].to_vec();
        rest = &rest[end + 1 + size..];
        lines.push((line, body));
    }
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].0["op"], "create");
    assert_eq!(lines[0].0["parent"], "77");
    assert_eq!(lines[0].0["name"], "a.txt");
    assert_eq!(lines[0].0["hash"], Hash::of(b"alpha").to_string());
    assert_eq!(lines[0].0["mtime"], 5);
    assert_eq!(lines[0].1, b"alpha");
    assert_eq!(lines[1].0["name"], "b\nc.txt");
    assert_eq!(lines[1].0["size"], 0);
    assert_eq!(lines[2].0["op"], "replace");
    assert_eq!(lines[2].0["id"], "55");
    assert_eq!(lines[2].0["ifMatch"], "e0");
    assert!(lines[2].0.get("exec").is_none(), "a replace keeps the bit");
    assert_eq!(lines[2].1, b"new");
    // The file alone went as 9.1's request, with no epochs given.
    let single = &server.to("/api/v1/sync/files")[0];
    assert_eq!(single.method, "PUT");
    assert_eq!(single.header("x-hearth-epoch"), None);
    assert_eq!(single.body, b"one");
}

/// Review of 2026-12-10, S3: a file done is done with the status its
/// own request expects, 201 for a creation and 200 for a replace; a
/// creation answered 200, or a replace answered 201, is an answer that
/// cannot be true and that file's answer is lost.
#[test]
fn a_batch_outcome_with_the_wrong_status_for_its_write_is_not_used() {
    let server = Server::start(|_| {
        let replaced = batch_done("55", "e9").replacen("201", "200", 1);
        Reply::json(
            200,
            &format!(
                r#"{{"results":[{},{},{},{}]}}"#,
                batch_done("1", "e1"),
                batch_done("2", "e2").replacen("201", "200", 1),
                replaced,
                batch_done("55", "e8"),
            ),
        )
    });
    let mut r = server.remote();
    let replace = |body: &[u8]| WholeUpload {
        target: UploadTarget::Replace {
            file: RemoteId("55".into()),
            condition: FileCondition::IfMatch(Etag("e0".into())),
        },
        body: body.to_vec(),
        hash: Hash::of(body),
        mtime_us: 6,
        exec: false,
    };
    let requests = [UploadRequest {
        epochs: Epochs::none(),
        files: vec![
            new_file("a.txt", b"a"),
            new_file("b.txt", b"b"),
            replace(b"c"),
            replace(b"d"),
        ],
    }];
    let answers = r.upload_many(&requests, 1).remove(0);
    assert_eq!(answers[0].as_ref().unwrap().id, RemoteId("1".into()));
    assert!(
        matches!(answers[1], Err(RemoteError::Lost(_))),
        "{:?}",
        answers[1]
    );
    assert_eq!(answers[2].as_ref().unwrap().id, RemoteId("55".into()));
    assert!(
        matches!(answers[3], Err(RemoteError::Lost(_))),
        "{:?}",
        answers[3]
    );
}

/// Review of 2026-12-10, S2 and S1: a batch past its own limits (413
/// `batch_too_large`) wrote nothing, and its files go again alone, each
/// answered as its own request; and an item refused with a time to wait
/// carries it (`retryAfter`) to the engine as a header would.
#[test]
fn a_batch_too_large_goes_file_by_file_and_an_items_wait_is_kept() {
    let server = Server::start(|s| match s.target.split('?').next().unwrap() {
        "/api/v1/sync/batch/files" if s.body.windows(5).any(|w| w == b"big-1") => Reply::json(
            413,
            r#"{"status":413,"code":"batch_too_large","message":"smaller","details":{"files":1}}"#,
        ),
        "/api/v1/sync/batch/files" => Reply::json(
            200,
            &format!(
                r#"{{"results":[{},{{"status":429,"code":"throttled","message":"later","retryAfter":42}}]}}"#,
                batch_done("3", "e3")
            ),
        ),
        _ => Reply::json(201, &entry_body("813", "e2")),
    });
    let mut r = server.remote();
    let requests = [
        UploadRequest {
            epochs: Epochs::none(),
            files: vec![new_file("big-1", b"x"), new_file("big-2", b"y")],
        },
        UploadRequest {
            epochs: Epochs::none(),
            files: vec![new_file("c", b"c"), new_file("d", b"d")],
        },
    ];
    let answers = r.upload_many(&requests, 1);
    for a in &answers[0] {
        assert_eq!(a.as_ref().unwrap().id, RemoteId("813".into()), "{a:?}");
    }
    assert_eq!(server.to("/api/v1/sync/files").len(), 2);
    assert_eq!(answers[1][0].as_ref().unwrap().id, RemoteId("3".into()));
    match &answers[1][1] {
        Err(RemoteError::Api(e)) => {
            assert_eq!(e.code, ErrorCode::Throttled);
            assert_eq!(e.retry_after_s, Some(42));
        }
        other => panic!("{other:?}"),
    }
}

/// An uploaded batch whose answer is lost, cut, refused as a whole or
/// speaks of another number of files answers none of its files as done:
/// each is told what its own request would have been told (a refusal of
/// the request), or that its answer was lost (it may have been written).
#[test]
fn a_batch_without_a_whole_answer_leaves_every_file_unanswered() {
    let server = Server::start(|s| {
        // By the first file's name: which answer this batch gets.
        let named = |name: &str| {
            let quoted = format!("\"{name}\"");
            s.body.windows(quoted.len()).any(|w| w == quoted.as_bytes())
        };
        if named("short") {
            Reply::json(
                200,
                &format!(r#"{{"results":[{}]}}"#, batch_done("1", "e1")),
            )
        } else if named("cut") {
            Reply::json(200, r#"{"results":[{"status":201,"entry":{"id":"1""#).cut_at(20)
        } else if named("epoch") {
            Reply::json(412, r#"{"status":412,"code":"epoch","message":"restored"}"#)
        } else {
            Reply::json(200, r#"{"results":[{"status":201},{"status":301}]}"#)
        }
    });
    let mut r = server.remote();
    let two = |name: &str| UploadRequest {
        epochs: Epochs::none(),
        files: vec![new_file(name, b"x"), new_file("other", b"y")],
    };
    let answers = r.upload_many(&[two("short"), two("cut"), two("epoch"), two("odd")], 1);
    for (i, kind) in ["short", "cut"].iter().enumerate() {
        for a in &answers[i] {
            assert!(matches!(a, Err(RemoteError::Lost(_))), "{kind}: {a:?}");
        }
    }
    for a in &answers[2] {
        assert_eq!(a.as_ref().unwrap_err().code(), Some(&ErrorCode::Epoch));
    }
    // An outcome that is not the contract's is that file's lost answer.
    for a in &answers[3] {
        assert!(matches!(a, Err(RemoteError::Lost(_))), "{a:?}");
    }
}

/// Contract 22.3: whole files asked in one request come back framed,
/// each with the answer its own read would have had; a file's refusal
/// carries no bytes; where the answer is cut, that file and every later
/// one are lost, and the files that came whole before the cut are used.
#[test]
fn a_batch_read_gives_each_file_its_bytes_or_its_refusal() {
    let whole = format!(
        "{{\"id\":\"1\",\"status\":200,\"etag\":\"e1\",\"size\":4,\"hash\":\"{HASH}\",\"mtime\":5}}\ntest\
         {{\"id\":\"2\",\"status\":412,\"code\":\"precondition\",\"message\":\"changed\",\"details\":{{\"failed\":\"ifMatch\"}}}}\n\
         {{\"id\":\"3\",\"status\":200,\"etag\":\"e3\",\"size\":0,\"hash\":null,\"mtime\":5}}\n\
         {{\"id\":\"4\",\"status\":200,\"etag\":\"e9\",\"size\":2,\"mtime\":5}}\nzz\
         {{\"id\":\"5\",\"status\":200,\"etag\":\"e5\",\"size\":6,\"mtime\":5}}\nsixsix\
         {{\"end\":5}}\n"
    );
    let cut = whole.find("sixsix").unwrap() + 3;
    let body = whole.clone();
    let server = Server::start(move |s| {
        let reply = Reply {
            body: body.as_bytes().to_vec(),
            ..Reply::json(200, "")
        };
        if s.json()["files"].as_array().unwrap().len() == 5 {
            reply
        } else {
            // The same answer cut inside the fifth file's bytes.
            Reply {
                body: body.as_bytes()[..cut].to_vec(),
                ..reply
            }
        }
    });
    let mut r = server.remote();
    let ask = |id: &str, etag: &str, len: u64| ReadAsk {
        id: RemoteId(id.into()),
        etag: Etag(etag.into()),
        offset: 0,
        len,
        whole: true,
    };
    let asks = vec![
        ask("1", "e1", 4),
        ask("2", "e2", 9),
        ask("3", "e3", 0),
        ask("4", "e4", 2),
        ask("5", "e5", 6),
    ];
    let answers = r.read_many(std::slice::from_ref(&asks), 4).remove(0);
    let one = answers[0].as_ref().unwrap();
    assert_eq!(
        (one.bytes.as_slice(), one.total, one.hash),
        (&b"test"[..], 4, Some(hash()))
    );
    assert_eq!(one.etag, Etag("e1".into()));
    assert_eq!(
        answers[1].as_ref().unwrap_err().code(),
        Some(&ErrorCode::Precondition)
    );
    let three = answers[2].as_ref().unwrap();
    assert_eq!((three.bytes.len(), three.total, three.hash), (0, 0, None));
    // Bytes of another version than the one asked for are not this
    // read's: lost, and the files after it still read.
    assert!(matches!(answers[3], Err(RemoteError::Lost(_))));
    assert_eq!(answers[4].as_ref().unwrap().bytes, b"sixsix");
    let sent = &server.to("/api/v1/sync/batch/content")[0];
    assert_eq!(sent.method, "POST");
    assert_eq!(sent.json()["files"][1]["id"], "2");
    assert_eq!(sent.json()["files"][1]["etag"], "e2");

    // Cut: six asks get the answer cut in the fifth file; the sixth has
    // no line at all.
    let mut six = asks;
    six.push(ask("6", "e6", 1));
    let answers = r.read_many(&[six], 4).remove(0);
    assert!(answers[0].is_ok() && answers[2].is_ok());
    assert!(matches!(answers[4], Err(RemoteError::Lost(_))));
    assert!(matches!(answers[5], Err(RemoteError::Lost(_))));
}

/// Requests under way together: `at_once` of them are with the server
/// at the same time, each sent once, and the answers come back in the
/// order asked, whatever order they were answered in.
#[test]
fn requests_at_once_overlap_and_answer_in_order() {
    let now = Arc::new(AtomicI64::new(0));
    let most = Arc::new(AtomicI64::new(0));
    let (n, m) = (Arc::clone(&now), Arc::clone(&most));
    let server = Server::start(move |s| {
        let here = n.fetch_add(1, Ordering::SeqCst) + 1;
        m.fetch_max(here, Ordering::SeqCst);
        // The first chunks answer last.
        let index: u64 = s.target.rsplit('/').next().unwrap().parse().unwrap();
        std::thread::sleep(Duration::from_millis(60 + 10 * (8 - index)));
        n.fetch_sub(1, Ordering::SeqCst);
        if index == 3 {
            Reply::json(
                404,
                r#"{"status":404,"code":"upload_gone","message":"gone"}"#,
            )
        } else {
            Reply::json(200, r#"{"chunk":{"index":0,"size":1,"hash":""}}"#)
        }
    });
    let mut r = server.remote();
    let chunks: Vec<ChunkSend> = (1..=8)
        .map(|i| ChunkSend {
            session: "u0123456789abcdef-7".into(),
            index: i,
            body: vec![u8::try_from(i).unwrap(); 3],
            hash: Hash::of(&[u8::try_from(i).unwrap(); 3]),
            blocks: i % 2 == 0,
        })
        .collect();
    let answers = r.send_chunks(&chunks, 4);
    assert_eq!(answers.len(), 8);
    for (i, a) in answers.iter().enumerate() {
        if i == 2 {
            assert_eq!(a.as_ref().unwrap_err().code(), Some(&ErrorCode::UploadGone));
        } else {
            assert!(a.is_ok(), "chunk {}: {a:?}", i + 1);
        }
    }
    let seen = server.seen();
    assert_eq!(seen.len(), 8, "each sent once");
    assert!(seen.iter().any(|s| {
        s.target
            .ends_with("/blocks/uploads/u0123456789abcdef-7/chunks/2")
    }));
    assert!(
        seen.iter()
            .any(|s| s.target.ends_with("/uploads/u0123456789abcdef-7/1"))
    );
    let overlap = most.load(Ordering::SeqCst);
    assert!(
        (2..=4).contains(&overlap),
        "{overlap} requests at once, of 4 allowed"
    );

    // One at a time when asked so.
    most.store(0, Ordering::SeqCst);
    let answers = r.send_chunks(&chunks[..3], 1);
    assert_eq!(answers.len(), 3);
    assert_eq!(most.load(Ordering::SeqCst), 1);
}

/// While a bandwidth limit is set for a direction, its requests go one
/// at a time (the limit is kept by pacing whole requests), and a read of
/// content is paced by the download limit whatever its size.
#[test]
fn a_bandwidth_limit_sends_its_direction_one_at_a_time_and_paces_reads() {
    let now = Arc::new(AtomicI64::new(0));
    let most = Arc::new(AtomicI64::new(0));
    let (n, m) = (Arc::clone(&now), Arc::clone(&most));
    let server = Server::start(move |_| {
        let here = n.fetch_add(1, Ordering::SeqCst) + 1;
        m.fetch_max(here, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(30));
        n.fetch_sub(1, Ordering::SeqCst);
        Reply {
            body: vec![7u8; 1000],
            ..Reply::json(206, "")
                .header("X-Hearth-Size", "1000")
                .header("ETag", "\"e1\"")
                .header("Content-Range", "bytes 0-999/1000")
        }
    });
    let mut r = server.remote();
    // 10 KiB a second down: three reads of 1,000 bytes take two waits of
    // about a tenth of a second.
    r.set_limits(None, Some(10_000));
    let asks: Vec<Vec<ReadAsk>> = (0..3)
        .map(|_| {
            vec![ReadAsk {
                id: RemoteId("1".into()),
                etag: Etag("e1".into()),
                offset: 0,
                len: 1000,
                whole: false,
            }]
        })
        .collect();
    let started = Instant::now();
    let answers = r.read_many(&asks, 4);
    assert!(answers.iter().all(|a| a[0].is_ok()), "{answers:?}");
    assert_eq!(
        most.load(Ordering::SeqCst),
        1,
        "one at a time under a limit"
    );
    assert!(
        started.elapsed() >= Duration::from_millis(190),
        "the download limit paced nothing: {:?}",
        started.elapsed()
    );
}
