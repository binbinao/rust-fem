# 4C-04: Active-set Newton solver, load stepping, and cutback rollback

**Status:** ready-for-agent

**Blocked by:** 4C-03

**What to build:**
Integrate contact with the nonlinear load-stepping framework: active-set refresh per Newton/contact iteration, equilibrium convergence checks, adaptive load increment/cutback rollback of displacement and J2 material state, and structured failure diagnostics. Support `LinearElastic + contact` through the same load-stepped active-set path and `J2Plasticity + contact` with plastic state rollback.

**Acceptance criteria:**
- [ ] Active set updates from current displacement until equilibrium residual/tolerances and stable contact state converge; active contact can open, re-close, and unload without tensile penalty.
- [ ] `LinearElastic + contact` and `J2Plasticity + contact` both converge on patch/contact fixtures using shared load stepping; J2 state rolls back on cutback.
- [ ] Non-convergence/max iterations triggers cutback; reaching minimum increment returns structured error with load factor/iterations/cutbacks/reason.
- [ ] No extra contact history state is introduced; contact penalty is documented as separate from Dirichlet elimination.
- [ ] Unit/integration tests cover open-close-reopen, cutback rollback, failure paths, and serial deterministic behavior; existing tests/oracle pass.
