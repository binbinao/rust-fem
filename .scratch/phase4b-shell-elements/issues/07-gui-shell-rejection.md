# 4B-07: GUI safe rejection for shell configurations

**Status:** ready-for-agent

**Blocked by:** 4B-01

**What to build:**
Update the desktop GUI open case path to detect `material.kind == "Shell"` / shell configuration before modifying project state or writing files, show a clear diagnostic with CLI guidance, and preserve existing linear workflow and Phase 2/3 rejection behavior.

**Acceptance criteria:**
- [ ] Opening a shell `case.json` leaves the current project/model/state unchanged, does not write files, and presents a user-visible diagnostic with CLI guidance.
- [ ] Existing linear GUI open/edit/save/Check/Solve/Results/node-probe regressions pass.
- [ ] Existing nonlinear and phase-field rejection contract tests remain green.
- [ ] GUI tests run headlessly without GPU/Gmsh requirements where applicable; any opt-in GPU test remains opt-in.
