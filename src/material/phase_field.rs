//! AT2 phase-field fracture material point model with a volumetric-deviatoric
//! energy split.
//!
//! The strain energy is split into tensile/degraded and compressive/undegraded
//! parts:
//!
//! - `psi+ = kappa / 2 * <tr(eps)>_+^2 + mu * ||dev(eps)||^2`
//! - `psi- = kappa / 2 * <tr(eps)>_-^2`
//!
//! with degradation `g(d) = (1 - d)^2 + k_res` and history field
//! `H = max(H_old, psi+)`.

use super::{ElasticityKind, shear_modulus, validate_elastic_constants};

use crate::error::{FemError, FemResult};
use nalgebra::DMatrix;

const ACTIVE_PLANE_STRAIN: [usize; 3] = [0, 1, 3];

/// Committed history state at one integration point.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PhaseFieldState {
    /// Maximum tensile driving energy `psi+` observed so far.
    pub history: f64,
}

/// Material-point response produced by [`PhaseFieldAT2::update`].
#[derive(Debug, Clone, PartialEq)]
pub struct PhaseFieldPointResult {
    /// Stress in the active Voigt dimension (3 for PlaneStrain, 6 for 3D).
    pub stress: Vec<f64>,
    /// Full 3D Cauchy stress including `sigma_zz` for PlaneStrain.
    pub stress_3d: [f64; 6],
    /// Degraded tensile/deviatoric energy `psi+` at this strain.
    pub psi_plus: f64,
    /// Undegraded compressive volumetric energy `psi-` at this strain.
    pub psi_minus: f64,
    /// Degradation function value `g(d)`.
    pub degradation: f64,
    /// Updated history state (monotonically non-decreasing history field).
    pub state: PhaseFieldState,
}

/// Small-strain AT2 phase-field fracture material for a linear elastic continuum.
///
/// Supports `PlaneStrain` and `ThreeDimensional`; `PlaneStress` is rejected.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhaseFieldAT2 {
    pub youngs_modulus: f64,
    pub poisson_ratio: f64,
    pub kind: ElasticityKind,
    pub critical_energy_release_rate: f64,
    pub length_scale: f64,
    pub residual_stiffness: f64,
}

impl PhaseFieldAT2 {
    pub fn new(
        youngs_modulus: f64,
        poisson_ratio: f64,
        kind: ElasticityKind,
        critical_energy_release_rate: f64,
        length_scale: f64,
        residual_stiffness: f64,
    ) -> FemResult<Self> {
        if matches!(kind, ElasticityKind::PlaneStress) {
            return Err(FemError::InvalidMaterial(
                "PhaseFieldAT2 does not support PlaneStress; use PlaneStrain or ThreeDimensional"
                    .into(),
            ));
        }
        validate_elastic_constants(youngs_modulus, poisson_ratio, kind)?;
        if !critical_energy_release_rate.is_finite() || critical_energy_release_rate <= 0.0 {
            return Err(FemError::InvalidMaterial(format!(
                "phase-field critical_energy_release_rate must be finite and positive, got {critical_energy_release_rate}"
            )));
        }
        if !length_scale.is_finite() || length_scale <= 0.0 {
            return Err(FemError::InvalidMaterial(format!(
                "phase-field length_scale must be finite and positive, got {length_scale}"
            )));
        }
        if !residual_stiffness.is_finite() || residual_stiffness <= 0.0 || residual_stiffness >= 1.0
        {
            return Err(FemError::InvalidMaterial(format!(
                "phase-field residual_stiffness must satisfy 0 < k < 1, got {residual_stiffness}"
            )));
        }
        Ok(Self {
            youngs_modulus,
            poisson_ratio,
            kind,
            critical_energy_release_rate,
            length_scale,
            residual_stiffness,
        })
    }

    pub fn strain_dim(&self) -> usize {
        match self.kind {
            ElasticityKind::PlaneStrain => 3,
            ElasticityKind::ThreeDimensional => 6,
            ElasticityKind::PlaneStress => 0,
        }
    }

    /// Quadratic degradation `g(d) = (1 - d)^2 + k_res`.
    pub fn degradation(&self, damage: f64) -> f64 {
        (1.0 - damage).powi(2) + self.residual_stiffness
    }

    /// Derivative `g'(d) = -2 (1 - d)`.
    pub fn degradation_derivative(&self, damage: f64) -> f64 {
        -2.0 * (1.0 - damage)
    }

    /// Consistent mechanical tangent `d stress / d strain` for fixed damage.
    ///
    /// The volumetric-deviatoric split makes the tangent piecewise linear:
    /// tensile volumetric strain uses `g(d) * kappa`, compressive volumetric
    /// strain uses undegraded `kappa`, and the deviatoric part always uses
    /// `g(d) * mu`. The returned matrix is symmetric positive definite for
    /// `0 < = damage <= 1` and `k_res > 0`.
    pub fn tangent(&self, strain: &[f64], damage: f64) -> FemResult<DMatrix<f64>> {
        let dim = self.strain_dim();
        if strain.len() != dim {
            return Err(FemError::InvalidMaterial(format!(
                "PhaseFieldAT2 expected {dim} strain components for {:?}, got {}",
                self.kind,
                strain.len()
            )));
        }
        if strain.iter().any(|value| !value.is_finite()) {
            return Err(FemError::InvalidMaterial(
                "PhaseFieldAT2 strain contains a non-finite value".into(),
            ));
        }
        if !damage.is_finite() || !(0.0..=1.0).contains(&damage) {
            return Err(FemError::InvalidMaterial(format!(
                "PhaseFieldAT2 damage must be finite and in [0, 1], got {damage}"
            )));
        }

        let mut total = [0.0_f64; 6];
        match self.kind {
            ElasticityKind::PlaneStrain => {
                total[0] = strain[0];
                total[1] = strain[1];
                total[3] = strain[2];
            }
            ElasticityKind::ThreeDimensional => total.copy_from_slice(strain),
            ElasticityKind::PlaneStress => {
                return Err(FemError::InvalidMaterial(
                    "PhaseFieldAT2 does not support PlaneStress".into(),
                ));
            }
        }

        let shear = shear_modulus(self.youngs_modulus, self.poisson_ratio);
        let bulk = self.youngs_modulus / (3.0 * (1.0 - 2.0 * self.poisson_ratio));
        let g = self.degradation(damage);
        let trace = total[0] + total[1] + total[2];
        let effective_bulk = if trace > 0.0 { g * bulk } else { bulk };
        let degraded_shear = g * shear;
        let dev_factor = 2.0 * degraded_shear;

        let normal_entry = |i: usize, j: usize| {
            effective_bulk + dev_factor * ((if i == j { 1.0 } else { 0.0 }) - 1.0 / 3.0)
        };

        let matrix = match self.kind {
            ElasticityKind::PlaneStrain => DMatrix::from_row_slice(
                3,
                3,
                &[
                    normal_entry(0, 0),
                    normal_entry(0, 1),
                    0.0,
                    normal_entry(1, 0),
                    normal_entry(1, 1),
                    0.0,
                    0.0,
                    0.0,
                    degraded_shear,
                ],
            ),
            ElasticityKind::ThreeDimensional => {
                let mut values = vec![0.0_f64; 36];
                for i in 0..3 {
                    for j in 0..3 {
                        values[i * 6 + j] = normal_entry(i, j);
                    }
                }
                values[3 * 6 + 3] = degraded_shear;
                values[4 * 6 + 4] = degraded_shear;
                values[5 * 6 + 5] = degraded_shear;
                DMatrix::from_row_slice(6, 6, &values)
            }
            ElasticityKind::PlaneStress => {
                return Err(FemError::InvalidMaterial(
                    "PhaseFieldAT2 does not support PlaneStress".into(),
                ));
            }
        };
        Ok(matrix)
    }

    /// Evaluate stress, split energies, and updated history at one material point.
    ///
    /// `damage` is the current phase-field variable and must lie in `[0, 1]`.
    /// `state` is the committed pre-step history; the returned state is a new
    /// trial state whose history is `max(state.history, psi+)`.
    pub fn update(
        &self,
        strain: &[f64],
        damage: f64,
        state: &PhaseFieldState,
    ) -> FemResult<PhaseFieldPointResult> {
        let dim = self.strain_dim();
        if strain.len() != dim {
            return Err(FemError::InvalidMaterial(format!(
                "PhaseFieldAT2 expected {dim} strain components for {:?}, got {}",
                self.kind,
                strain.len()
            )));
        }
        if strain.iter().any(|value| !value.is_finite()) {
            return Err(FemError::InvalidMaterial(
                "PhaseFieldAT2 strain contains a non-finite value".into(),
            ));
        }
        if !damage.is_finite() || !(0.0..=1.0).contains(&damage) {
            return Err(FemError::InvalidMaterial(format!(
                "PhaseFieldAT2 damage must be finite and in [0, 1], got {damage}"
            )));
        }
        if !state.history.is_finite() || state.history < 0.0 {
            return Err(FemError::InvalidMaterial(format!(
                "PhaseFieldAT2 history must be finite and non-negative, got {}",
                state.history
            )));
        }

        let mut total = [0.0; 6];
        match self.kind {
            ElasticityKind::PlaneStrain => {
                total[0] = strain[0];
                total[1] = strain[1];
                total[3] = strain[2];
            }
            ElasticityKind::ThreeDimensional => total.copy_from_slice(strain),
            ElasticityKind::PlaneStress => {
                return Err(FemError::InvalidMaterial(
                    "PhaseFieldAT2 does not support PlaneStress".into(),
                ));
            }
        }

        let shear_modulus = shear_modulus(self.youngs_modulus, self.poisson_ratio);
        let bulk_modulus = self.youngs_modulus / (3.0 * (1.0 - 2.0 * self.poisson_ratio));

        let trace = total[0] + total[1] + total[2];
        let mean = trace / 3.0;
        let dev_normal = [total[0] - mean, total[1] - mean, total[2] - mean];
        // Voigt shear components are engineering shear strains, so tensor shear
        // is gamma / 2 and ||dev(eps)||^2 carries the factor 2 * (gamma/2)^2.
        let shear_tensor = [0.5 * total[3], 0.5 * total[4], 0.5 * total[5]];
        let dev_norm_sq = dev_normal[0] * dev_normal[0]
            + dev_normal[1] * dev_normal[1]
            + dev_normal[2] * dev_normal[2]
            + 2.0
                * (shear_tensor[0] * shear_tensor[0]
                    + shear_tensor[1] * shear_tensor[1]
                    + shear_tensor[2] * shear_tensor[2]);

        let trace_plus = trace.max(0.0);
        let trace_minus = trace.min(0.0);
        let psi_plus = 0.5 * bulk_modulus * trace_plus * trace_plus + shear_modulus * dev_norm_sq;
        let psi_minus = 0.5 * bulk_modulus * trace_minus * trace_minus;

        let g = self.degradation(damage);
        let degraded_shear = g * shear_modulus;
        let volumetric_stress = bulk_modulus * (g * trace_plus + trace_minus);

        let mut stress_3d = [0.0; 6];
        stress_3d[0] = volumetric_stress + 2.0 * degraded_shear * dev_normal[0];
        stress_3d[1] = volumetric_stress + 2.0 * degraded_shear * dev_normal[1];
        stress_3d[2] = volumetric_stress + 2.0 * degraded_shear * dev_normal[2];
        stress_3d[3] = degraded_shear * total[3];
        stress_3d[4] = degraded_shear * total[4];
        stress_3d[5] = degraded_shear * total[5];

        if stress_3d.iter().any(|value| !value.is_finite())
            || !psi_plus.is_finite()
            || !psi_minus.is_finite()
        {
            return Err(FemError::InvalidMaterial(
                "PhaseFieldAT2 response is non-finite".into(),
            ));
        }

        let active: Vec<usize> = match self.kind {
            ElasticityKind::PlaneStrain => ACTIVE_PLANE_STRAIN.to_vec(),
            ElasticityKind::ThreeDimensional => (0..6).collect(),
            ElasticityKind::PlaneStress => {
                return Err(FemError::InvalidMaterial(
                    "PhaseFieldAT2 does not support PlaneStress".into(),
                ));
            }
        };
        let stress = active.iter().map(|&row| stress_3d[row]).collect();
        let history = state.history.max(psi_plus);

        Ok(PhaseFieldPointResult {
            stress,
            stress_3d,
            psi_plus,
            psi_minus,
            degradation: g,
            state: PhaseFieldState { history },
        })
    }
}
