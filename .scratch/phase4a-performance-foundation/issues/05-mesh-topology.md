# 4A-05: `MeshTopology` and unified boundary integration

**Status:** resolved

**Blocked by:** 4A-02

**What to build:**
Add a derived `MeshTopology` index beside `Mesh` with node↔cell adjacency, face/edge→owner domain cell(s), boundary outward normals, face/edge characteristic sizes, and duplicate-node detection. Route existing boundary quadrature/traction integration through the shared topology helpers. Do not mutate `Mesh`.

**Acceptance criteria:**
- [x] Topology correctly resolves node→cells, boundary edge/face owners, outward normals, and edge/face sizes on 2D/3D fixtures; ambiguous/missing owners return structured errors for callers that require ownership.
- [x] Duplicate-node queries are deterministic and tested.
- [x] Existing boundary traction/load integration produces the same results within existing test tolerances, using shared topology where applicable.
- [x] Original `Mesh` nodes/cells/physical groups remain unchanged; existing tests and Python oracle pass.
- [x] Topology API is suitable for future shell surface/contact queries without adding a second mesh adjacency implementation.

## Resolution (4A-05)

- Added `src/mesh/topology.rs` with read-only `MeshTopology` derived beside `Mesh`
  (borrows `&Mesh`, never mutates nodes/cells/physical groups): node→all-cell and
  node→domain-cell adjacency in mesh order, canonical sorted-node `FaceKey` and
  `MeshFace` entries with deterministic owner lists, single-owner outward normals
  from the owning domain cell, shared 2D/3D boundary quadrature/size helpers, and
  structured `FemError::Mesh` errors for missing/ambiguous owners and degenerate
  faces. `MeshTopology` also exposes boundary-cell index/owner/normal/size/quadrature
  queries and 3D face queries usable by future shell/contact code.
- Duplicate-node grouping uses a 1e-12 spatial hash over 27 neighboring cells plus
  union-min components, replacing the quadratic x-slab sweep. Groups remain sorted
  by smallest node index with ascending members; tests cover deterministic repeat
  queries, identical and chained duplicates, a 64-node planar slab with shared x,
  tolerance-boundary pairs, and negative coordinates.
- Surface traction integration and traction resultants now consume the shared
  topology helpers. `MeshTopology::for_analysis` keeps strict connectivity errors
  for domain cells while skipping malformed auxiliary Point/Line2 cells that
  solver analysis previously ignored; consumed boundary cells are still validated
  with structured errors. Analyses build boundary topology once and pass it to
  traction integration and resultant/equilibrium checks instead of rebuilding it
  per traction. Public `MeshTopology::new` retains strict validation of all cells.
- Validation tests cover 2D Quad4 and 3D Hex8/Tet4 adjacency, boundary owners,
  outward normals, edge/face sizes, interior ambiguity, missing owners, read-only
  mesh preservation, duplicate grouping, and malformed-auxiliary-cell tolerance
  through both `assemble_and_solve` and `LinearStaticAnalysis::solve`.

Validation run on this ticket:

```bash
cargo fmt --all -- --check
cargo clippy --offline --all-targets -- -D warnings
cargo test --offline
uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py
```

All commands passed: formatting and clippy (`-D warnings`) were clean, all Rust
unit/integration tests passed (including the 9 `tests/mesh_topology.rs` tests),
and the Python cross-oracle printed
`PASS: Python cross-oracle matches rust-fem within explicit tolerances`.
