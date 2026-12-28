---
description: Rust FEM solver numerical correctness rules
trigger: always_on
alwaysApply: true
---

# Rust CAE / FEM Solver Rules

## Numerical & Element Conventions
- **Float assertions:** Always compare floats with explicit tolerances via `approx` (`assert_relative_eq!` / `assert_abs_diff_eq!`). Never use `assert_eq!` on floating-point results.
- **Jacobian positivity:** Never take `abs(det_j)` or `.abs()` to mask inverted elements. Any quadrature point with `det_j <= 1e-14` (or area/volume scaling non-positive) must return an error (`FemError::NegativeJacobian` or `FemError::Mesh`).
- **Dirichlet constraints:** Apply Dirichlet boundary conditions via Free-DOF elimination only (homogeneous or prescribed non-zero values solved on the free block; reactions recovered from `K u - f`). Do not use penalty springs for essential BCs.
- **Voigt & DOF conventions:**
  - Engineering shear strain convention: $\gamma_{xy} = 2\varepsilon_{xy}$ (traction/shear stress $\tau_{xy}$ pairs with $\gamma_{xy}$).
  - 2D stress/strain Voigt order: $[\varepsilon_{xx}, \varepsilon_{yy}, \gamma_{xy}]$ / $[\sigma_{xx}, \sigma_{yy}, \tau_{xy}]$.
  - 3D Voigt order: $[\varepsilon_{xx}, \varepsilon_{yy}, \varepsilon_{zz}, \gamma_{xy}, \gamma_{yz}, \gamma_{zx}]$.
  - Nodal DOFs are node-interleaved (`dof = node * dim + comp`), never component-blocked.

## Verification Quality Gates
Before claiming any element, material, assembly, or boundary-condition change is complete, all of the following must pass:
- `cargo fmt --all -- --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test` — including rigid-body mode tests, patch tests, analytical Lamé/uniaxial benchmarks, and MMS $L_2$/$H_1$ convergence rate bands.
- For load, assembly, constitutive, or element formulation changes, also run the independent Python cross-oracle:
  `uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py`

## Scope & Non-Goals and Roadmap
Phase 3 is complete for verified linear elasticity, nonlinear static analysis, and small-strain quasi-static phase-field fracture (Tri3, Quad4, Tet4, Hex8, plane strain/stress & 3D linear elasticity, J2 plasticity, Neo-Hookean hyperelasticity, AT2 phase-field fracture with volumetric-deviatoric split, history field, staggered solving, adaptive load stepping/cutback, Gmsh 2.2 ASCII, VTU + JSON output). Phase 4A establishes the shared performance foundation while preserving Phase 1–3 behavior: shared `FemWorkspace`/element kernel, deterministic CSR sparse pattern + symbolic LLT reuse, `rayon` parallel assembly/residual, `MeshTopology` with unified boundary integration, variable per-node DOF layout, and an opt-in core benchmark harness. Do not build speculative shell or contact solvers prematurely; those remain Phase 4B/4C.

Roadmap:
1. **Phase 1 (complete):** Linear elastic solver, verification benchmarks, and cross-oracle testing.
2. **Phase 2 (complete):** Material and geometric nonlinearity — J2 plasticity, Neo-Hookean hyperelasticity, adaptive load stepping, Newton–Raphson iteration with consistent tangent operators, line search, cutback, nonlinear CLI/output, and independent nonlinear cross-oracle testing.
3. **Phase 3 (complete):** Phase-field fracture — AT2 model, volumetric-deviatoric split, history field, initial crack binding, staggered solver with adaptive load stepping/cutback, CLI/output, verification/benchmarks, independent cross-oracle, and examples/docs.
4. **Phase 4A (complete):** Performance foundation — shared `FemWorkspace`/element kernel, deterministic CSR + symbolic LLT reuse, `rayon` parallel assembly, `MeshTopology` with unified boundary integration, variable DOF layout, and opt-in benchmark harness.
5. **Phase 4B (remaining):** Shell elements — Quad4 MITC4 flat-facet shell with 6 DOF/node, shell solver/CLI/output, verification, and examples.
6. **Phase 4C (remaining):** Contact mechanics — penalty NTS contact with active-set Newton, contact CLI/output, verification, and examples.
