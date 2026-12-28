# 4A-03: Deterministic CSR pattern builder and symbolic LLT reuse

**Status:** ready-for-agent

**Blocked by:** 4A-02

**What to build:**
Replace per-solve ordered-map (`BTreeMap`) sparse assembly with a deterministic lower-triangle CSR/pattern builder for free-DOF equations, and add a reusable SPD solver handle that reuses symbolic LLT while the pattern is unchanged. Migrate linear, nonlinear, and phase-field paths. Keep residual verification and structured failures.

**Acceptance criteria:**
- [ ] CSR/pattern assembly produces the same lower-triangle values, symmetry expansion, zero/non-finite validation, and residual checks as the previous implementation on existing cases.
- [ ] Symbolic factorization is reused across iterations/steps when the pattern is unchanged; changed patterns or factorization failure safely rebuild or return structured solver errors.
- [ ] Deterministic nonzero ordering independent of hash/thread ordering.
- [ ] Existing tests and Python oracle pass; benchmark comparison against 4A-01/4A-02 baseline is recorded.
- [ ] No public result/CLI/VTU/JSON contract changes.
