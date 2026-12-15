# Review of the desktop host (branch desktop-host, 2026-12-15)

The second reader's findings on `git diff main...desktop-host`
(crates/cli only; head 5763b10, the code at e24e21d). Read against the
contract at the `CONTRACT` pin, the 13 guarantees and AGENTS.md, "The
real clients". The engine and the store are not changed; no guarantee
is touched by the engine's side. The answers go beside this file
(2026-12-15-desktop-host-answers.md), one by one.

Verdict: not approved yet. Findings 1 to 3 block the merge; 4 to 6 are
to be fixed or answered before it; the notes need no answer.

## Blocking

1. `status` breaks across a version change of the running client.
   `hearth-sync status` reads `Reply::Status(StatusReport)` from the
   running `run` through the control socket (control.rs, `ask`). The new
   `activity` and `transfers` are `Vec`s with no `#[serde(default)]`, so
   a new `status` asking a `run` started from the old program (the
   binary replaced, the service not yet restarted) fails with "the
   running client's answer cannot be read: missing field `activity`",
   in text and `--json` alike. The new `Option` fields are read as none
   when missing; the two lists are not. Wanted: `#[serde(default)]` on
   both (the same in hearth-native's `protocol::StatusReport`, which
   reads the service's answer the same way), and a test that reads the
   old reply's JSON (a report without the four new keys) into the new
   type. The old `status` against a new `run` is fine: unknown keys are
   ignored (no `deny_unknown_fields`).

2. `connect --events` hands the app an unchecked page for a code grant.
   `tell_grant` checks the page with `browser_page` (the server's own
   address) only for a browser grant; for a code grant `verify_url` goes
   to the app as Hearth sent it. Before this change a code grant's page
   was only printed for a person to read; now the desktop app opens it
   (and shows it as a QR code), so the server's answer chooses what a
   program on this machine opens, which is what `browser_page` exists to
   refuse. Wanted: the same check for both kinds in events mode (a page
   not at the server's address ends as `failed`), and a test for each.

3. `tell` panics instead of ending quietly when the app is gone.
   `println!` panics on a write error; a Rust program ignores SIGPIPE,
   so a closed pipe is `EPIPE` and the process ends in a panic (exit
   101), with no final line and against the function's own text ("a
   line that cannot be written means the app is gone, and nothing is
   left to tell"). The `connected` line is written after the token and
   settings are saved, so a panic there leaves a connected home whose
   connect reported a crash. Wanted: write with `writeln!` on a locked
   stdout and an explicit flush, the error handled as the text says
   (ignored, or the process ends with a plain error), and the module's
   invariant ("the last line is always a final one") worded for the one
   case where nothing can be written. A test with a closed writer is
   possible if `tell` takes `impl Write`.

## To fix or answer before the merge

4. `connected.device` names the device's name; the desktop's
   `protocol::ConnectEvent::Connected` documents `device` as "The
   device's id". One of the two is wrong; say which and change the
   other, so the protocol's text and the line agree.

5. Standard 3 (speed): the journal is now read after every step that
   worked (up to 1,000 `ops` rows, and a path read with all mounts for
   each operation first seen). docs/progress.md says it is not measured.
   Wanted: a figure on the scale stage (or the client's benchmark)
   before and after, in docs/performance.md, against the plan's 7.9
   budgets. `item_path` reads every mount for every call; reading the
   mounts once per `look` is the plain fix if the figure asks for one.

6. The merge's own paperwork (AGENTS.md, "Keeping the work easy to pick
   up"): the merge commit updates README.md (it is one page; check that
   it needs nothing), AGENTS.md if a rule is new (none is, as far as
   this reader sees), the sync state line in Hearth's docs/sync.md and
   docs/roadmap.md, and Hearth's docs/todo.md (the measurement of 5 if
   left open; the desktop's matching change of 1). The progress entry
   of the merge names this review.

## Notes (no answer needed)

- Ordering and flushing of the stream are right: Rust's stdout is line
  buffered also on a pipe, each event is one `println!` of one
  serialised line, every other print of `connect` is off in events mode
  (the waiting note goes to stderr), and each way out of
  `connect_device` tells exactly one final line after the `grant` line.
  Errors before `connect` is called (argument parsing, the home) reach
  the app only as the exit code and stderr; the README could say so.
- Secrets: no event or status field carries the token, the grant's
  verifier or the upload session id (`TransferRow::upload_id` is not
  copied). `failed`'s text comes from `CliError`, which the remote
  crate keeps free of the token. No new socket or file is made; the
  control socket and the token file are not touched by this branch.
- Shutdown and sign-out: the events path holds the home's lock as
  before, and a killed `connect` releases it with the process. A
  `connect` whose app died keeps polling until the grant runs out; that
  is the old behaviour and harmless (the lock is free for a new connect
  only then; the app should kill its child when it closes).
- Activity: `expect_hash` is the content downloaded or uploaded, so
  "synced hash equals it" is the right test of an operation's effect.
  After a fresh start the database is reopened at its last committed
  state with the same ids, so `seen` stays meaningful. Activity is
  looked at only after `StepOutcome::Worked`, which is every step that
  can end an operation.
- Backward compatibility of the output: `status` text is unchanged;
  `status --json` only gains keys. A consumer that rejects unknown keys
  would break, but none in this repository does.

## Tests run

On the bench machine (the bench runner, the pinned toolchain 1.100.0), at
5763b10: `cargo fmt --all -- --check` clean; `cargo clippy -p
hearth-sync-cli --all-targets -- -D warnings` clean; `cargo test -p
hearth-sync-cli` 50 passed, 0 failed, 1 ignored. The tests pass; the
findings above are what they do not cover.

## Re-reading (head 36581a0): approved

The answers (2026-12-15-desktop-host-answers.md) were read against
the code, one by one, in `git diff 9474353..36581a0`.

1 to 3 are fixed as asked, each with its regression test
(`finding_1_a_report_from_before_the_desktop_fields_is_read`,
`finding_2_the_app_is_handed_only_a_page_of_the_server`,
`finding_3_a_closed_pipe_is_an_error_not_a_panic`). In events mode a
code grant whose page is not at the server's address now ends as
`failed`. Before, that page was only printed. This is the intended
strictness. 4 is answered: the line was right, and the desktop's text
changes. 5 is measured in docs/performance.md, with no change in time
and 2 to 3 MiB more peak memory. The mounts are now read once per look.
For 6, the progress entry names the review, and Hearth's docs/sync.md
and docs/todo.md are on Hearth's branch sync-desktop-host.

One remark needs no change here. The answer to 6 says Hearth's
docs/roadmap.md was changed, but that branch changes only docs/sync.md
and docs/todo.md. The roadmap's sync step does not change state with
this merge, so nothing is missing. When Hearth's branch is merged, its
todo line "merge: hearth-sync branch desktop-host" is done and goes.

The tools/e2e/with-hearth.sh change uses `hearth new-account-folders
set --none`, which is on Hearth's main.

On the bench machine at 36581a0, fmt and clippy (`-D warnings`) are clean, and
`cargo test -p hearth-sync-cli` gives 53 passed, 0 failed, 1 ignored.
