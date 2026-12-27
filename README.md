# rust-fem

A verified 2D/3D linear-elastic finite element solver written in Rust.

## Capabilities

- **Finite elements:** Tri3 (CST), Quad4 (bilinear isoparametric, 2×2 Gauss quadrature), Tet4 (constant strain), and Hex8 (trilinear isoparametric, 2×2×2 Gauss quadrature).
- **Constitutive models:** Isotropic linear elasticity in `PlaneStress`, `PlaneStrain`, and `ThreeDimensional` formulations (`youngs_modulus > 0`; Poisson ratio `-1 < nu < 0.5` for `PlaneStrain` and `ThreeDimensional`, and `-1 < nu < 1` for `PlaneStress`).
- **Mesh input:** Self-contained Gmsh 2.2 ASCII parser (`.msh`) with named physical groups (`$PhysicalNames`) for boundary conditions and domain cells.
- **Assembly & solver:** Sparse symmetric assembly with `faer` sparse Cholesky factorization on Free-DOF eliminated systems, non-zero prescribed Dirichlet values, body forces, boundary `Line2`/`Tri3`/`Quad4` surface tractions, and point nodal forces.
- **Verification & diagnostics:**
  - Rigid-body translation/rotation tests, patch tests, uniaxial tension and Lamé thick-cylinder analytical benchmarks, and Method of Manufactured Solutions (MMS) $L_2$/$H_1$ convergence bands.
  - Global force equilibrium verification and support reaction recovery (`reaction_sum`).
  - Independent Python reference FEM cross-oracle (`scripts/oracle/verify_oracle.py`).
- **Outputs:** JSON `AnalysisReport` on stdout, optional `.vtu` visualization output with displacement and nodal von Mises stress (ParaView-ready), and optional full nodal displacement JSON export.

## Quickstart (CLI)

Build and run a case from the repository root:

```bash
cargo run --release -- examples/cantilever_q4/case.json
```

Or use the compiled binary directly:

```bash
cargo build --release
./target/release/rust-fem examples/cantilever_q4/case.json
```

Relative paths in `case.json` (`mesh_path`, `output_vtu`, `output_json`) are resolved relative to the directory containing `case.json`.

## JSON Case Schema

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

Notes:
- Each `dirichlet` entry specifies either `"group"` (physical group name or numeric tag string) or `"node"` (0-based node index), plus constrained `components` (`0` = x, `1` = y, `2` = z) and optional `"value"` (defaults to `0.0`). Group names resolve to a single `(dimension, tag)` entry (preferring `mesh.dim - 1` boundaries if a name is shared across dimensions, and never unioning across dimensions). A named non-domain group must have `group_dim < mesh.dim` (domain volume groups are rejected to prevent accidental whole-volume pinning); dimension-0 `Physical Point` groups resolve to their `Point` cells' nodes. Numeric tag strings search `dim - 1` boundary cells first and fall back to dimension-0 `Point` cells only if no `dim - 1` cells carry that tag.
- `"kind"` must be one of `"PlaneStress"`, `"PlaneStrain"`, or `"ThreeDimensional"`, with Poisson ratio in `(-1, 0.5)` for `PlaneStrain`/`ThreeDimensional` and `(-1, 1)` for `PlaneStress`.
- The solver expects SI/metre-scale geometry consistent with the `det_j > 1e-14` Jacobian guard: micro- or nano-scale meshes expressed in metres (where element Jacobian determinants fall below `1e-14`) should be scaled to micrometres or similar length units.
- `output_json` (optional) writes `{ "u_full": [...], "reaction_sum": [...], "n_free_dof": ... }` with node-interleaved full displacement vector `u_full` of length `n_nodes * dim`.

See [`examples/README.md`](examples/README.md) for the example index and per-case Chinese operation guides: `examples/cantilever_q4/` (2D Quad4 cantilever) and `examples/cantilever_3d/` (3D Hex8 cantilever); both include a committed `mesh.msh` and `case.json`.

## Testing & Cross-Oracle Verification

Run formatting, linting, and the Rust test suite:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Run the independent Python cross-oracle (assembles Q4 and Tri3 cantilever reference FEM from scratch using only `numpy` and `scipy.sparse.linalg.spsolve`, parses `.msh` independently, and compares nodal displacements and reaction sums against the release Rust binary to `< 1e-8` relative error):

```bash
uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py
```

## Roadmap

1. **Phase 1 (current):** Linear elasticity (Tri3, Quad4, Tet4, Hex8), benchmarks, MMS convergence, and Python cross-oracle verification.
2. **Phase 2:** Material and geometric nonlinearity — J2 plasticity, Neo-Hookean hyperelasticity, Newton–Raphson with consistent tangents.
3. **Phase 3:** Damage and phase-field fracture.
4. **Phase 4:** Contact mechanics, shell elements, and performance / HPC scaling.
