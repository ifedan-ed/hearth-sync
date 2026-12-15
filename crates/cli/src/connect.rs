//! `connect` and `disconnect`: signing a device in (sync-api.md 3) and
//! out again.
//!
//! Invariants:
//!
//! - The token is stored durably before the settings that say "this
//!   device is connected" are written: a crash between the two leaves a
//!   token without settings, which `connect` replaces, never settings
//!   without a token.
//! - A device is forgotten in the reverse order: the state database, the
//!   token, the settings last. `connect` removes a state database it
//!   finds without settings before anything else, so no device ever runs
//!   on the state of another.
//! - Hearth's page for a browser approval is handed to this machine's
//!   browser only if it is an address of the server signed in to; what a
//!   server answers never chooses what a program here is started with.
//! - Nothing in the synced folder is touched by either command. What is
//!   synced there stays where it is after a disconnect.
//! - The token is kept in a file only when the person said so
//!   (`--token-store file`): there is no silent choice of where a secret
//!   lives (docs/sync.md 4.6).
//! - With `--events` (a desktop app drives the sign-in) standard output
//!   carries JSON lines only, one `ConnectEvent` each, and the last line
//!   written is always a final one (`connected`, `denied`, `expired`,
//!   `failed`): the app never has to guess from words how the sign-in
//!   ended. When a line cannot be written the app is gone: nothing more
//!   is written, and a sign-in not yet allowed ends there (exit 1); a
//!   device already connected stays connected. No browser is opened by
//!   this program then; the app opens the page on this same machine,
//!   and only a page at the address of the server signed in to, for a
//!   browser grant and a code grant alike.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;

use hearth_sync_remote::{
    Approval, Connected, FileTokenStore, Grant, GrantError, HttpRemote, Origin, Poll, SignIn,
    TokenStore,
};

use crate::error::{CliError, CliResult, context};
use crate::home::{Home, Settings, check_apart};
use crate::host::{VERSION, agent_name, probe_root};

/// What `connect` was given.
pub(crate) struct ConnectArgs<'a> {
    pub(crate) server: &'a str,
    pub(crate) folder: &'a Path,
    pub(crate) name: Option<&'a str>,
    /// Approve with a typed code instead of in this machine's browser.
    pub(crate) typed_code: bool,
    pub(crate) exclude: &'a [String],
    /// Tell a desktop app the grant and its outcome as JSON lines
    /// (`ConnectEvent`), and open no browser here.
    pub(crate) events: bool,
}

/// One line of `connect --events`: what a desktop app reads to draw the
/// sign-in. The form is the desktop's protocol (hearth-native,
/// core/crates/desktop, `protocol::ConnectEvent`), field for field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub(crate) enum ConnectEvent {
    /// The grant started: Hearth's page, and the code to type there for
    /// a code grant (empty for an approval in the browser).
    Grant {
        verify_url: String,
        code: String,
        expires_in: u64,
    },
    /// Allowed: the token and the settings are stored.
    Connected { user: String, device: String },
    /// The person pressed Cancel on Hearth's page.
    Denied,
    /// Nobody decided in time.
    Expired,
    /// Anything else, with the reason.
    Failed { text: String },
}

/// Writes one event line to `out` (standard output, the app's pipe) and
/// flushes it. A write that fails (the app closed the pipe: EPIPE, since
/// a Rust program ignores SIGPIPE) is the caller's to act on, never a
/// panic (the review of 2026-12-15, finding 3).
fn tell(out: &mut impl std::io::Write, event: &ConnectEvent) -> std::io::Result<()> {
    let line = serde_json::to_string(event).map_err(std::io::Error::other)?;
    writeln!(out, "{line}")?;
    out.flush()
}

/// `tell` on standard output.
fn tell_stdout(event: &ConnectEvent) -> std::io::Result<()> {
    tell(&mut std::io::stdout().lock(), event)
}

/// The device's name when none is given: the machine's host name.
fn default_name() -> CliResult<String> {
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname").map_err(context(
        "cannot read this machine's name; give one with --name",
    ))?;
    let name = name.trim();
    if name.is_empty() {
        return Err(CliError::new(
            "this machine has no name; give one with --name",
        ));
    }
    Ok(name.chars().take(64).collect())
}

/// The synced folder as an absolute path; it must exist and be a folder.
fn absolute_folder(folder: &Path) -> CliResult<PathBuf> {
    let abs = std::fs::canonicalize(folder).map_err(|e| {
        CliError::new(format!(
            "{}: {e} (make the folder first; an empty one is fine)",
            folder.display()
        ))
    })?;
    if !abs.is_dir() {
        return Err(CliError::new(format!("{} is not a folder", abs.display())));
    }
    Ok(abs)
}

/// Connects this device: starts a grant, has the person approve it (in
/// this machine's browser, or by a typed code), stores the token and the
/// settings. With `--events` every way it ends is also told as the last
/// event line, so a refusal before the grant (a folder that is not there,
/// a server that is not a Hearth) reaches the app as `failed`.
pub(crate) fn connect(home: &Home, args: &ConnectArgs<'_>) -> CliResult<()> {
    let result = connect_device(home, args);
    if args.events {
        match &result {
            Ok(()) => {}
            // The last line; if the app is gone there is nobody to tell,
            // and the exit code and standard error still say it.
            Err(Ended::Denied) => drop(tell_stdout(&ConnectEvent::Denied)),
            Err(Ended::Expired(_)) => drop(tell_stdout(&ConnectEvent::Expired)),
            Err(Ended::Failed(e)) => drop(tell_stdout(&ConnectEvent::Failed {
                text: e.to_string(),
            })),
        }
    }
    result.map_err(|e| match e {
        Ended::Failed(e) => e,
        Ended::Denied => CliError::new(GrantError::Denied.to_string()),
        Ended::Expired(approval) => CliError::new(ran_out(approval)),
    })
}

/// How a sign-in that did not connect ended: the two outcomes a desktop
/// app shows on their own, and everything else with its reason.
enum Ended {
    Denied,
    /// With the kind of grant, whose words differ.
    Expired(Approval),
    Failed(CliError),
}

impl From<CliError> for Ended {
    fn from(e: CliError) -> Self {
        Ended::Failed(e)
    }
}

/// `connect`'s work; see `connect`.
fn connect_device(home: &Home, args: &ConnectArgs<'_>) -> Result<(), Ended> {
    home.create()?;
    let _lock = home.lock()?;
    if home.is_connected() {
        return Err(CliError::new(format!(
            "a device is already connected in {} (hearth-sync disconnect first, or use another --home)",
            home.dir().display()
        ))
        .into());
    }
    // A database without settings is what a disconnect cut short left: it
    // is another device's state, and it goes before anything else is done.
    home.remove_state()?;
    let origin = Origin::parse(args.server).map_err(context("the server's address"))?;
    let root = absolute_folder(args.folder)?;
    check_apart(home.dir(), &root)?;
    // The volume is measured now so that one the engine cannot sync on is
    // refused before the person signs in; the engine measures it again at
    // every start and keeps the facts with its state (docs/sync.md 3.8).
    probe_root(&root)?;
    let name = match args.name {
        Some(n) => n.trim().to_owned(),
        None => default_name()?,
    };

    let sign_in = SignIn::new(origin.clone(), &agent_name())
        .map_err(context("cannot reach Hearth at that address"))?;
    let approval = if args.typed_code {
        Approval::Code
    } else if sign_in.offers_browser_approval() {
        Approval::Browser
    } else {
        if !args.events {
            println!("This Hearth has no approval in the browser yet; a code is used instead.");
        }
        Approval::Code
    };
    let grant = sign_in
        .start(&name, "linux", &format!("hearth-sync/{VERSION}"), approval)
        .map_err(|e| {
            CliError::new(match approval {
                Approval::Browser => format!(
                    "Hearth did not start the sign-in: {e}. To approve with a short code \
                     instead, run connect again with --code"
                ),
                Approval::Code => format!("Hearth did not start the sign-in: {e}"),
            })
        })?;
    if args.events {
        tell_grant(&origin, &grant)?;
    } else {
        ask_the_person(&origin, &grant)?;
    }
    let connected = wait_for_the_person(&sign_in, &grant, approval)?;

    FileTokenStore::new(&home.token_path())
        .save(&connected.token)
        .map_err(context("the token could not be stored"))?;
    home.save(&Settings {
        server: origin.as_str().to_owned(),
        root: root.clone(),
        device_name: connected.device_name.clone(),
        username: connected.username.clone(),
        exclude_pending: args
            .exclude
            .iter()
            .map(|p| {
                p.split('/')
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .filter(|p| !p.is_empty())
            .collect(),
        paused: false,
        upload_kib: None,
        download_kib: None,
        transfers: None,
    })?;
    if args.events {
        let told = tell_stdout(&ConnectEvent::Connected {
            user: connected.username.clone(),
            device: connected.device_name.clone(),
        });
        if let Err(e) = told {
            // The token and the settings are stored: the device is
            // connected whether or not the app heard it.
            eprintln!("connected, but the app that asked was gone ({e})");
        }
    } else {
        println!(
            "Connected as {} ({}). {} will be synced with their files.",
            connected.display_name,
            connected.username,
            root.display()
        );
        println!("Start syncing with: hearth-sync run");
    }
    Ok(())
}

/// Hands the grant to the desktop app as its event.
fn tell_grant(origin: &Origin, grant: &Grant) -> CliResult<()> {
    let event = grant_event(
        origin,
        &grant.verify_url,
        grant.code.as_deref(),
        grant.expires_in_s,
    )?;
    tell_stdout(&event).map_err(|e| {
        CliError::new(format!(
            "the app that started the sign-in is gone ({e}); nothing was connected"
        ))
    })
}

/// The `grant` event for a grant's page and code. The app opens the page
/// on this machine (and shows a code grant's as a QR code), so the page
/// is checked as before this program opens one itself, for both kinds of
/// grant: what a server answers never chooses what a program here opens
/// (the review of 2026-12-15, finding 2).
fn grant_event(
    origin: &Origin,
    verify_url: &str,
    code: Option<&str>,
    expires_in: u64,
) -> CliResult<ConnectEvent> {
    Ok(ConnectEvent::Grant {
        verify_url: browser_page(origin, verify_url)?.to_owned(),
        code: code.unwrap_or_default().to_owned(),
        expires_in,
    })
}

/// Polls the grant at its interval until the person decided or its time
/// ran out.
fn wait_for_the_person(
    sign_in: &SignIn,
    grant: &Grant,
    approval: Approval,
) -> Result<Box<Connected>, Ended> {
    let deadline = Instant::now() + Duration::from_secs(grant.expires_in_s);
    loop {
        std::thread::sleep(grant.interval());
        match sign_in.poll(grant) {
            Ok(Poll::Connected(c)) => return Ok(c),
            Ok(Poll::Pending) if Instant::now() < deadline => {}
            Ok(Poll::Pending) | Err(GrantError::Expired) => return Err(Ended::Expired(approval)),
            Err(GrantError::Denied) => return Err(Ended::Denied),
            // A poll that got no answer is asked again: the grant is
            // spent only by an answer that carried the token.
            Err(GrantError::Remote(e)) if e.code().is_none() && Instant::now() < deadline => {
                eprintln!("(no answer from Hearth, trying again: {e})");
            }
            Err(e) => return Err(CliError::new(e.to_string()).into()),
        }
    }
}

/// The words when nobody approved in time. A browser grant's page is
/// good for that grant alone: the sign-in ends here, and a new `connect`
/// opens a new page.
fn ran_out(approval: Approval) -> String {
    match approval {
        Approval::Browser => "nobody pressed Allow in time. The page that was opened is no \
            longer good and is not used again: run connect once more, and a new page is opened"
            .into(),
        Approval::Code => GrantError::Expired.to_string(),
    }
}

/// The page to open in this machine's browser for a browser grant: the
/// grant's page, if it is an address of the server signed in to (the same
/// scheme, host and port, parsed). Anything else is refused: it would be
/// the server's answer choosing what a program on this machine is given.
fn browser_page<'a>(origin: &Origin, page: &'a str) -> CliResult<&'a str> {
    if origin.holds(page) {
        Ok(page)
    } else {
        Err(CliError::new(
            "Hearth named a page to open that is not at its own address; nothing was opened. \
             To approve with a short code instead, run connect again with --code",
        ))
    }
}

/// Tells the person what to do for a grant: for a browser grant, opens
/// Hearth's page in this machine's browser; for a code grant, shows the
/// page's address and the code.
fn ask_the_person(origin: &Origin, grant: &Grant) -> CliResult<()> {
    if let Some(code) = &grant.code {
        println!("To connect this device, open this page in a browser and sign in:");
        println!();
        println!("    {}", grant.verify_url);
        println!();
        println!("and type this code there:");
        println!();
        println!("    {code}");
    } else {
        // The page is for this machine's browser only: it is never
        // offered as something to carry to another machine (3.1).
        let page = browser_page(origin, &grant.verify_url)?;
        let opened = std::process::Command::new("xdg-open")
            .arg(page)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !opened {
            return Err(CliError::new(
                "no browser could be opened on this machine. Run connect again with --code \
                 to approve with a short code from another machine",
            ));
        }
        println!("Hearth's page was opened in your browser: sign in there and press Allow.");
        println!(
            "(You have {} seconds. If no page appeared, run connect again with --code.)",
            grant.expires_in_s
        );
    }
    println!();
    println!("Waiting for you to confirm ...");
    Ok(())
}

/// Disconnects this device: the server ends its token, and the client
/// forgets the token, the settings and its state. The synced folder
/// stays as it is.
pub(crate) fn disconnect(home: &Home) -> CliResult<()> {
    let _lock = home.lock()?;
    let settings = home.load()?;
    let origin = Origin::parse(&settings.server).map_err(context("the server's address"))?;
    let mut tokens = FileTokenStore::new(&home.token_path());
    match HttpRemote::new(origin, &agent_name(), tokens.clone()) {
        Ok(mut remote) => match remote.disconnect() {
            Ok(()) => println!("Hearth has removed this device."),
            // The token had ended already: there is nothing left to end.
            Err(e)
                if matches!(
                    e.code(),
                    Some(
                        hearth_sync_core::remote::ErrorCode::Unauthorized
                            | hearth_sync_core::remote::ErrorCode::DeviceRevoked
                    )
                ) =>
            {
                println!("Hearth had already removed this device.");
            }
            Err(e) => {
                return Err(CliError::new(format!(
                    "Hearth could not be told ({e}). Nothing was changed; try again, or remove \
                     the device in Hearth under Security and run this again with --forget"
                )));
            }
        },
        Err(hearth_sync_remote::TokenStoreError::Missing) => {}
        Err(e) => return Err(CliError::new(e.to_string())),
    }
    forget_here(home, &mut tokens)?;
    println!(
        "This device is disconnected. {} was not touched.",
        settings.root.display()
    );
    Ok(())
}

/// Forgets the device on this machine, in the order that leaves nothing
/// half: the state database, then the token, the settings last. Cut
/// short at any point, the device still reads as connected and the
/// command can be run again; a database is never left without it.
fn forget_here(home: &Home, tokens: &mut FileTokenStore) -> CliResult<()> {
    home.remove_state()?;
    tokens.clear().map_err(context("the token"))?;
    home.forget()
}

/// Forgets the token, the settings and the state without asking Hearth:
/// for a device already removed there, or a server that is gone.
pub(crate) fn forget(home: &Home) -> CliResult<()> {
    let _lock = home.lock()?;
    let settings = home.load()?;
    forget_here(home, &mut FileTokenStore::new(&home.token_path()))?;
    println!(
        "Forgotten here. If the device is still listed in Hearth under Security, remove it \
         there. {} was not touched.",
        settings.root.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The review of 2026-11-27, on the browser approval: `verifyUrl` from
    /// the server's answer was handed to `xdg-open` unchecked.
    #[test]
    fn only_a_page_of_the_server_signed_in_to_is_opened() {
        let origin = Origin::parse("https://hearth.example").unwrap();
        let page = "https://hearth.example/connect/g_5Yb2r0yG3dZx1mQ8t7Kc9A";
        assert_eq!(browser_page(&origin, page).unwrap(), page);
        for other in [
            "https://hearth.example.evil.test/connect/g_1",
            "https://evil.test/connect/g_1",
            "http://hearth.example/connect/g_1",
            "https://hearth.example:8443/connect/g_1",
            "file:///home/ada/.ssh/id_ed25519",
            "--help",
            "/connect/g_1",
        ] {
            let e = browser_page(&origin, other).unwrap_err().to_string();
            assert!(e.contains("--code"), "{other}: {e}");
        }
    }

    /// The lines a desktop app reads (hearth-native's
    /// `protocol::ConnectEvent`), in exactly their form.
    #[test]
    fn events_are_one_json_line_each_in_the_desktop_form() {
        let line = |e: ConnectEvent| serde_json::to_string(&e).unwrap();
        assert_eq!(
            line(ConnectEvent::Grant {
                verify_url: "https://hearth.example/connect/g_1".into(),
                code: String::new(),
                expires_in: 600,
            }),
            r#"{"event":"grant","verify_url":"https://hearth.example/connect/g_1","code":"","expires_in":600}"#
        );
        assert_eq!(
            line(ConnectEvent::Connected {
                user: "ada".into(),
                device: "laptop".into(),
            }),
            r#"{"event":"connected","user":"ada","device":"laptop"}"#
        );
        assert_eq!(line(ConnectEvent::Denied), r#"{"event":"denied"}"#);
        assert_eq!(line(ConnectEvent::Expired), r#"{"event":"expired"}"#);
        assert_eq!(
            line(ConnectEvent::Failed { text: "no".into() }),
            r#"{"event":"failed","text":"no"}"#
        );
    }

    /// Finding 2 of the review of 2026-12-15: a code grant's page went to
    /// the app unchecked. Both kinds are held to the server's address.
    #[test]
    fn finding_2_the_app_is_handed_only_a_page_of_the_server() {
        let origin = Origin::parse("https://hearth.example").unwrap();
        let page = "https://hearth.example/connect/g_1";
        for code in [None, Some("KXTR-4492")] {
            let ConnectEvent::Grant {
                verify_url,
                code: c,
                ..
            } = grant_event(&origin, page, code, 600).unwrap()
            else {
                panic!("not a grant");
            };
            assert_eq!(
                (verify_url.as_str(), c.as_str()),
                (page, code.unwrap_or(""))
            );
            assert!(grant_event(&origin, "https://evil.test/connect/g_1", code, 600).is_err());
        }
    }

    /// Finding 3 of the review of 2026-12-15: a closed pipe panicked.
    /// A writer that refuses is an error to act on.
    #[test]
    fn finding_3_a_closed_pipe_is_an_error_not_a_panic() {
        struct Closed;
        impl std::io::Write for Closed {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
        }
        let e = tell(&mut Closed, &ConnectEvent::Denied).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe);
        let mut out = Vec::new();
        tell(&mut out, &ConnectEvent::Denied).unwrap();
        assert_eq!(out, b"{\"event\":\"denied\"}\n");
    }

    #[test]
    fn a_browser_grant_that_ran_out_says_that_its_page_is_not_used_again() {
        let words = ran_out(Approval::Browser);
        assert!(words.contains("no longer good"), "{words}");
        assert!(words.contains("run connect once more"), "{words}");
        assert_eq!(ran_out(Approval::Code), GrantError::Expired.to_string());
    }

    #[test]
    fn the_folder_to_sync_must_be_there() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(
            absolute_folder(d.path()).unwrap(),
            std::fs::canonicalize(d.path()).unwrap()
        );
        assert!(absolute_folder(&d.path().join("missing")).is_err());
        std::fs::write(d.path().join("file"), "").unwrap();
        assert!(absolute_folder(&d.path().join("file")).is_err());
    }
}
