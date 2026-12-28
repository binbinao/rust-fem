# 4B-02: Quad4 MITC4 flat-facet shell element kernel

**Status:** resolved

**Blocked by:** 4B-01

**What to build:**
Implement the local-frame construction, planarity validation, Quad4 MITC4 Reissner–Mindlin element stiffness, uniform shell-pressure nodal load, and internal Gauss energy/resultant evaluation for linear small-displacement shells with 6 DOF/node (3 global translations + 3 global rotations).

**Acceptance criteria:**
- [x] Local frame/normal follows Quad4 node ordering by right-hand rule; positive `shell.pressure` acts along local normal; folded adjacent planar elements transform global rotations correctly.
- [x] Elements with out-of-plane deviation above `1e-6 * characteristic size` return structured `FemError::Mesh` with element id/deviation; degenerate/Jacobian-nonpositive elements use existing error rules (never `abs`).
- [x] MITC4 assumed transverse shear, 2×2 in-plane Gauss, 3-point Gauss–Legendre through thickness, 5/6 shear correction, plane-stress linear elasticity, and fixed internal drilling stabilization are implemented.
- [x] Element tests cover all 6 rigid-body modes (zero strain energy), membrane patch, pure bending patch, symmetry/SPD, drilling stabilization not polluting structural modes, and pressure load resultant equilibrium.
- [x] No global solver/CLI changes in this ticket; tests use element-level and comparable public APIs.

## Resolution (4B-02)

- Implemented `src/element/shell_quad4.rs`: right-hand-rule flat-facet `ShellFrame`/`shell_frame`, rejecting wrong coordinate counts, non-finite coordinates, degenerate or non-positive local Jacobians (including concave corners, never `abs`), non-planar elements above `1e-6 * characteristic_size`, and wrong material/thickness inputs with structured errors.
- Implemented the Quad4 MITC4 Reissner–Mindlin kernel: 6-DOF/node node-interleaved layout, plane-stress 5x5 constitutive block, 2x2 in-plane Gauss with unit weights folded into `det_j`, MITC4 assumed covariant edge-midpoint shear, 3-point Gauss–Legendre through-thickness integration with `5/6` shear correction, fixed drilling stabilization (`1e-4 * G * t`), a shared `integrate_thickness` path for stiffness and stress-resultant/energy evaluation, and consistent uniform `shell.pressure` nodal loads along the element normal.
- `tests/shell_element_kernel.rs` covers local frames/normals, planarity and structured degenerate errors, all six rigid-body modes, membrane/bending/transverse-shear patches, symmetry/SPD, drilling non-pollution, pressure equilibrium, and kernel validation. No global solver/CLI changes were made.
