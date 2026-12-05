//! The ninth review's F3 (docs/reviews/2026-12-05-core-fixes-9.md, its
//! scenes as written there): a folder the web moved into a mount counts
//! in R1's line as its files do, where their synced bases' places are,
//! until the device follows. Both fail at 38307d4 (the review's scn-2.log)
//! and at 89f5935 (f15-f3-before.log).

use super::*;
use crate::engine::Event;

/// F3 (R1, the lead's ruling on the eighth review's F1): a folder of home
/// with 40 files moved on the web into the share, heard together with 51
/// removals of the share's 60 files. Until the device follows the move
/// the 40 are in no line: the share's line is 60, as when the 40 files
/// are moved one by one (the case the fix's test has). Prints both.
#[test]
fn rc15_a_folder_moved_into_a_mount_counts_as_its_files_do() {
    let mut totals = Vec::new();
    for by_folder in [true, false] {
        let (mut w, mut e) = setup(91_530, VolumeRules::LINUX);
        w.remote
            .add_mount("team:1", "share", "team:1", "Team", "ada");
        for i in 0..60 {
            w.remote.client_write(
                &["Team", &format!("t{i:02}.txt")],
                format!("t{i}").as_bytes(),
            );
        }
        for i in 0..40 {
            w.remote.client_write(
                &["d", "f", &format!("x{i:02}.txt")],
                format!("x{i}").as_bytes(),
            );
        }
        settle(&mut w, &mut e);
        if by_folder {
            w.remote.client_move(&["d", "f"], &["Team", "f"]);
        } else {
            w.remote.client_mkdir(&["Team", "f"]);
            for i in 0..40 {
                let n = format!("x{i:02}.txt");
                w.remote.client_move(&["d", "f", &n], &["Team", "f", &n]);
            }
        }
        for i in 0..51 {
            w.remote.client_delete(&["Team", &format!("t{i:02}.txt")]);
        }
        e.notify(Event::RemoteHint);
        let v = super::e54_e61::run_to_question(&mut w, &mut e);
        let followed = w.fs.exists(&["Team", "f", "x00.txt"]);
        println!("RC15 F3 by_folder={by_folder} followed={followed} question={v:?}");
        let total = v.as_ref().and_then(|v| {
            v.items
                .iter()
                .find(|i| i.mount.as_str() == "team:1")
                .map(|i| i.total)
        });
        totals.push((by_folder, followed, total));
    }
    println!("RC15 F3 totals: {totals:?}");
    assert_eq!(totals[0].2, totals[1].2, "{totals:?}");
}

/// F3, the consequence: the share has 240 files; a folder of home with
/// 200 files is moved into it on the web, heard with 70 removals of the
/// share's files. The share's line is 240 until the device follows the
/// move (the ruling), so 70 is above both thresholds (50, and a quarter of
/// 240) and R1 asks before the first removal. Counted with the moved
/// folder's files (440), 70 is under a quarter and nothing is asked.
#[test]
fn rc15_a_folder_moved_into_a_mount_does_not_keep_the_question_away() {
    let (mut w, mut e) = setup(91_550, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    for i in 0..240 {
        w.remote.client_write(
            &["Team", &format!("t{i:03}.txt")],
            format!("t{i}").as_bytes(),
        );
    }
    for i in 0..200 {
        w.remote.client_write(
            &["d", "f", &format!("x{i:03}.txt")],
            format!("x{i}").as_bytes(),
        );
    }
    settle(&mut w, &mut e);
    w.remote.client_move(&["d", "f"], &["Team", "f"]);
    for i in 0..70 {
        w.remote.client_delete(&["Team", &format!("t{i:03}.txt")]);
    }
    e.notify(Event::RemoteHint);
    let v = super::e54_e61::run_to_question(&mut w, &mut e);
    let left = (0..70)
        .filter(|i| w.fs.exists(&["Team", &format!("t{i:03}.txt")]))
        .count();
    println!("RC15 F3b question={v:?} share files of the 70 left on the device: {left}");
    assert!(v.is_some(), "70 of 240 removed with no question");
}
