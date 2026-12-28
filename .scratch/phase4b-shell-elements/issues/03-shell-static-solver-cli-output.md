# 4B-03: Shell static solver, loads, CLI, and result output

**Status:** resolved

**Blocked by:** 4B-02

**What to build:**
Integrate the shell element with Phase 4A's variable-DOF layout, CSR/solver, and shared workspace; apply 6-DOF Dirichlet constraints, 3-component nodal forces, and uniform shell pressure; recover reactions; dispatch shell cases through the CLI and write final-step VTU/JSON output.

**Acceptance criteria:**
- [x] `ShellAnalysisResult` solves linear shell cases using 6 DOF/node, supports node/group Dirichlet components `0..5`, nodal forces, and uniform `shell.pressure`, and recovers reactions with existing free-DOF elimination semantics.
- [x] CLI dispatches `material.kind = "Shell"` cases, prints the base report plus shell summary, writes VTU `Displacement`/`Rotation` point data and JSON `u_full`/`reaction_sum`/`n_free_dof` plus shell metadata; no `NodalVonMises`/stress-resultant fields.
- [x] Unsupported shell meshes/materials/loads fail before writing outputs; non-zero exit on failure and no partial files.
- [x] Existing linear/nonlinear/phase-field CLI/VTU/JSON outputs remain unchanged.
- [x] Integration tests cover a simple cantilever/plate shell case, boundary constraints, reactions, pressure load, and failure output behavior.

## Resolution (4B-03)

- Implemented `ShellStaticAnalysis` in `src/analysis/shell.rs` on the shared `FemWorkspace` 6-DOF cell layout, `DofMap`, CSR pattern, SPD solver, and free-DOF reaction recovery; supports group/node Dirichlet components `0..5`, 3-component nodal forces, uniform `shell.pressure`, and contract-validated `ShellAnalysisResult`.
- Added shell CLI dispatch in `src/main.rs`, flattened report plus shell summary (`ShellCliReport`), VTU `Displacement`/`Rotation` point data only, and JSON `u_full`/`reaction_sum`/`n_free_dof`/`shell` metadata.
- Unsupported shell meshes/materials/loads fail validation before any output is written; `run` writes VTU/JSON only after a successful solve, and failures exit non-zero with no partial files. Existing linear, nonlinear, and phase-field CLI/VTU/JSON outputs are unchanged.
- `tests/shell_static_solver.rs` covers cantilever/nodal-force and pressure cases, group/node Dirichlet components including rotations, reactions, CLI/VTU/JSON contracts, and failure/no-partial-output paths.
