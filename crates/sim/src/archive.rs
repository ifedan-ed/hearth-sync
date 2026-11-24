//! The seed archive: every failure kept as a text scenario, replayed for
//! ever (docs/sync.md 7.2, "a failing seed is saved as a named regression
//! test and runs for ever").
//!
//! One file per failure in `crates/sim/seeds/`, the shrunk scenario's text
//! after a few comment lines:
//!
//! ```text
//! # found: I8 [Engine] on 1a2b3c4 (seed 1234)
//! # detail: n7 not converged: ...
//! # status: open
//! hearth-sync-scenario 1
//! ...
//! ```
//!
//! `status: open` means the fault is known and not fixed: the archive test
//! runs it and reports it, and tells when it starts to pass. `status:
//! fixed` means it must pass: it is a regression test.

use std::fs;
use std::path::{Path, PathBuf};

use crate::run::Finding;
use crate::scenario::Scenario;

/// One archived failure.
#[derive(Clone, Debug)]
pub struct Archived {
    /// The file's name without `.txt`.
    pub name: String,
    /// The scenario.
    pub scenario: Scenario,
    /// Whether it must pass now.
    pub fixed: bool,
    /// The guarantee it failed.
    pub guarantee: String,
}

/// Where the archive lives in this repository.
pub fn default_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("seeds")
}

/// Saves a failure; returns its path. The name is the guarantee and the
/// seed, so the same failure found twice is one file.
pub fn save(dir: &Path, sc: &Scenario, f: &Finding, commit: &str) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let g = f.guarantee.split_whitespace().next().unwrap_or("run");
    let name = format!("{}-seed{}", g.to_lowercase(), sc.seed);
    let path = dir.join(format!("{name}.txt"));
    let detail: String = f.detail.chars().filter(|c| *c != '\n').take(300).collect();
    let text = format!(
        "# found: {} [{:?}] on {commit} (seed {})\n# detail: {detail}\n# status: open\n{}",
        f.guarantee,
        f.judge,
        sc.seed,
        sc.to_text()
    );
    fs::write(&path, text)?;
    Ok(path)
}

/// Every archived failure, in name order.
pub fn load(dir: &Path) -> Result<Vec<Archived>, String> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else {
        return Ok(out);
    };
    let mut paths: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for p in paths
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
    {
        let text = fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let scenario = Scenario::parse(&text).map_err(|e| format!("{}: {e}", p.display()))?;
        let fixed = text.lines().any(|l| l.trim() == "# status: fixed");
        let guarantee = text
            .lines()
            .find_map(|l| l.strip_prefix("# found: "))
            .and_then(|l| l.split_whitespace().next())
            .unwrap_or("")
            .to_owned();
        out.push(Archived {
            name: p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            scenario,
            fixed,
            guarantee,
        });
    }
    Ok(out)
}
