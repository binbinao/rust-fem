# 4C-03: Penalty contact kinematics, residual, and tangent

**Status:** ready-for-agent

**Blocked by:** 4C-02

**What to build:**
Implement active normal penalty contact contribution (normal gap/penetration, contact pressure, slave/master residual forces, symmetric SPD tangent) for 2D/3D NTS pairs and integrate the contribution contract with `LinearElastic` and `J2Plasticity` small-strain material evaluation.

**Acceptance criteria:**
- [ ] Open/separated gaps contribute zero residual and tangent; negative gap/penetration produces compressive normal penalty force with no tensile force and contact pressure magnitude consistent with `k_n * penetration`.
- [ ] Contact force and tangent satisfy slave/master equilibrium and global reaction balance; tangent is symmetric positive semidefinite (normal `k_n n⊗n` plus consistent kinematic terms) and respects no `abs(det_j)` masking.
- [ ] Penalty stiffness uses explicit per-pair value or the documented automatic formula; contact pressure and penetration diagnostics are exposed.
- [ ] Unit/patch tests cover 2D/3D NTS projection, active vs separated states, tangent symmetry/SPD, and J2/LinearElastic combinations.
- [ ] No CLI/output changes in this ticket; all existing tests/oracle remain green.
