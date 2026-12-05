#!/usr/bin/env python3
"""tools/mutants.py [NAME...] - the mutation check of the whole apparatus.

  tools/mutants.py [NAME...]                       the baseline, then the mutants
  tools/mutants.py --baseline-to FILE              the baseline only, kept in FILE
  tools/mutants.py --baseline-from FILE NAME...    the mutants against a kept baseline
  tools/mutants.py --list                          the mutants' names, as JSON

Each mutant is a small, deliberate defect in the engine (crates/core),
applied to a scratch copy of the committed tree (never to this checkout).

First the unmutated tree is run (`hearth-sim hunt --write-baseline`):
every named scenario, the names corpus and MUTANT_SEEDS generated seeds,
each with its outcome. Then each mutant is run on the same scenarios
(`hearth-sim hunt --baseline`). A mutant is caught only by a scenario
whose outcome differs from the baseline's: one that passes on the
unmutated engine and fails on the mutant, or fails in another way. A
failure the unmutated engine has too proves nothing. A mutant that is
not caught is a hole in the simulator or the judges.

Each mutant names the guarantees meant to catch it. The verdict of a
mutant is one of:

  CAUGHT AS MEANT   a scenario's outcome gained a finding of one of those
                    guarantees that the baseline's outcome does not have;
  CAUGHT AS MEANT BY THE MODEL ONLY  as above, but only the model's
                    judge gained it: the world's and the engine's missed it;
  CAUGHT OTHERWISE  outcomes differ, but by other guarantees only: the
                    judge meant for this defect did not see it (a hole);
  NOT CAUGHT        every scenario ends as on the unmutated engine (a hole);
  MISSED ITS SCENARIO  caught, but not by a scenario REQUIRED names for it,
                    or by none matching a pattern REQUIRED gives (the
                    scenario written to meet it no longer does).

The unmutated tree itself is run a second time against its own baseline
and must be NOT CAUGHT: a tool that calls the unbroken engine caught
proves nothing (the review's finding 27).

Every replacement must match exactly once, so a mutant that no longer
applies (the engine changed) fails loudly instead of testing nothing.
The exit status is 1 unless the unmutated engine is NOT CAUGHT and every
mutant run is CAUGHT AS MEANT.

Run through ci/cargo.sh (loadwait, 4 CPUs, core dumps off). Copies live
in target/mutants/<name>/tree (ignored) and are removed afterwards. The
build volume is MUTANT_TARGET (default hearth-sync-target-mutants).

MUTANT_CARGO names another way to run cargo in a copy: the words of a
command, `{copy}` standing for the copy's folder, to which cargo's own
arguments are added; the command must run with the copy as its working
folder and pass the run's standard output through. The default is
`{copy}/ci/cargo.sh`. On the bench machine it is that machine's runner
with the copy and the word `cargo` (and whatever keeps the build between
runs set in the environment): every copy is a folder named `tree`, so a
runner that names its build folder after the checkout builds them all in
one. The baseline is read from the baseline run's standard output, so
nothing has to come back from where the run was but what it printed.
`MUTANT_CARGO=cargo` is plain cargo in the copy.

The check can be split over machines: `--baseline-to FILE` runs the
unmutated tree twice (the baseline, and against it: NOT CAUGHT or the
exit status is 1) and keeps the baseline in FILE; `--baseline-from FILE`
runs the named mutants against that file, on any machine with the same
commit. The file's first line names the commit it was made on, and a
baseline of another commit is refused (the scenario names alone do not
tell: a merge changes outcomes and adds no name, and every scenario that
differs would be counted to each mutant). The file is kept only when the
unmutated engine was not caught against it. `--list` gives the names to
share out.
"""
import json, os, re, shutil, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# The commit every copy is made from, fixed when the run starts.
RUN_COMMIT = subprocess.run(["git", "-C", ROOT, "rev-parse", "HEAD"],
                            capture_output=True, text=True, check=True).stdout.strip()
# How cargo is run in a copy (the module's text has the rule).
CARGO = os.environ.get("MUTANT_CARGO", "{copy}/ci/cargo.sh")
# The baseline's name in a copy, as a run there reads it: a run's working
# folder is its copy.
BASELINE = "baseline.txt"
# The first line of a kept baseline (`--baseline-to`): the commit it was
# made on follows.
KEPT_HEAD = "# hearth-sim baseline of commit "
EXEC = "crates/core/src/engine/exec.rs"
SCAN = "crates/core/src/engine/scan.rs"
STARTUP = "crates/core/src/engine/startup.rs"
OVERLAY = "crates/core/src/engine/overlay.rs"
SWAP = "crates/core/src/engine/exec/swap.rs"
PLAN_PASS = "crates/core/src/engine/plan_pass.rs"
PLAN = "crates/core/src/plan/mod.rs"
NOT_DURABLE = (
    "crates/core/src/engine/durable.rs",
    "        if self.durability.unsynced && !self.step_goes_ahead()? {\n            self.make_durable()?;\n        }\n        Ok(env)",
    "        Ok(env)",
)
ROOT_AS_EMPTY = (
    SCAN,
    "Err(FsError::RootUnavailable | FsError::NotFound | FsError::NotAFolder) => {\n                self.root_away_keeping(dir, recursive);\n                return Ok(());",
    "Err(FsError::RootUnavailable | FsError::NotFound | FsError::NotAFolder) => {\n                self.mark_missing(dir, now)?;\n                return Ok(());",
)

# name: (what the defect is, the guarantees meant to catch it, [(file, old, new)])
MUTANTS = {
    "skip-download-hash": (
        "a download is put in place without comparing its SHA-256 with Hearth's",
        ["I5", "I4"],
        [(EXEC, "if let Some(want) = r.hash\n                    && want != got",
                "if let Some(want) = r.hash\n                    && false\n                    && want != got")],
    ),
    "drop-conflict-copy": (
        "a replaced local file that differs from the base is taken away, not kept as a conflict copy",
        ["I2", "I9"],
        [(EXEC, "                if is_synced || old_hash == new_hash {\n                    return self.download_take_away(",
                "                if true || is_synced || old_hash == new_hash {\n                    return self.download_take_away(")],
    ),
    "missing-root-as-empty": (
        "a sync root that cannot be listed is read as a folder whose contents were deleted, and the settle of missing items does not look at the root first",
        ["I6"],
        # Two guards of one fault since core-fix 5a5cc69 (review
        # 2026-11-29, finding 3): the scan's reading alone is undone by
        # `settle_missing`'s look at the root, and the run on 22291db found
        # the scan's half alone harms nothing (every judge passes). The
        # defect is both halves; `no-root-guard` is the root check gone
        # everywhere.
        [ROOT_AS_EMPTY,
         (SCAN, "        if !self.root_is_ours(env)? {\n            return Ok(true);\n        }\n        let mut batch = Vec::new();\n        let mut removed = BTreeSet::new();",
                "        let mut batch = Vec::new();\n        let mut removed = BTreeSet::new();")],
    ),
    "no-root-guard": (
        "as missing-root-as-empty, and the check of the root's marker and volume always says the root is ours",
        # Caught by I6 alone (review N34): the root scenarios make the
        # engine read the root while it is gone. The volume is asked
        # through `outside_to_read_root`, as the real check asks it: asked
        # straight from `env`, the mutant itself called the disk with
        # batches not yet durable, and the core's witness stopped every
        # run whose first step after a settled point checked the root
        # (I11[Engine]) before the defect could show (sim author 12,
        # 2026-12-02: the reason it had one catcher).
        ["I6"],
        [ROOT_AS_EMPTY,
         (STARTUP, "    pub(super) fn root_is_ours(&mut self, env: &mut Env<'_>) -> EngineResult<bool> {\n",
                   "    pub(super) fn root_is_ours(&mut self, env: &mut Env<'_>) -> EngineResult<bool> {\n        if self.outside_to_read_root(env)?.fs.volume().is_ok() || env.fs.volume().is_err() {\n            return Ok(true);\n        }\n")],
    ),
    "blind-retry-after-412": (
        "a replace refused 412 is sent again at once with the etag the refusal carried (R27)",
        ["I3"],
        [(EXEC, "            self.outside(env)?\n                .remote\n                .replace_content(&r.id, &cond, &body, expect, mtime_us, &epochs)\n        };",
                "            let env = self.outside(env)?;\n            match env.remote.replace_content(&r.id, &cond, &body, expect, mtime_us, &epochs) {\n                Err(e) if e.code() == Some(&ErrorCode::Precondition) => {\n                    match e.entry().and_then(|x| x.etag.clone()) {\n                        Some(etag) => env.remote.replace_content(\n                            &r.id,\n                            &FileCondition::IfMatch(etag),\n                            &body,\n                            expect,\n                            mtime_us,\n                            &epochs,\n                        ),\n                        None => Err(e),\n                    }\n                }\n                other => other,\n            }\n        };")],
    ),
    "synced-from-the-feed": (
        "what Hearth reports for a file is taken as the synced content without a download (R27, second rule)",
        ["I3", "I5"],
        [(OVERLAY, "        rec.remote = Some(row.clone());\n        self.nodes.insert(n, Some(rec));\n        self.writes.push(Write::PutRemote(row));",
                   "        if let (Some(s), Some(h)) = (rec.synced.as_mut(), row.hash) {\n            if s.kind == row.kind {\n                s.hash = Some(h);\n                s.remote_etag = row.etag.clone();\n                self.writes.push(Write::PutSynced(s.clone()));\n            }\n        }\n        rec.remote = Some(row.clone());\n        self.nodes.insert(n, Some(rec));\n        self.writes.push(Write::PutRemote(row));")],
    ),
    "ignore-precondition": (
        "a 412 on an upload is taken as success whatever Hearth holds",
        ["I1", "I2", "I3", "I8"],
        [(EXEC, "if let Some(entry) = e.entry()\n                    && entry.hash == Some(expect)\n                    && entry.kind == Kind::File",
                "if let Some(entry) = e.entry()\n                    && entry.kind == Kind::File"),
         (EXEC, "if entry.hash != Some(expect) {\n            return fail(Fail::replan());\n        }\n        // A new entry (also row B's",
                "// A new entry (also row B's")],
    ),
    "no-fsync-before-swap": (
        "a download is renamed into place without flushing its bytes first",
        ["I4", "I1", "I8"],
        [(EXEC, "if let Err(e) = self.outside_for_temp(env, op.id)?.fs.sync_file(&temp) {\n                    return fail(Fail::fs(&e));\n                }\n",
                "")],
    ),
    "skip-upload-rehash": (
        "an upload does not compare the bytes it read with the hash taken at rest",
        ["I5"],
        [(EXEC, "if Hash::of(&body) != expect {", "if false && Hash::of(&body) != expect {")],
    ),
    "folder-delete-ignores-412": (
        "a folder delete refused because something below changed is taken as done",
        ["I8", "I1", "I3"],
        [(EXEC, "                self.split_deletes.insert(op.node);\n                self.wake.insert(rec.mount.clone());\n                return fail(Fail::remote(&e));",
                "                // MUTANT: taken as done.")],
    ),
    "local-delete-unchecked": (
        "a local removal takes the file under its temporary name away without comparing it with the synced content (review N35, 3.7 step 5)",
        ["I1", "I2"],
        [(EXEC, "        let is_synced = content.is_some() && content == synced_hash;\n        if !is_synced || !Self::delete_as_planned(&op, rec) {",
                "        let is_synced = content.is_some() && content == synced_hash;\n        if !Self::delete_as_planned(&op, rec) {")],
    ),
    "unlink-instead-of-trash": (
        "a delete where Hearth keeps nothing unlinks the file instead of moving it to the computer's trash (R52)",
        ["I1"],
        [(EXEC, "        if kept {\n            if let Err(e) = remove_temp_durably(self.outside(env)?, &temp) {",
                "        if true || kept {\n            if let Err(e) = remove_temp_durably(self.outside(env)?, &temp) {")],
    ),
    "keep-a-copy": (
        "a delete keeps what it takes away in the engine's folder (the retired holding area) instead of removing it (R52)",
        ["R52"],
        [(EXEC, "        if kept {\n            if let Err(e) = remove_temp_durably(self.outside(env)?, &temp) {",
                "        if kept {\n            let _ = self.outside(env)?.fs.mkdir(&crate::fs::layout::old_held_dir());\n            let kept = crate::fs::layout::old_held_dir().join(&crate::names::LocalName(op.id.0.to_string().into_bytes()));\n            if let Err(e) = self.outside(env)?.fs.rename_noreplace(&temp, &kept) {")],
    ),
    "base-at-current-place": (
        "a new file's base after its upload is the local row's present place, not the place sent"
        " (the kill stage's lost file, fixed in core-fix 8fabad3: a rename between plan and step undone)",
        # Met by races/rename-before-finish-answer-lost (the finish's
        # answer lost after a rename, so the repeated finish sees the
        # local row at its new place) and by a `then-scan` race of the
        # families (the rename scanned before the finish), which REQUIRED
        # holds it to. The
        # undone rename converges; the world's rule that a person's move
        # is not undone (run.rs `undone_moves`, I8) sees it, and the
        # scenario's `expect` lines (docs/sim-findings.md, N35).
        # Never `expect` (review 2026-12-01 P6): an expect line alone never
        # satisfies a mutant (AGENTS.md).
        ["I8", "I7"],
        [(EXEC, "            (_, OpKind::UploadNew) => match &op.target_name {\n                Some(n) if op.target_parent.is_some() => (op.target_parent, to_nfc(n)),\n                _ => return fail(Fail::replan()),\n            },",
                "            (_, OpKind::UploadNew) => match l {\n                Some(l) => (l.parent, to_nfc(l.name.as_str().unwrap_or_default())),\n                None => return fail(Fail::replan()),\n            },")],
    ),
    "not-durable-before-outside": (
        "the engine calls the disk and Hearth with its batches not yet durable (the durability boundary gone): a power cut takes back the record of acts the outside has seen",
        # The simulator's power cut loses a suffix of the unsynced batches
        # since sim-fix 1306f0b (`SimStore::power_cut`), and the boundary
        # is judged at every call since 802008a (`BoundaryWatch`, I11).
        ["I11", "I1", "I2", "I3", "I5"],
        [NOT_DURABLE],
    ),
    "not-durable-witness-off": (
        "as not-durable-before-outside, with the core's witness silenced: only the world's own judge of the boundary"
        " (crates/sim/src/boundary.rs) and the judges after the power cuts can see it (review 2026-12-01 P3, P4)",
        # Caught by the world's I11 alone: the witness's verdict is the
        # engine's judge (I11[Engine]), silenced here.
        ["I11"],
        [NOT_DURABLE,
         ("crates/sim/src/store.rs", ".is_none_or(|w| w.allows_disk(call, key));", ".is_none_or(|_| true);"),
         ("crates/sim/src/store.rs", ".is_none_or(|w| w.allows_hearth(call));", ".is_none_or(|_| true);")],
    ),
    "transfer-ahead-of-everything": (
        "a file's transfer goes ahead of every pending batch, its footprint and the wide batches ignored (the grouping of core-fix 8be9cba without its condition)",
        ["I11", "I1", "I2", "I3", "I5"],
        [("crates/core/src/engine/durable.rs",
          "        if d.pending_wide || d.pending_nodes.contains(&op.node) {",
          "        if false && (d.pending_wide || d.pending_nodes.contains(&op.node)) {"),
         ("crates/core/src/engine/durable.rs",
          "        Ok(d.footprint.as_ref().is_some_and(|f| {\n            d.pending_nodes.is_disjoint(&f.nodes) && d.pending_places.is_disjoint(&f.places)\n        }))",
          "        Ok(d.footprint.is_some() || d.footprint.is_none())")],
    ),
    "transfer-ignores-places": (
        "a file's transfer goes ahead of a pending batch that gave or took a place the step names (rule 2's place check gone; its nodes still checked)",
        # No engine test reaches the place check (the lead, 2026-11-29).
        # Met by a power cut at the upload's finish after a restart
        # (REQUIRED, world/power-cut-at-request/request-22), and by
        # world/a-file-replaced-on-the-web-while-edited-under-another-case
        # (quick seed 111, shrunk on the mutant; seed 27 no longer meets it):
        # the row at the place is the planner's wait of Hearth's item there,
        # which the core's witness counts and the world's judge does not
        # (its recovery does not read a wait), so the catch is the
        # witness's, I11[Engine] (review 2026-12-01 P6).
        ["I11", "I1", "I2", "I3", "I5"],
        [("crates/core/src/engine/durable.rs",
          "            d.pending_nodes.is_disjoint(&f.nodes) && d.pending_places.is_disjoint(&f.places)",
          "            d.pending_nodes.is_disjoint(&f.nodes)")],
    ),
    "r-e2ee-held-below-the-top": (
        "a folder refused e2ee_required stays held after the person moves it below the top of home (the review's"
        " mutant, 2026-12-01 P5: the condition on its place taken out)",
        ["I8", "I10"],
        [("crates/core/src/plan/mod.rs",
          "        if self.problems.get(&rec.node) == Some(&ProblemKind::E2eeRequired)\n            && place.parent == Some(self.root)\n        {",
          "        if self.problems.get(&rec.node) == Some(&ProblemKind::E2eeRequired) {")],
    ),
    "r-locked-listed-as-e2ee": (
        "a 423 locked is listed e2ee_required, so never retried (the review's mutant, 2026-12-01 P5)",
        ["I8", "I10"],
        [("crates/core/src/failure.rs",
          "            Failure::WaitForChange(ProblemKind::Locked, who)",
          "            Failure::WaitForChange(ProblemKind::E2eeRequired, who)")],
    ),
    "transient-base": (
        "every answered move of a swap of names is recorded as the member's base, the step aside to the transient name included (R53 point 3)",
        ["R53"],
        [(SWAP, "        if m.step == SwapStep::Make {\n            // A folder made is the person's",
                "        if m.step == SwapStep::Make || m.step == SwapStep::Move {\n            // A folder made is the person's")],
    ),
    "mount-root-missing-made-again": (
        "a mount's folder the person removed on the device is made again (the ruling of 2026-12-02 on a deleted mount folder, point 1; the delta review of 2026-12-04, N4)",
        ["I10"],
        [(PLAN, "            (None, Some(_), Some(_)) => Ok(Decision::Problem(\n                ProblemKind::MountRootMissing,\n                \"the folder of this mount is missing on disk; nothing is changed\".into(),\n            )),",
                "            (None, Some(_), Some(_)) => self.mkdir_local(rec),"),
         (PLAN, "            return Ok(if n == mount.root_node {\n                Decision::Problem(\n                    ProblemKind::MountRootMissing,\n                    \"the folder of this mount is missing on disk; nothing is changed\".into(),\n                )\n            } else {",
                "            return Ok(if n == mount.root_node {\n                self.mkdir_local(&rec)?\n            } else {")],
    ),
    "mount-root-missing-unlisted": (
        "a mount whose folder the person removed on the device is left as it is and not listed (the same ruling, the listing's half)",
        ["I10"],
        [(PLAN, "            (None, Some(_), Some(_)) => Ok(Decision::Problem(\n                ProblemKind::MountRootMissing,\n                \"the folder of this mount is missing on disk; nothing is changed\".into(),\n            )),",
                "            (None, Some(_), Some(_)) => Ok(Decision::Clean),"),
         (PLAN, "            return Ok(if n == mount.root_node {\n                Decision::Problem(\n                    ProblemKind::MountRootMissing,\n                    \"the folder of this mount is missing on disk; nothing is changed\".into(),\n                )\n            } else {",
                "            return Ok(if n == mount.root_node {\n                Decision::Clean\n            } else {")],
    ),
    "pause-names-every-count": (
        "a mass-change pause names every count the device holds, also one under the thresholds, and its approval restarts it (R1W, MR2; the delta review of 2026-12-04, B3)",
        ["pause"],
        [(PLAN_PASS, "                asked: Vec::new(),\n            });\n        }\n        let asked = items",
                     "                asked: Vec::new(),\n            });\n        }\n"
                     "        for (key, r) in &stored {\n"
                     "            if !ended.contains(key)\n"
                     "                && r.count > 0\n"
                     "                && !items.iter().any(|i| i.mount == r.mount && i.side == r.side)\n"
                     "            {\n"
                     "                items.push(MassChangeItem {\n"
                     "                    mount: r.mount.clone(),\n"
                     "                    side: r.side,\n"
                     "                    count: r.count,\n"
                     "                    total: r.total.unwrap_or(r.count * 4),\n"
                     "                    examples: r.examples.clone(),\n"
                     "                });\n"
                     "                if !rows.iter().any(|x| x.mount == r.mount && x.side == r.side) {\n"
                     "                    rows.push(r.clone());\n"
                     "                }\n"
                     "            }\n"
                     "        }\n"
                     "        let asked = items")],
    ),
    "clash-parked-as-a-pair": (
        "of two items at one name each is listed name_clash for the other, the holder too, and neither syncs (plan 3.8, R42; the lead's rule on quick 20556; the review of 2026-12-04, F5)",
        ["I10"],
        [(PLAN, "        if self.cannot_sync(o, rec.node) {\n            // Its holder cannot move (it is listed): this one cannot either.\n            return Ok(self.clash(\n                rec.node,\n                o,\n                format!(",
                "        if true {\n            // Its holder cannot move (it is listed): this one cannot either.\n            return Ok(self.clash(\n                rec.node,\n                o,\n                format!("),
         (PLAN, "            if self\n                .problems\n                .get(&o)\n                .is_some_and(|k| !k.retried_by_slow_timer())\n                && self.cannot_sync(o, rec.node)\n            {\n                return Ok(self.clash(",
                "            if true {\n                return Ok(self.clash(")],
    ),
    "pause-names-raised": (
        "as pause-names-every-count, with the named count raised to just over the thresholds (51 of 51): an engine whose stored count is wrong, which only the world's own count refuses (the review of 2026-12-04, F2)",
        ["pause"],
        [(PLAN_PASS, "                asked: Vec::new(),\n            });\n        }\n        let asked = items",
                     "                asked: Vec::new(),\n            });\n        }\n"
                     "        for (key, r) in &stored {\n"
                     "            if !ended.contains(key)\n"
                     "                && r.count > 0\n"
                     "                && !items.iter().any(|i| i.mount == r.mount && i.side == r.side)\n"
                     "            {\n"
                     "                items.push(MassChangeItem {\n"
                     "                    mount: r.mount.clone(),\n"
                     "                    side: r.side,\n"
                     "                    count: r.count.max(51),\n"
                     "                    total: r.count.max(51),\n"
                     "                    examples: r.examples.clone(),\n"
                     "                });\n"
                     "                if !rows.iter().any(|x| x.mount == r.mount && x.side == r.side) {\n"
                     "                    rows.push(r.clone());\n"
                     "                }\n"
                     "            }\n"
                     "        }\n"
                     "        let asked = items")],
    ),
    "no-mounts-read-after-403": (
        "a write refused 403 for rights the device holds does not have the mounts read again: the item stays listed read_only with the rights back (docs/decisions.md 2026-12-05; the world's read_only rule for the final set)",
        ["I10"],
        [(EXEC, "        if f.no_permission\n            && self.held_rights_allow(&op)?",
                "        if f.no_permission\n            && false\n            && self.held_rights_allow(&op)?")],
    ),
    "birth-time-ignored": (
        "a folder made again under a reused number is taken for the known one also where both readings carry a birth time: the number alone decides on every volume (the world's I3 excuses that only on a volume without birth times)",
        ["I3"],
        [(SCAN, "pub(super) fn same_birth(known: i64, found: i64) -> bool {\n    found <= known\n}",
                "pub(super) fn same_birth(known: i64, found: i64) -> bool {\n    let _ = (known, found);\n    true\n}")],
    ),
    # Area (a) of the review of the model (2026-12-05): on a volume without
    # birth times the world accepts either reading of a mount's folder made
    # again under its number, so these are held by their scenes' expect
    # lines, the written limits (docs/core-design.md, "A folder's identity").
    "nb-old-name-not-known": (
        "limit 2 gone: a share's folder made again holding a file under a name the share had is not read as the known folder",
        ["expect"],
        [(SCAN, "if is_known_child(&known, &x.meta) || has_known_name(&known, x, &self.cfg.volume) {",
                "if is_known_child(&known, &x.meta) {")],
    ),
    "nb-empty-share-not-known": (
        "limit 5 gone: a share synced empty, its folder made again with files, is not read as the share's folder",
        ["expect"],
        [(SCAN, "        if known.is_empty() {\n            return Ok(true);\n        }",
                "        if known.is_empty() {\n            return Ok(false);\n        }")],
    ),
    "nb-leftover-not-known": (
        "limit 4 gone: a folder that is no synced mount's (a left share's leftover among them) made again under its number is never the known one",
        ["expect"],
        [(SCAN, "        if !self.is_synced_mount_folder(l.node)? {\n            return Ok(true);\n        }",
                "        if !self.is_synced_mount_folder(l.node)? {\n            return Ok(false);\n        }")],
    ),
    "d-remade-by-number": (
        "area (d): on a volume with birth times a left share's leftover deleted and made again is taken for the leftover by its reused number",
        ["expect", "I3"],
        [(SCAN, "pub(super) fn same_birth(known: i64, found: i64) -> bool {\n    found <= known\n}",
                "pub(super) fn same_birth(known: i64, found: i64) -> bool {\n    let _ = (known, found);\n    true\n}")],
    ),
}

# Scenarios that must be among a mutant's catches as meant (by one of its
# guarantees, from the world's or the engine's judge): the one written to
# meet that defect at its narrowest point. A mutant caught as meant
# elsewhere but not so by its scenario means the scenario stopped meeting
# it, or meets it by another judge only.
REQUIRED = {
    "nb-old-name-not-known": ["outside-check/nb-a-shares-folder-made-again-with-an-old-name-reads-as-known"],
    "nb-empty-share-not-known": ["outside-check/nb-a-share-synced-empty-made-again-with-files-sends-them"],
    "nb-leftover-not-known": ["outside-check/nb-a-left-shares-leftover-made-again-with-an-old-name"],
    "d-remade-by-number": ["outside-check/d-a-left-shares-leftover-made-again-goes-into-home"],
    # The lead's rule for the final set (2026-12-05): an edit refused in
    # flight while the share was read-only for a moment.
    "no-mounts-read-after-403": ["races/rights-edit-6-back"],
    # The share's folder made again with a file of the person's before
    # the engine's move of it, on ext4 (birth times): nothing of the
    # person's goes into the share. (The scene made again empty ends as on
    # the unmutated engine: the mutation check on 596fb20.)
    "birth-time-ignored": ["races/local-move-mount-remake-full"],
    # The kill stage's class (docs/sim-findings.md, N35): met by a lost
    # finish answer after a rename, and, as the kill stage met it with
    # nothing lost on the way, by a plain race whose change the engine has
    # scanned before the raced step runs (the families'
    # `races/<upload|download>-<kind>-<n>-then-scan`, any one of them).
    # R53: the scenario of the plan's swap-two-folders test.
    "transient-base": ["rulings/r53-swap-two-folders"],
    # The delta review of 2026-12-04, B3: its scene, where a count under
    # the thresholds stands in another mount when a pause is due.
    "pause-names-every-count": ["rulings/r1-a-pause-names-only-what-crossed"],
    # The reviewer's scene: the share's count confirmed once, then named
    # again under the thresholds beside home's crossing.
    # The person puts a file at the name Hearth's rename is arriving at: two
    # items at one name, which the mutant lists for each other.
    "clash-parked-as-a-pair": ["races/place-rename-file"],
    "pause-names-raised": ["rulings/r1-a-confirmed-window-is-not-named-again-under-the-thresholds"],
    # The ruling's own scenario: the person deletes a share's folder.
    "mount-root-missing-made-again": ["rulings/mount-root-missing-a-deleted-shares-folder-is-never-sent"],
    "mount-root-missing-unlisted": ["rulings/mount-root-missing-a-deleted-shares-folder-is-never-sent"],
    "base-at-current-place": [
        "races/rename-before-finish-answer-lost",
        re.compile(r"races/(upload|download)-[a-z]+-\d+-then-scan"),
    ],
    # The scanner's path for a root that goes inside a step, after the
    # step's own check of it and the check of its marker and volume (the
    # lead, after the runs on 7b2a348 and 3bf969e): the world's I6 sees the
    # engine take everything for gone at that step.
    "missing-root-as-empty": ["world/root-vanishes-during-a-scan"],
    # The root check that says a replaced root is ours: met at a watcher
    # overflow's scan and, independently, at the start after a reboot
    # (review 2026-12-01 P6: two catchers).
    "no-root-guard": ["nextcloud/guards/root-replaced", "world/root-replaced-found-at-a-reboot"],
    # I2's compare under the temporary name (R52): an edit written into
    # the file right after its move there (the lead, the same day); the
    # world's I1 sees the edit lost within the step (`written_meanwhile`).
    "local-delete-unchecked": ["races/edit-after-the-move-to-the-temporary-name"],
    # Two independent catchers: a power cut at a repeated finish whose
    # place the feed's row took meanwhile, and an edit uploaded through
    # another spelling on a FAT device while the web replaces the file
    # (quick seed 111, shrunk on the mutant). Both by the core's witness.
    "transfer-ignores-places": [
        "world/power-cut-at-request/request-22",
        "world/a-file-replaced-on-the-web-while-edited-under-another-case",
    ],
    # Review 2026-12-01 P5 and P6: the reviewer's probes, now in the corpus.
    "r-e2ee-held-below-the-top": [
        "world/e2ee-required/a-refused-folder-moved-below-the-top-syncs",
        "world/e2ee-required/a-refused-folder-moved-into-a-share-syncs",
    ],
    "r-locked-listed-as-e2ee": ["world/e2ee-required/e2ee-listing-on-a-locked-top-file"],
    # P4: the boundary taken away with the witness silent is seen by the
    # world's own judge in the database-cut family.
    "not-durable-witness-off": [re.compile(r"world/db-cut/after-commit-\d+")],
}


def missed_requirements(name, caught_by):
    """The requirements of REQUIRED[name] that no catching scenario meets:
    a name must be among `caught_by`; a pattern must match one of them."""
    missed = []
    for need in REQUIRED.get(name, []):
        if isinstance(need, str):
            if need not in caught_by:
                missed.append(need)
        elif not any(need.fullmatch(n) for n in caught_by):
            missed.append("one of " + need.pattern)
    return missed


def copy_of_head(work):
    """A scratch copy of the committed tree at the run's commit (`RUN_COMMIT`,
    resolved once at the start: a commit made while the run goes on, with
    scenarios the baseline never ran, once made every later mutant fail to
    run against it), every file stamped now.

    `git archive` gives the files the commit's time, older than the build
    of the copy before it in the shared target directory; cargo then took
    that build (a mutant's) as up to date, and the baseline ran a mutated
    engine (the R53 family failed there by transient-base). Stamping every
    file makes each copy build from its own sources."""
    shutil.rmtree(work, ignore_errors=True)
    os.makedirs(work)
    subprocess.run(f"git -C {ROOT} archive {RUN_COMMIT} | tar -x -m -C {work}", shell=True, check=True)


def hunt(work, count, *args):
    """Runs `hearth-sim hunt` in a copy; returns (stdout, stderr)."""
    env = dict(os.environ, HS_TARGET=os.environ.get("MUTANT_TARGET", "hearth-sync-target-mutants"))
    cargo = [w.replace("{copy}", work) for w in CARGO.split()]
    out = subprocess.run(
        [*cargo, "run", "-q", "--release", "-p", "hearth-sync-sim",
         "--features", "model", "--locked", "--", "hunt", "--model", "--count", count, *args],
        capture_output=True, text=True, env=env, cwd=work)
    # The exit status goes with stderr: a run the container's memory cap
    # killed (137) prints nothing else, and FAILED TO RUN must say why.
    return out.stdout, out.stderr + f"\n(exit status {out.returncode})"


def guarantees(outcome):
    """The (guarantee id, judge) pairs in an outcome's text:
    `I2[World]+I1 no ...[Model] @"p"` gives {("I2", "World"), ("I1", "Model")}."""
    kinds = outcome.split(" @")[0]
    if kinds == "pass":
        return set()
    out = set()
    for k in kinds.split("+"):
        judge = k[k.rfind("[") + 1:k.rfind("]")] if "[" in k else ""
        out.add((k.split("[")[0].split(" ")[0], judge))
    return out


def verdict(stdout, meant):
    """(verdict, the CAUGHT BY lines) from a hunt's output."""
    caught = [l for l in stdout.splitlines() if l.startswith("CAUGHT BY ")]
    if not caught:
        if any(l.startswith("NOT CAUGHT") for l in stdout.splitlines()):
            return "NOT CAUGHT", []
        return "FAILED TO RUN", []
    # The review's N23: a catch by the model alone is not the simulator's
    # own judges seeing the defect, and is told apart.
    as_meant, by_model = [], []
    for l in caught:
        was, now = l.split(": baseline ", 1)[1].split("; now ", 1)
        gained = {g for g, judge in guarantees(now) - guarantees(was) if g in meant}
        judges = {judge for g, judge in guarantees(now) - guarantees(was) if g in meant}
        if gained and judges - {"Model"}:
            as_meant.append(l)
        elif gained:
            by_model.append(l)
    if as_meant:
        return "CAUGHT AS MEANT", as_meant
    if by_model:
        return "CAUGHT AS MEANT BY THE MODEL ONLY", by_model
    return "CAUGHT OTHERWISE", caught


def option(args, name):
    """Takes `name VALUE` out of `args`; returns VALUE, or None when absent."""
    if name not in args:
        return None
    i = args.index(name)
    if i + 1 >= len(args):
        sys.exit(f"{name} needs a file")
    value = args[i + 1]
    del args[i:i + 2]
    return value


def main():
    args = sys.argv[1:]
    if args == ["--list"]:
        print(json.dumps(list(MUTANTS)))
        return
    baseline_to = option(args, "--baseline-to")
    baseline_from = option(args, "--baseline-from")
    if baseline_to and (baseline_from or args):
        sys.exit("--baseline-to runs the baseline only: no mutant, no --baseline-from")
    if baseline_from and not args:
        sys.exit("--baseline-from needs the mutants to run, by name")
    names = args or list(MUTANTS)
    print(f"the mutation check on {RUN_COMMIT[:7]}", flush=True)
    unknown = [n for n in names if n not in MUTANTS]
    if unknown:
        sys.exit(f"no such mutant: {unknown}; there are {list(MUTANTS)}")
    count = os.environ.get("MUTANT_SEEDS", "100")
    base = os.path.join(ROOT, "target", "mutants")
    os.makedirs(base, exist_ok=True)
    # This run's own copy of the baseline: runs side by side share the folder.
    kept = os.path.join(base, f"baseline-{os.getpid()}.txt")
    results = []
    ok = True
    if baseline_from:
        # Read where it is and left there: several runs may share it. Only
        # a baseline of this very commit says what the unmutated engine
        # does here.
        text = open(baseline_from).read()
        head, _, rows = text.partition("\n")
        if head != KEPT_HEAD + RUN_COMMIT:
            sys.exit(f"{baseline_from} is no baseline of {RUN_COMMIT}: its first line is {head!r}")
        with open(kept, "w") as f:
            f.write(rows)
    else:
        # The baseline: the same scenarios on the unmutated tree.
        clean = os.path.join(base, "baseline", "tree")
        copy_of_head(clean)
        # Written to the run's standard output and read from there: one
        # line per scenario, its name, a tab, its outcome; then the line
        # that says how many there are, which shows the run finished.
        stdout, stderr = hunt(clean, count, "--write-baseline", "/dev/stdout")
        rows = [l for l in stdout.splitlines() if "\t" in l]
        said = [l for l in stdout.splitlines() if l.startswith("BASELINE ")]
        if len(said) != 1 or said[0].split()[1] != str(len(rows)):
            sys.exit("the baseline run failed:\n" + stdout[-2000:] + stderr[-2000:])
        print(said[0], flush=True)
        with open(kept, "w") as f:
            f.write("".join(r + "\n" for r in rows))
        shutil.copy(kept, os.path.join(clean, BASELINE))
        # The unmutated engine against its own baseline: it must not be
        # caught.
        stdout, stderr = hunt(clean, count, "--baseline", BASELINE)
        unmutated, lines = verdict(stdout, [])
        shutil.rmtree(os.path.dirname(clean), ignore_errors=True)
        results.append(f"the unmutated engine: {unmutated}" + "".join("\n    " + l for l in lines[:5]))
        if unmutated == "FAILED TO RUN":
            results[-1] += "\n" + stdout[-1500:] + stderr[-1500:]
        print(results[-1], flush=True)
        ok = unmutated == "NOT CAUGHT"
        if baseline_to:
            # Kept only when it is one: a baseline the unmutated engine
            # does not repeat is no baseline.
            if ok:
                with open(baseline_to, "w") as f:
                    f.write(KEPT_HEAD + RUN_COMMIT + "\n" + open(kept).read())
            os.remove(kept)
            sys.exit(0 if ok else 1)
    for name in names:
        what, meant, patches = MUTANTS[name]
        work = os.path.join(base, name, "tree")
        copy_of_head(work)
        for f, old, new in patches:
            p = os.path.join(work, f)
            s = open(p).read()
            n = s.count(old)
            if n != 1:
                sys.exit(f"{name}: the patch for {f} matches {n} times; update the mutant")
            open(p, "w").write(s.replace(old, new))
        shutil.copy(kept, os.path.join(work, BASELINE))
        stdout, stderr = hunt(work, count, "--baseline", BASELINE)
        v, lines = verdict(stdout, meant)
        # A required scenario counts only where it is caught as meant: by
        # one of the mutant's guarantees, from a judge that is not the
        # model's alone (the lead, after the run on 3bf969e: an `expect`
        # line is not the judge the scenario was written for).
        caught_by = {l.split(": baseline ", 1)[0][len("CAUGHT BY "):]
                     for l in lines} if v == "CAUGHT AS MEANT" else set()
        missed = missed_requirements(name, caught_by)
        if missed and v != "FAILED TO RUN":
            v = "MISSED ITS SCENARIO " + ", ".join(missed)
        ok = ok and v == "CAUGHT AS MEANT"
        shown = "".join("\n    " + l for l in lines[:5])
        if v == "FAILED TO RUN":
            shown = "\n" + stdout[-1500:] + stderr[-1500:]
        more = f"\n    ({len(lines) - 5} more)" if len(lines) > 5 else ""
        results.append(f"{name}: {what}\n  meant to be caught by: {', '.join(meant)}\n  {v}{shown}{more}")
        print(results[-1], flush=True)
        shutil.rmtree(os.path.dirname(work), ignore_errors=True)
    os.remove(kept)
    print("\n".join(["", "SUMMARY"] + results))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
