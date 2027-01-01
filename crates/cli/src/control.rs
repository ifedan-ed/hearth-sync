//! The control socket: how `status`, `pause`, `folders` and the other
//! commands reach the client that is running.
//!
//! A Unix socket in the home folder. One request and one reply per
//! connection, each one line of JSON. Whoever can connect can pause,
//! approve and confirm, so only the owner can: `run` refuses a home that
//! is not its owner's alone (mode 0700), and the socket itself is made
//! 0600.
//!
//! Invariants:
//!
//! - The socket's thread decides nothing and touches no state: it hands
//!   each request to the host's loop and writes back the loop's reply, so
//!   the engine is only ever used from its one thread.
//! - A request is handed over before the open wait is interrupted, so the
//!   loop always finds it.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{CliError, CliResult, context};
use crate::status::{FolderLine, StatusReport};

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

/// Listens on the socket at `path` and hands each request to `deliver`
/// (which queues it for the loop and wakes the loop). Runs on its own
/// thread until the process ends.
pub(crate) fn serve(path: &Path, deliver: impl Fn(Asked) + Send + 'static) -> CliResult<()> {
    // A socket left by a client that was killed; the home's lock, which
    // the caller holds, says no other client is using it.
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(context("cannot remove the old control socket")(e)),
    }
    let listener = UnixListener::bind(path).map_err(context("cannot open the control socket"))?;
    // Between the two calls the socket has the mode the process's mask
    // gives it; the home, which nobody else can enter, covers that moment.
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .map_err(context("cannot set the control socket's mode"))?;
    std::thread::Builder::new()
        .name("hearth-sync-control".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                // One at a time: commands are rare and each is one line.
                let _ = answer(&stream, &deliver);
            }
        })
        .map(drop)
        .map_err(context("cannot start the control thread"))
}

/// Reads one request, has it answered, writes the reply.
fn answer(stream: &UnixStream, deliver: &impl Fn(Asked)) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line)?;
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
    let mut stream = stream;
    stream.write_all(out.as_bytes())
}

/// Asks the running client. None when no client is running in this home.
pub(crate) fn ask(path: &Path, request: &Request) -> CliResult<Option<Reply>> {
    let stream = match UnixStream::connect(path) {
        Ok(s) => s,
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) =>
        {
            return Ok(None);
        }
        Err(e) => return Err(context("cannot reach the running client")(e)),
    };
    stream
        .set_read_timeout(Some(REPLY_TIMEOUT + Duration::from_secs(5)))
        .map_err(context("cannot reach the running client"))?;
    let mut out = serde_json::to_string(request).map_err(context("cannot ask"))?;
    out.push('\n');
    (&stream)
        .write_all(out.as_bytes())
        .map_err(context("cannot ask the running client"))?;
    let mut line = String::new();
    BufReader::new(&stream)
        .read_line(&mut line)
        .map_err(context("the running client did not answer"))?;
    serde_json::from_str(&line)
        .map(Some)
        .map_err(|e| CliError::new(format!("the running client's answer cannot be read: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    #[test]
    fn a_request_is_delivered_and_its_reply_comes_back() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("control.sock");
        // No client running: nothing to ask.
        assert!(ask(&path, &Request::Status).unwrap().is_none());
        // A socket file left by a client that was killed is replaced.
        std::fs::write(&path, "").unwrap();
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
        // Note 32: the socket is its owner's alone.
        assert_eq!(std::fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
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
        let mut stream = UnixStream::connect(&path).unwrap();
        stream
            .write_all(b"{\"ask\":\"format-the-disk\"}\n")
            .unwrap();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        match serde_json::from_str::<Reply>(&line).unwrap() {
            Reply::Refused { text } => assert!(text.starts_with("not a request"), "{text}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_loop_that_drops_the_request_is_told_as_no_answer() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("control.sock");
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
