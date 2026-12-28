# rust-fem Phase 4C — Small-Strain Frictionless Contact Spec

**Status:** ready-for-agent

## Problem Statement

rust-fem has no contact mechanics: no boundary surface topology/normals, no contact pair configuration, no gap projection, no active-set constraints, and no contact result fields. Phase 4C needs a verified, bounded first contact capability that can reuse Phase 4A's topology/workspace/solver seams and combine with existing small-strain linear elastic and J2 plastic solvers without compromising existing behavior.

## Solution

Implement small-strain, frictionless, small-sliding **node-to-segment (NTS) penalty contact** for 2D and 3D:

- Explicit `contact` config block with a list of master/slave boundary Physical Group pairs.
- Reference-geometry NTS gap/projection and deterministic AABB broad-phase + narrow-phase; master normals from owning domain cells via `MeshTopology`.
- Active-set Newton with normal penalty stiffness; SPD symmetric tangent; no Lagrange multipliers, mortar, friction, or finite sliding.
- Supported materials: `LinearElastic` (existing non-shell kinds) and `J2Plasticity` (existing `PlaneStrain`/`ThreeDimensional`); `Neo-Hookean`, `PhaseField`, and `Shell` contact are rejected.
- Reuse Phase 2 load stepping/line search/cutback for contact equilibrium; extend `NonlinearAnalysisResult` with optional contact summary/contact pressure fields.
- CLI/VTU/JSON contact output, GUI safe rejection, analytical/patch verification, independent Python contact oracle, and 2D/3D examples/docs.

## User Stories

1. As a user, I can declare `contact.pairs` with `master` and `slave` boundary Physical Groups and run a 2D or 3D small-strain contact case with `LinearElastic` or `J2Plasticity`.
2. As a user, I can omit `penalty_stiffness` to use the documented automatic penalty, or override it per pair with a finite positive value.
3. As a user, I can observe active contact count, maximum penetration, and nodal contact pressure in CLI/VTU/JSON reports.
4. As a user, unloading/separation removes contact force (no tensile penalty) and a new active-set solve re-engages contact when penetration returns.
5. As a user, I get clear stable validation errors for invalid pairs, same/empty groups, non-boundary groups, unsupported materials/models, non-positive penalty, or missing contact setup.
6. As a maintainer, I can verify 2D/3D uniform contact patch tests, J2 contact, AABB broad-phase correctness, SPD tangent, failure/cutback behavior, and independent Python reference results.
7. As a GUI user, opening a contact `case.json` is safely rejected with a diagnostic and CLI guidance, leaving the current project unchanged.

## Implementation Decisions

### Scope and configuration

- `contact` block:
  - `pairs`: non-empty list of `{ master: String, slave: String, penalty_stiffness: Option<f64> }`; each master/slave is resolved through existing boundary Physical Group name/tag resolution (`dim-1`).
  - Pair groups must be declared/resolved, non-empty, and distinct (`master != slave`); multiple independent pairs are allowed; no automatic pairing, global all-pairs search, or self-contact.
  - `penalty_stiffness`, if present, must be finite and positive; if omitted, per-pair automatic penalty is:
    $$k_n = 10 \cdot E_{\text{ref}} / h_{\text{ref}},\qquad E_{\text{ref}}=\frac{2 E_m E_s}{E_m+E_s}$$
    where $E_m,E_s$ are the two materials' Young's moduli and $h_{\text{ref}}$ is the minimum positive characteristic size of master edges (2D edge length) or master faces (3D face characteristic length). Invalid/non-positive $h_{\text{ref}}$ or material moduli yield a structured contact validation error.
- Supported materials: `LinearElastic` with existing supported kinds (including PlaneStress/PlaneStrain/ThreeDimensional) and `J2Plasticity` (`PlaneStrain`/`ThreeDimensional`). Reject `NeoHookean`, `PhaseFieldAT2` / fracture config, `Shell`, and any contact + shell/fracture combination with stable validation codes.
- Output: contact never writes partial files; failure exits non-zero.
- GUI: any `contact` block is rejected before changing project or writing files; existing linear/nonlinear/phase-field rejection tests remain green.
- Validation codes: `CONTACT_CONFIG_INVALID`, `CONTACT_NOT_APPLICABLE`, `CONTACT_PAIR_INVALID`, `CONTACT_GROUP_INVALID` (exact strings fixed in implementation and tests).

### Contact geometry and detection

- Small sliding/reference geometry: master segments/faces, master outward normals, slave boundary nodes and projection/gap topology are fixed in the reference configuration. Current nodal displacements enter the gap/force linearization; no updated-geometry search or re-projection.
- Master surfaces: 2D `Line2` edges and 3D master faces (`Tri3`/`Quad4`) from boundary cells; slave nodes are unique nodes on slave boundary group cells. Master outward normals are obtained from owning domain cells via `MeshTopology`; ambiguous/missing owner or unsupported surface topology returns a structured mesh/contact error.
- Broad phase: deterministic AABB queries over reference master face/edge boxes (with a documented search margin sufficient for small-sliding contact candidates), no new heavy geometry dependency in core; candidate ordering deterministic.
- Narrow phase: project each candidate slave node onto master segment/face in reference geometry; compute normal gap/penetration. Use a documented clamped closest-point convention for points near/outside master boundaries; no self-contact or contact between non-paired groups.
- Sparse/parallel-friendly structures must remain deterministic under Phase 4A threading.

### Active-set Newton and constitutive coupling

- Contact is frictionless normal-only penalty:
  - Active when gap indicates penetration ($g < 0$, or closure within the documented tolerance); normal contact force/pressure acts only in compression.
  - Gap > 0 (separation) contributes zero force and zero tangent; unloading cannot create tensile contact force.
  - Tangent contribution is $k_n n \otimes n$ (symmetric positive semidefinite) plus consistent slave/master kinematic terms; no friction or contact history.
- Active set is refreshed from current displacement each Newton/contact iteration; solve iterates until global equilibrium residual, displacement tolerance, and stable active set/contact residual converge (reusing Phase 2 tolerances and iteration limits).
- `LinearElastic + contact` uses the same load-stepped active-set Newton/cutback framework as nonlinear analyses (not a single linear solve); `J2Plasticity + contact` combines contact residual/tangent with existing J2 integration and state rollback on cutback.
- Reuse Phase 2 load stepping, backtracking line search, adaptive increments, cutback, rollback, and failure diagnostics; failure below minimum increment returns a structured error including load factor/iterations/cutbacks/reason and writes no output.
- Contact penalty is an explicit exception for contact normal regularization only; Dirichlet BCs remain free-DOF elimination (no penalty springs for BCs).

### Results and output contract

- Extend `NonlinearAnalysisResult` (or equivalent shared nonlinear result type) with optional fields:
  - `contact: Option<ContactSummary>` containing `n_contact_pairs`, final `n_active_contacts`, `max_penetration`, and per-load-step contact summaries (active contacts/max penetration with existing load-step data).
  - `nodal_contact_pressure: Option<Vec<f64>>` (node scalar field; zero on non-contact/free nodes).
- Existing Phase 1–3 outputs must be unchanged when `contact` is absent/None (no extra serialized JSON fields).
- Contact CLI stdout adds contact summary fields to the nonlinear report; VTU final step adds `ContactPressure` scalar point data alongside existing fields; JSON adds `nodal_contact_pressure` and contact summary.
- J2 contact retains `nodal_equivalent_plastic_strain`; LinearElastic contact reports no PEEQ/None; `NodalVonMises` uses existing material stress definition.
- Exact result type naming/field serialization follows existing Phase 2/3 conventions and must remain backward-compatible.

## Testing Decisions

- Unit tests: config/group/penalty validation; AABB candidate correctness/near-miss; NTS projection/gap/orientation clamped cases; active-set update/no tension; contact tangent symmetry/SPD; 6 DOF compatibility is covered by 4A.
- 2D/3D analytical patch tests: two-block uniform compression with known penalty pressure/penetration/reaction; separation/opening/re-closing cycles; multiple pairs; J2 contact patch; all supported continuum element/dimension combinations.
- Failure/cutback tests: non-convergent active set triggers cutback and rolls back displacement/J2 state; final failure returns structured error and leaves output paths untouched.
- CLI/VTU/JSON contract tests, GUI rejection regression, and existing Phase 1–3 + 4A/4B tests.
- Extend independent `scripts/oracle/verify_oracle.py` with a small 2D frictionless contact patch reference; compare active contact, displacement, contact pressure/penetration and reactions within explicit tolerances; preserve all earlier oracle checks.
- Default tests require no GPU/Gmsh; benchmark/large contact tests opt-in.

## Out of Scope

- Coulomb friction, stick-slip, contact tangential history, adhesion/cohesion.
- Finite sliding, large rotation/updated geometry contact, self-contact, multiple-body automatic global contact.
- Lagrange multipliers/ALM/Uzawa/mortar/segment-to-segment contact; contact with shells, Neo-Hookean, phase-field fracture, or contact between shells and solids.
- Contact thermal/electrical coupling, wear, dynamic/impact contact.
- Shell contact or shell geometry creation (Phase 4B only covers standalone linear shells).

## Further Notes

- Depends on Phase 4A `MeshTopology`, shared workspace/kernel, CSR/symbolic solver seams and variable-DOF map; do not duplicate topology/assembly.
- Use glossary terms (`Small Sliding`, `Active-Set Contact`, `Penalty Contact`, `Node-to-Segment Contact`, `Contact Pair`, `Contact Pressure`, `Penetration`) and ADR-0012.
- Target examples: `examples/contact_compression_2d/` and `examples/contact_compression_3d/` with meshes, `case.json`, README and Chinese operation guides; update index/root docs/rules roadmap and oracle command documentation.
