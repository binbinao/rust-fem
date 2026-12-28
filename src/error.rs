#[derive(Debug, thiserror::Error)]
pub enum FemError {
    #[error("mesh error: {0}")]
    Mesh(String),

    #[error("gmsh parse error: {0}")]
    GmshParse(String),

    #[error("invalid material: {0}")]
    InvalidMaterial(String),

    #[error("negative Jacobian in element {element_id}: det(J) = {det_j}")]
    NegativeJacobian { element_id: usize, det_j: f64 },

    #[error("conflicting constraints at dof {dof}: {v1} vs {v2}")]
    ConflictingConstraint { dof: usize, v1: f64, v2: f64 },

    #[error("missing or insufficient constraint: {0}")]
    MissingConstraint(String),

    #[error("solver failed: {0}")]
    SolverFailed(String),

    #[error(
        "nonlinear solve failed at load factor {load_factor:.6} (iterations={iterations}, cutbacks={cutbacks}, relative_residual={relative_residual:.3e}): {reason}"
    )]
    NonlinearSolveFailed {
        load_factor: f64,
        iterations: usize,
        cutbacks: usize,
        relative_residual: f64,
        reason: String,
    },

    #[error("configuration error: {0}")]
    Config(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

pub type FemResult<T> = Result<T, FemError>;

impl FemError {
    /// Attach a concrete mesh cell ID to an element-local `NegativeJacobian` error
    /// (whose `element_id` field is initialized to `0` inside element kernels).
    pub fn with_element_id(self, element_id: usize) -> Self {
        match self {
            Self::NegativeJacobian { det_j, .. } => Self::NegativeJacobian { element_id, det_j },
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::FemError;

    #[test]
    fn error_variants_display_cleanly() {
        let variants = [
            FemError::Mesh("bad node".into()),
            FemError::GmshParse("bad tag".into()),
            FemError::InvalidMaterial("negative nu".into()),
            FemError::NegativeJacobian {
                element_id: 3,
                det_j: -0.25,
            },
            FemError::ConflictingConstraint {
                dof: 7,
                v1: 0.0,
                v2: 1.0,
            },
            FemError::MissingConstraint("rigid body mode".into()),
            FemError::SolverFailed("non-positive pivot".into()),
            FemError::Config("missing section".into()),
            FemError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "missing file",
            )),
        ];

        for err in &variants {
            let msg = err.to_string();
            assert!(!msg.is_empty(), "Display message must be non-empty");
        }

        assert_eq!(
            FemError::NegativeJacobian {
                element_id: 3,
                det_j: -0.5
            }
            .to_string(),
            "negative Jacobian in element 3: det(J) = -0.5"
        );
        assert_eq!(
            FemError::ConflictingConstraint {
                dof: 7,
                v1: 0.0,
                v2: 1.0
            }
            .to_string(),
            "conflicting constraints at dof 7: 0 vs 1"
        );
    }
}
