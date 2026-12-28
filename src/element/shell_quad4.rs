//! Linear flat-facet Quad4 MITC4 Reissner–Mindlin shell element kernel.
//!
//! # Kinematics and DOF layout
//! Each element has four nodes and six DOFs per node, node-interleaved in
//! global coordinates as `[u_x, u_y, u_z, theta_x, theta_y, theta_z]`.
//! Element-local DOFs use the same ordering in the local frame:
//! `[u, v, w, theta_x, theta_y, theta_z]`.
//!
//! The local frame is built from the element node ordering: the local normal
//! `e_z` is the normalized right-hand-rule diagonal cross product, the local
//! `e_x` axis lies along the projected first edge, and `e_y = e_z x e_x`.
//! Positive [`ShellQuad4::pressure_load`] pressure acts along `e_z`.
//!
//! In local mid-surface coordinates `(x, y)` and thickness coordinate `z`, the
//! Reissner–Mindlin displacement field is
//! `u(x, y, z) = u_0 + z theta_y`, `v(x, y, z) = v_0 - z theta_x`,
//! `w(x, y, z) = w_0`. Membrane and bending strains use 2x2 in-plane Gauss
//! quadrature; transverse shear uses MITC4 assumed covariant strain
//! interpolation at the four edge midpoints; stiffness and resultants are
//! integrated with 3-point Gauss–Legendre through the thickness and shear
//! correction factor `5/6`. A small fixed drilling stabilization penalizes
//! `theta_z - (v_x - u_y) / 2`, which vanishes for all rigid-body modes and
//! for uniform membrane/bending patch fields.

use nalgebra::{DMatrix, DVector, Matrix2, Vector2, Vector3};

use crate::error::FemError;
use crate::material::{
    ConstitutiveModel, ElasticityKind, LinearElastic, shear_modulus, validate_elastic_constants,
};

/// DOFs per shell node: 3 global translations followed by 3 global rotations.
pub const SHELL_DOF_PER_NODE: usize = 6;

/// Total DOFs of one Quad4 shell element.
pub const SHELL_ELEMENT_DOFS: usize = 4 * SHELL_DOF_PER_NODE;

/// Number of in-plane Gauss points per element (2x2 rule).
pub const SHELL_IN_PLANE_GAUSS_POINTS: usize = 4;

/// Number of through-thickness Gauss–Legendre points.
pub const SHELL_THROUGH_THICKNESS_GAUSS_POINTS: usize = 3;

/// Reissner–Mindlin transverse shear correction factor.
pub const SHELL_SHEAR_CORRECTION: f64 = 5.0 / 6.0;

/// Fixed relative drilling stabilization factor (scales with `G * t`).
pub const SHELL_DRILLING_STABILIZATION: f64 = 1.0e-4;

/// Maximum allowed out-of-plane deviation as a fraction of characteristic size.
pub const SHELL_PLANARITY_TOLERANCE: f64 = 1.0e-6;

/// Corner signs `(xi_a, eta_a)` for nodes `(-1,-1), (1,-1), (1,1), (-1,1)`.
const NODE_SIGNS: [(f64, f64); 4] = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];

fn shape_at(xi: f64, eta: f64) -> [f64; 4] {
    let mut n = [0.0; 4];
    for (a, &(s_xi, s_eta)) in NODE_SIGNS.iter().enumerate() {
        n[a] = 0.25 * (1.0 + s_xi * xi) * (1.0 + s_eta * eta);
    }
    n
}

fn dshape_at(xi: f64, eta: f64) -> [[f64; 2]; 4] {
    let mut d = [[0.0; 2]; 4];
    for (a, &(s_xi, s_eta)) in NODE_SIGNS.iter().enumerate() {
        d[a][0] = 0.25 * s_xi * (1.0 + s_eta * eta);
        d[a][1] = 0.25 * s_eta * (1.0 + s_xi * xi);
    }
    d
}

/// Orthonormal flat-facet local frame and projected node coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct ShellFrame {
    /// Element mid-surface origin (arithmetic mean of the four nodes).
    pub origin: [f64; 3],
    /// Local `x` axis in global coordinates (unit length).
    pub ex: [f64; 3],
    /// Local `y` axis in global coordinates (unit length, `ey = ez x ex`).
    pub ey: [f64; 3],
    /// Local `z` normal in global coordinates (right-hand rule from node order).
    pub ez: [f64; 3],
    /// Projected local in-plane coordinates `[x, y]` of each node.
    pub local_coords: [[f64; 2]; 4],
    /// Maximum edge length used as the element characteristic size.
    pub characteristic_size: f64,
    /// Maximum out-of-plane node deviation from the reference plane.
    pub planarity_deviation: f64,
}

impl ShellFrame {
    /// Local positive unit normal `e_z` in global coordinates.
    pub fn normal(&self) -> [f64; 3] {
        self.ez
    }

    /// 24x24 matrix `T` mapping global node-interleaved DOFs to local DOFs
    /// (`d_local = T d_global`).
    pub fn dof_transform_global_to_local(&self) -> DMatrix<f64> {
        let basis = [self.ex, self.ey, self.ez];
        let mut t = DMatrix::<f64>::zeros(SHELL_ELEMENT_DOFS, SHELL_ELEMENT_DOFS);
        for node in 0..4 {
            for block in 0..2 {
                let base = SHELL_DOF_PER_NODE * node + 3 * block;
                for i in 0..3 {
                    for j in 0..3 {
                        t[(base + i, base + j)] = basis[i][j];
                    }
                }
            }
        }
        t
    }

    /// Transform a node-interleaved global 24-DOF vector into local DOFs.
    pub fn global_to_local_dofs(&self, global: &[f64]) -> Result<Vec<f64>, FemError> {
        if global.len() != SHELL_ELEMENT_DOFS {
            return Err(FemError::Config(format!(
                "shell element expects {SHELL_ELEMENT_DOFS} global DOFs, got {}",
                global.len()
            )));
        }
        let basis = [self.ex, self.ey, self.ez];
        let mut local = vec![0.0; SHELL_ELEMENT_DOFS];
        for node in 0..4 {
            for block in 0..2 {
                let base = SHELL_DOF_PER_NODE * node + 3 * block;
                for i in 0..3 {
                    local[base + i] = basis[i][0] * global[base]
                        + basis[i][1] * global[base + 1]
                        + basis[i][2] * global[base + 2];
                }
            }
        }
        Ok(local)
    }

    /// Transform a node-interleaved local 24-DOF vector into global DOFs.
    pub fn local_to_global_dofs(&self, local: &[f64]) -> Result<Vec<f64>, FemError> {
        if local.len() != SHELL_ELEMENT_DOFS {
            return Err(FemError::Config(format!(
                "shell element expects {SHELL_ELEMENT_DOFS} local DOFs, got {}",
                local.len()
            )));
        }
        let mut global = vec![0.0; SHELL_ELEMENT_DOFS];
        for node in 0..4 {
            for block in 0..2 {
                let base = SHELL_DOF_PER_NODE * node + 3 * block;
                for j in 0..3 {
                    global[base + j] = self.ex[j] * local[base]
                        + self.ey[j] * local[base + 1]
                        + self.ez[j] * local[base + 2];
                }
            }
        }
        Ok(global)
    }

    /// Transform a local element stiffness matrix into global coordinates:
    /// `K_global = T^T K_local T`.
    pub fn transform_stiffness_to_global(
        &self,
        ke_local: &DMatrix<f64>,
    ) -> Result<DMatrix<f64>, FemError> {
        if ke_local.nrows() != SHELL_ELEMENT_DOFS || ke_local.ncols() != SHELL_ELEMENT_DOFS {
            return Err(FemError::Config(format!(
                "shell element stiffness must be {SHELL_ELEMENT_DOFS}x{SHELL_ELEMENT_DOFS}, got {}x{}",
                ke_local.nrows(),
                ke_local.ncols()
            )));
        }
        let t = self.dof_transform_global_to_local();
        Ok(t.transpose() * ke_local * &t)
    }
}

/// Build and validate the flat-facet local frame for one Quad4 shell element.
///
/// Rejects wrong coordinate counts and non-finite coordinates with
/// [`FemError::Mesh`], degenerate/zero-area geometry with
/// [`FemError::NegativeJacobian`] (never masking the determinant with `abs`),
/// and warped geometry whose maximum out-of-plane deviation exceeds
/// `1e-6 * characteristic_size` with a structured [`FemError::Mesh`] naming
/// the element id and deviation.
pub fn shell_frame(element_id: usize, coords: &[[f64; 3]]) -> Result<ShellFrame, FemError> {
    if coords.len() != 4 {
        return Err(FemError::Mesh(format!(
            "shell element {element_id}: expected 4 node coordinates, got {}",
            coords.len()
        )));
    }
    for (a, c) in coords.iter().enumerate() {
        if !c.iter().all(|v| v.is_finite()) {
            return Err(FemError::Mesh(format!(
                "shell element {element_id}: node {a} has non-finite coordinates"
            )));
        }
    }
    let p: [Vector3<f64>; 4] = [
        Vector3::from_column_slice(&coords[0]),
        Vector3::from_column_slice(&coords[1]),
        Vector3::from_column_slice(&coords[2]),
        Vector3::from_column_slice(&coords[3]),
    ];

    // Right-hand-rule normal from the quadrilateral diagonals.
    let normal_raw = (p[2] - p[0]).cross(&(p[3] - p[1]));
    let normal_norm = normal_raw.norm();
    if !normal_norm.is_finite() || normal_norm <= 1e-14 {
        return Err(FemError::NegativeJacobian {
            element_id,
            det_j: 0.0,
        });
    }
    let ez = normal_raw / normal_norm;

    let origin = (p[0] + p[1] + p[2] + p[3]) / 4.0;
    let edge = p[1] - p[0];
    let edge_in_plane = edge - ez * edge.dot(&ez);
    let edge_norm = edge_in_plane.norm();
    if !edge_norm.is_finite() || edge_norm <= 1e-14 {
        return Err(FemError::NegativeJacobian {
            element_id,
            det_j: 0.0,
        });
    }
    let ex = edge_in_plane / edge_norm;
    let ey = ez.cross(&ex);

    let mut local_coords = [[0.0; 2]; 4];
    let mut planarity_deviation = 0.0_f64;
    for (a, point) in p.iter().enumerate() {
        let r = point - origin;
        local_coords[a] = [r.dot(&ex), r.dot(&ey)];
        planarity_deviation = planarity_deviation.max(r.dot(&ez).abs());
    }

    let mut characteristic_size = 0.0_f64;
    for a in 0..4 {
        let b = (a + 1) % 4;
        characteristic_size = characteristic_size.max((p[b] - p[a]).norm());
    }
    if !characteristic_size.is_finite() || characteristic_size <= 1e-14 {
        return Err(FemError::NegativeJacobian {
            element_id,
            det_j: 0.0,
        });
    }
    let tolerance = SHELL_PLANARITY_TOLERANCE * characteristic_size;
    if planarity_deviation > tolerance {
        return Err(FemError::Mesh(format!(
            "shell element {element_id} is non-planar: max out-of-plane deviation {planarity_deviation:.6e} exceeds {SHELL_PLANARITY_TOLERANCE:.1e} * characteristic size {characteristic_size:.6e} (tolerance {tolerance:.6e})"
        )));
    }

    let frame = ShellFrame {
        origin: [origin[0], origin[1], origin[2]],
        ex: [ex[0], ex[1], ex[2]],
        ey: [ey[0], ey[1], ey[2]],
        ez: [ez[0], ez[1], ez[2]],
        local_coords,
        characteristic_size,
        planarity_deviation,
    };
    validate_local_jacobians(element_id, &frame.local_coords)?;
    Ok(frame)
}

fn local_jacobian(
    element_id: usize,
    local_coords: &[[f64; 2]; 4],
    dshape: &[[f64; 2]; 4],
) -> Result<(Matrix2<f64>, f64), FemError> {
    let mut j = Matrix2::<f64>::zeros();
    for a in 0..4 {
        for i in 0..2 {
            for k in 0..2 {
                j[(i, k)] += dshape[a][k] * local_coords[a][i];
            }
        }
    }
    let det_j = j[(0, 0)] * j[(1, 1)] - j[(0, 1)] * j[(1, 0)];
    if !det_j.is_finite() || det_j <= 1e-14 {
        return Err(FemError::NegativeJacobian { element_id, det_j });
    }
    Ok((j, det_j))
}

/// Reject concave/bowtie quads whose Jacobian becomes non-positive at a
/// natural corner even when it is positive at all four Gauss points.
fn validate_local_jacobians(
    element_id: usize,
    local_coords: &[[f64; 2]; 4],
) -> Result<(), FemError> {
    for (xi, eta) in NODE_SIGNS {
        local_jacobian(element_id, local_coords, &dshape_at(xi, eta))?;
    }
    let g = 1.0 / 3.0_f64.sqrt();
    for xi in [-g, g] {
        for eta in [-g, g] {
            local_jacobian(element_id, local_coords, &dshape_at(xi, eta))?;
        }
    }
    Ok(())
}

fn validate_shell_inputs(material: &LinearElastic, thickness: f64) -> Result<(), FemError> {
    if material.kind != ElasticityKind::Shell {
        return Err(FemError::Config(format!(
            "shell element requires material.kind = Shell, got {:?}",
            material.kind
        )));
    }
    validate_elastic_constants(
        material.youngs_modulus,
        material.poisson_ratio,
        material.kind,
    )?;
    if !thickness.is_finite() || thickness <= 0.0 {
        return Err(FemError::Config(format!(
            "shell thickness must be finite and positive, got {thickness}"
        )));
    }
    Ok(())
}

fn thickness_quadrature(thickness: f64) -> [(f64, f64); SHELL_THROUGH_THICKNESS_GAUSS_POINTS] {
    let half = 0.5 * thickness;
    let g = (3.0_f64 / 5.0).sqrt();
    [
        (-half * g, half * 5.0 / 9.0),
        (0.0, half * 8.0 / 9.0),
        (half * g, half * 5.0 / 9.0),
    ]
}

fn drilling_modulus(material: &LinearElastic, thickness: f64) -> f64 {
    SHELL_DRILLING_STABILIZATION
        * shear_modulus(material.youngs_modulus, material.poisson_ratio)
        * thickness
}

fn five_dof_constitutive(material: &LinearElastic) -> DMatrix<f64> {
    let d_plane_stress = material.tangent();
    let shear =
        SHELL_SHEAR_CORRECTION * shear_modulus(material.youngs_modulus, material.poisson_ratio);
    let mut d = DMatrix::<f64>::zeros(5, 5);
    for i in 0..3 {
        for j in 0..3 {
            d[(i, j)] = d_plane_stress[(i, j)];
        }
    }
    d[(3, 3)] = shear;
    d[(4, 4)] = shear;
    d
}

/// Covariant transverse shear row `gamma_xi_z` (`axis = 0`) or `gamma_eta_z`
/// (`axis = 1`) evaluated at natural point `(xi, eta)`.
fn covariant_shear_row(
    xi: f64,
    eta: f64,
    axis: usize,
    local_coords: &[[f64; 2]; 4],
) -> [f64; SHELL_ELEMENT_DOFS] {
    let shape = shape_at(xi, eta);
    let dshape = dshape_at(xi, eta);
    let mut x_deriv = 0.0;
    let mut y_deriv = 0.0;
    for a in 0..4 {
        let dn = dshape[a][axis];
        x_deriv += dn * local_coords[a][0];
        y_deriv += dn * local_coords[a][1];
    }
    let mut row = [0.0; SHELL_ELEMENT_DOFS];
    for a in 0..4 {
        let base = SHELL_DOF_PER_NODE * a;
        // gamma_{xi,z} = dw/dxi + x_xi * theta_y - y_xi * theta_x
        // gamma_{eta,z} = dw/deta + x_eta * theta_y - y_eta * theta_x
        row[base + 2] = dshape[a][axis];
        row[base + 3] = -y_deriv * shape[a];
        row[base + 4] = x_deriv * shape[a];
    }
    row
}

/// In-plane Gauss point data for the 2x2 rule.
///
/// The four 2x2 Gauss points all carry unit quadrature weight on
/// `[-1, 1]^2`, so physical integration multiplies integrands by `det_j`
/// alone (no separate weight factor).
#[derive(Debug, Clone, PartialEq)]
struct InPlaneGauss {
    local_coords: [f64; 2],
    det_j: f64,
    shape: [f64; 4],
    b_membrane: DMatrix<f64>,
    b_bending: DMatrix<f64>,
    b_shear: DMatrix<f64>,
    b_drilling: DMatrix<f64>,
}

fn build_in_plane_geometry(
    element_id: usize,
    frame: &ShellFrame,
) -> Result<Vec<InPlaneGauss>, FemError> {
    let g = 1.0 / 3.0_f64.sqrt();
    let local_coords = &frame.local_coords;
    let mut gauss = Vec::with_capacity(SHELL_IN_PLANE_GAUSS_POINTS);
    for xi in [-g, g] {
        for eta in [-g, g] {
            let dshape = dshape_at(xi, eta);
            let (j, det_j) = local_jacobian(element_id, local_coords, &dshape)?;
            let inv_j = j
                .try_inverse()
                .ok_or(FemError::NegativeJacobian { element_id, det_j })?;
            let inv_j_t = inv_j.transpose();

            let shape = shape_at(xi, eta);
            let mut grads = [[0.0; 2]; 4];
            for a in 0..4 {
                let grad = inv_j_t * Vector2::new(dshape[a][0], dshape[a][1]);
                grads[a] = [grad[0], grad[1]];
            }

            let mut b_membrane = DMatrix::<f64>::zeros(3, SHELL_ELEMENT_DOFS);
            let mut b_bending = DMatrix::<f64>::zeros(3, SHELL_ELEMENT_DOFS);
            let mut b_drilling = DMatrix::<f64>::zeros(1, SHELL_ELEMENT_DOFS);
            for a in 0..4 {
                let base = SHELL_DOF_PER_NODE * a;
                let nx = grads[a][0];
                let ny = grads[a][1];

                // Membrane strain [eps_xx, eps_yy, gamma_xy].
                b_membrane[(0, base)] = nx;
                b_membrane[(1, base + 1)] = ny;
                b_membrane[(2, base)] = ny;
                b_membrane[(2, base + 1)] = nx;

                // Bending curvature [kappa_xx, kappa_yy, kappa_xy].
                b_bending[(0, base + 4)] = nx;
                b_bending[(1, base + 3)] = -ny;
                b_bending[(2, base + 4)] = ny;
                b_bending[(2, base + 3)] = -nx;

                // Drilling residual d = theta_z - (v_x - u_y) / 2.
                b_drilling[(0, base)] = 0.5 * ny;
                b_drilling[(0, base + 1)] = -0.5 * nx;
                b_drilling[(0, base + 5)] = shape[a];
            }

            // MITC4 assumed covariant transverse shear from edge midpoints:
            // A = (0,-1) between nodes 1-2, C = (0,+1) between nodes 4-3,
            // D = (-1,0) between nodes 1-4, B = (+1,0) between nodes 2-3.
            let row_a = covariant_shear_row(0.0, -1.0, 0, local_coords);
            let row_c = covariant_shear_row(0.0, 1.0, 0, local_coords);
            let row_d = covariant_shear_row(-1.0, 0.0, 1, local_coords);
            let row_b = covariant_shear_row(1.0, 0.0, 1, local_coords);
            let w_a = 0.5 * (1.0 - eta);
            let w_c = 0.5 * (1.0 + eta);
            let w_d = 0.5 * (1.0 - xi);
            let w_b = 0.5 * (1.0 + xi);
            let mut covariant = DMatrix::<f64>::zeros(2, SHELL_ELEMENT_DOFS);
            for col in 0..SHELL_ELEMENT_DOFS {
                covariant[(0, col)] = w_a * row_a[col] + w_c * row_c[col];
                covariant[(1, col)] = w_d * row_d[col] + w_b * row_b[col];
            }
            // Physical shear = J^{-T} * covariant shear.
            let mut b_shear = DMatrix::<f64>::zeros(2, SHELL_ELEMENT_DOFS);
            for col in 0..SHELL_ELEMENT_DOFS {
                for row in 0..2 {
                    b_shear[(row, col)] = inv_j_t[(row, 0)] * covariant[(0, col)]
                        + inv_j_t[(row, 1)] * covariant[(1, col)];
                }
            }

            gauss.push(InPlaneGauss {
                local_coords: [xi, eta],
                det_j,
                shape,
                b_membrane,
                b_bending,
                b_shear,
                b_drilling,
            });
        }
    }
    Ok(gauss)
}

/// Shared through-thickness constitutive integration for one in-plane Gauss
/// point.
///
/// Builds the 5-row shell strain-displacement matrix
/// `B(z) = [B_membrane + z B_bending; B_shear]` at each 3-point
/// Gauss–Legendre thickness station and invokes `visit(z, wz, d5, &B)` with
/// the depth, station weight, 5x5 shell constitutive matrix and combined
/// strain-displacement matrix. Both stiffness assembly and displacement
/// post-processing use this single integration path.
fn integrate_thickness(
    d5: &DMatrix<f64>,
    thickness: f64,
    gp: &InPlaneGauss,
    mut visit: impl FnMut(f64, f64, &DMatrix<f64>, &DMatrix<f64>),
) {
    let mut b = DMatrix::<f64>::zeros(5, SHELL_ELEMENT_DOFS);
    for (z, wz) in thickness_quadrature(thickness) {
        for row in 0..3 {
            for col in 0..SHELL_ELEMENT_DOFS {
                b[(row, col)] = gp.b_membrane[(row, col)] + z * gp.b_bending[(row, col)];
            }
        }
        for row in 0..2 {
            for col in 0..SHELL_ELEMENT_DOFS {
                b[(3 + row, col)] = gp.b_shear[(row, col)];
            }
        }
        visit(z, wz, d5, &b);
    }
}

#[derive(Debug, Clone, PartialEq)]
struct AssembledShell {
    frame: ShellFrame,
    geometry: Vec<InPlaneGauss>,
    ke_local: DMatrix<f64>,
    ke_global: DMatrix<f64>,
}

fn assemble(
    element_id: usize,
    coords: &[[f64; 3]],
    material: &LinearElastic,
    thickness: f64,
) -> Result<AssembledShell, FemError> {
    validate_shell_inputs(material, thickness)?;
    let frame = shell_frame(element_id, coords)?;
    let geometry = build_in_plane_geometry(element_id, &frame)?;
    let d5 = five_dof_constitutive(material);
    let d_drilling = drilling_modulus(material, thickness);

    let mut ke_local = DMatrix::<f64>::zeros(SHELL_ELEMENT_DOFS, SHELL_ELEMENT_DOFS);
    for gp in &geometry {
        let area_factor = gp.det_j;
        ke_local += gp.b_drilling.transpose() * &gp.b_drilling * (d_drilling * area_factor);
        integrate_thickness(&d5, thickness, gp, |_z, wz, d, b| {
            ke_local += b.transpose() * d * b * (area_factor * wz);
        });
    }
    let ke_global = frame.transform_stiffness_to_global(&ke_local)?;
    Ok(AssembledShell {
        frame,
        geometry,
        ke_local,
        ke_global,
    })
}

/// Gauss-point strain, stress-resultant and energy data for a shell element.
///
/// All strain and resultant fields are expressed in the element local frame.
/// `membrane_resultant` (`N`) and `bending_resultant` (`M`) have Voigt order
/// `[xx, yy, xy]`; `transverse_shear` (`gamma`) and `shear_resultant` (`Q`)
/// have order `[xz, yz]`. `strain_energy_density` is energy per unit
/// mid-surface area, integrated through the thickness and including the
/// drilling stabilization contribution.
#[derive(Debug, Clone, PartialEq)]
pub struct ShellGaussPointData {
    pub local_coords: [f64; 2],
    pub det_j: f64,
    pub membrane_strain: [f64; 3],
    pub bending_curvature: [f64; 3],
    pub transverse_shear: [f64; 2],
    pub membrane_resultant: [f64; 3],
    pub bending_resultant: [f64; 3],
    pub shear_resultant: [f64; 2],
    pub drilling_residual: f64,
    pub strain_energy_density: f64,
}

impl ShellGaussPointData {
    fn zeroed(gp: &InPlaneGauss) -> Self {
        Self {
            local_coords: gp.local_coords,
            det_j: gp.det_j,
            membrane_strain: [0.0; 3],
            bending_curvature: [0.0; 3],
            transverse_shear: [0.0; 2],
            membrane_resultant: [0.0; 3],
            bending_resultant: [0.0; 3],
            shear_resultant: [0.0; 2],
            drilling_residual: 0.0,
            strain_energy_density: 0.0,
        }
    }
}

/// Element-level shell stiffness and Gauss-point data.
///
/// `ke` is the 24x24 node-interleaved global stiffness; `ke_local` is the same
/// stiffness in the element local frame. `gauss` is zeroed by
/// [`ShellQuad4::compute`] and populated for a displacement by
/// [`ShellQuad4::compute_with_displacement`].
#[derive(Debug, Clone, PartialEq)]
pub struct ShellElementResponse {
    pub frame: ShellFrame,
    pub ke: DMatrix<f64>,
    pub ke_local: DMatrix<f64>,
    pub gauss: Vec<ShellGaussPointData>,
    pub strain_energy: f64,
}

/// Linear flat-facet Quad4 MITC4 Reissner–Mindlin shell element.
#[derive(Debug, Clone, Copy, Default)]
pub struct ShellQuad4;

impl ShellQuad4 {
    /// Build and validate the element local frame.
    pub fn frame(&self, element_id: usize, coords: &[[f64; 3]]) -> Result<ShellFrame, FemError> {
        shell_frame(element_id, coords)
    }

    /// Assemble the 24x24 global stiffness and Gauss quadrature data.
    pub fn compute(
        &self,
        element_id: usize,
        coords: &[[f64; 3]],
        material: &LinearElastic,
        thickness: f64,
    ) -> Result<ShellElementResponse, FemError> {
        let assembled = assemble(element_id, coords, material, thickness)?;
        let gauss = assembled
            .geometry
            .iter()
            .map(ShellGaussPointData::zeroed)
            .collect();
        Ok(ShellElementResponse {
            frame: assembled.frame,
            ke: assembled.ke_global,
            ke_local: assembled.ke_local,
            gauss,
            strain_energy: 0.0,
        })
    }

    /// Assemble stiffness and evaluate Gauss strains, stress resultants and
    /// energy for a node-interleaved global displacement/rotation vector.
    pub fn compute_with_displacement(
        &self,
        element_id: usize,
        coords: &[[f64; 3]],
        u_e: &[f64],
        material: &LinearElastic,
        thickness: f64,
    ) -> Result<ShellElementResponse, FemError> {
        if u_e.len() != SHELL_ELEMENT_DOFS {
            return Err(FemError::Config(format!(
                "shell element expects {SHELL_ELEMENT_DOFS} displacement DOFs, got {}",
                u_e.len()
            )));
        }
        let assembled = assemble(element_id, coords, material, thickness)?;
        let u_local = assembled.frame.global_to_local_dofs(u_e)?;
        let u_vec = DVector::from_column_slice(&u_local);

        let d5 = five_dof_constitutive(material);
        let d_drilling = drilling_modulus(material, thickness);

        let mut gauss = Vec::with_capacity(assembled.geometry.len());
        let mut strain_energy = 0.0;
        for gp in &assembled.geometry {
            let eps_m = &gp.b_membrane * &u_vec;
            let kappa = &gp.b_bending * &u_vec;
            let gamma = &gp.b_shear * &u_vec;
            let drilling_residual = (&gp.b_drilling * &u_vec)[0];

            let membrane_strain = [eps_m[0], eps_m[1], eps_m[2]];
            let bending_curvature = [kappa[0], kappa[1], kappa[2]];
            let transverse_shear = [gamma[0], gamma[1]];

            let mut membrane_resultant = [0.0; 3];
            let mut bending_resultant = [0.0; 3];
            let mut shear_resultant = [0.0; 2];
            let mut energy_density = 0.0;

            integrate_thickness(&d5, thickness, gp, |z, wz, d, b| {
                let strain = b * &u_vec;
                let stress = d * &strain;
                for i in 0..3 {
                    membrane_resultant[i] += wz * stress[i];
                    bending_resultant[i] += wz * z * stress[i];
                }
                for i in 0..2 {
                    shear_resultant[i] += wz * stress[3 + i];
                }
                let mut eps_sigma = 0.0;
                for i in 0..5 {
                    eps_sigma += strain[i] * stress[i];
                }
                energy_density += 0.5 * wz * eps_sigma;
            });
            energy_density += 0.5 * d_drilling * drilling_residual * drilling_residual;
            strain_energy += gp.det_j * energy_density;

            gauss.push(ShellGaussPointData {
                local_coords: gp.local_coords,
                det_j: gp.det_j,
                membrane_strain,
                bending_curvature,
                transverse_shear,
                membrane_resultant,
                bending_resultant,
                shear_resultant,
                drilling_residual,
                strain_energy_density: energy_density,
            });
        }

        Ok(ShellElementResponse {
            frame: assembled.frame,
            ke: assembled.ke_global,
            ke_local: assembled.ke_local,
            gauss,
            strain_energy,
        })
    }

    /// Consistent nodal load vector for uniform normal pressure acting along
    /// the element local positive normal `e_z` (right-hand rule from node
    /// ordering). Returns a node-interleaved global 24-DOF load vector with
    /// translational components only.
    pub fn pressure_load(
        &self,
        element_id: usize,
        coords: &[[f64; 3]],
        pressure: f64,
    ) -> Result<Vec<f64>, FemError> {
        if !pressure.is_finite() {
            return Err(FemError::Config(format!(
                "shell pressure must be finite, got {pressure}"
            )));
        }
        let frame = shell_frame(element_id, coords)?;
        let geometry = build_in_plane_geometry(element_id, &frame)?;
        let mut local_load = vec![0.0; SHELL_ELEMENT_DOFS];
        for gp in &geometry {
            for a in 0..4 {
                local_load[SHELL_DOF_PER_NODE * a + 2] += gp.shape[a] * pressure * gp.det_j;
            }
        }
        frame.local_to_global_dofs(&local_load)
    }
}
