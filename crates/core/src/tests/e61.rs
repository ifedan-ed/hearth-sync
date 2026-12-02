//! E61 (the simulator's seed 7122, I1; the lead's widening of R52,
//! docs/decisions.md 2026-12-02): a `trashed` marker says the entry went to
//! Hearth's trash, not with which content. The feed gives an entry once, at
//! its latest change, so a replace on the web followed by its delete reaches
//! the device as the marker alone. On a mount that keeps no versions the
//! replaced content is then nowhere on Hearth, and the device's copy may be
//! the last one anywhere. So a `trashed` removal on such a mount goes to the
//! computer's trash, unless a current file on Hearth holds the very content
//! the device removes.

use super::*;

/// The computer's trash, as (original path, bytes).
fn trashed(w: &World) -> Vec<(String, Vec<u8>)> {
    w.fs.trash
        .iter()
        .map(|t| (t.original.display(), t.bytes.clone()))
        .collect()
}

/// A synced device whose home mount keeps a trash and no versions, with
/// `files` synced.
fn trash_no_versions(seed: u64, files: &[(&[&str], &[u8])]) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote.home_mut().trash = true;
    w.remote.home_mut().versions = false;
    for (p, b) in files {
        w.remote.client_write(p, b);
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// The simulator's scene, on one device: the web replaces the file, which
/// keeps no version of the old content, then deletes it. Hearth's trash
/// holds only the new content; the device learns only `trashed`, and its
/// copy of the old content must go to the computer's trash, not away.
#[test]
fn e61_a_trashed_file_on_a_mount_without_versions_goes_to_the_computers_trash() {
    let (mut w, mut e) = trash_no_versions(6101, &[(&["n1"], b"c2")]);
    w.remote.client_write(&["n1"], b"c7");
    w.remote.client_delete(&["n1"]);
    assert!(!w.remote.keeps(&Hash::of(b"c2")), "Hearth kept nothing of c2");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["n1"]));
    assert_eq!(trashed(&w), vec![("n1".to_string(), b"c2".to_vec())]);
    assert_nothing_lost(&w, &[b"c2", b"c7"]);
}

/// The same with no replace: the device cannot tell this case from the one
/// above, so its copy goes to the computer's trash as well (a second copy
/// of what Hearth's trash holds, the cost the ruling accepts).
#[test]
fn e61_a_plain_trash_on_a_mount_without_versions_also_goes_to_the_computers_trash() {
    let (mut w, mut e) = trash_no_versions(6102, &[(&["n1"], b"c2")]);
    w.remote.client_delete(&["n1"]);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(trashed(&w), vec![("n1".to_string(), b"c2".to_vec())]);
    assert_nothing_lost(&w, &[b"c2"]);
}

/// The device can show Hearth keeps the very content when a current file
/// of the mount holds it (the hash check): then the file is removed, not
/// trashed.
#[test]
fn e61_a_trashed_file_whose_content_a_current_file_holds_is_removed() {
    let (mut w, mut e) = trash_no_versions(6103, &[(&["n1"], b"c2"), (&["keep"], b"c2")]);
    w.remote.client_delete(&["n1"]);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["n1"]));
    assert_empty(&w.fs.trash);
    assert_nothing_lost(&w, &[b"c2"]);
}

/// On a mount with versions the marker suffices, as before: the replaced
/// content is a version of the trashed entry.
#[test]
fn e61_a_replaced_then_trashed_file_on_a_mount_with_versions_is_removed() {
    let (mut w, mut e) = synced(6104, VolumeRules::LINUX, &[(&["n1"], b"c2")]);
    w.remote.client_write(&["n1"], b"c7");
    w.remote.client_delete(&["n1"]);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["n1"]));
    assert_empty(&w.fs.trash);
    assert_nothing_lost(&w, &[b"c2", b"c7"]);
}
