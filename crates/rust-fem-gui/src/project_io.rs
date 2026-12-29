//! File persistence boundary for the GUI's Analysis Case and Mesh loading.

use std::fs;
use std::io;
use std::path::Path;

use rust_fem::error::FemError;
use rust_fem::io::CaseConfig;
use rust_fem::material::{ElasticityKind, MaterialModel};
use rust_fem::mesh::{Mesh, read_gmsh_22};
use serde::Serialize;

/// Persist `value` as pretty JSON with a trailing newline, creating parent
/// directories and replacing `path` atomically through a temporary file.
pub(crate) fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut json = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    json.push(b'\n');
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, json)?;
    fs::rename(&temporary, path)
}

fn unsupported_config_message(config: &CaseConfig, path: &Path) -> Option<String> {
    if config.contact.is_some() {
        return Some(format!(
            "打开 Analysis Case '{}' 失败：桌面 GUI 不支持接触（contact）配置 — 接触分析仅支持 rust-fem CLI；请使用 rust-fem CLI 运行此 Analysis Case",
            path.display()
        ));
    }
    if config.fracture.is_some() {
        return Some(format!(
            "打开 Analysis Case '{}' 失败：桌面 GUI 不支持相场断裂（Phase-Field Fracture）配置 — Phase-Field Fracture 仅支持 rust-fem CLI；请使用 rust-fem CLI 运行此 Analysis Case",
            path.display()
        ));
    }
    if config.material.kind == ElasticityKind::Shell || config.shell.is_some() {
        return Some(format!(
            "打开 Analysis Case '{}' 失败：桌面 GUI 不支持壳（shell）配置（material.kind = \"Shell\"）— 壳分析仅支持 rust-fem CLI；请使用 rust-fem CLI 运行此 Analysis Case",
            path.display()
        ));
    }
    let model = config.material.model;
    if model.is_linear_elastic() {
        return None;
    }
    Some(match model {
        MaterialModel::J2Plasticity | MaterialModel::NeoHookean => format!(
            "打开 Analysis Case '{}' 失败：material.model {model:?} 为非线性模型，桌面 GUI 不支持 — 请使用 rust-fem CLI 运行此 Analysis Case",
            path.display()
        ),
        _ => format!(
            "打开 Analysis Case '{}' 失败：桌面 GUI 不支持该 material.model — 请修正 material.model 或使用 rust-fem CLI",
            path.display()
        ),
    })
}

pub fn load_config(path: &Path) -> Result<CaseConfig, String> {
    let config = CaseConfig::from_file(path)
        .map_err(|error| format!("打开 Analysis Case '{}' 失败: {error}", path.display()))?;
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
        .map_err(|error| format!("保存 Analysis Case '{}' 失败: {error}", path.display()))
}

pub fn read_mesh_22(path: &Path) -> Result<Mesh, FemError> {
    read_gmsh_22(path)
}
