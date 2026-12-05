//! NTFS's comparison of names against the engine's key (the ninth review
//! of the core fixes, F1, F2, F7 n2): the kit's NTFS compares by the
//! upper-case table Windows 7 writes (`testkit::fs::windows_7_upcase`),
//! unit by unit and nothing normalised, apart from the engine's key. Where
//! the volume takes two of Hearth's names as one, the device holds one and
//! the other is listed; where it keeps them apart, both are held.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

/// The requests that are not the wait (`FakeRemote::busy_requests_since`)
/// over a day of hourly wakes: none, once the engine has settled (I7).
fn quiet_for_a_day(w: &mut World, e: &mut Engine<MemStore>) {
    let from = w.remote.log.len();
    for _ in 0..24 {
        w.clock.advance(3_600_000_000_000);
        settle(w, e);
    }
    let busy = w.remote.busy_requests_since(from);
    assert!(busy.is_empty(), "sent again: {busy:?}");
}

/// The kinds and paths of what is listed.
fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// F1: Hearth holds `ᾳ.txt` and `ᾼ.txt` (U+1FB3, U+1FBC), one name on
/// NTFS by its table (the simple upper case), two names to the key built
/// on the full upper case (`ΑΙ`): at 89f5935 the engine placed both for
/// ever, 3,332 reads in 20,000 steps and nothing listed (the review's
/// kitwin7-2.log). Now: one held, the other listed, quiet.
#[test]
fn on_ntfs_a_greek_letter_with_ypogegrammeni_and_its_capital_are_one_file_and_a_listing() {
    let (mut w, mut e) = setup(91_610, VolumeRules::WINDOWS);
    w.remote.client_write(&["d", "\u{1fb3}.txt"], b"small");
    w.remote.client_write(&["d", "\u{1fbc}.txt"], b"capital");
    settle(&mut w, &mut e);
    assert_nothing_lost(&w, &[b"small", b"capital"]);
    let held: Vec<String> =
        w.fs.user_files()
            .into_keys()
            .filter(|k| k.starts_with("d/"))
            .collect();
    assert_eq!(held.len(), 1, "{held:?}");
    let l = listed(&e);
    assert!(
        l.iter()
            .any(|(k, p)| *k == ProblemKind::NameClash && p.starts_with("d/")),
        "{l:?}"
    );
    assert_eq!(w.remote.files().len(), 2, "Hearth keeps both");
    quiet_for_a_day(&mut w, &mut e);
}

/// F2: the person's `d/j◌̌.txt` (j and a combining caron, as a Mac or an
/// input method writes it) and Hearth's `d/J◌̌.txt` are one name on NTFS,
/// which upper-cases the units as held; the key composed first (`ǰ`, which
/// has no one-letter capital) and kept them apart: at 89f5935 the upload
/// went up as `ǰ.txt` and Hearth's file was placed for ever (the review's
/// scn-2.log, 3,333 reads). Now: the person's file stays, synced up as its
/// NFC form, and Hearth's capital is listed; both contents kept, quiet.
#[test]
fn on_ntfs_a_decomposed_small_letter_beside_hearths_capital_is_one_file_and_a_listing() {
    let (mut w, mut e) = setup(91_620, VolumeRules::WINDOWS);
    w.remote.client_write(&["d", "keep.txt"], b"k");
    settle(&mut w, &mut e);
    w.fs.write(&["d", "j\u{30c}.txt"], b"mine");
    w.remote.client_write(&["d", "J\u{30c}.txt"], b"theirs");
    e.notify(Event::RemoteHint);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_nothing_lost(&w, &[b"mine", b"theirs"]);
    assert_eq!(
        w.fs.read_file(&["d", "j\u{30c}.txt"]).as_deref(),
        Some(&b"mine"[..]),
        "the person's file is where it was"
    );
    let l = listed(&e);
    assert!(
        l.iter()
            .any(|(k, p)| *k == ProblemKind::NameClash && p.starts_with("d/")),
        "{l:?}"
    );
    quiet_for_a_day(&mut w, &mut e);
}

/// F7 (mutant n2): a letter beyond the Basic Multilingual Plane is two
/// UTF-16 units, which no table entry maps, so Deseret's `𐐨` and `𐐀` are
/// two names on NTFS: Hearth's two files are two files on the device,
/// nothing listed. With the key's bound to the plane dropped, the key took
/// them as one and listed the second.
#[test]
fn on_ntfs_a_letter_beyond_the_basic_plane_and_its_capital_are_two_files() {
    let (mut w, mut e) = setup(91_630, VolumeRules::WINDOWS);
    w.remote.client_write(&["d", "\u{10428}.txt"], b"small");
    w.remote.client_write(&["d", "\u{10400}.txt"], b"capital");
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}
