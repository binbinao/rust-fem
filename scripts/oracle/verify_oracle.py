#!/usr/bin/env python3
"""Independent Python cross-oracle verification for rust-fem (Q4 and Tri3).

Run from repository root:
    uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py
"""

from __future__ import annotations

import json
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np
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


def main() -> int:
    self_check_unit_square()
    subprocess.run(["cargo", "build", "--release"], cwd=ROOT, check=True)
    binary = ROOT / "target" / "release" / "rust-fem"
    with tempfile.TemporaryDirectory(prefix="rust-fem-oracle-") as tmp:
        workdir = Path(tmp)
        run_case(binary, workdir, "q4")
        run_case(binary, workdir, "tri3")
    print("PASS: Python cross-oracle matches rust-fem within 1e-8 tolerance.")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception:
        import traceback
        traceback.print_exc()
        sys.exit(1)
