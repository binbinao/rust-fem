# 4C-07: Independent Python contact cross-oracle

**Status:** ready-for-agent

**Blocked by:** 4C-05

**What to build:**
Extend `scripts/oracle/verify_oracle.py` with an independent small 2D frictionless contact patch reference (penalty active-set NTS for a two-body compression configuration) and compare Rust CLI/API displacement, active contact state, penetration/contact pressure, and reactions within explicit tolerances. Preserve all existing oracle checks.

**Acceptance criteria:**
- [ ] Python reference solves an independent 2D contact patch and compares Rust contact outputs with explicit tolerances.
- [ ] Existing linear/J2/Neo-Hookean/phase-field/shell (when 4B present) oracle checks remain green.
- [ ] Contact oracle compares contact diagnostics and equilibrium consistent with the defined auto/explicit penalty formula.
- [ ] Oracle run command and tolerances are documented; `uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py` passes within default timeout.
- [ ] No extra dependencies are required beyond existing oracle environment.
