#!/usr/bin/env python3
"""tools/mutants.py [NAME...] - the mutation check of the whole apparatus.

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

Every replacement must match exactly once, so a mutant that no longer
applies (the engine changed) fails loudly instead of testing nothing.

Run through ci/cargo.sh (loadwait, 4 CPUs, core dumps off). Copies live
in target/mutants/ (ignored) and are removed afterwards. The build
volume is MUTANT_TARGET (default hearth-sync-target-mutants).
"""
import os, shutil, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EXEC = "crates/core/src/engine/exec.rs"
SCAN = "crates/core/src/engine/scan.rs"

# name: (what the defect is, the guarantee meant to catch it, [(file, old, new)])
MUTANTS = {
    "skip-download-hash": (
        "a download is put in place without comparing its SHA-256 with Hearth's",
        "I5 / I4",
        [(EXEC, "if let Some(want) = r.hash\n                    && want != got",
                "if let Some(want) = r.hash\n                    && false\n                    && want != got")],
    ),
    "drop-conflict-copy": (
        "a replaced local file that differs from the base is held, not kept as a conflict copy",
        "I2 (model), I9",
        [(EXEC, "let aside = if synced_old || old_hash == new_hash {",
                "let aside = if true || synced_old || old_hash == new_hash {")],
    ),
    "missing-root-as-empty": (
        "a sync root that cannot be listed is read as a folder whose contents were deleted",
        "I6",
        [(SCAN, "Err(FsError::RootUnavailable | FsError::NotFound | FsError::NotAFolder) => {\n                self.pause = Some(PauseReason::RootUnavailable);\n                return Ok(());",
                "Err(FsError::RootUnavailable | FsError::NotFound | FsError::NotAFolder) => {\n                self.mark_missing(dir)?;\n                return Ok(());")],
    ),
    "ignore-precondition": (
        "a 412 on an upload is taken as success whatever Hearth holds",
        "I1 / I2 / I8",
        [(EXEC, "if let Some(entry) = e.entry()\n                    && entry.hash == Some(expect)\n                    && entry.kind == Kind::File",
                "if let Some(entry) = e.entry()\n                    && entry.kind == Kind::File"),
         (EXEC, "if entry.hash != Some(expect) {\n            return fail(Fail::replan());\n        }\n        let mut b = Vec::new();\n        if !self.remote_answer_writes",
                "let mut b = Vec::new();\n        if !self.remote_answer_writes")],
    ),
    "no-fsync-before-swap": (
        "a download is renamed into place without flushing its bytes first",
        "I4 (with power cuts)",
        [(EXEC, "if let Err(e) = env.fs.sync_file(&temp) {\n                    return fail(Fail::fs(&e));\n                }\n",
                "")],
    ),
    "skip-upload-rehash": (
        "an upload does not compare the bytes it read with the hash taken at rest",
        "I5 (defence in depth: Hearth's own hash check also refuses)",
        [(EXEC, "if Hash::of(&body) != expect {", "if false && Hash::of(&body) != expect {")],
    ),
    "folder-delete-ignores-412": (
        "a folder delete refused because something below changed is taken as done",
        "I8 / I1",
        [(EXEC, "// Something below changed since the cursor: child by child.\n                self.split_deletes.insert(op.node);\n                return fail(Fail::remote(&e));",
                "// MUTANT: taken as done.")],
    ),
}

def copy_of_head(work):
    """A scratch copy of the committed tree only."""
    shutil.rmtree(work, ignore_errors=True)
    os.makedirs(work)
    subprocess.run(f"git -C {ROOT} archive HEAD | tar -x -C {work}", shell=True, check=True)


def hunt(work, count, *args):
    """Runs `hearth-sim hunt` in a copy; returns (stdout, stderr)."""
    env = dict(os.environ, HS_TARGET=os.environ.get("MUTANT_TARGET", "hearth-sync-target-mutants"))
    out = subprocess.run(
        [os.path.join(work, "ci", "cargo.sh"), "run", "-q", "--release", "-p", "hearth-sync-sim",
         "--features", "model", "--", "hunt", "--model", "--count", count, *args],
        capture_output=True, text=True, env=env)
    return out.stdout, out.stderr


def main():
    names = sys.argv[1:] or list(MUTANTS)
    unknown = [n for n in names if n not in MUTANTS]
    if unknown:
        sys.exit(f"no such mutant: {unknown}; there are {list(MUTANTS)}")
    count = os.environ.get("MUTANT_SEEDS", "100")
    base = os.path.join(ROOT, "target", "mutants")
    os.makedirs(base, exist_ok=True)
    # The baseline: the same scenarios on the unmutated tree.
    clean = os.path.join(base, "baseline")
    copy_of_head(clean)
    stdout, stderr = hunt(clean, count, "--write-baseline", "/src/baseline.txt")
    baseline = os.path.join(clean, "baseline.txt")
    if not os.path.exists(baseline):
        sys.exit("the baseline run failed:\n" + stdout[-2000:] + stderr[-2000:])
    print(stdout.strip(), flush=True)
    kept = os.path.join(base, "baseline.txt")
    shutil.copy(baseline, kept)
    shutil.rmtree(clean, ignore_errors=True)
    results = []
    for name in names:
        what, meant, patches = MUTANTS[name]
        work = os.path.join(base, name)
        copy_of_head(work)
        for f, old, new in patches:
            p = os.path.join(work, f)
            s = open(p).read()
            n = s.count(old)
            if n != 1:
                sys.exit(f"{name}: the patch for {f} matches {n} times; update the mutant")
            open(p, "w").write(s.replace(old, new))
        shutil.copy(kept, os.path.join(work, "baseline.txt"))
        stdout, stderr = hunt(work, count, "--baseline", "/src/baseline.txt")
        lines = [l for l in stdout.splitlines() if l.startswith(("CAUGHT", "NOT CAUGHT"))]
        verdict = "\n    ".join(lines) or ("build or run failed:\n" + stderr[-2000:])
        results.append(f"{name}: {what}\n  meant to be caught by: {meant}\n    {verdict}")
        print(results[-1], flush=True)
        shutil.rmtree(work, ignore_errors=True)
    os.remove(kept)
    print("\n".join(["", "SUMMARY"] + results))


if __name__ == "__main__":
    main()
