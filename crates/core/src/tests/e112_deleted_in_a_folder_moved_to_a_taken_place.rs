//! E112 (the simulator's seed 218215): the person moves a synced folder
//! into a folder of their own that stands at a share's place and is listed
//! for it (`mount_place_taken`). The listing says the folder is left as it
//! is, but Hearth's changes to what was in it went on being applied there:
//! a file somebody deleted on Hearth was taken away inside it, and a
//! folder somebody renamed there left it. Ruled 2026-12-22: nothing of
//! Hearth's is done inside it while it is listed.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;

/// The deletion heard before, during and after the move, with the file
/// edited after the move and not: whatever stood when the person moved the
/// folder stands in it for as long as it is listed. The person then moves
/// their folder away from the share's place: the listing ends, and Hearth's
/// delete is carried out, but for an edit, which goes up.
#[test]
fn e112_a_file_deleted_on_hearth_stays_in_the_listed_folder() {
    for edited in [false, true] {
        for steps in 0..25 {
            let files: &[(&[&str], &[u8])] = &[(&["d1", "f4.txt"], b"f4"), (&["d1", "x"], b"x")];
            let (mut w, mut e) = synced(11_200, VolumeRules::LINUX, files);
            w.fs.write(&["Team", "f6.txt"], b"mine");
            w.remote
                .add_mount("share:1", "share", "home:9", "Team", "ada");
            w.remote.client_write(&["Team", "f3.txt"], b"of ada");
            e.notify(Event::RemoteHint);
            e.notify(Event::WatcherOverflow);
            settle(&mut w, &mut e);
            w.remote.client_delete(&["d1", "x"]);
            e.notify(Event::RemoteHint);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            let still = w.fs.exists(&["d1", "x"]);
            w.fs.rename(&["d1"], &["Team", "d8"]);
            if still && edited {
                w.fs.write(&["Team", "d8", "x"], b"edited after the move");
            }
            e.notify(Event::FolderChanged(LocalPath::root()));
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team", "d8"])));
            settle(&mut w, &mut e);
            let what = format!("edited {edited}, at step {steps}");
            assert_nothing_lost(&w, &[b"x", b"f4", b"mine", b"of ada"]);
            assert!(w.fs.exists(&["Team", "d8", "f4.txt"]), "{what}");
            let x: &[u8] = if edited { b"edited after the move" } else { b"x" };
            if still {
                let there = w.fs.read_file(&["Team", "d8", "x"]);
                assert_eq!(there.as_deref(), Some(x), "{what}");
                assert_nothing_lost(&w, &[x]);
            }
            w.fs.rename(&["Team"], &["Mine"]);
            e.notify(Event::FolderChanged(LocalPath::root()));
            settle(&mut w, &mut e);
            assert_empty(&e.observe().expect("observable").problems);
            assert_eq!(
                w.fs.exists(&["Mine", "d8", "x"]),
                still && edited,
                "{what}"
            );
            assert!(w.remote.id_at(&["Mine", "d8", "f4.txt"]).is_some());
            assert_converged(&w, &e);
        }
    }
}

/// Hearth renames the folder and edits a file in it while it stands in the
/// listed folder: neither is done there. The person takes it out again,
/// and Hearth's changes come.
#[test]
fn e112_hearths_rename_and_edit_wait_until_the_folder_is_taken_out() {
    let files: &[(&[&str], &[u8])] = &[(&["d1", "f.txt"], b"f"), (&["d1", "g.txt"], b"g")];
    let (mut w, mut e) = synced(11_201, VolumeRules::LINUX, files);
    w.fs.write(&["Team", "mine.txt"], b"mine");
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    e.notify(Event::RemoteHint);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    w.fs.rename(&["d1"], &["Team", "d8"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    w.remote.client_write(&["d1", "f.txt"], b"f by the web");
    w.remote.client_write(&["d1", "new.txt"], b"new by the web");
    w.remote.client_move(&["d1"], &["d9"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let there = w.fs.read_file(&["Team", "d8", "f.txt"]);
    assert_eq!(there.as_deref(), Some(&b"f"[..]), "left as it is");
    assert!(!w.fs.exists(&["d9"]));
    assert!(!w.fs.exists(&["Team", "d8", "new.txt"]), "nor added to");
    assert_eq!(e.observe().expect("observable").problems.len(), 1);
    // The person takes the folder out: it is decided again, and Hearth's
    // edit comes down.
    w.fs.rename(&["Team", "d8"], &["out"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    for content in [&b"f by the web"[..], b"new by the web"] {
        assert!(w.fs.user_files().values().any(|v| v == content));
    }
    assert_nothing_lost(&w, &[b"f by the web", b"g", b"mine"]);
    assert_eq!(e.observe().expect("observable").problems.len(), 1);
}

/// Hearth renames a file the person has moved there and edited: the edit
/// goes onto its entry, and the file stays where it is.
#[test]
fn e112_an_edit_there_goes_up_and_its_file_stays() {
    let files: &[(&[&str], &[u8])] = &[(&["f.txt"], b"f")];
    let (mut w, mut e) = synced(11_202, VolumeRules::LINUX, files);
    w.fs.write(&["Team", "mine.txt"], b"mine");
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    e.notify(Event::RemoteHint);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    w.fs.rename(&["f.txt"], &["Team", "f.txt"]);
    w.fs.write(&["Team", "f.txt"], b"edited there");
    w.remote.client_move(&["f.txt"], &["h.txt"]);
    e.notify(Event::RemoteHint);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let there = w.fs.read_file(&["Team", "f.txt"]);
    assert_eq!(there.as_deref(), Some(&b"edited there"[..]));
    let hearths = w.remote.read_path(&["h.txt"]);
    assert_eq!(hearths.as_deref(), Some(&b"edited there"[..]));
    assert!(!w.fs.exists(&["h.txt"]));
    assert_eq!(e.observe().expect("observable").problems.len(), 1);
    assert_nothing_lost(&w, &[b"f", b"mine", b"edited there"]);
}
