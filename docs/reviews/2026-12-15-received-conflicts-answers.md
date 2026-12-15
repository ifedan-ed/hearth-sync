# Answers to the review of the received conflict copies (2026-12-15)

One by one, to docs/reviews/2026-12-15-received-conflicts.md.

## Blocking

1. Fixed in the core: `names::looks_like_conflict_copy` reads the exact
   marker with `strip_marker`, before the extension or, for a name
   without one, at its end. The other caller (the guarantee check in
   guarantees.rs, on copies the engine named itself) is served the same:
   every name `conflict_name` makes is read back as a copy's, which the
   property test `conflict_names_are_always_valid` now asserts for every
   generated name. Regression test
   `finding_1_a_conflict_copy_is_known_by_its_exact_marker` (names
   tests): the four names of the review and `.bashrc (conflict d, ...)`
   are copies; "Meeting (conflict with Bob).docx", "a (conflict x).txt",
   "Essay (conflict resolution notes).pdf" and a marker with an empty
   label are not. The core's tests ran: 1,058 passed.

2. Fixed with one check: `received::copy_path` reads the node's present
   name on this device and gives a path only while that name is a
   conflict copy's; `listed`, `prune` and `note` all go through it.
   Tests `finding_2_a_received_copy_renamed_to_a_plain_name_leaves_the_list`
   (the copy renamed to `notes.txt` on the device: it reaches Hearth
   under that name and leaves the list) and
   `finding_2_a_kept_number_naming_a_plain_file_lists_nothing` (a list
   naming every node of a store whose only file is `plain.txt`).

## To fix or answer

3. Fixed: a finished move is noted as a finished download is (the name
   decides, not the kind). Test
   `finding_3_a_copy_that_arrives_by_a_move_is_listed`: a synced file
   renamed on Hearth to a conflict copy's name is listed once it arrives.

4. Fixed: a home without the list (this version's first start, a new or
   rebuilt state, a damaged file) reads the store whole once
   (`Received::scan`, `all_nodes` and one record each) and notes every
   item whose present name is a copy's; that covers copies that were
   here before the upgrade and a download the engine's recovery finished
   before the first look. Test `finding_4_copies_already_here_are_found_once`.
   docs/client.md and the module's text say so. The cost grows with the
   items, once per home.

5. Fixed: `FILE_TMP` (`received-conflicts.json.tmp`) is a state file;
   `save` writes under it. The forget test
   (`finding_12_forgetting_removes_the_database_first_and_the_settings_last`)
   now leaves both files in the home first and checks they are gone.

## Notes

The module's invariants now say that the folder is not flushed after
the rename (a power cut may bring back the list before; the next change
writes it anew). The name is read from the store, not cut from the
displayed path.

Tests: cli 59 passed, core 1,058 passed (release), clippy (cli and core,
all targets) and fmt clean, on the bench machine.
