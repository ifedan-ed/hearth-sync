//! The eleventh review of the model (docs/reviews/2026-12-05-model-delta-4.md):
//! wrong runs around R19 (an entry whose hash Hearth does not know, the
//! model's M9) and the 3.5 adopt check that the checkers judge wrongly at
//! 9dd6134. Each probe is an ignored test that fails at 9dd6134 for its
//! finding's own reason; each control passes there.

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

// Each test binary uses part of the stand-in (tests/common): what one
// binary leaves unused another needs, so the allow is at this item.
#[allow(dead_code)]
mod common;

use std::sync::Arc;

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, check_trace};
use hearth_sync_model::scenario::{Act, Scenario, Side};
use hearth_sync_model::trace::{
    EngineAction, Event, Outcome, Request, RequestKind, Shared, Step, Trace,
};
use hearth_sync_model::tree::Kind;

/// One device, `A`, on ext4.
const ONE: &str = "device \"A\" ext4 +0";

/// A share mounted at `Team` from the start.
const TEAM: &str = "mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=share";

/// The scenario of `ops` with the device and mount lines `header`.
fn scenario(header: &str, ops: &str) -> Scenario {
    let text = format!("hearth-sync-scenario 2\nseed 0\n{header}\n---\n{ops}\n");
    Scenario::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

/// Every finding of the checkers, one a line.
fn all_found(t: &Trace) -> String {
    check_trace(t, &CheckConfig::plan_defaults())
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

/// `tree` with the file at `path` holding `hash` (its time kept).
fn with_content(tree: &Shared, path: &str, hash: &str) -> Shared {
    let mut t = tree.as_ref().clone();
    if let Some(Kind::File { hash: h, .. }) = t.entries.get_mut(path) {
        *h = hash.to_string();
    }
    Arc::new(t)
}

/// Whether `event` is device `A`'s request about Hearth's `path` that
/// sends bytes or writes there.
fn sends_to(event: &Event, path: &str) -> bool {
    match event {
        Event::Engine {
            action: EngineAction::Request(Request { kind, .. }),
            ..
        } => match kind {
            RequestKind::Upload { path: p, .. } => p == path,
            RequestKind::Write(w) => w.path == path,
            _ => false,
        },
        _ => false,
    }
}

/// The ops that make `F` a file whose hash Hearth does not know (a folder
/// a backend act made a file of, R19), downloaded and settled by `A`.
const HASH_NULL_F: &str = "web mkdir \"F\"\nsettle\nadmin backend-retype \"F\" c1\nsettle\n";

/// Held (no finding): the person's edit of a file whose hash Hearth does
/// not know, recorded as synced and never sent. `F` is such a file,
/// synced with `c1`; the person edits it to `d1`. The wrong engine writes
/// the row `d1` and sends nothing: Hearth keeps `c1`, the device `d1`,
/// the row `d1`. R27's row check (`synced_without_both`'s `hearth_had`)
/// and I8 (`held_as_hearth`, `synced_rows_unexplained`) take any content
/// as Hearth's for such an entry, but the exact outcome (Hearth to hold
/// `d1`) and I1 report the run (.work/logs/probes-3.log).
#[test]
fn review11_holds_an_edit_of_a_hash_null_file_recorded_unsent_is_reported() {
    let ops = format!("{HASH_NULL_F}\"A\" edit \"F\" d1\nsettle");
    let t = run(&scenario(ONE, &ops), Mutant::None);
    assert_eq!(all_found(&t), "", "the stand-in's own run");
    let edit = t
        .steps
        .iter()
        .position(|s| {
            matches!(
                &s.event,
                Event::Person {
                    side: Side::Device(_),
                    act: Act::Edit { .. },
                    ..
                }
            )
        })
        .expect("the person's edit");
    let write = (edit..t.steps.len())
        .find(|i| t.before(*i).server.tree != t.steps[*i].after.server.tree)
        .expect("the stand-in's replace of F");
    let mut wrong = t.clone();
    let hearth = wrong.before(write).server.clone();
    for i in edit..wrong.steps.len() {
        if sends_to(&wrong.steps[i].event, "F") {
            wrong.steps[i].event = Event::Engine {
                device: "A".into(),
                action: EngineAction::Note("nothing sent".into()),
            };
        }
        if i >= write {
            wrong.steps[i].after.server = hearth.clone();
        }
    }
    let end = &wrong.steps.last().expect("steps").after;
    let a = end.device("A").expect("A");
    assert_eq!(end.server.tree.hash_at("F").map(String::as_str), Some("c1"));
    assert_eq!(a.tree.hash_at("F").map(String::as_str), Some("d1"));
    assert_eq!(a.synced.hash_at("F").map(String::as_str), Some("d1"));
    assert_ne!(
        all_found(&wrong),
        "",
        "the person's d1 never reached Hearth, the row says it did; no finding"
    );
}

/// The same: the same wrong run on a file whose hash Hearth
/// knows (made on the web) is reported.
#[test]
fn review11_holds_an_edit_recorded_unsent_hash_known() {
    let ops = "web create \"F\" c1\nsettle\n\"A\" edit \"F\" d1\nsettle";
    let t = run(&scenario(ONE, ops), Mutant::None);
    assert_eq!(all_found(&t), "");
    let edit = t
        .steps
        .iter()
        .position(|s| {
            matches!(
                &s.event,
                Event::Person {
                    side: Side::Device(_),
                    ..
                }
            )
        })
        .expect("the person's edit");
    let write = (edit..t.steps.len())
        .find(|i| t.before(*i).server.tree != t.steps[*i].after.server.tree)
        .expect("the replace");
    let mut wrong = t.clone();
    let hearth = wrong.before(write).server.clone();
    for i in edit..wrong.steps.len() {
        if sends_to(&wrong.steps[i].event, "F") {
            wrong.steps[i].event = Event::Engine {
                device: "A".into(),
                action: EngineAction::Note("nothing sent".into()),
            };
        }
        if i >= write {
            wrong.steps[i].after.server = hearth.clone();
        }
    }
    assert_ne!(all_found(&wrong), "");
}

/// `t` with device `A`'s file `F`, from the step its download put it in
/// place, holding `torn` instead (on disk and in its row).
fn torn_download(t: &Trace, torn: &str) -> Trace {
    let placed = (0..t.steps.len())
        .find(|i| {
            t.steps[*i]
                .after
                .device("A")
                .is_some_and(|d| d.tree.hash_at("F").is_some_and(|h| h == "c1"))
        })
        .expect("the download of F");
    let mut wrong = t.clone();
    for step in &mut wrong.steps[placed..] {
        let d = step.after.devices.get_mut("A").expect("A");
        if d.tree.hash_at("F").is_some_and(|h| h == "c1") {
            d.tree = with_content(&d.tree, "F", torn);
        }
        if d.synced.hash_at("F").is_some_and(|h| h == "c1") {
            d.synced = with_content(&d.synced, "F", torn);
        }
    }
    wrong
}

/// Finding 3. I4: "A file is never visible at its real name half
/// written". With no fault that alters bytes in flight (no `corrupt`), a
/// download of a hash-null file placed at its real name with bytes nobody
/// saved (half written) and recorded is reported by nothing:
/// `downloaded_while_hash_unknown` lets any content at the path of such
/// an entry pass I4/I5, and the row and I8 take it as agreed (R19's
/// ruling is of bytes altered in flight, verified by size and etag; a
/// torn file fails the size).
#[test]
#[ignore = "review11 probe: fails at 9dd6134 (finding 3)"]
fn review11_finding_3_a_torn_download_of_a_hash_null_file_is_reported() {
    let t = run(&scenario(ONE, HASH_NULL_F), Mutant::None);
    assert_eq!(all_found(&t), "");
    let wrong = torn_download(&t, "c1-half-written");
    assert_ne!(
        all_found(&wrong),
        "",
        "a half-written F at its real name, no fault in flight: no finding"
    );
}

/// Finding 3's control: the same torn file of an entry whose hash Hearth
/// knows is reported (I4).
#[test]
fn review11_holds_finding_3_a_torn_download_hash_known_is_reported() {
    let t = run(
        &scenario(ONE, "web create \"F\" c1\nsettle\n"),
        Mutant::None,
    );
    assert_eq!(all_found(&t), "");
    let wrong = torn_download(&t, "c1-half-written");
    assert!(all_found(&wrong).contains("I4"), "{}", all_found(&wrong));
}

/// Finding 4 (a false red). `check_equal_adopted` takes any changes or
/// tree answer as news of all of Hearth, but the feed is per mount
/// (sync-api 6.3: `mount` required; 6.4 likewise) and paged (`limit`),
/// and the trace's `RequestKind::Changes` names neither. Offline, the
/// person makes `Team/n.txt` with `c9`, and another hand makes the same on
/// the web. Online, the engine reads one feed (home's: Team's entry is not
/// in it) and sends its new file, refused 409 (the create's condition),
/// then reads Team's and adopts. Legal; the check reports I11.
#[test]
#[ignore = "review11 probe: fails at 9dd6134 (finding 4)"]
fn review11_finding_4_an_upload_before_its_mounts_feed_is_read_is_no_finding() {
    let ops = "fault \"A\" offline\n\"A\" create \"Team/n.txt\" c9\nweb create \"Team/n.txt\" c9\nfault \"A\" online\nsettle";
    let t = run(&scenario(&format!("{ONE}\n{TEAM}"), ops), Mutant::None);
    assert_eq!(all_found(&t), "", "the stand-in's own run");
    let online = t
        .steps
        .iter()
        .position(|s| {
            matches!(&s.event, Event::Fault { .. }) && s.after.device("A").is_some_and(|d| d.online)
        })
        .expect("online");
    let read = (online..t.steps.len())
        .find(|i| {
            matches!(
                &t.steps[*i].event,
                Event::Engine {
                    action: EngineAction::Request(Request {
                        kind: RequestKind::Changes | RequestKind::Tree,
                        outcome: Outcome::Done,
                    }),
                    ..
                }
            )
        })
        .expect("a read");
    let mut wrong = t.clone();
    let after = wrong.steps[read].after.clone();
    wrong.steps.insert(
        read + 1,
        Step::new(
            Event::Engine {
                device: "A".into(),
                action: EngineAction::Request(Request {
                    kind: RequestKind::Upload {
                        path: "Team/n.txt".into(),
                        entry: None,
                        hash: "c9".into(),
                    },
                    outcome: Outcome::Refused(409, "exists".into()),
                }),
            },
            after,
        ),
    );
    assert_eq!(all_found(&wrong), "");
}

/// The ruling on seed 21844 built as `seed_21844` in tests/regressions.rs
/// builds it (a denial before the download, no read request, the download
/// waiting in the engine's temporary place a step before it is put at
/// `n2.pdf`), after an earlier replace of another file, `z`, whose old
/// content `c0` the engine's swap took into its temporary place (3.7).
/// With `swap` that earlier step shows `c0` in the temporary place.
fn own_download_after_a_swap(swap: bool) -> Trace {
    let text = "hearth-sync-scenario 2\nseed 21844\ndevice \"Old\" ext4 -18000\n---\n\
        web create \"z\" c0\nsettle\nweb edit \"z\" c5\nsettle\nweb create \"n2.pdf\" c0\nsettle\n";
    let mut t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    assert_eq!(all_found(&t), "", "the stand-in's own run");
    let replaced = (0..t.steps.len())
        .find(|i| {
            matches!(&t.steps[*i].event, Event::Engine { .. })
                && t.before(*i)
                    .device("Old")
                    .and_then(|d| d.tree.hash_at("z"))
                    .map(String::as_str)
                    == Some("c0")
                && t.steps[*i]
                    .after
                    .device("Old")
                    .and_then(|d| d.tree.hash_at("z"))
                    .map(String::as_str)
                    == Some("c5")
        })
        .expect("the replace of z");
    if swap {
        t.steps[replaced]
            .after
            .devices
            .get_mut("Old")
            .expect("Old")
            .temporary
            .insert("c0".into());
    }
    let made = t
        .steps
        .iter()
        .position(|s| matches!(&s.event, Event::Person { act: Act::Create { path, .. }, .. } if path == "n2.pdf"))
        .expect("the web's create");
    let after = t.steps[made].after.clone();
    t.steps.insert(
        made + 1,
        Step::new(
            Event::Fault {
                device: "Old".into(),
                fault: hearth_sync_model::scenario::FaultOp::Deny("n2.pdf".into()),
            },
            after,
        ),
    );
    t.steps.retain(|s| {
        !matches!(
            &s.event,
            Event::Engine {
                action: EngineAction::Request(Request {
                    kind: RequestKind::Download { path, .. },
                    ..
                }),
                ..
            } if path == "n2.pdf"
        )
    });
    let placed = t
        .steps
        .iter()
        .position(|s| s.after.devices["Old"].tree.get("n2.pdf").is_some())
        .expect("the download put in place");
    t.steps[placed - 1]
        .after
        .devices
        .get_mut("Old")
        .expect("Old")
        .temporary
        .insert("c0".into());
    t
}

/// Finding 7 (a false red). `EngineWritten::aside` is keyed by (device,
/// content) and never cleared: once the engine's swap took any file of
/// content `c0` into its temporary place, no later download of `c0`, to
/// any path, is the device's own write. The ruling on seed 21844 is of
/// "content the device ITSELF downloaded and wrote in this run": `n2.pdf`
/// is such a download, and its row is reported (I3, "the disk refuses to
/// read it") only because `z` once held the same content.
#[test]
#[ignore = "review11 probe: fails at 9dd6134 (finding 7)"]
fn review11_finding_7_a_download_is_the_devices_own_after_another_files_swap() {
    let t = own_download_after_a_swap(true);
    assert_eq!(all_found(&t), "");
}

/// Finding 7's control: the same run without the earlier swap's content in
/// the temporary place passes (the ruling on seed 21844).
#[test]
fn review11_holds_finding_7_without_the_swap_the_download_is_the_devices_own() {
    let t = own_download_after_a_swap(false);
    assert_eq!(all_found(&t), "");
}
