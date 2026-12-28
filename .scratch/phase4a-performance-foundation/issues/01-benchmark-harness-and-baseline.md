# 4A-01: Core benchmark harness and baseline

**Status:** resolved

**Blocked by:** 无

**What to build:**
Add an opt-in, GPU/Gmsh-free core benchmark entry for structured 2D Quad4 and 3D Hex8 meshes at approximately 10k and 100k DOF, with optional larger sizes selected by environment/argument. Measure sparse assembly, symbolic/numeric LLT and solve time, and nonlinear/phase-field iteration timings where applicable. Record the current implementation as the baseline before optimization.

**Acceptance criteria:**
- [x] Opt-in benchmark runs in release mode via an explicit ignored-test/benchmark command and never runs in the default test gate.
- [x] Output includes node/element/free-DOF counts, nonzero counts, assembly time, symbolic factorization time, numeric factorization/solve time, and applicable Newton/load-step counts.
- [x] Supports serial/parallel and symbolic-reuse comparison modes as future-facing switches (parallel/reuse may initially match baseline).
- [x] No solver physics, public API, CLI/VTU/JSON contract, or material behavior changes.
- [x] Baseline numbers and command are recorded in the ticket resolution/report for later optimization tickets.

## Baseline (4A-01)

Recorded before Phase 4A optimizations on macOS arm64 (`2026-12-28`), release build.

Command:

```bash
cargo test --release --lib benchmark -- --ignored --nocapture
```

Environment switches:

- `RUST_FEM_BENCH_TIERS`: default `10k,100k` (2D Quad4 and 3D Hex8);
  accepts `300k`, `500k`, any positive integer DOF target, or explicit
  `2d:<nx>x<ny>` / `3d:<nx>x<ny>x<nz>` grids.
- `RUST_FEM_BENCH_MODES`: `serial` (default), `parallel`, `symbolic-reuse`, or
  `all`; in 4A-01 all three modes currently measure the serial baseline path.
- `RUST_FEM_BENCH_NONLINEAR_TIERS` / `RUST_FEM_BENCH_PHASE_FIELD_TIERS`:
  default to the lowest selected tier (`10k` in the default run); set to
  `100k` (or the desired tier label) to include larger nonlinear/phase-field
  runs.
- `RUST_FEM_BENCH_SKIP_NONLINEAR=1` / `RUST_FEM_BENCH_SKIP_PHASE_FIELD=1`
  skip the optional nonlinear/phase-field cases.

### Linear elastic baseline (serial, single run; timings in ms)

| Case | Grid | Nodes | Elements | Total DOF | Free DOF | Lower NNZ | Symmetric NNZ | Assembly | Sparse build | Symbolic | Numeric | Solve | Residual check | Solver total | Total |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 2D Quad4 10k | 70x70 | 5041 | 4900 | 10082 | 10010 | 92436 | 174862 | 21.708 | 0.897 | 3.375 | 11.003 | 0.554 | 0.512 | 16.650 | 38.359 |
| 3D Hex8 10k | 14x14x14 | 3375 | 2744 | 10125 | 9884 | 348470 | 687056 | 93.481 | 4.910 | 13.910 | 104.535 | 4.519 | 1.090 | 130.091 | 223.572 |
| 2D Quad4 100k | 223x223 | 50176 | 49729 | 100352 | 100127 | 939778 | 1779429 | 226.825 | 10.137 | 42.394 | 342.749 | 23.641 | 4.471 | 426.486 | 653.310 |
| 3D Hex8 100k | 31x31x31 | 32768 | 29791 | 98304 | 97247 | 3703690 | 7310133 | 1219.910 | 68.027 | 273.607 | 4595.176 | 76.012 | 11.742 | 5036.212 | 6256.122 |

Relative residuals: `1.625e-13` (2D 10k), `1.920e-14` (3D 10k),
`9.534e-13` (2D 100k), `7.072e-14` (3D 100k). `lower_entries` (structural
lower-triangle triplets) are `93303`, `352128`, `945513`, and `3736743`
respectively. Timing noise is expected; the 2D 100k numeric factorization
varied between `~210` and `~343 ms` across runs.

### Nonlinear J2 baseline (10k tier, serial, single run)

| Case | Nodes | Elements | Total DOF | Free DOF | Load steps | Newton iterations | Cutbacks | Time (ms) | ms / iteration |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 2D Quad4 10k | 5041 | 4900 | 10082 | 9522 | 4 | 46 | 0 | 2769.381 | 60.204 |
| 3D Hex8 10k | 3375 | 2744 | 10125 | 6591 | 4 | 31 | 0 | 10525.958 | 339.547 |

Relative residuals: `2.462e-15` (2D), `7.893e-16` (3D).

### Phase-field AT2 baseline (10k tier, serial, single run)

| Case | Nodes | Elements | Total DOF | Free DOF | Load steps | Staggers | Cutbacks | Time (ms) | ms / stagger | Max damage |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 2D Quad4 10k | 5041 | 4900 | 10082 | 9522 | 4 | 8 | 0 | 574.649 | 71.831 | 3.430487e-2 |
| 3D Hex8 10k | 3375 | 2744 | 10125 | 6591 | 4 | 8 | 0 | 3137.109 | 392.139 | 3.045370e-2 |

Relative residuals: `3.434e-14` (2D), `2.658e-15` (3D).
