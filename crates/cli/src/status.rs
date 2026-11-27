//! What `status` and `folders` show: the engine's observation and the
//! host's own state, as a report that is both printed for people and
//! given as JSON for scripts.
//!
//! Invariant: a report is read from one observation of the engine and
//! changes nothing. It says what is not synced and why (I10), never more
//! than the engine itself holds.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

/// What the running client is doing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum State {
    /// Before the first full start (reaching Hearth, checking the folder).
    Starting,
    /// Changes are being read or made.
    Syncing,
    /// Nothing left to do; waiting for changes.
    UpToDate,
    /// The person paused it.
    PausedByYou,
    /// Hearth cannot be reached; trying again.
    Offline,
    /// A guard stopped it; `stopped` says which and what to do.
    Stopped,
}

/// One item that is not synced, with the reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ProblemLine {
    pub(crate) path: String,
    pub(crate) kind: String,
    pub(crate) reason: String,
}

/// One mount (the person's own files, a share, a team folder).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MountLine {
    pub(crate) id: String,
    /// Where it sits under the synced folder; empty for the person's own.
    pub(crate) path: String,
    pub(crate) selected: bool,
    /// Caught up with Hearth.
    pub(crate) settled: bool,
}

/// One folder that can be chosen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FolderLine {
    pub(crate) path: String,
    /// `synced`, `not synced`, or `waiting` (chosen, not on Hearth's
    /// listing yet).
    pub(crate) state: String,
}

/// A plan that waits for the person's word (docs/sync.md 3.11).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MassChangeLine {
    pub(crate) mount: String,
    /// `this device` or `Hearth`: where the files would be removed or
    /// overwritten.
    pub(crate) side: String,
    pub(crate) count: u64,
    pub(crate) total: u64,
    pub(crate) examples: Vec<String>,
}

/// Everything `status` shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StatusReport {
    pub(crate) state: State,
    /// Why it stopped and what to do, when `state` is `stopped`.
    pub(crate) stopped: Option<String>,
    pub(crate) server: String,
    pub(crate) root: String,
    pub(crate) device: String,
    pub(crate) files: u64,
    pub(crate) folders: u64,
    /// Operations in flight.
    pub(crate) in_flight: u64,
    pub(crate) mounts: Vec<MountLine>,
    pub(crate) problems: Vec<ProblemLine>,
    /// Conflict copies made so far.
    pub(crate) conflicts: Vec<String>,
    /// Entries in the holding area ("removed by sync").
    pub(crate) held: u64,
    /// Items the ignore rules keep out.
    pub(crate) ignored: u64,
    pub(crate) mass_change: Vec<MassChangeLine>,
    /// Folders chosen as not synced that Hearth has not listed yet.
    pub(crate) exclude_pending: Vec<String>,
}

impl StatusReport {
    /// The report as text for a terminal.
    pub(crate) fn render(&self) -> String {
        let mut out = String::new();
        let state = match self.state {
            State::Starting => "starting",
            State::Syncing => "syncing",
            State::UpToDate => "up to date",
            State::PausedByYou => "paused (hearth-sync resume to go on)",
            State::Offline => "Hearth cannot be reached; trying again",
            State::Stopped => "stopped",
        };
        // Writing into a String cannot fail.
        let _ = writeln!(out, "{state}");
        if let Some(why) = &self.stopped {
            let _ = writeln!(out, "  {why}");
        }
        let _ = writeln!(
            out,
            "{} <-> {}  (device {})",
            self.root, self.server, self.device
        );
        let _ = writeln!(
            out,
            "{} files, {} folders; {} in flight; {} removed by sync kept; {} ignored",
            self.files, self.folders, self.in_flight, self.held, self.ignored
        );
        for m in self.mounts.iter().filter(|m| !m.path.is_empty()) {
            let state = match (m.selected, m.settled) {
                (false, _) => "not synced",
                (true, true) => "up to date",
                (true, false) => "reading",
            };
            let _ = writeln!(out, "mount {}: {state}", m.path);
        }
        for m in &self.mass_change {
            let _ = writeln!(
                out,
                "waiting for you: {} of {} files in {} would be removed or overwritten on {}",
                m.count, m.total, m.mount, m.side
            );
            for e in &m.examples {
                let _ = writeln!(out, "    {e}");
            }
            let _ = writeln!(out, "  hearth-sync approve    lets it go on");
        }
        if !self.exclude_pending.is_empty() {
            let _ = writeln!(
                out,
                "not synced once Hearth lists them: {}",
                self.exclude_pending.join(", ")
            );
        }
        if !self.conflicts.is_empty() {
            let _ = writeln!(out, "{} conflict copies:", self.conflicts.len());
            for c in &self.conflicts {
                let _ = writeln!(out, "    {c}");
            }
        }
        if self.problems.is_empty() {
            let _ = writeln!(out, "nothing is left out");
        } else {
            let _ = writeln!(out, "{} not synced:", self.problems.len());
            for p in &self.problems {
                let _ = writeln!(out, "    {}  ({}: {})", p.path, p.kind, p.reason);
            }
        }
        out
    }
}

/// The folders as text for a terminal.
pub(crate) fn render_folders(folders: &[FolderLine]) -> String {
    let mut out = String::new();
    for f in folders {
        let _ = writeln!(out, "{:<11} {}", f.state, f.path);
    }
    if folders.is_empty() {
        out.push_str("no folders yet (Hearth's listing has not been read)\n");
    }
    out
}
