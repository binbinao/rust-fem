# 4B-01: Shell configuration, validation, and result contract

**Status:** resolved

**Blocked by:** Phase 4A complete

**What to build:**
Add `material.kind = "Shell"`, the `shell` configuration block (`thickness`, optional `pressure`), stable shell validation codes, and public shell result type/contract for linear Quad4 MITC4 cases. Keep existing materials/configurations unchanged.

**Acceptance criteria:**
- [x] `material.kind = "Shell"` with `LinearElastic` and required finite positive `shell.thickness` parses/serializes; optional finite `shell.pressure` defaults to 0.
- [x] Stable validation errors reject missing/invalid thickness, shell block without `Shell`, non-LinearElastic material with `Shell`, nonzero `body_force`, non-empty `surface_tractions`, `fracture`, `contact`, out-of-range Dirichlet components, and unsupported mesh material combinations.
- [x] Existing linear/J2/Neo-Hookean/phase-field configs and results remain unchanged.
- [x] `ShellAnalysisResult` API shape is defined with `u_full`/`reaction_forces` length `6*n_nodes` and report fields `6` DOF/node; CLI result contract documented for later tickets.
- [x] Validation tests cover all stable codes and no-partial-write behavior expectations.

## Resolution (4B-01)

- Added `material.kind = "Shell"` and the `shell` config block in `src/io/config.rs`: `thickness` is required, finite and positive, `pressure` is optional, finite and defaults to `0.0`, and configs round-trip through JSON without changing continuum defaults.
- Added stable `SHELL_CONFIG_INVALID`, `SHELL_NOT_APPLICABLE`, `SHELL_MESH_UNSUPPORTED`, and `SHELL_LOAD_UNSUPPORTED` codes in `src/validation.rs`, rejecting invalid thickness/pressure, unsupported `Shell` material/model/mesh combinations, `fracture`/`contact`/nonlinear blocks, nonzero `body_force`, non-empty `surface_tractions`, and Dirichlet components `>= 6`.
- Defined public `ShellAnalysisResult` in `src/analysis/mod.rs` with 6 DOF/node contract validation (`validate_contract`), `DOF_PER_NODE = 6`, and documented CLI/VTU/JSON result semantics for later tickets. `SHELL_DOF_PER_NODE` is defined once in `src/element/shell_quad4.rs` and re-exported from the analysis module.
- `tests/shell_config_validation_contract.rs` covers config parsing/defaults/round-trip, all stable validation codes, result contract enforcement, and no-partial-write behavior; existing linear, J2, Neo-Hookean, and phase-field configurations/results remain unchanged.
