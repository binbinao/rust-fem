#!/usr/bin/env python3
"""Independent Python cross-oracle verification for rust-fem.

Run from repository root:
    uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py

Coverage:

- Phase 1 linear elasticity: self-contained Gmsh 2.2 parser, independent
  Q4/Tri3 FEM assembly and solve in NumPy/SciPy, cross-checked against the
  `rust-fem` CLI on generated beam meshes (displacements and reactions).
- Phase 2 J2 plasticity: independent NumPy radial-return / linear isotropic
  hardening material-point implementation for a uniaxial loading / unloading /
  reloading cycle (with hardening and ideal plasticity). The lateral strain is
  solved independently from `sigma_yy = sigma_zz = 0`, the Python response is
  checked against the closed-form uniaxial stress/strain relation, and then
  cross-checked step-by-step against the Rust public material API
  (`rust_fem::material::J2Plasticity::update`). A CLI PlaneStrain uniform
  deformation solve is also checked against the Python material point response
  (displacement, nodal equivalent plastic strain, nodal von Mises).
- Phase 2 Neo-Hookean hyperelasticity: independent uniaxial analytic reference
  (plane strain and 3D) obtained by solving `P_yy = P_zz = 0` and enforcing
  `P_xx = traction` from the compressible Neo-Hookean energy, cross-checked
  against the Rust public `NeoHookean::evaluate` /
  `NeoHookean::evaluate_plane_strain` API. CLI PlaneStrain uniaxial tension and
  compression solves are checked against the analytic affine displacement,
  nodal von Mises, and reaction force.
- Phase 3 phase-field fracture: independent NumPy/SciPy 2D PlaneStrain Quad4
  AT2 staggered solver (volumetric-deviatoric split, history field,
  degradation/residual stiffness, initial crack group, adaptive load stepping
  and cutback) cross-checked against the Rust public phase-field material API
  and CLI on a notched plate and a uniform compression case. Final `u_full`,
  `nodal_damage`, VTU `Damage`, `reaction_sum`, load-step counts/factors and
  max damage are compared with explicit tolerances; compression no-spurious-
  damage and unloading/no-healing invariants are also checked at the material
  point and solver level.
- Phase 4B shell: independent NumPy/SciPy flat-facet Quad4 MITC4 shell
  reference (local frames, 2x2 in-plane Gauss, MITC4 covariant shear, 3-point
  through-thickness Gauss, shear correction 5/6, drilling stabilization) for a
  tilted membrane patch, tilted pure-bending patch, simply supported square
  plate under uniform pressure, and cantilever tip nodal force. Rust CLI JSON
  `u_full`, `reaction_sum`, `n_free_dof`, shell metadata and VTU
  `Displacement`/`Rotation` are compared with explicit tolerances, and the
  plate center deflection is also checked against the Reissner-Mindlin Navier
  Fourier series.
- Phase 4C frictionless penalty NTS contact: independent NumPy/SciPy 2D
  PlaneStrain Quad4 + active-set penalty NTS reference for a two-block
  compression patch with prescribed displacement (explicit penalty), the
  automatic penalty formula `k_n = 10 E_ref / h_ref`, and a nodal-force load
  case giving non-zero reactions. Rust CLI report/JSON/VTU `u_full`,
  `nodal_contact_pressure`, active contact state, `max_penetration`,
  per-load-step contact summaries, `reaction_sum` and equilibrium are compared
  with explicit tolerances.

Every comparison uses explicit tolerances below and raises on mismatch, so the
script exits non-zero when Rust and the independent Python reference disagree.
Temporary Gmsh 2.2 meshes, case files, outputs, and a small Rust probe are
created under a temporary directory. The probe is compiled with `rustc` against
the built `rust_fem` rlib and only uses the public material API; no Rust private
modules, Gmsh CLI, or GPU are used.

The script builds the release CLI (`cargo build --release`) before running the
checks.
"""

from __future__ import annotations

import json
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np
from scipy.optimize import brentq
from scipy.sparse import coo_matrix
from scipy.sparse.linalg import spsolve

ROOT = Path(__file__).resolve().parents[2]


def parse_msh22(path: Path):
    """Self-contained Gmsh 2.2 ASCII parser (independent of Rust parser)."""
    lines = [ln.strip() for ln in path.read_text().splitlines() if ln.strip()]
    i = 0
    physical_names: dict[tuple[int, int], str] = {}
    node_ids: list[int] = []
    coords: list[tuple[float, float, float]] = []
    elements: list[tuple[int, int, list[int]]] = []

    while i < len(lines):
        tok = lines[i]
        i += 1
        if tok == "$MeshFormat":
            parts = lines[i].split()
            assert abs(float(parts[0]) - 2.2) < 1e-12 and parts[1] == "0"
            i += 1
            assert lines[i] == "$EndMeshFormat"
            i += 1
        elif tok == "$PhysicalNames":
            n = int(lines[i])
            i += 1
            for _ in range(n):
                dim_s, tag_s, name_s = lines[i].split(None, 2)
                name = name_s.strip()
                assert name.startswith('"') and name.endswith('"')
                physical_names[(int(dim_s), int(tag_s))] = name[1:-1]
                i += 1
            assert lines[i] == "$EndPhysicalNames"
            i += 1
        elif tok == "$Nodes":
            n = int(lines[i])
            i += 1
            id_map: dict[int, int] = {}
            for k in range(n):
                parts = lines[i].split()
                ext_id = int(parts[0])
                id_map[ext_id] = k
                node_ids.append(ext_id)
                coords.append((float(parts[1]), float(parts[2]), float(parts[3])))
                i += 1
            assert lines[i] == "$EndNodes"
            i += 1
        elif tok == "$Elements":
            n = int(lines[i])
            i += 1
            for _ in range(n):
                parts = [int(x) for x in lines[i].split()]
                etype = parts[1]
                ntags = parts[2]
                phys_tag = parts[3] if ntags >= 1 else 0
                conn = [id_map[x] for x in parts[3 + ntags :]]
                elements.append((etype, phys_tag, conn))
                i += 1
            assert lines[i] == "$EndElements"
            i += 1
        elif tok.startswith("$End"):
            continue
        else:
            raise ValueError(f"Unexpected Gmsh token: {tok}")

    xyz = np.asarray(coords, dtype=float)
    lines2 = [(tag, conn) for et, tag, conn in elements if et == 1]
    quads = [conn for et, _, conn in elements if et == 3]
    tris = [conn for et, _, conn in elements if et == 2]
    return physical_names, xyz, lines2, quads, tris


def plane_stress_D(E: float, nu: float) -> np.ndarray:
    return (E / (1.0 - nu**2)) * np.array(
        [[1.0, nu, 0.0], [nu, 1.0, 0.0], [0.0, 0.0, 0.5 * (1.0 - nu)]]
    )


def q4_ke(xy: np.ndarray, D: np.ndarray) -> np.ndarray:
    """4-node bilinear quad stiffness via 2x2 Gauss-Legendre quadrature."""
    signs = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
    g = 1.0 / np.sqrt(3.0)
    ke = np.zeros((8, 8), dtype=float)
    for xi in (-g, g):
        for eta in (-g, g):
            d_nat = np.array(
                [
                    [0.25 * sx * (1.0 + sy * eta), 0.25 * sy * (1.0 + sx * xi)]
                    for sx, sy in signs
                ]
            )  # rows = node a, cols = [dN/dxi, dN/deta]
            # J[r, c] = d(x_c)/d(xi_r): chain rule dN_nat = J @ dN_xy
            J = np.array(
                [
                    [
                        np.dot(d_nat[:, 0], xy[:, 0]),
                        np.dot(d_nat[:, 0], xy[:, 1]),
                    ],
                    [
                        np.dot(d_nat[:, 1], xy[:, 0]),
                        np.dot(d_nat[:, 1], xy[:, 1]),
                    ],
                ]
            )
            det_j = float(np.linalg.det(J))
            if det_j <= 1e-14:
                raise ValueError(f"Non-positive Q4 Jacobian det(J)={det_j}")
            d_xy = np.linalg.solve(J, d_nat.T).T  # rows = node a, cols = [dN/dx, dN/dy]
            B = np.zeros((3, 8), dtype=float)
            for a in range(4):
                B[0, 2 * a] = d_xy[a, 0]
                B[1, 2 * a + 1] = d_xy[a, 1]
                B[2, 2 * a] = d_xy[a, 1]
                B[2, 2 * a + 1] = d_xy[a, 0]
            ke += (B.T @ D @ B) * det_j
    return ke


def tri3_ke(xy: np.ndarray, D: np.ndarray) -> np.ndarray:
    """3-node constant strain triangle stiffness."""
    x0, y0 = xy[0]
    x1, y1 = xy[1]
    x2, y2 = xy[2]
    det = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0)
    if det <= 1e-14:
        raise ValueError(f"Non-positive Tri3 area*2={det}")
    b = np.array([y1 - y2, y2 - y0, y0 - y1])
    c = np.array([x2 - x1, x0 - x2, x1 - x0])
    B = np.array(
        [
            [b[0], 0.0, b[1], 0.0, b[2], 0.0],
            [0.0, c[0], 0.0, c[1], 0.0, c[2]],
            [c[0], b[0], c[1], b[1], c[2], b[2]],
        ]
    ) / det
    return 0.5 * det * (B.T @ D @ B)


def self_check_unit_square() -> None:
    xy = np.array([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]])
    xi = eta = 0.0
    signs = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
    d_nat = np.array(
        [
            [0.25 * sx * (1.0 + sy * eta), 0.25 * sy * (1.0 + sx * xi)]
            for sx, sy in signs
        ]
    )
    assert np.allclose(d_nat[:, 0], [-0.25, 0.25, 0.25, -0.25])
    assert np.allclose(d_nat[:, 1], [-0.25, -0.25, 0.25, 0.25])
    ke = q4_ke(xy, plane_stress_D(200e9, 0.3))
    assert np.allclose(ke.sum(axis=1), 0.0, atol=1e-4)


def write_beam_msh(
    path: Path, L: float, H: float, nx: int, ny: int, mode: str
) -> None:
    def nid(i: int, j: int) -> int:
        return j * (nx + 1) + i + 1

    out = [
        "$MeshFormat",
        "2.2 0 8",
        "$EndMeshFormat",
        "$PhysicalNames",
        "5",
        '1 1 "left"',
        '1 2 "right"',
        '1 3 "bottom"',
        '1 4 "top"',
        '2 10 "domain"',
        "$EndPhysicalNames",
        "$Nodes",
        str((nx + 1) * (ny + 1)),
    ]
    for j in range(ny + 1):
        for i in range(nx + 1):
            out.append(f"{nid(i, j)} {L * i / nx:.12g} {H * j / ny:.12g} 0.0")
    out.append("$EndNodes")

    elems: list[str] = []
    eid = 1
    # Boundary Line2 cells with tags [phys, geom]
    for i in range(ny):
        elems.append(f"{eid} 1 2 1 1 {nid(0, i)} {nid(0, i + 1)}")
        eid += 1
        elems.append(
            f"{eid} 1 2 2 2 {nid(nx, i)} {nid(nx, i + 1)}"
        )
        eid += 1
    for i in range(nx):
        elems.append(f"{eid} 1 2 3 3 {nid(i, 0)} {nid(i + 1, 0)}")
        eid += 1
        elems.append(
            f"{eid} 1 2 4 4 {nid(i, ny)} {nid(i + 1, ny)}"
        )
        eid += 1

    for j in range(ny):
        for i in range(nx):
            n00, n10, n11, n01 = nid(i, j), nid(i + 1, j), nid(i + 1, j + 1), nid(i, j + 1)
            if mode == "q4":
                elems.append(f"{eid} 3 2 10 10 {n00} {n10} {n11} {n01}")
                eid += 1
            elif mode == "tri3":
                elems.append(f"{eid} 2 2 10 10 {n00} {n10} {n11}")
                eid += 1
                elems.append(f"{eid} 2 2 10 10 {n00} {n11} {n01}")
                eid += 1
            else:
                raise ValueError(mode)

    out.append("$Elements")
    out.append(str(len(elems)))
    out.extend(elems)
    out.append("$EndElements")
    path.write_text("\n".join(out) + "\n")


def write_notched_plate_msh(
    path: Path,
    L: float,
    H: float,
    nx: int,
    ny: int,
    notch_cells: int,
) -> None:
    """Write a 2D Q4 plate with a horizontal notch line Physical Group."""
    if ny % 2 != 0:
        raise ValueError("notched plate requires even ny so y=H/2 is a node row")
    if not (1 <= notch_cells < nx):
        raise ValueError("notch must terminate inside the plate")

    def nid(i: int, j: int) -> int:
        return j * (nx + 1) + i + 1

    out = [
        "$MeshFormat",
        "2.2 0 8",
        "$EndMeshFormat",
        "$PhysicalNames",
        "6",
        '1 1 "bottom"',
        '1 2 "top"',
        '1 3 "left"',
        '1 4 "right"',
        '1 5 "notch"',
        '2 10 "domain"',
        "$EndPhysicalNames",
        "$Nodes",
        str((nx + 1) * (ny + 1)),
    ]
    for j in range(ny + 1):
        for i in range(nx + 1):
            out.append(f"{nid(i, j)} {L * i / nx:.12g} {H * j / ny:.12g} 0.0")
    out.append("$EndNodes")

    elems: list[str] = []
    eid = 1
    for i in range(nx):
        elems.append(f"{eid} 1 2 1 1 {nid(i, 0)} {nid(i + 1, 0)}")
        eid += 1
        elems.append(f"{eid} 1 2 2 2 {nid(i, ny)} {nid(i + 1, ny)}")
        eid += 1
    for j in range(ny):
        elems.append(f"{eid} 1 2 3 3 {nid(0, j)} {nid(0, j + 1)}")
        eid += 1
        elems.append(f"{eid} 1 2 4 4 {nid(nx, j)} {nid(nx, j + 1)}")
        eid += 1
    notch_row = ny // 2
    for i in range(notch_cells):
        elems.append(
            f"{eid} 1 2 5 5 {nid(i, notch_row)} {nid(i + 1, notch_row)}"
        )
        eid += 1
    for j in range(ny):
        for i in range(nx):
            n00 = nid(i, j)
            n10 = nid(i + 1, j)
            n11 = nid(i + 1, j + 1)
            n01 = nid(i, j + 1)
            elems.append(f"{eid} 3 2 10 10 {n00} {n10} {n11} {n01}")
            eid += 1

    out.append("$Elements")
    out.append(str(len(elems)))
    out.extend(elems)
    out.append("$EndElements")
    path.write_text("\n".join(out) + "\n")


def solve_python(
    msh_path: Path,
    E: float,
    nu: float,
    fixed_groups: list[tuple[str, list[int]]],
    tractions: list[tuple[str, list[float]]],
) -> tuple[np.ndarray, np.ndarray, float]:
    phys_names, xyz, lines2, quads, tris = parse_msh22(msh_path)
    D = plane_stress_D(E, nu)
    n_nodes = xyz.shape[0]
    n_dof = 2 * n_nodes

    rows: list[int] = []
    cols: list[int] = []
    vals: list[float] = []
    for conn in quads:
        ke = q4_ke(xyz[conn, :2], D)
        for a in range(4):
            for ca in range(2):
                for b in range(4):
                    for cb in range(2):
                        rows.append(2 * conn[a] + ca)
                        cols.append(2 * conn[b] + cb)
                        vals.append(ke[2 * a + ca, 2 * b + cb])
    for conn in tris:
        ke = tri3_ke(xyz[conn, :2], D)
        for a in range(3):
            for ca in range(2):
                for b in range(3):
                    for cb in range(2):
                        rows.append(2 * conn[a] + ca)
                        cols.append(2 * conn[b] + cb)
                        vals.append(ke[2 * a + ca, 2 * b + cb])

    K = coo_matrix((vals, (rows, cols)), shape=(n_dof, n_dof)).tocsc()
    f_ext = np.zeros(n_dof, dtype=float)

    def group_nodes(gname: str) -> np.ndarray:
        tags = [
            tag
            for (dim, tag), nm in phys_names.items()
            if dim == 1 and nm == gname
        ]
        assert len(tags) == 1, f"group {gname} not found"
        tag = tags[0]
        s: set[int] = set()
        for etag, conn in lines2:
            if etag == tag:
                s.update(conn)
        return np.array(sorted(s), dtype=int)

    fixed_mask = np.zeros(n_dof, dtype=bool)
    for gname, comps in fixed_groups:
        for n in group_nodes(gname):
            for c in comps:
                fixed_mask[2 * n + c] = True

    for gname, tvec in tractions:
        tags = [
            tag for (dim, tag), nm in phys_names.items() if dim == 1 and nm == gname
        ]
        tag = tags[0]
        t = np.asarray(tvec[:2], dtype=float)
        for etag, conn in lines2:
            if etag != tag:
                continue
            p0, p1 = xyz[conn[0], :2], xyz[conn[1], :2]
            le = float(np.linalg.norm(p1 - p0))
            for s in (-1.0 / np.sqrt(3.0), 1.0 / np.sqrt(3.0)):
                N = [0.5 * (1.0 - s), 0.5 * (1.0 + s)]
                for a in range(2):
                    f_ext[2 * conn[a] : 2 * conn[a] + 2] += N[a] * t * (0.5 * le)

    free = ~fixed_mask
    u = np.zeros(n_dof, dtype=float)
    u[free] = spsolve(K[free][:, free], f_ext[free])
    react = K @ u - f_ext
    reaction_sum = np.array([react[0::2].sum(), react[1::2].sum(), 0.0])
    # Apply zero-Dirichlet mask check: reaction vector zero at free DOFs
    assert np.allclose(react[free], 0.0, rtol=1e-8, atol=1e-4)
    f_load_norm = float(np.linalg.norm(f_ext))
    assert f_load_norm > 0.0
    return u, reaction_sum, f_load_norm


def run_case(binary: Path, workdir: Path, mode: str) -> dict[str, float]:
    L, H, nx, ny = 4.0, 1.0, 24, 6
    E, nu = 200e9, 0.3
    msh_path = workdir / f"beam_{mode}.msh"
    write_beam_msh(msh_path, L, H, nx, ny, mode)

    out_json = workdir / f"rust_result_{mode}.json"
    case = {
        "mesh_path": msh_path.name,
        "material": {"youngs_modulus": E, "poisson_ratio": nu, "kind": "PlaneStress"},
        "dirichlet": [{"group": "left", "components": [0, 1]}],
        "surface_tractions": [{"group": "right", "traction": [0.0, -1.0e6, 0.0]}],
        "body_force": [0.0, 0.0, 0.0],
        "output_json": out_json.name,
    }
    case_path = workdir / f"case_{mode}.json"
    case_path.write_text(json.dumps(case, indent=2))

    proc = subprocess.run(
        [str(binary), str(case_path)],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"rust-fem failed ({proc.returncode}):\n{proc.stderr}")

    payload = json.loads(out_json.read_text())
    u_rust = np.asarray(payload["u_full"], dtype=float)
    r_rust = np.asarray(payload["reaction_sum"], dtype=float)

    u_py, r_py, _ = solve_python(
        msh_path,
        E,
        nu,
        fixed_groups=[("left", [0, 1])],
        tractions=[("right", [0.0, -1.0e6, 0.0])],
    )

    assert u_rust.shape == u_py.shape, (u_rust.shape, u_py.shape)
    max_abs_diff = float(np.max(np.abs(u_rust - u_py)))
    max_abs_u = float(np.max(np.abs(u_py)))
    max_rel_diff = max_abs_diff / max_abs_u

    # Support reaction force ON the structure balances the applied downward traction (-1e6 * H),
    # so reaction_sum[1] = +1e6 * H in both Python (K u - f_ext at fixed DOFs) and Rust.
    support_fy = 1.0e6 * H
    py_eq_rel = abs(r_py[1] - support_fy) / abs(support_fy)
    rust_eq_rel = float(
        np.max(np.abs(r_rust - r_py)) / max(float(np.max(np.abs(r_py))), 1.0)
    )

    print(
        f"[{mode.upper()}] n_dof={u_py.size} n_free_dof={payload['n_free_dof']} "
        f"max|u_py|={max_abs_u:.6e} max_rel_u_diff={max_rel_diff:.3e} "
        f"reaction_rel_diff={rust_eq_rel:.3e} py_eq_rel={py_eq_rel:.3e} "
        f"reaction_sum_rust={r_rust.tolist()}"
    )

    if not (max_rel_diff < 1e-8 and rust_eq_rel < 1e-8 and py_eq_rel < 1e-8):
        raise AssertionError(
            f"{mode} cross-oracle failed: u_rel={max_rel_diff}, r_rel={rust_eq_rel}"
        )
    return {"max_rel_u_diff": max_rel_diff, "reaction_rel_diff": rust_eq_rel}


# ---------------------------------------------------------------------------
# Phase 2 nonlinear cross-oracle
# ---------------------------------------------------------------------------

# Explicit comparison tolerances for the nonlinear cross-oracle checks.
J2_ANALYTIC_RTOL = 1e-8
J2_ANALYTIC_ATOL = 1e-9
J2_CYCLIC_STRESS_RTOL = 1e-9
J2_CYCLIC_PLASTIC_ATOL = 1e-11
J2_CLI_DISPLACEMENT_ATOL = 1e-8
J2_CLI_PEEQ_RTOL = 1e-7
J2_CLI_PEEQ_ATOL = 1e-10
J2_CLI_VM_RTOL = 1e-7
J2_CLI_VM_ATOL = 1e-6
NEO_ANALYTIC_RESIDUAL_RTOL = 1e-8
NEO_API_RTOL = 1e-10
NEO_API_ATOL = 1e-9
NEO_CLI_DISPLACEMENT_RTOL = 1e-7
NEO_CLI_DISPLACEMENT_ATOL = 1e-8
NEO_CLI_VM_RTOL = 1e-6
NEO_CLI_VM_ATOL = 1e-6
NEO_CLI_REACTION_RTOL = 1e-6
NEO_CLI_REACTION_ATOL = 1e-6


def lame_constants(E: float, nu: float) -> tuple[float, float]:
    mu = E / (2.0 * (1.0 + nu))
    lam = E * nu / ((1.0 + nu) * (1.0 - 2.0 * nu))
    return mu, lam


def elastic_matrix_3d(E: float, nu: float) -> np.ndarray:
    mu, lam = lame_constants(E, nu)
    D = np.zeros((6, 6), dtype=float)
    D[:3, :3] = lam + 2.0 * mu * np.eye(3)
    D[3:, 3:] = mu * np.eye(3)
    return D


def von_mises_voigt(stress: np.ndarray) -> float:
    """von Mises equivalent stress from Voigt stress [xx,yy,zz,xy,yz,zx]."""
    s = np.asarray(stress, dtype=float)
    return float(
        np.sqrt(
            0.5 * ((s[0] - s[1]) ** 2 + (s[1] - s[2]) ** 2 + (s[2] - s[0]) ** 2)
            + 3.0 * (s[3] ** 2 + s[4] ** 2 + s[5] ** 2)
        )
    )


def j2_update_3d(
    E: float,
    nu: float,
    yield_stress: float,
    hardening_modulus: float,
    strain: np.ndarray,
    plastic_strain: np.ndarray,
    eq_plastic: float,
) -> tuple[np.ndarray, np.ndarray, float]:
    """Independent 3D J2 radial return with linear isotropic hardening.

    Voigt order is [εxx, εyy, εzz, γxy, γyz, γzx] with engineering shear; the
    returned plastic strain uses the same engineering-shear convention.
    """
    strain = np.asarray(strain, dtype=float)
    plastic_strain = np.asarray(plastic_strain, dtype=float)
    D = elastic_matrix_3d(E, nu)
    trial = D @ (strain - plastic_strain)
    mean = float(np.mean(trial[:3]))
    dev = trial.copy()
    dev[:3] -= mean
    q = von_mises_voigt(dev)
    yield_old = yield_stress + hardening_modulus * eq_plastic
    if q - yield_old <= 0.0:
        return trial, plastic_strain.copy(), float(eq_plastic)
    if q <= 0.0:
        raise ValueError(f"non-positive trial von Mises stress: {q}")
    mu, _ = lame_constants(E, nu)
    dlambda = (q - yield_old) / (3.0 * mu + hardening_modulus)
    factor = 1.0 - 3.0 * mu * dlambda / q
    stress = factor * dev
    stress[:3] += mean
    flow = np.empty(6, dtype=float)
    flow[:3] = 1.5 * dev[:3] / q
    flow[3:] = 3.0 * dev[3:] / q
    return stress, plastic_strain + dlambda * flow, float(eq_plastic + dlambda)


def j2_uniaxial_total_strain(
    E: float,
    nu: float,
    yield_stress: float,
    hardening_modulus: float,
    eps_xx: float,
    plastic_strain: np.ndarray,
    eq_plastic: float,
) -> tuple[np.ndarray, np.ndarray, np.ndarray, float]:
    """Solve lateral total strain so a 3D J2 point update has sigma_yy=sigma_zz=0."""
    def point(lateral: float):
        strain = np.array([eps_xx, lateral, lateral, 0.0, 0.0, 0.0], dtype=float)
        stress, new_plastic, new_eq = j2_update_3d(
            E,
            nu,
            yield_stress,
            hardening_modulus,
            strain,
            plastic_strain,
            eq_plastic,
        )
        return strain, stress, new_plastic, new_eq

    def lateral_stress(lateral: float) -> float:
        return float(point(lateral)[1][1])

    scale = max(0.05, 5.0 * abs(eps_xx) + 3.0 * abs(eq_plastic) + 0.01)
    while lateral_stress(-scale) > 0.0 or lateral_stress(scale) < 0.0:
        scale *= 2.0
        if scale > 10.0:
            raise RuntimeError("failed to bracket J2 uniaxial lateral strain")
    lateral = brentq(
        lateral_stress,
        -scale,
        scale,
        xtol=1e-15,
        rtol=1e-14,
        maxiter=200,
    )
    strain, stress, new_plastic, new_eq = point(float(lateral))
    residual = max(abs(float(stress[1])), abs(float(stress[2])))
    assert residual <= 1e-8 * max(1.0, abs(float(stress[0])), yield_stress), (
        f"J2 uniaxial lateral stress residual too large: {residual}"
    )
    return strain, stress, new_plastic, new_eq


def j2_uniaxial_analytic_path(
    E: float,
    yield_stress: float,
    hardening_modulus: float,
    axial_path: list[float],
) -> list[tuple[float, float]]:
    """Closed-form uniaxial stress and equivalent plastic strain for a strain path."""
    eq_plastic = 0.0
    rows: list[tuple[float, float]] = []
    for eps_xx in axial_path:
        trial = E * (eps_xx - eq_plastic)
        yield_old = yield_stress + hardening_modulus * eq_plastic
        if trial < -yield_old:
            raise ValueError("test path must not trigger reversed compressive yielding")
        if trial > yield_old:
            eq_plastic = (E * eps_xx - yield_stress) / (E + hardening_modulus)
        stress = E * (eps_xx - eq_plastic)
        rows.append((stress, eq_plastic))
    return rows


def j2_cyclic_python_path(
    E: float,
    nu: float,
    yield_stress: float,
    hardening_modulus: float,
    axial_path: list[float],
):
    plastic = np.zeros(6, dtype=float)
    eq_plastic = 0.0
    path = []
    for eps_xx in axial_path:
        strain, stress, plastic, eq_plastic = j2_uniaxial_total_strain(
            E,
            nu,
            yield_stress,
            hardening_modulus,
            eps_xx,
            plastic,
            eq_plastic,
        )
        path.append((eps_xx, strain, stress, plastic.copy(), eq_plastic))
    return path


def neo_uniaxial_reference(
    E: float, nu: float, traction: float, plane_strain: bool
) -> dict[str, object]:
    """Independent compressible Neo-Hookean uniaxial analytic reference.

    For F = diag(lambda_axial, s, 1) (plane strain) or diag(lambda_axial, s, s)
    (3D), solve P_yy = P_zz = 0 and P_xx = traction from
    W = mu/2 (tr C - 3) - mu ln J + lambda/2 (ln J)^2.
    """
    mu, lam = lame_constants(E, nu)
    k = mu / lam

    def axial_stretch(s: float) -> float:
        lateral_product = s if plane_strain else s * s
        return float(np.exp(k * (1.0 - s * s)) / lateral_product)

    def residual(s: float) -> float:
        l = axial_stretch(s)
        return float(mu * (l - s * s / l) - traction)

    lo, hi = 0.25, 4.0
    f_lo, f_hi = residual(lo), residual(hi)
    if not (f_lo > 0.0 and f_hi < 0.0):
        raise RuntimeError(
            f"failed to bracket Neo-Hookean lateral stretch: f({lo})={f_lo}, f({hi})={f_hi}"
        )
    s = float(brentq(residual, lo, hi, xtol=1e-15, rtol=1e-14, maxiter=200))
    l = axial_stretch(s)
    F = np.eye(3, dtype=float)
    F[0, 0] = l
    F[1, 1] = s
    if not plane_strain:
        F[2, 2] = s
    J = float(np.linalg.det(F))
    if J <= 1e-14:
        raise ValueError(f"invalid Neo-Hookean det F: {J}")
    inv_f_t = np.linalg.inv(F).T
    P = mu * F + (lam * np.log(J) - mu) * inv_f_t
    cauchy = (P @ F.T) / J
    scale = max(1.0, abs(traction))
    assert abs(float(P[0, 0]) - traction) <= NEO_ANALYTIC_RESIDUAL_RTOL * scale, (
        f"Neo-Hookean P_xx residual too large: {P[0, 0]} vs {traction}"
    )
    assert abs(float(P[1, 1])) <= NEO_ANALYTIC_RESIDUAL_RTOL * scale, (
        f"Neo-Hookean P_yy residual too large: {P[1, 1]}"
    )
    if plane_strain:
        expected_pzz = lam * np.log(J)
        assert abs(float(P[2, 2]) - expected_pzz) <= NEO_ANALYTIC_RESIDUAL_RTOL * max(
            1.0, abs(expected_pzz), scale
        )
    else:
        assert abs(float(P[2, 2])) <= NEO_ANALYTIC_RESIDUAL_RTOL * scale
    for i in range(3):
        for j in range(3):
            if i != j:
                assert abs(float(P[i, j])) <= NEO_ANALYTIC_RESIDUAL_RTOL * scale
                assert abs(float(cauchy[i, j])) <= NEO_ANALYTIC_RESIDUAL_RTOL * scale
    stress_voigt = np.array(
        [
            cauchy[0, 0],
            cauchy[1, 1],
            cauchy[2, 2],
            cauchy[0, 1],
            cauchy[1, 2],
            cauchy[2, 0],
        ],
        dtype=float,
    )
    return {
        "lambda_axial": l,
        "lambda_lateral": s,
        "F": F,
        "J": J,
        "pk1": P,
        "cauchy": cauchy,
        "von_mises": von_mises_voigt(stress_voigt),
    }


RUST_PROBE_SOURCE = r"""
use std::io::{self, Read};

use rust_fem::material::{
    ElasticityKind, J2Plasticity, J2State, NeoHookean, PhaseFieldAT2, PhaseFieldState,
};

fn parse_kind(raw: &str) -> ElasticityKind {
    match raw {
        "PlaneStrain" => ElasticityKind::PlaneStrain,
        "ThreeDimensional" => ElasticityKind::ThreeDimensional,
        other => panic!("unsupported ElasticityKind: {other}"),
    }
}

fn take<'a>(tokens: &[&'a str], idx: &mut usize) -> &'a str {
    let value = tokens[*idx];
    *idx += 1;
    value
}

fn take_f64(tokens: &[&str], idx: &mut usize) -> f64 {
    take(tokens, idx).parse().expect("invalid float token")
}

fn take_usize(tokens: &[&str], idx: &mut usize) -> usize {
    take(tokens, idx).parse().expect("invalid usize token")
}

fn main() {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input).expect("read stdin");
    let tokens: Vec<&str> = input.split_whitespace().collect();
    let mut idx = 0usize;
    let mode = take(&tokens, &mut idx);
    match mode {
        "J2" => {
            let e = take_f64(&tokens, &mut idx);
            let nu = take_f64(&tokens, &mut idx);
            let yield_stress = take_f64(&tokens, &mut idx);
            let hardening = take_f64(&tokens, &mut idx);
            let kind = parse_kind(take(&tokens, &mut idx));
            let nsteps = take_usize(&tokens, &mut idx);
            let material = J2Plasticity::new(e, nu, kind, yield_stress, hardening)
                .expect("J2Plasticity::new");
            let dim = if matches!(kind, ElasticityKind::PlaneStrain) { 3 } else { 6 };
            let mut state = J2State::default();
            for _ in 0..nsteps {
                let mut strain = vec![0.0_f64; dim];
                for value in &mut strain {
                    *value = take_f64(&tokens, &mut idx);
                }
                let response = material.update(&strain, &state).expect("J2 update");
                state = response.state;
                let mut parts: Vec<String> = Vec::with_capacity(13);
                for value in response.stress_3d.iter() {
                    parts.push(format!("{value:.17e}"));
                }
                for value in state.plastic_strain.iter() {
                    parts.push(format!("{value:.17e}"));
                }
                parts.push(format!("{:.17e}", state.equivalent_plastic_strain));
                println!("{}", parts.join(" "));
            }
        }
        "NEO" => {
            let e = take_f64(&tokens, &mut idx);
            let nu = take_f64(&tokens, &mut idx);
            let kind = parse_kind(take(&tokens, &mut idx));
            let nf = take_usize(&tokens, &mut idx);
            let material = NeoHookean::new(e, nu, kind).expect("NeoHookean::new");
            for _ in 0..nf {
                let mut f = [[0.0_f64; 3]; 3];
                for i in 0..3 {
                    for j in 0..3 {
                        f[i][j] = take_f64(&tokens, &mut idx);
                    }
                }
                let response = if matches!(kind, ElasticityKind::PlaneStrain) {
                    material
                        .evaluate_plane_strain(&[[f[0][0], f[0][1]], [f[1][0], f[1][1]]])
                        .expect("NeoHookean evaluate_plane_strain")
                } else {
                    material.evaluate(&f).expect("NeoHookean evaluate")
                };
                let mut parts: Vec<String> = Vec::with_capacity(18);
                for row in &response.pk1 {
                    for value in row {
                        parts.push(format!("{value:.17e}"));
                    }
                }
                for row in &response.cauchy {
                    for value in row {
                        parts.push(format!("{value:.17e}"));
                    }
                }
                println!("{}", parts.join(" "));
            }
        }
        "PHASE" => {
            let e = take_f64(&tokens, &mut idx);
            let nu = take_f64(&tokens, &mut idx);
            let kind = parse_kind(take(&tokens, &mut idx));
            let gc = take_f64(&tokens, &mut idx);
            let length_scale = take_f64(&tokens, &mut idx);
            let residual_stiffness = take_f64(&tokens, &mut idx);
            let nsteps = take_usize(&tokens, &mut idx);
            let material = PhaseFieldAT2::new(
                e,
                nu,
                kind,
                gc,
                length_scale,
                residual_stiffness,
            )
            .expect("PhaseFieldAT2::new");
            let strain_dim = if matches!(kind, ElasticityKind::PlaneStrain) { 3 } else { 6 };
            let tangent_dim = strain_dim;
            let mut state = PhaseFieldState::default();
            for _ in 0..nsteps {
                let mut strain = vec![0.0_f64; strain_dim];
                for value in &mut strain {
                    *value = take_f64(&tokens, &mut idx);
                }
                let damage = take_f64(&tokens, &mut idx);
                let response = material.update(&strain, damage, &state).expect("Phase update");
                state = response.state;
                let tangent = material.tangent(&strain, damage).expect("Phase tangent");
                let mut parts: Vec<String> = Vec::with_capacity(10 + tangent_dim * tangent_dim);
                for value in response.stress_3d.iter() {
                    parts.push(format!("{value:.17e}"));
                }
                for value in [
                    response.psi_plus,
                    response.psi_minus,
                    response.degradation,
                    state.history,
                ] {
                    parts.push(format!("{value:.17e}"));
                }
                for row in 0..tangent_dim {
                    for col in 0..tangent_dim {
                        parts.push(format!("{:.17e}", tangent[(row, col)]));
                    }
                }
                println!("{}", parts.join(" "));
            }
        }
        "PHASE" => {
            let e = take_f64(&tokens, &mut idx);
            let nu = take_f64(&tokens, &mut idx);
            let kind = parse_kind(take(&tokens, &mut idx));
            let gc = take_f64(&tokens, &mut idx);
            let length_scale = take_f64(&tokens, &mut idx);
            let residual_stiffness = take_f64(&tokens, &mut idx);
            let nsteps = take_usize(&tokens, &mut idx);
            let material = PhaseFieldAT2::new(
                e,
                nu,
                kind,
                gc,
                length_scale,
                residual_stiffness,
            )
            .expect("PhaseFieldAT2::new");
            let strain_dim = if matches!(kind, ElasticityKind::PlaneStrain) { 3 } else { 6 };
            let mut state = PhaseFieldState::default();
            for _ in 0..nsteps {
                let mut strain = vec![0.0_f64; strain_dim];
                for value in &mut strain {
                    *value = take_f64(&tokens, &mut idx);
                }
                let damage = take_f64(&tokens, &mut idx);
                let response = material.update(&strain, damage, &state).expect("Phase update");
                state = response.state;
                let tangent = material.tangent(&strain, damage).expect("Phase tangent");
                let mut parts: Vec<String> = Vec::with_capacity(10 + strain_dim * strain_dim);
                for value in response.stress_3d.iter() {
                    parts.push(format!("{value:.17e}"));
                }
                for value in [
                    response.psi_plus,
                    response.psi_minus,
                    response.degradation,
                    state.history,
                ] {
                    parts.push(format!("{value:.17e}"));
                }
                for row in 0..strain_dim {
                    for col in 0..strain_dim {
                        parts.push(format!("{:.17e}", tangent[(row, col)]));
                    }
                }
                println!("{}", parts.join(" "));
            }
        }
        other => panic!("unknown probe mode: {other}"),
    }
}
"""


def compile_rust_probe(workdir: Path) -> Path:
    source = workdir / "rust_probe.rs"
    source.write_text(RUST_PROBE_SOURCE)
    binary = workdir / "rust_probe"
    release_dir = ROOT / "target" / "release"
    subprocess.run(
        [
            "rustc",
            "--edition",
            "2024",
            "-Awarnings",
            "-L",
            f"dependency={release_dir / 'deps'}",
            "--extern",
            f"rust_fem={release_dir / 'librust_fem.rlib'}",
            str(source),
            "-o",
            str(binary),
        ],
        cwd=ROOT,
        check=True,
    )
    return binary


def run_rust_probe(probe: Path, payload: str) -> list[list[float]]:
    proc = subprocess.run(
        [str(probe)],
        input=payload,
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"Rust public-API probe failed ({proc.returncode}):\n{proc.stderr}"
        )
    rows = []
    for line in proc.stdout.strip().splitlines():
        if line.strip():
            rows.append([float(token) for token in line.split()])
    return rows


def j2_probe_payload(
    E: float,
    nu: float,
    yield_stress: float,
    hardening_modulus: float,
    strains: list[np.ndarray],
) -> str:
    lines = [
        "J2",
        f"{E:.17g} {nu:.17g} {yield_stress:.17g} {hardening_modulus:.17g} "
        f"ThreeDimensional {len(strains)}",
    ]
    for strain in strains:
        lines.append(" ".join(f"{value:.17e}" for value in np.asarray(strain).reshape(-1)))
    return "\n".join(lines) + "\n"


def neo_probe_payload(
    E: float, nu: float, kind: str, deformation_gradients: list[np.ndarray]
) -> str:
    lines = ["NEO", f"{E:.17g} {nu:.17g} {kind} {len(deformation_gradients)}"]
    for F in deformation_gradients:
        lines.append(
            " ".join(f"{value:.17e}" for value in np.asarray(F, dtype=float).reshape(-1))
        )
    return "\n".join(lines) + "\n"


def run_cli_case(binary: Path, case_path: Path) -> dict[str, object]:
    proc = subprocess.run(
        [str(binary), str(case_path)],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"rust-fem failed on {case_path.name} ({proc.returncode}):\n{proc.stderr}"
        )
    return json.loads(proc.stdout)


def parse_vtu_data_array(path: Path, name: str) -> np.ndarray:
    text = path.read_text()
    marker = f'Name="{name}"'
    pos = text.find(marker)
    if pos < 0:
        raise AssertionError(f"VTU field {name!r} not found in {path.name}")
    start = text.find(">", pos)
    if start < 0:
        raise AssertionError(f"malformed VTU field {name!r}")
    end = text.find("</DataArray>", start)
    if end < 0:
        raise AssertionError(f"unterminated VTU field {name!r}")
    return np.fromstring(text[start + 1 : end], sep=" ", dtype=float)


def run_j2_cyclic_oracle(probe: Path) -> None:
    E, nu = 210000.0, 0.3
    yield_stress, hardening = 250.0, 10000.0
    axial_path = [0.0005, 0.002, 0.004, 0.003, 0.002, 0.0055, 0.0035, 0.006]
    cases = [
        ("J2-CYCLIC-HARDENING", hardening),
        ("J2-CYCLIC-IDEAL", 0.0),
    ]
    for label, H in cases:
        expected_1d = j2_uniaxial_analytic_path(E, yield_stress, H, axial_path)
        py_path = j2_cyclic_python_path(E, nu, yield_stress, H, axial_path)
        plastic_steps = 0
        elastic_steps = 0
        previous_eq = 0.0
        for (eps_xx, strain, stress, plastic, eq), (exp_stress, exp_eq) in zip(
            py_path, expected_1d
        ):
            stress_scale = max(abs(exp_stress), yield_stress)
            if abs(float(stress[0]) - exp_stress) > J2_ANALYTIC_RTOL * stress_scale + J2_ANALYTIC_ATOL:
                raise AssertionError(
                    f"{label}: Python axial stress {stress[0]} != analytic {exp_stress}"
                )
            if abs(eq - exp_eq) > J2_ANALYTIC_RTOL * max(exp_eq, 1e-3) + J2_ANALYTIC_ATOL:
                raise AssertionError(
                    f"{label}: Python PEEQ {eq} != analytic {exp_eq} at eps={eps_xx}"
                )
            if abs(float(plastic[0]) - exp_eq) > J2_ANALYTIC_RTOL * max(exp_eq, 1e-3) + J2_ANALYTIC_ATOL:
                raise AssertionError(
                    f"{label}: Python plastic strain[0] {plastic[0]} != {exp_eq}"
                )
            if (
                abs(float(plastic[1]) + 0.5 * exp_eq)
                > J2_ANALYTIC_RTOL * max(exp_eq, 1e-3) + J2_ANALYTIC_ATOL
            ) or (
                abs(float(plastic[2]) + 0.5 * exp_eq)
                > J2_ANALYTIC_RTOL * max(exp_eq, 1e-3) + J2_ANALYTIC_ATOL
            ):
                raise AssertionError(
                    f"{label}: Python lateral plastic strain not incompressible at eps={eps_xx}: {plastic[:3]}"
                )
            if eq > previous_eq + 1e-12:
                plastic_steps += 1
            else:
                elastic_steps += 1
            previous_eq = eq
        if plastic_steps < 3 or elastic_steps < 2:
            raise AssertionError(
                f"{label}: cycle did not exercise loading/unloading/reloading: "
                f"plastic_steps={plastic_steps}, elastic_steps={elastic_steps}"
            )

        strains = [item[1] for item in py_path]
        rust_rows = run_rust_probe(
            probe, j2_probe_payload(E, nu, yield_stress, H, strains)
        )
        if len(rust_rows) != len(py_path):
            raise AssertionError(
                f"{label}: probe returned {len(rust_rows)} rows, expected {len(py_path)}"
            )
        max_stress_rel = 0.0
        max_plastic_abs = 0.0
        max_peeq_abs = 0.0
        for step, (row, item) in enumerate(zip(rust_rows, py_path)):
            if len(row) != 13:
                raise AssertionError(f"{label}: probe row {step} has {len(row)} columns")
            rust_stress = np.array(row[:6], dtype=float)
            rust_plastic = np.array(row[6:12], dtype=float)
            rust_peeq = float(row[12])
            py_stress = item[2]
            py_plastic = item[3]
            py_peeq = float(item[4])
            scale = max(float(np.max(np.abs(py_stress))), 1.0)
            stress_rel = float(np.max(np.abs(rust_stress - py_stress))) / scale
            plastic_abs = float(np.max(np.abs(rust_plastic - py_plastic)))
            peeq_abs = abs(rust_peeq - py_peeq)
            max_stress_rel = max(max_stress_rel, stress_rel)
            max_plastic_abs = max(max_plastic_abs, plastic_abs)
            max_peeq_abs = max(max_peeq_abs, peeq_abs)
            if stress_rel > J2_CYCLIC_STRESS_RTOL:
                raise AssertionError(
                    f"{label} step {step}: stress mismatch rel={stress_rel:.3e}"
                )
            if plastic_abs > J2_CYCLIC_PLASTIC_ATOL:
                raise AssertionError(
                    f"{label} step {step}: plastic strain mismatch abs={plastic_abs:.3e}"
                )
            if peeq_abs > J2_CYCLIC_PLASTIC_ATOL:
                raise AssertionError(
                    f"{label} step {step}: PEEQ mismatch abs={peeq_abs:.3e}"
                )
        print(
            f"[{label}] steps={len(py_path)} plastic_steps={plastic_steps} "
            f"elastic_steps={elastic_steps} max_rel_stress_diff={max_stress_rel:.3e} "
            f"max_abs_plastic_diff={max_plastic_abs:.3e} max_abs_peeq_diff={max_peeq_abs:.3e}"
        )


def run_j2_cli_uniform_oracle(binary: Path, workdir: Path) -> None:
    E, nu, yield_stress, hardening = 210000.0, 0.3, 250.0, 10000.0
    L, H, nx, ny = 2.0, 1.0, 2, 2
    strain_active = np.array([0.012, -0.002, 0.003], dtype=float)
    msh_path = workdir / "j2_uniform.msh"
    write_beam_msh(msh_path, L, H, nx, ny, "q4")
    _, xyz, _, _, _ = parse_msh22(msh_path)
    n_nodes = xyz.shape[0]
    dirichlet = []
    expected_u = np.zeros(2 * n_nodes, dtype=float)
    for node, p in enumerate(xyz):
        ux = strain_active[0] * p[0] + 0.5 * strain_active[2] * p[1]
        uy = strain_active[1] * p[1] + 0.5 * strain_active[2] * p[0]
        expected_u[2 * node] = ux
        expected_u[2 * node + 1] = uy
        boundary = (
            abs(p[0]) < 1e-12
            or abs(p[0] - L) < 1e-12
            or abs(p[1]) < 1e-12
            or abs(p[1] - H) < 1e-12
        )
        if not boundary:
            continue
        dirichlet.append({"node": int(node), "components": [0], "value": float(ux)})
        dirichlet.append({"node": int(node), "components": [1], "value": float(uy)})
    out_json = workdir / "j2_uniform.json"
    out_vtu = workdir / "j2_uniform.vtu"
    case = {
        "mesh_path": msh_path.name,
        "material": {
            "model": "J2Plasticity",
            "youngs_modulus": E,
            "poisson_ratio": nu,
            "kind": "PlaneStrain",
            "yield_stress": yield_stress,
            "hardening_modulus": hardening,
        },
        "dirichlet": dirichlet,
        "nonlinear": {"initial_increment": 0.25, "max_increment": 0.25},
        "output_vtu": out_vtu.name,
        "output_json": out_json.name,
    }
    case_path = workdir / "j2_uniform.json.case"
    case_path.write_text(json.dumps(case, indent=2))
    report = run_cli_case(binary, case_path)

    full_strain = np.array(
        [strain_active[0], strain_active[1], 0.0, strain_active[2], 0.0, 0.0],
        dtype=float,
    )
    stress_3d, _, eq_plastic = j2_update_3d(
        E,
        nu,
        yield_stress,
        hardening,
        full_strain,
        np.zeros(6, dtype=float),
        0.0,
    )
    if eq_plastic <= 0.0:
        raise AssertionError("J2 CLI benchmark strain must exceed yield")
    expected_vm = von_mises_voigt(stress_3d)

    payload = json.loads(out_json.read_text())
    if "nodal_equivalent_plastic_strain" not in payload:
        raise AssertionError("J2 CLI JSON missing nodal_equivalent_plastic_strain")
    u_rust = np.asarray(payload["u_full"], dtype=float)
    if u_rust.shape != expected_u.shape:
        raise AssertionError(f"J2 CLI u_full shape {u_rust.shape} != {expected_u.shape}")
    u_diff = float(np.max(np.abs(u_rust - expected_u)))
    if u_diff > J2_CLI_DISPLACEMENT_ATOL:
        raise AssertionError(f"J2 CLI displacement mismatch: max abs diff {u_diff:.3e}")
    peeq_rust = np.asarray(payload["nodal_equivalent_plastic_strain"], dtype=float)
    if peeq_rust.shape != (n_nodes,):
        raise AssertionError(f"J2 CLI PEEQ shape {peeq_rust.shape} != {(n_nodes,)}")
    peeq_diff = float(np.max(np.abs(peeq_rust - eq_plastic)))
    if peeq_diff > J2_CLI_PEEQ_ATOL + J2_CLI_PEEQ_RTOL * abs(eq_plastic):
        raise AssertionError(f"J2 CLI PEEQ mismatch: max abs diff {peeq_diff:.3e}")
    vm_vtu = parse_vtu_data_array(out_vtu, "NodalVonMises")
    if vm_vtu.shape != (n_nodes,):
        raise AssertionError(f"J2 CLI VTU von Mises shape {vm_vtu.shape}")
    vm_diff = float(np.max(np.abs(vm_vtu - expected_vm)))
    if vm_diff > J2_CLI_VM_ATOL + J2_CLI_VM_RTOL * abs(expected_vm):
        raise AssertionError(
            f"J2 CLI von Mises mismatch: max abs diff {vm_diff:.3e} "
            f"(expected {expected_vm:.6e})"
        )
    peeq_vtu = parse_vtu_data_array(out_vtu, "EquivalentPlasticStrain")
    if peeq_vtu.shape != (n_nodes,) or float(np.max(np.abs(peeq_vtu - eq_plastic))) > (
        J2_CLI_PEEQ_ATOL + J2_CLI_PEEQ_RTOL * abs(eq_plastic)
    ):
        raise AssertionError("J2 CLI VTU EquivalentPlasticStrain mismatch")
    # The uniform benchmark is self-equilibrated: reaction resultants vanish.
    reaction_scale = max(1.0, abs(expected_vm))
    for value in report["reaction_sum"]:
        if abs(float(value)) > J2_CLI_VM_RTOL * reaction_scale + J2_CLI_VM_ATOL:
            raise AssertionError(f"J2 CLI reaction_sum not self-equilibrated: {report['reaction_sum']}")
    if abs(float(report["final_load_factor"]) - 1.0) > 1e-12:
        raise AssertionError(f"J2 CLI final_load_factor={report['final_load_factor']}")
    if int(report["n_cutbacks"]) != 0:
        raise AssertionError(f"J2 CLI unexpected cutbacks: {report['n_cutbacks']}")
    if float(report["relative_residual"]) > 1e-8 + 1e-12:
        raise AssertionError(f"J2 CLI relative_residual={report['relative_residual']}")
    if float(report["equilibrium_rel_error"]) > 1e-8 + 1e-12:
        raise AssertionError(
            f"J2 CLI equilibrium_rel_error={report['equilibrium_rel_error']}"
        )
    load_steps = report["load_steps"]
    factors = [float(step["load_factor"]) for step in load_steps]
    expected_factors = [0.25, 0.5, 0.75, 1.0]
    if int(report["n_load_steps"]) != len(load_steps) or len(factors) != len(expected_factors):
        raise AssertionError(f"J2 CLI load_steps mismatch: {factors}")
    for got, want in zip(factors, expected_factors):
        if abs(got - want) > 1e-12:
            raise AssertionError(f"J2 CLI load factors {factors} != {expected_factors}")
    if "EquivalentPlasticStrain" not in out_vtu.read_text():
        raise AssertionError("J2 CLI VTU missing EquivalentPlasticStrain field")

    print(
        f"[J2-CLI-UNIFORM] nodes={n_nodes} peeq={eq_plastic:.6e} vm={expected_vm:.6e} "
        f"max_abs_u_diff={u_diff:.3e} max_abs_peeq_diff={peeq_diff:.3e} "
        f"max_abs_vm_diff={vm_diff:.3e}"
    )


def run_neo_api_oracle(probe: Path) -> None:
    E, nu = 1000.0, 0.3
    for plane_strain, kind in [
        (True, "PlaneStrain"),
        (False, "ThreeDimensional"),
    ]:
        references = [
            neo_uniaxial_reference(E, nu, traction, plane_strain)
            for traction in (50.0, -50.0)
        ]
        rows = run_rust_probe(
            probe,
            neo_probe_payload(
                E, nu, kind, [ref["F"] for ref in references]
            ),
        )
        if len(rows) != len(references):
            raise AssertionError(
                f"Neo-Hookean API probe returned {len(rows)} rows for {kind}"
            )
        max_pk1_rel = 0.0
        max_cauchy_rel = 0.0
        for row, ref in zip(rows, references):
            if len(row) != 18:
                raise AssertionError(f"Neo-Hookean API probe row has {len(row)} columns")
            rust_pk1 = np.array(row[:9], dtype=float).reshape(3, 3)
            rust_cauchy = np.array(row[9:18], dtype=float).reshape(3, 3)
            py_pk1 = np.asarray(ref["pk1"], dtype=float)
            py_cauchy = np.asarray(ref["cauchy"], dtype=float)
            for name, rust, py in [
                ("P", rust_pk1, py_pk1),
                ("Cauchy", rust_cauchy, py_cauchy),
            ]:
                scale = max(float(np.max(np.abs(py))), 1.0)
                diff = float(np.max(np.abs(rust - py)))
                rel = diff / scale
                if name == "P":
                    max_pk1_rel = max(max_pk1_rel, rel)
                else:
                    max_cauchy_rel = max(max_cauchy_rel, rel)
                if diff > NEO_API_ATOL + NEO_API_RTOL * scale:
                    raise AssertionError(
                        f"Neo-Hookean API {kind} {name} mismatch: abs={diff:.3e} rel={rel:.3e}"
                    )
        print(
            f"[NEO-API-{kind}] cases=2 max_rel_pk1_diff={max_pk1_rel:.3e} "
            f"max_rel_cauchy_diff={max_cauchy_rel:.3e}"
        )


def run_neo_cli_uniaxial_oracle(binary: Path, workdir: Path) -> None:
    E, nu = 1000.0, 0.3
    L, H, nx, ny = 2.0, 1.0, 2, 1
    for traction in (50.0, -50.0):
        tag = "tension" if traction > 0.0 else "compression"
        msh_path = workdir / f"neo_{tag}.msh"
        write_beam_msh(msh_path, L, H, nx, ny, "q4")
        _, xyz, _, _, _ = parse_msh22(msh_path)
        n_nodes = xyz.shape[0]
        if not np.allclose(xyz[0, :2], [0.0, 0.0]):
            raise AssertionError("Neo-Hookean CLI mesh origin is not node 0")
        out_json = workdir / f"neo_{tag}.json"
        out_vtu = workdir / f"neo_{tag}.vtu"
        case = {
            "mesh_path": msh_path.name,
            "material": {
                "model": "NeoHookean",
                "youngs_modulus": E,
                "poisson_ratio": nu,
                "kind": "PlaneStrain",
            },
            "dirichlet": [
                {"group": "left", "components": [0]},
                {"node": 0, "components": [1]},
            ],
            "surface_tractions": [
                {"group": "right", "traction": [traction, 0.0, 0.0]}
            ],
            "nonlinear": {"initial_increment": 0.5, "max_increment": 0.5},
            "output_vtu": out_vtu.name,
            "output_json": out_json.name,
        }
        case_path = workdir / f"neo_{tag}.case.json"
        case_path.write_text(json.dumps(case, indent=2))
        report = run_cli_case(binary, case_path)

        ref = neo_uniaxial_reference(E, nu, traction, plane_strain=True)
        lambda_axial = float(ref["lambda_axial"])
        lambda_lateral = float(ref["lambda_lateral"])
        expected_u = np.zeros(2 * n_nodes, dtype=float)
        for node, p in enumerate(xyz):
            expected_u[2 * node] = (lambda_axial - 1.0) * p[0]
            expected_u[2 * node + 1] = (lambda_lateral - 1.0) * p[1]
        payload = json.loads(out_json.read_text())
        if "nodal_equivalent_plastic_strain" in payload:
            raise AssertionError("Neo-Hookean CLI JSON must omit equivalent plastic strain")
        u_rust = np.asarray(payload["u_full"], dtype=float)
        if u_rust.shape != expected_u.shape:
            raise AssertionError(
                f"Neo-Hookean CLI u_full shape {u_rust.shape} != {expected_u.shape}"
            )
        u_diff = float(np.max(np.abs(u_rust - expected_u)))
        u_scale = max(float(np.max(np.abs(expected_u))), 1e-12)
        u_rel = u_diff / u_scale
        if u_diff > NEO_CLI_DISPLACEMENT_ATOL + NEO_CLI_DISPLACEMENT_RTOL * u_scale:
            raise AssertionError(
                f"Neo-Hookean CLI {tag} displacement mismatch: abs={u_diff:.3e} rel={u_rel:.3e}"
            )
        vm_vtu = parse_vtu_data_array(out_vtu, "NodalVonMises")
        if vm_vtu.shape != (n_nodes,):
            raise AssertionError(f"Neo-Hookean CLI VTU von Mises shape {vm_vtu.shape}")
        expected_vm = float(ref["von_mises"])
        vm_diff = float(np.max(np.abs(vm_vtu - expected_vm)))
        vm_rel = vm_diff / max(abs(expected_vm), 1.0)
        if vm_diff > NEO_CLI_VM_ATOL + NEO_CLI_VM_RTOL * abs(expected_vm):
            raise AssertionError(
                f"Neo-Hookean CLI {tag} von Mises mismatch: abs={vm_diff:.3e} rel={vm_rel:.3e}"
            )
        if "EquivalentPlasticStrain" in out_vtu.read_text():
            raise AssertionError("Neo-Hookean CLI VTU must omit EquivalentPlasticStrain")
        reaction_sum = [float(value) for value in report["reaction_sum"]]
        expected_rx = -traction * H
        reaction_scale = max(abs(expected_rx), 1.0)
        if abs(reaction_sum[0] - expected_rx) > (
            NEO_CLI_REACTION_ATOL + NEO_CLI_REACTION_RTOL * reaction_scale
        ):
            raise AssertionError(
                f"Neo-Hookean CLI {tag} reaction_x mismatch: {reaction_sum[0]} vs {expected_rx}"
            )
        if abs(reaction_sum[1]) > NEO_CLI_REACTION_ATOL + NEO_CLI_REACTION_RTOL * reaction_scale:
            raise AssertionError(
                f"Neo-Hookean CLI {tag} reaction_y not zero: {reaction_sum[1]}"
            )
        if abs(float(report["final_load_factor"]) - 1.0) > 1e-12:
            raise AssertionError(
                f"Neo-Hookean CLI {tag} final_load_factor={report['final_load_factor']}"
            )
        if int(report["n_cutbacks"]) != 0:
            raise AssertionError(
                f"Neo-Hookean CLI {tag} unexpected cutbacks: {report['n_cutbacks']}"
            )
        if float(report["relative_residual"]) > 1e-8 + 1e-12:
            raise AssertionError(
                f"Neo-Hookean CLI {tag} relative_residual={report['relative_residual']}"
            )
        if float(report["equilibrium_rel_error"]) > 1e-8 + 1e-12:
            raise AssertionError(
                f"Neo-Hookean CLI {tag} equilibrium_rel_error={report['equilibrium_rel_error']}"
            )
        load_steps = report["load_steps"]
        if int(report["n_load_steps"]) != len(load_steps) or not load_steps:
            raise AssertionError(f"Neo-Hookean CLI {tag} load_steps malformed: {load_steps}")
        if abs(float(load_steps[-1]["load_factor"]) - 1.0) > 1e-12:
            raise AssertionError(
                f"Neo-Hookean CLI {tag} last load_factor={load_steps[-1]['load_factor']}"
            )
        print(
            f"[NEO-CLI-{tag.upper()}] lambda=({lambda_axial:.6f},{lambda_lateral:.6f}) "
            f"max_rel_u_diff={u_rel:.3e} max_abs_u_diff={u_diff:.3e} "
            f"max_rel_vm_diff={vm_rel:.3e} reaction_sum={reaction_sum}"
        )


# ---------------------------------------------------------------------------
# Phase 3 phase-field fracture cross-oracle
# ---------------------------------------------------------------------------

# Explicit comparison tolerances for the phase-field cross-oracle checks.
PHASE_MATERIAL_RTOL = 1e-10
PHASE_MATERIAL_ATOL = 1e-12
PHASE_CLI_DISPLACEMENT_RTOL = 1e-7
PHASE_CLI_DISPLACEMENT_ATOL = 1e-10
PHASE_CLI_DAMAGE_RTOL = 1e-5
PHASE_CLI_DAMAGE_ATOL = 1e-6
PHASE_CLI_REACTION_RTOL = 1e-6
PHASE_CLI_REACTION_ATOL = 1e-6
PHASE_CLI_MAX_DAMAGE_ATOL = 1e-6
PHASE_CLI_LOAD_FACTOR_ATOL = 1e-12
PHASE_CLI_ANALYTIC_DAMAGE_ATOL = 1e-6

# Mirrors Rust `MECHANICAL_SUBSOLVE_TOLERANCE` in `src/analysis/phase_field.rs`.
PHASE_MECHANICAL_SUBSOLVE_TOLERANCE = 1.0e-12


class PhaseFieldAT2Reference:
    """Independent Python AT2 phase-field material reference.

    Implements the volumetric-deviatoric split, quadratic degradation with
    residual stiffness, and irreversible history field for PlaneStrain and
    ThreeDimensional Voigt strains.
    """

    def __init__(
        self,
        youngs_modulus: float,
        poisson_ratio: float,
        kind: str,
        critical_energy_release_rate: float,
        length_scale: float,
        residual_stiffness: float,
    ) -> None:
        if kind not in ("PlaneStrain", "ThreeDimensional"):
            raise ValueError(f"unsupported phase-field elasticity kind: {kind}")
        self.E = youngs_modulus
        self.nu = poisson_ratio
        self.kind = kind
        self.gc = critical_energy_release_rate
        self.length_scale = length_scale
        self.residual_stiffness = residual_stiffness
        self.mu = youngs_modulus / (2.0 * (1.0 + poisson_ratio))
        self.bulk = youngs_modulus / (3.0 * (1.0 - 2.0 * poisson_ratio))

    @property
    def strain_dim(self) -> int:
        return 3 if self.kind == "PlaneStrain" else 6

    def degradation(self, damage: float) -> float:
        return (1.0 - damage) ** 2 + self.residual_stiffness

    def degradation_derivative(self, damage: float) -> float:
        return -2.0 * (1.0 - damage)

    def update(
        self, strain: np.ndarray, damage: float, history: float = 0.0
    ) -> dict[str, object]:
        strain = np.asarray(strain, dtype=float)
        if strain.shape != (self.strain_dim,):
            raise ValueError(
                f"phase-field strain shape {strain.shape} != {(self.strain_dim,)}"
            )
        if self.kind == "PlaneStrain":
            total = np.zeros(6, dtype=float)
            total[0] = strain[0]
            total[1] = strain[1]
            total[3] = strain[2]
        else:
            total = strain.copy()
        trace = float(total[0] + total[1] + total[2])
        mean = trace / 3.0
        dev_normal = total[:3] - mean
        shear_tensor = 0.5 * total[3:]
        dev_norm_sq = float(
            np.dot(dev_normal, dev_normal) + 2.0 * np.dot(shear_tensor, shear_tensor)
        )
        trace_plus = max(trace, 0.0)
        trace_minus = min(trace, 0.0)
        psi_plus = 0.5 * self.bulk * trace_plus**2 + self.mu * dev_norm_sq
        psi_minus = 0.5 * self.bulk * trace_minus**2
        g = self.degradation(damage)
        degraded_shear = g * self.mu
        volumetric_stress = self.bulk * (g * trace_plus + trace_minus)
        stress_3d = np.zeros(6, dtype=float)
        stress_3d[:3] = volumetric_stress + 2.0 * degraded_shear * dev_normal
        stress_3d[3:] = degraded_shear * total[3:]
        active = [0, 1, 3] if self.kind == "PlaneStrain" else [0, 1, 2, 3, 4, 5]
        return {
            "stress": stress_3d[active],
            "stress_3d": stress_3d,
            "psi_plus": psi_plus,
            "psi_minus": psi_minus,
            "degradation": g,
            "history": max(history, psi_plus),
        }

    def tangent(self, strain: np.ndarray, damage: float) -> np.ndarray:
        strain = np.asarray(strain, dtype=float)
        if self.kind == "PlaneStrain":
            total = np.zeros(6, dtype=float)
            total[0] = strain[0]
            total[1] = strain[1]
            total[3] = strain[2]
        else:
            total = strain.copy()
        trace = float(total[0] + total[1] + total[2])
        g = self.degradation(damage)
        effective_bulk = g * self.bulk if trace > 0.0 else self.bulk
        degraded_shear = g * self.mu
        dev_factor = 2.0 * degraded_shear
        full = np.zeros((6, 6), dtype=float)
        for i in range(3):
            for j in range(3):
                full[i, j] = effective_bulk + dev_factor * (
                    (1.0 if i == j else 0.0) - 1.0 / 3.0
                )
        for k in range(3, 6):
            full[k, k] = degraded_shear
        if self.kind == "PlaneStrain":
            return full[np.ix_([0, 1, 3], [0, 1, 3])]
        return full


def analytic_uniform_phase_field_damage(
    psi_plus: float, gc: float, length_scale: float
) -> float:
    """Uniform free-gradient AT2 phase-field damage driven by history H."""
    gc_over_l = gc / length_scale
    return 2.0 * psi_plus / (2.0 * psi_plus + gc_over_l)


def phase_probe_payload(
    E: float,
    nu: float,
    kind: str,
    gc: float,
    length_scale: float,
    residual_stiffness: float,
    points: list[tuple[np.ndarray, float]],
) -> str:
    lines = [
        "PHASE",
        f"{E:.17g} {nu:.17g} {kind} {gc:.17g} {length_scale:.17g} "
        f"{residual_stiffness:.17g} {len(points)}",
    ]
    for strain, damage in points:
        values = [float(value) for value in np.asarray(strain, dtype=float).reshape(-1)]
        values.append(float(damage))
        lines.append(" ".join(f"{value:.17e}" for value in values))
    return "\n".join(lines) + "\n"


def run_phase_field_material_oracle(probe: Path) -> None:
    E, nu = 1000.0, 0.3
    gc, length_scale, residual = 0.1, 0.1, 1.0e-8
    kappa = E / (3.0 * (1.0 - 2.0 * nu))
    mu = E / (2.0 * (1.0 + nu))
    material_3d = PhaseFieldAT2Reference(
        E, nu, "ThreeDimensional", gc, length_scale, residual
    )
    eps = 1.0e-3

    # Hydrostatic tension: all energy is tensile and degraded.
    damage = 0.4
    g = (1.0 - damage) ** 2 + residual
    tension_strain = np.array([eps, eps, eps, 0.0, 0.0, 0.0])
    tension = material_3d.update(tension_strain, damage)
    expected_psi_plus = 0.5 * kappa * (3.0 * eps) ** 2
    if abs(tension["psi_plus"] - expected_psi_plus) > PHASE_MATERIAL_ATOL + (
        PHASE_MATERIAL_RTOL * abs(expected_psi_plus)
    ):
        raise AssertionError(f"phase hydrostatic tension psi+ mismatch: {tension}")
    if abs(tension["psi_minus"]) > PHASE_MATERIAL_ATOL:
        raise AssertionError(f"phase hydrostatic tension psi- nonzero: {tension}")
    expected_sigma = g * kappa * 3.0 * eps
    for i in range(3):
        value = float(tension["stress_3d"][i])
        if abs(value - expected_sigma) > PHASE_MATERIAL_ATOL + PHASE_MATERIAL_RTOL * abs(
            expected_sigma
        ):
            raise AssertionError(
                f"phase hydrostatic tension stress[{i}]={value} != {expected_sigma}"
            )
    if abs(tension["history"] - expected_psi_plus) > PHASE_MATERIAL_ATOL + (
        PHASE_MATERIAL_RTOL * abs(expected_psi_plus)
    ):
        raise AssertionError(f"phase hydrostatic tension history mismatch: {tension}")

    # Hydrostatic compression: zero tensile driving energy and undegraded stress.
    compression_damage = 0.9
    compression_strain = np.array([-eps, -eps, -eps, 0.0, 0.0, 0.0])
    compression = material_3d.update(compression_strain, compression_damage)
    if abs(compression["psi_plus"]) > PHASE_MATERIAL_ATOL:
        raise AssertionError(
            f"phase compression produced spurious psi+: {compression['psi_plus']}"
        )
    expected_psi_minus = 0.5 * kappa * (3.0 * eps) ** 2
    if abs(compression["psi_minus"] - expected_psi_minus) > PHASE_MATERIAL_ATOL + (
        PHASE_MATERIAL_RTOL * abs(expected_psi_minus)
    ):
        raise AssertionError(f"phase compression psi- mismatch: {compression}")
    expected_compression_sigma = -kappa * 3.0 * eps
    for i in range(3):
        value = float(compression["stress_3d"][i])
        if abs(value - expected_compression_sigma) > PHASE_MATERIAL_ATOL + (
            PHASE_MATERIAL_RTOL * abs(expected_compression_sigma)
        ):
            raise AssertionError(
                f"phase compression stress[{i}]={value} != {expected_compression_sigma}"
            )
    if abs(compression["history"]) > PHASE_MATERIAL_ATOL:
        raise AssertionError(f"phase compression history must stay zero: {compression}")

    # Pure shear: deviatoric energy is tensile and degraded.
    gamma = 0.01
    shear_damage = 0.5
    shear_g = (1.0 - shear_damage) ** 2 + residual
    shear_strain = np.array([0.0, 0.0, 0.0, gamma, 0.0, 0.0])
    shear = material_3d.update(shear_strain, shear_damage)
    expected_shear_psi_plus = 0.5 * mu * gamma * gamma
    expected_shear_stress = shear_g * mu * gamma
    if abs(shear["psi_plus"] - expected_shear_psi_plus) > PHASE_MATERIAL_ATOL + (
        PHASE_MATERIAL_RTOL * abs(expected_shear_psi_plus)
    ):
        raise AssertionError(f"phase shear psi+ mismatch: {shear}")
    if abs(float(shear["stress_3d"][3]) - expected_shear_stress) > PHASE_MATERIAL_ATOL + (
        PHASE_MATERIAL_RTOL * abs(expected_shear_stress)
    ):
        raise AssertionError(f"phase shear stress mismatch: {shear}")

    # Unloading and compression keep the history field and uniform damage
    # non-decreasing (no healing); reloading above the previous peak raises it.
    history = 0.0
    loaded = material_3d.update(
        np.array([0.001, 0.0, 0.0, 0.0, 0.0, 0.0]), 0.0, history
    )
    history = float(loaded["history"])
    first_history = history
    d_loaded = analytic_uniform_phase_field_damage(first_history, gc, length_scale)
    unloaded = material_3d.update(
        np.array([0.0005, 0.0, 0.0, 0.0, 0.0, 0.0]), d_loaded, history
    )
    d_unloaded = analytic_uniform_phase_field_damage(
        float(unloaded["history"]), gc, length_scale
    )
    compressed = material_3d.update(
        np.array([-0.002, -0.002, -0.002, 0.0, 0.0, 0.0]), d_loaded, history
    )
    d_compressed = analytic_uniform_phase_field_damage(
        float(compressed["history"]), gc, length_scale
    )
    reloaded = material_3d.update(
        np.array([0.002, 0.0, 0.0, 0.0, 0.0, 0.0]), d_loaded, history
    )
    d_reloaded = analytic_uniform_phase_field_damage(
        float(reloaded["history"]), gc, length_scale
    )
    if not (0.0 < d_loaded < 1.0):
        raise AssertionError(f"phase unloading benchmark damage out of range: {d_loaded}")
    if float(unloaded["psi_plus"]) >= first_history:
        raise AssertionError("phase unloading did not reduce current psi+")
    if abs(float(unloaded["history"]) - first_history) > PHASE_MATERIAL_ATOL:
        raise AssertionError("phase history decreased during unloading")
    if abs(float(compressed["psi_plus"])) > PHASE_MATERIAL_ATOL:
        raise AssertionError("phase compression after loading produced psi+")
    if abs(float(compressed["history"]) - first_history) > PHASE_MATERIAL_ATOL:
        raise AssertionError("phase history decreased during compression")
    if not (
        abs(d_unloaded - d_loaded) <= 1e-15 and abs(d_compressed - d_loaded) <= 1e-15
    ):
        raise AssertionError(
            "phase-field damage healed during unloading/compression: "
            f"loaded={d_loaded}, unloaded={d_unloaded}, compressed={d_compressed}"
        )
    if not (float(reloaded["psi_plus"]) > first_history):
        raise AssertionError("phase reloading did not exceed previous history peak")
    if not (d_reloaded > d_loaded):
        raise AssertionError("phase-field damage did not grow above previous peak")
    history = float(reloaded["history"])

    # Cross-check public Rust material API on PlaneStrain and 3D material points.
    max_rel_diff = 0.0
    for kind, points in [
        (
            "PlaneStrain",
            [
                (np.array([0.002, -0.0005, 0.0008]), 0.15),
                (np.array([-0.004, -0.003, -0.001]), 0.35),
                (np.array([-0.001, 0.0015, 0.0002]), 0.65),
                (np.array([0.0005, 0.0005, 0.0]), 0.9),
            ],
        ),
        (
            "ThreeDimensional",
            [
                (np.array([0.001, 0.001, -0.002, 0.0005, 0.0, 0.0002]), 0.2),
                (np.array([-0.002, -0.002, -0.002, 0.0, 0.0, 0.0]), 0.8),
                (np.array([0.001, 0.0, 0.0, 0.002, 0.001, -0.001]), 0.45),
            ],
        ),
    ]:
        material = PhaseFieldAT2Reference(E, nu, kind, gc, length_scale, residual)
        rows = run_rust_probe(
            probe, phase_probe_payload(E, nu, kind, gc, length_scale, residual, points)
        )
        if len(rows) != len(points):
            raise AssertionError(
                f"Phase probe returned {len(rows)} rows for {kind}, expected {len(points)}"
            )
        py_history = 0.0
        expected_columns = 10 + material.strain_dim * material.strain_dim
        for step, ((strain, damage), row) in enumerate(zip(points, rows)):
            if len(row) != expected_columns:
                raise AssertionError(
                    f"Phase probe {kind} row {step} has {len(row)} columns, "
                    f"expected {expected_columns}"
                )
            point = material.update(strain, damage, py_history)
            py_history = float(point["history"])
            tangent = material.tangent(strain, damage)
            values = list(np.asarray(point["stress_3d"], dtype=float).reshape(-1)) + [
                float(point["psi_plus"]),
                float(point["psi_minus"]),
                float(point["degradation"]),
                py_history,
            ] + list(np.asarray(tangent, dtype=float).reshape(-1))
            for col, (got, want) in enumerate(zip(row, values)):
                diff = abs(got - want)
                scale = max(abs(want), 1.0)
                rel = diff / scale
                max_rel_diff = max(max_rel_diff, rel)
                if diff > PHASE_MATERIAL_ATOL + PHASE_MATERIAL_RTOL * scale:
                    raise AssertionError(
                        f"Phase API {kind} step {step} col {col} mismatch: "
                        f"rust={got:.17e} python={want:.17e} diff={diff:.3e}"
                    )

    print(
        f"[PHASE-MATERIAL] hydrostatic/shear/unloading invariants ok "
        f"max_rel_api_diff={max_rel_diff:.3e}"
    )


def resolve_phase_group_nodes(
    phys_names: dict[tuple[int, int], str],
    lines2: list[tuple[int, list[int]]],
    name: str,
) -> list[int]:
    name = name.strip()
    if not name:
        raise ValueError("group name must not be empty")
    named = [
        (dim, tag)
        for (dim, tag), group_name in phys_names.items()
        if group_name == name
    ]
    nodes: set[int] = set()
    if named:
        named.sort(key=lambda item: (item[0] != 1, -item[0], item[1]))
        dim, tag = named[0]
        if dim >= 2:
            raise ValueError(f"group '{name}' has dimension {dim} (must be < 2)")
        if dim != 1:
            raise ValueError(f"group '{name}' dimension {dim} is not supported")
        for etag, conn in lines2:
            if etag == tag:
                nodes.update(conn)
    else:
        try:
            tag = int(name)
        except ValueError as exc:
            raise ValueError(f"group '{name}' was not found") from exc
        for etag, conn in lines2:
            if etag == tag:
                nodes.update(conn)
        if not nodes:
            raise ValueError(f"numeric group tag {tag} has no line cells")
    if not nodes:
        raise ValueError(f"group '{name}' has no cells/nodes")
    return sorted(nodes)


def find_phase_boundary_tag(
    phys_names: dict[tuple[int, int], str], name: str
) -> int:
    name = name.strip()
    for (dim, tag), group_name in phys_names.items():
        if dim == 1 and group_name == name:
            return tag
    try:
        return int(name)
    except ValueError as exc:
        raise ValueError(f"boundary physical group '{name}' not found") from exc


class _PhaseLoadStepFailure(Exception):
    def __init__(self, reason: str, relative_residual: float, staggers: int) -> None:
        super().__init__(reason)
        self.reason = reason
        self.relative_residual = relative_residual
        self.staggers = staggers


class PhaseField2DReference:
    """Independent small-strain 2D PlaneStrain Quad4 AT2 staggered solver."""

    def __init__(self, msh_path: Path, case: dict) -> None:
        phys_names, xyz, lines2, quads, tris = parse_msh22(msh_path)
        if tris:
            raise ValueError("phase-field reference expects Q4-only meshes")
        if not quads:
            raise ValueError("phase-field mesh has no Quad4 cells")
        self.phys_names = phys_names
        self.lines2 = lines2
        self.xyz = xyz
        self.n_nodes = int(xyz.shape[0])
        self.dim = 2
        self.n_total = self.dim * self.n_nodes
        material = case["material"]
        fracture = case["fracture"]
        if fracture.get("model", "PhaseFieldAT2") != "PhaseFieldAT2":
            raise ValueError("fracture.model must be PhaseFieldAT2")
        if material.get("kind", "PlaneStrain") != "PlaneStrain":
            raise ValueError("phase-field reference supports PlaneStrain only")
        self.material = PhaseFieldAT2Reference(
            float(material["youngs_modulus"]),
            float(material["poisson_ratio"]),
            "PlaneStrain",
            float(fracture["critical_energy_release_rate"]),
            float(fracture["length_scale"]),
            float(fracture.get("residual_stiffness", 1.0e-8)),
        )
        self.gc_over_l = self.material.gc / self.material.length_scale
        self.gc_l = self.material.gc * self.material.length_scale
        self.damage_tolerance = float(fracture.get("damage_tolerance", 1.0e-6))
        defaults = {
            "initial_increment": 0.1,
            "min_increment": 1.0e-4,
            "max_increment": 0.25,
            "max_iterations": 25,
            "residual_tolerance": 1.0e-8,
            "displacement_tolerance": 1.0e-8,
            "max_steps": 1000,
        }
        defaults.update(case.get("nonlinear") or {})
        self.nl = defaults

        signs = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        g = 1.0 / np.sqrt(3.0)
        self.cells: list[dict[str, object]] = []
        self.n_gp = 0
        for conn in quads:
            coords = xyz[conn, :2]
            gps = []
            for xi in (-g, g):
                for eta in (-g, g):
                    shape = np.array(
                        [0.25 * (1.0 + sx * xi) * (1.0 + sy * eta) for sx, sy in signs]
                    )
                    d_nat = np.array(
                        [
                            [
                                0.25 * sx * (1.0 + sy * eta),
                                0.25 * sy * (1.0 + sx * xi),
                            ]
                            for sx, sy in signs
                        ]
                    )
                    jac = np.array(
                        [
                            [
                                np.dot(d_nat[:, 0], coords[:, 0]),
                                np.dot(d_nat[:, 0], coords[:, 1]),
                            ],
                            [
                                np.dot(d_nat[:, 1], coords[:, 0]),
                                np.dot(d_nat[:, 1], coords[:, 1]),
                            ],
                        ]
                    )
                    det_j = float(np.linalg.det(jac))
                    if not np.isfinite(det_j) or det_j <= 1.0e-14:
                        raise ValueError(f"Non-positive Q4 Jacobian det(J)={det_j}")
                    d_xy = np.linalg.solve(jac, d_nat.T).T
                    b_mat = np.zeros((3, 8), dtype=float)
                    for a in range(4):
                        b_mat[0, 2 * a] = d_xy[a, 0]
                        b_mat[1, 2 * a + 1] = d_xy[a, 1]
                        b_mat[2, 2 * a] = d_xy[a, 1]
                        b_mat[2, 2 * a + 1] = d_xy[a, 0]
                    gps.append(
                        {
                            "shape": shape,
                            "B": b_mat,
                            "grads": d_xy,
                            "fac": det_j,
                            "index": self.n_gp,
                        }
                    )
                    self.n_gp += 1
            dofs = np.array(
                [2 * node + comp for node in conn for comp in range(2)], dtype=int
            )
            self.cells.append({"nodes": np.asarray(conn, dtype=int), "dofs": dofs, "gps": gps})

        self.fixed = np.zeros(self.n_total, dtype=bool)
        self.prescribed = np.zeros(self.n_total, dtype=float)
        for spec in case.get("dirichlet", []):
            has_group = spec.get("group") is not None
            has_node = spec.get("node") is not None
            if has_group == has_node:
                raise ValueError("Dirichlet spec must specify exactly one of group/node")
            if has_node:
                nodes = [int(spec["node"])]
            else:
                nodes = resolve_phase_group_nodes(
                    phys_names, lines2, str(spec["group"])
                )
            value = float(spec.get("value", 0.0))
            for node in nodes:
                for comp in spec["components"]:
                    dof = 2 * int(node) + int(comp)
                    if self.fixed[dof] and abs(self.prescribed[dof] - value) > 1e-12:
                        raise ValueError(f"conflicting Dirichlet values at DOF {dof}")
                    self.fixed[dof] = True
                    self.prescribed[dof] = value
        self.free_dofs = np.where(~self.fixed)[0]
        if self.free_dofs.size == 0:
            raise ValueError("no free mechanical degrees of freedom remain")

        self.damage_fixed = np.zeros(self.n_nodes, dtype=bool)
        self.damage_prescribed = np.zeros(self.n_nodes, dtype=float)
        crack_group = fracture.get("initial_crack_group")
        if crack_group is not None:
            crack_nodes = resolve_phase_group_nodes(
                phys_names, lines2, str(crack_group)
            )
            for node in crack_nodes:
                self.damage_fixed[node] = True
                self.damage_prescribed[node] = 1.0
        else:
            crack_nodes = []
        self.crack_nodes = np.asarray(crack_nodes, dtype=int)
        self.damage_free = np.where(~self.damage_fixed)[0]

        self.f_ext_unit = np.zeros(self.n_total, dtype=float)
        for nf in case.get("nodal_forces", []):
            node = int(nf["node"])
            force = nf["force"]
            for comp in range(2):
                self.f_ext_unit[2 * node + comp] += float(force[comp])
        for traction in case.get("surface_tractions", []):
            tag = find_phase_boundary_tag(phys_names, str(traction["group"]))
            tvec = np.asarray(traction["traction"][:2], dtype=float)
            for etag, conn in lines2:
                if etag != tag:
                    continue
                p0 = xyz[conn[0], :2]
                p1 = xyz[conn[1], :2]
                length = float(np.linalg.norm(p1 - p0))
                if length <= 1.0e-14:
                    raise ValueError("degenerate Line2 traction boundary cell")
                xi_gauss = 1.0 / np.sqrt(3.0)
                for xi in (-xi_gauss, xi_gauss):
                    shape = [0.5 * (1.0 - xi), 0.5 * (1.0 + xi)]
                    d_length = 0.5 * length
                    for a in range(2):
                        for comp in range(2):
                            self.f_ext_unit[2 * conn[a] + comp] += (
                                shape[a] * tvec[comp] * d_length
                            )
        body_force = case.get("body_force") or [0.0, 0.0, 0.0]
        self.domain_vol = 0.0
        for cell in self.cells:
            dofs = cell["dofs"]
            nodes = cell["nodes"]
            for gp in cell["gps"]:
                self.domain_vol += gp["fac"]
                for a, node in enumerate(nodes):
                    for comp in range(2):
                        self.f_ext_unit[2 * node + comp] += (
                            gp["shape"][a] * float(body_force[comp]) * gp["fac"]
                        )
        self.f_ext_free_unit_norm = float(
            np.linalg.norm(self.f_ext_unit[self.free_dofs])
        )

    @staticmethod
    def _max_disp_norm(u: np.ndarray) -> float:
        if u.size == 0:
            return 0.0
        nodal = u.reshape(-1, 2)
        return float(np.max(np.linalg.norm(nodal, axis=1)))

    def _free_residual(self, f_int: np.ndarray, load_factor: float) -> np.ndarray:
        residual = f_int - load_factor * self.f_ext_unit
        return residual[self.free_dofs]

    def _evaluate_mechanical(
        self,
        u: np.ndarray,
        damage: np.ndarray,
        history: np.ndarray,
        need_tangent: bool,
        need_stress: bool,
    ) -> tuple[np.ndarray, np.ndarray | None, np.ndarray, np.ndarray | None]:
        f_int = np.zeros(self.n_total, dtype=float)
        psi_plus = np.zeros(self.n_gp, dtype=float)
        gp_stress = np.zeros((self.n_gp, 6), dtype=float) if need_stress else None
        k_full = np.zeros((self.n_total, self.n_total), dtype=float) if need_tangent else None
        for cell in self.cells:
            nodes = cell["nodes"]
            dofs = cell["dofs"]
            u_elem = u[dofs]
            for gp in cell["gps"]:
                gp_index = gp["index"]
                strain = gp["B"] @ u_elem
                damage_gp = 0.0
                for a, node in enumerate(nodes):
                    damage_gp += gp["shape"][a] * damage[node]
                damage_gp = min(1.0, max(0.0, float(damage_gp)))
                point = self.material.update(strain, damage_gp, float(history[gp_index]))
                psi_plus[gp_index] = float(point["psi_plus"])
                if need_stress and gp_stress is not None:
                    gp_stress[gp_index] = point["stress_3d"]
                f_int[dofs] += gp["fac"] * (gp["B"].T @ point["stress"])
                if need_tangent and k_full is not None:
                    tangent = self.material.tangent(strain, damage_gp)
                    ke = gp["fac"] * (gp["B"].T @ tangent @ gp["B"])
                    k_full[np.ix_(dofs, dofs)] += ke
        return f_int, k_full, psi_plus, gp_stress

    def _solve_mechanical(
        self,
        u_start: np.ndarray,
        damage: np.ndarray,
        history: np.ndarray,
        load_factor: float,
    ) -> tuple[np.ndarray, float, np.ndarray]:
        u = u_start.copy()
        nl = self.nl
        rtol = min(
            float(nl["residual_tolerance"]),
            PHASE_MECHANICAL_SUBSOLVE_TOLERANCE,
        )
        f_int, _, psi_plus, _ = self._evaluate_mechanical(
            u, damage, history, False, False
        )
        initial_residual = self._free_residual(f_int, load_factor)
        r0_norm = float(np.linalg.norm(initial_residual))
        f_ext_norm = load_factor * self.f_ext_free_unit_norm
        elastic_force_scale = (
            self.material.E * self._max_disp_norm(u) * np.sqrt(self.domain_vol)
        )
        internal_force_norm = float(np.linalg.norm(f_int))
        roundoff_force_scale = (
            elastic_force_scale
            if internal_force_norm <= 1.0e-12 * elastic_force_scale
            else 0.0
        )
        denominator = max(
            f_ext_norm,
            r0_norm,
            internal_force_norm,
            roundoff_force_scale,
            1.0e-30,
        )
        relative_residual = r0_norm / denominator
        if not np.isfinite(relative_residual):
            raise RuntimeError("initial mechanical relative residual is non-finite")
        iterations = 0
        while relative_residual > rtol:
            if iterations >= 25:
                raise RuntimeError(
                    "mechanical sub-solve did not converge within 25 iterations"
                )
            iterations += 1
            f_int_t, k_full, psi_t, _ = self._evaluate_mechanical(
                u, damage, history, True, False
            )
            residual = self._free_residual(f_int_t, load_factor)
            relative_residual = float(np.linalg.norm(residual)) / denominator
            if not np.isfinite(relative_residual):
                raise RuntimeError("mechanical relative residual is non-finite")
            if relative_residual <= rtol:
                f_int, psi_plus = f_int_t, psi_t
                break
            assert k_full is not None
            k_free = k_full[np.ix_(self.free_dofs, self.free_dofs)]
            try:
                delta = np.linalg.solve(k_free, -residual)
            except np.linalg.LinAlgError as exc:
                raise RuntimeError("reduced mechanical tangent solve failed") from exc
            if not np.all(np.isfinite(delta)):
                raise RuntimeError("mechanical increment contains non-finite values")
            u[self.free_dofs] += delta
            f_int, _, psi_plus, _ = self._evaluate_mechanical(
                u, damage, history, False, False
            )
            updated_residual = self._free_residual(f_int, load_factor)
            relative_residual = float(np.linalg.norm(updated_residual)) / denominator
            if not np.isfinite(relative_residual):
                raise RuntimeError("mechanical relative residual is non-finite")
        return u, relative_residual, psi_plus

    def _solve_phase_field(self, history: np.ndarray) -> np.ndarray:
        damage = self.damage_prescribed.copy()
        if self.damage_free.size == 0:
            return damage
        k_full = np.zeros((self.n_nodes, self.n_nodes), dtype=float)
        rhs = np.zeros(self.n_nodes, dtype=float)
        for cell in self.cells:
            nodes = cell["nodes"]
            for gp in cell["gps"]:
                history_gp = float(history[gp["index"]])
                reaction = 2.0 * history_gp + self.gc_over_l
                shape = gp["shape"]
                grads = gp["grads"]
                fac = gp["fac"]
                k_local = fac * (
                    reaction * np.outer(shape, shape) + self.gc_l * (grads @ grads.T)
                )
                k_full[np.ix_(nodes, nodes)] += k_local
                rhs[nodes] += fac * (2.0 * history_gp * shape)
        free = self.damage_free
        fixed = np.where(self.damage_fixed)[0]
        k_ff = k_full[np.ix_(free, free)]
        rhs_free = rhs[free] - k_full[np.ix_(free, fixed)] @ damage[fixed]
        try:
            damage_free = np.linalg.solve(k_ff, rhs_free)
        except np.linalg.LinAlgError as exc:
            raise RuntimeError("phase-field sub-solve failed") from exc
        damage[free] = np.clip(damage_free, 0.0, 1.0)
        return damage

    def _apply_prescribed(self, u: np.ndarray, load_factor: float) -> None:
        u[self.fixed] = load_factor * self.prescribed[self.fixed]

    def _solve_load_step(
        self,
        u_prev: np.ndarray,
        damage_prev: np.ndarray,
        history_prev: np.ndarray,
        load_factor: float,
    ) -> dict[str, object]:
        u = u_prev.copy()
        self._apply_prescribed(u, load_factor)
        damage = damage_prev.copy()
        history = history_prev.copy()
        max_iterations = int(self.nl["max_iterations"])
        rtol = float(self.nl["residual_tolerance"])
        dtol = float(self.nl["displacement_tolerance"])
        staggers = 0
        last_relative_residual = 0.0
        while True:
            if staggers >= max_iterations:
                raise _PhaseLoadStepFailure(
                    f"staggered alternate minimization did not converge within max_iterations = {max_iterations}",
                    last_relative_residual,
                    staggers,
                )
            staggers += 1
            try:
                mech_u, mech_rel, psi_plus = self._solve_mechanical(
                    u, damage, history, load_factor
                )
            except RuntimeError as exc:
                raise _PhaseLoadStepFailure(
                    f"mechanical sub-solve failed: {exc}",
                    last_relative_residual,
                    staggers,
                ) from exc
            displacement_increment_norm = float(
                np.linalg.norm((mech_u - u)[self.free_dofs])
            )
            u = mech_u
            last_relative_residual = mech_rel
            history = np.maximum(history, psi_plus)
            try:
                new_damage = self._solve_phase_field(history)
            except RuntimeError as exc:
                raise _PhaseLoadStepFailure(
                    f"phase-field sub-solve failed: {exc}",
                    last_relative_residual,
                    staggers,
                ) from exc
            max_damage_change = float(np.max(np.abs(damage - new_damage)))
            if not np.isfinite(max_damage_change):
                raise _PhaseLoadStepFailure(
                    "damage change is non-finite",
                    last_relative_residual,
                    staggers,
                )
            damage = new_damage
            converged = (
                last_relative_residual <= rtol
                and displacement_increment_norm <= dtol
                and max_damage_change <= self.damage_tolerance
            )
            if converged:
                try:
                    polish_u, polish_rel, polish_psi = self._solve_mechanical(
                        u, damage, history, load_factor
                    )
                except RuntimeError as exc:
                    raise _PhaseLoadStepFailure(
                        f"mechanical polish failed: {exc}",
                        last_relative_residual,
                        staggers,
                    ) from exc
                u = polish_u
                last_relative_residual = polish_rel
                history = np.maximum(history, polish_psi)
                summary = {
                    "load_factor": load_factor,
                    "staggers": staggers,
                    "max_damage": float(np.max(damage)),
                    "relative_residual": last_relative_residual,
                    "displacement_increment_norm": displacement_increment_norm,
                    "max_displacement_norm": self._max_disp_norm(u),
                }
                return {
                    "u_full": u,
                    "damage": damage,
                    "history": history,
                    "summary": summary,
                }

    def solve(self) -> dict[str, object]:
        nl = self.nl
        u_full = np.zeros(self.n_total, dtype=float)
        damage = self.damage_prescribed.copy()
        history = np.zeros(self.n_gp, dtype=float)
        load_steps: list[dict[str, object]] = []
        n_staggers = 0
        n_cutbacks = 0
        load_factor = 0.0
        increment = min(float(nl["initial_increment"]), 1.0)
        max_steps = int(nl["max_steps"])
        max_iterations = int(nl["max_iterations"])
        attempts = 0
        step_had_cutback = False
        last_relative_residual = 0.0
        while True:
            if load_factor >= 1.0 - 1.0e-12:
                break
            target = min(load_factor + increment, 1.0)
            if 1.0 - target <= 1.0e-12:
                target = 1.0
            if attempts >= max_steps:
                raise RuntimeError(
                    f"maximum number of load steps (max_steps = {max_steps}) reached before load factor {target:.6}"
                )
            attempts += 1
            try:
                outcome = self._solve_load_step(
                    u_full, damage, history, target
                )
            except _PhaseLoadStepFailure as failure:
                n_staggers += failure.staggers
                last_relative_residual = failure.relative_residual
                n_cutbacks += 1
                step_had_cutback = True
                reduced = increment * 0.5
                if reduced < float(nl["min_increment"]):
                    raise RuntimeError(
                        f"load step failed at load factor {target:.6}: "
                        f"{failure.reason}; increment reduced to {reduced:.3e}, "
                        f"below min_increment {float(nl['min_increment']):.3e}"
                    ) from failure
                increment = reduced
                continue
            summary = outcome["summary"]
            staggers = int(summary["staggers"])
            n_staggers += staggers
            last_relative_residual = float(summary["relative_residual"])
            u_full = outcome["u_full"]
            damage = outcome["damage"]
            history = outcome["history"]
            load_factor = target
            load_steps.append(summary)
            if not step_had_cutback and staggers <= max_iterations // 2:
                increment = min(increment * 2.0, float(nl["max_increment"]))
            step_had_cutback = False

        f_int, _, _, gp_stress = self._evaluate_mechanical(
            u_full, damage, history, False, True
        )
        reaction_forces = np.zeros(self.n_total, dtype=float)
        reaction_forces[self.fixed] = (
            f_int[self.fixed] - self.f_ext_unit[self.fixed]
        )
        reaction_sum = np.array(
            [
                float(np.sum(reaction_forces[0::2])),
                float(np.sum(reaction_forces[1::2])),
                0.0,
            ]
        )
        f_ext_total = np.array(
            [
                float(np.sum(self.f_ext_unit[0::2])),
                float(np.sum(self.f_ext_unit[1::2])),
                0.0,
            ]
        )
        max_damage = float(np.max(damage))
        return {
            "u_full": u_full,
            "nodal_damage": damage,
            "reaction_forces": reaction_forces,
            "reaction_sum": reaction_sum,
            "f_ext_total": f_ext_total,
            "load_steps": load_steps,
            "n_load_steps": len(load_steps),
            "n_staggers": n_staggers,
            "n_cutbacks": n_cutbacks,
            "final_load_factor": (
                float(load_steps[-1]["load_factor"]) if load_steps else 1.0
            ),
            "max_damage": max_damage,
            "n_free_dof": int(self.free_dofs.size),
            "relative_residual": last_relative_residual,
            "crack_nodes": self.crack_nodes,
        }


def solve_phase_field_python(msh_path: Path, case: dict) -> dict[str, object]:
    return PhaseField2DReference(msh_path, case).solve()


def assert_phase_field_match(
    label: str,
    report: dict[str, object],
    payload: dict[str, object],
    py_result: dict[str, object],
    vtu_damage: np.ndarray,
    crack_nodes: np.ndarray,
) -> dict[str, float]:
    u_rust = np.asarray(payload["u_full"], dtype=float)
    u_py = np.asarray(py_result["u_full"], dtype=float)
    if u_rust.shape != u_py.shape:
        raise AssertionError(f"{label}: u_full shape {u_rust.shape} != {u_py.shape}")
    u_scale = max(float(np.max(np.abs(u_py))) if u_py.size else 0.0, 1.0)
    u_abs = float(np.max(np.abs(u_rust - u_py))) if u_py.size else 0.0
    if u_abs > PHASE_CLI_DISPLACEMENT_ATOL + PHASE_CLI_DISPLACEMENT_RTOL * u_scale:
        raise AssertionError(
            f"{label}: u_full mismatch max_abs={u_abs:.3e} scale={u_scale:.3e}"
        )

    d_rust = np.asarray(payload["nodal_damage"], dtype=float)
    d_py = np.asarray(py_result["nodal_damage"], dtype=float)
    if d_rust.shape != d_py.shape:
        raise AssertionError(
            f"{label}: nodal_damage shape {d_rust.shape} != {d_py.shape}"
        )
    d_scale = max(float(np.max(np.abs(d_py))), 1.0)
    d_abs = float(np.max(np.abs(d_rust - d_py)))
    if d_abs > PHASE_CLI_DAMAGE_ATOL + PHASE_CLI_DAMAGE_RTOL * d_scale:
        raise AssertionError(
            f"{label}: nodal_damage mismatch max_abs={d_abs:.3e} "
            f"rust_max={float(np.max(d_rust)):.6e} "
            f"python_max={float(np.max(d_py)):.6e}"
        )
    if np.any(d_rust < -1e-12) or np.any(d_rust > 1.0 + 1e-12):
        raise AssertionError(f"{label}: Rust nodal_damage outside [0, 1]")
    vtu_damage = np.asarray(vtu_damage, dtype=float)
    if vtu_damage.shape != d_rust.shape:
        raise AssertionError(
            f"{label}: VTU Damage shape {vtu_damage.shape} != {d_rust.shape}"
        )
    vtu_abs = float(np.max(np.abs(vtu_damage - d_rust)))
    if vtu_abs > PHASE_CLI_DAMAGE_ATOL:
        raise AssertionError(
            f"{label}: VTU Damage differs from JSON nodal_damage by {vtu_abs:.3e}"
        )
    for node in np.asarray(crack_nodes, dtype=int):
        if abs(float(d_rust[node]) - 1.0) > 1.0e-12:
            raise AssertionError(
                f"{label}: Rust crack node {int(node)} damage={d_rust[node]} != 1"
            )
        if abs(float(d_py[node]) - 1.0) > 1.0e-12:
            raise AssertionError(
                f"{label}: Python crack node {int(node)} damage={d_py[node]} != 1"
            )

    r_rust = np.asarray(payload["reaction_sum"], dtype=float)
    r_report = np.asarray(report["reaction_sum"], dtype=float)
    r_py = np.asarray(py_result["reaction_sum"], dtype=float)
    r_scale = max(float(np.max(np.abs(r_py))), 1.0)
    if r_rust.shape != (3,) or r_report.shape != (3,) or r_py.shape != (3,):
        raise AssertionError(f"{label}: reaction_sum must have 3 components")
    report_r_abs = float(np.max(np.abs(r_report - r_rust)))
    if (
        report_r_abs
        > PHASE_CLI_REACTION_ATOL + PHASE_CLI_REACTION_RTOL * r_scale
    ):
        raise AssertionError(
            f"{label}: stdout reaction_sum differs from JSON by {report_r_abs:.3e}"
        )
    r_abs = float(np.max(np.abs(r_rust - r_py)))
    if r_abs > PHASE_CLI_REACTION_ATOL + PHASE_CLI_REACTION_RTOL * r_scale:
        raise AssertionError(
            f"{label}: reaction_sum mismatch max_abs={r_abs:.3e} "
            f"rust={r_rust.tolist()} python={r_py.tolist()}"
        )

    max_d_rust = float(report["max_damage"])
    max_d_py = float(py_result["max_damage"])
    if abs(max_d_rust - max_d_py) > max(
        PHASE_CLI_MAX_DAMAGE_ATOL,
        PHASE_CLI_DAMAGE_RTOL * max(abs(max_d_py), 1.0),
    ):
        raise AssertionError(
            f"{label}: max_damage mismatch rust={max_d_rust:.9e} "
            f"python={max_d_py:.9e}"
        )
    nodal_max = float(np.max(d_rust))
    if abs(max_d_rust - nodal_max) > max(
        PHASE_CLI_MAX_DAMAGE_ATOL,
        PHASE_CLI_DAMAGE_RTOL * max(abs(nodal_max), 1.0),
    ):
        raise AssertionError(
            f"{label}: report max_damage={max_d_rust:.9e} != max(nodal_damage)={nodal_max:.9e}"
        )

    steps = report["load_steps"]
    py_steps = py_result["load_steps"]
    if int(report["n_load_steps"]) != len(steps) or len(steps) != len(py_steps):
        raise AssertionError(
            f"{label}: load step count mismatch rust_report={report['n_load_steps']} "
            f"rust_steps={len(steps)} python_steps={len(py_steps)}"
        )
    if int(report["n_cutbacks"]) != int(py_result["n_cutbacks"]):
        raise AssertionError(
            f"{label}: n_cutbacks mismatch rust={report['n_cutbacks']} "
            f"python={py_result['n_cutbacks']}"
        )
    if abs(float(report["final_load_factor"]) - float(py_result["final_load_factor"])) > (
        PHASE_CLI_LOAD_FACTOR_ATOL
    ):
        raise AssertionError(
            f"{label}: final_load_factor mismatch rust={report['final_load_factor']} "
            f"python={py_result['final_load_factor']}"
        )
    total_staggers = 0
    max_step_damage_diff = 0.0
    for idx, (rust_step, py_step) in enumerate(zip(steps, py_steps)):
        factor_diff = abs(
            float(rust_step["load_factor"]) - float(py_step["load_factor"])
        )
        if factor_diff > PHASE_CLI_LOAD_FACTOR_ATOL:
            raise AssertionError(
                f"{label}: load_damage/load factor step {idx} mismatch "
                f"rust={rust_step['load_factor']} python={py_step['load_factor']}"
            )
        step_damage_diff = abs(
            float(rust_step["max_damage"]) - float(py_step["max_damage"])
        )
        max_step_damage_diff = max(max_step_damage_diff, step_damage_diff)
        step_damage_scale = max(abs(float(py_step["max_damage"])), 1.0)
        if step_damage_diff > PHASE_CLI_MAX_DAMAGE_ATOL + (
            PHASE_CLI_DAMAGE_RTOL * step_damage_scale
        ):
            raise AssertionError(
                f"{label}: step {idx} max_damage mismatch rust={rust_step['max_damage']} "
                f"python={py_step['max_damage']}"
            )
        total_staggers += int(rust_step["staggers"])
    if int(report["n_staggers"]) != total_staggers:
        raise AssertionError(
            f"{label}: n_staggers={report['n_staggers']} != sum(step staggers)={total_staggers}"
        )
    if int(report["n_staggers"]) != int(py_result["n_staggers"]):
        raise AssertionError(
            f"{label}: n_staggers mismatch rust={report['n_staggers']} "
            f"python={py_result['n_staggers']}"
        )
    if steps and abs(float(steps[-1]["max_damage"]) - max_d_rust) > max(
        PHASE_CLI_MAX_DAMAGE_ATOL,
        PHASE_CLI_DAMAGE_RTOL * max(abs(max_d_rust), 1.0),
    ):
        raise AssertionError(
            f"{label}: last step max_damage={steps[-1]['max_damage']} "
            f"!= final max_damage={max_d_rust}"
        )
    if int(payload["n_free_dof"]) != int(py_result["n_free_dof"]) or int(
        report["n_free_dof"]
    ) != int(py_result["n_free_dof"]):
        raise AssertionError(
            f"{label}: n_free_dof mismatch rust_json={payload['n_free_dof']} "
            f"rust_report={report['n_free_dof']} python={py_result['n_free_dof']}"
        )
    return {
        "u_abs": u_abs,
        "damage_abs": d_abs,
        "reaction_abs": r_abs,
        "max_step_damage_diff": max_step_damage_diff,
        "vtu_damage_abs": vtu_abs,
    }


def run_phase_field_cli_notch_oracle(binary: Path, workdir: Path) -> None:
    E, nu = 1000.0, 0.3
    gc, length_scale, residual = 0.1, 0.1, 1.0e-8
    L, H, nx, ny, notch_cells = 2.0, 1.0, 10, 6, 3
    msh_path = workdir / "notched_plate.msh"
    write_notched_plate_msh(msh_path, L, H, nx, ny, notch_cells)
    _, xyz, _, _, _ = parse_msh22(msh_path)
    top_right = np.array([L, H])
    nodal_node = int(np.argmin(np.sum((xyz[:, :2] - top_right) ** 2, axis=1)))
    traction_y = 4.0
    nodal_force = [-0.2, -0.4, 0.0]
    body_force = [0.0, 0.1, 0.0]
    case = {
        "mesh_path": msh_path.name,
        "material": {
            "youngs_modulus": E,
            "poisson_ratio": nu,
            "kind": "PlaneStrain",
        },
        "fracture": {
            "model": "PhaseFieldAT2",
            "critical_energy_release_rate": gc,
            "length_scale": length_scale,
            "residual_stiffness": residual,
            "initial_crack_group": "notch",
            "damage_tolerance": 1.0e-6,
        },
        "dirichlet": [{"group": "bottom", "components": [0, 1]}],
        "surface_tractions": [
            {"group": "top", "traction": [0.0, traction_y, 0.0]}
        ],
        "nodal_forces": [
            {"node": nodal_node, "force": nodal_force}
        ],
        "body_force": body_force,
        "nonlinear": {
            "initial_increment": 0.25,
            "min_increment": 1.0e-4,
            "max_increment": 0.25,
            "max_iterations": 100,
            "residual_tolerance": 1.0e-8,
            "displacement_tolerance": 1.0e-8,
            "max_steps": 1000,
        },
        "output_vtu": "notch_result.vtu",
        "output_json": "notch_result.json",
    }
    case_path = workdir / "notch_case.json"
    case_path.write_text(json.dumps(case, indent=2))
    report = run_cli_case(binary, case_path)
    payload = json.loads((workdir / "notch_result.json").read_text())
    vtu_damage = parse_vtu_data_array(workdir / "notch_result.vtu", "Damage")
    py_result = solve_phase_field_python(msh_path, case)
    stats = assert_phase_field_match(
        "PHASE-CLI-NOTCH",
        report,
        payload,
        py_result,
        vtu_damage,
        np.asarray(py_result["crack_nodes"], dtype=int),
    )

    factors = [float(step["load_factor"]) for step in py_result["load_steps"]]
    expected_factors = [0.25, 0.5, 0.75, 1.0]
    if len(factors) != len(expected_factors):
        raise AssertionError(f"PHASE-CLI-NOTCH load factors {factors}")
    for got, want in zip(factors, expected_factors):
        if abs(got - want) > PHASE_CLI_LOAD_FACTOR_ATOL:
            raise AssertionError(f"PHASE-CLI-NOTCH load factors {factors}")

    damage_py = np.asarray(py_result["nodal_damage"], dtype=float)
    crack_nodes = np.asarray(py_result["crack_nodes"], dtype=int)
    free_damage_mask = np.ones(damage_py.shape, dtype=bool)
    free_damage_mask[crack_nodes] = False
    free_damage = damage_py[free_damage_mask]
    max_damage = float(np.max(free_damage))
    min_damage = float(np.min(free_damage))
    if not (0.05 < max_damage < 0.9):
        raise AssertionError(
            f"PHASE-CLI-NOTCH benchmark free-node damage not in a nontrivial range: "
            f"min_free={min_damage:.6e} max_free={max_damage:.6e}"
        )
    if max_damage - min_damage < 1.0e-3:
        raise AssertionError(
            f"PHASE-CLI-NOTCH damage field is spatially uniform: "
            f"min_free={min_damage:.6e} max_free={max_damage:.6e}"
        )
    if crack_nodes.size == 0:
        raise AssertionError("PHASE-CLI-NOTCH initial crack group resolved no nodes")
    for node in crack_nodes:
        if abs(float(py_result["nodal_damage"][node]) - 1.0) > 1.0e-12:
            raise AssertionError(
                f"PHASE-CLI-NOTCH crack node {int(node)} not fixed at d=1"
            )

    # Global equilibrium: support reactions balance all applied dead loads.
    f_ext = np.asarray(py_result["f_ext_total"], dtype=float)
    reaction_sum = np.asarray(py_result["reaction_sum"], dtype=float)
    imbalance = float(np.max(np.abs(reaction_sum + f_ext)))
    force_scale = max(float(np.max(np.abs(f_ext))), 1.0)
    if imbalance > PHASE_CLI_REACTION_ATOL + PHASE_CLI_REACTION_RTOL * force_scale:
        raise AssertionError(
            f"PHASE-CLI-NOTCH reaction equilibrium imbalance {imbalance:.3e} "
            f"reaction_sum={reaction_sum.tolist()} f_ext={f_ext.tolist()}"
        )

    print(
        f"[PHASE-CLI-NOTCH] nodes={len(xyz)} n_load_steps={report['n_load_steps']} "
        f"n_staggers={report['n_staggers']} max_free_damage={max_damage:.6e} "
        f"u_abs_diff={stats['u_abs']:.3e} damage_abs_diff={stats['damage_abs']:.3e} "
        f"reaction_abs_diff={stats['reaction_abs']:.3e} "
        f"step_damage_diff={stats['max_step_damage_diff']:.3e} "
        f"reaction_sum={reaction_sum.tolist()}"
    )


def run_phase_field_cli_compression_oracle(binary: Path, workdir: Path) -> None:
    E, nu = 1000.0, 0.3
    gc, length_scale, residual = 0.1, 0.1, 1.0e-8
    L, H, nx, ny = 2.0, 1.0, 2, 2
    strain = np.array([-0.01, -0.01, 0.0], dtype=float)
    msh_path = workdir / "compression_plate.msh"
    write_beam_msh(msh_path, L, H, nx, ny, "q4")
    _, xyz, _, _, _ = parse_msh22(msh_path)
    dirichlet = []
    for node, point in enumerate(xyz):
        on_boundary = (
            abs(point[0]) < 1e-12
            or abs(point[0] - L) < 1e-12
            or abs(point[1]) < 1e-12
            or abs(point[1] - H) < 1e-12
        )
        if not on_boundary:
            continue
        ux = strain[0] * point[0] + 0.5 * strain[2] * point[1]
        uy = strain[1] * point[1] + 0.5 * strain[2] * point[0]
        dirichlet.append(
            {"node": int(node), "components": [0], "value": float(ux)}
        )
        dirichlet.append(
            {"node": int(node), "components": [1], "value": float(uy)}
        )
    case = {
        "mesh_path": msh_path.name,
        "material": {
            "youngs_modulus": E,
            "poisson_ratio": nu,
            "kind": "PlaneStrain",
        },
        "fracture": {
            "model": "PhaseFieldAT2",
            "critical_energy_release_rate": gc,
            "length_scale": length_scale,
            "residual_stiffness": residual,
            "damage_tolerance": 1.0e-6,
        },
        "dirichlet": dirichlet,
        "nonlinear": {
            "initial_increment": 0.25,
            "min_increment": 1.0e-4,
            "max_increment": 0.25,
            "max_iterations": 100,
            "residual_tolerance": 1.0e-8,
            "displacement_tolerance": 1.0e-8,
            "max_steps": 1000,
        },
        "output_vtu": "compression_result.vtu",
        "output_json": "compression_result.json",
    }
    case_path = workdir / "compression_case.json"
    case_path.write_text(json.dumps(case, indent=2))
    report = run_cli_case(binary, case_path)
    payload = json.loads((workdir / "compression_result.json").read_text())
    vtu_damage = parse_vtu_data_array(workdir / "compression_result.vtu", "Damage")
    py_result = solve_phase_field_python(msh_path, case)
    stats = assert_phase_field_match(
        "PHASE-CLI-COMPRESSION",
        report,
        payload,
        py_result,
        vtu_damage,
        np.asarray(py_result["crack_nodes"], dtype=int),
    )

    material = PhaseFieldAT2Reference(
        E, nu, "PlaneStrain", gc, length_scale, residual
    )
    point = material.update(strain, 0.0)
    psi_plus = float(point["psi_plus"])
    psi_minus = float(point["psi_minus"])
    trace = float(strain[0] + strain[1])
    mean = trace / 3.0
    dev = np.array(
        [strain[0] - mean, strain[1] - mean, -mean, 0.5 * strain[2]]
    )
    dev_norm_sq = float(
        dev[0] ** 2 + dev[1] ** 2 + dev[2] ** 2 + 2.0 * dev[3] ** 2
    )
    expected_psi_plus = material.mu * dev_norm_sq
    if abs(psi_plus - expected_psi_plus) > PHASE_MATERIAL_ATOL + (
        PHASE_MATERIAL_RTOL * abs(expected_psi_plus)
    ):
        raise AssertionError(
            f"PHASE-CLI-COMPRESSION psi+={psi_plus} != deviatoric {expected_psi_plus}"
        )
    if not (psi_minus > 0.0):
        raise AssertionError(
            f"PHASE-CLI-COMPRESSION expected compressive volumetric energy, got {psi_minus}"
        )
    expected_damage = analytic_uniform_phase_field_damage(
        psi_plus, gc, length_scale
    )
    naive_damage = analytic_uniform_phase_field_damage(
        psi_plus + psi_minus, gc, length_scale
    )
    if not (expected_damage < 0.1 and naive_damage > 0.2):
        raise AssertionError(
            "PHASE-CLI-COMPRESSION compression split not discriminating: "
            f"split={expected_damage}, naive={naive_damage}"
        )
    damage_py = np.asarray(py_result["nodal_damage"], dtype=float)
    for node, value in enumerate(damage_py):
        if abs(float(value) - expected_damage) > PHASE_CLI_ANALYTIC_DAMAGE_ATOL + (
            PHASE_CLI_DAMAGE_RTOL * expected_damage
        ):
            raise AssertionError(
                f"PHASE-CLI-COMPRESSION node {node} damage={value:.9e} "
                f"!= analytic {expected_damage:.9e}"
            )
    u_py = np.asarray(py_result["u_full"], dtype=float)
    for node, point_xy in enumerate(xyz):
        ux = strain[0] * point_xy[0] + 0.5 * strain[2] * point_xy[1]
        uy = strain[1] * point_xy[1] + 0.5 * strain[2] * point_xy[0]
        if abs(u_py[2 * node] - ux) > PHASE_CLI_DISPLACEMENT_ATOL + (
            PHASE_CLI_DISPLACEMENT_RTOL * max(abs(ux), 1.0)
        ) or abs(u_py[2 * node + 1] - uy) > PHASE_CLI_DISPLACEMENT_ATOL + (
            PHASE_CLI_DISPLACEMENT_RTOL * max(abs(uy), 1.0)
        ):
            raise AssertionError(
                f"PHASE-CLI-COMPRESSION node {node} displacement "
                f"({u_py[2 * node]},{u_py[2 * node + 1]}) != ({ux},{uy})"
            )
    reaction_sum = np.asarray(py_result["reaction_sum"], dtype=float)
    reaction_forces = np.asarray(py_result["reaction_forces"], dtype=float)
    reaction_scale = max(float(np.max(np.abs(reaction_forces))), 1.0)
    if float(np.max(np.abs(reaction_sum))) > (
        PHASE_CLI_REACTION_ATOL + PHASE_CLI_REACTION_RTOL * reaction_scale
    ):
        raise AssertionError(
            f"PHASE-CLI-COMPRESSION reaction_sum not self-equilibrated: "
            f"{reaction_sum.tolist()}"
        )

    factors = [float(step["load_factor"]) for step in py_result["load_steps"]]
    expected_factors = [0.25, 0.5, 0.75, 1.0]
    if len(factors) != len(expected_factors):
        raise AssertionError(f"PHASE-CLI-COMPRESSION load factors {factors}")
    for got, want in zip(factors, expected_factors):
        if abs(got - want) > PHASE_CLI_LOAD_FACTOR_ATOL:
            raise AssertionError(f"PHASE-CLI-COMPRESSION load factors {factors}")

    print(
        f"[PHASE-CLI-COMPRESSION] psi+={psi_plus:.6e} psi-={psi_minus:.6e} "
        f"analytic_damage={expected_damage:.6e} max_damage={float(np.max(damage_py)):.6e} "
        f"u_abs_diff={stats['u_abs']:.3e} damage_abs_diff={stats['damage_abs']:.3e} "
        f"reaction_abs_diff={stats['reaction_abs']:.3e}"
    )


# ---------------------------------------------------------------------------
# Phase 4B linear Quad4 MITC4 shell cross-oracle
# ---------------------------------------------------------------------------

# Explicit comparison tolerances for the shell cross-oracle checks.
SHELL_PATCH_DISPLACEMENT_RTOL = 1e-8
SHELL_PATCH_DISPLACEMENT_ATOL = 1e-11
SHELL_PATCH_ROTATION_RTOL = 1e-8
SHELL_PATCH_ROTATION_ATOL = 1e-11
SHELL_PATCH_ANALYTIC_RTOL = 1e-8
SHELL_PATCH_ANALYTIC_ATOL = 1e-11
SHELL_PATCH_REACTION_ATOL = 1e-6
SHELL_PLATE_DISPLACEMENT_RTOL = 1e-8
SHELL_PLATE_DISPLACEMENT_ATOL = 1e-11
SHELL_PLATE_ROTATION_RTOL = 1e-8
SHELL_PLATE_ROTATION_ATOL = 1e-11
SHELL_PLATE_REACTION_RTOL = 1e-8
SHELL_PLATE_REACTION_ATOL = 1e-5
SHELL_PLATE_ANALYTIC_RTOL = 1e-3
SHELL_CANTILEVER_DISPLACEMENT_RTOL = 1e-8
SHELL_CANTILEVER_DISPLACEMENT_ATOL = 1e-11
SHELL_CANTILEVER_ROTATION_RTOL = 1e-8
SHELL_CANTILEVER_ROTATION_ATOL = 1e-11
SHELL_CANTILEVER_REACTION_RTOL = 1e-8
SHELL_CANTILEVER_REACTION_ATOL = 1e-5

SHELL_DOF_PER_NODE = 6
SHELL_SHEAR_CORRECTION = 5.0 / 6.0
SHELL_DRILLING_STABILIZATION = 1.0e-4

_SHELL_SIGNS = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]


def shell_shape(xi: float, eta: float) -> tuple[np.ndarray, np.ndarray]:
    n = np.zeros(4, dtype=float)
    dn = np.zeros((4, 2), dtype=float)
    for a, (sx, sy) in enumerate(_SHELL_SIGNS):
        n[a] = 0.25 * (1.0 + sx * xi) * (1.0 + sy * eta)
        dn[a, 0] = 0.25 * sx * (1.0 + sy * eta)
        dn[a, 1] = 0.25 * sy * (1.0 + sx * xi)
    return n, dn


def shell_frame(coords: np.ndarray):
    """Build the element flat-facet frame and local in-plane coordinates."""
    p = np.asarray(coords, dtype=float)
    assert p.shape == (4, 3)
    normal_raw = np.cross(p[2] - p[0], p[3] - p[1])
    normal_norm = float(np.linalg.norm(normal_raw))
    if normal_norm <= 1e-14:
        raise ValueError("degenerate shell element normal")
    ez = normal_raw / normal_norm
    origin = p.mean(axis=0)
    edge = p[1] - p[0]
    edge_in_plane = edge - ez * float(np.dot(edge, ez))
    edge_norm = float(np.linalg.norm(edge_in_plane))
    if edge_norm <= 1e-14:
        raise ValueError("degenerate shell element first edge")
    ex = edge_in_plane / edge_norm
    ey = np.cross(ez, ex)
    local = np.zeros((4, 2), dtype=float)
    deviation = 0.0
    for a in range(4):
        r = p[a] - origin
        local[a, 0] = float(np.dot(r, ex))
        local[a, 1] = float(np.dot(r, ey))
        deviation = max(deviation, abs(float(np.dot(r, ez))))
    if deviation > 1e-6 * max(
        float(np.linalg.norm(p[(a + 1) % 4] - p[a])) for a in range(4)
    ):
        raise ValueError(f"non-planar shell element deviation {deviation:.3e}")
    return origin, ex, ey, ez, local


def _shell_jacobian(local: np.ndarray, dn: np.ndarray) -> tuple[np.ndarray, float]:
    j = np.zeros((2, 2), dtype=float)
    for a in range(4):
        for i in range(2):
            for k in range(2):
                j[i, k] += dn[a, k] * local[a, i]
    det_j = float(j[0, 0] * j[1, 1] - j[0, 1] * j[1, 0])
    if not np.isfinite(det_j) or det_j <= 1e-14:
        raise ValueError(f"non-positive shell Jacobian det(J)={det_j}")
    return j, det_j


def _shell_covariant_shear_row(
    xi: float, eta: float, axis: int, local: np.ndarray
) -> np.ndarray:
    n, dn = shell_shape(xi, eta)
    x_deriv = float(np.dot(dn[:, axis], local[:, 0]))
    y_deriv = float(np.dot(dn[:, axis], local[:, 1]))
    row = np.zeros(4 * SHELL_DOF_PER_NODE, dtype=float)
    for a in range(4):
        base = SHELL_DOF_PER_NODE * a
        # gamma_{xi,z} = dw/dxi + x_xi * theta_y - y_xi * theta_x
        row[base + 2] = dn[a, axis]
        row[base + 3] = -y_deriv * n[a]
        row[base + 4] = x_deriv * n[a]
    return row


def _shell_thickness_quadrature(thickness: float) -> list[tuple[float, float]]:
    half = 0.5 * thickness
    g = np.sqrt(3.0 / 5.0)
    return [
        (-half * g, half * 5.0 / 9.0),
        (0.0, half * 8.0 / 9.0),
        (half * g, half * 5.0 / 9.0),
    ]


def shell_mitc4_stiffness(
    coords: np.ndarray, E: float, nu: float, thickness: float
) -> np.ndarray:
    """Independent 24x24 global Quad4 MITC4 shell stiffness."""
    _, ex, ey, ez, local = shell_frame(coords)
    d_plane = plane_stress_D(E, nu)
    shear_modulus = E / (2.0 * (1.0 + nu))
    d5 = np.zeros((5, 5), dtype=float)
    d5[:3, :3] = d_plane
    d5[3, 3] = SHELL_SHEAR_CORRECTION * shear_modulus
    d5[4, 4] = d5[3, 3]
    d_drilling = SHELL_DRILLING_STABILIZATION * shear_modulus * thickness

    g = 1.0 / np.sqrt(3.0)
    ke_local = np.zeros((24, 24), dtype=float)
    row_a = _shell_covariant_shear_row(0.0, -1.0, 0, local)
    row_c = _shell_covariant_shear_row(0.0, 1.0, 0, local)
    row_d = _shell_covariant_shear_row(-1.0, 0.0, 1, local)
    row_b = _shell_covariant_shear_row(1.0, 0.0, 1, local)
    thickness_points = _shell_thickness_quadrature(thickness)

    for xi in (-g, g):
        for eta in (-g, g):
            n, dn = shell_shape(xi, eta)
            j, det_j = _shell_jacobian(local, dn)
            inv_j = np.linalg.inv(j)
            inv_j_t = inv_j.T
            grads = dn @ inv_j_t.T

            b_membrane = np.zeros((3, 24), dtype=float)
            b_bending = np.zeros((3, 24), dtype=float)
            b_drilling = np.zeros((1, 24), dtype=float)
            for a in range(4):
                base = SHELL_DOF_PER_NODE * a
                nx, ny = grads[a]
                b_membrane[0, base] = nx
                b_membrane[1, base + 1] = ny
                b_membrane[2, base] = ny
                b_membrane[2, base + 1] = nx
                b_bending[0, base + 4] = nx
                b_bending[1, base + 3] = -ny
                b_bending[2, base + 4] = ny
                b_bending[2, base + 3] = -nx
                b_drilling[0, base] = 0.5 * ny
                b_drilling[0, base + 1] = -0.5 * nx
                b_drilling[0, base + 5] = n[a]

            w_a = 0.5 * (1.0 - eta)
            w_c = 0.5 * (1.0 + eta)
            w_d = 0.5 * (1.0 - xi)
            w_b = 0.5 * (1.0 + xi)
            covariant = np.zeros((2, 24), dtype=float)
            covariant[0] = w_a * row_a + w_c * row_c
            covariant[1] = w_d * row_d + w_b * row_b
            b_shear = inv_j_t @ covariant

            area_factor = det_j
            ke_local += b_drilling.T @ b_drilling * (d_drilling * area_factor)
            for z, wz in thickness_points:
                b = np.zeros((5, 24), dtype=float)
                b[:3] = b_membrane + z * b_bending
                b[3:] = b_shear
                ke_local += b.T @ d5 @ b * (area_factor * wz)

    basis = [ex, ey, ez]
    t = np.zeros((24, 24), dtype=float)
    for node in range(4):
        for block in range(2):
            base = SHELL_DOF_PER_NODE * node + 3 * block
            for i in range(3):
                for k in range(3):
                    t[base + i, base + k] = basis[i][k]
    return t.T @ ke_local @ t


def shell_mitc4_pressure_load(coords: np.ndarray, pressure: float) -> np.ndarray:
    """Consistent 24-DOF global load for pressure along the element +e_z."""
    _, ex, ey, ez, local = shell_frame(coords)
    g = 1.0 / np.sqrt(3.0)
    local_load = np.zeros(24, dtype=float)
    for xi in (-g, g):
        for eta in (-g, g):
            n, dn = shell_shape(xi, eta)
            _, det_j = _shell_jacobian(local, dn)
            for a in range(4):
                local_load[SHELL_DOF_PER_NODE * a + 2] += (
                    n[a] * pressure * det_j
                )
    basis = [ex, ey, ez]
    load = np.zeros(24, dtype=float)
    for node in range(4):
        for block in range(2):
            base = SHELL_DOF_PER_NODE * node + 3 * block
            vec = local_load[base : base + 3]
            for j in range(3):
                load[base + j] = (
                    basis[0][j] * vec[0]
                    + basis[1][j] * vec[1]
                    + basis[2][j] * vec[2]
                )
    return load


def shell_rotation_matrix(rx: float, ry: float, rz: float) -> np.ndarray:
    cx, sx = np.cos(rx), np.sin(rx)
    cy, sy = np.cos(ry), np.sin(ry)
    cz, sz = np.cos(rz), np.sin(rz)
    rxm = np.array([[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]])
    rym = np.array([[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]])
    rzm = np.array([[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]])
    return rzm @ rym @ rxm


def shell_plate_nodes(
    Lx: float,
    Ly: float,
    nx: int,
    ny: int,
    rotation: np.ndarray | None = None,
    offset: np.ndarray | None = None,
) -> tuple[np.ndarray, np.ndarray]:
    """Structured plate nodes (j outer, i inner) and local in-plane coords."""
    if rotation is None:
        rotation = np.eye(3)
    if offset is None:
        offset = np.zeros(3)
    local = np.zeros(((nx + 1) * (ny + 1), 3), dtype=float)
    xyz = np.zeros_like(local)
    for j in range(ny + 1):
        for i in range(nx + 1):
            idx = j * (nx + 1) + i
            local[idx] = [Lx * i / nx, Ly * j / ny, 0.0]
            xyz[idx] = rotation @ local[idx] + offset
    return xyz, local


def write_shell_plate_msh(path: Path, xyz: np.ndarray, nx: int, ny: int) -> None:
    def nid(i: int, j: int) -> int:
        return j * (nx + 1) + i + 1

    out = [
        "$MeshFormat",
        "2.2 0 8",
        "$EndMeshFormat",
        "$PhysicalNames",
        "1",
        '2 1 "surface"',
        "$EndPhysicalNames",
        "$Nodes",
        str(xyz.shape[0]),
    ]
    for idx, (x, y, z) in enumerate(xyz, start=1):
        out.append(f"{idx} {x:.17g} {y:.17g} {z:.17g}")
    out.append("$EndNodes")
    elems: list[str] = []
    eid = 1
    for j in range(ny):
        for i in range(nx):
            elems.append(
                f"{eid} 3 2 1 1 {nid(i, j)} {nid(i + 1, j)} "
                f"{nid(i + 1, j + 1)} {nid(i, j + 1)}"
            )
            eid += 1
    out.append("$Elements")
    out.append(str(len(elems)))
    out.extend(elems)
    out.append("$EndElements")
    path.write_text("\n".join(out) + "\n")


def solve_shell_python(
    msh_path: Path,
    E: float,
    nu: float,
    thickness: float,
    pressure: float,
    dirichlet: list[dict],
    nodal_forces: list[dict],
) -> dict[str, object]:
    """Independent Python shell assembly/solve matching the Rust CLI contract."""
    phys_names, xyz, lines2, quads, tris = parse_msh22(msh_path)
    if tris:
        raise AssertionError("shell oracle mesh must contain only Quad4 domain cells")
    n_nodes = xyz.shape[0]
    n_dof = SHELL_DOF_PER_NODE * n_nodes
    rows: list[int] = []
    cols: list[int] = []
    vals: list[float] = []
    f_ext = np.zeros(n_dof, dtype=float)

    for conn in quads:
        coords = xyz[conn]
        ke = shell_mitc4_stiffness(coords, E, nu, thickness)
        local_dofs = [
            SHELL_DOF_PER_NODE * conn[a] + c
            for a in range(4)
            for c in range(SHELL_DOF_PER_NODE)
        ]
        for i in range(24):
            for j in range(24):
                rows.append(local_dofs[i])
                cols.append(local_dofs[j])
                vals.append(float(ke[i, j]))
        if pressure != 0.0:
            load = shell_mitc4_pressure_load(coords, pressure)
            for i, dof in enumerate(local_dofs):
                f_ext[dof] += load[i]

    for spec in nodal_forces:
        node = int(spec["node"])
        force = np.asarray(spec["force"], dtype=float)
        assert force.shape == (3,)
        for comp in range(3):
            f_ext[SHELL_DOF_PER_NODE * node + comp] += force[comp]

    fixed: dict[int, float] = {}
    for spec in dirichlet:
        value = float(spec.get("value", 0.0))
        if spec.get("node") is not None:
            nodes = [int(spec["node"])]
        else:
            group_name = str(spec["group"])
            tags = [
                tag
                for (dim, tag), name in phys_names.items()
                if dim == 1 and name == group_name
            ]
            assert len(tags) == 1, f"shell group {group_name!r} not found"
            tag = tags[0]
            nodes = sorted(
                {node for etag, conn in lines2 if etag == tag for node in conn}
            )
        for node in nodes:
            for comp in spec["components"]:
                fixed[SHELL_DOF_PER_NODE * node + int(comp)] = value

    k = coo_matrix((vals, (rows, cols)), shape=(n_dof, n_dof)).tocsr()
    fixed_mask = np.zeros(n_dof, dtype=bool)
    u = np.zeros(n_dof, dtype=float)
    for dof, value in fixed.items():
        fixed_mask[dof] = True
        u[dof] = value
    free = ~fixed_mask
    if not np.any(free):
        raise AssertionError("shell oracle case has no free DOFs")
    rhs = f_ext[free] - k[free][:, fixed_mask] @ u[fixed_mask]
    u[free] = spsolve(k[free][:, free], rhs)
    reaction_forces = k @ u - f_ext
    reaction_sum = np.array(
        [
            float(reaction_forces[0::SHELL_DOF_PER_NODE].sum()),
            float(reaction_forces[1::SHELL_DOF_PER_NODE].sum()),
            float(reaction_forces[2::SHELL_DOF_PER_NODE].sum()),
        ]
    )
    return {
        "u_full": u,
        "reaction_forces": reaction_forces,
        "reaction_sum": reaction_sum,
        "n_free_dof": int(np.count_nonzero(free)),
        "n_nodes": n_nodes,
        "n_elements": len(quads),
        "xyz": xyz,
    }


def _shell_assert_close(
    label: str,
    rust: np.ndarray,
    reference: np.ndarray,
    rtol: float,
    atol: float,
) -> float:
    rust = np.asarray(rust, dtype=float)
    reference = np.asarray(reference, dtype=float)
    if rust.shape != reference.shape:
        raise AssertionError(f"{label} shape mismatch: {rust.shape} vs {reference.shape}")
    diff = np.abs(rust - reference)
    allowed = atol + rtol * np.abs(reference)
    if not np.all(diff <= allowed):
        worst = int(np.argmax(diff - allowed))
        raise AssertionError(
            f"{label} mismatch at index {worst}: rust={rust[worst]:.12e} "
            f"reference={reference[worst]:.12e} abs_diff={diff[worst]:.3e} "
            f"tol={allowed[worst]:.3e}"
        )
    return float(np.max(diff))


def _shell_compare_modes(
    label: str,
    u_rust: np.ndarray,
    u_ref: np.ndarray,
    displacement_rtol: float,
    displacement_atol: float,
    rotation_rtol: float,
    rotation_atol: float,
) -> tuple[float, float]:
    rust = np.asarray(u_rust, dtype=float).reshape(-1, SHELL_DOF_PER_NODE)
    ref = np.asarray(u_ref, dtype=float).reshape(-1, SHELL_DOF_PER_NODE)
    d_diff = _shell_assert_close(
        f"{label} translations",
        rust[:, :3].reshape(-1),
        ref[:, :3].reshape(-1),
        displacement_rtol,
        displacement_atol,
    )
    r_diff = _shell_assert_close(
        f"{label} rotations",
        rust[:, 3:].reshape(-1),
        ref[:, 3:].reshape(-1),
        rotation_rtol,
        rotation_atol,
    )
    return d_diff, r_diff


def run_shell_cli_case(
    binary: Path,
    workdir: Path,
    name: str,
    case: dict,
) -> tuple[dict[str, object], dict[str, object]]:
    out_json = workdir / f"{name}_out.json"
    case = dict(case)
    case["output_json"] = out_json.name
    case_path = workdir / f"{name}.json"
    case_path.write_text(json.dumps(case, indent=2))
    report = run_cli_case(binary, case_path)
    payload = json.loads(out_json.read_text())
    return report, payload


def _shell_patch_setup(
    workdir: Path, name: str
) -> tuple[Path, np.ndarray, np.ndarray, int, int, np.ndarray, np.ndarray]:
    Lx, Ly, nx, ny = 3.0, 2.0, 2, 2
    rotation = shell_rotation_matrix(0.35, -0.6, 0.25)
    offset = np.array([0.3, -0.7, 1.1])
    xyz, local = shell_plate_nodes(Lx, Ly, nx, ny, rotation, offset)
    msh_path = workdir / f"{name}.msh"
    write_shell_plate_msh(msh_path, xyz, nx, ny)
    return msh_path, xyz, local, nx, ny, rotation, offset


def _shell_patch_dirichlet_specs(
    local: np.ndarray,
    nx: int,
    ny: int,
    rotation: np.ndarray,
    node_field,
) -> list[dict]:
    specs: list[dict] = []
    for j in range(ny + 1):
        for i in range(nx + 1):
            if i not in (0, nx) and j not in (0, ny):
                continue
            node = j * (nx + 1) + i
            values = node_field(local[node, 0], local[node, 1])
            global_vec = np.zeros(SHELL_DOF_PER_NODE, dtype=float)
            global_vec[:3] = rotation @ np.asarray(values[:3], dtype=float)
            global_vec[3:] = rotation @ np.asarray(values[3:], dtype=float)
            for comp in range(SHELL_DOF_PER_NODE):
                specs.append(
                    {
                        "node": node,
                        "components": [comp],
                        "value": float(global_vec[comp]),
                    }
                )
    return specs


def _shell_analytic_patch_vector(
    local: np.ndarray, rotation: np.ndarray, node_field
) -> np.ndarray:
    n_nodes = local.shape[0]
    u = np.zeros((n_nodes, SHELL_DOF_PER_NODE), dtype=float)
    for node in range(n_nodes):
        values = node_field(local[node, 0], local[node, 1])
        u[node, :3] = rotation @ np.asarray(values[:3], dtype=float)
        u[node, 3:] = rotation @ np.asarray(values[3:], dtype=float)
    return u.reshape(-1)


def run_shell_membrane_patch_oracle(binary: Path, workdir: Path) -> None:
    E, nu, thickness = 210000.0, 0.3, 0.05
    eps = (0.0015, -0.0006, 0.0022)
    msh_path, _, local, nx, ny, rotation, _ = _shell_patch_setup(
        workdir, "shell_membrane_patch"
    )

    def field(x: float, y: float) -> list[float]:
        u = eps[0] * x + 0.5 * eps[2] * y
        v = eps[1] * y + 0.5 * eps[2] * x
        return [u, v, 0.0, 0.0, 0.0, 0.0]

    dirichlet = _shell_patch_dirichlet_specs(local, nx, ny, rotation, field)
    case = {
        "mesh_path": msh_path.name,
        "material": {
            "youngs_modulus": E,
            "poisson_ratio": nu,
            "kind": "Shell",
        },
        "dirichlet": dirichlet,
        "shell": {"thickness": thickness, "pressure": 0.0},
    }
    report, payload = run_shell_cli_case(
        binary, workdir, "shell_membrane_patch", case
    )
    py = solve_shell_python(
        msh_path,
        E,
        nu,
        thickness,
        0.0,
        dirichlet,
        [],
    )
    u_exact = _shell_analytic_patch_vector(local, rotation, field)

    _shell_assert_close(
        "SHELL-MEMBRANE-PATCH n_free_dof",
        np.array([float(report["n_free_dof"])]),
        np.array([float(py["n_free_dof"])]),
        0.0,
        0.0,
    )
    u_rust = np.asarray(payload["u_full"], dtype=float)
    # Interior nodes are free; boundary nodes are prescribed with the exact field.
    d_diff, _ = _shell_compare_modes(
        "SHELL-MEMBRANE-PATCH",
        u_rust,
        np.asarray(py["u_full"], dtype=float),
        SHELL_PATCH_DISPLACEMENT_RTOL,
        SHELL_PATCH_DISPLACEMENT_ATOL,
        SHELL_PATCH_ROTATION_RTOL,
        SHELL_PATCH_ROTATION_ATOL,
    )
    analytic_diff = _shell_assert_close(
        "SHELL-MEMBRANE-PATCH analytic",
        u_rust,
        u_exact,
        SHELL_PATCH_ANALYTIC_RTOL,
        SHELL_PATCH_ANALYTIC_ATOL,
    )
    reaction_rust = np.asarray(report["reaction_sum"], dtype=float)
    reaction_py = np.asarray(py["reaction_sum"], dtype=float)
    reaction_diff = _shell_assert_close(
        "SHELL-MEMBRANE-PATCH reaction_sum",
        reaction_rust,
        reaction_py,
        0.0,
        SHELL_PATCH_REACTION_ATOL,
    )
    print(
        f"[SHELL-MEMBRANE-PATCH] n_free_dof={report['n_free_dof']} "
        f"u_abs_diff={d_diff:.3e} analytic_abs_diff={analytic_diff:.3e} "
        f"reaction_abs_diff={reaction_diff:.3e}"
    )


def run_shell_bending_patch_oracle(binary: Path, workdir: Path) -> None:
    E, nu, thickness = 210000.0, 0.3, 0.05
    kappa = (0.004, -0.002, 0.003)
    msh_path, _, local, nx, ny, rotation, _ = _shell_patch_setup(
        workdir, "shell_bending_patch"
    )

    def field(x: float, y: float) -> list[float]:
        theta_x = -kappa[1] * y - 0.5 * kappa[2] * x
        theta_y = kappa[0] * x + 0.5 * kappa[2] * y
        w = (
            -0.5 * kappa[0] * x * x
            - 0.5 * kappa[1] * y * y
            - 0.5 * kappa[2] * x * y
        )
        return [0.0, 0.0, w, theta_x, theta_y, 0.0]

    dirichlet = _shell_patch_dirichlet_specs(local, nx, ny, rotation, field)
    case = {
        "mesh_path": msh_path.name,
        "material": {
            "youngs_modulus": E,
            "poisson_ratio": nu,
            "kind": "Shell",
        },
        "dirichlet": dirichlet,
        "shell": {"thickness": thickness, "pressure": 0.0},
    }
    report, payload = run_shell_cli_case(
        binary, workdir, "shell_bending_patch", case
    )
    py = solve_shell_python(
        msh_path,
        E,
        nu,
        thickness,
        0.0,
        dirichlet,
        [],
    )
    u_exact = _shell_analytic_patch_vector(local, rotation, field)

    _shell_assert_close(
        "SHELL-BENDING-PATCH n_free_dof",
        np.array([float(report["n_free_dof"])]),
        np.array([float(py["n_free_dof"])]),
        0.0,
        0.0,
    )
    u_rust = np.asarray(payload["u_full"], dtype=float)
    d_diff, _ = _shell_compare_modes(
        "SHELL-BENDING-PATCH",
        u_rust,
        np.asarray(py["u_full"], dtype=float),
        SHELL_PATCH_DISPLACEMENT_RTOL,
        SHELL_PATCH_DISPLACEMENT_ATOL,
        SHELL_PATCH_ROTATION_RTOL,
        SHELL_PATCH_ROTATION_ATOL,
    )
    analytic_diff = _shell_assert_close(
        "SHELL-BENDING-PATCH analytic",
        u_rust,
        u_exact,
        SHELL_PATCH_ANALYTIC_RTOL,
        SHELL_PATCH_ANALYTIC_ATOL,
    )
    reaction_rust = np.asarray(report["reaction_sum"], dtype=float)
    reaction_py = np.asarray(py["reaction_sum"], dtype=float)
    reaction_diff = _shell_assert_close(
        "SHELL-BENDING-PATCH reaction_sum",
        reaction_rust,
        reaction_py,
        0.0,
        SHELL_PATCH_REACTION_ATOL,
    )
    print(
        f"[SHELL-BENDING-PATCH] n_free_dof={report['n_free_dof']} "
        f"u_abs_diff={d_diff:.3e} analytic_abs_diff={analytic_diff:.3e} "
        f"reaction_abs_diff={reaction_diff:.3e}"
    )


def navier_mindlin_center_deflection(
    Lx: float,
    Ly: float,
    E: float,
    nu: float,
    thickness: float,
    pressure: float,
    max_mode: int = 31,
) -> float:
    """Simply supported Reissner-Mindlin plate center w from Navier series."""
    D = E * thickness**3 / (12.0 * (1.0 - nu**2))
    shear_modulus = E / (2.0 * (1.0 + nu))
    shear_stiffness = SHELL_SHEAR_CORRECTION * shear_modulus * thickness
    total = 0.0
    for m in range(1, max_mode + 1, 2):
        kx = m * np.pi / Lx
        sin_x = np.sin(m * np.pi * 0.5)
        for n in range(1, max_mode + 1, 2):
            ky = n * np.pi / Ly
            sin_y = np.sin(n * np.pi * 0.5)
            k = np.zeros((3, 3), dtype=float)
            # Bending quadratic form for [W, A, B] with
            # kappa = [-kx A, -ky B, ky A + kx B] * phase.
            k[1, 1] += D * (kx * kx + 0.5 * (1.0 - nu) * ky * ky)
            k[2, 2] += D * (ky * ky + 0.5 * (1.0 - nu) * kx * kx)
            k[1, 2] += 0.5 * D * (1.0 + nu) * kx * ky
            k[2, 1] = k[1, 2]
            # Transverse shear for gamma = [kx W + A, ky W + B].
            k[0, 0] += shear_stiffness * (kx * kx + ky * ky)
            k[0, 1] += shear_stiffness * kx
            k[1, 0] = k[0, 1]
            k[0, 2] += shear_stiffness * ky
            k[2, 0] = k[0, 2]
            k[1, 1] += shear_stiffness
            k[2, 2] += shear_stiffness
            rhs = np.array([16.0 * pressure / (m * n * np.pi**2), 0.0, 0.0])
            W = float(np.linalg.solve(k, rhs)[0])
            total += W * sin_x * sin_y
    return total


def run_shell_plate_pressure_oracle(binary: Path, workdir: Path) -> None:
    Lx, Ly, nx, ny = 1.0, 1.0, 16, 16
    E, nu, thickness, pressure = 200.0e9, 0.3, 0.01, 1.0e4
    xyz, _ = shell_plate_nodes(Lx, Ly, nx, ny)
    msh_path = workdir / "shell_plate.msh"
    write_shell_plate_msh(msh_path, xyz, nx, ny)

    dirichlet: list[dict] = []
    boundary_nodes: set[int] = set()
    for j in range(ny + 1):
        for i in range(nx + 1):
            node = j * (nx + 1) + i
            if i in (0, nx) or j in (0, ny):
                boundary_nodes.add(node)
                dirichlet.append(
                    {"node": node, "components": [2], "value": 0.0}
                )
    # Remove in-plane rigid-body modes at two corners (mid-plane u=v=0 is
    # compatible with the pure bending solution).
    dirichlet.append({"node": 0, "components": [0, 1], "value": 0.0})
    dirichlet.append({"node": nx, "components": [1], "value": 0.0})

    case = {
        "mesh_path": msh_path.name,
        "material": {
            "youngs_modulus": E,
            "poisson_ratio": nu,
            "kind": "Shell",
        },
        "dirichlet": dirichlet,
        "shell": {"thickness": thickness, "pressure": pressure},
        "output_vtu": "shell_plate_out.vtu",
    }
    report, payload = run_shell_cli_case(binary, workdir, "shell_plate", case)
    py = solve_shell_python(
        msh_path, E, nu, thickness, pressure, dirichlet, []
    )

    expected_free = (
        SHELL_DOF_PER_NODE * xyz.shape[0] - len(boundary_nodes) - 3
    )
    if int(report["n_free_dof"]) != expected_free:
        raise AssertionError(
            f"SHELL-PLATE n_free_dof {report['n_free_dof']} != expected {expected_free}"
        )
    if int(py["n_free_dof"]) != expected_free:
        raise AssertionError(
            f"SHELL-PLATE Python n_free_dof {py['n_free_dof']} != expected {expected_free}"
        )

    u_rust = np.asarray(payload["u_full"], dtype=float)
    u_py = np.asarray(py["u_full"], dtype=float)
    d_diff, r_diff = _shell_compare_modes(
        "SHELL-PLATE",
        u_rust,
        u_py,
        SHELL_PLATE_DISPLACEMENT_RTOL,
        SHELL_PLATE_DISPLACEMENT_ATOL,
        SHELL_PLATE_ROTATION_RTOL,
        SHELL_PLATE_ROTATION_ATOL,
    )
    reaction_rust = np.asarray(report["reaction_sum"], dtype=float)
    reaction_py = np.asarray(py["reaction_sum"], dtype=float)
    reaction_diff = _shell_assert_close(
        "SHELL-PLATE reaction_sum",
        reaction_rust,
        reaction_py,
        SHELL_PLATE_REACTION_RTOL,
        SHELL_PLATE_REACTION_ATOL,
    )
    expected_reaction = np.array([0.0, 0.0, -pressure * Lx * Ly])
    analytic_reaction_diff = _shell_assert_close(
        "SHELL-PLATE reaction equilibrium",
        reaction_rust,
        expected_reaction,
        SHELL_PLATE_REACTION_RTOL,
        SHELL_PLATE_REACTION_ATOL,
    )

    center_node = (ny // 2) * (nx + 1) + nx // 2
    w_rust_center = float(u_rust[SHELL_DOF_PER_NODE * center_node + 2])
    w_py_center = float(u_py[SHELL_DOF_PER_NODE * center_node + 2])
    w_analytic = navier_mindlin_center_deflection(
        Lx, Ly, E, nu, thickness, pressure
    )
    analytic_rel = abs(w_rust_center - w_analytic) / abs(w_analytic)
    if not (analytic_rel <= SHELL_PLATE_ANALYTIC_RTOL):
        raise AssertionError(
            f"SHELL-PLATE center w={w_rust_center:.12e} vs analytic "
            f"{w_analytic:.12e} (rel={analytic_rel:.3e} > "
            f"{SHELL_PLATE_ANALYTIC_RTOL:.3e})"
        )

    # VTU displacement/rotation arrays must agree with JSON u_full.
    vtu_path = workdir / "shell_plate_out.vtu"
    displacement = parse_vtu_data_array(vtu_path, "Displacement")
    rotation = parse_vtu_data_array(vtu_path, "Rotation")
    u_rust_nodes = u_rust.reshape(-1, SHELL_DOF_PER_NODE)
    vtu_diff = _shell_assert_close(
        "SHELL-PLATE VTU Displacement",
        displacement,
        u_rust_nodes[:, :3].reshape(-1),
        1e-12,
        1e-14,
    )
    vtu_diff = max(
        vtu_diff,
        _shell_assert_close(
            "SHELL-PLATE VTU Rotation",
            rotation,
            u_rust_nodes[:, 3:].reshape(-1),
            1e-12,
            1e-14,
        ),
    )

    shell_meta = payload["shell"]
    if int(shell_meta["dof_per_node"]) != SHELL_DOF_PER_NODE:
        raise AssertionError(f"SHELL-PLATE metadata {shell_meta}")
    if int(shell_meta["n_total_dof"]) != SHELL_DOF_PER_NODE * xyz.shape[0]:
        raise AssertionError(f"SHELL-PLATE metadata {shell_meta}")
    if int(shell_meta["n_elements"]) != nx * ny:
        raise AssertionError(f"SHELL-PLATE metadata {shell_meta}")

    print(
        f"[SHELL-PLATE] n_free_dof={report['n_free_dof']} "
        f"u_abs_diff={d_diff:.3e} rot_abs_diff={r_diff:.3e} "
        f"reaction_abs_diff={reaction_diff:.3e} "
        f"w_center={w_rust_center:.6e} navier={w_analytic:.6e} "
        f"analytic_rel={analytic_rel:.3e} vtu_abs_diff={vtu_diff:.3e}"
    )


def run_shell_cantilever_nodal_force_oracle(
    binary: Path, workdir: Path
) -> None:
    Lx, Ly, nx, ny = 4.0, 1.0, 4, 2
    E, nu, thickness = 200.0e9, 0.3, 0.05
    xyz, _ = shell_plate_nodes(Lx, Ly, nx, ny)
    msh_path = workdir / "shell_cantilever.msh"
    write_shell_plate_msh(msh_path, xyz, nx, ny)

    dirichlet: list[dict] = []
    for j in range(ny + 1):
        node = j * (nx + 1)
        dirichlet.append(
            {
                "node": node,
                "components": [0, 1, 2, 3, 4, 5],
                "value": 0.0,
            }
        )
    tip_node = (ny // 2) * (nx + 1) + nx
    applied_force = [0.0, 0.0, -25.0]
    nodal_forces = [{"node": tip_node, "force": applied_force}]
    case = {
        "mesh_path": msh_path.name,
        "material": {
            "youngs_modulus": E,
            "poisson_ratio": nu,
            "kind": "Shell",
        },
        "dirichlet": dirichlet,
        "nodal_forces": nodal_forces,
        "shell": {"thickness": thickness, "pressure": 0.0},
    }
    report, payload = run_shell_cli_case(
        binary, workdir, "shell_cantilever", case
    )
    py = solve_shell_python(
        msh_path, E, nu, thickness, 0.0, dirichlet, nodal_forces
    )

    expected_free = SHELL_DOF_PER_NODE * (
        xyz.shape[0] - (ny + 1)
    )
    if int(report["n_free_dof"]) != expected_free:
        raise AssertionError(
            f"SHELL-CANTILEVER n_free_dof {report['n_free_dof']} != {expected_free}"
        )

    u_rust = np.asarray(payload["u_full"], dtype=float)
    u_py = np.asarray(py["u_full"], dtype=float)
    d_diff, r_diff = _shell_compare_modes(
        "SHELL-CANTILEVER",
        u_rust,
        u_py,
        SHELL_CANTILEVER_DISPLACEMENT_RTOL,
        SHELL_CANTILEVER_DISPLACEMENT_ATOL,
        SHELL_CANTILEVER_ROTATION_RTOL,
        SHELL_CANTILEVER_ROTATION_ATOL,
    )
    reaction_rust = np.asarray(report["reaction_sum"], dtype=float)
    reaction_py = np.asarray(py["reaction_sum"], dtype=float)
    reaction_diff = _shell_assert_close(
        "SHELL-CANTILEVER reaction_sum",
        reaction_rust,
        reaction_py,
        SHELL_CANTILEVER_REACTION_RTOL,
        SHELL_CANTILEVER_REACTION_ATOL,
    )
    expected_reaction = -np.asarray(applied_force, dtype=float)
    _shell_assert_close(
        "SHELL-CANTILEVER equilibrium",
        reaction_rust,
        expected_reaction,
        SHELL_CANTILEVER_REACTION_RTOL,
        SHELL_CANTILEVER_REACTION_ATOL,
    )
    print(
        f"[SHELL-CANTILEVER] n_free_dof={report['n_free_dof']} "
        f"u_abs_diff={d_diff:.3e} rot_abs_diff={r_diff:.3e} "
        f"reaction_abs_diff={reaction_diff:.3e}"
    )


# ---------------------------------------------------------------------------
# Phase 4C frictionless penalty NTS contact cross-oracle
# ---------------------------------------------------------------------------

# Explicit comparison tolerances for the contact cross-oracle checks.
CONTACT_DISPLACEMENT_RTOL = 1.0e-8
CONTACT_DISPLACEMENT_ATOL = 1.0e-10
CONTACT_PRESSURE_RTOL = 1.0e-8
CONTACT_PRESSURE_ATOL = 1.0e-8
CONTACT_PENETRATION_RTOL = 1.0e-8
CONTACT_PENETRATION_ATOL = 1.0e-10
CONTACT_REACTION_RTOL = 1.0e-8
CONTACT_REACTION_ATOL = 1.0e-6
CONTACT_EQUILIBRIUM_ATOL = 1.0e-8
CONTACT_PENALTY_RTOL = 1.0e-10
CONTACT_PENALTY_ATOL = 1.0e-10
CONTACT_LOAD_STEP_RTOL = 1.0e-7
CONTACT_LOAD_STEP_ATOL = 1.0e-10

# Documented Phase 4C contact formulation constants used by the Python
# reference (independent of the Rust implementation).
CONTACT_AUTO_PENALTY_FACTOR = 10.0
CONTACT_CLOSURE_TOLERANCE = 1.0e-12
CONTACT_E = 1000.0
CONTACT_NU = 0.3
CONTACT_EXPLICIT_PENALTY = 2000.0
CONTACT_PRESCRIBED_DELTA = 0.01
CONTACT_NODAL_FORCE_Y = -25.0

# Two stacked 2D Quad4 blocks with distinct interface nodes. The master top
# edge (physical tag 2, `master-top`) has outward normal +y; the slave bottom
# edge (physical tag 1, `slave-bottom`) starts coincident with it.
CONTACT_PATCH_MSH_2D = r"""$MeshFormat
2.2 0 8
$EndMeshFormat
$PhysicalNames
4
1 1 "slave-bottom"
1 2 "master-top"
2 10 "master-domain"
2 20 "slave-domain"
$EndPhysicalNames
$Nodes
8
1 0.0 0.0 0.0
2 1.0 0.0 0.0
3 1.0 1.0 0.0
4 0.0 1.0 0.0
5 0.0 1.0 0.0
6 1.0 1.0 0.0
7 1.0 2.0 0.0
8 0.0 2.0 0.0
$EndNodes
$Elements
4
1 3 2 10 10 1 2 3 4
2 3 2 20 20 5 6 7 8
3 1 2 2 2 3 4
4 1 2 1 1 5 6
$EndElements
"""


def plane_strain_D(E: float, nu: float) -> np.ndarray:
    factor = E / ((1.0 + nu) * (1.0 - 2.0 * nu))
    return factor * np.array(
        [
            [1.0 - nu, nu, 0.0],
            [nu, 1.0 - nu, 0.0],
            [0.0, 0.0, 0.5 * (1.0 - 2.0 * nu)],
        ]
    )


def _assert_contact_close(
    actual,
    expected,
    rtol: float,
    atol: float,
    label: str,
) -> float:
    actual_arr = np.asarray(actual, dtype=float)
    expected_arr = np.asarray(expected, dtype=float)
    if actual_arr.shape != expected_arr.shape:
        raise AssertionError(
            f"{label}: shape mismatch {actual_arr.shape} != {expected_arr.shape}"
        )
    diff = np.abs(actual_arr - expected_arr)
    limit = atol + rtol * np.abs(expected_arr)
    if np.any(diff > limit):
        index = int(np.argmax(diff - limit))
        raise AssertionError(
            f"{label}: mismatch at flat index {index}: Rust={actual_arr.reshape(-1)[index]!r} "
            f"Python={expected_arr.reshape(-1)[index]!r} "
            f"diff={diff.reshape(-1)[index]:.3e} limit={limit.reshape(-1)[index]:.3e}"
        )
    return float(diff.max()) if diff.size else 0.0


def find_boundary_group_tag(physical_names: dict[tuple[int, int], str], name: str) -> int:
    matches = [
        tag
        for (dim, tag), group_name in physical_names.items()
        if dim == 1 and group_name == name
    ]
    if len(matches) != 1:
        raise AssertionError(
            f"expected exactly one 1D physical group named {name!r}, got {matches}"
        )
    return matches[0]


class ContactPatch2DReference:
    """Independent 2D PlaneStrain Quad4 + frictionless penalty NTS reference.

    The Python implementation uses its own Gmsh 2.2 parser, bilinear Q4 plane
    strain stiffness, owner-centroid outward master-edge normals, clamped 2D
    Line2 NTS projection, normal penalty pressure `p = k_n * max(0, -g)`, and
    active-set free-DOF Newton equilibrium. It is independent of the Rust
    contact model and solver.
    """

    def __init__(
        self,
        msh_path: Path,
        E: float,
        nu: float,
        penalty_stiffness: float | None,
        master_group: str = "master-top",
        slave_group: str = "slave-bottom",
    ) -> None:
        phys_names, xyz, lines2, quads, _ = parse_msh22(msh_path)
        self.E = E
        self.nu = nu
        self.n_nodes = xyz.shape[0]
        self.dim = 2
        self.n_dof = self.dim * self.n_nodes

        D = plane_strain_D(E, nu)
        self.K = np.zeros((self.n_dof, self.n_dof), dtype=float)
        for conn in quads:
            xy = xyz[conn, :2]
            ke = q4_ke(xy, D)
            dofs = [d for node in conn for d in (2 * node, 2 * node + 1)]
            self.K[np.ix_(dofs, dofs)] += ke

        master_tag = find_boundary_group_tag(phys_names, master_group)
        slave_tag = find_boundary_group_tag(phys_names, slave_group)
        self.master_facets = self._extract_master_facets(xyz, lines2, quads, master_tag)
        self.slave_nodes = sorted(
            {node for tag, conn in lines2 if tag == slave_tag for node in conn}
        )
        if not self.master_facets or not self.slave_nodes:
            raise AssertionError("contact patch reference requires non-empty master/slave groups")

        if penalty_stiffness is None:
            e_ref = 2.0 * E * E / (E + E)
            h_ref = min(facet["length"] for facet in self.master_facets)
            self.penalty_stiffness = CONTACT_AUTO_PENALTY_FACTOR * e_ref / h_ref
            self.auto_penalty = True
        else:
            self.penalty_stiffness = float(penalty_stiffness)
            self.auto_penalty = False
        self.constraints = self._build_constraints(xyz)

    def _extract_master_facets(self, xyz, lines2, quads, master_tag: int) -> list[dict]:
        facets: list[dict] = []
        for tag, conn in lines2:
            if tag != master_tag:
                continue
            a, b = conn
            pa = xyz[a, :2]
            pb = xyz[b, :2]
            delta = pb - pa
            length = float(np.linalg.norm(delta))
            if length <= 1.0e-14:
                raise AssertionError(f"degenerate master contact edge nodes {conn}")
            owners = [quad for quad in quads if a in quad and b in quad]
            if len(owners) != 1:
                raise AssertionError(
                    f"master contact edge nodes {conn} must have a unique owner quad, got {owners}"
                )
            centroid = xyz[owners[0], :2].mean(axis=0)
            midpoint = 0.5 * (pa + pb)
            normal = np.array([delta[1], -delta[0]], dtype=float) / length
            if float(np.dot(normal, midpoint - centroid)) < 0.0:
                normal = -normal
            facets.append(
                {
                    "nodes": [a, b],
                    "coords": (pa, pb),
                    "normal": normal,
                    "length": length,
                }
            )
        return facets

    def _build_constraints(self, xyz) -> list[dict]:
        constraints: list[dict] = []
        for slave in self.slave_nodes:
            p = xyz[slave, :2]
            best = None
            for facet_index, facet in enumerate(self.master_facets):
                a, b = facet["coords"]
                direction = b - a
                t = float(
                    np.clip(
                        np.dot(p - a, direction) / np.dot(direction, direction),
                        0.0,
                        1.0,
                    )
                )
                closest = a + t * direction
                gap = float(np.dot(p - closest, facet["normal"]))
                dist_sq = float(np.dot(p - closest, p - closest))
                if best is None or dist_sq < best[0]:
                    best = (dist_sq, facet_index, t, gap)
            assert best is not None
            _, facet_index, t, gap = best
            facet = self.master_facets[facet_index]
            constraints.append(
                {
                    "slave_node": slave,
                    "master_nodes": facet["nodes"],
                    "weights": [1.0 - t, t],
                    "normal": facet["normal"],
                    "reference_gap": gap,
                    "penalty_stiffness": self.penalty_stiffness,
                }
            )
        return constraints

    def evaluate_contact(self, u: np.ndarray):
        residual = np.zeros(self.n_dof, dtype=float)
        tangent = np.zeros((self.n_dof, self.n_dof), dtype=float)
        nodal_pressure = np.zeros(self.n_nodes, dtype=float)
        states = []
        for constraint in self.constraints:
            normal = constraint["normal"]
            slave = constraint["slave_node"]
            # Kinematic row w such that dg = w . du and the contact residual
            # contribution is -pressure * w (self-equilibrated node pairs).
            w = np.zeros(self.n_dof, dtype=float)
            w[2 * slave : 2 * slave + 2] = normal
            for node, weight in zip(
                constraint["master_nodes"], constraint["weights"]
            ):
                w[2 * node : 2 * node + 2] -= weight * normal
            gap = constraint["reference_gap"] + float(np.dot(w, u))
            active = gap <= CONTACT_CLOSURE_TOLERANCE
            penetration = max(0.0, -gap) if active else 0.0
            pressure = constraint["penalty_stiffness"] * penetration if active else 0.0
            if active:
                residual -= pressure * w
                tangent += constraint["penalty_stiffness"] * np.outer(w, w)
                nodal_pressure[slave] += pressure
            states.append(
                {
                    "slave_node": slave,
                    "gap": gap,
                    "active": active,
                    "penetration": penetration,
                    "pressure": pressure,
                }
            )
        return residual, tangent, nodal_pressure, states

    def solve(
        self,
        dirichlet: list[tuple[int, int, float]],
        nodal_forces: list[tuple[int, int, float]] | None = None,
        residual_rel_tolerance: float = 1.0e-13,
        max_iterations: int = 100,
    ) -> dict[str, object]:
        fixed: dict[int, float] = {}
        for node, comp, value in dirichlet:
            fixed[2 * node + comp] = float(value)
        f_ext = np.zeros(self.n_dof, dtype=float)
        for node, comp, value in (nodal_forces or []):
            f_ext[2 * node + comp] += float(value)
        free = np.array(
            [dof for dof in range(self.n_dof) if dof not in fixed], dtype=int
        )
        u = np.zeros(self.n_dof, dtype=float)
        for dof, value in fixed.items():
            u[dof] = value

        active_prev: tuple[bool, ...] | None = None
        states = []
        nodal_pressure = np.zeros(self.n_nodes, dtype=float)
        iteration = 0
        converged = False
        for iteration in range(max_iterations + 1):
            contact_res, contact_K, nodal_pressure, states = self.evaluate_contact(u)
            residual = self.K @ u + contact_res - f_ext
            active = tuple(bool(state["active"]) for state in states)
            r_free = residual[free]
            r_norm = float(np.linalg.norm(r_free))
            scale = max(
                1.0,
                float(np.linalg.norm(f_ext)),
                float(np.linalg.norm(self.K @ u)),
            )
            if (
                active_prev is not None
                and active == active_prev
                and r_norm <= residual_rel_tolerance * scale
            ):
                converged = True
                break
            if iteration == max_iterations:
                break
            active_prev = active
            k_free = (self.K + contact_K)[np.ix_(free, free)]
            du = np.linalg.solve(k_free, -r_free)
            if not np.all(np.isfinite(du)):
                raise AssertionError("contact Python Newton increment is non-finite")
            u[free] += du

        if not converged:
            raise AssertionError(
                f"contact Python active-set Newton did not converge in {max_iterations} iterations"
            )

        contact_res, _, nodal_pressure, states = self.evaluate_contact(u)
        residual = self.K @ u + contact_res - f_ext
        reaction_forces = np.zeros(self.n_dof, dtype=float)
        for dof in fixed:
            reaction_forces[dof] = residual[dof]
        reaction_sum = reaction_forces.reshape(self.n_nodes, self.dim).sum(axis=0)
        active_states = [state for state in states if state["active"]]
        max_penetration = max(
            (float(state["penetration"]) for state in active_states), default=0.0
        )
        for state in states:
            expected_pressure = self.penalty_stiffness * float(state["penetration"])
            if abs(float(state["pressure"]) - expected_pressure) > 1.0e-12:
                raise AssertionError(
                    "contact Python pressure must equal penalty_stiffness * penetration"
                )
        return {
            "u_full": u,
            "reaction_sum": reaction_sum,
            "n_free_dof": int(len(free)),
            "nodal_contact_pressure": nodal_pressure,
            "n_active_contacts": len(active_states),
            "max_penetration": max_penetration,
            "states": states,
            "penalty_stiffness": self.penalty_stiffness,
            "n_iterations": iteration,
            "f_ext": f_ext,
        }


def contact_dirichlet_compression(delta: float) -> list[dict]:
    specs: list[dict] = []
    for node in (0, 1):
        specs.append({"node": node, "components": [0, 1]})
    for node in (6, 7):
        specs.append({"node": node, "components": [0], "value": 0.0})
        specs.append({"node": node, "components": [1], "value": -delta})
    return specs


def contact_dirichlet_force() -> list[dict]:
    """Bottom fixed and top-guides fixed in x (removes frictionless sliding)."""
    specs: list[dict] = []
    for node in (0, 1):
        specs.append({"node": node, "components": [0, 1]})
    for node in (6, 7):
        specs.append({"node": node, "components": [0], "value": 0.0})
    return specs


def contact_case_json(
    *,
    dirichlet: list[dict],
    contact: dict,
    output_stem: str,
    nodal_forces: list[dict] | None = None,
) -> str:
    case: dict[str, object] = {
        "mesh_path": "mesh.msh",
        "material": {
            "youngs_modulus": CONTACT_E,
            "poisson_ratio": CONTACT_NU,
            "kind": "PlaneStrain",
        },
        "dirichlet": dirichlet,
        "contact": contact,
        "nonlinear": {"initial_increment": 0.25},
        "output_vtu": f"{output_stem}.vtu",
        "output_json": f"{output_stem}.json",
    }
    if nodal_forces:
        case["nodal_forces"] = nodal_forces
    return json.dumps(case, indent=2)


def run_contact_cli_oracle_case(
    binary: Path,
    workdir: Path,
    *,
    name: str,
    penalty_stiffness: float | None,
    delta: float,
    nodal_forces_2d: list[tuple[int, int, float]] | None = None,
) -> None:
    case_dir = workdir / f"contact_{name}"
    case_dir.mkdir(parents=True, exist_ok=True)
    msh_path = case_dir / "mesh.msh"
    msh_path.write_text(CONTACT_PATCH_MSH_2D)

    dirichlet_specs = (
        contact_dirichlet_compression(delta)
        if nodal_forces_2d is None
        else contact_dirichlet_force()
    )
    dirichlet_tuples: list[tuple[int, int, float]] = []
    for spec in dirichlet_specs:
        value = float(spec.get("value", 0.0))
        for comp in spec["components"]:
            dirichlet_tuples.append((int(spec["node"]), int(comp), value))

    reference = ContactPatch2DReference(
        msh_path,
        CONTACT_E,
        CONTACT_NU,
        penalty_stiffness,
    )
    if penalty_stiffness is None:
        expected_auto = CONTACT_AUTO_PENALTY_FACTOR * CONTACT_E / 1.0
        _assert_contact_close(
            reference.penalty_stiffness,
            expected_auto,
            CONTACT_PENALTY_RTOL,
            CONTACT_PENALTY_ATOL,
            f"contact {name} automatic penalty formula",
        )

    python = reference.solve(dirichlet_tuples, nodal_forces_2d)

    pair_config: dict[str, object] = {
        "master": "master-top",
        "slave": "slave-bottom",
    }
    if penalty_stiffness is not None:
        pair_config["penalty_stiffness"] = penalty_stiffness
    case_path = case_dir / "case.json"
    case_path.write_text(
        contact_case_json(
            dirichlet=dirichlet_specs,
            contact={"pairs": [pair_config]},
            output_stem="result",
            nodal_forces=(
                [
                    {"node": node, "force": [0.0, value, 0.0]}
                    for node, comp, value in nodal_forces_2d
                    if comp == 1
                ]
                if nodal_forces_2d is not None
                else None
            ),
        )
    )

    report = run_cli_case(binary, case_path)
    exported = json.loads((case_dir / "result.json").read_text())

    contact_summary = report.get("contact")
    if not isinstance(contact_summary, dict):
        raise AssertionError(f"contact {name}: CLI report missing contact summary: {report}")
    if int(contact_summary["n_contact_pairs"]) != 1:
        raise AssertionError(
            f"contact {name}: n_contact_pairs={contact_summary['n_contact_pairs']} != 1"
        )
    if int(contact_summary["n_active_contacts"]) != python["n_active_contacts"]:
        raise AssertionError(
            f"contact {name}: active contact count mismatch: "
            f"Rust={contact_summary['n_active_contacts']} Python={python['n_active_contacts']}"
        )
    penetration_diff = _assert_contact_close(
        contact_summary["max_penetration"],
        python["max_penetration"],
        CONTACT_PENETRATION_RTOL,
        CONTACT_PENETRATION_ATOL,
        f"contact {name} max penetration",
    )

    u_rust = np.asarray(exported["u_full"], dtype=float)
    u_diff = _assert_contact_close(
        u_rust,
        python["u_full"],
        CONTACT_DISPLACEMENT_RTOL,
        CONTACT_DISPLACEMENT_ATOL,
        f"contact {name} u_full",
    )
    if int(exported["n_free_dof"]) != int(python["n_free_dof"]):
        raise AssertionError(
            f"contact {name}: n_free_dof mismatch Rust={exported['n_free_dof']} "
            f"Python={python['n_free_dof']}"
        )
    if int(report["n_free_dof"]) != int(python["n_free_dof"]):
        raise AssertionError(f"contact {name}: CLI report n_free_dof mismatch")

    pressure_rust = np.asarray(exported["nodal_contact_pressure"], dtype=float)
    pressure_diff = _assert_contact_close(
        pressure_rust,
        python["nodal_contact_pressure"],
        CONTACT_PRESSURE_RTOL,
        CONTACT_PRESSURE_ATOL,
        f"contact {name} nodal_contact_pressure",
    )
    vtu_pressure = parse_vtu_data_array(case_dir / "result.vtu", "ContactPressure")
    _assert_contact_close(
        vtu_pressure,
        pressure_rust,
        CONTACT_DISPLACEMENT_RTOL,
        CONTACT_DISPLACEMENT_ATOL,
        f"contact {name} VTU ContactPressure",
    )
    vtu_displacement = parse_vtu_data_array(case_dir / "result.vtu", "Displacement")
    expected_vtu_disp = np.zeros((reference.n_nodes, 3), dtype=float)
    expected_vtu_disp[:, :2] = python["u_full"].reshape(reference.n_nodes, 2)
    _assert_contact_close(
        vtu_displacement,
        expected_vtu_disp.reshape(-1),
        CONTACT_DISPLACEMENT_RTOL,
        CONTACT_DISPLACEMENT_ATOL,
        f"contact {name} VTU Displacement",
    )

    # Contact pressure = penalty_stiffness * penetration identity on Rust
    # outputs (one constraint per slave node on this patch). Since max is
    # monotone and symmetric patch pressures are positive, max pressure equals
    # k_n * max_penetration.
    k_n = reference.penalty_stiffness
    max_pressure = float(pressure_rust.max()) if pressure_rust.size else 0.0
    _assert_contact_close(
        max_pressure,
        k_n * float(contact_summary["max_penetration"]),
        CONTACT_PENALTY_RTOL,
        CONTACT_PENALTY_ATOL,
        f"contact {name} penalty pressure/penetration relation",
    )
    active_nodes = sorted(
        int(state["slave_node"])
        for state in python["states"]
        if state["active"] and float(state["pressure"]) > 0.0
    )
    for node in active_nodes:
        if pressure_rust[node] <= 0.0:
            raise AssertionError(
                f"contact {name}: Rust nodal contact pressure missing at active slave node {node}"
            )

    reaction_rust = np.asarray(exported["reaction_sum"], dtype=float)
    expected_reaction = np.array(
        [python["reaction_sum"][0], python["reaction_sum"][1], 0.0]
    )
    reaction_diff = _assert_contact_close(
        reaction_rust,
        expected_reaction,
        CONTACT_REACTION_RTOL,
        CONTACT_REACTION_ATOL,
        f"contact {name} reaction_sum",
    )
    # Independent equilibrium: reaction_sum + f_total = 0.
    f_total = np.array(
        [
            python["f_ext"].reshape(reference.n_nodes, 2)[:, 0].sum(),
            python["f_ext"].reshape(reference.n_nodes, 2)[:, 1].sum(),
        ]
    )
    _assert_contact_close(
        python["reaction_sum"] + f_total,
        np.zeros(2),
        CONTACT_REACTION_RTOL,
        CONTACT_REACTION_ATOL,
        f"contact {name} Python reaction equilibrium",
    )
    if float(report["equilibrium_rel_error"]) > CONTACT_EQUILIBRIUM_ATOL:
        raise AssertionError(
            f"contact {name}: equilibrium_rel_error={report['equilibrium_rel_error']:.3e} "
            f"exceeds {CONTACT_EQUILIBRIUM_ATOL:.3e}"
        )

    load_steps = report.get("load_steps")
    contact_steps = contact_summary.get("load_steps")
    if not isinstance(load_steps, list) or not isinstance(contact_steps, list):
        raise AssertionError(f"contact {name}: report missing load step arrays")
    if len(load_steps) != len(contact_steps) or not load_steps:
        raise AssertionError(
            f"contact {name}: contact load steps must align non-empty with load_steps"
        )
    step_penetration_diff = 0.0
    for step, contact_step in zip(load_steps, contact_steps):
        factor = float(step["load_factor"])
        if factor <= 0.0:
            raise AssertionError(f"contact {name}: non-positive load factor {factor}")
        if int(contact_step["n_active_contacts"]) != python["n_active_contacts"]:
            raise AssertionError(
                f"contact {name}: step active count mismatch at lambda={factor}: "
                f"Rust={contact_step['n_active_contacts']} Python={python['n_active_contacts']}"
            )
        expected_penetration = float(python["max_penetration"]) * factor
        step_diff = _assert_contact_close(
            contact_step["max_penetration"],
            expected_penetration,
            CONTACT_LOAD_STEP_RTOL,
            CONTACT_LOAD_STEP_ATOL,
            f"contact {name} step penetration at lambda={factor}",
        )
        step_penetration_diff = max(step_penetration_diff, step_diff)
    if exported.get("contact") != contact_summary:
        raise AssertionError(f"contact {name}: JSON contact summary != CLI report")
    if int(contact_summary["n_active_contacts"]) == 0:
        raise AssertionError(f"contact {name}: expected active contact points")

    print(
        f"[CONTACT-{name.upper()}] k_n={k_n:.6g} "
        f"active={contact_summary['n_active_contacts']} "
        f"max_pen={contact_summary['max_penetration']:.6e} "
        f"u_diff={u_diff:.3e} pressure_diff={pressure_diff:.3e} "
        f"pen_diff={penetration_diff:.3e} reaction_diff={reaction_diff:.3e} "
        f"step_pen_diff={step_penetration_diff:.3e}"
    )


def run_contact_oracles(binary: Path, workdir: Path) -> None:
    # Explicit penalty compression patch with prescribed top displacement.
    run_contact_cli_oracle_case(
        binary,
        workdir,
        name="explicit",
        penalty_stiffness=CONTACT_EXPLICIT_PENALTY,
        delta=CONTACT_PRESCRIBED_DELTA,
    )
    # Automatic penalty formula k_n = 10 * E_ref / h_ref with E_ref=E, h_ref=1.
    run_contact_cli_oracle_case(
        binary,
        workdir,
        name="auto",
        penalty_stiffness=None,
        delta=CONTACT_PRESCRIBED_DELTA,
    )
    # Nodal-force compression patch giving non-zero reaction_sum.
    run_contact_cli_oracle_case(
        binary,
        workdir,
        name="force",
        penalty_stiffness=CONTACT_EXPLICIT_PENALTY,
        delta=0.0,
        nodal_forces_2d=[
            (6, 1, CONTACT_NODAL_FORCE_Y),
            (7, 1, CONTACT_NODAL_FORCE_Y),
        ],
    )


def main() -> int:
    self_check_unit_square()
    subprocess.run(["cargo", "build", "--release"], cwd=ROOT, check=True)
    binary = ROOT / "target" / "release" / "rust-fem"
    with tempfile.TemporaryDirectory(prefix="rust-fem-oracle-") as tmp:
        workdir = Path(tmp)
        run_case(binary, workdir, "q4")
        run_case(binary, workdir, "tri3")
        probe = compile_rust_probe(workdir)
        run_j2_cyclic_oracle(probe)
        run_j2_cli_uniform_oracle(binary, workdir)
        run_neo_api_oracle(probe)
        run_neo_cli_uniaxial_oracle(binary, workdir)
        run_phase_field_material_oracle(probe)
        run_phase_field_cli_notch_oracle(binary, workdir)
        run_phase_field_cli_compression_oracle(binary, workdir)
        run_shell_membrane_patch_oracle(binary, workdir)
        run_shell_bending_patch_oracle(binary, workdir)
        run_shell_plate_pressure_oracle(binary, workdir)
        run_shell_cantilever_nodal_force_oracle(binary, workdir)
        run_contact_oracles(binary, workdir)
    print(
        "PASS: Python cross-oracle matches rust-fem within explicit tolerances "
        "(linear Q4/Tri3, J2 cyclic/uniform, Neo-Hookean uniaxial, "
        "phase-field material/notch/compression, shell patch/plate/cantilever, "
        "contact explicit/auto/force)."
    )
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception:
        import traceback
        traceback.print_exc()
        sys.exit(1)
