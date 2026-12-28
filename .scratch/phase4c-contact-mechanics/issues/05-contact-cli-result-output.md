# 4C-05: Contact CLI, VTU/JSON output, and failure contract

**Status:** ready-for-agent

**Blocked by:** 4C-04

**What to build:**
Dispatch contact cases through the CLI and write the extended result output: nonlinear-style report with contact summary fields, VTU final-step `ContactPressure` point data, JSON `nodal_contact_pressure`/contact summary, and no partial outputs on validation/solver failure. Preserve all existing Phase 1–3 formats.

**Acceptance criteria:**
- [ ] CLI recognizes `contact` cases for allowed materials, runs the contact solver, and prints report fields including `n_contact_pairs`, final active contacts, max penetration, and per-load-step contact summaries.
- [ ] VTU writes `Displacement`, `NodalVonMises`, and `ContactPressure` point data where applicable; JSON writes `u_full`, `reaction_sum`, `n_free_dof`, `nodal_contact_pressure`, and contact summary; absent contact preserves existing output exactly.
- [ ] Invalid contact config, unsupported material combos, and solver failures exit non-zero and leave no partial VTU/JSON outputs.
- [ ] CLI/result contract tests cover LinearElastic and J2 contact fixtures; existing CLI/VTU/JSON tests pass.
- [ ] Contact output fields and serialization are deterministic and documented in code/tests.
