//! Isotropic constitutive models: linear elasticity, J2 plasticity, and
//! compressible Neo-Hookean hyperelasticity.
//!
//! # Voigt notation
//! - 2D (`strain_dim() == 3`): strain `[ε_xx, ε_yy, γ_xy]` (`γ_xy = 2 ε_xy`),
//!   stress `[σ_xx, σ_yy, τ_xy]`.
//! - 3D (`strain_dim() == 6`): strain `[ε_xx, ε_yy, ε_zz, γ_xy, γ_yz, γ_zx]`,
//!   stress `[σ_xx, σ_yy, σ_zz, τ_xy, τ_yz, τ_zx]`.

mod j2;
mod neo_hookean;
mod phase_field;

use nalgebra::DMatrix;
use serde::{Deserialize, Serialize};

use crate::error::{FemError, FemResult};

pub use j2::{J2Plasticity, J2PointResult, J2State};
pub use neo_hookean::{NeoHookean, NeoHookeanResponse};
pub use phase_field::{PhaseFieldAT2, PhaseFieldPointResult, PhaseFieldState};

/// Explicit `material.model` discriminator in `case.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub enum MaterialModel {
    #[default]
    LinearElastic,
    J2Plasticity,
    NeoHookean,
    /// Catch-all for unknown `material.model` strings so validation can report
    /// a stable error code instead of failing during JSON parsing.
    Unsupported,
}

impl<'de> Deserialize<'de> for MaterialModel {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Ok(match raw.as_str() {
            "LinearElastic" => Self::LinearElastic,
            "J2Plasticity" => Self::J2Plasticity,
            "NeoHookean" => Self::NeoHookean,
            _ => Self::Unsupported,
        })
    }
}

impl MaterialModel {
    pub fn is_linear_elastic(&self) -> bool {
        matches!(self, Self::LinearElastic)
    }

    pub fn is_nonlinear(&self) -> bool {
        matches!(self, Self::J2Plasticity | Self::NeoHookean)
    }
}

/// Material model resolved from a [`crate::io::MaterialSpec`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ResolvedMaterial {
    LinearElastic(LinearElastic),
    J2Plasticity(J2Plasticity),
    NeoHookean(NeoHookean),
}

/// Dimensionality / kinematic assumption of the elasticity model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum ElasticityKind {
    PlaneStress,
    PlaneStrain,
    ThreeDimensional,
    /// Linear shell material: plane-stress constitutive behavior on a
    /// topological 2D Quad4 surface mesh with 6 DOF/node.
    Shell,
}

pub(crate) fn is_valid_youngs_modulus(youngs_modulus: f64) -> bool {
    youngs_modulus.is_finite() && youngs_modulus > 0.0
}

pub(crate) fn poisson_upper_bound(kind: ElasticityKind) -> f64 {
    match kind {
        ElasticityKind::PlaneStress | ElasticityKind::Shell => 1.0,
        ElasticityKind::PlaneStrain | ElasticityKind::ThreeDimensional => 0.5,
    }
}

pub(crate) fn is_valid_poisson_ratio(poisson_ratio: f64, kind: ElasticityKind) -> bool {
    poisson_ratio.is_finite() && poisson_ratio > -1.0 && poisson_ratio < poisson_upper_bound(kind)
}

pub(crate) fn validate_elastic_constants(
    youngs_modulus: f64,
    poisson_ratio: f64,
    kind: ElasticityKind,
) -> FemResult<()> {
    if !is_valid_youngs_modulus(youngs_modulus) {
        return Err(FemError::InvalidMaterial(format!(
            "Young's modulus must be finite and positive, got {youngs_modulus}"
        )));
    }
    if !poisson_ratio.is_finite() {
        return Err(FemError::InvalidMaterial(format!(
            "Poisson ratio must be finite, got {poisson_ratio}"
        )));
    }
    if !is_valid_poisson_ratio(poisson_ratio, kind) {
        let upper = poisson_upper_bound(kind);
        return Err(FemError::InvalidMaterial(format!(
            "Poisson ratio must be in (-1, {upper}) for {kind:?}, got {poisson_ratio}"
        )));
    }
    Ok(())
}

pub(crate) fn shear_modulus(youngs_modulus: f64, poisson_ratio: f64) -> f64 {
    youngs_modulus / (2.0 * (1.0 + poisson_ratio))
}

pub(crate) fn lame_lambda(youngs_modulus: f64, poisson_ratio: f64) -> f64 {
    youngs_modulus * poisson_ratio / ((1.0 + poisson_ratio) * (1.0 - 2.0 * poisson_ratio))
}

/// Constitutive model interface shared by continuum elements.
pub trait ConstitutiveModel: Send + Sync {
    /// Compute Cauchy/engineering stress from Voigt strain vector.
    ///
    /// # Panics
    /// Panics if `strain.len() != self.strain_dim()`.
    fn stress(&self, strain: &[f64]) -> Vec<f64>;

    /// Material tangent stiffness matrix `D` such that `stress = D * strain`.
    fn tangent(&self) -> DMatrix<f64>;

    /// Length of the Voigt strain/stress vectors (3 for 2D, 6 for 3D).
    fn strain_dim(&self) -> usize;
}

/// Isotropic linear elastic material.
///
/// Deserialization goes through [`LinearElastic::new`] so invalid Young's modulus
/// or Poisson ratio values are rejected at parse time.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct LinearElastic {
    pub youngs_modulus: f64,
    pub poisson_ratio: f64,
    pub kind: ElasticityKind,
}

#[derive(Deserialize)]
struct LinearElasticRaw {
    youngs_modulus: f64,
    poisson_ratio: f64,
    kind: ElasticityKind,
}

impl<'de> Deserialize<'de> for LinearElastic {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = LinearElasticRaw::deserialize(deserializer)?;
        Self::new(raw.youngs_modulus, raw.poisson_ratio, raw.kind).map_err(serde::de::Error::custom)
    }
}

impl LinearElastic {
    pub fn new(youngs_modulus: f64, poisson_ratio: f64, kind: ElasticityKind) -> FemResult<Self> {
        validate_elastic_constants(youngs_modulus, poisson_ratio, kind)?;
        Ok(Self {
            youngs_modulus,
            poisson_ratio,
            kind,
        })
    }

    fn shear_modulus(&self) -> f64 {
        shear_modulus(self.youngs_modulus, self.poisson_ratio)
    }

    fn elasticity_matrix(&self) -> DMatrix<f64> {
        let e = self.youngs_modulus;
        let nu = self.poisson_ratio;
        let g = self.shear_modulus();
        match self.kind {
            ElasticityKind::PlaneStress | ElasticityKind::Shell => {
                let c = e / (1.0 - nu * nu);
                DMatrix::from_row_slice(3, 3, &[c, c * nu, 0.0, c * nu, c, 0.0, 0.0, 0.0, g])
            }
            ElasticityKind::PlaneStrain => {
                let c = e / ((1.0 + nu) * (1.0 - 2.0 * nu));
                let diag = c * (1.0 - nu);
                let off = c * nu;
                DMatrix::from_row_slice(3, 3, &[diag, off, 0.0, off, diag, 0.0, 0.0, 0.0, g])
            }
            ElasticityKind::ThreeDimensional => {
                let lambda = e * nu / ((1.0 + nu) * (1.0 - 2.0 * nu));
                let d_n = 2.0 * g + lambda;
                DMatrix::from_row_slice(
                    6,
                    6,
                    &[
                        d_n, lambda, lambda, 0.0, 0.0, 0.0, lambda, d_n, lambda, 0.0, 0.0, 0.0,
                        lambda, lambda, d_n, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, g, 0.0, 0.0, 0.0, 0.0,
                        0.0, 0.0, g, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, g,
                    ],
                )
            }
        }
    }
}

impl ConstitutiveModel for LinearElastic {
    fn stress(&self, strain: &[f64]) -> Vec<f64> {
        let n = self.strain_dim();
        assert_eq!(
            strain.len(),
            n,
            "strain length ({}) must match strain_dim ({}) for {:?}",
            strain.len(),
            n,
            self.kind
        );
        let d = self.elasticity_matrix();
        let mut out = vec![0.0; n];
        for i in 0..n {
            let mut s = 0.0;
            for j in 0..n {
                s += d[(i, j)] * strain[j];
            }
            out[i] = s;
        }
        out
    }

    fn tangent(&self) -> DMatrix<f64> {
        self.elasticity_matrix()
    }

    fn strain_dim(&self) -> usize {
        match self.kind {
            ElasticityKind::PlaneStress | ElasticityKind::PlaneStrain | ElasticityKind::Shell => 3,
            ElasticityKind::ThreeDimensional => 6,
        }
    }
}

/// Compute the von Mises equivalent stress from full 3D stress components.
///
/// For plane stress pass `szz = tyz = tzx = 0.0`. For plane strain compute
/// `szz = nu * (sxx + syy)` before calling.
pub fn von_mises_stress(sxx: f64, syy: f64, szz: f64, txy: f64, tyz: f64, tzx: f64) -> f64 {
    let j2_term = 0.5 * ((sxx - syy).powi(2) + (syy - szz).powi(2) + (szz - sxx).powi(2))
        + 3.0 * (txy * txy + tyz * tyz + tzx * tzx);
    j2_term.sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::{assert_abs_diff_eq, assert_relative_eq};

    #[test]
    fn rejects_invalid_material_parameters() {
        use ElasticityKind::{PlaneStrain, PlaneStress, ThreeDimensional};

        let invalid = [
            (0.0, 0.3, PlaneStress),
            (-1.0, 0.3, PlaneStress),
            (f64::NAN, 0.3, PlaneStress),
            (f64::INFINITY, 0.3, ThreeDimensional),
            (200_000.0, 0.5, ThreeDimensional),
            (200_000.0, -1.0, ThreeDimensional),
            (200_000.0, 0.6, PlaneStrain),
            (200_000.0, -1.0, PlaneStrain),
            (200_000.0, 1.0, PlaneStress),
            (200_000.0, -1.0, PlaneStress),
            (200_000.0, f64::NAN, PlaneStress),
            (200_000.0, f64::NEG_INFINITY, PlaneStrain),
            (200_000.0, 0.9, ThreeDimensional),
        ];
        for (e, nu, kind) in invalid {
            assert!(
                matches!(
                    LinearElastic::new(e, nu, kind),
                    Err(FemError::InvalidMaterial(_))
                ),
                "expected InvalidMaterial for E={e}, nu={nu}, kind={kind:?}"
            );
        }

        assert!(LinearElastic::new(200_000.0, 0.6, PlaneStress).is_ok());
        assert!(LinearElastic::new(200_000.0, -0.5, ThreeDimensional).is_ok());
        assert!(LinearElastic::new(200_000.0, 0.3, PlaneStrain).is_ok());
    }

    #[test]
    fn isotropic_shear_modulus_and_poisson_response() {
        let e = 210_000.0;
        let nu = 0.3;
        let g = e / (2.0 * (1.0 + nu));
        let gamma_xy = 0.01;

        for kind in [
            ElasticityKind::PlaneStress,
            ElasticityKind::PlaneStrain,
            ElasticityKind::ThreeDimensional,
        ] {
            let mat = LinearElastic::new(e, nu, kind).unwrap();
            let shear_positions: &[usize] = match kind {
                ElasticityKind::PlaneStress
                | ElasticityKind::PlaneStrain
                | ElasticityKind::Shell => &[2],
                ElasticityKind::ThreeDimensional => &[3, 4, 5],
            };
            for &tau_idx in shear_positions {
                let mut strain = vec![0.0; mat.strain_dim()];
                strain[tau_idx] = gamma_xy;
                let stress = mat.stress(&strain);
                assert_relative_eq!(stress[tau_idx], g * gamma_xy, epsilon = 1e-12);
                for (i, &s) in stress.iter().enumerate() {
                    if i != tau_idx {
                        assert_abs_diff_eq!(s, 0.0, epsilon = 1e-12);
                    }
                }
            }
        }
    }

    #[test]
    fn uniaxial_stress_stiffness_diagonal_plane_stress() {
        let e = 200_000.0;
        let nu = 0.25;
        let eps = 1e-4;

        // PlaneStress: uniaxial stress state (sigma_yy = 0) requires eps_yy = -nu * eps_xx.
        let ps = LinearElastic::new(e, nu, ElasticityKind::PlaneStress).unwrap();
        assert_eq!(ps.strain_dim(), 3);
        let s_uni = ps.stress(&[eps, -nu * eps, 0.0]);
        assert_relative_eq!(s_uni[0], e * eps, epsilon = 1e-12);
        assert_abs_diff_eq!(s_uni[1], 0.0, epsilon = 1e-12);
        assert_abs_diff_eq!(s_uni[2], 0.0, epsilon = 1e-12);

        // Pure eps_xx applied to D gives sigma_xx = c * eps_xx and sigma_yy = nu * sigma_xx.
        let c = e / (1.0 - nu * nu);
        let s_pure = ps.stress(&[eps, 0.0, 0.0]);
        assert_relative_eq!(s_pure[0], c * eps, epsilon = 1e-12);
        assert_relative_eq!(s_pure[1], nu * s_pure[0], epsilon = 1e-12);

        // PlaneStrain pure eps_xx: eps_zz = 0 => sigma_zz = nu * (sigma_xx + sigma_yy).
        let pe = LinearElastic::new(e, nu, ElasticityKind::PlaneStrain).unwrap();
        let d_pe = pe.tangent();
        assert_eq!(d_pe.nrows(), 3);
        let s_pe = pe.stress(&[eps, 0.0, 0.0]);
        let c_pe = e * (1.0 - nu) / ((1.0 + nu) * (1.0 - 2.0 * nu));
        assert_relative_eq!(s_pe[0], c_pe * eps, epsilon = 1e-12);
        assert_relative_eq!(s_pe[1], nu / (1.0 - nu) * s_pe[0], epsilon = 1e-12);

        // 3D hydrostatic strain gives isotropic pressure p = K * eps_vol = 3 K eps / 3 * 3.
        let td = LinearElastic::new(e, nu, ElasticityKind::ThreeDimensional).unwrap();
        assert_eq!(td.strain_dim(), 6);
        let k = e / (3.0 * (1.0 - 2.0 * nu));
        let s_hyd = td.stress(&[eps, eps, eps, 0.0, 0.0, 0.0]);
        let p_expected = 3.0 * k * (3.0 * eps) / 3.0;
        for &s in &s_hyd[..3] {
            assert_relative_eq!(s, p_expected, max_relative = 1e-12, epsilon = 1e-9);
        }
        for &tau in &s_hyd[3..] {
            assert_abs_diff_eq!(tau, 0.0, epsilon = 1e-9);
        }
    }

    #[test]
    fn elasticity_matrix_is_symmetric_positive_definite() {
        for kind in [
            ElasticityKind::PlaneStress,
            ElasticityKind::PlaneStrain,
            ElasticityKind::ThreeDimensional,
        ] {
            for nu in [-0.9, 0.0, 0.49] {
                let mat = LinearElastic::new(70_000.0, nu, kind).unwrap();
                let d = mat.tangent();
                assert_eq!(d.nrows(), mat.strain_dim());
                assert_eq!(d.ncols(), mat.strain_dim());

                for i in 0..d.nrows() {
                    for j in 0..d.ncols() {
                        assert_abs_diff_eq!(d[(i, j)], d[(j, i)], epsilon = 1e-10);
                    }
                }

                let eig = d.symmetric_eigen();
                assert!(
                    eig.eigenvalues.iter().all(|&v| v > 0.0),
                    "D not SPD for kind={kind:?}, nu={nu}: eigenvalues {:?}",
                    eig.eigenvalues
                );
            }
        }
    }

    #[test]
    fn stress_matches_tangent_times_strain() {
        for kind in [
            ElasticityKind::PlaneStress,
            ElasticityKind::PlaneStrain,
            ElasticityKind::ThreeDimensional,
        ] {
            let mat = LinearElastic::new(120_000.0, 0.28, kind).unwrap();
            let d = mat.tangent();
            let n = mat.strain_dim();
            let v: Vec<f64> = (0..n)
                .map(|i| 0.001 * (i as f64 + 1.0) * (-1f64).powi(i as i32))
                .collect();
            let s = mat.stress(&v);
            let expected = &d * nalgebra::DVector::from_column_slice(&v);
            assert_eq!(s.len(), n);
            for i in 0..n {
                assert_relative_eq!(s[i], expected[i], epsilon = 1e-9);
            }
        }
    }

    #[test]
    #[should_panic(expected = "strain length")]
    fn stress_panics_on_mismatched_strain_length() {
        let mat = LinearElastic::new(200_000.0, 0.3, ElasticityKind::PlaneStress).unwrap();
        let _ = mat.stress(&[0.1, 0.2]);
    }

    #[test]
    fn von_mises_stress_matches_plane_stress_formula() {
        let (sxx, syy, txy): (f64, f64, f64) = (150.0, -40.0, 35.0);
        let expected = (sxx * sxx - sxx * syy + syy * syy + 3.0 * txy * txy).sqrt();
        let got = von_mises_stress(sxx, syy, 0.0, txy, 0.0, 0.0);
        assert_relative_eq!(got, expected, epsilon = 1e-12);

        // Pure shear: sigma_vm = sqrt(3) * tau.
        let tau = 12.0;
        assert_relative_eq!(
            von_mises_stress(0.0, 0.0, 0.0, tau, 0.0, 0.0),
            3.0_f64.sqrt() * tau,
            epsilon = 1e-12
        );
    }

    #[test]
    fn linear_elastic_deserialize_validates_parameters() {
        let ok: LinearElastic = serde_json::from_str(
            r#"{"youngs_modulus": 200000.0, "poisson_ratio": 0.3, "kind": "PlaneStrain"}"#,
        )
        .unwrap();
        assert_eq!(
            ok,
            LinearElastic::new(200000.0, 0.3, ElasticityKind::PlaneStrain).unwrap()
        );
        let bad_nu = serde_json::from_str::<LinearElastic>(
            r#"{"youngs_modulus": 200000.0, "poisson_ratio": 0.6, "kind": "PlaneStrain"}"#,
        );
        assert!(
            bad_nu.is_err(),
            "nu=0.6 PlaneStrain must fail on deserialize"
        );
        let bad_e = serde_json::from_str::<LinearElastic>(
            r#"{"youngs_modulus": -5.0, "poisson_ratio": 0.3, "kind": "PlaneStress"}"#,
        );
        assert!(bad_e.is_err());
    }

    #[test]
    fn elasticity_kind_serde_pascal_case() {
        assert_eq!(
            serde_json::to_string(&ElasticityKind::PlaneStress).unwrap(),
            "\"PlaneStress\""
        );
        assert_eq!(
            serde_json::to_string(&ElasticityKind::PlaneStrain).unwrap(),
            "\"PlaneStrain\""
        );
        assert_eq!(
            serde_json::to_string(&ElasticityKind::ThreeDimensional).unwrap(),
            "\"ThreeDimensional\""
        );
    }
}
