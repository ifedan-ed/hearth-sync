# Answers to the review of the desktop host (2026-12-15)

One by one, to docs/reviews/2026-12-15-desktop-host.md.

## Blocking

1. Fixed. `activity` and `transfers` carry `#[serde(default)]` in
   crates/cli/src/status.rs, with the reason in their comments; the
   `Option` fields read as none when missing already. Regression test
   `finding_1_a_report_from_before_the_desktop_fields_is_read` (status.rs):
   a report with the five new keys removed reads into the new type and
   equals the report without them. The same in hearth-native's
   `protocol::StatusReport` (branch desktop), with its test
   `a_status_from_before_the_desktop_fields_is_read`.

2. Fixed. In events mode both kinds of grant go through `browser_page`
   (`grant_event`, connect.rs): a page not at the address of the server
   signed in to ends as `failed`, before any line names it. Regression
   test `finding_2_the_app_is_handed_only_a_page_of_the_server`, for a
   browser grant and a code grant, each with a good and a foreign page.

3. Fixed. `tell` writes with `writeln!` to the writer it is given (a
   locked standard output) and flushes; its error is returned, never a
   panic. What each caller does with it: the `grant` line not written
   ends the sign-in as failed ("the app that started the sign-in is
   gone"), nothing connected, exit 1; a final line (`denied`, `expired`,
   `failed`) not written is dropped, the exit code and standard error
   still say how it ended; the `connected` line not written is said on
   standard error and the command ends with success, since the token and
   the settings are stored and the device is connected. The module's
   invariant now says "the last line written" and names that case.
   Regression test `finding_3_a_closed_pipe_is_an_error_not_a_panic`
   (a writer that refuses with BrokenPipe; a good writer gets exactly
   one line).

## To fix or answer

4. The line is right: `connected.device` is the device's name as Hearth
   keeps it (`Connected::device_name`). The desktop's text was wrong and
   is changed: `protocol::ConnectEvent::Connected::device` and
   `accounts::Account::device` now say "the device's name as Hearth
   keeps it" (hearth-native, branch desktop).

5. Measured: docs/performance.md, "The desktop fields of the status (the
   journal read after each step)", the scale stage with main and with
   this branch on the bench machine. `item_path` became `activity::Paths`, which
   reads the mounts once per look (per `Activity::look` and per report's
   `transfers`), and only when a path is not on disk.

6. Done in the merge commit: README.md checked (one page; it needs
   nothing: the desktop fields are in crates/cli/README.md and
   docs/client.md), AGENTS.md has no new rule, the progress entry names
   this review and these answers. Hearth's docs/sync.md (a dated note
   under its opening) and docs/todo.md are changed on Hearth's branch
   sync-desktop-host; docs/roadmap.md is not changed (its sync
   paragraph points to "Across all phases", which this does not alter).
