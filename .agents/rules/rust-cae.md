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
  - Shell analyses use 6 node-interleaved DOFs per node: `dof = node * 6 + comp` for `[u_x, u_y, u_z, θ_x, θ_y, θ_z]` (global translations `0..2`, global rotations `3..5`).

## Verification Quality Gates
Before claiming any element, material, assembly, or boundary-condition change is complete, all of the following must pass:
- `cargo fmt --all -- --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test` — including rigid-body mode tests, patch tests, analytical Lamé/uniaxial benchmarks, and MMS $L_2$/$H_1$ convergence rate bands.
- For load, assembly, constitutive, or element formulation changes, also run the independent Python cross-oracle:
  `uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py`

## Scope & Non-Goals and Roadmap
Phase 1–3 are complete for verified linear elasticity, nonlinear static analysis, and small-strain quasi-static phase-field fracture (Tri3, Quad4, Tet4, Hex8, plane strain/stress & 3D linear elasticity, J2 plasticity, Neo-Hookean hyperelasticity, AT2 phase-field fracture with volumetric-deviatoric split, history field, staggered solving, adaptive load stepping/cutback, Gmsh 2.2 ASCII, VTU + JSON output). Phase 4A established the shared performance foundation while preserving Phase 1–3 behavior: shared `FemWorkspace`/element kernel, deterministic CSR sparse pattern + symbolic LLT reuse, `rayon` parallel assembly/residual, `MeshTopology` with unified boundary integration, variable per-node DOF layout, and an opt-in core benchmark harness. Phase 4B is complete for CLI-only linear small-displacement flat-facet Reissner–Mindlin Quad4 MITC4 shells: 6 DOF/node, single isotropic layer thickness, MITC4 assumed transverse shear, 2×2 in-plane Gauss and 3-point through-thickness Gauss–Legendre with shear correction 5/6, drilling-rotation stabilization, `shell.pressure` and 3-component nodal-force loads, stable `SHELL_*` validation codes, VTU `Displacement`/`Rotation` and JSON `u_full`/`reaction_sum`/`shell` metadata, verification benchmarks (rigid modes, patches, Navier plate, shear-locking convergence, MMS), independent Python shell oracle, CLI-only GUI rejection, and the `shell_plate_quad4` example/docs. Phase 4C is complete and current for CLI-only small-strain frictionless small-sliding penalty NTS contact: explicit master/slave boundary Physical Group pairs (distinct, non-empty `dim - 1` groups), explicit finite positive `penalty_stiffness` or automatic $k_n = 10 E_{\text{ref}}/h_{\text{ref}}$, `LinearElastic`/`J2Plasticity` support, reference-geometry topology/AABB/NTS projection, active-set Newton on the Phase 2 load-stepping/cutback path, stable `CONTACT_*` validation codes, CLI/VTU `ContactPressure`/JSON `nodal_contact_pressure`+`contact` output, verification benchmarks and independent Python contact oracle, CLI-only GUI rejection, and `contact_compression_2d`/`contact_compression_3d` example/docs. Do not build speculative contact extensions (friction/stick-slip, finite sliding/updated geometry, self-contact/automatic pairing, Lagrange/ALM/mortar, contact with Neo-Hookean/phase-field/shell, J2 PlaneStress contact) or unsupported shell extensions (Tri3 shells, warped/curved shells, geometric nonlinearity, laminated/composite shells, shell–solid coupling, shell contact, shell fracture, shell stress-resultant output) prematurely.

Roadmap:
1. **Phase 1 (complete):** Linear elastic solver, verification benchmarks, and cross-oracle testing.
2. **Phase 2 (complete):** Material and geometric nonlinearity — J2 plasticity, Neo-Hookean hyperelasticity, adaptive load stepping, Newton–Raphson iteration with consistent tangent operators, line search, cutback, nonlinear CLI/output, and independent nonlinear cross-oracle testing.
3. **Phase 3 (complete):** Phase-field fracture — AT2 model, volumetric-deviatoric split, history field, initial crack binding, staggered solver with adaptive load stepping/cutback, CLI/output, verification/benchmarks, independent cross-oracle, and examples/docs.
4. **Phase 4A (complete):** Performance foundation — shared `FemWorkspace`/element kernel, deterministic CSR + symbolic LLT reuse, `rayon` parallel assembly, `MeshTopology` with unified boundary integration, variable DOF layout, and opt-in benchmark harness.
5. **Phase 4B (complete):** Shell elements — Quad4 MITC4 flat-facet shell with 6 DOF/node, single-layer isotropic thickness, shell solver/CLI/VTU/JSON output, verification benchmarks and independent Python shell oracle, CLI-only GUI rejection, and `shell_plate_quad4` example/docs.
6. **Phase 4C (complete):** Contact mechanics — small-strain frictionless penalty NTS contact with active-set Newton, explicit master/slave boundary pair configuration and automatic/explicit penalty, `LinearElastic`/`J2Plasticity` support, CLI/VTU/JSON contact output, verification benchmarks, independent Python contact oracle, CLI-only GUI rejection, and `contact_compression_2d`/`contact_compression_3d` examples/docs.
