//! Tests of the name rules: the corpus of nasty names (docs/sync.md 7.7)
//! line by line, and property tests over arbitrary names.

use super::*;
use proptest::prelude::*;

/// One line of the corpus.
struct Case {
    name: Vec<u8>,
    hearth: String,
    windows: String,
    linux: String,
    note: String,
}

/// Reads the corpus file, decoding its escapes.
fn corpus() -> Vec<Case> {
    let text = include_str!("../../corpus/nasty-names.txt");
    let mut out = Vec::new();
    for line in text.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 5, "corpus line has five columns: {line:?}");
        out.push(Case {
            name: unescape(cols[0]),
            hearth: cols[1].to_owned(),
            windows: cols[2].to_owned(),
            linux: cols[3].to_owned(),
            note: cols[4].to_owned(),
        });
    }
    out
}

/// Decodes `\u{XXXX}`, `\xHH`, `\t` and `\\`.
fn unescape(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            match b[i + 1] {
                b'u' => {
                    let end = s[i..].find('}').expect("closing brace") + i;
                    let cp = u32::from_str_radix(&s[i + 3..end], 16).expect("hex");
                    let c = char::from_u32(cp).expect("a character");
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                    i = end + 1;
                }
                b'x' => {
                    out.push(u8::from_str_radix(&s[i + 2..i + 4], 16).expect("hex byte"));
                    i += 4;
                }
                b't' => {
                    out.push(b'\t');
                    i += 2;
                }
                b'\\' => {
                    out.push(b'\\');
                    i += 2;
                }
                _ => panic!("unknown escape in {s:?}"),
            }
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

fn remote_word(r: Option<RemoteRefusal>, raw: &LocalName) -> String {
    // Hearth refuses a non-NFC name; the engine never sends one (it sends
    // the NFC form), so the corpus's `not_nfc` means "the engine must
    // normalise", which `remote_refusal` does before checking.
    if let Some(s) = raw.as_str()
        && !unicode_normalization::is_nfc(s)
        && r.is_none()
    {
        return "not_nfc".into();
    }
    match r {
        None => "ok",
        Some(RemoteRefusal::NotUtf8) => "not_utf8",
        Some(RemoteRefusal::Empty) => "empty",
        Some(RemoteRefusal::Dot) => "dot",
        Some(RemoteRefusal::TooLong) => "too_long",
        Some(RemoteRefusal::Separator) => "separator",
        Some(RemoteRefusal::Control) => "control",
        Some(RemoteRefusal::Blank) => "blank",
        Some(RemoteRefusal::Reserved) => "reserved",
    }
    .into()
}

fn hold_word(r: Option<HoldRefusal>) -> String {
    match r {
        None => "ok",
        Some(HoldRefusal::Character) => "character",
        Some(HoldRefusal::TrailingDotOrSpace) => "trailing_dot_or_space",
        Some(HoldRefusal::ReservedDevice) => "reserved_device",
        Some(HoldRefusal::TooLong) => "too_long",
        Some(HoldRefusal::EngineName) => "engine_name",
    }
    .into()
}

#[test]
fn every_corpus_name_gets_the_answer_it_lists() {
    let cases = corpus();
    assert!(cases.len() >= 50, "the corpus is complete");
    for c in &cases {
        let name = LocalName(c.name.clone());
        assert_eq!(
            remote_word(remote_refusal(&name, 250), &name),
            c.hearth,
            "Hearth's answer for {:?} ({})",
            name,
            c.note
        );
        if let Some(s) = name.as_str() {
            // The corpus lists names as Hearth would hold them: NFC.
            let nfc = to_nfc(s);
            assert_eq!(
                hold_word(hold_refusal(&nfc, &VolumeRules::WINDOWS, true)),
                c.windows,
                "Windows for {:?} ({})",
                name,
                c.note
            );
            assert_eq!(
                hold_word(hold_refusal(&nfc, &VolumeRules::LINUX, true)),
                c.linux,
                "Linux for {:?} ({})",
                name,
                c.note
            );
        } else {
            assert_eq!(name_key(&name, &VolumeRules::LINUX), None);
        }
    }
}

#[test]
fn normalisation_forms_share_one_key_everywhere() {
    let composed = LocalName("caf\u{e9}".as_bytes().to_vec());
    let decomposed = LocalName("cafe\u{301}".as_bytes().to_vec());
    for rules in [VolumeRules::LINUX, VolumeRules::MACOS, VolumeRules::WINDOWS] {
        assert_eq!(name_key(&composed, &rules), name_key(&decomposed, &rules));
    }
}

#[test]
fn case_shares_a_key_only_on_insensitive_volumes() {
    let a = LocalName(b"Report.pdf".to_vec());
    let b = LocalName(b"report.pdf".to_vec());
    assert_ne!(
        name_key(&a, &VolumeRules::LINUX),
        name_key(&b, &VolumeRules::LINUX)
    );
    assert_eq!(
        name_key(&a, &VolumeRules::MACOS),
        name_key(&b, &VolumeRules::MACOS)
    );
}

#[test]
fn folding_cases_on_apfs() {
    let mac = VolumeRules::MACOS;
    // Greek sigmas fold together.
    assert_eq!(
        key_of_str("\u{3a3}", &mac),
        key_of_str("\u{3c2}", &mac),
        "capital and final sigma"
    );
    // APFS folds fully (measured, 2026-12-05): sharp s is "ss".
    assert_eq!(key_of_str("stra\u{df}e", &mac), key_of_str("strasse", &mac));
    assert_eq!(key_of_str("\u{1e9e}", &mac), key_of_str("\u{df}", &mac));
    // Kelvin sign folds to k.
    assert_eq!(key_of_str("\u{212a}", &mac), key_of_str("k", &mac));
}

#[test]
fn conflict_names_follow_the_plan() {
    let t = 1_795_615_402; // 2026-11-25 14:03:22 UTC
    let name = conflict_name("Budget.xlsx", "Daniels-Laptop", t, 1, 250).unwrap();
    assert_eq!(
        name,
        "Budget (conflict Daniels-Laptop, 2026-11-25 14.03.22).xlsx"
    );
    let second = conflict_name("Budget.xlsx", "Daniels-Laptop", t, 2, 250).unwrap();
    assert_eq!(
        second,
        "Budget (conflict Daniels-Laptop, 2026-11-25 14.03.22 2).xlsx"
    );
    assert_eq!(
        conflict_name(".bashrc", "d", 0, 1, 250).unwrap(),
        ".bashrc (conflict d, 1970-01-01 00.00.00)"
    );
    // A long stem is shortened; the marker and extension stay.
    let long = format!("{}.pdf", "x".repeat(300));
    let c = conflict_name(&long, "dev", t, 1, 250).unwrap();
    assert!(c.len() <= 250);
    assert!(c.ends_with(").pdf"));
    assert!(c.contains("(conflict dev, "));
}

/// The review of 2026-12-15 (received conflict copies), finding 1: only
/// the exact marker makes a conflict copy's name; the person's own
/// brackets do not.
#[test]
fn finding_1_a_conflict_copy_is_known_by_its_exact_marker() {
    for copy in [
        "Budget (conflict Laptop (work), 2026-11-25 14.03.22 2).xlsx",
        "p6 (conflict Lap, 2026-11-25 14.03.28)",
        "notes (conflict desktop, 2026-12-14 23.50.41).txt",
        ".bashrc (conflict d, 1970-01-01 00.00.00)",
    ] {
        assert!(looks_like_conflict_copy(copy), "{copy}");
    }
    for own in [
        "Meeting (conflict with Bob).docx",
        "a (conflict x).txt",
        "Essay (conflict resolution notes).pdf",
        "notes.txt",
        "x (conflict , 2026-11-25 14.03.22).txt",
    ] {
        assert!(!looks_like_conflict_copy(own), "{own}");
    }
}

/// I9, the simulator's seeds 21101 and 43: a conflict copy that loses a
/// name again never becomes a copy of a copy. The new marker takes the
/// old one's place (the caller's next number where that name is taken),
/// and nothing inside a marker is read as an extension.
#[test]
fn a_conflict_copys_name_is_never_marked_twice() {
    let t = 1_795_615_408; // 2026-11-25 14:03:28 UTC
    let first = conflict_name("p6", "Lap", t, 1, 250).unwrap();
    assert_eq!(first, "p6 (conflict Lap, 2026-11-25 14.03.28)");
    assert_eq!(conflict_name(&first, "Lap", t, 1, 250).unwrap(), first);
    assert_eq!(
        conflict_name(&first, "Lap", t, 2, 250).unwrap(),
        "p6 (conflict Lap, 2026-11-25 14.03.28 2)"
    );
    let numbered = "f4 (conflict Lap, 2026-11-25 09.03.22 2).txt";
    assert_eq!(
        conflict_name(numbered, "Desk", t, 1, 250).unwrap(),
        "f4 (conflict Desk, 2026-11-25 14.03.28).txt"
    );
    // A bracket of the person's own is no marker, and a marker of
    // another word is left where it is.
    assert_eq!(
        conflict_name("notes (conflict of interest) v2.txt", "Lap", t, 1, 250).unwrap(),
        "notes (conflict of interest) v2 (conflict Lap, 2026-11-25 14.03.28).txt"
    );
    assert_eq!(
        conflict_name("a (swap Lap, 2026-11-25 14.03.28).txt", "Lap", t, 1, 250).unwrap(),
        "a (swap Lap, 2026-11-25 14.03.28) (conflict Lap, 2026-11-25 14.03.28).txt"
    );
}

/// review-core7, finding 3: a marker is only what the engine's own
/// format wrote in full. A device label with a bracket in it is
/// recognised (no marker inside a marker, no `.28)` read as an
/// extension), and a name of the person's own that ends in
/// ` (conflict ...)` keeps their words.
#[test]
fn a_marker_is_only_what_the_engine_wrote_in_full() {
    let t = 1_795_615_408; // 2026-11-25 14:03:28 UTC
    let label = "Laptop (work)";
    let first = conflict_name("p6", label, t, 1, 250).unwrap();
    assert_eq!(first, "p6 (conflict Laptop (work), 2026-11-25 14.03.28)");
    assert_eq!(
        conflict_name(&first, label, t, 2, 250).unwrap(),
        "p6 (conflict Laptop (work), 2026-11-25 14.03.28 2)"
    );
    assert_eq!(
        conflict_name(
            "f (conflict MacBook Pro (2), 2026-11-25 09.03.22 3).txt",
            "Lap",
            t,
            1,
            250
        )
        .unwrap(),
        "f (conflict Lap, 2026-11-25 14.03.28).txt"
    );
    // The person's own words are kept whole.
    assert_eq!(
        conflict_name("Meeting (conflict with Bob).txt", "Lap", t, 1, 250).unwrap(),
        "Meeting (conflict with Bob) (conflict Lap, 2026-11-25 14.03.28).txt"
    );
    assert_eq!(
        conflict_name("Plans (conflict zone)", "Lap", t, 1, 250).unwrap(),
        "Plans (conflict zone) (conflict Lap, 2026-11-25 14.03.28)"
    );
    // Nearly a marker is not one: no label, a time of another shape, a
    // number that is not one, no comma.
    for own in [
        "a (conflict , 2026-11-25 14.03.28)",
        "a (conflict Lap, 2026-11-25 14:03:28)",
        "a (conflict Lap, 2026-11-25 14.03.28 x)",
        "a (conflict Lap 2026-11-25 14.03.28)",
    ] {
        assert_eq!(super::strip_marker(own, "conflict"), None, "{own}");
    }
    assert_eq!(
        conflict_name("a (conflict Lap, 2026-11-25 14:03:28)", "Lap", t, 1, 250).unwrap(),
        "a (conflict Lap, 2026-11-25 14:03:28) (conflict Lap, 2026-11-25 14.03.28)"
    );
}

/// R53's transient name: 3.5.1's form with `swap`; a folder's whole
/// name is the stem, a file keeps its extension after the marker.
#[test]
fn swap_names_follow_the_plan() {
    let t = 1_795_615_402; // 2026-11-25 14:03:22 UTC
    assert_eq!(
        swap_name("Photos.2024", false, "Daniels-Laptop", t, 1, 250).unwrap(),
        "Photos.2024 (swap Daniels-Laptop, 2026-11-25 14.03.22)"
    );
    assert_eq!(
        swap_name("Budget.xlsx", true, "Daniels-Laptop", t, 2, 250).unwrap(),
        "Budget (swap Daniels-Laptop, 2026-11-25 14.03.22 2).xlsx"
    );
    let long = "x".repeat(300);
    let c = swap_name(&long, false, "dev", t, 1, 250).unwrap();
    assert!(c.len() <= 250);
    assert!(c.ends_with("(swap dev, 2026-11-25 14.03.22)"));
}

#[test]
fn device_names_are_cleaned() {
    assert_eq!(device_label("Dan's:Laptop?"), "Dan'sLaptop");
    assert_eq!(device_label("  ..."), "device");
    assert_eq!(device_label(""), "device");
    assert_eq!(device_label("  Laptop. "), "Laptop");
    assert_eq!(device_label(&"x".repeat(50)).chars().count(), 30);
    // 30 scalar values, not bytes.
    assert_eq!(device_label(&"\u{e9}".repeat(40)).chars().count(), 30);
    // NFC first: a decomposed name is labelled composed.
    assert_eq!(device_label("Cafe\u{301}"), "Caf\u{e9}");
}

#[test]
fn dates_before_and_after_1970() {
    assert_eq!(format_local_time(0), "1970-01-01 00.00.00");
    assert_eq!(format_local_time(-1), "1969-12-31 23.59.59");
    assert_eq!(format_date(951_782_400), "2000-02-29");
}

#[test]
fn local_paths_encode_and_decode() {
    let p = LocalPath(vec![
        LocalName(b"a".to_vec()),
        LocalName(vec![0xff, 0xfe]),
        LocalName("\u{e9}".as_bytes().to_vec()),
    ]);
    assert_eq!(LocalPath::decode(&p.encode()), p);
    assert_eq!(
        LocalPath::decode(&LocalPath::root().encode()),
        LocalPath::root()
    );
}

/// Names from the corpus's alphabet: the characters that make trouble.
fn nasty_char() -> impl Strategy<Value = char> {
    prop_oneof![
        Just('a'),
        Just('A'),
        Just('.'),
        Just(' '),
        Just('\u{e9}'),
        Just('\u{301}'),
        Just('\u{df}'),
        Just('\u{1e9e}'),
        Just('\u{3a3}'),
        Just('\u{3c2}'),
        Just('\u{130}'),
        Just('\u{131}'),
        Just('\u{1f600}'),
        Just('\u{200b}'),
        Just(':'),
        Just('*'),
        Just('\\'),
        Just('\u{1}'),
        any::<char>(),
    ]
}

proptest! {
    /// The key of a key is itself: comparing by key is an equivalence.
    #[test]
    fn name_key_is_idempotent(chars in proptest::collection::vec(nasty_char(), 0..40)) {
        let s: String = chars.into_iter().collect();
        for rules in [VolumeRules::LINUX, VolumeRules::MACOS, VolumeRules::WINDOWS] {
            let k = key_of_str(&s, &rules);
            prop_assert_eq!(key_of_str(&k.0, &rules), k.clone());
        }
    }

    /// Any bytes at all give an answer, never a panic.
    #[test]
    fn arbitrary_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
        let n = LocalName(bytes);
        let _ = name_key(&n, &VolumeRules::WINDOWS);
        let _ = remote_refusal(&n, 250);
        if let Some(s) = n.as_str() {
            let _ = hold_refusal(s, &VolumeRules::WINDOWS, true);
        }
    }

    /// A conflict copy of a name Hearth accepts is a name Hearth accepts,
    /// within the limit, and holdable wherever the original was.
    #[test]
    fn conflict_names_are_always_valid(
        chars in proptest::collection::vec(nasty_char(), 1..300),
        number in 1u32..20,
        t in -10_000_000_000i64..10_000_000_000,
    ) {
        // Make the generated name one Hearth accepts: drop separators and
        // control characters, avoid blank and reserved names, keep it
        // within 250 bytes.
        let mut s: String = chars
            .into_iter()
            .filter(|c| !matches!(c, '/' | '\\') && (*c as u32) >= 0x20 && *c as u32 != 0x7f)
            .collect();
        s.push('x');
        let mut s = to_nfc(&s);
        while s.len() > 250 {
            s.pop();
        }
        let name = LocalName(s.clone().into_bytes());
        prop_assume!(remote_refusal(&name, 250).is_none());
        let c = conflict_name(&s, "Laptop", t, number, 250).unwrap();
        prop_assert!(c.len() <= 250);
        // Every copy's name is read back as a copy's.
        prop_assert!(looks_like_conflict_copy(&c), "{}", c);
        prop_assert_eq!(remote_refusal(&LocalName(c.clone().into_bytes()), 250), None);
        for rules in [VolumeRules::LINUX, VolumeRules::MACOS, VolumeRules::WINDOWS] {
            if hold_refusal(&s, &rules, false).is_none() {
                prop_assert_eq!(hold_refusal(&c, &rules, false), None, "{}", c);
            }
        }
        prop_assert_ne!(key_of_str(&c, &VolumeRules::MACOS), key_of_str(&s, &VolumeRules::MACOS));
    }
}

/// The quick path for ASCII names answers as the key comparison does, on
/// every kind of volume.
#[test]
fn engine_names_by_the_quick_path_and_by_the_key_agree() {
    let names = [
        ".hearthsync",
        ".HearthSync",
        ".hearthsync2",
        "x.hearthtmp",
        "X.HEARTHTMP",
        ".hearthtmp",
        "hearthtmp",
        "a.hearthtmp.txt",
        "report.txt",
        "",
        "p",
        "\u{17f}.hearthtmp",
        "x.hearth\u{17f}ync",
        ".hearth\u{17f}ync",
    ];
    for rules in [VolumeRules::LINUX, VolumeRules::MACOS, VolumeRules::WINDOWS] {
        let quick = EngineNames::new(&rules);
        for name in names {
            for at_root in [true, false] {
                let key = key_of_str(name, &rules).0;
                let by_key = (at_root && key == key_of_str(ENGINE_DIR, &rules).0)
                    || key.ends_with(&key_of_str(TEMP_SUFFIX, &rules).0);
                assert_eq!(
                    quick.matches(name, at_root),
                    by_key,
                    "{name:?} at_root {at_root} {rules:?}"
                );
            }
        }
    }
}

/// The engine's moving names are exactly its parking names and the middle
/// names of its two-step renames; anything else is not one, however close.
#[test]
fn moving_names_are_exactly_the_engines_own() {
    assert_eq!(parking_name(crate::ids::NodeId(3)), ".3.moving.hearthtmp");
    assert!(is_moving_name(".3.moving.hearthtmp"));
    assert!(is_moving_name(".op12.hearthtmp"));
    for name in [
        "3.moving.hearthtmp",
        "..moving.hearthtmp",
        ".x.moving.hearthtmp",
        ".op.hearthtmp",
        ".opx.hearthtmp",
        ".3.moving.HEARTHTMP",
        ".report.op12.hearthtmp",
        "x.hearthtmp",
        ".hearthtmp",
    ] {
        assert!(!is_moving_name(name), "{name:?}");
    }
}

/// R7 and finding 19 (review b366666, S1): `fold_char` is exactly Unicode
/// simple case folding, the mappings of status C and S of CaseFolding.txt
/// of the version docs/decisions.md names (18.0.0, the pinned compiler's
/// tables), and the identity for every other scalar value. The file is
/// kept in the repository as published (crates/core/data), so the table
/// can never drift from the one it is named after.
#[test]
fn fold_char_is_the_simple_case_folding_of_the_named_unicode_version() {
    let data = include_str!("../../data/CaseFolding-18.0.0.txt");
    assert!(data.starts_with("# CaseFolding-18.0.0.txt"));
    assert_eq!(
        char::UNICODE_VERSION,
        (18, 0, 0),
        "the version the keys are built on"
    );
    let mut simple = std::collections::BTreeMap::new();
    for line in data.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split(';').map(str::trim).collect();
        let (code, status, mapping) = (fields[0], fields[1], fields[2]);
        if status != "C" && status != "S" {
            continue;
        }
        let from = char::from_u32(u32::from_str_radix(code, 16).expect("hex")).expect("a char");
        let to = char::from_u32(u32::from_str_radix(mapping, 16).expect("hex")).expect("a char");
        simple.insert(from, to);
    }
    let differ: Vec<String> = (0..=u32::from(char::MAX))
        .filter_map(char::from_u32)
        .filter(|c| fold_char(*c) != simple.get(c).copied().unwrap_or(*c))
        .map(|c| {
            format!(
                "U+{:04X}: {:04X} not {:04X}",
                c as u32,
                fold_char(c) as u32,
                simple.get(&c).copied().unwrap_or(c) as u32
            )
        })
        .collect();
    assert!(differ.is_empty(), "{} differ: {differ:?}", differ.len());
}

/// The keys follow each system's measured comparison of case (the real-
/// disk letters scene, GitHub run 47503601807; the lead's ruling of
/// 2026-12-05). Fails at 3547d03, where every insensitive volume folded
/// by Unicode's simple folding: on APFS `Straße` and `STRASSE`, `ẞ` and
/// `ss` were two names (the volume holds one: the second create
/// collides), and on NTFS the long s and `s`, `ẞ` and `ß` were one (the
/// volume keeps two: needless clashes).
#[test]
fn each_system_compares_case_as_measured() {
    let one = |a: &str, b: &str, r: &VolumeRules| key_of_str(a, r) == key_of_str(b, r);
    // (first, second, APFS, NTFS, ext4): true for one name.
    let pairs = [
        ("\u{17f}.txt", "s.txt", true, false, false),
        ("Stra\u{df}e", "STRASSE", true, false, false),
        ("\u{1e9e}.txt", "ss.txt", true, false, false),
        ("\u{1e9e}.txt", "\u{df}.txt", true, false, false),
        ("\u{131}.txt", "I.txt", false, false, false),
        ("\u{131}.txt", "i.txt", false, false, false),
        ("\u{130}.txt", "i.txt", false, false, false),
        ("\u{130}.txt", "I.txt", false, false, false),
        // The Kelvin sign is canonically the letter K: one name with `K`
        // in NFC everywhere, and so with `k` wherever case is folded,
        // though NTFS keeps it apart (the engine's rule for names one in
        // NFC, as Hearth holds them: the second is listed as a clash).
        ("\u{212a}.txt", "k.txt", true, true, false),
        ("\u{212a}.txt", "K.txt", true, true, true),
        // What every insensitive volume folds.
        ("a.txt", "A.TXT", true, true, false),
        ("\u{e9}t\u{e9}", "\u{c9}T\u{c9}", true, true, false),
        // The ninth review's letters (F1, F2, F7). A small Greek letter
        // with ypogegrammeni and its capital: one by Windows' table (the
        // simple upper case), one by APFS's folding.
        ("\u{1fb3}.txt", "\u{1fbc}.txt", true, true, false),
        ("\u{3b1}\u{345}.txt", "\u{1fbc}.txt", true, true, false),
        // A decomposed small letter and its capital with the same mark:
        // one on NTFS, which upper-cases the units as held; the composed
        // `ǰ` has no one-letter capital and is two there, one here (names
        // one in NFC are one: listed, the safe side).
        ("j\u{30c}.txt", "J\u{30c}.txt", true, true, false),
        ("\u{1f0}.txt", "J\u{30c}.txt", true, true, false),
        ("h\u{331}.txt", "H\u{331}.txt", true, true, false),
        // The final sigma: NTFS (Windows 7's table) keeps it apart from
        // the sigmas; the key takes it as one (over, listed).
        ("\u{3c2}.txt", "\u{3c3}.txt", true, true, false),
        ("\u{3c2}.txt", "\u{3a3}.txt", true, true, false),
        // A ligature: no one-letter capital, two on NTFS, `ff` on APFS.
        ("\u{fb00}.txt", "ff.txt", true, false, false),
        // Beyond the Basic Multilingual Plane: two units, which no table
        // entry maps; APFS folds them.
        ("\u{10428}.txt", "\u{10400}.txt", true, false, false),
        // The long s with a dot above: through the long s, which NTFS
        // keeps apart from `S`, it stays apart from `Ṡ` (Windows 7's
        // table maps neither).
        ("\u{1e9b}.txt", "\u{1e60}.txt", true, false, false),
        // The combining ypogegrammeni is kept, not upper-cased to iota.
        ("x\u{345}.txt", "x\u{399}.txt", true, false, false),
    ];
    for (a, b, apfs, ntfs, ext4) in pairs {
        assert_eq!(one(a, b, &VolumeRules::MACOS), apfs, "APFS: {a} / {b}");
        assert_eq!(one(a, b, &VolumeRules::WINDOWS), ntfs, "NTFS: {a} / {b}");
        assert_eq!(one(a, b, &VolumeRules::LINUX), ext4, "ext4: {a} / {b}");
    }
}

/// The full folding of every scalar value is CaseFolding.txt's status C
/// and F mapping (one character to several where F has one), and itself
/// where the file has none.
#[test]
fn full_fold_is_the_full_case_folding_of_the_named_unicode_version() {
    let data = include_str!("../../data/CaseFolding-18.0.0.txt");
    let mut full = std::collections::BTreeMap::new();
    for line in data.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split(';').map(str::trim).collect();
        if fields[1] != "C" && fields[1] != "F" {
            continue;
        }
        let ch =
            |h: &str| char::from_u32(u32::from_str_radix(h, 16).expect("hex")).expect("a char");
        full.insert(
            ch(fields[0]),
            fields[2].split(' ').map(ch).collect::<String>(),
        );
    }
    let differ: Vec<String> = (0..=u32::from(char::MAX))
        .filter_map(char::from_u32)
        .filter(|c| {
            full_fold(*c).collect::<String>()
                != full.get(c).cloned().unwrap_or_else(|| c.to_string())
        })
        .map(|c| format!("U+{:04X}", c as u32))
        .collect();
    assert!(differ.is_empty(), "{} differ: {differ:?}", differ.len());
}

/// The ninth review's F1: Unicode's simple uppercase mapping, which the
/// NTFS key is built on, is field 12 of UnicodeData.txt of the version the
/// keys name, for every scalar value (the file's lines with that field,
/// kept in the repository as published: crates/core/data). The standard
/// library gives the full mapping, which differs for the 27 small Greek
/// letters with ypogegrammeni.
#[test]
fn simple_upper_is_field_12_of_the_named_unicode_version() {
    let data = include_str!("../../data/UnicodeData-18.0.0-uppercase.txt");
    assert!(data.starts_with("# UnicodeData-18.0.0-uppercase.txt"));
    assert_eq!(
        char::UNICODE_VERSION,
        (18, 0, 0),
        "the version the keys are built on"
    );
    let hex = |h: &str| char::from_u32(u32::from_str_radix(h, 16).expect("hex")).expect("a char");
    let field_12: std::collections::BTreeMap<char, char> = data
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let f: Vec<&str> = l.split(';').collect();
            (hex(f[0]), hex(f[12]))
        })
        .collect();
    assert!(field_12.len() > 1_400, "the whole file: {}", field_12.len());
    let differ: Vec<String> = (0..=u32::from(char::MAX))
        .filter_map(char::from_u32)
        .filter(|c| simple_upper(*c) != field_12.get(c).copied().unwrap_or(*c))
        .map(|c| format!("U+{:04X}", u32::from(c)))
        .collect();
    assert!(differ.is_empty(), "{} differ: {differ:?}", differ.len());
}

/// The ninth review's F1, letter by letter: every unit of the Basic
/// Multilingual Plane that Windows 7's upper-case table maps to another
/// has one NTFS key with it (else NTFS holds the two as one name while
/// the engine places both, and never settles). Fails at 89f5935 for the
/// 27 small Greek letters with ypogegrammeni (the key took the full upper
/// case, two letters). Where the key takes as one two units the table
/// keeps apart (the final sigma, the micro sign, the titlecase digraphs:
/// N2), the second name is listed: counted and printed, not refused.
#[test]
fn the_ntfs_key_never_keeps_apart_what_windows_7s_table_takes_as_one() {
    use crate::testkit::fs::windows_7_upcase;
    let rules = VolumeRules::WINDOWS;
    let key = |c: char| key_of_str(&c.to_string(), &rules);
    let mut under = Vec::new();
    let mut over = 0usize;
    for unit in 0..=u16::MAX {
        let Some(c) = char::from_u32(u32::from(unit)) else {
            continue; // a surrogate: no name holds one alone as text
        };
        let table = windows_7_upcase(unit);
        let up = char::from_u32(u32::from(table)).expect("the table maps letters to letters");
        if table != unit && key(c) != key(up) {
            under.push(format!("U+{unit:04X} -> U+{table:04X}"));
        }
        if table == unit && upcase_unit(c) != c {
            over += 1;
        }
    }
    println!("units the key upper-cases and Windows 7's table keeps: {over}");
    assert!(under.is_empty(), "{} kept apart: {under:?}", under.len());
}

/// The NTFS key upper-cases the decomposed name: for every unit of the
/// Basic Multilingual Plane, the unit and its own upper case by the key's
/// mapping (`upcase_unit`, the table the key stands for) have one key, so
/// decomposing first never keeps apart what upper-casing as held joins.
#[test]
fn every_unit_and_its_upper_case_have_one_ntfs_key() {
    let rules = VolumeRules::WINDOWS;
    let key = |c: char| key_of_str(&c.to_string(), &rules);
    let apart: Vec<String> = (0..=0xFFFF_u32)
        .filter_map(char::from_u32)
        .filter(|c| key(*c) != key(upcase_unit(*c)))
        .map(|c| format!("U+{:04X}", u32::from(c)))
        .collect();
    assert!(apart.is_empty(), "{apart:?}");
}

/// The NTFS key upper-cases a decomposed name character by character
/// (`upcase_unit`), so it must never move a letter into a mark or a mark
/// into a letter (the composition after it would then join or split
/// otherwise than the volume): for every scalar value the canonical
/// combining class stays. And the one mark with an upper case, the
/// ypogegrammeni, is the one `upcase_unit` keeps.
#[test]
fn the_upper_case_of_the_key_keeps_every_combining_class() {
    use unicode_normalization::char::canonical_combining_class as ccc;
    let moved: Vec<String> = (0..=u32::from(char::MAX))
        .filter_map(char::from_u32)
        .filter(|c| ccc(upcase_unit(*c)) != ccc(*c))
        .map(|c| format!("U+{:04X}", u32::from(c)))
        .collect();
    assert!(moved.is_empty(), "{moved:?}");
    let marks_with_a_case: Vec<u32> = (0..=u32::from(char::MAX))
        .filter_map(char::from_u32)
        .filter(|c| ccc(*c) != 0 && simple_upper(*c) != *c)
        .map(u32::from)
        .collect();
    assert_eq!(marks_with_a_case, [0x345]);
}

/// The ninth review's F7 (mutant n7): the rule stored with the keys names
/// the Unicode version, so a raise of it alone builds every key again (a
/// newer version may case more letters). Built for two versions, the
/// rules differ, on every system.
#[test]
fn a_raise_of_the_unicode_version_alone_changes_the_key_rule() {
    for rules in [VolumeRules::LINUX, VolumeRules::MACOS, VolumeRules::WINDOWS] {
        assert_ne!(
            rules.key_rule_of_unicode((17, 0, 0)),
            rules.key_rule_of_unicode((18, 0, 0)),
            "{:?}",
            rules.case
        );
        assert_eq!(
            rules.key_rule(),
            rules.key_rule_of_unicode(char::UNICODE_VERSION)
        );
    }
}
