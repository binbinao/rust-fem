# rust-fem Phase 4B — Linear Quad4 MITC4 Shell Elements Spec

**Status:** ready-for-agent

## Problem Statement

rust-fem currently supports only 2/3-DOF continuum elements (Tri3, Quad4, Tet4, Hex8). It has no shell kinematics, rotational DOFs, thickness integration, or shell load/result contract. Engineers need a verified linear small-displacement shell capability that is independent of the existing continuum solvers and ready for later contact/nonlinear extensions.

## Solution

Add a CLI-only linear Reissner–Mindlin flat-facet Quad4 MITC4 shell analysis:

- 6 DOF per node (3 global translations + 3 global rotations), with small drilling-rotation stabilization.
- Single isotropic linear-elastic layer with thickness; plane-stress material behavior; MITC4 assumed transverse shear; 2×2 in-plane Gauss and 3-point Gauss–Legendre through thickness; shear correction factor 5/6.
- `material.kind = "Shell"` plus required top-level `shell.thickness`; 3D coordinates on a topological-dimension-2 Quad4 surface mesh.
- Linear static solve with Dirichlet/nodal-force/uniform shell-pressure loads; results via CLI/VTU/JSON.
- Verification benchmarks including rigid-body modes, membrane/bending patch tests, simply supported plate analytic solution, shear-locking convergence, MMS convergence, and an independent Python cross-oracle.
- Safe GUI rejection and runnable example/operation guide.

## User Stories

1. As a user, I can open a `case.json` with `material.kind = "Shell"`, E/ν, `shell.thickness`, and a Quad4 surface mesh in 3D coordinates, run the CLI, and obtain displacement and rotation results.
2. As a user, I can apply 3-component nodal forces, uniform normal `shell.pressure`, and Dirichlet constraints to components 0..5 (translations 0..2, global rotations 3..5).
3. As a user, I get clear stable validation/mesh errors for unsupported material models, missing/invalid shell thickness, non-Quad4 shell meshes, out-of-range components, shell pressure overflow, warped/non-planar elements, or unsupported loads.
4. As an analyst, I can verify membrane and bending response against patch tests and a simply supported plate benchmark, and verify that a slender shell does not exhibit shear locking.
5. As a maintainer, I can see VTU `Displacement` and `Rotation` point data and JSON `u_full`/`reaction_forces` for a converged shell case.
6. As a GUI user, opening a shell `case.json` is safely rejected with a diagnostic and CLI guidance, leaving the current project unchanged.
7. As a developer, shell capabilities use Phase 4A's shared workspace/topology/variable-DOF seams rather than duplicating them.

## Implementation Decisions

### Scope and configuration

- Phase 4B shell is **linear small-displacement** flat-facet Reissner–Mindlin **Quad4 MITC4** only.
- `material.model` must be `LinearElastic` (or omitted default); `material.kind` is the new `Shell` kind. Any J2/Neo-Hookean/Phase-Field material with `Shell`, or `shell` block without `kind = "Shell"`, is rejected with stable validation codes.
- `shell` block:
  - `thickness`: required, finite, positive; single isotropic layer.
  - `pressure`: optional, finite, default 0.0; uniform normal pressure over all shell mid-surface elements. Positive pressure acts along each element's local positive normal (Quad4 node ordering by right-hand rule). No automatic normal flipping/repair.
- Shell mesh domain cells are `Quad4` with `Mesh.dim = 2` and full 3D reference node coordinates; existing 2D continuum `z = 0` restrictions do not apply on the shell path. Mixed/incompatible domain cells or missing shell domain cells are rejected.
- Reject nonzero `body_force`, non-empty `surface_tractions`, `fracture`, and `contact` on shell cases via stable validation errors. Supported loads are `nodal_forces` (3 global translation components) and uniform `shell.pressure`.
- `dirichlet.components` for shell accepts `0..5`; `0..2` are global translations, `3..5` are global rotations. Group/node targeting follows existing Physical Group/node resolution.
- GUI: safely reject shell configs before modifying current project or writing files; keep current linear GUI regression and Phase 2/3 rejection behavior.

### Shell geometry and local frames

- Each Quad4 is a flat facet. Local axes are constructed from element node geometry/node ordering and a right-hand-rule normal; local positive normal defines `shell.pressure` direction.
- Planarity check: maximum out-of-plane deviation of the four nodes from the element reference plane must not exceed `1e-6 * element characteristic size`; otherwise return `FemError::Mesh` including element id/deviation. Do not silently flatten.
- Adjacent elements may form folded plates or arbitrary spatial orientations; global nodal rotations are 3 components per node, transformed element-by-element into local/global frames. No node-level normal averaging is required for the first version.
- Degenerate/zero-area/inverted Jacobian elements return existing structured errors; never mask `det_j` with `abs`.

### Element formulation and integration

- Reissner–Mindlin kinematics with 6 DOF/node `[u_x,u_y,u_z,θ_x,θ_y,θ_z]` in global coordinates.
- Quad4 MITC4 assumed transverse shear interpolation to avoid shear locking; membrane and bending use full 2×2 in-plane Gauss integration.
- Through-thickness integration uses 3-point Gauss–Legendre; transverse shear correction factor is `5/6`.
- Single-layer plane-stress isotropic linear elasticity; thickness `t` and E/ν define membrane/bending/shear resultants.
- Drilling rotation stabilization uses a small internally fixed, element-scale-normalized stiffness (no user configuration) to remove the zero-energy local normal rotation mode without changing rigid-body modes or membrane/bending patch responses.
- Stiffness matrices are symmetric; assembly uses Phase 4A sparse pattern/solver paths.

### Result and CLI contract

- New public `ShellAnalysisResult` (or equivalent named shell result type):
  - `report: AnalysisReport` with `n_total_dof = 6 * n_nodes`, `n_free_dof` from constrained 6-DOF system; max displacement norm uses translation magnitude (and rotations reported separately if summary includes them).
  - `u_full: Vec<f64>` and `reaction_forces: Vec<f64>` length `6 * n_nodes`, node-interleaved `[ux,uy,uz,θx,θy,θz]`.
- Stdout prints the base analysis report plus shell solve summary (shell element count, 6-DOF counts, final residual).
- VTU final step writes `Displacement` (3-component) and `Rotation` (3-component) point data.
- JSON final output writes `u_full`, `reaction_sum`, `n_free_dof`, and shell result metadata; no `NodalVonMises`, stress resultants, or shell internal-force fields in v1.
- Failed validation/solve exits non-zero and writes no partial output; existing linear/nonlinear/phase-field output contracts remain unchanged.
- Stable validation codes include `SHELL_CONFIG_INVALID`, `SHELL_NOT_APPLICABLE`, `SHELL_MESH_UNSUPPORTED`, and `SHELL_LOAD_UNSUPPORTED` (exact code strings may be refined consistently in implementation and tests).

### Verification contract

- Unit/element tests: rigid translation/rotation modes (all 6 rigid modes, zero strain energy), membrane patch (uniaxial/biaxial), pure bending patch, symmetry/SPD, drilling stabilization non-pollution of structural modes, pressure equivalent nodal load equilibrium.
- Analytical/benchmarks: simply supported square plate under uniform pressure vs Navier analytic solution; slender cantilever/plate convergence showing no shear locking; patch/convergence tests; shell MMS convergence bands on a flat plate.
- Python cross-oracle: extend existing independent oracle with a small Quad4 MITC4 reference for membrane/bending patch (or plate analytic response) and compare Rust CLI/API within explicit tolerances.
- GUI: shell-open rejection + existing linear workflow regression; no GPU/Gmsh requirement in default tests.

## Testing Decisions

- Tests exercise public `CaseConfig`, validation, shell solver API, CLI stdout/VTU/JSON; element-level tests exercise local-frame/stiffness/load calculations.
- Use `approx` tolerances for all floating-point assertions; no `assert_eq!` on floats.
- Default tests must be fast and require no GPU or Gmsh; meshes are generated/committed fixtures.
- Verify failure paths: validation errors, warped Quad4 mesh error, non-positive thickness, unsupported loads/material/contact/fracture, no partial files.
- Existing Phase 1–3 and 4A tests plus Python oracle must remain green.

## Out of Scope

- Tri3 shell elements, curved/warped shell elements, geometric nonlinearity/large rotations, material plasticity/damage in shells.
- Laminated/composite shells, multiple layers, offsets/section integration beyond single homogeneous thickness.
- Shell–solid coupling, shell contact, shell phase-field fracture.
- Shell stress resultants / internal-force output fields, GUI shell editing/visualization.
- 6-DOF non-shell continuum models or generic mixed elements.

## Further Notes

- Depends on Phase 4A's shared workspace/kernel, CSR/solver, `MeshTopology`, and generalized variable-DOF `DofMap`; do not duplicate those internals.
- Use `GLOSSARY.md` terms (`Shell Element`, `Flat Facet Shell`, `MITC4`, `Drilling Rotation`, `Shell Pressure`) and ADR-0012.
- Example target: `examples/shell_plate_quad4/` with generated Quad4 surface mesh (3D coords), `case.json`, README and Chinese operation guide; update root/example index docs.
