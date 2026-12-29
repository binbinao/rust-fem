# Block Hyperelastic 3D Example (Neo-Hookean)

中文逐步操作说明（GUI 边界 + CLI + 网格重新生成）见 [操作说明.md](操作说明.md)。

A 1 m × 1 m × 1 m three-dimensional block discretized with a structured 4 × 4 × 4 Hex8 mesh (`mesh.msh`, Gmsh 2.2 ASCII: 125 nodes, 64 Hex8 domain elements).

- Material: `NeoHookean` — compressible Total Lagrangian Neo-Hookean hyperelasticity
  - `kind`: `ThreeDimensional`
  - Young's modulus $E = 10\text{ MPa}$, Poisson's ratio $\nu = 0.3$
  - Energy $W = \frac{\mu}{2}(\operatorname{tr} C - 3) - \mu \ln J + \frac{\lambda}{2}(\ln J)^2$, with Cauchy stress and consistent tangent
- Boundary conditions (compatible with homogeneous uniaxial tension and sufficient to remove all rigid-body modes):
  - fixed axial displacement on the left face (`left`, $u_x = 0$)
  - `origin` point $(0,0,0)$: $u_y = u_z = 0$
  - `y_axis` point $(0,1,0)$: $u_z = 0$
- Load: axial surface traction $t_x = 2\text{ MPa}$ on the right face (`right`, total $F_x = 2\text{ MN}$), applied as a Dead Load on the reference configuration and monotonically scaled by the load factor from 0 to 1
- Nonlinear solver configuration: `initial_increment = 0.1`, `min_increment = 1e-4`, `max_increment = 0.25`, `max_iterations = 25`, `residual_tolerance = 1e-8`, `displacement_tolerance = 1e-8`, `max_steps = 1000`
- Output: final converged step written to `block_hyperelastic_out.vtu` (`Displacement` and `NodalVonMises` point fields); `output_json` is `null`

The desktop GUI is linear-only in Phase 2: opening a nonlinear `case.json` displays a diagnostic and leaves the current project unchanged. Run this nonlinear example with the CLI below.

## Files

| File | Description |
|---|---|
| `case.json` | Analysis Case with `material.model = "NeoHookean"`, `ThreeDimensional`, uniaxial tension boundary conditions, right-face traction load, and explicit `nonlinear` solver block |
| `mesh.msh` | Committed Gmsh 2.2 ASCII Hex8 mesh (125 nodes, 64 domain elements; physical groups `left`, `right`, `origin`, `y_axis`, `domain`) |
| `mesh.geo` | Gmsh geometry and physical group definitions |
| `操作说明.md` | Chinese step-by-step operation guide (GUI boundary + CLI + expected report) |
| `README.md` | This English case description |

## Run

From the repository root:

```bash
cargo run --release --locked -- examples/block_hyperelastic_3d/case.json
```

The CLI prints a nonlinear `AnalysisReport` JSON summary to stdout, including the base report fields, `n_load_steps`, `n_newton_iterations`, `n_cutbacks`, `final_load_factor`, and the per-step `load_steps` array. Expected report for the committed mesh and `case.json`:

```json
{
  "n_nodes": 125,
  "n_elements": 64,
  "n_total_dof": 375,
  "n_free_dof": 347,
  "relative_residual": 3.3095098709844136e-15,
  "equilibrium_rel_error": 2.3555965093480707e-16,
  "max_displacement_norm": 0.24913777379265478,
  "reaction_sum": [
    -2000000.0000000002,
    -2.588065578247281e-11,
    -6.665698578004295e-11
  ],
  "n_load_steps": 5,
  "n_newton_iterations": 20,
  "n_cutbacks": 0,
  "final_load_factor": 1.0,
  "load_steps": [
    {
      "load_factor": 0.1,
      "iterations": 4,
      "relative_residual": 3.165219460887306e-14,
      "displacement_increment_norm": 5.4483267954820576e-14,
      "max_displacement_norm": 0.02202815553467667
    },
    {
      "load_factor": 0.30000000000000004,
      "iterations": 4,
      "relative_residual": 1.3220355954871107e-14,
      "displacement_increment_norm": 1.2616160004932177e-11,
      "max_displacement_norm": 0.06793715987424692
    },
    {
      "load_factor": 0.55,
      "iterations": 4,
      "relative_residual": 6.846295295318132e-15,
      "displacement_increment_norm": 6.778547363938804e-11,
      "max_displacement_norm": 0.12891354709623362
    },
    {
      "load_factor": 0.8,
      "iterations": 4,
      "relative_residual": 4.5276285359108465e-15,
      "displacement_increment_norm": 5.960208511657719e-11,
      "max_displacement_norm": 0.1940153348461085
    },
    {
      "load_factor": 1.0,
      "iterations": 4,
      "relative_residual": 3.3095098709844136e-15,
      "displacement_increment_norm": 8.776076848093069e-12,
      "max_displacement_norm": 0.24913777379265478
    }
  ]
}
```

Physical checks from the actual run:

- The adaptive solver reaches load factor 1.0 in 5 load steps with 20 total Newton iterations and 0 cutbacks; each step converges in 4 Newton iterations with relative residual below `1e-8`.
- `reaction_sum[0]` is about $-2.0\times 10^{6}\text{ N}$, balancing the applied total axial force $F_x = +2\text{ MN}$.
- The final deformation is large: the VTU/node output gives $u_x = 0.232989374388641\text{ m}$ on the loaded face (axial stretch $\lambda_x \approx 1.233$), lateral contraction $u_y = u_z = -0.06239223410148808\text{ m}$, and nearly uniform nodal von Mises stress of about $2.275\text{ MPa}$ (Cauchy stress, finite-strain formulation).
- The VTU contains `Displacement` and `NodalVonMises`; Neo-Hookean results do not include an `EquivalentPlasticStrain` field.

Open `block_hyperelastic_out.vtu` in ParaView to inspect the finite-strain displacement and Cauchy von Mises stress.

Clean generated output:

```bash
rm -f examples/block_hyperelastic_3d/block_hyperelastic_out.vtu
```

## Regenerate the mesh (optional)

Requires an external Gmsh CLI (>= 4.0):

```bash
gmsh -3 -format msh2 -o examples/block_hyperelastic_3d/mesh.msh examples/block_hyperelastic_3d/mesh.geo
```

The committed mesh was generated with Gmsh 5.0 in Gmsh 2.2 ASCII format. `case.json` binds Dirichlet constraints to physical faces/points `left`, `origin`, `y_axis` and the traction to physical face `right`.
