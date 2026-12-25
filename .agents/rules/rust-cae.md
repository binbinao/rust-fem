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

## Scope & Non-Goals (Phase 1) and Roadmap
Phase 1 focuses strictly on verified linear elasticity (Tri3, Quad4, Tet4, Hex8, plane stress/strain & 3D isotropic elasticity, Gmsh 2.2 ASCII, VTU + JSON output). Do not build speculative nonlinear or contact solvers prematurely.

Roadmap:
1. **Phase 1 (current):** Linear elastic solver, verification benchmarks, and cross-oracle testing.
2. **Phase 2:** Material and geometric nonlinearity — J2 plasticity, Neo-Hookean hyperelasticity, Newton–Raphson iteration with consistent tangent operators and line search.
3. **Phase 3:** Damage mechanics and phase-field fracture.
4. **Phase 4:** Contact mechanics, shell elements, and HPC/performance optimization.
