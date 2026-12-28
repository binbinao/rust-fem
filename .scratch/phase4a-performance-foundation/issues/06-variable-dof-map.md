# 4A-06: Generalized variable-DOF layout

**Status:** resolved

**Blocked by:** 无

**What to build:**
Extend `DofMap`/DOF layout to support variable per-node DOF counts (including 6 DOF/node for future shells) while preserving the existing uniform 3-DOF API and behavior. Keep scalar Dirichlet free-DOF elimination, prescribed non-zero values, reaction recovery, and constraint-conflict errors intact.

**Acceptance criteria:**
- [x] Existing `DofMap::new(n_nodes, dim)`/uniform layouts preserve exact existing indexing and behavior.
- [x] A new layout supports per-node DOF counts (e.g., all nodes 6 DOF, or mixed 3/6) with unique global DOF indexing and `n_total`/`n_free` reporting.
- [x] Scalar Dirichlet constraints can target arbitrary valid node/component pairs on variable layouts; out-of-range and conflicting constraints return structured errors.
- [x] Reactions/free-DOF recovery remain compatible with existing solvers; 4A does not add rotational element physics.
- [x] Unit tests cover uniform/variable layouts, elimination, and conflict/out-of-range cases; all existing tests/oracle pass.

## Resolution (4A-06)

- `DofMap::new(n_nodes, dim)` keeps uniform node-interleaved indexing
  (`dof = node * dim + comp`, `node_offsets[node] = node * dim`) and all existing
  solver paths continue to use uniform layouts unchanged.
- Added `DofMap::from_dof_counts(&[usize])` with checked prefix-sum
  `node_offsets`, node-interleaved contiguous global DOF ranges, overflow
  rejection via `FemError::Mesh`, and `node_dof_count`. `dim` records the maximum
  per-node count while `n_total`/`n_free` and `free_index` report the true total
  and free counts. Uniform, all-6-DOF, and mixed 3/6-DOF layouts are tested for
  unique contiguous global indexing.
- `dof_index` and `add_dirichlet` support arbitrary valid `(node, comp)` pairs on
  variable layouts. Component bounds are per-node; out-of-range node/component
  pairs return structured `FemError::Mesh` with general node/component wording,
  conflicting prescribed values return `FemError::ConflictingConstraint` with the
  global DOF, and duplicate values within tolerance are deduplicated. `finalize`
  assigns contiguous free indices.
- Existing free-DOF elimination, prescribed non-zero values, and reaction
  recovery remain compatible because solvers operate on uniform layouts; no
  rotational element physics or shell behavior was added.
- Unit tests cover uniform indexing preservation, uniform/all-6/mixed variable
  layouts, overflow rejection, scalar Dirichlet elimination, conflicts,
  out-of-range node/component cases, and non-finite prescribed values.

Validation run on this ticket:

```bash
cargo fmt --all -- --check
cargo clippy --offline --all-targets -- -D warnings
cargo test --offline
uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py
```

All commands passed: formatting and clippy (`-D warnings`) were clean, all Rust
unit/integration tests passed (including the `dof::tests` layout/elimination
cases), and the Python cross-oracle printed
`PASS: Python cross-oracle matches rust-fem within explicit tolerances`.
