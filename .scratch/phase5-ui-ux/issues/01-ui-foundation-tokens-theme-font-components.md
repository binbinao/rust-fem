# 5-01: Design Tokens, themes, CJK font and shared UI components

**Status:** ready-for-agent

**Blocked by:** none

**What to build:**
Establish the visual and component foundation for the Phase 5 workbench: Design Tokens, Dark/Light/System themes with persisted preference, embedded OFL CJK font fallback, and reusable egui UI primitives. Keep existing core/CLI behavior unchanged.

**Acceptance criteria:**
- [ ] A dedicated theme/token module defines spacing, radii, typography and semantic colors for Dark (default), Light and System modes; colors meet readable contrast.
- [ ] `AppState` exposes theme preference/commands; preference persists to `~/Library/Application Support/rust-fem Pre-Post/preferences.json` (or injectable path seam for tests).
- [ ] Noto Sans SC (or equivalent OFL CJK font) is bundled in `assets/fonts/` with license/attribution and registered as egui fallback at startup; monospace remains for logs/IDs.
- [ ] Shared component primitives exist for section headings, labeled fields with units/errors, primary/secondary/danger buttons, badges, banners, collapsible sections and filter tabs.
- [ ] Existing GUI still compiles and default workspace tests pass; new unit/UI tests cover token/theme selection, preference round-trip and font registration.
