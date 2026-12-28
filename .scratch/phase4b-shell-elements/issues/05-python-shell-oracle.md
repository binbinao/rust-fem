# 4B-05: Independent Python shell cross-oracle

**Status:** ready-for-agent

**Blocked by:** 4B-03

**What to build:**
Extend `scripts/oracle/verify_oracle.py` with an independent Python Quad4 MITC4 shell reference (membrane/bending patch and/or plate analytical response) and compare Rust CLI/API shell results within explicit tolerances. Preserve all existing oracle checks.

**Acceptance criteria:**
- [ ] Python reference independently assembles the shell reference problem and compares Rust shell output (`u_full` translations/rotations, reactions or displacement response) with explicit tolerances.
- [ ] Existing linear Q4/Tri3, J2, Neo-Hookean, phase-field oracle checks remain green.
- [ ] Oracle command is documented in the ticket resolution; `uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py` passes within default timeout.
- [ ] No new Python/Rust dependencies beyond current oracle environment are required.
- [ ] Oracle tolerances and comparison fields are deterministic and reproducible.
