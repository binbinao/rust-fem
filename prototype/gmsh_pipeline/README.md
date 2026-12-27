# Gmsh Pipeline Prototype (throwaway)

> **PROTOTYPE — do not merge into `main`.** Primary source for ticket
> 「Gmsh 集成最小可行性原型」 (`.scratch/prepost-processor/issues/09-gmsh-prototype.md`).
> Lives only on branch `prototype/gmsh-pipeline`.

## Question

Does the decided “subprocess `gmsh` CLI + MSH 2.2 file exchange” pipeline work
with the existing `rust-fem` 2.2 parser and solver?

- CAD (STEP/BREP) probe → CLI mesh generation (auto boundary physical groups,
  2D Tri3 / 3D Tet4, max element size, MSH 2.2 ASCII) → `rust-fem` parse →
  solve with physical-group binding.
- Existing `.msh` (2.2 direct, 4.2 ASCII/binary via CLI conversion) and `.geo`
  fixture.
- Duplicate domain-cell detection after 4.2 → 2.2 conversion.
- Failure paths: missing binary, old version, non-zero exit, kill/cancel.

## Run

Requires a local `gmsh` CLI (tested against `/opt/homebrew/bin/gmsh` =
`5.0.0-git`, macOS arm64). From the repository root:

```bash
cargo run --quiet --manifest-path prototype/gmsh_pipeline/Cargo.toml
```

The binary runs 17 checks against temporary files only and exits 0 on success.
Fixtures in `fixtures/` (`box.step`, `box.brep`, `box.iges`, `plate.step`,
`plate.brep`) were exported from `box_geom.geo` / `plate_geom.geo` by the same
Gmsh CLI (`gmsh -0 <geo> -format <fmt> -o <file>`).

## Observed result (2026-12-27, Gmsh 5.0.0-git)

`SUMMARY passed=17 failed=0` (runtime ~5 s). Highlights:

- `plate.step` / `plate.brep` → dim 2, 71 nodes, 112 Tri3, 4 `curve_*` boundary
  groups, `domain` group; `LinearStaticAnalysis::run` succeeds (residual ≈ 1e-14).
- `box.step` / `box.brep` → dim 3, ~295 nodes, 900 Tet4, 6 `surface_*` boundary
  groups, `domain` group; solve succeeds (residual ≈ 5e-15).
- `lame_cylinder.msh` direct parse and `lame_cylinder.geo` via
  `gmsh -2 -format msh22` both give 9801 nodes / 9600 Quad4.
- 4.2 ASCII and 4.2 binary generated `.msh` are rejected by the 2.2 parser,
  then converted by `gmsh <in> -format msh22 -o <out> -save` to 2.2 and parsed
  identically (295 nodes / 900 Tet4, names preserved).
- 4.2 mesh with one volume in two physical groups converts to 2.2 with duplicate
  domain connectivity: 1800 Tet4 reported, 900 duplicates detected by the
  prototype duplicate check.
- Failure paths classify as expected: missing binary, fake old version `3.0.0`,
  fake exit code 7, malformed STEP (stage `probe`, exit 1), and killing a
  long-running real `gmsh` mesh process (`SIGKILL`, ~1 ms).

## Findings and required amendments

1. **`Mesh.SaveAll = 1` breaks physical-group binding on Gmsh 5.0.0.** In MSH
   2.2 output, every element gets physical tag `0` even though `$PhysicalNames`
   is written; `Mesh::boundary_cells` then fails for every declared group.
   Use `Mesh.SaveAll = 0` **plus** an explicit domain physical group
   (`Physical Volume("domain") = {...}` in 3D or
   `Physical Surface("domain") = {...}` in 2D), with boundary groups
   `surface_<entity_tag>` / `curve_<entity_tag>`. The solver still finds domain
   cells by dimension; the explicit `"domain"` group is only an MSH2
   serialization requirement.
2. **Dynamic physical names in a single `.geo` file are not usable.** Gmsh
   scripting does not accept a string variable or `Sprintf` result as the name
   argument of `Physical Surface(...)`, and arrays use `()` (0-based). The
   working approach is a two-phase CLI flow: a `-0` probe script prints entity
   tags (`Printf("PROTO ...")`), then the adapter generates a `.geo` with
   literal `Physical Surface("surface_<tag>")` / `Physical Curve("curve_<tag>")`
   lines and runs `gmsh -2` / `-3`.
3. **IGES is surface-only in this pipeline.** `box.iges` exported by Gmsh/OCC
   re-imports as 6 surfaces + 24 curves and **no volume**; auto-detection
   classifies it as 2D (dim 2), and meshing/solving a solid workflow fails.
   Recommend dropping IGES/IGS from first-version CAD support (keep STEP/STP,
   BREP, `.geo`), or explicitly restricting it to surface-only 2D geometry.
4. **MSH2 duplicate-domain risk is real.** 4.2 → 2.2 multi-group conversion
   produced 1800 Tet4 with 900 duplicate connectivities; existing parser loads
   them silently (would double-count stiffness). The duplicate-domain check in
   ticket 04/05 is required in validation; prototype check caught all 900.
5. **Baseline is Gmsh 5.0.0-git.** Gmsh 4.x was not available locally; the
   probe/generated script uses `Volume{:}`, `Surface{:}`, `Boundary{...}`,
   `If/For/Printf`. Verify at implementation time or raise the minimum accepted
   version to the tested baseline.
6. `.geo` input is passed through to the CLI (`-format msh22`); physical groups
   come from the script itself (no auto-generation). Existing fixture works;
   scripts without physical groups can still load but have no group bindings.
