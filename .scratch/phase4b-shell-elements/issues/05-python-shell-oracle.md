# 4B-05: Independent Python shell cross-oracle

**Status:** resolved

**Blocked by:** 4B-03

**What to build:**
Extend `scripts/oracle/verify_oracle.py` with an independent Python Quad4 MITC4 shell reference (membrane/bending patch and/or plate analytical response) and compare Rust CLI/API shell results within explicit tolerances. Preserve all existing oracle checks.

**Acceptance criteria:**
- [x] Python reference independently assembles the shell reference problem and compares Rust shell output (`u_full` translations/rotations, reactions or displacement response) with explicit tolerances.
- [x] Existing linear Q4/Tri3, J2, Neo-Hookean, phase-field oracle checks remain green.
- [x] Oracle command is documented in the ticket resolution; `uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py` passes within default timeout.
- [x] No new Python/Rust dependencies beyond current oracle environment are required.
- [x] Oracle tolerances and comparison fields are deterministic and reproducible.

## Resolution (4B-05)

- Extended `scripts/oracle/verify_oracle.py` with an independent NumPy/SciPy
  Quad4 MITC4 shell reference: right-hand-rule flat-facet local frames, 2x2
  in-plane Gauss membrane/bending integration, MITC4 edge-midpoint covariant
  transverse shear, 3-point Gauss-Legendre through-thickness integration,
  `5/6` shear correction, fixed drilling stabilization, uniform pressure and
  nodal force loads, and Dirichlet free-DOF elimination with reaction recovery.
- Added four shell cross-oracle cases:
  - tilted membrane patch (`3x2`, `2x2` quads) compared with the analytic
    uniform plane-stress displacement field and Python reference;
  - tilted pure-bending patch compared with the analytic uniform-curvature
    field and Python reference;
  - simply supported `16x16` square plate (`L/t = 100`) under uniform pressure
    compared with Python (`u_full` translations/rotations, `reaction_sum`,
    `n_free_dof`, shell metadata, VTU `Displacement`/`Rotation`) and the
    Reissner-Mindlin Navier Fourier series center deflection
    (relative error `2.079e-4` vs tolerance `1e-3`);
  - clamped `4x2` cantilever with tip nodal force compared with Python and
    global reaction equilibrium.
- All existing linear Q4/Tri3, J2 cyclic/uniform, Neo-Hookean uniaxial, and
  phase-field material/notch/compression oracle checks are preserved.
- Comparison fields, quadrature/formulation constants, and explicit tolerances
  are fixed constants in the script, so results are deterministic and
  reproducible without new dependencies.

Oracle command:

```bash
uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py
```

Result: `PASS` in ~1.4s, with all shell cases within their explicit
tolerances (observed Rust-vs-Python `u_full` max abs diffs `~1e-14` to
`~2e-18`; plate center deflection relative error `2.079e-4`).
