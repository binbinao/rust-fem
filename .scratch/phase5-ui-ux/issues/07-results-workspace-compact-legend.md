# 5-07: Results workspace sections and compact legend

**Status:** ready-for-agent

**Blocked by:** 5-04

**What to build:**
Reorganize the Results experience into collapsible `Display`, `Probe` and `Analysis Report` sections with a compact legend while preserving all Phase 3/4 result semantics and node-probe behavior.

**Acceptance criteria:**
- [ ] Results status banner communicates solving/no-result/stale/ready; controls stay disabled without a valid result.
- [ ] Inspector has collapsible Display (field, deformation, scale, range), Probe (node probe or hint) and Analysis Report (aligned key-value rows) sections.
- [ ] Legend overlay is compact, keeps field/unit, colorbar, min/max, deformation scale and clickable Min/Max node controls without duplicating the full report.
- [ ] Existing field values, scale/range behavior, result integrity guard, stale-result clearing and node selection semantics are unchanged.
- [ ] Tests cover sections, report formatting, probe content, legend Min/Max and stale/no-result states.
