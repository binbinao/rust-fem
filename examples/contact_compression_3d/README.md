# Two-Block Contact Compression 3D Example (Penalty NTS Contact)

中文逐步操作说明（CLI、物理量核对、GUI 拒绝与网格重新生成）见 [操作说明.md](操作说明.md)。

Two stacked 1 m × 1 m × 1 m `ThreeDimensional` blocks compressed between a fixed bottom face and a prescribed-displacement top face, with small-strain frictionless penalty node-to-segment (NTS) contact between the lower block's top face and the upper block's bottom face (`mesh.msh`, Gmsh 2.2 ASCII: 24 nodes, 4 Hex8 domain elements, plus boundary `Quad4` faces). The interface at $z = 1$ uses **separate coincident nodes** for the two blocks (0-based master nodes 4–7, slave nodes 8–11) so the two boundary groups form an explicit contact pair.

- Material: `LinearElastic`, `kind = "ThreeDimensional"`, Young's modulus $E = 200\text{ GPa}$, Poisson's ratio $\nu = 0.3$
- Mesh: each block is 1 Hex8 element across $x$ and $y$ and 2 Hex8 elements high in $z$, with duplicated interface nodes at $z = 1$
- Physical groups: `bottom` ($z = 0$), `top` ($z = 2$), `left`/`right` ($x = 0, 1$), `front`/`back` ($y = 0, 1$), `master-top` (lower block top face at $z = 1$), `slave-bottom` (upper block bottom face at $z = 1$), `master-domain` (tag 10), `slave-domain` (tag 20)
- Contact pair: `master = "master-top"` (outward normal $+z$ from its owning domain cell) and `slave = "slave-bottom"` with **explicit** `penalty_stiffness = 1.0e12` (finite positive). If the field were omitted, the automatic formula would give
  $$k_n = 10\,\frac{E_{\text{ref}}}{h_{\text{ref}}},\qquad E_{\text{ref}}=\frac{2E_mE_s}{E_m+E_s}=E=200\text{ GPa},\qquad h_{\text{ref}}=\sqrt{\text{master face area}}=1.0\text{ m}\;\Rightarrow\;k_n=2.0\times10^{12},$$
  so this example demonstrates overriding the default penalty with an explicit value.
- Boundary conditions / loading (proportional Dead Load, load factor $\lambda: 0\to 1$):
  - `bottom`: $u_z = 0.0$
  - `top`: $u_z = -0.001\text{ m}$ (prescribed compression, scaled by the load factor)
  - `left` and `right`: $u_x = 0.0$
  - `front` and `back`: $u_y = 0.0$
- Nonlinear solver block: `initial_increment = 0.25`, `min_increment = 1e-4`, `max_increment = 0.25`, `max_iterations = 25`, `residual_tolerance = 1e-8`, `displacement_tolerance = 1e-8`, `max_steps = 1000`. Contact is solved by the load-stepped active-set Newton path even though the material is `LinearElastic`.
- Outputs: `contact_compression_3d_out.vtu` and `contact_compression_3d_out.json` written alongside `case.json` (both are generated at run time).

## Contact setup

- `contact.pairs` contains one explicit pair: `{ "master": "master-top", "slave": "slave-bottom", "penalty_stiffness": 1000000000000.0 }`. Master/slave groups must be distinct, non-empty `dim - 1` boundary Physical Groups; no self-contact or automatic pairing is performed.
- Reference geometry is fixed (small sliding). The master outward normal $+z$ is derived from the unique owning lower-block domain cell; slave nodes are the unique nodes of `slave-bottom`. The four slave nodes at $z = 1$ start with reference gap $g_0 = 0$ and are projected onto the closed master `Quad4` face.
- Active-set contact is frictionless and normal-only: a point is active when the current normal gap $g \le 10^{-12}$; active penetration $p = \max(0,-g)$ produces contact pressure $p_c = k_n p \ge 0$ with tangent $k_n\,n\otimes n$. Open gaps contribute zero force/tangent, so separation cannot create tensile contact force.

## Run

From the repository root:

```bash
cargo run --release --locked -- examples/contact_compression_3d/case.json
```

Or with the compiled binary:

```bash
cargo build --release --locked
./target/release/rust-fem examples/contact_compression_3d/case.json
```

### Expected stdout report

The CLI prints the nonlinear report fields plus the `contact` summary:

```json
{
  "n_nodes": 24,
  "n_elements": 4,
  "n_total_dof": 72,
  "n_free_dof": 16,
  "relative_residual": 1.909276826369629e-15,
  "equilibrium_rel_error": 9.187382232802133e-17,
  "max_displacement_norm": 0.001,
  "reaction_sum": [
    -3.725290298461914e-9,
    0.0,
    -3.725290298461914e-9
  ],
  "n_load_steps": 4,
  "n_newton_iterations": 8,
  "n_cutbacks": 0,
  "final_load_factor": 1.0,
  "load_steps": [
    {
      "load_factor": 0.25,
      "iterations": 2,
      "relative_residual": 3.492248548644175e-16,
      "displacement_increment_norm": 1.1317932714173891e-18,
      "max_displacement_norm": 0.00025
    },
    {
      "load_factor": 0.5,
      "iterations": 2,
      "relative_residual": 2.3481815598926675e-16,
      "displacement_increment_norm": 1.0941700817601484e-18,
      "max_displacement_norm": 0.0005
    },
    {
      "load_factor": 0.75,
      "iterations": 2,
      "relative_residual": 7.728811696980521e-16,
      "displacement_increment_norm": 1.1541948234017876e-18,
      "max_displacement_norm": 0.00075
    },
    {
      "load_factor": 1.0,
      "iterations": 2,
      "relative_residual": 1.909276826369629e-15,
      "displacement_increment_norm": 1.3339087663726654e-18,
      "max_displacement_norm": 0.001
    }
  ],
  "contact": {
    "n_contact_pairs": 1,
    "n_active_contacts": 4,
    "max_penetration": 0.00003255813953488378,
    "load_steps": [
      {
        "n_active_contacts": 4,
        "max_penetration": 8.139534883720945e-6
      },
      {
        "n_active_contacts": 4,
        "max_penetration": 0.000016279069767441862
      },
      {
        "n_active_contacts": 4,
        "max_penetration": 0.000024418604651162807
      },
      {
        "n_active_contacts": 4,
        "max_penetration": 0.00003255813953488378
      }
    ]
  }
}
```

With the committed mesh and `case.json` the run is deterministic; a rebuilt binary on another platform may differ only in the last floating-point digits.

### Output files (`contact_compression_3d_out.vtu`, `contact_compression_3d_out.json`)

- VTU: ASCII UnstructuredGrid with 24 points and 4 Hex8 domain cells; point data in deterministic order `Displacement` (3 components), `NodalVonMises`, and `ContactPressure` (node scalar field). There is no `EquivalentPlasticStrain` for `LinearElastic`.
- JSON: `{ "u_full": [...], "reaction_sum": [...], "n_free_dof": 16, "nodal_contact_pressure": [...], "contact": { ... } }`.
  - `u_full` has length `n_nodes * 3 = 72` in node-interleaved `[u_x, u_y, u_z]` order.
  - `nodal_contact_pressure` has length 24 (zero on free/inactive nodes). Active slave nodes are 0-based nodes 8, 9, 10, 11, with values `32558139.53488367`, `32558139.53488367`, `32558139.534883723`, `32558139.53488378` (uniform to roundoff); all other nodes are `0.0`.
  - `contact` is identical to the stdout `contact` summary.
  - Contact fields are omitted for non-contact cases; contact output only writes after a successful solve and leaves no partial files on failure.

## Physical checks

The run reproduces the uniform penalty contact patch solution:

- Constrained modulus: $M = \dfrac{E(1-\nu)}{(1+\nu)(1-2\nu)} = 269.2307692307692\text{ GPa}$.
- Nodal tributary measure for the unit-area face with 4 interface nodes: $0.25$; block nodal stiffness $k_{\text{block}} = M \times 0.25 = 67.30769230769231\text{ GPa}$.
- Prescribed compression $\delta = 0.001\text{ m}$ and explicit $k_n = 1.0\times10^{12}$; analytical contact pressure
  $$p_c = \frac{k_n\,\delta}{1 + 2k_n/k_{\text{block}}} = 32558139.53488372,$$
  penetration $p = p_c/k_n = 3.255813953488378\times10^{-5}\text{ m}$, and block shortening $p_c/k_{\text{block}} = 4.837209302325581\times10^{-4}\text{ m}$.
- Reported `max_penetration` is `0.00003255813953488378` and active contact pressure at slave nodes 8–11 is `3.2558e7`, matching the analytical penalty solution to machine precision. `n_active_contacts = 4` equals the number of slave nodes, and every load step keeps all four contacts active with penetration growing linearly with the load factor (`0.25 → 0.50 → 0.75 → 1.00`).
- Nodal vertical displacements match the uniform patch: master interface nodes (0-based 4–7) have $u_z = -4.837209302325581\times10^{-4}\text{ m}$; slave interface nodes (0-based 8–11) have $u_z = -5.162790697674418\times10^{-4}\text{ m}$; top nodes have $u_z = -0.001\text{ m}$ and bottom nodes are fixed at $0$. All $u_x, u_y$ values are zero to roundoff ($\le 10^{-18}$), and the relative interface penetration is $3.2558139535\times10^{-5}\text{ m}$.
- `reaction_sum` is approximately zero because both top (downward) and bottom (upward) prescribed-displacement reactions are included in the constrained-DOF reaction sum and cancel for this self-equilibrated compression patch; `equilibrium_rel_error` is `9.19e-17` and total residual is `1.91e-15`, with 4 load steps, 8 Newton iterations, and 0 cutbacks.

## Limitations (Phase 4C)

- Small-strain, **frictionless**, **small-sliding** penalty node-to-segment contact only (2D `Line2` master edges / 3D `Tri3`/`Quad4` master faces). Master facets, outward normals, slave projections, and reference gaps stay fixed in the reference configuration; only the normal gap is linearized with current nodal displacements.
- Supported contact materials: `LinearElastic` (existing non-shell kinds) and `J2Plasticity` (`PlaneStrain`/`ThreeDimensional`). Rejected: `NeoHookean`, `PhaseFieldAT2` fracture, `Shell` (including shell–solid contact), and `J2Plasticity` with `PlaneStress`.
- Explicit master/slave boundary Physical Group pairs only: both groups must be declared, non-empty, of boundary dimension `dim - 1`, and distinct; no self-contact, automatic global pairing, or contact between unpaired groups. Master cells must have a unique owning domain cell and a valid outward normal; interface nodes must be separate (not shared) for a coincident pair.
- No Coulomb friction / stick-slip / tangential contact history / adhesion, no finite sliding or updated-geometry search, no Lagrange multipliers, ALM/Uzawa, mortar, or segment-to-segment contact.
- `penalty_stiffness` must be finite and positive when given; when omitted, the per-pair automatic formula $k_n = 10 E_{\text{ref}}/h_{\text{ref}}$ uses the harmonic mean of the two material moduli and the minimum positive master edge length (2D) or $\sqrt{\text{master face area}}$ (3D). Contact penalty is contact normal regularization only; Dirichlet BCs remain Free-DOF elimination.
- Contact cases run through the nonlinear load-stepping/active-set Newton path with CLI/VTU/JSON output only; failures exit non-zero with structured diagnostics and write no partial output. Stable validation codes: `CONTACT_CONFIG_INVALID`, `CONTACT_NOT_APPLICABLE`, `CONTACT_PAIR_INVALID`, `CONTACT_GROUP_INVALID`.

## Desktop GUI rejection

Contact analyses are CLI-only. Opening `examples/contact_compression_3d/case.json` in the desktop GUI (`rust-fem Pre-Post`) is safely rejected before changing the current project or writing files, with a diagnostic such as:

```text
failed to open Analysis Case 'examples/contact_compression_3d/case.json': contact configuration is not supported by the desktop GUI — contact analyses only support the rust-fem CLI; use the rust-fem CLI to run this Analysis Case
```

Use the CLI command above to run this case.

## Regenerating the mesh (optional, requires Gmsh)

Running the example does not require Gmsh: `mesh.msh` is committed. To regenerate it from `mesh.geo` (Gmsh CLI >= 4.0):

```bash
gmsh -3 -format msh2 -o examples/contact_compression_3d/mesh.msh examples/contact_compression_3d/mesh.geo
```

This overwrites `examples/contact_compression_3d/mesh.msh`; the committed fixture is the reference for the expected report above. `mesh.geo` deliberately defines separate points/lines/surfaces for the two blocks so the interface nodes are duplicated rather than merged.

## Verification and cross-oracle

From the repository root:

```bash
cargo test --test contact_config_validation_contract --test contact_geometry --test contact_penalty --test contact_active_set_solver --test contact_cli --test contact_verification
cargo test -p rust-fem-gui --test contact_rejection_contract
uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py
```

Default tests use committed fixtures and require neither Gmsh nor a GPU. The contact verification suite covers 2D/3D uniform contact patches for Tri3/Quad4/Tet4/Hex8, active-set cycles, multiple pairs, J2 contact coupling, SPD tangents, and failure/cutback paths. The Python oracle includes an independent 2D PlaneStrain Quad4 active-set penalty NTS contact reference (explicit and automatic penalty, plus a nodal-force case) compared against Rust CLI report/JSON/VTU outputs; see the repository [README](../../README.md) for details.
