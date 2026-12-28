# 4C-01: Contact configuration, validation, and result schema

**Status:** ready-for-agent

**Blocked by:** Phase 4A complete

**What to build:**
Add optional `contact` configuration with explicit master/slave boundary Physical Group pairs and optional per-pair penalty stiffness; implement stable validation codes and extend the nonlinear result schema with optional contact summary and nodal contact pressure fields while preserving all existing JSON/CLI output when contact is absent.

**Acceptance criteria:**
- [ ] `contact.pairs` requires non-empty distinct master/slave groups with boundary dimension `dim-1`; multiple independent pairs are accepted; missing/unknown/non-boundary/same/empty groups return stable validation errors.
- [ ] `penalty_stiffness` optional finite positive value is validated; automatic penalty formula context (harmonic mean E_ref, min master characteristic size) is exposed via a deterministic helper and invalid inputs return structured errors.
- [ ] `LinearElastic` (supported kinds) and `J2Plasticity` (PlaneStrain/3D) are allowed with contact; `Neo-Hookean`, `PhaseField`/`fracture`, and `Shell`/shell combinations are rejected with stable codes.
- [ ] `NonlinearAnalysisResult` optional `contact: Option<ContactSummary>` and `nodal_contact_pressure: Option<Vec<f64>>` fields serialize/skip correctly; Phase 1–3 outputs without contact remain byte/semantically unchanged.
- [ ] Tests cover validation, serialization compatibility, and no-partial-output expectations; GUI rejection ticket consumes these errors.
