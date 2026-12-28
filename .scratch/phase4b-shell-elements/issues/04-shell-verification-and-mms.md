# 4B-04: Shell verification, plate benchmarks, and MMS convergence

**Status:** ready-for-agent

**Blocked by:** 4B-03

**What to build:**
Add the full shell verification suite: membrane/bending patch tests, simply supported plate analytic/Navier benchmark, slender plate shear-locking convergence, shell MMS convergence rate bands, symmetry/SPD, rigid-body modes, and failure/validation regressions.

**Acceptance criteria:**
- [ ] Simply supported square plate under uniform pressure converges to the analytic Navier solution within documented mesh-dependent tolerances.
- [ ] Slender plate/cantilever refinement shows no shear-locking degradation and expected convergence behavior.
- [ ] Flat-plate MMS $L_2$/$H_1$ convergence rate bands are tested and pass with explicit tolerances.
- [ ] Rigid-body modes yield zero strain energy; stiffness is symmetric and SPD for constrained representative cases.
- [ ] Validation/mesh/failure tests cover warped elements, non-Quad4 meshes, invalid thickness/loads, and no partial output.
- [ ] Default tests are fast and do not require GPU or Gmsh; existing Phase 1–3 and 4A regressions pass.
