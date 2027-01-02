//! The places on Hearth where an entry may be this device's own creation
//! (`Engine::possible_own_echoes` says when), for the planner's questions
//! about single nodes.

use std::collections::BTreeMap;

use crate::ids::{Kind, NodeId, RemoteId};
use crate::tree::NodeRecord;

/// Each place, by its folder on Hearth, the kind made and the name sent
/// (NFC, as Hearth holds names), with the node that creates there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnEchoes(BTreeMap<(RemoteId, Kind, String), NodeId>);

impl OwnEchoes {
    /// A creation of `creator`'s that may have been made.
    pub fn insert(&mut self, folder: RemoteId, kind: Kind, name: String, creator: NodeId) {
        self.0.insert((folder, kind, name), creator);
    }

    /// Whether there is none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The creating node, when this node may be what it made: the device
    /// holds nothing of it but Hearth's picture, and that is of the kind
    /// made, at the place and under the name sent.
    #[must_use]
    pub fn creator_of(&self, rec: &NodeRecord) -> Option<NodeId> {
        if self.0.is_empty() || rec.local.is_some() || rec.synced.is_some() {
            return None;
        }
        let r = rec.remote.as_ref()?;
        let folder = r.parent.clone()?;
        self.0.get(&(folder, r.kind, r.name.clone())).copied()
    }
}
