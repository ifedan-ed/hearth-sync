//! The named scenarios: the files under `crates/sim/scenarios` and the
//! scenarios generated from the nasty-names corpus, by name.
//!
//! Invariants:
//!
//! - Every `.txt` file under the folder except the list of expected
//!   failures is a scenario and must parse: a file that does not is an
//!   error, never skipped (finding 25 of the review).
//! - Names are the path below the folder without `.txt`, with `/`, in
//!   sorted order, then the generated ones (the names corpus on every
//!   volume, and the rulings' one-scenario-per-fault-point families):
//!   the same list on every machine.

use std::path::{Path, PathBuf};

use crate::generate::generated_named;
use crate::scenario::Scenario;

/// The file beside the scenarios that lists the expected failures.
pub const EXPECTED_FILE: &str = "known-failures.txt";

/// Where the named scenarios live in this repository.
#[must_use]
pub fn default_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("scenarios")
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let rd = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut entries: Vec<PathBuf> = Vec::new();
    for e in rd {
        entries.push(e.map_err(|e| format!("{}: {e}", dir.display()))?.path());
    }
    entries.sort();
    for p in entries {
        if p.is_dir() {
            files(&p, out)?;
        } else if p.extension().is_some_and(|e| e == "txt")
            && p.file_name().is_some_and(|n| n != EXPECTED_FILE)
        {
            out.push(p);
        }
    }
    Ok(())
}

/// Every named scenario under `root`, then the generated ones.
///
/// # Errors
///
/// A folder that cannot be read, or a file that is not a scenario.
pub fn named(root: &Path) -> Result<Vec<(String, Scenario)>, String> {
    let mut paths = Vec::new();
    files(root, &mut paths)?;
    let mut all = Vec::new();
    for p in paths {
        let name = p
            .strip_prefix(root)
            .map_err(|e| e.to_string())?
            .with_extension("")
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let sc = Scenario::parse(&text).map_err(|e| format!("{name}: {e}"))?;
        all.push((name, sc));
    }
    all.extend(generated_named());
    Ok(all)
}
