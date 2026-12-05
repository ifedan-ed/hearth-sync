//! The volume facts: the rules built from them, the refusals, and the
//! record the engine stores and compares.

use super::{
    BirthMove, Births, Fact, FactChange, NameAnswer, QUESTIONS, Volume, VolumeFacts, expected,
};
use crate::names::VolumeRules;

/// Each file system's expected facts build the rules the engine has for
/// it. NTFS keeps two Unicode forms of a name as two files (measured on
/// both Windows drives, 2026-12-05), so its facts build `forms_distinct`
/// where the constant still says otherwise: the lead's ruling corrects
/// the constant, and this test then compares with the constant itself.
#[test]
fn each_file_systems_facts_build_its_rules() {
    assert_eq!(
        VolumeRules::from_facts(&expected::ext4()),
        Ok(VolumeRules::LINUX)
    );
    assert_eq!(
        VolumeRules::from_facts(&expected::ext2_without_births()),
        Ok(VolumeRules::LINUX)
    );
    assert_eq!(
        VolumeRules::from_facts(&expected::apfs()),
        Ok(VolumeRules::MACOS)
    );
    assert_eq!(
        VolumeRules::from_facts(&expected::ntfs()),
        Ok(VolumeRules {
            forms_distinct: true,
            ..VolumeRules::WINDOWS
        })
    );
}

/// The fact a refusal names, for a change of the ext4 facts.
fn refused_for(change: impl FnOnce(&mut VolumeFacts)) -> &'static str {
    let mut f = expected::ext4();
    change(&mut f);
    VolumeRules::from_facts(&f).expect_err("refused").fact
}

/// Every answer the engine's rules cannot describe refuses the volume,
/// naming the fact; none falls back to a constant.
#[test]
fn a_volume_the_rules_cannot_describe_is_refused_naming_the_fact() {
    assert_eq!(
        refused_for(|f| f.accented_case_one_name = Fact::Measured(true)),
        "accented_case_one_name"
    );
    assert_eq!(
        refused_for(|f| f.angstrom_one_name = Fact::Measured(true)),
        "angstrom_one_name"
    );
    assert_eq!(
        refused_for(|f| f.forms_one_name = Fact::NotMeasured("no".into())),
        "forms_one_name"
    );
    assert_eq!(
        refused_for(|f| {
            if let Fact::Measured(l) = &mut f.name_lengths {
                l.ascii_256 = NameAnswer::Kept;
            }
        }),
        "name_lengths"
    );
    assert_eq!(
        refused_for(|f| {
            if let Fact::Measured(l) = &mut f.name_lengths {
                l.two_byte_128 = NameAnswer::Kept;
            }
        }),
        "name_lengths"
    );
    for births in [
        Births::Kept {
            through_rename_and_write: false,
            earlier_mtime: BirthMove::Unchanged,
            later_mtime: BirthMove::Unchanged,
        },
        Births::Kept {
            through_rename_and_write: true,
            earlier_mtime: BirthMove::Unchanged,
            later_mtime: BirthMove::ToTheTimeSet,
        },
        Births::Kept {
            through_rename_and_write: true,
            earlier_mtime: BirthMove::Elsewhere,
            later_mtime: BirthMove::Unchanged,
        },
    ] {
        assert_eq!(refused_for(|f| f.births = Fact::Measured(births)), "births");
    }
    assert_eq!(
        refused_for(|f| {
            if let Fact::Measured(n) = &mut f.numbers {
                n.stable_through_rename = false;
            }
        }),
        "numbers"
    );
    assert_eq!(
        refused_for(|f| f.rename_noreplace = Fact::Measured(false)),
        "rename_noreplace"
    );
    assert_eq!(
        refused_for(|f| f.exchange = Fact::Measured(false)),
        "exchange"
    );
}

/// Windows' names are refused as soon as any one of them is not kept as
/// given, and only then.
#[test]
fn windows_names_follow_any_name_not_kept() {
    let mut f = expected::ext4();
    assert!(!VolumeRules::from_facts(&f).expect("ext4").windows_names);
    if let Fact::Measured(chars) = &mut f.windows_characters {
        chars[3].1 = NameAnswer::Refused;
    }
    assert!(
        VolumeRules::from_facts(&f)
            .expect("one refused")
            .windows_names
    );
    let mut f = expected::ext4();
    f.trailing_space = Fact::Measured(NameAnswer::StoredAs("U+0061".into()));
    assert!(
        VolumeRules::from_facts(&f)
            .expect("space dropped")
            .windows_names
    );
}

/// A record compared with itself has no change; a changed fact is named
/// with both values; a volume is the same record whatever order of
/// facts it was built in.
#[test]
fn a_record_names_each_fact_that_changed() {
    let ext4 = expected::ext4();
    assert_eq!(ext4.changes_from(&ext4.record()), Vec::<FactChange>::new());
    let changes = expected::apfs().changes_from(&ext4.record());
    let facts: Vec<&str> = changes.iter().map(|c| c.fact.as_str()).collect();
    assert_eq!(
        facts,
        [
            "ascii_case_one_name",
            "accented_case_one_name",
            "forms_one_name",
            "angstrom_one_name",
            "name_lengths",
            "births",
            "numbers"
        ]
    );
    assert_eq!(
        changes[0].to_string(),
        "ascii_case_one_name: was no, now yes"
    );
    assert!(ext4.record().lines().all(|l| l.split('\t').count() == 2));
    assert!(
        ext4.record()
            .starts_with(&format!("questions\t{QUESTIONS}\n"))
    );
}

/// A record of an older question set is compared on the facts both
/// hold: a question added since is no change. A record of the same set
/// that lacks a fact, or holds one this set does not ask, is.
#[test]
fn a_new_question_is_never_a_change_of_the_volume() {
    let now = expected::ext4();
    let without_grain: Vec<String> = now
        .record()
        .lines()
        .filter(|l| !l.starts_with("time_grain_ns"))
        .map(str::to_owned)
        .collect();
    let same_set = without_grain.join("\n");
    assert_eq!(
        now.changes_from(&same_set)
            .iter()
            .map(|c| c.fact.as_str())
            .collect::<Vec<_>>(),
        ["time_grain_ns"]
    );
    let older_set = same_set.replace(&format!("questions\t{QUESTIONS}"), "questions\t0");
    assert_eq!(now.changes_from(&older_set), Vec::<FactChange>::new());
    // A fact the older set held and that changed is still a change.
    let older_other = older_set.replace("births\tkept", "births\tnot kept;");
    assert_eq!(now.changes_from(&older_other).len(), 1);
}

/// A `Volume` reads as its rules and keeps the facts it was made from.
#[test]
fn a_volume_is_its_facts_and_their_rules() {
    let v = Volume::from_facts(expected::apfs()).expect("APFS");
    assert!(v.case_insensitive);
    assert_eq!(*v.rules(), VolumeRules::MACOS);
    assert_eq!(*v.facts(), expected::apfs());
}
