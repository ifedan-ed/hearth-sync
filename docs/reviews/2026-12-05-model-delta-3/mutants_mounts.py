#!/usr/bin/env python3
"""Fork C's mutants of the rules new in 3523fd6..0edef9f.
Usage: mutants.py <name>...  Each: a scratch copy of the tree at 0edef9f
(.work/mut/tree-<name>), one exact replacement (must match once), the
regressions and review9 suites run on syncrun, log in .work/logs/mut-<name>.log."""
import subprocess, sys, pathlib, shutil
ROOT = pathlib.Path("../hearth-sync-wt/review-model9-c")
C = "crates/model/src/check.rs"; L = "crates/model/src/listing.rs"; N = "crates/model/src/name.rs"
M = {
 "known-arm-off": (C, "let Some(end) = row.filter(|end| end.as_str() != mount).or(known) else {",
                   "let Some(end) = row.filter(|end| end.as_str() != mount).or({ let _ = known; None }) else {"),
 "known-any-place": (C, ".find(|p| p != mount && held.tree.get(p).is_some_and(Kind::is_folder))", ".find(|p| p != mount)"),
 "move-earlier-places-dropped": (C, ".any(|p| p != &nfc_path(&q) && *p == nfc_path(row))", ".any(|p| { let _ = (p, row); true })"),
 "no-strip-in-conflict-name": (N, "        &without_conflict_markers(original),\n        \"conflict\",", "        original,\n        \"conflict\","),
 "no-strip-in-copy-of": (N, "    let original = without_conflict_markers(original);\n    let (stem, ext) = split_extension(&original);", "    let (stem, ext) = split_extension(original);"),
 "i9-person-names-every-rename": (C, "} if nfc(base_name(from)) != nfc(base_name(to)) => {", "} if { let _ = from; true } => {"),
 "copys-name-came-down-dropped": (C, "    if !(came_down || made_anew) {\n        return false;\n    }", "    let _ = (came_down, made_anew);"),
 "copys-name-held-entry-dropped": (C, "    let Some((row, entry)) = held_entry else {\n        return false;\n    };", "    let Some((row, entry)) = held_entry.or_else(|| was.synced.ids.iter().next().map(|(p, id)| (p.clone(), *id))) else {\n        return false;\n    };"),
 "departed-removals-ignored": (L, "                    if !removed_since {\n                        self.departed_folders", "                    if { let _ = removed_since; true } {\n                        self.departed_folders"),
 "left-here-removals-ignored": (L, "            return (!removed_since).then_some(left);", "            return { let _ = removed_since; Some(left) };"),
 "kept-out-any-entry": (C, "if d.synced.path_of(*id).is_none() || !unheld(path) {", "if !unheld(path) {"),
 "in-use-named-end-off-check": (C, "                    .retain(|(d, at), (_, named)| !(d == device && (*at == end || *named == end)));", "                    .retain(|(d, at), (_, named)| { let _ = named; !(d == device && *at == end) });"),
 "in-use-named-end-off-listing": (L, "                    .retain(|(d, at), (_, named)| !(d == device && (*at == end || *named == end)));", "                    .retain(|(d, at), (_, named)| { let _ = named; !(d == device && *at == end) });"),
}
def one(name):
    f, old, new = M[name]
    tree = ROOT / ".work/mut" / f"tree-{name}"
    if tree.exists(): shutil.rmtree(tree)
    subprocess.run(["rsync", "-a", "--exclude", ".work", "--exclude", "target", "--exclude", ".git", f"{ROOT}/", f"{tree}/"], check=True)
    p = tree / f; s = p.read_text()
    assert s.count(old) == 1, (name, s.count(old))
    p.write_text(s.replace(old, new))
    cmd = f"env bench_KEEP=rm9c-{name} syncrun cargo-bench {tree} bench_FIRST=1 cargo test -p hearth-sync-model --locked --test regressions --test review9"
    log = ROOT / ".work/logs" / f"mut-{name}.log"
    with open(log, "w") as out:
        out.write(cmd + "\n"); out.flush()
        r = subprocess.run(cmd.split(), stdout=out, stderr=subprocess.STDOUT)
        out.write(f"exit {r.returncode}\n")
    subprocess.run(["syncrun", "cargo-bench-drop", f"rm9c-{name}"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    shutil.rmtree(tree)
if __name__ == "__main__":
    names = sys.argv[1:] or list(M)
    for n in names: one(n)
