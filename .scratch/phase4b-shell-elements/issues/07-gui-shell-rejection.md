# 4B-07: GUI safe rejection for shell configurations

**Status:** resolved

**Blocked by:** 4B-01

**What to build:**
Update the desktop GUI open case path to detect `material.kind == "Shell"` / shell configuration before modifying project state or writing files, show a clear diagnostic with CLI guidance, and preserve existing linear workflow and Phase 2/3 rejection behavior.

**Acceptance criteria:**
- [x] Opening a shell `case.json` leaves the current project/model/state unchanged, does not write files, and presents a user-visible diagnostic with CLI guidance.
- [x] Existing linear GUI open/edit/save/Check/Solve/Results/node-probe regressions pass.
- [x] Existing nonlinear and phase-field rejection contract tests remain green.
- [x] GUI tests run headlessly without GPU/Gmsh requirements where applicable; any opt-in GPU test remains opt-in.

## Resolution (4B-07)

- Updated `crates/rust-fem-gui/src/project_io.rs` so `load_config` and `reject_unsupported_config` detect `material.kind == "Shell"` or a top-level `shell` block and return a CLI-only diagnostic before mutating project/model state or writing files, while preserving nonlinear and phase-field rejection paths.
- Added headless contract tests in `crates/rust-fem-gui/tests/shell_rejection_contract.rs` covering project preservation, opening without a project, and dirty-project rejection before prompt/save; existing linear GUI and Phase 2/3 rejection regressions remain green.
