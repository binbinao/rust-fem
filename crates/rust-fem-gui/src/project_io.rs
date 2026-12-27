//! File persistence boundary for the GUI's Analysis Case and Mesh loading.

use std::path::Path;

use rust_fem::error::FemError;
use rust_fem::io::CaseConfig;
use rust_fem::mesh::{Mesh, read_gmsh_22};

pub fn load_config(path: &Path) -> Result<CaseConfig, String> {
    CaseConfig::from_file(path)
        .map_err(|error| format!("failed to open Analysis Case '{}': {error}", path.display()))
}

pub fn save_config(config: &CaseConfig, path: &Path) -> Result<(), String> {
    config
        .save_to_file(path)
        .map_err(|error| format!("failed to save Analysis Case '{}': {error}", path.display()))
}

pub fn read_mesh_22(path: &Path) -> Result<Mesh, FemError> {
    read_gmsh_22(path)
}
