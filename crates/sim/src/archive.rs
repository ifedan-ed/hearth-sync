//! The seed archive: every failure kept as a text scenario, replayed for
//! ever (docs/sync.md 7.2, "a failing seed is saved as a named regression
//! test and runs for ever").
//!
//! One file per failure in `crates/sim/seeds/`, the shrunk scenario's text
//! after a few comment lines:
//!
//! ```text
//! # found: on 1a2b3c4 (seed 1234)
//! # outcome: I8[Engine]+I8[World] @"Team/n1.pdf"
//! # detail: n7 not converged: ...
//! # status: open
//! hearth-sync-scenario 1
//! ...
//! ```
//!
//! Invariants:
//!
//! - `status: open` means the fault is known and not fixed: the replay
//!   must end with exactly the `outcome` written in the file. Any other
//!   outcome, a pass included, fails the archive test: the fault changed
//!   or was fixed, and the file must say so.
//! - `status: fixed` means the replay must pass: a regression test.
//! - A file with neither status, or an open one without an outcome, does
//!   not load. A missing folder does not load.

use std::fs;
use std::path::{Path, PathBuf};

use crate::finding::Outcome;
use crate::run::Finding;
use crate::scenario::Scenario;

/// One archived failure.
#[derive(Clone, Debug)]
pub struct Archived {
    /// The file's name without `.txt`.
    pub name: String,
    /// The scenario.
    pub scenario: Scenario,
    /// How the replay must end: `pass` for a fixed one.
    pub expected: Outcome,
}

/// Where the archive lives in this repository.
#[must_use]
pub fn default_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("seeds")
}

/// Saves a failure; returns its path. The name is the first guarantee and
/// the seed, so the same failure found twice is one file.
///
/// # Errors
///
/// When the folder or the file cannot be written.
pub fn save(
    dir: &Path,
    sc: &Scenario,
    findings: &[Finding],
    commit: &str,
) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let first = findings.first();
    // The guarantee's id only (`I10`, not the model's "I10 unsyncable
    // items ..."): a file name without spaces.
    let g = first
        .and_then(|f| f.guarantee.split_whitespace().next())
        .unwrap_or("run");
    let name = format!("{}-seed{}", g.to_lowercase(), sc.seed);
    let path = dir.join(format!("{name}.txt"));
    let detail: String = first
        .map_or_default(|f| f.detail.as_str())
        .chars()
        .filter(|c| *c != '\n')
        .take(300)
        .collect();
    let text = format!(
        "# found: on {commit} (seed {})\n# outcome: {}\n# detail: {detail}\n# status: open\n{}",
        sc.seed,
        Outcome::of(findings),
        sc.to_text()
    );
    fs::write(&path, text)?;
    Ok(path)
}

/// Every archived failure, in name order.
///
/// # Errors
///
/// A folder that cannot be read, a file that is not a scenario, or one
/// whose comment lines do not say how its replay must end.
pub fn load(dir: &Path) -> Result<Vec<Archived>, String> {
    let rd = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut paths: Vec<PathBuf> = Vec::new();
    for e in rd {
        paths.push(e.map_err(|e| format!("{}: {e}", dir.display()))?.path());
    }
    paths.sort();
    let mut out = Vec::new();
    for p in paths
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
    {
        let at = |e: String| format!("{}: {e}", p.display());
        let text = fs::read_to_string(&p).map_err(|e| at(e.to_string()))?;
        let scenario = Scenario::parse(&text).map_err(at)?;
        let line = |key: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(key))
                .map(str::trim)
        };
        let expected = match (line("# status:"), line("# outcome:")) {
            (Some("fixed"), _) => Outcome::parse("pass").map_err(at)?,
            // The engine's pace changed and the scenario no longer meets
            // its fault, which stands open: the finding names where it is
            // carried now, or that a scenario is wanted (review of
            // fast-first-sync, 2026-12-10, M2). It must pass, so that it
            // is noticed when it meets a fault again.
            (Some("unreached"), _) => {
                if line("# unreached:").is_none() {
                    return Err(at("`# status: unreached` needs `# unreached:`".into()));
                }
                Outcome::parse("pass").map_err(at)?
            }
            (Some("open"), Some(o)) => {
                let o = Outcome::parse(o).map_err(at)?;
                if o.passed() {
                    return Err(at("an open failure cannot be expected to pass".into()));
                }
                o
            }
            (Some("open"), None) => return Err(at("an open failure needs `# outcome:`".into())),
            _ => {
                return Err(at(
                    "needs `# status: open`, `# status: fixed` or `# status: unreached`".into(),
                ));
            }
        };
        out.push(Archived {
            name: p
                .file_stem()
                .map_or_default(|s| s.to_string_lossy().into_owned()),
            scenario,
            expected,
        });
    }
    Ok(out)
}
