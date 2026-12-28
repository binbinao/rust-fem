# 4B-02: Quad4 MITC4 flat-facet shell element kernel

**Status:** ready-for-agent

**Blocked by:** 4B-01

**What to build:**
Implement the local-frame construction, planarity validation, Quad4 MITC4 Reissner–Mindlin element stiffness, uniform shell-pressure nodal load, and internal Gauss energy/resultant evaluation for linear small-displacement shells with 6 DOF/node (3 global translations + 3 global rotations).

**Acceptance criteria:**
- [ ] Local frame/normal follows Quad4 node ordering by right-hand rule; positive `shell.pressure` acts along local normal; folded adjacent planar elements transform global rotations correctly.
- [ ] Elements with out-of-plane deviation above `1e-6 * characteristic size` return structured `FemError::Mesh` with element id/deviation; degenerate/Jacobian-nonpositive elements use existing error rules (never `abs`).
- [ ] MITC4 assumed transverse shear, 2×2 in-plane Gauss, 3-point Gauss–Legendre through thickness, 5/6 shear correction, plane-stress linear elasticity, and fixed internal drilling stabilization are implemented.
- [ ] Element tests cover all 6 rigid-body modes (zero strain energy), membrane patch, pure bending patch, symmetry/SPD, drilling stabilization not polluting structural modes, and pressure load resultant equilibrium.
- [ ] No global solver/CLI changes in this ticket; tests use element-level and comparable public APIs.
