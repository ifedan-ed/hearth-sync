//! The control channel's named pipe (`\\.\pipe\<name>`): the server the
//! running client listens on, and the client side its commands use.
//!
//! Invariants:
//!
//! - Every instance of the server's pipe carries a security descriptor
//!   whose access list grants the user who runs the client alone (its
//!   owner the same user), and refuses clients on another computer
//!   (`PIPE_REJECT_REMOTE_CLIENTS`): a pipe name is one namespace for the
//!   whole computer, and whoever may connect may pause, approve and
//!   confirm.
//! - The first instance is made with `FILE_FLAG_FIRST_PIPE_INSTANCE`: if
//!   another program made a pipe of that name first (to catch the user's
//!   commands), the server fails to start instead of sharing the name.
//! - The client side speaks only to a pipe whose owner is the same user,
//!   and lets the other end know who it is, never act as it: another
//!   account can make a pipe of this name while the client is not running.
//! - There is always an instance waiting while the server runs: the next
//!   one is made before a connected one is handed over, so a client never
//!   finds the name missing between two commands (which it would read as
//!   "not running").

use std::fs::File;
use std::io;
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::{FromRawHandle as _, OwnedHandle};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT, WaitNamedPipeW,
};

use crate::sid::{self, Descriptor};

/// `ERROR_FILE_NOT_FOUND`, `ERROR_PIPE_BUSY`.
const ERROR_FILE_NOT_FOUND: i32 = 2;
const ERROR_PIPE_BUSY: i32 = 231;

/// The server side: instances of one pipe, each for one connection.
pub struct PipeServer {
    /// The pipe's name, zero-ended.
    name: Vec<u16>,
    /// The descriptor every instance carries.
    sd: Descriptor,
    /// The instance waiting for the next client.
    waiting: OwnedHandle,
}

impl std::fmt::Debug for PipeServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PipeServer")
    }
}

impl PipeServer {
    /// Serves the pipe `name` (`\\.\pipe\...`), for the user who runs
    /// this process alone.
    ///
    /// # Errors
    ///
    /// The system's error; `ERROR_ACCESS_DENIED` when another program
    /// already serves that name.
    pub fn bind(name: &str) -> io::Result<PipeServer> {
        let user = sid::user_sid()?;
        // GA: all rights, for the user alone; P: nothing inherited.
        let sd = Descriptor::from_sddl(&format!("O:{user}D:P(A;;GA;;;{user})"))?;
        let name = sid::wide(name);
        let waiting = instance(&name, &sd, true)?;
        Ok(PipeServer { name, sd, waiting })
    }

    /// Waits for the next client and hands over its connection; the next
    /// instance is waiting before it returns, also when it fails.
    ///
    /// # Errors
    ///
    /// The system's error.
    pub fn accept(&mut self) -> io::Result<File> {
        use std::os::windows::io::AsRawHandle as _;
        // SAFETY: the instance is a live pipe handle of ours, opened for
        // waiting (not overlapped: no record is passed).
        let ok = unsafe { ConnectNamedPipe(self.waiting.as_raw_handle(), std::ptr::null_mut()) };
        if ok == 0 {
            let e = io::Error::last_os_error();
            // A client that connected between the instance's making and
            // this call is connected all the same.
            if e.raw_os_error() != Some(i32::try_from(ERROR_PIPE_CONNECTED).unwrap_or(535)) {
                // A client that connected and died before this call leaves
                // the instance closing (`ERROR_NO_DATA`), and every later
                // wait on it would answer the same: a new one takes over.
                self.waiting = instance(&self.name, &self.sd, false)?;
                return Err(e);
            }
        }
        let next = instance(&self.name, &self.sd, false)?;
        Ok(File::from(std::mem::replace(&mut self.waiting, next)))
    }
}

/// Makes one instance of the pipe.
fn instance(name: &[u16], sd: &Descriptor, first: bool) -> io::Result<OwnedHandle> {
    let attrs = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(u32::MAX),
        lpSecurityDescriptor: sd.as_ptr(),
        bInheritHandle: 0,
    };
    let open = PIPE_ACCESS_DUPLEX
        | if first {
            FILE_FLAG_FIRST_PIPE_INSTANCE
        } else {
            0
        };
    // SAFETY: `name` is a live zero-ended string, `attrs` and the
    // descriptor it points to are live for the call, which only reads
    // them; on success the system returns a new handle that we own.
    let h = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            open,
            PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            64 * 1024,
            64 * 1024,
            0,
            &raw const attrs,
        )
    };
    if h == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new handle of ours (checked above).
    Ok(unsafe { OwnedHandle::from_raw_handle(h) })
}

/// Connects to the pipe `name` as a client. None when nobody serves it
/// (the client is not running). A pipe whose instances are all busy is
/// waited for, up to `wait`.
///
/// # Errors
///
/// The system's error; a pipe of another account's is
/// `ErrorKind::PermissionDenied`; a pipe still busy after `wait` is
/// `ErrorKind::TimedOut`.
pub fn connect(name: &str, wait: Duration) -> io::Result<Option<File>> {
    let end = Instant::now() + wait;
    let wide = sid::wide(name);
    loop {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(name)
        {
            Ok(f) if sid::owner_is_this_user(&f)? => return Ok(Some(f)),
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "another account's program holds the name of the control pipe",
                ));
            }
            Err(e) if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND) => return Ok(None),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                let left = end.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "the pipe stayed busy",
                    ));
                }
                let ms = u32::try_from(left.as_millis()).unwrap_or(u32::MAX).max(1);
                // SAFETY: `wide` is a live zero-ended string for the call.
                unsafe { WaitNamedPipeW(wide.as_ptr(), ms) };
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead as _, BufReader, Write as _};

    fn name(tag: &str) -> String {
        format!(r"\\.\pipe\hearth-sync-test-{tag}-{}", std::process::id())
    }

    #[test]
    fn a_line_goes_and_a_line_comes_back_and_the_next_client_finds_the_pipe() {
        let n = name("echo");
        let mut server = PipeServer::bind(&n).unwrap();
        let t = std::thread::spawn(move || {
            for _ in 0..3 {
                let mut c = server.accept().unwrap();
                let mut line = String::new();
                BufReader::new(&c).read_line(&mut line).unwrap();
                c.write_all(format!("got {line}").as_bytes()).unwrap();
                c.flush().unwrap();
            }
        });
        for i in 0..3 {
            let mut c = connect(&n, Duration::from_secs(5))
                .unwrap()
                .expect("served");
            c.write_all(format!("{i}\n").as_bytes()).unwrap();
            let mut line = String::new();
            BufReader::new(&c).read_line(&mut line).unwrap();
            assert_eq!(line, format!("got {i}\n"));
        }
        t.join().unwrap();
    }

    /// A command killed between its connection and the server's wait for it
    /// left an instance on which every later wait failed: no command was
    /// answered any more until the client was started again.
    #[test]
    fn a_client_that_died_before_the_wait_does_not_end_the_service() {
        let n = name("died");
        let mut server = PipeServer::bind(&n).unwrap();
        drop(
            connect(&n, Duration::from_secs(5))
                .unwrap()
                .expect("served"),
        );
        let first = server.accept();
        println!("the wait after the death: {first:?}");
        drop(first);
        let t = std::thread::spawn(move || {
            let mut c = server.accept().expect("a fresh instance waits");
            let mut line = String::new();
            BufReader::new(&c).read_line(&mut line).unwrap();
            c.write_all(format!("got {line}").as_bytes()).unwrap();
        });
        let mut c = connect(&n, Duration::from_secs(5))
            .unwrap()
            .expect("served");
        c.write_all(b"after\n").unwrap();
        let mut line = String::new();
        BufReader::new(&c).read_line(&mut line).unwrap();
        assert_eq!(line, "got after\n");
        t.join().unwrap();
    }

    /// A pipe of that name whose owner is not the user is not spoken to.
    /// The group of administrators stands for another account here: a test
    /// run by an administrator may give a pipe to it, and no other.
    #[test]
    fn a_pipe_of_another_owner_is_not_spoken_to() {
        let n = name("other");
        let sd = Descriptor::from_sddl("O:BAD:P(A;;GA;;;WD)").unwrap();
        match instance(&sid::wide(&n), &sd, true) {
            Ok(_theirs) => {
                let e = connect(&n, Duration::from_secs(1)).unwrap_err();
                assert_eq!(e.kind(), io::ErrorKind::PermissionDenied, "{e}");
            }
            Err(e) => println!("not run by an administrator ({e}): that scene is not run"),
        }
    }

    #[test]
    fn nobody_serving_is_not_running() {
        assert!(
            connect(&name("none"), Duration::from_secs(1))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a_name_taken_by_another_program_is_refused() {
        let n = name("taken");
        let _first = PipeServer::bind(&n).unwrap();
        assert!(PipeServer::bind(&n).is_err());
    }

    #[test]
    fn the_pipe_admits_the_user_alone() {
        use std::os::windows::io::AsRawHandle as _;
        let n = name("acl");
        let server = PipeServer::bind(&n).unwrap();
        let mut need = 0u32;
        // The descriptor as the system holds it for the instance.
        let mut buf = vec![0u64; 512];
        // SAFETY: the instance is a live handle; the buffer is ours and its
        // size is passed.
        let ok = unsafe {
            windows_sys::Win32::Security::GetKernelObjectSecurity(
                server.waiting.as_raw_handle(),
                0x1 | 0x4,
                buf.as_mut_ptr().cast(),
                u32::try_from(buf.len() * 8).unwrap(),
                &raw mut need,
            )
        };
        assert_ne!(ok, 0, "{}", io::Error::last_os_error());
        // SAFETY: the call succeeded: a valid descriptor.
        let text = unsafe { sid::to_sddl(buf.as_mut_ptr().cast(), 0x1 | 0x4) }.unwrap();
        // The owner and the one entry are the user (as SIDs: the text may
        // write the user by a short name), the list protected.
        let user = sid::user_sid().unwrap();
        let (owner, dacl) = text.strip_prefix("O:").unwrap().split_once("D:").unwrap();
        assert!(sid::same_account(owner, &user), "{text}");
        let ace = dacl
            .strip_prefix("P(A;;FA;;;")
            .and_then(|r| r.strip_suffix(')'));
        assert!(ace.is_some_and(|a| sid::same_account(a, &user)), "{text}");
    }
}
