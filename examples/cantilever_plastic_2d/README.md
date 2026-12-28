# Cantilever Plastic 2D Example (J2 Plasticity)

中文逐步操作说明（GUI 边界 + CLI + 网格重新生成）见 [操作说明.md](操作说明.md)。

A 4 m × 1 m plane-strain cantilever beam discretized with a structured 16 × 4 Quad4 mesh (`mesh.msh`, Gmsh 2.2 ASCII: 85 nodes, 64 Quad4 domain elements).

- Material: `J2Plasticity` — small-strain, rate-independent von Mises plasticity with linear isotropic hardening
  - `kind`: `PlaneStrain`
  - Young's modulus $E = 200\text{ GPa}$, Poisson's ratio $\nu = 0.3$
  - Initial yield stress $\sigma_{y0} = 250\text{ MPa}$, hardening modulus $H = 10\text{ GPa}$
- Boundary conditions: fixed left edge (`left`, $u_x = u_y = 0$)
- Load: downward surface traction $t_y = -25\text{ MPa}$ on the right edge (`right`, total $|F_y| = 25\text{ MN}$ per unit thickness), monotonically scaled by the load factor from 0 to 1 so the root bending stress exceeds yield and a plastic zone develops near the support
- Nonlinear solver configuration: `initial_increment = 0.1`, `min_increment = 1e-4`, `max_increment = 0.25`, `max_iterations = 25`, `residual_tolerance = 1e-8`, `displacement_tolerance = 1e-8`, `max_steps = 1000`
- Outputs: final converged step written to `cantilever_plastic_out.vtu` (`Displacement`, `NodalVonMises`, and `EquivalentPlasticStrain` point fields) and `cantilever_plastic_out.json` (`u_full`, `reaction_sum`, `n_free_dof`, `nodal_equivalent_plastic_strain`)

The desktop GUI is linear-only in Phase 2: opening a nonlinear `case.json` displays a diagnostic and leaves the current project unchanged. Run this nonlinear example with the CLI below.

## Files

| File | Description |
|---|---|
| `case.json` | Analysis Case with `material.model = "J2Plasticity"`, `PlaneStrain`, fixed left edge, right-edge traction load, and optional `nonlinear` solver block |
| `mesh.msh` | Committed Gmsh 2.2 ASCII Quad4 mesh (85 nodes, 64 domain elements) |
| `mesh.geo` | Gmsh geometry and physical groups (`bottom`, `right`, `top`, `left`, `domain`) |
| `操作说明.md` | Chinese step-by-step operation guide (GUI boundary + CLI + expected report) |
| `README.md` | This English case description |

## Run

From the repository root:

```bash
cargo run --release --locked -- examples/cantilever_plastic_2d/case.json
```

The CLI prints a nonlinear `AnalysisReport` JSON summary to stdout, including the base report fields, `n_load_steps`, `n_newton_iterations`, `n_cutbacks`, `final_load_factor`, and the per-step `load_steps` array. Expected report for the committed mesh and `case.json`:

```json
{
  "n_nodes": 85,
  "n_elements": 64,
  "n_total_dof": 170,
  "n_free_dof": 160,
  "relative_residual": 5.599525011529948e-13,
  "equilibrium_rel_error": 1.6807316084767932e-16,
  "max_displacement_norm": 0.045859538237515304,
  "reaction_sum": [
    2.9802322387695312e-8,
    25000000.00000001,
    0.0
  ],
  "n_load_steps": 5,
  "n_newton_iterations": 38,
  "n_cutbacks": 0,
  "final_load_factor": 1.0,
  "load_steps": [
    {
      "load_factor": 0.1,
      "iterations": 2,
      "relative_residual": 2.5804147598156846e-13,
      "displacement_increment_norm": 1.0739503653647432e-14,
      "max_displacement_norm": 0.002963439858951932
    },
    {
      "load_factor": 0.30000000000000004,
      "iterations": 2,
      "relative_residual": 3.1624907291080533e-13,
      "displacement_increment_norm": 2.1469524988068128e-14,
      "max_displacement_norm": 0.008890319576855796
    },
    {
      "load_factor": 0.55,
      "iterations": 2,
      "relative_residual": 2.8327377871700754e-13,
      "displacement_increment_norm": 2.6836736158896282e-14,
      "max_displacement_norm": 0.01629891922423563
    },
    {
      "load_factor": 0.8,
      "iterations": 16,
      "relative_residual": 3.9947078769326493e-13,
      "displacement_increment_norm": 2.7584889221069652e-17,
      "max_displacement_norm": 0.02648503743403691
    },
    {
      "load_factor": 1.0,
      "iterations": 16,
      "relative_residual": 5.599525011529948e-13,
      "displacement_increment_norm": 2.494212648762911e-16,
      "max_displacement_norm": 0.045859538237515304
    }
  ]
}
```

Physical checks from the actual run:

- The adaptive solver reaches load factor 1.0 in 5 load steps with 38 total Newton iterations and 0 cutbacks; all step residuals are below `1e-8`.
- `reaction_sum[1]` is about $+2.5\times 10^{7}\text{ N}$, balancing the applied total downward force $F_y = -25\text{ MN}$.
- The generated VTU reports a maximum nodal `EquivalentPlasticStrain` of `0.002471913274426552` with 36 of 85 nodes having nonzero plastic strain, concentrated near the fixed root, and a maximum nodal `NodalVonMises` of about `273.09 MPa` (above the 250 MPa initial yield stress).
- The generated JSON file contains the full nodal `nodal_equivalent_plastic_strain` array alongside `u_full`, `reaction_sum`, and `n_free_dof`.

Open `cantilever_plastic_out.vtu` in ParaView and color by `EquivalentPlasticStrain` to inspect the plastic zone, or by `Displacement` / `NodalVonMises` to inspect the final step.

Clean generated outputs:

```bash
rm -f examples/cantilever_plastic_2d/cantilever_plastic_out.vtu examples/cantilever_plastic_2d/cantilever_plastic_out.json
```

## Regenerate the mesh (optional)

Requires an external Gmsh CLI (>= 4.0):

```bash
gmsh -2 -format msh2 -o examples/cantilever_plastic_2d/mesh.msh examples/cantilever_plastic_2d/mesh.geo
```

The committed mesh was generated with Gmsh 5.0 in Gmsh 2.2 ASCII format. `case.json` binds Dirichlet constraints to physical curve `left` and the traction to physical curve `right`.
