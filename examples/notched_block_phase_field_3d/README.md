# Notched Block Phase-Field Fracture 3D Example (AT2)

中文逐步操作说明（GUI 边界 + CLI + 网格重新生成）见 [操作说明.md](操作说明.md)。

A 1.0 m × 0.5 m × 0.5 m three-dimensional notched block discretized with a structured 8 × 4 × 4 Hex8 mesh (`mesh.msh`, Gmsh 2.2 ASCII: 225 nodes, 128 Hex8 domain cells). The mid-height crack plane `x ∈ [0, 0.25]` at `z = 0.25` across the full width is an internal physical surface `crack` (15 nodes fixed to $d = 1$); the mesh is conforming across that internal interface.

- Material: `LinearElastic` (default/omitted `material.model`), `kind = ThreeDimensional`
  - Young's modulus $E = 210000$, Poisson's ratio $\nu = 0.3$ (consistent units; geometry in metres)
- Fracture configuration: `model = PhaseFieldAT2`, critical energy release rate $G_c = 2.7$, fracture length scale $\ell = 0.15$, residual stiffness $k_{\text{res}} = 10^{-8}$, `initial_crack_group = "crack"`, damage tolerance $10^{-6}$
- Boundary conditions: bottom face (`z = 0`) fully clamped (`u_x = u_y = u_z = 0`), top face (`z = 0.5`) prescribed axial displacement `u_z = 0.0015` (scaled by the load factor $\lambda: 0 \to 1$ as a Dead Load)
- Staggered solver configuration: `initial_increment = 0.25`, `min_increment = 1e-4`, `max_increment = 0.25`, `max_iterations = 100` (maximum staggers per load step), `residual_tolerance = 1e-8`, `displacement_tolerance = 1e-8`, `max_steps = 1000`
- Outputs: final converged step written to `notched_block_phase_field_out.vtu` (`Displacement`, `NodalVonMises`, `Damage` point fields) and `notched_block_phase_field_out.json` (`u_full`, `reaction_sum`, `n_free_dof`, `nodal_damage`); no History Field is written

Phase-Field Fracture is CLI-only: the desktop GUI safely rejects a `case.json` containing `fracture` with a diagnostic stating that Phase-Field Fracture only supports the `rust-fem` CLI, keeping the current project and files unchanged. Run this example with the CLI below.

## Files

| File | Description |
|---|---|
| `case.json` | Analysis Case with `LinearElastic` `ThreeDimensional`, top-level `fracture` AT2 block, `nonlinear` staggered/load-step control, bottom clamp / top axial displacement BCs, and output paths |
| `mesh.msh` | Committed Gmsh 2.2 ASCII Hex8 mesh (225 nodes, 128 domain elements, boundary physical surfaces `bottom`, `top`, internal physical surface `crack`, physical volume `domain`) |
| `mesh.geo` | Gmsh geometry and physical group definitions for the four-box decomposed structured block and internal crack surface |
| `操作说明.md` | Chinese step-by-step operation guide (GUI boundary + CLI + expected report) |
| `README.md` | This English case description |

## Run

From the repository root:

```bash
cargo run --release --locked -- examples/notched_block_phase_field_3d/case.json
```

The CLI prints a phase-field `AnalysisReport` JSON summary to stdout, including the base report fields, `n_load_steps`, `n_staggers`, `n_cutbacks`, `final_load_factor`, `max_damage`, and the per-step `load_steps` array. Expected report for the committed mesh and `case.json`:

```json
{
  "n_nodes": 225,
  "n_elements": 128,
  "n_total_dof": 675,
  "n_free_dof": 495,
  "relative_residual": 4.189478384510923e-16,
  "equilibrium_rel_error": 4.784706844812227e-16,
  "max_displacement_norm": 0.0015714082364454306,
  "reaction_sum": [
    2.4424906541753444e-15,
    -1.1102230246251565e-16,
    -1.0658141036401503e-14
  ],
  "n_load_steps": 4,
  "n_staggers": 19,
  "n_cutbacks": 0,
  "final_load_factor": 1.0,
  "max_damage": 1.0,
  "load_steps": [
    {
      "load_factor": 0.25,
      "staggers": 4,
      "max_damage": 1.0,
      "relative_residual": 4.191246019602387e-16,
      "displacement_increment_norm": 4.859914235856129e-10,
      "max_displacement_norm": 0.0003931548107738014
    },
    {
      "load_factor": 0.5,
      "staggers": 4,
      "max_damage": 1.0,
      "relative_residual": 5.039045789987839e-16,
      "displacement_increment_norm": 2.094208614592083e-9,
      "max_displacement_norm": 0.0007861760688457827
    },
    {
      "load_factor": 0.75,
      "staggers": 5,
      "max_damage": 1.0,
      "relative_residual": 3.9879725327010277e-16,
      "displacement_increment_norm": 1.4231687894322325e-9,
      "max_displacement_norm": 0.001178949430641231
    },
    {
      "load_factor": 1.0,
      "staggers": 6,
      "max_damage": 1.0,
      "relative_residual": 4.189478384510923e-16,
      "displacement_increment_norm": 1.4316219163230423e-9,
      "max_displacement_norm": 0.0015714082364454306
    }
  ]
}
```

Physical checks from the actual run:

- The adaptive solver reaches load factor 1.0 in 4 load steps (`0.25`, `0.5`, `0.75`, `1.0`) with 19 total staggers and 0 cutbacks; every step relative residual is below `1e-8`, and the final global equilibrium relative error is `4.785e-16`.
- The top face prescribed axial displacement reaches `u_z = 0.0015` and the maximum displacement norm is `0.0015714082364454306`.
- The 15 nodes on the internal crack surface (`x <= 0.25`, `z = 0.25`) stay fixed at `Damage = 1.0`. Damage localizes on the notch plane ahead of the tip: maximum damage in the tip window `x ∈ (0.25, 0.38]` on `z = 0.25` is `0.2869408640`, while the far-field (`x > 0.75`) reaches `0.1056642768`; the minimum nodal damage is `0.10033707983891556` and `max_damage` is `1.0`.
- The top-face axial reaction sum is `+183.3929285` and the bottom-face sum is `-183.3929285` (balanced; global `reaction_sum` is zero within round-off in all three components). The VTU `NodalVonMises` ranges from `78.10448464711568` to `535.5710865971977`.
- `notched_block_phase_field_out.vtu` contains `Displacement`, `NodalVonMises`, and `Damage` (and no `History` array); `notched_block_phase_field_out.json` contains `u_full`, `reaction_sum`, `n_free_dof`, and `nodal_damage`.

Open `notched_block_phase_field_out.vtu` in ParaView and color by `Damage` to inspect 3D damage localization at the notch plane, or by `Displacement` / `NodalVonMises` to inspect the final pull state.

Clean generated outputs:

```bash
rm -f examples/notched_block_phase_field_3d/notched_block_phase_field_out.vtu examples/notched_block_phase_field_3d/notched_block_phase_field_out.json
```

## Regenerate the mesh (optional)

Requires an external Gmsh CLI (>= 4.0):

```bash
gmsh -3 -format msh2 -o examples/notched_block_phase_field_3d/mesh.msh examples/notched_block_phase_field_3d/mesh.geo
```

The committed mesh was generated with Gmsh 5.0 in Gmsh 2.2 ASCII format. `mesh.geo` splits the block into four conforming boxes so the mid-height crack plane `x ∈ [0, 0.25]`, `z = 0.25` is an internal physical surface `crack`; physical surfaces `bottom`, `top`, and physical volume `domain` are also defined. Running the example itself does not require Gmsh.
