# 4C-09: GUI safe rejection for contact configurations

**Status:** ready-for-agent

**Blocked by:** 4C-01

**What to build:**
Update the desktop GUI case-open path to reject any `contact` block before modifying project state or writing files, show a clear diagnostic with CLI guidance, and preserve existing linear/nonlinear/phase-field/shell rejection and linear GUI behavior.

**Acceptance criteria:**
- [ ] Opening a contact `case.json` leaves current project/model/state unchanged, writes no files, and shows user-visible diagnostic with CLI guidance.
- [ ] Existing linear GUI open/edit/save/Check/Solve/Results/node-probe regressions pass.
- [ ] Existing nonlinear/phase-field/shell rejection contracts remain green.
- [ ] GUI rejection has contract tests and does not require GPU/Gmsh by default.
