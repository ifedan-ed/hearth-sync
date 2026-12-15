# Answers to the review of E89 (branch sim-seeds-71k, 2026-12-15)

One by one, to docs/reviews/2026-12-15-sim-seeds-71k.md.

1. Fixed. `back_at_its_name` (crates/core/src/engine/exec.rs) no longer
   finds the held name by file id. On a volume that folds case it lists
   the folder and judges the entry of the base's kind whose key
   (`name_key` under the volume's rules) is the key of the asked name.
   If there is none, a read pictures nothing at that key and the delete
   stands. On a case-sensitive volume it judges the asked name (finding
   2). Regression tests, in crates/core/src/tests/looks_and_bases.rs,
   using a new test-only `FakeFs::hard_link`:
   - `e89r_a_file_linked_back_at_its_name_beside_an_ignored_name_is_not_deleted_on_hearth`:
     the reviewer's case on ext4 rules;
   - `e89r_on_a_folding_volume_the_name_at_the_key_is_judged_not_another_link`:
     the same on APFS rules, where the listing is made (`a.tmp` comes
     before `a.txt` in it, so the search by file id met the ignored name).
   docs/decisions.md says so. Both tests fail on 1e0d14c's engine (a
   scratch copy of 1e0d14c with these tests and the test kit's
   `hard_link`: each ends with `delete_file` sent to Hearth) and pass
   with the fix.
2. Fixed as asked. The folder is listed only on a volume whose rules fold
   (`Upcase`, `Folded`). docs/performance.md, "the look before a delete
   on Hearth after E89", has the disk calls per delete before E89, at
   1e0d14c and now: one stat in the common case everywhere; one stat and
   one listing only for a put-back on a volume that folds case.
3. Reworded. M34 now says what is observed: Desk removes `d1` from its
   disk two steps before the moved file (the model's steps 165 and 167),
   and the model's finding is at the second. Nothing of the engine's
   store is described.
4. Done. Hearth's docs/todo.md lists the 45 seeds of 90000 to 93999 as
   failing alike on main, being classed (branch todo-sim-90k, merged
   without a deploy). The line for 71000 to 71399 is changed when this
   branch merges.

## Tests run

On the bench machine, at this head (the engine of dd05b14; the only change since
is formatting in the test kit): core 1,061 passed, 0 failed, 6 ignored;
clippy on the workspace clean; `cargo test --release -p hearth-sync-sim
--features model` all passed (the named scenarios, the names corpus, the
seed archive, determinism, the judges); the quick set 0 to 199, 0 of 200
failed, no difference from its list. The two regression tests of
finding 1 fail on 1e0d14c and pass here. The re-reading is asked for.
