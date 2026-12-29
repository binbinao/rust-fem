# Cantilever 3D Example

中文逐步操作说明（GUI + CLI + 网格重新生成）见 [操作说明.md](操作说明.md)。

A 4 m × 1 m × 1 m three-dimensional linear-elastic cantilever beam discretized with a structured 12 × 4 × 4 Hex8 mesh (`mesh.msh`, Gmsh 2.2 ASCII: 325 nodes, 192 Hex8 domain elements, 32 Quad4 boundary faces).

- Material: `ThreeDimensional`, Young's modulus $E = 200\text{ GPa}$, Poisson's ratio $\nu = 0.3$
- Boundary conditions: fixed left face (`left`, $u_x = u_y = u_z = 0$)
- Load: downward surface traction $t_y = -1\text{ MPa}$ on the right face (`right`, total $F_y = -1\text{ MN}$)
- Output: `cantilever_3d_out.vtu` written alongside `case.json` (open in ParaView or the GUI Results view to inspect 3D displacement and nodal von Mises stress)

## Run

From the repository root:

```bash
cargo run --release -- examples/cantilever_3d/case.json
```

The CLI prints an `AnalysisReport` JSON summary and writes `examples/cantilever_3d/cantilever_3d_out.vtu`. Expected report values from this committed mesh:

```json
{
  "n_nodes": 325,
  "n_elements": 192,
  "n_total_dof": 975,
  "n_free_dof": 900,
  "relative_residual": 1.1540655041030058e-12,
  "equilibrium_rel_error": 2.791667365837373e-14,
  "max_displacement_norm": 1.2599193556146232e-3,
  "reaction_sum": [-8.614733815193176e-9, 1000000.0000000189, -1.8575519789010286e-8]
}
```

The maximum tip displacement is about $1.26\times 10^{-3}\,\text{m}$, close to the Euler–Bernoulli estimate $\delta = FL^3/(3EI) \approx 1.28\times 10^{-3}\,\text{m}$ for a $1\text{ m}\times 1\text{ m}$ section.

## Regenerate the mesh

The committed mesh was generated with Gmsh 5.0 (2.2 ASCII output):

```bash
gmsh -3 -format msh2 -o examples/cantilever_3d/mesh.msh examples/cantilever_3d/mesh.geo
```

The geometry uses a transfinite structured grid with physical groups `left` (tag 1), `right` (tag 2), and `domain` (tag 10). In the GUI, open `examples/cantilever_3d/case.json` and use Analysis → Check Model / Solve; the Results view supports 3D `Uz`, deformation scaling, and node probes on the 3D surface.
