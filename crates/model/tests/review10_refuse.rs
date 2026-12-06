//! The probes of docs/reviews/2026-12-05-model-delta-3.md on one `admin
//! refuse` in a run: the file beside the review, included here so that it
//! builds with the stand-in.

#[allow(dead_code)]
mod common;

include!("../../../docs/reviews/2026-12-05-model-delta-3/probes_refuse.rs");

/// The allowed twins of the finding: the stand-in's own runs of the
/// review's scenes, with one refusal of an unrelated path first, pass.
#[test]
fn review10_refuse_the_stand_ins_runs_with_a_refusal_first_pass() {
    for text in [RENAME, WEB_NEW, PLAIN, LOST_ANSWER] {
        let t = run(&parse(&refuse_first(text)), Mutant::None);
        assert_eq!(found(&t), vec![], "{text}\n{}", shown(&t));
    }
}

/// The same finding for the other steps that turned the exact outcome
/// off for the rest of the run: a denial or a file in use elsewhere, a
/// computer without a trash, the encryption policy on. A person's rename
/// in a share undone and never sent is reported after each; the
/// stand-in's own run passes.
#[test]
fn review10_refuse_every_lasting_step_keeps_the_exact_outcome_beside_it() {
    for first in [
        "fault \"Lap\" deny \"zz-unrelated\"\n",
        "web create \"zz\" c70\nsettle\nfault \"Lap\" in-use \"zz\"\n",
        "fault \"Lap\" deny \"zz-unrelated\"\nfault \"Lap\" deny-end \"zz-unrelated\"\n",
        "fault \"Lap\" no-trash\n",
        "admin e2ee-required on\n",
    ] {
        let text = RENAME.replacen("---\n", &format!("---\n{first}"), 1);
        let wrong = rename_undone(&text);
        assert!(!found(&wrong).is_empty(), "{first}: nothing found");
        let right = run(&parse(&text), Mutant::None);
        assert_eq!(found(&right), vec![], "{first}\n{}", shown(&right));
    }
}
