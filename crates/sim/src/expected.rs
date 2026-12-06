//! Lists of expected failures: scenarios and seeds that fail for a known,
//! written-up reason, each with exactly how it fails.
//!
//! Invariants:
//!
//! - A list can only shrink. `check` reports, and its callers fail on, a
//!   run that fails and is not listed, a listed run that fails in another
//!   way (another `Outcome`), a listed run that passes, and a listed name
//!   that was not run at all. So no new failure hides behind a known one,
//!   and a fixed fault takes its line with it.
//! - A line never lists a pass.
//!
//! One line per run:
//!
//! ```text
//! <name> <finding> <outcome>
//! ```
//!
//! `<name>` is a scenario's name or `seed-<n>`; `<finding>` is the id of
//! its entry in docs/sim-findings.md (E5, M2, ...); `<outcome>` is
//! `Outcome`'s text: the kinds of findings in the order first found, and
//! the first finding's path. Lines starting with `#` are comments.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::finding::Outcome;

/// One listed failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// The finding in docs/sim-findings.md it belongs to.
    pub finding: String,
    /// How it fails.
    pub outcome: Outcome,
}

/// A list of expected failures, by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Expected(pub BTreeMap<String, Listed>);

impl Expected {
    /// Reads a list.
    ///
    /// # Errors
    ///
    /// The first line that is not `<name> <finding> <outcome>`, that
    /// lists a pass, or that repeats a name.
    pub fn parse(text: &str) -> Result<Expected, String> {
        let mut out = BTreeMap::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let at = |e: String| format!("line {}: {e}", n + 1);
            let mut parts = line.splitn(3, char::is_whitespace);
            let (Some(name), Some(finding), Some(outcome)) =
                (parts.next(), parts.next(), parts.next())
            else {
                return Err(at(format!("expected <name> <finding> <outcome>: {line:?}")));
            };
            let outcome = Outcome::parse(outcome).map_err(at)?;
            if outcome.passed() {
                return Err(at(format!("{name} is listed as passing")));
            }
            let listed = Listed {
                finding: finding.to_owned(),
                outcome,
            };
            if out.insert(name.to_owned(), listed).is_some() {
                return Err(at(format!("{name} is listed twice")));
            }
        }
        Ok(Expected(out))
    }

    /// The list as one part of a seed range sees it (`quick --first N
    /// --count K` run in chunks side by side): the lines of seeds
    /// (`seed-<n>`) outside `seeds` are left out, so they are neither
    /// "not run" nor failures of this part; every other line stays. A
    /// listed seed inside the part that passes or is not run is still a
    /// difference (`check`), and the parts of a range together check
    /// every line once.
    #[must_use]
    pub fn for_seeds(&self, seeds: &std::ops::Range<u64>) -> Expected {
        Expected(
            self.0
                .iter()
                .filter(|(name, _)| {
                    name.strip_prefix("seed-")
                        .and_then(|n| n.parse::<u64>().ok())
                        .is_none_or(|n| seeds.contains(&n))
                })
                .map(|(n, l)| (n.clone(), l.clone()))
                .collect(),
        )
    }

    /// Compares what was run with the list; one line per difference, none
    /// when every run ended as the list says.
    #[must_use]
    pub fn check(&self, results: &BTreeMap<String, Outcome>) -> Vec<String> {
        let mut out = Vec::new();
        for (name, got) in results {
            match self.0.get(name) {
                None if got.passed() => {}
                None => out.push(format!("{name}: fails and is not listed: {got}")),
                Some(l) if got.passed() => out.push(format!(
                    "{name}: passes now; take it off the list (it was {}: {})",
                    l.finding, l.outcome
                )),
                Some(l) if l.outcome != *got => out.push(format!(
                    "{name}: fails otherwise than listed ({}): expected {}, got {got}",
                    l.finding, l.outcome
                )),
                Some(_) => {}
            }
        }
        for name in self.0.keys() {
            if !results.contains_key(name) {
                out.push(format!("{name}: listed, but no such run was made"));
            }
        }
        out
    }

    /// The list's text for these results (every failing run, with the
    /// finding id it has in `self`, or `?` for one not yet written up).
    #[must_use]
    pub fn rewrite(&self, results: &BTreeMap<String, Outcome>) -> String {
        let mut out = String::new();
        for (name, got) in results.iter().filter(|(_, o)| !o.passed()) {
            let finding = self.0.get(name).map_or("?", |l| l.finding.as_str());
            let _ = writeln!(out, "{name} {finding} {got}");
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::assert_none;

    fn results(items: &[(&str, &str)]) -> BTreeMap<String, Outcome> {
        items
            .iter()
            .map(|(n, o)| ((*n).to_owned(), Outcome::parse(o).unwrap()))
            .collect()
    }

    /// Findings 19, 25 and 26 of the review: every way a list could hide
    /// something is a difference.
    #[test]
    fn a_list_only_shrinks() {
        let list = Expected::parse(
            "# comment\nmoves/a E5 I7[Model]+I8[World] @\"Team/f\"\nseed-7 E7 run[Run]\n",
        )
        .unwrap();
        // As listed: nothing to say.
        let same = results(&[
            ("moves/a", "I7[Model]+I8[World] @\"Team/f\""),
            ("seed-7", "run[Run]"),
            ("other", "pass"),
        ]);
        assert_none(&list.check(&same));
        // A new failure, a different failure, an unexpected pass, a
        // listed run that was not made: four differences.
        let changed = results(&[
            ("moves/a", "I1[World] @\"Team/f\""),
            ("other", "I8[World]"),
            ("seed-7", "pass"),
        ]);
        let mut one_missing = changed.clone();
        one_missing.remove("seed-7");
        assert_eq!(list.check(&changed).len(), 3);
        assert_eq!(list.check(&one_missing).len(), 3);
        // The same kinds at another path is another failure.
        let moved = results(&[
            ("moves/a", "I7[Model]+I8[World] @\"g\""),
            ("seed-7", "run[Run]"),
        ]);
        assert_eq!(list.check(&moved).len(), 1);
        assert!(Expected::parse("a E1 pass\n").is_err());
        assert!(Expected::parse("a E1 I1[World]\na E2 I1[World]\n").is_err());
        assert!(Expected::parse("a E1\n").is_err());
        assert_eq!(
            Expected::parse(&list.rewrite(&same)).unwrap(),
            list,
            "a rewritten list reads back"
        );
    }

    /// A part of a seed range is held to the lines of its own seeds: one
    /// outside it is no difference there, one inside that passes or was
    /// not run still is; a line that names no seed always counts.
    #[test]
    fn a_part_of_a_range_is_held_to_its_own_seeds() {
        let list = Expected::parse(
            "seed-3 E1 run[Run]
seed-12 E2 I8[World]
moves/a E5 I7[Model]
",
        )
        .unwrap();
        let part = list.for_seeds(&(10..20));
        assert_eq!(part.0.len(), 2, "seed-3 is another part's");
        let as_listed = results(&[
            ("seed-12", "I8[World]"),
            ("seed-13", "pass"),
            ("moves/a", "I7[Model]"),
        ]);
        assert_none(&part.check(&as_listed));
        assert_eq!(
            list.check(&as_listed).len(),
            1,
            "the whole list misses seed-3"
        );
        let passes = results(&[("seed-12", "pass"), ("moves/a", "I7[Model]")]);
        assert_eq!(
            part.check(&passes).len(),
            1,
            "a listed seed inside that passes"
        );
        let missing = results(&[("seed-13", "pass"), ("moves/a", "I7[Model]")]);
        assert_eq!(
            part.check(&missing).len(),
            1,
            "a listed seed inside not run"
        );
        let new = results(&[
            ("seed-12", "I8[World]"),
            ("seed-14", "I1[World]"),
            ("moves/a", "I7[Model]"),
        ]);
        assert_eq!(part.check(&new).len(), 1, "a new failure inside");
    }
}
