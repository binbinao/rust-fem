# Changelog

All notable changes to `rust-fem` are documented in this file.

## 0.2.2 - 2026-12-28

### Documentation
- Stopped tracking the local `docs/` directory in Git and added `/docs/` to `.gitignore`; local documentation remains on disk but is no longer part of the repository or release source archives.

### Notes
- No functional desktop changes; this release rebuilds the macOS package from `main` with the docs-ignore housekeeping.
- **macOS requirements:** Apple Silicon (arm64), macOS 11.0 or later, and an external Gmsh CLI >= 4.0 for MSH conversion, CAD/`.geo` generation, and regenerating example meshes (`brew install gmsh`, or set `RUST_FEM_GMSH`).
- **Ad-hoc signing:** v0.2.2 is not Developer ID signed or notarized. On first launch right-click the app and choose **Open**, or clear quarantine with `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`.
- **Updated build:** `v0.2.2` macOS release asset SHA-256 `fae9c359bd0bb52a6f406f435df7027e206cab6abd27f36fccde99e7470bbc53` (`CFBundleVersion=20261227.233602`).
- Release archives are published with a SHA-256 checksum file; verify with `shasum -a 256 -c <file>.sha256`.

## 0.2.1 - 2026-12-27

### Features
- Added a runnable 3D Hex8 cantilever beam example (`examples/cantilever_3d/`): 4 m × 1 m × 1 m structured 12 × 4 × 4 mesh, `ThreeDimensional` material, fixed left face, downward right-face traction, committed Gmsh 2.2 mesh and CLI verification values.
- Added a top-level `examples/README.md` index linking all runnable cases.

### Documentation
- Added per-case Chinese operation guides (`操作说明.md`) for `cantilever_q4` and `cantilever_3d` covering GUI workflow (open case, Check Model, Solve, Results visualization, node probe/extrema), CLI execution with expected reports, and mesh regeneration commands.
- Linked the operation guides from each example README and the root README.

### Notes
- **macOS requirements:** Apple Silicon (arm64), macOS 11.0 or later, and an external Gmsh CLI >= 4.0 for MSH conversion, CAD/`.geo` generation, and regenerating example meshes (`brew install gmsh`, or set `RUST_FEM_GMSH`).
- **Ad-hoc signing:** v0.2.1 is not Developer ID signed or notarized. On first launch right-click the app and choose **Open**, or clear quarantine with `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`.
- **Updated build:** `v0.2.1` macOS release asset SHA-256 `80b66c340aa9a5973e76dd38f6b759098bc7d7c8af6db64cef0bd95f8b46fd8a` (`CFBundleVersion=20261227.120928`).
- Release archives are published with a SHA-256 checksum file; verify with `shasum -a 256 -c <file>.sha256`.

## 0.2.0 - 2026-12-27

### Features
- Boundary Condition and Load editing (Dirichlet, Surface Traction, Nodal Force, body force) with inline validation, non-finite input blocking, and viewport physical-group/node binding.
- Check Model and background Solve with staged progress (`Solving linear system…`, `Preparing result cache…`), structured diagnostics, result invalidation on model edits, and recovery after failures.
- Results post-processing: contour fields (displacement magnitude, Ux/Uy/Uz, nodal von Mises), Deformed/Undeformed display, True/Auto/Custom scaling, Auto/Manual color ranges, color legend, full Analysis Report summary, and integrity guard against malformed results.
- Node probe and extrema navigation: viewport picking from current displayed positions, 0-based node details (coordinates, displacement components/magnitude, nodal von Mises, reactions, current field value), clickable Min/Max node legend, and blank-click clearing; disabled for stale/no-result states.
- Large-mesh support: background mesh metrics/view/BVH preparation and result field caching with stage text, 64 MiB GPU buffer chunking with multiple `draw_indexed` calls, non-blocking large-mesh soft warnings, and structured GPU limit/allocation diagnostics that preserve the previous scene.
- Node-indexed viewport rendering with separate scalar/displacement buffers, result contour shader, and opt-in 100k-domain-cell release performance benchmark.

### Documentation
- Completed `MIT OR Apache-2.0` licensing metadata and placeholder copyright notices.
- Expanded the user testing guide with BC/load editing, Check Model/Solve, results/probe workflows, and file-boundary notes.
- Recorded macOS ad-hoc packaging verification, quarantine handling, Public Release Gate steps, and packaged `.app` smoke checks.

### Notes
- **macOS requirements:** Apple Silicon (arm64), macOS 11.0 or later, and an external Gmsh CLI >= 4.0 for MSH conversion and CAD/`.geo` generation (`brew install gmsh`, or set `RUST_FEM_GMSH`).
- **Ad-hoc signing:** v0.2.0 is not Developer ID signed or notarized. On first launch right-click the app and choose **Open**, or clear quarantine with `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`.
- **Out of scope:** nonlinear/contact solvers, unit probes/bad-cell highlighting, automatic VTU/JSON export from the GUI, Mac App Store distribution, built-in auto-update, and public Developer ID signing/notarization.
- Release archives are published with a SHA-256 checksum file; verify with `shasum -a 256 -c <file>.sha256`.

## 0.1.0 - 2026-12-27

### Features
- Linear-elastic 2D/3D finite element solver with Tri3, Quad4, Tet4, and Hex8 elements, sparse Cholesky solve with free-DOF Dirichlet elimination, body forces, surface tractions, and nodal forces.
- JSON `case.json` input and JSON/VTU result output, including nodal displacement and von Mises stress.
- Verification suite with rigid-body modes, patch tests, analytical benchmarks, MMS convergence bands, and an independent Python reference FEM cross-oracle.
- Desktop Pre/Post Processor for macOS with Analysis Case creation/opening, material editing and validation, background jobs, and a wgpu 3D viewport with orbit/pan/zoom, physical-group picking, and node picking/highlighting.
- Boundary Condition and Load editing (Dirichlet, Surface Traction, Nodal Force, body force) with inline validation, non-finite input blocking, and viewport physical-group/node binding.
- Check Model, background Solve with staged progress and structured diagnostics, result invalidation on model edits, and recovery after failures.
- Results post-processing: contour fields (displacement magnitude, Ux/Uy/Uz, nodal von Mises), deformed/undeformed display, True/Auto/Custom scaling, auto/manual color ranges, legend, full Analysis Report summary, and integrity guard against malformed results.
- Node probe and extrema navigation: viewport picking from displayed positions, 0-based node details (coordinates, displacement, von Mises, reactions, current field value), clickable Min/Max node legend, and blank-click clearing.
- Large-mesh support: background mesh parsing/view/BVH preparation and result field caching with stage text, 64 MiB GPU buffer chunking, non-blocking large-mesh soft warnings, and structured GPU limit/allocation diagnostics that preserve the previous scene.
- Gmsh 2.2 ASCII mesh import with automatic 4.x/binary conversion through the external Gmsh CLI, cancellation, overwrite confirmation, and atomic project persistence.
- Mesh generation from STEP/STP, BREP, and `.geo` through the external Gmsh CLI: automatic 2D Tri3 / 3D Tet4 detection, optional global `MeshSizeMax`, `curve_<tag>` / `surface_<tag>` boundary physical groups, `domain` group, IGES/IGS rejection, cancellation, and atomic persistence.
- macOS arm64 packaging via `cargo-packager` producing `rust-fem Pre-Post.app` and `.dmg` (ad-hoc signed, minimum macOS 11.0, Gmsh not bundled), with release-gate and quarantine documentation.
- Project licensing under `MIT OR Apache-2.0`.

### Fixes
- Hardened CAD/GEO mesh generation: literal physical-group names, MSH 2.2 ASCII with `Mesh.SaveAll=0`, large probe entity tags, UTF-8 path validation, and `.geo` option overrides.
- Made temporary/staging identifiers collision-safe under parallel jobs.

### Notes
- **v0.1.0 preview scope:** the desktop app covers the full linear-elastic preview workflow: Analysis Case and mesh import/generation, material and BC/load editing, Check Model/background Solve, results visualisation, and node probe/extrema navigation. Nonlinear/contact solvers, unit probes/bad-cell highlighting, automatic VTU/JSON export from the GUI, and public Developer ID signing/notarization remain out of scope.
- **Updated build:** release assets were refreshed for the completed desktop workflow (`CFBundleVersion=20261227.113646`, DMG SHA-256 `0d62e6860c250c6133566ef08a011a06d473eb5a5ce579ffc2583ac9df80b406`).
- **macOS requirements:** Apple Silicon (arm64), macOS 11.0 or later, and an external Gmsh CLI >= 4.0 for MSH conversion and CAD/`.geo` generation (`brew install gmsh`, or set `RUST_FEM_GMSH`).
- **Ad-hoc signing:** v0.1.0 is not Developer ID signed or notarized. On first launch right-click the app and choose **Open**, or clear quarantine with `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`.
- Release archives are published with a SHA-256 checksum file; verify with `shasum -a 256 -c <file>.sha256`.
