//! File persistence boundary for the GUI's Analysis Case and Mesh loading.

use std::path::Path;

use rust_fem::error::FemError;
use rust_fem::io::CaseConfig;
use rust_fem::material::{ElasticityKind, MaterialModel};
use rust_fem::mesh::{Mesh, read_gmsh_22};

fn unsupported_config_message(config: &CaseConfig, path: &Path) -> Option<String> {
    if config.contact.is_some() {
        return Some(format!(
            "failed to open Analysis Case '{}': contact configuration is not supported by the desktop GUI — contact analyses only support the rust-fem CLI; use the rust-fem CLI to run this Analysis Case",
            path.display()
        ));
    }
    if config.fracture.is_some() {
        return Some(format!(
            "failed to open Analysis Case '{}': fracture configuration (Phase-Field Fracture) is not supported by the desktop GUI — Phase-Field Fracture only supports the rust-fem CLI; use the rust-fem CLI to run this Analysis Case",
            path.display()
        ));
    }
    if config.material.kind == ElasticityKind::Shell || config.shell.is_some() {
        return Some(format!(
            "failed to open Analysis Case '{}': shell configuration (material.kind = \"Shell\") is not supported by the desktop GUI — shell analyses only support the rust-fem CLI; use the rust-fem CLI to run this Analysis Case",
            path.display()
        ));
    }
    let model = config.material.model;
    if model.is_linear_elastic() {
        return None;
    }
    Some(match model {
        MaterialModel::J2Plasticity | MaterialModel::NeoHookean => format!(
            "failed to open Analysis Case '{}': material.model {model:?} is a nonlinear model not supported by the desktop GUI — use the rust-fem CLI to run this Analysis Case",
            path.display()
        ),
        _ => format!(
            "failed to open Analysis Case '{}': material.model is not supported by the desktop GUI — fix material.model or use the rust-fem CLI",
            path.display()
        ),
    })
}

pub fn load_config(path: &Path) -> Result<CaseConfig, String> {
    let config = CaseConfig::from_file(path)
        .map_err(|error| format!("failed to open Analysis Case '{}': {error}", path.display()))?;
    if let Some(message) = unsupported_config_message(&config, path) {
        return Err(message);
    }
    Ok(config)
}

/// Check whether an Analysis Case uses features the desktop GUI cannot edit or
/// solve (contact configurations, nonlinear materials, Phase-Field Fracture, or
/// shell analyses), without touching any GUI or project state.
///
/// Unreadable or malformed files are ignored here so the normal open path owns
/// their diagnostics.
pub(crate) fn reject_unsupported_config(path: &Path) -> Result<(), String> {
    let Ok(config) = CaseConfig::from_file(path) else {
        return Ok(());
    };
    match unsupported_config_message(&config, path) {
        Some(message) => Err(message),
        None => Ok(()),
    }
}

pub fn save_config(config: &CaseConfig, path: &Path) -> Result<(), String> {
    config
        .save_to_file(path)
        .map_err(|error| format!("failed to save Analysis Case '{}': {error}", path.display()))
}

pub fn read_mesh_22(path: &Path) -> Result<Mesh, FemError> {
    read_gmsh_22(path)
}
