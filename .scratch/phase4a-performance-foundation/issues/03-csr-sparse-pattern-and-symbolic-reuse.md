# 4A-03: Deterministic CSR pattern builder and symbolic LLT reuse

**Status:** resolved

**Blocked by:** 4A-02

**What to build:**
Replace per-solve ordered-map (`BTreeMap`) sparse assembly with a deterministic lower-triangle CSR/pattern builder for free-DOF equations, and add a reusable SPD solver handle that reuses symbolic LLT while the pattern is unchanged. Migrate linear, nonlinear, and phase-field paths. Keep residual verification and structured failures.

**Acceptance criteria:**
- [x] CSR/pattern assembly produces the same lower-triangle values, symmetry expansion, zero/non-finite validation, and residual checks as the previous implementation on existing cases.
- [x] Symbolic factorization is reused across iterations/steps when the pattern is unchanged; changed patterns or factorization failure safely rebuild or return structured solver errors.
- [x] Deterministic nonzero ordering independent of hash/thread ordering.
- [x] Existing tests and Python oracle pass; benchmark comparison against 4A-01/4A-02 baseline is recorded.
- [x] No public result/CLI/VTU/JSON contract changes.

## Resolution (4A-03)

- Added `src/sparse.rs` with deterministic lower-triangle CSR primitives:
  `LowerCsrPattern` / `LowerCsrPatternBuilder` (sorted, deduplicated `(row, col)`
  ordering), `LowerCsrMatrix` (values aligned with the pattern), and
  `FreeDofPattern` / `build_free_dof_pattern*` (free-DOF structural pattern plus
  per-element scatter positions). Structural entries include zero-valued entries;
  out-of-bounds, upper-triangle, and non-finite inputs return structured
  `FemError::SolverFailed` errors.
- Added reusable `solver::SpdSolver` handle caching `SymbolicLlt` plus the
  lower-CSR-to-CSC conversion while the pattern is unchanged. Numeric
  factorization/solve and symmetric-expanded residual verification (`< 1e-10`)
  run on every solve; pattern changes trigger a fresh symbolic factorization,
  and symbolic/numeric failures clear the cache and return structured
  `FemError::SolverFailed`.
- Migrated linear assembly (`AssembledLinearSystem.matrix`, `LinearAssemblyKernel`),
  nonlinear J2/Neo-Hookean tangent assembly, and phase-field mechanical/damage
  assembly from `BTreeMap` triplets to precomputed CSR patterns/scatter maps.
  Nonlinear and phase-field workspaces keep persistent solver handles across
  Newton iterations, staggers, and load steps. Boundary quadrature/face helpers
  were left for 4A-05; no rayon or `MeshTopology` work was added.
- Preserved free-DOF elimination/symmetry values, non-finite/zero validation,
  residual/equilibrium checks, and public API/CLI/VTU/JSON contracts.
- Added focused tests for deterministic pattern ordering/deduplication, CSR
  dense-reference values (including retained zero entries), non-finite/invalid
  input rejection, free-DOF scatter maps (fixed/free and all-fixed), and
  symbolic reuse correctness across unchanged patterns, changed patterns, and
  numeric factorization failure recovery.

Validation run on this ticket:

```bash
cargo fmt --all -- --check
cargo clippy --offline --all-targets -- -D warnings
cargo test --offline
cargo test --offline --workspace
uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py
cargo test --release --lib benchmark -- --ignored --nocapture
```

All Rust tests, workspace tests, and the Python cross-oracle passed.

### Benchmark comparison vs 4A-02 (release, macOS arm64, serial, single run; ms)

Command: `cargo test --release --lib benchmark -- --ignored --nocapture`.

Linear (assembly / solver total / total):

| Case | 4A-02 baseline | 4A-03 CSR |
| --- | --- | --- |
| 2D Quad4 10k | 21.715 / 16.266 / 37.982 | 15.072 / 15.209 / 30.281 |
| 3D Hex8 10k | 96.095 / 112.743 / 208.839 | 69.613 / 115.763 / 185.376 |
| 2D Quad4 100k | 231.230 / 270.487 / 501.717 | 154.977 / 272.348 / 427.325 |
| 3D Hex8 100k | 1128.150 / 4916.416 / 6044.567 | 756.793 / 4580.567 / 5337.360 |

Nonlinear J2 (10k, total ms): 2D `2751.445 -> 948.926` (46 Newton iterations, 4
load steps, residual `2.462e-15`); 3D `10509.983 -> 3297.163` (31 iterations, 4
steps, residual `7.893e-16`).

Phase-field AT2 (10k, total ms): 2D `581.084 -> 184.991` (8 staggers, max damage
`3.430487e-2`, residual `3.434e-14`); 3D `3079.391 -> 971.380` (8 staggers, max
damage `3.045370e-2`, residual `2.658e-15`).

Linear `lower_entries`/`lower_nnz`/`symmetric_nnz` and relative residuals match
the 4A-01/4A-02 baseline exactly (`93303/92436/174862`, `352128/348470/687056`,
`945513/939778/1779429`, `3736743/3703690/7310133`). The linear serial
numeric-factorization differences are within timing noise; the main 4A-03 gain
is CSR assembly and symbolic factorization reuse across nonlinear/phase-field
iterations/steps. In `symbolic-reuse` mode (10k linear, after one warm-up solve)
the cached-symbolic re-solve reported `symbolic_ms=0.000` and
`sparse_build_ms=0.100` (2D) / `0.503` (3D), confirming symbolic reuse; full
mode/scale comparison is deferred to 4A-07.
