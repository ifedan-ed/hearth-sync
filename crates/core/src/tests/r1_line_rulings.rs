//! The lead's rulings of 2026-12-05 on R1's line, each pinned (the model's
//! and the simulator's authors have them in the same words):
//!
//! - (b) the line is the files of that mount and side that are to stay
//!   now, plus this count's own items that have already left: 400 files,
//!   49 removed earlier under this count, 50 more planned: 99 against
//!   (351 + 49) / 4 = 100, no question. R1 asks when the count is above
//!   the quarter: 100 of that line is not above it, 101 is.
//!
//! Ruling (a) (files moved out of the mount, once heard of, do not stay)
//! is the sixth review's `rc12_a3b`; its one-read form asked as ruled at
//! 6f067cd (f3-r1rulings-1.log in the engine author's `.work/`) and is not
//! kept as a scene of its own (the lead's word).

use super::e54_e61::{many_in_d, run_to_question};
use super::*;
use crate::engine::Event;

fn in_d(w: &World) -> usize {
    w.fs.user_files()
        .keys()
        .filter(|p| p.starts_with("d/"))
        .count()
}

/// Ruling (b) at its edges: 49 removed under the count, then `more`.
fn line_b(seed: u64, more: usize) -> Option<crate::observe::MassChangeView> {
    let (mut w, mut e, names) = many_in_d(seed, 400);
    for nm in &names[..49] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    assert!(run_to_question(&mut w, &mut e).is_none(), "49 is under 50");
    assert_eq!(in_d(&w), 351);
    for nm in &names[49..49 + more] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    let asked = run_to_question(&mut w, &mut e);
    if asked.is_some() {
        assert_eq!(in_d(&w), 351, "asked before the first of them went");
    }
    asked
}

#[test]
fn ruling_b_ninety_nine_against_a_line_of_four_hundred_asks_nothing() {
    assert!(line_b(62_000, 50).is_none());
}

#[test]
fn ruling_b_a_hundred_is_a_quarter_and_not_above_it() {
    assert!(line_b(62_001, 51).is_none());
}

#[test]
fn ruling_b_a_hundred_and_one_asks() {
    let v = line_b(62_002, 52).expect("101 of 400 is above the quarter");
    assert_eq!(
        v.items
            .iter()
            .map(|i| (i.count, i.total))
            .collect::<Vec<_>>(),
        vec![(101, 400)]
    );
}
