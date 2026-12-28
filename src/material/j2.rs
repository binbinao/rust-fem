//! Small-strain rate-independent J2 (von Mises) plasticity with linear
//! isotropic hardening.
//!
//! The return map is evaluated in full 3D Voigt space:
//! `[ε_xx, ε_yy, ε_zz, γ_xy, γ_yz, γ_zx]` with engineering shear strain.
//! `PlaneStrain` enforces `ε_zz = γ_yz = γ_zx = 0`, tracks out-of-plane plastic
//! strain, retains `σ_zz`, and exposes the active 3-component stress/tangent.

use nalgebra::DMatrix;

use super::{
    ElasticityKind, lame_lambda, shear_modulus, validate_elastic_constants, von_mises_stress,
};
use crate::error::{FemError, FemResult};

const ACTIVE_PLANE_STRAIN: [usize; 3] = [0, 1, 3];

/// Committed small-strain internal state for [`J2Plasticity`].
///
/// `plastic_strain` uses the full 3D Voigt convention with engineering shear
/// components (`γ_p = 2 ε_p`). `equivalent_plastic_strain` is the accumulated
/// effective plastic strain.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct J2State {
    pub plastic_strain: [f64; 6],
    pub equivalent_plastic_strain: f64,
}

/// Material-point response produced by [`J2Plasticity::update`].
#[derive(Debug, Clone, PartialEq)]
pub struct J2PointResult {
    /// Stress in the active Voigt dimension (3 for PlaneStrain, 6 for 3D).
    pub stress: Vec<f64>,
    /// Full 3D Cauchy stress including `σ_zz` for PlaneStrain.
    pub stress_3d: [f64; 6],
    /// Consistent algorithmic tangent in the active dimension.
    pub tangent: DMatrix<f64>,
    /// Updated internal state for the trial strain.
    pub state: J2State,
}

/// J2 plasticity with linear isotropic hardening:
/// `σ_y(ε̄_p) = yield_stress + hardening_modulus * ε̄_p`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct J2Plasticity {
    pub youngs_modulus: f64,
    pub poisson_ratio: f64,
    pub kind: ElasticityKind,
    pub yield_stress: f64,
    pub hardening_modulus: f64,
}

impl J2Plasticity {
    pub fn new(
        youngs_modulus: f64,
        poisson_ratio: f64,
        kind: ElasticityKind,
        yield_stress: f64,
        hardening_modulus: f64,
    ) -> FemResult<Self> {
        if matches!(kind, ElasticityKind::PlaneStress | ElasticityKind::Shell) {
            return Err(FemError::InvalidMaterial(
                "J2Plasticity does not support PlaneStress or Shell; use PlaneStrain or ThreeDimensional"
                    .into(),
            ));
        }
        validate_elastic_constants(youngs_modulus, poisson_ratio, kind)?;
        if !yield_stress.is_finite() || yield_stress <= 0.0 {
            return Err(FemError::InvalidMaterial(format!(
                "J2 yield stress must be finite and positive, got {yield_stress}"
            )));
        }
        if !hardening_modulus.is_finite() || hardening_modulus < 0.0 {
            return Err(FemError::InvalidMaterial(format!(
                "J2 hardening modulus must be finite and non-negative, got {hardening_modulus}"
            )));
        }
        Ok(Self {
            youngs_modulus,
            poisson_ratio,
            kind,
            yield_stress,
            hardening_modulus,
        })
    }

    pub fn strain_dim(&self) -> usize {
        match self.kind {
            ElasticityKind::PlaneStrain => 3,
            ElasticityKind::ThreeDimensional => 6,
            ElasticityKind::PlaneStress | ElasticityKind::Shell => 0,
        }
    }

    /// Radial return mapping with algorithmic consistent tangent.
    ///
    /// `strain` is the total strain in the active Voigt dimension and `state`
    /// is the committed (pre-step) internal state. The returned state is a
    /// new trial state; callers commit it only after the load step converges.
    pub fn update(&self, strain: &[f64], state: &J2State) -> FemResult<J2PointResult> {
        let dim = self.strain_dim();
        if strain.len() != dim {
            return Err(FemError::InvalidMaterial(format!(
                "J2Plasticity expected {dim} strain components for {:?}, got {}",
                self.kind,
                strain.len()
            )));
        }
        if strain.iter().any(|value| !value.is_finite()) {
            return Err(FemError::InvalidMaterial(
                "J2Plasticity strain contains a non-finite value".into(),
            ));
        }
        if state.plastic_strain.iter().any(|value| !value.is_finite()) {
            return Err(FemError::InvalidMaterial(
                "J2Plasticity state plastic_strain contains a non-finite value".into(),
            ));
        }
        if !state.equivalent_plastic_strain.is_finite() || state.equivalent_plastic_strain < 0.0 {
            return Err(FemError::InvalidMaterial(format!(
                "J2Plasticity equivalent_plastic_strain must be finite and non-negative, got {}",
                state.equivalent_plastic_strain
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
            ElasticityKind::PlaneStress | ElasticityKind::Shell => {
                return Err(FemError::InvalidMaterial(
                    "J2Plasticity does not support PlaneStress or Shell".into(),
                ));
            }
        }

        let shear_g = shear_modulus(self.youngs_modulus, self.poisson_ratio);
        let lambda = lame_lambda(self.youngs_modulus, self.poisson_ratio);
        let elastic = elastic_matrix_3d(lambda, shear_g);

        let mut elastic_strain = [0.0; 6];
        for (slot, (total_value, plastic)) in elastic_strain
            .iter_mut()
            .zip(total.iter().zip(state.plastic_strain.iter()))
        {
            *slot = total_value - plastic;
        }
        let trial_stress = mat_vec_6(&elastic, &elastic_strain);
        if trial_stress.iter().any(|value| !value.is_finite()) {
            return Err(FemError::InvalidMaterial(
                "J2Plasticity trial stress is non-finite".into(),
            ));
        }

        let mean = (trial_stress[0] + trial_stress[1] + trial_stress[2]) / 3.0;
        let deviatoric = [
            trial_stress[0] - mean,
            trial_stress[1] - mean,
            trial_stress[2] - mean,
            trial_stress[3],
            trial_stress[4],
            trial_stress[5],
        ];
        let q_trial = von_mises_stress(
            deviatoric[0],
            deviatoric[1],
            deviatoric[2],
            deviatoric[3],
            deviatoric[4],
            deviatoric[5],
        );
        if !q_trial.is_finite() {
            return Err(FemError::InvalidMaterial(
                "J2Plasticity trial von Mises stress is non-finite".into(),
            ));
        }
        let yield_old =
            self.yield_stress + self.hardening_modulus * state.equivalent_plastic_strain;
        let yield_function = q_trial - yield_old;

        if yield_function <= 0.0 {
            return self.finish(trial_stress, elastic, *state);
        }
        if q_trial <= 0.0 {
            return Err(FemError::InvalidMaterial(format!(
                "J2Plasticity trial von Mises stress is invalid: {q_trial}"
            )));
        }

        let denom = 3.0 * shear_g + self.hardening_modulus;
        let delta_lambda = yield_function / denom;
        let flow_factor = 1.5 * delta_lambda / q_trial;
        let plastic_increment = [
            flow_factor * deviatoric[0],
            flow_factor * deviatoric[1],
            flow_factor * deviatoric[2],
            2.0 * flow_factor * deviatoric[3],
            2.0 * flow_factor * deviatoric[4],
            2.0 * flow_factor * deviatoric[5],
        ];

        let mut stress_3d = [0.0; 6];
        let stress_reduction = mat_vec_6(&elastic, &plastic_increment);
        for ((slot, trial), reduction) in stress_3d
            .iter_mut()
            .zip(trial_stress.iter())
            .zip(stress_reduction.iter())
        {
            *slot = trial - reduction;
        }

        let mut new_state = *state;
        for (slot, increment) in new_state
            .plastic_strain
            .iter_mut()
            .zip(plastic_increment.iter())
        {
            *slot += increment;
        }
        new_state.equivalent_plastic_strain += delta_lambda;
        if new_state
            .plastic_strain
            .iter()
            .any(|value| !value.is_finite())
            || !new_state.equivalent_plastic_strain.is_finite()
        {
            return Err(FemError::InvalidMaterial(
                "J2Plasticity updated state is non-finite".into(),
            ));
        }

        // Consistent algorithmic tangent in full 3D Voigt space:
        // D_alg = D - (3 Δλ / (2 q)) * (D M P D) - (1/(3G+H) - Δλ/q) * v v^T
        // where P is the stress deviatoric projector, M = diag(1,1,1,2,2,2),
        // g = (3/(2q)) M s is the Voigt flow direction, and v = D g = 3G s / q.
        let g_flow = [
            1.5 * deviatoric[0] / q_trial,
            1.5 * deviatoric[1] / q_trial,
            1.5 * deviatoric[2] / q_trial,
            3.0 * deviatoric[3] / q_trial,
            3.0 * deviatoric[4] / q_trial,
            3.0 * deviatoric[5] / q_trial,
        ];
        let v = mat_vec_6(&elastic, &g_flow);
        let coeff_a = 1.5 * delta_lambda / q_trial;
        let coeff_b = 1.0 / denom - delta_lambda / q_trial;
        let g_sq = shear_g * shear_g;

        let mut tangent_3d = [[0.0; 6]; 6];
        for i in 0..6 {
            for j in 0..6 {
                let dmpd = if i < 3 && j < 3 {
                    4.0 * g_sq * ((if i == j { 1.0 } else { 0.0 }) - 1.0 / 3.0)
                } else if i >= 3 && j >= 3 && i == j {
                    2.0 * g_sq
                } else {
                    0.0
                };
                tangent_3d[i][j] = elastic[i][j] - coeff_a * dmpd - coeff_b * v[i] * v[j];
            }
        }

        self.finish(stress_3d, tangent_3d, new_state)
    }

    fn finish(
        &self,
        stress_3d: [f64; 6],
        tangent_3d: [[f64; 6]; 6],
        state: J2State,
    ) -> FemResult<J2PointResult> {
        if stress_3d.iter().any(|value| !value.is_finite()) {
            return Err(FemError::InvalidMaterial(
                "J2Plasticity stress is non-finite".into(),
            ));
        }
        if tangent_3d.iter().flatten().any(|value| !value.is_finite()) {
            return Err(FemError::InvalidMaterial(
                "J2Plasticity tangent is non-finite".into(),
            ));
        }
        let dim = self.strain_dim();
        let active: Vec<usize> = match self.kind {
            ElasticityKind::PlaneStrain => ACTIVE_PLANE_STRAIN.to_vec(),
            ElasticityKind::ThreeDimensional => (0..6).collect(),
            ElasticityKind::PlaneStress | ElasticityKind::Shell => {
                return Err(FemError::InvalidMaterial(
                    "J2Plasticity does not support PlaneStress or Shell".into(),
                ));
            }
        };
        let mut stress = Vec::with_capacity(dim);
        let mut flat_tangent = Vec::with_capacity(dim * dim);
        for &row in &active {
            stress.push(stress_3d[row]);
            for &col in &active {
                flat_tangent.push(tangent_3d[row][col]);
            }
        }
        Ok(J2PointResult {
            stress,
            stress_3d,
            tangent: DMatrix::from_row_slice(dim, dim, &flat_tangent),
            state,
        })
    }
}

fn elastic_matrix_3d(lambda: f64, shear_g: f64) -> [[f64; 6]; 6] {
    let mut matrix = [[0.0; 6]; 6];
    for (i, row) in matrix.iter_mut().enumerate().take(3) {
        for (j, value) in row.iter_mut().enumerate().take(3) {
            *value = lambda + if i == j { 2.0 * shear_g } else { 0.0 };
        }
    }
    for (i, row) in matrix.iter_mut().enumerate().skip(3) {
        row[i] = shear_g;
    }
    matrix
}

fn mat_vec_6(matrix: &[[f64; 6]; 6], vector: &[f64; 6]) -> [f64; 6] {
    let mut out = [0.0; 6];
    for (slot, row) in out.iter_mut().zip(matrix.iter()) {
        let mut value = 0.0;
        for (entry, component) in row.iter().zip(vector.iter()) {
            value += entry * component;
        }
        *slot = value;
    }
    out
}
