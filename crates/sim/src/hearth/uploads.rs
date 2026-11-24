//! Upload sessions (sync-api.md 10): a fixed chunk size, a hash per chunk
//! and for the whole, conditions fixed at the start and checked again at
//! the finish, a finish that may answer 202 and can be asked again with
//! the same answer, expiry from the last activity, and a restart that puts
//! a finishing session back to open with its chunks.

use std::collections::BTreeMap;

use hearth_sync_core::ids::{Hash, RemoteId};
use hearth_sync_core::remote::{
    Details, Entry, FinishAnswer, RemoteResult, UploadSession, UploadStart, UploadState,
    UploadTarget,
};

use super::write::WriteKind;
use super::{Hearth, refuse, refuse0};

/// Where a session stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Stage {
    /// Accepting chunks.
    Open,
    /// Joining: answers 202 this many more times.
    Finishing(u32),
    /// Done: the same answer again for `uploadTtl`.
    Finished(Entry),
}

/// One session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upload {
    start: UploadStart,
    chunks: BTreeMap<u64, Vec<u8>>,
    stage: Stage,
    last_us: i64,
}

impl Upload {
    /// A restart of the server: a join in progress starts again later.
    pub(crate) fn restart(&mut self) {
        if matches!(self.stage, Stage::Finishing(_)) {
            self.stage = Stage::Open;
        }
    }

    fn count(&self) -> u64 {
        self.start.size.div_ceil(self.start.chunk_size)
    }

    fn view(&self) -> UploadSession {
        UploadSession {
            id: self.start.id.clone(),
            state: match &self.stage {
                Stage::Open => UploadState::Open,
                Stage::Finishing(_) => UploadState::Finishing,
                Stage::Finished(e) => UploadState::Finished(e.clone()),
            },
            chunks: self.chunks.keys().copied().collect(),
        }
    }
}

impl Hearth {
    fn session(&mut self, id: &str) -> RemoteResult<&mut Upload> {
        let now = self.time.now_us();
        let ttl = super::sim_limits().upload_ttl as i64 * 1_000_000;
        let expired = self
            .state
            .uploads
            .get(id)
            .is_none_or(|u| now - u.last_us > ttl);
        if expired {
            self.state.uploads.remove(id);
            return Err(refuse0(404, "upload_gone"));
        }
        let u = self.state.uploads.get_mut(id).expect("checked above");
        Ok(u)
    }

    /// The checks of a session's target that can be known before any byte
    /// (10.1), and again for good at the finish (10.5).
    fn target_checks(&self, s: &UploadStart) -> RemoteResult<()> {
        match &s.target {
            UploadTarget::Create { parent, name } => self
                .create_checks(parent, name, WriteKind::Content, s.size)
                .map(|_| ()),
            UploadTarget::Replace { file, condition } => {
                self.replace_checks(file, condition, s.size).map(|_| ())
            }
        }
    }

    /// 10.1.
    pub(crate) fn upload_start(&mut self, s: &UploadStart) -> RemoteResult<UploadSession> {
        let l = super::sim_limits();
        let id_ok = (8..=64).contains(&s.id.len())
            && s.id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if !id_ok
            || s.chunk_size < l.chunk_min
            || s.chunk_size > l.chunk_max
            || s.size.div_ceil(s.chunk_size) > l.chunks_max
        {
            return Err(refuse0(422, "invalid"));
        }
        let now = self.time.now_us();
        if let Ok(u) = self.session(&s.id) {
            if u.start == *s {
                u.last_us = now;
                return Ok(u.view());
            }
            return Err(refuse0(409, "upload_mismatch"));
        }
        self.target_checks(s)?;
        let u = Upload {
            start: s.clone(),
            chunks: BTreeMap::new(),
            stage: Stage::Open,
            last_us: now,
        };
        let view = u.view();
        self.state.uploads.insert(s.id.clone(), u);
        Ok(view)
    }

    /// 10.2: a chunk is stored whole or not at all.
    pub(crate) fn upload_chunk(
        &mut self,
        id: &str,
        n: u64,
        body: &[u8],
        hash: Hash,
    ) -> RemoteResult<()> {
        let now = self.time.now_us();
        let u = self.session(id)?;
        if matches!(u.stage, Stage::Finishing(_) | Stage::Finished(_)) {
            return Err(refuse0(409, "upload_finished"));
        }
        if n == 0 || n > u.count() {
            return Err(refuse0(422, "chunk_range"));
        }
        let expected = if n == u.count() {
            u.start.size - (n - 1) * u.start.chunk_size
        } else {
            u.start.chunk_size
        };
        if body.len() as u64 != expected {
            return Err(refuse0(422, "chunk_size"));
        }
        if Hash::of(body) != hash {
            return Err(refuse0(422, "hash_mismatch"));
        }
        u.chunks.insert(n, body.to_vec());
        u.last_us = now;
        Ok(())
    }

    /// 10.3.
    pub(crate) fn upload_status(&mut self, id: &str) -> RemoteResult<UploadSession> {
        Ok(self.session(id)?.view())
    }

    /// 10.5: joins, checks the whole hash and the conditions for good, then
    /// commits through the same step as a one-request write.
    pub(crate) fn upload_finish(&mut self, id: &str) -> RemoteResult<FinishAnswer> {
        let now = self.time.now_us();
        let slow = self.chance(20);
        let u = self.session(id)?;
        u.last_us = now;
        match &u.stage {
            Stage::Finished(e) => return Ok(FinishAnswer::Done(e.clone())),
            Stage::Finishing(k) if *k > 0 => {
                u.stage = Stage::Finishing(k - 1);
                return Ok(FinishAnswer::Finishing(1));
            }
            Stage::Open if slow => {
                u.stage = Stage::Finishing(1);
                return Ok(FinishAnswer::Finishing(1));
            }
            Stage::Open | Stage::Finishing(_) => {}
        }
        let missing: Vec<u64> = (1..=u.count())
            .filter(|n| !u.chunks.contains_key(n))
            .take(100)
            .collect();
        if !missing.is_empty() {
            u.stage = Stage::Open;
            return Err(refuse(
                409,
                "upload_incomplete",
                Details {
                    missing,
                    ..Details::default()
                },
            ));
        }
        let bytes: Vec<u8> = u.chunks.values().flatten().copied().collect();
        let start = u.start.clone();
        if Hash::of(&bytes) != start.hash {
            u.stage = Stage::Open;
            return Err(refuse0(422, "hash_mismatch"));
        }
        if let Err(e) = self.target_checks(&start) {
            let u = self.state.uploads.get_mut(id).expect("present above");
            if matches!(
                e.code(),
                Some(hearth_sync_core::remote::ErrorCode::Infected)
            ) {
                self.state.uploads.remove(id);
            } else {
                u.stage = Stage::Open;
            }
            return Err(e);
        }
        let entry = match &start.target {
            UploadTarget::Create { parent, name } => {
                let p = self.target_folder(parent)?;
                self.commit_create(
                    &p,
                    name,
                    hearth_sync_core::ids::Kind::File,
                    bytes,
                    start.mtime_us,
                    start.exec,
                )
            }
            UploadTarget::Replace { file, .. } => {
                let fid = parse_id(file)?;
                self.commit_replace(fid, bytes, start.mtime_us, Some(start.exec))
            }
        };
        if let Some(u) = self.state.uploads.get_mut(id) {
            u.stage = Stage::Finished(entry.clone());
        }
        Ok(FinishAnswer::Done(entry))
    }

    /// 10.6: 204 also when there is none.
    pub(crate) fn upload_abort(&mut self, id: &str) {
        let finished = self
            .state
            .uploads
            .get(id)
            .is_some_and(|u| matches!(u.stage, Stage::Finished(_)));
        if !finished {
            self.state.uploads.remove(id);
        } else if let Some(u) = self.state.uploads.get_mut(id) {
            // A finished session is only forgotten; its file stays.
            u.last_us = i64::MIN / 2;
        }
    }
}

fn parse_id(id: &RemoteId) -> RemoteResult<u64> {
    id.0.parse().map_err(|_| refuse0(404, "not_found"))
}

impl Hearth {
    /// What a session was started with (for the request log).
    pub fn session_start(&self, id: &str) -> Option<&UploadStart> {
        self.state.uploads.get(id).map(|u| &u.start)
    }
}
