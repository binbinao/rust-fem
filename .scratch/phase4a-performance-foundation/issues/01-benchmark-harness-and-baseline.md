# 4A-01: Core benchmark harness and baseline

**Status:** ready-for-agent

**Blocked by:** 无

**What to build:**
Add an opt-in, GPU/Gmsh-free core benchmark entry for structured 2D Quad4 and 3D Hex8 meshes at approximately 10k and 100k DOF, with optional larger sizes selected by environment/argument. Measure sparse assembly, symbolic/numeric LLT and solve time, and nonlinear/phase-field iteration timings where applicable. Record the current implementation as the baseline before optimization.

**Acceptance criteria:**
- [ ] Opt-in benchmark runs in release mode via an explicit ignored-test/benchmark command and never runs in the default test gate.
- [ ] Output includes node/element/free-DOF counts, nonzero counts, assembly time, symbolic factorization time, numeric factorization/solve time, and applicable Newton/load-step counts.
- [ ] Supports serial/parallel and symbolic-reuse comparison modes as future-facing switches (parallel/reuse may initially match baseline).
- [ ] No solver physics, public API, CLI/VTU/JSON contract, or material behavior changes.
- [ ] Baseline numbers and command are recorded in the ticket resolution/report for later optimization tickets.
