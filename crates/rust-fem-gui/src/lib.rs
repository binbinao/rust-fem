//! Desktop Pre/Post Processor shell for `rust-fem`.

pub mod app;
pub mod bc_loads;
pub(crate) mod diagnostics;
pub mod examples;
pub mod fonts;
pub mod geometry_descriptor;
pub mod gmsh;
pub(crate) mod gpu_budget;
pub mod jobs;
pub(crate) mod mesh_generate;
pub(crate) mod mesh_import;
pub(crate) mod mesh_metrics;
pub(crate) mod mesh_prepare;
pub mod preferences;
pub mod project_io;
pub mod recent;
pub mod results;
pub(crate) mod temp;
pub mod theme;
pub mod ui;
pub mod viewport;
pub mod workflow;
