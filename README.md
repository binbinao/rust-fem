# rust-fem

A verified 2D/3D linear-elastic, linear shell, small-strain contact, and nonlinear static finite element solver written in Rust.

## Capabilities

- **Finite elements:** Tri3 (CST), Quad4 (bilinear isoparametric, 2×2 Gauss quadrature), Tet4 (constant strain), Hex8 (trilinear isoparametric, 2×2×2 Gauss quadrature), and Quad4 MITC4 flat-facet shell elements (6 DOF/node, linear small-displacement, `material.kind = "Shell"`).
- **Constitutive models:**
  - **Linear elasticity (Phase 1):** Isotropic linear elasticity in `PlaneStress`, `PlaneStrain`, and `ThreeDimensional` formulations (`youngs_modulus > 0`; Poisson ratio `-1 < nu < 0.5` for `PlaneStrain` and `ThreeDimensional`, and `-1 < nu < 1` for `PlaneStress`).
  - **J2 Plasticity (Phase 2):** Small-strain, rate-independent von Mises plasticity with linear isotropic hardening, radial return mapping, and consistent algorithmic tangent (gives Newton quadratic convergence). Supports `PlaneStrain` (Tri3/Quad4) and `ThreeDimensional` (Tet4/Hex8); `hardening_modulus = 0` gives ideal plasticity. Nonlinear `PlaneStress` is rejected.
  - **Neo-Hookean Hyperelasticity (Phase 2):** Compressible Total Lagrangian finite-strain hyperelasticity with standard energy $W = \frac{\mu}{2}(\operatorname{tr} C - 3) - \mu \ln J + \frac{\lambda}{2}(\ln J)^2$, Cauchy stress, and consistent tangent including material and geometric contributions. Supports `PlaneStrain` and `ThreeDimensional`; rejects non-finite states or $\det F \le 10^{-14}$ without masking inverted elements.
  - **Phase-Field Fracture (Phase 3):** Small-strain, quasi-static, linear-elastic brittle fracture using the AT2 phase-field model only. Uses a volumetric-deviatoric energy split (compressive volumetric energy is not degraded), quadratic degradation $g(d) = (1-d)^2 + k_{\text{res}}$ with residual stiffness, and an irreversible history field $H = \max(H_{\text{old}}, \psi^+)$. The continuous P1 nodal **Damage Variable** $d \in [0, 1]$ uses the natural boundary condition $\nabla d \cdot n = 0$; an optional `fracture.initial_crack_group` binds a **Physical Group** whose nodes are fixed to $d = 1$. Supports `PlaneStrain` (Tri3/Quad4) and `ThreeDimensional` (Tet4/Hex8); `PlaneStress` is rejected.
- **Linear Shell (Phase 4B):** Flat-facet linear Reissner–Mindlin Quad4 MITC4 shell elements with single-layer isotropic plane-stress linear elasticity, constant `shell.thickness`, 6 DOF per node (global translations + rotations, node-interleaved `[u_x, u_y, u_z, θ_x, θ_y, θ_z]`), 2×2 in-plane Gauss, 3-point through-thickness Gauss–Legendre, shear correction factor $5/6$, and internally fixed drilling-rotation stabilization. Requires `material.kind = "Shell"` plus a top-level `shell` block; only `LinearElastic` is supported.
- **Nonlinear static analysis (Phase 2):** Load-controlled proportional loading scales all external loads (surface tractions, nodal forces, body forces) and non-zero prescribed Dirichlet values by a load factor $\lambda: 0 \to 1$ using Dead Loads on the reference configuration; homogeneous zero constraints remain zero. The solver uses adaptive load stepping, Newton–Raphson with backtracking line search, cutback to the last converged displacement/material state on failure, and structured errors containing load factor, iteration/cutback counts, residual, and cause. Material history is committed only after a load step converges. Failure returns an error and writes no VTU/JSON; the CLI exits non-zero.
- **Phase-Field static analysis (Phase 3):** Enabled by a top-level `fracture` block on a `LinearElastic` material (`material.model` omitted or `"LinearElastic"`). Within each load step, **Staggered Alternate Minimization** alternates a linear mechanical solve at fixed damage, an irreversible history-field update, and a linear phase-field solve until the mechanical relative residual, displacement increment norm, and maximum damage change satisfy configured tolerances. Reuses Phase 2 load-factor scaling of all loads and non-zero prescribed Dirichlet values (Dead Loads), adaptive load stepping, cutback with displacement/damage/history rollback, and structured failure diagnostics. Initial crack nodes stay fixed at $d = 1$ independent of the load factor. Failures return structured errors, write no VTU/JSON, and exit the CLI non-zero.
- **Shell static analysis (Phase 4B):** Linear small-displacement flat-facet Quad4 MITC4 shell analysis with 6 DOF per node and a CLI-only contract. Meshes are 2D surface domains (`mesh.dim = 2`) of Quad4 cells with 3D reference coordinates; each element is a flat facet (planarity deviation must not exceed `1e-6 ×` element characteristic size, otherwise a mesh error names the element and deviation). Local element frames follow right-hand-rule node ordering, so positive `shell.pressure` acts along the local positive normal without automatic normal flipping. Supported loads are 3-component `nodal_forces` and uniform `shell.pressure`; `dirichlet.components` accepts `0..5` (translations `0..2`, global rotations `3..5`). Non-zero `body_force`, non-empty `surface_tractions`, `fracture`, `contact`, non-`LinearElastic` materials, and non-Quad4 shell domain cells are rejected with stable codes; validation and solve failures exit non-zero and write no partial output.
- **Contact static analysis (Phase 4C):** Small-strain, frictionless, small-sliding penalty node-to-segment (NTS) contact enabled by a top-level `contact` block with explicit `pairs` of distinct master/slave boundary Physical Groups (`dim - 1`). Supported materials are `LinearElastic` (non-shell kinds) and `J2Plasticity` (`PlaneStrain`/`ThreeDimensional`); `NeoHookean`, `PhaseFieldAT2` fracture, `Shell`, shell contact, and J2 `PlaneStress` contact are rejected. `penalty_stiffness` is optional per pair (finite positive when given); otherwise the automatic penalty is $k_n = 10 E_{\text{ref}}/h_{\text{ref}}$ with $E_{\text{ref}} = 2 E_m E_s/(E_m+E_s)$ and the minimum positive master edge length (2D) or $\sqrt{\text{master face area}}$ (3D). Reference master facets, outward normals, slave projections, and gaps stay fixed (small sliding); deterministic AABB broad phase and clamped NTS projection feed an active-set Newton solve (active when $g \le 10^{-12}$; $p_c = k_n \max(0,-g) \ge 0$, symmetric tangent $k_n n\otimes n$, zero force/tangent when open). Reuses Phase 2 adaptive load stepping, line search, cutback/rollback, and structured failures; CLI/VTU/JSON output only and GUI safe rejection.
- **Mesh input:** Self-contained Gmsh 2.2 ASCII parser (`.msh`) with named physical groups (`$PhysicalNames`) for boundary conditions and domain cells, including 0-dimensional physical point groups.
- **Assembly & solver:** Sparse symmetric assembly with `faer` sparse Cholesky factorization on Free-DOF eliminated systems, non-zero prescribed Dirichlet values, body forces, boundary `Line2`/`Tri3`/`Quad4` surface tractions, and point nodal forces. Nonlinear solves use the same Free-DOF elimination and direct linear solve on the consistent tangent; reactions are recovered as $F_{\mathrm{int}} - F_{\mathrm{ext}}$ on constrained DOFs.
- **Verification & diagnostics:**
  - Phase 1 regressions: rigid-body translation/rotation tests, patch tests, uniaxial tension and Lamé thick-cylinder analytical benchmarks, and Method of Manufactured Solutions (MMS) $L_2$/$H_1$ convergence bands.
  - Phase 2 nonlinear checks: J2 uniaxial loading/unloading/reloading and ideal plasticity, linear-hardening material-point benchmarks, Neo-Hookean uniaxial tension/compression analytical response and rigid-rotation objectivity, consistent-tangent finite-difference checks, Newton convergence, line search/cutback state rollback, all supported element/dimension combinations, nonlinear patch/MMS convergence, and CLI/VTU/JSON contracts.
  - Phase 3 Phase-Field Fracture checks: volumetric-deviatoric split (zero driving force under compression), degradation/residual stiffness, history-field irreversibility, damage bounds and SPD matrices, initial crack $d = 1$ fixing, rigid-body and patch tests, AT2 uniform-tension analytical relation, coupled phase-field/elasticity MMS convergence bands, deterministic 2D SENT crack-localization/softening and 3D notched-block benchmarks, staggered-convergence and cutback rollback/failure paths (no partial output), all supported element/dimension combinations, and GUI rejection contract.
  - Phase 4B shell checks: rigid-body modes, membrane/bending patch tests on tilted 3D meshes, simply supported square plate vs Reissner–Mindlin Navier analytic solution, slender cantilever shear-locking convergence, flat-plate shell MMS $L_2$/$H_1$ convergence, pressure equilibrium and 6-DOF CLI/VTU/JSON contracts, failed-mesh/warped/no-partial-output paths, and GUI rejection contract.
  - Phase 4C contact checks: 2D/3D uniform contact patches across Tri3/Quad4/Tet4/Hex8, open/closed/reopened active-set cycles with zero tension, multiple independent contact pairs, AABB near-miss exclusion, J2/contact coupling and state continuity, symmetric PSD active-set tangents, automatic/explicit penalty validation, active-set Newton cutback and no-partial-output failure paths, CLI/VTU/JSON contact field contracts, deterministic repeats, and GUI rejection contract.
  - Global force equilibrium verification and support reaction recovery (`reaction_sum`).
  - Independent Python reference FEM cross-oracle (`scripts/oracle/verify_oracle.py`).
- **Outputs:**
  - Linear: JSON `AnalysisReport` on stdout, optional `.vtu` visualization output with reference-configuration nodes, `Displacement` and `NodalVonMises` (ParaView-ready), and optional full nodal displacement JSON export.
  - Nonlinear: stdout JSON extends the `AnalysisReport` fields with `n_load_steps`, `n_newton_iterations`, `n_cutbacks`, `final_load_factor`, and `load_steps` (per converged step: `load_factor`, `iterations`, `relative_residual`, `displacement_increment_norm`, `max_displacement_norm`). The final converged state is written to VTU with reference-configuration nodes, total `Displacement`, `NodalVonMises` (Cauchy stress for finite strain), and—for J2—`EquivalentPlasticStrain`. Optional `output_json` preserves `u_full`, `reaction_sum`, and `n_free_dof`, and adds `nodal_equivalent_plastic_strain` for J2.
  - Phase-Field Fracture: stdout JSON extends the `AnalysisReport` fields with `n_load_steps`, `n_staggers`, `n_cutbacks`, `final_load_factor`, `max_damage`, and `load_steps` (per converged step: `load_factor`, `staggers`, `max_damage`, `relative_residual`, `displacement_increment_norm`, `max_displacement_norm`). The final converged state is written to VTU with reference-configuration nodes, `Displacement`, `NodalVonMises` (from degraded stress), and `Damage`; optional `output_json` preserves `u_full`, `reaction_sum`, and `n_free_dof`, and adds `nodal_damage`. The History Field is never written. Phase 1/2 output shapes remain unchanged.
  - Shell: stdout JSON extends the `AnalysisReport` fields with `shell_element_count`, `shell_dof_per_node` (6), `shell_n_total_dof`, `shell_n_free_dof`, `shell_final_residual`, `shell_thickness`, and `shell_pressure`; `n_total_dof = 6 * n_nodes` and `max_displacement_norm` uses translation magnitude only (rotations are reported separately). The final VTU writes 3-component `Displacement` and `Rotation` point data (no `NodalVonMises`, stress resultants, or shell internal forces). Optional `output_json` writes `u_full` (length `6 * n_nodes`, node-interleaved `[u_x, u_y, u_z, θ_x, θ_y, θ_z]`), `reaction_sum`, `n_free_dof`, and `shell` metadata (`n_elements`, `n_nodes`, `n_total_dof`, `dof_per_node`, `thickness`, `pressure`).
  - Contact: stdout JSON extends the `AnalysisReport` fields with `n_load_steps`, `n_newton_iterations`, `n_cutbacks`, `final_load_factor`, `load_steps`, and `contact` (`n_contact_pairs`, final `n_active_contacts`, `max_penetration`, and per-converged-step `load_steps` with `n_active_contacts`/`max_penetration` aligned to the main load steps). The final VTU adds node scalar `ContactPressure` point data after `Displacement`/`NodalVonMises` (and after `EquivalentPlasticStrain` for J2). Optional `output_json` preserves `u_full`, `reaction_sum`, and `n_free_dof`, and adds `nodal_contact_pressure` (length `n_nodes`, zero on free/inactive nodes) and `contact`; `LinearElastic` contact omits `nodal_equivalent_plastic_strain`, while J2 contact retains it. Non-contact outputs omit both contact fields and remain byte-compatible.
- **Desktop GUI (`rust-fem Pre-Post`):** Phase 1 linear workflow is preserved (open, edit, save, Check Model, Solve, Results, node probe). In Phase 2 the GUI remains linear-only: opening a nonlinear `case.json` (`material.model` = `J2Plasticity` or `NeoHookean`) displays a diagnostic telling the user to run it with the CLI and leaves the current project unchanged. In Phase 3 the GUI remains linear-only and CLI-only for phase-field: opening a `case.json` with a top-level `fracture` block is safely rejected before modifying the current project or writing files, with a diagnostic stating that Phase-Field Fracture only supports the `rust-fem` CLI. Phase-Field editing, solving, and visualization are not provided in the GUI. In Phase 4B, opening a shell `case.json` (`material.kind = "Shell"` or a top-level `shell` block) is similarly rejected before modifying the current project or writing files, with a diagnostic stating that shell analyses only support the `rust-fem` CLI; shell editing, solving, and visualization are not provided in the GUI. In Phase 4C, opening a `case.json` with a top-level `contact` block is similarly rejected before modifying the current project or writing files, with a diagnostic stating that contact analyses only support the `rust-fem` CLI; contact editing, solving, and visualization are not provided in the GUI.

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

Run the Phase 3 phase-field fracture examples (CLI only):

```bash
cargo run --release --locked -- examples/sent_phase_field_2d/case.json
cargo run --release --locked -- examples/notched_block_phase_field_3d/case.json
```

Run the Phase 4B linear shell plate example (CLI only):

```bash
cargo run --release --locked -- examples/shell_plate_quad4/case.json
```

Run the Phase 4C frictionless contact examples (CLI only):

```bash
cargo run --release --locked -- examples/contact_compression_2d/case.json
cargo run --release --locked -- examples/contact_compression_3d/case.json
```

Or use the compiled binary directly:

```bash
cargo build --release --locked
./target/release/rust-fem examples/cantilever_q4/case.json
```

Relative paths in `case.json` (`mesh_path`, `output_vtu`, `output_json`) are resolved relative to the directory containing `case.json`. The CLI dispatches automatically: a top-level `fracture` block uses the Phase 3 phase-field path; shell cases (`material.kind = "Shell"` or a top-level `shell` block) use the Phase 4B linear shell path; cases with a top-level `contact` block use the Phase 4C load-stepped active-set contact path (CLI-only, GUI safe rejection); otherwise without `fracture`, `LinearElastic` (or omitted `material.model`) uses the Phase 1 linear path and `J2Plasticity` / `NeoHookean` use the Phase 2 nonlinear path. Validation and solve failures exit non-zero and write no partial output files.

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

A Phase 3 Phase-Field Fracture case adds a top-level `fracture` block to a `LinearElastic` material (`material.model` omitted or `"LinearElastic"`) and may include the `nonlinear` load-stepping block:

```json
{
  "mesh_path": "mesh.msh",
  "material": {
    "youngs_modulus": 210000.0,
    "poisson_ratio": 0.3,
    "kind": "PlaneStrain"
  },
  "fracture": {
    "model": "PhaseFieldAT2",
    "critical_energy_release_rate": 0.5,
    "length_scale": 0.05,
    "residual_stiffness": 1e-8,
    "initial_crack_group": "crack",
    "damage_tolerance": 1e-6
  },
  "nonlinear": {
    "initial_increment": 0.25,
    "min_increment": 0.0001,
    "max_increment": 0.25,
    "max_iterations": 100,
    "residual_tolerance": 1e-8,
    "displacement_tolerance": 1e-8,
    "max_steps": 1000
  },
  "dirichlet": [
    { "group": "bottom", "components": [1], "value": 0.0 },
    { "group": "top", "components": [1], "value": 0.002 },
    { "group": "origin", "components": [0], "value": 0.0 }
  ],
  "surface_tractions": [],
  "nodal_forces": [],
  "body_force": [0.0, 0.0, 0.0],
  "output_vtu": "sent_phase_field_out.vtu",
  "output_json": "sent_phase_field_out.json"
}
```

A Phase 4B linear shell case uses `material.kind = "Shell"` with a top-level `shell` block; `LinearElastic` (or omitted `material.model`) is required:

```json
{
  "mesh_path": "mesh.msh",
  "material": {
    "youngs_modulus": 200000000000.0,
    "poisson_ratio": 0.3,
    "kind": "Shell"
  },
  "shell": {
    "thickness": 0.01,
    "pressure": 10000.0
  },
  "dirichlet": [
    { "group": "left", "components": [0, 1, 2, 3, 5], "value": 0.0 },
    { "group": "right", "components": [0, 1, 2, 3, 5], "value": 0.0 },
    { "group": "bottom", "components": [0, 1, 2, 4, 5], "value": 0.0 },
    { "group": "top", "components": [0, 1, 2, 4, 5], "value": 0.0 }
  ],
  "nodal_forces": [],
  "body_force": [0.0, 0.0, 0.0],
  "output_vtu": "shell_plate_out.vtu",
  "output_json": "shell_plate_out.json"
}
```

A Phase 4C frictionless contact case adds a top-level `contact` block with explicit master/slave boundary Physical Group pairs and runs through the load-stepped active-set Newton path; `LinearElastic` (non-shell) or `J2Plasticity` (`PlaneStrain`/`ThreeDimensional`) is supported:

```json
{
  "mesh_path": "mesh.msh",
  "material": {
    "youngs_modulus": 200000000000.0,
    "poisson_ratio": 0.3,
    "kind": "PlaneStrain"
  },
  "nonlinear": {
    "initial_increment": 0.25,
    "min_increment": 0.0001,
    "max_increment": 0.25,
    "max_iterations": 25,
    "residual_tolerance": 1e-8,
    "displacement_tolerance": 1e-8,
    "max_steps": 1000
  },
  "contact": {
    "pairs": [
      { "master": "master-top", "slave": "slave-bottom" }
    ]
  },
  "dirichlet": [
    { "group": "bottom", "components": [1], "value": 0.0 },
    { "group": "top", "components": [1], "value": -0.001 },
    { "group": "left", "components": [0], "value": 0.0 },
    { "group": "right", "components": [0], "value": 0.0 }
  ],
  "surface_tractions": [],
  "nodal_forces": [],
  "body_force": [0.0, 0.0, 0.0],
  "output_vtu": "contact_compression_out.vtu",
  "output_json": "contact_compression_out.json"
}
```

Material and nonlinear notes:
- `material.model` is `"LinearElastic"` (default when omitted; omitted when serializing linear materials), `"J2Plasticity"`, or `"NeoHookean"`.
- `J2Plasticity` requires `yield_stress` (finite, `> 0`) and `hardening_modulus` (finite, `>= 0`; `0` = ideal plasticity) in addition to `youngs_modulus`, `poisson_ratio`, and `kind`. Missing or invalid J2 parameters are reported during `validate` with stable codes `MATERIAL_YIELD_STRESS_INVALID` / `MATERIAL_HARDENING_MODULUS_INVALID`.
- `NeoHookean` reuses `youngs_modulus`, `poisson_ratio`, and `kind`; no additional material parameters are needed.
- Nonlinear materials accept `kind` = `"PlaneStrain"` or `"ThreeDimensional"`. `"PlaneStress"` is rejected with `MATERIAL_MODEL_KIND_UNSUPPORTED`.
- `nonlinear` is optional; omitted fields use defaults `initial_increment = 0.1`, `min_increment = 1e-4`, `max_increment = 0.25`, `max_iterations = 25`, `residual_tolerance = 1e-8`, `displacement_tolerance = 1e-8`, `max_steps = 1000`.
- Validation requires `0 < min_increment <= initial_increment <= max_increment <= 1`, `max_iterations >= 1`, `max_steps >= 1`, and finite tolerances `> 0`; violations report `NONLINEAR_CONFIG_INVALID`. Supplying a `nonlinear` block with a `LinearElastic` material without `contact` reports `NONLINEAR_CONFIG_NOT_APPLICABLE`. Validation collects all issues instead of failing fast.
- Nonlinear loads are Dead Loads scaled by the load factor from 0 to 1; non-zero prescribed Dirichlet values are scaled by the same load factor, and zero Dirichlet values stay zero.
- `"kind"` must be one of `"PlaneStress"`, `"PlaneStrain"`, or `"ThreeDimensional"`, with Poisson ratio in `(-1, 0.5)` for `PlaneStrain`/`ThreeDimensional` and `(-1, 1)` for `PlaneStress`.
- Each `dirichlet` entry specifies either `"group"` (physical group name or numeric tag string) or `"node"` (0-based node index), plus constrained `components` (`0` = x, `1` = y, `2` = z) and optional `"value"` (defaults to `0.0`). Group names resolve to a single `(dimension, tag)` entry (preferring `mesh.dim - 1` boundaries if a name is shared across dimensions, and never unioning across dimensions). A named non-domain group must have `group_dim < mesh.dim` (domain volume groups are rejected to prevent accidental whole-volume pinning); dimension-0 `Physical Point` groups resolve to their `Point` cells' nodes. Numeric tag strings search `dim - 1` boundary cells first and fall back to dimension-0 `Point` cells only if no `dim - 1` cells carry that tag.
- The solver expects SI/metre-scale geometry consistent with the `det_j > 1e-14` Jacobian guard: micro- or nano-scale meshes expressed in metres (where element Jacobian determinants fall below `1e-14`) should be scaled to micrometres or similar length units.
- `output_json` (optional) for linear cases writes `{ "u_full": [...], "reaction_sum": [...], "n_free_dof": ... }` with node-interleaved full displacement vector `u_full` of length `n_nodes * dim`. For J2 nonlinear cases it also writes `nodal_equivalent_plastic_strain`; Neo-Hookean omits that key. Phase-Field Fracture writes `u_full`, `reaction_sum`, `n_free_dof`, and `nodal_damage` (never a history field).

Phase-Field Fracture notes:
- `fracture` is optional at the top level. When absent, the field is omitted on serialization and Phase 1/2 behavior and output shapes are unchanged. When present, the material must be `LinearElastic` (or omit `material.model`), and the geometry must be `PlaneStrain` or `ThreeDimensional` with Tri3/Quad4/Tet4/Hex8 cells; `PlaneStress` is rejected with `FRACTURE_PLANE_STRESS_UNSUPPORTED` and nonlinear materials are rejected with `FRACTURE_NOT_APPLICABLE`.
- `fracture.model` is required and only `"PhaseFieldAT2"` is supported. `critical_energy_release_rate` ($G_c$) and `length_scale` ($\ell$) are required finite positive numbers. `residual_stiffness` defaults to `1e-8` and must satisfy `0 < k < 1`; `damage_tolerance` defaults to `1e-6` and must be finite positive. Invalid fields report `FRACTURE_CONFIG_INVALID`.
- `initial_crack_group` is an optional named or numeric **Physical Group** (dimension `< mesh.dim`: curve/surface boundary group or 0-D point group; named groups prefer the `mesh.dim - 1` boundary dimension and never union across dimensions). Every node in the resolved group is fixed to the Damage Variable $d = 1$ and excluded from phase-field free DOFs; a missing or empty group reports `FRACTURE_INITIAL_CRACK_GROUP_INVALID`. Omitting it allows uncracked phase-field cases.
- When `fracture` is present, the optional `nonlinear` block controls load stepping and staggered convergence: `max_iterations` is the maximum number of **Staggered Alternate Minimization** iterations per load step, `max_steps` includes cutback retries, and `initial_increment` / `min_increment` / `max_increment` control adaptive load-factor increments from 0 to 1. Defaults are unchanged from Phase 2 (`0.1`, `1e-4`, `0.25`, `25`, `1e-8`, `1e-8`, `1000`). Without `fracture`, supplying `nonlinear` with `LinearElastic` still reports `NONLINEAR_CONFIG_NOT_APPLICABLE`.
- Phase-Field loads and non-zero prescribed Dirichlet values are Dead Loads scaled by the load factor from 0 to 1; homogeneous zero constraints stay zero; initial crack nodes remain fixed at $d = 1$ unscaled. Staggered convergence checks the mechanical relative residual, displacement increment norm, and maximum damage change (`damage_tolerance`). Validation collects all issues instead of failing fast.

Shell analysis notes:
- Shell analysis requires `material.kind = "Shell"` plus a top-level `shell` block; `shell.thickness` is required, finite, and positive, and `shell.pressure` is optional, finite, and defaults to `0.0`. A `shell` block without `kind = "Shell"` reports `SHELL_NOT_APPLICABLE`; missing/invalid thickness or non-finite pressure reports `SHELL_CONFIG_INVALID`. `material.model` must be `LinearElastic` (or omitted); J2/Neo-Hookean shell and `fracture`/`contact` combinations report `SHELL_NOT_APPLICABLE`, while a `nonlinear` block on a `LinearElastic` shell case reports `NONLINEAR_CONFIG_NOT_APPLICABLE`.
- Shell mesh domain cells must be Quad4 with `mesh.dim = 2` and 3D reference coordinates; other domain cells or dimensions report `SHELL_MESH_UNSUPPORTED`. Each Quad4 is a flat facet: maximum out-of-plane deviation must not exceed `1e-6 ×` element characteristic size, otherwise assembly returns a mesh error naming the element and deviation. Positive `shell.pressure` acts along each element's local positive normal from right-hand-rule node ordering; there is no automatic normal repair.
- Supported shell loads are 3-component `nodal_forces` and uniform `shell.pressure`; non-zero `body_force` or non-empty `surface_tractions` report `SHELL_LOAD_UNSUPPORTED`. `dirichlet.components` accepts `0..5` (global translations `0..2`, global rotations `3..5`); out-of-range components report `DIRICHLET_COMPONENT_OUT_OF_BOUNDS`.
- Shell `output_json` writes `u_full` (length `6 * n_nodes`, node-interleaved `[u_x, u_y, u_z, θ_x, θ_y, θ_z]`), `reaction_sum`, `n_free_dof`, and `shell` metadata; VTU point data contains only 3-component `Displacement` and `Rotation` (no `NodalVonMises`, stress resultants, or internal forces in v1). Shell `AnalysisReport` counts `n_total_dof = 6 * n_nodes` and `max_displacement_norm` is the maximum translation magnitude.

Contact analysis notes:
- `contact` is optional at the top level; when absent, `contact` and `nodal_contact_pressure` are omitted from serialized results and Phase 1–3 output shapes are unchanged. `contact.pairs` must be a non-empty list of explicit `{ "master": String, "slave": String, "penalty_stiffness": Option<f64> }` entries; each name or numeric tag resolves through existing boundary Physical Group resolution (`dim - 1`) and resolves to a declared, non-empty group. Master and slave must be distinct and both boundary dimension (`dim - 1`); violations report `CONTACT_CONFIG_INVALID`, `CONTACT_PAIR_INVALID`, or `CONTACT_GROUP_INVALID`. Multiple independent pairs are allowed; automatic pairing, self-contact, and contact between non-paired groups are not supported.
- `penalty_stiffness` is optional per pair. When present it must be finite and strictly positive (otherwise `CONTACT_CONFIG_INVALID`); when omitted the per-pair automatic penalty is $k_n = 10 E_{\text{ref}}/h_{\text{ref}}$ with $E_{\text{ref}} = 2 E_m E_s/(E_m+E_s)$ and $h_{\text{ref}}$ the minimum positive master edge length (2D) or $\sqrt{\text{master face area}}$ (3D). Contact penalty is normal contact regularization only; Dirichlet BCs remain Free-DOF elimination.
- Supported contact materials are `LinearElastic` with existing non-shell kinds (`PlaneStress`/`PlaneStrain`/`ThreeDimensional`) and `J2Plasticity` (`PlaneStrain`/`ThreeDimensional`). `NeoHookean`, `PhaseFieldAT2` fracture, and `J2Plasticity` with `PlaneStress` report `CONTACT_NOT_APPLICABLE`; `contact` on shell cases (`material.kind = "Shell"` or a top-level `shell` block) is rejected by the Phase 4B shell contract with `SHELL_NOT_APPLICABLE`.
- Contact is small-strain, frictionless, small-sliding penalty NTS: master boundary `Line2` edges (2D) or `Tri3`/`Quad4` faces (3D) and outward normals come from owning domain cells via `MeshTopology`; slave projections, reference gaps, and broad-phase candidates are fixed in the reference configuration (deterministic AABB query with a search margin, clamped closest-point projection). No Coulomb friction/stick-slip, finite sliding/updated geometry, self-contact, Lagrange multipliers/ALM/Uzawa/mortar, adhesion, or dynamic contact.
- Contact cases run through Phase 2 adaptive load stepping, active-set Newton, line search, cutback/rollback, and structured failures; failure exits non-zero and writes no partial VTU/JSON. `nonlinear` is optional and tunes load stepping as above. Results add `contact` (`n_contact_pairs`, `n_active_contacts`, `max_penetration`, per-load-step `load_steps`) to the nonlinear CLI report and `nodal_contact_pressure` to JSON; VTU adds `ContactPressure` point data. J2 contact retains `nodal_equivalent_plastic_strain`/`EquivalentPlasticStrain`; `LinearElastic` contact omits PEEQ.

See [`examples/README.md`](examples/README.md) for the example index and per-case operation guides: `examples/cantilever_q4/` (2D Quad4 linear cantilever), `examples/cantilever_3d/` (3D Hex8 linear cantilever), `examples/stp_plate_2d/` (2D STP import full GUI workflow), `examples/stp_box_3d/` (3D STP import full GUI workflow), `examples/cantilever_plastic_2d/` (2D PlaneStrain Quad4 J2 plasticity), `examples/block_hyperelastic_3d/` (3D Hex8 Neo-Hookean large deformation), `examples/sent_phase_field_2d/` (2D PlaneStrain Quad4 single-edge notched tension phase-field fracture), `examples/notched_block_phase_field_3d/` (3D ThreeDimensional Hex8 notched block phase-field fracture), `examples/shell_plate_quad4/` (Phase 4B simply supported Quad4 MITC4 shell plate under uniform pressure, CLI only), `examples/contact_compression_2d/` (Phase 4C 2D PlaneStrain Quad4 two-block penalty NTS contact compression with automatic penalty), and `examples/contact_compression_3d/` (Phase 4C 3D ThreeDimensional Hex8 two-block penalty NTS contact compression with explicit penalty); all include a committed `case.json`, `README.md`, and `操作说明.md`; non-STP examples include `mesh.msh` + `mesh.geo`, while STP examples include `plate.msh`/`box.msh` + `.stp`.

## Testing & Cross-Oracle Verification

Run formatting, linting, and the Rust test suite:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Default tests do not depend on a GPU or on Gmsh.

Opt-in real-Gmsh GUI tests cover CAD mesh generation and the 2D/3D `.stp` end-to-end flow (Generate Mesh → material/BC/load → Check Model → Solve → Results probe → Save):

```bash
cargo test -p rust-fem-gui --test generate_contract -- --ignored --nocapture
```

Run the independent Python cross-oracle (uses only `numpy` and `scipy.sparse.linalg.spsolve`, parses `.msh` independently, and compares against the release Rust binary):

```bash
uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py
```

The oracle covers the Phase 1 linear Q4/Tri3 reference cases (nodal displacements and reaction sums to `< 1e-8` relative error, keeping the existing linear assertions), the Phase 2 nonlinear reference checks (an independent Python J2 linear-isotropic-hardening return-mapping reference for uniaxial loading/unloading/reloading cycles and an independent Neo-Hookean uniaxial analytical reference, cross-compared with Rust results at explicit tolerances), and the Phase 3 phase-field checks: an independent NumPy/SciPy 2D PlaneStrain Quad4 AT2 staggered reference (volumetric-deviatoric split, history field, residual stiffness, initial crack group, adaptive load stepping and cutback) cross-checked against the Rust public phase-field material API and CLI on a notched plate and a uniform compression case. The phase-field comparison covers final `u_full`, `nodal_damage`, VTU `Damage`, `reaction_sum`, load-step counts/factors, and max damage with explicit tolerances (`1e-7` relative displacement, `1e-5` relative damage, `1e-6` relative reaction), plus compression zero-driving-force and unloading/no-healing invariants. Any mismatch makes the script exit non-zero. The Phase 4B shell oracle adds an independent NumPy/SciPy flat-facet Quad4 MITC4 shell reference (local frames, 2×2 in-plane Gauss, MITC4 covariant assumed shear, 3-point through-thickness Gauss, shear correction 5/6, drilling stabilization) checked against the Rust CLI on tilted membrane and bending patches, a simply supported square plate under uniform pressure (also compared with the Reissner–Mindlin Navier Fourier series), and a cantilever tip nodal force; JSON `u_full`, `reaction_sum`, `n_free_dof`, shell metadata, and VTU `Displacement`/`Rotation` are compared at explicit tolerances. The Phase 4C contact oracle adds an independent NumPy/SciPy 2D PlaneStrain Quad4 active-set penalty NTS reference for a two-block compression patch with explicit penalty, the automatic penalty formula $k_n = 10 E_{\text{ref}}/h_{\text{ref}}$, and a nodal-force load case; Rust CLI report/JSON/VTU `u_full`, `nodal_contact_pressure`, active contact state, `max_penetration`, per-load-step contact summaries, `reaction_sum`, and equilibrium are compared at explicit tolerances (`1e-8` relative displacement/pressure/penetration/reaction, `1e-8` equilibrium absolute, `1e-7` relative load-step penetration), and VTU `ContactPressure` must match JSON `nodal_contact_pressure`.

The Rust test suite also includes the GUI Phase-Field rejection contract (`crates/rust-fem-gui/tests/phase_field_rejection_contract.rs`): opening a `case.json` containing `fracture` shows the CLI-only diagnostic and leaves the current project and files unchanged, while linear GUI workflows regression-pass. The Rust test suite also includes the GUI shell rejection contract (`crates/rust-fem-gui/tests/shell_rejection_contract.rs`): opening a shell `case.json` shows the CLI-only diagnostic and preserves the current project and files, while linear GUI workflows regression-pass. The Rust test suite also includes the GUI contact rejection contract (`crates/rust-fem-gui/tests/contact_rejection_contract.rs`): opening a `case.json` containing `contact` (with or without other unsupported blocks) shows the CLI-only diagnostic and preserves the current project and files, while linear GUI workflows regression-pass. Default tests and the committed example meshes do not require Gmsh or a GPU; only regenerating a `mesh.geo` requires an external Gmsh CLI (>= 4.0).

## Roadmap

1. **Phase 1 (complete):** Linear elasticity (Tri3, Quad4, Tet4, Hex8), analytic benchmarks, MMS convergence, and Python cross-oracle verification.
2. **Phase 2 (complete):** Material and geometric nonlinearity — J2 plasticity and Neo-Hookean hyperelasticity on Tri3/Quad4/Tet4/Hex8 in `PlaneStrain` and `ThreeDimensional`, adaptive load stepping, Newton–Raphson with consistent tangents, line search, cutback and structured failure diagnostics, nonlinear CLI/VTU/JSON output, GUI safe rejection of nonlinear cases, independent Python nonlinear oracle, and runnable examples.
3. **Phase 3 (complete):** Phase-Field Fracture — AT2 small-strain brittle fracture with volumetric-deviatoric split, irreversible history field, initial crack Physical Groups, staggered alternate minimization with adaptive load stepping/cutback, Tri3/Quad4/Tet4/Hex8 in `PlaneStrain`/`ThreeDimensional`, CLI/VTU/JSON contracts, GUI safe rejection (CLI-only), verification benchmarks (analytic, MMS, 2D SENT, 3D notched block), independent Python cross-oracle, and runnable 2D/3D examples.
4. **Phase 4A (complete):** Performance foundation — shared `FemWorkspace`/element kernel, deterministic CSR sparse pattern + symbolic LLT reuse, `rayon` parallel assembly/residual, `MeshTopology` with unified boundary integration, variable per-node DOF layout, and opt-in benchmark harness.
5. **Phase 4B (complete):** Linear shell elements — Quad4 MITC4 flat-facet shell with 6 DOF/node, single-layer isotropic thickness, shell solver/CLI/VTU/JSON output, verification benchmarks (rigid modes, patch tests, Navier plate, shear-locking convergence, MMS), independent Python shell oracle, CLI-only GUI rejection, and runnable `shell_plate_quad4` example with documentation.
6. **Phase 4C (complete):** Contact mechanics — small-strain frictionless penalty NTS contact with active-set Newton, explicit master/slave boundary pair configuration and automatic/explicit penalty, `LinearElastic`/`J2Plasticity` support, CLI/VTU/JSON contact fields, verification/benchmarks (2D/3D patches, active-set cycles, J2 coupling, SPD tangents, cutback/failure paths), independent Python contact oracle, CLI-only GUI rejection, and runnable `contact_compression_2d`/`contact_compression_3d` examples with documentation.
