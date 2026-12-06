//! A share's folder deleted and made again EMPTY on a volume that keeps
//! no birth times and hands a freed number out again (the outside check's
//! scenes nb-a-shares-folder-made-again-empty-reads-as-emptied and
//! nb-a-shares-folder-made-again-empty-over-the-line-asks-first).
//!
//! Two cases, told apart by whether the engine looked between the delete
//! and the make (docs/core-design.md, "A folder's identity"):
//!
//! - It looked: the folder was seen missing (the mount listed
//!   `mount_root_missing`, by the scans' note or, after a start, by the
//!   stored listing). The folder made at the place afterwards is the
//!   person's (the lead's ruling of 2026-12-02: "full or empty, is
//!   theirs"), listed `mount_place_taken`, and nothing is sent or
//!   removed on Hearth. Before, the look at the folder found it empty
//!   and took it for the mount's (the rule's "the person emptied it"),
//!   and then the end hung on which news came: news of the folder above
//!   alone, or of the folder alone, left the mount listed
//!   `mount_root_missing` only, the share's files on Hearth and not on
//!   the device, nothing covering them; news of both deleted them on
//!   Hearth. Neither written reading.
//! - It did not look: limit 1 as written. The empty folder reads as the
//!   mount's folder emptied: its files are the person's removals, behind
//!   R1's question over the line. Before, news of the folder above alone
//!   took the folder for the mount's under its number and never read it:
//!   the pictures of the files stood as if on the disk, nothing went,
//!   nothing was listed.
//!
//! Every way the watcher can tell it is tried: the folder above alone
//! (inotify's own news of a folder removed and made in it), the folder
//! alone, and both.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

/// What the engine lists, as (kind, path).
fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("ok")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// Which folders the watcher tells of.
#[derive(Clone, Copy, Debug)]
enum News {
    /// The folder above the share's folder (the sync root) alone.
    Above,
    /// The share's folder alone.
    Folder,
    /// Both.
    Both,
}

const EVERY_NEWS: [News; 3] = [News::Above, News::Folder, News::Both];

fn tell(e: &mut Engine<MemStore>, news: News) {
    if !matches!(news, News::Folder) {
        e.notify(Event::FolderChanged(LocalPath::root()));
    }
    if !matches!(news, News::Above) {
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    }
}

/// A device synced to the share `Team` (trash, versions, every right),
/// holding `n` files of other people's, on a volume that hands freed
/// numbers out again, without birth times unless `birth`.
fn synced_share_on(seed: u64, n: usize, birth: bool) -> (World, Engine<MemStore>, Vec<String>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.fs.reuse_freed_ids();
    w.fs.birth_times = birth;
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.mount_mut("team:1").perms = 31;
    let names: Vec<String> = (0..n).map(|i| format!("f{i:02}.txt")).collect();
    for (i, nm) in names.iter().enumerate() {
        w.remote
            .client_write(&["Team", nm.as_str()], format!("c{i}").as_bytes());
    }
    settle(&mut w, &mut e);
    assert_eq!(w.fs.user_files().len(), n);
    (w, e, names)
}

/// `synced_share_on` without birth times.
fn synced_share(seed: u64, n: usize) -> (World, Engine<MemStore>, Vec<String>) {
    synced_share_on(seed, n, false)
}

/// The person deletes the share's folder; the engine reads it gone.
fn delete_seen(w: &mut World, e: &mut Engine<MemStore>, news: News) -> Option<u128> {
    let old = w.fs.file_id_at(&["Team"]);
    w.fs.remove(&["Team"]);
    tell(e, news);
    settle(w, e);
    let l = listed(e);
    assert_eq!(
        l,
        vec![(ProblemKind::MountRootMissing, "Team".to_string())],
        "the delete was seen"
    );
    old
}

/// The share's files are all on Hearth, nothing was sent since `before`,
/// and both listings of the ruling are there.
fn assert_the_persons_and_untouched(w: &World, e: &Engine<MemStore>, before: usize, n: usize) {
    // Every request of the fake Hearth that changes its files.
    const WRITES: [&str; 8] = [
        "create_file",
        "replace_content",
        "make_folder",
        "move",
        "copy",
        "delete_file",
        "delete_folder",
        "upload_start",
    ];
    let sent = &w.remote.log[before..];
    assert!(
        !sent.iter().any(|r| WRITES.contains(&r.as_str())),
        "{sent:?}"
    );
    assert_eq!(w.remote.files().len(), n, "{sent:?}");
    let l = listed(e);
    assert!(
        l.contains(&(ProblemKind::MountRootMissing, "Team".into())),
        "{l:?}"
    );
    assert!(
        l.contains(&(ProblemKind::MountPlaceTaken, "Team".into())),
        "{l:?}"
    );
}

/// Seen missing, then made again empty under the old number: the
/// person's folder, both listings, nothing sent, the share's files stay
/// on Hearth. Fails before with every kind of news (one listing only,
/// or the files deleted on Hearth).
#[test]
fn without_birth_times_a_shares_folder_seen_missing_then_made_again_empty_is_the_persons() {
    for (i, news) in EVERY_NEWS.into_iter().enumerate() {
        for later in EVERY_NEWS {
            let seed = 61_200 + 3 * i as u64;
            let (mut w, mut e, _) = synced_share(seed, 3);
            let old = delete_seen(&mut w, &mut e, news);
            let before = w.remote.log.len();
            w.fs.mkdir_all(&["Team"]);
            assert_eq!(w.fs.file_id_at(&["Team"]), old, "the number was reused");
            tell(&mut e, later);
            settle(&mut w, &mut e);
            assert_the_persons_and_untouched(&w, &e, before, 3);
            assert_nothing_lost(&w, &[b"c0", b"c1", b"c2"]);
        }
    }
}

/// The twin over R1's line: sixty files, seen missing, made again empty.
/// Nothing is a removal, so nothing asks and nothing is sent.
#[test]
fn without_birth_times_a_large_shares_folder_seen_missing_then_made_again_empty_asks_nothing() {
    for news in EVERY_NEWS {
        let (mut w, mut e, _) = synced_share(61_220, 60);
        let old = delete_seen(&mut w, &mut e, News::Above);
        let before = w.remote.log.len();
        w.fs.mkdir_all(&["Team"]);
        assert_eq!(w.fs.file_id_at(&["Team"]), old, "the number was reused");
        tell(&mut e, news);
        let asked = super::e54_e61::run_to_question(&mut w, &mut e);
        assert!(asked.is_none(), "{news:?}: nothing to ask: {asked:?}");
        assert_the_persons_and_untouched(&w, &e, before, 60);
    }
}

/// Seen missing, then made again with a file under a name the share had:
/// the person's as well (the delete was read, so no name is evidence of
/// the share's folder). Before, the name made it the share's folder, and
/// the person's file replaced the share's on Hearth (limit 2's reading,
/// which is for a folder made again unseen).
#[test]
fn without_birth_times_a_shares_folder_seen_missing_then_made_again_with_an_old_name_is_the_persons()
 {
    for news in EVERY_NEWS {
        let (mut w, mut e, _) = synced_share(61_230, 3);
        let old = delete_seen(&mut w, &mut e, News::Above);
        let before = w.remote.log.len();
        w.fs.mkdir_all(&["Team"]);
        assert_eq!(w.fs.file_id_at(&["Team"]), old, "the number was reused");
        w.fs.write(&["Team", "f00.txt"], b"mine");
        tell(&mut e, news);
        settle(&mut w, &mut e);
        assert_the_persons_and_untouched(&w, &e, before, 3);
        assert_eq!(
            w.remote.read_path(&["Team", "f00.txt"]).as_deref(),
            Some(&b"c0"[..])
        );
        assert_eq!(
            w.fs.read_file(&["Team", "f00.txt"]).as_deref(),
            Some(&b"mine"[..])
        );
    }
}

/// Seen missing, the engine stopped, the folder made again empty, the
/// engine started: the stored listing says the delete was read, so the
/// folder is the person's after the start as well.
#[test]
fn without_birth_times_a_shares_folder_seen_missing_is_remembered_across_a_start() {
    let (mut w, mut e, _) = synced_share(61_240, 3);
    let old = delete_seen(&mut w, &mut e, News::Above);
    let store = e.into_store();
    let before = w.remote.log.len();
    w.fs.mkdir_all(&["Team"]);
    assert_eq!(w.fs.file_id_at(&["Team"]), old, "the number was reused");
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_the_persons_and_untouched(&w, &e, before, 3);
}

/// The neighbour that must not stop: the share's folder taken away whole
/// (here under a name sync leaves alone), read missing, and put back with
/// its files: a known child by number and content is still inside, so it
/// is the share's folder again, nothing listed, nothing sent. The same
/// with birth times. Before, with news of the folder above alone, the
/// mount stayed listed `mount_root_missing` for good on both volumes:
/// the folder found back was not planned again.
#[test]
fn a_shares_folder_seen_missing_and_put_back_whole_is_the_shares() {
    for (news, birth) in EVERY_NEWS.into_iter().flat_map(|n| [(n, false), (n, true)]) {
        let (mut w, mut e, _) = synced_share_on(61_250, 3, birth);
        w.fs.rename(&["Team"], &["Team.tmp"]);
        tell(&mut e, News::Above);
        settle(&mut w, &mut e);
        assert_eq!(
            listed(&e),
            vec![(ProblemKind::MountRootMissing, "Team".to_string())]
        );
        let before = w.remote.log.len();
        w.fs.rename(&["Team.tmp"], &["Team"]);
        tell(&mut e, news);
        settle(&mut w, &mut e);
        assert!(listed(&e).is_empty(), "{news:?} {birth}: {:?}", listed(&e));
        assert_eq!(w.remote.files().len(), 3);
        assert!(
            !w.remote.log[before..]
                .iter()
                .any(|r| r.starts_with("delete") || r == "create_file"),
            "{news:?} {birth}: {:?}",
            &w.remote.log[before..]
        );
        assert_converged(&w, &e);
    }
}

/// Not seen: deleted and made again empty between two looks. Limit 1 as
/// written: the files are the person's removals and leave Hearth into
/// the share's trash, whatever news comes. Before, news of the folder
/// above alone left the folder unread and the two sides apart with
/// nothing listed.
#[test]
fn without_birth_times_a_shares_folder_made_again_empty_unseen_reads_as_emptied() {
    for news in EVERY_NEWS {
        let (mut w, mut e, _) = synced_share(61_260, 3);
        let old = w.fs.file_id_at(&["Team"]);
        w.fs.remove(&["Team"]);
        w.fs.mkdir_all(&["Team"]);
        assert_eq!(w.fs.file_id_at(&["Team"]), old, "the number was reused");
        tell(&mut e, news);
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_empty(&w.remote.files());
        assert_nothing_lost(&w, &[b"c0", b"c1", b"c2"]);
        assert_converged(&w, &e);
    }
}

/// The twin over R1's line, unseen: the engine asks before the first
/// removal, whatever news comes, and nothing has left Hearth.
#[test]
fn without_birth_times_a_large_shares_folder_made_again_empty_unseen_asks_first() {
    for news in EVERY_NEWS {
        let (mut w, mut e, _) = synced_share(61_270, 110);
        let old = w.fs.file_id_at(&["Team"]);
        w.fs.remove(&["Team"]);
        w.fs.mkdir_all(&["Team"]);
        assert_eq!(w.fs.file_id_at(&["Team"]), old, "the number was reused");
        tell(&mut e, news);
        let asked = super::e54_e61::run_to_question(&mut w, &mut e);
        assert!(
            asked.is_some(),
            "{news:?}: R1 asks before the first removal"
        );
        assert_eq!(w.remote.files().len(), 110, "nothing has left Hearth");
    }
}
