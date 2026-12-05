#!/usr/bin/env python3
"""Fork A's mutants of the readings at 0edef9f. Usage: mutants.py <tree> <name>...
Each: one exact replacement in <tree>, the tests run on syncrun, the file put back."""
import subprocess, sys, pathlib
R = "crates/model/src/readings.rs"
MUTANTS = {
    "reading-of-any-folder-kind-at-the-end": (R, "    if !finish.tree.get(folder).is_some_and(Kind::is_folder) {\n        return None;\n    }\n", ""),
    "reading-crossing-allowed": (R, "        if (crossing && !copied_in)\n            || matches!(act, Act::Retype { path, .. } if nfc_path(path) == folder)\n        {", "        if { let _ = (crossing, copied_in); false } {"),
    "reading-crossing-only-allowed": (R, "        if (crossing && !copied_in)\n            || matches!", "        if (crossing && !copied_in && false)\n            || matches!"),
    "limit-any-names": (R, "        let limit = held.is_empty()\n            || mount.known.is_empty()\n            || held.iter().any(|h| mount.known.contains(h));", "        let limit = { let _ = &held; true };"),
    "limit-1-off": (R, "        let limit = held.is_empty()\n            || mount.known", "        let limit = false\n            || mount.known"),
    "limit-5-off": (R, "            || mount.known.is_empty()\n            || held.iter()", "            || false\n            || held.iter()"),
    "limit-2-off": (R, "            || held.iter().any(|h| mount.known.contains(h));", "            || false;"),
    "earlier-places-off": (R, "        places.extend(earlier);", "        let _ = earlier;"),
    "earlier-places-any-id": (R, ".filter(|(p, other)| other.id == m.id && !p.is_empty())", ".filter(|(p, other)| { let _ = other; !p.is_empty() })"),
    "known-child-at-look-off": (R, "        if !(was_folder && empty_now)\n            || known_child_inside_at_the_look(trace, device, first, end, i)\n", "        if !(was_folder && empty_now)\n            || false\n"),
    "inversion-not-empty": (R, "        if !(was_folder && empty_now)\n", "        if !(was_folder && { let _ = empty_now; true })\n"),
    "follow-ignores-deletes": (R, "            Act::Delete { path } | Act::Retype { path, .. } => {\n                if is_within(p, &nfc_path(path)) {", "            Act::Delete { path } | Act::Retype { path, .. } => {\n                if false && is_within(p, &nfc_path(path)) {"),
    "departed-leftover-no-known": (R, "            let known = below(&d.tree, &disk);", "            let known = { let _ = below(&d.tree, &disk); BTreeSet::new() };"),
}
def main():
    tree = pathlib.Path(sys.argv[1]); names = sys.argv[2:]
    logs = pathlib.Path(__file__).parent / "logs"; logs.mkdir(exist_ok=True)
    for name in names:
        f, old, new = MUTANTS[name]
        p = tree / f; text = p.read_text()
        assert text.count(old) == 1, (name, text.count(old))
        p.write_text(text.replace(old, new))
        try:
            cmd = ["env", "bench_KEEP=review-model9-a", "syncrun", "cargo-bench", str(tree), "bench_FIRST=1",
                   "cargo", "test", "-p", "hearth-sync-model", "--locked", "--test", "regressions", "--test", "review9",
                   "--test", "review10_readings", "--no-fail-fast", "--", "--nocapture", "--test-threads", "8"]
            with open(logs / f"mut-{name}.log", "w") as log:
                log.write(" ".join(cmd) + f"   # mutant {name}: {f}: {old!r} -> {new!r}\n"); log.flush()
                rc = subprocess.call(cmd, stdout=log, stderr=subprocess.STDOUT)
            print(name, rc, flush=True)
        finally:
            p.write_text(text)
main()
