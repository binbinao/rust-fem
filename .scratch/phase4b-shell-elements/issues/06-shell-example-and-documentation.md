# 4B-06: Shell example, documentation, and usage guide

**Status:** resolved

**Blocked by:** 4B-04, 4B-05

**What to build:**
Add `examples/shell_plate_quad4/` with a committed Quad4 surface mesh in 3D coordinates, `case.json`, README and Chinese operation guide; update `examples/README.md`, root README, GLOSSARY, rules/roadmap and oracle/usage documentation for shell analysis.

**Acceptance criteria:**
- [x] Example runs successfully with the CLI, has a reproducible expected report/output summary (including pressure/BC setup and 6 DOF/node results), and documents shell-only limitations and GUI rejection.
- [x] Mesh/geo fixture demonstrates a flat-facet shell plate and has no default-test Gmsh dependency.
- [x] `examples/README.md` and root README list shell capability, config schema, validation limits, CLI/VTU/JSON fields, and verification/oracle commands.
- [x] `GLOSSARY.md` and local ADR/rules roadmap remain consistent with implemented shell terms.
- [x] No existing example files or user-owned workspace files are modified unintentionally.

## Resolution (4B-06)

- Added `examples/shell_plate_quad4/` with committed `mesh.geo`, Gmsh 2.2 ASCII `mesh.msh` (8x8 Quad4, 81 nodes, 64 elements), `case.json` (`material.kind = "Shell"`, `thickness = 0.01`, `pressure = 10000.0`), English README, and Chinese operation guide.
- Documented the reproducible CLI stdout report (486 total DOF, 322 free DOF, `reaction_sum[2] ≈ -10000 N`, center deflection matching Navier within tolerance), pressure/BC setup, 6-DOF node-interleaved results, VTU `Displacement`/`Rotation` and JSON `shell` metadata, shell-only limitations, stable validation codes, GUI CLI-only rejection, and test/oracle commands.
- Updated `examples/README.md`, root `README.md`, `GLOSSARY.md`, and `.agents/rules/rust-cae.md` for completed Phase 4B shell capability; existing examples and user-owned workspace files were left untouched.
