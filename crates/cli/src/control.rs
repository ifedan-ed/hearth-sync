//! The control socket: how `status`, `pause`, `folders` and the other
//! commands reach the client that is running.
//!
//! A Unix socket in the home folder, or on Windows the home's named pipe
//! (`system::Endpoint`). One request and one reply per connection, each
//! one line of JSON. Whoever can connect can pause, approve and confirm,
//! so only the owner can: `run` refuses a home that is not its owner's
//! alone (mode 0700), and the socket itself is made 0600; the pipe admits
//! the user alone by its security descriptor and no client on another
//! computer (`hearth_sync_system::pipe`).
//!
//! Invariants:
//!
//! - The socket's thread decides nothing and touches no state: it hands
//!   each request to the host's loop and writes back the loop's reply, so
//!   the engine is only ever used from its one thread.
//! - A request is handed over before the open wait is interrupted, so the
//!   loop always finds it.

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{CliError, CliResult, context};
use crate::status::{FolderLine, StatusReport};
use crate::system::Endpoint;

/// How long a command waits for the running client's reply. The loop
/// answers between two steps, and one step can be a large chunk on a slow
/// line.
const REPLY_TIMEOUT: Duration = Duration::from_secs(300);

/// What a `limits` request does to one bandwidth limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LimitChange {
    /// Left as it is.
    Keep,
    /// No limit.
    Off,
    /// This many KiB a second (above 0).
    To(u64),
}

/// What a command asks of the running client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
pub(crate) enum Request {
    /// What it is doing, what is not synced and why.
    Status,
    /// Stop syncing until `Resume`.
    Pause,
    /// Set the bandwidth limits, and answer what is in force.
    Limits {
        /// The upload limit.
        upload: LimitChange,
        /// The download limit.
        download: LimitChange,
    },
    /// Set how many requests of file content are under way at once, and
    /// answer the number in force.
    Transfers {
        /// The number to set; none: only answer.
        at_once: Option<usize>,
    },
    /// Sync again; also "try again" after a stop whose cause was fixed.
    Resume,
    /// The folders that can be chosen, with their state.
    Folders,
    /// Do not sync this folder (a path from the root).
    Exclude {
        /// The folder, names joined by `/`.
        path: String,
    },
    /// Sync this folder again.
    Include {
        /// The folder, names joined by `/`.
        path: String,
    },
    /// Let the paused mass change go on.
    ApproveMassChange {
        /// The question answered (`mass_change_token` of the status that
        /// showed it); refused when another waits, or without it.
        #[serde(default)]
        token: Option<u64>,
    },
    /// Keep the files the paused mass change would remove: they are put
    /// back where they were removed.
    KeepMassChange {
        /// As above.
        #[serde(default)]
        token: Option<u64>,
    },
    /// The new Hearth instance is the person's.
    ConfirmInstance,
    /// The folder now at the root is the one to sync.
    ConfirmRoot,
    /// End the running client.
    Stop,
}

/// The running client's answer.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub(crate) enum Reply {
    /// Done, with a sentence.
    Done {
        /// What was done.
        text: String,
    },
    /// The status.
    Status(Box<StatusReport>),
    /// The folders.
    Folders {
        /// One line per folder.
        folders: Vec<FolderLine>,
    },
    /// Refused, with the reason.
    Refused {
        /// Why.
        text: String,
    },
}

/// A request on its way to the host's loop, with where the reply goes.
pub(crate) type Asked = (Request, Sender<Reply>);

/// Listens at `endpoint` and hands each request to `deliver` (which
/// queues it for the loop and wakes the loop). Runs on its own thread
/// until the process ends.
pub(crate) fn serve(
    endpoint: &Endpoint,
    deliver: impl Fn(Asked) + Send + 'static,
) -> CliResult<()> {
    let listener = Listener::bind(endpoint)?;
    // Shared by the connections' threads; held only while a request is
    // handed over, never while its reply is awaited.
    let deliver = std::sync::Arc::new(std::sync::Mutex::new(deliver));
    std::thread::Builder::new()
        .name("hearth-sync-control".into())
        .spawn(move || {
            let mut listener = listener;
            while let Some(stream) = listener.next() {
                // Each connection on a thread of its own: a command that
                // never sends its line keeps no other waiting (a pipe has
                // no read timeout).
                let deliver = std::sync::Arc::clone(&deliver);
                let _ = std::thread::Builder::new()
                    .name("hearth-sync-control-1".into())
                    .spawn(move || {
                        let _ = answer(stream, &|asked| {
                            if let Ok(d) = deliver.lock() {
                                d(asked);
                            }
                        });
                    });
            }
        })
        .map(drop)
        .map_err(context("cannot start the control thread"))
}

/// The listening side of an endpoint.
enum Listener {
    #[cfg(unix)]
    Socket(std::os::unix::net::UnixListener),
    #[cfg(windows)]
    Pipe(hearth_sync_system::pipe::PipeServer),
}

/// One connection: a socket, or a pipe's instance.
type Stream = Box<dyn ReadWrite + Send>;

/// Read and write, for one connection of either kind.
trait ReadWrite: Read + Write {}
impl<T: Read + Write> ReadWrite for T {}

impl Listener {
    fn bind(endpoint: &Endpoint) -> CliResult<Listener> {
        match endpoint {
            #[cfg(unix)]
            Endpoint::Socket(path) => {
                use std::os::unix::fs::PermissionsExt as _;
                // A socket left by a client that was killed; the home's
                // lock, which the caller holds, says no other client is
                // using it.
                match std::fs::remove_file(path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(context("cannot remove the old control socket")(e)),
                }
                let l = std::os::unix::net::UnixListener::bind(path)
                    .map_err(context("cannot open the control socket"))?;
                // Between the two calls the socket has the mode the
                // process's mask gives it; the home, which nobody else can
                // enter, covers that moment.
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
                    .map_err(context("cannot set the control socket's mode"))?;
                Ok(Listener::Socket(l))
            }
            #[cfg(windows)]
            Endpoint::Pipe(name) => hearth_sync_system::pipe::PipeServer::bind(name)
                .map(Listener::Pipe)
                .map_err(context(
                    "cannot open the control pipe (another program may hold its name)",
                )),
        }
    }

    /// The next connection.
    fn next(&mut self) -> Option<Stream> {
        loop {
            let got: std::io::Result<Stream> = match self {
                #[cfg(unix)]
                Listener::Socket(l) => l.accept().and_then(|(s, _)| {
                    s.set_read_timeout(Some(Duration::from_secs(10)))?;
                    Ok(Box::new(s) as Stream)
                }),
                #[cfg(windows)]
                Listener::Pipe(p) => p.accept().map(|f| Box::new(f) as Stream),
            };
            match got {
                Ok(s) => return Some(s),
                // One connection that failed (a client gone at once) is
                // not the listener's end; a pause keeps a listener that
                // fails again and again from spinning.
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    }
}

/// Reads one request, has it answered, writes the reply.
fn answer(mut stream: Stream, deliver: &impl Fn(Asked)) -> std::io::Result<()> {
    let mut line = String::new();
    BufReader::new(&mut stream).read_line(&mut line)?;
    let reply = match serde_json::from_str::<Request>(&line) {
        Ok(request) => {
            let (tx, rx): (Sender<Reply>, Receiver<Reply>) = channel();
            deliver((request, tx));
            rx.recv_timeout(REPLY_TIMEOUT).unwrap_or(Reply::Refused {
                text: "the client did not answer in time".into(),
            })
        }
        Err(e) => Reply::Refused {
            text: format!("not a request: {e}"),
        },
    };
    let mut out = serde_json::to_string(&reply)?;
    out.push('\n');
    stream.write_all(out.as_bytes())?;
    // Closed after this, a pipe still hands over what was written to it.
    stream.flush()
}

/// Asks the running client. None when no client is running in this home.
pub(crate) fn ask(endpoint: &Endpoint, request: &Request) -> CliResult<Option<Reply>> {
    let Some(stream) = connect(endpoint)? else {
        return Ok(None);
    };
    let request = request.clone();
    // The exchange on a thread of its own, bounded: a pipe has no read
    // timeout, and a client that hangs must not hang the command.
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("hearth-sync-ask".into())
        .spawn(move || {
            let _ = tx.send(exchange(stream, &request));
        })
        .map_err(context("cannot ask the running client"))?;
    match rx.recv_timeout(REPLY_TIMEOUT + Duration::from_secs(5)) {
        Ok(r) => r.map(Some),
        Err(_) => Err(CliError::new("the running client did not answer")),
    }
}

/// A connection to the running client; none when nobody listens.
fn connect(endpoint: &Endpoint) -> CliResult<Option<Stream>> {
    match endpoint {
        #[cfg(unix)]
        Endpoint::Socket(path) => match std::os::unix::net::UnixStream::connect(path) {
            Ok(s) => Ok(Some(Box::new(s))),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                ) =>
            {
                Ok(None)
            }
            Err(e) => Err(context("cannot reach the running client")(e)),
        },
        #[cfg(windows)]
        Endpoint::Pipe(name) => hearth_sync_system::pipe::connect(name, Duration::from_secs(10))
            .map(|f| f.map(|f| Box::new(f) as Stream))
            .map_err(context("cannot reach the running client")),
    }
}

/// Writes the request's line and reads the reply's.
fn exchange(mut stream: Stream, request: &Request) -> CliResult<Reply> {
    let mut out = serde_json::to_string(request).map_err(context("cannot ask"))?;
    out.push('\n');
    stream
        .write_all(out.as_bytes())
        .and_then(|()| stream.flush())
        .map_err(context("cannot ask the running client"))?;
    let mut line = String::new();
    BufReader::new(&mut stream)
        .read_line(&mut line)
        .map_err(context("the running client did not answer"))?;
    serde_json::from_str(&line)
        .map_err(|e| CliError::new(format!("the running client's answer cannot be read: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An endpoint of the test's own: a socket in its scratch folder, or a
    /// pipe named for the test and the process.
    fn endpoint(d: &std::path::Path, tag: &str) -> Endpoint {
        #[cfg(unix)]
        {
            let _ = tag;
            Endpoint::Socket(d.join("control.sock"))
        }
        #[cfg(windows)]
        {
            let _ = d;
            Endpoint::Pipe(format!(
                r"\\.\pipe\hearth-sync-test-{tag}-{}",
                std::process::id()
            ))
        }
    }

    #[test]
    fn a_request_is_delivered_and_its_reply_comes_back() {
        let d = tempfile::tempdir().unwrap();
        let path = endpoint(d.path(), "delivered");
        // No client running: nothing to ask.
        assert!(ask(&path, &Request::Status).unwrap().is_none());
        // A socket file left by a client that was killed is replaced.
        #[cfg(unix)]
        std::fs::write(d.path().join("control.sock"), "").unwrap();
        serve(&path, |(request, reply): Asked| {
            let text = match request {
                Request::Exclude { path } => format!("left out: {path}"),
                Request::Pause => "paused".into(),
                other => format!("{other:?}"),
            };
            let answer = if text == "paused" {
                Reply::Refused { text }
            } else {
                Reply::Done { text }
            };
            let _ = reply.send(answer);
        })
        .unwrap();
        // Note 32: the socket is its owner's alone (the pipe's descriptor:
        // hearth_sync_system::pipe's tests).
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            let mode = std::fs::metadata(d.path().join("control.sock"))
                .unwrap()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let asked = Request::Exclude {
            path: "Photos/Raw".into(),
        };
        match ask(&path, &asked).unwrap() {
            Some(Reply::Done { text }) => assert_eq!(text, "left out: Photos/Raw"),
            other => panic!("{other:?}"),
        }
        // One connection after another, each with its own reply.
        match ask(&path, &Request::Pause).unwrap() {
            Some(Reply::Refused { text }) => assert_eq!(text, "paused"),
            other => panic!("{other:?}"),
        }
        // An answer from a program older than its token is read, and has
        // none.
        let old: Request = serde_json::from_str("{\"ask\":\"approve_mass_change\"}").unwrap();
        assert_eq!(old, Request::ApproveMassChange { token: None });
        // What is not a request is refused without reaching the loop.
        let mut stream = connect(&path).unwrap().unwrap();
        stream
            .write_all(b"{\"ask\":\"format-the-disk\"}\n")
            .unwrap();
        let mut line = String::new();
        BufReader::new(&mut stream).read_line(&mut line).unwrap();
        match serde_json::from_str::<Reply>(&line).unwrap() {
            Reply::Refused { text } => assert!(text.starts_with("not a request"), "{text}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_loop_that_drops_the_request_is_told_as_no_answer() {
        let d = tempfile::tempdir().unwrap();
        let path = endpoint(d.path(), "dropped");
        // The sender of the reply is dropped without a word, as when the
        // loop ended between taking the request and answering it.
        serve(&path, |(_, reply): Asked| drop(reply)).unwrap();
        match ask(&path, &Request::Stop).unwrap() {
            Some(Reply::Refused { text }) => assert!(text.contains("did not answer"), "{text}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn requests_and_replies_are_one_line_of_json() {
        let asked = Request::Include { path: "a/b".into() };
        let line = serde_json::to_string(&asked).unwrap();
        assert_eq!(line, r#"{"ask":"include","path":"a/b"}"#);
        assert_eq!(serde_json::from_str::<Request>(&line).unwrap(), asked);
        let reply = serde_json::to_string(&Reply::Done { text: "ok".into() }).unwrap();
        assert_eq!(reply, r#"{"reply":"done","text":"ok"}"#);
    }
}
