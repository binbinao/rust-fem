# 5-10: Contract test migration, documentation and packaged-app smoke

**Status:** ready-for-agent

**Blocked by:** 5-02, 5-03, 5-04, 5-05, 5-06, 5-07, 5-08, 5-09

**What to build:**
Complete the Phase 5 integration: migrate remaining GUI contract/regression tests to the new Chinese/accessible UI contract, update repository/example/release documentation, and verify the packaged `.app` resources and full test/oracle gates.

**Acceptance criteria:**
- [ ] All existing GUI contract tests are migrated to new labels/structure without losing Phase 1–4 rejection/workflow coverage; no obsolete tests are silently removed.
- [ ] README, example operation guides and release checklist describe Start Screen, bundled examples, STP/CAD-Mesh start flow, Chinese UI, themes and shortcuts accurately.
- [ ] Packaged `.app/Contents/Resources/` contains the 3 bundled examples and CJK font/license; packaged smoke verifies Start Screen, example open, CJK rendering, theme switch and one STP flow.
- [ ] `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --offline -- -D warnings`, full `cargo test --workspace --offline`, opt-in real-Gmsh STP test and Python oracle all pass.
- [ ] No changes to core solver, CLI, `case.json` schema or VTU/JSON result contracts are introduced.
