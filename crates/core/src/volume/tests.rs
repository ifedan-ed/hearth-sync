//! The volume facts: the rules built from them, the refusals, and the
//! record the engine stores and compares.

use super::{
    BirthMove, Births, Fact, FactChange, NameAnswer, QUESTIONS, Volume, VolumeFacts, expected,
};
use crate::names::VolumeRules;

/// Each file system's expected facts build the rules the engine has for
/// it.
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
        Ok(VolumeRules::WINDOWS)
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
    // Every file layer asks both since Windows' swap (2026-12-15): one
    // not measured is refused, never let through as before.
    assert_eq!(
        refused_for(|f| f.exchange = Fact::NotMeasured("not asked".into())),
        "exchange"
    );
    assert_eq!(
        refused_for(|f| f.rename_noreplace = Fact::NotMeasured("not asked".into())),
        "rename_noreplace"
    );
}

/// NTFS's expected facts say the swap works, as the GitHub runner's NTFS
/// measures (`crates/fs/tests/real_disk_probe.rs`).
#[test]
fn ntfs_swaps() {
    assert_eq!(expected::ntfs().exchange, Fact::Measured(true));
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
            "long_s_one_name",
            "sharp_s_one_name",
            "name_lengths",
            "three_byte_255",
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
    assert!(v.case_insensitive());
    assert_eq!(*v.rules(), VolumeRules::MACOS);
    assert_eq!(*v.facts(), expected::apfs());
}

/// HFS+ (the simulator's finding on the probe): names kept decomposed and
/// limited to 255 UTF-16 units of that form (Apple's TN1150). Its answers
/// to the length questions as they were asked (255 ASCII kept, 256
/// refused, 128 and 255 two-byte letters refused, since `é` decomposes to
/// two units) must not build a limit in bytes: 127 times `ΐ` (U+0390,
/// 254 bytes, three units decomposed, 381 in all) is refused by the volume
/// and must be refused by the rules; 255 CJK letters (765 bytes, 255
/// units, none decomposing) are kept by the volume and must be holdable.
#[test]
fn hfs_plus_a_limit_in_decomposed_units_is_not_read_as_bytes() {
    // The length unit alone: HFS+ as documented is refused for its
    // Angstrom answer (below), so its forms answer stands in for it here.
    let mut facts = expected::hfs_plus();
    facts.angstrom_one_name = facts.forms_one_name.clone();
    let rules = VolumeRules::from_facts(&facts).expect("the length unit is one the engine knows");
    let iota = "\u{390}".repeat(127);
    assert_eq!(iota.len(), 254);
    assert!(
        crate::names::hold_refusal(&iota, &rules, false).is_some(),
        "{rules:?}: 127 times U+0390 is 381 units decomposed, over HFS+'s 255"
    );
    let cjk = "\u{4e00}".repeat(255);
    assert!(
        crate::names::hold_refusal(&cjk, &rules, false).is_none(),
        "{rules:?}: 255 CJK letters are 255 units, which HFS+ holds"
    );
}

/// The message a host shows the person for a changed volume reads as one
/// sentence after another: no runs of spaces (the eighth review's F3: the
/// literal was continued over lines without `\`, and each line break was
/// ten spaces).
#[test]
fn the_changed_volume_message_has_no_runs_of_spaces() {
    let changes = expected::apfs().changes_from(&expected::ext4().record());
    let m = super::changed_message(&changes);
    assert!(!m.contains("  "), "{m}");
    assert!(m.starts_with("The sync folder's disk answers differently"));
}

/// HFS+ as Apple's TN1150 documents it (the eighth review's N2): U+2000 to
/// U+2FFF stay undecomposed, so the Angstrom sign and a composed `Å` are
/// two names while composed and decomposed `é` are one. The engine's rules
/// fold every form or none (`forms_distinct`), so such a volume is refused,
/// naming the fact, never synced with a rule that is wrong for some names.
/// The lead's ruling: HFS+ stays refused at set-up, the person told why
/// in plain words, until a real HFS+ disk is measured (docs/decisions.md).
#[test]
fn hfs_plus_as_documented_is_refused_for_its_angstrom_answer() {
    let refused = VolumeRules::from_facts(&expected::hfs_plus()).expect_err("refused");
    assert_eq!(refused.fact, "angstrom_one_name", "{refused:?}");
    let told = refused.to_string();
    assert!(told.contains("HFS+ (Mac OS Extended)"), "{told}");
    assert!(told.contains("does not support HFS+ yet"), "{told}");
    assert!(!told.contains("  "), "{told}");
}
