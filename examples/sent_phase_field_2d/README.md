# SENT Phase-Field Fracture 2D Example (AT2)

中文逐步操作说明（GUI 边界 + CLI + 网格重新生成）见 [操作说明.md](操作说明.md)。

A 1.0 m × 0.5 m plane-strain single-edge notched tension (SENT) plate discretized with a structured 20 × 10 Quad4 mesh (`mesh.msh`, Gmsh 2.2 ASCII: 231 nodes, 200 Quad4 domain cells). The mid-plane edge crack `x ∈ [0, 0.25]` at `y = 0.25` is exposed as the physical curve `crack` (6 nodes fixed to $d = 1$); the rest of the mid-plane ligament is a conforming mesh interface without duplicate nodes.

- Material: `LinearElastic` (default/omitted `material.model`), `kind = PlaneStrain`
  - Young's modulus $E = 210000$, Poisson's ratio $\nu = 0.3$ (consistent units; geometry in metres)
- Fracture configuration: `model = PhaseFieldAT2`, critical energy release rate $G_c = 0.5$, fracture length scale $\ell = 0.05$, residual stiffness $k_{\text{res}} = 10^{-8}$, `initial_crack_group = "crack"`, damage tolerance $10^{-6}$
- Boundary conditions: bottom edge vertical displacement `u_y = 0`, top edge prescribed displacement `u_y = 0.002` (scaled by the load factor $\lambda: 0 \to 1$ as a Dead Load), origin point `ux = 0` to remove rigid horizontal translation
- Staggered solver configuration: `initial_increment = 0.25`, `min_increment = 1e-4`, `max_increment = 0.25`, `max_iterations = 100` (maximum staggers per load step), `residual_tolerance = 1e-8`, `displacement_tolerance = 1e-8`, `max_steps = 1000`
- Outputs: final converged step written to `sent_phase_field_out.vtu` (`Displacement`, `NodalVonMises`, `Damage` point fields) and `sent_phase_field_out.json` (`u_full`, `reaction_sum`, `n_free_dof`, `nodal_damage`); no History Field is written

Phase-Field Fracture is CLI-only: the desktop GUI safely rejects a `case.json` containing `fracture` with a diagnostic stating that Phase-Field Fracture only supports the `rust-fem` CLI, keeping the current project and files unchanged. Run this example with the CLI below.

## Files

| File | Description |
|---|---|
| `case.json` | Analysis Case with `LinearElastic` `PlaneStrain`, top-level `fracture` AT2 block, `nonlinear` staggered/load-step control, bottom/top displacement BCs, origin x constraint, and output paths |
| `mesh.msh` | Committed Gmsh 2.2 ASCII Quad4 mesh (231 nodes, 200 domain elements, physical groups `bottom`, `right`, `top`, `left`, `crack`, `origin`, `domain`) |
| `mesh.geo` | Gmsh geometry and physical group definitions for the structured 20 × 10 plate and mid-plane crack curve |
| `操作说明.md` | Chinese step-by-step operation guide (GUI boundary + CLI + expected report) |
| `README.md` | This English case description |

## Run

From the repository root:

```bash
cargo run --release --locked -- examples/sent_phase_field_2d/case.json
```

The CLI prints a phase-field `AnalysisReport` JSON summary to stdout, including the base report fields, `n_load_steps`, `n_staggers`, `n_cutbacks`, `final_load_factor`, `max_damage`, and the per-step `load_steps` array. Expected report for the committed mesh and `case.json`:

```json
{
  "n_nodes": 231,
  "n_elements": 200,
  "n_total_dof": 462,
  "n_free_dof": 419,
  "relative_residual": 2.7078630045249835e-15,
  "equilibrium_rel_error": 2.3382310692807627e-15,
  "max_displacement_norm": 0.0024585530546017134,
  "reaction_sum": [
    -1.4224732503009818e-15,
    -1.5276668818842154e-13,
    0.0
  ],
  "n_load_steps": 4,
  "n_staggers": 42,
  "n_cutbacks": 0,
  "final_load_factor": 1.0,
  "max_damage": 1.0,
  "load_steps": [
    {
      "load_factor": 0.25,
      "staggers": 6,
      "max_damage": 1.0,
      "relative_residual": 2.4804247744253603e-15,
      "displacement_increment_norm": 3.790128932337767e-10,
      "max_displacement_norm": 0.0006305781222721613
    },
    {
      "load_factor": 0.5,
      "staggers": 7,
      "max_damage": 1.0,
      "relative_residual": 2.3930331813630743e-15,
      "displacement_increment_norm": 4.772198910830523e-9,
      "max_displacement_norm": 0.001255703545657302
    },
    {
      "load_factor": 0.75,
      "staggers": 11,
      "max_damage": 1.0,
      "relative_residual": 2.3998525595264528e-15,
      "displacement_increment_norm": 3.0530021175861207e-9,
      "max_displacement_norm": 0.0018688212924925108
    },
    {
      "load_factor": 1.0,
      "staggers": 18,
      "max_damage": 1.0,
      "relative_residual": 2.7078630045249835e-15,
      "displacement_increment_norm": 6.5913285121810085e-9,
      "max_displacement_norm": 0.0024585530546017134
    }
  ]
}
```

Physical checks from the actual run:

- The adaptive solver reaches load factor 1.0 in 4 load steps (`0.25`, `0.5`, `0.75`, `1.0`) with 42 total staggers and 0 cutbacks; every step relative residual is below `1e-8`, and the final global equilibrium relative error is `2.338e-15`.
- The top edge prescribed displacement is fully reached (`u_y = 0.002` on the top edge) and the maximum displacement norm is `0.0024585530546017134`.
- The initial crack curve nodes (6 nodes, `x <= 0.25` at `y = 0.25`) stay fixed at `Damage = 1.0`. On the mid-plane ligament ahead of the crack tip the damage localizes: maximum damage at `x = 0.30` is `0.5433581755`, while the far field (`x > 0.75`) reaches `0.2702477742`; the minimum nodal damage is `0.05687376631963241` and `max_damage` is `1.0`.
- The top-edge vertical reaction sum is `+396.4269266` and the bottom-edge sum is `-396.4269266` (balanced; global `reaction_sum` is zero within round-off). The VTU `NodalVonMises` ranges from `101.2408432298315` to `460.6072988545695`.
- `sent_phase_field_out.vtu` contains `Displacement`, `NodalVonMises`, and `Damage` (and no `History` array); `sent_phase_field_out.json` contains `u_full`, `reaction_sum`, `n_free_dof`, and `nodal_damage`.

Open `sent_phase_field_out.vtu` in ParaView and color by `Damage` to inspect the localization ahead of the initial crack tip, or by `Displacement` / `NodalVonMises` to inspect the final state.

Clean generated outputs:

```bash
rm -f examples/sent_phase_field_2d/sent_phase_field_out.vtu examples/sent_phase_field_2d/sent_phase_field_out.json
```

## Regenerate the mesh (optional)

Requires an external Gmsh CLI (>= 4.0):

```bash
gmsh -2 -format msh2 -o examples/sent_phase_field_2d/mesh.msh examples/sent_phase_field_2d/mesh.geo
```

The committed mesh was generated with Gmsh 5.0 in Gmsh 2.2 ASCII format. The geometry is split into lower and upper half-plates sharing the mid-plane curves so `case.json` can bind the initial crack to physical curve `crack`; boundary `bottom`, `top`, `left`, `right`, origin point `origin`, and domain surface `domain` are also defined. Running the example itself does not require Gmsh.
