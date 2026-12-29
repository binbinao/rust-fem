# 5-02: Workflow Step model, App Bar, Step Action Bar and Context Banner

**Status:** ready-for-agent

**Blocked by:** 5-01

**What to build:**
Introduce the non-blocking `Mesh → Setup → Solve → Results` Workflow Step model derived from existing AppState/ProjectState state, replace the eight-button toolbar with the App Bar + step-specific action bar, add the context Step Blocker banner and auto-advance behavior.

**Acceptance criteria:**
- [ ] Workflow step status/blockers are derived from mesh/material/BC-load/validation/solve/result state; no duplicated model state.
- [ ] Top chrome has MenuBar + App Bar (project name/saved state, stepper, Save, theme toggle) + Step Action Bar (Mesh: Generate/Import; Setup: Check Model; Solve: Solve/Check Model; Results: no primary action).
- [ ] Clicking any step changes outline/inspector context without locking; auto-advance occurs after successful mesh generation/import and after Solve, with manual navigation override.
- [ ] Context banner shows prioritized blockers and links/actions to resolve them; disabled actions expose visible reasons.
- [ ] Background mesh/solve progress is surfaced near the relevant step/action.
- [ ] `egui_kittest` tests cover step states, blockers, auto-advance, navigation freedom and action bar behavior.
