# 4C-07: Independent Python contact cross-oracle

**Status:** resolved

**Blocked by:** 4C-05

**What to build:**
Extend `scripts/oracle/verify_oracle.py` with an independent small 2D frictionless contact patch reference (penalty active-set NTS for a two-body compression configuration) and compare Rust CLI/API displacement, active contact state, penetration/contact pressure, and reactions within explicit tolerances. Preserve all existing oracle checks.

**Acceptance criteria:**
- [x] Python reference solves an independent 2D contact patch and compares Rust contact outputs with explicit tolerances.
- [x] Existing linear/J2/Neo-Hookean/phase-field/shell (when 4B present) oracle checks remain green.
- [x] Contact oracle compares contact diagnostics and equilibrium consistent with the defined auto/explicit penalty formula.
- [x] Oracle run command and tolerances are documented; `uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py` passes within default timeout.
- [x] No extra dependencies are required beyond existing oracle environment.

## Resolution (4C-07)

- Extended `scripts/oracle/verify_oracle.py` with an independent NumPy/SciPy
  2D PlaneStrain Quad4 + frictionless penalty NTS active-set reference
  (`ContactPatch2DReference`): own Gmsh 2.2 parsing, own Q4 stiffness
  assembly, owner-centroid outward master-edge normals, clamped `Line2` NTS
  projection into `(g = g_0 + (u_s - sum_a N_a u_{m_a}) . n)`, normal penalty
  pressure `p = k_n * max(0, -g)` with symmetric PSD tangent
  `k_n w w^T`, free-DOF Dirichlet elimination, active-set Newton equilibrium,
  and reaction recovery.
- Added three 2D two-block compression cross-oracle cases:
  - `explicit`: prescribed top compression (`delta = 0.01`), explicit
    `penalty_stiffness = 2000.0`;
  - `auto`: same patch with `penalty_stiffness` omitted, verifying
    `k_n = 10 * E_ref / h_ref = 10 * 1000 / 1 = 10000` and the pressure /
    penetration identity;
  - `force`: nodal vertical force `-25.0` on each top node with bottom fixed
    and top x-guides fixed (nonzero `reaction_sum_y = +50`).
- Compared Rust CLI report/JSON/VTU against the Python reference: `u_full`
  (JSON + VTU `Displacement`), active contact count and active slave-node
  pressure positivity, `max_penetration`, `nodal_contact_pressure`
  (JSON + VTU `ContactPressure`), `n_free_dof`, `reaction_sum`, equilibrium
  relative error, and aligned per-load-step `n_active_contacts` /
  `max_penetration` scaling with `load_factor`.
- Explicit deterministic tolerances (script constants):
  `CONTACT_DISPLACEMENT_RTOL=1e-8`,
  `CONTACT_DISPLACEMENT_ATOL=1e-10`,
  `CONTACT_PRESSURE_RTOL=1e-8`, `CONTACT_PRESSURE_ATOL=1e-8`,
  `CONTACT_PENETRATION_RTOL=1e-8`, `CONTACT_PENETRATION_ATOL=1e-10`,
  `CONTACT_REACTION_RTOL=1e-8`, `CONTACT_REACTION_ATOL=1e-6`,
  `CONTACT_EQUILIBRIUM_ATOL=1e-8`,
  `CONTACT_PENALTY_RTOL=1e-10`, `CONTACT_PENALTY_ATOL=1e-10`,
  `CONTACT_LOAD_STEP_RTOL=1e-7`, `CONTACT_LOAD_STEP_ATOL=1e-10`.
- Preserved all existing Phase 1 linear Q4/Tri3, Phase 2 J2/Neo-Hookean,
  Phase 3 phase-field, and Phase 4B shell oracle checks; no new dependencies
  beyond `numpy`/`scipy`.

Oracle command:

```bash
uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py
```

Result: `PASS` in ~1.6s. Observed Rust-vs-Python contact diffs:
`CONTACT-EXPLICIT` `u_diff=4.770e-18`, `pressure_diff=0.0`,
`pen_diff=0.0`, `reaction_diff=3.553e-15`;
`CONTACT-AUTO` `u_diff=9.541e-18`, `pressure_diff=0.0`,
`pen_diff=0.0`, `reaction_diff=2.087e-14`;
`CONTACT-FORCE` `u_diff=1.058e-16`, `pressure_diff=2.487e-14`,
`reaction_diff=4.263e-14`. All existing oracle cases remained green.
