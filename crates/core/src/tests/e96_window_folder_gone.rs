//! E96, the other two placings out of the engine's temporary name: a
//! replaced file kept as a conflict copy, and a file a removal puts back,
//! when the folder they go into is no longer where the tree has it.
//!
//! Each holds bytes of the person's under the engine's temporary name
//! (the window of R24). Whatever happens to the folder meanwhile, those
//! bytes must end at a name the person can see, the engine must rest,
//! and nothing may be sent to Hearth that deletes them.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;

/// The person's save.
const EDIT: &[u8] = b"the person's edit";

/// What the person did to the folder while the file was under the
/// temporary name.
#[derive(Clone, Copy, Debug)]
enum Gone {
    /// Moved it to another name.
    Moved,
    /// Removed it, with what was in it.
    Removed,
}

/// `d/f.txt` synced, and `change` made on Hearth. A program that holds
/// the file open saves into it (`EDIT`) right after the engine's call
/// `taken_by` took it to the temporary name, so only the content read
/// there tells it from the synced file. Runs until the `nth`
/// `rename_noreplace` after the change (the placing out of the temporary
/// name) fails once, then the person does `gone` to the folder `d`, and
/// the engine goes on to rest.
fn window_cut(
    seed: u64,
    change: fn(&mut World),
    taken_by: &'static str,
    nth: usize,
    gone: Gone,
) -> (World, Engine<MemStore>, usize) {
    let scene = |seed| {
        let (mut w, e) = synced(
            seed,
            VolumeRules::LINUX,
            &[(&["d", "f.txt"], b"synced content"), (&["keep.txt"], b"k")],
        );
        w.fs.edit_after_call = Some((taken_by, EDIT.to_vec()));
        change(&mut w);
        (w, e)
    };
    // Uncut, to find the call.
    let at = {
        let (mut w, mut e) = scene(seed);
        let before = w.fs.calls.len();
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        let renames: Vec<usize> = (before..w.fs.calls.len())
            .filter(|i| w.fs.calls[*i] == "rename_noreplace")
            .collect();
        *renames
            .get(nth)
            .unwrap_or_else(|| panic!("no such rename: {:?}", &w.fs.calls[before..]))
    };
    let (mut w, mut e) = scene(seed);
    w.fs.fail_at = Some((at, crate::fs::FsError::Io("cut".into())));
    e.notify(Event::RemoteHint);
    for _ in 0..BOUND {
        if w.fs.fail_at.is_none() {
            break;
        }
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
    assert!(w.fs.fail_at.is_none(), "the cut was met");
    assert!(w.fs.edit_after_call.is_none(), "the save landed");
    match gone {
        Gone::Moved => w.fs.rename(&["d"], &["elsewhere"]),
        Gone::Removed => {
            for f in w.fs.user_files().keys() {
                if let Some(name) = f.strip_prefix("d/") {
                    w.fs.remove(&["d", name]);
                }
            }
            w.fs.remove(&["d"]);
        }
    }
    let from = w.remote.log.len();
    e.notify(Event::FolderChanged(LocalPath::root()));
    let r = crate::testkit::run_to_idle(&mut e, &mut w, 5_000).expect("no store failure");
    assert!(
        matches!(r, crate::testkit::Settled::Idle { .. }),
        "{gone:?}: {r:?}\nasked {:?}\non the disk {:?}\n{:#?}",
        &w.remote.log[from..],
        w.fs.files()
            .iter()
            .map(|f| f.path.clone())
            .collect::<Vec<_>>(),
        e.observe().expect("observable").problems
    );
    w.clock.advance(3_600_000_000_000);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    (w, e, from)
}

/// The person's edit is on the device, whole, at a name they can find:
/// in their folders, or in `.hearthsync/recovered/`, listed there. Never
/// left under the engine's temporary name.
fn the_edit_is_kept_where_it_can_be_found(w: &World, e: &Engine<MemStore>) -> bool {
    let in_their_folders = w.fs.user_files().values().any(|b| b == EDIT);
    let below = |f: &crate::guarantees::DiskFile, place: &str| {
        f.path.0.first().and_then(|n| n.as_str()) == Some(".hearthsync")
            && f.path.0.get(1).and_then(|n| n.as_str()) == Some(place)
    };
    let recovered =
        w.fs.files()
            .iter()
            .any(|f| below(f, "recovered") && f.hash == Hash::of(EDIT))
            && e.observe()
                .expect("observable")
                .problems
                .iter()
                .any(|p| p.kind == crate::tree::ProblemKind::Recovered);
    let under_temp = w.fs.files().iter().any(|f| below(f, "tmp"));
    (in_their_folders || recovered) && !under_temp
}

/// A removal's put-back: Hearth deleted the file; the removal takes it
/// to the temporary name, a save lands in it there, the check finds it
/// is not the synced content, and it is to be put back; that rename is
/// cut, and the folder goes.
#[test]
fn e96_a_file_a_removal_puts_back_survives_its_folder_going() {
    for gone in [Gone::Moved, Gone::Removed] {
        let (w, e, _) = window_cut(
            96_001,
            |w| w.remote.client_delete(&["d", "f.txt"]),
            "rename_noreplace",
            1,
            gone,
        );
        assert!(
            the_edit_is_kept_where_it_can_be_found(&w, &e),
            "{gone:?}: {:?}\n{:#?}",
            w.fs.files()
                .iter()
                .map(|f| f.path.clone())
                .collect::<Vec<_>>(),
            e.observe().expect("observable").problems
        );
        assert_nothing_lost(&w, &[EDIT]);
    }
}

/// A conflict copy's placing: Hearth replaced the file; the download is
/// exchanged with it, a save lands in the replaced file under the
/// temporary name, and it is to be placed beside as a conflict copy;
/// that rename is cut, and the folder goes.
#[test]
fn e96_a_conflict_copy_to_be_placed_survives_its_folder_going() {
    for gone in [Gone::Moved, Gone::Removed] {
        let (w, e, _) = window_cut(
            96_002,
            |w| {
                w.remote
                    .client_write(&["d", "f.txt"], b"Hearth's new content");
            },
            "exchange",
            0,
            gone,
        );
        assert!(
            the_edit_is_kept_where_it_can_be_found(&w, &e),
            "{gone:?}: {:?}\n{:#?}",
            w.fs.files()
                .iter()
                .map(|f| f.path.clone())
                .collect::<Vec<_>>(),
            e.observe().expect("observable").problems
        );
        assert_nothing_lost(&w, &[EDIT]);
    }
}
