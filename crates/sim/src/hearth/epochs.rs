//! The epoch on every write (sync-api.md 8.1, 8.2, 10.1, 10.5 and 14.2;
//! changelog 2026-11-27 (l), feature `epoch-writes`).
//!
//! An etag or a hash names a state of one entry, not the past the client
//! saw it in: after a restore the server holds the backup's versions with
//! their etags again, and a write planned before the restore would pass
//! its condition and overwrite what was restored (the simulator's E30).
//! So a client that sees `epoch-writes` in hello sends with every write
//! that changes a mount `X-Hearth-Epoch`, the epochs of the storages its
//! plan read, as it last applied them.
//!
//! Invariants:
//!
//! - The writes that take an epoch are 9.1 to 9.7 and an upload session's
//!   start and finish (`takes_epoch`); a chunk, a status and an abort
//!   change no mount and take none. (Block uploads, 21.5 and 21.7, are not
//!   simulated.)
//! - A header is one to eight epochs separated by commas, spaces around
//!   them allowed, each 1 to 64 characters of `[A-Za-z0-9_-]`; anything
//!   else is 400 `bad_request`. An epoch named that is no storage's
//!   present epoch at all is 412 `epoch` at once, before anything else of
//!   the request is read (an unknown id's 404 included).
//! - A device that has sent the header with a write once is held to it:
//!   from then on its write without the header is 428
//!   `precondition_required`, `details.condition` "epoch". The engine's
//!   `Details` has no `condition` field, so the message carries it
//!   (docs/sim.md, "Not simulated"). A device that never sent it writes
//!   exactly as before. Which devices sent it is the server's own record,
//!   outside `state`: a restore does not put it back (a device that sent
//!   it keeps sending it, and is held to it), a rebuilt instance starts
//!   without it.
//! - The epochs are judged first among the write's conditions, inside the
//!   one critical section of its entry (this server is one thread: nothing
//!   falls between the judgment and the effect, and no restore can either,
//!   which is 6.8's "new epochs wait for every write in its critical
//!   section"). A write is 412 `epoch`, with no entry in the refusal and
//!   nothing changed, exactly when an epoch it names is not that storage's
//!   present epoch (changelog (m)). An epoch is given to no other storage
//!   or lineage, so that is an epoch no storage has as its present one,
//!   and new epochs are made for every storage at once, so every write of
//!   a plan made before a restore names one.
//! - A storage the write touches whose epoch it did not name is not
//!   evidence of a restore (the plan did not read it, most often because
//!   someone moved the entry there since: the simulator's C1). It is
//!   judged by the write's ordinary conditions alone, and a failed one is
//!   the ordinary 412 `precondition` with the entry (8.4). So the
//!   storages a write touches play no part in the epoch's judgment.
//! - A session keeps the epochs its start carried (a start repeated with
//!   the same body keeps those of the first), and every finish judges
//!   them together with the finishing request's own: each epoch of either
//!   list must be its storage's present one (10.5, (m)). A join answered
//!   202 judges them again when it commits, so new epochs made while the
//!   body is joined refuse it (412 `epoch`, the session open).
use std::collections::BTreeSet;

use hearth_sync_core::remote::{ApiError, Details, ErrorCode, RemoteError, RemoteResult};

use super::{Hearth, Request, refuse0};

/// The feature hello names for it (section 2).
pub(super) const FEATURE: &str = "epoch-writes";

/// Who sends a request, and the `X-Hearth-Epoch` header it carries, as
/// the text of the header line (8.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caller<'a> {
    /// The device (its name in the run): 8.1's "a device that has sent
    /// the header once" is kept per device.
    pub device: &'a str,
    /// The header, if the request carries one.
    pub epoch: Option<&'a str>,
}

/// The epochs one header names, read as 8.1 says, or 400 `bad_request`.
pub(crate) fn parse_header(text: &str) -> RemoteResult<Vec<String>> {
    let named: Vec<String> = text.split(',').map(|e| e.trim().to_owned()).collect();
    let well_formed = |e: &String| {
        (1..=64).contains(&e.len())
            && e.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    };
    if named.len() > 8 || !named.iter().all(well_formed) {
        return Err(refuse0(400, "bad_request"));
    }
    Ok(named)
}

/// The refusal of a write planned in another past (14.2): no entry, so
/// the client takes nothing of that past for news.
fn epoch_refused() -> RemoteError {
    refuse0(412, "epoch")
}

impl Request {
    /// Whether the request is a write that takes an epoch (8.1's list).
    #[must_use]
    pub fn takes_epoch(&self) -> bool {
        self.is_write() || matches!(self, Request::UploadStart(_) | Request::BlocksStart(..))
    }
}

impl Hearth {
    /// The epoch checks that come before anything else of the request:
    /// the header's form, an epoch no storage has, and a device that
    /// leaves out what it sent before. The epochs named, when the request
    /// carries a header.
    pub(crate) fn epochs_at_once(
        &mut self,
        caller: &Caller<'_>,
        req: &Request,
    ) -> RemoteResult<Option<Vec<String>>> {
        if !req.takes_epoch() {
            return Ok(None);
        }
        let Some(text) = caller.epoch else {
            if self.epoch_senders.contains(caller.device) {
                return Err(RemoteError::Api(Box::new(ApiError {
                    status: 428,
                    code: ErrorCode::parse("precondition_required", 428),
                    message: "the epoch header is missing".to_owned(),
                    // 14.2: the condition a 428 found missing is in
                    // `details.condition`, which a client decides on.
                    details: Details {
                        condition: Some("epoch".to_owned()),
                        ..Details::default()
                    },
                    retry_after_s: None,
                })));
            }
            return Ok(None);
        };
        let named = parse_header(text)?;
        self.epoch_senders.insert(caller.device.to_owned());
        let present: BTreeSet<&str> = self
            .state
            .storages
            .values()
            .map(|s| s.epoch.as_str())
            .collect();
        if named.iter().any(|e| !present.contains(e.as_str())) {
            return Err(epoch_refused());
        }
        Ok(Some(named))
    }

    /// Whether every epoch in `named` is still a storage's present epoch;
    /// 412 `epoch` if one is not (8.1 since changelog (m)). The judgment
    /// of a session's epochs at its finish and at its join's commit,
    /// where a restore may have come since the start was answered.
    pub(crate) fn epochs_hold(&self, named: &[String]) -> RemoteResult<()> {
        let present = |e: &String| self.state.storages.values().any(|s| &s.epoch == e);
        if named.iter().all(present) {
            Ok(())
        } else {
            Err(epoch_refused())
        }
    }
}
