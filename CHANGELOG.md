# Changelog

All notable changes to `rust-fem` are documented in this file.

## 0.7.2 - 2026-12-30

### Features
- Added `examples/shallow_arch_buckling_3d/`: a GUI-openable 3D linear-elastic shallow arch buckling-mode demonstration with fixed end supports, downward body force, Gmsh 2.2 Tet4 mesh (1,872 nodes / 6,930 elements), expected CLI results, and bilingual run guides.
- Added an examples index entry for the new 3D shallow arch case.

### Notes
- **macOS requirements:** Apple Silicon (arm64), macOS 11.0 or later, and an external Gmsh CLI >= 4.0 for MSH conversion, CAD/`.geo`/STP generation, and regenerating example meshes (`brew install gmsh`, or set `RUST_FEM_GMSH`).
- **Ad-hoc signing:** v0.7.2 is not Developer ID signed or notarized. On first launch right-click the app and choose **Open**, or clear quarantine with `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`.
- **Updated build:** `CFBundleVersion = 20261229.233307`; `rust-fem-prepost_0.7.2_aarch64.dmg` SHA-256 `e31b0c24885ae90bc40c86b19a6fcdf1fe1c21fa3e4a647b5bf8636de8fc9382`.
- Release archives are published with a SHA-256 checksum file; verify with `shasum -a 256 -c <file>.sha256`.

## 0.7.1 - 2026-12-29

### Features
- Refined Start Screen action rows with painted cards, shortcut pills, richer recent-case items and a Gmsh readiness badge.
- Upgraded Diagnostics Drawer rows to card surfaces and added a version label in the collapsed status bar.
- Improved Inspector key/value rows with monospace values and added borders to the step-action and viewport toolbars.

### Notes
- **macOS requirements:** Apple Silicon (arm64), macOS 11.0 or later, and an external Gmsh CLI >= 4.0 for MSH conversion, CAD/`.geo`/STP generation, and regenerating example meshes (`brew install gmsh`, or set `RUST_FEM_GMSH`).
- **Ad-hoc signing:** v0.7.1 is not Developer ID signed or notarized. On first launch right-click the app and choose **Open**, or clear quarantine with `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`.
- **Updated build:** `CFBundleVersion = 20261229.142622`; `rust-fem-prepost_0.7.1_aarch64.dmg` SHA-256 `787badbf0365a11e8af0a2550353c891b479e367b71914a706a2618381dfc06d`.
- Release archives are published with a SHA-256 checksum file; verify with `shasum -a 256 -c <file>.sha256`.

## 0.7.0 - 2026-12-29

### Features
- **Pre/Post GUI visual redesign:** rebuilt the workbench around a light, airy CAE visual system derived from the Ardot reference design: white title/menu bar with flat menus, compact module tabs with colored status summary, 300px Model Outline with summary metrics, 320px Inspector, white viewport toolbar, deep-navy gradient viewport with compact orientation gizmo and 2D scale reference, and a status-bar Diagnostics Drawer.
- Restyled the Start Screen with two-column cards, quick actions, Recent Cases and Gmsh status; long Recent-Case and Physical-Group labels are shortened visually while retaining full accessible names.
- Refreshed Dark/Light theme tokens (light workspace `#F1F4F9`, white panels, `#E2E8F0` borders, `#0F172A`/`#475569` text hierarchy, `#2563EB` accent, navy viewport gradient) plus shared buttons, badges, banners, selectable controls and compact outline density.
- Consolidated the viewport Fit control as `适配视图` in the viewport toolbar alongside Front/Top/Right/Iso presets; the orientation gizmo remains a compact dark overlay and the 2D scale reference moves to bottom-right. Core solver, CLI, `case.json`, VTU/JSON contracts are unchanged.

### Tests
- Updated `egui_kittest` contracts for the new theme palette/focus ring, consolidated Fit label, Start Screen labels, shell text and keyboard tab order; all 499 workspace tests pass.

### Notes
- **macOS requirements:** Apple Silicon (arm64), macOS 11.0 or later, and an external Gmsh CLI >= 4.0 for MSH conversion, CAD/`.geo`/STP generation, and regenerating example meshes (`brew install gmsh`, or set `RUST_FEM_GMSH`).
- **Ad-hoc signing:** v0.7.0 is not Developer ID signed or notarized. On first launch right-click the app and choose **Open**, or clear quarantine with `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`.
- **Updated build:** `CFBundleVersion = 20261229.133812`; `rust-fem-prepost_0.7.0_aarch64.dmg` SHA-256 `779b6d9df1627d857eb72c8b19b5c10d7ad995fffc23ab0553ae0b6d1e064039`.
- Release archives are published with a SHA-256 checksum file; verify with `shasum -a 256 -c <file>.sha256`.

## 0.6.0 - 2026-12-29

### Features
- **Phase 5 GUI workbench redesign:** replaced the flat toolbar with a Chinese-first Pre/Post workbench shell: Start Screen (New/Open/example/recent cases/Start from CAD/Mesh), project identity and save state, non-blocking `Mesh → Setup → Solve → Results` Workflow Stepper, step-specific primary actions and a contextual Step Blocker banner.
- Added a stage-grouped collapsible Model Outline, sectioned Inspector forms with inline validation and delete confirmation, a collapsible Diagnostics Drawer with severity filters/Clear/target jumps, and reorganized Results (`Display` / `Probe` / `Analysis Report`) with a compact legend and Min/Max node navigation.
- Added Geometry Descriptor labels for boundary Physical Groups, name/descriptor/dimension/tag filtering, and `从视口拾取` Viewport Target Pick for Dirichlet and Surface Traction groups.
- Added viewport navigation controls: Fit, Front/Top/Right/Iso presets, XYZ Orientation Gizmo, and 2D XY axes/scale reference while preserving orbit/pan/zoom and `F` fit.
- Added Chinese-first UI copy with canonical English domain terms, centralized UI strings, global keyboard shortcuts (`Mod+N/O/S/Shift+S`, `Mod+1..4`, `F`, `Esc`), focus rings and accessible names.
- Added Dark/Light/System Design Tokens, persisted theme/panel/diagnostics preferences, atomic JSON persistence, recent-case history, bundled Noto Sans SC CJK font fallback with OFL attribution, and three bundled examples in packaged resources.
- Preserved core solver, CLI, `case.json`, VTU/JSON contracts and existing rejection of nonlinear/phase-field/shell/contact cases in the GUI.

### Documentation
- Updated README, `GLOSSARY.md`, example indexes and Chinese operation guides for the new Start Screen, workflow stepper, themes, Physical Group descriptors/picking, results workspace and shortcuts.

### Tests
- Added and migrated `egui_kittest` behavior contracts for workflow shell/blockers, Start Screen/examples/recents, outline/inspector layout, Physical Group descriptors/picking, Diagnostics Drawer, Results workspace, viewport navigation, keyboard/accessibility, Chinese localization, theme/font foundation and packaging resources.
- Added an opt-in real-Gmsh STP full-flow regression test and kept default tests GPU- and Gmsh-free.

### Notes
- **macOS requirements:** Apple Silicon (arm64), macOS 11.0 or later, and an external Gmsh CLI >= 4.0 for MSH conversion, CAD/`.geo`/STP generation, and regenerating example meshes (`brew install gmsh`, or set `RUST_FEM_GMSH`).
- **Ad-hoc signing:** v0.6.0 is not Developer ID signed or notarized. On first launch right-click the app and choose **Open**, or clear quarantine with `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`.
- **Updated build:** `CFBundleVersion = 20261229.122328`; `rust-fem-prepost_0.6.0_aarch64.dmg` SHA-256 `169cface0850d791d916bc8a0022326ae8070fe6f292a195ab7d12e26ee2b36c`.
- Release archives are published with a SHA-256 checksum file; verify with `shasum -a 256 -c <file>.sha256`.

## 0.5.2 - 2026-12-29

### Documentation
- Added 2D and 3D STP import full-workflow examples (`examples/stp_plate_2d/`, `examples/stp_box_3d/`) with committed `.stp` geometry, generated Gmsh 2.2 meshes, saved `case.json`, expected CLI reports, and Chinese operation guides.
- Updated the example indexes/README and documented the opt-in real-Gmsh test command.

### Tests
- Added an opt-in real-Gmsh STP end-to-end test covering Generate Mesh → material/BC/load → Check Model → Solve → Results probe → Save for both 2D Tri3 and 3D Tet4 examples.

### Notes
- **macOS requirements:** Apple Silicon (arm64), macOS 11.0 or later, and an external Gmsh CLI >= 4.0 for MSH conversion, CAD/`.geo`/STP generation, and regenerating example meshes (`brew install gmsh`, or set `RUST_FEM_GMSH`).
- **Ad-hoc signing:** v0.5.2 is not Developer ID signed or notarized. On first launch right-click the app and choose **Open**, or clear quarantine with `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`.
- **Updated build:** `CFBundleVersion = 20261229.004837`; `rust-fem-prepost_0.5.2_aarch64.dmg` SHA-256 `2ccc708c693bb64496266cb1982bceab3196b68ff7444774eb10be0c9cd5ff3b`.
- Release archives are published with a SHA-256 checksum file; verify with `shasum -a 256 -c <file>.sha256`.

## 0.5.1 - 2026-12-29

### Documentation
- Synchronized the expected CLI/VTU/JSON results in the Phase 2–4 example READMEs and Chinese operation guides with the current solver output (J2 plastic cantilever 36 Newton iterations, hyperelastic and phase-field load-step residuals, damage/stress checks).
- Completed the `cantilever_3d` README expected report with residual fields.

### Notes
- **macOS requirements:** Apple Silicon (arm64), macOS 11.0 or later, and an external Gmsh CLI >= 4.0 for MSH conversion, CAD/`.geo` generation, and regenerating example meshes (`brew install gmsh`, or set `RUST_FEM_GMSH`).
- **Ad-hoc signing:** v0.5.1 is not Developer ID signed or notarized. On first launch right-click the app and choose **Open**, or clear quarantine with `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`.
- **Updated build:** `CFBundleVersion = 20261229.002815`; `rust-fem-prepost_0.5.1_aarch64.dmg` SHA-256 `2a94f5f492d14c4982d26cbed029921af3f941ab4dfba1d12f98873f9d0f24ba`.
- Release archives are published with a SHA-256 checksum file; verify with `shasum -a 256 -c <file>.sha256`.

## 0.5.0 - 2026-12-28

### Features
- **Phase 4A performance foundation:** added a shared `FemWorkspace`/element kernel, deterministic CSR sparse pattern with symbolic LLT reuse, `rayon` parallel assembly/residual, `MeshTopology` with unified boundary integration, variable per-node DOF layout, and an opt-in core benchmark harness with benchmark matrix/validation report.
- **Phase 4B linear shell elements:** added flat-facet Quad4 MITC4 shell elements with 6 DOF/node, single-layer isotropic thickness, `nodal_forces`/`shell.pressure` loads, shell CLI/VTU/JSON outputs, verification benchmarks (rigid modes, patch tests, Navier plate, shear-locking convergence, MMS), independent Python shell oracle, CLI-only GUI rejection, and the `shell_plate_quad4` example.
- **Phase 4C contact mechanics:** added small-strain frictionless small-sliding penalty node-to-segment contact with explicit master/slave boundary Physical Group pairs, automatic or explicit penalty stiffness, active-set Newton with adaptive load stepping/cutback/rollback, `LinearElastic` and `J2Plasticity` support, contact CLI/VTU/JSON outputs (`ContactPressure`, `nodal_contact_pressure`, contact summary), verification suite, independent Python contact oracle, CLI-only GUI rejection, and `contact_compression_2d`/`contact_compression_3d` examples.
- Added GUI rejection contracts for shell and contact Analysis Cases while preserving the Phase 1 linear GUI workflow.

### Documentation
- Updated README, GLOSSARY, project rules/roadmap, examples index, Phase 4 examples/operation guides, and Phase 4 verification records.

### Notes
- **macOS requirements:** Apple Silicon (arm64), macOS 11.0 or later, and an external Gmsh CLI >= 4.0 for MSH conversion, CAD/`.geo` generation, and regenerating example meshes (`brew install gmsh`, or set `RUST_FEM_GMSH`).
- **Ad-hoc signing:** v0.5.0 is not Developer ID signed or notarized. On first launch right-click the app and choose **Open**, or clear quarantine with `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`.
- **Updated build:** `CFBundleVersion = 20261228.152729`; `rust-fem-prepost_0.5.0_aarch64.dmg` SHA-256 `513d4bc7ee47bc97c84f4fb59cc89ce42145b521a4a3985add74d18097a73b03`.
- Release archives are published with a SHA-256 checksum file; verify with `shasum -a 256 -c <file>.sha256`.

## 0.4.0 - 2026-12-28

### Features
- Added small-strain, quasi-static **phase-field fracture** analysis using the AT2 model, volumetric-deviatoric tensile/compressive split, quadratic degradation with configurable residual stiffness, irreversible history field, and a continuous nodal P1 damage field.
- Added initial-crack seeding through mesh Physical Groups (nodes fixed at `d = 1`), `PlaneStrain` and `ThreeDimensional` support across Tri3, Quad4, Tet4, and Hex8 elements, staggered alternate minimization with damage/mechanical convergence checks, and adaptive Phase 2 load stepping with cutback rollback of displacement, damage, and history field.
- Extended `case.json` with an optional top-level `fracture` block attached to `LinearElastic` materials, including `PhaseFieldAT2`, critical energy release rate, fracture length scale, residual stiffness, initial crack group, and damage tolerance; added stable validation codes and rejection of nonlinear materials, `PlaneStress`, and invalid fracture parameters.
- CLI automatically dispatches phase-field cases and prints load-step/stagger/cutback/max-damage summaries; final-step VTU includes `Damage`, JSON includes `nodal_damage`, and `NodalVonMises` uses degraded stress. Failed solves exit non-zero without writing partial outputs; Phase 1/2 outputs remain unchanged.
- Desktop GUI safely rejects opening phase-field `case.json` files with a clear diagnostic and CLI guidance without modifying the current project; existing linear and nonlinear rejection workflows remain intact.
- Added phase-field analytical/patch/MMS convergence, matrix symmetry/SPD, negative-Jacobian, cutback rollback, 2D single-edge notched tension, 3D notched block, CLI/output, and GUI regression tests, plus independent Python cross-oracle coverage for phase-field material, notched CLI, and uniform compression cases.
- Added runnable `examples/sent_phase_field_2d/` and `examples/notched_block_phase_field_3d/` cases with meshes, `case.json`, README files, and Chinese operation guides.

### Documentation
- Updated README, GLOSSARY, project rules/roadmap, and examples index with Phase 3 phase-field capabilities, configuration, verification/oracle commands, and usage notes.

### Notes
- **macOS requirements:** Apple Silicon (arm64), macOS 11.0 or later, and an external Gmsh CLI >= 4.0 for MSH conversion, CAD/`.geo` generation, and regenerating example meshes (`brew install gmsh`, or set `RUST_FEM_GMSH`).
- **Ad-hoc signing:** v0.4.0 is not Developer ID signed or notarized. On first launch right-click the app and choose **Open**, or clear quarantine with `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`.
- **Updated build:** `CFBundleVersion = 20261228.111902`; `rust-fem-prepost_0.4.0_aarch64.dmg` SHA-256 `237b9a2898c061d5f5aaa3b0f4b6a77ccfa03c7a551adfe59ede1cd47b69bf6e`.

## 0.3.0 - 2026-12-28

### Features
- Added nonlinear static analysis with **J2 plasticity** (small-strain, rate-independent von Mises with linear isotropic hardening, radial return mapping, and consistent algorithmic tangent; `PlaneStrain` Tri3/Quad4 and `ThreeDimensional` Tet4/Hex8; `hardening_modulus = 0` gives ideal plasticity) and **Neo-Hookean hyperelasticity** (compressible Total Lagrangian finite strain, Cauchy stress, material + geometric consistent tangent, and non-positive `det F` rejection; `PlaneStrain` and `ThreeDimensional`).
- Added load-controlled proportional nonlinear solving with adaptive load stepping, Newton–Raphson, backtracking line search, cutback/material-state rollback, structured failure diagnostics, final `Equivalent Plastic Strain` output, and per-load-step summaries.
- Extended `case.json` with `material.model` (`LinearElastic` default, `J2Plasticity`, `NeoHookean`) and an optional `nonlinear` solver block with stable validation codes; existing linear cases remain compatible, and nonlinear `PlaneStress` is rejected.
- CLI automatically dispatches linear vs nonlinear cases; nonlinear reports include load-step/convergence summaries and final-step VTU/JSON results (J2 adds `EquivalentPlasticStrain` / `nodal_equivalent_plastic_strain`). Failures exit non-zero without writing partial outputs; linear output remains unchanged.
- Desktop GUI safely rejects opening nonlinear `case.json` files with a clear diagnostic while leaving the current project unchanged; the linear GUI workflow is unchanged.
- Added material-point, analytical benchmark, consistent-tangent finite-difference, patch/MMS convergence, cutback/failure, CLI/output, and GUI regression tests, plus an expanded independent Python cross-oracle for J2 cyclic/uniform and Neo-Hookean uniaxial cases.
- Added runnable `examples/cantilever_plastic_2d/` and `examples/block_hyperelastic_3d/` cases with meshes, `case.json`, README files, and Chinese operation guides.

### Fixes
- Corrected Tri3 three-point quadrature coordinates so Tet4 triangular-face boundary traction integration is exact; linear 2D Tri3 results are unchanged, while linear Tet4 non-uniform traction results are corrected.
- CLI now reports an error instead of silently ignoring a `nonlinear` block supplied with a `LinearElastic` material.

### Documentation
- Updated README, GLOSSARY, project rules/roadmap, and examples index with Phase 2 nonlinear capabilities, configuration, verification/oracle commands, and usage notes.

### Notes
- **macOS requirements:** Apple Silicon (arm64), macOS 11.0 or later, and an external Gmsh CLI >= 4.0 for MSH conversion, CAD/`.geo` generation, and regenerating example meshes (`brew install gmsh`, or set `RUST_FEM_GMSH`).
- **Ad-hoc signing:** v0.3.0 is not Developer ID signed or notarized. On first launch right-click the app and choose **Open**, or clear quarantine with `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`.
- **Updated build:** `v0.3.0` macOS release asset SHA-256 `cb09f80e7d26716d6c821d7f5175cf2bb0bdf036d81b39e5136d2339e9a48e27` (`CFBundleVersion=20261228.090117`).
- Release archives are published with a SHA-256 checksum file; verify with `shasum -a 256 -c <file>.sha256`.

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
