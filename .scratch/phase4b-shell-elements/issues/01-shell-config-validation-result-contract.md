# 4B-01: Shell configuration, validation, and result contract

**Status:** ready-for-agent

**Blocked by:** Phase 4A complete

**What to build:**
Add `material.kind = "Shell"`, the `shell` configuration block (`thickness`, optional `pressure`), stable shell validation codes, and public shell result type/contract for linear Quad4 MITC4 cases. Keep existing materials/configurations unchanged.

**Acceptance criteria:**
- [ ] `material.kind = "Shell"` with `LinearElastic` and required finite positive `shell.thickness` parses/serializes; optional finite `shell.pressure` defaults to 0.
- [ ] Stable validation errors reject missing/invalid thickness, shell block without `Shell`, non-LinearElastic material with `Shell`, nonzero `body_force`, non-empty `surface_tractions`, `fracture`, `contact`, out-of-range Dirichlet components, and unsupported mesh material combinations.
- [ ] Existing linear/J2/Neo-Hookean/phase-field configs and results remain unchanged.
- [ ] `ShellAnalysisResult` API shape is defined with `u_full`/`reaction_forces` length `6*n_nodes` and report fields `6` DOF/node; CLI result contract documented for later tickets.
- [ ] Validation tests cover all stable codes and no-partial-write behavior expectations.
