//! `hearth-sync`: the headless client.
//!
//! Owns: the commands (connect, run, status, folders, pause, resume, the
//! confirmations, disconnect) and the wiring of the core to the real file
//! system and the real server.
//!
//! It is the client for servers, and the driver of every test on real
//! file systems. What the desktop tray does later goes through the same
//! code as these commands.
//!
//! The parts: `home` (the client's own folder and its lock), `connect`
//! (sign-in and sign-out), `host` (the loop that steps the engine),
//! `control` (how commands reach a running client), `status` (what is
//! shown). Each states the invariants it keeps.
//!
//! Linux, macOS and Windows (`system` holds what differs between them);
//! on any other system the program says so and does nothing.
#![forbid(unsafe_code)]
#![warn(clippy::pedantic)]

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod activity;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod connect;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod control;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod error;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod home;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod host;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod received;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod status;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod system;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod trace;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};

/// Keeps a folder on this machine and your files on a Hearth server the
/// same.
#[derive(Debug, Parser)]
#[command(name = "hearth-sync", version, about, long_about = None)]
struct Cli {
    /// The client's own folder: settings, the device's token and its
    /// state. One per synced folder. Default: ~/.local/share/hearth-sync
    #[arg(long, global = true, value_name = "FOLDER")]
    home: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

/// Where the device's token is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum TokenStoreChoice {
    /// A file in the client's own folder that only you can read.
    File,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Connect this device to a Hearth server and name the folder to sync.
    Connect {
        /// The server's address: `https`, then the server's name
        server: String,
        /// The folder to sync (it must exist; an empty one is fine).
        folder: PathBuf,
        /// The device's name, shown in Hearth and in the names of
        /// conflict copies. Default: this machine's name.
        #[arg(long)]
        name: Option<String>,
        /// Where the device's token is kept. This version has one place,
        /// and it is yours to choose: a file only you can read.
        #[arg(long, value_enum, value_name = "WHERE")]
        token_store: TokenStoreChoice,
        /// Approve by typing a short code into Hearth's page, which can be
        /// opened on any machine: for a machine without a browser.
        /// Without this, Hearth's page is opened in this machine's
        /// browser and you press Allow there.
        #[arg(long)]
        code: bool,
        /// A folder not to sync, as a path from the synced folder; may be
        /// given several times. More can be chosen later with `folders`.
        #[arg(long, value_name = "PATH")]
        exclude: Vec<String>,
        /// For a desktop app that drives the sign-in: the grant and its
        /// outcome as JSON lines on standard output, and no browser opened
        /// here (the app opens Hearth's page itself).
        #[arg(long)]
        events: bool,
    },
    /// Sync, in the foreground, until stopped (Ctrl-C, or `stop`).
    Run,
    /// What the running client is doing, and what is not synced and why.
    Status {
        /// As JSON, for scripts.
        #[arg(long)]
        json: bool,
    },
    /// The folders that can be chosen, or choose one.
    Folders {
        #[command(subcommand)]
        choice: Option<FolderChoice>,
    },
    /// Stop syncing until `resume`. Kept across restarts.
    Pause,
    /// Show or set the bandwidth limits, in KiB a second (`off` for none).
    /// Kept across restarts.
    Limits {
        /// The upload limit: a number of KiB a second, or `off`.
        #[arg(long)]
        upload: Option<String>,
        /// The download limit: a number of KiB a second, or `off`.
        #[arg(long)]
        download: Option<String>,
    },
    /// Show or set how many transfers run at once (1 to 16; 1 sends one
    /// request after another). Kept across restarts; a number set while
    /// the client runs is used from its next start.
    Transfers {
        /// How many requests of file content are under way at once.
        at_once: Option<usize>,
    },
    /// Sync again after a pause, or try again after a stop whose cause
    /// you fixed.
    Resume,
    /// Let a large removal that is waiting for you go on.
    Approve,
    /// Keep the files a large removal that is waiting for you would take:
    /// they are put back where they were removed.
    Keep,
    /// Say that the Hearth now answering at the address is yours.
    ConfirmInstance,
    /// Say that the folder now at the synced folder's place is the one
    /// to sync.
    ConfirmRoot,
    /// End the running client.
    Stop,
    /// Disconnect this device. The synced folder is not touched.
    Disconnect {
        /// Do not ask Hearth: forget the device here only (for a device
        /// already removed in Hearth, or a server that is gone).
        #[arg(long)]
        forget: bool,
    },
}

#[derive(Debug, Subcommand)]
enum FolderChoice {
    /// Stop syncing a folder. What was synced of it leaves this device and
    /// stays on Hearth; nothing is deleted on Hearth.
    Exclude {
        /// The folder, as a path from the synced folder.
        path: String,
    },
    /// Sync a folder again.
    Include {
        /// The folder, as a path from the synced folder.
        path: String,
    },
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn main() -> ExitCode {
    match commands::run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("hearth-sync: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn main() -> ExitCode {
    let _ = Cli::parse();
    eprintln!("hearth-sync: this version runs on Linux, macOS and Windows only");
    ExitCode::FAILURE
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod commands {
    //! The commands, on the systems that have a file system crate.

    use super::{Cli, Command, FolderChoice};
    use crate::connect::{self, ConnectArgs};
    use crate::control::{self, LimitChange, Reply, Request};
    use crate::error::{CliError, CliResult};
    use crate::home::Home;
    use crate::{host, status};

    /// Runs one command.
    pub(super) fn run(cli: Cli) -> CliResult<()> {
        let home = Home::locate(cli.home.as_deref())?;
        #[cfg(target_os = "macos")]
        if matches!(cli.command, Command::Connect { .. } | Command::Run) {
            crate::system::check_version().map_err(CliError::new)?;
        }
        match cli.command {
            Command::Connect {
                server,
                folder,
                name,
                token_store: _,
                code,
                exclude,
                events,
            } => connect::connect(
                &home,
                &ConnectArgs {
                    server: &server,
                    folder: &folder,
                    name: name.as_deref(),
                    typed_code: code,
                    exclude: &exclude,
                    events,
                },
            ),
            Command::Run => host::run(&home),
            Command::Disconnect { forget: false } => connect::disconnect(&home),
            Command::Disconnect { forget: true } => connect::forget(&home),
            Command::Status { json } => match ask(&home, &Request::Status)? {
                Reply::Status(report) if json => {
                    let text = serde_json::to_string_pretty(&report)
                        .map_err(|e| CliError::new(e.to_string()))?;
                    println!("{text}");
                    Ok(())
                }
                Reply::Status(report) => {
                    print!("{}", report.render());
                    Ok(())
                }
                other => said(other),
            },
            Command::Folders { choice: None } => match ask(&home, &Request::Folders)? {
                Reply::Folders { folders } => {
                    print!("{}", status::render_folders(&folders));
                    Ok(())
                }
                other => said(other),
            },
            Command::Folders {
                choice: Some(FolderChoice::Exclude { path }),
            } => said(ask(&home, &Request::Exclude { path })?),
            Command::Folders {
                choice: Some(FolderChoice::Include { path }),
            } => said(ask(&home, &Request::Include { path })?),
            Command::Pause => said(ask(&home, &Request::Pause)?),
            Command::Limits { upload, download } => said(ask(
                &home,
                &Request::Limits {
                    upload: upload.as_deref().map_or(Ok(LimitChange::Keep), limit_of)?,
                    download: download
                        .as_deref()
                        .map_or(Ok(LimitChange::Keep), limit_of)?,
                },
            )?),
            Command::Transfers { at_once } => {
                if let Some(n) = at_once.filter(|n| !host::TRANSFERS_AT_ONCE.contains(n)) {
                    return Err(CliError::new(host::transfers_out_of_range(n)));
                }
                said(ask(&home, &Request::Transfers { at_once })?)
            }
            Command::Resume => said(ask(&home, &Request::Resume)?),
            Command::Approve => answer_removal(&home, |token| Request::ApproveMassChange { token }),
            Command::Keep => answer_removal(&home, |token| Request::KeepMassChange { token }),
            Command::ConfirmInstance => said(ask(&home, &Request::ConfirmInstance)?),
            Command::ConfirmRoot => said(ask(&home, &Request::ConfirmRoot)?),
            Command::Stop => said(ask(&home, &Request::Stop)?),
        }
    }

    /// A limit as typed: `off` for none, else whole KiB a second (above 0).
    fn limit_of(text: &str) -> Result<LimitChange, CliError> {
        match text {
            "off" => Ok(LimitChange::Off),
            n => match n.parse::<u64>() {
                Ok(v) if v > 0 => Ok(LimitChange::To(v)),
                _ => Err(CliError::new(format!(
                    "a limit is a whole number of KiB a second, or off; not '{n}'"
                ))),
            },
        }
    }

    /// Answers the large removal that waits at this moment.
    fn answer_removal(home: &Home, answer: impl FnOnce(Option<u64>) -> Request) -> CliResult<()> {
        match ask(home, &Request::Status)? {
            Reply::Status(report) => said(ask(home, &answer(report.mass_change_token))?),
            other => said(other),
        }
    }

    /// Asks the running client; an error if none is running.
    fn ask(home: &Home, request: &Request) -> CliResult<Reply> {
        // Fails with "not connected" before "not running".
        home.load()?;
        control::ask(&home.endpoint(), request)?.ok_or_else(|| {
            CliError::new("the client is not running (start it with: hearth-sync run)")
        })
    }

    /// Prints a plain reply.
    fn said(reply: Reply) -> CliResult<()> {
        match reply {
            Reply::Done { text } => {
                println!("{text}");
                Ok(())
            }
            Reply::Refused { text } => Err(CliError::new(text)),
            Reply::Status(_) | Reply::Folders { .. } => {
                Err(CliError::new("the running client answered something else"))
            }
        }
    }
}
