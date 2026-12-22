//! E112 (the simulator's seed 218215): the person moves a synced folder
//! into a folder of their own that stands at a share's place and is listed
//! for it (`mount_place_taken`), and Hearth's changes to what is in it go
//! on being applied there: a file somebody deleted on Hearth is taken
//! away inside the listed folder, and a folder somebody renamed there
//! goes to its new place. The listing says the folder is left as it is.
//!
//! What that costs is held here: never a content that is nowhere else. A
//! file goes only as the synced, unedited copy of an entry a person
//! deleted, whose content Hearth keeps; one edited here stays.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;

/// The deletion heard before, during and after the move, with the file
/// edited after the move and not: no content is lost at any step.
#[test]
fn e112_what_is_taken_away_in_the_listed_folder_is_kept_by_hearth() {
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
            assert_nothing_lost(&w, &[b"x", b"f4", b"mine", b"of ada"]);
            if still && edited {
                assert_nothing_lost(&w, &[b"edited after the move"]);
            }
        }
    }
}
