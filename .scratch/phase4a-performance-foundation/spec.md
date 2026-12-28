# rust-fem Phase 4A — Performance Foundation Spec

**Status:** ready-for-agent

## Problem Statement

rust-fem's core solvers are currently serial, allocate per-element dense matrices, assemble sparse triplets through an ordered `BTreeMap`, rebuild symbolic Cholesky on every nonlinear/phase-field solve, and duplicate geometry/Gauss precomputation between linear, nonlinear, and phase-field paths. There is no reproducible core performance benchmark. Phase 4B (shells with 6 DOF/node) and Phase 4C (contact with topology and active-set Newton) would otherwise copy these patterns and fail to scale.

## Solution

Build the shared performance and structural foundation first, without adding new physics:

- A reproducible, opt-in core benchmark harness that establishes the baseline before optimization.
- A shared `FemWorkspace` / element kernel for precomputed element geometry, Gauss data, `B` matrices, and residual/tangent contributions.
- A deterministic CSR-style sparse pattern builder and reusable symbolic LLT factorization path.
- Direct `rayon` parallel assembly/residual with deterministic reductions and serial-equivalent results.
- A `MeshTopology` index (node↔cell, face/edge↔cell ownership, normals, sizes, duplicate-node queries) built beside `Mesh`, with boundary integration using it.
- A generalized `DofMap`/constraint layout supporting per-node variable DOF counts while preserving current 3-DOF behavior and free-DOF elimination.

Existing Phase 1–3 public APIs, CLI/VTU/JSON file contracts, and numerical results remain unchanged.

## User Stories

1. As a maintainer, I can run an opt-in core benchmark for structured 2D/3D meshes and see element/node/free-DOF counts, nonzero counts, assembly time, symbolic/numeric factorization time, solve time, and Newton/load-step counts.
2. As a maintainer, I can run the benchmark with a serial reference and a parallel run and compare numerical results within explicit tolerances.
3. As a solver author, I can use one shared workspace/kernel for precomputed element Gauss data and stiffness/residual contributions instead of duplicating `ElementData`/`GaussData` in every analysis.
4. As a solver author, I can assemble free-DOF sparse matrices through a deterministic CSR/pattern builder with lower-triangle symmetry instead of `BTreeMap<(usize,usize),f64>`.
5. As a solver author, I can reuse a symbolic LLT factorization across Newton iterations/load steps when the sparsity pattern is unchanged, and safely rebuild when the pattern changes or factorization fails.
6. As a solver author, I can run element/GP assembly and residual evaluation in parallel with `rayon`, with deterministic ordering and serial-equivalent results.
7. As a solver author, I can query mesh topology through `MeshTopology`: node-to-cell adjacency, face/edge-to-owner-cell mapping, outward normals, face/edge sizes, and duplicate-node detection.
8. As a solver author, I can create a `DofMap` with uniform or non-uniform DOF counts per node (including 6 DOF/node preparation for shells) and still apply scalar Dirichlet free-DOF elimination and reaction recovery.
9. As a user, all existing linear, J2, Neo-Hookean, and phase-field cases continue to produce the same documented results and output formats.
10. As a maintainer, I can see documented baseline measurements and post-optimization comparisons; I am not asked to trust unmeasured acceleration claims.

## Implementation Decisions

### Scope and compatibility

- 4A changes internal solver architecture and performance only; it does not add shell elements, contact, new material models, or new CLI flags/config fields.
- Public library entry points, result structs, CLI stdout, VTU/JSON schemas, and error semantics remain compatible.
- All existing Phase 1–3 tests and `scripts/oracle/verify_oracle.py` checks must pass after each internal change. Floating-point assertions use `approx`.
- Predicted/average performance claims are accepted only with reproducible benchmark output; benchmark execution is opt-in and not part of the default test gate.

### Benchmark harness

- Add an opt-in ignored integration benchmark (or equivalent core benchmark entry) that runs structured Quad4/Hex8 meshes at roughly 10k and 100k DOF by default; larger scales (e.g., 300k/500k) are selectable by environment/argument.
- No new `criterion` dependency is required; use standard-library timing and deterministic generated meshes.
- Report: mesh/node/element/free-DOF counts, sparse nonzero count, assembly time, symbolic factorization time, numeric factorization/solve time, and Newton/load-step iterations where applicable. Support serial/parallel and symbolic-reuse modes.
- Establish and record a baseline before optimization; each optimization ticket compares against the recorded baseline in its report/comments.

### Shared workspace / element kernel

- Extract shared precomputed element geometry/Gauss/`B` data from the existing nonlinear and phase-field workspaces, and make linear assembly use the same precomputation seam.
- Provide a narrow per-element/per-Gauss callback or kernel interface for stiffness/internal-force/tangent evaluation that does not force material models into one oversized trait.
- Preserve all existing quadrature, Jacobian positivity checks (`det_j <= 1e-14` returns error; never `abs(det_j)`), and nodal DOF ordering conventions.
- The shared abstraction must be usable by future shell (6 DOF/node) and contact contributions without requiring a fifth solver copy.

### Sparse pattern, CSR, and symbolic reuse

- Replace ordered-map sparse assembly with a deterministic lower-triangle CSR/pattern representation for free-DOF equations; element/GP contributions map through precomputed global free indices.
- Preserve lower-triangle symmetry convention, zero/non-finite validation, residual checks, and SPD Cholesky solve behavior.
- Introduce a reusable SP D solver/symbolic-pattern handle that reuses `SymbolicLlt` when the pattern is unchanged; numeric factorization is recomputed as needed. Pattern changes or failures safely rebuild/return the existing structured solver error.
- Keep deterministic nonzero ordering independent of thread scheduling.

### Parallel assembly

- Add direct `rayon` dependency to core (already present transitively through `faer`) and parallelize element/GP loops where independent.
- Use deterministic reduction/ordering (for example per-element contributions merged in input order, or indexed local buffers) so serial and parallel results agree within explicit tolerances.
- Thread count follows standard `rayon`/`RAYON_NUM_THREADS` conventions; no global mutable state.
- Parallelism applies to linear assembly and nonlinear/phase-field residual/tangent assembly; not every small solve must spawn a pool when not beneficial.

### MeshTopology

- `MeshTopology` is derived from `Mesh` on demand (or via a builder) and does not mutate original nodes/cells/physical groups.
- Provide node→cells, face/edge→owning domain cell(s), boundary outward normals with consistent orientation, face/edge characteristic sizes, and duplicate-node queries.
- Boundary load integration and future contact/shell surface queries use `MeshTopology`; existing physical-group resolution rules (boundary dimension `dim-1`) remain unchanged.

### Generalized DOF layout

- Extend `DofMap`/layout to support per-node DOF counts (uniform 3 DOF construction and variable per-node counts including 6 DOF/node), preserving `node * dim + comp` for uniform layouts.
- Preserve scalar Dirichlet free-DOF elimination, duplicate/conflict handling, prescribed non-zero values, reactions, and existing `FemError::ConflictingConstraint` behavior.
- 4A does not implement rotational element physics; it prepares the layout and tests for 6 DOF/node usage.

## Testing Decisions

- Tests verify observable behavior through public/core APIs and CLI outputs, with unit tests for CSR/pattern/symbolic/DOF/topology internals where directly testable.
- Benchmark tests are `#[ignore]`/opt-in and must not depend on Gmsh or GPU.
- Parallel-vs-serial comparisons use explicit relative/absolute tolerances via `approx`; do not use `assert_eq!` on floating-point results.
- Existing Phase 1–3 regression and Python oracle gates remain mandatory after each 4A ticket.
- Add focused tests for: pattern/CSR values vs dense reference, symbolic reuse correctness after pattern change, 4-node variable DOF layout and Dirichlet elimination, topology normals/owners/duplicate detection, deterministic parallel assembly.

## Out of Scope

- Shell elements, shell result output, and 6-DOF rotational physics.
- Contact detection, contact constraints, and contact result fields.
- GPU solver execution, MPI/distributed computing, iterative/multigrid linear solvers, external commercial solvers.
- New material models or phase-field changes.
- GUI architecture rewrite or changes to GUI visualization performance (GUI already has its own opt-in viewport benchmark).

## Further Notes

- See `GLOSSARY.md` for `Mesh Topology` and related terms; see ADR-0012 for Phase 4 sequencing.
- The existing `.agents/rules/rust-cae.md` Quality Gates remain in force; update its roadmap text when Phase 4 implementation starts.
- Preserve existing code comments/rules around free-DOF elimination, Jacobian positivity, and Voigt/DOF conventions.
