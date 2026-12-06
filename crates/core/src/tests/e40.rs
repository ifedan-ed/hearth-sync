//! E40 from the simulator (seed e40-two-spellings-of-one-name-in-a-read-
//! only-share-never-converge), as the lead ruled: in a read-only share the
//! device's `Ångström` (here the Ångström sign, U+212B, whose NFC is
//! U+00C5) meets Hearth's composed one. A read-only share can never take a
//! conflict copy, and the device's file is the person's content: it is
//! never removed or renamed on the disk, and nothing loops.
//!
//! - A volume that holds both spellings (ext4; NTFS, measured on two
//!   drives on 2026-12-05, the lead's ruling): Hearth's file comes down
//!   under its own spelling; the device's stays, listed `read_only_create`.
//! - A volume that holds one (APFS): the device keeps its file,
//!   listed `read_only_create`; Hearth's entry is listed `name_clash`; when
//!   the person removes or renames their file, Hearth's comes down.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

/// The device's spelling: the Ångström sign.
const DEVICE: &str = "\u{212b}ngstr\u{f6}m";
/// Hearth's: the same name in NFC.
const HEARTH: &str = "\u{c5}ngstr\u{f6}m";

/// The listings, as (kind, path, whether the item has a node).
fn listings(e: &Engine<MemStore>) -> Vec<(ProblemKind, String, bool)> {
    let mut v: Vec<_> = e
        .observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path, p.node.is_some()))
        .collect();
    v.sort();
    v
}

/// A synced home made read-only, then the device's file made and read,
/// and Hearth's file made on the web: in the seed's order when
/// `device_first` (the device's file settled before Hearth's arrives),
/// else both found in one round.
fn the_scene(seed: u64, rules: VolumeRules, device_first: bool) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(seed, rules, &[(&["r.txt"], b"orig")]);
    w.remote.home_mut().perms = 1;
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.fs.write(&[DEVICE], b"the device's");
    if device_first {
        e.notify(Event::FolderChanged(LocalPath::root()));
        settle(&mut w, &mut e);
    }
    w.remote.client_write(&[HEARTH], b"the web's");
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    (w, e)
}

/// What holds on every volume: Hearth's file is untouched and alone there,
/// no conflict copy is made anywhere, the device's file is where the
/// person put it with their bytes, nothing is lost, and the engine's own
/// view of convergence (I8, listed items aside) and its store agree.
fn assert_the_rules_kept(w: &World, e: &Engine<MemStore>, tag: &str) {
    assert_eq!(
        w.remote.files().into_iter().collect::<Vec<_>>(),
        vec![
            ("r.txt".to_owned(), b"orig".to_vec()),
            (HEARTH.to_owned(), b"the web's".to_vec()),
        ],
        "{tag}: Hearth untouched"
    );
    assert!(conflict_copies(w).is_empty(), "{tag}: no conflict copy");
    assert_eq!(
        w.fs.read_file(&[DEVICE]).as_deref(),
        Some(&b"the device's"[..]),
        "{tag}: the person's file stays as it is"
    );
    assert_nothing_lost(w, &[b"orig", b"the device's", b"the web's"]);
    let obs = e.observe().expect("observable");
    let v = guarantees::i8_converged(&obs);
    assert!(v.is_empty(), "{tag}: I8: {v:#?}");
    let c = check_consistency(e.store()).expect("readable");
    assert!(c.is_empty(), "{tag}: I11: {c:#?}");
}

/// Hints of both sides, then a settle: nothing is asked of Hearth but the
/// wait and the feed read the hint asks for (nothing loops), and the
/// listings stay as they were.
fn assert_settled_for_good(w: &mut World, e: &mut Engine<MemStore>, tag: &str) {
    let before = listings(e);
    let from = w.remote.log.len();
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::RemoteHint);
    settle(w, e);
    let mut asked = w.remote.busy_requests_since(from);
    asked.retain(|r| r != "changes");
    assert!(asked.is_empty(), "{tag}: settled, yet asked {asked:?}");
    assert_eq!(listings(e), before, "{tag}: the listings stay");
}

/// ext4 and NTFS hold both spellings: Hearth's file comes down under its
/// own spelling beside the device's, which stays untouched and is listed
/// `read_only_create` by its path. When the person removes their file the
/// listing goes and the two sides are equal.
#[test]
fn e40_on_a_volume_holding_both_spellings_hearths_file_comes_down_beside_the_devices() {
    for (rules, device_first) in [
        (VolumeRules::LINUX, true),
        (VolumeRules::LINUX, false),
        (VolumeRules::WINDOWS, true),
        (VolumeRules::WINDOWS, false),
    ] {
        let tag = format!("{rules:?}, device first {device_first}");
        let (mut w, mut e) = the_scene(4001, rules, device_first);
        assert_eq!(
            w.fs.read_file(&[HEARTH]).as_deref(),
            Some(&b"the web's"[..]),
            "{tag}: Hearth's file came down under its own spelling"
        );
        assert_the_rules_kept(&w, &e, &tag);
        assert_eq!(
            listings(&e),
            vec![(ProblemKind::ReadOnly, DEVICE.to_owned(), false)],
            "{tag}"
        );
        assert!(
            e.observe()
                .expect("ok")
                .problems
                .iter()
                .all(|p| p.reason.starts_with("read_only_create")),
            "{tag}"
        );
        assert_settled_for_good(&mut w, &mut e, &tag);
        w.fs.remove(&[DEVICE]);
        e.notify(Event::FolderChanged(LocalPath::root()));
        settle(&mut w, &mut e);
        assert!(listings(&e).is_empty(), "{tag}: {:?}", listings(&e));
        assert_converged(&w, &e);
    }
}

/// APFS holds one spelling: the device keeps the person's file, listed `read_only_create`; Hearth's
/// entry is listed `name_clash`; no conflict copy is planned and nothing
/// loops. When the person removes their file, or renames it, Hearth's
/// comes down.
#[test]
fn e40_on_a_volume_holding_one_spelling_the_devices_file_stays_and_hearths_is_listed() {
    for rules in [VolumeRules::MACOS] {
        for device_first in [true, false] {
            for removed in [true, false] {
                let tag = format!("{rules:?}, device first {device_first}, removed {removed}");
                let (mut w, mut e) = the_scene(4002, rules, device_first);
                assert_the_rules_kept(&w, &e, &tag);
                assert_eq!(
                    w.fs.user_files().len(),
                    2,
                    "{tag}: nothing came down: {:?}",
                    w.fs.user_files()
                );
                assert_eq!(
                    listings(&e),
                    vec![
                        (ProblemKind::NameClash, HEARTH.to_owned(), true),
                        (ProblemKind::ReadOnly, DEVICE.to_owned(), true),
                    ],
                    "{tag}"
                );
                assert_settled_for_good(&mut w, &mut e, &tag);
                if removed {
                    w.fs.remove(&[DEVICE]);
                } else {
                    w.fs.rename(&[DEVICE], &["kept.txt"]);
                }
                e.notify(Event::FolderChanged(LocalPath::root()));
                settle(&mut w, &mut e);
                assert_eq!(
                    w.fs.read_file(&[HEARTH]).as_deref(),
                    Some(&b"the web's"[..]),
                    "{tag}: Hearth's file came down"
                );
                if removed {
                    assert!(listings(&e).is_empty(), "{tag}: {:?}", listings(&e));
                    assert_converged(&w, &e);
                } else {
                    assert_eq!(
                        listings(&e),
                        vec![(ProblemKind::ReadOnly, "kept.txt".to_owned(), true)],
                        "{tag}"
                    );
                    assert_eq!(
                        w.fs.read_file(&["kept.txt"]).as_deref(),
                        Some(&b"the device's"[..])
                    );
                }
            }
        }
    }
}

/// E53 from the simulator (seed 61,
/// `e53-a-moved-mounts-listing-stays-at-its-old-place`): in a read-only
/// share the device's `Ångström` is listed `read_only_create` by its path
/// beside Hearth's spelling; then the person moves the share in the web
/// app ("Club" to "Club d8"). The engine moves the share's folder, and the
/// listing must move with its item: before, it stayed at `Club/Ångström`,
/// where nothing was (I10), and the item it explained was left unexplained
/// (I8).
#[test]
fn e53_a_listing_by_path_follows_its_item_when_the_mount_moves() {
    for device_first in [true, false] {
        let (mut w, mut e) = setup(5301, VolumeRules::LINUX);
        w.remote
            .add_mount("share:1", "share", "home:9", "Club", "ada");
        w.remote.mount_mut("share:1").perms = 1;
        settle(&mut w, &mut e);
        w.fs.write(&["Club", DEVICE], b"the device's");
        if device_first {
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["Club"])));
            settle(&mut w, &mut e);
        }
        w.remote.client_write(&["Club", HEARTH], b"the web's");
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Club"])));
        settle(&mut w, &mut e);
        let at = |place: &str| vec![(ProblemKind::ReadOnly, format!("{place}/{DEVICE}"), false)];
        assert_eq!(listings(&e), at("Club"));
        w.remote.mount_mut("share:1").path = "Club d8".into();
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_eq!(
            w.fs.read_file(&["Club d8", DEVICE]).as_deref(),
            Some(&b"the device's"[..]),
            "the folder moved with the person's file"
        );
        assert_eq!(
            w.fs.read_file(&["Club d8", HEARTH]).as_deref(),
            Some(&b"the web's"[..])
        );
        assert!(!w.fs.exists(&["Club"]));
        assert_eq!(listings(&e), at("Club d8"), "the listing followed its item");
        let obs = e.observe().expect("observable");
        let v = guarantees::i8_converged(&obs);
        assert!(v.is_empty(), "I8: {v:#?}");
        assert_settled_for_good(&mut w, &mut e, "moved");
    }
}

/// MR16 (simulator, `names/from-hfsplus-to-hearth`): a file whose name
/// the disk gives in NFD (HFS+ stores names decomposed), 128 times `e`
/// and U+0301. The engine sends NFC and judges names in NFC (sync.md 3.8,
/// sync-api 13): in NFC the name is 128 `é`, 256 bytes, over Hearth's
/// 250, so it is listed `too_long`, never `not_nfc`, and nothing is sent.
#[test]
fn mr16_an_nfd_name_too_long_in_nfc_is_listed_too_long() {
    let (mut w, mut e) = synced(1601, VolumeRules::MACOS, &[(&["a.txt"], b"a")]);
    let nfd = "e\u{301}".repeat(128);
    w.fs.write(&[&nfd], b"long");
    e.notify(Event::FolderChanged(LocalPath::root()));
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    let problems = e.observe().expect("observable").problems;
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert_eq!(problems[0].kind, ProblemKind::NameRefused, "{problems:#?}");
    assert!(problems[0].reason.contains("too_long"), "{problems:#?}");
    assert!(!problems[0].reason.contains("not_nfc"), "{problems:#?}");
    let sent: Vec<_> = w.remote.log[from..]
        .iter()
        .filter(|r| ["create_file", "upload_start"].contains(&r.as_str()))
        .collect();
    assert_empty(&sent);
}

/// MR16's companion: the NFD name fits once in NFC (100 `é`, 200 bytes):
/// the file goes up under its NFC name, and the disk keeps its own form.
#[test]
fn mr16_an_nfd_name_that_fits_in_nfc_goes_up_under_its_nfc_name() {
    let (mut w, mut e) = synced(1602, VolumeRules::MACOS, &[(&["a.txt"], b"a")]);
    let nfd = "e\u{301}".repeat(100);
    let nfc = "\u{e9}".repeat(100);
    w.fs.write(&[&nfd], b"fits");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_empty(&e.observe().expect("observable").problems);
    assert_eq!(w.remote.read_path(&[&nfc]).as_deref(), Some(&b"fits"[..]));
    assert_eq!(w.fs.read_file(&[&nfd]).as_deref(), Some(&b"fits"[..]));
    // One name in NFC on both sides (the disk keeps its own form).
    let v = guarantees::i8_converged(&e.observe().expect("ok"));
    assert!(v.is_empty(), "I8: {v:#?}");
}
