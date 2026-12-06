//! The probe's questions asked of the fake disk (`crate::volume::probe`
//! through `ProbeDisk`), so a test holds every kit volume to the facts it
//! reports (`FakeFs::facts`), and the volumes the kit gives an engine
//! (`kit_volume`).
//!
//! Invariant: the scratch folder (`volume::SCRATCH_NAME`) is made at the
//! fake root when a `FakeProbe` is made and removed with everything in it
//! when it is dropped, as the real disk's probe does.

use crate::fs::{Fs, FsError, Meta};
use crate::names::{LocalName, LocalPath, VolumeRules};
use crate::volume::{Made, Moved, ProbeDisk, ProbeError, SCRATCH_NAME, Volume, VolumeFacts};

use super::FakeFs;

/// The volume an engine is given for a kit volume with these rules: the
/// facts of `FakeFs::new(rules)`, built into rules. For the three
/// systems' rules the result's rules are those rules (the test
/// `the_kit_volumes_build_their_own_rules`), so a scene given a constant
/// runs as it did when the constant was handed to the engine.
///
/// # Panics
///
/// When the engine refuses such a volume: no kit volume is one.
#[must_use]
pub fn kit_volume(rules: VolumeRules) -> Volume {
    Volume::from_facts(FakeFs::new(rules).facts()).expect("a kit volume the engine syncs on")
}

/// The fake disk as the probe asks it: a scratch folder at its root.
pub struct FakeProbe<'a> {
    fs: &'a mut FakeFs,
}

impl<'a> FakeProbe<'a> {
    /// Makes the scratch folder (removing a leftover first).
    ///
    /// # Errors
    ///
    /// The fake's own when the folder cannot be made.
    pub fn new(fs: &'a mut FakeFs) -> Result<FakeProbe<'a>, ProbeError> {
        fs.remove(&[SCRATCH_NAME]);
        fs.mkdir(&LocalPath::from_strs(&[SCRATCH_NAME]))
            .map_err(|e| ProbeError(format!("the scratch folder: {e}")))?;
        Ok(FakeProbe { fs })
    }

    /// A name's path in the scratch folder.
    fn at(name: &str) -> LocalPath {
        LocalPath(vec![
            LocalName(SCRATCH_NAME.as_bytes().to_vec()),
            LocalName(name.as_bytes().to_vec()),
        ])
    }
}

impl Drop for FakeProbe<'_> {
    fn drop(&mut self) {
        self.fs.remove(&[SCRATCH_NAME]);
    }
}

/// The fake's failure as the probe's.
fn failed(e: &FsError) -> ProbeError {
    ProbeError(format!("the fake disk answered {e}"))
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

impl ProbeDisk for FakeProbe<'_> {
    fn make_file(&mut self, name: &str) -> Result<Made, ProbeError> {
        made(self.fs.create(&Self::at(name)))
    }

    fn make_folder(&mut self, name: &str) -> Result<Made, ProbeError> {
        made(self.fs.mkdir(&Self::at(name)))
    }

    fn list(&mut self) -> Result<Vec<String>, ProbeError> {
        Ok(self
            .fs
            .list_dir(&LocalPath::from_strs(&[SCRATCH_NAME]))
            .map_err(|e| failed(&e))?
            .into_iter()
            .map(|e| e.name.display())
            .collect())
    }

    fn look(&mut self, name: &str) -> Result<Option<Meta>, ProbeError> {
        self.fs.stat(&Self::at(name)).map_err(|e| failed(&e))
    }

    fn append(&mut self, name: &str) -> Result<(), ProbeError> {
        let path = Self::at(name);
        let size = self
            .fs
            .stat(&path)
            .map_err(|e| failed(&e))?
            .map_or(0, |m| m.size);
        self.fs
            .write_at(&path, size, b"more")
            .map_err(|e| failed(&e))
    }

    // The probe measures this very call of the disk (clippy.toml).
    #[allow(clippy::disallowed_methods)]
    fn rename(&mut self, from: &str, to: &str) -> Result<(), ProbeError> {
        self.fs
            .rename_noreplace(&Self::at(from), &Self::at(to))
            .map_err(|e| failed(&e))
    }

    // The probe measures this very call of the disk (clippy.toml).
    #[allow(clippy::disallowed_methods)]
    fn rename_noreplace(&mut self, from: &str, to: &str) -> Result<Moved, ProbeError> {
        match self.fs.rename_noreplace(&Self::at(from), &Self::at(to)) {
            Ok(()) => Ok(Moved::Done),
            Err(FsError::Exists) => Ok(Moved::Taken),
            Err(e) => Err(failed(&e)),
        }
    }

    // The probe measures this very call of the disk (clippy.toml).
    #[allow(clippy::disallowed_methods)]
    fn exchange(&mut self, a: &str, b: &str) -> Result<Moved, ProbeError> {
        self.fs
            .exchange(&Self::at(a), &Self::at(b))
            .map(|()| Moved::Done)
            .map_err(|e| failed(&e))
    }

    fn set_mtime(&mut self, name: &str, ns: i64) -> Result<(), ProbeError> {
        self.fs
            .set_meta(&Self::at(name), ns, false)
            .map_err(|e| failed(&e))
    }

    fn remove(&mut self, name: &str) -> Result<(), ProbeError> {
        // The person's removal: on a volume that hands numbers out again
        // it frees the number at once, as a real unlink does.
        self.fs.remove(&[SCRATCH_NAME, name]);
        Ok(())
    }
}

/// The probe's answers from a fake disk, its scratch folder gone after.
///
/// # Errors
///
/// The probe's own (`volume::probe`).
pub fn probe_fake(fs: &mut FakeFs) -> Result<VolumeFacts, ProbeError> {
    crate::volume::probe(&mut FakeProbe::new(fs)?)
}

#[cfg(test)]
mod tests {
    use super::{kit_volume, probe_fake};
    use crate::fs::Fs;
    use crate::names::{LocalPath, VolumeRules};
    use crate::testkit::FakeFs;
    use crate::testkit::fs::NameCompare;
    use crate::volume::SCRATCH_NAME;

    /// Every kind of volume the kit has: the three systems' rules, the
    /// code-point comparison of NTFS and FAT, a volume without birth
    /// times, one that hands numbers out again, and both at once.
    fn kit_volumes() -> Vec<(String, FakeFs)> {
        let mut out = Vec::new();
        for (name, rules) in [
            ("Linux", VolumeRules::LINUX),
            ("macOS", VolumeRules::MACOS),
            ("Windows", VolumeRules::WINDOWS),
        ] {
            out.push((name.to_owned(), FakeFs::new(rules)));
            let mut no_births = FakeFs::new(rules);
            no_births.birth_times = false;
            out.push((format!("{name}, no birth times"), no_births));
            let mut reusing = FakeFs::new(rules);
            reusing.reuse_freed_ids();
            out.push((format!("{name}, numbers reused"), reusing));
            let mut both = FakeFs::new(rules);
            both.birth_times = false;
            both.reuse_freed_ids();
            out.push((format!("{name}, no birth times, numbers reused"), both));
        }
        let mut code_points = FakeFs::new(VolumeRules::WINDOWS);
        code_points.names = NameCompare::CodePoints;
        out.push(("Windows by code points".to_owned(), code_points));
        out.push(("HFS+".to_owned(), FakeFs::new(HFS_PLUS)));
        out
    }

    /// HFS+'s rules as the kit stands for them: as macOS's, with the limit
    /// in UTF-16 units of the decomposed form.
    const HFS_PLUS: VolumeRules = VolumeRules {
        max_name_utf16: None,
        max_name_nfd_utf16: Some(255),
        ..VolumeRules::MACOS
    };

    /// The probe's questions, asked of each kit volume, get the answers
    /// the volume reports of itself (`FakeFs::facts`), and leave nothing
    /// behind at the root.
    #[test]
    fn kit_volumes_answer_the_probe_as_their_facts_say() {
        for (name, mut fs) in kit_volumes() {
            let probed = probe_fake(&mut fs).expect("the probe of a kit volume");
            assert_eq!(probed, fs.facts(), "{name}");
            assert!(!fs.exists(&[SCRATCH_NAME]), "{name}: the scratch folder");
        }
    }

    /// The facts of the kit's volume for each system's rules build those
    /// rules: a scene given a constant runs on the rules it was written
    /// for.
    #[test]
    fn the_kit_volumes_build_their_own_rules() {
        for rules in [
            VolumeRules::LINUX,
            VolumeRules::MACOS,
            VolumeRules::WINDOWS,
            HFS_PLUS,
        ] {
            assert_eq!(*kit_volume(rules).rules(), rules);
        }
    }

    /// A root the probe may not write in, and a volume with no free space:
    /// the probe fails with the disk's words (so a host has no facts to
    /// start an engine with) and leaves nothing.
    #[test]
    fn a_closed_or_full_volume_fails_the_probe_and_leaves_nothing() {
        let mut closed = FakeFs::new(VolumeRules::LINUX);
        closed.read_only = vec![LocalPath::root()];
        let e = probe_fake(&mut closed).expect_err("refused");
        assert!(e.0.contains("PermissionDenied"), "{e}");
        assert!(!closed.exists(&[SCRATCH_NAME]));

        let mut full = FakeFs::new(VolumeRules::LINUX);
        full.write(&["big"], b"0123456789");
        full.capacity = full.used_bytes();
        let e = probe_fake(&mut full).expect_err("a full volume");
        assert!(e.0.contains("NoSpace"), "{e}");
        assert!(!full.exists(&[SCRATCH_NAME]));
        assert_eq!(
            full.read_file(&["big"]).as_deref(),
            Some(&b"0123456789"[..])
        );
    }

    /// A probe that found the scratch folder of an earlier probe killed
    /// midway (with items left in it) removes it and leaves nothing.
    #[test]
    fn a_leftover_scratch_folder_is_removed_by_the_next_probe() {
        let mut fs = FakeFs::new(VolumeRules::LINUX);
        fs.write(&[SCRATCH_NAME, "case-a"], b"");
        fs.mkdir_all(&[SCRATCH_NAME, "birth-d"]);
        let probed = probe_fake(&mut fs).expect("the probe");
        assert_eq!(probed, fs.facts());
        assert_eq!(
            fs.list_dir(&LocalPath::root()).expect("the root"),
            Vec::new()
        );
    }
}
