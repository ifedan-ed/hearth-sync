//! Regressions for the simulator's fresh range 23200 to 24399, each named
//! after the cause it keeps and the seeds that found it.
//!
//! - Seeds 23805 and 23589: a write refused 412 `epoch` from a transfer's
//!   step resyncs its mount (`resync_without_history`), and the resync
//!   clears the temporary file of every other download of the mount
//!   (`drop_held_of_mount`). That removal went out under the transfer's
//!   own footprint (rule 2 of the durability boundary), which covers only
//!   the step's own item: the other download's progress rows, written by
//!   its own step and not yet durable, were on the very file removed. A
//!   power cut then kept the removal and lost the rows, which still named
//!   the file the next start would resume from.
//!
//! Every world here has the witness of the store's durability on its disk
//! and Hearth (`setup`, `new_store`): the witness fails a run whose call
//! goes ahead of a batch it depends on.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::env::Clock;
use crate::names::LocalPath;
use crate::store::Store;
use crate::testkit::Fault;
use crate::tree::{OpKind, OpState};

/// Seeds 23805 (an upload with a session) and 23589 (a small file's
/// replace): the write of an edited file was refused once for a moment
/// (503) and waits for its next try; meanwhile a download is between two
/// of its ranges, its last range's rows not yet durable. Hearth is
/// restored, the write's next try is refused 412 `epoch`, and the resync
/// clears the download's temporary file: it must make those rows durable
/// first. Before the fix the witness failed the run at the disk's
/// `remove_temp` on the download's temporary file. Each size of the
/// edited file is tried (`small_file_max` is 8: up to it a replace, above
/// it a session), and the restore is put at each such moment in turn; the
/// scene must be met at least once for each.
#[test]
fn fresh_23805_a_resync_from_a_transfer_step_clears_another_downloads_temp_after_its_rows() {
    for (edit, first) in [(&b"c19"[..], "replace_content"), (&[b'y'; 40][..], "upload_start")] {
        let mut met = 0;
        for k in 0..12 {
            let mut cfg = World::config(VolumeRules::LINUX);
            cfg.range_size = 4;
            cfg.small_file_max = 8;
            let mut w = World::new(23_805 + k, VolumeRules::LINUX);
            let store = new_store(&mut w);
            w.remote.client_write(&["f3.txt"], b"c1");
            w.remote.client_write(&["d1", "f7.txt"], b"c5");
            let mut e = Engine::new(store, cfg).expect("valid settings");
            settle(&mut w, &mut e);
            w.remote
                .faults
                .push_back(Fault::RefuseRequest(first.into(), 503, "unavailable".into()));
            w.remote.client_write(&["d1", "f7.txt"], &[b'x'; 64]);
            w.fs.write(&["f3.txt"], edit);
            e.notify(Event::FolderChanged(LocalPath::root()));
            e.notify(Event::RemoteHint);
            // The moments the scene needs: the write refused and waiting,
            // the download between two ranges with its last range's rows
            // pending. The restore lands at the k-th of them, and the
            // clock moves past the write's wait, so that its next try
            // comes before the download's next range.
            let mut seen = 0;
            let mut fired = false;
            for _ in 0..BOUND {
                let ops = e.store().ops().expect("readable");
                let downloading = ops
                    .iter()
                    .any(|o| o.kind == OpKind::Download && o.state == OpState::Transferring);
                let write_waits = ops
                    .iter()
                    .any(|o| matches!(o.kind, OpKind::Upload | OpKind::UploadNew));
                if downloading
                    && write_waits
                    && w.remote.faults.is_empty()
                    && e.store().unsynced_batches() > 0
                    && w.remote.log.last().is_some_and(|r| r == "read")
                {
                    if seen == k {
                        w.remote.new_epoch("e2");
                        let later = w.clock.now_ns() + 3_600_000_000_000;
                        w.clock.set(later);
                        fired = true;
                        break;
                    }
                    seen += 1;
                }
                if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                    e.wait_remote(&mut w.env(), 0).expect("no store failure");
                }
            }
            if !fired {
                continue;
            }
            met += 1;
            settle(&mut w, &mut e);
            assert_converged(&w, &e);
            assert_nothing_lost(&w, &[b"c1", edit, &[b'x'; 64]]);
        }
        assert!(met > 0, "the scene was never met for {first}");
    }
}
