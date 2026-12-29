# 5-05: Physical Group Geometry Descriptor, filtering and Viewport Target Pick

**Status:** ready-for-agent

**Blocked by:** 5-04

**What to build:**
Make STP-generated Physical Groups understandable and assignable: derive read-only Geometry Descriptor labels from mesh bounds, filter Physical Groups, and support `从视口拾取` target picking for Dirichlet and Surface Traction groups.

**Acceptance criteria:**
- [ ] Geometry Descriptor classifies bbox-aligned boundary groups (2D left/right/top/bottom edges; 3D left/right/front/back/top/bottom faces) within documented bbox tolerance and falls back to neutral centroid descriptors otherwise; raw group names remain canonical.
- [ ] Model Outline and group selectors display raw name + descriptor + dimension/tag; Physical Group lists can be filtered by name/descriptor/dimension/tag.
- [ ] Dirichlet and Surface Traction inspectors provide `从视口拾取`; only compatible boundary-dimension groups are selectable/highlighted; click fills the current target, Esc cancels, and active pick mode is visible.
- [ ] Existing Mesh/physical-group selection, BC/Load editing, validation and `case.json` compatibility remain intact.
- [ ] Unit tests cover descriptor edge cases/fallback; kittest/state tests cover filtering and pick mode assign/cancel/highlight.
