pub mod config;
mod fs;
pub mod result;
pub mod vtu;

pub use config::{
    CaseConfig, ContactConfig, ContactPairConfig, DirichletSpec, FractureConfig, FractureModel,
    MaterialSpec, NodalForceSpec, NonlinearConfig, ShellConfig, SurfaceTractionSpec,
};
pub use result::{
    write_json_result, write_nonlinear_json_result, write_nonlinear_vtu_result,
    write_phase_field_json_result, write_phase_field_vtu_result, write_shell_json_result,
    write_shell_vtu_result, write_vtu_result,
};
pub use vtu::{
    write_shell_vtu, write_vtu, write_vtu_with_contact_pressure, write_vtu_with_damage,
    write_vtu_with_fields,
};
