# 4A-04: Parallel element assembly and residual with `rayon`

**Status:** ready-for-agent

**Blocked by:** 4A-03

**What to build:**
Add direct `rayon` dependency to the core and parallelize independent element/Gauss assembly and residual/tangent evaluation for linear and nonlinear/phase-field paths. Use deterministic merging/ordering so serial and parallel results agree within explicit tolerances.

**Acceptance criteria:**
- [ ] Linear stiffness/load assembly and nonlinear/phase-field residual/tangent assembly can run in parallel with `rayon`; thread count follows `RAYON_NUM_THREADS`/rayon defaults and no global mutable state is introduced.
- [ ] Serial vs parallel outputs agree within explicit `approx` tolerances on representative 2D/3D cases.
- [ ] Deterministic ordering/merge prevents thread-schedule-dependent matrices/results.
- [ ] Existing tests and Python oracle pass; benchmark reports serial vs parallel assembly/solve timings against baseline (no unsupported acceleration claims).
- [ ] No GPU/Gmsh requirement in default tests.
