//! Errors classified once, in one place (docs/sync.md 3.10), and the
//! backoff of retries.
//!
//! Every failure of a request or a disk call becomes one of five answers:
//! retry soon, wait for a change (and list the item), plan again, resync
//! the mounts a write was planned on (412 `epoch`), or stop the root. Code that meets an error asks here and acts on the answer; it
//! never decides by a status number of its own.
//!
//! A full local disk is a wait for one item, not a stop of the root: only
//! what does not fit is held back and listed, everything else syncs on
//! (I10; docs/decisions.md, "A full disk holds back items, not the
//! engine").

use crate::fs::FsError;
use crate::remote::{ErrorCode, RemoteError};
use crate::tree::ProblemKind;

/// What to do about a failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Network down, timeout, 5xx, 429: back off and try again; the
    /// request is safe to repeat (sync-api.md 8.5). `after_s` is Hearth's
    /// `Retry-After` when given.
    Retry {
        /// Hearth's `Retry-After`, in seconds.
        after_s: Option<u64>,
    },
    /// Locked, over quota, refused, infected, a name Hearth refuses: list
    /// the item and leave it until it, its lock, the quota or the rights
    /// change. The slow timer tries again only what waits for a lock, a
    /// full quota or an unavailable scan (R25, R46,
    /// `ProblemKind::retried_by_slow_timer`); a refusal (`refused`,
    /// `e2ee_required`) waits for a change, never for the timer.
    WaitForChange(ProblemKind, String),
    /// 412, 404, 409 and the like: Hearth or the disk is not what was
    /// assumed. Drop the operation, take in what the answer says, plan
    /// again.
    Replan,
    /// 412 `epoch` (sync-api.md 8.1, 6.8; changelog (l)): Hearth was
    /// restored from a backup since the write was planned, and nothing
    /// changed. The plan was made in a past the server no longer has, so
    /// no condition of it can be trusted: the operation is dropped, and
    /// every mount whose epoch the write carried is resynced without its
    /// base and its held ids, as after 410 `epoch`. The refusal carries
    /// no entry, and none is taken in.
    Resync,
    /// Signed out, refused client, root gone: stop the whole root and say
    /// why; touch nothing. A full disk is not among them: it holds back
    /// only the item that does not fit (I10; `ProblemKind::NoSpace`).
    Stop(StopReason),
}

/// Why a failure stops the root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// 401 or the account disabled.
    SignedOut(String),
    /// 403 `client_refused`.
    ClientRefused(String),
    /// 403 `forbidden` to a request that is not about one item (hello,
    /// the mounts, the feed, the wait, the ack): the credentials do not
    /// open the sync API, as a guest's do not (14.1, 3.5).
    Forbidden(String),
    /// 400 `sync_api_*`.
    ApiVersion,
    /// Another `X-Hearth-Instance`.
    InstanceChanged(String),
    /// The sync root is not there.
    RootUnavailable,
}

/// The answer for a failed request that is not about one item: hello,
/// the mounts, a feed page or listing, the wait, the ack. As
/// `classify_remote`, but a 403 `forbidden` stops the root and shows
/// Hearth's message (14.1: "a bug, except for a guest: stop and show the
/// message"; in both cases nothing can be read, and a backoff would ask
/// for ever with nobody told). On an item's own request the same code is
/// listed with that item (R34).
#[must_use]
pub fn classify_feed(e: &RemoteError) -> Failure {
    match e {
        RemoteError::Api(a) if a.code == ErrorCode::Forbidden => {
            Failure::Stop(StopReason::Forbidden(a.message.clone()))
        }
        _ => classify_remote(e),
    }
}

/// The answer for a failed request.
#[must_use]
pub fn classify_remote(e: &RemoteError) -> Failure {
    let api = match e {
        RemoteError::Lost(_) | RemoteError::NotSent(_) => {
            return Failure::Retry { after_s: None };
        }
        RemoteError::InstanceChanged(id) => {
            return Failure::Stop(StopReason::InstanceChanged(id.clone()));
        }
        RemoteError::Api(a) => a,
    };
    let msg = api.message.clone();
    match &api.code {
        ErrorCode::Throttled | ErrorCode::ServerError | ErrorCode::Unavailable => Failure::Retry {
            after_s: api.retry_after_s,
        },
        ErrorCode::Unauthorized | ErrorCode::DeviceRevoked | ErrorCode::AccountDisabled => {
            Failure::Stop(StopReason::SignedOut(msg))
        }
        ErrorCode::ClientRefused => Failure::Stop(StopReason::ClientRefused(msg)),
        ErrorCode::SyncApi => Failure::Stop(StopReason::ApiVersion),
        ErrorCode::Locked => {
            let who = api.details.lock.as_ref().map_or_else(
                || "locked".into(),
                |l| format!("locked by {} ({})", l.by, l.kind),
            );
            Failure::WaitForChange(ProblemKind::Locked, who)
        }
        ErrorCode::Quota => Failure::WaitForChange(ProblemKind::Quota, msg),
        ErrorCode::NoPermission => Failure::WaitForChange(ProblemKind::ReadOnly, msg),
        // Changelog (p): the local folder stays and is listed with Hearth's
        // reason; it is tried again when it changes, and once at each
        // `policy` item of the home mount's feed (changelog (q)).
        ErrorCode::E2eeRequired => Failure::WaitForChange(ProblemKind::E2eeRequired, msg),
        ErrorCode::Infected => Failure::WaitForChange(ProblemKind::Infected, msg),
        // R46: listed `refused:scan_unavailable`, and tried again by the
        // slow timer alone; never a backoff loop at a settled point.
        ErrorCode::ScanUnavailable => Failure::WaitForChange(ProblemKind::ScanUnavailable, msg),
        ErrorCode::NameRefused => Failure::WaitForChange(
            ProblemKind::NameRefused,
            api.details.reason.clone().unwrap_or(msg),
        ),
        ErrorCode::HashMismatch => Failure::WaitForChange(ProblemKind::HashMismatch, msg),
        // `kept_folder` reaches here only from a step that does not bring
        // the item back itself: a delete's synced rows are dropped so the
        // folder comes down again (`Engine::drop_kept_delete`) and a move
        // is undone (`Engine::refused_moves`) where they are refused.
        ErrorCode::MountRoot
        | ErrorCode::CrossStorage
        | ErrorCode::Crypt
        | ErrorCode::KeptFolder => {
            Failure::WaitForChange(ProblemKind::Refused, format!("{:?}: {msg}", api.code))
        }
        // 8.1: this device has sent `X-Hearth-Epoch` before and a write
        // went without it. The engine's own fault (its record of having
        // sent it was lost, as with a lost database): listed, never sent
        // again as it was; the executor records the header as owed first,
        // so the next try of the item carries it.
        ErrorCode::PreconditionRequired if api.details.condition.as_deref() == Some("epoch") => {
            Failure::WaitForChange(
                ProblemKind::Refused,
                "Hearth holds this device to sending its restore epochs, and a write went \
                 without them; the next try sends them"
                    .into(),
            )
        }
        ErrorCode::Precondition
        | ErrorCode::NotFound
        | ErrorCode::Exists
        | ErrorCode::IsFolder
        | ErrorCode::NotFolder
        | ErrorCode::IntoItself
        | ErrorCode::HashUnknown
        | ErrorCode::UploadGone
        | ErrorCode::UploadMismatch
        | ErrorCode::UploadIncomplete
        | ErrorCode::UploadFinished
        | ErrorCode::TooLarge
        | ErrorCode::Range
        | ErrorCode::CursorExpired
        | ErrorCode::PageInvalid
        // Block transfer's own refusals (21.5, 21.7): the executor falls
        // back to the whole file at once; met anywhere else, the item is
        // planned again, which sends it whole.
        | ErrorCode::BlocksUnsupported
        | ErrorCode::ManifestInvalid
        | ErrorCode::BlocksMissing => Failure::Replan,
        ErrorCode::Epoch => Failure::Resync,
        // A request this client got wrong: a bug. List it, never loop.
        ErrorCode::BadRequest
        | ErrorCode::DeviceRequired
        | ErrorCode::Forbidden
        | ErrorCode::LengthRequired
        | ErrorCode::Invalid
        | ErrorCode::Chunk
        | ErrorCode::PreconditionRequired => Failure::WaitForChange(
            ProblemKind::Refused,
            format!("refused as a faulty request ({:?}): {msg}", api.code),
        ),
        // An unknown code is acted on by its status class (1.8).
        ErrorCode::Unknown(code) => {
            if api.status >= 500 || api.status == 429 {
                Failure::Retry {
                    after_s: api.retry_after_s,
                }
            } else {
                Failure::WaitForChange(ProblemKind::Refused, format!("{code}: {msg}"))
            }
        }
    }
}

/// Whether an error code says that the entry, the condition, the place or
/// the lock a request met is not as the engine assumed when it sent it: a
/// refusal the same request would meet again until Hearth's state is read
/// anew (E23). 412 `precondition` and `epoch`, 404, 409 for a place taken
/// or of the wrong kind, 422 `hash_unknown`, and 423 `locked` (a lock's
/// end comes with no number, 6.2). Not the codes of a transfer's own life
/// (a session gone, a range, a cursor), whose repeat is a new session or
/// read and not the same request.
///
/// The one list: the executor holds such a request until the entry is
/// read again, a step that met one ends durable (`engine::noting`), and
/// the test kit's watch counts a repeat of one (review 2026-11-29 delta,
/// F3 and F13: two copies of the list had drifted apart).
#[must_use]
pub fn refuses_the_assumed_state(code: &ErrorCode) -> bool {
    matches!(
        code,
        ErrorCode::Precondition
            | ErrorCode::Epoch
            | ErrorCode::NotFound
            | ErrorCode::Exists
            | ErrorCode::IsFolder
            | ErrorCode::NotFolder
            | ErrorCode::IntoItself
            | ErrorCode::HashUnknown
            | ErrorCode::Locked
    )
}

/// Whether a refusal lists the item for R46's slow retry: 423 `locked`,
/// 507 `quota` and 503 `scan_unavailable`, each tried again at most once a
/// period (and a lock once more at its `until`). The listing is what holds
/// the item to that across a start, so a step that met one ends durable
/// (`engine::noting`), as a step that met a code of E23 does: lost in a
/// power cut, the next start sent the same write again at once (review
/// 2026-11-30 delta, G5).
#[must_use]
pub fn waits_for_the_slow_retry(code: &ErrorCode) -> bool {
    matches!(
        code,
        ErrorCode::Locked | ErrorCode::Quota | ErrorCode::ScanUnavailable
    )
}

/// The answer for a failed disk call.
#[must_use]
pub fn classify_fs(e: &FsError) -> Failure {
    match e {
        FsError::NotFound | FsError::Exists | FsError::NotAFolder | FsError::NotEmpty => {
            Failure::Replan
        }
        FsError::PermissionDenied => Failure::WaitForChange(
            ProblemKind::Denied,
            "the system refused access to this item".into(),
        ),
        FsError::NameNotHoldable => Failure::WaitForChange(
            ProblemKind::NameNotHoldable,
            "this device cannot hold the name".into(),
        ),
        FsError::InUse | FsError::Io(_) => Failure::Retry { after_s: None },
        // I10: the item waits for room; the feed, the wait, uploads,
        // moves and removals go on, and a removal Hearth asks for may be
        // what frees the room.
        FsError::NoSpace => Failure::WaitForChange(
            ProblemKind::NoSpace,
            "waiting for space: the disk is too full for this item".into(),
        ),
        FsError::RootUnavailable => Failure::Stop(StopReason::RootUnavailable),
        // Finding 17: a volume mounted inside the sync root. The item is
        // left where it is, listed (I10); nothing is copied across.
        FsError::CrossVolume => Failure::WaitForChange(
            ProblemKind::OtherVolume,
            "on another volume than the sync root's engine folder; not synced".into(),
        ),
    }
}

/// The delay before the `attempt`-th retry (from 1): exponential from
/// `base_ms`, capped at `cap_ms`, with the upper half drawn at random so
/// many devices do not retry in step. `Retry-After` is a floor.
#[must_use]
pub fn backoff_ms(
    attempt: u32,
    base_ms: u64,
    cap_ms: u64,
    random: u64,
    after_s: Option<u64>,
) -> u64 {
    let exp = base_ms.saturating_mul(1u64 << attempt.saturating_sub(1).min(30));
    let d = exp.min(cap_ms).max(1);
    let jittered = d / 2 + random % (d / 2 + 1);
    let floor = after_s.unwrap_or(0).saturating_mul(1000);
    jittered.max(floor)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::{ApiError, Details};

    fn api(status: u16, code: &str) -> RemoteError {
        RemoteError::Api(Box::new(ApiError {
            status,
            code: ErrorCode::parse(code, status),
            message: "m".into(),
            details: Details::default(),
            retry_after_s: Some(7),
        }))
    }

    #[test]
    fn the_four_classes() {
        assert_eq!(
            classify_remote(&RemoteError::Lost("cut".into())),
            Failure::Retry { after_s: None }
        );
        assert_eq!(
            classify_remote(&RemoteError::NotSent("refused".into())),
            Failure::Retry { after_s: None }
        );
        assert_eq!(
            classify_remote(&api(503, "unavailable")),
            Failure::Retry { after_s: Some(7) }
        );
        assert_eq!(
            classify_remote(&api(429, "throttled")),
            Failure::Retry { after_s: Some(7) }
        );
        assert!(matches!(
            classify_remote(&api(423, "locked")),
            Failure::WaitForChange(ProblemKind::Locked, _)
        ));
        assert!(matches!(
            classify_remote(&api(507, "quota")),
            Failure::WaitForChange(ProblemKind::Quota, _)
        ));
        assert_eq!(classify_remote(&api(412, "precondition")), Failure::Replan);
        // A write planned in a past a restore took away (8.1, 6.8).
        assert_eq!(classify_remote(&api(412, "epoch")), Failure::Resync);
        assert_eq!(classify_remote(&api(404, "not_found")), Failure::Replan);
        assert_eq!(classify_remote(&api(409, "exists")), Failure::Replan);
        assert!(matches!(
            classify_remote(&api(401, "unauthorized")),
            Failure::Stop(StopReason::SignedOut(_))
        ));
        // A guest's 403 (review note 25): an item's request lists it, a
        // request of the whole root stops it.
        assert!(matches!(
            classify_remote(&api(403, "forbidden")),
            Failure::WaitForChange(ProblemKind::Refused, _)
        ));
        assert!(matches!(
            classify_feed(&api(403, "forbidden")),
            Failure::Stop(StopReason::Forbidden(_))
        ));
        assert_eq!(classify_feed(&api(412, "precondition")), Failure::Replan);
        // Unknown codes by status class, never success.
        assert!(matches!(
            classify_remote(&api(599, "new_thing")),
            Failure::Retry { .. }
        ));
        assert!(matches!(
            classify_remote(&api(418, "new_thing")),
            Failure::WaitForChange(ProblemKind::Refused, _)
        ));
        // A 428 decided by `details.condition`, never by the message.
        let mut missing_epoch = api(428, "precondition_required");
        if let RemoteError::Api(a) = &mut missing_epoch {
            a.details.condition = Some("epoch".into());
        }
        assert!(matches!(
            classify_remote(&missing_epoch),
            Failure::WaitForChange(ProblemKind::Refused, why) if why.contains("epochs")
        ));
        assert!(matches!(
            classify_remote(&api(428, "precondition_required")),
            Failure::WaitForChange(ProblemKind::Refused, why) if why.contains("faulty")
        ));
        // A full disk holds back the item, never the root (I10).
        assert!(matches!(
            classify_fs(&FsError::NoSpace),
            Failure::WaitForChange(ProblemKind::NoSpace, _)
        ));
    }

    #[test]
    fn backoff_grows_caps_and_obeys_retry_after() {
        let a = backoff_ms(1, 1000, 300_000, 0, None);
        assert_eq!(a, 500);
        let b = backoff_ms(4, 1000, 300_000, u64::MAX, None);
        assert!((4000..=8000).contains(&b), "{b}");
        let c = backoff_ms(40, 1000, 300_000, 12345, None);
        assert!((150_000..=300_000).contains(&c));
        assert_eq!(backoff_ms(1, 1000, 300_000, 0, Some(60)), 60_000);
    }
}
