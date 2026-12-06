//! The fifteenth review's F1: a file Hearth moved out of a share, renamed
//! by the person inside the share, then the share leaves. Nobody moved it
//! into the departed share: F5's split (a move by the person into a share
//! that left) is not its rule, and home's entry stays on Hearth.

use super::*;
use crate::engine::Event;

/// Home and the share `Team` (with versions, trash on); the files given
/// written on the web and synced.
fn world(seed: u64, files: &[(&[&str], &[u8])]) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.mount_mut("team:1").versions = true;
    for (p, b) in files {
        w.remote.client_write(p, b);
    }
    settle(&mut w, &mut e);
    for (p, b) in files {
        assert_eq!(w.fs.read_file(p).as_deref(), Some(*b), "synced {p:?}");
    }
    (w, e)
}

/// L1 (the review's scene). The web moves `Team/f.txt` into home; the
/// person renames the device's copy inside the share (`Team/g.txt`); the
/// share leaves `k` steps later. The node's mount is home by Hearth's
/// move and its base is in `Team`: taken for the person's move into the
/// departed share (F5), the device sent a delete and home's `f.txt` left
/// Hearth, its only live copy in a folder no longer synced (k = 0 to 6 at
/// 4c757c7). It follows Hearth: `f.txt` stays in home.
#[test]
fn hearth_moves_it_home_the_person_renames_it_in_the_share_then_it_leaves() {
    let mut bad = Vec::new();
    for k in 0..=12 {
        let (mut w, mut e) = world(21_101, &[(&["Team", "f.txt"], b"c2")]);
        w.remote.client_move(&["Team", "f.txt"], &["f.txt"]);
        w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        for _ in 0..k {
            let _ = step_or_wake(&mut w, &mut e);
        }
        w.remote.mount_mut("team:1").listed = false;
        e.notify(Event::RemoteHint);
        let end = run_to_idle(&mut e, &mut w, BOUND);
        let deletes = w
            .remote
            .log
            .iter()
            .filter(|r| r.starts_with("delete"))
            .count();
        println!(
            "L1 k={k} end={end:?} disk={:?} hearth={:?} deletes={deletes}",
            w.fs.user_files(),
            w.remote.files()
        );
        if !matches!(end, Ok(Settled::Idle { .. }))
            || w.remote.read_path(&["f.txt"]).as_deref() != Some(&b"c2"[..])
            || deletes != 0
        {
            bad.push(k);
        }
    }
    assert!(
        bad.is_empty(),
        "home's f.txt removed from Hearth (or not settled) at k = {bad:?}"
    );
}
