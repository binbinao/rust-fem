# 4C-08: Contact examples and documentation

**Status:** resolved

**Blocked by:** 4C-06, 4C-07

**What to build:**
Add `examples/contact_compression_2d/` and `examples/contact_compression_3d/` with meshes, `case.json`, README and Chinese operation guides; update `examples/README.md`, root README, GLOSSARY, rules/roadmap, and oracle/usage documentation for contact.

**Acceptance criteria:**
- [x] Both examples run successfully with the CLI and include reproducible expected report/output summaries, contact pair setup, material/penalty values, and limitations.
- [x] Meshes/case files are committed fixtures and default tests do not require Gmsh; regeneration commands are documented.
- [x] Root/example docs document contact schema, default/explicit penalty, supported materials/limitations, CLI/VTU/JSON contact fields, and verification/oracle commands.
- [x] GLOSSARY/rules roadmap remain consistent with Phase 4C scope.
- [x] Existing examples and user-owned workspace files are not unintentionally modified.
