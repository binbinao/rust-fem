# 5-06: Diagnostics Drawer, context blocker integration and job status

**Status:** ready-for-agent

**Blocked by:** 5-02, 5-04

**What to build:**
Replace the default-expanded diagnostic log with a collapsible Diagnostics Drawer and integrate actionable error targeting, severity filtering, clearing, and background job progress near the active workflow action.

**Acceptance criteria:**
- [ ] Diagnostics Drawer defaults collapsed (32px), remembers expanded state, supports Errors/Warnings/Info/All filters, Clear, expandable details and target jumps.
- [ ] Validation diagnostics and Step Blockers stay consistent: clearing the visible drawer does not clear active validation/blocker state; context banner links to the target.
- [ ] Mesh generation/import and Solve progress/cancel controls appear near the relevant step/action and App Bar, without crowding primary buttons.
- [ ] Existing structured diagnostics and GUI contract tests remain green after migration to new labels.
- [ ] Tests cover default collapse/expand, filtering, clear, target focus and job progress display.
