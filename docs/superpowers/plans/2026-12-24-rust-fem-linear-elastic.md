# Rust FEM Linear-Elastic Solver Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a correctness-first Rust small-strain linear elasticity FEM solver supporting 2D (CST, Q4) and 3D (Tet4, Hex8) elements, with automated mathematical, convergence-order, analytical, and cross-oracle verification.

**Architecture:** Modular single Rust crate separating mesh/topology, constitutive models (`ConstitutiveModel` trait), element formulations (`FiniteElement` trait + `ElementKind` dispatch), Free-DOF Dirichlet elimination, sparse assembly, `faer` sparse Cholesky direct solver, and analysis/IO layers. Nonlinear extensions are accommodated by keeping constitutive state interfaces and an `analysis/` boundary decoupled from linear-only assembly.

**Tech Stack:** Rust 1.99.1 (`edition = "2024"`), `nalgebra 0.35` (dense local matrices), `faer 0.24.4` (`sparse` feature, sparse Cholesky LLᵀ direct solver), `serde` / `serde_json` (JSON config), `thiserror` / `anyhow` (errors), `approx` (float assertions), Gmsh 2.2 ASCII (`.msh`), VTK XML ASCII (`.vtu`), `uv` + Python (`scipy`, `meshio` or `scikit-fem`) for cross-oracle script.

**Spec:** `/Users/jiduobin/rust-fem/docs/superpowers/specs/2026-12-24-rust-fem-linear-elastic-design.md`

## Global Constraints

- Project root: `/Users/jiduobin/rust-fem`.
- Rust edition `2024`; all local matrices (`B`, `D`, `Ke`, Jacobian) use `nalgebra` statically sized `SMatrix<f64, R, C>` where dimensions are known, `DMatrix<f64>` only at trait-object boundaries if needed.
- `faer` sparse Cholesky call sequence verified on this machine:
  - `SparseColMat::<usize, f64>::try_new_from_triplets(n, n, &triplets)`
  - `SymbolicLlt::try_new(a.symbolic(), Side::Lower)`
  - `Llt::try_new_with_symbolic(sym, a.as_ref(), Side::Lower)`
  - `llt.solve_in_place(rhs.as_mut())` (requires `faer::linalg::solvers::Solve` in scope)
  - Pass **lower triangle** (`row >= col`) triplets when using `Side::Lower`.
- Boundary conditions applied via **Free-DOF elimination only** (never penalty method or large-number method).
- Element node order: counter-clockwise for CST (`Tri3`), counter-clockwise standard quad order for Q4, positive-volume right-hand rule for Tet4, standard bottom-ccw-then-top-ccw order for Hex8 (local hex nodes: bottom face `(0,1,2,3)` at `ζ=-1`, top face `(4,5,6,7)` at `ζ=+1` ordered `(−1,−1),(1,−1),(1,1),(−1,1)`).
- Negative Jacobian determinant `detJ <= 1e-14` at any Gauss point MUST return `Err(FemError::NegativeJacobian { .. })`; never silently take `abs(detJ)`.
- Material parameter validation: `E > 0`; Poisson ratio `nu` must satisfy `-1.0 < nu < 0.5` for `ThreeDimensional` and `PlaneStrain`, and `-1.0 < nu < 1.0` for `PlaneStress`.
- No `assert_eq!` on raw `f64` floats; use `approx::assert_abs_diff_eq!` or `assert_relative_eq!`.
- Default `cargo test` suite must complete in under ~30 seconds on this Mac.

## Review Focus

1. **Gmsh 2.2 `.msh` tags layout variation** (`num_tags` = 0, 2, 3, or more per element): parser must read `num_tags` first and only treat `tag[0]` as physical tag when `num_tags >= 1` — covered in Task 2 tests.
2. **Boundary condition conflicts on shared nodes** (same DOF specified twice with identical vs conflicting values): identical values deduplicated, conflicting values return `FemError::ConflictingConstraint` — covered in Task 6 tests.
3. **Neumann traction sign & normal orientation on 1D Line2 edges**: traction vector $\mathbf{t}$ in physical global coordinates integrated via $\int N_i t_j \, L \, d\xi$ without assuming outward normal, so applying `[+100, 0]` on the right edge pulls outward and on the left edge pulls leftward — covered in Task 6 test.
4. **Rigid-body under-constraint (insufficient Dirichlet constraints)**: unconstrained rigid rotation produces singular stiffness; solver must report linear solve failure (`FemError::SingularMatrix`) cleanly instead of panicking or emitting `NaN` — covered in Task 1 and Task 7 tests.
5. **Q4 distorted quadrilateral with Jacobian sign change inside element** (e.g., self-intersecting / butterfly quad `[(0,0),(1,1),(1,0),(0,1)]`): `detJ` negative at some Gauss point must error out — covered in Task 4 test.

---

### Task 1: Cargo Scaffold, Error Type, and Verified Sparse Cholesky Solver

**Files:**
- Create: `/Users/jiduobin/rust-fem/Cargo.toml`, `.gitignore`, `src/lib.rs`, `src/error.rs`, `src/solver/mod.rs`
- Test: unit tests inside `src/solver/mod.rs`

**Interfaces:**
- Consumes: nothing (initial crate).
- Produces:
  - `FemError` enum in `src/error.rs` (`#[derive(Debug, thiserror::Error)]`) with at least variants:
    - `Mesh(String)`, `GmshParse(String)`, `InvalidMaterial(String)`
    - `NegativeJacobian { element_id: usize, det_j: f64 }`
    - `ConflictingConstraint { dof: usize, v1: f64, v2: f64 }`
    - `MissingConstraint(String)` (e.g. insufficient constraints / singular solve)
    - `SolverFailed(String)`, `Config(String)`, `Io(#[from] std::io::Error)`
  - `pub type FemResult<T> = Result<T, FemError>;`
  - `pub fn solve_spd_triplets(n: usize, lower_triplets: &[(usize, usize, f64)], rhs: &[f64]) -> FemResult<Vec<f64>>` in `src/solver/mod.rs`:
    - Builds `Vec<Triplet<usize, f64>>`, calls `SparseColMat::try_new_from_triplets`, `SymbolicLlt::try_new(..., Side::Lower)`, `Llt::try_new_with_symbolic(..., Side::Lower)`, `llt.solve_in_place`.
    - Computes original residual `r = b - A*x` from `lower_triplets` (symmetric expansion for `row != col`) and verifies relative residual `||r||_2 / max(||b||_2, 1e-30) < 1e-10`, returning `Err(FemError::SolverFailed(_))` if not met.
    - Returns `Err(FemError::MissingConstraint(...))` or `SolverFailed` when Cholesky factorization fails (non-SPD / singular).

- [ ] **Step 1: Initialize git repo and Cargo manifest**

Run in `/Users/jiduobin/rust-fem`:
```bash
git init -b main
```
Create `.gitignore` containing `/target` and `*.vtu` (except `!tests/fixtures/*.vtu` if ever needed).
`Cargo.toml` dependencies:
- `nalgebra = "0.35"`
- `faer = { version = "0.24.4", features = ["sparse"] }`
- `serde = { version = "1.0", features = ["derive"] }`
- `serde_json = "1.0"`
- `thiserror = "2.0"`
- `anyhow = "1.0"`
Dev-dependencies: `approx = "0.7"`.

- [ ] **Step 2: Write the failing solver tests**

In `src/solver/mod.rs`, write tests:
- `solves_known_2x2_spd_system`: `A = [[4,1],[1,3]]`, `b = [1,2]`, expect `x ≈ [1/11, 7/11]` with tol `1e-14`.
- `rejects_non_spd_or_singular_matrix`: `A = [[1, 2], [2, 1]]` (indefinite) and `A = [[1, 1], [1, 1]]` (singular) both return `Err`.
- `assembles_diagonal_symmetry_from_lower_only`: pass only lower-triangle triplets of a 3×3 diagonally dominant SPD matrix and verify solution satisfies `A*x = b`.

- [ ] **Step 3: Run tests to verify they fail**

Run: `cargo test solver`
Expected: FAIL to compile because `FemError`, `solve_spd_triplets` do not exist yet.

- [ ] **Step 4: Implement `FemError` and `solve_spd_triplets`**

Add `src/lib.rs` declaring `pub mod error; pub mod solver;`.
Implement `solve_spd_triplets` using the exact verified imports:
`faer::sparse::{SparseColMat, Triplet}`, `faer::sparse::linalg::solvers::{Llt, SymbolicLlt}`, `faer::{Mat, Side}`, `faer::linalg::solvers::Solve`.
Also add unit tests for material parameters later in Task 3; here verify error variants implement `Display` cleanly.

- [ ] **Step 5: Run tests and commit**

Run: `cargo test solver && cargo clippy --all-targets -- -D warnings`
Expected: PASS (all 3 solver tests pass, clippy clean).
Commit: `git add -A && git commit -m "chore: scaffold rust-fem crate with sparse Cholesky solver and error types"`

---

### Task 2: Mesh Data Model, Gmsh 2.2 ASCII Parser, and Structured Grid Generators

**Files:**
- Create: `src/mesh/mod.rs`, `src/mesh/gmsh.rs`, `src/mesh/generate.rs`
- Modify: `src/lib.rs` (add `pub mod mesh;`)
- Test: unit tests inside `src/mesh/gmsh.rs` and `src/mesh/generate.rs`

**Interfaces:**
- Consumes: `FemError`, `FemResult` from Task 1.
- Produces:
  - `pub enum CellType { Line2, Tri3, Quad4, Tet4, Hex8 }` with `fn node_count(self) -> usize` and `fn dim(self) -> usize`.
  - `pub struct Cell { pub id: usize, pub cell_type: CellType, pub nodes: Vec<usize>, pub physical_tag: Option<i32> }`
  - `pub struct PhysicalGroup { pub dimension: usize, pub tag: i32, pub name: Option<String> }`
  - `pub struct Mesh { pub dim: usize, pub nodes: Vec<[f64; 3]>, pub cells: Vec<Cell>, pub physical_groups: Vec<PhysicalGroup> }`
  - `impl Mesh`:
    - `pub fn domain_cells(&self) -> Vec<&Cell>` (cells where `cell_type.dim() == self.dim`)
    - `pub fn boundary_cells(&self, tag: i32) -> Result<Vec<&Cell>, FemError>` (cells where `cell_type.dim() == self.dim - 1 && physical_tag == Some(tag)`; error if `cell_type` dimension invalid or tag not found in `physical_groups` of dim `dim-1`)
    - `pub fn find_physical_tag(&self, dim: usize, name_or_tag: &str) -> Result<i32, FemError>` (match `$PhysicalNames` name first, or parse integer tag fallback)
  - `pub fn read_gmsh_22_str(text: &str) -> Result<Mesh, FemError>` and `pub fn read_gmsh_22(path: &Path) -> Result<Mesh, FemError>` in `src/mesh/gmsh.rs`.
  - In `src/mesh/generate.rs`:
    - `pub fn structured_quad(nx: usize, ny: usize, lx: f64, ly: f64, split_to_tris: bool) -> Mesh`
    - `pub fn structured_hex(nx: usize, ny: usize, nz: usize, lx: f64, ly: f64, lz: f64, split_to_tets: bool) -> Mesh`
      - `split_to_tets = true` splits each cube along main diagonal `(v000, v111)` into **6 conforming tets** (consistent orientation so every tet has positive volume).

- [ ] **Step 1: Write failing tests for Gmsh parser and grid generators**

Tests in `src/mesh/gmsh.rs`:
- `parses_gmsh_22_with_physical_names_and_tags`: inline string fixture containing `$MeshFormat` (`2.2 0 8`), `$PhysicalNames` (surface `"TopEdge"` tag 10, volume `"Domain"` tag 1), `$Nodes`, `$Elements` with mixed 1D Line2 boundary cells (`num_tags = 2`, tags `[10, 1]`) and 2D Tri3 cells (`num_tags = 2`, tags `[1, 1]`), plus one element with `num_tags = 0` and one with `num_tags = 3`. Assert `physical_groups` names, `domain_cells().len()`, `boundary_cells(10)` count, and `find_physical_tag(2, "Domain") == Ok(1)`.
- `rejects_unsupported_gmsh_4_1_or_corrupt_indices`: `$MeshFormat` `4.1 0 8` returns `Err(FemError::GmshParse(_))`; out-of-bounds node index returns `Err`.

Tests in `src/mesh/generate.rs`:
- `structured_quad_split_tris_positive_area`: `structured_quad(2, 2, 2.0, 2.0, true)` has 9 nodes, 8 `Tri3` domain cells, and sum of computed triangle areas (`0.5 * cross_z`) equals `4.0` to `1e-14`.
- `structured_hex_split_tets_positive_volume`: `structured_hex(2, 1, 1, 2.0, 1.0, 1.0, true)` produces only positive-volume tets (determinant of edge matrix `[x1-x0, x2-x0, x3-x0] > 0`) and total volume sums to `2.0` to `1e-13`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test mesh`
Expected: FAIL (module `mesh` not found / functions undefined).

- [ ] **Step 3: Implement `src/mesh/{mod,gmsh,generate}.rs`**

- Parser handles `$MeshFormat`, `$PhysicalNames` (optional), `$Nodes`, `$Elements` sections strictly line-by-line; Gmsh element type codes supported: `1` (`Line2`), `2` (`Tri3`), `3` (`Quad4`), `4` (`Tet4`), `5` (`Hex8`) — Gmsh codes 8 (Hex20) etc. rejected with clear message (note: Gmsh Hex8 code is `5`, Tet4 is `4`). Ignore `$NodeData`, `$ElementData`, `$ElementNodeData` blocks by skipping to matching `$End...`.
- Coordinate storage `[f64; 3]` (2D meshes store `z = 0.0`).
- For `split_to_tets`, verify positive volume orientation for all 6 tets of a reference cube analytically before coding (swap last two nodes of any inverted tet).

- [ ] **Step 4: Run tests and commit**

Run: `cargo test mesh && cargo clippy --all-targets -- -D warnings`
Expected: PASS.
Commit: `git add -A && git commit -m "feat: add mesh model, Gmsh 2.2 ASCII parser, and structured grid generators"`

---

### Task 3: Constitutive Model (`LinearElastic` for Plane Stress, Plane Strain, 3D)

**Files:**
- Create: `src/material/mod.rs`
- Modify: `src/lib.rs` (add `pub mod material;`)
- Test: unit tests inside `src/material/mod.rs`

**Interfaces:**
- Consumes: `FemError`, `FemResult`.
- Produces:
  - `pub enum ElasticityKind { PlaneStress, PlaneStrain, ThreeDimensional }`
  - `pub struct LinearElastic { pub youngs_modulus: f64, pub poisson_ratio: f64, pub kind: ElasticityKind }`
  - `pub trait ConstitutiveModel: Send + Sync { fn stress(&self, strain: &[f64]) -> Vec<f64>; fn tangent(&self) -> nalgebra::DMatrix<f64>; fn strain_dim(&self) -> usize; }`
  - `LinearElastic::new(youngs_modulus: f64, poisson_ratio: f64, kind: ElasticityKind) -> Result<Self, FemError>` validates `E > 0` and `nu` bounds (`-1 < nu < 0.5` for 3D/PlaneStrain; `-1 < nu < 1` for PlaneStress).
  - Voigt ordering fixed and documented:
    - 2D (`strain_dim() == 3`): `[ε_xx, ε_yy, γ_xy]` where `γ_xy = 2 ε_xy` (engineering shear), stress `[σ_xx, σ_yy, τ_xy]`.
    - 3D (`strain_dim() == 6`): `[ε_xx, ε_yy, ε_zz, γ_xy, γ_yz, γ_zx]`, stress `[σ_xx, σ_yy, σ_zz, τ_xy, τ_yz, τ_zx]`.

- [ ] **Step 1: Write failing tests**

- `rejects_invalid_material_parameters`: `E = 0`, `E = -1`, `nu = 0.5` (3D), `nu = -1.0` (3D), `nu = 0.6` (PlaneStrain), `nu = 1.0` (PlaneStress), `nu = 0.9` in 3D all return `Err(FemError::InvalidMaterial(_))`; `nu = 0.6` in PlaneStress and `nu = -0.5` in 3D succeed.
- `isotropic_shear_modulus_and_poisson_response`: with engineering shear `γ_xy = 0.01`, shear stress `τ_xy == G * γ_xy` where `G = E/(2(1+nu))` to `1e-12`.
- `uniaxial_stress_stiffness_diagonal_plane_stress`: applying pure `ε_xx` to `D` gives `σ_xx = E ε_xx` and `σ_yy = nu * σ_xx` for PlaneStress to `1e-12`; 3D hydrostatic strain gives isotropic pressure `p = 3 K ε_vol / 3` with bulk modulus `K = E / (3(1 - 2 nu))` to `1e-12` relative.
- `elasticity_matrix_is_symmetric_positive_definite`: smallest eigenvalue of symmetric `D` is strictly positive (`symmetric_eigen().eigenvalues.iter().all(|&v| v > 0.0)`) for `nu = -0.9`, `nu = 0.0`, `nu = 0.49`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test material`
Expected: FAIL (`material` module missing).

- [ ] **Step 3: Implement `LinearElastic`**

Formulas:
- PlaneStress factor `c = E / (1 - nu^2)`, shear `G = E / (2(1+nu))`; `D = c * [[1, nu, 0], [nu, 1, 0], [0, 0, (1-nu)/2]]`.
- PlaneStrain factor `c = E / ((1+nu)*(1-2*nu))`; normal terms `1-nu`, `nu` off-diagonals, shear diagonal `(1-2*nu)/2` (or equivalently `G` directly).
- 3D: diagonal normal `2mu + lambda`, off-diagonal normal `lambda` (`lambda = E*nu / ((1+nu)*(1-2*nu))`), shear diagonal `mu = G`.

- [ ] **Step 4: Run tests and commit**

Run: `cargo test material && cargo clippy --all-targets -- -D warnings`
Expected: PASS.
Commit: `git add -A && git commit -m "feat: implement validated LinearElastic constitutive model for 2D and 3D"`

---

### Task 4: Element Framework and 2D Elements (CST Tri3, Q4 Quad4)

**Files:**
- Create: `src/element/mod.rs`, `src/element/tri3.rs`, `src/element/quad4.rs`
- Modify: `src/lib.rs` (add `pub mod element;`)
- Test: unit tests inside `src/element/mod.rs`, `tri3.rs`, `quad4.rs`

**Interfaces:**
- Consumes: `FemError`, `LinearElastic` / `ConstitutiveModel`, `CellType`.
- Produces:
  - `pub struct GaussPointData { pub local_coords: Vec<f64>, pub weight: f64, pub det_j: f64, pub strain: Vec<f64>, pub stress: Vec<f64> }`
  - `pub struct ElementResponse { pub ke: nalgebra::DMatrix<f64>, pub gauss: Vec<GaussPointData> }`
  - `pub trait FiniteElement: Sync { fn dim(&self) -> usize; fn n_nodes(&self) -> usize; fn compute(&self, coords: &[[f64; 3]], material: &dyn ConstitutiveModel) -> Result<ElementResponse, FemError>; fn strain_disp_at(&self, natural: &[f64], coords: &[[f64; 3]]) -> Result<nalgebra::DMatrix<f64>, FemError>; fn shape_at(&self, natural: &[f64]) -> Vec<f64>; }`
  - Concrete structs `Tri3` and `Quad4` implementing `FiniteElement`.
  - Note: `strain_disp_at` returns Voigt `B` matrix (`3 x (2*n_nodes)` for 2D). Strain/stress recovery for an arbitrary displacement vector `u_e` is `strain = B * u_e`, `stress = material.stress(&strain)` via a helper `pub fn element_field_at(elem: &dyn FiniteElement, coords: &[[f64;3]], u_e: &[f64], natural: &[f64], material: &dyn ConstitutiveModel) -> Result<(Vec<f64>, Vec<f64>), FemError>` in `src/element/mod.rs`.

- [ ] **Step 1: Write failing tests for Tri3 and Quad4**

- `tri3_exact_b_on_arbitrary_triangle`: coords `[(0,0),(2,0),(0.3,1.5)]`, verify `B` is constant across Gauss points and `∫ |detJ| w dξdη` (sum of `weight * det_j`) equals exact triangle area to `1e-14`.
- `quad4_detj_positive_for_valid_quad_and_negative_for_bowtie`: valid rectangle + skewed quad pass; bowtie `[[0,0],[1,1],[1,0],[0,1]]` returns `Err(FemError::NegativeJacobian { .. })`.
- `quad4_exact_integration_of_strain_energy`: for a 2×2 square with constant stretch field `u_x = a*x, u_y = 0`, sum of Gauss weights times `det_j` equals area `4.0` (2×2 Gauss rule exact for bilinear Jacobian weight up to quadratic — assert `weight*det_j` integrates `x^2` accurately per 2×2 Gaussian quadrature identity: `∫_0^2 x^2 dx` matched to `1e-14`).
- Rigid-body & SPD checks for both elements (also repeated systematically in `tests/rigid_body.rs` in Task 8): translation and infinitesimal rotation `u = ω × x` give strains `< 1e-12` and `||Ke u|| / (||Ke|| * ||u||) < 1e-12`; `Ke` symmetric to `1e-13` relative.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test element`
Expected: FAIL.

- [ ] **Step 3: Implement `FiniteElement`, `Tri3`, and `Quad4`**

- `Tri3`: natural coords `(ξ, η)` with area coordinates `N1 = 1 - ξ - η`, `N2 = ξ`, `N3 = η`, Gauss rule 1 point `(1/3, 1/3, w=0.5)` (or 3-point rule `w=1/6` each — use **3-point rule** `(-0.5+..., i.e. (2/3,1/6),(1/6,2/3),(1/6,1/6))` with `w = 1/6` in natural domain area `1/2` so Gauss point stresses are reported at 3 non-degenerate locations; sum of `w * 2` or use natural-domain weights summing to `1/2` — **fix convention**: natural-domain weights sum to `0.5` for Tri3 and `1.0` for Quad4 so `Σ w_i * detJ_i` equals physical area `A` directly).
- `Quad4`: standard local nodes `(-1,-1), (1,-1), (1,1), (-1,1)` at `ξ_i = ±1/√3` for 2×2 rule (`w = 1.0` each, natural domain area `4.0`).
- For Q4: `J = [[∂x/∂ξ, ∂y/∂ξ], [∂x/∂η, ∂y/∂η]]` (or transpose convention, but must be internally consistent: `[dN/dx, dN/dy]^T = J^{-T} [dN/dξ, dN/dη]^T` — write `J[(i,j)] = Σ_a ∂N_a/∂ξ_j * x_{a,i}` so `∇_x N_a = J^{-T} ∇_ξ N_a`, verify in test with affine map!).
- Build `B` row 0 = `ε_xx` (`∂N_a/∂x` in `u_x` cols), row 1 = `ε_yy` (`∂N_a/∂y` in `u_y` cols), row 2 = `γ_xy` (`∂N_a/∂y` in `u_x`, `∂N_a/∂x` in `u_y`).
- `Ke += B^T * D * B * det_j * w`.

- [ ] **Step 4: Run tests and commit**

Run: `cargo test element && cargo clippy --all-targets -- -D warnings`
Expected: PASS (including rigid-body rotation test, which catches `J^{-1}` vs `J^{-T}` mistakes immediately).
Commit: `git add -A && git commit -m "feat: add FiniteElement trait with CST Tri3 and Q4 Quad4 elements"`

---

### Task 5: 3D Elements (Tet4 and Hex8)

**Files:**
- Create: `src/element/tet4.rs`, `src/element/hex8.rs`
- Modify: `src/element/mod.rs` (re-export `Tet4`, `Hex8`; add `pub fn make_element(kind: CellType, material_kind_2d_note: ())` — prefer simple constructor `pub fn element_for_cell(cell_type: CellType) -> Result<Box<dyn FiniteElement>, FemError>` supporting `Tri3`, `Quad4`, `Tet4`, `Hex8`)
- Test: unit tests inside `src/element/tet4.rs` and `src/element/hex8.rs`

**Interfaces:**
- Consumes: `FiniteElement`, `ElementResponse`, `GaussPointData` from Task 4, `LinearElastic` (`ThreeDimensional`, strain dim 6) from Task 3.
- Produces:
  - `pub struct Tet4` and `pub struct Hex8` implementing `FiniteElement` (`B` dimension `6 x 12` for Tet4, `6 x 24` for Hex8).
  - `pub fn element_for_cell(cell_type: CellType) -> Result<Box<dyn FiniteElement>, FemError>` in `src/element/mod.rs` (rejects `Line2` with `FemError::Mesh`).
- Voigt order for `B` (6 rows): row 0 `ε_xx`, row 1 `ε_yy`, row 2 `ε_zz`, row 3 `γ_xy`, row 4 `γ_yz`, row 5 `γ_zx`.

- [ ] **Step 1: Write failing tests for Tet4 and Hex8**

- `tet4_unit_cube_volume_and_detj`: Tet4 with vertices `(0,0,0),(1,0,0),(0,1,0),(0,0,1)` has `Σ w_i * det_j == 1/6` to `1e-14` (use 4-point Tet4 Gauss rule `a = 0.5854101966249685`, `b = 0.1381966011250105`, `w = 1/24` each in natural simplex coords so weights sum to `1/6`).
- `tet4_inverted_orientation_returns_negative_jacobian`: swapping nodes 1 and 2 returns `Err(FemError::NegativeJacobian)`.
- `hex8_unit_cube_volume_and_jacobian`: standard Hex8 on `[-1,1]^3` or `[0,2]^3` integrates to exact volume (`Σ w_i * det_j == V`), and linear field `u = M x + c` yields exact constant strain `B u` at all 8 Gauss points.
- `hex8_skewed_cube_rigid_body_zero_strain`: skewed but non-degenerate 8-node hexahedron under rigid translation and infinitesimal rotation gives `|strain| < 1e-12` and `||Ke u|| / (||Ke|| * ||u||) < 1e-12`.
- `ke_symmetric_and_spd_on_nonrigid_modes` for both Tet4 and Hex8.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test element`
Expected: FAIL.

- [ ] **Step 3: Implement `Tet4` and `Hex8`**

- `Tet4` natural coords `(ξ, η, ζ)` with `N = [1-ξ-η-ζ, ξ, η, ζ]`; volume check `6V = det([x1-x0, x2-x0, x3-x0]) > 0`.
- `Hex8` shape functions `N_a = 1/8 (1 + ξ_a ξ)(1 + η_a η)(1 + ζ_a ζ)` with node sign order:
  `0:(-,-,-), 1:(+,-,-), 2:(+,+,-), 3:(-,+,-), 4:(-,-,+), 5:(+,-,+), 6:(+,+,+), 7:(-,+,+)`.
  Gauss points `±1/√3` in 3 directions (`2×2×2 = 8` points, `w = 1`).

- [ ] **Step 4: Run tests and commit**

Run: `cargo test element && cargo clippy --all-targets -- -D warnings`
Expected: PASS.
Commit: `git add -A && git commit -m "feat: add Tet4 and Hex8 3D elements with full integration"`

---

### Task 6: DOF Mapping, Free-DOF Dirichlet Elimination, and System Assembly

**Files:**
- Create: `src/dof.rs`, `src/assembly/mod.rs`
- Modify: `src/lib.rs` (add `pub mod dof; pub mod assembly;`)
- Test: unit tests in `src/dof.rs` and `src/assembly/mod.rs`

**Interfaces:**
- Consumes: `Mesh`, `LinearElastic` (`ConstitutiveModel`), `element_for_cell`, `solve_spd_triplets`.
- Produces:
  - `pub struct DofMap { pub n_nodes: usize, pub dim: usize, pub n_total: usize, pub is_fixed: Vec<bool>, pub prescribed_value: Vec<f64>, pub free_index: Vec<Option<usize>>, pub n_free: usize }`
  - `DofMap::new(n_nodes: usize, dim: usize) -> Self`
  - `DofMap::add_dirichlet(&mut self, node: usize, comp: usize, value: f64) -> Result<(), FemError>` — `comp` in `0..dim` (0=x, 1=y, 2=z); `comp >= dim` or `node >= n_nodes` returns `FemError::Mesh`; duplicate with `|v1 - v2| > 1e-12` returns `FemError::ConflictingConstraint`, identical deduplicated.
  - `DofMap::finalize(&mut self)` assigns contiguous `free_index` to unconstrained DOFs.
  - `pub struct SystemResult { pub u_full: Vec<f64>, pub reaction_forces: Vec<f64>, pub relative_residual: f64, pub n_free: usize }` (`reaction_forces` has length `n_total`: non-zero only at constrained DOFs, computed as `R = K u_full - F_ext_full` on original full uneliminated system).
  - `pub struct NodalForce { pub node: usize, pub force: [f64; 3] }`
  - `pub struct SurfaceTraction { pub physical_name_or_tag: String, pub traction: [f64; 3] }` (`traction` constant vector in global coordinates; tangential/normal specified directly as vector components).
  - `pub fn assemble_and_solve(mesh: &Mesh, material: &LinearElastic, dirichlet: &[(usize, usize, f64)], nodal_forces: &[NodalForce], tractions: &[SurfaceTraction], body_force: [f64; 3]) -> Result<SystemResult, FemError>` in `src/assembly/mod.rs`.

- [ ] **Step 1: Write failing tests for DOF map and assembly**

- `dof_map_deduplicates_and_rejects_conflicts`: adding `(0, 0, 1.0)` twice works (`n_free` decremented by 1); adding `(0, 0, 2.0)` errors with `ConflictingConstraint`.
- `assembly_linear_patch_with_nodal_and_traction_loads`: 2D square `[0,2]×[0,1]` split into Q4 (or CST) with PlaneStress `E=200e9, nu=0.3`:
  - Left edge (`u_x = 0` on left nodes, plus `u_y = 0` at bottom-left single node to prevent rotation without restraining Poisson contraction).
  - Right edge physical group `"right"` given `SurfaceTraction { traction: [1e6, 0, 0.0], .. }` -> resultant horizontal force `F_x = 1e6 * height = 2e6 N` (verify integrated traction vector sum equals `[2e6, 0, 0]` to `1e-9`).
  - Check average axial strain far from point constraint: `mean(u_x at x=2) / 2 ≈ 1e6 / E` to `1e-3` relative tolerance, and support reaction x-sum equals `-2e6` (relative residual `< 1e-10`).

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test assembly && cargo test dof`
Expected: FAIL.

- [ ] **Step 3: Implement `DofMap` and `assemble_and_solve`**

Assembly details:
1. Build `DofMap`, apply all Dirichlet DOFs, `finalize()`. If `n_free == 0` return `FemError::MissingConstraint` (unless trivially zero-force, keep explicit error).
2. Loop over `mesh.domain_cells()`, compute `u_prescribed_e` (`0` for free DOFs, prescribed value for fixed DOFs).
   - Effective local RHS contribution for elimination: `F_red_local = -K_e[:, free_local] * u_prescribed_e[fixed_local]` added to global `b_free`, plus external nodal/body/traction contributions on free DOFs (prescribed DOF reactions computed later from full `K u - F_ext`).
3. `body_force` integrated via Gauss points: `F_body_e += N_a * b_i * detJ * w` (check `material.strain_dim()` vs `mesh.dim`: require `PlaneStress/PlaneStrain` only with `mesh.dim == 2`, `ThreeDimensional` only with `mesh.dim == 3` -> mismatch returns `FemError::Config`).
4. Surface tractions: integrate over boundary `Line2` cells matched by `physical_tag` from `find_physical_tag(dim-1, name_or_tag)`. Line2 length `L = ||x2 - x1||` (with `z=0`), 2-point Gauss rule `ξ = ±1/√3, w = 1`: `F_node_a += N_a(ξ) * traction[i] * (L/2) * w`. Reject `Line2` length `< 1e-14` with `FemError::Mesh`.
5. Collect lower-triangle `Triplets` (`global_row >= global_col` mapped to free indices) and call `solve_spd_triplets(n_free, &triplets, &b_free)`.
6. Compute `u_full` (scatter free + prescribed), compute `R = K_full * u_full - F_ext_full` using `u_full` on full uneliminated stiffness matrix multiplication via element loop (clean, avoids materializing full `K` or use full triplets matvec). Return `SystemResult` including `relative_residual` from solver.

- [ ] **Step 4: Run tests and commit**

Run: `cargo test assembly && cargo test dof && cargo clippy --all-targets -- -D warnings`
Expected: PASS.
Commit: `git add -A && git commit -m "feat: implement DOF elimination, stiffness/load assembly, and reaction recovery"`

---

### Task 7: Analysis Orchestration, JSON Config, VTU Output, and CLI

**Files:**
- Create: `src/analysis/mod.rs`, `src/io/mod.rs`, `src/io/config.rs`, `src/io/vtu.rs`
- Modify: `src/lib.rs` (add `pub mod analysis; pub mod io;`), create/replace `src/main.rs`
- Test: `src/io/config.rs`, `src/io/vtu.rs` unit tests + integration test in `tests/cli_smoke.rs`

**Interfaces:**
- Consumes: all prior modules.
- Produces:
  - `pub struct CaseConfig` (`serde::Deserialize`):
    ```json
    {
      "mesh_path": "mesh.msh",
      "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
      "dirichlet": [ { "group": "left", "components": [0] }, { "node": 0, "components": [0, 1] } ],
      "surface_tractions": [ { "group": "right", "traction": [1000000.0, 0.0, 0.0] } ],
      "nodal_forces": [ { "node": 3, "force": [10.0, 0.0, 0.0] } ],
      "body_force": [0.0, 0.0, 0.0],
      "output_vtu": "result.vtu"
    }
    ```
    - `DirichletSpec` supports either `{ "group": "<name_or_tag>", "components": [...] }` (applies to all nodes belonging to 1D boundary cells or 0D node sets of that physical tag; deduplicated node IDs sorted ascending) OR `{ "node": <id>, "components": [...] }` (`components` 0-based global axes `[0,1]` or `[0,1,2]`, validated against `mesh.dim`).
    - `kind` enum serde rename_all `"camelCase"` or exact strings `"PlaneStress"`, `"PlaneStrain"`, `"ThreeDimensional"` (`#[serde(rename_all = "PascalCase")]`).
    - Relative `mesh_path` and `output_vtu` resolved relative to the config file's parent directory.
  - `pub struct AnalysisReport { pub n_nodes: usize, pub n_elements: usize, pub n_total_dof: usize, pub n_free_dof: usize, pub relative_residual: f64, pub equilibrium_rel_error: f64, pub max_displacement_norm: f64, pub reaction_sum: [f64; 3] }`
  - `pub struct LinearStaticAnalysis;` with `pub fn run(mesh: &Mesh, cfg: &CaseConfig) -> Result<(SystemResult, AnalysisReport), FemError>` and helper to build `dirichlet` tuples from `mesh` + `cfg` (`pub fn build_dirichlet_dofs(mesh: &Mesh, specs: &[DirichletSpec]) -> Result<Vec<(usize, usize, f64)>, FemError>`).
  - `pub fn write_vtu(path: &Path, mesh: &Mesh, u_full: &[f64], nodal_von_mises: Option<&[f64]>) -> Result<(), FemError>` — ASCII `UnstructuredGrid` with `Points`, `Cells` (1-based offsets connectivity), `CellTypes` (`3` Line2, `5` Tri3, `9` Quad4, `10` Tet4, `12` Hex8 — write only domain cells to VTU so ParaView views clean volume mesh, and point data `Displacement` 3-component vector + `NodalVonMises` scalar computed by volume-weighted nodal averaging explicitly labeled for visualization only). If boundary-only cells exist and domain cells exist, VTU writes only `mesh.domain_cells()`.
  - CLI in `src/main.rs`: `rust-fem <case.json>` -> reads config, reads Gmsh `.msh`, runs `LinearStaticAnalysis::run`, writes `.vtu`, prints JSON or human-readable summary of `AnalysisReport` to stdout; non-zero exit code on any `Err`.

- [ ] **Step 1: Write failing tests**

- `config_parses_group_and_node_dirichlet` in `src/io/config.rs`: JSON with group-based `components: [0]` and node-based `components: [0,1]` deserializes; invalid component `[3]` for 2D mesh rejected in `build_dirichlet_dofs`.
- `equilibrium_report_detects_balanced_loads` in `tests/cli_smoke.rs`: write a temp dir (use `std::env::temp_dir()` + process id + nanos, clean up in test) containing a small `.msh` fixture and `case.json`; run `LinearStaticAnalysis::run` directly and verify `equilibrium_rel_error < 1e-10` and `output_vtu` written when invoked through CLI binary (`env!("CARGO_BIN_EXE_rust-fem")` in integration test via `std::process::Command`); assert VTU file contains `<DataArray type="Float64" NumberOfComponents="3"` and `UNSTRUCTURED_GRID` equivalent VTK cell types.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --test cli_smoke`
Expected: FAIL.

- [ ] **Step 3: Implement analysis, config, VTU writer, and CLI**

- Compute reaction sum from `reaction_forces` at constrained DOFs: `sum_x, sum_y, sum_z` vs total external force sum (`nodal_forces` + integrated traction resultant + body_force * domain volume) for `equilibrium_rel_error` (`< 1e-10` required, else `Err(FemError::SolverFailed("global force equilibrium check failed"))`).
- Nodal von Mises: compute von Mises stress at each domain element's Gauss points (for PlaneStress `σ_vm = sqrt(σ_x² - σ_x σ_y + σ_y² + 3 τ_xy²)`; for PlaneStrain/3D full 3D formula with `σ_zz` included or computed from out-of-plane strain — for PlaneStrain compute `σ_zz = D` full 3D stress `λ(ε_xx+ε_yy+ε_zz) + 2μ ε_zz` via helper `von_mises_from_full_3d` so PlaneStrain von Mises includes `σ_zz`!). Document this clearly in code.

- [ ] **Step 4: Run tests and commit**

Run: `cargo test && cargo clippy --all-targets -- -D warnings`
Expected: PASS.
Commit: `git add -A && git commit -m "feat: add LinearStaticAnalysis, JSON case config, VTU writer, and CLI"`

---

### Task 8: Mathematical Invariants, Patch Test, and Analytical Benchmarks

**Files:**
- Create: `tests/rigid_body.rs`, `tests/patch_test.rs`, `tests/analytical_benchmarks.rs`, `tests/fixtures/lame_cylinder.msh` (generated once via `gmsh` and committed)
- Test: same files

**Interfaces:**
- Consumes: `Mesh` generators & Gmsh reader, `LinearElastic`, `FiniteElement` (`element_for_cell`, `element_field_at`), `assemble_and_solve`, `LinearStaticAnalysis`.

- [ ] **Step 1: Write `tests/rigid_body.rs` and `tests/patch_test.rs`**

- `tests/rigid_body.rs`:
  - `test_rigid_translation_and_rotation_zero_strain` across `Tri3`, `Quad4` (PlaneStrain) and `Tet4`, `Hex8` (3D) on mildly skewed single/multiple element domains: for translation `t = [0.013, -0.021, 0.017]` and infinitesimal rotation `u(x) = ω × (x - x0)` with `ω = [0.002, -0.003, 0.004]`, assert `max |strain_i| < 1e-12` and `||Ke u|| / (||Ke|| * ||u||) < 1e-12`.
- `tests/patch_test.rs`:
  - `test_patch_tri3_q4_tet4_hex8`: build irregular non-aligned patch (e.g., 5×5 random interior node perturbations bounded by 15% of element size using fixed seed LCG so deterministic) or load a non-uniform `gmsh` mesh fixture; impose exact linear field `u(x) = A*x + c` on all boundary nodes (for CST/Q4 `A = [[0.012, -0.005],[0.003, 0.007]]`, 3D `A` full constant strain tensor symmetric part), no body force, zero external loads.
  - Assert max interior nodal displacement error `< 1e-11` and stress components at all Gauss points match constant target stress `D * strain_target` with relative error `< 1e-9`.

- [ ] **Step 2: Run tests and verify pass/fail (fix any real bugs found in element/dof assembly)**

Run: `cargo test --test rigid_body --test patch_test`
Expected: PASS (if any test fails, debug root cause in element `B`/assembly before proceeding — never weaken tolerances).

- [ ] **Step 3: Write `tests/analytical_benchmarks.rs` (uniaxial tension + Lamé cylinder)**

- Generate `tests/fixtures/lame_cylinder.msh` once using installed `gmsh` (write `.geo` script for quarter annulus `r_in = 1.0`, `r_out = 2.0`, physical surface tags: inner arc `"inner"` = 1, outer arc `"outer"` = 2, symmetry edges `x=0` and `y=0` tagged `"x_axis"` = 3 and `"y_axis"` = 4, domain `"domain"` = 10; generate with `gmsh -2 -format msh2 -clmax 0.08 tests/fixtures/lame_cylinder.geo -o tests/fixtures/lame_cylinder.msh` and commit both `.geo` and `.msh`).
- Test `uniaxial_tension_matches_elastic_formula`:
  - Bar `L = 4.0, H = 1.0` (`mesh.dim = 2`, PlaneStress `E = 200e9, nu = 0.3`), **minimal rigid-body-only constraints**: node at `(0,0)` constrained `u_x=u_y=0`, nodes on `y=0` line constrained `u_y=0` ONLY (symmetry plane prevents rotation and vertical rigid translation while allowing free Poisson contraction and horizontal sliding!). Right edge given uniform `SurfaceTraction` `t_x = σ0` (`σ0 = 1e8`).
  - Assert for all domain Gauss points / centroids: `|σ_xx - σ0| / σ0 < 1e-9`, `|u_y / y + nu*σ0/E| < 1e-9` on interior nodes (or `ε_yy` from strain at Gauss points `|ε_yy - (-nu*σ0/E)| / (nu*σ0/E) < 1e-9`).
- Test `lame_thick_cylinder_matches_analytical_stress`:
  - Quarter annulus PlaneStrain `E = 200e9, nu = 0.25`, inner pressure `p = 100e6` applied as radial inward traction on inner arc: for a point on inner arc `(x, y)`, radial unit vector outward from origin is `(x/r, y/r)`, traction exerted BY fluid ON solid is inward normal `-p * outward_normal`? Careful: inner boundary outward normal of solid domain points toward origin `(-x/r, -y/r)`, pressure pushes into solid in direction `(+x/r, +y/r)` = **away from origin radially outward** on the inner hole surface! Verify traction sign explicitly in comment: on inner hole boundary, solid outward normal is `n_solid = (-cosθ, -sinθ)` and pressure traction `t = -p * n_solid = (+p cosθ, +p sinθ)`. Assert net equilibrium via solver's equilibrium check AND compare Gauss-point `σ_rr`, `σ_θθ` transformed to polar at Gauss point coordinates against Lamé closed form:
    `σ_rr(r) = (p r_in² / (r_out² - r_in²)) * (1 - r_out² / r²)`
    `σ_θθ(r) = (p r_in² / (r_out² - r_in²)) * (1 + r_out² / r²)`
  - Symmetry BCs: on `y = 0` axis nodes `u_y = 0`, on `x = 0` axis nodes `u_x = 0`.
  - Assert relative L2 / mean radial error of `(σ_rr - σ_rr_exact)/p` and `(σ_θθ - σ_θθ_exact)/p` `< 0.01` (1%).

- [ ] **Step 4: Run tests and commit**

Run: `cargo test --test rigid_body --test patch_test --test analytical_benchmarks`
Expected: PASS.
Commit: `git add -A && git commit -m "test: add rigid-body, patch test, uniaxial tension, and Lame cylinder benchmarks"`

---

### Task 9: Manufactured Solution Method (MMS) Convergence-Order Verification

**Files:**
- Create: `tests/convergence_mms.rs`

**Interfaces:**
- Consumes: `structured_quad`, `structured_hex`, `LinearElastic`, `assemble_and_solve`, `FiniteElement` (`strain_disp_at`, `shape_at`).
- Produces: reusable helper `fn run_mms_case_2d(cell_tri: bool, nx: usize) -> (f64, f64)` and `fn run_mms_case_3d(cell_tet: bool, n: usize) -> (f64, f64)` returning `(L2_error, H1_seminorm_error)`.

**Exact MMS test setup (pin these exact values to prevent guesswork):**
- Domain: unit square `[0,1]²` or unit cube `[0,1]³`.
- Smooth exact displacement field:
  - 2D: `u_x(x,y) = 0.01 * sin(pi*x) * cos(pi*y)`, `u_y(x,y) = 0.01 * cos(pi*x) * sin(pi*y)`.
    - `ε_xx = 0.01 π cos(πx) cos(πy)`, `ε_yy = 0.01 π cos(πx) cos(πy)` -> wait: `∂u_y/∂y = 0.01 π cos(πx) cos(πy)`, `ε_xx` is identical to `ε_yy`! Change `u_y` coefficient to `0.007` so `u_x = 0.01 sin(πx)cos(πy)`, `u_y = 0.007 cos(πx)sin(πy)` (non-trivial distinct strain components).
    - Closed-form strain: `ε_xx = 0.01 π cos(πx) cos(πy)`, `ε_yy = 0.007 π cos(πx) cos(πy)`, `γ_xy = ∂u_x/∂y + ∂u_y/∂x = -π (0.01 + 0.007) sin(πx) sin(πy)`.
    - Stress `σ = D * ε` (PlaneStrain `E=210e9, nu=0.3`), body force `b_x = -(∂σ_xx/∂x + ∂σ_xy/∂y)`, `b_y = -(∂σ_xy/∂x + ∂σ_yy/∂y)`.
  - 3D: `u_x = 0.01 sin(πx) cos(πy) cos(πz)`, `u_y = 0.007 cos(πx) sin(πy) cos(πz)`, `u_z = 0.005 cos(πx) cos(πy) sin(πz)` with 3D `E=210e9, nu=0.3`.
- Body force integration in test: evaluate exact `b(x,y)` at each element's Gauss points (compute `b` analytically in closed form or via complex-step derivative of `σ`! Complex-step derivative `Im(σ(x + i*h))/h` with `h = 1e-20` gives exact derivatives of analytic closed-form `σ(x,y,z)` to machine precision without manual differentiation errors — implement tiny complex helper using `nalgebra::Complex` or manual `(f64,f64)` complex struct with `sin`, `cos` formulas, then **cross-check `b` against finite-difference divergence of `σ` with Δx=1e-6` at 5 interior points to `< 1e-3` relative**).
- Error norms computed by quadrature over fine Gauss rule (for Q4/Hex8 use 3×3 / 3×3×3 rule to integrate squared error of non-polynomial `u* - u_h` accurately; for CST/Tet4 3-point/4-point rule sufficient):
  - `L2² = Σ_gp w detJ ||u_exact(gp) - u_h(gp)||²` where `u_h = Σ N_a u_a` (interpolate `u_exact` at Gauss physical coords via inverse mapping `natural_from_physical` Newton iteration for Q4/Hex8 — 3-5 iterations of Newton to `1e-14` — and barycentric mapping for Tri3/Tet4).
  - `H1_semi² = Σ_gp w detJ ||∇u_exact(gp) - ∇u_h(gp)||_F²`.

- [ ] **Step 1: Write failing convergence tests**

Tests:
- `test_convergence_cst_and_q4`: levels `nx = [16, 32, 64]` for `Tri3` and `Quad4`.
  - Compute `r_L2 = ln(E(h1)/E(h2)) / ln(h1/h2)` (and adjacent pair average / last-two-level check).
  - Assert `r_L2` in `[1.85, 2.15]` for Tri3 and `[1.90, 2.10]` for Q4.
  - Assert `r_H1` in `[0.90, 1.10]` for both.
- `test_convergence_tet4_and_hex8`: levels `n = [4, 8, 16]` for `Tet4` and `Hex8`.
  - Assert `r_L2` in `[1.85, 2.15]` for Tet4, `[1.90, 2.10]` for Hex8.
  - Assert `r_H1` in `[0.90, 1.10]` for both.

- [ ] **Step 2: Run MMS convergence tests**

Run: `cargo test --release --test convergence_mms -- --nocapture`
Expected: PASS with printed `r_L2` and `r_H1` inside required bands. Also verify plain `cargo test --test convergence_mms` passes within time budget.
If a convergence rate is wrong, inspect exact cause (`B` engineering shear factor, `J^{-T}`, traction/body force sign, node ordering) and fix the underlying code; **do not adjust expected bands**.

- [ ] **Step 3: Commit**

Commit: `git add -A && git commit -m "test: add MMS convergence-order tests for Tri3, Quad4, Tet4, Hex8"`

---

### Task 10: Cross-Oracle Python Verification, Example Cases, and Project Rules

**Files:**
- Create: `scripts/oracle/verify_oracle.py`, `examples/cantilever_q4/case.json`, `examples/cantilever_q4/README.md`, `.agents/rules/rust-cae.md`, `README.md`
- Modify: `src/lib.rs` / docs as needed

**Interfaces:**
- Consumes: compiled `rust-fem` CLI binary (`target/release/rust-fem`) and `.msh` + `.json` cases.
- Produces: a reproducible script `uv run --with numpy --with scipy --with meshio python scripts/oracle/verify_oracle.py` (or pure `numpy`/`scipy.sparse.linalg.spsolve` implementing a clean, independent minimal Q4/Tri3/Tet4 reference FEM directly on `.msh` connectivity to avoid `scikit-fem` version surprises — **decision: implement standalone reference FEM in ~120 lines of Python with `numpy` + `scipy.sparse.linalg.spsolve`**, zero ambiguity about element integration, asserting max relative displacement difference `< 1e-8` against Rust's VTU/nodal output).

- [ ] **Step 1: Add nodal displacement JSON export to CLI for exact comparison**

Add optional `"output_json": "result.json"` field to `CaseConfig` writing `{ "u_full": [...], "reaction_sum": [...] }` (`serde_json` pretty print), add a small unit test round-trip check.

- [ ] **Step 2: Write `scripts/oracle/verify_oracle.py` and run cross-check**

- Python script generates a deterministic Q4 cantilever grid (`gmsh -format msh2` or structured `.msh` written directly), writes `case.json`, runs `cargo run --release --quiet -- <case.json>`, reads `result.json`.
- Independently assembles Q4 stiffness and loads using pure numpy loops + Gauss quadrature (no shared code with Rust), solves with `scipy.sparse.linalg.spsolve`, compares `max(|u_rust - u_py|) / max(|u_py|) < 1e-8`, prints PASS summary and exit 0.

- [ ] **Step 3: Write project rules, README, and example case**

`.agents/rules/rust-cae.md` with `trigger: always_on` (or standard markdown frontmatter `alwaysApply: true`):
- Float assertions require tolerance via `approx`; never `assert_eq!` on floats.
- Never take `abs(det_j)` to hide inverted elements.
- Dirichlet via Free-DOF elimination only; engineering shear `γ_xy = 2 ε_xy` convention fixed.
- Convergence tests must pass before claiming any element/constitutive change is complete; run `cargo test && cargo clippy --all-targets -- -D warnings`.
- Document non-goals and roadmap (Phase 2: nonlinear material J2 plasticity & geometric nonlinearity via Newton-Raphson + consistent tangent; Phase 3: damage/phase-field fracture; Phase 4: contact & shell/performance).

- [ ] **Step 4: Run full quality gate and commit**

Run:
```bash
cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test
uv run --with numpy --with scipy python scripts/oracle/verify_oracle.py
```
Expected: all commands exit 0.
Commit: `git add -A && git commit -m "feat: add Python cross-oracle verification, examples, and CAE rules"`

---

## Self-Review Summary

- **Spec coverage:** All Phase-1 spec items mapped: Gmsh 2.2 parser (Task 2), $D$ & $\nu$ bounds (Task 3), Tri3/Quad4/Tet4/Hex8 (Tasks 4–5), Free-DOF elimination & traction/body loads & reaction equilibrium (Tasks 6–7), JSON + `.vtu` (Task 7), rigid-body + Patch Test (Task 8), uniaxial tension with minimal constraints + Lamé cylinder (Task 8), MMS $L_2$ and $H_1$ convergence bands (Task 9), independent Python oracle `< 1e-8` (Task 10). Nonlinear hooks remain in `ConstitutiveModel` and `LinearStaticAnalysis` separation without building nonlinear code now.
- **Type consistency:** `FemError`/`FemResult` (Task 1) used across Tasks 2–10; `DofMap` / `SystemResult` / `assemble_and_solve` signatures match consumers in Tasks 7–9; `CellType` and `LinearElastic::kind` PascalCase serde strings match Task 3 and Task 7.
- **Proportion:** Each task pins exact interfaces, tolerances, and test assertions while leaving boilerplate matrix loops and VTU string formatting to the implementer.
