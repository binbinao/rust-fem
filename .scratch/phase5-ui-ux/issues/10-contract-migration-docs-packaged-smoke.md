# 5-10: Chinese-first localization and GUI contract migration

**Status:** ready-for-agent

**Blocked by:** 5-02, 5-03, 5-04, 5-05, 5-06, 5-07, 5-08, 5-09

**What to build:**
Complete the Chinese-first UI copy across every visible surface introduced or retained in Phase 5, centralize UI strings, retain canonical English domain terms, and migrate all GUI contract tests to the resulting labels/accessibility names without changing behavior.

**Acceptance criteria:**
- [ ] All visible UI copy (menus, App Bar, Workflow Stepper, step actions, context banner, Model Outline, Inspector, Results, Diagnostics Drawer, viewport hints/controls, Start Screen, dialogs/modals, status/error/empty messages, tooltips) is Chinese-first while preserving canonical English domain terms defined in GLOSSARY.
- [ ] UI strings are centralized in a dedicated strings module (Start Screen strings can be merged) with no duplicate hard-coded labels for core controls; no runtime i18n framework is added.
- [ ] Existing GUI contract/regression tests are migrated to the new labels/accessibility names; all Phase 1–4 workflow and rejection coverage remains green and no meaningful test is removed.
- [ ] New/updated kittest tests verify Chinese labels and accessible names on the primary Start Screen → STP/Mesh workflow → Setup → Solve → Results → Probe path.
- [ ] No behavior changes to model commands, core/CLI/`case.json`, or VTU/JSON result contracts are introduced.
