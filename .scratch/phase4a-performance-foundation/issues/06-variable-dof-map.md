# 4A-06: Generalized variable-DOF layout

**Status:** ready-for-agent

**Blocked by:** 无

**What to build:**
Extend `DofMap`/DOF layout to support variable per-node DOF counts (including 6 DOF/node for future shells) while preserving the existing uniform 3-DOF API and behavior. Keep scalar Dirichlet free-DOF elimination, prescribed non-zero values, reaction recovery, and constraint-conflict errors intact.

**Acceptance criteria:**
- [ ] Existing `DofMap::new(n_nodes, dim)`/uniform layouts preserve exact existing indexing and behavior.
- [ ] A new layout supports per-node DOF counts (e.g., all nodes 6 DOF, or mixed 3/6) with unique global DOF indexing and `n_total`/`n_free` reporting.
- [ ] Scalar Dirichlet constraints can target arbitrary valid node/component pairs on variable layouts; out-of-range and conflicting constraints return structured errors.
- [ ] Reactions/free-DOF recovery remain compatible with existing solvers; 4A does not add rotational element physics.
- [ ] Unit tests cover uniform/variable layouts, elimination, and conflict/out-of-range cases; all existing tests/oracle pass.
