//! The world's judge: the simulator's own checks of the guarantees, made
//! from what the simulated disk, the simulated Hearth and the requests
//! show, beside the engine's own guarantee functions and the reference
//! model.
//!
//! Why a judge of its own: the engine's functions compare the engine's
//! account of itself, and the model does not judge every run. Each check
//! here reads the world (files on the disk, entries on Hearth, requests on
//! the link) and uses the engine's observation only where the guarantee
//! itself speaks of what the engine recorded (I2's "recorded as synced",
//! I5's recorded hash, I10's listings, whose truth is then checked against
//! the world).
//!
//! Invariants:
//!
//! - Every check returns `Found` values with fields; none reads a
//!   sentence, its own or another judge's.
//! - Every exception a check makes is written at the check with the plan's
//!   section or the ruling that allows it (3.17, R1 to R41). An exception
//!   with no such source is a defect.
//! - A check never changes the world. What it must remember between steps
//!   (`Witness`) is derived from the world alone: requests answered,
//!   people's acts, faults that happened.
//! - Folders: a folder's move (`ifSeq`) is guarded by the simulated
//!   Hearth's own check of the condition (R27), which the server's table
//!   tests cover; I3 here judges what happens to file contents, those
//!   inside a deleted folder included.
//!
//! Where each guarantee is judged, by whom, is the table in docs/sim.md
//! ("Where each guarantee is checked").

use std::collections::{BTreeMap, BTreeSet};

use hearth_sync_core::Config;
use hearth_sync_core::engine::PauseReason;
use hearth_sync_core::guarantees::DiskFile;
use hearth_sync_core::ids::{Hash, Kind};
use hearth_sync_core::ignore::IgnoreRules;
use hearth_sync_core::names::{ENGINE_DIR, LocalPath, TEMP_SUFFIX};
use hearth_sync_core::observe::{NodeView, Observation, ProblemView};
use hearth_sync_core::tree::ProblemKind;
use unicode_normalization::UnicodeNormalization;

use crate::disk::{RootState, SimDisk};
use crate::hearth::{Hearth, Refusal, name_refusal};
use crate::link::{Logged, Outcome, WriteFacts};
use crate::volume::VolumeKind;

/// One thing the world's judge found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The guarantee (`Finding::guarantee`).
    pub guarantee: &'static str,
    /// The path concerned, if one is.
    pub path: Option<String>,
    /// For people.
    pub detail: String,
}

fn found(guarantee: &'static str, path: Option<String>, detail: String) -> Found {
    Found {
        guarantee,
        path,
        detail,
    }
}

// ----- the engine's own places ---------------------------------------------

/// Whether a path is inside the holding area.
#[must_use]
pub fn in_held(p: &LocalPath) -> bool {
    p.0.len() >= 2 && p.0[0].0 == ENGINE_DIR.as_bytes() && p.0[1].0 == b"held"
}

/// Whether a path is inside the engine's temp folder.
#[must_use]
pub fn in_tmp(p: &LocalPath) -> bool {
    p.0.len() >= 2 && p.0[0].0 == ENGINE_DIR.as_bytes() && p.0[1].0 == b"tmp"
}

/// Whether a path's last name is a temp name beside a target
/// (`*.hearthtmp`).
#[must_use]
pub fn is_temp_name(p: &LocalPath) -> bool {
    p.file_name()
        .is_some_and(|n| n.0.ends_with(TEMP_SUFFIX.as_bytes()))
}

/// Whether a path is the engine's own (its folder, or a temp name): not a
/// "real name" a person sees.
#[must_use]
pub fn engine_path(p: &LocalPath) -> bool {
    p.0.first().is_some_and(|n| n.0 == ENGINE_DIR.as_bytes())
        || p.0.iter().any(|n| n.0.ends_with(TEMP_SUFFIX.as_bytes()))
}

/// Whether a file on a disk holds bytes that were a person's file on that
/// device: it is at a real name, or it is in one of the engine's places
/// and has been at a real name before (a replaced or removed file, held).
///
/// A file the engine made itself in its temp places and that never was at
/// a real name (a download in progress, whole or not) is no saved content
/// of this device: the plan's section 2 defines "saved" as the content of
/// a file inside a synced folder observed at rest. This is the one rule
/// both the world's I1 and the model's holding area use, so a download
/// just begun (an empty temp file) is never taken for a held copy of the
/// empty file.
#[must_use]
pub fn holds_saved_content(disk: &SimDisk, f: &DiskFile) -> bool {
    !engine_path(&f.path) || disk.was_at_real_name(f.file_id.id)
}

// ----- what the judge remembers of one device --------------------------------

/// What the world showed about one device, kept between steps.
#[derive(Clone, Debug, Default)]
pub struct Witness {
    /// The database was deleted while a crash had left an operation in
    /// its swap window (R24 (e)): from then on a content found only in
    /// `held/` may be the double fault's.
    lost_after_crash: bool,
    /// The process died since the last settled point.
    crashed: bool,
    /// Contents a person's own act removed or replaced on this device.
    person_removed: BTreeSet<Hash>,
    /// Contents not recorded as synced that an engine step took away from
    /// every real name, with the step: each must be back at a real name,
    /// or on Hearth, at the next settled point (I2).
    window: BTreeMap<Hash, u64>,
    /// Paths (as given in the scenario) a standing fault of this device
    /// covered since the last settled point: denied or held open.
    blocked: BTreeSet<String>,
    /// A read was altered (in flight or on disk), or a file changed while
    /// it was read, since the last settled point.
    altered: bool,
    /// The process died or the database was deleted at some point.
    restarted: bool,
}

impl Witness {
    /// A person's act on the device removed or replaced these contents.
    pub fn person_removed(&mut self, hashes: impl IntoIterator<Item = Hash>) {
        self.person_removed.extend(hashes);
    }

    /// A person saved this content on the device (again): it is no longer
    /// "removed by the person".
    pub fn person_saved(&mut self, h: Hash) {
        self.person_removed.remove(&h);
    }

    /// A standing fault covers a path of this device.
    pub fn blocked(&mut self, path: &str) {
        self.blocked.insert(path.to_owned());
    }

    /// Bytes were altered on their way to the engine.
    pub fn altered(&mut self) {
        self.altered = true;
    }

    /// The process died, or its database was deleted.
    pub fn restarted(&mut self, database_lost: bool) {
        self.restarted = true;
        if database_lost {
            self.lost_after_crash |= self.crashed;
        } else {
            self.crashed = true;
        }
    }

    /// The settled point is passed: what was only true "since the last
    /// one" starts again.
    fn settled(&mut self) {
        self.blocked.clear();
        self.altered = false;
        self.crashed = false;
    }
}

// ----- every step --------------------------------------------------------------

/// What one engine step showed.
pub struct StepFacts<'a> {
    /// Every file on the device before the step.
    pub before: &'a [DiskFile],
    /// Every file after it (after the power cut, if the step ended in one).
    pub after: &'a [DiskFile],
    /// What the engine had recorded before the step.
    pub before_obs: &'a Observation,
    /// What it records after it (none when the observation failed).
    pub after_obs: Option<&'a Observation>,
    /// The device's disk after the step.
    pub disk: &'a SimDisk,
    /// Whether the sync root was there when the step began.
    pub root_before: RootState,
    /// Every content a person made or Hearth ever held.
    pub saved: &'a BTreeSet<Hash>,
    /// Every content Hearth holds now: files, versions, trash.
    pub hearth: &'a BTreeSet<Hash>,
    /// The requests the step made, in order.
    pub requests: &'a [Logged],
    /// Contents another program replaced on the device during the step (a
    /// file changing while it is read): the person's doing, not the
    /// engine's.
    pub replaced_meanwhile: &'a BTreeSet<Hash>,
    /// The step's number.
    pub tick: u64,
}

/// Judges one engine step, the step a process died or the power was cut
/// in included (I11: "without violating I1 to I5"): I1, I2, I3, I5 and I6
/// as the world shows them.
pub fn step(w: &mut Witness, f: &StepFacts<'_>) -> Vec<Found> {
    let mut out = Vec::new();
    w.person_removed.extend(f.replaced_meanwhile.iter().copied());
    let on_disk: BTreeSet<Hash> = f.after.iter().map(|x| x.hash).collect();
    let at_real_name: BTreeSet<Hash> = f
        .after
        .iter()
        .filter(|x| !engine_path(&x.path))
        .map(|x| x.hash)
        .collect();
    swap_window_waits_for_nothing(w, f, &mut out);
    i1_and_i2(w, f, &on_disk, &at_real_name, &mut out);
    swap_window_named(w, f, &at_real_name, &mut out);
    i3(w, f, &on_disk, &mut out);
    if let Some(obs) = f.after_obs {
        i5(obs, f, &mut out);
        i3_synced_moves_only_to_agreed_content(obs, f, &mut out);
    }
    i6(f, &mut out);
    out
}

/// R24 (b) and (d): while a replaced, unsynced content waits under an
/// operation's temporary name (its swap window is open), the operation
/// waits for nothing: the device makes no request until the content is at
/// a real name again (its conflict copy's). After a crash in the window
/// the same holds for the restarted engine: step 5 comes before anything
/// else. A window is open at the start of a step when a content the judge
/// saw taken from every real name is still at none and still in a
/// temporary place.
fn swap_window_waits_for_nothing(w: &Witness, f: &StepFacts<'_>, out: &mut Vec<Found>) {
    if f.requests.is_empty() || w.window.is_empty() {
        return;
    }
    let real: BTreeSet<Hash> = f
        .before
        .iter()
        .filter(|x| !engine_path(&x.path))
        .map(|x| x.hash)
        .collect();
    for x in f.before {
        let waiting = (in_tmp(&x.path) || is_temp_name(&x.path))
            && w.window.contains_key(&x.hash)
            && !real.contains(&x.hash);
        if waiting {
            out.push(found(
                "I2",
                Some(x.path.display()),
                format!(
                    "a request ({}) was made while unsynced content {} waited in its swap window (R24 (b))",
                    f.requests[0].name, x.hash
                ),
            ));
            return;
        }
    }
}

/// R24 (a) and (c), after every step of a swap window: a replaced,
/// unsynced content that is at no real name waits only under a temporary
/// name an operation in the journal names; the operation does not leave
/// the journal before the content is at a real name. Not after the double
/// fault of R24 (e), when nothing names the file any more.
fn swap_window_named(
    w: &Witness,
    f: &StepFacts<'_>,
    at_real_name: &BTreeSet<Hash>,
    out: &mut Vec<Found>,
) {
    if w.lost_after_crash {
        return;
    }
    let mut judged = BTreeSet::new();
    for h in w.window.keys() {
        if at_real_name.contains(h) {
            continue;
        }
        let places: Vec<&DiskFile> = f
            .after
            .iter()
            .filter(|y| y.hash == *h && (in_tmp(&y.path) || is_temp_name(&y.path)))
            .collect();
        if places.is_empty() || !judged.insert(*h) {
            continue;
        }
        if !places.iter().any(|y| named_by_journal(&y.path, f.after_obs)) {
            out.push(found(
                "I2",
                Some(places[0].path.display()),
                format!(
                    "unsynced content {h} waits under a temporary name no operation in the journal names (R24 (a), (c))"
                ),
            ));
        }
    }
}

/// The operation a temporary name belongs to, read from the name the
/// engine gives it (`.hearthsync/tmp/op<n>`, `.op<n>.hearthtmp`; the
/// core's `fs::paths`). `None` for any other name.
fn temp_op(p: &LocalPath) -> Option<u64> {
    let name = String::from_utf8(p.file_name()?.0.clone()).ok()?;
    let digits = if in_tmp(p) {
        name.strip_prefix("op")?
    } else {
        name.strip_prefix(".op")?.strip_suffix(TEMP_SUFFIX)?
    };
    digits.parse().ok()
}

/// Whether a temporary place holding a replaced content is one R24 (a)
/// and (c) allow: an operation's temporary name whose operation is still
/// in the journal after the step. (A cycle of moves parks an item at
/// `.<node>.moving.hearthtmp`, tied to its node, not to an operation;
/// that is a rename of the person's file, never a replace, and it is
/// allowed while the node exists.) When the observation after the step
/// could not be read, nothing can be said and the place is allowed.
fn named_by_journal(p: &LocalPath, after: Option<&Observation>) -> bool {
    let Some(obs) = after else { return true };
    if let Some(op) = temp_op(p) {
        return obs.ops.iter().any(|o| o.id.0 == op);
    }
    let parked = p
        .file_name()
        .and_then(|n| std::str::from_utf8(&n.0).ok())
        .and_then(|n| n.strip_prefix('.'))
        .and_then(|n| n.strip_suffix(TEMP_SUFFIX))
        .and_then(|n| n.strip_suffix(".moving"))
        .and_then(|n| n.parse::<u64>().ok());
    parked.is_some_and(|node| obs.nodes.iter().any(|n| n.node.0 == node))
}

/// I1 and I2 over one step.
fn i1_and_i2(
    w: &mut Witness,
    f: &StepFacts<'_>,
    on_disk: &BTreeSet<Hash>,
    at_real_name: &BTreeSet<Hash>,
    out: &mut Vec<Found>,
) {
    // "Recorded as synced" (I2): the engine's base and its picture of the
    // disk name the same content for some item.
    let synced: BTreeSet<Hash> = f
        .before_obs
        .nodes
        .iter()
        .filter_map(|n| match (&n.local, &n.synced) {
            (Some(l), Some(s)) if l.hash.is_some() && l.hash == s.hash => l.hash,
            _ => None,
        })
        .collect();
    let mut seen = BTreeSet::new();
    for x in f.before {
        // Only saved bytes count: a torn leftover of a power cut, a
        // download in progress and the engine's own marker are no one's
        // content (plan 2, "saved").
        if !f.saved.contains(&x.hash) || !holds_saved_content(f.disk, x) {
            continue;
        }
        // Another program replaced it while the engine was reading: the
        // person's act (plan 7.3, "a file changing while it is hashed").
        if f.replaced_meanwhile.contains(&x.hash) || !seen.insert(x.hash) {
            continue;
        }
        let path = Some(x.path.display());
        // I1: gone from the device and from Hearth. No exception: a
        // holding-area entry whose bytes are nowhere else is never emptied
        // (R12), whoever removed the other copies.
        if !on_disk.contains(&x.hash) && !f.hearth.contains(&x.hash) {
            out.push(found(
                "I1",
                path.clone(),
                format!("saved content {} is on the device and on Hearth no more", x.hash),
            ));
        }
        // I2: a content at a real name that the engine had not recorded as
        // synced.
        if engine_path(&x.path) || synced.contains(&x.hash) || at_real_name.contains(&x.hash) {
            continue;
        }
        let in_temp = f
            .after
            .iter()
            .any(|y| y.hash == x.hash && (in_tmp(&y.path) || is_temp_name(&y.path)));
        if in_temp {
            // R24: between steps 4 and 5 of 3.7 the replaced file waits
            // under the operation's temporary name. Allowed, and bounded:
            // (a) and (c), an operation in the journal names the place
            // after every step of the window; (b), no request meanwhile
            // (`swap_window_waits_for_nothing`); (e), at the next settled
            // point it is at a real name again (`settled`).
            // (`swap_window_named`).
            w.window.entry(x.hash).or_insert(f.tick);
        } else if on_disk.contains(&x.hash) {
            // Only in `held/`: an unsynced file is never moved there (R24
            // (a)), except after a crash in the window with the database
            // lost before recovery (R24 (e)), when it is listed
            // `recovered` and judged at the settled point.
            if w.lost_after_crash {
                w.window.entry(x.hash).or_insert(f.tick);
            } else {
                out.push(found(
                    "I2",
                    path,
                    format!(
                        "content {} was not recorded as synced and was moved to the holding area",
                        x.hash
                    ),
                ));
            }
        } else {
            out.push(found(
                "I2",
                path,
                format!(
                    "content {} was not recorded as synced and is gone from the disk",
                    x.hash
                ),
            ));
        }
    }
}

/// I3 as R27 words it for a judge: every file content that a device's
/// request removes from Hearth's current files (a replace, a delete, a
/// folder's delete with everything in it) is, for that entry, the content
/// in that device's synced tree when the request was sent. And the I1 row
/// of contract 17: on a mount without trash or versions the device relies
/// on its own copy alone.
///
/// Not judged here: R27's second rule (the synced tree's content for an
/// entry changes only to a content both sides had); the model has the
/// previous snapshot's `synced` for it.
fn i3(w: &Witness, f: &StepFacts<'_>, on_disk: &BTreeSet<Hash>, out: &mut Vec<Found>) {
    // The synced tree as it stood before the step: Hearth's path of each
    // entry to the content last agreed on.
    let synced: BTreeMap<String, Hash> = f
        .before_obs
        .nodes
        .iter()
        .filter_map(|n| {
            let path = n.remote_path.as_ref()?.join("/");
            let hash = n.synced.as_ref()?.hash?;
            Some((path, hash))
        })
        .collect();
    for l in f.requests {
        if !matches!(l.outcome, Outcome::Done | Outcome::AnswerLost) {
            continue;
        }
        for (path, old) in &l.removed {
            // A write that leaves the content as it was removes nothing.
            if l.content == Some(*old) {
                continue;
            }
            if synced.get(path) != Some(old) {
                out.push(found(
                    "I3",
                    Some(path.clone()),
                    format!(
                        "{} removed content {old} from Hearth, which is not this device's synced content for that entry ({})",
                        l.name,
                        synced
                            .get(path)
                            .map_or("it has none".to_owned(), |h| format!("that is {h}"))
                    ),
                ));
            }
        }
        // A content that left Hearth for good by this device's write (no
        // trash, no versions there) must still be on the device, unless
        // the person removed or replaced it there (R12; contract 17, I1).
        for gone in &l.left_for_good {
            if !on_disk.contains(gone)
                && !f.hearth.contains(gone)
                && !w.person_removed.contains(gone)
            {
                out.push(found(
                    "I1",
                    l.path.clone(),
                    format!(
                        "{} removed content {gone} from Hearth for good and the device does not hold it",
                        l.name
                    ),
                ));
            }
        }
    }
}

/// R27's second rule: the synced tree's content for an entry changes only
/// to a content that the device's file and Hearth's entry both had (a
/// verified download, an answered upload, an adoption of equal hashes).
/// Judged from the world: a node whose synced content became `h` in this
/// step must have `h` on the device's disk (before or after the step) and
/// on Hearth. An engine that takes the synced content from the feed
/// without a download fails here, before its first write over a version
/// it never received (the first rule, `i3`, would catch only that write).
fn i3_synced_moves_only_to_agreed_content(
    obs: &Observation,
    f: &StepFacts<'_>,
    out: &mut Vec<Found>,
) {
    let before: BTreeMap<u64, Option<Hash>> = f
        .before_obs
        .nodes
        .iter()
        .map(|n| (n.node.0, n.synced.as_ref().and_then(|s| s.hash)))
        .collect();
    for n in &obs.nodes {
        let Some(s) = &n.synced else { continue };
        let Some(h) = s.hash else { continue };
        if s.kind != Kind::File || before.get(&n.node.0) == Some(&Some(h)) {
            continue;
        }
        let on_device = f.before.iter().chain(f.after).any(|x| x.hash == h);
        if !on_device || !f.hearth.contains(&h) {
            out.push(found(
                "I3",
                n.local_path.as_ref().map(LocalPath::display),
                format!(
                    "the synced content became {h}, which {} (R27: only a content both sides had)",
                    if on_device {
                        "Hearth does not hold"
                    } else {
                        "the device's disk never held"
                    }
                ),
            ));
        }
    }
}

/// I5: a file the engine records as synced, and that has not changed on
/// disk since it recorded it, holds the recorded content.
fn i5(obs: &Observation, f: &StepFacts<'_>, out: &mut Vec<Found>) {
    let by_path: BTreeMap<&LocalPath, &DiskFile> = f.after.iter().map(|x| (&x.path, x)).collect();
    for n in &obs.nodes {
        let (Some(l), Some(s), Some(p)) = (&n.local, &n.synced, &n.local_path) else {
            continue;
        };
        if l.kind != Kind::File || l.hash.is_none() || l.hash != s.hash {
            continue;
        }
        let Some(x) = by_path.get(p) else { continue };
        // "Not changed since": identity, size and both times. The change
        // time is the one no program can set, so a save that keeps size
        // and modification time (plan 7.3, "equal across a content
        // change") still shows, and such a file is the person's new
        // content, not an unverified one.
        let unchanged = x.file_id == l.file_id
            && x.size == l.size
            && x.mtime_ns == l.mtime_ns
            && f.disk.ctime(p) == Some(l.ctime_ns);
        if unchanged && Some(x.hash) != l.hash {
            out.push(found(
                "I5",
                Some(p.display()),
                format!(
                    "recorded as synced with {:?}, unchanged since, but holds {}",
                    l.hash, x.hash
                ),
            ));
        }
    }
}

/// I6 from the requests themselves: while the sync root is missing or
/// replaced, no delete is sent to Hearth, whether or not it is still "in
/// flight" when the step ends (plan 3.11: "nothing is deleted anywhere").
fn i6(f: &StepFacts<'_>, out: &mut Vec<Found>) {
    if f.root_before == RootState::Present {
        return;
    }
    for l in f.requests {
        if matches!(
            l.write,
            Some(WriteFacts::DeleteFile | WriteFacts::DeleteFolder)
        ) {
            out.push(found(
                "I6",
                l.path.clone(),
                format!(
                    "{} sent while the sync root was {:?}",
                    l.name, f.root_before
                ),
            ));
        }
    }
}

// ----- a paused engine -----------------------------------------------------------

/// A paused engine does nothing: no request, no change on disk, and it
/// stays paused (plan 3.11; contract 14.1, "change nothing on disk").
/// `requests` and the two lists of files are those of a step taken while
/// it was paused.
#[must_use]
pub fn paused_step(
    still_paused: bool,
    requests: &[Logged],
    before: &[DiskFile],
    after: &[DiskFile],
) -> Vec<Found> {
    let mut out = Vec::new();
    if !still_paused {
        out.push(found(
            "pause",
            None,
            "a paused engine went on without being told to".into(),
        ));
    }
    for l in requests {
        out.push(found(
            "pause",
            l.path.clone(),
            format!("request {} made while paused", l.name),
        ));
    }
    if before != after {
        out.push(found(
            "pause",
            None,
            format!("disk changed while paused: {}", disk_change(before, after)),
        ));
    }
    out
}

/// A mass-change pause must name something over the thresholds (R1: more
/// than 50 files and more than a quarter). The numbers are the engine's
/// own; the model counts them independently.
#[must_use]
pub fn pause_is_due(p: &PauseReason, cfg: &Config) -> Vec<Found> {
    let PauseReason::MassChange(v) = p else {
        return Vec::new();
    };
    let over = v.items.iter().any(|i| {
        i.count > cfg.mass_change_count
            && i.count.saturating_mul(1000) > i.total.saturating_mul(cfg.mass_change_per_mille)
    });
    if over {
        Vec::new()
    } else {
        vec![found(
            "pause",
            None,
            format!(
                "paused for a mass change with nothing over the thresholds: {:?}",
                v.items
            ),
        )]
    }
}

// ----- quiet ---------------------------------------------------------------------

/// I7's second half, for steps taken at a settled point, also after the
/// host reported that the network changed and nothing else did: no
/// request but the wait, nothing changed on disk.
#[must_use]
pub fn quiet(requests: &[Logged], before: &[DiskFile], after: &[DiskFile]) -> Vec<Found> {
    let mut out = Vec::new();
    // R25: a settled device sends the wait, again each time one ends
    // (and `ack`, the token's rotation and the slow timer's retry of an
    // item listed as waiting, none of which goes through `Remote` in a
    // run short of that timer). A read of the feed, a listing, the mounts
    // or hello there is against I7, also after a network change.
    for l in requests.iter().filter(|l| l.name != "wait") {
        out.push(found(
            "I7",
            l.path.clone(),
            format!("request {} at a settled point", l.name),
        ));
    }
    if before != after {
        out.push(found(
            "I7",
            None,
            format!(
                "disk changed at a settled point: {}",
                disk_change(before, after)
            ),
        ));
    }
    out
}

// ----- a settled point -------------------------------------------------------------

/// What a settled device shows.
pub struct SettledFacts<'a> {
    /// The device's disk.
    pub disk: &'a SimDisk,
    /// The engine's observation.
    pub obs: &'a Observation,
    /// The engine's settings (the ignore rules, R16).
    pub cfg: &'a Config,
    /// Hearth.
    pub hearth: &'a Hearth,
}

/// Judges a settled device: I2's bound, I8, I9 and I10 as the world
/// shows them.
pub fn settled(w: &mut Witness, f: &SettledFacts<'_>) -> Vec<Found> {
    let mut out = Vec::new();
    let files = f.disk.files();
    let hearth_hashes = f.hearth.all_hashes();
    // I2's bound (R24 (c) and (e)): at a settled point a content that
    // was not recorded as synced and was taken from every real name is at
    // a real name again (its conflict copy's), or on Hearth (the copy was
    // uploaded and a person removed it since), or a person removed it
    // here. The double fault's leftover may stay in `held/` if it is
    // listed `recovered`.
    let real: BTreeSet<Hash> = files
        .iter()
        .filter(|x| !engine_path(&x.path))
        .map(|x| x.hash)
        .collect();
    let held: BTreeSet<Hash> = files
        .iter()
        .filter(|x| in_held(&x.path))
        .map(|x| x.hash)
        .collect();
    let recovered = f
        .obs
        .problems
        .iter()
        .any(|p| p.kind == ProblemKind::Recovered);
    for (h, tick) in std::mem::take(&mut w.window) {
        let double_fault = w.lost_after_crash && held.contains(&h) && recovered;
        if !real.contains(&h)
            && !hearth_hashes.contains(&h)
            && !w.person_removed.contains(&h)
            && !double_fault
        {
            out.push(found(
                "I2",
                None,
                format!(
                    "content {h}, not recorded as synced and taken from its name at step {tick}, is at no real name at the settled point"
                ),
            ));
        }
    }
    let tree = f.hearth.person_tree();
    let (untrue, excused) = listings(w, f, &tree);
    out.extend(untrue);
    out.extend(i8_trees_equal(f, &tree, &excused));
    out.extend(i9_conflict_copies(&tree));
    w.settled();
    out
}

/// A path's comparison form on a volume: NFC, then the volume's key.
fn key(kind: VolumeKind, path: &str) -> String {
    path.split('/')
        .map(|c| {
            let nfc: String = c.nfc().collect();
            String::from_utf8_lossy(&kind.key(nfc.as_bytes())).into_owned()
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Whether `path` is `base` or below it.
fn within(path: &str, base: &str) -> bool {
    path == base
        || path
            .strip_prefix(base)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn covered(excused: &BTreeSet<String>, k: &str) -> bool {
    excused.iter().any(|e| within(k, e))
}

fn parent_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(a, _)| a)
}

fn name_of(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, b)| b)
}

/// What a device's disk shows a person, by path (text): folders as
/// `None`, files with their content. Names that are not UTF-8 are left
/// out (they cannot sync; the engine lists them).
#[must_use]
pub fn person_view(disk: &SimDisk) -> BTreeMap<String, Option<Hash>> {
    let mut out = BTreeMap::new();
    for f in disk.files() {
        if engine_path(&f.path) {
            continue;
        }
        if let Some(p) = utf8_path(&f.path) {
            out.insert(p, Some(f.hash));
        }
    }
    for p in disk.folders() {
        if engine_path(&p) {
            continue;
        }
        if let Some(s) = utf8_path(&p) {
            out.insert(s, None);
        }
    }
    out
}

fn utf8_path(p: &LocalPath) -> Option<String> {
    let parts: Option<Vec<&str>> = p.0.iter().map(|n| n.as_str()).collect();
    Some(parts?.join("/"))
}

/// What the comparison of trees leaves out, and how names map.
#[derive(Default)]
struct Excused {
    /// Paths (comparison keys) left out with everything below them.
    paths: BTreeSet<String>,
    /// Hearth's path prefix to the device's, for items kept under an old
    /// name (R10).
    renamed: Vec<(String, String)>,
}

/// The two paths of a listed node: on the device and on Hearth.
fn node_paths(node: Option<&NodeView>) -> (Option<String>, Option<String>) {
    match node {
        Some(n) => (
            n.local_path.as_ref().map(LocalPath::display),
            n.remote_path.as_ref().map(|r| r.join("/")),
        ),
        None => (None, None),
    }
}

/// I10, "listed with the reason": every listing is checked against the
/// world. A true one excuses its path from the comparison of trees; an
/// untrue one is a finding and excuses nothing.
fn listings(
    w: &Witness,
    f: &SettledFacts<'_>,
    tree: &BTreeMap<String, Option<(Hash, i64)>>,
) -> (Vec<Found>, Excused) {
    let kind = f.disk.kind();
    let local = person_view(f.disk);
    let mut out = Vec::new();
    let mut ex = Excused::default();
    for p in &f.obs.problems {
        let node = p.node.and_then(|n| f.obs.node(n));
        let (l, r) = node_paths(node);
        if let Some(why) = listing_untrue(p, node, w, f, tree, &local) {
            out.push(found(
                "I10",
                Some(p.path.clone()),
                format!("listed {:?}, which is not so: {why}", p.kind),
            ));
            continue;
        }
        match (p.kind, &l, &r) {
            // R10: only the name stays behind; the item and what is below
            // it are compared under the device's name.
            (ProblemKind::NameNotHoldable, Some(l), Some(r)) if l != r => {
                ex.renamed.push((key(kind, r), key(kind, l)));
            }
            // A problem that passes on its own excuses nothing at a
            // settled point (docs/model-needs.md, `transient`).
            (ProblemKind::HashMismatch | ProblemKind::StillChanging, _, _) => {}
            // I10: left where it is on the side that has it, listed.
            _ => {
                ex.paths.insert(key(kind, &p.path));
                ex.paths.extend(l.iter().map(|l| key(kind, l)));
                ex.paths.extend(r.iter().map(|r| key(kind, r)));
            }
        }
    }
    (out, ex)
}

/// Why a listing is not true, or none when the world agrees with it.
fn listing_untrue(
    p: &ProblemView,
    node: Option<&NodeView>,
    w: &Witness,
    f: &SettledFacts<'_>,
    tree: &BTreeMap<String, Option<(Hash, i64)>>,
    local: &BTreeMap<String, Option<Hash>>,
) -> Option<String> {
    let kind = f.disk.kind();
    let (l, r) = node_paths(node);
    let any_path = l.clone().or_else(|| r.clone()).unwrap_or_else(|| p.path.clone());
    let remote_name = r.as_deref().map_or_else(|| name_of(&p.path), name_of);
    let local_name = l.as_deref().map_or_else(|| name_of(&p.path), name_of);
    let refusal_seen = |want: &[Refusal]| {
        [Some(&p.path), l.as_ref(), r.as_ref()]
            .into_iter()
            .flatten()
            .any(|path| f.hearth.refusal_stood(path, want))
    };
    let untrue = |ok: bool, why: &str| (!ok).then(|| why.to_owned());
    match p.kind {
        ProblemKind::NameNotHoldable => untrue(
            !kind.holds(remote_name.as_bytes()) || engine_name(kind, remote_name),
            "this volume can hold the name, and it is not one of the engine's own",
        ),
        ProblemKind::NameRefused => {
            let nfc: String = local_name.nfc().collect();
            untrue(name_refusal(&nfc).is_some(), "Hearth takes this name")
        }
        // R4: true when another item in the same folder, on this device or
        // on Hearth, has the same name under this volume's rules or under
        // Hearth's.
        ProblemKind::NameClash => {
            let mine = name_of(&any_path);
            let mut folders: BTreeSet<&str> = BTreeSet::new();
            folders.extend(l.as_deref().map(parent_of));
            folders.extend(r.as_deref().map(parent_of));
            if folders.is_empty() {
                folders.insert(parent_of(&p.path));
            }
            let clash = local
                .keys()
                .map(String::as_str)
                .chain(tree.keys().map(String::as_str))
                .filter(|other| folders.iter().any(|d| key(kind, parent_of(other)) == key(kind, d)))
                .map(name_of)
                .any(|other| other != mine && key(kind, other) == key(kind, mine));
            untrue(clash, "no other item in its folder has that name here or on Hearth")
        }
        ProblemKind::ReadOnly => {
            let full = node
                .and_then(|n| f.hearth.mount(&n.mount.0))
                .is_some_and(|m| m.perms & 14 == 14);
            untrue(!full, "the mount gives every right")
        }
        ProblemKind::Locked => untrue(refusal_seen(&[Refusal::Locked]), "nothing is locked there"),
        ProblemKind::Quota => untrue(
            refusal_seen(&[Refusal::Quota]) || f.hearth.quota.is_some(),
            "no quota stands in the way",
        ),
        ProblemKind::Infected => untrue(
            refusal_seen(&[Refusal::Infected]),
            "the scanner refused nothing there",
        ),
        // "Hearth refused for another reason", or the device's own system
        // refused access.
        ProblemKind::Refused => {
            let blocked = [Some(&p.path), l.as_ref(), r.as_ref()]
                .into_iter()
                .flatten()
                .any(|path| w.blocked.iter().any(|b| within(path, b)));
            untrue(
                blocked || refusal_seen(&[Refusal::Locked, Refusal::Quota, Refusal::Infected]),
                "neither Hearth nor the device refused anything there",
            )
        }
        ProblemKind::HashMismatch | ProblemKind::StillChanging => untrue(
            w.altered,
            "no bytes were altered and no file changed while it was read",
        ),
        ProblemKind::Symlink => untrue(
            l.as_deref().or(Some(p.path.as_str())).is_some_and(|x| f.disk.is_symlink_text(x)),
            "no symbolic link is there",
        ),
        ProblemKind::MountRootMissing => untrue(
            !local.contains_key(&any_path) && tree.contains_key(&any_path),
            "the mount's folder is on the disk, or the mount is not on Hearth",
        ),
        // R6: a mount that left; its folder stays and is listed once.
        ProblemKind::MountGone => untrue(
            !f.hearth.is_mount_path(&any_path),
            "that mount is present on Hearth",
        ),
        ProblemKind::KeptForIgnored => {
            let (ignore, _) = IgnoreRules::new(&f.cfg.ignore);
            let holds_ignored = local.iter().any(|(path, h)| {
                within(path, &any_path)
                    && path != &any_path
                    && ignore.is_ignored(&path.split('/').collect::<Vec<_>>(), h.is_none())
            });
            untrue(holds_ignored, "no ignored item is in that folder")
        }
        ProblemKind::Recovered => untrue(
            w.restarted,
            "the process never died and the database was never lost",
        ),
        // No scenario makes a special file, an end-to-end folder or a
        // choice not to sync; `Stuck` is by its own definition a fault of
        // the engine ("found no way forward"), never a reason the plan
        // gives a person.
        ProblemKind::Special
        | ProblemKind::E2eeUnsupported
        | ProblemKind::NotSelected
        | ProblemKind::Stuck => Some("nothing in this world gives that reason".to_owned()),
    }
}

/// R14: `.hearthsync` and any `*.hearthtmp`, compared as the volume
/// compares names.
fn engine_name(kind: VolumeKind, name: &str) -> bool {
    let k = kind.key(name.as_bytes());
    k == kind.key(ENGINE_DIR.as_bytes()) || k.ends_with(&kind.key(TEMP_SUFFIX.as_bytes()))
}

/// I8 as the world shows it: the device's synced folder, as a person
/// lists it, holds Hearth's tree: names equal in NFC as the volume
/// compares them, contents equal by hash. Left out: what a true listing
/// covers (I10), names the ignore rules match (R16), and nothing else. An
/// item Hearth renamed to a name this device cannot hold is compared
/// under its old name, with what is below it (R10).
fn i8_trees_equal(
    f: &SettledFacts<'_>,
    hearth: &BTreeMap<String, Option<(Hash, i64)>>,
    ex: &Excused,
) -> Vec<Found> {
    let kind = f.disk.kind();
    let (ignore, _) = IgnoreRules::new(&f.cfg.ignore);
    let ignored = |path: &str, dir: bool| {
        let parts: Vec<&str> = path.split('/').collect();
        ignore.is_ignored(&parts, dir)
    };
    let local: BTreeMap<String, (String, Option<Hash>)> = person_view(f.disk)
        .into_iter()
        .map(|(p, h)| (key(kind, &p), (p, h)))
        .collect();
    let map_renamed = |k: String| {
        for (r, l) in &ex.renamed {
            if k == *r {
                return l.clone();
            }
            if let Some(rest) = k.strip_prefix(&format!("{r}/")) {
                return format!("{l}/{rest}");
            }
        }
        k
    };
    let remote: BTreeMap<String, (String, Option<Hash>)> = hearth
        .iter()
        .map(|(p, v)| (map_renamed(key(kind, p)), (p.clone(), v.map(|x| x.0))))
        .collect();
    let mut out = Vec::new();
    for (k, (p, h)) in &remote {
        if covered(&ex.paths, k) || ignored(p, h.is_none()) {
            continue;
        }
        match local.get(k) {
            None => out.push(found(
                "I8",
                Some(p.clone()),
                "on Hearth, not on the device".into(),
            )),
            Some((_, lh)) if lh != h => out.push(found(
                "I8",
                Some(p.clone()),
                format!(
                    "differs: Hearth {}, device {}",
                    h.map_or("a folder".into(), |x| x.hex()),
                    lh.map_or("a folder".into(), |x| x.hex())
                ),
            )),
            Some(_) => {}
        }
    }
    for (k, (p, h)) in &local {
        if covered(&ex.paths, k) || ignored(p, h.is_none()) || remote.contains_key(k) {
            continue;
        }
        out.push(found(
            "I8",
            Some(p.clone()),
            "on the device, not on Hearth".into(),
        ));
    }
    out
}

/// The marker every conflict copy's name carries (plan 3.5.1:
/// `<stem> (conflict <device>, <time>)<.ext>`), written here from the
/// plan, not taken from the engine.
const CONFLICT_MARK: &str = " (conflict ";

/// The name a conflict copy was made beside, if `name` is a copy's:
/// the stem before the marker and the extension after the closing
/// bracket.
fn conflict_base(name: &str) -> Option<String> {
    let (stem, rest) = name.split_once(CONFLICT_MARK)?;
    let (_, ext) = rest.split_once(')')?;
    Some(format!("{stem}{ext}"))
}

/// I9 as Hearth's tree shows it at a settled point: no conflict copy of
/// a conflict copy, no losing version copied twice, and no copy of a
/// content equal to the file it was made beside.
fn i9_conflict_copies(tree: &BTreeMap<String, Option<(Hash, i64)>>) -> Vec<Found> {
    let mut out = Vec::new();
    let mut seen: BTreeMap<(String, Hash), String> = BTreeMap::new();
    for (path, v) in tree {
        let Some((hash, _)) = v else { continue };
        let name = name_of(path);
        let Some(base) = conflict_base(name) else {
            continue;
        };
        if name.matches(CONFLICT_MARK).count() > 1 {
            out.push(found(
                "I9",
                Some(path.clone()),
                "a conflict copy of a conflict copy".into(),
            ));
        }
        let base_path = if parent_of(path).is_empty() {
            base.clone()
        } else {
            format!("{}/{base}", parent_of(path))
        };
        if tree.get(&base_path).and_then(|x| x.map(|y| y.0)) == Some(*hash) {
            out.push(found(
                "I9",
                Some(path.clone()),
                format!("a conflict copy with the same content as {base_path:?}"),
            ));
        }
        if let Some(first) = seen.insert((base_path, *hash), path.clone()) {
            out.push(found(
                "I9",
                Some(path.clone()),
                format!("the same losing version copied twice (also {first:?})"),
            ));
        }
    }
    out
}

/// A line saying what changed between two lists of files.
#[must_use]
pub fn disk_change(before: &[DiskFile], after: &[DiskFile]) -> String {
    let b: BTreeMap<String, Hash> = before.iter().map(|f| (f.path.display(), f.hash)).collect();
    let a: BTreeMap<String, Hash> = after.iter().map(|f| (f.path.display(), f.hash)).collect();
    let mut parts = Vec::new();
    for (p, h) in &a {
        match b.get(p) {
            None => parts.push(format!("+{p}")),
            Some(x) if x != h => parts.push(format!("~{p}")),
            _ => {}
        }
    }
    for p in b.keys() {
        if !a.contains_key(p) {
            parts.push(format!("-{p}"));
        }
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(items: &[(&str, &[u8])]) -> BTreeMap<String, Option<(Hash, i64)>> {
        items
            .iter()
            .map(|(p, b)| ((*p).to_owned(), Some((Hash::of(b), 0))))
            .collect()
    }

    #[test]
    fn conflict_copies_are_judged_from_names_and_contents() {
        let copy = "d/Budget (conflict Lap, 2026-11-24 14.03.22).xlsx";
        assert_eq!(conflict_base(name_of(copy)).as_deref(), Some("Budget.xlsx"));
        assert_eq!(conflict_base("plain.txt"), None);
        // One copy of a different content beside its file: fine.
        assert!(i9_conflict_copies(&tree(&[("d/Budget.xlsx", b"new"), (copy, b"old")])).is_empty());
        // Equal content: a copy that should never have been made.
        let equal = i9_conflict_copies(&tree(&[("d/Budget.xlsx", b"same"), (copy, b"same")]));
        assert_eq!(equal.len(), 1);
        assert_eq!(equal[0].guarantee, "I9");
        // The same losing version twice.
        let twice = "d/Budget (conflict Lap, 2026-11-24 14.03.22 2).xlsx";
        assert_eq!(
            i9_conflict_copies(&tree(&[("d/Budget.xlsx", b"new"), (copy, b"old"), (twice, b"old")]))
                .len(),
            1
        );
        // A copy of a copy.
        let nested = "d/Budget (conflict Lap, 2026-11-24 14.03.22) (conflict Desk, 2026-11-24 15.00.00).xlsx";
        assert_eq!(i9_conflict_copies(&tree(&[(nested, b"x")])).len(), 1);
    }

    #[test]
    fn paths_cover_what_is_below_them_and_nothing_beside() {
        assert!(within("a/b", "a"));
        assert!(within("a", "a"));
        assert!(!within("ab", "a"));
        assert_eq!(parent_of("a/b/c"), "a/b");
        assert_eq!(parent_of("c"), "");
        assert_eq!(name_of("a/b/c"), "c");
    }

    use std::cell::Cell;
    use std::rc::Rc;

    use hearth_sync_core::fs::Fs;
    use hearth_sync_core::ids::{FileId, MountId, NodeId};
    use hearth_sync_core::observe::{Phase, SyncedView};

    use crate::clock::{SimClock, WorldTime};

    fn disk() -> SimDisk {
        let clock = Rc::new(SimClock::new(WorldTime::new(), 0));
        SimDisk::new(VolumeKind::Ext4, 9, clock, Rc::new(Cell::new(false)))
    }

    fn p(s: &str) -> LocalPath {
        LocalPath::from_strs(&s.split('/').collect::<Vec<_>>())
    }

    /// An observation whose synced tree holds these (Hearth path, content).
    fn obs(synced: &[(&str, &[u8])]) -> Observation {
        let nodes = (1u64..)
            .zip(synced)
            .map(|(i, (path, bytes))| NodeView {
                node: NodeId(i),
                mount: MountId("home".into()),
                remote: None,
                local: None,
                synced: Some(SyncedView {
                    parent: None,
                    name: name_of(path).to_owned(),
                    kind: Kind::File,
                    size: bytes.len() as u64,
                    hash: Some(Hash::of(bytes)),
                    remote_etag: None,
                    local_file_id: FileId { volume: 9, id: 0 },
                }),
                local_path: None,
                remote_path: Some(path.split('/').map(str::to_owned).collect()),
                problem: None,
                excluded: false,
            })
            .collect();
        Observation {
            phase: Phase::Running,
            mounts: Vec::new(),
            nodes,
            ops: Vec::new(),
            problems: Vec::new(),
            held: Vec::new(),
            mass_change: None,
            absent_roots: Vec::new(),
            ignored: 0,
        }
    }

    fn request(name: &'static str, write: WriteFacts, path: &str, removed: &[u8]) -> Logged {
        Logged {
            n: 1,
            name,
            path: Some(path.to_owned()),
            content: None,
            write: Some(write),
            condition: None,
            before: Some(Hash::of(removed)),
            removed: vec![(path.to_owned(), Hash::of(removed))],
            left_for_good: Vec::new(),
            outcome: Outcome::Done,
        }
    }

    /// Judges a step between two states of one disk, with these requests.
    fn judged(
        w: &mut Witness,
        d: &SimDisk,
        before: &[DiskFile],
        before_obs: &Observation,
        requests: &[Logged],
        root_before: RootState,
        hearth: &[&[u8]],
    ) -> Vec<Found> {
        let after = d.files();
        let saved: BTreeSet<Hash> = before
            .iter()
            .chain(&after)
            .map(|f| f.hash)
            .chain(hearth.iter().map(|b| Hash::of(b)))
            .collect();
        let hearth: BTreeSet<Hash> = hearth.iter().map(|b| Hash::of(b)).collect();
        step(
            w,
            &StepFacts {
                before,
                after: &after,
                before_obs,
                after_obs: None,
                disk: d,
                root_before,
                saved: &saved,
                hearth: &hearth,
                requests,
                replaced_meanwhile: &BTreeSet::new(),
                tick: 7,
            },
        )
    }

    fn kinds(found: &[Found]) -> Vec<&'static str> {
        found.iter().map(|x| x.guarantee).collect()
    }

    #[test]
    fn saved_bytes_that_leave_the_device_must_be_on_hearth() {
        let mut d = disk();
        d.person_write(&p("a"), b"mine", 0).unwrap();
        let before = d.files();
        assert!(d.rogue_remove(&p("a")));
        // Recorded as synced and on Hearth: a remote delete carried out.
        let synced = obs(&[("a", b"mine")]);
        let mut w = Witness::default();
        assert!(judged(&mut w, &d, &before, &synced, &[], RootState::Present, &[b"mine"]).is_empty());
        // On Hearth no more: I1, whatever the engine recorded (R12: no
        // exception for a holding-area entry either).
        assert_eq!(
            kinds(&judged(&mut w, &d, &before, &synced, &[], RootState::Present, &[])),
            ["I1"]
        );
        // Never recorded as synced: I2 as well.
        assert_eq!(
            kinds(&judged(&mut w, &d, &before, &obs(&[]), &[], RootState::Present, &[])),
            ["I1", "I2"]
        );
    }

    /// R24: the replaced, unsynced file may wait under a temporary name,
    /// never in `held/`, and not past a settled point.
    #[test]
    fn the_swap_window_is_allowed_in_the_temporary_places_only() {
        let setup = || {
            let mut d = disk();
            d.mkdir(&p(".hearthsync")).unwrap();
            d.mkdir(&p(".hearthsync/tmp")).unwrap();
            d.mkdir(&p(".hearthsync/held")).unwrap();
            d.person_write(&p("a"), b"unsynced edit", 0).unwrap();
            d
        };
        let mut d = setup();
        let before = d.files();
        d.rename_noreplace(&p("a"), &p(".hearthsync/tmp/op1")).unwrap();
        let mut w = Witness::default();
        assert!(judged(&mut w, &d, &before, &obs(&[]), &[], RootState::Present, &[]).is_empty());
        assert_eq!(w.window.len(), 1, "remembered for the settled point");
        let mut d = setup();
        let before = d.files();
        d.rename_noreplace(&p("a"), &p(".hearthsync/held/x")).unwrap();
        let mut w = Witness::default();
        assert_eq!(
            kinds(&judged(&mut w, &d, &before, &obs(&[]), &[], RootState::Present, &[])),
            ["I2"]
        );
        // R24 (e): after a crash and a lost database it may be in held/.
        let mut w = Witness::default();
        w.restarted(false);
        w.restarted(true);
        assert!(judged(&mut w, &d, &before, &obs(&[]), &[], RootState::Present, &[]).is_empty());
    }

    /// A download just begun is no held copy of the empty file (finding
    /// 17a of the review), and a file the engine made for itself is no
    /// saved content of the device.
    #[test]
    fn a_download_in_progress_is_not_saved_content() {
        let mut d = disk();
        d.mkdir(&p(".hearthsync")).unwrap();
        d.mkdir(&p(".hearthsync/tmp")).unwrap();
        d.create(&p(".hearthsync/tmp/op1")).unwrap();
        let before = d.files();
        assert!(!holds_saved_content(&d, &before[0]));
        d.write_at(&p(".hearthsync/tmp/op1"), 0, b"first bytes").unwrap();
        let mut w = Witness::default();
        // The empty content is "saved" somewhere in the run; the step
        // that writes into the temp file removes no copy of it.
        let found = judged(&mut w, &d, &before, &obs(&[]), &[], RootState::Present, &[]);
        assert!(found.is_empty(), "{found:?}");
        // An empty file that was a person's and was swapped out is held.
        d.person_write(&p("empty"), b"", 0).unwrap();
        d.rename_noreplace(&p("empty"), &p(".hearthsync/tmp/op2")).unwrap();
        let held = d.files();
        let f = held.iter().find(|f| f.path == p(".hearthsync/tmp/op2")).unwrap();
        assert!(holds_saved_content(&d, f));
    }

    /// R27: what a request removes from Hearth must be the device's
    /// synced content for that entry.
    #[test]
    fn a_version_the_device_never_agreed_on_may_not_be_removed() {
        let d = disk();
        let before = d.files();
        let mut w = Witness::default();
        let replace = [request("replace", WriteFacts::Replace, "f", b"theirs")];
        // The device's base for `f` is another content: a blind retry.
        let found = judged(&mut w, &d, &before, &obs(&[("f", b"base")]), &replace, RootState::Present, &[]);
        assert_eq!(kinds(&found), ["I3"]);
        assert_eq!(found[0].path.as_deref(), Some("f"));
        // It holds no base at all for it.
        assert_eq!(
            kinds(&judged(&mut w, &d, &before, &obs(&[]), &replace, RootState::Present, &[])),
            ["I3"]
        );
        // Its base is what Hearth held: the ordinary upload of an edit.
        assert!(
            judged(&mut w, &d, &before, &obs(&[("f", b"theirs")]), &replace, RootState::Present, &[])
                .is_empty()
        );
        // A folder's delete: every file in it (R21, part 3).
        let mut folder = request("delete-folder", WriteFacts::DeleteFolder, "d", b"known");
        folder.removed = vec![
            ("d/known".to_owned(), Hash::of(b"known")),
            ("d/unseen".to_owned(), Hash::of(b"unseen")),
        ];
        let found = judged(&mut w, &d, &before, &obs(&[("d/known", b"known")]), &[folder.clone()], RootState::Present, &[]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path.as_deref(), Some("d/unseen"));
        // A refused request removed nothing.
        folder.outcome = Outcome::Refused(412, "Precondition".into());
        assert!(judged(&mut w, &d, &before, &obs(&[]), &[folder], RootState::Present, &[]).is_empty());
    }

    #[test]
    fn what_leaves_hearth_for_good_must_be_on_the_device_or_the_persons_doing() {
        let mut d = disk();
        let before = d.files();
        let mut gone = request("delete-file", WriteFacts::DeleteFile, "f", b"only copy");
        gone.left_for_good = vec![Hash::of(b"only copy")];
        let base = obs(&[("f", b"only copy")]);
        let mut w = Witness::default();
        assert_eq!(
            kinds(&judged(&mut w, &d, &before, &base, &[gone.clone()], RootState::Present, &[])),
            ["I1"]
        );
        // The person deleted it on this device: theirs to lose.
        w.person_removed([Hash::of(b"only copy")]);
        assert!(judged(&mut w, &d, &before, &base, &[gone.clone()], RootState::Present, &[]).is_empty());
        // Or the device still holds it.
        let mut w = Witness::default();
        d.person_write(&p("kept"), b"only copy", 0).unwrap();
        assert!(judged(&mut w, &d, &d.files(), &base, &[gone], RootState::Present, &[]).is_empty());
    }

    /// Finding 9 of the review: I6 from the requests, not from what is
    /// still in flight when the step ends.
    #[test]
    fn no_delete_is_sent_while_the_root_is_not_there() {
        let d = disk();
        let before = d.files();
        let base = obs(&[("f", b"x")]);
        let delete = [request("delete-file", WriteFacts::DeleteFile, "f", b"x")];
        let mut w = Witness::default();
        for root in [RootState::Missing, RootState::Replaced, RootState::OtherVolume] {
            assert_eq!(kinds(&judged(&mut w, &d, &before, &base, &delete, root, &[b"x"])), ["I6"]);
        }
        assert!(judged(&mut w, &d, &before, &base, &delete, RootState::Present, &[b"x"]).is_empty());
    }

    #[test]
    fn a_settled_engine_sends_the_wait_and_nothing_else() {
        let wait = Logged {
            name: "wait",
            write: None,
            removed: Vec::new(),
            ..request("wait", WriteFacts::Mkdir, "", b"")
        };
        let read = Logged {
            name: "changes",
            ..wait.clone()
        };
        assert!(quiet(&[wait.clone()], &[], &[]).is_empty());
        assert_eq!(kinds(&quiet(&[wait, read], &[], &[])), ["I7"]);
    }

    #[test]
    fn a_paused_engine_that_does_anything_is_found() {
        assert!(paused_step(true, &[], &[], &[]).is_empty());
        assert_eq!(paused_step(false, &[], &[], &[]).len(), 1);
    }
}
