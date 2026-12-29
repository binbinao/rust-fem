# Shallow Arch Buckling 3D Example

中文逐步操作说明（GUI + CLI + 网格重新生成）见 [操作说明.md](操作说明.md)。

A 3D shallow circular arch rib used as a buckling-mode demonstration for GUI screenshots and
linear-elastic post-processing practice. The arch has a **25 mm radial depth** and **100 mm
out-of-plane width**, a centreline radius $R = 0.75\text{ m}$ and a half-angle of $35^\circ$
(span $\approx 0.86\text{ m}$, rise $\approx 0.136\text{ m}$). Both end faces (`left_support`,
`right_support`) are fully fixed and a downward body force $b_y = -2.0\times10^{7}\text{ N/m}^3$
acts on the arch.

The circular arc has an initial curvature; with both end faces fully fixed and the body force
directed along the chord, the linear-elastic response is an amplified lateral bending/buckling
mode of the initially curved column. This example is a **linear-elastic small-displacement**
model that reproduces the buckling-mode shape and stress distribution for visualisation; it does
not compute an eigenvalue buckling load or a nonlinear post-buckling equilibrium path (the GUI
supports linear elasticity only). Use the Nonlinear Neo-Hookean CLI path if a large-displacement
post-buckling solution is required.

- Mesh: Gmsh 2.2 ASCII (`mesh.msh`) generated from `mesh.geo` with OpenCASCADE: **1,872 nodes,
  6,930 Tet4 domain elements, 60 Quad4 boundary triangles**; all domain elements are Tet4.
- Material: `ThreeDimensional`, `LinearElastic`, aluminum-like $E = 70\text{ GPa}$, $\nu = 0.33$
- Boundary conditions: fixed `left_support` and `right_support` end faces ($u_x = u_y = u_z = 0$)
- Load: downward body force $b_y = -2.0\times10^{7}\text{ N/m}^3$ (total reaction
  $F_y \approx 45.8\text{ kN}$)
- Output: `shallow_arch_buckling_out.vtu` written alongside `case.json` (`output_json` is `null`)

## Expected results

From the committed mesh, the linear solve gives:

```json
{
  "n_nodes": 1872,
  "n_elements": 6930,
  "n_total_dof": 5616,
  "n_free_dof": 5472,
  "relative_residual": 1.709047502317212e-11,
  "equilibrium_rel_error": 4.517312361200557e-13,
  "max_displacement_norm": 0.0005620938311256492,
  "reaction_sum": [2.0672359823947772e-8, 45814.46839259575, -6.038760602677939e-10]
}
```

The maximum nodal von Mises stress is approximately $56.8\text{ MPa}$ and the minimum is
approximately $1.4\text{ MPa}$. In the GUI Results view the auto deformation scale amplifies the
small elastic deflection so the S-shaped lateral buckling mode and the stress concentration near
the fixed end supports are clearly visible.

## Run

From the repository root:

```bash
cargo run --release --locked -- examples/shallow_arch_buckling_3d/case.json
```

The CLI prints the `AnalysisReport` JSON summary and writes
`examples/shallow_arch_buckling_3d/shallow_arch_buckling_out.vtu`.

In the GUI (`rust-fem Pre-Post`), open `examples/shallow_arch_buckling_3d/case.json`, run
`Check Model`, `Solve`, then open the `Results` workspace. Select `NodalVonMises`, keep
deformation enabled (auto scale), and use `Fit` / `Isometric` view for a clean screenshot of the
initially curved arch and its laterally buckled contour shape.

## Regenerate the mesh

The committed mesh was generated with Gmsh 5.0 in Gmsh 2.2 ASCII format:

```bash
gmsh -3 -format msh2 -o examples/shallow_arch_buckling_3d/mesh.msh examples/shallow_arch_buckling_3d/mesh.geo
```

The OpenCASCADE extrusion creates physical surfaces `left_support` (tag 1),
`right_support` (tag 2), and volume `domain` (tag 10). Gmsh may reorder internal surface tags
after geometry regeneration; the physical group names and the physical group selection in
`mesh.geo` remain authoritative.

To remove generated output files:

```bash
rm -f examples/shallow_arch_buckling_3d/shallow_arch_buckling_out.vtu
```
