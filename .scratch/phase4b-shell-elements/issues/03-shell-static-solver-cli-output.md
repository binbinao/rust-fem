# 4B-03: Shell static solver, loads, CLI, and result output

**Status:** ready-for-agent

**Blocked by:** 4B-02

**What to build:**
Integrate the shell element with Phase 4A's variable-DOF layout, CSR/solver, and shared workspace; apply 6-DOF Dirichlet constraints, 3-component nodal forces, and uniform shell pressure; recover reactions; dispatch shell cases through the CLI and write final-step VTU/JSON output.

**Acceptance criteria:**
- [ ] `ShellAnalysisResult` solves linear shell cases using 6 DOF/node, supports node/group Dirichlet components `0..5`, nodal forces, and uniform `shell.pressure`, and recovers reactions with existing free-DOF elimination semantics.
- [ ] CLI dispatches `material.kind = "Shell"` cases, prints the base report plus shell summary, writes VTU `Displacement`/`Rotation` point data and JSON `u_full`/`reaction_sum`/`n_free_dof` plus shell metadata; no `NodalVonMises`/stress-resultant fields.
- [ ] Unsupported shell meshes/materials/loads fail before writing outputs; non-zero exit on failure and no partial files.
- [ ] Existing linear/nonlinear/phase-field CLI/VTU/JSON outputs remain unchanged.
- [ ] Integration tests cover a simple cantilever/plate shell case, boundary constraints, reactions, pressure load, and failure output behavior.
