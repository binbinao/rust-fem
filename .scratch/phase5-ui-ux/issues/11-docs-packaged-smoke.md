# 5-11: Documentation, packaged-app resources and final verification

**Status:** ready-for-agent

**Blocked by:** 5-02, 5-03, 5-04, 5-05, 5-06, 5-07, 5-08, 5-09, 5-10

**What to build:**
Update repository/example/release documentation for Phase 5, verify the packaged macOS app includes bundled examples and CJK font/resources, and run the complete final verification and packaged-app smoke checklist.

**Acceptance criteria:**
- [ ] README, example operation guides and release checklist document Start Screen, bundled examples, Start from CAD/Mesh, Chinese UI, themes, Workflow Stepper, Physical Group descriptors/picking and shortcuts accurately.
- [ ] Packaged `.app/Contents/Resources/` contains the three bundled examples and required font/license attribution; packaged app smoke verifies Start Screen, Open Example, CJK rendering, theme switch and one STP flow.
- [ ] `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --offline -- -D warnings`, full `cargo test --workspace --offline`, opt-in real-Gmsh STP test and Python oracle all pass.
- [ ] Existing core/CLI/`case.json`/VTU/JSON contracts remain unchanged and all Phase 1–4 regression coverage is green.
- [ ] Any temporary worktrees/subagent files are cleaned up; final report records the integration branch, reviewed commit range and verification evidence.
