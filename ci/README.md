# Building and testing

Commands run from the repository's root.

    cargo build --workspace
    cargo test --workspace
    cargo run -p hearth-sync-sim --features model --release -- quick --model --shrink 0 --expect crates/sim/quick-expected.txt

The compiler version is pinned in `rust-toolchain.toml`. `ci/cargo.sh`
runs any cargo command in a container with that compiler, with capped
CPUs and memory and core dumps off (`HS_CPUS`, default 4; `HS_MEM`, 8g;
`HS_JOBS`, 4; `HS_TARGET` names the build volume, one per checkout;
`NO_LOADWAIT=1` where no load guard is installed).
`tools/check-large-files.sh` refuses files over 5 MB; `git config
core.hooksPath tools/hooks` runs it before every commit.

The random tests take their size from the environment:

| Setting | Default | Meaning |
| --- | --- | --- |
| `PROPTEST_CASES` | 256 (proptest's own) | Cases per property in the core's property tests |
| `STORE_SEEDS` | 200 | Random batches compared between the SQLite store and the in-memory one |
| `MODEL_SEEDS` | 100 | Seeds the model's property run tries |
| `MODEL_FIRST_SEED` | 0 | The first of them, to spread long runs |
| `MODEL_REPORT_EVERY` | unset | `1`: shrink and print every failing seed, not only the first of each kind |
| `MODEL_REPLAY` | unset | A scenario file, or a folder of them, to replay and judge by hand (`--test replay`) |
| `MODEL_REPLAY_SEED` | unset | A seed whose scenario to replay instead |
| `MODEL_REPLAY_TRACE` | unset | `1`: print every step of the replay with what it changed |
| `MODEL_REQUIRE_CELLS` | unset | `1`: the property run fails unless its seeds reach every cell of the decision table (the coverage gate, for the nightly size) |
| `MODEL_DIGESTS` | unset | A file the property run writes per-seed digests of the scenario, the steps and the findings to; two runs in two processes must write the same bytes |
| `HEARTH_CIRCLE_CASES` | 2,000 | Cases of each search of circles of folder moves (crates/core/src/tests/circles_deep.rs, rc18_circles.rs and rc19_circles.rs, on Linux and Windows volumes); 150,000 is the full search |

The speed of cutting files into chunks (figures in
[docs/performance.md](../docs/performance.md)):

    ci/cargo.sh run -p hearth-sync-chunk --release --example throughput

For `PROPTEST_CASES`, the CI on every push uses 2,048 and the nightly
run 200,000; a failing case prints its seed and shrunk input, and is kept
as a named regression test (crates/core/src/tests/props.rs).

    PROPTEST_CASES=20000 ci/cargo.sh test -p hearth-sync-core --lib -- props

The searches of circles of folder moves run by name, each over all
threads of the machine:

    HEARTH_CIRCLE_CASES=150000 ci/cargo.sh test -p hearth-sync-core --release --lib -- circles_deep rc18_circles rc19_circles --include-ignored
