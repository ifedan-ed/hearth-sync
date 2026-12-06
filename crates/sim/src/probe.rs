//! The engine's set-up probe asked of a simulated volume.
//!
//! Since core-fix 226a12e an engine is given the facts a host's probe
//! measured of the sync root's volume (`Config::volume`, built by
//! `Volume::from_facts`), not a table of rules. The simulator hands each
//! device exactly what that probe (`hearth_sync_core::volume::probe`)
//! answers when it asks its questions of a fresh simulated disk of the
//! device's kind: the simulated volume's own rules (crates/sim/src/volume.rs,
//! written from the systems' documented behaviour) reach the engine only
//! through the probe, as a real disk's do. Where the probe misreads a
//! simulated volume, or the engine refuses one, a device of that kind
//! cannot be set up and the run says so (no rules are guessed for it).
//!
//! Invariants:
//!
//! - Every question is asked in a scratch folder (`SCRATCH_NAME`) of a
//!   disk made for the probe alone; the device's own disk is never asked.
//! - A removal is the person's (`SimDisk::person_delete`): on a volume
//!   that hands numbers out again it frees the number at once, as a real
//!   unlink does, so the probe's question on reused numbers is answered.

use std::cell::Cell;
use std::rc::Rc;

use hearth_sync_core::fs::{Fs, FsError, Meta};
use hearth_sync_core::names::{LocalName, LocalPath};
use hearth_sync_core::volume::{
    Made, Moved, ProbeDisk, ProbeError, SCRATCH_NAME, Volume, VolumeFacts, probe,
};

use crate::clock::{SimClock, WorldTime};
use crate::disk::SimDisk;
use crate::volume::VolumeKind;

/// A simulated disk as the probe asks it: a scratch folder at its root.
struct SimProbe {
    disk: SimDisk,
}

impl SimProbe {
    /// A fresh disk of this kind with the scratch folder made.
    fn new(kind: VolumeKind) -> Result<SimProbe, ProbeError> {
        let clock = Rc::new(SimClock::new(WorldTime::new(), 0));
        let mut disk = SimDisk::new(kind, 1, clock, Rc::new(Cell::new(false)));
        disk.mkdir(&LocalPath::from_strs(&[SCRATCH_NAME]))
            .map_err(|e| failed(&e))?;
        Ok(SimProbe { disk })
    }

    /// A name's path in the scratch folder.
    fn at(name: &str) -> LocalPath {
        LocalPath(vec![
            LocalName(SCRATCH_NAME.as_bytes().to_vec()),
            LocalName(name.as_bytes().to_vec()),
        ])
    }
}

/// The simulated disk's failure as the probe's.
fn failed(e: &FsError) -> ProbeError {
    ProbeError(format!("the simulated disk answered {e}"))
}

/// What a make came to.
fn made(r: Result<(), FsError>) -> Result<Made, ProbeError> {
    match r {
        Ok(()) => Ok(Made::Created),
        Err(FsError::Exists) => Ok(Made::Exists),
        Err(FsError::NameNotHoldable) => Ok(Made::Refused),
        Err(e) => Err(failed(&e)),
    }
}

impl ProbeDisk for SimProbe {
    fn make_file(&mut self, name: &str) -> Result<Made, ProbeError> {
        made(self.disk.create(&Self::at(name)))
    }

    fn make_folder(&mut self, name: &str) -> Result<Made, ProbeError> {
        made(self.disk.mkdir(&Self::at(name)))
    }

    fn list(&mut self) -> Result<Vec<String>, ProbeError> {
        Ok(self
            .disk
            .list_dir(&LocalPath::from_strs(&[SCRATCH_NAME]))
            .map_err(|e| failed(&e))?
            .into_iter()
            .map(|e| e.name.display())
            .collect())
    }

    fn look(&mut self, name: &str) -> Result<Option<Meta>, ProbeError> {
        self.disk.stat(&Self::at(name)).map_err(|e| failed(&e))
    }

    fn append(&mut self, name: &str) -> Result<(), ProbeError> {
        let path = Self::at(name);
        let size = self
            .disk
            .stat(&path)
            .map_err(|e| failed(&e))?
            .map_or(0, |m| m.size);
        self.disk
            .write_at(&path, size, b"more")
            .map_err(|e| failed(&e))
    }

    // The probe measures this very call of the disk (clippy.toml).
    #[allow(clippy::disallowed_methods)]
    fn rename(&mut self, from: &str, to: &str) -> Result<(), ProbeError> {
        self.disk
            .rename_noreplace(&Self::at(from), &Self::at(to))
            .map_err(|e| failed(&e))
    }

    // The probe measures this very call of the disk (clippy.toml).
    #[allow(clippy::disallowed_methods)]
    fn rename_noreplace(&mut self, from: &str, to: &str) -> Result<Moved, ProbeError> {
        match self.disk.rename_noreplace(&Self::at(from), &Self::at(to)) {
            Ok(()) => Ok(Moved::Done),
            Err(FsError::Exists) => Ok(Moved::Taken),
            Err(e) => Err(failed(&e)),
        }
    }

    // The probe measures this very call of the disk (clippy.toml).
    #[allow(clippy::disallowed_methods)]
    fn exchange(&mut self, a: &str, b: &str) -> Result<Moved, ProbeError> {
        self.disk
            .exchange(&Self::at(a), &Self::at(b))
            .map(|()| Moved::Done)
            .map_err(|e| failed(&e))
    }

    fn set_mtime(&mut self, name: &str, ns: i64) -> Result<(), ProbeError> {
        self.disk
            .set_meta(&Self::at(name), ns, false)
            .map_err(|e| failed(&e))
    }

    fn remove(&mut self, name: &str) -> Result<(), ProbeError> {
        self.disk
            .person_delete(&Self::at(name))
            .map_err(|e| failed(&e))
    }
}

/// What the engine's probe measures of a simulated volume of this kind.
///
/// # Errors
///
/// The probe's own, when the simulated disk fails or contradicts itself.
pub fn sim_facts(kind: VolumeKind) -> Result<VolumeFacts, ProbeError> {
    probe(&mut SimProbe::new(kind)?)
}

/// The volume an engine on a simulated disk of this kind is given: the
/// probe's facts, built into the engine's rules.
///
/// # Panics
///
/// When the probe fails on the simulated disk, or the engine refuses
/// such a volume: a device of that kind cannot be set up, and the run must
/// not go on with rules nobody measured.
#[must_use]
pub fn sim_volume(kind: VolumeKind) -> Volume {
    let facts = sim_facts(kind)
        .unwrap_or_else(|e| panic!("the probe on a simulated {} volume: {e}", kind.code()));
    Volume::from_facts(facts).unwrap_or_else(|e| {
        panic!(
            "the engine refuses a simulated {} volume: {e:?}",
            kind.code()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every simulated volume answers the probe, and the engine syncs on
    /// each but HFS+, which it refuses at set-up until a real disk is
    /// measured (the lead's ruling on the eighth review's N2), by the
    /// Angstrom answer (TN1150: U+2000 to U+2FFF are not decomposed). On
    /// the kinds the core states facts for, the probe measures those.
    #[test]
    fn the_probe_reads_every_simulated_volume() {
        use hearth_sync_core::volume::Fact;
        for kind in [
            VolumeKind::Ext4,
            VolumeKind::Nfs,
            VolumeKind::Apfs,
            VolumeKind::HfsPlus,
            VolumeKind::Ntfs,
            VolumeKind::Fat,
        ] {
            let facts = sim_facts(kind).unwrap_or_else(|e| panic!("{}: {e}", kind.code()));
            match Volume::from_facts(facts.clone()) {
                Err(e) if kind == VolumeKind::HfsPlus => {
                    assert_eq!(e.fact, "angstrom_one_name", "{e}");
                    continue;
                }
                Err(e) => panic!("{}: {e}; facts {facts:?}", kind.code()),
                Ok(_) => assert_ne!(kind, VolumeKind::HfsPlus, "HFS+ is refused"),
            }
            let one = |f: &Fact<bool>| matches!(f, Fact::Measured(true));
            match kind {
                VolumeKind::Ext4 | VolumeKind::Nfs => {
                    assert!(!one(&facts.ascii_case_one_name), "{}", kind.code());
                }
                VolumeKind::Apfs | VolumeKind::HfsPlus => {
                    assert!(one(&facts.ascii_case_one_name) && one(&facts.forms_one_name));
                }
                VolumeKind::Ntfs | VolumeKind::Fat => {
                    assert!(one(&facts.ascii_case_one_name) && !one(&facts.forms_one_name));
                    assert!(!one(&facts.angstrom_one_name), "U+212B and U+00C5 are two");
                }
            }
        }
    }
}
