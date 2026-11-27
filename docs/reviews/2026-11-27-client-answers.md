# Answers to the review of the real clients (2026-11-27)

The review is docs/reviews/2026-11-27-client.md: 2 findings that block
the merge, 16 to fix soon, 20 notes. One line of answer for each, in the
review's numbering: what was done and the test that proves it, or why
not. Tests are named by crate: fs is crates/fs/src/linux/tests.rs,
remote is crates/remote/src (tests.rs unless a file is named), cli is
crates/cli/src (host/tests.rs unless a file is named), e2e is
tools/e2e/sync_e2e.py.

## Blocking

1. Fixed. `LinuxFs` holds the root folder open for its whole life and
   compares what the path leads to with it on every call (device, inode,
   still linked); only `write_marker` and the new `LinuxFs::look_again`
   adopt another folder, and the host calls `look_again` only together
   with `Engine::resume()` after a `RootUnavailable` stop, where the
   engine's start-up guard decides. The stop's words offer
   `confirm-root` only as a deliberate choice. fs:
   `finding_1_a_root_removed_and_made_again_is_not_the_root`,
   `finding_1_a_root_that_was_removed_is_gone`,
   `finding_1_the_root_moved_away_and_back_is_the_root_again`; cli:
   `finding_5_a_new_watcher_is_started_when_one_stops_and_when_the_root_is_back`
   (no look before the engine stopped; one with every resume; the
   words).
2. Fixed. The script keeps the tree its own actions must give
   (`Expected`: a write sets a path, a rename moves a file or a folder
   with what is below, a delete removes) and never reads it back from a
   folder after sync; `settle` passes only when every device holds
   exactly that tree, in every stage. A mass change is approved only up
   to the number of files the script itself removed or overwrote since
   the last settle. Shown to fail: three runs with `--sabotage` (below).

## To fix soon

3. Fixed. The root itself is a folder whatever it is mounted as; only
   entries inside are special for being a mount's root. fs:
   `finding_3_a_root_that_is_a_mount_point_is_a_folder`,
   `a_mount_point_inside_the_root_is_special_and_not_entered`.
4. Fixed. After lost events the tree is walked with the existing
   watches left in place, stale ones dropped, and `Overflow` told last.
   fs: `finding_4_changes_right_after_an_overflow_is_told_are_hinted`
   (3,000 folders changed right after the word: all hinted).
5. Fixed. The watcher tells `Stopped` as its last word when the root's
   path no longer leads to the folder it watches or the system fails it
   (the kernel tells a move; a removal, a lazy unmount and a rename
   further up it does not while the folder is held open, so the watcher
   looks every five seconds), and `Unwatched(path)` once for a folder it
   cannot watch for another reason than the limit. The host starts a
   new watcher and notifies `WatcherOverflow` whenever one stopped and
   at every resume after `RootUnavailable`; one that cannot be started
   is tried again every minute and shown in `status`. fs:
   `finding_5_the_watcher_tells_when_its_root_is_moved_away`,
   `finding_5_the_watcher_tells_when_its_root_is_removed`,
   `finding_5_a_folder_that_cannot_be_watched_is_told_once`; cli:
   `finding_5_a_new_watcher_is_started_when_one_stops_and_when_the_root_is_back`,
   `a_watcher_that_cannot_be_started_is_tried_again_every_minute`.
6. Fixed. `Call`, `Payload`, `Raw`, `OpenWait`, `WTokenAnswer` and
   `WRotated` have hand-written `Debug` that names sizes only (a
   sign-in's body holds the verifier, a rotation's answer the token).
   remote: `finding_6_a_request_and_an_answer_never_show_a_token`,
   wire.rs `finding_6_no_shape_shows_a_token`, client.rs
   `finding_6_an_open_wait_never_shows_its_token`, and the last lines of
   `a_device_is_connected_by_grant_and_verifier` (`Poll`, `Grant`).
7. Fixed. A JSON body has a fixed two minutes, file content
   `body_timeout(len)`; an open wait is taken up again only until its
   own seconds and 15 more are over, then given up and answered `Lost`;
   a second SIGINT or SIGTERM ends the process at once. remote: http.rs
   `finding_7_a_body_is_given_the_time_of_what_is_expected`,
   `finding_7_a_body_that_stalls_is_given_up_after_its_own_time`,
   `finding_7_a_wait_that_is_not_answered_in_its_time_is_given_up`; cli:
   `finding_7_a_second_stop_signal_ends_the_process_at_once`.
8. Fixed. Required even when null: entry `parent`, `size`, `etag`,
   `hash`, `perms`, `crypt`; tree `page`, `rootSize`; entry info `lock`
   (and a lock's `until`); upload `chunks`. `list` stays optional.
   Checked against the server (internal/changes/entry.go, read.go;
   internal/httpapi/sync.go, sync_uploads.go at 46d3a9cd): none of these
   keys has `omitempty` and `chunks` is always an array, so there is no
   difference between server and contract and nothing stayed lenient.
   The keys of a refusal's `details` stay optional: each code has its
   own. remote: wire.rs
   `finding_8_a_key_the_contract_always_writes_must_be_there`,
   `finding_8_a_page_without_its_page_key_is_a_lost_answer`.
9. Fixed, with one deviation. "Up to date" needs: no news handed to the
   engine since its last step, that step idle, the journal empty, every
   chosen mount settled, the last wait answered, and a watcher running.
   A wait that backs off or got no answer shows as "Hearth cannot be
   reached or refuses; trying again". `HttpRemote::unreachable` is not
   dropped but narrowed and renamed `failing` (no answer, 429 or 5xx),
   and used only while the engine is still starting: there the wait is
   not asked at all, and without it a client started with no network
   would say "starting" for ever. cli:
   `finding_9_up_to_date_is_said_only_when_nothing_is_known_to_the_contrary`,
   `a_client_that_cannot_reach_hearth_at_its_start_says_so`,
   `a_wait_that_fails_is_slept_off_until_hearth_may_be_asked_again`.
10. Fixed. On `EngineError::Store` from a step, a wait or a command the
    engine is dropped, the store opened again and a new engine built; a
    second failure within a minute of that ends `run` with words for the
    person. cli:
    `finding_10_a_failure_of_the_state_database_is_answered_with_one_fresh_start`,
    `a_database_that_cannot_be_opened_again_ends_the_run`,
    `a_command_that_meets_a_failing_database_is_refused_and_the_loop_starts_afresh`.
11. Fixed. A path is looked for on Hearth's listing and then on the
    device (`hearth_sync_core::view::local_node_at`); a folder only on
    the device is unselected at once, stays where it is and is listed as
    not synced; a path on neither side is resolved as soon as either
    side has it. cli:
    `finding_11_a_folder_only_on_the_device_is_left_out_where_it_is`,
    `a_pending_leave_out_is_resolved_before_the_plan_that_would_fetch_it`,
    `a_synced_folder_left_out_leaves_through_the_holding_area`.
12. Fixed. `disconnect` removes the state database first, then the
    token, the settings last; `connect` removes a database it finds
    without settings before anything else. cli: home.rs
    `finding_12_forgetting_removes_the_database_first_and_the_settings_last`.
13. Fixed. `Host` reaches the disk, Hearth, the clock, its news, the
    store's maker and the watcher's through interfaces, and is driven
    with the core's test kit on the real state database. cli: 42 tests
    (was 0): host/tests.rs (the floor, the earlier of two times, news
    during a step, pause and resume, stop, the pending choices, the
    status states, the fresh start, the root's return, the watcher, the
    volume's probe, the signals), home.rs (save and load, the lock held
    twice, `check_apart`, the order of `forget`, the home's rights),
    control.rs (the socket's two ends), status.rs (`render`), connect.rs.
14. Fixed. `check_received`: on a device that only receives a path, a
    file is whole content the script wrote, or empty (counted and
    reported at the end; the README says why); half of a content fails.
15. Fixed. The script makes `sync-e2e-<pid>` inside `--work` and removes
    only that; the diskfull stage makes a new folder on the small volume
    and removes it; the first settle fails if either device holds
    anything.
16. Fixed. Any exception (not only `Failure`) leaves the folders, homes
    and logs in place and the devices stopped; the script's own error
    is printed with its trace.
17. Fixed. `clock_was_moved` reads the year in the device's own log
    lines and fails the stage if it is not the moved year.
18. For the lead: the entry in docs/progress.md is written at the merge.

## Notes

19. Fixed and said. A file is opened with `openat2` and the same resolve
    flags as the folders above it, after a look that refuses anything
    but a regular file. The module's text and docs/client.md now say
    what no kernel flag closes (a folder moved out between resolution
    and act; a node swapped in between the look and the open). fs:
    `links_are_reported_and_never_followed`,
    `a_fifo_is_special_and_is_not_opened`. A mount put over one file's
    name cannot be made in a test without privileges; it is listed under
    "Not built" as untested.
20. Fixed. The watcher reaches every folder beneath the root's held
    descriptor (module `resolve`, shared with `LinuxFs`) and watches it
    through the open descriptor. fs:
    `note_20_the_watcher_never_watches_through_a_link`.
21. Answered and fixed. `remove_held` takes an entry with everything
    below it, since whole folders are held, and a day's folder as a
    whole; that is now what the texts in crates/fs and docs/client.md
    say. The walk holds one open folder at a time, whatever the depth.
    fs: `note_21_a_held_entry_goes_with_everything_below_it`, and the
    6,000-byte-deep tree removed in
    `note_25_a_path_longer_than_the_systems_limit_is_reached`. The row
    in docs/core-design.md ("Unlinks one file under `.hearthsync/held`")
    is the core author's to change; the sentence is in the report.
22. Fixed: docs/client.md says what `set_meta` does to the three
    execute bits.
23. Fixed: the comment in `volume` and docs/client.md say that xfs
    derives the id from the device number.
24. Fixed. The probe removes probe folders left by a killed probe
    (known by name; fs:
    `note_24_the_probe_removes_what_a_killed_probe_left`, probe.rs
    `a_probe_folder_is_known_by_its_name_and_is_an_engine_temp_name`);
    it tests whether a trailing dot survives, besides the four type
    numbers; `run` probes only when the marker in the folder is the
    database's, or on the first start after `connect`, and otherwise
    when the engine is resumed or the root confirmed (cli:
    `note_24_the_volume_is_probed_only_in_a_folder_known_to_be_the_root`).
    A case rule set on a single folder below the root is not seen: said
    in probe.rs and under "Not built".
25. Fixed. A path is walked in pieces below the system's limit, each
    beneath the folder before. fs:
    `note_25_a_path_longer_than_the_systems_limit_is_reached`, resolve.rs
    `a_path_is_cut_into_pieces_below_the_systems_limit`.
26. Fixed: checked arithmetic. remote:
    `note_26_a_content_range_that_overflows_is_a_lost_answer`.
27. Fixed: 0 days means no rotation. remote:
    `note_27_a_rotation_period_of_no_days_is_no_rotation`.
28. Fixed, all four. A refusal's details are read apart from its code
    (http.rs
    `note_28_a_refusal_keeps_its_code_when_its_details_cannot_be_read`);
    a stored chunk is `{n, size, hash}` only, and an answer about
    another upload than the one asked for is lost (wire.rs
    `note_28_stored_chunks_are_read_in_the_contracts_form_only`,
    `note_28_an_answer_about_another_upload_is_a_lost_answer`); an etag
    is checked again before it goes into a header
    (`note_28_an_etag_not_in_its_written_form_is_not_sent`).
29. Fixed by changing the promise and the handling. `TokenStore::save`
    now says that after an error the store holds the old token or the
    new one; the rotation then keeps the old one in use and stores it
    again before it asks the server for another. remote:
    `note_29_after_a_store_that_failed_the_token_in_use_is_stored_again_first`,
    `note_29_no_rotation_is_asked_while_the_store_cannot_be_put_right`.
30. Answered. The client is right by the contract (1.3: the header goes
    with a session or an app password, not with a sync token);
    docs/client.md says so. The sentence in docs/core-design.md that
    lists the header is the core author's to change; it is in the
    report.
31. Fixed. The authority is parsed: a name of plain labels or a
    bracketed IPv6 address, then nothing or a port of digits. remote:
    http.rs `note_31_an_authority_is_a_host_and_a_port_and_nothing_else`.
    The missing setting for an operator's own certificate authority is
    under "Not built".
32. Fixed. `connect` and `run` refuse a home that is not mode 0700 and
    the caller's own; the state database is made 0600 before the store
    opens it and the socket right after it is bound. cli: home.rs
    `note_32_the_home_must_be_its_owners_alone`, control.rs
    `a_request_is_delivered_and_its_reply_comes_back`.
33. Fixed. Every setting is saved before the loop acts on it. cli:
    `note_33_a_pause_that_cannot_be_saved_changes_nothing`.
34. Answered with the figure. The device's side is an indexed read
    (8 µs). Hearth's side reads one row for every entry in the folders
    along the path, 11 µs each: 55 ms a look beside 5,000 entries, in a
    release build on the build machine (cli:
    `note_34_what_a_pending_choice_costs_at_each_step`, run with
    `--ignored --nocapture`). docs/client.md has it. Making it cheap
    needs a lookup of Hearth's entries by name in the store, which is
    not this crate's; it is in the report as a request.
35. Fixed: "Not built" in docs/client.md now lists the secret store, the
    app password from a file, the database check, the conflicts
    command, the diagnostic bundle and adding a folder.
36. Fixed: removed `HttpRemote::device` and `rename_device` (and the
    `PATCH` arm), `SignIn::instance_id`, the three unused fields of
    `VolumeProbe`, `Settings::device_id` and the `Device` type.
    `LinuxFs::root` stays: the host's probe now uses it.
37. Fixed. The watcher's invariant says what happens to hints inside a
    tree taken as moved out; the loop's floor is now the loop's own (a
    timer nearer than the floor is met at the floor; cli:
    `note_37_a_timer_nearer_than_the_floor_is_met_at_the_floor`); the
    module text names docs/core-design.md.
38. Added. fs: the folder inside a new folder is watched
    (`the_watcher_hints_folders_by_their_present_path`), `Overflow`,
    `Stopped`, the root moved away and back, a mount point and a FIFO in
    a listing, `remove_temp` on a folder, `free_space`. remote: a 200 to
    a range, a redirect with Hearth's header, a gateway's 5xx on a
    write, a body cut short, the late answer of an abandoned wait, a
    wait across a rotation (named for R28, as is the rotation's own
    test), and an early refusal of a 16 MiB body (the client sees
    either the refusal or a lost answer, once; which of the two is
    printed by the test). cli: finding 13. Still not tested, and listed
    under "Not built": the watch limit, a real unmount, an xfs, btrfs or
    case-folding volume, anything over TLS. The end-to-end script still
    has no stage for selective sync, a share, a replaced root, links,
    names that are not NFC, an instance change or a removed device.

## The browser approval (commit 1693bcd, after the review's base)

Kept, as built against the contract's changelog (i). A server without
the feature `grant-browser` gets exactly the earlier request (remote:
`a_device_is_connected_by_grant_and_verifier` compares the keys sent).
The page a server names is accepted by `SignIn::start` and handed to
`xdg-open` by `connect` only if it is an address of the origin signed in
to, compared as parsed scheme, host and port (`Origin::holds`);
otherwise `connect` refuses and names `--code`. A browser grant that ran
out ends `connect` with words that say the page is not used again.
remote: http.rs `a_page_is_of_the_origin_only_by_scheme_host_and_port`,
`a_browser_grants_page_must_be_of_the_origin_signed_in_to`; cli:
connect.rs `only_a_page_of_the_server_signed_in_to_is_opened`,
`a_browser_grant_that_ran_out_says_that_its_page_is_not_used_again`.
