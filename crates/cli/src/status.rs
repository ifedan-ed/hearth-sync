//! What `status` and `folders` show: the engine's observation and the
//! host's own state, as a report that is both printed for people and
//! given as JSON for scripts.
//!
//! Invariant: a report is read from one observation of the engine and
//! changes nothing. It says what is not synced and why (I10), never more
//! than the engine itself holds. "Up to date" is said only when the host
//! knows of nothing to the contrary (crates/cli/src/host.rs has the
//! conditions), and it is "as of the last look": a change younger than
//! the watcher's quiet half second is known to nobody yet.
//!
//! The parts a desktop app draws (`stop_kind`, `activity`, `transfers`,
//! the limits) are read from the same moment and claim no more: an
//! activity line is an operation the engine finished without listing a
//! problem for its item; a transfer's bytes are the durable progress the
//! engine recorded, which can trail the bytes on the wire by one chunk.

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
    /// Nothing left to do as far as anyone knows; waiting for changes.
    UpToDate,
    /// The person paused it.
    PausedByYou,
    /// Hearth cannot be reached, or answers "later"; trying again.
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
    /// `synced`, `not synced`, or `waiting` (chosen as not synced, and on
    /// neither side yet).
    pub(crate) state: String,
}

/// One part of a large removal that waits for the person's word
/// (docs/sync.md 3.11): the files of one mount and side.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MassChangeLine {
    pub(crate) mount: String,
    /// `this device` or `Hearth`: where the files would be removed.
    pub(crate) side: String,
    pub(crate) count: u64,
    pub(crate) examples: Vec<String>,
}

/// A conflict copy this client made and the file whose name both versions
/// wanted, while both are files on this device. The client keeps the two
/// by node, so either may have been moved or renamed since; the copy's
/// name alone does not give the original (a long name is cut in it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct OriginalLine {
    /// The copy, as in `conflicts`.
    pub(crate) copy: String,
    /// The original, from the root.
    pub(crate) original: String,
}

/// What kind of stop it is, by name, so an app can offer the one action
/// each stop needs without reading the sentence (the engine's
/// `PauseReason`, one name each).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum StopKind {
    /// The synced folder is missing or is not the one set up.
    RootUnavailable,
    /// The server answers as another Hearth.
    InstanceChanged,
    /// A large removal waits for the person's word.
    MassChange,
    /// The device is no longer connected.
    SignedOut,
    /// Hearth refuses this version of the client.
    ClientRefused,
    /// No common version of the sync API.
    ApiVersion,
    /// Hearth does not let this account sync.
    Forbidden,
    /// The engine's own temporary folder cannot be read.
    TempFolderUnreadable,
    /// The folder is on another kind of volume than when it was set up.
    VolumeChanged,
}

/// What a finished operation did, for the recent activity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ActivityKind {
    /// Sent to Hearth (new or changed).
    Uploaded,
    /// Brought down from Hearth (new or changed).
    Downloaded,
    /// Removed, on this device or on Hearth.
    Removed,
    /// Moved or renamed, on this device or on Hearth.
    Moved,
    /// Set aside as a conflict copy.
    Conflict,
}

/// One finished operation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ActivityLine {
    /// Where the item is (or was, for a removal), from the root.
    pub(crate) path: String,
    pub(crate) kind: ActivityKind,
    /// When the host saw it finished, seconds since 1970 (UTC).
    pub(crate) at: i64,
}

/// Which way a transfer goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Direction {
    /// To Hearth.
    Up,
    /// From Hearth.
    Down,
}

/// One file's content under way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TransferLine {
    pub(crate) path: String,
    pub(crate) direction: Direction,
    /// Bytes recorded as done (never above `size`).
    pub(crate) done: u64,
    pub(crate) size: u64,
}

/// Everything `status` shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StatusReport {
    pub(crate) state: State,
    /// Why it stopped and what to do, when `state` is `stopped`.
    pub(crate) stopped: Option<String>,
    /// The stop's kind, with `stopped`.
    pub(crate) stop_kind: Option<StopKind>,
    /// Whether the synced folder is being watched. When it is not,
    /// changes in it are found by the periodic scan only.
    pub(crate) watching: bool,
    pub(crate) server: String,
    pub(crate) root: String,
    pub(crate) device: String,
    /// Whose files these are (the username the device was connected as).
    pub(crate) user: String,
    pub(crate) files: u64,
    pub(crate) folders: u64,
    /// Operations in flight.
    pub(crate) in_flight: u64,
    pub(crate) mounts: Vec<MountLine>,
    pub(crate) problems: Vec<ProblemLine>,
    /// Conflict copies on this device: those this client made, then
    /// those other devices made that arrived here (`crate::received`).
    /// One renamed or removed (settled) is no longer listed.
    pub(crate) conflicts: Vec<String>,
    /// The originals of those this client made, where it knows them; none
    /// for a copy that arrived from another device, and none in a reply
    /// from before this field (as `activity`, below).
    #[serde(default)]
    pub(crate) originals: Vec<OriginalLine>,
    /// Files a crash left under the engine's temporary names whose
    /// record was lost, kept in `.hearthsync/recovered/` and listed (R17,
    /// R52): never removed by sync.
    pub(crate) recovered: u64,
    /// Items the ignore rules keep out.
    pub(crate) ignored: u64,
    /// The large removal that waits, by mount and side; empty when none.
    pub(crate) mass_change: Vec<MassChangeLine>,
    /// The waiting large removal's own number, which an answer to it
    /// carries (`control::Request`), so that it never lets another one go;
    /// none when none waits.
    #[serde(default)]
    pub(crate) mass_change_token: Option<u64>,
    /// With a waiting large removal: the files removed already, or on
    /// their way, since sync last rested, counted with those above.
    pub(crate) mass_removed_before: u64,
    /// Folders chosen as not synced that neither side has yet.
    pub(crate) exclude_pending: Vec<String>,
    /// The latest finished operations, newest first (at most
    /// `ACTIVITY_KEPT`), since this client started. A reply of a `run`
    /// from before this field has none: `status` from a newer program
    /// still reads it while the older service runs (the review of
    /// 2026-12-15, finding 1); the `Option` fields beside it read as
    /// none the same way.
    #[serde(default)]
    pub(crate) activity: Vec<ActivityLine>,
    /// Files whose content is under way (at most `TRANSFERS_SHOWN`); none
    /// in a reply from before this field, as above.
    #[serde(default)]
    pub(crate) transfers: Vec<TransferLine>,
    /// The upload limit in force, KiB a second; none: no limit.
    pub(crate) upload_kib: Option<u64>,
    /// The download limit in force.
    pub(crate) download_kib: Option<u64>,
}

/// How many finished operations a report carries.
pub(crate) const ACTIVITY_KEPT: usize = 50;

/// How many transfers a report lists: a first sync has up to the engine's
/// operations in flight, more than any screen shows.
pub(crate) const TRANSFERS_SHOWN: usize = 20;

impl StatusReport {
    /// The report as text for a terminal.
    pub(crate) fn render(&self) -> String {
        let mut out = String::new();
        let state = match self.state {
            State::Starting => "starting",
            State::Syncing => "syncing",
            State::UpToDate => "up to date, as of the last look",
            State::PausedByYou => "paused (hearth-sync resume to go on)",
            State::Offline => "Hearth cannot be reached or refuses; trying again",
            State::Stopped => "stopped",
        };
        // Writing into a String cannot fail.
        let _ = writeln!(out, "{state}");
        if let Some(why) = &self.stopped {
            let _ = writeln!(out, "  {why}");
        }
        if !self.watching {
            let _ = writeln!(
                out,
                "  the synced folder is not being watched: changes in it are found by the \
                 periodic scan only"
            );
        }
        let _ = writeln!(
            out,
            "{} <-> {}  (device {}, of {})",
            self.root, self.server, self.device, self.user
        );
        let _ = writeln!(
            out,
            "{} files, {} folders; {} in flight; {} recovered after a crash; {} ignored",
            self.files, self.folders, self.in_flight, self.recovered, self.ignored
        );
        for m in self.mounts.iter().filter(|m| !m.path.is_empty()) {
            let state = match (m.selected, m.settled) {
                (false, _) => "not synced",
                (true, true) => "up to date",
                (true, false) => "reading",
            };
            let _ = writeln!(out, "mount {}: {state}", m.path);
        }
        if !self.mass_change.is_empty() {
            let now: u64 = self.mass_change.iter().map(|m| m.count).sum();
            let _ = writeln!(
                out,
                "waiting for you: {} files would be removed ({now} now, {} already since sync \
                 last rested)",
                now + self.mass_removed_before,
                self.mass_removed_before
            );
            for m in &self.mass_change {
                let _ = writeln!(out, "  {} in {} on {}", m.count, m.mount, m.side);
                for e in &m.examples {
                    let _ = writeln!(out, "    {e}");
                }
            }
            let _ = writeln!(out, "  hearth-sync approve    lets the removal go on");
            let _ = writeln!(
                out,
                "  hearth-sync keep       keeps the files: they are put back"
            );
        }
        if !self.exclude_pending.is_empty() {
            let _ = writeln!(
                out,
                "not synced once they appear: {}",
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

#[cfg(test)]
mod tests {
    use super::*;

    fn report(state: State) -> StatusReport {
        StatusReport {
            state,
            stopped: None,
            stop_kind: None,
            watching: true,
            server: "https://hearth.example".into(),
            root: "/home/ada/Hearth".into(),
            device: "Laptop".into(),
            user: "ada".into(),
            files: 12,
            folders: 3,
            in_flight: 0,
            mounts: vec![
                MountLine {
                    id: "home".into(),
                    path: String::new(),
                    selected: true,
                    settled: true,
                },
                MountLine {
                    id: "share:7".into(),
                    path: "Shared/Plans".into(),
                    selected: true,
                    settled: false,
                },
                MountLine {
                    id: "share:8".into(),
                    path: "Shared/Old".into(),
                    selected: false,
                    settled: false,
                },
            ],
            problems: Vec::new(),
            conflicts: Vec::new(),
            originals: Vec::new(),
            recovered: 2,
            ignored: 5,
            mass_change: Vec::new(),
            mass_change_token: None,
            mass_removed_before: 0,
            exclude_pending: Vec::new(),
            activity: Vec::new(),
            transfers: Vec::new(),
            upload_kib: None,
            download_kib: None,
        }
    }

    /// Finding 1 of the review of 2026-12-15: a `run` started from the
    /// program before the desktop fields answers without them, and the
    /// newer `status` reads that answer.
    #[test]
    fn finding_1_a_report_from_before_the_desktop_fields_is_read() {
        let mut json = serde_json::to_value(report(State::UpToDate)).unwrap();
        let fields = json.as_object_mut().unwrap();
        for key in [
            "stop_kind",
            "originals",
            "mass_change_token",
            "activity",
            "transfers",
            "upload_kib",
            "download_kib",
        ] {
            assert!(fields.remove(key).is_some(), "{key}");
        }
        let old: StatusReport = serde_json::from_value(json).unwrap();
        assert_eq!(old, report(State::UpToDate));
    }

    #[test]
    fn a_settled_report_is_rendered_line_by_line() {
        assert_eq!(
            report(State::UpToDate).render(),
            "up to date, as of the last look\n\
             /home/ada/Hearth <-> https://hearth.example  (device Laptop, of ada)\n\
             12 files, 3 folders; 0 in flight; 2 recovered after a crash; 5 ignored\n\
             mount Shared/Plans: reading\n\
             mount Shared/Old: not synced\n\
             nothing is left out\n"
        );
    }

    #[test]
    fn every_state_has_its_words() {
        for (state, words) in [
            (State::Starting, "starting"),
            (State::Syncing, "syncing"),
            (State::PausedByYou, "paused (hearth-sync resume to go on)"),
            (
                State::Offline,
                "Hearth cannot be reached or refuses; trying again",
            ),
            (State::Stopped, "stopped"),
        ] {
            assert_eq!(report(state).render().lines().next(), Some(words));
        }
    }

    #[test]
    fn what_waits_and_what_is_left_out_is_listed() {
        let mut r = report(State::Stopped);
        r.stopped = Some("a large number of files would be removed; see below".into());
        r.watching = false;
        r.mass_change = vec![MassChangeLine {
            mount: "home".into(),
            side: "Hearth".into(),
            count: 80,
            examples: vec!["Docs/a.txt".into()],
        }];
        r.mass_removed_before = 30;
        r.exclude_pending = vec!["Photos/Raw".into()];
        r.conflicts = vec!["Docs/a (conflict, Laptop).txt".into()];
        r.problems = vec![ProblemLine {
            path: "Docs/link".into(),
            kind: "Symlink".into(),
            reason: "symbolic links are not synced".into(),
        }];
        let text = r.render();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "stopped");
        assert_eq!(
            lines[1],
            "  a large number of files would be removed; see below"
        );
        assert!(lines[2].starts_with("  the synced folder is not being watched"));
        assert!(lines.contains(
            &"waiting for you: 110 files would be removed (80 now, 30 already since sync last rested)"
        ));
        assert!(lines.contains(&"  80 in home on Hearth"));
        assert!(lines.contains(&"    Docs/a.txt"));
        assert!(lines.contains(&"  hearth-sync approve    lets the removal go on"));
        assert!(lines.contains(&"  hearth-sync keep       keeps the files: they are put back"));
        assert!(lines.contains(&"not synced once they appear: Photos/Raw"));
        assert!(lines.contains(&"1 conflict copies:"));
        assert!(lines.contains(&"1 not synced:"));
        assert!(lines.contains(&"    Docs/link  (Symlink: symbolic links are not synced)"));
        assert!(!text.contains("nothing is left out"));
    }

    #[test]
    fn a_report_survives_its_json() {
        let r = report(State::UpToDate);
        let json = serde_json::to_string(&r).unwrap();
        assert!(json.contains(r#""state":"up_to_date""#));
        assert!(json.contains(r#""watching":true"#));
        assert_eq!(serde_json::from_str::<StatusReport>(&json).unwrap(), r);
    }

    #[test]
    fn folders_are_rendered_with_their_state() {
        let lines = [
            FolderLine {
                path: "Docs".into(),
                state: "synced".into(),
            },
            FolderLine {
                path: "Photos/Raw".into(),
                state: "not synced".into(),
            },
        ];
        assert_eq!(
            render_folders(&lines),
            "synced      Docs\nnot synced  Photos/Raw\n"
        );
        assert!(render_folders(&[]).starts_with("no folders yet"));
    }
}
