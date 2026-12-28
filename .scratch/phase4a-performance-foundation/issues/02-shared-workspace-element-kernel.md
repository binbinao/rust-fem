# 4A-02: Shared `FemWorkspace` and element kernel

**Status:** ready-for-agent

**Blocked by:** 4A-01

**What to build:**
Extract shared element/Gauss geometry precomputation (`ElementData`/`GaussData`, `B`/Jacobian/shape/grad data) and a narrow element-kernel seam used by linear, nonlinear (J2/Neo-Hookean), and phase-field solvers. Preserve all existing quadrature, Jacobian positivity checks, DOF conventions, and material behavior.

**Acceptance criteria:**
- [ ] Nonlinear and phase-field workspaces no longer duplicate the shared element/Gauss precomputation; linear assembly uses the same seam where applicable.
- [ ] Jacobian checks still return structured errors for `det_j <= 1e-14` (or non-positive) and never mask with `abs`.
- [ ] Existing Phase 1–3 test suites and independent Python oracle pass without behavior/API regressions.
- [ ] Shared seam exposes enough geometry/Gauss metadata to support future 6 DOF/node shell/contact contributions without adding a new solver copy.
- [ ] Benchmark assembly/solve metrics are recorded against the 4A-01 baseline.
