# 4A-04: Parallel element assembly and residual with `rayon`

**Status:** resolved

**Blocked by:** 4A-03

**What to build:**
Add direct `rayon` dependency to the core and parallelize independent element/Gauss assembly and residual/tangent evaluation for linear and nonlinear/phase-field paths. Use deterministic merging/ordering so serial and parallel results agree within explicit tolerances.

**Acceptance criteria:**
- [x] Linear stiffness/load assembly and nonlinear/phase-field residual/tangent assembly can run in parallel with `rayon`; thread count follows `RAYON_NUM_THREADS`/rayon defaults and no global mutable state is introduced.
- [x] Serial vs parallel outputs agree within explicit `approx` tolerances on representative 2D/3D cases.
- [x] Deterministic ordering/merge prevents thread-schedule-dependent matrices/results.
- [x] Existing tests and Python oracle pass; benchmark reports serial vs parallel assembly/solve timings against baseline (no unsupported acceleration claims).
- [x] No GPU/Gmsh requirement in default tests.

## Resolution (4A-04)

- Added direct `rayon = "1"` dependency (already present transitively
  through `faer`) and a crate-private `parallel` module with an explicit
  `Parallelism::{Serial, Parallel}` policy and `process_ordered`. Parallel
  element work is dispatched with indexed `rayon` iterators in bounded batches;
  per-element results are merged sequentially in element order, so ordering is
  independent of thread schedule and memory stays bounded.
- Linear assembly (`assemble_free_system`) now computes per-element stiffness
  and body-force contributions in parallel, then merges them in element order
  (including deterministic Dirichlet elimination and `elem_cache` ordering).
  Reaction recovery `K * u_full` also computes per-element matrix-vector
  products in parallel and merges in element order. Boundary traction
  integration and solver factorization behavior are unchanged.
- Nonlinear J2 and Neo-Hookean `evaluate` paths compute per-element internal
  force, consistent tangent, trial state/stress contributions in parallel, then
  merge in deterministic element order through the existing CSR scatter maps.
  Phase-field mechanical residual/tangent and damage-field matrix/RHS/elimination
  contributions use the same ordered per-element merge. Material history is only
  read from `committed`/`history` during parallel evaluation; no global mutable
  state is added.
- Thread count follows `rayon` defaults / `RAYON_NUM_THREADS`; the benchmark
  prints `rayon_threads`. Below 32 elements the shared helper keeps the serial
  path to avoid rayon overhead on tiny solves. Public APIs, CLI, VTU/JSON output
  shapes, free-DOF elimination, Jacobian positivity checks, and error semantics
  are unchanged.
- Added crate-private `solve_with_parallelism` / assembly entry points for
  benchmark and tests. Added unit tests comparing serial vs parallel linear
  assembly, J2/Neo-Hookean solves (2D Quad4 and 3D Hex8), and phase-field solves
  with `approx` tolerances, plus repeated parallel runs to verify deterministic
  merging. All tests use generated structured meshes (no Gmsh/GPU).
- Updated the opt-in benchmark to run serial and parallel modes through the
  actual modes and to report rayon thread count.

Validation run on this ticket:

```bash
cargo fmt --all -- --check
cargo clippy --offline --all-targets -- -D warnings
cargo test --offline
uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py
RUST_FEM_BENCH_TIERS=10k,100k RUST_FEM_BENCH_MODES=serial,parallel \
  RUST_FEM_BENCH_NONLINEAR_TIERS=10k RUST_FEM_BENCH_PHASE_FIELD_TIERS=10k \
  cargo test --release --offline --lib benchmark -- --ignored --nocapture
```

All Rust tests and the Python cross-oracle passed.

### Benchmark comparison (release, macOS arm64, single run, `rayon_threads=10`; ms)

Command: the serial/parallel benchmark command above. 4A-03 serial numbers are
from the recorded 4A-03 report; single-run timings are noisy and no unmeasured
speedup is claimed. The serial reference now uses the same per-element
deterministic compute/merge path without rayon, so tiny summation-order
differences are possible versus 4A-03, while printed `lower_nnz`,
`lower_entries`, relative residuals, and linear `u_l2` match.

Linear (assembly / solver total / total):

| Case | 4A-03 serial | 4A-04 serial | 4A-04 parallel |
| --- | --- | --- | --- |
| 2D Quad4 10k | 15.072 / 15.209 / 30.281 | 18.117 / 14.803 / 32.920 | 15.267 / 12.937 / 28.205 |
| 3D Hex8 10k | 69.613 / 115.763 / 185.376 | 69.437 / 118.663 / 188.100 | 48.174 / 108.541 / 156.715 |
| 2D Quad4 100k | 154.977 / 272.348 / 427.325 | 187.139 / 276.050 / 463.188 | 157.811 / 276.095 / 433.906 |
| 3D Hex8 100k | 756.793 / 4580.567 / 5337.360 | 791.814 / 5115.101 / 5906.915 | 585.824 / 4676.148 / 5261.972 |

Nonlinear J2 (10k, total ms; same load steps/iterations/cutbacks in serial and
parallel: 2D 4 steps/43 iterations/0 cutbacks, 3D 4 steps/31 iterations/0
cutbacks; residuals `2.506e-15` and `7.954e-16`):

| Case | 4A-03 serial | 4A-04 serial | 4A-04 parallel |
| --- | ---: | ---: | ---: |
| 2D Quad4 10k | 948.926 | 979.291 | 679.296 |
| 3D Hex8 10k | 3297.163 | 3513.860 | 2211.362 |

Phase-field AT2 (10k, total ms; same 4 load steps/8 staggers/0 cutbacks, max
damage `3.430487e-2` 2D / `3.045370e-2` 3D; residuals `3.437e-14` 2D /
`2.564e-15` 3D):

| Case | 4A-03 serial | 4A-04 serial | 4A-04 parallel |
| --- | ---: | ---: | ---: |
| 2D Quad4 10k | 184.991 | 204.514 | 180.061 |
| 3D Hex8 10k | 971.380 | 1087.771 | 780.828 |

The measured gains are concentrated in the element/Gauss residual/tangent and
assembly loops; linear numeric factorization/solve remain serial and dominate
the 3D 100k total time. Full mode/scale matrix validation remains 4A-07.
