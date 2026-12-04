//! What a judge reports, and how a whole run's result is written down.
//!
//! Invariants:
//!
//! - A `Finding` says who found what, where and when in fields, never
//!   only in its sentence: no check, list or test reads `detail`.
//! - A run's `Outcome` is a pure function of its findings: the distinct
//!   (guarantee, judge) pairs in the order they were first found, and the
//!   path of the first finding. Two runs with the same outcome failed the
//!   same way; the lists of expected failures (`expected`) compare
//!   outcomes and nothing else.

use std::fmt;

/// Which judge found something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Judge {
    /// The engine's own guarantee functions (`hearth_sync_core::guarantees`)
    /// fed with the simulated world.
    Engine,
    /// The simulator's own checks of the world (`judge`).
    World,
    /// The reference model's checkers.
    Model,
    /// The engine stopped with an error, the run could not go on, or the
    /// scenario did not do what it says (an armed fault that never
    /// happened, a pause nobody confirms).
    Run,
}

impl Judge {
    /// The judge a word of a list names.
    #[must_use]
    pub fn from_word(w: &str) -> Option<Judge> {
        [Judge::Engine, Judge::World, Judge::Model, Judge::Run]
            .into_iter()
            .find(|j| format!("{j:?}") == w)
    }
}

/// One broken promise found in a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// `I1` to `I13`; `pause` (a paused engine did something: plan 3.11,
    /// contract 14.1); `R26` (a session not aborted after its finish was
    /// refused: contract 10.5, a duty with no invariant of its own);
    /// `run` (the engine stopped); `scenario` (the scenario did not do
    /// what it says: an armed fault that never happened, an unanswered
    /// pause); `expect` (a named scenario's stated outcome is not so);
    /// `model` (the reference model could not read a scenario it should
    /// be able to).
    pub guarantee: String,
    /// Who found it.
    pub judge: Judge,
    /// The engine step (counted over the run) it was found at.
    pub tick: u64,
    /// The device concerned.
    pub device: Option<String>,
    /// The path concerned, where the judge knows one. For the world's I7,
    /// which has no path, what the run is stuck on: `loop: <request>
    /// <path> <answer>` or `hang: <devices>`, so that an outcome pins one
    /// loop and not any (review N7).
    pub path: Option<String>,
    /// What was found, for people.
    pub detail: String,
}

impl Finding {
    /// One line for a log or a report.
    #[must_use]
    pub fn line(&self) -> String {
        format!(
            "{} step {} {}{}: {}",
            Kind::of(self),
            self.tick,
            self.device.as_deref().unwrap_or("-"),
            self.path
                .as_ref()
                .map_or(String::new(), |p| format!(" {p:?}")),
            self.detail
        )
    }
}

/// The kind of a finding: what an outcome is made of.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Kind {
    /// The guarantee.
    pub guarantee: String,
    /// The judge.
    pub judge: Judge,
}

impl Kind {
    /// The kind of one finding.
    #[must_use]
    pub fn of(f: &Finding) -> Kind {
        Kind {
            guarantee: f.guarantee.clone(),
            judge: f.judge,
        }
    }

    /// Reads `I2[World]`.
    fn parse(s: &str) -> Option<Kind> {
        let (guarantee, rest) = s.split_once('[')?;
        let judge = rest.strip_suffix(']')?;
        if guarantee.is_empty() {
            return None;
        }
        Some(Kind {
            guarantee: guarantee.to_owned(),
            judge: Judge::from_word(judge)?,
        })
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}[{:?}]", self.guarantee, self.judge)
    }
}

/// How a run ended: passed, or the kinds of its findings in the order
/// they were first found, with the path of the first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// Empty: the run passed.
    pub kinds: Vec<Kind>,
    /// The path the first finding names, if it names one.
    pub first_path: Option<String>,
}

impl Outcome {
    /// The outcome of a run with these findings.
    #[must_use]
    pub fn of(findings: &[Finding]) -> Outcome {
        let mut kinds: Vec<Kind> = Vec::new();
        for f in findings {
            let k = Kind::of(f);
            if !kinds.contains(&k) {
                kinds.push(k);
            }
        }
        Outcome {
            kinds,
            first_path: findings.first().and_then(|f| f.path.clone()),
        }
    }

    /// Whether the run passed.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.kinds.is_empty()
    }

    /// Reads the text `Display` writes; the error says what is wrong.
    ///
    /// # Errors
    ///
    /// When the text is not `pass` or kinds joined by `+`, optionally
    /// followed by ` @` and a quoted path.
    pub fn parse(s: &str) -> Result<Outcome, String> {
        let s = s.trim();
        if s == "pass" {
            return Ok(Outcome {
                kinds: Vec::new(),
                first_path: None,
            });
        }
        let (kinds, path) = match s.split_once(" @") {
            Some((k, p)) => (k, Some(p)),
            None => (s, None),
        };
        let first_path = match path {
            None => None,
            Some(p) => Some(
                crate::scenario::unquote(p)
                    .map_err(|e| format!("bad path in outcome {s:?}: {e}"))?,
            ),
        };
        let kinds: Option<Vec<Kind>> = kinds.split('+').map(Kind::parse).collect();
        match kinds {
            Some(k) if !k.is_empty() => Ok(Outcome {
                kinds: k,
                first_path,
            }),
            _ => Err(format!("bad outcome {s:?}")),
        }
    }
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.kinds.is_empty() {
            return write!(f, "pass");
        }
        let kinds: Vec<String> = self.kinds.iter().map(Kind::to_string).collect();
        write!(f, "{}", kinds.join("+"))?;
        if let Some(p) = &self.first_path {
            write!(f, " @{}", crate::scenario::quote(p))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(g: &str, judge: Judge, path: Option<&str>) -> Finding {
        Finding {
            guarantee: g.to_owned(),
            judge,
            tick: 1,
            device: None,
            path: path.map(str::to_owned),
            detail: String::new(),
        }
    }

    #[test]
    fn an_outcome_round_trips_and_ignores_repeats_and_sentences() {
        let fs = [
            finding("I2", Judge::World, Some("a b/\u{e9}.txt")),
            finding("I2", Judge::World, Some("other")),
            finding("I1", Judge::Model, None),
        ];
        let o = Outcome::of(&fs);
        assert_eq!(o.to_string(), "I2[World]+I1[Model] @\"a b/\\u{e9}.txt\"");
        assert_eq!(Outcome::parse(&o.to_string()).unwrap(), o);
        assert!(Outcome::parse("pass").unwrap().passed());
        assert!(Outcome::parse("I2[Nobody]").is_err());
        assert!(Outcome::parse("").is_err());
    }
}
