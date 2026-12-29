# Cantilever Q4 Example

中文逐步操作说明（GUI + CLI + 网格重新生成）见 [操作说明.md](操作说明.md)。

A 4 m × 1 m plane-stress linear-elastic cantilever beam discretized with a structured 16 × 4 Quad4 mesh (`mesh.msh`, Gmsh 2.2 ASCII). This example is a **Bundled Example** shipped in `rust-fem Pre-Post.app/Contents/Resources/examples/cantilever_q4`; open it from the Start Screen `打开示例`, which copies it to `~/Documents/rust-fem/examples/cantilever_q4` before opening. See the Chinese operation guide for the Phase 5 workbench steps (Workflow Stepper, Geometry Descriptors, `从视口拾取`, Diagnostics Drawer, Results `显示`/`探针`/`Analysis Report`, viewport navigation, themes and shortcuts).

- Material: `PlaneStress`, Young's modulus $E = 200\text{ GPa}$, Poisson's ratio $\nu = 0.3$
- Boundary conditions: fixed left edge (`u_x = u_y = 0`), downward surface traction $t_y = -1\text{ MPa}$ on the right edge (`right`)
- Output: `cantilever_out.vtu` written alongside `case.json` (open in ParaView to inspect displacement and nodal von Mises stress)

## Run

From the repository root:

```bash
cargo run --release -- examples/cantilever_q4/case.json
```

The CLI prints an `AnalysisReport` JSON summary to stdout (free DOF count, relative residual, reaction sum, equilibrium error, max displacement norm) and writes `examples/cantilever_q4/cantilever_out.vtu`.
