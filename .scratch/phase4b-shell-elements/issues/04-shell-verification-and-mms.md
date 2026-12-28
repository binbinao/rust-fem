# 4B-04: Shell verification, plate benchmarks, and MMS convergence

**Status:** resolved

**Blocked by:** 4B-03

**What to build:**
Add the full shell verification suite: membrane/bending patch tests, simply supported plate analytic/Navier benchmark, slender plate shear-locking convergence, shell MMS convergence rate bands, symmetry/SPD, rigid-body modes, and failure/validation regressions.

**Acceptance criteria:**
- [x] Simply supported square plate under uniform pressure converges to the analytic Navier solution within documented mesh-dependent tolerances.
- [x] Slender plate/cantilever refinement shows no shear-locking degradation and expected convergence behavior.
- [x] Flat-plate MMS $L_2$/$H_1$ convergence rate bands are tested and pass with explicit tolerances.
- [x] Rigid-body modes yield zero strain energy; stiffness is symmetric and SPD for constrained representative cases.
- [x] Validation/mesh/failure tests cover warped elements, non-Quad4 meshes, invalid thickness/loads, and no partial output.
- [x] Default tests are fast and do not require GPU or Gmsh; existing Phase 1–3 and 4A regressions pass.

## Resolution (4B-04)

- Added `tests/shell_verification.rs` covering multi-element membrane/bending patch tests, simply supported square plate vs Reissner–Mindlin Navier series, slender cantilever shear-locking convergence, flat-plate shell MMS $L_2$/$H_1$ rate bands, folded-shell reciprocity/SPD, and warped/thickness/pressure/failure/no-partial-output regressions.
- Added the shell free-DOF normwise backward-error residual policy and stiffness-scaled global equilibrium check with compensated double-double reaction matvec, keeping thin-shell verification meaningful at machine precision; the force-equilibrium floor uses translational reactions only so rotational moments cannot mask force balance.
- All benchmarks use committed or generated meshes and run by default without GPU or Gmsh; existing Phase 1–3 and 4A regressions remain green. The independent Python cross-oracle is covered separately in 4B-05.
