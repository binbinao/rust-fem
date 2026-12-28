# 4B-06: Shell example, documentation, and usage guide

**Status:** ready-for-agent

**Blocked by:** 4B-04, 4B-05

**What to build:**
Add `examples/shell_plate_quad4/` with a committed Quad4 surface mesh in 3D coordinates, `case.json`, README and Chinese operation guide; update `examples/README.md`, root README, GLOSSARY, rules/roadmap and oracle/usage documentation for shell analysis.

**Acceptance criteria:**
- [ ] Example runs successfully with the CLI, has a reproducible expected report/output summary (including pressure/BC setup and 6 DOF/node results), and documents shell-only limitations and GUI rejection.
- [ ] Mesh/geo fixture demonstrates a flat-facet shell plate and has no default-test Gmsh dependency.
- [ ] `examples/README.md` and root README list shell capability, config schema, validation limits, CLI/VTU/JSON fields, and verification/oracle commands.
- [ ] `GLOSSARY.md` and local ADR/rules roadmap remain consistent with implemented shell terms.
- [ ] No existing example files or user-owned workspace files are modified unintentionally.
