//! Scenarios: what people, the server and the world do in one run, as
//! data and as plain text.
//!
//! A scenario is abstract: it names paths and content tokens, never
//! bytes, and says nothing about how the engine works. The simulator
//! (crates/sim) runs it against the engine; the model's own tests run it
//! against a naive "perfect sync". The text form is what the seed archive
//! keeps, so a failing run can be read, edited by hand and replayed
//! (sync.md 7.2, "Shrinking"; docs/model.md, "The scenario format").
//!
//! Invariants of this module:
//!
//! - The text form is exact: `Scenario::parse(&s.to_text()) == Ok(s)` for
//!   every scenario, whatever its names hold (a test checks it over
//!   generated scenarios, the corpus included).
//! - Parsing never panics; a text it cannot read gives an error naming
//!   the line.
//! - A name is always quoted and a keyword never is: `web` is the web
//!   person only bare, so a device named `web` (or `admin`, `fault`) is
//!   read as that device.
//! - A scenario says what happens, never how an engine should answer.

use std::fmt::Write as _;

use crate::name::Volume;

/// The first line of every scenario text: the format and its version.
/// Version 2 gives each mount its kind (`kind=`, sync-api 4: the
/// contract's mounts answer), which plan 4.3 judges a move between
/// mounts by (Hearth main 79c1a8ac).
pub const HEADER: &str = "hearth-sync-scenario 2";

/// The first line of a scenario of version 1, still read: its mounts
/// have no kind, and every one is a share of the primary store, which is
/// what that version meant (it knew no external storage).
pub const HEADER_V1: &str = "hearth-sync-scenario 1";

/// The kinds a mount line may name (sync-api 4, `kind`; `home` is the
/// person's own storage, never a mount line).
pub const MOUNT_KINDS: [&str; 5] = ["share", "team", "library", "external", "remote"];

/// One device taking part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceSpec {
    /// The name given at sign-in; it appears in conflict copy names.
    pub name: String,
    /// The sync root's volume.
    pub volume: Volume,
    /// The device's offset from UTC, seconds (conflict copy stamps).
    pub utc_offset_secs: i64,
}

/// A mount other than home (a share, a team folder, external storage).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountSpec {
    /// Where it sits in the person's tree (sync-api 4, `path`).
    pub path: String,
    /// A delete there goes to Hearth's trash.
    pub trash: bool,
    /// A replaced content there is kept as a version.
    pub versions: bool,
    /// The person's rights bits (sync-api 4).
    pub perms: u8,
    /// Whether it exists when the run starts (else it arrives later by
    /// [`AdminOp::ShareArrive`]).
    pub at_start: bool,
    /// The storage's kind as the contract's mounts answer gives it (one
    /// of [`MOUNT_KINDS`]): `external` and `remote` are outside the
    /// primary store (plan 4.3: a move to or from one is a copy and a
    /// delete), never read from `trash` or `versions`.
    pub kind: String,
}

impl MountSpec {
    /// Whether the mount's storage is outside Hearth's primary store
    /// (sync-api 4: `external`, `remote`).
    #[must_use]
    pub fn is_external(&self) -> bool {
        is_external_kind(&self.kind)
    }
}

/// Whether a mount of contract kind `kind` is outside the primary store
/// (sync-api 4: `external`, `remote`; plan 4.3).
#[must_use]
pub fn is_external_kind(kind: &str) -> bool {
    matches!(kind, "external" | "remote")
}

/// Who acts: a person on one device, or a person on Hearth's web app
/// ("a web user acting on the server directly", sync.md 7.3).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    /// A person working in the device's synced folder.
    Device(String),
    /// A person in the web app (writes straight to Hearth).
    Web,
}

/// What a person does. Paths are `/`-separated names from the sync root
/// (or the person's tree on the web). An act whose target is missing when
/// it runs is skipped and recorded so (see docs/model.md): shrinking and
/// timing can remove what an act needed, and that must not fail a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// A new file with this content.
    Create {
        /// Where.
        path: String,
        /// The content token.
        content: String,
    },
    /// New content for an existing file.
    Edit {
        /// Which file.
        path: String,
        /// The content token.
        content: String,
    },
    /// A new folder.
    Mkdir {
        /// Where.
        path: String,
    },
    /// Rename or move (also case-only renames, and folders with all they
    /// hold).
    Rename {
        /// From.
        from: String,
        /// To.
        to: String,
    },
    /// Delete a file, or a folder with all it holds.
    Delete {
        /// Which.
        path: String,
    },
    /// Copy a file (a second file with the same content).
    Copy {
        /// From.
        from: String,
        /// To.
        to: String,
    },
    /// Replace a file by a folder of the same name, or a folder (and all
    /// it holds) by a file with `content`.
    Retype {
        /// Which.
        path: String,
        /// The new file's content (unused when a file becomes a folder).
        content: String,
    },
}

/// What the server's operator or another person does to Hearth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdminOp {
    /// A share (a mount of the scenario) is given to the person.
    ShareArrive {
        /// The mount's path.
        path: String,
    },
    /// The share is withdrawn or left (sync-api 4, last rule).
    ShareLeave {
        /// The mount's path.
        path: String,
    },
    /// Hearth is restored from a backup taken at the previous `settle`;
    /// the epoch changes (sync-api 6.8, sync.md 3.11).
    Restore,
    /// Hearth finds, at a later request, a restore made by hand under the
    /// running server, and renews the epochs of every storage there (the
    /// lead's ruling MQ11; sync.md 3.17, R29). The restore itself is
    /// `Restore` to a judge (docs/model-needs.md); this is the step at
    /// which the epochs change when that restore did not change them.
    RestoreFound,
    /// Hearth restarts (in-flight requests fail).
    Restart,
    /// Every device's cursor expires by retention (sync-api 6.8).
    CursorExpire,
    /// The person empties Hearth's trash.
    EmptyTrash,
    /// Hearth refuses every write to `path` with `code` from now on
    /// (`locked` 423, `quota` 507, `virus`, `forbidden` 403; I10).
    Refuse {
        /// The refused path.
        path: String,
        /// The refusal code.
        code: String,
    },
    /// A file's content is changed on Hearth's backend behind Hearth's
    /// back (another program on the server, damage, an unnoticed backup
    /// restore): the scanner announces it as an edit, and the content it
    /// replaced was never a version (sync.md 2, the accepted limit; 3.17
    /// R52).
    BackendEdit {
        /// The file's path.
        path: String,
        /// The new content token.
        content: String,
    },
    /// A file or folder is removed on the backend behind Hearth's back:
    /// Hearth reports it `deleted`, and nothing of it is in Hearth's
    /// trash, whatever the mount's flag says (R37).
    BackendDelete {
        /// The removed path.
        path: String,
    },
    /// The backend holds a folder where a file was, or a file (with
    /// `content`) where a folder was: the old entry is removed with a
    /// `deleted` marker and a new entry is made (R37).
    BackendRetype {
        /// The path.
        path: String,
        /// The new file's content (unused when a file becomes a folder).
        content: String,
    },
    /// A mount's path changes on Hearth (contract (o), sync-api 4: "A
    /// mount's path, once placed, stays until the person moves it"; a
    /// mount Hearth finds on a home entry's name is moved the same way,
    /// "which a client sees as any change of a mount's path"). The mount
    /// keeps its identity and everything in it; a device sees its path
    /// change in the mounts answer. Refused, changing nothing, where `to`
    /// is a name an entry or a mount holds, or its folder is missing (409
    /// `exists`), and where the mount is not there.
    MountMove {
        /// The mount, by its scenario name.
        mount: String,
        /// Its new path in the person's tree.
        to: String,
    },
    /// The owner of a share renames or moves its top folder on their side
    /// (R30, sync.md 3.17: "an owner's rename of the shared top is not
    /// seen by recipients as a rename"). The recipient's mount keeps its
    /// place and name and loses nothing; Hearth only publishes the change
    /// in the share's feed, which a device reads like any other news. An
    /// outside event of its own, so that a feed read after a settled
    /// point has its cause in the trace (the simulator's MQ3,
    /// `rulings/r30-owner-renames-a-shared-top`). The format and trace
    /// word for runners: docs/model-needs.md.
    ShareTopRename {
        /// The share, by its scenario name.
        share: String,
        /// The top folder's new name on the owner's side.
        name: String,
    },
    /// An organisation's encryption policy is switched on or off
    /// (contract (p), Hearth 4a7f1208): while on, Hearth refuses a plain
    /// folder made directly in home's root through the sync API (POST
    /// /sync/folders, 403 `e2ee_required`) and the web. A folder inside
    /// another, in a share's top, or moved to the top (a move, not a new
    /// folder) is not refused.
    E2eeRequired {
        /// Whether the policy is on.
        on: bool,
    },
    /// A share's owner changes the rights it gives (sync-api 4 and 5.2:
    /// rights are per mount, and the mounts tag changes with them; the
    /// simulator's `admin share-perms`). A device learns the rights from
    /// its next mounts answer; until then it holds the old ones, and a
    /// write planned on them may be refused 403 `no_permission` (the
    /// lead's ruling of 2026-12-05, R46).
    SharePerms {
        /// The mount, by its scenario name.
        mount: String,
        /// The rights bits it gives from now on (sync-api 4, `perms`).
        perms: u8,
    },
}

/// A fault on one device. "At n" means: at the device's n-th request (or
/// disk call) after this point; the simulator numbers them (sync.md 7.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FaultOp {
    /// The device loses the network until `Online`.
    Offline,
    /// The network is back.
    Online,
    /// The device's host reports that the network changed (another
    /// interface, another address) while the device stays reachable. An
    /// event like any other: a runner gives an engine no event that is
    /// not a step of the scenario (sync.md 3.17, R25). At a settled
    /// point the device may answer it only by ending its wait and
    /// starting a new one.
    NetworkChange,
    /// The connection is reset at the n-th request.
    Drop(u32),
    /// The n-th request stalls beyond the timeout.
    Stall(u32),
    /// The n-th request is done by Hearth but its answer is lost.
    LoseAnswer(u32),
    /// The process is killed at the n-th disk call and restarted.
    Crash(u32),
    /// The disk is full at the n-th write.
    DiskFull(u32),
    /// Permission denied on this path (locally), until `DenyEnd` of the
    /// same path.
    Deny(String),
    /// The denial of this path ends: the disk lets the engine read and
    /// write there again (the simulator lifts every denial at the start
    /// of a settle and records this event for each).
    DenyEnd(String),
    /// From now on the disk reports the file at this path in use by
    /// another program (sync.md 3.10, "File in use"; 7.3: "a file locked
    /// by another program"), until `InUseEnd` of the same path.
    InUse(String),
    /// The other program lets the file at this path go.
    InUseEnd(String),
    /// The device's clock moves by this many seconds.
    Skew(i64),
    /// The n-th download's bytes are altered in flight.
    Corrupt(u32),
    /// The sync root disappears (unplugged disk, unmounted share).
    RootVanish,
    /// The sync root disappears inside one of the device's engine steps,
    /// after that step found it present: during the scanner's read (the
    /// simulator's `root-vanish-at`, which counts disk calls; the model's
    /// stand-in counts its engine steps from here, and the root goes in
    /// the n-th). The trace shows it as an engine step that begins with
    /// the root present and ends with it missing. I6: nothing the engine
    /// read before is dropped from its local picture for it.
    RootVanishAt(u32),
    /// It comes back as it was.
    RootBack,
    /// An empty folder without the root marker takes its place.
    RootReplaced,
    /// The state database is deleted (I12).
    DbDeleted,
    /// From now on the computer has no trash for the sync root's volume
    /// (a volume with no trash folder possible, a refusal by the system,
    /// a phone's app storage; sync.md 3.7). It lasts to the end of the
    /// run: a `settle` does not bring a trash back.
    NoTrash,
    /// Right after the engine's n-th move of a file of this device to its
    /// temporary name (to take it away or replace it, sync.md 3.7 steps 4
    /// and 5), a program that holds the file open writes this content
    /// into it there, before the engine's compare (the simulator's
    /// `edit-after-rename`). The content is the person's from the moment
    /// the fault is set: I1 and I2 judge it as a saved file of this
    /// device. The compare must find it and keep it (3.7: back to its
    /// name, or a conflict copy).
    EditAfterRename(u32, String),
    /// Hearth is restored from its backup (as `admin restore`) after the
    /// device's next round is planned and before its first write of that
    /// round arrives: the write was planned in a past the restore took
    /// away (sync-api 8.1, changelog (l); the simulator's E30). A round
    /// with no write leaves it waiting; a `settle` ends it unused.
    RestoreUnderWrite,
}

/// One step of a scenario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// A person acts.
    Person {
        /// On which device, or on the web.
        side: Side,
        /// What they do.
        act: Act,
    },
    /// The server or its operator acts.
    Admin(AdminOp),
    /// Something goes wrong on a device.
    Fault {
        /// Which device.
        device: String,
        /// What.
        fault: FaultOp,
    },
    /// The person answers a pause (mass change, root, instance) with
    /// "go on" (sync.md 3.11).
    Confirm {
        /// Which device.
        device: String,
    },
    /// The person presses "Remove" on an item the device lists
    /// `no_trash`: the one control of that listing, which removes the old
    /// file for good (and lets a replace go on); the engine never chooses
    /// that itself (sync.md 3.7, R52).
    Remove {
        /// Which device.
        device: String,
        /// The listed item's path as on disk.
        path: String,
    },
    /// Faults stop, every device comes online, everything is left to
    /// settle; then the convergence checks run (sync.md 7.3).
    Settle,
    /// Hearth's clock moves on by `secs` seconds and nothing else happens
    /// (no step of its own): the mass-change count of a mount and side
    /// ends after a quiet day (3.17, R1, Maintainer's option (b)).
    Wait {
        /// How many seconds pass.
        secs: u32,
    },
}

/// A whole scenario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scenario {
    /// The seed it was generated from (0 for a hand-written one).
    pub seed: u64,
    /// The devices.
    pub devices: Vec<DeviceSpec>,
    /// The mounts besides home.
    pub mounts: Vec<MountSpec>,
    /// What happens, in order.
    pub ops: Vec<Op>,
}

/// Quotes a string for the text form: `"..."` with `\\`, `\"` and
/// `\u{hex}` for anything not printable ASCII-safe, so every name of the
/// corpus (controls, bidi marks, NFD, lone combining marks) survives a
/// round trip byte for byte and is visible to a reader.
#[must_use]
pub fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            ' '..='~' => out.push(c),
            _ => {
                let _ = write!(out, "\\u{{{:x}}}", c as u32);
            }
        }
    }
    out.push('"');
    out
}

impl Scenario {
    /// The scenario as text (see docs/model.md for the grammar).
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "{HEADER}");
        let _ = writeln!(out, "seed {}", self.seed);
        for d in &self.devices {
            let _ = writeln!(
                out,
                "device {} {} {:+}",
                quote(&d.name),
                d.volume.code(),
                d.utc_offset_secs
            );
        }
        for m in &self.mounts {
            let _ = writeln!(
                out,
                "mount {} trash={} versions={} perms={} at-start={} kind={}",
                quote(&m.path),
                yes(m.trash),
                yes(m.versions),
                m.perms,
                yes(m.at_start),
                m.kind
            );
        }
        let _ = writeln!(out, "---");
        for op in &self.ops {
            let _ = writeln!(out, "{}", op_text(op));
        }
        out
    }

    /// Reads the text form.
    ///
    /// # Errors
    ///
    /// A text that is not a scenario: the error names the line and what
    /// was wrong with it.
    pub fn parse(text: &str) -> Result<Scenario, String> {
        let mut lines = text.lines().enumerate().filter(|(_, l)| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with('#')
        });
        let version = match lines.next() {
            Some((_, l)) if l.trim() == HEADER => 2,
            Some((_, l)) if l.trim() == HEADER_V1 => 1,
            _ => return Err(format!("line 1: expected {HEADER:?}")),
        };
        let mut sc = Scenario {
            seed: 0,
            devices: Vec::new(),
            mounts: Vec::new(),
            ops: Vec::new(),
        };
        let mut body = false;
        for (n, line) in lines {
            let at = |e: String| format!("line {}: {e}", n + 1);
            let words = split_words(line).map_err(at)?;
            if body {
                sc.ops.push(parse_op(&words, &sc).map_err(at)?);
                continue;
            }
            // In the header every word is read as written: the quotes
            // only keep a name whole.
            let w: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
            match w.as_slice() {
                ["---"] => body = true,
                ["seed", s] => {
                    sc.seed = s.parse().map_err(|_| at(format!("bad seed {s:?}")))?;
                }
                ["device", name, vol, off] => sc.devices.push(DeviceSpec {
                    name: name.to_string(),
                    volume: Volume::from_code(vol)
                        .ok_or_else(|| at(format!("unknown volume {vol:?}")))?,
                    utc_offset_secs: off.parse().map_err(|_| at(format!("bad offset {off:?}")))?,
                }),
                ["mount", path, rest @ ..] => {
                    sc.mounts
                        .push(parse_mount(path, rest, version).map_err(at)?);
                }
                _ => return Err(at(format!("unexpected {line:?} before ---"))),
            }
        }
        if !body {
            return Err("no --- line".into());
        }
        Ok(sc)
    }

    /// The device named `name`.
    #[must_use]
    pub fn device(&self, name: &str) -> Option<&DeviceSpec> {
        self.devices.iter().find(|d| d.name == name)
    }
}

fn yes(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

fn side_text(side: &Side) -> String {
    match side {
        Side::Device(d) => quote(d),
        Side::Web => "web".into(),
    }
}

/// One op as one line.
#[must_use]
pub fn op_text(op: &Op) -> String {
    match op {
        Op::Person { side, act } => {
            let s = side_text(side);
            match act {
                Act::Create { path, content } => format!("{s} create {} {content}", quote(path)),
                Act::Edit { path, content } => format!("{s} edit {} {content}", quote(path)),
                Act::Mkdir { path } => format!("{s} mkdir {}", quote(path)),
                Act::Rename { from, to } => format!("{s} rename {} {}", quote(from), quote(to)),
                Act::Delete { path } => format!("{s} delete {}", quote(path)),
                Act::Copy { from, to } => format!("{s} copy {} {}", quote(from), quote(to)),
                Act::Retype { path, content } => format!("{s} retype {} {content}", quote(path)),
            }
        }
        Op::Admin(a) => match a {
            AdminOp::ShareArrive { path } => format!("admin share-arrive {}", quote(path)),
            AdminOp::ShareLeave { path } => format!("admin share-leave {}", quote(path)),
            AdminOp::Restore => "admin restore".into(),
            AdminOp::RestoreFound => "admin restore-found".into(),
            AdminOp::Restart => "admin restart".into(),
            AdminOp::CursorExpire => "admin cursor-expire".into(),
            AdminOp::EmptyTrash => "admin empty-trash".into(),
            AdminOp::Refuse { path, code } => format!("admin refuse {} {code}", quote(path)),
            AdminOp::BackendEdit { path, content } => {
                format!("admin backend-edit {} {content}", quote(path))
            }
            AdminOp::BackendDelete { path } => format!("admin backend-delete {}", quote(path)),
            AdminOp::BackendRetype { path, content } => {
                format!("admin backend-retype {} {content}", quote(path))
            }
            AdminOp::MountMove { mount, to } => {
                format!("admin mount-move {} {}", quote(mount), quote(to))
            }
            AdminOp::E2eeRequired { on } => {
                format!("admin e2ee-required {}", if *on { "on" } else { "off" })
            }
            AdminOp::ShareTopRename { share, name } => {
                format!("admin share-top-rename {} {}", quote(share), quote(name))
            }
            AdminOp::SharePerms { mount, perms } => {
                format!("admin share-perms {} {perms}", quote(mount))
            }
        },
        Op::Fault { device, fault } => {
            let d = quote(device);
            match fault {
                FaultOp::Offline => format!("fault {d} offline"),
                FaultOp::Online => format!("fault {d} online"),
                FaultOp::NetworkChange => format!("fault {d} network-change"),
                FaultOp::Drop(n) => format!("fault {d} drop {n}"),
                FaultOp::Stall(n) => format!("fault {d} stall {n}"),
                FaultOp::LoseAnswer(n) => format!("fault {d} lose-answer {n}"),
                FaultOp::Crash(n) => format!("fault {d} crash {n}"),
                FaultOp::DiskFull(n) => format!("fault {d} disk-full {n}"),
                FaultOp::Deny(p) => format!("fault {d} deny {}", quote(p)),
                FaultOp::DenyEnd(p) => format!("fault {d} deny-end {}", quote(p)),
                FaultOp::InUse(p) => format!("fault {d} in-use {}", quote(p)),
                FaultOp::InUseEnd(p) => format!("fault {d} in-use-end {}", quote(p)),
                FaultOp::Skew(s) => format!("fault {d} skew {s:+}"),
                FaultOp::Corrupt(n) => format!("fault {d} corrupt {n}"),
                FaultOp::RootVanish => format!("fault {d} root-vanish"),
                FaultOp::RootVanishAt(n) => format!("fault {d} root-vanish-at {n}"),
                FaultOp::EditAfterRename(n, c) => format!("fault {d} edit-after-rename {n} {c}"),
                FaultOp::RootBack => format!("fault {d} root-back"),
                FaultOp::RootReplaced => format!("fault {d} root-replaced"),
                FaultOp::DbDeleted => format!("fault {d} db-deleted"),
                FaultOp::NoTrash => format!("fault {d} no-trash"),
                FaultOp::RestoreUnderWrite => format!("fault {d} restore-under-write"),
            }
        }
        Op::Confirm { device } => format!("confirm {}", quote(device)),
        Op::Remove { device, path } => format!("remove {} {}", quote(device), quote(path)),
        Op::Settle => "settle".into(),
        Op::Wait { secs } => format!("wait {secs}"),
    }
}

fn parse_mount(path: &str, rest: &[&str], version: u8) -> Result<MountSpec, String> {
    let mut m = MountSpec {
        path: path.to_string(),
        trash: true,
        versions: true,
        perms: 31,
        at_start: true,
        // Version 1 knew only the primary store's shares ([`HEADER_V1`]).
        kind: "share".into(),
    };
    let mut seen = Vec::new();
    for kv in rest {
        let (k, v) = kv
            .split_once('=')
            .ok_or(format!("expected key=value, got {kv:?}"))?;
        let flag = || match v {
            "yes" => Ok(true),
            "no" => Ok(false),
            _ => Err(format!("{k} must be yes or no")),
        };
        match k {
            "trash" => m.trash = flag()?,
            "versions" => m.versions = flag()?,
            "perms" => m.perms = v.parse().map_err(|_| format!("bad perms {v:?}"))?,
            "at-start" => m.at_start = flag()?,
            "kind" if version >= 2 => {
                if !MOUNT_KINDS.contains(&v) {
                    return Err(format!("unknown mount kind {v:?}"));
                }
                m.kind = (*v).to_string();
            }
            _ => return Err(format!("unknown mount key {k:?}")),
        }
        seen.push(k);
    }
    // One explicit setting per thing: every key must be written.
    let keys: &[&str] = if version >= 2 {
        &["trash", "versions", "perms", "at-start", "kind"]
    } else {
        &["trash", "versions", "perms", "at-start"]
    };
    for k in keys {
        if !seen.contains(k) {
            return Err(format!("mount needs {k}="));
        }
    }
    Ok(m)
}

/// One op from its words. Keywords are bare words and names are quoted
/// ([`Word`]): the side `web` is the bare word only, so a device named
/// `web` is that device, written `"web"`.
// One arm per op of the grammar (docs/model.md, "The scenario format"),
// in its order: a reader checks the parser against it in one place.
#[allow(clippy::too_many_lines)]
fn parse_op(words: &[Word], sc: &Scenario) -> Result<Op, String> {
    let device = |d: &str| -> Result<String, String> {
        sc.device(d)
            .map(|x| x.name.clone())
            .ok_or_else(|| format!("unknown device {d:?}"))
    };
    let num = |s: &str| s.parse::<u32>().map_err(|_| format!("bad number {s:?}"));
    // A keyword's place must hold a bare word, a name's place a quoted
    // one; anything else is not this grammar.
    let bare: Vec<Option<&str>> = words
        .iter()
        .map(|word| (!word.quoted).then_some(word.text.as_str()))
        .collect();
    let w: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
    let quoted = |i: usize| words.get(i).is_some_and(|word| word.quoted);
    let first = bare.first().copied().flatten();
    Ok(match (first, w.as_slice()) {
        (Some("settle"), ["settle"]) => Op::Settle,
        (Some("wait"), ["wait", n]) => Op::Wait { secs: num(n)? },
        (Some("confirm"), ["confirm", d]) if quoted(1) => Op::Confirm { device: device(d)? },
        (Some("remove"), ["remove", d, p]) if quoted(1) && quoted(2) => Op::Remove {
            device: device(d)?,
            path: (*p).to_string(),
        },
        (Some("admin"), ["admin", rest @ ..]) => Op::Admin(match rest {
            ["share-arrive", p] => AdminOp::ShareArrive {
                path: (*p).to_string(),
            },
            ["share-leave", p] => AdminOp::ShareLeave {
                path: (*p).to_string(),
            },
            ["restore"] => AdminOp::Restore,
            ["restore-found"] => AdminOp::RestoreFound,
            ["restart"] => AdminOp::Restart,
            ["cursor-expire"] => AdminOp::CursorExpire,
            ["empty-trash"] => AdminOp::EmptyTrash,
            ["refuse", p, code] => AdminOp::Refuse {
                path: (*p).to_string(),
                code: (*code).to_string(),
            },
            ["backend-edit", p, c] => AdminOp::BackendEdit {
                path: (*p).to_string(),
                content: (*c).to_string(),
            },
            ["backend-delete", p] => AdminOp::BackendDelete {
                path: (*p).to_string(),
            },
            ["backend-retype", p, c] => AdminOp::BackendRetype {
                path: (*p).to_string(),
                content: (*c).to_string(),
            },
            ["mount-move", m, to] => AdminOp::MountMove {
                mount: (*m).to_string(),
                to: (*to).to_string(),
            },
            ["share-top-rename", m, name] => AdminOp::ShareTopRename {
                share: (*m).to_string(),
                name: (*name).to_string(),
            },
            ["e2ee-required", "on"] => AdminOp::E2eeRequired { on: true },
            ["e2ee-required", "off"] => AdminOp::E2eeRequired { on: false },
            ["share-perms", m, bits] => AdminOp::SharePerms {
                mount: (*m).to_string(),
                perms: bits
                    .parse::<u8>()
                    .ok()
                    .filter(|b| *b <= crate::reconcile::perms::ALL)
                    .ok_or_else(|| format!("bad rights {bits:?}"))?,
            },
            _ => return Err(format!("unknown admin op {rest:?}")),
        }),
        (Some("fault"), ["fault", d, rest @ ..]) if quoted(1) => Op::Fault {
            device: device(d)?,
            fault: match rest {
                ["offline"] => FaultOp::Offline,
                ["online"] => FaultOp::Online,
                ["network-change"] => FaultOp::NetworkChange,
                ["drop", n] => FaultOp::Drop(num(n)?),
                ["stall", n] => FaultOp::Stall(num(n)?),
                ["lose-answer", n] => FaultOp::LoseAnswer(num(n)?),
                ["crash", n] => FaultOp::Crash(num(n)?),
                ["disk-full", n] => FaultOp::DiskFull(num(n)?),
                ["deny", p] => FaultOp::Deny((*p).to_string()),
                ["deny-end", p] => FaultOp::DenyEnd((*p).to_string()),
                ["in-use", p] => FaultOp::InUse((*p).to_string()),
                ["in-use-end", p] => FaultOp::InUseEnd((*p).to_string()),
                ["skew", s] => FaultOp::Skew(s.parse().map_err(|_| format!("bad skew {s:?}"))?),
                ["corrupt", n] => FaultOp::Corrupt(num(n)?),
                ["root-vanish"] => FaultOp::RootVanish,
                ["root-vanish-at", n] => FaultOp::RootVanishAt(num(n)?),
                ["edit-after-rename", n, c] => FaultOp::EditAfterRename(num(n)?, (*c).to_string()),
                ["root-back"] => FaultOp::RootBack,
                ["root-replaced"] => FaultOp::RootReplaced,
                ["db-deleted"] => FaultOp::DbDeleted,
                ["no-trash"] => FaultOp::NoTrash,
                ["restore-under-write"] => FaultOp::RestoreUnderWrite,
                _ => return Err(format!("unknown fault {rest:?}")),
            },
        },
        (who, [_, verb, args @ ..]) if who == Some("web") || quoted(0) => {
            let side = if who == Some("web") {
                Side::Web
            } else {
                Side::Device(device(w[0])?)
            };
            let act = match (*verb, args) {
                ("create", [p, c]) => Act::Create {
                    path: (*p).to_string(),
                    content: (*c).to_string(),
                },
                ("edit", [p, c]) => Act::Edit {
                    path: (*p).to_string(),
                    content: (*c).to_string(),
                },
                ("mkdir", [p]) => Act::Mkdir {
                    path: (*p).to_string(),
                },
                ("rename", [a, b]) => Act::Rename {
                    from: (*a).to_string(),
                    to: (*b).to_string(),
                },
                ("delete", [p]) => Act::Delete {
                    path: (*p).to_string(),
                },
                ("copy", [a, b]) => Act::Copy {
                    from: (*a).to_string(),
                    to: (*b).to_string(),
                },
                ("retype", [p, c]) => Act::Retype {
                    path: (*p).to_string(),
                    content: (*c).to_string(),
                },
                _ => {
                    return Err(format!(
                        "unknown act {verb:?} with {} arguments",
                        args.len()
                    ));
                }
            };
            Op::Person { side, act }
        }
        _ => return Err(format!("unknown line {w:?}")),
    })
}

/// One word of a line: its text, and whether it was quoted (a name) or
/// bare (a keyword, a number, a content token).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Word {
    text: String,
    quoted: bool,
}

/// Splits a line into words; a quoted word may hold spaces and escapes.
fn split_words(line: &str) -> Result<Vec<Word>, String> {
    let mut out = Vec::new();
    let mut chars = line.trim().chars().peekable();
    while let Some(&c) = chars.peek() {
        if c == ' ' {
            chars.next();
            continue;
        }
        if c == '"' {
            chars.next();
            let mut word = String::new();
            loop {
                match chars.next() {
                    None => return Err("unclosed quote".into()),
                    Some('"') => break,
                    Some('\\') => match chars.next() {
                        Some('\\') => word.push('\\'),
                        Some('"') => word.push('"'),
                        Some('u') => {
                            if chars.next() != Some('{') {
                                return Err("expected { after \\u".into());
                            }
                            let hex: String = chars.by_ref().take_while(|c| *c != '}').collect();
                            let code = u32::from_str_radix(&hex, 16)
                                .map_err(|_| format!("bad \\u{{{hex}}}"))?;
                            word.push(
                                char::from_u32(code).ok_or(format!("not a character: {hex}"))?,
                            );
                        }
                        other => return Err(format!("unknown escape {other:?}")),
                    },
                    Some(c) => word.push(c),
                }
            }
            out.push(Word {
                text: word,
                quoted: true,
            });
        } else {
            let mut word = String::new();
            while let Some(&c) = chars.peek() {
                if c == ' ' {
                    break;
                }
                word.push(c);
                chars.next();
            }
            out.push(Word {
                text: word,
                quoted: false,
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_round_trips() {
        let sc = Scenario {
            seed: 9,
            devices: vec![DeviceSpec {
                name: "Lap top".into(),
                volume: Volume::Ntfs,
                utc_offset_secs: -18000,
            }],
            mounts: vec![MountSpec {
                path: "Shared/T".into(),
                trash: false,
                versions: true,
                perms: 1,
                at_start: false,
                kind: "external".into(),
            }],
            ops: vec![
                Op::Person {
                    side: Side::Device("Lap top".into()),
                    act: Act::Create {
                        path: "e\u{301}\u{200F}\"\\.txt".into(),
                        content: "c1".into(),
                    },
                },
                Op::Person {
                    side: Side::Web,
                    act: Act::Rename {
                        from: "a".into(),
                        to: "A".into(),
                    },
                },
                Op::Fault {
                    device: "Lap top".into(),
                    fault: FaultOp::Skew(-3600),
                },
                Op::Fault {
                    device: "Lap top".into(),
                    fault: FaultOp::NetworkChange,
                },
                Op::Admin(AdminOp::Refuse {
                    path: "x".into(),
                    code: "locked".into(),
                }),
                Op::Settle,
            ],
        };
        let text = sc.to_text();
        assert_eq!(Scenario::parse(&text), Ok(sc));
    }

    /// Note 39 of the model's review: a device may bear a keyword's
    /// name; quoted, it is the device, never the web person or an op.
    #[test]
    fn devices_named_like_keywords_round_trip() {
        for name in ["web", "admin", "fault", "settle", "confirm", "remove"] {
            let sc = Scenario {
                seed: 0,
                devices: vec![DeviceSpec {
                    name: name.into(),
                    volume: Volume::Ext4,
                    utc_offset_secs: 0,
                }],
                mounts: vec![],
                ops: vec![
                    Op::Person {
                        side: Side::Device(name.into()),
                        act: Act::Create {
                            path: "a".into(),
                            content: "c1".into(),
                        },
                    },
                    Op::Fault {
                        device: name.into(),
                        fault: FaultOp::NoTrash,
                    },
                    Op::Fault {
                        device: name.into(),
                        fault: FaultOp::RestoreUnderWrite,
                    },
                    Op::Remove {
                        device: name.into(),
                        path: "a".into(),
                    },
                    Op::Confirm {
                        device: name.into(),
                    },
                    Op::Admin(AdminOp::BackendEdit {
                        path: "a".into(),
                        content: "c2".into(),
                    }),
                    Op::Settle,
                ],
            };
            assert_eq!(Scenario::parse(&sc.to_text()), Ok(sc), "{name}");
        }
    }

    #[test]
    fn errors_name_the_line() {
        let bad = format!("{HEADER}\nseed 1\n---\n\"X\" create \"a\" c1\n");
        assert!(Scenario::parse(&bad).unwrap_err().starts_with("line 4"));
    }
}
