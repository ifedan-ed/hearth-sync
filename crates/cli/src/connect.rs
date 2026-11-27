//! `connect` and `disconnect`: signing a device in (sync-api.md 3) and
//! out again.
//!
//! Invariants:
//!
//! - The token is stored durably before the settings that say "this
//!   device is connected" are written: a crash between the two leaves a
//!   token without settings, which `connect` replaces, never settings
//!   without a token.
//! - Nothing in the synced folder is touched by either command. What is
//!   synced there stays where it is after a disconnect.
//! - The token is kept in a file only when the person said so
//!   (`--token-store file`): there is no silent choice of where a secret
//!   lives (docs/sync.md 4.6).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hearth_sync_remote::{
    Approval, FileTokenStore, Grant, GrantError, HttpRemote, Origin, Poll, SignIn, TokenStore,
};

use crate::error::{CliError, CliResult, context};
use crate::home::{Home, Settings, check_apart};
use crate::host::{VERSION, agent_name, probe_root, volume_settings};

/// What `connect` was given.
pub(crate) struct ConnectArgs<'a> {
    pub(crate) server: &'a str,
    pub(crate) folder: &'a Path,
    pub(crate) name: Option<&'a str>,
    /// Approve with a typed code instead of in this machine's browser.
    pub(crate) typed_code: bool,
    pub(crate) exclude: &'a [String],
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

/// Connects this device: starts a grant, shows the code, waits for the
/// person, stores the token and the settings.
pub(crate) fn connect(home: &Home, args: &ConnectArgs<'_>) -> CliResult<()> {
    home.create()?;
    let _lock = home.lock()?;
    if home.is_connected() {
        return Err(CliError::new(format!(
            "a device is already connected in {} (hearth-sync disconnect first, or use another --home)",
            home.dir().display()
        )));
    }
    let origin = Origin::parse(args.server).map_err(context("the server's address"))?;
    let root = absolute_folder(args.folder)?;
    check_apart(home.dir(), &root)?;
    let rules = probe_root(&root)?;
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
        println!("This Hearth has no approval in the browser yet; a code is used instead.");
        Approval::Code
    };
    let grant = sign_in
        .start(&name, "linux", &format!("hearth-sync/{VERSION}"), approval)
        .map_err(context("Hearth did not start the sign-in"))?;
    ask_the_person(&grant)?;
    let deadline = Instant::now() + Duration::from_secs(grant.expires_in_s);
    let connected = loop {
        std::thread::sleep(grant.interval());
        match sign_in.poll(&grant) {
            Ok(Poll::Connected(c)) => break c,
            Ok(Poll::Pending) if Instant::now() < deadline => {}
            Ok(Poll::Pending) => return Err(CliError::new(GrantError::Expired.to_string())),
            // A poll that got no answer is asked again: the grant is
            // spent only by an answer that carried the token.
            Err(GrantError::Remote(e)) if e.code().is_none() && Instant::now() < deadline => {
                eprintln!("(no answer from Hearth, trying again: {e})");
            }
            Err(e) => return Err(CliError::new(e.to_string())),
        }
    };

    FileTokenStore::new(&home.token_path())
        .save(&connected.token)
        .map_err(context("the token could not be stored"))?;
    home.save(&Settings {
        server: origin.as_str().to_owned(),
        instance_id: connected.instance_id.clone(),
        root: root.clone(),
        device_name: connected.device.name.clone(),
        device_id: connected.device.id.clone(),
        username: connected.username.clone(),
        volume: volume_settings(&rules),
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
    })?;
    println!(
        "Connected as {} ({}). {} will be synced with their files.",
        connected.display_name,
        connected.username,
        root.display()
    );
    println!("Start syncing with: hearth-sync run");
    Ok(())
}

/// Tells the person what to do for a grant: for a browser grant, opens
/// Hearth's page in this machine's browser; for a code grant, shows the
/// page's address and the code.
fn ask_the_person(grant: &Grant) -> CliResult<()> {
    match &grant.code {
        Some(code) => {
            println!("To connect this device, open this page in a browser and sign in:");
            println!();
            println!("    {}", grant.verify_url);
            println!();
            println!("and type this code there:");
            println!();
            println!("    {code}");
        }
        None => {
            // The page is for this machine's browser only: it is never
            // offered as something to carry to another machine (3.1).
            let opened = std::process::Command::new("xdg-open")
                .arg(&grant.verify_url)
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
    tokens.clear().map_err(context("the token"))?;
    home.forget()?;
    println!(
        "This device is disconnected. {} was not touched.",
        settings.root.display()
    );
    Ok(())
}

/// Forgets the token, the settings and the state without asking Hearth:
/// for a device already removed there, or a server that is gone.
pub(crate) fn forget(home: &Home) -> CliResult<()> {
    let _lock = home.lock()?;
    let settings = home.load()?;
    FileTokenStore::new(&home.token_path())
        .clear()
        .map_err(context("the token"))?;
    home.forget()?;
    println!(
        "Forgotten here. If the device is still listed in Hearth under Security, remove it \
         there. {} was not touched.",
        settings.root.display()
    );
    Ok(())
}
