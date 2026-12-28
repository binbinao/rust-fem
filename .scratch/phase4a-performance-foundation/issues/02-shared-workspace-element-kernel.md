# 4A-02: Shared `FemWorkspace` and element kernel

**Status:** resolved

**Blocked by:** 4A-01

**What to build:**
Extract shared element/Gauss geometry precomputation (`ElementData`/`GaussData`, `B`/Jacobian/shape/grad data) and a narrow element-kernel seam used by linear, nonlinear (J2/Neo-Hookean), and phase-field solvers. Preserve all existing quadrature, Jacobian positivity checks, DOF conventions, and material behavior.

**Acceptance criteria:**
- [x] Nonlinear and phase-field workspaces no longer duplicate the shared element/Gauss precomputation; linear assembly uses the same seam where applicable.
- [x] Jacobian checks still return structured errors for `det_j <= 1e-14` (or non-positive) and never mask with `abs`.
- [x] Existing Phase 1–3 test suites and independent Python oracle pass without behavior/API regressions.
- [x] Shared seam exposes enough geometry/Gauss metadata to support future 6 DOF/node shell/contact contributions without adding a new solver copy.
- [x] Benchmark assembly/solve metrics are recorded against the 4A-01 baseline.

## Resolution (4A-02)

- Added `src/workspace.rs` with the shared `FemWorkspace`, `ElementData`, `GaussData`, and
  narrow `ElementKernel` seam. Geometry-only quadrature (`local_coords`, `weight`, `det_j`,
  validated `fac = weight * det_j`, `shape`, Voigt `B`, and reference `grads`) is precomputed
  once per domain cell.
- Element implementations now build `compute` and workspace geometry from the same
  per-element `gauss_geometry` helper (single source of quadrature points/weights/shape/B,
  preserving the Quad4 concave-corner check and `det_j <= 1e-14` rejection without `abs`).
- Linear assembly computes element stiffness/body-force via `FemWorkspace::run_kernel` and
  `LinearAssemblyKernel`; `compute_domain_volume` and `compute_nodal_von_mises` consume the
  same workspace. Nonlinear (J2/Neo-Hookean) and phase-field workspaces no longer define
  duplicate `ElementData`/`GaussData` or dummy-material `elem.compute` precomputation; their
  residual/tangent/phase-field loops run through `for_each_gauss_point`.
- `ElementData` exposes cell type, nodes, node-interleaved displacement DOFs and per-Gauss
  geometry, while new metadata (`local_coords`, `shape`, `grads`, `weight`, `det_j`, `fac`)
  lets future 6 DOF/node shell/contact kernels map their own DOFs without another solver copy.
- Focused workspace tests verify geometry parity with element kernels, deterministic
  element/Gauss kernel order, and structured `NegativeJacobian { element_id, .. }` reporting.

Validation run on this ticket:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --workspace --offline
uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py
cargo test --release --lib benchmark -- --ignored --nocapture
```

All passed; oracle reported all cases within tolerances.

### Benchmark comparison vs 4A-01 baseline (release, macOS arm64, serial, single run; ms)

Command: `cargo test --release --lib benchmark -- --ignored --nocapture`.

Linear (assembly / solver total / total):

| Case | 4A-01 baseline | 4A-02 |
| --- | --- | --- |
| 2D Quad4 10k | 21.708 / 16.650 / 38.359 | 21.715 / 16.266 / 37.982 |
| 3D Hex8 10k | 93.481 / 130.091 / 223.572 | 96.095 / 112.743 / 208.839 |
| 2D Quad4 100k | 226.825 / 426.486 / 653.310 | 231.230 / 270.487 / 501.717 |
| 3D Hex8 100k | 1219.910 / 5036.212 / 6256.122 | 1128.150 / 4916.416 / 6044.567 |

Nonlinear J2 (10k, total ms): 2D `2769.381 -> 2751.445` (46 Newton iterations, 4 load
steps, residual `2.462e-15`); 3D `10525.958 -> 10509.983` (31 iterations, 4 steps, residual
`7.893e-16`).

Phase-field AT2 (10k, total ms): 2D `574.649 -> 581.084` (8 staggers, max damage
`3.430487e-2`, residual `3.434e-14`); 3D `3137.109 -> 3079.391` (8 staggers, max damage
`3.045370e-2`, residual `2.658e-15`).

DOF/node/element/nonzero counts and relative residuals are unchanged from 4A-01. This ticket
only removes duplicated geometry precomputation; the observed differences are within
single-run timing noise (especially numeric factorization), and no acceleration claim is made
until 4A-03/4A-04 measure CSR/symbolic reuse and parallel assembly.
