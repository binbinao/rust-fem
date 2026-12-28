//! `rust-fem`: 2D/3D linear-elastic finite element library.
//!
//! Supports Tri3, Quad4, Tet4, and Hex8 elements, plane stress/strain and 3D
//! isotropic elasticity, Gmsh 2.2 ASCII meshes, Free-DOF elimination, and VTU/JSON output.

pub mod analysis;
pub mod assembly;
pub mod contact;
pub mod dof;
pub mod element;
pub mod error;
pub mod io;
pub mod material;
pub mod mesh;
mod parallel;
pub mod solver;
pub mod sparse;
pub mod validation;
pub mod workspace;

pub use error::{FemError, FemResult};

#[cfg(test)]
mod benchmark;
