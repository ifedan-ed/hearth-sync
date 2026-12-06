//! The lead's open point after seed 23187 (its fix covered a file): a
//! folder made on the device, whose making waits, is made on Hearth by
//! another device first. Once the device has read the feed that brings
//! Hearth's folder of the same name, its own making may not be sent: the
//! two are one folder by 3.5's creation row (merged, no request).

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;

const MADE: [&str; 4] = ["d0", "d1", "d2", "d3"];

fn folder_heard_before_sent(seed: u64, k: usize) {
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["a", "f.txt"], b"f")]);
    for name in MADE {
        w.fs.mkdir_all(&["a", name]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["a"])));
    for _ in 0..k {
        let _ = step_or_wake(&mut w, &mut e);
    }
    let from = w.remote.log.len();
    for name in MADE {
        if w.remote.id_at(&["a", name]).is_none() {
            w.remote.client_mkdir(&["a", name]);
        }
    }
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let after = &w.remote.log[from..];
    if let Some(heard) = after.iter().position(|r| r == "changes") {
        let sent: Vec<&String> = after[heard..]
            .iter()
            .filter(|r| *r == "make_folder")
            .collect();
        assert!(
            sent.is_empty(),
            "k={k}: a folder made after the feed brought Hearth's folder of its name: {sent:?}\n{after:?}"
        );
    }
    assert!(
        !w.fs.user_files().keys().any(|p| p.contains(" (conflict ")),
        "k={k}: a conflict copy {:?}",
        w.fs.user_files()
    );
    assert_converged(&w, &e);
}

#[test]
fn a_folder_making_heard_on_hearth_before_it_is_sent_is_merged() {
    for k in 0..40 {
        folder_heard_before_sent(23_190, k);
    }
}
