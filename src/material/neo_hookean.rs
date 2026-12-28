//! Compressible Neo-Hookean hyperelasticity in Total Lagrangian form:
//!
//! `W = (μ/2)(tr C - 3) - μ ln J + (λ/2)(ln J)^2`,
//! `P = ∂W/∂F = μ F + (λ ln J - μ) F^{-T}`,
//! `σ = (1/J) P F^T`.

use nalgebra::DMatrix;

use super::{ElasticityKind, lame_lambda, shear_modulus, validate_elastic_constants};
use crate::error::{FemError, FemResult};

/// Minimum admissible deformation-gradient determinant.
pub const DET_F_THRESHOLD: f64 = 1e-14;

/// Material-point response from [`NeoHookean::evaluate`].
#[derive(Debug, Clone, PartialEq)]
pub struct NeoHookeanResponse {
    /// First Piola-Kirchhoff stress `P` (row-major `[i][J]`).
    pub pk1: [[f64; 3]; 3],
    /// Cauchy stress `σ = (1/J) P F^T` (row-major `[i][j]`).
    pub cauchy: [[f64; 3]; 3],
    /// Consistent Total Lagrangian tangent `A[(i*3+J), (k*3+L)] = ∂P_iJ/∂F_kL`.
    pub tangent: DMatrix<f64>,
}

/// Compressible Neo-Hookean hyperelastic material.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NeoHookean {
    pub youngs_modulus: f64,
    pub poisson_ratio: f64,
    pub kind: ElasticityKind,
}

impl NeoHookean {
    pub fn new(youngs_modulus: f64, poisson_ratio: f64, kind: ElasticityKind) -> FemResult<Self> {
        if matches!(kind, ElasticityKind::PlaneStress | ElasticityKind::Shell) {
            return Err(FemError::InvalidMaterial(
                "NeoHookean does not support PlaneStress or Shell; use PlaneStrain or ThreeDimensional"
                    .into(),
            ));
        }
        validate_elastic_constants(youngs_modulus, poisson_ratio, kind)?;
        Ok(Self {
            youngs_modulus,
            poisson_ratio,
            kind,
        })
    }

    /// Evaluate first Piola-Kirchhoff stress, Cauchy stress, and consistent
    /// tangent for a full 3D deformation gradient `F` (`F[i][J]`).
    ///
    /// Rejects non-finite gradients and any `det F <= 1e-14` without taking
    /// `abs(det F)`, so orientation-reversing deformations are errors.
    pub fn evaluate(&self, deformation_gradient: &[[f64; 3]; 3]) -> FemResult<NeoHookeanResponse> {
        let f = *deformation_gradient;
        if f.iter().flatten().any(|value| !value.is_finite()) {
            return Err(FemError::InvalidMaterial(
                "NeoHookean deformation gradient contains a non-finite value".into(),
            ));
        }
        let det_f = det_3x3(&f);
        if !det_f.is_finite() || det_f <= DET_F_THRESHOLD {
            return Err(FemError::InvalidMaterial(format!(
                "NeoHookean deformation gradient must have finite det F > {DET_F_THRESHOLD:?}, got det F = {det_f}"
            )));
        }

        let mu = shear_modulus(self.youngs_modulus, self.poisson_ratio);
        let lambda = lame_lambda(self.youngs_modulus, self.poisson_ratio);
        let inv_f = inverse_3x3(&f, det_f);
        let inv_f_t = transpose_3x3(inv_f);
        let ln_j = det_f.ln();
        let c = lambda * ln_j - mu;

        let mut pk1 = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                pk1[i][j] = mu * f[i][j] + c * inv_f_t[i][j];
            }
        }

        let f_t = transpose_3x3(f);
        let p_ft = mul_3x3(pk1, f_t);
        let mut cauchy = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                cauchy[i][j] = p_ft[i][j] / det_f;
            }
        }

        let mut tangent = DMatrix::zeros(9, 9);
        for i in 0..3 {
            for j_ref in 0..3 {
                let row = i * 3 + j_ref;
                for k in 0..3 {
                    for l_ref in 0..3 {
                        let col = k * 3 + l_ref;
                        let delta = if i == k && j_ref == l_ref { mu } else { 0.0 };
                        let value = delta + lambda * inv_f_t[i][j_ref] * inv_f_t[k][l_ref]
                            - c * inv_f_t[i][l_ref] * inv_f_t[k][j_ref];
                        if !value.is_finite() {
                            return Err(FemError::InvalidMaterial(
                                "NeoHookean tangent is non-finite".into(),
                            ));
                        }
                        tangent[(row, col)] = value;
                    }
                }
            }
        }
        if pk1.iter().flatten().any(|value| !value.is_finite())
            || cauchy.iter().flatten().any(|value| !value.is_finite())
        {
            return Err(FemError::InvalidMaterial(
                "NeoHookean stress is non-finite".into(),
            ));
        }

        Ok(NeoHookeanResponse {
            pk1,
            cauchy,
            tangent,
        })
    }

    /// Evaluate plane-strain kinematics by embedding the in-plane deformation
    /// gradient with `F_zz = 1` and zero out-of-plane shear.
    pub fn evaluate_plane_strain(
        &self,
        in_plane_f: &[[f64; 2]; 2],
    ) -> FemResult<NeoHookeanResponse> {
        if self.kind != ElasticityKind::PlaneStrain {
            return Err(FemError::InvalidMaterial(format!(
                "NeoHookean evaluate_plane_strain requires PlaneStrain kind, got {:?}",
                self.kind
            )));
        }
        let f = [
            [in_plane_f[0][0], in_plane_f[0][1], 0.0],
            [in_plane_f[1][0], in_plane_f[1][1], 0.0],
            [0.0, 0.0, 1.0],
        ];
        self.evaluate(&f)
    }

    pub fn pk1_stress(&self, deformation_gradient: &[[f64; 3]; 3]) -> FemResult<[[f64; 3]; 3]> {
        Ok(self.evaluate(deformation_gradient)?.pk1)
    }

    pub fn cauchy_stress(&self, deformation_gradient: &[[f64; 3]; 3]) -> FemResult<[[f64; 3]; 3]> {
        Ok(self.evaluate(deformation_gradient)?.cauchy)
    }

    pub fn consistent_tangent(
        &self,
        deformation_gradient: &[[f64; 3]; 3],
    ) -> FemResult<DMatrix<f64>> {
        Ok(self.evaluate(deformation_gradient)?.tangent)
    }
}

fn det_3x3(f: &[[f64; 3]; 3]) -> f64 {
    f[0][0] * (f[1][1] * f[2][2] - f[1][2] * f[2][1])
        - f[0][1] * (f[1][0] * f[2][2] - f[1][2] * f[2][0])
        + f[0][2] * (f[1][0] * f[2][1] - f[1][1] * f[2][0])
}

fn inverse_3x3(f: &[[f64; 3]; 3], det: f64) -> [[f64; 3]; 3] {
    let a = f[0][0];
    let b = f[0][1];
    let c = f[0][2];
    let d = f[1][0];
    let e = f[1][1];
    let g = f[1][2];
    let h = f[2][0];
    let i = f[2][1];
    let j = f[2][2];
    [
        [
            (e * j - g * i) / det,
            (c * i - b * j) / det,
            (b * g - c * e) / det,
        ],
        [
            (g * h - d * j) / det,
            (a * j - c * h) / det,
            (c * d - a * g) / det,
        ],
        [
            (d * i - e * h) / det,
            (b * h - a * i) / det,
            (a * e - b * d) / det,
        ],
    ]
}

fn transpose_3x3(a: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    [
        [a[0][0], a[1][0], a[2][0]],
        [a[0][1], a[1][1], a[2][1]],
        [a[0][2], a[1][2], a[2][2]],
    ]
}

fn mul_3x3(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    out
}
