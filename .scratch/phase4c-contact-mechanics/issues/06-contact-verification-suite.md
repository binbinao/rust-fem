# 4C-06: Contact verification suite and benchmarks

**Status:** ready-for-agent

**Blocked by:** 4C-05

**What to build:**
Add comprehensive Phase 4C verification tests: 2D/3D uniform compression contact patch (penalty pressure/penetration/reaction relation), separation/opening/re-closing, multiple pairs, all supported element/dimension combinations, J2 contact patch, AABB near-miss, active-set/SPD checks, and failure/cutback/no-partial-output paths.

**Acceptance criteria:**
- [ ] 2D and 3D uniform contact patch tests match analytical penalty contact pressure/penetration and global equilibrium within explicit tolerances across supported Tri3/Quad4/Tet4/Hex8 combinations.
- [ ] Open/closed/reopened states show zero tensile force, correct active counts, and stable reactions; multiple independent pairs accumulate correctly.
- [ ] J2 contact patch verifies plastic/contact coupling and state continuity; active-set/tangent symmetry tests pass.
- [ ] Failure/cutback tests assert structured diagnostics and untouched output paths; tests require no GPU/Gmsh by default.
- [ ] Existing Phase 1–4B tests remain green; test additions are deterministic and isolated.
