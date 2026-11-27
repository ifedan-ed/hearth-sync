# Performance

Figures against the budgets of docs/sync.md 7.9. The budgets were set
before anything was measured; where a figure misses one, it says by how
much and why, and what would bring it in. Nothing here is a release-build
figure on a reference machine yet (that is step 3, on GitHub's runners and
a laptop per OS).

## 2026-11-27: the chunker `cdc1` (crates/chunk)

Budget (docs/sync.md 3.18, added to 7.9): cutting and hashing chunks
while the whole file is hashed, at least 400 MB/s a core with SHA
extensions; memory under 32 MiB.

How: `HS_CPUS=1 ci/cargo.sh run -p hearth-sync-chunk --release --example
throughput` (crates/chunk/examples/throughput.rs): one thread, a
container capped at one CPU, on the shared build server (AMD EPYC 9645,
20 virtual CPUs with SHA extensions) while its load average was between
54 and 68, so every figure is pessimistic and noisy. 256 MiB of
pseudo-random bytes in memory, passed over 8 times; and a 4 GiB stream
made as it is read, through `chunk_reader`.

| | Plain cutter | Phased cutter | Phased, 64 KiB blocks |
| --- | --- | --- | --- |
| SHA-256 alone (the floor; the pass hashes every byte twice) | 1,091 MB/s | 1,154 MB/s | 1,021 MB/s |
| cutter alone | 732 MB/s | 1,352 MB/s | 1,452 MB/s |
| whole pass, in memory | 290 MB/s | 330 MB/s | 399 MB/s |
| whole pass, 4 GiB through `chunk_reader` | 317 MB/s | 365 MB/s | 333 MB/s |
| peak memory of that run (VmHWM) | 3.0 MB | 3.0 MB | 3.0 MB |

- Met for memory (3 MB against 32 MiB: one 1 MiB read buffer, two
  SHA-256 states, 40 bytes per chunk found). The whole of a 4 GiB file
  never sits in memory.
- Speed: at the budget, 399 MB/s, on a machine whose cores were shared
  three times over; not yet proven on a quiet one. The `chunk_reader`
  figure includes generating the bytes (a SplitMix64 per 8 bytes), which
  the in-memory figure does not. The pass is SHA-256 twice over each
  byte plus the cutter: with SHA-256 at the 2 GB/s a quiet core of this
  kind gives, the same code would be near 750 MB/s. The release
  benchmarks on GitHub's runners (step 3) are the measurement that
  counts; until then this is "met, on a loaded machine, by a hair".
- What would bring more if it is missed there: hashing the whole file
  and the chunks on two cores (the budget is per core, so that does not
  count against it); nothing in the cutter, which is already well above
  SHA-256's rate.

Tests' speed (the test profile builds this crate and sha2 optimised):
the vectors 4 s, the fuzz cases 5 s, the 5 properties at 256 cases 32 s.

## 2026-11-24: step 1, the store and the planner at a million entries

How: `cargo test --release -p hearth-sync-store --test budgets -- --ignored
--nocapture` (crates/store/tests/budgets.rs). A tree of 1,000 folders of
1,000 files each in a SQLite file, built through the store's own batches
of 5,000 nodes. Measured on the shared build server inside a container
capped at 4 CPUs, while the server's load average was between 60 and 95
(it runs many other jobs), so the times are pessimistic and noisy; memory
and size are not affected by the load.

| Budget (7.9) | Target | Measured | |
| --- | --- | --- | --- |
| planner, 1,000,000 nodes, 100 changed | 50 ms | 7 ms | met |
| planner, first sync of 1,000,000 nodes | 60 s | 40 s | met (136 s before the per-pass folder caches; see below) |
| database size at 1,000,000 files | 300 MB | 473 MB | missed by 58 % |
| memory idle at 1,000,000 files | 150 MB | 15 MB (the store and planner alone) | met, but see below |
| memory, peak | 400 MB | 17 MB (the store and planner alone) | met, but see below |
| writing the synced tree (not a budget) | | 84 to 90 s | |

What these figures do and do not cover:

- The planner figure for 100 changed nodes is the planner alone: 100
  decisions read through the SQLite store's indexes, about 70 µs each.
- The first-sync figure is one planning pass over a million nodes Hearth
  listed and the disk does not have: 1,000 folders to make and 998,999
  files that wait for their folder. With persisted, targeted waits the
  files are not planned again until their folder exists, so the whole
  first sync plans each node about twice. The first measurement, 136 s,
  read every folder's ancestors again for every file below it (selective
  sync, encryption and ignore checks); caching each folder's answer for
  the pass brought it to 40 s.
- Memory is the test process's resident size: the store (SQLite's page
  cache at its default 2 MB) and the planner. It does not include a host's
  scanner, transfers or HTTP, which come in step 3, so the budget is not
  yet proven for a whole client.
- The database is over its budget. Per file it holds three pictures with
  three hashes (32 bytes each), the name three times plus its comparison
  key, two 16-byte file ids and six indexes. Ways to bring it in, to be
  measured before choosing: keep the comparison key only where it differs
  from the name (most names are their own key on a case-sensitive
  volume); keep the base's hash only where it differs from the local
  one; a numeric remote id where Hearth's ids are numbers; drop the
  node-by-mount index in favour of the remote table's mount column. The
  plan's budget stands until then.

Tests' speed (debug build, same server): the core's 102 tests take about
45 s with 1,024 property cases each; the store's contract suite 6 s; the
crash test (8 killed writers) under 1 s.
