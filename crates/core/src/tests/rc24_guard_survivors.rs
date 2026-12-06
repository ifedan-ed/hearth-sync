//! Scenes for mutants that survived the whole core suite (the R1 guard's
//! approvals and counts, a mount's folder found back, a circle's notes):
//! each scene passes at the head and fails with its mutant.
//!
//! - MG3, MG4, MG13 (`approvals_ended_by`): an approval whose change
//!   went away before the answer (the folder's files edited on the web,
//!   the files put back from Hearth's trash) ends at its plan, and is not
//!   taken for a removal still going when the line of another count of
//!   the mount is read in the same pass.
//! - R10g4 (`count_without`): a count lowered by a departed mount names
//!   only what stays in it.
//! - R12begun (`counts_of_a_departed_mount`): a removal begun on the disk
//!   (an outside storage's trash step) when its mount leaves keeps its
//!   mark.
//! - SM6 (a mount's folder found back is read through): a file the person
//!   made in it while it was away goes up with news of the folder above
//!   alone.
//! - C2 (`RefusedChange::is`): a circle planned otherwise in between,
//!   never sent, ends the note of its carrier, and the first circle
//!   refused again has its own first try.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

// ----- MG3, MG4, MG13: an approval whose change went away ends -----
//
// An approval that the plan no longer holds ends at that plan
// (`approvals_ended_by`), before the count reads the marks. Kept, it is
// read as a removal still going (`mass_line`): the files it carries leave
// the line, and a count judged in the same pass is held against a line
// too small. (Putting the files back on the device makes new nodes, whose
// old ones end with their marks, so such a scene shows nothing.)

// ----- R10g4 and R12begun: what a departed mount takes out of a count -----

// ----- SM6: a mount's folder found back is read through -----

/// The share `Team` (every right) with three files, synced, on a volume
/// with or without birth times.
fn synced_share_on(seed: u64, birth: bool) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.fs.reuse_freed_ids();
    w.fs.birth_times = birth;
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.mount_mut("team:1").perms = 31;
    for i in 0..3 {
        w.remote.client_write(
            &["Team", &format!("f{i:02}.txt")],
            format!("c{i}").as_bytes(),
        );
    }
    settle(&mut w, &mut e);
    assert_eq!(w.fs.user_files().len(), 3);
    (w, e)
}

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("ok")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// The share's folder is moved away and the engine reads it missing; the
/// person puts it back and, before any look, makes a file in it. News
/// comes of the folder above alone (inotify's own news of a folder made
/// in it). The folder found back is read through: the new file goes up
/// into the share. Unread, the file stayed on the device alone, nothing
/// listed.
#[test]
fn a_shares_folder_found_back_is_read_through_with_news_of_the_folder_above_alone() {
    for birth in [false, true] {
        let (mut w, mut e) = synced_share_on(62_410, birth);
        w.fs.rename(&["Team"], &["Team.tmp"]);
        e.notify(Event::FolderChanged(LocalPath::root()));
        settle(&mut w, &mut e);
        assert_eq!(
            listed(&e),
            vec![(ProblemKind::MountRootMissing, "Team".to_string())]
        );
        w.fs.rename(&["Team.tmp"], &["Team"]);
        w.fs.write(&["Team", "new.txt"], b"made while away");
        e.notify(Event::FolderChanged(LocalPath::root()));
        settle(&mut w, &mut e);
        assert!(listed(&e).is_empty(), "{birth}: {:?}", listed(&e));
        assert_eq!(
            w.remote.read_path(&["Team", "new.txt"]).as_deref(),
            Some(&b"made while away"[..]),
            "{birth}: the file made in the folder found back went up"
        );
        assert_converged(&w, &e);
    }
}

// ----- C2: a circle's note ends with a circle planned otherwise -----
