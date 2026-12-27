# Changelog

All notable changes to `rust-fem` are documented in this file.

## 0.1.0 - 2026-12-27

### Features
- Linear-elastic 2D/3D finite element solver with Tri3, Quad4, Tet4, and Hex8 elements, sparse Cholesky solve with free-DOF Dirichlet elimination, body forces, surface tractions, and nodal forces.
- JSON `case.json` input and JSON/VTU result output, including nodal displacement and von Mises stress.
- Verification suite with rigid-body modes, patch tests, analytical benchmarks, MMS convergence bands, and an independent Python reference FEM cross-oracle.
- Desktop Pre/Post Processor shell for macOS with Analysis Case creation/opening, material editing and validation, background jobs, and a wgpu 3D viewport with orbit/pan/zoom, physical-group picking, and node picking/highlighting.
- Gmsh 2.2 ASCII mesh import with automatic 4.x/binary conversion through the external Gmsh CLI, cancellation, overwrite confirmation, and atomic project persistence.
- Mesh generation from STEP/STP, BREP, and `.geo` through the external Gmsh CLI: automatic 2D Tri3 / 3D Tet4 detection, optional global `MeshSizeMax`, `curve_<tag>` / `surface_<tag>` boundary physical groups, `domain` group, IGES/IGS rejection, cancellation, and atomic persistence.
- macOS arm64 packaging via `cargo-packager` producing `rust-fem Pre-Post.app` and `.dmg` (ad-hoc signed, minimum macOS 11.0, Gmsh not bundled).
- Project licensing under `MIT OR Apache-2.0`.

### Fixes
- Hardened CAD/GEO mesh generation: literal physical-group names, MSH 2.2 ASCII with `Mesh.SaveAll=0`, large probe entity tags, UTF-8 path validation, and `.geo` option overrides.
- Made temporary/staging identifiers collision-safe under parallel jobs.

### Notes
- **v0.1.0 preview scope:** the desktop app currently covers the shell, Analysis Case/material editing, viewport interaction, and mesh import/generation. GUI boundary-condition/load editing, Check Model/Solve, result visualisation, and node-probe/extrema workflows are planned for follow-up releases.
- **macOS requirements:** Apple Silicon (arm64), macOS 11.0 or later, and an external Gmsh CLI >= 4.0 for MSH conversion and CAD/`.geo` generation (`brew install gmsh`, or set `RUST_FEM_GMSH`).
- **Ad-hoc signing:** v0.1.0 is not Developer ID signed or notarized. On first launch right-click the app and choose **Open**, or clear quarantine with `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`.
- Release archives are published with a SHA-256 checksum file; verify with `shasum -a 256 -c <file>.sha256`.
