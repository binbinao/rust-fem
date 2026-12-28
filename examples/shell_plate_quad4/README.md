# Simply Supported Shell Plate (Quad4 MITC4) Example

中文逐步操作说明（CLI、物理量核对、GUI 拒绝与网格重新生成）见 [操作说明.md](操作说明.md)。

A 1 m × 1 m flat-facet linear **Shell Element** plate discretized with a structured 8 × 8 Quad4 MITC4 mesh (`mesh.msh`, Gmsh 2.2 ASCII, 81 nodes and 64 shell elements, 3D reference coordinates with the plate in the $z = 0$ plane).

- Material: `kind = "Shell"`, `LinearElastic`, Young's modulus $E = 200\text{ GPa}$, Poisson's ratio $\nu = 0.3$, single isotropic layer thickness $t = 0.01\text{ m}$ (`shell.thickness`)
- Load: uniform normal `shell.pressure = 10000.0` Pa over the mid-surface. Positive `shell.pressure` acts along each element's local positive normal defined by right-hand-rule Quad4 node ordering; this mesh is counter-clockwise in $x$-$y$, so the local positive normal is $+z$.
- Boundary conditions (simply supported edges for the Reissner–Mindlin Navier plate; components `0..2` are global translations $u_x, u_y, u_z$ and `3..5` are global rotations $\theta_x, \theta_y, \theta_z$):
  - `left` and `right` ($x = 0, 1$): `components = [0, 1, 2, 3, 5]` fixed to `0.0` ($u_x = u_y = u_z = 0$, $\theta_x = \theta_z = 0$; $\theta_y$ free)
  - `bottom` and `top` ($y = 0, 1$): `components = [0, 1, 2, 4, 5]` fixed to `0.0` ($u_x = u_y = u_z = 0$, $\theta_y = \theta_z = 0$; $\theta_x$ free)
- Outputs: `shell_plate_out.vtu` and `shell_plate_out.json` written alongside `case.json` (both are generated at run time).

## Run

From the repository root:

```bash
cargo run --release --locked -- examples/shell_plate_quad4/case.json
```

Or with the compiled binary:

```bash
cargo build --release --locked
./target/release/rust-fem examples/shell_plate_quad4/case.json
```

### Expected stdout report

The CLI prints the base `AnalysisReport` fields flattened at top level plus the shell solve summary (`n_total_dof = 6 * n_nodes`, `shell_dof_per_node = 6`):

```json
{
  "n_nodes": 81,
  "n_elements": 64,
  "n_total_dof": 486,
  "n_free_dof": 322,
  "relative_residual": 1.6593904829956938e-18,
  "equilibrium_rel_error": 8.169317596847783e-18,
  "max_displacement_norm": 0.002207779727565402,
  "reaction_sum": [
    0.0,
    0.0,
    -9999.999999982756
  ],
  "shell_element_count": 64,
  "shell_dof_per_node": 6,
  "shell_n_total_dof": 486,
  "shell_n_free_dof": 322,
  "shell_final_residual": 1.6593904829956938e-18,
  "shell_thickness": 0.01,
  "shell_pressure": 10000.0
}
```

`max_displacement_norm` is the maximum translation magnitude $\sqrt{u_x^2 + u_y^2 + u_z^2}$ over nodes (rotations are reported separately in VTU/JSON). With the committed mesh and `case.json` the run is deterministic; a rebuilt binary on another platform may differ only in the last floating-point digits.

### Physical checks

- **Equilibrium:** total pressure force is $q A = 10^4\,\text{Pa} \times 1\,\text{m}^2 = +10^4\,\text{N}$ along $+z$, so `reaction_sum[2]` must balance it at $\approx -10^4\,\text{N}$ (here `-9999.999999982756`), with `reaction_sum[0] ≈ reaction_sum[1] ≈ 0`.
- **Plate deflection:** the center node (0-based node 40) has $u_z = 2.207779727565402\times10^{-3}\,\text{m}$. The Reissner–Mindlin Navier Fourier-series reference for this plate ($a = 1\,\text{m}$, $t = 0.01\,\text{m}$, $q = 10^4\,\text{Pa}$, shear correction $5/6$) is $w_{\text{center}} = 2.219193865\times10^{-3}\,\text{m}$; the 8 × 8 mesh center deflection is 0.51 % below it, inside the verification suite's 0.75 % tolerance for an 8 × 8 mesh (the classical Kirchhoff value is $2.2180431\times10^{-3}\,\text{m}$).
- **DOF counts:** 81 nodes × 6 DOF = 486 total DOF; the four edge groups constrain 164 DOF, leaving 322 free DOF. Translations and rotations are node-interleaved as `[u_x, u_y, u_z, θ_x, θ_y, θ_z]` in `u_full` and `reaction_forces`.

### Output files (`shell_plate_out.vtu`, `shell_plate_out.json`)

- VTU (`shell_plate_out.vtu`): ASCII UnstructuredGrid with 81 points, 64 Quad4 cells, and 3-component point data `Displacement` and `Rotation` only. Shell v1 does not write `NodalVonMises`, stress resultants, or shell internal forces.
- JSON (`shell_plate_out.json`): `{ "u_full": [...], "reaction_sum": [...], "n_free_dof": 322, "shell": { "n_elements": 64, "n_nodes": 81, "n_total_dof": 486, "dof_per_node": 6, "thickness": 0.01, "pressure": 10000.0 } }`. `u_full` has length `6 * n_nodes = 486` in node-interleaved 6-DOF order; `Rotation` / DOFs `3..5` are global rotations.

## Shell-only limitations (Phase 4B)

- Linear small-displacement flat-facet **Quad4 MITC4** shells only: 6 DOF per node, single homogeneous isotropic layer with constant `shell.thickness`, plane-stress material behavior, 2×2 in-plane Gauss, 3-point through-thickness Gauss, shear correction factor $5/6$, and internally fixed drilling-rotation stabilization.
- Not supported: Tri3 shells, curved/warped shells (each element must be planar within `1e-6 ×` its characteristic size; violations return a mesh error naming the element and deviation), geometric nonlinearity/large rotations, J2/Neo-Hookean/phase-field materials on shells, laminated/composite/multi-layer/offset sections, shell–solid coupling, shell contact, shell fracture, shell stress resultants/internal-force output, and GUI shell editing or visualization.
- Supported loads are 3-component `nodal_forces` and uniform `shell.pressure` (positive along the local element normal; the solver never auto-flips normals). Non-zero `body_force`, non-empty `surface_tractions`, `fracture`, `contact`, and `nonlinear` on shell cases are rejected.
- `dirichlet.components` accepts `0..5` only; any component `>= 6` is rejected. The mesh must have `mesh.dim = 2`, Quad4 domain cells, and 3D reference node coordinates.
- Stable validation codes: `SHELL_CONFIG_INVALID`, `SHELL_NOT_APPLICABLE`, `SHELL_MESH_UNSUPPORTED`, `SHELL_LOAD_UNSUPPORTED`.

## Desktop GUI rejection

Shell analyses are CLI-only. Opening `examples/shell_plate_quad4/case.json` in the desktop GUI (`rust-fem Pre-Post`) is safely rejected before changing the current project or writing files, with a diagnostic such as:

```text
failed to open Analysis Case 'examples/shell_plate_quad4/case.json': shell configuration (material.kind = "Shell") is not supported by the desktop GUI — shell analyses only support the rust-fem CLI; use the rust-fem CLI to run this Analysis Case
```

Use the CLI command above to run this case.

## Regenerating the mesh (optional, requires Gmsh)

Running the example does not require Gmsh: `mesh.msh` is committed. To regenerate it from `mesh.geo` (Gmsh CLI >= 4.0):

```bash
gmsh -2 -format msh2 -o examples/shell_plate_quad4/mesh.msh examples/shell_plate_quad4/mesh.geo
```

This overwrites `examples/shell_plate_quad4/mesh.msh`; the committed fixture is the reference for the expected report above.

## Verification and cross-oracle

From the repository root:

```bash
cargo test --test shell_static_solver --test shell_verification --test shell_config_validation_contract
uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py
```

Default tests use committed fixtures and require neither Gmsh nor a GPU. The Python oracle includes an independent NumPy/SciPy Quad4 MITC4 shell reference (tilted membrane and bending patches, simply supported plate under pressure, cantilever tip force, and the Navier series comparison); see the repository [README](../../README.md) for details.
