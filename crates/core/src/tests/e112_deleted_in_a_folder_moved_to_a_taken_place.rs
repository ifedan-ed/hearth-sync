//! E112 (the simulator's seed 218215): the person moves a synced folder
//! into a folder of their own that stands at a share's place and is listed
//! for it (`mount_place_taken`). What Hearth does to what is in it is
//! still carried out there: Hearth is the source of truth (the owner's
//! decision of 2026-12-06; a hold ruled on 2026-12-22 was withdrawn the
//! same day). What that decision protects is held here: a file the person
//! edited stays, whenever the delete is heard, and where both sides edited,
//! one conflict copy keeps the device's version. And the listing does not
//! promise that the folder is left alone.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;

/// `files` synced; the person's own folder `Team` stands where a share
/// goes, and is listed.
fn at_a_shares_place(seed: u64, files: &[(&[&str], &[u8])]) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, files);
    w.fs.write(&["Team", "mine.txt"], b"mine");
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"of ada");
    look_at_both(&mut w, &mut e);
    let problems = e.observe().expect("observable").problems;
    assert_eq!(problems.len(), 1, "{problems:?}");
    let words = &problems[0].reason;
    assert!(words.contains("not sent") && words.contains("still arrive"));
    (w, e)
}

fn look_at_both(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::RemoteHint);
    e.notify(Event::WatcherOverflow);
    settle(w, e);
}

/// The deletion heard before, during and after the move, with the file
/// edited after the move and not: an edited file stays and goes up, an
/// unedited one goes, and no content is lost at any step.
#[test]
fn e112_an_edited_file_stays_whenever_hearths_delete_is_heard() {
    for edited in [false, true] {
        for steps in 0..25 {
            let what = format!("edited {edited}, at step {steps}");
            let files: &[(&[&str], &[u8])] = &[(&["d1", "f4.txt"], b"f4"), (&["d1", "x"], b"x")];
            let (mut w, mut e) = at_a_shares_place(11_200, files);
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
            assert_nothing_lost(&w, &[b"x", b"f4", b"mine", b"of ada"]);
            let there = w.fs.read_file(&["Team", "d8", "x"]);
            if still && edited {
                assert_eq!(
                    there.as_deref(),
                    Some(&b"edited after the move"[..]),
                    "{what}"
                );
                let up = w.remote.files();
                assert!(up.values().any(|v| v == b"edited after the move"), "{what}");
            } else {
                assert_eq!(there, None, "{what}");
            }
        }
    }
}

/// Hearth edits a file and adds one, and renames their folder: all of it
/// arrives, and the person's own file stays where it is, unsent.
#[test]
fn e112_what_hearth_changes_arrives() {
    let (mut w, mut e) = at_a_shares_place(11_201, &[(&["d1", "f.txt"], b"f")]);
    w.fs.rename(&["d1"], &["Team", "d8"]);
    look_at_both(&mut w, &mut e);
    w.remote.client_write(&["d1", "f.txt"], b"f by the web");
    w.remote.client_write(&["d1", "new.txt"], b"new by the web");
    w.remote.client_move(&["d1"], &["d9"]);
    look_at_both(&mut w, &mut e);
    let edited = w.fs.read_file(&["d9", "f.txt"]);
    assert_eq!(edited.as_deref(), Some(&b"f by the web"[..]));
    let new = w.fs.read_file(&["d9", "new.txt"]);
    assert_eq!(new.as_deref(), Some(&b"new by the web"[..]));
    assert!(w.fs.exists(&["Team", "mine.txt"]));
    assert!(!w.remote.files().values().any(|v| v == b"mine"));
}

/// Both sides edited: Hearth's version comes down, and the device's is
/// kept as exactly one conflict copy, which goes up.
#[test]
fn e112_an_edit_on_both_sides_gives_one_conflict_copy() {
    let (mut w, mut e) = at_a_shares_place(11_202, &[(&["d1", "f.txt"], b"f")]);
    w.fs.rename(&["d1"], &["Team", "d8"]);
    w.fs.write(&["Team", "d8", "f.txt"], b"edited there");
    w.remote.client_write(&["d1", "f.txt"], b"f by the web");
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    let there = w.fs.read_file(&["Team", "d8", "f.txt"]);
    assert_eq!(there.as_deref(), Some(&b"f by the web"[..]));
    let up = w.remote.files();
    let copies = up.values().filter(|v| *v == b"edited there").count();
    assert_eq!(copies, 1, "{:?}", up.keys());
    assert_nothing_lost(&w, &[b"f", b"mine", b"edited there", b"f by the web"]);
}
