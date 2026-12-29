# 5-04: Model Outline, Inspector shell, collapsible panels and layout baseline

**Status:** ready-for-agent

**Blocked by:** 5-01, 5-02

**What to build:**
Replace the flat left tree with a stage-grouped collapsible Model Outline, apply the new component system to the Inspector, and establish collapsible/resizable panels and the default/minimum window layout baseline.

**Acceptance criteria:**
- [ ] Model Outline groups Mesh + Physical Groups (by dimension), Setup (Material, Boundary Conditions, Loads, Body Force), Solve (validation/solve status) and Results, with collapsible sections and stage-aware selection.
- [ ] Inspector uses sectioned forms with labels, units, inline errors and shared button hierarchy for Material/BC/Load/Body Force/Mesh; immediate-sync editing remains; delete of configured BC/Load/Force requires confirmation.
- [ ] Default window is 1280x800, min 1024x700; left/right panels are resizable/collapsible with persisted collapse state; diagnostics drawer remains separate for ticket 06.
- [ ] Selection from validation/context and step navigation drives outline/inspector consistently; accessible names exist on interactive controls.
- [ ] Tests cover outline grouping/collapse, inspector sections/errors, panel collapse persistence and existing workflow behavior.
