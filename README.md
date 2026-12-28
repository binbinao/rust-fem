# rust-fem

A verified 2D/3D linear-elastic and nonlinear static finite element solver written in Rust.

## Capabilities

- **Finite elements:** Tri3 (CST), Quad4 (bilinear isoparametric, 2×2 Gauss quadrature), Tet4 (constant strain), and Hex8 (trilinear isoparametric, 2×2×2 Gauss quadrature).
- **Constitutive models:**
  - **Linear elasticity (Phase 1):** Isotropic linear elasticity in `PlaneStress`, `PlaneStrain`, and `ThreeDimensional` formulations (`youngs_modulus > 0`; Poisson ratio `-1 < nu < 0.5` for `PlaneStrain` and `ThreeDimensional`, and `-1 < nu < 1` for `PlaneStress`).
  - **J2 Plasticity (Phase 2):** Small-strain, rate-independent von Mises plasticity with linear isotropic hardening, radial return mapping, and consistent algorithmic tangent (gives Newton quadratic convergence). Supports `PlaneStrain` (Tri3/Quad4) and `ThreeDimensional` (Tet4/Hex8); `hardening_modulus = 0` gives ideal plasticity. Nonlinear `PlaneStress` is rejected.
  - **Neo-Hookean Hyperelasticity (Phase 2):** Compressible Total Lagrangian finite-strain hyperelasticity with standard energy $W = \frac{\mu}{2}(\operatorname{tr} C - 3) - \mu \ln J + \frac{\lambda}{2}(\ln J)^2$, Cauchy stress, and consistent tangent including material and geometric contributions. Supports `PlaneStrain` and `ThreeDimensional`; rejects non-finite states or $\det F \le 10^{-14}$ without masking inverted elements.
- **Nonlinear static analysis (Phase 2):** Load-controlled proportional loading scales all external loads (surface tractions, nodal forces, body forces) and non-zero prescribed Dirichlet values by a load factor $\lambda: 0 \to 1$ using Dead Loads on the reference configuration; homogeneous zero constraints remain zero. The solver uses adaptive load stepping, Newton–Raphson with backtracking line search, cutback to the last converged displacement/material state on failure, and structured errors containing load factor, iteration/cutback counts, residual, and cause. Material history is committed only after a load step converges. Failure returns an error and writes no VTU/JSON; the CLI exits non-zero.
- **Mesh input:** Self-contained Gmsh 2.2 ASCII parser (`.msh`) with named physical groups (`$PhysicalNames`) for boundary conditions and domain cells, including 0-dimensional physical point groups.
- **Assembly & solver:** Sparse symmetric assembly with `faer` sparse Cholesky factorization on Free-DOF eliminated systems, non-zero prescribed Dirichlet values, body forces, boundary `Line2`/`Tri3`/`Quad4` surface tractions, and point nodal forces. Nonlinear solves use the same Free-DOF elimination and direct linear solve on the consistent tangent; reactions are recovered as $F_{\mathrm{int}} - F_{\mathrm{ext}}$ on constrained DOFs.
- **Verification & diagnostics:**
  - Phase 1 regressions: rigid-body translation/rotation tests, patch tests, uniaxial tension and Lamé thick-cylinder analytical benchmarks, and Method of Manufactured Solutions (MMS) $L_2$/$H_1$ convergence bands.
  - Phase 2 nonlinear checks: J2 uniaxial loading/unloading/reloading and ideal plasticity, linear-hardening material-point benchmarks, Neo-Hookean uniaxial tension/compression analytical response and rigid-rotation objectivity, consistent-tangent finite-difference checks, Newton convergence, line search/cutback state rollback, all supported element/dimension combinations, nonlinear patch/MMS convergence, and CLI/VTU/JSON contracts.
  - Global force equilibrium verification and support reaction recovery (`reaction_sum`).
  - Independent Python reference FEM cross-oracle (`scripts/oracle/verify_oracle.py`).
- **Outputs:**
  - Linear: JSON `AnalysisReport` on stdout, optional `.vtu` visualization output with reference-configuration nodes, `Displacement` and `NodalVonMises` (ParaView-ready), and optional full nodal displacement JSON export.
  - Nonlinear: stdout JSON extends the `AnalysisReport` fields with `n_load_steps`, `n_newton_iterations`, `n_cutbacks`, `final_load_factor`, and `load_steps` (per converged step: `load_factor`, `iterations`, `relative_residual`, `displacement_increment_norm`, `max_displacement_norm`). The final converged state is written to VTU with reference-configuration nodes, total `Displacement`, `NodalVonMises` (Cauchy stress for finite strain), and—for J2—`EquivalentPlasticStrain`. Optional `output_json` preserves `u_full`, `reaction_sum`, and `n_free_dof`, and adds `nodal_equivalent_plastic_strain` for J2.
- **Desktop GUI (`rust-fem Pre-Post`):** Phase 1 linear workflow is preserved (open, edit, save, Check Model, Solve, Results, node probe). In Phase 2 the GUI remains linear-only: opening a nonlinear `case.json` (`material.model` = `J2Plasticity` or `NeoHookean`) displays a diagnostic telling the user to run it with the CLI and leaves the current project unchanged. Nonlinear material editing, solving, and visualization are not provided in the GUI.

## Quickstart (CLI)

Build and run a linear case from the repository root:

```bash
cargo run --release --locked -- examples/cantilever_q4/case.json
```

Run the Phase 2 nonlinear examples:

```bash
cargo run --release --locked -- examples/cantilever_plastic_2d/case.json
cargo run --release --locked -- examples/block_hyperelastic_3d/case.json
```

Or use the compiled binary directly:

```bash
cargo build --release --locked
./target/release/rust-fem examples/cantilever_q4/case.json
```

Relative paths in `case.json` (`mesh_path`, `output_vtu`, `output_json`) are resolved relative to the directory containing `case.json`. The CLI dispatches automatically by `material.model`: `LinearElastic` (or omitted `model`) uses the linear path; `J2Plasticity` and `NeoHookean` use the nonlinear path.

## JSON Case Schema

A Phase 1 linear case remains compatible without `material.model` or `nonlinear`:

```json
{
  "mesh_path": "mesh.msh",
  "material": {
    "youngs_modulus": 200000000000.0,
    "poisson_ratio": 0.3,
    "kind": "PlaneStress"
  },
  "dirichlet": [
    { "group": "left", "components": [0, 1], "value": 0.0 },
    { "node": 0, "components": [0], "value": 0.0 }
  ],
  "surface_tractions": [
    { "group": "right", "traction": [0.0, -1000000.0, 0.0] }
  ],
  "nodal_forces": [
    { "node": 17, "force": [1000.0, 0.0, 0.0] }
  ],
  "body_force": [0.0, 0.0, 0.0],
  "output_vtu": "cantilever_out.vtu",
  "output_json": "result.json"
}
```

A Phase 2 nonlinear case selects `material.model` and optionally overrides the `nonlinear` solver block:

```json
{
  "mesh_path": "mesh.msh",
  "material": {
    "model": "J2Plasticity",
    "youngs_modulus": 200000000000.0,
    "poisson_ratio": 0.3,
    "kind": "PlaneStrain",
    "yield_stress": 250000000.0,
    "hardening_modulus": 10000000000.0
  },
  "nonlinear": {
    "initial_increment": 0.1,
    "min_increment": 0.0001,
    "max_increment": 0.25,
    "max_iterations": 25,
    "residual_tolerance": 1e-8,
    "displacement_tolerance": 1e-8,
    "max_steps": 1000
  },
  "dirichlet": [
    { "group": "left", "components": [0, 1] }
  ],
  "surface_tractions": [
    { "group": "right", "traction": [0.0, -25000000.0, 0.0] }
  ],
  "nodal_forces": [],
  "body_force": [0.0, 0.0, 0.0],
  "output_vtu": "cantilever_plastic_out.vtu",
  "output_json": "cantilever_plastic_out.json"
}
```

Material and nonlinear notes:
- `material.model` is `"LinearElastic"` (default when omitted; omitted when serializing linear materials), `"J2Plasticity"`, or `"NeoHookean"`.
- `J2Plasticity` requires `yield_stress` (finite, `> 0`) and `hardening_modulus` (finite, `>= 0`; `0` = ideal plasticity) in addition to `youngs_modulus`, `poisson_ratio`, and `kind`. Missing or invalid J2 parameters are reported during `validate` with stable codes `MATERIAL_YIELD_STRESS_INVALID` / `MATERIAL_HARDENING_MODULUS_INVALID`.
- `NeoHookean` reuses `youngs_modulus`, `poisson_ratio`, and `kind`; no additional material parameters are needed.
- Nonlinear materials accept `kind` = `"PlaneStrain"` or `"ThreeDimensional"`. `"PlaneStress"` is rejected with `MATERIAL_MODEL_KIND_UNSUPPORTED`.
- `nonlinear` is optional; omitted fields use defaults `initial_increment = 0.1`, `min_increment = 1e-4`, `max_increment = 0.25`, `max_iterations = 25`, `residual_tolerance = 1e-8`, `displacement_tolerance = 1e-8`, `max_steps = 1000`.
- Validation requires `0 < min_increment <= initial_increment <= max_increment <= 1`, `max_iterations >= 1`, `max_steps >= 1`, and finite tolerances `> 0`; violations report `NONLINEAR_CONFIG_INVALID`. Supplying a `nonlinear` block with a `LinearElastic` material reports `NONLINEAR_CONFIG_NOT_APPLICABLE`. Validation collects all issues instead of failing fast.
- Nonlinear loads are Dead Loads scaled by the load factor from 0 to 1; non-zero prescribed Dirichlet values are scaled by the same load factor, and zero Dirichlet values stay zero.
- `"kind"` must be one of `"PlaneStress"`, `"PlaneStrain"`, or `"ThreeDimensional"`, with Poisson ratio in `(-1, 0.5)` for `PlaneStrain`/`ThreeDimensional` and `(-1, 1)` for `PlaneStress`.
- Each `dirichlet` entry specifies either `"group"` (physical group name or numeric tag string) or `"node"` (0-based node index), plus constrained `components` (`0` = x, `1` = y, `2` = z) and optional `"value"` (defaults to `0.0`). Group names resolve to a single `(dimension, tag)` entry (preferring `mesh.dim - 1` boundaries if a name is shared across dimensions, and never unioning across dimensions). A named non-domain group must have `group_dim < mesh.dim` (domain volume groups are rejected to prevent accidental whole-volume pinning); dimension-0 `Physical Point` groups resolve to their `Point` cells' nodes. Numeric tag strings search `dim - 1` boundary cells first and fall back to dimension-0 `Point` cells only if no `dim - 1` cells carry that tag.
- The solver expects SI/metre-scale geometry consistent with the `det_j > 1e-14` Jacobian guard: micro- or nano-scale meshes expressed in metres (where element Jacobian determinants fall below `1e-14`) should be scaled to micrometres or similar length units.
- `output_json` (optional) for linear cases writes `{ "u_full": [...], "reaction_sum": [...], "n_free_dof": ... }` with node-interleaved full displacement vector `u_full` of length `n_nodes * dim`. For J2 nonlinear cases it also writes `nodal_equivalent_plastic_strain`; Neo-Hookean omits that key.

See [`examples/README.md`](examples/README.md) for the example index and per-case operation guides: `examples/cantilever_q4/` (2D Quad4 linear cantilever), `examples/cantilever_3d/` (3D Hex8 linear cantilever), `examples/cantilever_plastic_2d/` (2D PlaneStrain Quad4 J2 plasticity), and `examples/block_hyperelastic_3d/` (3D Hex8 Neo-Hookean large deformation); all include a committed `mesh.msh`, `mesh.geo`, `case.json`, `README.md`, and `操作说明.md`.

## Testing & Cross-Oracle Verification

Run formatting, linting, and the Rust test suite:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Default tests do not depend on a GPU or on Gmsh.

Run the independent Python cross-oracle (uses only `numpy` and `scipy.sparse.linalg.spsolve`, parses `.msh` independently, and compares against the release Rust binary):

```bash
uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py
```

The oracle covers the Phase 1 linear Q4/Tri3 reference cases (nodal displacements and reaction sums to `< 1e-8` relative error, keeping the existing linear assertions) and the Phase 2 nonlinear reference checks: an independent Python J2 linear-isotropic-hardening return-mapping reference for uniaxial loading/unloading/reloading cycles and an independent Neo-Hookean uniaxial analytical reference, cross-compared with Rust results at explicit tolerances; any mismatch makes the script exit non-zero.

## Roadmap

1. **Phase 1 (complete):** Linear elasticity (Tri3, Quad4, Tet4, Hex8), analytic benchmarks, MMS convergence, and Python cross-oracle verification.
2. **Phase 2 (current):** Material and geometric nonlinearity — J2 plasticity and Neo-Hookean hyperelasticity on Tri3/Quad4/Tet4/Hex8 in `PlaneStrain` and `ThreeDimensional`, adaptive load stepping, Newton–Raphson with consistent tangents, line search, cutback and structured failure diagnostics, nonlinear CLI/VTU/JSON output, GUI safe rejection of nonlinear cases, independent Python nonlinear oracle, and runnable examples.
3. **Phase 3:** Damage mechanics and phase-field fracture.
4. **Phase 4:** Contact mechanics, shell elements, and performance / HPC scaling.
