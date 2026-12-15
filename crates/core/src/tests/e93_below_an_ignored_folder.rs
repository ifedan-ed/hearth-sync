//! E93 (the simulator's seed 90132): nothing below a folder the device
//! ignores is listed.
//!
//! Hearth holds a folder under an ignored name (`.DS_Store`, a folder
//! there by another client's doing) and in it a file bearing one of the
//! engine's own names. The device ignores the folder and so everything
//! in it; the file was listed all the same, `engine_name`, as such a
//! file is where the device does sync. A listing says what the person
//! may want to act on; inside what the device leaves out there is
//! nothing to say (R16).

use super::*;

/// The seed's scene, on every kind of volume, with an ordinary file
/// beside the engine-named one: nothing is listed and nothing comes down.
/// At a place the device syncs, the same name is still listed (R14).
#[test]
fn e93_an_engine_named_file_below_an_ignored_folder_is_not_listed() {
    for rules in [
        VolumeRules::LINUX,
        VolumeRules::MACOS,
        VolumeRules::WINDOWS,
    ] {
        let (mut w, mut e) = setup(90_132, rules);
        w.remote.client_mkdir(&[".DS_Store"]);
        w.remote
            .client_write(&[".DS_Store", "n2.hearthtmp"], b"c1");
        w.remote.client_write(&[".DS_Store", "plain.txt"], b"c2");
        w.remote.client_mkdir(&["kept"]);
        w.remote.client_write(&["kept", "n3.hearthtmp"], b"c3");
        settle(&mut w, &mut e);
        let obs = e.observe().expect("observable");
        let listed: Vec<_> = obs.problems.iter().map(|p| p.path.clone()).collect();
        assert_eq!(
            listed,
            vec!["kept/n3.hearthtmp".to_owned()],
            "{rules:?}: {:?}",
            obs.problems
        );
        assert!(!w.fs.exists(&[".DS_Store"]), "{rules:?}");
        assert!(!w.fs.exists(&["kept", "n3.hearthtmp"]), "{rules:?}");
        assert!(w.fs.exists(&["kept"]), "{rules:?}");
        let v = guarantees::i10_problems_listed(&obs);
        assert!(v.is_empty(), "{rules:?}: I10: {v:#?}");
    }
}
