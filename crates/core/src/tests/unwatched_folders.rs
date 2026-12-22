//! An item moved into a folder the host cannot watch: the folder it left
//! is told, the one it entered never. After the quiet period it read as
//! deleted by the person: Hearth's entry was deleted, on every device, and
//! the next full scan sent the item up again as a new entry, without its
//! versions and shares.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;

/// `W/x.txt` and the folder `W/d` moved into `U`, and only `W` told: both
/// are moved on Hearth, nothing is deleted there.
#[test]
fn what_moves_into_an_unwatched_folder_is_moved_on_hearth_not_deleted() {
    let (mut w, mut e) = synced(
        61_001,
        VolumeRules::LINUX,
        &[
            (&["W", "x.txt"], b"x"),
            (&["W", "d", "y.txt"], b"y"),
            (&["U", "keep.txt"], b"keep"),
        ],
    );
    let ids = [
        w.remote.id_at(&["W", "x.txt"]),
        w.remote.id_at(&["W", "d", "y.txt"]),
    ];
    assert!(ids.iter().all(Option::is_some));
    e.notify(Event::PartlyUnwatched);
    settle(&mut w, &mut e);
    let from = w.remote.log.len();
    w.fs.rename(&["W", "x.txt"], &["U", "x.txt"]);
    w.fs.rename(&["W", "d"], &["U", "d"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["W"])));
    settle(&mut w, &mut e);
    let deletes: Vec<&String> = w.remote.log[from..]
        .iter()
        .filter(|r| r.starts_with("delete"))
        .collect();
    assert_empty(&deletes);
    let now = [
        w.remote.id_at(&["U", "x.txt"]),
        w.remote.id_at(&["U", "d", "y.txt"]),
    ];
    assert_eq!(now, ids, "the same entries, moved");
    assert_converged(&w, &e);
}

/// What the person does delete still goes on such a device.
#[test]
fn a_delete_on_a_device_with_unwatched_folders_still_goes() {
    let (mut w, mut e) = synced(
        61_002,
        VolumeRules::LINUX,
        &[(&["W", "x.txt"], b"x"), (&["U", "keep.txt"], b"keep")],
    );
    e.notify(Event::PartlyUnwatched);
    w.fs.remove(&["W", "x.txt"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["W"])));
    settle(&mut w, &mut e);
    assert!(w.remote.id_at(&["W", "x.txt"]).is_none());
    assert_converged(&w, &e);
}
