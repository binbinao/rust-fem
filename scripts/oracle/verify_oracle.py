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

use rust_fem::material::{ElasticityKind, J2Plasticity, J2State, NeoHookean};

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
    print(
        "PASS: Python cross-oracle matches rust-fem within explicit tolerances "
        "(linear Q4/Tri3, J2 cyclic/uniform, Neo-Hookean uniaxial)."
    )
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception:
        import traceback
        traceback.print_exc()
        sys.exit(1)
