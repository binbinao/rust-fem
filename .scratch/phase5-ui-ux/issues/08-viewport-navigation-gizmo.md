# 5-08: Viewport navigation baseline — Orientation Gizmo and view presets

**Status:** ready-for-agent

**Blocked by:** 5-01

**What to build:**
Add viewport orientation/navigation affordances on top of the existing wgpu viewport: top-right Fit and view preset controls, an XYZ Orientation Gizmo, and 2D XY axes/scale reference while keeping existing orbit/pan/zoom/F/picking behavior.

**Acceptance criteria:**
- [ ] Top-right viewport controls provide Fit, Front/Top/Right/Iso presets for 3D (and XY/reset for 2D) with a readable XYZ orientation indicator.
- [ ] 2D mode shows XY coordinate axes and a scale reference; 3D mode has no default ground grid and preserves model-focused background.
- [ ] Camera preset changes are pure viewport state and do not mutate Mesh/Analysis Case; existing mouse controls, F fit, result legend and node/probe picking remain functional.
- [ ] Unit tests cover camera preset state/orientation mapping; UI tests cover clickable view controls and accessible names.
