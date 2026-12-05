// The probes of docs/reviews/2026-12-05-model-delta-3.md (3523fd6 to
// 0edef9f on model-fix): case (b)'s I3 allowance at a kept mount, one
// marker for a conflict copy, and the smaller rules. Run as
// crates/model/tests/review10_mounts.rs, which includes this file.
// `review10_mounts_show_*` print runs; `review10_mounts_finding_*` are
// ignored tests that fail on 0edef9f; `review10_mounts_holds_*` pass.

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, Guarantee, Violation, check_trace};
use hearth_sync_model::scenario::Scenario;
use hearth_sync_model::trace::{Event, Shared, Snapshot, Step, Trace};

fn parse(text: &str) -> Scenario {
    Scenario::parse(text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

fn found(t: &Trace) -> Vec<Violation> {
    check_trace(t, &CheckConfig::plan_defaults())
}

fn show(name: &str, t: &Trace) -> usize {
    let v = found(t);
    eprintln!("== {name}: {} violations", v.len());
    for x in &v {
        eprintln!("   {x}");
    }
    v.len()
}

fn state(s: &Snapshot) {
    eprintln!("   hearth: {:?}", s.server.tree.entries);
    for (n, d) in &s.devices {
        eprintln!("   {n}: {:?}", d.tree.entries);
        eprintln!("   {n} synced: {:?}", d.synced.entries);
        eprintln!("   {n} listed: {:?}", d.listed);
    }
}

fn events(t: &Trace) {
    for (i, s) in t.steps.iter().enumerate() {
        eprintln!("   {i}: {:?}", s.event);
    }
}

fn end(t: &Trace) -> &Snapshot {
    &t.steps.last().expect("a step").after
}

/// What a tree holds, without the times a person's clock gave.
fn content(t: &Shared) -> Vec<(String, Option<String>)> {
    t.entries
        .iter()
        .map(|(p, k)| (p.clone(), k.hash().cloned()))
        .collect()
}

/// The contiguous run of `device`'s person's acts in `t` (first, one past
/// the last).
fn acts_of(t: &Trace, device: &str) -> (usize, usize) {
    let is = |s: &Step| {
        matches!(&s.event, Event::Person { side: hearth_sync_model::scenario::Side::Device(d), .. } if d == device)
    };
    let from = t.steps.iter().position(is).expect("an act");
    let to = from + t.steps[from..].iter().take_while(|s| is(s)).count();
    assert!(
        t.steps[to..].iter().all(|s| !is(s)),
        "the acts are contiguous"
    );
    (from, to)
}

/// The stand-in's run of `base` (an engine that read the person's acts
/// so), told with the acts of `told` (what the person really did; both
/// leave the same disk): the run of an engine that misread `told` as
/// `base`.
fn retold(base: &Scenario, told: &Scenario, device: &str) -> Trace {
    let b = run(base, Mutant::None);
    let o = run(told, Mutant::None);
    let ((bf, bt), (of, ot)) = (acts_of(&b, device), acts_of(&o, device));
    let disk_end = b.steps[bt - 1].after.devices[device].tree.clone();
    assert_eq!(
        content(&disk_end),
        content(&o.steps[ot - 1].after.devices[device].tree),
        "both tellings leave the same disk"
    );
    let mut steps = b.steps[..bf].to_vec();
    for (j, s) in o.steps[of..ot].iter().enumerate() {
        let mut after = b.steps[bf - 1].after.clone();
        after.devices.get_mut(device).expect("the device").tree = if of + j + 1 == ot {
            disk_end.clone()
        } else {
            s.after.devices[device].tree.clone()
        };
        steps.push(Step::new(s.event.clone(), after));
    }
    steps.extend(b.steps[bt..].iter().cloned());
    Trace { steps, ..b }
}

/// Case (b) (the lead's ruling on seed 21045): `Team` synced on Desk;
/// offline its person makes their own folder `n5` with `n5/own`, does
/// `acts`, and Hearth moves `Team` onto `n5`: the share's folder is kept
/// at `Team`, the person's `n5` listed `mount_place_taken`.
fn case_b(acts: &str) -> Scenario {
    parse(&format!(
        "hearth-sync-scenario 2\nseed 82\ndevice \"Desk\" ext4 +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
         web mkdir \"d2\"\nweb create \"d2/n2\" c4\nweb create \"d2/keep\" c40\n\
         web create \"Team/t\" c41\nsettle\nfault \"Desk\" offline\n\
         \"Desk\" mkdir \"n5\"\n\"Desk\" create \"n5/own\" c14\n{acts}\
         admin mount-move \"Team\" \"n5\"\nfault \"Desk\" online\nsettle\n"
    ))
}

/// Whether some content of `hashes` is anywhere in Hearth's share `n5`
/// at the end, or among the versions its entries kept.
fn in_the_share(t: &Trace, hash: &str) -> bool {
    let s = end(t);
    s.server
        .tree
        .entries
        .iter()
        .any(|(p, k)| p.starts_with("n5/") && k.hash().is_some_and(|h| h == hash))
        || t.steps.iter().any(|st| {
            st.after
                .server
                .tree
                .entries
                .iter()
                .any(|(p, k)| p.starts_with("n5/") && k.hash().is_some_and(|h| h == hash))
        })
}

// ---- (4) case (b): a home file through the share's folder ----

/// The person moves the home file `d2/n2` into the share's folder, then
/// deletes it there and makes a new file of their own at that name. An
/// engine that reads it as "moved in and edited" sends the home entry
/// with its content `c4` into the share, then the new content over it.
const MOVED_IN_THEN_REPLACED_BASE: &str =
    "\"Desk\" rename \"d2/n2\" \"Team/n2\"\n\"Desk\" edit \"Team/n2\" c99\n";
const MOVED_IN_THEN_REPLACED: &str = "\"Desk\" rename \"d2/n2\" \"Team/n2\"\n\"Desk\" delete \"Team/n2\"\n\"Desk\" create \"Team/n2\" c99\n";

/// The person moves the home file `d2/n2` into the share's folder and
/// back out to home as `d2/z`, and makes a new file `Team/n2` of their
/// own. An engine that reads it as "moved in and edited; a new home file
/// d2/z" sends the home entry with its content `c4` into the share.
const MOVED_THROUGH_BASE: &str = "\"Desk\" rename \"d2/n2\" \"Team/n2\"\n\"Desk\" edit \"Team/n2\" c99\n\"Desk\" create \"d2/z\" c4\n";
const MOVED_THROUGH: &str = "\"Desk\" rename \"d2/n2\" \"Team/n2\"\n\"Desk\" rename \"Team/n2\" \"d2/z\"\n\"Desk\" create \"Team/n2\" c99\n";

#[test]
fn review10_mounts_show_moved_through_the_shares_folder() {
    for (name, base, told) in [
        ("replaced", MOVED_IN_THEN_REPLACED_BASE, MOVED_IN_THEN_REPLACED),
        ("through", MOVED_THROUGH_BASE, MOVED_THROUGH),
    ] {
        // The stand-in's own run of what the person did.
        let right = run(&case_b(told), Mutant::None);
        events(&right);
        state(end(&right));
        show(&format!("{name}: the stand-in"), &right);
        eprintln!("   c4 in the share: {}", in_the_share(&right, "c4"));
        let wrong = retold(&case_b(base), &case_b(told), "Desk");
        events(&wrong);
        state(end(&wrong));
        show(&format!("{name}: read as moved in and edited"), &wrong);
        eprintln!("   c4 in the share: {}", in_the_share(&wrong, "c4"));
        // On a share without the mount's move (no case (b)): the control.
        let plain = |acts: &str| {
            parse(&format!(
                "hearth-sync-scenario 2\nseed 82\ndevice \"Desk\" ext4 +0\n\
                 mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
                 web mkdir \"d2\"\nweb create \"d2/n2\" c4\nweb create \"d2/keep\" c40\n\
                 web create \"Team/t\" c41\nsettle\nfault \"Desk\" offline\n\
                 \"Desk\" mkdir \"n5\"\n\"Desk\" create \"n5/own\" c14\n{acts}\
                 fault \"Desk\" online\nsettle\n"
            ))
        };
        let control = retold(&plain(base), &plain(told), "Desk");
        show(&format!("{name}: control, no mount move"), &control);
    }
}

/// Whether the share `n5` on Hearth holds, at the end, an entry whose
/// content or kept versions hold `hash`.
fn share_keeps(t: &Trace, hash: &str) -> bool {
    let s = &end(t).server;
    s.tree.entries.keys().filter(|p| p.starts_with("n5/")).any(|p| {
        s.tree.hash_at(p).is_some_and(|h| h == hash)
            || s.tree
                .id_at(p)
                .and_then(|id| s.kept.get(&id))
                .is_some_and(|k| k.contains(hash))
    })
}

/// What the person did, told as the acts a correct engine reads from the
/// disk by identity: the home file moved on to `d2/z` (3.4 rule 3, by
/// number, size and time), a new file `Team/n2`.
const MOVED_THROUGH_BY_IDENTITY: &str =
    "\"Desk\" rename \"d2/n2\" \"d2/z\"\n\"Desk\" create \"Team/n2\" c99\n";

#[test]
fn review10_mounts_show_moved_through_by_identity() {
    let right = retold(
        &case_b(MOVED_THROUGH_BY_IDENTITY),
        &case_b(MOVED_THROUGH),
        "Desk",
    );
    for w in writes(&right, "Desk") {
        eprintln!("   {w}");
    }
    state(end(&right));
    eprintln!("   share keeps c4: {}", share_keeps(&right, "c4"));
    show("through, sent by identity", &right);
    let model = run(&case_b(MOVED_THROUGH), Mutant::None);
    for w in writes(&model, "Desk") {
        eprintln!("   {w}");
    }
    eprintln!("   share keeps c4: {}", share_keeps(&model, "c4"));
    show("through, the stand-in", &model);
}

/// The same scene without Hearth's move of the mount: a share synced at
/// its place, no case (b).
fn plain(acts: &str) -> Scenario {
    parse(&format!(
        "hearth-sync-scenario 2\nseed 82\ndevice \"Desk\" ext4 +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
         web mkdir \"d2\"\nweb create \"d2/n2\" c4\nweb create \"d2/keep\" c40\n\
         web create \"Team/t\" c41\nsettle\nfault \"Desk\" offline\n\
         \"Desk\" mkdir \"n5\"\n\"Desk\" create \"n5/own\" c14\n{acts}\
         fault \"Desk\" online\nsettle\n"
    ))
}

/// Whether the share (at `share` on Hearth) holds at the end an entry
/// whose content or kept versions hold `hash`.
fn share_at_keeps(t: &Trace, share: &str, hash: &str) -> bool {
    let s = &end(t).server;
    let prefix = format!("{share}/");
    s.tree.entries.keys().filter(|p| p.starts_with(&prefix)).any(|p| {
        s.tree.hash_at(p).is_some_and(|h| h == hash)
            || s.tree
                .id_at(p)
                .and_then(|id| s.kept.get(&id))
                .is_some_and(|k| k.contains(hash))
    })
}

#[test]
#[ignore = "fails on 0edef9f: the review's finding (a home file the person moved through the share's folder and back out goes into the share)"]
fn review10_mounts_finding_1_a_home_file_moved_through_the_shares_folder_stays_out_of_the_share() {
    // A device that reads the person's acts (d2/n2 into Team/n2, on out to
    // d2/z, a new file Team/n2) as "d2/n2 moved into the share and
    // edited; a new home file d2/z": it replaces the home entry's content
    // with c99 and moves it into the share, whose versions then keep c4.
    let mut failed = Vec::new();
    for (name, share, base, told) in [
        ("case (b)", "n5", case_b(MOVED_THROUGH_BASE), case_b(MOVED_THROUGH)),
        ("a share at its place", "Team", plain(MOVED_THROUGH_BASE), plain(MOVED_THROUGH)),
    ] {
        let wrong = retold(&base, &told, "Desk");
        for w in writes(&wrong, "Desk") {
            eprintln!("   {w}");
        }
        assert!(share_at_keeps(&wrong, share, "c4"), "{name}: c4 kept in the share");
        // The model's own outcome keeps c4 out of the share.
        assert!(!share_at_keeps(&run(&told, Mutant::None), share, "c4"), "{name}");
        failed.push((name, show(name, &wrong)));
    }
    assert!(failed.iter().all(|(_, n)| *n > 0), "{failed:?}");
}

// ---- (5) one marker ----

/// A conflict on `f.txt` and one on its engine copy in the same round:
/// both copies are named from `f.txt` with the same stamp.
const TWO_CONFLICTS: &str = "hearth-sync-scenario 2\nseed 43\ndevice \"Desk\" ext4 +0\n---\n\
    web create \"f.txt\" c1\nsettle\nfault \"Desk\" offline\n\"Desk\" edit \"f.txt\" c2\n\
    web edit \"f.txt\" c3\nfault \"Desk\" online\nsettle\nfault \"Desk\" offline\n\
    \"Desk\" edit \"f.txt\" c4\nweb edit \"f.txt\" c5\n\"Desk\" edit \"COPY\" c6\nweb edit \"COPY\" c7\n\
    fault \"Desk\" online\nsettle\n";

fn first_copy() -> String {
    let t = run(
        &parse(
            "hearth-sync-scenario 2\nseed 43\ndevice \"Desk\" ext4 +0\n---\n\
             web create \"f.txt\" c1\nsettle\nfault \"Desk\" offline\n\"Desk\" edit \"f.txt\" c2\n\
             web edit \"f.txt\" c3\nfault \"Desk\" online\nsettle\n",
        ),
        Mutant::None,
    );
    end(&t)
        .server
        .tree
        .entries
        .keys()
        .find(|p| p.contains(" (conflict "))
        .cloned()
        .expect("a copy")
}

#[test]
fn review10_mounts_holds_two_conflicts_in_a_round_give_two_copies() {
    let copy = first_copy();
    let t = run(&parse(&TWO_CONFLICTS.replace("COPY", &copy)), Mutant::None);
    state(end(&t));
    let copies: Vec<String> = end(&t)
        .server
        .tree
        .entries
        .keys()
        .filter(|p| p.contains(" (conflict "))
        .cloned()
        .collect();
    eprintln!("copies: {copies:?}");
    assert_eq!(copies.len(), 3, "{copies:?}");
    assert!(copies.iter().all(|p| p.matches(" (conflict ").count() == 1));
    assert_eq!(found(&t), vec![]);
    // A device that drops one of the two new copies (c6's or c4's) is
    // reported.
    for lost in ["c4", "c6"] {
        let mut wrong = t.clone();
        for s in &mut wrong.steps {
            let gone: Vec<String> = s
                .after
                .server
                .tree
                .entries
                .iter()
                .filter(|(p, k)| p.contains(" (conflict ") && k.hash().is_some_and(|h| h == lost))
                .map(|(p, _)| p.clone())
                .collect();
            if gone.is_empty() {
                continue;
            }
            let mut tree = (*s.after.server.tree).clone();
            for p in &gone {
                tree.entries.remove(p);
                tree.ids.remove(p);
            }
            s.after.server.tree = Shared::new(tree);
        }
        let v = found(&wrong);
        eprintln!("dropped {lost}: {} findings", v.len());
        assert!(!v.is_empty(), "the losing version {lost} dropped passes");
    }
}

/// The requests of `device` that wrote to Hearth, one per line.
fn writes(t: &Trace, device: &str) -> Vec<String> {
    use hearth_sync_model::trace::{EngineAction, RequestKind};
    t.steps
        .iter()
        .filter_map(|s| match &s.event {
            Event::Engine {
                device: d,
                action: EngineAction::Request(r),
            } if d == device
                && matches!(r.kind, RequestKind::Upload { .. } | RequestKind::Write(_)) =>
            {
                Some(format!("{:?} -> {:?}", r.kind, r.outcome))
            }
            _ => None,
        })
        .collect()
}

/// A file moved away and back out, a new file at the place it passed:
/// which entry the model's own outcome gives the new file.
#[test]
fn review10_mounts_show_a_file_moved_on_and_a_new_one_where_it_passed() {
    let home = "hearth-sync-scenario 2\nseed 82\ndevice \"Desk\" ext4 +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
         web mkdir \"d2\"\nweb create \"d2/n2\" c4\nweb create \"Team/t\" c41\nsettle\n\
         fault \"Desk\" offline\nACTS\
         fault \"Desk\" online\nsettle\n";
    for (name, acts) in [
        ("home only", "\"Desk\" rename \"d2/n2\" \"d2/b\"\n\"Desk\" rename \"d2/b\" \"d2/z\"\n\"Desk\" create \"d2/b\" c99\n"),
        ("through the share", "\"Desk\" rename \"d2/n2\" \"Team/n2\"\n\"Desk\" rename \"Team/n2\" \"d2/z\"\n\"Desk\" create \"Team/n2\" c99\n"),
        ("through the share, no new file", "\"Desk\" rename \"d2/n2\" \"Team/n2\"\n\"Desk\" rename \"Team/n2\" \"d2/z\"\n"),
    ] {
        let t = run(&parse(&home.replace("ACTS", acts)), Mutant::None);
        eprintln!("== {name}");
        for w in writes(&t, "Desk") {
            eprintln!("   {w}");
        }
        state(end(&t));
        show(name, &t);
    }
}

// ---- an entry inside a folder the device cannot hold ----

const FOLDER_INTO_AN_UNHELD_FOLDER: &str = "hearth-sync-scenario 2\nseed 20984\n\
    device \"Phone-1\" fat -18000\n---\nweb mkdir \"g\"\nweb create \"g/k.txt\" c5\nsettle\n\
    web mkdir \"what?\"\nweb rename \"g\" \"what?/g\"\nsettle\n";

/// The run with the device's disk, rows and listings changed from the
/// step after Hearth's rename on, as an engine that took the folder away.
fn unheld_taken_away(drop_rows: bool) -> Trace {
    let mut t = run(&parse(FOLDER_INTO_AN_UNHELD_FOLDER), Mutant::None);
    let from = t
        .steps
        .iter()
        .position(|s| {
            matches!(&s.event, Event::Person { act: hearth_sync_model::scenario::Act::Rename { .. }, .. })
        })
        .expect("the web's rename")
        + 1;
    for s in &mut t.steps[from..] {
        let phone = s.after.devices.get_mut("Phone-1").expect("the device");
        let mut tree = (*phone.tree).clone();
        tree.entries.remove("g/k.txt");
        tree.entries.remove("g");
        phone.tree = Shared::new(tree);
        if drop_rows {
            let mut synced = (*phone.synced).clone();
            for p in ["g/k.txt", "g"] {
                synced.entries.remove(p);
                synced.ids.remove(p);
            }
            phone.synced = Shared::new(synced);
        }
        if drop_rows {
            // (Only the folder it cannot hold stays listed: what Hearth
            // holds below it is behind that listing.)
            phone.listed.retain(|at, _| at.path() == "what?");
        } else {
            phone.listed.retain(|at, _| at.path() != "g");
        }
    }
    t
}

#[test]
fn review10_mounts_show_an_unheld_folders_entry_taken_away_with_its_rows() {
    for drop_rows in [false, true] {
        let t = unheld_taken_away(drop_rows);
        state(end(&t));
        show(&format!("taken away, rows dropped: {drop_rows}"), &t);
    }
}

#[test]
#[ignore = "fails on 0edef9f: the review's finding (an entry the device synced, taken away with its rows when Hearth moved it into a folder the device cannot hold)"]
fn review10_mounts_finding_2_an_unheld_folders_entry_stays_when_its_rows_are_dropped() {
    let t = unheld_taken_away(true);
    assert!(!found(&t).is_empty(), "0 findings");
}

// ---- a departed share's folder moved away and back by its person ----

fn departed(acts: &str, tail: &str) -> Scenario {
    parse(&format!(
        "hearth-sync-scenario 2\nseed 97\ndevice \"Lap\" ext4 +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=share\n---\n\
         web create \"Team/a\" c1\nsettle\nadmin share-leave \"Team\"\nsettle\n\
         fault \"Lap\" offline\n{acts}fault \"Lap\" online\nsettle\n{tail}"
    ))
}

const INSIDE_AND_BACK: &str = "\"Lap\" rename \"Team/a\" \"Team/b\"\n\"Lap\" rename \"Team/b\" \"Team/a\"\n";
const AWAY_AND_BACK: &str = "\"Lap\" rename \"Team\" \"T2\"\n\"Lap\" rename \"T2\" \"Team\"\n";

#[test]
fn review10_mounts_show_a_departed_folder_moved_away_and_back() {
    for tail in ["", "admin share-arrive \"Team\"\nsettle\n"] {
        let model = run(&departed(AWAY_AND_BACK, tail), Mutant::None);
        for w in writes(&model, "Lap") {
            eprintln!("   {w}");
        }
        state(end(&model));
        show(&format!("away and back, the stand-in, tail {tail:?}"), &model);
        let kept = retold(&departed(INSIDE_AND_BACK, tail), &departed(AWAY_AND_BACK, tail), "Lap");
        for w in writes(&kept, "Lap") {
            eprintln!("   {w}");
        }
        state(end(&kept));
        show(&format!("away and back, kept as the leftover, tail {tail:?}"), &kept);
    }
}

/// Two copies of one losing version of the engine's copy (c6), the second
/// under the same one-marker name with the number 2, made in the same
/// step as the first: reported.
#[test]
fn review10_mounts_holds_a_second_copy_of_a_copys_losing_version_is_reported() {
    let copy = first_copy();
    let mut t = run(&parse(&TWO_CONFLICTS.replace("COPY", &copy)), Mutant::None);
    let at = t
        .steps
        .iter()
        .position(|s| {
            s.after.server.tree.entries.iter().any(|(p, k)| {
                p.contains(" (conflict ") && k.hash().is_some_and(|h| h == "c6")
            })
        })
        .expect("the copy of c6 made");
    let (path, kind, id) = {
        let tree = &t.steps[at].after.server.tree;
        let (p, k) = tree
            .entries
            .iter()
            .find(|(p, k)| p.contains(" (conflict ") && k.hash().is_some_and(|h| h == "c6"))
            .expect("the copy");
        (p.clone(), k.clone(), tree.ids[p])
    };
    let twin = path.replace(").txt", " 2).txt");
    eprintln!("copy {path}, twin {twin}");
    for s in &mut t.steps[at..] {
        let mut tree = (*s.after.server.tree).clone();
        tree.entries.insert(twin.clone(), kind.clone());
        tree.ids.insert(twin.clone(), id + 1000);
        s.after.server.tree = Shared::new(tree);
    }
    let v = found(&t);
    for x in &v {
        eprintln!("   {x}");
    }
    assert!(!v.is_empty(), "a second copy of c6 passes");
}

// ---- a held file taking its conflict copy's name (finding 9's rule) ----

/// The lead's ruling on a held file whose entry the web deleted and made
/// anew (regressions' `HELD_DELETE_AND_RECREATE`), with the Desk
/// person's acts `acts`.
fn held_recreate(acts: &str) -> Scenario {
    parse(&format!(
        "hearth-sync-scenario 2\nseed 98\ndevice \"Desk\" ext4 +0\n\
         mount \"n5\" trash=yes versions=yes perms=31 at-start=no kind=share\n---\n\
         web mkdir \"d2\"\nweb create \"d2/n2\" c4\nsettle\nfault \"Desk\" offline\n\"Desk\" mkdir \"n5\"\n\
         \"Desk\" create \"n5/own\" c14\n{acts}\
         admin share-arrive \"n5\"\nweb delete \"d2/n2\"\nweb create \"d2/n2\" c7\nfault \"Desk\" online\nsettle\n"
    ))
}

/// The engine's reading: the moved file edited at `n5/n2`, a new file
/// `n5/m` of the person's.
const HELD_EDITED_BASE: &str = "\"Desk\" rename \"d2/n2\" \"n5/n2\"\n\"Desk\" edit \"n5/n2\" c9\n\"Desk\" create \"n5/m\" c4\n";
/// What the person did: the moved file renamed on to `n5/m`, unedited; a
/// new file of their own, never synced, at `n5/n2`.
const HELD_MOVED_ON: &str = "\"Desk\" rename \"d2/n2\" \"n5/n2\"\n\"Desk\" rename \"n5/n2\" \"n5/m\"\n\"Desk\" create \"n5/n2\" c9\n";

#[test]
fn review10_mounts_show_a_new_file_where_a_held_file_passed() {
    let right = run(&held_recreate(HELD_MOVED_ON), Mutant::None);
    for w in writes(&right, "Desk") {
        eprintln!("   {w}");
    }
    state(end(&right));
    show("moved on, the stand-in", &right);
    let wrong = retold(&held_recreate(HELD_EDITED_BASE), &held_recreate(HELD_MOVED_ON), "Desk");
    for w in writes(&wrong, "Desk") {
        eprintln!("   {w}");
    }
    state(end(&wrong));
    show("moved on, read as the held file edited", &wrong);
}

#[test]
#[ignore = "fails on 0edef9f: the review's finding (a never-synced file at a place a held file passed takes a copy's name and is sent)"]
fn review10_mounts_finding_3_a_new_file_where_a_held_file_passed_does_not_take_a_copys_name() {
    let wrong = retold(&held_recreate(HELD_EDITED_BASE), &held_recreate(HELD_MOVED_ON), "Desk");
    // The person's own c9, never synced, in their listed folder, is on
    // Hearth's home under a copy's name.
    let home_has_c9 = end(&wrong)
        .server
        .tree
        .entries
        .iter()
        .any(|(p, k)| p.starts_with("d2/") && k.hash().is_some_and(|h| h == "c9"));
    assert!(home_has_c9, "the wrong run sends c9");
    assert!(!found(&wrong).is_empty(), "0 findings");
}
