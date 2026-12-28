# 4A-07: Benchmark validation and integration report

**Status:** ready-for-agent

**Blocked by:** 4A-04, 4A-05, 4A-06

**What to build:**
Run the complete 4A benchmark matrix after all shared-core changes, compare against the 4A-01 baseline (serial/parallel, symbolic reuse, assembly/solve/Newton), verify all Phase 1–3 regression and oracle checks, and document benchmark commands/results and any remaining performance bottlenecks.

**Acceptance criteria:**
- [ ] Final benchmark output covers the documented 10k/100k DOF tiers and serial/parallel/symbolic-reuse modes, with nonzero counts and timings.
- [ ] Report compares against baseline with explicit relative speedups/timings and notes whether any target is below baseline; no unmeasured acceleration claims.
- [ ] `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --offline -- -D warnings`, `cargo test --workspace --offline`, and `uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py` pass.
- [ ] Public API/CLI/VTU/JSON contracts are unchanged for all existing cases.
- [ ] No new physics or shell/contact functionality is introduced in 4A.
