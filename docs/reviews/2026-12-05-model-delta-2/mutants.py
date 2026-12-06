#!/usr/bin/env python3
"""The reviewer's own mutants of the rules new in 0ba826b..b7d62d4.

Usage: mutants.py <scratch tree> <job> <name>...   (no names: list them)
Each mutant is one exact replacement in a scratch copy of the crate; the
regressions suite is then run on the test machine, the log kept in
`logs/` of the folder it is run from, and the file put back.
"""
import subprocess, sys, pathlib

C = "crates/model/src/check.rs"
L = "crates/model/src/listing.rs"
R = "crates/model/src/readings.rs"
O = "crates/model/src/outcome.rs"

MUTANTS = {
    "readings-off": (C, ".any(|reading| check_exact(reading, cfg).is_empty());", ".any(|_reading| false);"),
    "move-confirmed-arm-off": (C, "(Some(RightsRefusal::Confirmed), Some(RightsRefusal::Confirmed)) => Some(", "(Some(RightsRefusal::Confirmed), Some(RightsRefusal::Confirmed)) if false => Some("),
    "move-unread-arm-off": (C, "(Some(RightsRefusal::Unread), Some(RightsRefusal::Unread)) => {", "(Some(RightsRefusal::Unread), Some(RightsRefusal::Unread)) if false => {"),
    "listing-403-copy-off": (C, "refused_unread(p)\n                || crate::name::parse_conflict_name(base_name(p)).is_some_and(|c| {", "refused_unread(p)\n                || false && crate::name::parse_conflict_name(base_name(p)).is_some_and(|c| {"),
    "quota-never-ends": (L, "if takes_room {\n                    self.quota_told.remove(&mount());", "if false && takes_room {\n                    self.quota_told.remove(&mount());"),
    "quota-ends-on-any-request": (L, "if takes_room {\n                    self.quota_told.remove(&mount());", "if true || takes_room {\n                    self.quota_told.remove(&mount());"),
    "own-move-any": (C, "row_in_the_mount(entry) || here(to).is_some_and(|q| held.tree.get(&q).is_some())", "{ let _ = (entry, to); true }"),
    "own-move-row-only": (C, "row_in_the_mount(entry) || here(to).is_some_and(|q| held.tree.get(&q).is_some())", "{ let _ = to; row_in_the_mount(entry) }"),
    "own-upload-no-hash": (C, "source(path).is_some_and(|q| held.tree.hash_at(&q) == Some(hash))", "(source(path).is_some() && { let _ = hash; true })"),
    "own-upload-entry-any": (C, "entry.is_some_and(|e| !row_in_the_mount(e) && in_the_mount_on_hearth(e))", "entry.is_some()"),
    "own-write-any": (C, "(Some(entry), _) => row_in_the_mount(entry) || in_the_mount_on_hearth(entry),", "(Some(_), _) => true,"),
    "i9-copy-of-copy-off": (C, "if name.matches(\" (conflict \").count() > 1\n", "if false && name.matches(\" (conflict \").count() > 1\n"),
    "i9-no-person-exception": (C, "&& !copied.is_some_and(|c| person_names.contains(&nfc(&c)))", "&& { let _ = &copied; true }"),
    "unread-off": (C, "let unread = places.iter().any(|q| unreadable(q));", "let unread = { let _ = unreadable; false };"),
    "in-use-any-entry": (L, "(the_files_own\n        && facts", "({ let _ = the_files_own; true }\n        && facts"),
    "lost-disk-forgotten": (O, "lost.keep_only(|p| unread.iter().any(|u| u == p) && row_less(p))", "{ let _ = (&unread, &row_less, &lost); false }"),
    "rights-held-never-renewed": (L, "self.held_rights\n                .insert((device.clone(), m.id.clone()), m.perms);", "let _ = m;"),
    "every-403-against-held-rights": (L, "if code == \"no_permission\"\n                    && self.held_rights_allow(device, &r.kind, &before.server) =>", "if code == \"no_permission\" =>"),
    "answer-never-confirms": (L, "if self.held_rights_allow(device, &kind, &after.server) {\n                self.rights_refusals", "if false && self.held_rights_allow(device, &kind, &after.server) {\n                self.rights_refusals"),
    "answer-always-confirms": (L, "if self.held_rights_allow(device, &kind, &after.server) {\n                self.rights_refusals", "if true || self.held_rights_allow(device, &kind, &after.server) {\n                self.rights_refusals"),
    "carried-out-does-not-end-a-refusal": (L, "for place in &places {\n                    self.rights_refusals\n                        .remove(&(device.clone(), place.clone()));\n                }", "let _ = &places;"),
    "reading-b-with-renames-or-no-known": (R, "if renamed_inside || known.is_empty() || !all_new {", "if { let _ = (renamed_inside, &known); !all_new } {"),
    "reading-b-any-names": (R, "let all_new = !s1.is_empty() && s1.iter().all(|(p, _)| !known.contains(&key(p)));", "let all_new = { let _ = &key; true };"),
    "reading-crossing-allowed": (R, "if (crossing && !copied_in)\n            || matches!(act, Act::Retype { path, .. } if nfc_path(path) == folder)\n        {", "if { let _ = (crossing, copied_in); false } {"),
    "reading-of-any-folder-kind-at-the-end": (R, "if !finish.tree.get(folder).is_some_and(Kind::is_folder) {\n        return None;\n    }", ""),
    "sample-i8-device-item-unheld-off": (C, "if !same || !matched.insert(hearth.clone()) {\n                    out.push(violation(\n                        Guarantee::I8,", "if false && (!same || !matched.insert(hearth.clone())) {\n                    out.push(violation(\n                        Guarantee::I8,"),
    "sample-i4-nobody-saved-off": (C, "let g = if corrupted.contains(name.as_str()) {\n                        Guarantee::I5\n                    } else {\n                        Guarantee::I4\n                    };", "let g = if corrupted.contains(name.as_str()) {\n                        Guarantee::I5\n                    } else {\n                        continue;\n                    };"),
    "sample-i8-device-item-unheld-as-i7": (C, "Guarantee::I8,\n                        i,\n                        Some(name),\n                        Some(path),\n                        format!(\"Hearth to hold this {kind:?} at {hearth:?} (or the item listed)\"),", "Guarantee::I7,\n                        i,\n                        Some(name),\n                        Some(path),\n                        format!(\"Hearth to hold this {kind:?} at {hearth:?} (or the item listed)\"),"),
    # On d2e8cc7 (the three commits after 2d15e0e).
    "inversion-of-a-folder-not-empty": (R, "if !(was_folder && had_known && empty_now) {", "if { let _ = empty_now; !(was_folder && had_known) } {"),
    "inversion-of-a-folder-with-no-known-child": (R, "if !(was_folder && had_known && empty_now) {", "if { let _ = had_known; !(was_folder && empty_now) } {"),
    "folder-delete-takes-all": (C, "if inside && known && !taken {", "if false && inside && known && !taken {"),
    "kept-out-of-unheld-folders-off": (C, "    out.extend(check_kept_out_of_unheld_folders(trace));\n", ""),
    "copy-allowance-without-a-crash": (O, "                    && died.contains(d)\n", ""),
    "any-kept-folder-excuses-a-row": (C, ".any(|place| listings.to_hearth(place) == hearth)", ".any(|place| { let _ = place; true })"),
    "denied-path-not-carried-over": (O, "\n                        || denied_here.iter().any(|d| is_within(p, d))", ""),
    # On b7d62d4.
    "copys-name-without-hearths-copy": (C, "}) || listed_for_rights(q))\n    })", "}) || listed_for_rights(q) || true)\n    })"),
    "held-copy-entry-under-any-name": (C, "named_as_its_copy\n            && content.is_some()", "(named_as_its_copy || true)\n            && content.is_some()"),
}

def main():
    if len(sys.argv) < 4:
        print("\n".join(MUTANTS))
        return
    tree, job, names = pathlib.Path(sys.argv[1]), sys.argv[2], sys.argv[3:]
    logs = pathlib.Path.cwd() / "logs"
    logs.mkdir(exist_ok=True)
    for name in names:
        path, old, new = MUTANTS[name]
        f = tree / path
        text = f.read_text()
        assert text.count(old) == 1, (name, text.count(old))
        f.write_text(text.replace(old, new))
        cmd = f"env bench_KEEP={job} syncrun cargo-bench {tree} bench_FIRST=1 cargo test -p hearth-sync-model --locked --test regressions"
        log = logs / f"{name}.log"
        with open(log, "w") as out:
            out.write(cmd + "\n")
            out.write(f"mutant {name}: in {path}\n--- old\n{old}\n--- new\n{new}\n---\n")
            out.flush()
            rc = subprocess.run(cmd, shell=True, stdout=out, stderr=subprocess.STDOUT).returncode
            out.write(f"exit={rc}\n")
        f.write_text(text)
        print(name, "exit", rc, flush=True)

main()
