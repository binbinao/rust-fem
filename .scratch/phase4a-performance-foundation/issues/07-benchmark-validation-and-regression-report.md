# 4A-07: Benchmark validation and integration report

**Status:** resolved

**Blocked by:** 4A-04, 4A-05, 4A-06

**What to build:**
Run the complete 4A benchmark matrix after all shared-core changes, compare against the 4A-01 baseline (serial/parallel, symbolic reuse, assembly/solve/Newton), verify all Phase 1–3 regression and oracle checks, and document benchmark commands/results and any remaining performance bottlenecks.

**Acceptance criteria:**
- [x] Final benchmark output covers the documented 10k/100k DOF tiers and serial/parallel/symbolic-reuse modes, with nonzero counts and timings.
- [x] Report compares against baseline with explicit relative speedups/timings and notes whether any target is below baseline; no unmeasured acceleration claims.
- [x] `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --offline -- -D warnings`, `cargo test --workspace --offline`, and `uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py` pass.
- [x] Public API/CLI/VTU/JSON contracts are unchanged for all existing cases.
- [x] No new physics or shell/contact functionality is introduced in 4A.

## Resolution (4A-07)

No production code changes were required: the merged 4A-01–4A-06 stack (integration
tip `07e247d`) was validated as-is against the 4A-01 baseline, the 4A-02/03/04
comparisons, and all Phase 1–3 gates. The benchmark harness already covers
10k/100k linear serial/parallel/symbolic-reuse and the documented 10k nonlinear
J2 / phase-field tiers.

### Validation commands

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --workspace --offline
uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py
RUST_FEM_BENCH_TIERS=10k,100k RUST_FEM_BENCH_MODES=all \
  RUST_FEM_BENCH_NONLINEAR_TIERS=10k RUST_FEM_BENCH_PHASE_FIELD_TIERS=10k \
  cargo test --release --offline --lib benchmark -- --ignored --nocapture
```

Results: `cargo fmt` clean; `cargo clippy` clean with `-D warnings` across the
workspace/all targets; `cargo test --workspace --offline` passed
(`344 passed; 0 failed; 6 ignored`); Python cross-oracle printed
`PASS: Python cross-oracle matches rust-fem within explicit tolerances`
(linear Q4/Tri3, J2 cyclic/uniform, Neo-Hookean uniaxial, phase-field
material/notch/compression). Existing CLI/VTU/JSON contract tests
(`config_contract`, `result_contract`, `validation_contract`, `cli_smoke`,
`nonlinear_cli`, `phase_field_cli`) and the oracle passed without contract
changes; no new physics or shell/contact code was added.

### Full benchmark matrix (release, macOS arm64, single run, `rayon_threads=10`)

Command is the benchmark command above; all 10k/100k linear cases (serial,
parallel, symbolic-reuse) and 10k nonlinear/phase-field cases (serial, parallel,
symbolic-reuse) produced nonzero counts and timings. Single-run timings are
noisy; speedups below are measured ratios from this run only.

#### Linear elastic — timings in ms

Counts match the 4A-01 baseline exactly in every mode:
2D 10k `nodes=5041 elements=4900 total_dof=10082 free_dof=10010 lower_entries=93303 lower_nnz=92436 symmetric_nnz=174862`;
3D 10k `3375 / 2744 / 10125 / 9884 / 352128 / 348470 / 687056`;
2D 100k `50176 / 49729 / 100352 / 100127 / 945513 / 939778 / 1779429`;
3D 100k `32768 / 29791 / 98304 / 97247 / 3736743 / 3703690 / 7310133`.
Relative residuals match baseline: `1.625e-13`, `1.920e-14`, `9.534e-13`,
`7.072e-14`; `u_l2` is identical across modes (`2.045207e-4`, `1.765704e-4`,
`6.436765e-4`, `5.449548e-4`).

| Case | Metric | 4A-01 baseline | Serial | Parallel | Symbolic-reuse |
| --- | --- | ---: | ---: | ---: | ---: |
| 2D Quad4 10k | assembly | 21.708 | 17.411 | 15.309 | 13.359 |
|  | symbolic | 3.375 | 3.062 | 2.889 | 0.000 |
|  | numeric | 11.003 | 9.866 | 9.319 | 9.235 |
|  | solve | 0.554 | 0.510 | 0.498 | 0.543 |
|  | solver total | 16.650 | 14.233 | 13.388 | 10.260 |
|  | total | 38.359 | 31.644 | 28.698 | 23.619 |
| 3D Hex8 10k | assembly | 93.481 | 67.614 | 53.064 | 44.121 |
|  | symbolic | 13.910 | 12.508 | 11.928 | 0.000 |
|  | numeric | 104.535 | 99.198 | 89.702 | 85.587 |
|  | solve | 4.519 | 3.892 | 3.734 | 4.218 |
|  | solver total | 130.091 | 118.377 | 107.705 | 91.568 |
|  | total | 223.572 | 185.990 | 160.769 | 135.689 |
| 2D Quad4 100k | assembly | 226.825 | 179.229 | 156.117 | 145.350 |
|  | symbolic | 42.394 | 38.090 | 37.634 | 0.000 |
|  | numeric | 342.749 | 211.769 | 203.766 | 196.847 |
|  | solve | 23.641 | 12.200 | 12.555 | 11.879 |
|  | solver total | 426.486 | 270.076 | 262.107 | 213.478 |
|  | total | 653.310 | 449.304 | 418.224 | 358.829 |
| 3D Hex8 100k | assembly | 1219.910 | 737.373 | 546.699 | 543.244 |
|  | sparse build | 68.027 | 286.814 | 279.885 | 3.467 |
|  | symbolic | 273.607 | 270.811 | 269.079 | 0.000 |
|  | numeric | 4595.176 | 4211.788 | 4077.484 | 4071.407 |
|  | solve | 76.012 | 76.895 | 75.484 | 76.713 |
|  | solver total | 5036.212 | 4590.574 | 4447.937 | 4166.516 |
|  | total | 6256.122 | 5327.947 | 4994.636 | 4709.760 |

Measured total-time ratios versus 4A-01 baseline (lower is faster):

| Case | Serial | Parallel | Symbolic-reuse |
| --- | ---: | ---: | ---: |
| 2D Quad4 10k | 31.644 ms (−17.5%, 1.21x) | 28.698 ms (−25.2%, 1.34x) | 23.619 ms (−38.4%, 1.62x) |
| 3D Hex8 10k | 185.990 ms (−16.8%, 1.20x) | 160.769 ms (−28.1%, 1.39x) | 135.689 ms (−39.3%, 1.65x) |
| 2D Quad4 100k | 449.304 ms (−31.2%, 1.45x) | 418.224 ms (−36.0%, 1.56x) | 358.829 ms (−45.1%, 1.82x) |
| 3D Hex8 100k | 5327.947 ms (−14.8%, 1.17x) | 4994.636 ms (−20.2%, 1.25x) | 4709.760 ms (−24.7%, 1.33x) |

No linear total target is below baseline. One isolated solver sub-phase is
above the 4A-01 baseline: the CSR-to-CSC `sparse_build_ms` step introduced in
4A-03 is `3.461` vs `0.897` (2D 10k), `13.909` vs `4.910` (3D 10k), `42.085`
vs `10.137` (2D 100k), and `286.814` vs `68.027` (3D 100k) in serial mode.
That is more than offset by lower assembly and numeric time, so every total
is faster than baseline, and symbolic-reuse mode cuts `sparse_build_ms` back
to `0.076`/`0.311`/`0.811`/`3.467` on the warmed re-solve. Against 4A-04 serial/parallel totals
(`32.920/28.205`, `188.100/156.715`, `463.188/433.906`, `5906.915/5261.972`),
this run is at or better than the prior measurement except the two 10k
parallel totals (`28.698` vs `28.205`, `160.769` vs `156.715`), which differ by
1.7–2.6% and are within single-run timing noise (assembly and solve components
do not show a regression). Symbolic reuse is directly confirmed on the linear
path: `symbolic_ms=0.000` with `sparse_build_ms` dropping from
`3.461→0.076`, `13.909→0.311`, `42.085→0.811`, and `286.814→3.467`.

#### Nonlinear J2 and phase-field AT2 — 10k tier, timings in ms

Counts, load steps, Newton/stagger counts, cutbacks, residuals, and max damage
match the recorded 4A-01/4A-04 results. Nonlinear: 2D `4` load steps, `43`
Newton iterations, `0` cutbacks, residual `2.506e-15`; 3D `4` steps, `31`
iterations, `0` cutbacks, residual `7.954e-16`. (Newton iterations differ from
the 4A-01 baseline's 46 in 2D, matching the 4A-03/04 iteration count.)
Phase-field: 2D `4` steps, `8` staggers, `0` cutbacks, residual `3.437e-14`,
max damage `3.430487e-2`; 3D `4` steps, `8` staggers, `0` cutbacks, residual
`2.564e-15`, max damage `3.045370e-2`.

| Case | Metric | 4A-01 baseline | Serial | Parallel | Symbolic-reuse |
| --- | --- | ---: | ---: | ---: | ---: |
| J2 2D 10k | total | 2769.381 | 945.601 | 618.692 | 648.247 |
|  | ms/iteration | 60.204 | 21.991 | 14.388 | 15.076 |
| J2 3D 10k | total | 10525.958 | 3440.832 | 2140.237 | 2026.025 |
|  | ms/iteration | 339.547 | 110.995 | 69.040 | 65.356 |
| Phase-field 2D 10k | total | 574.649 | 198.719 | 167.321 | 166.141 |
|  | ms/stagger | 71.831 | 24.840 | 20.915 | 20.768 |
| Phase-field 3D 10k | total | 3137.109 | 1027.457 | 672.056 | 661.648 |
|  | ms/stagger | 392.139 | 128.432 | 84.007 | 82.706 |

Measured ratios versus 4A-01 baseline:

- J2 2D: serial 2.93x faster (−65.9%), parallel 4.48x (−77.7%), symbolic-reuse 4.27x (−76.6%).
- J2 3D: serial 3.06x (−67.3%), parallel 4.92x (−79.7%), symbolic-reuse 5.20x (−80.8%).
- Phase-field 2D: serial 2.89x (−65.4%), parallel 3.43x (−70.9%), symbolic-reuse 3.46x (−71.1%).
- Phase-field 3D: serial 3.05x (−67.2%), parallel 4.67x (−78.6%), symbolic-reuse 4.74x (−79.0%).

These gains are measured against baseline. No case is below baseline. For
nonlinear/phase-field the reused-symbolic solver handle is already persistent
in every mode (from 4A-03), so `symbolic-reuse` uses the same parallel path as
`parallel`; the small differences between those two columns are run noise, not
an extra speedup.

### Remaining bottlenecks

- **3D 100k linear numeric LLT factorization dominates**: `4071–4212 ms` of
  `4709–5328 ms` total (~80–85%) remains in serial numeric factorization.
- **2D 100k linear numeric factorization** likewise dominates (`~197–212 ms` of
  `359–449 ms`), with CSR sparse-build (~42 ms serial) and symbolic (~38 ms
  serial, eliminated by reuse) next.
- **Serial factorization/solve** is untouched by 4A (parallelism only covers
  element/GP assembly, residual, and tangent loops).
- **CSR-to-CSC symbolic conversion** costs ~287 ms on 3D 100k serial (up from
  68 ms in the 4A-01 BTreeMap baseline); it is cached and reduced to ~3.5 ms
  by symbolic reuse, but remains a per-new-pattern cost for one-shot solves.
- **Nonlinear/phase-field** per-iteration costs are now dominated by repeated
  numeric factorization plus residual/tangent material evaluation; 2D 10k
  parallel scaling is modest (few thousand elements, serialization/solver
  overhead). Larger nonlinear/phase-field tiers were not part of the documented
  4A-07 matrix and remain an opt-in follow-up.
- Linear `parallel` gives ~12% (2D) to ~22–26% (3D) assembly reduction on
  10k/100k cases; the remaining assembly cost is scatter/merge and
  sparse-pattern build, which stay serial.
