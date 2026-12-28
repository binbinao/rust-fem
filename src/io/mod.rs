pub mod config;
mod fs;
pub mod result;
pub mod vtu;

pub use config::{
    CaseConfig, DirichletSpec, MaterialSpec, NodalForceSpec, NonlinearConfig, SurfaceTractionSpec,
};
pub use result::{write_json_result, write_vtu_result};
pub use vtu::write_vtu;
